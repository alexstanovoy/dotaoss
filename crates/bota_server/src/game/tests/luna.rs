//! Luna (`npc_dota_hero_luna`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, rules};
use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Order, RejectReason, SlotId, TalentSlot,
    Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, push_attack_hit, spawn_creep,
    stats_of,
};
use crate::game::{Entity, Modifier, World, wire_id};

fn luna_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::LUNA, enemy_offset)
}

fn set_luna_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::LUCENT_BEAM => q,
                    AbilityId::LUNAR_ORBIT => w,
                    AbilityId::MOON_GLAIVE => e,
                    AbilityId::ECLIPSE => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn grant_luna_talent(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

#[test]
fn lucent_beam_damage_stun_linkens_and_talents() {
    let mut f = luna_arena(400);
    set_luna_skills(&mut f, 15, 4, 0, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();

    let hp_before = f.hp(f.foe);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(15); // past 0.4s (12 ticks) cast point
    let dealt = (hp_before - f.hp(f.foe)).to_int();
    assert!(
        (210..=235).contains(&dealt),
        "expected ~222 magical damage from L4 Lucent Beam (300 raw), got {dealt}"
    );
    assert!(f.world.held(f.foe), "Lucent Beam must stun target");

    // Step past 0.6s (18 ticks) stun duration.
    f.step(20);
    assert!(!f.world.held(f.foe));

    // Linken's / SpellBlock absorbs Lucent Beam at cast.
    give_spell_block(&mut f.world, f.foe);
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    let hp_blocked = f.hp(f.foe);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert!(!f.world.held(f.foe));
    assert!(
        (f.hp(f.foe) - hp_blocked).to_int().abs() <= 3,
        "SpellBlock must absorb Lucent Beam"
    );

    // L10 Left (+0.5s stun -> 1.1s = 33 ticks), L15 Left (+80 damage -> 380 raw), L25 Left (+2 targets in 500u).
    grant_luna_talent(&mut f.world, f.hero, 0);
    grant_luna_talent(&mut f.world, f.hero, 2);
    grant_luna_talent(&mut f.world, f.hero, 6);
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (550, 100));
    let foe3 = f.spawn_seated(3, Team::Dire, HeroId::SVEN, (550, -100));
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = f.world.stats.get(f.hero).unwrap().max_mana;
    let hp_before2 = f.hp(f.foe);
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(15);
    let dealt_tal = (hp_before2 - f.hp(f.foe)).to_int();
    assert!(
        dealt_tal > dealt + 40,
        "L15 +80 beam_damage talent must increase damage ({dealt_tal} vs {dealt})"
    );
    assert!(
        f.world.held(foe2) && f.world.held(foe3),
        "L25 +2 additional targets talent must strike and stun both nearby foes"
    );
    // At +20 ticks after cast (total ~23 ticks into stun), 1.1s (33 ticks) stun still holds.
    f.step(20);
    assert!(
        f.world.held(f.foe),
        "L10 +0.5s stun talent must keep target stunned past 0.6s"
    );
}

#[test]
fn lunar_orbit_damage_reduction_revolving_collision_shard_and_talents() {
    let mut f = luna_arena(220);
    set_luna_skills(&mut f, 20, 0, 4, 0, 0);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();

    // Measure incoming damage without Lunar Orbit.
    let hp_base = f.hp(f.hero);
    f.world
        .push_hit(Some(f.foe), f.hero, 200, DamageKind::Pure, None);
    f.step(1);
    let taken_without = (hp_base - f.hp(f.hero)).to_int();

    // Cast L4 Lunar Orbit (immediate, 20% damage reduction, 8s = 240 ticks).
    let foe_hp_before = f.hp(f.foe);
    f.cast(0, 1, Target::None);
    f.step(1);
    assert!(f.has_effect(f.hero, EffectId::LUNAR_ORBIT));

    let hp_orbit = f.hp(f.hero);
    f.world
        .push_hit(Some(f.foe), f.hero, 200, DamageKind::Pure, None);
    f.step(1);
    let taken_with = (hp_orbit - f.hp(f.hero)).to_int();
    assert!(
        taken_with < taken_without - 30,
        "L4 Lunar Orbit 20% damage reduction should cut incoming damage: {taken_with} vs {taken_without}"
    );

    // Revolving glaives strike foe within 225+200=425u multiple times over 60 ticks.
    f.step(60);
    let orbit_dealt = (foe_hp_before - f.hp(f.foe)).to_int();
    assert!(
        orbit_dealt > 80,
        "Lunar Orbit revolving glaives must deal physical collision damage, dealt {orbit_dealt}"
    );

    // Shard (+10% damage reduction -> 30%, +20% movement speed) & L15 Right (+1 glaive) + L20 Left (+50% speed & collision damage).
    let ms_before_shard = stats_of(&f.world, f.hero).move_speed;
    grant_shard(&mut f.world, f.hero);
    grant_luna_talent(&mut f.world, f.hero, 3);
    grant_luna_talent(&mut f.world, f.hero, 4);
    f.world.abilities.get_mut(f.hero).unwrap().slots[1].cooldown = 0;
    let foe_hp_tal = f.hp(f.foe);
    f.cast(0, 1, Target::None);
    f.step(1);
    assert!(
        stats_of(&f.world, f.hero).move_speed > ms_before_shard,
        "Shard Lunar Orbit must grant +20% movement speed"
    );
    f.step(61);
    let orbit_dealt_tal = (foe_hp_tal - f.hp(f.foe)).to_int();
    assert!(
        orbit_dealt_tal > orbit_dealt,
        "L15/L20 Lunar Orbit talents must increase collision DPS ({orbit_dealt_tal} vs {orbit_dealt})"
    );
}

#[test]
fn moon_glaives_bounces_multi_bounce_illusions_break_and_l10_talent() {
    let mut f = luna_arena(300);
    set_luna_skills(&mut f, 10, 0, 0, 4, 0);
    f.set_level_and_skills(f.foe, 25, [0, 0, 0, 0]);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    // Two enemies standing within 500u of each other: L4 Moon Glaives (6 bounces) bounces back and forth between them.
    let foe2 = f.spawn_seated(2, Team::Dire, HeroId::SVEN, (500, 0));
    f.set_level_and_skills(foe2, 25, [0, 0, 0, 0]);
    let hp1_before = f.hp(f.foe);
    let hp2_before = f.hp(foe2);

    push_attack_hit(&mut f.world, f.hero, f.foe, 200);
    f.step(25);

    let loss1 = (hp1_before - f.hp(f.foe)).to_int();
    let loss2 = (hp2_before - f.hp(foe2)).to_int();
    assert!(
        loss2 > 80,
        "Moon Glaives must bounce repeatedly to foe2, dealt {loss2}"
    );
    assert!(
        loss1 > 120,
        "Moon Glaives must bounce back to primary target when only 2 enemies are in range, total loss1={loss1}"
    );

    // L10 Right talent (-5% damage reduction: 35% -> 30%, so each bounce keeps 70% instead of 65%).
    grant_luna_talent(&mut f.world, f.hero, 1);
    let hp2_tal = f.hp(foe2);
    push_attack_hit(&mut f.world, f.hero, f.foe, 200);
    f.step(25);
    let loss2_tal = (hp2_tal - f.hp(foe2)).to_int();
    assert!(
        loss2_tal > loss2,
        "L10 -5% Moon Glaives reduction talent must increase bounce damage ({loss2_tal} vs {loss2})"
    );

    // Luna illusion also triggers Moon Glaives on attack.
    f.world.make_rune_illusions(f.hero);
    let ill = f
        .world
        .entities
        .iter()
        .find(|&e| f.world.wears_illusion(e))
        .expect("luna illusion");
    let hp2_ill = f.hp(foe2);
    push_attack_hit(&mut f.world, ill, f.foe, 150);
    f.step(25);
    assert!(
        f.hp(foe2) < hp2_ill,
        "Luna illusion attacks must trigger Moon Glaives bounces"
    );
    for e in f
        .world
        .entities
        .iter()
        .filter(|&e| f.world.wears_illusion(e))
        .collect::<Vec<_>>()
    {
        f.world.despawn(e);
    }

    // Break disables Moon Glaives.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(200)),
    );
    let hp2_broken = f.hp(foe2);
    push_attack_hit(&mut f.world, f.hero, f.foe, 200);
    f.step(25);
    assert!(
        f.hp(foe2) >= hp2_broken,
        "Break must disable Moon Glaives bounces"
    );
}

#[test]
fn lunar_blessing_innate_aura_self_and_ally_damage_night_vision_break_and_l25_talent() {
    let mut f = luna_arena(400);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (400, 0));
    set_luna_skills(&mut f, 10, 0, 0, 0, 0);

    let luna_dmg_base = stats_of(&f.world, f.hero).damage;
    let luna_night_vis_base = stats_of(&f.world, f.hero).vision;
    let ally_dmg_base = stats_of(&f.world, ally).damage;

    // Step 2 ticks so tick_luna applies Lunar Blessing aura and refresh_stats updates derived stats.
    f.step(2);
    assert!(f.has_effect(f.hero, EffectId::LUNAR_BLESSING));
    assert!(f.has_effect(ally, EffectId::LUNAR_BLESSING));

    // At L10: ally gets +10 damage (1/lvl), Luna gets +20 damage (2/lvl) and +475 night vision (225 + 25*10).
    assert_eq!(stats_of(&f.world, ally).damage, ally_dmg_base + 10);
    assert_eq!(stats_of(&f.world, f.hero).damage, luna_dmg_base + 20);
    assert_eq!(
        stats_of(&f.world, f.hero).vision,
        luna_night_vis_base + Fixed::from_int(475)
    );

    // L25 Right talent (+25 ally damage, +50 self damage).
    grant_luna_talent(&mut f.world, f.hero, 7);
    f.step(2);
    assert_eq!(stats_of(&f.world, ally).damage, ally_dmg_base + 35);
    assert_eq!(stats_of(&f.world, f.hero).damage, luna_dmg_base + 70);

    // Break disables Lunar Blessing damage and night vision bonus.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(200)),
    );
    f.step(2);
    assert_eq!(stats_of(&f.world, ally).damage, ally_dmg_base);
    assert_eq!(stats_of(&f.world, f.hero).damage, luna_dmg_base);
    assert_eq!(stats_of(&f.world, f.hero).vision, luna_night_vis_base);
}

#[test]
fn eclipse_requires_lucent_beam_temporary_night_hit_cap_scepter_and_l20_talent() {
    let mut f = luna_arena(400);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Switch clock to daytime.
    f.world.clock_shift.day = 2 * 60 * rules::TICKS_PER_SECOND;
    f.world.refresh_stats();
    assert!(!f.world.time_of_day().night, "precondition: daytime");

    // 1. Without Lucent Beam learned, Eclipse cannot be cast.
    set_luna_skills(&mut f, 18, 0, 0, 0, 3);
    let cast_order = Order::Cast {
        slot: bota_proto::AbilitySlot(3),
        target: Target::None,
    };
    assert_eq!(
        f.world.validate_order(SlotId(0), None, &cast_order),
        Err(RejectReason::NotLearned)
    );

    // 2. Learn L4 Lucent Beam (300 damage) and cast L2 Eclipse (9 beams, capped at 5 hits on a single target).
    set_luna_skills(&mut f, 18, 4, 0, 0, 2);
    f.set_level_and_skills(f.foe, 25, [0, 0, 0, 0]);
    let hp_before = f.hp(f.foe);
    f.cast(0, 3, Target::None);
    f.step(20); // past 0.5s cast point
    assert!(
        f.world.time_of_day().night,
        "Eclipse must turn daytime into temporary night for 10s"
    );
    assert!(f.has_effect(f.hero, EffectId::ECLIPSE));
    assert!(
        !f.world.held(f.foe),
        "Eclipse Lucent Beams must not stun targets"
    );

    // Step through the full L2 Eclipse duration (9 beams at 0.6s intervals, capped at 5 hits on single foe).
    f.step(160);
    let dealt_capped = (hp_before - f.hp(f.foe)).to_int();
    // 5 hits * 300 raw = 1500 raw -> ~1085 after Pudge MR (minus ~5s HP regen).
    assert!(
        (900..=1180).contains(&dealt_capped),
        "expected ~1000 damage from 5-hit-capped Eclipse on single target, got {dealt_capped}"
    );
    // Temporary night lasts 10s (300 ticks) and then reverts to daytime.
    f.step(160);
    assert!(
        !f.world.time_of_day().night,
        "temporary night must expire after 10s"
    );

    // 3. L20 Right talent (-40s cooldown: 105s -> 65s = 1950 ticks) & Scepter ground/ally targeting at 1800u (uncapped hits, 0.3s interval).
    grant_luna_talent(&mut f.world, f.hero, 5);
    assert_eq!(
        f.world.ability_cooldown(f.hero, AbilityId::ECLIPSE, 3),
        1950
    );
    grant_scepter(&mut f.world, f.hero);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::ECLIPSE, 3, true),
        2500
    );

    let far_spot = f.mid + Vec2::from_ints(1800, 0);
    let far_creep = spawn_creep(&mut f.world, Team::Dire, far_spot);
    let far_creep2 = spawn_creep(&mut f.world, Team::Dire, far_spot + Vec2::from_ints(50, 0));
    f.world.abilities.get_mut(f.hero).unwrap().slots[4].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = f.world.stats.get(f.hero).unwrap().max_mana;
    f.cast(0, 3, Target::Pos(far_spot));
    f.step(18); // cast finishes + first beam fires
    // Kill Luna mid-Eclipse; ground-targeted Scepter Eclipse must keep firing at far_spot!
    f.world
        .push_hit(Some(f.foe), f.hero, 50_000, DamageKind::Pure, None);
    f.step(2);
    assert!(
        !f.world.alive(f.hero),
        "precondition: Luna died mid-Eclipse"
    );
    f.step(60);
    assert!(
        !f.world.alive(far_creep) && !f.world.alive(far_creep2),
        "Scepter ground-targeted Eclipse at 1800u must keep firing and kill enemy creeps even after Luna dies"
    );

    // 4. ResetHero on Luna cleans up active ally-targeted Scepter Eclipse modifier and enemy ECLIPSE contact hit counters.
    let mut f2 = luna_arena(400);
    f2.world.cheats = true;
    set_luna_skills(&mut f2, 18, 4, 0, 0, 2);
    f2.set_level_and_skills(f2.foe, 25, [0, 0, 0, 0]);
    grant_scepter(&mut f2.world, f2.hero);
    let ally = f2.spawn_seated(2, Team::Radiant, HeroId::SVEN, (350, 0));
    for u in [f2.hero, ally] {
        f2.world.put_modifier(
            u,
            Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
        );
    }
    f2.cast(0, 3, Target::Unit(wire_id(ally)));
    f2.step(25);
    assert!(
        f2.has_effect(ally, EffectId::ECLIPSE),
        "precondition: ally hosts active Scepter Eclipse"
    );
    assert!(
        f2.world
            .contacts
            .get(f2.foe)
            .is_some_and(|c| c.0.iter().any(|k| k.ability == AbilityId::ECLIPSE)),
        "precondition: enemy has recorded ECLIPSE contact hit count"
    );
    f2.order(
        0,
        Order::Cheat {
            cheat: bota_proto::Cheat::ResetHero,
        },
    );
    f2.step(1);
    assert!(
        !f2.has_effect(ally, EffectId::ECLIPSE),
        "ResetHero on Luna must strip EffectId::ECLIPSE from allied host"
    );
    assert!(
        f2.world
            .contacts
            .get(f2.foe)
            .is_none_or(|c| !c.0.iter().any(|k| k.ability == AbilityId::ECLIPSE)),
        "ResetHero on Luna must purge ECLIPSE contact hit counters from enemies"
    );
    let foe_hp_after_reset = f2.hp(f2.foe);
    f2.step(30);
    assert!(
        f2.hp(f2.foe) >= foe_hp_after_reset,
        "ally must stop firing Eclipse beams after Luna ResetHero"
    );
}

#[test]
fn pipe_barrier_absorbs_after_lunar_orbit_incoming_damage_reduction() {
    let mut f = luna_arena(400);
    f.set_level_and_skills(f.hero, 10, [0, 4, 0, 0, 0]);
    let pipe = bota_core::item_by_key("item_pipe").unwrap();
    let pipe_eff = bota_core::item_def(pipe).unwrap().modifiers[0].effect;
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::Barrier {
                effect: pipe_eff,
                dispel: bota_core::Dispel::Basic,
                kind: bota_core::BarrierKind::Magical,
                remaining: 200,
            },
            Some(f.hero),
            None,
            Some(300),
        ),
    );
    assert!(
        f.world
            .begin_ability(f.hero, bota_proto::AbilitySlot(1), Target::None)
    );
    f.world.refresh_stats();
    let mr = stats_of(&f.world, f.hero).magic_resist_bp;
    let after_mr = (400_i64 * i64::from(rules::NOMINAL_BP - mr)) / i64::from(rules::NOMINAL_BP);
    // Dota 7.42a canonical DamagePipeline (COMB-03): incoming reduction applies before barrier.
    let expected = (after_mr * 80 / 100 - 200) as i32;
    let hp_before = f.hp(f.hero);
    f.world
        .push_hit(Some(f.foe), f.hero, 400, DamageKind::Magical, None);
    f.step(1);
    let lost = (hp_before - f.hp(f.hero)).to_int();
    assert!(
        (lost - expected).abs() <= 2,
        "Pipe must absorb after Lunar Orbit reduction: expected ~{expected}, got {lost}"
    );
}
