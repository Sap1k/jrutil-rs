//! Source-native stop places (OVL-R047) and the registry's review rows for them (R048).

use std::collections::HashMap;

use jr_formats::geodata::registry::OverlayPlace;
use jr_geo::towns::TownPositions;
use jr_model::{PlaceId, Rule, Timetable};

use super::naming;
use super::source::{MatchMethod, NativePlace, PlaceRef, PreparedSource, StopMatch};

/// For every eligible trip in one of the profile's source-native modes running in the horizon,
/// each call whose stop group is still unplaced places the group at a stop place of the source's
/// own: the registry's pinned place for the group's key (section 4.2) if there is one, else a
/// place named by R147 (or R145). This happens whether or not the trip is later
/// projected; a place no output call uses is not published.
///
/// Stop places only the source knows, for trips it may run on its own.
pub const OVL_R047: Rule = Rule {
    id: "OVL-R047",
    summary: "unplaced stops of source-native trips become stop places of the source",
};

/// Every native place the registry does not pin is a review row: the group's key, the built ID,
/// name and position, and for a group split by name the pinned places of the same source group
/// (key prefix up to its last `:`), which is how a renamed stop keeps its ID.
pub const OVL_R048: Rule = Rule {
    id: "OVL-R048",
    summary: "unpinned native places are listed for the registry with alias suggestions",
};

/// With `stops.town_comma`, a native place is named in the Czech timetables' style
/// (`jr_geo::towns::TownPositions::czech_name`, as THRU-R009 names a through run's): a name
/// without a comma whose leading words are a town near the place is written "Town,rest" (a
/// gazetteer town, the end of a gazetteer name, or leading words another of the source's stops
/// nearby shares), and a comma the name has loses the spaces around it.
///
/// DELFI's VVO and some Polish stops are named without the comma the national timetable puts
/// after the town (`Karpacz DW Stokrotka`), its Bavarian ones with a space after it
/// (`Lohberg, Oberlohberg`).
pub const OVL_R141: Rule = Rule {
    id: "OVL-R141",
    summary: "a source asking for it names native places in the Czech comma style",
};

pub const RULES: &[Rule] = &[OVL_R047, OVL_R048, OVL_R141];

/// The registry's pins: `(source ID, group key)` to place ID.
pub type Pins<'p> = HashMap<(&'p str, &'p str), &'p str>;

pub fn pins(places: &[OverlayPlace]) -> Pins<'_> {
    places
        .iter()
        .map(|place| ((&*place.source_id, &*place.group_key), &*place.place_id))
        .collect()
}

/// R047 for one source.
pub fn native_places(
    source: &mut PreparedSource<'_>,
    base: &Timetable,
    pins: &Pins<'_>,
    towns: Option<&TownPositions>,
) {
    let source_id = source.profile.source_id.to_string();
    // R141: the source's own stop names are evidence of the town comma.
    let czech = match (towns, source.profile.stops.town_comma) {
        (Some(towns), Some(settings)) => {
            Some((towns, settings, crate::town_comma::feed_names(&source.feed)))
        }
        _ => None,
    };
    // R145: stations the base already has from the same feed (a through run's).
    let places = base.places.iter();
    let in_base: HashMap<&str, PlaceId> =
        places.map(|(id, place)| (place.id.as_str(), id)).collect();
    let own_places = naming::places(source);
    let native_modes = &source.profile.authority.source_native_modes;
    for trip_index in 0..source.trips.len() {
        let trip = &source.trips[trip_index];
        let mode = source.routes[trip.route as usize].mode;
        if trip.dates.is_empty() || !mode.is_some_and(|mode| native_modes.contains(&mode)) {
            continue;
        }
        let range = trip.calls.start as usize..trip.calls.end as usize;
        for call_index in range {
            let stop = source.calls[call_index].stop;
            let Some(group) = source.group_of_stop[stop as usize] else {
                continue;
            };
            if source.groups[group as usize].matched.is_some() {
                continue;
            }
            let stop_group = &source.groups[group as usize];
            let key = stop_group.registry_key(&source_id);
            let id = own_places[group as usize].clone();
            if let Some(&place) = in_base.get(id.as_str()) {
                source.groups[group as usize].matched = Some(StopMatch {
                    target: PlaceRef::Base(place),
                    method: MatchMethod::SourceNative,
                    distance: None,
                    corrected: false,
                });
                continue;
            }
            let pinned = pins.get(&(&*source_id, &*key)).map(|&id| Box::from(id));
            let position = stop_group.position.filter(|c| c.is_valid());
            let name = czech
                .as_ref()
                .and_then(|(towns, settings, feed)| {
                    towns.czech_name(&stop_group.name, position, settings, feed)
                })
                .map_or_else(|| stop_group.name.clone(), Into::into);
            let index = source.native_places.len() as u32;
            source.native_places.push(NativePlace {
                group,
                id,
                pinned,
                name,
            });
            source.groups[group as usize].matched = Some(StopMatch {
                target: PlaceRef::Native(index),
                method: MatchMethod::SourceNative,
                distance: None,
                corrected: false,
            });
        }
    }
}

/// R048: rows of `source_id, group_key, place_id, stop_name, lat, lon, reason,
/// alias_of_suggestion`, sorted by source and key.
pub fn registry_candidates(source: &PreparedSource<'_>, pins: &Pins<'_>) -> Vec<Vec<String>> {
    let source_id = source.source_id();
    let mut rows: Vec<Vec<String>> = source
        .native_places
        .iter()
        .filter(|place| place.pinned.is_none())
        .map(|place| {
            let group = &source.groups[place.group as usize];
            let key = group.registry_key(source_id);
            let suggestions = match key.strip_prefix("group:").and(key.rfind(':')) {
                Some(last) if last > "group:".len() => {
                    let prefix = &key[..=last];
                    let mut ids: Vec<&str> = pins
                        .iter()
                        .filter(|((source, pinned), _)| {
                            *source == source_id && pinned.starts_with(prefix)
                        })
                        .map(|(_, id)| *id)
                        .collect();
                    ids.sort_unstable();
                    ids.dedup();
                    ids.join(";")
                }
                _ => String::new(),
            };
            let coordinate =
                |value: Option<f64>| value.map_or_else(String::new, |v| format!("{v:.6}"));
            vec![
                source_id.to_owned(),
                key,
                place.id.to_string(),
                group.name.to_string(),
                coordinate(group.position.map(|p| p.lat)),
                coordinate(group.position.map(|p| p.lon)),
                "new".to_owned(),
                suggestions,
            ]
        })
        .collect();
    rows.sort_by(|a, b| (&a[0], &a[1]).cmp(&(&b[0], &b[1])));
    rows
}
