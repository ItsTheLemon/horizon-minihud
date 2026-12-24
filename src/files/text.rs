//! The dialogs: `GuiTextInput`, `GuiConfirmAction` (from the Litematica port).
use mod_api::Text;

use super::kit::*;
use crate::malilib::gfx::Dim;

type Apply = Box<dyn FnMut(&mut Ui, &str) -> bool + Send>;
pub struct TextInput {
    title: String,
    original: String,
    max: usize,
    apply: Apply,
}
impl TextInput {
    pub fn new(title: &str, text: &str, max: usize, apply: impl FnMut(&mut Ui, &str) -> bool + Send + 'static) -> Self {
        Self::titled(tr!(title), text, max, apply)
    }
    pub fn titled(title: String, text: &str, max: usize, apply: impl FnMut(&mut Ui, &str) -> bool + Send + 'static) -> Self {
        Self { title, original: text.chars().take(max).collect(), max, apply: Box::new(apply) }
    }
    fn done(&mut self, ui: &mut Ui, text: &str) {
        if (self.apply)(ui, text) && ui.go.is_none() {
            ui.go = Some(Go::Close(true));
        }
    }
}
impl Logic for TextInput {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        let total = (self.max as i32 * 10).min(240);
        let d = Dim::new(ui.w / 2 - (total + 20) / 2, ui.h / 2 - 80 / 2, total + 20, 80);
        p.dialog = Some(d);
        p.hierarchy = false;
        p.title = self.title.clone();
        let text = self.original.clone();
        let cx = crate::malilib::gfx::Cx { host: ui.host, width: ui.w, height: ui.h };
        p.field(d.x + 12, d.y + 20, total, 20, &text, self.max, FieldKind::Text, |_, _, _| {}).edit.set_focused(&cx, true);
        let mut x = d.x + 10;
        let y = d.y + 50;
        for (k, key) in ["ok", "reset", "cancel"].into_iter().enumerate() {
            let mut b = Button::new(ui, x, y, -1, tr!(&format!("malilib.gui.button.{key}")), move |s: &mut Self, ui, _| match k {
                0 => ui.accept = true,
                1 => {
                    ui.init = true;
                    let _ = s;
                }
                _ => ui.go = Some(Go::Close(true)),
            });
            b.dim.width = b.dim.width.max(40);
            x += p.button(b) + 2;
        }
    }
    fn accept(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        let t = p.fields[0].edit.value();
        self.done(ui, &t);
    }
    fn key(&mut self, ui: &mut Ui, p: &mut Page<Self>, key: &str) -> bool {
        match key {
            "enter" => self.accept(ui, p),
            "escape" => ui.go = Some(Go::Close(true)),
            _ => return false,
        }
        true
    }
}

type Then = Box<dyn FnMut(&mut Ui) + Send>;
/// `GuiConfirmAction`.
pub struct Confirm {
    width: i32,
    title: String,
    message: String,
    lines: Vec<Text>,
    box_of: Dim,
    ok: Then,
}
impl Confirm {
    pub fn new(width: i32, title: &str, message: String, ok: impl FnMut(&mut Ui) + Send + 'static) -> Self {
        Self { width, title: tr!(title), message, lines: vec![], box_of: Dim::new(0, 0, 0, 0), ok: Box::new(ok) }
    }
}
impl Logic for Confirm {
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        self.lines = split(ui.host, &self.message, self.width - 30);
        let h = self.lines.len() as i32 * 10 - 1 + 5 + 50;
        let d = Dim::new(ui.w / 2 - self.width / 2, ui.h / 2 - h / 2, self.width, h);
        self.box_of = d;
        p.dialog = Some(d);
        p.dialog_color = 0xf000_0000;
        p.hierarchy = false;
        p.title = self.title.clone();
        let names = [("ok", GREEN), ("cancel", RED)].map(|(k, c)| format!("{c}{}{RST}", tr!(&format!("malilib.gui.button.{k}"))));
        let w = names.iter().map(|n| ui.width(n) + 10).max().unwrap_or(0);
        for (k, n) in names.into_iter().enumerate() {
            p.button(Button::new(ui, d.x + 10 + (w + 10) * k as i32, d.y + h - 24, w, n, move |s: &mut Self, ui, _| {
                if k == 0 {
                    (s.ok)(ui);
                }
                if ui.go.is_none() {
                    ui.go = Some(Go::Close(true));
                }
            }));
        }
    }
    fn under(&mut self, g: &mut Gfx2) {
        for (i, l) in self.lines.iter().enumerate() {
            g.p.ops.push(mod_api::GuiDraw::Text {
                text: l.clone(),
                x: self.box_of.x + 10,
                y: self.box_of.y + 20 + 10 * i as i32,
                color: 0xffc0_c0c0,
                shadow: false,
            });
        }
    }
}

/// `matchesFilter`: the filter's parts between `|`.
pub fn matches(s: &str, filter: &str) -> bool {
    let s = s.to_lowercase();
    filter.is_empty() || parts(filter).any(|f| s.contains(f))
}
/// Java's `split("\\|")`, without the empty parts at the end.
pub fn parts(filter: &str) -> impl Iterator<Item = &str> {
    let f = filter.trim_end_matches('|');
    f.split('|').filter(move |_| !f.is_empty())
}
