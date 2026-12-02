//! Bloodseeker (`npc_dota_hero_bloodseeker`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, Cheat, EffectId, Fixed, HeroId, ItemId, SlotId, TalentSlot, Target, Vec2,
};

use crate::game::{Dispel, DispelPower, Entity, wire_id};

use super::hero_harness::{
    HeroTestFixture, give_item, grant_scepter, grant_shard, push_attack_hit, stats_of,
};

const BLOODRAGE: u8 = 0;
const BLOOD_RITE: u8 = 1;
const RUPTURE: u8 = 3;

fn bs_fixture(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::BLOODSEEKER, enemy_offset)
}

fn hp(fx: &HeroTestFixture, unit: Entity) -> Fixed {
    fx.world.health.get(unit).expect("health").hp
}

fn assert_target_local_reveal(fx: &mut HeroTestFixture, label: &str) {
    let saved_all_vision = fx.world.all_vision;
    let saved_hero_pos = fx.pos(fx.hero);
    let foe_pos = fx.pos(fx.foe);
    let invis = ModifierKind::StatMod {
        effect: EffectId::SHADOW_BLADE_INVIS,
        dispel: bota_core::Dispel::No,
        stackable: false,
        delta: bota_core::StatDelta::ZERO,
        flags: bota_core::ModFlags::INVISIBLE,
    };
    let bystander = fx.world.spawn_unit(
        &bota_core::MELEE_CREEP,
        bota_proto::Team::Dire,
        foe_pos + Vec2::from_ints(50, 0),
    );
    fx.world.put_modifier(
        fx.foe,
        crate::game::Modifier::new(invis, None, None, Some(30)),
    );
    fx.world.put_modifier(
        bystander,
        crate::game::Modifier::new(invis, None, None, Some(30)),
    );
    fx.world.all_vision = false;
    fx.world.transform.get_mut(fx.hero).unwrap().pos = foe_pos + Vec2::from_ints(4000, 0);
    fx.world.settle();
    assert!(
        fx.world.can_see(bota_proto::Team::Radiant, fx.foe),
        "{label} must reveal the marked invisible target through fog"
    );
    assert!(
        !fx.world.can_see(bota_proto::Team::Radiant, bystander),
        "{label} must not reveal an adjacent invisible enemy"
    );
    fx.world.despawn(bystander);
    fx.world
        .remove_modifiers_where(fx.foe, crate::game::RemovalReason::Removed, |held| {
            held.kind.effect_id() == EffectId::SHADOW_BLADE_INVIS
        });
    fx.world.transform.get_mut(fx.hero).unwrap().pos = saved_hero_pos;
    fx.world.all_vision = saved_all_vision;
    fx.world.settle();
}

fn refresh_hero(fx: &mut HeroTestFixture) {
    fx.world.cheats = true;
    let mut events = Vec::new();
    fx.world
        .cheat(SlotId(0), Some(fx.hero), Cheat::Refresh, &mut events);
}

#[test]
fn bloodseeker_base_stats_sanguivore_kill_and_nearby_assist_heal_and_break() {
    let mut fx = bs_fixture(150);
    let s1 = stats_of(&fx.world, fx.hero);
    assert_eq!(s1.max_hp, Fixed::from_int(680));
    assert_eq!(s1.max_mana, Fixed::from_int(279));
    assert_eq!(s1.damage, 59);
    assert_eq!(s1.damage_spread, 6);
    assert_eq!(s1.move_speed, Fixed::from_int(290));
    assert_eq!(s1.attack_time, 1700);
    assert_eq!(s1.attack_range, Fixed::from_int(150));

    // Stat talents: L10R (+200 HP) and L20L (+15 Agility).
    fx.set_level_and_skills(fx.hero, 20, [4, 4, 4, 3]);
    let before_hp = stats_of(&fx.world, fx.hero).max_hp;
    let before_agi = stats_of(&fx.world, fx.hero).attributes.agility;
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(1)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(4)));
    fx.world.refresh_stats();
    assert_eq!(
        stats_of(&fx.world, fx.hero).max_hp,
        before_hp + Fixed::from_int(200)
    );
    assert_eq!(
        stats_of(&fx.world, fx.hero).attributes.agility,
        before_agi + Fixed::from_int(15)
    );

    // Sanguivore heals Bloodseeker on killing an enemy hero.
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(200);
    fx.world.health.get_mut(fx.foe).unwrap().hp = Fixed::from_int(1);
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 50);
    fx.step(1);
    let healed_after_hero = hp(&fx, fx.hero).to_int();
    assert!(
        healed_after_hero > 200,
        "Sanguivore should heal on hero kill, got {healed_after_hero}"
    );

    // Break disables Sanguivore kill healing.
    let mut fx2 = bs_fixture(150);
    fx2.world.health.get_mut(fx2.hero).unwrap().hp = Fixed::from_int(200);
    fx2.world.health.get_mut(fx2.foe).unwrap().hp = Fixed::from_int(1);
    super::support::put_from(&mut fx2.world, fx2.hero, ModifierKind::Broken, fx2.foe, 60);
    fx2.world.refresh_stats();
    push_attack_hit(&mut fx2.world, fx2.hero, fx2.foe, 50);
    fx2.step(1);
    assert!(
        hp(&fx2, fx2.hero).to_int() <= 205,
        "Broken Sanguivore must not heal on kill"
    );

    // Nearby enemy hero death (within 300u, killed by another source) grants half Sanguivore heal.
    let mut fx3 = bs_fixture(200);
    fx3.world.health.get_mut(fx3.hero).unwrap().hp = Fixed::from_int(200);
    fx3.world.on_unit_death_bloodseeker(fx3.foe, None);
    let healed_assist = hp(&fx3, fx3.hero).to_int();
    assert!(
        healed_assist > 200,
        "Sanguivore should grant half heal on nearby enemy hero death, got {healed_assist}"
    );
}

#[test]
fn bloodseeker_bloodrage_stats_nonlethal_drain_shard_and_talents() {
    let mut fx = bs_fixture(150);
    fx.set_level_and_skills(fx.hero, 15, [4, 0, 0, 0]);
    let base_as = stats_of(&fx.world, fx.hero).attack_speed;
    let base_amp = stats_of(&fx.world, fx.hero).spell_amp_pct;

    fx.cast(0, BLOODRAGE, Target::None);
    assert!(fx.has_effect(fx.hero, EffectId::BLOODRAGE));
    let buffed = stats_of(&fx.world, fx.hero);
    assert_eq!(buffed.attack_speed, base_as + Fixed::from_int(130));
    assert_eq!(buffed.spell_amp_pct, base_amp + 24);

    // Non-lethal HP drain: at 5 HP (with foe out of aggro range), stepping 3s must never kill Bloodseeker.
    let foe_orig = fx.pos(fx.foe);
    fx.world.transform.get_mut(fx.foe).unwrap().pos = fx.mid + Vec2::from_ints(2000, 0);
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(5);
    fx.step(90);
    assert!(
        fx.world.alive(fx.hero),
        "Bloodrage drain must be non-lethal"
    );
    assert!(hp(&fx, fx.hero) >= Fixed::ONE);
    fx.world.transform.get_mut(fx.foe).unwrap().pos = foe_orig;

    // Basic dispellable.
    fx.world.dispel(fx.hero, Dispel::Buffs, DispelPower::Basic);
    assert!(!fx.has_effect(fx.hero, EffectId::BLOODRAGE));

    // L10L (+30 AS) and L15R (-0.7% drain) talents.
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(0)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(3)));
    refresh_hero(&mut fx);
    fx.cast(0, BLOODRAGE, Target::None);
    assert_eq!(
        stats_of(&fx.world, fx.hero).attack_speed,
        base_as + Fixed::from_int(160)
    );

    // Aghanim's Shard (7.42a) adds 1.5% target max HP Pure attack damage without healing Bloodseeker.
    grant_shard(&mut fx.world, fx.hero);
    fx.world.health.get_mut(fx.hero).unwrap().hp = Fixed::from_int(300);
    let foe_hp_before = hp(&fx, fx.foe).to_int();
    push_attack_hit(&mut fx.world, fx.hero, fx.foe, 1);
    fx.step(1);
    let bs_hp_after = hp(&fx, fx.hero).to_int();
    let foe_hp_after = hp(&fx, fx.foe).to_int();
    assert!(
        bs_hp_after <= 302,
        "7.42a: Bloodrage Shard must NOT heal Bloodseeker on attack, got {bs_hp_after}"
    );
    assert!(
        foe_hp_before - foe_hp_after > 5,
        "Bloodrage Shard should still deal bonus Pure damage on attack"
    );
}

#[test]
fn bloodseeker_blood_rite_delay_pure_damage_silence_bkb_and_talents() {
    let mut fx = bs_fixture(1000);
    fx.set_level_and_skills(fx.hero, 25, [0, 4, 0, 0]);
    let foe_pos = fx.world.pos(fx.foe).unwrap();
    let hp_before = hp(&fx, fx.foe).to_int();

    fx.cast(0, BLOOD_RITE, Target::Pos(foe_pos));
    // Cast point (0.3s = 9 ticks) + halfway through 2.6s (78 tick) delay: no damage or silence yet.
    fx.step(40);
    assert_eq!(hp(&fx, fx.foe).to_int(), hp_before);
    assert!(!fx.has_effect(fx.foe, EffectId::SILENCED));

    // After full delay: 265 Pure damage + 6s Silence (Basic dispellable).
    fx.step(60);
    let dmg = hp_before - hp(&fx, fx.foe).to_int();
    assert!((dmg - 265).abs() <= 5, "expected ~265 Pure dmg, got {dmg}");
    assert!(fx.has_effect(fx.foe, EffectId::SILENCED));
    fx.world.dispel(fx.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(!fx.has_effect(fx.foe, EffectId::SILENCED));

    // Debuff Immunity (BKB) blocks both non-piercing Pure damage and Silence.
    refresh_hero(&mut fx);
    fx.world.fill_pools(fx.foe);
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::SpellImmunity,
        fx.foe,
        140,
    );
    fx.world.refresh_stats();
    let hp_bkb = hp(&fx, fx.foe).to_int();
    fx.cast(0, BLOOD_RITE, Target::Pos(foe_pos));
    fx.step(105);
    assert_eq!(
        hp(&fx, fx.foe).to_int(),
        hp_bkb,
        "Blood Rite must not damage BKB'd enemy"
    );
    assert!(
        !fx.world.silenced(fx.foe),
        "Blood Rite silence must remain dormant while enemy is Debuff Immune"
    );

    // L15L (+100 Blood Rite damage) + L25R (+3s Silence duration -> 9s = 270 ticks).
    fx.world
        .remove_modifiers_where(fx.foe, crate::game::RemovalReason::Expired, |m| {
            matches!(m.kind, ModifierKind::SpellImmunity)
        });
    fx.world.refresh_stats();
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(2)));
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(7)));
    refresh_hero(&mut fx);
    fx.world.fill_pools(fx.foe);
    let hp_tal = hp(&fx, fx.foe).to_int();
    fx.cast(0, BLOOD_RITE, Target::Pos(foe_pos));
    fx.step(105);
    let dmg_tal = hp_tal - hp(&fx, fx.foe).to_int();
    assert!(
        (dmg_tal - 365).abs() <= 5,
        "expected ~365 Pure dmg with L15L talent, got {dmg_tal}"
    );
    assert!(fx.has_effect(fx.foe, EffectId::SILENCED));
}

#[test]
fn bloodseeker_thirst_scaling_uncapped_speed_vision_linger_and_break() {
    let mut fx = bs_fixture(1200);
    fx.set_level_and_skills(fx.hero, 25, [0, 0, 4, 0]);
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::TRAVEL_BOOTS_2);
    assert!(fx.world.learn_talent(fx.hero, TalentSlot(6))); // L25L: +15% Thirst MS (total 51%)
    fx.step(2);
    let full_hp_ms = stats_of(&fx.world, fx.hero).move_speed;
    assert!(!fx.has_effect(fx.hero, EffectId::BLOODSEEKER_THIRST_SPEED));

    // Drop enemy hero to 20% HP -> max Thirst bonus (+51% MS, uncapped > 550!) + Thirst vision.
    let foe_max = stats_of(&fx.world, fx.foe).max_hp;
    fx.world.health.get_mut(fx.foe).unwrap().hp = foe_max * Fixed::from_ratio(20, 100);
    fx.step(2);
    assert!(fx.has_effect(fx.hero, EffectId::BLOODSEEKER_THIRST_SPEED));
    assert!(fx.has_effect(fx.foe, EffectId::BLOODSEEKER_THIRST_VISION));
    let thirst_ms = stats_of(&fx.world, fx.hero).move_speed;
    assert!(
        thirst_ms > Fixed::from_int(550),
        "Thirst must uncap move speed past 550, got {thirst_ms:?} (base {full_hp_ms:?})"
    );
    assert_target_local_reveal(&mut fx, "Thirst");

    // Break suppresses Thirst speed AND clears Thirst vision immediately.
    super::support::put_from(&mut fx.world, fx.hero, ModifierKind::Broken, fx.foe, 30);
    fx.step(2);
    assert!(!fx.has_effect(fx.hero, EffectId::BLOODSEEKER_THIRST_SPEED));
    assert!(!fx.has_effect(fx.foe, EffectId::BLOODSEEKER_THIRST_VISION));

    // After Break ends, killing the enemy hero triggers 4s Thirst linger.
    fx.step(32);
    fx.world.on_unit_death_bloodseeker(fx.foe, Some(fx.hero));
    assert!(!fx.world.bloodseeker.thirst_lingers.is_empty());
}

#[test]
fn bloodseeker_rupture_initial_movement_cap_bkb_linkens_scepter_talent_and_teardown() {
    let mut fx = bs_fixture(700);
    fx.set_level_and_skills(fx.hero, 20, [0, 0, 0, 3]);
    let foe_id = wire_id(fx.foe);

    // Pierces BKB: deals 10% initial current HP Pure damage + applies undispellable Rupture.
    super::support::put_from(
        &mut fx.world,
        fx.foe,
        ModifierKind::SpellImmunity,
        fx.foe,
        150,
    );
    fx.world.refresh_stats();
    let hp0 = hp(&fx, fx.foe).to_int();
    fx.cast(0, RUPTURE, Target::Unit(foe_id));
    fx.step(18);
    let hp_after_init = hp(&fx, fx.foe).to_int();
    let expected_init = hp0 * 10 / 100;
    assert!(
        ((hp0 - hp_after_init) - expected_init).abs() <= 5,
        "Rupture initial Pure dmg: got {}, expected {expected_init}",
        hp0 - hp_after_init
    );
    assert!(fx.has_effect(fx.foe, EffectId::BLOODSEEKER_RUPTURE));

    // Undispellable even by Strong Dispel.
    fx.world
        .dispel(fx.foe, Dispel::Debuffs, DispelPower::Strong);
    assert!(fx.has_effect(fx.foe, EffectId::BLOODSEEKER_RUPTURE));

    // Moving 200 units deals 55% = 110 Pure damage on the next Rupture beat.
    let p0 = fx.world.pos(fx.foe).unwrap();
    fx.world.transform.get_mut(fx.foe).unwrap().pos = Vec2 {
        x: p0.x + Fixed::from_int(200),
        y: p0.y,
    };
    fx.step(10);
    let hp_after_walk = hp(&fx, fx.foe).to_int();
    let move_dmg = hp_after_init - hp_after_walk;
    assert!(
        (move_dmg - 110).abs() <= 5,
        "Rupture 200u walk dmg: got {move_dmg}, expected ~110"
    );

    // Teleporting 2000 units (>1300u cap) deals ZERO movement damage!
    let p1 = fx.world.pos(fx.foe).unwrap();
    fx.world.transform.get_mut(fx.foe).unwrap().pos = Vec2 {
        x: p1.x + Fixed::from_int(2000),
        y: p1.y,
    };
    fx.step(10);
    assert!(
        (hp(&fx, fx.foe).to_int() - hp_after_walk).abs() <= 5,
        "Rupture >1300u teleport must deal zero damage"
    );

    assert_rupture_linkens_scepter_and_reset();
}

fn assert_rupture_linkens_scepter_and_reset() {
    // Linken's Sphere blocks Rupture.
    let mut fx2 = bs_fixture(600);
    fx2.set_level_and_skills(fx2.hero, 18, [0, 0, 0, 3]);
    give_item(&mut fx2.world, fx2.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    fx2.step(1);
    fx2.cast(0, RUPTURE, Target::Unit(wire_id(fx2.foe)));
    fx2.step(18);
    assert!(!fx2.has_effect(fx2.foe, EffectId::BLOODSEEKER_RUPTURE));

    // Aghanim's Scepter grants 2 charges + L20R (+400 cast range: 800 -> 1200).
    let mut fx3 = bs_fixture(1100);
    fx3.set_level_and_skills(fx3.hero, 20, [0, 0, 0, 3]);
    assert!(fx3.world.learn_talent(fx3.hero, TalentSlot(5))); // L20R +400 cast range
    grant_scepter(&mut fx3.world, fx3.hero);
    fx3.step(2);
    let range = fx3
        .world
        .ability_cast_range(fx3.hero, AbilityId::RUPTURE, 3, false);
    assert_eq!(range, 1200);
    fx3.cast(0, RUPTURE, Target::Unit(wire_id(fx3.foe)));
    fx3.step(18);
    assert!(fx3.has_effect(fx3.foe, EffectId::BLOODSEEKER_RUPTURE));
    // Second charge is immediately available!
    fx3.cast(0, RUPTURE, Target::Unit(wire_id(fx3.foe)));
    fx3.step(18);
    assert!(fx3.has_effect(fx3.foe, EffectId::BLOODSEEKER_RUPTURE));

    // ResetHero tears down Bloodseeker runtime state cleanly.
    fx3.world.cheats = true;
    let mut events = Vec::new();
    fx3.world
        .cheat(SlotId(0), Some(fx3.hero), Cheat::ResetHero, &mut events);
    assert!(fx3.world.owned_effects.records.blood_rites.is_empty());
    assert!(fx3.world.bloodseeker.ruptures.is_empty());
    assert!(fx3.world.bloodseeker.thirst_lingers.is_empty());
}

#[test]
fn bloodseeker_bloodrage_unamplified_hp_drain_and_no_magic_stick_proc() {
    assert!(
        !bota_core::ability_def(AbilityId::BLOODRAGE)
            .expect("bloodrage def")
            .procs_magic_stick,
        "Bloodrage must not proc enemy Magic Stick / Wand"
    );
    let mut fx = bs_fixture(1500);
    fx.set_level_and_skills(fx.hero, 25, [4, 0, 0, 0]);
    give_item(&mut fx.world, fx.hero, SlotId(0), ItemId::KAYA);
    fx.world.refresh_stats();
    fx.world.fill_pools(fx.hero);

    let max_hp = stats_of(&fx.world, fx.hero).max_hp.to_int();
    let regen_in_2s = (stats_of(&fx.world, fx.hero).hp_regen * Fixed::from_int(60)).to_int();
    fx.cast(0, BLOODRAGE, Target::None);
    // Bloodrage adds +24% Spell Amp on top of Kaya, but drain must remain unamplified 1.2%/s.
    let hp_start = hp(&fx, fx.hero).to_int();
    fx.step(60); // 2 seconds
    let hp_end = hp(&fx, fx.hero).to_int();
    let expected_drain = (max_hp * 12 / 1000) * 2;
    let net_loss = hp_start - hp_end;
    let expected_net = (expected_drain - regen_in_2s).max(0);
    assert!(
        (net_loss - expected_net).abs() <= 4,
        "Bloodrage drain must be unamplified 1.2%/s: net_loss={net_loss}, expected_net={expected_net} (max_hp={max_hp})"
    );
}

#[test]
fn bloodseeker_rupture_lotus_single_reflection_and_scepter_charge_safety() {
    // 1. Scepter enemy with EchoShell (Lotus Orb) reflects Rupture ONCE and leaks NO charge slot.
    let mut fx = bs_fixture(700);
    fx.set_level_and_skills(fx.hero, 18, [0, 0, 0, 3]);
    grant_scepter(&mut fx.world, fx.foe);
    super::support::put_from(&mut fx.world, fx.foe, ModifierKind::EchoShell, fx.foe, 180);
    fx.world.refresh_stats();
    let bs_hp0 = hp(&fx, fx.hero).to_int();

    fx.cast(0, RUPTURE, Target::Unit(wire_id(fx.foe)));
    fx.step(18);
    assert!(fx.has_effect(fx.foe, EffectId::BLOODSEEKER_RUPTURE));
    assert!(fx.has_effect(fx.hero, EffectId::BLOODSEEKER_RUPTURE));
    // Single reflection: per Dota 7.38+ (`COMB-09`), reflected Rupture inherits the original
    // caster's Scepter (Bloodseeker has none -> 10% initial HP, NOT reflector's 15% and NOT 2x).
    let reflected_dmg = bs_hp0 - hp(&fx, fx.hero).to_int();
    let expected_single = bs_hp0 * 10 / 100;
    assert!(
        (reflected_dmg - expected_single).abs() <= 8,
        "Rupture Lotus reflection must fire once using original caster's Scepter: got {reflected_dmg}, expected ~{expected_single}"
    );
    assert!(
        !fx.world
            .death_prophet
            .charges
            .iter()
            .any(|c| c.owner == fx.foe && c.ability == AbilityId::RUPTURE),
        "Lotus reflector must not leak a Rupture AbilityChargeSlot"
    );

    // 2. Original caster's Linken's Sphere blocks the single Lotus reflection.
    let mut fx2 = bs_fixture(700);
    fx2.set_level_and_skills(fx2.hero, 18, [0, 0, 0, 3]);
    give_item(&mut fx2.world, fx2.hero, SlotId(0), ItemId::LINKENS_SPHERE);
    super::support::put_from(
        &mut fx2.world,
        fx2.foe,
        ModifierKind::EchoShell,
        fx2.foe,
        180,
    );
    fx2.world.refresh_stats();
    fx2.cast(0, RUPTURE, Target::Unit(wire_id(fx2.foe)));
    fx2.step(18);
    assert!(fx2.has_effect(fx2.foe, EffectId::BLOODSEEKER_RUPTURE));
    assert!(
        !fx2.has_effect(fx2.hero, EffectId::BLOODSEEKER_RUPTURE),
        "Bloodseeker's Linken's Sphere must block reflected Rupture"
    );

    // 3. Scepter Bloodseeker casting Rupture into Linken's Sphere spends 1 charge (2nd charge stays ready!).
    let mut fx3 = bs_fixture(700);
    fx3.set_level_and_skills(fx3.hero, 18, [0, 0, 0, 3]);
    grant_scepter(&mut fx3.world, fx3.hero);
    give_item(&mut fx3.world, fx3.foe, SlotId(1), ItemId::LINKENS_SPHERE);
    fx3.world.refresh_stats();
    fx3.cast(0, RUPTURE, Target::Unit(wire_id(fx3.foe)));
    fx3.step(18);
    assert!(!fx3.has_effect(fx3.foe, EffectId::BLOODSEEKER_RUPTURE));
    // Second charge must be immediately castable (0 cooldown on slot) and now land on the unshielded foe!
    fx3.cast(0, RUPTURE, Target::Unit(wire_id(fx3.foe)));
    fx3.step(18);
    assert!(
        fx3.has_effect(fx3.foe, EffectId::BLOODSEEKER_RUPTURE),
        "Second Scepter Rupture charge must be castable right after Linken's blocked the first"
    );
}

#[test]
fn thirst_updates_move_speed_on_application_and_removal() {
    let mut f = bs_fixture(1200);
    f.set_level_and_skills(f.hero, 15, [0, 0, 4, 0]);
    let base = stats_of(&f.world, f.hero).move_speed;
    let enemy_max = stats_of(&f.world, f.foe).max_hp;
    f.world.health.get_mut(f.foe).unwrap().hp = enemy_max * Fixed::from_ratio(1, 5);
    f.world.tick_bloodseeker();
    assert!(stats_of(&f.world, f.hero).move_speed > base);

    f.world.health.get_mut(f.foe).unwrap().hp = enemy_max;
    f.world.tick_bloodseeker();
    assert_eq!(stats_of(&f.world, f.hero).move_speed, base);
}
