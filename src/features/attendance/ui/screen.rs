//! Attendance tab root.

use dioxus::prelude::*;

use super::banners::AttendanceBanners;
use super::bunk_card::BunkCard;
use super::course_list::CourseList;
use super::day_list::DayList;
use super::summary_card::SummaryCard;
use super::view_mode_toggle::ViewModeToggle;
use crate::features::attendance::logic;
use crate::features::attendance::model::{AttendanceRecord, DayRecord, ViewMode};
use crate::features::attendance::service::{self, AttendanceError};
use crate::features::auth::use_auth;
use crate::ui::layout::{Screen, TopBar};
use crate::ui::primitives::{Card, EmptyState, IconName, Skeleton, Stack};
use crate::ui::theme::{Space, Tone};

/// "03 Dec, 14:05" in local time.
fn when(unix: i64) -> String {
    chrono::DateTime::from_timestamp(unix, 0).map_or_else(
        || "an earlier sync".to_string(),
        |t| {
            t.with_timezone(&chrono::Local)
                .format("%d %b, %H:%M")
                .to_string()
        },
    )
}

/// Layout: stale Banner -> SummaryCard -> BunkCard -> ViewModeToggle ->
/// CourseList | Hour-wise EmptyState.
/// States: Loading (Skeleton), Ready, stale (content + warning Banner),
/// Failed with no cache (EmptyState + Retry), no rows (EmptyState).
#[component]
pub fn AttendanceScreen() -> Element {
    let auth = use_auth();
    let mut courses = use_signal(Vec::<AttendanceRecord>::new);
    let mut days = use_signal(Vec::<DayRecord>::new);
    let mut syncing = use_signal(|| true);
    let mut error = use_signal(|| None::<AttendanceError>);
    let mut stale_since = use_signal(|| None::<String>);
    let mut mode = use_signal(ViewMode::default);
    let mut semester = use_signal(|| None::<SemesterProgress>);

    // Semester bar: computed once per visit, not on every render. The saved
    // calendar shows at once; the update check runs in the background.
    use_hook(move || {
        let Some(kit) = auth.kit() else {
            return;
        };
        let today = semester_service::today();
        let saved = semester_service::cached(&kit);
        if let Some(cal) = &saved {
            semester.set(semester_service::progress_from(cal, &kit, today));
        }
        spawn(async move {
            let latest = match semester_service::refresh(&kit, saved.as_ref()).await {
                Ok(Some(cal)) => Some(cal),
                Ok(None) => saved,
                Err(e) => {
                    log::warn!("semester progress: calendar refresh failed: {e:?}");
                    saved
                }
            };
            let Some(cal) = latest else {
                return;
            };
            // First visit before the timetable tab was ever opened: fetch it once.
            if semester_service::progress_from(&cal, &kit, today).is_none() {
                semester_service::ensure_timetable(&kit).await;
            }
            semester.set(semester_service::progress_from(&cal, &kit, today));
        });
    });

    let mut load = move |force: bool| {
        let Some(kit) = auth.kit() else {
            error.set(Some(AttendanceError::NoSession));
            syncing.set(false);
            return;
        };
        if let Ok(rows) = service::read_courses(&kit) {
            courses.set(rows);
        }
        if let Ok(d) = service::read_days(&kit) {
            days.set(d);
        }
        syncing.set(true);
        spawn(async move {
            let result = service::sync(&kit, force).await;
            match service::read_courses(&kit) {
                Ok(rows) => courses.set(rows),
                Err(e) => error.set(Some(e)),
            }
            // Hour-wise: keep the cached days if this read fails.
            if let Ok(d) = service::read_days(&kit) {
                days.set(d);
            }
            let status = service::portal_status(&kit);
            let failed = result.is_err() || status.failed;
            if let Err(e) = result {
                error.set(Some(e));
            } else if !failed {
                error.set(None);
            }
            stale_since.set(failed.then(|| {
                status
                    .last_success_at
                    .map_or_else(|| "an earlier sync".to_string(), when)
            }));
            syncing.set(false);
        });
    };
    use_hook(move || load(false));

    let target = logic::DEFAULT_TARGET; // TODO(attendance): user-settable target.
    let views = logic::unadjusted_courses(&courses.read());
    let summary = logic::summarize_courses(&views);
    let has_rows = !views.is_empty();

    let body = if !has_rows && syncing() {
        rsx! {
            Stack { gap: Space::Md,
                Card { Skeleton { height: 96, lines: 2 } }
                Card { Skeleton { height: 20, lines: 4 } }
                Card { Skeleton { height: 20, lines: 6 } }
            }
        }
    } else if !has_rows {
        let (title, message) = match error() {
            Some(AttendanceError::NoSession) => (
                "Sign in to see attendance",
                "Your portal session isn't available.".to_string(),
            ),
            Some(e) => (
                "Couldn't load attendance",
                format!("Check your connection and try again. ({e:?})"),
            ),
            None => (
                "No attendance yet",
                "Nothing has been posted for this semester.".to_string(),
            ),
        };
        let tone = if error().is_some() {
            Tone::Danger
        } else {
            Tone::Neutral
        };
        rsx! {
            EmptyState {
                icon: IconName::Chart,
                title,
                message,
                tone,
                action_label: "Retry",
                on_action: move |()| load(true),
            }
        }
    } else {
        rsx! {
            Stack { gap: Space::Md,
                AttendanceBanners { stale_since: stale_since(), on_retry: move |()| load(true) }
                SummaryCard { summary, target, semester: semester() }
                BunkCard { summary, target }
                ViewModeToggle { mode: mode(), onchange: move |m| mode.set(m) }
                if mode() == ViewMode::Coursewise {
                    CourseList { courses: views.clone(), target }
                } else {
                    DayList { days: days() }
                }
            }
        }
    };

    rsx! {
        Screen {
            header: rsx! { TopBar { title: "Attendance" } },
            refreshing: syncing() && has_rows,
            on_refresh: move |()| {
                if !*syncing.peek() {
                    load(true);
                }
            },
            {body}
        }
    }
}
