//! Morphling (`npc_dota_hero_morphling`) Dota 7.42a end-to-end tests.

use bota_proto::{
    AbilityId as Ab, AbilitySlot, ControlKind, DraftedKit, EffectId as Ef, Fixed, HeroId,
    Inflictor, ItemId, Order, RejectReason, SlotId, TalentSlot, Target, Vec2,
};
use bota_testkit::{
    ARENA_WEST, SeatHandle, SeatSpec, TestServer, assert_duration_approx, assert_fixed_near, ms,
    secs,
};

fn morphling_duel(dx: i32) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [morph, foe]) =
        TestServer::arena_duel_held(HeroId::MORPHLING, bota_proto::HeroId::PUDGE, dx);
    s.hero(morph)
        .level(18)
        .learn(Ab::WAVEFORM, 4)
        .learn(Ab::ADAPTIVE_STRIKE, 4)
        .learn(Ab::ATTRIBUTE_SHIFT_AGI, 4)
        .learn(Ab::MORPH, 3);
    (s, [morph, foe])
}

fn hud(s: &TestServer, seat: SeatHandle) -> Vec<Ab> {
    s.view(seat).abilities.iter().map(|a| a.id).collect()
}

#[test]
fn hud_matches_oracle_b17_within_the_wire_bound() {
    let (s, [morph, _foe]) = morphling_duel(500);
    let shown = hud(&s, morph);
    assert_eq!(
        shown,
        [
            Ab::WAVEFORM,
            Ab::ADAPTIVE_STRIKE,
            Ab::EMPTY,
            Ab::ATTRIBUTE_SHIFT_AGI,
            Ab::ATTRIBUTE_SHIFT_STR,
            Ab::MORPH,
        ]
    );
    assert!(shown.len() <= bota_proto::game_limits::MAX_ABILITY_SLOTS);
}

#[test]
fn waveform_carries_an_invulnerable_morphling_through_the_enemy() {
    let (mut s, [morph, foe]) = morphling_duel(400);
    s.hold_and_disarm_all(&[morph, foe], secs(15.0));

    let to = s.view(foe).pos + Vec2::from_ints(300, 0);
    let mark = s.checkpoint();
    s.hero(morph).cast_on(Ab::WAVEFORM, to);
    s.wait_for_effect(morph, Ef::WAVEFORM, secs(0.5));
    assert!(s.view(morph).is_invulnerable());
    s.wait_for_effect_end(morph, Ef::WAVEFORM, secs(1.5));

    assert_eq!(s.view(morph).pos, to);
    // 300 Magical at rank 4 through Pudge's 27%: 219.
    assert_eq!(
        s.events_for(morph)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::WAVEFORM))
            .amounts(),
        [219]
    );
}

#[test]
fn waveform_into_the_forest_lands_on_the_nearest_clear_spot() {
    let (mut s, [morph, foe]) =
        TestServer::arena_duel_held(HeroId::MORPHLING, bota_proto::HeroId::PUDGE, 2000);
    s.hero(morph).learn(Ab::WAVEFORM, 1);
    s.hold_and_disarm_all(&[morph, foe], secs(10.0));

    // Plant a dense cluster of Iron Branch trees ahead and Waveform directly into the center tree.
    let tree = ARENA_WEST + Vec2::from_ints(400, 0);
    s.plant_tree(morph, tree);
    s.hero(morph).at(ARENA_WEST).hold().refresh_hero(true, true);

    s.hero(morph).cast_on(Ab::WAVEFORM, tree);
    s.wait_for_effect(morph, Ef::WAVEFORM, secs(0.5));
    s.wait_for_effect_end(morph, Ef::WAVEFORM, secs(1.5));
    let landed = s.view(morph).pos;
    assert_ne!(
        landed, tree,
        "Waveform must not leave Morphling inside a tree"
    );
    assert!(landed.within(tree, Fixed::from_int(250)));
}

#[test]
fn adaptive_strike_trades_damage_for_stun_with_the_attribute_balance() {
    let probe = |shift: Ab| {
        let (mut s, [morph, foe]) = morphling_duel(500);
        s.hold_and_disarm_all(&[morph, foe], secs(20.0));
        // Shift 2+ seconds toward AGI or STR so the ratio is decisive.
        s.hero(morph).cast(shift).until_cast();
        s.advance(secs(2.5));
        s.hero(morph).cast(shift).until_cast();
        let mark = s.checkpoint();
        s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe).until_hit();
        let dmg = s
            .events_for(morph)
            .since(mark)
            .damaged(foe)
            .by(Inflictor::Ability(Ab::ADAPTIVE_STRIKE))
            .amounts()[0];
        let stun = s.view(foe).effect_duration(Ef::STUNNED).unwrap_or_default();
        (dmg, stun)
    };
    let (agile_dmg, agile_stun) = probe(Ab::ATTRIBUTE_SHIFT_AGI);
    let (strong_dmg, strong_stun) = probe(Ab::ATTRIBUTE_SHIFT_STR);
    assert!(agile_dmg > strong_dmg, "{agile_dmg} vs {strong_dmg}");
    assert!(
        strong_stun > agile_stun,
        "{strong_stun:?} vs {agile_stun:?}"
    );
}

#[test]
fn attribute_shift_moves_points_shifts_health_one_to_one_and_stops_at_one() {
    let (mut s, [morph, foe]) = morphling_duel(2000);
    s.hold_and_disarm_all(&[morph, foe], secs(40.0));
    let before = s.view(morph).attributes;
    let max0 = s.view(morph).max_hp;
    // Lower HP to roughly half so 1:1 HP shift is clearly observable.
    s.hero(foe)
        .damage_on(morph, (max0 / 2) as u16, bota_proto::DamageKind::Pure);
    let hp_before = s.view(morph).hp;

    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI).until_cast();
    s.advance(secs(1.0));
    let after = s.view(morph).attributes;
    assert!(after.agility > before.agility);
    assert_eq!(
        after.agility - before.agility,
        before.strength - after.strength
    );
    let expected_hp = hp_before - (max0 - s.view(morph).max_hp);
    assert!(
        (s.view(morph).hp - expected_hp).abs() <= 16,
        "Attribute Shift moves current HP 1:1 with Strength HP change: got {}, expected ~{expected_hp}",
        s.view(morph).hp
    );

    // Shifting all the way stops at 1 STR and keeps HP >= 1.
    s.advance(secs(6.0));
    assert_eq!(s.view(morph).attributes.strength, Fixed::ONE);
    assert!(s.view(morph).hp >= 1);

    // Switching to Shift Strength cancels Shift Agility and raises Strength.
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR).until_cast();
    s.advance(secs(1.0));
    assert!(s.view(morph).attributes.strength > Fixed::ONE);
    assert!(!s.view(morph).has_effect(Ef::ATTRIBUTE_SHIFT_AGI));
}

#[test]
fn only_aghanims_shard_lets_a_stunned_morphling_start_a_shift() {
    let (mut s, [morph, foe]) = morphling_duel(2000);
    s.hold_and_disarm_all(&[morph, foe], secs(15.0));

    s.hero(foe).control(morph, ControlKind::Stun, secs(4.0));
    let _ = s.hero(morph).try_cast(Ab::ATTRIBUTE_SHIFT_AGI);
    s.advance(secs(0.1));
    assert!(!s.view(morph).has_effect(Ef::ATTRIBUTE_SHIFT_AGI));

    s.hero(morph).shard();
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI).until_cast();
    assert!(s.view(morph).has_effect(Ef::ATTRIBUTE_SHIFT_AGI));
}

#[test]
fn morph_copies_svens_ranked_basics_and_keeps_morphlings_body() {
    let (mut s, [morph, sven]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::WAVEFORM, 4)
                .learn(Ab::ADAPTIVE_STRIKE, 4)
                .learn(Ab::ATTRIBUTE_SHIFT_AGI, 4)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(12)
                .learn(Ab::STORM_BOLT, 4)
                .learn(Ab::GREAT_CLEAVE, 3)
                .learn(Ab::WARCRY, 2)
                .learn(Ab::GODS_STRENGTH, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, sven], secs(15.0));

    let before_attrs = s.view(morph).attributes;
    let before_max_hp = s.view(morph).max_hp;
    let before_max_mp = s.view(morph).max_mana;

    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    let shown = hud(&s, morph);
    assert_eq!(shown[..3], [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY]);
    assert_eq!(shown[5], Ab::MORPH_REPLICATE);
    assert!(!shown.contains(&Ab::GODS_STRENGTH));
    assert_eq!(s.view(morph).ability(Ab::STORM_BOLT).level, Some(4));
    assert_eq!(s.view(morph).ability(Ab::GREAT_CLEAVE).level, Some(3));
    assert_eq!(s.view(morph).ability(Ab::WARCRY).level, Some(2));
    assert_eq!(s.view(morph).attributes, before_attrs);
    assert_eq!(s.view(morph).max_hp, before_max_hp);
    assert_eq!(s.view(morph).max_mana, before_max_mp);
}

#[test]
fn the_toggle_trades_forms_keeping_each_forms_cooldowns() {
    let (mut s, [morph, sven]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::WAVEFORM, 4)
                .learn(Ab::ADAPTIVE_STRIKE, 4)
                .learn(Ab::ATTRIBUTE_SHIFT_AGI, 4)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(12)
                .learn(Ab::STORM_BOLT, 4)
                .learn(Ab::GREAT_CLEAVE, 3)
                .learn(Ab::WARCRY, 2)
                .learn(Ab::GODS_STRENGTH, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, sven], secs(20.0));

    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    s.hero(morph).cast_on(Ab::STORM_BOLT, sven).until_cast();
    let bolt_cd0 = s.view(morph).ability_cooldown_remaining(Ab::STORM_BOLT);
    assert!(bolt_cd0 > secs(10.0));

    // Toggle back to Morphling's own HUD.
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    let own = hud(&s, morph);
    assert_eq!(own[..2], [Ab::WAVEFORM, Ab::ADAPTIVE_STRIKE]);
    assert_eq!(own[5], Ab::MORPH_REPLICATE);

    // Wait for Morph Replicate's toggle CD to finish, then toggle back to Sven form: Storm Bolt CD ran on!
    let t_off = s.game_time();
    s.wait_until(secs(4.0), "Morph Replicate toggle CD finishes", |s| {
        s.view(morph)
            .ability_cooldown_remaining(Ab::MORPH_REPLICATE)
            == secs(0.0)
    });
    let elapsed = s.game_time() - t_off;
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    assert_eq!(hud(&s, morph)[0], Ab::STORM_BOLT);
    let bolt_cd1 = s.view(morph).ability_cooldown_remaining(Ab::STORM_BOLT);
    assert_duration_approx(
        bolt_cd0 - bolt_cd1,
        elapsed,
        ms(200),
        "copied Storm Bolt cooldown ran on while in Morphling form",
    );
}

#[test]
fn the_copied_innate_is_held_only_while_its_form_is_worn() {
    let (mut s, [morph, nyx]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::WAVEFORM, 4)
                .learn(Ab::ADAPTIVE_STRIKE, 4)
                .learn(Ab::ATTRIBUTE_SHIFT_AGI, 4)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::NYX_ASSASSIN)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(12)
                .learn(Ab::NYX_IMPALE, 4)
                .learn(Ab::MIND_FLARE, 3)
                .learn(Ab::SPIKED_CARAPACE, 2),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, nyx], secs(25.0));

    assert!(!s.view(morph).has_effect(Ef::NYX_SCARAB_METABOLISM));
    s.hero(morph).cast_on(Ab::MORPH, nyx).until_cast();
    s.advance(secs(0.1));
    assert!(
        s.view(morph).has_effect(Ef::NYX_SCARAB_METABOLISM),
        "Nyx innate Scarab Metabolism active while Nyx form is worn"
    );

    // Toggle back to own form -> copied innate drops off.
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    s.advance(secs(0.1));
    assert_eq!(hud(&s, morph)[0], Ab::WAVEFORM);
    assert!(
        !s.view(morph).has_effect(Ef::NYX_SCARAB_METABOLISM),
        "Morphling's own form holds no copied innate"
    );

    // Toggle back into Nyx form -> copied innate returns!
    s.wait_until(secs(4.0), "Morph Replicate toggle ready", |s| {
        s.view(morph)
            .ability_cooldown_remaining(Ab::MORPH_REPLICATE)
            == secs(0.0)
    });
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    s.advance(secs(0.1));
    assert_eq!(hud(&s, morph)[0], Ab::NYX_IMPALE);
    assert!(s.view(morph).has_effect(Ef::NYX_SCARAB_METABOLISM));
}

#[test]
fn morph_reverts_cleanly_when_it_runs_out() {
    let (mut s, [morph, sven]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(12)
                .learn(Ab::STORM_BOLT, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, sven], secs(30.0));

    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    assert_eq!(hud(&s, morph)[5], Ab::MORPH_REPLICATE);
    s.wait_for_effect_end(morph, Ef::MORPH, secs(26.0));
    let shown = hud(&s, morph);
    assert_eq!(shown[5], Ab::MORPH);
    assert!(!shown.contains(&Ab::STORM_BOLT));
}

#[test]
fn morph_reverts_on_death_without_leaking_copies() {
    let (mut s, [morph, sven]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(12)
                .learn(Ab::STORM_BOLT, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, sven], secs(15.0));

    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    assert!(hud(&s, morph).contains(&Ab::STORM_BOLT));
    s.hero(morph).suicide();
    s.wait_for_death(morph, secs(1.0));
    s.wait_for_respawn(morph, secs(2.0));
    assert!(!hud(&s, morph).contains(&Ab::STORM_BOLT));
    assert_eq!(hud(&s, morph)[5], Ab::MORPH);
}

#[test]
fn a_queued_click_on_a_form_slot_is_refused_after_the_toggle() {
    let (mut s, [morph, sven]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::WAVEFORM, 4)
                .learn(Ab::ADAPTIVE_STRIKE, 4)
                .learn(Ab::ATTRIBUTE_SHIFT_AGI, 4)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(12)
                .learn(Ab::STORM_BOLT, 4)
                .learn(Ab::GREAT_CLEAVE, 3)
                .learn(Ab::WARCRY, 2),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, sven], secs(15.0));

    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    assert_eq!(hud(&s, morph)[2], Ab::WARCRY);

    // Move briefly so queued order waits in queue; queue slot 2 (Warcry), then toggle back
    // to Morphling's HUD (where slot 2 is EMPTY) -> queued cast must be refused with EmptySlot.
    s.hero(morph).move_to(ARENA_WEST + Vec2::from_ints(120, 0));
    s.hero(morph).order_queued(Order::Cast {
        slot: AbilitySlot(2),
        target: Target::None,
    });
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    assert_eq!(hud(&s, morph)[2], Ab::EMPTY);
    let mut saw_empty_slot = false;
    for _ in 0..30 {
        let rej = s.step_orders_raw(&[&[], &[]]);
        if rej[0].contains(&RejectReason::EmptySlot) {
            saw_empty_slot = true;
            break;
        }
    }
    assert!(
        saw_empty_slot,
        "queued slot-2 cast must be refused with EmptySlot after toggling back"
    );
}

#[test]
fn the_waveform_range_talent_adds_250_to_its_cast_range() {
    let (mut s, [morph, foe]) = morphling_duel(2500);
    s.hold_and_disarm_all(&[morph, foe], secs(15.0));
    let start = s.view(morph).pos;
    // Base L4 Waveform range is 925 (+15 Ebb & Flow STR/4 = 940): casting at +1150 walks first.
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, start + Vec2::from_ints(900, 0))
        .until_cast();
    s.wait_for_effect_end(morph, Ef::WAVEFORM, secs(2.0));
    let base_dist = (s.view(morph).pos.x - start.x).to_int();

    // Learn Waveform range talent (+250 -> 1175 + 15 = 1190): casts at +1150 immediately without walking!
    let keys = bota_core::hero_talent_keys(HeroId::MORPHLING).unwrap();
    let slot = keys
        .iter()
        .position(|k| *k == "special_bonus_unique_morphling_1")
        .unwrap();
    s.hero(morph)
        .at(start)
        .hold()
        .level(25)
        .talent(TalentSlot(slot as u8))
        .refresh_hero(true, true);
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, start + Vec2::from_ints(1150, 0))
        .until_cast();
    s.wait_for_effect_end(morph, Ef::WAVEFORM, secs(2.0));
    let tal_dist = (s.view(morph).pos.x - start.x).to_int();
    assert!(
        tal_dist >= base_dist + 200,
        "Waveform range talent adds +250 cast range (base={base_dist}, tal={tal_dist})"
    );
}

#[test]
fn the_morph_duration_talent_lengthens_the_form() {
    let (mut s, [morph, sven]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(25)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, sven], secs(45.0));

    let keys = bota_core::hero_talent_keys(HeroId::MORPHLING).unwrap();
    let slot = keys
        .iter()
        .position(|k| *k == "special_bonus_unique_morphling_8")
        .unwrap();
    s.hero(morph).talent(TalentSlot(slot as u8));
    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    // Base L3 duration 24s + 12s talent = 36s.
    assert_duration_approx(
        s.view(morph)
            .effect_duration(Ef::MORPH)
            .expect("Morph duration"),
        secs(36.0),
        ms(100),
        "Morph duration talent adds +12s (24s -> 36s)",
    );
}

#[test]
fn a_drafted_morph_copies_onto_any_body() {
    let kits = vec![
        DraftedKit::new(
            SlotId(0),
            vec![Ab::WAVEFORM, Ab::HEX, Ab::MANA_DRAIN, Ab::MORPH],
        ),
        DraftedKit::new(
            SlotId(1),
            vec![Ab::ROT, Ab::FLESH_HEAP, Ab::MEAT_HOOK, Ab::DISMEMBER],
        ),
    ];
    let (mut s, [axe, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .level(6)
                .learn(Ab::MORPH, 1),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[axe, foe], secs(10.0));

    s.hero(axe).cast_on(Ab::MORPH, foe).until_cast();
    let shown = hud(&s, axe);
    assert!(shown.contains(&Ab::MORPH_REPLICATE));
    assert!(shown.len() <= bota_proto::game_limits::MAX_ABILITY_SLOTS);
}

#[test]
fn morph_takes_an_allied_hero_too() {
    let (mut s, [morph, ally]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::MORPH, 3),
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(300, 0))
                .level(12)
                .learn(Ab::STORM_BOLT, 4)
                .learn(Ab::GREAT_CLEAVE, 3)
                .learn(Ab::WARCRY, 2),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, ally], secs(10.0));

    s.hero(morph).cast_on(Ab::MORPH, ally).until_cast();
    assert_eq!(
        hud(&s, morph)[..3],
        [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY]
    );
}

#[test]
fn attribute_shift_fifteen_strength_adds_three_hundred_max_health() {
    let (mut s, [morph, foe]) = morphling_duel(2000);
    s.hold_and_disarm_all(&[morph, foe], secs(10.0));
    let before_str = s.view(morph).attributes.strength;
    let before_hp = s.view(morph).max_hp;

    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR).until_cast();
    s.wait_until(secs(2.0), "15 Strength shifted", |s| {
        s.view(morph).attributes.strength >= before_str + Fixed::from_int(15)
    });
    let d_str = (s.view(morph).attributes.strength - before_str).to_int();
    let d_hp = s.view(morph).max_hp - before_hp;
    assert_eq!(d_hp, d_str * 20, "each shifted Strength adds 20 max HP");
}

#[test]
fn rank_four_attribute_shift_moves_exactly_sixteen_points_a_second() {
    let (mut s, [morph, foe]) = morphling_duel(2000);
    s.hold_and_disarm_all(&[morph, foe], secs(10.0));
    let before = s.view(morph).attributes.agility;

    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI).until_cast();
    s.advance(secs(1.0));
    let moved = (s.view(morph).attributes.agility - before).to_int();
    assert!(
        (15..=17).contains(&moved),
        "rank 4 Attribute Shift moves ~16 points/sec, moved {moved}"
    );
}

#[test]
fn shifted_points_outlive_death_and_respawn() {
    let (mut s, [morph, foe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(secs(0.5))
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::ATTRIBUTE_SHIFT_AGI, 4),
            SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(2000, 0)),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, foe], secs(15.0));

    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI).until_cast();
    s.advance(secs(1.5));
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI).until_cast();
    let before = s.view(morph).attributes;

    s.hero(morph).suicide();
    s.wait_for_death(morph, secs(1.0));
    s.wait_for_respawn(morph, secs(2.0));
    assert_eq!(
        s.view(morph).attributes,
        before,
        "shifted points survive death and respawn"
    );
    assert!(s.view(morph).has_effect(Ef::ATTRIBUTE_SHIFT));
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI).until_cast();
    s.advance(ms(67));
    assert!(
        s.view(morph).attributes.agility - before.agility <= Fixed::from_int(2),
        "no burst of stored points after respawn"
    );
}

#[test]
fn ebb_and_flow_turns_agility_and_strength_into_range_speed_and_resistance() {
    let (mut s, [morph, cm]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::WAVEFORM, 4),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(7)
                .learn(Ab::CRYSTAL_NOVA, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, cm], secs(15.0));

    let v = s.view(morph);
    // Level 18: Agility 33 + 17*4.2 = 104.4, Strength 16 + 17*2.8 = 63.6.
    assert_fixed_near(
        v.attributes.agility,
        Fixed::from_ratio(1044, 10),
        Fixed::from_ratio(1, 500),
        "L18 AGI",
    );
    assert_fixed_near(
        v.attributes.strength,
        Fixed::from_ratio(636, 10),
        Fixed::from_ratio(1, 500),
        "L18 STR",
    );
    // +AGI/4 attack range -> 350 + 26.1 = 376.1; +STR/4 cast range (+15 -> 925 + 15 = 940? Wait: Waveform cast range shows 925 base + 15 = 940 or 925).
    assert_fixed_near(
        v.attack_range,
        Fixed::from_ratio(3761, 10),
        Fixed::from_ratio(1, 500),
        "Ebb and Flow attack range",
    );

    // Slow resistance from STR/4 (~15.75%): Crystal Nova slows unbroken Morphling less than broken Morphling.
    s.hero(cm).cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST).until_hit();
    let ms_slowed_unbroken = s.view(morph).move_speed;
    s.apply_vendetta_break(morph);
    let ms_slowed_broken = s.view(morph).move_speed;
    assert!(
        ms_slowed_unbroken > ms_slowed_broken + Fixed::from_int(15),
        "Ebb and Flow slow resist must soften Crystal Nova slow (unbroken={ms_slowed_unbroken}, broken={ms_slowed_broken})"
    );
}

#[test]
fn ebb_and_flow_is_broken_by_break() {
    let (mut s, [morph, foe]) = morphling_duel(2000);
    s.hold_and_disarm_all(&[morph, foe], secs(15.0));
    assert_fixed_near(
        s.view(morph).attack_range,
        Fixed::from_ratio(3761, 10),
        Fixed::from_ratio(1, 500),
        "unbroken attack range",
    );
    s.apply_silver_edge_break(morph);
    assert_eq!(
        s.view(morph).attack_range,
        Fixed::from_int(350),
        "Break leaves base 350 attack range"
    );
}

#[test]
fn scepter_does_not_echo_a_copied_point_target_spell() {
    for scepter in [false, true] {
        let (mut s, [morph, foe, lina]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::MORPHLING)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(Ab::MORPH, 3),
                SeatSpec::dire(HeroId::PUDGE).at(ARENA_WEST + Vec2::from_ints(400, 0)),
                SeatSpec::radiant(HeroId::LINA)
                    .at(ARENA_WEST + Vec2::from_ints(0, 300))
                    .level(12)
                    .learn(Ab::DRAGON_SLAVE, 4),
            ])
            .build();
        s.hold_and_disarm_all(&[morph, foe, lina], secs(15.0));
        if scepter {
            s.hero(morph).scepter();
        }
        s.hero(morph).cast_on(Ab::MORPH, lina).until_cast();
        assert_eq!(hud(&s, morph)[0], Ab::DRAGON_SLAVE);
        let mark = s.checkpoint();
        let foe_pos = s.view(foe).pos;
        s.hero(morph).cast_on(Ab::DRAGON_SLAVE, foe_pos).until_hit();
        s.advance(secs(0.6));
        // Rank 4 Dragon Slave = 245 Magical through 27% MR = 179, hits once either way.
        assert_eq!(
            s.events_for(morph)
                .since(mark)
                .damaged(foe)
                .by(Inflictor::Ability(Ab::DRAGON_SLAVE))
                .amounts(),
            [179],
            "scepter={scepter}"
        );
    }
}

#[test]
fn morphling_revert_clears_invoker_orbs() {
    let (mut s, [morph, invoker]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::INVOKER)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(12)
                .learn(Ab::QUAS, 3)
                .learn(Ab::WEX, 3)
                .learn(Ab::EXORT, 3),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, invoker], secs(35.0));
    let before = s.view(morph).attributes;

    s.hero(morph).cast_on(Ab::MORPH, invoker).until_cast();
    assert_eq!(hud(&s, morph)[..3], [Ab::QUAS, Ab::WEX, Ab::EXORT]);
    for _ in 0..3 {
        s.hero(morph).cast(Ab::QUAS).until_cast();
    }
    assert!(s.view(morph).has_effect(Ef::INVOKER_QUAS_INSTANCE));

    // Wait for Morph to revert naturally (24s) -> orb instances & attributes revert completely.
    s.wait_for_effect_end(morph, Ef::MORPH, secs(26.0));
    for ef in [
        Ef::INVOKER_QUAS_INSTANCE,
        Ef::INVOKER_WEX_INSTANCE,
        Ef::INVOKER_EXORT_INSTANCE,
    ] {
        assert!(!s.view(morph).has_effect(ef), "{ef:?}");
    }
    assert_eq!(s.view(morph).attributes, before);
}

#[test]
fn morph_into_a_sai_kez_stands_in_the_sai_until_it_reverts() {
    let (mut s, [morph, kez]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::KEZ)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(18)
                .learn(Ab::ECHO_SLASH, 4)
                .learn(Ab::GRAPPLING_CLAW, 4)
                .learn(Ab::KAZURAI_KATANA, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, kez], secs(35.0));
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    assert!(hud(&s, kez).contains(&Ab::FALCON_RUSH));

    s.hero(morph).cast_on(Ab::MORPH, kez).until_cast();
    assert!(hud(&s, morph).contains(&Ab::FALCON_RUSH));
    assert!(s.view(morph).has_effect(Ef::KEZ_SAI_STANCE));

    s.wait_for_effect_end(morph, Ef::MORPH, secs(26.0));
    assert!(!s.view(morph).has_effect(Ef::KEZ_SAI_STANCE));
}

#[test]
fn morph_into_a_katana_kez_stands_in_the_katana() {
    let (mut s, [morph, kez]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::KEZ)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(18)
                .learn(Ab::ECHO_SLASH, 4)
                .learn(Ab::GRAPPLING_CLAW, 4)
                .learn(Ab::KAZURAI_KATANA, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, kez], secs(15.0));

    s.hero(morph).cast_on(Ab::MORPH, kez).until_cast();
    assert!(hud(&s, morph).contains(&Ab::ECHO_SLASH));
    assert!(!s.view(morph).has_effect(Ef::KEZ_SAI_STANCE));
}

#[test]
fn morph_copies_each_basic_with_its_companion_actions_on_the_form() {
    for (hero, basics, companion) in [
        (
            HeroId::PUCK,
            [Ab::ILLUSORY_ORB, Ab::WANING_RIFT, Ab::PHASE_SHIFT],
            Ab::ETHEREAL_JAUNT,
        ),
        (
            HeroId::ALCHEMIST,
            [
                Ab::ACID_SPRAY,
                Ab::UNSTABLE_CONCOCTION,
                Ab::CORROSIVE_WEAPONRY,
            ],
            Ab::UNSTABLE_CONCOCTION_THROW,
        ),
        (
            HeroId::KUNKKA,
            [Ab::TORRENT, Ab::TIDEBRINGER, Ab::X_MARKS_THE_SPOT],
            Ab::KUNKKA_RETURN,
        ),
    ] {
        let (mut s, [morph, donor]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::MORPHLING)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(Ab::MORPH, 3),
                SeatSpec::dire(hero)
                    .at(ARENA_WEST + Vec2::from_ints(500, 0))
                    .level(12)
                    .learn(basics[0], 1)
                    .learn(basics[1], 1)
                    .learn(basics[2], 1),
            ])
            .build();
        s.hold_and_disarm_all(&[morph, donor], secs(30.0));

        s.hero(morph).cast_on(Ab::MORPH, donor).until_cast();
        let shown = hud(&s, morph);
        assert_eq!(shown[..3], basics, "{hero:?}");
        assert!(shown.contains(&companion), "{companion:?} on {shown:?}");
        assert_eq!(s.view(morph).ability(companion).level, Some(1));

        s.wait_for_effect_end(morph, Ef::MORPH, secs(26.0));
        assert!(
            !hud(&s, morph).contains(&companion),
            "{companion:?} cleared on revert"
        );
    }
}

#[test]
fn a_morphed_jaunt_moves_morphling_to_his_orb() {
    let (mut s, [morph, puck]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::PUCK)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(12)
                .learn(Ab::ILLUSORY_ORB, 1)
                .learn(Ab::WANING_RIFT, 1)
                .learn(Ab::PHASE_SHIFT, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, puck], secs(15.0));

    s.hero(morph).cast_on(Ab::MORPH, puck).until_cast();
    let start = s.view(morph).pos;
    s.hero(morph)
        .cast_on(Ab::ILLUSORY_ORB, start + Vec2::from_ints(1500, 0))
        .until_cast();
    s.advance(secs(0.4));
    s.hero(morph).cast(Ab::ETHEREAL_JAUNT).until_cast();
    assert!(
        !s.view(morph).pos.within(start, Fixed::from_int(150)),
        "morphed Ethereal Jaunt must teleport Morphling forward to his orb"
    );
}

#[test]
fn morph_copies_a_shard_ability_only_for_a_shard_morphling() {
    for shard in [false, true] {
        let (mut s, [morph, cm]) = TestServer::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(HeroId::MORPHLING)
                    .at(ARENA_WEST)
                    .level(18)
                    .learn(Ab::MORPH, 3),
                SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                    .at(ARENA_WEST + Vec2::from_ints(500, 0))
                    .level(12)
                    .learn(Ab::CRYSTAL_NOVA, 1)
                    .learn(Ab::FROSTBITE, 1)
                    .shard(),
            ])
            .build();
        s.hold_and_disarm_all(&[morph, cm], secs(15.0));
        if shard {
            s.hero(morph).shard();
        }
        assert_eq!(s.view(cm).ability(Ab::CRYSTAL_CLONE).level, Some(1));
        s.hero(morph).cast_on(Ab::MORPH, cm).until_cast();
        let shown = hud(&s, morph);
        assert_eq!(shown[..2], [Ab::CRYSTAL_NOVA, Ab::FROSTBITE]);
        assert_eq!(
            shown.contains(&Ab::CRYSTAL_CLONE),
            shard,
            "shard={shard}: Crystal Clone copied iff Morphling has Shard"
        );
    }
}

#[test]
fn a_morph_outlives_its_donors_death_and_keeps_the_ranks_it_copied() {
    let (mut s, [morph, sven]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::SVEN)
                .at(ARENA_WEST + Vec2::from_ints(500, 0))
                .level(12)
                .learn(Ab::STORM_BOLT, 4)
                .learn(Ab::GREAT_CLEAVE, 3)
                .learn(Ab::WARCRY, 2),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, sven], secs(30.0));

    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    s.hero(sven).suicide();
    s.wait_for_death(sven, secs(1.0));
    assert_eq!(
        hud(&s, morph)[..3],
        [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY]
    );
    assert_eq!(s.view(morph).ability(Ab::STORM_BOLT).level, Some(4));
    assert_eq!(s.view(morph).ability(Ab::WARCRY).level, Some(2));

    s.wait_for_effect_end(morph, Ef::MORPH, secs(26.0));
    assert!(!hud(&s, morph).contains(&Ab::STORM_BOLT));
}

#[test]
fn morphling_revert_and_recast_preserve_spent_copied_charges() {
    // Octarine Core reduces L3 Morph CD from 60s to 45s (21s off-form after 24s duration), while
    // Shrapnel restores 1 charge every 26.25s with Octarine — so spending all 3 charges near the
    // end of the form leaves < 3 charges on recast, and Refresh clears the remembered charge debt.
    let (mut s, [morph, sniper]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::MORPH, 3)
                .item(ItemId::OCTARINE_CORE),
            SeatSpec::dire(HeroId::SNIPER)
                .at(ARENA_WEST + Vec2::from_ints(400, 0))
                .level(12)
                .learn(Ab::SHRAPNEL, 4),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, sniper], secs(90.0));
    s.hero(morph).cast_on(Ab::MORPH, sniper).until_cast();
    assert_eq!(s.view(morph).ability_charges(Ab::SHRAPNEL), 3);
    // Spend all 3 Shrapnel charges right before Morph expires (at t=20s) so debt is fresh.
    s.advance(secs(20.0));
    for dy in [-100, 0, 100] {
        s.hero(morph)
            .cast_on(Ab::SHRAPNEL, ARENA_WEST + Vec2::from_ints(300, dy))
            .until_cast();
    }
    assert_eq!(s.view(morph).ability_charges(Ab::SHRAPNEL), 0);
    s.wait_for_effect_end(morph, Ef::MORPH, secs(6.0));
    s.wait_until(secs(30.0), "Octarine L3 Morph ready", |s| {
        s.view(morph).ability_cooldown_remaining(Ab::MORPH) == secs(0.0)
    });
    s.hero(morph).cast_on(Ab::MORPH, sniper).until_cast();
    assert!(
        s.view(morph).ability_charges(Ab::SHRAPNEL) < 3,
        "spent copied charges must persist across revert and recast (got {})",
        s.view(morph).ability_charges(Ab::SHRAPNEL)
    );

    // Refresh clears Morphling's remembered charge debt back to 3.
    s.wait_for_effect_end(morph, Ef::MORPH, secs(26.0));
    s.hero(morph).refresh_hero(true, true);
    s.hero(morph).cast_on(Ab::MORPH, sniper).until_cast();
    assert_eq!(s.view(morph).ability_charges(Ab::SHRAPNEL), 3);
}

#[test]
fn adaptive_strike_stun_attaches_under_immunity_without_knockback() {
    let (mut s, [morph, foe]) = morphling_duel(150);
    s.hold_and_disarm_all(&[morph, foe], secs(15.0));
    s.hero(foe).spell_immune(secs(3.0));
    let before = s.view(foe).pos;

    s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe).until_hit();
    assert!(s.view(foe).has_effect(Ef::STUNNED));
    assert!(!s.view(foe).is_stunned());
    assert_eq!(s.view(foe).pos, before);
}

#[test]
fn morph_copies_base_range_and_applies_take_aim_once() {
    let (mut s, [morph, sniper]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .learn(Ab::MORPH, 3),
            SeatSpec::dire(HeroId::SNIPER)
                .at(ARENA_WEST + Vec2::from_ints(350, 0))
                .level(10)
                .learn(Ab::SHRAPNEL, 2)
                .learn(Ab::HEADSHOT, 2)
                .learn(Ab::TAKE_AIM, 1),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, sniper], secs(15.0));

    let without_lance = s.view(sniper).attack_range;
    s.hero(sniper).item(ItemId::DRAGON_LANCE);
    assert_eq!(
        s.view(sniper).attack_range,
        without_lance + Fixed::from_int(130)
    );

    s.hero(morph).cast_on(Ab::MORPH, sniper).until_cast();
    assert!(s.view(morph).has_effect(Ef::MORPH));
    assert_eq!(s.view(morph).ability(Ab::TAKE_AIM).level, Some(1));
    // Form range = Sniper base + L1 Take Aim (without Sniper's Dragon Lance) + Morphling's AGI/4 (26.1).
    assert_fixed_near(
        s.view(morph).attack_range,
        without_lance + Fixed::from_ratio(261, 10),
        Fixed::from_ratio(1, 500),
        "Morph copies Sniper base range + Take Aim once + Ebb and Flow",
    );
}

#[test]
fn morphling_scepter_echoes_copied_unit_target_storm_hammer() {
    use bota_proto::AbilityId as Ab;
    use bota_proto::EffectId as Ef;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ScenarioBuilder;
    use bota_testkit::SeatSpec;
    use bota_testkit::arena_east;
    use bota_testkit::secs;
    const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

    // 1. Morphling Scepter echoes a copied unit-target spell (Storm Hammer = 3 hits).
    let (mut sm, [morph, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA)
                .level(18)
                .max_abilities()
                .item("item_ultimate_scepter"),
            SeatSpec::dire(HeroId::SVEN)
                .at(arena_east(400))
                .level(18)
                .max_abilities(),
        ])
        .build();
    sm.hero(morph)
        .cast_on(Ab::MORPH, sven)
        .until_effect(morph, Ef::MORPH);
    let mm = sm.checkpoint();
    sm.hero(morph).cast_on(Ab::STORM_BOLT, sven).until_cast();
    sm.advance(secs(2.2));
    assert_eq!(
        sm.events_for(sven)
            .since(mm)
            .damaged(sven)
            .by(Inflictor::Ability(Ab::STORM_BOLT))
            .count(),
        3,
        "copied Storm Hammer lands with two Scepter echoes"
    );
}

#[test]
fn scepter_morph_keeps_excluded_spells_on_the_ordered_target() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;

    let cases = [
        (
            HeroId::SPIRIT_BREAKER,
            AbilityId::CHARGE_OF_DARKNESS,
            Some(EffectId::CHARGE_OF_DARKNESS_TARGET),
        ),
        (
            HeroId::ENCHANTRESS,
            AbilityId::ENCHANT,
            Some(EffectId::ENCHANT_SLOW),
        ),
        (HeroId::PHANTOM_ASSASSIN, AbilityId::PHANTOM_STRIKE, None),
    ];
    for (donor, spell, effect) in cases {
        let dist = if spell == AbilityId::CHARGE_OF_DARKNESS {
            525
        } else {
            250
        };
        let (mut s, [morph, target, bystander]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::MORPHLING)
                    .at(ARENA_WEST)
                    .level(6)
                    .learn(AbilityId::MORPH, 1)
                    .scepter(),
                SeatSpec::dire(donor)
                    .at(ARENA_WEST + Vec2::from_ints(dist, 0))
                    .learn(spell, 1),
                SeatSpec::dire(HeroId::SVEN).at(ARENA_WEST + Vec2::from_ints(dist, 280)),
            ])
            .build();
        s.hero(morph)
            .cast_on(AbilityId::MORPH, target)
            .until_effect(morph, EffectId::MORPH);
        s.hero(morph).cast_on(spell, target);
        let observe = match spell {
            AbilityId::PHANTOM_STRIKE => 25,
            AbilityId::ENCHANT => 60,
            _ => 30,
        };
        let (mut primary, mut secondary) = (false, false);
        for _ in 0..observe {
            if let Some(mark) = effect {
                primary |= s
                    .view_of(morph)
                    .seat_hero(target)
                    .is_some_and(|u| u.has_effect(mark));
                secondary |= s
                    .view_of(morph)
                    .seat_hero(bystander)
                    .is_some_and(|u| u.has_effect(mark));
            } else if s.view(morph).has_effect(EffectId::PHANTOM_STRIKE) {
                let c = s.view(morph).pos;
                let tp = s.view(target).pos;
                let bp = s.view(bystander).pos;
                let d1 = c.distance_squared(tp);
                let d2 = c.distance_squared(bp);
                primary |= d1 < d2;
                secondary |= d2 < d1;
            }
            s.advance(ms(34));
        }
        assert!(primary, "primary cast must take effect for {spell:?}");
        assert!(
            !secondary,
            "excluded {spell:?} must not echo onto bystander"
        );
    }
}

#[test]
fn scepter_morph_echo_hex_expires_before_the_primary_hex() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_EAST;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [morph, lion, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .scepter()
                .refresh(),
            SeatSpec::dire(HeroId::LION)
                .at(ARENA_EAST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(8600, 5000)),
        ])
        .build();
    s.hero(morph)
        .cast_on(AbilityId::MORPH, lion)
        .until_effect(morph, EffectId::MORPH);
    s.hero(morph)
        .cast_on(AbilityId::HEX, lion)
        .until_effect(lion, EffectId::LION_VOODOO);
    assert_eq!(
        s.view(lion).effect_remaining(EffectId::LION_VOODOO),
        Some(secs(3.2))
    );
    s.advance(ms(160));
    assert_eq!(s.view(axe).effect_remaining(EffectId::LION_VOODOO), None);
    s.wait_for_effect(axe, EffectId::LION_VOODOO, ms(100));
    assert_eq!(
        s.view(lion).effect_remaining(EffectId::LION_VOODOO),
        Some(secs(3.0))
    );
    assert_eq!(
        s.view(axe).effect_remaining(EffectId::LION_VOODOO),
        Some(secs(1.6))
    );
}

/// S11-06: Morphling Waveform OVERSHOOT casts immediately beyond range and clamps to rank-1 700u.
#[test]
fn morphling_waveform_overshoots_immediately_without_walking() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [morph, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .learn(AbilityId::WAVEFORM, 1),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9500, 5000)),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, axe], secs(15.0));

    let far_aim = Vec2::from_ints(9400, 5000);
    s.hero(morph).face_toward(far_aim);
    s.hero(morph).at(ARENA_WEST).hold();
    s.hero(morph).cast_on(AbilityId::WAVEFORM, far_aim);
    s.wait_for_effect(morph, EffectId::WAVEFORM, secs(0.5));
    s.wait_for_effect_end(morph, EffectId::WAVEFORM, secs(1.2));
    let moved_x = s.view(morph).pos.x.to_int() - ARENA_WEST.x.to_int();
    assert!(
        (moved_x - 700).abs() <= 20,
        "Waveform past 700 range must clamp to 700u, got moved_x={moved_x}"
    );
}

/// S11-07: Adaptive Strike emits a disjointable tracking projectile (~1150 u/s) dodged by Blink.
#[test]
#[allow(clippy::float_arithmetic)]
fn morphling_adaptive_strike_is_a_disjointable_tracking_projectile() {
    use bota_proto::AbilityId;
    use bota_proto::HeroId;
    use bota_proto::Inflictor;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::ms;
    use bota_testkit::secs;

    let (mut s, [morph, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MORPHLING)
                .at(ARENA_WEST)
                .learn(AbilityId::ADAPTIVE_STRIKE, 1),
            SeatSpec::dire(HeroId::AXE)
                .at(Vec2::from_ints(8550, 5000))
                .item("item_blink"),
        ])
        .build();
    s.hold_and_disarm_all(&[morph, axe], secs(15.0));

    let blink_dest = Vec2::from_ints(9500, 5000);
    s.hero(axe).face_toward(blink_dest).hold();
    let axe_hp_before = s.view(axe).hp;
    s.hero(morph).face_toward(axe);
    s.hero(morph)
        .cast_on(AbilityId::ADAPTIVE_STRIKE, axe)
        .until_cast();
    s.wait_until(
        secs(0.5),
        "Adaptive Strike projectile visible in flight",
        |s| {
            s.view_of(morph).projectiles.iter().any(|p| {
                p.inflictor == Some(Inflictor::Ability(AbilityId::ADAPTIVE_STRIKE))
                    && p.disjointable
            })
        },
    );
    let t0 = s.game_time();
    let p0 = s
        .view_of(morph)
        .projectiles
        .iter()
        .find(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ADAPTIVE_STRIKE)))
        .unwrap()
        .pos;
    s.advance(ms(100));
    let t1 = s.game_time();
    let p1 = s
        .view_of(morph)
        .projectiles
        .iter()
        .find(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ADAPTIVE_STRIKE)))
        .expect("projectile still in flight")
        .pos;
    let speed = (p1.x - p0.x).to_int() as f64 / (t1 - t0).as_secs_f64();
    assert!(
        (1050.0..=1250.0).contains(&speed),
        "Adaptive Strike projectile must travel at ~1150 u/s, got {speed:.1}"
    );

    let mark = s.checkpoint();
    s.hero(axe)
        .use_item_on("item_blink", blink_dest)
        .until_cast();
    s.advance(secs(1.0));
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::ADAPTIVE_STRIKE))
        .assert_none();
    assert!(s.view(axe).hp >= axe_hp_before);
}

/// S11-08: Attribute Shift (Strength) HP gain respects Eye of Skadi's -50% Health Restoration.
#[test]
fn morphling_attribute_shift_strength_respects_negative_health_restoration() {
    use bota_proto::AbilityId;
    use bota_proto::EffectId;
    use bota_proto::HeroId;
    use bota_proto::Vec2;
    use bota_testkit::ARENA_WEST;
    use bota_testkit::SeatSpec;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let measure = |with_skadi: bool| {
        let mut axe_spec = SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9500, 5000));
        if with_skadi {
            axe_spec = axe_spec.item("item_skadi");
        }
        let (mut s, [morph, axe]) = TestServer::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::MORPHLING)
                    .at(ARENA_WEST)
                    .level(8)
                    .learn(AbilityId::ATTRIBUTE_SHIFT_AGI, 4),
                axe_spec,
            ])
            .build();
        s.hold_and_disarm_all(&[morph], secs(20.0));
        if !with_skadi {
            s.hold_and_disarm_all(&[axe], secs(20.0));
        } else {
            s.hero(axe).at(Vec2::from_ints(8120, 5000)).hold();
            s.hero(axe).attack(morph);
            s.wait_for_effect(morph, EffectId::SKADI_SLOW, secs(2.0));
            s.hold_and_disarm_all(&[axe], secs(20.0));
            s.hero(axe).at(Vec2::from_ints(9500, 5000)).hold();
        }
        s.hero(morph).set_pools(30, 100);
        let hp_before = s.view(morph).hp;
        let str_before = s.view(morph).attributes.strength;
        let regen_per_sec = s.view(morph).hp_regen.to_int();
        s.hero(morph)
            .cast(AbilityId::ATTRIBUTE_SHIFT_STR)
            .until_cast();
        s.advance(secs(1.0));
        (
            s.view(morph).hp - hp_before - regen_per_sec,
            s.view(morph).attributes.strength - str_before,
        )
    };

    let (base_gain, base_str) = measure(false);
    let (skadi_gain, skadi_str) = measure(true);
    assert!(base_str.to_int() >= 10 && base_gain >= 200);
    assert_eq!(skadi_str, base_str);
    let pct = skadi_gain * 100 / base_gain;
    assert!(
        (47..=53).contains(&pct),
        "Skadi -50% restoration must cut Attribute Shift STR HP gain to ~50% (base={base_gain}, skadi={skadi_gain}, pct={pct}%)"
    );
}

/// H2-153: Strength shifted from Agility adds 20 points to both current and maximum HP.
#[test]
fn morphling_attribute_shift_adds_flat_hp_per_strength() {
    use bota_proto::AbilityId;
    use bota_proto::Fixed;
    use bota_proto::HeroId;
    use bota_testkit::Seat;
    use bota_testkit::TestServer;
    use bota_testkit::secs;

    let (mut s, [morph, _axe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(10)
            .learn(AbilityId::ATTRIBUTE_SHIFT_AGI, 4)
            .pools(20, 100),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let hp0 = s.view(morph).hp;
    let max0 = s.view(morph).max_hp;
    let strength0 = s.view(morph).attributes.strength;
    s.hero(morph)
        .cast(AbilityId::ATTRIBUTE_SHIFT_STR)
        .until_cast();
    s.wait_until(secs(2.0), "Morphling shifts +15 STR", |s| {
        s.view(morph).attributes.strength - strength0 >= Fixed::from_int(15)
    });

    let d_str = (s.view(morph).attributes.strength - strength0).to_int();
    let d_max = s.view(morph).max_hp - max0;
    let d_hp = s.view(morph).hp - hp0;
    assert_eq!(d_str, 15);
    assert_eq!(d_max, 15 * 20);
    assert!(
        d_hp >= d_max,
        "Morphling STR shift preserved HP% instead of flat +HP/STR: d_max={d_max}, d_hp={d_hp} (H2-153)"
    );
}
