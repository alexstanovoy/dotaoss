//! Oracle (`npc_dota_hero_oracle`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, Cheat, DamageKind, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot,
    Target, Team,
};

use crate::game::{Hit, wire_id};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, stats_of};

const FORTUNES_END: u8 = 0;
const FATES_EDICT: u8 = 1;
const PURIFYING_FLAMES: u8 = 2;
const RAIN_OF_DESTINY: u8 = 3;
const FALSE_PROMISE: u8 = 5;

fn oracle_fixture(enemy_offset: i32) -> HeroTestFixture {
    let mut fx = HeroTestFixture::new(HeroId::ORACLE, enemy_offset);
    fx.world.cheats = true;
    fx
}

#[test]
fn oracle_l1_stats_and_prognosticate_innate() {
    let mut fx = oracle_fixture(400);
    fx.step(2);
    let st = stats_of(&fx.world, fx.hero);
    assert_eq!(st.move_speed, Fixed::from_int(295));
    assert_eq!(st.attack_range, Fixed::from_int(625));
    assert_eq!(st.attributes.strength.to_int(), 20);
    assert_eq!(st.attributes.agility.to_int(), 15);
    assert_eq!(st.attributes.intelligence.to_int(), 26);
    assert!(fx.has_effect(fx.hero, EffectId::ORACLE_PROGNOSTICATE));
}

#[test]
fn fortunes_end_channels_scales_root_dispels_enemy_buffs_and_allied_debuffs() {
    let mut fx = oracle_fixture(400);
    fx.set_level_and_skills(fx.hero, 10, [4, 0, 0, 0, 0, 0, 1]);

    fx.world.apply_ability_mod(
        fx.foe,
        ModifierKind::Hastened { pct: 20 },
        Some(fx.foe),
        AbilityId::FORTUNES_END,
        Some(300),
    );
    fx.world.apply_ability_mod(
        fx.hero,
        ModifierKind::StatMod {
            effect: EffectId::NIGHT_STALKER_VOID,
            delta: bota_core::StatDelta {
                move_speed_pct: -30,
                ..bota_core::StatDelta::ZERO
            },
            flags: bota_core::ModFlags::NONE,
            stackable: false,
        },
        Some(fx.foe),
        AbilityId::VOID,
        Some(300),
    );

    // Disarm foe so it doesn't kill Oracle during the two 2.5s channels.
    fx.world.apply_ability_mod(
        fx.foe,
        ModifierKind::Disarmed,
        Some(fx.hero),
        AbilityId::FATES_EDICT,
        Some(300),
    );
    let foe_hp_before = fx.hp(fx.foe);
    fx.cast(0, FORTUNES_END, Target::Unit(wire_id(fx.foe)));
    fx.step(110);

    assert!(
        fx.hp(fx.foe) < foe_hp_before,
        "Fortune's End must deal Magical damage"
    );
    assert!(
        fx.has_effect(fx.foe, EffectId::ORACLE_FORTUNES_END),
        "enemy must be rooted"
    );
    assert!(
        !fx.has_effect(fx.foe, EffectId::HASTENED),
        "must Basic Dispel enemy buffs"
    );

    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    let self_hp = fx.hp(fx.hero);
    fx.cast(0, FORTUNES_END, Target::Unit(wire_id(fx.hero)));
    fx.step(90);
    assert!(
        !fx.has_effect(fx.hero, EffectId::NIGHT_STALKER_VOID),
        "ally Fortune's End must dispel debuffs"
    );
    assert!(
        fx.hp(fx.hero) >= self_hp,
        "ally Fortune's End must not damage ally"
    );
}

#[test]
fn fortunes_end_linkens_and_l25r_constant_purge() {
    let mut fx = oracle_fixture(400);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 0, 0, 0, 0, 1]);
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(7),
        },
    ); // L25R: purge_constantly

    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    fx.step(2);
    fx.cast(0, FORTUNES_END, Target::Unit(wire_id(fx.foe)));
    fx.step(20);
    assert!(
        !fx.has_effect(fx.foe, EffectId::ORACLE_FORTUNES_END),
        "Linken's must block Fortune's End"
    );

    let bag = fx.world.inventory.get(fx.foe).unwrap();
    let linkens = bag
        .slots
        .iter()
        .flatten()
        .find(|item| item.id == ItemId::LINKENS_SPHERE)
        .unwrap();
    assert!(
        linkens.cooldown > 0,
        "the original cast must spend Linken's spell block"
    );

    // Clear only Oracle's cooldown (not foe's Linken's cooldown!) and cast again -> lands + L25R.
    fx.world.abilities.get_mut(fx.hero).unwrap().slots[usize::from(FORTUNES_END)].cooldown = 0;
    fx.cast(0, FORTUNES_END, Target::Unit(wire_id(fx.foe)));
    fx.step(95);
    assert!(fx.has_effect(fx.foe, EffectId::ORACLE_FORTUNES_END));
    fx.world.apply_ability_mod(
        fx.foe,
        ModifierKind::Hastened { pct: 25 },
        Some(fx.foe),
        AbilityId::FORTUNES_END,
        Some(120),
    );
    fx.step(2);
    assert!(
        !fx.has_effect(fx.foe, EffectId::HASTENED),
        "L25R constant purge must continuously dispel enemy buffs while rooted"
    );
}

#[test]
fn fates_edict_disarms_enemy_only_and_grants_ally_100_mr_without_disarm() {
    let mut fx = oracle_fixture(400);
    fx.set_level_and_skills(fx.hero, 7, [0, 4, 0, 0, 0, 0, 1]);

    let foe_mr_before = stats_of(&fx.world, fx.foe).magic_resist_bp;
    fx.cast(0, FATES_EDICT, Target::Unit(wire_id(fx.foe)));
    fx.step(15);
    let foe_st = stats_of(&fx.world, fx.foe);
    assert!(fx.has_effect(fx.foe, EffectId::ORACLE_FATES_EDICT));
    assert!(fx.world.disarmed(fx.foe), "Fate's Edict must disarm enemy");
    assert_eq!(
        foe_st.magic_resist_bp, foe_mr_before,
        "7.33+ Fate's Edict must NOT grant magic resistance to enemies"
    );

    // Disarm foe so auto-attacks don't distort ally heal check.
    fx.world.apply_ability_mod(
        fx.foe,
        ModifierKind::Disarmed,
        Some(fx.hero),
        AbilityId::FATES_EDICT,
        Some(120),
    );
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    fx.cast(0, FATES_EDICT, Target::Unit(wire_id(ally)));
    fx.step(15);
    let ally_st = stats_of(&fx.world, ally);
    assert!(fx.has_effect(ally, EffectId::ORACLE_FATES_EDICT_RESISTANCE));
    assert!(
        !fx.world.disarmed(ally),
        "7.33+ Fate's Edict must NOT disarm allies"
    );
    assert_eq!(
        ally_st.magic_resist_bp,
        rules::NOMINAL_BP,
        "Fate's Edict must grant 100% magic resistance to allies"
    );
}

#[test]
fn purifying_flames_damages_and_heals_non_lethal_on_ally_and_l15l_enemy_amp() {
    let mut fx = oracle_fixture(400);
    fx.set_level_and_skills(fx.hero, 15, [0, 0, 4, 0, 0, 0, 1]);

    // Disarm foe so auto-attacks don't distort ally heal check.
    fx.world.apply_ability_mod(
        fx.foe,
        ModifierKind::Disarmed,
        Some(fx.hero),
        AbilityId::FATES_EDICT,
        Some(120),
    );
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    fx.world.health.get_mut(ally).unwrap().hp = Fixed::from_int(50);
    fx.cast(0, PURIFYING_FLAMES, Target::Unit(wire_id(ally)));
    fx.step(6);
    assert!(
        fx.world.alive(ally),
        "Purifying Flames must be non-lethal on allies"
    );
    assert!(fx.hp(ally) >= Fixed::from_int(1));
    assert!(fx.has_effect(ally, EffectId::ORACLE_PURIFYING_FLAMES));
    fx.step(60);
    assert!(
        fx.hp(ally) > Fixed::from_int(50),
        "Purifying Flames regen must heal ally back up"
    );

    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    let hp_before = fx.hp(fx.foe);
    fx.cast(0, PURIFYING_FLAMES, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    let dmg_base = hp_before - fx.hp(fx.foe);
    assert!(dmg_base > Fixed::ZERO);

    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(2),
        },
    ); // L15L: +25% enemy damage
    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::Refresh,
        },
    );
    fx.world.health.get_mut(fx.foe).unwrap().hp = hp_before;
    fx.cast(0, PURIFYING_FLAMES, Target::Unit(wire_id(fx.foe)));
    fx.step(10);
    let dmg_talented = hp_before - fx.hp(fx.foe);
    assert!(
        dmg_talented > dmg_base,
        "L15L must amplify Purifying Flames enemy damage"
    );
}

#[test]
fn rain_of_destiny_shard_heals_allies_damages_enemies_and_shifts_heal_amp() {
    let mut fx = oracle_fixture(250);
    fx.set_level_and_skills(fx.hero, 10, [0, 0, 0, 0, 0, 0, 1]);
    grant_shard(&mut fx.world, fx.hero);
    fx.step(2);

    fx.world.apply_ability_mod(
        fx.foe,
        ModifierKind::Disarmed,
        Some(fx.hero),
        AbilityId::FATES_EDICT,
        Some(120),
    );
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(200);
    let foe_hp_before = fx.hp(fx.foe);
    let mid = fx.pos(fx.hero);
    fx.cast(0, RAIN_OF_DESTINY, Target::Pos(mid));
    fx.step(40);

    assert!(fx.has_effect(fx.hero, EffectId::ORACLE_RAIN_OF_DESTINY));
    assert!(fx.has_effect(fx.foe, EffectId::ORACLE_RAIN_OF_DESTINY));
    assert!(
        fx.hp(fx.hero) > Fixed::from_int(200),
        "Rain of Destiny must heal allies"
    );
    assert!(
        fx.hp(fx.foe) < foe_hp_before,
        "Rain of Destiny must damage enemies"
    );
    // Rain of Destiny `heal_amp` 15: more healing on allies, less on enemies.
    assert_eq!(stats_of(&fx.world, fx.hero).restoration_bp, 11_500);
    assert_eq!(stats_of(&fx.world, fx.foe).restoration_bp, 8_500);
}

#[test]
fn diviners_deck_scepter_draws_and_rotates_tarot_cards() {
    let mut fx = oracle_fixture(400);
    fx.set_level_and_skills(fx.hero, 12, [0, 0, 0, 0, 0, 0, 1]);
    grant_scepter(&mut fx.world, fx.hero);
    let tick_order_draws = |fx: &HeroTestFixture| {
        fx.world
            .rng
            .global_draws()
            .nth(crate::game::Purpose::TickOrder as usize)
            .expect("tick-order stream")
    };
    let before = tick_order_draws(&fx);
    fx.step(3);

    let (cur, next) = fx
        .world
        .oracle_diviners_deck_cards(fx.hero)
        .expect("Diviner's Deck must activate with Scepter");
    assert_ne!(cur, next, "next Tarot Card must be known and distinct");
    assert!(fx.has_effect(fx.hero, crate::game::systems::deck_card_effect(cur)));

    fx.world.oracle.decks[0].ticks_left = 1;
    fx.step(1);
    let (new_cur, new_next) = fx.world.oracle_diviners_deck_cards(fx.hero).expect("deck");
    assert_eq!(new_cur, next);
    assert_ne!(new_cur, new_next);
    assert_eq!(tick_order_draws(&fx), before + 4);
}

#[test]
fn false_promise_strong_dispels_delays_damage_doubles_heals_and_resolves_cleanly() {
    let mut fx = oracle_fixture(400);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 0, 0, 3, 1]);
    fx.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(0),
        },
    ); // L10L: +8 armor

    // Disarm foe so auto-attacks don't distort ally heal check.
    fx.world.apply_ability_mod(
        fx.foe,
        ModifierKind::Disarmed,
        Some(fx.hero),
        AbilityId::FATES_EDICT,
        Some(120),
    );
    // Disarm foe so only the explicit 500 Pure hit is delayed during False Promise.
    fx.world.apply_ability_mod(
        fx.foe,
        ModifierKind::Disarmed,
        Some(fx.hero),
        AbilityId::FATES_EDICT,
        Some(400),
    );
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    assert_eq!(
        fx.world
            .ability_cast_range(fx.hero, AbilityId::FALSE_PROMISE, 1, true),
        800
    );
    assert_eq!(
        fx.world
            .ability_cast_range(fx.hero, AbilityId::FALSE_PROMISE, 3, true),
        900
    );

    fx.world.apply_ability_mod(
        ally,
        ModifierKind::Stunned,
        Some(fx.foe),
        AbilityId::STORM_BOLT,
        Some(120),
    );
    let armor_before = stats_of(&fx.world, ally).armor;
    fx.world.health.get_mut(ally).unwrap().hp = Fixed::from_int(300);
    fx.cast(0, FALSE_PROMISE, Target::Unit(wire_id(ally)));
    fx.step(12);
    assert!(fx.has_effect(ally, EffectId::ORACLE_FALSE_PROMISE));
    assert!(
        !fx.has_effect(ally, EffectId::STUNNED),
        "False Promise must Strong Dispel"
    );
    assert!(stats_of(&fx.world, ally).armor >= armor_before + Fixed::from_int(8));

    // Deal 500 lethal damage during False Promise -> HP stays frozen.
    let hp_at_fp = fx.hp(ally).to_int();
    fx.world.hits.push_back(Hit::spell(
        Some(fx.foe),
        None,
        ally,
        500,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    fx.step(2);
    assert!(
        fx.world.alive(ally),
        "damage must be delayed during False Promise"
    );
    assert_eq!(fx.hp(ally).to_int(), hp_at_fp);

    // Heal 350 during False Promise -> doubled to 700, net = +200 -> survives > 450 HP!
    crate::game::systems::restoration::heal_from(
        None,
        ally,
        Fixed::from_int(350),
        None,
        &fx.world.stats,
        &mut fx.world.health,
        &mut fx.world.modifiers,
    );
    assert_eq!(
        fx.hp(ally).to_int(),
        hp_at_fp,
        "healing must also be delayed during False Promise"
    );

    fx.step(305);
    assert!(!fx.has_effect(ally, EffectId::ORACLE_FALSE_PROMISE));
    assert!(
        fx.world.alive(ally),
        "2x delayed heal (700) > 500 damage must save ally"
    );
    assert!(fx.hp(ally) > Fixed::from_int(450));
}

#[test]
fn false_promise_kills_on_expiry_when_delayed_damage_exceeds_heals() {
    let mut fx = oracle_fixture(400);
    fx.set_level_and_skills(fx.hero, 6, [0, 0, 0, 0, 0, 1, 1]);

    // Disarm foe so auto-attacks don't distort ally heal check.
    fx.world.apply_ability_mod(
        fx.foe,
        ModifierKind::Disarmed,
        Some(fx.hero),
        AbilityId::FATES_EDICT,
        Some(120),
    );
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    fx.world.health.get_mut(ally).unwrap().hp = Fixed::from_int(250);
    fx.cast(0, FALSE_PROMISE, Target::Unit(wire_id(ally)));
    fx.step(12);

    fx.world.hits.push_back(Hit::spell(
        Some(fx.foe),
        None,
        ally,
        800,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    fx.step(2);
    assert!(
        fx.world.alive(ally),
        "ally must survive during False Promise"
    );

    fx.step(220);
    assert!(
        !fx.world.alive(ally),
        "ally must die on False Promise expiry when net damage >= HP"
    );
}

#[test]
fn oracle_reset_hero_clears_runtime_state() {
    let mut fx = oracle_fixture(300);
    fx.set_level_and_skills(fx.hero, 12, [0, 0, 0, 0, 0, 2, 1]);
    grant_shard(&mut fx.world, fx.hero);
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(3);
    let pos = fx.pos(fx.hero);
    fx.cast(0, RAIN_OF_DESTINY, Target::Pos(pos));
    fx.cast(0, FALSE_PROMISE, Target::Unit(wire_id(fx.hero)));
    fx.step(15);
    assert!(!fx.world.owned_effects.records.rain_zones.is_empty());
    assert!(fx.has_effect(fx.hero, EffectId::ORACLE_FALSE_PROMISE));

    fx.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    fx.step(2);
    assert!(fx.world.owned_effects.records.rain_zones.is_empty());
    assert!(fx.world.oracle.false_promises.is_empty());
    assert!(fx.world.oracle.decks.is_empty());
}

#[test]
fn drafted_fates_edict_casts_from_the_projected_slot() {
    let mut ad = HeroTestFixture::drafted(
        [
            AbilityId::RAZE_NEAR,
            AbilityId::FATES_EDICT,
            AbilityId::PURIFYING_FLAMES,
        ],
        AbilityId::FALSE_PROMISE,
    );
    ad.order(
        0,
        Order::Cheat {
            cheat: Cheat::Levels { count: 29 },
        },
    );
    ad.world.transform.get_mut(ad.foe).unwrap().pos = ad.mid + bota_proto::Vec2::from_ints(400, 0);
    let slot = ad.projected_slot(AbilityId::FATES_EDICT);
    ad.draft_order(Order::Learn { slot });
    ad.cast_hero_projected(AbilityId::FATES_EDICT, Target::Unit(wire_id(ad.foe)));
    ad.step(15);
    assert!(ad.has_effect(ad.foe, EffectId::ORACLE_FATES_EDICT));
}

#[test]
fn prognosticate_matches_spawned_power_runes_and_reveals_roshan_timer_to_its_team() {
    use bota_proto::{EventKind, ObjectiveKind, ObjectiveSet};
    let mut config = super::runes::rune_config(&[Team::Radiant, Team::Dire]);
    config.picks[0].hero = HeroId::ORACLE;
    config.rules.objectives = ObjectiveSet::NONE.with(ObjectiveKind::Roshan);
    let mut world = crate::game::World::for_match(&config, config.rng());

    for minute in [6, 8, 10, 12, 14, 16] {
        let predicted = world.view(Team::Radiant).predicted_power_rune;
        assert!(predicted.is_some());
        assert_eq!(world.view(Team::Dire).predicted_power_rune, None);
        assert_eq!(world.view_full().predicted_power_rune, predicted);
        let events = super::runes::step_at_minute(&mut world, minute, 0);
        let spawned = events.iter().find_map(|event| match event.kind() {
            EventKind::RuneSpawned { kind, at } if bota_core::POWER_ROTATION.has(kind) => Some(at),
            _ => None,
        });
        assert_eq!(predicted, spawned, "power rune at minute {minute}");
    }

    let roshan = world.lairs[0].unit.unwrap();
    world.bury_lair(roshan, Some(world.seats[0].team));
    let respawn_at = world.lairs[0].respawn_at;
    assert!(respawn_at > world.clock());
    assert_eq!(
        world.view(Team::Radiant).lairs[0].predicted_respawn_at,
        Some(respawn_at)
    );
    assert_eq!(world.view(Team::Dire).lairs[0].predicted_respawn_at, None);
    assert_eq!(
        world.view_full().lairs[0].predicted_respawn_at,
        Some(respawn_at)
    );
}

#[test]
fn fortunes_end_dispels_an_enemy_cyclone_before_damage_resolves() {
    let mut fx = oracle_fixture(150);
    fx.set_level_and_skills(fx.hero, 10, [4, 0, 0, 0, 0, 0, 1]);
    give_item(&mut fx.world, fx.foe, SlotId(1), ItemId::CYCLONE);
    fx.use_item_on(1, 0, fx.foe);
    fx.step(3);
    assert!(fx.world.is_cycloned(fx.foe));
    // Dota 7.40+ (`COMB-20`): direct targeting of a Cycloned unit is rejected, while AoE splash
    // around a neighboring target (here self, 150u away) still dispels Cyclone before damage.
    assert!(
        fx.world
            .check_order(
                SlotId(0),
                None,
                &Order::Cast {
                    slot: bota_proto::AbilitySlot(FORTUNES_END),
                    target: Target::Unit(wire_id(fx.foe)),
                },
                false,
            )
            .is_err()
    );
    let before = fx.hp(fx.foe);
    fx.cast_hero_projected(AbilityId::FORTUNES_END, Target::Unit(wire_id(fx.hero)));
    fx.step(8);
    fx.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    fx.step(10);
    assert!(!fx.world.is_cycloned(fx.foe));
    assert!(fx.has_effect(fx.foe, EffectId::ORACLE_FORTUNES_END));
    assert!(fx.hp(fx.foe) < before);
}

#[test]
fn reflected_fortunes_end_consumes_only_the_recipient_linkens() {
    let mut fx = oracle_fixture(150);
    fx.set_level_and_skills(fx.hero, 10, [4, 0, 0, 0, 0, 0, 1]);
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::LINKENS_SPHERE);
    for unit in [fx.hero, fx.foe] {
        fx.world.apply_ability_mod(
            unit,
            ModifierKind::EchoShell,
            Some(unit),
            AbilityId::FORTUNES_END,
            Some(300),
        );
    }
    fx.cast_hero_projected(AbilityId::FORTUNES_END, Target::Unit(wire_id(fx.foe)));
    fx.step(100);
    let bag = fx.world.inventory.get(fx.hero).unwrap();
    let linkens = bag
        .slots
        .iter()
        .flatten()
        .find(|item| item.id == ItemId::LINKENS_SPHERE)
        .unwrap();
    assert!(linkens.cooldown > 0);
    assert!(fx.has_effect(fx.foe, EffectId::ORACLE_FORTUNES_END));
    assert!(!fx.has_effect(fx.hero, EffectId::ORACLE_FORTUNES_END));
}

fn promise_with_lethal_damage() -> (HeroTestFixture, crate::game::Entity, u32) {
    let mut fx = oracle_fixture(1500);
    fx.set_level_and_skills(fx.hero, 8, [0, 0, 0, 0, 0, 1, 1]);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    fx.cast_hero_projected(AbilityId::FALSE_PROMISE, Target::Unit(wire_id(ally)));
    fx.step(12);
    fx.world.hits.push_back(Hit::spell(
        Some(fx.foe),
        None,
        ally,
        1200,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    ));
    fx.step(1);
    let left = fx
        .world
        .modifiers
        .get(ally)
        .unwrap()
        .active()
        .find(|held| held.kind.effect_id() == EffectId::ORACLE_FALSE_PROMISE)
        .and_then(|held| held.ticks_left)
        .unwrap();
    (fx, ally, left)
}

#[test]
fn false_promise_settlement_respects_shallow_grave() {
    let (mut fx, ally, left) = promise_with_lethal_damage();
    fx.step(left - 5);
    let dazzle = fx.spawn_seated(3, Team::Radiant, HeroId::DAZZLE, (310, 0));
    assert!(
        fx.world
            .cast_shallow_grave(dazzle, 0, Target::Unit(wire_id(ally)))
    );
    fx.step(5);
    assert!(fx.world.alive(ally));
    assert!(fx.has_effect(ally, EffectId::SHALLOW_GRAVE));
    assert_eq!(fx.hp(ally), Fixed::ONE);
    assert!(fx.world.oracle.false_promises.is_empty());
}

#[test]
fn false_promise_waits_for_hidden_target_to_return() {
    let (mut fx, ally, left) = promise_with_lethal_damage();
    fx.step(left - 5);
    fx.world.apply_ability_mod(
        ally,
        ModifierKind::MantaPhase,
        Some(ally),
        AbilityId::FALSE_PROMISE,
        Some(15),
    );
    fx.step(5);
    assert!(fx.world.alive(ally));
    assert!(!fx.has_effect(ally, EffectId::ORACLE_FALSE_PROMISE));
    assert_eq!(fx.world.oracle.false_promises.len(), 1);
    fx.step(10);
    assert!(!fx.world.alive(ally));
    assert!(fx.world.oracle.false_promises.is_empty());
}

#[test]
fn delayed_allied_flames_cannot_kill_at_promise_expiry() {
    let mut fx = oracle_fixture(1500);
    fx.set_level_and_skills(fx.hero, 12, [0, 0, 4, 0, 0, 2, 1]);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    fx.world.health.get_mut(ally).unwrap().hp = Fixed::from_int(50);
    fx.cast_hero_projected(AbilityId::FALSE_PROMISE, Target::Unit(wire_id(ally)));
    fx.step(12);
    fx.cast_hero_projected(AbilityId::PURIFYING_FLAMES, Target::Unit(wire_id(ally)));
    fx.step(11);
    fx.world.dispel(
        ally,
        crate::game::Dispel::Buffs,
        crate::game::DispelPower::Basic,
    );
    fx.step(300);
    assert!(fx.world.alive(ally));
    assert!(fx.hp(ally) < Fixed::from_int(50));
}

fn oracle_with_card(card: u8) -> HeroTestFixture {
    let mut fx = oracle_fixture(2000);
    grant_scepter(&mut fx.world, fx.hero);
    fx.step(1);
    let deck = &mut fx.world.oracle.decks[0];
    deck.next_card = card;
    deck.ticks_left = 1;
    fx.step(1);
    fx
}

#[test]
fn the_fool_scales_bounty_rune_gold() {
    use crate::game::systems::CARD_THE_FOOL;
    let mut fx = oracle_with_card(CARD_THE_FOOL);
    let before = fx.world.seats[0].gold;
    fx.world
        .activate_rune(fx.hero, bota_proto::RuneKind::Bounty, 50, false);
    assert_eq!(fx.world.seats[0].gold - before, 100);
}

#[test]
fn the_world_grants_intelligence_derived_magic_resistance() {
    use crate::game::systems::CARD_THE_WORLD;
    let baseline = oracle_fixture(2000);
    let before = stats_of(&baseline.world, baseline.hero);
    let fx = oracle_with_card(CARD_THE_WORLD);
    let after = stats_of(&fx.world, fx.hero);
    // 7.42: 0.125% magic resistance a point of intelligence, of the unfloored attribute.
    let from_intelligence = |int: Fixed| (int * Fixed::from_ratio(25, 2)).to_int();
    assert_eq!(
        after.magic_resist_bp - before.magic_resist_bp,
        from_intelligence(after.attributes.intelligence)
            - from_intelligence(before.attributes.intelligence)
    );
}

#[test]
fn the_lovers_increases_healing_given_to_another_hero() {
    use crate::game::systems::CARD_THE_LOVERS;
    let mut fx = oracle_with_card(CARD_THE_LOVERS);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::SVEN, (200, 0));
    fx.world.health.get_mut(ally).unwrap().hp = Fixed::from_int(200);
    let (healed, _) = fx.world.refill_pools(fx.hero, ally, 100, 0);
    // The Lovers' `heal_amplification` 40.
    assert_eq!(healed, 140);
    assert_eq!(stats_of(&fx.world, fx.hero).outgoing_heal_bp, 14_000);
    assert_eq!(
        stats_of(&fx.world, fx.hero).restoration_bp,
        rules::NOMINAL_BP
    );
}

#[test]
fn promise_banked_healing_cannot_settle_through_ice_blast() {
    let mut fx = oracle_fixture(1500);
    fx.set_level_and_skills(fx.hero, 8, [0, 0, 0, 0, 0, 1, 1]);
    let hero = fx.hero;
    assert!(
        fx.world
            .cast_false_promise(hero, 0, Target::Unit(wire_id(hero)))
    );
    let hp = Fixed::from_int(300);
    fx.world.health.get_mut(hero).unwrap().hp = hp;
    crate::game::systems::restoration::heal_from(
        None,
        hero,
        Fixed::from_int(200),
        None,
        &fx.world.stats,
        &mut fx.world.health,
        &mut fx.world.modifiers,
    );
    let promise = fx
        .world
        .modifiers
        .get_mut(hero)
        .unwrap()
        .0
        .iter_mut()
        .find(|m| m.kind.effect_id() == EffectId::ORACLE_FALSE_PROMISE)
        .unwrap();
    promise.ticks_left = Some(1);
    let since = fx.world.tick;
    super::support::put_on(
        &mut fx.world,
        hero,
        ModifierKind::IceBlast {
            kill_pct: 0,
            dps: 0,
            since,
            damage_amp_bp: rules::NOMINAL_BP,
        },
        30,
    );
    fx.step(1);
    assert_eq!(fx.hp(hero), hp);
    assert!(!fx.has_effect(hero, EffectId::ORACLE_FALSE_PROMISE));
}

#[test]
fn reapers_scythe_during_borrowed_time_banks_promise_healing_and_keeps_aeon_ready() {
    let mut fx = HeroTestFixture::with_foe(HeroId::ORACLE, HeroId::NECROPHOS, 500);
    fx.set_level_and_skills(fx.hero, 8, [0, 0, 0, 0, 0, 1, 1]);
    let ally = fx.spawn_seated(2, Team::Radiant, HeroId::ABADDON, (250, 0));
    give_item(&mut fx.world, ally, SlotId(2), ItemId::AEON_DISK);
    fx.world.settle();
    fx.world.inventory.get_mut(ally).unwrap().slots[0]
        .as_mut()
        .unwrap()
        .touched = false;
    fx.world.health.get_mut(ally).unwrap().hp = Fixed::from_int(300);
    let aim = Target::Unit(wire_id(ally));
    assert!(fx.world.cast_false_promise(fx.hero, 0, aim));
    assert!(fx.world.cast_borrowed_time(ally, 2));
    assert!(fx.world.cast_reapers_scythe(fx.foe, 0, aim));
    fx.step(70);
    let ledger = *fx.world.modifiers.promise_ledger(ally).unwrap();
    assert!(ledger.healing > i64::from(Fixed::ONE.raw) * 100);
    assert_eq!(ledger.lethal_damage, 0);
    assert!(!super::support::slot_of(&fx.world, ally, 0).unwrap().touched);
    assert_eq!(fx.hp(ally), Fixed::from_int(300));
}

/// Death strips the drawn card's buff but the deck keeps its draw: on respawn the card is back
/// on Oracle for the time it still has, not missing until the next rotation.
#[test]
fn diviners_deck_card_returns_when_oracle_respawns() {
    use crate::game::systems::{CARD_DEATH, deck_card_effect};
    let mut fx = oracle_with_card(CARD_DEATH);
    let card = deck_card_effect(CARD_DEATH);
    assert!(fx.has_effect(fx.hero, card));
    let left = fx.world.oracle.decks[0].ticks_left;
    // Diviner's Deck `duration` 90 s, whole on the tick the card is drawn.
    assert_eq!(left, 90 * 30, "the card's whole time is left");

    fx.world.seats[0].gold = 10_000;
    fx.world.kill_by_hp_removal(fx.foe, fx.hero);
    assert!(!fx.world.alive(fx.hero));
    assert!(
        !fx.has_effect(fx.hero, card),
        "death strips the card's buff"
    );
    fx.order(0, Order::Buyback);
    fx.step(2);
    assert!(fx.world.alive(fx.hero), "Oracle bought back");
    assert!(fx.has_effect(fx.hero, card), "the drawn card is on again");
    let deck = fx.world.oracle.decks[0];
    assert_eq!(deck.current_card, CARD_DEATH, "the draw is the same");
    let held = fx
        .world
        .modifiers
        .get(fx.hero)
        .and_then(|on| on.active().find(|h| h.kind.effect_id() == card))
        .and_then(|h| h.ticks_left)
        .expect("a timed card");
    assert!(
        held.abs_diff(deck.ticks_left) <= 1,
        "for the time the card still has: {held} vs {}",
        deck.ticks_left
    );
}
