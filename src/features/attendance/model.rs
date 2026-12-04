//! Attendance domain types. Course-wise data reuses sastrakit's
//! `AttendanceRecord` / `AbsentHourRecord`; only what sastrakit lacks is
//! defined here.

// TODO(sastrakit): `AbsentHourRecord` has no 1:1 equivalent; the closest is the
// hour-wise `AttendanceLogView` (filter `status` for absences).
pub use sastrakit::{AttendanceLogView as AbsentHourRecord, AttendanceView as AttendanceRecord};

// Date / weekday / period primitives are shared with the timetable feature.
pub use crate::features::timetable::model::{LocalDate, PeriodNo, Weekday};

/// Mon..Fri counter (working days, periods per day, corrections). Working
/// Saturdays are credited to the weekday whose order they follow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerWeekday<T> {
    pub mon: T,
    pub tue: T,
    pub wed: T,
    pub thu: T,
    pub fri: T,
}

/// Minimum attendance the student must keep, in whole percent (default 75).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target(pub u8);

/// Raw state of one hour as reported by the portal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HourStatus {
    Present,
    Absent,
    NotScheduled,
}

/// Why an hour's effective status differs from the portal's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HourOverride {
    None,
    Od,           // user claims On-Duty: counts as present
    ManualAbsent, // user expects an absent that the portal hasn't posted yet
    OdSuperseded, // OD was placed on an empty slot that the portal has since filled
}

/// What the timetable says about an hour, independent of what the portal marked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PlannedSlot {
    /// No timetable for this day (not loaded, Sunday, or a Saturday whose
    /// weekday order isn't known yet).
    #[default]
    Unknown,
    /// A class is scheduled: course name from the timetable.
    Class(String),
    /// Nothing scheduled in this period.
    Free,
    /// The lunch break.
    Lunch,
}

/// One hour cell in the hour-wise grid after merging portal data, timetable
/// and user overrides.
#[derive(Clone, Debug, PartialEq)]
pub struct HourCell {
    pub period: PeriodNo, // 1-based teaching period, same numbering as the timetable
    pub raw: HourStatus,  // portal value
    pub effective: HourStatus, // after overrides
    pub override_kind: HourOverride, // which override (if any) applied
    pub course_code: Option<String>, // from timetable slot, normalised
    pub course_name: Option<String>, // description from AttendanceRecord
    pub time_label: Option<String>, // start time from timetable BellSchedule
    pub planned: PlannedSlot, // timetable's view of this hour (logic::attach_courses)
}

/// One day of the hour-wise grid.
#[derive(Clone, Debug, PartialEq)]
pub struct DayRecord {
    pub date: LocalDate,
    pub follows: Option<Weekday>, // weekday order used (timetable::logic::day_order_for)
    pub hours: Vec<HourCell>,
}

/// Day totals derived from `DayRecord::hours` (effective statuses).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DayTotals {
    pub present: u32,
    pub absent: u32,
    pub scheduled: u32,
}

/// Monthly cumulative row (present / absent / OD / medical). Missing from sastrakit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CumulativeMonth {
    pub month_year: String,
    pub present: u32,
    pub absent: u32,
    pub od_present: u32,
    pub od_absent: u32,
    pub medical: u32,
}

/// Course-wise attendance after applying user overrides. Wraps the portal
/// record so the original numbers stay available for "portal vs adjusted".
#[derive(Clone, Debug, PartialEq)]
pub struct CourseView {
    pub record: AttendanceRecord, // untouched portal numbers
    pub present: u32,             // adjusted
    pub absent: u32,              // adjusted
    pub total: u32,               // adjusted
    pub percent: Option<f32>,     // recomputed from adjusted numbers; None when total == 0
}

/// Headline numbers for the summary card.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Summary {
    pub present: u32,
    pub absent: u32,
    pub total: u32,
    pub percent: Option<f32>,
}

/// Traffic-light level shown on cards and rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Safe,    // above target with a comfortable bunk margin
    Caution, // above target but margin <= caution threshold
    Below,   // under target; show classes-needed-to-recover
}

/// What the bottom of the screen lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ViewMode {
    #[default]
    Coursewise,
    Hourwise,
}

/// Hour-wise list filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DayFilter {
    #[default]
    All,
    AbsentOnly, // days with at least one effective absent
}

/// Which edit mode the hour chips are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EditMode {
    #[default]
    View,
    MarkOd,
    MarkAbsent,
}

/// Everything the attendance screen renders from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttendanceSnapshot {
    pub courses: Vec<AttendanceRecord>, // sastrakit: Sastrakit::attendance_summary
    pub absent_hours: Vec<AbsentHourRecord>, // sastrakit: Sastrakit::attendance_logs
    pub days: Vec<DayRecord>,           // hour-wise grid (missing from sastrakit)
    pub cumulative: Vec<CumulativeMonth>, // monthly table (missing from sastrakit)
    pub fetched_at_unix: Option<i64>,   // when the portal data was fetched
}
