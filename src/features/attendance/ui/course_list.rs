//! Course-wise list.

use dioxus::prelude::*;

use super::course_row::CourseRow;
use crate::features::attendance::logic::normalize_course_code;
use crate::features::attendance::model::{CourseView, Target};
use crate::features::attendance::streaks::model::CourseStreak;
use crate::ui::primitives::{Card, Stack};
use crate::ui::theme::Space;

// TODO(attendance): sort by standing (Below first) once the design asks for it.
/// One `CourseRow` per course, in portal order. `streaks` are matched to rows
/// by normalised course code; `on_select` gets the tapped row's course code.
#[component]
pub fn CourseList(
    courses: Vec<CourseView>,
    target: Target,
    #[props(default)] streaks: Vec<CourseStreak>,
    on_select: Option<EventHandler<String>>,
) -> Element {
    rsx! {
        Card {
            Stack { gap: Space::Lg,
                for c in courses.iter() {
                    {
                        let code = c.record.course_code.clone();
                        let key = normalize_course_code(&code);
                        let streak = streaks
                            .iter()
                            .find(|s| normalize_course_code(&s.course_code) == key)
                            .cloned();
                        rsx! {
                            CourseRow {
                                key: "{code}",
                                course: c.clone(),
                                target,
                                streak,
                                on_open: on_select.map(|h| {
                                    EventHandler::new(move |()| h.call(code.clone()))
                                }),
                            }
                        }
                    }
                }
            }
        }
    }
}
