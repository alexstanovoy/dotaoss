//! Deterministic 30 Hz simulation for DotaOSS.
//!
//! [`Match`] is the host-agnostic match state machine. [`engine`] and [`game`]
//! hold the internal ECS and Dota mechanics; everything a participant is allowed
//! to see leaves through `dotaoss_proto`, while randomness and hidden state stay
//! inside this crate.

#![forbid(unsafe_code)]

#[cfg(any(feature = "bench", test))]
#[doc(hidden)]
pub mod bench_support;
pub mod chat;
pub mod draft;
pub(crate) mod engine;
pub(crate) mod game;
pub mod lobby;
pub mod local;
pub mod pause;
pub mod profile;
mod session;

pub use crate::draft::{
    AD_EXTRA_HEROES, AD_PICK_TIMEOUT_TICKS, ALL_PICK_PENALTY_TICKS, ALL_PICK_SELECT_TICKS,
    AdTimings, AllPickTimings, CmTimings, DraftAction, DraftPhase, DraftSeat, DraftSetupError,
    DraftSubmitError, MatchAction, STRATEGY_TICKS, cm_tick_ms, late_pick_gold_lost,
};
pub use crate::game::perspective::clamp_event_batch;
pub use crate::game::{
    AbilityDraftConfig, AbilityDraftError, Command, DRIFT_COUNTER,
    DraftError as AbilityDraftPickError, EconomyEvent, EconomyEventError, Event, EventVisibility,
    HeroVisionAudit, MAX_DEATH_LIMIT_OVERRIDE, MatchConfig, MatchConfigError, MatchSecrets,
    ModifierDuration, OrderDelay, OrderDelayError, PickError, RefusedOrder, SpawnCategory,
    SpawnModifier, SpawnModifierError, SpawnSelector, SpawnTarget, VisionCreditSource,
    VisionSourceKind, check_match_rules, check_order_delays, check_spawn_modifier,
};
pub use crate::pause::{
    DISCONNECT_ABANDON_TICKS, EARLY_PAUSE_BAN_TICKS, MatchPause, PAUSE_COOLDOWN_TICKS,
    PAUSE_MAX_TICKS, PAUSE_MIN_TICKS, PAUSE_NORMAL_LOCK_TICKS,
};
pub use session::{
    DraftSetup, HostFact, Match, MatchCommand, MatchSetup, NoSuchSeat, Outcome, Phase,
    ProjectionKey, ProjectorState, Sandbox, SetupError, Side, SideRecord, Sight, SpectatorRecord,
    StepReport, SubmitError, WorldHash,
};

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
