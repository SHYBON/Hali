mod brain;
mod capture;
mod ears;
mod phrase;
mod voice;

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use serde_json::{json, Value};
#[cfg(desktop)]
use tauri::menu::{MenuBuilder, MenuItemBuilder};
#[cfg(desktop)]
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, RunEvent, State, WebviewWindow};
#[cfg(desktop)]
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut};

use brain::{Abort, Shared};

const PANEL: &str = "panel";
const BUBBLE: &str = "bubble";

/// Preset map — a typed-in string never reaches the shortcut parser directly.
#[cfg(desktop)]
fn shortcut_for(text: &str) -> Shortcut {
    match text.trim().to_ascii_lowercase().as_str() {
        "alt+q" => Shortcut::new(Some(Modifiers::ALT), Code::KeyQ),
        "ctrl+shift+space" => {
            Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Space)
        }
        "ctrl+alt+c" => Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyC),
        _ => Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space),
    }
}

fn bubble(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(BUBBLE)
}

fn panel(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(PANEL)
}

/// Where a window was left is where it opens next — the orb, and a panel he has
/// parked somewhere of his own.
#[cfg(desktop)]
fn remember_spot(app: &AppHandle, label: &str) {
    let Some(shared) = app.try_state::<Arc<Shared>>() else {
        return;
    };
    let Some(w) = named(app, label) else { return };
    let Ok(pos) = w.outer_position() else { return };
    let mut cfg = shared.cfg();
    let same = match label {
        BUBBLE => cfg.bubble_x == Some(pos.x) && cfg.bubble_y == Some(pos.y),
        PANEL => cfg.panel_x == Some(pos.x) && cfg.panel_y == Some(pos.y),
        _ => return,
    };
    if same {
        return;
    }
    match label {
        BUBBLE => {
            cfg.bubble_x = Some(pos.x);
            cfg.bubble_y = Some(pos.y);
        }
        _ => {
            cfg.panel_x = Some(pos.x);
            cfg.panel_y = Some(pos.y);
        }
    }
    if let Ok(mut guard) = shared.cfg.lock() {
        *guard = cfg.clone();
    }
    let _ = brain::save_cfg(&shared.dir, &cfg);
}

/// The panel opens where he put it last time; only a panel that has never been
/// placed follows the orb, which is what keeps the pair feeling like one tool.
#[cfg(desktop)]
fn place_panel(app: &AppHandle) {
    let Some(p) = panel(app) else { return };
    let Ok(ps) = p.outer_size() else { return };
    let (pw, ph) = (ps.width as i32, ps.height as i32);

    let parked = app
        .try_state::<Arc<Shared>>()
        .and_then(|s| {
            let cfg = s.cfg();
            match (cfg.panel_x, cfg.panel_y) {
                (Some(x), Some(y)) => Some((x, y)),
                _ => None,
            }
        });
    if let Some((x, y)) = parked {
        let screen = p.current_monitor().ok().flatten().map(|m| {
            (
                m.position().x,
                m.position().y,
                m.size().width as i32,
                m.size().height as i32,
            )
        });
        let spot = screen.map_or((x, y), |sc| keep_inside(x, y, pw, ph, sc));
        let _ = p.set_position(PhysicalPosition::new(spot.0, spot.1));
        return;
    }

    let Some(b) = bubble(app) else { return };
    let (Ok(bp), Ok(bs)) = (b.outer_position(), b.outer_size()) else {
        return;
    };
    let (bw, bh) = (bs.width as i32, bs.height as i32);

    let mut x = bp.x + bw - pw;
    let mut y = bp.y + bh + 10;

    if let Ok(Some(m)) = b.current_monitor() {
        let (mx, my) = (m.position().x, m.position().y);
        let (mw, mh) = (m.size().width as i32, m.size().height as i32);
        if y + ph > my + mh - 12 {
            y = bp.y - ph - 10;
        }
        if y < my + 12 {
            y = my + mh - ph - 12;
        }
        if x + pw > mx + mw - 12 {
            x = mx + mw - pw - 12;
        }
        if x < mx + 12 {
            x = mx + 12;
        }
    }
    let _ = p.set_position(PhysicalPosition::new(x, y));
}

#[cfg(desktop)]
fn show(app: &AppHandle) {
    remember_spot(app, BUBBLE);
    let Some(p) = panel(app) else { return };
    place_panel(app);
    let _ = p.show();
    let _ = p.set_focus();
    let _ = app.emit("azm://visibility", json!({ "open": true }));
}

#[cfg(desktop)]
fn hide(app: &AppHandle) {
    // لا نحفظ موضع اللوحة هنا: الإغلاق وحده كان يجعلها «مركونة» بلا أن يحركها
    // صاحبها، فتفوتها الفقاعة إلى الأبد. الركنة قرار منه لا من الأداة.
    if let Some(p) = panel(app) {
        let _ = p.hide();
    }
    let _ = app.emit("azm://visibility", json!({ "open": false }));
}

/// The phone has one ordinary window: the panel already fills it, so showing is
/// just telling the page to reveal itself.
#[cfg(mobile)]
fn show(app: &AppHandle) {
    let _ = app.emit("azm://visibility", json!({ "open": true }));
}

#[cfg(mobile)]
fn hide(app: &AppHandle) {
    let _ = app.emit("azm://visibility", json!({ "open": false }));
}

#[cfg(desktop)]
fn register_shortcut(app: &AppHandle, shortcut: &str) -> Result<(), String> {
    let plugin = app.global_shortcut();
    plugin.unregister_all().map_err(|e| e.to_string())?;
    plugin
        .register(shortcut_for(shortcut))
        .map_err(|e| e.to_string())
}

#[cfg(mobile)]
fn register_shortcut(_app: &AppHandle, _shortcut: &str) -> Result<(), String> {
    Ok(())
}

/* ---------------- commands ---------------- */

/// What the bubble can actually speak with right now, including the cloned voice
/// if the owner's own sidecar answered.
fn voice_state(state: &Arc<Shared>) -> Value {
    let clone = state.clone_state();
    let clone_on = clone["ready"].as_bool().unwrap_or(false);
    let local = if cfg!(mobile) { "device" } else { "sapi" };
    let mut out = json!({
        "ready": clone_on || voice::ready(),
        "via": if clone_on { "clone" } else if voice::ready() { local } else { "none" },
        "url": brain::voice_url(&state.cfg()),
        "clone": clone,
    });
    if cfg!(mobile) {
        out["note"] = json!("النطق على الجوال بصوت الجهاز، لا صوت «Hali» المستنسخ");
    }
    out
}

/// What the microphone can honestly reach right now, next to the owner's own switch.
fn ear_state(state: &Arc<Shared>) -> Value {
    let cfg = state.cfg();
    let mut ear = ears::report(&cfg, &state.key(), &state.clone_state());
    ear["micOn"] = json!(cfg.mic_on);
    ear
}

/// Talks to the sidecar off the panel's thread — a dead server answers in
/// milliseconds, so the panel never waits on it.
fn probe_clone(app: &AppHandle, state: &Arc<Shared>) -> Value {
    let url = brain::voice_url(&state.cfg());
    let snap = match tokio::runtime::Runtime::new() {
        Ok(rt) => rt.block_on(voice::clone::probe(&url)),
        Err(_) => json!({ "ready": false, "note": "azm-clone-rt", "url": url }),
    };
    state.set_clone_state(&snap);
    let out = voice_state(state);
    let _ = app.emit("azm://voice", out.clone());
    let _ = app.emit("azm://stt", ear_state(state));
    // A live sidecar is worth warming: the canned lines become files once, here,
    // instead of being synthesised again on every greeting.
    if snap["ready"].as_bool().unwrap_or(false) {
        let dir = state.dir.clone();
        let base = url.clone();
        let persona = state.cfg().persona;
        std::thread::spawn(move || {
            if let Ok(rt) = tokio::runtime::Runtime::new() {
                rt.block_on(phrase::warm(dir, base, persona));
            }
        });
    }
    out
}

#[tauri::command]
fn status(app: AppHandle, state: State<'_, Arc<Shared>>) -> Value {
    let mut snap = state.snapshot();
    snap["platform"] = json!(if cfg!(mobile) { "mobile" } else { "desktop" });
    let visible = if cfg!(mobile) {
        true
    } else {
        panel(&app)
            .and_then(|p| p.is_visible().ok())
            .unwrap_or(false)
    };
    snap["panelOpen"] = json!(visible);
    snap["voice"] = voice_state(state.inner());
    snap["capture"] = json!({
        "ready": cfg!(windows),
        "note": if cfg!(windows) { "" } else { "قراءة شاشة الجهاز متاحة على ويندوز فقط — على الجوال أرفق صورة" }
    });
    snap["stt"] = ear_state(state.inner());
    // `shortcut` stays the plain string the settings form writes back; the live
    // registration state gets its own key.
    snap["shortcutState"] = json!({
        "active": cfg!(desktop),
        "keys": state.cfg().shortcut
    });
    snap["bubble"] = json!({
        "onTop": bubble(&app).and_then(|b| b.is_always_on_top().ok()).unwrap_or(false)
    });
    snap
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, Arc<Shared>>,
    base_url: String,
    model: String,
    persona: String,
    auto_speak: bool,
    shortcut: String,
    voice_url: Option<String>,
    gaming: Option<bool>,
    screen_on: Option<bool>,
    quiet_notes: Option<bool>,
    mic_on: Option<bool>,
    mic_gain: Option<f32>,
) -> Result<Value, String> {
    let previous = state.cfg();
    if base_url.trim().is_empty() && !model.trim().is_empty() {
        return Err("azm-needs-endpoint".into());
    }
    if brain::is_openai(&base_url) {
        return Err("azm-openai-blocked".into());
    }
    let voice = voice_url.unwrap_or_else(|| previous.voice_url.clone());
    if !brain::voice_url_ok(&voice) {
        return Err("azm-voice-url".into());
    }
    let next = brain::Cfg {
        base_url: base_url.trim().to_string(),
        model: model.trim().to_string(),
        persona,
        auto_speak,
        shortcut: shortcut.trim().to_string(),
        gaming: gaming.unwrap_or(previous.gaming),
        screen_on: screen_on.unwrap_or(previous.screen_on),
        mic_on: mic_on.unwrap_or(previous.mic_on),
        mic_gain: brain::gain(mic_gain.unwrap_or(previous.mic_gain)),
        quiet_notes: quiet_notes.unwrap_or(previous.quiet_notes),
        voice_url: voice.trim().to_string(),
        bubble_x: previous.bubble_x,
        bubble_y: previous.bubble_y,
        panel_x: previous.panel_x,
        panel_y: previous.panel_y,
    };
    {
        let mut guard = state.cfg.lock().map_err(|_| "azm-lock")?;
        *guard = next.clone();
    }
    if let Ok(mut flag) = state.inherited.lock() {
        *flag = false;
    }
    brain::save_cfg(&state.dir, &next)?;
    if previous.shortcut != next.shortcut {
        register_shortcut(&app, &next.shortcut)?;
    }
    if previous.voice_url != next.voice_url {
        let handle = app.clone();
        let shared = state.inner().clone();
        std::thread::spawn(move || {
            probe_clone(&handle, &shared);
        });
    }
    Ok(state.snapshot())
}

#[tauri::command]
fn save_note(
    app: AppHandle,
    state: State<'_, Arc<Shared>>,
    text: String,
) -> Result<Value, String> {
    let clean = text.trim().chars().take(600).collect::<String>();
    if clean.is_empty() {
        return Err("azm-empty-note".into());
    }
    let mut notes = state.notes.lock().map_err(|_| "azm-lock")?;
    if let Some(existing) = notes.iter_mut().find(|n| n.text == clean) {
        existing.at = now();
    } else {
        notes.push(brain::Note { text: clean, at: now() });
        let overflow = notes.len().saturating_sub(brain::NOTE_CAP);
        if overflow > 0 {
            notes.drain(..overflow);
        }
    }
    brain::save_notes(&state.dir, &notes)?;
    let count = notes.len();
    let _ = app.emit("azm://notice", json!({ "m": format!("حفظتها في ذاكرة الفقاعة ({count}).") }));
    Ok(state.snapshot())
}

#[tauri::command]
fn clear_notes(state: State<'_, Arc<Shared>>) -> Result<Value, String> {
    let mut notes = state.notes.lock().map_err(|_| "azm-lock")?;
    notes.clear();
    brain::save_notes(&state.dir, &notes)?;
    Ok(state.snapshot())
}

#[tauri::command]
fn save_key(state: State<'_, Arc<Shared>>, key: String) -> Result<Value, String> {
    let clean = key.trim().to_string();
    brain::save_key(&state.dir, &clean)?;
    {
        let mut guard = state.key.lock().map_err(|_| "azm-lock")?;
        *guard = clean;
    }
    Ok(state.snapshot())
}

#[tauri::command]
fn open_panel(app: AppHandle) {
    show(&app);
}

#[tauri::command]
fn close_panel(app: AppHandle) {
    hide(&app);
}

#[tauri::command]
fn toggle_panel(app: AppHandle) {
    if panel(&app).and_then(|p| p.is_visible().ok()).unwrap_or(false) {
        hide(&app);
    } else {
        show(&app);
    }
}

/// Only these two labels ever reach `get_webview_window`; a typed-in string never
/// picks an arbitrary window.
fn named(app: &AppHandle, label: &str) -> Option<WebviewWindow> {
    match label.trim() {
        BUBBLE => bubble(app),
        PANEL => panel(app),
        _ => None,
    }
}

/// Keeps a window on the screen it is being dropped on. An orb lost past an edge
/// cannot be dragged back, and that is the one move a user can never undo.
fn keep_inside(x: i32, y: i32, w: i32, h: i32, screen: (i32, i32, i32, i32)) -> (i32, i32) {
    let (sx, sy, sw, sh) = screen;
    const EDGE: i32 = 12;
    let min_x = sx + EDGE;
    let min_y = sy + EDGE;
    // A window larger than its screen has no legal range left, so the floor wins
    // rather than a clamp whose minimum is above its maximum.
    let max_x = (sx + sw - w - EDGE).max(min_x);
    let max_y = (sy + sh - h - EDGE).max(min_y);
    (x.clamp(min_x, max_x), y.clamp(min_y, max_y))
}

#[tauri::command]
fn window_spot(app: AppHandle, label: String) -> Value {
    // null, not 0: the page must be able to tell "this window is not here" from a
    // window that genuinely sits at the origin.
    let none = json!({ "x": null, "y": null, "scale": 1.0 });
    let Some(w) = named(&app, &label) else {
        return none;
    };
    let Ok(pos) = w.outer_position() else {
        return none;
    };
    json!({ "x": pos.x, "y": pos.y, "scale": w.scale_factor().unwrap_or(1.0) })
}

/// The page tracks the pointer and asks for each new position; the engine decides
/// where the window may actually go. Returns what it became, so the page rebases
/// its own origin and never fights the edge of a screen.
#[tauri::command]
fn move_window(app: AppHandle, label: String, x: i32, y: i32) -> Result<Value, String> {
    #[cfg(desktop)]
    {
        let w = named(&app, &label).ok_or("azm-no-window")?;
        let size = w.outer_size().map_err(|_| "azm-no-window")?;
        let (hw, hh) = (size.width as i32, size.height as i32);
        let spot = match w.current_monitor() {
            Ok(Some(m)) => {
                let (mp, ms) = (m.position(), m.size());
                keep_inside(
                    x,
                    y,
                    hw,
                    hh,
                    (mp.x, mp.y, ms.width as i32, ms.height as i32),
                )
            }
            _ => (x, y),
        };
        w.set_position(PhysicalPosition::new(spot.0, spot.1))
            .map_err(|_| "azm-move")?;
        Ok(json!({ "x": spot.0, "y": spot.1, "scale": w.scale_factor().unwrap_or(1.0) }))
    }
    #[cfg(mobile)]
    {
        let _ = (app, label, x, y);
        Err("azm-no-window".into())
    }
}

/// A drag that went somewhere is kept; a drag that moved the orb while the panel
/// was open takes the panel with it, unless he had parked the panel himself.
#[tauri::command]
fn end_move(app: AppHandle, state: State<'_, Arc<Shared>>, label: String) -> Value {
    #[cfg(desktop)]
    {
        match label.trim() {
            BUBBLE => {
                remember_spot(&app, BUBBLE);
                let unparked = state.cfg().panel_x.is_none() || state.cfg().panel_y.is_none();
                let open = panel(&app).and_then(|p| p.is_visible().ok()).unwrap_or(false);
                if open && unparked {
                    place_panel(&app);
                }
            }
            PANEL => remember_spot(&app, PANEL),
            _ => {}
        }
    }
    #[cfg(mobile)]
    let _ = (app, state, label);
    json!({ "kept": true })
}

#[tauri::command]
fn probe_screen() -> Value {
    match capture::capture(1400) {
        Ok((url, w, h)) => json!({ "ok": true, "width": w, "height": h, "chars": url.len() }),
        Err(err) => json!({ "ok": false, "error": err }),
    }
}

#[tauri::command]
fn stop_speak(app: AppHandle, state: State<'_, Arc<Shared>>) {
    state.speak_cancel.store(true, Ordering::Release);
    state.speak_id.fetch_add(1, Ordering::AcqRel);
    let _ = app.emit("azm://speaking", json!({ "on": false }));
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

fn speak_now(
    app: &AppHandle,
    shared: &Arc<Shared>,
    text: &str,
    persona: Option<String>,
) -> Result<(), String> {
    let cfg = shared.cfg();
    let persona = persona.unwrap_or_else(|| cfg.persona.clone());
    let clone_url = brain::voice_url(&cfg);
    let id = shared.speak_id.fetch_add(1, Ordering::AcqRel) + 1;
    shared.speak_cancel.store(false, Ordering::Release);
    let current = shared.speak_id.clone();
    let cancel = shared.speak_cancel.clone();
    let handle = app.clone();
    let dir = shared.dir.clone();
    let text = text.to_string();
    std::thread::Builder::new()
        .name("azm-speak".into())
        .spawn(move || {
            // A line already rendered as a file plays straight from disk: no engine
            // call, no waiting — and a newer request stops it mid-word.
            let out = match phrase::replay(&dir, &text, &persona, id, &current, &cancel) {
                Ok(true) => Ok(voice::Spoken { via: "file", fallback: None }),
                _ => voice::speak(&text, &persona, &clone_url, id, &current, &cancel),
            };
            match out {
                Ok(spoken) => {
                    // The panel shows which source actually spoke, and why we fell back.
                    let _ = handle.emit(
                        "azm://speaking",
                        json!({ "on": false, "via": spoken.via, "fallback": spoken.fallback }),
                    );
                    if let Some(reason) = spoken.fallback {
                        let _ = handle.emit(
                            "azm://notice",
                            json!({ "m": format!("صوتك المستنسخ ما رّد ({reason}) — نطقتُ بنايف.") }),
                        );
                    }
                }
                Err(err) => {
                    let _ = handle.emit("azm://speaking", json!({ "on": false }));
                    let _ = handle.emit("azm://error", json!({ "m": format!("النطق: {err}") }));
                }
            }
        })
        .map_err(|_| "azm-thread")?;
    let _ = app.emit("azm://speaking", json!({ "on": true }));
    Ok(())
}

#[tauri::command]
fn voice_probe(app: AppHandle, state: State<'_, Arc<Shared>>) -> Value {
    probe_clone(&app, state.inner())
}

/// Speaks an answer while it is still being written. Each finished sentence goes into
/// the channel, one thread speaks them in order under a single request id, and a newer
/// question cuts the whole turn off mid-word exactly as a single line would.
fn speak_flow(
    app: &AppHandle,
    shared: &Arc<Shared>,
) -> Result<std::sync::mpsc::Sender<String>, String> {
    let cfg = shared.cfg();
    let persona = cfg.persona.clone();
    let clone_url = brain::voice_url(&cfg);
    let id = shared.speak_id.fetch_add(1, Ordering::AcqRel) + 1;
    shared.speak_cancel.store(false, Ordering::Release);
    let current = shared.speak_id.clone();
    let cancel = shared.speak_cancel.clone();
    let handle = app.clone();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::Builder::new()
        .name("azm-speak-flow".into())
        .spawn(move || {
            let mut via = "none";
            let mut fallback: Option<String> = None;
            for chunk in rx.iter() {
                let out = match voice::speak(&chunk, &persona, &clone_url, id, &current, &cancel) {
                    Ok(spoken) => spoken,
                    Err(err) => {
                        // The phone has no engine here: say it once, not per sentence,
                        // and let the page finish the job with its own voice.
                        let _ = handle.emit("azm://speaking", json!({ "on": false }));
                        let _ = handle.emit("azm://error", json!({ "m": format!("النطق: {err}") }));
                        return;
                    }
                };
                if out.via == "none" {
                    break; // superseded — the owner moved on
                }
                via = out.via;
                if fallback.is_none() {
                    fallback = out.fallback;
                }
            }
            let _ = handle.emit(
                "azm://speaking",
                json!({ "on": false, "via": via, "fallback": fallback.clone() }),
            );
            if let Some(reason) = fallback {
                let _ = handle.emit(
                    "azm://notice",
                    json!({ "m": format!("صوتك المستنسخ ما رّد ({reason}) — نطقتُ بنايف.") }),
                );
            }
        })
        .map_err(|_| "azm-thread")?;
    let _ = app.emit("azm://speaking", json!({ "on": true }));
    Ok(tx)
}

#[tauri::command]
fn speak_text(
    app: AppHandle,
    state: State<'_, Arc<Shared>>,
    text: String,
    persona: Option<String>,
) -> Result<(), String> {
    speak_now(&app, &state, &text, persona)
}

/// One of the fixed lines: played from disk when the clone already rendered it.
#[tauri::command]
fn say_line(
    app: AppHandle,
    state: State<'_, Arc<Shared>>,
    line: String,
) -> Result<(), String> {
    let text = phrase::text_for(&line).ok_or("azm-phrase-unknown")?;
    speak_now(&app, &state, text, None)
}

/// Push-to-talk only: the page recorded a clip while the button was held, and the
/// bytes go to the first engine that really transcribes. The key never leaves Rust.
#[tauri::command]
async fn listen(
    state: State<'_, Arc<Shared>>,
    audio: String,
    mime: String,
) -> Result<Value, String> {
    if !state.cfg().mic_on {
        return Err("azm-mic-off".into());
    }
    use base64::Engine as _;
    let raw = audio.rsplit(',').next().unwrap_or_default();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw)
        .map_err(|_| "azm-ear-b64")?;
    ears::listen(&state.cfg(), &state.key(), &state.clone_state(), &bytes, &mime).await
}

#[tauri::command]
fn stop_turn(app: AppHandle, state: State<'_, Arc<Shared>>) {
    if let Ok(slot) = state.turn.lock() {
        if let Some(abort) = slot.as_ref() {
            abort.fire();
        }
    }
    state.speak_cancel.store(true, Ordering::Release);
    let _ = app.emit("azm://status", json!({ "s": "idle" }));
}

#[tauri::command]
async fn ask(
    app: AppHandle,
    state: State<'_, Arc<Shared>>,
    text: String,
    with_screen: bool,
    image: Option<String>,
) -> Result<Value, String> {
    let question = text.trim().to_string();
    if question.is_empty() {
        return Err("azm-empty-question".into());
    }
    let cfg = state.cfg();
    let key = state.key();
    if let Some(missing) = brain::honest_missing(&cfg, &key) {
        let _ = app.emit("azm://need-setup", json!({ "m": missing }));
        return Err("azm-need-setup".into());
    }
    if let Some(door) = state.mem.blocked_door(&question) {
        let notice = brain::block_notice(&door);
        let _ = app.emit("azm://answer", json!({ "t": notice, "blocked": true }));
        let _ = app.emit("azm://status", json!({ "s": "idle" }));
        return Ok(json!({ "blocked": door }));
    }

    let url = brain::endpoint(&cfg.base_url)?;
    let system = brain::system_prompt(&state.mem, &state.notes(), &cfg, &question);

    // A model retired from its API answers nothing but a 400, and the owner reads that
    // as a dead bubble; move to the live id and say it out loud.
    let mut model = cfg.model.clone();
    if let Some(live) = brain::retired_model(&model) {
        let _ = app.emit(
            "azm://notice",
            json!({ "m": format!("موديل «{model}» تقاعد من المزوّد — جاوبتك بـ«{live}». ثبّته من الإعدادات.") }),
        );
        model = live.to_string();
    }

    let wants_picture = with_screen || image.is_some();
    let attached = image.filter(|i| i.starts_with("data:image/") && (i.len() as u64) <= 7_000_000);
    let blind = wants_picture && !brain::model_has_vision(&model);
    if blind {
        let _ = app.emit(
            "azm://notice",
            json!({ "m": format!("الموديل «{model}» ما يشوف الصور — بدّله من الإعدادات أو اسأل بلا صورة.") }),
        );
    }
    let image = if attached.is_some() && !blind {
        attached
    } else if with_screen && !blind {
        let _ = app.emit("azm://status", json!({ "s": "screen" }));
        match tokio::task::spawn_blocking(|| capture::capture(1400)).await {
            Ok(Ok((data, _, _))) => Some(data),
            Ok(Err(err)) => {
                let _ = app.emit("azm://notice", json!({ "m": format!("لقطة الشاشة: {err}") }));
                None
            }
            Err(_) => {
                let _ = app.emit("azm://notice", json!({ "m": "لقطة الشاشة: انقطع الخيط" }));
                None
            }
        }
    } else {
        None
    };

    let abort = Abort::new();
    {
        let mut slot = state.turn.lock().map_err(|_| "azm-lock")?;
        *slot = Some(abort.clone());
    }
    let _ = app.emit(
        "azm://status",
        json!({ "s": if image.is_some() { "reading" } else { "thinking" } }),
    );

    // In-game the bubble answers out loud, so the voice starts at the first finished
    // sentence instead of waiting for the whole reply. Only Windows has an engine here;
    // on the phone the WebView owns its voice, so the page is told to speak instead.
    let out_loud = cfg.auto_speak || cfg.gaming;
    let wants_voice = out_loud && cfg!(desktop);
    let mut speech = if wants_voice { speak_flow(&app, &state).ok() } else { None };
    let mut retried = false;

    let began = std::time::Instant::now();
    let mut out = brain::complete(
        &app,
        &url,
        &key,
        &model,
        &system,
        &question,
        image.as_deref(),
        &abort,
        speech.as_ref(),
    )
    .await;
    // A retried turn owes the owner the seconds it lost on the model that stayed quiet,
    // not the flattering clock of the one that answered.
    let lost_ms = began.elapsed().as_millis() as u64;

    if matches!(out.as_ref(), Err(e) if e == brain::SLOW) && !abort.fired() {
        // Past the owner's budget with nothing on screen: one more try on the quickest
        // model that provider answers with, told to keep it short. The same voice slot
        // is still open, so the retry streams into it rather than starting a second one.
        let quicker = brain::fast_model(&cfg.base_url)
            .filter(|fast| *fast != model)
            .filter(|fast| image.is_none() || brain::model_has_vision(fast));
        if let Some(fast) = quicker {
            let _ = app.emit(
                "azm://notice",
                json!({ "m": format!("«{model}» ما أرسل أول حرف خلال {} ثوانٍ — جرّبت «{fast}».", brain::FIRST_TOKEN_WAIT.as_secs()) }),
            );
            let brief = format!("{system}\n\n{}", brain::BRIEF_NOTE);
            out = brain::complete(
                &app,
                &url,
                &key,
                fast,
                &brief,
                &question,
                image.as_deref(),
                &abort,
                speech.as_ref(),
            )
            .await;
            model = fast.to_string();
            retried = true;
        }
    }

    if let Ok(mut slot) = state.turn.lock() {
        *slot = None;
    }

    let paid = if retried { lost_ms } else { 0 };
    match out {
        Ok(turn) => {
            let answer = turn.text;
            let voiced = out_loud && !answer.is_empty();
            // Closing the sender is what tells the voice thread the answer is over.
            let streamed = speech.take().is_some();
            let first_ms = if turn.first_ms == 0 { 0 } else { turn.first_ms + paid };
            let total_ms = turn.total_ms + paid;
            let _ = app.emit(
                "azm://answer",
                json!({
                    "t": answer,
                    "blocked": turn.blocked,
                    "speak": voiced,
                    "gaming": cfg.gaming,
                    "model": model,
                    "firstMs": first_ms,
                    "totalMs": total_ms,
                    "retried": retried,
                }),
            );
            if !streamed {
                // An engine that never opened its slot still owes the owner a voice,
                // and the phone owes none: the page speaks it with Android's own.
                if wants_voice && voiced {
                    let _ = speak_now(&app, &state, &answer, None);
                } else {
                    let _ = app.emit("azm://status", json!({ "s": "idle" }));
                }
            }
            if cfg.gaming {
                let handle = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(900));
                    hide(&handle);
                });
            }
            Ok(json!({
                "screen": with_screen,
                "gaming": cfg.gaming,
                "model": model,
                "firstMs": first_ms,
                "totalMs": total_ms,
                "retried": retried,
            }))
        }
        Err(err) => {
            drop(speech.take());
            if abort.fired() {
                // The owner stopped it; that is not an error to report.
                let _ = app.emit("azm://status", json!({ "s": "idle" }));
                return Ok(json!({ "stopped": true }));
            }
            let msg = if err == brain::SLOW {
                format!(
                    "«{model}» ما أرسل أول حرف خلال {} ثوانٍ{}",
                    brain::FIRST_TOKEN_WAIT.as_secs(),
                    if retried {
                        "، والموديل السريع أيضًا سكت — إنترنت أو مفتاح؟".to_string()
                    } else {
                        match brain::fast_model(&cfg.base_url) {
                            Some(_) => " — بدّله من الإعدادات لموديل بلا تفكير (non-reasoning).".to_string(),
                            None => "، ولا يوجد موديل سريع معروف لهذا المزوّد — بدّل المزوّد من الإعدادات.".to_string(),
                        }
                    },
                )
            } else {
                err
            };
            let _ = app.emit("azm://error", json!({ "m": msg }));
            Err(msg)
        }
    }
}

/// The tool was renamed twice — `com.azm.bubble` then `app.iqad`, now `app.hali`.
/// A folder with no data of its own inherits it from the ancestors, newest first and
/// file by file, so a note the last version never had still comes from the one that
/// did. A live install is never written over: a rename must not be the reason a note
/// disappears, and `secrets.json` is the one file that cannot be rebuilt.
#[cfg(desktop)]
fn adopt_legacy_config(dir: &Path, legacies: &[PathBuf]) {
    const FILES: [&str; 3] = ["config.json", "notes.json", "secrets.json"];
    if dir.join("config.json").is_file() || dir.join("notes.json").is_file() {
        return;
    }
    let has_data = legacies
        .iter()
        .any(|old| FILES.iter().any(|f| old.join(f).is_file()));
    if !has_data {
        return;
    }
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    for file in FILES {
        let to = dir.join(file);
        if to.exists() {
            continue;
        }
        let newest = legacies.iter().map(|old| old.join(file)).find(|from| from.is_file());
        if let Some(from) = newest {
            let _ = std::fs::copy(&from, &to);
        }
    }
}

/// Newest first: the folder the previous version lived in beats the original one.
#[cfg(desktop)]
fn legacy_config_dirs() -> Vec<PathBuf> {
    let Some(app_data) = std::env::var_os("APPDATA") else {
        return Vec::new();
    };
    legacy_chain(PathBuf::from(app_data).as_path())
}

#[cfg(desktop)]
fn legacy_chain(root: &Path) -> Vec<PathBuf> {
    vec![root.join("app.iqad"), root.join("com.azm.bubble")]
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();

    #[cfg(desktop)]
    let builder = builder
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                        if panel(app)
                            .and_then(|p| p.is_visible().ok())
                            .unwrap_or(false)
                        {
                            hide(app);
                        } else {
                            show(app);
                        }
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show(app);
        }));

    let app = builder
        .invoke_handler(tauri::generate_handler![
            status,
            save_settings,
            save_key,
            save_note,
            clear_notes,
            open_panel,
            close_panel,
            toggle_panel,
            window_spot,
            move_window,
            end_move,
            probe_screen,
            speak_text,
            say_line,
            listen,
            stop_speak,
            stop_turn,
            voice_probe,
            ask
        ])
        .setup(|app| {
            let dir: PathBuf = app.path().app_config_dir().map_err(|e| e.to_string())?;
            #[cfg(desktop)]
            adopt_legacy_config(&dir, &legacy_config_dirs());
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let shared = Arc::new(brain::new_shared(dir));
            let handle = app.handle().clone();
            app.manage(shared.clone());

            // Know the truth about the cloned voice before the panel opens.
            {
                let boot = handle.clone();
                let owner = shared.clone();
                std::thread::spawn(move || {
                    probe_clone(&boot, &owner);
                });
            }

            if let Some(b) = bubble(&handle) {
                let cfg = shared.cfg();
                if let (Some(x), Some(y)) = (cfg.bubble_x, cfg.bubble_y) {
                    // A spot saved on a monitor that is gone would park the orb where
                    // no pointer can reach it, so the last screen decides instead.
                    let (hw, hh) = match b.outer_size() {
                        Ok(s) => (s.width as i32, s.height as i32),
                        Err(_) => (76, 76),
                    };
                    let spot = match b.current_monitor() {
                        Ok(Some(m)) => keep_inside(
                            x,
                            y,
                            hw,
                            hh,
                            (
                                m.position().x,
                                m.position().y,
                                m.size().width as i32,
                                m.size().height as i32,
                            ),
                        ),
                        _ => (x, y),
                    };
                    let _ = b.set_position(PhysicalPosition::new(spot.0, spot.1));
                    if spot != (x, y) {
                        let mut fresh = cfg.clone();
                        fresh.bubble_x = Some(spot.0);
                        fresh.bubble_y = Some(spot.1);
                        if let Ok(mut guard) = shared.cfg.lock() {
                            *guard = fresh.clone();
                        }
                        let _ = brain::save_cfg(&shared.dir, &fresh);
                    }
                }
            }

            if let Err(err) = register_shortcut(&handle, &shared.cfg().shortcut) {
                let _ = handle.emit("azm://error", json!({ "m": format!("الاختصار العام: {err}") }));
            }

            #[cfg(desktop)]
            {
                let open = MenuItemBuilder::with_id("open", "افتح لوحة Hali").build(app)?;
                let hide = MenuItemBuilder::with_id("hide", "أخفِ اللوحة").build(app)?;
                let quit = MenuItemBuilder::with_id("quit", "إنهاء").build(app)?;
                let menu = MenuBuilder::new(app).items(&[&open, &hide, &quit]).build()?;
                if let Some(icon) = app.default_window_icon().cloned() {
                    let tray = TrayIconBuilder::with_id("hali-tray")
                        .icon(icon)
                        .tooltip("Hali · المحرّك عزم")
                        .menu(&menu)
                        .show_menu_on_left_click(true)
                        .build(app)?;
                    let _ = tray;
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("hali-boot");

    app.run(move |app_handle, event| match event {
        RunEvent::Exit => {
            if let Some(shared) = app_handle.try_state::<Arc<Shared>>() {
                shared.speak_cancel.store(true, Ordering::Release);
            }
        }
        _ => {}
    });
}

#[cfg(all(test, desktop))]
mod tests {
    use super::{adopt_legacy_config, keep_inside, legacy_chain};
    use std::fs;
    use std::slice::from_ref;

    fn sandbox(tag: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("hali-migrate-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("sandbox");
        root
    }

    #[test]
    fn first_launch_carries_notes_and_key_across_the_rename() {
        let root = sandbox("adopt");
        let legacy = root.join("com.azm.bubble");
        let fresh = root.join("app.hali");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("notes.json"), r#"["ملاحظة قديمة"]"#).unwrap();
        fs::write(legacy.join("secrets.json"), r#"{"key":"sk-test"}"#).unwrap();
        fs::write(legacy.join("config.json"), "{}").unwrap();

        adopt_legacy_config(&fresh, from_ref(&legacy));

        assert_eq!(
            fs::read_to_string(fresh.join("notes.json")).unwrap(),
            r#"["ملاحظة قديمة"]"#,
            "the bubble notes must survive the rename"
        );
        assert!(fresh.join("secrets.json").is_file(), "the api key must survive");
        assert!(
            legacy.join("notes.json").is_file(),
            "copy, never move: the old folder stays intact"
        );

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_live_install_is_never_overwritten_by_the_old_folder() {
        let root = sandbox("guard");
        let legacy = root.join("com.azm.bubble");
        let live = root.join("app.hali");
        fs::create_dir_all(&legacy).unwrap();
        fs::create_dir_all(&live).unwrap();
        fs::write(legacy.join("notes.json"), r#"["قديم"]"#).unwrap();
        fs::write(live.join("notes.json"), r#"["اليوم"]"#).unwrap();

        adopt_legacy_config(&live, from_ref(&legacy));

        assert_eq!(
            fs::read_to_string(live.join("notes.json")).unwrap(),
            r#"["اليوم"]"#,
            "a renamed install that already has data keeps its own"
        );

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_newest_old_folder_wins_and_only_its_gaps_come_from_the_older_one() {
        let root = sandbox("chain");
        let oldest = root.join("com.azm.bubble");
        let middle = root.join("app.iqad");
        let live = root.join("app.hali");
        fs::create_dir_all(&oldest).unwrap();
        fs::create_dir_all(&middle).unwrap();
        fs::write(middle.join("notes.json"), r#"["من إيقاد"]"#).unwrap();
        fs::write(middle.join("config.json"), "{}").unwrap();
        fs::write(oldest.join("notes.json"), r#"["من أزيم بابل"]"#).unwrap();
        fs::write(oldest.join("secrets.json"), r#"{"key":"sk-old"}"#).unwrap();

        // the exact chain setup() hands the migrator: newest ancestor first
        let chain = legacy_chain(&root);
        assert_eq!(
            chain,
            vec![middle.clone(), oldest.clone()],
            "the folder the last version lived in must be read before the original"
        );
        adopt_legacy_config(&live, &chain);

        assert_eq!(
            fs::read_to_string(live.join("notes.json")).unwrap(),
            r#"["من إيقاد"]"#,
            "the folder the last version lived in is the one that counts"
        );
        assert!(
            live.join("secrets.json").is_file(),
            "a file the newer folder never had is still rescued"
        );
        assert!(
            fs::read_to_string(live.join("secrets.json"))
                .unwrap()
                .contains("sk-old"),
            "and it comes from the folder that had it"
        );

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_window_follows_the_pointer_while_it_stays_inside_the_screen() {
        let screen = (0, 0, 1920, 1080);
        assert_eq!(keep_inside(500, 300, 76, 76, screen), (500, 300));
        // A second monitor sits left of the primary: negative coordinates are legal.
        assert_eq!(keep_inside(-1200, 80, 76, 76, (-1920, 0, 1920, 1080)), (-1200, 80));
    }

    #[test]
    fn a_window_dragged_past_an_edge_stops_at_it_with_a_grab_margin() {
        let screen = (0, 0, 1920, 1080);
        assert_eq!(keep_inside(9999, 9999, 76, 76, screen), (1920 - 76 - 12, 1080 - 76 - 12));
        assert_eq!(keep_inside(-9999, -9999, 76, 76, screen), (12, 12));
    }

    #[test]
    fn a_panel_bigger_than_the_screen_still_gets_a_position_and_a_panic_never_owns_it() {
        // min > max would make clamp() abort the process, so the floor has to win.
        let tiny = (0, 0, 300, 200);
        assert_eq!(keep_inside(0, 0, 520, 640, tiny), (12, 12));
        assert_eq!(keep_inside(5000, 5000, 520, 640, tiny), (12, 12));
    }

    #[test]
    fn every_position_a_drag_may_produce_keeps_the_window_reachable() {
        let screen = (0, 0, 1920, 1080);
        for x in [-4000i32, -1, 0, 960, 1919, 4000] {
            for y in [-4000i32, -1, 0, 540, 1079, 4000] {
                let (nx, ny) = keep_inside(x, y, 520, 640, screen);
                assert!(nx >= 12 && ny >= 12, "the edge must stay grabbable: {nx},{ny}");
                assert!(nx + 520 <= 1920 - 12 && ny + 640 <= 1080 - 12);
            }
        }
    }
}
