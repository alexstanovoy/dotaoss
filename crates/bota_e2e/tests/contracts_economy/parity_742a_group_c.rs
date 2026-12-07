//! Dota 7.42a (build 6997) protocol-only causal E2E parity suite (Group C: 41 tests).

#![allow(clippy::too_many_lines)]

use std::time::Duration;

use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, ItemSlot, Order,
    RulePreset, StatusFlags, Team, UnitKind, Vec2,
};
use bota_testkit::{Seat, TestServer, dist, item, secs};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

/// H3-094 (M4): `silencer_glaives_of_wisdom` must NOT steal Intelligence from enemy illusions.
/// Live Dota 7.42a Run 1: `silencer_int_gained_from_illu = 0`.
#[test]
fn silencer_glaives_of_wisdom_does_not_steal_int_from_illusion() {
    let (mut s, [silencer, axe]) = TestServer::arena([
        Seat::rad(HeroId::SILENCER)
            .at(RIVER)
            .level(15)
            .max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15)
            .item(ItemId::MANTA),
    ])
    .preset(RulePreset::SoloMid)
    .seed(13)
    .build();

    let ills = s.spawn_manta_illusions(axe);
    let int_before = s.view(silencer).attributes.intelligence;
    let glaives = s.view(silencer).ability_slot(AbilityId::GLAIVES_OF_WISDOM);
    s.hero(silencer).order(Order::ToggleAuto { slot: glaives });
    s.hero(silencer).attack(ills[0]).until_hit_on(ills[0]);

    assert_eq!(
        s.view(silencer).attributes.intelligence,
        int_before,
        "Dota 7.42a: Glaives of Wisdom must NOT steal INT from enemy illusions"
    );
}

/// H3-089 (M4): `shredder_reactive_armor` grants creep stacks (1), not hero stacks (4), from
/// enemy illusion attacks.
#[test]
fn shredder_reactive_armor_does_not_grant_hero_stacks_from_illusion() {
    let (mut s, [timber, axe]) = TestServer::arena([
        Seat::rad(HeroId::SHREDDER)
            .at(RIVER)
            .level(15)
            .max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(150, 0))
            .level(15)
            .item(ItemId::MANTA),
    ])
    .preset(RulePreset::SoloMid)
    .seed(14)
    .build();

    let ills = s.spawn_manta_illusions(axe);
    // Move real Axe away so only his illusion attacks Timbersaw.
    s.hero(axe).at(RIVER + Vec2::from_ints(1200, 0)).stop();

    s.unit(ills[0]).attack(timber).until_hit_on(timber);
    let first_stacks = s
        .view(timber)
        .effect_from(Inflictor::Ability(AbilityId::REACTIVE_ARMOR))
        .and_then(|e| e.stacks)
        .expect("precondition: illusion attack must trigger Reactive Armor");
    assert_eq!(
        first_stacks, 1,
        "Dota 7.42a: Enemy illusion attack must grant 1 creep stack of Reactive Armor, not 4 hero stacks (got {first_stacks})"
    );
}

/// I7-B26 (M4): `item_vile_phial` Toxic Tincture stacks must be applied by illusions (patch 7.42).
/// Live Dota 7.42a Run 1: `vile_phial_illu_mods_on_target` contains `modifier_item_vile_phial_counter`.
#[test]
fn vile_phial_illusions_apply_toxic_tincture() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::MANTA)
            .neutral(3, "item_vile_phial", None),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(150, 0))
            .level(26)
            .item(ItemId::HEART),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();

    let illus = s.spawn_manta_illusions(sven);
    // Move real Sven far away so ONLY his Manta illusions attack Axe.
    s.hero(sven).at(RIVER + Vec2::from_ints(-1500, 0)).stop();
    for &illu in &illus {
        s.unit(illu).attack(axe);
    }
    let vp_id = item("item_vile_phial");
    s.wait_until(secs(4.0), "Vile Phial illusions apply Toxic Tincture", |s| {
        s.view(axe).has_effect_from(Inflictor::Item(vp_id))
    });
    assert!(
        s.view(axe).hp < s.view(axe).max_hp,
        "precondition: illusions must have landed attacks on Axe"
    );
}

/// H3-252 (M5): `viper_viper_strike` must be reflected by Lotus Orb (`Echo Shell`).
/// Live Dota 7.42a Run 1: `viper_reflected_by_lotus = true`.
#[test]
fn viper_strike_is_reflected_by_lotus_orb() {
    let (mut s, [viper, axe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .at(RIVER)
            .level(15)
            .max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15)
            .item(ItemId::LOTUS_ORB),
    ])
    .preset(RulePreset::SoloMid)
    .seed(15)
    .build();

    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.hero(viper)
        .cast_on(AbilityId::VIPER_STRIKE, axe)
        .until_effect(viper, EffectId::VIPER_STRIKE_SLOW);
}

/// H3-138 (M5): `sniper_assassinate` must be reflected by Lotus Orb (`Echo Shell`).
/// Live Dota 7.42a Run 2: `sniper_lotus_reflected_dmg = 253`.
#[test]
fn sniper_assassinate_is_reflected_by_lotus_orb() {
    let (mut s, [sniper, axe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .at(RIVER)
            .level(15)
            .max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(400, 0))
            .level(19)
            .item(ItemId::LOTUS_ORB),
    ])
    .preset(RulePreset::SoloMid)
    .seed(16)
    .passive()
    .build();

    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    let sniper_hp_before = s.view(sniper).hp;
    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, axe)
        .until_damage_on(sniper);

    assert!(
        s.view(axe).hp < s.view(axe).max_hp,
        "precondition: Assassinate must have hit Axe"
    );
    assert!(
        s.view(sniper).hp < sniper_hp_before,
        "Dota 7.42a: Assassinate must be reflected onto Sniper by Lotus Orb"
    );
}

/// I6-B18 & I6-B19 (M6): `item_silver_edge` windwalk attack grants True Strike (hits 100%
/// evasion Windrun) and caps target's movement speed at `200` (`max_movement_speed = 200`).
#[test]
fn silver_edge_windwalk_grants_true_strike_and_200_ms_cap() {
    let (mut s, [sven, wr]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .item(ItemId::SILVER_EDGE),
        Seat::dire(HeroId::WINDRUNNER)
            .at(RIVER + Vec2::from_ints(120, 0))
            .level(15)
            .max_abilities()
            .item(ItemId::TRAVEL_BOOTS),
    ])
    .preset(RulePreset::SoloMid)
    .seed(17)
    .build();

    s.hero(wr).cast(AbilityId::WINDRUN).until_cast();
    s.hero(sven).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_status(sven, StatusFlags::INVISIBLE);
    assert_eq!(s.view(wr).evasion, Fixed::ONE, "precondition: 100% evasion");
    assert!(
        s.view(wr).move_speed > Fixed::from_int(350),
        "precondition: Windrunner must have high MS"
    );

    let hp_before = s.view(wr).hp;
    s.hero(sven).attack(wr).until_hit_on(wr);
    assert!(
        s.view(wr).hp < hp_before,
        "Dota 7.42a: Silver Edge windwalk attack must have True Strike and hit through 100% Windrun evasion"
    );
    assert_eq!(
        s.view(wr).move_speed,
        Fixed::from_int(200),
        "Dota 7.42a: Silver Edge debuff must cap target move speed to 200"
    );
}

/// I6-B3 (M6): `item_revenants_brooch` Phantom Critical counts as a critical strike and MUST NOT
/// stack with hero crits (e.g. Wraith King's guaranteed `skeleton_king_mortal_strike`) on the
/// same attack.
#[test]
fn revenants_brooch_phantom_crit_does_not_stack_with_hero_crit() {
    let (mut s, [wk, axe]) = TestServer::arena([
        Seat::rad(HeroId::WRAITH_KING)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .neutral(3, "item_revenants_brooch", None),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(120, 0))
            .level(26)
            .items([ItemId::HEART; 2]),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();

    // Repeatedly refresh Mortal Strike (guaranteed 100% crit on next attack) and verify
    // Revenant's Brooch never procs on the SAME swing as Mortal Strike.
    for swing in 0..25 {
        s.hero(wk).refresh_hero(true, true);
        s.hero(axe).refresh_hero(false, true);
        let res = s.hero(wk).attack(axe).until_hit_on(axe);
        let phys_crit = res
            .events()
            .damaged(axe)
            .kind(DamageKind::Physical)
            .critical()
            .any();
        let phantom_proc = res
            .events()
            .damaged(axe)
            .kind(DamageKind::Magical)
            .by_item(ItemId::REVENANTS_BROOCH)
            .any();
        assert!(
            !(phys_crit && phantom_proc),
            "Dota 7.42a: Revenant's Brooch Phantom Crit must NOT stack with Mortal Strike hero crit (swing {swing})"
        );
    }
}

/// H3-233 (M6): `ursa_fury_swipes` bonus damage is proc physical damage and MUST NOT be
/// multiplied by critical strikes. Live Dota 7.42a Run 2: `ursa_20_swipes_delta = 426 = 1.0x`
/// on a Daedalus crit (NOT `2.25x`).
#[test]
#[allow(clippy::float_arithmetic)]
fn ursa_fury_swipes_bonus_damage_is_not_multiplied_by_crit() {
    let (mut s, [ursa, axe]) = TestServer::arena([
        Seat::rad(HeroId::URSA)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .items([ItemId::DAEDALUS; 4])
            .item("item_moon_shard"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(120, 0))
            .level(26)
            .items([ItemId::HEART; 6])
            .refresh(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(19)
    .build();

    let armor = f64::from(s.view(axe).armor.raw) / f64::from(Fixed::ONE.raw);
    let mut crit_hits: Vec<i32> = Vec::new();
    let mut non_crit_hits: Vec<i32> = Vec::new();
    s.hero(ursa).attack(axe);

    let deadline = s.game_time() + secs(25.0);
    while crit_hits.len() < 10 && s.game_time() < deadline {
        let log = s.measure(ursa, |s| s.advance(secs(0.5)));
        let phys = log.damaged(axe).kind(DamageKind::Physical).positive();
        let crits = phys.critical().amounts();
        let all = phys.amounts();
        let non_crits = all.len().saturating_sub(crits.len());
        crit_hits.extend(crits);
        non_crit_hits.extend(std::iter::repeat_n(1, non_crits));
        // Keep Axe topped up without dispelling Fury Swipes so Ursa gets 10 full crits.
        if s.view(axe).hp < s.view(axe).max_hp / 2 {
            s.hero(axe).set_pools(100, 100);
        }
    }
    assert!(
        crit_hits.len() >= 6,
        "precondition: Ursa must land >= 6 crits while stacking Fury Swipes (got {})",
        crit_hits.len()
    );
    let armor_mult = 1.0 - (0.06 * armor) / (1.0 + 0.06 * armor.abs());
    let total_attacks = (crit_hits.len() + non_crit_hits.len()) as f64;
    let max_expected_delta = (total_attacks * 42.0 * armor_mult * 1.15) as i32;
    let actual_delta = *crit_hits.last().unwrap() - crit_hits[0];
    assert!(
        actual_delta <= max_expected_delta,
        "Dota 7.42a: Fury Swipes bonus must NOT be multiplied by Daedalus crit (actual={actual_delta}, max={max_expected_delta}, crits={crit_hits:?})"
    );
}

/// H3-266 (M6): `void_spirit_astral_step` instant attacks MUST NOT cleave.
/// Live Dota 7.42a Run 2: `vs_primary_dmg = 517, vs_secondary_cleave = 0`.
#[test]
fn void_spirit_astral_step_instant_attacks_do_not_cleave() {
    let (mut s, [vs, axe1, axe2]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::BATTLE_FURY),
        // Primary Axe on Astral Step path; secondary Axe behind landing inside Battle Fury cone.
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(26),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(500, 0))
            .level(26),
    ])
    .preset(RulePreset::SoloMid)
    .seed(20)
    .build();

    let sec_hp_before = s.view(axe2).hp;
    s.hero(vs)
        .cast_on(AbilityId::ASTRAL_STEP, RIVER + Vec2::from_ints(220, 0))
        .until_damage_on(axe1);
    assert!(
        s.view(axe1).hp < s.view(axe1).max_hp,
        "precondition: Astral Step must hit primary Axe"
    );
    assert_eq!(
        s.view(axe2).hp,
        sec_hp_before,
        "Dota 7.42a: Astral Step instant attacks must NOT cleave onto secondary enemy"
    );
}

/// H3-014 (M6): `pugna_nether_ward` deals zap damage BEFORE the enemy spell takes effect; if the
/// zap kills the caster, the spell does not fire.
#[test]
fn pugna_nether_ward_kills_caster_before_spell_effect_fires() {
    let (mut s, [pugna, sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .at(RIVER)
            .level(19)
            .max_abilities(),
        Seat::rad(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(500, 0))
            .level(19),
        Seat::dire(HeroId::LINA)
            .at(RIVER + Vec2::from_ints(950, 0))
            .level(19)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(21)
    .passive()
    .build();

    s.hero(pugna)
        .cast_on(AbilityId::NETHER_WARD, RIVER + Vec2::from_ints(200, 0))
        .until_cast();
    // Drop Lina to 5% HP (~70 HP): guaranteed fatal to lvl 4 Nether Ward zap on Laguna Blade.
    s.hero(lina).set_pools(5, 100);
    let ally_hp_before = s.view(sven).hp;

    let log = s.measure(pugna, |s| {
        s.hero(lina)
            .cast_on(AbilityId::LAGUNA_BLADE, sven)
            .until_death_of(lina);
        s.advance(secs(0.5));
    });
    log.damaged(lina)
        .by_ability(AbilityId::NETHER_WARD)
        .positive()
        .assert_any();
    assert!(!s.is_alive(lina), "precondition: Nether Ward zap must kill Lina");
    assert_eq!(
        s.view(sven).hp,
        ally_hp_before,
        "Dota 7.42a: Lethal Nether Ward zap must prevent Laguna Blade from damaging ally"
    );
}

/// I7-B23 (M6): Damage Block (Vanguard / Crimson Guard) MUST NOT block attacks from `UnitKind::Ward`
/// (e.g. Venomancer Plague Ward). Live Dota 7.42a Run 2: `plague_ward_dmg_through_crimson = 42`.
#[test]
fn crimson_guard_damage_block_does_not_block_plague_ward_attacks() {
    let (mut s, [cg_axe, plain_axe, veno]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(19)
            .item("item_crimson_guard"),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(0, 220))
            .level(19),
        Seat::dire(HeroId::VENOMANCER)
            .at(RIVER + Vec2::from_ints(400, 0))
            .level(19)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(22)
    .passive()
    .build();

    let ward_spot = RIVER + Vec2::from_ints(200, 110);
    s.hero(veno)
        .face_toward(ward_spot)
        .cast_on(AbilityId::PLAGUE_WARD, ward_spot)
        .until_cast();
    let ward = s.wait_spawn(veno, "Plague Ward", |u| {
        u.team == Team::Dire && u.kind == UnitKind::WardCombat
    });
    // Move Venomancer away so only the Plague Ward attacks the two Axes.
    s.hero(veno).at(RIVER + Vec2::from_ints(1500, 0)).stop();

    // 1) Measure single Plague Ward hit on plain Axe (no Damage Block).
    let plain_hit = s
        .measure(plain_axe, |s| {
            s.unit(ward).attack(plain_axe).until_hit_on(plain_axe);
        })
        .damaged(plain_axe)
        .kind(DamageKind::Physical)
        .positive()
        .amounts()[0];
    assert!(
        plain_hit >= 10,
        "precondition: Plague Ward must deal unblocked physical damage to plain Axe (got {plain_hit})"
    );

    // 2) Activate Crimson Guard on Axe and have the same Plague Ward hit him.
    s.hero(cg_axe).use_item("item_crimson_guard").until_cast();
    let cg_hit = s
        .measure(cg_axe, |s| {
            s.unit(ward).attack(cg_axe).until_hit_on(cg_axe);
        })
        .damaged(cg_axe)
        .kind(DamageKind::Physical)
        .positive()
        .amounts()[0];
    // Crimson Guard gives +8 armor (~7-8% mitigation), while Damage Block would absorb 75+ (to 0).
    assert!(
        cg_hit * 2 >= plain_hit,
        "Dota 7.42a: Crimson Guard Damage Block must NOT block Plague Ward attacks (plain={plain_hit}, cg={cg_hit})"
    );
}

/// I6-B30 (M6): `item_specialists_array` Crackshot MUST NOT trigger while Gyrocopter's
/// `gyrocopter_flak_cannon` is active. Live Dota 7.42a Run 1: `spec_array_cd_during_flak = 0`.
#[test]
fn specialists_array_does_not_proc_during_flak_cannon() {
    let (mut s, [gyro, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::SPECIALISTS_ARRAY)
            .item("item_moon_shard")
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(26)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(250, 120))
            .level(26)
            .item(ItemId::HEART),
    ])
    .preset(RulePreset::SoloMid)
    .seed(220)
    .build();

    // Fire 2 full Flak Cannon volleys (10+ attacks) strictly while Flak Cannon is active.
    let mark = s.checkpoint();
    for volley in 0..2 {
        if volley == 1 {
            s.hero(gyro).use_item("item_refresher").until_cast();
        }
        s.hero(gyro).cast(AbilityId::FLAK_CANNON).until_cast();
        let vm = s.checkpoint();
        s.hero(gyro).attack(axe);
        s.wait_until(secs(5.0), "5 Flak Cannon attacks land on Axe", |s| {
            s.events_for(gyro)
                .since(vm)
                .damaged(axe)
                .kind(DamageKind::Physical)
                .positive()
                .count()
                >= 5
        });
        s.hero(gyro).stop();
        s.advance(secs(0.35));
    }

    let log = s.events_for(gyro).since(mark);
    let axe_hits = log.damaged(axe).kind(DamageKind::Physical).positive().count();
    let sven_hits = log
        .damaged(sven)
        .kind(DamageKind::Physical)
        .positive()
        .count();
    assert!(
        axe_hits >= 10,
        "precondition: Gyrocopter must land >= 10 Flak Cannon attacks on Axe (got {axe_hits})"
    );
    assert!(
        sven_hits <= axe_hits,
        "Dota 7.42a: Specialist's Array Crackshot must NOT fire extra split projectiles during Flak Cannon (axe={axe_hits}, sven={sven_hits})"
    );
}

/// I7-B01 (M7): `item_starforge` Celestial Flare triggers after Hex and Cyclone end (not only Stun).
#[test]
fn starforge_celestial_flare_triggers_when_hex_ends() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .item(ItemId::STARFORGE)
            .item("item_sheepstick"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(23)
    .passive()
    .build();

    s.hero(lion).use_item_on("item_sheepstick", axe).until_cast();
    s.wait_status(axe, StatusFlags::HEXED);
    s.wait_status_end(axe, StatusFlags::HEXED);
    s.expect_effect(axe, EffectId::STARFORGE_FROSTFIRE_BURN);
}

/// H3-235 (M7): `ursa_enrage` with Aghanim's Scepter must be castable while Taunted (e.g. Axe
/// Berserker's Call).
#[test]
fn ursa_scepter_enrage_is_castable_while_taunted() {
    let (mut s, [ursa, axe]) = TestServer::arena([
        Seat::rad(HeroId::URSA)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(120, 0))
            .level(19)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(24)
    .build();

    s.hero(axe).cast(AbilityId::BERSERKERS_CALL).until_cast();
    let _ = s.hero(ursa).try_cast(AbilityId::URSA_ENRAGE);
    assert!(
        s.view(ursa)
            .has_effect_from(Inflictor::Ability(AbilityId::URSA_ENRAGE)),
        "Dota 7.42a: Scepter Ursa must be able to cast Enrage while taunted by Berserker's Call"
    );
}

/// H3-185 (M7): `tidehunter_dead_in_the_water` (Shard) leashes the target, blocking Blink.
#[test]
fn tidehunter_dead_in_the_water_leashes_target_and_blocks_blink() {
    let (mut s, [tide, am]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .shard(),
        Seat::dire(HeroId::ANTIMAGE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(25)
    .passive()
    .build();

    s.hero(tide)
        .cast_on(AbilityId::DEAD_IN_THE_WATER, am)
        .until_cast();
    s.wait_until(secs(2.0), "Dead in the Water anchor attaches to AM", |s| {
        s.view(am)
            .has_effect_from(Inflictor::Ability(AbilityId::DEAD_IN_THE_WATER))
    });
    let am_pos_before = s.view(am).pos;
    let _ = s
        .hero(am)
        .try_cast_on(AbilityId::ANTIMAGE_BLINK, am_pos_before + Vec2::from_ints(800, 0));
    s.advance(secs(0.6));
    assert_eq!(
        (s.view(am).pos.x - am_pos_before.x).to_int().abs(),
        0,
        "Dota 7.42a: Dead in the Water must leash Anti-Mage and prevent Blink"
    );
}

/// H3-258 (M7): Break on Visage disables gaining new Gravekeeper's Cloak layers, NOT damage
/// reduction from existing layers.
#[test]
fn visage_break_preserves_damage_reduction_of_existing_cloak_layers() {
    let (mut s, [visage, sd]) = TestServer::arena([
        Seat::rad(HeroId::VISAGE)
            .at(RIVER)
            .level(19)
            .max_abilities(),
        Seat::dire(HeroId::SHADOW_DEMON)
            .at(RIVER + Vec2::from_ints(500, 0))
            .level(19)
            .max_abilities()
            .scepter(), // Scepter Demonic Purge applies Break without upfront damage
    ])
    .preset(RulePreset::SoloMid)
    .seed(26)
    .passive()
    .build();

    // Wait for all 4 Gravekeeper's Cloak layers to stack.
    s.advance(secs(4.0));
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, visage)
        .until_cast();
    assert!(
        s.view(visage)
            .has_effect_from(Inflictor::Ability(AbilityId::DEMONIC_PURGE)),
        "precondition: Visage must be Broken by Scepter Demonic Purge"
    );

    let hp_before = s.view(visage).hp;
    s.deal_damage(visage, visage, 200, DamageKind::Pure);
    let dmg_taken = hp_before - s.view(visage).hp;
    // Level 4 Cloak: 4 layers x 20% = 80% DR -> 200 Pure leaves 40.
    assert_eq!(
        dmg_taken, 40,
        "Dota 7.42a: Break must NOT disable existing Gravekeeper's Cloak layers (took {dmg_taken} of 200 Pure)"
    );
}

/// I6-B22 (M8): `item_skadi` reduces attack speed by a percentage (`-25%`), not a flat `-25`.
#[test]
fn eye_of_skadi_reduces_attack_speed_by_percentage_not_flat_25() {
    let (mut s, [sniper, axe]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::SKADI),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(19)
            .items(["item_moon_shard"; 2]),
    ])
    .preset(RulePreset::SoloMid)
    .seed(27)
    .build();

    let as_before = s.view(axe).attack_speed;
    assert!(as_before >= 350, "precondition: Axe high AS (got {as_before})");
    s.hero(sniper).attack(axe).until_hit_on(axe);
    assert_eq!(
        s.view(axe).attack_speed,
        as_before * 75 / 100,
        "Dota 7.42a: Eye of Skadi must reduce attack speed by 25% of the total, not a flat 25"
    );
}

/// H3-197 (M8): `tiny_grow` applies a 0.65 multiplier to attack speed.
#[test]
fn tiny_grow_reduces_attack_speed_by_percentage_not_flat_35() {
    let (mut s, [tiny, _axe]) = TestServer::arena([
        Seat::rad(HeroId::TINY)
            .at(RIVER)
            .level(19)
            .items(["item_moon_shard"; 2]),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(7),
    ])
    .preset(RulePreset::SoloMid)
    .seed(28)
    .build();

    // Tiny has 85 base attack speed and zero natural Agility. Two Moon Shards add 280.
    let attack_speed = 85 + 2 * 140;
    assert_eq!(s.view(tiny).attack_speed, attack_speed);
    // Learn just Grow to keep Attribute Bonus from changing the Agility input.
    s.hero(tiny).learn(AbilityId::TINY_GROW, 3);
    assert_eq!(s.view(tiny).ability_level(AbilityId::TINY_GROW), Some(3));
    assert_eq!(
        s.view(tiny).attack_speed,
        attack_speed * 65 / 100,
        "the view truncates the exact 237.25 attack speed"
    );
}

/// H3-017 (M8): Allied `pugna_decrepify` amplifies BOTH incoming and OUTGOING heals (+25% at lvl 4).
#[test]
fn pugna_decrepify_amplifies_ally_outgoing_heal() {
    let (mut s, [pugna, lion, axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .at(RIVER)
            .level(15)
            .max_abilities(),
        Seat::rad(HeroId::LION)
            .at(RIVER + Vec2::from_ints(150, 0))
            .level(15)
            .max_abilities()
            .item("item_mekansm"),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15)
            .pools(20, 100),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(29)
    .build();

    s.hero(pugna)
        .cast_on(AbilityId::DECREPIFY, lion)
        .until_cast();
    let healed = s
        .measure(axe, |s| {
            s.hero(lion).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(axe)
        .by(item("item_mekansm"))
        .amounts();
    // Decrepify adds 25% outgoing healing to Mekansm's 250. Heals report by truncation.
    assert_eq!(healed, [312]);
}

/// I6-B1 (M9): `item_refresher` cooldown pauses while in backpack (`CooldownPausedOutOfInventory=1`)
/// and `item_refresher_shard` shares that paused remaining cooldown.
#[test]
fn refresher_orb_cooldown_pauses_in_backpack_for_shared_refresher_shard() {
    let (mut s, [lion, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(19),
    ])
    .preset(RulePreset::SoloMid)
    .seed(30)
    .build();

    s.hero(lion).use_item("item_refresher").until_cast();
    let cd_after_cast = s.view(lion).item_cooldown("item_refresher");
    assert!(
        cd_after_cast > secs(100.0),
        "precondition: Refresher on 180s CD"
    );

    // Move Refresher Orb into backpack slot 0 (ItemSlot(6)) and wait 10 seconds.
    s.hero(lion).backpack("item_refresher", 0);
    s.advance(secs(10.0));

    // Give Refresher Shard -> its shared CD must match the PAUSED Orb CD, not 10s lower!
    s.hero(lion).item(ItemId::REFRESHER_SHARD);
    let shard_cd = s.view(lion).item_cooldown(ItemId::REFRESHER_SHARD);
    let orb_cd = s.view(lion).item_cooldown("item_refresher");
    assert!(
        orb_cd >= cd_after_cast.saturating_sub(secs(0.15))
            && orb_cd >= shard_cd
            && orb_cd - shard_cd <= secs(0.15),
        "Dota 7.42a: Refresher Shard must share the paused Refresher Orb CD (after_cast={cd_after_cast:?}, orb={orb_cd:?}, shard={shard_cd:?})"
    );
}

/// I6-B8 (M9): `AbilitySharedCooldown` (`atos`) must synchronize cooldown between `item_rod_of_atos`
/// and `item_gungir` (Gleipnir) even when Gleipnir is obtained/pulled after Atos is cast.
#[test]
fn rod_of_atos_shares_cooldown_with_newly_acquired_gleipnir() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .item("item_rod_of_atos"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(31)
    .build();

    s.hero(lion).use_item_on("item_rod_of_atos", axe).until_cast();
    assert!(
        s.view(lion).item_cooldown("item_rod_of_atos") > secs(10.0),
        "precondition: Atos on cooldown"
    );

    s.hero(lion).item("item_gungir");
    assert_eq!(
        s.view(lion).item_cooldown("item_gungir"),
        s.view(lion).item_cooldown("item_rod_of_atos"),
        "Dota 7.42a: Gleipnir shares AbilitySharedCooldown 'atos' with Rod of Atos"
    );
}

/// I6-B31 (M9): Passive Linken's block puts ALL Linken's Spheres carried by the hero on cooldown.
#[test]
fn linkens_sphere_passive_block_puts_second_sphere_on_cooldown() {
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(15)
            .items([ItemId::LINKENS_SPHERE; 2]),
        Seat::dire(HeroId::LION)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(32)
    .build();

    s.hero(lion).cast_on(AbilityId::HEX, axe).until_cast();
    let s0_cd = s.view(axe).item_in(ItemSlot(0)).expect("sphere 0").cooldown_left;
    let s1_cd = s.view(axe).item_in(ItemSlot(1)).expect("sphere 1").cooldown_left;
    assert!(s0_cd > 0, "precondition: first Linken's Sphere blocked Hex");
    assert!(
        s1_cd > 0,
        "Dota 7.42a: Passive Linken's block must put BOTH Linken's Spheres on cooldown (s0={s0_cd}, s1={s1_cd})"
    );
}

/// I7-B12 (M9): cancelling an `item_tpscroll` channel does NOT refund the scroll.
#[test]
fn tp_scroll_is_spent_when_a_cancelled_channel_ends() {
    let (mut s, [axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(11)
            .items([ItemId::TOWN_PORTAL_SCROLL; 2])
            .refresh(),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(33)
    .build();

    let charges_before = s.view(axe).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    assert!(charges_before >= 2, "precondition: >=2 TP scrolls");

    let tower = s.require_unit(axe, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Tower
    });
    let tower_pos = s.unit_view(tower).pos;
    s.hero(axe)
        .face_toward(tower_pos)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, tower);
    s.wait_status(axe, StatusFlags::CHANNELLING);
    s.hero(axe).stop();
    s.wait_status_end(axe, StatusFlags::CHANNELLING);

    let charges_after = s.view(axe).item_charges(ItemId::TOWN_PORTAL_SCROLL);
    assert_eq!(
        charges_after,
        charges_before - 1,
        "Dota 7.42a: Cancelling a TP Scroll channel must still consume 1 scroll"
    );
}

/// H3-253 (M9): `viper_viper_strike` (lvl 1: 70 dps over 6s) must deal all 6 damage ticks, not 5.
#[test]
fn viper_strike_deals_all_six_damage_ticks_over_six_seconds() {
    let (mut s, [viper, axe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .at(RIVER)
            .level(7)
            .learn(AbilityId::VIPER_STRIKE, 1),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(21),
    ])
    .preset(RulePreset::SoloMid)
    .seed(34)
    .passive()
    .build();

    let ticks = s
        .measure(viper, |s| {
            s.hero(viper)
                .cast_on(AbilityId::VIPER_STRIKE, axe)
                .until_effect(axe, EffectId::VIPER_STRIKE_SLOW);
            s.wait_effect_end(axe, EffectId::VIPER_STRIKE_SLOW);
        })
        .damaged(axe)
        .by_ability(AbilityId::VIPER_STRIKE)
        .positive()
        .count();
    assert_eq!(
        ticks, 6,
        "Dota 7.42a: Viper Strike (6s duration, 1s interval) must emit 6 damage ticks, not 5 (got {ticks})"
    );
}

/// I6-B14 & I6-B29 (M10): `item_shadow_amulet` fade IS basic-dispellable, while `item_soul_ring`
/// buff is NOT dispellable.
#[test]
fn shadow_amulet_is_dispellable_and_soul_ring_is_undispellable() {
    let (mut s, [sven, axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .item("item_soul_ring"),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(0, 150))
            .level(15)
            .item(ItemId::SHADOW_AMULET),
        Seat::dire(HeroId::LION)
            .at(RIVER + Vec2::from_ints(550, 0))
            .level(15)
            .item("item_nullifier"),
    ])
    .preset(RulePreset::SoloMid)
    .seed(35)
    .passive()
    .build();

    s.hero(sven).use_item("item_soul_ring").until_cast();
    s.hero(axe)
        .use_item_on(ItemId::SHADOW_AMULET, sven)
        .until_effect(sven, EffectId::SHADOW_AMULET_FADE);
    let sr_id = item("item_soul_ring");
    assert!(
        s.view(sven).has_effect_from(Inflictor::Item(sr_id)),
        "precondition: Soul Ring buff active"
    );

    // Enemy casts Nullifier (continuous basic enemy dispel) on Sven.
    s.hero(lion).use_item_on("item_nullifier", sven).until_cast();
    s.wait_effect_end(sven, EffectId::SHADOW_AMULET_FADE);
    s.expect_no_effect(sven, EffectId::SHADOW_AMULET_FADE);
    assert!(
        s.view(sven).has_effect_from(Inflictor::Item(sr_id)),
        "Dota 7.42a: Basic dispel must keep Soul Ring buff"
    );
}

/// H3-049 (M10): `ringmaster_the_box` (Escape Act) has `SpellDispellableType = SPELL_DISPELLABLE_YES`.
#[test]
fn ringmaster_the_box_is_removable_by_basic_enemy_dispel() {
    let (mut s, [rm, axe, oracle]) = TestServer::arena([
        Seat::rad(HeroId::RINGMASTER)
            .at(RIVER)
            .level(15)
            .max_abilities(),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(120, 0))
            .level(15),
        Seat::dire(HeroId::ORACLE)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(36)
    .passive()
    .build();

    s.hero(rm)
        .cast_on(AbilityId::ESCAPE_ACT, axe)
        .until_effect(axe, EffectId::RINGMASTER_ESCAPE_ACT);
    // Deliver basic enemy AoE dispel via Oracle Fortune's End on adjacent Ringmaster.
    s.hero(oracle)
        .cast_on(AbilityId::FORTUNES_END, rm)
        .until_cast();
    s.hero(oracle).stop();
    s.wait_effect_end(axe, EffectId::RINGMASTER_ESCAPE_ACT);
    s.expect_no_effect(axe, EffectId::RINGMASTER_ESCAPE_ACT);
}

/// I7-B05 (M10): `item_stormcrafter` Bottled Lightning MUST NOT zap invisible enemies.
#[test]
fn stormcrafter_does_not_zap_invisible_enemy() {
    let (mut s, [axe, bh]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(15)
            .neutral(3, "item_stormcrafter", None),
        Seat::dire(HeroId::BOUNTY_HUNTER)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .with_fog()
    .seed(7)
    .build();

    s.hero(bh).cast(AbilityId::SHADOW_WALK).until_cast();
    s.wait_status(bh, StatusFlags::INVISIBLE);
    s.hero(bh).at(RIVER + Vec2::from_ints(300, 0)).stop();
    s.hero(axe).stop();
    s.expect_status(bh, StatusFlags::INVISIBLE);

    let log = s.measure(bh, |s| s.advance(secs(7.0))); // > 6s Stormcrafter interval
    log.damaged(bh)
        .by_item("item_stormcrafter")
        .assert_none();
}

/// I6-B4 & I6-B5 (M11): `item_riftshadow_prism` spawns a FULL-HP **strong illusion** that
/// survives instant-kill Hex.
#[test]
fn riftshadow_prism_spawns_full_hp_strong_illusion_surviving_hex() {
    let (mut s, [sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .neutral(4, "item_riftshadow_prism", None)
            .pools(50, 100),
        Seat::dire(HeroId::LION)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .passive()
    .build();

    s.hero(sven).use_neutral().until_cast();
    let illu = s.wait_spawn(sven, "Riftshadow Prism illusion", |u| {
        u.team == Team::Radiant && u.is_illusion
    });
    assert_eq!(
        s.unit_view(illu).hp,
        s.unit_view(illu).max_hp,
        "Dota 7.42a: Riftshadow Prism must spawn a FULL-HP illusion"
    );

    let illu_pos = s.unit_view(illu).pos;
    let illu_from_dire = s.require_unit(lion, |u| {
        u.team == Team::Radiant && u.kind == UnitKind::Hero && u.pos == illu_pos
    });
    s.hero(lion)
        .cast_on(AbilityId::HEX, illu_from_dire)
        .until_cast();
    assert!(
        s.try_unit_view(illu).is_some_and(|u| u.hp > 0),
        "Dota 7.42a: Riftshadow Prism creates a Strong Illusion that must survive Hex"
    );
}

/// I6-B9 (M11): `item_royale_with_cheese` (Block of Cheese) grants a `500` all-damage barrier
/// for 5 minutes.
#[test]
fn royale_with_cheese_grants_500_damage_barrier() {
    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .item(ItemId::ROYALE_WITH_CHEESE),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(37)
    .build();

    s.hero(sven).use_item(ItemId::ROYALE_WITH_CHEESE).until_cast();
    let hp_before = s.view(sven).hp;
    s.deal_damage(sven, sven, 300, DamageKind::Pure);
    assert_eq!(
        s.view(sven).hp,
        hp_before,
        "Dota 7.42a: Block of Cheese 500 Savory Shield must absorb 300 Pure damage completely"
    );
}

/// I6-B10 & I6-B11 (M11): `item_seeds_of_serenity` Verdurous Dale grants an HP-regen aura of
/// `3 + 25%` of caster HP/s (reflected in `hp_regen`).
#[test]
fn seeds_of_serenity_grants_25pct_caster_hp_regen_aura() {
    let (mut s, [axe, lion, _sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(RIVER)
            .level(19)
            .items([ItemId::HEART; 2])
            .neutral(1, "item_seeds_of_serenity", None),
        Seat::rad(HeroId::LION)
            .at(RIVER + Vec2::from_ints(120, 0))
            .level(2),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();

    let caster_regen = s.view(axe).hp_regen;
    assert!(
        caster_regen >= Fixed::from_int(50),
        "precondition: caster with 2x Heart must have >=50 HP/s regen (got {caster_regen})"
    );
    let ally_regen_before = s.view(lion).hp_regen;
    let ally_pos = s.view(lion).pos;
    s.hero(axe).use_neutral_on(ally_pos).until_cast();
    s.wait_until(secs(1.0), "Seeds of Serenity regen aura applies to ally", |s| {
        s.view(lion).hp_regen > ally_regen_before
    });
    let ally_regen_delta = s.view(lion).hp_regen - ally_regen_before;
    assert!(
        ally_regen_delta >= Fixed::from_int(14),
        "Dota 7.42a: Seeds of Serenity must grant 3 + 25% of caster HP/s ({caster_regen}) as HP regen aura (delta={ally_regen_delta})"
    );
}

/// I7-B04 (M11): `item_stonefeather_satchel` (Pound of Feathers / Rocks) scales self-cast
/// Force Staff forced-movement distance by ±30% (`780u` vs `420u` vs base `600u`).
#[test]
#[allow(clippy::float_arithmetic)]
fn stonefeather_satchel_scales_self_force_staff_distance() {
    let (mut s, [lion, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(15)
            .item(ItemId::FORCE_STAFF)
            .neutral(1, "item_stonefeather_satchel", None),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();

    let p0 = s.view(lion).pos;
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, lion)
        .until_cast();
    s.wait_forced_move_end(lion);
    let dist_mode_1 = dist(s.view(lion).pos, p0);

    // Reset position, toggle Stonefeather Satchel to the other mode, and Force Staff self again.
    s.hero(lion).at(RIVER).refresh_hero(true, true);
    s.hero(lion).use_neutral().until_cast();
    let p1 = s.view(lion).pos;
    s.hero(lion)
        .use_item_on(ItemId::FORCE_STAFF, lion)
        .until_cast();
    s.wait_forced_move_end(lion);
    let dist_mode_2 = dist(s.view(lion).pos, p1);

    // Force Staff pushes 600; Feathers +30%, Rocks -30%.
    assert!(
        (dist_mode_1 - 780.0).abs() < 1e-3,
        "Stonefeather Feathers Force Staff distance: got {dist_mode_1}, expected 780.0"
    );
    assert!(
        (dist_mode_2 - 420.0).abs() < 1e-3,
        "Stonefeather Rocks Force Staff distance: got {dist_mode_2}, expected 420.0"
    );
}

/// H3-007 (M12): `pudge_dismember` Aghanim's Shard ally-swallow was removed in patch 7.38.
#[test]
fn pudge_shard_dismember_cannot_swallow_allied_hero() {
    let (mut s, [pudge, axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .shard(),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(120, 0))
            .level(15),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(38)
    .build();

    let _ = s.hero(pudge).try_cast_on(AbilityId::DISMEMBER, axe);
    s.advance(secs(0.5));
    s.expect_no_effect(axe, EffectId::PUDGE_SWALLOW_HIDE);
}

/// H3-016 (M12): `pugna_life_drain` has `health_to_mana_rate = 0` in 7.42a: draining a full-HP
/// low-mana ally neither restores ally mana nor deals self-damage to Pugna.
#[test]
fn pugna_life_drain_on_full_hp_ally_does_not_restore_mana_or_self_damage() {
    let (mut s, [pugna, axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .at(RIVER)
            .level(19)
            .max_abilities(),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(200, 0))
            .level(19)
            .pools(100, 0),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(39)
    .build();

    let pugna_hp_before = s.view(pugna).hp;
    let ally_mana_before = s.view(axe).mana;
    s.hero(pugna)
        .cast_on(AbilityId::LIFE_DRAIN, axe)
        .until_cast();
    s.advance(secs(1.5));

    let self_dmg = pugna_hp_before - s.view(pugna).hp;
    let mana_gained = s.view(axe).mana - ally_mana_before;
    assert!(
        self_dmg <= 0 && mana_gained <= 15,
        "Dota 7.42a: Life Drain (health_to_mana_rate=0) on a full-HP ally must NOT damage Pugna or restore mana (self_dmg={self_dmg}, mana_gained={mana_gained})"
    );
}

/// H3-105 (M12): `skywrath_mage_arcane_bolt` Aghanim's Scepter no longer fires an extra bolt
/// (extra bolts moved to Aghanim's Shard in 7.36).
#[test]
fn skywrath_mage_scepter_without_shard_fires_only_one_arcane_bolt() {
    let (mut s, [sky, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::SKYWRATH_MAGE)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .scepter(), // Scepter ONLY (no Shard)
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(15),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(300, 150))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(40)
    .passive()
    .build();

    let sec_hp_before = s.view(sven).hp;
    s.hero(sky)
        .cast_on(AbilityId::ARCANE_BOLT, axe)
        .until_hit_on(axe);
    s.advance(secs(0.5));
    assert!(
        s.view(axe).hp < s.view(axe).max_hp,
        "precondition: primary Arcane Bolt must hit Axe"
    );
    assert_eq!(
        s.view(sven).hp,
        sec_hp_before,
        "Dota 7.42a: Scepter without Shard must NOT fire a second Arcane Bolt"
    );
}

/// H3-137 (M12): Killing an enemy hero with Level 1 `sniper_assassinate` resets its cooldown to 0.
#[test]
fn sniper_level_1_assassinate_kill_resets_cooldown_to_zero() {
    let (mut s, [sniper, lion]) = TestServer::arena([
        Seat::rad(HeroId::SNIPER)
            .at(RIVER)
            .level(7)
            .learn(AbilityId::ASSASSINATE, 1),
        Seat::dire(HeroId::LION)
            .at(RIVER + Vec2::from_ints(400, 0))
            .level(2)
            .pools(1, 100),
    ])
    .preset(RulePreset::SoloMid)
    .seed(41)
    .passive()
    .build();

    s.hero(sniper)
        .cast_on(AbilityId::ASSASSINATE, lion)
        .until_death_of(lion);
    assert!(!s.is_alive(lion), "precondition: Assassinate must kill Lion");
    assert_eq!(
        s.view(sniper)
            .ability_cooldown_remaining(AbilityId::ASSASSINATE),
        Duration::ZERO,
        "Dota 7.42a: Killing a hero with Level 1 Assassinate must reset cooldown to 0"
    );
}

/// I7-B30 (M12): Multiple copies of `item_voodoo_mask` stack Spell Lifesteal additively in 7.42.
#[test]
fn two_voodoo_masks_stack_spell_lifesteal_additively() {
    let (mut s, [lina1, lina2, axe1, axe2]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item(ItemId::VOODOO_MASK)
            .pools(20, 100),
        Seat::rad(HeroId::LINA)
            .at(RIVER + Vec2::from_ints(0, 500))
            .level(19)
            .max_abilities()
            .items([ItemId::VOODOO_MASK; 2])
            .pools(20, 100),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(26)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 500))
            .level(26)
            .item(ItemId::HEART),
    ])
    .preset(RulePreset::SoloMid)
    .seed(42)
    .passive()
    .build();

    let l0_b = s.view(lina1).hp;
    let l1_b = s.view(lina2).hp;
    s.hero(lina1).cast_on(AbilityId::LAGUNA_BLADE, axe1);
    s.hero(lina2)
        .cast_on(AbilityId::LAGUNA_BLADE, axe2)
        .until_hit_on(axe2);
    let heal_1 = s.view(lina1).hp - l0_b;
    let heal_2 = s.view(lina2).hp - l1_b;
    assert!(
        heal_1 > 50,
        "precondition: 1x Voodoo Mask must spell lifesteal from Laguna Blade (got {heal_1})"
    );
    assert!(
        heal_2 >= heal_1 + 50,
        "Dota 7.42a: Two Voodoo Masks must stack additively (30% vs 15%; heal_1={heal_1}, heal_2={heal_2})"
    );
}

/// I7-B18 (M12): `item_urn_of_shadows` grants charges to ALL allied Urn holders simultaneously
/// alongside 1 Spirit Vessel holder (patch 7.40).
#[test]
fn urn_of_shadows_and_spirit_vessel_both_gain_charges_on_same_kill() {
    let (mut s, [sven, axe, lion, puck]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(11)
            .item(ItemId::URN_OF_SHADOWS),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(100, 0))
            .level(11)
            .item(ItemId::URN_OF_SHADOWS),
        Seat::rad(HeroId::LION)
            .at(RIVER + Vec2::from_ints(200, 0))
            .level(11)
            .item(ItemId::SPIRIT_VESSEL),
        Seat::dire(HeroId::PUCK)
            .at(RIVER + Vec2::from_ints(300, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(43)
    .build();

    s.hero(sven).destroy(puck);
    s.wait_death(puck);
    let u0 = s.view(sven).item_charges(ItemId::URN_OF_SHADOWS);
    let u1 = s.view(axe).item_charges(ItemId::URN_OF_SHADOWS);
    let v2 = s.view(lion).item_charges(ItemId::SPIRIT_VESSEL);
    assert!(
        u0 > 0 && u1 > 0 && v2 > 0,
        "Dota 7.42a: All allied Urns AND the nearest Spirit Vessel must gain charges (u0={u0}, u1={u1}, v2={v2})"
    );
}

/// I7-B33 (M12): Observer Ward double-click protection rejects planting a 2nd allied Observer
/// Ward within 300 units within 1.0s (patch 7.40).
#[test]
fn observer_ward_blocks_second_allied_ward_within_300_units_and_1_second() {
    let (mut s, [lion, axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(11)
            .item(ItemId::OBSERVER_WARD),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(0, 100))
            .level(11)
            .item(ItemId::OBSERVER_WARD),
        Seat::dire(HeroId::SVEN)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(44)
    .build();

    s.hero(lion)
        .use_item_on(ItemId::OBSERVER_WARD, RIVER + Vec2::from_ints(200, 0))
        .until_cast();
    let _ = s
        .hero(axe)
        .try_use_item_on(ItemId::OBSERVER_WARD, RIVER + Vec2::from_ints(250, 0));
    s.advance(secs(0.1));

    let planted = s
        .find_units(lion, |u| u.kind == UnitKind::Ward && u.team == Team::Radiant)
        .len();
    assert_eq!(
        planted, 1,
        "Dota 7.42a: Planting a 2nd allied Observer Ward 50u away within 1s must be rejected (planted={planted})"
    );
}

/// I6-B28 (Local): `item_solar_crest` passive `+25` MS uses `MOVESPEED_BONUS_CONSTANT` and
/// stacks with `item_wind_lace` (`+15` MS).
#[test]
fn solar_crest_passive_move_speed_stacks_with_wind_lace() {
    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(11)
            .item("item_solar_crest"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(45)
    .build();

    let ms_crest = s.view(sven).move_speed;
    s.hero(sven).item(ItemId::WIND_LACE);
    assert_eq!(
        s.view(sven).move_speed,
        ms_crest + Fixed::from_int(15),
        "Dota 7.42a: Solar Crest passive +25 MS must stack with Wind Lace +15 MS"
    );
}

/// I6-B31 part 1 (M9): `item_sphere` Transfer Spellblock buff duration equals effective cooldown
/// after CDR (Octarine Core 20% CDR: `14s * 0.80 = 11.2s`).
#[test]
fn linkens_sphere_transfer_duration_scales_with_octarine_cdr() {
    let (mut s, [sven, axe, _lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .items([ItemId::LINKENS_SPHERE, ItemId::OCTARINE_CORE]),
        Seat::rad(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(150, 0))
            .level(15),
        Seat::dire(HeroId::LION)
            .at(RIVER + Vec2::from_ints(1500, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(46)
    .build();

    s.hero(sven)
        .use_item_on(ItemId::LINKENS_SPHERE, axe)
        .until_effect(axe, EffectId::SPHERE_TARGET);
    let total = s
        .view(axe)
        .effect_duration(EffectId::SPHERE_TARGET)
        .or_else(|| s.view(axe).effect_remaining(EffectId::SPHERE_TARGET))
        .expect("precondition: ally received Transfer Spellblock");
    // 11.2s with Octarine Core (vs un-scaled 14.0s).
    assert!(
        total <= secs(12.0),
        "Dota 7.42a: Transfer Spellblock duration with Octarine Core must scale to ~11.2s, not 14s (got {total:?})"
    );
}

/// I6-B17 (M11): `item_shivas_guard` Arctic Blast grants `800`-radius flying vision around the
/// caster for 2.0s in Dota 7.42a, revealing enemies across terrain/high-ground.
#[test]
fn shivas_guard_arctic_blast_grants_flying_vision_up_river_bank() {
    // Low mid river (tier 0) -> high Dire bank (tier 1), 480u apart (< 800 flying vision radius,
    // blocked by uphill terrain for ground vision).
    let low_river = Vec2::from_ints(8814, 9200);
    let high_bank = Vec2::from_ints(9214, 9470);
    let (mut s, [axe, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .at(low_river)
            .level(15)
            .item("item_shivas_guard"),
        Seat::dire(HeroId::LION).at(high_bank).level(15),
    ])
    .preset(RulePreset::SoloMid)
    .with_fog()
    .seed(48)
    .build();

    assert!(
        !s.can_see(axe, lion),
        "precondition: Dire Lion up the river bank must be hidden in fog before Arctic Blast"
    );
    s.hero(axe).use_item("item_shivas_guard").until_cast();
    s.wait_until(secs(1.0), "Arctic Blast grants 800-radius flying vision", |s| {
        s.can_see(axe, lion)
    });
}
