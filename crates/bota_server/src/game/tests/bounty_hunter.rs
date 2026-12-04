//! Bounty Hunter (`npc_dota_hero_bounty_hunter`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{AbilityId, EffectId, Fixed, HeroId, Order, TalentSlot, Target, Team, Vec2};

use super::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Entity, GoldPool, Modifier, World, wire_id};

fn bh_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::BOUNTY_HUNTER, enemy_offset)
}

fn set_bh_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::SHURIKEN_TOSS => q,
                    AbilityId::JINADA => w,
                    AbilityId::SHADOW_WALK => e,
                    AbilityId::TRACK => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn slot_of(world: &World, unit: Entity, id: AbilityId) -> u8 {
    world
        .abilities
        .get(unit)
        .and_then(|b| b.slots.iter().position(|s| s.id == id))
        .expect("ability slot") as u8
}

fn grant_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn bounty_hunter_l1_stats_match_replay_and_generic_l10_damage_talent() {
    let mut f = bh_arena(400);
    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.move_speed, Fixed::from_int(325));
    assert_eq!(st.max_mana, Fixed::from_int(315));
    // `AttackDamageMin` 33 + 21 base agility (primary).
    assert_eq!(st.damage, 54, "L1 BH damage");

    // L10L generic talent: special_bonus_attack_damage_30 (+30 damage).
    let dmg_before = st.damage;
    grant_talent(&mut f.world, f.hero, 0);
    assert_eq!(stats_of(&f.world, f.hero).damage, dmg_before + 30);
}

#[test]
fn shuriken_toss_damage_slow_bounce_to_tracked_linkens_and_scepter() {
    let mut f = bh_arena(350);
    set_bh_skills(&mut f, 18, 4, 4, 0, 3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.refresh_stats();

    let hero_p = f.pos(f.hero);
    let creep = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: hero_p.x + Fixed::from_int(300),
            y: hero_p.y,
        },
    );
    // Place foe 400u beyond creep, and Track foe so Shuriken bounces from creep to foe!
    let foe_pos = Vec2 {
        x: f.pos(f.hero).x + Fixed::from_int(700),
        y: f.pos(f.hero).y,
    };
    f.world.transform.get_mut(f.foe).expect("tf").pos = foe_pos;

    let r_slot = slot_of(&f.world, f.hero, AbilityId::TRACK);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert!(f.world.has_effect(f.foe, EffectId::BOUNTY_HUNTER_TRACK));

    // Cast Shuriken Toss on creep -> hits creep and bounces to Tracked foe.
    let q_slot = slot_of(&f.world, f.hero, AbilityId::SHURIKEN_TOSS);
    let hp_creep0 = f.hp(creep);
    let hp_foe0 = f.hp(f.foe);
    f.cast(0, q_slot, Target::Unit(wire_id(creep)));
    f.step(40);
    assert!(
        f.hp(creep) < hp_creep0,
        "Shuriken must damage primary target"
    );
    assert!(
        f.hp(f.foe) < hp_foe0,
        "Shuriken must bounce to nearby Tracked enemy"
    );

    // Linken's Sphere blocks primary Shuriken Toss.
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world.transform.get_mut(f.foe).expect("tf").pos = Vec2 {
        x: f.pos(f.hero).x + Fixed::from_int(350),
        y: f.pos(f.hero).y,
    };
    give_spell_block(&mut f.world, f.foe);
    let hp_blocked = f.hp(f.foe);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    f.step(30);
    assert!(
        f.hp(f.foe) >= hp_blocked,
        "Linken's must block primary Shuriken (hp {} < {})",
        f.hp(f.foe).to_int(),
        hp_blocked.to_int()
    );

    // Scepter (7.42a): cooldown stays 5s + applies Jinada damage and gold steal on Shuriken Toss.
    grant_scepter(&mut f.world, f.hero);
    assert_eq!(
        f.world
            .ability_cooldown(f.hero, AbilityId::SHURIKEN_TOSS, 4),
        5 * rules::TICKS_PER_SECOND
    );
    f.world.seats[1].earn_gold(500, GoldPool::Unreliable);
    let bh_gold0 = f.world.seats[0].gold;
    let foe_gold0 = f.world.seats[1].gold;
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    f.step(30);
    assert!(
        f.world.seats[0].gold > bh_gold0 && f.world.seats[1].gold < foe_gold0,
        "Scepter Shuriken Toss must apply Jinada gold steal"
    );
}

#[test]
fn jinada_autocast_gold_steal_break_and_l25_no_cooldown() {
    let mut f = bh_arena(120);
    set_bh_skills(&mut f, 25, 0, 4, 0, 0);
    f.world.seats[1].earn_gold(500, GoldPool::Unreliable);

    let bh_gold0 = f.world.seats[0].gold;
    let foe_gold0 = f.world.seats[1].gold;
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(30);

    // L4 Jinada steals 36 unreliable gold.
    assert_eq!(f.world.seats[0].gold - bh_gold0, 36);
    assert_eq!(foe_gold0 - f.world.seats[1].gold, 36);
    // Jinada went on 3s cooldown.
    let cd = f
        .world
        .abilities
        .get(f.hero)
        .and_then(|b| b.slots.iter().find(|s| s.id == AbilityId::JINADA))
        .map_or(0, |s| s.cooldown);
    assert!(cd > 0, "Jinada should be on cooldown after proc");

    // L25L talent (slot 6): Jinada has 0 cooldown.
    grant_talent(&mut f.world, f.hero, 6);
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::JINADA, 4),
        0,
        "L25 talent must set Jinada cooldown to 0"
    );
    // L20L talent (slot 4): +50 Jinada gold steal (36 -> 86).
    grant_talent(&mut f.world, f.hero, 4);
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.foe);
    let bh_gold1 = f.world.seats[0].gold;
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(20);
    assert_eq!(f.world.seats[0].gold - bh_gold1, 86);

    // Break suppresses Jinada gold steal.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(120)),
    );
    f.world.refresh_stats();
    let bh_gold2 = f.world.seats[0].gold;
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(30);
    assert_eq!(
        f.world.seats[0].gold, bh_gold2,
        "Break must prevent Jinada gold steal"
    );
}

#[test]
fn shadow_walk_fade_invis_stun_and_shard_friendly_shadow() {
    let mut f = bh_arena(400);
    set_bh_skills(&mut f, 15, 0, 0, 4, 0);
    grant_talent(&mut f.world, f.hero, 3); // L15R: +20% Shadow Walk damage reduction

    let ms0 = stats_of(&f.world, f.hero).move_speed;
    let e_slot = slot_of(&f.world, f.hero, AbilityId::SHADOW_WALK);
    f.cast(0, e_slot, Target::None);
    f.step(2);
    assert!(
        f.world
            .has_effect(f.hero, EffectId::BOUNTY_HUNTER_WIND_WALK),
        "Shadow Walk modifier must apply immediately"
    );
    // Fade time at L4 is 0.25s (~8 ticks). Advance past fade without auto-attacking.
    f.step(12);
    let st_invis = stats_of(&f.world, f.hero);
    assert!(st_invis.hides, "Hero must be invisible after fade time");
    assert!(st_invis.phased, "Shadow Walk must grant phased movement");
    // Level 4 `bonus_move_speed_pct` 18.
    assert_eq!(
        st_invis.move_speed,
        ms0.mul_ratio(118, 100),
        "Shadow Walk must grant bonus MS"
    );

    // Move foe into melee range and attack out of Shadow Walk to break invis and stun target.
    let hp_pos = f.pos(f.hero);
    f.world.transform.get_mut(f.foe).expect("tf").pos = Vec2 {
        x: hp_pos.x + Fixed::from_int(100),
        y: hp_pos.y,
    };
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(25);
    assert!(
        !f.world
            .has_effect(f.hero, EffectId::BOUNTY_HUNTER_WIND_WALK),
        "Attacking must break Shadow Walk"
    );
    assert!(
        f.world.has_effect(f.foe, EffectId::STUNNED),
        "Breaking Shadow Walk with attack must stun target"
    );

    // Shard: -5s Shadow Walk cooldown (15s -> 10s) and unlocks Friendly Shadow (friendly hero only).
    grant_shard(&mut f.world, f.hero);
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::SHADOW_WALK, 4),
        10 * rules::TICKS_PER_SECOND
    );
    let ally = f.world.spawn_hero(
        Team::Radiant,
        Vec2 {
            x: f.pos(f.hero).x - Fixed::from_int(200),
            y: f.pos(f.hero).y,
        },
        bota_proto::SlotId(2),
        HeroId::SVEN,
    );
    f.world.put_modifier(
        ally,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();
    let fs_slot = slot_of(&f.world, f.hero, AbilityId::FRIENDLY_SHADOW);

    // Friendly Shadow must NOT work on enemy hero.
    f.cast(0, fs_slot, Target::Unit(wire_id(f.foe)));
    f.step(5);
    assert!(
        !f.world.has_effect(f.foe, EffectId::BOUNTY_HUNTER_WIND_WALK),
        "Friendly Shadow must reject enemy targets"
    );

    // Friendly Shadow grants invisibility to allied hero.
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.cast(0, fs_slot, Target::Unit(wire_id(ally)));
    f.step(20);
    assert!(
        f.world.has_effect(ally, EffectId::BOUNTY_HUNTER_WIND_WALK),
        "Friendly Shadow must buff allied hero"
    );
    assert!(stats_of(&f.world, ally).hides, "Ally must become invisible");
}

#[test]
fn friendly_shadow_uses_a_ten_second_cooldown_with_max_rank_shadow_walk() {
    let mut f = bh_arena(650);
    set_bh_skills(&mut f, 12, 0, 0, 4, 0);
    grant_shard(&mut f.world, f.hero);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    f.cast_projected(
        f.hero,
        AbilityId::FRIENDLY_SHADOW,
        Target::Unit(wire_id(ally)),
    );

    assert!(f.has_effect(ally, EffectId::BOUNTY_HUNTER_WIND_WALK));
    let slot = usize::from(slot_of(&f.world, f.hero, AbilityId::FRIENDLY_SHADOW));
    let cooldown = f.world.abilities.get(f.hero).unwrap().slots[slot].cooldown;
    assert_eq!(cooldown, 300, "expected 10s");
}

#[test]
fn friendly_shadow_cooldown_scales_with_shadow_walk_rank() {
    let mut f = bh_arena(650);
    grant_shard(&mut f.world, f.hero);
    for (rank, expected_secs) in [(1, 13), (2, 12), (3, 11), (4, 10)] {
        set_bh_skills(&mut f, 12, 0, 0, rank, 0);
        assert_eq!(
            f.world
                .ability_cooldown(f.hero, AbilityId::FRIENDLY_SHADOW, 1),
            expected_secs * rules::TICKS_PER_SECOND,
            "Friendly Shadow at Shadow Walk rank {rank}"
        );
    }
}

#[test]
fn track_pierces_bkb_true_sight_amp_and_kill_gold_plus_big_game_hunter() {
    let mut f = bh_arena(400);
    set_bh_skills(&mut f, 18, 4, 0, 0, 3);
    grant_talent(&mut f.world, f.hero, 2); // L15L: +50 Track gold (240 -> 290 self)
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(900)),
    );
    f.world.refresh_stats();

    // Put BKB (Debuff Immunity) + invisibility on foe; Track must pierce BKB and reveal!
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::BOUNTY_HUNTER_WIND_WALK,
                stackable: false,
                delta: bota_core::StatDelta::ZERO,
                flags: bota_core::ModFlags::DEBUFF_IMMUNE.and(bota_core::ModFlags::INVISIBLE),
            },
            None,
            None,
            Some(600),
        ),
    );
    f.world.refresh_stats();

    let r_slot = slot_of(&f.world, f.hero, AbilityId::TRACK);
    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert!(
        f.world.has_effect(f.foe, EffectId::BOUNTY_HUNTER_TRACK),
        "Track must pierce Debuff Immunity"
    );
    assert!(
        stats_of(&f.world, f.foe).hides && f.world.can_see(Team::Radiant, f.foe),
        "Track must let the casting side see a target that stays invisible"
    );

    // Kill Tracked foe with Shuriken Toss -> verify Track bonus gold + Big Game Hunter +20% bonus!
    f.world.health.get_mut(f.foe).expect("hp").hp = Fixed::from_int(10);
    let gold_before = f.world.seats[0].gold;
    let q_slot = slot_of(&f.world, f.hero, AbilityId::SHURIKEN_TOSS);
    f.cast(0, q_slot, Target::Unit(wire_id(f.foe)));
    f.step(30);
    assert!(!f.world.alive(f.foe), "Foe should die to Shuriken Toss");
    let gold_gained = f.world.seats[0].gold - gold_before;
    // Normal kill bounty + assist gold + 20% Big Game Hunter + 290 Track self gold is > 500g.
    assert!(
        gold_gained > 500,
        "Kill on Tracked hero with Big Game Hunter must grant >500g, got {gold_gained}"
    );
}

#[test]
fn track_pays_unreliable_gold() {
    let reliable = |world: &World, index: usize| {
        let seat = &world.seats[index];
        seat.gold - seat.unreliable_gold()
    };
    let payout = |track: bool| {
        let mut f = bh_arena(400);
        set_bh_skills(&mut f, 18, 4, 0, 0, 3);
        f.spawn_seated(2, Team::Radiant, HeroId::LION, (400, 100));
        let slot = slot_of(&f.world, f.hero, AbilityId::BIG_GAME_HUNTER);
        f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(slot)].level = 0;
        if track {
            let slot = slot_of(&f.world, f.hero, AbilityId::TRACK);
            f.cast(0, slot, Target::Unit(wire_id(f.foe)));
            f.step(15);
            assert!(f.world.has_effect(f.foe, EffectId::BOUNTY_HUNTER_TRACK));
        } else {
            f.step(16);
        }
        for index in [0, 2] {
            f.world.seats[index].earn_gold(200, GoldPool::Reliable);
        }
        let before = [0, 2].map(|index| {
            (
                reliable(&f.world, index),
                f.world.seats[index].unreliable_gold(),
            )
        });
        f.world.kill_by_hp_removal(f.hero, f.foe);
        [0, 2].map(|index| {
            let (reliable_before, unreliable_before) = before[index / 2];
            assert_eq!(reliable(&f.world, index), reliable_before);
            f.world.seats[index].unreliable_gold() - unreliable_before
        })
    };
    let [killer_bounty, ally_bounty] = payout(false);
    let [killer_tracked, ally_tracked] = payout(true);
    assert_eq!(
        [killer_tracked - killer_bounty, ally_tracked - ally_bounty],
        [240, 120],
        "Track credits both the killer and nearby ally"
    );
}

#[test]
fn shuriken_range_scaling_track_preserves_invis_and_big_game_hunter_top3() {
    let mut f = bh_arena(450);
    set_bh_skills(&mut f, 18, 4, 1, 4, 3);
    grant_shard(&mut f.world, f.hero);

    // P1 #1: Shuriken Toss range scales 375/425/475/525 and becomes 600 with Scepter.
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::SHURIKEN_TOSS, 1, false),
        375
    );
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::SHURIKEN_TOSS, 4, false),
        525
    );
    grant_scepter(&mut f.world, f.hero);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::SHURIKEN_TOSS, 4, false),
        600
    );

    // P1 #3: Casting Track or Friendly Shadow while invisible does NOT break Shadow Walk.
    let e_slot = slot_of(&f.world, f.hero, AbilityId::SHADOW_WALK);
    let r_slot = slot_of(&f.world, f.hero, AbilityId::TRACK);
    let fs_slot = slot_of(&f.world, f.hero, AbilityId::FRIENDLY_SHADOW);
    f.cast(0, e_slot, Target::None);
    f.step(15);
    assert!(
        stats_of(&f.world, f.hero).hides,
        "Shadow Walk faded to invis"
    );

    f.cast(0, r_slot, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert!(f.world.has_effect(f.foe, EffectId::BOUNTY_HUNTER_TRACK));
    assert!(
        stats_of(&f.world, f.hero).hides,
        "Casting Track must NOT break Shadow Walk invisibility"
    );

    let ally = f.world.spawn_hero(
        Team::Radiant,
        Vec2 {
            x: f.pos(f.hero).x - Fixed::from_int(200),
            y: f.pos(f.hero).y,
        },
        bota_proto::SlotId(2),
        HeroId::SVEN,
    );
    f.cast(0, fs_slot, Target::Unit(wire_id(ally)));
    f.step(5);
    assert!(
        stats_of(&f.world, f.hero).hides,
        "Casting Friendly Shadow must NOT break Shadow Walk invisibility"
    );

    // P1 #2: Big Game Hunter only triggers on top-3 net worth enemies (not #4).
    for i in 0..3u8 {
        let extra = f.spawn_seated(
            3 + i,
            Team::Dire,
            HeroId::SVEN,
            (800 + i32::from(i) * 100, 0),
        );
        if let Some(seat) = f.world.seats.iter().position(|s| s.unit == Some(extra)) {
            f.world.seats[seat].earn_gold(5000, GoldPool::Reliable);
        }
    }
    // Now f.foe is #4 net worth on Dire (3 richer teammates). Remove Track and verify no +20%.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    f.world.refresh_stats();
    let before: Vec<i32> = f.world.seats.iter().map(|s| s.gold).collect();
    f.world.seats[0].earn_gold(100, GoldPool::Unreliable);
    let gold_before_hook = f.world.seats[0].gold;
    f.world
        .award_bounty_hunter_kill_bonuses(f.foe, f.pos(f.foe), &before);
    assert_eq!(
        f.world.seats[0].gold, gold_before_hook,
        "Big Game Hunter must NOT award +20% on #4 net worth enemy hero"
    );
}

#[test]
fn manual_jinada_waits_for_the_previous_attack_cycle() {
    let mut f = bh_arena(120);
    set_bh_skills(&mut f, 1, 0, 0, 0, 0);
    let slot = bota_proto::AbilitySlot(slot_of(&f.world, f.hero, AbilityId::JINADA));
    let target = Target::Unit(wire_id(f.foe));
    f.order(0, Order::Attack { target });
    for _ in 0..20 {
        let events = f.world.step();
        if events.iter().any(|event| matches!(
            event, crate::game::Event::AttackLaunched { attacker, .. } if *attacker == wire_id(f.hero)
        )) {
            f.world.abilities.get_mut(f.hero).unwrap().slots[usize::from(slot.0)].level = 1;
            assert!(!f.world.begin_ability(f.hero, slot, target));
            assert_eq!(f.world.ability_state(f.hero, slot).unwrap().cooldown, 0);
            return;
        }
    }
    panic!("the normal attack did not launch");
}

/// Gold Bounty Hunter steals with one attack on the foe, its Jinada's autocast as `auto`.
fn jinada_gold_stolen_by_an_attack(auto: bool, silenced: bool) -> i32 {
    let mut f = bh_arena(120);
    set_bh_skills(&mut f, 25, 0, 4, 0, 0);
    f.world.seats[1].earn_gold(500, GoldPool::Unreliable);
    let jinada = slot_of(&f.world, f.hero, AbilityId::JINADA);
    if !auto {
        f.order(
            0,
            Order::ToggleAuto {
                slot: bota_proto::AbilitySlot(jinada),
            },
        );
    }
    if silenced {
        f.world.put_modifier(
            f.hero,
            Modifier::new(
                ModifierKind::Control {
                    control: bota_core::Control::Silence,
                    effect: EffectId::SILENCED,
                },
                None,
                None,
                Some(120),
            ),
        );
        f.world.refresh_stats();
    }
    let before = f.world.seats[0].gold;
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(30);
    f.world.seats[0].gold - before
}

#[test]
fn jinada_procs_only_while_its_autocast_is_on_and_a_silence_does_not_stop_it() {
    assert_eq!(jinada_gold_stolen_by_an_attack(true, false), 36);
    assert_eq!(
        jinada_gold_stolen_by_an_attack(false, false),
        0,
        "with its autocast off Jinada waits for a manual cast"
    );
    assert_eq!(
        jinada_gold_stolen_by_an_attack(true, true),
        36,
        "a silence does not stop an autocast Jinada"
    );
}

#[test]
fn a_lotus_orb_sends_a_shuriken_back_as_the_original_strikes() {
    let mut f = bh_arena(400);
    set_bh_skills(&mut f, 10, 4, 0, 0, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::EchoShell,
            Some(f.foe),
            Some(bota_proto::Inflictor::Item(bota_proto::ItemId::LOTUS_ORB)),
            Some(180),
        ),
    );
    f.world.fill_pools(f.hero);
    let shuriken = Some(bota_proto::Inflictor::Ability(AbilityId::SHURIKEN_TOSS));
    let q = slot_of(&f.world, f.hero, AbilityId::SHURIKEN_TOSS);
    f.cast(0, q, Target::Unit(wire_id(f.foe)));
    let mut struck = Vec::new();
    for _ in 0..90 {
        for event in f.world.step() {
            if let bota_proto::EventKind::Damaged {
                target, inflictor, ..
            } = event.kind()
                && inflictor == shuriken
            {
                struck.push(target);
            }
        }
    }
    assert!(
        struck.contains(&wire_id(f.foe)),
        "the shuriken strikes the Lotus holder"
    );
    assert!(
        struck.contains(&wire_id(f.hero)),
        "and the reflected one strikes Bounty Hunter"
    );
}
