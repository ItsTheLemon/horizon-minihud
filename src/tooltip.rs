//! `RenderHandler.onRenderTooltipLast`: the shulker box and bundle contents above a tooltip.

use mod_api::client::hud_layout::GuiDraw;
use mod_api::{ClientHost, DrawContext, Identifier, ItemStack, Tag};

use crate::flags;
use crate::tools::{component, field, number};

const DYES: [(&str, u32); 17] = [
    // `light_*` first: their names end like the plain colors'.
    ("light_blue", 0x3AB3DA), ("light_gray", 0x9D9D97), ("white", 0xF9FFFE), ("orange", 0xF9801D),
    ("magenta", 0xC74EBD), ("yellow", 0xFED83D), ("lime", 0x80C71F), ("pink", 0xF38BAA), ("gray", 0x474F52),
    ("cyan", 0x169C9C), ("purple", 0x8932B8), ("blue", 0x3C44AA), ("brown", 0x835432), ("green", 0x5E7C16),
    ("red", 0xB02E26), ("black", 0x1D1D21), ("", 0x875F87),
];

/// A shulker box's dye (`setShulkerboxBackgroundTintColor`).
pub(crate) fn dye(name: &str) -> u32 {
    DYES.iter().find(|(n, _)| name.starts_with(n)).map_or(0x875F87, |(_, c)| *c)
}

fn bundle_color(name: &str) -> u32 {
    match name.strip_suffix("_bundle") {
        Some("white") => 0xFFE6E6E6,
        Some("orange") => 0xFFFB9320,
        Some("magenta") => 0xFFCC49B9,
        Some("light_blue") => 0xFF30AFE5,
        Some("yellow") => 0xFFF2C705,
        Some("lime") => 0xFF9BDF39,
        Some("pink") => 0xFFF8A6BD,
        Some("gray") => 0xFF6C7B83,
        Some("light_gray") => 0xFFB1ACA3,
        Some("cyan") => 0xFF14B4B4,
        Some("blue") => 0xFF4573C7,
        Some("brown") => 0xFFD18A59,
        Some("green") => 0xFF77A119,
        Some("red") => 0xFFD2382E,
        Some("black") => 0xFF38364F,
        Some("purple") => 0xFF942ACA,
        _ => 0xFFA6572C,
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Fixed27,
    Fixed54,
    Villager,
    Dispenser,
    Hopper,
    Generic,
    Furnace,
    Brewing,
}

/// Where each stack was drawn, while someone asks.
static STACKS: std::sync::Mutex<Option<Vec<(i32, i32, ItemStack)>>> = std::sync::Mutex::new(None);

pub(crate) fn record_stacks() {
    *STACKS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Vec::new());
}

pub(crate) fn recorded_stacks() -> Vec<(i32, i32, ItemStack)> {
    STACKS.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default()
}

pub(crate) struct Panel<'a> {
    pub(crate) draw: &'a mut dyn DrawContext,
    pub(crate) color: u32,
    pub(crate) texture: &'static str,
}

impl Panel<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn part(&mut self, x: i32, y: i32, u: i32, v: i32, w: i32, h: i32) {
        let path = format!("textures/gui/container/{}.png", self.texture);
        let Ok(id) = Identifier::from_parts("minecraft", &path) else { return };
        let _ = self.draw.gui_paint(&[GuiDraw::Texture {
            id,
            x,
            y,
            w,
            h,
            uv: [u as f32, v as f32],
            src: [w, h],
            tex: [256, 256],
            color: self.color,
        }]);
    }

    /// `renderInventoryBackground`.
    pub(crate) fn background(&mut self, kind: Kind, x: i32, y: i32, per_row: i32, total: i32) {
        match kind {
            Kind::Fixed27 => {
                self.texture = "shulker_box";
                self.part(x, y, 0, 0, 7, 61);
                self.part(x + 7, y, 7, 0, 169, 7);
                self.part(x, y + 61, 0, 159, 169, 7);
                self.part(x + 169, y + 7, 169, 105, 7, 61);
                self.part(x + 7, y + 7, 7, 17, 162, 54);
            }
            Kind::Fixed54 => {
                self.texture = "generic_54";
                self.part(x, y, 0, 0, 7, 115);
                self.part(x + 7, y, 7, 0, 169, 7);
                self.part(x, y + 115, 0, 215, 169, 7);
                self.part(x + 169, y + 7, 169, 107, 7, 115);
                self.part(x + 7, y + 7, 7, 17, 162, 108);
            }
            Kind::Dispenser => {
                self.texture = "dispenser";
                self.part(x, y, 0, 0, 7, 61);
                self.part(x + 7, y, 115, 0, 61, 7);
                self.part(x, y + 61, 0, 159, 61, 7);
                self.part(x + 61, y + 7, 169, 105, 7, 61);
                self.part(x + 7, y + 7, 61, 16, 54, 54);
            }
            Kind::Hopper => {
                self.texture = "hopper";
                self.part(x, y, 0, 0, 7, 25);
                self.part(x + 7, y, 79, 0, 97, 7);
                self.part(x, y + 25, 0, 126, 97, 7);
                self.part(x + 97, y + 7, 169, 108, 7, 25);
                self.part(x + 7, y + 7, 43, 19, 90, 18);
            }
            Kind::Furnace => {
                self.texture = "furnace";
                self.part(x, y, 0, 0, 4, 64);
                self.part(x + 4, y, 84, 0, 92, 4);
                self.part(x, y + 64, 0, 162, 92, 4);
                self.part(x + 92, y + 4, 172, 102, 4, 64);
                self.part(x + 4, y + 4, 52, 13, 88, 60);
            }
            Kind::Brewing => {
                self.texture = "brewing_stand";
                self.part(x, y, 0, 0, 4, 68);
                self.part(x + 4, y, 63, 0, 113, 4);
                self.part(x, y + 68, 0, 162, 113, 4);
                self.part(x + 113, y + 4, 172, 98, 4, 68);
                self.part(x + 4, y + 4, 13, 13, 109, 64);
            }
            Kind::Villager => {
                self.texture = "generic_54";
                self.part(x, y, 0, 0, 7, 79);
                self.part(x + 7, y, 133, 0, 43, 7);
                self.part(x, y + 79, 0, 215, 43, 7);
                self.part(x + 43, y + 7, 169, 143, 7, 79);
                self.part(x + 7, y + 7, 7, 17, 36, 72);
            }
            Kind::Generic => {
                self.texture = "generic_54";
                let rows = (total + per_row - 1) / per_row;
                let (w, h) = (per_row * 18 + 7, rows * 18 + 7);
                self.part(x, y, 0, 0, 7, h);
                self.part(x + 7, y, 176 - w, 0, w, 7);
                self.part(x, y + h, 0, 215, w, 7);
                self.part(x + w, y + 7, 169, 222 - h, 7, h);
                for row in 0..rows {
                    let len = (total - row * per_row).clamp(1, per_row);
                    self.part(x + 7, y + row * 18 + 7, 7, 17, len * 18, 18);
                    if len < per_row {
                        self.part(x + len * 18 + 7, y + row * 18 + 7, 7, 3, (per_row - len) * 18, 9);
                        self.part(x + len * 18 + 7, y + row * 18 + 16, 7, 3, (per_row - len) * 18, 9);
                    }
                }
            }
        }
    }

    /// `renderStackAt`.
    pub(crate) fn stack(&mut self, stack: &ItemStack, x: i32, y: i32) {
        if let Some(seen) = STACKS.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            seen.push((x, y, stack.clone()));
        }
        self.draw.item_stack(stack, [x as f32, y as f32], 16.0);
        if stack.count() > 1 {
            let count = stack.count().to_string();
            let at = [(x + 17) as f32 - self.draw.text_width(&count).round(), (y + 9) as f32];
            self.draw.text(&count, at, 0xFFFF_FFFF, true);
        }
    }
}

/// The `minecraft:container` entries, each at its slot.
fn container_slots(host: &dyn ClientHost, stack: &ItemStack) -> Vec<(i32, ItemStack)> {
    let Some(Tag::List(entries)) = component(host, stack, "minecraft:container") else { return Vec::new() };
    entries
        .iter()
        .filter_map(|entry| {
            let slot = field(entry, "slot").and_then(number)? as i32;
            let Some(Tag::Compound(item)) = field(entry, "item") else { return None };
            Some((slot, ItemStack::from_nbt(host, item)?))
        })
        .collect()
}

pub fn draw(
    host: &dyn ClientHost,
    draw: &mut dyn DrawContext,
    stack: &ItemStack,
    at: (i32, i32),
    screen: (i32, i32),
) {
    let shift = || host.is_key_down("key.keyboard.left.shift") || host.is_key_down("key.keyboard.right.shift");
    let id = stack.item().id(host);
    let name = id.strip_prefix("minecraft:").unwrap_or(&id);

    if name == "filled_map" {
        if flags::bool("mapPreview") && (!flags::bool("mapPreviewRequireShift") || shift()) {
            crate::map::draw(host, draw, stack, at, flags::map_size());
        }
        return;
    }
    let mut slots = container_slots(host, stack);
    let linked = crate::link::ender_chest_preview(host);
    let ender = slots.is_empty() && name == "ender_chest" && (linked || flags::bool("shulkerDisplayEnderChest"));
    let (kind, per_row, total, tint) = if ender {
        if !flags::bool("shulkerBoxPreview") || flags::bool("shulkerDisplayRequireShift") && !shift() {
            return;
        }
        let Some(me) = host.local_player().map(|p| p.uuid()) else { return };
        let here = host.client_session().client_server().is_some_and(|s| s.integrated_local);
        slots = if here { crate::preview::own_ender_chest(me) } else { crate::preview::remote_ender_chest(host, linked) };
        if slots.is_empty() && !linked {
            return;
        }
        (Kind::Fixed27, 9, 27, 0xFFFF_FFFF)
    } else if !slots.is_empty() {
        if !flags::bool("shulkerBoxPreview") || flags::bool("shulkerDisplayRequireShift") && !shift() {
            return;
        }
        let used = slots.iter().map(|s| s.0 + 1).max().unwrap_or(0);
        let shulker = name.ends_with("shulker_box");
        let tint = if shulker && flags::bool("shulkerDisplayBgColor") {
            let dye = DYES.iter().find(|(n, _)| name.starts_with(n)).map_or(0x875F87, |(_, c)| *c);
            0xFF00_0000 | dye
        } else {
            0xFFFF_FFFF
        };
        let (kind, per_row, total) = match name {
            "dispenser" | "dropper" | "crafter" => (Kind::Dispenser, 3, 9),
            "hopper" => (Kind::Hopper, 5, 5),
            _ if used > 27 && used <= 54 => (Kind::Fixed54, 9, 54),
            _ if used > 54 => (Kind::Generic, 9, used),
            _ => (Kind::Fixed27, 9, 27),
        };
        (kind, per_row, total, tint)
    } else {
        if !name.ends_with("bundle")
            || !flags::bool("bundlePreview")
            || flags::bool("bundleDisplayRequireShift") && !shift()
        {
            return;
        }
        slots = stack.contained_stacks(host).into_iter().enumerate().map(|(i, s)| (i as i32, s)).collect();
        if slots.is_empty() {
            return;
        }
        let per_row = flags::int("bundleDisplayRowWidth") as i32;
        let per_row = if per_row == 9 { 9 } else { per_row.clamp(6, 9) };
        let tint = if flags::bool("bundleDisplayBgColor") { bundle_color(name) } else { 0xFFFF_FFFF };
        (Kind::Generic, per_row, slots.len() as i32, tint)
    };

    let (width, height) = match kind {
        Kind::Dispenser => (68, 68),
        Kind::Hopper => (105, 32),
        _ => (per_row * 18 + 14, (total + per_row - 1) / per_row * 18 + 14),
    };
    let x = (at.0 + 8).clamp(0, (screen.0 - width).max(0));
    let y = (at.1 - height - 18).clamp(0, (screen.1 - height - 18).max(0));
    let mut panel = Panel { draw, color: tint, texture: "generic_54" };
    panel.background(kind, x, y, per_row, total);
    for (slot, item) in &slots {
        if (0..total).contains(slot) {
            panel.stack(item, x + 8 + slot % per_row * 18, y + 8 + slot / per_row * 18);
        }
    }
}
