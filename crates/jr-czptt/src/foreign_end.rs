//! Completing a path that stops short of the foreign end its header names (R126).

use std::collections::{BTreeMap, BTreeSet};

use jr_formats::czptt::{ForeignEnd, Location, TimetableMessage, Timing};
use jr_model::{Diagnostic, Diagnostics, Rule, Severity};

use crate::merge::Merged;
use crate::policy::Policy;

/// SŽ's versions of one train differ in how far abroad they are written: the closure-day
/// version of 5444 Rumburk – Bad Schandau ends at Sebnitz, the everyday one has every call.
pub(crate) const R126: Rule = Rule {
    id: "CZPTT-R126",
    summary: "A path short of its header's foreign end takes the calls there from another version of its train",
};

#[derive(Clone, Copy)]
enum Side {
    Origin,
    Destination,
}

/// Calls found in another version of the train.
struct Completion {
    path: usize,
    side: Side,
    /// The other version's locations from the foreign origin to the path's first call, or from
    /// the path's last call to the foreign destination.
    locations: Vec<Location>,
    from: Box<str>,
}

pub(crate) fn complete(paths: &mut [Merged], policy: &Policy, diagnostics: &mut Diagnostics) {
    let short: Vec<(usize, Side, &ForeignEnd)> = paths
        .iter()
        .enumerate()
        .flat_map(|(index, path)| {
            let message = &path.message;
            [
                (Side::Origin, &message.foreign_origin),
                (Side::Destination, &message.foreign_destination),
            ]
            .into_iter()
            .filter_map(move |(side, end)| Some((index, side, end.as_ref()?)))
            .filter(|(_, _, end)| !message.locations.iter().any(|call| is_at(call, end)))
        })
        .collect();
    let numbers: BTreeSet<&str> = short
        .iter()
        .filter_map(|&(index, side, _)| join(&paths[index].message, side)?.train_number())
        .collect();
    let mut versions: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, path) in paths.iter().enumerate() {
        let own: BTreeSet<&str> = path
            .message
            .locations
            .iter()
            .filter_map(Location::train_number)
            .filter(|number| numbers.contains(number))
            .collect();
        for number in own {
            versions.entry(number).or_default().push(index);
        }
    }

    let mut completions = Vec::new();
    for (index, side, end) in short {
        let Some(join) = join(&paths[index].message, side) else {
            continue;
        };
        let candidates = join
            .train_number()
            .and_then(|number| versions.get(number))
            .into_iter()
            .flatten()
            .filter(|&&other| other != index);
        let mut found: Option<Completion> = None;
        let mut ambiguous = false;
        for &other in candidates {
            let version = &paths[other];
            let Some(locations) = stretch(&version.message.locations, join, end, side, policy)
            else {
                continue;
            };
            match &found {
                None => {
                    found = Some(Completion {
                        path: index,
                        side,
                        locations,
                        from: version.pa.clone(),
                    });
                }
                Some(first) => ambiguous |= !same_calls(&first.locations, &locations, policy),
            }
        }
        let Some(found) = found else { continue };
        if ambiguous {
            diagnostics.push(
                Diagnostic::new(
                    "czptt_foreign_end_ambiguous",
                    Severity::Warning,
                    &*paths[index].pa,
                    format!(
                        "versions of the train differ on the way to {}:{}; the path is left short",
                        end.country, end.primary_code
                    ),
                )
                .rule(R126),
            );
            continue;
        }
        completions.push(found);
    }

    for completion in completions {
        let path = &mut paths[completion.path];
        diagnostics.push(
            Diagnostic::new(
                "czptt_foreign_end_completed",
                Severity::Info,
                &*path.pa,
                format!(
                    "{} locations to the foreign {} are taken from {}",
                    completion.locations.len() - 1,
                    match completion.side {
                        Side::Origin => "origin",
                        Side::Destination => "destination",
                    },
                    completion.from
                ),
            )
            .rule(R126),
        );
        apply(&mut path.message.locations, completion, policy);
    }
}

/// The path's end that the foreign part would continue.
fn join(message: &TimetableMessage, side: Side) -> Option<&Location> {
    match side {
        Side::Origin => message.locations.first(),
        Side::Destination => message.locations.last(),
    }
}

fn is_at(location: &Location, end: &ForeignEnd) -> bool {
    location.country == end.country && location.primary_code == end.primary_code
}

fn is_passenger(location: &Location, policy: &Policy) -> bool {
    location.activities.contains(&policy.activities.passenger)
}

fn timing<'a>(location: &'a Location, qualifier: &str) -> Option<&'a Timing> {
    location
        .timings
        .iter()
        .find(|timing| &*timing.qualifier == qualifier)
}

/// When the path meets the other version: the arrival at its last call, the departure from its
/// first (either stands for the other, R028).
fn meeting(location: &Location, side: Side, policy: &Policy) -> Option<(i32, jiff::civil::Time)> {
    let arrival = timing(location, &policy.timing.arrival_qualifier);
    let departure = timing(location, &policy.timing.departure_qualifier);
    let timing = match side {
        Side::Origin => departure.or(arrival),
        Side::Destination => arrival.or(departure),
    }?;
    Some((timing.day_offset, timing.time))
}

/// The other version's locations between the join and the foreign end, both passenger calls,
/// when it is at the join under the same number at the same time.
fn stretch(
    locations: &[Location],
    join: &Location,
    end: &ForeignEnd,
    side: Side,
    policy: &Policy,
) -> Option<Vec<Location>> {
    let time = meeting(join, side, policy).filter(|_| is_passenger(join, policy))?;
    let at_join = locations.iter().position(|location| {
        location.country == join.country
            && location.primary_code == join.primary_code
            && location.operational_train_number == join.operational_train_number
            && is_passenger(location, policy)
            && meeting(location, side, policy) == Some(time)
    })?;
    let is_end = |location: &Location| is_at(location, end) && is_passenger(location, policy);
    let range = match side {
        Side::Origin => locations[..at_join].iter().rposition(is_end)?..=at_join,
        Side::Destination => {
            at_join..=at_join + 1 + locations[at_join + 1..].iter().position(is_end)?
        }
    };
    let first = stating_its_service(locations, *range.start());
    let rest = &locations[range.start() + 1..=*range.end()];
    Some(std::iter::once(first).chain(rest.iter().cloned()).collect())
}

/// A location with the operator and the category in force there, which a message may state at an
/// earlier location only (R033, R034).
fn stating_its_service(locations: &[Location], index: usize) -> Location {
    let mut location = locations[index].clone();
    let before = || locations[..index].iter().rev();
    if location.responsible_ru.is_none() {
        location.responsible_ru = before().find_map(|earlier| earlier.responsible_ru.clone());
    }
    let has_category =
        |l: &&Location| l.commercial_traffic_type.is_some() || l.traffic_type.is_some();
    if !has_category(&&location)
        && let Some(earlier) = before().find(has_category)
    {
        location.commercial_traffic_type = earlier.commercial_traffic_type.clone();
        location.traffic_type = earlier.traffic_type.clone();
    }
    location
}

/// Both versions call at the same places at the same times on the way. How long they stay at the
/// foreign end, or came to the join, is not taken from them.
fn same_calls(a: &[Location], b: &[Location], policy: &Policy) -> bool {
    let calls = |locations: &[Location]| -> Vec<_> {
        locations
            .iter()
            .filter(|location| is_passenger(location, policy))
            .map(|location| {
                (
                    location.country.clone(),
                    location.primary_code.clone(),
                    meeting(location, Side::Destination, policy),
                )
            })
            .collect()
    };
    calls(a) == calls(b)
}

fn apply(locations: &mut Vec<Location>, completion: Completion, policy: &Policy) {
    let mut added = completion.locations;
    let arrival = &policy.timing.arrival_qualifier;
    let departure = &policy.timing.departure_qualifier;
    match completion.side {
        Side::Destination => {
            // The other version's record of the join: it states the line onward (R032).
            let Some(join) = locations.pop() else { return };
            added[0].subsidiary = join.subsidiary;
            if let Some(end) = added
                .last_mut()
                .filter(|end| timing(end, arrival).is_some())
            {
                end.timings.retain(|timing| timing.qualifier != *departure);
            }
            locations.append(&mut added);
        }
        Side::Origin => {
            let Some(at_join) = added.pop() else { return };
            if let Some(join) = locations.first_mut()
                && timing(join, arrival).is_none()
                && let Some(reached) = timing(&at_join, arrival)
            {
                join.timings.insert(0, reached.clone());
            }
            if let Some(end) = added
                .first_mut()
                .filter(|end| timing(end, departure).is_some())
            {
                end.timings.retain(|timing| timing.qualifier != *arrival);
            }
            locations.splice(0..0, added);
        }
    }
}
