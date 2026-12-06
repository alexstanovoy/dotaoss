//! Crystal Maiden (`npc_dota_hero_crystal_maiden`) Dota 7.42 end-to-end tests.

use bota_core::{ModifierKind, Talent, rules};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, HeroId, Order, Target, Team, Vec2};

use super::hero_harness::{
    HeroTestFixture, give_spell_block, grant_scepter, grant_shard, grant_talent, stats_of,
};
use crate::game::{Dispel, DispelPower, Entity, Modifier, World, wire_id};

fn cm_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::CRYSTAL_MAIDEN, enemy_offset)
}

fn set_cm_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::CRYSTAL_NOVA => q,
                    AbilityId::FROSTBITE => w,
                    AbilityId::BRILLIANCE_AURA => e,
                    AbilityId::FREEZING_FIELD | AbilityId::FREEZING_FIELD_STOP => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn find_clone(world: &World) -> Option<Entity> {
    world.entities.iter().find(|&e| {
        world.alive(e)
            && world.modifiers.get(e).is_some_and(|m| {
                m.active()
                    .any(|h| matches!(h.kind, ModifierKind::CrystalCloneStatue { .. }))
            })
    })
}

fn barrier_left(world: &World, unit: Entity) -> i32 {
    world
        .modifiers
        .get(unit)
        .map(|m| {
            m.active()
                .filter_map(|h| match h.kind {
                    ModifierKind::Barrier {
                        effect: EffectId::CRYSTAL_NOVA_BARRIER,
                        remaining,
                        ..
                    } => Some(remaining.max(0)),
                    _ => None,
                })
                .sum()
        })
        .unwrap_or(0)
}

#[test]
fn crystal_maiden_l10_stat_talents() {
    let mut f = cm_arena(400);
    let s1 = stats_of(&f.world, f.hero);
    let hp_before = s1.max_hp.to_int();
    let int_before = s1.attributes.intelligence.to_int();
    grant_talent(&mut f.world, f.hero, Talent::Intelligence12);
    grant_talent(&mut f.world, f.hero, Talent::Hp200);
    let s_tal = stats_of(&f.world, f.hero);
    assert_eq!(s_tal.attributes.intelligence.to_int(), int_before + 12);
    assert_eq!(s_tal.max_hp.to_int(), hp_before + 200);
}

#[test]
fn crystal_nova_damage_slow_flying_vision_dispel_and_talents() {
    let mut f = cm_arena(500);
    f.world.all_vision = false;
    set_cm_skills(&mut f, 15, 4, 0, 0, 0);
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    let ms_before = stats_of(&f.world, f.foe).move_speed;
    let as_before = stats_of(&f.world, f.foe).attack_speed;

    // Cast Q at foe's position (0.3s = 9 tick cast point).
    f.cast(0, 0, Target::Pos(foe_pos));
    // L4 `nova_damage` 260 Magical; a level-one Pudge resists 27% (25% base, 0.125% for each of
    // his 16 intelligence): 189.8, reported as 190.
    assert_eq!(f.step_hits(12, f.foe), [190], "L4 Crystal Nova");
    assert!(f.has_modifier(f.foe, |m| m.kind.effect_id() == EffectId::CRYSTAL_NOVA));
    let s_slowed = stats_of(&f.world, f.foe);
    assert!(s_slowed.move_speed < ms_before);
    assert_eq!(s_slowed.attack_speed, as_before - Fixed::from_int(75));
    // Flying vision: Radiant can see foe's spot via FOW viewer even if CM moves away.
    assert!(!f.world.fow_viewers.is_empty());

    // Basic dispel removes Crystal Nova slow.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    f.world.refresh_stats();
    assert!(!f.has_modifier(f.foe, |m| m.kind.effect_id() == EffectId::CRYSTAL_NOVA));

    // L15 left talent (-4.5s CD: 8s -> 3.5s = 105 ticks) & L25 left talent (+300 damage: 260 -> 560).
    grant_talent(&mut f.world, f.hero, Talent::CrystalNovaCooldown);
    grant_talent(&mut f.world, f.hero, Talent::CrystalNovaDamage);
    let cd = f.world.ability_cooldown(f.hero, AbilityId::CRYSTAL_NOVA, 4);
    assert_eq!(cd, 105);

    // Clear cooldown and recast with +300 damage talent.
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.cast(0, 0, Target::Pos(foe_pos));
    // (260 + 300) × 73% = 408.8, reported as 409.
    assert_eq!(
        f.step_hits(12, f.foe),
        [409],
        "L4 Crystal Nova with L25 +300 talent"
    );
}

#[test]
fn frostbite_root_disarm_true_sight_dot_creep_4x_and_talents() {
    let mut f = cm_arena(400);
    set_cm_skills(&mut f, 15, 0, 4, 0, 0);
    // Disarm CM so auto-attacks do not add physical damage on top of Frostbite's Magical DoT.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(120)),
    );
    f.world.refresh_stats();

    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    let mut beats = f.step_hits(12, f.foe); // past 0.3s cast point

    assert!(f.has_modifier(f.foe, |m| matches!(m.kind, ModifierKind::Frostbite { .. })));
    assert!(f.world.rooted(f.foe));
    assert!(f.world.disarmed(f.foe));

    // Apply faded invisibility while Frostbitten: Frostbite's True Sight keeps `hides == false`.
    f.world.put_modifier(
        f.foe,
        Modifier {
            ticks_total: Some(400),
            ..Modifier::new(ModifierKind::RuneInvisibility, Some(f.foe), None, Some(200))
        },
    );
    f.world.refresh_stats();
    assert!(
        !stats_of(&f.world, f.foe).hides,
        "Frostbite provides True Sight"
    );
    f.world
        .take_modifier(f.foe, ModifierKind::RuneInvisibility, Some(f.foe));
    f.world.refresh_stats();

    // Step through the full 3.0s (90 ticks) duration: 100 a second in 0.25s beats is 12 beats of
    // 25 Magical, 18.25 each through Pudge's 27%, reported as 19.
    beats.extend(f.step_hits(95, f.foe));
    assert!(!f.has_modifier(f.foe, |m| matches!(m.kind, ModifierKind::Frostbite { .. })));
    assert_eq!(beats, [19; 12], "L4 Frostbite's beats");

    // Non-ancient creep takes 4x damage (100 per 0.25s beat -> 1200 over 3s, lethal to lane creep).
    let creep = f.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        Team::Dire,
        f.mid + Vec2::from_ints(300, 0),
    );
    f.world.refresh_stats();
    f.world.apply_frostbite(f.hero, creep, 3);
    // 1 beat = 25 * `creep_multiplier` 4 = 100 damage; a lane creep resists no magic.
    assert_eq!(
        f.step_hits(10, creep),
        [100],
        "4x Frostbite beat on a basic creep"
    );

    // Linken's / SpellBlock blocks Frostbite.
    give_spell_block(&mut f.world, f.foe);
    f.world.abilities.get_mut(f.hero).unwrap().slots[1].cooldown = 0;
    f.cast(0, 1, Target::Unit(wire_id(f.foe)));
    f.step(12);
    assert!(!f.has_modifier(f.foe, |m| matches!(m.kind, ModifierKind::Frostbite { .. })));

    // L15 right talent (+100 cast range: 600 -> 700) & L25 right talent (+1.0s duration: 3s -> 4s).
    grant_talent(&mut f.world, f.hero, Talent::FrostbiteCastRange);
    grant_talent(&mut f.world, f.hero, Talent::FrostbiteDuration);
    assert_eq!(
        f.world
            .ability_cast_range(f.hero, AbilityId::FROSTBITE, 4, false),
        700
    );
    let dur = f
        .world
        .talented(f.hero, rules::FROSTBITE_DURATION_VALUE, 3)
        .secs()
        .ticks();
    assert_eq!(dur, 120);
}

#[test]
fn arcane_aura_global_proximity_self_amp_and_break() {
    let mut f = cm_arena(400);
    let near_ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (400, 0));
    let far_ally = f.spawn_seated(3, Team::Radiant, HeroId::SVEN, (3000, 0));
    set_cm_skills(&mut f, 7, 0, 0, 0, 0);
    f.step(2);
    let near_base_regen = stats_of(&f.world, near_ally).mana_regen;
    let far_base_regen = stats_of(&f.world, far_ally).mana_regen;
    let cm_base_regen = stats_of(&f.world, f.hero).mana_regen;

    // Learn L4 Arcane Aura: +1.0 global, +3.0 within 1200r, +80% self mana regen amp.
    set_cm_skills(&mut f, 7, 0, 0, 4, 0);
    f.step(3);

    assert!(f.has_modifier(near_ally, |m| {
        m.kind.effect_id() == EffectId::BRILLIANCE_AURA_EFFECT
    }));
    assert!(f.has_modifier(far_ally, |m| {
        m.kind.effect_id() == EffectId::BRILLIANCE_AURA_EFFECT
    }));

    let near_gain = stats_of(&f.world, near_ally).mana_regen - near_base_regen;
    let far_gain = stats_of(&f.world, far_ally).mana_regen - far_base_regen;
    assert!(
        near_gain > far_gain * Fixed::from_int(2),
        "near ally should get 3x global mana regen: near={near_gain:?} far={far_gain:?}"
    );
    // CM gets both +3.0/s proximity regen AND +80% mana regen amp.
    let cm_with_aura = stats_of(&f.world, f.hero).mana_regen;
    assert!(cm_with_aura > cm_base_regen + near_gain);

    // Break disables both the aura and CM's self mana regen amp.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(120)),
    );
    f.step(2);
    assert_eq!(stats_of(&f.world, far_ally).mana_regen, far_base_regen);
    assert_eq!(stats_of(&f.world, f.hero).mana_regen, cm_base_regen);
}

#[test]
fn arcane_aura_stops_when_cm_dies_and_skips_when_absent() {
    // 1. Living CM grants Arcane Aura; killing CM lets the aura expire after AURA_LINGER_TICKS.
    let mut f = cm_arena(400);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (400, 0));
    set_cm_skills(&mut f, 7, 0, 0, 0, 0);
    f.step(2);
    let base_regen = stats_of(&f.world, ally).mana_regen;

    set_cm_skills(&mut f, 7, 0, 0, 4, 0);
    f.step(3);
    assert!(
        f.has_modifier(ally, |m| m.kind.effect_id()
            == EffectId::BRILLIANCE_AURA_EFFECT),
        "living CM must apply Arcane Aura to allies"
    );
    assert!(stats_of(&f.world, ally).mana_regen > base_regen);

    // Kill CM -> aura is no longer refreshed and expires after AURA_LINGER_TICKS.
    f.world
        .push_hit(Some(f.foe), f.hero, 10_000, DamageKind::Pure, None);
    f.step(1);
    assert!(!f.world.alive(f.hero), "CM must be dead");
    f.step(rules::AURA_LINGER_TICKS + 2);
    assert!(
        !f.has_modifier(ally, |m| m.kind.effect_id()
            == EffectId::BRILLIANCE_AURA_EFFECT),
        "Arcane Aura must expire after CM dies"
    );
    assert_eq!(stats_of(&f.world, ally).mana_regen, base_regen);

    // 2. Match without Crystal Maiden skips the aura scan cleanly.
    let mut no_cm = HeroTestFixture::new(HeroId::SVEN, 400);
    no_cm.step(5);
    assert!(
        !no_cm.has_modifier(no_cm.hero, |m| {
            m.kind.effect_id() == EffectId::BRILLIANCE_AURA_EFFECT
        }),
        "non-CM match must not apply Arcane Aura"
    );
}

#[test]
fn glacial_guard_innate_barrier_scaling_soak_dispel_break_and_l20_talent() {
    let mut f = cm_arena(400);
    set_cm_skills(&mut f, 10, 4, 0, 0, 0);
    let foe_pos = f.world.pos(f.foe).expect("foe pos");

    // L10 without talent: (30 + 2*10)% = 50% of 175 mana = 87 physical barrier.
    f.cast(0, 0, Target::Pos(foe_pos));
    f.step(12);
    assert_eq!(barrier_left(&f.world, f.hero), 87);

    // Soaks physical damage, leaves magical damage unsoaked.
    let hp_before = f.hp(f.hero);
    f.world
        .push_hit(Some(f.foe), f.hero, 50, DamageKind::Physical, None);
    f.step(1);
    assert_eq!(
        f.hp(f.hero),
        hp_before,
        "physical barrier soaks physical damage"
    );
    assert!(barrier_left(&f.world, f.hero) < 87);

    // Basic dispellable.
    f.world.dispel(f.hero, Dispel::Buffs, DispelPower::Basic);
    assert_eq!(barrier_left(&f.world, f.hero), 0);

    // L20 right talent (+20% -> 70% at L10): 175 * 70 / 100 = 122.
    grant_talent(&mut f.world, f.hero, Talent::GlacialGuardManaMultiplier);
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.cast(0, 0, Target::Pos(foe_pos));
    f.step(12);
    assert_eq!(barrier_left(&f.world, f.hero), 122);

    // Break suppresses Glacial Guard.
    f.world.dispel(f.hero, Dispel::Buffs, DispelPower::Basic);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(120)),
    );
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.cast(0, 0, Target::Pos(foe_pos));
    f.step(12);
    assert_eq!(barrier_left(&f.world, f.hero), 0);
}

#[test]
fn freezing_field_channel_slow_explosions_stop_and_l20_talent() {
    let mut f = cm_arena(300);
    set_cm_skills(&mut f, 20, 0, 0, 0, 3);
    f.set_level_and_skills(f.foe, 25, [0, 0, 0, 0]);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Rooted, None, None, Some(200)),
    );
    grant_talent(&mut f.world, f.hero, Talent::FreezingFieldDamage);
    let hp_before = f.hp(f.foe);

    // Slot 4 is FREEZING_FIELD, slot 5 is FREEZING_FIELD_STOP.
    f.cast(0, 4, Target::None);
    f.step(40);
    assert!(f.world.has_freezing_field(f.hero));
    assert!(f.has_modifier(f.foe, |m| {
        m.kind.effect_id() == EffectId::FREEZING_FIELD_SLOW
    }));

    // Without Scepter, Freezing Field is a stationary channel cancelled by a stop order
    // (FREEZING_FIELD_STOP only swaps in with Scepter, tested below).
    f.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    f.step(2);
    assert!(!f.world.has_freezing_field(f.hero));

    // Recast and let it run longer so explosions hit foe.
    f.world.abilities.get_mut(f.hero).unwrap().slots[4].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = f.world.stats.get(f.hero).unwrap().max_mana;
    f.cast(0, 4, Target::None);
    f.step(90);
    assert!(
        f.hp(f.foe) < hp_before,
        "Freezing Field explosions should damage enemy inside radius"
    );
}

#[test]
fn freezing_field_scepter_mobile_self_slow_and_2s_frostbite() {
    let mut f = cm_arena(350);
    set_cm_skills(&mut f, 18, 0, 4, 0, 3);
    f.set_level_and_skills(f.foe, 25, [0, 0, 0, 0]);
    grant_scepter(&mut f.world, f.hero);
    let cm_start = f.world.pos(f.hero).expect("cm pos");
    let ms_before = stats_of(&f.world, f.hero).move_speed;

    f.cast(0, 4, Target::None);
    f.step(2);
    assert!(f.world.has_freezing_field(f.hero));
    let ms_during = stats_of(&f.world, f.hero).move_speed;
    assert!(
        ms_during < ms_before,
        "Scepter Freezing Field slows CM by -75%: before={ms_before:?} during={ms_during:?}"
    );

    // CM can move while Scepter Freezing Field is active without cancelling it.
    f.order(
        0,
        Order::Move {
            target: Target::Pos(cm_start + Vec2::from_ints(0, 300)),
        },
    );
    // Before 2.0s (60 ticks), foe is not yet Frostbitten; at 2.0s (-1 + 3 = 2.0s VPK), Frostbite applies.
    f.step(50);
    assert!(!f.has_modifier(f.foe, |m| matches!(m.kind, ModifierKind::Frostbite { .. })));
    f.step(15);
    assert!(f.world.has_freezing_field(f.hero));
    assert_ne!(f.world.pos(f.hero).unwrap(), cm_start);
    assert!(
        f.has_modifier(f.foe, |m| matches!(m.kind, ModifierKind::Frostbite { .. })),
        "enemy in Scepter Freezing Field for 2.0s (60 ticks) should be Frostbitten"
    );

    // Let Scepter Freezing Field expire naturally after 10.0s (300 ticks): dwell state must be cleaned up.
    f.step(245);
    assert!(!f.world.has_freezing_field(f.hero));
    assert!(
        f.world.crystal_maiden.freezing_field_dwell.is_empty(),
        "Scepter Freezing Field natural expiry must clean up freezing_field_dwell"
    );

    // Enemy stun still interrupts an active Scepter Freezing Field.
    f.world.abilities.get_mut(f.hero).unwrap().slots[4].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = f.world.stats.get(f.hero).unwrap().max_mana;
    f.cast(0, 4, Target::None);
    f.step(2);
    assert!(f.world.has_freezing_field(f.hero));
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(30)),
    );
    f.step(2);
    assert!(!f.world.has_freezing_field(f.hero));
    assert!(f.world.crystal_maiden.freezing_field_dwell.is_empty());
}

#[test]
fn crystal_clone_own_frostbite_order_and_natural_expiry_immediate_discard() {
    let mut f = cm_arena(250);
    set_cm_skills(&mut f, 12, 4, 4, 0, 2);
    grant_shard(&mut f.world, f.hero);
    f.step(1);
    let start = f.world.pos(f.hero).expect("cm pos");

    // Cast Crystal Clone and shatter it via a real Order::Cast(FROSTBITE, clone).
    f.cast(0, 3, Target::Pos(start + Vec2::from_ints(0, 500)));
    f.step(12);
    let clone = find_clone(&f.world).expect("crystal clone statue");
    f.cast(0, 1, Target::Unit(wire_id(clone)));
    f.step(30); // cast point (9) + 2 Frostbite ticks (15) = 200 dmg > 150 HP
    assert!(
        !f.world.alive(clone),
        "real Frostbite order must shatter CM's own clone"
    );
    assert!(
        f.has_modifier(f.foe, |m| matches!(m.kind, ModifierKind::Frostbite { .. })),
        "shattering own clone via Frostbite order must Frostbite nearby enemy"
    );

    // Clear enemy Frostbite, recast Crystal Clone, and let it expire naturally at 150 ticks.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    f.world.abilities.get_mut(f.hero).unwrap().slots[3].cooldown = 0;
    f.world.mana.get_mut(f.hero).unwrap().mana = f.world.stats.get(f.hero).unwrap().max_mana;
    f.cast(0, 3, Target::Pos(start + Vec2::from_ints(0, 500)));
    let clone2 = find_clone(&f.world).expect("second crystal clone");
    // Move foe near clone2 and step to exact 150-tick natural expiry.
    f.world.transform.get_mut(f.foe).unwrap().pos =
        f.world.pos(clone2).unwrap() + Vec2::from_ints(200, 0);
    f.step(150);
    assert!(
        !f.world.alive(clone2),
        "naturally expired Crystal Clone must be discarded immediately on shatter tick"
    );
    assert!(
        f.has_modifier(f.foe, |m| matches!(m.kind, ModifierKind::Frostbite { .. })),
        "naturally expired Crystal Clone must shatter and Frostbite nearby enemy"
    );
}

#[test]
fn crystal_clone_shard_slide_during_channel_and_shatter_frostbite() {
    let mut f = cm_arena(250);
    set_cm_skills(&mut f, 12, 4, 4, 0, 2);
    grant_shard(&mut f.world, f.hero);
    f.step(1); // sync_shard_abilities grants slot 3 level 1
    let start = f.world.pos(f.hero).expect("cm pos");

    // Start channeling Freezing Field, then cast Crystal Clone (slot 3) during channel.
    f.cast(0, 4, Target::None);
    f.step(2);
    assert!(f.world.has_freezing_field(f.hero));

    f.cast(0, 3, Target::Pos(start + Vec2::from_ints(0, 500)));
    assert_eq!(
        f.world.crystal_maiden.clone_hops.len(),
        1,
        "the cast must start one slide"
    );
    let mut stepped = 0;
    while !f.world.crystal_maiden.clone_hops.is_empty() && stepped < 12 {
        f.step(1);
        stepped += 1;
    }
    assert!(
        f.world.crystal_maiden.clone_hops.is_empty(),
        "the slide ends within 12 ticks"
    );
    // Freezing Field channel is NOT interrupted by Crystal Clone (IGNORE_CHANNEL).
    assert!(f.world.has_freezing_field(f.hero));
    // `hop_distance` 275 is the whole of the slide; the statue she leaves under her does not ease
    // her along.
    super::forced_motion::assert_covered(
        start,
        f.world.pos(f.hero).unwrap(),
        275,
        "Crystal Clone slide",
    );
    f.step(12 - stepped);

    // Clone statue exists with 150 HP at start; destroying it with CM's own Crystal Nova shatters
    // and Frostbites nearby foe.
    let clone = find_clone(&f.world).expect("crystal clone statue");
    assert_eq!(f.max_hp(clone).to_int(), 150);
    let clone_pos = f.world.pos(clone).expect("clone pos");
    f.cast(0, 5, Target::None); // stop FF so we can cast Q
    f.step(2);
    f.world.mana.get_mut(f.hero).unwrap().mana = f.world.stats.get(f.hero).unwrap().max_mana;
    f.cast(0, 0, Target::Pos(clone_pos));
    f.step(24);
    assert!(
        !f.world.alive(clone),
        "CM's Crystal Nova should destroy her 150 HP clone"
    );
    assert!(
        f.has_modifier(f.foe, |m| matches!(m.kind, ModifierKind::Frostbite { .. })),
        "shattered Crystal Clone should Frostbite enemies within 425 radius"
    );
}

#[test]
fn crystal_clone_statue_rejects_hand_of_midas_and_helm_of_the_dominator() {
    use super::hero_harness::give_item_slot;
    use bota_proto::ItemId;

    let mut f = cm_arena(250);
    set_cm_skills(&mut f, 12, 4, 4, 0, 2);
    grant_shard(&mut f.world, f.hero);
    f.step(1);
    let start = f.world.pos(f.hero).expect("cm pos");
    f.cast(0, 3, Target::Pos(start + Vec2::from_ints(0, 500)));
    f.step(4);
    let clone = find_clone(&f.world).expect("crystal clone statue");

    let midas = give_item_slot(&mut f.world, f.foe, ItemId::HAND_OF_MIDAS);
    let dom = give_item_slot(&mut f.world, f.foe, ItemId::HELM_OF_THE_DOMINATOR);
    let ov = give_item_slot(&mut f.world, f.foe, ItemId::HELM_OF_THE_OVERLORD);

    let mut events = Vec::new();
    let foe_gold_before = f.world.seats[1].gold;
    assert!(
        !f.world
            .use_item(f.foe, midas, Target::Unit(wire_id(clone)), &mut events),
        "Hand of Midas must not transmute Crystal Clone statue"
    );
    assert!(
        !f.world
            .use_item(f.foe, dom, Target::Unit(wire_id(clone)), &mut events),
        "Helm of the Dominator must not dominate Crystal Clone statue"
    );
    assert!(
        !f.world
            .use_item(f.foe, ov, Target::Unit(wire_id(clone)), &mut events),
        "Helm of the Overlord must not dominate Crystal Clone statue"
    );
    assert!(f.world.alive(clone), "clone statue must remain alive");
    assert_eq!(f.world.team.get(clone), Some(&Team::Radiant));
    assert_eq!(f.world.seats[1].gold, foe_gold_before);
}

#[test]
fn drafted_scepter_freezing_field_requires_learned_frostbite() {
    for (first, rank) in [
        (AbilityId::WARCRY, 0),
        (AbilityId::FROSTBITE, 0),
        (AbilityId::FROSTBITE, 4),
    ] {
        let mut f = HeroTestFixture::draft(
            HeroId::SVEN,
            [first, AbilityId::CRYSTAL_NOVA, AbilityId::BRILLIANCE_AURA],
            AbilityId::FREEZING_FIELD,
        );
        f.world.transform.get_mut(f.foe).unwrap().pos = f.mid + Vec2::from_ints(350, 0);
        f.set_level_and_skills(f.foe, 25, [0, 0, 0, 0]);
        let skills: Vec<_> = f
            .world
            .abilities
            .get(f.hero)
            .unwrap()
            .slots
            .iter()
            .map(|slot| match slot.id {
                AbilityId::FREEZING_FIELD => 1,
                AbilityId::FROSTBITE => rank,
                _ => slot.level,
            })
            .collect();
        f.set_level_and_skills(f.hero, 18, skills);
        grant_scepter(&mut f.world, f.hero);
        let field = f.draft_slot(AbilityId::FREEZING_FIELD);
        f.draft_order(Order::Cast {
            slot: bota_proto::AbilitySlot(field),
            target: Target::None,
        });
        f.step(70);
        assert!(f.world.has_freezing_field(f.hero));
        assert!(f.has_effect(f.foe, EffectId::FREEZING_FIELD_SLOW));
        assert_eq!(
            f.has_modifier(f.foe, |held| matches!(
                held.kind,
                ModifierKind::Frostbite { .. }
            )),
            rank > 0
        );
    }
}

/// Eldwurm's Edda lifts Crystal Nova to a fifth rank, the zero-based rank `4` its guard admits:
/// the nova still goes out at that rank.
#[test]
fn crystal_nova_casts_at_eldwurms_edda_rank() {
    let mut f = cm_arena(500);
    set_cm_skills(&mut f, 15, 4, 0, 0, 0);
    super::hero_harness::consume_edda(&mut f.world, f.hero, AbilityId::CRYSTAL_NOVA);
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    f.cast(0, 0, Target::Pos(foe_pos));
    f.step(12);
    assert!(f.has_modifier(f.foe, |m| m.kind.effect_id() == EffectId::CRYSTAL_NOVA));
}

#[test]
fn freezing_field_stop_stays_off_bar_until_freezing_field_runs_and_cancels_on_cast() {
    let mut f = cm_arena(350);
    set_cm_skills(&mut f, 18, 1, 1, 1, 3);
    grant_scepter(&mut f.world, f.hero);
    let own_abilities = |f: &HeroTestFixture| {
        f.world
            .view(Team::Radiant)
            .unit(wire_id(f.hero))
            .expect("cm in view")
            .abilities
            .clone()
    };

    let idle = own_abilities(&f);
    assert!(
        !idle
            .iter()
            .any(|ab| ab.id == AbilityId::FREEZING_FIELD_STOP),
        "idle bar must hide FREEZING_FIELD_STOP: {idle:?}"
    );
    assert!(
        idle.iter()
            .find(|ab| ab.id == AbilityId::FREEZING_FIELD)
            .is_some_and(|ab| ab.visible),
        "idle FREEZING_FIELD must be visible"
    );

    f.cast_projected(f.hero, AbilityId::FREEZING_FIELD, Target::None);
    f.step(2);
    assert!(f.world.has_freezing_field(f.hero));
    let active = own_abilities(&f);
    assert!(
        active
            .iter()
            .find(|ab| ab.id == AbilityId::FREEZING_FIELD_STOP)
            .is_some_and(|ab| ab.visible),
        "active bar must show FREEZING_FIELD_STOP: {active:?}"
    );
    assert!(
        active
            .iter()
            .find(|ab| ab.id == AbilityId::FREEZING_FIELD)
            .is_some_and(|ab| !ab.visible),
        "active FREEZING_FIELD must hide behind its stop"
    );

    f.cast_projected(f.hero, AbilityId::FREEZING_FIELD_STOP, Target::None);
    f.step(2);
    assert!(!f.world.has_freezing_field(f.hero));
    let after = own_abilities(&f);
    assert!(
        !after
            .iter()
            .any(|ab| ab.id == AbilityId::FREEZING_FIELD_STOP),
        "bar must hide FREEZING_FIELD_STOP after cancel: {after:?}"
    );
    assert!(
        after
            .iter()
            .find(|ab| ab.id == AbilityId::FREEZING_FIELD)
            .is_some_and(|ab| ab.visible),
        "FREEZING_FIELD must be visible again after cancel"
    );
}
