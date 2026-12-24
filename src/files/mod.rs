//! The shape import and export screens (`GuiShapesImport`, `GuiShapesExport`) over MaLiLib's file browser, which is the one
//! translated for the Litematica port (`kit.rs`, `text.rs`, `browser.rs`, `msg.rs`).
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::Ordering::Relaxed;

use mod_api::{ClientHost, DrawContext, GuiDraw};

use crate::malilib::config::ConfigFile;
use crate::malilib::gfx::{KeyEvent, MouseEvent};
use crate::malilib::json::Json;
use crate::options;
use crate::shapes::KINDS;

/// `StringUtils.translate`.
macro_rules! tr {
    ($key:expr $(, $arg:expr)* $(,)?) => { $crate::files::translate($key, &[$(&$arg as &dyn std::fmt::Display),*]) };
}

#[allow(dead_code, clippy::all)]
mod kit;
#[allow(dead_code)]
mod browser;
#[allow(dead_code)]
mod msg;
mod screens;
#[allow(dead_code)]
mod text;

use kit::{Go, Pen, Screen, View};
use msg::Kind;
pub use screens::{Export, Import};

fn text(key: &str) -> Option<&'static str> {
    Some(match key {
        "minihud.error.shape_export.invalid_directory" => "Invalid directory '%s'",
        "minihud.error.shape_export.invalid_name" => "Invalid shape name '%s'",
        "minihud.error.shape_import.cant_read_file" => "Can't read the shape file '%s' (doesn't exist or permission issue)",
        "minihud.error.shape_import.no_shape_selected" => "No Shape file selected!",
        "minihud.error.shape_import.unsupported_type" => "Unknown or unsupported file type for '%s'",
        "minihud.gui.button.delete_file" => "Delete",
        "minihud.gui.button.export" => "Export",
        "minihud.gui.button.import" => "Import",
        "minihud.gui.button.rename_file" => "Rename File",
        "minihud.gui.button.rename_shape" => "Rename Shape",
        "minihud.gui.hover.shape.legacy_ext" => "§cLegacy File Extension§r",
        "minihud.gui.message.confirm_file_deletion" => "Do you want to delete the file '%s'?",
        "minihud.gui.title.confirm_file_deletion" => "Confirm file deletion",
        "minihud.gui.title.rename_file" => "Rename File",
        "minihud.gui.title.rename_shape" => "Rename Shape",
        "minihud.gui.title.shape_export" => "Shape Export",
        "minihud.gui.title.shape_import" => "Shape Import",
        "minihud.message.error.shape_export" => "§cShape export failed - no shape selected§r",
        "minihud.message.shape.exported" => "Shape exported to '%s'",
        "malilib.gui.button.cancel" => "Cancel",
        "malilib.gui.button.hover.directory_widget.create_directory" => "Create a new directory",
        "malilib.gui.button.hover.directory_widget.open_directory" => "§dOpen directory§r",
        "malilib.gui.button.hover.directory_widget.root" => "To root/base directory\n§dRight click to open§r",
        "malilib.gui.button.hover.directory_widget.up" => "Up to parent directory",
        "malilib.gui.button.hover.hold_shift_for_info" => "§oHold Shift for more information§r",
        "malilib.gui.button.ok" => "OK",
        "malilib.gui.button.reset" => "Reset",
        "malilib.gui.label_colored.off" => "§cOFF§r",
        "malilib.gui.label_colored.on" => "§aON§r",
        "malilib.gui.text_field.invalid_double" => "§cInvalid (Double)§r",
        "malilib.gui.text_field.invalid_integer" => "§cInvalid (Integer)§r",
        "malilib.gui.title.create_directory" => "Create a new directory",
        "malilib.gui.title.file_drop_confirm" => "Confirm File Drop",
        "malilib.message.copier_multi.files_copied_no_errors" => "Files copied: §d%s§a with no errors; to\n  §e'%s'§r",
        "malilib.message.copier_multi.files_copied_with_errors" => "Files copied: §d%s§6 with §e%s§6 errors; to\n  §e'%s'§6",
        "malilib.message.copier_multi.no_files_copied_no_errors" => "No Files copied; with no errors; to\n  §e'%s'§c",
        "malilib.message.copier_multi.no_files_copied_with_errors" => "No Files copied; with §e%s§c errors; to\n  §e'%s'§c",
        "malilib.message.error.copier_multi.no_sources" => "No source files to copy.",
        "malilib.message.error.failed_to_create_directory" => "Failed to create directory\n  §e'%s'§r",
        "malilib.message.error.failed_to_delete_file" => "Failed to delete file\n  §e'%s'§r",
        "malilib.message.error.failed_to_rename_file.exception" => "Failed to rename file\n  §e'%s'§r\nto\n  §e'%s'§r,\nexception: %s",
        "malilib.message.error.failed_to_rename_file.exists" => "Failed to rename the file\n  §e'%s'§r\nto\n  §e'%s'§r\nthe target file already exists",
        "malilib.message.error.file_or_directory_already_exists" => "File or directory\n  §e'%s'§r\nalready exists",
        "malilib.message.error.file_or_directory_does_not_exist" => "File or directory '%s' does not exist",
        "malilib.message.error.file_rename.rename_failed" => "Failed to rename the file\n  §e'%s'§r\nto\n  §e'%s'§r",
        "malilib.message.error.file_rename.same_name" => "Won't rename the file\n  §e'%s'§r,\nbecause the new name is the same as the original name",
        "malilib.message.error.invalid_file_or_directory" => "Invalid file or directory",
        "malilib.message.file_drop_confirm" => "Okay to copy §b%s§r files(s) to directory:\n§e'%s'§r\n(Hold SHIFT to Overwrite)",
        "malilib.message.file_or_directory_deleted" => "File or directory\n  §e'%s'§r\ndeleted",
        "malilib.message.file_or_directory_renamed" => "File or directory\n  §e'%s'§r\nrenamed to\n  §e'%s'§r",
        _ => return None,
    })
}
pub fn translate(key: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut args = args.iter();
    let mut rest = text(key).unwrap_or(key);
    while let Some((before, after)) = rest.split_once("%s") {
        out.push_str(before);
        match args.next() {
            Some(a) => out.push_str(&a.to_string()),
            None => out.push_str("%s"),
        }
        rest = after;
    }
    out + rest
}

mod shim {
    //! What the screens use of the rest of the Litematica port.
    use std::collections::{BTreeMap, HashSet};
    use std::path::Path;
    use std::sync::Mutex;

    use mod_api::GuiDraw;

    /// `ShapeDirectoryCache`.
    pub static DIRECTORIES: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
    pub static HELD: Mutex<Option<HashSet<String>>> = Mutex::new(None);

    pub fn held(key: &str) -> bool {
        HELD.lock().unwrap().as_ref().is_some_and(|h| h.contains(&crate::malilib::hotkeys::java_name(key)))
    }
    /// `displayFileOpsFeedback`.
    pub fn feedback() -> bool {
        crate::flags::bool("displayFileOpsFeedback")
    }
    pub fn absolute(p: &Path) -> String {
        std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()).display().to_string()
    }
    /// `getFileNameWithoutExtension`.
    pub fn stem(name: &str) -> &str {
        name.rfind('.').map_or(name, |i| &name[..i])
    }
    pub fn fill(x: i32, y: i32, w: i32, h: i32, color: u32) -> GuiDraw {
        GuiDraw::Fill { x0: x, y0: y, x1: x + w, y1: y + h, color }
    }
    pub fn outline(d: &mut Vec<GuiDraw>, x: i32, y: i32, w: i32, h: i32, b: i32, color: u32) {
        d.push(fill(x, y, b, h, color));
        d.push(fill(x + w - b, y, b, h, color));
        d.push(fill(x + b, y, w - 2 * b, b, color));
        d.push(fill(x + b, y + h - b, w - 2 * b, b, color));
    }
    pub fn outlined_box(d: &mut Vec<GuiDraw>, x: i32, y: i32, w: i32, h: i32, bg: u32, border: u32) {
        d.push(fill(x, y, w, h, bg));
        outline(d, x - 1, y - 1, w + 2, h + 2, 1, border);
    }
}

/// Shapes to add, and exported files for a line in the chat.
static IMPORTED: Mutex<Vec<Json>> = Mutex::new(Vec::new());
static LINKS: Mutex<Vec<(String, PathBuf, String)>> = Mutex::new(Vec::new());
/// `ShapeType.createShape` starts at the camera.
static CAMERA: Mutex<[f64; 3]> = Mutex::new([0.0; 3]);

pub fn imported() -> Vec<Json> {
    std::mem::take(&mut *IMPORTED.lock().unwrap())
}
pub fn links() -> Vec<(String, PathBuf, String)> {
    std::mem::take(&mut *LINKS.lock().unwrap())
}

/// `WorldLoadListener.getCurrentConfigDirectory` with `ShapeManager.SHAPE_FILE_DIR`.
fn directory() -> PathBuf {
    let dir = PathBuf::from("config/minihud/shapes");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// `fromJson`: what the file has of the right type, over a new shape's values.
fn merge(new: &mut Json, file: &Json) {
    let Json::Obj(all) = new else { return };
    for (k, v) in all {
        match (v, file.get(k)) {
            (v @ Json::Obj(_), Some(f @ Json::Obj(_))) => merge(v, f),
            (Json::Str(v), Some(Json::Str(f))) => {
                if k != "render_type" || matches!(f.as_str(), "full_block" | "inner_edge" | "outer_edge") {
                    v.clone_from(f);
                }
            }
            (Json::Num(v), Some(Json::Num(f))) => {
                let whole = !v.contains('.');
                *v = if whole || f.contains(['.', 'e', 'E']) { f.clone() } else { format!("{f}.0") };
            }
            (v @ Json::Bool(_), Some(f @ Json::Bool(_))) | (v @ Json::Arr(_), Some(f @ Json::Arr(_))) => *v = f.clone(),
            _ => {}
        }
    }
}
/// `ShapeManager.loadShapeFromFile`.
pub fn load_shape(p: &Path) -> Option<Json> {
    let file = Json::parse(&std::fs::read_to_string(p).ok()?)?;
    let Some(Json::Str(kind)) = file.get("type") else { return None };
    let k = KINDS.iter().position(|t| t.0 == kind)?;
    let color = options::COLORS.iter().find(|o| o.name == KINDS[k].2).map_or(0x60A0_4050, |o| o.color(&ConfigFile::load(crate::CONFIG)));
    let mut shape = crate::blocks::create(k, color, *CAMERA.lock().unwrap());
    merge(&mut shape, &file);
    Some(shape)
}
/// `exportShapeToFile`, replacing the file.
fn export_shape(shape: &Json, p: &Path) -> bool {
    if p.exists() && std::fs::remove_file(p).is_err() {
        return false;
    }
    std::fs::write(p, shape.write()).is_ok()
}

fn address(s: &dyn Screen) -> usize {
    s as *const dyn Screen as *const () as usize
}

/// The open screens over the shape manager, as parents of one another.
#[derive(Default)]
pub struct Stack {
    top: Option<Box<dyn Screen>>,
    size: (i32, i32),
}
impl Stack {
    pub fn is_open(&self) -> bool {
        self.top.is_some()
    }
    pub fn open(&mut self, host: &dyn ClientHost, s: impl kit::Logic) {
        *CAMERA.lock().unwrap() = host.camera_entity().and_then(|e| e.position(host)).unwrap_or_default();
        self.go(host, Go::Fresh(Box::new(View::new(s))));
    }
    fn go(&mut self, host: &dyn ClientHost, go: Go) {
        let (w, h) = self.size;
        let mut next = match go {
            Go::Close(to_parent) => {
                let Some(mut top) = self.top.take() else { return };
                top.closed(host);
                msg::forget(address(&*top));
                match top.parent().take() {
                    Some(p) if to_parent => p,
                    _ => return msg::SCREEN_OPEN.store(false, Relaxed),
                }
            }
            Go::Child(mut s) => {
                *s.parent() = self.top.take();
                s
            }
            Go::Sibling(mut s) => {
                if let Some(mut top) = self.top.take() {
                    top.closed(host);
                    msg::forget(address(&*top));
                    *s.parent() = top.parent().take();
                }
                s
            }
            Go::Fresh(s) => {
                if let Some(mut top) = self.top.take() {
                    top.closed(host);
                    msg::forget(address(&*top));
                }
                s
            }
        };
        msg::SCREEN.store(address(&*next), Relaxed);
        msg::SCREEN_OPEN.store(true, Relaxed);
        let more = if w > 0 { next.init(host, w, h) } else { None };
        self.top = Some(next);
        if let Some(go) = more {
            self.go(host, go);
        }
    }
    fn with(&mut self, host: &dyn ClientHost, f: impl FnOnce(&mut Box<dyn Screen>) -> Option<Go>) -> bool {
        if self.top.is_none() {
            return false;
        }
        if let Some(go) = self.top.as_mut().and_then(f) {
            self.go(host, go);
        }
        true
    }
    pub fn draw(&mut self, host: &dyn ClientHost, out: &mut dyn DrawContext, mouse: [f32; 2]) -> bool {
        let size = out.size().map(|v| v as i32);
        if self.top.as_ref().is_some_and(|t| t.size() != (size[0], size[1])) {
            self.size = (size[0], size[1]);
            self.with(host, |t| t.init(host, size[0], size[1]));
        }
        let Some(top) = &mut self.top else { return false };
        let mut p = Pen { out: &mut *out, ops: vec![] };
        top.draw(host, &mut p, mouse[0] as i32, mouse[1] as i32, true);
        p.flush();
        let shown = address(&**top);
        let now = std::time::Instant::now();
        let list: Vec<(Kind, String)> = {
            let mut q = msg::QUEUE.lock().unwrap();
            q.list.retain(|m| m.until > now);
            q.list.iter().filter(|m| m.on == shown).map(|m| (m.kind, m.text.clone())).collect()
        };
        message_box(host, out, size[0] / 2, size[1] / 2, &list);
        true
    }
    pub fn click(&mut self, host: &dyn ClientHost, e: &MouseEvent) -> bool {
        self.with(host, |t| t.click(host, e))
    }
    pub fn release(&mut self, host: &dyn ClientHost) -> bool {
        self.with(host, |t| {
            t.release();
            None
        })
    }
    pub fn drag(&mut self, host: &dyn ClientHost, e: &MouseEvent) -> bool {
        self.with(host, |t| t.drag(host, e))
    }
    pub fn scroll(&mut self, host: &dyn ClientHost, at: [f32; 2], amount: f64) -> bool {
        self.with(host, |t| t.scroll(host, at[0] as i32, at[1] as i32, amount))
    }
    pub fn key(&mut self, host: &dyn ClientHost, key: &str, modifiers: u32) -> bool {
        self.with(host, |t| t.key(host, &KeyEvent { key, modifiers }))
    }
    pub fn char(&mut self, host: &dyn ClientHost, c: char) -> bool {
        self.with(host, |t| t.char(host, c))
    }
    pub fn files(&mut self, host: &dyn ClientHost, files: &[PathBuf]) {
        self.with(host, |t| t.files(host, files));
    }
    pub fn tick(&mut self, host: &dyn ClientHost, held: &[String]) {
        *shim::HELD.lock().unwrap() = Some(held.iter().cloned().collect());
        if self.size.0 > 0 {
            self.with(host, |t| t.tick(host, false));
        }
    }
}

/// `MessageRenderer` of a screen.
fn message_box(host: &dyn ClientHost, out: &mut dyn DrawContext, x: i32, y: i32, list: &[(Kind, String)]) {
    if list.is_empty() {
        return;
    }
    let split: Vec<Vec<mod_api::Text>> = list
        .iter()
        .map(|(k, t)| t.split('\n').flat_map(|t| host.text_split(&mod_api::Text::literal(format!("{}{t}\u{a7}r", k.code())), 380).unwrap_or_default()).collect())
        .collect();
    let height = split.iter().map(|l| l.len() as i32 * 10 + 4).sum::<i32>() + 20;
    let (x, y) = (x - 200, y - height / 2);
    let b = 1;
    let mut d = vec![
        GuiDraw::Blit {
            texture: "gui/inworld_menu_list_background".into(),
            blend: mod_api::client::hud_layout::Blend::Textured,
            x: x + b,
            y: y + b,
            w: 400 - 2 * b,
            h: height - 2 * b,
            uv: [0.0, 0.0],
            src: [400 - 2 * b, height - 2 * b],
            tex: [256, 256],
            color: kit::WHITE,
        },
        shim::fill(x + b, y + b, 400 - 2 * b, height - 2 * b, 0xdd00_0000),
    ];
    shim::outline(&mut d, x, y, 400, height, 1, 0xff99_9999);
    let mut at = y + 10;
    for lines in split {
        for t in lines {
            d.push(GuiDraw::Text { text: t, x: x + 10, y: at, color: kit::WHITE, shadow: false });
            at += 10;
        }
        at += 3;
    }
    let _ = out.gui_paint(&d);
}

