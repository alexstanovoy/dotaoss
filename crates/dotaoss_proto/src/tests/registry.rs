//! The wire is append-only: what the registries record never changes.

use std::collections::HashSet;

use serde::Deserialize;
use serde_reflection::{
    ContainerFormat, Format, Named, Registry, Tracer, TracerConfig, VariantFormat,
};

use crate::*;

/// The wire's layout as committed: one line a struct field, tuple element or
/// enum variant, with its position.
const WIRE: &str = include_str!("../../registry/wire.txt");

/// The wire's frozen baseline (version 2): never edited or renumbered, so
/// `wire.txt` can only append new positions after it.
const FROZEN_WIRE: &str = include_str!("../../registry/wire-baseline.txt");

/// FNV-1a hash of [`FROZEN_WIRE`]: editing the frozen baseline fails the test.
const FROZEN_WIRE_HASH: u64 = 0x0134_0001_b1bf_d4fe;

fn layout_positions(layout: &str) -> Vec<&str> {
    layout
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

#[test]
fn the_committed_wire_layout_only_appends_after_the_frozen_baseline() {
    let hash = FROZEN_WIRE
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    assert_eq!(
        hash, FROZEN_WIRE_HASH,
        "registry/wire-baseline.txt is frozen and must not be edited"
    );
    let frozen = layout_positions(FROZEN_WIRE);
    let committed = layout_positions(WIRE);
    assert!(
        committed.starts_with(&frozen),
        "registry/wire.txt must keep every baseline position in order and only append new lines"
    );
}

#[test]
fn appended_cheats_keep_their_wire_positions() {
    let orders = [
        (
            30,
            Cheat::Stun {
                target: Target::None,
                ticks: 1,
            },
        ),
        (
            31,
            Cheat::Control {
                target: Target::None,
                control: ControlKind::Stun,
                ticks: 1,
            },
        ),
        (32, Cheat::Experience { amount: 1 }),
        (
            33,
            Cheat::Restore {
                health_bp: 1,
                mana_bp: 0,
                ticks: 1,
            },
        ),
        (
            34,
            Cheat::Destroy {
                target: Target::None,
            },
        ),
        (35, Cheat::LearnAbility { slot: 1 }),
        (38, Cheat::ToggleUpgrade { scepter: true }),
        (
            39,
            Cheat::RefreshHero {
                spells: true,
                health: false,
            },
        ),
        (
            47,
            Cheat::SetVitals {
                target: Target::None,
                hp: Some(500),
                mana: Some(200),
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
                tier: 1,
                artifact: ItemId(164),
                enchantment: Some(ItemId(176)),
                curio_boost: false,
            },
        ),
        (
            51,
            Cheat::Hit {
                target: Target::None,
                amount: 10_000,
                kind: DamageKind::Pure,
                attributed: true,
            },
        ),
        (
            52,
            Cheat::SpawnUnit {
                unit: DemoUnit::LaneCreep {
                    kind: UnitKind::CreepMelee,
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
        (54, Cheat::ReliableGold { amount: 500 }),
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
fn the_wire_layout_only_grows() {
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
    let changed: Vec<&str> = committed
        .iter()
        .copied()
        .filter(|line| !live_set.contains(line))
        .collect();
    assert!(
        changed.is_empty(),
        "these wire positions changed or disappeared; keep them and retire them instead:\n{}",
        changed.join("\n")
    );
    let unregistered: Vec<&String> = live
        .iter()
        .filter(|line| !committed_set.contains(line.as_str()))
        .collect();
    assert!(
        unregistered.is_empty(),
        "append these to crates/dotaoss_proto/registry/wire.txt:\n{}",
        unregistered
            .iter()
            .map(|line| line.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// What two builds of different wires still read of each other: a client's
/// hello with its role, the server's refusal of another wire and a replay's
/// header. Postcard reads by position, so a field or a role appended to them
/// would make the build without it fail to read the build with it, and two
/// builds would part on a decoding error instead of naming both fingerprints.
#[test]
fn what_builds_of_other_wires_read_of_each_other_never_grows() {
    let frozen = [
        "variant ClientMsg 0 Hello {}",
        "field ClientMsg::Hello 0 role: Role",
        "field ClientMsg::Hello 1 name: String",
        "field ClientMsg::Hello 2 key: Option<SeatKey>",
        "field ClientMsg::Hello 3 wire_fingerprint: u64",
        "variant Role 0 Player",
        "variant Role 1 Bot",
        "variant Role 2 Spectator",
        "variant Role 3 Referee",
        "newtype SeatKey [u8; 32]",
        "variant ServerMsg 9 WireMismatch {}",
        "field ServerMsg::WireMismatch 0 server_fingerprint: u64",
        "variant ReplayRecord 2 Header(ReplayHeader)",
        "field ReplayHeader 0 magic: [u8; 8]",
        "field ReplayHeader 1 wire_fingerprint: u64",
    ];
    let owners = [
        "ClientMsg::Hello",
        "Role",
        "SeatKey",
        "ServerMsg::WireMismatch",
        "ReplayHeader",
    ];
    let live = layout_lines(&trace_wire());
    let owned: Vec<&str> = live
        .iter()
        .map(String::as_str)
        .filter(|line| line.split(' ').nth(1).is_some_and(|o| owners.contains(&o)))
        .collect();
    let grown: Vec<&str> = owned
        .iter()
        .copied()
        .filter(|line| !frozen.contains(line))
        .collect();
    assert!(
        grown.is_empty(),
        "the version handshake is frozen; say this in a message of its own instead:\n{}",
        grown.join("\n")
    );
}

/// Every type reachable from the things that cross the wire, the report a
/// launcher reads among them, each enum traced on its own so that no variant
/// goes unseen.
fn trace_wire() -> Registry {
    // The validated version visitor needs a valid non-empty string sample.
    let mut tracer = Tracer::new(
        TracerConfig::default()
            .default_borrowed_str_value("v1")
            .default_string_value("v1".to_owned()),
    );
    let mut enums = HashSet::new();
    trace::<ClientMsg>(&mut tracer, &mut enums);
    trace::<ServerMsg>(&mut tracer, &mut enums);
    trace::<ReplayRecord>(&mut tracer, &mut enums);
    trace::<ReplayCamera>(&mut tracer, &mut enums);
    trace::<MatchReport>(&mut tracer, &mut enums);
    trace::<Order>(&mut tracer, &mut enums);
    trace::<Target>(&mut tracer, &mut enums);
    trace::<Cheat>(&mut tracer, &mut enums);
    trace::<DemoUnit>(&mut tracer, &mut enums);
    trace::<ControlKind>(&mut tracer, &mut enums);
    trace::<EventKind>(&mut tracer, &mut enums);
    trace::<GoldAwardKind>(&mut tracer, &mut enums);
    trace::<RejectReason>(&mut tracer, &mut enums);
    trace::<DamageKind>(&mut tracer, &mut enums);
    trace::<Inflictor>(&mut tracer, &mut enums);
    trace::<ProjectileModel>(&mut tracer, &mut enums);
    trace::<Role>(&mut tracer, &mut enums);
    trace::<TickMode>(&mut tracer, &mut enums);
    trace::<PickPhase>(&mut tracer, &mut enums);
    trace::<CaptainsModePhase>(&mut tracer, &mut enums);
    trace::<Team>(&mut tracer, &mut enums);
    trace::<Aim>(&mut tracer, &mut enums);
    trace::<TimeOfDayOverride>(&mut tracer, &mut enums);
    trace::<UnitKind>(&mut tracer, &mut enums);
    trace::<CreepTier>(&mut tracer, &mut enums);
    trace::<Attribute>(&mut tracer, &mut enums);
    trace::<Audience>(&mut tracer, &mut enums);
    trace::<Body>(&mut tracer, &mut enums);
    trace::<Speaker>(&mut tracer, &mut enums);
    trace::<SayRefusal>(&mut tracer, &mut enums);
    trace::<Codec>(&mut tracer, &mut enums);
    trace::<PingKind>(&mut tracer, &mut enums);
    trace::<PingAt>(&mut tracer, &mut enums);
    trace::<TeamCall>(&mut tracer, &mut enums);
    trace::<LaneId>(&mut tracer, &mut enums);
    trace::<CallObjective>(&mut tracer, &mut enums);
    trace::<ResourceCall>(&mut tracer, &mut enums);
    trace::<CreepSide>(&mut tracer, &mut enums);
    trace::<RuneKind>(&mut tracer, &mut enums);
    trace::<TreeKind>(&mut tracer, &mut enums);
    trace::<ObjectiveKind>(&mut tracer, &mut enums);
    trace::<LaneKind>(&mut tracer, &mut enums);
    trace::<RulePreset>(&mut tracer, &mut enums);
    trace::<Disassembly>(&mut tracer, &mut enums);
    trace::<LotusTier>(&mut tracer, &mut enums);
    trace::<ForcedPhase>(&mut tracer, &mut enums);
    trace::<UnitActionPhase>(&mut tracer, &mut enums);
    trace::<AbortReason>(&mut tracer, &mut enums);
    trace::<UpgradeKind>(&mut tracer, &mut enums);
    trace::<BarrierKind>(&mut tracer, &mut enums);
    trace::<RelocationCause>(&mut tracer, &mut enums);
    trace::<AlternateAction>(&mut tracer, &mut enums);
    trace::<FlightEnd>(&mut tracer, &mut enums);
    trace::<DenyEligibility>(&mut tracer, &mut enums);
    trace::<MapRuleSource>(&mut tracer, &mut enums);
    trace::<CourierAbilityRole>(&mut tracer, &mut enums);
    trace::<RecapAttacker>(&mut tracer, &mut enums);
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

fn trace<'de, T: Deserialize<'de>>(tracer: &mut Tracer, enums: &mut HashSet<String>) {
    let (format, _) = tracer.trace_simple_type::<T>().expect("trace");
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

    let unit = EntityId {
        idx: 27,
        generation: 1,
    };
    let calls = [
        TeamCall::AbilityStatus {
            unit,
            slot: AbilitySlot(7),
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
            to_seat: SlotId(9),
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
            tick: Some(17),
            from: Speaker::Seat(SlotId(0)),
            line,
        });
        let frame = encode_frame_to_vec(&heard).expect("encode echo");
        assert_eq!(decode_payload::<ServerMsg>(&frame[4..]).unwrap(), heard);
    }
}
