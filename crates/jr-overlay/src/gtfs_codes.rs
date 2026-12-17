//! GTFS's enumerated codes as the model's values: one reading for every feed the crate takes.

use jr_model::timetable::{Boarding, Tristate};

/// `pickup_type` and `drop_off_type`: 1 none, 2 phone the agency, 3 ask the driver, else
/// regular.
pub(crate) fn boarding(code: Option<i32>) -> Boarding {
    match code {
        Some(1) => Boarding::None,
        Some(2) => Boarding::PhoneAgency,
        Some(3) => Boarding::AskDriver,
        _ => Boarding::Regular,
    }
}

/// `wheelchair_boarding`, `wheelchair_accessible` and `bikes_allowed`: 1 yes, 2 no, else
/// unknown.
pub(crate) fn tristate(code: Option<i32>) -> Tristate {
    match code {
        Some(1) => Tristate::Yes,
        Some(2) => Tristate::No,
        _ => Tristate::Unknown,
    }
}
