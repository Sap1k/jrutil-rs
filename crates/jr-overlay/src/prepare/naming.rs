//! The names a source's trips, routes, agencies and stops have in the IDs they are published
//! under (OVL-R145, R146, R147). `jr_model::identity` holds the formats; what goes into them is
//! decided here, once per source.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use jr_model::identity::{native, overlay};
use jr_model::{PublicId, Rule};

use super::source::PreparedSource;

/// With `native_ids`, what the source adds is named after its own identifiers under its key
/// namespace: a stop place `<ns>:stop:<DHID station>` (another stop ID stands for itself), a
/// route `<ns>:route:<public number>`, a trip `<ns>:trip:<public number>:<trip number>`, an
/// agency `<ns>:agency:<agency ID>`. The stops of one DHID station are one stop place, and one
/// the base already has under that ID (a through run's, THRU-R005) is that place.
///
/// A trip number several of the route's trips have takes the departure at the first stop
/// (`...:028004:1044`), which also stands for a missing number; trips still alike, and further
/// routes of one number, are counted `~2`, `~3` in the order of the feed's IDs.
///
/// DELFI numbers its trip IDs anew with every release, but not its stops, lines and trips; and a
/// person can read those.
pub const OVL_R145: Rule = Rule {
    id: "OVL-R145",
    summary: "a source asking for it names what it adds after its own stops, lines and trips",
};

/// A trip the overlay publishes is named after the source trip that states it, under the
/// source's key namespace: a national trip as the source runs it `<trip>:<ns>:<name>`, a trip
/// only the source has `<ns>:trip:<name>`. The name is the operator's line and course where the
/// profile has a crosswalk (R019; a trip the crosswalk lacks has only the 8 hex below), else the
/// source's trip ID. A national trip keeps its own ID on the days no source states it.
///
/// Trips of one name that differ each take 8 hex of what differs behind it: parts of a national
/// trip of their stops and times, added trips of everything published of them, the trips their
/// block links them to included. Trips of one name that do not differ are one trip.
///
/// No name depends on the days a trip runs. The regional exports cover a window that moves with
/// every release; names made of the days (as the reference's were) changed for 97 % of PID's
/// trips from one release to the next, and a router on the older one lost their realtime. PID
/// keeps its trip IDs; IDS JMK numbers its trips anew in every export and gives old numbers to
/// other trips, but keeps line and course.
pub const OVL_R146: Rule = Rule {
    id: "OVL-R146",
    summary: "overlay trips are named after the source's trips, never after their days",
};

/// The stops, routes and agencies a source adds are named under its key namespace after its own
/// identifiers: a boarding point `<ns>:stop:<stop ID>` (one several sources share, after the
/// first of its stops by source and ID), a stop place `<ns>:stop:<parent station>`, or for a flat
/// group `<ns>:stop:<group key>`; where groups of several names share the key, the group's first
/// stop ID follows it, and where the key is a stop's own ID, `place` does. A route is
/// `<ns>:route:<route ID>`, followed by the national line it runs for, if any; an agency
/// `<ns>:agency:<agency ID>`.
///
/// Both regions keep their stop and route IDs from release to release.
pub const OVL_R147: Rule = Rule {
    id: "OVL-R147",
    summary: "a source's stops, routes and agencies are published under its own IDs",
};

pub const RULES: &[Rule] = &[OVL_R145, OVL_R146, OVL_R147];

/// What names a source trip, part by part; empty for a trip the crosswalk lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TripName(Vec<Box<str>>);

impl TripName {
    fn new(parts: &[&str]) -> Self {
        Self(parts.iter().map(|&part| part.into()).collect())
    }

    pub fn parts(&self) -> Vec<&str> {
        self.0.iter().map(|part| &**part).collect()
    }

    /// The variant behind the name, where `alike` trips have it or there is none.
    fn variant(&self, alike: usize, variant: impl FnOnce() -> String) -> Option<String> {
        (alike > 1 || self.0.is_empty()).then(variant)
    }
}

/// The names of one source.
#[derive(Clone, Debug, Default)]
pub struct Naming {
    namespace: Box<str>,
    /// By index into the source's `routes`.
    routes: Vec<Box<str>>,
    /// By index into the source's `trips`.
    trips: Vec<TripName>,
}

impl Naming {
    pub fn of(source: &PreparedSource<'_>) -> Self {
        let (routes, trips) = if source.profile.native_ids {
            by_number(source)
        } else {
            by_id(source)
        };
        Self {
            namespace: source.profile.key_namespace.clone(),
            routes,
            trips,
        }
    }

    /// The name of a source trip.
    pub fn trip(&self, trip: u32) -> &TripName {
        &self.trips[trip as usize]
    }

    /// National trip `trip` as the source trips of this name run it, one of `alike` parts of
    /// that name.
    pub fn part(
        &self,
        trip: &PublicId,
        name: &TripName,
        alike: usize,
        variant: impl FnOnce() -> String,
    ) -> PublicId {
        let variant = name.variant(alike, variant);
        overlay::slice(trip, &self.namespace, &name.parts(), variant.as_deref())
    }

    /// A trip only the source has, one of `alike` of that name.
    pub fn added(
        &self,
        name: &TripName,
        alike: usize,
        variant: impl FnOnce() -> String,
    ) -> PublicId {
        let variant = name.variant(alike, variant);
        overlay::added_trip(&self.namespace, &name.parts(), variant.as_deref())
    }

    /// One of the source's routes, for the national line it runs for, if any.
    pub fn route(&self, route: u32, line: Option<&str>) -> PublicId {
        overlay::route(&self.namespace, &self.routes[route as usize], line)
    }

    pub fn agency(&self, agency: &str) -> PublicId {
        overlay::agency(&self.namespace, agency)
    }

    pub fn post(&self, stop_id: &str) -> PublicId {
        overlay::stop(&self.namespace, &[stop_id])
    }
}

/// R146, R147: routes by ID, trips by line and course or by ID.
fn by_id(source: &PreparedSource<'_>) -> (Vec<Box<str>>, Vec<TripName>) {
    let feed = &source.feed;
    let routes = source.routes.iter();
    let routes = routes.map(|route| feed.routes[route.feed_index as usize].route_id.clone());
    let crosswalked = source.profile.hooks.operational_crosswalk.is_some();
    let trips = source.trips.iter().map(|trip| match trip.operational {
        Some(index) => {
            let row = &source.crosswalk[index as usize];
            TripName::new(&[&row.line, &row.course])
        }
        None if crosswalked => TripName::default(),
        None => TripName::new(&[&feed.trips[trip.feed_index as usize].trip_id]),
    });
    (routes.collect(), trips.collect())
}

/// R145: routes by public number, trips by line and trip number.
fn by_number(source: &PreparedSource<'_>) -> (Vec<Box<str>>, Vec<TripName>) {
    let feed = &source.feed;
    let route = |index: usize| &feed.routes[source.routes[index].feed_index as usize];
    let lines: Vec<&str> = (0..source.routes.len())
        .map(|index| {
            let number = route(index).route_short_name.as_deref().map(str::trim);
            number
                .filter(|number| !number.is_empty())
                .unwrap_or(&route(index).route_id)
        })
        .collect();
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by_key(|&index| &route(index).route_id);
    let route_counts = counts(&lines, &order);

    let trip = |index: usize| &feed.trips[source.trips[index].feed_index as usize];
    let mut labels: Vec<(u32, Vec<String>)> = source
        .trips
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let number = trip(index).trip_short_name.as_deref().map(str::trim);
            let label = number
                .filter(|number| !number.is_empty())
                .map_or_else(|| start(source, index), str::to_owned);
            (row.route, vec![label])
        })
        .collect();
    let mut uses: HashMap<(u32, Vec<String>), usize> = HashMap::new();
    for label in &labels {
        *uses.entry(label.clone()).or_default() += 1;
    }
    for (index, label) in labels.iter_mut().enumerate() {
        if uses[&*label] > 1 {
            label.1.push(start(source, index));
        }
    }
    let mut order: Vec<usize> = (0..labels.len()).collect();
    order.sort_by_key(|&index| &trip(index).trip_id);
    let trip_counts = counts(&labels, &order);

    let routes: Vec<Box<str>> = lines
        .iter()
        .zip(route_counts)
        .map(|(line, count)| native::counted(line, count).into())
        .collect();
    let trips = labels
        .iter()
        .zip(trip_counts)
        .map(|((route, label), count)| {
            let (last, label) = label.split_last().expect("a label has a number or a time");
            let mut name = vec![&*routes[*route as usize]];
            name.extend(label.iter().map(String::as_str));
            let last = native::counted(last, count);
            name.push(&last);
            TripName::new(&name)
        })
        .collect();
    (routes, trips)
}

/// Counts what shares a name from 1, in `order`.
fn counts<K: Hash + Eq>(names: &[K], order: &[usize]) -> Vec<usize> {
    let mut seen: HashMap<&K, usize> = HashMap::new();
    let mut counts = vec![1; names.len()];
    for &index in order {
        let count = seen.entry(&names[index]).or_default();
        *count += 1;
        counts[index] = *count;
    }
    counts
}

/// A trip's departure at its first stop, `HHMM` of its service day as the feed states it.
fn start(source: &PreparedSource<'_>, trip: usize) -> String {
    let minutes = source
        .trip_calls(&source.trips[trip])
        .first()
        .and_then(|call| call.departure.or(call.arrival))
        .unwrap_or_default()
        / 60;
    format!("{:02}{:02}", minutes / 60, minutes % 60)
}

/// The stop place of every group of a source, unless the registry pins one (R145, R147).
pub fn places(source: &PreparedSource<'_>) -> Vec<PublicId> {
    let namespace = &source.profile.key_namespace;
    let stop_id = |stop: u32| &*source.feed.stops[stop as usize].stop_id;
    if source.profile.native_ids {
        let station = |group: &super::StopGroup| match group.parent {
            true => native::place(namespace, &group.key),
            false => native::place(namespace, stop_id(group.members[0])),
        };
        return source.groups.iter().map(station).collect();
    }
    let stop_ids: HashSet<&str> = source.feed.stops.iter().map(|s| &*s.stop_id).collect();
    let mut sharing: HashMap<&str, usize> = HashMap::new();
    for group in source.groups.iter().filter(|group| !group.parent) {
        *sharing.entry(&group.key).or_default() += 1;
    }
    let place = |group: &super::StopGroup| {
        let key = &*group.key;
        if group.parent {
            overlay::stop(namespace, &[key])
        } else if stop_ids.contains(key) {
            overlay::stop(namespace, &[key, "place"])
        } else if sharing[key] == 1 {
            overlay::stop(namespace, &[key])
        } else {
            let first = group.members.iter().map(|&stop| stop_id(stop)).min();
            overlay::stop(namespace, &[key, first.expect("a group has stops")])
        }
    };
    source.groups.iter().map(place).collect()
}
