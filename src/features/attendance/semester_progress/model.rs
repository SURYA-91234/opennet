//! Semester progress types.

use crate::features::attendance::bunk_planner::model::ExamKind;
use crate::features::attendance::model::LocalDate;

/// What a marker represents.
#[derive(Clone, Debug, PartialEq)]
pub enum MarkerKind {
    Exam(ExamKind),
    Event(String), // fest / named event taken from the calendar, not a hard-coded list
}

/// One marker on the progress bar.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgressMarker {
    pub kind: MarkerKind,
    pub date: LocalDate,
    pub position: f32, // 0.0..=1.0 along the bar
}

/// Data for the progress bar.
#[derive(Clone, Debug, PartialEq)]
pub struct SemesterProgress {
    pub fraction: f32, // 0.0..=1.0
    pub hours_done: u32,
    pub hours_total: u32,
    pub markers: Vec<ProgressMarker>,
    /// First and last day of classes (the ends of the bar).
    pub start: LocalDate,
    pub end: LocalDate,
    /// False between semesters, when the bar shows the next one.
    pub started: bool,
}
