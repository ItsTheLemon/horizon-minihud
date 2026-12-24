//! `OverlayRendererSlimeChunks`, `OverlayRendererRegion` and `OverlayRendererRandomTickableChunks`.
use mod_api::{ClientHost, LevelRef, WorldDrawContext};

use crate::malilib::config::ConfigFile;
use crate::malilib::json::Json;
use crate::malilib::overlay::Overlay;
use crate::options;

fn color(c: &ConfigFile, name: &str) -> u32 {
    options::COLORS.iter().find(|o| o.name == name).map_or(0, |o| o.color(c))
}

fn flag(c: &ConfigFile, name: &str) -> bool {
    options::GENERIC.iter().find(|o| o.name == name).is_some_and(|o| o.bool(c))
}

fn line_width(c: &ConfigFile) -> f32 {
    options::GENERIC.iter().find(|o| o.name == "defaultLineWidth").map_or(2.0, |o| o.double(c) as f32)
}

/// Moved more than 16 blocks sideways since the last rebuild.
fn moved(last: [i32; 2], pos: [f64; 3]) -> bool {
    (last[0] - pos[0].floor() as i32).abs() > 16 || (last[1] - pos[2].floor() as i32).abs() > 16
}

/// What the slime chunk boxes were last built from.
#[derive(PartialEq)]
struct Built {
    seed: i64,
    top: i32,
    radius: i32,
    color: u32,
    width: f32,
    through: bool,
}

#[derive(Default)]
pub struct SlimeChunks {
    overlay: Overlay,
    /// `overlayTopY`, kept in the world's file under `renderers.slime_chunks.y_top`.
    top: Option<f64>,
    file: String,
    on: bool,
    built: Option<(Built, [i32; 2])>,
    /// `slimeChunks`: the Java only adds to it (its `clear()` is commented out) until the overlay goes off.
    boxes: Vec<[i32; 4]>,
}

impl SlimeChunks {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The overlay was switched off: the next switch on takes the height again (`onEnabled`).
    pub fn disable(&mut self) {
        if self.on {
            self.on = false;
            self.top = None;
        }
        self.overlay.clear();
        self.boxes.clear();
        self.built = None;
    }

    /// `incrementOverlayTopY`; the height is kept in the world's file.
    pub fn raise(&mut self, by: f64) {
        if let Some(top) = &mut self.top {
            *top += by;
            if *top != 0.0 && *top != 40.0 {
                crate::world::store(&self.file, &["renderers", "slime_chunks", "y_top"], Json::Num(format!("{top:?}")));
            }
        }
    }

    pub fn update(&mut self, host: &dyn ClientHost, c: &ConfigFile, level: LevelRef, pos: [f64; 3], seed: Option<i64>) {
        let Some(file) = crate::shapes::storage_file(host) else { return };
        if file != self.file {
            self.clear();
            self.top = match crate::world::read(&file, &["renderers", "slime_chunks", "y_top"]) {
                Some(Json::Num(n)) => n.parse().ok().filter(|y| *y != 0.0),
                _ => None,
            };
            self.file = file;
        }
        self.on = true;
        let top = *self.top.get_or_insert_with(|| {
            let top = if flag(c, "slimeChunkTopToPlayer") { pos[1] } else { 40.0 };
            if top != 0.0 && top != 40.0 {
                crate::world::store(&self.file, &["renderers", "slime_chunks", "y_top"], Json::Num(format!("{top:?}")));
            }
            top
        });
        let (Some(seed), true) = (seed, host.dimension().ends_with("overworld")) else {
            self.overlay.clear();
            self.boxes.clear();
            self.built = None;
            return;
        };
        let mut radius =
            options::GENERIC.iter().find(|o| o.name == "slimeChunkOverlayRadius").map_or(-1, |o| o.int(c)).clamp(-1, 40) as i32;
        if radius == -1 {
            radius = host.graphics_options().render_distance;
        }
        let new = Built {
            seed,
            top: top.floor() as i32,
            radius,
            color: color(c, "slimeChunksOverlayColor"),
            width: line_width(c),
            through: flag(c, "slimeChunkRenderThrough"),
        };
        if self.built.as_ref().is_some_and(|(old, last)| *old == new && !moved(*last, pos)) {
            return;
        }
        let Some((min_y, _)) = level.height(host) else { return };
        self.overlay.clear();
        self.overlay.through_walls = new.through;
        let (cx, cz) = ((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
        let mut boxes = Vec::new();
        for x in cx - radius..=cx + radius {
            for z in cz - radius..=cz + radius {
                if crate::world::slime_chunk(x, z, seed) {
                    boxes.push([x, z, min_y.min(new.top), min_y.max(new.top) + 1]);
                }
            }
        }
        // The new ones first: a view takes 4096 quads and lines.
        self.boxes.retain(|b| !boxes.contains(b));
        boxes.append(&mut self.boxes);
        self.boxes = boxes;
        for &[x, z, low, high] in &self.boxes {
            let a = [f64::from(x * 16), f64::from(low), f64::from(z * 16)];
            let b = [f64::from(x * 16 + 16), f64::from(high), f64::from(z * 16 + 16)];
            self.overlay.box_sides(a, b, new.color);
            self.overlay.box_edges(a, b, new.color | 0xff00_0000, new.width);
        }
        self.built = Some((new, [pos[0].floor() as i32, pos[2].floor() as i32]));
    }

    pub fn draw(&self, out: &mut dyn WorldDrawContext) {
        if !self.overlay.is_empty() {
            self.overlay.draw(out);
        }
    }
}

#[derive(Default)]
pub struct Region {
    overlay: Overlay,
    built: Option<([i32; 2], u32, f32)>,
}

impl Region {
    pub fn clear(&mut self) {
        self.overlay.clear();
        self.built = None;
    }

    pub fn update(&mut self, host: &dyn ClientHost, c: &ConfigFile, level: LevelRef, pos: [f64; 3]) {
        let (x, z) = (pos[0].floor() as i32, pos[2].floor() as i32);
        let (color, width) = (color(c, "regionOverlayColor"), line_width(c));
        if self.built.is_some_and(|(last, old, w)| {
            old == color && w == width && x >> 9 == last[0] >> 9 && z >> 9 == last[1] >> 9 && !moved(last, pos)
        }) {
            return;
        }
        let Some((min_y, height)) = level.height(host) else { return };
        self.overlay.clear();
        // `calculateBoxes`: the region's walls within twice the view distance.
        let reach = host.graphics_options().render_distance * 32;
        let (min_x, min_z) = (x & !0x1ff, z & !0x1ff);
        let (max_x, max_z) = (min_x + 511, min_z + 511);
        let y = [f64::from(min_y), f64::from(min_y + height + 1)];
        let mut walls = Vec::new();
        if x - reach <= max_x && x + reach >= min_x {
            let span = [f64::from(min_x.max(x - reach)), f64::from(max_x.min(x + reach) + 1)];
            for (wall, at) in [(min_z, min_z), (max_z, max_z + 1)] {
                if z - reach <= wall && z + reach >= wall {
                    walls.push(([span[0], f64::from(at)], [span[1], f64::from(at)]));
                }
            }
        }
        if z - reach <= max_z && z + reach >= min_z {
            let span = [f64::from(min_z.max(z - reach)), f64::from(max_z.min(z + reach) + 1)];
            for (wall, at) in [(min_x, min_x), (max_x, max_x + 1)] {
                if x - reach <= wall && x + reach >= wall {
                    walls.push(([f64::from(at), span[0]], [f64::from(at), span[1]]));
                }
            }
        }
        for (a, b) in walls {
            wall(&mut self.overlay, a, b, y, color, width);
        }
        self.built = Some(([x, z], color, width));
    }

    pub fn draw(&self, out: &mut dyn WorldDrawContext) {
        if !self.overlay.is_empty() {
            self.overlay.draw(out);
        }
    }
}

/// `renderWallQuads` and `renderWallFakeOutlines` with lines on every 16th block both ways.
fn wall(overlay: &mut Overlay, a: [f64; 2], b: [f64; 2], y: [f64; 2], color: u32, width: f32) {
    let solid = color | 0xff00_0000;
    overlay.quad([[a[0], y[1], a[1]], [a[0], y[0], a[1]], [b[0], y[0], b[1]], [b[0], y[1], b[1]]], color);
    let mut at = (y[0] / 16.0).ceil() * 16.0;
    while at <= y[1] {
        overlay.line([a[0], at, a[1]], [b[0], at, b[1]], solid, width);
        at += 16.0;
    }
    let along = if a[0] == b[0] { 1 } else { 0 };
    let mut at = (a[along] / 16.0).ceil() * 16.0;
    while at <= b[along] {
        let mut p = a;
        p[along] = at;
        overlay.line([p[0], y[0], p[1]], [p[0], y[1], p[1]], solid, width);
        at += 16.0;
    }
}

/// The fixed-point and the player-following instance.
#[derive(Default)]
pub struct RandomTicks {
    overlay: Overlay,
    fixed: bool,
    /// The toggle as of the last update; None before the first one in this world.
    was_on: Option<bool>,
    pos: [f64; 3],
    file: String,
    built: Option<(Vec<[i32; 2]>, u32, f32)>,
}

impl RandomTicks {
    pub fn new(fixed: bool) -> Self {
        Self { fixed, ..Self::default() }
    }

    pub fn clear(&mut self) {
        *self = Self::new(self.fixed);
    }

    /// The position and, when the fixed one has just been switched on, the message
    /// (`RendererCallbacks.onRandomTicksFixedToggled`).
    pub fn update(
        &mut self,
        host: &dyn ClientHost,
        c: &ConfigFile,
        level: LevelRef,
        pos: [f64; 3],
        on: bool,
    ) -> Option<String> {
        let Some(file) = crate::shapes::storage_file(host) else { return None };
        if file != self.file {
            self.clear();
            if self.fixed
                && let Some(Json::Arr(a)) = crate::world::read(&file, &["renderers", "random_tickable_chunks", "pos"])
            {
                for (i, v) in a.iter().take(3).enumerate() {
                    if let Json::Num(n) = v {
                        self.pos[i] = n.parse().unwrap_or(0.0);
                    }
                }
            }
            self.file = file;
        }
        let switched_on = on && self.was_on == Some(false);
        self.was_on = Some(on);
        if !on {
            self.overlay.clear();
            self.built = None;
            return None;
        }
        let mut message = None;
        if !self.fixed {
            self.pos = pos;
        } else if switched_on {
            self.pos = pos;
            let at = pos.map(|v| Json::Num(format!("{v:?}"))).to_vec();
            crate::world::store(&self.file, &["renderers", "random_tickable_chunks", "pos"], Json::Arr(at));
            message = Some(format!(
                "Toggled Random Ticked Chunks (fixed) overlay \u{a7}aON\u{a7}r, using the position x: {:.2}, y: {:.2}, z: {:.2}",
                pos[0], pos[1], pos[2]
            ));
        }
        // `getRandomTickableChunks`: the chunks whose centre is within 128 blocks.
        let (cx, cz) = ((self.pos[0].floor() as i32) >> 4, (self.pos[2].floor() as i32) >> 4);
        let within = |x: i32, z: i32| {
            let (dx, dz) = (f64::from(x * 16 + 8) - self.pos[0], f64::from(z * 16 + 8) - self.pos[2]);
            (x - cx).abs() <= 9 && (z - cz).abs() <= 9 && dx * dx + dz * dz < 128.0 * 128.0
        };
        let chunks: Vec<[i32; 2]> = (cz - 9..=cz + 9)
            .flat_map(|z| (cx - 9..=cx + 9).map(move |x| [x, z]))
            .filter(|&[x, z]| within(x, z))
            .collect();
        let name = if self.fixed { "randomTicksFixedOverlayColor" } else { "randomTicksPlayerOverlayColor" };
        let new = (chunks, color(c, name), line_width(c));
        if self.built.as_ref() == Some(&new) {
            return message;
        }
        let (min_y, height) = level.height(host)?;
        let y = [f64::from(min_y), f64::from(min_y + height)];
        self.overlay.clear();
        for &[x, z] in &new.0 {
            let (x0, z0) = (f64::from(x * 16), f64::from(z * 16));
            let sides = [
                ([0, -1], [x0, z0], [x0 + 16.0, z0]),
                ([0, 1], [x0, z0 + 16.0], [x0 + 16.0, z0 + 16.0]),
                ([-1, 0], [x0, z0], [x0, z0 + 16.0]),
                ([1, 0], [x0 + 16.0, z0], [x0 + 16.0, z0 + 16.0]),
            ];
            for (step, a, b) in sides {
                if !new.0.contains(&[x + step[0], z + step[1]]) {
                    wall(&mut self.overlay, a, b, y, new.1, new.2);
                }
            }
        }
        self.built = Some(new);
        message
    }

    pub fn draw(&self, out: &mut dyn WorldDrawContext) {
        if !self.overlay.is_empty() {
            self.overlay.draw(out);
        }
    }
}
