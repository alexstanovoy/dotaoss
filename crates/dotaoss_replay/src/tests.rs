//! The durable format's contracts: its layout only grows, a later build's file reads, and the
//! trailer carries the file whole.

use std::collections::BTreeSet;
use std::io::Cursor;

use serde_reflection::{
    ContainerFormat, Format, Named, Registry, Tracer, TracerConfig, VariantFormat,
};

use crate::meta::{
    DotaShowcase, DotaShowcasePlayer, DotaShowcaseScene, MetaHeader, MetaRecord, SeatIdentity,
    SlotId, Writer, decode, stat,
};
use crate::trailer;

/// The layout as committed: one line a struct field or enum variant, with its position.
const META: &str = include_str!("../registry/meta.txt");

/// The layout schema 2 was released with, which files are written in: frozen, so that neither a
/// change to the registry nor to the code moves what a released container holds.
const RELEASED_SCHEMA_2: &str = include_str!("../registry/meta-schema-2.txt");

/// The FNV-1a hash of [`RELEASED_SCHEMA_2`]: an edit of the released layout is no edit to make.
const RELEASED_SCHEMA_2_HASH: u64 = 0xa35d_2edf_aad3_0184;

fn positions(layout: &str) -> Vec<&str> {
    layout
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

#[test]
fn the_released_schema_2_layout_is_frozen() {
    let hash = RELEASED_SCHEMA_2
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    assert_eq!(hash, RELEASED_SCHEMA_2_HASH);
    assert_eq!(
        MetaHeader::SCHEMA,
        2,
        "a new schema releases a layout of its own"
    );
    let (released, registered) = (positions(RELEASED_SCHEMA_2), positions(META));
    assert!(
        registered.starts_with(&released),
        "the registry keeps the released layout first and only appends to it"
    );
}

#[test]
fn the_meta_layout_only_grows() {
    // Synthesized values also go through the format's validating deserializers.
    let example = "wss://match.example/control";
    let mut tracer = Tracer::new(
        TracerConfig::default()
            .default_borrowed_str_value(example)
            .default_string_value(example.to_owned())
            .default_u64_value(42),
    );
    tracer
        .trace_value(
            &mut serde_reflection::Samples::new(),
            &MetaRecord::Profiles {
                matchmaker: Some("wss://match.example/control".into()),
                seats: vec![(0, Some(42))],
            },
        )
        .expect("traces public provenance");
    tracer
        .trace_value(
            &mut serde_reflection::Samples::new(),
            &MetaRecord::SeatIdentity(seat_identity()),
        )
        .expect("traces a seat identity");
    tracer
        .trace_value(
            &mut serde_reflection::Samples::new(),
            &MetaRecord::MatchRules(crate::meta::MatchRulesMeta {
                preset: 1,
                wave_lanes: 1,
                objectives: 0,
                runes: 0,
                opening_runes: false,
                universal_shop: false,
                shop_range: 1200,
                free_purchases: false,
                death_limit: 2,
                tower_ends_it: true,
                side_towers_invulnerable: true,
                base_blockers: false,
                simultaneous_end: true,
                default_hero: Some(1),
                fixed_respawn_ticks: Some(120),
                respawn_where_fell: false,
                use_hero_starts: true,
                needs_cheats: false,
            }),
        )
        .expect("traces match rules");
    tracer
        .trace_value(
            &mut serde_reflection::Samples::new(),
            &MetaRecord::Origin(crate::meta::Origin::DotaDem),
        )
        .expect("traces origin provenance");
    tracer
        .trace_value(&mut serde_reflection::Samples::new(), &showcase())
        .expect("traces a pregame showcase");
    tracer
        .trace_simple_type::<DotaShowcasePlayer>()
        .expect("traces optional entries in a showcase player's accolades");
    tracer.trace_simple_type::<MetaRecord>().expect("traces");
    tracer.trace_simple_type::<MetaHeader>().expect("traces");
    tracer
        .trace_simple_type::<crate::meta::Origin>()
        .expect("traces");
    tracer
        .trace_simple_type::<crate::meta::DraftStepKind>()
        .expect("traces");
    tracer
        .trace_simple_type::<crate::meta::Who>()
        .expect("traces");
    let registry = tracer.registry().expect("whole");
    let ContainerFormat::Enum(kinds) = &registry["MetaRecord"] else {
        panic!("record enum");
    };
    assert_eq!(kinds.keys().max().copied(), Some(MetaRecord::LAST_KIND));
    assert_eq!(kinds[&MetaRecord::ORIGIN_KIND].name, "Origin");
    assert_eq!(kinds[&MetaRecord::DRAFT_STEP_KIND].name, "DraftStep");
    let ContainerFormat::Enum(origins) = &registry["Origin"] else {
        panic!("origin enum");
    };
    assert_eq!(
        origins.keys().max().copied(),
        Some(crate::meta::Origin::LAST_KIND)
    );
    let ContainerFormat::Enum(step_kinds) = &registry["DraftStepKind"] else {
        panic!("draft step kind enum");
    };
    assert_eq!(
        step_kinds.keys().max().copied(),
        Some(crate::meta::DraftStepKind::LAST_KIND)
    );
    let live = layout_lines(&registry);
    let drift = layout_drift(&positions(RELEASED_SCHEMA_2), &positions(META), &live);
    assert!(
        drift.changed.is_empty(),
        "these positions changed or disappeared; keep them and retire them instead:\n{}",
        drift.changed.join("\n")
    );
    assert!(
        drift.grown.is_empty(),
        "these positions grow a released container, which every file written before cannot \
         hold; add a new variant or a new record instead:\n{}",
        drift.grown.join("\n")
    );
    assert!(
        drift.unregistered.is_empty(),
        "append these to crates/dotaoss_replay/registry/meta.txt:\n{}",
        drift.unregistered.join("\n")
    );
    assert!(
        drift.stale.is_empty(),
        "the code no longer writes these registered positions; keep them:\n{}",
        drift.stale.join("\n")
    );
    assert!(
        drift.unpublished.is_empty(),
        "publish these registered positions in registry/meta-schema-2.txt and its hash, once \
         nothing may change them:\n{}",
        drift.unpublished.join("\n")
    );
}

/// How the live layout differs from the released one, and what of it the registry lacks.
#[derive(Debug, Default, PartialEq)]
struct LayoutDrift<'a> {
    /// Released positions the live layout lacks: changed or removed.
    changed: Vec<&'a str>,
    /// New fields or elements of a container already released: postcard is positional and a
    /// reader refuses bytes it did not read, so every earlier file would stop reading.
    grown: Vec<&'a str>,
    /// New containers and new variants the registry does not hold yet: the growth the format
    /// allows, to be registered.
    unregistered: Vec<&'a str>,
    /// Registered positions the live layout lacks: the registry holds what the code writes,
    /// no more.
    stale: Vec<&'a str>,
    /// Registered positions beyond the released layout. Until growth is published there (an
    /// edit of the frozen file and its hash, made on purpose), a field appended to a container
    /// only registered would pass for one released with it.
    unpublished: Vec<&'a str>,
}

/// Compares the live layout with the `released` one, whatever the `registry` says of released
/// containers: registering a position does not make a released file hold it.
fn layout_drift<'a>(
    released: &[&'a str],
    registry: &[&'a str],
    live: &'a [String],
) -> LayoutDrift<'a> {
    let live: Vec<&str> = live.iter().map(String::as_str).collect();
    let containers_released: BTreeSet<String> =
        released.iter().flat_map(|line| containers(line)).collect();
    let absent = |lines: &[&'a str], from: &[&str]| -> Vec<&'a str> {
        lines
            .iter()
            .copied()
            .filter(|line| !from.contains(line))
            .collect()
    };
    let mut drift = LayoutDrift {
        changed: absent(released, &live),
        stale: absent(registry, &live),
        unpublished: absent(registry, released),
        ..LayoutDrift::default()
    };
    for line in live.into_iter().filter(|line| !released.contains(line)) {
        let member = line.starts_with("field ") || line.starts_with("element ");
        if member
            && containers(line)
                .iter()
                .any(|owner| containers_released.contains(owner))
        {
            drift.grown.push(line);
        } else if !registry.contains(&line) {
            drift.unregistered.push(line);
        }
    }
    drift
}

/// The containers a line is a position of, and the one a struct or tuple variant opens for its
/// own fields, so a variant released with none still counts as released.
fn containers(line: &str) -> Vec<String> {
    let words: Vec<&str> = line.split(' ').collect();
    let mut containers: Vec<String> = words
        .get(1)
        .map(|owner| owner.to_string())
        .into_iter()
        .collect();
    if let ["variant", owner, _, name, ..] = words[..]
        && (line.ends_with("{}") || line.ends_with("()"))
    {
        containers.push(format!("{owner}::{}", name.trim_end_matches("()")));
    }
    containers
}

fn seat_identity() -> SeatIdentity {
    SeatIdentity {
        slot: SlotId(0),
        name: "engine".into(),
        bot: true,
        version: Some("v1".into()),
    }
}

/// The bytes schema 2 released a seat identity with: the frame of record kind 12, slot 0, the
/// name "engine", a bot, version "v1". Pinned as bytes, so neither the code nor the wire's own
/// types can move them.
const RELEASED_IDENTITY_FRAME: [u8; 18] = [
    14, 0, 0, 0, 12, 0, 6, b'e', b'n', b'g', b'i', b'n', b'e', 1, 1, 2, b'v', b'1',
];

/// Files written with the released identity read as it, and the format still writes those bytes.
#[test]
fn a_seat_identity_keeps_its_released_bytes() {
    let written = dotaoss_proto::encode_frame_to_vec(&MetaRecord::SeatIdentity(seat_identity()))
        .expect("an identity frame");
    assert_eq!(written, RELEASED_IDENTITY_FRAME);
    let meta = decode(
        &[
            file(&[MetaRecord::Header(header())]),
            RELEASED_IDENTITY_FRAME.to_vec(),
        ]
        .concat(),
    )
    .expect("a file");
    assert_eq!(meta.records, [MetaRecord::SeatIdentity(seat_identity())]);
    assert!(!meta.damaged);
}

fn damaged(record: MetaRecord) -> bool {
    let frame = dotaoss_proto::encode_frame_to_vec(&record).expect("a frame");
    let meta = decode(&[file(&[MetaRecord::Header(header())]), frame].concat()).expect("a file");
    meta.damaged
}

/// Schema 2 reads the names and versions it was released with, by limits of its own: what the
/// wire takes later neither widens nor narrows them.
#[test]
fn seat_names_and_versions_read_by_schema_2_limits() {
    use crate::meta::{MAX_SEAT_NAME_BYTES, MAX_SEAT_VERSION_BYTES};
    assert_eq!((MAX_SEAT_NAME_BYTES, MAX_SEAT_VERSION_BYTES), (32, 32));
    for (name, refused) in [("n".repeat(32), false), ("n".repeat(33), true)] {
        let identity = SeatIdentity {
            name: name.clone(),
            ..seat_identity()
        };
        assert_eq!(
            damaged(MetaRecord::SeatIdentity(identity)),
            refused,
            "{name}"
        );
    }
    for (version, refused) in [
        ("x".repeat(32), false),
        ("v1 (x:y)".to_owned(), false),
        (String::new(), true),
        (" v1".to_owned(), true),
        ("v1\n".to_owned(), true),
        ("x".repeat(33), true),
    ] {
        let identity = SeatIdentity {
            version: Some(version.clone()),
            ..seat_identity()
        };
        assert_eq!(
            damaged(MetaRecord::SeatIdentity(identity)),
            refused,
            "{version:?}"
        );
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

fn lines(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| line.to_string()).collect()
}

const RELEASED: [&str; 6] = [
    "field Head 0 magic: u16",
    "variant Record 0 Head(Head)",
    "variant Record 1 Seat {}",
    "field Record::Seat 0 slot: u8",
    "variant Record 2 Empty {}",
    "variant Record 3 Pair()",
];

/// Registering a field of a released container does not make it compatible: the release, not
/// the editable registry, says which containers files were written with.
#[test]
fn a_field_appended_to_a_released_container_is_refused_even_once_registered() {
    let released = positions(RELEASED_SCHEMA_2);
    let extra = "field SeatIdentity 4 team: u8";
    let live = lines(&[&released[..], &[extra]].concat());
    let registered: Vec<&str> = [&released[..], &[extra]].concat();
    assert_eq!(layout_drift(&released, &registered, &live).grown, [extra]);
}

#[test]
fn the_layout_gate_refuses_a_field_appended_to_a_released_struct() {
    let live = lines(&[&RELEASED[..], &["field Head 1 more: u8"]].concat());
    assert_eq!(
        layout_drift(&RELEASED, &RELEASED, &live).grown,
        ["field Head 1 more: u8"]
    );
}

#[test]
fn the_layout_gate_refuses_a_field_appended_to_a_released_struct_variant() {
    let live = lines(&[&RELEASED[..], &["field Record::Seat 1 team: u8"]].concat());
    assert_eq!(
        layout_drift(&RELEASED, &RELEASED, &live).grown,
        ["field Record::Seat 1 team: u8"]
    );
}

#[test]
fn the_layout_gate_refuses_a_first_field_of_a_variant_released_without_any() {
    let live = lines(
        &[
            &RELEASED[..],
            &[
                "field Record::Empty 0 tick: u32",
                "element Record::Pair 0 u8",
            ],
        ]
        .concat(),
    );
    assert_eq!(
        layout_drift(&RELEASED, &RELEASED, &live).grown,
        [
            "field Record::Empty 0 tick: u32",
            "element Record::Pair 0 u8"
        ]
    );
}

#[test]
fn the_layout_gate_takes_new_variants_and_new_containers_to_register() {
    let added = [
        "variant Record 4 Later {}",
        "field Record::Later 0 tick: u32",
        "variant Record 5 Wrapped(Inner)",
        "field Inner 0 value: u64",
        "newtype Id u8",
    ];
    let live = lines(&[&RELEASED[..], &added].concat());
    assert_eq!(
        layout_drift(&RELEASED, &RELEASED, &live),
        LayoutDrift {
            unregistered: added.to_vec(),
            ..LayoutDrift::default()
        }
    );
    let published = [&RELEASED[..], &added].concat();
    assert_eq!(
        layout_drift(&published, &published, &live),
        LayoutDrift::default(),
        "growth registered and published passes"
    );
}

const ADDED: [&str; 2] = [
    "variant Record 4 Later {}",
    "field Record::Later 0 tick: u32",
];

/// A registered position the live layout dropped is a change like any other: the registry says
/// what files hold, so it never keeps a position the code no longer writes.
#[test]
fn the_layout_gate_refuses_a_registered_variant_the_live_layout_dropped() {
    let registered = [&RELEASED[..], &ADDED].concat();
    let live = lines(&RELEASED);
    assert_eq!(layout_drift(&RELEASED, &registered, &live).stale, ADDED);
}

/// A field appended to a registered container is refused whether or not it is registered too:
/// until the registry is published as the released layout, it is the released layout.
#[test]
fn the_layout_gate_refuses_a_field_appended_to_a_registered_container() {
    let extra = "field Record::Later 1 more: u8";
    let registered = [&RELEASED[..], &ADDED].concat();
    let live = lines(&[&registered[..], &[extra]].concat());
    assert_eq!(
        layout_drift(&RELEASED, &registered, &live).unregistered,
        [extra]
    );
    let with_extra = [&registered[..], &[extra]].concat();
    let drift = layout_drift(&RELEASED, &with_extra, &live);
    assert_eq!(drift.unpublished, [ADDED[0], ADDED[1], extra]);
}

#[test]
fn the_layout_gate_refuses_changed_and_removed_positions() {
    let live = lines(&[&["field Head 0 magic: u32"], &RELEASED[1..5]].concat());
    assert_eq!(
        layout_drift(&RELEASED, &RELEASED, &live).changed,
        [RELEASED[0], RELEASED[5]]
    );
}

/// The stat ids are part of the format: a retired one stays reserved.
#[test]
fn the_stat_ids_are_the_released_ones() {
    use stat::*;
    assert_eq!(
        [
            GOLD,
            GOLD_EARNED,
            NET_WORTH,
            XP,
            LEVEL,
            KILLS,
            DEATHS,
            ASSISTS,
            LAST_HITS,
            DENIES,
            HERO_DAMAGE,
            STRUCTURE_DAMAGE,
            HEALING
        ],
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
    );
}

fn header() -> MetaHeader {
    MetaHeader {
        magic: MetaHeader::MAGIC,
        schema: MetaHeader::SCHEMA,
        wire_fingerprint: 7,
        rules_version: 70,
        match_id: 9,
        map: 2,
        tick_rate: 30,
        pregame_ticks: 900,
        catalogue_items: 100,
        catalogue_digest: 5,
    }
}

fn file(records: &[MetaRecord]) -> Vec<u8> {
    let mut out = Writer::default();
    for record in records {
        assert!(out.push(record, false));
    }
    out.into_bytes()
}

fn showcase() -> MetaRecord {
    MetaRecord::DotaShowcase(DotaShowcase {
        start_demo_tick: 960,
        end_demo_tick: 1440,
        scenes: [Some(DotaShowcaseScene {
            item_def: 361,
            duration_ticks: 240,
        }); 2],
        players: vec![DotaShowcasePlayer {
            slot: 2,
            hero: 21,
            hero_badge_xp: Some(2749),
            accolades: [Some((7, 42)), None, None],
        }],
    })
}

#[test]
fn a_file_reads_back_and_a_file_of_a_later_build_reads_with_what_it_knows() {
    let known = [
        MetaRecord::Header(header()),
        MetaRecord::Seat {
            slot: 0,
            team: 0,
            hero: 3,
        },
        MetaRecord::Sample {
            tick: 900,
            slot: 0,
            stats: vec![(stat::GOLD, 600), (9_999, 5)],
        },
        MetaRecord::DotaHighlight {
            tick: 1200,
            demo_tick: 5143,
        },
        showcase(),
        MetaRecord::DotaShowcaseWearable {
            slot: 2,
            equip_slot: 1,
            item_def: 617,
            style: Some(2),
        },
        MetaRecord::End {
            tick: 1800,
            winner: Some(0),
        },
    ];
    let meta = decode(&file(&known)).expect("a file");
    assert_eq!(meta.header, header());
    assert_eq!(meta.records, known[1..]);
    assert!(meta.complete);
    assert_eq!(meta.skipped, 0);

    // A later build's record, a frame whose variant this build has no number for, sits among
    // the known: it is skipped by its length, the rest read.
    let mut later = file(&known[..3]);
    let unknown = [200u8, 1, 2, 3];
    later.extend((unknown.len() as u32).to_le_bytes());
    later.extend(unknown);
    later.extend(file(&known[3..]));
    let meta = decode(&later).expect("a file of a later build");
    assert_eq!(meta.records, known[1..]);
    assert_eq!(meta.skipped, 1);
}

#[test]
fn a_file_cut_short_gives_what_came_before_and_what_is_no_file_is_refused() {
    let whole = file(&[
        MetaRecord::Header(header()),
        MetaRecord::Seat {
            slot: 0,
            team: 0,
            hero: 3,
        },
        MetaRecord::LevelUp {
            tick: 5,
            slot: 0,
            level: 2,
        },
    ]);
    let meta = decode(&whole[..whole.len() - 3]).expect("what came before");
    assert_eq!(meta.records.len(), 1);
    assert!(!meta.complete);
    assert_eq!(decode(b"not a file"), Err(crate::meta::MetaError::NotMeta));
    assert_eq!(decode(&[]), Err(crate::meta::MetaError::NotMeta));
    let long = vec![0u8; crate::limits::MAX_META_BYTES + crate::limits::END_RESERVE_BYTES + 1];
    assert_eq!(decode(&long), Err(crate::meta::MetaError::TooLong));
}

#[test]
fn a_file_of_another_schema_is_refused() {
    let other = MetaHeader {
        schema: MetaHeader::SCHEMA + 1,
        ..header()
    };
    let bytes = file(&[
        MetaRecord::Header(other),
        MetaRecord::End {
            tick: 1,
            winner: Some(0),
        },
    ]);
    let refused = decode(&bytes).expect_err("another schema");
    assert_eq!(
        refused,
        crate::meta::MetaError::Schema(MetaHeader::SCHEMA + 1)
    );
    assert_eq!(
        refused.to_string(),
        "a metadata file of schema 3, and this build reads schema 2"
    );
}

#[test]
fn the_writer_stops_at_its_bound_and_keeps_room_to_close() {
    let mut out = Writer::default();
    let record = MetaRecord::Sample {
        tick: 1,
        slot: 0,
        stats: vec![(0, 1); 60],
    };
    while out.push(&record, false) {}
    assert!(out.cut());
    assert!(out.bytes().len() <= crate::limits::MAX_META_BYTES);
    assert!(out.push(
        &MetaRecord::End {
            tick: 2,
            winner: None
        },
        true
    ));
}

#[test]
fn an_oversized_optional_identity_does_not_hide_the_match_end() {
    let bytes = file(&[
        MetaRecord::Header(header()),
        MetaRecord::SeatIdentity(SeatIdentity {
            slot: SlotId(0),
            name: "x".repeat(crate::meta::MAX_SEAT_NAME_BYTES + 1),
            bot: false,
            version: None,
        }),
        MetaRecord::End {
            tick: 900,
            winner: Some(0),
        },
    ]);
    let meta = decode(&bytes).expect("metadata");
    assert!(meta.complete);
    assert_eq!(meta.skipped, 1);
    assert!(
        !meta
            .records
            .iter()
            .any(|record| matches!(record, MetaRecord::SeatIdentity(_)))
    );
}

#[test]
fn the_trailer_carries_the_file_whole_and_a_replay_without_one_gives_none() {
    assert_eq!(trailer::frame(&[]), None);
    let meta = file(&[MetaRecord::Header(header())]);
    let frame = trailer::frame(&meta).expect("a trailer");
    let replay = [b"a stream".to_vec(), frame].concat();
    let found = trailer::find(&mut Cursor::new(replay.clone())).expect("reads");
    assert_eq!(found.as_deref(), Some(&meta[..]), "byte for byte");
    // It is one skippable frame.
    let at = replay.len() - meta.len() - trailer::OVERHEAD;
    assert_eq!(replay[at..at + 4], 0x184D_2A50u32.to_le_bytes());
    assert_eq!(
        trailer::find(&mut Cursor::new(
            b"a stream with no trailer at all".to_vec()
        ))
        .expect("reads"),
        None
    );
    let mut damaged = replay;
    let last = damaged.len() - 1;
    damaged[last] ^= 1;
    assert_eq!(
        trailer::find(&mut Cursor::new(damaged)).expect("reads"),
        None
    );
}

// The variant number and field order are independent byte-level format expectations.
fn profile_frame(maker: Option<&str>, seats: &[(u8, Option<u64>)]) -> Vec<u8> {
    dotaoss_proto::encode_frame_to_vec(&(11_u8, maker, seats)).expect("profile frame")
}

#[test]
fn appended_public_profile_provenance_is_recognized_without_changing_legacy_facts() {
    for (maker, seats) in [
        (
            Some("wss://match.example/control"),
            vec![(0, Some(42)), (1, None)],
        ),
        (None, vec![(0, None), (1, None)]),
    ] {
        let mut bytes = file(&[
            MetaRecord::Header(header()),
            MetaRecord::Seat {
                slot: 0,
                team: 0,
                hero: 1,
            },
            MetaRecord::Sample {
                tick: 900,
                slot: 0,
                stats: vec![(stat::NET_WORTH, 1500)],
            },
            MetaRecord::End {
                tick: 1200,
                winner: Some(0),
            },
        ]);
        bytes.extend(profile_frame(maker, &seats));
        let meta = decode(&bytes).expect("metadata remains readable");
        assert!(meta.complete);
        assert_eq!(
            meta.skipped, 0,
            "the appended public origin is a known record"
        );
        assert_eq!(
            meta.records.len(),
            4,
            "three old facts plus one public profile snapshot"
        );
    }
}

#[test]
fn corrupt_profile_claims_keep_the_match_readable_without_profile_links() {
    let base = file(&[
        MetaRecord::Header(header()),
        MetaRecord::End {
            tick: 1200,
            winner: Some(0),
        },
    ]);
    assert!(decode(&base).expect("old metadata").profiles().is_none());
    let good = profile_frame(Some("wss://match.example/control"), &[(0, Some(42))]);
    let mut hostile = Vec::new();
    for maker in [
        "wss://user:secret@example.org",
        "wss://example.org/?secret=x",
        "wss://ex\u{202e}ample.org",
        "wss://example.org/#part",
        "",
        "file:///etc/example",
    ] {
        hostile.push(profile_frame(Some(maker), &[(0, Some(42))]));
    }
    hostile.push(profile_frame(
        Some(&format!("wss://example.org/{}", "a".repeat(512))),
        &[(0, Some(42))],
    ));
    for seats in [
        vec![(0, Some(0))],
        vec![(0, Some(42)), (0, Some(43))],
        vec![(10, Some(42))],
        (0..11).map(|slot| (slot, Some(42))).collect(),
    ] {
        hostile.push(profile_frame(Some("wss://example.org"), &seats));
    }
    hostile.push(profile_frame(None, &[(0, Some(42))]));
    hostile.push([good.clone(), good.clone()].concat());
    hostile.push([good.clone(), vec![4, 0]].concat());
    hostile.push([good.clone(), vec![0xff; 4]].concat());

    for tail in hostile {
        let meta =
            decode(&[base.clone(), tail].concat()).expect("statistics survive hostile provenance");
        assert!(meta.complete);
        assert!(
            meta.profiles().is_none(),
            "ambiguous claims must never provide account links"
        );
    }
    let profiles = decode(&[base, good].concat())
        .expect("valid metadata")
        .profiles()
        .expect("public provenance");
    assert_eq!(profiles.matchmaker(), Some("wss://match.example/control"));
    assert_eq!(profiles.account(0), Some(42));
    assert_eq!(profiles.account(1), None);
}

#[test]
fn enriching_metadata_preserves_facts_and_explicit_local_provenance() {
    use crate::meta::{Profiles, with_profiles};
    let bytes = file(&[
        MetaRecord::Header(header()),
        MetaRecord::Seat {
            slot: 0,
            team: 0,
            hero: 1,
        },
        MetaRecord::End {
            tick: 1200,
            winner: Some(0),
        },
    ]);
    let local = with_profiles(&bytes, &Profiles::default()).expect("local provenance");
    let meta = decode(&local).expect("enriched");
    assert!(meta.complete);
    assert_eq!(meta.profiles().expect("explicit local").matchmaker(), None);
    assert_eq!(
        &meta.records[..2],
        &decode(&bytes).expect("original").records
    );
    let public = Profiles::new(
        Some("wss://match.example/control".into()),
        vec![(0, Some(42)), (1, None)],
    )
    .expect("public");
    let enriched = with_profiles(&local, &public).expect("replace launch context");
    let meta = decode(&enriched).expect("enriched");
    assert_eq!(meta.records.len(), 3);
    assert_eq!(meta.profiles(), Some(public));
    assert!(
        with_profiles(
            &[enriched.clone(), profile_frame(None, &[])].concat(),
            &Profiles::default()
        )
        .is_none()
    );
    let mut writer = Writer::default();
    assert!(!writer.push(
        &MetaRecord::Profiles {
            matchmaker: Some("x".repeat(100_000)),
            seats: Vec::new()
        },
        false
    ));
    assert!(writer.bytes().is_empty());
}

#[test]
fn unknown_future_records_preserve_profile_links_but_broken_records_do_not() {
    let mut bytes = file(&[
        MetaRecord::Header(header()),
        MetaRecord::End {
            tick: 1,
            winner: Some(0),
        },
    ]);
    bytes.extend(profile_frame(
        Some("wss://match.example/control"),
        &[(0, Some(42))],
    ));
    let future = dotaoss_proto::encode_frame_to_vec(&(200_u32, 123_u64)).expect("future record");
    bytes.extend_from_slice(&future);
    let meta = decode(&bytes).expect("known facts");
    assert_eq!(
        meta.profiles()
            .expect("a future fact does not damage known provenance")
            .account(0),
        Some(42)
    );
    let rewritten = crate::meta::with_profiles(&bytes, &meta.profiles().expect("known context"))
        .expect("unknown records survive enrichment");
    assert!(rewritten.windows(future.len()).any(|frame| frame == future));
    assert!(!meta.damaged);
    bytes.extend(
        dotaoss_proto::encode_frame_to_vec(&12_u8)
            .expect("a known kind without its required fields"),
    );
    let meta = decode(&bytes).expect("known facts survive");
    assert!(
        meta.damaged,
        "a malformed known record is damage, not a future unknown kind"
    );
    assert!(meta.complete);
    assert!(meta.profiles().is_none());
}

/// A matchmaker the protocol would not share, a local address or one it refuses, never names
/// profile links: neither when written nor when read.
#[test]
fn a_matchmaker_the_protocol_would_not_share_gives_no_profile_links() {
    let profile =
        crate::meta::Profiles::new(Some("WSS://MATCH.example:443/".into()), vec![(0, Some(42))])
            .expect("canonical public identity");
    assert_eq!(profile.matchmaker(), Some("wss://match.example/control"));
    for uri in [
        "ws://127.0.0.1:7000",
        "ws://127.1",
        "ws://0177.0.0.1",
        "ws://0x7f.0.0.1",
        "ws://0x7f.0x0.0x0.0x1",
        "wss://10.0.0.1",
        "ws://192.168.1.5",
        "ws://169.254.1.1",
        "ws://[::1]",
        "ws://[fe80::1]",
        "ws://[fc00::1]",
        "ws://[::ffff:127.0.0.1]",
        "ws://control",
        "ws://mm.local",
        "wss://match.example:99999",
        "https://match.example",
        "wss://[::127.0.0.1]",
        "wss://[64:ff9b::7f00:1]",
        "wss://[2002:c0a8:101::]",
        "wss://[2001:0:808:808:0:0:80ff:fffe]",
    ] {
        assert!(
            crate::meta::Profiles::new(Some(uri.into()), vec![(0, Some(42))]).is_none(),
            "{uri}"
        );
        let bytes = [
            file(&[MetaRecord::Header(header())]),
            profile_frame(Some(uri), &[(0, Some(42))]),
        ]
        .concat();
        let meta = decode(&bytes).expect("statistics remain readable");
        assert!(meta.profiles().is_none(), "{uri}");
    }
}

#[test]
fn origin_provenance_roundtrips_live_server_dota_dem_and_legacy_defaults_live_server() {
    use dotaoss_proto::{MatchInfo, ReplayRecord, ServerMsg};

    use crate::meta::Origin;

    // Legacy metadata stream without `MetaRecord::Origin` defaults `origin` to `Origin::LiveServer`.
    let legacy = file(&[
        MetaRecord::Header(header()),
        MetaRecord::End {
            tick: 100,
            winner: Some(0),
        },
    ]);
    let decoded_legacy = decode(&legacy).expect("legacy meta decodes");
    assert_eq!(decoded_legacy.origin, Origin::LiveServer);
    assert!(!decoded_legacy.damaged);

    // A future append-only `Origin` variant is skipped cleanly without marking metadata damaged.
    let mut future_origin = file(&[MetaRecord::Header(header())]);
    let unknown_origin_frame = [MetaRecord::ORIGIN_KIND as u8, (Origin::LAST_KIND + 1) as u8];
    future_origin.extend((unknown_origin_frame.len() as u32).to_le_bytes());
    future_origin.extend(unknown_origin_frame);
    future_origin.extend(file(&[MetaRecord::End {
        tick: 100,
        winner: Some(0),
    }]));
    let decoded_future = decode(&future_origin).expect("future origin decodes");
    assert_eq!(decoded_future.origin, Origin::LiveServer);
    assert_eq!(decoded_future.skipped, 1);
    assert!(!decoded_future.damaged);
    assert!(decoded_future.complete);

    let info = MatchInfo {
        match_id: 77,
        map: dotaoss_core::DOTA_ID,
        map_edition: dotaoss_proto::MapEdition::From7023,
        tick_rate: 30,
        mode: dotaoss_proto::TickMode::Realtime,
        picks: Vec::new(),
        cheats: false,
        catalogue: dotaoss_core::Catalogue::FULL.items(),
        neutral_items: false,
        rules: dotaoss_core::solo_mid_rules(dotaoss_core::map_of(dotaoss_core::DOTA_ID)),
    };

    // Native `ReplayWriter` records `Origin(Origin::LiveServer)` in both trailer and sidecar.
    let mut native_writer =
        crate::writer::ReplayWriter::buffered(None, true).expect("native writer");
    native_writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
        info: Box::new(info.clone()),
    }));
    let (_, native_bufs) = native_writer.finish_buffered();
    let native_bufs = native_bufs.expect("native buffers");
    let native_meta = decode(&native_bufs.meta).expect("decode native meta");
    assert_eq!(native_meta.origin, Origin::LiveServer);
    assert!(
        native_meta
            .records
            .contains(&MetaRecord::Origin(Origin::LiveServer))
    );
    assert_eq!(
        crate::reader::replay_origin(&mut Cursor::new(&native_bufs.replay))
            .expect("O(1) native provenance read"),
        Origin::LiveServer
    );
    let rebuilt = crate::reader::meta_of_replay(Cursor::new(native_bufs.replay.clone()))
        .expect("meta_of_replay on native replay");
    assert_eq!(rebuilt, crate::reader::ReplayMeta::Whole(native_bufs.meta));

    // Converted `ReplayWriter` (`set_origin(Origin::DotaDem)`) records `Origin(Origin::DotaDem)`.
    let mut conv_writer =
        crate::writer::ReplayWriter::buffered(None, true).expect("converted writer");
    conv_writer.set_origin(Origin::DotaDem);
    conv_writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
        info: Box::new(info),
    }));
    let (_, conv_bufs) = conv_writer.finish_buffered();
    let conv_bufs = conv_bufs.expect("converted buffers");
    let conv_meta = decode(&conv_bufs.meta).expect("decode converted meta");
    assert_eq!(conv_meta.origin, Origin::DotaDem);
    assert!(
        conv_meta
            .records
            .contains(&MetaRecord::Origin(Origin::DotaDem))
    );
    assert_eq!(
        crate::reader::replay_origin(&mut Cursor::new(&conv_bufs.replay))
            .expect("O(1) converted provenance read"),
        Origin::DotaDem
    );
}

fn keyframe_match_info() -> dotaoss_proto::MatchInfo {
    use dotaoss_proto::MatchInfo;
    MatchInfo {
        match_id: 77,
        map: dotaoss_core::DOTA_ID,
        map_edition: dotaoss_proto::MapEdition::From7023,
        tick_rate: 30,
        mode: dotaoss_proto::TickMode::Realtime,
        picks: Vec::new(),
        cheats: false,
        catalogue: dotaoss_core::Catalogue::FULL.items(),
        neutral_items: false,
        rules: dotaoss_core::solo_mid_rules(dotaoss_core::map_of(dotaoss_core::DOTA_ID)),
    }
}

/// A replay longer than a keyframe interval: its stream is cut into frames, its trailer lists
/// where each keyframe starts, a header scan finds the same ones, and the recorder run over the
/// replay afterwards writes the same metadata.
#[test]
fn a_long_replay_is_cut_into_keyframes_its_trailer_lists_and_a_header_scan_finds() {
    use dotaoss_proto::{FullRecord, ReplayRecord, ServerMsg, Tick, WorldView};

    let mut writer = crate::writer::ReplayWriter::buffered(None, true).expect("writer");
    writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
        info: Box::new(keyframe_match_info()),
    }));
    let interval = crate::writer::KEYFRAME_SECONDS * 30;
    for tick in 0..interval * 3 + 10 {
        let tick = Tick::new(tick);
        writer.record(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
            FullRecord {
                tick,
                view: WorldView {
                    tick,
                    ..WorldView::default()
                },
                events: Vec::new(),
            },
        ))));
    }
    let (stats, buffers) = writer.finish_buffered();
    assert!(!stats.truncated);
    let buffers = buffers.expect("buffers");
    let listed: Vec<(u32, u64)> = decode(&buffers.meta)
        .expect("meta")
        .records
        .iter()
        .filter_map(|record| match record {
            MetaRecord::Keyframe { tick, offset } => Some((*tick, *offset)),
            _ => None,
        })
        .collect();
    assert_eq!(
        listed.iter().map(|(tick, _)| *tick).collect::<Vec<_>>(),
        vec![interval, interval * 2, interval * 3],
        "a keyframe after every {interval} ticks"
    );
    let scanned = crate::reader::scan_keyframes(&mut Cursor::new(&buffers.replay)).expect("scan");
    assert_eq!(
        scanned, listed,
        "the frame headers lead to the keyframes the trailer lists"
    );
    assert_eq!(
        crate::reader::meta_of_replay(Cursor::new(buffers.replay.clone())).expect("rebuilt"),
        crate::reader::ReplayMeta::Whole(buffers.meta),
        "the recorder run over the replay writes the same keyframes"
    );
}

/// Both live server and converted Dota replays record unified draft metadata (`DraftOpened`,
/// `DraftStep`, `DraftPhase`) through the shared [`crate::draft`] helper in chronological order.
#[test]
fn unified_draft_meta_records_work_for_both_live_and_converted_replays() {
    use crate::meta::{DraftStepKind, Origin};
    use dotaoss_proto::{AbilityId, HeroId, ReplayRecord, ServerMsg, SlotId, Team};

    for origin in [Origin::DotaDem, Origin::LiveServer] {
        let mut writer = crate::writer::ReplayWriter::buffered(None, true).expect("writer");
        writer.set_origin(origin);
        crate::draft::record_draft_opened(&mut writer, 18, Some(Team::Radiant));
        crate::draft::record_draft_phase(&mut writer, 100, crate::draft::phase::CM_BAN);
        crate::draft::record_draft_step(
            &mut writer,
            200,
            DraftStepKind::Ban,
            None,
            None,
            Some(HeroId(7)),
            None,
        );
        crate::draft::record_draft_step(
            &mut writer,
            300,
            DraftStepKind::Ban,
            Some(Team::Dire),
            None,
            Some(HeroId(8)),
            None,
        );
        crate::draft::record_draft_step(
            &mut writer,
            400,
            DraftStepKind::Pick,
            Some(Team::Radiant),
            None,
            Some(HeroId(9)),
            None,
        );
        crate::draft::record_draft_step(
            &mut writer,
            500,
            DraftStepKind::AbilityPick,
            None,
            Some(SlotId::of::<4>()),
            None,
            Some(AbilityId(300)),
        );
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(keyframe_match_info()),
        }));
        let (_, buffers) = writer.finish_buffered();
        let draft: Vec<MetaRecord> = decode(&buffers.expect("buffers").meta)
            .expect("meta")
            .records
            .into_iter()
            .filter(|record| {
                matches!(
                    record,
                    MetaRecord::DraftOpened { .. }
                        | MetaRecord::DraftStep { .. }
                        | MetaRecord::DraftPhase { .. }
                )
            })
            .collect();
        assert_eq!(
            draft,
            vec![
                MetaRecord::DraftOpened {
                    mode: 18,
                    first_pick: Some(0),
                },
                MetaRecord::DraftPhase {
                    at_ms: 100,
                    phase: crate::draft::phase::CM_BAN,
                },
                MetaRecord::DraftStep {
                    at_ms: 200,
                    kind: DraftStepKind::Ban,
                    team: None,
                    slot: None,
                    hero: Some(7),
                    ability: None,
                },
                MetaRecord::DraftStep {
                    at_ms: 300,
                    kind: DraftStepKind::Ban,
                    team: Some(1),
                    slot: None,
                    hero: Some(8),
                    ability: None,
                },
                MetaRecord::DraftStep {
                    at_ms: 400,
                    kind: DraftStepKind::Pick,
                    team: Some(0),
                    slot: None,
                    hero: Some(9),
                    ability: None,
                },
                MetaRecord::DraftStep {
                    at_ms: 500,
                    kind: DraftStepKind::AbilityPick,
                    team: None,
                    slot: Some(4),
                    hero: None,
                    ability: Some(300),
                },
            ],
            "origin {origin:?}"
        );
    }
}

#[test]
fn a_draft_step_of_a_side_or_a_seat_no_match_has_is_left_out() {
    use crate::meta::{DraftStepKind, Origin};
    use dotaoss_proto::{ReplayRecord, ServerMsg, limits::MAX_SEATS};

    let mut writer = crate::writer::ReplayWriter::buffered(None, true).expect("writer");
    writer.set_origin(Origin::DotaDem);
    writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
        info: Box::new(keyframe_match_info()),
    }));
    let last_seat = MAX_SEATS as u8 - 1;
    for team in [1, 2, u8::MAX] {
        writer.record_draft_meta(MetaRecord::DraftStep {
            at_ms: 0,
            kind: DraftStepKind::Ban,
            team: Some(team),
            slot: None,
            hero: Some(8),
            ability: None,
        });
        writer.record_draft_meta(MetaRecord::DraftStep {
            at_ms: 0,
            kind: DraftStepKind::Pick,
            team: Some(team),
            slot: None,
            hero: Some(9),
            ability: None,
        });
    }
    for slot in [last_seat, last_seat + 1, u8::MAX] {
        writer.record_draft_meta(MetaRecord::DraftStep {
            at_ms: 0,
            kind: DraftStepKind::AbilityPick,
            team: None,
            slot: Some(slot),
            hero: None,
            ability: Some(300),
        });
    }
    let (_, buffers) = writer.finish_buffered();
    let meta = decode(&buffers.expect("buffers").meta).expect("meta");
    let steps: Vec<_> = (meta.records.into_iter())
        .filter(|record| matches!(record, MetaRecord::DraftStep { .. }))
        .collect();
    let (team, slot) = (1, last_seat);
    assert_eq!(
        steps,
        [
            MetaRecord::DraftStep {
                at_ms: 0,
                kind: DraftStepKind::Ban,
                team: Some(team),
                slot: None,
                hero: Some(8),
                ability: None,
            },
            MetaRecord::DraftStep {
                at_ms: 0,
                kind: DraftStepKind::Pick,
                team: Some(team),
                slot: None,
                hero: Some(9),
                ability: None,
            },
            MetaRecord::DraftStep {
                at_ms: 0,
                kind: DraftStepKind::AbilityPick,
                team: None,
                slot: Some(slot),
                hero: None,
                ability: Some(300),
            },
        ]
    );
}

/// A converted Dota replay keeps the names its demo gives the two sides; a name schema 1 cannot
/// hold, an empty one and one for a third side are left out, and a live server's replay names
/// no team.
#[test]
fn a_converted_replay_names_its_teams_and_a_live_one_does_not() {
    use crate::meta::Origin;
    use dotaoss_proto::{ReplayRecord, ServerMsg};

    let team_names = |origin: Origin| -> Vec<(u8, String)> {
        let mut writer = crate::writer::ReplayWriter::buffered(None, true).expect("writer");
        writer.set_origin(origin);
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(keyframe_match_info()),
        }));
        writer.record_dota_team_name(0, "Release Hallucation".into());
        writer.record_dota_team_name(1, String::new());
        writer.record_dota_team_name(1, "x".repeat(crate::meta::MAX_TEAM_NAME_BYTES + 1));
        writer.record_dota_team_name(2, "Neutrals".into());
        writer.record_dota_team_name(1, "y".repeat(crate::meta::MAX_TEAM_NAME_BYTES));
        let (_, buffers) = writer.finish_buffered();
        decode(&buffers.expect("buffers").meta)
            .expect("meta")
            .records
            .into_iter()
            .filter_map(|record| match record {
                MetaRecord::DotaTeamName { team, name } => Some((team, name)),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        team_names(Origin::DotaDem),
        vec![
            (0, "Release Hallucation".to_owned()),
            (1, "y".repeat(crate::meta::MAX_TEAM_NAME_BYTES)),
        ]
    );
    assert_eq!(team_names(Origin::LiveServer), Vec::new());
}

#[test]
fn match_setup_refuses_rates_outside_the_game_grid_before_terrain_decode() {
    use dotaoss_core::match_info::{MatchGeometry, MatchInfoError};
    let mut info = keyframe_match_info();
    for hz in [9, 241] {
        info.tick_rate = hz;
        assert_eq!(
            MatchGeometry::new(&info).unwrap_err(),
            MatchInfoError::RuleOutOfRange(dotaoss_core::RuleBoundError {
                field: "tick_rate",
                value: i64::from(hz),
                min: 10,
                max: 240,
            })
        );
    }
    info.tick_rate = 0;
    assert_eq!(
        MatchGeometry::new(&info).unwrap_err(),
        MatchInfoError::ZeroTickRate
    );
}

#[test]
fn replay_uses_the_recorded_rate_for_keyframes_and_refuses_a_rate_change() {
    use dotaoss_proto::{FullRecord, ReplayRecord, ServerMsg, Tick, WorldView};

    let mut writer = crate::writer::ReplayWriter::buffered(None, true).unwrap();
    let mut info = keyframe_match_info();
    info.tick_rate = 23;
    writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
        info: Box::new(info.clone()),
    }));
    for tick in [7, 696, 697, 698] {
        let tick = Tick::new(tick);
        writer.record(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
            FullRecord {
                tick,
                view: WorldView {
                    tick,
                    ..WorldView::default()
                },
                events: Vec::new(),
            },
        ))));
    }
    info.tick_rate = 24;
    writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
        info: Box::new(info),
    }));
    let (stats, buffers) = writer.finish_buffered();
    assert!(stats.truncated);
    let bytes = buffers.unwrap().replay;
    let frames = crate::reader::scan_keyframes(&mut Cursor::new(&bytes)).unwrap();
    assert_eq!(
        frames.into_iter().map(|(tick, _)| tick).collect::<Vec<_>>(),
        [7 + 30 * 23]
    );
}
