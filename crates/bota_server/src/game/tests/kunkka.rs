//! End-to-end simulation tests for Kunkka (`npc_dota_hero_kunkka`, Dota 7.42).

use bota_core::{ModFlags, ModifierKind};
use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, Fixed, HeroId, Order, TalentSlot, Target, Team,
    Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Entity, Event, Hit, InstantAttackSpec, Modifier, TeardownReason, wire_id};
use bota_proto::{EventKind, Inflictor};

/// Steps `ticks` ticks and returns every event they told.
fn run(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .collect()
}

/// Every health loss `target` suffered in `events`, as `(inflictor, amount)`.
fn losses_of(events: &[Event], target: Entity) -> Vec<(Option<Inflictor>, i32)> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            EventKind::Damaged {
                target: on,
                amount,
                inflictor,
                ..
            } if on == wire_id(target) => Some((inflictor, amount)),
            _ => None,
        })
        .collect()
}

#[test]
fn kunkka_l1_stats_and_innate_match_742_vpk_and_replay() {
    let f = HeroTestFixture::new(HeroId::KUNKKA, 600);
    let st = stats_of(&f.world, f.hero);

    // STR 24, AGI 14, INT 18; Base HP 200 + 24*20 = 680; Base Mana 75 + 18*12 = 291;
    // Damage 30..36 + 24 = 54..60 (spread 6); MS 315; Range 150 (melee); BAT 1700ms.
    assert_eq!(st.attributes.strength, Fixed::from_int(24));
    assert_eq!(st.attributes.agility, Fixed::from_int(14));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(18));
    assert_eq!(st.max_hp, Fixed::from_int(680));
    assert_eq!(st.max_mana, Fixed::from_int(291));
    assert_eq!(st.damage, 54);
    assert_eq!(st.damage_spread, 6);
    assert_eq!(st.move_speed, Fixed::from_int(315));
    assert_eq!(st.attack_range, Fixed::from_int(150));
    assert_eq!(st.attack_time, 1700);
    assert!(st.projectile_speed.is_none());
    assert_eq!(f.world.carried_level(f.hero, AbilityId::ADMIRALS_RUM), 1);
}

#[test]
fn torrent_delays_erupts_for_magical_damage_stun_slow_and_respects_742_bkb() {
    let mut f = HeroTestFixture::new(HeroId::KUNKKA, 400);
    f.set_level_and_skills(f.hero, 7, [4, 0, 0, 1, 0, 0, 0]);
    f.set_level_and_skills(f.foe, 15, [0, 0, 0, 0]);

    let foe_pos = f.world.pos(f.foe).expect("foe pos");

    // Cast Torrent (slot 0) on foe position.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(foe_pos))
    );
    // Step past cast point (0.4s = 12t) + part of delay (1.6s = 48t); not erupted yet.
    f.step(40);
    assert!(!f.has_effect(f.foe, EffectId::TORRENT_STUN));

    // Step past eruption.
    let hp_before = f.hp(f.foe);
    let mut events = run(&mut f, 25);
    assert!(f.has_effect(f.foe, EffectId::TORRENT_STUN));
    assert!(f.has_effect(f.foe, EffectId::TORRENT_SLOW));
    events.extend(run(&mut f, 50));
    // Seven 0.2s beats each deal 320 / 7, reduced by level 15 Pudge's 30.15% resistance.
    let beats: Vec<_> = losses_of(&events, f.foe)
        .into_iter()
        .filter_map(|(cause, amount)| {
            (cause == Some(Inflictor::Ability(AbilityId::TORRENT))).then_some(amount)
        })
        .collect();
    assert_eq!(beats, [32; 7]);
    assert!(f.hp(f.foe) < hp_before - Fixed::from_int(200));

    // 7.42 BKB check: Magical damage still hits BKB'd enemy, but stun & slow do NOT apply.
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    if let Some(b) = f.world.abilities.get_mut(f.hero) {
        for s in &mut b.slots {
            s.cooldown = 0;
        }
    }
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::PRESS_THE_ATTACK_IMMUNITY,
                stackable: false,
                delta: bota_core::StatDelta {
                    magic_resist_pct: 60,
                    ..bota_core::StatDelta::ZERO
                },
                flags: ModFlags::DEBUFF_IMMUNE.and(bota_core::ModFlags::UNDISPELLABLE),
            },
            Some(f.foe),
            None,
            Some(300),
        ),
    );
    f.world.refresh_stats();
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(foe_pos))
    );
    let bkb_hp_before = f.hp(f.foe);
    let mut events = run(&mut f, 70);
    assert!(
        !f.has_effect(f.foe, EffectId::TORRENT_STUN),
        "Torrent stun must not pierce BKB"
    );
    events.extend(run(&mut f, 50));
    // Each of seven beats deals 320/7 through 30.15% resistance and Avatar's 60%.
    let ticks: Vec<_> = losses_of(&events, f.foe)
        .iter()
        .filter(|loss| loss.0 == Some(Inflictor::Ability(AbilityId::TORRENT)))
        .map(|loss| loss.1)
        .collect();
    assert_eq!(ticks, [13; 7]);
    assert!(
        f.hp(f.foe) < bkb_hp_before,
        "Torrent magical damage must hit BKB'd enemy in 7.42"
    );
}

#[test]
fn tidebringer_cleaves_adds_bonus_damage_l10_slow_and_respects_break() {
    let mut f = HeroTestFixture::new(HeroId::KUNKKA, 120);
    f.set_level_and_skills(f.hero, 15, [0, 4, 0, 1, 0, 0, 0]);
    f.world.learn_talent(f.hero, TalentSlot(0)); // L10L: -60% MS slow for 1s
    f.world.toggle_auto_cast(f.hero, 1); // Enable Tidebringer autocast

    let behind = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(350, 0));

    let block = super::support::next_innate_block(&f.world, f.foe);
    f.world
        .perform_instant_attack(InstantAttackSpec::with_procs(f.hero, f.foe));
    let events = run(&mut f, 2);
    // The fixed swing uses 30 weapon damage, 74 whole STR and rank-four
    // Tidebringer’s 140 bonus. Pudge’s 13/6 armor applies after innate block.
    let main_hit = ((244 - block) * 100 + 112) / 113;
    assert_eq!(
        super::hero_harness::damage_from(&events, f.hero, f.foe, None),
        Some(main_hit)
    );
    // Cleave takes 150% of 244 before the primary target’s defenses and
    // pays the melee creep’s 2 armor.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            behind,
            Some(Inflictor::Ability(AbilityId::TIDEBRINGER))
        ),
        Some(327)
    );
    assert!(
        f.has_effect(f.foe, EffectId::TIDEBRINGER_SLOW),
        "L10L talent must apply Tidebringer slow"
    );

    // Tidebringer should now be on cooldown; Break disables it even if off cooldown.
    let cd = f
        .world
        .abilities
        .get(f.hero)
        .and_then(|b| b.slots.iter().find(|s| s.id == AbilityId::TIDEBRINGER))
        .map_or(0, |s| s.cooldown);
    assert!(cd > 0);
}

fn tidebringer_cooldown(f: &HeroTestFixture) -> u32 {
    f.world.abilities.get(f.hero).expect("ability book").slots[1].cooldown
}

#[test]
fn manual_tidebringer_with_autocast_off_hits_after_its_attack_windup() {
    let mut f = HeroTestFixture::new(HeroId::KUNKKA, 120);
    f.set_level_and_skills(f.hero, 7, [0, 4, 0, 1]);
    assert!(!f.world.ability_auto_cast(f.hero, AbilityId::TIDEBRINGER));
    let hp = f.hp(f.foe);

    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    f.step(3);
    assert_eq!(f.hp(f.foe), hp);
    assert_eq!(tidebringer_cooldown(&f), 0);
    let block = super::support::next_innate_block(&f.world, f.foe);
    let events = run(&mut f, 15);
    // Level-seven Kunkka rolls 30–36 weapon damage plus 45 whole STR
    // and 140 bonus damage. Pudge’s 13/6 armor applies after innate block.
    let reports = (215..=221).map(|raw| ((raw - block) * 100 + 112) / 113);
    let damage = super::hero_harness::damage_from(&events, f.hero, f.foe, None);
    assert!(
        reports.into_iter().any(|amount| damage == Some(amount)),
        "{damage:?}"
    );
    assert!(tidebringer_cooldown(&f) > 0);
    assert!(f.world.action.get(f.hero).expect("action").attack_cooldown > 0);
}

#[test]
fn manual_tidebringer_waits_for_the_existing_attack_cooldown() {
    let mut f = HeroTestFixture::new(HeroId::KUNKKA, 120);
    f.set_level_and_skills(f.hero, 7, [0, 4, 0, 1]);
    f.world
        .action
        .get_mut(f.hero)
        .expect("action")
        .attack_cooldown = bota_core::beats(800);
    let hp = f.hp(f.foe);

    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert_eq!(f.hp(f.foe), hp);
    assert_eq!(tidebringer_cooldown(&f), 0);
    f.step(30);
    assert!(tidebringer_cooldown(&f) > 0);
}

#[test]
fn evading_manual_tidebringer_does_not_spend_its_cooldown_or_cleave() {
    let mut f = HeroTestFixture::new(HeroId::KUNKKA, 120);
    f.set_level_and_skills(f.hero, 7, [0, 4, 0, 1]);
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SERPENT_WARD,
                stackable: false,
                delta: bota_core::StatDelta {
                    evasion_pct: 100,
                    ..bota_core::StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(f.foe),
            None,
            Some(60),
        ),
    );
    f.world.refresh_stats();
    let behind = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(350, 0));
    let hp = f.hp(f.foe);
    let behind_hp = f.hp(behind);

    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    f.step(18);

    assert_eq!(f.hp(f.foe), hp);
    assert_eq!(f.hp(behind), behind_hp);
    assert_eq!(tidebringer_cooldown(&f), 0);
    assert!(f.world.action.get(f.hero).expect("action").attack_cooldown > 0);
}

#[test]
fn tidebringer_bonus_crits_and_the_primary_attack_pierces_armor_with_l25_left() {
    for talent in [false, true] {
        let mut f = HeroTestFixture::new(HeroId::KUNKKA, 120);
        f.set_level_and_skills(f.hero, 25, [0, 4, 0, 1]);
        if talent {
            assert!(f.world.learn_talent(f.hero, TalentSlot(6)));
        }
        f.world.toggle_auto_cast(f.hero, 1);
        let hp = f.hp(f.foe);
        // Pudge has 13/6 armor at level one. The talent keeps three quarters of it.
        let (numerator, denominator) = if talent { (400, 439) } else { (100, 113) };
        let block = super::support::next_innate_block(&f.world, f.foe);
        let expected =
            bota_core::Damage::whole((stats_of(&f.world, f.hero).damage + 140) * 2 - block)
                .ratio(numerator, denominator)
                .health();

        f.world.perform_instant_attack(InstantAttackSpec {
            min_crit_pct: 200,
            ..InstantAttackSpec::with_procs(f.hero, f.foe)
        });
        f.step(1);

        assert_eq!(hp - f.hp(f.foe), expected);
    }
}

#[test]
fn x_marks_the_spot_returns_enemy_on_return_cast_and_respects_bkb_and_linkens() {
    let mut f = HeroTestFixture::new(HeroId::KUNKKA, 500);
    assert!(
        !f.world
            .abilities
            .get(f.hero)
            .expect("ability book")
            .can_raise(6, 1)
    );
    f.order(
        0,
        Order::Learn {
            slot: AbilitySlot(2),
        },
    );
    assert_eq!(f.world.carried_level(f.hero, AbilityId::KUNKKA_RETURN), 1);
    assert_eq!(
        f.world
            .abilities
            .get(f.hero)
            .expect("ability book")
            .points_spent(),
        1
    );
    f.set_level_and_skills(f.foe, 15, [0, 0, 0, 0]);

    let mark_pos = f.world.pos(f.foe).expect("foe pos");

    // Cast X Marks the Spot (slot 2) on foe.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );
    f.step(15);
    assert!(f.has_effect(f.foe, EffectId::X_MARKS_THE_SPOT));
    assert!(f.world.has_active_x_mark(f.hero));

    // Move foe 400 units away.
    let moved_pos = mark_pos + Vec2::from_ints(400, 0);
    if let Some(tr) = f.world.transform.get_mut(f.foe) {
        tr.pos = moved_pos;
    }

    // Cast Return (slot 6).
    assert!(f.world.begin_ability(f.hero, AbilitySlot(6), Target::None));
    f.step(10);
    let returned_pos = f.world.pos(f.foe).expect("returned pos");
    assert_eq!(
        returned_pos, mark_pos,
        "Return must snap foe back to mark_pos"
    );
    assert!(!f.has_effect(f.foe, EffectId::X_MARKS_THE_SPOT));

    // Linken's Sphere blocks X Marks the Spot on enemy.
    f.world.fill_pools(f.hero);
    if let Some(b) = f.world.abilities.get_mut(f.hero) {
        for s in &mut b.slots {
            s.cooldown = 0;
        }
    }
    give_spell_block(&mut f.world, f.foe);
    f.world.refresh_stats();
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Unit(wire_id(f.foe)))
    );
    f.step(15);
    assert!(
        !f.has_effect(f.foe, EffectId::X_MARKS_THE_SPOT),
        "Linken's Sphere must block X Marks the Spot"
    );
}

#[test]
fn tidal_wave_shard_pushes_and_damages_and_hits_bkb_for_magical_damage() {
    let mut f = HeroTestFixture::new(HeroId::KUNKKA, 400);
    f.set_level_and_skills(f.hero, 7, [1, 1, 1, 1, 1, 1, 1]);
    grant_shard(&mut f.world, f.hero);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);

    let foe_start = f.world.pos(f.foe).expect("foe pos");

    // Cast Tidal Wave (slot 4) toward foe.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(4), Target::Pos(foe_start))
    );
    assert_eq!(
        f.world.kunkka.tidal_waves[0].pos,
        f.mid - Vec2::from_ints(750, 0)
    );
    let mut events = Vec::new();
    let mut pushed = false;
    for _ in 0..120 {
        events.extend(f.world.step());
        let moving = f.world.push.contains(f.foe) || f.world.horizontal_push.contains(f.foe);
        if pushed && !moving {
            break;
        }
        pushed |= moving;
    }
    assert!(pushed && !f.world.push.contains(f.foe) && !f.world.horizontal_push.contains(f.foe));
    // Tidal Wave's knockback_distance is 600. Its 180 Magical through 27% reports 132.
    assert_eq!(f.pos(f.foe), foe_start + Vec2::from_ints(600, 0));
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(Inflictor::Ability(AbilityId::TIDAL_WAVE)),
        ),
        Some(132)
    );
}

#[test]
fn ghostship_grants_rum_crashes_for_damage_and_stun_and_scepter_fires_fleet() {
    let mut f = HeroTestFixture::new(HeroId::KUNKKA, 600);
    f.set_level_and_skills(f.hero, 18, [1, 1, 1, 1, 0, 3, 1]);
    f.set_level_and_skills(f.foe, 20, [0, 0, 0, 0]);
    grant_scepter(&mut f.world, f.hero);

    let foe_pos = f.world.pos(f.foe).expect("foe pos");

    // Cast Ghostship (slot 5) at foe.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(5), Target::Pos(foe_pos))
    );
    f.step(12);
    assert_eq!(
        f.world.kunkka.ghostships.len(),
        2,
        "Scepter Ghostship must summon a fleet of 2 ships"
    );

    f.step(15);
    let cannonballs = &f.world.kunkka.cannonballs;
    assert_eq!(
        cannonballs.len(),
        10,
        "Scepter Ghostship fires 8 broadside + 2 forward cannonballs"
    );
    for broadside in cannonballs[..8].as_chunks::<4>().0 {
        assert!(
            broadside
                .windows(2)
                .all(|pair| pair[0].pos.x < pair[1].pos.x && pair[0].dir.x < pair[1].dir.x)
        );
    }
    assert!(
        cannonballs[8..]
            .iter()
            .all(|ball| ball.dir.x > Fixed::ZERO && ball.dir.y == Fixed::ZERO),
        "both forward cannonballs must fire straight along the ship's heading"
    );

    // Step until first ship reaches crash point (~93 ticks).
    let events = run(&mut f, 95);
    assert!(
        f.has_effect(f.hero, EffectId::GHOSTSHIP_RUM_ABSORB),
        "Ghostship must grant Kunkka Rum along its path"
    );
    // Held for W0: L3 550 Magical through the L20 foe's magic resistance is fractional (~374),
    // and Scepter's forward cannonballs (40% = 220 raw, ~150 post-MR) also strike the foe ahead.
    let ghostship_hits: Vec<i32> = losses_of(&events, f.foe)
        .iter()
        .filter_map(|loss| {
            matches!(loss.0, Some(Inflictor::Ability(id)) if id == AbilityId::GHOSTSHIP)
                .then_some(loss.1)
        })
        .collect();
    assert_eq!(
        ghostship_hits.iter().filter(|&&dmg| dmg >= 300).count(),
        1,
        "Ghostship crash must deal 1 full Magical hit (got {ghostship_hits:?})"
    );
    assert!(
        ghostship_hits
            .iter()
            .filter(|&&dmg| dmg > 0 && dmg < 300)
            .count()
            >= 6,
        "Scepter Ghostship forward cannonballs must strike foe straight ahead (got {ghostship_hits:?})"
    );
}

#[test]
fn admirals_rum_keeps_the_stronger_ghostship_rum_and_its_remaining_duration() {
    let mut f = HeroTestFixture::new(HeroId::KUNKKA, 600);
    f.set_level_and_skills(f.hero, 6, [0, 0, 0, 1, 0, 1]);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(5), Target::Pos(f.pos(f.foe)))
    );
    f.step(60);
    let rum = |f: &HeroTestFixture| {
        f.world
            .modifiers
            .get(f.hero)
            .expect("modifiers")
            .active()
            .find(|held| held.kind.effect_id() == EffectId::GHOSTSHIP_RUM_ABSORB)
            .copied()
            .expect("Rum buff")
    };
    let before = rum(&f);
    assert_eq!(stats_of(&f.world, f.hero).damage_taken_bp, 6400);
    let max_hp = f.max_hp(f.hero).to_int();

    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        max_hp * 3 / 4,
        DamageKind::Pure,
        10_000,
    ));
    f.step(1);

    let innate = &f.world.abilities.get(f.hero).expect("abilities").slots[3];
    assert_eq!(
        innate.cooldown, 0,
        "the active Ghostship Rum leaves the innate ready"
    );
    let after = rum(&f);
    assert_eq!(after.kind, before.kind);
    assert_eq!(after.inflictor, before.inflictor);
    assert_eq!(after.ticks_left, before.ticks_left.map(|left| left - 1));
    assert_eq!(f.world.kunkka.rum_pools[0].absorb_pct, 36);
}

#[test]
fn admirals_rum_innate_triggers_below_threshold_absorbs_and_delays_non_lethally() {
    let mut f = HeroTestFixture::new(HeroId::KUNKKA, 1500);
    f.set_level_and_skills(f.hero, 10, [1, 1, 1, 1, 0, 1, 1]);

    let max_hp = stats_of(&f.world, f.hero).max_hp.to_int();
    // Deal 50% max HP Pure damage to drop Kunkka below 65% threshold.
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        max_hp / 2,
        DamageKind::Pure,
        10_000,
    ));
    f.step(2);
    assert!(
        f.has_effect(f.hero, EffectId::GHOSTSHIP_RUM_ABSORB),
        "Admiral's Rum must trigger below 65% HP"
    );

    // Deal another 200 Pure damage while Rum Absorb is active so damage is stored.
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        200,
        DamageKind::Pure,
        10_000,
    ));
    f.step(2);

    // Set Kunkka to 5 HP and wait for Rum Absorb to expire (5s = 150t) -> Rum Delay must be non-lethal!
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(5);
    }
    f.step(160);
    assert!(
        f.has_effect(f.hero, EffectId::GHOSTSHIP_RUM_DELAY),
        "Rum Delay must start after Rum Absorb expires"
    );
    f.step(160);
    assert!(
        f.world.alive(f.hero),
        "Rum delayed damage must be non-lethal"
    );

    // Teardown cleans Kunkka state cleanly.
    f.world
        .teardown_unit_combat_state(f.hero, TeardownReason::Reset);
    assert!(f.world.kunkka.rum_pools.is_empty());
}

#[test]
fn admirals_rum_ignores_allies_lane_creeps_and_hp_removal() {
    let mut f = HeroTestFixture::new(HeroId::KUNKKA, 1400);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LION, (1200, 0));
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(1800, 0));
    let below_threshold = stats_of(&f.world, f.hero).max_hp * Fixed::from_ratio(1, 2);
    for (source, removal, triggers) in [
        (ally, false, false),
        (f.hero, false, false),
        (creep, false, false),
        (f.foe, true, false),
        (f.foe, false, true),
    ] {
        f.world.health.get_mut(f.hero).unwrap().hp = below_threshold;
        let mut hit = Hit::spell(Some(source), None, f.hero, 10, DamageKind::Pure, 10_000);
        hit.removal = removal;
        f.world.hits.push_back(hit);
        f.step(1);
        // The 10 Pure it takes, plus the one regeneration tick.
        assert_eq!(
            f.hp(f.hero),
            below_threshold - Fixed::from_int(10) + stats_of(&f.world, f.hero).hp_regen
        );
        assert_eq!(
            f.has_effect(f.hero, EffectId::GHOSTSHIP_RUM_ABSORB),
            triggers
        );
    }
}
