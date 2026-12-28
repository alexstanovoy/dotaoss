//! The committed wire layout snapshot matches the live serde types.

use std::collections::HashSet;

use serde::Deserialize;
use serde_reflection::{
    ContainerFormat, Format, Named, Registry, Samples, Tracer, TracerConfig, VariantFormat,
};

use crate::*;

/// The wire's layout as committed: one line per struct field, tuple element or
/// enum variant, with its position. Fed directly into `dotaoss_core::BUILD_ID`.
const WIRE: &str = include_str!("../../registry/wire.txt");

/// Committed SHA-256 of `registry/wire.txt` per `(epoch, minor)` revision.
const WIRE_REVISIONS: &str = include_str!("../../registry/wire-revisions.txt");

#[test]
fn appended_cheats_keep_their_wire_positions() {
    let orders = [
        (
            30,
            Cheat::Stun {
                target: Target::None,
                ticks: ModifierTicks::of::<1>(),
            },
        ),
        (
            31,
            Cheat::Control {
                target: Target::None,
                control: ControlKind::Stun,
                ticks: ModifierTicks::of::<1>(),
            },
        ),
        (
            32,
            Cheat::Experience {
                amount: CheatExperience::of::<1>(),
            },
        ),
        (
            33,
            Cheat::Restore {
                amounts: CheatRestore::Health(NonZeroCheatRestoreBp::of::<1>()),
                ticks: ModifierTicks::of::<1>(),
            },
        ),
        (
            34,
            Cheat::Destroy {
                target: Target::None,
            },
        ),
        (
            35,
            Cheat::LearnAbility {
                slot: AbilityListIndex::of::<1>(),
            },
        ),
        (38, Cheat::ToggleUpgrade { scepter: true }),
        (
            39,
            Cheat::RefreshHero {
                what: RefreshWhat::Spells,
            },
        ),
        (
            47,
            Cheat::SetVitals {
                target: Target::None,
                vitals: CheatVitals::Both {
                    hp: CheatHp::of::<500>(),
                    mana: CheatMana::of::<200>(),
                },
            },
        ),
        (
            48,
            Cheat::SetFacing {
                target: Target::None,
                toward: Vec2::from_ints(100, 200),
            },
        ),
        (
            49,
            Cheat::Dispel {
                target: Target::None,
                strong: true,
                buffs: false,
            },
        ),
        (
            50,
            Cheat::EquipNeutral {
                tier: Some(CheatNeutralTier::of::<1>()),
                artifact: Some(ItemId(164)),
                enchantment: Some(NeutralEnchantmentView {
                    item: ItemId(176),
                    level: 1,
                }),
                curio_boost: false,
            },
        ),
        (
            51,
            Cheat::Hit {
                target: Target::None,
                amount: CheatHitDamage::of::<10_000>(),
                kind: DamageKind::Pure,
                attributed: true,
            },
        ),
        (
            52,
            Cheat::SpawnUnit {
                unit: DemoUnit::LaneCreep {
                    kind: LaneCreepKind::MELEE,
                    tier: CreepTier::Normal,
                },
                team: Team::Radiant,
                at: Vec2::from_ints(1000, 2000),
            },
        ),
        (
            53,
            Cheat::PlantTree {
                at: Vec2::from_ints(1000, 2000),
            },
        ),
        (
            54,
            Cheat::ReliableGold {
                amount: CheatGold::of::<500>(),
            },
        ),
        (55, Cheat::DemoRegen { on: false }),
        (56, Cheat::DemoXp { on: false }),
    ];
    for (index, cheat) in orders {
        let encoded = postcard::to_allocvec(&cheat).expect("encode cheat");
        assert_eq!(encoded[0], index, "{cheat:?}");
        assert_eq!(postcard::from_bytes::<Cheat>(&encoded), Ok(cheat));
    }
}

#[test]
fn every_id_space_is_numbered_densely_once() {
    for space in [
        IdSpace::Hero,
        IdSpace::Ability,
        IdSpace::Item,
        IdSpace::Effect,
        IdSpace::Neutral,
        IdSpace::Unit,
    ] {
        let entries: Vec<RegisteredId> = registered(space).collect();
        let mut ids: Vec<u16> = entries.iter().map(|entry| entry.id).collect();
        ids.sort_unstable();
        let dense: Vec<u16> = (0..).take(ids.len()).collect();
        assert_eq!(
            ids, dense,
            "{space:?} ids must run 0.. with none missing or doubled"
        );
        let mut names = HashSet::new();
        for entry in &entries {
            assert!(is_dota_key(space, entry.name), "{entry:?} is no Dota key");
            assert!(
                names.insert(entry.name),
                "{space:?} names {} twice",
                entry.name
            );
        }
    }
}

/// Whether a name has the form of Dota's internal names in its space: lower
/// case words joined by underscores, under the space's prefix. An effect Dota
/// has no modifier for is DotaOSS's own.
fn is_dota_key(space: IdSpace, name: &str) -> bool {
    let prefixes: &[&str] = match space {
        IdSpace::Hero => &["npc_dota_hero_"],
        IdSpace::Ability => &[""],
        IdSpace::Item => &["item_"],
        IdSpace::Effect => &["modifier_", "bota_"],
        IdSpace::Neutral => &["npc_dota_"],
        IdSpace::Unit => &["npc_dota_", "ent_dota_"],
    };
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && prefixes.iter().any(|prefix| name.starts_with(prefix))
}

#[test]
fn the_wire_layout_matches_the_committed_snapshot() {
    let live = layout_lines(&trace_wire());
    let live_set: HashSet<&str> = live.iter().map(String::as_str).collect();
    let committed: Vec<&str> = WIRE
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    let committed_set: HashSet<&str> = committed.iter().copied().collect();
    assert_eq!(
        committed_set.len(),
        committed.len(),
        "registry/wire.txt repeats a line"
    );
    let stale: Vec<&str> = committed
        .iter()
        .copied()
        .filter(|line| !live_set.contains(line))
        .collect();
    let missing: Vec<&str> = live
        .iter()
        .map(String::as_str)
        .filter(|line| !committed_set.contains(line))
        .collect();
    assert!(
        stale.is_empty() && missing.is_empty() && committed == live,
        "crates/dotaoss_proto/registry/wire.txt is out of sync with live wire types:\n\
         stale:\n{}\nmissing:\n{}",
        stale.join("\n"),
        missing.join("\n"),
    );
}

/// Minimal SHA-256 (FIPS 180-4) for verifying `registry/wire.txt` against
/// `registry/wire-revisions.txt` without adding a dependency to `dotaoss_proto`.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (dst, add) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *dst = dst.wrapping_add(add);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        write!(out, "{word:08x}").expect("write sha256");
    }
    out
}

fn parse_wire_revisions() -> Vec<(&'static str, &'static str, &'static str)> {
    let is_sha256 = |hash: &str| {
        hash.len() == 64
            && hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    let rows: Vec<(&str, &str, &str)> = WIRE_REVISIONS
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let mut parts = line.split_whitespace();
            let rev = parts.next().expect("revision column");
            let wire_hash = parts.next().expect("wire sha256 column");
            let fixture_hash = parts.next().expect("fixture sha256 column");
            assert!(parts.next().is_none(), "extra columns on line: {line}");
            assert!(is_sha256(wire_hash), "invalid wire sha256 on line: {line}");
            assert!(
                is_sha256(fixture_hash),
                "invalid fixture sha256 on line: {line}"
            );
            (rev, wire_hash, fixture_hash)
        })
        .collect();
    let expected_count = usize::from(WireRevision::CURRENT.minor) + 1;
    assert_eq!(
        rows.len(),
        expected_count,
        "registry/wire-revisions.txt must have contiguous entries {}.0..={}.{}",
        WireRevision::CURRENT.epoch,
        WireRevision::CURRENT.epoch,
        WireRevision::CURRENT.minor
    );
    for (minor, (rev, _, _)) in rows.iter().enumerate() {
        let want = format!("{}.{minor}", WireRevision::CURRENT.epoch);
        assert_eq!(*rev, want, "wire-revisions.txt rows must be contiguous");
    }
    rows
}

/// Every wire layout change must bump `WireRevision::CURRENT.minor` and append its SHA-256
/// hashes to `registry/wire-revisions.txt`.
#[test]
fn wire_layout_hash_is_pinned_to_wire_revision_minor() {
    let rows = parse_wire_revisions();
    let live_hash = sha256_hex(WIRE.as_bytes());
    let pinned_hash = rows[usize::from(WireRevision::CURRENT.minor)].1;
    assert_eq!(
        live_hash, pinned_hash,
        "registry/wire.txt changed without bumping WireRevision::CURRENT.minor and updating registry/wire-revisions.txt"
    );
}

/// Resolves `registry/fixtures` at runtime via `CARGO_MANIFEST_DIR` (falling back to the
/// compile-time path or checkout-relative locations when run outside `cargo test`), so binaries
/// compiled inside a different mount path still find the fixtures at execution time.
fn revision_fixtures_dir() -> std::path::PathBuf {
    if let Some(manifest_dir) = std::env::var_os("CARGO_MANIFEST_DIR") {
        let candidate = std::path::PathBuf::from(manifest_dir).join("registry/fixtures");
        if candidate.is_dir() {
            return candidate;
        }
    }
    let compile_time = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("registry/fixtures");
    if compile_time.is_dir() {
        return compile_time;
    }
    for rel in [
        "registry/fixtures",
        "crates/dotaoss_proto/registry/fixtures",
    ] {
        let candidate = std::path::PathBuf::from(rel);
        if candidate.is_dir() {
            return candidate;
        }
    }
    compile_time
}

/// Every committed revision fixture in `registry/fixtures/` matches its pinned SHA-256 in
/// `registry/wire-revisions.txt`, decodes cleanly under the live Protocol v2 types, round-trips
/// byte-for-byte identically, covers the core record families, and exists for every minor revision
/// `0..=WireRevision::CURRENT.minor`.
#[test]
fn committed_revision_fixtures_decode_forever() {
    let rows = parse_wire_revisions();
    let dir = revision_fixtures_dir();
    for minor in 0..=WireRevision::CURRENT.minor {
        let name = format!("rev_{}_{minor}.bin", WireRevision::CURRENT.epoch);
        let path = dir.join(&name);
        assert!(
            path.is_file(),
            "missing required revision fixture {} for WireRevision {}.{}",
            path.display(),
            WireRevision::CURRENT.epoch,
            minor
        );
        let bytes = std::fs::read(&path).expect("read fixture");
        let pinned_fixture_hash = rows[usize::from(minor)].2;
        assert_eq!(
            sha256_hex(&bytes),
            pinned_fixture_hash,
            "fixture {} SHA-256 disagrees with registry/wire-revisions.txt",
            path.display()
        );
        assert!(
            bytes.len() >= REPLAY_HEADER_LEN,
            "fixture {} shorter than ReplayHeader",
            path.display()
        );
        let head: [u8; REPLAY_HEADER_LEN] =
            bytes[..REPLAY_HEADER_LEN].try_into().expect("header slice");
        let header = check_replay_header(&head, WireRevision::CURRENT, ReplayIdCounts::CURRENT)
            .unwrap_or_else(|err| panic!("fixture {} header: {err}", path.display()));
        assert_eq!(
            header.revision,
            WireRevision {
                epoch: WireRevision::CURRENT.epoch,
                minor,
            },
            "fixture {} header revision must match filename",
            path.display()
        );

        let mut reader = FrameReader::new();
        reader.push(&bytes[REPLAY_HEADER_LEN..]).expect("push");
        let mut decoded = Vec::new();
        while let Some(rec) = reader
            .next_message::<ReplayRecord>()
            .unwrap_or_else(|err| panic!("fixture {} decode: {err}", path.display()))
        {
            decoded.push(rec);
        }
        assert!(
            reader.is_empty(),
            "fixture {} left trailing bytes",
            path.display()
        );
        assert!(
            !decoded.is_empty(),
            "fixture {} held no records",
            path.display()
        );

        // Exact round-trip byte equality catches encoder drift (`wire.txt` catches swapped same-typed fields).
        let mut reencoded = encode_replay_header(header).to_vec();
        for rec in &decoded {
            reencoded.extend_from_slice(&encode_frame_to_vec(rec).expect("re-encode record"));
        }
        assert_eq!(
            reencoded,
            bytes,
            "fixture {} must re-encode byte-for-byte identically",
            path.display()
        );

        assert!(
            decoded
                .iter()
                .any(|r| matches!(r, ReplayRecord::Msg(ServerMsg::MatchStart { .. }))),
            "fixture {} must cover ServerMsg::MatchStart (MatchInfo + MatchRules)",
            path.display()
        );
        assert!(
            decoded
                .iter()
                .any(|r| matches!(r, ReplayRecord::Keyframe { .. })),
            "fixture {} must cover ReplayRecord::Keyframe",
            path.display()
        );
        assert!(
            decoded
                .iter()
                .any(|r| matches!(r, ReplayRecord::Msg(ServerMsg::Tick(_)))),
            "fixture {} must cover ServerMsg::Tick (SideRecord)",
            path.display()
        );
        assert!(
            decoded
                .iter()
                .any(|r| matches!(r, ReplayRecord::Msg(ServerMsg::Spectate(_)))),
            "fixture {} must cover ServerMsg::Spectate (FullRecord)",
            path.display()
        );
        assert!(
            decoded
                .iter()
                .any(|r| matches!(r, ReplayRecord::Msg(ServerMsg::Resumed { .. }))),
            "fixture {} must cover ServerMsg::Resumed",
            path.display()
        );
        assert!(
            decoded
                .iter()
                .any(|r| matches!(r, ReplayRecord::Orders { .. })),
            "fixture {} must cover ReplayRecord::Orders (SlotOrder / Order)",
            path.display()
        );
    }
}

/// Regenerates `registry/fixtures/rev_<epoch>_<minor>.bin` when run explicitly with
/// `DOTAOSS_WRITE_REV_FIXTURE=1`.
#[test]
fn write_current_revision_fixture_when_requested() {
    if std::env::var_os("DOTAOSS_WRITE_REV_FIXTURE").is_none() {
        return;
    }
    let dir = revision_fixtures_dir();
    let path = dir.join(format!(
        "rev_{}_{}.bin",
        WireRevision::CURRENT.epoch,
        WireRevision::CURRENT.minor
    ));
    let mut records = Vec::new();
    for msg in super::fixtures::all_server_msgs() {
        records.push(ReplayRecord::Msg(msg));
    }
    records.extend(super::fixtures::all_replay_records());
    let mut bytes = encode_replay_header(ReplayHeader::current([0u8; 32])).to_vec();
    for rec in &records {
        bytes.extend_from_slice(&encode_frame_to_vec(rec).expect("encode fixture record"));
    }
    std::fs::write(&path, &bytes).expect("write fixture");
}

/// Post-freeze evolution contract: appending a variant to an enum reads old recordings whole,
/// while appending an optional field to an existing struct breaks them; `WorldView::later` costs
/// one empty-vec byte per frame.
#[test]
fn post_freeze_evolution_rule_holds_on_postcard_bytes() {
    use serde::Serialize;

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct OldUnit {
        id: u32,
        hp: i32,
    }
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    enum OldFact {
        Reserved,
    }
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    enum OldEvent {
        Damaged { amount: i32 },
        Died { unit: u32 },
    }
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct OldView {
        units: Vec<OldUnit>,
        events: Vec<OldEvent>,
        later: Vec<OldFact>,
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct BrokenUnit {
        id: u32,
        hp: i32,
        mana: Option<i32>,
    }
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct BrokenView {
        units: Vec<BrokenUnit>,
        events: Vec<OldEvent>,
        later: Vec<OldFact>,
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    enum GrownFact {
        Reserved,
        UnitGlow { unit: u32, level: u8 },
    }
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    enum GrownEvent {
        Damaged { amount: i32 },
        Died { unit: u32 },
        Paid { to: u8, amount: i32 },
    }
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct GrownView {
        units: Vec<OldUnit>,
        events: Vec<GrownEvent>,
        later: Vec<GrownFact>,
    }

    let raw = postcard::to_allocvec(&OldView {
        units: vec![OldUnit { id: 7, hp: 640 }, OldUnit { id: 9, hp: 1 }],
        events: vec![OldEvent::Damaged { amount: 12 }, OldEvent::Died { unit: 9 }],
        later: Vec::new(),
    })
    .expect("encode old");

    let broken_ok = postcard::from_bytes::<BrokenView>(&raw)
        .is_ok_and(|v| v.units.len() == 2 && v.units[1].id == 9 && v.units[1].hp == 1);
    assert!(
        !broken_ok,
        "an optional field at the end of a struct must not read an old recording intact"
    );

    let grown = postcard::from_bytes::<GrownView>(&raw).expect("trailing enum variants read whole");
    assert_eq!(
        grown.units,
        [OldUnit { id: 7, hp: 640 }, OldUnit { id: 9, hp: 1 }]
    );
    assert_eq!(
        grown.events,
        [
            GrownEvent::Damaged { amount: 12 },
            GrownEvent::Died { unit: 9 }
        ]
    );
    assert!(grown.later.is_empty());

    #[derive(Serialize)]
    struct Without {
        units: Vec<u8>,
    }
    #[derive(Serialize)]
    struct With {
        units: Vec<u8>,
        later: Vec<LaterFact>,
    }
    let a = postcard::to_allocvec(&Without { units: vec![1] }).expect("encode");
    let b = postcard::to_allocvec(&With {
        units: vec![1],
        later: Vec::new(),
    })
    .expect("encode");
    assert_eq!(b.len() - a.len(), 1);
}

/// Every type reachable from the things that cross the wire, the report a
/// launcher reads among them, each enum traced on its own so that no variant
/// goes unseen.
fn trace_wire() -> Registry {
    // Validated deserializers reject zero/empty defaults; provide in-domain samples and defaults.
    let mut tracer = Tracer::new(
        TracerConfig::default()
            .default_borrowed_str_value("v1")
            .default_string_value("v1".to_owned())
            .default_bool_value(true)
            .default_u8_value(1)
            .default_u16_value(1)
            .default_u32_value(1)
            .default_i32_value(1),
    );
    let mut samples = Samples::new();
    tracer
        .trace_value(&mut samples, &LaneCreepKind::MELEE)
        .expect("trace LaneCreepKind sample");
    tracer
        .trace_value(&mut samples, &StashSlot::FIRST)
        .expect("trace StashSlot sample");
    tracer
        .trace_value(&mut samples, &BoundedModifierSpec::NOMINAL)
        .expect("trace BoundedModifierSpec sample");
    let mut enums = HashSet::new();
    trace::<ClientMsg>(&mut tracer, &samples, &mut enums);
    trace::<DraftAction>(&mut tracer, &samples, &mut enums);
    trace::<MatchAction>(&mut tracer, &samples, &mut enums);
    trace::<DraftChoice>(&mut tracer, &samples, &mut enums);
    trace::<ServerMsg>(&mut tracer, &samples, &mut enums);
    trace::<ReplayRecord>(&mut tracer, &samples, &mut enums);
    trace::<ReplayCamera>(&mut tracer, &samples, &mut enums);
    trace::<MatchReport>(&mut tracer, &samples, &mut enums);
    trace::<Order>(&mut tracer, &samples, &mut enums);
    trace::<SeatOrder>(&mut tracer, &samples, &mut enums);
    trace::<RecordedOrder>(&mut tracer, &samples, &mut enums);
    trace::<QueueMode>(&mut tracer, &samples, &mut enums);
    trace::<Target>(&mut tracer, &samples, &mut enums);
    trace::<NavTarget>(&mut tracer, &samples, &mut enums);
    trace::<AttackTarget>(&mut tracer, &samples, &mut enums);
    trace::<PutTarget>(&mut tracer, &samples, &mut enums);
    trace::<Cheat>(&mut tracer, &samples, &mut enums);
    trace::<CheatRestore>(&mut tracer, &samples, &mut enums);
    trace::<RefreshWhat>(&mut tracer, &samples, &mut enums);
    trace::<CheatVitals>(&mut tracer, &samples, &mut enums);
    trace::<DemoUnit>(&mut tracer, &samples, &mut enums);
    trace::<ControlKind>(&mut tracer, &samples, &mut enums);
    trace::<EventKind>(&mut tracer, &samples, &mut enums);
    trace::<GoldWhy>(&mut tracer, &samples, &mut enums);
    trace::<Payment>(&mut tracer, &samples, &mut enums);
    trace::<RejectReason>(&mut tracer, &samples, &mut enums);
    trace::<DamageKind>(&mut tracer, &samples, &mut enums);
    trace::<Inflictor>(&mut tracer, &samples, &mut enums);
    trace::<ProjectileModel>(&mut tracer, &samples, &mut enums);
    trace::<Role>(&mut tracer, &samples, &mut enums);
    trace::<TickMode>(&mut tracer, &samples, &mut enums);
    trace::<PickPhase>(&mut tracer, &samples, &mut enums);
    trace::<CaptainsModePhase>(&mut tracer, &samples, &mut enums);
    trace::<Team>(&mut tracer, &samples, &mut enums);
    trace::<Aim>(&mut tracer, &samples, &mut enums);
    trace::<TimeOfDayOverride>(&mut tracer, &samples, &mut enums);
    trace::<UnitKind>(&mut tracer, &samples, &mut enums);
    trace::<CreepTier>(&mut tracer, &samples, &mut enums);
    trace::<Attribute>(&mut tracer, &samples, &mut enums);
    trace::<Audience>(&mut tracer, &samples, &mut enums);
    trace::<Body>(&mut tracer, &samples, &mut enums);
    trace::<Speaker>(&mut tracer, &samples, &mut enums);
    trace::<SayRefusal>(&mut tracer, &samples, &mut enums);
    trace::<Codec>(&mut tracer, &samples, &mut enums);
    trace::<PingKind>(&mut tracer, &samples, &mut enums);
    trace::<PingAt>(&mut tracer, &samples, &mut enums);
    trace::<TeamCall>(&mut tracer, &samples, &mut enums);
    trace::<LaneId>(&mut tracer, &samples, &mut enums);
    trace::<CallObjective>(&mut tracer, &samples, &mut enums);
    trace::<ResourceCall>(&mut tracer, &samples, &mut enums);
    trace::<CreepSide>(&mut tracer, &samples, &mut enums);
    trace::<RuneKind>(&mut tracer, &samples, &mut enums);
    trace::<TreeKind>(&mut tracer, &samples, &mut enums);
    trace::<ObjectiveKind>(&mut tracer, &samples, &mut enums);
    trace::<LaneKind>(&mut tracer, &samples, &mut enums);
    trace::<RulePreset>(&mut tracer, &samples, &mut enums);
    trace::<Disassembly>(&mut tracer, &samples, &mut enums);
    trace::<LotusTier>(&mut tracer, &samples, &mut enums);
    trace::<ForcedPhase>(&mut tracer, &samples, &mut enums);
    trace::<ActionPhase>(&mut tracer, &samples, &mut enums);
    trace::<CourierPhase>(&mut tracer, &samples, &mut enums);
    trace::<ZoneShape>(&mut tracer, &samples, &mut enums);
    trace::<LaterFact>(&mut tracer, &samples, &mut enums);
    trace::<AbortReason>(&mut tracer, &samples, &mut enums);
    trace::<UpgradeKind>(&mut tracer, &samples, &mut enums);
    trace::<BarrierKind>(&mut tracer, &samples, &mut enums);
    trace::<RelocationCause>(&mut tracer, &samples, &mut enums);
    trace::<FlightEnd>(&mut tracer, &samples, &mut enums);
    trace::<DenyEligibility>(&mut tracer, &samples, &mut enums);
    trace::<MapRuleSource>(&mut tracer, &samples, &mut enums);
    trace::<RecapAttacker>(&mut tracer, &samples, &mut enums);
    let registry = tracer.registry().expect("every wire type traces whole");
    for (name, container) in &registry {
        if matches!(container, ContainerFormat::Enum(_)) {
            assert!(
                enums.contains(name),
                "trace enum {name} on its own in trace_wire"
            );
        }
    }
    registry
}

fn trace<'de, T: Deserialize<'de>>(
    tracer: &mut Tracer,
    samples: &'de Samples,
    enums: &mut HashSet<String>,
) {
    let (format, _) = tracer
        .trace_type::<T>(samples)
        .unwrap_or_else(|err| panic!("trace {}: {err:?}", core::any::type_name::<T>()));
    if let Format::TypeName(name) = format {
        enums.insert(name);
    }
}

/// The registry as lines, each naming one position on the wire.
fn layout_lines(registry: &Registry) -> Vec<String> {
    let mut lines = Vec::new();
    for (name, container) in registry {
        match container {
            ContainerFormat::UnitStruct => {
                lines.push(format!("unit {name}"));
            }
            ContainerFormat::NewTypeStruct(inner) => {
                lines.push(format!("newtype {name} {}", render(inner)));
            }
            ContainerFormat::TupleStruct(items) => tuple_lines(&mut lines, name, items),
            ContainerFormat::Struct(fields) => field_lines(&mut lines, name, fields),
            ContainerFormat::Enum(variants) => {
                for (index, variant) in variants {
                    variant_lines(&mut lines, name, *index, variant);
                }
            }
        }
    }
    lines
}

fn variant_lines(lines: &mut Vec<String>, owner: &str, index: u32, variant: &Named<VariantFormat>) {
    let head = format!("variant {owner} {index} {}", variant.name);
    match &variant.value {
        VariantFormat::Unit => lines.push(head),
        VariantFormat::NewType(inner) => lines.push(format!("{head}({})", render(inner))),
        VariantFormat::Tuple(items) => {
            lines.push(format!("{head}()"));
            tuple_lines(lines, &format!("{owner}::{}", variant.name), items);
        }
        VariantFormat::Struct(fields) => {
            lines.push(format!("{head} {{}}"));
            field_lines(lines, &format!("{owner}::{}", variant.name), fields);
        }
        VariantFormat::Variable(_) => panic!("{owner}::{} traced incompletely", variant.name),
    }
}

fn tuple_lines(lines: &mut Vec<String>, owner: &str, items: &[Format]) {
    for (index, item) in items.iter().enumerate() {
        lines.push(format!("element {owner} {index} {}", render(item)));
    }
}

fn field_lines(lines: &mut Vec<String>, owner: &str, fields: &[Named<Format>]) {
    for (index, field) in fields.iter().enumerate() {
        lines.push(format!(
            "field {owner} {index} {}: {}",
            field.name,
            render(&field.value)
        ));
    }
}

/// A field's type as Rust spells it, primitives in lower case.
fn render(format: &Format) -> String {
    match format {
        Format::TypeName(name) => name.clone(),
        Format::Unit => "()".to_string(),
        Format::Bool => "bool".to_string(),
        Format::I8 => "i8".to_string(),
        Format::I16 => "i16".to_string(),
        Format::I32 => "i32".to_string(),
        Format::I64 => "i64".to_string(),
        Format::I128 => "i128".to_string(),
        Format::U8 => "u8".to_string(),
        Format::U16 => "u16".to_string(),
        Format::U32 => "u32".to_string(),
        Format::U64 => "u64".to_string(),
        Format::U128 => "u128".to_string(),
        Format::F32 => "f32".to_string(),
        Format::F64 => "f64".to_string(),
        Format::Char => "char".to_string(),
        Format::Str => "String".to_string(),
        Format::Bytes => "bytes".to_string(),
        Format::Option(inner) => format!("Option<{}>", render(inner)),
        Format::Seq(inner) => format!("Vec<{}>", render(inner)),
        Format::Map { key, value } => format!("Map<{}, {}>", render(key), render(value)),
        Format::Tuple(items) => {
            let items: Vec<String> = items.iter().map(render).collect();
            format!("({})", items.join(", "))
        }
        Format::TupleArray { content, size } => format!("[{}; {size}]", render(content)),
        Format::Variable(_) => panic!("a type traced incompletely"),
    }
}

/// Every named id constant, with the key of its line in `registry/ids.txt`.
/// Only what code names has a constant: the tables name the rest.
const NAMED: &[(IdSpace, u16, &str)] = &[
    (
        IdSpace::Effect,
        EffectId::RUNE_HASTE.0,
        "modifier_rune_haste",
    ),
    (
        IdSpace::Effect,
        EffectId::RUNE_AMPLIFY_DAMAGE.0,
        "modifier_rune_doubledamage",
    ),
    (
        IdSpace::Effect,
        EffectId::RUNE_ARCANE.0,
        "modifier_rune_arcane",
    ),
    (
        IdSpace::Effect,
        EffectId::RUNE_REGENERATION.0,
        "modifier_rune_regen",
    ),
    (
        IdSpace::Effect,
        EffectId::RUNE_INVISIBILITY.0,
        "modifier_rune_invis",
    ),
    (
        IdSpace::Effect,
        EffectId::RUNE_SHIELD.0,
        "modifier_rune_shield",
    ),
    (
        IdSpace::Effect,
        EffectId::BOTTLE_REGENERATION.0,
        "modifier_bottle_regeneration",
    ),
    (
        IdSpace::Effect,
        EffectId::TWIN_GATE_ACTIVE.0,
        "modifier_twin_gate_fx",
    ),
    (IdSpace::Item, ItemId::BOTTLE.0, "item_bottle"),
    (IdSpace::Item, ItemId::HEALING_LOTUS.0, "item_famango"),
    (
        IdSpace::Item,
        ItemId::GREAT_HEALING_LOTUS.0,
        "item_great_famango",
    ),
    (
        IdSpace::Item,
        ItemId::GREATER_HEALING_LOTUS.0,
        "item_greater_famango",
    ),
    (IdSpace::Item, ItemId::CHEESE.0, "item_cheese"),
    (
        IdSpace::Item,
        ItemId::ROYALE_WITH_CHEESE.0,
        "item_royale_with_cheese",
    ),
    (
        IdSpace::Effect,
        EffectId::RUNE_DISGUISE.0,
        "modifier_smoke_of_deceit",
    ),
    (IdSpace::Hero, HeroId::PUDGE.0, "npc_dota_hero_pudge"),
    (
        IdSpace::Hero,
        HeroId::SHADOW_FIEND.0,
        "npc_dota_hero_nevermore",
    ),
    (IdSpace::Ability, AbilityId::MEAT_HOOK.0, "pudge_meat_hook"),
    (IdSpace::Ability, AbilityId::ROT.0, "pudge_rot"),
    (
        IdSpace::Ability,
        AbilityId::FLESH_HEAP.0,
        "pudge_innate_graft_flesh",
    ),
    (IdSpace::Ability, AbilityId::DISMEMBER.0, "pudge_dismember"),
    (IdSpace::Ability, AbilityId::BURST.0, "courier_burst"),
    (
        IdSpace::Ability,
        AbilityId::RETURN_ITEMS.0,
        "courier_return_to_base",
    ),
    (
        IdSpace::Ability,
        AbilityId::TAKE_STASH.0,
        "courier_take_stash_items",
    ),
    (
        IdSpace::Ability,
        AbilityId::DELIVER.0,
        "courier_transfer_items",
    ),
    (IdSpace::Ability, AbilityId::SHIELD.0, "courier_shield"),
    (
        IdSpace::Ability,
        AbilityId::COURIER_GO_TO_SECRET_SHOP.0,
        "courier_go_to_secretshop",
    ),
    (
        IdSpace::Ability,
        AbilityId::COURIER_AUTODELIVER.0,
        "courier_autodeliver",
    ),
    (
        IdSpace::Ability,
        AbilityId::COURIER_TAKE_STASH_AND_TRANSFER.0,
        "courier_take_stash_and_transfer_items",
    ),
    (
        IdSpace::Ability,
        AbilityId::COURIER_RETURN_STASH.0,
        "courier_return_stash_items",
    ),
    (
        IdSpace::Ability,
        AbilityId::COURIER_TRANSFER_TO_OTHER.0,
        "courier_transfer_items_to_other_player",
    ),
    (
        IdSpace::Item,
        ItemId::MADSTONE_BUNDLE.0,
        "item_madstone_bundle",
    ),
    (
        IdSpace::Ability,
        AbilityId::RAZE_NEAR.0,
        "nevermore_shadowraze1",
    ),
    (
        IdSpace::Ability,
        AbilityId::RAZE_MID.0,
        "nevermore_shadowraze2",
    ),
    (
        IdSpace::Ability,
        AbilityId::RAZE_FAR.0,
        "nevermore_shadowraze3",
    ),
    (IdSpace::Ability, AbilityId::REQUIEM.0, "nevermore_requiem"),
    (
        IdSpace::Ability,
        AbilityId::NECROMASTERY.0,
        "nevermore_necromastery",
    ),
    (
        IdSpace::Ability,
        AbilityId::PRESENCE.0,
        "nevermore_dark_lord",
    ),
    (
        IdSpace::Ability,
        AbilityId::FEAST_OF_SOULS.0,
        "nevermore_frenzy",
    ),
    (
        IdSpace::Ability,
        AbilityId::MEAT_SHIELD.0,
        "pudge_flesh_heap",
    ),
    (IdSpace::Ability, AbilityId::CAPTURE.0, "ability_capture"),
    (IdSpace::Ability, AbilityId::LAMP_USE.0, "ability_lamp_use"),
    (
        IdSpace::Ability,
        AbilityId::TWIN_GATE_WARP.0,
        "twin_gate_portal_warp",
    ),
    (IdSpace::Item, ItemId::BOOTS.0, "item_boots"),
    (IdSpace::Item, ItemId::CLARITY.0, "item_clarity"),
    (IdSpace::Item, ItemId::HEALING_SALVE.0, "item_flask"),
    (IdSpace::Item, ItemId::IRON_BRANCH.0, "item_branches"),
    (IdSpace::Item, ItemId::OBSERVER_WARD.0, "item_ward_observer"),
    (
        IdSpace::Item,
        ItemId::QUELLING_BLADE.0,
        "item_quelling_blade",
    ),
    (IdSpace::Item, ItemId::SENTRY_WARD.0, "item_ward_sentry"),
    (IdSpace::Item, ItemId::TANGO.0, "item_tango"),
    (IdSpace::Item, ItemId::TOWN_PORTAL_SCROLL.0, "item_tpscroll"),
    (IdSpace::Item, ItemId::CIRCLET.0, "item_circlet"),
    (IdSpace::Item, ItemId::GAUNTLETS.0, "item_gauntlets"),
    (IdSpace::Item, ItemId::SLIPPERS.0, "item_slippers"),
    (IdSpace::Item, ItemId::MANTLE.0, "item_mantle"),
    (IdSpace::Item, ItemId::BELT.0, "item_belt_of_strength"),
    (IdSpace::Item, ItemId::BAND.0, "item_boots_of_elves"),
    (IdSpace::Item, ItemId::ROBE.0, "item_robe"),
    (IdSpace::Item, ItemId::OGRE_AXE.0, "item_ogre_axe"),
    (
        IdSpace::Item,
        ItemId::BLADE_OF_ALACRITY.0,
        "item_blade_of_alacrity",
    ),
    (
        IdSpace::Item,
        ItemId::STAFF_OF_WIZARDRY.0,
        "item_staff_of_wizardry",
    ),
    (IdSpace::Item, ItemId::GLOVES.0, "item_gloves"),
    (
        IdSpace::Item,
        ItemId::BLADES_OF_ATTACK.0,
        "item_blades_of_attack",
    ),
    (IdSpace::Item, ItemId::BROADSWORD.0, "item_broadsword"),
    (IdSpace::Item, ItemId::QUARTERSTAFF.0, "item_quarterstaff"),
    (
        IdSpace::Item,
        ItemId::RING_OF_PROTECTION.0,
        "item_ring_of_protection",
    ),
    (IdSpace::Item, ItemId::CHAINMAIL.0, "item_chainmail"),
    (IdSpace::Item, ItemId::RING_OF_REGEN.0, "item_ring_of_regen"),
    (IdSpace::Item, ItemId::SAGES_MASK.0, "item_sobi_mask"),
    (
        IdSpace::Item,
        ItemId::VITALITY_BOOSTER.0,
        "item_vitality_booster",
    ),
    (
        IdSpace::Item,
        ItemId::ENERGY_BOOSTER.0,
        "item_energy_booster",
    ),
    (IdSpace::Item, ItemId::POWER_TREADS.0, "item_power_treads"),
    (IdSpace::Item, ItemId::PHASE_BOOTS.0, "item_phase_boots"),
    (IdSpace::Item, ItemId::BLINK_DAGGER.0, "item_blink"),
    (IdSpace::Item, ItemId::BRACER.0, "item_bracer"),
    (IdSpace::Item, ItemId::WRAITH_BAND.0, "item_wraith_band"),
    (IdSpace::Item, ItemId::NULL_TALISMAN.0, "item_null_talisman"),
    (IdSpace::Item, ItemId::MAGIC_STICK.0, "item_magic_stick"),
    (IdSpace::Item, ItemId::MAGIC_WAND.0, "item_magic_wand"),
    (IdSpace::Item, ItemId::RECIPE_BRACER.0, "item_recipe_bracer"),
    (
        IdSpace::Item,
        ItemId::RECIPE_WRAITH_BAND.0,
        "item_recipe_wraith_band",
    ),
    (
        IdSpace::Item,
        ItemId::RECIPE_NULL_TALISMAN.0,
        "item_recipe_null_talisman",
    ),
    (
        IdSpace::Item,
        ItemId::RECIPE_MAGIC_WAND.0,
        "item_recipe_magic_wand",
    ),
    (IdSpace::Item, ItemId::MANGO.0, "item_enchanted_mango"),
    (IdSpace::Item, ItemId::EAGLESONG.0, "item_eagle"),
    (IdSpace::Item, ItemId::CLAYMORE.0, "item_claymore"),
    (
        IdSpace::Item,
        ItemId::TALISMAN_OF_EVASION.0,
        "item_talisman_of_evasion",
    ),
    (IdSpace::Item, ItemId::BUTTERFLY.0, "item_butterfly"),
    (IdSpace::Item, ItemId::JAVELIN.0, "item_javelin"),
    (IdSpace::Item, ItemId::DEMON_EDGE.0, "item_demon_edge"),
    (
        IdSpace::Item,
        ItemId::BLITZ_KNUCKLES.0,
        "item_blitz_knuckles",
    ),
    (
        IdSpace::Item,
        ItemId::RECIPE_MONKEY_KING_BAR.0,
        "item_recipe_monkey_king_bar",
    ),
    (
        IdSpace::Item,
        ItemId::MONKEY_KING_BAR.0,
        "item_monkey_king_bar",
    ),
    (IdSpace::Item, ItemId::WIND_LACE.0, "item_wind_lace"),
    (IdSpace::Item, ItemId::BLOOD_GRENADE.0, "item_blood_grenade"),
    (
        IdSpace::Item,
        ItemId::WARD_DISPENSER.0,
        "item_ward_dispenser",
    ),
    (IdSpace::Item, ItemId::TANGO_SHARED.0, "item_tango_single"),
    (
        IdSpace::Effect,
        EffectId::MENDING.0,
        "modifier_flask_healing",
    ),
    (
        IdSpace::Effect,
        EffectId::CLARITY.0,
        "modifier_clarity_potion",
    ),
    (
        IdSpace::Effect,
        EffectId::FOUNTAIN.0,
        "modifier_fountain_aura_buff",
    ),
    (IdSpace::Effect, EffectId::STUNNED.0, "modifier_stunned"),
    (
        IdSpace::Effect,
        EffectId::ICE_SHAMAN_INCENDIARY_BOMB.0,
        "modifier_ice_shaman_incendiary_bomb",
    ),
    (
        IdSpace::Effect,
        EffectId::HASTENED.0,
        "modifier_courier_burst",
    ),
    (
        IdSpace::Effect,
        EffectId::SHIELDED.0,
        "modifier_courier_shield",
    ),
    (
        IdSpace::Effect,
        EffectId::PHASE_BOOTS_ACTIVE.0,
        "modifier_item_phase_boots_active",
    ),
    (
        IdSpace::Effect,
        EffectId::FLESH_HEAP.0,
        "modifier_pudge_innate_graft_flesh",
    ),
    (
        IdSpace::Effect,
        EffectId::SOULS.0,
        "modifier_nevermore_necromastery",
    ),
    (
        IdSpace::Effect,
        EffectId::ARMOR_BROKEN.0,
        "modifier_nevermore_presence",
    ),
    (
        IdSpace::Effect,
        EffectId::GUARDED.0,
        "modifier_tower_armor_bonus",
    ),
    (
        IdSpace::Effect,
        EffectId::INSPIRED.0,
        "modifier_flagbearer_creep_aura_effect",
    ),
    (
        IdSpace::Effect,
        EffectId::SHADOWRAZE.0,
        "modifier_nevermore_shadowraze_debuff",
    ),
    (IdSpace::Effect, EffectId::ROT.0, "modifier_pudge_rot"),
    (
        IdSpace::Effect,
        EffectId::FEARED.0,
        "modifier_nevermore_requiem_fear",
    ),
    (
        IdSpace::Effect,
        EffectId::REQUIEM_SLOW.0,
        "modifier_nevermore_requiem_slow",
    ),
    (
        IdSpace::Effect,
        EffectId::FEASTING.0,
        "modifier_nevermore_frenzy",
    ),
    (
        IdSpace::Effect,
        EffectId::FEAST_LINGER.0,
        "modifier_nevermore_feast_of_souls_linger",
    ),
    (
        IdSpace::Effect,
        EffectId::BLOOD_GRENADE.0,
        "modifier_item_blood_grenade_debuff",
    ),
    (IdSpace::Effect, EffectId::ROOTED.0, "modifier_rooted"),
    (IdSpace::Effect, EffectId::DISARMED.0, "modifier_disarmed"),
    (IdSpace::Effect, EffectId::BROKEN.0, "modifier_break"),
    (
        IdSpace::Effect,
        EffectId::FORTIFIED.0,
        "modifier_fountain_glyph",
    ),
    (
        IdSpace::Effect,
        EffectId::MEAT_SHIELD.0,
        "modifier_pudge_flesh_heap_block",
    ),
    (
        IdSpace::Effect,
        EffectId::DISMEMBERED.0,
        "modifier_pudge_dismember",
    ),
    (
        IdSpace::Effect,
        EffectId::BACKDOOR_PROTECTION.0,
        "modifier_backdoor_protection_active",
    ),
    (IdSpace::Effect, EffectId::TIMED_LIFE.0, "modifier_kill"),
    (
        IdSpace::Effect,
        EffectId::NEUTRAL_UPGRADE.0,
        "modifier_neutral_upgrade",
    ),
    (
        IdSpace::Effect,
        EffectId::VISION_GRANT.0,
        "modifier_lamp_on",
    ),
    (IdSpace::Effect, EffectId::LAMP_OFF.0, "modifier_lamp_off"),
    (
        IdSpace::Effect,
        EffectId::CAPTURE_GUARD.0,
        "modifier_watch_tower_invulnerable",
    ),
    (
        IdSpace::Effect,
        EffectId::XP_FOUNTAIN_AURA.0,
        "modifier_xp_fountain_aura",
    ),
    (
        IdSpace::Effect,
        EffectId::PUDGE_SWALLOW_HIDE.0,
        "modifier_pudge_swallow_hide",
    ),
];

/// Every named id constant is the registered id of the key the registry
/// gives it, so a constant cannot drift off its line in `registry/ids.txt`.
#[test]
fn every_named_id_constant_sits_on_its_registry_line() {
    for &(space, id, key) in NAMED {
        let entry = registered(space)
            .find(|entry| entry.id == id)
            .unwrap_or_else(|| panic!("{space:?} {id} is not in registry/ids.txt"));
        assert_eq!(entry.name, key, "{space:?} {id} names another thing");
        assert!(!entry.retired, "{space:?} {id} ({key}) is retired");
    }
}

/// An effect mirrors a modifier of Dota's under Dota's name: the `bota_` keys the registry once
/// gave effects Dota has no modifier for are all retired, and no new one is taken.
#[test]
fn no_live_effect_has_a_key_of_our_own() {
    for entry in registered(IdSpace::Effect).filter(|entry| !entry.retired) {
        assert!(
            !entry.name.starts_with("bota_"),
            "effect {} ({}) is not a Dota modifier: give it the modifier that causes it",
            entry.id,
            entry.name
        );
    }
}

#[test]
fn queue_mode_and_silenced_keep_wire_indices_and_round_trip() {
    for (index, mode) in [
        (0u8, QueueMode::Now),
        (1, QueueMode::Append),
        (2, QueueMode::ReplaceQueued),
    ] {
        let encoded = postcard::to_allocvec(&mode).expect("encode QueueMode");
        assert_eq!(encoded, vec![index], "{mode:?}");
        assert_eq!(postcard::from_bytes::<QueueMode>(&encoded), Ok(mode));
    }
    let encoded = postcard::to_allocvec(&RejectReason::Silenced).expect("encode Silenced");
    assert_eq!(encoded, vec![43]);
    assert_eq!(
        postcard::from_bytes::<RejectReason>(&encoded),
        Ok(RejectReason::Silenced)
    );
}

#[test]
fn tactical_chat_keeps_wire_indices_and_round_trips() {
    use PingKind::*;

    let kinds = [
        Regular,
        Danger,
        Attack,
        OnMyWay,
        EnemyVision,
        NeedVision,
        Defend,
        Gather,
    ];
    for (index, kind) in kinds.into_iter().enumerate() {
        let ping = Body::Ping(Ping {
            kind,
            at: PingAt::Spot(Vec2::ZERO),
        });
        let encoded = postcard::to_allocvec(&ping).expect("encode ping");
        assert_eq!(&encoded[..2], &[1, index as u8]);
        assert_eq!(postcard::from_bytes::<Body>(&encoded), Ok(ping));
    }

    let unit = EntityId::new(27, 1);
    let calls = [
        TeamCall::AbilityStatus {
            unit,
            slot: AbilitySlot::of::<7>(),
        },
        TeamCall::ItemStatus {
            unit,
            slot: ItemSlot::NEUTRAL,
        },
        TeamCall::WantPurchase {
            item: ItemId::CIRCLET,
        },
        TeamCall::Missing {
            lane: LaneId::Top,
            hero: Some(HeroId::PUDGE),
            returned: false,
        },
        TeamCall::Objective {
            kind: CallObjective::Push,
            lane: Some(LaneId::Mid),
        },
        TeamCall::TeamResource {
            kind: ResourceCall::Glyph,
        },
        TeamCall::Reply {
            to_seat: SeatSlot::of::<9>(),
            affirm: true,
        },
    ];
    for (index, call) in calls.into_iter().enumerate() {
        let line = Line {
            to: Audience::Team,
            body: Body::Call(call),
        };
        let given = ClientMsg::Say(line.clone());
        let encoded = postcard::to_allocvec(&given).expect("encode call");
        assert_eq!(&encoded[..4], &[7, 1, 2, index as u8]);
        assert_eq!(postcard::from_bytes::<ClientMsg>(&encoded), Ok(given));
        let heard = ServerMsg::Heard(Heard {
            tick: Some(Tick::new(17)),
            from: Speaker::Seat(SlotId::of::<0>()),
            line,
        });
        let frame = encode_frame_to_vec(&heard).expect("encode echo");
        assert_eq!(decode_payload::<ServerMsg>(&frame[4..]).unwrap(), heard);
    }
}
