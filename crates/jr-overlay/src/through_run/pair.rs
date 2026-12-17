//! THRU-R002: which foreign part each national trip pairs with, day by day.

use std::collections::BTreeMap;

use jr_model::{DateSet, OptTime, ServiceTime, Timetable};

use super::select::{Chain, Leg, National};
use super::{Policy, Side};

/// How well a foreign part fits a national trip: fewer changes, then more agreeing calls, then
/// less difference in all, is better (lower orders first).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Fit {
    changes: usize,
    disagreeing: usize,
    difference: i32,
}

/// The days a national trip pairs with one foreign part.
pub(super) struct Part {
    pub dates: DateSet,
    pub chain: usize,
}

pub(super) struct Pairing {
    /// Per national trip, in date order.
    pub parts: Vec<Vec<Part>>,
    /// Per national trip, the days left whole for a tie.
    pub contested: Vec<DateSet>,
}

/// Whether a foreign part on the national trip's side abroad fits it, and how well.
fn fit(
    t: &Timetable,
    national: &National,
    chain: &Chain,
    legs: &[Leg<'_>],
    policy: &Policy,
) -> Option<Fit> {
    let tolerance = policy.maximum_time_difference_seconds;
    let reach = policy.maximum_end_difference_seconds;
    if chain.side != national.abroad {
        return None;
    }
    let calls = &t.trips[national.trip].calls;
    let seconds = |time: OptTime| time.get().map(ServiceTime::seconds);
    let join = &calls[national.join];
    let joining = &legs[chain.joining()].calls;
    let first = &legs[chain.legs[0]].calls[0];
    let last = legs[*chain.legs.last().expect("a chain has legs")]
        .calls
        .last()
        .expect("a leg has calls");
    let (national_join, foreign_join, shared, covers) = match chain.side {
        Side::Before => {
            let start = calls[0].departure.get().or(calls[0].arrival.get());
            (
                seconds(join.arrival).or(seconds(join.departure)),
                joining.last().expect("a leg has calls").arrival,
                &calls[..national.join],
                matches!((first.departure, start), (Some(f), Some(n))
                    if f <= n.seconds() + reach),
            )
        }
        Side::After => {
            let end = calls.last().expect("a national trip has calls");
            let end = end.arrival.get().or(end.departure.get());
            (
                seconds(join.departure).or(seconds(join.arrival)),
                joining[0].departure,
                &calls[national.join + 1..],
                matches!((last.arrival, end), (Some(f), Some(n))
                    if f + reach >= n.seconds()),
            )
        }
    };
    let (Some(national_join), Some(foreign_join)) = (national_join, foreign_join) else {
        return None;
    };
    let join_difference = (national_join - foreign_join).abs();
    if !covers || join_difference > tolerance {
        return None;
    }
    let join_index = match chain.side {
        Side::Before => joining.len() - 1,
        Side::After => 0,
    };
    let foreign_times: Vec<i32> = chain
        .legs
        .iter()
        .flat_map(|&leg| {
            let at_join = leg == chain.joining();
            legs[leg]
                .calls
                .iter()
                .enumerate()
                .filter(move |&(index, _)| !(at_join && index == join_index))
                .map(|(_, call)| call)
        })
        .flat_map(|call| [call.arrival, call.departure])
        .flatten()
        .collect();
    let mut agreeing = 0;
    let mut difference = join_difference;
    for call in shared {
        let nearest = [seconds(call.arrival), seconds(call.departure)]
            .into_iter()
            .flatten()
            .flat_map(|time| foreign_times.iter().map(move |&other| (time - other).abs()))
            .min();
        if let Some(nearest) = nearest.filter(|&nearest| nearest <= tolerance) {
            agreeing += 1;
            difference += nearest;
        }
    }
    (agreeing >= shared.len().min(2)).then_some(Fit {
        changes: chain.changes(),
        disagreeing: shared.len() - agreeing,
        difference,
    })
}

/// Each day goes to the national trip's best-fitting part; a tie for best, or a foreign leg in
/// the best parts of two national trips on one day, pairs neither.
pub(super) fn pair(
    t: &Timetable,
    nationals: &[National],
    legs: &[Leg<'_>],
    chains: &[Chain],
    policy: &Policy,
) -> Pairing {
    let mut candidates: BTreeMap<(usize, Fit, usize), DateSet> = BTreeMap::new();
    for (n, national) in nationals.iter().enumerate() {
        for (c, chain) in chains.iter().enumerate() {
            let days = national.dates & chain.dates;
            if days.is_empty() {
                continue;
            }
            if let Some(fit) = fit(t, national, chain, legs, policy) {
                candidates.insert((n, fit, c), days);
            }
        }
    }
    let mut contested = vec![DateSet::EMPTY; nationals.len()];
    let mut decided = vec![DateSet::EMPTY; nationals.len()];
    let mut won: Vec<(usize, usize, DateSet)> = Vec::new();
    let mut group: Vec<(usize, usize, DateSet)> = Vec::new();
    let mut keys = candidates.iter().peekable();
    while let Some((&(n, fit, c), &days)) = keys.next() {
        group.push((n, c, days - decided[n]));
        if keys
            .peek()
            .is_some_and(|(key, _)| (key.0, key.1) == (n, fit))
        {
            continue;
        }
        let (mut seen, mut twice) = (DateSet::EMPTY, DateSet::EMPTY);
        for &(_, _, days) in &group {
            twice = twice | (seen & days);
            seen = seen | days;
        }
        contested[n] = contested[n] | twice;
        decided[n] = decided[n] | seen;
        won.extend(group.drain(..).map(|(n, c, days)| (n, c, days - twice)));
    }
    let mut taken = vec![(DateSet::EMPTY, DateSet::EMPTY); legs.len()];
    for &(_, c, days) in &won {
        for &leg in &chains[c].legs {
            let (seen, twice) = &mut taken[leg];
            *twice = *twice | (*seen & days);
            *seen = *seen | days;
        }
    }
    let mut parts: Vec<Vec<Part>> = (0..nationals.len()).map(|_| Vec::new()).collect();
    for (n, c, days) in won {
        let twice = chains[c]
            .legs
            .iter()
            .fold(DateSet::EMPTY, |all, &leg| all | taken[leg].1)
            & days;
        contested[n] = contested[n] | twice;
        let days = days - twice;
        if !days.is_empty() {
            parts[n].push(Part {
                dates: days,
                chain: c,
            });
        }
    }
    for list in &mut parts {
        list.sort_by_key(|part| part.dates.first());
    }
    Pairing { parts, contested }
}
