//! Beastmaster (`npc_dota_hero_beastmaster`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use crate::game::{Command, Dispel, DispelPower, Entity, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, stats_of,
};

const WILD_AXES: u8 = 0;
const SUMMON_RAZORBACK: u8 = 1;
const SUMMON_RAPTOR: u8 = 2;
const SUMMON_THUNDERHIDE: u8 = 3;
const PRIMAL_ROAR: u8 = 4;

fn bm_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::BEASTMASTER, enemy_offset)
}

fn bkb_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_black_king_bar")
        .expect("BKB item")
        .id
}

fn lotus_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_lotus_orb")
        .expect("Lotus Orb item")
        .id
}

#[test]
fn beastmaster_l1_stats_inner_beast_aura_scaling_break_and_talents() {
    let mut fx = bm_fixture(300);
    fx.step(5);

    let s = stats_of(&fx.world, fx.hero);
    assert_eq!(s.move_speed, Fixed::from_int(305));
    assert_eq!(s.attack_range, Fixed::from_int(150));
    assert!(
        fx.has_effect(fx.hero, EffectId::INNER_BEAST),
        "Beastmaster should receive Inner Beast innate aura"
    );
    let as_l1 = s.attack_speed;
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::LION, (125, 40));
    fx.step(2);
    assert!(!fx.has_effect(ally, EffectId::INNER_BEAST));

    // Level up to 10: Inner Beast scales +3 AS per hero level.
    fx.set_level_and_skills(fx.hero, 10, [1, 1, 1, 0, 1, 1]);
    fx.step(5);
    let as_l10 = stats_of(&fx.world, fx.hero).attack_speed;
    // Nine levels: Inner Beast hero_levelup +3 each (27) and 2.3 agility each at 1 AS (20.7).
    assert!(
        (as_l10 - as_l1 - Fixed::from_ratio(477, 10)).abs().raw < 64,
        "Inner Beast AS should scale with level: l1={as_l1}, l10={as_l10}"
    );

    // Break suppresses Inner Beast aura refresh.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    fx.step(20);
    assert!(
        !fx.has_effect(fx.hero, EffectId::INNER_BEAST),
        "Break should suppress Inner Beast aura"
    );
    fx.world
        .dispel(fx.hero, Dispel::Debuffs, DispelPower::Strong);

    // L15R (+15 MS) and L20L (+300 HP) talents apply to Beastmaster.
    fx.set_level_and_skills(fx.hero, 25, [4, 4, 4, 0, 3, 1]);
    let ms_before = stats_of(&fx.world, fx.hero).move_speed;
    let hp_before = stats_of(&fx.world, fx.hero).max_hp;
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(3),
        },
    ); // L15R: +15 MS
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(4),
        },
    ); // L20L: +300 HP
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).move_speed,
        ms_before + Fixed::from_int(15)
    );
    assert_eq!(
        stats_of(&fx.world, fx.hero).max_hp,
        hp_before + Fixed::from_int(300)
    );
}

#[test]
fn beastmaster_wild_axes_boomerang_trees_amp_shard_bkb_and_l25_cd() {
    let mut fx = bm_fixture(450);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 0, 0, 0, 1]);
    fx.set_level_and_skills(fx.foe, 25, [0, 0, 0, 0]);
    fx.world.fill_pools(fx.foe);

    // Plant a tree along the axe path and verify Wild Axes fells it.
    let bm_pos = fx.pos(fx.hero);
    let foe_pos = fx.pos(fx.foe);
    let mid = Vec2 {
        x: Fixed {
            raw: (bm_pos.x.raw + foe_pos.x.raw) / 2,
        },
        y: bm_pos.y,
    };
    fx.world.trees.plant(mid, fx.world.tick + 1000);
    let trees_before = fx.world.trees.planted().len();

    let hp_before = fx.hp(fx.foe);
    fx.cast(0, WILD_AXES, Target::Pos(foe_pos));
    fx.step(60);

    // Kept weak: the two axes' hits interact with the stacking Wild Axes amp debuff
    // (damage_amp per stack), whose order of application is not fixed by the KV.
    assert!(
        fx.hp(fx.foe) < hp_before,
        "Wild Axes should damage enemy hero"
    );
    assert!(
        fx.world.trees.planted().len() < trees_before,
        "Wild Axes should fell trees along flight path"
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::WILD_AXES_AMP),
        "Wild Axes should apply WILD_AXES_AMP debuff"
    );

    // L10L (+1.5% amp) + Shard applies WILD_AXES_AMP on attack.
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
    );
    grant_shard(&mut fx.world, fx.hero);
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(!fx.has_effect(fx.foe, EffectId::WILD_AXES_AMP));
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 50);
    fx.step(2);
    assert!(
        fx.has_effect(fx.foe, EffectId::WILD_AXES_AMP),
        "Shard Wild Axes should apply amp stack on attack"
    );

    // L25R (-8s Wild Axes cooldown -> 0s cooldown).
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(7),
        },
    );
    fx.world.refresh_cooldowns(fx.hero, false);
    fx.cast(0, WILD_AXES, Target::Pos(foe_pos));
    fx.step(15);
    let cd = fx.world.abilities.get(fx.hero).expect("book").slots[usize::from(WILD_AXES)].cooldown;
    assert_eq!(cd, 0, "L25R talent should reduce Wild Axes cooldown to 0");
    assert!(
        !fx.world
            .begin_ability(fx.hero, AbilitySlot(WILD_AXES), Target::Pos(foe_pos))
    );
    assert_eq!(fx.world.beastmaster.axes.len(), 2);

    // 7.42 BKB: Magical Wild Axes damage still hits BKB'd foe.
    fx.set_level_and_skills(fx.foe, 15, [0, 0, 0, 0]);
    fx.world.fill_pools(fx.foe);
    fx.step(40);
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.use_item(1, 0, Target::None);
    fx.step(2);
    assert!(fx.world.is_debuff_immune(fx.foe));
    let bkb_hp_before = fx.hp(fx.foe);
    fx.cast(0, WILD_AXES, Target::Pos(fx.pos(fx.foe)));
    fx.step(60);
    assert!(
        fx.hp(fx.foe) < bkb_hp_before,
        "7.42 BKB: Magical Wild Axes damage should hit BKB'd enemy"
    );
}

#[test]
fn beastmaster_summon_razorback_boar_poison_and_cap() {
    let mut fx = bm_fixture(250);
    fx.set_level_and_skills(fx.hero, 10, [0, 4, 0, 0, 0, 1]);
    let ms_before = stats_of(&fx.world, fx.foe).move_speed;

    // Cast 3 times with Refresh: cap is MAX_RAZORBACKS_PER_OWNER = 2.
    for _ in 0..3 {
        fx.world.refresh_cooldowns(fx.hero, false);
        fx.cast(0, SUMMON_RAZORBACK, Target::None);
        fx.step(15);
    }
    let boars: Vec<_> = fx
        .world
        .timed_summons
        .0
        .iter()
        .filter(|s| s.owner == fx.hero && s.ability == AbilityId::SUMMON_RAZORBACK)
        .map(|s| s.entity)
        .collect();
    assert_eq!(boars.len(), 2, "Razorback count must be capped at 2");

    // Boar attack applies BOAR_POISON slow.
    let boar = boars[0];
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    push_attack_hit(&mut fx.world, boar, fx.foe, 24);
    fx.step(2);
    assert!(fx.has_effect(fx.foe, EffectId::BOAR_POISON));
    // KV boar_poison movement_speed at Razorback level 4 = -34 (%) of Pudge's 280 = 184.8.
    assert_eq!(ms_before, Fixed::from_int(280));
    assert!(
        (stats_of(&fx.world, fx.foe).move_speed - Fixed::from_ratio(924, 5))
            .abs()
            .raw
            < 8
    );
}

#[test]
fn beastmaster_summon_raptor_dives_roots_and_cap() {
    let mut fx = bm_fixture(300);
    fx.set_level_and_skills(fx.hero, 10, [0, 0, 4, 0, 0, 1]);

    let hp_before = fx.hp(fx.foe);
    fx.cast(0, SUMMON_RAPTOR, Target::None);
    fx.step(11);
    assert_eq!(fx.world.beastmaster.raptors.len(), 1);
    fx.step(29);

    let raptors = fx
        .world
        .timed_summons
        .0
        .iter()
        .filter(|s| s.owner == fx.hero && s.ability == AbilityId::SUMMON_RAPTOR)
        .count();
    assert_eq!(raptors, 2, "Summon Raptor should spawn 2 Raptors");
    // Kept weak: dive_damage 190 Magical per dive, but how many dives land and whether the
    // hero's or raptors' attacks mix into the foe's damage is not fixed by the KV.
    assert!(
        fx.hp(fx.foe) < hp_before,
        "Raptors should dive-bomb nearby enemy"
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::RAPTOR_ROOT),
        "Raptor dive should root enemy"
    );

    // Cap enforcement at MAX_RAPTORS_PER_OWNER = 4.
    for _ in 0..3 {
        fx.world.refresh_cooldowns(fx.hero, false);
        fx.cast(0, SUMMON_RAPTOR, Target::None);
        fx.step(15);
    }
    let raptor_count = fx
        .world
        .timed_summons
        .0
        .iter()
        .filter(|s| s.owner == fx.hero && s.ability == AbilityId::SUMMON_RAPTOR)
        .count();
    assert_eq!(raptor_count, 4, "Raptors must be capped at 4 per owner");
}

fn thunderhide(fx: &HeroTestFixture) -> Entity {
    let mut hides = fx.world.timed_summons.0.iter().filter(|summon| {
        summon.owner == fx.hero && summon.ability == AbilityId::SUMMON_THUNDERHIDE
    });
    let hide = hides.next().expect("summoned Thunderhide").entity;
    assert!(hides.next().is_none());
    hide
}

fn assert_thunderhide_slot(fx: &HeroTestFixture) {
    let view = fx.world.view_full();
    let hero = view
        .units
        .iter()
        .find(|unit| unit.id == wire_id(fx.hero))
        .unwrap();
    assert_eq!(
        hero.abilities
            .iter()
            .map(|ability| ability.id)
            .collect::<Vec<_>>(),
        [
            AbilityId::WILD_AXES,
            AbilityId::SUMMON_RAZORBACK,
            AbilityId::SUMMON_RAPTOR,
            AbilityId::SUMMON_THUNDERHIDE,
            AbilityId::PRIMAL_ROAR,
        ]
    );
}

fn assert_thunderhide_drum(fx: &mut HeroTestFixture, hide: Entity) {
    let max_hp = stats_of(&fx.world, fx.hero).max_hp;
    let damage = stats_of(&fx.world, fx.hero).damage;
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    push_attack_hit(&mut fx.world, hide, fx.foe, 10);
    fx.step(1);
    assert_eq!(
        stats_of(&fx.world, fx.hero).max_hp.raw,
        (i64::from(max_hp.raw) * 102 / 100) as i32
    );
    assert_eq!(
        stats_of(&fx.world, fx.hero).damage,
        damage + damage * 2 / 100
    );
    fx.step(bota_core::rules::TICKS_PER_SECOND);
    let held = fx
        .world
        .modifiers
        .get(fx.hero)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == EffectId::THUNDERHIDE_DRUM)
        .unwrap();
    assert_eq!(held.kind.stacks(), Some(1));
}

fn assert_thunderhide_slam(fx: &mut HeroTestFixture, hide: Entity) {
    fx.step(150);
    assert!(!fx.has_effect(fx.foe, EffectId::THUNDERHIDE_SLAM));
    let slam = Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    };
    assert_eq!(
        fx.world
            .validate_order(SlotId(0), Some(wire_id(hide)), &slam),
        Ok(())
    );
    fx.world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: Some(wire_id(hide)),
        order: slam,
        queue: false,
        seq: 0,
    }]);
    // Thunderhide Slam deals 175 Magical per pulse through level-30 Pudge’s
    // 33.525% resistance. Three pulses land at 0.3 s intervals.
    let foe = fx.foe;
    for ticks in [10, 9, 9] {
        assert_eq!(
            fx.step_hits_of(
                ticks,
                foe,
                bota_proto::Inflictor::Ability(bota_core::NeutralAbility::Slam.id())
            ),
            [117]
        );
    }
    // Kept weak: the creep hero's mana regeneration is not in the data.
    assert!(fx.world.mana.get(hide).unwrap().mana.to_int() < 355);
    let slow = fx
        .world
        .modifiers
        .get(fx.foe)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == EffectId::THUNDERHIDE_SLAM)
        .unwrap();
    assert_eq!(slow.ticks_total, Some(60));
}

#[test]
fn beastmaster_scepter_thunderhide_order_pulses_drum_and_resummon_lock() {
    let mut fx = bm_fixture(170);
    fx.set_level_and_skills(fx.hero, 10, [0, 0, 0, 0, 0, 1]);
    fx.set_level_and_skills(fx.foe, 30, [0, 0, 0, 0]);
    fx.world.fill_pools(fx.foe);
    grant_scepter(&mut fx.world, fx.hero);
    assert_thunderhide_slot(&fx);
    fx.cast(0, SUMMON_THUNDERHIDE, Target::None);
    fx.step(12);
    let hide = thunderhide(&fx);
    for unit in [fx.hero, fx.foe, hide] {
        fx.world.set_order(unit, crate::game::UnitOrder::Stand);
        fx.world.cancel_action(unit);
    }
    assert_eq!(
        fx.world.kind.get(hide),
        Some(&bota_proto::UnitKind::CreepNeutral)
    );
    assert!(fx.world.def.get(hide).unwrap().0.ancient);
    assert_eq!(stats_of(&fx.world, hide).max_hp.to_int(), 2100);
    assert_eq!(stats_of(&fx.world, hide).max_mana.to_int(), 400);
    assert_eq!(stats_of(&fx.world, hide).magic_resist_bp, 3000);
    assert!(fx.world.ability_in(hide, AbilitySlot(0)) == bota_core::NeutralAbility::Slam.id());

    assert_thunderhide_drum(&mut fx, hide);
    assert_thunderhide_slam(&mut fx, hide);

    push_attack_hit(&mut fx.world, fx.foe, hide, 10);
    fx.world.refresh_cooldowns(fx.hero, false);
    assert!(
        !fx.world
            .begin_ability(fx.hero, AbilitySlot(SUMMON_THUNDERHIDE), Target::None)
    );
    fx.step(90);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SUMMON_THUNDERHIDE), Target::None)
    );
    assert_ne!(thunderhide(&fx), hide);
}

#[test]
fn beastmaster_primal_roar_bkb_pierce_knockback_haste_lotus_and_reset() {
    let mut fx = bm_fixture(450);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 0, 0, 3, 1]);

    // Spawn a secondary enemy directly between Beastmaster and primary target.
    let secondary = fx.spawn_seated(2, Team::Dire, HeroId::LION, (225, 20));

    // Activate BKB on primary target: Primal Roar must STILL stun and damage through BKB.
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.use_item(1, 0, Target::None);
    fx.step(2);
    assert!(fx.world.is_debuff_immune(fx.foe));

    let banished = fx.spawn_seated(4, Team::Dire, HeroId::LION, (260, 90));
    super::support::put_from(
        &mut fx.world,
        banished,
        ModifierKind::MantaPhase,
        fx.foe,
        60,
    );
    fx.world.ensure_stats(banished);
    assert!(fx.world.is_out_of_world(banished));
    let banished_pos = fx.pos(banished);
    let banished_hp = fx.hp(banished);

    let sec_pos_before = fx.pos(secondary);
    let immune = fx.spawn_seated(3, Team::Dire, HeroId::LION, (250, -50));
    give_item(&mut fx.world, immune, SlotId(3), bkb_id());
    fx.use_item(3, 0, Target::None);
    fx.step(2);
    assert!(fx.world.is_debuff_immune(immune));
    let immune_pos = fx.pos(immune);
    let immune_hp = fx.hp(immune);
    fx.cast(0, PRIMAL_ROAR, Target::Unit(wire_id(fx.foe)));
    let events: Vec<_> = (0..20).flat_map(|_| fx.world.step()).collect();

    assert!(
        fx.has_effect(fx.foe, EffectId::STUNNED),
        "Primal Roar must stun through BKB"
    );
    // Rank-three Primal Roar deals 300 Magical. Pudge resists 27%, then Avatar
    // another 60%; the unprotected Lion resists 27.375%.
    let roar = Some(bota_proto::Inflictor::Ability(AbilityId::PRIMAL_ROAR));
    assert_eq!(
        super::hero_harness::damage_from(&events, fx.hero, fx.foe, roar),
        Some(88)
    );
    assert_eq!(
        super::hero_harness::damage_from(&events, fx.hero, secondary, roar),
        Some(218)
    );
    assert!(
        fx.has_effect(secondary, EffectId::PRIMAL_ROAR_SLOW),
        "Primal Roar should slow secondary enemy in path"
    );
    assert!(
        fx.pos(secondary).distance_squared(sec_pos_before) > 0,
        "Primal Roar should knock aside secondary enemy"
    );
    assert!(
        fx.has_effect(fx.hero, EffectId::PRIMAL_ROAR_SPEED),
        "Primal Roar should haste Beastmaster"
    );

    assert!(fx.world.controlled(fx.foe, bota_core::Control::Stun));
    assert_eq!(fx.pos(banished), banished_pos);
    assert_eq!(fx.hp(banished), banished_hp);
    assert!(!fx.has_effect(banished, EffectId::PRIMAL_ROAR_SLOW));
    assert!(!fx.world.push.contains(banished));
    assert!(
        fx.pos(immune).distance_squared(immune_pos) > 0,
        "Primal Roar shove pierces debuff immunity"
    );
    assert!(fx.world.push.contains(immune));
    assert!(fx.hp(immune) < immune_hp);
    let slow = fx
        .world
        .modifiers
        .get(immune)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == EffectId::PRIMAL_ROAR_SLOW)
        .unwrap();
    assert!(crate::game::modifier_suppressed_by_immunity(slow, true));
    assert!(fx.world.push.contains(secondary));

    // Single Lotus Orb reflection: casting Primal Roar onto a Lotus-buffed enemy reflects once.
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    fx.world.refresh_cooldowns(fx.hero, false);
    give_item(&mut fx.world, fx.foe, SlotId(1), lotus_id());
    fx.use_item_on(1, 1, fx.foe);
    fx.step(2);
    fx.cast(0, PRIMAL_ROAR, Target::Unit(wire_id(fx.foe)));
    let events: Vec<_> = (0..20).flat_map(|_| fx.world.step()).collect();
    assert!(
        fx.has_effect(fx.hero, EffectId::STUNNED),
        "Lotus Orb must reflect Primal Roar stun back onto Beastmaster"
    );
    // Reflection hits level-25 Beastmaster through 32.7% resistance.
    assert_eq!(
        super::hero_harness::damage_from(&events, fx.foe, fx.hero, roar),
        Some(202)
    );

    // L15L (+200 cast range).
    let range_before = fx
        .world
        .ability_cast_range(fx.hero, AbilityId::PRIMAL_ROAR, 3, false);
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(2),
        },
    );
    let range_after = fx
        .world
        .ability_cast_range(fx.hero, AbilityId::PRIMAL_ROAR, 3, false);
    assert_eq!(range_after, range_before + 200);

    // ResetHero cleans up all Beastmaster runtime state.
    fx.world.cheats = true;
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut Vec::new());
    assert!(fx.world.beastmaster.axes.is_empty());
    assert!(fx.world.beastmaster.raptors.is_empty());
    assert!(fx.world.beastmaster.thunderhides.is_empty());
}

#[test]
fn each_wild_axe_hits_every_victim_once_in_a_crowd() {
    let mut fx = bm_fixture(100);
    fx.set_level_and_skills(fx.hero, 7, [1, 0, 0, 0, 0, 1]);
    let target = fx.pos(fx.foe);
    let victims: Vec<_> = (0..20)
        .map(|_| {
            let victim = fx
                .world
                .spawn_unit(&bota_core::MELEE_CREEP, Team::Dire, target);
            fx.world.orders.remove(victim);
            victim
        })
        .collect();
    fx.world.refresh_stats();
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(WILD_AXES), Target::Pos(target))
    );
    fx.step(60);
    for victim in victims {
        let marks = fx.world.modifiers.get(victim).unwrap();
        let mark = marks
            .active()
            .find(|held| held.kind.effect_id() == EffectId::WILD_AXES_AMP)
            .expect("both axes cross the victim");
        assert_eq!(mark.kind.stacks(), Some(2));
    }
}

#[test]
fn thunderhide_keeps_hero_attack_class_and_a_lizard_missile() {
    let mut fx = bm_fixture(350);
    grant_scepter(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SUMMON_THUNDERHIDE), Target::None)
    );
    let hide = thunderhide(&fx);
    let siege = fx
        .world
        .spawn_unit(&bota_core::SIEGE_CREEP, Team::Dire, fx.mid);
    let melee = fx
        .world
        .spawn_unit(&bota_core::MELEE_CREEP, Team::Dire, fx.mid);
    assert_eq!(fx.world.class_pct_of(hide, siege), 50);
    assert_eq!(fx.world.class_pct_of(melee, hide), 75);
    fx.world
        .perform_instant_attack(crate::game::InstantAttackSpec {
            projectile_speed: Some(Fixed::from_int(1500)),
            ..crate::game::InstantAttackSpec::plain(hide, fx.foe)
        });
    assert!(fx.world.view_full().projectiles.iter().any(|shot| {
        shot.model
            == Some(bota_proto::ProjectileModel::Neutral(
                bota_core::NeutralKind::BigThunderLizard.id(),
            ))
    }));
}

#[test]
fn thunderhide_drum_neither_stacks_nor_refreshes_for_its_owner_outside_radius() {
    let mut fx = bm_fixture(2100);
    grant_scepter(&mut fx.world, fx.hero);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SUMMON_THUNDERHIDE), Target::None)
    );
    let hide = thunderhide(&fx);
    fx.world.transform.get_mut(hide).unwrap().pos = fx.mid + Vec2::from_ints(1300, 0);
    for unit in [fx.hero, fx.foe, hide] {
        fx.world.set_order(unit, crate::game::UnitOrder::Stand);
    }
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 10);
    fx.step(1);
    assert_eq!(fx.world.beastmaster.thunderhides[0].stacks, 0);
    push_attack_hit(&mut fx.world, hide, fx.foe, 10);
    fx.step(1);
    assert!(fx.has_effect(hide, EffectId::THUNDERHIDE_DRUM));
    assert!(!fx.has_effect(fx.hero, EffectId::THUNDERHIDE_DRUM));
}

#[test]
fn beastmaster_damage_talent_respects_break_illusions_and_nonattackers() {
    let mut fx = bm_fixture(1800);
    fx.set_level_and_skills(fx.hero, 20, [0, 1, 1, 0, 0, 1]);
    let hero = fx.hero;
    assert!(
        fx.world
            .begin_ability(hero, AbilitySlot(SUMMON_RAZORBACK), Target::None)
    );
    assert!(
        fx.world
            .begin_ability(hero, AbilitySlot(SUMMON_RAPTOR), Target::None)
    );
    fx.world.make_rune_illusions(hero);
    let summon = |ability| {
        fx.world
            .timed_summons
            .0
            .iter()
            .find(|summon| summon.owner == hero && summon.ability == ability)
            .unwrap()
            .entity
    };
    let boar = summon(AbilityId::SUMMON_RAZORBACK);
    let raptor = summon(AbilityId::SUMMON_RAPTOR);
    let illusion = fx
        .world
        .entities
        .iter()
        .find(|&unit| fx.world.wears_illusion(unit))
        .unwrap();
    fx.world.refresh_stats();
    let units = [hero, boar, raptor, illusion];
    let damage = units.map(|unit| stats_of(&fx.world, unit).damage);

    let book = fx.world.abilities.get_mut(hero).unwrap();
    book.talents = book.talents.with(TalentSlot(5));
    fx.world.refresh_stats();
    assert_eq!(
        units.map(|unit| stats_of(&fx.world, unit).damage),
        [damage[0] + 30, damage[1] + 30, 0, damage[3],]
    );
    for unit in [hero, boar] {
        super::support::put_from(&mut fx.world, unit, ModifierKind::Broken, fx.foe, 30);
    }
    fx.world.refresh_stats();
    assert_eq!(units.map(|unit| stats_of(&fx.world, unit).damage), damage);
}

#[test]
fn losing_summon_thunderhide_retires_its_existing_ancient() {
    let mut fx = bm_fixture(900);
    fx.set_level_and_skills(fx.hero, 18, [4, 4, 4, 3, 0, 1]);
    give_item(&mut fx.world, fx.hero, SlotId(0), bota_core::SCEPTER_ITEM);
    fx.world.refresh_stats();
    for slot in [SUMMON_RAZORBACK, SUMMON_RAPTOR, SUMMON_THUNDERHIDE] {
        assert!(
            fx.world
                .begin_ability(fx.hero, AbilitySlot(slot), Target::None)
        );
    }
    let hide = thunderhide(&fx);
    for unit in [fx.hero, fx.foe, hide] {
        fx.world.set_order(unit, crate::game::UnitOrder::Stand);
    }
    push_attack_hit(&mut fx.world, hide, fx.foe, 10);
    fx.step(2);
    assert!(fx.has_effect(fx.hero, EffectId::THUNDERHIDE_DRUM));
    assert!(fx.world.alive(hide));

    // Dropping Aghanim's Scepter revokes Call of the Wild: Thunderhide and retires the summon + drum buff,
    // while learned Razorback and Raptor remain active.
    fx.order(
        0,
        Order::Put {
            slot: bota_proto::ItemSlot(0),
            target: Target::Pos(fx.mid),
        },
    );
    fx.step(2);
    assert!(!fx.world.entities.contains(hide));
    assert!(fx.world.beastmaster.thunderhides.is_empty());
    assert!(!fx.has_effect(fx.hero, EffectId::THUNDERHIDE_DRUM));
    assert_eq!(fx.world.beastmaster.raptors.len(), 1);
    assert!(
        fx.world
            .timed_summons
            .0
            .iter()
            .any(|s| s.owner == fx.hero && s.ability == AbilityId::SUMMON_RAZORBACK)
    );

    // Owner hero death alone does NOT retire summons while the abilities remain learned.
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::ONE;
    push_attack_hit(&mut fx.world, fx.foe, fx.hero, 500);
    fx.step(2);
    assert!(!fx.world.alive(fx.hero));
    assert_eq!(fx.world.beastmaster.raptors.len(), 1);
    assert!(
        fx.world
            .timed_summons
            .0
            .iter()
            .any(|s| s.owner == fx.hero && s.ability == AbilityId::SUMMON_RAZORBACK)
    );

    // Losing the learned summon abilities retires existing Razorbacks and Raptors as well.
    for slot in &mut fx.world.abilities.get_mut(fx.hero).unwrap().slots {
        if matches!(
            slot.id,
            AbilityId::SUMMON_RAZORBACK | AbilityId::SUMMON_RAPTOR
        ) {
            slot.level = 0;
        }
    }
    fx.step(1);
    assert!(fx.world.beastmaster.raptors.is_empty());
    assert!(!fx.world.timed_summons.0.iter().any(|s| s.owner == fx.hero));
}

#[test]
fn beastmaster_shard_wild_axes_attack_duration_accounts_for_status_resistance() {
    let mut fx = bm_fixture(450);
    fx.set_level_and_skills(fx.hero, 7, [1, 0, 0, 0, 0, 1]);
    grant_shard(&mut fx.world, fx.hero);
    fx.world
        .stats
        .get_mut(fx.foe)
        .expect("stats")
        .status_resist_bp = 2500;

    fx.world.on_attack_landed_beastmaster(fx.hero, fx.foe);

    let mark = fx
        .world
        .modifiers
        .get(fx.foe)
        .expect("modifiers")
        .active()
        .find(|held| held.kind.effect_id() == EffectId::WILD_AXES_AMP)
        .expect("Shard Wild Axes debuff");
    assert_eq!(mark.ticks_left, Some(225));
}

#[test]
fn thunderhide_is_a_creep_hero_refused_by_holy_persuasion_and_hand_of_midas() {
    assert!(bota_core::heroes::beastmaster::THUNDERHIDE_UNIT.is_creep_hero());
    let mut fx = bm_fixture(450);
    fx.set_level_and_skills(fx.hero, 18, [4, 4, 4, 3, 0, 1]);
    give_item(&mut fx.world, fx.hero, SlotId(0), bota_core::SCEPTER_ITEM);
    fx.world.refresh_stats();
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SUMMON_THUNDERHIDE), Target::None)
    );
    let hide = thunderhide(&fx);
    assert!(fx.world.is_creep_hero(hide));

    let chen = fx.spawn_seated(2, Team::Dire, HeroId::CHEN, (250, 0));
    fx.set_level_and_skills(chen, 18, [4, 4, 4, 3, 1]);
    grant_shard(&mut fx.world, chen);
    let bag = fx.world.inventory.get_mut(chen).expect("chen bag");
    bag.slots[0] = Some(crate::game::ItemStack::granted(
        ItemId::HAND_OF_MIDAS,
        SlotId(2),
        0,
        1,
    ));
    bag.slots[1] = Some(crate::game::ItemStack::granted(
        ItemId::HELM_OF_THE_OVERLORD,
        SlotId(2),
        0,
        1,
    ));
    fx.world.settle();

    let aim = Target::Unit(wire_id(hide));
    let persuasion = fx
        .world
        .abilities
        .get(chen)
        .unwrap()
        .slots
        .iter()
        .position(|slot| slot.id == AbilityId::HOLY_PERSUASION)
        .unwrap() as u8;
    assert!(!fx.world.begin_ability(chen, AbilitySlot(persuasion), aim));
    assert!(!fx.world.begin_item(chen, 0, aim));
    assert!(!fx.world.begin_item(chen, 1, aim));
    assert!(fx.world.alive(hide));
    assert_eq!(fx.world.team.get(hide), Some(&Team::Radiant));
    assert_eq!(fx.world.owner_seat_of(hide), Some(SlotId(0)));
}
