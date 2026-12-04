//! Sign-in screen. The captcha is solved on-device by sastrakit, so there is
//! no captcha field; see docs/features/auth.md.

use dioxus::prelude::*;

use super::redirect::RedirectTo;
use crate::features::account::use_account;
use crate::features::auth::logic::{can_submit, session_redirect, SIGNING_IN_STATUS};
use crate::features::auth::state::SetupProgress;
use crate::features::auth::{service, use_auth};
use crate::ui::layout::{Route, Screen};
use crate::ui::primitives::{
    Align, Banner, Button, ButtonSize, ButtonVariant, FieldKind, ProgressBar, Spinner, Stack, Text,
    TextField, TextVariant,
};
use crate::ui::theme::{Space, Tone};

/// Register number (prefilled with the last one used), password with a
/// show/hide toggle, and a Sign in button with a busy state. A successful
/// sign-in flips `logged_in`, and the redirect below moves to Home.
#[component]
pub fn Login() -> Element {
    let auth = use_auth();
    let account = use_account();
    let adding = auth.adding_account();
    // A new account starts blank instead of the last register number.
    let mut reg_no = use_signal(move || {
        if adding {
            String::new()
        } else {
            service::load_last_reg_no()
        }
    });
    let mut password = use_signal(String::new);
    let mut show_password = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);

    let mut submit = move |()| {
        if !can_submit(&reg_no(), &password(), busy()) {
            return;
        }
        busy.set(true);
        error.set(None);
        spawn(async move {
            let result = auth.sign_in(&reg_no(), &password()).await;
            match result {
                Ok(()) => password.set(String::new()),
                Err(failure) => error.set(Some(failure.message())),
            }
            busy.set(false);
        });
    };

    if let Some(progress) = auth.setup() {
        return rsx! { SetupScreen { progress } };
    }
    if let Some(to) = session_redirect(&Route::Login {}, account.passed_welcome(), auth.ready()) {
        return rsx! { RedirectTo { to } };
    }

    let pw_kind = if show_password() {
        FieldKind::Text
    } else {
        FieldKind::Password
    };
    let toggle_label = if show_password() { "Hide" } else { "Show" };
    rsx! {
        Screen {
            Stack { gap: Space::Xl,
                Stack { gap: Space::Xs,
                    Text { variant: TextVariant::Title,
                        if adding { "Add account" } else { "Sign in" }
                    }
                    Text { variant: TextVariant::Caption, "Use your SASTRA student portal login." }
                }
                Stack { gap: Space::Md,
                    TextField {
                        label: "Register number",
                        value: reg_no(),
                        kind: FieldKind::Number,
                        disabled: busy(),
                        oninput: move |v| reg_no.set(v),
                    }
                    TextField {
                        label: "Password",
                        value: password(),
                        kind: pw_kind,
                        disabled: busy(),
                        oninput: move |v| password.set(v),
                        onsubmit: submit,
                        trailing: rsx! {
                            Button {
                                label: toggle_label,
                                variant: ButtonVariant::Ghost,
                                size: ButtonSize::Sm,
                                onclick: move |_| show_password.toggle(),
                            }
                        },
                    }
                }
                if let Some(message) = error() {
                    Banner { tone: Tone::Danger, message }
                }
                Stack { gap: Space::Sm, align: Align::Center,
                    Button {
                        label: if busy() { "Signing in…" } else { "Sign in" },
                        full_width: true,
                        loading: busy(),
                        disabled: !can_submit(&reg_no(), &password(), busy()),
                        onclick: move |_| submit(()),
                    }
                    if busy() {
                        Text { variant: TextVariant::Caption, "{SIGNING_IN_STATUS}" }
                    }
                    if adding && !busy() {
                        Button {
                            label: "Cancel",
                            variant: ButtonVariant::Ghost,
                            full_width: true,
                            onclick: move |_| {
                                if let Err(e) = auth.cancel_add_account() {
                                    error.set(Some(e));
                                }
                            },
                        }
                    }
                }
            }
        }
    }
}

/// Shown after a sign-in while the first sync fetches the app's data, so the
/// app opens with data instead of empty screens. "Skip" opens it anyway; the
/// sync keeps running and screens fill in as it lands.
#[component]
fn SetupScreen(progress: SetupProgress) -> Element {
    let auth = use_auth();
    let SetupProgress { done, total } = progress;
    rsx! {
        Screen {
            Stack { gap: Space::Xl, align: Align::Center,
                Spinner { size: 40, centered: true }
                Stack { gap: Space::Xs, align: Align::Center,
                    Text { variant: TextVariant::Title, "Setting up your account" }
                    Text { variant: TextVariant::Caption,
                        "Getting your timetable, attendance and profile from the portal. This only takes long the first time."
                    }
                }
                ProgressBar {
                    value: progress.percent(),
                    label: format!("{} of {total}", done.min(total)),
                }
                Button {
                    label: "Skip",
                    variant: ButtonVariant::Ghost,
                    full_width: true,
                    onclick: move |_| auth.skip_setup(),
                }
            }
        }
    }
}
