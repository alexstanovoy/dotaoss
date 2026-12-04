//! End-to-end tests for Clinkz (`npc_dota_hero_clinkz`).

use bota_core::ModifierKind as Mk;
use bota_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, Order, TalentSlot, Target, Team};

use super::hero_harness::{HeroTestFixture, grant_scepter, grant_shard, spawn_creep};
use crate::game::{Entity, World, wire_id};

fn set_clinkz_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    Ab::STRAFE => q,
                    Ab::SEARING_ARROWS => w,
                    Ab::DEATH_PACT => e,
                    Ab::SKELETON_WALK => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn clinkz_spawn_stats_and_infernal_shred_innate() {
    let mut f = HeroTestFixture::new(HeroId::CLINKZ, 400);
    let s1 = f.world.stats.get(f.hero).copied().unwrap();
    assert_eq!(s1.attributes.strength, Fixed::from_int(18));
    assert_eq!(s1.attributes.agility, Fixed::from_int(25));
    assert_eq!(s1.attributes.intelligence, Fixed::from_int(21));
    assert_eq!(s1.move_speed, Fixed::from_int(285));
    assert_eq!(f.world.carried_level(f.hero, Ab::INFERNAL_SHRED), 1);

    // Attacking foe applies 3 stacks of Infernal Shred armor piercing per hero attack (cap 20).
    let foe_wire = wire_id(f.foe);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(foe_wire),
        },
    );
    let mut landed = 0;
    for _ in 0..60 {
        for event in f.world.step() {
            if let bota_proto::EventKind::Damaged {
                source: Some(source),
                target,
                inflictor: None,
                kind: bota_proto::DamageKind::Physical,
                ..
            } = event.kind()
                && source == wire_id(f.hero)
                && target == foe_wire
            {
                landed += 1;
            }
        }
    }
    assert!(f.has_effect(f.foe, Ef::CLINKZ_INFERNAL_SHRED));
    let stacks: u16 = f
        .world
        .modifiers
        .get(f.foe)
        .and_then(|m| {
            m.active().find_map(|h| match h.kind {
                Mk::Stacks {
                    effect: Ef::CLINKZ_INFERNAL_SHRED,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        })
        .unwrap_or(0);
    // clinkz_infernal_shred: 3 stacks per hero attack, 20 at most.
    assert_eq!(stacks, (3 * landed).min(20), "{landed} attacks landed");

    // Break prevents further Infernal Shred application on a fresh target.
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (350, 0));
    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(foe2), Ab::STRAFE, Some(120));
    f.world.ensure_stats(f.hero);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(foe2)),
        },
    );
    f.step(40);
    assert!(!f.has_effect(foe2, Ef::CLINKZ_INFERNAL_SHRED));
}

#[test]
fn strafe_grants_attack_speed_range_and_talents() {
    let mut f = HeroTestFixture::new(HeroId::CLINKZ, 400);
    set_clinkz_skills(&mut f, 25, 4, 0, 0, 0);
    let as_before = f.world.stats.get(f.hero).unwrap().attack_speed;
    let range_before = f.world.stats.get(f.hero).unwrap().attack_range;

    f.cast(0, 0, Target::None);
    f.step(3);
    assert!(f.has_effect(f.hero, Ef::CLINKZ_STRAFE));
    let as_after = f.world.stats.get(f.hero).unwrap().attack_speed;
    let range_after = f.world.stats.get(f.hero).unwrap().attack_range;
    assert_eq!(as_after - as_before, Fixed::from_int(240));
    assert_eq!(range_after - range_before, Fixed::from_int(200));

    // L20R (+40 Strafe Attack Speed) and L25R (-9s Strafe Cooldown).
    learn_slot(&mut f.world, f.hero, 5);
    learn_slot(&mut f.world, f.hero, 7);
    f.world.refresh_cooldowns(f.hero, false);
    f.step(120);
    f.cast(0, 0, Target::None);
    f.step(2);
    let as_talented = f.world.stats.get(f.hero).unwrap().attack_speed;
    assert_eq!(as_talented - as_before, Fixed::from_int(280));
    let cd = f.world.abilities.get(f.hero).unwrap().slots[0].cooldown;
    // clinkz_strafe rank 4 cooldown 15 s, minus the L25R talent's 9 s: 6 s.
    assert_eq!(f.world.ability_cooldown(f.hero, Ab::STRAFE, 4), 180);
    assert_eq!(cd, 180 - 2, "two ticks into the cooldown");
}

#[test]
fn searing_arrows_manual_orb_and_autocast_deal_bonus_damage() {
    use crate::game::UnitOrder;
    use bota_proto::{AbilitySlot, DamageKind, EventKind};

    static FIXED_DAMAGE_CLINKZ: bota_core::UnitDef = bota_core::UnitDef {
        damage_spread: 0,
        ..bota_core::heroes::clinkz::CLINKZ
    };
    for autocast in [false, true] {
        let mut f = HeroTestFixture::new(HeroId::CLINKZ, 450);
        f.world
            .def
            .insert(f.hero, crate::game::Def(&FIXED_DAMAGE_CLINKZ));
        f.world.set_order(f.hero, UnitOrder::Stand);
        f.world.set_order(f.foe, UnitOrder::Stand);
        set_clinkz_skills(&mut f, 7, 0, 4, 0, 0);
        if autocast {
            f.order(
                0,
                Order::ToggleAuto {
                    slot: AbilitySlot(1),
                },
            );
            assert!(f.world.ability_auto_cast(f.hero, Ab::SEARING_ARROWS));
        }
        let target = Target::Unit(wire_id(f.foe));
        let order = if autocast {
            Order::Attack { target }
        } else {
            Order::Cast {
                slot: AbilitySlot(1),
                target,
            }
        };
        let attacker = *f.world.stats.get(f.hero).unwrap();
        let defender = *f.world.stats.get(f.foe).unwrap();
        let block = super::support::next_innate_block(&f.world, f.foe);
        let expected = super::hero_harness::reported_damage(
            attacker.damage + 65 - block,
            DamageKind::Physical,
            defender.armor,
            defender.magic_resist_bp,
        );
        let mana_before = f.world.mana.get(f.hero).unwrap().mana;
        let mut damage = Vec::new();
        let mut launched = None;
        for tick in 0..30 {
            let events = if tick == 0 {
                f.world.advance_checked(&[crate::game::Command {
                    slot: bota_proto::SlotId(0),
                    unit: None,
                    order,
                    queue: false,
                    seq: 0,
                }])
            } else {
                f.world.advance_trusted(&[])
            };
            assert!(f.world.refused.is_empty());
            for event in events {
                match event.kind() {
                    EventKind::AttackLaunched { attacker, .. } if attacker == wire_id(f.hero) => {
                        assert!(launched.replace(tick).is_none());
                    }
                    EventKind::Damaged {
                        source: Some(source),
                        amount,
                        inflictor,
                        ..
                    } if source == wire_id(f.hero) => {
                        assert_eq!(inflictor, None);
                        damage.push(amount);
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(damage, [expected]);
        assert_eq!(
            launched,
            Some(bota_core::phase_ticks_left(
                attacker.attack_point,
                0,
                attacker.attack_speed
            ))
        );
        // 10 mana for the cast (clinkz_searing_arrows), minus the second's regeneration of
        // 0.05 per intelligence (34.2 at level 7).
        let spent = mana_before - f.world.mana.get(f.hero).unwrap().mana;
        assert_eq!(spent.to_int(), 8, "{spent}");
        assert!(f.world.alive(f.foe));
    }
}

#[test]
fn death_pact_consumes_creep_grants_hp_and_uses_charges() {
    let mut f = HeroTestFixture::new(HeroId::CLINKZ, 600);
    set_clinkz_skills(&mut f, 15, 0, 0, 4, 0);
    // L15L (+300 Death Pact Health Gain).
    learn_slot(&mut f.world, f.hero, 2);

    let creep_pos = f.pos(f.hero) + bota_proto::Vec2::from_ints(200, 0);
    let creep = spawn_creep(&mut f.world, Team::Dire, creep_pos);

    let max_hp_before = f.world.stats.get(f.hero).unwrap().max_hp;
    f.cast(0, 2, Target::Unit(wire_id(creep)));
    f.step(12);

    assert!(!f.world.alive(creep), "Death Pact should kill the creep");
    assert!(f.has_effect(f.hero, Ef::CLINKZ_DEATH_PACT));
    let max_hp_after = f.world.stats.get(f.hero).unwrap().max_hp;
    // Base L4 400 + L15L 300 = 700 bonus max HP.
    assert_eq!(max_hp_after - max_hp_before, Fixed::from_int(700));
    // At L4 Death Pact has 2 charges, so slot cooldown after 1 cast is 0.
    assert_eq!(f.world.abilities.get(f.hero).unwrap().slots[2].cooldown, 0);
}

#[test]
fn skeleton_walk_invis_break_spawns_archers_and_burning_barrage_army() {
    let mut f = HeroTestFixture::new(HeroId::CLINKZ, 400);
    f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    set_clinkz_skills(&mut f, 18, 4, 4, 0, 3);
    grant_shard(&mut f.world, f.hero);
    grant_scepter(&mut f.world, f.hero);
    f.step(2);

    // Cast Skeleton Walk (slot 5).
    let ms_before = f.world.stats.get(f.hero).unwrap().move_speed;
    f.cast(0, 5, Target::None);
    assert!(f.has_effect(f.hero, Ef::CLINKZ_WIND_WALK));
    f.step(17);
    assert!(!f.world.stats.get(f.hero).unwrap().hides);
    f.step(1);
    assert!(f.world.stats.get(f.hero).unwrap().hides);
    // clinkz_wind_walk move_speed_bonus_pct 45 at rank 3.
    assert_eq!(ms_before, Fixed::from_int(285));
    let walking = f.world.stats.get(f.hero).unwrap().move_speed;
    assert!((walking.to_f32() - 413.25).abs() < 1e-3, "{walking}");

    // Attack breaks Skeleton Walk and spawns L3 (4) Skeleton Archers.
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(20);
    assert!(!f.has_effect(f.hero, Ef::CLINKZ_WIND_WALK));
    let archer_count = f
        .world
        .timed_summons
        .iter()
        .filter(|s| s.owner == f.hero && f.world.is_skeleton_archer(s.entity))
        .count();
    assert_eq!(archer_count, 4);

    // Cast Shard Burning Barrage (slot 3) toward foe.
    let hp_before = f.hp(f.foe);
    let foe_pos = f.pos(f.foe);
    f.cast(0, 3, Target::Pos(foe_pos));
    f.step(70);
    assert!(
        f.hp(f.foe) < hp_before,
        "Burning Barrage should damage foe in cone"
    );

    let end = foe_pos + bota_proto::Vec2::from_ints(0, 300);
    f.cast(
        0,
        4,
        Target::Vector {
            start: foe_pos,
            end,
        },
    );
    f.step(30);
    let archers_after = f
        .world
        .timed_summons
        .iter()
        .filter(|s| s.owner == f.hero && f.world.is_skeleton_archer(s.entity))
        .count();
    assert_eq!(archers_after, 10);
    let last = f
        .world
        .timed_summons
        .iter()
        .rev()
        .find(|summon| summon.owner == f.hero && f.world.is_skeleton_archer(summon.entity))
        .unwrap()
        .entity;
    // clinkz_burning_army range 900: the line's last archer stands 900 from where it was aimed.
    assert_eq!(f.pos(last), foe_pos + bota_proto::Vec2::from_ints(0, 900));

    // ResetHero cleans up all Clinkz runtime state and summons.
    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: bota_proto::Cheat::ResetHero,
        },
    );
    f.step(2);
    assert!(f.world.clinkz.barrages.is_empty());
    assert!(f.world.clinkz.armies.is_empty());
    assert!(f.world.clinkz.death_pact_hp.is_empty());
}

#[test]
fn clinkz_abilities_work_on_non_clinkz_body_in_ability_draft() {
    let mut f = HeroTestFixture::draft(
        HeroId::SVEN,
        [Ab::STRAFE, Ab::SEARING_ARROWS, Ab::DEATH_PACT],
        Ab::SKELETON_WALK,
    );
    for cheat in [
        bota_proto::Cheat::Levels { count: 30 },
        bota_proto::Cheat::MaxAbilities,
        bota_proto::Cheat::ToggleUpgrade { scepter: false },
        bota_proto::Cheat::ToggleUpgrade { scepter: true },
    ] {
        f.draft_order(Order::Cheat { cheat });
    }
    assert_eq!(f.world.carried_level(f.hero, Ab::BURNING_BARRAGE), 1);
    assert_eq!(f.world.carried_level(f.hero, Ab::BURNING_ARMY), 1);

    let as_before = f.world.stats.get(f.hero).unwrap().attack_speed;
    for id in [Ab::SKELETON_WALK, Ab::STRAFE] {
        f.draft_order(Order::Cast {
            slot: bota_proto::AbilitySlot(f.draft_slot(id)),
            target: Target::None,
        });
    }
    assert!(f.has_effect(f.hero, Ef::CLINKZ_STRAFE));
    // clinkz_strafe attack_speed_bonus 240 at rank 4.
    assert_eq!(
        f.world.stats.get(f.hero).unwrap().attack_speed - as_before,
        Fixed::from_int(240)
    );
    f.step(18);
    assert!(f.world.stats.get(f.hero).unwrap().hides);
}

#[test]
fn death_pact_validates_creep_level_and_keeps_partial_health_on_expiry() {
    use bota_proto::{AbilitySlot, RejectReason, SlotId, Vec2};

    let mut f = HeroTestFixture::new(HeroId::CLINKZ, 1000);
    set_clinkz_skills(&mut f, 7, 0, 0, 1, 0);
    let allied = spawn_creep(&mut f.world, Team::Radiant, f.mid + Vec2::from_ints(500, 0));
    let enemy = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(500, 100));
    f.world.level.insert(enemy, crate::game::Level(5));
    f.world.refresh_sight();
    let cast = |target| Order::Cast {
        slot: AbilitySlot(2),
        target: Target::Unit(wire_id(target)),
    };
    for target in [allied, enemy] {
        assert_eq!(
            f.world.validate_order(SlotId(0), None, &cast(target)),
            Err(RejectReason::WrongTargetKind),
        );
    }
    assert!(
        !f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(enemy)))
    );
    f.world.level.insert(enemy, crate::game::Level(4));
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(100);
    let before_max = f.max_hp(f.hero);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(enemy)))
    );
    assert_eq!(f.hp(f.hero), Fixed::from_int(275));
    assert_eq!(f.max_hp(f.hero), before_max + Fixed::from_int(175));

    let mods = f.world.modifiers.get_mut(f.hero).unwrap();
    mods.0
        .iter_mut()
        .find(|modifier| modifier.kind.effect_id() == Ef::CLINKZ_DEATH_PACT)
        .unwrap()
        .ticks_left = Some(1);
    f.world.tick_gear();
    assert_eq!(f.max_hp(f.hero), before_max);
    assert_eq!(f.hp(f.hero), Fixed::from_int(275));
}

#[test]
fn skeleton_walk_expiry_spawns_archers_with_owner_range_and_running_strafe() {
    let mut f = HeroTestFixture::new(HeroId::CLINKZ, 1200);
    set_clinkz_skills(&mut f, 18, 4, 4, 0, 3);
    f.cast(0, 5, Target::None);
    f.step(18);
    f.cast(0, 0, Target::None);
    assert!(f.world.stats.get(f.hero).unwrap().hides);
    f.world
        .modifiers
        .get_mut(f.hero)
        .unwrap()
        .0
        .iter_mut()
        .find(|modifier| modifier.kind.effect_id() == Ef::CLINKZ_WIND_WALK)
        .unwrap()
        .ticks_left = Some(1);
    f.step(1);

    let archers: Vec<_> = f
        .world
        .timed_summons
        .iter()
        .filter(|summon| summon.owner == f.hero && f.world.is_skeleton_archer(summon.entity))
        .collect();
    assert_eq!(archers.len(), 4);
    assert!(!f.has_effect(f.hero, Ef::CLINKZ_WIND_WALK));
    for summon in archers {
        assert!(f.has_effect(summon.entity, Ef::CLINKZ_STRAFE));
        assert_eq!(
            f.world.stats.get(summon.entity).unwrap().attack_range,
            f.world.stats.get(f.hero).unwrap().attack_range,
        );
        assert_eq!(
            f.world.stats.get(summon.entity).unwrap().attack_speed,
            Fixed::from_int(196)
        );
    }
}

#[test]
fn infernal_shred_reduces_armor_only_for_its_source_even_during_break() {
    use super::hero_harness::push_attack_hit;
    use bota_proto::DamageKind;

    let mut f = HeroTestFixture::new(HeroId::CLINKZ, 1000);
    let unrelated = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (0, 150));
    for unit in [f.hero, f.foe, unrelated] {
        f.world.set_order(unit, crate::game::UnitOrder::Stand);
    }
    f.world.apply_ability_mod(
        f.foe,
        Mk::BonusArmor {
            armor: Fixed::from_int(25),
            effect: Ef::POWER_COG,
        },
        Some(f.foe),
        Ab::POWER_COGS,
        None,
    );
    f.world.ensure_stats(f.foe);
    let armor = f.world.stats.get(f.foe).unwrap().armor;
    let damage = 500;
    // What a strike takes of `damage` through `armor`, after the foe's own block of it.
    let strike = |world: &mut World, by, on, armor| {
        let max_hp = world.stats.get(on).unwrap().max_hp;
        world.health.get_mut(on).unwrap().hp = max_hp;
        let own = super::support::next_innate_block(world, on);
        push_attack_hit(world, by, on, damage);
        let taken = (max_hp - world.health.get(on).unwrap().hp).to_int();
        (
            taken,
            bota_core::mitigate(damage - own, DamageKind::Physical, armor, 0),
        )
    };
    let unshredded = bota_core::mitigate(damage, DamageKind::Physical, armor, 0);
    let (taken, expected) = strike(&mut f.world, f.hero, f.foe, armor);
    assert_eq!(taken, expected);
    assert!(f.has_effect(f.foe, Ef::CLINKZ_INFERNAL_SHRED));
    f.world
        .apply_ability_mod(f.hero, Mk::Broken, Some(f.foe), Ab::POWER_COGS, Some(90));
    let (taken, expected) = strike(&mut f.world, unrelated, f.foe, armor);
    assert_eq!(taken, expected, "unshredded for another source");
    let pierced = Fixed {
        raw: (i64::from(armor.raw) * 97 / 100) as i32,
    };
    let shredded = bota_core::mitigate(damage, DamageKind::Physical, pierced, 0);
    assert!(shredded > unshredded);
    for _ in 0..2 {
        let (taken, expected) = strike(&mut f.world, f.hero, f.foe, pierced);
        assert_eq!(taken, expected, "shredded for its source");
    }
}

#[test]
fn burning_barrage_drops_new_waves_at_capacity() {
    use crate::game::MAX_BARRAGE_WAVES;

    let mut f = HeroTestFixture::new(HeroId::CLINKZ, 400);
    f.world.wtf = true;
    grant_shard(&mut f.world, f.hero);
    let target = Target::Pos(f.pos(f.foe));
    for _ in 0..=MAX_BARRAGE_WAVES {
        assert!(f.world.cast_burning_barrage(f.hero, 0, target));
        assert!(f.world.burning_barrage_holds(f.hero, target));
    }
    assert_eq!(f.world.clinkz.waves.len(), MAX_BARRAGE_WAVES);
}

#[test]
fn burning_army_refuses_new_spawn_sequences_at_capacity() {
    use crate::game::MAX_BURNING_ARMIES;

    let mut f = HeroTestFixture::new(HeroId::CLINKZ, 400);
    f.world.wtf = true;
    grant_scepter(&mut f.world, f.hero);
    let target = Target::Pos(f.pos(f.foe));
    for _ in 0..MAX_BURNING_ARMIES {
        assert!(f.world.cast_burning_army(f.hero, 0, target));
    }
    assert!(!f.world.cast_burning_army(f.hero, 0, target));
    assert_eq!(f.world.clinkz.armies.len(), MAX_BURNING_ARMIES);
}

#[test]
fn death_pact_under_ice_blast_only_increases_max_hp() {
    let mut f = HeroTestFixture::new(HeroId::CLINKZ, 600);
    set_clinkz_skills(&mut f, 1, 0, 0, 1, 0);
    let creep = spawn_creep(
        &mut f.world,
        Team::Dire,
        f.mid + bota_proto::Vec2::from_ints(150, 0),
    );
    let max_before = f.max_hp(f.hero);
    let hp_before = Fixed::from_int(250);
    f.world.health.get_mut(f.hero).unwrap().hp = hp_before;
    f.world.apply_ability_mod(
        f.hero,
        Mk::IceBlast {
            dps: 0,
            kill_pct: 12,
            since: 0,
            damage_amp_bp: 10_000,
        },
        Some(f.foe),
        bota_proto::AbilityId::ICE_BLAST,
        Some(300),
    );
    f.cast(0, 2, Target::Unit(wire_id(creep)));
    f.step(12);
    assert!(!f.world.alive(creep));
    assert_eq!(f.max_hp(f.hero) - max_before, Fixed::from_int(175));
    assert_eq!(f.hp(f.hero), hp_before);
}
