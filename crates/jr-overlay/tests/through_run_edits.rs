//! Through runs (THRU-R003–R006, R008–R010): the edits of a paired national trip.

mod support;

use jr_geo::towns::TownPositions;
use jr_model::Coord;
use jr_model::identity::through_run as ids;
use jr_model::timetable::{Boarding, BoardingPointKind, Entity, Transfer, TransferKind, Trip};
use jr_model::{Date, TripId};
use support::through_runs::*;
use support::*;

#[test]
fn thru_r003_days_past_the_feed_keep_the_whole_trip() {
    let line = line();
    let feed = foreign_feed(&[("f1", "r", "s1", "Dresden")], &outbound("f1", "11:30"));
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
    let part_id = ids::part(&whole.id, None);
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
    let feed = foreign_feed(
        &[
            ("week1", "r", "s2", "Dresden"),
            ("week2", "r", "s3", "Dresden"),
        ],
        &stop_times,
    );
    let (t, summary, _) = applied_with(&line.base.t, &feed, None);
    assert_eq!(summary.added_trips, 1);
    let part_id = ids::part(&line.base.t.trips[line.outward].id, None);
    assert_eq!(running(&t, trip(&t, part_id.as_str())), days(0..28));
    // THRU-R008: the one leg carries each feed trip's ID on that trip's days.
    let keys: Vec<(&str, Date, Date)> = t
        .keys
        .iter()
        .filter(|key| key.namespace.as_str() == "delfi:gtfs_trip_id")
        .map(|key| (&*key.identifier, key.valid_from, key.valid_to))
        .collect();
    assert_eq!(
        keys,
        [("week1", day(0), day(13)), ("week2", day(14), day(27))]
    );
}

#[test]
fn thru_r003_a_trip_paired_every_day_is_named_like_any_other_part() {
    let mut line = line();
    let service = line.base.t.services.intern(days(0..28));
    line.base.t.trips[line.outward].service = service;
    let feed = foreign_feed(&[("f1", "r", "s1", "Dresden")], &outbound("f1", "11:30"));
    let (t, _, _) = applied(&line.base.t, &feed);
    let whole = &t.trips[line.outward];
    assert!(running(&t, whole).is_empty());
    let part = trip(&t, ids::part(&whole.id, None).as_str());
    assert_eq!(running(&t, part), days(0..28));
    assert_eq!(part.calls.len(), 3);
}

#[test]
fn thru_r004_r005_the_national_part_ends_and_the_foreign_part_starts_at_the_join() {
    let line = line();
    let stop_times = format!("{}{}", outbound("f1", "11:30"), inbound("f2"));
    let feed = foreign_feed(
        &[
            ("f1", "r", "s1", "Dresden Postplatz"),
            ("f2", "r", "s1", "Altenberg"),
        ],
        &stop_times,
    );
    let (t, summary, _) = applied(&line.base.t, &feed);
    assert_eq!(summary.paired_trips, 2);
    assert_eq!(summary.added_trips, 2);
    let outward_id = ids::part(&line.base.t.trips[line.outward].id, None);
    let outward = trip(&t, outward_id.as_str());
    assert_eq!(
        names(&t, outward),
        ["Teplice,Hlavní nádraží", "Dubí,kostel", "Altenberg,Bahnhof"]
    );
    let foreign = trip(&t, foreign_part(&outward_id).as_str());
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
    assert_eq!(
        (route.color.as_deref(), route.text_color.as_deref()),
        (Some("00695c"), Some("ffffff"))
    );
    // The foreign part is named after the national trip, its stops after the feed's.
    let national = &line.base.t.trips[line.outward].id;
    assert_eq!(foreign.id.as_str(), format!("{national}:360"));
    let points = |trip: &Trip| -> Vec<(String, BoardingPointKind, Option<String>)> {
        trip.calls
            .iter()
            .filter_map(|call| {
                let point = &t.boarding_points[call.boarding_point?];
                assert_eq!(point.place, call.place);
                let code = point.public_code.as_deref().map(str::to_owned);
                Some((point.id.to_string(), point.kind, code))
            })
            .collect()
    };
    let stand = |id: &str, code: &str| {
        let id = format!("delfi:stop:{id}");
        (id, BoardingPointKind::Post, Some(code.to_owned()))
    };
    let postplatz = (
        "delfi:stop:de:14612:37:unspecified".to_owned(),
        BoardingPointKind::Unspecified,
        None,
    );
    assert_eq!(
        points(foreign),
        [
            stand("de:14628:1400:0:4", "4"),
            stand("de:14612:28:1:5", "5"),
            postplatz.clone(),
        ]
    );
    // A station is one place, at the centre of its stands.
    let hbf = &t.places[foreign.calls[2].place];
    assert_eq!(hbf.id.as_str(), "delfi:stop:de:14612:28");
    assert_eq!(hbf.country.as_deref(), Some("DE"));
    let position = hbf.position.unwrap();
    assert!((position.coord.lat - 51.041).abs() < 1e-9);
    let homeward_id = ids::part(&line.base.t.trips[line.homeward].id, None);
    let homeward = trip(&t, homeward_id.as_str());
    assert_eq!(
        names(&t, homeward),
        ["Altenberg,Bahnhof", "Dubí,kostel", "Teplice,Hlavní nádraží"]
    );
    let inbound = trip(&t, foreign_part(&homeward_id).as_str());
    assert_eq!(inbound.calls[1].place, foreign.calls[2].place);
    assert_eq!(
        points(inbound),
        [
            postplatz,
            stand("de:14612:28:1:6", "6"),
            stand("de:14628:1400:0:4", "4"),
        ]
    );
    assert_eq!(inbound.calls.last().unwrap().place, line.places[2]);
}

#[test]
fn thru_r006_the_parts_are_linked_in_seat_in_running_order() {
    let line = line();
    let stop_times = format!("{}{}", outbound("f1", "11:30"), inbound("f2"));
    let feed = foreign_feed(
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
    let outward = ids::part(&line.base.t.trips[line.outward].id, None);
    let homeward = ids::part(&line.base.t.trips[line.homeward].id, None);
    assert_eq!(
        links,
        [
            (
                outward.as_str().to_owned(),
                foreign_part(&outward).as_str().to_owned()
            ),
            (
                foreign_part(&homeward).as_str().to_owned(),
                homeward.as_str().to_owned()
            ),
        ]
    );
}

#[test]
fn thru_r008_each_added_leg_is_keyed_by_its_feed_trip() {
    let line = line();
    let feed = foreign_feed(
        &[
            ("f1", "r", "s1", "Dippoldiswalde"),
            ("f2", "r", "s1", "Dresden"),
        ],
        &split_at_dippoldiswalde("11:00"),
    );
    let (t, summary, _) = applied_with(&line.base.t, &feed, None);
    assert_eq!(summary.keys_added, 2);
    let part = ids::part(&line.base.t.trips[line.outward].id, None);
    let joining = foreign_part(&part);
    let keyed: Vec<(String, String, Date, Date)> = t
        .keys
        .iter()
        .filter(|key| key.namespace.as_str() == "delfi:gtfs_trip_id")
        .map(|key| {
            let Entity::Trip(trip) = key.entity else {
                panic!("a trip key names a trip")
            };
            (
                key.identifier.to_string(),
                t.trips[trip].id.to_string(),
                key.valid_from,
                key.valid_to,
            )
        })
        .collect();
    assert_eq!(
        keyed,
        [
            ("f1".to_owned(), joining.to_string(), day(0), day(27)),
            (
                "f2".to_owned(),
                ids::leg(&joining, 1).to_string(),
                day(0),
                day(27)
            ),
        ]
    );
}

#[test]
fn thru_r005_the_legs_join_call_boards_as_the_national_one() {
    let line = line();
    let stop_times = format!("{}{}", outbound("f1", "11:30"), inbound("f2"));
    let feed = foreign_feed(
        &[("f1", "r", "s1", "Dresden"), ("f2", "r", "s1", "Altenberg")],
        &stop_times,
    );
    let (t, _, _) = applied(&line.base.t, &feed);
    let part = |national: TripId| ids::part(&line.base.t.trips[national].id, None);
    // The bus runs on at the join: the leg towards home may be boarded there, the leg abroad
    // left, as the national trip's call says.
    let homeward = trip(&t, foreign_part(&part(line.homeward)).as_str());
    let join = homeward.calls.last().unwrap();
    assert_eq!(
        (join.pickup, join.dropoff),
        (Boarding::Regular, Boarding::Regular)
    );
    let outward = trip(&t, foreign_part(&part(line.outward)).as_str());
    let join = &outward.calls[0];
    assert_eq!(
        (join.pickup, join.dropoff),
        (Boarding::Regular, Boarding::Regular)
    );
    // The far ends stay closed as the feed's ends.
    assert_eq!(outward.calls.last().unwrap().pickup, Boarding::None);
    assert_eq!(homeward.calls[0].dropoff, Boarding::None);
}

#[test]
fn thru_r005_every_call_of_a_leg_keeps_both_times() {
    let line = line();
    let stop_times = format!("{}{}", outbound("f1", "11:30"), inbound("f2"));
    let feed = foreign_feed(
        &[("f1", "r", "s1", "Dresden"), ("f2", "r", "s1", "Altenberg")],
        &stop_times,
    );
    let (t, _, _) = applied(&line.base.t, &feed);
    let part = |national: TripId| ids::part(&line.base.t.trips[national].id, None);
    for national in [line.outward, line.homeward] {
        let leg = trip(&t, foreign_part(&part(national)).as_str());
        // GTFS needs both times at a trip's first and last calls (gtfsclean refuses the feed).
        assert!(
            leg.calls
                .iter()
                .all(|c| c.arrival.get().is_some() && c.departure.get().is_some())
        );
    }
}

#[test]
fn thru_r009_r010_foreign_names_take_the_town_comma_and_both_parts_show_the_destination() {
    let mut line = line();
    let teplice = line.base.t.strings.intern("Teplice,Hlavní nádraží");
    line.base.t.trips[line.homeward].headsign = Some(teplice);
    let stop_times = format!("{}{}", outbound("f1", "11:30"), inbound("f2"));
    let feed = foreign_feed(
        &[("f1", "r", "s1", "Dresden"), ("f2", "r", "s1", "Altenberg")],
        &stop_times,
    );
    let towns = TownPositions::new([
        ("Dresden".into(), Some(Coord::new(13.738, 51.050))),
        ("Dippoldiswalde".into(), Some(Coord::new(13.670, 50.893))),
    ]);
    let (t, _, _) = applied_with(&line.base.t, &feed, Some(&towns));
    let part = |national: TripId| ids::part(&line.base.t.trips[national].id, None);
    let headsign = |trip: &Trip| t.strings.get_opt(trip.headsign).map(str::to_owned);

    // R009: the places are named in the Czech comma style; the IDs are the feed's.
    let outward_leg = trip(&t, foreign_part(&part(line.outward)).as_str());
    assert_eq!(
        names(&t, outward_leg),
        [
            "Altenberg,Bahnhof",
            "Dippoldiswalde,Busbahnhof",
            "Dresden,Hauptbahnhof",
            "Dresden,Postplatz"
        ]
    );
    let hbf = &t.places[outward_leg.calls[2].place];
    assert_eq!(hbf.id.as_str(), "delfi:stop:de:14612:28");

    // R010: abroad, the national part and the leg show where the bus ends, not the feed's
    // headsign or the national line's end.
    let outward = trip(&t, part(line.outward).as_str());
    assert_eq!(headsign(outward).as_deref(), Some("Dresden,Postplatz"));
    assert_eq!(headsign(outward_leg).as_deref(), Some("Dresden,Postplatz"));
    // Home, the leg shows the national trip's destination, not the join.
    let homeward_leg = trip(&t, foreign_part(&part(line.homeward)).as_str());
    assert_eq!(
        headsign(homeward_leg).as_deref(),
        Some("Teplice,Hlavní nádraží")
    );
    let homeward = trip(&t, part(line.homeward).as_str());
    assert_eq!(
        headsign(homeward).as_deref(),
        Some("Teplice,Hlavní nádraží")
    );

    // Without towns the names stay as the feed writes them.
    let (plain, _, _) = applied(&line.base.t, &feed);
    let leg = trip(&plain, foreign_part(&part(line.outward)).as_str());
    assert_eq!(names(&plain, leg)[1], "Dippoldiswalde Busbahnhof");
}
