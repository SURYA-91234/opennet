//! Reactive state and actions for the timetable screen (Dioxus signals).
//! Holds no time logic itself: derived values are memos over `logic`.

use dioxus::prelude::*;

use super::logic::{
    add_days, build_week, default_tab, labs_needing_choice, now_status, teaching_week_start,
    today_schedule,
};
use super::model::{
    BellSchedule, CalendarDay, LabChoice, LabDayPreference, LocalDate, LocalDateTime, NowStatus,
    PeriodNo, ReminderSettings, SlotOverrideKind, Timetable, UserEdits, ViewMode, WeekSchedule,
    Weekday,
};
use super::service::{local_now, TimetableError, TimetableService};
use crate::features::auth::use_auth;

/// Loading lifecycle of the timetable snapshot.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadState {
    /// First load, nothing cached yet.
    Loading,
    /// Data to show; `refreshing` = a background refresh is in flight.
    Ready {
        data: Timetable,
        refreshing: bool,
        last_error: Option<TimetableError>,
    },
    /// Fetched successfully but the portal has no timetable.
    Empty,
    /// Failed with nothing cached to fall back on.
    Failed(TimetableError),
}

/// Which bottom sheet is open, if any.
#[derive(Clone, Debug, PartialEq)]
pub enum OpenSheet {
    SlotEditor { day: Weekday, period: PeriodNo },
    CourseNote { course_code: String },
    LabDays,
    DayOrder { date: LocalDate },
    Reminders,
}

/// All signals for the feature; provided once via context by the screen.
#[derive(Clone, Copy, PartialEq)]
pub struct TimetableState {
    pub load: Signal<LoadState>,
    pub edits: Signal<UserEdits>,
    pub calendar: Signal<Vec<CalendarDay>>,
    pub view: Signal<ViewMode>,
    pub selected_day: Signal<Weekday>,
    /// Monday of the displayed week.
    pub week_start: Signal<LocalDate>,
    /// Current local time, updated at period boundaries only.
    pub now: Signal<LocalDateTime>,
    pub sheet: Signal<Option<OpenSheet>>,
    pub bell: Signal<BellSchedule>,
}

/// Creates the state, loads cache + edits, kicks off a background refresh,
/// starts the ticker and provides it as context. Call once in the screen.
pub fn use_timetable_provider(service: TimetableService) -> TimetableState {
    let state = use_context_provider(|| {
        let now = local_now();
        let load = match service.cached() {
            Some(data) => LoadState::Ready {
                data,
                refreshing: false,
                last_error: None,
            },
            None => LoadState::Loading,
        };
        TimetableState {
            load: Signal::new(load),
            edits: Signal::new(service.load_edits()),
            calendar: Signal::new(service.calendar_days()),
            view: Signal::new(ViewMode::Day),
            selected_day: Signal::new(default_tab(now.date)),
            week_start: Signal::new(teaching_week_start(now.date)),
            now: Signal::new(now),
            sheet: Signal::new(None),
            bell: Signal::new(service.bell()),
        }
    });
    // Cache-first: a first load with nothing stored is the only automatic
    // fetch; otherwise sastrakit's own background sync keeps the data fresh.
    use_future({
        let service = service.clone();
        move || {
            let service = service.clone();
            async move {
                if matches!(*state.load.peek(), LoadState::Loading) {
                    state.refresh(service).await;
                }
            }
        }
    });
    // A background sync stored new data: re-read the cache (no network).
    let auth = use_auth();
    let first_rev = use_hook(|| auth.data_revision());
    use_effect(move || {
        if auth.data_revision() != first_rev {
            state.reload_cached(&service);
        }
    });
    use_now_ticker(state.now, state.bell);
    state
}

/// Reads the provided state from context (child components).
pub fn use_timetable_state() -> TimetableState {
    use_context::<TimetableState>()
}

/// Updates `now` at the next period boundary / midnight (one timer, re-armed
/// each fire) and immediately when the app returns to the foreground.
pub fn use_now_ticker(now: Signal<LocalDateTime>, bell: Signal<BellSchedule>) {
    // Re-armed once per minute, aligned to the minute edge: period starts and
    // ends fall on whole minutes, and the "ends in N min" label needs it too.
    use_future(move || async move {
        use chrono::Timelike;
        let mut now = now;
        loop {
            let into_minute = u64::from(chrono::Local::now().second());
            tokio::time::sleep(std::time::Duration::from_millis(
                (60 - into_minute) * 1000 + 50,
            ))
            .await;
            let fresh = local_now();
            if fresh != *now.peek() {
                now.set(fresh);
            }
        }
    });
}

/// Memo of the resolved week for the displayed `week_start`.
pub fn use_week_schedule(state: TimetableState) -> Memo<Option<WeekSchedule>> {
    use_memo(move || {
        let load = state.load.read();
        let LoadState::Ready { data, .. } = &*load else {
            return None;
        };
        Some(build_week(
            &state.bell.read(),
            data,
            &state.edits.read(),
            &state.calendar.read(),
            *state.week_start.read(),
        ))
    })
}

/// Memo of today's now/next status (`None` while nothing is loaded).
pub fn use_now_status(state: TimetableState) -> Memo<Option<NowStatus>> {
    use_memo(move || {
        let load = state.load.read();
        let LoadState::Ready { data, .. } = &*load else {
            return None;
        };
        let now = *state.now.read();
        let today = today_schedule(
            &state.bell.read(),
            data,
            &state.edits.read(),
            &state.calendar.read(),
            now.date,
        );
        Some(now_status(&today, now))
    })
}

/// Memo of labs still needing a day choice (drives the setup prompt).
pub fn use_lab_choices(state: TimetableState) -> Memo<Vec<LabChoice>> {
    use_memo(move || {
        let load = state.load.read();
        let LoadState::Ready { data, .. } = &*load else {
            return Vec::new();
        };
        labs_needing_choice(&state.bell.read(), data, &state.edits.read().lab_days)
    })
}

// ── Actions ─────────────────────────────────────────────────────────────────

impl TimetableState {
    /// Shows what is cached now, keeping any in-flight refresh flag. Used
    /// when a background sync has stored new data; does no network.
    pub fn reload_cached(self, service: &TimetableService) {
        let Some(data) = service.cached() else { return };
        let mut load = self.load;
        let (refreshing, last_error) = match &*load.peek() {
            LoadState::Ready {
                refreshing,
                last_error,
                ..
            } => (*refreshing, last_error.clone()),
            _ => (false, None),
        };
        load.set(LoadState::Ready {
            data,
            refreshing,
            last_error,
        });
        let mut bell = self.bell;
        bell.set(service.bell());
        let mut calendar = self.calendar;
        calendar.set(service.calendar_days());
    }

    /// Pull-to-refresh / refresh button. Keeps showing cached data on error.
    pub async fn refresh(self, service: TimetableService) {
        let mut load = self.load;
        let mut bell = self.bell;
        let snapshot = load.peek().clone();
        if let LoadState::Ready {
            data, last_error, ..
        } = snapshot
        {
            load.set(LoadState::Ready {
                data,
                refreshing: true,
                last_error,
            });
        }
        let result = service.refresh().await;
        let previous = load.peek().clone();
        match result {
            Ok(data) => {
                bell.set(service.bell());
                load.set(LoadState::Ready {
                    data,
                    refreshing: false,
                    last_error: None,
                });
            }
            Err(err) => match previous {
                LoadState::Ready { data, .. } => load.set(LoadState::Ready {
                    data,
                    refreshing: false,
                    last_error: Some(err),
                }),
                _ if err == TimetableError::NoTimetable => load.set(LoadState::Empty),
                _ => load.set(LoadState::Failed(err)),
            },
        }
    }

    /// Switches day/week view.
    pub fn set_view(mut self, mode: ViewMode) {
        self.view.set(mode);
    }

    /// Selects a day tab.
    pub fn select_day(mut self, day: Weekday) {
        self.selected_day.set(day);
    }

    /// Moves the displayed week by `delta` weeks (0 = back to this week).
    pub fn shift_week(mut self, delta: i32) {
        if delta == 0 {
            self.week_start
                .set(teaching_week_start(self.now.peek().date));
        } else {
            let next = add_days(*self.week_start.peek(), 7 * delta);
            self.week_start.set(next);
        }
    }

    /// Jumps to today's tab in the current week.
    pub fn jump_to_today(mut self) {
        let today = self.now.peek().date;
        self.week_start.set(teaching_week_start(today));
        self.selected_day.set(default_tab(today));
    }

    /// Sets/clears a weekly override for one slot; persists edits.
    pub fn set_slot_override(
        mut self,
        service: &TimetableService,
        day: Weekday,
        period: PeriodNo,
        kind: Option<SlotOverrideKind>,
    ) {
        todo!()
    }

    /// Saves lab day preferences; persists edits and reschedules reminders.
    pub fn set_lab_days(mut self, service: &TimetableService, prefs: Vec<LabDayPreference>) {
        todo!()
    }

    /// Sets/clears a per-date day order correction.
    pub fn set_day_order(
        mut self,
        service: &TimetableService,
        date: LocalDate,
        order: Option<super::model::DayOrder>,
    ) {
        todo!()
    }

    /// Sets/clears the note for a course (sanitised in logic).
    pub fn set_course_note(
        mut self,
        service: &TimetableService,
        course_code: String,
        note: String,
    ) {
        todo!()
    }

    /// Updates reminder settings and re-plans notifications.
    pub fn set_reminders(mut self, service: &TimetableService, settings: ReminderSettings) {
        todo!()
    }

    /// Opens/closes a sheet.
    pub fn open_sheet(mut self, sheet: Option<OpenSheet>) {
        self.sheet.set(sheet);
    }
}
