//! Thin facade assembling `dotaoss_sim` with all 10 hero kit crates (`crates/kits/dotaoss_kit01..10`).
//!
//! Hidden simulation state stays sealed behind the public [`Match`] API unless the `unstable`
//! feature is explicitly enabled (which `tools/crate_graph.py` forbids for every workspace crate):
//!
//! ```compile_fail,E0616
//! # fn read(game: &dotaoss_world::Match) {
//! let _ = &game.world;
//! # }
//! ```
//!
//! ```compile_fail,E0433
//! # fn peek() {
//! let _: dotaoss_world::game::World = unreachable!();
//! # }
//! ```
//!
//! ```compile_fail,E0433
//! # fn peek() {
//! let _: dotaoss_world::engine::Entity = unreachable!();
//! # }
//! ```

#![cfg_attr(
    not(any(feature = "unstable", feature = "test-support")),
    doc = "```compile_fail,E0599\n# fn read(game: &dotaoss_world::Match) {\nlet _ = game.world();\n# }\n```"
)]
#![forbid(unsafe_code)]

#[cfg(feature = "bench")]
#[doc(hidden)]
pub use dotaoss_sim::bench_support;
#[cfg(feature = "test-support")]
pub use dotaoss_sim::test_support;
#[cfg(feature = "unstable")]
pub use dotaoss_sim::unstable;
pub use dotaoss_sim::{
    AD_EXTRA_HEROES, AD_PICK_TIMEOUT_TICKS, ALL_PICK_PENALTY_TICKS, ALL_PICK_SELECT_TICKS,
    AbilityDraftConfig, AbilityDraftError, AbilityDraftPickError, AdTimings, AllPickTimings,
    CmTimings, Command, DISCONNECT_ABANDON_TICKS, DRIFT_COUNTER, DraftAction, DraftPhase,
    DraftSeat, DraftSetup, DraftSetupError, DraftSubmitError, EARLY_PAUSE_BAN_TICKS, EconomyEvent,
    EconomyEventError, Event, EventVisibility, HeroVisionAudit, HostFact, MAX_DEATH_LIMIT_OVERRIDE,
    Match, MatchAction, MatchCommand, MatchConfig, MatchConfigError, MatchPause, MatchSecrets,
    MatchSetup, ModifierDuration, NoSuchSeat, OrderDelay, OrderDelayError, Outcome,
    PAUSE_COOLDOWN_TICKS, PAUSE_MAX_TICKS, PAUSE_MIN_TICKS, PAUSE_NORMAL_LOCK_TICKS, Phase,
    PickError, ProjectionKey, ProjectorState, RefusedOrder, STRATEGY_TICKS, Sandbox, SetupError,
    Side, SideRecord, Sight, SpawnCategory, SpawnModifier, SpawnModifierError, SpawnSelector,
    SpawnTarget, SpectatorRecord, StepReport, SubmitError, VisionCreditSource, VisionSourceKind,
    WorldHash, chat, check_match_rules, check_order_delays, check_spawn_modifier,
    clamp_event_batch, cm_tick_ms, draft, late_pick_gold_lost, lobby, local, pause, profile,
};

#[cfg(test)]
#[cfg(feature = "testing")]
pub(crate) use dotaoss_sim::{engine, session};

#[cfg(test)]
#[cfg(feature = "testing")]
pub(crate) mod game {
    pub(crate) use dotaoss_sim::game::*;
    #[cfg(test)]
    #[cfg(feature = "testing")]
    mod tests;
}


/// Complete hero kit function table assembled from `crates/kits/dotaoss_kit01..10`.
pub static KITS: dotaoss_sim::KitCalls = dotaoss_sim::KitCalls {
    abaddon: dotaoss_kit01::ABADDON,
    abyssal_underlord: dotaoss_kit01::ABYSSAL_UNDERLORD,
    alchemist: dotaoss_kit01::ALCHEMIST,
    ancient_apparition: dotaoss_kit01::ANCIENT_APPARITION,
    antimage: dotaoss_kit01::ANTIMAGE,
    arc_warden: dotaoss_kit01::ARC_WARDEN,
    axe: dotaoss_kit01::AXE,
    bane: dotaoss_kit01::BANE,
    batrider: dotaoss_kit01::BATRIDER,
    beastmaster: dotaoss_kit01::BEASTMASTER,
    bex: dotaoss_kit01::BEX,
    bloodseeker: dotaoss_kit01::BLOODSEEKER,
    bounty_hunter: dotaoss_kit01::BOUNTY_HUNTER,
    brewlings: dotaoss_kit02::BREWLINGS,
    brewmaster: dotaoss_kit02::BREWMASTER,
    bristleback: dotaoss_kit02::BRISTLEBACK,
    broodmother: dotaoss_kit02::BROODMOTHER,
    centaur: dotaoss_kit02::CENTAUR,
    chaos_knight: dotaoss_kit02::CHAOS_KNIGHT,
    chen: dotaoss_kit02::CHEN,
    clinkz: dotaoss_kit02::CLINKZ,
    crystal_maiden: dotaoss_kit02::CRYSTAL_MAIDEN,
    dark_seer: dotaoss_kit02::DARK_SEER,
    dark_willow: dotaoss_kit02::DARK_WILLOW,
    dawnbreaker: dotaoss_kit02::DAWNBREAKER,
    dazzle: dotaoss_kit02::DAZZLE,
    death_prophet: dotaoss_kit03::DEATH_PROPHET,
    disruptor: dotaoss_kit03::DISRUPTOR,
    doom_bringer: dotaoss_kit03::DOOM_BRINGER,
    dragon_knight: dotaoss_kit03::DRAGON_KNIGHT,
    drow_ranger: dotaoss_kit03::DROW_RANGER,
    earth_spirit: dotaoss_kit03::EARTH_SPIRIT,
    earthshaker: dotaoss_kit03::EARTHSHAKER,
    elder_titan: dotaoss_kit03::ELDER_TITAN,
    ember_spirit: dotaoss_kit03::EMBER_SPIRIT,
    enchantress: dotaoss_kit03::ENCHANTRESS,
    enigma: dotaoss_kit03::ENIGMA,
    faceless_void: dotaoss_kit03::FACELESS_VOID,
    feast: dotaoss_kit05::FEAST,
    fiend: dotaoss_kit08::FIEND,
    furion: dotaoss_kit03::FURION,
    grimstroke: dotaoss_kit04::GRIMSTROKE,
    gyrocopter: dotaoss_kit04::GYROCOPTER,
    hoodwink: dotaoss_kit04::HOODWINK,
    hook: dotaoss_kit07::HOOK,
    huskar: dotaoss_kit04::HUSKAR,
    invoker: dotaoss_kit04::INVOKER,
    invoker_spells: dotaoss_kit04::INVOKER_SPELLS,
    invoker_ticks: dotaoss_kit04::INVOKER_TICKS,
    jakiro: dotaoss_kit04::JAKIRO,
    juggernaut: dotaoss_kit04::JUGGERNAUT,
    keeper_of_the_light: dotaoss_kit04::KEEPER_OF_THE_LIGHT,
    kez: dotaoss_kit04::KEZ,
    kez_ticks: dotaoss_kit04::KEZ_TICKS,
    kunkka: dotaoss_kit04::KUNKKA,
    largo: dotaoss_kit05::LARGO,
    legion_commander: dotaoss_kit05::LEGION_COMMANDER,
    leshrac: dotaoss_kit05::LESHRAC,
    lich: dotaoss_kit05::LICH,
    life_stealer: dotaoss_kit05::LIFE_STEALER,
    lina: dotaoss_kit05::LINA,
    lion: dotaoss_kit05::LION,
    lone_druid: dotaoss_kit05::LONE_DRUID,
    luna: dotaoss_kit05::LUNA,
    lycan: dotaoss_kit05::LYCAN,
    magnataur: dotaoss_kit05::MAGNATAUR,
    marci: dotaoss_kit05::MARCI,
    mars: dotaoss_kit05::MARS,
    medusa: dotaoss_kit06::MEDUSA,
    meepo: dotaoss_kit06::MEEPO,
    mirana: dotaoss_kit06::MIRANA,
    monkey_king: dotaoss_kit06::MONKEY_KING,
    morphling: dotaoss_kit06::MORPHLING,
    morphling_ticks: dotaoss_kit06::MORPHLING_TICKS,
    muerta: dotaoss_kit06::MUERTA,
    naga_siren: dotaoss_kit06::NAGA_SIREN,
    necrophos: dotaoss_kit06::NECROPHOS,
    night_stalker: dotaoss_kit06::NIGHT_STALKER,
    nyx_assassin: dotaoss_kit06::NYX_ASSASSIN,
    obsidian_destroyer: dotaoss_kit06::OBSIDIAN_DESTROYER,
    ogre_magi: dotaoss_kit06::OGRE_MAGI,
    omniknight: dotaoss_kit06::OMNIKNIGHT,
    oracle: dotaoss_kit06::ORACLE,
    pangolier: dotaoss_kit07::PANGOLIER,
    phantom_assassin: dotaoss_kit07::PHANTOM_ASSASSIN,
    phantom_lancer: dotaoss_kit07::PHANTOM_LANCER,
    phoenix: dotaoss_kit07::PHOENIX,
    primal_beast: dotaoss_kit07::PRIMAL_BEAST,
    puck: dotaoss_kit07::PUCK,
    pudge: dotaoss_kit07::PUDGE,
    pugna: dotaoss_kit07::PUGNA,
    queen_of_pain: dotaoss_kit07::QUEEN_OF_PAIN,
    rattletrap: dotaoss_kit07::RATTLETRAP,
    razor: dotaoss_kit07::RAZOR,
    riki: dotaoss_kit07::RIKI,
    ringmaster: dotaoss_kit07::RINGMASTER,
    rubick: dotaoss_kit08::RUBICK,
    rubick_curiosity: dotaoss_kit08::RUBICK_CURIOSITY,
    rubick_steal: dotaoss_kit08::RUBICK_STEAL,
    sand_king: dotaoss_kit08::SAND_KING,
    shadow_demon: dotaoss_kit08::SHADOW_DEMON,
    shadow_shaman: dotaoss_kit08::SHADOW_SHAMAN,
    shredder: dotaoss_kit08::SHREDDER,
    silencer: dotaoss_kit08::SILENCER,
    skywrath_mage: dotaoss_kit08::SKYWRATH_MAGE,
    slardar: dotaoss_kit08::SLARDAR,
    slark: dotaoss_kit08::SLARK,
    snapfire: dotaoss_kit08::SNAPFIRE,
    sniper: dotaoss_kit08::SNIPER,
    spectre: dotaoss_kit08::SPECTRE,
    spirit_breaker: dotaoss_kit08::SPIRIT_BREAKER,
    storm_spirit: dotaoss_kit09::STORM_SPIRIT,
    sven: dotaoss_kit09::SVEN,
    techies: dotaoss_kit09::TECHIES,
    templar_assassin: dotaoss_kit09::TEMPLAR_ASSASSIN,
    terrorblade: dotaoss_kit09::TERRORBLADE,
    tidehunter: dotaoss_kit09::TIDEHUNTER,
    tinker: dotaoss_kit09::TINKER,
    tiny: dotaoss_kit09::TINY,
    treant: dotaoss_kit09::TREANT,
    troll_warlord: dotaoss_kit09::TROLL_WARLORD,
    tusk: dotaoss_kit09::TUSK,
    undying: dotaoss_kit09::UNDYING,
    ursa: dotaoss_kit09::URSA,
    vengefulspirit: dotaoss_kit10::VENGEFULSPIRIT,
    venomancer: dotaoss_kit10::VENOMANCER,
    viper: dotaoss_kit10::VIPER,
    visage: dotaoss_kit10::VISAGE,
    void_spirit: dotaoss_kit10::VOID_SPIRIT,
    warlock: dotaoss_kit10::WARLOCK,
    weaver: dotaoss_kit10::WEAVER,
    windrunner: dotaoss_kit10::WINDRUNNER,
    winter_wyvern: dotaoss_kit10::WINTER_WYVERN,
    wisp: dotaoss_kit10::WISP,
    witch_doctor: dotaoss_kit10::WITCH_DOCTOR,
    wraith_king: dotaoss_kit10::WRAITH_KING,
    zeus: dotaoss_kit10::ZEUS,
};

/// Convenience [`Match`] constructors bound to [`KITS`].
pub trait MatchKits: Sized {
    fn new(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError>;
    fn new_waiting(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError>;
    fn from_config(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        chat: chat::SeatChat,
    ) -> Result<Self, SetupError>;
    fn from_ability_draft(
        cfg: &mut MatchConfig,
        delays: &[OrderDelay],
        chat: chat::SeatChat,
    ) -> Result<Self, SetupError>;
    fn from_ability_draft_kits(
        cfg: &MatchConfig,
        drafted: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
        chat: chat::SeatChat,
    ) -> Result<Self, SetupError>;
}

impl MatchKits for Match {
    fn new(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError> {
        Self::new_with(&KITS, setup, secrets)
    }
    fn new_waiting(setup: &MatchSetup, secrets: &MatchSecrets) -> Result<Self, SetupError> {
        Self::new_waiting_with(&KITS, setup, secrets)
    }
    fn from_config(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        chat: chat::SeatChat,
    ) -> Result<Self, SetupError> {
        Self::from_config_with(&KITS, cfg, delays, chat)
    }
    fn from_ability_draft(
        cfg: &mut MatchConfig,
        delays: &[OrderDelay],
        chat: chat::SeatChat,
    ) -> Result<Self, SetupError> {
        Self::from_ability_draft_with(&KITS, cfg, delays, chat)
    }
    fn from_ability_draft_kits(
        cfg: &MatchConfig,
        drafted: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
        chat: chat::SeatChat,
    ) -> Result<Self, SetupError> {
        Self::from_ability_draft_kits_with(&KITS, cfg, drafted, delays, chat)
    }
}

/// Convenience [`local::LocalMatch`] constructors bound to [`KITS`].
pub trait LocalMatchKits: Sized {
    fn new(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError>;
    fn new_recorded(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError>;
    fn new_ability_draft(
        cfg: &MatchConfig,
        drafted: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError>;
    fn new_ability_draft_recorded(
        cfg: &MatchConfig,
        drafted: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError>;
    fn new_shared(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        recorded: bool,
    ) -> Result<(Self, Vec<Vec<local::LocalMessage>>), local::LocalError>;
}

impl LocalMatchKits for local::LocalMatch {
    fn new(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError> {
        Self::new_with(&KITS, cfg, delays)
    }
    fn new_recorded(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError> {
        Self::new_recorded_with(&KITS, cfg, delays)
    }
    fn new_ability_draft(
        cfg: &MatchConfig,
        drafted: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError> {
        Self::new_ability_draft_with(&KITS, cfg, drafted, delays)
    }
    fn new_ability_draft_recorded(
        cfg: &MatchConfig,
        drafted: &[dotaoss_proto::DraftedKit],
        delays: &[OrderDelay],
    ) -> Result<(Self, Vec<Vec<dotaoss_proto::ServerMsg>>), local::LocalError> {
        Self::new_ability_draft_recorded_with(&KITS, cfg, drafted, delays)
    }
    fn new_shared(
        cfg: &MatchConfig,
        delays: &[OrderDelay],
        recorded: bool,
    ) -> Result<(Self, Vec<Vec<local::LocalMessage>>), local::LocalError> {
        Self::new_shared_with(&KITS, cfg, delays, recorded)
    }
}

/// Convenience [`local::LocalLobby`] constructors bound to [`KITS`].
pub trait LocalLobbyKits: Sized {
    fn new(
        map: dotaoss_proto::MapId,
        rules: dotaoss_proto::RulePreset,
        seed: u64,
        same_heroes: bool,
    ) -> Result<Self, local::LocalError>;
    fn with_cm_config(
        map: dotaoss_proto::MapId,
        seed: u64,
        cm_config: dotaoss_core::CaptainsModeConfig,
    ) -> Result<Self, local::LocalError>;
}

impl LocalLobbyKits for local::LocalLobby {
    fn new(
        map: dotaoss_proto::MapId,
        rules: dotaoss_proto::RulePreset,
        seed: u64,
        same_heroes: bool,
    ) -> Result<Self, local::LocalError> {
        Self::new_with(&KITS, map, rules, seed, same_heroes)
    }
    fn with_cm_config(
        map: dotaoss_proto::MapId,
        seed: u64,
        cm_config: dotaoss_core::CaptainsModeConfig,
    ) -> Result<Self, local::LocalError> {
        Self::with_cm_config_with(&KITS, map, seed, cm_config)
    }
}

mod sim_identity {
    const fn hex_nibble(byte: u8) -> u8 {
        match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => panic!("invalid hex digit in simulation identity env var"),
        }
    }

    const fn decode_hex_32(hex: &str) -> [u8; 32] {
        let bytes = hex.as_bytes();
        assert!(
            bytes.len() == 64,
            "simulation identity must be 64 hex chars"
        );
        let mut out = [0u8; 32];
        let mut i = 0;
        while i < 32 {
            out[i] = (hex_nibble(bytes[i * 2]) << 4) | hex_nibble(bytes[i * 2 + 1]);
            i += 1;
        }
        out
    }

    #[cfg(test)]
    pub(crate) const SIM_SOURCES_ID: [u8; 32] = decode_hex_32(env!("DOTAOSS_SIM_SOURCES_ID"));
    pub(crate) const SIM_ID: [u8; 32] = decode_hex_32(env!("DOTAOSS_SIM_ID"));
}

/// 256-bit simulation identity:
/// `SHA-256("dotaoss-sim/v1" || dotaoss_core::BUILD_ID || canonical_sources(world + sim/kit deps))`.
///
/// Computed in `build.rs` using `sha2` over `dotaoss_core::BUILD_ID` and every
/// simulation and hero kit crate reachable from `dotaoss_world`'s Cargo dependency
/// graph. Editing any hero or kit changes `SIM_ID` while leaving
/// `dotaoss_core::BUILD_ID` unchanged.
pub const SIM_ID: [u8; 32] = sim_identity::SIM_ID;

/// First 64 bits of [`SIM_ID`], little endian, for match reports and replay metadata.
pub const SIM_FINGERPRINT: u64 = dotaoss_proto::build_fingerprint(SIM_ID);

#[cfg(any(feature = "unstable", feature = "test-support"))]
impl Match {
    /// Borrow the underlying authoritative ECS [`crate::game::World`].
    #[inline]
    pub fn world(&self) -> &crate::game::World {
        self.world
            .as_deref()
            .expect("Match world is not spawned until draft/strategy completes")
    }

    /// Mutably borrow the underlying authoritative ECS [`crate::game::World`].
    #[inline]
    pub fn world_mut(&mut self) -> &mut crate::game::World {
        self.world
            .as_deref_mut()
            .expect("Match world is not spawned until draft/strategy completes")
    }
}

/// Raw ECS access strictly for external test harnesses building worlds directly.
///
/// Forbidden for every `dotaoss_*` workspace crate (enforced by `tools/crate_graph.py`).
#[cfg(feature = "test-support")]
pub mod test_support {
    pub use crate::game::*;
    pub use dotaoss_core::ModifierKind;
}

/// Unstable raw ECS access strictly for external harnesses migrating off direct `World` reads.
///
/// Forbidden for every `dotaoss_*` workspace crate (enforced by `tools/crate_graph.py`).
#[cfg(feature = "unstable")]
pub mod unstable {
    pub use crate::game::*;
    pub use dotaoss_core::ModifierKind;
}

#[cfg(test)]
#[path = "../sim_source.rs"]
mod sim_source;

#[cfg(test)]
mod sim_identity_tests {
    use super::sim_source;

    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use sha2::{Digest, Sha256};

    static SCRATCH_SEQ: AtomicUsize = AtomicUsize::new(0);

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(label: &str) -> Self {
            let seq = SCRATCH_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "dotaoss-sim-source-{label}-{}-{seq}",
                std::process::id()
            ));
            drop(std::fs::remove_dir_all(&dir));
            std::fs::create_dir_all(&dir).expect("mkdir scratch");
            Self(dir)
        }

        fn write(&self, rel: &str, body: &str) {
            let p = self.0.join(rel);
            std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
            std::fs::write(p, body).expect("write");
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            drop(std::fs::remove_dir_all(&self.0));
        }
    }

    #[test]
    fn sim_id_matches_sha256_and_sim_source_contract() {
        let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = sim_source::workspace_root(manifest_dir).expect("workspace root");
        let computed = sim_source::identity(&root, manifest_dir).expect("valid sim sources");
        assert!(
            computed.raw_sources.is_empty(),
            "simulation sources must parse without raw fallbacks: {:?}",
            computed.raw_sources
        );
        assert_eq!(computed.sim_sources_id, crate::sim_identity::SIM_SOURCES_ID);

        let mut expected = Sha256::new();
        expected.update(b"dotaoss-sim/v1");
        expected.update(dotaoss_core::BUILD_ID);
        expected.update(computed.sim_sources_id);
        let expected_bytes: [u8; 32] = expected.finalize().into();

        assert_eq!(crate::SIM_ID, expected_bytes);
        assert_eq!(
            sim_source::combine_sim_id(dotaoss_core::BUILD_ID, computed.sim_sources_id),
            expected_bytes
        );
        assert_eq!(
            sim_source::decode_hex_32(env!("DOTAOSS_SIM_ID"), "DOTAOSS_SIM_ID")
                .expect("valid hex SIM_ID"),
            crate::SIM_ID
        );
        assert_ne!(crate::SIM_ID, [0u8; 32]);
        assert_ne!(crate::SIM_ID, dotaoss_core::BUILD_ID);
        let first_eight: [u8; 8] = crate::SIM_ID[..8].try_into().expect("eight bytes");
        assert_eq!(crate::SIM_FINGERPRINT, u64::from_le_bytes(first_eight));
    }

    #[test]
    fn sim_source_follows_cargo_dependency_graph_into_nested_kits() {
        let scratch = Scratch::new("graph");
        scratch.write(
            "Cargo.toml",
            r#"[workspace]
members = ["crates/dotaoss_sim", "crates/kits/*", "crates/dotaoss_world"]
[workspace.dependencies]
dotaoss_core = { path = "crates/dotaoss_core" }
dotaoss_sim = { path = "crates/dotaoss_sim" }
dotaoss_kit01 = { path = "crates/kits/dotaoss_kit01" }
"#,
        );
        scratch.write(
            "crates/dotaoss_core/Cargo.toml",
            "[package]\nname = \"dotaoss_core\"\n",
        );
        scratch.write(
            "crates/dotaoss_core/src/lib.rs",
            "pub const CORE: u8 = 1;\n",
        );
        scratch.write(
            "crates/dotaoss_sim/Cargo.toml",
            "[package]\nname = \"dotaoss_sim\"\n[dependencies]\ndotaoss_core = { workspace = true }\n",
        );
        scratch.write(
            "crates/dotaoss_sim/src/lib.rs",
            "pub mod chat;\npub mod engine;\npub mod game;\n",
        );
        scratch.write(
            "crates/dotaoss_sim/src/chat.rs",
            "pub const CHAT: u8 = 1;\n",
        );
        scratch.write(
            "crates/dotaoss_sim/src/engine/mod.rs",
            "pub const E: u8 = 1;\n",
        );
        scratch.write(
            "crates/dotaoss_sim/src/game/mod.rs",
            "pub const G: u8 = 1;\n",
        );
        scratch.write(
            "crates/kits/dotaoss_kit01/Cargo.toml",
            "[package]\nname = \"dotaoss_kit01\"\n[dependencies]\ndotaoss_sim = { workspace = true }\n",
        );
        scratch.write("crates/kits/dotaoss_kit01/src/lib.rs", "pub mod axe;\n");
        scratch.write(
            "crates/kits/dotaoss_kit01/src/axe.rs",
            "pub fn axe_damage() -> i32 { 100 }\n",
        );
        scratch.write(
            "crates/dotaoss_world/Cargo.toml",
            "[package]\nname = \"dotaoss_world\"\n[dependencies]\ndotaoss_core = { workspace = true }\ndotaoss_sim = { workspace = true }\ndotaoss_kit01 = { workspace = true }\n",
        );
        scratch.write(
            "crates/dotaoss_world/src/lib.rs",
            "pub use dotaoss_sim::*;\npub fn kits() -> i32 { dotaoss_kit01::axe::axe_damage() }\n",
        );

        let manifest_dir = scratch.0.join("crates/dotaoss_world");
        let base = sim_source::identity(&scratch.0, &manifest_dir).expect("base identity");
        assert!(base.crates.contains("crates/dotaoss_world"));
        assert!(base.crates.contains("crates/dotaoss_sim"));
        assert!(base.crates.contains("crates/kits/dotaoss_kit01"));
        assert!(!base.crates.contains("crates/dotaoss_core"));
        assert!(
            base.watched_files
                .contains("crates/kits/dotaoss_kit01/src/axe.rs")
        );

        // Editing plumbing in dotaoss_sim leaves SIM_SOURCES_ID unchanged.
        scratch.write(
            "crates/dotaoss_sim/src/chat.rs",
            "pub const CHAT: u8 = 99;\n",
        );
        let after_plumbing =
            sim_source::identity(&scratch.0, &manifest_dir).expect("plumbing identity");
        assert_eq!(base.sim_sources_id, after_plumbing.sim_sources_id);

        // Editing a comment in a kit leaves SIM_SOURCES_ID unchanged.
        scratch.write(
            "crates/kits/dotaoss_kit01/src/axe.rs",
            "// comment\npub fn axe_damage() -> i32 { 100 }\n",
        );
        let after_comment =
            sim_source::identity(&scratch.0, &manifest_dir).expect("comment identity");
        assert_eq!(base.sim_sources_id, after_comment.sim_sources_id);

        // Editing a hero rule in a nested kit crate MUST change SIM_SOURCES_ID.
        scratch.write(
            "crates/kits/dotaoss_kit01/src/axe.rs",
            "pub fn axe_damage() -> i32 { 101 }\n",
        );
        let after_kit = sim_source::identity(&scratch.0, &manifest_dir).expect("kit identity");
        assert_ne!(base.sim_sources_id, after_kit.sim_sources_id);
    }

    #[test]
    fn sim_source_parses_all_cargo_toml_dependency_forms_and_fails_closed() {
        let cases: &[(&str, &str, &str)] = &[
            (
                "standard_and_target",
                r#"[workspace]
members = ["crates/kits/*", "crates/dotaoss_world"]
[workspace.dependencies]
dotaoss_kit01 = { path = "crates/kits/dotaoss_kit01" }
"#,
                r#"[package]
name = "dotaoss_world"
[target.'cfg(unix)'.dependencies]
dotaoss_kit01.workspace = true
"#,
            ),
            (
                "multiline_member_inline_table",
                r#"[workspace]
members = ["crates/kits/*", "crates/dotaoss_world"]
[workspace.dependencies]
dotaoss_kit01 = { path = "crates/kits/dotaoss_kit01" }
"#,
                r#"[package]
name = "dotaoss_world"
[dependencies]
dotaoss_kit01 = {
    workspace = true,
    features = [
        "extra",
    ],
}
"#,
            ),
            (
                "multiline_workspace_dep_inline_table",
                r#"[workspace]
members = ["crates/kits/*", "crates/dotaoss_world"]
[workspace.dependencies]
dotaoss_kit01 = {
    path = "crates/kits/dotaoss_kit01",
    features = [
        "extra",
    ],
}
"#,
                r#"[package]
name = "dotaoss_world"
[dependencies]
dotaoss_kit01 = { workspace = true }
"#,
            ),
            (
                "renamed_package_dep",
                r#"[workspace]
members = ["crates/kits/*", "crates/dotaoss_world"]
[workspace.dependencies]
kit1 = { package = "dotaoss_kit01", path = "crates/kits/dotaoss_kit01" }
"#,
                r#"[package]
name = "dotaoss_world"
[dependencies]
kit1 = { workspace = true }
"#,
            ),
            (
                "renamed_direct_path_dep",
                r#"[workspace]
members = ["crates/kits/*", "crates/dotaoss_world"]
"#,
                r#"[package]
name = "dotaoss_world"
[dependencies]
kit1 = { package = "dotaoss_kit01", path = "../kits/dotaoss_kit01" }
"#,
            ),
            (
                "quoted_workspace_key",
                r#"[workspace]
members = ["crates/kits/*", "crates/dotaoss_world"]
[workspace.dependencies]
"dotaoss_kit01" = { "path" = "crates/kits/dotaoss_kit01" }
"#,
                r#"[package]
name = "dotaoss_world"
[dependencies]
"dotaoss_kit01" = { "workspace" = true }
"#,
            ),
            (
                "spaced_dotted_subtable",
                r#"[workspace]
members = ["crates/kits/*", "crates/dotaoss_world"]
[workspace.dependencies]
dotaoss_kit01 = { path = "crates/kits/dotaoss_kit01" }
"#,
                r#"[package]
name = "dotaoss_world"
[ dependencies . dotaoss_kit01 ]
workspace = true
"#,
            ),
        ];

        for &(label, root_toml, world_toml) in cases {
            let scratch = Scratch::new(label);
            scratch.write("Cargo.toml", root_toml);
            scratch.write(
                "crates/kits/dotaoss_kit01/Cargo.toml",
                "[package]\nname = \"dotaoss_kit01\"\n",
            );
            scratch.write("crates/kits/dotaoss_kit01/src/lib.rs", "pub mod axe;\n");
            scratch.write(
                "crates/kits/dotaoss_kit01/src/axe.rs",
                "pub fn axe_damage() -> i32 { 100 }\n",
            );
            scratch.write("crates/dotaoss_world/Cargo.toml", world_toml);
            scratch.write("crates/dotaoss_world/src/lib.rs", "pub const W: u8 = 1;\n");

            let manifest_dir = scratch.0.join("crates/dotaoss_world");
            let before = sim_source::identity(&scratch.0, &manifest_dir)
                .unwrap_or_else(|e| panic!("case `{label}` failed: {e}"));
            assert!(
                before.crates.contains("crates/kits/dotaoss_kit01"),
                "case `{label}` did not visit kit01: {:?}",
                before.crates
            );
            scratch.write(
                "crates/kits/dotaoss_kit01/src/axe.rs",
                "pub fn axe_damage() -> i32 { 101 }\n",
            );
            let after = sim_source::identity(&scratch.0, &manifest_dir)
                .unwrap_or_else(|e| panic!("case `{label}` after edit failed: {e}"));
            assert_ne!(
                before.sim_sources_id, after.sim_sources_id,
                "case `{label}`: hero edit in kit01 MUST move SIM_SOURCES_ID"
            );
        }

        // Fail closed on unresolved `workspace = true` dependency.
        {
            let scratch = Scratch::new("unresolved-ws-dep");
            scratch.write(
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/dotaoss_world\"]\n[workspace.dependencies]\n",
            );
            scratch.write(
                "crates/dotaoss_world/Cargo.toml",
                "[package]\nname = \"dotaoss_world\"\n[dependencies]\nmissing_kit = { workspace = true }\n",
            );
            scratch.write("crates/dotaoss_world/src/lib.rs", "pub const W: u8 = 1;\n");
            let err = sim_source::identity(&scratch.0, &scratch.0.join("crates/dotaoss_world"))
                .err()
                .expect("unresolved workspace dep must error");
            assert!(
                err.contains("missing_kit"),
                "error should name missing dep: {err}"
            );
        }

        // Fail closed if any `crates/kits/*` workspace member is not reachable from dotaoss_world.
        {
            let scratch = Scratch::new("unvisited-kit");
            scratch.write(
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/kits/*\", \"crates/dotaoss_world\"]\n[workspace.dependencies]\ndotaoss_kit01 = { path = \"crates/kits/dotaoss_kit01\" }\n",
            );
            scratch.write(
                "crates/kits/dotaoss_kit01/Cargo.toml",
                "[package]\nname = \"dotaoss_kit01\"\n",
            );
            scratch.write(
                "crates/kits/dotaoss_kit01/src/lib.rs",
                "pub const K: u8 = 1;\n",
            );
            scratch.write(
                "crates/dotaoss_world/Cargo.toml",
                "[package]\nname = \"dotaoss_world\"\n",
            );
            scratch.write("crates/dotaoss_world/src/lib.rs", "pub const W: u8 = 1;\n");
            let err = sim_source::identity(&scratch.0, &scratch.0.join("crates/dotaoss_world"))
                .err()
                .expect("unvisited workspace kit member must error");
            assert!(
                err.contains("crates/kits/dotaoss_kit01"),
                "error should name unvisited kit: {err}"
            );
        }
    }
}

/// All hero kit extension traits, re-exported for whole-world tests.
pub mod kits {
    pub use dotaoss_kit01::abaddon::AbaddonKit;
    pub use dotaoss_kit01::abyssal_underlord::AbyssalUnderlordKit;
    pub use dotaoss_kit01::alchemist::AlchemistKit;
    pub use dotaoss_kit01::ancient_apparition::AncientApparitionKit;
    pub use dotaoss_kit01::antimage::AntimageKit;
    pub use dotaoss_kit01::arc_warden::ArcWardenKit;
    pub use dotaoss_kit01::axe::AxeKit;
    pub use dotaoss_kit01::bane::BaneKit;
    pub use dotaoss_kit01::batrider::BatriderKit;
    pub use dotaoss_kit01::beastmaster::BeastmasterKit;
    pub use dotaoss_kit01::bex::BexKit;
    pub use dotaoss_kit01::bloodseeker::BloodseekerKit;
    pub use dotaoss_kit01::bounty_hunter::BountyHunterKit;
    pub use dotaoss_kit02::brewlings::BrewlingsKit;
    pub use dotaoss_kit02::brewmaster::BrewmasterKit;
    pub use dotaoss_kit02::bristleback::BristlebackKit;
    pub use dotaoss_kit02::broodmother::BroodmotherKit;
    pub use dotaoss_kit02::centaur::CentaurKit;
    pub use dotaoss_kit02::chaos_knight::ChaosKnightKit;
    pub use dotaoss_kit02::chen::ChenKit;
    pub use dotaoss_kit02::clinkz::ClinkzKit;
    pub use dotaoss_kit02::crystal_maiden::CrystalMaidenKit;
    pub use dotaoss_kit02::dark_seer::DarkSeerKit;
    pub use dotaoss_kit02::dark_willow::DarkWillowKit;
    pub use dotaoss_kit02::dawnbreaker::DawnbreakerKit;
    pub use dotaoss_kit02::dazzle::DazzleKit;
    pub use dotaoss_kit03::death_prophet::DeathProphetKit;
    pub use dotaoss_kit03::disruptor::DisruptorKit;
    pub use dotaoss_kit03::doom_bringer::DoomBringerKit;
    pub use dotaoss_kit03::dragon_knight::DragonKnightKit;
    pub use dotaoss_kit03::drow_ranger::DrowRangerKit;
    pub use dotaoss_kit03::earth_spirit::EarthSpiritKit;
    pub use dotaoss_kit03::earthshaker::EarthshakerKit;
    pub use dotaoss_kit03::elder_titan::ElderTitanKit;
    pub use dotaoss_kit03::ember_spirit::EmberSpiritKit;
    pub use dotaoss_kit03::enchantress::EnchantressKit;
    pub use dotaoss_kit03::enigma::EnigmaKit;
    pub use dotaoss_kit03::faceless_void::FacelessVoidKit;
    pub use dotaoss_kit03::furion::FurionKit;
    pub use dotaoss_kit04::grimstroke::GrimstrokeKit;
    pub use dotaoss_kit04::gyrocopter::GyrocopterKit;
    pub use dotaoss_kit04::hoodwink::HoodwinkKit;
    pub use dotaoss_kit04::huskar::HuskarKit;
    pub use dotaoss_kit04::invoker::InvokerKit;
    pub use dotaoss_kit04::invoker_spells::InvokerSpellsKit;
    pub use dotaoss_kit04::invoker_spells::InvokerSpellsKit2;
    pub use dotaoss_kit04::invoker_ticks::InvokerTicksKit;
    pub use dotaoss_kit04::invoker_ticks::InvokerTicksKit2;
    pub use dotaoss_kit04::invoker_ticks::InvokerTicksKit3;
    pub use dotaoss_kit04::jakiro::JakiroKit;
    pub use dotaoss_kit04::juggernaut::JuggernautKit;
    pub use dotaoss_kit04::keeper_of_the_light::KeeperOfTheLightKit;
    pub use dotaoss_kit04::kez::KezKit;
    pub use dotaoss_kit04::kez::KezKit2;
    pub use dotaoss_kit04::kez::KezKit3;
    pub use dotaoss_kit04::kez_ticks::KezTicksKit;
    pub use dotaoss_kit04::kez_ticks::KezTicksKit2;
    pub use dotaoss_kit04::kunkka::KunkkaKit;
    pub use dotaoss_kit05::feast::FeastKit;
    pub use dotaoss_kit05::largo::LargoKit;
    pub use dotaoss_kit05::legion_commander::LegionCommanderKit;
    pub use dotaoss_kit05::leshrac::LeshracKit;
    pub use dotaoss_kit05::lich::LichKit;
    pub use dotaoss_kit05::life_stealer::LifeStealerKit;
    pub use dotaoss_kit05::lina::LinaKit;
    pub use dotaoss_kit05::lion::LionKit;
    pub use dotaoss_kit05::lone_druid::LoneDruidKit;
    pub use dotaoss_kit05::lone_druid::LoneDruidKit2;
    pub use dotaoss_kit05::luna::LunaKit;
    pub use dotaoss_kit05::lycan::LycanKit;
    pub use dotaoss_kit05::magnataur::MagnataurKit;
    pub use dotaoss_kit05::marci::MarciKit;
    pub use dotaoss_kit05::mars::MarsKit;
    pub use dotaoss_kit06::medusa::MedusaKit;
    pub use dotaoss_kit06::meepo::MeepoKit;
    pub use dotaoss_kit06::mirana::MiranaKit;
    pub use dotaoss_kit06::monkey_king::MonkeyKingKit;
    pub use dotaoss_kit06::morphling::MorphlingKit;
    pub use dotaoss_kit06::morphling::MorphlingKit2;
    pub use dotaoss_kit06::morphling::MorphlingKit3;
    pub use dotaoss_kit06::morphling_ticks::MorphlingTicksKit;
    pub use dotaoss_kit06::muerta::MuertaKit;
    pub use dotaoss_kit06::naga_siren::NagaSirenKit;
    pub use dotaoss_kit06::necrophos::NecrophosKit;
    pub use dotaoss_kit06::night_stalker::NightStalkerKit;
    pub use dotaoss_kit06::nyx_assassin::NyxAssassinKit;
    pub use dotaoss_kit06::obsidian_destroyer::ObsidianDestroyerKit;
    pub use dotaoss_kit06::ogre_magi::OgreMagiKit;
    pub use dotaoss_kit06::omniknight::OmniknightKit;
    pub use dotaoss_kit06::oracle::OracleKit;
    pub use dotaoss_kit07::hook::HookKit;
    pub use dotaoss_kit07::pangolier::PangolierKit;
    pub use dotaoss_kit07::phantom_assassin::PhantomAssassinKit;
    pub use dotaoss_kit07::phantom_lancer::PhantomLancerKit;
    pub use dotaoss_kit07::phoenix::PhoenixKit;
    pub use dotaoss_kit07::primal_beast::PrimalBeastKit;
    pub use dotaoss_kit07::puck::PuckKit;
    pub use dotaoss_kit07::pudge::PudgeKit;
    pub use dotaoss_kit07::pugna::PugnaKit;
    pub use dotaoss_kit07::queen_of_pain::QueenOfPainKit;
    pub use dotaoss_kit07::rattletrap::RattletrapKit;
    pub use dotaoss_kit07::razor::RazorKit;
    pub use dotaoss_kit07::riki::RikiKit;
    pub use dotaoss_kit07::ringmaster::RingmasterKit;
    pub use dotaoss_kit08::fiend::FiendKit;
    pub use dotaoss_kit08::rubick::RubickKit;
    pub use dotaoss_kit08::rubick_curiosity::RubickCuriosityKit;
    pub use dotaoss_kit08::rubick_steal::RubickStealKit;
    pub use dotaoss_kit08::sand_king::SandKingKit;
    pub use dotaoss_kit08::shadow_demon::ShadowDemonKit;
    pub use dotaoss_kit08::shadow_shaman::ShadowShamanKit;
    pub use dotaoss_kit08::shredder::ShredderKit;
    pub use dotaoss_kit08::silencer::SilencerKit;
    pub use dotaoss_kit08::skywrath_mage::SkywrathMageKit;
    pub use dotaoss_kit08::slardar::SlardarKit;
    pub use dotaoss_kit08::slark::SlarkKit;
    pub use dotaoss_kit08::snapfire::SnapfireKit;
    pub use dotaoss_kit08::sniper::SniperKit;
    pub use dotaoss_kit08::spectre::SpectreKit;
    pub use dotaoss_kit08::spirit_breaker::SpiritBreakerKit;
    pub use dotaoss_kit09::storm_spirit::StormSpiritKit;
    pub use dotaoss_kit09::sven::SvenKit;
    pub use dotaoss_kit09::techies::TechiesKit;
    pub use dotaoss_kit09::templar_assassin::TemplarAssassinKit;
    pub use dotaoss_kit09::terrorblade::TerrorbladeKit;
    pub use dotaoss_kit09::tidehunter::TidehunterKit;
    pub use dotaoss_kit09::tinker::TinkerKit;
    pub use dotaoss_kit09::tiny::TinyKit;
    pub use dotaoss_kit09::treant::TreantKit;
    pub use dotaoss_kit09::troll_warlord::TrollWarlordKit;
    pub use dotaoss_kit09::troll_warlord::TrollWarlordKit2;
    pub use dotaoss_kit09::tusk::TuskKit;
    pub use dotaoss_kit09::undying::UndyingKit;
    pub use dotaoss_kit09::ursa::UrsaKit;
    pub use dotaoss_kit10::vengefulspirit::VengefulspiritKit;
    pub use dotaoss_kit10::venomancer::VenomancerKit;
    pub use dotaoss_kit10::viper::ViperKit;
    pub use dotaoss_kit10::visage::VisageKit;
    pub use dotaoss_kit10::void_spirit::VoidSpiritKit;
    pub use dotaoss_kit10::warlock::WarlockKit;
    pub use dotaoss_kit10::weaver::WeaverKit;
    pub use dotaoss_kit10::windrunner::WindrunnerKit;
    pub use dotaoss_kit10::winter_wyvern::WinterWyvernKit;
    pub use dotaoss_kit10::wisp::WispKit;
    pub use dotaoss_kit10::witch_doctor::WitchDoctorKit;
    pub use dotaoss_kit10::wraith_king::WraithKingKit;
    pub use dotaoss_kit10::zeus::ZeusKit;
}
