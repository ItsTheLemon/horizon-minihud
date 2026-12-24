//! The block-based shapes (`SphereUtils`, `ShapeCircle.buildStripsToQuadsForCircle` and
//! `RenderUtils.renderCircleBlockPositions`): the same faces and outlines as Java's quads. A view
//! takes 4096 quads, so the faces go into a hash of 4x4x4 bricks that a shader walks
//! (`assets/minihud/shaders/pipeline/mesh.wgsl`).
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Arc;

use mod_api::{ClientHost, Identifier, WorldDrawContext};

pub const HEAD_BYTES: u32 = 16 * (2 + 4 * MAX_MESHES as u32);
pub const SLOT_BYTES: u32 = 16 * SLOTS as u32;
pub const CELL_BYTES: u32 = 16 * 16 * MAX_BRICKS as u32;
const MAX_MESHES: usize = 64;
const SLOTS: usize = 65536;
const MAX_BRICKS: usize = 32768;

/// Down, up, north, south, west, east (`Direction.get3DDataValue`): axis and step.
pub const SIDES: [(usize, i32); 6] = [(1, -1), (1, 1), (2, -1), (2, 1), (0, -1), (0, 1)];
const EAST: usize = 5;
const UP: usize = 1;

#[derive(Default)]
pub struct Fast(u64);

impl Hasher for Fast {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(u64::from(*b));
        }
    }
    fn write_i32(&mut self, v: i32) {
        self.write_u64(v as u32 as u64);
    }
    fn write_usize(&mut self, v: usize) {
        self.write_u64(v as u64);
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(23) ^ v).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

type Pos = [i32; 3];
type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<Fast>>;
pub type Positions = HashSet<Pos, BuildHasherDefault<Fast>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Outer,
    Inner,
    Full,
}

fn step(p: Pos, side: usize, by: i32) -> Pos {
    let (axis, d) = SIDES[side];
    let mut p = p;
    p[axis] += d * by;
    p
}

/// `getNextHorizontalDirection` (counter clockwise) and `getNextVerticalRingDirection`.
fn next_direction(dir: usize, ring_axis: usize) -> usize {
    match (ring_axis, dir) {
        // Horizontal: north, west, south, east.
        (1, 2) => 4,
        (1, 4) => 3,
        (1, 3) => 5,
        (1, _) => 2,
        (2, 4) => 1,
        (2, 5) => 0,
        (2, 0) => 4,
        (2, _) => 5,
        (_, 2) => 1,
        (_, 3) => 0,
        (_, 0) => 2,
        (_, _) => 3,
    }
}

/// `addPositionsOnHorizontalBlockRing` (axis 1) and `addPositionsOnVerticalBlockRing`.
fn ring(out: &mut dyn FnMut(Pos), at: Pos, axis: usize, test: &dyn Fn(Pos) -> bool) {
    let start = if axis == 1 { EAST } else { UP };
    // `movePositionToRing`.
    let mut pos = at;
    if !test(pos) {
        return;
    }
    while test(step(pos, start, 1)) {
        pos = step(pos, start, 1);
    }
    let first = pos;
    let mut seen = Positions::default();
    let mut direction = start;
    out(pos);
    loop {
        // `getNextPositionOnBlockRing`.
        let (mut escape, mut dir_out, mut found) = (direction, direction, None);
        for _ in 0..4 {
            let p = step(pos, escape, 1);
            if test(p) {
                found = Some((p, dir_out));
                break;
            }
            let turned = next_direction(escape, axis);
            let p = step(p, turned, 1);
            if test(p) {
                found = Some((p, dir_out));
                break;
            }
            dir_out = escape;
            escape = turned;
        }
        let Some((p, d)) = found else { break };
        (pos, direction) = (p, d);
        if pos == first || !seen.insert(pos) {
            break;
        }
        out(pos);
    }
}

/// `SphereUtils.collectSpherePositions`.
pub fn sphere(center: Pos, radius: i32, test: &dyn Fn(Pos) -> bool, keep: &dyn Fn(Pos) -> bool) -> Positions {
    let mut set = Positions::default();
    let mut out = |p: Pos| {
        if keep(p) {
            set.insert(p);
        }
    };
    ring(&mut out, center, 1, test);
    ring(&mut out, center, 2, test);
    for i in 1..radius + 2 {
        for (side, axis) in [(0, 1), (1, 1), (2, 2), (3, 2)] {
            ring(&mut out, step(center, side, i), axis, test);
        }
    }
    set
}

/// The rings of `renderCircleShapeQuads`: one block ring every step along `main`.
pub fn rings(center: Pos, main: usize, count: i32, test: &dyn Fn(Pos) -> bool, keep: &dyn Fn(Pos) -> bool) -> Positions {
    let mut set = Positions::default();
    // The test ignores the main axis, so every ring is the first one moved along it.
    let mut one = Vec::new();
    ring(&mut |p| one.push(p), center, SIDES[main].0, test);
    for i in 0..count {
        set.extend(one.iter().map(|&p| step(p, main, i)).filter(|&p| keep(p)));
    }
    set
}

/// `shouldRenderSide` and `renderCircleBlockPositions`: the exposed faces.
pub fn faces(set: &Positions, sides: &[usize], edge: Edge, test: &dyn Fn(Pos) -> bool, within: &dyn Fn(Pos) -> bool) -> Vec<(Pos, usize)> {
    let mut out = Vec::new();
    for &pos in set.iter().filter(|&&p| within(p)) {
        for &side in sides {
            let adjacent = step(pos, side, 1);
            if set.contains(&adjacent) {
                continue;
            }
            if match edge {
                Edge::Full => true,
                Edge::Outer => !test(adjacent),
                Edge::Inner => test(adjacent),
            } {
                out.push((pos, side));
            }
        }
    }
    out
}

/// `SideQuad`: the faces from `start` on, `len` blocks along each axis.
pub struct Rect {
    pub start: Pos,
    pub side: usize,
    pub len: Pos,
}

pub fn single(faces: &[(Pos, usize)]) -> Vec<Rect> {
    faces.iter().map(|&(start, side)| Rect { start, side, len: [1; 3] }).collect()
}

/// `buildSphereShellToStrips` or `buildPositionsToStrips`: runs along the axis `along` gives.
pub fn strips(faces: &[(Pos, usize)], along: impl Fn(usize) -> usize) -> Vec<Rect> {
    let set: HashSet<(Pos, usize), BuildHasherDefault<Fast>> = faces.iter().copied().collect();
    let mut out = Vec::new();
    for &(pos, side) in faces {
        let axis = along(SIDES[side].0);
        let mut len = [1; 3];
        if axis != SIDES[side].0 {
            let at = |d: i32| {
                let mut p = pos;
                p[axis] += d;
                (p, side)
            };
            if set.contains(&at(-1)) {
                continue;
            }
            while set.contains(&at(len[axis])) {
                len[axis] += 1;
            }
        }
        out.push(Rect { start: pos, side, len });
    }
    out
}

/// `buildStripsToQuads`: equal strips next to each other along the axis `along` gives.
pub fn merge(strips: Vec<Rect>, along: impl Fn(usize) -> usize) -> Vec<Rect> {
    let index: FastMap<(Pos, usize), Pos> = strips.iter().map(|s| ((s.start, s.side), s.len)).collect();
    let mut out = Vec::new();
    for s in strips {
        let axis = along(SIDES[s.side].0);
        let same = |d: i32| {
            let mut p = s.start;
            p[axis] += d;
            index.get(&(p, s.side)) == Some(&s.len)
        };
        if axis == SIDES[s.side].0 || s.len[axis] != 1 {
            out.push(s);
            continue;
        }
        if same(-1) {
            continue;
        }
        let mut n = 1;
        while same(n) {
            n += 1;
        }
        let mut len = s.len;
        len[axis] = n;
        out.push(Rect { len, ..s });
    }
    out
}

/// Java checks the layers where a strip begins to grow, not where it grows to: a strip with any
/// block in the layers is drawn whole.
pub fn in_layers(rects: &mut Vec<Rect>, (axis, from, to): (usize, i32, i32)) {
    rects.retain(|r| r.start[axis] <= to && r.start[axis] + (r.len[axis] - 1) >= from);
}

/// `renderInsetQuad`: a quad's width goes along X (Z on the west and east sides) and its height
/// along the other axis, whatever way the strip ran.
pub fn as_drawn(r: &mut Rect, width_axis: usize, height_axis: usize) {
    let (width, height) = (r.len[width_axis], r.len[height_axis]);
    let (w, h) = match SIDES[r.side].0 {
        0 => (2, 1),
        1 => (0, 2),
        _ => (0, 1),
    };
    r.len = [1; 3];
    r.len[w] = width;
    r.len[h] = height;
}

/// `getThirdAxis`.
pub fn third(a: usize, b: usize) -> usize {
    if a == b { if a == 1 { 0 } else { 1 } } else { 3 - a - b }
}

/// Blocks with a bit for each side drawn (0 to 5) and for each outlined edge of a side (from
/// bit 6, four a side: the lower and upper end of its first and second axis).
#[derive(Default)]
pub struct Mesh {
    bricks: FastMap<Pos, Box<[u32; 64]>>,
    lo: Pos,
    hi: Pos,
    /// Every block of the box outlined, without bricks.
    lattice: bool,
    shift: [f32; 3],
}

impl Mesh {
    /// `shift`: how far the lines are off the blocks' edges.
    pub fn lattice(lo: Pos, hi: Pos, shift: [f32; 3]) -> Self {
        Self { lo, hi, shift, lattice: true, ..Self::default() }
    }

    fn add(&mut self, p: Pos, bits: u32) {
        if self.bricks.is_empty() {
            (self.lo, self.hi) = (p, p);
        }
        for a in 0..3 {
            self.lo[a] = self.lo[a].min(p[a]);
            self.hi[a] = self.hi[a].max(p[a]);
        }
        let brick = self.bricks.entry(p.map(|v| v >> 2)).or_insert_with(|| Box::new([0; 64]));
        let [x, y, z] = p.map(|v| (v & 3) as usize);
        brick[x + y * 4 + z * 16] |= bits;
    }

    /// `drawBlockBoundingBoxOutlinesBatchedFakeLines`: the block's twelve edges.
    pub fn outline(&mut self, p: Pos) {
        self.add(p, 0x3fff_ffc0);
    }

    pub fn new(rects: &[Rect]) -> Self {
        let mut mesh = Self::default();
        for r in rects {
            let axis = SIDES[r.side].0;
            let (a, b) = match axis {
                0 => (1, 2),
                1 => (0, 2),
                _ => (0, 1),
            };
            let shift = 6 + r.side * 4;
            for u in 0..r.len[a] {
                for v in 0..r.len[b] {
                    let mut p = r.start;
                    p[a] += u;
                    p[b] += v;
                    let edges = u32::from(u == 0) | u32::from(u + 1 == r.len[a]) << 1 | u32::from(v == 0) << 2 | u32::from(v + 1 == r.len[b]) << 3;
                    mesh.add(p, 1 << r.side | edges << shift);
                }
            }
        }
        mesh
    }
}

/// A mesh as drawn.
#[derive(Clone)]
pub struct Drawn {
    pub mesh: Arc<Mesh>,
    pub color: u32,
    pub color_lines: u32,
    pub lines: bool,
    pub through: bool,
}

/// What the shaders' buffers hold: the meshes' addresses, by pipeline.
#[derive(Default)]
pub struct Gpu {
    held: [Cell<u64>; 2],
}

/// 30 bits as a float that is neither a NaN nor denormal.
fn pack(bits: u32) -> u32 {
    (bits & 0x7f_ffff) | 1 << 23 | (bits >> 23 & 0x3f) << 24 | (bits >> 29 & 1) << 31
}

fn hash(p: Pos, mesh: usize) -> usize {
    let mut h = (p[0] as u32).wrapping_mul(73_856_093) ^ (p[1] as u32).wrapping_mul(19_349_663) ^ (p[2] as u32).wrapping_mul(83_492_791);
    h ^= (mesh as u32).wrapping_mul(2_654_435_769);
    h ^= h >> 15;
    h as usize & (SLOTS - 1)
}

fn bytes(data: &[[f32; 4]]) -> Vec<u8> {
    data.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
}

impl Gpu {
    pub fn draw(&self, host: &dyn ClientHost, camera: [f64; 3], width: f32, all: &[Drawn], out: &mut dyn WorldDrawContext) {
        for (n, name) in ["minihud:mesh", "minihud:mesh_through"].into_iter().enumerate() {
            let list: Vec<&Drawn> = all.iter().filter(|d| d.through == (n == 1)).take(MAX_MESHES).collect();
            if list.is_empty() {
                continue;
            }
            let Ok(id) = Identifier::parse(name) else { continue };
            let Ok(pipeline) = host.render_assets().render_pipeline(&id) else { continue };
            let key = list.iter().fold(1, |k: u64, d| k.wrapping_mul(0x100_0000_01b3) ^ Arc::as_ptr(&d.mesh) as u64);
            if self.held[n].get() != key {
                let mut slots = vec![[0.0f32; 4]; SLOTS];
                let mut cells: Vec<u8> = Vec::new();
                let mut count = 0;
                for (m, d) in list.iter().enumerate() {
                    for (&at, brick) in &d.mesh.bricks {
                        if count == MAX_BRICKS {
                            break;
                        }
                        let mut slot = hash(at, m);
                        while slots[slot][3] != 0.0 {
                            slot = (slot + 1) & (SLOTS - 1);
                        }
                        slots[slot] = [at[0] as f32, at[1] as f32, at[2] as f32, (count + 1 + m * 65536) as f32];
                        cells.extend(brick.iter().flat_map(|w| pack(*w).to_le_bytes()));
                        count += 1;
                    }
                }
                if out.write_pipeline_buffer(pipeline, 1, 0, &bytes(&slots)).is_err()
                    || (!cells.is_empty() && out.write_pipeline_buffer(pipeline, 2, 0, &cells).is_err())
                {
                    continue;
                }
                self.held[n].set(key);
            }
            // Everything from the lower corner of the camera's brick.
            let brick = camera.map(|v| (v.floor() as i32) >> 2);
            let eye = [0, 1, 2].map(|i| (camera[i] - f64::from(brick[i] * 4)) as f32);
            let mut data = vec![[list.len() as f32, eye[0], eye[1], eye[2]], [brick[0] as f32, brick[1] as f32, brick[2] as f32, 0.0]];
            let rgba = |c: u32| [c >> 16, c >> 8, c, c >> 24].map(|v| (v & 0xff) as f32 / 255.0);
            for d in &list {
                let at = |p: Pos, i: usize, by: i32| (p[i] - brick[i] * 4 + by) as f32;
                let (lo, hi) = (d.mesh.lo, d.mesh.hi);
                data.push([at(lo, 0, 0), at(lo, 1, 0), at(lo, 2, 0), f32::from(u8::from(d.mesh.lattice))]);
                data.push([at(hi, 0, 1), at(hi, 1, 1), at(hi, 2, 1), if d.lines { width * 0.5 } else { 0.0 }]);
                data.push(if d.mesh.lattice { [d.mesh.shift[0], d.mesh.shift[1], d.mesh.shift[2], 0.0] } else { rgba(d.color) });
                data.push(rgba(d.color_lines));
            }
            if out.write_pipeline_buffer(pipeline, 0, 0, &bytes(&data)).is_ok() {
                let _ = out.pipeline_screen(pipeline);
            }
        }
    }
}
