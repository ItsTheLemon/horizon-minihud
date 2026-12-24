//! `OverlayRendererStructures`: the boxes of the structure starts and their pieces.

use mod_api::WorldDrawContext;

use crate::malilib::config::ConfigFile;
use crate::malilib::overlay::Overlay;
use crate::options;
use crate::server::{self, Structure};

/// `StructureType.fromStructureId`: the toggle's name.
fn toggle(id: &str) -> &'static str {
    let path = id.strip_prefix("minecraft:").unwrap_or(id);
    match path {
        "ancient_city" => "Ancient City",
        "buried_treasure" => "Buried Treasure",
        "desert_pyramid" => "Desert Pyramid",
        "igloo" => "Igloo",
        "jungle_pyramid" => "Jungle Temple",
        "mansion" => "Mansion",
        "mineshaft" | "mineshaft_mesa" => "Mineshaft",
        "monument" => "Ocean Monument",
        "ocean_ruin_cold" | "ocean_ruin_warm" => "Ocean Ruin",
        "pillager_outpost" => "Pillager Outpost",
        "shipwreck" | "shipwreck_beached" => "Shipwreck",
        "stronghold" => "Stronghold",
        "trial_chambers" => "Trial Chambers",
        "trail_ruins" => "Trail Ruins",
        "swamp_hut" => "Witch Hut",
        "bastion_remnant" => "Bastion Remnant",
        "fortress" => "Nether Fortress",
        "nether_fossil" => "Nether Fossil",
        "end_city" => "End City",
        _ if path.starts_with("abandoned_camp_") => "Abandoned Camp",
        _ if path == "ruined_portal" || path.starts_with("ruined_portal_") => "Ruined Portal",
        _ if path.starts_with("village_") => "Village",
        _ => "Unknown",
    }
}

#[derive(Default)]
pub struct Structures {
    shown: Vec<Structure>,
    settings: Vec<u32>,
    overlay: Overlay,
}

impl Structures {
    pub fn clear(&mut self) {
        self.shown.clear();
        self.overlay.clear();
    }

    pub fn update(&mut self, c: &ConfigFile, pos: [i32; 3], distance: i32) {
        // `getCopyOfStructureDataWithinRange` with `(renderDistance + 4) * 16`.
        let range = (distance + 4) * 16;
        let near = |b: &[i32; 6]| pos[0] >= b[0] - range && pos[0] <= b[3] + range && pos[2] >= b[2] - range && pos[2] <= b[5] + range;
        let on = |name: &str| options::STRUCTURES.iter().find(|o| o.name == name).is_some_and(|o| o.bool(c));
        let found: Vec<Structure> = server::structures().into_iter().filter(|s| on(toggle(&s.name)) && near(&s.main)).collect();
        let flag = |name: &str| options::GENERIC.iter().find(|o| o.name == name).is_some_and(|o| o.bool(c));
        let color = |name: String| options::STRUCTURE_COLORS.iter().find(|o| o.name == name).map_or(0, |o| o.color(c));
        let (through, outlines, white) = (flag("structuresRenderThrough"), flag("structuresRenderOutlines"), flag("structuresRenderOutlinesWhite"));
        let width = options::GENERIC.iter().find(|o| o.name == "defaultLineWidth").map_or(2.0, |o| o.double(c) as f32);
        let mut settings = vec![(pos[0] >> 4) as u32, (pos[1] >> 4) as u32, (pos[2] >> 4) as u32, through as u32, outlines as u32, white as u32, width.to_bits()];
        for s in &found {
            let name = toggle(&s.name);
            settings.extend([color(format!("{name} Main")), color(format!("{name} Components"))]);
        }
        if found == self.shown && settings == self.settings {
            return;
        }
        self.overlay.clear();
        self.overlay.through_walls = through;
        let mut boxes: Vec<([i32; 6], u32)> = Vec::new();
        for s in &found {
            let name = toggle(&s.name);
            boxes.push((s.main, color(format!("{name} Main"))));
            if s.parts.len() > 1 || s.parts.first().is_some_and(|p| *p != s.main) {
                let part = color(format!("{name} Components"));
                boxes.extend(s.parts.iter().map(|p| (*p, part)));
            }
        }
        // A view takes 4096 quads and lines of all mods: the nearest boxes go first.
        boxes.sort_by_key(|(b, _)| {
            (0..3).map(|i| i64::from((b[i] - pos[i]).max(pos[i] - b[i + 3]).max(0)).pow(2)).sum::<i64>()
        });
        for (b, color) in boxes {
            let from = [b[0], b[1], b[2]].map(f64::from);
            let to = [b[3] + 1, b[4] + 1, b[5] + 1].map(f64::from);
            self.overlay.box_sides(from, to, color);
            if outlines {
                self.overlay.box_edges(from, to, if white { 0xFFFF_FFFF } else { color | 0xFF00_0000 }, width);
            }
        }
        (self.shown, self.settings) = (found, settings);
    }

    pub fn draw(&self, out: &mut dyn WorldDrawContext) {
        self.overlay.draw(out);
    }
}
