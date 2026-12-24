//! Texts of `minihud.info_line` built from several keys.

use crate::malilib::config::ConfigFile;
use crate::target::duration;

pub fn gene(which: &str, gene: &str, recessive: bool) -> String {
    let label = if which == "main_gene" { "Main gene" } else { "Hidden gene" };
    format!("{label}: \u{a7}b{gene}\u{a7}r ({})", if recessive { "recessive" } else { "dominant" })
}

/// `InfoLineCopperAging`.
pub fn copper(c: &ConfigFile, state: &str, age: i64, game_time: i64) -> String {
    match age {
        -2 => return format!("Copper Golem: \u{a7}b{state}\u{a7}r [\u{a7}6\u{a7}lWaxed\u{a7}r]"),
        -1 => return format!("Copper Golem: \u{a7}b{state}\u{a7}r"),
        _ => {}
    }
    let left = age - game_time;
    if left < 1 {
        return format!("Copper Golem: \u{a7}b{state}\u{a7}r");
    }
    let millis = (left as f64 * 3.6 * 1000.0) as i64 / 60;
    let (day, ticks) = (left / 24000, left % 24000);
    let game = format!(
        "MC: ({day} days), {:02}:{:02}:{:02}",
        (ticks / 1000 + 6) % 24,
        (ticks as f64 / 16.666666) as i64 % 60,
        (ticks as f64 / 0.277777) as i64 % 60
    );
    let real = format!("\u{a7}e{} remains\u{a7}r", duration(c, millis));
    let tick = format!("Ticks: {left}");
    let text = match c.string("Generic", "copperAgingMode", "mc_time") {
        "real_ticks" => format!("[{tick}] / {real}"),
        "mc_ticks" => format!("{game} [{tick}]"),
        "mc_real" => format!("{game} / {real}"),
        "mc_time" => game,
        "none" => return format!("Copper Golem: \u{a7}b{state}\u{a7}r"),
        "real_time" => real,
        "ticks" => tick,
        _ => format!("{game} [{tick}] / {real}"),
    };
    format!("Copper Golem: \u{a7}b{state}\u{a7}r / {text}")
}

/// `InfoLineMobCaps`: `MobCapDataHandler.updateIntegratedServerMobCaps` and `getFormattedInfoLine`.
pub fn mob_caps(spawnable: i32, counts: [i32; 8]) -> String {
    // `MobCategory.getMaxInstancesPerChunk`; `clamp(max * (chunks / 289), 0, max)`, then no less than the category's own maximum.
    let maxima = [70, 10, 15, 5, 5, 5, 20, -1];
    mob_cap_line(std::array::from_fn(|i| {
        let max: i32 = maxima[i];
        let scaled = max * (spawnable / 289);
        (counts[i], if scaled < 0 { 0 } else { scaled.min(max) }.max(max))
    }))
}

/// The line from each category's count and cap.
pub fn mob_cap_line(caps: [(i32, i32); 8]) -> String {
    // The colours of each `mobcap.cap` text.
    const KINDS: [(&str, &str); 8] = [("c", "c"), ("a", "a"), ("7", "7"), ("d", "7"), ("9", "b"), ("b", "b"), ("9", "b"), ("f", "b")];
    let caps: Vec<String> = KINDS
        .iter()
        .zip(caps)
        .map(|(&(color, after), (current, cap))| {
            if current >= cap && cap >= 0 {
                format!("\u{a7}{color}\u{a7}l{current}\u{a7}r\u{a7}{after} / {cap}\u{a7}r")
            } else {
                format!("\u{a7}{color}{current} / {cap}\u{a7}r")
            }
        })
        .collect();
    let [ho, pa, am, ax, uwc, wc, wa, mi] = &caps[..] else { return String::new() };
    format!("Mob Caps: Ho: {ho} Pa: {pa} Am: {am}, Ax: {ax}, UWC: {uwc}, WC: {wc}, WA: {wa}, Mi: {mi}")
}
