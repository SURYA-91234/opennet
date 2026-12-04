//! Pure bunk-planner math. Inputs: calendar day orders (timetable model),
//! timetable entries already run through the timetable pipeline (lab
//! preferences + slot overrides applied), and `today`. No IO, no clock.

use super::model::{
    CalendarDay, CourseBunkPlan, DailyHours, ExamKind, LabDayPreference, OverallBunkPlan, RawEntry,
    RotationGroup, SemesterBounds, WeeklyPeriods, WorkingDayCorrection, WorkingDays,
};
use crate::features::attendance::model::{
    AttendanceRecord, LocalDate, PerWeekday, Target, Weekday,
};

/// Parses an exam label ("CIA I", "CIA - II", "Model Exam III", "End Semester") exactly,
/// matching whole roman numerals (no substring tricks).
pub fn exam_kind(label: &str) -> ExamKind {
    // Split into whole words: "CIA - II" -> ["CIA", "II"], "End-Semester" -> ["END", "SEMESTER"].
    let words: Vec<String> = label
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_uppercase)
        .collect();
    let has = |w: &str| words.iter().any(|x| x == w);
    if has("END") && words.iter().any(|x| x.starts_with("SEM")) {
        return ExamKind::EndSemester;
    }
    if !(has("CIA") || has("MODEL") || has("EXAM")) {
        return ExamKind::Other;
    }
    // The number must be its own word: "III" is CIA 3, never CIA 1 + "II".
    match words.last().map(String::as_str) {
        Some("I" | "1") => ExamKind::Cia1,
        Some("II" | "2") => ExamKind::Cia2,
        Some("III" | "3") => ExamKind::Cia3,
        _ => ExamKind::Other,
    }
}

/// Bounds of the semester containing `today`: the run of instructional days
/// around `today`, split from the neighbouring semester at the exam/vacation
/// gap after CIA III / end-sem. No hard-coded month cutoffs.
pub fn semester_bounds(calendar: &[CalendarDay], today: LocalDate) -> Option<SemesterBounds> {
    todo!()
}

/// Instructional days per weekday in [from, to]; Saturdays credited to the
/// weekday they follow; holidays / exams / Unknown skipped.
pub fn count_working_days(calendar: &[CalendarDay], from: LocalDate, to: LocalDate) -> WorkingDays {
    todo!()
}

/// weekdays + saturdays_following + correction, clamped at 0 per weekday.
pub fn effective_days(days: &WorkingDays, correction: &WorkingDayCorrection) -> PerWeekday<u32> {
    todo!()
}

/// Distinct periods with a class per weekday (default daily hours).
pub fn daily_hours_from_entries(entries: &[RawEntry]) -> DailyHours {
    use std::collections::BTreeSet;
    // A set per weekday, so two batches sharing a period count it once.
    let mut periods: [BTreeSet<u8>; 5] = Default::default();
    for e in entries.iter().filter(|e| !e.subject_raw.trim().is_empty()) {
        let slot = match e.day {
            Weekday::Mon => 0,
            Weekday::Tue => 1,
            Weekday::Wed => 2,
            Weekday::Thu => 3,
            Weekday::Fri => 4,
            // Saturdays run a weekday's order (credited via the calendar).
            Weekday::Sat | Weekday::Sun => continue,
        };
        periods[slot].insert(e.period.0);
    }
    let n = |i: usize| periods[i].len() as u32;
    PerWeekday {
        mon: n(0),
        tue: n(1),
        wed: n(2),
        thu: n(3),
        fri: n(4),
    }
}

/// Σ_d days[d] * hours[d].
pub fn semester_hours(days: &PerWeekday<u32>, hours: &DailyHours) -> u32 {
    todo!()
}

/// Hours that may be missed over the semester: total - ceil(total * t / 100).
pub fn max_bunkable(total: u32, target: Target) -> u32 {
    todo!()
}

/// Overall plan. `hours_left` = semester_hours(remaining days after today).
/// projected_if_attend_all = (present + left) / (present + absent + left);
/// projected_if_use_all    = (present + left - min(remaining, left)) / (present + absent + left).
pub fn overall_plan(
    semester_hours: u32,
    present: u32,
    absent: u32,
    hours_left: u32,
    target: Target,
) -> OverallBunkPlan {
    todo!()
}

/// Union-find over (day, period) slots that hold more than one course.
pub fn detect_rotation_groups(entries: &[RawEntry]) -> Vec<RotationGroup> {
    todo!()
}

/// Weekly periods per course, excluding rotation slots.
pub fn weekly_periods(entries: &[RawEntry], rotation: &[RotationGroup]) -> Vec<WeeklyPeriods> {
    todo!()
}

/// Rotation share for `course`: Σ_groups containing it of
/// (Σ_d group.slots_per_day[d] * days[d]) / group.courses.len(), rounded down once.
pub fn rotation_share(course: &str, rotation: &[RotationGroup], days: &PerWeekday<u32>) -> u32 {
    todo!()
}

/// Σ_d weekly[d] * days[d] + rotation share (budget is applied to this total, not per part).
pub fn course_semester_periods(
    weekly: &PerWeekday<u32>,
    rotation_share: u32,
    days: &PerWeekday<u32>,
) -> u32 {
    todo!()
}

/// Per-course plans for every portal course, matched by normalised code.
/// Missing data yields `gap` instead of a fallback to hours conducted so far.
/// `labs_needing_day` comes from timetable::logic::labs_needing_choice.
pub fn course_plans(
    courses: &[AttendanceRecord],
    entries: &[RawEntry],
    labs_needing_day: &[(String, Vec<Weekday>)],
    days: &PerWeekday<u32>,
    target: Target,
) -> Vec<CourseBunkPlan> {
    todo!()
}

/// True when a saved preference points at a day the lab never runs (stale after a timetable change).
pub fn is_stale_lab_preference(pref: &LabDayPreference, entries: &[RawEntry]) -> bool {
    todo!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exam_kind_reads_the_published_cia_labels() {
        // Exact labels from the 2026-27 calendar.
        assert_eq!(exam_kind("CIA I"), ExamKind::Cia1);
        assert_eq!(exam_kind("CIA II"), ExamKind::Cia2);
        assert_eq!(exam_kind("CIA III"), ExamKind::Cia3);
    }

    #[test]
    fn exam_kind_accepts_other_spellings() {
        assert_eq!(exam_kind("CIA - II"), ExamKind::Cia2);
        assert_eq!(exam_kind("cia-3"), ExamKind::Cia3);
        assert_eq!(exam_kind("Model Exam III"), ExamKind::Cia3);
        assert_eq!(exam_kind("End Semester"), ExamKind::EndSemester);
        assert_eq!(exam_kind("End-Sem Exams"), ExamKind::EndSemester);
    }

    fn entry(day: Weekday, period: u8, subject: &str) -> RawEntry {
        RawEntry {
            day,
            period: crate::features::attendance::model::PeriodNo(period),
            subject_raw: subject.into(),
            room: None,
            faculty: None,
        }
    }

    #[test]
    fn daily_hours_counts_distinct_class_periods() {
        let entries = [
            entry(Weekday::Mon, 1, "CSE301"),
            entry(Weekday::Mon, 2, "CSE302"),
            // Two batches in the same period: still one hour.
            entry(Weekday::Mon, 2, "CSE303"),
            entry(Weekday::Tue, 5, "MAT201"),
            // Blank cells and Saturday rows don't count.
            entry(Weekday::Wed, 3, "  "),
            entry(Weekday::Sat, 1, "CSE301"),
        ];
        let h = daily_hours_from_entries(&entries);
        assert_eq!(
            h,
            PerWeekday {
                mon: 2,
                tue: 1,
                wed: 0,
                thu: 0,
                fri: 0
            }
        );
        assert_eq!(daily_hours_from_entries(&[]), PerWeekday::default());
    }

    #[test]
    fn exam_kind_never_guesses() {
        assert_eq!(exam_kind("CIA"), ExamKind::Other);
        assert_eq!(exam_kind("CIA IV"), ExamKind::Other);
        assert_eq!(exam_kind("Kuruksastra"), ExamKind::Other);
        assert_eq!(exam_kind("CIAIII"), ExamKind::Other);
        assert_eq!(exam_kind(""), ExamKind::Other);
    }
}
