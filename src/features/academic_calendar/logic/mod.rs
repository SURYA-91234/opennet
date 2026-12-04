//! Pure calendar logic. No IO, no clock: `today` is always a parameter.
//! Date arithmetic reuses `timetable::logic::{weekday_of, add_days}`.
//!
//! `query` is the consumer API used by timetable, attendance and home.

pub mod agenda;
pub mod month;
pub mod parse;
pub mod program; // which calendar track a student follows (from the portal profile)
pub mod query;

pub use agenda::{agenda, matches_filter, search, upcoming_summary};
pub use month::{add_months, days_in_month, month_grid, month_of, nearest_month_with_data};
pub use program::track_for_program;
pub use query::{
    calendar_days, day_entry, day_order_for, events_between, events_on, is_holiday,
    is_instructional, semester_bounds, semester_for, working_days_between,
};
