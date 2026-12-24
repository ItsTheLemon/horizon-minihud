//! `GuiShapeManager` and `GuiShapeEditor`. Import and export: `files/`.
use std::cell::Cell;
use std::collections::HashMap;

use mod_api::{ClientHost, DrawContext, Identifier, Text};

use crate::malilib::config::ConfigFile;
use crate::malilib::gfx::{Cx, Dim, Gfx, KeyEvent, MouseEvent};
use crate::malilib::gui::{ConfigScreen, draw_hover};
use crate::malilib::json::Json;
use crate::malilib::widgets::EditBox;
use crate::shapes::{self, Shapes, KINDS};
use crate::{blocks, options, screen};

const ON: &str = "\u{a7}aON\u{a7}r";
const OFF: &str = "\u{a7}cOFF\u{a7}r";
const WHITE: u32 = 0xffff_ffff;
const SHIFT: u32 = 1;
const CONTROL: u32 = 2;
const ALT: u32 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Manager,
    Editor(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Field {
    Name,
    /// A number, whole with `true`.
    Num(&'static str, bool),
    /// A part of a position or size.
    Vec(&'static str, usize),
    Color,
    ColorLines,
    /// A layer value: `true` for a range's maximum.
    Layer(bool),
}

#[derive(Clone, Copy)]
enum Act {
    Picker(Field),
    Tab(usize),
    Renderer,
    Dropdown,
    DropBar,
    Pick(usize),
    Add,
    Select(usize),
    Configure(usize),
    Enabled(usize),
    Remove(usize),
    Export(usize),
    Import,
    Back,
    Flag(&'static str),
    Quadrants,
    SetHere(&'static str),
    /// `cycleDirection`.
    Direction(&'static str),
    RenderType,
    Side(u32),
    Snap,
    LayerMode,
    LayerAxis,
    LayerHere,
    Nudge(Field),
    Field(Field),
}

enum Look {
    Button(String, bool),
    Label(String),
    Field(Field, String),
    Rect(u32),
    Outline(u32),
    /// A shape's row, lighter under the mouse.
    Entry(u32),
    /// An entry of the drop-down, lighter under the mouse.
    Row(u32),
    /// The drop-down's arrow (up while open).
    Arrow(bool),
    /// `BTN_PLUSMINUS_16`.
    PlusMinus,
    /// `WidgetCheckBox`, its icon.
    Check(bool),
}

struct Item {
    dim: Dim,
    look: Look,
    act: Option<Act>,
    hover: Option<String>,
}

pub struct ShapeScreen {
    pub view: View,
    scroll: usize,
    dropdown: bool,
    kind: Option<usize>,
    fields: HashMap<Field, EditBox>,
    focused: Option<Field>,
    items: Vec<Item>,
    size: (i32, i32),
    /// The editor's title: the shape's name as it was when the editor opened.
    title: Option<String>,
    /// `Select the shape from the dropdown`.
    error: bool,
    /// The config tab a tab button asked for.
    pub goto: Option<usize>,
    pub closed: bool,
    /// `WidgetColorIndicator`: the colour editor over the shape editor, on a copy that is never saved.
    picker: Option<(Field, ConfigScreen, ConfigFile)>,
    /// The open drop-down's first entry, the last possible one, and its search text.
    drop_scroll: usize,
    drop_max: usize,
    search: String,
    /// The import or export screen over the manager.
    pub files: crate::files::Stack,
}

fn text(shape: &Json, key: &str) -> String {
    match shape.get(key) {
        Some(Json::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

fn number(v: Option<&Json>) -> f64 {
    match v {
        Some(Json::Num(n)) => n.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn flag(shape: &Json, key: &str) -> bool {
    matches!(shape.get(key), Some(Json::Bool(true)))
}

/// What a position's fields show: `getEffectiveCenter`, `getStartPos`, `getCenter` and so on.
fn vector(shape: &Json, key: &str) -> [f64; 3] {
    if key == "origin" {
        return ORIGIN.map(|k| number(shape.get(k)));
    }
    let v = blocks::vec3(shape, key).unwrap_or(if key == "grid_size" { [16.0; 3] } else { [0.0; 3] });
    if matches!(key, "center" | "start" | "end") && shape.get("snap").is_some() { blocks::snapped(shape, v) } else { v }
}

fn set_vector(shape: &mut Json, key: &str, at: [f64; 3]) {
    match key {
        "origin" => {
            for (k, v) in ORIGIN.into_iter().zip(at) {
                shape.set(k, Json::Num((v.floor() as i64).to_string()));
            }
        }
        "grid_size" => blocks::set_vec3(shape, key, at.map(|v| v.clamp(0.5, 1024.0))),
        "grid_start_offset" | "grid_end_offset" => blocks::set_vec3(shape, key, at.map(|v| v.clamp(0.0, 1024.0))),
        _ => blocks::set_vec3(shape, key, at),
    }
    dimensions(shape);
}

/// `ShapeCenteredBox.setBoxFromDimension`.
fn dimensions(shape: &mut Json) {
    if text(shape, "type") == "centered_box" {
        let c = blocks::vec3(shape, "center").unwrap_or_default();
        let half = ["width", "height", "depth"].map(|k| number(shape.get(k)) / 2.0);
        blocks::set_vec3(shape, "corner1", [0, 1, 2].map(|i| c[i] - half[i]));
        blocks::set_vec3(shape, "corner2", [0, 1, 2].map(|i| c[i] + half[i]));
    }
}

const ORIGIN: [&str; 3] = ["origin_x", "origin_y", "origin_z"];

/// The setters' limits; `None` leaves the old value.
fn limit(shape: &Json, key: &str, v: f64) -> Option<f64> {
    let tapered = shapes::tapered(&text(shape, "type"));
    let within = |max: f64| (0.0..=max).contains(&v).then_some(v);
    match key {
        "radius" | "bottom_radius" | "top_radius" => within(1024.0),
        "height" if tapered => within(384.0),
        "height" if shape.get("width").is_none() => Some(v.clamp(1.0, 8192.0)),
        "radius_y" | "radius_z" => Some(v.clamp(0.0, 1024.0)),
        "margin" => Some(v),
        _ => Some(v.max(0.0)),
    }
}

fn layer_mode(shape: &Json) -> String {
    shape.get("layers").map_or_else(String::new, |l| text(l, "mode")).to_lowercase()
}

fn layer_key(mode: &str, max: bool) -> &'static str {
    match mode {
        "single_layer" => "layer_single",
        "all_above" => "layer_above",
        "all_below" => "layer_below",
        _ if max => "layer_range_max",
        _ => "layer_range_min",
    }
}

/// Any colour option: the colour editor edits options.
static PICKED: &crate::malilib::options::Opt = &options::COLORS[0];

/// `StringUtils.getColor`: `#` or `0x` and up to eight hex digits, a decimal number, or else 0.
fn parse_color(text: &str) -> i32 {
    match text.strip_prefix('#').or_else(|| text.strip_prefix("0x")) {
        Some(hex) if (1..=8).contains(&hex.len()) && hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
            u32::from_str_radix(hex, 16).unwrap_or(0) as i32
        }
        _ => text.parse().unwrap_or(0),
    }
}

/// `GuiTextFieldInteger.onTextChanged` and `GuiTextFieldDouble.onTextChanged`: the tooltip of a
/// field whose text doesn't fit.
fn complaint(field: Field, text: &str) -> Option<String> {
    let whole = match field {
        Field::Num(_, whole) => whole,
        Field::Vec(..) => false,
        Field::Layer(_) => true,
        _ => return None,
    };
    if whole {
        return text.parse::<i32>().is_err().then(|| "\u{a7}cInvalid (Integer)\u{a7}r".into());
    }
    let Ok(v) = text.trim().parse::<f64>() else { return Some("\u{a7}cInvalid (Double)\u{a7}r".into()) };
    let valid = "\n\u{a7}6This is valid; but it will not display correctly in all places.\u{a7}r";
    if text.contains(['e', 'E']) {
        return Some(format!("\u{a7}cValue contains scientific notation.\u{a7}r{valid}"));
    }
    let decimals = format!("{v:?}").split_once('.').map_or(0, |(_, d)| d.len());
    (decimals > 2).then(|| format!("\u{a7}cValue contains [\u{a7}b{decimals}\u{a7}c] decimal places.\u{a7}r{valid}"))
}

fn value(shape: &Json, field: Field) -> String {
    match field {
        Field::Name => text(shape, "display_name"),
        Field::Vec(key, i) => format!("{:.2}", vector(shape, key)[i]),
        Field::Num(key, true) => format!("{}", number(shape.get(key)) as i64),
        Field::Num(key, _) => format!("{:?}", number(shape.get(key))),
        Field::Color => format!("#{:08X}", number(shape.get("color")) as i64 as u32),
        Field::ColorLines => format!("#{:08X}", number(shape.get("color_lines")) as i64 as u32),
        Field::Layer(max) => {
            let key = layer_key(&layer_mode(shape), max);
            format!("{}", number(shape.get("layers").and_then(|l| l.get(key))) as i64)
        }
    }
}

fn set_value(shape: &mut Json, field: Field, value: &str) {
    let double = || value.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    match field {
        Field::Name => shape.set("display_name", Json::Str(value.to_string())),
        // `BlockPosEditor` takes whole numbers only, though its fields show two decimals.
        Field::Vec("origin", i) => {
            if let Ok(v) = value.parse::<i32>() {
                shape.set(ORIGIN[i], Json::Num(v.to_string()));
            }
        }
        Field::Vec(key, i) => {
            if let Some(v) = double() {
                let mut c = vector(shape, key);
                c[i] = v;
                set_vector(shape, key, c);
            }
        }
        Field::Num(key, whole) => {
            let typed = if whole { value.parse::<i32>().ok().map(f64::from) } else { double() };
            if let Some(v) = typed.and_then(|v| limit(shape, key, v)) {
                shape.set(key, Json::Num(if whole { format!("{}", v as i64) } else { format!("{v:?}") }));
                dimensions(shape);
            }
        }
        Field::Color | Field::ColorLines => {
            shape.set(if field == Field::Color { "color" } else { "color_lines" }, Json::Num(parse_color(value).to_string()));
        }
        Field::Layer(max) => {
            if let Ok(v) = value.parse::<i32>() {
                let key = layer_key(&layer_mode(shape), max);
                shape.child("layers").set(key, Json::Num(v.to_string()));
            }
        }
    }
}

fn camera(host: &dyn ClientHost) -> Option<[f64; 3]> {
    host.camera_entity().and_then(|e| e.position(host))
}

impl ShapeScreen {
    pub fn new(view: View) -> Self {
        Self {
            view,
            scroll: 0,
            dropdown: false,
            kind: None,
            fields: HashMap::new(),
            focused: None,
            items: Vec::new(),
            size: (0, 0),
            title: None,
            error: false,
            goto: None,
            closed: false,
            picker: None,
            drop_scroll: 0,
            drop_max: 0,
            search: String::new(),
            files: crate::files::Stack::default(),
        }
    }

    pub fn picking(&self) -> bool {
        self.picker.is_some()
    }

    /// Runs `f` on the open colour editor, then takes its colour over into the shape.
    pub fn on_picker(&mut self, shapes: &mut Shapes, f: impl FnOnce(&mut ConfigScreen, &mut ConfigFile)) -> bool {
        let Some((field, mut editor, mut c)) = self.picker.take() else { return false };
        f(&mut editor, &mut c);
        if let View::Editor(index) = self.view {
            let argb = PICKED.color(&c);
            shapes.edit(index, |s| set_value(s, field, &format!("#{argb:08X}")));
        }
        self.fields.remove(&field);
        if editor.editing() {
            self.picker = Some((field, editor, c));
        }
        true
    }

    fn open(&mut self, view: View) {
        self.view = view;
        self.fields.clear();
        self.focused = None;
        self.dropdown = false;
        self.error = false;
        self.title = None;
    }

    fn push(&mut self, x: i32, y: i32, w: i32, h: i32, look: Look, act: Option<Act>) {
        self.items.push(Item { dim: Dim::new(x, y, w, h), look, act, hover: None });
    }

    fn label(&mut self, x: i32, y: i32, h: i32, text: &str) {
        self.push(x, y + (h - 8) / 2, 0, 0, Look::Label(text.to_string()), None);
    }

    /// A button as wide as its text; returns its width.
    fn button(&mut self, cx: &Cx, x: i32, y: i32, text: &str, act: Act) -> i32 {
        let w = cx.str_width(text) + 10;
        self.push(x, y, w, 20, Look::Button(text.to_string(), true), Some(act));
        w
    }

    fn field(&mut self, shape: &Json, field: Field, x: i32, y: i32, w: i32, h: i32) {
        self.push(x, y, w, h, Look::Field(field, value(shape, field)), Some(Act::Field(field)));
    }

    fn plus_minus(&mut self, x: i32, y: i32, field: Field) {
        self.items.push(Item {
            dim: Dim::new(x, y, 16, 16),
            look: Look::PlusMinus,
            act: Some(Act::Nudge(field)),
            hover: Some("Left click to increase\nRight click to decrease\nShift and/or Alt to increase the step size".into()),
        });
    }

    fn build(&mut self, cx: &Cx, shapes: &Shapes, c: &ConfigFile) {
        self.items.clear();
        match self.view {
            View::Manager => self.build_manager(cx, shapes, c),
            View::Editor(index) => match shapes.list.get(index) {
                Some(shape) => self.build_editor(cx, shapes, index, shape),
                None => self.open(View::Manager),
            },
        }
    }

    fn build_manager(&mut self, cx: &Cx, shapes: &Shapes, c: &ConfigFile) {
        let (width, height) = self.size;
        self.label(20, 10, 9, "Shape Manager");
        let (mut x, mut y, mut rows) = (10, 26, 1);
        let tabs = screen::TABS.iter().enumerate().map(|(i, &n)| (Some(i), n)).chain([(None, "Shapes")]);
        for (tab, name) in tabs {
            let w = cx.str_width(name) + 10;
            if x >= width - w - 10 {
                (x, y, rows) = (10, y + 22, rows + 1);
            }
            self.push(x, y, w, 20, Look::Button(name.into(), tab.is_some()), tab.map(Act::Tab));
            x += w + 2;
        }
        let add = cx.str_width("Add shape") + 10;
        let import = cx.str_width("Import") + 10;
        if rows < 2 || width - 10 - x < import + add + 160 + 8 {
            y += 22;
        }
        let list_y = y + 20;
        let renderer = options::RENDERERS.iter().find(|o| o.name == "shapeRenderer").is_some_and(|o| o.bool(c));
        self.button(cx, 10, y + 1, &format!("Shape Renderer: {}", if renderer { ON } else { OFF }), Act::Renderer);
        self.button(cx, width - 10 - import, y, "Import", Act::Import);
        let add_x = width - 10 - import - 4 - add;
        self.button(cx, add_x, y, "Add shape", Act::Add);
        let drop_x = add_x - 160 - 4;
        // The list: rows 22 high, from the newest scroll position.
        let entry_w = width - 20 - 14;
        let visible = (((height - list_y - 6 - 8) / 22).max(1)) as usize;
        self.scroll = self.scroll.min(shapes.list.len().saturating_sub(visible));
        for (row, (i, shape)) in shapes.list.iter().enumerate().skip(self.scroll).take(visible).enumerate() {
            let (x, y) = (12, list_y + 4 + row as i32 * 22);
            let selected = shapes.selected == Some(i);
            let back = if selected { 0x70FF_FFFF } else if i % 2 == 1 { 0x20FF_FFFF } else { 0x50FF_FFFF };
            self.push(x, y, entry_w, 22, Look::Entry(back), None);
            let entry = self.items.len();
            self.push(x, y, 0, 22, Look::Rect(0), Some(Act::Select(i)));
            self.items[entry].hover = Some(hover_lines(shape));
            if selected {
                self.push(x, y, entry_w, 22, Look::Outline(0xffe0_e0e0), None);
            }
            self.label(x + 4, y + 7, 8, &text(shape, "display_name"));
            let mut right = x + entry_w - 2;
            let enabled = format!("Enabled: {}", if flag(shape, "enabled") { ON } else { OFF });
            for (name, act, gap) in [("Remove", Act::Remove(i), 1), ("Export", Act::Export(i), 1), (enabled.as_str(), Act::Enabled(i), 2), ("Configure", Act::Configure(i), 1)] {
                let w = cx.str_width(name) + 10;
                right -= w;
                self.button(cx, right, y + 1, name, act);
                right -= gap;
            }
            // `buttonsStartX`: selecting and the hover text end where the buttons begin.
            self.items[entry].dim = Dim::new(x, y, right - x, 22);
        }
        // The drop-down is drawn over the list.
        let shown = self.kind.map_or("-", |k| KINDS[k].1);
        // `WidgetDropDownList`, 160x18 with at most ten entries shown.
        let y = y + 1;
        self.push(drop_x + 1, y, 158, 17, Look::Rect(0xff10_1010), None);
        self.push(drop_x, y - 1, 160, 19, Look::Outline(0xffc0_c0c0), None);
        self.push(drop_x, y, 160, 18, Look::Arrow(self.dropdown), Some(Act::Dropdown));
        self.push(drop_x + 4, y + 5, 0, 0, Look::Label(shown.to_string()), None);
        if self.dropdown {
            let shown = 10.min((height - y) / 18).max(1) as usize;
            let list: Vec<usize> = (0..KINDS.len()).filter(|&k| KINDS[k].1.to_lowercase().contains(&self.search)).collect();
            self.drop_max = list.len().saturating_sub(shown);
            self.drop_scroll = self.drop_scroll.min(self.drop_max);
            if !self.search.is_empty() {
                self.push(drop_x + 1, y - 18, 158, 16, Look::Rect(0xff00_0000), None);
                self.push(drop_x + 1, y - 18, 158, 16, Look::Outline(0xffa0_a0a0), None);
                self.push(drop_x + 5, y - 14, 0, 0, Look::Label(format!("{}_", self.search)), None);
            }
            let rows = list.len().min(shown);
            let bar = rows as i32 * 18;
            self.push(drop_x + 1, y + 18, 158, bar + 1, Look::Rect(0xff10_1010), None);
            self.push(drop_x, y + 17, 160, bar + 3, Look::Outline(0xffe0_e0e0), None);
            for (row, &k) in list.iter().skip(self.drop_scroll).take(rows).enumerate() {
                let y = y + 19 + row as i32 * 18;
                let back = if (row + self.drop_scroll) % 2 == 1 { 0x20ff_ffff } else { 0x30ff_ffff };
                self.push(drop_x, y, 150, 18, Look::Row(back), Some(Act::Pick(k)));
                self.push(drop_x + 4, y + 5, 0, 0, Look::Label(KINDS[k].1.to_string()), None);
            }
            if rows > 0 {
                self.push(drop_x + 149, y + 19, 10, bar, Look::Rect(0x44ff_ffff), Some(Act::DropBar));
                let inner = bar - 2;
                let handle = (inner * bar / (list.len() as i32 * 18).max(bar)).max(1);
                let at = (inner - handle) * self.drop_scroll as i32 / self.drop_max.max(1) as i32;
                self.push(drop_x + 150, y + 20 + at, 8, handle, Look::Rect(0xffff_ffff), None);
            }
        }
        if self.error {
            self.label(20, height - 16, 8, "\u{a7}cSelect the shape from the dropdown");
        }
    }

    fn build_editor(&mut self, cx: &Cx, shapes: &Shapes, index: usize, shape: &Json) {
        let (width, height) = self.size;
        let kind = text(shape, "type");
        let known = KINDS.iter().find(|k| k.0 == kind);
        let title = self.title.get_or_insert_with(|| format!("Shape Editor ({})", text(shape, "display_name"))).clone();
        self.label(20, 8, 9, &title);
        self.button(cx, 10, height - 24, "Shapes", Act::Back);
        self.label(10, 20, 14, "Display name:");
        self.field(shape, Field::Name, 10, 32, 240, 17);
        let toggle = |v: bool| if v { ON } else { OFF };
        if known.is_some() {
            let below = self.build_type(cx, shapes, index, shape, &kind);
            let swatch = |s: &mut Self, x: i32, y: i32, key: &str| {
                let color = number(shape.get(key)) as i64 as u32;
                s.push(x, y, 19, 19, Look::Rect(WHITE), None);
                s.push(x + 1, y + 1, 17, 17, Look::Rect(0xff00_0000), None);
                let field = if key == "color" { Field::Color } else { Field::ColorLines };
                s.push(x + 2, y + 2, 15, 15, Look::Rect(color), None);
                s.push(x, y, 19, 19, Look::Rect(0), Some(Act::Picker(field)));
            };
            let ([color_x, color_y], layer_x) = below;
            self.label(color_x, color_y, 14, "Color:");
            self.field(shape, Field::Color, color_x, color_y + 12, 70, 17);
            swatch(self, color_x + 74, color_y + 11, "color");
            if let Some(layer_x) = layer_x {
                self.layer_controls(cx, shape, layer_x, color_y + 11);
            }
            self.label(width - 98, height - 60, 14, "Lines Color:");
            self.field(shape, Field::ColorLines, width - 98, height - 48, 70, 17);
            swatch(self, width - 24, height - 49, "color_lines");
        }
        self.button(cx, width - 224, height - 48, &format!("Render Center: {}", toggle(flag(shape, "render_center_box"))), Act::Flag("render_center_box"));
        self.button(cx, width - 224, height - 24, &format!("Render Through: {}", toggle(flag(shape, "render_through"))), Act::Flag("render_through"));
        self.button(cx, width - 104, height - 24, &format!("Render Lines: {}", toggle(flag(shape, "render_lines"))), Act::Flag("render_lines"));
    }

    /// `GuiUtils.createVec3dInputsVertical`.
    fn vector_fields(&mut self, cx: &Cx, shape: &Json, key: &'static str, x: i32, y: i32, w: i32) {
        let label = ["X:", "Y:", "Z:"].map(|l| cx.str_width(l)).into_iter().max().unwrap_or(8) + 4;
        for (i, name) in ["X:", "Y:", "Z:"].into_iter().enumerate() {
            let y = y + 17 * i as i32;
            self.label(x, y, 16, name);
            self.field(shape, Field::Vec(key, i), x + label, y + 1, w, 14);
            self.plus_minus(x + label + w + 4, y, Field::Vec(key, i));
        }
    }

    /// `createShapeEditorElementDoubleField` and `createShapeEditorElementIntField`.
    fn number_field(&mut self, shape: &Json, field: Field, x: i32, y: i32, name: &str, button: bool) {
        self.label(x + 12, y, 12, name);
        self.field(shape, field, x + 12, y + 11, 40, 14);
        if button {
            self.plus_minus(x + 54, y + 10, field);
        }
    }

    fn direction_button(&mut self, shape: &Json, x: i32, y: i32, name: &str, key: &'static str) {
        self.label(x, y, 12, name);
        let value = ["Down", "Up", "North", "South", "West", "East"][blocks::direction(&text(shape, key))];
        self.push(x, y + 10, 50, 20, Look::Button(value.into(), true), Some(Act::Direction(key)));
    }

    fn snap_and_combine(&mut self, cx: &Cx, shape: &Json, x: i32, y: i32) {
        let x = x + self.button(cx, x, y, &format!("Block snap: {}", snap_name(shape)), Act::Snap) + 4;
        let combine = if flag(shape, "combine_quads") { ON } else { OFF };
        self.button(cx, x, y, &format!("Combine Quads: {combine}"), Act::Flag("combine_quads"));
    }

    /// `createShapeEditorElements` below the name: where the colour goes, and the x of the
    /// layer controls.
    fn build_type(&mut self, cx: &Cx, shapes: &Shapes, index: usize, shape: &Json, kind: &str) -> ([i32; 2], Option<i32>) {
        let (x, y) = (10, 52);
        let toggle = |v: bool| if v { ON } else { OFF };
        if matches!(kind, "box" | "centered_box") {
            let y = y + 4;
            if kind == "box" {
                for (name, key, y) in [("Corner 1", "corner1", y), ("Corner 2", "corner2", y + 82)] {
                    self.label(x, y, 14, name);
                    self.vector_fields(cx, shape, key, x, y + 12, 120);
                    self.push(x + 12, y + 62, cx.str_width("Set Here") + 10, 14, Look::Label("Set Here".into()), Some(Act::SetHere(key)));
                }
            } else {
                for (name, key, y) in [("Height:", "height", y), ("Width:", "width", y + 28), ("Depth:", "depth", y + 56)] {
                    self.number_field(shape, Field::Num(key, false), x, y, name, true);
                }
                self.label(x + 12, y + 84, 12, "Center:");
                self.vector_fields(cx, shape, "center", x, y + 96, 120);
                self.push(x + 12, y + 146, cx.str_width("Set Here") + 10, 14, Look::Label("Set Here".into()), Some(Act::SetHere("center")));
            }
            let mask = shape.get("enabled_sides").map_or(0x3f, |v| number(Some(v)) as u32);
            for (i, name) in ["Down", "Up", "North", "South", "West", "East"].into_iter().enumerate() {
                let at = y + 11 * i as i32;
                self.items.push(Item {
                    dim: Dim::new(x + 250, at, 18 + cx.str_width(name), 11),
                    look: Look::Check(mask & (1 << i) != 0),
                    act: Some(Act::Side(1 << i)),
                    hover: Some(format!("\u{a7}7Render the {} side of the box", name.to_lowercase())),
                });
                self.label(x + 268, at + 2, 11, name);
            }
            let grid = !matches!(shape.get("grid_enabled"), Some(Json::Bool(false)));
            if grid {
                for (name, key, x, y) in [
                    ("Grid Size", "grid_size", x + 160, y),
                    ("Grid Start Offset", "grid_start_offset", x + 160, y + 70),
                    ("Grid End Offset", "grid_end_offset", x + 260, y + 70),
                ] {
                    self.label(x, y, 14, name);
                    self.vector_fields(cx, shape, key, x, y + 12, 50);
                }
            }
            self.button(cx, x + 160, y + 144, &format!("Grid Enabled: {}", toggle(grid)), Act::Flag("grid_enabled"));
            return ([x + 12, y + 160], None);
        }
        if kind == "block_line" {
            let y = y + 4;
            for (name, key, x) in [("Min", "start", x), ("Max", "end", x + 160)] {
                self.label(x, y, 14, name);
                self.vector_fields(cx, shape, key, x, y + 14, 120);
                self.button(cx, x + 11, y + 68, "Set Here", Act::SetHere(key));
            }
            self.snap_and_combine(cx, shape, x + 11, y + 92);
            return ([x + 12, y + 116], Some(x + 115));
        }
        if shapes::tapered(kind) {
            let y = y + 4;
            self.label(x, y, 14, "Center:");
            self.vector_fields(cx, shape, "origin", x, y + 14, 120);
            self.button(cx, x + 11, y + 68, "Set Here", Act::SetHere("origin"));
            self.number_field(shape, Field::Num("top_radius", true), x + 160, y + 5, "Top Radius:", true);
            self.number_field(shape, Field::Num("bottom_radius", true), x + 160, y + 39, "Bottom Radius:", true);
            self.number_field(shape, Field::Num("height", true), x + 240, y + 5, "Height:", true);
            self.direction_button(shape, x + 252, y + 39, "Direction:", "direction");
            return ([x, y + 92], Some(x + 115));
        }
        // `createShapeEditorElementsSphereBase`.
        self.label(x, y, 14, "Center:");
        let fixed = shapes::spawn_kind(kind) && kind != "adjustable_spawn_sphere";
        let (key, name) = if fixed { ("margin", "Margin:") } else { ("radius", "Radius:") };
        self.number_field(shape, Field::Num(key, false), x + 150, y + 2, name, !fixed);
        self.vector_fields(cx, shape, "center", x, y + 12, 120);
        let set = self.button(cx, x + 11, y + 72, "Set Here", Act::SetHere("center"));
        self.snap_and_combine(cx, shape, x + 11 + set + 4, y + 72);
        if shapes::spawn_kind(kind) {
            let name = format!("Use Corner Quadrants: {}", toggle(shapes.quadrants.get(index).copied().unwrap_or(false)));
            self.items.push(Item {
                dim: Dim::new(x + 160, y + 30, cx.str_width(&name) + 10, 20),
                look: Look::Button(name, true),
                act: Some(Act::Quadrants),
                hover: Some("\u{a7}7Corner Quadrants uses basically 4 separate spheres at the corners\n\u{a7}7of the rectangle area defined by the center and the margin distance.".into()),
            });
        } else {
            match kind {
                "circle" | "square" | "rhombus" => {
                    self.number_field(shape, Field::Num("height", true), x + 150, y + 36, "Height:", true);
                    self.direction_button(shape, x + 230, y + 36, "Axis:", "main_axis");
                }
                "ellipsoid_spawn" => {
                    self.number_field(shape, Field::Num("radius_y", false), x + 150, y + 36, "Radius Y:", true);
                    self.number_field(shape, Field::Num("radius_z", false), x + 220, y + 36, "Radius Z:", true);
                }
                "clipped_spawn_sphere_y" => {
                    self.number_field(shape, Field::Num("top_trim", false), x + 150, y + 36, "Clip Top:", true);
                    self.number_field(shape, Field::Num("bottom_trim", false), x + 220, y + 36, "Clip Bottom:", true);
                }
                _ => {}
            }
            self.label(x + 230, y + 2, 12, "Render Type:");
            self.button(cx, x + 230, y + 12, render_type(shape).1, Act::RenderType);
        }
        ([x + 11, y + 96], Some(146))
    }

    fn layer_controls(&mut self, cx: &Cx, shape: &Json, x: i32, y: i32) {
        // `createLayerEditControls`.
        let mode = layer_mode(shape);
        let mode_name = match mode.as_str() {
            "single_layer" => "Single Layer",
            "layer_range" => "Layer Range",
            "all_below" => "All below",
            "all_above" => "All above",
            _ => "All",
        };
        let w = self.button(cx, x, y, &format!("Layers: {mode_name}"), Act::LayerMode);
        if mode_name != "All" {
            let axis = shape.get("layers").map_or_else(String::new, |l| text(l, "axis")).to_uppercase();
            self.button(cx, x + w + 2, y, &format!("Axis: {axis}"), Act::LayerAxis);
            let labels: &[(&str, bool)] =
                if mode == "layer_range" { &[("Max layer:", true), ("Min layer:", false)] } else { &[("Layer:", false)] };
            let left = 10 + labels.iter().map(|l| cx.str_width(l.0)).max().unwrap_or(0) + 10;
            let mut y = y + 26;
            for &(name, max) in labels {
                self.label(10, y, 20, name);
                self.field(shape, Field::Layer(max), left, y, 60, 20);
                self.plus_minus(left + 63, y + 2, Field::Layer(max));
                y += 23;
            }
            self.button(cx, left - 1, y, "Set Here", Act::LayerHere);
        }
    }

    pub fn render(&mut self, host: &dyn ClientHost, draw: &mut dyn DrawContext, mouse: [f32; 2], shapes: &Shapes, c: &ConfigFile) {
        let [w, h] = draw.size();
        self.size = (w as i32, h as i32);
        let cx = Cx { host, width: self.size.0, height: self.size.1 };
        self.build(&cx, shapes, c);
        let (tooltip, hover, lines) = (Cell::new(None), Cell::new(None), Cell::new(None));
        let mut g = Gfx {
            cx: &cx,
            draw,
            mouse_x: mouse[0] as i32,
            mouse_y: mouse[1] as i32,
            a: 0.0,
            tooltip: &tooltip,
            hover: &hover,
            lines: &lines,
            list: (0, self.size.1),
        };
        let (mx, my) = (f64::from(mouse[0]), f64::from(mouse[1]));
        g.fill(0, 0, self.size.0, self.size.1, 0xb000_0000);
        // The topmost item under the mouse gives the tooltip.
        let top = self.items.iter().rposition(|i| i.act.is_some() && i.dim.contains(mx, my));
        for (n, item) in self.items.iter().enumerate() {
            let d = item.dim;
            let over = top == Some(n);
            match &item.look {
                Look::Rect(color) => g.fill(d.x, d.y, d.x_limit(), d.y_limit(), *color),
                Look::Outline(color) => g.outline(d.x, d.y, d.width, d.height, *color),
                Look::Label(text) => g.text(&Text::literal(text.clone()), d.x, d.y, WHITE),
                Look::Button(text, enabled) => {
                    let sprite = if !enabled { "widget/button_disabled" } else if over { "widget/button_highlighted" } else { "widget/button" };
                    g.blit_sprite(sprite, d.x, d.y, d.width, d.height);
                    let color = if !enabled { 0xffa0_a0a0 } else if over { WHITE } else { 0xffe0_e0e0 };
                    let text = Text::literal(text.clone());
                    let tw = cx.width(&text);
                    g.text_shadow(&text, d.x + (d.width - tw) / 2, d.y + (d.height - 8) / 2, color, true);
                }
                Look::Field(field, value) => {
                    let focused = self.focused == Some(*field);
                    let f = self.fields.entry(*field).or_insert_with(|| EditBox::new(value, d.width, d.height));
                    f.dim = d;
                    if !focused && f.value() != *value {
                        f.set_value(value);
                        f.move_to_start();
                    }
                    f.render(&mut g, None);
                }
                Look::Check(on) => {
                    if let Ok(id) = Identifier::from_parts("minihud_malilib", "textures/gui/gui_widgets.png") {
                        // `MaLiLibIcons.PLUS` and `MINUS`.
                        g.region(&id, Dim::new(d.x, d.y, 15, 15), [108, if *on { 30 } else { 45 }], [256, 256]);
                    }
                }
                Look::Entry(color) => g.fill(d.x, d.y, d.x_limit(), d.y_limit(), if d.contains(mx, my) { 0x70ff_ffff } else { *color }),
                Look::Row(color) => g.fill(d.x, d.y, d.x_limit(), d.y_limit(), if over { 0x60ff_ffff } else { *color }),
                Look::Arrow(up) => {
                    if let Ok(id) = Identifier::from_parts("minihud_malilib", "textures/gui/gui_widgets.png") {
                        g.region(&id, Dim::new(d.x_limit() - 16, d.y + 2, 15, 15), [123, if *up { 0 } else { 15 }], [256, 256]);
                    }
                }
                Look::PlusMinus => {
                    if let Ok(id) = Identifier::from_parts("minihud_malilib", "textures/gui/gui_widgets.png") {
                        g.region(&id, d, [153 + if over { 32 } else { 16 }, 32], [256, 256]);
                    }
                }
            }
        }
        // `Tooltip.create`, 170 wide.
        if let Some(Look::Field(field, _)) = top.map(|n| &self.items[n].look)
            && let Some(text) = self.fields.get(field).and_then(|f| complaint(*field, &f.value()))
        {
            let lines: Vec<Text> = text.split('\n').flat_map(|l| cx.split(&Text::literal(l.to_string()), 170)).collect();
            let _ = g.draw.gui_tooltip(&lines, mouse);
        }
        if let Some(text) = top.and_then(|n| self.items[n].hover.clone()) {
            draw_hover(&mut g, &text, mouse[0] as i32, mouse[1] as i32);
        }
    }

    pub fn mouse_clicked(&mut self, host: &dyn ClientHost, shapes: &mut Shapes, c: &mut ConfigFile, e: &MouseEvent) {
        let cx = Cx { host, width: self.size.0, height: self.size.1 };
        let hit = self.items.iter().rev().find(|i| i.act.is_some() && i.dim.contains(e.x, e.y)).and_then(|i| i.act);
        let clicked_field = match hit {
            Some(Act::Field(f)) => Some(f),
            _ => None,
        };
        if let Some(old) = self.focused.filter(|f| Some(*f) != clicked_field) {
            if let Some(f) = self.fields.get_mut(&old) {
                f.set_focused(&cx, false);
            }
            self.focused = None;
        }
        let Some(act) = hit else {
            self.dropdown = false;
            return;
        };
        if !matches!(act, Act::Dropdown | Act::Pick(_) | Act::DropBar) {
            self.dropdown = false;
        }
        if let Act::Picker(field) = act {
            if let View::Editor(index) = self.view
                && let Some(shape) = shapes.list.get(index)
            {
                let mut c = ConfigFile::load("config/minihud/.picker");
                let key = if field == Field::Color { "color" } else { "color_lines" };
                PICKED.set_color(&mut c, number(shape.get(key)) as i64 as u32);
                cx.play_down_sound();
                self.picker = Some((field, ConfigScreen::color_editor(PICKED, &c), c));
            }
            return;
        }
        if let Act::Field(field) = act {
            if let Some(f) = self.fields.get_mut(&field) {
                f.set_focused(&cx, true);
                f.mouse_clicked(&cx, e);
                self.focused = Some(field);
            }
            return;
        }
        cx.play_down_sound();
        let index = match self.view {
            View::Editor(i) => i,
            View::Manager => 0,
        };
        let back = e.button == 1;
        match act {
            Act::Tab(t) => self.goto = Some(t),
            Act::Renderer => {
                if let Some(o) = options::RENDERERS.iter().find(|o| o.name == "shapeRenderer") {
                    let on = !o.bool(c);
                    o.set_bool(c, on);
                    c.save_if_dirty();
                    shapes.visible = on;
                }
            }
            Act::Dropdown => {
                self.dropdown = !self.dropdown;
                self.search.clear();
            }
            Act::DropBar => {
                let dim = self.items.iter().find(|i| matches!(i.act, Some(Act::DropBar))).map(|i| (i.dim.y, i.dim.height));
                if let Some((y, h)) = dim {
                    self.drop_scroll = ((e.y - f64::from(y)) / f64::from(h) * self.drop_max as f64).max(0.0) as usize;
                }
            }
            Act::Pick(k) => {
                self.kind = Some(k);
                self.dropdown = false;
                self.search.clear();
                self.error = false;
            }
            Act::Add => match (self.kind, camera(host)) {
                (Some(k), Some(at)) => {
                    let color = options::COLORS.iter().find(|o| o.name == KINDS[k].2).map_or(0x60A0_4050, |o| o.color(c));
                    shapes.add(k, color, at);
                }
                _ => self.error = true,
            },
            Act::Select(i) => shapes.selected = if shapes.selected == Some(i) { None } else { Some(i) },
            Act::Configure(i) => self.open(View::Editor(i)),
            Act::Enabled(i) => shapes.edit(i, |s| {
                let on = !flag(s, "enabled");
                s.set("enabled", Json::Bool(on));
            }),
            Act::Remove(i) => shapes.remove(i),
            Act::Export(i) => {
                if let Some(s) = shapes.list.get(i) {
                    self.files.open(host, crate::files::Export::new(s.clone()));
                }
            }
            Act::Import => self.files.open(host, crate::files::Import::new()),
            Act::Back => self.open(View::Manager),
            Act::Flag(key) => shapes.edit(index, |s| {
                let on = matches!(s.get(key), Some(Json::Bool(false)) | None);
                s.set(key, Json::Bool(on));
            }),
            Act::Quadrants => shapes.toggle_quadrants(index),
            Act::SetHere(key) => {
                if let Some(at) = camera(host) {
                    shapes.edit(index, |s| set_vector(s, key, at));
                }
            }
            Act::Direction(key) => shapes.edit(index, |s| {
                let all = ["down", "up", "north", "south", "west", "east"];
                let next = all[(blocks::direction(&text(s, key)) + if back { 5 } else { 1 }) % 6];
                s.set(key, Json::Str(if key == "main_axis" { next.to_uppercase() } else { next.into() }));
            }),
            Act::RenderType => shapes.edit(index, |s| {
                let all = ["full_block", "inner_edge", "outer_edge"];
                s.set("render_type", Json::Str(all[(render_type(s).0 + if back { 2 } else { 1 }) % 3].into()));
            }),
            Act::Side(bit) => shapes.edit(index, |s| {
                let mask = s.get("enabled_sides").map_or(0x3f, |v| number(Some(v)) as u32);
                s.set("enabled_sides", Json::Num((mask ^ bit).to_string()));
            }),
            Act::Snap => shapes.edit(index, |s| {
                let all = ["none", "center", "corner"];
                let at = all.iter().position(|v| *v == text(s, "snap")).unwrap_or(1);
                s.set("snap", Json::Str(all[(at + if back { 2 } else { 1 }) % 3].into()));
            }),
            Act::LayerMode => shapes.edit(index, |s| {
                let all = ["all", "single_layer", "layer_range", "all_below", "all_above"];
                let at = all.iter().position(|v| *v == layer_mode(s)).unwrap_or(0);
                s.child("layers").set("mode", Json::Str(all[(at + if back { 4 } else { 1 }) % 5].to_uppercase()));
            }),
            Act::LayerAxis => shapes.edit(index, |s| {
                let all = ["x", "y", "z"];
                let layers = s.child("layers");
                let at = all.iter().position(|v| *v == text(layers, "axis").to_lowercase()).unwrap_or(1);
                layers.set("axis", Json::Str(all[(at + if back { 2 } else { 1 }) % 3].into()));
            }),
            Act::LayerHere => {
                if let Some(at) = camera(host) {
                    shapes.edit(index, |s| {
                        let mode = layer_mode(s);
                        let layers = s.child("layers");
                        let axis = match text(layers, "axis").to_lowercase().as_str() {
                            "x" => 0,
                            "z" => 2,
                            _ => 1,
                        };
                        let v = (at[axis].floor() as i64).to_string();
                        layers.set(layer_key(&mode, false), Json::Num(v.clone()));
                        if mode == "layer_range" {
                            layers.set("layer_range_max", Json::Num(v));
                        }
                    });
                }
            }
            Act::Nudge(field) => {
                let mut amount: i64 = if back { -1 } else { 1 };
                let layer = matches!(field, Field::Layer(_));
                if e.modifiers & SHIFT != 0 {
                    amount *= if layer { 16 } else { 8 };
                }
                if layer && e.modifiers & CONTROL != 0 {
                    amount *= 64;
                }
                if !layer && e.modifiers & ALT != 0 {
                    amount *= 4;
                }
                shapes.edit(index, |s| {
                    let now: f64 = match field {
                        Field::Vec(key, i) => vector(s, key)[i],
                        _ => value(s, field).parse().unwrap_or(0.0),
                    };
                    let next = now + amount as f64;
                    let whole = layer || matches!(field, Field::Num(_, true) | Field::Vec("origin", _));
                    set_value(s, field, &if whole { format!("{}", next as i64) } else { format!("{next:?}") });
                });
                // The nudged field shows the new value even if it had the focus.
                self.fields.remove(&field);
                self.focused = None;
            }
            Act::Field(_) | Act::Picker(_) => {}
        }
    }

    pub fn mouse_scrolled(&mut self, vertical: f64) {
        if self.dropdown {
            self.drop_scroll = if vertical > 0.0 { self.drop_scroll.saturating_sub(1) } else { (self.drop_scroll + 1).min(self.drop_max) };
        } else if self.view == View::Manager {
            self.scroll = if vertical > 0.0 { self.scroll.saturating_sub(1) } else { self.scroll + 1 };
        }
    }

    fn apply(&mut self, shapes: &mut Shapes) {
        if let (View::Editor(index), Some(field)) = (self.view, self.focused)
            && let Some(value) = self.fields.get(&field).map(|f| f.value())
        {
            shapes.edit(index, |s| set_value(s, field, &value));
        }
    }

    pub fn key_pressed(&mut self, host: &dyn ClientHost, shapes: &mut Shapes, key: &str, modifiers: u32) {
        let cx = Cx { host, width: self.size.0, height: self.size.1 };
        let escape = key == "key.keyboard.escape";
        if let Some(field) = self.focused {
            if escape || key == "key.keyboard.enter" {
                if let Some(f) = self.fields.get_mut(&field) {
                    f.set_focused(&cx, false);
                }
                self.focused = None;
            } else if let Some(f) = self.fields.get_mut(&field) {
                f.key_pressed(&cx, &KeyEvent { key, modifiers });
                self.apply(shapes);
            }
        } else if self.dropdown && !escape {
            if key == "key.keyboard.backspace" {
                self.search.pop();
                self.drop_scroll = 0;
            }
        } else if escape {
            // The editor goes back to the manager it was opened from.
            if matches!(self.view, View::Editor(_)) {
                self.open(View::Manager);
            } else {
                self.closed = true;
            }
        }
    }

    pub fn char_typed(&mut self, host: &dyn ClientHost, shapes: &mut Shapes, ch: char) {
        let cx = Cx { host, width: self.size.0, height: self.size.1 };
        if self.dropdown {
            self.search.push(ch);
            self.drop_scroll = 0;
        } else if let Some(f) = self.focused.and_then(|f| self.fields.get_mut(&f)) {
            f.char_typed(&cx, ch);
            self.apply(shapes);
        }
    }
}

fn snap_name(shape: &Json) -> &'static str {
    match text(shape, "snap").as_str() {
        "none" => "None",
        "corner" => "Corner",
        _ => "Center",
    }
}

/// `ShapeRenderType`, its place and name.
fn render_type(shape: &Json) -> (usize, &'static str) {
    match text(shape, "render_type").as_str() {
        "full_block" => (0, "Full Block"),
        "inner_edge" => (1, "Inner Edge"),
        _ => (2, "Outer Edge"),
    }
}

/// `ShapeBase.d2`: at most two decimals.
fn d2(v: f64) -> String {
    let t = format!("{v:.2}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// `getWidgetHoverLines`.
pub fn hover_lines(shape: &Json) -> String {
    let kind = text(shape, "type");
    let name = KINDS.iter().find(|k| k.0 == kind).map_or(kind.as_str(), |k| k.1);
    let place = |name: &str, v: [String; 3]| format!("\u{a7}7{name}: x: \u{a7}9{}\u{a7}7, y: \u{a7}9{}\u{a7}7, z: \u{a7}9{}", v[0], v[1], v[2]);
    let int = |key: &str| number(shape.get(key)) as i64;
    let mut lines = vec![format!("\u{a7}7Type: \u{a7}b{name}")];
    if shape.get("snap").is_some() {
        lines.push(format!("\u{a7}7Block snap: \u{a7}b{}", snap_name(shape)));
    }
    if shape.get("radius").is_some() {
        let c = blocks::vec3(shape, "center").unwrap_or_default();
        lines.push(format!("\u{a7}7Radius: \u{a7}6{:?}", number(shape.get("radius"))));
        lines.push(place("Center", c.map(d2)));
        if text(shape, "snap") != "none" {
            lines.push(place("Effective center", blocks::snapped(shape, c).map(d2)));
        }
        if shape.get("margin").is_some() {
            lines.insert(2, format!("\u{a7}7Margin: \u{a7}6{}", d2(number(shape.get("margin")))));
        }
        let pairs = match kind.as_str() {
            "clipped_spawn_sphere_y" => [("Y Clip Top", "top_trim"), ("Y Clip Bottom", "bottom_trim")],
            "ellipsoid_spawn" => [("Radius Y", "radius_y"), ("Radius Z", "radius_z")],
            _ => [("", ""); 2],
        };
        for (i, (name, key)) in pairs.into_iter().filter(|p| !p.0.is_empty()).enumerate() {
            lines.insert(4 + i, format!("\u{a7}7{name}: \u{a7}6{}", d2(number(shape.get(key)))));
        }
        if shape.get("height").is_some() {
            let axis = ["Down", "Up", "North", "South", "West", "East"][blocks::direction(&text(shape, "main_axis"))];
            lines.insert(2, format!("\u{a7}7Axis: \u{a7}b{axis}"));
            lines.insert(3, format!("\u{a7}7Height: \u{a7}6{}", int("height")));
        }
    } else if kind == "block_line" {
        lines.push(place("Pos 1", blocks::vec3(shape, "start").unwrap_or_default().map(d2)));
        lines.push(place("Pos 2", blocks::vec3(shape, "end").unwrap_or_default().map(d2)));
    } else if shapes::tapered(&kind) {
        lines.push(place("Origin", ORIGIN.map(|k| int(k).to_string())));
        for (name, key) in [("Bottom Radius", "bottom_radius"), ("Top Radius", "top_radius"), ("Height", "height")] {
            lines.push(format!("\u{a7}7{name}: \u{a7}6{}", int(key)));
        }
        lines.push(format!("\u{a7}7Direction: \u{a7}6{}", text(shape, "direction").to_uppercase()));
    } else {
        let [lo, hi] = blocks::bounds(shape);
        lines.push(place("Min", lo.map(|v| format!("{v:?}"))));
        lines.push(place("Max", hi.map(|v| format!("{v:?}"))));
    }
    lines.join("\n")
}
