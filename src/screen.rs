//! `gui/GuiConfigs.java`: the tabs and their rows.
use crate::malilib::gfx::MouseEvent;
use crate::malilib::gui::{ConfigScreen, Tab};
use crate::malilib::options::Opt;
use crate::options::*;

pub fn mouse(at: [f32; 2], button: i32, modifiers: u32) -> MouseEvent {
    MouseEvent { x: f64::from(at[0]), y: f64::from(at[1]), button: button.max(0) as u32, modifiers }
}

/// The config tabs before `Shapes`.
pub const TABS: [&str; 7] = ["All", "Generic", "Colors", "Info Lines", "Structures", "Renderers", "Hotkeys"];

pub fn open(tab: usize) -> ConfigScreen {
    let main: &'static Opt = GENERIC.iter().find(|o| o.name == "mainRenderingToggle").expect("generated");
    let structures_toggle: &'static Opt = RENDERERS.iter().find(|o| o.name == "overlayStructureMainToggle").unwrap_or(main);
    let generic: Vec<&Opt> = GENERIC.iter().collect();
    let colors: Vec<&Opt> = COLORS.iter().collect();
    let info: Vec<&Opt> = [main].into_iter().chain(&INFO).chain(&INFO_ORDER).collect();
    let structures: Vec<&Opt> = [main, structures_toggle].into_iter().chain(&STRUCTURES).chain(&STRUCTURE_COLORS).collect();
    let renderers: Vec<&Opt> = [main].into_iter().chain(&RENDERERS).collect();
    let hotkeys: Vec<&Opt> = HOTKEYS.iter().collect();
    let all: Vec<&Opt> = generic
        .iter()
        .chain(&colors)
        .chain(&info[1..])
        .chain(&structures[1..])
        .chain(&renderers[1..])
        .chain(&hotkeys)
        .copied()
        .collect();
    let tab_of = |name, config_width, keybind_search, rows| Tab { name, config_width, keybind_search, rows };
    let tabs = vec![
        tab_of("All", 204, true, all),
        tab_of("Generic", 200, true, generic),
        tab_of("Colors", 100, false, colors),
        tab_of("Info Lines", 260, true, info),
        tab_of("Structures", 260, true, structures),
        tab_of("Renderers", 260, true, renderers),
        tab_of("Hotkeys", 204, true, hotkeys),
    ];
    let mut screen = ConfigScreen::new(format!("MiniHUD Configs - {}", "0.41.3"), tabs, tab);
    screen.extra_tab = Some("Shapes");
    screen
}
