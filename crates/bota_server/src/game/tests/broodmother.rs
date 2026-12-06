//! Broodmother (`npc_dota_hero_broodmother`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use crate::game::{Command, Dispel, DispelPower, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, stats_of,
};

const INSATIABLE_HUNGER: u8 = 0;
const SPIN_WEB: u8 = 1;
const STICKY_SNARE: u8 = 3;
const SPAWN_SPIDERLINGS: u8 = 4;

fn brood_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::BROODMOTHER, enemy_offset)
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
fn broodmother_l1_stats_and_spiders_milk_innate_heal_and_break() {
    let mut fx = brood_fixture(300);
    fx.step(2);

    let s = stats_of(&fx.world, fx.hero);
    assert_eq!(s.move_speed, Fixed::from_int(285));
    assert_eq!(s.attack_range, Fixed::from_int(175));

    // Damage Broodmother, then kill an enemy hero nearby -> Spider's Milk heals over 3s.
    fx.world.health.get_mut(fx.hero).expect("hp").hp = Fixed::from_int(200);
    let hp_before = fx.hp(fx.hero);
    fx.world.health.get_mut(fx.foe).expect("hp").hp = Fixed::from_int(1);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 100);
    fx.step(40);
    assert!(
        fx.has_effect(fx.hero, EffectId::SPIDERS_MILK_HEAL),
        "Spider's Milk should apply heal-over-time on nearby enemy death"
    );
    assert!(
        fx.hp(fx.hero) > hp_before,
        "Spider's Milk should restore HP"
    );

    // Let the undispellable 3s heal expire, then verify Break suppresses Spider's Milk.
    fx.step(60);
    assert!(!fx.has_effect(fx.hero, EffectId::SPIDERS_MILK_HEAL));
    let foe2 = fx.spawn_seated(2, Team::Dire, HeroId::LION, (200, 0));
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, foe2, 60);
    fx.world.health.get_mut(foe2).expect("hp").hp = Fixed::from_int(1);
    push_attack_hit(&mut fx.world, fx.hero, foe2, 100);
    fx.step(5);
    assert!(
        !fx.has_effect(fx.hero, EffectId::SPIDERS_MILK_HEAL),
        "Break should suppress Spider's Milk"
    );
}

#[test]
fn broodmother_insatiable_hunger_damage_lifesteal_shard_ramp_and_bat_talent() {
    let mut fx = brood_fixture(150);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 0, 0, 0, 1]);

    let s_before = stats_of(&fx.world, fx.hero);
    fx.cast(0, INSATIABLE_HUNGER, Target::None);
    fx.step(10);
    let s_during = stats_of(&fx.world, fx.hero);
    assert!(
        fx.has_effect(fx.hero, EffectId::INSATIABLE_HUNGER),
        "Insatiable Hunger buff should be active"
    );
    assert_eq!(
        s_during.damage,
        s_before.damage + s_before.damage * 70 / 100
    );
    assert_eq!(s_during.lifesteal_pct, 100, "lifesteal_pct 100 at rank 4");

    // L10L (+20% lifesteal) and L25R (-0.15s BAT).
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
    );
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(7),
        },
    );
    fx.world.refresh_cooldowns(fx.hero, false);
    fx.cast(0, INSATIABLE_HUNGER, Target::None);
    fx.step(10);
    let s_tal = stats_of(&fx.world, fx.hero);
    assert_eq!(s_tal.lifesteal_pct, 120, "L10L adds 20% lifesteal");
    assert_eq!(s_tal.attack_time, s_before.attack_time - 150);

    // Shard ramps +4 percentage points every 1s while Insatiable Hunger is active.
    grant_shard(&mut fx.world, fx.hero);
    let dmg_start = stats_of(&fx.world, fx.hero).damage;
    fx.step(65);
    let dmg_later = stats_of(&fx.world, fx.hero).damage;
    assert!(
        dmg_later == s_before.damage + s_before.damage * 78 / 100,
        "Shard should ramp Insatiable Hunger damage: start={dmg_start}, later={dmg_later}"
    );
}

#[test]
fn broodmother_spin_web_charges_eviction_free_pathing_and_fixed_move_speed() {
    let mut fx = brood_fixture(600);
    fx.set_level_and_skills(fx.hero, 25, [0, 1, 0, 0, 0, 1]);

    let pos = fx.pos(fx.hero);
    // Cast 4 times with Refresh at level 1 (max webs = 3): oldest evicted!
    for i in 0..4 {
        fx.world.refresh_cooldowns(fx.hero, false);
        fx.cast(
            0,
            SPIN_WEB,
            Target::Pos(Vec2 {
                x: pos.x + rules::units(i * 100),
                y: pos.y,
            }),
        );
        fx.step(15);
    }
    let web_count = fx
        .world
        .broodmother
        .webs
        .iter()
        .filter(|w| w.owner == fx.hero)
        .count();
    assert_eq!(web_count, 3, "Level 1 Spin Web must cap at 3 webs");

    // Standing inside web grants SPIN_WEB with unobstructed movement and bonus MS.
    let s_full = stats_of(&fx.world, fx.hero);
    assert!(fx.has_effect(fx.hero, EffectId::SPIN_WEB));
    assert!(
        s_full.unobstructed_movement,
        "Spin Web must grant free pathing"
    );
    let ms_full_hp = s_full.move_speed;
    assert!(s_full.turn_rate > bota_core::heroes::broodmother::BROODMOTHER.turn_rate);

    fx.world.health.get_mut(fx.hero).expect("hp").hp = Fixed::from_int(100);
    fx.step(3);
    assert_eq!(stats_of(&fx.world, fx.hero).move_speed, ms_full_hp);

    let web = fx.world.broodmother.webs[0];
    let order = Order::Cast {
        slot: AbilitySlot(0),
        target: Target::None,
    };
    fx.world.advance_trusted(&[Command {
        slot: SlotId(0),
        unit: Some(wire_id(web.entity)),
        order,
        queue: false,
        seq: 0,
    }]);
    fx.step(2);
    assert!(!fx.world.entities.contains(web.entity));
    assert_eq!(fx.world.broodmother.webs.len(), 2);
    let remote = pos + Vec2::from_ints(2000, 0);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SPIN_WEB), Target::Pos(remote))
    );
    assert_eq!(fx.world.broodmother.webs.last().unwrap().center, remote);
}

fn bite_test_attack(fx: &mut HeroTestFixture) -> i32 {
    fx.world
        .perform_instant_attack(crate::game::InstantAttackSpec {
            damage_override: Some(100),
            can_miss: false,
            ..crate::game::InstantAttackSpec::with_procs(fx.hero, fx.foe)
        });
    fx.world
        .step()
        .iter()
        .find_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                source: Some(source),
                target,
                amount,
                kind: bota_proto::DamageKind::Physical,
                inflictor: None,
                ..
            } if source == wire_id(fx.hero) && target == wire_id(fx.foe) => Some(amount),
            _ => None,
        })
        .expect("Broodmother's physical attack lands")
}

#[test]
fn broodmother_incapacitating_bite_slow_blind_bonus_dmg_and_break() {
    let mut fx = brood_fixture(150);
    fx.set_level_and_skills(fx.hero, 15, [0, 0, 4, 0, 0, 1]);
    for unit in [fx.hero, fx.foe] {
        fx.world.set_order(unit, crate::game::UnitOrder::Stand);
    }
    let before = stats_of(&fx.world, fx.foe);
    let damage_after_armor = |damage| {
        super::hero_harness::reported_damage(
            damage,
            bota_proto::DamageKind::Physical,
            before.armor,
            0,
        )
    };

    let own = super::support::next_innate_block(&fx.world, fx.foe);
    assert_eq!(bite_test_attack(&mut fx), damage_after_armor(100 - own));
    assert!(fx.has_effect(fx.foe, EffectId::INCAPACITATING_BITE));
    let marked = stats_of(&fx.world, fx.foe);
    // Pudge 280 MS, bonus_movespeed -30 at rank 4.
    assert!(
        (marked.move_speed - Fixed::from_int(196)).abs().raw <= 4,
        "Incapacitating Bite slows 30%: {:?}",
        marked.move_speed
    );
    assert_eq!(marked.blind, bota_core::Odds::percent(60));
    let own = super::support::next_innate_block(&fx.world, fx.foe);
    assert_eq!(bite_test_attack(&mut fx), damage_after_armor(112 - own));

    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    let own = super::support::next_innate_block(&fx.world, fx.foe);
    assert_eq!(bite_test_attack(&mut fx), damage_after_armor(100 - own));
    assert!(!fx.has_effect(fx.foe, EffectId::INCAPACITATING_BITE));
    assert_eq!(stats_of(&fx.world, fx.foe).blind, before.blind);
}

fn assert_snare_slot(fx: &HeroTestFixture) {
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
            AbilityId::INSATIABLE_HUNGER,
            AbilityId::SPIN_WEB,
            AbilityId::INCAPACITATING_BITE,
            AbilityId::STICKY_SNARE,
            AbilityId::SPAWN_SPIDERLINGS,
        ]
    );
}

fn hide_snare_target(fx: &mut HeroTestFixture) {
    fx.world.all_vision = false;
    fx.world.set_order(fx.foe, crate::game::UnitOrder::Stand);
    fx.world.cancel_action(fx.foe);
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::RuneInvisibility,
        fx.foe,
        300,
    );
    fx.step(bota_core::INVISIBILITY_FADE_TICKS + 1);
    assert!(stats_of(&fx.world, fx.foe).hides);
    assert!(!fx.world.shows(Team::Radiant, fx.foe));
}

#[test]
fn broodmother_scepter_sticky_snare_arms_roots_dots_and_cap() {
    let mut fx = brood_fixture(300);
    fx.set_level_and_skills(fx.hero, 10, [0, 1, 0, 0, 0, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(2);
    assert_snare_slot(&fx);
    assert!(
        !fx.world
            .begin_ability(fx.hero, AbilitySlot(STICKY_SNARE), snare_at(fx.pos(fx.foe)))
    );
    fx.cast(0, SPIN_WEB, Target::Pos(fx.mid));
    fx.step(15);

    hide_snare_target(&mut fx);

    // Place snare directly on foe's position: does not trigger during 2s formation_delay.
    let foe_pos = fx.pos(fx.foe);
    fx.cast(0, STICKY_SNARE, snare_at(foe_pos));
    fx.step(30);
    assert!(
        !fx.has_effect(fx.foe, EffectId::STICKY_SNARE_ROOT),
        "Snare must not trigger before formation_delay finishes"
    );

    let hp_before = fx.hp(fx.foe);
    let second = fx.spawn_seated(2, Team::Dire, HeroId::LION, (450, 400));
    fx.step(40);
    assert!(fx.world.rooted(fx.foe));
    assert!(stats_of(&fx.world, fx.foe).hides);
    assert!(fx.world.shows(Team::Radiant, fx.foe));
    assert!(
        fx.world
            .sticky_snare_sights()
            .any(|(team, at, ..)| { team == Team::Radiant && at == fx.pos(fx.foe) })
    );
    assert!(!fx.world.rooted(second));
    fx.world.transform.get_mut(second).unwrap().pos = foe_pos + Vec2::from_ints(0, 150);
    fx.step(1);
    assert!(fx.world.rooted(second));
    fx.step(43);
    assert!(fx.hp(fx.foe) < hp_before);

    // Cap enforcement at MAX_SNARES_PER_OWNER = 5.
    let far = fx.pos(fx.hero) + Vec2::from_ints(-400, 0);
    for _ in 0..7 {
        fx.world.refresh_cooldowns(fx.hero, false);
        fx.cast(0, STICKY_SNARE, snare_at(far));
        fx.step(10);
    }
    let snare_count = fx
        .world
        .broodmother
        .snares
        .iter()
        .filter(|s| s.owner == fx.hero)
        .count();
    assert_eq!(snare_count, 5, "Sticky Snare must be capped at 5 per owner");
}

#[test]
fn broodmother_spawn_spiderlings_nuke_summons_spiderites_cap_lotus_bkb_and_reset() {
    let mut fx = brood_fixture(400);
    fx.set_level_and_skills(fx.hero, 20, [0, 0, 0, 0, 3, 1]);

    // 7.42 BKB: Spawn Spiderlings Magical nuke still hits BKB'd enemy.
    give_item(&mut fx.world, fx.foe, SlotId(1), bkb_id());
    fx.use_item(1, 0, Target::None);
    fx.step(2);
    assert!(fx.world.is_debuff_immune(fx.foe));
    let bkb_hp_before = fx.hp(fx.foe);
    fx.cast(0, SPAWN_SPIDERLINGS, Target::Unit(wire_id(fx.foe)));
    fx.step(30);
    assert!(
        fx.hp(fx.foe) < bkb_hp_before,
        "7.42 BKB: Magical Spawn Spiderlings nuke should hit BKB'd enemy"
    );

    let mod_list = fx.world.modifiers.get(fx.foe).unwrap();
    for effect in [
        EffectId::SPAWN_SPIDERLINGS,
        EffectId::SPAWN_SPIDERLINGS_SLOW,
    ] {
        let held = mod_list
            .active()
            .find(|held| held.kind.effect_id() == effect)
            .unwrap();
        assert!(crate::game::modifier_suppressed_by_immunity(held, true));
    }

    // Single Lotus Orb reflection reflects Spawn Spiderlings projectile back onto Broodmother.
    fx.world.refresh_cooldowns(fx.hero, false);
    give_item(&mut fx.world, fx.foe, SlotId(1), lotus_id());
    fx.use_item_on(1, 1, fx.foe);
    fx.step(2);
    let brood_hp_before = fx.hp(fx.hero);
    fx.cast(0, SPAWN_SPIDERLINGS, Target::Unit(wire_id(fx.foe)));
    fx.step(30);
    assert!(
        brood_hp_before - fx.hp(fx.hero) > Fixed::from_int(250),
        "Lotus Orb must reflect Spawn Spiderlings back onto Broodmother"
    );

    // Killing a marked enemy spawns 6 Spiderlings at level 3.
    let victim = fx.spawn_seated(2, Team::Dire, HeroId::LION, (300, 0));
    fx.world.health.get_mut(victim).expect("hp").hp = Fixed::from_int(50);
    fx.world.refresh_cooldowns(fx.hero, false);
    fx.cast(0, SPAWN_SPIDERLINGS, Target::Unit(wire_id(victim)));
    fx.step(30);
    let spiders: Vec<_> = fx
        .world
        .timed_summons
        .0
        .iter()
        .filter(|s| s.owner == fx.hero && s.ability == AbilityId::SPAWN_SPIDERLINGS)
        .map(|s| s.entity)
        .collect();
    assert_eq!(
        spiders.len(),
        6,
        "Level 3 Spawn Spiderlings should spawn 6 Spiderlings"
    );

    // A Spiderling with no earlier hit on the victim spawns another Spiderling (325 HP, patch 7.36+).
    let spiderling = spiders[0];
    let victim2 = fx.spawn_seated(3, Team::Dire, HeroId::LION, (360, 0));
    fx.world.health.get_mut(victim2).expect("hp").hp = Fixed::from_int(1);
    push_attack_hit(&mut fx.world, spiderling, victim2, 50);
    fx.step(2);
    let spawned_spiders: Vec<_> = fx
        .world
        .timed_summons
        .0
        .iter()
        .filter(|s| s.owner == fx.hero && s.ability == AbilityId::SPAWN_SPIDERLINGS)
        .map(|s| s.entity)
        .collect();
    assert_eq!(
        spawned_spiders.len(),
        7,
        "Spiderling should spawn on debuffed death"
    );
    let newest = spawned_spiders
        .into_iter()
        .find(|u| !spiders.contains(u))
        .expect("newly spawned spiderling");
    assert_eq!(
        stats_of(&fx.world, newest).max_hp.to_int(),
        325,
        "Spiderling-mark kill must spawn a 325-HP Spiderling rather than a 120-HP Spiderite"
    );

    fx.set_level_and_skills(fx.hero, 20, [1, 1, 0, 0, 3, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    fx.world.refresh_cooldowns(fx.hero, false);
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(SPIN_WEB), Target::Pos(fx.mid))
    );
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(STICKY_SNARE), snare_at(fx.mid))
    );
    assert!(
        fx.world
            .begin_ability(fx.hero, AbilitySlot(INSATIABLE_HUNGER), Target::None)
    );
    assert_eq!(fx.world.broodmother.webs.len(), 1);
    assert_eq!(fx.world.broodmother.snares.len(), 1);
    assert_eq!(
        fx.world
            .death_prophet
            .charges
            .iter()
            .filter(|c| c.owner == fx.hero)
            .count(),
        2
    );
    assert_eq!(
        fx.world.remaining_charges(fx.hero, AbilityId::SPIN_WEB),
        Some(2)
    );
    assert_eq!(
        fx.world.remaining_charges(fx.hero, AbilityId::STICKY_SNARE),
        Some(1)
    );
    assert_eq!(fx.world.broodmother.active_hungers.len(), 1);

    // ResetHero cleans up Broodmother state.
    fx.world.cheats = true;
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::ResetHero, &mut Vec::new());
    assert!(fx.world.broodmother.webs.is_empty());
    assert!(fx.world.broodmother.snares.is_empty());
    assert!(
        !fx.world
            .death_prophet
            .charges
            .iter()
            .any(|c| c.owner == fx.hero)
    );
    assert!(fx.world.broodmother.active_hungers.is_empty());
}

fn snare_at(at: Vec2) -> Target {
    Target::Vector {
        start: at + Vec2::from_ints(0, -180),
        end: at + Vec2::from_ints(0, 180),
    }
}

#[test]
fn spiders_milk_matches_controlled_kill_and_pays_each_half_second() {
    let mut fx = brood_fixture(450);
    let friend = fx.spawn_seated(2, Team::Radiant, HeroId::LION, (300, 50));
    let spider = fx.world.spawn_timed_summon(
        fx.hero,
        AbilityId::SPAWN_SPIDERLINGS,
        &bota_core::heroes::broodmother::SPIDERLING_UNITS[0],
        fx.mid + Vec2::from_ints(800, 100),
        600,
        None,
        8,
    );
    fx.world.health.get_mut(fx.foe).unwrap().hp = Fixed::ONE;
    push_attack_hit(&mut fx.world, friend, fx.foe, 50);
    assert!(!fx.has_effect(fx.hero, EffectId::SPIDERS_MILK_HEAL));
    let victim = fx.spawn_seated(3, Team::Dire, HeroId::LION, (430, 80));
    let amount = stats_of(&fx.world, victim).max_hp.to_int() * 3 / 100;
    fx.world.health.get_mut(victim).unwrap().hp = Fixed::ONE;
    push_attack_hit(&mut fx.world, spider, victim, 50);
    for recipient in [fx.hero, spider] {
        let mods = fx.world.modifiers.get(recipient).unwrap();
        let milk = mods
            .active()
            .find(|m| m.kind.effect_id() == EffectId::SPIDERS_MILK_HEAL)
            .unwrap();
        assert!(matches!(milk.kind, ModifierKind::Periodic {
            interval_ticks: 15, amount: each, is_heal: true, ..
        } if each == amount));
    }
    assert!(!fx.has_effect(friend, EffectId::SPIDERS_MILK_HEAL));
}

#[test]
fn milk_tests_the_controlled_killer_distance_before_the_corpse_heal_radius() {
    let mut fx = brood_fixture(2200);
    let spider_near = fx.world.spawn_timed_summon(
        fx.hero,
        AbilityId::SPAWN_SPIDERLINGS,
        &bota_core::heroes::broodmother::SPIDERLING_UNITS[0],
        fx.mid + Vec2::from_ints(875, 0),
        600,
        None,
        8,
    );
    // 1. Killer at 875 (<= 900 from Brood) kills victim at 950 (> 900 from Brood, 75 from spider):
    //    Milk activates (controlled killer is within 900 of Brood), healing spider_near (within 900
    //    of corpse) while Brood herself is outside the 900 corpse heal AoE.
    let far_corpse = fx.spawn_seated(2, Team::Dire, HeroId::LION, (950, 0));
    fx.world.health.get_mut(far_corpse).unwrap().hp = Fixed::ONE;
    push_attack_hit(&mut fx.world, spider_near, far_corpse, 50);
    assert!(fx.has_effect(spider_near, EffectId::SPIDERS_MILK_HEAL));
    assert!(!fx.has_effect(fx.hero, EffectId::SPIDERS_MILK_HEAL));

    // 2. Killer at 950 (> 900 from Brood) kills victim at 850 (<= 900 from Brood):
    //    Controlled killer is outside 900u of Broodmother, so Spider's Milk must NOT trigger!
    let spider_far = fx.world.spawn_timed_summon(
        fx.hero,
        AbilityId::SPAWN_SPIDERLINGS,
        &bota_core::heroes::broodmother::SPIDERLING_UNITS[0],
        fx.mid + Vec2::from_ints(950, 0),
        600,
        None,
        8,
    );
    let near_corpse = fx.spawn_seated(3, Team::Dire, HeroId::SVEN, (850, 0));
    fx.world.health.get_mut(near_corpse).unwrap().hp = Fixed::ONE;
    push_attack_hit(&mut fx.world, spider_far, near_corpse, 50);
    assert!(!fx.has_effect(fx.hero, EffectId::SPIDERS_MILK_HEAL));
    assert!(!fx.has_effect(spider_far, EffectId::SPIDERS_MILK_HEAL));

    // 3. Killer at 875 (<= 900 from Brood) kills victim at 850 (<= 900 from both):
    //    Both Broodmother and spider_near receive Spider's Milk.
    let shared_corpse = fx.spawn_seated(4, Team::Dire, HeroId::AXE, (850, 0));
    fx.world.health.get_mut(shared_corpse).unwrap().hp = Fixed::ONE;
    push_attack_hit(&mut fx.world, spider_near, shared_corpse, 50);
    assert!(fx.has_effect(fx.hero, EffectId::SPIDERS_MILK_HEAL));
    assert!(fx.has_effect(spider_near, EffectId::SPIDERS_MILK_HEAL));
}

#[test]
fn spinners_snare_catches_meepo_clones_and_tempest_double() {
    let mut fx = brood_fixture(4000);
    fx.set_level_and_skills(fx.hero, 10, [0, 1, 0, 0, 0, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(2);
    fx.cast(0, SPIN_WEB, Target::Pos(fx.mid));
    fx.step(15);
    let meepo = fx.spawn_seated(3, Team::Dire, HeroId::MEEPO, (-2500, 2500));
    fx.set_level_and_skills(meepo, 20, [0, 0, 0, 0, 1, 3, 1]);
    let arc = fx.spawn_seated(5, Team::Dire, HeroId::ARC_WARDEN, (2500, 2500));
    fx.set_level_and_skills(arc, 25, [1, 1, 1, 1, 3]);
    fx.step(1);
    let at = fx.pos(arc) + Vec2::from_ints(200, 0);
    assert!(fx.world.begin_ability(arc, AbilitySlot(4), Target::Pos(at)));
    for _ in 0..60 {
        if !fx.world.arc_warden.doubles.is_empty() {
            break;
        }
        fx.step(1);
    }
    let double = fx.world.arc_warden.doubles.first().expect("a double").body;
    let clone = fx
        .world
        .linked_members(meepo)
        .next()
        .expect("a Meepo clone");
    let line = fx.mid + Vec2::from_ints(300, 0);
    fx.cast(0, STICKY_SNARE, snare_at(line));
    fx.step(75);
    for (body, offset) in [(clone, -60), (double, 60)] {
        assert!(!fx.world.rooted(body));
        fx.world.transform.get_mut(body).unwrap().pos = line + Vec2::from_ints(0, offset);
    }
    fx.step(2);
    assert!(fx.world.rooted(clone), "a Meepo clone springs the web line");
    assert!(fx.world.rooted(double), "a Tempest Double springs it too");
    assert!(!fx.world.rooted(meepo), "the main Meepo stands far off");
    let sighted: Vec<Vec2> = fx
        .world
        .sticky_snare_sights()
        .filter(|&(team, ..)| team == Team::Radiant)
        .map(|(_, at, ..)| at)
        .collect();
    assert!(sighted.contains(&fx.pos(clone)));
    assert!(sighted.contains(&fx.pos(double)));
}

#[test]
fn spinners_snare_catches_and_reveals_shadow_demons_copy_of_an_enemy_hero() {
    let mut fx = brood_fixture(4000);
    fx.set_level_and_skills(fx.hero, 10, [0, 1, 0, 0, 0, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(2);
    fx.cast(0, SPIN_WEB, Target::Pos(fx.mid));
    fx.step(15);
    let line = fx.mid + Vec2::from_ints(300, 0);
    fx.cast(0, STICKY_SNARE, snare_at(line));
    let demon = fx.spawn_seated(3, Team::Dire, HeroId::SHADOW_DEMON, (600, 0));
    let template = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (650, 100));
    fx.set_level_and_skills(demon, 6, [1, 0, 0, 0, 0, 0]);
    fx.world.settle();
    let disruption = super::hero_harness::projected_slot(&fx.world, demon, AbilityId::DISRUPTION);
    assert!(
        fx.world
            .begin_ability(demon, disruption, Target::Unit(wire_id(template)))
    );
    fx.step(105);
    let copy = fx
        .world
        .illusion
        .iter()
        .find(|(_, illusion)| illusion.owner() == demon && illusion.of == template)
        .map(|(unit, _)| unit)
        .expect("Disruption copied the enemy Sven");
    fx.world.all_vision = false;
    super::support::put_from(
        &mut fx.world,
        copy,
        ModifierKind::RuneInvisibility,
        copy,
        300,
    );
    fx.step(bota_core::INVISIBILITY_FADE_TICKS + 1);
    assert!(stats_of(&fx.world, copy).hides);
    assert!(!fx.world.shows(Team::Radiant, copy));

    fx.world.transform.get_mut(copy).unwrap().pos = line;
    fx.step(1);

    // Spinner's Snare only triggers on real heroes (and clones/Tempest Double), never illusions.
    assert!(!fx.world.rooted(copy));
    assert!(!fx.world.shows(Team::Radiant, copy));
    assert!(
        !fx.world
            .sticky_snare_sights()
            .any(|(team, at, ..)| team == Team::Radiant && at == fx.pos(copy))
    );
}
