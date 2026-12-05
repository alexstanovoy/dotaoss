//! Medusa (`npc_dota_hero_medusa`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, Angle, DamageKind, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Entity, Event, Hit, Modifier, World, wire_id};

/// The events of the next `ticks` ticks.
fn run(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks).flat_map(|_| f.world.step()).collect()
}

/// The damage `events` tell of on `target`: what hit it, as which kind, for how much.
fn blows_on(events: &[Event], target: Entity) -> Vec<(DamageKind, i32)> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target: hit,
                kind,
                amount,
                ..
            } if hit == wire_id(target) => Some((kind, amount)),
            _ => None,
        })
        .collect()
}

/// Whether two fixed-point values differ by no more than float rounding.
fn near(a: Fixed, b: Fixed) -> bool {
    (a - b).abs() <= Fixed::from_ratio(1, 1000)
}

fn medusa_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::MEDUSA, enemy_offset)
}

fn mana_of(world: &World, unit: Entity) -> i32 {
    world.mana.get(unit).expect("mana").mana.to_int()
}

fn set_medusa_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::SPLIT_SHOT => q,
                    AbilityId::MYSTIC_SNAKE => w,
                    AbilityId::GORGON_GRASP => e,
                    AbilityId::STONE_GAZE => r,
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

fn apply_bkb(world: &mut World, unit: Entity) {
    world.put_modifier(
        unit,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SERPENT_WARD,
                stackable: false,
                delta: bota_core::StatDelta {
                    magic_resist_pct: 60,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::DEBUFF_IMMUNE,
            },
            None,
            None,
            Some(300),
        ),
    );
    world.refresh_stats();
}

#[test]
fn mana_shield_uses_the_current_hero_level_for_damage_per_mana() {
    for level in [1, 20] {
        let mut f = medusa_arena(400);
        set_medusa_skills(&mut f, level, 0, 0, 0, 0);
        f.world.fill_pools(f.hero);
        let mana = |world: &World| world.mana.get(f.hero).expect("mana").mana;
        let before = mana(&f.world);
        f.world.resolve_single_hit_now(Hit::spell(
            Some(f.foe),
            None,
            f.hero,
            100,
            DamageKind::Pure,
            bota_core::rules::NOMINAL_BP,
        ));
        // KV absorbs 98%, at 2.0 + 0.1 per hero level. A shield debits the ceiling
        // of the cost in fixed-point units, so an absorbed fraction never spends less.
        let divisor = 20 + i32::from(level);
        let expected = ((980 * Fixed::ONE.raw) + divisor - 1) / divisor;
        assert_eq!((before - mana(&f.world)).raw, expected, "level {level}");
    }
}

#[test]
fn medusa_base_stats_and_mana_shield_absorption_unbreakable_and_scaling() {
    let mut f = medusa_arena(400);
    set_medusa_skills(&mut f, 1, 0, 0, 0, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let st = stats_of(&f.world, f.hero);
    assert_eq!(st.attributes.strength, Fixed::ZERO, "Medusa has 0 STR");
    assert_eq!(st.max_hp.to_int(), 200, "Medusa L1 max HP is 200");
    assert_eq!(st.move_speed.to_int(), 275, "Medusa base MS is 275");

    // 100 Pure damage at L1: 98 absorbed by Mana Shield at 2.0 dmg/mana (49 mana), ~2 HP lost.
    let mp_before = mana_of(&f.world, f.hero);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        100,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    ));
    let events = run(&mut f, 1);
    let mp_lost_l1 = mp_before - mana_of(&f.world, f.hero);
    assert_eq!(
        blows_on(&events, f.hero),
        [(DamageKind::Pure, 2)],
        "Mana Shield must absorb 98% of 100 damage"
    );
    assert!(
        (45..=52).contains(&mp_lost_l1),
        "Mana Shield L1 should spend ~49 mana for 98 absorbed (mp_lost={mp_lost_l1})"
    );

    // Mana Shield is NOT breakable in 7.42.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(150)),
    );
    f.world.refresh_stats();
    let mp_brk = mana_of(&f.world, f.hero);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        100,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    ));
    let events = run(&mut f, 1);
    assert_eq!(
        blows_on(&events, f.hero),
        [(DamageKind::Pure, 2)],
        "Mana Shield must NOT be breakable in 7.42"
    );
    assert!(
        mp_brk - mana_of(&f.world, f.hero) >= 40,
        "Mana Shield must NOT be breakable in 7.42"
    );

    // Level 20 scaling: 2.0 + 1.9 = 3.9 dmg/mana -> ~25 mana spent for 98 absorbed.
    set_medusa_skills(&mut f, 20, 0, 0, 0, 0);
    f.world.fill_pools(f.hero);
    let mp_l20 = mana_of(&f.world, f.hero);
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        100,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    ));
    f.step(1);
    let mp_lost_l20 = mp_l20 - mana_of(&f.world, f.hero);
    assert!(
        mp_lost_l20 < mp_lost_l1 - 15,
        "Higher hero level must improve Mana Shield efficiency (l1={mp_lost_l1}, l20={mp_lost_l20})"
    );

    // At 0 mana, full damage hits HP.
    if let Some(m) = f.world.mana.get_mut(f.hero) {
        m.mana = Fixed::ZERO;
    }
    f.world.hits.push_back(Hit::spell(
        Some(f.foe),
        None,
        f.hero,
        80,
        DamageKind::Pure,
        bota_core::rules::NOMINAL_BP,
    ));
    let events = run(&mut f, 1);
    assert_eq!(
        blows_on(&events, f.hero),
        [(DamageKind::Pure, 80)],
        "With 0 mana, incoming damage must hit HP directly"
    );
}

#[test]
fn medusa_split_shot_toggle_secondary_arrows_scepter_talent_and_break() {
    let mut f = medusa_arena(350);
    set_medusa_skills(&mut f, 20, 4, 0, 0, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let mpos = f.pos(f.hero);
    let creep1 = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: mpos.x + Fixed::from_int(300),
            y: mpos.y + Fixed::from_int(150),
        },
    );
    let creep2 = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: mpos.x + Fixed::from_int(300),
            y: mpos.y - Fixed::from_int(150),
        },
    );

    let q_slot = slot_of(&f.world, f.hero, AbilityId::SPLIT_SHOT);
    f.cast(0, q_slot, Target::None);
    f.step(2);
    assert!(
        f.has_effect(f.hero, EffectId::MEDUSA_SPLIT_SHOT),
        "Split Shot toggle must apply MEDUSA_SPLIT_SHOT"
    );

    let c1_hp = f.hp(creep1);
    let c2_hp = f.hp(creep2);
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(35);
    assert!(
        f.hp(creep1) < c1_hp && f.hp(creep2) < c2_hp,
        "Split Shot must fire secondary arrows at nearby enemies"
    );

    // Scepter enables attack modifiers on split arrows (Desolator corruption on secondary target).
    grant_scepter(&mut f.world, f.hero);
    give_item(&mut f.world, f.hero, SlotId(0), ItemId::DESOLATOR);
    grant_talent(&mut f.world, f.hero, 4); // L20 +12% Split Shot damage
    let creep3 = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: mpos.x + Fixed::from_int(250),
            y: mpos.y + Fixed::from_int(100),
        },
    );
    f.step(40);
    assert!(
        f.has_effect(creep3, EffectId::DESOLATOR_CORRUPTION),
        "Scepter Split Shot arrows must apply attack modifiers"
    );

    // Break disables secondary arrows.
    let creep4 = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: mpos.x + Fixed::from_int(250),
            y: mpos.y - Fixed::from_int(100),
        },
    );
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(150)),
    );
    f.world.refresh_stats();
    let c4_hp = f.hp(creep4);
    f.step(40);
    assert_eq!(
        f.hp(creep4),
        c4_hp,
        "Break must disable Split Shot secondary arrows"
    );
}

#[test]
fn medusa_mystic_snake_bounces_mana_return_bkb_shard_and_talents() {
    let mut f = medusa_arena(350);
    set_medusa_skills(&mut f, 20, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let fpos = f.pos(f.foe);
    let creep = spawn_creep(
        &mut f.world,
        Team::Dire,
        Vec2 {
            x: fpos.x + Fixed::from_int(150),
            y: fpos.y,
        },
    );
    if let Some(m) = f.world.mana.get_mut(f.hero) {
        m.mana = Fixed::from_int(200);
    }
    let foe_mp = mana_of(&f.world, f.foe);
    let w_slot = slot_of(&f.world, f.hero, AbilityId::MYSTIC_SNAKE);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    let mut events = run(&mut f, 10); // past the 0.2s cast point
    let mp_after_cast = mana_of(&f.world, f.hero);
    events.extend(run(&mut f, 65));

    // Rank-four Mystic Snake deals 240 Magical; each bounce adds 25%.
    assert_eq!(blows_on(&events, f.foe), [(DamageKind::Magical, 176)]);
    assert!(
        mana_of(&f.world, f.foe) >= foe_mp,
        "7.42a: Mystic Snake must NOT drain enemy mana"
    );
    assert_eq!(blows_on(&events, creep), [(DamageKind::Magical, 300)]);
    assert!(
        mana_of(&f.world, f.hero) > mp_after_cast,
        "Mystic Snake must return mana to caster based on target max mana"
    );

    // 7.42a: regular Mystic Snake does NOT petrify even with Shard (only Cold Blooded does).
    grant_shard(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, 2); // L15 -4s Mystic Snake cooldown
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    f.step(30);
    assert!(
        !f.has_effect(f.foe, EffectId::STONE_GAZE_STONE),
        "7.42a: normal Mystic Snake must NOT petrify even with Shard"
    );

    // 7.42 BKB: magical damage hits BKB'd enemy, no petrify or mana drain.
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    apply_bkb(&mut f.world, f.foe);
    let bkb_mp = mana_of(&f.world, f.foe);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    let events: Vec<_> = (0..35).flat_map(|_| f.world.step()).collect();
    // Avatar reduces the rank-four 240 Magical by another 60% after 27% resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::MYSTIC_SNAKE))
        ),
        Some(71)
    );
    assert!(
        !f.has_effect(f.foe, EffectId::STONE_GAZE_STONE),
        "7.42 BKB: Mystic Snake must NOT petrify BKB'd enemy"
    );
    assert!(
        mana_of(&f.world, f.foe) >= bkb_mp - 2,
        "7.42 BKB: Mystic Snake must NOT drain mana from BKB'd enemy"
    );
}

#[test]
fn medusa_gorgon_grasp_rings_root_dot_bkb_and_talents() {
    let mut f = medusa_arena(350);
    set_medusa_skills(&mut f, 18, 0, 0, 4, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    let e_slot = slot_of(&f.world, f.hero, AbilityId::GORGON_GRASP);
    let fpos = f.pos(f.foe);
    f.cast(0, e_slot, Target::Pos(fpos));
    let events: Vec<_> = (0..35).flat_map(|_| f.world.step()).collect();
    // Rank-four Grasp deals 240 Magical through 27% resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::GORGON_GRASP))
        ),
        Some(176)
    );
    assert!(
        f.has_effect(f.foe, EffectId::GORGON_GRASP_ROOT),
        "Gorgon's Grasp must root enemy"
    );
    assert!(f.world.rooted(f.foe), "Target must be rooted");
    assert_eq!(
        stats_of(&f.world, f.foe).turn_rate,
        0,
        "Gorgon's Grasp root must prevent turning"
    );

    // 7.42 BKB: takes Magical burst damage; root is attached dormantly (suppressed while BKB holds,
    // activating if BKB expires mid-duration).
    f.world.refresh_cooldowns(f.hero, false);
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |_| true);
    apply_bkb(&mut f.world, f.foe);
    let bkb_pos = f.pos(f.foe);
    f.cast(0, e_slot, Target::Pos(bkb_pos));
    let events: Vec<_> = (0..40).flat_map(|_| f.world.step()).collect();
    // Avatar reduces the burst by another 60%.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            f.foe,
            Some(bota_proto::Inflictor::Ability(AbilityId::GORGON_GRASP))
        ),
        Some(71)
    );
    assert!(
        f.has_effect(f.foe, EffectId::GORGON_GRASP_ROOT),
        "7.42 BKB: Gorgon's Grasp debuff attaches dormantly under BKB"
    );
    assert!(
        !f.world.rooted(f.foe),
        "7.42 BKB: dormant Gorgon's Grasp root must NOT root while BKB is active"
    );
    // Remove BKB mid-duration -> dormant root activates immediately!
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::SERPENT_WARD
        });
    f.world.refresh_stats();
    assert!(
        f.world.rooted(f.foe),
        "7.42 BKB: dormant Gorgon's Grasp root must activate once BKB expires"
    );

    // Verify exact Gorgon's Grasp DoT DPS without integer truncation (L4 = 48 DPS -> 48 raw over 1.0s).
    let raw_target = spawn_creep(
        &mut f.world,
        Team::Dire,
        f.mid + Vec2::from_ints(-1000, -1000),
    );
    f.world.put_modifier(
        raw_target,
        Modifier::new(
            ModifierKind::Periodic {
                effect: EffectId::GORGON_GRASP_ROOT,
                interval_ticks: 6,
                amount: 48,
                kind: DamageKind::Pure,
                is_heal: false,
                lethal: true,
                since: f.world.tick,
                delta: bota_core::PeriodicStats::ZERO,
                flags: bota_core::ModFlags::ROOTED,
            },
            Some(f.hero),
            Some(bota_proto::Inflictor::Ability(AbilityId::GORGON_GRASP)),
            Some(35),
        ),
    );
    let before = Fixed::from_int(400);
    f.world.health.get_mut(raw_target).unwrap().hp = before;
    let regeneration = stats_of(&f.world, raw_target).hp_regen * Fixed::from_int(30);
    // Five 0.2 s pulses split 48 Pure damage, reporting 10 each.
    assert_eq!(
        f.step_hits_of(
            30,
            raw_target,
            bota_proto::Inflictor::Ability(AbilityId::GORGON_GRASP)
        ),
        [10; 5]
    );
    assert!(near(
        before + regeneration - f.hp(raw_target),
        Fixed::from_int(48)
    ));
}

#[test]
fn medusa_cold_blooded_shard_counter_snake_and_break() {
    let mut f = medusa_arena(350);
    set_medusa_skills(&mut f, 12, 0, 4, 0, 0);
    // Spawn a Dire Lion at seat 2 with Hex (unit-targeted spell) to target Medusa.
    let lion = f.spawn_seated(2, Team::Dire, HeroId::LION, (350, 0));
    f.set_level_and_skills(lion, 6, [0, 1, 0, 0, 0]);
    grant_shard(&mut f.world, f.hero);
    f.world.refresh_stats();

    assert_eq!(
        f.world.carried_level(f.hero, AbilityId::COLD_BLOODED),
        1,
        "Shard must grant Cold Blooded at level 1"
    );

    let hex_slot = slot_of(&f.world, lion, AbilityId::HEX);
    f.cast(2, hex_slot, Target::Unit(wire_id(f.hero)));
    let events: Vec<_> = (0..40).flat_map(|_| f.world.step()).collect();
    // Rank-four 240 Magical through level-six Lion’s INT-derived resistance.
    assert_eq!(
        super::hero_harness::damage_from(
            &events,
            f.hero,
            lion,
            Some(bota_proto::Inflictor::Ability(AbilityId::MYSTIC_SNAKE))
        ),
        Some(170)
    );
    let cb_cd = f
        .world
        .abilities
        .get(f.hero)
        .and_then(|b| b.slots.iter().find(|s| s.id == AbilityId::COLD_BLOODED))
        .map_or(0, |s| s.cooldown);
    assert!(cb_cd > 0, "Cold Blooded must go on cooldown after proccing");
}

#[test]
fn medusa_stone_gaze_facing_petrify_bkb_phys_amp_and_teardown() {
    let mut f = medusa_arena(350);
    set_medusa_skills(&mut f, 18, 0, 0, 0, 3);
    grant_talent(&mut f.world, f.hero, 0); // L10 +12% Stone Gaze bonus physical damage
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Face foe directly toward Medusa (Medusa is to the left of foe, so angle = 32768 = west).
    if let Some(t) = f.world.transform.get_mut(f.foe) {
        t.facing = Angle { brads: 32_768 };
    }
    apply_bkb(&mut f.world, f.foe);

    let r_slot = slot_of(&f.world, f.hero, AbilityId::STONE_GAZE);
    let ms_before = stats_of(&f.world, f.hero).move_speed.to_int();
    f.cast(0, r_slot, Target::None);
    f.step(20);
    assert!(
        f.has_effect(f.hero, EffectId::STONE_GAZE),
        "Stone Gaze must apply self buff"
    );
    assert!(
        near(
            stats_of(&f.world, f.hero).move_speed,
            Fixed::from_int(ms_before).mul_ratio(3, 2)
        ),
        "Stone Gaze speed_boost 50 is +50% of Medusa's move speed"
    );
    assert!(
        f.has_effect(f.foe, EffectId::STONE_GAZE_FACING),
        "Enemy facing Medusa must receive facing slow even through BKB"
    );

    // Step past 60 ticks of facing -> petrified!
    f.step(65);
    assert!(
        f.has_effect(f.foe, EffectId::STONE_GAZE_STONE),
        "Stone Gaze must petrify enemy after 2.0s facing, piercing BKB"
    );
    assert!(f.world.held(f.foe), "Petrified enemy must be stunned");

    // Verify physical damage amplification on petrified target.
    let hp_before = f.hp(f.foe).to_int();
    f.world.hits.push_back(Hit::spell(
        Some(f.hero),
        None,
        f.foe,
        100,
        DamageKind::Physical,
        bota_core::rules::NOMINAL_BP,
    ));
    f.step(1);
    let phys_taken_stoned = hp_before - f.hp(f.foe).to_int();

    // Compare against un-petrified target with same armor.
    f.world
        .remove_modifiers_where(f.foe, crate::game::RemovalReason::Teardown, |h| {
            h.kind.effect_id() == EffectId::STONE_GAZE_STONE
        });
    f.world.refresh_stats();
    let hp_plain = f.hp(f.foe).to_int();
    f.world.hits.push_back(Hit::spell(
        Some(f.hero),
        None,
        f.foe,
        100,
        DamageKind::Physical,
        bota_core::rules::NOMINAL_BP,
    ));
    f.step(1);
    let phys_taken_plain = hp_plain - f.hp(f.foe).to_int();
    assert!(
        phys_taken_stoned > phys_taken_plain + 25,
        "Stone Gaze must amplify Physical damage taken (stoned={phys_taken_stoned}, plain={phys_taken_plain})"
    );

    // Full reset teardown must leave zero lingering Medusa state.
    f.world
        .teardown_unit_combat_state(f.hero, crate::game::TeardownReason::Reset);
    assert!(f.world.medusa.snakes.is_empty());
    assert!(f.world.medusa.grasps.is_empty());
    assert!(f.world.medusa.stone_gazes.is_empty());
}

#[test]
fn medusa_stone_gaze_petrified_illusion_is_buried_cleanly() {
    let mut f = medusa_arena(350);
    set_medusa_skills(&mut f, 18, 0, 0, 0, 3);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    let ill = f.world.spawn_illusion(crate::game::IllusionSpec {
        owner: f.foe,
        template_unit: f.foe,
        pos: f.pos(f.foe),
        facing: Angle { brads: 32_768 },
        dealt_bp: 5_000,
        taken_bp: 20_000,
        item_potency: bota_core::ItemPotency::FULL,
        inflictor: None,
        lifetime: crate::game::IllusionLifetime::OnIllusion(600),
        bounty_override: None,
        copy_hp_mana: false,
    });
    let ill = ill.expect("spawned illusion");
    f.world.put_modifier(
        ill,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    if let Some(t) = f.world.transform.get_mut(ill) {
        t.facing = Angle { brads: 32_768 };
    }
    f.world.refresh_stats();

    let r_slot = slot_of(&f.world, f.hero, AbilityId::STONE_GAZE);
    f.cast(0, r_slot, Target::None);
    f.step(80);
    assert!(
        !f.world.entities.contains(ill),
        "Petrified illusion must be killed and buried through feel_hits -> bury, not left at 0 HP"
    );
}

#[test]
fn stone_gaze_facing_applies_both_slows_before_the_global_stats_pass() {
    let mut f = medusa_arena(300);
    set_medusa_skills(&mut f, 18, 0, 0, 0, 3);
    f.world.transform.get_mut(f.foe).unwrap().facing = Angle { brads: 32_768 };
    let base = stats_of(&f.world, f.foe);
    let slot = slot_of(&f.world, f.hero, AbilityId::STONE_GAZE);
    assert!(
        f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(slot), Target::None)
    );
    f.world.tick_medusa();
    let slowed = stats_of(&f.world, f.foe);
    // Stone Gaze `slow` 35: 35% of move speed, 35 attack speed.
    assert!(
        near(slowed.move_speed, base.move_speed.mul_ratio(65, 100)),
        "{:?} from {:?}",
        slowed.move_speed,
        base.move_speed
    );
    assert!(
        near(slowed.attack_speed, base.attack_speed - Fixed::from_int(35)),
        "{:?} from {:?}",
        slowed.attack_speed,
        base.attack_speed
    );
}

/// 7.42a: Mystic Snake does not drain enemy mana (only restores mana to Medusa on return).
#[test]
fn mystic_snake_does_not_drain_enemy_mana() {
    let mut f = HeroTestFixture::with_foe(HeroId::MEDUSA, HeroId::TINKER, 350);
    set_medusa_skills(&mut f, 20, 0, 4, 0, 0);
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
        );
    }
    f.world.refresh_stats();
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    let before = mana_of(&f.world, f.foe);
    let w_slot = slot_of(&f.world, f.hero, AbilityId::MYSTIC_SNAKE);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    f.step(30);
    assert!(
        mana_of(&f.world, f.foe) >= before,
        "7.42a: Mystic Snake must not drain enemy mana (before={before}, after={})",
        mana_of(&f.world, f.foe)
    );
}

#[test]
fn a_lotus_orb_sends_a_mystic_snake_back_while_the_original_bounces_on() {
    let mut f = medusa_arena(350);
    set_medusa_skills(&mut f, 20, 0, 4, 0, 0);
    for unit in [f.hero, f.foe] {
        f.world.put_modifier(
            unit,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
        );
    }
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::EchoShell,
            Some(f.foe),
            Some(bota_proto::Inflictor::Item(ItemId::LOTUS_ORB)),
            Some(180),
        ),
    );
    let fpos = f.pos(f.foe);
    let creep = spawn_creep(&mut f.world, Team::Dire, fpos + Vec2::from_ints(150, 0));
    f.world.refresh_stats();
    f.world.fill_pools(f.hero);
    let snake = Some(bota_proto::Inflictor::Ability(AbilityId::MYSTIC_SNAKE));
    let w_slot = slot_of(&f.world, f.hero, AbilityId::MYSTIC_SNAKE);
    f.cast(0, w_slot, Target::Unit(wire_id(f.foe)));
    let mut struck = Vec::new();
    for _ in 0..90 {
        for event in f.world.step() {
            if let bota_proto::EventKind::Damaged {
                target, inflictor, ..
            } = event.kind()
                && inflictor == snake
            {
                struck.push(target);
            }
        }
    }
    assert!(
        struck.contains(&wire_id(f.foe)),
        "the snake strikes the Lotus holder"
    );
    assert!(
        struck.contains(&wire_id(creep)),
        "and bounces on to the creep"
    );
    assert!(
        struck.contains(&wire_id(f.hero)),
        "while the reflected snake strikes Medusa"
    );
}
