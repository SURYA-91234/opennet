# Attendance

Course-wise and hour-wise class attendance with a bunk planner, OD /
manual-absent overrides, streaks, a semester progress bar and the hostel
check-in log.

> Status: **in progress.** Course-wise list and the **hour-wise view** work
> (hour-wise: per-day hour chips, All / Absent-only filter, course names and
> times from the timetable). Bunk planner, overrides (OD / manual absent),
> streaks, semester progress bar and the hostel log are still `todo!()` in
> `src/features/attendance/`. Types use the sastrakit views (`AttendanceView`,
> `AttendanceLogView`, `HostelView`).

---

## Contents

1. [Purpose](#purpose)
2. [Sub-features](#sub-features)
3. [Data needed and where it comes from](#data-needed-and-where-it-comes-from)
4. [Calculations](#calculations)
5. [Behaviour](#behaviour)
6. [UI tree](#ui-tree)
7. [States](#states)
8. [Interactions](#interactions)
9. [Skeleton file map](#skeleton-file-map)
10. [Build order](#build-order)
11. [Testing](#testing)
12. [Pitfalls — do not replicate](#pitfalls--do-not-replicate)
13. [Open questions](#open-questions)

---

## Purpose

Requirement: students must keep at least **75 %** attendance in each course.
The tab answers four questions at a glance:

1. Where am I now, overall and per course?
2. How many more classes can I skip and still stay at the target?
3. If I'm below the target, how many classes in a row do I need to attend to get back?
4. Over the whole semester, how much of my bunk budget have I used?

It also lets the student record things the portal doesn't know yet: OD
(On-Duty) hours that will be approved later, and absences that haven't been
posted yet. These are kept **on the phone only** and can be shown or hidden
in the numbers.

## Sub-features

| Sub-feature | Folder | Own model/logic? |
|---|---|---|
| Course-wise + hour-wise attendance, summary, what-if numbers | `attendance/` (root) | yes |
| Bunk planner (semester budget, overall + per course, recalibrate) | `bunk_planner/` | yes |
| Overrides (OD, manual absent, absence reasons) | `overrides/` | yes |
| Streaks per course | `streaks/` | yes |
| Semester progress bar with CIA / event markers | `semester_progress/` | yes |
| Hostel attendance (check-in log), separate screen under Home | `hostel/` | yes, own UI |

## Data needed and where it comes from

sastrakit commit `28f3083`, crate `domain` (re-exported as `sastrakit::*`).

| Data | Source | Status |
|---|---|---|
| Course-wise rows: code, description, total, present, absent, percentage | `PortalData.attendance: Vec<AttendanceRecord>` (`scrape_attendance`, resource 7) | **available**. Note `percentage` is a `u32` (already rounded by the portal); recompute locally from `present/total`. |
| Absent hours: date, code, description, hour | `PortalData.absent_hours: Vec<AbsentHourRecord>` (`scrape_absent_hours`, resource 25) | **available**. Strings only; parse `date` with `logic::parse_portal_date`, `hour` to `PeriodNo`. |
| Hostel details: hostel name, room, allocation date, mess | `PortalData.hostel: Option<HostelDetails>` (resource 3) | **available** |
| Hour-wise grid (per date, per hour: P / A / not scheduled) | `Sastrakit::attendance_logs` (portal "Hour Wise Attendance" page, `AttendanceLogs` resource) | **available.** Every marked hour with its symbol; course codes only on absences (from "Absent Details"). Read by `service::read_days`, grouped by `logic::days_from_logs`. |
| Monthly cumulative table (present, absent, OD present, OD absent, medical) | — | **missing from sastrakit.** Optional; only used for an info table. |
| Hostel check-in log (date, log time, status) | — | **missing from sastrakit.** Needs a portal page + scraper. Page not yet identified. |
| Academic calendar day orders (working day / holiday / exam / Saturday follows X) | `TimetableService::calendar_days()` in the timetable feature | **missing from sastrakit.** sastrakit `CalendarEntry` only has PDF links. Shared with the timetable tab. |
| Timetable (day, period, course) + lab-day preferences + slot overrides | timetable feature (`Timetable`, `UserEdits.lab_days`) | depends on timetable feature (sastrakit timetable scraping also missing). |
| Target %, view mode, daily hours, working-day corrections, overrides | on-device storage | local only |

Reused types: `AttendanceRecord`, `AbsentHourRecord`, `HostelDetails`
(sastrakit); `LocalDate`, `Weekday`, `PeriodNo`, `CalendarDay`, `DayOrder`,
`RawEntry`, `LabDayPreference`, `DaySchedule` (timetable feature). Nothing
from those is redefined here.

## Calculations

All in pure functions (`logic.rs` files). `t` = target percent (default 75,
user-settable 1..=100). `P` = present, `A` = absent, `T` = total conducted
(`T = P + A` after overrides).

### 1. Percentage — `logic::percent`

`P / T * 100`, `None` when `T == 0`. Display with one decimal. Never show
`0 %` for "no classes yet".

### 2. Meets target — `logic::meets_target`

`100*P >= t*T` in integers. Avoids float edge cases (74.99 vs 75).

### 3. Bunks available now — `logic::bunks_available`

Largest `k` with `P / (T + k) >= t/100` →
`k = floor((100*P - t*T) / t)`, `0` when already below target.
Example: P=30, T=36, t=75 → floor((3000-2700)/75) = 4 (30/40 = 75 %).
Edge: `t == 0` is rejected at input (min 1).

### 4. Classes to recover — `logic::classes_to_recover`

Smallest `n` with `(P + n) / (T + n) >= t/100` →
`n = ceil((t*T - 100*P) / (100 - t))`, `0` if already ≥ target, `None` if
`t == 100` and `A > 0` (impossible).
Example: P=20, T=30, t=75 → ceil((2250-2000)/25) = 10 (30/40).

### 5. What-if — `percent_after_skipping`, `percent_after_attending`

`P / (T + s)` and `(P + a) / (T + a)`.

### 6. Standing — `logic::standing`

`Below` if not `meets_target`; `Caution` if `bunks_available <= CAUTION_MARGIN` (2);
else `Safe`. One threshold for every card (overall and per course).

### 7. Overall summary — `logic::summarize_courses`

`ΣP`, `ΣA`, `ΣT` over course rows, then `percent`. Requirement: the
headline and the course list must always agree, so the summary is derived
from the same (adjusted) course rows, not from a different table.

### 8. Overrides → effective status — `logic::effective_status`, `override_delta`, `adjust_courses`

> Done: OD / manual-absent marking on Hour-wise (+ menu, Done pill, toasts,
> "Include my marks" switch, info banner). Stored per account in sastrakit's
> `user_attendance_overrides` table (`od`, `od-unposted`, `absent`, `reason`;
> reason as the note). A not-posted hour can only be marked when the
> timetable has a class there. Marks only change what the app shows; the
> portal is never written to. **Absent dates** are done too: the course sheet's
> "Absent dates" button opens `AbsentDatesSheet` (header from `absence_counts`,
> rows from `logic::course_absences` over the marked grid). Still `todo!()`:
> the absence-reason sheet and a Settings entry to clear all marks.

| Portal status | Override | Effective | Course delta (P, A, T) |
|---|---|---|---|
| Absent | OD | Present | (+1, −1, 0) |
| Not scheduled | OD | Present | (+1, 0, +1) |
| Not scheduled → later posted P/A | OD (superseded) | portal value | (0, 0, 0) |
| Not scheduled | Manual absent | Absent | (0, +1, +1) |
| Present | OD | refused (toast) | — |
| Present / Absent | Manual absent | refused | — |

Deltas are applied per course (matched with the single
`normalize_course_code`) and the summary is recomputed from those rows.
When "Include my overrides" is off, `unadjusted_courses` is used.

### 9. Course code normalisation — `logic::normalize_course_code`

Uppercase, remove all whitespace, drop a `-section` suffix. Used for **every**
comparison (attendance ↔ timetable ↔ overrides ↔ streaks).

### 10. Semester bounds and working days — `bunk_planner::logic`

- `semester_bounds(calendar, today)`: run of instructional days around today,
  split at the exam/vacation gap after CIA III / end-sem. No month cutoffs.
- `count_working_days(from, to)`: per weekday, count days whose `DayOrder` is
  `Follows(d)`; Saturdays credited to the weekday they follow
  (`saturdays_following`). Holidays, exams, `Unknown` don't count.
- `effective_days = weekdays + saturdays_following + correction`, clamped ≥ 0.

### 11. Overall semester plan — `semester_hours`, `max_bunkable`, `overall_plan`

- `H = Σ_d effective_days[d] * daily_hours[d]`; daily hours default to
  distinct periods per weekday in the timetable (`daily_hours_from_entries`),
  user-editable.
- `max_bunkable = H - ceil(H * t / 100)`.
- `remaining = max(0, max_bunkable - A)`, `over_by = max(0, A - max_bunkable)`.
- `left` = semester hours for days after today.
- `projected_if_attend_all = (P + left) / (P + A + left)`.
- `projected_if_use_all = (P + left - min(remaining, left)) / (P + A + left)`.
- Edge: `H == 0` (no calendar / no timetable) → no plan, show set-up state.

### 12. Per-course plan — `detect_rotation_groups`, `weekly_periods`, `rotation_share`, `course_plans`

- Input entries are the timetable's processed entries (lab preferences and
  slot overrides already applied by the timetable pipeline).
- Rotation groups: slots `(day, period)` holding more than one course are
  unioned with union-find (A/B and B/C → one group {A, B, C}).
- `weekly[d]` = periods per weekday excluding rotation slots.
- `rotation_share = floor(Σ_groups Σ_d slots[d]*days[d] / group_size)`.
- `semester_periods = Σ_d weekly[d]*days[d] + rotation_share`.
- `max_bunkable = semester_periods - ceil(semester_periods * t / 100)`
  (same formula as overall; the target is respected, not a hard 25 %).
- `remaining`, `over_by` as overall, with the course's own `A`.
- Gaps instead of guesses: `NoCalendar`, `NotInTimetable`,
  `NeedsLabDay { options }` (from `timetable::logic::labs_needing_choice`).

### 13. Streaks — `streaks::logic`

> Done: a sage pill on each course row ("6 h streak", green from 2 hours,
> orange at 1) while a streak is running, hidden when broken. Tapping the row
> opens `CourseStreakDetail` (current / longest in hours, status, last class,
> present / absent). The row's caption is now only the advice ("can skip N").

Sequence = course's scheduled hours oldest → newest, effective statuses
(OD counts present), not-scheduled skipped.
`current` = run of Present at the end; `longest` = longest run anywhere;
status `0 → Broken`, `1 → AtRisk`, `≥ 2 → Active`. Counted in **hours**
(say so in the UI).

### 14. Semester progress — `semester_progress::logic`

> Done: bar in the SummaryCard (always shown, not long-press). Ticks only for
> CIA 1/2/3 (CIA III, held right after the last class day, sits at the end);
> fests appear only in the closed-by-default "Exam & event dates" list. The
> "Next semester starts …" line shows only between semesters.

`fraction = hours_until(today) / H`, clamped 0..=1, measured in teaching
hours so holiday stretches don't move the bar. Markers: first occurrence of
each exam (`exam_kind` on `NoClassReason::Exams`) and each named event
(`NoClassReason::Event`) inside the bounds, position = `hours_until(date) / H`.
Event names come from the calendar, not a hard-coded fest list.

### 15. Hostel log — `hostel::logic`

- `parse_status`: `P`/`Present` → Present, `A`/`Absent` → Absent,
  `Permission` → Permission (approved leave, **not** an absence), else Other.
- `group_by_month`: key `(year, month)` as numbers; months and entries newest
  first (date, then log time).
- `month_counts`: present / absent / permission per month.

### 16. Portal dates — `logic::parse_portal_date`

Accepts `dd-mm-yyyy`, `dd-Mon-yyyy`, `yyyy-mm-dd`, and an optional `|Day`
suffix. All override keys use the parsed `LocalDate`, never the raw string.

## Behaviour

- Open tab → show cached snapshot instantly, then refresh in the background.
- Refresh failure keeps the old data and shows a "data from <time>" banner.
- Session expired → banner with "Sign in", data stays visible.
- Overrides are optimistic: applied immediately, saved; if saving fails, roll back and toast.
- After every refresh, `overrides::logic::reconcile` drops manual absents the
  portal has posted and flags superseded ODs.
- The target % is a setting (default 75); every number uses it.

## UI tree

```
AttendanceScreen
├── AttendanceBanners            (stale / session / "numbers include N ODs")
├── SummaryCard                  (ProgressRing, P/T, standing Badge, bunks-or-recover)
│   └── SemesterProgressBar      (detailed mode only)
├── BunkCard                     (overall plan; Adjust hours / Recalibrate buttons)
├── ViewModeToggle               (SegmentedControl: Course-wise | Hour-wise)
├── CourseList                   (course-wise)
│   └── CourseRow ×n             (expand: plan or LabDayPicker, portal vs adjusted, streak, Absent dates)
├── DayList                      (hour-wise)
│   └── DayCard ×n
│       └── HourChip ×periods
├── ActionMenu                   (hour-wise only: Mark OD, Mark absent, Absent only, Include overrides)
└── Sheets (on demand)
    ├── AbsentDatesSheet
    ├── AbsenceReasonSheet
    ├── CourseStreakDetail
    ├── RecalibrateSheet
    └── DailyHoursSheet

HostelAttendanceScreen
├── HostelDetailsHeader
└── HostelMonthSection ×months
    └── HostelLogRow ×entries
```

Design-system pieces (`crate::ui`): Card, ListRow, Badge, Button,
ProgressRing, ProgressBar, EmptyState, Skeleton, SegmentedControl, Sheet.

## States

| State | What shows |
|---|---|
| Loading, no cache | Skeleton summary card + 5 skeleton rows |
| Ready | full tree |
| Refreshing | content + small spinner in header |
| Refresh failed, cache present | content + stale banner |
| Failed, no cache | EmptyState with Retry |
| Portal returned no rows (semester start) | EmptyState "No attendance posted yet" |
| No calendar / timetable | BunkCard and course plans show set-up EmptyState, rest works |
| Hour-wise grid unavailable | DayList EmptyState explaining it isn't available yet |
| Hostel: day scholar (no details) | EmptyState |

## Interactions

| Action | Result |
|---|---|
| Pull to refresh | `state::refresh` |
| Tap view toggle | switches list, saved |
| Tap course row | expand / collapse |
| "Absent dates" | AbsentDatesSheet for that course |
| Tap streak chip | CourseStreakDetail |
| Pick lab day | saves timetable `LabDayPreference`, plans recompute |
| Action menu → Mark OD / Mark absent | chips become tappable; "Done" pill exits |
| Tap chip in edit mode | `toggle_od` / `toggle_manual_absent`; refused → toast with reason |
| Tap absent chip in view mode | AbsenceReasonSheet |
| "Absent only" | DayList shows only days with an absent |
| "Include my overrides" | switches adjusted ↔ portal numbers everywhere |
| Long-press summary | compact ↔ detailed |
| Adjust hours / Recalibrate | DailyHoursSheet / RecalibrateSheet, live recompute |

## Skeleton file map

```
src/features/attendance/
├── mod.rs
├── model.rs            CourseView, DayRecord, HourCell, Summary, Standing, Target, PerWeekday, modes
├── logic.rs            percent, bunks_available, classes_to_recover, standing, overrides→courses, dates
├── service.rs          snapshot_from_portal, read_days, fetch_cumulative (missing), cache, settings
├── state.rs            AttendanceState / AttendanceDerived, provider, refresh
├── bunk_planner/
│   ├── model.rs        ExamKind, SemesterBounds, WorkingDays, RotationGroup, plans
│   ├── logic.rs        semester_bounds, count_working_days, semester_hours, max_bunkable, rotation, course_plans
│   └── service.rs      daily hours, working-day corrections
├── overrides/
│   ├── model.rs        HourKey, OdMark, ManualAbsent, AbsenceReason, OverrideStore
│   ├── logic.rs        can_mark_*, toggle_*, is_od_superseded, reconcile, apply_to_grid
│   └── service.rs      load / save / clear
├── streaks/{model,logic}.rs
├── semester_progress/{model,logic}.rs
├── hostel/
│   ├── model.rs, logic.rs, service.rs, state.rs
│   └── ui/{screen, details_header, month_section, log_row}.rs
└── ui/
    ├── screen.rs, banners.rs, summary_card.rs, semester_progress_bar.rs, bunk_card.rs
    ├── view_mode_toggle.rs, course_list.rs, course_row.rs, course_streak_detail.rs, lab_day_picker.rs
    ├── day_list.rs, day_card.rs, hour_chip.rs, action_menu.rs
    └── absent_dates_sheet.rs, absence_reason_sheet.rs, recalibrate_sheet.rs, daily_hours_sheet.rs
```

Wiring needed later (not done; other files are off-limits for this task):
`mod features;` in `main.rs`, `pub mod attendance;` in `src/features/mod.rs`,
and replacing the `Attendance` / `Hostel` tabs in `app.rs`.

## Build order

1. `logic.rs` + tests (calculations 1–9, 16). Swap `AttendanceView` for `CourseList` + `SummaryCard` using only sastrakit data.
2. `overrides/` on the `absent_hours`-based grid.
3. sastrakit: hour-wise scraper; then full DayList and streaks.
4. Calendar source (shared with timetable) → `bunk_planner/` and `semester_progress/`.
5. sastrakit: hostel log scraper → `hostel/`.

## Testing

Unit tests per pure function. Must-have cases:

- `bunks_available` / `classes_to_recover`: exactly at target, one under, `T = 0`, `t = 100`, big numbers (no overflow: use `u64` intermediates).
- `max_bunkable` for `H` not divisible by 4 (e.g. 87 → 87 − 66 = 21).
- Rotation: two courses sharing one slot; chain A/B + B/C; course both in a rotation and with own slots.
- Working Saturdays counted once, in the right semester.
- Override table above, row by row; summary equals sum of rows.
- Dates in every supported format, including `|Day` suffix.
- Hostel month ordering across a year boundary (Dec → Jan) and single-digit months.

## Pitfalls — do not replicate

Concrete defects found in the reference implementation (paths relative to its `src/`).

**Semester / calendar**

1. Three different "current semester" functions with different June cutoffs
   (`features/attendance/utils/bunkCalculator.ts` ~L49, `features/attendance/CoursewiseBunks/coursewiseBunkCalculator.ts` ~L521,
   `features/attendance/CoursewiseBunks/services/WorkingDaysCalculatorService.ts` ~L47) plus inline copies in
   `components/AttendanceSummary.tsx` ~L91. Different cards can pick different semesters. → one `semester_bounds` from the calendar.
2. The calendar parser switches from odd to even semester at the **first** "CIA III" cell
   (`utils/bunkCalculator.ts` ~L90, `WorkingDaysCalculatorService.ts` ~L121). Instructional days after the odd semester's CIA III
   land in the even semester, and an exact `=== 'CIA III'` misses variants.
3. Working Saturdays are collected into one list for **both** semesters (`utils/bunkCalculator.ts` `parseCalendarData`) and that list is used for the current semester's counts (`CoursewiseBunks/useCoursewiseBunks.ts`).
4. Unknown Saturday text falls back to Monday (`dayMap[...] || 'Mon'`) or to `slice(-3)` of the label (`utils/bunkCalculator.ts` ~L112–144, `utils/ciaCalculator.ts` ~L249), so "3 - Monday" becomes "day" and is silently dropped, others become a wrong weekday.
5. Hard-coded semester dates (Jan 20–May 10, Jul 15–Nov 30) for progress (`hooks/useSemesterProgression.ts`, `utils/ciaCalculator.ts` `getSemesterBounds`) and a hard-coded 450-hour fallback total (`components/AttendanceSummary.tsx` ~L130).
6. Holidays detected from a hard-coded list of festival names (`services/calendarService.ts` `processCalendarData`) and fests from hard-coded names/colours (`utils/ciaCalculator.ts`).

**Bunk math**

7. Overall and per-course totals disagree: the overall path counts working Saturdays, the per-course path ignores them (`_saturdayCounts` unused, `CoursewiseBunks/coursewiseBunkCalculator.ts` ~L293), while a third service (`CoursewiseBunks/services/PeriodCalculatorService.ts`) adds them again.
8. Per-course budget is hard-wired to 25 % in places (`safeBunks`, ~L404) even though a target parameter exists; the target itself is hard-coded to 75 at the call sites with contradictory comments (`hooks/useMergedAttendance.ts` ~L806 and ~L817).
9. Courses missing from the timetable fall back to hours conducted **so far** as the semester total (~L369), which shrinks the budget early in the semester and silently shows wrong numbers.
10. "Projected attendance" is `P / (P + A + remaining)` (`utils/bunkCalculator.ts` ~L250, `coursewiseBunkCalculator.ts` ~L426): it ignores all future classes, so it is neither "now" nor "end of semester".
11. Rotation share is rounded twice (`floor(floor(hours*p)/n)`) and added after the course's own budget was floored, losing bunks.
12. Danger thresholds differ: `< 5` overall vs `<= 2` per course.
13. Lab detection by name: `"laboratory"` in one file, `"lab"`/`"practical"` substring in another (`hooks/useMergedAttendance.ts` ~L97 — "lab" also matches unrelated words); lab preference lookup compares an un-normalised code (`coursewiseBunkCalculator.ts` ~L241).
14. The total-periods cache key uses `timetableEntries.length` as the timetable "hash" (`CoursewiseBunks/useCoursewiseBunks.ts` ~L222): a changed timetable with the same entry count reuses stale totals for 24 h.
15. At least three different course-code normalisers (whitespace kept vs stripped vs all non-alphanumerics stripped) in `coursewiseBunkCalculator.ts`, `services/PeriodCalculatorService.ts`, `utils/streakCalculator.ts`; plus exact, un-normalised matching in `hooks/useMergedAttendance.ts`. Same course fails to match across features.

**Overrides / merging**

16. The headline summary is computed from the monthly cumulative table or course sums, then patched with OD counters, while course rows are patched by a different routine (`hooks/useMergedAttendance.ts` ~L498–528 vs `odAdjustedCoursewiseData` ~L716). The per-course patch only handles ODs on **absent** hours (~L741), the summary also counts ODs on not-scheduled hours → headline ≠ sum of rows.
17. `manualAbsentFlippedCount` is declared and used in formulas but never incremented (~L163, ~L527): dead branch that suggests manual absents on present hours are handled when they are not.
18. Two parallel "adjusted course" computations exist; one memo omits `apiCoursewiseData` from its dependencies (~L714) and can serve stale data.
19. Hour renumbering heuristic: if a day has 7 hours, period 4 isn't in the timetable and hour 5 isn't blank, every hour ≥ 5 is shifted by one (~L341). Guessing the lunch slot silently mis-assigns courses and override keys. → fix numbering at the scraper, using real portal data.
20. OD and manual-absent keys use the raw portal date string; types claim ISO but values like `09-Mar-2026` appear, and the day-name is also parsed out of the same string in four different ways (`hooks/useMergedAttendance.ts`).
21. OD changes are optimistic with no rollback on failure, and after syncing pending operations a full server fetch replaces local records, dropping marks still in the queue (`context/ODContext.tsx` ~L110–171).

**Streaks**

22. Status logic: with `current >= 2` the "recent 5 contains a P" check is always true, so `at_risk` is unreachable from that branch (`utils/streakCalculator.ts` ~L160).
23. Leftover debug code for one specific date (`'09-Mar-2026'`, ~L221) and sorting by `new Date(<non-ISO string>)`, which is platform-dependent.

**Hostel**

24. "Permission" is shown in the danger (absent) colour (`features/hostelAttendance/hooks/useHostelAttendanceHandler.ts` ~L121).
25. Month order key built by string-concatenating year and month (`parts[2] + parts[1]`, ~L90): unpadded months sort wrong ("20263" < "202512").
26. Any error clears both hostel details and the log, even if only one request failed.

**General**

27. Calendar, degree and daily-hours are loaded independently by three hooks/components with their own storage reads (`hooks/useBunkCalculation.ts`, `CoursewiseBunks/useCoursewiseBunks.ts`, `components/AttendanceSummary.tsx`), racing each other. → one state, derived memos.
28. Hour-wise data comes from a private proxy server rather than the portal; this app talks to the portal through sastrakit only.

## Open questions

- Portal page for the hour-wise grid and its period numbering around lunch.
- Portal page for the hostel check-in log and its status vocabulary.
- Source for the per-day academic calendar (shared with the timetable feature).
- Does the portal count OD/medical in `present`? Decide whether the summary should show them separately.
