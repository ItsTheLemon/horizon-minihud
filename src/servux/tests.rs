//! The bytes, made as the Java's codecs make them, and what goes out when.
use super::*;

fn compound(e: Vec<(&str, Tag)>) -> Tag {
    Tag::compound(e)
}
fn text(s: &str) -> Tag {
    Tag::String(s.into())
}
fn settings(on: [bool; 3], backup: bool) -> Settings {
    Settings { on, backup, refresh: 0.5, timeout: 2.0, rate: 10, loggers: [true, false] }
}
fn offer(s: &mut Sync) {
    s.receive("minecraft:register", b"servux:structures\0servux:entity_data\0servux:hud_metadata", 1, 0);
}
fn meta(c: usize, version: i32, more: Vec<(&'static str, Tag)>) -> Vec<u8> {
    let mut e = vec![("version", Tag::Int(version)), ("servux", text("servux-fabric-26.3-0.9.0"))];
    e.extend(more);
    let _ = c;
    [vec![1], network(compound(e))].concat()
}
fn body(kind: i32, rest: &[u8]) -> Vec<u8> {
    let mut b = Vec::new();
    varint(&mut b, kind);
    b.extend(rest);
    b
}
/// `PacketSplitter.send`
fn split(kind: i32, whole: &[u8], size: usize) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for (i, part) in whole.chunks(size).enumerate() {
        let mut b = Vec::new();
        if i == 0 {
            varint(&mut b, whole.len() as i32);
        }
        b.extend(part);
        out.push(body(kind, &b));
    }
    out
}
fn payloads(out: &[Out], channel: &str) -> Vec<Vec<u8>> {
    out.iter().filter_map(|o| match o { Out::Payload(c, b) if *c == channel => Some(b.clone()), _ => None }).collect()
}
/// A joined server with Servux, all connected.
fn connected() -> Sync {
    let mut s = Sync::default();
    s.join(1);
    offer(&mut s);
    s.tick(10, settings([true; 3], false));
    s.take();
    s.receive(CHANNELS[0], &meta(0, 3, vec![("timeout", Tag::Int(600))]), 20, 0);
    s.receive(CHANNELS[1], &meta(1, 2, vec![]), 20, 0);
    s.receive(CHANNELS[2], &meta(2, 3, vec![("spawnPosX", Tag::Int(8)), ("spawnPosY", Tag::Int(70)), ("spawnPosZ", Tag::Int(-9)), ("worldSeed", Tag::Long(-42))]), 20, 0);
    s
}

#[test]
fn exact_bytes() {
    // writeVarInt(3), then writeNbt of {version: 3}: 10, TAG_Int, "version", 3, end.
    let mut s = Sync::default();
    s.join(1);
    offer(&mut s);
    s.tick(10, settings([true, false, false], false));
    let mut want = vec![3u8, 10, 3, 0, 7];
    want.extend(b"version");
    want.extend([0, 0, 0, 3, 0]);
    assert_eq!(s.take(), vec![Out::Payload("minecraft:register", b"servux:structures".to_vec()), Out::Payload("servux:structures", want)]);
    // The custom payload packet: the channel as a string, then the bytes.
    assert_eq!(packet(&Out::Payload("a:b", vec![9])), ("minecraft:custom_payload", vec![3, b'a', b':', b'b', 9]));
    // BlockPos.asLong of (1, 2, 3) and the tag queries.
    assert_eq!(pack([1, 2, 3]), (1 << 38) | (3 << 12) | 2);
    for p in [[-30_000_000, -64, 29_999_999], [5, 319, -1], [0, 0, 0]] {
        assert_eq!(unpack(pack(p)), p);
    }
    assert_eq!(packet(&Out::Query(300, Key::Entity(5))), ("minecraft:entity_tag_query", vec![0xac, 2, 5]));
    assert_eq!(packet(&Out::Query(0, Key::Block([0, 1, 0]))), ("minecraft:block_entity_tag_query", vec![0, 0, 0, 0, 0, 0, 0, 0, 1]));
}

#[test]
fn data_form() {
    // DataByteBufUtils: u32 length, gzip, a compound with an empty name.
    let c = compound(vec![("a", Tag::Byte(1))]);
    let b = data(c.clone());
    let n = u32::from_be_bytes(b[..4].try_into().unwrap()) as usize;
    assert_eq!(n, b.len() - 4);
    let mut plain = Vec::new();
    flate2::read::GzDecoder::new(&b[4..]).read_to_end(&mut plain).unwrap();
    assert_eq!(plain, [10, 0, 0, 1, 0, 1, b'a', 1, 0]);
    assert_eq!(read_data(&mut &b[..]), Some(c));
    let b = data(empty());
    let mut plain = Vec::new();
    flate2::read::GzDecoder::new(&b[4..]).read_to_end(&mut plain).unwrap();
    assert_eq!(plain, [0]);
    assert_eq!(read_data(&mut &b[..]), Some(empty()));
    // Cut off or nonsense: no answer, no panic.
    assert_eq!(read_data(&mut &b[..6]), None);
    assert_eq!(read_data(&mut &[0, 0, 0, 2, 0x1f, 0x8b][..]), None);
    assert_eq!(read_data(&mut &[0, 0, 0, 1, 10][..]), None);
}

#[test]
fn nothing_without_the_channel() {
    let mut s = Sync::default();
    s.join(1);
    s.receive("minecraft:register", b"other:mod\0servux:litematics", 1, 0);
    for t in 0..400 {
        s.get(Key::Entity(4), 10 + t * 50);
        s.tick(10 + t * 50, settings([true; 3], false));
    }
    assert_eq!(s.take(), vec![]);
    assert!(!s.connected(0) && !s.connected(1) && !s.connected(2));
    // A message on a channel that was never opened is dropped.
    s.receive(CHANNELS[1], &meta(1, 2, vec![]), 30_000, 0);
    assert!(!s.connected(1));
    s.logout();
    assert_eq!(s.take(), vec![]);
}

#[test]
fn metadata_answers() {
    let mut s = connected();
    assert!(s.connected(0) && s.connected(1) && s.connected(2));
    assert_eq!(s.version(), Some("servux-fabric-26.3-0.9.0"));
    assert_eq!(s.spawn, Some(("minecraft:overworld".into(), [8, 70, -9])));
    assert_eq!(s.seed, Some(-42));
    // Recipes, spawn, loggers.
    let hud = payloads(&s.take(), CHANNELS[2]);
    assert_eq!(hud.iter().map(|b| b[0]).collect::<Vec<_>>(), [6, 4, 8]);
    let loggers = read_data(&mut &hud[2][1..]).unwrap();
    assert_eq!((flag(&loggers, "TPS"), flag(&loggers, "MOB_CAPS"), int(&loggers, "version")), (Some(true), Some(false), Some(3)));
    // Nobody answers for four seconds: given up.
    let mut s = Sync::default();
    offer(&mut s);
    s.tick(10, settings([false, true, false], false));
    s.take();
    s.tick(4100, settings([false, true, false], false));
    assert!(s.links[1].locked);
    s.tick(9000, settings([false, true, false], false));
    assert_eq!(s.take(), vec![]);
}

#[test]
fn wrong_version() {
    for (version, goodbye) in [(9, 1), (1, 0)] {
        let mut s = Sync::default();
        offer(&mut s);
        s.tick(10, settings([false, true, false], false));
        s.take();
        s.receive(CHANNELS[1], &meta(1, version, vec![]), 20, 0);
        assert!(!s.connected(1));
        let out = s.take();
        assert_eq!(payloads(&out, CHANNELS[1]).iter().filter(|b| b[0] == 7).count(), goodbye);
        assert_eq!(payloads(&out, "minecraft:unregister"), vec![CHANNELS[1].as_bytes().to_vec()]);
        s.tick(5000, settings([false, true, false], false));
        assert_eq!(s.take(), vec![]);
    }
}

#[test]
fn entities() {
    let mut s = connected();
    s.take();
    assert!(s.get(Key::Block([1, 2, 3]), 100).is_none());
    assert!(s.get(Key::Entity(300), 100).is_none());
    // Asked once only while the answer is awaited.
    assert!(s.get(Key::Entity(300), 120).is_none());
    s.tick(150, settings([true; 3], false));
    let mut block = vec![3u8];
    block.extend(pack([1, 2, 3]).to_be_bytes());
    assert_eq!(payloads(&s.take(), CHANNELS[1]), vec![block, vec![4, 0xac, 2]]);
    let chest = compound(vec![("id", text("minecraft:chest"))]);
    s.receive(CHANNELS[1], &body(5, &[pack([1, 2, 3]).to_be_bytes().to_vec(), data(chest.clone())].concat()), 160, 0);
    s.receive(CHANNELS[1], &body(6, &[vec![0xac, 2], data(chest.clone())].concat()), 160, 0);
    let Tag::Compound(chest) = chest else { unreachable!() };
    assert_eq!(s.get(Key::Block([1, 2, 3]), 200), Some(chest.clone()));
    assert_eq!(s.get(Key::Entity(300), 200), Some(chest));
    assert_eq!(s.counts(), [1, 0, 1, 0]);
    // Old: asked again, still shown; then forgotten.
    assert!(s.get(Key::Entity(300), 900).is_some());
    assert_eq!(s.counts(), [1, 0, 1, 1]);
    s.tick(60_000, settings([true; 3], false));
    assert_eq!(s.counts()[2], 0);
}

#[test]
fn vanilla_backup() {
    let mut s = Sync::default();
    s.join(1);
    s.tick(10, settings([false, true, false], true));
    s.get(Key::Entity(5), 100);
    s.tick(150, settings([false, true, false], true));
    assert_eq!(s.take(), vec![Out::Query(FIRST_QUERY, Key::Entity(5))]);
    assert!(!s.is_operator());
    s.query(FIRST_QUERY, compound(vec![("Health", Tag::Float(1))]), 200);
    assert!(s.is_operator() && s.get(Key::Entity(5), 210).is_some());
    // Never answered: no more questions after a quarter of an hour.
    let mut s = Sync::default();
    s.join(1);
    s.tick(1000, settings([false, true, false], true));
    s.get(Key::Entity(5), 900_100);
    s.tick(900_200, settings([false, true, false], true));
    assert_eq!(s.take(), vec![]);
    // Switched off: none at all.
    let mut s = Sync::default();
    s.join(1);
    s.tick(10, settings([false, true, false], false));
    s.get(Key::Entity(5), 100);
    s.tick(150, settings([false, true, false], false));
    assert_eq!(s.take(), vec![]);
}

#[test]
fn structures_in_slices() {
    let mut s = connected();
    s.take();
    let part = |b: [i32; 6]| compound(vec![("BB", Tag::IntArray(b.to_vec()))]);
    let start = |id: &str, grow: i8| {
        compound(vec![
            ("id", text(id)),
            ("ExpandBox", Tag::Byte(grow)),
            ("Children", Tag::List(vec![part([0, 60, 0, 10, 70, 10]), part([-5, 62, 3, 4, 80, 30])])),
        ])
    };
    let whole = data(compound(vec![("Structures", Tag::List(vec![start("minecraft:village_plains", 1), start("minecraft:mineshaft", 0)]))]));
    let slices = split(2, &whole, 40);
    assert!(slices.len() > 2);
    for (i, b) in slices.iter().enumerate() {
        assert_eq!(s.structures().len(), 0, "before slice {i}");
        s.receive(CHANNELS[0], b, 30, 100);
    }
    let all = s.structures();
    assert_eq!(all.len(), 2);
    assert_eq!((all[0].name.as_str(), all[0].main, all[0].parts.len()), ("minecraft:village_plains", [-17, 48, -12, 22, 92, 42], 2));
    assert_eq!(all[1].main, [-5, 60, 0, 10, 80, 30]);
    // The same again replaces; a much later one lets the old go.
    for b in &slices {
        s.receive(CHANNELS[0], b, 40, 200);
    }
    assert_eq!(s.structures().len(), 2);
    let one = data(compound(vec![("Structures", Tag::List(vec![start("minecraft:igloo", 0)]))]));
    for b in split(2, &one, 32_762) {
        s.receive(CHANNELS[0], &b, 50, 200 + 900_001);
    }
    assert_eq!(s.structures().len(), 1);
    // Switched off: unregister, gone.
    s.tick(60, settings([false, true, true], false));
    let mut bye = vec![4u8];
    bye.extend(network(empty()));
    assert_eq!(payloads(&s.take(), CHANNELS[0]), vec![bye]);
    assert!(!s.connected(0) && s.structures().is_empty());
}

#[test]
fn hud_data() {
    let mut s = connected();
    s.take();
    let weather = compound(vec![("SetRaining", Tag::Int(100)), ("isRaining", Tag::Byte(1))]);
    s.receive(CHANNELS[2], &body(5, &data(weather)), 30, 0);
    s.tick(40, settings([true; 3], false));
    assert_eq!(s.weather(), Some(([-1, 99, -1], true, false)));
    let caps = (0..8).map(|i| compound(vec![("current", Tag::Int(i)), ("cap", Tag::Int(70))])).collect();
    let tick = compound(vec![
        ("TPS", compound(vec![
            ("mspt", Tag::Double(12.3456f64.to_bits())),
            ("tps", Tag::Double(20f64.to_bits())),
            ("sprintTicks", Tag::Long(0)),
            ("frozen", Tag::Byte(0)),
            ("sprinting", Tag::Byte(0)),
            ("stepping", Tag::Byte(0)),
        ])),
        ("MOB_CAPS", compound(vec![("minecraft:overworld", compound(vec![("WorldTick", Tag::Long(5)), ("cap_count", Tag::Int(8)), ("cap_data", Tag::List(caps))]))])),
    ]);
    s.receive(CHANNELS[2], &body(7, &data(tick)), 30, 0);
    let t = s.ticks().unwrap();
    assert_eq!((t.mspt, t.tps, t.frozen), (12.35, 20.0, false));
    assert_eq!(s.mob_caps("minecraft:overworld").unwrap()[3], (3, 70));
    assert_eq!(s.mob_caps("minecraft:the_end"), None);
    let recipe = compound(vec![
        ("id_reg", text("minecraft:recipe")),
        ("id_value", text("minecraft:iron_ingot_from_smelting_raw_iron")),
        ("recipe", compound(vec![("experience", Tag::Float(0.7f32.to_bits()))])),
    ]);
    let whole = data(compound(vec![("RecipeManager", Tag::List(vec![recipe]))]));
    for b in split(11, &whole, 50) {
        s.receive(CHANNELS[2], &b, 30, 0);
    }
    assert!((s.experience("minecraft:iron_ingot_from_smelting_raw_iron").unwrap() - 0.7).abs() < 1e-6);
}

#[test]
fn nonsense_is_survived() {
    let mut s = connected();
    for c in 0..3 {
        for kind in 0..14 {
            for rest in [&[][..], &[0xff; 5], &[0xff; 40], &[0, 0, 0, 9, 1], &[5, 1, 2]] {
                s.receive(CHANNELS[c], &body(kind, rest), 30, 0);
            }
        }
    }
}
