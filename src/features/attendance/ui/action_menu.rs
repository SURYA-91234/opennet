//! Floating action menu for the hour-wise view.

use dioxus::prelude::*;

use crate::features::attendance::model::EditMode;
use crate::ui::patterns::{ActionMenu as MenuSheet, MenuItem};
use crate::ui::primitives::{Fab, IconName};

/// The sheet's entries for the current "include my marks" setting.
pub fn menu_items(include: bool) -> Vec<MenuItem> {
    let item = |key, label: &str, icon| MenuItem {
        key,
        label: label.into(),
        icon: Some(icon),
        checked: None,
        destructive: false,
        disabled: false,
    };
    vec![
        item("od", "Mark OD", IconName::Award),
        item("absent", "Mark absent (not posted yet)", IconName::Alert),
        MenuItem {
            checked: Some(include),
            ..item(
                "include",
                "Include my marks in the numbers",
                IconName::Chart,
            )
        },
    ]
}

/// Items: Mark OD, Mark absent, Include my overrides (preview toggle).
/// ("Absent only" is the pill filter above the list.) Active edit mode
/// shows a persistent "Done" pill instead of the + button.
#[component]
pub fn ActionMenu(
    mode: EditMode,
    include: bool,
    on_mode: EventHandler<EditMode>,
    on_include: EventHandler<bool>,
) -> Element {
    let mut open = use_signal(|| false);
    if mode != EditMode::View {
        return rsx! {
            Fab {
                icon: IconName::Check,
                label: "Done",
                extended: true,
                onclick: move |_| on_mode.call(EditMode::View),
            }
        };
    }
    rsx! {
        Fab {
            icon: IconName::Plus,
            label: "Mark OD or absent",
            onclick: move |_| open.set(true),
        }
        MenuSheet {
            open: open(),
            on_close: move |()| open.set(false),
            title: "Your marks",
            items: menu_items(include),
            onselect: move |key: &'static str| match key {
                "od" => on_mode.call(EditMode::MarkOd),
                "absent" => on_mode.call(EditMode::MarkAbsent),
                "include" => on_include.call(!include),
                _ => {}
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn include_is_a_switch_the_rest_are_actions() {
        let items = menu_items(true);
        let keys: Vec<_> = items.iter().map(|i| i.key).collect();
        assert_eq!(keys, ["od", "absent", "include"]);
        assert_eq!(items[2].checked, Some(true));
        assert_eq!(menu_items(false)[2].checked, Some(false));
        assert!(items[..2].iter().all(|i| i.checked.is_none()));
    }
}
