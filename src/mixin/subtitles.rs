// `MixinSubtitleOverlay`: the subtitles move clear of the info lines at the bottom right.
fn minihud_subtitles(
    batch: &mut HudBatch,
    atlas: &horizon_client::hud::HudAtlas,
    draws: &Vec<horizon_client::hud_layout::GuiDraw>,
    original: impl FnOnce(&mut HudBatch, &horizon_client::hud::HudAtlas, &Vec<horizon_client::hud_layout::GuiDraw>) -> (),
) {
    let offset = mod_minihud::subtitle_offset();
    let start = batch.vertices.len();
    original(batch, atlas, draws);
    if offset != 0 {
        for v in &mut batch.vertices[start..] {
            v.pos[1] += offset as f32;
        }
    }
}
