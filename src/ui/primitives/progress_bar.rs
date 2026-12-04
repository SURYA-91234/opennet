//! Horizontal progress/percentage bar.

use crate::ui::theme::Tone;
use dioxus::prelude::*;

/// Tick on the track.
#[derive(Clone, Debug, PartialEq)]
pub struct BarMarker {
    /// Position 0..=100.
    pub at: f32,
    pub label: Option<String>,
    /// Short text always shown under the tick (e.g. "CIA 1"); `label` stays
    /// the tap/hover tooltip.
    pub caption: Option<String>,
}

/// Linear bar.
/// - `value`: 0.0..=100.0 (clamped).
/// - `tone`: fill colour role (default Primary).
/// - `markers`: ticks at 0..=100 (e.g. 75% rule, CIA dates on a semester bar);
///   a marker with `label` shows it on tap.
/// - `label`: accessible label (rendered as `aria-label`).
#[component]
pub fn ProgressBar(
    value: f32,
    #[props(default = Tone::Primary)] tone: Tone,
    #[props(default)] markers: Vec<BarMarker>,
    label: Option<String>,
) -> Element {
    let v = value.clamp(0.0, 100.0);
    let class = if markers.iter().any(|m| m.caption.is_some()) {
        "ui-bar ui-bar--captions"
    } else {
        "ui-bar"
    };
    rsx! {
        div {
            class,
            style: "--t:{tone.var()}",
            role: "progressbar",
            "aria-label": label.clone(),
            "aria-valuemin": "0",
            "aria-valuemax": "100",
            "aria-valuenow": "{v}",
            div { class: "ui-bar__fill", style: "width:{v}%" }
            for m in markers.iter() {
                span {
                    class: "ui-bar__marker",
                    style: "left:{m.at.clamp(0.0, 100.0)}%",
                    title: m.label.clone(),
                }
                if let Some(text) = &m.caption {
                    span {
                        // Captions at the ends stay inside the bar's width.
                        class: if m.at < 8.0 {
                            "ui-bar__caption ui-bar__caption--start"
                        } else if m.at > 92.0 {
                            "ui-bar__caption ui-bar__caption--end"
                        } else {
                            "ui-bar__caption"
                        },
                        style: "left:{m.at.clamp(0.0, 100.0)}%",
                        "{text}"
                    }
                }
            }
        }
    }
}

pub(crate) const CSS: &str = ".ui-bar{position:relative;height:12px;border-radius:var(--radius-full);background:var(--c-surface-alt)}.ui-bar__fill{height:100%;border-radius:var(--radius-full);background:var(--t);transition:width 300ms ease}.ui-bar__marker{position:absolute;top:-2px;bottom:-2px;width:2px;margin-left:-1px;border-radius:1px;background:var(--c-text-muted)}.ui-bar--captions{margin-bottom:22px}.ui-bar__caption{position:absolute;top:18px;transform:translateX(-50%);font-size:var(--fs-xs);font-weight:600;color:var(--c-text-secondary);white-space:nowrap;pointer-events:none}.ui-bar__caption--start{transform:none}.ui-bar__caption--end{transform:translateX(-100%)}";
