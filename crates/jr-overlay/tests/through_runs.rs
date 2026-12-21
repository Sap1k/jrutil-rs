//! Through runs (THRU-R001, R002, R007): which national trips and foreign parts pair.

mod support;

use jr_model::identity::through_run as ids;
use jr_model::timetable::{Mode, Transfer, TransferKind, Trip};
use jr_overlay::through_run::{self, Policy};
use support::through_runs::*;
use support::*;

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
        "{}through,10:30:00,10:30:00,de:14612:37,1\nthrough,10:40:00,10:40:00,de:14628:1770:2:7,2\n\
         through,11:00:00,11:00:00,de:14628:1400:0:4,3\n",
        outbound("x", "11:30")
    );
    let feed = foreign_feed(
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
    let feed = foreign_feed(&[("f1", "r", "s1", "Dresden")], &outbound("f1", "11:35"));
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
    let other_end = "f2,10:40:00,10:40:00,de:14628:1770:2:7,1\nf2,11:00:00,11:00:00,de:14628:1400:0:4,2\n\
         f2,11:30:00,11:30:00,de:14612:28:1:5,3\nf2,11:40:00,11:40:00,de:14628:1790,4\n";
    let stop_times = format!("{}{other_end}", outbound("f1", "11:30"));
    let feed = foreign_feed(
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
        .find(|trip| trip.id.as_str().ends_with(":360"))
        .unwrap();
    assert_eq!(running(&t, added), days(14..28));
}

#[test]
fn thru_r002_the_same_run_twice_on_a_day_is_one_partner() {
    let line = line();
    let stop_times = format!("{}{}", outbound("f1", "11:30"), outbound("f2", "11:30"));
    let feed = foreign_feed(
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
    let stop_times =
        "late,12:30:00,12:30:00,de:14628:1400:0:4,1\nlate,12:50:00,12:50:00,de:14628:1770:2:7,2\n";
    let feed = foreign_feed(&[("late", "r", "s1", "Altenberg")], stop_times);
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
    let late = "f2,12:06:00,12:06:00,de:14612:28:1:5,1\nf2,12:30:00,12:30:00,de:14628:1400:0:4,2\n\
         f2,12:40:00,12:40:00,de:14628:1790,3\nf2,12:50:00,12:50:00,de:14628:1770:2:7,4\n";
    let feed = foreign_feed(&[("f2", "r", "s1", "Altenberg")], late);
    let (_, summary, _) = applied(&via_kipsdorf().t, &feed);
    assert_eq!(summary.paired_trips, 1);
}

#[test]
fn thru_r002_an_outer_time_off_by_minutes_still_pairs_on_the_other_shared_times() {
    // DELFI's Dresden Hbf is three minutes off the timetable's; the stops after it agree.
    let off_at_hbf = "f2,11:50:00,11:50:00,de:14612:37,1\nf2,12:03:00,12:03:00,de:14612:28:1:6_G,2\n\
         f2,12:30:00,12:30:00,de:14628:1400:0:4,3\nf2,12:40:00,12:40:00,de:14628:1790,4\n\
         f2,12:50:00,12:50:00,de:14628:1770:2:7,5\n";
    let feed = foreign_feed(&[("f2", "r", "s1", "Altenberg")], off_at_hbf);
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
    let feed = foreign_feed(&[("f1", "r", "s1", "Dresden")], &outbound("f1", "11:30"));
    let (_, summary, _) = applied(&line.base.t, &feed);
    assert_eq!(summary.national_trips, 0);
}

#[test]
fn thru_r002_a_foreign_trip_on_the_national_trips_domestic_side_does_not_pair() {
    // Ends at Altenberg at 10:40 and shares minutes with the Czech calls (10:00, 10:20): the
    // national trip arrives from Teplice, not from Dresden.
    let line = line();
    let stop_times = "f1,10:00:00,10:00:00,de:14612:37,1\nf1,10:20:00,10:20:00,de:14628:1400:0:4,2\n\
         f1,10:40:00,10:40:00,de:14628:1770:2:7,3\n";
    let feed = foreign_feed(&[("f1", "r", "s1", "Altenberg")], stop_times);
    let (_, summary, _) = applied(&line.base.t, &feed);
    assert_eq!(summary.paired_trips, 0);
}

#[test]
fn thru_r002_the_nearest_of_two_partners_on_a_day_pairs() {
    // f2 is a minute off at Dippoldiswalde: f1 fits better and pairs every day.
    let line = line();
    let near = outbound("f1", "11:30");
    let off = "f2,10:40:00,10:40:00,de:14628:1770:2:7,1\nf2,11:01:00,11:01:00,de:14628:1400:0:4,2\n\
         f2,11:30:00,11:30:00,de:14612:28:1:5,3\nf2,11:40:00,11:40:00,de:14612:37,4\n";
    let feed = foreign_feed(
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
        .find(|trip| trip.id.as_str().ends_with(":360"))
        .unwrap();
    assert_eq!(
        seconds_at(&t, added, "Dippoldiswalde Busbahnhof"),
        seconds("11:00")
    );
}

#[test]
fn thru_r007_a_run_split_abroad_pairs_as_two_legs_with_a_timed_change() {
    let line = line();
    let feed = foreign_feed(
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
    let joining = ids::trip(&part, "360");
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
    let feed = foreign_feed(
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
    let feed = foreign_feed(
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
