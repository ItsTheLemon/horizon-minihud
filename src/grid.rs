//! `OverlayRendererBlockGrid` and `OverlayRendererSpawnableColumnHeights`.
use std::cell::Cell;
use std::sync::Arc;

use mod_api::{ClientHost, Heightmap, HostBlockStates, Identifier, LevelRef, WorldDrawContext};

use crate::malilib::config::ConfigFile;
use crate::options;
use crate::voxel::{Drawn, Mesh};

/// The widest: 128 columns each way.
const SIZE: usize = 257;
pub const COLUMN_BYTES: u32 = 16 * (3 + (SIZE * SIZE).div_ceil(4) as u32);

fn int(c: &ConfigFile, name: &str) -> i32 {
    options::GENERIC.iter().find(|o| o.name == name).map_or(0, |o| o.int(c) as i32)
}

fn color(c: &ConfigFile, name: &str) -> u32 {
    options::COLORS.iter().find(|o| o.name == name).map_or(0, |o| o.color(c))
}

#[derive(Default)]
pub struct BlockGrid {
    /// `lastUpdatePos`, with the options it was built with.
    last: Option<([i32; 3], String, i32)>,
    drawn: Vec<Drawn>,
}

impl BlockGrid {
    pub fn clear(&mut self) {
        self.last = None;
        self.drawn.clear();
    }

    pub fn drawn(&self) -> &[Drawn] {
        &self.drawn
    }

    pub fn update(&mut self, host: &dyn ClientHost, c: &ConfigFile, level: LevelRef, p: [f64; 3], camera: [f64; 3]) {
        let mode = c.string("Generic", "blockGridOverlayMode", "all").to_string();
        let radius = int(c, "blockGridOverlayRadius");
        let color = color(c, "blockGridOverlayColor");
        if let Some((at, m, r)) = &self.last
            && *m == mode
            && *r == radius
            && (0..3).all(|i| (p[i] - f64::from(at[i])).abs() <= 8.0)
        {
            self.drawn.iter_mut().for_each(|d| d.color_lines = color);
            return;
        }
        let at = p.map(|v| v.floor() as i32);
        let mesh = if mode == "all" {
            // `renderLinesAll` takes whole blocks off the camera's position, so the lines stand off
            // the blocks by the camera's fraction at the update.
            let end = [0, 1, 2].map(|i| at[i] + radius - (camera[i].ceil() - camera[i].floor()) as i32 - 1);
            Mesh::lattice(at.map(|v| v - radius), end, camera.map(|v| (v - v.floor()) as f32))
        } else {
            let states = host.block_states();
            // `None` outside the world reads as air.
            let air = |p| level.block_state(host, p).is_none_or(|s| states.is_air(s).unwrap_or(false));
            let mut mesh = Mesh::default();
            for x in at[0] - radius..=at[0] + radius {
                for z in at[2] - radius..=at[2] + radius {
                    for y in at[1] - radius..=at[1] + radius {
                        let empty = air([x, y, z]);
                        let near = |[dx, dy, dz]: [i32; 3]| !air([x + dx, y + dy, z + dz]);
                        if if mode == "non_air" {
                            !empty
                        } else {
                            empty && [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]].into_iter().any(near)
                        } {
                            mesh.outline([x, y, z]);
                        }
                    }
                }
            }
            mesh
        };
        self.drawn = vec![Drawn { mesh: Arc::new(mesh), color: 0, color_lines: color, lines: true, through: false }];
        self.last = Some((at, mode, radius));
    }
}

#[derive(Default)]
pub struct Columns {
    ticks: u32,
    last: Option<([i32; 2], i32)>,
    from: [i32; 2],
    color: u32,
    heights: Vec<f32>,
    held: Cell<bool>,
}

impl Columns {
    pub fn clear(&mut self) {
        self.last = None;
        self.heights.clear();
    }

    /// Java is told of changed chunks and looks once a second.
    /// `markChunkChanged`.
    pub fn invalidate(&mut self) {
        self.last = None;
    }

    pub fn update(&mut self, host: &dyn ClientHost, c: &ConfigFile, level: LevelRef, p: [f64; 3]) {
        self.ticks = self.ticks.wrapping_add(1);
        self.color = color(c, "spawnableColumnHeightsOverlayColor");
        let radius = int(c, "spawnableColumnHeightsOverlayRadius").clamp(0, 128);
        let at = [p[0].floor() as i32, p[2].floor() as i32];
        if self.ticks % 20 != 0 && self.last.is_some_and(|(l, r)| r == radius && (0..2).all(|i| (l[i] - at[i]).abs() <= 8)) {
            return;
        }
        // `(int) entity.getX()`.
        let from = [p[0] as i32 - radius, p[2] as i32 - radius];
        let size = 2 * radius + 1;
        let bottom = level.height(host).map_or(0, |h| h.0) as f32;
        let mut heights = vec![bottom; (size * size) as usize];
        let columns: Vec<(i32, i32)> = (0..size * size).map(|i| (from[0] + i / size, from[1] + i % size)).collect();
        for (part, out) in columns.chunks(1024).zip(heights.chunks_mut(1024)) {
            for (h, y) in out.iter_mut().zip(host.client_surface_heights(part, Heightmap::WorldSurface).unwrap_or_default()) {
                *h = y.map_or(bottom, |y| y as f32);
            }
        }
        self.last = Some((at, radius));
        if self.from != from || self.heights != heights {
            (self.from, self.heights) = (from, heights);
            self.held.set(false);
        }
    }

    pub fn draw(&self, host: &dyn ClientHost, camera: [f64; 3], width: f32, out: &mut dyn WorldDrawContext) {
        if self.heights.is_empty() {
            return;
        }
        let Ok(id) = Identifier::parse("minihud:columns") else { return };
        let Ok(pipeline) = host.render_assets().render_pipeline(&id) else { return };
        let bytes = |v: &[f32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        if !self.held.get() {
            if out.write_pipeline_buffer(pipeline, 0, 48, &bytes(&self.heights)).is_err() {
                return;
            }
            self.held.set(true);
        }
        let block = camera.map(f64::floor);
        let size = (self.heights.len() as f64).sqrt() as f32;
        let part = |n: u32| (self.color >> n & 0xff) as f32 / 255.0;
        let head = [
            (camera[0] - block[0]) as f32, camera[1] as f32, (camera[2] - block[2]) as f32, width * 0.5,
            (f64::from(self.from[0]) - block[0]) as f32, (f64::from(self.from[1]) - block[2]) as f32, size, 0.0,
            part(16), part(8), part(0), part(24),
        ];
        if out.write_pipeline_buffer(pipeline, 0, 0, &bytes(&head)).is_ok() {
            let _ = out.pipeline_screen(pipeline);
        }
    }
}
