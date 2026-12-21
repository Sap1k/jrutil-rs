//! The IDs a source gives what it adds, where it names it itself (OVL-R145).

use std::collections::HashMap;
use std::hash::Hash;

use jr_model::identity::native;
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

pub const RULES: &[Rule] = &[OVL_R145];

/// R145, by index into the source's `routes` and `trips`.
#[derive(Clone, Debug)]
pub struct OwnIds {
    pub routes: Vec<PublicId>,
    pub trips: Vec<PublicId>,
}

/// Counts what shares a name from 1, in `order`.
fn variants<K: Hash + Eq>(names: &[K], order: &[usize]) -> Vec<usize> {
    let mut seen: HashMap<&K, usize> = HashMap::new();
    let mut variants = vec![1; names.len()];
    for &index in order {
        let count = seen.entry(&names[index]).or_default();
        *count += 1;
        variants[index] = *count;
    }
    variants
}

pub fn own_ids(source: &PreparedSource<'_>) -> OwnIds {
    let feed = &source.feed;
    let namespace = &source.profile.key_namespace;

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
    let route_variants = variants(&lines, &order);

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
    let trip_variants = variants(&labels, &order);

    OwnIds {
        routes: lines
            .iter()
            .zip(&route_variants)
            .map(|(line, &variant)| native::route(namespace, line, variant))
            .collect(),
        trips: labels
            .iter()
            .zip(trip_variants)
            .map(|((route, label), variant)| {
                let route = *route as usize;
                let label: Vec<&str> = label.iter().map(String::as_str).collect();
                native::trip(
                    namespace,
                    lines[route],
                    route_variants[route],
                    &label,
                    variant,
                )
            })
            .collect(),
    }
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
