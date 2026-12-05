//! Monkey King (`npc_dota_hero_monkey_king`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use crate::game::{Dispel, DispelPower, wire_id};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, stats_of};

const BOUNDLESS_STRIKE: u8 = 0;
const TREE_DANCE: u8 = 1;
const PRIMAL_SPRING: u8 = 2;
const MISCHIEF: u8 = 4;
const WUKONGS_COMMAND: u8 = 5;
const PRIMAL_SPRING_EARLY: u8 = 6;
const UNTRANSFORM: u8 = 7;

fn mk_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::MONKEY_KING, enemy_offset)
}

fn bkb_id() -> ItemId {
    bota_core::ITEMS
        .iter()
        .find(|i| i.key == "item_black_king_bar")
        .expect("BKB item")
        .id
}

fn reset_cds(fx: &mut HeroTestFixture) {
    if let Some(book) = fx.world.abilities.get_mut(fx.hero) {
        for s in &mut book.slots {
            s.cooldown = 0;
        }
    }
    if let Some(m) = fx.world.mana.get_mut(fx.hero)
        && let Some(st) = fx.world.stats.get(fx.hero)
    {
        m.mana = st.max_mana;
    }
}

fn world_digest(fx: &HeroTestFixture) -> u64 {
    fx.world.hash()
}

#[test]
fn monkey_king_l1_stats_slot_count_and_ad_draftable_kit() {
    let fx = mk_fixture(250);
    let st = stats_of(&fx.world, fx.hero);
    // VPK 6989 + replay ground truth: 19 STR, 23 AGI, 20 INT, 29-33 + 23 = 52-56 dmg, 300 MS, 300 range.
    assert_eq!(st.damage, 52);
    assert_eq!(st.damage_spread, 4);
    assert_eq!(st.move_speed, Fixed::from_int(300));
    assert_eq!(st.attack_range, Fixed::from_int(300));
    assert_eq!(st.attack_time, 1600);

    let view = fx.world.view(Team::Radiant);
    let mk_view = view
        .units
        .iter()
        .find(|u| u.id == wire_id(fx.hero))
        .expect("mk in view");
    assert!(
        mk_view.abilities.len() <= bota_proto::game_limits::MAX_ABILITY_SLOTS,
        "shown abilities {} must not exceed MAX_ABILITY_SLOTS",
        mk_view.abilities.len()
    );

    let pool = bota_core::draftable_kit(HeroId::MONKEY_KING).expect("mk ad pool");
    assert_eq!(
        pool.basics,
        [
            AbilityId::BOUNDLESS_STRIKE,
            AbilityId::TREE_DANCE,
            AbilityId::JINGU_MASTERY,
        ]
    );
    assert_eq!(pool.ultimate, AbilityId::WUKONGS_COMMAND);
    assert_eq!(
        bota_core::draft_bundle(AbilityId::TREE_DANCE),
        &[AbilityId::PRIMAL_SPRING, AbilityId::PRIMAL_SPRING_EARLY]
    );
}

#[test]
fn boundless_strike_shard_default_line_and_alt_cast_landing() {
    let mut fx = mk_fixture(450);
    fx.set_level_and_skills(fx.hero, 25, [4, 4, 4, 0, 1, 0, 4, 1]);

    let foe_pos = fx.pos(fx.foe);
    let hp_before = fx.hp(fx.foe);

    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(BOUNDLESS_STRIKE), Target::Pos(foe_pos),)
    );
    fx.step(2);
    assert!(
        fx.hp(fx.foe) < hp_before,
        "Boundless Strike must deal damage"
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::BOUNDLESS_STRIKE_STUN),
        "Boundless Strike must apply stun"
    );
    assert!(fx.world.held(fx.foe), "enemy must be stunned");

    // 7.42 BKB dormancy: stun modifier attaches but is suppressed while BKB active.
    fx.world
        .remove_modifiers_where(fx.foe, crate::game::RemovalReason::Dispelled, |_| true);
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.use_item(1, 0, Target::None);
    fx.step(1);
    assert!(fx.world.is_debuff_immune(fx.foe));

    reset_cds(&mut fx);
    grant_shard(&mut fx.world, fx.hero);
    fx.world.learn_talent(fx.hero, TalentSlot(4)); // +60% crit
    fx.world.refresh_stats();

    let start_pos = fx.pos(fx.hero);
    let far = fx.spawn_seated(2, Team::Dire, HeroId::AXE, (1100, 280));
    let near_hp = fx.hp(fx.foe);
    let far_hp = fx.hp(far);
    fx.cast(0, BOUNDLESS_STRIKE, Target::Pos(foe_pos));
    fx.step(15);
    assert_eq!(fx.pos(fx.hero), start_pos);
    assert!(fx.hp(fx.foe) < near_hp);
    assert!(fx.hp(far) < far_hp);
    assert!(fx.has_effect(fx.foe, EffectId::PRIMAL_SPRING_SLOW));
    assert!(fx.has_effect(far, EffectId::PRIMAL_SPRING_SLOW));
    assert!(fx.has_effect(fx.foe, EffectId::BOUNDLESS_STRIKE_STUN));
    assert!(!fx.world.held(fx.foe), "BKB suppresses the stun");

    fx.world
        .remove_modifiers_where(fx.foe, crate::game::RemovalReason::Consumed, |held| {
            held.kind.effect_id() == EffectId::PRIMAL_SPRING_SLOW
        });
    reset_cds(&mut fx);
    let far_hp = fx.hp(far);
    fx.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(BOUNDLESS_STRIKE),
        },
    );
    fx.cast(
        0,
        BOUNDLESS_STRIKE,
        Target::Pos(start_pos + Vec2::from_ints(950, 0)),
    );
    fx.step(22);
    assert!(
        fx.pos(fx.hero)
            .within(start_pos + Vec2::from_ints(950, 0), rules::units(80))
    );
    assert!(fx.hp(far) < far_hp);
    assert!(!fx.has_effect(fx.foe, EffectId::PRIMAL_SPRING_SLOW));
}

#[test]
fn boundless_strike_shard_alt_cast_stops_at_staff_range() {
    let mut fx = mk_fixture(-450);
    fx.set_level_and_skills(fx.hero, 1, [1]);
    grant_shard(&mut fx.world, fx.hero);
    let slot = AbilitySlot(BOUNDLESS_STRIKE);
    fx.order(0, Order::ToggleAuto { slot });

    let start = fx.pos(fx.hero);
    let target = Target::Pos(start + Vec2::from_ints(4000, 0));
    assert!(fx.world.begin_ability(fx.hero, slot, target));
    fx.step(7);
    assert_eq!(fx.pos(fx.hero), start + Vec2::from_ints(1100, 0));
}

#[test]
fn tree_dance_perch_cut_tree_stun_damage_cooldown_and_primal_spring_early_bkb() {
    let mut fx = mk_fixture(300);
    fx.set_level_and_skills(fx.hero, 15, [0, 4, 4, 0, 1, 0, 4, 1]);
    fx.world.sync_shard_abilities();
    fx.world.refresh_stats();

    let mk_pos = fx.pos(fx.hero);
    let tree_pos = Vec2 {
        x: mk_pos.x + rules::units(300),
        y: mk_pos.y,
    };
    fx.world.trees.plant(tree_pos, fx.world.tick + 10_000);
    fx.world.settle();

    // L10 talent increases Tree Dance jump range by +200 (1000 -> 1200).
    let base_range = fx
        .world
        .ability_cast_range(fx.hero, AbilityId::TREE_DANCE, 4, false);
    assert_eq!(base_range, 1000);
    fx.world.learn_talent(fx.hero, TalentSlot(1));
    assert_eq!(
        fx.world
            .ability_cast_range(fx.hero, AbilityId::TREE_DANCE, 4, false),
        1200
    );

    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(TREE_DANCE), Target::Pos(tree_pos),)
    );
    fx.step(20);
    assert!(
        fx.has_effect(fx.hero, EffectId::TREE_DANCE_PERCH),
        "MK must perch atop the tree"
    );

    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.use_item(1, 0, Target::None);
    assert!(fx.world.is_debuff_immune(fx.foe));
    let before_speed = stats_of(&fx.world, fx.foe).move_speed;
    let foe_pos = fx.pos(fx.foe);
    let hp_before = fx.hp(fx.foe);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(PRIMAL_SPRING), Target::Pos(foe_pos),)
    );
    fx.step(15);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(PRIMAL_SPRING_EARLY), Target::None,)
    );
    fx.step(20);
    assert!(
        !fx.has_effect(fx.hero, EffectId::TREE_DANCE_PERCH),
        "Primal Spring must unperch MK"
    );
    assert!(
        fx.hp(fx.foe) < hp_before,
        "Primal Spring must deal Magical damage"
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::PRIMAL_SPRING_SLOW),
        "Primal Spring attaches the slow under BKB"
    );
    assert_eq!(stats_of(&fx.world, fx.foe).move_speed, before_speed);

    // Hero damage while on ground puts Tree Dance on 3s (90 ticks) cooldown.
    fx.world.push_spell_hit(
        Some(fx.foe),
        AbilityId::BOUNDLESS_STRIKE,
        fx.hero,
        50,
        bota_proto::DamageKind::Pure,
        rules::NOMINAL_BP,
    );
    fx.step(1);
    let td_cd = fx.world.abilities.get(fx.hero).unwrap().slots[usize::from(TREE_DANCE)].cooldown;
    assert!(
        td_cd >= 88,
        "ground hero damage must apply 3s Tree Dance CD, got {td_cd}"
    );

    // Perch again and fell the tree -> 3s unperched stun.
    reset_cds(&mut fx);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(TREE_DANCE), Target::Pos(tree_pos),)
    );
    fx.step(25);
    assert!(fx.has_effect(fx.hero, EffectId::TREE_DANCE_PERCH));
    let tree = fx
        .world
        .trees
        .nearest(tree_pos, rules::units(64))
        .expect("planted tree");
    fx.world.fell_tree(tree, fx.foe);
    fx.step(1);
    assert!(
        fx.has_effect(fx.hero, EffectId::TREE_DANCE_UNPERCHED_STUN),
        "cutting MK's tree must stun MK"
    );
    assert!(fx.world.held(fx.hero));
}

#[test]
fn jingu_mastery_four_hits_charges_lifesteal_break_and_talents() {
    let mut fx = mk_fixture(150);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 0, 4, 1, 0, 0, 1]);

    let base_dmg = stats_of(&fx.world, fx.hero).damage;

    for _ in 0..3 {
        fx.world
            .on_attack_landed_monkey_king(fx.hero, fx.foe, bota_core::Damage::whole(60));
    }
    assert!(fx.has_effect(fx.foe, EffectId::JINGU_MASTERY_COUNTER));
    assert!(!fx.has_effect(fx.hero, EffectId::JINGU_MASTERY_BUFF));

    fx.world
        .on_attack_landed_monkey_king(fx.hero, fx.foe, bota_core::Damage::whole(60));
    assert!(!fx.has_effect(fx.foe, EffectId::JINGU_MASTERY_COUNTER));
    assert!(fx.has_effect(fx.hero, EffectId::JINGU_MASTERY_BUFF));
    assert_eq!(stats_of(&fx.world, fx.hero).damage, base_dmg + 180);

    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(300);
    for _ in 0..4 {
        fx.world
            .on_attack_landed_monkey_king(fx.hero, fx.foe, bota_core::Damage::whole(100));
    }
    assert!(
        fx.hp(fx.hero) > Fixed::from_int(300),
        "Jingu Mastery must heal via lifesteal"
    );
    assert!(
        !fx.has_effect(fx.hero, EffectId::JINGU_MASTERY_BUFF),
        "4 empowered attacks must consume all Jingu charges"
    );

    // Break prevents counter stacking.
    fx.world.put_modifier(
        fx.hero,
        crate::game::Modifier::new(ModifierKind::Broken, Some(fx.foe), None, Some(60)),
    );
    fx.world.refresh_stats();
    fx.world
        .on_attack_landed_monkey_king(fx.hero, fx.foe, bota_core::Damage::whole(60));
    assert!(
        !fx.has_effect(fx.foe, EffectId::JINGU_MASTERY_COUNTER),
        "Break must disable Jingu counter stacking"
    );
    fx.world
        .remove_modifiers_where(fx.hero, crate::game::RemovalReason::Dispelled, |h| {
            h.kind.breaks()
        });
    fx.world.refresh_stats();

    // L20 undispellable + L25 3 required hits.
    fx.world.learn_talent(fx.hero, TalentSlot(5));
    fx.world.learn_talent(fx.hero, TalentSlot(7));
    for _ in 0..3 {
        fx.world
            .on_attack_landed_monkey_king(fx.hero, fx.foe, bota_core::Damage::whole(60));
    }
    assert!(fx.has_effect(fx.hero, EffectId::JINGU_MASTERY_BUFF));
    fx.world.dispel(fx.hero, Dispel::Buffs, DispelPower::Basic);
    assert!(
        fx.has_effect(fx.hero, EffectId::JINGU_MASTERY_BUFF),
        "L20 Jingu buff must be undispellable"
    );
}

#[test]
fn mischief_disjoint_damage_immunity_untransform_and_level_cooldown() {
    let mut fx = mk_fixture(400);
    fx.world.sync_shard_abilities();
    fx.world.refresh_stats();

    let base_ms = stats_of(&fx.world, fx.hero).move_speed;
    let cd_l1 = fx.world.ability_cooldown(fx.hero, AbilityId::MISCHIEF, 1);
    assert_eq!(cd_l1, 720); // 24.5 - 0.5*1 = 24.0s = 720 ticks

    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(MISCHIEF), Target::None)
    );
    assert!(fx.has_effect(fx.hero, EffectId::MISCHIEF_TRANSFORM));
    assert!(
        stats_of(&fx.world, fx.hero).move_speed > base_ms,
        "Mischief grants +8% move speed"
    );

    let hp_before = fx.hp(fx.hero);
    fx.world.push_spell_hit(
        Some(fx.foe),
        AbilityId::BOUNDLESS_STRIKE,
        fx.hero,
        200,
        bota_proto::DamageKind::Pure,
        rules::NOMINAL_BP,
    );
    fx.step(1);
    assert_eq!(
        fx.hp(fx.hero),
        hp_before,
        "Mischief must block damage during 0.1s invul window"
    );

    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(UNTRANSFORM), Target::None)
    );
    assert!(!fx.has_effect(fx.hero, EffectId::MISCHIEF_TRANSFORM));
}

#[test]
fn wukongs_command_soldiers_armor_leave_ring_l25_scepter_and_reset_hero_determinism() {
    let run = || {
        let mut fx = mk_fixture(250);
        fx.set_level_and_skills(fx.hero, 25, [0, 0, 0, 0, 1, 3, 0, 1]);

        let armor_before = stats_of(&fx.world, fx.hero).armor;
        let center = fx.pos(fx.hero);
        let foe_hp_before = fx.hp(fx.foe);

        assert!(
            fx.world
                .begin_ability(fx.hero, AbilitySlot(WUKONGS_COMMAND), Target::Pos(center),)
        );
        assert_eq!(fx.world.monkey_king.arenas.len(), 1);
        assert_eq!(fx.world.monkey_king.arenas[0].soldiers.len(), 14);
        assert_eq!(
            stats_of(&fx.world, fx.hero).armor,
            armor_before + Fixed::from_int(25),
            "Wukong's Command L3 grants +25 armor inside ring"
        );

        fx.step(5);
        assert!(
            fx.hp(fx.foe) < foe_hp_before,
            "Wukong's Command soldiers must attack enemy heroes inside the ring"
        );

        if let Some(t) = fx.world.transform.get_mut(fx.hero) {
            t.pos.x += rules::units(1200);
        }
        fx.step(1);
        assert!(fx.world.monkey_king.arenas.is_empty());
        assert!(!fx.has_effect(fx.hero, EffectId::WUKONGS_COMMAND_BUFF));

        fx.world.learn_talent(fx.hero, TalentSlot(6));
        assert_eq!(
            fx.world
                .ability_cast_range(fx.hero, AbilityId::WUKONGS_COMMAND, 3, false),
            975
        );
        reset_cds(&mut fx);
        let new_center = fx.pos(fx.hero);
        assert!(fx.world.begin_ability(
            fx.hero,
            AbilitySlot(WUKONGS_COMMAND),
            Target::Pos(new_center),
        ));
        assert_eq!(fx.world.monkey_king.arenas[0].soldiers.len(), 21);

        grant_scepter(&mut fx.world, fx.hero);
        fx.step(125);
        assert!(
            !fx.world.monkey_king.scepter_soldiers.is_empty(),
            "Scepter must spawn periodic monkey soldiers"
        );

        fx.world.cheats = true;
        fx.order(
            0,
            Order::Cheat {
                cheat: Cheat::ResetHero,
            },
        );
        assert!(fx.world.monkey_king.arenas.is_empty());
        assert!(fx.world.monkey_king.scepter_soldiers.is_empty());
        assert!(fx.world.monkey_king.perches.is_empty());
        world_digest(&fx)
    };
    assert_eq!(run(), run(), "Monkey King simulation must be deterministic");
}

#[test]
fn tree_dance_respects_known_forest_and_shared_motion_interrupts() {
    for disable in [
        ModifierKind::Stunned,
        ModifierKind::Hexed {
            breaks: false,
            movespeed: 120,
            effect: EffectId::LION_VOODOO,
        },
        ModifierKind::MantaPhase,
    ] {
        let mut fx = mk_fixture(700);
        fx.set_level_and_skills(fx.hero, 6, [0, 2]);
        let tree = fx.mid + Vec2::from_ints(0, 500);
        fx.world.trees.plant(tree, 600);
        let order = Order::Cast {
            slot: AbilitySlot(TREE_DANCE),
            target: Target::Pos(tree),
        };
        assert_eq!(
            fx.world.validate_order(SlotId(0), None, &order),
            Err(bota_proto::RejectReason::UnknownTarget),
        );
        fx.world.settle();
        assert_eq!(fx.world.validate_order(SlotId(0), None, &order), Ok(()));
        fx.order(0, order);
        fx.step(12);
        assert!(fx.world.push.contains(fx.hero));
        assert_eq!(
            fx.world.abilities.get(fx.hero).unwrap().slots[1].cooldown,
            0
        );
        fx.world.put_modifier(
            fx.hero,
            crate::game::Modifier::new(disable, Some(fx.foe), None, Some(15)),
        );
        fx.world.ensure_stats(fx.hero);
        fx.step(1);
        assert!(!fx.world.push.contains(fx.hero));
        assert!(fx.world.monkey_king.leaps.is_empty());
        assert!(!fx.world.is_tree_perched(fx.hero));
        assert!(!fx.pos(fx.hero).within(tree, rules::units(100)));
    }
}

#[test]
fn mischief_projects_a_disguise_and_creep_damage_reverts_it() {
    let mut fx = mk_fixture(400);
    fx.cast(0, MISCHIEF, Target::None);
    let view = fx.world.view(Team::Dire);
    let unit = view
        .units
        .iter()
        .find(|unit| unit.id == wire_id(fx.hero))
        .unwrap();
    assert_eq!(unit.kind, bota_proto::UnitKind::CreepMelee);
    assert_eq!(
        unit.template,
        bota_proto::UnitTemplateId::of_key("npc_dota_creep_goodguys_melee"),
        "the disguise is a creep of the hero's own side, template and all"
    );
    assert!(unit.hero.is_none());
    assert!(unit.owner.is_none());
    assert!(
        !unit
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::MISCHIEF_TRANSFORM)
    );
    assert!(
        view.players
            .iter()
            .find(|seat| seat.slot == SlotId(0))
            .unwrap()
            .unit
            .is_none()
    );
    assert!(!stats_of(&fx.world, fx.hero).invulnerable);
    assert!(fx.world.spell_can_hit(AbilityId::RAZE_NEAR, fx.hero));

    fx.world.transform.get_mut(fx.foe).unwrap().pos = fx.mid + Vec2::from_ints(190, 0);
    let near = fx.world.view(Team::Dire);
    let revealed = near
        .units
        .iter()
        .find(|unit| unit.id == wire_id(fx.hero))
        .unwrap();
    assert_eq!(revealed.hero, Some(HeroId::MONKEY_KING));
    assert_eq!(
        revealed.template,
        bota_proto::UnitTemplateId::of_key("npc_dota_hero_monkey_king"),
        "the disguise gives way to the hero's own unit"
    );
    fx.step(4);
    let creep = fx
        .world
        .spawn_unit(&bota_core::MELEE_CREEP, Team::Dire, fx.mid);
    fx.world.push_hit(
        Some(creep),
        fx.hero,
        75,
        bota_proto::DamageKind::Physical,
        None,
    );
    fx.step(1);
    assert!(!fx.has_effect(fx.hero, EffectId::MISCHIEF_TRANSFORM));
}

#[test]
fn wukong_soldiers_keep_owner_jingu_and_transfiguration_uses_ultimate_button() {
    let mut fx = mk_fixture(295);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 4, 1, 3]);
    for _ in 0..4 {
        fx.world
            .on_attack_landed_monkey_king(fx.hero, fx.foe, bota_core::Damage::whole(60));
    }
    fx.world.put_modifier(
        fx.hero,
        crate::game::Modifier::new(ModifierKind::Disarmed, None, None, Some(150)),
    );
    let hp = fx.hp(fx.foe);
    fx.cast(0, WUKONGS_COMMAND, Target::Pos(fx.mid));
    fx.step(65);
    assert!(fx.hp(fx.foe) < hp);
    let jingu = fx
        .world
        .modifiers
        .get(fx.hero)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == EffectId::JINGU_MASTERY_BUFF)
        .unwrap();
    assert_eq!(fx.world.modifiers.cached_radius(jingu), Some(4));
    let soldier = fx.world.monkey_king.arenas[0].soldiers[0].pos;
    fx.cast(0, WUKONGS_COMMAND, Target::Pos(soldier));
    fx.step(12);
    assert!(fx.pos(fx.hero).within(soldier, rules::units(80)));
    assert!(fx.has_effect(fx.hero, EffectId::WUKONGS_COMMAND_SOLDIER));
    assert!(stats_of(&fx.world, fx.hero).invulnerable);
}

#[test]
fn mischief_grants_damage_only_immunity_while_hex_and_ravage_stun_apply() {
    let mut f = mk_fixture(200);
    let lion = f.spawn_seated(2, Team::Dire, HeroId::LION, (200, 0));
    f.set_level_and_skills(lion, 6, [0, 1, 0, 0]);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(MISCHIEF), Target::None)
    );
    assert!(!stats_of(&f.world, f.hero).invulnerable);
    let hp_before = f.hp(f.hero);
    f.world
        .push_hit(Some(f.foe), f.hero, 100, bota_proto::DamageKind::Pure, None);
    f.step(1);
    assert_eq!(f.hp(f.hero), hp_before);
    assert!(f.world.cast_hex(lion, 0, Target::Unit(wire_id(f.hero))));
    assert!(f.world.hexed(f.hero));
    f.step(3);
    f.world
        .push_hit(Some(f.foe), f.hero, 100, bota_proto::DamageKind::Pure, None);
    f.step(1);
    assert!(f.hp(f.hero) < hp_before);

    let mut ravage_fx = mk_fixture(20);
    let tide = ravage_fx.spawn_seated(2, Team::Dire, HeroId::TIDEHUNTER, (20, 0));
    ravage_fx.set_level_and_skills(tide, 6, [0, 0, 0, 1]);
    assert!(
        ravage_fx
            .world
            .begin_ability(ravage_fx.hero, AbilitySlot(MISCHIEF), Target::None)
    );
    assert!(ravage_fx.world.cast_ravage(tide, 0));
    ravage_fx.step(1);
    assert!(
        ravage_fx
            .world
            .controlled(ravage_fx.hero, bota_core::Control::Stun)
    );
}

fn assert_disguised_creep_stats(unit: &bota_proto::UnitView) {
    let creep = &bota_core::MELEE_CREEP;
    assert_eq!(
        (
            unit.hp,
            unit.max_hp,
            unit.mana,
            unit.max_mana,
            unit.move_speed,
            unit.armor,
            unit.collision,
            unit.bound
        ),
        (
            creep.max_hp,
            creep.max_hp,
            creep.max_mana,
            creep.max_mana,
            Fixed::from_int(creep.move_speed),
            Fixed::from_int(creep.armor),
            Fixed::from_int(creep.collision),
            Fixed::from_int(creep.bound),
        )
    );
}

#[test]
fn mischief_conceals_identity_talents_sighting_stats_and_aggro() {
    use crate::game::Handles;

    let mut fx = mk_fixture(450);
    fx.set_level_and_skills(fx.hero, 10, [4, 4, 0, 0, 1, 1]);
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(0)));
    fx.step(1);

    let cfg = super::local::mid_config();
    let mut handles = Handles::new(&cfg, &fx.world);
    let mut before = fx.world.view(Team::Dire);
    handles.tell_view(&fx.world, &mut before);
    let founding_id = before
        .players
        .iter()
        .find(|p| p.slot == SlotId(0))
        .and_then(|p| p.unit)
        .expect("Monkey King visible before Mischief");
    let before_seen_at = before.players[0].seen_at;
    let before_level = before.players[0].level;
    assert!(!before.talents.iter().any(|t| t.slot == SlotId(0)));
    assert!(
        fx.world
            .view(Team::Radiant)
            .talents
            .iter()
            .any(|t| t.slot == SlotId(0))
    );

    fx.world.seats[0].level = 12;
    fx.world.level.insert(fx.hero, crate::game::Level(12));
    fx.world.target.insert(fx.hero, crate::game::Target(fx.foe));
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(MISCHIEF), Target::None)
    );
    fx.step(2);
    fx.world.target.insert(fx.hero, crate::game::Target(fx.foe));

    let mut disguised = fx.world.view(Team::Dire);
    handles.tell_view(&fx.world, &mut disguised);
    let unit = disguised
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == bota_proto::UnitKind::CreepMelee)
        .expect("disguised Monkey King projected as melee creep");
    assert_ne!(
        unit.id, founding_id,
        "Mischief must allocate an alias EntityId"
    );
    assert!(disguised.players[0].unit.is_none());
    assert!(
        !disguised.talents.iter().any(|t| t.slot == SlotId(0)),
        "WorldView::talents must not disclose Monkey King while disguised"
    );
    assert_eq!(
        (disguised.players[0].seen_at, disguised.players[0].level),
        (before_seen_at, before_level),
        "PlayerView::seen_at and level must not update while disguised"
    );
    assert!(
        !disguised.aggro.iter().any(|a| a.unit == unit.id),
        "AggroView must not disclose Monkey King target while disguised"
    );
    assert_disguised_creep_stats(unit);
}

#[test]
fn primal_spring_early_accepts_a_point_while_preserving_the_original_landing() {
    let mut f = mk_fixture(600);
    f.set_level_and_skills(f.hero, 15, [0, 4, 4, 0, 1, 0, 4, 1]);
    f.world.sync_shard_abilities();
    let tree = f.pos(f.hero) + Vec2::from_ints(220, 0);
    f.world.trees.plant(tree, f.world.tick + 300);
    f.world.settle();
    let target = f.pos(f.foe);
    f.cast_hero_projected(AbilityId::TREE_DANCE, Target::Pos(tree));
    f.step(30);
    assert!(f.has_effect(f.hero, EffectId::TREE_DANCE_PERCH));
    f.cast_hero_projected(AbilityId::PRIMAL_SPRING, Target::Pos(target));
    f.step(12);
    assert!(f.world.is_channelling(f.hero));
    // The KV immediate, no-target release ends the existing channel. Source
    // carries the current cursor point with this order without re-aiming it.
    f.cast_hero_projected(AbilityId::PRIMAL_SPRING_EARLY, Target::Pos(tree));
    assert!(!f.world.is_channelling(f.hero));
    let expected = f.world.resolve_landing_for(f.hero, target).at;
    f.step(30);
    assert_eq!(f.pos(f.hero), expected);
}
