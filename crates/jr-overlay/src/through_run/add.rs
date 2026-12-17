//! THRU-R003–R010: the edits for paired national trips.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use jr_model::identity::through_run;
use jr_model::timetable::{
    BindingMethod, Boarding, BoardingPoint, BoardingPointKind, Call, CoordSource, Entity,
    LocationRef, Namespace, Place, PlaceKind, Position, Route, SourceKey, TimetableKind, Transfer,
    TransferKind, Trip, Tristate,
};
use jr_model::{
    BoardingPointId, Coord, DateSet, Diagnostic, Diagnostics, Edit, EditBuilder, OptTime, PlaceId,
    PublicId, RouteId, ServiceTime, Severity, Timetable, TripId,
};

use jr_geo::towns::{FeedNames, TownPositions};

use super::pair::Part;
use super::runs::Policy;
use super::select::{Chain, Leg, Legs, National};
use super::{R003, R004, R005, R006, R007, R008, R009, R010, Run, Side, Summary, dates_text};
use crate::gtfs_codes::boarding;

/// What the pairing decided for one run.
pub(super) struct Paired<'a, 'f> {
    pub t: &'a Timetable,
    pub run: &'a Run,
    pub nationals: &'a [National],
    pub legs: &'a Legs<'f>,
    pub chains: &'a [Chain],
    pub parts: &'a [Vec<Part>],
    /// R008.
    pub key_namespace: Option<&'a str>,
    pub policy: &'a Policy,
    /// R009: the towns, and the feed's stop names.
    pub towns: Option<(&'a TownPositions, &'a FeedNames)>,
}

/// An added place of a foreign stop name.
struct Stop {
    place: PlaceId,
    point: BoardingPointId,
    /// The name as published (R009).
    name: Box<str>,
}

type Stops<'f> = HashMap<&'f str, Stop>;

/// R005: a place for every foreign stop name the added legs call at (but the join), at the
/// centre of the feed's stops of that name, in name order.
fn add_stops<'f>(paired: &Paired<'_, 'f>, builder: &mut EditBuilder<'_>) -> Stops<'f> {
    let legs = &paired.legs.legs;
    let mut centres: BTreeMap<&str, (f64, f64, usize)> = BTreeMap::new();
    for part in paired.parts.iter().flatten() {
        let chain = &paired.chains[part.chain];
        for &leg in &chain.legs {
            let calls = &legs[leg].calls;
            let skip = (leg == chain.joining()).then(|| match chain.side {
                Side::Before => calls.len() - 1,
                Side::After => 0,
            });
            for (index, call) in calls.iter().enumerate() {
                if Some(index) != skip {
                    centres.entry(call.name).or_insert((0.0, 0.0, 0));
                }
            }
        }
    }
    for (name, coord) in &paired.legs.positions {
        if let Some(centre) = centres.get_mut(name) {
            centre.0 += coord.lon;
            centre.1 += coord.lat;
            centre.2 += 1;
        }
    }
    let run = paired.run;
    let mut stops = HashMap::new();
    for (name, (lon, lat, count)) in centres {
        let id = through_run::place(&run.id, name);
        let point_id = through_run::unspecified_point(&id);
        let centre = (count > 0).then(|| Coord::new(lon / count as f64, lat / count as f64));
        let position = centre.map(|coord| Position::exact(coord, CoordSource::Overlay));
        // R009.
        let published: Box<str> = match (paired.towns, centre) {
            (Some((towns, feed)), Some(at)) => towns
                .town_comma(name, at, &paired.policy.town_comma, feed)
                .map_or_else(|| name.into(), Into::into),
            _ => name.into(),
        };
        let rule = if &*published == name { R005 } else { R009 };
        let place = builder.add_place(
            rule,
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
                country: Some(run.foreign.country.as_str().into()),
                position,
                url: None,
                timezone: None,
                wheelchair_boarding: Tristate::Unknown,
            },
        );
        let point = builder.add_boarding_point(
            R005,
            BoardingPoint {
                id: point_id,
                place,
                kind: BoardingPointKind::Unspecified,
                public_code: None,
                source_code: None,
                source_name: None,
                description: None,
                position: None,
                wheelchair_boarding: Tristate::Unknown,
            },
        );
        stops.insert(
            name,
            Stop {
                place,
                point,
                name: published,
            },
        );
    }
    stops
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
fn leg_calls(leg: &Leg<'_>, stops: &Stops<'_>, join: Option<(usize, &Call)>) -> Vec<Call> {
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
                    let stop = &stops[&call.name];
                    (stop.place, Some(stop.point))
                }
            };
            Call {
                place,
                boarding_point: point,
                track: None,
                route_stop: None,
                arrival: if index == 0 {
                    OptTime::NONE
                } else {
                    time(call.arrival)
                },
                departure: if index == last {
                    OptTime::NONE
                } else {
                    time(call.departure)
                },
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
fn destination(leg: &Leg<'_>, stops: &Stops<'_>) -> String {
    let last = leg.calls.last().expect("calls");
    stops[&last.name].name.to_string()
}

fn transfer(
    from_trip: TripId,
    to_trip: TripId,
    kind: TransferKind,
    at: Option<LocationRef>,
) -> Edit {
    Edit::AddTransfer(Transfer {
        from: at,
        to: at,
        from_route: None,
        to_route: None,
        from_trip: Some(from_trip),
        to_trip: Some(to_trip),
        kind,
        minimum_time: (kind == TransferKind::Timed).then_some(0),
        maximum_wait: None,
    })
}

/// R003: every part but one splits off; the trip keeps the unpaired days, or else the first
/// part. Returns each part's trip and public ID.
fn split(
    builder: &mut EditBuilder<'_>,
    trip: &Trip,
    national: &National,
    list: &[Part],
) -> Vec<(TripId, PublicId)> {
    let paired = list
        .iter()
        .fold(DateSet::EMPTY, |all, part| all | part.dates);
    let rest = national.dates - paired;
    let mut handles = Vec::with_capacity(list.len());
    for (index, part) in list.iter().enumerate() {
        if index == 0 && rest.is_empty() {
            if list.len() > 1 {
                let service = builder.service(part.dates);
                builder.push(
                    R003,
                    Edit::SetTripService {
                        trip: national.trip,
                        service,
                    },
                );
            }
            handles.push((national.trip, trip.id.clone()));
        } else {
            let id = through_run::part(&trip.id, &part.dates);
            let service = builder.service(part.dates);
            let copy = builder.split_trip(R003, national.trip, id.clone(), service);
            handles.push((copy, id));
        }
    }
    if !rest.is_empty() {
        let service = builder.service(rest);
        builder.push(
            R003,
            Edit::SetTripService {
                trip: national.trip,
                service,
            },
        );
    }
    handles
}

pub(super) fn add(
    paired: &Paired<'_, '_>,
    builder: &mut EditBuilder<'_>,
    summary: &mut Summary,
    diagnostics: &mut Diagnostics,
) {
    let stops = add_stops(paired, builder);
    let route = add_route(paired, builder);
    // R008.
    let namespace = paired
        .key_namespace
        .map(|prefix| Namespace(Cow::Owned(format!("{prefix}:gtfs_trip_id"))));
    let (t, run, legs) = (paired.t, paired.run, &paired.legs.legs);
    for (national, list) in paired.nationals.iter().zip(paired.parts) {
        if list.is_empty() {
            continue;
        }
        let trip = &t.trips[national.trip];
        let handles = split(builder, trip, national, list);
        for (part, (handle, id)) in list.iter().zip(handles) {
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
            let joining_id = through_run::trip(&run.id, &id);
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
                if let Some(namespace) = &namespace {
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
                let at = LocationRef::BoardingPoint(stops[name].point);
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
