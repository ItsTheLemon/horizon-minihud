//! `InfoLineContext`'s block entity and entity data: the integrated server reads what the client
//! looks at. The lines are `InfoLine*.parseData` of the `te` and `entity` packages.

use std::sync::Mutex;

use mod_api::{ClientHost, Compound, CrosshairTarget, EntityRef, HostBlockStates, ServerHost, Tag};

use crate::malilib::config::ConfigFile;
use crate::tools::{field, number, string};

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Block([i32; 3]),
    Entity(u32),
}

#[derive(Clone, Default)]
pub struct Data {
    look: Option<Look>,
    /// The entity's type id, the block entity's id.
    kind: String,
    nbt: Vec<(String, Tag)>,
    /// `getFurnaceXpAmount`.
    furnace_xp: i32,
    /// `getTamableOwner`, a player of the level.
    owner: Option<String>,
    /// Movement speed, jump strength and maximum health. Horizon saves only the changed ones, so they come from the live map.
    attributes: [Option<f64>; 3],
    game_time: i64,
}

/// What the server knows of the camera's own surroundings.
#[derive(Clone, Copy, Default)]
pub struct Own {
    pub warden: Option<i32>,
}

#[derive(Clone)]
struct Ask {
    dimension: String,
    look: Option<Look>,
    /// The horse ridden, which its lines prefer.
    vehicle: Option<u32>,
    me: u128,
}

static ASK: Mutex<Option<Ask>> = Mutex::new(None);
/// On a server: the entity looked at, whose own data the game hands over once a tick.
static REMOTE: Mutex<Option<EntityRef>> = Mutex::new(None);
static ANSWER: Mutex<(Option<Data>, Option<Data>, Own)> =
    Mutex::new((None, None, Own { warden: None }));

pub const TARGET_LINES: [&str; 16] = [
    "infoSculkWarningLevel", "infoEntityCopperAging",
    "infoBeeCount", "infoComparatorOutput", "infoFurnaceXp", "infoLookingAtEntity", "infoLookingAtEffects",
    "infoLookingAtPlayerExp", "infoZombieConversion", "infoHorseSpeed", "infoHorseJump", "infoHorseMaxHealth",
    "infoPandaGene", "infoDolphinTreasure", "infoEntityVariant", "infoEntityHomePos",
];

fn get<'a>(data: &'a [(String, Tag)], key: &str) -> Option<&'a Tag> {
    data.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn num(data: &[(String, Tag)], key: &str) -> Option<f64> {
    get(data, key).and_then(number)
}

fn text(data: &[(String, Tag)], key: &str) -> Option<String> {
    get(data, key).and_then(string)
}

/// Called each client tick; `on` while one of the lines is.
pub fn ask(host: &dyn ClientHost, on: bool) {
    let me = host.local_player();
    let ask = on.then_some(me).flatten().map(|me| {
        let look = host.crosshair_target().and_then(|t| match t {
            CrosshairTarget::Block { pos, .. } => Some(Look::Block([pos.x, pos.y, pos.z])),
            CrosshairTarget::Entity { entity, .. } => Some(Look::Entity(entity.id())),
            _ => None,
        });
        let vehicle = me.entity().vehicle(host).map(|v| v.id());
        Ask { dimension: host.dimension().to_string(), look, vehicle, me: me.uuid() }
    });
    let remote = ask.is_some() && !host.client_session().client_server().is_some_and(|s| s.integrated_local);
    let entity = match host.crosshair_target() {
        Some(CrosshairTarget::Entity { entity, .. }) if remote => Some(entity),
        _ => None,
    };
    *REMOTE.lock().unwrap_or_else(|e| e.into_inner()) = entity;
    if remote {
        client_data(host, entity, me.and_then(|m| m.entity().vehicle(host)));
    }
    if ask.is_none() {
        *ANSWER.lock().unwrap_or_else(|e| e.into_inner()) = (None, None, Own::default());
    }
    *ASK.lock().unwrap_or_else(|e| e.into_inner()) = ask;
}

pub fn remote() -> Option<EntityRef> {
    REMOTE.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// The entity as the client has it. What its server never tells reads as Java's fields then do.
pub fn put_remote(entity: EntityRef, nbt: Compound) {
    let mut answer = ANSWER.lock().unwrap_or_else(|e| e.into_inner());
    if SAVED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Some(d) = answer.0.as_mut().filter(|d| d.look == Some(Look::Entity(entity.id()))) {
        d.nbt = nbt
            .iter()
            .map(|(k, v)| (k.to_string_lossy().to_string(), v.clone()))
            .filter(|(k, _)| !matches!(k.as_str(), "Age" | "next_weather_age" | "home_pos" | "home_radius" | "active_effects"))
            .collect();
    }
}

/// Kind and attributes of the entity looked at and of the horse ridden, on a server.
/// Whether the entity's data came from the server's save.
static SAVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `EntityDataManager.getFromBlockEntityCache` and `getFromEntityCache`, asking again when they are old.
pub fn servux_nbt(host: &dyn ClientHost, look: Look) -> Option<Vec<(String, Tag)>> {
    let key = match look {
        Look::Block(pos) => {
            let state = host.client_session().client_level()?.block_state(host, pos)?;
            // `instanceof EntityBlock`
            if host.block_states().has_block_entity(state) != Some(true) {
                return None;
            }
            crate::servux::Key::Block(pos)
        }
        Look::Entity(id) => crate::servux::Key::Entity(id as i32),
    };
    let nbt = crate::servux::sync().get(key, crate::servux::now())?;
    Some(nbt.iter().map(|(k, v)| (k.to_string_lossy(), v.clone())).collect())
}

/// `requestBlockEntity`: the cache (into which TweakerMore's serverDataSyncer puts what it `ask`ed), else the client's
/// own block entity.
pub fn block_nbt(host: &dyn ClientHost, pos: [i32; 3], ask: bool) -> Option<Vec<(String, Tag)>> {
    if let Some(known) = servux_nbt(host, Look::Block(pos)) {
        return Some(known);
    }
    let level = host.client_session().client_level()?;
    let own = host.block_entity(level, pos)?;
    let nbt = ask.then(|| crate::link::synced_block(host, pos)).flatten().or_else(|| own.data(host))?;
    Some(nbt.iter().map(|(k, v)| (k.to_string_lossy(), v.clone())).collect())
}

/// What the client itself knows of the entity looked at on a server.
pub fn client_nbt(id: u32) -> Option<Vec<(String, Tag)>> {
    let answer = ANSWER.lock().unwrap_or_else(|e| e.into_inner());
    answer.0.as_ref().filter(|d| d.look == Some(Look::Entity(id)) && !d.nbt.is_empty()).map(|d| d.nbt.clone())
}

/// The block entity's id by its block.
fn block_kind(block: Option<String>) -> String {
    block.map(|b| if b == "minecraft:bee_nest" { "minecraft:beehive".to_owned() } else { b }).unwrap_or_default()
}

fn client_data(host: &dyn ClientHost, entity: Option<EntityRef>, vehicle: Option<EntityRef>) {
    let read = |e: EntityRef| {
        let kind = e.kind(host)?.id(host).to_string();
        // `host.living` knows only the player here: the rest is what the server's packets said.
        let seen = crate::packets::seen(e.id()).attributes;
        let attributes = std::array::from_fn(|i| {
            host.living(e).and_then(|l| l.attribute_value(host, crate::packets::ATTRIBUTES[i])).or(seen[i])
        });
        Some(Data { look: Some(Look::Entity(e.id())), kind, attributes, ..Data::default() })
    };
    let (mut data, mut vehicle) = (entity.and_then(read), vehicle.and_then(read));
    if data.is_none()
        && let Some(CrosshairTarget::Block { pos, .. }) = host.crosshair_target()
    {
        let look = Look::Block([pos.x, pos.y, pos.z]);
        let at = [pos.x, pos.y, pos.z];
        let block = host.client_session().client_level().and_then(|l| l.block_state(host, at)).map(|s| s.block().id(host).to_string());
        let block = block_kind(block);
        // TweakerMore's `RenderHandlerMixin` asks for hives only.
        data = block_nbt(host, at, path(&block) == "beehive").map(|nbt| {
            // The game's own query leaves the id out.
            let kind = text(&nbt, "id").unwrap_or(block);
            let mut d = Data { look: Some(look), kind, nbt, ..Data::default() };
            if d.kind.ends_with("furnace") || d.kind.ends_with("smoker") {
                d.furnace_xp = used_xp(&d.nbt, |id| crate::servux::sync().experience(id));
            }
            d
        });
    }
    // What Servux or the tag query said of them is the whole save.
    let mut known = false;
    for (i, d) in [&mut data, &mut vehicle].into_iter().enumerate() {
        if let Some(d) = d
            && let Some(look @ Look::Entity(_)) = d.look
            && let Some(nbt) = servux_nbt(host, look)
        {
            d.nbt = nbt;
            known |= i == 0;
        }
    }
    let time = host.client_session().client_level().and_then(|l| l.game_time(host)).unwrap_or(0) as i64;
    if let Some(d) = &mut data {
        d.game_time = time;
    }
    SAVED.store(known, std::sync::atomic::Ordering::Relaxed);
    let mut answer = ANSWER.lock().unwrap_or_else(|e| e.into_inner());
    if let (Some(new), Some(old)) = (&mut data, &mut answer.0)
        && new.look == old.look
        && new.nbt.is_empty()
    {
        new.nbt = std::mem::take(&mut old.nbt);
    }
    *answer = (data, vehicle, Own::default());
}

fn entity_data(host: &mut dyn ServerHost, id: u32) -> Option<Data> {
    let entity = host.entity(id)?;
    let kind = entity.kind(host)?.id(host).to_string();
    let nbt = entity.nbt(host)?.iter().map(|(k, v)| (k.to_string_lossy().to_string(), v.clone())).collect();
    let nbt: Vec<(String, Tag)> = nbt;
    let owner = match get(&nbt, "Owner") {
        Some(Tag::IntArray(u)) if u.len() == 4 => {
            let id = u.iter().fold(0u128, |id, v| id << 32 | *v as u32 as u128);
            let player = host.players().server_players().into_iter().find(|p| p.uuid() == id);
            player.and_then(|p| p.entity().name(host))
        }
        _ => None,
    };
    let attributes = ["movement_speed", "jump_strength", "max_health"]
        .map(|name| host.living(entity).and_then(|l| l.attribute_value(host, &format!("minecraft:{name}"))));
    Some(Data { look: Some(Look::Entity(id)), kind, nbt, owner, attributes, ..Data::default() })
}

pub fn server_tick(host: &mut dyn ServerHost) {
    let Some(ask) = ASK.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
    let Some(level) = host.level(&ask.dimension) else { return };
    let mut data = match ask.look {
        Some(Look::Block(pos)) => host.block_entity(level, pos).and_then(|be| be.data(host)).map(|nbt| {
            let nbt: Vec<(String, Tag)> = nbt.iter().map(|(k, v)| (k.to_string_lossy().to_string(), v.clone())).collect();
            // The data comes without its id, as `saveWithoutMetadata` leaves it out.
            let kind = text(&nbt, "id").unwrap_or_else(|| block_kind(level.block_state(host, pos).map(|s| s.block().id(host).to_string())));
            Data { look: ask.look, kind, nbt, ..Data::default() }
        }),
        Some(Look::Entity(id)) => entity_data(host, id),
        None => None,
    };
    if let (Some(_), Some(look)) = (&data, ask.look) {
        remember(look);
    }
    if let Some(d) = &mut data {
        d.game_time = level.game_time(host).unwrap_or(0) as i64;
        if d.kind.ends_with("furnace") || d.kind.ends_with("smoker") {
            d.furnace_xp = furnace_xp(host, &d.nbt);
        }
    }
    let vehicle = ask.vehicle.and_then(|id| entity_data(host, id));
    let player = host.players().server_players().into_iter().find(|p| p.uuid() == ask.me);
    let own = Own {
        warden: player.and_then(|p| p.warden_warning_level(host)),
    };
    *ANSWER.lock().unwrap_or_else(|e| e.into_inner()) = (data, vehicle, own);
}

/// What the last answers were about, and when: `EntityDataCache`.
static CACHE: Mutex<Vec<(Look, std::time::Instant)>> = Mutex::new(Vec::new());

/// The cached block entities and entities.
pub fn cached(c: &ConfigFile) -> (usize, usize) {
    let seconds = crate::options::GENERIC.iter().find(|o| o.name == "entityDataSyncCacheTimeout").map_or(2.0, |o| o.double(c));
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|e| e.1.elapsed().as_secs_f64() <= seconds);
    let blocks = cache.iter().filter(|e| matches!(e.0, Look::Block(_))).count();
    (blocks, cache.len() - blocks)
}

fn remember(look: Look) {
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|e| e.0 != look && e.1.elapsed().as_secs() < 60);
    cache.push((look, std::time::Instant::now()));
}

pub fn own() -> Own {
    ANSWER.lock().unwrap_or_else(|e| e.into_inner()).2
}

/// `MiscUtils.getFurnaceXpAmount`: each used recipe's experience times its count, from the recipe files.
fn furnace_xp(host: &dyn ServerHost, nbt: &[(String, Tag)]) -> i32 {
    used_xp(nbt, |id| {
        ["minecraft:smelting", "minecraft:blasting", "minecraft:smoking"]
            .iter()
            .find_map(|kind| host.recipes_of_type(kind).iter().find(|r| r.id == id).and_then(|r| r.experience))
            .map(f64::from)
    })
}
fn used_xp(nbt: &[(String, Tag)], experience: impl Fn(&str) -> Option<f64>) -> i32 {
    let Some(Tag::Compound(used)) = get(nbt, "RecipesUsed") else { return -1 };
    if used.iter().next().is_none() {
        return -1;
    }
    let mut xp = 0.0;
    for (id, count) in used.iter() {
        let id = id.to_string_lossy().to_string();
        if let Some(each) = experience(&id) {
            xp += number(count).unwrap_or(0.0) * each;
        }
    }
    xp as i32
}

/// `DurationFormatUtils` as `DurationFormat` picks it.
pub fn duration(c: &ConfigFile, ms: i64) -> String {
    if ms < 1 {
        return format!("Invalid Duration [{ms}]");
    }
    let hms = |hours: i64| format!("{:02}:{:02}:{:02}.{:03}", hours, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
    match c.string("Generic", "durationFormatType", "pretty") {
        "regular" => hms(ms / 3_600_000),
        "pretty" => {
            // `formatDurationWords(duration, true, true)`: leading and trailing zero elements dropped.
            let parts = [(ms / 86_400_000, "day"), (ms / 3_600_000 % 24, "hour"), (ms / 60_000 % 60, "minute"), (ms / 1000 % 60, "second")];
            let first = parts.iter().position(|p| p.0 != 0).unwrap_or(3);
            let last = parts.iter().rposition(|p| p.0 != 0).unwrap_or(3);
            let words: Vec<String> = parts[first..=last]
                .iter()
                .map(|(n, unit)| format!("{n} {unit}{}", if *n == 1 { "" } else { "s" }))
                .collect();
            words.join(" ")
        }
        _ => pattern(c.string("Generic", "durationFormatString", "HH:mm:ss.SSS"), ms),
    }
}

/// `DurationFormatUtils.formatDuration(ms, format, true)`: a unit takes what the larger units in the format leave.
fn pattern(format: &str, ms: i64) -> String {
    let format = if format.is_empty() { "'P'yyyy'Y'M'M'd'DT'H'H'm'M's.SSS'S'" } else { format };
    let mut tokens: Vec<(char, usize)> = Vec::new();
    let mut quoted = false;
    for ch in format.chars() {
        if ch == '\'' {
            quoted = !quoted;
        } else if !quoted && "yMdHmsS".contains(ch) {
            match tokens.last_mut() {
                Some((last, n)) if *last == ch => *n += 1,
                _ => tokens.push((ch, 1)),
            }
        } else {
            tokens.push(('\'', ch as usize));
        }
    }
    let mut left = ms;
    let mut values = std::collections::HashMap::new();
    for (unit, size) in [('d', 86_400_000), ('H', 3_600_000), ('m', 60_000), ('s', 1000), ('S', 1)] {
        if tokens.iter().any(|t| t.0 == unit) {
            values.insert(unit, left / size);
            left %= size;
        }
    }
    tokens
        .iter()
        .map(|(unit, n)| match unit {
            '\'' => char::from_u32(*n as u32).unwrap_or(' ').to_string(),
            _ => format!("{:0n$}", values.get(unit).copied().unwrap_or(0), n = *n),
        })
        .collect()
}

const DYES: [&str; 16] = [
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue",
    "brown", "green", "red", "black",
];

fn path(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, p)| p)
}

/// The lines of toggle `name`.
pub fn lines(host: &dyn ClientHost, c: &ConfigFile, name: &str) -> Vec<String> {
    let answer = ANSWER.lock().unwrap_or_else(|e| e.into_inner());
    let current = match host.crosshair_target() {
        Some(CrosshairTarget::Block { pos, .. }) => Some(Look::Block([pos.x, pos.y, pos.z])),
        Some(CrosshairTarget::Entity { entity, .. }) => Some(Look::Entity(entity.id())),
        _ => None,
    };
    let looked = answer.0.as_ref().filter(|d| d.look == current);
    // `parseBlockEnt`: a client's own hive holds no bees.
    if name == "infoBeeCount"
        && answer.0.is_none()
        && let Some(Look::Block(pos)) = current
        && !host.client_session().client_server().is_some_and(|s| s.integrated_local)
        && host.client_session().client_level().and_then(|l| l.block_state(host, pos)).is_some_and(|s| {
            matches!(path(&s.block().id(host).to_string()), "beehive" | "bee_nest")
        })
    {
        return vec!["Bees: \u{a7}b0\u{a7}r".into()];
    }
    let is_horse = |d: &&Data| {
        ["horse", "donkey", "mule", "camel", "llama", "camel_husk"].iter().any(|k| path(&d.kind).ends_with(k))
    };
    let Some(d) = (if name.starts_with("infoHorse") {
        answer.1.as_ref().filter(is_horse).or(looked.filter(is_horse))
    } else {
        looked
    }) else {
        return Vec::new();
    };
    let n = &d.nbt;
    let kind = path(&d.kind);
    let type_name = host.translate(&format!("entity.minecraft.{kind}")).unwrap_or_else(|| kind.to_string());
    let one = |line: Option<String>| line.into_iter().collect::<Vec<_>>();
    match name {
        "infoBeeCount" if kind == "beehive" => {
            let count = match get(n, "bees") {
                Some(Tag::List(l)) => l.len(),
                _ => 0,
            };
            let flower = match get(n, "flower_pos") {
                Some(Tag::IntArray(p)) if p.len() == 3 && p.iter().any(|v| *v != 0) => format!(" [flower {}, {}, {}]", p[0], p[1], p[2]),
                _ => String::new(),
            };
            vec![format!("Bees: \u{a7}b{count}\u{a7}r{flower}")]
        }
        "infoComparatorOutput" if kind == "comparator" => {
            one(num(n, "OutputSignal").filter(|v| *v > 0.0).map(|v| format!("Comparator Output: \u{a7}c\u{a7}l{v}\u{a7}r")))
        }
        "infoFurnaceXp" => one((d.furnace_xp > 0).then(|| format!("Furnace XP: \u{a7}b{}", d.furnace_xp))),
        "infoLookingAtPlayerExp" if kind == "player" => {
            let level = num(n, "XpLevel").unwrap_or(0.0);
            one((level > 0.0).then(|| {
                // `parseData` hands the bare progress over, and 100 times the total.
                let (total, progress) = (num(n, "XpTotal").unwrap_or(-1.0), num(n, "XpP").unwrap_or(0.0));
                format!("Target Experience: {level} / {progress:.2}% (total {})", 100.0 * total)
            }))
        }
        "infoZombieConversion" => {
            let timer = match kind {
                "zombie_villager" => num(n, "ConversionTime"),
                "zombie" => num(n, "DrownedConversionTime"),
                "skeleton" => num(n, "StrayConversionTime"),
                _ => None,
            };
            one(timer.filter(|t| *t > 0.0).map(|t| format!("{type_name} conversion in: {}", duration(c, t as i64 / 20 * 1000))))
        }
        "infoHorseSpeed" => one(d.attributes[0].filter(|v| *v > 0.0).map(|v| {
            format!("{type_name} Speed: \u{a7}b{:.3}\u{a7}r m/s", v * 43.171815466666658 - 0.000000339999999)
        })),
        "infoHorseJump" => one(d.attributes[1].filter(|v| *v > 0.0).map(|v| {
            let velocity = -0.09333 * v * v + 1.05367 * v + 0.01177;
            format!("{type_name} Jump: \u{a7}b{:.3}\u{a7}r m", velocity * velocity / 0.16)
        })),
        "infoHorseMaxHealth" => one(d.attributes[2].filter(|v| *v > 0.0).map(|v| format!("{type_name} Max Health: \u{a7}b{v:.0}\u{a7}r \u{2764}"))),
        "infoPandaGene" if kind == "panda" => ["MainGene", "HiddenGene"]
            .iter()
            .zip(["main_gene", "hidden_gene"])
            .filter_map(|(key, label)| {
                let gene = text(n, key)?;
                let recessive = matches!(gene.as_str(), "brown" | "weak");
                Some(crate::lang::gene(label, &gene, recessive))
            })
            .collect(),
        "infoDolphinTreasure" if kind == "dolphin" => {
            let dry = num(n, "Moistness").unwrap_or(0.0) as i64;
            match dry {
                1.. => vec![format!("Dolphin: \u{a7}e{} remains\u{a7}r", duration(c, dry / 20 * 1000))],
                ..=-1 => vec![format!("Dolphin: \u{a7}c{} elapsed\u{a7}r", duration(c, -dry / 20 * 1000))],
                0 => Vec::new(),
            }
        }
        "infoEntityHomePos" => {
            let radius = num(n, "home_radius").unwrap_or(-1.0) as i64;
            match get(n, "home_pos") {
                Some(Tag::IntArray(p)) if p.len() == 3 && radius != -1 => {
                    vec![format!("Home Position: \u{a7}b{}, {}, {}\u{a7}r / Radius: \u{a7}b{radius}", p[0], p[1], p[2])]
                }
                _ => Vec::new(),
            }
        }
        "infoLookingAtEffects" => {
            let Some(Tag::List(list)) = get(n, "active_effects") else { return Vec::new() };
            list.iter()
                .filter_map(|e| {
                    let id = field(e, "id").and_then(string)?;
                    let ticks = field(e, "duration").and_then(number).unwrap_or(0.0) as i64;
                    let amplifier = field(e, "amplifier").and_then(number).unwrap_or(0.0) as i64;
                    let effect = host.translate(&format!("effect.{}", id.replace(':', "."))).unwrap_or(id);
                    let amplifier = if amplifier > 0 { format!("x{} / ", amplifier + 1) } else { String::new() };
                    let left = match ticks {
                        -1 => "INF".to_string(),
                        1.. => duration(c, ticks / 20 * 1000),
                        _ => return None,
                    };
                    Some(format!("Status Effect: {effect} / {amplifier}{left} remaining"))
                })
                .collect()
        }
        "infoEntityVariant" => one(variant(host, kind, n)),
        "infoEntityCopperAging" if kind == "copper_golem" => {
            let state = text(n, "weather_state").unwrap_or_else(|| "unaffected".into());
            let age = num(n, "next_weather_age").map_or(-1, |v| v as i64);
            vec![crate::lang::copper(c, &state, age, d.game_time)]
        }
        _ => Vec::new(),
    }
}

fn variant(host: &dyn ClientHost, kind: &str, n: &[(String, Tag)]) -> Option<String> {
    let dye = |key: &str, default: usize| DYES[num(n, key).map_or(default, |v| v as usize).min(15)];
    let int = |key: &str| num(n, key).map(|v| v as i64);
    let id = |key: &str| text(n, key).map(|v| path(&v).to_string());
    let plain = |label: &str, value: Option<String>| value.map(|v| format!("{label}: \u{a7}b{v}\u{a7}r"));
    let pick = |names: &[&str], i: Option<i64>| names.get(i.unwrap_or(0).max(0) as usize).or(names.first()).map(|s| s.to_string());
    match kind {
        "axolotl" => plain("Axolotl Color", pick(&["lucy", "wild", "gold", "cyan", "blue"], int("Variant"))),
        "cat" => id("variant").map(|v| format!("Cat Variant: \u{a7}b{v}\u{a7}r ({} collar)", dye("CollarColor", 14))),
        "cow" => plain("Cow Variant", id("variant")),
        "chicken" => plain("Chicken Variant", id("variant")),
        "mooshroom" => plain("Mooshroom Variant", id("Type")),
        "fox" => plain("Fox Variant", id("Type")),
        "frog" => plain("Frog Variant", id("variant")),
        "pig" => plain("Pig Variant", id("variant")),
        "zombie_nautilus" => plain("Nautilus Variant", id("variant")),
        "salmon" => plain("Salmon Variant", id("type")),
        "sheep" => plain("Sheep Color", Some(dye("Color", 0).to_string())),
        "parrot" => plain("Parrot Variant", pick(&["red_blue", "blue", "green", "yellow_blue", "gray"], int("Variant"))),
        "rabbit" => plain("Rabbit Variant", match int("RabbitType") {
            Some(99) => Some("evil".into()),
            i => pick(&["brown", "white", "black", "white_splotched", "gold", "salt"], i),
        }),
        "horse" => {
            let v = int("Variant").unwrap_or(0);
            let color = pick(&["white", "creamy", "chestnut", "brown", "black", "gray", "dark_brown"], Some(v & 0xff))?;
            let marks = pick(&["none", "white", "white_field", "white_dots", "black_dots"], Some(v >> 8 & 0xff))?;
            Some(format!("Horse Variant: \u{a7}b{color}\u{a7}r / \u{a7}d{marks}\u{a7}r"))
        }
        "llama" | "trader_llama" => {
            let v = pick(&["creamy", "white", "brown", "gray"], int("Variant"))?;
            Some(format!("Llama Variant: \u{a7}b{v}\u{a7}r, Strength: \u{a7}d\u{a7}l{}\u{a7}r", int("Strength").unwrap_or(0)))
        }
        "tropical_fish" => {
            const PATTERNS: [[&str; 6]; 2] = [
                ["kob", "sunstreak", "snooper", "dasher", "brinely", "spotty"],
                ["flopper", "stripey", "glitter", "blockfish", "betty", "clayfish"],
            ];
            let v = int("Variant").unwrap_or(0);
            let pattern = PATTERNS[(v & 1) as usize][(v >> 8 & 0xff).min(5) as usize];
            let color = |shift: i64| DYES[(v >> shift & 0xff).min(15) as usize];
            Some(format!("Tropical Fish Variant: \u{a7}b{pattern}\u{a7}r [\u{a7}e\u{a7}l{}\u{a7}r/\u{a7}d{}\u{a7}r]", color(16), color(24)))
        }
        "wolf" => {
            let (v, collar) = (id("variant")?, dye("CollarColor", 14));
            Some(match id("sound_variant") {
                Some(sound) => format!("Wolf Variant: \u{a7}b{v}\u{a7}r / \u{a7}d{sound}\u{a7}r ({collar} collar)"),
                None => format!("Wolf Variant: \u{a7}b{v}\u{a7}r ({collar} collar)"),
            })
        }
        "painting" => {
            let key = format!("painting.{}", text(n, "variant")?.replace(':', "."));
            match (host.translate(&format!("{key}.title")), host.translate(&format!("{key}.author"))) {
                (Some(t), Some(a)) => Some(format!("Painting Variant: \u{a7}b\u{a7}l{t}\u{a7}r by \u{a7}e\u{a7}l{a}\u{a7}r")),
                (Some(t), None) => Some(format!("Painting Variant: \u{a7}b\u{a7}l{t}\u{a7}r")),
                (None, Some(a)) => Some(format!("Painting Variant: by \u{a7}e\u{a7}l{a}\u{a7}r")),
                _ => None,
            }
        }
        _ => None,
    }
}

/// `InfoLineLookingAtEntity`: the client's own entity, with the server's data for the rest.
pub fn looking_at_entity(host: &dyn ClientHost, c: &ConfigFile) -> Option<String> {
    let Some(CrosshairTarget::Entity { entity, .. }) = host.crosshair_target() else { return None };
    let answer = ANSWER.lock().unwrap_or_else(|e| e.into_inner());
    let kind = entity.kind(host)?.id(host).to_string();
    let label = entity
        .custom_name(host)
        .ok()
        .flatten()
        .map(|t| t.plain())
        .or_else(|| entity.name(host))
        .unwrap_or_else(|| host.translate(&format!("entity.{}", kind.replace(':', "."))).unwrap_or(kind));
    // Health is always the client's own: the server's might not be timely.
    let seen = crate::packets::seen(entity.id());
    let living = host.living(entity).and_then(|l| Some((l.health(host)?, l.max_health(host)?)));
    let living = living.or_else(|| {
        let max = seen.attributes[2]? as f32;
        Some((seen.health.unwrap_or(max), max))
    });
    let Some((health, max)) = living else { return Some(format!("Entity: {label}")) };
    let mut line = format!("Entity: {label} - HP: {health:.1} / {max:.1}");
    let Some(d) = answer.0.as_ref().filter(|d| d.look == Some(Look::Entity(entity.id()))) else { return Some(line) };
    let n = &d.nbt;
    let owner = d.owner.clone().or_else(|| {
        let Some(Tag::IntArray(u)) = get(n, "Owner") else { return None };
        let id = u.iter().fold(0u128, |id, v| id << 32 | *v as u32 as u128);
        host.player(id)?.entity().name(host)
    });
    if let Some(owner) = owner {
        line += &format!(" - Owner: {owner}");
    }
    let locked = num(n, "AgeLocked").is_some_and(|v| v != 0.0);
    let age = num(n, "Age").unwrap_or(0.0) as i64;
    if !locked && age < -1 {
        line += &format!(" [{} remaining]", duration(c, -age * 50));
    } else if locked {
        line += " [\u{a7}6\u{a7}lAge Locked\u{a7}r]";
    }
    Some(line)
}
