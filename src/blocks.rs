//! The shape types beside the spawn spheres: `ShapeBox`, `ShapeCenteredBox`, `ShapeCircle`,
//! `ShapeSquare`, `ShapeRhombus`, `ShapeLineBlock`, `ShapeSphereBlocky`, `ShapeSpawnSphereClippedY`,
//! `ShapeEllipsoidSpawn` and the `ShapeTaperedBase` ones; and new shapes' JSON.
use std::sync::Arc;

use mod_api::{WorldDepth, WorldDrawContext, WorldLine, WorldQuad};

use crate::malilib::json::Json;
use crate::shapes::{self, flag, number, KINDS};
use crate::voxel::{self, Drawn, Edge, Mesh, Positions};

/// The grid lines of one box: Java has no limit, a view 4096 lines.
const MAX_LINES: usize = 1500;

pub fn text<'a>(shape: &'a Json, key: &str) -> &'a str {
    match shape.get(key) {
        Some(Json::Str(s)) => s,
        _ => "",
    }
}

fn double(shape: &Json, key: &str) -> f64 {
    number(shape.get(key)).unwrap_or(0.0)
}

pub fn vec3(shape: &Json, key: &str) -> Option<[f64; 3]> {
    match shape.get(key) {
        Some(Json::Arr(v)) if v.len() == 3 => Some([number(v.first())?, number(v.get(1))?, number(v.get(2))?]),
        _ => None,
    }
}

pub fn set_vec3(shape: &mut Json, key: &str, at: [f64; 3]) {
    shape.set(key, Json::Arr(at.map(|v| Json::Num(format!("{v:?}"))).to_vec()));
}

/// `getBlockSnappedPosition`.
pub fn snapped(shape: &Json, c: [f64; 3]) -> [f64; 3] {
    match text(shape, "snap") {
        "corner" => c.map(f64::floor),
        "none" => c,
        _ => [c[0].floor() + 0.5, c[1].floor(), c[2].floor() + 0.5],
    }
}

/// `Direction.valueOf` or `byName`.
pub fn direction(name: &str) -> usize {
    ["down", "up", "north", "south", "west", "east"].iter().position(|d| name.eq_ignore_ascii_case(d)).unwrap_or(1)
}

/// `ShapeCenteredBox.setBoxFromDimension` or the corners; `clampBox`.
pub fn bounds(shape: &Json) -> [[f64; 3]; 2] {
    let (a, b) = if text(shape, "type") == "centered_box" {
        let c = vec3(shape, "center").unwrap_or_default();
        let half = ["width", "height", "depth"].map(|k| double(shape, k) / 2.0);
        ([0, 1, 2].map(|i| c[i] - half[i]), [0, 1, 2].map(|i| c[i] + half[i]))
    } else {
        match (vec3(shape, "corner1"), vec3(shape, "corner2")) {
            (Some(a), Some(b)) => (a, b),
            _ => (["minX", "minY", "minZ"].map(|k| double(shape, k)), ["maxX", "maxY", "maxZ"].map(|k| double(shape, k))),
        }
    };
    let (lo, hi) = ([0, 1, 2].map(|i| a[i].min(b[i])), [0, 1, 2].map(|i| a[i].max(b[i])));
    if (0..3).any(|i| hi[i] - lo[i] > 10000.0) { [[0.0; 3], [1.0; 3]] } else { [lo, hi] }
}

pub struct Solid {
    /// What it was made from.
    key: (Json, bool, (i32, i32, i32)),
    /// Where the camera must be (`renderPerimeter`).
    near: Option<[[f64; 3]; 2]>,
    center: [f64; 3],
    center_box: bool,
    drawn: Drawn,
    cuboid: Option<Cuboid>,
}

struct Cuboid {
    lo: [f64; 3],
    hi: [f64; 3],
    sides: u32,
    lines: Vec<[[f64; 3]; 2]>,
}

pub fn solids(list: &[Json], quadrants: &[bool], world: (i32, i32, i32), mut old: Vec<Solid>) -> Vec<Solid> {
    let mut out = Vec::new();
    for (shape, &q) in list.iter().zip(quadrants) {
        let key = (shape.clone(), q, world);
        if let Some(i) = old.iter().position(|s| s.key == key) {
            out.push(old.swap_remove(i));
        } else if flag(shape, "enabled")
            && let Some(solid) = solid(shape, key)
        {
            out.push(solid);
        }
    }
    out
}

fn around(lo: [f64; 3], hi: [f64; 3], by: f64) -> Option<[[f64; 3]; 2]> {
    Some([lo.map(|v| v - by), hi.map(|v| v + by)])
}

fn solid(shape: &Json, key: (Json, bool, (i32, i32, i32))) -> Option<Solid> {
    let kind = text(shape, "type");
    let lines = flag(shape, "render_lines");
    if shapes::spawn_kind(kind) && !shapes::merged(shape) {
        return None;
    }
    let (min_y, max_y, distance) = key.2;
    let color = number(shape.get("color"))? as i64 as u32;
    let color_lines = number(shape.get("color_lines")).map_or(0xffff_ffff, |n| n as i64 as u32);
    let layers = shapes::layers(shape);
    let (axis, from, to) = layers;
    let within = |p: [i32; 3]| p[axis] >= from && p[axis] <= to;
    // `getExpandedBox`.
    let keep = |p: [i32; 3]| within(p) && p[1] >= min_y && p[1] <= max_y;
    let edge = match text(shape, "render_type") {
        "inner_edge" => Edge::Inner,
        "full_block" => Edge::Full,
        _ => Edge::Outer,
    };
    let combine = flag(shape, "combine_quads");
    let all = [0, 1, 2, 3, 4, 5];
    let (mut near, mut cuboid) = (None, None);
    let center;
    let mesh = if matches!(kind, "box" | "centered_box") {
        let [lo, hi] = bounds(shape);
        near = around(lo, hi, f64::from(distance) * 32.0);
        center = [0, 1, 2].map(|i| (lo[i] + hi[i]) / 2.0);
        cuboid = Some(cuboid_of(shape, lo, hi));
        Mesh::default()
    } else if kind == "block_line" {
        let (start, end) = (vec3(shape, "start").unwrap_or_default(), vec3(shape, "end").unwrap_or_default());
        center = [0, 1, 2].map(|i| (start[i] + end[i]) / 2.0);
        let (a, b) = (snapped(shape, start), snapped(shape, end));
        near = around([0, 1, 2].map(|i| a[i].min(b[i])), [0, 1, 2].map(|i| a[i].max(b[i])), 512.0);
        let length = [0, 1, 2].map(|i| (b[i] - a[i]).abs());
        if length.iter().map(|v| v * v).sum::<f64>().sqrt() > 30000.0 {
            return None;
        }
        let mut set = Positions::default();
        trace(a, b, |p| {
            if keep(p) {
                set.insert(p);
            }
        });
        let faces = voxel::faces(&set, &all, Edge::Full, &|_| false, &|p| combine || within(p));
        let horizontal = if length[0] >= length[2] { 0 } else { 2 };
        let main = if length[1] >= length[0] && length[1] >= length[2] { 1 } else { horizontal };
        if combine {
            let along = |side| if side == 1 { horizontal } else { main };
            let mut rects = voxel::strips(&faces, along);
            voxel::in_layers(&mut rects, layers);
            for r in &mut rects {
                let side = voxel::SIDES[r.side].0;
                let strip = along(side);
                if strip != side {
                    voxel::as_drawn(r, strip, 3 - strip - side);
                }
            }
            Mesh::new(&rects)
        } else {
            Mesh::new(&voxel::single(&faces))
        }
    } else if shapes::tapered(kind) {
        let origin = ["origin_x", "origin_y", "origin_z"].map(|k| double(shape, k) as i32);
        center = origin.map(f64::from);
        let set = taper(shape, kind, origin, min_y, max_y);
        Mesh::new(&voxel::single(&voxel::faces(&set, &all, edge, &|_| false, &within)))
    } else {
        let c = snapped(shape, vec3(shape, "center")?);
        let radius = double(shape, "radius");
        center = c;
        near = around(c, c, radius + 512.0);
        let block = c.map(|v| v.floor() as i32);
        let square = radius * radius;
        let main = direction(text(shape, "main_axis"));
        let main_axis = voxel::SIDES[main].0;
        let from_center = move |p: [i32; 3]| [0, 1, 2].map(|i| f64::from(p[i]) + 0.5 - c[i]);
        if matches!(kind, "circle" | "square" | "rhombus") {
            let height = (double(shape, "height") as i32).clamp(1, 8192);
            let test: Box<dyn Fn([i32; 3]) -> bool> = {
                let flat = move |p| {
                    let mut d = from_center(p).map(f64::abs);
                    d[main_axis] = 0.0;
                    d
                };
                match kind {
                    "circle" => Box::new(move |p| flat(p).iter().map(|v| v * v).sum::<f64>() <= square),
                    "square" => Box::new(move |p| flat(p).iter().all(|v| *v <= radius + 1e-6)),
                    _ => Box::new(move |p| flat(p).iter().sum::<f64>() <= radius + 1e-6),
                }
            };
            if combine {
                let set = voxel::rings(block, main, 1, &test, &keep);
                let faces = voxel::faces(&set, &all, edge, &test, &|_| true);
                let mut rects = voxel::strips(&faces, |side| strip_axis(main_axis, side));
                voxel::in_layers(&mut rects, layers);
                for r in &mut rects {
                    // `buildStripsToQuadsForCircle`: the sides reach over the height, the far
                    // cap moves to the end.
                    let (axis, step) = voxel::SIDES[main];
                    if voxel::SIDES[r.side].0 != axis {
                        r.len[axis] = height;
                        if step < 0 {
                            r.start[axis] -= height - 1;
                        }
                    } else {
                        let strip = strip_axis(axis, axis);
                        voxel::as_drawn(r, strip, 3 - strip - axis);
                        if r.side == main {
                            r.start[axis] += step * (height - 1);
                        }
                    }
                }
                Mesh::new(&rects)
            } else {
                let set = voxel::rings(block, main, height, &test, &keep);
                let sides: Vec<usize> = all.into_iter().filter(|&s| edge == Edge::Full || voxel::SIDES[s].0 != main_axis).collect();
                Mesh::new(&voxel::single(&voxel::faces(&set, &sides, edge, &test, &within)))
            }
        } else {
            let margin = double(shape, "margin");
            let quadrants = key.1;
            // `ShapeSpawnSphere.isPositionOnOrInsideRing`.
            let spawn = move |p: [i32; 3]| {
                let at = [f64::from(p[0]) + 0.5, f64::from(p[1]) + 1.0, f64::from(p[2]) + 0.5];
                let squared = |q: [f64; 3]| (0..3).map(|i| (at[i] - q[i]).powi(2)).sum::<f64>();
                if quadrants {
                    let side = |i: usize| if f64::from(p[i]) <= c[i] { c[i] - margin } else { c[i] + margin };
                    squared([side(0), c[1], side(2)]) < square || squared(c) < square
                } else {
                    let closest = |i: usize| at[i].max(c[i] - margin).min(c[i] + margin);
                    squared([closest(0), c[1], closest(2)]) < square
                }
            };
            let (top, bottom) = (double(shape, "top_trim"), double(shape, "bottom_trim"));
            let axes = ["radius_y", "radius_z"].map(|k| number(shape.get(k)).unwrap_or(radius));
            let test: Box<dyn Fn([i32; 3]) -> bool> = match kind {
                "sphere_blocky" => Box::new(move |p| from_center(p).iter().map(|v| v * v).sum::<f64>() <= square),
                "clipped_spawn_sphere_y" => Box::new(move |p| {
                    let y = f64::from(p[1]) + 0.5;
                    y >= c[1] - (radius - bottom) && y <= c[1] + (radius - top) && spawn(p)
                }),
                "ellipsoid_spawn" => Box::new(move |p| {
                    let d = from_center(p);
                    d[0] * d[0] / square + d[1] * d[1] / (axes[0] * axes[0]) + d[2] * d[2] / (axes[1] * axes[1]) <= 1.0
                }),
                _ => Box::new(spawn),
            };
            let total = if kind == "sphere_blocky" { radius } else { radius + margin };
            let set = voxel::sphere(block, total as i32, &test, &keep);
            let faces = voxel::faces(&set, &all, edge, &test, &|p| combine || within(p));
            if combine {
                sphere_quads(&faces, main_axis, layers)
            } else {
                Mesh::new(&voxel::single(&faces))
            }
        }
    };
    let drawn = Drawn { mesh: Arc::new(mesh), color, color_lines, lines, through: flag(shape, "render_through") };
    Some(Solid { key, near, center, center_box: flag(shape, "render_center_box"), drawn, cuboid })
}

/// `SphereUtils.buildSphereShellToQuads`.
pub fn sphere_quads(faces: &[([i32; 3], usize)], main_axis: usize, layers: (usize, i32, i32)) -> Mesh {
    let mut strips = voxel::strips(faces, |side| strip_axis(main_axis, side));
    voxel::in_layers(&mut strips, layers);
    let mut rects = voxel::merge(strips, |side| if side != main_axis { main_axis } else if main_axis == 1 { 2 } else { 1 });
    for r in &mut rects {
        let side = voxel::SIDES[r.side].0;
        let strip = strip_axis(main_axis, side);
        voxel::as_drawn(r, strip, 3 - strip - side);
    }
    Mesh::new(&rects)
}

/// `buildSphereShellToStrips`: the axis a side's strips run along.
fn strip_axis(main: usize, side: usize) -> usize {
    if side != main { voxel::third(main, side) } else if main == 1 { 0 } else { 1 }
}

/// `ShapeTaperedBase.generateShapeBlocks`.
fn taper(shape: &Json, kind: &str, origin: [i32; 3], min_y: i32, max_y: i32) -> Positions {
    let mut set = Positions::default();
    let height = (double(shape, "height") as i32).max(1);
    let (bottom, top) = (double(shape, "bottom_radius").trunc(), double(shape, "top_radius").trunc());
    let (axis, step) = voxel::SIDES[direction(text(shape, "direction"))];
    let (first, second) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    for h in 0..=height {
        let bound = bottom - (bottom - top) * (f64::from(h) / f64::from(height));
        let reach = bound.ceil() as i32;
        for u in -reach..=reach {
            for v in -reach..=reach {
                let (a, b) = (f64::from(u.abs()), f64::from(v.abs()));
                let inside = match kind {
                    "cone" => a * a + b * b <= bound * bound,
                    "pyramid" => a <= bound && b <= bound,
                    "diamond_pyramid" => a + b <= bound,
                    _ => a <= bound && b <= bound && a + b <= bound * 1.5,
                };
                let mut p = origin;
                p[axis] += step * h;
                p[first] += u;
                p[second] += v;
                if inside && p[1] >= min_y && p[1] < max_y {
                    set.insert(p);
                }
            }
        }
    }
    set
}

/// `RayTracer.iterateAllPositions`.
fn trace(start: [f64; 3], end: [f64; 3], mut out: impl FnMut([i32; 3])) {
    let last = end.map(|v| v.floor() as i32);
    let mut at = start;
    let mut block = start.map(|v| v.floor() as i32);
    out(block);
    while block != last && at.iter().all(|v| !v.is_nan()) {
        let left = [0, 1, 2].map(|i| end[i] - at[i]);
        let (mut next, mut step) = ([999.0; 3], [999.0; 3]);
        for i in 0..3 {
            if last[i] != block[i] {
                next[i] = f64::from(block[i]) + if last[i] > block[i] { 1.0 } else { 0.0 };
                step[i] = (next[i] - at[i]) / left[i];
            }
            if step[i] == 0.0 {
                step[i] = -1.0e-4;
            }
        }
        let k = if step[0] <= step[1] && step[0] <= step[2] { 0 } else if step[1] <= step[2] && step[1] <= step[0] { 1 } else { 2 };
        let back = last[k] <= block[k];
        for i in 0..3 {
            at[i] = if i == k { next[i] } else { at[i] + left[i] * step[k] };
        }
        block = at.map(|v| v.floor() as i32);
        if back {
            block[k] -= 1;
        }
        out(block);
    }
}

/// `renderBoxEnabledEdgeLines` and `renderGridLines`.
fn cuboid_of(shape: &Json, lo: [f64; 3], hi: [f64; 3]) -> Cuboid {
    let sides = number(shape.get("enabled_sides")).map_or(0x3f, |n| n as u32);
    let on = |axis: usize, high: bool| {
        let side = (0..6).find(|&s| voxel::SIDES[s] == (axis, if high { 1 } else { -1 })).unwrap_or(0);
        sides & (1 << side) != 0
    };
    let mut lines = Vec::new();
    for axis in 0..3 {
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        for (u, v) in [(false, false), (false, true), (true, false), (true, true)] {
            if on(a, u) || on(b, v) {
                let mut from = lo;
                from[a] = if u { hi[a] } else { lo[a] };
                from[b] = if v { hi[b] } else { lo[b] };
                let mut to = from;
                to[axis] = hi[axis];
                lines.push([from, to]);
            }
        }
    }
    if !matches!(shape.get("grid_enabled"), Some(Json::Bool(false))) {
        let size = vec3(shape, "grid_size").unwrap_or([16.0; 3]);
        let first = vec3(shape, "grid_start_offset").unwrap_or_default();
        let last = vec3(shape, "grid_end_offset").unwrap_or_default();
        for axis in 0..3 {
            for high in [false, true].into_iter().filter(|&h| on(axis, h)) {
                for (a, b) in [((axis + 1) % 3, (axis + 2) % 3), ((axis + 2) % 3, (axis + 1) % 3)] {
                    let mut at = lo[a] + first[a];
                    while at <= hi[a] - last[a] && lines.len() < 200_000 && size[a] > 0.0 {
                        let mut from = [0.0; 3];
                        (from[axis], from[a], from[b]) = (if high { hi[axis] } else { lo[axis] }, at, lo[b] + first[b]);
                        let mut to = from;
                        to[b] = hi[b] - last[b];
                        lines.push([from, to]);
                        at += size[a];
                    }
                }
            }
        }
    }
    Cuboid { lo, hi, sides, lines }
}

impl Solid {
    pub fn draw(&self, camera: [f64; 3], width: f32, meshes: &mut Vec<Drawn>, out: &mut dyn WorldDrawContext) {
        if self.near.is_some_and(|[lo, hi]| (0..3).any(|i| camera[i] < lo[i] || camera[i] >= hi[i])) {
            return;
        }
        let d = &self.drawn;
        if self.center_box {
            shapes::center_box(self.center, (d.color, d.color_lines), d.lines, d.through, width, out);
        }
        let Some(c) = &self.cuboid else {
            meshes.push(d.clone());
            return;
        };
        let depth = if d.through { WorldDepth::ThroughWalls } else { WorldDepth::Tested };
        let mut quads = Vec::new();
        for (s, &(axis, step)) in voxel::SIDES.iter().enumerate() {
            if c.sides & (1 << s) == 0 {
                continue;
            }
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            let corners = [(c.lo[a], c.lo[b]), (c.hi[a], c.lo[b]), (c.hi[a], c.hi[b]), (c.lo[a], c.hi[b])].map(|(u, v)| {
                let mut p = [0.0; 3];
                (p[axis], p[a], p[b]) = (if step > 0 { c.hi[axis] } else { c.lo[axis] }, u, v);
                p
            });
            quads.push(WorldQuad::new(corners, d.color, depth));
        }
        let _ = out.quads(&quads);
        if d.lines {
            let mut lines: Vec<&[[f64; 3]; 2]> = c.lines.iter().collect();
            if lines.len() > MAX_LINES {
                // The nearest ones.
                let far = |l: &[[f64; 3]; 2]| (0..3).map(|i| (camera[i] - camera[i].clamp(l[0][i], l[1][i].max(l[0][i]))).powi(2)).sum::<f64>();
                lines.sort_by(|a, b| far(a).total_cmp(&far(b)));
                lines.truncate(MAX_LINES);
            }
            let lines: Vec<WorldLine> = lines.into_iter().map(|l| WorldLine::new(l[0], l[1], d.color_lines, width, depth)).collect();
            let _ = out.lines(&lines);
        }
    }
}

/// `ShapeType.createShape`, `onShapeInit` and `toJson`: a new, disabled shape at the camera.
pub fn create(kind: usize, color: u32, at: [f64; 3]) -> Json {
    let (id, name, _, radius, margin) = KINDS[kind];
    let string = |v: &str| Json::Str(v.to_string());
    let int = |v: i64| Json::Num(v.to_string());
    let real = |v: f64| Json::Num(format!("{v:?}"));
    let vector = |v: [f64; 3]| Json::Arr(v.map(real).to_vec());
    let layers = [("mode", string("ALL")), ("axis", string("y")), ("follow_player", Json::Bool(false))]
        .into_iter()
        .chain(["layer_single", "layer_above", "layer_below", "layer_range_min", "layer_range_max"].map(|k| (k, int(0))));
    let mut all = vec![
        ("type", string(id)),
        ("color", int(i64::from(color as i32))),
        ("color_lines", int(-1)),
        ("enabled", Json::Bool(false)),
        ("display_name", string(name)),
        ("render_center_box", Json::Bool(false)),
        ("render_lines", Json::Bool(false)),
        ("render_through", Json::Bool(false)),
        ("render_type", string("outer_edge")),
        ("layers", Json::Obj(layers.map(|(k, v)| (k.to_string(), v)).collect())),
    ];
    let corner = at.map(|v| v + 16.0);
    if matches!(id, "box" | "centered_box") {
        let (a, b) = if id == "box" { (at, corner) } else { (at.map(|v| v - 8.0), at.map(|v| v + 8.0)) };
        all.extend([
            ("enabled_sides", int(0x3f)),
            ("grid_enabled", Json::Bool(true)),
            ("grid_size", vector([16.0; 3])),
            ("grid_start_offset", vector([0.0; 3])),
            ("grid_end_offset", vector([0.0; 3])),
            ("corner1", vector(a)),
            ("corner2", vector(b)),
        ]);
        if id == "centered_box" {
            all.extend([("width", real(16.0)), ("height", real(16.0)), ("depth", real(16.0)), ("center", vector(at))]);
        }
    } else if shapes::tapered(id) {
        for (key, v) in ["origin_x", "origin_y", "origin_z"].into_iter().zip(at) {
            all.push((key, int(v.floor() as i64)));
        }
        all.extend([("bottom_radius", int(8)), ("top_radius", int(0)), ("height", int(16)), ("direction", string("up"))]);
    } else {
        all.extend([("snap", string("center")), ("combine_quads", Json::Bool(false))]);
        if id == "block_line" {
            all.extend([("start", vector(at)), ("end", vector(corner))]);
        } else {
            // `ShapeCircleBase`: the block the camera is in.
            all.push(("center", vector([at[0].floor() + 0.5, at[1].floor(), at[2].floor() + 0.5])));
            all.extend([("main_axis", string("UP")), ("radius", real(radius))]);
            match id {
                "circle" | "square" | "rhombus" => all.push(("height", int(1))),
                "sphere_blocky" => {}
                _ => all.push(("margin", real(margin))),
            }
            match id {
                "clipped_spawn_sphere_y" => all.extend([("top_trim", real(0.0)), ("bottom_trim", real(0.0))]),
                "ellipsoid_spawn" => all.extend([("radius_y", real(radius)), ("radius_z", real(radius))]),
                _ => {}
            }
        }
    }
    Json::Obj(all.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

/// `moveToPosition`.
pub fn move_to(shape: &mut Json, at: [f64; 3]) {
    let kind = text(shape, "type").to_string();
    if shapes::tapered(&kind) {
        for (key, v) in ["origin_x", "origin_y", "origin_z"].into_iter().zip(at) {
            shape.set(key, Json::Num((v.floor() as i64).to_string()));
        }
    } else if kind == "block_line" {
        let (a, b) = (vec3(shape, "start").unwrap_or_default(), vec3(shape, "end").unwrap_or_default());
        set_vec3(shape, "start", at);
        set_vec3(shape, "end", [0, 1, 2].map(|i| at[i] + b[i] - a[i]));
    } else if !matches!(kind.as_str(), "box" | "centered_box") {
        // `ShapeBase.moveToPosition` does nothing for the boxes.
        set_vec3(shape, "center", at);
    }
}
