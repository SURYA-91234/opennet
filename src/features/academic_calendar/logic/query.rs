//! Consumer API: the single source of truth for day order, holidays and
//! semester bounds. Every function is pure over an `AcademicCalendar`.

use crate::features::academic_calendar::model::{
    AcademicCalendar, CalendarDay, CalendarEvent, DayEntry, DayKind, DayOrder, LocalDate,
    NoClassReason, Semester, SemesterBounds, Weekday,
};
use crate::features::timetable::logic::weekday_of;

/// Row for `date`, if the calendar has one.
pub fn day_entry(cal: &AcademicCalendar, date: LocalDate) -> Option<&DayEntry> {
    // `days` is a BTreeMap keyed by date: a direct lookup, no scanning.
    cal.days.get(&date)
}

/// Calendar-only day order (no user overrides; timetable layers those on
/// top). Instructional -> `Follows(follows or own weekday)`; holiday /
/// no-classes -> `NoClasses(..)` with the row's label; no row ->
/// Sunday = `NoClasses(Sunday)`, otherwise `Unknown`.
pub fn day_order_for(cal: &AcademicCalendar, date: LocalDate) -> DayOrder {
    let weekday = weekday_of(date);
    let Some(entry) = day_entry(cal, date) else {
        // No row = outside the published calendar: unknown, never a holiday.
        return match weekday {
            Weekday::Sun => DayOrder::NoClasses(NoClassReason::Sunday),
            _ => DayOrder::Unknown,
        };
    };
    let label = entry.label.clone().unwrap_or_default();
    match entry.kind {
        DayKind::Instructional => DayOrder::Follows(entry.follows.unwrap_or(weekday)),
        DayKind::Holiday => DayOrder::NoClasses(NoClassReason::Holiday(label)),
        // The published calendar labels CIA days "CIA I" / "CIA II" / "CIA III".
        DayKind::NoClasses if label.trim().to_uppercase().starts_with("CIA") => {
            DayOrder::NoClasses(NoClassReason::Exams(label))
        }
        DayKind::NoClasses if weekday == Weekday::Sun => DayOrder::NoClasses(NoClassReason::Sunday),
        // Fests, blank days, gaps between semesters ("" when unlabelled).
        DayKind::NoClasses => DayOrder::NoClasses(NoClassReason::Event(label)),
    }
}

/// True when the date is a published holiday (not Sunday, not unknown).
pub fn is_holiday(cal: &AcademicCalendar, date: LocalDate) -> bool {
    todo!()
}

/// True when classes are published to run on `date`.
pub fn is_instructional(cal: &AcademicCalendar, date: LocalDate) -> bool {
    todo!()
}

/// Semester whose instruction window contains `date`; between
/// semesters, the next one to start (so "semester starts in N days" works).
pub fn semester_for(cal: &AcademicCalendar, date: LocalDate) -> Option<&Semester> {
    // Semesters are sorted by start and don't overlap (checked by parse::bundle),
    // so the first one that hasn't ended yet is either the current one or,
    // between semesters, the next to start.
    cal.semesters.iter().find(|s| date <= s.instruction.end)
}

/// Instruction bounds of `semester_for(date)`. Replaces the inferred
/// `bunk_planner::logic::semester_bounds`.
pub fn semester_bounds(cal: &AcademicCalendar, date: LocalDate) -> Option<SemesterBounds> {
    semester_for(cal, date).map(|s| s.instruction)
}

/// Day orders for every date in [from, to] as timetable `CalendarDay`s
/// (dates without a row are omitted, so callers keep their own default).
pub fn calendar_days(cal: &AcademicCalendar, from: LocalDate, to: LocalDate) -> Vec<CalendarDay> {
    // `days` is a sorted map, so `range` walks only the dates in the window
    // (no day-by-day loop over empty dates) and they come out in order.
    if from > to {
        return Vec::new();
    }
    cal.days
        .range(from..=to)
        .map(|(&date, _)| CalendarDay {
            date,
            order: day_order_for(cal, date),
        })
        .collect()
}

/// Instructional days in [from, to] (inclusive).
pub fn working_days_between(cal: &AcademicCalendar, from: LocalDate, to: LocalDate) -> u16 {
    todo!()
}

/// Events covering `date` (multi-day windows included), sorted.
pub fn events_on(cal: &AcademicCalendar, date: LocalDate) -> Vec<&CalendarEvent> {
    todo!()
}

/// Events overlapping [from, to], sorted by start date.
pub fn events_between(
    cal: &AcademicCalendar,
    from: LocalDate,
    to: LocalDate,
) -> Vec<&CalendarEvent> {
    todo!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::academic_calendar::model::{
        CalendarTrack, Campus, DayKind, Revision, Term, TrackId, Weekday,
    };
    use std::collections::BTreeMap;

    pub fn d(year: i32, month: u8, day: u8) -> LocalDate {
        LocalDate { year, month, day }
    }

    fn row(
        date: LocalDate,
        kind: DayKind,
        follows: Option<Weekday>,
        label: Option<&str>,
    ) -> DayEntry {
        DayEntry {
            date,
            kind,
            follows,
            instructional_day_no: None,
            label: label.map(Into::into),
        }
    }

    /// A small B.Tech-like calendar (dates from the real 2026-27 one):
    /// Fri 7 Aug instructional, Sat 8 Aug follows Wed, Mon 10 Aug "CIA I",
    /// Sat 15 Aug "Independence Day", Wed 2 Sep a fest; odd sem 9 Jul–28 Oct,
    /// even sem 4 Jan–23 Apr.
    pub fn sample() -> AcademicCalendar {
        let days = [
            row(d(2026, 8, 7), DayKind::Instructional, None, None),
            row(
                d(2026, 8, 8),
                DayKind::Instructional,
                Some(Weekday::Wed),
                None,
            ),
            row(d(2026, 8, 10), DayKind::NoClasses, None, Some("CIA I")),
            row(
                d(2026, 8, 15),
                DayKind::Holiday,
                None,
                Some("Independence Day"),
            ),
            row(d(2026, 9, 2), DayKind::NoClasses, None, Some("Kuruksastra")),
            row(d(2026, 9, 5), DayKind::NoClasses, None, None),
        ];
        let sem = |term, start, end| Semester {
            academic_year: "2026-27".into(),
            term,
            instruction: SemesterBounds { start, end },
        };
        AcademicCalendar {
            track: CalendarTrack {
                id: TrackId("btech".into()),
                campus: Campus::Thanjavur,
                label: "B.Tech".into(),
                audience: "Engineering & Technology".into(),
                first_year: false,
                sort_order: 10,
            },
            revision: Revision("r1".into()),
            fetched_at: 0,
            days: days
                .into_iter()
                .map(|r| (r.date, r))
                .collect::<BTreeMap<_, _>>(),
            events: vec![],
            semesters: vec![
                sem(Term::Odd, d(2026, 7, 9), d(2026, 10, 28)),
                sem(Term::Even, d(2027, 1, 4), d(2027, 4, 23)),
            ],
        }
    }

    #[test]
    fn day_entry_finds_a_published_date() {
        let cal = sample();
        let e = day_entry(&cal, d(2026, 8, 10)).unwrap();
        assert_eq!(e.kind, DayKind::NoClasses);
        assert_eq!(e.label.as_deref(), Some("CIA I"));
    }

    #[test]
    fn instructional_day_follows_its_own_weekday() {
        // Fri 7 Aug 2026.
        assert_eq!(
            day_order_for(&sample(), d(2026, 8, 7)),
            DayOrder::Follows(Weekday::Fri)
        );
    }

    #[test]
    fn working_saturday_follows_the_published_weekday() {
        assert_eq!(
            day_order_for(&sample(), d(2026, 8, 8)),
            DayOrder::Follows(Weekday::Wed)
        );
    }

    #[test]
    fn holiday_and_cia_and_fest_keep_their_labels() {
        let cal = sample();
        assert_eq!(
            day_order_for(&cal, d(2026, 8, 15)),
            DayOrder::NoClasses(NoClassReason::Holiday("Independence Day".into()))
        );
        assert_eq!(
            day_order_for(&cal, d(2026, 8, 10)),
            DayOrder::NoClasses(NoClassReason::Exams("CIA I".into()))
        );
        assert_eq!(
            day_order_for(&cal, d(2026, 9, 2)),
            DayOrder::NoClasses(NoClassReason::Event("Kuruksastra".into()))
        );
        // A blank published day (Sat 5 Sep) has no classes, with no name.
        assert_eq!(
            day_order_for(&cal, d(2026, 9, 5)),
            DayOrder::NoClasses(NoClassReason::Event(String::new()))
        );
    }

    #[test]
    fn unpublished_dates_are_unknown_except_sundays() {
        let cal = sample();
        // Sun 3 Jan 2027 and Sat 2 Jan 2027 have no rows.
        assert_eq!(
            day_order_for(&cal, d(2027, 1, 3)),
            DayOrder::NoClasses(NoClassReason::Sunday)
        );
        assert_eq!(day_order_for(&cal, d(2027, 1, 2)), DayOrder::Unknown);
    }

    #[test]
    fn semester_for_inside_between_and_after() {
        let cal = sample();
        let term = |date| semester_for(&cal, date).map(|s| s.term);
        // Inside the odd semester, including both edges.
        assert_eq!(term(d(2026, 7, 9)), Some(Term::Odd));
        assert_eq!(term(d(2026, 10, 28)), Some(Term::Odd));
        // Between semesters (today, 4 Dec 2026): the next one.
        assert_eq!(term(d(2026, 12, 4)), Some(Term::Even));
        // Before the first semester: the first one.
        assert_eq!(term(d(2026, 6, 1)), Some(Term::Odd));
        // After the last published semester: nothing.
        assert_eq!(term(d(2027, 5, 1)), None);
    }

    #[test]
    fn semester_bounds_are_the_published_instruction_dates() {
        let cal = sample();
        assert_eq!(
            semester_bounds(&cal, d(2026, 8, 10)),
            Some(SemesterBounds {
                start: d(2026, 7, 9),
                end: d(2026, 10, 28)
            })
        );
        assert_eq!(
            semester_bounds(&cal, d(2026, 12, 4)),
            Some(SemesterBounds {
                start: d(2027, 1, 4),
                end: d(2027, 4, 23)
            })
        );
        assert_eq!(semester_bounds(&cal, d(2027, 6, 1)), None);
    }

    #[test]
    fn calendar_days_lists_published_dates_in_order() {
        let cal = sample();
        let all: Vec<LocalDate> = cal.days.keys().copied().collect();
        let (first, last) = (all[0], *all.last().unwrap());
        let got = calendar_days(&cal, first, last);
        assert_eq!(got.iter().map(|c| c.date).collect::<Vec<_>>(), all);
        for c in &got {
            assert_eq!(c.order, day_order_for(&cal, c.date));
        }
        // A one-day window, and an empty / reversed one.
        assert_eq!(calendar_days(&cal, first, first).len(), 1);
        assert!(first < last && calendar_days(&cal, last, first).is_empty());
        assert!(calendar_days(&cal, d(2030, 1, 1), d(2030, 2, 1)).is_empty());
    }

    #[test]
    fn day_entry_is_none_for_an_unpublished_date() {
        assert!(day_entry(&sample(), d(2030, 1, 1)).is_none());
    }
}
