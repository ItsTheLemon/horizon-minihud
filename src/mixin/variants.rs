// The client's stacks leave out components the game never reads. The patch the server sent still
// has the two that the tooltips show, by number.
fn mh_variants(stack: &ItemStack) {
    use horizon_protocol::item::{Component, WirePatch, component};
    const AXOLOTLS: [&str; 5] = ["lucy", "wild", "gold", "cyan", "blue"];
    const SALMON: [&str; 3] = ["small", "medium", "large"];
    let sent = stack.wire_patch().and_then(|p| WirePatch::decode(&p).ok()).map(|p| p.0).unwrap_or_default();
    let find = |kind: i32, id: &str, names: &[&str]| {
        let sent = sent.iter().find_map(|(k, c)| match c {
            Component::Raw(bytes) if *k == kind => bytes.first().map(|b| usize::from(*b)),
            _ => None,
        });
        sent.map(|n| names.get(n).unwrap_or(&names[0]).to_string()).or_else(|| match stack.data()?.other(id) {
            Some(horizon_core::nbt::Tag::String(s)) => Some(s.to_string_lossy().to_string()),
            _ => None,
        })
    };
    mod_minihud::item_lines::put_variants([
        find(component::AXOLOTL_VARIANT, "minecraft:axolotl/variant", &AXOLOTLS),
        find(component::SALMON_SIZE, "minecraft:salmon/size", &SALMON),
    ]);
}
