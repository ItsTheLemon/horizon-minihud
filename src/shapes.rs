//! The shape renderer for the sphere shapes around a spawn point (`ShapeSpawnSphere`,
//! `ShapeDespawnSphere`): read from the world's `config/minihud/<world>_dim_<dimension>.json`,
//! never written. A radius 128 sphere has 315,000 block faces, far past a view's 4096 quads, so
//! a shader traces the block grid instead (`assets/minihud/shaders/pipeline/shape.wgsl`), which
//! draws the same faces Java's quads cover.
use mod_api::{ClientHost, Identifier, WorldDepth, WorldDrawContext, WorldLine, WorldQuad};

use crate::malilib::json::Json;

/// The shader's buffer: a header and five vec4s a shape.
const MAX_SHAPES: usize = 64;
pub const BUFFER_BYTES: u32 = 16 * (1 + 5 * MAX_SHAPES as u32);

#[derive(Clone)]
pub struct Shape {
    center: [f64; 3],
    radius: f64,
    margin: f64,
    color: u32,
    color_lines: u32,
    /// `ShapeRenderType`: the shell's outer faces, its inner faces, or both.
    outer: bool,
    inner: bool,
    center_box: bool,
    lines: bool,
    through: bool,
    /// `LayerRange`: axis and the values it keeps.
    layers: (usize, i32, i32),
    quadrants: bool,
}

/// `StringUtils.getStorageFileName(false, ..)` for the connected world or server.
pub fn storage_file(host: &dyn ClientHost) -> Option<String> {
    let server = host.client_session().client_server()?;
    let name = if server.integrated_local {
        // `generateSafeFileName` of the level name.
        let level = server.name.or(server.save_folder)?;
        level.chars().filter(|c| !"\\/:*?\"<>|\0".contains(*c)).collect::<String>().replace("COM", "").replace("PRN", "")
    } else {
        server.address.map_or_else(|| "multiplayer_fallback".to_string(), |a| a.replace(':', "_"))
    };
    Some(format!("config/minihud/{name}_dim_{}.json", host.dimension().replace(':', "_")))
}

pub fn number(v: Option<&Json>) -> Option<f64> {
    match v? {
        Json::Num(n) => n.parse().ok(),
        _ => None,
    }
}

pub fn flag(v: &Json, key: &str) -> bool {
    matches!(v.get(key), Some(Json::Bool(true)))
}

/// `LayerRange`: the axis and the values it keeps.
pub fn layers(shape: &Json) -> (usize, i32, i32) {
    shape.get("layers").map_or_else(
        || (1, i32::MIN, i32::MAX),
        |l| {
            let text = |key: &str| match l.get(key) {
                Some(Json::Str(s)) => s.to_lowercase(),
                _ => String::new(),
            };
            let int = |key: &str| number(l.get(key)).unwrap_or(0.0) as i32;
            let mode = text("mode");
            let axis = match text("axis").as_str() {
                "x" => 0,
                "z" => 2,
                _ => 1,
            };
            let (from, to) = match mode.as_str() {
                "single_layer" => (int("layer_single"), int("layer_single")),
                "all_above" => (int("layer_above"), i32::MAX),
                "all_below" => (i32::MIN, int("layer_below")),
                "layer_range" => (int("layer_range_min"), int("layer_range_max")),
                _ => (i32::MIN, i32::MAX),
            };
            (axis, from, to)
        },
    )
}

fn parse(shape: &Json) -> Option<Shape> {
    let text = |key: &str| match shape.get(key) {
        Some(Json::Str(s)) => s.as_str(),
        _ => "",
    };
    let kind = text("type");
    // Combined quads have other outlines: `blocks.rs`.
    if !spawn_kind(kind) || !flag(shape, "enabled") || merged(shape) {
        return None;
    }
    let Some(Json::Arr(center)) = shape.get("center") else { return None };
    let mut c = [number(center.first())?, number(center.get(1))?, number(center.get(2))?];
    // `getBlockSnappedPosition`.
    match text("snap") {
        "corner" => c = c.map(f64::floor),
        "none" => {}
        _ => c = [c[0].floor() + 0.5, c[1].floor(), c[2].floor() + 0.5],
    }
    let layers = layers(shape);
    let color = number(shape.get("color"))? as i64 as u32;
    let render = text("render_type");
    Some(Shape {
        center: c,
        radius: number(shape.get("radius"))?,
        margin: number(shape.get("margin")).unwrap_or(0.0),
        color,
        color_lines: number(shape.get("color_lines")).map_or(0xffff_ffff, |n| n as i64 as u32),
        outer: render != "inner_edge",
        inner: render == "inner_edge" || render == "full_block",
        center_box: flag(shape, "render_center_box"),
        lines: flag(shape, "render_lines"),
        through: flag(shape, "render_through"),
        layers,
        quadrants: false,
    })
}

impl Shape {
    /// A block range overlay's sphere: the outer faces of the blocks, every layer.
    pub fn block_sphere(center: [f64; 3], radius: f64, color: u32, color_lines: u32, lines: bool, through: bool) -> Self {
        Self {
            center,
            radius,
            margin: 0.0,
            color,
            color_lines,
            outer: true,
            inner: false,
            center_box: false,
            lines,
            through,
            layers: (1, i32::MIN, i32::MAX),
            quadrants: false,
        }
    }
}

/// `ShapeType`: id, name, colour option, radius (or 0 without one), margin.
pub const KINDS: [(&str, &str, &str, f64, f64); 17] = [
    ("box", "Box", "shapeBox", 0.0, 0.0),
    ("centered_box", "Centered Box", "shapeBox", 0.0, 0.0),
    ("circle", "Circle / Cylinder", "shapeCircle", 16.0, 0.0),
    ("square", "Square / Prism", "shapeSquare", 16.0, 0.0),
    ("rhombus", "Rhombus", "shapeRhombus", 16.0, 0.0),
    ("block_line", "Line (Blocks)", "shapeLineBlocky", 0.0, 0.0),
    ("sphere_blocky", "Sphere (block-based)", "shapeSphereBlocky", 16.0, 0.0),
    ("adjustable_spawn_sphere", "Adjustable Spawn Sphere", "shapeAdjustableSpawnSphere", 24.0, 0.0),
    ("can_spawn_sphere", "Can Spawn Sphere ( > 24)", "shapeCanSpawnSphere", 24.0, 0.0),
    ("can_despawn_sphere", "Can Despawn Sphere ( > 32)", "shapeCanDespawnSphere", 32.0, 0.0),
    ("despawn_sphere", "Despawn Sphere ( > 128)", "shapeDespawnSphere", 128.0, 1.5),
    ("clipped_spawn_sphere_y", "Spawn Sphere (Y clipped)", "shapeAdjustableSpawnSphere", 24.0, 0.0),
    ("ellipsoid_spawn", "Ellipsoid Spawn Sphere", "shapeAdjustableSpawnSphere", 24.0, 0.0),
    ("cone", "Cone", "shapeCone", 0.0, 0.0),
    ("pyramid", "Pyramid", "shapePyramid", 0.0, 0.0),
    ("diamond_pyramid", "Diamond Pyramid", "shapeDiamondPyramid", 0.0, 0.0),
    ("octagon_pyramid", "Octagon Pyramid", "shapeOctagonPyramid", 0.0, 0.0),
];

/// Combined quads that look unlike the single faces: their outlines, strips that reach past the
/// layers, and any main axis but the vertical one.
pub fn merged(shape: &Json) -> bool {
    let (axis, from, to) = layers(shape);
    flag(shape, "combine_quads")
        && (flag(shape, "render_lines")
            || axis != 1 && (from, to) != (i32::MIN, i32::MAX)
            || crate::voxel::SIDES[crate::blocks::direction(crate::blocks::text(shape, "main_axis"))].0 != 1)
}

/// The kinds the sphere shader draws.
pub fn spawn_kind(kind: &str) -> bool {
    matches!(kind, "adjustable_spawn_sphere" | "can_spawn_sphere" | "can_despawn_sphere" | "despawn_sphere")
}

pub fn tapered(kind: &str) -> bool {
    matches!(kind, "cone" | "pyramid" | "diamond_pyramid" | "octagon_pyramid")
}

#[derive(Default)]
pub struct Shapes {
    /// `ShapeManager`'s list as saved, every type kept.
    pub list: Vec<Json>,
    /// Session-only `Use Corner Quadrants`, by place in `list`.
    pub quadrants: Vec<bool>,
    /// `getSelectedShape`, for the move and editor hotkeys.
    pub selected: Option<usize>,
    /// What is drawn: the enabled sphere shapes of `list`.
    shapes: Vec<Shape>,
    /// And of the other types (`blocks.rs`), by place in `list`.
    solids: Vec<crate::blocks::Solid>,
    /// `Level.getMinY` and `getMaxY`, and the render distance in chunks.
    pub world: (i32, i32, i32),
    gpu: crate::voxel::Gpu,
    /// The file the shapes came from.
    file: String,
    dirty: bool,
    /// `defaultLineWidth`.
    pub width: f32,
    /// The shape renderer toggle.
    pub visible: bool,
}

impl Shapes {
    /// Saves and forgets the list (leaving the world).
    pub fn leave(&mut self) {
        self.save();
        self.list.clear();
        self.shapes.clear();
        self.solids.clear();
        self.quadrants.clear();
        self.selected = None;
        self.file.clear();
    }

    /// Reads the world's list when the world or dimension changes.
    pub fn load(&mut self, host: &dyn ClientHost) {
        let Some(file) = storage_file(host) else { return };
        if file == self.file {
            return;
        }
        self.leave();
        self.list = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| Json::parse(&t))
            .and_then(|root| match root.get("shapes").and_then(|s| s.get("shapes")) {
                Some(Json::Arr(list)) => Some(list.clone()),
                _ => None,
            })
            .unwrap_or_default();
        self.quadrants = vec![false; self.list.len()];
        self.file = file;
        self.reparse();
    }

    /// Writes an edited list, leaving the rest of the world's file as it was.
    pub fn save(&mut self) {
        if !self.dirty || self.file.is_empty() {
            return;
        }
        let mut root = match std::fs::read_to_string(&self.file) {
            Ok(text) => match Json::parse(&text) {
                Some(root) => root,
                // Never replace a file that didn't parse.
                None => return,
            },
            Err(_) => Json::Obj(Vec::new()),
        };
        root.child("shapes").set("shapes", Json::Arr(self.list.clone()));
        if let Some(dir) = std::path::Path::new(&self.file).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let temp = format!("{}.tmp", self.file);
        if std::fs::write(&temp, root.write()).is_ok() && std::fs::rename(&temp, &self.file).is_ok() {
            self.dirty = false;
        }
    }

    fn reparse(&mut self) {
        self.shapes = self
            .list
            .iter()
            .zip(&self.quadrants)
            .filter_map(|(v, &q)| parse(v).map(|mut s| {
                s.quadrants = q;
                s
            }))
            .collect();
        let old = std::mem::take(&mut self.solids);
        self.solids = crate::blocks::solids(&self.list, &self.quadrants, self.world, old);
    }

    /// The level's height is known only once in a world.
    pub fn set_world(&mut self, world: (i32, i32, i32)) {
        if self.world != world {
            self.world = world;
            self.reparse();
        }
    }

    pub fn edit(&mut self, index: usize, f: impl FnOnce(&mut Json)) {
        if let Some(shape) = self.list.get_mut(index) {
            f(shape);
            self.dirty = true;
            self.reparse();
        }
    }

    pub fn toggle_quadrants(&mut self, index: usize) {
        if let Some(q) = self.quadrants.get_mut(index) {
            *q = !*q;
            self.reparse();
        }
    }

    /// `createShape` and `addShape`: a new, disabled shape at the camera.
    pub fn add(&mut self, kind: usize, color: u32, at: [f64; 3]) {
        let shape = crate::blocks::create(kind, color, at);
        self.list.push(shape);
        self.quadrants.push(false);
        self.dirty = true;
        self.reparse();
    }

    /// `addShape` of a loaded one.
    pub fn import(&mut self, shape: Json) {
        self.list.push(shape);
        self.quadrants.push(false);
        self.dirty = true;
        self.reparse();
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.list.len() {
            self.list.remove(index);
            self.quadrants.remove(index);
            self.selected = match self.selected {
                Some(s) if s == index => None,
                Some(s) if s > index => Some(s - 1),
                s => s,
            };
            self.dirty = true;
            self.reparse();
        }
    }

    /// `extra` are the block range overlays' spheres, drawn with or without `shapeRenderer`.
    pub fn draw(&self, host: &dyn ClientHost, camera: [f64; 3], extra: &[Shape], meshes: &[crate::voxel::Drawn], out: &mut dyn WorldDrawContext) {
        let saved: &[Shape] = if self.visible { &self.shapes } else { &[] };
        // `renderPerimeter`: the camera within the radius and 512.
        let near: Vec<&Shape> = saved
            .iter()
            .chain(extra)
            .filter(|s| (0..3).all(|a| (camera[a] - s.center[a]).abs() <= s.radius + 512.0))
            .collect();
        for (name, through) in [("minihud:shape", false), ("minihud:shape_through", true)] {
            let list: Vec<&Shape> = near.iter().copied().filter(|s| s.through == through).take(MAX_SHAPES).collect();
            if list.is_empty() {
                continue;
            }
            let Ok(id) = Identifier::parse(name) else { continue };
            let Ok(pipeline) = host.render_assets().render_pipeline(&id) else { continue };
            let bytes: Vec<u8> = self.buffer(camera, &list).iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
            if out.write_pipeline_buffer(pipeline, 0, 0, &bytes).is_ok() {
                let _ = out.pipeline_screen(pipeline);
            }
        }
        for shape in near.iter().filter(|s| s.center_box) {
            shape.draw_center_box(self.width, out);
        }
        let mut drawn = meshes.to_vec();
        if self.visible {
            for solid in &self.solids {
                solid.draw(camera, self.width, &mut drawn, out);
            }
        }
        self.gpu.draw(host, camera, self.width, &drawn, out);
    }

    fn buffer(&self, camera: [f64; 3], list: &[&Shape]) -> Vec<[f32; 4]> {
        let block = camera.map(f64::floor);
        let part = |i: usize| (camera[i] - block[i]) as f32;
        let mut data = vec![[list.len() as f32, part(0), part(1), part(2)]];
        let rgba = |c: u32| [c >> 16, c >> 8, c, c >> 24].map(|v| (v & 0xff) as f32 / 255.0);
        for s in list {
            let c = [0, 1, 2].map(|i| (s.center[i] - block[i]) as f32);
            data.push([c[0], c[1], c[2], s.radius as f32]);
            let line = if s.lines { self.width * 0.5 } else { 0.0 };
            data.push([s.margin as f32, s.outer as u8 as f32, s.inner as u8 as f32, line]);
            data.push(rgba(s.color));
            data.push(rgba(s.color_lines));
            let (axis, from, to) = s.layers;
            let shift = |v: i32| (v as f64 - block[axis]).clamp(-1.0e7, 1.0e7) as f32;
            data.push([axis as f32, shift(from), shift(to), s.quadrants as u8 as f32]);
        }
        data
    }
}

impl Shape {
    /// `render_center_box`: the centre block's sides, and its outline with `render_lines`.
    fn draw_center_box(&self, width: f32, out: &mut dyn WorldDrawContext) {
        center_box(self.center, (self.color, self.color_lines), self.lines, self.through, width, out);
    }
}

pub fn center_box(center: [f64; 3], colors: (u32, u32), outline: bool, through: bool, width: f32, out: &mut dyn WorldDrawContext) {
    {
        let depth = if through { WorldDepth::ThroughWalls } else { WorldDepth::Tested };
        let lo = center.map(|v| v.floor() - 0.001);
        let hi = center.map(|v| v.floor() + 1.001);
        let mut quads = Vec::new();
        let mut lines = Vec::new();
        for n in 0..3 {
            let (a, b) = ((n + 1) % 3, (n + 2) % 3);
            for at in [lo[n], hi[n]] {
                let corners = [(lo[a], lo[b]), (hi[a], lo[b]), (hi[a], hi[b]), (lo[a], hi[b])].map(|(u, v)| {
                    let mut p = [0.0; 3];
                    (p[n], p[a], p[b]) = (at, u, v);
                    p
                });
                quads.push(WorldQuad::new(corners, colors.0, depth));
                if outline {
                    lines.extend((0..4).map(|e| WorldLine::new(corners[e], corners[(e + 1) % 4], colors.1, width, depth)));
                }
            }
        }
        let _ = out.quads(&quads);
        if !lines.is_empty() {
            let _ = out.lines(&lines);
        }
    }
}
