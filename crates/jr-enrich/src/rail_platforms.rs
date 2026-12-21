//! Rail platforms (`docs/rules/czptt.md`, CZPTT-R123–R125).
//!
//! CZPTT names a call's track by SŽ's operational numbering; a station board shows passengers
//! their own platform and track, which can be numbered completely differently. A reviewed map
//! (`czptt-tracks.csv`, learned from the boards) says which passenger platform and track each
//! CZPTT track is. Every platform and track it lists becomes a boarding point of the station,
//! keyed `sr70:board` so realtime can send a passenger there, and the calls of a mapped CZPTT
//! track board there. `Call::track` keeps the CZPTT track.

use std::collections::{BTreeMap, HashMap};

use jr_formats::czptt_tracks::{Row, Status};
use jr_model::handle::Handle;
use jr_model::identity::czptt;
use jr_model::timetable::{
    BindingMethod, BoardingPoint, BoardingPointKind, Entity, LocationRef, Namespace, PlaceKind,
    SourceKey, Tristate,
};
use jr_model::{
    BoardingPointId, Diagnostic, Diagnostics, Edit, EditBuilder, Edits, PlaceId, Rule, Severity,
    Timetable,
};
use serde::Serialize;

/// The pass name recorded in the timetable's history.
pub const PASS: &str = "rail_platforms";

/// Every `confident` and `stub` row's platform and track is one boarding point of its station
/// (the stop place keyed `sr70` = the row's code): kind `Platform`, ID `identity::czptt::board_point`,
/// public code `<platform>/<track>` when the board shows both, else the one it shows, no
/// position of its own. Rows naming no station of the timetable, or neither a platform nor a
/// track, are left out.
pub const CZPTT_R123: Rule = Rule {
    id: "CZPTT-R123",
    summary: "every mapped or stub platform and track is a boarding point of its station",
};

/// A passenger call whose track is a CZPTT track a `confident` row maps boards at that row's
/// platform and track; its track stays. A transfer that starts or ends at the CZPTT track moves
/// with the calls. A mapped track the timetable does not have is reported.
pub const CZPTT_R124: Rule = Rule {
    id: "CZPTT-R124",
    summary: "calls on a mapped CZPTT track board at its passenger platform and track",
};

/// Each of those boarding points carries `sr70:board` = `<code>:<platform>:<track>` (`-` for a
/// side not shown), valid as its station's `sr70` key. Published with its station even when no
/// call boards there (SERVING-R063): realtime sends passengers to it.
pub const CZPTT_R125: Rule = Rule {
    id: "CZPTT-R125",
    summary: "a board's platform and track are keyed sr70:board and published with their station",
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Summary {
    /// Boarding points made, and of them those no call boards at (stubs).
    pub points: usize,
    pub stubs: usize,
    /// CZPTT tracks mapped, and the passenger calls sent to their platform and track.
    pub mapped_tracks: usize,
    pub calls: usize,
    /// Transfers moved with the calls they connect.
    pub transfers: usize,
    /// Rows left out: their station or CZPTT track is not in the timetable.
    pub unknown_stations: usize,
    pub unknown_tracks: usize,
}

/// The `sr70:board` identifier of a platform and track at station `code`.
pub fn board_key(code: &str, platform: Option<&str>, track: Option<&str>) -> String {
    format!(
        "{code}:{}:{}",
        platform.unwrap_or("-"),
        track.unwrap_or("-")
    )
}

/// What a passenger is shown: `3/5` where the board shows both.
fn public_code(platform: Option<&str>, track: Option<&str>) -> Option<Box<str>> {
    match (platform, track) {
        (Some(platform), Some(track)) => Some(format!("{platform}/{track}").into()),
        (Some(one), None) | (None, Some(one)) => Some(one.into()),
        (None, None) => None,
    }
}

pub fn rail_platforms(
    timetable: &Timetable,
    rows: &[Row],
    diagnostics: &mut Diagnostics,
) -> (Edits, Summary) {
    let mut summary = Summary::default();
    let mut edits = EditBuilder::new(timetable, PASS);

    let mut stations: HashMap<&str, (PlaceId, &SourceKey)> = HashMap::new();
    for key in &timetable.keys {
        // A point trains only pass is no station: GTFS does not publish it.
        if let (true, Entity::Place(place)) = (key.namespace == Namespace::SR70, key.entity)
            && timetable.places[place].kind == PlaceKind::StopPlace
        {
            stations.insert(&key.identifier, (place, key));
        }
    }
    let mut tracks: HashMap<(PlaceId, &str), BoardingPointId> = HashMap::new();
    for (handle, point) in timetable.boarding_points.iter() {
        if let (BoardingPointKind::Track, Some(code)) = (point.kind, point.source_code.as_deref()) {
            tracks.insert((point.place, code), handle);
        }
    }

    // Points in row order of first appearance, so handles do not depend on hashing.
    let mut points: BTreeMap<(PlaceId, Option<&str>, Option<&str>), BoardingPointId> =
        BTreeMap::new();
    let mut mapped: HashMap<BoardingPointId, BoardingPointId> = HashMap::new();
    for row in rows {
        if row.status == Status::Other {
            continue;
        }
        let (platform, track) = (row.platform.as_deref(), row.track.as_deref());
        if platform.is_none() && track.is_none() {
            continue;
        }
        let Some(&(place, station_key)) = stations.get(&*row.sr70) else {
            summary.unknown_stations += 1;
            diagnostics.push(
                Diagnostic::new(
                    "czptt_platform_map_station_unknown",
                    Severity::Info,
                    format!("sr70:{}", row.sr70),
                    format!(
                        "czptt-tracks.csv line {}: no station has this code",
                        row.line
                    ),
                )
                .rule(CZPTT_R123),
            );
            continue;
        };
        let point = *points.entry((place, platform, track)).or_insert_with(|| {
            let station = &timetable.places[place].id;
            let handle = edits.add_boarding_point(
                CZPTT_R123,
                BoardingPoint {
                    id: czptt::board_point(station, platform, track),
                    place,
                    kind: BoardingPointKind::Platform,
                    public_code: public_code(platform, track),
                    source_code: None,
                    source_name: None,
                    description: None,
                    position: None,
                    wheelchair_boarding: Tristate::Unknown,
                },
            );
            edits.push(
                CZPTT_R125,
                Edit::AddKey(SourceKey {
                    namespace: Namespace::SR70_BOARD,
                    identifier: board_key(&row.sr70, platform, track).into_boxed_str(),
                    entity: Entity::BoardingPoint(handle),
                    valid_from: station_key.valid_from,
                    valid_to: station_key.valid_to,
                    binding: BindingMethod::Identity,
                }),
            );
            handle
        });
        let (Status::Confident, Some(code)) = (row.status, row.czptt_track.as_deref()) else {
            continue;
        };
        match tracks.get(&(place, code)) {
            Some(&track_point) => {
                mapped.insert(track_point, point);
            }
            None => {
                summary.unknown_tracks += 1;
                diagnostics.push(
                    Diagnostic::new(
                        "czptt_platform_map_track_unknown",
                        Severity::Info,
                        format!("sr70:{}:{code}", row.sr70),
                        format!(
                            "czptt-tracks.csv line {}: the station has no CZPTT track {code}",
                            row.line
                        ),
                    )
                    .rule(CZPTT_R124),
                );
            }
        }
    }
    summary.points = points.len();
    summary.mapped_tracks = mapped.len();

    let mut boarded = vec![false; points.len()];
    let first = timetable.boarding_points.len();
    for (trip, row) in timetable.trips.iter() {
        for (index, call) in row.calls.iter().enumerate() {
            let Some(&point) = call.track.and_then(|track| mapped.get(&track)) else {
                continue;
            };
            if !call.passenger || call.boarding_point != call.track {
                continue;
            }
            edits.push(
                CZPTT_R124,
                Edit::SetCallBoardingPoint {
                    trip,
                    call: u32::try_from(index).expect("a trip's calls fit u32"),
                    boarding_point: Some(point),
                },
            );
            boarded[point.index() - first] = true;
            summary.calls += 1;
        }
    }
    // A transfer leaves and reaches a train where its passengers now board.
    let moved = |end: Option<LocationRef>| match end {
        Some(LocationRef::BoardingPoint(track)) => Some(LocationRef::BoardingPoint(
            mapped.get(&track).copied().unwrap_or(track),
        )),
        other => other,
    };
    for (index, transfer) in timetable.transfers.iter().enumerate() {
        let (from, to) = (moved(transfer.from), moved(transfer.to));
        if (from, to) != (transfer.from, transfer.to) {
            edits.push(
                CZPTT_R124,
                Edit::SetTransferEnds {
                    transfer: u32::try_from(index).expect("transfers fit u32"),
                    from,
                    to,
                },
            );
            summary.transfers += 1;
        }
    }
    summary.stubs = boarded.iter().filter(|boarded| !**boarded).count();
    (edits.finish(), summary)
}

#[cfg(test)]
mod tests;
