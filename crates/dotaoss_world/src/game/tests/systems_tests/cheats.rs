//! Internal cheat unit tests covering `i32::MAX` saturation and direct `World::cheat`
//! defense-in-depth bypassing wire admission.
//! All protocol-observable cheat E2E tests live in `crates/dotaoss_scenarios/tests/vision_lanes_modes/cheats_and_client.rs`.

use dotaoss_core::rules;
use dotaoss_proto::{Cheat, ModifierSpec, SlotId, Target};

use super::support::{a_spec, spec};
use crate::game::tests::support::{self, seat_cheat};
use crate::game::{Entity, Event, MatchConfig, World};

fn config(cheats: bool) -> MatchConfig {
    MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        cheats,
        ..support::config()
    }
}

fn world_with(cheats: bool) -> (World, Entity) {
    let cfg = config(cheats);
    let world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    let hero = world.seats[0].unit.expect("stood up");
    (world, hero)
}

fn cheat(world: &mut World, cheat: Cheat) -> Vec<Event> {
    seat_cheat(world, cheat)
}

#[test]
fn repeated_experience_grants_cannot_overflow_the_seat_total() {
    let (mut world, _) = world_with(true);
    world.seats[0].xp = i32::MAX - 5;
    world.seats[0].level = rules::HERO_MAX_LEVEL;
    cheat(
        &mut world,
        Cheat::Experience {
            amount: dotaoss_proto::CheatExperience::of::<10>(),
        },
    );
    assert_eq!(world.seats[0].xp, i32::MAX);
}

#[test]
fn an_unbounded_cheat_is_turned_away_even_when_it_skips_the_gate() {
    let (mut world, hero) = world_with(true);
    let unbounded = spec(|s| s.max_hp = ModifierSpec::MAX_SCALE + 1);
    assert!(dotaoss_proto::BoundedModifierSpec::new(unbounded).is_none());
    assert!(dotaoss_proto::ModifierTicks::new(0).is_none());
    // Both unbounded spec and zero ticks fail wire decode before reaching World.
    for raw in [
        dotaoss_proto::encode_frame_to_vec(&(
            4u8,
            Target::None,
            unbounded,
            dotaoss_proto::Ticks::new(10),
        ))
        .expect("encode unbounded spec"),
        dotaoss_proto::encode_frame_to_vec(&(
            4u8,
            Target::None,
            a_spec(),
            dotaoss_proto::Ticks::ZERO,
        ))
        .expect("encode zero ticks"),
    ] {
        assert_eq!(
            dotaoss_proto::decode_payload::<Cheat>(&raw[dotaoss_proto::LEN_PREFIX..]),
            Err(dotaoss_proto::CodecError::Malformed)
        );
    }
    // Cross-field invalid SetVitals is still turned away even if constructed in memory.
    let hp_before = world.health.get(hero).unwrap().hp;
    world.cheat(
        SlotId::of::<0>(),
        Some(hero),
        Cheat::SetVitals {
            target: Target::None,
            hp: None,
            mana: None,
        },
        &mut Vec::new(),
    );
    assert_eq!(world.health.get(hero).unwrap().hp, hp_before);
}

#[test]
fn skip_fountain_linger_strips_fountain_aura_on_cheat_teleport_without_affecting_default_hash() {
    let mut cfg_default = MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        cheats: true,
        ..support::config_on(dotaoss_core::DOTA_ID)
    };
    cfg_default.skip_fountain_linger = false;
    let mut w_default = World::for_match(&crate::KITS, &cfg_default, cfg_default.rng());
    let mut cfg_skip = cfg_default.clone();
    cfg_skip.skip_fountain_linger = true;
    let mut w_skip = World::for_match(&crate::KITS, &cfg_skip, cfg_skip.rng());
    assert_ne!(
        w_default.hash(),
        w_skip.hash(),
        "skip_fountain_linger=true must enter the world fingerprint"
    );

    let away = dotaoss_proto::Vec2::from_ints(7500, 7500);
    // Advance one tick so both heroes pick up the fountain aura.
    let _ = w_default.step();
    let _ = w_skip.step();
    let h_default = w_default.seats[0].unit.expect("hero");
    let h_skip = w_skip.seats[0].unit.expect("hero");
    let has_fountain = |w: &World, u: Entity| {
        w.modifiers.get(u).is_some_and(|m| {
            m.active()
                .any(|h| matches!(h.kind, dotaoss_core::ModifierKind::Fountain { .. }))
        })
    };
    assert!(has_fountain(&w_default, h_default));
    assert!(has_fountain(&w_skip, h_skip));

    let tp = Cheat::Teleport { at: away };
    cheat(&mut w_default, tp);
    cheat(&mut w_skip, tp);
    assert!(
        has_fountain(&w_default, h_default),
        "default MatchConfig preserves real fountain linger after Cheat::Teleport"
    );
    assert!(
        !has_fountain(&w_skip, h_skip),
        "skip_fountain_linger clears fountain aura immediately on Cheat::Teleport"
    );
}

#[test]
fn control_kind_break_mute_hex_and_ethereal_apply_status_and_rules() {
    use dotaoss_proto::{ControlKind, StatusFlags};
    let (mut world, hero) = world_with(true);
    let _ = world.step();

    for (control, expected_bits, expected_effect) in [
        (
            ControlKind::Break,
            StatusFlags::BROKEN,
            dotaoss_proto::EffectId::BROKEN,
        ),
        (
            ControlKind::Mute,
            StatusFlags::MUTED,
            dotaoss_proto::EffectId::MUTED,
        ),
        (
            ControlKind::Hex,
            StatusFlags::HEXED | StatusFlags::MUTED | StatusFlags::SILENCED | StatusFlags::DISARMED,
            dotaoss_proto::EffectId::POISON_TOUCH_HEX,
        ),
        (
            ControlKind::Ethereal,
            StatusFlags::ETHEREAL | StatusFlags::DISARMED,
            dotaoss_proto::EffectId::GHOST_FORM,
        ),
    ] {
        let mut w = world.clone();
        cheat(
            &mut w,
            Cheat::Control {
                target: Target::None,
                control,
                ticks: dotaoss_proto::ModifierTicks::of::<30>(),
            },
        );
        let view = w.view(dotaoss_proto::Team::Radiant);
        let u = view
            .units
            .iter()
            .find(|u| u.hero.is_some() && u.team == dotaoss_proto::Team::Radiant)
            .expect("hero view");
        assert_eq!(
            u.statuses.bits & expected_bits,
            expected_bits,
            "{control:?} missing status bits: got {:#x}",
            u.statuses.bits
        );
        assert!(
            u.effects.iter().any(|e| e.id == expected_effect),
            "{control:?} missing effect {expected_effect:?}"
        );
        if control == ControlKind::Hex {
            assert_eq!(u.move_speed, dotaoss_proto::Fixed::from_int(140));
        }
        assert!(w.broken(hero) == (control == ControlKind::Break));
        assert!(w.muted(hero) == matches!(control, ControlKind::Mute | ControlKind::Hex));
        assert!(w.hexed(hero) == (control == ControlKind::Hex));
        assert!(w.attack_immune(hero) == (control == ControlKind::Ethereal));
    }
}

#[test]
fn v10_staging_cheats_apply_and_validate_bounds() {
    use dotaoss_proto::{
        ControlKind, CreepTier, DamageKind, DemoUnit, EventKind, ItemId, RejectReason, Team,
        UnitKind, Vec2,
    };

    let mut cfg = MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        cheats: true,
        neutral_items: true,
        skip_fountain_linger: true,
        picks: vec![
            dotaoss_proto::Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: dotaoss_proto::HeroId::SHADOW_FIEND,
            },
            dotaoss_proto::Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: dotaoss_proto::HeroId::AXE,
            },
        ],
        ..support::config_on(dotaoss_core::DOTA_ID)
    };
    let _ = &mut cfg;
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    let hero = world.seats[0].unit.expect("hero");
    let enemy = world.seats[1].unit.expect("enemy");
    let arena = Vec2::from_ints(7500, 7500);
    cheat(&mut world, Cheat::Teleport { at: arena });

    // 1. SetVitals sets HP and mana directly without firing EventKind::Damaged.
    assert_eq!(
        world.check_cheat(
            SlotId::of::<0>(),
            Some(hero),
            &Cheat::SetVitals {
                target: Target::None,
                hp: None,
                mana: None,
            },
        ),
        Err(RejectReason::BadCheat)
    );
    let ev = cheat(
        &mut world,
        Cheat::SetVitals {
            target: Target::None,
            hp: Some(dotaoss_proto::CheatHp::of::<123>()),
            mana: Some(dotaoss_proto::CheatMana::of::<45>()),
        },
    );
    assert!(
        !ev.iter()
            .any(|e| matches!(e.kind(), EventKind::Damaged { .. })),
        "SetVitals must not emit EventKind::Damaged"
    );
    assert_eq!(world.health.get(hero).unwrap().hp.to_int(), 123);
    assert_eq!(world.mana.get(hero).unwrap().mana.to_int(), 45);
    // Clamping to max bounds works cleanly.
    cheat(
        &mut world,
        Cheat::SetVitals {
            target: Target::None,
            hp: Some(dotaoss_proto::CheatHp::of::<999_999>()),
            mana: Some(dotaoss_proto::CheatMana::of::<999_999>()),
        },
    );
    let max_hp = world.stats.get(hero).unwrap().max_hp;
    let max_mana = world.stats.get(hero).unwrap().max_mana;
    assert_eq!(world.health.get(hero).unwrap().hp, max_hp);
    assert_eq!(world.mana.get(hero).unwrap().mana, max_mana);

    // 2. SetFacing faces toward target and rejects exact self-position.
    let pos = world.pos(hero).unwrap();
    assert_eq!(
        world.check_cheat(
            SlotId::of::<0>(),
            Some(hero),
            &Cheat::SetFacing {
                target: Target::None,
                toward: pos,
            },
        ),
        Err(RejectReason::BadCheat)
    );
    let east = pos + Vec2::from_ints(400, 0);
    cheat(
        &mut world,
        Cheat::SetFacing {
            target: Target::None,
            toward: east,
        },
    );
    assert_eq!(
        world.transform.get(hero).unwrap().facing,
        dotaoss_core::facing_towards(pos, east)
    );

    // 3. Dispel removes basic vs strong debuffs and buffs without spawning heroes.
    let seats_before = world.seats.len();
    cheat(
        &mut world,
        Cheat::Control {
            target: Target::None,
            control: ControlKind::Silence,
            ticks: dotaoss_proto::ModifierTicks::of::<90>(),
        },
    );
    cheat(
        &mut world,
        Cheat::Control {
            target: Target::None,
            control: ControlKind::Stun,
            ticks: dotaoss_proto::ModifierTicks::of::<90>(),
        },
    );
    cheat(
        &mut world,
        Cheat::Dispel {
            target: Target::None,
            strong: false,
            buffs: false,
        },
    );
    assert!(!world.silenced(hero), "basic dispel removes Silence");
    assert!(world.held(hero), "basic dispel does not remove Stun");
    cheat(
        &mut world,
        Cheat::Dispel {
            target: Target::None,
            strong: true,
            buffs: false,
        },
    );
    assert!(!world.held(hero), "strong dispel removes Stun");
    assert_eq!(
        world.seats.len(),
        seats_before,
        "Dispel spawns no temp hero"
    );

    cheat(
        &mut world,
        Cheat::Control {
            target: Target::None,
            control: ControlKind::Ethereal,
            ticks: dotaoss_proto::ModifierTicks::of::<90>(),
        },
    );
    assert!(world.attack_immune(hero));
    cheat(
        &mut world,
        Cheat::Dispel {
            target: Target::None,
            strong: false,
            buffs: true,
        },
    );
    assert!(!world.attack_immune(hero), "buff dispel removes Ethereal");

    // 4. EquipNeutral equips artifact + enchantment + optional Curio boost and validates items.
    let mask = dotaoss_core::item_by_key("item_possessed_mask").unwrap();
    let bubble = dotaoss_core::item_by_key("item_safety_bubble").unwrap();
    let quick = dotaoss_core::item_by_key("item_enhancement_quickened").unwrap();
    assert_eq!(
        world.check_cheat(
            SlotId::of::<0>(),
            Some(hero),
            &Cheat::EquipNeutral {
                tier: dotaoss_proto::CheatNeutralTier::of::<1>(),
                artifact: ItemId::BLINK_DAGGER,
                enchantment: None,
                curio_boost: false,
            },
        ),
        Err(RejectReason::BadCheat)
    );
    cheat(
        &mut world,
        Cheat::EquipNeutral {
            tier: dotaoss_proto::CheatNeutralTier::of::<2>(),
            artifact: bubble,
            enchantment: Some(quick),
            curio_boost: true,
        },
    );
    let slot = world
        .inventory
        .get(hero)
        .unwrap()
        .neutral
        .expect("neutral slot");
    assert_eq!(slot.tier, 2);
    assert_eq!(slot.artifact.id, bubble);
    assert_eq!(slot.enchantment.id, quick);
    assert_eq!(slot.enchantment.level, 2);
    assert!(
        world
            .neutral_items_rt
            .curio_boost
            .iter()
            .any(|&(s, _)| s == SlotId::of::<0>())
    );
    // Tier 1 artifact carried to Tier 2 has level 2 and clears Curio when curio_boost = false.
    cheat(
        &mut world,
        Cheat::EquipNeutral {
            tier: dotaoss_proto::CheatNeutralTier::of::<2>(),
            artifact: mask,
            enchantment: None,
            curio_boost: false,
        },
    );
    let slot2 = world
        .inventory
        .get(hero)
        .unwrap()
        .neutral
        .expect("neutral slot");
    assert_eq!(slot2.artifact.id, mask);
    assert_eq!(slot2.artifact.level, 2);
    assert!(world.neutral_items_rt.curio_boost.is_empty());

    // 5. Hit applies attributed lethal damage crediting the issuing hero.
    let enemy_wire = crate::game::wire_id(enemy);
    let kills_before = world.seats[0].kills;
    cheat(
        &mut world,
        Cheat::Hit {
            target: Target::Unit(enemy_wire),
            amount: dotaoss_proto::CheatHitDamage::of::<50_000>(),
            kind: DamageKind::Pure,
            attributed: true,
        },
    );
    assert!(world.seats[1].dead(), "attributed Hit kills enemy hero");
    assert_eq!(
        world.seats[0].kills,
        kills_before + 1,
        "kill credited to issuer"
    );

    // 6. SpawnUnit spawns lane creep on Dire directly at coordinate.
    let creep_pos = arena + Vec2::from_ints(300, 0);
    let count_before = world.entities.iter().count();
    cheat(
        &mut world,
        Cheat::SpawnUnit {
            unit: DemoUnit::LaneCreep {
                kind: dotaoss_proto::LaneCreepKind::MELEE,
                tier: CreepTier::Normal,
            },
            team: Team::Dire,
            at: creep_pos,
        },
    );
    assert_eq!(world.entities.iter().count(), count_before + 1);
    let spawned = world
        .entities
        .iter()
        .find(|&e| {
            world.kind.get(e) == Some(&UnitKind::CreepMelee)
                && world.team.get(e) == Some(&Team::Dire)
                && world
                    .pos(e)
                    .is_some_and(|p| p.within(creep_pos, dotaoss_proto::Fixed::from_int(64)))
        })
        .expect("spawned Dire melee creep at coordinate");
    assert!(world.demo_shared.contains(spawned));

    // 7. PlantTree plants Iron-Branch-style tree at coordinate without moving hero.
    let tree_pos = arena + Vec2::from_ints(-250, 0);
    let trees_before = world.trees.planted_count();
    let hero_pos_before = world.pos(hero).unwrap();
    cheat(&mut world, Cheat::PlantTree { at: tree_pos });
    assert_eq!(world.trees.planted_count(), trees_before + 1);
    assert_eq!(world.pos(hero).unwrap(), hero_pos_before);

    // 8. ReliableGold adjusts reliable gold directly and preserves unreliable gold.
    let unrel_before = world.seats[0].unreliable_gold();
    let rel_before = world.seats[0].reliable_gold();
    cheat(
        &mut world,
        Cheat::ReliableGold {
            amount: dotaoss_proto::CheatGold::of::<750>(),
        },
    );
    assert_eq!(world.seats[0].reliable_gold(), rel_before + 750);
    assert_eq!(world.seats[0].unreliable_gold(), unrel_before);
    cheat(
        &mut world,
        Cheat::ReliableGold {
            amount: dotaoss_proto::CheatGold::of::<-10_000>(),
        },
    );
    assert_eq!(world.seats[0].reliable_gold(), 0);
    assert_eq!(world.seats[0].unreliable_gold(), unrel_before);
}
