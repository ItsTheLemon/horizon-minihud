//! `MiscUtils.add*Tooltip` and `disableVanillaBeeTooltips`: MiniHUD's lines on item tooltips.

use mod_api::{ClientHost, ItemStack, Tag, Text};

use crate::flags;
use crate::tools::{component, field, number, string};

const AXOLOTL: [(&str, u32); 5] = [("lucy", 0xffc7ec), ("wild", 0x8c6c50), ("gold", 0xfad41b), ("cyan", 0xe8f7fb), ("blue", 0xb6b5fe)];

/// The axolotl variant and salmon size of the stack whose tooltip is being built.
static VARIANTS: std::sync::Mutex<[Option<String>; 2]> = std::sync::Mutex::new([None, None]);

pub fn put_variants(found: [Option<String>; 2]) {
    *VARIANTS.lock().unwrap_or_else(|e| e.into_inner()) = found;
}

fn variant(i: usize) -> Option<String> {
    VARIANTS.lock().unwrap_or_else(|e| e.into_inner())[i].clone()
}

fn plain(text: String) -> (Text, u32) {
    (Text::literal(text), u32::MAX)
}

fn list(tag: Option<Tag>) -> Vec<Tag> {
    match tag {
        Some(Tag::List(l)) => l.iter().cloned().collect(),
        _ => Vec::new(),
    }
}

/// The items in a bundle's contents.
fn bundled(host: &dyn ClientHost, stack: &ItemStack) -> Option<Vec<ItemStack>> {
    let Some(Tag::List(l)) = component(host, stack, "minecraft:bundle_contents") else { return None };
    Some(l.iter().filter_map(|t| if let Tag::Compound(c) = t { ItemStack::from_nbt(host, c) } else { None }).collect())
}

fn has_bees(host: &dyn ClientHost, stack: &ItemStack) -> bool {
    !list(component(host, stack, "minecraft:bees")).is_empty()
}

fn max_stack(host: &dyn ClientHost, stack: &ItemStack) -> f64 {
    component(host, stack, "minecraft:max_stack_size").as_ref().and_then(number).unwrap_or(64.0).max(1.0)
}

/// `BundleContents.weight`, in 64ths and exact for vanilla's stack sizes.
fn weight(host: &dyn ClientHost, items: &[ItemStack]) -> f64 {
    items
        .iter()
        .map(|s| {
            let one = if let Some(inner) = bundled(host, s) {
                4.0 + weight(host, &inner)
            } else if has_bees(host, s) {
                64.0
            } else {
                64.0 / max_stack(host, s)
            };
            one * f64::from(s.count())
        })
        .sum()
}

/// `InventoryUtils.recalculateBundleSize`.
fn recount(host: &dyn ClientHost, items: &[ItemStack], max: i64) -> i64 {
    let mut count = 0;
    for s in items {
        let n = i64::from(s.count());
        if has_bees(host, s) {
            return 64;
        } else if let Some(inner) = bundled(host, s) {
            count += 4 + recount(host, &inner, max);
        } else if max_stack(host, s) != 64.0 {
            let fraction = n as f32 / max_stack(host, s) as f32;
            if fraction == 1.0 {
                return 64;
            }
            count += (64.0 * fraction) as i64;
        } else {
            count += n.min(max);
        }
    }
    count
}

fn bees(host: &dyn ClientHost, stack: &ItemStack, out: &mut Vec<(Text, u32)>) {
    let bees = list(component(host, stack, "minecraft:bees"));
    if bees.is_empty() {
        return;
    }
    let mut babies = 0;
    for bee in &bees {
        let ticks = field(bee, "ticks_in_hive").and_then(number).unwrap_or(0.0);
        let data = field(bee, "entity_data");
        let get = |key: &str| data.and_then(|d| field(d, key));
        let age = get("Age").and_then(number).unwrap_or(-1.0);
        if age + ticks < 0.0 {
            babies += 1;
        }
        let name = get("CustomName").and_then(|n| string(n).or_else(|| field(n, "text").and_then(string)));
        if let Some(name) = name {
            out.push(plain(format!("\u{a7}7- {name}\u{a7}r")));
        }
    }
    let count = bees.len();
    out.push(plain(if babies > 0 {
        format!("\u{a7}7Contains \u{a7}f{count}\u{a7}7 bee(s), (\u{a7}f{babies}\u{a7}7 babies)\u{a7}r")
    } else {
        format!("\u{a7}7Contains \u{a7}f{count}\u{a7}7 bee(s)\u{a7}r")
    }));
}

/// The lines between the item's own and the durability, id and component count.
fn last(host: &dyn ClientHost, stack: &ItemStack) -> Vec<(Text, u32)> {
    let mut out = Vec::new();
    let id = stack.item().id(host).to_string();
    let get = |name: &str| component(host, stack, name);
    if flags::bool("axolotlTooltips") && id == "minecraft:axolotl_bucket" {
        let name = variant(0).unwrap_or_default();
        let n = AXOLOTL.iter().position(|a| a.0 == name).unwrap_or(0);
        let mut line = Text::literal("\u{a7}7Variant: ".to_string());
        let mut value = Text::literal(format!("{} [{n}]", AXOLOTL[n].0));
        value.style.color = Some(format!("#{:06X}", AXOLOTL[n].1));
        line.children.push(value);
        out.push((line, u32::MAX));
    }
    if flags::bool("salmonTooltips") && id == "minecraft:salmon_bucket" {
        let size = variant(1).unwrap_or("medium".into());
        out.push(plain(format!("\u{a7}7Size: \u{a7}r{size}")));
    }
    if flags::bool("beeTooltips") {
        bees(host, stack, &mut out);
    }
    if flags::bool("customModelTooltips")
        && let Some(data) = get("minecraft:custom_model_data")
    {
        let first = |key: &str| field(&data, key).and_then(|l| list(Some(l.clone())).into_iter().next());
        if let Some(v) = first("floats").as_ref().and_then(number) {
            out.push(plain(format!("\u{a7}7CustomModel {v:.1}\u{a7}r")));
        }
        if let Some(v) = first("flags").as_ref().and_then(number) {
            out.push(plain(format!("\u{a7}7CustomModel {}\u{a7}r", v != 0.0)));
        }
        if let Some(v) = first("strings").as_ref().and_then(string) {
            out.push(plain(format!("\u{a7}7CustomModel {v}\u{a7}r")));
        }
        if let Some(v) = first("colors").as_ref().and_then(number) {
            out.push(plain(format!("\u{a7}7CustomModel {}\u{a7}r", v as i64)));
        }
    }
    if flags::bool("itemModelTooltips")
        && let Some(model) = get("minecraft:item_model").as_ref().and_then(string)
        && (flags::bool("itemModelTooltipsShowVanilla") || !(model.starts_with("minecraft:") || !model.contains(':')))
    {
        let model = if model.contains(':') { model } else { format!("minecraft:{model}") };
        out.push(plain(format!("\u{a7}7Model [{model}]\u{a7}r")));
    }
    if flags::bool("foodTooltips")
        && let Some(food) = get("minecraft:food")
    {
        let value = |key: &str| field(&food, key).and_then(number).unwrap_or(0.0);
        out.push(plain(format!("\u{a7}7Restores \u{a7}b{:.1}\u{a7}7, Saturation \u{a7}b{:.1}\u{a7}r", value("nutrition") / 2.0, value("saturation"))));
    }
    let hive = id == "minecraft:beehive" || id == "minecraft:bee_nest";
    if flags::bool("honeyTooltips")
        && hive
        && let Some(state @ Tag::Compound(_)) = get("minecraft:block_state")
    {
        let empty = matches!(&state, Tag::Compound(c) if c.iter().next().is_none());
        if !empty {
            let level = field(&state, "honey_level").and_then(string).unwrap_or("0".into());
            out.push(plain(format!("\u{a7}7Honey level is \u{a7}f{level}\u{a7}7/\u{a7}f5\u{a7}r")));
        }
    }
    if flags::bool("lodestoneTooltips")
        && let Some(target) = get("minecraft:lodestone_tracker").as_ref().and_then(|t| field(t, "target"))
    {
        let dimension = field(target, "dimension").and_then(string).unwrap_or_default();
        let path = dimension.split_once(':').map_or(dimension.as_str(), |d| d.1);
        let at: Vec<i64> = match field(target, "pos") {
            Some(Tag::IntArray(v)) => v.iter().map(|&n| i64::from(n)).collect(),
            _ => return out,
        };
        if let [x, y, z] = at[..] {
            out.push(plain(format!("\u{a7}7{path} [{x}, {y}, {z}]\u{a7}r")));
        }
    }
    out
}

pub fn add(host: &dyn ClientHost, stack: &ItemStack, lines: &mut Vec<(Text, u32)>, advanced: bool) {
    let key = |t: &Text| match &t.content {
        mod_api::text::TextContent::Translatable { key, .. } => key.clone(),
        _ => String::new(),
    };
    if flags::bool("disableVanillaBeeTooltips") {
        let (bee, honey) = (flags::bool("beeTooltips"), flags::bool("honeyTooltips"));
        // The lines come translated: known by the text before their first number.
        let start = |key: &str| host.translate(key).and_then(|t| t.split('%').next().map(str::to_string)).filter(|t| !t.is_empty());
        let hive = matches!(stack.item().id(host).to_string().as_str(), "minecraft:beehive" | "minecraft:bee_nest");
        for name in [bee.then_some("container.beehive.bees"), (honey && hive).then_some("container.beehive.honey")].into_iter().flatten() {
            let start = start(name);
            lines.retain(|(t, _)| key(t) != name && !start.as_ref().is_some_and(|s| t.plain().starts_with(s.as_str())));
        }
    }
    let mut end = lines.len();
    if advanced {
        let id = stack.item().id(host).to_string();
        let tail = |t: &Text| key(t) == "item.components" || key(t) == "item.durability" || t.plain() == id;
        while end > 1 && tail(&lines[end - 1].0) {
            end -= 1;
        }
    }
    for (i, line) in last(host, stack).into_iter().enumerate() {
        lines.insert(end + i, line);
    }
    let id = stack.item().id(host).to_string();
    if flags::bool("bundleTooltips")
        && id.ends_with("bundle")
        && let Some(items) = bundled(host, stack)
    {
        let max = flags::fill_level();
        let (count, percent) = if max != 64 {
            let count = recount(host, &items, max);
            (count, 100.0 * (count as f32 / max as f32))
        } else {
            let w = weight(host, &items);
            (w as i64, 100.0 * (w / 64.0) as f32)
        };
        let color = if count > max { 'c' } else { 'a' };
        lines.insert(lines.len().min(1), plain(format!("\u{a7}7{count:02}/{max:02} (\u{a7}{color}{percent:.2}%\u{a7}7)")));
    }
}
