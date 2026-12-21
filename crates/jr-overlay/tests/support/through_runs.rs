//! The through-run fixture (THRU-R001–R010): line 001398 in a small base timetable and a
//! foreign feed of the 360.

use jr_formats::gtfs::{self, Feed, Options};
use jr_geo::towns::TownPositions;
use jr_model::edit::Precedence;
use jr_model::timetable::{CoordSource, Mode, Trip};
use jr_model::{DateSet, Diagnostics, PlaceId, PublicId, Timetable, TripId};
use jr_overlay::through_run::{self, Policy, Run, Summary, ThroughRunInput};

use super::*;

pub const RUNS: &str = r#"
[[run]]
id = "001398-360"
line = "001398"
join = "Altenberg,Bahnhof"
foreign = { agency = "Verkehrsverbund Oberelbe", route = "360", join = "Altenberg Bahnhof", country = "DE" }
"#;

pub const AGENCY: &str = "agency_id,agency_name,agency_url,agency_timezone\n\
    a,Verkehrsverbund Oberelbe,https://www.vvo-online.de,Europe/Berlin\n\
    b,Regionalverkehr Dresden,https://www.rvd.de,Europe/Berlin\n";
pub const ROUTES: &str = "route_id,agency_id,route_short_name,route_type\n\
    r,a,360,3\nother,b,360,3\n";
pub const STOPS: &str = "stop_id,stop_name,stop_lat,stop_lon,location_type,parent_station,\
    platform_code\n\
    de:14628:1770,Altenberg Bahnhof,50.766,13.754,1,,\n\
    de:14628:1770:2:7,Altenberg Bahnhof Bstg 2,50.7659,13.7541,0,de:14628:1770,7\n\
    de:14628:1400:0:4,Dippoldiswalde Busbahnhof,50.895,13.668,0,,4\n\
    de:14628:1790,Kurort Kipsdorf Bahnhof,50.81,13.70,0,,\n\
    de:14612:28:1:5,Dresden Hauptbahnhof,51.040,13.732,0,,5\n\
    de:14612:28:1:6_G,Dresden Hauptbahnhof,51.042,13.734,0,,6\n\
    de:14612:37,Dresden Postplatz,51.050,13.735,0,,\n";

/// Day 0 of the horizon is Sunday 2025-12-14; `s1` runs days 0–27, `s2` days 0–13, `s3` 14–27.
pub const CALENDAR: &str = "service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,\
    start_date,end_date\n\
    s1,1,1,1,1,1,1,1,20251214,20260110\n\
    s2,1,1,1,1,1,1,1,20251214,20251227\n\
    s3,1,1,1,1,1,1,1,20251228,20260110\n";

/// Towards Dresden from the join: Altenberg 10:40 … Dresden Hbf 11:30, Postplatz 11:40.
pub fn outbound(trip: &str, hbf_arrival: &str) -> String {
    format!(
        "{trip},10:40:00,10:40:00,de:14628:1770:2:7,1\n{trip},11:00:00,11:00:00,de:14628:1400:0:4,2\n\
         {trip},{hbf_arrival}:00,{hbf_arrival}:00,de:14612:28:1:5,3\n{trip},11:40:00,11:40:00,de:14612:37,4\n"
    )
}

/// Towards the join from Dresden: Postplatz 11:50, Hbf 12:00 … Altenberg 12:50.
pub fn inbound(trip: &str) -> String {
    format!(
        "{trip},11:50:00,11:50:00,de:14612:37,1\n{trip},12:00:00,12:00:00,de:14612:28:1:6_G,2\n\
         {trip},12:30:00,12:30:00,de:14628:1400:0:4,3\n{trip},12:50:00,12:50:00,de:14628:1770:2:7,4\n"
    )
}

/// A feed of `(trip, route, service, headsign)` rows and stop_times text.
pub fn foreign_feed(trips: &[(&str, &str, &str, &str)], stop_times: &str) -> Feed {
    let trips_text: String = std::iter::once("route_id,service_id,trip_id,trip_headsign\n".into())
        .chain(trips.iter().map(|(trip, route, service, headsign)| {
            format!("{route},{service},{trip},{headsign}\n")
        }))
        .collect();
    let stop_times =
        format!("trip_id,arrival_time,departure_time,stop_id,stop_sequence\n{stop_times}");
    let files = [
        ("agency.txt", AGENCY.to_owned()),
        ("routes.txt", ROUTES.to_owned()),
        ("stops.txt", STOPS.to_owned()),
        ("calendar.txt", CALENDAR.to_owned()),
        ("trips.txt", trips_text),
        ("stop_times.txt", stop_times),
    ];
    gtfs::read_files(
        files.iter().map(|(name, text)| (*name, text.as_bytes())),
        &Options::default(),
    )
    .unwrap()
}

pub struct Line {
    pub base: Base,
    pub places: Vec<PlaceId>,
    /// Teplice → Dresden, joining at Altenberg at 10:40.
    pub outward: TripId,
    /// Dresden → Teplice, at Altenberg at 12:50.
    pub homeward: TripId,
}

/// Line 001398 (`398`) Teplice – Dubí – Altenberg,Bahnhof – Dippoldiswalde – Dresden,Hbf, both
/// ways, days 0–59.
pub fn line() -> Line {
    let mut base = Base::new();
    let names = [
        "Teplice,Hlavní nádraží",
        "Dubí,kostel",
        "Altenberg,Bahnhof",
        "Dippoldiswalde,Busbahnhof",
        "Dresden,Hbf",
    ];
    let places: Vec<PlaceId> = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            base.place(
                index as u64 + 1,
                name,
                Some((50.7 + index as f64 * 0.05, 13.8)),
            )
        })
        .collect();
    for &place in &places[2..] {
        base.t.places[place].country = Some("D".into());
    }
    let route = base.route("001398", "398", Mode::Bus);
    let outward = base.trip(
        route,
        days(0..60),
        &[
            (places[0], "10:00"),
            (places[1], "10:20"),
            (places[2], "10:40"),
            (places[3], "11:00"),
            (places[4], "11:30"),
        ],
    );
    let homeward = base.trip(
        route,
        days(0..60),
        &[
            (places[4], "12:00"),
            (places[3], "12:30"),
            (places[2], "12:50"),
            (places[1], "13:10"),
            (places[0], "13:30"),
        ],
    );
    Line {
        base,
        places,
        outward,
        homeward,
    }
}

pub fn runs() -> Vec<Run> {
    through_run::runs::parse(RUNS).unwrap()
}

/// The pass over `base` and `feed`, applied; the timetable passes `check()` (apply checks it).
pub fn applied(base: &Timetable, feed: &Feed) -> (Timetable, Summary, Vec<(String, String)>) {
    applied_with(base, feed, None)
}

pub fn applied_with(
    base: &Timetable,
    feed: &Feed,
    towns: Option<&TownPositions>,
) -> (Timetable, Summary, Vec<(String, String)>) {
    let runs = runs();
    let policy = Policy::builtin();
    let mut diagnostics = Diagnostics::new();
    let result = through_run::through_runs(
        ThroughRunInput {
            base,
            runs: &runs,
            feed,
            policy: &policy,
            domestic_country: "CZ",
            key_namespace: "delfi",
            towns,
        },
        &mut diagnostics,
    );
    let mut timetable = base.clone();
    let precedence = Precedence {
        position: vec![CoordSource::Overlay, CoordSource::Catalogue],
    };
    jr_model::apply(
        &mut timetable,
        result.edits,
        &precedence,
        &mut Diagnostics::new(),
    )
    .unwrap();
    assert!(timetable.check().is_empty());
    let codes = diagnostics
        .iter()
        .map(|d| (d.code.to_string(), d.subject.clone()))
        .collect();
    (timetable, result.summary, codes)
}

pub fn trip<'t>(t: &'t Timetable, id: &str) -> &'t Trip {
    t.trips
        .rows()
        .iter()
        .find(|trip| trip.id.as_str() == id)
        .unwrap_or_else(|| panic!("no trip {id}"))
}

/// The foreign part joined to national part `part`, where the trip has one.
pub fn foreign_part(part: &PublicId) -> PublicId {
    let trip = part.as_str().strip_suffix(":through").expect("a part");
    let trip = jr_model::identity::overlay::registered_place(trip);
    jr_model::identity::through_run::trip(&trip, "360", None)
}

pub fn names(t: &Timetable, trip: &Trip) -> Vec<String> {
    trip.calls
        .iter()
        .map(|call| t.places[call.place].name.to_string())
        .collect()
}

/// The time a trip calls at the place named `name`.
pub fn seconds_at(t: &Timetable, trip: &Trip, name: &str) -> i32 {
    trip.calls
        .iter()
        .find(|call| &*t.places[call.place].name == name)
        .and_then(|call| call.departure.get().or(call.arrival.get()))
        .unwrap()
        .seconds()
}

pub fn running(t: &Timetable, trip: &Trip) -> DateSet {
    t.services.get(trip.service)
}

pub fn codes(diagnostics: &[(String, String)], code: &str) -> usize {
    diagnostics.iter().filter(|(c, _)| c == code).count()
}

/// Altenberg 10:40 → Dippoldiswalde 11:00 as `f1`, then `f2` from Dippoldiswalde at `leaves` to
/// Dresden Hbf 11:30 and Postplatz.
pub fn split_at_dippoldiswalde(leaves: &str) -> String {
    format!(
        "f1,10:40:00,10:40:00,de:14628:1770:2:7,1\nf1,10:58:00,10:58:00,de:14628:1400:0:4,2\n\
         f2,{leaves}:00,{leaves}:00,de:14628:1400:0:4,1\nf2,11:30:00,11:30:00,de:14612:28:1:5,2\n\
         f2,11:40:00,11:40:00,de:14612:37,3\n"
    )
}
