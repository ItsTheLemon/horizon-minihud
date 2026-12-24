//! `OverlayRendererConduitRange` over `BaseBlockRangeOverlay`: a sphere of blocks around each
//! active conduit. The frame is counted as `ConduitBlockEntity.updateShape` does; the list is
//! re-read every second (Java is told of block changes by a mixin).
use mod_api::{ClientHost, LevelRef};

use crate::malilib::config::ConfigFile;
use crate::options;
use crate::shapes::Shape;

/// Ticks between re-reads.
const EVERY: u32 = 20;

#[derive(Default)]
pub struct ConduitRange {
    ticks: u32,
    last: Option<[i32; 3]>,
    spheres: Vec<Shape>,
}

impl ConduitRange {
    pub fn clear(&mut self) {
        self.spheres.clear();
        self.last = None;
    }

    pub fn spheres(&self) -> &[Shape] {
        &self.spheres
    }

    pub fn update(&mut self, host: &dyn ClientHost, c: &ConfigFile, level: LevelRef, pos: [i32; 3]) {
        self.ticks = self.ticks.wrapping_add(1);
        if let Some(last) = self.last
            && self.ticks % EVERY != 0
            && (0..3).all(|i| (pos[i] - last[i]).abs() <= 16)
        {
            return;
        }
        self.last = Some(pos);
        self.spheres.clear();
        let Some((min_y, height)) = level.height(host) else { return };
        let color = |name: &str| options::COLORS.iter().find(|o| o.name == name).map_or(0, |o| o.color(c));
        let flag = |name: &str| options::GENERIC.iter().find(|o| o.name == name).is_some_and(|o| o.bool(c));
        let (cx, cz) = (pos[0] >> 4, pos[2] >> 4);
        let reach = host.graphics_options().render_distance as i32;
        // `level_block_entities` takes at most 64 chunks: tiles of 8 by 8.
        for tx in (cx - reach..=cx + reach).step_by(8) {
            for tz in (cz - reach..=cz + reach).step_by(8) {
                let min = [tx * 16, min_y, tz * 16];
                let max = [(tx + 8).min(cx + reach + 1) * 16, min_y + height, (tz + 8).min(cz + reach + 1) * 16];
                let Some(found) = level.block_entities(host, min, max) else { continue };
                for conduit in found.into_iter().filter(|b| b.id == "minecraft:conduit") {
                    let count = frame(host, level, conduit.pos);
                    // `isActive`.
                    if count < 16 {
                        continue;
                    }
                    self.spheres.push(Shape::block_sphere(
                        conduit.pos.map(|v| f64::from(v) + 0.5),
                        f64::from(count / 7 * 16),
                        color("conduitRange"),
                        color("conduitRangeOutlines"),
                        flag("conduitRangeOverlayOutlines"),
                        flag("conduitRangeOverlayThrough"),
                    ));
                }
            }
        }
    }
}

/// The frame blocks of an active conduit, 0 unless its 3x3x3 is all water.
fn frame(host: &dyn ClientHost, level: LevelRef, [x, y, z]: [i32; 3]) -> i32 {
    let name = |p: [i32; 3]| level.block_state(host, p).and_then(|s| host.block_state_string(s));
    let water = |p: [i32; 3]| {
        name(p).is_some_and(|s| {
            let id = s.split('[').next().unwrap_or_default();
            s.contains("waterlogged=true")
                || ["water", "kelp", "kelp_plant", "seagrass", "tall_seagrass", "bubble_column"]
                    .iter()
                    .any(|w| id.strip_prefix("minecraft:") == Some(w))
        })
    };
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if !water([x + dx, y + dy, z + dz]) {
                    return 0;
                }
            }
        }
    }
    let mut count = 0;
    for dx in -2i32..=2 {
        for dy in -2i32..=2 {
            for dz in -2i32..=2 {
                let (ax, ay, az) = (dx.abs(), dy.abs(), dz.abs());
                let ring = dx == 0 && (ay == 2 || az == 2)
                    || dy == 0 && (ax == 2 || az == 2)
                    || dz == 0 && (ax == 2 || ay == 2);
                if (ax > 1 || ay > 1 || az > 1)
                    && ring
                    && name([x + dx, y + dy, z + dz]).is_some_and(|s| {
                        let id = s.split('[').next().unwrap_or_default();
                        matches!(
                            id,
                            "minecraft:prismarine"
                                | "minecraft:prismarine_bricks"
                                | "minecraft:sea_lantern"
                                | "minecraft:dark_prismarine"
                        )
                    })
                {
                    count += 1;
                }
            }
        }
    }
    count
}
