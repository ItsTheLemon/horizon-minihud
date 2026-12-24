// What a server tells about its entities and its ticks (`packets.rs`).
fn apply_packet(game: &mut Game<'_>, packet: &C) {
    crate::game::native_entity_data::minihud_entity::packet(game, packet);
}
