//! Pure semester-progress math. Positions are measured in TEACHING HOURS
//! (not calendar days) so holidays don't move the bar.

use super::model::{MarkerKind, ProgressMarker, SemesterProgress};
use crate::features::attendance::bunk_planner::logic::exam_kind;
use crate::features::attendance::bunk_planner::model::{CalendarDay, DailyHours, DayOrder};
use crate::features::attendance::model::{LocalDate, Weekday};
use crate::features::timetable::model::NoClassReason;

/// Class hours on a day that runs `weekday`'s timetable.
fn hours_on(hours: &DailyHours, weekday: Weekday) -> u32 {
    match weekday {
        Weekday::Mon => hours.mon,
        Weekday::Tue => hours.tue,
        Weekday::Wed => hours.wed,
        Weekday::Thu => hours.thu,
        Weekday::Fri => hours.fri,
        Weekday::Sat | Weekday::Sun => 0,
    }
}

/// Teaching hours from semester start up to and including `date`.
pub fn hours_until(
    calendar: &[CalendarDay],
    hours: &DailyHours,
    start: LocalDate,
    date: LocalDate,
) -> u32 {
    // Only teaching days add hours: holidays, CIA days, fests and unknown
    // dates add 0. A Saturday that follows Monday adds Monday's hours.
    calendar
        .iter()
        .filter(|day| start <= day.date && day.date <= date)
        .map(|day| match day.order {
            DayOrder::Follows(weekday) => hours_on(hours, weekday),
            DayOrder::NoClasses(_) | DayOrder::Unknown => 0,
        })
        .sum()
}

/// hours_until(today) / semester_hours, clamped to 0..=1; 0 when total is 0.
pub fn progress_fraction(done: u32, total: u32) -> f32 {
    if total == 0 {
        return 0.0;
    }
    (done as f32 / total as f32).clamp(0.0, 1.0)
}

/// Exam and event markers inside [start, end], first occurrence of each,
/// positioned by hours_until(marker_date) / total. The exams held right
/// after the last class day (CIA III follows it) are included too, at the
/// end of the bar: everything after `end` up to the next class day.
/// `calendar` must be sorted by date (query::calendar_days is).
pub fn markers(
    calendar: &[CalendarDay],
    hours: &DailyHours,
    start: LocalDate,
    end: LocalDate,
) -> Vec<ProgressMarker> {
    let total = hours_until(calendar, hours, start, end);
    let mut out: Vec<ProgressMarker> = Vec::new();
    for day in calendar.iter().filter(|d| start <= d.date) {
        if day.date > end {
            match &day.order {
                // Next semester's classes: the closing exams are over.
                DayOrder::Follows(_) => break,
                DayOrder::NoClasses(NoClassReason::Exams(_)) => {}
                // Only exams after the end, not vacation or fests.
                _ => continue,
            }
        }
        let kind = match &day.order {
            DayOrder::NoClasses(NoClassReason::Exams(label)) => MarkerKind::Exam(exam_kind(label)),
            // Named events only; blank no-class days are not markers.
            DayOrder::NoClasses(NoClassReason::Event(name)) if !name.trim().is_empty() => {
                MarkerKind::Event(name.trim().to_string())
            }
            _ => continue,
        };
        // A 3-day CIA or fest gets one marker, on its first day.
        if out.iter().any(|m| m.kind == kind) {
            continue;
        }
        let done = hours_until(calendar, hours, start, day.date);
        out.push(ProgressMarker {
            kind,
            date: day.date,
            position: progress_fraction(done, total),
        });
    }
    out
}

/// Full progress model for the card.
pub fn semester_progress(
    calendar: &[CalendarDay],
    hours: &DailyHours,
    start: LocalDate,
    end: LocalDate,
    today: LocalDate,
) -> SemesterProgress {
    let hours_total = hours_until(calendar, hours, start, end);
    // After the end the bar stays full; before the start it's empty.
    let hours_done = hours_until(calendar, hours, start, today.min(end));
    SemesterProgress {
        fraction: progress_fraction(hours_done, hours_total),
        hours_done,
        hours_total,
        markers: markers(calendar, hours, start, end),
        start,
        end,
        started: today >= start,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::attendance::model::PerWeekday;
    use crate::features::timetable::model::NoClassReason;

    fn d(year: i32, month: u8, day: u8) -> LocalDate {
        LocalDate { year, month, day }
    }

    fn day(date: LocalDate, order: DayOrder) -> CalendarDay {
        CalendarDay { date, order }
    }

    /// Mon 3 h, Tue 4 h, Wed 5 h, Thu 6 h, Fri 7 h.
    fn hours() -> DailyHours {
        PerWeekday {
            mon: 3,
            tue: 4,
            wed: 5,
            thu: 6,
            fri: 7,
        }
    }

    /// Mon 2026-07-13 .. Sat 2026-07-18: Mon, Tue, CIA I on Wed, Thu,
    /// a holiday on Fri, a Saturday that follows Monday, then fest + Unknown.
    fn week() -> Vec<CalendarDay> {
        use DayOrder::{Follows, NoClasses, Unknown};
        vec![
            day(d(2026, 7, 13), Follows(Weekday::Mon)),
            day(d(2026, 7, 14), Follows(Weekday::Tue)),
            day(
                d(2026, 7, 15),
                NoClasses(NoClassReason::Exams("CIA I".into())),
            ),
            day(d(2026, 7, 16), Follows(Weekday::Thu)),
            day(
                d(2026, 7, 17),
                NoClasses(NoClassReason::Holiday("Pongal".into())),
            ),
            day(d(2026, 7, 18), Follows(Weekday::Mon)),
            day(
                d(2026, 7, 20),
                NoClasses(NoClassReason::Event("Kuruksastra".into())),
            ),
            day(d(2026, 7, 21), Unknown),
        ]
    }

    #[test]
    fn markers_first_day_of_each_exam_and_named_event() {
        use DayOrder::NoClasses;
        let mut cal = week();
        // CIA I runs a second day; it must not add a second marker.
        cal.push(day(
            d(2026, 7, 22),
            NoClasses(NoClassReason::Exams("CIA I".into())),
        ));
        cal.push(day(
            d(2026, 7, 23),
            NoClasses(NoClassReason::Event("".into())),
        ));
        let m = markers(&cal, &hours(), d(2026, 7, 13), d(2026, 7, 31));
        assert_eq!(m.len(), 2);
        assert_eq!(
            m[0].kind,
            MarkerKind::Exam(crate::features::attendance::bunk_planner::model::ExamKind::Cia1)
        );
        assert_eq!(m[0].date, d(2026, 7, 15));
        // 7 of 16 teaching hours are done by the CIA day.
        assert_eq!(m[0].position, 7.0 / 16.0);
        assert_eq!(m[1].kind, MarkerKind::Event("Kuruksastra".into()));
        assert_eq!(m[1].position, 1.0);
        // Exams right after the last class day sit at the end of the bar;
        // anything after the next class day doesn't.
        let mut cal = week();
        cal.push(day(
            d(2026, 8, 3),
            NoClasses(NoClassReason::Exams("CIA III".into())),
        ));
        cal.push(day(d(2026, 8, 4), DayOrder::Follows(Weekday::Mon)));
        cal.push(day(
            d(2026, 8, 5),
            NoClasses(NoClassReason::Exams("CIA II".into())),
        ));
        let m = markers(&cal, &hours(), d(2026, 7, 13), d(2026, 7, 31));
        let cia3 = m
            .iter()
            .find(|m| m.date == d(2026, 8, 3))
            .expect("CIA III kept");
        assert_eq!(cia3.position, 1.0);
        assert!(m.iter().all(|m| m.date != d(2026, 8, 5)));
        // Outside the window: no markers.
        assert!(markers(&cal, &hours(), d(2026, 9, 1), d(2026, 9, 30)).is_empty());
    }

    #[test]
    fn semester_progress_during_before_and_after() {
        let (cal, h) = (week(), hours());
        let (start, end) = (d(2026, 7, 13), d(2026, 7, 31));
        let mid = semester_progress(&cal, &h, start, end, d(2026, 7, 16));
        assert_eq!((mid.hours_done, mid.hours_total), (13, 16));
        assert_eq!(mid.fraction, 13.0 / 16.0);
        assert!(mid.started);
        assert_eq!(mid.markers.len(), 2);
        assert_eq!((mid.start, mid.end), (start, end));

        // Between semesters: the next one, not started, empty bar.
        let before = semester_progress(&cal, &h, start, end, d(2026, 7, 1));
        assert_eq!((before.hours_done, before.fraction), (0, 0.0));
        assert!(!before.started);

        let after = semester_progress(&cal, &h, start, end, d(2026, 9, 1));
        assert_eq!(after.fraction, 1.0);
    }

    #[test]
    fn hours_until_counts_only_teaching_days() {
        let (cal, h, start) = (week(), hours(), d(2026, 7, 13));
        assert_eq!(hours_until(&cal, &h, start, d(2026, 7, 13)), 3);
        // CIA day adds nothing.
        assert_eq!(hours_until(&cal, &h, start, d(2026, 7, 15)), 3 + 4);
        // Holiday adds nothing; the Saturday adds Monday's 3.
        assert_eq!(hours_until(&cal, &h, start, d(2026, 7, 18)), 3 + 4 + 6 + 3);
        assert_eq!(hours_until(&cal, &h, start, d(2026, 7, 31)), 16);
        // Before the start: nothing yet.
        assert_eq!(hours_until(&cal, &h, start, d(2026, 7, 1)), 0);
    }

    #[test]
    fn fraction_is_zero_when_total_is_zero() {
        assert_eq!(progress_fraction(0, 0), 0.0);
        assert_eq!(progress_fraction(5, 0), 0.0);
    }

    #[test]
    fn fraction_is_done_over_total() {
        assert_eq!(progress_fraction(0, 200), 0.0);
        assert_eq!(progress_fraction(50, 200), 0.25);
        assert_eq!(progress_fraction(200, 200), 1.0);
    }

    #[test]
    fn fraction_never_goes_past_one() {
        assert_eq!(progress_fraction(250, 200), 1.0);
    }
}
