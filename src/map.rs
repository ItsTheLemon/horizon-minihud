//! `RenderUtils.renderMapPreview`: the map of a hovered item above its tooltip.
use std::sync::Mutex;

use mod_api::client::hud_layout::{Blend, GuiDraw, PoseOp};
use mod_api::{ClientHost, DrawContext, HostBlockStates, Identifier, ItemStack, Text};

use crate::tools::{component, number};

/// A decoration with `showOnItemFrame`: sprite, place in map pixels, turn in degrees, name.
#[derive(Clone)]
pub struct Decoration {
    pub sprite: String,
    pub at: [f32; 2],
    pub turn: f32,
    pub name: Option<String>,
}

#[derive(Default)]
struct Held {
    /// The hovered map, and how many ticks ago.
    want: Option<(i32, u32)>,
    /// The map the texture shows, and its pixels.
    shown: Option<(i32, Vec<u8>)>,
    created: bool,
    decorations: Vec<Decoration>,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Held) -> T) -> T {
    f(HELD.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

pub fn wanted() -> Option<i32> {
    with(|h| h.want.map(|w| w.0))
}

pub fn put(decorations: Vec<Decoration>) {
    with(|h| h.decorations = decorations);
}

fn id() -> Option<Identifier> {
    Identifier::from_parts("minihud", "map_preview").ok()
}

/// Keeps the texture at the hovered map's pixels.
pub fn tick(host: &mut dyn ClientHost) {
    let want = with(|h| {
        h.want = h.want.filter(|w| w.1 < 10).map(|w| (w.0, w.1 + 1));
        h.want
    });
    let Some((map, _)) = want else { return };
    let (Some(state), Some(id)) = (host.map_data(map), id()) else { return };
    let (created, same) = with(|h| (h.created, h.shown.as_ref().is_some_and(|s| s.0 == map && s.1 == state.colors)));
    if same {
        return;
    }
    let states = host.block_states();
    let table: Vec<[u8; 4]> = (0..=255).map(|c| states.map_color_rgba(c).unwrap_or([0; 4])).collect();
    let rgba: Vec<u8> = state.colors.iter().flat_map(|c| table[usize::from(*c)]).collect();
    let done = if created { host.update_dynamic_texture(&id, 128, 128, &rgba) } else { host.create_dynamic_texture(&id, 128, 128, &rgba) };
    if matches!(done, Ok(()) | Err(mod_api::DynamicTextureError::NameTaken)) {
        with(|h| {
            h.created = true;
            h.shown = done.is_ok().then_some((map, state.colors));
        });
    }
}

pub fn draw(host: &dyn ClientHost, draw: &mut dyn DrawContext, stack: &ItemStack, at: (i32, i32), size: i32) {
    let map = component(host, stack, "minecraft:map_id").as_ref().and_then(number).map(|n| n as i32);
    let state = map.filter(|m| host.map_data(*m).is_some());
    let (x, y) = (at.0 + 8, at.1 - size - 20);
    let back = if state.is_none() { "map_background" } else { "map_background_checkerboard" };
    let texture = |id: Identifier, x: i32, y: i32, size: i32, tex: i32| GuiDraw::Texture {
        id,
        x,
        y,
        w: size,
        h: size,
        uv: [0.0, 0.0],
        src: [tex, tex],
        tex: [tex, tex],
        color: u32::MAX,
    };
    let Ok(back) = Identifier::from_parts("minecraft", &format!("textures/map/{back}.png")) else { return };
    let mut out = vec![texture(back, x, y, size, 64)];
    if let Some(map) = state {
        with(|h| h.want = Some((map, 0)));
        let (ready, decorations) = with(|h| (h.shown.as_ref().is_some_and(|s| s.0 == map), h.decorations.clone()));
        if let Some(id) = id().filter(|_| ready) {
            let _ = draw.gui_paint(&std::mem::take(&mut out));
            let side = (size - 16) as f32;
            draw.sprite(&id.to_string(), [0.0, 0.0, 128.0, 128.0], [(x + 8) as f32, (y + 8) as f32, side, side], None);
            let scale = side / 128.0;
            out.push(GuiDraw::Push(vec![PoseOp::Translate((x + 8) as f32, (y + 8) as f32), PoseOp::Scale(scale, scale)]));
            for d in decorations {
                // `GuiGraphicsExtractor.map`: an 8 by 8 sprite turned around its place.
                out.push(GuiDraw::Push(vec![
                    PoseOp::Translate(d.at[0], d.at[1]),
                    PoseOp::Rotate(d.turn.to_radians()),
                    PoseOp::Scale(4.0, 4.0),
                    PoseOp::Translate(-0.125, 0.125),
                    PoseOp::Scale(1.0, -1.0),
                ]));
                out.push(GuiDraw::Sprite { sprite: d.sprite.into(), x: -1, y: -1, w: 2, h: 2, region: None, color: u32::MAX, blend: Blend::Textured });
                out.push(GuiDraw::Pop);
                let Some(name) = d.name else { continue };
                let text = Text::literal(name);
                let width = host.text_width(&text).unwrap_or(0) as f32;
                if width > 0.0 {
                    let s = (25.0 / width).clamp(0.0, 6.0 / 9.0);
                    out.push(GuiDraw::Push(vec![PoseOp::Translate(d.at[0] - width * s / 2.0, d.at[1] + 4.0), PoseOp::Scale(s, s)]));
                    out.push(GuiDraw::Fill { x0: -1, y0: -1, x1: width as i32, y1: 9, color: 0x8000_0000 });
                    out.push(GuiDraw::Text { text, x: 0, y: 0, color: u32::MAX, shadow: false });
                    out.push(GuiDraw::Pop);
                }
            }
            out.push(GuiDraw::Pop);
        }
    }
    let _ = draw.gui_paint(&out);
}
