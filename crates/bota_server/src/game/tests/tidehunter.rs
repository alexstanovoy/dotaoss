//! End-to-end tests for Tidehunter (`npc_dota_hero_tidehunter`, Dota 7.42).

use bota_core::{ModifierKind, Talent, rules};
use bota_proto::{
    AbilityId, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId, Order, SlotId,
    Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, give_spell_block, grant_scepter, grant_shard, grant_talent,
    stats_of,
};
use crate::game::{Dispel, DispelPower, Entity, Modifier, Place, wire_id};

/// Helper to set Tidehunter's 4 learnable abilities `[Q, W, E, R]` (skipping Shard slot 3).
fn set_tide_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    f.set_level_and_skills(f.hero, hero_level, [q, w, e, 0, r]);
}

/// Steps `ticks` ticks and returns every event with the tick it happened in (1 for the first step).
fn events_over(f: &mut HeroTestFixture, ticks: u32) -> Vec<(u32, EventKind)> {
    let mut happened = Vec::new();
    for tick in 1..=ticks {
        for event in f.world.advance_trusted(&[]) {
            happened.push((tick, event.kind()));
        }
    }
    happened
}

/// The blows of `ability` that landed among `events`, as (tick, victim, health lost reported):
/// no regeneration and no auto attack mixed in.
fn blows_of(
    events: &[(u32, EventKind)],
    ability: AbilityId,
) -> Vec<(u32, bota_proto::EntityId, i32)> {
    events
        .iter()
        .filter_map(|(tick, kind)| match kind {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if *id == ability => Some((*tick, *target, *amount)),
            _ => None,
        })
        .collect()
}

/// A physical hero attack of `amount` on the Tidehunter, steps one tick and returns what it cost.
fn physical_hit_on_hero(f: &mut HeroTestFixture, amount: i32) -> i32 {
    // Nobody swings of their own accord: the blow measured is the only one.
    f.world.set_order(f.hero, crate::game::UnitOrder::Stand);
    f.world.set_order(f.foe, crate::game::UnitOrder::Stand);
    f.world.hits.push_back(crate::game::Hit {
        attack: true,
        spell: false,
        striker: Some(bota_core::Striker::MeleeHero),
        ..crate::game::Hit::spell(
            Some(f.foe),
            None,
            f.hero,
            amount,
            DamageKind::Physical,
            rules::NOMINAL_BP,
        )
    });
    let hero = wire_id(f.hero);
    events_over(f, 1)
        .iter()
        .filter_map(|(_, kind)| match kind {
            EventKind::Damaged { target, amount, .. } if *target == hero => Some(*amount),
            _ => None,
        })
        .sum()
}

#[test]
fn gush_damages_slows_reduces_armor_and_is_basic_dispellable() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 400);
    set_tide_skills(&mut f, 7, 4, 0, 0, 0);
    let armor_before = stats_of(&f.world, f.foe).armor;
    let ms_before = stats_of(&f.world, f.foe).move_speed;

    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    // Rank-four Gush’s 280 Magical through 27% resistance.
    assert_eq!(
        f.step_hits_of(20, f.foe, Inflictor::Ability(AbilityId::GUSH)),
        [205]
    );
    let st = stats_of(&f.world, f.foe);
    assert_eq!((armor_before - st.armor).to_int(), 6);
    // Pudge walks at 280; 40% slower is 168.
    assert_eq!(ms_before.to_int(), 280);
    assert_eq!(st.move_speed.to_int(), 168);
    assert!(f.has_modifier(f.foe, |m| m.kind.effect_id() == EffectId::TIDEHUNTER_GUSH));

    // Basic dispel removes Gush.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    f.world.ensure_stats(f.foe);
    assert!(!f.has_modifier(f.foe, |m| m.kind.effect_id() == EffectId::TIDEHUNTER_GUSH));
    assert_eq!(stats_of(&f.world, f.foe).armor, armor_before);

    // Spell Block absorbs unit-target Gush on impact.
    give_spell_block(&mut f.world, f.foe);
    f.world.abilities.get_mut(f.hero).expect("book").slots[0].cooldown = 0;
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let events = events_over(&mut f, 20);
    assert_eq!(blows_of(&events, AbilityId::GUSH), []);
    assert!(!f.has_modifier(f.foe, |m| m.kind.effect_id() == EffectId::TIDEHUNTER_GUSH));
}

#[test]
fn gush_talents_increase_slow_damage_and_armor_reduction() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 400);
    set_tide_skills(&mut f, 20, 4, 0, 0, 0);
    grant_talent(&mut f.world, f.hero, Talent::GushSlow);
    grant_talent(&mut f.world, f.hero, Talent::GushDamage);
    grant_talent(&mut f.world, f.hero, Talent::GushArmor);
    let armor_before = stats_of(&f.world, f.foe).armor;
    let ms_before = stats_of(&f.world, f.foe).move_speed.to_int();

    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    // Rank-four Gush’s 280 plus 90 from the damage talent through 27% resistance.
    assert_eq!(
        f.step_hits_of(20, f.foe, Inflictor::Ability(AbilityId::GUSH)),
        [271]
    );
    // -6 base + -4 talent = -10 armor.
    let st = stats_of(&f.world, f.foe);
    assert_eq!((armor_before - st.armor).to_int(), 10);
    // -60% slow (40% + 20%): Pudge's 280 becomes 112.
    assert_eq!(ms_before, 280);
    assert_eq!(st.move_speed.to_int(), 112);
}

#[test]
fn gush_scepter_becomes_ground_wave_with_lower_cd_and_hits_multiple_enemies() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 500);
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (900, 0));
    set_tide_skills(&mut f, 7, 4, 0, 0, 0);
    grant_scepter(&mut f.world, f.hero);

    // Cast at a ground point 1200 units away (past normal 700 range, within 2200 Scepter range).
    let aim = f.mid + Vec2::from_ints(1200, 0);
    f.cast(0, 0, Target::Pos(aim));
    let events = events_over(&mut f, 35);

    // The Scepter wave carries the same 280 Magical into each 27%-resistant hero.
    let blows = blows_of(&events, AbilityId::GUSH);
    assert_eq!(
        blows
            .iter()
            .map(|&(_, target, amount)| (target, amount))
            .collect::<Vec<_>>(),
        [(wire_id(f.foe), 205), (wire_id(foe2), 205)]
    );
    assert!(f.has_modifier(f.foe, |m| m.kind.effect_id() == EffectId::TIDEHUNTER_GUSH));
    assert!(f.has_modifier(foe2, |m| m.kind.effect_id() == EffectId::TIDEHUNTER_GUSH));
    // Scepter cooldown is 7s (210 ticks) instead of 12s (360 ticks), counted from the cast.
    let cast_tick = events
        .iter()
        .find_map(|(tick, kind)| {
            matches!(kind, EventKind::AbilityCast { caster, .. } if *caster == wire_id(f.hero))
                .then_some(*tick)
        })
        .expect("the hero casts Gush");
    let cd = f.world.abilities.get(f.hero).expect("book").slots[0].cooldown;
    assert_eq!(cd, 210 - (35 - cast_tick));
}

#[test]
fn kraken_shell_passive_blocks_hero_and_half_vs_creep_and_breaks() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 120);
    set_tide_skills(&mut f, 7, 0, 4, 0, 0);
    // Let even-level Leviathan's Catch stacks settle before measuring damage.
    f.step(1);
    let hp_before = f.hp(f.hero);
    f.world.hits.push_back(crate::game::Hit {
        proc: None,
        blockable_source_team: None,
        source: Some(f.foe),
        inflictor: None,
        target: f.hero,
        amount: 100,
        kind: DamageKind::Physical,
        damage_amp_bp: rules::NOMINAL_BP,
        attack: true,
        spell: false,
        striker: Some(bota_core::Striker::MeleeHero),
        pierces: true,
        pierces_immunity: false,
        uphill: false,
        effect: crate::game::HitEffect::None,
        laid: crate::game::Laid::NONE,
        removal: false,
        spares: false,
        reflected: false,
        riders: crate::game::Riders::NONE,
        category: crate::game::Category::Plain,
        no_lifesteal: false,
        chaos_strike: false,
        vendetta: None,
        tidebringer: None,
        proc_item: None,
    });
    f.step(1);
    let taken_with_shell = (hp_before - f.hp(f.hero)).to_int();

    // Now apply Break and repeat identical 100-damage hero attack.
    f.world
        .modifiers
        .get_mut(f.hero)
        .expect("mods")
        .put(Modifier::new(
            ModifierKind::Broken,
            Some(f.foe),
            None,
            Some(60),
        ));
    f.world.ensure_stats(f.hero);
    let hp_before_broken = f.hp(f.hero);
    f.world.hits.push_back(crate::game::Hit {
        proc: None,
        blockable_source_team: None,
        source: Some(f.foe),
        inflictor: None,
        target: f.hero,
        amount: 100,
        kind: DamageKind::Physical,
        damage_amp_bp: rules::NOMINAL_BP,
        attack: true,
        spell: false,
        striker: Some(bota_core::Striker::MeleeHero),
        pierces: true,
        pierces_immunity: false,
        uphill: false,
        effect: crate::game::HitEffect::None,
        laid: crate::game::Laid::NONE,
        removal: false,
        spares: false,
        reflected: false,
        riders: crate::game::Riders::NONE,
        category: crate::game::Category::Plain,
        no_lifesteal: false,
        chaos_strike: false,
        vendetta: None,
        tidebringer: None,
        proc_item: None,
    });
    f.step(1);
    let taken_broken = (hp_before_broken - f.hp(f.hero)).to_int();
    assert!(
        taken_with_shell < taken_broken - 40,
        "Kraken Shell should block 75 pre-armor: with={taken_with_shell}, broken={taken_broken}"
    );

    // Pure formula checks for 50% creep penalty & non-stacking with Vanguard.
    assert_eq!(bota_core::kraken_shell_block(3, false, false, 0), 75);
    assert_eq!(bota_core::kraken_shell_block(3, false, true, 0), 37);
    assert_eq!(bota_core::kraken_shell_block(3, true, false, 0), 150);
    // Vanguard does not stack on top of Kraken Shell L4 (75 > 50).
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::VANGUARD);
    f.world
        .modifiers
        .get_mut(f.hero)
        .expect("mods")
        .0
        .retain(|m| m.kind != ModifierKind::Broken);
    f.world.ensure_stats(f.hero);
    let hp_vanguard = f.hp(f.hero);
    f.world.hits.push_back(crate::game::Hit {
        proc: None,
        blockable_source_team: None,
        source: Some(f.foe),
        inflictor: None,
        target: f.hero,
        amount: 100,
        kind: DamageKind::Physical,
        damage_amp_bp: rules::NOMINAL_BP,
        attack: true,
        spell: false,
        striker: Some(bota_core::Striker::MeleeHero),
        pierces: true,
        pierces_immunity: false,
        uphill: false,
        effect: crate::game::HitEffect::None,
        laid: crate::game::Laid::NONE,
        removal: false,
        spares: false,
        reflected: false,
        riders: crate::game::Riders::NONE,
        category: crate::game::Category::Plain,
        no_lifesteal: false,
        chaos_strike: false,
        vendetta: None,
        tidebringer: None,
        proc_item: None,
    });
    f.step(1);
    let taken_vanguard = (hp_vanguard - f.hp(f.hero)).to_int();
    assert!(
        (taken_vanguard - taken_with_shell).abs() <= 2,
        "Vanguard must not stack with Kraken Shell: vanguard={taken_vanguard}, shell={taken_with_shell}"
    );
}

#[test]
fn kraken_shell_active_doubles_block_and_slows_self() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 150);
    set_tide_skills(&mut f, 7, 0, 4, 0, 0);
    let ms_before = stats_of(&f.world, f.hero).move_speed.to_int();

    f.cast(0, 1, Target::None);
    f.step(2);

    assert!(f.has_modifier(f.hero, |m| {
        m.kind.effect_id() == EffectId::TIDEHUNTER_KRAKEN_SHELL_BOOST
    }));
    let ms_after = stats_of(&f.world, f.hero).move_speed.to_int();
    assert_eq!(ms_after, ms_before * 60 / 100);

    // Active boost doubles L4 block (75 -> 150), fully blocking a 140-damage physical hero attack.
    assert_eq!(physical_hit_on_hero(&mut f, 140), 0);
}

#[test]
fn kraken_shell_strong_dispels_at_threshold_and_triggers_l20_anchor_smash() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 200);
    set_tide_skills(&mut f, 20, 0, 4, 4, 0);
    grant_talent(&mut f.world, f.hero, Talent::KrakenShellSmash);

    // Stun Tidehunter (requires Strong Dispel to remove).
    f.world
        .modifiers
        .get_mut(f.hero)
        .expect("mods")
        .put(Modifier::new(
            ModifierKind::Stunned,
            Some(f.foe),
            None,
            Some(150),
        ));
    f.world.ensure_stats(f.hero);
    assert!(f.world.held(f.hero));

    let foe_hp_before = f.hp(f.foe);
    // Deal 500 Pure hero damage (>= 450 L4 cleanse threshold).
    f.world.push_spell_hit(
        Some(f.foe),
        AbilityId::MEAT_HOOK,
        f.hero,
        500,
        DamageKind::Pure,
        rules::NOMINAL_BP,
    );
    f.step(1);

    assert!(
        !f.world.held(f.hero),
        "Kraken Shell must Strong Dispel stun"
    );
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "L20 talent must trigger 50% Anchor Smash on nearby enemy"
    );
    assert!(f.has_modifier(f.foe, |m| {
        m.kind.effect_id() == EffectId::TIDEHUNTER_ANCHOR_SMASH
    }));
}

#[test]
fn anchor_smash_deals_instant_physical_attack_and_reduces_base_damage() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 250);
    set_tide_skills(&mut f, 10, 0, 0, 4, 0);
    let hp_before = f.hp(f.foe);
    let dmg_before = stats_of(&f.world, f.foe).damage;
    // Pudge: 45 base damage and 25 strength.
    assert_eq!(dmg_before, 70);

    f.cast(0, 2, Target::None);
    f.step(15);

    assert!(
        f.hp(f.foe) < hp_before,
        "Anchor Smash must damage enemy in radius"
    );
    assert!(f.has_modifier(f.foe, |m| {
        m.kind.effect_id() == EffectId::TIDEHUNTER_ANCHOR_SMASH
    }));
    let dmg_after = stats_of(&f.world, f.foe).damage;
    // -40% damage reduction at L4 on the 70 (45 base and 25 from strength): 42.
    assert_eq!(dmg_after, 42);

    // L10 talent increases reduction to -50%.
    grant_talent(&mut f.world, f.hero, Talent::AnchorSmashReduction);
    f.world.abilities.get_mut(f.hero).expect("book").slots[2].cooldown = 0;
    f.cast(0, 2, Target::None);
    f.step(15);
    let dmg_talented = stats_of(&f.world, f.foe).damage;
    // -50% with the talent: 35.
    assert_eq!(dmg_talented, 35);

    // Against a Debuff Immune (BKB) enemy: physical attack damage still lands, debuff is blocked.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    f.world
        .modifiers
        .get_mut(f.foe)
        .expect("mods")
        .put(Modifier::new(
            ModifierKind::SpellImmunity,
            Some(f.foe),
            None,
            Some(120),
        ));
    f.world.ensure_stats(f.foe);
    let bkb_hp_before = f.hp(f.foe);
    f.world.abilities.get_mut(f.hero).expect("book").slots[2].cooldown = 0;
    f.cast(0, 2, Target::None);
    f.step(15);
    assert!(
        f.hp(f.foe) < bkb_hp_before,
        "Anchor Smash physical attack damage must pierce BKB"
    );
    assert!(
        !f.has_modifier(f.foe, |m| {
            m.kind.effect_id() == EffectId::TIDEHUNTER_ANCHOR_SMASH
        }),
        "Anchor Smash damage-reduction debuff must be blocked by BKB"
    );
}

#[test]
fn anchor_smash_l25_talent_damages_buildings_at_50_pct() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 600);
    set_tide_skills(&mut f, 25, 0, 0, 4, 0);
    let tower = f.world.spawn_building(
        bota_core::tower_def(1),
        Team::Dire,
        f.mid + Vec2::from_ints(200, 0),
        Place::Tower { lane: 1, tier: 1 },
    );
    f.world.refresh_stats();
    let tower_hp = f.hp(tower);

    // Without L25 talent, tower takes 0 damage.
    f.cast(0, 2, Target::None);
    f.step(15);
    assert_eq!(f.hp(tower), tower_hp);

    // With L25 talent, tower takes 50% Anchor Smash physical damage.
    grant_talent(&mut f.world, f.hero, Talent::AnchorSmashBuildings);
    f.world.abilities.get_mut(f.hero).expect("book").slots[2].cooldown = 0;
    f.cast(0, 2, Target::None);
    f.step(15);
    assert!(
        f.hp(tower) < tower_hp,
        "L25 Anchor Smash must damage buildings"
    );
}

#[test]
fn ravage_expanding_ring_stuns_hits_invisible_and_delays_damage() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 200);
    let far_foe = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (900, 0));
    set_tide_skills(&mut f, 18, 0, 0, 0, 3);
    grant_talent(&mut f.world, f.hero, Talent::RavageCooldown);
    grant_talent(&mut f.world, f.hero, Talent::RavageStun);

    // Hide the near foe with Invisibility Rune — Ravage must still hit invisible units.
    f.world
        .modifiers
        .get_mut(f.foe)
        .expect("mods")
        .put(Modifier::new(
            ModifierKind::RuneDisguise,
            None,
            None,
            Some(300),
        ));
    f.world.ensure_stats(f.foe);
    assert!(stats_of(&f.world, f.foe).hides);

    // The knock-up of 16 ticks (0.533 s) comes from the replays: Dota's KV does not hold it.
    assert_eq!(rules::RAVAGE_AIR_TIME_TICKS, 16);
    f.cast(0, 4, Target::None);
    let (mut events, mut stunned_near, mut stunned_far) = (Vec::new(), None, None);
    for tick in 1..=70 {
        events.extend(
            f.world
                .advance_trusted(&[])
                .into_iter()
                .map(|event| (tick, event.kind())),
        );
        if stunned_near.is_none() && f.world.held(f.foe) {
            stunned_near = Some(tick);
        }
        if stunned_far.is_none() && f.world.held(far_foe) {
            stunned_far = Some(tick);
        }
    }
    let (stunned_near, stunned_far) = (
        stunned_near.expect("the invisible near foe is stunned by Ravage"),
        stunned_far.expect("the far foe is stunned once the ring reaches 900u"),
    );
    // The ring runs at 725 a second: the 700 units between the two foes take 29 ticks.
    assert_eq!(stunned_far - stunned_near, 29);
    // Ravage deals 455 Magical through 27% resistance, 16 ticks after the stun.
    let landed = |victim: Entity| -> Vec<(u32, i32)> {
        blows_of(&events, AbilityId::RAVAGE)
            .into_iter()
            .filter(|(_, hit, _)| *hit == wire_id(victim))
            .map(|(tick, _, amount)| (tick, amount))
            .collect()
    };
    assert_eq!(landed(f.foe), [(stunned_near + 16, 333)]);
    assert_eq!(landed(far_foe), [(stunned_far + 16, 333)]);

    // Verify L15 cooldown talent (-15s on 140s -> 125s = 3750 ticks), counted from the cast.
    let cast_tick = events
        .iter()
        .find_map(|(tick, kind)| {
            matches!(kind, EventKind::AbilityCast { caster, .. } if *caster == wire_id(f.hero))
                .then_some(*tick)
        })
        .expect("the hero casts Ravage");
    let cd = f.world.abilities.get(f.hero).expect("book").slots[4].cooldown;
    assert_eq!(cd, 3750 - (70 - cast_tick));
}

#[test]
fn dead_in_the_water_shard_leashes_clamps_speed_and_anchor_is_destructible() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 250);
    set_tide_skills(&mut f, 12, 0, 0, 0, 0);
    grant_shard(&mut f.world, f.hero);

    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert!(f.has_modifier(f.foe, |m| {
        m.kind.effect_id() == EffectId::TIDEHUNTER_DEAD_IN_THE_WATER
    }));
    assert_eq!(f.world.tidehunter.anchors.len(), 1);
    let anchor = f.world.tidehunter.anchors[0].anchor;
    assert!(f.world.alive(anchor));

    // Walk victim far away (> 350 chain length): speed clamps to 100 and anchor drags behind.
    let anchor_start = f.world.pos(anchor).expect("anchor pos");
    f.order(
        1,
        Order::Move {
            target: Target::Pos(f.mid + Vec2::from_ints(1200, 0)),
        },
    );
    f.step(55);
    assert_eq!(stats_of(&f.world, f.foe).move_speed.to_int(), 100);
    let anchor_moved = f.world.pos(anchor).expect("anchor pos");
    assert!(
        anchor_moved.x > anchor_start.x,
        "anchor must drag behind victim"
    );

    // 4 hero attacks destroy the anchor and immediately remove the leash.
    for _ in 0..4 {
        f.world.hits.push_back(crate::game::Hit {
            proc: None,
            blockable_source_team: None,
            source: Some(f.foe),
            inflictor: None,
            target: anchor,
            amount: 50,
            kind: DamageKind::Physical,
            damage_amp_bp: rules::NOMINAL_BP,
            attack: true,
            spell: false,
            striker: Some(bota_core::Striker::MeleeHero),
            pierces: true,
            pierces_immunity: false,
            uphill: false,
            effect: crate::game::HitEffect::None,
            laid: crate::game::Laid::NONE,
            removal: false,
            spares: false,
            reflected: false,
            riders: crate::game::Riders::NONE,
            category: crate::game::Category::Plain,
            no_lifesteal: false,
            chaos_strike: false,
            vendetta: None,
            tidebringer: None,
            proc_item: None,
        });
        f.step(1);
    }
    f.step(2);
    assert!(
        !f.world.alive(anchor),
        "anchor must die after 4 hero attacks"
    );
    assert!(
        !f.has_modifier(f.foe, |m| {
            m.kind.effect_id() == EffectId::TIDEHUNTER_DEAD_IN_THE_WATER
        }),
        "destroying anchor must remove Dead in the Water leash"
    );
}

#[test]
fn dead_in_the_water_projectile_is_disjointable() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 320);
    set_tide_skills(&mut f, 12, 1, 1, 1, 1);
    grant_shard(&mut f.world, f.hero);

    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    let mut in_flight = false;
    for _ in 0..20 {
        f.step(1);
        if f.world.entities.iter().any(|e| {
            f.world.tracking.get(e).is_some_and(|p| {
                matches!(
                    p.payload,
                    crate::game::TrackingPayload::DeadInTheWater { .. }
                ) && p.disjointable
            })
        }) {
            in_flight = true;
            break;
        }
    }
    assert!(
        in_flight,
        "Dead in the Water projectile must be disjointable"
    );
    f.world.disjoint(f.foe);
    f.step(25);
    assert!(
        !f.has_modifier(f.foe, |m| {
            m.kind.effect_id() == EffectId::TIDEHUNTER_DEAD_IN_THE_WATER
        }),
        "disjointed Dead in the Water must not leash victim"
    );
}

#[test]
fn leviathans_catch_grants_stacks_on_even_levels_and_hero_kill_fish() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 120);
    set_tide_skills(&mut f, 4, 4, 0, 0, 0);
    f.step(2);

    // Level 4 has 2 even levels (2 and 4) -> 2 stacks (+10 max HP, +4 attack range).
    let stacks_at_4 = f
        .world
        .modifiers
        .get(f.hero)
        .expect("mods")
        .count_of(ModifierKind::leviathans_catch);
    assert_eq!(stacks_at_4, 2);
    assert_eq!(stats_of(&f.world, f.hero).attack_range.to_int(), 150 + 4);

    // Kill enemy hero: spawns a fish near the foe; since Tidehunter is within 150u, he eats it.
    f.world.kill_by_hp_removal(f.hero, f.foe);
    assert_eq!(f.world.tidehunter.fish.len(), 1);
    f.step(2);
    assert!(
        f.world.tidehunter.fish.is_empty(),
        "Tidehunter must eat nearby fish"
    );
    let stacks_after_fish = f
        .world
        .modifiers
        .get(f.hero)
        .expect("mods")
        .count_of(ModifierKind::leviathans_catch);
    assert_eq!(stacks_after_fish, 3);
    assert_eq!(stats_of(&f.world, f.hero).attack_range.to_int(), 150 + 6);
}

#[test]
fn scepter_gush_wave_reveals_enemies_in_fog() {
    let mut fog = HeroTestFixture::new(HeroId::TIDEHUNTER, 1950);
    fog.world.all_vision = false;
    fog.world.refresh_sight();
    assert!(!fog.world.shows(Team::Radiant, fog.foe));
    set_tide_skills(&mut fog, 7, 4, 0, 0, 0);
    grant_scepter(&mut fog.world, fog.hero);
    fog.cast(0, 0, Target::Pos(fog.mid + Vec2::from_ints(1950, 0)));
    let mut saw_in_fog = false;
    for _ in 0..55 {
        fog.step(1);
        if fog.world.shows(Team::Radiant, fog.foe) {
            saw_in_fog = true;
            break;
        }
    }
    assert!(saw_in_fog, "Scepter Gush wave must reveal enemies in fog");
}

#[test]
fn dead_in_the_water_anchor_and_fish_are_visible_without_true_sight_and_destructible_by_attack_order()
 {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 220);
    f.world.all_vision = false;
    set_tide_skills(&mut f, 12, 0, 0, 0, 0);
    grant_shard(&mut f.world, f.hero);
    f.world.refresh_stats();
    f.world.refresh_sight();

    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert_eq!(f.world.tidehunter.anchors.len(), 1);
    let anchor = f.world.tidehunter.anchors[0].anchor;
    const {
        assert!(!bota_core::DEAD_IN_THE_WATER_ANCHOR.hides);
        assert!(!bota_core::DEAD_IN_THE_WATER_ANCHOR.neutral_ward_target);
        assert!(!bota_core::LEVIATHANS_CATCH_FISH.hides);
        assert!(!bota_core::LEVIATHANS_CATCH_FISH.neutral_ward_target);
    };
    assert!(
        f.world.shows(Team::Dire, anchor),
        "enemy hero without True Sight must see the Dead in the Water anchor"
    );

    // Enemy hero destroys the anchor via a real Order::Attack (4 hero attacks).
    f.order(
        1,
        Order::Attack {
            target: Target::Unit(wire_id(anchor)),
        },
    );
    f.step(180);
    assert!(
        !f.world.alive(anchor),
        "enemy hero must destroy the anchor via real Order::Attack without True Sight"
    );
    assert!(
        !f.has_modifier(f.foe, |m| {
            m.kind.effect_id() == EffectId::TIDEHUNTER_DEAD_IN_THE_WATER
        }),
        "destroying the anchor via Order::Attack must remove the Dead in the Water leash"
    );
}

#[test]
fn kraken_shell_counts_player_damage_from_either_team_and_self() {
    use super::support::{put_from, put_on};

    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 1500);
    set_tide_skills(&mut f, 20, 0, 4, 0, 0);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::LION, (1400, 0));
    let roshan = f.world.spawn_unit(
        &bota_core::ROSHAN,
        Team::Neutral,
        f.mid + Vec2::from_ints(1700, 0),
    );
    let max_hp = stats_of(&f.world, f.hero).max_hp;
    put_on(
        &mut f.world,
        f.hero,
        ModifierKind::Barrier {
            effect: EffectId::RUNE_SHIELD,
            dispel: bota_core::Dispel::No,
            kind: bota_core::BarrierKind::All,
            remaining: 500,
        },
        100,
    );

    for (source, removal, reflected, absorbed, cleanses) in [
        (f.foe, false, false, true, false),
        (f.foe, true, false, false, false),
        (roshan, false, false, false, false),
        (ally, false, false, false, false),
        (f.hero, false, false, false, false),
        (f.foe, false, true, false, true),
        (f.foe, false, false, false, true),
    ] {
        put_from(&mut f.world, f.hero, ModifierKind::Stunned, f.foe, 100);
        f.world.health.get_mut(f.hero).unwrap().hp = max_hp;
        let mut hit =
            crate::game::Hit::spell(Some(source), None, f.hero, 500, DamageKind::Pure, 10_000);
        hit.removal = removal;
        hit.reflected = reflected;
        f.world.hits.push_back(hit);
        f.step(1);
        assert_eq!(f.hp(f.hero) < max_hp, !absorbed);
        assert_eq!(
            f.world.held(f.hero),
            !cleanses,
            "source {source:?}, removal {removal}, reflected {reflected}, absorbed {absorbed}"
        );
    }
}

#[test]
fn silver_edge_break_disables_kraken_shell_until_immunity_suppresses_it() {
    use crate::game::Hit;

    let mut fixture = HeroTestFixture::new(HeroId::TIDEHUNTER, 120);
    set_tide_skills(&mut fixture, 7, 0, 4, 0, 0);
    fixture.step(1);
    let lost = |fixture: &mut HeroTestFixture| {
        let before = fixture.hp(fixture.hero);
        fixture.world.hits.push_back(Hit {
            attack: true,
            spell: false,
            striker: Some(bota_core::Striker::MeleeHero),
            ..Hit::spell(
                Some(fixture.foe),
                None,
                fixture.hero,
                100,
                DamageKind::Physical,
                rules::NOMINAL_BP,
            )
        });
        fixture.step(1);
        (before - fixture.hp(fixture.hero)).to_int()
    };

    let blocked = lost(&mut fixture);
    fixture.world.put_modifier(
        fixture.hero,
        Modifier::new(
            ModifierKind::SilverEdgeBreak,
            Some(fixture.foe),
            None,
            Some(60),
        ),
    );
    let broken = lost(&mut fixture);
    assert!(
        broken > blocked + 40,
        "Kraken Shell still blocked with Break"
    );

    fixture.world.put_modifier(
        fixture.hero,
        Modifier::new(
            ModifierKind::SpellImmunity,
            Some(fixture.hero),
            None,
            Some(60),
        ),
    );
    assert!(
        (lost(&mut fixture) - blocked).abs() <= 1,
        "immunity should restore Kraken Shell"
    );
}

/// The blows a rank-one Anchor Smash cast lays on the fixture's foe, one per cast.
fn anchor_smash_blows_on_foe(f: &mut HeroTestFixture, casts: usize) -> Vec<crate::game::Hit> {
    (0..casts)
        .map(|_| {
            f.world.hits.clear();
            assert!(f.world.cast_anchor_smash(f.hero, 0));
            let blows: Vec<_> = f
                .world
                .hits
                .iter()
                .filter(|hit| hit.target == f.foe)
                .copied()
                .collect();
            assert_eq!(blows.len(), 1, "one Anchor Smash blow per victim");
            blows[0]
        })
        .collect()
}

#[test]
fn anchor_smash_rolls_attack_crits_on_enemy_heroes() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 150);
    set_tide_skills(&mut f, 1, 0, 0, 1, 0);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::DAEDALUS);
    f.world.refresh_stats();
    let blows = anchor_smash_blows_on_foe(&mut f, 30);
    let critical = |hit: &crate::game::Hit| hit.category == crate::game::Category::Critical;
    // Build 6997: with Daedalus, 13 of 45 smashes on a hero were critical.
    assert!(blows.iter().any(critical), "Daedalus crits Anchor Smash");
    assert!(
        blows.iter().any(|hit| !critical(hit)),
        "not every smash is critical"
    );
}

#[test]
fn anchor_smash_lifesteals_from_enemy_heroes() {
    let mut f = HeroTestFixture::new(HeroId::TIDEHUNTER, 150);
    set_tide_skills(&mut f, 1, 0, 0, 1, 0);
    super::hero_harness::give_item_key(&mut f.world, f.hero, 0, "item_satanic");
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(300)),
        );
    }
    f.world.health.get_mut(f.hero).expect("health").hp = Fixed::from_int(300);
    f.world.refresh_stats();
    let (tide_before, foe_before) = (f.hp(f.hero), f.hp(f.foe));
    assert!(f.world.cast_anchor_smash(f.hero, 0));
    f.step(1);
    let dealt = (foe_before - f.hp(f.foe)).to_int();
    let healed = (f.hp(f.hero) - tide_before).to_int();
    assert!(dealt > 0, "the smash lands");
    // Build 6997: Satanic healed a quarter of every smash (121 of 485).
    assert!(
        healed >= dealt / 5,
        "Satanic lifesteals off the smash: dealt {dealt}, healed {healed}"
    );
}
