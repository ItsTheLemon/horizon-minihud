//! `DebugInfoUtils`, `DebugDataManager.shouldShowDebugHudFix` and `LavaDebugRenderer`: the toggles that switch the
//! game's own debug entries, kept the same both ways. The game's side is `src/mixin/debug_stats.rs`.
use std::sync::Mutex;

use mod_api::{WorldDepth, WorldDrawContext, WorldQuad, WorldText};

use crate::malilib::config::ConfigFile;
use crate::options;

/// `RendererToggle` and its `DebugScreenEntries` path.
pub const ENTRIES: [(&str, &str); 14] = [
    ("debugChunkBorder", "chunk_borders"),
    ("debugEntityHitboxes", "entity_hitboxes"),
    ("debugBlockOutline", "visualize_solid_faces"),
    ("debugWaterEnabled", "visualize_water_levels"),
    ("debugHeightmapEnabled", "visualize_heightmap"),
    ("debugCollisionBoxEnabled", "visualize_collision_boxes"),
    ("debugSupportingBlock", "visualize_entity_supporting_blocks"),
    ("debugBlockLightEnabled", "visualize_block_light_levels"),
    ("debugSkyLightEnabled", "visualize_sky_light_levels"),
    ("debugChunkLoading", "visualize_chunks_on_server"),
    ("debugSkylightSectionsEnabled", "visualize_sky_light_sections"),
    ("debugChunkSectionOctree", "chunk_section_octree"),
    ("debugChunkSectionPaths", "chunk_section_paths"),
    ("debugChunkSectionVisibility", "chunk_section_visibility"),
];

/// A lava block's position, surface height and amount.
pub type Lava = ([i32; 3], f64, u8);

#[derive(Default)]
struct Shared {
    /// `isCurrentlyEnabled` of `ENTRIES`, as the game said last.
    game: Option<[bool; 14]>,
    /// What both sides agreed on last.
    synced: Option<[bool; 14]>,
    /// Toggles the game has still to do.
    asked: Vec<(usize, bool)>,
    text_shown: bool,
    lava_on: bool,
    lava: Vec<Lava>,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { game: None, synced: None, asked: Vec::new(), text_shown: false, lava_on: false, lava: Vec::new() });

fn shared() -> std::sync::MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

/// For the game: the toggles to do now.
pub fn asked() -> Vec<(usize, bool)> {
    std::mem::take(&mut shared().asked)
}

/// For the game: the entries' state, and whether F3 or one of its text entries is on.
pub fn report(game: [bool; 14], text_shown: bool) {
    let mut s = shared();
    s.text_shown = text_shown;
    if s.asked.is_empty() {
        s.game = Some(game);
    }
}

pub fn wants_lava() -> bool {
    shared().lava_on
}

pub fn put_lava(lava: Vec<Lava>) {
    shared().lava = lava;
}

/// `shouldShowDebugHudFix`.
pub fn hud_allowed() -> bool {
    !shared().text_shown
}

/// `toggleDebugRenderer` for a changed option, `onUpdateVisibleEntries` for a changed entry.
pub fn sync(c: &mut ConfigFile) {
    let mut s = shared();
    let find = |name: &str| options::RENDERERS.iter().find(|o| o.name == name);
    s.lava_on = find("debugLavaEnabled").is_some_and(|o| o.bool(c));
    if !s.lava_on {
        s.lava.clear();
    }
    let Some(game) = s.game.filter(|_| s.asked.is_empty()) else { return };
    let before = s.synced.unwrap_or(game.map(|v| !v));
    let mut now = game;
    for (i, (name, _)) in ENTRIES.iter().enumerate() {
        let Some(o) = find(name) else { continue };
        let on = o.bool(c);
        if on == game[i] {
            continue;
        }
        if game[i] != before[i] {
            o.set_bool(c, game[i]);
        } else {
            s.asked.push((i, on));
            now[i] = on;
        }
    }
    s.synced = Some(now);
    if !s.asked.is_empty() {
        s.game = None;
    }
}

/// `LavaDebugRenderer.emitGizmos`: orange at 15%, the amount in black over it.
pub fn draw_lava(out: &mut dyn WorldDrawContext) {
    let s = shared();
    let mut quads = Vec::new();
    for ([x, y, z], height, _) in &s.lava {
        let [x, y, z] = [*x, *y, *z].map(f64::from);
        let (a, b) = ([x + 0.01, y + 0.01, z + 0.01], [x + 0.99, y + height, z + 0.99]);
        for n in 0..3 {
            let (u, v) = ((n + 1) % 3, (n + 2) % 3);
            for at in [a[n], b[n]] {
                let corners = [(a[u], a[v]), (b[u], a[v]), (b[u], b[v]), (a[u], b[v])].map(|(p, q)| {
                    let mut c = [0.0; 3];
                    (c[n], c[u], c[v]) = (at, p, q);
                    c
                });
                quads.push(WorldQuad::new(corners, 0x26ff_7f00, WorldDepth::Tested));
            }
        }
    }
    for part in quads.chunks(512) {
        if out.quads(part).is_err() {
            break;
        }
    }
    for ([x, y, z], height, amount) in &s.lava {
        let at = [f64::from(*x) + 0.5, f64::from(*y) + height, f64::from(*z) + 0.5];
        // `TextGizmo.Style`: 0.32 of a block a line, where a name tag has 0.025 a pixel.
        let text = WorldText::new(at, amount.to_string(), 0xff00_0000, WorldDepth::ThroughWalls).scale(0.8);
        if out.text(&text).is_err() {
            break;
        }
    }
}
