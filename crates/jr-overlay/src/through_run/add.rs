//! THRU-R003–R010: the edits for paired national trips.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use jr_model::identity::{jdf, native, overlay, through_run};
use jr_model::timetable::{
    BindingMethod, Boarding, BoardingPoint, BoardingPointKind, Call, CoordSource, Entity,
    LocationRef, Namespace, Place, PlaceKind, Position, Route, SourceKey, TimetableKind, Transfer,
    TransferKind, Trip, Tristate,
};
use jr_model::{
    BoardingPointId, Coord, Diagnostic, Diagnostics, Edit, EditBuilder, OptTime, PlaceId, PublicId,
    RouteId, ServiceTime, Severity, Timetable, TripId,
};

use jr_formats::gtfs::{self, Feed};
use jr_geo::towns::{FeedNames, TownPositions};

use super::pair::Part;
use super::runs::Policy;
use super::select::{Chain, Leg, Legs, National};
use super::{R003, R004, R005, R006, R007, R008, R009, R010, Run, Side, Summary, dates_text};
use crate::gtfs_codes::{boarding, tristate};

/// What the pairing decided for one run.
pub(super) struct Paired<'a, 'f> {
    pub t: &'a Timetable,
    pub run: &'a Run,
    pub feed: &'a Feed,
    pub nationals: &'a [National],
    pub legs: &'a Legs<'f>,
    pub chains: &'a [Chain],
    pub parts: &'a [Vec<Part>],
    /// R005, R008.
    pub key_namespace: &'a str,
    pub policy: &'a Policy,
    /// R009: the towns, and the feed's stop names.
    pub towns: Option<(&'a TownPositions, &'a FeedNames)>,
}

/// Where the added legs call at a stop of the foreign feed.
struct Stop {
    point: BoardingPointId,
    place: PlaceId,
    /// Its station's name as published (R009).
    name: Box<str>,
}

/// By stop index of the foreign feed.
type Stops = HashMap<usize, Stop>;

/// The stations and boarding points added so far: runs may share them.
#[derive(Default)]
pub(super) struct Stations {
    places: HashMap<PublicId, (PlaceId, Box<str>)>,
    points: HashMap<PublicId, BoardingPointId>,
}

/// R005: the stops the added legs call at (but the join), in stop ID order: a place per station,
/// and a boarding point per stand, or the station as a whole where the feed names no stand.
fn add_stops(
    paired: &Paired<'_, '_>,
    stations: &mut Stations,
    builder: &mut EditBuilder<'_>,
) -> Stops {
    let (feed, legs) = (paired.feed, &paired.legs.legs);
    let mut called: BTreeSet<(&str, usize)> = BTreeSet::new();
    for part in paired.parts.iter().flatten() {
        let chain = &paired.chains[part.chain];
        for &leg in &chain.legs {
            let stops = &legs[leg].stops;
            let skip = (leg == chain.joining()).then(|| match chain.side {
                Side::Before => stops.len() - 1,
                Side::After => 0,
            });
            for (index, &stop) in stops.iter().enumerate() {
                if Some(index) != skip {
                    called.insert((&feed.stops[stop].stop_id, stop));
                }
            }
        }
    }
    let mut found = HashMap::new();
    for (stop_id, stop) in called {
        let place_id = native::place(paired.key_namespace, stop_id);
        let (place, name) = stations
            .places
            .entry(place_id.clone())
            .or_insert_with(|| add_station(paired, stop, place_id.clone(), builder))
            .clone();
        let row = &feed.stops[stop];
        let point = match native::stand(paired.key_namespace, stop_id) {
            Some(id) => BoardingPoint {
                id,
                place,
                kind: BoardingPointKind::Post,
                public_code: row.platform_code.clone().filter(|p| !p.trim().is_empty()),
                source_code: None,
                source_name: None,
                description: None,
                position: coordinate(row).map(|c| Position::exact(c, CoordSource::Overlay)),
                wheelchair_boarding: tristate(row.wheelchair_boarding),
            },
            None => BoardingPoint {
                id: jdf::unspecified_point(&place_id),
                place,
                kind: BoardingPointKind::Unspecified,
                public_code: None,
                source_code: None,
                source_name: None,
                description: None,
                position: None,
                wheelchair_boarding: Tristate::Unknown,
            },
        };
        let point = *stations
            .points
            .entry(point.id.clone())
            .or_insert_with(|| builder.add_boarding_point(R005, point));
        found.insert(stop, Stop { point, place, name });
    }
    found
}

fn coordinate(stop: &gtfs::Stop) -> Option<Coord> {
    let (lat, lon) = stop.stop_lat.zip(stop.stop_lon)?;
    Some(Coord::new(lon, lat)).filter(|coord| coord.is_valid())
}

/// The station of feed stop `stop`, under the stop's name, at the centre of the feed's stops of
/// that station.
fn add_station(
    paired: &Paired<'_, '_>,
    stop: usize,
    id: PublicId,
    builder: &mut EditBuilder<'_>,
) -> (PlaceId, Box<str>) {
    let stops = &paired.feed.stops;
    let station = native::station(&stops[stop].stop_id);
    let stands: Vec<Coord> = stops
        .iter()
        .filter(|row| native::station(&row.stop_id) == station)
        .filter_map(coordinate)
        .collect();
    let mean = |axis: fn(&Coord) -> f64| stands.iter().map(axis).sum::<f64>() / stands.len() as f64;
    let centre = (!stands.is_empty()).then(|| Coord::new(mean(|c| c.lon), mean(|c| c.lat)));
    let name = stops[stop].stop_name.as_deref().unwrap_or("");
    // R009.
    let published: Box<str> = paired
        .towns
        .and_then(|(towns, feed)| towns.czech_name(name, centre, &paired.policy.town_comma, feed))
        .map_or_else(|| name.into(), Into::into);
    let place = builder.add_place(
        if &*published == name { R005 } else { R009 },
        Place {
            id,
            kind: PlaceKind::StopPlace,
            name: published.clone(),
            source_code: None,
            description: None,
            municipality: None,
            district_name: None,
            district_code: None,
            nearby_place: None,
            country: Some(paired.run.foreign.country.as_str().into()),
            position: centre.map(|coord| Position::exact(coord, CoordSource::Overlay)),
            url: None,
            timezone: None,
            wheelchair_boarding: Tristate::Unknown,
        },
    );
    (place, published)
}

/// R005: the route of the foreign line, run by the agency of the first paired national trip.
fn add_route(paired: &Paired<'_, '_>, builder: &mut EditBuilder<'_>) -> RouteId {
    let t = paired.t;
    let first = paired
        .parts
        .iter()
        .position(|list| !list.is_empty())
        .expect("a part");
    let model = &t.routes[t.trips[paired.nationals[first].trip].route];
    let run = paired.run;
    builder.add_route(
        R005,
        Route {
            id: through_run::route(&run.line, &run.foreign.route),
            agency: model.agency,
            mode: model.mode,
            gtfs_route_type: model.gtfs_route_type,
            short_name: Some(run.foreign.route.as_str().into()),
            long_name: None,
            description: None,
            url: None,
            color: Some(paired.policy.foreign_route_colours[0].clone()),
            text_color: Some(paired.policy.foreign_route_colours[1].clone()),
            sort_order: None,
            timetable_kind: TimetableKind::Regular,
        },
    )
}

/// A leg's calls; `join` is the national join call, at the leg's call of that index, when the
/// leg is the one at the join: the leg's join call takes its place, boarding point and boarding
/// (R005), the bus running on there.
fn leg_calls(leg: &Leg<'_>, stops: &Stops, join: Option<(usize, &Call)>) -> Vec<Call> {
    let last = leg.calls.len() - 1;
    let time = |seconds: Option<i32>| OptTime::from(seconds.map(ServiceTime::from_seconds));
    leg.calls
        .iter()
        .enumerate()
        .map(|(index, call)| {
            let national = join.and_then(|(at, national)| (at == index).then_some(national));
            let (place, point) = match national {
                Some(national) => (national.place, national.boarding_point),
                None => {
                    let stop = &stops[&leg.stops[index]];
                    (stop.place, Some(stop.point))
                }
            };
            Call {
                place,
                boarding_point: point,
                track: None,
                route_stop: None,
                arrival: time(call.arrival),
                departure: time(call.departure),
                sequence: index as i32 + 1,
                stop_headsign: None,
                line: None,
                zones: None,
                kilometre: None,
                pickup: match national {
                    Some(national) => national.pickup,
                    None if index == last => Boarding::None,
                    None => boarding(call.pickup),
                },
                dropoff: match national {
                    Some(national) => national.dropoff,
                    None if index == 0 => Boarding::None,
                    None => boarding(call.dropoff),
                },
                passenger: true,
                timepoint: call.timepoint,
            }
        })
        .collect()
}

/// R010: where a leg ends, as published.
fn destination(leg: &Leg<'_>, stops: &Stops) -> String {
    let last = leg.stops.last().expect("calls");
    stops[last].name.to_string()
}

fn transfer(
    from_trip: TripId,
    to_trip: TripId,
    kind: TransferKind,
    at: Option<(LocationRef, LocationRef)>,
) -> Edit {
    Edit::AddTransfer(Transfer {
        from: at.map(|(from, _)| from),
        to: at.map(|(_, to)| to),
        from_route: None,
        to_route: None,
        from_trip: Some(from_trip),
        to_trip: Some(to_trip),
        kind,
        minimum_time: (kind == TransferKind::Timed).then_some(0),
        maximum_wait: None,
    })
}

/// What tells a trip's parts apart (R003): the foreign legs' stop names and times.
fn variant(chain: &Chain, legs: &[Leg<'_>]) -> String {
    let time = |seconds: Option<i32>| seconds.map_or_else(String::new, |s| s.to_string());
    let calls = chain.legs.iter().flat_map(|&leg| &legs[leg].calls);
    overlay::variant(calls.flat_map(|call| {
        [
            call.name.to_owned(),
            time(call.arrival),
            time(call.departure),
        ]
    }))
}

/// R003: every part splits off; the trip keeps the unpaired days. Returns each part's trip.
fn split(
    builder: &mut EditBuilder<'_>,
    trip: &Trip,
    national: &National,
    list: &[Part],
    variants: &[Option<String>],
) -> Vec<TripId> {
    let mut rest = national.dates;
    let mut handles = Vec::with_capacity(list.len());
    for (part, variant) in list.iter().zip(variants) {
        rest = rest - part.dates;
        let id = through_run::part(&trip.id, variant.as_deref());
        let service = builder.service(part.dates);
        handles.push(builder.split_trip(R003, national.trip, id, service));
    }
    let service = builder.service(rest);
    builder.push(
        R003,
        Edit::SetTripService {
            trip: national.trip,
            service,
        },
    );
    handles
}

pub(super) fn add(
    paired: &Paired<'_, '_>,
    stations: &mut Stations,
    builder: &mut EditBuilder<'_>,
    summary: &mut Summary,
    diagnostics: &mut Diagnostics,
) {
    let stops = add_stops(paired, stations, builder);
    let route = add_route(paired, builder);
    // R008.
    let namespace = Namespace(Cow::Owned(format!("{}:gtfs_trip_id", paired.key_namespace)));
    let (t, run, legs) = (paired.t, paired.run, &paired.legs.legs);
    for (national, list) in paired.nationals.iter().zip(paired.parts) {
        if list.is_empty() {
            continue;
        }
        let trip = &t.trips[national.trip];
        let variants: Vec<Option<String>> = list
            .iter()
            .map(|part| (list.len() > 1).then(|| variant(&paired.chains[part.chain], legs)))
            .collect();
        let handles = split(builder, trip, national, list, &variants);
        for ((part, handle), variant) in list.iter().zip(handles).zip(&variants) {
            let chain = &paired.chains[part.chain];
            // R004.
            let gone: Vec<i32> = match chain.side {
                Side::Before => &trip.calls[..national.join],
                Side::After => &trip.calls[national.join + 1..],
            }
            .iter()
            .map(|call| call.sequence)
            .collect();
            builder.push(
                R004,
                Edit::RemoveCalls {
                    trip: handle,
                    sequences: gone,
                },
            );
            // R005 and R007: the legs in running order, numbered by changes from the join.
            let join = &trip.calls[national.join];
            let joining_id = through_run::trip(&trip.id, &run.foreign.route, variant.as_deref());
            let service = builder.service(part.dates);
            let mut added = Vec::with_capacity(chain.legs.len());
            for (index, &leg) in chain.legs.iter().enumerate() {
                let from_join = match chain.side {
                    Side::Before => chain.legs.len() - 1 - index,
                    Side::After => index,
                };
                let leg = &legs[leg];
                let at_join = (from_join == 0).then(|| {
                    let at = match chain.side {
                        Side::Before => leg.calls.len() - 1,
                        Side::After => 0,
                    };
                    (at, join)
                });
                let id = if from_join == 0 {
                    joining_id.clone()
                } else {
                    through_run::leg(&joining_id, from_join)
                };
                // R010: a leg shows where it goes; towards home, the leg at the join where the bus
                // goes on.
                let headsign = match (from_join, chain.side) {
                    (0, Side::Before) => trip.headsign,
                    _ => Some(builder.string(&destination(leg, &stops))),
                };
                let rule = if from_join == 0 { R005 } else { R007 };
                let handle = builder.add_trip(
                    rule,
                    Trip {
                        id,
                        route,
                        service,
                        direction: trip.direction,
                        headsign,
                        short_name: None,
                        block: None,
                        run: None,
                        wheelchair_accessible: leg.wheelchair,
                        bikes_allowed: leg.bikes,
                        shape: None,
                        calls: leg_calls(leg, &stops, at_join),
                    },
                );
                added.push(handle);
                summary.added_trips += 1;
                // R008.
                for &(trip_id, dates) in &leg.trips {
                    for (from, to) in (dates & part.dates).runs() {
                        builder.push(
                            R008,
                            Edit::AddKey(SourceKey {
                                namespace: namespace.clone(),
                                identifier: trip_id.into(),
                                entity: Entity::Trip(handle),
                                valid_from: t.horizon.date_at(from),
                                valid_to: t.horizon.date_at(to),
                                binding: BindingMethod::SourceNative,
                            }),
                        );
                        summary.keys_added += 1;
                    }
                }
            }
            // R010: towards the foreign side, the national part shows the bus's destination too.
            if chain.side == Side::After {
                let leg = &legs[chain.legs[0]];
                let headsign = Some(builder.string(&destination(leg, &stops)));
                builder.push(
                    R010,
                    Edit::SetTripHeadsign {
                        trip: handle,
                        headsign,
                    },
                );
            }
            // R006: in seat at the join.
            let joining = match chain.side {
                Side::Before => *added.last().expect("a leg"),
                Side::After => added[0],
            };
            let (from, to) = match chain.side {
                Side::Before => (joining, handle),
                Side::After => (handle, joining),
            };
            builder.push(R006, transfer(from, to, TransferKind::InSeat, None));
            // R007: a timed change between consecutive legs.
            let mut changes = Vec::new();
            for (pair, trips) in chain.legs.windows(2).zip(added.windows(2)) {
                let name = legs[pair[0]].calls.last().expect("calls").name;
                let point = |stop: &usize| LocationRef::BoardingPoint(stops[stop].point);
                let at = (
                    point(legs[pair[0]].stops.last().expect("calls")),
                    point(&legs[pair[1]].stops[0]),
                );
                builder.push(
                    R007,
                    transfer(trips[0], trips[1], TransferKind::Timed, Some(at)),
                );
                summary.changes += 1;
                changes.push(name);
            }
            if !changes.is_empty() {
                diagnostics.push(
                    Diagnostic::new(
                        "through_run_change",
                        Severity::Info,
                        trip.id.as_str(),
                        format!(
                            "the {} part changes at {} on {}",
                            run.foreign.route,
                            changes.join(", "),
                            dates_text(t, part.dates)
                        ),
                    )
                    .rule(R007),
                );
            }
        }
    }
}
