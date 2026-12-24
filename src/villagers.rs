//! `OverlayRendererVillagerInfo`: a librarian's enchanted books and a zombie villager's cure, as
//! text plates. The offers, the job site and the timer are the integrated server's.
use std::collections::HashMap;
use std::sync::Mutex;

use mod_api::{ClientHost, ServerHost, Tag, Text, WorldDepth, WorldDrawContext, WorldQuad, WorldText};

use crate::malilib::config::ConfigFile;
use crate::options;
use crate::tools::{field, number, string};

struct Offer {
    /// The price in emeralds, if it is emeralds.
    cost: Option<i32>,
    /// The book's enchantments and levels.
    books: Vec<(String, i32)>,
}

struct Mob {
    id: u32,
    job: Option<[i32; 3]>,
    offers: Vec<Offer>,
    /// `ConversionTime`.
    cure: i32,
}

struct Ask {
    dimension: String,
    camera: u32,
}

static ASK: Mutex<Option<Ask>> = Mutex::new(None);
static FOUND: Mutex<Vec<Mob>> = Mutex::new(Vec::new());
/// Enchantments of `minecraft:double_trade_price`.
static DOUBLE: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn wanted() -> bool {
    lock(&ASK).is_some()
}

pub fn put_double(ids: Vec<String>) {
    *lock(&DOUBLE) = ids;
}

fn list(tag: Option<&Tag>) -> Vec<Tag> {
    match tag {
        Some(Tag::List(l)) => l.iter().cloned().collect(),
        _ => Vec::new(),
    }
}

fn read(host: &mut dyn ServerHost, entity: mod_api::EntityRef, zombie: bool) -> Option<Mob> {
    let nbt = Tag::Compound(entity.nbt(host)?);
    let at = |path: &[&str]| path.iter().try_fold(&nbt, |t, k| field(t, k));
    if zombie {
        let cure = at(&["ConversionTime"]).and_then(number).unwrap_or(-1.0) as i32;
        return Some(Mob { id: entity.id(), job: None, offers: Vec::new(), cure });
    }
    if at(&["VillagerData", "profession"]).and_then(string)?.trim_start_matches("minecraft:") != "librarian" {
        return None;
    }
    let offers = list(at(&["Offers", "Recipes"]))
        .iter()
        .filter_map(|o| {
            let (buy, sell) = (field(o, "buy")?, field(o, "sell")?);
            if field(sell, "id").and_then(string)?.trim_start_matches("minecraft:") != "enchanted_book" {
                return None;
            }
            let emerald = field(buy, "id").and_then(string).is_some_and(|id| id.trim_start_matches("minecraft:") == "emerald");
            let cost = emerald.then(|| field(buy, "count").and_then(number).unwrap_or(1.0) as i32);
            let stored = field(sell, "components").and_then(|c| field(c, "minecraft:stored_enchantments"));
            let books = match stored {
                Some(Tag::Compound(c)) => c.iter().map(|(k, v)| (k.to_string_lossy().to_string(), number(v).unwrap_or(0.0) as i32)).collect(),
                _ => Vec::new(),
            };
            Some(Offer { cost, books })
        })
        .collect();
    let job = match at(&["Brain", "memories", "minecraft:job_site", "value", "pos"]) {
        Some(Tag::IntArray(v)) if v.len() == 3 => Some([v[0], v[1], v[2]]),
        _ => None,
    };
    Some(Mob { id: entity.id(), job, offers, cure: -1 })
}

pub fn server_tick(host: &mut dyn ServerHost) {
    let (dimension, camera) = match &*lock(&ASK) {
        Some(a) => (a.dimension.clone(), a.camera),
        None => return,
    };
    let Some(level) = host.level(&dimension) else { return };
    let Some(at) = host.entity(camera).and_then(|e| e.position(host)) else { return };
    // The camera entity's box, 0.6 by 1.8, inflated by 30, 10, 30.
    let (lo, hi) = ([at[0] - 30.3, at[1] - 10.0, at[2] - 30.3], [at[0] + 30.3, at[1] + 11.8, at[2] + 30.3]);
    let mut found = Vec::new();
    for entity in level.entities_in(host, lo, hi).unwrap_or_default() {
        let Some(kind) = entity.kind(host).map(|k| k.id(host).to_string()) else { continue };
        if kind == "minecraft:villager" || kind == "minecraft:zombie_villager" {
            found.extend(read(host, entity, kind == "minecraft:zombie_villager"));
        }
    }
    *lock(&FOUND) = found;
}

/// `Enchantment.getFullname`.
fn full_name(host: &dyn ClientHost, e: &mod_api::EnchantmentInfo, level: i32) -> String {
    let mut name = host.text_string(&e.description).unwrap_or_else(|_| e.description.plain());
    if level != 1 || e.max_level != 1 {
        let key = format!("enchantment.level.{level}");
        name.push(' ');
        name.push_str(&host.translate(&key).unwrap_or(key));
    }
    name
}

fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

struct Plate {
    id: u32,
    lines: Vec<String>,
    job: Option<[i32; 3]>,
}

#[derive(Default)]
pub struct Villagers {
    plates: Vec<Plate>,
    scale: f32,
    /// `lastPos`: where the plate was, and whether at the job site.
    last: Mutex<HashMap<u32, ([f64; 3], bool)>>,
}

impl Villagers {
    pub fn clear(&mut self) {
        *self = Self::default();
        *lock(&ASK) = None;
        lock(&FOUND).clear();
    }

    pub fn update(&mut self, host: &dyn ClientHost, c: &ConfigFile) {
        let flag = |name: &str| options::GENERIC.iter().find(|o| o.name == name).is_some_and(|o| o.bool(c));
        let double = |name: &str| options::GENERIC.iter().find(|o| o.name == name).map_or(1.0, |o| o.double(c));
        *lock(&ASK) = host.camera_entity().map(|e| Ask { dimension: host.dimension().to_string(), camera: e.id() });
        self.scale = double("villagerTextScale") as f32 * 0.01;
        self.plates.clear();
        let mobs = lock(&FOUND);
        if flag("villagerOfferEnchantmentBooks") {
            let known = host.enchantments();
            let nearby = flag("villagerOfferLowestPriceNearby");
            let mut lowest: HashMap<(&str, i32), i32> = HashMap::new();
            for offer in mobs.iter().flat_map(|m| &m.offers) {
                if let Some(cost) = offer.cost {
                    for (id, level) in &offer.books {
                        let least = lowest.entry((id, *level)).or_insert(cost);
                        *least = cost.min(*least);
                    }
                }
            }
            for mob in mobs.iter().filter(|m| !m.offers.is_empty() || m.job.is_some()) {
                let mut lines = Vec::new();
                for offer in &mob.offers {
                    for (id, level) in &offer.books {
                        let Some(e) = known.iter().find(|e| e.id == *id) else { continue };
                        let mut line = String::new();
                        if e.max_level as i32 == *level {
                            line.push_str("\u{a7}6");
                        } else if flag("villagerOfferHighestLevelOnly") {
                            continue;
                        }
                        line.push_str(&full_name(host, e, *level));
                        line.push_str("\u{a7}r");
                        if let Some(cost) = offer.cost {
                            line.push(' ');
                            if nearby && cost > lowest.get(&(id.as_str(), *level)).copied().unwrap_or(i32::MAX) {
                                continue;
                            }
                            let (mut low, mut high) = (2 + 3 * level, 6 + 13 * level);
                            if lock(&DOUBLE).contains(id) {
                                low *= 2;
                                high *= 2;
                            }
                            let part = |t: f64| lerp(t, f64::from(low), f64::from(high));
                            let price = f64::from(cost);
                            if price > part(double("villagerOfferPriceThreshold")) {
                                continue;
                            }
                            if price < part(1.0 / 3.0) {
                                line.push_str("\u{a7}a");
                            }
                            if price > part(2.0 / 3.0) {
                                line.push_str("\u{a7}c");
                            }
                            line.push_str(&cost.to_string());
                            if flag("villagerOfferPriceRange") {
                                line.push_str(&format!(" ({low}-{high})"));
                            }
                            line.push_str("\u{a7}r");
                        }
                        lines.push(line);
                    }
                }
                self.plates.push(Plate { id: mob.id, lines, job: mob.job });
            }
        }
        if flag("villagerConversionTicks") {
            for mob in mobs.iter().filter(|m| m.cure > 0) {
                let line = format!("{}s", (mob.cure as f32 / 20.0 + 0.5).floor() as i32);
                self.plates.push(Plate { id: mob.id, lines: vec![line], job: None });
            }
        }
    }

    /// `renderAtEntity`.
    pub fn draw(&self, host: &dyn ClientHost, camera: [f64; 3], partial: f32, out: &mut dyn WorldDrawContext) {
        // The plate turns with the camera entity, as `getYRot` and `getXRot` give it.
        let turn = host.camera_entity().and_then(|e| e.rotation(host)).unwrap_or_default().map(|v| f64::from(v).to_radians());
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        last.retain(|id, _| self.plates.iter().any(|p| p.id == *id));
        for plate in &self.plates {
            let Some(at) = host.entity(plate.id).and_then(|e| e.position_at(host, partial)) else { continue };
            let (dx, dz) = (camera[0] - at[0], camera[2] - at[2]);
            let away = dx.hypot(dz);
            let mut pos = [at[0] + dx / away * 0.8, at[1] + 1.5 + 0.1 * plate.lines.len() as f64, at[2] + dz / away * 0.8];
            let mut at_job = false;
            if let Some(job) = plate.job {
                let center = job.map(|v| f64::from(v) + 0.5);
                if (0..3).map(|i| (at[i] - center[i]).powi(2)).sum::<f64>().sqrt() < 1.7 {
                    (pos[0], pos[2]) = (center[0], center[2]);
                    at_job = true;
                }
            }
            if let Some((before, false)) = last.get(&plate.id).copied() {
                let diff = (0..3).map(|i| (before[i] - pos[i]).powi(2)).sum::<f64>().sqrt();
                if diff > 0.0 {
                    pos = [0, 1, 2].map(|i| lerp(diff, before[i], pos[i]));
                }
            }
            last.insert(plate.id, (pos, at_job));
            text_plate(host, &plate.lines, pos, self.scale, turn, out);
        }
    }
}

/// The runs of one colour in a line with `\u{a7}` codes.
fn runs(line: &str) -> Vec<(String, u32)> {
    let mut out = vec![(String::new(), 0xFFFF_FFFF)];
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        if ch != '\u{a7}' {
            if let Some(run) = out.last_mut() {
                run.0.push(ch);
            }
            continue;
        }
        let color = match chars.next() {
            Some('6') => 0xFFFF_AA00,
            Some('a') => 0xFF55_FF55,
            Some('c') => 0xFFFF_5555,
            _ => 0xFFFF_FFFF,
        };
        out.push((String::new(), color));
    }
    out.retain(|r| !r.0.is_empty());
    out
}

/// `RenderUtils.drawTextPlate`: centred lines on one dark plate, turned to the camera.
fn text_plate(host: &dyn ClientHost, lines: &[String], at: [f64; 3], scale: f32, [yaw, pitch]: [f64; 2], out: &mut dyn WorldDrawContext) {
    let width = |s: &str| host.text_width(&Text::literal(s.to_string())).unwrap_or(0);
    // `rotateYXZ(-yaw, pitch, 0)` and `scale(-scale, -scale, scale)`.
    let right = [-yaw.cos(), 0.0, -yaw.sin()];
    let up = [-yaw.sin() * pitch.sin(), pitch.cos(), yaw.cos() * pitch.sin()];
    let s = f64::from(scale);
    let point = |x: f64, y: f64| [0, 1, 2].map(|i| at[i] + (right[i] * x - up[i] * y) * s);
    let lines: Vec<(Vec<(String, u32)>, i32)> = lines
        .iter()
        .map(|l| {
            let runs = runs(l);
            let w = runs.iter().map(|r| width(&r.0)).sum();
            (runs, w)
        })
        .collect();
    let half = f64::from(lines.iter().map(|l| l.1).max().unwrap_or(0) / 2);
    let height = (9 * lines.len()) as f64 - 1.0;
    let corners = [point(-half - 1.0, -1.0), point(-half - 1.0, height), point(half, height), point(half, -1.0)];
    let _ = out.quads(&[WorldQuad::new(corners, 0x4000_0000, WorldDepth::Tested)]);
    for (i, (runs, w)) in lines.iter().enumerate() {
        let mut x = -f64::from(w / 2);
        for (text, color) in runs {
            let long = f64::from(width(text));
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                // The host centres a run, spaces at its ends included.
                let middle = point(x + long / 2.0, 9.0 * i as f64 + 4.0);
                let _ = out.text(&WorldText::new(middle, text.clone(), *color, WorldDepth::Tested).scale(scale / 0.025));
            }
            x += long;
        }
    }
}
