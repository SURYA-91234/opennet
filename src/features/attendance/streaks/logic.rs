//! Pure streak math over the merged hour grid (effective statuses; OD counts as present).

use super::model::{CourseStreak, StreakStatus};
use crate::features::attendance::logic::normalize_course_code;
use crate::features::attendance::model::{DayRecord, HourStatus, LocalDate};

/// Chronological (oldest -> newest) effective statuses of one course's
/// scheduled hours; NotScheduled hours skipped.
pub fn course_sequence(days: &[DayRecord], course_code: &str) -> Vec<HourStatus> {
    let code = normalize_course_code(course_code);
    // The grid comes newest first; sort a list of references so the days
    // themselves are not copied.
    let mut ordered: Vec<&DayRecord> = days.iter().collect();
    ordered.sort_by_key(|d| d.date);
    ordered
        .into_iter()
        .flat_map(|d| d.hours.iter())
        .filter(|h| h.effective != HourStatus::NotScheduled)
        .filter(|h| {
            h.course_code
                .as_deref()
                .is_some_and(|c| normalize_course_code(c) == code)
        })
        .map(|h| h.effective)
        .collect()
}

/// Run of Present at the END of the sequence.
pub fn current_streak(seq: &[HourStatus]) -> u32 {
    let run = seq
        .iter()
        .rev()
        .take_while(|s| **s == HourStatus::Present)
        .count();
    u32::try_from(run).unwrap_or(u32::MAX)
}

/// Longest run of Present anywhere in the sequence.
pub fn longest_streak(seq: &[HourStatus]) -> u32 {
    let mut best = 0u32;
    let mut run = 0u32;
    for s in seq {
        if *s == HourStatus::Present {
            run = run.saturating_add(1);
            best = best.max(run);
        } else {
            run = 0;
        }
    }
    best
}

/// Status from the current streak: 0 -> Broken, 1 -> AtRisk, >=2 -> Active.
pub fn streak_status(current: u32) -> StreakStatus {
    match current {
        0 => StreakStatus::Broken,
        1 => StreakStatus::AtRisk,
        _ => StreakStatus::Active,
    }
}

/// Streaks for every course code in the grid.
pub fn all_streaks(days: &[DayRecord], course_codes: &[String]) -> Vec<CourseStreak> {
    course_codes
        .iter()
        .map(|code| {
            let seq = course_sequence(days, code);
            let current = current_streak(&seq);
            CourseStreak {
                course_code: code.clone(),
                current,
                longest: longest_streak(&seq),
                last_class: last_class(days, code),
                status: streak_status(current),
            }
        })
        .collect()
}

/// Date of the course's latest scheduled (present or absent) hour.
fn last_class(days: &[DayRecord], course_code: &str) -> Option<LocalDate> {
    let code = normalize_course_code(course_code);
    days.iter()
        .filter(|d| {
            d.hours.iter().any(|h| {
                h.effective != HourStatus::NotScheduled
                    && h.course_code
                        .as_deref()
                        .is_some_and(|c| normalize_course_code(c) == code)
            })
        })
        .map(|d| d.date)
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::attendance::model::{HourCell, HourOverride, PlannedSlot};
    use crate::features::timetable::model::PeriodNo;
    use HourStatus::{Absent as A, NotScheduled as N, Present as P};

    fn date(day: u8) -> LocalDate {
        LocalDate {
            year: 2026,
            month: 9,
            day,
        }
    }

    /// One hour: (effective status, course code).
    fn cell(period: u8, status: HourStatus, code: Option<&str>) -> HourCell {
        HourCell {
            period: PeriodNo(period),
            raw: status,
            effective: status,
            override_kind: HourOverride::None,
            course_code: code.map(str::to_string),
            course_name: None,
            time_label: None,
            planned: PlannedSlot::Unknown,
        }
    }

    fn day(d: u8, hours: &[(HourStatus, Option<&str>)]) -> DayRecord {
        DayRecord {
            date: date(d),
            follows: None,
            hours: hours
                .iter()
                .enumerate()
                .map(|(i, (s, c))| cell(u8::try_from(i + 1).unwrap_or(0), *s, *c))
                .collect(),
        }
    }

    #[test]
    fn sequence_is_oldest_first_and_skips_other_courses_and_empty_hours() {
        // Newest first, the way the grid arrives.
        let days = vec![
            day(3, &[(A, Some("CSE101")), (P, Some("MAT201"))]),
            day(2, &[(N, Some("CSE101")), (P, None)]),
            day(1, &[(P, Some("CSE101")), (P, Some("cse 101-A"))]),
        ];
        assert_eq!(course_sequence(&days, "CSE101"), vec![P, P, A]);
        assert_eq!(course_sequence(&days, "MAT201"), vec![P]);
        assert!(course_sequence(&days, "PHY999").is_empty());
        assert!(course_sequence(&[], "CSE101").is_empty());
    }

    #[test]
    fn current_counts_presents_at_the_end_only() {
        assert_eq!(current_streak(&[]), 0);
        assert_eq!(current_streak(&[P, P, A]), 0);
        assert_eq!(current_streak(&[P, A, P, P]), 2);
        assert_eq!(current_streak(&[P, P, P]), 3);
    }

    #[test]
    fn longest_finds_the_best_run_anywhere() {
        assert_eq!(longest_streak(&[]), 0);
        assert_eq!(longest_streak(&[A, A]), 0);
        assert_eq!(longest_streak(&[P, P, P, A, P]), 3);
        assert_eq!(longest_streak(&[P, A, P, P, P, P]), 4);
    }

    #[test]
    fn status_follows_the_current_streak() {
        assert_eq!(streak_status(0), StreakStatus::Broken);
        assert_eq!(streak_status(1), StreakStatus::AtRisk);
        assert_eq!(streak_status(2), StreakStatus::Active);
        assert_eq!(streak_status(40), StreakStatus::Active);
    }

    #[test]
    fn all_streaks_covers_every_course_even_without_hours() {
        let days = vec![
            day(4, &[(P, Some("CSE101")), (P, Some("CSE101"))]),
            day(3, &[(A, Some("MAT201")), (N, Some("CSE101"))]),
            day(2, &[(P, Some("CSE101")), (P, Some("MAT201"))]),
        ];
        let codes = ["CSE101", "MAT201", "PHY999"].map(String::from);
        let s = all_streaks(&days, &codes);
        assert_eq!(s.len(), 3);
        assert_eq!((s[0].current, s[0].longest), (3, 3));
        assert_eq!(s[0].status, StreakStatus::Active);
        assert_eq!(s[0].last_class, Some(date(4)));
        assert_eq!((s[1].current, s[1].longest), (0, 1));
        assert_eq!(s[1].status, StreakStatus::Broken);
        assert_eq!(s[1].last_class, Some(date(3)));
        assert_eq!((s[2].current, s[2].longest, s[2].last_class), (0, 0, None));
        assert_eq!(s[2].status, StreakStatus::Broken);
    }

    #[test]
    fn od_counts_as_present() {
        // An OD makes the hour's effective status Present.
        let mut d = day(5, &[(A, Some("CSE101"))]);
        d.hours[0].effective = P;
        d.hours[0].override_kind = HourOverride::Od;
        let s = all_streaks(&[d, day(4, &[(P, Some("CSE101"))])], &["CSE101".into()]);
        assert_eq!(s[0].current, 2);
    }
}
