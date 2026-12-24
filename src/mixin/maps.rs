// The decorations of the map a tooltip shows.
use super::*;
pub fn decorations(game: &Game<'_>, id: i32) -> Vec<mod_minihud::map::Decoration> {
    let Some(map) = game.maps.data.get(id) else { return Vec::new() };
    map.decorations
        .iter()
        .filter(|d| shown_on_frame(d.sprite))
        .map(|d| mod_minihud::map::Decoration {
            sprite: d.sprite.to_string(),
            at: [f32::from(d.x) / 2.0 + 64.0, f32::from(d.y) / 2.0 + 64.0],
            turn: f32::from(d.rot) * 360.0 / 16.0,
            name: d.name.as_ref().map(|n| horizon_client::component::name_text(n).plain()),
        })
        .collect()
}
