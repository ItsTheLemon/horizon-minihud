//! `OverlayRendererLightningRodRange`: a sphere of 128 blocks and the damage zone around each
//! lightning rod that sees the sky: the top block of its column, or one placed or covered while
//! the overlay is on with only blocks above that let skylight through. The list is re-read every
//! second (Java is told of block changes and loaded chunks by mixins).
use std::sync::Arc;

use mod_api::{ClientHost, Heightmap, LevelRef, WorldDrawContext};

use crate::malilib::config::ConfigFile;
use crate::malilib::overlay::Overlay;
use crate::options;
use crate::shapes::Shape;
use crate::voxel::{self, Drawn, Edge, Mesh};

/// Ticks between re-reads.
const EVERY: u32 = 20;
/// `ATTRACTION_RADIUS`.
const RADIUS: i32 = 128;

struct Rod {
    pos: [i32; 3],
    /// With combined quads.
    mesh: Option<Arc<Mesh>>,
}

#[derive(Default)]
pub struct LightningRods {
    ticks: u32,
    scanned: bool,
    /// Every rod seen or placed so far, also under other blocks.
    known: Vec<[i32; 3]>,
    rods: Vec<Rod>,
    /// Without combined quads the sphere is the shader's.
    spheres: Vec<Shape>,
    drawn: Vec<Drawn>,
    zones: Overlay,
    colors: Option<(u32, u32, bool)>,
}

impl LightningRods {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn spheres(&self) -> &[Shape] {
        &self.spheres
    }

    pub fn drawn(&self) -> &[Drawn] {
        &self.drawn
    }

    pub fn draw(&self, out: &mut dyn WorldDrawContext) {
        if !self.zones.is_empty() {
            self.zones.draw(out);
        }
    }

    /// `onBlockChange`: a new rod counts wherever it is.
    pub fn block_changed(&mut self, host: &dyn ClientHost, pos: [i32; 3], state: mod_api::BlockState) {
        if self.scanned && !self.known.contains(&pos) && host.block_in_tag(state.block(), "minecraft:lightning_rods") == Some(true) {
            self.known.push(pos);
        }
    }

    pub fn update(&mut self, host: &dyn ClientHost, c: &ConfigFile, level: LevelRef, eye: [f64; 3]) {
        // Lightning only strikes in the overworld.
        if !host.dimension().ends_with("overworld") {
            return self.clear();
        }
        self.ticks = self.ticks.wrapping_add(1);
        if self.scanned && self.ticks % EVERY != 0 {
            return;
        }
        self.scanned = true;
        let color = |name: &str| options::COLORS.iter().find(|o| o.name == name).map_or(0, |o| o.color(c));
        let combine = options::GENERIC.iter().find(|o| o.name == "lightningRodRangeOverlayCombineQuads").is_some_and(|o| o.bool(c));
        let width = options::GENERIC.iter().find(|o| o.name == "defaultLineWidth").map_or(2.0, |o| o.double(c) as f32);
        let view = host.graphics_options().render_distance as i32;
        let (cx, cz) = (eye[0].floor() as i32 >> 4, eye[2].floor() as i32 >> 4);
        let far = f64::from((view + 2) * 16).powi(2);
        // The first scan reaches at most 8 chunks; chunks loaded later are scanned as they come.
        let mut found = scan(host, level, [cx, cz], view, far, eye);
        self.known.retain(|&pos| {
            // A chunk that is gone keeps its rods.
            level.block_state(host, pos).is_none_or(|s| host.block_in_tag(s.block(), "minecraft:lightning_rods") == Some(true))
        });
        for &pos in &found {
            if !self.known.contains(&pos) {
                self.known.push(pos);
            }
        }
        let covered: Vec<_> = self.known.iter().copied().filter(|&p| !found.contains(&p) && near(eye, p, far) && eligible(host, level, p)).collect();
        found.extend(covered);
        let colors = (color("lightningRodRange"), color("lightningRodDamageZone"), combine);
        let same = self.rods.len() == found.len() && self.rods.iter().zip(&found).all(|(r, p)| r.pos == *p);
        if same && self.colors == Some(colors) {
            return;
        }
        self.colors = Some(colors);
        let mut old = std::mem::take(&mut self.rods);
        self.rods = found
            .into_iter()
            .map(|pos| match old.iter().position(|r| r.pos == pos) {
                Some(i) => old.swap_remove(i),
                None => Rod { pos, mesh: None },
            })
            .collect();
        self.spheres.clear();
        self.drawn.clear();
        self.zones.clear();
        let (range, damage) = (colors.0, colors.1);
        for rod in &mut self.rods {
            let center = rod.pos.map(|v| f64::from(v) + 0.5);
            // The outlines have the faces' own colour, alpha included.
            if combine {
                self.drawn.push(Drawn { mesh: rod.mesh.get_or_insert_with(|| Arc::new(sphere(rod.pos))).clone(), color: range, color_lines: range, lines: true, through: false });
            } else {
                self.spheres.push(Shape::block_sphere(center, f64::from(RADIUS), range, range, true, false));
            }
            let y = f64::from(rod.pos[1]);
            let (lo, hi) = ([center[0] - 3.0, y - 2.0, center[2] - 3.0], [center[0] + 3.0, y + 10.0, center[2] + 3.0]);
            self.zones.box_sides(lo, hi, damage);
            self.zones.box_edges(lo, hi, damage, width);
        }
    }
}

/// `calculateSphereForRodSync` and `buildSphereShellToQuads` along Y.
fn sphere(pos: [i32; 3]) -> Mesh {
    let square = f64::from(RADIUS * RADIUS);
    let inside = move |p: [i32; 3]| (0..3).map(|i| f64::from(p[i] - pos[i]).powi(2)).sum::<f64>() <= square;
    let set = voxel::sphere(pos, RADIUS, &inside, &|_| true);
    let faces = voxel::faces(&set, &[0, 1, 2, 3, 4, 5], Edge::Outer, &inside, &|_| true);
    crate::blocks::sphere_quads(&faces, 1, (1, i32::MIN, i32::MAX))
}

fn near(eye: [f64; 3], pos: [i32; 3], far: f64) -> bool {
    (eye[0] - f64::from(pos[0])).powi(2) + (eye[2] - f64::from(pos[2])).powi(2) <= far
}

/// `BlockState.propagatesSkylightDown` of the blocks seen above rods, which the engine mixin
/// answers: `None` until it has.
static CLEAR: std::sync::Mutex<Vec<(mod_api::BlockState, Option<bool>)>> = std::sync::Mutex::new(Vec::new());

fn clear(state: mod_api::BlockState) -> bool {
    let mut known = CLEAR.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, answer)) = known.iter().find(|(s, _)| *s == state) {
        return *answer == Some(true);
    }
    known.push((state, None));
    false
}

/// The states nobody has answered for.
pub fn asked() -> Vec<mod_api::BlockState> {
    CLEAR.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|a| a.1.is_none()).map(|a| a.0).collect()
}

pub fn answer(state: mod_api::BlockState, clear: bool) {
    if let Some(entry) = CLEAR.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().find(|a| a.0 == state) {
        entry.1 = Some(clear);
    }
}

/// `isLightningRodEligible`: every block above lets skylight down.
fn eligible(host: &dyn ClientHost, level: LevelRef, [x, y, z]: [i32; 3]) -> bool {
    let Ok(top) = host.client_surface_heights(&[(x, z)], Heightmap::WorldSurface) else { return false };
    let Some(Some(top)) = top.into_iter().next() else { return false };
    (y + 1..top).all(|y| level.block_state(host, [x, y, z]).is_some_and(clear))
}

/// `scanChunkForLightningRods`: the top block of each column.
fn scan(host: &dyn ClientHost, level: LevelRef, [cx, cz]: [i32; 2], view: i32, far: f64, eye: [f64; 3]) -> Vec<[i32; 3]> {
    let mut out = Vec::new();
    for x in cx - view..=cx + view {
        for z in cz - view..=cz + view {
            let columns: Vec<(i32, i32)> = (0..256).map(|i| (x * 16 + (i & 15), z * 16 + (i >> 4))).collect();
            let Ok(heights) = host.client_surface_heights(&columns, Heightmap::WorldSurface) else { continue };
            for (&(bx, bz), h) in columns.iter().zip(heights) {
                let Some(h) = h else { continue };
                let pos = [bx, h - 1, bz];
                let Some(state) = level.block_state(host, pos) else { continue };
                if host.block_in_tag(state.block(), "minecraft:lightning_rods") == Some(true)
                    && near(eye, pos, far)
                {
                    out.push(pos);
                }
            }
        }
    }
    out
}
