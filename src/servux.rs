//! What a server tells MiniHUD: Servux' three channels (`ServuxStructuresHandler`, `ServuxEntitiesHandler`,
//! `ServuxHudHandler` with their packets) and the vanilla tag query for operators (`entityDataSyncBackup`), kept by
//! `DataStorage`, `EntityDataManager` and `HudDataManager`. Nothing goes out on a channel the server has not announced.
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::Instant;

use mod_api::{Compound, Tag};

use crate::server::Structure;
use crate::tools::{field, number, string};

pub const STRUCTURES: usize = 0;
pub const ENTITIES: usize = 1;
pub const HUD: usize = 2;
const CHANNELS: [&str; 3] = ["servux:structures", "servux:entity_data", "servux:hud_metadata"];
const PROTOCOLS: [i32; 3] = [3, 2, 3];
/// The packet that says goodbye: `PACKET_C2S_STRUCTURES_UNREGISTER`, `PACKET_C2S_UNREGISTER_REPLY`.
const UNREGISTER: [i32; 3] = [4, 7, 9];
/// `PACKET_C2S_STRUCTURES_REGISTER`, `PACKET_C2S_METADATA_REQUEST`.
const REQUEST: [i32; 3] = [3, 2, 2];
const MAX_FAILURES: u32 = 2;
/// The Java shares one counter with the game's own queries and the other mods; here each has its own range.
const FIRST_QUERY: i32 = 0x1000_0000;
/// `PacketSplitter.DEFAULT_MAX_RECEIVE_SIZE_S2C`
const MAX_WHOLE: usize = 16_777_216;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    Block([i32; 3]),
    Entity(i32),
}
/// A packet for the server.
#[derive(Clone, PartialEq, Debug)]
pub enum Out {
    Payload(&'static str, Vec<u8>),
    Query(i32, Key),
}
/// `NetworkState`, as the message a player can switch on in MaLiLib.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Note {
    Connected,
    Disconnected,
    Mismatch(u32),
    Error(u32),
}

/// The settings the Java reads, once a tick.
#[derive(Clone, Default)]
pub struct Settings {
    /// Structure overlay, `entityDataSync`, `hudDataSync`.
    pub on: [bool; 3],
    pub backup: bool,
    /// Seconds.
    pub refresh: f32,
    pub timeout: f32,
    pub rate: i32,
    /// The TPS and mob cap lines.
    pub loggers: [bool; 2],
}

/// One handler: its receiver, its `NetworkStateTracker`, its half read message.
#[derive(Default)]
struct Link {
    receiver: bool,
    connected: bool,
    errors: u32,
    mismatches: u32,
    locked: bool,
    asked: u64,
    reading: Option<(usize, Vec<u8>)>,
}
impl Link {
    fn failures(&self) -> u32 {
        self.errors + self.mismatches
    }
    fn reset(&mut self) {
        let receiver = self.receiver;
        *self = Link { receiver, ..Link::default() };
    }
}

#[derive(Clone, Copy, Default)]
pub struct Weather {
    /// Clear, rain, thunder.
    pub time: [i32; 3],
    pub raining: bool,
    pub thundering: bool,
}
#[derive(Clone, Copy)]
pub struct Ticks {
    pub mspt: f64,
    pub tps: f64,
    pub frozen: bool,
    pub sprinting: bool,
}

pub struct Sync {
    links: [Link; 3],
    offered: HashSet<String>,
    out: Vec<Out>,
    pub notes: Vec<Note>,
    settings: Settings,
    versions: [String; 3],
    // DataStorage
    timeout: i32,
    structures: Vec<(Structure, i64)>,
    // EntityDataManager
    cache: HashMap<Key, (u64, Compound)>,
    requested: HashMap<Key, u64>,
    queue: VecDeque<Key>,
    transactions: HashMap<i32, Key>,
    transaction: i32,
    check_op: bool,
    op: bool,
    op_check: u64,
    // HudDataManager
    pub seed: Option<i64>,
    pub spawn: Option<(String, [i32; 3])>,
    weather: Option<Weather>,
    ticks: Option<Ticks>,
    caps: HashMap<String, [(i32, i32); 8]>,
    recipes: HashMap<String, f64>,
}
impl Default for Sync {
    fn default() -> Self {
        Sync {
            links: Default::default(),
            offered: HashSet::new(),
            out: Vec::new(),
            notes: Vec::new(),
            settings: Settings::default(),
            versions: Default::default(),
            timeout: -1,
            structures: Vec::new(),
            cache: HashMap::new(),
            requested: HashMap::new(),
            queue: VecDeque::new(),
            transactions: HashMap::new(),
            transaction: FIRST_QUERY - 1,
            check_op: false,
            op: false,
            op_check: 0,
            seed: None,
            spawn: None,
            weather: None,
            ticks: None,
            caps: HashMap::new(),
            recipes: HashMap::new(),
        }
    }
}
static SYNC: LazyLock<Mutex<Sync>> = LazyLock::new(Mutex::default);
static START: LazyLock<Instant> = LazyLock::new(Instant::now);
pub fn sync() -> MutexGuard<'static, Sync> {
    SYNC.lock().unwrap_or_else(|e| e.into_inner())
}
/// Milliseconds, never 0.
pub fn now() -> u64 {
    START.elapsed().as_millis() as u64 + 1
}

// ---- the bytes

/// The packet's id and body.
pub fn packet(o: &Out) -> (&'static str, Vec<u8>) {
    let mut b = Vec::new();
    match o {
        Out::Payload(channel, data) => {
            varint(&mut b, channel.len() as i32);
            b.extend(channel.bytes());
            b.extend(data);
            ("minecraft:custom_payload", b)
        }
        Out::Query(id, Key::Block(p)) => {
            varint(&mut b, *id);
            b.extend(pack(*p).to_be_bytes());
            ("minecraft:block_entity_tag_query", b)
        }
        Out::Query(id, Key::Entity(e)) => {
            varint(&mut b, *id);
            varint(&mut b, *e);
            ("minecraft:entity_tag_query", b)
        }
    }
}

fn varint(out: &mut Vec<u8>, v: i32) {
    let mut v = v as u32;
    while v & !0x7f != 0 {
        out.push((v & 0x7f | 0x80) as u8);
        v >>= 7;
    }
    out.push(v as u8);
}
fn read_varint(b: &mut &[u8]) -> Option<i32> {
    let mut v = 0u32;
    for i in 0..5 {
        let (first, rest) = b.split_first()?;
        *b = rest;
        v |= u32::from(first & 0x7f) << (7 * i);
        if first & 0x80 == 0 {
            return Some(v as i32);
        }
    }
    None
}
fn take<const N: usize>(b: &mut &[u8]) -> Option<[u8; N]> {
    let (a, rest) = b.split_first_chunk::<N>()?;
    *b = rest;
    Some(*a)
}
/// `BlockPos.asLong`
fn pack(p: [i32; 3]) -> i64 {
    (i64::from(p[0]) & 0x3ff_ffff) << 38 | (i64::from(p[2]) & 0x3ff_ffff) << 12 | i64::from(p[1]) & 0xfff
}
fn unpack(v: i64) -> [i32; 3] {
    [(v >> 38) as i32, (v << 52 >> 52) as i32, (v << 26 >> 38) as i32]
}
/// `FriendlyByteBuf.writeNbt`: the root has no name.
fn network(c: Tag) -> Vec<u8> {
    c.to_network_bytes().unwrap_or_else(|_| vec![0])
}
fn read_network(b: &[u8]) -> Option<Tag> {
    if b.first() == Some(&0) { Some(empty()) } else { Tag::from_network_bytes(b, None).ok().map(|t| t.0) }
}
fn empty() -> Tag {
    Tag::compound(Vec::<(&str, Tag)>::new())
}
/// `DataByteBufUtils.toByteBuf`: a length, then the gzipped compound with its (empty) name. An empty one is an end tag.
fn data(c: Tag) -> Vec<u8> {
    let plain = match &c {
        Tag::Compound(k) if k.iter().next().is_some() => [&[10, 0, 0], &network(c)[1..]].concat(),
        _ => vec![0],
    };
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let packed = e.write_all(&plain).and_then(|()| e.finish()).unwrap_or_default();
    [&(packed.len() as u32).to_be_bytes()[..], &packed].concat()
}
/// `DataByteBufUtils.fromByteBuf`
fn read_data(b: &mut &[u8]) -> Option<Tag> {
    let n = u32::from_be_bytes(take::<4>(b)?) as usize;
    let whole = b.get(..n)?;
    *b = &b[n..];
    let mut plain = Vec::new();
    if whole.starts_with(&[0x1f, 0x8b]) {
        // No more than a message may hold, whatever it claims.
        flate2::read::MultiGzDecoder::new(whole).take(MAX_WHOLE as u64 * 8).read_to_end(&mut plain).ok()?;
    } else {
        plain.extend(whole);
    }
    match plain.first()? {
        0 => Some(empty()),
        10 => {
            let name = usize::from(u16::from_be_bytes([*plain.get(1)?, *plain.get(2)?]));
            read_network(&[&[10], plain.get(3 + name..)?].concat())
        }
        _ => None,
    }
}
fn int(t: &Tag, key: &str) -> Option<i32> {
    match field(t, key)? {
        Tag::Int(v) => Some(*v),
        _ => None,
    }
}
fn flag(t: &Tag, key: &str) -> Option<bool> {
    match field(t, key)? {
        Tag::Byte(v) => Some(*v != 0),
        _ => None,
    }
}
fn list<'a>(t: &'a Tag, key: &str) -> &'a [Tag] {
    match field(t, key) {
        Some(Tag::List(l)) => l,
        _ => &[],
    }
}
/// `StructureData.fromStructureStartTag`
fn structure(t: &Tag) -> Option<Structure> {
    let name = string(field(t, "id")?)?;
    if !matches!(field(t, "Children"), Some(Tag::List(_))) {
        return None;
    }
    let mut parts = Vec::new();
    for p in list(t, "Children") {
        let Some(Tag::IntArray(b)) = field(p, "BB") else { return None };
        parts.push(<[i32; 6]>::try_from(&b[..]).ok()?);
    }
    let mut main = *parts.first()?;
    for p in &parts {
        for i in 0..3 {
            main[i] = main[i].min(p[i]);
            main[i + 3] = main[i + 3].max(p[i + 3]);
        }
    }
    if flag(t, "ExpandBox") == Some(true) {
        for i in 0..3 {
            main[i] -= 12;
            main[i + 3] += 12;
        }
    }
    Some(Structure { name, main, parts })
}

impl Sync {
    /// `sendPlayPayload`: false where Fabric's `canSend` is.
    fn payload(&mut self, channel: usize, body: Vec<u8>) -> bool {
        let offered = self.offered.contains(CHANNELS[channel]);
        if offered {
            self.out.push(Out::Payload(CHANNELS[channel], body));
        }
        offered
    }
    /// `encodeClientData`
    fn send(&mut self, channel: usize, kind: i32, body: &[u8]) {
        if self.links[channel].failures() > MAX_FAILURES {
            return;
        }
        let mut b = Vec::with_capacity(body.len() + 1);
        varint(&mut b, kind);
        b.extend(body);
        if !self.payload(channel, b) {
            // `tickFailures`
            self.links[channel].errors += 1;
            if self.links[channel].failures() > MAX_FAILURES {
                self.links[channel].locked = true;
                self.receiver(channel, false);
                self.packet_failure(channel);
            }
        }
    }
    /// `registerPlayReceiver` and its opposite. Fabric tells the server; here only one that has the channel itself.
    fn receiver(&mut self, channel: usize, on: bool) {
        if self.links[channel].receiver != on && self.offered.contains(CHANNELS[channel]) {
            self.links[channel].receiver = on;
            self.out.push(Out::Payload(if on { "minecraft:register" } else { "minecraft:unregister" }, CHANNELS[channel].into()));
        }
    }
    /// `onPacketFailure`
    fn packet_failure(&mut self, channel: usize) {
        self.links[channel].connected = false;
        let (e, m) = (self.links[channel].errors, self.links[channel].mismatches);
        self.notes.extend((e > 0).then_some(Note::Error(e)));
        self.notes.extend((m > 0).then_some(Note::Mismatch(m)));
    }
    fn goodbye(&mut self, channel: usize) {
        let body = if channel == STRUCTURES { network(empty()) } else { data(empty()) };
        self.send(channel, UNREGISTER[channel], &body);
    }
    fn versioned(&self, channel: usize) -> Vec<(&'static str, Tag)> {
        vec![("version", Tag::Int(PROTOCOLS[channel]))]
    }

    /// `reset(isLogout = true)` of the three.
    pub fn logout(&mut self) {
        *self = Sync { settings: std::mem::take(&mut self.settings), ..Sync::default() };
    }
    /// `reset(false)`, on joining and on a new dimension.
    pub fn join(&mut self, now: u64) {
        self.check_op = true;
        self.op_check = now;
        self.clear_entities();
        self.structures.clear();
        self.weather = None;
        if self.links[HUD].connected {
            self.hud(4);
            self.loggers();
        }
        // `DataStorage.onDimensionChange`
        if self.settings.on[STRUCTURES] {
            if self.links[STRUCTURES].connected {
                self.goodbye(STRUCTURES);
            }
            self.links[STRUCTURES].reset();
        }
    }
    fn clear_entities(&mut self) {
        self.cache.clear();
        self.requested.clear();
        self.queue.clear();
        self.transactions.clear();
    }
    /// `ClientboundCommandsPacket`: the operator level may have changed.
    pub fn commands(&mut self, now: u64) {
        self.op = false;
        self.check_op = true;
        self.op_check = now;
    }

    /// The three `onClientTick`s.
    pub fn tick(&mut self, now: u64, settings: Settings) {
        let old = std::mem::replace(&mut self.settings, settings);
        if let Some(w) = &mut self.weather {
            for t in w.time.iter_mut().filter(|t| **t > 0) {
                *t -= 1;
            }
        }
        for c in 0..3 {
            if !self.settings.on[c] {
                if self.links[c].connected {
                    self.goodbye(c);
                    self.links[c].connected = false;
                    if c != HUD {
                        self.receiver(c, false);
                    }
                    self.notes.push(Note::Disconnected);
                }
                self.links[c].locked = true;
                continue;
            }
            if !old.on[c] {
                // Switched on: `HANDLER.reset`.
                self.links[c].reset();
            }
            if self.links[c].connected || self.links[c].locked {
                continue;
            }
            let link = &mut self.links[c];
            if link.asked > 0 && now - link.asked > 4000 {
                link.errors += 1;
                link.locked = true;
                self.notes.push(Note::Error(self.links[c].errors));
                continue;
            }
            self.receiver(c, true);
            let body = network(Tag::compound(self.versioned(c)));
            self.send(c, REQUEST[c], &body);
            if self.links[c].asked == 0 {
                self.links[c].asked = now;
            }
        }
        if !self.settings.on[STRUCTURES] {
            self.structures.clear();
        }
        if self.links[HUD].connected && old.loggers != self.settings.loggers {
            self.loggers();
        }
        if !self.settings.on[ENTITIES] && !self.settings.backup {
            self.queue.clear();
        }
        let timeout = self.cache_timeout();
        self.cache.retain(|_, e| now - e.0 <= timeout);
        self.requested.retain(|_, at| now - *at <= timeout);
        for _ in 0..self.settings.rate {
            let Some(key) = self.queue.pop_front() else { break };
            if self.links[ENTITIES].connected {
                match key {
                    Key::Block(p) => self.send(ENTITIES, 3, &pack(p).to_be_bytes()),
                    Key::Entity(id) => {
                        let mut b = Vec::new();
                        varint(&mut b, id);
                        self.send(ENTITIES, 4, &b);
                    }
                }
            } else if self.settings.backup && self.use_query(now) {
                self.transaction += 1;
                self.transactions.insert(self.transaction, key);
                self.out.push(Out::Query(self.transaction, key));
            }
        }
    }
    /// `shouldUseQuery`: a server is asked for a quarter of an hour, then only if it has answered.
    fn use_query(&mut self, now: u64) -> bool {
        if self.op {
            return true;
        }
        self.check_op &= now - self.op_check < 900_000;
        self.check_op
    }
    fn cache_timeout(&self) -> u64 {
        let modifier = match (self.links[ENTITIES].connected, self.settings.backup && self.op) {
            (true, _) => 1.0,
            (_, true) => 5.0,
            _ => 10.0,
        };
        ((self.settings.timeout * modifier).clamp(1.0, 500.0) * 1000.0) as u64
    }
    pub fn take(&mut self) -> Vec<Out> {
        std::mem::take(&mut self.out)
    }

    /// What is known of it; asks for it when that is old.
    pub fn get(&mut self, key: Key, now: u64) -> Option<Compound> {
        let refresh = ((self.settings.refresh.clamp(0.05, 1.0) * 1000.0) as u64).min(self.cache_timeout() / 2);
        let known = self.cache.get(&key);
        let fresh = known.is_some_and(|e| now - e.0 < refresh) || self.requested.get(&key).is_some_and(|at| now - at < refresh);
        let known = known.map(|e| e.1.clone());
        if !fresh && (self.links[ENTITIES].connected || self.settings.backup) {
            self.requested.insert(key, now);
            self.queue.push_back(key);
        }
        known
    }
    fn answer(&mut self, key: Key, t: Tag, now: u64) {
        if let Tag::Compound(c) = t {
            self.requested.remove(&key);
            self.cache.insert(key, (now, c));
        }
    }
    /// `handleVanillaQueryNbt`
    pub fn query(&mut self, transaction: i32, t: Tag, now: u64) {
        if self.check_op {
            self.op = true;
            self.check_op = false;
            self.op_check = now;
        }
        if let Some(key) = self.transactions.remove(&transaction) {
            self.answer(key, t, now);
        }
    }

    fn hud(&mut self, kind: i32) {
        let body = data(Tag::compound(self.versioned(HUD)));
        self.send(HUD, kind, &body);
    }
    /// `refreshDataLoggers`
    fn loggers(&mut self) {
        let [tps, caps] = self.settings.loggers;
        let mut body = self.versioned(HUD);
        body.extend([("TPS", Tag::Byte(tps.into())), ("MOB_CAPS", Tag::Byte(caps.into()))]);
        self.send(HUD, 8, &data(Tag::compound(body)));
    }

    /// `receiveServuxMetadata`, and its two siblings.
    fn metadata(&mut self, channel: usize, t: &Tag) {
        let version = int(t, "version").unwrap_or(-1);
        let servux = field(t, "servux").and_then(string).unwrap_or_else(|| "?".into());
        if version != PROTOCOLS[channel] || !servux.starts_with("servux-fabric") {
            log::warn!("{}: Mis-matched protocol version! (Expected: {} but got {version} running on: {servux})", CHANNELS[channel], PROTOCOLS[channel]);
            if version >= PROTOCOLS[channel] {
                self.goodbye(channel);
            }
            self.links[channel].mismatches += 1;
            self.links[channel].locked = true;
            self.receiver(channel, false);
            return self.packet_failure(channel);
        }
        self.versions[channel] = servux;
        self.links[channel].errors = 0;
        self.links[channel].connected = true;
        self.notes.push(Note::Connected);
        match channel {
            STRUCTURES => self.timeout = int(t, "timeout").unwrap_or(300),
            HUD => {
                self.spawn_data(t);
                if self.recipes.is_empty() {
                    self.hud(6);
                }
                self.hud(4);
                self.loggers();
            }
            _ => {}
        }
    }
    fn spawn_data(&mut self, t: &Tag) {
        let dimension = match field(t, "spawnDimension").and_then(string).as_deref() {
            Some(d @ ("minecraft:the_nether" | "minecraft:the_end")) => d.to_owned(),
            _ => "minecraft:overworld".to_owned(),
        };
        self.spawn = Some((dimension, ["spawnPosX", "spawnPosY", "spawnPosZ"].map(|k| int(t, k).unwrap_or(0))));
        if let Some(Tag::Long(seed)) = field(t, "worldSeed") {
            self.seed = Some(*seed);
        }
    }

    /// `PacketSplitter.receive`: the first slice starts with the whole length.
    fn slice(&mut self, channel: usize, mut b: &[u8]) -> Option<Vec<u8>> {
        let link = &mut self.links[channel];
        if link.reading.is_none() {
            let size = read_varint(&mut b)?;
            if !(1..=MAX_WHOLE as i32).contains(&size) {
                log::error!("{}: bad size of split data: {size}", CHANNELS[channel]);
                return None;
            }
            link.reading = Some((size as usize, Vec::new()));
        }
        let (size, all) = link.reading.as_mut()?;
        all.extend(b);
        if all.len() < *size {
            return None;
        }
        link.reading.take().map(|r| r.1)
    }

    /// A custom payload: Fabric's channel lists, and `decodeClientData` of the three.
    pub fn receive(&mut self, channel: &str, mut b: &[u8], now: u64, time: i64) {
        if let "minecraft:register" | "minecraft:unregister" = channel {
            for name in b.split(|c| *c == 0).filter_map(|n| std::str::from_utf8(n).ok()) {
                if channel == "minecraft:register" {
                    if self.offered.insert(name.to_owned())
                        && let Some(c) = CHANNELS.iter().position(|c| *c == name)
                        && !self.links[c].connected
                    {
                        // Announced after the first tries failed.
                        self.links[c].reset();
                    }
                } else {
                    self.offered.remove(name);
                }
            }
            return;
        }
        let Some(c) = CHANNELS.iter().position(|c| *c == channel) else { return };
        if !self.links[c].receiver || !self.settings.on[c] || self.links[c].failures() > MAX_FAILURES {
            return;
        }
        if self.decode(c, &mut b, now, time).is_none() {
            log::error!("{channel}: error reading packet");
        }
    }
    fn decode(&mut self, c: usize, b: &mut &[u8], now: u64, time: i64) -> Option<()> {
        let kind = read_varint(b)?;
        if kind == 1 {
            let t = read_network(b)?;
            self.metadata(c, &t);
            return Some(());
        }
        if !self.links[c].connected {
            return Some(());
        }
        match (c, kind) {
            (STRUCTURES, 2) => {
                if let Some(whole) = self.slice(c, b) {
                    self.add_structures(&read_data(&mut &whole[..])?, time);
                }
            }
            (ENTITIES, 5) => {
                let p = unpack(i64::from_be_bytes(take::<8>(b)?));
                let t = read_data(b)?;
                self.answer(Key::Block(p), t, now);
            }
            (ENTITIES, 6) => {
                let id = read_varint(b)?;
                let t = read_data(b)?;
                self.answer(Key::Entity(id), t, now);
            }
            // MiniHUD's handler has no use for the bulk answers.
            (ENTITIES, 11) => drop(self.slice(c, b)),
            (HUD, 3) => {
                let t = read_data(b)?;
                self.spawn_data(&t);
            }
            (HUD, 5) => {
                let t = read_data(b)?;
                let w = self.weather.get_or_insert(Weather { time: [-1; 3], raining: false, thundering: false });
                for (i, key) in ["SetClear", "SetRaining", "SetThundering"].into_iter().enumerate() {
                    w.time[i] = int(&t, key).unwrap_or(w.time[i]);
                }
                w.raining = flag(&t, "isRaining").unwrap_or(w.raining);
                w.thundering = flag(&t, "isThundering").unwrap_or(w.thundering);
            }
            (HUD, 7) => {
                let t = read_data(b)?;
                self.logged(&t);
            }
            (HUD, 11) => {
                if let Some(whole) = self.slice(c, b) {
                    let t = read_data(&mut &whole[..])?;
                    for r in list(&t, "RecipeManager") {
                        let id = field(r, "id_value").and_then(string);
                        let experience = field(r, "recipe").and_then(|r| field(r, "experience")).and_then(number);
                        if let (Some(id), Some(x)) = (id, experience) {
                            self.recipes.insert(id, x);
                        }
                    }
                }
            }
            _ => log::warn!("{}: received unhandled packetType {kind} of size {} bytes.", CHANNELS[c], b.len() + 2),
        }
        Some(())
    }
    /// `addOrUpdateStructuresFromServer`
    fn add_structures(&mut self, t: &Tag, time: i64) {
        let new = list(t, "Structures");
        if new.is_empty() {
            return;
        }
        let limit = i64::from(self.timeout + 300) * 1000;
        self.structures.retain(|s| time <= s.1 + limit);
        for s in new.iter().filter_map(structure) {
            self.structures.retain(|o| o.0 != s);
            self.structures.push((s, time));
        }
    }
    /// `receiveDataLogger`
    fn logged(&mut self, t: &Tag) {
        if let Some(e) = field(t, "TPS") {
            let n = |k: &str| field(e, k).and_then(number);
            if let (Some(mspt), Some(tps), Some(frozen), Some(sprinting)) = (n("mspt"), n("tps"), flag(e, "frozen"), flag(e, "sprinting")) {
                let two = |v: f64| (v * 100.0).round() / 100.0;
                self.ticks = Some(Ticks { mspt: two(mspt), tps: two(tps), frozen, sprinting });
            }
        }
        if let Some(Tag::Compound(all)) = field(t, "MOB_CAPS") {
            for (dimension, e) in all.iter() {
                let caps: Vec<_> = list(e, "cap_data").iter().filter_map(|c| Some((int(c, "current")?, int(c, "cap")?))).collect();
                if let Ok(caps) = <[(i32, i32); 8]>::try_from(caps) {
                    self.caps.insert(dimension.to_string_lossy(), caps);
                }
            }
        }
    }

    // ---- for the lines and overlays

    pub fn connected(&self, channel: usize) -> bool {
        self.links[channel].connected
    }
    pub fn version(&self) -> Option<&str> {
        (0..3).find(|c| self.links[*c].connected).map(|c| self.versions[c].as_str())
    }
    pub fn structures(&self) -> Vec<Structure> {
        self.structures.iter().map(|s| s.0.clone()).collect()
    }
    pub fn weather(&self) -> Option<([i32; 3], bool, bool)> {
        self.weather.filter(|_| self.links[HUD].connected).map(|w| (w.time, w.raining, w.thundering))
    }
    pub fn ticks(&self) -> Option<Ticks> {
        self.ticks.filter(|_| self.links[HUD].connected)
    }
    pub fn mob_caps(&self, dimension: &str) -> Option<[(i32, i32); 8]> {
        self.caps.get(dimension).copied().filter(|_| self.links[HUD].connected)
    }
    pub fn experience(&self, recipe: &str) -> Option<f64> {
        self.recipes.get(recipe).copied()
    }
    pub fn is_operator(&self) -> bool {
        self.op
    }
    /// Cached and pending block entities, cached and pending entities.
    pub fn counts(&self) -> [usize; 4] {
        let block = |k: &&Key| matches!(k, Key::Block(_));
        let (b, p) = (self.cache.keys().filter(block).count(), self.queue.iter().filter(block).count());
        [b, p, self.cache.len() - b, self.queue.len() - p]
    }
}

#[cfg(test)]
mod tests;
