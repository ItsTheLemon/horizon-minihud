//! What TweakerMore changes here (`tweakermore::link::minihud`), when it is installed.
use mod_api::ClientHost;

macro_rules! asked {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[allow(unused_variables)]
        pub fn $name(host: &dyn ClientHost) -> bool {
            #[cfg(feature = "tweakermore")]
            if mod_api::prelude::LevelsHost::is_loaded(host, "tweakermore") {
                return tweakermore::link::minihud::$name();
            }
            false
        }
    };
}
asked!(
    /// `minihudDisableLightOverlaySpawnCheck`
    simple_spawn_check
);
asked!(
    /// `minihudHideIfChatScreenOpened`
    hide_on_chat
);
asked!(
    /// `mlShulkerBoxPreviewSupportEnderChest`
    ender_chest_preview
);

/// serverDataSyncer: asks the server for this block entity and gives what it told of it.
#[allow(unused_variables)]
pub fn synced_block(host: &dyn ClientHost, pos: [i32; 3]) -> Option<mod_api::Compound> {
    #[cfg(feature = "tweakermore")]
    if mod_api::prelude::LevelsHost::is_loaded(host, "tweakermore") {
        return tweakermore::link::minihud::synced_block(pos);
    }
    None
}
/// serverDataSyncer: the own ender chest on a server.
#[allow(unused_variables)]
pub fn ender_chest(host: &dyn ClientHost) -> Option<Vec<(i32, mod_api::ItemStack)>> {
    #[cfg(feature = "tweakermore")]
    if mod_api::prelude::LevelsHost::is_loaded(host, "tweakermore") {
        return tweakermore::link::minihud::ender_chest(host);
    }
    None
}
