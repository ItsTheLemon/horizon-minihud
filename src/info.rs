//! `InfoLine*.parse` and `RenderHandler.updateLines`: the enabled toggles in `InfoLineOrders` order.
use mod_api::{ClientHost, CrosshairTarget, LightLayer};

use crate::malilib::config::ConfigFile;
use crate::malilib::json::Json;

/// Java's `String.format` for the `%d` / `%.Nf` / `%Nd` / `%s` the two format strings use.
fn java_format(format: &str, values: &[f64]) -> Option<String> {
    let mut out = String::new();
    let mut chars = format.chars().peekable();
    let mut values = values.iter();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut spec = String::new();
        loop {
            let d = chars.next()?;
            match d {
                '%' => out.push('%'),
                'd' | 's' => {
                    let width = spec.parse().unwrap_or(0);
                    out.push_str(&format!("{:>width$}", *values.next()? as i64));
                }
                'f' => {
                    let digits = spec.split_once('.').and_then(|(_, p)| p.parse().ok()).unwrap_or(6);
                    out.push_str(&format!("{:.digits$}", values.next()?));
                }
                _ => {
                    spec.push(d);
                    continue;
                }
            }
            break;
        }
    }
    Some(out)
}

#[repr(C)]
struct Tm {
    sec: i32,
    min: i32,
    hour: i32,
    day: i32,
    month: i32,
    year: i32,
    wday: i32,
    yday: i32,
    isdst: i32,
    gmtoff: i64,
    zone: *const u8,
}

#[cfg(not(windows))]
unsafe extern "C" {
    fn localtime_r(time: *const i64, out: *mut Tm) -> *mut Tm;
}
// Windows has the same call with the arguments the other way round; it fills the nine numbers at the start of `Tm`.
#[cfg(windows)]
unsafe extern "C" {
    fn _localtime64_s(out: *mut Tm, time: *const i64) -> i32;
}
#[cfg(windows)]
unsafe fn localtime_r(time: *const i64, out: *mut Tm) -> *mut Tm {
    // SAFETY: the caller passes valid pointers.
    if unsafe { _localtime64_s(out, time) } == 0 { out } else { std::ptr::null_mut() }
}

/// `TimeFormat.formatNow`: `dateFormatType`; only `formatted` reads `dateFormatString`.
fn date_now(kind: &str, own: &str) -> Option<String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let secs = now.as_secs() as i64;
    let mut tm = Tm { sec: 0, min: 0, hour: 0, day: 1, month: 0, year: 70, wday: 0, yday: 0, isdst: 0, gmtoff: 0, zone: std::ptr::null() };
    // SAFETY: `Tm` is the C `struct tm` of macOS and Linux, and both pointers are valid.
    unsafe { localtime_r(&secs, &mut tm) };
    let micros = now.subsec_micros();
    // `ISO_LOCAL_DATE_TIME`: as many digits of the second as it has.
    let local = |tm: &Tm| {
        let part = format!("{micros:06}");
        let part = part.trim_end_matches('0');
        let dot = if part.is_empty() { "" } else { "." };
        format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{dot}{part}", tm.year + 1900, tm.month + 1, tm.day, tm.hour, tm.min, tm.sec)
    };
    let pattern = match kind {
        "iso_local" => return Some(local(&tm)),
        "iso_offset" => return Some(local(&tm) + &offset(tm.gmtoff, true, "Z")),
        "rfc1123" => return Some(java_date("EEE, d MMM yyyy HH:mm:ss ", &tm, micros)? + &offset(tm.gmtoff, false, "GMT")),
        "formatted" => own,
        "time_only" => "HH:mm:ss",
        "time_am_pm" => "hh:mm a",
        "day_am_pm" => "EEE, hh:mm a",
        "date_am_pm" => "EEE MMM dd, hh:mm a",
        "date_only" => "yyyy-MM-dd",
        _ => "yyyy-MM-dd_HH.mm.ss",
    };
    // A pattern Java refuses falls back to the formatter's own.
    java_date(pattern, &tm, micros).or_else(|| java_date("yyyy-MM-dd_HH.mm.ss", &tm, micros))
}

fn offset(seconds: i64, colon: bool, zero: &str) -> String {
    if seconds == 0 {
        return zero.into();
    }
    let (sign, s) = (if seconds < 0 { '-' } else { '+' }, seconds.abs());
    format!("{sign}{:02}{}{:02}", s / 3600, if colon { ":" } else { "" }, s / 60 % 60)
}

/// `DateTimeFormatter.ofPattern(pattern, Locale.ROOT)` for the letters of dates, times and offsets.
fn java_date(pattern: &str, tm: &Tm, micros: u32) -> Option<String> {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let chars: Vec<char> = pattern.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            if chars.get(i + 1) == Some(&'\'') {
                out.push(c);
                i += 2;
                continue;
            }
            let end = i + 1 + chars[i + 1..].iter().position(|&q| q == c)?;
            out.extend(&chars[i + 1..end]);
            i = end + 1;
            continue;
        }
        if !c.is_ascii_alphabetic() {
            out.push(c);
            i += 1;
            continue;
        }
        let n = chars[i..].iter().take_while(|&&q| q == c).count();
        i += n;
        let named = |list: &[&str], at: i32| list.get(at as usize).map(|s| if n == 3 { s[..3].to_string() } else { s.to_string() });
        let number = match c {
            'y' | 'u' if n == 2 => (tm.year + 1900) % 100,
            'y' | 'u' => tm.year + 1900,
            'M' | 'L' if n >= 3 => {
                out += &named(&MONTHS, tm.month)?;
                continue;
            }
            'E' => {
                out += &if n < 3 { DAYS.get(tm.wday as usize)?[..3].to_string() } else { named(&DAYS, tm.wday)? };
                continue;
            }
            'a' if n == 1 => {
                out += if tm.hour < 12 { "AM" } else { "PM" };
                continue;
            }
            'S' => {
                out.extend(format!("{micros:06}000").chars().take(n));
                continue;
            }
            'Z' if n <= 3 => {
                out += &offset(tm.gmtoff, false, "+0000");
                continue;
            }
            'M' | 'L' => tm.month + 1,
            'd' => tm.day,
            'D' => tm.yday + 1,
            'H' => tm.hour,
            'k' => (tm.hour + 23) % 24 + 1,
            'K' => tm.hour % 12,
            'h' => (tm.hour + 11) % 12 + 1,
            'm' => tm.min,
            's' => tm.sec,
            'n' => (micros * 1000) as i32,
            _ => return None,
        };
        out += &format!("{number:0n$}");
    }
    Some(out)
}

/// What the lines need that the game does not keep.
pub struct Tracked {
    pub fps: u32,
    pub seed: Option<i64>,
    /// `DataStorage.distanceReferencePoint`.
    pub reference: [f64; 3],
    /// The camera entity's movement over the last tick (`getX() - xOld`).
    pub motion: [f64; 3],
    /// `DataStorage.getBlockBreakingSpeed`.
    pub breaks: f64,
}

/// `SpeedUnits`: the factor from blocks a second, and the unit's label.
fn speed_unit(value: &str) -> (f64, &'static str) {
    match value {
        "kmph" => (3.6, "km/h"),
        "fps" => (3.28084, "fps"),
        "mph" => (2.23694, "mph"),
        "c" => (1.0 / 299792458.0, "c"),
        "mach" => (1.0 / 343.0, "mach"),
        _ => (1.0, "m/s"),
    }
}

/// `BlockUtils.getFormattedBlockStateProperties` from the `/setblock` form of a state.
fn property_lines(state: &str) -> Vec<String> {
    let Some((_, props)) = state.strip_suffix(']').and_then(|s| s.split_once('[')) else { return Vec::new() };
    props
        .split(',')
        .filter_map(|p| p.split_once('='))
        .map(|(name, value)| {
            let color = match value {
                "true" => "\u{a7}a",
                "false" => "\u{a7}c",
                _ if name == "facing" || name == "vertical_direction" => "\u{a7}6",
                _ if name == "orientation" => "\u{a7}d",
                _ if value.parse::<i64>().is_ok() => "\u{a7}b",
                _ => "\u{a7}3",
            };
            format!("{name}: {color}{value}\u{a7}r")
        })
        .collect()
}

/// `StringUtils.prettifyRawTranslationPath` for an id without a translation.
fn prettify(id: &str) -> String {
    let path = id.split_once(':').map_or(id, |(_, p)| p);
    path.split(['_', '/'])
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_else(String::new)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn lines(host: &dyn ClientHost, c: &ConfigFile, t: &Tracked) -> Vec<String> {
    let (fps, seed) = (t.fps, t.seed);
    let Some(cam) = host.camera_entity() else { return Vec::new() };
    let Some(level) = host.client_session().client_level() else { return Vec::new() };
    let Some([x, y, z]) = cam.position(host) else { return Vec::new() };
    let [yaw, pitch] = cam.rotation(host).unwrap_or([0.0, 0.0]);
    let pos = [x.floor() as i32, y.floor() as i32, z.floor() as i32];
    let [cx, cy, cz] = pos.map(|v| v >> 4);
    // `isChunkLoaded`
    if !level.is_loaded(host, [pos[0], level.height(host).map_or(pos[1], |(low, _)| low), pos[2]]) {
        return Vec::new();
    }
    let dimension = host.dimension();
    let on = |name: &str| crate::options::INFO.iter().any(|o| o.name == name && o.bool(c));
    let end_clock = dimension.to_string() == "minecraft:the_end" && c.bool("Generic", "displayEndClock", false);
    crate::engine::set_wanted(["infoMemoryUsage", "infoChunkSections", "infoChunkSectionsLine", "infoParticleCount", "infoChunkUpdates", "infoEntities", "infoEntitiesClientWorld", "infoTileEntities", "infoLoadedChunksCount", "infoDifficulty"].into_iter().any(on) || end_clock);
    crate::engine::ask(pos, end_clock);
    // `InfoLine.dayTime`.
    let day_time = level.day_time(host).unwrap_or(0) as i64;
    let day_time = if end_clock { crate::engine::get().end_clock.unwrap_or(day_time) } else { day_time };

    let order = |name: &str| crate::options::INFO_ORDER.iter().find(|o| o.name == name).map_or(i64::MAX, |o| o.int(c));
    let mut enabled: Vec<(i64, &str)> =
        crate::options::INFO.iter().filter(|o| o.section == "InfoTypeToggles" && o.bool(c)).map(|o| (order(o.name), o.name)).collect();
    enabled.sort_by_key(|e| e.0);

    let mut out = Vec::new();
    // The lines that share one row are added once, by whichever comes first.
    let (mut coords_done, mut block_done) = (false, false);
    let (mut rotation_done, mut moving_done, mut entities_done) = (false, false, false);
    let (unit, unit_name) = speed_unit(c.string("Generic", "speedUnits", "mps"));
    // `mach` is written before the values, the other units after them.
    let speed = |prefix: &str, values: String| {
        if unit_name == "mach" {
            format!("Speed: mach {prefix}{values}")
        } else {
            format!("Speed: {prefix}{values} {unit_name}")
        }
    };
    let length = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let target = host.crosshair_target();
    let me = host.local_player();
    for (_, name) in enabled {
        match name {
            "infoFPS" => out.push(format!("{fps} fps")),
            "infoTimeIRL" => out.extend(date_now(c.string("Generic", "dateFormatType", "regular"), c.string("Generic", "dateFormatString", "yyyy-MM-dd HH:mm:ss"))),
            "infoTimeWorld" => {
                let day = day_time;
                let total = level.game_time(host).unwrap_or(0);
                out.push(format!("World time: {day:5} - total: {total}"));
            }
            "infoCoordinates" | "infoCoordinatesScaled" | "infoDimensionId" => {
                if std::mem::replace(&mut coords_done, true) {
                    continue;
                }
                let custom = c.bool("Generic", "useCustomizedCoordinateFormat", true);
                let format = c.string("Generic", "coordinateFormat", "x: %.1f y: %.1f z: %.1f");
                let text = |v: [f64; 3]| {
                    if custom {
                        java_format(format, &v).unwrap_or_else(|| "broken coordinate format string!".into())
                    } else {
                        format!("XYZ: {:.2} / {:.4} / {:.2}", v[0], v[1], v[2])
                    }
                };
                let mut parts = Vec::new();
                if on("infoCoordinates") {
                    parts.push(text([x, y, z]));
                }
                if on("infoCoordinatesScaled") {
                    if dimension.ends_with("the_nether") {
                        parts.push(format!("Overworld: {}", text([x * 8.0, y, z * 8.0])));
                    } else if dimension.ends_with("overworld") {
                        parts.push(format!("Nether: {}", text([x / 8.0, y, z / 8.0])));
                    }
                }
                if on("infoDimensionId") {
                    parts.push(format!("dim: {dimension}"));
                }
                out.push(parts.join(" / "));
            }
            "infoBlockPosition" | "infoChunkPosition" | "infoRegionFile" => {
                if std::mem::replace(&mut block_done, true) {
                    continue;
                }
                let mut parts = Vec::new();
                if on("infoBlockPosition") {
                    let format = c.string("Generic", "blockPosFormat", "Block: %d, %d, %d");
                    let values = pos.map(f64::from);
                    parts.push(java_format(format, &values).unwrap_or_else(|| "broken format string in 'blockPosFormat'".into()));
                }
                if on("infoChunkPosition") {
                    parts.push(format!("Sub-Chunk: {cx}, {cy}, {cz}"));
                }
                if on("infoRegionFile") {
                    parts.push(format!("Region: r.{}.{}", pos[0] >> 9, pos[2] >> 9));
                }
                out.push(parts.join(" / "));
            }
            "infoBlockInChunk" => {
                let [bx, by, bz] = pos.map(|v| v & 15);
                out.push(format!("Block: {bx}, {by}, {bz} within Sub-Chunk: {cx}, {cy}, {cz}"));
            }
            "infoFacing" => {
                // `Direction.fromYRot`: south 0, west 90, north 180, east 270.
                let (facing, axis) = [("SOUTH", "Positive Z"), ("WEST", "Negative X"), ("NORTH", "Negative Z"), ("EAST", "Positive X")]
                    [(((yaw as f64 / 90.0) + 0.5).floor() as i64 & 3) as usize];
                out.push(format!("Facing: {facing} ({axis})"));
            }
            "infoRotationYaw" | "infoRotationPitch" | "infoSpeed" => {
                if std::mem::replace(&mut rotation_done, true) {
                    continue;
                }
                let mut parts = Vec::new();
                if on("infoRotationYaw") {
                    parts.push(format!("yaw: {:.1}", (yaw + 180.0).rem_euclid(360.0) - 180.0));
                }
                if on("infoRotationPitch") {
                    parts.push(format!("pitch: {pitch:.1}"));
                }
                if on("infoSpeed") {
                    parts.push(speed("", format!("{:.3}", length(t.motion) * 20.0 * unit)));
                }
                out.push(parts.join(" / "));
            }
            "infoSpeedHV" => {
                let [dx, dy, dz] = t.motion;
                out.push(speed("xz: ", format!("{:.3} y: {:.3}", (dx * dx + dz * dz).sqrt() * 20.0 * unit, dy * 20.0 * unit)));
            }
            "infoSpeedAxis" => {
                let [dx, dy, dz] = t.motion.map(|v| v * 20.0 * unit);
                out.push(speed("x: ", format!("{dx:.3} y: {dy:.3} z: {dz:.3}")));
            }
            "infoDistance" => {
                let r = t.reference;
                let d = [x - r[0], y - r[1], z - r[2]];
                out.push(format!(
                    "Distance: {:.2} (x: {:.2} y: {:.2} z: {:.2}) [to x: {:.2} y: {:.2} z: {:.2}]",
                    length(d), d[0], d[1], d[2], r[0], r[1], r[2]
                ));
            }
            "infoWorldTimeFormatted" => {
                let time = day_time;
                let (day, ticks) = (time / 24000, time % 24000);
                let moon = ["Full moon", "Waning gibbous", "Last quarter", "Waning crescent", "New moon", "Waxing crescent", "First quarter", "Waxing gibbous"]
                    [(day % 8) as usize];
                let format = c.string("Generic", "dateFormatMinecraft", "MC time: (day {DAY}) {HOUR}:{MIN}:xx");
                out.push(
                    format
                        .replace("{DAY}", &day.to_string())
                        .replace("{DAY_1}", &(day + 1).to_string())
                        .replace("{HOUR}", &format!("{:02}", (ticks / 1000 + 6) % 24))
                        .replace("{MIN}", &format!("{:02}", (ticks as f64 / 16.666666) as i64 % 60))
                        .replace("{SEC}", &format!("{:02}", (ticks as f64 / 0.277777) as i64 % 60))
                        .replace("{MINIRL}", &format!("{:02}", ticks / 1200 % 20))
                        .replace("{SECIRL}", &format!("{:02}", ticks / 20 % 60))
                        .replace("{MOON}", moon),
                );
            }
            "infoHoneyLevel" => {
                let Some(CrosshairTarget::Block { state, .. }) = target else { continue };
                let level = host.block_state_string(state).and_then(|s| {
                    let value = s.split_once("honey_level=")?.1;
                    value.split([',', ']']).next()?.parse::<u32>().ok()
                });
                if let Some(honey) = level {
                    out.push(format!("Honey: \u{a7}b{honey}"));
                }
            }
            "infoSneaking" | "infoSprinting" => {
                if std::mem::replace(&mut moving_done, true) {
                    continue;
                }
                let Some(me) = me.map(|p| p.entity()) else { continue };
                let options = host.input_options();
                let text = |name: &str, toggled: bool| {
                    let toggled = if toggled { " \u{a7}7[\u{a7}dToggled\u{a7}7]\u{a7}r" } else { "" };
                    format!("\u{a7}6{name}{toggled}")
                };
                let mut parts = Vec::new();
                if on("infoSprinting") && me.is_sprinting(host) == Some(true) {
                    parts.push(text("Sprinting", options.toggle_sprint));
                }
                if on("infoSneaking") && me.is_crouching(host) == Some(true) {
                    parts.push(text("Sneaking", options.toggle_crouch));
                }
                if !parts.is_empty() {
                    out.push(parts.join(" / "));
                }
            }
            "infoMemoryUsage" => {
                if let Some([used, committed, max]) = crate::engine::get().memory {
                    let mb = |b: u64| b / 1024 / 1024;
                    out.push(format!(
                        "Mem: {:>2}% {:03}/{:03}MB | Allocated: {:>2}% {:03}MB",
                        format!(" {}", used * 100 / max),
                        mb(used),
                        mb(max),
                        format!(" {}", committed * 100 / max),
                        mb(committed)
                    ));
                }
            }
            "infoChunkSections" => {
                if let Some((drawn, ..)) = crate::engine::get().sections {
                    out.push(format!("C: {drawn}"));
                }
            }
            "infoChunkSectionsLine" => {
                if let Some((drawn, total, distance, pending)) = crate::engine::get().sections {
                    out.push(format!("C: {drawn}/{total} (s) D: {distance}, pC: {pending:03}, aB: 00"));
                }
            }
            "infoPing" => {
                if let Some(ms) = host.client_session().client_latency() {
                    out.push(format!("Ping: {ms} ms"));
                }
            }
            "infoPlayerExperience" => {
                if let Some(xp) = me.and_then(|p| p.experience(host)) {
                    out.push(format!("Experience: {} / {:.2}% (total {})", xp.level, 100.0 * xp.progress, xp.total));
                }
            }
            "infoTimeDayModulo" | "infoTimeTotalModulo" => {
                let (label, key, time) = if name == "infoTimeDayModulo" {
                    ("Day time", "timeDayDivisor", day_time)
                } else {
                    ("Total time", "timeTotalDivisor", level.game_time(host).unwrap_or(0) as i64)
                };
                let divisor = c.int("Generic", key, 24000).max(1);
                out.push(format!("{label} % {divisor}: {:5}", time % divisor));
            }
            "infoLookingAtBlock" | "infoLookingAtBlockInChunk" => {
                let Some(CrosshairTarget::Block { pos, .. }) = target else { continue };
                let [bx, by, bz] = [pos.x, pos.y, pos.z];
                let chunk = on("infoLookingAtBlockInChunk");
                if name == "infoLookingAtBlock" && !chunk {
                    out.push(format!("Looking at block: {bx}, {by}, {bz}"));
                } else if name == "infoLookingAtBlockInChunk" {
                    out.push(format!(
                        "Looking at block: {bx}, {by}, {bz} // Block: {}, {}, {} in Sub-Chunk: {}, {}, {}",
                        bx & 15, by & 15, bz & 15, bx >> 4, by >> 4, bz >> 4
                    ));
                }
            }
            "infoBlockProperties" => {
                let Some(CrosshairTarget::Block { state, .. }) = target else { continue };
                let Some(text) = host.block_state_string(state) else { continue };
                out.push(text.split('[').next().unwrap_or_default().to_string());
                out.extend(property_lines(&text));
            }
            "infoEntityRegistryName" => {
                let Some(CrosshairTarget::Entity { entity, .. }) = target else { continue };
                if let Some(kind) = entity.kind(host) {
                    out.push(format!("Entity reg name: {}", kind.id(host)));
                }
            }
            "infoLightLevel" => {
                if let Some(light) = level.brightness(host, LightLayer::Block, pos) {
                    out.push(format!("Light (block): {light}"));
                }
            }
            "infoBiome" => {
                if let Some(biome) = level.client_biome(host, pos).or_else(|| level.biome_at(host, pos)) {
                    let id = biome.to_string();
                    let name = host.translate(&format!("biome.{}", id.replace(':', "."))).unwrap_or_else(|| prettify(&id));
                    out.push(format!("Biome: {name}"));
                }
            }
            "infoBiomeRegistryName" => {
                if let Some(biome) = level.client_biome(host, pos).or_else(|| level.biome_at(host, pos)) {
                    out.push(format!("Biome reg name: {biome}"));
                }
            }
            "infoSlimeChunk" => {
                if dimension.ends_with("overworld") {
                    let result = match seed {
                        Some(seed) if crate::world::slime_chunk(cx, cz, seed) => "\u{a7}aYES\u{a7}r",
                        Some(_) => "\u{a7}cNO\u{a7}r",
                        None => "<world seed not known>",
                    };
                    out.push(format!("Slime chunk: {result}"));
                }
            }
            "infoBlockBreakSpeed" => out.push(format!("BBS: {:.2}", t.breaks)),
            "infoParticleCount" => {
                if let Some(s) = crate::engine::get().stats {
                    out.push(format!("P: {}", s.particles));
                }
            }
            "infoChunkUpdates" => {
                if let Some((.., pending)) = crate::engine::get().sections {
                    out.push(format!("Chunk updates: {pending}"));
                }
            }
            "infoEntities" | "infoTileEntities" => {
                if std::mem::replace(&mut entities_done, true) {
                    continue;
                }
                let Some(s) = crate::engine::get().stats else { continue };
                let mut parts = Vec::new();
                if on("infoEntities") {
                    parts.push(format!("E: {}/{}", s.drawn, s.entities));
                }
                if on("infoTileEntities") {
                    parts.push(format!("TE: {}", s.block_entities));
                }
                out.push(parts.join(" / "));
            }
            "infoEntitiesClientWorld" => {
                let Some(s) = crate::engine::get().stats else { continue };
                let client = s.entities;
                out.push(match crate::server::level(&dimension) {
                    Some(l) => format!("Entities - Client: {client} - Server: {}", l.entities),
                    None => format!("Entities - Client: {client}"),
                });
            }
            "infoLoadedChunksCount" => {
                let Some(s) = crate::engine::get().stats else { continue };
                let client = format!("Chunks[C] W: {}, {} E: {},{},{}", s.storage, s.chunks, s.entities, s.entity_sections, s.chunks);
                out.push(match crate::server::level(&dimension) {
                    Some(l) => format!("Server: {} / {} - Client: {client}", l.chunks, l.chunks),
                    None => client,
                });
            }
            "infoDifficulty" => {
                let day = day_time / 24000;
                if let Some(effective) = crate::engine::get().difficulty {
                    let special = if effective < 2.0 { 0.0 } else if effective > 4.0 { 1.0 } else { (effective - 2.0) / 2.0 };
                    out.push(format!("Local Difficulty: {effective:.2} // {special:.2} (Day {day})"));
                }
            }
            "infoSculkWarningLevel" => {
                if let Some(warning) = crate::target::own().warden {
                    let color = match warning {
                        0 => 'a',
                        1 => 'e',
                        2 => '6',
                        3 | 4 => 'c',
                        _ => 'r',
                    };
                    out.push(format!("Sculk Warning Level: \u{a7}{color}{warning}\u{a7}r"));
                }
            }
            "infoMobCaps" => {
                // `hasValidData` only after the server has answered once.
                if let Some((chunks, counts)) = crate::server::level(&dimension).and_then(|l| l.mobs) {
                    out.push(crate::lang::mob_caps(chunks, counts));
                } else if let Some(caps) = crate::servux::sync().mob_caps(&dimension) {
                    out.push(crate::lang::mob_cap_line(caps));
                }
            }
            "infoWeather" => {
                let label = if dimension.ends_with("overworld") { "Weather" } else { "Weather (Overworld)" };
                let Some(([clear, rain, thunder], raining, thundering)) = crate::server::level(&dimension).and_then(|l| l.weather).or_else(|| crate::servux::sync().weather()) else {
                    out.push("Weather: \u{a7}cDisabled, or unknown\u{a7}r".into());
                    continue;
                };
                let (kind, time) = match (raining, thundering) {
                    (true, true) => ("Thundering", thunder),
                    (true, false) => ("Raining", rain),
                    _ => ("Clear", clear),
                };
                let left = if time < 1 { String::new() } else { format!(", {} remaining", crate::target::duration(c, time as i64 * 50)) };
                out.push(format!("{label}: {kind}{left}"));
            }
            "infoServux" => {
                let flag = |name: &str| crate::options::GENERIC.iter().find(|o| o.name == name).is_some_and(|o| o.bool(c));
                let boxes = crate::options::RENDERERS.iter().find(|o| o.name == "overlayStructureMainToggle").is_some_and(|o| o.bool(c));
                if host.client_session().client_server().is_some_and(|s| s.integrated_local) {
                    let spawn = crate::overlays::SPAWN.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_default();
                    let known = if seed.is_some() { "\u{a7}aYES\u{a7}r" } else { "\u{a7}cNO\u{a7}r" };
                    let [x, y, z] = spawn;
                    out.push(format!("HudSync (Integrated Server): sP: [minecraft:overworld: {x}, {y}, {z}], wS: {known}"));
                    let (blocks, entities) = crate::target::cached(c);
                    out.push(format!("EntitySync (Integrated Server): cB: {blocks:02}, pB: 00, cE: {entities:02}, pE: 00"));
                    if boxes {
                        let distance = host.graphics_options().render_distance;
                        let count = crate::server::structures().len();
                        out.push(format!("Structures (Integrated Server): sC: {count:02}, sD: {:02}, sR: {distance:02}", distance + 2));
                    }
                } else {
                    use crate::servux::{ENTITIES, HUD, STRUCTURES};
                    let servux = crate::servux::sync();
                    let known = if servux.seed.is_some() { "\u{a7}aYES\u{a7}r" } else { "\u{a7}cNO\u{a7}r" };
                    out.push(format!("Servux Version: {}", servux.version().unwrap_or("\u{a7}cnot_connected\u{a7}r")));
                    let sync = if flag("hudDataSync") { "\u{a7}enot_connected" } else { "\u{a7}cnot_enabled" };
                    match &servux.spawn {
                        Some((d, [x, y, z])) if flag("hudDataSync") && servux.connected(HUD) => {
                            out.push(format!("HudSync: sP: [{d}: {x}, {y}, {z}], wS: {known}"));
                        }
                        _ => out.push(format!("HudSync: {sync}\u{a7}r")),
                    }
                    let [cb, pb, ce, pe] = servux.counts();
                    let backup = flag("entityDataSyncBackup") && servux.is_operator();
                    let sync = match (flag("entityDataSync"), flag("entityDataSyncBackup")) {
                        (true, _) => "\u{a7}enot_connected",
                        (false, true) => "\u{a7}dnot_operator",
                        _ => "\u{a7}cnot_enabled",
                    };
                    if flag("entityDataSync") && servux.connected(ENTITIES) {
                        out.push(format!("EntitySync: cB: {cb:02}, pB: {pb:02}, cE: {ce:02}, pE: {pe:02}"));
                    } else if !flag("entityDataSync") && backup {
                        out.push(format!("EntitySync (Backup): cB: {cb:02}, pB: {pb:02}, cE: {ce:02}, pE: {pe:02}"));
                    } else {
                        out.push(format!("EntitySync: {sync}\u{a7}r"));
                    }
                    let sync = if boxes { "\u{a7}enot_connected" } else { "\u{a7}cnot_enabled" };
                    if boxes && servux.connected(STRUCTURES) {
                        let distance = host.graphics_options().render_distance;
                        out.push(format!("Structures: sC: {:02}, sD: {:02}, sR: {distance:02}", servux.structures().len(), distance + 2));
                    } else {
                        out.push(format!("Structures: {sync}\u{a7}r"));
                    }
                }
            }
            "infoServerTPS" => {
                let servux = crate::servux::sync().ticks();
                if servux.is_none() && !host.client_session().client_server().is_some_and(|s| s.integrated_local) {
                    out.push(crate::packets::tps_line().unwrap_or_else(|| "Server TPS: <no valid data>".into()));
                    continue;
                }
                let (tps, mspt, sprinting, frozen) = if let Some(t) = servux {
                    (t.tps, t.mspt, t.sprinting, t.frozen)
                } else if let Some(l) = crate::server::level(&dimension).filter(|l| !l.tick_nanos.is_empty()) {
                    let mspt = l.tick_nanos.iter().sum::<u64>() as f64 / l.tick_nanos.len() as f64 / 1_000_000.0;
                    (if mspt <= 50.0 { l.tick_rate as f64 } else { 1000.0 / mspt }, mspt, l.sprinting, l.frozen)
                } else {
                    out.push("Server TPS: <no valid data>".into());
                    continue;
                };
                let color = if tps >= 20.0 { 'a' } else { 'c' };
                let slow = match mspt {
                    m if m <= 40.0 => 'a',
                    m if m <= 45.0 => 'e',
                    m if m <= 50.0 => '6',
                    _ => 'c',
                };
                let state = if sprinting {
                    " [\u{a7}d\u{a7}lSprinting\u{a7}r]"
                } else if frozen {
                    " [\u{a7}b\u{a7}lFrozen\u{a7}r]"
                } else {
                    ""
                };
                out.push(format!("Server TPS: \u{a7}{color}{tps:.1}\u{a7}r MSPT: \u{a7}{slow}{mspt:.1}\u{a7}r{state}"));
            }
            "infoLookingAtEntity" => out.extend(crate::target::looking_at_entity(host, c)),
            name if crate::target::TARGET_LINES.contains(&name) => out.extend(crate::target::lines(host, c, name)),
            _ => {}
        }
    }
    out
}
