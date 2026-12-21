//! Completing a path short of its header's foreign end (R126).

mod support;

use jr_czptt::Paths;
use jr_czptt::path::Path;
use jr_formats::czptt::{ForeignEnd, Location, TimetableMessage, Timing};
use support::*;

const NUMBER: &str = "5444";

fn abroad(mut location: Location) -> Location {
    location.country = "DE".into();
    location
}

fn timed(mut location: Location, timings: &[(&str, &str)]) -> Location {
    location.timings = timings
        .iter()
        .map(|(qualifier, time)| timing(qualifier, time, 0))
        .collect::<Vec<Timing>>();
    location
}

fn bad_schandau() -> Option<ForeignEnd> {
    Some(ForeignEnd {
        country: "DE".into(),
        primary_code: "10533".into(),
    })
}

/// Rumburk – Sebnitz, for Bad Schandau.
fn short() -> TimetableMessage {
    let mut message = timetable(vec![
        stop("56459", "09:31:00"),
        track(
            timed(abroad(stop("19626", "10:15:00")), &[("ALA", "10:15:00")]),
            "5",
        ),
    ]);
    message.foreign_destination = bad_schandau();
    numbered(message, "short", NUMBER)
}

/// The everyday train: on through Bad Schandau to Děčín.
fn everyday(core: &str, sebnitz: &str, amtshainersdorf: &str) -> TimetableMessage {
    let message = timetable(vec![
        stop("56459", "09:31:00"),
        track(
            timed(
                abroad(stop("19626", sebnitz)),
                &[("ALA", sebnitz), ("ALD", "10:18:00")],
            ),
            "7",
        ),
        abroad(stop("10232", amtshainersdorf)),
        timed(
            abroad(stop("10533", "10:39:00")),
            &[("ALA", "10:39:00"), ("ALD", "10:48:00")],
        ),
        stop("55659", "11:18:00"),
    ]);
    numbered(message, core, NUMBER)
}

fn path<'a>(paths: &'a Paths, core: &str) -> &'a Path {
    paths
        .paths
        .iter()
        .find(|path| path.pa.contains(core))
        .expect("the path survives")
}

fn calls(path: &Path) -> Vec<(&str, Option<i32>, Option<i32>)> {
    path.calls
        .iter()
        .map(|call| (&*call.code, call.arrival, call.departure))
        .collect()
}

#[test]
fn r126_a_short_path_takes_the_calls_to_its_foreign_destination_from_another_version() {
    let (paths, diagnostics) = compile(vec![
        annual(1, short()),
        annual(2, everyday("everyday", "10:15:00", "10:22:00")),
    ]);
    let completed = path(&paths, "short");
    assert_eq!(
        calls(completed),
        [
            ("56459", Some(hms(9, 31, 0)), Some(hms(9, 31, 0))),
            ("19626", Some(hms(10, 15, 0)), Some(hms(10, 18, 0))),
            ("10232", Some(hms(10, 22, 0)), Some(hms(10, 22, 0))),
            // It ends here: the everyday train's departure is not its own.
            ("10533", Some(hms(10, 39, 0)), Some(hms(10, 39, 0))),
        ]
    );
    let track = completed.calls[1].subsidiary.as_ref().map(|s| &*s.code);
    assert_eq!(track, Some("5"), "the path's own track at the join");
    assert_eq!(completed.parts.len(), 1, "one train, not two parts");
    assert_eq!(path(&paths, "everyday").calls.len(), 5);
    assert!(has(&diagnostics, "czptt_foreign_end_completed"));
}

#[test]
fn r126_a_version_at_another_time_or_under_another_number_is_not_used() {
    for other in [
        everyday("everyday", "10:14:00", "10:22:00"),
        numbered(
            everyday("everyday", "10:15:00", "10:22:00"),
            "everyday",
            "5446",
        ),
    ] {
        let (paths, diagnostics) = compile(vec![annual(1, short()), annual(2, other)]);
        assert_eq!(path(&paths, "short").calls.len(), 2);
        assert!(!has(&diagnostics, "czptt_foreign_end_completed"));
    }
}

#[test]
fn r126_versions_that_differ_on_the_way_are_not_used() {
    let versions = |second: &str| {
        compile(vec![
            annual(1, short()),
            annual(2, everyday("first", "10:15:00", "10:22:00")),
            annual(3, everyday("second", "10:15:00", second)),
        ])
    };
    let (paths, diagnostics) = versions("10:23:00");
    assert_eq!(path(&paths, "short").calls.len(), 2);
    assert!(has(&diagnostics, "czptt_foreign_end_ambiguous"));

    let (paths, diagnostics) = versions("10:22:00");
    assert_eq!(path(&paths, "short").calls.len(), 4);
    assert!(!has(&diagnostics, "czptt_foreign_end_ambiguous"));
}

#[test]
fn r126_a_foreign_origin_is_completed_the_same_way() {
    let mut late = timetable(vec![
        timed(abroad(stop("19626", "10:18:00")), &[("ALD", "10:18:00")]),
        stop("56459", "11:00:00"),
    ]);
    late.foreign_origin = bad_schandau();
    // The operator and the category are stated before the foreign origin only.
    let unstated = |location| operator(abroad(location), None);
    let version = timetable(vec![
        commercial(operator(stop("55659", "09:00:00"), Some("80")), "R"),
        timed(
            unstated(stop("10533", "09:40:00")),
            &[("ALA", "09:40:00"), ("ALD", "09:48:00")],
        ),
        unstated(stop("10232", "10:05:00")),
        timed(
            unstated(stop("19626", "10:18:00")),
            &[("ALA", "10:15:00"), ("ALD", "10:18:00")],
        ),
        stop("56459", "11:00:00"),
    ]);
    let (paths, _) = compile(vec![
        annual(1, numbered(late, "late", NUMBER)),
        annual(2, numbered(version, "everyday", NUMBER)),
    ]);
    let completed = path(&paths, "late");
    assert_eq!(
        calls(completed),
        [
            ("10533", Some(hms(9, 48, 0)), Some(hms(9, 48, 0))),
            ("10232", Some(hms(10, 5, 0)), Some(hms(10, 5, 0))),
            ("19626", Some(hms(10, 15, 0)), Some(hms(10, 18, 0))),
            ("56459", Some(hms(11, 0, 0)), Some(hms(11, 0, 0))),
        ]
    );
    assert_eq!(&*completed.calls[0].responsible_ru, "80");
    assert_eq!(&*completed.calls[0].category, "R");
}
