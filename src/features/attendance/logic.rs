//! Pure attendance math. No IO, no Dioxus, no clocks: every input is passed in
//! so each function is unit-testable. Formulas are in the feature doc.

use super::model::{
    AbsentHourRecord, AttendanceRecord, CourseView, DayRecord, DayTotals, HourCell, HourOverride,
    HourStatus, LocalDate, PlannedSlot, Standing, Summary, Target,
};
use crate::features::timetable::logic::{format_range, weekday_of};
use crate::features::timetable::model::{Course, DaySchedule, SlotKind, Weekday};

/// Default minimum attendance (percent).
pub const DEFAULT_TARGET: Target = Target(75);

/// Remaining-bunk count at or below which a course shows `Standing::Caution`.
pub const CAUTION_MARGIN: u32 = 2;

/// present / total * 100; `None` when total == 0 (never show 0% for "no classes yet").
pub fn percent(present: u32, total: u32) -> Option<f32> {
    (total > 0).then(|| (f64::from(present) / f64::from(total) * 100.0) as f32)
}

/// Exact integer check `present * 100 >= target * total` (no float rounding at the boundary).
pub fn meets_target(present: u32, total: u32, target: Target) -> bool {
    u64::from(present) * 100 >= u64::from(target.0) * u64::from(total)
}

/// Classes that can be skipped from now on, assuming no further classes are
/// attended in between, while staying >= target:
/// floor((100*present - t*total) / t); 0 when already below target.
pub fn bunks_available(present: u32, total: u32, target: Target) -> u32 {
    let t = u64::from(target.0);
    let have = u64::from(present) * 100;
    let need = t * u64::from(total);
    if t == 0 || have < need {
        return 0;
    }
    u32::try_from((have - need) / t).unwrap_or(u32::MAX)
}

/// Consecutive classes that must be attended to climb back to target:
/// ceil((t*total - 100*present) / (100 - t)); 0 when already at/above target;
/// `None` when target == 100 and any absence exists (unreachable).
pub fn classes_to_recover(present: u32, total: u32, target: Target) -> Option<u32> {
    if meets_target(present, total, target) {
        return Some(0);
    }
    let t = u64::from(target.0);
    if t >= 100 {
        return None;
    }
    let gap = t * u64::from(total) - u64::from(present) * 100;
    Some(u32::try_from(gap.div_ceil(100 - t)).unwrap_or(u32::MAX))
}

/// Percentage after skipping `skip` more classes (what-if slider).
pub fn percent_after_skipping(present: u32, total: u32, skip: u32) -> Option<f32> {
    todo!()
}

/// Percentage after attending `attend` more classes (what-if slider).
pub fn percent_after_attending(present: u32, total: u32, attend: u32) -> Option<f32> {
    todo!()
}

/// Safe / Caution / Below from the bunk margin, with one shared threshold for every card.
pub fn standing(present: u32, total: u32, target: Target) -> Standing {
    if !meets_target(present, total, target) {
        Standing::Below
    } else if bunks_available(present, total, target) <= CAUTION_MARGIN {
        Standing::Caution
    } else {
        Standing::Safe
    }
}

/// Upper-cases and strips whitespace and the section suffix ("CSE 101-A" -> "CSE101").
/// The ONE normaliser used everywhere course codes are compared.
pub fn normalize_course_code(code: &str) -> String {
    // Drop the section suffix: everything from the first '-' on.
    let base = code.split('-').next().unwrap_or("");
    base.chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_uppercase()
}

/// Overall numbers = sums over course rows (present, absent, total) then `percent`.
pub fn summarize_courses(courses: &[CourseView]) -> Summary {
    let (present, absent, total) = courses.iter().fold((0, 0, 0), |(p, a, t), c| {
        (p + c.present, a + c.absent, t + c.total)
    });
    Summary {
        present,
        absent,
        total,
        percent: percent(present, total),
    }
}

/// Present / absent / scheduled counts of one day from effective statuses.
pub fn day_totals(day: &DayRecord) -> DayTotals {
    let mut totals = DayTotals::default();
    for cell in &day.hours {
        match cell.effective {
            HourStatus::Present => totals.present += 1,
            HourStatus::Absent => totals.absent += 1,
            HourStatus::NotScheduled => continue, // no class: not counted at all
        }
        totals.scheduled += 1;
    }
    totals
}

/// Effective status of one hour: OD -> Present (unless superseded), manual
/// absent on a NotScheduled slot -> Absent, else raw.
pub fn effective_status(
    raw: HourStatus,
    is_od: bool,
    od_superseded: bool,
    is_manual_absent: bool,
) -> (HourStatus, HourOverride) {
    match raw {
        // The portal has posted a value since the OD was placed: portal wins.
        _ if is_od && od_superseded => (raw, HourOverride::OdSuperseded),
        // OD only makes sense on an absent or empty slot; on Present it's refused.
        HourStatus::Absent | HourStatus::NotScheduled if is_od => {
            (HourStatus::Present, HourOverride::Od)
        }
        // A manual absent only fills an empty slot the portal hasn't posted yet.
        HourStatus::NotScheduled if is_manual_absent => {
            (HourStatus::Absent, HourOverride::ManualAbsent)
        }
        // No override (or a refused one): the portal value stands.
        _ => (raw, HourOverride::None),
    }
}

/// Per-course (present, absent, total) delta implied by one overridden hour:
/// OD on Absent -> (+1,-1,0); OD on NotScheduled -> (+1,0,+1);
/// manual absent on NotScheduled -> (0,+1,+1); anything else -> (0,0,0).
pub fn override_delta(cell: &HourCell) -> (i32, i32, i32) {
    match (cell.override_kind, cell.raw) {
        // The portal already counted the hour as absent: move it to present.
        (HourOverride::Od, HourStatus::Absent) => (1, -1, 0),
        // The portal hasn't counted it at all yet: add it as present.
        (HourOverride::Od, HourStatus::NotScheduled) => (1, 0, 1),
        (HourOverride::ManualAbsent, HourStatus::NotScheduled) => (0, 1, 1),
        // Superseded ODs and plain hours: the portal numbers stand.
        _ => (0, 0, 0),
    }
}

/// Applies all override deltas from the hour grid to the portal course rows
/// (matched by `normalize_course_code`) and recomputes percentages.
pub fn adjust_courses(courses: &[AttendanceRecord], days: &[DayRecord]) -> Vec<CourseView> {
    let mut views = unadjusted_courses(courses);
    // Normalise each portal code once, not once per hour.
    let codes: Vec<String> = courses
        .iter()
        .map(|r| normalize_course_code(&r.course_code))
        .collect();
    for cell in days.iter().flat_map(|d| d.hours.iter()) {
        let (dp, da, dt) = override_delta(cell);
        if (dp, da, dt) == (0, 0, 0) {
            continue;
        }
        // An hour without a known course can't change any course's numbers.
        let Some(code) = cell.course_code.as_deref().map(normalize_course_code) else {
            continue;
        };
        if let Some(i) = codes.iter().position(|c| *c == code) {
            let v = &mut views[i];
            v.present = v.present.saturating_add_signed(dp);
            v.absent = v.absent.saturating_add_signed(da);
            v.total = v.total.saturating_add_signed(dt);
        }
    }
    for v in &mut views {
        v.percent = percent(v.present, v.total);
    }
    views
}

/// Wraps portal rows unchanged (used when overrides are hidden / preview off).
pub fn unadjusted_courses(courses: &[AttendanceRecord]) -> Vec<CourseView> {
    courses
        .iter()
        .map(|r| CourseView {
            record: r.clone(),
            present: r.present_hours,
            absent: r.absent_hours,
            total: r.total_hours,
            percent: percent(r.present_hours, r.total_hours),
        })
        .collect()
}

/// Days with at least one effective absent, newest first (absent-only filter).
pub fn absent_days(days: &[DayRecord]) -> Vec<&DayRecord> {
    let mut out: Vec<&DayRecord> = days
        .iter()
        .filter(|d| d.hours.iter().any(|h| h.effective == HourStatus::Absent))
        .collect();
    out.sort_by(|a, b| b.date.cmp(&a.date)); // b before a = newest first
    out
}

/// One course's missed hours for the absent-dates sheet, newest day first:
/// each day keeps only that course's hours that are absent (portal or your own
/// mark) or covered by an OD. Days with none are left out. Pass the grid with
/// marks applied.
pub fn course_absences(days: &[DayRecord], course_code: &str) -> Vec<DayRecord> {
    let code = normalize_course_code(course_code);
    let mut out: Vec<DayRecord> = days
        .iter()
        .filter_map(|d| {
            let hours: Vec<HourCell> = d
                .hours
                .iter()
                .filter(|h| {
                    h.course_code
                        .as_deref()
                        .is_some_and(|c| normalize_course_code(c) == code)
                })
                .filter(|h| {
                    h.effective == HourStatus::Absent || h.override_kind == HourOverride::Od
                })
                .cloned()
                .collect();
            (!hours.is_empty()).then(|| DayRecord {
                date: d.date,
                follows: d.follows,
                hours,
            })
        })
        .collect();
    out.sort_by(|a, b| b.date.cmp(&a.date)); // newest first
    out
}

/// Groups sastrakit absent-hour rows by date (newest first) for the absent-dates sheet;
/// optionally restricted to one course code.
pub fn group_absent_hours<'a>(
    rows: &'a [AbsentHourRecord],
    course: Option<&str>,
) -> Vec<(LocalDate, Vec<&'a AbsentHourRecord>)> {
    todo!()
}

/// Portal hour symbol -> status. Only `P` and `A` have been seen on the portal;
/// any other symbol is treated as "no class" rather than guessed.
pub fn hour_status_from_portal(symbol: &str) -> HourStatus {
    match symbol.trim().to_ascii_uppercase().as_str() {
        "P" => HourStatus::Present,
        "A" => HourStatus::Absent,
        _ => HourStatus::NotScheduled,
    }
}

/// sastrakit's date type -> the app's `LocalDate`.
pub fn local_date(d: chrono::NaiveDate) -> LocalDate {
    use chrono::Datelike;
    LocalDate {
        year: d.year(),
        month: d.month() as u8,
        day: d.day() as u8,
    }
}

/// Turns sastrakit's hour-wise rows (one per date + period) into one
/// `DayRecord` per date, newest first. Every day gets periods 1..=N, where N
/// is the highest period seen anywhere, so all day rows line up; a period with
/// no row is `NotScheduled`. Overrides are not applied here.
pub fn days_from_logs(rows: &[AbsentHourRecord]) -> Vec<DayRecord> {
    use std::collections::BTreeMap;

    let max_period = rows.iter().map(|r| r.period_no).max().unwrap_or(0);

    // BTreeMap keeps its keys sorted, so dates come out in order.
    let mut by_date: BTreeMap<LocalDate, Vec<&AbsentHourRecord>> = BTreeMap::new();
    for row in rows {
        by_date
            .entry(local_date(row.log_date))
            .or_default()
            .push(row);
    }

    by_date
        .into_iter()
        .rev() // newest first
        .map(|(date, day_rows)| {
            let hours = (1..=max_period)
                .map(|p| {
                    let row = day_rows.iter().find(|r| r.period_no == p);
                    let raw = row.map_or(HourStatus::NotScheduled, |r| {
                        hour_status_from_portal(&r.status)
                    });
                    HourCell {
                        period: crate::features::timetable::model::PeriodNo(p),
                        raw,
                        effective: raw, // overrides come later (overrides feature)
                        override_kind: HourOverride::None,
                        course_code: row.and_then(|r| r.course_code.clone()),
                        course_name: row.and_then(|r| r.course_title.clone()),
                        time_label: None, // filled from the timetable by attach_courses
                        planned: PlannedSlot::Unknown,
                    }
                })
                .collect();
            DayRecord {
                date,
                follows: None, // Saturday day orders need the academic calendar
                hours,
            }
        })
        .collect()
}

/// Parses the portal date strings seen so far ("dd-mm-yyyy", "dd-Mon-yyyy",
/// "yyyy-mm-dd", optional "|Day" suffix) into a `LocalDate`.
pub fn parse_portal_date(s: &str) -> Option<LocalDate> {
    todo!()
}

/// Fills each hour's course code / name / start time from the resolved
/// timetable day whose order matches `DayRecord::follows`. Portal hour N maps
/// to timetable `PeriodNo(N)`; no lunch-shift heuristics (see doc pitfalls).
pub fn attach_courses(
    days: &mut [DayRecord],
    schedule: &[DaySchedule],
    courses: &[AttendanceRecord],
) {
    for day in days.iter_mut() {
        // Which weekday's timetable this date used. A Saturday only follows a
        // weekday order when the calendar says so (`follows`); until then skip it.
        let order = match day.follows {
            Some(w) => w,
            None => match weekday_of(day.date) {
                Weekday::Sat | Weekday::Sun => continue,
                w => w,
            },
        };
        let Some(sched) = schedule.iter().find(|s| s.weekday == order) else {
            continue; // no timetable for that weekday: leave every hour Unknown
        };
        for cell in &mut day.hours {
            // Slots are trimmed to the day's first..=last class, so a period
            // outside them has nothing scheduled.
            let Some(slot) = sched.slots.iter().find(|s| s.period.no == cell.period) else {
                cell.planned = PlannedSlot::Free;
                continue;
            };
            cell.time_label = Some(format_range(slot.period.start, slot.period.end));
            match &slot.kind {
                SlotKind::Free => cell.planned = PlannedSlot::Free,
                SlotKind::Lunch => cell.planned = PlannedSlot::Lunch,
                SlotKind::Class(info) => {
                    let name = course_display_name(&info.course, courses);
                    cell.planned = PlannedSlot::Class(name.clone());
                    // The portal's own course (absent hours) wins if it disagrees.
                    let portal_disagrees = cell.course_code.as_deref().is_some_and(|c| {
                        normalize_course_code(c) != normalize_course_code(&info.course.code)
                    });
                    if !portal_disagrees {
                        cell.course_code = Some(info.course.code.clone());
                        cell.course_name = Some(name);
                    }
                }
            }
        }
    }
}

/// A timetable course's name; falls back to the attendance row's title for
/// the same code, then to the code itself.
fn course_display_name(course: &Course, records: &[AttendanceRecord]) -> String {
    if !course.name.trim().is_empty() {
        return course.name.clone();
    }
    let code = normalize_course_code(&course.code);
    records
        .iter()
        .find(|r| normalize_course_code(&r.course_code) == code)
        .and_then(|r| r.course_title.clone())
        .unwrap_or_else(|| course.code.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    const T75: Target = Target(75);

    #[test]
    fn percent_none_without_classes() {
        assert_eq!(percent(0, 0), None);
        assert_eq!(percent(44, 50), Some(88.0));
    }

    #[test]
    fn meets_target_is_exact_at_boundary() {
        assert!(meets_target(30, 40, T75));
        assert!(!meets_target(29, 40, T75));
        assert!(meets_target(0, 0, T75));
    }

    #[test]
    fn bunks_match_mockup_and_doc() {
        assert_eq!(bunks_available(30, 36, T75), 4);
        assert_eq!(bunks_available(44, 50, T75), 8);
        assert_eq!(bunks_available(38, 50, T75), 0);
        assert_eq!(bunks_available(46, 50, T75), 11);
        assert_eq!(bunks_available(164, 200, T75), 18);
        assert_eq!(bunks_available(36, 50, T75), 0);
        // the result really is the maximum
        let n = bunks_available(44, 50, T75);
        assert!(meets_target(44, 50 + n, T75));
        assert!(!meets_target(44, 50 + n + 1, T75));
    }

    #[test]
    fn recover_matches_mockup_and_doc() {
        assert_eq!(classes_to_recover(20, 30, T75), Some(10));
        assert_eq!(classes_to_recover(36, 50, T75), Some(6));
        assert_eq!(classes_to_recover(44, 50, T75), Some(0));
        assert_eq!(classes_to_recover(9, 10, Target(100)), None);
        assert_eq!(classes_to_recover(10, 10, Target(100)), Some(0));
    }

    #[test]
    fn standing_levels() {
        assert_eq!(standing(44, 50, T75), Standing::Safe);
        assert_eq!(standing(38, 50, T75), Standing::Caution);
        assert_eq!(standing(36, 50, T75), Standing::Below);
    }

    #[test]
    fn huge_numbers_do_not_overflow() {
        assert_eq!(bunks_available(u32::MAX, u32::MAX, T75), u32::MAX / 3);
    }

    #[test]
    fn course_codes_normalise_to_one_form() {
        assert_eq!(normalize_course_code("CSE 101-A"), "CSE101");
        assert_eq!(normalize_course_code(" cse302 "), "CSE302");
        assert_eq!(normalize_course_code("CSE405R02"), "CSE405R02");
        assert_eq!(normalize_course_code(""), "");
    }

    // effective_status: one test per row of the doc's override table.
    use HourOverride as O;
    use HourStatus::{Absent, NotScheduled, Present};

    #[test]
    fn no_override_keeps_portal_value() {
        for raw in [Present, Absent, NotScheduled] {
            assert_eq!(effective_status(raw, false, false, false), (raw, O::None));
        }
    }

    #[test]
    fn od_turns_absent_or_empty_into_present() {
        assert_eq!(
            effective_status(Absent, true, false, false),
            (Present, O::Od)
        );
        assert_eq!(
            effective_status(NotScheduled, true, false, false),
            (Present, O::Od)
        );
    }

    #[test]
    fn od_on_present_is_refused() {
        assert_eq!(
            effective_status(Present, true, false, false),
            (Present, O::None)
        );
    }

    #[test]
    fn superseded_od_shows_portal_value() {
        assert_eq!(
            effective_status(Absent, true, true, false),
            (Absent, O::OdSuperseded)
        );
        assert_eq!(
            effective_status(Present, true, true, false),
            (Present, O::OdSuperseded)
        );
    }

    #[test]
    fn manual_absent_only_fills_empty_slots() {
        assert_eq!(
            effective_status(NotScheduled, false, false, true),
            (Absent, O::ManualAbsent)
        );
        assert_eq!(
            effective_status(Present, false, false, true),
            (Present, O::None)
        );
        assert_eq!(
            effective_status(Absent, false, false, true),
            (Absent, O::None)
        );
    }

    fn course(code: &str, present: u32, absent: u32) -> AttendanceRecord {
        AttendanceRecord {
            course_code: code.into(),
            base_code: code.into(),
            course_title: None,
            semester_no: None,
            total_hours: present + absent,
            present_hours: present,
            absent_hours: absent,
            portal_percentage: None,
        }
    }

    #[test]
    fn adjust_courses_applies_marks_to_the_right_course() {
        use HourStatus::{Absent, NotScheduled, Present};
        let marked = |raw, kind, code: &str| HourCell {
            override_kind: kind,
            course_code: Some(code.into()),
            ..cell(1, raw, raw)
        };
        let courses = [course("CSE301", 8, 2), course("MAT201", 10, 0)];
        let days = [day(vec![
            marked(Absent, O::Od, "cse 301"),        // OD on a posted absent
            marked(NotScheduled, O::Od, "CSE301-A"), // OD before posting
            marked(NotScheduled, O::ManualAbsent, "MAT201"),
            marked(Present, O::OdSuperseded, "MAT201"), // no change
            marked(Absent, O::Od, "XYZ999"),            // unknown course: ignored
        ])];
        let v = adjust_courses(&courses, &days);
        assert_eq!((v[0].present, v[0].absent, v[0].total), (10, 1, 11));
        assert_eq!((v[1].present, v[1].absent, v[1].total), (10, 1, 11));
        assert_eq!(v[1].percent, percent(10, 11));
        // The portal numbers stay available for "portal vs adjusted".
        assert_eq!(v[0].record.present_hours, 8);
        // The headline is the sum of the rows.
        let sum = summarize_courses(&v);
        assert_eq!((sum.present, sum.absent, sum.total), (20, 2, 22));
    }

    #[test]
    fn no_marks_means_portal_numbers() {
        let courses = [course("CSE301", 8, 2)];
        assert_eq!(adjust_courses(&courses, &[]), unadjusted_courses(&courses));
    }

    #[test]
    fn override_deltas_follow_the_table() {
        use HourStatus::{Absent, NotScheduled, Present};
        let with = |raw, kind| HourCell {
            override_kind: kind,
            ..cell(1, raw, raw)
        };
        assert_eq!(override_delta(&with(Absent, O::Od)), (1, -1, 0));
        assert_eq!(override_delta(&with(NotScheduled, O::Od)), (1, 0, 1));
        assert_eq!(
            override_delta(&with(NotScheduled, O::ManualAbsent)),
            (0, 1, 1)
        );
        assert_eq!(override_delta(&with(Present, O::OdSuperseded)), (0, 0, 0));
        assert_eq!(override_delta(&with(Absent, O::None)), (0, 0, 0));
    }

    // day_totals
    fn cell(period: u8, raw: HourStatus, effective: HourStatus) -> HourCell {
        HourCell {
            period: crate::features::timetable::model::PeriodNo(period),
            raw,
            effective,
            override_kind: O::None,
            course_code: None,
            course_name: None,
            time_label: None,
            planned: PlannedSlot::Unknown,
        }
    }

    fn day(hours: Vec<HourCell>) -> DayRecord {
        DayRecord {
            date: LocalDate {
                year: 2026,
                month: 12,
                day: 4,
            },
            follows: None,
            hours,
        }
    }

    #[test]
    fn empty_day_has_zero_totals() {
        assert_eq!(day_totals(&day(vec![])), DayTotals::default());
    }

    #[test]
    fn totals_count_present_absent_and_skip_empty_slots() {
        let d = day(vec![
            cell(1, Present, Present),
            cell(2, Absent, Absent),
            cell(3, NotScheduled, NotScheduled),
            cell(4, Present, Present),
        ]);
        assert_eq!(
            day_totals(&d),
            DayTotals {
                present: 2,
                absent: 1,
                scheduled: 3
            }
        );
    }

    #[test]
    fn totals_use_effective_not_raw_status() {
        // An OD hour: portal says Absent, effective is Present.
        let d = day(vec![cell(1, Absent, Present)]);
        assert_eq!(
            day_totals(&d),
            DayTotals {
                present: 1,
                absent: 0,
                scheduled: 1
            }
        );
    }

    // days_from_logs
    fn log(
        date: (i32, u32, u32),
        period: u8,
        status: &str,
        code: Option<&str>,
    ) -> AbsentHourRecord {
        AbsentHourRecord {
            log_date: chrono::NaiveDate::from_ymd_opt(date.0, date.1, date.2).unwrap(),
            period_no: period,
            course_code: code.map(str::to_string),
            course_title: None,
            status: status.to_string(),
        }
    }

    #[test]
    fn portal_symbols_map_to_status() {
        assert_eq!(hour_status_from_portal("P"), Present);
        assert_eq!(hour_status_from_portal(" a "), Absent);
        assert_eq!(hour_status_from_portal("OD"), NotScheduled);
    }

    #[test]
    fn no_logs_means_no_days() {
        assert!(days_from_logs(&[]).is_empty());
    }

    #[test]
    fn logs_group_into_days_newest_first() {
        let rows = [
            log((2026, 12, 3), 1, "P", None),
            log((2026, 12, 4), 2, "A", Some("CSE301")),
            log((2026, 12, 4), 1, "P", None),
        ];
        let days = days_from_logs(&rows);
        assert_eq!(days.len(), 2);
        assert_eq!(
            days[0].date,
            LocalDate {
                year: 2026,
                month: 12,
                day: 4
            }
        );
        assert_eq!(
            days[1].date,
            LocalDate {
                year: 2026,
                month: 12,
                day: 3
            }
        );

        // 4 Dec: period 1 present, period 2 absent with its course code.
        let h = &days[0].hours;
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].period.0, h[0].raw), (1, Present));
        assert_eq!((h[1].period.0, h[1].raw), (2, Absent));
        assert_eq!(h[1].course_code.as_deref(), Some("CSE301"));
    }

    #[test]
    fn every_day_has_the_same_periods() {
        // 3 Dec only has period 1, but 4 Dec goes up to period 3.
        let rows = [
            log((2026, 12, 3), 1, "P", None),
            log((2026, 12, 4), 3, "A", None),
        ];
        let days = days_from_logs(&rows);
        assert_eq!(days[1].hours.len(), 3);
        assert_eq!(days[1].hours[2].raw, NotScheduled);
        assert_eq!(days[0].hours[0].raw, NotScheduled);
    }

    // absent_days
    fn dated(d: u8, hours: Vec<HourCell>) -> DayRecord {
        DayRecord {
            date: LocalDate {
                year: 2026,
                month: 12,
                day: d,
            },
            follows: None,
            hours,
        }
    }

    #[test]
    fn absent_days_keeps_only_days_with_an_absence_newest_first() {
        let days = [
            dated(1, vec![cell(1, Absent, Absent)]),
            dated(2, vec![cell(1, Present, Present)]),
            dated(3, vec![cell(1, Present, Present), cell(2, Absent, Absent)]),
        ];
        let picked: Vec<u8> = absent_days(&days).iter().map(|d| d.date.day).collect();
        assert_eq!(picked, vec![3, 1]);
    }

    #[test]
    fn absent_days_uses_effective_status() {
        // Portal absent, but OD'd: not an absent day any more.
        let days = [dated(1, vec![cell(1, Absent, Present)])];
        assert!(absent_days(&days).is_empty());
    }

    #[test]
    fn course_absences_keeps_one_courses_missed_and_od_hours() {
        let of = |mut c: HourCell, code: &str| {
            c.course_code = Some(code.to_string());
            c
        };
        let mut od = of(cell(2, Absent, Present), "CSE101");
        od.override_kind = O::Od;
        let mut manual = of(cell(3, NotScheduled, Absent), "cse 101");
        manual.override_kind = O::ManualAbsent;
        let days = [
            dated(1, vec![of(cell(1, Absent, Absent), "CSE101")]),
            dated(2, vec![of(cell(1, Absent, Absent), "MAT201")]),
            dated(3, vec![of(cell(1, Present, Present), "CSE101"), od, manual]),
            dated(4, vec![of(cell(1, Present, Present), "CSE101")]),
        ];
        let got = course_absences(&days, "CSE101");
        // Day 3 (OD + manual absent) then day 1; days 2 and 4 have nothing.
        let picked: Vec<(u8, Vec<u8>)> = got
            .iter()
            .map(|d| (d.date.day, d.hours.iter().map(|h| h.period.0).collect()))
            .collect();
        assert_eq!(picked, vec![(3, vec![2, 3]), (1, vec![1])]);
        assert!(course_absences(&days, "PHY999").is_empty());
    }

    // attach_courses
    use crate::features::timetable::model::{
        ClassInfo, ClockTime, DayOrder, PeriodNo, PeriodSlot, ResolvedSlot, SlotSource,
    };

    fn slot(p: u8, kind: SlotKind) -> ResolvedSlot {
        // Period p runs from 8:00 + p hours, for 60 minutes.
        let start = 8 * 60 + u16::from(p) * 60;
        ResolvedSlot {
            period: PeriodSlot {
                no: PeriodNo(p),
                start: ClockTime(start),
                end: ClockTime(start + 60),
            },
            kind,
        }
    }

    fn class(code: &str, name: &str) -> SlotKind {
        SlotKind::Class(ClassInfo {
            course: Course {
                code: code.into(),
                name: name.into(),
                faculty: None,
                room: None,
            },
            room: None,
            faculty: None,
            is_lab: false,
            note: None,
            color_index: 0,
            source: SlotSource::Portal,
        })
    }

    /// A Friday timetable: 1 OS, 2 free, 3 lunch, 4 CN; nothing after period 4.
    fn friday() -> Vec<DaySchedule> {
        vec![DaySchedule {
            weekday: Weekday::Fri,
            date: LocalDate {
                year: 2026,
                month: 12,
                day: 4,
            },
            order: DayOrder::Follows(Weekday::Fri),
            slots: vec![
                slot(1, class("CSE302", "Operating Systems")),
                slot(2, SlotKind::Free),
                slot(3, SlotKind::Lunch),
                slot(4, class("CSE308", "Computer Networks")),
            ],
        }]
    }

    #[test]
    fn present_hours_get_the_timetable_course() {
        // 4 Dec 2026 is a Friday.
        let mut days = [dated(4, vec![cell(1, Present, Present)])];
        attach_courses(&mut days, &friday(), &[]);
        let h = &days[0].hours[0];
        assert_eq!(h.course_name.as_deref(), Some("Operating Systems"));
        assert_eq!(h.planned, PlannedSlot::Class("Operating Systems".into()));
        assert!(h.time_label.is_some());
    }

    #[test]
    fn empty_hours_say_free_lunch_or_class_not_marked() {
        let mut days = [dated(
            4,
            vec![
                cell(2, NotScheduled, NotScheduled),
                cell(3, NotScheduled, NotScheduled),
                cell(4, NotScheduled, NotScheduled),
                cell(5, NotScheduled, NotScheduled),
            ],
        )];
        attach_courses(&mut days, &friday(), &[]);
        let planned: Vec<_> = days[0].hours.iter().map(|h| h.planned.clone()).collect();
        assert_eq!(
            planned,
            vec![
                PlannedSlot::Free,
                PlannedSlot::Lunch,
                PlannedSlot::Class("Computer Networks".into()),
                PlannedSlot::Free, // after the last class
            ]
        );
    }

    #[test]
    fn portal_course_wins_when_it_disagrees() {
        let mut absent = cell(1, Absent, Absent);
        absent.course_code = Some("CSE999".into());
        absent.course_name = Some("Portal name".into());
        let mut days = [dated(4, vec![absent])];
        attach_courses(&mut days, &friday(), &[]);
        assert_eq!(days[0].hours[0].course_name.as_deref(), Some("Portal name"));
    }

    #[test]
    fn saturdays_without_a_known_order_stay_unknown() {
        // 5 Dec 2026 is a Saturday; `follows` is None until the calendar exists.
        let mut days = [dated(5, vec![cell(1, Present, Present)])];
        attach_courses(&mut days, &friday(), &[]);
        assert_eq!(days[0].hours[0].planned, PlannedSlot::Unknown);
        assert_eq!(days[0].hours[0].course_name, None);
    }
}
