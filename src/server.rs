//! What the integrated server's own code hands over once a tick for the player's level: the spawn
//! counts, the weather timers, the tick times and the structure starts (`MobCapDataHandler`,
//! `HudDataManager`, `TickUtils`, `DataStorage.updateStructureDataFromIntegratedServer`).

use std::sync::Mutex;

/// `StructureData`: the start's box and its pieces', both ends inclusive.
#[derive(Clone, PartialEq)]
pub struct Structure {
    pub name: String,
    pub main: [i32; 6],
    pub parts: Vec<[i32; 6]>,
}

#[derive(Clone, Default)]
pub struct Level {
    pub dimension: String,
    /// The spawnable chunk count and the mobs of each `MobCategory`, in its order.
    pub mobs: Option<(i32, [i32; 8])>,
    /// Clear, rain and thunder time, raining, thundering.
    pub weather: Option<([i32; 3], bool, bool)>,
    pub entities: usize,
    pub chunks: usize,
    /// The last ticks' lengths in nanoseconds.
    pub tick_nanos: Vec<u64>,
    pub tick_rate: f32,
    pub sprinting: bool,
    pub frozen: bool,
}

/// What the client wants to know: the level, and the chunk and radius to look for structures in.
#[derive(Clone, Default)]
pub struct Want {
    pub dimension: String,
    pub structures: Option<([i32; 2], i32)>,
}

static WANT: Mutex<Option<Want>> = Mutex::new(None);
static LEVEL: Mutex<Option<Level>> = Mutex::new(None);
static STRUCTURES: Mutex<Vec<Structure>> = Mutex::new(Vec::new());

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn ask(want: Option<Want>) {
    if want.is_none() {
        *lock(&LEVEL) = None;
        lock(&STRUCTURES).clear();
    }
    *lock(&WANT) = want;
}

pub fn wanted(dimension: &str) -> Option<Want> {
    lock(&WANT).clone().filter(|w| w.dimension == dimension)
}

pub fn put(level: Level, structures: Option<Vec<Structure>>) {
    *lock(&LEVEL) = Some(level);
    if let Some(found) = structures {
        *lock(&STRUCTURES) = found;
    }
}

pub fn level(dimension: &str) -> Option<Level> {
    lock(&LEVEL).clone().filter(|l| l.dimension == dimension)
}

pub fn structures() -> Vec<Structure> {
    let sync = crate::servux::sync();
    if sync.connected(crate::servux::STRUCTURES) {
        return sync.structures();
    }
    lock(&STRUCTURES).clone()
}
