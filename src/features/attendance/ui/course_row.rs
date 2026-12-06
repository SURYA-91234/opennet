//! One course row.

use dioxus::prelude::*;

use super::course_streak_detail::streak_badge;
use crate::features::attendance::logic;
use crate::features::attendance::model::{CourseView, Standing, Target};
use crate::features::attendance::streaks::model::CourseStreak;
use crate::ui::primitives::{
    Align, Axis, Badge, BadgeFill, IconName, ProgressBar, Stack, Text, TextVariant,
};
use crate::ui::theme::{Space, Tone};

/// Traffic-light tone of a present/total pair (see `logic::standing`).
pub fn standing_tone(present: u32, total: u32, target: Target) -> Tone {
    match logic::standing(present, total, target) {
        Standing::Safe => Tone::Success,
        Standing::Caution => Tone::Warning,
        Standing::Below => Tone::Danger,
    }
}

/// "1 hour" / "N hours".
pub fn hours(n: u32) -> String {
    if n == 1 {
        "1 hour".to_string()
    } else {
        format!("{n} hours")
    }
}

/// The line under a course's bar: "can skip N", "attend next N",
/// "target out of reach", or "No classes yet" before any class is posted.
pub fn advice(present: u32, total: u32, target: Target) -> String {
    if total == 0 {
        return "No classes yet".to_string();
    }
    match logic::classes_to_recover(present, total, target) {
        Some(0) => format!(
            "can skip {}",
            logic::bunks_available(present, total, target)
        ),
        Some(n) => format!("attend next {n}"),
        None => "target out of reach".to_string(),
    }
}

// TODO(attendance): expandable detail (semester plan, absent dates).
/// Collapsed row: name + percent, tone-coloured bar, advice ("can skip N"),
/// and a streak pill when the course has a running streak. Tapping the row
/// calls `on_open` (the streak sheet).
#[component]
pub fn CourseRow(
    course: CourseView,
    target: Target,
    streak: Option<CourseStreak>,
    on_open: Option<EventHandler<()>>,
) -> Element {
    let tone = standing_tone(course.present, course.total, target);
    let name = course
        .record
        .course_title
        .clone()
        .unwrap_or_else(|| course.record.course_code.clone());
    let pct = course.percent.unwrap_or(0.0);
    let pct_label = course
        .percent
        .map_or_else(|| "-".to_string(), |p| format!("{}%", p.round()));
    let detail = advice(course.present, course.total, target);
    let badge = streak.as_ref().and_then(streak_badge);
    rsx! {
        div {
            class: if on_open.is_some() { "ui-press" } else { "" },
            style: if on_open.is_some() { "cursor:pointer" } else { "" },
            role: if on_open.is_some() { "button" } else { "" },
            onclick: move |_| {
                if let Some(h) = on_open {
                    h.call(());
                }
            },
            Stack { gap: Space::Xs,
                Stack { axis: Axis::Horizontal, align: Align::Between,
                    Text { variant: TextVariant::Heading, "{name}" }
                    Text { variant: TextVariant::Heading, tone, "{pct_label}" }
                }
                ProgressBar { value: pct, tone, label: name.clone() }
                Stack { axis: Axis::Horizontal, align: Align::Between,
                    Text { variant: TextVariant::Caption, "{detail}" }
                    if let Some((label, badge_tone)) = badge {
                        Badge {
                            label,
                            tone: badge_tone,
                            icon: IconName::Award,
                            fill: BadgeFill::Soft,
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advice_line_has_no_present_over_total() {
        let t = Target(75);
        assert_eq!(advice(0, 0, t), "No classes yet");
        assert_eq!(advice(40, 40, t), "can skip 13");
        assert_eq!(advice(5, 10, t), "attend next 10");
    }
}
