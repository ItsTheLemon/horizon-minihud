// MiniHUD 0.41.3 (sakura-ryoko/minihud, LTS/26.3) for Horizon: info lines (info.rs), HUD text,
// hotkeys, the config screen (screen.rs over MaLiLib's) and config/minihud.json. CHECKLIST.md
// says what is not ported.
#[allow(dead_code)]
mod malilib;
mod beacon;
mod blocks;
mod chunks;
mod conduit;
pub mod debug;
mod overlays;
pub mod packets;
pub mod engine;
mod info;
pub mod item_lines;
mod light;
mod logger;
pub use logger::connect as connect_log;
#[allow(dead_code, clippy::all)]
mod options;
mod screen;
mod shape_gui;
mod shapes;
mod flags;
pub mod files;
mod grid;
mod lang;
mod preview;
pub mod server;
pub mod servux;
mod structures;
pub mod target;
mod tools;
mod tooltip;
mod voxel;
mod link;
pub mod map;
pub mod rods;
pub mod villagers;
mod world;

use std::sync::Mutex;
use std::time::Instant;

use mod_api::{self, ClientHost, ClientTickPostEvent, Flow, GuiDraw, GuiRenderPostEvent, Hooks, InputKeyEvent, KeyAction, Text};

use malilib::config::ConfigFile;
use malilib::gui::ConfigScreen;
use malilib::hotkeys;
use malilib::options::{Keys, Opt};
use malilib::render::{self, TextBlock};

const CONFIG: &str = "config/minihud.json";
const ID: &str = "minihud";

struct State {
    /// The server played on and the dimension there.
    server: Option<(String, String)>,
    config: Option<ConfigFile>,
    /// `malilib.json`, read only.
    malilib: Option<ConfigFile>,
    lines: Vec<String>,
    updated: Instant,
    frames: u32,
    fps: u32,
    fps_since: Instant,
    keys: Keys,
    message: Option<(String, Instant)>,
    screen: Option<ConfigScreen>,
    /// `GuiConfigs.tab`.
    tab: usize,
    /// Set by the hotkey, done with the state unlocked (the host calls our screen hooks back).
    want_open: Option<Option<usize>>,
    shape_screen: Option<shape_gui::ShapeScreen>,
    /// `DataStorage.distanceReferencePoint` and the `setDistanceReferencePoint` hotkey.
    reference: [f64; 3],
    set_reference: bool,
    /// The camera entity's position a tick ago and its movement since.
    last_position: Option<[f64; 3]>,
    motion: [f64; 3],
    /// The `moveShapeToPlayer` hotkey.
    move_shape: bool,
    /// The spawn chunk overlays at the last pass.
    spawns_on: Option<[bool; 2]>,
    /// `KeyCallbackAdjustable.valueChanged`.
    value_changed: bool,
    /// The opening key's own character is not typed into the screen.
    swallow_chars: bool,
    light: light::LightLevel,
    beacon: beacon::BeaconRange,
    slime: chunks::SlimeChunks,
    region: chunks::Region,
    ticks_fixed: chunks::RandomTicks,
    ticks_player: chunks::RandomTicks,
    conduit: conduit::ConduitRange,
    rods: rods::LightningRods,
    villagers: villagers::Villagers,
    spawn_real: overlays::SpawnChunks,
    spawn_player: overlays::SpawnChunks,
    biomes: overlays::Biomes,
    held_beacon: overlays::HeldBeacon,
    shapes: shapes::Shapes,
    structures: structures::Structures,
    grid: grid::BlockGrid,
    columns: grid::Columns,
    /// `InventoryOverlayScreen`, and the key that opens or closes it.
    peek: Option<preview::Peek>,
    toggle_peek: bool,
    /// `DataStorage.blockBreakCounter`.
    breaks: [u32; 100],
    world: world::WorldData,
    /// Whether a screen was open at the last tick.
    screen_before: bool,
}

pub struct MiniHud {
    state: Mutex<State>,
}

impl Default for MiniHud {
    fn default() -> Self {
        logger::install();
        let now = Instant::now();
        Self {
            state: Mutex::new(State {
                config: None,
                malilib: None,
                lines: Vec::new(),
                updated: now,
                frames: 0,
                fps: 0,
                fps_since: now,
                keys: Keys::default(),
                message: None,
                screen: None,
                tab: 3,
                want_open: None,
                shape_screen: None,
                reference: [0.0; 3],
                set_reference: false,
                last_position: None,
                motion: [0.0; 3],
                move_shape: false,
                server: None,
                spawns_on: None,
                value_changed: false,
                swallow_chars: false,
                light: Default::default(),
                beacon: Default::default(),
                slime: Default::default(),
                region: Default::default(),
                ticks_fixed: chunks::RandomTicks::new(true),
                ticks_player: chunks::RandomTicks::new(false),
                conduit: Default::default(),
                rods: Default::default(),
                villagers: Default::default(),
                spawn_real: Default::default(),
                spawn_player: Default::default(),
                biomes: Default::default(),
                held_beacon: Default::default(),
                shapes: Default::default(),
                structures: Default::default(),
                grid: Default::default(),
                columns: Default::default(),
                peek: None,
                toggle_peek: false,
                breaks: [0; 100],
                world: Default::default(),
                screen_before: false,
            }),
        }
    }
}

static SUBTITLES: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// `RenderHandler.getSubtitleOffset`, as of the last frame.
pub fn subtitle_offset() -> i32 {
    SUBTITLES.load(std::sync::atomic::Ordering::Relaxed)
}

static PRESSED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether `name` (a Horizon input name) completes one of the hotkeys: Horizon's emote wheel
/// asks no `key_mapping_pre`.
pub fn takes_key(name: &str) -> bool {
    let pressed = PRESSED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let toggles = hotkey_options().filter(|o| !NO_CALLBACK.contains(&o.name));
    malilib::options::takes(toggles, &ConfigFile::load(CONFIG), &pressed, &hotkeys::key_name(name))
}

/// Every option with a keybind (`InputHandler.addHotkeys`).
/// `RenderUtils.getHudOffsetForPotions`, for the top right.
fn potion_offset(host: &dyn ClientHost, scale: f64) -> i32 {
    let Some(player) = host.local_player().and_then(|p| host.living(p.entity())).filter(|_| scale != 0.0) else { return 0 };
    let turtle = player
        .equipment(host, mod_api::EquipmentSlot::Head)
        .is_some_and(|s| s.item().id(host) == "minecraft:turtle_helmet");
    let effects = player.effects(host).unwrap_or_default();
    if effects.is_empty() {
        return if turtle { (26.0 / scale) as i32 } else { 0 };
    }
    let (mut good, mut bad) = (0, 0);
    for e in effects.iter().filter(|e| e.visible && e.show_icon) {
        if e.id.category(host) == Some(mod_api::EffectCategory::Beneficial) {
            good = 26;
        } else {
            bad = 52;
            break;
        }
    }
    if turtle && good == 0 {
        good = 26;
    }
    (f64::from(good.max(bad)) / scale) as i32
}

/// Hotkeys the Java gives no callback: only read while held, so they never cancel their key.
const NO_CALLBACK: [&str; 2] = ["inventoryPreview", "requiredKey"];

fn hotkey_options() -> impl Iterator<Item = &'static Opt> {
    options::GENERIC
        .iter()
        .chain(&options::HOTKEYS)
        .chain(&options::INFO)
        .chain(&options::RENDERERS)
        .chain(&options::STRUCTURES)
        .filter(|o| o.has_hotkey())
}

impl State {
    /// The client ticks of `DataStorage`, `EntityDataManager` and `HudDataManager` on a server.
    fn servux(&mut self, host: &mut dyn ClientHost) {
        let server = host.client_session().client_server();
        let here = server.filter(|s| !s.integrated_local && host.local_player().is_some()).map(|s| format!("{:?}", s.address));
        let dimension = host.dimension().to_string();
        let mut sync = servux::sync();
        let now = servux::now();
        let Some(here) = here else {
            if self.server.take().is_some() {
                sync.logout();
            }
            return;
        };
        let Some(c) = &self.config else { return };
        let before = self.server.replace((here.clone(), dimension.clone()));
        if before.is_none_or(|b| b != (here, dimension)) {
            sync.join(now);
        }
        let of = |list: &'static [Opt], name: &str| list.iter().find(|o| o.name == name);
        let on = |list: &'static [Opt], name: &str| of(list, name).is_some_and(|o| o.bool(c));
        let number = |name: &str| of(&options::GENERIC, name).map_or(1.0, |o| o.double(c));
        let settings = servux::Settings {
            on: [Self::overlay_on(c, "overlayStructureMainToggle"), on(&options::GENERIC, "entityDataSync"), on(&options::GENERIC, "hudDataSync")],
            backup: on(&options::GENERIC, "entityDataSyncBackup"),
            refresh: number("entityDataSyncCacheRefresh") as f32,
            timeout: number("entityDataSyncCacheTimeout") as f32,
            rate: of(&options::GENERIC, "serverNbtRequestRate").map_or(2, |o| o.int(c)) as i32,
            loggers: [on(&options::INFO, "infoServerTPS"), on(&options::INFO, "infoMobCaps")],
        };
        sync.tick(now, settings);
        let spawn = sync.spawn.clone();
        for note in std::mem::take(&mut sync.notes) {
            // Off unless MaLiLib's `enableNetworkStatusMessages` is on.
            if self.malilib.as_ref().is_some_and(|m| m.bool("Generic", "enableNetworkStatusMessages", false)) {
                let text = match note {
                    servux::Note::Connected => "Connected".to_owned(),
                    servux::Note::Disconnected => "Disconnected".to_owned(),
                    servux::Note::Error(n) => format!("General Error: {n} (No Servux perhaps)"),
                    servux::Note::Mismatch(n) => format!("Version Mismatch: {n} (Update Mods)"),
                };
                self.message = Some((text, Instant::now()));
            }
        }
        let out = sync.take();
        drop(sync);
        if let Some((_, at)) = spawn {
            *overlays::SPAWN.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
        }
        for o in out {
            let (id, body) = servux::packet(&o);
            let packet = mod_api::ServerboundPlayPacket::new(mod_api::Identifier::parse(id).expect("an id"), body);
            if let Err(e) = host.send_packet(packet) {
                log::error!("Failed to send {id}: {e:?}");
            }
        }
    }

    fn load(&mut self) {
        if self.config.is_none() {
            self.config = Some(ConfigFile::load(CONFIG));
            self.malilib = Some(ConfigFile::load("config/malilib.json"));
        }
    }

    fn fire(&mut self, o: &'static Opt, down: bool) {
        let Some(config) = &mut self.config else { return };
        if o.name == "overlaySlimeChunks" {
            // `KeyCallbackAdjustable`: with BOTH, the press only starts the adjusting.
            let both = o.settings(config).activate_on == 2;
            if both && down {
                return;
            }
            if std::mem::take(&mut self.value_changed) && both {
                return;
            }
        }
        let closed = self.screen.is_none() && self.shape_screen.is_none();
        if o.name == "openConfigGui" {
            self.want_open = closed.then_some(None);
        } else if o.name == "shapeEditor" {
            self.want_open = self.shapes.selected.filter(|_| closed).map(Some);
        } else if o.name == "setDistanceReferencePoint" {
            self.set_reference = true;
        } else if o.name == "inventoryPreviewToggleScreen" {
            self.toggle_peek = true;
        } else if o.name == "moveShapeToPlayer" {
            self.move_shape = true;
        } else if !matches!(o.kind, malilib::options::Kind::Hotkey { .. }) {
            // `KeyCallbackToggleBooleanConfigWithMessage`.
            let on = !o.bool(config);
            o.set_bool(config, on);
            let state = if on { "\u{a7}aON\u{a7}r" } else { "\u{a7}cOFF\u{a7}r" };
            self.message = Some((format!("Toggled {} {state}", o.pretty), Instant::now()));
            config.save_if_dirty();
            self.light.invalidate();
            self.beacon.clear();
        }
    }

    /// A key or mouse button going down or up.
    fn input(&mut self, name: String, down: bool) {
        self.load();
        // As the screen was before this key: the game has already acted on it (B opens Horizon's
        // emote wheel), and MaLiLib looks at the screen before the game does.
        let screen_open = self.screen_before || self.screen.is_some();
        let Some(config) = &self.config else { return };
        for o in { let fired = self.keys.input(config, hotkey_options(), name, down, screen_open); *PRESSED.lock().unwrap_or_else(|e| e.into_inner()) = self.keys.pressed.clone(); fired } {
            self.fire(o, down);
        }
    }

    /// `mainRenderingToggle`, all the overlays ask for.
    fn main_on(c: &ConfigFile) -> bool {
        options::GENERIC.iter().find(|o| o.name == "mainRenderingToggle").is_none_or(|o| o.bool(c))
    }

    /// The text: `mainRenderingToggle`, `shouldShowDebugHudFix` and, with a `requiredKey` set, that key held.
    fn rendering(&self, c: &ConfigFile) -> bool {
        let required = options::HOTKEYS.iter().find(|o| o.name == "requiredKey").map_or("", |o| o.keys(c));
        Self::main_on(c) && debug::hud_allowed() && self.keys.held(required)
    }

    /// `DataStorage.markChunkForHeightmapCheck`.
    fn chunk_changed(&mut self, host: &dyn ClientHost, x: i32, z: i32) {
        let Some(p) = host.camera_entity().and_then(|e| e.position(host)) else { return };
        if (p[0] - f64::from(x * 16) - 8.0).abs() <= 48.0 || (p[2] - f64::from(z * 16) - 8.0).abs() <= 48.0 {
            self.light.invalidate();
        }
        self.columns.invalidate();
    }

    fn overlay_on(c: &ConfigFile, name: &str) -> bool {
        options::RENDERERS.iter().find(|o| o.name == name).is_some_and(|o| o.bool(c))
    }

    /// The overlays' `needsUpdate` pass.
    fn update_overlays(&mut self, host: &dyn ClientHost) {
        let Some(c) = &self.config else { return };
        let (Some(camera), Some(level)) = (host.camera_entity(), host.client_session().client_level()) else {
            self.light.clear();
            self.beacon.clear();
            self.slime.clear();
            self.region.clear();
            self.ticks_fixed.clear();
            self.ticks_player.clear();
            self.conduit.clear();
            self.rods.clear();
            self.villagers.clear();
            self.spawn_real.clear();
            self.spawn_player.clear();
            self.biomes.clear();
            self.held_beacon.clear();
            *overlays::SPAWN.lock().unwrap_or_else(|e| e.into_inner()) = None;
            self.shapes.leave();
            self.structures.clear();
            self.grid.clear();
            self.columns.clear();
            server::ask(None);
            target::ask(host, false);
            return;
        };
        let (light, beacon) = (Self::overlay_on(c, "overlayLightLevel"), Self::overlay_on(c, "overlayBeaconRange"));
        if !light {
            self.light.clear();
        }
        if !beacon {
            self.beacon.clear();
        }
        let (slime, region) = (Self::overlay_on(c, "overlaySlimeChunks"), Self::overlay_on(c, "overlayRegionFile"));
        if !slime {
            self.slime.disable();
        }
        if !region {
            self.region.clear();
        }
        flags::update(c);
        let info = |name: &str| options::INFO.iter().find(|o| o.name == name).is_some_and(|o| o.bool(c));
        let boxes = Self::overlay_on(c, "overlayStructureMainToggle");
        let distance = host.graphics_options().render_distance as i32;
        let block = camera.position(host).unwrap_or_default().map(|v| v.floor() as i32);
        let any = boxes || ["infoMobCaps", "infoWeather", "infoServerTPS", "infoServux", "infoEntitiesClientWorld", "infoLoadedChunksCount"].into_iter().any(info);
        server::ask(any.then(|| server::Want {
            dimension: host.dimension().to_string(),
            structures: boxes.then_some(([block[0] >> 4, block[2] >> 4], distance + 2)),
        }));
        // The lines are made only while they are drawn.
        let main = options::GENERIC.iter().find(|o| o.name == "mainRenderingToggle").is_none_or(|o| o.bool(c));
        target::ask(host, main && target::TARGET_LINES.into_iter().any(info) || self.previewing());
        if boxes {
            self.structures.update(c, block, distance);
        } else {
            self.structures.clear();
        }
        self.shapes.load(host);
        let (min_y, height) = level.height(host).unwrap_or((-64, 384));
        self.shapes.set_world((min_y, min_y + height - 1, distance));
        self.shapes.visible = Self::overlay_on(c, "shapeRenderer");
        self.shapes.width = options::GENERIC.iter().find(|o| o.name == "defaultLineWidth").map_or(2.0, |o| o.double(c) as f32);
        if std::mem::take(&mut self.move_shape)
            && let (Some(i), Some(p)) = (self.shapes.selected, camera.position(host))
        {
            self.shapes.edit(i, |s| blocks::move_to(s, p));
            self.shapes.save();
            let whole = self.shapes.list.get(i).is_some_and(|s| shapes::tapered(blocks::text(s, "type")));
            let b = p.map(f64::floor);
            let text = if whole { format!("Moved shape to {} {} {}", b[0], b[1], b[2]) } else { format!("Moved shape to {:.1} {:.1} {:.1}", p[0], p[1], p[2]) };
            self.message = Some((text, Instant::now()));
        }
        let Some(c) = &self.config else { return };
        if !Self::main_on(c) {
            return;
        }
        let Some(p) = camera.position(host) else { return };
        let pos = [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32];
        if light {
            let yaw = camera.rotation(host).map_or(0.0, |r| r[0]);
            let facing = (((yaw as f64 / 90.0) + 0.5).floor() as i64 & 3) as u8;
            self.light.update(host, c, level, p, facing);
        }
        if beacon {
            self.beacon.update(host, c, level, pos, host.camera().map_or(p[1], |v| v.position[1] + f64::from(v.eye_height)));
        }
        if slime {
            let seed = self.world.seed(host);
            self.slime.update(host, c, level, p, seed);
        }
        if region {
            self.region.update(host, c, level, p);
        }
        for (spawn, name, real) in [
            (&mut self.spawn_real, "overlaySpawnChunkReal", true),
            (&mut self.spawn_player, "overlaySpawnChunkPlayer", false),
        ] {
            if Self::overlay_on(c, name) {
                spawn.update(host, c, level, p, real);
            } else {
                spawn.clear();
            }
        }
        if Self::overlay_on(c, "overlayBlockGrid") {
            let eye = host.camera().map_or(p, |v| [v.position[0], v.position[1] + f64::from(v.eye_height), v.position[2]]);
            self.grid.update(host, c, level, p, eye);
        } else {
            self.grid.clear();
        }
        if Self::overlay_on(c, "overlaySpawnableColumnHeights") {
            self.columns.update(host, c, level, p);
        } else {
            self.columns.clear();
        }
        if Self::overlay_on(c, "overlayBiomeBorder") {
            self.biomes.update(host, c, level, p);
        } else {
            self.biomes.clear();
        }
        if beacon {
            self.held_beacon.update(host, c);
        } else {
            self.held_beacon.clear();
        }
        if Self::overlay_on(c, "overlayConduitRange") {
            self.conduit.update(host, c, level, pos);
        } else {
            self.conduit.clear();
        }
        if Self::overlay_on(c, "overlayLightningRodRange") {
            self.rods.update(host, c, level, p);
        } else {
            self.rods.clear();
        }
        if Self::overlay_on(c, "overlayVillagerInfo") {
            self.villagers.update(host, c);
        } else {
            self.villagers.clear();
        }
        // `RendererCallbacks`: these replace the hotkey's own message, which `toggleValueWithMessage` prints first.
        let mut said = None;
        let spawns = [Self::overlay_on(c, "overlaySpawnChunkReal"), Self::overlay_on(c, "overlaySpawnChunkPlayer")];
        if let Some(before) = self.spawns_on.replace(spawns) {
            if spawns[0] && !before[0] {
                let [x, y, z] = overlays::SPAWN.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_default();
                said = Some(format!("Toggled Spawn Chunks (real) overlay \u{a7}aON\u{a7}r, using the world spawn [minecraft:overworld] x: {x}, y: {y}, z: {z}"));
            }
            if spawns[1] && !before[1] {
                let distance = host.graphics_options().simulation_distance;
                said = Some(format!("Toggled Spawn Chunks (player-following, would-be) overlay \u{a7}aON\u{a7}r, Simulation distance {distance}"));
            }
        }
        for (ticks, name) in [
            (&mut self.ticks_fixed, "overlayRandomTicksFixed"),
            (&mut self.ticks_player, "overlayRandomTicksPlayer"),
        ] {
            if let Some(text) = ticks.update(host, c, level, p, Self::overlay_on(c, name)) {
                said = Some(text);
            }
        }
        if let Some(text) = said {
            self.message = Some((text, Instant::now()));
        }
    }

    /// Runs `f` on the open config screen; the input is then not the game's.
    fn on_screen(&mut self, host: &dyn ClientHost, f: impl FnOnce(&mut ConfigScreen, &mut ConfigFile)) -> Flow {
        if host.mod_screen() != Some(ID) {
            return Flow::Continue;
        }
        let (Some(screen), Some(config)) = (&mut self.screen, &mut self.config) else { return Flow::Continue };
        f(screen, config);
        self.tab = screen.tab;
        if screen.extra_clicked {
            screen.on_close(config);
            self.screen = None;
            self.shape_screen = Some(shape_gui::ShapeScreen::new(shape_gui::View::Manager));
            self.light.invalidate();
        }
        Flow::Cancel
    }

    fn open_screen(&mut self, want: Option<usize>) {
        match want {
            None => self.screen = Some(screen::open(self.tab)),
            Some(i) => self.shape_screen = Some(shape_gui::ShapeScreen::new(shape_gui::View::Editor(i))),
        }
    }

    /// Runs `f` on the open shape screen; the input is then not the game's.
    fn on_shapes(&mut self, host: &dyn ClientHost, f: impl FnOnce(&mut shape_gui::ShapeScreen, &mut shapes::Shapes, &mut ConfigFile)) -> Option<Flow> {
        if host.mod_screen() != Some(ID) {
            return None;
        }
        let (screen, config) = (self.shape_screen.as_mut()?, self.config.as_mut()?);
        f(screen, &mut self.shapes, config);
        for shape in files::imported() {
            self.shapes.import(shape);
        }
        // A config tab button goes back to the config screen.
        if let Some(tab) = screen.goto {
            self.shapes.save();
            self.shape_screen = None;
            self.tab = tab;
            self.screen = Some(screen::open(tab));
        }
        Some(Flow::Cancel)
    }

    /// `Configs.Generic.INVENTORY_PREVIEW_ENABLED` and the key held.
    fn previewing(&self) -> bool {
        let Some(c) = &self.config else { return false };
        let keys = options::GENERIC.iter().chain(&options::HOTKEYS).find(|o| o.name == "inventoryPreview").map_or("", |o| o.keys(c));
        let main = options::GENERIC.iter().find(|o| o.name == "mainRenderingToggle").is_none_or(|o| o.bool(c));
        main && flags::bool("inventoryPreviewEnabled") && !keys.is_empty() && self.keys.held(keys)
    }

    fn close_screen(&mut self) {
        self.peek = None;
        if self.shape_screen.take().is_some() {
            self.shapes.save();
        }
        if let (Some(mut screen), Some(config)) = (self.screen.take(), &mut self.config) {
            screen.on_close(config);
            self.light.invalidate();
            self.beacon.clear();
        }
    }
}

#[mod_api::horizon_mod]
impl Hooks for MiniHud {
    fn input_key(&self, host: &mut dyn ClientHost, event: &mut InputKeyEvent<'_>) {
        let down = match event.action {
            KeyAction::Press => true,
            KeyAction::Release => false,
            _ => return,
        };
        let open = {
            let mut st = self.state.lock().unwrap();
            st.input(hotkeys::key_name(event.key), down);
            st.want_open.take()
        };
        if let Some(want) = open
            && host.mod_screen_open(ID)
        {
            let mut st = self.state.lock().unwrap();
            st.open_screen(want);
            st.swallow_chars = true;
        }
    }

    /// What the server says on Servux' channels, and which channels it has.
    fn client_packet(&self, host: &mut dyn ClientHost, event: &mut mod_api::ClientPacketEvent<'_>) {
        let Some(p) = &event.packet.custom_payload else { return };
        let time = host.client_session().client_level().and_then(|l| l.game_time(&*host)).unwrap_or(0) as i64;
        servux::sync().receive(&p.channel, &p.data, servux::now(), time);
    }

    /// `RenderHandler.updateData`: the lines are rebuilt at most every 50 ms; here once a tick.
    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        let mut st = self.state.lock().unwrap();
        st.load();
        st.screen_before = host.current_screen().is_some();
        if st.screen.as_ref().is_some_and(|s| s.closed) || st.shape_screen.as_ref().is_some_and(|s| s.closed) {
            st.close_screen();
            drop(st);
            host.mod_screen_close(ID);
            st = self.state.lock().unwrap();
        }
        if host.client_session().client_level().is_some()
            && let Some(c) = &mut st.config
        {
            debug::sync(c);
        }
        st.servux(host);
        st.update_overlays(&*host);
        let held_keys = st.keys.pressed.clone();
        if let Some(s) = &mut st.shape_screen {
            s.files.tick(&*host, &held_keys);
        }
        let held = st.previewing() && (st.peek.is_some() || host.current_screen().is_none());
        preview::tick(host, held);
        map::tick(host);
        if std::mem::take(&mut st.toggle_peek) {
            let open = st.peek.is_some();
            let peek = if open || !held { None } else { preview::Peek::take() };
            drop(st);
            if open {
                host.mod_screen_close(ID);
            } else if peek.is_some() && host.mod_screen_open(ID) {
                self.state.lock().unwrap().peek = peek;
            }
            st = self.state.lock().unwrap();
        }
        let time = host.client_session().client_level().and_then(|l| l.game_time(&*host)).unwrap_or(0) as i64;
        if time > 0 {
            // `onClientTickPre` clears the slot the coming tick counts in.
            st.breaks[((time + 1) % 100) as usize] = 0;
        }
        let position = host.camera_entity().and_then(|e| e.position(&*host));
        st.motion = match (position, st.last_position) {
            (Some(p), Some(q)) => [p[0] - q[0], p[1] - q[1], p[2] - q[2]],
            _ => [0.0; 3],
        };
        st.last_position = position;
        if std::mem::take(&mut st.set_reference)
            && let Some(p) = position
        {
            st.reference = p;
            st.message = Some((format!("Set distance reference point to x: {:.2}, y: {:.2}, z: {:.2}", p[0], p[1], p[2]), Instant::now()));
        }
        if st.updated.elapsed().as_millis() < 50 {
            return;
        }
        st.updated = Instant::now();
        let fps = st.fps;
        if host.client_session().client_level().is_some() {
            st.world.update(&*host);
        } else {
            st.world.clear();
        }
        let seed = st.world.seed(&*host);
        let lines = match &st.config {
            Some(c) => info::lines(&*host, c, &info::Tracked { fps, seed, reference: st.reference, motion: st.motion, breaks: st.breaks.iter().sum::<u32>() as f64 / 100.0 * 20.0 }),
            None => Vec::new(),
        };
        st.lines = lines;
        let sort = |name: &str| st.config.as_ref().is_some_and(|c| options::GENERIC.iter().find(|o| o.name == name).is_some_and(|o| o.bool(c)));
        if sort("sortLinesByLength") {
            // `StringHolder.compareTo`: the longest string first.
            let reversed = sort("sortLinesReversed");
            st.lines.sort_by_key(|l| std::cmp::Reverse(l.encode_utf16().count()));
            if reversed {
                st.lines.reverse();
            }
        }
    }

    fn server_started(&self, host: &mut dyn mod_api::ServerHost, _event: &mut mod_api::ServerStartedEvent) {
        *world::SERVER_SEED.lock().unwrap() = host.level("minecraft:overworld").and_then(|level| level.seed(host));
    }

    /// `HudDataManager.onSendChatMessage`.
    fn client_chat(&self, host: &mut dyn ClientHost, event: &mut mod_api::ClientChatEvent<'_>) -> Flow {
        let parts: Vec<&str> = event.message.split_whitespace().collect();
        if !matches!(parts.first(), Some(&("minihud-seed" | "#minihud-seed" | "/minihud-seed"))) {
            return Flow::Continue;
        }
        let mut st = self.state.lock().unwrap();
        let message = match parts.get(1).map(|p| p.parse::<i64>()) {
            Some(Ok(seed)) if parts.len() == 2 => {
                st.world.set(&*host, seed);
                Some(format!("MiniHUD: Set the world seed to '{seed}'"))
            }
            Some(Err(_)) if parts.len() == 2 => Some("Failed to parse the world seed from chat".into()),
            None => Some(match st.world.stored() {
                Some(seed) => format!("The world seed in MiniHUD is currently set to '{seed}'"),
                None => "MiniHUD: World seed is not known".into(),
            }),
            _ => None,
        };
        drop(st);
        if let Some(message) = message {
            let _ = host.show_action_bar(Text::literal(message));
        }
        event.cancelled = true;
        Flow::Cancel
    }

    /// `HudDataManager.onChatMessage`: the seed from `/seed` or `/jed seed`.
    fn client_chat_received(&self, host: &mut dyn ClientHost, event: &mut mod_api::ClientChatReceivedEvent<'_>) -> Flow {
        if let Some(seed) = world::seed_in_chat(event.message) {
            self.state.lock().unwrap().world.set(&*host, seed);
            let _ = host.show_action_bar(Text::literal(format!("MiniHUD: Set the world seed to '{seed}'")));
        }
        Flow::Continue
    }

    /// `RenderHandler.onRenderGameOverlayPost`.
    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
        let mut st = self.state.lock().unwrap();
        st.frames += 1;
        if st.fps_since.elapsed().as_secs() >= 1 {
            st.fps = st.frames;
            st.frames = 0;
            st.fps_since = Instant::now();
        }
        if event.gui_hidden || host.local_player().is_none() {
            return;
        }
        if link::hide_on_chat(host) && host.current_screen().is_some_and(|s| s.id == "chat") {
            return;
        }
        let st = &mut *st;
        let Some(c) = &st.config else { return };
        let draw = &mut *event.batch;
        let [width, height] = draw.size();
        let (width, height) = (width as i32, height as i32);
        let mut ops: Vec<GuiDraw> = Vec::new();
        // `checkScreenWhiteList`: chat and containers with their options.
        let on = |name: &str| options::GENERIC.iter().find(|o| o.name == name).is_some_and(|o| o.bool(c));
        let shown = match host.current_screen() {
            None => true,
            Some(_) if st.peek.is_some() => true,
            // (`LecternScreen` has a menu but is no `AbstractContainerScreen`.)
            Some(s) if s.menu.is_some() => s.id != "lectern" && on("hudDisplayInventory"),
            Some(s) => s.id == "chat" && on("hudDisplayChat"),
        };
        let sneaking = !on("requireSneak") || host.local_player().and_then(|p| p.entity().is_shift_key_down(host)) == Some(true);
        let scale = c.double("Generic", "fontScale", 0.5);
        let alignment = c.string("Generic", "hudAlignment", "top_left");
        let subtitles = if on("offsetSubtitleHud") && on("mainRenderingToggle") && alignment == "bottom_right" {
            -((st.lines.len() as f64 * 11.0 * scale) as i32 - 16)
        } else {
            0
        };
        SUBTITLES.store(subtitles, std::sync::atomic::Ordering::Relaxed);
        if st.rendering(c) && shown && sneaking && st.screen.is_none() {
            let shift = if on("hudStatusEffectsShift") && alignment == "top_right" { potion_offset(host, scale) } else { 0 };
            let block = TextBlock {
                x_off: c.int("Generic", "textPosX", 4) as i32,
                y_off: c.int("Generic", "textPosY", 4) as i32 + shift,
                scale,
                text_color: c.color("Colors", "textColor", 0xffe0e0e0),
                bg_color: c.color("Colors", "textBackgroundColor", 0xa0505050),
                alignment,
                background: c.bool("Generic", "useTextBackground", true),
                shadow: c.bool("Generic", "useFontShadow", false),
            };
            let lines: Vec<(Text, i32)> = st
                .lines
                .iter()
                .map(|l| {
                    let w = draw.text_width(l).round() as i32;
                    (Text::literal(l.clone()), w)
                })
                .collect();
            render::render_text(&block, width, height, lines, &mut ops);
        }
        // MaLiLib's action bar message (`actionbarHudTicks`).
        let ticks = st.malilib.as_ref().map_or(60, |m| m.int("Generic", "actionbarHudTicks", 60));
        if let Some((message, at)) = &st.message
            && at.elapsed().as_millis() < ticks as u128 * 50
        {
            let w = draw.text_width(message).round() as i32;
            let text = Text::literal(message.clone());
            ops.push(GuiDraw::Text { text, x: (width - w) / 2, y: height - 72, color: 0xffff_ffff, shadow: true });
        }
        if !ops.is_empty() {
            let _ = draw.gui_paint(&ops);
        }
        if host.current_screen().is_none() {
            preview::draw(draw, st.previewing());
        }
    }

    /// The keybinds' `cancel` setting: a key that sets off a toggle does not reach the game
    /// (Left Shift+1 does not also pick hotbar slot 1).
    fn key_mapping_pre(&self, host: &mut dyn ClientHost, event: &mut mod_api::KeyMappingPreEvent<'_>) -> Flow {
        if !event.pressed {
            return Flow::Continue;
        }
        let Ok(Some(mapping)) = host.mapping(event.mapping) else { return Flow::Continue };
        let label = host.text_string(&mapping.label).unwrap_or_else(|_| mapping.label.plain());
        let st = self.state.lock().unwrap();
        let Some(c) = &st.config else { return Flow::Continue };
        let toggles = hotkey_options().filter(|o| !NO_CALLBACK.contains(&o.name));
        if malilib::options::cancels(toggles, c, &st.keys.pressed, &label, false) { Flow::Cancel } else { Flow::Continue }
    }

    /// `InputHandler.onMouseScroll`: the slime chunk overlay's height, with its hotkey held.
    fn mouse_scrolling(&self, host: &mut dyn ClientHost, event: &mut mod_api::MouseScrollingEvent) -> Flow {
        let scroll = event.scroll[1];
        if host.current_screen().is_some() || scroll == 0.0 {
            return Flow::Continue;
        }
        let mut st = self.state.lock().unwrap();
        let held = st.config.as_ref().is_some_and(|c| {
            options::RENDERERS.iter().find(|o| o.name == "overlaySlimeChunks").is_some_and(|o| o.bool(c) && !o.keys(c).is_empty() && st.keys.held(o.keys(c)))
        });
        if !held {
            return Flow::Continue;
        }
        st.slime.raise(if scroll < 0.0 { 1.0 } else { -1.0 });
        st.value_changed = true;
        Flow::Cancel
    }

    /// MaLiLib's `onRenderTooltipComponentInsertMiddle` and `...Last`.
    fn item_tooltip(&self, host: &dyn ClientHost, event: &mut mod_api::ItemTooltipEvent<'_>) {
        item_lines::add(host, event.stack, event.lines, event.advanced);
    }

    /// Mouse buttons are keys to MaLiLib (`MOUSE_MIDDLE`).
    fn mouse_button_pre(&self, host: &mut dyn ClientHost, event: &mut mod_api::MouseButtonPreEvent) -> Flow {
        let (name, label) = match event.button {
            0 => ("MOUSE_LEFT".to_string(), "Left Button"),
            1 => ("MOUSE_RIGHT".to_string(), "Right Button"),
            2 => ("MOUSE_MIDDLE".to_string(), "Middle Button"),
            b => (hotkeys::java_name(&format!("MOUSE_{}", b + 1)), ""),
        };
        let (open, cancel) = {
            let mut st = self.state.lock().unwrap();
            st.load();
            let cancel = event.pressed
                && !label.is_empty()
                && host.current_screen().is_none()
                && st.config.as_ref().is_some_and(|c| {
                    malilib::options::cancels(hotkey_options().filter(|o| !NO_CALLBACK.contains(&o.name)), c, &st.keys.pressed, label, false)
                });
            st.input(name, event.pressed);
            (st.want_open.take(), cancel)
        };
        if let Some(want) = open
            && host.mod_screen_open(ID)
        {
            self.state.lock().unwrap().open_screen(want);
        }
        if cancel { Flow::Cancel } else { Flow::Continue }
    }

    fn standalone_models(&self, _context: &mod_api::RegistrationContext, event: &mut mod_api::StandaloneModelsEvent<'_>) {
        event.models.extend(light::models());
    }

    /// `RenderHandler.onRenderWorldLast`.
    fn register_render_pipelines(&self, _context: &mod_api::RegistrationContext, event: &mut mod_api::RegisterRenderPipelinesEvent<'_>) {
        use mod_api::{Identifier, PipelineBlend, RenderPipeline, WorldDepth};
        let id = |name: &str| Identifier::parse(name).expect("a fixed id");
        for (name, depth) in [("minihud:shape", WorldDepth::Tested), ("minihud:shape_through", WorldDepth::ThroughWalls)] {
            let pipeline = RenderPipeline::new(id(name), id(name), PipelineBlend::Translucent, depth)
                .reads_buffer("shapes", shapes::BUFFER_BYTES)
                .optional();
            event.pipelines.push(match depth {
                WorldDepth::Tested => pipeline.writes_depth().reads_scene_depth(),
                _ => pipeline,
            });
        }
        for (name, depth) in [("minihud:mesh", WorldDepth::Tested), ("minihud:mesh_through", WorldDepth::ThroughWalls)] {
            let pipeline = RenderPipeline::new(id(name), id(name), PipelineBlend::Translucent, depth)
                .reads_buffer("head", voxel::HEAD_BYTES)
                .reads_buffer("slots", voxel::SLOT_BYTES)
                .reads_buffer("cells", voxel::CELL_BYTES)
                .optional();
            event.pipelines.push(match depth {
                WorldDepth::Tested => pipeline.writes_depth().reads_scene_depth(),
                _ => pipeline,
            });
        }
        let light = RenderPipeline::new(id("minihud:light"), id("minihud:light"), PipelineBlend::Translucent, WorldDepth::ThroughWalls)
            .textured(mod_api::PipelineTexture::Sprite(id("minihud:block/light_level_numbers")))
            .reads_buffer("light", light::BUFFER_BYTES);
        event.pipelines.push(light.optional());
        let columns = RenderPipeline::new(id("minihud:columns"), id("minihud:columns"), PipelineBlend::Translucent, WorldDepth::Tested);
        event.pipelines.push(columns.reads_buffer("columns", grid::COLUMN_BYTES).optional().writes_depth().reads_scene_depth());
    }

    /// `NotificationUtils`: a change near the camera makes the light level overlay new.
    fn client_block_changed(&self, host: &dyn ClientHost, event: &mut mod_api::ClientBlockChangedEvent<'_>) {
        let mut state = self.state.lock().unwrap();
        state.rods.block_changed(host, [event.pos.x, event.pos.y, event.pos.z], event.new);
        state.chunk_changed(host, event.pos.x >> 4, event.pos.z >> 4);
    }

    fn client_chunk_load(&self, host: &mut dyn ClientHost, event: &mut mod_api::ClientChunkLoadEvent) {
        self.state.lock().unwrap().chunk_changed(&*host, event.chunk[0], event.chunk[1]);
    }

    fn client_player_destroyed_block(&self, host: &mut dyn ClientHost, _event: &mut mod_api::ClientPlayerDestroyedBlockEvent) {
        let time = host.client_session().client_level().and_then(|l| l.game_time(&*host)).unwrap_or(0) as i64;
        self.state.lock().unwrap().breaks[(time.max(0) % 100) as usize] += 1;
    }

    /// `RenderHandler.onRenderTooltipLast`.
    fn render_tooltip_pre(&self, host: &dyn ClientHost, event: &mut mod_api::RenderTooltipPreEvent<'_>) -> Flow {
        if let Some(stack) = event.stack.as_deref() {
            let screen = (event.screen_width, event.screen_height);
            tooltip::draw(host, &mut *event.draw, stack, (event.place.x, event.place.y), screen);
        }
        Flow::Continue
    }

    /// The world spawn, which only the server's side knows.
    fn server_tick(&self, host: &mut dyn mod_api::ServerHost, _event: &mut mod_api::ServerTickEvent<'_>) {
        let spawn = host.level("minecraft:overworld").and_then(|l| l.respawn_data(host)).map(|d| d.pos);
        *overlays::SPAWN.lock().unwrap_or_else(|e| e.into_inner()) = spawn;
        preview::server_tick(host);
        target::server_tick(host);
        villagers::server_tick(host);
    }

    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut mod_api::RenderLevelStageEvent<'_>) {
        if event.stage != mod_api::RenderLevelStage::AfterLevel {
            return;
        }
        let st = self.state.lock().unwrap();
        debug::draw_lava(&mut *event.draw);
        if st.config.as_ref().is_some_and(State::main_on) {
            st.beacon.draw(&mut *event.draw);
            st.light.draw(host, &mut *event.draw);
            st.slime.draw(&mut *event.draw);
            st.region.draw(&mut *event.draw);
            st.structures.draw(&mut *event.draw);
            st.spawn_real.draw(&mut *event.draw);
            st.spawn_player.draw(&mut *event.draw);
            st.biomes.draw(&mut *event.draw);
            st.held_beacon.draw(&mut *event.draw);
            st.ticks_fixed.draw(&mut *event.draw);
            st.ticks_player.draw(&mut *event.draw);
            st.rods.draw(&mut *event.draw);
            let spheres = [st.conduit.spheres(), st.rods.spheres()].concat();
            let meshes = [st.grid.drawn(), st.rods.drawn()].concat();
            st.shapes.draw(host, event.view.camera, &spheres, &meshes, &mut *event.draw);
            st.villagers.draw(host, event.view.camera, event.view.partial_tick, &mut *event.draw);
            st.columns.draw(host, event.view.camera, st.shapes.width, &mut *event.draw);
        }
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut mod_api::ScreenRenderPostEvent<'_>) {
        let mut st = self.state.lock().unwrap();
        st.swallow_chars = false;
        let mouse = event.screen.mouse;
        if let Some(peek) = &st.peek {
            peek.render(host, event.draw, mouse);
        } else if st.shape_screen.is_some() {
            st.on_shapes(host, |s, shapes, c| {
                if s.files.draw(host, event.draw, mouse) {
                    return;
                }
                let picking = s.picking();
                s.render(host, event.draw, if picking { [-1.0; 2] } else { mouse }, shapes, c);
                s.on_picker(shapes, |p, c| p.render(host, event.draw, mouse, c));
            });
        } else {
            st.on_screen(host, |s, c| s.render(host, event.draw, mouse, c));
        }
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        let m = screen::mouse(e.screen.mouse, e.button, e.modifiers);
        let mut st = self.state.lock().unwrap();
        match st.on_shapes(host, |s, shapes, c| {
            if !s.files.click(host, &m) && !s.on_picker(shapes, |p, c| p.mouse_clicked(host, c, &m)) {
                s.mouse_clicked(host, shapes, c, &m);
            }
        }) {
            Some(flow) => flow,
            None => st.on_screen(host, |s, c| s.mouse_clicked(host, c, &m)),
        }
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, _e: &mut mod_api::ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        let mut st = self.state.lock().unwrap();
        st.on_shapes(host, |s, shapes, _| { let _ = s.files.release(host) || s.on_picker(shapes, |p, _| p.mouse_released()); }).unwrap_or_else(|| st.on_screen(host, |s, _| s.mouse_released()))
    }

    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenMouseDraggedPreEvent<'_>) -> Flow {
        let m = screen::mouse(e.screen.mouse, e.button, e.modifiers);
        let mut st = self.state.lock().unwrap();
        match st.on_shapes(host, |s, shapes, _| { let _ = s.files.drag(host, &m) || s.on_picker(shapes, |p, c| p.mouse_dragged(host, c, &m)); }) {
            Some(flow) => flow,
            None => st.on_screen(host, |s, c| s.mouse_dragged(host, c, &m)),
        }
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenMouseScrolledPreEvent<'_>) -> Flow {
        let [_, vertical] = e.scroll;
        let mut st = self.state.lock().unwrap();
        match st.on_shapes(host, |s, _, _| if !s.files.scroll(host, e.screen.mouse, f64::from(vertical)) { s.mouse_scrolled(vertical as f64) }) {
            Some(flow) => flow,
            None => st.on_screen(host, |s, c| s.mouse_scrolled(host, c, vertical as f64)),
        }
    }

    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenKeyPressedPreEvent<'_>) -> Flow {
        let mut st = self.state.lock().unwrap();
        match st.on_shapes(host, |s, shapes, _| {
            if !s.files.key(host, e.key, e.modifiers) && !s.on_picker(shapes, |p, c| p.key_pressed(host, c, e.key, e.modifiers)) {
                s.key_pressed(host, shapes, e.key, e.modifiers);
            }
        }) {
            Some(flow) => flow,
            None => st.on_screen(host, |s, c| s.key_pressed(host, c, e.key, e.modifiers)),
        }
    }

    fn screen_char_typed_pre(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenCharTypedPreEvent<'_>) -> Flow {
        let mut st = self.state.lock().unwrap();
        if st.swallow_chars && host.mod_screen() == Some(ID) {
            return Flow::Cancel;
        }
        match st.on_shapes(host, |s, shapes, _| {
            if !s.files.char(host, e.c) && !s.on_picker(shapes, |p, c| p.char_typed(host, c, e.c)) {
                s.char_typed(host, shapes, e.c);
            }
        }) {
            Some(flow) => flow,
            None => st.on_screen(host, |s, c| s.char_typed(host, c, e.c)),
        }
    }

    /// `GuiBase.onFilesDrop`.
    fn screen_files_dropped(&self, host: &dyn ClientHost, e: &mut mod_api::ScreenFilesDroppedEvent<'_>) {
        self.state.lock().unwrap().on_shapes(host, |s, _, _| s.files.files(host, e.paths));
    }

    fn screen_closing(&self, _host: &dyn ClientHost, _event: &mut mod_api::ScreenClosingEvent<'_>) {
        self.state.lock().unwrap().close_screen();
    }
}
