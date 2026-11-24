//! End-to-end tests for Slark (`npc_dota_hero_slark`) in Dota 7.42.

use bota_core::{ModifierKind, Talent, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Angle, DamageKind, EffectId, Fixed, HeroId, ItemId, Order, SlotId,
    Target, Team, Vec2,
};

use crate::game::tests::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, grant_talent, stats_of,
};
use crate::game::{Dispel, DispelPower, Modifier, wire_id};

fn slot_of(f: &HeroTestFixture, ability: AbilityId) -> u8 {
    f.world
        .abilities
        .get(f.hero)
        .expect("abilities")
        .slots
        .iter()
        .position(|s| s.id == ability)
        .expect("slark ability slot") as u8
}

#[test]
fn slark_dark_pact_delay_pulses_strong_dispel_and_non_lethal_self_damage() {
    let mut f = HeroTestFixture::new(HeroId::SLARK, 260);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 0]);
    let q = slot_of(&f, AbilityId::DARK_PACT);

    // Lower Slark's HP to 5 and disarm foe so we test Dark Pact's own damage & non-lethal self-damage.
    f.world.health.get_mut(f.hero).expect("hp").hp = Fixed::from_int(5);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, Some(f.hero), None, Some(200)),
    );
    // Keep Slark standing at origin so only Dark Pact damages foe (no auto-attack).
    f.order(
        0,
        Order::Move {
            target: Target::Pos(f.mid),
        },
    );
    let foe_hp_before = f.hp(f.foe);

    f.cast(0, q, Target::None);
    // Apply a stun during the 1.5s delay; Dark Pact must still pulse and Strong Dispel it.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Stunned, Some(f.foe), None, Some(120)),
    );
    assert!(f.world.held(f.hero));

    // Still delayed after 40 ticks (< 45).
    f.step(40);
    assert!(f.world.held(f.hero), "stun remains during 1.5s delay");

    // Step past delay + all 10 pulses (45 + 30 ticks).
    f.step(40);
    assert!(!f.world.held(f.hero), "Dark Pact pulses Strong Dispel stun");
    assert!(
        f.world.alive(f.hero) && f.hp(f.hero) >= Fixed::ONE,
        "Dark Pact self-damage is non-lethal"
    );
    // 10 pulses * 30 Magical = 300 raw -> ~225 after 25% magic resist (minus foe's regen).
    let foe_lost = (foe_hp_before - f.hp(f.foe)).to_int();
    assert!(
        (200..=240).contains(&foe_lost),
        "expected ~225 net Dark Pact damage, got {foe_lost}"
    );
}

#[test]
fn slark_dark_pact_talents_reduce_cooldown_and_boost_damage() {
    let mut f = HeroTestFixture::new(HeroId::SLARK, 200);
    f.set_level_and_skills(f.hero, 15, [4, 1, 1, 0]);
    let q = slot_of(&f, AbilityId::DARK_PACT);

    let cd_base = f.world.ability_cooldown(f.hero, AbilityId::DARK_PACT, 4);
    grant_talent(&mut f.world, f.hero, Talent::DarkPactCooldown);
    let cd_talented = f.world.ability_cooldown(f.hero, AbilityId::DARK_PACT, 4);
    assert!(
        cd_talented < cd_base,
        "L10 right talent reduces Dark Pact CD ({cd_talented} < {cd_base})"
    );
    assert_eq!(cd_base - cd_talented, 22); // 0.75s * 30 = 22.5 -> 22 or 23 ticks

    grant_talent(&mut f.world, f.hero, Talent::DarkPactDamage);
    let foe_hp_before = f.hp(f.foe);
    f.cast(0, q, Target::None);
    f.step(80);
    let foe_lost = (foe_hp_before - f.hp(f.foe)).to_int();
    // 370 raw -> ~277 after 25% magic resist (minus regen).
    assert!(
        foe_lost >= 250,
        "L15 right talent boosts Dark Pact damage, got {foe_lost}"
    );
}

#[test]
fn slark_pounce_leaps_latches_leashes_clamps_movement_and_blocks_blink() {
    let mut f = HeroTestFixture::new(HeroId::SLARK, 300);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 0]);
    // Face directly east toward foe at +300 X.
    f.world.transform.get_mut(f.hero).expect("t").facing = Angle::default();
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::BLINK_DAGGER);

    let w = slot_of(&f, AbilityId::POUNCE);
    f.cast(0, w, Target::None);
    f.step(10);

    assert!(
        f.has_modifier(f.foe, |m| matches!(
            m.kind,
            ModifierKind::PounceLeash { .. }
        )),
        "Pounce latches and leashes enemy hero"
    );
    // Level 4 Pounce applies 4 Essence Shift stacks on latch.
    let es_stacks = f
        .world
        .modifiers
        .get(f.hero)
        .expect("mods")
        .active()
        .filter(|m| matches!(m.kind, ModifierKind::EssenceShiftBuff { .. }))
        .count();
    assert_eq!(es_stacks, 4, "L4 Pounce applies 4 Essence Shift stacks");

    // Leash blocks Blink Dagger (`ROOT_DISABLES`): foe cannot blink away.
    let anchor = f.world.pos(f.foe).expect("foe pos");
    f.world.advance_trusted(&[crate::game::Command {
        slot: SlotId(1),
        unit: None,
        order: Order::Use {
            slot: bota_proto::ItemSlot(0),
            target: Target::Pos(f.mid + Vec2::from_ints(1200, 0)),
        },
        queue: false,
        seq: 0,
    }]);
    assert!(
        f.world
            .pos(f.foe)
            .expect("foe pos")
            .within(anchor, rules::units(50)),
        "Pounce leash blocks Blink Dagger"
    );

    // Walking away from anchor is clamped to leash radius (400).
    f.order(
        1,
        Order::Move {
            target: Target::Pos(anchor + Vec2::from_ints(1500, 0)),
        },
    );
    f.step(60);
    let after = f.world.pos(f.foe).expect("foe pos");
    assert!(
        after.within(anchor, rules::units(rules::POUNCE_LEASH_RADIUS + 2)),
        "leashed foe stays within 400 radius of anchor"
    );
}

#[test]
fn slark_pounce_scepter_grants_two_charges_and_longer_distance() {
    let mut f = HeroTestFixture::new(HeroId::SLARK, 2000);
    f.set_level_and_skills(f.hero, 12, [1, 4, 1, 0]);
    grant_scepter(&mut f.world, f.hero);
    f.world.transform.get_mut(f.hero).expect("t").facing = Angle::default();

    let start = f.world.pos(f.hero).expect("pos");
    let w = slot_of(&f, AbilityId::POUNCE);
    f.cast(0, w, Target::None);
    // Live 7.42 fidelity: Scepter Pounce leaps 900u at 1200 u/s (40 u/tick -> 0.75s = 23 ticks).
    f.step(23);
    assert!(
        !f.has_modifier(f.hero, |m| matches!(m.kind, ModifierKind::Pounce { .. })),
        "Scepter Pounce completes 900u leap in 0.75s (23 ticks at 1200 u/s)"
    );
    let after_first = f.world.pos(f.hero).expect("pos");
    let dist1 = (after_first.x - start.x).to_int();
    assert!(
        (895..=905).contains(&dist1),
        "Scepter Pounce leaps ~900 units in 0.75s, got {dist1}"
    );

    // 2nd charge is immediately ready!
    f.cast(0, w, Target::None);
    f.step(23);
    let after_second = f.world.pos(f.hero).expect("pos");
    let dist2 = (after_second.x - after_first.x).to_int();
    assert!(
        (895..=905).contains(&dist2),
        "Scepter 2nd Pounce charge leaps ~900 units in 0.75s, got {dist2}"
    );
}

#[test]
fn slark_pounce_latch_radius_includes_target_bound_radius() {
    // Live 7.42 fidelity: latch checks center-to-center <= POUNCE_RADIUS (120) + target_bound (24) = 144u.
    let mut f = HeroTestFixture::new(HeroId::SLARK, 300);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 0]);
    f.world.transform.get_mut(f.hero).expect("t").facing = Angle::default();
    // Place stationary foe at perpendicular offset 140u (outside 120u, inside 120 + 24 = 144u).
    f.world.transform.get_mut(f.foe).expect("t").pos = f.mid + Vec2::from_ints(300, 140);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Rooted, Some(f.hero), None, Some(60)),
    );
    f.world.refresh_stats_of(f.foe);

    assert!(f.world.cast_pounce(f.hero, 3).is_some());
    // Prevent auto-acquire from walking Slark sideways off the leap line.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Rooted, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats_of(f.hero);
    f.step(15);
    assert!(
        f.has_modifier(f.foe, |m| matches!(
            m.kind,
            ModifierKind::PounceLeash { .. }
        )),
        "Pounce must latch enemy hero at 140u perpendicular offset (<= 120 + 24 = 144u)"
    );

    // Outside 144u (e.g. 150u perpendicular offset) must NOT latch.
    let mut f2 = HeroTestFixture::new(HeroId::SLARK, 300);
    f2.set_level_and_skills(f2.hero, 7, [1, 4, 1, 0]);
    f2.world.transform.get_mut(f2.hero).expect("t").facing = Angle::default();
    let foe2_pos = f2.mid + Vec2::from_ints(300, 150);
    f2.world.transform.get_mut(f2.foe).expect("t").pos = foe2_pos;
    f2.world.put_modifier(
        f2.foe,
        Modifier::new(ModifierKind::Rooted, Some(f2.hero), None, Some(60)),
    );
    f2.world.refresh_stats_of(f2.foe);

    assert!(f2.world.cast_pounce(f2.hero, 3).is_some());
    f2.world.put_modifier(
        f2.hero,
        Modifier::new(ModifierKind::Rooted, Some(f2.foe), None, Some(60)),
    );
    f2.world.refresh_stats_of(f2.hero);
    f2.step(25);
    assert_eq!(
        f2.world.pos(f2.foe),
        Some(foe2_pos),
        "rooted foe stayed stationary during Pounce"
    );
    assert_eq!(
        f2.world.pos(f2.hero).expect("pos").y,
        f2.mid.y,
        "Slark leaped strictly along y = mid.y"
    );
    assert!(
        !f2.has_modifier(f2.foe, |m| matches!(
            m.kind,
            ModifierKind::PounceLeash { .. }
        )),
        "Pounce must not latch enemy hero at 150u perpendicular offset (> 144u)"
    );
}

#[test]
fn slark_saltwater_shiv_manual_autocast_stacking_and_basic_dispel() {
    let mut f = HeroTestFixture::new(HeroId::SLARK, 120);
    f.world.immortal_heroes = true;
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 0]);
    let e = slot_of(&f, AbilityId::SALTWATER_SHIV);

    let slark_ms_base = stats_of(&f.world, f.hero).move_speed.to_int();
    let foe_ms_base = stats_of(&f.world, f.foe).move_speed.to_int();

    // 1. Manual cast on enemy hero.
    f.cast(0, e, Target::Unit(wire_id(f.foe)));
    f.step(2);
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed.to_int(),
        slark_ms_base + 16,
        "L4 Saltwater Shiv steals +16 flat MS"
    );
    assert_eq!(
        stats_of(&f.world, f.foe).move_speed.to_int(),
        foe_ms_base - 16,
        "L4 Saltwater Shiv drains -16 flat MS from victim"
    );

    // 2. Wait for cooldown (7.5s = 225 ticks), toggle autocast on, attack foe -> stacks independently!
    f.step(230);
    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(e),
        },
    );
    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(45);
    let debuff_stacks = f
        .world
        .modifiers
        .get(f.foe)
        .expect("mods")
        .active()
        .filter(|m| m.kind.effect_id() == EffectId::SALTWATER_SHIV_DEBUFF)
        .count();
    assert_eq!(
        debuff_stacks, 2,
        "Saltwater Shiv stacks independently via manual cast + autocast"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed.to_int(),
        slark_ms_base + 32
    );

    // 3. Basic dispel removes enemy debuff.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    f.world.refresh_stats_of(f.foe);
    assert_eq!(stats_of(&f.world, f.foe).move_speed.to_int(), foe_ms_base);
}

#[test]
fn slark_essence_shift_innate_drains_pierces_bkb_breaks_and_steals_permanent_agi() {
    let mut f = HeroTestFixture::new(HeroId::SLARK, 120);
    f.set_level_and_skills(f.hero, 25, [1, 1, 1, 0]);
    grant_talent(&mut f.world, f.hero, Talent::EssenceShiftAgility);

    let slark_agi_base = stats_of(&f.world, f.hero).attributes.agility.to_int();
    let foe_str_base = stats_of(&f.world, f.foe).attributes.strength.to_int();

    // Give foe Spell Immunity (BKB): Essence Shift pierces Debuff Immunity!
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, Some(f.foe), None, Some(120)),
    );
    f.world.refresh_stats_of(f.foe);

    f.order(
        0,
        Order::Attack {
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(60);
    // Verify multiple attacks stack >= 2 independent Essence Shift buffs & debuffs!
    let stacks_before_break = f
        .world
        .modifiers
        .get(f.hero)
        .expect("mods")
        .active()
        .filter(|m| matches!(m.kind, ModifierKind::EssenceShiftBuff { .. }))
        .count();
    let debuff_stacks = f
        .world
        .modifiers
        .get(f.foe)
        .expect("mods")
        .active()
        .filter(|m| matches!(m.kind, ModifierKind::EssenceShiftDebuff))
        .count();
    assert!(
        stacks_before_break >= 2 && debuff_stacks >= 2,
        "multiple attacks stack independent Essence Shift instances (buff={stacks_before_break}, debuff={debuff_stacks})"
    );
    assert!(
        stats_of(&f.world, f.hero).attributes.agility.to_int() >= slark_agi_base + 8,
        "Essence Shift pierces Debuff Immunity and stacks +4 AGI/hit with L25 talent"
    );
    assert!(
        stats_of(&f.world, f.foe).attributes.strength.to_int() <= foe_str_base - 2,
        "Essence Shift stacks enemy hero attribute drain"
    );

    // Under Break, no new Essence Shift stacks are gained.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(60)),
    );
    f.world.refresh_stats_of(f.hero);
    f.step(30);
    let stacks_after_break = f
        .world
        .modifiers
        .get(f.hero)
        .expect("mods")
        .active()
        .filter(|m| matches!(m.kind, ModifierKind::EssenceShiftBuff { .. }))
        .count();
    assert_eq!(
        stacks_after_break, stacks_before_break,
        "Break prevents gaining new Essence Shift stacks"
    );

    // Let BKB expire, then kill affected foe within 300 radius -> +1 permanent Agility stack!
    f.step(35);
    f.world
        .push_hit(Some(f.hero), f.foe, 10_000, DamageKind::Pure, None);
    f.step(2);
    let perm = f
        .world
        .modifiers
        .get(f.hero)
        .expect("mods")
        .active()
        .find_map(|m| match m.kind {
            ModifierKind::Counter {
                effect: EffectId::ESSENCE_SHIFT_PERMANENT,
                count,
            } => Some(count),
            _ => None,
        })
        .unwrap_or(0);
    assert_eq!(
        perm, 1,
        "killing Essence-Shifted foe grants +1 permanent AGI"
    );

    // Slark dying and respawning retains permanent Essence Shift Agility stacks (kept_through_death).
    f.world.rule_overrides.fixed_respawn = Some(10);
    f.world
        .push_hit(Some(f.foe), f.hero, 10_000, DamageKind::Pure, None);
    f.step(2);
    assert!(!f.world.alive(f.hero), "Slark died");
    f.step(15);
    assert!(f.world.alive(f.hero), "Slark respawned");
    let perm_after_respawn = f
        .world
        .modifiers
        .get(f.hero)
        .expect("mods")
        .active()
        .find_map(|m| match m.kind {
            ModifierKind::Counter {
                effect: EffectId::ESSENCE_SHIFT_PERMANENT,
                count,
            } => Some(count),
            _ => None,
        })
        .unwrap_or(0);
    assert_eq!(
        perm_after_respawn, 1,
        "permanent Essence Shift stacks survive death and respawn"
    );
    assert_eq!(
        stats_of(&f.world, f.hero).attributes.agility.to_int(),
        slark_agi_base + 1,
        "permanent +1 Agility remains active after respawn"
    );
    assert!(
        bota_core::effect_def(EffectId::ESSENCE_SHIFT_DEBUFF)
            .expect("def")
            .kept_through_death,
        "modifier_slark_essence_shift_debuff_counter must persist through death (MED-8)"
    );
}

#[test]
fn slark_dark_pact_clears_on_caster_death_during_delay() {
    let mut f = HeroTestFixture::new(HeroId::SLARK, 200);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 0]);
    let q = slot_of(&f, AbilityId::DARK_PACT);
    f.cast(0, q, Target::None);
    f.step(10);
    assert!(f.has_modifier(f.hero, |m| matches!(m.kind, ModifierKind::DarkPact { .. })));

    // Kill Slark during the 1.5s delay; Dark Pact must clear and never pulse on foe.
    f.world
        .push_hit(Some(f.foe), f.hero, 10_000, DamageKind::Pure, None);
    f.step(2);
    let foe_hp_at_death = f.hp(f.foe);
    assert!(
        !f.has_modifier(f.hero, |m| matches!(m.kind, ModifierKind::DarkPact { .. })),
        "Dark Pact modifier clears when Slark dies during delay"
    );
    f.step(70);
    assert!(
        f.hp(f.foe) >= foe_hp_at_death,
        "dead Slark emits zero Dark Pact pulses"
    );
}

#[test]
fn slark_shadow_dance_active_barracuda_unseen_and_neutral_disable() {
    let mut f = HeroTestFixture::new(HeroId::SLARK, 200);
    f.world.all_vision = false;
    f.set_level_and_skills(f.hero, 20, [1, 1, 1, 0]);
    let r = slot_of(&f, AbilityId::SHADOW_DANCE);
    f.world.abilities.get_mut(f.hero).expect("book").slots[usize::from(r)].level = 3;
    grant_talent(&mut f.world, f.hero, Talent::ShadowDanceRegen);
    grant_talent(&mut f.world, f.hero, Talent::ShadowDanceAttackSpeed);
    f.world.refresh_stats();
    f.world.refresh_sight();

    // Seen by foe at 200 distance -> Barracuda inactive.
    f.step(20);
    assert!(
        !f.has_modifier(f.hero, |m| {
            m.kind.effect_id() == EffectId::SHADOW_DANCE_PASSIVE_REGEN
        }),
        "Barracuda inactive while seen by enemy"
    );

    // Cast Shadow Dance active -> undetectable (`hides && true_sight_immune`) + Barracuda + +100 AS!
    let as_before = stats_of(&f.world, f.hero).attack_speed.to_int();
    f.cast(0, r, Target::None);
    f.step(2);
    let st = stats_of(&f.world, f.hero);
    assert!(
        st.hides && st.true_sight_immune,
        "Shadow Dance grants true-sight-immune invisibility"
    );
    assert!(!f.world.can_see(Team::Dire, f.hero));
    assert_eq!(st.attack_speed.to_int(), as_before + 100);
    assert!(
        f.has_modifier(f.hero, |m| {
            m.kind.effect_id() == EffectId::SHADOW_DANCE_PASSIVE_REGEN
        }),
        "Barracuda activates during Shadow Dance"
    );

    // Move foe far away (4000 units) so Slark is unseen after Shadow Dance expires.
    f.world.transform.get_mut(f.foe).expect("t").pos = f.mid + Vec2::from_ints(4000, 0);
    f.step(150);
    assert!(
        f.has_modifier(f.hero, |m| {
            m.kind.effect_id() == EffectId::SHADOW_DANCE_PASSIVE_REGEN
        }),
        "Barracuda activates when unseen by enemy team"
    );

    // Neutral damage disables Barracuda for 2.0s (60 ticks).
    let neutral = f.world.spawn_hero(
        Team::Neutral,
        f.mid + Vec2::from_ints(100, 0),
        SlotId(9),
        HeroId::AXE,
    );
    f.world
        .push_hit(Some(neutral), f.hero, 50, DamageKind::Physical, None);
    f.step(2);
    assert!(
        !f.has_modifier(f.hero, |m| {
            m.kind.effect_id() == EffectId::SHADOW_DANCE_PASSIVE_REGEN
        }),
        "Neutral damage disables Barracuda"
    );
}

#[test]
fn slark_depth_shroud_shard_hides_slark_and_allies() {
    let mut f = HeroTestFixture::new(HeroId::SLARK, 300);
    f.world.all_vision = false;
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (80, 0));
    grant_shard(&mut f.world, f.hero);
    f.step(1);

    let d = slot_of(&f, AbilityId::DEPTH_SHROUD);
    f.cast(0, d, Target::Pos(f.mid + Vec2::from_ints(40, 0)));
    f.step(5);

    let slark_st = stats_of(&f.world, f.hero);
    let ally_st = stats_of(&f.world, ally);
    assert!(
        slark_st.hides && slark_st.true_sight_immune,
        "Depth Shroud hides Slark"
    );
    assert!(
        ally_st.hides && ally_st.true_sight_immune,
        "Depth Shroud hides allied hero inside cloud"
    );
    assert!(!f.world.can_see(Team::Dire, ally));
}

#[test]
fn slark_fog_privacy_and_state_hash_determinism() {
    let run = || {
        let mut f = HeroTestFixture::new(HeroId::SLARK, 200);
        f.world.all_vision = false;
        f.set_level_and_skills(f.hero, 12, [4, 4, 4, 0]);
        grant_shard(&mut f.world, f.hero);
        let r = slot_of(&f, AbilityId::SHADOW_DANCE);
        f.world.abilities.get_mut(f.hero).expect("book").slots[usize::from(r)].level = 2;
        f.cast(0, slot_of(&f, AbilityId::DARK_PACT), Target::None);
        f.cast(0, r, Target::None);
        f.step(60);
        (f.world.hash(), f.world.can_see(Team::Dire, f.hero))
    };
    let (h1, seen1) = run();
    let (h2, seen2) = run();
    assert_eq!(h1, h2, "Slark simulation is strictly deterministic");
    assert!(!seen1 && !seen2, "Shadow Dance respects fog privacy");
}

#[test]
fn slark_saltwater_shiv_direct_cast_routes_through_unit_target_pipeline_and_charges_stick() {
    let mut f = HeroTestFixture::new(HeroId::SLARK, 120);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 0]);
    give_item(&mut f.world, f.foe, SlotId(1), ItemId::MAGIC_STICK);
    let e = slot_of(&f, AbilityId::SALTWATER_SHIV);

    // Invulnerable target is rejected by `resolve_ability_unit_target` before striking.
    f.world.put_modifier(
        f.foe,
        Modifier::new(
            ModifierKind::FountainInvulnerable,
            Some(f.foe),
            None,
            Some(30),
        ),
    );
    f.world.refresh_stats_of(f.foe);
    assert!(
        !f.world
            .cast_saltwater_shiv(f.hero, 3, Target::Unit(wire_id(f.foe))),
        "direct-cast Saltwater Shiv must reject invulnerable target via resolve_ability_unit_target"
    );
    f.step(35);

    // Normal direct-cast via Order::Cast charges enemy Magic Stick and applies debuff.
    f.cast(0, e, Target::Unit(wire_id(f.foe)));
    f.step(3);
    let stick_charges = f
        .world
        .inventory
        .get(f.foe)
        .and_then(|b| b.slots[0])
        .map_or(0, |s| s.charges);
    assert_eq!(
        stick_charges, 1,
        "direct-cast Saltwater Shiv must grant a Magic Stick charge"
    );
    assert!(f.has_effect(f.foe, EffectId::SALTWATER_SHIV_DEBUFF));
}
