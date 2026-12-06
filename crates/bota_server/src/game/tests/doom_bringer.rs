//! End-to-end simulation tests for Doom (`npc_dota_hero_doom_bringer`, Dota 7.42).

use bota_core::{ModifierKind, NeutralAbility, NeutralKind, beats, rules, ticks_of_ms};
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, Order,
    RejectReason, SlotId, TalentSlot, Target, Team, Vec2, game_limits::MAX_ABILITY_SLOTS,
};

use super::hero_harness::{
    HeroTestFixture, grant_scepter, grant_shard, push_attack_hit, spawn_creep, stats_of,
};
use crate::game::{AbilityState, Event, Modifier, UnitOrder, wire_id};

#[test]
fn doom_bringer_l1_stats_and_innate_match_742_vpk() {
    let f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 400);
    let st = stats_of(&f.world, f.hero);

    // STR 24, AGI 15, INT 15; Base HP 200 + 24*20 = 680; Base Mana 75 + 15*12 = 255;
    // MS 290; Melee range 175; BAT 1900ms.
    assert_eq!(st.attributes.strength, Fixed::from_int(24));
    assert_eq!(st.attributes.agility, Fixed::from_int(15));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(15));
    assert_eq!(st.max_hp, Fixed::from_int(680));
    assert_eq!(st.max_mana, Fixed::from_int(255));
    assert_eq!(st.move_speed, Fixed::from_int(290));
    assert_eq!(st.attack_range, Fixed::from_int(175));
    assert_eq!(st.attack_time, 1900);
    assert!(st.projectile_speed.is_none());
    assert_eq!(f.world.carried_level(f.hero, AbilityId::LVL_PAIN), 1);
}

#[test]
fn devour_consumes_neutral_steals_ability_respects_alt_cast_and_pays_bonus_gold() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 500);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 1, 1]);
    f.world.fill_pools(f.hero);

    let hero_pos = f.world.pos(f.hero).expect("hero pos");
    let interactions = [
        AbilityId::CAPTURE,
        AbilityId::LAMP_USE,
        AbilityId::TWIN_GATE_WARP,
    ];
    let book = f.world.abilities.get_mut(f.hero).expect("Doom book");
    for id in interactions {
        if book.slots.iter().all(|slot| slot.id != id) {
            book.slots.push(ready_ability(id));
        }
    }
    let neutral = f.world.spawn_neutral(
        NeutralKind::Kobold,
        hero_pos + Vec2::from_ints(150, 0),
        0,
        0,
    );
    let stolen = [
        NeutralAbility::WarStomp.id(),
        NeutralAbility::ThunderClap.id(),
    ];
    let book = f.world.abilities.get_mut(neutral).expect("neutral book");
    book.slots = [NeutralAbility::Devotion.id(), stolen[0], stolen[1]]
        .into_iter()
        .map(ready_ability)
        .collect();

    f.world.refresh_stats();
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(neutral))),
        "devour failed: alive={} kind={:?} team={:?} mp={:?} slot={:?}",
        f.world.alive(neutral),
        f.world.kind.get(neutral),
        f.world.team.get(neutral),
        f.world.mana.get(f.hero).map(|m| m.mana),
        f.world.abilities.get(f.hero).and_then(|b| b.slots.first()),
    );
    f.step(2);
    assert!(
        !f.world.alive(neutral),
        "Devour must kill the devoured creep"
    );
    assert!(f.has_effect(f.hero, EffectId::DEVOUR));
    let book = f.world.abilities.get(f.hero).expect("Doom book");
    assert!(book.slots.len() > MAX_ABILITY_SLOTS);
    assert_eq!([book.slots[4].id, book.slots[5].id], stolen);
    assert_eq!(book.slots[6].id, AbilityId::LVL_PAIN);
    assert_eq!(
        book.slots[7..]
            .iter()
            .map(|slot| slot.id)
            .collect::<Vec<_>>(),
        interactions
    );
    let view = f.world.view_full();
    let unit = view
        .units
        .iter()
        .find(|unit| unit.id == wire_id(f.hero))
        .expect("Doom view");
    assert!(unit.abilities.len() <= MAX_ABILITY_SLOTS);
    assert_eq!([unit.abilities[4].id, unit.abilities[5].id], stolen);

    // Alt-cast (`auto_cast = true`) keeps previously stolen ability when devouring another neutral.
    f.world.toggle_auto_cast(f.hero, 0);
    grant_shard(&mut f.world, f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[0].cooldown = 0;
    }
    f.world.fill_pools(f.hero);
    let harpy = f.world.spawn_neutral(
        NeutralKind::Kobold,
        hero_pos + Vec2::from_ints(150, 0),
        0,
        0,
    );
    f.world.refresh_stats();
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(harpy)))
    );
    assert!(
        f.world
            .abilities
            .get(f.hero)
            .expect("book")
            .slots
            .iter()
            .any(|s| s.id == NeutralAbility::WarStomp.id()),
        "Alt-cast Devour must keep previously stolen War Stomp"
    );

    // Stolen neutral abilities auto-level at 15:00 and 30:00 neutral scaling milestones.
    let horn = f.world.schedule().horn;
    let period = rules::NEUTRAL_ABILITY_LEVEL_PERIOD_TICKS;
    f.world.clock_shift.game = (horn + period + 30).saturating_sub(f.world.tick);
    f.step(2);
    let doom_hero = f.hero;
    let war_stomp_lvl = |world: &crate::game::World| {
        world
            .abilities
            .get(doom_hero)
            .and_then(|b| {
                b.slots
                    .iter()
                    .find(|s| s.id == NeutralAbility::WarStomp.id())
            })
            .map(|s| s.level)
    };
    assert_eq!(
        war_stomp_lvl(&f.world),
        Some(2),
        "Devoured neutral ability must auto-level to 2 at 15:00"
    );
    f.world.clock_shift.game = (horn + 2 * period + 30).saturating_sub(f.world.tick);
    f.step(2);
    assert_eq!(
        war_stomp_lvl(&f.world),
        Some(3),
        "Devoured neutral ability must auto-level to 3 at 30:00"
    );

    // Bonus gold pays out after digestion completes (66s = 1980 ticks).
    let gold_before = f.world.seats[0].gold;
    f.step(ticks_of_ms(66_000) + 5);
    assert!(
        f.world.seats[0].gold >= gold_before + 140,
        "Devour must pay out L4 bonus_gold (140) on digestion completion"
    );
}

fn ready_ability(id: AbilityId) -> AbilityState {
    AbilityState {
        id,
        level: 1,
        cooldown: 0,
        auto_cast: false,
    }
}

#[test]
fn devour_shard_widens_and_amplifies_only_the_stolen_spell() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 275);
    f.set_level_and_skills(f.hero, 7, [4, 4, 1, 1, 1]);
    let neutral = f
        .world
        .spawn_neutral(NeutralKind::Kobold, f.mid + Vec2::from_ints(0, 150), 0, 0);
    f.world
        .abilities
        .get_mut(neutral)
        .expect("neutral book")
        .slots = vec![ready_ability(NeutralAbility::WarStomp.id())];
    grant_shard(&mut f.world, f.hero);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Unit(wire_id(neutral)))
    );
    assert!(f.world.begin_ability(f.hero, AbilitySlot(4), Target::None));
    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    // Scorched Earth deals nothing on the cast; this is the pulse a second on.
    f.world.pulse_scorched_earth(f.hero, 3);

    let amp = |ability| {
        f.world
            .hits
            .iter()
            .find(|hit| hit.target == f.foe && hit.inflictor == Some(Inflictor::Ability(ability)))
            .expect("spell hit the enemy hero")
            .damage_amp_bp
    };
    assert_eq!(amp(NeutralAbility::WarStomp.id()), rules::NOMINAL_BP + 4000);
    assert_eq!(amp(AbilityId::SCORCHED_EARTH), rules::NOMINAL_BP);
    f.world.teardown_doom_bringer(f.hero, true);
    assert!(f.world.doom_bringer.devour_payouts.is_empty());
}

#[test]
fn scorched_earth_buffs_speed_regen_and_damages_enemies_through_bkb() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 300);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 1, 1]);
    f.set_level_and_skills(f.foe, 10, [0, 0, 0, 0]);
    let ms_before = stats_of(&f.world, f.hero).move_speed;
    let regen_before = stats_of(&f.world, f.hero).hp_regen;

    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(180)),
    );
    f.world.refresh_stats();
    let hp_before = f.hp(f.foe);

    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    assert!(f.has_effect(f.hero, EffectId::SCORCHED_EARTH));
    // Level 4 Scorched Earth `bonus_movement_speed_pct` 10.
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        ms_before.mul_ratio(110, 100)
    );
    assert!(stats_of(&f.world, f.hero).hp_regen > regen_before);

    f.step(35);
    assert!(
        f.hp(f.foe) < hp_before,
        "Scorched Earth must deal Magical AoE damage through 7.42 BKB"
    );
}

/// Dota's server (`wsb_per1`, 20 a pulse): nothing on the cast, then a pulse every 30 ticks from
/// the cast's own tick.
#[test]
fn scorched_earth_pulses_every_30_ticks_from_the_cast_and_none_on_it() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 3000);
    f.set_level_and_skills(f.hero, 7, [1, 1, 1, 1, 1]);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(2000)),
    );
    f.world.refresh_stats();
    f.world.fill_pools(f.hero);
    let at = f.pos(f.hero) + Vec2::from_ints(300, 0);
    let creep = spawn_creep(&mut f.world, Team::Dire, at);
    f.world.set_order(creep, UnitOrder::Hold);
    f.world.stats.get_mut(creep).expect("creep").magic_resist_bp = 0;
    let scorched = Some(Inflictor::Ability(AbilityId::SCORCHED_EARTH));
    let mut pulses = Vec::new();
    for tick in 0..125u32 {
        f.world.fill_pools(creep);
        let cast = [crate::game::Command {
            slot: SlotId(0),
            unit: None,
            order: Order::Cast {
                slot: bota_proto::AbilitySlot(1),
                target: Target::None,
            },
            queue: false,
            seq: 0,
        }];
        for event in f.world.advance_trusted(if tick == 0 { &cast } else { &[] }) {
            if let EventKind::Damaged {
                amount,
                target,
                inflictor,
                ..
            } = event.kind()
                && target == wire_id(creep)
                && inflictor == scorched
            {
                pulses.push((tick, amount));
            }
        }
    }
    assert_eq!(pulses, [(30, 20), (60, 20), (90, 20), (120, 20)]);
}

/// Dota's server (`wsb_per2`): Doom burns for the first time the very tick it takes hold and then
/// every 30 ticks, not after the first second.
#[test]
fn doom_burns_on_the_tick_it_takes_hold_then_every_30_ticks() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 300);
    f.set_level_and_skills(f.hero, 12, [0, 0, 0, 1, 0]);
    f.world.fill_pools(f.hero);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(2000)),
    );
    f.world.refresh_stats();
    let doom = Some(Inflictor::Ability(AbilityId::DOOM));
    let mut burns = Vec::new();
    for tick in 0..125u32 {
        f.world.fill_pools(f.foe);
        let cast = [crate::game::Command {
            slot: SlotId(0),
            unit: None,
            order: Order::Cast {
                slot: AbilitySlot(3),
                target: Target::Unit(wire_id(f.foe)),
            },
            queue: false,
            seq: 0,
        }];
        for event in f.world.advance_trusted(if tick == 0 { &cast } else { &[] }) {
            if let EventKind::Damaged {
                amount,
                target,
                inflictor,
                ..
            } = event.kind()
                && target == wire_id(f.foe)
                && inflictor == doom
            {
                burns.push((tick, amount));
            }
        }
    }
    let first = burns.first().expect("Doom burned").0;
    assert_eq!(
        first,
        ticks_of_ms(500),
        "the first burn is the cast point's end"
    );
    let beats: Vec<u32> = burns.iter().map(|(tick, _)| tick - first).collect();
    assert_eq!(beats, [0, 30, 60, 90]);
    assert!(
        burns.iter().all(|&(_, amount)| amount == burns[0].1),
        "{burns:?}"
    );
}

#[test]
fn infernal_blade_applies_ministun_and_max_hp_pct_magical_burn() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 150);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 1, 1]);
    f.set_level_and_skills(f.foe, 15, [0, 0, 0, 0]);
    f.world.fill_pools(f.hero);

    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world
        .action
        .get_mut(f.hero)
        .expect("action")
        .attack_cooldown = beats(500);
    let hp_before = f.hp(f.foe);
    let target = Target::Unit(wire_id(f.foe));
    assert!(!f.world.begin_ability(f.hero, AbilitySlot(2), target));
    f.cast(0, 2, target);
    f.step(5);
    let swinging = |f: &HeroTestFixture| super::support::swinging(&f.world, f.hero);
    assert_eq!(swinging(&f), None);
    assert_eq!(f.hp(f.foe), hp_before);
    for _ in 0..30 {
        if swinging(&f).is_some() {
            break;
        }
        f.step(1);
    }
    assert_eq!(swinging(&f), Some(f.foe));
    let windup_cooldown = f.world.action.get(f.hero).expect("action").attack_cooldown;
    f.step(5);
    assert_eq!(f.hp(f.foe), hp_before);
    for _ in 0..20 {
        if f.has_effect(f.foe, EffectId::INFERNAL_BLADE_BURN) {
            break;
        }
        f.step(1);
    }
    let release_cooldown = f.world.action.get(f.hero).expect("action").attack_cooldown;
    assert!(release_cooldown > 0 && release_cooldown < windup_cooldown);
    assert!(f.world.held(f.foe), "Infernal Blade must ministun enemy");
    assert!(f.has_effect(f.foe, EffectId::INFERNAL_BLADE_BURN));

    f.step(125);
    assert!(
        hp_before - f.hp(f.foe) > Fixed::from_int(250),
        "Infernal Blade must deal flat + max-HP% Magical burn over 4s"
    );
}

#[test]
fn doom_pierces_bkb_silences_prevents_healing_deals_pure_dot_and_scepter_self_aura() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 300);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 3, 1]);
    f.set_level_and_skills(f.foe, 18, [0, 0, 0, 0]);
    f.world.fill_pools(f.hero);

    // Give foe BKB: Doom must still pierce BKB, silence, set restoration_bp = 0, and deal Pure DoT.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();
    let hp_before = f.hp(f.foe);

    // Learn L25R (`special_bonus_unique_doom_10`, slot 7) for Mute.
    let book = f.world.abilities.get_mut(f.hero).expect("book");
    book.talents = book.talents.with(TalentSlot(7));

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::DOOM));
    assert!(f.world.silenced(f.foe), "Doom must silence through BKB");
    assert!(
        f.world.muted(f.foe),
        "Doom with L25R talent must mute through BKB"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).restoration_bp,
        0,
        "Doom must set restoration_bp = 0 (healing prevention)"
    );

    f.step(65);
    assert!(
        hp_before - f.hp(f.foe) >= Fixed::from_int(100),
        "Doom must deal heavy Pure DoT through BKB"
    );

    // Scepter: self-cast Doom creates aura around Doom without silencing/damaging Doom.
    grant_scepter(&mut f.world, f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[3].cooldown = 0;
    }
    f.world.fill_pools(f.hero);
    let hero_pos = f.world.pos(f.hero).expect("hero pos");
    let creep = spawn_creep(&mut f.world, Team::Dire, hero_pos + Vec2::from_ints(150, 0));
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Unit(wire_id(f.hero)))
    );
    assert!(f.has_effect(f.hero, EffectId::DOOM_AURA_SELF));
    assert!(
        !f.world.silenced(f.hero),
        "Self-cast Scepter Doom must not silence Doom"
    );
    f.step(2);
    assert!(
        f.has_effect(creep, EffectId::DOOM),
        "Self-cast Scepter Doom aura must apply Doom to nearby enemies"
    );
}

#[test]
fn infernal_blade_ministun_activates_when_debuff_immunity_ends() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 150);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 1, 1]);
    f.world.set_order(f.foe, UnitOrder::Stand);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(6)),
    );
    f.world.refresh_stats();
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );
    f.step(1);
    assert!(f.has_effect(f.foe, EffectId::STUNNED));
    assert!(!f.world.held(f.foe));
    f.step(5);
    assert!(f.world.held(f.foe));
}

#[test]
fn doom_orders_reject_allies_and_require_scepter_to_target_self() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 300);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 3, 1]);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::PUDGE, (100, 0));
    let order = |on| Order::Cast {
        slot: AbilitySlot(3),
        target: Target::Unit(wire_id(on)),
    };
    let check = |f: &HeroTestFixture, on| f.world.validate_order(SlotId(0), None, &order(on));
    assert_eq!(check(&f, ally), Err(RejectReason::WrongTargetKind));
    assert_eq!(check(&f, f.hero), Err(RejectReason::WrongTargetKind));
    grant_scepter(&mut f.world, f.hero);
    assert_eq!(check(&f, ally), Err(RejectReason::WrongTargetKind));
    assert_eq!(check(&f, f.hero), Ok(()));
}

#[test]
fn lvl_pain_bursts_after_two_and_a_half_seconds_and_boosts_damage_and_radius_at_level_six() {
    let simulate = |level| {
        let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 250);
        f.set_level_and_skills(f.foe, level, [0, 0, 0, 0]);
        let nearby = f.spawn_seated(2, Team::Dire, HeroId::PUDGE, (250, 105));
        for unit in [f.hero, f.foe, nearby] {
            f.world.set_order(unit, UnitOrder::Stand);
        }
        push_attack_hit(&mut f.world, f.hero, f.foe, 150);
        let duration = ticks_of_ms(2500);
        assert!(f.has_modifier(f.foe, |held| {
            held.kind.effect_id() == EffectId::LVL_PAIN_DEBUFF && held.ticks_left == Some(duration)
        }));
        let attack_damage = f
            .world
            .owned_effects
            .records
            .lvl_pain_curses
            .iter()
            .next()
            .unwrap()
            .damage;
        assert!(attack_damage > Fixed::ZERO);
        f.world.push_hit(
            Some(f.hero),
            f.foe,
            100,
            DamageKind::Pure,
            Some(Inflictor::Ability(AbilityId::DOOM)),
        );
        f.step(1);
        assert_eq!(
            f.world
                .owned_effects
                .records
                .lvl_pain_curses
                .iter()
                .next()
                .unwrap()
                .damage,
            attack_damage + Fixed::from_int(100)
        );
        f.step(duration - 2);
        assert!(f.has_effect(f.foe, EffectId::LVL_PAIN_DEBUFF));
        assert_eq!(f.hp(nearby), f.max_hp(nearby));
        let events = f.world.advance_trusted(&[]);
        assert!(!f.has_effect(f.foe, EffectId::LVL_PAIN_DEBUFF));
        assert!(f.world.owned_effects.records.lvl_pain_curses.is_empty());
        let burst = events
            .iter()
            .find_map(|event| match event {
                Event::Fact {
                    kind:
                        EventKind::Damaged {
                            target,
                            amount,
                            inflictor: Some(Inflictor::Ability(AbilityId::LVL_PAIN)),
                            ..
                        },
                    ..
                } if *target == wire_id(f.foe) => Some(*amount),
                _ => None,
            })
            .expect("curse burst hit the target");
        (burst, f.hp(nearby) < f.max_hp(nearby))
    };

    let (base, base_radius) = simulate(5);
    let (boosted, boosted_radius) = simulate(6);
    assert!(boosted > base);
    assert!(!base_radius);
    assert!(boosted_radius);
}

#[test]
fn lvl_pain_respects_break_and_expires_after_its_caster_dies() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 250);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(2)),
    );
    push_attack_hit(&mut f.world, f.hero, f.foe, 100);
    f.step(1);
    assert!(!f.has_effect(f.foe, EffectId::LVL_PAIN_DEBUFF));
    f.step(1);
    push_attack_hit(&mut f.world, f.hero, f.foe, 100);
    f.step(1);
    assert!(f.has_effect(f.foe, EffectId::LVL_PAIN_DEBUFF));
    f.world
        .push_hit(Some(f.foe), f.hero, 10000, DamageKind::Pure, None);
    f.step(1);
    assert!(f.has_effect(f.foe, EffectId::LVL_PAIN_DEBUFF));
    f.step(75);
    assert!(!f.has_effect(f.foe, EffectId::LVL_PAIN_DEBUFF));
    assert!(f.world.owned_effects.records.lvl_pain_curses.is_empty());
}

#[test]
fn devour_respects_neutral_creep_level_cap_and_helm_dominated_protection() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 800);
    f.set_level_and_skills(f.hero, 1, [1, 0, 0, 0]);
    let centaur = f.world.spawn_neutral(
        NeutralKind::CentaurKhan,
        f.mid + Vec2::from_ints(150, 0),
        0,
        0,
    );
    let kobold = f
        .world
        .spawn_neutral(NeutralKind::Kobold, f.mid + Vec2::from_ints(180, 0), 1, 0);
    f.world.refresh_stats();
    f.world.refresh_sight();
    assert!(
        f.world
            .cast_devour(f.hero, 0, Target::Unit(wire_id(centaur)))
            .is_none(),
        "rank-1 Devour (cap 4) must reject level-5 Centaur Conqueror"
    );
    let helm = bota_core::item_by_key("item_helm_of_the_dominator").unwrap();
    assert!(f.world.dominate_unit(f.foe, helm, false, kobold));
    assert!(
        f.world
            .cast_devour(f.hero, 0, Target::Unit(wire_id(kobold)))
            .is_none(),
        "Devour must reject an enemy Helm-dominated creep-hero"
    );
}

#[test]
fn devour_with_shard_still_enforces_ordinary_neutral_creep_level_cap() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 800);
    f.set_level_and_skills(f.hero, 1, [1, 0, 0, 0]);
    grant_shard(&mut f.world, f.hero);
    let centaur = f.world.spawn_neutral(
        NeutralKind::CentaurKhan,
        f.mid + Vec2::from_ints(150, 0),
        0,
        0,
    );
    let kobold = f
        .world
        .spawn_neutral(NeutralKind::Kobold, f.mid + Vec2::from_ints(180, 0), 1, 0);
    let dragon = f.world.spawn_neutral(
        NeutralKind::BlackDragon,
        f.mid + Vec2::from_ints(210, 0),
        2,
        0,
    );
    f.world.refresh_stats();
    f.world.refresh_sight();
    assert!(
        f.world
            .cast_devour(f.hero, 0, Target::Unit(wire_id(centaur)))
            .is_none(),
        "rank-1 Devour with Shard must still reject level-5 ordinary Centaur Conqueror"
    );
    assert!(
        f.world
            .cast_devour(f.hero, 0, Target::Unit(wire_id(dragon)))
            .is_some(),
        "Devour with Shard must allow Ancient targets"
    );
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.world.fill_pools(f.hero);
    assert!(
        f.world
            .cast_devour(f.hero, 0, Target::Unit(wire_id(kobold)))
            .is_some(),
        "Devour with Shard must still allow ordinary creeps within level cap"
    );
}

/// What is left of a unit's Soul Ring grant, if it wears one.
fn soul_ring_grant_left(f: &HeroTestFixture) -> Option<i32> {
    f.world.modifiers.get(f.hero)?.active().find_map(|held| {
        match (held.kind, crate::game::checked_item_modifier(held.kind)) {
            (ModifierKind::ItemBuff { amount, .. }, Some(template)) if template.temp_mana > 0 => {
                Some(amount)
            }
            _ => None,
        }
    })
}

#[test]
fn an_infernal_blade_paid_from_soul_ring_mana_is_not_taken_again_when_the_grant_lapses() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 150);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 1, 1]);
    f.set_level_and_skills(f.foe, 15, [0, 0, 0, 0]);
    f.world.set_order(f.foe, UnitOrder::Stand);
    super::hero_harness::give_item_key(&mut f.world, f.hero, 0, "item_soul_ring");
    f.world.fill_pools(f.hero);
    f.world.mana.get_mut(f.hero).expect("mana").mana = Fixed::from_int(100);
    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(2),
        },
    );
    f.use_item(0, 0, Target::None);
    let grant = soul_ring_grant_left(&f).expect("Soul Ring grants temporary mana");
    assert_eq!(grant, 170);

    let cost = f
        .world
        .ability_mana_cost(f.hero, AbilityId::INFERNAL_BLADE, 4);
    assert!(cost > 0);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    for _ in 0..60 {
        if f.has_effect(f.foe, EffectId::INFERNAL_BLADE_BURN) {
            break;
        }
        f.step(1);
    }
    assert!(f.has_effect(f.foe, EffectId::INFERNAL_BLADE_BURN));
    assert_eq!(
        soul_ring_grant_left(&f),
        Some(170 - cost),
        "the autocast orb spends temporary mana first"
    );

    f.world.set_order(f.hero, UnitOrder::Stand);
    let mut before = f.world.mana.get(f.hero).expect("mana").mana;
    for _ in 0..rules::TICKS_PER_SECOND * 11 {
        if soul_ring_grant_left(&f).is_none() {
            break;
        }
        before = f.world.mana.get(f.hero).expect("mana").mana;
        f.step(1);
    }
    assert_eq!(soul_ring_grant_left(&f), None, "the grant lapsed");
    let lost = before - f.world.mana.get(f.hero).expect("mana").mana;
    assert!(
        (170 - cost - 1..=170 - cost).contains(&lost.to_int()),
        "the lapse takes back only the unspent {} mana, not {lost:?}",
        170 - cost
    );
}

/// Sets a unit's health to `permille` thousandths of its maximum.
fn set_health_permille(f: &mut HeroTestFixture, unit: crate::game::Entity, permille: i32) {
    let most = f.max_hp(unit);
    f.world.health.get_mut(unit).expect("standing").hp = most.mul_ratio(permille, 1000);
}

#[test]
fn a_doomed_hero_may_be_denied_strictly_below_a_quarter_of_its_health_while_doomed() {
    let mut f = HeroTestFixture::new(HeroId::DOOM_BRINGER, 300);
    f.set_level_and_skills(f.hero, 18, [0, 0, 0, 3, 1]);
    f.set_level_and_skills(f.foe, 18, [0, 0, 0, 0]);
    f.world.fill_pools(f.hero);
    let foe = f.foe;
    set_health_permille(&mut f, foe, 240);
    assert!(!f.world.deniable(foe), "no hero is deniable on its own");
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Unit(wire_id(foe)))
    );
    assert!(f.has_effect(foe, EffectId::DOOM));
    for (permille, deniable) in [(240, true), (250, false), (260, false)] {
        set_health_permille(&mut f, foe, permille);
        assert_eq!(
            f.world.deniable(foe),
            deniable,
            "at {permille} thousandths of its health"
        );
    }

    // An ally of the doomed hero may order the deny.
    let ally = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (450, 0));
    set_health_permille(&mut f, foe, 240);
    let slot = f.world.seats[2].slot;
    let deny = Order::Attack {
        target: Target::Unit(wire_id(foe)),
    };
    assert_eq!(
        f.world.validate_order(slot, Some(wire_id(ally)), &deny),
        Ok(())
    );

    f.world
        .remove_modifiers_where(foe, crate::game::RemovalReason::Expired, |held| {
            held.kind.effect_id() == EffectId::DOOM
        });
    assert!(
        !f.world.deniable(foe),
        "Doom gone, the hero is no longer deniable"
    );
}
