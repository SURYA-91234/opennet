//! Small status label (pill shape). Covers both "badge" and "pill" roles.

use super::icon::IconName;
use crate::ui::theme::Tone;
use dioxus::prelude::*;

/// Background of a non-solid badge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BadgeFill {
    /// Transparent with a 1px outline in the tone colour.
    #[default]
    Outline,
    /// Light sage fill (`surface-alt`), no outline: quiet states.
    Soft,
}

/// Inline tinted pill.
/// - `label`: text.
/// - `tone`: colour role (tinted background + solid text in that role).
/// - `icon`: optional leading icon.
/// - `solid`: filled background with `on-*` text instead of tinted.
/// - `fill`: background when not solid (outline or soft sage).
#[component]
pub fn Badge(
    label: String,
    #[props(default)] tone: Tone,
    icon: Option<IconName>,
    #[props(default)] solid: bool,
    #[props(default)] fill: BadgeFill,
) -> Element {
    let mut class = format!("ui-badge ui-badge--{}", tone.class());
    if solid {
        class.push_str(" ui-badge--solid");
    } else {
        match fill {
            BadgeFill::Outline => {}
            BadgeFill::Soft => class.push_str(" ui-badge--soft"),
        }
    }
    rsx! {
        span { class, style: "--t:{tone.var()}",
            if let Some(name) = icon {
                super::icon::Icon { name, size: 14 }
            }
            "{label}"
        }
    }
}

pub(crate) const CSS: &str = ".ui-badge{display:inline-flex;align-items:center;gap:var(--space-xs);height:28px;padding:0 var(--space-md);border-radius:var(--radius-full);border:1px solid var(--t);color:var(--t);font-size:var(--fs-sm);font-weight:600;line-height:1;white-space:nowrap}.ui-badge--neutral{--t:var(--c-text-secondary)}.ui-badge--solid{background:var(--t);color:var(--c-bg)}.ui-badge--soft{background:var(--c-surface-alt);border-color:transparent}";
