//! Through runs (THRU-R001–R007): a national line cut at a stop abroad and joined in seat to the
//! foreign feed's trips.

mod support;

use jr_formats::gtfs::{self, Feed, Options};
use jr_model::edit::Precedence;
use jr_model::identity::through_run as ids;
use jr_model::timetable::{CoordSource, Mode, Transfer, TransferKind, Trip};
use jr_model::{DateSet, Diagnostics, PlaceId, Timetable, TripId};
use jr_overlay::through_run::{self, Policy, Run, Summary, ThroughRunInput};
use support::*;

const RUNS: &str = r#"
[[run]]
id = "001398-360"
line = "001398"
join = "Altenberg,Bahnhof"
foreign = { agency = "Verkehrsverbund Oberelbe", route = "360", join = "Altenberg Bahnhof", country = "DE" }
"#;

const AGENCY: &str = "agency_id,agency_name,agency_url,agency_timezone\n\
    a,Verkehrsverbund Oberelbe,https://www.vvo-online.de,Europe/Berlin\n\
    b,Regionalverkehr Dresden,https://www.rvd.de,Europe/Berlin\n";
const ROUTES: &str = "route_id,agency_id,route_short_name,route_type\n\
    r,a,360,3\nother,b,360,3\n";
const STOPS: &str = "stop_id,stop_name,stop_lat,stop_lon,location_type,parent_station\n\
    altp,Altenberg Bahnhof,50.766,13.754,1,\n\
    alt,Altenberg Bahnhof Bstg 2,50.7659,13.7541,0,altp\n\
    dip,Dippoldiswalde Busbahnhof,50.895,13.668,0,\n\
    kip,Kurort Kipsdorf Bahnhof,50.81,13.70,0,\n\
    hbf,Dresden Hauptbahnhof,51.040,13.732,0,\n\
    hbf2,Dresden Hauptbahnhof,51.042,13.734,0,\n\
    post,Dresden Postplatz,51.050,13.735,0,\n";

/// Day 0 of the horizon is Sunday 2025-12-14; `s1` runs days 0–27, `s2` days 0–13, `s3` 14–27.
const CALENDAR: &str = "service_id,monday,tuesday,wednesday,thursday,friday,saturday,sunday,\
    start_date,end_date\n\
    s1,1,1,1,1,1,1,1,20251214,20260110\n\
    s2,1,1,1,1,1,1,1,20251214,20251227\n\
    s3,1,1,1,1,1,1,1,20251228,20260110\n";

/// Towards Dresden from the join: Altenberg 10:40 … Dresden Hbf 11:30, Postplatz 11:40.
fn outbound(trip: &str, hbf_arrival: &str) -> String {
    format!(
        "{trip},10:40:00,10:40:00,alt,1\n{trip},11:00:00,11:00:00,dip,2\n\
         {trip},{hbf_arrival}:00,{hbf_arrival}:00,hbf,3\n{trip},11:40:00,11:40:00,post,4\n"
    )
}

/// Towards the join from Dresden: Postplatz 11:50, Hbf 12:00 … Altenberg 12:50.
fn inbound(trip: &str) -> String {
    format!(
        "{trip},11:50:00,11:50:00,post,1\n{trip},12:00:00,12:00:00,hbf2,2\n\
         {trip},12:30:00,12:30:00,dip,3\n{trip},12:50:00,12:50:00,alt,4\n"
    )
}

/// A feed of `(trip, route, service, headsign)` rows and stop_times text.
fn feed(trips: &[(&str, &str, &str, &str)], stop_times: &str) -> Feed {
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

struct Line {
    base: Base,
    places: Vec<PlaceId>,
    /// Teplice → Dresden, joining at Altenberg at 10:40.
    outward: TripId,
    /// Dresden → Teplice, at Altenberg at 12:50.
    homeward: TripId,
}

/// Line 001398 (`398`) Teplice – Dubí – Altenberg,Bahnhof – Dippoldiswalde – Dresden,Hbf, both
/// ways, days 0–59.
fn line() -> Line {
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

fn runs() -> Vec<Run> {
    through_run::runs::parse(RUNS).unwrap()
}

/// The pass over `base` and `feed`, applied; the timetable passes `check()` (apply checks it).
fn applied(base: &Timetable, feed: &Feed) -> (Timetable, Summary, Vec<(String, String)>) {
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

fn trip<'t>(t: &'t Timetable, id: &str) -> &'t Trip {
    t.trips
        .rows()
        .iter()
        .find(|trip| trip.id.as_str() == id)
        .unwrap_or_else(|| panic!("no trip {id}"))
}

fn names(t: &Timetable, trip: &Trip) -> Vec<String> {
    trip.calls
        .iter()
        .map(|call| t.places[call.place].name.to_string())
        .collect()
}

fn seconds(time: &str) -> i32 {
    let (hours, minutes) = time.split_once(':').unwrap();
    hours.parse::<i32>().unwrap() * 3600 + minutes.parse::<i32>().unwrap() * 60
}

/// The time a trip calls at the place named `name`.
fn seconds_at(t: &Timetable, trip: &Trip, name: &str) -> i32 {
    trip.calls
        .iter()
        .find(|call| &*t.places[call.place].name == name)
        .and_then(|call| call.departure.get().or(call.arrival.get()))
        .unwrap()
        .seconds()
}

fn running(t: &Timetable, trip: &Trip) -> DateSet {
    t.services.get(trip.service)
}

fn codes(diagnostics: &[(String, String)], code: &str) -> usize {
    diagnostics.iter().filter(|(c, _)| c == code).count()
}

#[test]
fn thru_r001_the_runs_file_reads_and_rejects_duplicates() {
    let runs = runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].foreign.route, "360");
    let twice = format!("{RUNS}{RUNS}");
    assert!(through_run::runs::parse(&twice).is_err());
    assert_eq!(Policy::builtin().maximum_time_difference_seconds, 60);
}

#[test]
fn thru_r001_another_agencys_line_or_a_trip_passing_the_join_is_not_a_foreign_part() {
    let line = line();
    // `other` is another agency's 360; `through` passes the join.
    let stop_times = format!(
        "{}through,10:30:00,10:30:00,post,1\nthrough,10:40:00,10:40:00,alt,2\n\
         through,11:00:00,11:00:00,dip,3\n",
        outbound("x", "11:30")
    );
    let feed = feed(
        &[
            ("x", "other", "s1", "Dresden"),
            ("through", "r", "s1", "Dippoldiswalde"),
        ],
        &stop_times,
    );
    let (t, summary, diagnostics) = applied(&line.base.t, &feed);
    assert_eq!(summary.foreign_trips, 0);
    assert_eq!(codes(&diagnostics, "through_run_unmatched"), 1);
    assert_eq!(t.trips.len(), line.base.t.trips.len());
}

#[test]
fn thru_r002_a_foreign_trip_off_at_the_outer_end_does_not_pair() {
    let line = line();
    let feed = feed(&[("f1", "r", "s1", "Dresden")], &outbound("f1", "11:35"));
    let (t, summary, diagnostics) = applied(&line.base.t, &feed);
    assert_eq!(summary.paired_trips, 0);
    // Both ways: the homeward trip has no partner in this feed either.
    assert_eq!(codes(&diagnostics, "through_run_unpaired"), 2);
    assert_eq!(t.trips[line.outward].calls.len(), 5);
}

#[test]
fn thru_r002_two_partners_on_a_day_pair_neither() {
    let line = line();
    // f2 ends at Kipsdorf rather than Postplatz: both fit the national trip equally well.
    let other_end = "f2,10:40:00,10:40:00,alt,1\nf2,11:00:00,11:00:00,dip,2\n\
         f2,11:30:00,11:30:00,hbf,3\nf2,11:40:00,11:40:00,kip,4\n";
    let stop_times = format!("{}{other_end}", outbound("f1", "11:30"));
    let feed = feed(
        &[("f1", "r", "s1", "Dresden"), ("f2", "r", "s2", "Dresden")],
        &stop_times,
    );
    let (t, summary, diagnostics) = applied(&line.base.t, &feed);
    assert_eq!(summary.ambiguous_trips, 1);
    assert_eq!(codes(&diagnostics, "through_run_ambiguous"), 1);
    // Days 14–27 have f1 alone: they pair.
    assert_eq!(summary.added_trips, 1);
    let added = t
        .trips
        .rows()
        .iter()
        .find(|trip| trip.id.as_str().starts_with("jdf:through:"))
        .unwrap();
    assert_eq!(running(&t, added), days(14..28));
}

#[test]
fn thru_r002_the_same_run_twice_on_a_day_is_one_partner() {
    let line = line();
    let stop_times = format!("{}{}", outbound("f1", "11:30"), outbound("f2", "11:30"));
    let feed = feed(
        &[("f1", "r", "s1", "Dresden"), ("f2", "r", "s2", "Dresden")],
        &stop_times,
    );
    let (t, summary, diagnostics) = applied(&line.base.t, &feed);
    assert_eq!(codes(&diagnostics, "through_run_ambiguous"), 0);
    assert_eq!(summary.added_trips, 1);
    let part = ids::part(&line.base.t.trips[line.outward].id, &days(0..28));
    assert_eq!(running(&t, trip(&t, part.as_str())), days(0..28));
}

#[test]
fn thru_r002_a_foreign_part_starting_after_the_national_trip_does_not_pair() {
    // DELFI runs some days only Dippoldiswalde – Altenberg: pairing it would lose Dresden.
    let line = line();
    let stop_times = "late,12:30:00,12:30:00,dip,1\nlate,12:50:00,12:50:00,alt,2\n";
    let feed = feed(&[("late", "r", "s1", "Altenberg")], stop_times);
    let (t, summary, _) = applied(&line.base.t, &feed);
    assert_eq!(summary.paired_trips, 0);
    assert_eq!(t.trips[line.homeward].calls.len(), 5);
}

/// Line 001398 Dresden,Hbf 12:00 – Dippoldiswalde 12:30 – Kipsdorf 12:40 – Altenberg 12:50 –
/// Teplice 13:30, days 0–59.
fn via_kipsdorf() -> Base {
    let mut base = Base::new();
    let teplice = base.place(1, "Teplice,Hlavní nádraží", Some((50.64, 13.82)));
    let altenberg = base.place(3, "Altenberg,Bahnhof", Some((50.76, 13.75)));
    let kipsdorf = base.place(6, "Kurort Kipsdorf,Bahnhof", Some((50.81, 13.70)));
    let dippoldiswalde = base.place(4, "Dippoldiswalde,Busbahnhof", Some((50.89, 13.67)));
    let dresden = base.place(5, "Dresden,Hbf", Some((51.04, 13.73)));
    for place in [altenberg, kipsdorf, dippoldiswalde, dresden] {
        base.t.places[place].country = Some("D".into());
    }
    let route = base.route("001398", "398", Mode::Bus);
    base.trip(
        route,
        days(0..60),
        &[
            (dresden, "12:00"),
            (dippoldiswalde, "12:30"),
            (kipsdorf, "12:40"),
            (altenberg, "12:50"),
            (teplice, "13:30"),
        ],
    );
    base
}

#[test]
fn thru_r002_a_part_starting_minutes_after_the_national_trip_still_covers_it() {
    // DELFI starts at Dresden Hbf at 12:06 where the timetable has 12:00; the rest agrees.
    let late = "f2,12:06:00,12:06:00,hbf,1\nf2,12:30:00,12:30:00,dip,2\n\
         f2,12:40:00,12:40:00,kip,3\nf2,12:50:00,12:50:00,alt,4\n";
    let feed = feed(&[("f2", "r", "s1", "Altenberg")], late);
    let (_, summary, _) = applied(&via_kipsdorf().t, &feed);
    assert_eq!(summary.paired_trips, 1);
}

#[test]
fn thru_r002_an_outer_time_off_by_minutes_still_pairs_on_the_other_shared_times() {
    // DELFI's Dresden Hbf is three minutes off the timetable's; the stops after it agree.
    let off_at_hbf = "f2,11:50:00,11:50:00,post,1\nf2,12:03:00,12:03:00,hbf2,2\n\
         f2,12:30:00,12:30:00,dip,3\nf2,12:40:00,12:40:00,kip,4\n\
         f2,12:50:00,12:50:00,alt,5\n";
    let feed = feed(&[("f2", "r", "s1", "Altenberg")], off_at_hbf);
    // Line 001398 with Dippoldiswalde as the only other German call: one shared time is not
    // enough.
    let (_, summary, _) = applied(&line().base.t, &feed);
    assert_eq!(summary.paired_trips, 0);
    // With Kipsdorf as well, two are.
    let base = via_kipsdorf();
    let (_, summary, _) = applied(&base.t, &feed);
    assert_eq!(summary.paired_trips, 1);
}

#[test]
fn thru_r001_a_national_trip_with_calls_abroad_on_both_sides_is_not_selected() {
    let mut line = line();
    for &place in &line.places[..2] {
        line.base.t.places[place].country = Some("D".into());
    }
    let feed = feed(&[("f1", "r", "s1", "Dresden")], &outbound("f1", "11:30"));
    let (_, summary, _) = applied(&line.base.t, &feed);
    assert_eq!(summary.national_trips, 0);
}

#[test]
fn thru_r002_a_foreign_trip_on_the_national_trips_domestic_side_does_not_pair() {
    // Ends at Altenberg at 10:40 and shares minutes with the Czech calls (10:00, 10:20): the
    // national trip arrives from Teplice, not from Dresden.
    let line = line();
    let stop_times = "f1,10:00:00,10:00:00,post,1\nf1,10:20:00,10:20:00,dip,2\n\
         f1,10:40:00,10:40:00,alt,3\n";
    let feed = feed(&[("f1", "r", "s1", "Altenberg")], stop_times);
    let (_, summary, _) = applied(&line.base.t, &feed);
    assert_eq!(summary.paired_trips, 0);
}

#[test]
fn thru_r002_the_nearest_of_two_partners_on_a_day_pairs() {
    // f2 is a minute off at Dippoldiswalde: f1 fits better and pairs every day.
    let line = line();
    let near = outbound("f1", "11:30");
    let off = "f2,10:40:00,10:40:00,alt,1\nf2,11:01:00,11:01:00,dip,2\n\
         f2,11:30:00,11:30:00,hbf,3\nf2,11:40:00,11:40:00,post,4\n";
    let feed = feed(
        &[("f1", "r", "s1", "Dresden"), ("f2", "r", "s1", "Dresden")],
        &format!("{near}{off}"),
    );
    let (t, summary, diagnostics) = applied(&line.base.t, &feed);
    assert_eq!(codes(&diagnostics, "through_run_ambiguous"), 0);
    assert_eq!(summary.added_trips, 1);
    let added = t
        .trips
        .rows()
        .iter()
        .find(|trip| trip.id.as_str().starts_with("jdf:through:"))
        .unwrap();
    assert_eq!(
        seconds_at(&t, added, "Dippoldiswalde Busbahnhof"),
        seconds("11:00")
    );
}

/// Altenberg 10:40 → Dippoldiswalde 11:00 as `f1`, then `f2` from Dippoldiswalde at `leaves` to
/// Dresden Hbf 11:30 and Postplatz.
fn split_at_dippoldiswalde(leaves: &str) -> String {
    format!(
        "f1,10:40:00,10:40:00,alt,1\nf1,10:58:00,10:58:00,dip,2\n\
         f2,{leaves}:00,{leaves}:00,dip,1\nf2,11:30:00,11:30:00,hbf,2\n\
         f2,11:40:00,11:40:00,post,3\n"
    )
}

#[test]
fn thru_r007_a_run_split_abroad_pairs_as_two_legs_with_a_timed_change() {
    let line = line();
    let feed = feed(
        &[
            ("f1", "r", "s1", "Dippoldiswalde"),
            ("f2", "r", "s1", "Dresden"),
        ],
        &split_at_dippoldiswalde("11:00"),
    );
    let (t, summary, diagnostics) = applied(&line.base.t, &feed);
    assert_eq!(
        (summary.paired_trips, summary.added_trips, summary.changes),
        (1, 2, 1)
    );
    assert_eq!(codes(&diagnostics, "through_run_change"), 1);
    let part = ids::part(&line.base.t.trips[line.outward].id, &days(0..28));
    let joining = ids::trip("001398-360", &part);
    let first = trip(&t, joining.as_str());
    let second = trip(&t, ids::leg(&joining, 1).as_str());
    assert_eq!(running(&t, second), days(0..28));
    let names = |trip: &Trip| -> Vec<String> {
        trip.calls
            .iter()
            .map(|call| t.places[call.place].name.to_string())
            .collect()
    };
    assert_eq!(
        names(first),
        ["Altenberg,Bahnhof", "Dippoldiswalde Busbahnhof"]
    );
    assert_eq!(
        names(second),
        [
            "Dippoldiswalde Busbahnhof",
            "Dresden Hauptbahnhof",
            "Dresden Postplatz"
        ]
    );
    let first_id = t
        .trips
        .iter()
        .find(|(_, trip)| trip.id == joining)
        .unwrap()
        .0;
    let change: Vec<&Transfer> = t
        .transfers
        .iter()
        .filter(|transfer| transfer.from_trip == Some(first_id))
        .collect();
    assert_eq!(change.len(), 1);
    assert_eq!(
        (change[0].kind, change[0].minimum_time),
        (TransferKind::Timed, Some(0))
    );
    assert!(change[0].from.is_some() && change[0].from == change[0].to);
}

#[test]
fn thru_r007_a_direct_trip_fits_better_than_a_change() {
    let line = line();
    let stop_times = format!(
        "{}{}",
        split_at_dippoldiswalde("11:00"),
        outbound("f3", "11:30")
    );
    let feed = feed(
        &[
            ("f1", "r", "s1", "Dippoldiswalde"),
            ("f2", "r", "s1", "Dresden"),
            ("f3", "r", "s1", "Dresden"),
        ],
        &stop_times,
    );
    let (_, summary, diagnostics) = applied(&line.base.t, &feed);
    assert_eq!((summary.added_trips, summary.changes), (1, 0));
    assert_eq!(codes(&diagnostics, "through_run_ambiguous"), 0);
}

#[test]
fn thru_r007_a_wait_past_the_policy_is_no_change() {
    let line = line();
    // Ten minutes at Dippoldiswalde; f2 is then a quarter of an hour off the timetable anyway,
    // so the outward trip stays whole.
    let feed = feed(
        &[
            ("f1", "r", "s1", "Dippoldiswalde"),
            ("f2", "r", "s1", "Dresden"),
        ],
        &split_at_dippoldiswalde("11:08"),
    );
    let (_, summary, _) = applied(&line.base.t, &feed);
    assert_eq!((summary.paired_trips, summary.changes), (0, 0));
}

#[test]
fn thru_r003_days_past_the_feed_keep_the_whole_trip() {
    let line = line();
    let feed = feed(&[("f1", "r", "s1", "Dresden")], &outbound("f1", "11:30"));
    let (t, summary, diagnostics) = applied(&line.base.t, &feed);
    let whole = &t.trips[line.outward];
    assert_eq!(running(&t, whole), days(28..60));
    assert_eq!(whole.calls.len(), 5);
    assert_eq!(codes(&diagnostics, "through_run_beyond_feed"), 2);
    assert_eq!(
        codes(&diagnostics, "through_run_unpaired"),
        1,
        "homeward has no partner"
    );
    assert_eq!(summary.beyond_feed_trips, 2);
    let part_id = ids::part(&whole.id, &days(0..28));
    let part = trip(&t, part_id.as_str());
    assert_eq!(running(&t, part), days(0..28));
}

#[test]
fn thru_r003_one_run_under_several_foreign_ids_is_one_part() {
    let line = line();
    let stop_times = format!(
        "{}{}",
        outbound("week1", "11:30"),
        outbound("week2", "11:30")
    );
    let feed = feed(
        &[
            ("week1", "r", "s2", "Dresden"),
            ("week2", "r", "s3", "Dresden"),
        ],
        &stop_times,
    );
    let (t, summary, _) = applied(&line.base.t, &feed);
    assert_eq!(summary.added_trips, 1);
    let part_id = ids::part(&line.base.t.trips[line.outward].id, &days(0..28));
    assert_eq!(running(&t, trip(&t, part_id.as_str())), days(0..28));
}

#[test]
fn thru_r003_a_trip_paired_every_day_is_cut_in_place() {
    let mut line = line();
    let service = line.base.t.services.intern(days(0..28));
    line.base.t.trips[line.outward].service = service;
    let feed = feed(&[("f1", "r", "s1", "Dresden")], &outbound("f1", "11:30"));
    let (t, _, _) = applied(&line.base.t, &feed);
    assert_eq!(t.trips.len(), line.base.t.trips.len() + 1);
    assert_eq!(t.trips[line.outward].calls.len(), 3);
}

#[test]
fn thru_r004_r005_the_national_part_ends_and_the_foreign_part_starts_at_the_join() {
    let line = line();
    let stop_times = format!("{}{}", outbound("f1", "11:30"), inbound("f2"));
    let feed = feed(
        &[
            ("f1", "r", "s1", "Dresden Postplatz"),
            ("f2", "r", "s1", "Altenberg"),
        ],
        &stop_times,
    );
    let (t, summary, _) = applied(&line.base.t, &feed);
    assert_eq!(summary.paired_trips, 2);
    assert_eq!(summary.added_trips, 2);
    let outward_id = ids::part(&line.base.t.trips[line.outward].id, &days(0..28));
    let outward = trip(&t, outward_id.as_str());
    assert_eq!(
        names(&t, outward),
        ["Teplice,Hlavní nádraží", "Dubí,kostel", "Altenberg,Bahnhof"]
    );
    let foreign = trip(&t, ids::trip("001398-360", &outward_id).as_str());
    assert_eq!(
        names(&t, foreign),
        [
            "Altenberg,Bahnhof",
            "Dippoldiswalde Busbahnhof",
            "Dresden Hauptbahnhof",
            "Dresden Postplatz"
        ]
    );
    // The join call is the national one.
    assert_eq!(foreign.calls[0].place, line.places[2]);
    assert_eq!(
        foreign.calls[0].boarding_point,
        outward.calls[2].boarding_point
    );
    assert_eq!(running(&t, foreign), days(0..28));
    assert_eq!(
        t.strings.get_opt(foreign.headsign),
        Some("Dresden Postplatz")
    );
    let route = &t.routes[foreign.route];
    assert_eq!(route.short_name.as_deref(), Some("360"));
    assert_eq!(route.id, ids::route("001398", "360"));
    assert_eq!(route.agency, t.routes[outward.route].agency);
    // A stop name is one place, at the centre of the feed's stops of that name.
    let hbf = &t.places[foreign.calls[2].place];
    assert_eq!(hbf.id, ids::place("001398-360", "Dresden Hauptbahnhof"));
    assert_eq!(hbf.country.as_deref(), Some("DE"));
    let position = hbf.position.unwrap();
    assert!((position.coord.lat - 51.041).abs() < 1e-9);
    let homeward_id = ids::part(&line.base.t.trips[line.homeward].id, &days(0..28));
    let homeward = trip(&t, homeward_id.as_str());
    assert_eq!(
        names(&t, homeward),
        ["Altenberg,Bahnhof", "Dubí,kostel", "Teplice,Hlavní nádraží"]
    );
    let inbound = trip(&t, ids::trip("001398-360", &homeward_id).as_str());
    assert_eq!(inbound.calls[1].place, foreign.calls[2].place);
    assert_eq!(inbound.calls.last().unwrap().place, line.places[2]);
}

#[test]
fn thru_r006_the_parts_are_linked_in_seat_in_running_order() {
    let line = line();
    let stop_times = format!("{}{}", outbound("f1", "11:30"), inbound("f2"));
    let feed = feed(
        &[("f1", "r", "s1", "Dresden"), ("f2", "r", "s1", "Altenberg")],
        &stop_times,
    );
    let (t, _, _) = applied(&line.base.t, &feed);
    let id_of = |trip: Option<TripId>| t.trips[trip.unwrap()].id.as_str().to_owned();
    let links: Vec<(String, String)> = t
        .transfers
        .iter()
        .filter(|transfer: &&Transfer| transfer.kind == TransferKind::InSeat)
        .map(|transfer| (id_of(transfer.from_trip), id_of(transfer.to_trip)))
        .collect();
    let outward = ids::part(&line.base.t.trips[line.outward].id, &days(0..28));
    let homeward = ids::part(&line.base.t.trips[line.homeward].id, &days(0..28));
    assert_eq!(
        links,
        [
            (
                outward.as_str().to_owned(),
                ids::trip("001398-360", &outward).as_str().to_owned()
            ),
            (
                ids::trip("001398-360", &homeward).as_str().to_owned(),
                homeward.as_str().to_owned()
            ),
        ]
    );
}

#[test]
fn every_rule_is_a_heading_of_the_through_run_inventory() {
    let inventory = include_str!("../../../docs/rules/through-runs.md");
    for rule in through_run::RULES {
        assert!(
            inventory.contains(&format!("#### {} ", rule.id)),
            "{} has no heading in docs/rules/through-runs.md",
            rule.id
        );
    }
}
