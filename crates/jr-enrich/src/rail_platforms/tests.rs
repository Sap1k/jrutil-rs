use jr_model::timetable::{
    Agency, Boarding, Call, Mode, Place, Route, TimetableKind, Transfer, TransferKind, Trip,
};
use jr_model::{DateSet, Feed, Horizon, OptTime, Precedence, apply};

use super::*;

fn row(
    sr70: &str,
    czptt: Option<&str>,
    platform: Option<&str>,
    track: Option<&str>,
    status: Status,
) -> Row {
    Row {
        sr70: sr70.into(),
        czptt_track: czptt.map(Box::from),
        platform: platform.map(Box::from),
        track: track.map(Box::from),
        status,
        line: 2,
    }
}

struct Fixture {
    t: Timetable,
    station: PlaceId,
    tracks: Vec<BoardingPointId>,
}

/// Teplice v Čechách (53289) with CZPTT tracks 1, 2 and 3, one trip calling at each.
fn fixture() -> Fixture {
    let horizon = Horizon::gvd(2027).unwrap();
    let mut t = Timetable::new(Feed::Czptt, horizon);
    let agency = t.agencies.push(Agency {
        id: czptt::agency("0054"),
        name: "ČD".into(),
        url: None,
        timezone: "Europe/Prague".into(),
        language: None,
        phone: None,
        fare_url: None,
        registration: None,
        email: None,
    });
    let route = t.routes.push(Route {
        id: czptt::line_route("U1", "0054", 106),
        agency,
        mode: Mode::Rail,
        gtfs_route_type: 106,
        short_name: None,
        long_name: None,
        description: None,
        url: None,
        color: None,
        text_color: None,
        sort_order: None,
        timetable_kind: TimetableKind::Regular,
    });
    let station = t.places.push(Place {
        id: czptt::station("CZ", "53289"),
        kind: PlaceKind::StopPlace,
        name: "Teplice v Čechách".into(),
        source_code: Some("53289".into()),
        description: None,
        municipality: None,
        district_name: None,
        district_code: None,
        nearby_place: None,
        country: Some("CZ".into()),
        position: None,
        url: None,
        timezone: None,
        wheelchair_boarding: Tristate::Unknown,
    });
    t.keys.push(SourceKey {
        namespace: Namespace::SR70,
        identifier: "53289".into(),
        entity: Entity::Place(station),
        valid_from: horizon.start(),
        valid_to: horizon.end(),
        binding: BindingMethod::Identity,
    });
    let station_id = t.places[station].id.clone();
    let tracks: Vec<_> = ["1", "2", "3"]
        .into_iter()
        .map(|code| {
            t.boarding_points.push(BoardingPoint {
                id: czptt::track(&station_id, code),
                place: station,
                kind: BoardingPointKind::Track,
                public_code: None,
                source_code: Some(code.into()),
                source_name: None,
                description: None,
                position: None,
                wheelchair_boarding: Tristate::Unknown,
            })
        })
        .collect();
    let service = t.services.intern(DateSet::from_indices([0]));
    for (index, &point) in tracks.iter().enumerate() {
        let call = Call {
            place: station,
            boarding_point: Some(point),
            track: Some(point),
            route_stop: None,
            arrival: OptTime::NONE,
            departure: OptTime::NONE,
            sequence: 1,
            stop_headsign: None,
            line: None,
            zones: None,
            kilometre: None,
            pickup: Boarding::Regular,
            dropoff: Boarding::Regular,
            passenger: true,
            timepoint: true,
        };
        t.trips.push(Trip {
            id: czptt::trip(&format!("Pa:{index}"), 1),
            route,
            service,
            direction: None,
            headsign: None,
            short_name: None,
            block: None,
            run: None,
            wheelchair_accessible: Tristate::Unknown,
            bikes_allowed: Tristate::Unknown,
            shape: None,
            calls: vec![
                call,
                Call {
                    sequence: 2,
                    ..call
                },
            ],
        });
    }
    Fixture { t, station, tracks }
}

fn run(f: &mut Fixture, rows: &[Row]) -> (Summary, Diagnostics) {
    let mut diagnostics = Diagnostics::new();
    let (edits, summary) = rail_platforms(&f.t, rows, &mut diagnostics);
    apply(
        &mut f.t,
        edits,
        &Precedence { position: vec![] },
        &mut diagnostics,
    )
    .unwrap();
    assert_eq!(f.t.check(), []);
    (summary, diagnostics)
}

fn point<'t>(t: &'t Timetable, id: &str) -> (BoardingPointId, &'t BoardingPoint) {
    t.boarding_points
        .iter()
        .find(|(_, point)| point.id.as_str() == id)
        .unwrap_or_else(|| panic!("no boarding point {id}"))
}

#[test]
fn mapped_calls_board_at_the_passenger_platform_and_keep_their_track() {
    let mut f = fixture();
    // From the train on CZPTT 2 to the one on 3, which no confident row maps.
    let ends = |f: &Fixture, point| Some(LocationRef::BoardingPoint(f.tracks[point]));
    f.t.transfers.push(Transfer {
        from: ends(&f, 1),
        to: ends(&f, 2),
        from_route: None,
        to_route: None,
        from_trip: None,
        to_trip: None,
        kind: TransferKind::Timed,
        minimum_time: None,
        maximum_wait: None,
    });
    let rows = [
        // Teplice renumbers: CZPTT 2 is platform 2, track 3.
        row("53289", Some("2"), Some("2"), Some("3"), Status::Confident),
        row("53289", Some("1"), Some("1"), Some("1"), Status::Confident),
        row("53289", Some("3"), Some("1"), Some("5"), Status::Other),
        row("53289", None, Some("3"), Some("6"), Status::Stub),
        row("53289", None, None, Some("7"), Status::Stub),
    ];
    let (summary, diagnostics) = run(&mut f, &rows);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    assert_eq!(
        summary,
        Summary {
            points: 4,
            stubs: 2,
            mapped_tracks: 2,
            calls: 4,
            transfers: 1,
            unknown_stations: 0,
            unknown_tracks: 0,
        }
    );

    let (board, row) = point(&f.t, "czptt:stop:CZ:53289:board:2:3");
    assert_eq!(row.kind, BoardingPointKind::Platform);
    assert_eq!(row.place, f.station);
    assert_eq!(row.public_code.as_deref(), Some("2/3"));
    let (_, stub) = point(&f.t, "czptt:stop:CZ:53289:board:-:7");
    assert_eq!(stub.public_code.as_deref(), Some("7"));

    let trip = &f.t.trips.rows()[1];
    assert!(
        trip.calls
            .iter()
            .all(|call| call.boarding_point == Some(board))
    );
    assert!(
        trip.calls
            .iter()
            .all(|call| call.track == Some(f.tracks[1]))
    );
    let transfer = &f.t.transfers[0];
    assert_eq!(transfer.from, Some(LocationRef::BoardingPoint(board)));
    assert_eq!(transfer.to, ends(&f, 2));
    // An unconfident mapping leaves the call at its CZPTT track.
    let unmapped = &f.t.trips.rows()[2];
    assert!(
        unmapped
            .calls
            .iter()
            .all(|call| call.boarding_point == Some(f.tracks[2]))
    );

    let keys: Vec<_> =
        f.t.keys
            .iter()
            .filter(|key| key.namespace == Namespace::SR70_BOARD)
            .map(|key| (&*key.identifier, key.entity))
            .collect();
    assert_eq!(keys.len(), 4);
    assert!(keys.contains(&("53289:2:3", Entity::BoardingPoint(board))));
    assert!(
        keys.iter()
            .any(|(identifier, _)| *identifier == "53289:-:7")
    );
}

#[test]
fn rows_naming_nothing_in_the_timetable_are_reported() {
    let mut f = fixture();
    let rows = [
        row("54700", Some("1"), Some("1"), None, Status::Confident),
        row("53289", Some("9"), Some("4"), None, Status::Confident),
    ];
    let (summary, diagnostics) = run(&mut f, &rows);
    assert_eq!((summary.unknown_stations, summary.unknown_tracks), (1, 1));
    assert_eq!(summary.calls, 0);
    // The platform of an unknown track is still a stop of its station.
    assert_eq!(summary.stubs, 1);
    point(&f.t, "czptt:stop:CZ:53289:board:4:-");
    let codes = diagnostics.counts_by_code();
    assert_eq!(codes["czptt_platform_map_station_unknown"], 1);
    assert_eq!(codes["czptt_platform_map_track_unknown"], 1);
}

#[test]
fn a_point_trains_only_pass_gets_no_platforms() {
    let mut f = fixture();
    f.t.places.get_mut(f.station).unwrap().kind = PlaceKind::OperationalPoint;
    let rows = [row(
        "53289",
        Some("2"),
        Some("2"),
        Some("3"),
        Status::Confident,
    )];
    let mut diagnostics = Diagnostics::new();
    let (edits, summary) = rail_platforms(&f.t, &rows, &mut diagnostics);
    assert!(edits.is_empty());
    assert_eq!((summary.points, summary.unknown_stations), (0, 1));
}
