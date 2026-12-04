//! Alchemist (`npc_dota_hero_alchemist`) Dota 7.42 end-to-end tests.

use bota_core::{ModFlags, ModifierKind, StatDelta, rules};
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, Order, RuneKind, SlotId, TalentSlot, Target, Team,
    Vec2,
};

use super::hero_harness::{HeroTestFixture, grant_shard, spawn_creep, stats_of};
use crate::game::{Entity, Modifier, World, wire_id};

fn alch_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::ALCHEMIST, enemy_offset)
}

fn set_alch_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::ACID_SPRAY => q,
                    AbilityId::UNSTABLE_CONCOCTION | AbilityId::UNSTABLE_CONCOCTION_THROW => w,
                    AbilityId::CORROSIVE_WEAPONRY => e,
                    AbilityId::CHEMICAL_RAGE => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn acid_spray_physical_dot_armor_reduction_and_pierces_bkb() {
    let mut f = alch_arena(300);
    set_alch_skills(&mut f, 15, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Give foe Debuff Immunity: Acid Spray Physical DoT pierces BKB, armor reduction does not.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();

    let armor_before = stats_of(&f.world, f.foe).armor;
    let hp_before = f.hp(f.foe);
    let foe_pos = f.world.pos(f.foe).unwrap();
    f.cast(0, 0, Target::Pos(foe_pos));
    f.step(35);
    assert!(
        f.world.has_effect(f.foe, EffectId::ACID_SPRAY),
        "Acid Spray debuff stays dormant on BKB'd enemy"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).armor,
        armor_before,
        "Dota 7.42a: Acid Spray armor reduction must NOT pierce Debuff Immunity"
    );
    assert!(
        f.hp(f.foe) < hp_before,
        "Acid Spray Physical DoT must damage BKB'd enemy"
    );
    // Once Debuff Immunity expires, Acid Spray armor reduction applies.
    f.world
        .take_modifier(f.foe, ModifierKind::SpellImmunity, Some(f.foe));
    f.world.refresh_stats();
    assert_eq!(
        stats_of(&f.world, f.foe).armor,
        armor_before - Fixed::from_int(6),
        "Acid Spray rank 4 must reduce enemy armor by 6 once Debuff Immunity ends"
    );
}

#[test]
fn unstable_concoction_brew_throw_scaling_and_self_detonation() {
    let mut f = alch_arena(400);
    set_alch_skills(&mut f, 20, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    // Start brewing W (slot 1), wait 3.0s (90 ticks), then throw via slot 5.
    f.cast(0, 1, Target::None);
    f.step(2);
    assert!(f.world.is_brewing_concoction(f.hero));
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed.to_int(),
        336, // 290 * 1.16 (move_speed 16% at rank 4)
        "Unstable Concoction brew must grant bonus move speed"
    );
    f.step(88);
    let hp_before = f.hp(f.foe);
    f.cast(0, 5, Target::Unit(wire_id(f.foe)));
    f.step(25);
    assert!(!f.world.is_brewing_concoction(f.hero));
    assert!(
        f.hp(f.foe) < hp_before,
        "Thrown Unstable Concoction must deal Physical damage"
    );
    assert!(
        f.world.held(f.foe),
        "Thrown Unstable Concoction must stun target"
    );

    // Self-detonation after 5.5s (165 ticks) if unthrown.
    f.world.refresh_cooldowns(f.hero, false);
    let self_hp_before = f.hp(f.hero);
    f.cast(0, 1, Target::None);
    f.step(170);
    assert!(
        !f.world.is_brewing_concoction(f.hero),
        "Unthrown Concoction must finish after 5.5s"
    );
    assert!(
        f.hp(f.hero) < self_hp_before,
        "Unthrown Concoction must self-damage Alchemist"
    );
    assert!(
        f.world.held(f.hero),
        "Unthrown Concoction must self-stun Alchemist"
    );
}

#[test]
fn corrosive_weaponry_stacks_slow_damage_cut_and_break() {
    let mut f = alch_arena(120);
    set_alch_skills(&mut f, 10, 0, 0, 4, 0);
    let ms_before = stats_of(&f.world, f.foe).move_speed.to_int();
    let dmg_before = stats_of(&f.world, f.foe).damage;
    let amp_before = stats_of(&f.world, f.foe).physical_amp_bp;

    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(40);
    assert!(
        f.world.has_effect(f.foe, EffectId::CORROSIVE_WEAPONRY),
        "Corrosive Weaponry must apply on attack"
    );
    assert!(
        stats_of(&f.world, f.foe).move_speed.to_int() < ms_before,
        "Corrosive Weaponry must slow target"
    );
    assert!(
        stats_of(&f.world, f.foe).damage < dmg_before,
        "Corrosive Weaponry must reduce outgoing attack damage via outgoing_attack_pct"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).physical_amp_bp,
        amp_before,
        "Corrosive Weaponry must NOT reduce Physical spell damage (physical_amp_bp)"
    );
}

#[test]
fn berserk_potion_shard_friendly_only_dispel_and_buff() {
    let mut f = alch_arena(350);
    set_alch_skills(&mut f, 15, 0, 0, 0, 0);
    grant_shard(&mut f.world, f.hero);

    // Must reject enemy target!
    let bad_order = Order::Cast {
        slot: bota_proto::AbilitySlot(3),
        target: Target::Unit(wire_id(f.foe)),
    };
    assert!(
        f.world.validate_order(SlotId(0), None, &bad_order).is_err(),
        "Berserk Potion must reject enemy targets"
    );

    // Self-cast applies Basic Dispel + AS + MS + HP regen.
    let slow_mod = ModifierKind::StatMod {
        effect: EffectId::SLOWED,
        stackable: false,
        delta: StatDelta {
            move_speed_pct: -40,
            ..StatDelta::ZERO
        },
        flags: ModFlags::NONE,
    };
    f.world.put_modifier(
        f.hero,
        Modifier::new(slow_mod, Some(f.foe), None, Some(120)),
    );
    f.world.refresh_stats();
    let as_before = stats_of(&f.world, f.hero).attack_speed;
    f.cast(0, 3, Target::Unit(wire_id(f.hero)));
    f.step(12);
    assert!(
        !f.world.has_effect(f.hero, EffectId::SLOWED),
        "Berserk Potion must apply Basic Dispel"
    );
    assert!(
        f.world.has_effect(f.hero, EffectId::BERSERK_POTION),
        "Berserk Potion buff must apply to ally/self"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).attack_speed,
        as_before + Fixed::from_int(50),
        "Berserk Potion must grant +50 attack speed"
    );
}

#[test]
fn chemical_rage_dispel_bat_regen_movespeed_and_l20_talent() {
    let mut f = alch_arena(400);
    set_alch_skills(&mut f, 20, 0, 0, 0, 3);
    let slow_mod = ModifierKind::StatMod {
        effect: EffectId::SLOWED,
        stackable: false,
        delta: StatDelta {
            move_speed_pct: -50,
            ..StatDelta::ZERO
        },
        flags: ModFlags::NONE,
    };
    f.world.put_modifier(
        f.hero,
        Modifier::new(slow_mod, Some(f.foe), None, Some(120)),
    );
    f.world.refresh_stats();

    assert_eq!(stats_of(&f.world, f.hero).attack_time, 1700, "BAT 1.7 s");
    f.cast(0, 4, Target::None);
    f.step(3);
    assert!(
        !f.world.has_effect(f.hero, EffectId::SLOWED),
        "Chemical Rage must apply Basic Dispel"
    );
    assert!(f.world.has_effect(f.hero, EffectId::CHEMICAL_RAGE));
    assert_eq!(
        stats_of(&f.world, f.hero).attack_time,
        1000,
        "Level 3 Chemical Rage must set BAT to 1.0s (1000ms)"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed.to_int(),
        330, // 290 + 40 (bonus_movespeed at rank 3), the slow dispelled
        "Level 3 Chemical Rage grants +40 move speed"
    );

    // L20R talent (slot 5) reduces BAT by -0.1s -> 900ms.
    grant_talent(&mut f.world, f.hero, 5);
    assert_eq!(
        stats_of(&f.world, f.hero).attack_time,
        900,
        "L20R talent must reduce Level 3 Chemical Rage BAT to 0.9s (900ms)"
    );
}

#[test]
fn goblins_greed_kill_stacks_bounty_rune_multiplier_and_break() {
    let mut f = alch_arena(500);
    set_alch_skills(&mut f, 15, 0, 0, 0, 0);

    // Kill two enemy creeps: 1st gives +2 bonus gold, 2nd gives +4 bonus gold.
    let c1 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(100, 0));
    let gold_0 = f.world.seats[0].gold;
    f.world.kill_by_hp_removal(f.hero, c1);
    let gold_1 = f.world.seats[0].gold;
    assert!(
        gold_1 > gold_0,
        "Killing creep must grant bounty + Greevil's Greed bonus"
    );
    assert!(
        f.world.has_effect(f.hero, EffectId::GOBLINS_GREED),
        "Greevil's Greed stack modifier must be active"
    );

    // Bounty Rune gives 2x gold to unbroken Alchemist.
    let gold_before_rune = f.world.seats[0].gold;
    f.world.activate_rune(f.hero, RuneKind::Bounty, 40, false);
    assert_eq!(
        f.world.seats[0].gold - gold_before_rune,
        80,
        "Greevil's Greed must double Bounty Rune gold (40 * 2 = 80)"
    );

    // Break disables Bounty Rune multiplier.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    let gold_broken = f.world.seats[0].gold;
    f.world.activate_rune(f.hero, RuneKind::Bounty, 40, false);
    assert_eq!(
        f.world.seats[0].gold - gold_broken,
        40,
        "Broken Alchemist must only receive normal 1x Bounty Rune gold"
    );

    // ResetHero cleans up Greevil's Greed stacks.
    f.world.cheats = true;
    f.world
        .cheat(SlotId(0), None, Cheat::ResetHero, &mut Vec::new());
    assert!(!f.world.has_effect(f.hero, EffectId::GOBLINS_GREED));
    assert_eq!(rules::TICKS_PER_SECOND, 30);
}

#[test]
fn goblins_greed_scepter_synth_gifting_grants_ally_scepter_and_caster_bonuses() {
    let mut f = alch_arena(800);
    set_alch_skills(&mut f, 15, 0, 0, 0, 0);
    let ally = super::hero_harness::spawn_seated(
        &mut f.world,
        2,
        Team::Radiant,
        HeroId::SVEN,
        f.mid + Vec2::from_ints(200, 0),
    );
    super::hero_harness::give_item(&mut f.world, f.hero, SlotId(0), bota_core::SCEPTER_ITEM);
    f.world.refresh_stats();
    assert!(!f.world.has_scepter(ally));

    // Gift Aghanim's Scepter to ally via Order::Use on item slot 0.
    f.use_item_on(0, 0, ally);
    f.step(5);
    assert!(
        f.world.has_scepter(ally),
        "Gifted Aghanim's Scepter must grant permanent Scepter Blessing to ally"
    );
    assert_eq!(
        f.world.scepter_synth_count(f.hero),
        1,
        "Gifting Scepter must increment ALCHEMIST_SCEPTER_SYNTH counter"
    );
    // Scepter was consumed from slot 0, and Alchemist still gains +20 bonus attack damage from Synth!
    assert!(
        f.world.held_in_bag(f.hero, 0).is_none(),
        "Gifted Aghanim's Scepter must be consumed from Alchemist's inventory"
    );
    let dmg_with_synth = stats_of(&f.world, f.hero).damage;
    // Compare against Broken Alchemist (Break disables Scepter Synth +20 damage).
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    assert_eq!(
        dmg_with_synth - stats_of(&f.world, f.hero).damage,
        20,
        "Scepter Synth must grant +20 bonus attack damage per gifted Scepter (disabled by Break)"
    );
    f.step(65);

    // Creep kill awards base Greevil's Greed (+2) + Scepter Synth (+3) = +5 bonus gold!
    let c1 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(100, 0));
    f.world.bounty.insert(
        c1,
        crate::game::Bounty {
            gold: bota_core::GoldRange::exactly(0),
            bonus: 0,
            team: 0,
            xp: 0,
        },
    );
    let gold_before = f.world.seats[0].gold;
    f.world.kill_by_hp_removal(f.hero, c1);
    assert_eq!(
        f.world.seats[0].gold - gold_before,
        5,
        "1 gifted Scepter must add +3 Greevil's Greed gold on top of +2 base (+5 total)"
    );
}

#[test]
fn greed_pays_only_base_bounty_and_grants_no_stacks_for_enemy_illusions() {
    let mut f = alch_arena(300);
    f.world.make_rune_illusions(f.foe);
    let illusion = f
        .world
        .entities
        .iter()
        .find(|&unit| f.world.wears_illusion(unit))
        .unwrap();
    let gold = f.world.seats[0].gold;
    let damage = stats_of(&f.world, f.hero).damage;
    f.world.kill_by_hp_removal(f.hero, illusion);
    assert!(!f.world.alive(illusion));
    assert_eq!(f.world.seats[0].gold - gold, 2);
    assert!(!f.world.has_effect(f.hero, EffectId::GOBLINS_GREED));
    assert_eq!(stats_of(&f.world, f.hero).damage, damage);
}

#[test]
fn dead_alchemist_receives_only_the_team_bounty_rune_award() {
    let mut f = alch_arena(300);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LION, (100, 100));
    f.world.bury(vec![(f.hero, None)], &mut Vec::new());
    assert!(!f.world.alive(f.hero));
    let gold = f.world.seats[0].gold;
    f.world.activate_rune(ally, RuneKind::Bounty, 40, false);
    assert_eq!(f.world.seats[0].gold - gold, 40);
}

#[test]
fn goblins_greed_refuses_gifting_borrowed_foreign_scepter() {
    let mut f = alch_arena(800);
    set_alch_skills(&mut f, 15, 0, 0, 0, 0);
    let ally = super::hero_harness::spawn_seated(
        &mut f.world,
        2,
        Team::Radiant,
        HeroId::SVEN,
        f.mid + Vec2::from_ints(200, 0),
    );
    super::hero_harness::give_item(&mut f.world, f.hero, SlotId(2), bota_core::SCEPTER_ITEM);
    f.world.refresh_stats();
    let order = Order::Use {
        slot: bota_proto::ItemSlot(0),
        target: Target::Unit(wire_id(ally)),
    };
    assert_eq!(
        f.world.validate_order(SlotId(0), None, &order),
        Err(bota_proto::RejectReason::ItemRestricted),
        "borrowed Scepter must fail validate_order"
    );
    let view = f.world.view(Team::Radiant);
    let player = view.player(SlotId(0)).expect("alchemist player");
    let ctx = bota_client_core::order_legality::OrderContext::new(
        &view,
        player,
        f.world.map,
        f.world.rules,
        bota_core::Catalogue::FULL,
        false,
    );
    assert_eq!(
        ctx.check(None, order, false),
        bota_client_core::order_legality::Verdict::Illegal(
            bota_proto::RejectReason::ItemRestricted
        ),
        "order_legality must refuse gifting borrowed Scepter"
    );
    assert!(
        !f.world.begin_item(f.hero, 0, Target::Unit(wire_id(ally))),
        "begin_item must refuse consuming a borrowed Scepter"
    );
    assert!(!f.world.has_scepter(ally));
    assert_eq!(f.world.scepter_synth_count(f.hero), 0);
    assert!(f.world.held_in_bag(f.hero, 0).is_some());
}

#[test]
fn goblins_greed_allows_self_consuming_scepter() {
    let mut f = alch_arena(800);
    set_alch_skills(&mut f, 15, 0, 0, 0, 0);
    super::hero_harness::give_item(&mut f.world, f.hero, SlotId(0), bota_core::SCEPTER_ITEM);
    f.world.refresh_stats();
    assert!(!f.world.upgrades_of(f.hero).scepter_blessing);
    f.use_item_on(0, 0, f.hero);
    f.step(5);
    assert!(f.world.upgrades_of(f.hero).scepter_blessing);
    assert!(f.world.has_scepter(f.hero));
    assert_eq!(f.world.scepter_synth_count(f.hero), 1);
    assert!(f.world.held_in_bag(f.hero, 0).is_none());
}

#[test]
fn unstable_concoction_respects_break_and_lotus_reflection_for_corrosive_weaponry() {
    use super::hero_harness::give_item;
    use bota_proto::ItemId;

    let ab_slot = |world: &World, unit: Entity, id: AbilityId| -> u8 {
        world
            .abilities
            .get(unit)
            .expect("abilities")
            .slots
            .iter()
            .position(|s| s.id == id)
            .expect("ability slot") as u8
    };

    // 1. Broken Alchemist's thrown Unstable Concoction must not apply Corrosive Weaponry.
    let mut f = alch_arena(400);
    set_alch_skills(&mut f, 12, 0, 4, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, Some(f.hero), None, Some(300)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();
    let brew_slot = ab_slot(&f.world, f.hero, AbilityId::UNSTABLE_CONCOCTION);
    f.cast(0, brew_slot, Target::None);
    f.step(75);
    assert!(
        !f.has_effect(f.foe, EffectId::CORROSIVE_WEAPONRY),
        "setup: foe must not carry Corrosive Weaponry before concoction throw"
    );
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(120)),
    );
    f.world.refresh_stats();
    let throw_slot = ab_slot(&f.world, f.hero, AbilityId::UNSTABLE_CONCOCTION_THROW);
    f.cast(0, throw_slot, Target::Unit(wire_id(f.foe)));
    f.step(30);
    assert!(
        f.world.wears(f.foe, ModifierKind::Stunned),
        "setup: Unstable Concoction must still land and stun foe"
    );
    assert!(
        !f.has_effect(f.foe, EffectId::CORROSIVE_WEAPONRY),
        "Broken Alchemist must not apply Corrosive Weaponry via Unstable Concoction"
    );

    // 2. Lotus-reflected Unstable Concoction from a hero without Corrosive Weaponry must not
    // apply Corrosive Weaponry to Alchemist.
    let mut g = alch_arena(400);
    set_alch_skills(&mut g, 12, 0, 4, 4, 0);
    g.world.put_modifier(
        g.hero,
        Modifier::new(ModifierKind::Disarmed, Some(g.hero), None, Some(300)),
    );
    g.world.put_modifier(
        g.foe,
        Modifier::new(ModifierKind::Disarmed, Some(g.foe), None, Some(300)),
    );
    g.world.refresh_stats();
    let brew_slot = ab_slot(&g.world, g.hero, AbilityId::UNSTABLE_CONCOCTION);
    g.cast(0, brew_slot, Target::None);
    g.step(75);
    give_item(&mut g.world, g.foe, SlotId(1), ItemId::LOTUS_ORB);
    g.use_item_on(1, 0, g.foe);
    g.step(2);
    assert!(g.has_effect(g.foe, EffectId::LOTUS_ORB_ACTIVE));
    let throw_slot = ab_slot(&g.world, g.hero, AbilityId::UNSTABLE_CONCOCTION_THROW);
    g.cast(0, throw_slot, Target::Unit(wire_id(g.foe)));
    g.step(40);
    assert!(
        g.world.wears(g.hero, ModifierKind::Stunned),
        "setup: Lotus-reflected Unstable Concoction must land and stun Alchemist"
    );
    assert!(
        !g.has_effect(g.hero, EffectId::CORROSIVE_WEAPONRY),
        "Lotus reflector without Corrosive Weaponry must not apply Corrosive Weaponry to Alchemist"
    );
}
