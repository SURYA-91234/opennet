//! Headline card: overall %, present/total, standing, and the one actionable
//! number (bunks available OR classes to recover).

use dioxus::prelude::*;

use super::course_row::{hours, standing_tone};
use super::semester_progress_bar::SemesterProgressBar;
use crate::features::attendance::logic;
use crate::features::attendance::model::{Summary, Target};
use crate::features::attendance::semester_progress::model::SemesterProgress;
use crate::ui::primitives::{Align, Axis};
use crate::ui::primitives::{Badge, Card, ProgressRing, Stack, Text, TextVariant};
use crate::ui::theme::Space;

/// One-line advice for the given totals: how many hours can be skipped, or
/// how many must be attended to get back to target.
pub fn advice(present: u32, total: u32, target: Target) -> String {
    if logic::meets_target(present, total, target) {
        format!(
            "You can skip {}",
            hours(logic::bunks_available(present, total, target))
        )
    } else {
        match logic::classes_to_recover(present, total, target) {
            Some(n) => format!("Attend the next {}", hours(n)),
            None => "Target can't be reached".to_string(),
        }
    }
}

// TODO(attendance): long-press compact/detailed mode (semester progress bar).
/// ProgressRing with overall percent coloured by `Standing`, and the
/// semester timeline under it when the student's calendar is known.
#[component]
pub fn SummaryCard(
    summary: Summary,
    target: Target,
    #[props(default)] semester: Option<SemesterProgress>,
) -> Element {
    let tone = standing_tone(summary.present, summary.total, target);
    let pct = summary.percent.unwrap_or(0.0);
    let badge = if logic::meets_target(summary.present, summary.total, target) {
        format!("Above {}%", target.0)
    } else {
        format!("Below {}%", target.0)
    };
    rsx! {
        Card {
            Stack { gap: Space::Lg,
                Stack { axis: Axis::Horizontal, gap: Space::Lg, align: Align::Center,
                    ProgressRing { value: pct, size: 96, tone }
                    Stack { gap: Space::Xs, align: Align::Start,
                        Text { variant: TextVariant::Heading,
                            "{summary.present} / {summary.total} hours"
                        }
                        Badge { label: badge, tone }
                        Text { variant: TextVariant::Caption,
                            "{advice(summary.present, summary.total, target)}"
                        }
                    }
                }
                if let Some(progress) = semester {
                    SemesterProgressBar { progress }
                }
            }
        }
    }
}
