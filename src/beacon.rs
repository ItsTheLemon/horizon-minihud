//! `OverlayRendererBeaconRange` over `BaseBlockRangeOverlay`. The pyramid and beam are read from
//! the blocks as `BeaconBlockEntity.tick` does; the list is re-read every second (Java is told of
//! block changes by a mixin).
use mod_api::{ClientHost, HostBlockStates, Heightmap, LevelRef, Tag, WorldDrawContext};

use crate::malilib::config::ConfigFile;
use crate::malilib::overlay::Overlay;
use crate::options;

/// Ticks between re-reads.
const EVERY: u32 = 20;

#[derive(Default)]
pub struct BeaconRange {
    overlay: Overlay,
    ticks: u32,
    last: Option<[i32; 3]>,
}

impl BeaconRange {
    pub fn clear(&mut self) {
        self.overlay.clear();
        self.last = None;
    }

    pub fn update(&mut self, host: &dyn ClientHost, c: &ConfigFile, level: LevelRef, pos: [i32; 3], camera_y: f64) {
        self.ticks = self.ticks.wrapping_add(1);
        if let Some(last) = self.last
            && self.ticks % EVERY != 0
            && (0..3).all(|i| (pos[i] - last[i]).abs() <= 16)
        {
            return;
        }
        self.last = Some(pos);
        self.overlay.clear();
        let Some((min_y, height)) = level.height(host) else { return };
        let check_effect = options::GENERIC
            .iter()
            .find(|o| o.name == "beaconRangeOverlayCheckPrimaryEffect")
            .is_some_and(|o| o.bool(c));
        let width = options::GENERIC.iter().find(|o| o.name == "defaultLineWidth").map_or(2.0, |o| o.double(c) as f32);
        let (cx, cz) = (pos[0] >> 4, pos[2] >> 4);
        // `level_block_entities` takes at most 64 chunks: tiles of 8 by 8.
        let chunks = host.graphics_options().render_distance as i32;
        let mut beacons = Vec::new();
        for tx in (cx - chunks..=cx + chunks).step_by(8) {
            for tz in (cz - chunks..=cz + chunks).step_by(8) {
                let min = [tx * 16, min_y, tz * 16];
                let max = [(tx + 8).min(cx + chunks + 1) * 16, min_y + height, (tz + 8).min(cz + chunks + 1) * 16];
                if let Some(found) = level.block_entities(host, min, max) {
                    beacons.extend(found.into_iter().filter(|b| b.id == "minecraft:beacon").map(|b| b.pos));
                }
            }
        }
        for beacon in beacons {
            let tier = pyramid(host, level, beacon, min_y);
            if tier == 0 || !beam(host, level, beacon) || (check_effect && !has_effect(host, level, beacon, tier)) {
                continue;
            }
            let name = format!("beaconRangeLvl{tier}");
            let Some(color) = options::COLORS.iter().find(|o| o.name == name).map(|o| o.color(c)) else { continue };
            let range = tier * 10 + 10;
            let [x, y, z] = beacon;
            let min = [(x - range) as f64, (y - range) as f64, (z - range) as f64];
            let top = top_over_terrain(host, beacon, range, min_y);
            // As in the Java: the height over the terrain is added to the camera's, not to the world's zero.
            let max = [(x + range + 1) as f64, camera_y + top as f64, (z + range + 1) as f64];
            self.overlay.box_sides(min, max, color);
            self.overlay.box_edges(min, max, color | 0xff00_0000, width);
        }
    }

    pub fn draw(&self, out: &mut dyn WorldDrawContext) {
        if !self.overlay.is_empty() {
            self.overlay.draw(out);
        }
    }
}

/// `BeaconBlockEntity.updateBase`: the number of complete layers under the beacon.
fn pyramid(host: &dyn ClientHost, level: LevelRef, [x, y, z]: [i32; 3], min_y: i32) -> i32 {
    let mut tiers = 0;
    for step in 1..=4 {
        let ly = y - step;
        if ly < min_y {
            break;
        }
        let complete = (x - step..=x + step).all(|lx| {
            (z - step..=z + step).all(|lz| {
                level
                    .block_state(host, [lx, ly, lz])
                    .is_some_and(|s| host.block_in_tag(s.block(), "minecraft:beacon_base_blocks") == Some(true))
            })
        });
        if !complete {
            break;
        }
        tiers = step;
    }
    tiers
}

/// Whether the beam reaches the sky: nothing above but bedrock stops 15 levels of light.
fn beam(host: &dyn ClientHost, level: LevelRef, [x, y, z]: [i32; 3]) -> bool {
    let top = host
        .client_surface_heights(&[(x, z)], Heightmap::WorldSurface)
        .ok()
        .and_then(|h| h.first().copied().flatten())
        .unwrap_or(y);
    (y + 1..top).all(|by| {
        level.block_state(host, [x, by, z]).is_none_or(|s| {
            host.block_states().light_dampening(s).unwrap_or(0) < 15 || s.block().id(host) == "minecraft:bedrock"
        })
    })
}

/// `beaconRangeOverlayCheckPrimaryEffect`: a primary effect that the pyramid's tiers allow.
fn has_effect(host: &dyn ClientHost, level: LevelRef, pos: [i32; 3], tiers: i32) -> bool {
    const EFFECTS: [&[&str]; 4] = [&["speed", "haste"], &["resistance", "jump_boost"], &["strength"], &["regeneration"]];
    let data = host.block_entity(level, pos).and_then(|be| be.data(host));
    let Some(Tag::String(primary)) = data.as_ref().and_then(|d| d.get(&"primary_effect".into())) else { return false };
    let primary = primary.to_string_lossy();
    let primary = primary.strip_prefix("minecraft:").unwrap_or(&primary);
    EFFECTS.iter().take(tiers as usize).any(|tier| tier.contains(&primary))
}

/// `getTopYOverTerrain`: 4 above the top of the highest chunk section in any covered chunk.
fn top_over_terrain(host: &dyn ClientHost, pos: [i32; 3], range: i32, min_y: i32) -> i32 {
    let (x0, x1) = (((pos[0] - range) >> 4) * 16, ((pos[0] + range) >> 4) * 16 + 15);
    let (z0, z1) = (((pos[2] - range) >> 4) * 16, ((pos[2] + range) >> 4) * 16 + 15);
    let columns: Vec<(i32, i32)> = (x0..=x1).flat_map(|x| (z0..=z1).map(move |z| (x, z))).collect();
    let mut top = 0;
    if let Ok(heights) = host.client_surface_heights(&columns, Heightmap::WorldSurface) {
        for h in heights.into_iter().flatten().filter(|&h| h > min_y) {
            top = top.max(((h - 1) >> 4) * 16 + 15);
        }
    }
    top + 4
}
