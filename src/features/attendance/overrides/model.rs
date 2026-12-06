//! Override records, keyed by (date, 1-based period) in timetable numbering.

use crate::features::attendance::model::{HourStatus, LocalDate, PeriodNo};

/// Key of one hour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HourKey {
    pub date: LocalDate,
    pub period: PeriodNo,
}

/// Portal status at the moment the override was placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OriginalStatus(pub HourStatus);

/// OD claim on one hour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OdMark {
    pub key: HourKey,
    pub original: OriginalStatus,
    pub created_unix: i64,
}

/// Manual absent on an hour the portal shows as not-scheduled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManualAbsent {
    pub key: HourKey,
    pub created_unix: i64,
}

/// Private note on why an hour was missed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AbsenceReason {
    Tag(String),    // one of the user's tags
    Custom(String), // free text
}

/// Everything the user has entered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OverrideStore {
    pub od: Vec<OdMark>,
    pub manual_absent: Vec<ManualAbsent>,
    pub reasons: Vec<(HourKey, AbsenceReason)>,
    pub reason_tags: Vec<String>, // defaults: Sick, Event, Club, Travel, Hospital
}

/// Result of tapping a chip in an edit mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleOutcome {
    Marked,
    Unmarked,
    Rejected(RejectReason),
}

/// Why a tap was refused (drives the toast text).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    AlreadyPresent,        // OD on an hour that's already present
    PortalAlreadyHasValue, // manual absent on a present/absent hour
    FutureDate,
    NoClass, // marking an empty hour with no class in the timetable
}
