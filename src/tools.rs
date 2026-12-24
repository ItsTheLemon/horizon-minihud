//! NBT and item component reads the previews and info lines share.

use mod_api::{ClientHost, ItemStack, Tag};

pub(crate) fn number(tag: &Tag) -> Option<f64> {
    match tag {
        Tag::Byte(v) => Some(f64::from(*v)),
        Tag::Short(v) => Some(f64::from(*v)),
        Tag::Int(v) => Some(f64::from(*v)),
        Tag::Long(v) => Some(*v as f64),
        Tag::Float(bits) => Some(f64::from(f32::from_bits(*bits))),
        Tag::Double(bits) => Some(f64::from_bits(*bits)),
        _ => None,
    }
}

pub(crate) fn string(tag: &Tag) -> Option<String> {
    match tag {
        Tag::String(s) => Some(s.to_string_lossy().to_string()),
        _ => None,
    }
}

pub(crate) fn field<'a>(tag: &'a Tag, name: &str) -> Option<&'a Tag> {
    match tag {
        Tag::Compound(c) => c.iter().find(|(k, _)| k.to_string_lossy() == name).map(|(_, v)| v),
        _ => None,
    }
}

/// The stack's component: its own, else the item's default.
pub(crate) fn component(host: &dyn ClientHost, stack: &ItemStack, name: &str) -> Option<Tag> {
    stack
        .components()
        .and_then(|c| c.as_nbt().iter().find(|(k, _)| k.to_string_lossy() == name).map(|(_, v)| v.clone()))
        .or_else(|| host.item_default_component(stack.item(), name))
}
