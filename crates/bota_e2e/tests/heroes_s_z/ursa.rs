//! Protocol-only causal E2E tests for Ursa (`npc_dota_hero_ursa`).

use bota_core::exact_attack_speed;
use bota_proto::{
    AbilityId, ControlKind, DamageKind, DraftedKit, EffectId, Fixed, HeroId, ItemId, SlotId,
    StatusFlags, TalentSlot, Team, UnitKind, Vec2,
};
use bota_testkit::{ARENA_WEST, SeatSpec, TestServer, assert_fixed_near, secs};

#[test]
fn earthshock_hop_root_in_place_stun_interrupt_bkb_shard_l25_charges_and_refresh() {
    let (mut s, [ursa, foe]) = TestServer::arena_duel_facing(HeroId::URSA, HeroId::PUDGE, 350);
    s.hero(ursa)
        .level(25)
        .learn(AbilityId::EARTHSHOCK, 4)
        .learn(AbilityId::FURY_SWIPES, 4);
    s.disarm_all(&[ursa, foe], secs(120.0));

    // Rooted Ursa can still cast Earthshock in place (no hop displacement).
    s.hero(foe).control(ursa, ControlKind::Root, secs(2.0));
    let rooted_pos = s.view(ursa).pos;
    s.hero(ursa)
        .cast(AbilityId::EARTHSHOCK)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.4));
    assert_eq!(
        s.view(ursa).pos,
        rooted_pos,
        "Rooted Earthshock must slam in place without hopping forward"
    );
    s.wait_for_status_end(ursa, StatusFlags::ROOTED, secs(2.5));
    s.hero(ursa).refresh_hero(true, true);
    s.hero(foe).refresh_hero(false, true);
    s.basic_dispel_debuffs(foe);
    // Ensure Oracle's AoE Fortune's End root on nearby Ursa has expired before testing unrooted hop.
    s.wait_until(secs(1.5), "Ursa unrooted before Earthshock hop", |srv| {
        !srv.view(ursa).is_rooted()
    });

    // Normal Earthshock: hops ~250u forward over 0.25s and slams for 190 post-MR + -40% slow (280 -> 168).
    let start_pos = s.view(ursa).pos;
    let mark = s.checkpoint();
    s.hero(ursa)
        .cast(AbilityId::EARTHSHOCK)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.35));
    s.wait_for_effect(foe, EffectId::EARTHSHOCK_SLOW, secs(1.0));
    let end_pos = s.view(ursa).pos;
    let dx = (end_pos.x - start_pos.x).to_int();
    let dy = (end_pos.y - start_pos.y).to_int();
    let hopped = ((dx * dx + dy * dy) as f64).sqrt().round() as i32;
    assert!(
        (200..=260).contains(&hopped),
        "expected ~250u Earthshock forward hop, moved {hopped}u"
    );
    assert_eq!(
        s.events_for(ursa)
            .since(mark)
            .damaged(foe)
            .by_ability(AbilityId::EARTHSHOCK)
            .amounts(),
        vec![190]
    );
    assert_fixed_near(
        s.view(foe).move_speed,
        Fixed::from_int(168),
        bota_proto::Fixed { raw: 66 },
        "Earthshock -40% slow on 280 MS Pudge",
    );

    // 7.42 BKB AoE magical damage (76) + Shard (+3 Fury Swipes stacks) + L25R (2 charges).
    s.hero(ursa)
        .shard()
        .talent(TalentSlot(7))
        .refresh_hero(true, true);
    s.basic_dispel_debuffs(foe);
    // Ensure Oracle's AoE Fortune's End root on nearby Ursa has expired before testing unrooted hop.
    s.wait_until(secs(1.5), "Ursa unrooted before Earthshock hop", |srv| {
        !srv.view(ursa).is_rooted()
    });
    s.activate_bkb(foe);
    let ms_bkb = s.view(foe).move_speed;
    let mark_bkb = s.checkpoint();
    s.hero(ursa)
        .cast(AbilityId::EARTHSHOCK)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.45));
    assert_eq!(
        s.events_for(ursa)
            .since(mark_bkb)
            .damaged(foe)
            .by_ability(AbilityId::EARTHSHOCK)
            .amounts(),
        vec![76],
        "7.42 Earthshock magical damage must hit BKB'd enemy"
    );
    assert_eq!(
        s.view(foe).move_speed,
        ms_bkb,
        "Earthshock slow must be suppressed while BKB active"
    );
    assert_eq!(
        s.view(foe).effect_stacks(EffectId::FURY_SWIPES),
        Some(3),
        "Shard Earthshock applies 3 Fury Swipes stacks through BKB"
    );

    // Spend 2nd charge, then Refresher Orb / refresh restores Earthshock charges to 2.
    s.hero(ursa)
        .cast(AbilityId::EARTHSHOCK)
        .until_cast_within(secs(1.0));
    s.advance(secs(0.45));
    assert_eq!(s.view(ursa).ability(AbilityId::EARTHSHOCK).charges, 0);
    s.hero(ursa).item("item_refresher");
    s.hero(ursa)
        .use_item("item_refresher")
        .until_cast_within(secs(1.0));
    assert_eq!(
        s.view(ursa).ability(AbilityId::EARTHSHOCK).charges,
        2,
        "Refresher must restore L25R Earthshock charges to 2"
    );

    // Stun mid-hop interrupts Earthshock without dealing landing slam damage.
    s.hero(ursa).at(ARENA_WEST).face_toward(foe);
    let mark_int = s.checkpoint();
    s.hero(ursa)
        .cast(AbilityId::EARTHSHOCK)
        .until_cast_within(secs(1.0));
    s.hero(foe).stun(ursa, secs(1.0));
    s.advance(secs(0.5));
    assert_eq!(
        s.events_for(ursa)
            .since(mark_int)
            .damaged(foe)
            .by_ability(AbilityId::EARTHSHOCK)
            .total(),
        0,
        "Stun mid-hop must prevent Earthshock landing slam damage"
    );
}

#[test]
fn overpower_attack_speed_slow_resist_missed_charge_building_charge_and_l25_talent() {
    let (mut s, [ursa, foe]) = TestServer::arena_duel_facing(HeroId::URSA, HeroId::WINDRUNNER, 130);
    s.hero(ursa).level(25).learn(AbilityId::OVERPOWER, 4);
    s.hero(foe).level(10).learn(AbilityId::WINDRUN, 4);
    s.disarm_all(&[foe], secs(120.0));

    let as0 = exact_attack_speed(s.view(ursa).as_view()).to_int();

    s.hero(ursa)
        .cast(AbilityId::OVERPOWER)
        .until_cast_within(secs(1.0));
    assert_eq!(
        exact_attack_speed(s.view(ursa).as_view()).to_int(),
        as0 + 400,
        "Overpower grants +400 attack speed"
    );
    // Verify 25% slow resist behaviorally: Shiva's Guard 30% blast slow -> 22.5% slow (77.5% MS) instead of 30% (70% MS).
    let ms_before_slow = s.view(ursa).move_speed;
    s.hero(foe).item("item_shivas_guard");
    s.hero(foe)
        .use_item("item_shivas_guard")
        .until_effect(ursa, EffectId::SHIVAS_GUARD_BLAST);
    let ms_slowed = s.view(ursa).move_speed;
    assert!(
        ms_slowed > ms_before_slow.mul_ratio(73, 100)
            && (ms_slowed - ms_before_slow.mul_ratio(775, 1000)).abs() <= Fixed::from_int(2),
        "Overpower 25% slow resist cuts 30% Shiva slow to ~22.5% (got {ms_slowed} vs base {ms_before_slow})"
    );
    s.basic_dispel_debuffs(ursa);

    // Missed attack (100% evasion via Windrun) MUST still consume an Overpower charge!
    let before_miss = s.view(ursa).effect_stacks(EffectId::OVERPOWER).unwrap();
    assert_eq!(before_miss, 6);
    s.hero(foe)
        .cast(AbilityId::WINDRUN)
        .until_effect(foe, EffectId::WINDRUN);
    let m_miss = s.checkpoint();
    s.hero(ursa).attack(foe);
    s.wait_until(secs(2.0), "missed attack spends Overpower charge", |srv| {
        srv.view(ursa).effect_stacks(EffectId::OVERPOWER) == Some(before_miss - 1)
    });
    s.hero(ursa).stop();
    assert_eq!(
        s.events_for(ursa)
            .since(m_miss)
            .damaged(foe)
            .by_attack()
            .total(),
        0,
        "attack into Windrun must miss (0 attack damage) while spending Overpower charge"
    );

    // Attacking an enemy building spends an Overpower charge.
    let tower_pos = s
        .view_of(ursa)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::Tower
                && (u.statuses.bits & StatusFlags::INVULNERABLE) == 0
        })
        .expect("vulnerable Dire Tier 1 tower")
        .pos;
    let tower_id = s
        .view_of(ursa)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Tower && u.pos == tower_pos)
        .unwrap()
        .id;
    let tower = s.unit_handle(ursa, tower_id);
    s.hero(ursa).at(tower_pos + Vec2::from_ints(-140, 0));
    let before_tower = s.view(ursa).effect_stacks(EffectId::OVERPOWER).unwrap();
    s.hero(ursa).attack(tower).until_hit_within(secs(2.0));
    s.hero(ursa).stop();
    assert_eq!(
        s.view(ursa).effect_stacks(EffectId::OVERPOWER),
        Some(before_tower - 1),
        "attack landing on a tower spends an Overpower charge"
    );

    // Consume remaining charges on foe until Overpower expires.
    s.hero(ursa).at(ARENA_WEST);
    s.hero(ursa).attack(foe);
    s.wait_for_effect_end(ursa, EffectId::OVERPOWER, secs(5.0));
    s.hero(ursa).stop();

    // L25L (slot 6: +3 Overpower attacks -> 9 charges).
    s.hero(ursa).talent(TalentSlot(6)).refresh_hero(true, true);
    s.hero(ursa)
        .cast(AbilityId::OVERPOWER)
        .until_cast_within(secs(1.0));
    assert_eq!(s.view(ursa).effect_stacks(EffectId::OVERPOWER), Some(9));
}

#[test]
fn fury_swipes_escalates_lifesteals_keeps_existing_under_break_and_maul_innate() {
    let (mut s, [ursa, foe]) = TestServer::arena_duel_facing(HeroId::URSA, HeroId::PUDGE, 300);
    s.hero(ursa).level(20).learn(AbilityId::FURY_SWIPES, 4);
    s.disarm_all(&[foe], secs(120.0));

    // Maul innate: bonus attack damage scales with current HP (1.75%, +0.5% with L15R slot 3).
    let full_hp = s.view(ursa).hp;
    let dmg_full = s.view(ursa).attack_damage_min;
    assert_eq!(full_hp, 1600);
    s.hero(ursa).set_pools(50, 100);
    let dmg_half = s.view(ursa).attack_damage_min;
    assert_eq!(dmg_full - dmg_half, 14, "1.75% of 800 HP lost = 14 damage");

    s.hero(ursa).talent(TalentSlot(3)).refresh_hero(false, true);
    let dmg_l15 = s.view(ursa).attack_damage_min;
    assert_eq!(dmg_l15 - dmg_full, 8, "+0.5% of 1600 HP = 8 damage");

    // Fury Swipes rides on attack strike damage (escalating per hit) and lifesteals with Morbid Mask.
    s.hero(ursa).item(ItemId::MORBID_MASK);
    let creep = s.spawn_demo_melee_creep(ursa, Team::Dire, ARENA_WEST + Vec2::from_ints(120, 0));
    s.hero(ursa).set_pools(50, 100);
    let hp_ursa_0 = s.view(ursa).hp;

    let m1 = s.checkpoint();
    s.hero(ursa).attack(creep).until_hit_within(secs(2.0));
    s.hero(ursa).stop();
    let drop1 = s
        .events_for(ursa)
        .since(m1)
        .damaged_unit(creep.id())
        .total();
    assert!(
        s.view(ursa).hp > hp_ursa_0,
        "Morbid Mask lifesteals off strike + Fury Swipes"
    );

    let m2 = s.checkpoint();
    s.hero(ursa).attack(creep).until_hit_within(secs(2.0));
    s.hero(ursa).stop();
    let drop2 = s
        .events_for(ursa)
        .since(m2)
        .damaged_unit(creep.id())
        .total();
    assert!(
        drop2 > drop1 + 20,
        "2nd Fury Swipes hit must exceed 1st ({drop1} vs {drop2})"
    );
    assert_eq!(
        s.unit_view(creep).effect_stacks(EffectId::FURY_SWIPES),
        Some(2)
    );

    // Under Break: no new stack is added (stays at 2), BUT existing 2 stacks (+72) STILL deal damage!
    s.apply_silver_edge_break(ursa);
    s.disarm_all(&[foe], secs(60.0));
    s.hero(ursa).refresh_hero(false, true); // keep HP constant for Maul
    let m3 = s.checkpoint();
    s.hero(ursa).attack(creep).until_hit_within(secs(2.0));
    s.hero(ursa).stop();
    let drop_broken_2 = s
        .events_for(ursa)
        .since(m3)
        .damaged_unit(creep.id())
        .total();
    assert_eq!(
        s.unit_view(creep).effect_stacks(EffectId::FURY_SWIPES),
        Some(2),
        "Break must prevent adding new Fury Swipes stacks"
    );

    let creep2 = s.spawn_demo_melee_creep(ursa, Team::Dire, ARENA_WEST + Vec2::from_ints(120, 30));
    let m4 = s.checkpoint();
    s.hero(ursa).attack(creep2).until_hit_within(secs(2.0));
    s.hero(ursa).stop();
    let drop_broken_0 = s
        .events_for(ursa)
        .since(m4)
        .damaged_unit(creep2.id())
        .total();
    assert!(
        drop_broken_2 > drop_broken_0 + 40,
        "Broken Ursa must still deal existing Fury Swipes stack damage ({drop_broken_2} vs {drop_broken_0})"
    );
}

#[test]
fn enrage_damage_reduction_status_resist_strong_dispel_and_scepter_while_stunned() {
    let (mut s, [ursa, foe]) = TestServer::arena_duel_facing(HeroId::URSA, HeroId::PUDGE, 200);
    s.hero(ursa).level(18).learn(AbilityId::URSA_ENRAGE, 3);
    s.disarm_all(&[ursa, foe], secs(60.0));

    // Without Scepter, Enrage cannot be cast while stunned.
    s.hero(foe).stun(ursa, secs(5.0));
    s.hero(ursa)
        .try_cast(AbilityId::URSA_ENRAGE)
        .expect_any_rejected();

    // With Scepter + L15L (+25% SR -> 75%): Enrage IS castable while stunned, Strong-Dispels stun,
    // sets 18s CD, and reduces 200 Pure damage by 80% to 40.
    s.hero(ursa).scepter().talent(TalentSlot(2));
    s.hero(ursa)
        .cast(AbilityId::URSA_ENRAGE)
        .until_cast_within(secs(1.0));
    assert!(
        !s.view(ursa).is_stunned(),
        "Scepter Enrage Strong Dispel clears stun"
    );
    assert_eq!(s.view(ursa).status_resist, Fixed::from_ratio(75, 100));
    let cd = s
        .view(ursa)
        .ability_cooldown_remaining(AbilityId::URSA_ENRAGE);
    assert!(
        cd >= secs(17.8) && cd <= secs(18.0),
        "Scepter L3 Enrage cooldown must be 18s, got {cd:?}"
    );

    let mark = s.checkpoint();
    s.hero(foe).damage_on(ursa, 200, DamageKind::Pure);
    assert_eq!(
        s.events_for(ursa).since(mark).damaged(ursa).amounts(),
        vec![40],
        "Enrage 80% DR cuts 200 Pure damage to 40"
    );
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
                    [
                        AbilityId::MAUL,
                        AbilityId::OVERPOWER,
                        AbilityId::FURY_SWIPES,
                    ],
                    AbilityId::URSA_ENRAGE,
                ),
                DraftedKit::from_picks(
                    SlotId(1),
                    [AbilityId::MEAT_HOOK, AbilityId::ROT, AbilityId::FLESH_HEAP],
                    AbilityId::DISMEMBER,
                ),
            ])
            .seats([
                SeatSpec::radiant(HeroId::SVEN)
                    .at(ARENA_WEST)
                    .level(7)
                    .learn(AbilityId::OVERPOWER, 4),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(150, 0)),
            ])
            .build();
        let (base_s, [base_sven, _]) =
            TestServer::arena_duel_facing(HeroId::SVEN, HeroId::PUDGE, 150);
        let base_dmg = base_s.view(base_sven).attack_damage_min;
        drop(base_s);

        let drafted_dmg = s.view(sven).attack_damage_min;
        assert!(
            drafted_dmg > base_dmg,
            "Maul innate works on non-Ursa body ({drafted_dmg} > {base_dmg})"
        );
        s.hero(sven)
            .cast(AbilityId::OVERPOWER)
            .until_cast_within(secs(1.0));
        assert!(s.view(sven).has_effect(EffectId::OVERPOWER));

        s.hero(sven).reset_hero();
        s.advance(secs(0.1));
        assert!(!s.view(sven).has_effect(EffectId::OVERPOWER));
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
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [ursa, cm]) = TestServer::arena_duel_at(HeroId::URSA, HeroId::CRYSTAL_MAIDEN, 200);
    s.hero(ursa).level(8).skills(&[(AbilityId::EARTHSHOCK, 4)]);
    s.hero(cm)
        .level(7)
        .skills(&[(AbilityId::FROSTBITE, 4)])
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    s.hero(cm).cast_on(AbilityId::FROSTBITE, ursa).until_cast();
    s.wait_for_effect(ursa, EffectId::FROSTBITE, secs(1.0));
    let pos0 = s.view(ursa).pos;
    let mark = s.checkpoint();
    s.hero(ursa).cast(AbilityId::EARTHSHOCK).until_cast();
    s.advance(ms(500));
    assert!(s.ability_damage_since(ursa, mark, AbilityId::EARTHSHOCK, cm) > 0);
    assert_eq!(
        s.view(ursa).pos,
        pos0,
        "rooted Earthshock slams in place without hopping"
    );
}

/// H3-233 (M6): `ursa_fury_swipes` bonus damage is proc physical damage and MUST NOT be
/// multiplied by critical strikes. Live Dota 7.42a Run 2: `ursa_20_swipes_delta = 426 = 1.0x`
/// on a Daedalus crit (NOT `2.25x`).
#[test]
#[allow(clippy::float_arithmetic)]
fn ursa_fury_swipes_bonus_damage_is_not_multiplied_by_crit() {
    use bota_proto::DamageKind;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_proto::ItemId;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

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

/// H3-235 (M7): `ursa_enrage` with Aghanim's Scepter must be castable while Taunted (e.g. Axe
/// Berserker's Call).
#[test]
fn ursa_scepter_enrage_is_castable_while_taunted() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::RulePreset;
    use bota_proto::Vec2;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);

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
