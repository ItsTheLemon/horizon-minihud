//! `OverlayRendererLightLevel`. Positions are rescanned when the camera entity moves more than 4
//! blocks (or turns, with rotating numbers), as in Java; the geometry is built then and only
//! submitted each frame. Numbers and far markers are model copies, because a view takes 4096
//! lines and quads; the nearest markers are real lines at the Java line width.
use std::collections::HashMap;

use mod_api::{
    BlockState, ClientHost, PipelineQuad, HostBlockStates, Identifier, LevelRef, LightCoords, LightLayer, ModelInstance, StateCollision, WorldDepth,
    WorldDrawContext, WorldLine,
};

use crate::malilib::config::ConfigFile;
use crate::malilib::options::Opt;
use crate::options;

/// Markers drawn as lines (4 lines a square, 2 a cross); the rest of the view's lines are left
/// to the other overlays.
const LINE_SQUARES: usize = 768;

fn find(list: &'static [Opt], name: &str) -> &'static Opt {
    list.iter().find(|o| o.name == name).expect("generated option")
}
fn generic(name: &str) -> &'static Opt {
    find(&options::GENERIC, name)
}
fn color(c: &ConfigFile, name: &str) -> u32 {
    find(&options::COLORS, name).color(c)
}

/// The through-walls shader's buffer: 12 vectors, then 256 cells a tile.
pub const BUFFER_BYTES: u32 = (HEAD + MAX_TILES * 256) as u32 * 4;
const HEAD: usize = 48;
const MAX_TILES: usize = 1024;

/// What a block state means to the scan.
#[derive(Clone, Copy)]
struct Facts {
    /// Mobs can spawn on top of it.
    floor: bool,
    /// Neither air nor a liquid.
    solid: bool,
    /// `isClearForSpawnStripped` without its fluid test.
    open: bool,
    fluid_empty: bool,
    water: bool,
    conductor: bool,
    collision_empty: bool,
    /// `getShape().max(Y)`, negative infinity for no shape.
    top: f64,
}

struct Info {
    pos: [i32; 3],
    top_y: f64,
    block: i32,
    sky: i32,
}

#[derive(Default)]
pub struct LightLevel {
    facts: HashMap<BlockState, Facts>,
    last: Option<([i32; 3], u8)>,
    lines: Vec<WorldLine>,
    squares: Vec<ModelInstance>,
    crosses: Vec<ModelInstance>,
    numbers: [Vec<ModelInstance>; 16],
    /// `lightLevelRenderThrough`: a quad for each 16x16 tile of a height, and the shader's buffer.
    tiles: Vec<PipelineQuad>,
    cells: Vec<f32>,
    /// The chunks in reach that were loaded at the last scan.
    chunks: Vec<[i32; 2]>,
}

impl LightLevel {
    /// `setNeedsUpdate`: after a setting changes.
    pub fn invalidate(&mut self) {
        self.last = None;
    }

    pub fn clear(&mut self) {
        self.last = None;
        self.lines.clear();
        self.squares.clear();
        self.crosses.clear();
        self.numbers.iter_mut().for_each(Vec::clear);
        self.tiles.clear();
        self.cells.clear();
    }

    /// `needsUpdate` and `update`, for the camera entity's block `pos` and facing 0..4
    /// (south, west, north, east).
    pub fn update(&mut self, host: &dyn ClientHost, c: &ConfigFile, level: LevelRef, at: [f64; 3], facing: u8) {
        let pos = at.map(|v| v.floor() as i32);
        let rotate = generic("lightLevelNumberRotation").bool(c);
        // `markChunkChanged`: a chunk that has come in since the last scan.
        let radius = generic("lightLevelRange").int(c) as i32;
        let mut chunks = Vec::new();
        for x in (pos[0] - radius) >> 4..=(pos[0] + radius) >> 4 {
            for z in (pos[2] - radius) >> 4..=(pos[2] + radius) >> 4 {
                if level.is_loaded(host, [x * 16, pos[1].clamp(-64, 64), z * 16]) {
                    chunks.push([x, z]);
                }
            }
        }
        let came = chunks.iter().any(|at| !self.chunks.contains(at));
        self.chunks = chunks;
        if came {
            self.last = None;
        }
        if let Some((last, dir)) = self.last
            && (0..3).all(|i| (at[i] - f64::from(last[i])).abs() <= 4.0)
            && (!rotate || dir == facing)
        {
            return;
        }
        self.clear();
        let infos = self.scan(host, c, level, pos);
        if infos.is_empty() {
            return;
        }
        self.build(c, infos, pos, if rotate { facing } else { 2 });
        self.last = Some((pos, facing));
    }

    fn facts(&mut self, host: &dyn ClientHost, state: BlockState, skip_block_check: bool) -> Facts {
        if let Some(f) = self.facts.get(&state) {
            return *f;
        }
        let states = host.block_states();
        let name = state.block().id(host).to_string();
        let air = states.is_air(state).unwrap_or(false);
        let liquid = name == "minecraft:water" || name == "minecraft:lava";
        let floor = (skip_block_check && !air && !liquid) || states.is_valid_spawn(state, "minecraft:creeper").unwrap_or(false);
        let fluid = host.state_fluid_state(state);
        let fluid_empty = fluid.is_none_or(|f| f.is_empty());
        let water = fluid.is_some_and(|f| !f.is_empty() && host.fluid_in_tag(&f.fluid.id(host), "minecraft:water").unwrap_or(false));
        let (full, collision_empty) = match states.collision(state) {
            Some(StateCollision::Fixed(boxes)) => (boxes == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]], boxes.is_empty()),
            Some(StateCollision::Contextual(boxes)) => (false, boxes.is_empty()),
            // Positional shapes: a closed shulker box is a full block, the others are not.
            _ => (name.ends_with("shulker_box"), false),
        };
        let short = name.strip_prefix("minecraft:").unwrap_or(&name);
        let tagged = host.block_in_tag(state.block(), "minecraft:prevent_mob_spawning_inside").unwrap_or(false);
        // `EntityType.WITHER_SKELETON.isBlockDangerous`: fire immune, and immune to wither roses.
        let dangerous = matches!(short, "sweet_berry_bush" | "cactus" | "powder_snow");
        let open = !full && !signal_source(short) && !tagged && !dangerous;
        let top = host
            .state_outline(state)
            .map_or(f64::NEG_INFINITY, |b| b.iter().fold(f64::NEG_INFINITY, |m, b| m.max(b[4])));
        let conductor = states.is_redstone_conductor(state).unwrap_or(false);
        let f = Facts { floor, solid: !air && !liquid, open, fluid_empty, water, conductor, collision_empty, top };
        self.facts.insert(state, f);
        f
    }

    /// `updateLightLevels`.
    fn scan(&mut self, host: &dyn ClientHost, c: &ConfigFile, level: LevelRef, center: [i32; 3]) -> Vec<Info> {
        let radius = generic("lightLevelRange").int(c) as i32;
        let collision_check = generic("lightLevelCollisionCheck").bool(c);
        let under_water = generic("lightLevelUnderWater").bool(c);
        let auto_height = generic("lightLevelAutoHeight").bool(c);
        let skip = generic("lightLevelSkipBlockCheck").bool(c);
        // The facts depend on `skipBlockCheck`, so they are kept for one scan only.
        self.facts.clear();
        let simple = crate::link::simple_spawn_check(host);
        let mut out = Vec::new();
        let Some((min_y, height)) = level.height(host) else { return out };
        let top_height = min_y + height;
        let (start_y, end_y) = ((center[1] - radius).max(min_y), (center[1] + radius).min(top_height));
        for x in center[0] - radius..=center[0] + radius {
            for z in center[2] - radius..=center[2] + radius {
                if !level.is_loaded(host, [x, start_y.min(top_height - 1), z]) {
                    continue;
                }
                let mut below = level.block_state(host, [x, start_y - 1, z]);
                let mut state = level.block_state(host, [x, start_y, z]);
                for y in start_y..=end_y {
                    let up = level.block_state(host, [x, y + 1, z]);
                    let (floor_state, here, above) = (below, state, up);
                    below = here;
                    state = above;
                    // Unreadable positions (outside the build height) read as air in Java.
                    let Some(floor_state) = floor_state else { continue };
                    let floor = self.facts(host, floor_state, skip);
                    if !(if simple { floor.solid } else { floor.floor }) {
                        continue;
                    }
                    let here_facts = here.map(|s| self.facts(host, s, skip));
                    let above_facts = above.map(|s| self.facts(host, s, skip));
                    let fluid_empty = here_facts.is_none_or(|f| f.fluid_empty);
                    let spawn = if simple {
                        !here_facts.is_some_and(|f| f.conductor)
                    } else if fluid_empty && here_facts.is_none_or(|f| f.open) {
                        above_facts.is_none_or(|f| f.open)
                    } else if here_facts.is_some_and(|f| f.water) {
                        above_facts.is_some_and(|f| f.water)
                            && !level.block_state(host, [x, y + 2, z]).is_some_and(|s| self.facts(host, s, skip).conductor)
                    } else {
                        false
                    };
                    if !spawn
                        || (collision_check && !here_facts.is_none_or(|f| f.collision_empty))
                        || (!under_water && !fluid_empty)
                    {
                        continue;
                    }
                    let pos = [x, y, z];
                    let light = |layer, outside| {
                        if y < top_height { level.brightness(host, layer, pos).unwrap_or(outside) } else { outside }
                    };
                    let top = here_facts.map_or(f64::NEG_INFINITY, |f| f.top);
                    if !auto_height || top < 1.0 {
                        let top_y = if auto_height && top >= 0.0 { y as f64 + top } else { y as f64 };
                        out.push(Info { pos, top_y, block: light(LightLayer::Block, 0), sky: light(LightLayer::Sky, 15) });
                    }
                }
            }
        }
        out
    }

    /// `renderNumbers` and `renderMarkers`.
    fn build(&mut self, c: &ConfigFile, mut infos: Vec<Info>, center: [i32; 3], facing: u8) {
        let safe = generic("lightLevelThresholdSafe").int(c) as i32;
        let dim = generic("lightLevelThresholdDim").int(c) as i32;
        let offset = generic("lightLevelRenderOffset").double(c);
        let size = generic("lightLevelMarkerSize").double(c);
        let marker = generic("lightLevelMarkers").string(c);
        let marker_condition = generic("lightLevelMarkerCondition").string(c);
        let number_condition = generic("lightLevelNumberCondition").string(c);
        let mode = generic("lightLevelNumbers").string(c);
        let colored = generic("lightLevelColoredNumbers").bool(c);
        let depth = if generic("lightLevelRenderThrough").bool(c) { WorldDepth::ThroughWalls } else { WorldDepth::Tested };
        let width = generic("defaultLineWidth").double(c) as f32;
        let through = depth == WorldDepth::ThroughWalls;

        // Nearest first: they get the line markers.
        infos.sort_by_key(|i| (0..3).map(|a| (i.pos[a] - center[a]).pow(2)).sum::<i32>());

        // `LightLevelRenderCondition.shouldRender`.
        let shown = |condition: &str, block: i32| match condition {
            "never" => false,
            "safe" => block >= safe && (dim <= safe || block > dim),
            "dim" => block <= dim && dim > safe,
            "spawnable" => block < safe,
            _ => true,
        };

        // Rotation of a copy about its block's centre for the number's facing.
        let turn: [f32; 12] = match facing {
            0 => [-1., 0., 0., 1., 0., 1., 0., 0., 0., 0., -1., 1.],
            1 => [0., 0., 1., 0., 0., 1., 0., 0., -1., 0., 0., 1.],
            3 => [0., 0., -1., 1., 0., 1., 0., 0., 1., 0., 0., 0.],
            _ => mod_api::IDENTITY_TRANSFORM,
        };
        let number_copy = |at: [f64; 3], color: u32| {
            ModelInstance::new(at, turn, 0xffff_ffff, LightCoords::FULL_BRIGHT, mod_api::Overlay::NONE).with_color(color)
        };

        let rgba = |c: u32| [c >> 16, c >> 8, c, c >> 24].map(|v| (v & 0xff) as f32 / 255.0);
        let mut packed = vec![0u32; if through { infos.len() } else { 0 }];
        let mut head = [0.0f32; HEAD];
        head[..4].copy_from_slice(&[f32::from(facing), 0.0, size as f32, width * 0.5]);
        let mut number_sets = Vec::new();
        for (kind, offset_x, offset_y) in [("block", "lightLevelNumberOffsetBlockX", "lightLevelNumberOffsetBlockY"), ("sky", "lightLevelNumberOffsetSkyX", "lightLevelNumberOffsetSkyY")] {
            if mode != kind && mode != "both" {
                continue;
            }
            let (ox, oz) = (generic(offset_x).double(c), generic(offset_y).double(c));
            let shift = match facing {
                0 => [-ox, -oz],
                1 => [oz, -ox],
                3 => [-oz, ox],
                _ => [ox, oz],
            };
            let colors = if !colored {
                [0xffff_ffff; 3]
            } else if kind == "block" {
                ["lightLevelNumberBlockLit", "lightLevelNumberBlockDim", "lightLevelNumberBlockDark"].map(|n| color(c, n))
            } else {
                ["lightLevelNumberSkyLit", "lightLevelNumberSkyDim", "lightLevelNumberSkyDark"].map(|n| color(c, n))
            };
            number_sets.push((kind == "block", shift, colors));
        }
        for (is_block, shift, colors) in number_sets {
            let k = usize::from(!is_block);
            head[4 + k * 2..6 + k * 2].copy_from_slice(&shift.map(|v| v as f32));
            for (i, color) in colors.iter().enumerate() {
                head[8 + (k * 3 + i) * 4..][..4].copy_from_slice(&rgba(*color));
            }
            for (at, info) in infos.iter().enumerate() {
                if !shown(number_condition, info.block) {
                    continue;
                }
                let level = if is_block { info.block } else { info.sky };
                let which = if level < safe { 2 } else if level > dim { 0 } else { 1 };
                if through {
                    packed[at] |= (level as u32 & 15) << (k * 4) | (which as u32 + 1) << (8 + k * 2);
                    continue;
                }
                let color = colors[which];
                let at = [info.pos[0] as f64 + shift[0], info.top_y + offset + 0.005, info.pos[2] as f64 + shift[1]];
                self.numbers[(level & 15) as usize].push(number_copy(at, color));
            }
        }

        if marker != "square" && marker != "cross" {
            if through {
                self.tile(&infos, &packed, head, offset);
            }
            return;
        }
        let [block_lit, dim_color, sky_lit, dark] =
            ["lightLevelMarkerBlockLit", "lightLevelMarkerDim", "lightLevelMarkerSkyLit", "lightLevelMarkerDark"].map(|n| color(c, n));
        if through {
            head[1] = if marker == "square" { 1.0 } else { 2.0 };
            for (i, color) in [block_lit, dim_color, sky_lit, dark].into_iter().enumerate() {
                head[32 + i * 4..][..4].copy_from_slice(&rgba(color));
            }
            for (info, cell) in infos.iter().zip(&mut packed) {
                if shown(marker_condition, info.block) {
                    let which = match () {
                        _ if info.block < safe => if info.sky >= safe { 3 } else { 4 },
                        _ if info.block > dim => 1,
                        _ => 2,
                    };
                    *cell |= which << 12;
                }
            }
            self.tile(&infos, &packed, head, offset);
            return;
        }
        let (a, b) = ((1.0 - size) / 2.0, 1.0 - (1.0 - size) / 2.0);
        let scale: [f32; 12] =
            [size as f32, 0., 0., a as f32, 0., 1., 0., 0., 0., 0., size as f32, a as f32];
        let limit = if marker == "square" { LINE_SQUARES } else { LINE_SQUARES * 2 };
        let mut lined = 0;
        for info in &infos {
            if !shown(marker_condition, info.block) {
                continue;
            }
            let color = if info.block < safe {
                if info.sky >= safe { sky_lit } else { dark }
            } else if info.block > dim {
                block_lit
            } else {
                dim_color
            };
            let (x, y, z) = (info.pos[0] as f64, info.top_y + offset + 0.005, info.pos[2] as f64);
            if lined < limit {
                lined += 1;
                let p = |u: f64, v: f64| [x + u, y, z + v];
                let ends: &[([f64; 3], [f64; 3])] = &if marker == "square" {
                    vec![(p(a, a), p(a, b)), (p(a, b), p(b, b)), (p(b, b), p(b, a)), (p(b, a), p(a, a))]
                } else {
                    vec![(p(a, a), p(b, b)), (p(a, b), p(b, a))]
                };
                self.lines.extend(ends.iter().map(|&(from, to)| WorldLine::new(from, to, color, width, depth)));
            } else {
                let copy = ModelInstance::new([x, y, z], scale, 0xffff_ffff, LightCoords::FULL_BRIGHT, mod_api::Overlay::NONE)
                    .with_color(color);
                if marker == "square" { self.squares.push(copy) } else { self.crosses.push(copy) }
            }
        }
    }

    /// The quads and the buffer of `assets/minihud/shaders/pipeline/light.wgsl`.
    fn tile(&mut self, infos: &[Info], packed: &[u32], head: [f32; HEAD], offset: f64) {
        self.cells.extend(head);
        let mut found: HashMap<(i32, i32, u64), usize> = HashMap::new();
        for (info, cell) in infos.iter().zip(packed).filter(|(_, cell)| **cell >> 8 != 0) {
            let (tx, tz) = (info.pos[0] >> 4, info.pos[2] >> 4);
            let next = found.len();
            let at = *found.entry((tx, tz, info.top_y.to_bits())).or_insert(next);
            // Nearest first, so what does not fit is the farthest.
            if at >= MAX_TILES {
                continue;
            }
            if at == next {
                self.cells.resize(HEAD + (at + 1) * 256, 0.0);
                // A number reaches up to a block over its own.
                let (x, y, z) = (f64::from(tx * 16), info.top_y + offset + 0.005, f64::from(tz * 16));
                let (u, v) = ((at % 32 * 32 + 8) as f32, (at / 32 * 32 + 8) as f32);
                let corners = [(-1.0, -1.0), (-1.0, 17.0), (17.0, 17.0), (17.0, -1.0)];
                self.tiles.push(PipelineQuad::new(
                    corners.map(|(a, b)| [x + a, y, z + b]),
                    corners.map(|(a, b)| [u + a as f32, v + b as f32]),
                    0xffff_ffff,
                ));
            }
            self.cells[HEAD + at * 256 + ((info.pos[0] & 15) * 16 + (info.pos[2] & 15)) as usize] = *cell as f32;
        }
    }

    pub fn draw(&self, host: &dyn ClientHost, out: &mut dyn WorldDrawContext) {
        let assets = host.render_assets();
        if !self.tiles.is_empty()
            && let Ok(id) = Identifier::parse("minihud:light")
            && let Ok(pipeline) = assets.render_pipeline(&id)
        {
            let bytes: Vec<u8> = self.cells.iter().flat_map(|v| v.to_le_bytes()).collect();
            if out.write_pipeline_buffer(pipeline, 0, 0, &bytes).is_ok() {
                let _ = out.pipeline_quads(pipeline, &self.tiles);
            }
        }
        let copies = |out: &mut dyn WorldDrawContext, name: &str, list: &[ModelInstance]| {
            if list.is_empty() {
                return;
            }
            let Ok(id) = Identifier::parse(format!("minihud:overlay/{name}").as_str()) else { return };
            if let Ok(model) = assets.model(&id) {
                // Over the view's budget the whole batch is refused: nothing else to draw then.
                let _ = out.draw_model_instances(model, list);
            }
        };
        for (n, list) in self.numbers.iter().enumerate() {
            copies(out, &format!("number_{n}"), list);
        }
        copies(out, "square", &self.squares);
        copies(out, "cross", &self.crosses);
        if !self.lines.is_empty() {
            let _ = out.lines(&self.lines);
        }
    }
}

/// The vanilla blocks whose class is a signal source (`BlockState.isSignalSource`), for those
/// that are not already excluded as full blocks.
fn signal_source(name: &str) -> bool {
    name.ends_with("_button")
        || name.ends_with("_pressure_plate")
        || name.ends_with("lightning_rod")
        || name.ends_with("sculk_sensor")
        || matches!(
            name,
            "comparator" | "repeater" | "daylight_detector" | "detector_rail" | "lever" | "lectern" | "observer"
                | "redstone_block" | "redstone_wire" | "redstone_torch" | "redstone_wall_torch" | "target"
                | "trapped_chest" | "tripwire_hook" | "jukebox"
        )
}

/// The ids `standalone_models` registers.
pub fn models() -> impl Iterator<Item = String> {
    (0..16)
        .map(|n| format!("minihud:overlay/number_{n}"))
        .chain(["square", "cross"].map(|n| format!("minihud:overlay/{n}")))
}
