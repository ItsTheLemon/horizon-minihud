// The integrated server's level, for the info lines and the structure boxes.
fn mh_server_level(game: &Game<'_>) {
    use mod_minihud::server;
    let dimension = game.dim.id();
    if mod_minihud::villagers::wanted() {
        let registry = &game.stations().enchantments;
        let double = registry.list.iter().filter(|e| registry.in_tag("minecraft:double_trade_price", &e.id));
        mod_minihud::villagers::put_double(double.map(|e| e.id.to_string()).collect());
    }
    let Some(want) = server::wanted(dimension) else { return };
    // `DataStorage.updateStructureData`: the starts change slowly.
    let structures = want.structures.filter(|_| game.world.game_time % 20 == 0).map(|(center, radius)| {
        let mut starts = std::collections::BTreeSet::new();
        for x in center[0] - radius..=center[0] + radius {
            for z in center[1] - radius..=center[1] + radius {
                if let Some(chunk) = game.world.chunks.get(&(x, z)) {
                    starts.extend(chunk.structure_refs.iter().map(|(id, at)| (id.to_string(), *at)));
                }
            }
        }
        let Some(locator) = game.end.locator() else { return Vec::new() };
        let ends = |b: horizon_core::bounding_box::BoundingBox| [b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2]];
        let mut found = Vec::new();
        for (id, (x, z)) in starts {
            for start in locator.starts_at(x, z) {
                if start.name == id {
                    found.push(server::Structure {
                        name: id.clone(),
                        main: ends(start.bounding_box),
                        parts: start.pieces.iter().map(|p| ends(p.placed_bounding_box())).collect(),
                    });
                }
            }
        }
        found
    });
    let w = &game.world.weather;
    let level = server::Level {
        dimension: dimension.to_string(),
        mobs: game.spawn_counts.get(&game.dim).copied(),
        weather: Some(([w.clear_time, w.rain_time, w.thunder_time], w.raining, w.thundering)),
        entities: game.mobs.iter().filter(|m| !m.removed).count() + game.dropped.len() + game.orbs.len(),
        chunks: game.world.chunks.len(),
        tick_nanos: game.tick_times(),
        tick_rate: game.clock.rate(),
        sprinting: game.clock.sprinting(),
        frozen: game.clock.frozen(),
    };
    server::put(level, structures);
}
