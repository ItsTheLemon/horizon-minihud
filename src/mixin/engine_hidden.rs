// `InfoLineMemory`, `InfoLineChunkSections` and `InfoLineChunkSectionsFull` read the game itself.
fn mh_engine_hidden(game: &mut Game<'_>) {
    // `sendOpenFileChatMessage`.
    for (before, file, after) in mod_minihud::files::links() {
        use horizon_client::text::{ClickEvent, Style, Text};
        let click = ClickEvent::OpenFile(file.to_string_lossy().into_owned());
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        game.chat_line(Text::literal(&*before).append(Text::styled(&*name, Style { underlined: Some(true), click: Some(click), ..Style::default() })).append(Text::literal(&*after)));
    }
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
