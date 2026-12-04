//! Builds the progress bar from data already on the device: the portal
//! profile picks the calendar (no manual choice), the saved timetable gives
//! the hours per weekday. `cached` is instant; `refresh` checks Supabase for a
//! newer calendar in the background (a ~60-byte revision check first).

use sastrakit::Sastrakit;

use super::logic::semester_progress;
use super::model::SemesterProgress;
use crate::features::academic_calendar::logic::{query, track_for_program};
use crate::features::academic_calendar::model::{AcademicCalendar, TrackId};
use crate::features::academic_calendar::service::{CalendarError, CalendarService};
use crate::features::attendance::bunk_planner::logic::daily_hours_from_entries;
use crate::features::attendance::model::LocalDate;
use crate::features::timetable::logic::add_days;
use crate::features::timetable::service::TimetableService;

/// Today on the device clock.
pub fn today() -> LocalDate {
    use chrono::Datelike;
    let now = chrono::Local::now().date_naive();
    LocalDate {
        year: now.year(),
        month: now.month() as u8,
        day: now.day() as u8,
    }
}

/// The student's calendar, from the saved portal profile. `None` when the
/// programme isn't recognised: then no bar, never someone else's calendar.
pub fn track_of(kit: &Sastrakit) -> Option<TrackId> {
    let student = kit.profile().ok().flatten()?;
    track_for_program(student.program.as_deref()?, student.current_semester)
}

/// Progress for `today` from a calendar. `None` without a semester (after
/// the last published one) or without a saved timetable (no real hours).
pub fn progress_from(
    cal: &AcademicCalendar,
    kit: &Sastrakit,
    today: LocalDate,
) -> Option<SemesterProgress> {
    let bounds = query::semester_bounds(cal, today)?;
    let entries = TimetableService::new(kit.clone()).cached()?.entries;
    let hours = daily_hours_from_entries(&entries);
    // A few weeks past the last class day, so CIA III (held right after it)
    // gets its marker; those days add no class hours.
    let days = query::calendar_days(cal, bounds.start, add_days(bounds.end, 30));
    let progress = semester_progress(&days, &hours, bounds.start, bounds.end, today);
    (progress.hours_total > 0).then_some(progress)
}

/// Instant: the calendar saved on the device (no network).
pub fn cached(kit: &Sastrakit) -> Option<AcademicCalendar> {
    CalendarService::new().ok()?.cached(&track_of(kit)?)
}

/// Background: a newer calendar from Supabase, `Ok(None)` when the saved
/// one is still current (or the programme has no calendar).
pub async fn refresh(
    kit: &Sastrakit,
    saved: Option<&AcademicCalendar>,
) -> Result<Option<AcademicCalendar>, CalendarError> {
    let Some(id) = track_of(kit) else {
        return Ok(None);
    };
    let service = CalendarService::new()?;
    let track = match saved {
        Some(cal) => cal.track.clone(),
        None => match service.tracks().await?.into_iter().find(|t| t.id == id) {
            Some(track) => track,
            None => return Ok(None),
        },
    };
    service
        .refresh(&track, saved.map(|cal| &cal.revision), false)
        .await
}

/// Downloads the timetable when none is saved yet (needed for real hours).
pub async fn ensure_timetable(kit: &Sastrakit) {
    let timetable = TimetableService::new(kit.clone());
    if timetable.cached().is_none() {
        if let Err(e) = timetable.refresh().await {
            log::warn!("semester progress: timetable unavailable: {e:?}");
        }
    }
}
