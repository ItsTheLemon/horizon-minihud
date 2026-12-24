// What a client knows of the entity it looks at on a server: the `parseEnt` half of the entity lines.
use super::*;
pub(in crate::game) fn read(game: &mut Game<'_>) {
    let Some(entity) = mod_minihud::target::remote() else { return };
    let nbt = match game.native_client_entity_target(entity) {
        None | Some(Target::Player) => None,
        Some(target) => game.command_target_nbt(target),
    };
    if let Some(Tag::Compound(nbt)) = nbt {
        mod_minihud::target::put_remote(entity, nbt);
    }
}

pub(in crate::game) fn packet(game: &Game<'_>, packet: &horizon_protocol::packets::play::Clientbound) {
    use horizon_protocol::entity_data::Value;
    use horizon_protocol::packets::play::Clientbound as C;
    use mod_minihud::packets;
    match packet {
        C::Login(_) | C::Respawn(_) => packets::clear(),
        C::AddEntity(p) => packets::forget(p.id),
        C::RemoveEntities(p) => p.ids.iter().for_each(|id| packets::forget(*id)),
        C::SetEntityData(p) => {
            for (index, _, value) in &p.values {
                if let (9, Value::Float(health)) = (*index, value) {
                    packets::health(p.id, *health);
                }
            }
        }
        C::EntityEvent(p) if p.event == 3 => packets::health(p.id, 0.0),
        C::UpdateAttributes(p) => {
            for (index, name) in packets::ATTRIBUTES.into_iter().enumerate() {
                let Some(id) = game.motion.attributes.id(name) else { continue };
                let Some(s) = p.values.iter().find(|v| v.attribute == id.registry_id()) else { continue };
                // `AttributeInstance.getValue`
                let amounts = |op: i32| s.modifiers.iter().filter(move |m| m.operation == op).map(|m| m.amount);
                let base = s.base + amounts(0).sum::<f64>();
                let value = base + amounts(1).map(|a| base * a).sum::<f64>();
                packets::attribute(p.id, index, amounts(2).fold(value, |v, a| v * (1.0 + a)));
            }
        }
        C::TagQuery(p) => mod_minihud::servux::sync().query(p.transaction, p.tag.clone(), mod_minihud::servux::now()),
        C::Commands(_) => mod_minihud::servux::sync().commands(mod_minihud::servux::now()),
        C::SetTime(p) if game.integrated.is_none() => packets::time(p.game_time as i64),
        C::TickingState(p) => packets::tick_rate(p.rate, p.frozen),
        _ => {}
    }
}
