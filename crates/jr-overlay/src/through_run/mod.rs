//! Through runs (`docs/rules/through-runs.md`, THRU-R001–R010).
//!
//! Some cross-border buses change their public line at a stop abroad: 001398 runs as 398 from
//! Teplice to Altenberg and on as the VVO's 360 to Dresden. The national timetable lists the
//! whole run under the national line. The pass cuts each such trip at the stop where the line
//! changes, takes the other part from the foreign feed (its stops, times and line number), and
//! joins the two in seat, as consecutive parts of a train are joined (CZPTT-R082).
//!
//! The reviewed runs file names the foreign agency, line and join stop, as a person reads them
//! in both timetables, and pairs are found by time: a foreign feed's trip IDs last a timetable
//! release at best. A day the foreign feed does not cover, or on which no foreign part pairs,
//! keeps the national trip whole. Each added leg is keyed by its feed trip's ID (THRU-R008), so
//! the foreign feed's realtime finds it.

mod add;
mod pair;
pub mod runs;
mod select;

use jr_geo::towns::{FeedNames, TownPositions};
use jr_model::{DateSet, Diagnostic, Diagnostics, EditBuilder, Edits, Rule, Severity, Timetable};
use serde::Serialize;

use crate::prepare::feed_window;
pub use runs::{Foreign, Policy, Run, RunsError};

/// The pass name recorded in the timetable's history.
pub const PASS: &str = "through_runs";

/// A run's national trips are the trips of its line (a `cis:line` key) calling once at the join
/// stop with calls on both sides of it, every call on one side abroad (a country other than the
/// domestic one) and some call on the other at home; its foreign trips are the trips of the
/// named agency's named line that do not pass the join stop (or a stop of that station).
///
/// A foreign trip passing the join stop has no part to replace; it is left to the foreign feed.
pub const R001: Rule = Rule {
    id: "THRU-R001",
    summary: "national trips of the line through the join stop; foreign trips ending or starting there",
};

/// On a day both run, a foreign part (THRU-R007) on the national trip's side abroad fits it when
/// their times at the join agree (arrival for a part ending there, departure for one starting
/// there), when it covers the national trip's foreign side (it departs no later than the
/// national trip's first departure, or arrives no earlier than its last arrival, within the
/// policy's end difference), and when at
/// least two of the national trip's calls on that side (one, if it has only one) have a time
/// some foreign call shares. "Agree" is within the policy's tolerance. Each day the national
/// trip pairs with its best fit: the fewest changes, then the most agreeing calls, then the
/// least difference in all. A tie for best, or a foreign leg in the best parts of two national
/// trips on one day, pairs neither.
///
/// Names differ between the feeds (`Possendorf,,Hauptstr.` against `Possendorf
/// Kastanienallee`); the minutes along the shared section do not, apart from the odd outer
/// stop (DELFI's Dresden Hbf is three minutes off the timetable's on some runs). A part that
/// covers only part of the way does not pair, so the national trip keeps the rest. DELFI runs
/// two versions of some runs on one day (its holiday and school-day calendars overlap), minutes
/// apart: the nearer one is the bus.
pub const R002: Rule = Rule {
    id: "THRU-R002",
    summary: "pairs by time at the join and along the shared section, one partner a day",
};

/// The days a national trip has no partner keep the whole national trip: the paired days
/// split off, under a name that does not depend on them (`identity::through_run::part`; the
/// foreign feed's window moves with every release). A day the foreign feed covers is a warning;
/// a day past its window is expected.
pub const R003: Rule = Rule {
    id: "THRU-R003",
    summary: "unpaired days keep the whole national trip",
};

/// On its paired days a national trip loses its calls on the foreign part's side of the join;
/// the join call stays.
pub const R004: Rule = Rule {
    id: "THRU-R004",
    summary: "the paired national trip is cut at the join",
};

/// Each paired national trip gets the foreign part's leg at the join as a trip of its own: the
/// feed trip's calls up to (or from) the join, with the foreign times, on the paired days, under
/// a route of the foreign line number run by the national trip's agency, in the policy's
/// colours (the foreign feed's own are not the national line's either). Its join call is the
/// national trip's, its boarding included; its other stops are the foreign feed's stations, each
/// at the centre of its stands, and their stands (`identity::native`).
pub const R005: Rule = Rule {
    id: "THRU-R005",
    summary: "the foreign part is added from the foreign feed, sharing the join call",
};

/// The two parts are one bus: an in-seat transfer from the earlier part to the later one.
pub const R006: Rule = Rule {
    id: "THRU-R006",
    summary: "the parts are linked in seat",
};

/// A foreign part may be more than one of the feed's trips: a trip at the join, extended away
/// from it by trips of the same line that do not call at the join and meet it at a stop of the
/// same name within the policy's wait, up to the policy's number of changes. Each further leg
/// is added like the first (R005) and linked to its neighbour by a timed transfer at that stop.
///
/// RVSOE runs some 360 trips as an articulated bus Dresden – Dippoldiswalde and a standard one on
/// to Altenberg, with a guaranteed connection two minutes apart; the national timetable shows the
/// whole as one bus. A direct foreign trip, where there is one, fits better.
pub const R007: Rule = Rule {
    id: "THRU-R007",
    summary: "a foreign part may change between the feed's trips, with a timed transfer",
};

/// Each added leg resolves the foreign feed trip it came from: `<namespace>:gtfs_trip_id`, the feed's `trip_id`, per contiguous run of the leg's days
/// (`source_native`), as the overlay keys the trips it adds (OVL-R112).
///
/// DELFI's realtime names its trips by `trip_id`; the 360 legs of 001398 are DELFI trips.
pub const R008: Rule = Rule {
    id: "THRU-R008",
    summary: "added legs are keyed by their foreign feed trip ID",
};

/// A foreign stop name without a comma whose leading words are a town near the stop is
/// written "Town, rest" (`jr_geo::towns::TownPositions::town_comma`), as the overlay does for a
/// source that asks (OVL-R141).
///
/// The VVO part of DELFI writes `Dippoldiswalde Busbahnhof` where the national timetable and
/// DELFI's Bavarian data write the town apart.
pub const R009: Rule = Rule {
    id: "THRU-R009",
    summary: "a foreign stop name takes a comma after its town",
};

/// Every added leg shows where it goes, its last stop as published (R009), and towards the
/// foreign side the national part shows the same as the leg at the join; towards home, that leg
/// shows the national trip's headsign. The feed's headsigns are not used.
///
/// Before, the national part kept the whole line's destination (`Dresden,Hbf`) where the bus
/// ends elsewhere, and the leg towards home showed the join (`Altenberg Bahnhof`).
pub const R010: Rule = Rule {
    id: "THRU-R010",
    summary: "both parts at the join show the bus's destination",
};

pub const RULES: &[Rule] = &[R001, R002, R003, R004, R005, R006, R007, R008, R009, R010];

#[derive(Debug)]
pub struct ThroughRunInput<'a> {
    pub base: &'a Timetable,
    /// In ID order.
    pub runs: &'a [Run],
    pub feed: &'a jr_formats::gtfs::Feed,
    pub policy: &'a Policy,
    /// The national timetable's own country: a place with no country or this one is at home.
    pub domestic_country: &'a str,
    /// The foreign feed's key namespace prefix (`delfi`), of its stops' IDs (R005) and its
    /// trips' keys (R008).
    pub key_namespace: &'a str,
    /// R009: the towns foreign stop names may start with; none leaves the names as they are.
    pub towns: Option<&'a TownPositions>,
}

#[derive(Debug)]
pub struct ThroughRuns {
    pub edits: Edits,
    pub summary: Summary,
}

/// What the pass did, for the diagnostics summary.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub runs: usize,
    pub national_trips: usize,
    /// Foreign feed trips starting or ending at a join.
    pub foreign_trips: usize,
    /// National trips with at least one paired day.
    pub paired_trips: usize,
    /// Foreign legs added.
    pub added_trips: usize,
    /// Timed changes between added legs.
    pub changes: usize,
    /// R008: keys added.
    pub keys_added: usize,
    pub unpaired_trips: usize,
    pub ambiguous_trips: usize,
    pub beyond_feed_trips: usize,
}

/// Which side of the join the foreign part runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Side {
    /// The foreign part comes first and ends at the join.
    Before,
    /// The foreign part starts at the join.
    After,
}

pub fn through_runs(input: ThroughRunInput<'_>, diagnostics: &mut Diagnostics) -> ThroughRuns {
    let mut builder = EditBuilder::new(input.base, PASS);
    let mut summary = Summary::default();
    // R009: the feed's stop names are the evidence of the town comma's third tier.
    let feed_names = input
        .towns
        .map(|_| crate::town_comma::feed_names(input.feed));
    let towns = input.towns.zip(feed_names.as_ref());
    let mut stations = add::Stations::default();
    for run in input.runs {
        summary.runs += 1;
        one_run(
            &input,
            towns,
            run,
            &mut stations,
            &mut builder,
            &mut summary,
            diagnostics,
        );
    }
    ThroughRuns {
        edits: builder.finish(),
        summary,
    }
}

fn dates_text(t: &Timetable, dates: DateSet) -> String {
    let all: Vec<String> = dates
        .dates(t.horizon)
        .map(|date| date.to_string())
        .collect();
    if all.len() > 8 {
        format!("{} … ({} days)", all[..8].join(", "), all.len())
    } else {
        all.join(", ")
    }
}

fn one_run(
    input: &ThroughRunInput<'_>,
    towns: Option<(&TownPositions, &FeedNames)>,
    run: &Run,
    stations: &mut add::Stations,
    builder: &mut EditBuilder<'_>,
    summary: &mut Summary,
    diagnostics: &mut Diagnostics,
) {
    let t = input.base;
    let nationals = select::national_trips(t, run, input.domestic_country);
    let legs = select::legs(t, input.feed, run);
    summary.national_trips += nationals.len();
    summary.foreign_trips += legs.joining_trips;
    if nationals.is_empty() || legs.joining_trips == 0 {
        let missing = if nationals.is_empty() {
            format!("no trip of line {} calls at {}", run.line, run.join)
        } else {
            format!(
                "no trip of {} line {} starts or ends at {}",
                run.foreign.agency, run.foreign.route, run.foreign.join
            )
        };
        diagnostics.push(
            Diagnostic::new(
                "through_run_unmatched",
                Severity::Warning,
                run.id.as_str(),
                missing,
            )
            .rule(R001),
        );
        return;
    }
    let coverage = match feed_window(input.feed) {
        Some((start, end)) if start <= end => DateSet::range(t.horizon, start, end),
        _ => DateSet::EMPTY,
    };
    let chains = select::chains(&legs.legs, input.policy);
    let pairing = pair::pair(t, &nationals, &legs.legs, &chains, input.policy);

    // R003: what stays whole, and why.
    for (n, national) in nationals.iter().enumerate() {
        let id = t.trips[national.trip].id.as_str();
        let paired = pairing.parts[n]
            .iter()
            .fold(DateSet::EMPTY, |all, part| all | part.dates);
        let rest = national.dates - paired;
        let ambiguous = rest & pairing.contested[n];
        let unpaired = (rest & coverage) - ambiguous;
        let beyond = rest - coverage;
        if !paired.is_empty() {
            summary.paired_trips += 1;
        }
        if !ambiguous.is_empty() {
            summary.ambiguous_trips += 1;
            diagnostics.push(
                Diagnostic::new(
                    "through_run_ambiguous",
                    Severity::Warning,
                    id,
                    format!(
                        "more than one partner in run {} on {}; kept whole",
                        run.id,
                        dates_text(t, ambiguous)
                    ),
                )
                .rule(R002),
            );
        }
        if !unpaired.is_empty() {
            summary.unpaired_trips += 1;
            diagnostics.push(
                Diagnostic::new(
                    "through_run_unpaired",
                    Severity::Warning,
                    id,
                    format!(
                        "no {} trip pairs in run {} on {}; kept whole",
                        run.foreign.route,
                        run.id,
                        dates_text(t, unpaired)
                    ),
                )
                .rule(R003),
            );
        }
        if !beyond.is_empty() {
            summary.beyond_feed_trips += 1;
            diagnostics.push(
                Diagnostic::new(
                    "through_run_beyond_feed",
                    Severity::Info,
                    id,
                    format!(
                        "the foreign feed does not cover {} days of run {}; kept whole there",
                        beyond.count(),
                        run.id
                    ),
                )
                .rule(R003),
            );
        }
    }
    if pairing.parts.iter().all(Vec::is_empty) {
        return;
    }
    add::add(
        &add::Paired {
            t,
            run,
            feed: input.feed,
            nationals: &nationals,
            legs: &legs,
            chains: &chains,
            parts: &pairing.parts,
            key_namespace: input.key_namespace,
            policy: input.policy,
            towns,
        },
        stations,
        builder,
        summary,
        diagnostics,
    );
}
