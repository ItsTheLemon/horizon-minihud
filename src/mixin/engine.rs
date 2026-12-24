// `InfoLineMemory`, `InfoLineChunkSections` and `InfoLineChunkSectionsFull` read the game itself.
fn mh_engine(game: &mut Game<'_>) {
    static LOG: std::sync::Once = std::sync::Once::new();
    LOG.call_once(|| {
        mod_minihud::connect_log(|level, line| match level {
            1 => log::error!("{line}"),
            2 => log::warn!("{line}"),
            _ => log::info!("{line}"),
        })
    });
    // `sendOpenFileChatMessage`.
    for (before, file, after) in mod_minihud::files::links() {
        use horizon_client::text::{ClickEvent, Style, Text};
        let click = ClickEvent::OpenFile(file.to_string_lossy().into_owned());
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        game.chat_line(Text::literal(&*before).append(Text::styled(&*name, Style { underlined: Some(true), click: Some(click), ..Style::default() })).append(Text::literal(&*after)));
    }
    if let Some(id) = mod_minihud::map::wanted() {
        mod_minihud::map::put(crate::game::maps::minihud_maps::decorations(game, id));
    }
    for state in mod_minihud::rods::asked() {
        use crate::game::api_values::TryIntoEngine;
        let clear = state.try_into_engine(&()).ok().and_then(|s| game.block_state_propagates_skylight_down(s));
        mod_minihud::rods::answer(state, clear == Some(true));
    }
    crate::game::debug_lines::minihud_debug::debug(game);
    crate::game::native_entity_data::minihud_entity::read(game);
    if !mod_minihud::engine::wanted() {
        return;
    }
    let distance = game.settings.render_distance;
    let side = (distance * 2 + 1) as usize;
    let total = side * side * (game.world.layout().height() / 16) as usize;
    let pending = game.streaming.pending();
    mod_minihud::engine::put(mod_minihud::engine::Engine {
        memory: crate::debug_overlay::ProcessMemory::read().map(|m| [m.used, m.allocated, m.max]).or_else(|| {
            let resident = horizon_threads::process_memory::resident_bytes();
            mod_minihud::engine::memory_of(resident, horizon_threads::allocator_commit().0 as u64)
        }),
        sections: game.renderer.as_ref().map(|r| (r.drawn_sections, total, distance as i32, pending as usize)),
        stats: Some(crate::game::debug_lines::minihud_debug::stats(game)),
        end_clock: crate::game::debug_lines::minihud_debug::end_clock(game),
        difficulty: Some(crate::game::debug_lines::minihud_debug::difficulty(game)),
    });
}
