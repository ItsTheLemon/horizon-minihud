// The F3 lines' own counts.
use super::*;

pub(in crate::game) fn stats(game: &Game<'_>) -> mod_minihud::engine::Stats {
    let range = game.remote.as_ref().map_or(game.settings.render_distance, |r| r.view_distance);
    let side = (2 * (range.max(2) + 3) + 1) as usize;
    mod_minihud::engine::Stats {
        particles: game.particles.len(),
        drawn: game.rendered_mobs.get() as usize,
        entities: game.debug_entity_count(),
        block_entities: game.renderer.as_ref().map_or(0, |r| r.visible_block_entities(game.settings.chunk_fade).count()),
        storage: side * side,
        chunks: game.world.chunks.len(),
        entity_sections: game.debug_entity_sections(),
    }
}

pub(in crate::game) fn end_clock(game: &Game<'_>) -> Option<i64> {
    mod_minihud::engine::asked().1.then(|| game.named_clock_time(&game.level_clock_name(game.dim)))
}

// `InfoLineDifficulty`: on a server the chunk's inhabited time is 0, which the client is not told.
pub(in crate::game) fn difficulty(game: &Game<'_>) -> f32 {
    let (pos, _) = mod_minihud::engine::asked();
    let clock = end_clock(game).unwrap_or_else(|| game.named_clock_time("minecraft:overworld"));
    let inhabited = game.world.inhabited.get(&(pos[0] >> 4, pos[2] >> 4)).copied().unwrap_or(0);
    let moon = game.moon_brightness_at(&game.world, game.dim, pos.map(f64::from)).unwrap_or(0.0);
    horizon_client::mobs::spawning::LocalDifficulty::new(game.ui.difficulty, clock, inhabited, moon).effective
}

// `DebugInfoUtils.toggleDebugRenderer` and `onUpdateVisibleEntries`; `LavaDebugRenderer`'s scan.
pub(in crate::game) fn debug(game: &mut Game<'_>) {
    use horizon_client::debug_entries::{Category, ENTRIES, Status};
    use mod_minihud::debug as ours;
    for (i, on) in ours::asked() {
        let path = ours::ENTRIES[i].1;
        let always = game.debug_entries.status(path) == Status::AlwaysOn;
        if always == on {
            continue;
        }
        game.debug_entries.set_status(path, if on { Status::AlwaysOn } else { Status::Never });
        if path == "chunk_borders" {
            use horizon_client::text::Text;
            let prefix = Text::translate("debug.prefix", &[]).with_color(0xFF_FF55).bold();
            let key = if on { "debug.chunk_boundaries.on" } else { "debug.chunk_boundaries.off" };
            game.chat_line(Text::literal("").append(prefix).append(Text::literal(" ")).append(Text::translate(key, &[])));
        } else {
            log::warn!("Toggled Vanilla 'minecraft:{path}' Debug Renderer [{on}].");
        }
    }
    let reduced = game.reduced_debug_info();
    let on = |path: &str| game.debug_entries.enabled(path, game.debug, reduced);
    // `isOverlayVisible`: F3 itself, not a renderer that is on.
    let text = game.debug || ENTRIES.iter().any(|e| matches!(e.category, Category::Text) && on(e.path));
    ours::report(ours::ENTRIES.map(|(_, path)| on(path)), text);
    if !ours::wants_lava() {
        return;
    }
    let Some(p) = &game.player else { return };
    let feet = [p.position.x, p.position.y, p.position.z].map(|v| v.floor() as i32);
    let mut lava = Vec::new();
    for x in feet[0] - 10..=feet[0] + 10 {
        for y in feet[1] - 10..=feet[1] + 10 {
            for z in feet[2] - 10..=feet[2] + 10 {
                let f = game.res.facts().get(game.world.block(x, y, z));
                if f.fluid != horizon_client::blocks::Fluid::Lava {
                    continue;
                }
                if let Some((height, _)) = game.fluid_height_of(x, y, z, None) {
                    lava.push(([x, y, z], f64::from(height), f.fluid_level as u8));
                }
            }
        }
    }
    ours::put_lava(lava);
}
