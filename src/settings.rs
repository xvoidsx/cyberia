use config::Config;
use log::{info, warn};
use matrix_sdk::ruma::RoomId;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::sync::{LazyLock, Mutex, RwLock, RwLockReadGuard};
use std::time::Duration;
use std::{fs, thread};

const DEFAULT_CONFIG: &str = "reactions = [ \"❤️\", \"👍\", \"👎\", \"😂\", \"‼️\", \"❓️\"]\neffects = true\n";

/// Runtime override for the effects toggle (`:effects`), checked before
/// the config file so one command flips the whole show without editing
/// anything on disk. None means "follow the config".
static EFFECTS_OVERRIDE: LazyLock<Mutex<Option<bool>>> = LazyLock::new(|| Mutex::new(None));

/// The wired effects (glitch, rain, shimmer, breathe, all of it) are on
/// unless the config says `effects = false` or `:effects` turned them
/// off at runtime. Default on: this is cyberia's look.
pub fn effects_enabled() -> bool {
    if let Some(v) = *EFFECTS_OVERRIDE.lock().unwrap() {
        return v;
    }
    get_settings().get("effects").unwrap_or(true)
}

/// Flip the runtime effects switch; returns the new state.
pub fn toggle_effects() -> bool {
    // read first, then lock: effects_enabled() takes the same lock.
    let next = !effects_enabled();
    *EFFECTS_OVERRIDE.lock().unwrap() = Some(next);
    next
}

static SETTINGS: LazyLock<RwLock<Config>> = LazyLock::new(|| RwLock::new(build_settings()));

static OVERRIDES: LazyLock<Mutex<HashMap<String, HashSet<String>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn get_path() -> PathBuf {
    // cyberia is the new home; fall back to the old matui dir so existing
    // installs migrate seamlessly.
    let base = dirs::config_dir().expect("no config directory");
    let mut path = base.join("cyberia");
    if !path.exists() && base.join("matui").exists() {
        path = base.join("matui");
    }
    path.push("config.toml");

    path
}

fn build_settings() -> Config {
    let config = Config::builder()
        .add_source(config::File::from(get_path().as_path()))
        .build();

    match config {
        Ok(c) => c,
        Err(error) => {
            info!("could not load config: {}", error);
            Config::default()
        }
    }
}

pub fn get_settings() -> RwLockReadGuard<'static, Config> {
    SETTINGS.read().unwrap()
}

fn with_override_set<F, R>(key: &str, f: F) -> R
where
    F: FnOnce(&mut std::collections::HashSet<String>) -> R,
{
    let mut overrides = OVERRIDES.lock().unwrap();
    let set = overrides.entry(key.to_string()).or_default();
    f(set)
}

fn overridden(key: &str, value: &str) -> bool {
    with_override_set(key, |set| set.contains(value))
}

pub fn is_muted(room: &RoomId) -> bool {
    if overridden("muted", room.as_ref()) {
        return true;
    }

    if overridden("unmuted", room.as_ref()) {
        return false;
    }

    let muted: Vec<String> = get_settings().get("muted").unwrap_or_default();
    muted.iter().any(|m| m == "*" || m == room.as_str())
}

pub fn toggle_mute(room: &RoomId) {
    if is_muted(room) {
        unmute(room);
    } else {
        mute(room);
    }
}

fn mute(room: &RoomId) {
    with_override_set("muted", |set| {
        set.insert(room.to_string());
    });

    with_override_set("unmuted", |set| {
        set.remove(&room.to_string());
    });
}

fn unmute(room: &RoomId) {
    with_override_set("unmuted", |set| {
        set.insert(room.to_string());
    });

    with_override_set("muted", |set| {
        set.remove(&room.to_string());
    });
}

pub fn clean_vim() -> bool {
    get_settings().get("clean_vim").unwrap_or_default()
}

pub fn max_events() -> usize {
    let max: Option<i32> = get_settings().get("max_events").ok();

    match max {
        Some(-1) => usize::MAX,
        Some(i) if i > 0 => i as usize,
        Some(_) => {
            warn!("invalid max_events; setting to 8192");
            8192
        }
        None => 8192,
    }
}

pub fn mentions_override_mute() -> bool {
    get_settings().get("mentions_override_mute").unwrap_or(true)
}

pub fn message_line_limit() -> usize {
    let limit: Option<i32> = get_settings().get("message_line_limit").ok();

    match limit {
        Some(i) if i > 0 => i as usize,
        _ => 20,
    }
}

fn watch_internal() {
    let (tx, rx) = channel();

    let mut watcher: RecommendedWatcher = Watcher::new(
        tx,
        notify::Config::default().with_poll_interval(Duration::from_secs(2)),
    )
    .unwrap();

    watcher
        .watch(get_path().parent().unwrap(), RecursiveMode::NonRecursive)
        .unwrap();

    loop {
        match rx.recv() {
            Ok(Ok(Event {
                kind: notify::event::EventKind::Modify(_),
                ..
            })) => {
                info!("config.toml written; refreshing configuration");
                *SETTINGS.write().unwrap() = build_settings();
            }
            Err(e) => warn!("watch error: {:?}", e),
            _ => {}
        }
    }
}

pub fn watch_settings_forever() {
    // Create the config if it isn't there.
    let path = get_path();

    if !path.exists() {
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();
        fs::write(path, DEFAULT_CONFIG).unwrap();
    }

    // Spawn a thread to keep an eye on it
    thread::spawn(|| {
        watch_internal();
    });
}
