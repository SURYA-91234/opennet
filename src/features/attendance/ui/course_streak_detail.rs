//! Streak detail for one course.

use dioxus::prelude::*;

use super::course_row::hours;
use super::day_card::day_label;
use crate::features::attendance::streaks::model::{CourseStreak, StreakStatus};
use crate::ui::patterns::{KeyValue, KeyValueList, StatGrid, StatItem};
use crate::ui::primitives::{Button, ButtonVariant, IconName, Sheet, Stack, Text, TextVariant};
use crate::ui::theme::{Space, Tone};

/// Words and colour for a streak status.
pub fn status_label(status: StreakStatus) -> (&'static str, Tone) {
    match status {
        StreakStatus::Active => ("Going strong", Tone::Success),
        StreakStatus::AtRisk => ("Just started", Tone::Warning),
        StreakStatus::Broken => ("Broken: last class missed", Tone::Danger),
    }
}

/// Short pill for the course row: "6 h streak". None when the course has no
/// classes in the hour-wise data yet, or the streak is broken (no nagging).
pub fn streak_badge(streak: &CourseStreak) -> Option<(String, Tone)> {
    if streak.last_class.is_none() || streak.current == 0 {
        return None;
    }
    let (_, tone) = status_label(streak.status);
    Some((format!("{} h streak", streak.current), tone))
}

/// Sheet: current / longest streak, status, last class date, present/absent totals.
/// `present` / `absent` are the course's numbers shown in the course-wise list.
/// `on_absent_dates` adds an "Absent dates" button that opens that sheet.
#[component]
pub fn CourseStreakDetail(
    streak: CourseStreak,
    course_name: String,
    present: u32,
    absent: u32,
    on_close: EventHandler<()>,
    on_absent_dates: Option<EventHandler<()>>,
) -> Element {
    let (status, tone) = status_label(streak.status);
    let current_tone = if streak.current == 0 {
        Tone::Danger
    } else {
        tone
    };
    let stats = vec![
        StatItem {
            key: "current",
            value: streak.current.to_string(),
            label: "Current streak".to_string(),
            hint: Some(hours(streak.current)),
            icon: Some(IconName::Award),
            tone: current_tone,
        },
        StatItem {
            key: "longest",
            value: streak.longest.to_string(),
            label: "Longest streak".to_string(),
            hint: Some(hours(streak.longest)),
            icon: None,
            tone: Tone::Neutral,
        },
    ];
    let row = |label: &str, value: String, tone: Tone| KeyValue {
        label: label.to_string(),
        value,
        tone,
        copyable: false,
    };
    let items = vec![
        row("Status", status.to_string(), tone),
        row(
            "Last class",
            streak.last_class.map_or_else(|| "-".to_string(), day_label),
            Tone::Neutral,
        ),
        row("Present", hours(present), Tone::Success),
        row("Absent", hours(absent), Tone::Danger),
    ];
    rsx! {
        Sheet {
            open: true,
            on_close,
            title: course_name,
            footer: on_absent_dates.map(|h| rsx! {
                Button {
                    label: "Absent dates",
                    icon: IconName::Calendar,
                    variant: ButtonVariant::Secondary,
                    full_width: true,
                    onclick: move |_| h.call(()),
                }
            }),
            Stack { gap: Space::Md,
                StatGrid { items: stats, columns: 2 }
                KeyValueList { items }
                Text { variant: TextVariant::Caption,
                    "Streaks count class hours in a row you attended, newest last. An OD counts as attended."
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::attendance::model::LocalDate;

    fn streak(current: u32, status: StreakStatus, has_class: bool) -> CourseStreak {
        CourseStreak {
            course_code: "CSE101".into(),
            current,
            longest: current,
            last_class: has_class.then_some(LocalDate {
                year: 2026,
                month: 9,
                day: 1,
            }),
            status,
        }
    }

    #[test]
    fn badge_only_for_a_running_streak() {
        assert_eq!(
            streak_badge(&streak(6, StreakStatus::Active, true)),
            Some(("6 h streak".to_string(), Tone::Success))
        );
        assert_eq!(
            streak_badge(&streak(1, StreakStatus::AtRisk, true)),
            Some(("1 h streak".to_string(), Tone::Warning))
        );
        assert_eq!(streak_badge(&streak(0, StreakStatus::Broken, true)), None);
        assert_eq!(streak_badge(&streak(0, StreakStatus::Broken, false)), None);
    }

    #[test]
    fn status_words() {
        assert_eq!(status_label(StreakStatus::Active).1, Tone::Success);
        assert_eq!(status_label(StreakStatus::Broken).1, Tone::Danger);
    }
}
