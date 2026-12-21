//! Source trips added as their own trips (OVL-R090, R095).

use std::collections::HashMap;

use jr_model::identity::overlay;
use jr_model::timetable::{Boarding, Mode, Tristate};
use jr_model::{DateSet, Diagnostics, PlaceId, PublicId, Rule};

use super::blocks::{Blocked, Blocks};
use super::claims::Resolved;
use super::headsign::Headsigns;
use super::stops::{OutStop, Stops};
use crate::authority::{Authority, AuthorityLine, Projection, TargetRoute};
use crate::gtfs_codes::{boarding, tristate};
use crate::prepare::{PlaceRef, Prepared, TripName};

/// A projected source trip is added on its projected days on which no base trip represents it
/// (R085). Equivalent additions (same mode, public line number, days and calls at the same
/// places and times) collapse into one, represented by the first by (source, trip ID); every
/// member maps to it. Additions of one source and name (R146) that differ in nothing published but
/// their days are one as well. An addition has its representative's ID (R146,
/// or the source's own, R145), on the projection's target route, with the source trip's fields
/// and full headsign (R092). (Calls at source-native places compare by their source stop, as in the reference.)
pub const OVL_R090: Rule = Rule {
    id: "OVL-R090",
    summary: "projected source trips not represented by a base trip are added; equivalents collapse",
};

/// An added trip's calls are its representative's source calls with their (folded) times, the
/// output boarding point of each stop (R079), the source's stop sequences, boarding rules and
/// timepoints and full stop headsigns; it has no kilometres.
///
/// "Times come from the projected calls, not the raw row."
pub const OVL_R095: Rule = Rule {
    id: "OVL-R095",
    summary: "added trips carry their source calls with output boarding points",
};

pub const RULES: &[Rule] = &[OVL_R090, OVL_R095];

/// One added trip.
#[derive(Clone, Debug)]
pub struct Addition {
    pub id: PublicId,
    /// The representative: source and trip index.
    pub source: u32,
    pub trip: u32,
    /// Every member (source, trip) and its days, sorted by (source, trip ID).
    pub members: Vec<(u32, u32, DateSet)>,
    pub line: AuthorityLine,
    pub dates: DateSet,
    pub content: Content,
    /// R148: the source's block it is published in.
    pub block: Option<String>,
}

/// What an added trip is published as, its days and block aside. Trips of one name are one trip
/// when this is equal, so whatever the batch publishes of an added trip comes from here.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Content {
    pub route: TargetRoute,
    pub direction: Option<u8>,
    pub headsign: Option<String>,
    pub short_name: Option<Box<str>>,
    pub wheelchair: Tristate,
    pub bikes: Tristate,
    pub calls: Vec<AddedCall>,
}

/// A call of an added trip (R095).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AddedCall {
    pub stop: OutStop,
    /// Seconds from the service day's midnight.
    pub arrival: Option<i32>,
    pub departure: Option<i32>,
    pub sequence: i32,
    pub headsign: Option<String>,
    pub pickup: Boarding,
    pub dropoff: Boarding,
    pub timepoint: bool,
}

impl Content {
    /// The content of a projected source trip.
    fn of(
        prepared: &Prepared<'_>,
        projection: &Projection,
        stops: &Stops,
        headsigns: &mut Headsigns,
        diagnostics: &mut Diagnostics,
    ) -> Self {
        let (at, index) = (projection.source, projection.trip);
        let source = &prepared.sources[at as usize];
        let trip = &source.trips[index as usize];
        let row = &source.feed.trips[trip.feed_index as usize];
        let calls = source.trip_calls(trip);
        let raw = row.trip_headsign.as_deref();
        let applies = headsigns.applies(prepared, at, index);
        // R142: the terminal, as the national timetable shows it, and no stop headsigns.
        let terminal = source.profile.trips.terminal_headsigns;
        let headsign = if terminal {
            Some(headsigns.terminal(prepared, at, index, raw.unwrap_or("")))
        } else if applies {
            Some(headsigns.full(prepared, at, index, None, raw.unwrap_or(""), diagnostics))
        } else {
            raw.map(str::to_owned)
        };
        let ordered = calls
            .windows(2)
            .all(|w| matches!((w[0].sequence, w[1].sequence), (Some(a), Some(b)) if a < b));
        let calls = calls.iter().enumerate().map(|(ordinal, call)| {
            let row = source.feed.stop_times.get(call.row as usize);
            let headsign = match row.stop_headsign {
                Some(raw) if !terminal && applies => {
                    Some(headsigns.full(prepared, at, index, call.sequence, raw, diagnostics))
                }
                Some(raw) if !terminal => Some(raw.to_owned()),
                _ => None,
            };
            AddedCall {
                stop: stops
                    .out(at, call.stop)
                    .expect("projected calls are placed"),
                arrival: call.arrival.filter(|&a| a >= 0),
                departure: call.departure.filter(|&d| d >= 0),
                sequence: if ordered {
                    call.sequence.unwrap_or(0)
                } else {
                    ordinal as i32 + 1
                },
                headsign,
                pickup: boarding(row.pickup_type),
                dropoff: boarding(row.drop_off_type),
                timepoint: row.timepoint != Some(0),
            }
        });
        Self {
            calls: calls.collect(),
            route: projection.target,
            direction: row.direction_id.and_then(|d| u8::try_from(d).ok()),
            headsign,
            short_name: row.trip_short_name.clone(),
            wheelchair: tristate(row.wheelchair_accessible),
            bikes: tristate(row.bikes_allowed),
        }
    }

    /// All of it as text, for the variant of R146. (Taken apart whole: a new field is an error
    /// here until it is written.)
    fn fields(&self, prepared: &Prepared<'_>, authority: &Authority, stops: &Stops) -> Vec<String> {
        let Self {
            route,
            direction,
            headsign,
            short_name,
            wheelchair,
            bikes,
            calls,
        } = self;
        let text = |value: Option<&str>| value.unwrap_or_default().to_owned();
        let number = |value: Option<i32>| value.map_or_else(String::new, |v| v.to_string());
        let mut fields = vec![
            authority.route_id(prepared, *route).to_string(),
            number(direction.map(i32::from)),
            text(headsign.as_deref()),
            text(short_name.as_deref()),
            (*wheelchair as i32).to_string(),
            (*bikes as i32).to_string(),
        ];
        for call in calls {
            let AddedCall {
                stop,
                arrival,
                departure,
                sequence,
                headsign,
                pickup,
                dropoff,
                timepoint,
            } = call;
            fields.extend([
                stops.id(prepared, *stop).to_string(),
                number(*arrival),
                number(*departure),
                sequence.to_string(),
                text(headsign.as_deref()),
                (*pickup as i32).to_string(),
                (*dropoff as i32).to_string(),
                timepoint.to_string(),
            ]);
        }
        fields
    }
}

/// A call as R090 compares it: its base place, or its (source, stop), and its times.
type CallKey = (
    Option<PlaceId>,
    Option<(u32, u32)>,
    Option<i32>,
    Option<i32>,
);

/// The equivalence of R090.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    mode: Option<Mode>,
    number: Box<str>,
    dates: DateSet,
    calls: Vec<CallKey>,
}

/// Projections that are one addition by the equivalence of R090.
struct Draft {
    /// The representative.
    source: u32,
    trip: u32,
    /// Projections and their days, sorted by (source, trip ID).
    members: Vec<(usize, DateSet)>,
    dates: DateSet,
    content: Content,
}

/// R090, additions in ID order.
pub fn plan(
    prepared: &Prepared<'_>,
    authority: &Authority,
    resolved: &Resolved,
    stops: &Stops,
    headsigns: &mut Headsigns,
    diagnostics: &mut Diagnostics,
) -> Vec<Addition> {
    let mut groups: Vec<(Key, Vec<usize>, DateSet)> = Vec::new();
    let mut index: HashMap<Key, usize> = HashMap::new();
    for (p, projection) in authority.projections.iter().enumerate() {
        let dates = projection.dates
            - resolved.represented[projection.source as usize][projection.trip as usize];
        if dates.is_empty() {
            continue;
        }
        let source = &prepared.sources[projection.source as usize];
        let trip = &source.trips[projection.trip as usize];
        let route = &source.routes[trip.route as usize];
        let key = Key {
            mode: route.mode,
            number: source.feed.routes[route.feed_index as usize]
                .route_short_name
                .clone()
                .unwrap_or_default(),
            dates,
            calls: source
                .trip_calls(trip)
                .iter()
                .map(|call| match call.place {
                    Some(PlaceRef::Base(place)) => {
                        (Some(place), None, call.arrival, call.departure)
                    }
                    _ => (
                        None,
                        Some((projection.source, call.stop)),
                        call.arrival,
                        call.departure,
                    ),
                })
                .collect(),
        };
        match index.get(&key) {
            Some(&at) => groups[at].1.push(p),
            None => {
                index.insert(key.clone(), groups.len());
                groups.push((key, vec![p], dates));
            }
        }
    }
    let trip_id = |source: u32, trip: u32| -> &str {
        let s = &prepared.sources[source as usize];
        &s.feed.trips[s.trips[trip as usize].feed_index as usize].trip_id
    };
    let in_order = |members: &mut Vec<(usize, DateSet)>| {
        members.sort_by(|&(a, _), &(b, _)| {
            let (pa, pb) = (&authority.projections[a], &authority.projections[b]);
            (pa.source, trip_id(pa.source, pa.trip)).cmp(&(pb.source, trip_id(pb.source, pb.trip)))
        });
    };
    let mut drafts: Vec<Draft> = groups
        .into_iter()
        .map(|(_, members, dates)| {
            let mut members: Vec<(usize, DateSet)> =
                members.into_iter().map(|member| (member, dates)).collect();
            in_order(&mut members);
            let first = &authority.projections[members[0].0];
            Draft {
                source: first.source,
                trip: first.trip,
                members,
                dates,
                content: Content::of(prepared, first, stops, headsigns, diagnostics),
            }
        })
        .collect();

    // R146: drafts of one name and content are of one kind; of one kind and block, one trip.
    let name = |draft: &Draft| -> &TripName {
        let source = &prepared.sources[draft.source as usize];
        source.naming.trip(draft.trip)
    };
    let mut kinds: HashMap<(u32, &TripName, &Content), usize> = HashMap::new();
    let blocked: Vec<Blocked<'_>> = drafts
        .iter()
        .map(|draft| {
            let source = &prepared.sources[draft.source as usize];
            let row = source.trips[draft.trip as usize].feed_index as usize;
            let next = kinds.len();
            Blocked {
                source: draft.source,
                block: source.feed.trips[row].block_id.as_deref(),
                kind: *kinds
                    .entry((draft.source, name(draft), &draft.content))
                    .or_insert(next),
            }
        })
        .collect();
    let blocks = Blocks::of(&blocked);
    let mut trips: Vec<Vec<usize>> = Vec::new();
    let mut trip_of: HashMap<(usize, Option<usize>), usize> = HashMap::new();
    let mut alike: HashMap<(u32, &TripName), usize> = HashMap::new();
    for (index, draft) in drafts.iter().enumerate() {
        let trip = (blocked[index].kind, blocks.of_trip[index]);
        let at = *trip_of.entry(trip).or_insert_with(|| {
            *alike.entry((draft.source, name(draft))).or_default() += 1;
            trips.push(Vec::new());
            trips.len() - 1
        });
        trips[at].push(index);
    }

    // What tells apart the trips of one name: their content and the trips their block links.
    let variant = |index: usize| {
        let fields = |draft: &Draft| draft.content.fields(prepared, authority, stops);
        let mut variant = fields(&drafts[index]);
        if let Some(block) = blocks.of_trip[index] {
            let linked = blocks.blocks[block].trips.iter().map(|&trip| {
                let draft = &drafts[trip];
                let mut linked: Vec<String> =
                    name(draft).parts().into_iter().map(str::to_owned).collect();
                linked.extend(fields(draft));
                linked
            });
            let mut linked: Vec<Vec<String>> = linked.collect();
            linked.sort_unstable();
            variant.extend(linked.into_iter().flatten());
        }
        overlay::variant(variant)
    };
    let named: Vec<(PublicId, Option<String>)> = trips
        .iter()
        .map(|trip| {
            let (first, draft) = (trip[0], &drafts[trip[0]]);
            let naming = &prepared.sources[draft.source as usize].naming;
            let name = name(draft);
            (
                naming.added(name, alike[&(draft.source, name)], || variant(first)),
                blocks.of_trip[first].map(|block| blocks.blocks[block].id.to_owned()),
            )
        })
        .collect();

    let mut additions: Vec<Addition> = Vec::with_capacity(trips.len());
    for ((id, block), trip) in named.into_iter().zip(trips) {
        let mut members = Vec::new();
        let mut dates = DateSet::EMPTY;
        for &index in &trip {
            members.append(&mut drafts[index].members);
            dates = dates | drafts[index].dates;
        }
        in_order(&mut members);
        let first = &authority.projections[members[0].0];
        additions.push(Addition {
            id,
            source: first.source,
            trip: first.trip,
            line: first.line.clone(),
            members: members
                .into_iter()
                .map(|(member, dates)| {
                    let member = &authority.projections[member];
                    (member.source, member.trip, dates)
                })
                .collect(),
            dates,
            content: drafts[trip[0]].content.clone(),
            block,
        });
    }
    additions.sort_by(|a, b| a.id.cmp(&b.id));
    additions
}
