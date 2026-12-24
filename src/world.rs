//! `HudDataManager`'s world seed: the integrated server's own, else the one kept in the world's
//! `config/minihud/` file, set by `/seed`'s answer or `minihud-seed <n>` in chat.
use std::sync::Mutex;

use mod_api::{text::TextContent, ClientHost, Text};

use crate::malilib::json::Json;

/// The integrated server's seed, read on its thread.
pub static SERVER_SEED: Mutex<Option<i64>> = Mutex::new(None);

#[derive(Default)]
pub struct WorldData {
    file: String,
    seed: Option<i64>,
}

impl WorldData {
    pub fn clear(&mut self) {
        self.file.clear();
        self.seed = None;
    }

    /// Reads `data_storage.seed` when the world or dimension changes.
    pub fn update(&mut self, host: &dyn ClientHost) {
        let Some(file) = crate::shapes::storage_file(host) else { return };
        if file != self.file {
            self.seed = std::fs::read_to_string(&file).ok().and_then(|t| Json::parse(&t)).and_then(|root| {
                match root.get("data_storage")?.get("seed")? {
                    Json::Num(n) => n.parse().ok(),
                    _ => None,
                }
            });
            self.file = file;
        }
    }

    pub fn stored(&self) -> Option<i64> {
        self.seed
    }

    pub fn seed(&self, host: &dyn ClientHost) -> Option<i64> {
        let integrated = host.client_session().client_server().is_some_and(|s| s.integrated_local);
        if integrated {
            return SERVER_SEED.lock().unwrap().or(self.seed);
        }
        crate::servux::sync().seed.or(self.seed)
    }

    /// Keeps the seed, leaving the rest of the world's file as it was.
    pub fn set(&mut self, host: &dyn ClientHost, seed: i64) {
        self.update(host);
        self.seed = Some(seed);
        if self.file.is_empty() {
            return;
        }
        store(&self.file, &["data_storage", "seed"], Json::Num(seed.to_string()));
    }
}

/// The value at `path` in a world's `config/minihud/` file.
pub fn read(file: &str, path: &[&str]) -> Option<Json> {
    let root = Json::parse(&std::fs::read_to_string(file).ok()?)?;
    path.iter().try_fold(&root, |at, key| at.get(key)).cloned()
}

/// Sets the value at `path` in a world's file, leaving the rest as it was.
pub fn store(file: &str, path: &[&str], value: Json) {
    let mut root = match std::fs::read_to_string(file) {
        Ok(text) => match Json::parse(&text) {
            Some(root) => root,
            // Never replace a file that didn't parse.
            None => return,
        },
        Err(_) => Json::Obj(Vec::new()),
    };
    let Some((last, parents)) = path.split_last() else { return };
    parents.iter().fold(&mut root, |at, key| at.child(key)).set(last, value);
    if let Some(dir) = std::path::Path::new(file).parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let temp = format!("{file}.tmp");
    if std::fs::write(&temp, root.write()).is_ok() {
        let _ = std::fs::rename(&temp, file);
    }
}

/// The number in a `commands.seed.success` or `jed.commands.seed.success` line.
pub fn seed_in_chat(message: &Text) -> Option<i64> {
    fn literal(text: &Text) -> Option<&str> {
        match &text.content {
            TextContent::Literal(s) => Some(s),
            TextContent::Translatable { arguments, .. } => arguments.first().and_then(literal),
            _ => None,
        }
    }
    let TextContent::Translatable { key, arguments, .. } = &message.content else { return None };
    let argument = match key.as_str() {
        "commands.seed.success" if arguments.len() == 1 => &arguments[0],
        "jed.commands.seed.success" => arguments.get(1)?,
        _ => return None,
    };
    literal(argument)?.parse().ok()
}

/// `MiscUtils.canSlimeSpawnInChunk`, with `java.util.Random.nextInt(10)`.
pub fn slime_chunk(x: i32, z: i32, seed: i64) -> bool {
    let rng = seed
        .wrapping_add(x.wrapping_mul(x).wrapping_mul(4987142) as i64)
        .wrapping_add(x.wrapping_mul(5947611) as i64)
        .wrapping_add((z.wrapping_mul(z) as i64).wrapping_mul(4392871))
        .wrapping_add(z.wrapping_mul(389711) as i64)
        ^ 987234911;
    const MASK: i64 = (1 << 48) - 1;
    let mut state = (rng ^ 0x5DEECE66D) & MASK;
    loop {
        state = state.wrapping_mul(0x5DEECE66D).wrapping_add(0xB) & MASK;
        let bits = (state >> 17) as i32;
        let value = bits % 10;
        if bits.wrapping_sub(value).wrapping_add(9) >= 0 {
            return value == 0;
        }
    }
}
