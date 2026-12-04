//! The Map tab: an offline `MapLibre` map in a rounded card, the zone you are
//! in (worked out on-device in Rust), quick places, and friends' zones from
//! Supabase. Only your zone id is ever shared, never coordinates.

use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use base64::Engine as _;
use dioxus::prelude::*;
use serde::Deserialize;

use super::places::{fmt_km, quick_places, Whereabouts};
use super::sim_sheet::{SimSheet, PLACE_TIP};
use crate::features::account::use_account;
use crate::features::campus_map::presence::{self, FriendPresence, PresenceError};
use crate::features::campus_map::sim::{self, Replay, ROUTES, SPEEDS, TICK_S};
use crate::features::campus_map::tracker::{Fix, TrackerConfig, Update, ZoneTracker};
use crate::features::campus_map::zones::{Match, ZoneIndex};
use crate::ui::layout::{Route, Screen, TopBar};
use crate::ui::primitives::{
    Badge, Button, ButtonVariant, Card, IconName, ListRow, Section, Stack, Text, TextVariant,
};
use crate::ui::theme::{Space, Tone};

const MAPLIBRE_JS: &str = include_str!("../../../../assets/map/vendor/maplibre-gl.js");
const MAPLIBRE_CSS: &str = include_str!("../../../../assets/map/vendor/maplibre-gl.css");
const MAP_JS: &str = include_str!("../../../../assets/map/map.js");
const CAMPUS_GEOJSON: &str = include_str!("../../../../assets/map/campus.geojson");
/// Latin glyphs for map labels (`MapLibre` needs SDF glyph PBFs; there is no font server offline).
const LABEL_GLYPHS: &[u8] =
    include_bytes!("../../../../assets/map/vendor/fonts/Noto-Sans-Medium-0-255.pbf");

/// In simulated mode a desktop click places you; on a phone a tap must pan the
/// map, so placing yourself is a long-press there instead.
const SIMULATE_TAPS: bool = !cfg!(any(target_os = "android", target_os = "ios"));

/// Screen-local styles. Colours come from the theme variables only.
const CSS: &str = "\
.cm-places{display:flex;gap:var(--space-sm);overflow-x:auto;margin:0 calc(-1*var(--space-lg));padding:0 var(--space-lg)}\
.cm-chip{flex:none;height:40px;padding:0 var(--space-lg);border-radius:var(--radius-full);background:var(--c-surface);color:var(--c-text);font-size:var(--fs-md);font-weight:600;white-space:nowrap}\
.cm-chip--on{background:var(--c-primary);color:var(--c-on-primary)}\
.cm-card{position:relative;height:min(58vh,560px);min-height:320px;border-radius:var(--radius-md);overflow:hidden;background:var(--c-surface);isolation:isolate}\
#campus-map{position:absolute;inset:0;touch-action:none}\
.cm-fabs{position:absolute;right:var(--space-md);bottom:var(--space-md);display:flex;flex-direction:column;gap:var(--space-sm);z-index:2}\
.cm-fab{width:48px;height:48px;border-radius:var(--radius-full);background:var(--c-surface);color:var(--c-text);display:flex;align-items:center;justify-content:center;box-shadow:var(--shadow-low)}\
.cm-fab--on{background:var(--c-primary);color:var(--c-on-primary)}\
.cm-fab svg,.cm-pill__close svg{width:22px;height:22px;fill:none;stroke:currentColor;stroke-width:2;stroke-linecap:round;stroke-linejoin:round}\
.cm-pill{position:absolute;left:var(--space-md);right:var(--space-md);top:var(--space-md);z-index:2;display:flex;align-items:center;gap:var(--space-sm);min-height:52px;padding:var(--space-xs) var(--space-xs) var(--space-xs) var(--space-lg);border-radius:var(--radius-full);background:var(--c-surface);box-shadow:var(--shadow-low)}\
.cm-pill__text{flex:1;min-width:0;display:flex;flex-direction:column;line-height:1.25}\
.cm-pill__name{font-weight:700;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}\
.cm-pill__sub{font-size:var(--fs-sm);color:var(--c-text-secondary)}\
.cm-pill__close{width:44px;height:44px;flex:none;border-radius:var(--radius-full);display:flex;align-items:center;justify-content:center;color:var(--c-text-secondary)}\
.cm-sim-badge{position:absolute;left:var(--space-md);bottom:var(--space-md);z-index:2}\
.cm-status{padding:0 var(--space-xs)}\
.cm-select{width:100%;height:48px;padding:0 var(--space-md);border-radius:var(--radius-md);border:1px solid var(--c-border);background:var(--c-surface);color:var(--c-text)}\
.cm-sim-row{display:flex;gap:var(--space-sm)}";

/// Fake friends so the friends UI can be tried without the backend:
/// (name, zone name).
const DEMO_FRIENDS: &[(&str, &str)] = &[
    ("Arun Kumar", "SOC"),
    ("Divya S", "New Krishna Canteen (KC)"),
    ("Karthik R", "New Krishna Canteen (KC)"),
    ("Meena V", "New Canopy"),
];

/// `MapLibre` is ~1 MB; evaluate it once per `WebView`, not on every tab switch.
static MAPLIBRE_LOADED: AtomicBool = AtomicBool::new(false);

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum JsMsg {
    Ready,
    Fix {
        lat: f64,
        lon: f64,
        accuracy: f64,
        #[serde(default)]
        simulated: bool,
    },
    Select {
        id: Option<String>,
        name: Option<String>,
    },
    Error {
        message: String,
    },
}

/// Hand a simulated fix to the `WebView`: it draws the dot, moves the camera
/// (`"fly"`, `"follow"` or `"none"`) and reports it back as a `fix` message with
/// `simulated: true`, so it takes the same path as a real one.
fn emit_sim_fix(fix: Fix, camera: &str) {
    map_call(&format!(
        "simFix({}, {}, {}, \"{camera}\")",
        fix.lat, fix.lon, fix.accuracy_m
    ));
}

/// Calls `window.opennetMap.<call>` if the map script is loaded.
fn map_call(call: &str) {
    document::eval(&format!("window.opennetMap && window.opennetMap.{call}"));
}

/// Replays are seeded per route so a run is reproducible.
fn route_seed(ix: usize) -> u64 {
    0x5A57_0000 + ix as u64
}

/// `m:ss` for replay progress.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // non-negative, minutes-scale
fn fmt_clock(s: f64) -> String {
    let s = s.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

/// The Map tab root.
#[component]
pub fn CampusMap() -> Element {
    let account = use_account();
    let index = use_hook(|| {
        Rc::new(ZoneIndex::from_geojson(CAMPUS_GEOJSON).expect("bundled campus.geojson is valid"))
    });
    let places = use_hook({
        let index = index.clone();
        move || {
            let pairs: Vec<(&str, &str)> = index
                .zones()
                .iter()
                .map(|z| (z.id.as_str(), z.name.as_str()))
                .collect();
            Rc::new(quick_places(&pairs))
        }
    });

    // Where you are.
    let mut whereabouts = use_signal(|| Whereabouts::Locating);
    let mut status = use_signal(|| "Loading map…".to_string());
    // Set once the map script reports ready (re-sends friend markers).
    let mut map_ready = use_signal(|| false);
    let mut tracker = use_signal(|| ZoneTracker::new(TrackerConfig::default()));
    // Zone last confirmed from real GPS (what friends may see).
    let mut real_zone = use_signal(|| None::<Option<String>>);
    // Tapped place on the map: (zone id, name).
    let mut selected = use_signal(|| None::<(String, String)>);

    // Friends.
    let mut friends = use_signal(Vec::<FriendPresence>::new);
    let mut friends_error = use_signal(|| None::<PresenceError>);
    let mut friends_loaded = use_signal(|| false);
    let mut demo_on = use_signal(|| false);

    // Developer simulator.
    let mut sim_on = use_signal(|| false);
    let mut sim_sheet = use_signal(|| false);
    let mut route_ix = use_signal(|| 0usize);
    let mut speed = use_signal(|| SPEEDS[0]);
    let mut playing = use_signal(|| false);
    let mut replay = use_signal(|| None::<Replay>);

    // Share a confirmed real-GPS zone with friends (no-op when signed out).
    let share = move |zone: Option<String>| {
        spawn(async move {
            match presence::set_my_zone(zone.as_deref()).await {
                Ok(()) | Err(PresenceError::SignedOut | PresenceError::NotConfigured) => {}
                Err(e) => log::warn!("map: could not share zone: {}", e.message()),
            }
        });
    };

    // Map bridge: load MapLibre + our script, then handle its messages.
    let idx = index.clone();
    use_future(move || {
        let idx = idx.clone();
        async move {
            // Evals run in order in the WebView, so this one need not be awaited
            // (awaiting it is racy: a fast script reports `EvalError::Finished`).
            if !MAPLIBRE_LOADED.swap(true, Ordering::SeqCst) {
                document::eval(MAPLIBRE_JS);
            }
            let opts = serde_json::json!({
                "glyphs": base64::engine::general_purpose::STANDARD.encode(LABEL_GLYPHS),
                "simulateTaps": SIMULATE_TAPS,
            });
            let mut ev = document::eval(&format!(
                "{MAP_JS}\nawait window.opennetMap.start(dioxus, {CAMPUS_GEOJSON}, {opts});"
            ));
            loop {
                let raw = match ev.recv::<serde_json::Value>().await {
                    Ok(v) => v,
                    Err(e) => {
                        status.set(format!("Map stopped: {e}"));
                        return;
                    }
                };
                // Unknown message kinds (a newer map script) are ignored.
                let Ok(msg) = serde_json::from_value::<JsMsg>(raw) else {
                    continue;
                };
                match msg {
                    JsMsg::Ready => {
                        map_ready.set(true);
                        if !*sim_on.peek() {
                            status.set("Waiting for GPS…".into());
                        }
                    }
                    JsMsg::Error { message } => status.set(message),
                    JsMsg::Select { id, name } => selected.set(id.zip(name)),
                    JsMsg::Fix {
                        lat,
                        lon,
                        accuracy,
                        simulated,
                    } => {
                        // A fix still in flight from the source we just left.
                        if simulated != *sim_on.peek() {
                            continue;
                        }
                        let src = if simulated { "Simulated" } else { "GPS" };
                        let snap = accuracy.min(TrackerConfig::default().max_snap_m);
                        let located = idx.locate(lat, lon, snap);
                        let away_km = located
                            .is_none()
                            .then(|| sim::distance_from_campus_m(&idx, lat, lon))
                            .flatten()
                            .map(|m| m / 1000.0);
                        let detail = match (&located, away_km) {
                            (Some(Match::Near(z, d)), _) => format!(" · {d:.0} m from {}", z.name),
                            (None, Some(km)) => format!(" · {} from campus", fmt_km(km)),
                            _ => String::new(),
                        };
                        let fix = Fix {
                            lat,
                            lon,
                            accuracy_m: accuracy,
                        };
                        let update = tracker.write().update(&idx, fix);
                        if update == Update::Rejected {
                            status.set(format!("{src} ±{accuracy:.0} m · too inaccurate, ignored"));
                            continue;
                        }
                        status.set(format!("{src} ±{accuracy:.0} m{detail}"));
                        if let Update::Changed(id) = update {
                            let name = id
                                .as_deref()
                                .and_then(|id| idx.get(id))
                                .map(|z| z.name.clone());
                            whereabouts.set(match (name, away_km) {
                                (Some(n), _) => Whereabouts::In(n),
                                (None, Some(km)) => Whereabouts::Away(Some(km)),
                                (None, None) => Whereabouts::OnCampus,
                            });
                            let js_id = serde_json::to_string(id.as_deref().unwrap_or_default())
                                .unwrap_or_default();
                            map_call(&format!("highlight({js_id})"));
                            if !simulated {
                                real_zone.set(Some(id.clone()));
                                share(id);
                            }
                        } else if *whereabouts.peek() == Whereabouts::Locating {
                            whereabouts.set(match away_km {
                                Some(km) => Whereabouts::Away(Some(km)),
                                None => Whereabouts::OnCampus,
                            });
                        }
                    }
                }
            }
        }
    });

    // Friends: poll while the map is open.
    use_future(move || async move {
        loop {
            if account.signed_in() && !*demo_on.peek() {
                match presence::friends().await {
                    Ok(list) => {
                        friends.set(presence::sorted(list));
                        friends_error.set(None);
                    }
                    Err(e) => friends_error.set(Some(e)),
                }
                friends_loaded.set(true);
            }
            tokio::time::sleep(Duration::from_secs(presence::POLL_SECS)).await;
        }
    });

    // Heartbeat: keep the shared zone fresh (the server forgets it after 30 min).
    use_future(move || async move {
        loop {
            tokio::time::sleep(Duration::from_secs(presence::HEARTBEAT_SECS)).await;
            let zone = real_zone.peek().clone();
            if let Some(zone) = zone {
                share(zone);
            }
        }
    });

    // Friend markers on the map follow the list.
    let marker_index = index.clone();
    use_effect(move || {
        if !map_ready() {
            return;
        }
        let now = now_secs();
        let markers: Vec<_> = friends
            .read()
            .iter()
            .filter_map(|f| {
                let zone = f.zone_id.as_ref()?;
                marker_index.get(zone)?;
                Some(serde_json::json!({
                    "name": f.name,
                    "zone": zone,
                    "ago": f.updated_at.map(|t| presence::ago(t, now)),
                }))
            })
            .collect();
        map_call(&format!(
            "setFriends({})",
            serde_json::Value::Array(markers)
        ));
    });

    // Route replay clock: one fix per tick while playing. Re-runs when
    // `playing` changes, so nothing wakes up while replay is paused.
    use_resource(move || async move {
        if !playing() {
            return;
        }
        loop {
            tokio::time::sleep(Duration::from_secs_f64(TICK_S)).await;
            let dt = TICK_S * f64::from(*speed.peek());
            let fix = replay.write().as_mut().and_then(|r| r.next_fix(dt));
            let Some(f) = fix else {
                playing.set(false);
                return;
            };
            emit_sim_fix(f, "follow");
        }
    });

    use_drop(|| map_call("stop()"));

    // Switch between real GPS and the simulator, from a clean slate.
    let mut set_source = move |on: bool| {
        if *sim_on.peek() == on {
            return;
        }
        sim_on.set(on);
        playing.set(false);
        replay.set(None);
        tracker.set(ZoneTracker::new(TrackerConfig::default()));
        whereabouts.set(Whereabouts::Locating);
        let src = if on { "sim" } else { "gps" };
        map_call(&format!(
            "setSource(\"{src}\"); window.opennetMap.highlight(\"\")"
        ));
        status.set(if on {
            format!("Simulated location · {PLACE_TIP}")
        } else {
            "Waiting for GPS…".into()
        });
    };

    let teleport = {
        let idx = index.clone();
        move |id: String| {
            let Some(z) = idx.get(&id) else { return };
            set_source(true);
            playing.set(false);
            replay.set(None);
            // A teleport is a jump, not a walk: accept it without debounce.
            tracker.set(ZoneTracker::new(TrackerConfig::default()));
            emit_sim_fix(sim::teleport_fix(&idx, z), "fly");
        }
    };

    let toggle_play = move |()| {
        if playing() {
            playing.set(false);
            return;
        }
        set_source(true);
        if replay.peek().as_ref().is_none_or(Replay::is_finished) {
            let ix = route_ix();
            let mut r = Replay::new(&ROUTES[ix], route_seed(ix));
            tracker.set(ZoneTracker::new(TrackerConfig::default()));
            if let Some(f) = r.next_fix(TICK_S * f64::from(speed())) {
                emit_sim_fix(f, "fly");
            }
            replay.set(Some(r));
        }
        playing.set(true);
    };

    let toggle_demo = {
        let idx = index.clone();
        move |()| {
            let on = !demo_on();
            demo_on.set(on);
            if !on {
                friends.set(Vec::new());
                return;
            }
            let now = now_secs();
            let demo = DEMO_FRIENDS
                .iter()
                .zip(0_i64..)
                .filter_map(|((name, zone_name), i)| {
                    let z = idx.zones().iter().find(|z| z.name == *zone_name)?;
                    Some(FriendPresence {
                        id: format!("demo-{i}"),
                        name: (*name).into(),
                        avatar_url: None,
                        zone_id: Some(z.id.clone()),
                        updated_at: Some(now - 60 * (i * 4 + 1)),
                    })
                })
                .collect();
            friends.set(demo);
        }
    };

    let fly_to = move |id: String| {
        let js_id = serde_json::to_string(&id).unwrap_or_default();
        map_call(&format!("flyToZone({js_id})"));
    };

    // ── View ──────────────────────────────────────────────────────────────
    let here = whereabouts();
    let sharing_line = if sim_on() {
        "Simulated position · not shared"
    } else if account.signed_in() {
        "Only the zone is shared, never coordinates"
    } else {
        "Sign in with Google to share with friends"
    };
    let me_initial = account
        .user()
        .and_then(|u| u.name.chars().next())
        .map_or_else(|| "Y".to_string(), |c| c.to_uppercase().to_string());
    let selected_zone = selected();
    let now = now_secs();
    let progress = match replay.read().as_ref() {
        Some(r) if r.is_finished() => format!("Finished · {}", fmt_clock(r.total_s())),
        Some(r) => format!(
            "{} / {} · {}×{}",
            fmt_clock(r.elapsed_s()),
            fmt_clock(r.total_s()),
            speed(),
            if playing() { "" } else { " · paused" }
        ),
        None => {
            let r = Replay::new(&ROUTES[route_ix()], 0);
            format!(
                "{:.1} km · ~{} at walking pace",
                r.length_m() / 1000.0,
                fmt_clock(r.total_s())
            )
        }
    };
    let targets: Vec<(String, String)> = sim::teleport_zones(&index)
        .into_iter()
        .map(|z| (z.id.clone(), z.name.clone()))
        .collect();

    let friend_list = friends.read().clone();
    let friend_rows = friend_list.into_iter().map(|f| {
        let place = f
            .zone_id
            .as_deref()
            .and_then(|id| index.get(id))
            .map(|z| z.name.clone());
        let subtitle = match (place, f.updated_at) {
            (Some(p), Some(t)) => format!("{p} · {}", presence::ago(t, now)),
            (Some(p), None) => p,
            (None, _) => "Not on campus right now".to_string(),
        };
        let zone = f.zone_id.clone();
        rsx! {
            ListRow {
                key: "{f.id}",
                title: f.name.clone(),
                subtitle,
                initial: presence::initial(&f.name),
                chevron: zone.is_some(),
                onclick: move |_| {
                    if let Some(z) = zone.clone() {
                        fly_to(z);
                    }
                },
            }
        }
    });

    let header = rsx! {
        TopBar {
            title: "Campus map",
            subtitle: here.short(),
            actions: rsx! {
                Button {
                    icon: IconName::Users,
                    aria_label: "Friends",
                    variant: ButtonVariant::Ghost,
                    onclick: move |_| { navigator().push(Route::Friends {}); },
                }
                Button {
                    icon: IconName::Compass,
                    aria_label: "Locate me",
                    variant: ButtonVariant::Ghost,
                    onclick: move |_| map_call("recenter()"),
                }
            },
        }
    };

    rsx! {
        style { {MAPLIBRE_CSS} }
        style { {CSS} }
        Screen { header,
            Stack { gap: Space::Md,
                if !places.is_empty() {
                    div { class: "cm-places",
                        for (id , label) in places.iter().cloned() {
                            button {
                                key: "{id}",
                                class: if selected_zone.as_ref().is_some_and(|(s, _)| *s == id) { "cm-chip cm-chip--on ui-press" } else { "cm-chip ui-press" },
                                onclick: move |_| fly_to(id.clone()),
                                "{label}"
                            }
                        }
                    }
                }
                div { class: "cm-card",
                    div { id: "campus-map" }
                    if let Some((_, name)) = selected_zone {
                        div { class: "cm-pill",
                            div { class: "cm-pill__text",
                                span { class: "cm-pill__name", "{name}" }
                                span { class: "cm-pill__sub",
                                    if matches!(&here, Whereabouts::In(n) if *n == name) {
                                        "You are here"
                                    } else {
                                        "Tap another building to explore"
                                    }
                                }
                            }
                            button {
                                class: "cm-pill__close ui-press",
                                aria_label: "Clear selection",
                                onclick: move |_| {
                                    selected.set(None);
                                    map_call("highlight(\"\")");
                                },
                                svg { view_box: "0 0 24 24", path { d: IconName::Close.path() } }
                            }
                        }
                    }
                    if sim_on() {
                        div { class: "cm-sim-badge",
                            Badge { label: "Simulated", tone: Tone::Warning, solid: true }
                        }
                    }
                    div { class: "cm-fabs",
                        button {
                            class: "cm-fab ui-press",
                            aria_label: "Whole campus",
                            onclick: move |_| map_call("resetView()"),
                            svg { view_box: "0 0 24 24", path { d: IconName::Map.path() } }
                        }
                        button {
                            class: "cm-fab cm-fab--on ui-press",
                            aria_label: "My location",
                            onclick: move |_| map_call("recenter()"),
                            svg { view_box: "0 0 24 24", path { d: IconName::Compass.path() } }
                        }
                    }
                }
                div { class: "cm-status",
                    Text { variant: TextVariant::Caption, muted: true, "{status}" }
                }
                Card { padded: false,
                    ListRow {
                        title: here.headline(),
                        subtitle: sharing_line,
                        initial: me_initial,
                        chevron: false,
                        onclick: move |_| map_call("recenter()"),
                    }
                    {friend_rows}
                }
                FriendsFooter {
                    signed_in: account.signed_in() || demo_on(),
                    loaded: friends_loaded() || demo_on(),
                    empty: friends.read().is_empty(),
                    error: friends_error.read().as_ref().map(PresenceError::message),
                }
                if cfg!(debug_assertions) {
                    Section { title: "Developer",
                        Card { padded: false,
                            ListRow {
                                title: "Location simulator",
                                subtitle: "Teleport, walk routes, demo friends",
                                leading: IconName::Settings,
                                onclick: move |_| sim_sheet.set(true),
                            }
                        }
                    }
                }
            }
            SimSheet {
                open: sim_sheet(),
                on_close: move |()| sim_sheet.set(false),
                sim_on: sim_on(),
                on_source: set_source,
                targets,
                on_teleport: teleport,
                route_ix: route_ix(),
                on_route: move |ix| {
                    playing.set(false);
                    replay.set(None);
                    route_ix.set(ix);
                },
                speed: speed(),
                on_speed: move |s| speed.set(s),
                playing: playing(),
                on_toggle_play: toggle_play,
                on_stop: move |()| {
                    playing.set(false);
                    replay.set(None);
                },
                progress,
                demo_on: demo_on(),
                on_demo: toggle_demo,
            }
        }
    }
}

/// Under the friends card: what to do when there is nothing to show.
#[component]
fn FriendsFooter(signed_in: bool, loaded: bool, empty: bool, error: Option<String>) -> Element {
    if !signed_in {
        return rsx! {
            Card {
                Stack { gap: Space::Sm,
                    Text { variant: TextVariant::Heading, "See friends on the map" }
                    Text { variant: TextVariant::Caption,
                        "Sign in with Google in Settings, then add friends with an invite code."
                    }
                    Button {
                        label: "Open settings",
                        variant: ButtonVariant::Secondary,
                        full_width: true,
                        onclick: move |_| { navigator().push(Route::Settings {}); },
                    }
                }
            }
        };
    }
    if let Some(message) = error {
        return rsx! {
            Text { variant: TextVariant::Caption, tone: Tone::Warning, "{message}" }
        };
    }
    if loaded && empty {
        return rsx! {
            Card {
                Stack { gap: Space::Sm,
                    Text { variant: TextVariant::Heading, "No friends yet" }
                    Text { variant: TextVariant::Caption,
                        "Share your invite code. Friends only ever see which building you're in."
                    }
                    Button {
                        label: "Add friends",
                        variant: ButtonVariant::Secondary,
                        full_width: true,
                        onclick: move |_| { navigator().push(Route::Friends {}); },
                    }
                }
            }
        };
    }
    rsx! {}
}
