//! Town names: looking a town up in the Czech municipality names and the European town names
//! (`docs/rules/jdf-read.md` R016 and the rules that query them, R012, R050, R051, R053, R056,
//! R058, R059, R063).
//!
//! The F# built one `StopMatcher` per gazetteer with the analyser of the stop matcher, so a
//! gazetteer here is a [`crate::stop_index::StopIndex`] over the gazetteer's names, entry `i`
//! being row or feature `i`, with the matching profile; every rule above only asks for the exact
//! entries (R042 score 1), except R012, which compares two names directly
//! ([`crate::names::Analyzer::name_match`]). The one step the F# applied to municipality lookups
//! only is the town-name table of R054 ([`TownSynonyms`]); the European gazetteer is queried with
//! the name as it is.
//!
//! The European town names also tell where a foreign stop name's town ends, for the comma after
//! it ([`TownPositions::town_comma`], `docs/rules/overlay.md` OVL-R141 and
//! `docs/rules/through-runs.md` THRU-R009).

use std::collections::{BTreeMap, HashMap};

use jr_model::geo::distance_m;
use jr_model::{Coord, Rule};
use serde::Deserialize;

/// Before a municipality is looked up by name, a name the table lists is replaced by the
/// municipality name it stands for (exact, case-sensitive key). Applied to every municipality
/// lookup (the F# skipped it in R063, B14).
///
/// Timetables write some towns differently from the municipality register (`Dolní Malá Úpa`
/// for the municipality `Malá Úpa`).
pub const JDF_R054: Rule = Rule {
    id: "JDF-R054",
    summary: "a timetable town name listed in the town table is looked up as its municipality",
};

pub const RULES: &[Rule] = &[JDF_R054];

/// The town-name table of R054 (`data/names/road_names.toml` `[town_synonyms]`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct TownSynonyms(BTreeMap<Box<str>, Box<str>>);

impl TownSynonyms {
    pub fn new(pairs: impl IntoIterator<Item = (Box<str>, Box<str>)>) -> Self {
        TownSynonyms(pairs.into_iter().collect())
    }

    /// The name a municipality lookup uses for `town`.
    pub fn resolve<'a>(&'a self, town: &'a str) -> &'a str {
        self.0.get(town).map_or(town, |name| name)
    }
}

/// The word lists of `data/names/town_comma.toml` (OVL-R141, THRU-R009).
const TOWN_COMMA: &str = include_str!("../../../data/names/town_comma.toml");

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Words {
    joiners: Vec<Box<str>>,
    town_endings: Vec<Box<str>>,
    not_town_starts: Vec<Box<str>>,
    not_alone: Vec<Box<str>>,
    street_endings: Vec<Box<str>>,
}

/// Whether `word` is `entry`, or starts with it when it ends in a full stop.
fn listed(list: &[Box<str>], word: &str) -> bool {
    list.iter()
        .any(|entry| word == &**entry || (entry.ends_with('.') && word.starts_with(&**entry)))
}

impl Words {
    /// Whether a stop name's `words` may be cut into a town (the first `k`) and a rest.
    fn may_cut(&self, words: &[&str], k: usize) -> bool {
        let (town, rest) = words.split_at(k);
        let opening = town.iter().map(|w| w.matches('(').count()).sum::<usize>();
        let closing = town.iter().map(|w| w.matches(')').count()).sum::<usize>();
        let last = town[town.len() - 1];
        rest[0].chars().next().is_some_and(char::is_alphanumeric)
            && !listed(&self.joiners, rest[0])
            && !listed(&self.town_endings, rest[0])
            && !listed(&self.joiners, last)
            && opening == closing
            && !town.contains(&"-")
            && !listed(&self.not_town_starts, town[0])
            && !(k == 1 && listed(&self.not_alone, town[0]))
            && !self
                .street_endings
                .iter()
                .any(|ending| last.to_lowercase().ends_with(&**ending))
    }
}

/// How far a town may lie from a stop whose name starts with it (OVL-R141, THRU-R009).
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TownComma {
    /// A town of the gazetteer, or one ending a gazetteer name.
    pub town_metres: f64,
    /// Another stop of the feed whose name starts with the same town.
    pub neighbour_metres: f64,
}

/// European town names (`eur_towns_countries.csv`), to find the town a foreign stop name starts
/// with (OVL-R141, THRU-R009).
#[derive(Clone, Debug, Default)]
pub struct TownPositions {
    /// Every position a name has; empty for a name the gazetteer gives none.
    by_name: HashMap<Box<str>, Vec<Coord>>,
    /// The positions of the names a positioned name ends with, after its first word
    /// (`Bärenfels` of `Kurort Bärenfels`).
    endings: HashMap<Box<str>, Vec<Coord>>,
    words: Words,
}

/// A feed's stop names by their first word, with positions: the evidence of OVL-R141 and
/// THRU-R009's third tier.
#[derive(Clone, Debug, Default)]
pub struct FeedNames {
    by_first: HashMap<Box<str>, Vec<(Box<str>, Coord)>>,
}

impl FeedNames {
    pub fn new<'a>(stops: impl IntoIterator<Item = (&'a str, Coord)>) -> Self {
        let mut by_first: HashMap<Box<str>, Vec<(Box<str>, Coord)>> = HashMap::new();
        for (name, coord) in stops {
            if let Some(first) = name.split(' ').find(|w| !w.is_empty()) {
                by_first
                    .entry(first.into())
                    .or_default()
                    .push((name.into(), coord));
            }
        }
        FeedNames { by_first }
    }

    /// Whether another stop within `metres` of `at` starts with `words[..k]` and goes on
    /// differently.
    fn shares(&self, words: &[&str], k: usize, at: Coord, metres: f64) -> bool {
        self.by_first.get(words[0]).is_some_and(|names| {
            names.iter().any(|(name, coord)| {
                let other: Vec<&str> = name.split(' ').filter(|w| !w.is_empty()).collect();
                other.len() > k
                    && other[..k] == words[..k]
                    && other[k] != words[k]
                    && distance_m(*coord, at) <= metres
            })
        })
    }
}

impl TownPositions {
    pub fn new(towns: impl IntoIterator<Item = (Box<str>, Option<Coord>)>) -> Self {
        let mut by_name: HashMap<Box<str>, Vec<Coord>> = HashMap::new();
        let mut endings: HashMap<Box<str>, Vec<Coord>> = HashMap::new();
        for (name, coord) in towns {
            if let Some(coord) = coord {
                let words: Vec<&str> = name.split(' ').filter(|w| !w.is_empty()).collect();
                for k in 1..words.len() {
                    endings
                        .entry(words[k..].join(" ").into())
                        .or_default()
                        .push(coord);
                }
            }
            by_name.entry(name).or_default().extend(coord);
        }
        let words = toml::from_str::<Words>(TOWN_COMMA).expect("data/names/town_comma.toml");
        TownPositions {
            by_name,
            endings,
            words,
        }
    }

    /// `name` in the Czech timetables' style, where that changes it: "Town,rest" when it has no
    /// comma and its leading words are a town near `at` ([`Self::town_comma`]), else with no
    /// space around its commas (`Lohberg, Oberlohberg` → `Lohberg,Oberlohberg`).
    pub fn czech_name(
        &self,
        name: &str,
        at: Option<Coord>,
        settings: &TownComma,
        feed: &FeedNames,
    ) -> Option<String> {
        at.and_then(|at| self.town_comma(name, at, settings, feed))
            .or_else(|| tight_commas(name))
    }

    /// `name` as "Town,rest" when it has no comma and its leading words are a town. The
    /// leading words may end only where the word lists allow (`may_cut`); the town is, by the
    /// first tier that finds one:
    ///
    /// 1. a gazetteer town with a position within `town_metres` of `at`, or a name the
    ///    gazetteer knows only without a position (Dresden), the longest such;
    /// 2. the end of a gazetteer name with a position within `town_metres` (`Bärenfels` of
    ///    `Kurort Bärenfels`), the longest such;
    /// 3. the leading words of another of the feed's stops within `neighbour_metres` that goes
    ///    on differently (`Obercarsdorf` of `Obercarsdorf Bahnhof` and `Obercarsdorf
    ///    Bahnbrücke`), the shortest such.
    ///
    /// `None` otherwise. German and Polish feeds write some stop names without the comma Czech
    /// timetables put after the town (`Dippoldiswalde Busbahnhof`); the gazetteer gives some
    /// towns no position and lacks many villages.
    fn town_comma(
        &self,
        name: &str,
        at: Coord,
        settings: &TownComma,
        feed: &FeedNames,
    ) -> Option<String> {
        if name.contains(',') {
            return None;
        }
        let words: Vec<&str> = name.split(' ').filter(|w| !w.is_empty()).collect();
        let cuts: Vec<usize> = (1..words.len())
            .rev()
            .filter(|&k| self.words.may_cut(&words, k))
            .collect();
        let near = |positions: &[Coord]| {
            positions
                .iter()
                .any(|&place| distance_m(place, at) <= settings.town_metres)
        };
        let town = |k: usize| words[..k].join(" ");
        let found = cuts
            .iter()
            .copied()
            .find(|&k| {
                self.by_name
                    .get(town(k).as_str())
                    .is_some_and(|positions| positions.is_empty() || near(positions))
            })
            .or_else(|| {
                cuts.iter().copied().find(|&k| {
                    self.endings
                        .get(town(k).as_str())
                        .is_some_and(|positions| near(positions))
                })
            })
            .or_else(|| {
                cuts.iter()
                    .rev()
                    .copied()
                    .find(|&k| feed.shares(&words, k, at, settings.neighbour_metres))
            })?;
        Some(format!("{},{}", town(found), words[found..].join(" ")))
    }
}

/// `name` with no space around its commas, where it has one: Czech timetables write
/// `Pec p.Sněžkou,aut.st.`.
fn tight_commas(name: &str) -> Option<String> {
    if !name.contains(", ") && !name.contains(" ,") {
        return None;
    }
    Some(name.split(',').map(str::trim).collect::<Vec<_>>().join(","))
}

#[cfg(test)]
mod town_comma_tests {
    use super::*;

    const SETTINGS: TownComma = TownComma {
        town_metres: 15_000.0,
        neighbour_metres: 5_000.0,
    };

    fn towns() -> TownPositions {
        TownPositions::new([
            ("Dresden".into(), None),
            ("Kurort Kipsdorf".into(), Some(Coord::new(13.695, 50.798))),
            ("Kurort".into(), None),
            ("Altenberg".into(), Some(Coord::new(13.757, 50.765))),
            // Another Altenberg, far away.
            ("Altenberg".into(), Some(Coord::new(11.0, 48.0))),
            ("Kurort Bärenfels".into(), Some(Coord::new(13.673, 50.795))),
            ("Furth".into(), None),
            ("Kemnitz".into(), None),
            ("Zittau".into(), None),
            ("Zareba".into(), None),
        ])
    }

    fn feed() -> FeedNames {
        FeedNames::new([
            ("Obercarsdorf Bahnhof", Coord::new(13.70, 50.86)),
            ("Obercarsdorf Bahnbrücke", Coord::new(13.70, 50.865)),
            ("Abzweig Reinberg", Coord::new(13.70, 50.92)),
            ("Abzweig Hausdorf", Coord::new(13.71, 50.92)),
            ("Bad Gottleuba Markt", Coord::new(13.94, 50.85)),
            ("Bad Gottleuba Kurpark", Coord::new(13.94, 50.851)),
            ("Ulberndorf Bahnhof", Coord::new(13.71, 50.86)),
            // Far from the other Ulberndorf.
            ("Ulberndorf Schule", Coord::new(12.0, 49.0)),
        ])
    }

    fn comma(name: &str, lon: f64, lat: f64) -> Option<String> {
        towns().czech_name(name, Some(Coord::new(lon, lat)), &SETTINGS, &feed())
    }

    #[test]
    fn a_gazetteer_town_takes_the_comma_the_longest_first() {
        assert_eq!(
            comma("Dresden Hauptbahnhof", 13.732, 51.040).as_deref(),
            Some("Dresden,Hauptbahnhof")
        );
        assert_eq!(
            comma("Kurort Kipsdorf Bahnhof", 13.697, 50.799).as_deref(),
            Some("Kurort Kipsdorf,Bahnhof")
        );
        // Dresden has no position in the gazetteer; a name it knows only so counts anywhere.
        assert_eq!(
            comma("Dresden Postplatz", 10.0, 60.0).as_deref(),
            Some("Dresden,Postplatz")
        );
    }

    #[test]
    fn a_comma_the_name_has_loses_its_spaces() {
        assert_eq!(
            comma("Lohberg, Oberlohberg", 13.1, 49.2).as_deref(),
            Some("Lohberg,Oberlohberg")
        );
        assert_eq!(
            comma("Pec p. Snezkou , aut.st.", 15.73, 50.69).as_deref(),
            Some("Pec p. Snezkou,aut.st.")
        );
        // Without a position only the commas are tightened.
        assert_eq!(
            towns()
                .czech_name("Furth im Wald, Bayplatz", None, &SETTINGS, &feed())
                .as_deref(),
            Some("Furth im Wald,Bayplatz")
        );
    }

    #[test]
    fn the_end_of_a_gazetteer_name_nearby_is_a_town() {
        assert_eq!(
            comma("Bärenfels Mühle", 13.68, 50.79).as_deref(),
            Some("Bärenfels,Mühle")
        );
        assert_eq!(comma("Bärenfels Mühle", 12.0, 49.0), None);
    }

    #[test]
    fn leading_words_another_stop_nearby_shares_are_a_town() {
        assert_eq!(
            comma("Obercarsdorf Bahnhof", 13.70, 50.86).as_deref(),
            Some("Obercarsdorf,Bahnhof")
        );
        // The shortest shared words that may be a town: `Bad` alone is not one.
        assert_eq!(
            comma("Bad Gottleuba Markt", 13.94, 50.85).as_deref(),
            Some("Bad Gottleuba,Markt")
        );
        // A junction is no town, and a stop of the same name too far is no evidence.
        assert_eq!(comma("Abzweig Reinberg", 13.70, 50.92), None);
        assert_eq!(comma("Ulberndorf Bahnhof", 13.71, 50.86), None);
    }

    #[test]
    fn the_cut_never_falls_where_the_word_lists_forbid() {
        for (name, lon, lat) in [
            // A name with a tight comma, or that is the town alone.
            ("Dresden,Postplatz", 13.732, 51.050),
            ("Dresden", 13.738, 51.050),
            // A town too far, an unknown one.
            ("Altenberg Bahnhof", 12.0, 49.0),
            ("Waldheim Mühle", 13.73, 50.79),
            // A joining word, a bracket, no letter after the town; a town ending a name.
            ("Furth im Wald", 12.85, 49.31),
            ("Furth b.Waidhaus", 12.85, 49.31),
            ("Kemnitz (OL) Lindel", 14.9, 51.1),
            ("Zittau [Grenze]", 14.8, 50.9),
            ("Zareba Gorna Kosciol", 15.4, 51.1),
            // A first word that is never a town alone.
            ("Kurort Mitte", 13.73, 50.79),
        ] {
            assert_eq!(comma(name, lon, lat), None, "{name}");
        }
    }
}
