//! Protocol-only causal E2E tests for Ursa (`npc_dota_hero_ursa`).

use crate::common::*;
use bota_core::exact_attack_speed;
use bota_proto::{DraftedKit, RulePreset, SlotId};

fn me() -> Seat {
    Seat::rad(Hero::URSA)
}

#[test]
fn earthshock_hop_root_in_place_stun_interrupt_bkb_shard_l25_charges_and_refresh() {
    let (mut s, [ursa, foe]) = duel(
        me().level(25)
            .skills(&[(Ab::EARTHSHOCK, 4), (Ab::FURY_SWIPES, 4)]),
        pudge_at(350),
    );

    // Rooted Ursa casts Earthshock in place (no hop displacement).
    s.hero(foe).control(ursa, ControlKind::Root, 2.s());
    let rooted_pos = s.view(ursa).pos;
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.advance(0.4.s());
    assert_eq!(s.view(ursa).pos, rooted_pos);
    s.wait_for_status_end(ursa, Sf::ROOTED, 2.5.s());
    s.hero(ursa).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.dispel(foe, false, false);

    // Normal Earthshock: hops ~250u forward over 0.25s, deals 190 post-MR + -40% slow (280 -> 168).
    let start_pos = s.view(ursa).pos;
    let hits = s
        .measure(ursa, |s| {
            s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
            s.advance(0.35.s());
            s.wait_effect(foe, Ef::EARTHSHOCK_SLOW);
        })
        .damaged(foe)
        .by(Ab::EARTHSHOCK)
        .amounts();
    let hopped = dist_units(start_pos, s.view(ursa).pos);
    assert!((200..=260).contains(&hopped), "hopped {hopped}u");
    assert_eq!(hits, [190]);
    assert_fixed_near(
        s.view(foe).move_speed,
        Fixed::from_int(168),
        fixed!(0.001),
        "Earthshock -40% slow",
    );

    // 7.42 BKB AoE magical damage (76) + Shard (+3 Fury Swipes stacks) + L25R (2 charges).
    s.hero(ursa)
        .at(ARENA_WEST)
        .face_toward(foe)
        .shard()
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    s.dispel(foe, false, false);
    s.activate_bkb(foe);
    let ms_bkb = s.view(foe).move_speed;
    let bkb_hits = s
        .measure(ursa, |s| {
            s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
            s.advance(0.45.s());
        })
        .damaged(foe)
        .by(Ab::EARTHSHOCK)
        .amounts();
    assert_eq!(bkb_hits, [76]);
    assert_eq!(s.view(foe).move_speed, ms_bkb);
    assert_eq!(s.view(foe).effect_stacks(Ef::FURY_SWIPES), Some(3));

    // Spend 2nd charge, then Refresher Orb restores charges to 2.
    s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
    s.advance(0.45.s());
    assert_eq!(s.view(ursa).ability(Ab::EARTHSHOCK).charges, 0);
    s.hero(ursa)
        .item("item_refresher")
        .use_item("item_refresher")
        .until_cast();
    assert_eq!(s.view(ursa).ability(Ab::EARTHSHOCK).charges, 2);

    // Stun mid-hop interrupts Earthshock without dealing landing slam damage.
    s.hero(ursa).at(ARENA_WEST).face_toward(foe);
    assert_no_ab_dmg(&mut s, ursa, foe, Ab::EARTHSHOCK, |s| {
        s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
        s.hero(foe).stun(ursa, 1.s());
        s.advance(0.5.s());
    });
}

#[test]
fn overpower_attack_speed_slow_resist_missed_charge_building_charge_and_l25_talent() {
    let (mut s, [ursa, foe]) = arena_facing([
        me().level(25).learn(Ab::OVERPOWER, 4),
        dire(Hero::WINDRUNNER, 130)
            .level(10)
            .learn(Ab::WINDRUN, 4)
            .passive(),
    ]);
    let as0 = exact_attack_speed(s.view(ursa).as_view()).to_int();

    s.hero(ursa).cast(Ab::OVERPOWER).until_cast();
    assert_eq!(
        exact_attack_speed(s.view(ursa).as_view()).to_int(),
        as0 + 400
    );

    // 25% slow resist cuts Shiva's 30% slow to ~22.5% (77.5% MS).
    let ms0 = s.view(ursa).move_speed;
    s.hero(foe)
        .item("item_shivas_guard")
        .use_item("item_shivas_guard")
        .until_effect(ursa, Ef::SHIVAS_GUARD_BLAST);
    let ms_slowed = s.view(ursa).move_speed;
    assert!(
        ms_slowed > ms0.mul_ratio(73, 100)
            && (ms_slowed - ms0.mul_ratio(775, 1000)).abs() <= Fixed::from_int(2)
    );
    s.dispel(ursa, false, false);

    // Missed attack (Windrun 100% evasion) still consumes an Overpower charge.
    assert_eq!(s.view(ursa).effect_stacks(Ef::OVERPOWER), Some(6));
    s.hero(foe).cast(Ab::WINDRUN).until_effect(foe, Ef::WINDRUN);
    s.measure(ursa, |s| {
        s.hero(ursa).attack(foe);
        s.wait_until(2.s(), "missed attack spends Overpower", |s| {
            s.view(ursa).effect_stacks(Ef::OVERPOWER) == Some(5)
        });
        s.hero(ursa).stop();
    })
    .damaged(foe)
    .by_attack()
    .assert_none();

    // Attacking an enemy building spends an Overpower charge.
    let (tower_id, tower_pos) = s
        .view_of(ursa)
        .units()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::Tower
                && (u.statuses.bits & Sf::INVULNERABLE) == 0
        })
        .map(|u| (u.id, u.pos))
        .expect("vulnerable Dire Tier 1 tower");
    let tower = s.unit_handle(ursa, tower_id);
    s.hero(ursa).at(east(tower_pos, -140));
    let before_tower = s.view(ursa).effect_stacks(Ef::OVERPOWER).unwrap();
    s.hero(ursa).attack(tower).until_hit().stop();
    assert_eq!(
        s.view(ursa).effect_stacks(Ef::OVERPOWER),
        Some(before_tower - 1)
    );

    // Consume remaining charges until Overpower expires; L25L grants 9 charges.
    s.hero(ursa).at(ARENA_WEST).attack(foe);
    s.wait_for_effect_end(ursa, Ef::OVERPOWER, 5.s());
    s.hero(ursa)
        .stop()
        .talent(TalentSlot(6))
        .refresh_hero(true, true)
        .cast(Ab::OVERPOWER)
        .until_cast();
    assert_eq!(s.view(ursa).effect_stacks(Ef::OVERPOWER), Some(9));
}

#[test]
fn fury_swipes_escalates_lifesteals_keeps_existing_under_break_and_maul_innate() {
    let (mut s, [ursa, _foe]) = arena_facing([
        me().level(20).learn(Ab::FURY_SWIPES, 4),
        pudge_at(300).passive(),
    ]);

    // Maul innate: bonus attack damage scales with current HP (1.75%, +0.5% with L15R slot 3).
    assert_eq!(s.view(ursa).hp, 1600);
    let dmg_full = s.view(ursa).attack_damage_min;
    s.hero(ursa).set_pools(50, 100);
    assert_eq!(dmg_full - s.view(ursa).attack_damage_min, 14);
    s.hero(ursa).talent(TalentSlot(3)).refresh_hero(false, true);
    assert_eq!(s.view(ursa).attack_damage_min - dmg_full, 8);

    // Fury Swipes escalates per hit and lifesteals with Morbid Mask.
    s.hero(ursa).item(Item::MORBID_MASK).set_pools(50, 100);
    let creep = s.spawn_demo_melee_creep(ursa, Team::Dire, arena_east(120));
    let hp0 = s.view(ursa).hp;
    let hit = |s: &mut TestServer, target: UnitHandle| {
        total_dmg(s, ursa, target, |s| {
            s.hero(ursa).attack(target).until_hit().stop();
        })
    };
    let drop1 = hit(&mut s, creep);
    assert!(s.view(ursa).hp > hp0);
    let drop2 = hit(&mut s, creep);
    assert!(drop2 > drop1 + 20);
    assert_eq!(s.unit_view(creep).effect_stacks(Ef::FURY_SWIPES), Some(2));

    // Under Break: no new stack added (stays 2), BUT existing 2 stacks (+72) still deal damage.
    s.break_passives(ursa, 5.s());
    s.hero(ursa).refresh_hero(false, true);
    let drop_broken_2 = hit(&mut s, creep);
    assert_eq!(s.unit_view(creep).effect_stacks(Ef::FURY_SWIPES), Some(2));

    let creep2 = s.spawn_demo_melee_creep(ursa, Team::Dire, ARENA_WEST + Vec2::from_ints(120, 30));
    let drop_broken_0 = hit(&mut s, creep2);
    assert!(drop_broken_2 > drop_broken_0 + 40);
}

#[test]
fn enrage_damage_reduction_status_resist_strong_dispel_and_scepter_while_stunned() {
    let (mut s, [ursa, foe]) = duel(me().level(18).learn(Ab::URSA_ENRAGE, 3), pudge_at(200));
    // Without Scepter, Enrage cannot be cast while stunned.
    s.hero(foe).stun(ursa, 5.s());
    s.hero(ursa).try_cast(Ab::URSA_ENRAGE).expect_any_rejected();

    // With Scepter + L15L (+25% SR -> 75%): castable while stunned, Strong-Dispels stun, 18s CD, 80% DR.
    s.hero(ursa)
        .scepter()
        .talent(TalentSlot(2))
        .cast(Ab::URSA_ENRAGE)
        .until_cast();
    assert!(!s.view(ursa).is_stunned());
    assert_eq!(s.view(ursa).status_resist, Fixed::from_ratio(75, 100));
    // The ability's cooldown from its data, read on the tick it starts.
    assert_cd(&s, ursa, Ab::URSA_ENRAGE, 18.0, 18.0);

    let dmg = s
        .measure(ursa, |s| {
            s.hero(foe).damage_on(ursa, 200, Dk::Pure);
        })
        .damaged(ursa)
        .amounts();
    assert_eq!(dmg, [40]);
}

#[test]
fn ursa_abilities_work_on_non_ursa_body_reset_hero_and_deterministic() {
    let run = || {
        let (mut s, [sven, _foe]) = TestServer::builder()
            .arena_defaults()
            .seed(42)
            .facing_each_other()
            .ability_draft(vec![
                DraftedKit::from_picks(
                    SlotId(0),
                    [Ab::MAUL, Ab::OVERPOWER, Ab::FURY_SWIPES],
                    Ab::URSA_ENRAGE,
                ),
                DraftedKit::from_picks(
                    SlotId(1),
                    [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                    Ab::DISMEMBER,
                ),
            ])
            .seats([
                Seat::rad(Hero::SVEN)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(Ab::OVERPOWER, 4),
                pudge_at(150),
            ])
            .build();
        let (base_s, [base_sven, _]) = TestServer::arena_duel_facing(Hero::SVEN, Hero::PUDGE, 150);
        let base_dmg = base_s.view(base_sven).attack_damage_min;
        drop(base_s);

        assert!(s.view(sven).attack_damage_min > base_dmg);
        s.hero(sven)
            .cast(Ab::OVERPOWER)
            .until_effect(sven, Ef::OVERPOWER);
        s.hero(sven).reset_hero();
        s.advance(0.1.s());
        s.expect_no_effect(sven, Ef::OVERPOWER);
        (
            s.view(sven).pos,
            s.view(sven).hp,
            s.view(sven).attack_damage_min,
        )
    };
    assert_eq!(run(), run(), "Ursa simulation must be bit-deterministic");
}

#[test]
fn ursa_can_cast_earthshock_in_place_while_rooted() {
    let (mut s, [ursa, cm]) = duel(
        me().level(8).learn(Ab::EARTHSHOCK, 4),
        dire(Hero::CRYSTAL_MAIDEN, 200)
            .level(7)
            .learn(Ab::FROSTBITE, 4),
    );
    s.hero(cm)
        .cast_on(Ab::FROSTBITE, ursa)
        .until_effect(ursa, Ef::FROSTBITE);
    let pos0 = s.view(ursa).pos;
    let dmg = s
        .measure(ursa, |s| {
            s.hero(ursa).cast(Ab::EARTHSHOCK).until_cast();
            s.advance(500.ms());
        })
        .damaged(cm)
        .by(Ab::EARTHSHOCK)
        .total();
    assert!(dmg > 0);
    assert_eq!(s.view(ursa).pos, pos0);
}

/// H3-233 (M6): `ursa_fury_swipes` bonus damage is proc physical damage, NOT multiplied by crit.
#[test]
#[allow(clippy::float_arithmetic)]
fn ursa_fury_swipes_bonus_damage_is_not_multiplied_by_crit() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [ursa, axe]) = TestServer::arena([
        me().at(RIVER)
            .level(19)
            .max_abilities()
            .items([Item::DAEDALUS; 4])
            .item("item_moon_shard"),
        Seat::dire(Hero::AXE)
            .at(east(RIVER, 120))
            .level(26)
            .items([Item::HEART; 6])
            .refresh(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(19)
    .build();

    let armor = f64::from(s.view(axe).armor.raw) / f64::from(Fixed::ONE.raw);
    let (mut crit_hits, mut non_crit_count) = (Vec::new(), 0usize);
    s.hero(ursa).attack(axe);

    let deadline = s.game_time() + 25.s();
    while crit_hits.len() < 10 && s.game_time() < deadline {
        let log = s.measure(ursa, |s| s.advance(0.5.s()));
        let phys = log.damaged(axe).kind(Dk::Physical).positive();
        let crits = phys.critical().amounts();
        let all = phys.amounts();
        non_crit_count += all.len().saturating_sub(crits.len());
        crit_hits.extend(crits);
        if s.view(axe).hp < s.view(axe).max_hp / 2 {
            s.hero(axe).set_pools(100, 100);
        }
    }
    assert!(crit_hits.len() >= 6);
    let armor_mult = 1.0 - (0.06 * armor) / (1.0 + 0.06 * armor.abs());
    let max_expected =
        ((crit_hits.len() + non_crit_count) as f64 * 42.0 * armor_mult * 1.15) as i32;
    let actual_delta = *crit_hits.last().unwrap() - crit_hits[0];
    assert!(
        actual_delta <= max_expected,
        "actual={actual_delta}, max={max_expected}"
    );
}

/// H3-235 (M7): `ursa_enrage` with Aghanim's Scepter is castable while Taunted.
#[test]
fn ursa_scepter_enrage_is_castable_while_taunted() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [ursa, axe]) = TestServer::arena([
        me().at(RIVER).level(19).max_abilities().scepter(),
        Seat::dire(Hero::AXE)
            .at(east(RIVER, 120))
            .level(19)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(24)
    .build();

    s.hero(axe).cast(Ab::BERSERKERS_CALL).until_cast();
    let _ = s.hero(ursa).try_cast(Ab::URSA_ENRAGE);
    assert!(
        s.view(ursa)
            .has_effect_from(Inflictor::Ability(Ab::URSA_ENRAGE))
    );
}
