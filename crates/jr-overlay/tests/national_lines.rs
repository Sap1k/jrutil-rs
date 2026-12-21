//! A source without national lines (OVL-R137) that keys only its trips (OVL-R138), writes
//! Czech stop names without diacritics (OVL-R139), publishes no route colours (OVL-R140), writes
//! stop names unlike the Czech comma style (OVL-R141) and names terminals its own way (OVL-R142),
//! calls at places instead of posts (OVL-R143), runs under foreign agencies (OVL-R144) and names what
//! it adds itself (OVL-R145): DELFI's shape, on small timetables.

mod support;

use jr_formats::geodata::synonyms;
use jr_geo::towns::TownPositions;
use jr_model::edit::Precedence;
use jr_model::identity::jdf;
use jr_model::timetable::{
    BindingMethod, BoardingPoint, BoardingPointKind, CoordSource, Entity, Mode, Tristate,
};
use jr_model::{Coord, Diagnostics, Timetable};
use jr_overlay::profile::{BaseProfile, SourceProfile};
use jr_overlay::{Overlaid, OverlayInput, SourceInput};
use support::*;

/// DELFI's profile with the test source's IDs.
fn delfi_like() -> SourceProfile {
    let text = include_str!("../../../policy/overlay/delfi.toml")
        .replace("\"delfi-gtfs\"", "\"test-gtfs\"");
    profile(&text)
}

fn applied(
    base: &Timetable,
    profile: &SourceProfile,
    feed: jr_formats::gtfs::Feed,
    towns: Option<&TownPositions>,
) -> (Timetable, Overlaid) {
    applied_with(base, profile, feed, towns, &mut Diagnostics::new())
}

fn applied_with(
    base: &Timetable,
    profile: &SourceProfile,
    feed: jr_formats::gtfs::Feed,
    towns: Option<&TownPositions>,
    diagnostics: &mut Diagnostics,
) -> (Timetable, Overlaid) {
    let base_profile = BaseProfile::road().unwrap();
    let synonyms: Vec<synonyms::Line> = synonym_lines();
    let overlaid = jr_overlay::overlay(
        OverlayInput {
            base,
            base_profile: &base_profile,
            sources: vec![SourceInput {
                profile,
                feed,
                overrides: Vec::new(),
            }],
            places: &[],
            synonyms: &synonyms,
            towns,
        },
        diagnostics,
    )
    .unwrap();
    let mut result = base.clone();
    let precedence = Precedence {
        position: vec![CoordSource::Overlay, CoordSource::Catalogue],
    };
    jr_model::apply(
        &mut result,
        overlaid.edits.clone(),
        &precedence,
        &mut Diagnostics::new(),
    )
    .unwrap();
    assert!(result.check().is_empty());
    (result, overlaid)
}

#[test]
fn ovl_r137_r138_a_source_without_national_lines_adds_its_own_trips_and_keys_the_matched_ones() {
    let mut base = Base::new();
    let places = four_places(&mut base);
    let route = base.route("100005", "5", Mode::Bus);
    let abc = |at: [&'static str; 3]| [(places[0], at[0]), (places[1], at[1]), (places[2], at[2])];
    let ten = base.trip(route, days(0..364), &abc(["10:00", "10:05", "10:10"]));
    let noon = base.trip(route, days(0..364), &abc(["12:00", "12:05", "12:10"]));
    base.serve(&[places[0], places[3]]);
    let profile = delfi_like();
    // The source's 5 runs the 10:00 trip a minute off at Beta and a 14:00 trip to Delta of its
    // own, both in the first week only; it does not run the 12:00 trip.
    let mut feed = trip_feed(
        &profile,
        &[("r", "5", 3)],
        &[("r", "s1", ""), ("r", "s2", "")],
        &[
            ("s1", "a", "10:00"),
            ("s1", "b", "10:06"),
            ("s1", "c", "10:10"),
            ("s2", "a", "14:00"),
            ("s2", "b", "14:05"),
            ("s2", "d", "14:15"),
        ],
        "",
    );
    feed.calendars[0].end_date = Some(day(6));
    let (t, overlaid) = applied(&base.t, &profile, feed, None);
    let week = days(0..7);

    // R137: the national line is not owned, so the 12:00 trip runs on; the matched 10:00 trip
    // stays whole, under its own ID, with the base's times.
    let summary = &overlaid.summary;
    assert_eq!(
        (
            summary.trips_retired,
            summary.trips_sliced,
            summary.trips_bound
        ),
        (0, 0, 0)
    );
    assert_eq!(t.services.get(t.trips[noon].service), days(0..364));
    assert_eq!(t.services.get(t.trips[ten].service), days(0..364));
    assert_eq!(t.trips[ten].id, base.t.trips[ten].id);
    assert_eq!(
        t.trips[ten].calls[1].departure.get().unwrap().seconds(),
        seconds("10:05")
    );
    // Only the unmatched trip is added, on a route of the source's own.
    assert_eq!(summary.trips_added, 1);
    let added = t
        .trips
        .iter()
        .find(|(_, trip)| trip.id.as_str().starts_with("delfi:trip:"))
        .map(|(id, _)| id)
        .unwrap();
    assert_eq!(t.services.get(t.trips[added].service), week);
    assert_ne!(t.trips[added].route, route);

    // R112 under R138: one trip key per source trip, the matched one on the national trip over
    // the source's days; no route, stop or call keys.
    let mut keys: Vec<(&str, Entity, BindingMethod)> = t
        .keys
        .iter()
        .filter(|key| key.namespace.as_str().starts_with("delfi:"))
        .map(|key| {
            assert_eq!(key.namespace.as_str(), "delfi:gtfs_trip_id");
            assert_eq!((key.valid_from, key.valid_to), (day(0), day(6)));
            (&*key.identifier, key.entity, key.binding)
        })
        .collect();
    keys.sort_by_key(|key| key.0);
    assert_eq!(
        keys,
        [
            ("s1", Entity::Trip(ten), BindingMethod::StructuralMatch),
            (
                "s2",
                Entity::Trip(added),
                BindingMethod::AuthoritativeSourceTripSet
            ),
        ]
    );
    assert!(t.call_keys.is_empty());
}

#[test]
fn ovl_r140_a_route_without_colours_takes_the_profiles_default_colours() {
    let mut base = Base::new();
    let places = four_places(&mut base);
    base.serve(&places);
    let colours = |profile: &SourceProfile| {
        // Line 7 states no colour, line 8 a background only; neither is in the base.
        let mut feed = trip_feed(
            profile,
            &[("r7", "7", 3), ("r8", "8", 3)],
            &[("r7", "s7", ""), ("r8", "s8", "")],
            &[
                ("s7", "a", "10:00"),
                ("s7", "b", "10:05"),
                ("s8", "c", "11:00"),
                ("s8", "d", "11:05"),
            ],
            "",
        );
        feed.routes[1].route_color = Some("123456".into());
        let (t, _) = applied(&base.t, profile, feed, None);
        let mut routes: Vec<(String, Option<String>, Option<String>)> = t
            .routes
            .iter()
            .filter(|(_, route)| route.id.as_str().starts_with("delfi:route:"))
            .map(|(_, route)| {
                (
                    route.short_name.as_deref().unwrap_or_default().to_owned(),
                    route.color.as_deref().map(str::to_owned),
                    route.text_color.as_deref().map(str::to_owned),
                )
            })
            .collect();
        routes.sort();
        routes
    };
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(
        colours(&delfi_like()),
        [
            ("7".to_owned(), some("00695c"), some("ffffff")),
            ("8".to_owned(), some("123456"), None),
        ]
    );
    let mut plain = delfi_like();
    plain.routes.default_colours = None;
    assert_eq!(
        colours(&plain),
        [
            ("7".to_owned(), None, None),
            ("8".to_owned(), some("123456"), None),
        ]
    );
    let upper = include_str!("../../../policy/overlay/delfi.toml").replace("00695c", "00695C");
    assert!(SourceProfile::parse(&upper).is_err());
}

#[test]
fn ovl_r141_a_native_stop_name_takes_the_town_comma() {
    // The base knows Alfa and Beta only; the source's Gama and Delta stops become its own.
    let mut base = Base::new();
    let places = four_places(&mut base);
    base.serve(&places[..2]);
    let feed_with = |profile: &SourceProfile| {
        let mut feed = trip_feed(
            profile,
            &[("r", "7", 3)],
            &[("r", "s", "")],
            &[("s", "c", "10:00"), ("s", "d", "10:05")],
            "",
        );
        for stop in &mut feed.stops {
            stop.stop_name = Some(match &*stop.stop_id {
                "c" => "Gama Nadrazi".into(),
                "d" => "Delta, Mitte".into(),
                _ => stop.stop_name.clone().unwrap(),
            });
        }
        feed
    };
    let towns = TownPositions::new([
        ("Gama".into(), Some(Coord::new(14.0, 50.02))),
        ("Delta".into(), Some(Coord::new(14.0, 50.03))),
    ]);
    let native = |t: &Timetable| {
        let mut names: Vec<String> = t
            .places
            .iter()
            .filter(|(_, place)| place.id.as_str().starts_with("delfi:stop:"))
            .map(|(_, place)| place.name.to_string())
            .collect();
        names.sort();
        names
    };
    let profile = delfi_like();
    let (t, _) = applied(&base.t, &profile, feed_with(&profile), Some(&towns));
    assert_eq!(native(&t), ["Delta,Mitte", "Gama,Nadrazi"]);
    // A profile without the setting keeps the feed's names.
    let mut plain = delfi_like();
    plain.stops.town_comma = None;
    let (t, _) = applied(&base.t, &plain, feed_with(&plain), Some(&towns));
    assert_eq!(native(&t), ["Delta, Mitte", "Gama Nadrazi"]);
}

#[test]
fn ovl_r142_an_added_trip_shows_its_terminal_as_the_national_timetable_does() {
    // The base knows Alfa and Běta, the latter's position estimated; DELFI-like, the source
    // writes Beta, and Gama is its own.
    let mut base = Base::new();
    let alfa = base.place(1, "Alfa", Some((50.0, 14.0)));
    let beta = base.estimated_place(2, "Běta", (50.01, 14.0));
    base.serve(&[alfa, beta]);
    let towns = TownPositions::new([("Gama".into(), Some(Coord::new(14.0, 50.02)))]);
    let headsigns = |profile: &SourceProfile| {
        let mut feed = trip_feed(
            profile,
            &[("r", "7", 3)],
            &[("r", "to-beta", ""), ("r", "to-gama", "")],
            &[
                ("to-beta", "a", "10:00"),
                ("to-beta", "b", "10:05"),
                ("to-gama", "a", "11:00"),
                ("to-gama", "c", "11:05"),
            ],
            "",
        );
        feed.trips[0].trip_headsign = Some("Beta, Somewhere".into());
        feed.trips[1].trip_headsign = Some("Gama".into());
        for stop in &mut feed.stops {
            if &*stop.stop_id == "c" {
                stop.stop_name = Some("Gama Nadrazi".into());
            }
        }
        let (t, _) = applied(&base.t, profile, feed, Some(&towns));
        let mut added: Vec<(String, Option<String>)> = t
            .trips
            .iter()
            .filter(|(_, trip)| trip.id.as_str().starts_with("delfi:trip:"))
            .map(|(_, trip)| {
                let last = trip.calls.last().unwrap();
                (
                    t.places[last.place].name.to_string(),
                    t.strings.get_opt(trip.headsign).map(str::to_owned),
                )
            })
            .collect();
        added.sort();
        added
    };
    let some = |text: &str| Some(text.to_owned());
    // The base place's name for a stop the base knows, without the estimate's ` [?]` as JDF
    // writes headsigns; the R141 name for the source's own.
    assert_eq!(
        headsigns(&delfi_like()),
        [
            ("Běta".to_owned(), some("Běta")),
            ("Gama,Nadrazi".to_owned(), some("Gama,Nadrazi")),
        ]
    );
    let mut plain = delfi_like();
    plain.trips.terminal_headsigns = false;
    assert_eq!(
        headsigns(&plain),
        [
            ("Běta".to_owned(), some("Beta, Somewhere")),
            ("Gama,Nadrazi".to_owned(), some("Gama")),
        ]
    );
}

#[test]
fn ovl_r143_an_added_call_at_a_base_place_boards_at_its_unspecified_point() {
    // National calls without a post use Alfa's point; Beta has none; Gama is the source's own.
    let mut base = Base::new();
    let places = four_places(&mut base);
    base.serve(&places[..2]);
    let known = base.t.boarding_points.push(BoardingPoint {
        id: jdf::unspecified_point(&base.t.places[places[0]].id),
        place: places[0],
        kind: BoardingPointKind::Unspecified,
        public_code: None,
        source_code: None,
        source_name: None,
        description: None,
        position: None,
        wheelchair_boarding: Tristate::Unknown,
    });
    let profile = delfi_like();
    let feed = trip_feed(
        &profile,
        &[("r", "7", 3)],
        &[("r", "s", "")],
        &[
            ("s", "a", "10:00"),
            ("s", "b", "10:05"),
            ("s", "c", "10:10"),
        ],
        "",
    );
    let (t, _) = applied(&base.t, &profile, feed, None);
    let (_, trip) = t
        .trips
        .iter()
        .find(|(_, trip)| trip.id.as_str().starts_with("delfi:trip:"))
        .unwrap();
    let points: Vec<Option<&str>> = trip
        .calls
        .iter()
        .map(|call| {
            call.boarding_point.map(|id| {
                assert_eq!(t.boarding_points[id].place, call.place);
                t.boarding_points[id].id.as_str()
            })
        })
        .collect();
    assert_eq!(trip.calls[0].boarding_point, Some(known));
    assert_eq!(
        points,
        [
            Some("jdf:stop:1:unspecified"),
            Some("jdf:stop:2:unspecified"),
            None
        ]
    );
}

#[test]
fn ovl_r144_an_added_agency_takes_the_bases_timezone() {
    let mut base = Base::new();
    let places = four_places(&mut base);
    base.serve(&places);
    let profile = delfi_like();
    // Berlin keeps Czech time; London does not, which is said.
    for (zone, warnings) in [("Europe/Berlin", 0), ("Europe/London", 1)] {
        let mut feed = trip_feed(
            &profile,
            &[("r", "7", 3)],
            &[("r", "s", "")],
            &[("s", "a", "10:00"), ("s", "b", "10:05")],
            "",
        );
        feed.agencies[0].agency_timezone = Some(zone.into());
        let mut diagnostics = Diagnostics::new();
        let (t, _) = applied_with(&base.t, &profile, feed, None, &mut diagnostics);
        assert_eq!(t.agencies.len(), 2);
        assert!(
            t.agencies
                .iter()
                .all(|(_, a)| &*a.timezone == "Europe/Prague")
        );
        assert_eq!(
            diagnostics
                .iter()
                .filter(|d| &*d.code == "overlay_agency_timezone")
                .count(),
            warnings
        );
    }
}

/// Base line `5`: Petrovice,konečná and Tisá,škola 1 km apart, one trip daily.
fn czech_base() -> Timetable {
    let mut base = Base::new();
    let a = base.place(1, "Petrovice,konečná", Some((50.0, 14.0)));
    let b = base.place(2, "Tisá,škola", Some((50.009, 14.0)));
    let route = base.route("100005", "5", Mode::Bus);
    base.trip(route, days(0..364), &[(a, "10:00"), (b, "10:05")]);
    base.t
}

/// The same stops as DELFI writes them, in ASCII and 40 m off: beyond R043's 25 m.
fn ascii_feed(profile: &SourceProfile) -> jr_formats::gtfs::Feed {
    let off = 40.0 / 111_195.0;
    let stops = format!(
        "stop_id,stop_name,stop_lat,stop_lon\na,Petrovice Konecna,{},14.0\nb,\"Tisa, skola\",{},14.0\n",
        50.0 + off,
        50.009 + off
    );
    feed(
        profile,
        &[
            ("agency.txt", AGENCY),
            (
                "routes.txt",
                "route_id,agency_id,route_short_name,route_type\nr,a,217,3\n",
            ),
            ("trips.txt", "route_id,service_id,trip_id\nr,s,t1\n"),
            ("stops.txt", &stops),
            (
                "stop_times.txt",
                "trip_id,arrival_time,departure_time,stop_id,stop_sequence\n\
t1,11:00:00,11:00:00,a,1\nt1,11:05:00,11:05:00,b,2\n",
            ),
            ("calendar.txt", CALENDAR),
        ],
    )
}

#[test]
fn ovl_r139_a_source_without_diacritics_finds_the_national_place_by_its_folded_name() {
    let base = czech_base();
    let base_profile = BaseProfile::road().unwrap();
    let synonyms = synonym_lines();
    let folding = delfi_like();
    let mut exact = delfi_like();
    exact.stops.fold_diacritics = false;
    for (profile, expected) in [(&folding, ["jdf:stop:1", "jdf:stop:2"]), (&exact, ["", ""])] {
        let prepared = run(
            &base,
            &base_profile,
            profile,
            ascii_feed(profile),
            Vec::new(),
            &[],
            &synonyms,
            &mut Diagnostics::new(),
        );
        let rows = [
            group_row(&prepared, "group:test-gtfs:group:a:petrovice-konecna"),
            group_row(&prepared, "group:test-gtfs:group:b:tisa-skola"),
        ];
        for (row, target) in rows.iter().zip(expected) {
            if target.is_empty() {
                assert_eq!(row.2, "native", "{row:?}");
            } else {
                assert_eq!(
                    (row.0.as_str(), row.1.as_str(), row.2.as_str()),
                    (target, "name_geo_unique", "matched")
                );
            }
        }
    }
}

/// One line's trips over Gama and Delta, which only the source has: Gama with two stands.
fn own_ids_feed(profile: &SourceProfile) -> jr_formats::gtfs::Feed {
    let mut feed = trip_feed(
        profile,
        &[("r2", "U 28", 3), ("r1", "U 28", 3)],
        &[
            ("r1", "x4", ""),
            ("r1", "x3", ""),
            ("r1", "x2", ""),
            ("r1", "x1", ""),
            ("r2", "y1", ""),
        ],
        &[
            ("x1", "c", "10:44"),
            ("x1", "d", "11:00"),
            ("x2", "a", "12:44"),
            ("x2", "d", "13:00"),
            ("x3", "c", "14:44"),
            ("x3", "d", "15:00"),
            ("x4", "c", "16:44"),
            ("x4", "d", "17:00"),
            ("y1", "c", "18:44"),
            ("y1", "d", "19:00"),
        ],
        "",
    );
    for stop in &mut feed.stops {
        let (id, name) = match &*stop.stop_id {
            "c" => ("de:14628:1400:0:4", "Gama"),
            "a" => ("de:14628:1400:0:5_G", "Gama Nord"),
            "d" => ("000018060101", "Delta"),
            _ => continue,
        };
        stop.stop_id = id.into();
        stop.stop_name = Some(name.into());
        stop.stop_lat = Some(50.5);
    }
    for trip in &mut feed.trips {
        let number = match &*trip.trip_id {
            "x1" | "x2" => "028004",
            "x3" => "028006",
            "y1" => "1",
            _ => "",
        };
        trip.trip_short_name = Some(number.into());
    }
    feed
}

#[test]
fn ovl_r145_added_entities_are_named_after_the_sources_stops_lines_and_trips() {
    let mut base = Base::new();
    let places = four_places(&mut base);
    base.serve(&places[..2]);
    let profile = delfi_like();
    let (t, _) = applied(&base.t, &profile, own_ids_feed(&profile), None);
    let ids = |ids: Vec<&str>| {
        let mut ids: Vec<String> = ids
            .into_iter()
            .filter(|id| id.starts_with("delfi:"))
            .map(str::to_owned)
            .collect();
        ids.sort();
        ids
    };
    // The two stands are one place; the stop with an ID of its own form is its own place.
    assert_eq!(
        ids(t.places.iter().map(|(_, p)| p.id.as_str()).collect()),
        ["delfi:stop:000018060101", "delfi:stop:de:14628:1400"]
    );
    assert_eq!(
        ids(t.routes.iter().map(|(_, r)| r.id.as_str()).collect()),
        ["delfi:route:U%2028", "delfi:route:U%2028~2"]
    );
    // A number used twice and a missing number take the departure.
    assert_eq!(
        ids(t.trips.iter().map(|(_, r)| r.id.as_str()).collect()),
        [
            "delfi:trip:U%2028:028004:1044",
            "delfi:trip:U%2028:028004:1244",
            "delfi:trip:U%2028:028006",
            "delfi:trip:U%2028:1644",
            "delfi:trip:U%2028~2:1",
        ]
    );
}

#[test]
fn ovl_r145_a_station_the_base_already_has_is_that_place() {
    // A through run (THRU-R005) added the station under a name the matcher does not know.
    let mut base = Base::new();
    let places = four_places(&mut base);
    let known = base.place(9, "Elsewhere", Some((51.5, 15.0)));
    base.t.places[known].id = jr_model::identity::native::place("delfi", "de:14628:1400");
    base.serve(&[places[0], places[1], known]);
    let profile = delfi_like();
    let (t, _) = applied(&base.t, &profile, own_ids_feed(&profile), None);
    let added = t
        .trips
        .rows()
        .iter()
        .find(|trip| trip.id.as_str() == "delfi:trip:U%2028:028006")
        .unwrap();
    assert_eq!(added.calls[0].place, known);
}
