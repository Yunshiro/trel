use serde::{Deserialize, Serialize};
use trel_core::{Actor, Uuid};

/// Deterministic RNG (SplitMix64). Seeded per session so ids and any random behavior replay
/// identically.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: seed ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// The caller on whose behalf a transition runs. Capability checks live here so hand-written
/// hooks can ask `cx.principal().has("tasks.delete")`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Principal {
    id: String,
    caps: Vec<String>,
}

impl Principal {
    pub fn admin() -> Self {
        Self {
            id: "local".into(),
            caps: vec!["*".into()],
        }
    }

    pub fn new(id: impl Into<String>, caps: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            id: id.into(),
            caps: caps.into_iter().map(Into::into).collect(),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn has(&self, capability: &str) -> bool {
        self.caps.iter().any(|c| c == "*" || c == capability)
    }
}

/// Context passed to pure transitions and hand-written hooks.
///
/// `Ctx` is the only way handlers get nondeterministic-looking inputs (ids, time, actor);
/// the runtime injects all of them, which keeps handlers deterministic under replay.
pub struct Ctx<'a> {
    pub(crate) rng: &'a mut Rng,
    pub(crate) now_ms: u64,
    pub(crate) actor: Actor,
    pub(crate) principal: Principal,
}

impl<'a> Ctx<'a> {
    /// Allocates a fresh UUID v4-shaped identifier from the seeded RNG.
    pub fn new_uuid(&mut self) -> Uuid {
        let a = self.rng.next_u64().to_be_bytes();
        let b = self.rng.next_u64().to_be_bytes();
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&a);
        bytes[8..].copy_from_slice(&b);
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Uuid::from_bytes(bytes)
    }

    pub fn rand_u64(&mut self) -> u64 {
        self.rng.next_u64()
    }

    pub fn now_ms(&self) -> u64 {
        self.now_ms
    }

    pub fn actor(&self) -> &Actor {
        &self.actor
    }

    pub fn principal(&self) -> &Principal {
        &self.principal
    }
}
