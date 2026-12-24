//! The Generic options that code away from the mod's state asks for, as of the last client tick.

use std::sync::Mutex;

use crate::malilib::config::ConfigFile;
use crate::options;

const BOOLS: [&str; 22] = [
    "bundleDisplayBgColor", "bundleDisplayRequireShift", "bundlePreview", "inventoryPreviewVillagerBGColor",
    "shulkerBoxPreview", "shulkerDisplayBgColor", "shulkerDisplayEnderChest", "shulkerDisplayRequireShift",
    "inventoryPreviewEnabled",
    "axolotlTooltips", "salmonTooltips", "beeTooltips", "disableVanillaBeeTooltips", "bundleTooltips", "customModelTooltips", "foodTooltips", "honeyTooltips", "itemModelTooltips", "itemModelTooltipsShowVanilla", "lodestoneTooltips",
    "mapPreview", "mapPreviewRequireShift",
];

static FILL_LEVEL: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(64);

static MAP_SIZE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(160);

static VALUES: Mutex<([bool; 22], i64)> = Mutex::new(([false; 22], 9));

pub fn update(c: &ConfigFile) {
    let option = |name: &str| options::GENERIC.iter().find(|o| o.name == name);
    let bools = BOOLS.map(|name| option(name).is_some_and(|o| o.bool(c)));
    let width = option("bundleDisplayRowWidth").map_or(9, |o| o.int(c) as i64);
    FILL_LEVEL.store(option("bundleTooltipsFillLevel").map_or(64, |o| o.int(c) as i64), std::sync::atomic::Ordering::Relaxed);
    MAP_SIZE.store(option("mapPreviewSize").map_or(160, |o| o.int(c) as i64), std::sync::atomic::Ordering::Relaxed);
    *VALUES.lock().unwrap_or_else(|e| e.into_inner()) = (bools, width);
}

pub fn bool(name: &str) -> bool {
    let values = VALUES.lock().unwrap_or_else(|e| e.into_inner());
    BOOLS.iter().position(|n| *n == name).is_some_and(|i| values.0[i])
}

pub fn int(_name: &str) -> i64 {
    VALUES.lock().unwrap_or_else(|e| e.into_inner()).1
}

/// `bundleTooltipsFillLevel`.
pub fn fill_level() -> i64 {
    FILL_LEVEL.load(std::sync::atomic::Ordering::Relaxed)
}

/// `mapPreviewSize`.
pub fn map_size() -> i32 {
    MAP_SIZE.load(std::sync::atomic::Ordering::Relaxed) as i32
}
