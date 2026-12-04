//! Legion Commander (`npc_dota_hero_legion_commander`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, ItemId, Order, SlotId, TalentSlot, Target, Team,
    Vec2,
};

use super::hero_harness::{
    HeroTestFixture, damage_on, give_item, give_spell_block, grant_scepter, grant_shard,
    push_attack_hit, spawn_creep, stats_of,
};
use crate::game::{Entity, Modifier, World, wire_id};

fn lc_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::LEGION_COMMANDER, enemy_offset)
}

fn set_lc_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::OVERWHELMING_ODDS => q,
                    AbilityId::PRESS_THE_ATTACK => w,
                    AbilityId::MOMENT_OF_COURAGE => e,
                    AbilityId::DUEL => r,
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
fn overwhelming_odds_scaling_bkb_damage_post_mr_shard_barrier_and_talents() {
    let mut f = lc_arena(250);
    set_lc_skills(&mut f, 15, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.refresh_stats();

    // Spawn 2 enemy lane creeps inside 600u radius of LC.
    let origin = f.world.pos(f.hero).unwrap();
    let c1 = spawn_creep(
        &mut f.world,
        Team::Dire,
        origin
            + Vec2 {
                x: rules::units(150),
                y: rules::units(50),
            },
    );
    let _c2 = spawn_creep(
        &mut f.world,
        Team::Dire,
        origin
            + Vec2 {
                x: rules::units(150),
                y: rules::units(-50),
            },
    );

    let as_before = stats_of(&f.world, f.hero).attack_speed.to_int();
    // L4 Overwhelming Odds: 130 base + 1*130 hero + 2*20 creeps = 300 raw magical damage; a
    // level-one Pudge resists 27% (25% base, 0.125% for each of his 16 intelligence).
    f.cast(0, 0, Target::None);
    let events: Vec<_> = (0..12).flat_map(|_| f.world.advance_trusted(&[])).collect(); // past 0.3s (9 ticks) cast point
    assert_eq!(
        damage_on(&events, f.foe),
        219,
        "L4 Overwhelming Odds on the hero"
    );
    assert_eq!(damage_on(&events, c1), 300, "a lane creep resists no magic");
    let as_after = stats_of(&f.world, f.hero).attack_speed.to_int();
    assert_eq!(as_after - as_before, 125, "L4 `bonus_attack_speed`");

    // 7.42 BKB AoE magical damage: hits BKB'd enemy for mitigated damage, does NOT apply slow.
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();
    let ms_bkb = stats_of(&f.world, f.foe).move_speed;
    f.cast(0, 0, Target::None);
    // BKB's `spell_reduce` 60% multiplies with Pudge's 27%: 300 * 73% * 40% = 87.6.
    assert_eq!(
        f.step_hits(12, f.foe),
        [87],
        "7.42 Overwhelming Odds magical damage must hit BKB'd enemy"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed,
        ms_bkb,
        "Overwhelming Odds slow must be suppressed on Debuff-Immune enemy"
    );

    // Shard grants +100 radius (700u) and 50% of POST-MR hero damage as All-damage barrier,
    // plus L10R (+30 AS) and L15L (+35 damage_per_hero).
    grant_shard(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, 1); // L10R +30 AS
    grant_talent(&mut f.world, f.hero, 2); // L15L +35 dmg/hero -> 130 + 165 = 295 raw
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.cast(0, 0, Target::None);
    f.step(12);
    let barrier = f.world.modifiers.get(f.hero).and_then(|m| {
        m.active().find_map(|h| match h.kind {
            ModifierKind::Barrier {
                effect: EffectId::OVERWHELMING_ODDS_SHIELD,
                remaining,
                ..
            } => Some(remaining),
            _ => None,
        })
    });
    // The two creeps died to the first two casts (550 health, 300 each time). Foe still has BKB
    // (60% spell_reduce): 130 + 165 = 295 raw * 73% * 40% = 86.14 post-MR -> 50% Shard barrier =
    // 43.07 (vs 147 raw!).
    assert_eq!(
        barrier,
        Some(43),
        "Shard Overwhelming Odds barrier must scale from post-MR hero damage"
    );
    let as_talented = stats_of(&f.world, f.hero).attack_speed.to_int();
    assert_eq!(
        as_talented - as_before,
        155,
        "L10R talent must grant +155 total AS (125 + 30)"
    );
}

#[test]
fn press_the_attack_friendly_only_strong_dispel_talent_and_scepter_always_affects_caster() {
    let mut f = lc_arena(300);
    set_lc_skills(&mut f, 15, 0, 4, 0, 0);
    // Place ally 600u away (>500u Scepter AoE radius, within 700u cast range) to test P1 #4.
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (600, 0));

    // Enemy target must be rejected (friendly-only).
    let enemy_cast = Order::Cast {
        slot: bota_proto::AbilitySlot(1),
        target: Target::Unit(wire_id(f.foe)),
    };
    assert!(
        f.world
            .validate_order(SlotId(0), None, &enemy_cast)
            .is_err(),
        "Press the Attack must reject enemy targets"
    );

    // Stun ally, then cast Press the Attack on ally: Strong Dispel clears stun & grants regen/MS.
    f.world.put_modifier(
        ally,
        Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(150)),
    );
    f.world.refresh_stats();
    assert!(f.world.held(ally));

    let ms_before = stats_of(&f.world, ally).move_speed.to_int();
    let regen_of = |w: &World, u: Entity| stats_of(w, u).hp_regen;
    let regen_before = regen_of(&f.world, ally);
    f.cast(0, 1, Target::Unit(wire_id(ally)));
    f.step(10); // past 0.2s (6 ticks) cast point
    assert!(
        !f.world.held(ally),
        "Press the Attack Strong Dispel must clear Stun"
    );
    // L4 `hp_regen` 60 a second: 2 a tick.
    assert_eq!(
        regen_of(&f.world, ally) - regen_before,
        Fixed::from_int(2),
        "L4 Press the Attack must grant +60 HP regen/s"
    );
    assert!(
        stats_of(&f.world, ally).move_speed.to_int() > ms_before,
        "Press the Attack must grant movement speed"
    );

    // L15R (+40 HP regen -> +100) + Scepter (500 AoE & +12% MS): even though ally is 600u away
    // (>500u AoE), Scepter Press the Attack must STILL buff the caster!
    grant_talent(&mut f.world, f.hero, 3);
    grant_scepter(&mut f.world, f.hero);
    f.world.abilities.get_mut(f.hero).unwrap().slots[1].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    let self_regen_before = regen_of(&f.world, f.hero);
    f.cast(0, 1, Target::Unit(wire_id(ally)));
    f.step(10);
    // 60 + 40 = 100 a second, to the rounding of a Fixed raw unit a tick.
    let gained = regen_of(&f.world, f.hero) - self_regen_before;
    assert!(
        (gained - Fixed::from_ratio(100, 30)).raw.abs() <= 1,
        "Scepter Press the Attack must always buff caster even at 600u (>500u AoE): {gained:?} a tick"
    );
}

#[test]
fn moment_of_courage_counter_max_as_break_and_outfight_them_ability_cast_stacking() {
    let mut f = lc_arena(100);
    set_lc_skills(&mut f, 20, 4, 4, 4, 0); // L4 MoC: trigger_attacks = 4, 85% lifesteal
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (300, 0));
    f.set_level_and_skills(ally, 10, [4, 0, 4, 0, 0]);

    // P0 #1: Outfight Them! triggers on ability casts (by LC OR nearby ally), NOT on attacks,
    // and stacks independently on multiple casts!
    let lc_armor_0 = stats_of(&f.world, f.hero).armor;
    let ally_armor_0 = stats_of(&f.world, ally).armor;
    push_attack_hit(&mut f.world, f.hero, f.foe, 40);
    f.step(1);
    assert_eq!(
        stats_of(&f.world, f.hero).armor,
        lc_armor_0,
        "Outfight Them! must NOT trigger on plain attacks"
    );

    // Cast Overwhelming Odds (1st cast by LC) -> grants 1 stack of Outfight Them! to LC ONLY.
    f.cast(0, 0, Target::None);
    f.step(12);
    let lc_armor_1 = stats_of(&f.world, f.hero).armor;
    assert!(
        lc_armor_1 > lc_armor_0,
        "Outfight Them! must grant armor to LC on ability cast"
    );
    assert_eq!(
        stats_of(&f.world, ally).armor,
        ally_armor_0,
        "Outfight Them! must buff only the casting hero (not bystander allies)"
    );

    // LC casts Press the Attack (2nd cast) -> stacks independently with 1st stack!
    f.cast(0, 1, Target::Unit(wire_id(f.hero)));
    f.step(10);
    let lc_armor_2 = stats_of(&f.world, f.hero).armor;
    assert!(
        lc_armor_2 > lc_armor_1,
        "Outfight Them! stacks must stack independently on repeat casts ({lc_armor_1:?} -> {lc_armor_2:?})"
    );

    // Ally casts Warcry within 1200u -> buffs ONLY the casting ally (50%), NOT LC!
    let outfight_stacks = |w: &World, u: Entity| {
        w.modifiers.get(u).map_or(0, |m| {
            m.active()
                .filter(|h| h.kind.effect_id() == EffectId::OUTFIGHT_THEM_BUFF)
                .count()
        })
    };
    assert_eq!(outfight_stacks(&f.world, f.hero), 2);
    assert_eq!(outfight_stacks(&f.world, ally), 0);
    f.cast(2, 2, Target::None);
    f.step(2);
    assert_eq!(
        outfight_stacks(&f.world, ally),
        1,
        "Outfight Them! must grant 50% armor to the casting ally within 1200u"
    );
    assert_eq!(
        outfight_stacks(&f.world, f.hero),
        2,
        "Outfight Them! must not buff LC when an ally casts"
    );

    // Moment of Courage: 4 enemy attacks trigger counterattack + cooldown; while disarmed,
    // lingering MOMENT_OF_COURAGE_LIFESTEAL grants +1000 max attack speed (P1 #7).
    let foe_hp_before = f.hp(f.foe);
    for _ in 0..4 {
        push_attack_hit(&mut f.world, f.foe, f.hero, 20);
        f.step(1);
    }
    f.step(2);
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Moment of Courage must counterattack the attacker on the 4th hit"
    );
    assert!(
        f.world.abilities.get(f.hero).unwrap().slots[2].cooldown > 0,
        "Moment of Courage must go on 0.3s internal cooldown after proccing"
    );

    // Test max AS while disarmed so counterattack doesn't immediately consume the buff.
    f.step(15);
    let as_before_moc = stats_of(&f.world, f.hero).attack_speed.to_int();
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats();
    for _ in 0..4 {
        push_attack_hit(&mut f.world, f.foe, f.hero, 10);
        f.step(1);
    }
    assert!(
        stats_of(&f.world, f.hero).attack_speed.to_int() >= as_before_moc + 500,
        "Lingering Moment of Courage buff must grant max attack speed"
    );

    // Break disables Moment of Courage.
    f.step(65);
    f.world.abilities.get_mut(f.hero).unwrap().slots[2].cooldown = 0;
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(200)),
    );
    f.world.refresh_stats();
    for _ in 0..5 {
        push_attack_hit(&mut f.world, f.foe, f.hero, 10);
        f.step(1);
    }
    assert_eq!(
        f.world.abilities.get(f.hero).unwrap().slots[2].cooldown,
        0,
        "Break must prevent Moment of Courage from proccing"
    );
}

#[test]
fn duel_taunt_overwhelming_odds_l25_flat_cd_sr_sync_and_linkens() {
    let mut f = lc_arena(150);
    set_lc_skills(&mut f, 25, 4, 4, 0, 3); // L3 Duel: 5s, 50s (1500t) CD, +30 reward damage

    // Linken's Sphere blocks Duel at cast.
    give_spell_block(&mut f.world, f.foe);
    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    f.step(12);
    assert!(!f.world.in_duel(f.hero), "SpellBlock must absorb Duel");

    // Cast Duel piercing Debuff Immunity.
    f.world.abilities.get_mut(f.hero).unwrap().slots[4].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(300)),
    );
    f.world.refresh_stats();
    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    f.step(12);
    assert!(f.world.in_duel(f.hero) && f.world.in_duel(f.foe));
    assert!(f.world.taunted(f.hero) && f.world.taunted(f.foe));

    // Overwhelming Odds IS castable during Duel!
    let oo_order = Order::Cast {
        slot: bota_proto::AbilitySlot(0),
        target: Target::None,
    };
    let oo_res = f.world.validate_order(SlotId(0), None, &oo_order);
    assert!(
        oo_res.is_ok(),
        "Overwhelming Odds must be castable during Duel, got {oo_res:?}"
    );
    f.order(0, oo_order);
    f.step(12);
    assert!(
        f.world.modifiers.get(f.hero).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == EffectId::OVERWHELMING_ODDS)
        }),
        "Overwhelming Odds cast during Duel must execute and grant its buff"
    );

    // Grant Scepter (triggers Press the Attack on victory) and L25L (flat 25s = 750t Duel CD cut).
    grant_scepter(&mut f.world, f.hero);
    grant_talent(&mut f.world, f.hero, 6);
    let dmg_before = stats_of(&f.world, f.hero).damage;
    let cd_before = f.world.abilities.get(f.hero).unwrap().slots[4].cooldown;

    // Kill foe during Duel -> LC wins +30 permanent damage, auto Press the Attack, flat -750t CD.
    f.world.health.get_mut(f.foe).unwrap().hp = Fixed::from_int(1);
    push_attack_hit(&mut f.world, f.hero, f.foe, 100);
    f.step(2);
    assert!(!f.world.in_duel(f.hero), "Duel must end on victor kill");
    assert_eq!(
        stats_of(&f.world, f.hero).damage,
        dmg_before + 30,
        "L3 Duel victory must grant +30 permanent bonus damage"
    );
    assert!(
        f.world.modifiers.get(f.hero).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == EffectId::PRESS_THE_ATTACK)
        }),
        "Scepter Duel victory must automatically trigger Press the Attack"
    );
    let cd_after = f.world.abilities.get(f.hero).unwrap().slots[4].cooldown;
    // The 3 ticks stepped since `cd_before` count down as ever.
    assert_eq!(
        cd_after,
        cd_before - 750 - 3,
        "L25L must subtract flat 25s (750 ticks) from Duel cooldown"
    );

    // P1 #6: Asymmetric Status Resistance expiry ends Duel for BOTH duelists simultaneously.
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (150, 0));
    f.world.abilities.get_mut(f.hero).unwrap().slots[4].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = stats_of(&f.world, f.hero).max_mana;
    f.cast(0, 3, Target::Unit(wire_id(foe2)));
    f.step(12);
    assert!(f.world.in_duel(f.hero) && f.world.in_duel(foe2));
    // Simulate foe2's Duel expiring early via Status Resistance.
    f.world
        .remove_modifiers_where(foe2, crate::game::RemovalReason::Expired, |h| {
            h.kind.effect_id() == EffectId::DUEL
        });
    f.step(1);
    assert!(
        !f.world.in_duel(f.hero),
        "LC's Duel must end on the same tick when opponent's Duel expires early"
    );

    // ResetHero clears permanent Duel damage boost cleanly.
    f.world.cheats = true;
    f.order(
        0,
        Order::Cheat {
            cheat: Cheat::ResetHero,
        },
    );
    f.step(2);
    assert!(
        !f.world.modifiers.get(f.hero).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == EffectId::DUEL_DAMAGE_BOOST)
        }),
        "ResetHero must clear permanent Duel damage bonus"
    );
}

#[test]
fn legion_commander_abilities_work_on_non_lc_body_ability_draft_and_deterministic() {
    let run = || {
        let mut f = HeroTestFixture::new(HeroId::SVEN, 150);
        // Replace Sven's book with LC's abilities to prove AD decoupling.
        let book = f.world.abilities.get_mut(f.hero).unwrap();
        book.slots[0].id = AbilityId::OVERWHELMING_ODDS;
        book.slots[0].level = 4;
        book.slots[1].id = AbilityId::OUTFIGHT_THEM;
        book.slots[1].level = 1;
        f.world.refresh_stats();

        let hp_before = f.hp(f.foe);
        let armor_before = stats_of(&f.world, f.hero).armor;
        f.cast(0, 0, Target::None);
        f.step(12);
        assert!(
            f.hp(f.foe) < hp_before,
            "Overwhelming Odds must work on non-LC hero body (Ability Draft)"
        );
        assert!(
            stats_of(&f.world, f.hero).armor > armor_before,
            "Outfight Them! innate must work on non-LC hero body on ability cast (Ability Draft)"
        );
        give_item(&mut f.world, f.foe, SlotId(1), ItemId::LOTUS_ORB);
        f.world.hash()
    };
    assert_eq!(
        run(),
        run(),
        "Legion Commander simulation must be bit-deterministic"
    );
}

fn give_status_resistance(world: &mut World, unit: Entity, pct: i16) {
    let resistance = ModifierKind::StatMod {
        effect: EffectId::WARCRY,
        stackable: false,
        delta: bota_core::StatDelta {
            status_resist_pct: pct,
            ..bota_core::StatDelta::ZERO
        },
        flags: bota_core::ModFlags::UNDISPELLABLE,
    };
    world.put_modifier(unit, Modifier::new(resistance, None, None, None));
    world.refresh_stats();
}

fn duel_ticks_left(world: &World, unit: Entity) -> u32 {
    world
        .modifiers
        .get(unit)
        .and_then(|on_it| {
            on_it
                .active()
                .find(|held| held.kind.effect_id() == EffectId::DUEL)
        })
        .and_then(|duel| duel.ticks_left)
        .expect("in a Duel")
}

/// Casts a rank-one Duel (4 s) on the fixture's foe.
fn cast_rank_one_duel(f: &mut HeroTestFixture) {
    set_lc_skills(f, 6, 0, 0, 0, 1);
    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    f.step(12);
    assert!(f.world.in_duel(f.hero) && f.world.in_duel(f.foe));
}

#[test]
fn duel_shortened_by_target_status_resistance_ends_together_for_both() {
    let mut f = lc_arena(150);
    give_status_resistance(&mut f.world, f.foe, 75);
    cast_rank_one_duel(&mut f);
    let target_left = duel_ticks_left(&f.world, f.foe);
    // Build 6997: 74.8% target resistance gave both duelists 1.008 s.
    assert!(target_left <= 30, "the target resists Duel: {target_left}");
    assert_eq!(duel_ticks_left(&f.world, f.hero), target_left);
}

#[test]
fn duel_ignores_caster_status_resistance() {
    let mut f = lc_arena(150);
    give_status_resistance(&mut f.world, f.hero, 75);
    cast_rank_one_duel(&mut f);
    let target_left = duel_ticks_left(&f.world, f.foe);
    // Build 6997: a 74.8% resistant caster still duels a 0% target for 4 s.
    assert!(
        target_left > 100,
        "the target does not resist: {target_left}"
    );
    assert_eq!(duel_ticks_left(&f.world, f.hero), target_left);
}
