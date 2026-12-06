//! Inline notices above the summary.

use dioxus::prelude::*;

use crate::ui::primitives::{Banner, IconName};
use crate::ui::theme::Tone;

/// "Numbers include your 2 ODs and 1 absent not posted yet."; `None` when
/// the student's marks change nothing.
pub fn marks_note(od: u32, absent: u32) -> Option<String> {
    let plural = |n: u32, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let parts: Vec<String> = [
        (od > 0).then(|| plural(od, "OD", "ODs")),
        (absent > 0).then(|| plural(absent, "absent", "absents") + " not posted yet"),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| format!("Numbers include your {}.", parts.join(" and ")))
}

// TODO(attendance): session-expired sign-in banner.
/// Warning shown above cached data when the last refresh failed, and a note
/// when the numbers include the student's own marks (never changed silently).
#[component]
pub fn AttendanceBanners(
    stale_since: Option<String>,
    on_retry: EventHandler<()>,
    #[props(default)] od_marks: u32,
    #[props(default)] absent_marks: u32,
) -> Element {
    rsx! {
        if let Some(when) = stale_since {
            Banner {
                tone: Tone::Warning,
                icon: IconName::Alert,
                message: format!("Couldn't refresh. Showing data from {when}."),
                action_label: "Retry",
                on_action: move |()| on_retry.call(()),
            }
        }
        if let Some(message) = marks_note(od_marks, absent_marks) {
            Banner { tone: Tone::Info, icon: IconName::Info, message }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_note_reads_naturally() {
        assert_eq!(marks_note(0, 0), None);
        assert_eq!(
            marks_note(1, 0).as_deref(),
            Some("Numbers include your 1 OD.")
        );
        assert_eq!(
            marks_note(2, 1).as_deref(),
            Some("Numbers include your 2 ODs and 1 absent not posted yet.")
        );
        assert_eq!(
            marks_note(0, 3).as_deref(),
            Some("Numbers include your 3 absents not posted yet.")
        );
    }
}
