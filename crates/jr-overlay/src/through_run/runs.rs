//! The reviewed list of through runs and the pass's policy.

use jr_geo::towns::TownComma;
use serde::Deserialize;

const POLICY: &str = include_str!("../../../../policy/overlay/through-runs.toml");

#[derive(Debug, thiserror::Error)]
pub enum RunsError {
    #[error("through runs: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("through runs: run `{0}` is listed twice")]
    Duplicate(String),
    #[error("through runs: run `{0}` has an empty field")]
    Empty(String),
}

/// One line whose trips change their public line at a stop abroad: the national line's trips
/// are cut there and joined in seat to the foreign feed's trips of the other line.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Run {
    /// Names the run in IDs and diagnostics.
    pub id: String,
    /// The CIS line (licence) of the national trips.
    pub line: String,
    /// The national stop place, by its published name, where the line changes.
    pub join: String,
    pub foreign: Foreign,
}

/// The foreign feed's side of a run, by names as a person reads them in its timetable: the runs
/// file is reviewed against the published timetables, not against a feed release.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Foreign {
    /// `agency_name` of the agency running the other line.
    pub agency: String,
    /// `route_short_name` of the other line.
    pub route: String,
    /// `stop_name` of the stop (or its parent station) where the line changes.
    pub join: String,
    /// ISO 3166-1 alpha-2 country of the foreign part's stops.
    pub country: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RunsFile {
    #[serde(default)]
    run: Vec<Run>,
}

/// Reads the reviewed runs file (`through-runs-v1.toml`); runs are returned in ID order.
pub fn parse(text: &str) -> Result<Vec<Run>, RunsError> {
    let mut runs = toml::from_str::<RunsFile>(text)?.run;
    runs.sort_by(|a, b| a.id.cmp(&b.id));
    for pair in runs.windows(2) {
        if pair[0].id == pair[1].id {
            return Err(RunsError::Duplicate(pair[0].id.clone()));
        }
    }
    for run in &runs {
        let fields = [
            &run.id,
            &run.line,
            &run.join,
            &run.foreign.agency,
            &run.foreign.route,
            &run.foreign.join,
            &run.foreign.country,
        ];
        if fields.iter().any(|field| field.trim().is_empty()) {
            return Err(RunsError::Empty(run.id.clone()));
        }
    }
    Ok(runs)
}

/// The pass's thresholds (`policy/overlay/through-runs.toml`).
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// How far apart the two feeds' times at the join and along the shared section may be for
    /// a national and a foreign trip to be one bus (THRU-R002).
    pub maximum_time_difference_seconds: i32,
    /// How much later than the national trip a foreign part may start (or earlier end) and
    /// still cover its side abroad (THRU-R002).
    pub maximum_end_difference_seconds: i32,
    /// How many times a foreign part may change between the foreign feed's trips (THRU-R007).
    pub maximum_changes: usize,
    /// The longest wait at such a change (THRU-R007).
    pub maximum_change_seconds: i32,
    /// The background and text colour of the foreign line's route (THRU-R005).
    pub foreign_route_colours: [Box<str>; 2],
    /// How far from a foreign stop the town its name starts with, or another stop naming it,
    /// may lie (THRU-R009).
    pub town_comma: TownComma,
}

impl Policy {
    pub fn builtin() -> Policy {
        toml::from_str(POLICY).expect("policy/overlay/through-runs.toml")
    }
}
