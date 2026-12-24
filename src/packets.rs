//! What a server tells the client that the client itself does not keep: health and attributes of
//! the entities (their synced data in Java), and MaLiLib's `TickUtils.Data` (the measured TPS).
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

pub const ATTRIBUTES: [&str; 3] = ["minecraft:movement_speed", "minecraft:jump_strength", "minecraft:max_health"];

#[derive(Default, Clone, Copy)]
pub struct Seen {
    pub health: Option<f32>,
    pub attributes: [Option<f64>; 3],
}

static SEEN: LazyLock<Mutex<HashMap<i32, Seen>>> = LazyLock::new(Mutex::default);

fn with<R>(f: impl FnOnce(&mut HashMap<i32, Seen>) -> R) -> R {
    f(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()))
}

pub fn clear() {
    with(HashMap::clear);
}

pub fn forget(id: i32) {
    with(|s| s.remove(&id));
}

pub fn health(id: i32, health: f32) {
    with(|s| s.entry(id).or_default().health = Some(health));
}

pub fn attribute(id: i32, index: usize, value: f64) {
    with(|s| s.entry(id).or_default().attributes[index] = Some(value));
}

pub fn seen(id: u32) -> Seen {
    with(|s| s.get(&(id as i32)).copied().unwrap_or_default())
}

/// `TickUtils.Data`: the parts a server without Servux or Carpet fills.
pub struct Ticks {
    pub rate: f64,
    pub tps: f64,
    pub mspt: f64,
    pub actual: f64,
    pub valid: bool,
    pub synced: bool,
    pub frozen: bool,
    last: Option<(i64, Instant)>,
}

pub static TICKS: Mutex<Ticks> =
    Mutex::new(Ticks { rate: 20.0, tps: -1.0, mspt: -1.0, actual: -1.0, valid: false, synced: false, frozen: false, last: None });

/// `updateNanoTick`
pub fn time(game_time: i64) {
    let mut t = TICKS.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if let Some((tick, at)) = t.last {
        let elapsed = game_time - tick;
        if elapsed > 0 && elapsed < 20 {
            return;
        }
        if elapsed > 0 {
            t.mspt = now.duration_since(at).as_nanos() as f64 / elapsed as f64 / 1_000_000.0;
            t.actual = 1000.0 / t.mspt;
            t.tps = if t.mspt <= 50.0 { t.rate } else { t.actual };
            t.valid = true;
        }
    }
    t.last = Some((game_time, now));
    t.synced = true;
}

/// `updateTickRate`; the frozen flag is the level's `tickRateManager`.
pub fn tick_rate(rate: f32, frozen: bool) {
    let mut t = TICKS.lock().unwrap_or_else(|e| e.into_inner());
    t.rate = if (1.0..=10000.0).contains(&rate) { rate.into() } else { 20.0 };
    t.frozen = frozen;
}

/// `InfoLineServerTPS` with estimated values.
pub fn tps_line() -> Option<String> {
    let t = TICKS.lock().unwrap_or_else(|e| e.into_inner());
    if !t.valid {
        return None;
    }
    let color = if t.tps >= 20.0 { 'a' } else { 'c' };
    let slow = if t.mspt <= 51.0 { 'a' } else { 'c' };
    let state = if t.synced && t.actual / 3.0 > t.rate {
        " [\u{a7}d\u{a7}lSprinting\u{a7}r]"
    } else if t.frozen {
        " [\u{a7}b\u{a7}lFrozen\u{a7}r]"
    } else {
        ""
    };
    Some(format!("Server TPS: \u{a7}{color}{:.1}\u{a7}r (MSPT [est]: \u{a7}{slow}{:.1}\u{a7}r){state}", t.tps, t.mspt))
}
