//! IO for attendance: reads sastrakit portal data, fetches what sastrakit
//! does not expose yet, and persists small per-user settings on device.

use sastrakit::{Freshness, Resource, Sastrakit, SyncOptions};

use super::model::{
    AttendanceRecord, AttendanceSnapshot, CumulativeMonth, DayRecord, Target, ViewMode,
};

/// Error surfaced to the UI (maps to banner copy).
#[derive(Clone, Debug, PartialEq)]
pub enum AttendanceError {
    NoSession,       // portal session missing/expired -> show captcha/login
    Network(String), // transport failure; keep showing cached snapshot
    Parse(String),   // portal markup changed
    NotAvailable,    // portal says "details not found" (start of semester)
}

/// Builds a snapshot from an already-fetched `sastrakit::Sastrakit`
/// (attendance + absent_hours); `days`/`cumulative` stay empty until sastrakit grows them.
pub fn snapshot_from_portal(
    data: &sastrakit::Sastrakit,
    fetched_at_unix: i64,
) -> AttendanceSnapshot {
    AttendanceSnapshot {
        courses: data.attendance_summary().unwrap_or_default(),
        absent_hours: data.attendance_logs().unwrap_or_default(),
        days: Vec::new(),
        cumulative: Vec::new(),
        fetched_at_unix: Some(fetched_at_unix),
    }
}

/// Cached hour-wise grid from sastrakit's local store (no network), one
/// `DayRecord` per date, newest first. sastrakit fills it from the portal's
/// "Hour Wise Attendance" page when `sync` runs.
pub fn read_days(kit: &Sastrakit) -> Result<Vec<DayRecord>, AttendanceError> {
    let rows = kit.attendance_logs().map_err(map_error)?;
    let mut days = super::logic::days_from_logs(&rows);
    // Course names, times and free/lunch slots come from the cached timetable.
    if let Some(week) = timetable_week(kit) {
        let courses = kit.attendance_summary().unwrap_or_default();
        super::logic::attach_courses(&mut days, &week, &courses);
    }
    Ok(days)
}

/// One resolved week of the cached timetable (Mon..Sat), or `None` while the
/// timetable hasn't been synced yet. Every week has the same weekday slots,
/// so the current one stands in for every past date.
fn timetable_week(kit: &Sastrakit) -> Option<Vec<crate::features::timetable::model::DaySchedule>> {
    use crate::features::timetable::logic::{build_week, teaching_week_start};
    use crate::features::timetable::service::{local_now, TimetableService};

    let service = TimetableService::new(kit.clone());
    let data = service.cached()?;
    let week = build_week(
        &service.bell(),
        &data,
        &service.load_edits(),
        &service.calendar_days(),
        teaching_week_start(local_now().date),
    );
    Some(week.days)
}

/// Fetches the monthly cumulative table. MISSING FROM SASTRAKIT.
pub async fn fetch_cumulative(
    session: &sastrakit::Sastrakit,
) -> Result<Vec<CumulativeMonth>, AttendanceError> {
    todo!()
}

/// Loads the last snapshot from on-device cache (shown instantly / offline).
pub fn load_cached_snapshot() -> Option<AttendanceSnapshot> {
    todo!()
}

/// Persists the snapshot after a successful refresh.
pub fn save_cached_snapshot(snapshot: &AttendanceSnapshot) {
    todo!()
}

/// Loads the user's target percentage (default 75).
pub fn load_target() -> Target {
    todo!()
}

/// Saves the user's target percentage (clamped to 1..=100).
pub fn save_target(target: Target) {
    todo!()
}

/// Loads the last chosen list mode.
pub fn load_view_mode() -> ViewMode {
    todo!()
}

/// Saves the chosen list mode.
pub fn save_view_mode(mode: ViewMode) {
    todo!()
}

/// How the last attempt to refresh course-wise attendance went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PortalStatus {
    /// Unix seconds of the last successful sync, if any.
    pub last_success_at: Option<i64>,
    /// The latest attempt failed (cached data, if any, is kept).
    pub failed: bool,
}

/// Cached course-wise rows from sastrakit's local store (no network).
pub fn read_courses(kit: &Sastrakit) -> Result<Vec<AttendanceRecord>, AttendanceError> {
    kit.attendance_summary().map_err(map_error)
}

/// Sync state of the course-wise table.
pub fn portal_status(kit: &Sastrakit) -> PortalStatus {
    kit.sync_status()
        .ok()
        .and_then(|rows| {
            rows.into_iter()
                .find(|s| s.resource == Resource::AttendanceSummary)
        })
        .map(|s| PortalStatus {
            last_success_at: s.last_success_at,
            failed: s.freshness == Freshness::Failed,
        })
        .unwrap_or_default()
}

/// Asks sastrakit to refresh the course-wise table and the hour-wise grid.
/// `force` also refreshes data that is still fresh (Retry / pull-to-refresh).
/// Only a course-wise failure is reported: the hour-wise view keeps showing
/// its cached days if its own refresh fails.
pub async fn sync(kit: &Sastrakit, force: bool) -> Result<(), AttendanceError> {
    let options = SyncOptions {
        resources: Some(vec![Resource::AttendanceSummary, Resource::AttendanceLogs]),
        force,
    };
    let report = kit.sync(options).await.map_err(map_error)?;
    match report
        .failed
        .iter()
        .find(|(r, _)| *r == Resource::AttendanceSummary)
    {
        Some((_, kind)) => Err(AttendanceError::Network(format!("{kind:?}"))),
        None => Ok(()),
    }
}

fn map_error(e: sastrakit::Error) -> AttendanceError {
    match e {
        sastrakit::Error::NotLoggedIn => AttendanceError::NoSession,
        other => AttendanceError::Network(other.to_string()),
    }
}
