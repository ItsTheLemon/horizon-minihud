//! `GuiShapesImport` and `GuiShapesExport`.
use std::path::{Path, PathBuf};

use super::browser::{self, Browser};
use super::kit::*;
use super::msg::{self, Kind};
use super::shim::{absolute, feedback, stem};
use super::text::{Confirm, TextInput};
use super::{IMPORTED, LINKS, directory, export_shape, load_shape};
use crate::malilib::gfx::Cx;
use crate::malilib::json::Json;

fn file_name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}
/// `generateSafeFileName`.
fn safe(name: &str) -> String {
    name.replace(['/', '\n', '\r', '\t', '\0', '\u{c}', '`', '?', '*', '\\', '<', '>', '|', '"', ':'], "").replace("COM", "").replace("PRN", "")
}
/// `generateSimpleUnicodeSafeFileName`: without control characters and combining marks.
fn simple(name: &str) -> String {
    let mark = |c: char| matches!(c, '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}' | '\u{fe00}'..='\u{fe0f}' | '\u{fe20}'..='\u{fe2f}');
    let format = |c: char| matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    name.chars().filter(|&c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control() && !mark(c) && !format(c)).collect()
}

pub struct Export {
    b: Browser,
    shape: Json,
    text: String,
    focused: bool,
}
impl Export {
    pub fn new(shape: Json) -> Self {
        Self { b: Browser::new("shape_export", directory(), directory(), browser::shapes), shape, text: String::new(), focused: true }
    }
    fn export(&self, ui: &mut Ui) {
        let dir = &self.b.dir;
        if !dir.is_dir() {
            return ui.message(Kind::Error, tr!("minihud.error.shape_export.invalid_directory", absolute(dir)));
        }
        if self.text.is_empty() {
            return ui.message(Kind::Error, tr!("minihud.error.shape_export.invalid_name", self.text));
        }
        let name = if self.text.ends_with(".json") { self.text.clone() } else { format!("{}.json", self.text) };
        let file = dir.join(&name);
        if export_shape(&self.shape, &file) {
            ui.relist = true;
            ui.message(Kind::Success, tr!("minihud.message.shape.exported", name));
            let line = tr!("minihud.message.shape.exported", "\u{1}");
            let (before, after) = line.split_once('\u{1}').unwrap_or((&line, ""));
            LINKS.lock().unwrap().push((before.into(), PathBuf::from(absolute(&file)), after.into()));
        }
    }
}
impl Logic for Export {
    fn browser(&mut self) -> Option<&mut Browser> {
        Some(&mut self.b)
    }
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        self.b.place(10, 80, ui.w - 20, ui.h - 120, ui.h - 120);
        p.title = tr!("minihud.gui.title.shape_export");
        if self.text.is_empty() {
            self.text = match (&self.b.selected, self.shape.get("display_name")) {
                (Some(e), _) if !e.is_dir => stem(&e.name).into(),
                (_, Some(Json::Str(name))) => safe(&simple(name)),
                _ => String::new(),
            };
        }
        let cx = Cx { host: ui.host, width: ui.w, height: ui.h };
        let f = p.field(10, 32, ui.w - 260, 18, &self.text, 256, FieldKind::Text, |s, ui, t| {
            s.text = t.into();
            ui.unselect = true;
        });
        f.pass_on = true;
        f.edit.set_focused(&cx, std::mem::replace(&mut self.focused, true));
        p.button(Button::new(ui, 10, 54, -1, tr!("minihud.gui.button.export"), |s: &mut Self, ui, _| s.export(ui)));
    }
    fn select(&mut self, ui: &mut Ui, _i: Option<usize>) {
        if let Some(e) = self.b.selected.as_ref().filter(|e| !e.is_dir) {
            self.text = stem(&e.name).into();
            ui.init = true;
        }
    }
}

pub struct Import {
    b: Browser,
}
#[derive(Clone, Copy, PartialEq)]
enum Do {
    Import,
    RenameShape,
    RenameFile,
    Delete,
}
impl Import {
    pub fn new() -> Self {
        Self { b: Browser::new("shapes_import", directory(), directory(), browser::shapes) }
    }
    fn act(&mut self, ui: &mut Ui, what: Do) {
        let Some(e) = self.b.selected.clone() else {
            return ui.message(Kind::Error, tr!("minihud.error.shape_import.no_shape_selected"));
        };
        let file = e.path();
        if std::fs::metadata(&file).is_err() {
            return ui.message(Kind::Error, tr!("minihud.error.shape_import.cant_read_file", file_name(&file)));
        }
        if !browser::shapes(&e.name) {
            return ui.message(Kind::Error, tr!("minihud.error.shape_import.unsupported_type", file_name(&file)));
        }
        match what {
            Do::RenameFile => {
                let f = file.clone();
                ui.child(TextInput::new("minihud.gui.title.rename_file", &e.name, 256, move |ui, name| rename(&f, name, ui.shift)));
            }
            Do::Delete => {
                let f = file.clone();
                ui.child(Confirm::new(400, "minihud.gui.title.confirm_file_deletion", tr!("minihud.gui.message.confirm_file_deletion", e.name), move |_| delete(&f)));
            }
            _ => {}
        }
        let Some(shape) = load_shape(&file) else {
            return ui.message(Kind::Error, tr!("minihud.error.shape_import.cant_read_file", file_name(&file)));
        };
        match what {
            Do::Import => {
                IMPORTED.lock().unwrap().push(shape);
                ui.go = Some(Go::Close(true));
            }
            Do::RenameShape => {
                let old = match shape.get("display_name") {
                    Some(Json::Str(s)) => s.clone(),
                    _ => String::new(),
                };
                let on = msg::here();
                ui.child(TextInput::new("minihud.gui.title.rename_shape", &old, 256, move |_, name| {
                    // `ShapeRenamer`.
                    let done = load_shape(&file).is_some_and(|mut s| {
                        s.set("display_name", Json::Str(name.into()));
                        export_shape(&s, &file)
                    });
                    if !done {
                        msg::add(on, Kind::Info, tr!("minihud.error.shape_import.cant_read_file"));
                    }
                    done
                }));
            }
            _ => {}
        }
    }
}
impl Logic for Import {
    fn browser(&mut self) -> Option<&mut Browser> {
        Some(&mut self.b)
    }
    fn init(&mut self, ui: &mut Ui, p: &mut Page<Self>) {
        self.b.place(12, 24, ui.w - 20, ui.h - 70, ui.h - 70);
        p.title = tr!("minihud.gui.title.shape_import");
        let all = [("import", Do::Import), ("rename_shape", Do::RenameShape), ("rename_file", Do::RenameFile), ("delete_file", Do::Delete)];
        let shown = if self.b.selected.is_some() { 4 } else { 1 };
        let mut x = 12;
        for (name, what) in all.into_iter().take(shown) {
            let label = tr!(&format!("minihud.gui.button.{name}"));
            let w = ui.width(&label) + 10;
            p.button(Button::new(ui, x, ui.h - 40, w, label, move |s: &mut Self, ui, _| s.act(ui, what)));
            x += w;
        }
    }
    fn select(&mut self, ui: &mut Ui, _i: Option<usize>) {
        ui.init = true;
    }
    fn files(&mut self, ui: &mut Ui, files: &[PathBuf]) {
        browser::dropped(&self.b, ui, files);
    }
}

/// `FileRenamer`.
fn rename(file: &Path, name: &str, shift: bool) -> bool {
    let fail = |text: String| {
        msg::gui_or_bar(Kind::Error, text);
        false
    };
    if name.is_empty() {
        return fail(tr!("malilib.message.error.invalid_file_or_directory"));
    }
    let new = file.with_file_name(safe(name));
    if file.file_name() == new.file_name() {
        fail(tr!("malilib.message.error.file_rename.same_name", absolute(&new)));
        return true;
    }
    if !file.exists() {
        return fail(tr!("malilib.message.error.file_or_directory_does_not_exist", absolute(file)));
    }
    if new.exists() {
        if !shift {
            return fail(tr!("malilib.message.error.failed_to_rename_file.exists", absolute(file), absolute(&new)));
        }
        if std::fs::remove_file(&new).is_err() {
            // The Java's key has no text.
            return fail(tr!("malilib.error.failed_to_delete_file", absolute(file)));
        }
    }
    if let Err(e) = std::fs::rename(file, &new) {
        return fail(tr!("malilib.message.error.failed_to_rename_file.exception", absolute(file), absolute(&new), e));
    }
    if feedback() {
        msg::gui_or_bar(Kind::Success, tr!("malilib.message.file_or_directory_renamed", file_name(file), file_name(&new)));
    }
    true
}
/// `FileDeleter`.
fn delete(file: &Path) {
    if !file.exists() {
        return msg::gui_or_bar(Kind::Error, tr!("malilib.message.error.file_or_directory_does_not_exist", absolute(file)));
    }
    if std::fs::remove_file(file).is_err() {
        return msg::gui_or_bar(Kind::Error, tr!("malilib.message.error.failed_to_delete_file", absolute(file)));
    }
    if feedback() {
        msg::gui_or_bar(Kind::Success, tr!("malilib.message.file_or_directory_deleted", file_name(file)));
    }
}
