//! `OverlayRendererSpawnChunks`, `OverlayRendererBiomeBorders` and
//! `OverlayRendererHandheldBeaconRange`.
use std::collections::HashMap;
use std::sync::Mutex;

use mod_api::{ClientHost, Hand, LevelRef, WorldDrawContext};

use crate::malilib::config::ConfigFile;
use crate::malilib::overlay::Overlay;
use crate::options;

/// The world spawn block, read by the integrated server's tick.
pub static SPAWN: Mutex<Option<[i32; 3]>> = Mutex::new(None);

fn color(c: &ConfigFile, name: &str) -> u32 {
    options::COLORS.iter().find(|o| o.name == name).map_or(0, |o| o.color(c))
}

fn flag(c: &ConfigFile, name: &str) -> bool {
    options::GENERIC.iter().find(|o| o.name == name).is_some_and(|o| o.bool(c))
}

fn int(c: &ConfigFile, name: &str) -> i32 {
    options::GENERIC.iter().find(|o| o.name == name).map_or(0, |o| o.int(c) as i32)
}

fn width(c: &ConfigFile) -> f32 {
    options::GENERIC.iter().find(|o| o.name == "defaultLineWidth").map_or(2.0, |o| o.double(c) as f32)
}

/// `RenderUtils.roundUp`.
fn round_up(value: f64, interval: f64) -> f64 {
    if value == 0.0 {
        return interval;
    }
    let interval = if value < 0.0 { -interval } else { interval };
    let rest = value % interval;
    if rest == 0.0 { value } else { value + interval - rest }
}

/// `renderWallQuads` and `renderWallFakeOutlines` every 16 blocks: a wall from `a` to `b`.
fn wall(out: &mut Overlay, a: [f64; 3], b: [f64; 3], color: u32, width: f32) {
    out.quad([[a[0], b[1], a[2]], [a[0], a[1], a[2]], [b[0], a[1], b[2]], [b[0], b[1], b[2]]], color);
    let solid = color | 0xFF00_0000;
    let mut y = round_up(a[1], 16.0);
    while y <= b[1] {
        out.line([a[0], y, a[2]], [b[0], y, b[2]], solid, width);
        y += 16.0;
    }
    let along = if a[0] == b[0] { 2 } else { 0 };
    let mut t = round_up(a[along], 16.0);
    while t <= b[along] {
        let (mut from, mut to) = (a, [a[0], b[1], a[2]]);
        (from[along], to[along]) = (t, t);
        out.line(from, to, solid, width);
        t += 16.0;
    }
}

/// `calculateBoxes`: the four walls of the chunk square, clipped to twice the view distance.
fn walls(corners: ([i32; 3], [i32; 3]), eye: [f64; 3], view: i32) -> Vec<([f64; 3], [f64; 3])> {
    let (lo, hi) = corners;
    let far = view * 32;
    let (cx, cz) = (eye[0].floor() as i32, eye[2].floor() as i32);
    let (min_x, max_x, min_z, max_z) = (cx - far, cx + far, cz - far, cz + far);
    let (y0, y1) = (f64::from(lo[1]), f64::from(hi[1]) + 1.0);
    let mut out = Vec::new();
    if min_x <= hi[0] && max_x >= lo[0] {
        let (x0, x1) = (f64::from(lo[0].max(min_x)), f64::from(hi[0].min(max_x)) + 1.0);
        for (near, z) in [(lo[2], lo[2]), (hi[2], hi[2] + 1)] {
            if min_z <= near && max_z >= near {
                out.push(([x0, y0, f64::from(z)], [x1, y1, f64::from(z)]));
            }
        }
    }
    if min_z <= hi[2] && max_z >= lo[2] {
        let (z0, z1) = (f64::from(lo[2].max(min_z)), f64::from(hi[2].min(max_z)) + 1.0);
        for (near, x) in [(lo[0], lo[0]), (hi[0], hi[0] + 1)] {
            if min_x <= near && max_x >= near {
                out.push(([f64::from(x), y0, z0], [f64::from(x), y1, z1]));
            }
        }
    }
    out
}

/// The spawn chunk overlay: `real` around the world spawn, else following the player.
#[derive(Default)]
pub struct SpawnChunks {
    overlay: Overlay,
    built: Option<([i32; 3], i32, bool, bool)>,
}

impl SpawnChunks {
    pub fn clear(&mut self) {
        self.overlay.clear();
        self.built = None;
    }

    pub fn update(&mut self, host: &dyn ClientHost, c: &ConfigFile, level: LevelRef, eye: [f64; 3], real: bool) {
        let center = if real {
            let spawn = *SPAWN.lock().unwrap_or_else(|e| e.into_inner());
            spawn.filter(|_| host.dimension().ends_with("overworld"))
        } else {
            host.local_player()
                .and_then(|p| p.entity().position(host))
                .map(|p| [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32])
        };
        let Some(center) = center else { return self.clear() };
        // The spawn chunk game rule is gone, so the real overlay only knows the spawn block.
        let radius = if real { None } else { Some(host.graphics_options().simulation_distance) };
        let who = if real { "Real" } else { "Player" };
        let outer = flag(c, &format!("spawn{who}OuterOverlayEnabled"));
        let redstone = flag(c, &format!("spawn{who}RedstoneOverlayEnabled"));
        let key = (center, radius.unwrap_or(0), outer, redstone);
        let moved = self.built.is_none_or(|(at, r, o, y)| {
            (at[0], at[2], r, o, y) != (center[0], center[2], key.1, outer, redstone) || (at[1] - center[1]).abs() > 16
        });
        if !moved {
            return;
        }
        let Some((min_y, height)) = level.height(host) else { return };
        self.built = Some(key);
        self.overlay.clear();
        let kind = |k: &str| color(c, &format!("spawn{who}{k}OverlayColor"));
        let (a, b) = (
            center.map(|v| f64::from(v) - 0.001),
            center.map(|v| f64::from(v) + 1.001),
        );
        self.overlay.box_sides(a, b, kind("Entity"));
        self.overlay.box_edges(a, b, 0xFFFF_FFFF, width(c));
        let Some(radius) = radius else { return };
        let (cx, cz) = (center[0] >> 4, center[2] >> 4);
        let view = host.graphics_options().render_distance;
        for (range, name, on) in [
            (radius + 12, "Outer", outer),
            (radius + 1, "Lazy", true),
            (radius, "Redstone", redstone),
            (radius - 1, "Entity", true),
        ] {
            if !on {
                continue;
            }
            let lo = [(cx - range) << 4, min_y, (cz - range) << 4];
            let hi = [((cx + range) << 4) + 15, min_y + height, ((cz + range) << 4) + 15];
            for (a, b) in walls((lo, hi), eye, view) {
                wall(&mut self.overlay, a, b, kind(name), width(c));
            }
        }
    }

    pub fn draw(&self, out: &mut dyn WorldDrawContext) {
        if !self.overlay.is_empty() {
            self.overlay.draw(out);
        }
    }
}

/// `addCustomColorMappings`.
const BIOME_COLORS: [(&str, u32); 105] = [
    ("badlands", 0xFFC040),
    ("badlands_plateau", 0xFFC040),
    ("bamboo_jungle", 0x50FF10),
    ("bamboo_jungle_hills", 0x50FF10),
    ("basalt_deltas", 0x888888),
    ("beach", 0xF2EFC2),
    ("birch_forest", 0x45D69B),
    ("birch_forest_hills", 0x45D69B),
    ("cherry_grove", 0xEFBAF1),
    ("cold_ocean", 0x0709EB),
    ("crimson_forest", 0xFF0713),
    ("dappled_forest", 0xF23E17),
    ("dark_forest", 0x009301),
    ("dark_forest_hills", 0x6DA77C),
    ("deep_cold_ocean", 0x261FB4),
    ("deep_dark", 0x1F2E35),
    ("deep_frozen_ocean", 0x1F69B4),
    ("deep_lukewarm_ocean", 0x1FB3B4),
    ("deep_ocean", 0x1D41E4),
    ("deep_warm_ocean", 0x1DC5E4),
    ("desert", 0xF2EE01),
    ("desert_hills", 0xF2B801),
    ("desert_lakes", 0xC0F201),
    ("dripstone_caves", 0xB29268),
    ("end_barrens", 0x8C77B2),
    ("end_highlands", 0xF0C136),
    ("end_midlands", 0xE7F036),
    ("eroded_badlands", 0xE278A9),
    ("flower_forest", 0x71E78B),
    ("forest", 0x21A13D),
    ("frozen_ocean", 0x79C7EC),
    ("frozen_peaks", 0x5F9BA9),
    ("frozen_river", 0xBDDEED),
    ("giant_spruce_taiga", 0xCB710B),
    ("giant_spruce_taiga_hills", 0xB74615),
    ("giant_tree_taiga", 0xC29E45),
    ("giant_tree_taiga_hills", 0xBBAA7F),
    ("gravelly_mountains", 0x939088),
    ("grove", 0x88B8AA),
    ("ice_caves", 0x92B9FE),
    ("ice_spikes", 0x24FBFF),
    ("jagged_peaks", 0x6E8286),
    ("jungle", 0x72EF5D),
    ("jungle_edge", 0x3DE296),
    ("jungle_hills", 0x26AD6F),
    ("lukewarm_ocean", 0x22D9E6),
    ("lush_caves", 0x4ACE47),
    ("mangrove_swamp", 0x313D1F),
    ("meadow", 0x4F7B48),
    ("modified_badlands_plateau", 0x7F7B21),
    ("modified_gravelly_mountains", 0x678FA4),
    ("modified_jungle", 0x9FE961),
    ("modified_jungle_edge", 0x69BC23),
    ("modified_wooded_badlands_plateau", 0xBCB623),
    ("mountain_edge", 0x818181),
    ("mountains", 0xC5C5C5),
    ("mushroom_field_shore", 0xEC7F5E),
    ("mushroom_fields", 0xE625EA),
    ("nether_wastes", 0xA95355),
    ("ocean", 0x0926ED),
    ("old_growth_birch_forest", 0x56A45D),
    ("old_growth_pine_taiga", 0xC29E45),
    ("old_growth_spruce_taiga", 0xCB710B),
    ("pale_garden", 0x747668),
    ("plains", 0x1EA128),
    ("river", 0x2D6EDA),
    ("savanna", 0xBEBB61),
    ("savanna_plateau", 0xEBE433),
    ("shattered_savanna", 0xEBB433),
    ("shattered_savanna_plateau", 0xB19D6F),
    ("small_end_islands", 0xA083E0),
    ("snowy_beach", 0xE0DD95),
    ("snowy_mountains", 0xDDDDDD),
    ("snowy_plains", 0xE6F4F7),
    ("snowy_slopes", 0xB0C3CD),
    ("snowy_taiga", 0xC9EFC5),
    ("snowy_taiga_hills", 0x4FB043),
    ("snowy_taiga_mountains", 0xA1BBE9),
    ("snowy_tundra", 0x62A15A),
    ("soul_sand_valley", 0x694935),
    ("sparse_jungle", 0x3DE296),
    ("stone_shore", 0xABABAB),
    ("stony_peaks", 0x7C7C7C),
    ("stony_shore", 0xABABAB),
    ("sulfur_caves", 0xC9B967),
    ("sunflower_plains", 0x93DF19),
    ("swamp", 0x27960B),
    ("swamp_hills", 0x89D267),
    ("taiga", 0x026900),
    ("taiga_hills", 0x405C3F),
    ("taiga_mountains", 0x759875),
    ("tall_birch_forest", 0x56A45D),
    ("tall_birch_hills", 0x7CE985),
    ("the_end", 0xC7E030),
    ("the_void", 0xF218F3),
    ("warm_ocean", 0x189EF4),
    ("warped_forest", 0x2797A0),
    ("windswept_forest", 0x97B994),
    ("windswept_gravelly_hills", 0x939088),
    ("windswept_hills", 0xC5C5C5),
    ("windswept_savanna", 0xEBB433),
    ("wooded_badlands", 0xCBAA3D),
    ("wooded_badlands_plateau", 0xCBAA3D),
    ("wooded_hills", 0x3BAC30),
    ("wooded_mountains", 0x97B994),
];

/// DOWN, UP, NORTH, SOUTH, WEST, EAST.
const STEPS: [[isize; 3]; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

/// A merged run of faces: where it starts, its side, `width` by `height`, and whose biome.
#[derive(Clone, Copy)]
struct Face {
    at: [i32; 3],
    side: usize,
    width: i32,
    height: i32,
    biome: u16,
}

/// `buildQuadsFromBiomeData` and `buildStripsToQuads` for the section at `section`; `biomes` is
/// its 18 cubed with the neighbours, indexed x, y, z.
fn faces(section: [i32; 3], biomes: &[u16]) -> Vec<Face> {
    let get = |p: [usize; 3]| biomes[p[0] * 324 + p[1] * 18 + p[2]];
    let adjacent = |p: [usize; 3], s: usize| {
        get(std::array::from_fn(|i| p[i].wrapping_add_signed(STEPS[s][i])))
    };
    let min = section.map(|v| v * 16 - 1);
    // Strips by their start within the section and their side: length and biome.
    let mut strips: HashMap<([usize; 3], usize), (usize, u16)> = HashMap::new();
    let mut order = Vec::new();
    for (axis, sides) in [(0, [2usize, 3, 0, 1].as_slice()), (2, [4, 5].as_slice())] {
        for y in 1..17 {
            for other in 1..17 {
                let cell = |t: usize| if axis == 0 { [t, y, other] } else { [other, y, t] };
                let mut start = [0usize; 6];
                let mut last = None;
                for t in 1..=17 {
                    let biome = (t < 17).then(|| get(cell(t)));
                    for &s in sides {
                        let end = match biome {
                            None => true,
                            Some(b) => last != Some(b) || b == adjacent(cell(t), s),
                        };
                        if start[s] > 0 && end {
                            let from = cell(start[s]).map(|v| v - 1);
                            if let Some(run) = last {
                                strips.insert((from, s), (t - start[s], run));
                                order.push((from, s));
                            }
                            start[s] = 0;
                        }
                        if start[s] == 0 && biome.is_some_and(|b| b != adjacent(cell(t), s)) {
                            start[s] = t;
                        }
                    }
                    last = biome;
                }
            }
        }
    }
    let mut out = Vec::new();
    for key in order {
        let Some((length, biome)) = strips.remove(&key) else { continue };
        let (from, side) = key;
        let scan = if side >= 2 { 1 } else { 2 };
        let mut count = 1;
        let mut next = from;
        next[scan] += 1;
        while next[scan] < 16 && strips.get(&(next, side)) == Some(&(length, biome)) {
            strips.remove(&(next, side));
            next[scan] += 1;
            count += 1;
        }
        out.push(Face {
            at: std::array::from_fn(|i| min[i] + from[i] as i32 + 1),
            side,
            width: length as i32,
            height: count,
            biome,
        });
    }
    out
}

/// `renderInsetQuad` and `renderBiomeBorderFakeLines`.
fn face(out: &mut Overlay, f: &Face, color: u32, line: f32) {
    let inset = 0.0001;
    let mut at = f.at.map(f64::from);
    let (w, h) = (f64::from(f.width), f64::from(f.height));
    let normal = [1, 1, 2, 2, 0, 0][f.side];
    at[normal] += if f.side % 2 == 0 { inset } else { 1.0 - inset };
    // The quad's two edges: along the strip, then across the merge.
    let (u, v) = match normal {
        1 => (0, 2),
        2 => (0, 1),
        _ => (2, 1),
    };
    let point = |du: f64, dv: f64| {
        let mut p = at;
        p[u] += du;
        p[v] += dv;
        p
    };
    out.quad([point(0.0, 0.0), point(w, 0.0), point(w, h), point(0.0, h)], color);
    if out.lines.len() >= VIEW_BUDGET {
        return;
    }
    let solid = color | 0xFF00_0000;
    out.line(point(0.0, 0.0), point(0.0, h), solid, line);
    out.line(point(w, 0.0), point(w, h), solid, line);
    for d in 0..=f.height {
        out.line(point(0.0, f64::from(d)), point(w, f64::from(d)), solid, line);
    }
}

/// The most quads, and the most lines, a view takes.
const VIEW_BUDGET: usize = 4096;

/// Sections read a tick.
const SECTIONS_A_TICK: usize = 2;

#[derive(Default)]
pub struct Biomes {
    overlay: Overlay,
    names: Vec<String>,
    sections: HashMap<[i32; 3], Vec<Face>>,
    center: Option<[i32; 3]>,
    /// `lastUpdatePos`, and whether sections came in since (`needsRenderUpdate`).
    last: Option<[i32; 3]>,
    came: bool,
    dimension: String,
    shown: (Option<[i32; 3]>, usize, bool),
}

impl Biomes {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    fn name_id(&mut self, name: String) -> u16 {
        let at = self.names.iter().position(|n| *n == name).unwrap_or_else(|| {
            self.names.push(name);
            self.names.len() - 1
        });
        at as u16
    }

    pub fn update(&mut self, host: &dyn ClientHost, c: &ConfigFile, level: LevelRef, p: [f64; 3]) {
        let pos = p.map(|v| v.floor() as i32);
        if self.dimension != host.dimension() {
            self.clear();
            self.dimension = host.dimension().to_string();
        }
        let near = self.last.is_some_and(|l| (0..3).all(|i| (p[i] - f64::from(l[i])).abs() <= 16.0));
        if !near || std::mem::take(&mut self.came) {
            self.last = Some(pos);
            if self.center.is_none() || !flag(c, "biomeOverlayFixed") {
                self.center = Some(pos.map(|v| v >> 4));
            }
        }
        let Some(center) = self.center else { return };
        let Some((min_y, height)) = level.height(host) else { return };
        let view = host.graphics_options().render_distance;
        let across = int(c, "biomeOverlayRange").min(view);
        let up = int(c, "biomeOverlayRangeVertical").min(view);
        let (lo, hi) = ((center[1] - up).max(min_y >> 4), (center[1] + up).min((min_y + height - 1) >> 4));
        let mut wanted: Vec<[i32; 3]> = Vec::new();
        for x in center[0] - across..=center[0] + across {
            for z in center[2] - across..=center[2] + across {
                wanted.extend((lo..=hi).map(|y| [x, y, z]));
            }
        }
        wanted.sort_by_key(|s| (0..3).map(|i| (s[i] - center[i]).abs()).sum::<i32>());
        if self.sections.len() > 4000 {
            self.sections.clear();
        }
        let mut read = 0;
        for &section in &wanted {
            if read == SECTIONS_A_TICK {
                break;
            }
            if self.sections.contains_key(&section) {
                continue;
            }
            // The chunks around must be there, or the edge reads as a border with nothing.
            let loaded = (-1..=1).all(|dx| {
                (-1..=1).all(|dz| {
                    level.client_biome(host, [(section[0] + dx) * 16, section[1] * 16, (section[2] + dz) * 16]).is_some()
                })
            });
            if !loaded {
                continue;
            }
            let min = section.map(|v| v * 16 - 1);
            let mut biomes = Vec::with_capacity(18 * 18 * 18);
            for x in 0..18 {
                for y in 0..18 {
                    for z in 0..18 {
                        let at = [min[0] + x, (min[1] + y).clamp(min_y, min_y + height - 1), min[2] + z];
                        let name = level.client_biome(host, at).unwrap_or_default();
                        biomes.push(self.name_id(name));
                    }
                }
            }
            self.sections.insert(section, faces(section, &biomes));
            read += 1;
        }
        self.came = read > 0;
        let single = flag(c, "biomeOverlaySingleColor");
        let present = wanted.iter().filter(|s| self.sections.contains_key(*s)).count();
        if self.shown == (Some(center), present, single) && read == 0 {
            return;
        }
        self.shown = (Some(center), present, single);
        self.overlay.clear();
        let line = width(c);
        // Nearest first, as far as a view's budget of quads and lines goes.
        for f in wanted.iter().filter_map(|s| self.sections.get(s)).flatten() {
            if self.overlay.quads.len() >= VIEW_BUDGET {
                break;
            }
            let rgb = if single {
                0x30F030
            } else {
                let name = self.names[usize::from(f.biome)].trim_start_matches("minecraft:");
                BIOME_COLORS.iter().find(|(n, _)| *n == name).map_or(0x30F030, |(_, c)| *c)
            };
            // Alpha 0.25.
            face(&mut self.overlay, f, 0x4000_0000 | rgb, line);
        }
    }

    pub fn draw(&self, out: &mut dyn WorldDrawContext) {
        if !self.overlay.is_empty() {
            self.overlay.draw(out);
        }
    }
}

/// The range a held beacon would cover: tier 4, or the hotbar slot's while sneaking.
#[derive(Default)]
pub struct HeldBeacon {
    overlay: Overlay,
}

impl HeldBeacon {
    pub fn clear(&mut self) {
        self.overlay.clear();
    }

    pub fn update(&mut self, host: &dyn ClientHost, c: &ConfigFile) {
        self.overlay.clear();
        let holds = host.local_held_stack(Hand::Main).is_some_and(|s| s.item().id(host) == "minecraft:beacon");
        let Some(player) = host.local_player().filter(|_| holds) else { return };
        let entity = player.entity();
        let Some(p) = entity.position(host) else { return };
        let tier = if entity.is_crouching(host) == Some(true) {
            host.local_selected_slot().map_or(4, |s| (i32::from(s) + 1).min(4))
        } else {
            4
        };
        let range = f64::from(tier * 10 + 10);
        let [x, y, z] = p.map(f64::floor);
        let (a, b) = ([x - range, y - range, z - range], [x + range + 1.0, y + range + 24.0, z + range + 1.0]);
        let rgb = color(c, &format!("beaconRangeLvl{tier}")) & 0x00FF_FFFF;
        // Alpha 0.3.
        self.overlay.box_sides(a, b, 0x4D00_0000 | rgb);
        self.overlay.box_edges(a, b, 0xFF00_0000 | rgb, width(c));
    }

    pub fn draw(&self, out: &mut dyn WorldDrawContext) {
        if !self.overlay.is_empty() {
            self.overlay.draw(out);
        }
    }
}
