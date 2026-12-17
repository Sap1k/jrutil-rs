//! THRU-R001 and THRU-R007: the national trips, the foreign legs and the foreign parts they
//! chain into.

use std::collections::{BTreeMap, HashMap};

use jr_formats::gtfs::{Feed, IdRef};
use jr_model::timetable::{Call, Entity, Namespace, Tristate};
use jr_model::{Coord, DateSet, RouteId, Timetable, TripId};

use super::{Policy, Run, Side};
use crate::gtfs_codes::tristate;
use crate::prepare::services;

pub(super) struct National {
    pub trip: TripId,
    /// Index of the join call.
    pub join: usize,
    /// The side of the join on which the trip runs abroad.
    pub abroad: Side,
    pub dates: DateSet,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct ForeignCall<'f> {
    pub name: &'f str,
    pub arrival: Option<i32>,
    pub departure: Option<i32>,
    /// GTFS `pickup_type` and `drop_off_type`.
    pub pickup: Option<i32>,
    pub dropoff: Option<i32>,
    pub timepoint: bool,
}

/// The foreign feed's trips with one call pattern: a feed may repeat a run under several IDs,
/// even on one day.
pub(super) struct Leg<'f> {
    /// The feed trips it stands for, `trip_id` and days (THRU-R008).
    pub trips: Vec<(&'f str, DateSet)>,
    pub dates: DateSet,
    pub headsign: Option<&'f str>,
    pub wheelchair: Tristate,
    pub bikes: Tristate,
    pub calls: Vec<ForeignCall<'f>>,
    /// Whether the leg ends (Before) or starts (After) at the join; `None` when it does not
    /// call there.
    pub join: Option<Side>,
}

/// The foreign legs of a run, with the stops' coordinates by name.
pub(super) struct Legs<'f> {
    pub legs: Vec<Leg<'f>>,
    pub positions: Vec<(&'f str, Coord)>,
    /// Feed trips starting or ending at the join.
    pub joining_trips: usize,
}

/// A candidate foreign part: legs in running order, the one at the join last (Before) or first
/// (After), on the days all of them run.
pub(super) struct Chain {
    pub side: Side,
    pub legs: Vec<usize>,
    pub dates: DateSet,
}

impl Chain {
    /// The leg at the join.
    pub fn joining(&self) -> usize {
        match self.side {
            Side::Before => *self.legs.last().expect("a chain has legs"),
            Side::After => self.legs[0],
        }
    }

    pub fn changes(&self) -> usize {
        self.legs.len() - 1
    }
}

/// R001, national side.
pub(super) fn national_trips(t: &Timetable, run: &Run, domestic: &str) -> Vec<National> {
    let mut routes: Vec<RouteId> = t
        .keys
        .iter()
        .filter(|key| key.namespace == Namespace::CIS_LINE && *key.identifier == *run.line)
        .filter_map(|key| match key.entity {
            Entity::Route(route) => Some(route),
            _ => None,
        })
        .collect();
    routes.sort();
    routes.dedup();
    let mut found = Vec::new();
    for (id, trip) in t.trips.iter() {
        if routes.binary_search(&trip.route).is_err() {
            continue;
        }
        let at_join: Vec<usize> = trip
            .calls
            .iter()
            .enumerate()
            .filter(|(_, call)| call.passenger && *t.places[call.place].name == *run.join)
            .map(|(index, _)| index)
            .collect();
        let [join] = at_join[..] else { continue };
        if join == 0 || join + 1 == trip.calls.len() {
            continue;
        }
        let abroad = |calls: &[Call]| {
            calls.iter().all(|call| {
                t.places[call.place]
                    .country
                    .as_deref()
                    .is_some_and(|country| !country.eq_ignore_ascii_case(domestic))
            })
        };
        let abroad = match (abroad(&trip.calls[..join]), abroad(&trip.calls[join + 1..])) {
            (true, false) => Side::Before,
            (false, true) => Side::After,
            _ => continue,
        };
        let dates = t.services.get(trip.service);
        if dates.is_empty() {
            continue;
        }
        found.push(National {
            trip: id,
            join,
            abroad,
            dates,
        });
    }
    found
}

/// R001, foreign side: every trip of the run's foreign line that does not pass the join, as
/// legs in feed order.
pub(super) fn legs<'f>(t: &Timetable, feed: &'f Feed, run: &Run) -> Legs<'f> {
    let mut found = Legs {
        legs: Vec::new(),
        positions: Vec::new(),
        joining_trips: 0,
    };
    let agencies: Vec<Option<&str>> = feed
        .agencies
        .iter()
        .filter(|agency| agency.agency_name.as_deref() == Some(run.foreign.agency.as_str()))
        .map(|agency| agency.agency_id.as_deref())
        .collect();
    if agencies.is_empty() {
        return found;
    }
    let sole_agency = feed.agencies.len() == 1;
    let routes: Vec<&str> = feed
        .routes
        .iter()
        .filter(|route| {
            route.route_short_name.as_deref() == Some(run.foreign.route.as_str())
                && (agencies.contains(&route.agency_id.as_deref())
                    || (sole_agency && route.agency_id.is_none()))
        })
        .map(|route| &*route.route_id)
        .collect();
    if routes.is_empty() {
        return found;
    }
    let stop_index: HashMap<&str, usize> = feed
        .stops
        .iter()
        .enumerate()
        .rev()
        .map(|(index, stop)| (&*stop.stop_id, index))
        .collect();
    let name_of = |index: usize| feed.stops[index].stop_name.as_deref().unwrap_or("");
    let is_join = |index: usize| {
        name_of(index) == run.foreign.join
            || feed.stops[index]
                .parent_station
                .as_deref()
                .and_then(|parent| stop_index.get(parent))
                .is_some_and(|&parent| name_of(parent) == run.foreign.join)
    };
    let calendars = services(feed, t.horizon);
    let mut patterns: BTreeMap<Vec<ForeignCall<'f>>, usize> = BTreeMap::new();
    for (index, trip) in feed.trips.iter().enumerate() {
        if !routes.contains(&&*trip.route_id) {
            continue;
        }
        let Some(&dates) = calendars.get(&*trip.service_id) else {
            continue;
        };
        if dates.is_empty() {
            continue;
        }
        let mut calls = Vec::new();
        let mut positions = Vec::new();
        let mut joins = Vec::new();
        for row in feed.stop_times.trip_rows(index) {
            let row = feed.stop_times.get(row);
            let IdRef::Index(stop) = row.stop else {
                calls.clear();
                break;
            };
            let stop = stop as usize;
            if is_join(stop) {
                joins.push(calls.len());
            }
            let record = &feed.stops[stop];
            if let (Some(lat), Some(lon)) = (record.stop_lat, record.stop_lon) {
                positions.push((name_of(stop), Coord::new(lon, lat)));
            }
            calls.push(ForeignCall {
                name: name_of(stop),
                arrival: row.arrival_time.or(row.departure_time),
                departure: row.departure_time.or(row.arrival_time),
                pickup: row.pickup_type,
                dropoff: row.drop_off_type,
                timepoint: row.timepoint != Some(0),
            });
        }
        if calls.len() < 2 {
            continue;
        }
        let join = match joins[..] {
            [] => None,
            [join] if join + 1 == calls.len() => Some(Side::Before),
            [0] => Some(Side::After),
            _ => continue,
        };
        if join.is_some() {
            found.joining_trips += 1;
        }
        found.positions.extend(positions);
        match patterns.get(&calls) {
            Some(&leg) => {
                let leg = &mut found.legs[leg];
                leg.dates = leg.dates | dates;
                leg.trips.push((&trip.trip_id, dates));
            }
            None => {
                patterns.insert(calls.clone(), found.legs.len());
                found.legs.push(Leg {
                    trips: vec![(&trip.trip_id, dates)],
                    dates,
                    headsign: trip.trip_headsign.as_deref(),
                    wheelchair: tristate(trip.wheelchair_accessible),
                    bikes: tristate(trip.bikes_allowed),
                    calls,
                    join,
                });
            }
        }
    }
    found
}

/// R007: the candidate foreign parts. Each leg at the join is one; a part extends away from the
/// join by a leg that does not call at the join, meets it at a stop of the same name, and
/// leaves there (or arrives there) within the policy's wait, on a day both run.
pub(super) fn chains(legs: &[Leg<'_>], policy: &Policy) -> Vec<Chain> {
    let mut starting: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut ending: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, leg) in legs.iter().enumerate() {
        if leg.join.is_none() {
            starting.entry(leg.calls[0].name).or_default().push(index);
            let last = leg.calls.last().expect("a leg has calls");
            ending.entry(last.name).or_default().push(index);
        }
    }
    let wait_ok = |arrival: Option<i32>, departure: Option<i32>| {
        matches!((arrival, departure), (Some(a), Some(d))
            if (0..=policy.maximum_change_seconds).contains(&(d - a)))
    };
    let mut frontier: Vec<Chain> = legs
        .iter()
        .enumerate()
        .filter_map(|(index, leg)| {
            leg.join.map(|side| Chain {
                side,
                legs: vec![index],
                dates: leg.dates,
            })
        })
        .collect();
    let mut found = Vec::new();
    for changes in 0..=policy.maximum_changes {
        let mut next = Vec::new();
        if changes < policy.maximum_changes {
            for chain in &frontier {
                let extend = |other: usize| {
                    let dates = chain.dates & legs[other].dates;
                    (!dates.is_empty()).then_some(dates)
                };
                match chain.side {
                    Side::Before => {
                        let first = &legs[chain.legs[0]].calls[0];
                        for &other in ending.get(first.name).into_iter().flatten() {
                            let arrival = legs[other].calls.last().expect("calls").arrival;
                            if let Some(dates) = extend(other)
                                && wait_ok(arrival, first.departure)
                            {
                                let mut chained = vec![other];
                                chained.extend(&chain.legs);
                                next.push(Chain {
                                    side: chain.side,
                                    legs: chained,
                                    dates,
                                });
                            }
                        }
                    }
                    Side::After => {
                        let last = legs[*chain.legs.last().expect("legs")]
                            .calls
                            .last()
                            .expect("calls");
                        for &other in starting.get(last.name).into_iter().flatten() {
                            let departure = legs[other].calls[0].departure;
                            if let Some(dates) = extend(other)
                                && wait_ok(last.arrival, departure)
                            {
                                let mut chained = chain.legs.clone();
                                chained.push(other);
                                next.push(Chain {
                                    side: chain.side,
                                    legs: chained,
                                    dates,
                                });
                            }
                        }
                    }
                }
            }
        }
        found.append(&mut frontier);
        frontier = next;
    }
    found
}
