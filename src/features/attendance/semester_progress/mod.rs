//! Semester progress bar for the summary ("smart") card: how far through the
//! semester we are, with CIA and fest markers on the timeline.

pub mod logic; // progress fraction and marker positions
pub mod model; // ProgressMarker, SemesterProgress
pub mod service; // calendar (from the profile) + timetable -> progress
