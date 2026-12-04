//! Lycan (`npc_dota_hero_lycan`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, Odds, UnitDef, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor,
    ItemId, Order, SlotId, TalentSlot, Target, Team,
};

use crate::game::{Command, Dispel, DispelPower, MAX_LYCAN_WOLVES_PER_OWNER, UnitOrder, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, stats_of,
};

const SUMMON_WOLVES: u8 = 0;
const HOWL: u8 = 1;
const WOLF_BITE: u8 = 3;
const SHAPESHIFT: u8 = 5;

fn lycan_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::LYCAN, enemy_offset)
}

fn bkb_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_black_king_bar")
        .expect("BKB item")
        .id
}

fn grant_talent_slot(fx: &mut HeroTestFixture, slot: u8) {
    let book = fx.world.abilities.get_mut(fx.hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    fx.world.refresh_stats();
}

fn try_cast(fx: &mut HeroTestFixture, ability: u8, target: Target) -> bool {
    fx.world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: None,
        order: Order::Cast {
            slot: AbilitySlot(ability),
            target,
        },
        queue: false,
        seq: 0,
    }]);
    fx.world.refused.is_empty()
}

fn set_hp(fx: &mut HeroTestFixture, entity: crate::engine::Entity, hp: i32) {
    if let Some(h) = fx.world.health.get_mut(entity) {
        h.hp = Fixed::from_int(hp);
    }
}

fn set_daytime(fx: &mut HeroTestFixture) {
    fx.world.clock_shift.day = 2 * 60 * rules::TICKS_PER_SECOND;
    fx.world.refresh_stats();
    assert!(!fx.world.time_of_day().night, "precondition: daytime");
}

fn set_nighttime(fx: &mut HeroTestFixture) {
    fx.world.clock_shift.day = 0;
    fx.world.refresh_stats();
    assert!(fx.world.time_of_day().night, "precondition: nighttime");
}

fn first_hit_by_order(fx: &mut HeroTestFixture, seat: u8) -> Vec<EventKind> {
    let events = fx.world.advance_trusted(&[Command {
        slot: SlotId(seat),
        unit: None,
        queue: false,
        seq: 0,
        order: Order::Attack {
            target: Target::Unit(wire_id(fx.foe)),
        },
    }]);
    let attacker = fx.world.seats[usize::from(seat)].unit.unwrap();
    let mut events = events;
    for _ in 0..90 {
        if events.iter().any(|event| {
            matches!(event.kind(), EventKind::Damaged {
            source: Some(by), inflictor: None, ..
        } if by == wire_id(attacker))
        }) {
            fx.world.set_order(attacker, UnitOrder::Stand);
            return events.iter().map(crate::game::Event::kind).collect();
        }
        events = fx.world.advance_trusted(&[]);
    }
    panic!("attack did not land")
}

static UNARMORED_HERO: UnitDef = UnitDef {
    attributes: bota_proto::Attributes::ZERO,
    primary: None,
    armor: 0,
    kind: bota_proto::UnitKind::Hero,
    max_hp: 10_000,
    ..bota_core::HERO
};

#[test]
fn lycan_pack_hunter_order_exact_damage_heal_duration_and_basic_dispel() {
    let mut fx = lycan_fixture(120);
    let st = stats_of(&fx.world, fx.hero);
    assert_eq!(st.move_speed, Fixed::from_int(305));
    assert_eq!(st.damage, 52);
    fx.world
        .def
        .insert(fx.foe, crate::game::Def(&UNARMORED_HERO));
    fx.world.set_order(fx.foe, UnitOrder::Stand);
    let hero = fx.hero;
    set_hp(&mut fx, hero, 300);
    let inflictor = Some(Inflictor::Ability(AbilityId::PACK_HUNTER));
    for _ in 0..2 {
        let events = first_hit_by_order(&mut fx, 0);
        let damage = |inflictor| {
            events
                .iter()
                .find_map(|event| match event {
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: from,
                        kind: DamageKind::Physical,
                        ..
                    } if *target == wire_id(fx.foe) && *from == inflictor => Some(*amount),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(
            damage(inflictor),
            bota_core::Damage::whole(damage(None)).percent(5).ceil(),
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(*event, EventKind::Healed {
            target, amount, inflictor: from, ..
        } if target == wire_id(hero) && from == inflictor && amount == damage(None) * 3 / 100))
        );
        let marks: Vec<_> = fx
            .world
            .modifiers
            .get(fx.foe)
            .unwrap()
            .active()
            .filter(|held| held.inflictor == inflictor)
            .collect();
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].ticks_total, Some(180));
        assert_eq!(
            fx.world.ability_cooldown(hero, AbilityId::PACK_HUNTER, 1),
            0
        );
    }
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(!fx.has_effect(fx.foe, EffectId::PACK_HUNTER_MARKED));
    super::support::put_from(&mut fx.world, hero, ModifierKind::Broken, fx.foe, 90);
    first_hit_by_order(&mut fx, 0);
    assert!(!fx.has_effect(fx.foe, EffectId::PACK_HUNTER_MARKED));
}

#[test]
fn lycan_summon_wolves_replacement_hightail_invisibility_and_talents() {
    let mut fx = lycan_fixture(300);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 0, 0, 1, 0]);
    fx.cast(0, SUMMON_WOLVES, Target::None);
    fx.step(15);

    let wolves: Vec<_> = fx
        .world
        .timed_summons
        .0
        .iter()
        .filter(|s| s.owner == fx.hero && s.ability == AbilityId::SUMMON_WOLVES)
        .map(|s| s.entity)
        .collect();
    assert_eq!(wolves.len(), 2, "base Summon Wolves spawns 2 wolves");
    let w0_st = stats_of(&fx.world, wolves[0]);
    assert_eq!(w0_st.max_hp, Fixed::from_int(475));
    assert_eq!(w0_st.damage, 52);
    assert_eq!(w0_st.attack_range, Fixed::from_int(90));
    assert_eq!(w0_st.magic_resist_bp, 6000);
    assert_eq!(
        fx.world
            .carried_level(wolves[0], AbilityId::LYCAN_WOLF_CRIPPLE),
        1
    );
    assert!(
        fx.has_effect(wolves[0], EffectId::LYCAN_WOLF_INVIS),
        "Level 4 wolves start invisible"
    );

    fx.world.set_order(fx.foe, UnitOrder::Stand);
    fx.world.break_lycan_wolf_invisibility(wolves[0]);
    fx.world.set_order(wolves[0], UnitOrder::Stand);
    fx.step(59);
    assert!(!fx.has_effect(wolves[0], EffectId::LYCAN_WOLF_INVIS));
    fx.step(1);
    assert!(fx.has_effect(wolves[0], EffectId::LYCAN_WOLF_INVIS));

    grant_shard(&mut fx.world, fx.hero);
    grant_talent_slot(&mut fx, 0);
    grant_talent_slot(&mut fx, 3);
    grant_talent_slot(&mut fx, 6);
    fx.world.cheats = true;
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    fx.cast(0, SUMMON_WOLVES, Target::None);
    fx.step(15);

    let wolves2: Vec<_> = fx
        .world
        .timed_summons
        .0
        .iter()
        .filter(|s| s.owner == fx.hero && s.ability == AbilityId::SUMMON_WOLVES)
        .map(|s| s.entity)
        .collect();
    assert_eq!(
        wolves2.len(),
        3,
        "Shard spawns 3 wolves and replaces previous"
    );
    assert!(wolves.iter().all(|&wolf| !fx.world.entities.contains(wolf)));
    let w2_st = stats_of(&fx.world, wolves2[0]);
    assert_eq!(w2_st.max_hp, Fixed::from_int(475 + 375));
    assert_eq!(w2_st.damage, 52 + 14);
    assert_eq!(w2_st.attack_time, 675);
    assert_eq!(stats_of(&fx.world, fx.hero).attack_time, 1700);
    assert!(!w2_st.phased);
    let wolf = wolves2[0];
    fx.world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: Some(wire_id(wolf)),
        queue: false,
        seq: 0,
        order: Order::Cast {
            slot: AbilitySlot(2),
            target: Target::None,
        },
    }]);
    assert!(fx.world.refused.is_empty(), "{:?}", fx.world.refused);
    fx.step(2);
    let hightail = stats_of(&fx.world, wolf);
    assert!(hightail.phased);
    assert_eq!(hightail.evasion, Odds::ALWAYS);
    assert_eq!(hightail.move_speed, Fixed::from_int(550));
    assert_eq!(
        hightail.attack_speed,
        w2_st.attack_speed + Fixed::from_int(20)
    );
    assert!(fx.has_modifier(wolf, |held| held.kind.effect_id()
        == EffectId::LYCAN_WOLF_HIGHTAIL
        && held.ticks_total == Some(180)));
    fx.step(180);
    assert!(!fx.has_effect(wolf, EffectId::LYCAN_WOLF_HIGHTAIL));
}

#[test]
fn lycan_howl_day_radius_vs_night_global_bkb_dormant_and_talents() {
    let mut fx = lycan_fixture(3000);
    fx.set_level_and_skills(fx.hero, 10, [0, 1, 0, 0, 1, 0]);
    set_daytime(&mut fx);

    fx.cast(0, HOWL, Target::None);
    fx.step(15);
    assert!(!fx.has_effect(fx.foe, EffectId::HOWL));

    fx.world.cheats = true;
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    set_nighttime(&mut fx);
    let armor_before = stats_of(&fx.world, fx.foe).armor;
    fx.cast(0, HOWL, Target::None);
    fx.step(15);
    assert!(fx.has_effect(fx.foe, EffectId::HOWL));
    assert_eq!(
        armor_before - stats_of(&fx.world, fx.foe).armor,
        Fixed::from_int(4)
    );

    grant_talent_slot(&mut fx, 1);
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    fx.cast(0, HOWL, Target::None);
    fx.step(15);
    assert_eq!(
        armor_before - stats_of(&fx.world, fx.foe).armor,
        Fixed::from_int(7)
    );

    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.use_item(1, 0, Target::None);
    fx.step(2);
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    fx.cast(0, HOWL, Target::None);
    fx.step(15);
    assert!(fx.has_effect(fx.foe, EffectId::HOWL));
    assert_eq!(stats_of(&fx.world, fx.foe).armor, armor_before);
}

#[test]
fn lycan_feral_impulse_aura_on_lycan_and_wolves_and_break() {
    let mut fx = lycan_fixture(300);
    fx.set_level_and_skills(fx.hero, 10, [1, 0, 0, 0, 1, 0]);
    let before = stats_of(&fx.world, fx.hero);

    fx.set_level_and_skills(fx.hero, 10, [1, 0, 1, 0, 1, 0]);
    fx.cast(0, SUMMON_WOLVES, Target::None);
    fx.step(15);
    let wolf = fx
        .world
        .timed_summons
        .0
        .iter()
        .find(|s| s.owner == fx.hero && s.ability == AbilityId::SUMMON_WOLVES)
        .expect("wolf spawned")
        .entity;

    assert!(fx.has_effect(fx.hero, EffectId::FERAL_IMPULSE));
    assert!(fx.has_effect(wolf, EffectId::FERAL_IMPULSE));
    // Rank 1: +10% of base damage and +2 health regeneration a second.
    let after = stats_of(&fx.world, fx.hero);
    assert_eq!(
        after.damage - before.damage,
        before.base_attack_damage * 10 / 100
    );
    assert!(
        (after.hp_regen - before.hp_regen - Fixed::from_ratio(2, 30))
            .raw
            .abs()
            <= 1
    );

    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 60);
    fx.step(20);
    assert!(!fx.has_effect(fx.hero, EffectId::FERAL_IMPULSE));
}

#[test]
fn lycan_shapeshift_speed_unslowable_hp_night_vision_crit_and_talents() {
    let mut fx = lycan_fixture(120);
    fx.set_level_and_skills(fx.hero, 20, [1, 0, 0, 0, 1, 1]);
    set_nighttime(&mut fx);

    fx.cast(0, SUMMON_WOLVES, Target::None);
    fx.step(15);
    let wolf = fx
        .world
        .timed_summons
        .0
        .iter()
        .find(|s| s.owner == fx.hero && s.ability == AbilityId::SUMMON_WOLVES)
        .expect("wolf")
        .entity;

    let hp_before = stats_of(&fx.world, fx.hero).max_hp;
    let vision_before = stats_of(&fx.world, fx.hero).vision;

    fx.cast(0, SHAPESHIFT, Target::None);
    for _ in 0..5 {
        if fx.has_effect(fx.hero, EffectId::SHAPESHIFT_TRANSFORM) {
            break;
        }
        fx.step(1);
    }
    assert!(fx.has_effect(fx.hero, EffectId::SHAPESHIFT_TRANSFORM));
    fx.step(32);
    assert!(!fx.has_effect(fx.hero, EffectId::SHAPESHIFT));
    fx.step(1);
    assert!(fx.has_effect(fx.hero, EffectId::SHAPESHIFT));
    assert!(fx.has_effect(wolf, EffectId::SHAPESHIFT_SPEED));

    super::support::put_from(
        &mut fx.world,
        fx.hero,
        ModifierKind::Slowed { pct: 50 },
        fx.foe,
        60,
    );
    fx.step(2);
    let st = stats_of(&fx.world, fx.hero);
    assert_eq!(st.move_speed, Fixed::from_int(550));
    assert_eq!(st.max_hp - hp_before, Fixed::from_int(225));
    assert_eq!(st.vision - vision_before, Fixed::from_int(1000));
    assert_eq!(stats_of(&fx.world, wolf).move_speed, Fixed::from_int(550));

    fx.world.set_order(fx.foe, UnitOrder::Stand);
    let mut critical = false;
    for _ in 0..12 {
        critical |= first_hit_by_order(&mut fx, 0).iter().any(|event| {
            matches!(*event, EventKind::Damaged { critical: true, source: Some(by), .. }
                if by == wire_id(fx.hero))
        });
        if critical {
            break;
        }
    }
    assert!(critical, "Shapeshift must produce a critical attack");
    let cd_before = fx.world.ability_cooldown(fx.hero, AbilityId::SHAPESHIFT, 1);
    grant_talent_slot(&mut fx, 2);
    let cd_after = fx.world.ability_cooldown(fx.hero, AbilityId::SHAPESHIFT, 1);
    assert_eq!(cd_before - cd_after, 15 * rules::TICKS_PER_SECOND);
}

#[test]
fn lycan_wolf_bite_turns_ally_into_a_pack_hunter_and_reset_ends_it() {
    let mut fx = lycan_fixture(200);
    fx.set_level_and_skills(fx.hero, 12, [0, 0, 0, 0, 1, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(2);

    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SNIPER, (150, 0));
    fx.world.fill_pools(ally);

    let (hero, foe) = (fx.hero, fx.foe);
    let _ = try_cast(&mut fx, WOLF_BITE, Target::Unit(wire_id(foe)));
    fx.step(15);
    assert!(!fx.has_effect(foe, EffectId::WOLF_BITE));
    let _ = try_cast(&mut fx, WOLF_BITE, Target::Unit(wire_id(hero)));
    fx.step(15);
    assert!(!fx.has_effect(hero, EffectId::WOLF_BITE));

    let ally_hp_before = stats_of(&fx.world, ally).max_hp;
    fx.cast(0, WOLF_BITE, Target::Unit(wire_id(ally)));
    fx.step(15);
    assert!(fx.has_effect(ally, EffectId::WOLF_BITE));
    let ally_st = stats_of(&fx.world, ally);
    assert_eq!(ally_st.move_speed, Fixed::from_int(550));
    assert_eq!(ally_st.attack_range, Fixed::from_int(150));
    assert!(ally_st.projectile_speed.is_none());
    assert_eq!(ally_st.max_hp - ally_hp_before, Fixed::from_int(225));

    let hero = fx.hero;
    set_hp(&mut fx, hero, 400);
    set_hp(&mut fx, ally, 300);
    let lycan_hp0 = fx.hp(fx.hero);
    let ally_hp0 = fx.hp(ally);
    push_attack_hit(&mut fx.world, ally, fx.foe, 200);
    fx.step(2);
    assert!(fx.hp(fx.hero) - lycan_hp0 < Fixed::from_int(1));
    assert!(fx.hp(ally) > ally_hp0);
    assert!(fx.has_modifier(fx.foe, |held| held.source == Some(ally)
        && held.kind.effect_id() == EffectId::PACK_HUNTER_MARKED));

    fx.world.cheats = true;
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    fx.step(2);
    assert!(!fx.has_effect(ally, EffectId::WOLF_BITE));
}

#[test]
fn lycan_timed_wolf_cap_evicts_oldest_independently_of_replacement() {
    let mut fx = lycan_fixture(500);
    let mut wolves = Vec::new();
    for _ in 0..=MAX_LYCAN_WOLVES_PER_OWNER {
        wolves.push(fx.world.spawn_timed_summon(
            fx.hero,
            AbilityId::SUMMON_WOLVES,
            &bota_core::heroes::LYCAN_WOLF_UNITS[0],
            fx.mid,
            1500,
            None,
            MAX_LYCAN_WOLVES_PER_OWNER,
        ));
    }
    assert!(!fx.world.entities.contains(wolves[0]));
    assert!(
        wolves[1..]
            .iter()
            .all(|&wolf| fx.world.entities.contains(wolf))
    );
    assert!(fx.world.despawn(fx.hero));
    assert!(wolves.iter().all(|&wolf| !fx.world.entities.contains(wolf)));
}

#[test]
fn lycan_dominated_creep_marks_in_range_and_uses_existing_marks_outside_it() {
    let mut fx = lycan_fixture(260);
    fx.set_level_and_skills(fx.hero, 12, [0, 0, 1, 0, 1, 1]);
    let creep_at = fx.mid + bota_proto::Vec2::from_ints(160, 120);
    let creep = super::hero_harness::spawn_creep(&mut fx.world, Team::Neutral, creep_at);
    let helm = bota_core::ITEMS
        .iter()
        .find(|item| item.key == "item_helm_of_the_dominator")
        .unwrap()
        .id;
    give_item(&mut fx.world, fx.hero, SlotId(0), helm);
    fx.use_item_on(0, 0, creep);
    fx.step(4);
    assert!(fx.has_effect(creep, EffectId::FERAL_IMPULSE));
    fx.cast(0, SHAPESHIFT, Target::None);
    fx.step(35);
    assert!(fx.has_effect(creep, EffectId::SHAPESHIFT_SPEED));

    let marks = |fx: &HeroTestFixture| {
        fx.world
            .modifiers
            .get(fx.foe)
            .unwrap()
            .active()
            .filter(|held| held.kind.effect_id() == EffectId::PACK_HUNTER_MARKED)
            .count()
    };
    fx.world.set_order(creep, UnitOrder::Stand);
    fx.world.set_order(fx.hero, UnitOrder::Stand);
    fx.world.set_order(fx.foe, UnitOrder::Stand);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 100);
    let distant = fx.pos(fx.hero) + bota_proto::Vec2::from_ints(1201, 0);
    fx.world.transform.get_mut(creep).unwrap().pos = distant;
    let before = fx.hp(creep);
    fx.world.health.get_mut(creep).unwrap().hp = before - Fixed::from_int(200);
    let hurt = fx.hp(creep);
    push_attack_hit(&mut fx.world, creep, fx.foe, 100);
    assert_eq!(marks(&fx), 1);
    assert!(fx.hp(creep) > hurt + Fixed::from_int(4));

    let near = fx.pos(fx.hero) + bota_proto::Vec2::from_ints(1200, 0);
    fx.world.transform.get_mut(creep).unwrap().pos = near;
    push_attack_hit(&mut fx.world, creep, fx.foe, 100);
    assert_eq!(marks(&fx), 2);
    push_attack_hit(&mut fx.world, creep, fx.foe, 100);
    assert_eq!(marks(&fx), 2);
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.use_item(1, 0, Target::None);
    assert_eq!(marks(&fx), 0, "BKB's basic dispel removes both marks");
    push_attack_hit(&mut fx.world, creep, fx.foe, 100);
    assert_eq!(marks(&fx), 1, "new marks attach during immunity");
}
