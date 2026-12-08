//! Attendance tab root.

use dioxus::prelude::*;

use super::absent_dates_sheet::AbsentDatesSheet;
use super::action_menu::ActionMenu;
use super::banners::AttendanceBanners;
use super::bunk_card::BunkCard;
use super::course_list::CourseList;
use super::course_streak_detail::CourseStreakDetail;
use super::daily_hours_sheet::DailyHoursSheet;
use super::day_list::DayList;
use super::recalibrate_sheet::RecalibrateSheet;
use super::summary_card::SummaryCard;
use super::view_mode_toggle::ViewModeToggle;
use crate::features::attendance::bunk_planner::logic as bunk_logic;
use crate::features::attendance::bunk_planner::model::{
    DailyHours, PlannerInputs, WorkingDayCorrection,
};
use crate::features::attendance::bunk_planner::service as bunk_service;
use crate::features::attendance::logic;
use crate::features::attendance::model::{
    AttendanceRecord, DayRecord, EditMode, HourCell, HourOverride, LocalDate, ViewMode,
};
use crate::features::attendance::overrides::logic as marks;
use crate::features::attendance::overrides::model::{OverrideStore, ToggleOutcome};
use crate::features::attendance::overrides::service as marks_service;
use crate::features::attendance::semester_progress::model::SemesterProgress;
use crate::features::attendance::semester_progress::service as semester_service;
use crate::features::attendance::service::{self, AttendanceError};
use crate::features::attendance::streaks::logic as streak_logic;
use crate::features::auth::use_auth;
use crate::ui::layout::{use_toast, Screen, TopBar};
use crate::ui::primitives::{
    Banner, Button, ButtonVariant, Card, EmptyState, IconName, Skeleton, Stack,
};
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

/// Layout: stale Banner -> SummaryCard -> "Bunk planner" toggle (BunkCard
/// hidden until revealed) -> ViewModeToggle ->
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
    // Bunk planner: calendar + timetable inputs, user hours and corrections.
    let mut planner = use_signal(|| None::<PlannerInputs>);
    let mut custom_hours = use_signal(bunk_service::load_daily_hours);
    let mut correction = use_signal(WorkingDayCorrection::default);
    let mut sheet = use_signal(|| None::<PlannerSheet>);
    let mut show_bunk = use_signal(|| false);
    // OD / manual-absent marks (saved per account in sastrakit).
    let toast = use_toast();
    let mut overrides = use_signal(OverrideStore::default);
    let mut edit_mode = use_signal(EditMode::default);
    let mut include_marks = use_signal(|| true);
    // Streak sheet: course code of the tapped row.
    let mut streak_for = use_signal(|| None::<String>);
    // Absent-dates sheet: course code it is open for.
    let mut absent_for = use_signal(|| None::<String>);
    let mut set_planner = move |inputs: Option<PlannerInputs>| {
        if let Some(i) = &inputs {
            correction.set(bunk_service::load_corrections(&i.bounds));
        }
        planner.set(inputs);
    };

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
            set_planner(bunk_service::inputs_from(cal, &kit, today));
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
            set_planner(bunk_service::inputs_from(&cal, &kit, today));
        });
    });

    // After the portal grid changes: drop marks the portal has caught up
    // with (or from an old semester), and save only if something changed.
    let mut reconcile_marks = move |kit: &sastrakit::Sastrakit, grid: &[DayRecord]| {
        let mut next = overrides.peek().clone();
        marks::reconcile(&mut next, grid);
        if next != *overrides.peek() {
            if let Err(e) = marks_service::save(kit, &next) {
                log::warn!("attendance: could not save reconciled marks: {e}");
            }
            overrides.set(next);
        }
    };

    let mut load = move |force: bool| {
        let Some(kit) = auth.kit() else {
            error.set(Some(AttendanceError::NoSession));
            syncing.set(false);
            return;
        };
        if !force {
            overrides.set(marks_service::load(&kit));
        }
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
                reconcile_marks(&kit, &d);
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
                                        // Grid with the student's marks applied (or the portal's own values when
                                        // "Include my marks" is off); recomputed only when its inputs change.
    let shown_days = use_memo(move || {
        let mut grid = days();
        let store = if include_marks() {
            overrides()
        } else {
            OverrideStore::default()
        };
        marks::apply_to_grid(&store, &mut grid);
        grid
    });
    // Streaks read the same grid, so an OD hour counts as attended. Recomputed
    // only when the grid or course list changes, not per render.
    let streaks = use_memo(move || {
        let codes: Vec<String> = courses
            .read()
            .iter()
            .map(|c| c.course_code.clone())
            .collect();
        streak_logic::all_streaks(&shown_days.read(), &codes)
    });
    let (od_marks, absent_marks) =
        shown_days
            .read()
            .iter()
            .flat_map(|d| d.hours.iter())
            .fold((0, 0), |(o, a), c| match c.override_kind {
                HourOverride::Od => (o + 1, a),
                HourOverride::ManualAbsent => (o, a + 1),
                _ => (o, a),
            });
    let views = if include_marks() {
        logic::adjust_courses(&courses.read(), &shown_days.read())
    } else {
        logic::unadjusted_courses(&courses.read())
    };

    // One tap in Mark OD / Mark absent: apply at once, save, undo on failure.
    let on_tap = move |(date, cell): (LocalDate, HourCell)| {
        let Some(kit) = auth.kit() else {
            return;
        };
        let before = overrides.peek().clone();
        let mut next = before.clone();
        let now = chrono::Utc::now().timestamp();
        let today = semester_service::today();
        match marks::tap(&mut next, edit_mode(), date, &cell, now, today) {
            Some(ToggleOutcome::Rejected(reason)) => {
                toast.show(marks::reject_text(reason), Tone::Warning);
            }
            Some(_) => {
                overrides.set(next.clone());
                if let Err(e) = marks_service::save(&kit, &next) {
                    log::warn!("attendance: could not save mark: {e}");
                    overrides.set(before);
                    toast.show("Couldn't save your mark. Try again.", Tone::Danger);
                }
            }
            None => {}
        }
    };
    let summary = logic::summarize_courses(&views);
    let has_rows = !views.is_empty();
    let inputs = planner();
    let hours_now = inputs.map(|i| custom_hours().unwrap_or(i.timetable_hours));
    let plan = inputs.zip(hours_now).and_then(|(i, h)| {
        bunk_logic::plan_for(
            &i,
            &h,
            &correction(),
            summary.present,
            summary.absent,
            target,
        )
    });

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
                pull_hint: true,
                message,
                tone,
                action_label: "Retry",
                on_action: move |()| load(true),
            }
        }
    } else {
        rsx! {
            Stack { gap: Space::Md,
                AttendanceBanners {
                    stale_since: stale_since(),
                    on_retry: move |()| load(true),
                    od_marks,
                    absent_marks,
                }
                SummaryCard { summary, target, semester: semester() }
                Button {
                    label: if show_bunk() { "Hide bunk planner" } else { "Show bunk planner" },
                    icon: if show_bunk() { IconName::Close } else { IconName::Calendar },
                    variant: ButtonVariant::Secondary,
                    full_width: true,
                    onclick: move |_| show_bunk.toggle(),
                }
                if show_bunk() {
                    BunkCard {
                        summary,
                        target,
                        plan,
                        ready: inputs.is_some(),
                        on_adjust: move |()| sheet.set(Some(PlannerSheet::Hours)),
                        on_recalibrate: move |()| sheet.set(Some(PlannerSheet::Recalibrate)),
                    }
                }
                ViewModeToggle {
                    mode: mode(),
                    onchange: move |m| {
                        mode.set(m);
                        edit_mode.set(EditMode::View);
                    },
                }
                if mode() == ViewMode::Coursewise {
                    CourseList {
                        courses: views.clone(),
                        target,
                        streaks: streaks(),
                        on_select: move |code: String| streak_for.set(Some(code)),
                    }
                } else {
                    match edit_mode() {
                        EditMode::MarkOd => rsx! {
                            Banner {
                                tone: Tone::Info,
                                message: "Tap a red (absent) or not-posted hour to mark it OD. Tap again to undo.",
                            }
                        },
                        EditMode::MarkAbsent => rsx! {
                            Banner {
                                tone: Tone::Info,
                                message: "Tap an hour the portal hasn't posted yet to mark it absent. Tap again to undo.",
                            }
                        },
                        EditMode::View => rsx! {},
                    }
                    DayList {
                        days: shown_days(),
                        on_tap: (edit_mode() != EditMode::View).then(|| EventHandler::new(on_tap)),
                    }
                    ActionMenu {
                        mode: edit_mode(),
                        include: include_marks(),
                        on_mode: move |m| edit_mode.set(m),
                        on_include: move |on| include_marks.set(on),
                    }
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
            if let Some((streak, course)) = streak_for().and_then(|code| {
                let s = streaks.read().iter().find(|s| s.course_code == code).cloned()?;
                let c = views.iter().find(|v| v.record.course_code == code).cloned()?;
                Some((s, c))
            }) {
                CourseStreakDetail {
                    course_name: course.record.course_title.clone().unwrap_or_else(|| course.record.course_code.clone()),
                    present: course.present,
                    absent: course.absent,
                    streak,
                    on_close: move |()| streak_for.set(None),
                    on_absent_dates: move |()| {
                        absent_for.set(streak_for());
                        streak_for.set(None);
                    },
                }
            }
            if let Some(course) = absent_for()
                .and_then(|code| views.iter().find(|v| v.record.course_code == code).cloned())
            {
                AbsentDatesSheet {
                    course_code: course.record.course_code.clone(),
                    course_name: course.record.course_title.clone().unwrap_or_else(|| course.record.course_code.clone()),
                    days: shown_days(),
                    on_close: move |()| absent_for.set(None),
                }
            }
            if let (Some(i), Some(h)) = (inputs, hours_now) {
                match sheet() {
                    Some(PlannerSheet::Hours) => rsx! {
                        DailyHoursSheet {
                            hours: h,
                            timetable: i.timetable_hours,
                            on_save: move |saved: Option<DailyHours>| {
                                bunk_service::save_daily_hours(saved.as_ref());
                                custom_hours.set(saved);
                            },
                            on_close: move |()| sheet.set(None),
                        }
                    },
                    Some(PlannerSheet::Recalibrate) => rsx! {
                        RecalibrateSheet {
                            working: i.working,
                            correction: correction(),
                            summary: plan.map_or_else(
                                || "No teaching hours with these numbers.".to_string(),
                                |p| format!("Semester: {} hours · {} can be missed", p.semester_hours, p.max_bunkable),
                            ),
                            on_change: move |c: WorkingDayCorrection| {
                                bunk_service::save_corrections(&i.bounds, &c);
                                correction.set(c);
                            },
                            on_close: move |()| sheet.set(None),
                        }
                    },
                    None => rsx! {},
                }
            }
        }
    }
}

/// Which bunk-planner sheet is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlannerSheet {
    Hours,
    Recalibrate,
}
