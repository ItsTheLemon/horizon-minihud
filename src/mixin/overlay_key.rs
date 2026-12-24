// Horizon opens its emote wheel on B before any mod hears the key: not when B ends one of the
// mod's hotkeys (malilib's `cancel` setting).
fn minihud_overlay_key(game: &mut Game<'_>, key: KeyCode) -> ::core::ops::ControlFlow<bool> {
    let taken = game.screen == Screen::Playing
        && horizon_client::keybinds::key_name(key).is_some_and(mod_minihud::takes_key);
    if taken { ::core::ops::ControlFlow::Break(false) } else { ::core::ops::ControlFlow::Continue(()) }
}
