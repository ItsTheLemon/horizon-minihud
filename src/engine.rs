//! What only the game's own code can read: the process's memory and the sections drawn. A mixin at
//! the HUD pass hands them over while an info line asks for them.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// The F3 counts: particles, entities drawn and held, block entities, and `gatherChunkSourceStats`.
#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub particles: usize,
    pub drawn: usize,
    pub entities: usize,
    pub block_entities: usize,
    pub storage: usize,
    pub chunks: usize,
    pub entity_sections: usize,
}

#[derive(Clone, Copy, Default)]
pub struct Engine {
    /// Used, allocated and maximum bytes, as Horizon's F3 `Mem:` lines.
    pub memory: Option<[u64; 3]>,
    /// Drawn sections, all sections of the view area, render distance, meshes queued.
    pub sections: Option<(usize, usize, i32, usize)>,
    pub stats: Option<Stats>,
    /// The End's own clock (`Level.getDefaultClockTime`), while asked for.
    pub end_clock: Option<i64>,
    /// `DifficultyInstance.getEffectiveDifficulty`.
    pub difficulty: Option<f32>,
}

static WANTED: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Engine> = Mutex::new(Engine { memory: None, sections: None, stats: None, end_clock: None, difficulty: None });
static ASKED: Mutex<([i32; 3], bool)> = Mutex::new(([0; 3], false));

/// The camera's block, and whether `dayTime` is the End's own clock (`displayEndClock`).
pub fn ask(pos: [i32; 3], end_clock: bool) {
    *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = (pos, end_clock);
}

pub fn asked() -> ([i32; 3], bool) {
    *ASKED.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_wanted(wanted: bool) {
    WANTED.store(wanted, Ordering::Relaxed);
}

pub fn wanted() -> bool {
    WANTED.load(Ordering::Relaxed)
}

pub fn put(engine: Engine) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = engine;
}

pub fn get() -> Engine {
    *LAST.lock().unwrap_or_else(|e| e.into_inner())
}

/// Horizon reads no memory on macOS for its own F3, so: the resident set, what the allocator has
/// committed and the machine's RAM, as `ProcessMemory` gives on Linux.
pub fn memory_of(resident: Option<u64>, committed: u64) -> Option<[u64; 3]> {
    let used = resident?;
    Some([used, committed.max(used), ram()?])
}

#[cfg(target_os = "macos")]
fn ram() -> Option<u64> {
    unsafe extern "C" {
        fn sysctlbyname(
            name: *const u8,
            old: *mut u64,
            old_len: *mut usize,
            new: *const u8,
            new_len: usize,
        ) -> i32;
    }
    static RAM: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *RAM.get_or_init(|| {
        let (mut value, mut size) = (0u64, size_of::<u64>());
        // SAFETY: the name ends in NUL, and the call writes at most `size` bytes into `value`.
        let failed = unsafe { sysctlbyname(c"hw.memsize".as_ptr().cast(), &mut value, &mut size, std::ptr::null(), 0) };
        (failed == 0 && value > 0).then_some(value)
    })
}

#[cfg(not(target_os = "macos"))]
fn ram() -> Option<u64> {
    None
}
