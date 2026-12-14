//! Morphling (`npc_dota_hero_morphling`) Dota 7.42a end-to-end tests.

use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId,
    Inflictor, ItemId, Order, RejectReason, StatusFlags as Sf, Target, Vec2,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east};

use super::{ad_duel, ally, arena_passive, cast_dmg, dire, passive_vs_pudge, rad};

const FULL_MORPH_SKILLS: &[(Ab, u8)] = &[
    (Ab::WAVEFORM, 4),
    (Ab::ADAPTIVE_STRIKE, 4),
    (Ab::ATTRIBUTE_SHIFT_AGI, 4),
    (Ab::MORPH, 3),
];

const SVEN_SKILLS: &[(Ab, u8)] = &[(Ab::STORM_BOLT, 4), (Ab::GREAT_CLEAVE, 3), (Ab::WARCRY, 2)];

fn morph_duel(dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::MORPHLING, 18, FULL_MORPH_SKILLS, dx)
}

fn morph_vs(
    donor: HeroId,
    donor_lvl: u8,
    donor_skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    arena_passive([
        rad(HeroId::MORPHLING, 18, FULL_MORPH_SKILLS),
        dire(donor, dx, donor_lvl, donor_skills),
    ])
}

fn morph_into(s: &mut TestServer, morph: SeatHandle, donor: SeatHandle) {
    s.hero(morph).cast_on(Ab::MORPH, donor).until_cast();
}

#[test]
fn hud_matches_oracle_b17_within_the_wire_bound() {
    let (s, [morph, _]) = morph_duel(500);
    let shown = s.view(morph).ability_bar();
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
    assert!(shown.len() <= dotaoss_proto::game_limits::MAX_ABILITY_SLOTS);
}

#[test]
fn waveform_carries_an_invulnerable_morphling_through_the_enemy() {
    let (mut s, [morph, foe]) = morph_duel(400);
    let to = s.view(foe).pos + Vec2::from_ints(300, 0);
    let amounts = s
        .measure(morph, |s| {
            s.hero(morph).cast_on(Ab::WAVEFORM, to);
            s.wait_effect(morph, Ef::WAVEFORM);
            s.expect_status(morph, Sf::INVULNERABLE);
            s.wait_effect_end(morph, Ef::WAVEFORM);
        })
        .damaged(foe)
        .by_ability(Ab::WAVEFORM)
        .amounts();
    // Dota 7.42a build 6997: Waveform ends on the last complete step inside the 700-unit aim
    // (`floor(700 * 30 / 1250) = 16` steps of `1250 / 30` units).
    let expected = ARENA_WEST
        + Vec2 {
            x: Fixed::from_ratio(1250, 30).mul_ratio(16, 1),
            y: Fixed::ZERO,
        };
    assert!(s.view(morph).pos == expected && amounts == [219]);
}

#[test]
fn waveform_into_the_forest_lands_on_the_nearest_clear_spot() {
    let (mut s, [morph, _]) = passive_vs_pudge(HeroId::MORPHLING, 1, &[(Ab::WAVEFORM, 1)], 2000);
    let tree = arena_east(400);
    s.plant_tree(morph, tree);
    s.hero(morph)
        .at(ARENA_WEST)
        .hold()
        .refresh_hero(true, true)
        .cast_on(Ab::WAVEFORM, tree);
    s.wait_effect(morph, Ef::WAVEFORM);
    s.wait_effect_end(morph, Ef::WAVEFORM);
    assert_ne!(s.view(morph).pos, tree);
    s.observe(morph).pos.assert_within(
        tree,
        dotaoss_testkit::Interval::data(
            "planted tree plus hero hull, rounded up to a walk cell",
            Fixed::ZERO
                ..=Fixed::from_int(
                    dotaoss_core::rules::TREE_RADIUS + dotaoss_core::rules::WALK_CELL_SIZE,
                ),
        ),
    );
}

#[test]
fn adaptive_strike_trades_damage_for_stun_with_the_attribute_balance() {
    let probe = |shift: Ab| {
        let (mut s, [morph, foe]) = morph_duel(500);
        s.hero(morph).cast(shift).until_cast();
        s.advance(2.5.s());
        s.hero(morph).cast(shift).until_cast();
        (
            cast_dmg(&mut s, morph, Ab::ADAPTIVE_STRIKE, foe, foe)[0],
            s.view(foe).effect_duration(Ef::STUNNED).unwrap_or_default(),
        )
    };
    let (agile_dmg, agile_stun) = probe(Ab::ATTRIBUTE_SHIFT_AGI);
    let (strong_dmg, strong_stun) = probe(Ab::ATTRIBUTE_SHIFT_STR);
    assert!(agile_dmg > strong_dmg && strong_stun > agile_stun);
}

#[test]
fn attribute_shift_moves_points_shifts_health_one_to_one_and_stops_at_one() {
    let (mut s, [morph, foe]) = morph_duel(2000);
    let (before, max0) = (s.view(morph).attributes, s.view(morph).max_hp);
    s.hero(foe)
        .damage_on(morph, (max0 / 2) as u16, DamageKind::Pure);
    let hp_before = s.view(morph).hp;
    let regen0 = s.view(morph).hp_regen;
    let start = s.game_time();

    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI).until_cast();
    s.advance(1.s());
    let after = s.view(morph).attributes;
    assert!(
        after.agility > before.agility
            && after.agility - before.agility == before.strength - after.strength
    );
    let expected_hp = hp_before - (max0 - s.view(morph).max_hp);
    // Strength decreases monotonically, so each frame's regen lies between
    // the two endpoint rates. The max HP loss itself is an integral change.
    let frames = dotaoss_scenarios::frames(s.game_time() - start);
    let lo = s.view(morph).hp_regen.mul_ratio(frames, 30).to_int();
    let hi = -(-regen0.mul_ratio(frames, 30)).to_int();
    assert!((lo..=hi).contains(&(s.view(morph).hp - expected_hp)));

    s.advance(6.s());
    assert!(s.view(morph).attributes.strength == Fixed::ONE && s.view(morph).hp >= 1);

    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR).until_cast();
    s.advance(1.s());
    assert!(s.view(morph).attributes.strength > Fixed::ONE);
    s.expect_no_effect(morph, Ef::ATTRIBUTE_SHIFT_AGI);
}

#[test]
fn only_aghanims_shard_lets_a_stunned_morphling_start_a_shift() {
    let (mut s, [morph, foe]) = morph_duel(2000);
    s.hero(foe).control(morph, ControlKind::Stun, 4.s());
    s.hero(morph)
        .try_cast(Ab::ATTRIBUTE_SHIFT_AGI)
        .allow_rejected();
    s.advance(0.1.s());
    s.expect_no_effect(morph, Ef::ATTRIBUTE_SHIFT_AGI);

    s.hero(morph)
        .shard()
        .cast(Ab::ATTRIBUTE_SHIFT_AGI)
        .until_cast();
    s.expect_effect(morph, Ef::ATTRIBUTE_SHIFT_AGI);
}

#[test]
fn morph_copies_svens_ranked_basics_and_keeps_morphlings_body() {
    let (mut s, [morph, sven]) = morph_vs(HeroId::SVEN, 12, SVEN_SKILLS, 500);
    s.hero(sven).learn(Ab::GODS_STRENGTH, 1);
    let (attrs0, hp0, mp0) = {
        let v = s.view(morph);
        (v.attributes, v.max_hp, v.max_mana)
    };

    morph_into(&mut s, morph, sven);
    let v = s.view(morph);
    let shown = v.ability_bar();
    assert_eq!(shown[..3], [Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY]);
    assert!(shown[5] == Ab::MORPH_REPLICATE && !shown.contains(&Ab::GODS_STRENGTH));
    assert_eq!(
        (
            v.ability_level(Ab::STORM_BOLT),
            v.ability_level(Ab::GREAT_CLEAVE),
            v.ability_level(Ab::WARCRY),
            v.attributes,
            v.max_hp,
            v.max_mana,
        ),
        (Some(4), Some(3), Some(2), attrs0, hp0, mp0)
    );
}

#[test]
fn the_toggle_trades_forms_keeping_each_forms_cooldowns() {
    let (mut s, [morph, sven]) = morph_vs(HeroId::SVEN, 12, SVEN_SKILLS, 300);
    morph_into(&mut s, morph, sven);
    s.hero(morph).cast_on(Ab::STORM_BOLT, sven).until_cast();
    let start = s.game_time();
    let bolt_cd0 = s.view(morph).ability_cooldown_remaining(Ab::STORM_BOLT);
    assert!(bolt_cd0 > 10.s());

    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    let own = s.view(morph).ability_bar();
    assert_eq!(
        (&own[..2], own[5]),
        (
            &[Ab::WAVEFORM, Ab::ADAPTIVE_STRIKE][..],
            Ab::MORPH_REPLICATE
        )
    );

    s.wait_ready(morph, Ab::MORPH_REPLICATE);
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    assert_eq!(s.view(morph).ability_bar()[0], Ab::STORM_BOLT);
    // Both toggles consume time on the copied ability's cooldown.
    let spent = bolt_cd0 - s.view(morph).ability_cooldown_remaining(Ab::STORM_BOLT);
    assert_eq!(
        dotaoss_scenarios::frames(spent),
        dotaoss_scenarios::frames(s.game_time() - start)
    );
}

#[test]
fn the_copied_innate_is_held_only_while_its_form_is_worn() {
    let (mut s, [morph, nyx]) = morph_vs(
        HeroId::NYX_ASSASSIN,
        12,
        &[
            (Ab::NYX_IMPALE, 4),
            (Ab::MIND_FLARE, 3),
            (Ab::SPIKED_CARAPACE, 2),
        ],
        500,
    );

    s.expect_no_effect(morph, Ef::NYX_SCARAB_METABOLISM);
    morph_into(&mut s, morph, nyx);
    s.advance(0.1.s());
    s.expect_effect(morph, Ef::NYX_SCARAB_METABOLISM);

    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    s.advance(0.1.s());
    assert_eq!(s.view(morph).ability_bar()[0], Ab::WAVEFORM);
    s.expect_no_effect(morph, Ef::NYX_SCARAB_METABOLISM);

    s.wait_ready(morph, Ab::MORPH_REPLICATE);
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    s.advance(0.1.s());
    assert_eq!(s.view(morph).ability_bar()[0], Ab::NYX_IMPALE);
    s.expect_effect(morph, Ef::NYX_SCARAB_METABOLISM);
}

#[test]
fn morph_reverts_cleanly_when_it_runs_out() {
    let (mut s, [morph, sven]) = morph_vs(HeroId::SVEN, 12, &[(Ab::STORM_BOLT, 4)], 500);
    morph_into(&mut s, morph, sven);
    assert_eq!(s.view(morph).ability_bar()[5], Ab::MORPH_REPLICATE);
    s.wait_for_effect_end(morph, Ef::MORPH, 26.s());
    let shown = s.view(morph).ability_bar();
    assert!(shown[5] == Ab::MORPH && !shown.contains(&Ab::STORM_BOLT));
}

#[test]
fn morph_reverts_on_death_without_leaking_copies() {
    let (mut s, [morph, sven]) = TestServer::arena([
        rad(HeroId::MORPHLING, 18, &[(Ab::MORPH, 3)]),
        dire(HeroId::SVEN, 500, 12, &[(Ab::STORM_BOLT, 4)]),
    ])
    .fixed_respawn(0.5.s())
    .passive()
    .build();

    morph_into(&mut s, morph, sven);
    assert!(s.view(morph).ability_bar().contains(&Ab::STORM_BOLT));
    s.hero(morph).suicide();
    s.wait_death(morph);
    s.wait_respawn(morph);
    let shown = s.view(morph).ability_bar();
    assert!(!shown.contains(&Ab::STORM_BOLT) && shown[5] == Ab::MORPH);
}

#[test]
fn a_queued_click_on_a_form_slot_is_refused_after_the_toggle() {
    let (mut s, [morph, sven]) = morph_vs(HeroId::SVEN, 12, SVEN_SKILLS, 500);
    morph_into(&mut s, morph, sven);
    assert_eq!(s.view(morph).ability_bar()[2], Ab::WARCRY);

    s.hero(morph).move_to(arena_east(120));
    s.hero(morph).order_queued(Order::Cast {
        slot: AbilitySlot(2),
        target: Target::None,
    });
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    assert_eq!(s.view(morph).ability_bar()[2], Ab::EMPTY);
    assert!((0..30).any(|_| s.step_orders_raw(&[&[], &[]])[0].contains(&RejectReason::EmptySlot)));
}

#[test]
fn the_waveform_range_talent_adds_250_to_its_cast_range() {
    let (mut s, [morph, _]) = morph_duel(2500);
    let start = s.view(morph).pos;
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, start + Vec2::from_ints(900, 0))
        .until_cast();
    s.wait_effect_end(morph, Ef::WAVEFORM);
    let base_dist = (s.view(morph).pos.x - start.x).to_int();

    s.hero(morph)
        .at(start)
        .hold()
        .level(25)
        .talent("special_bonus_unique_morphling_1")
        .refresh_hero(true, true)
        .cast_on(Ab::WAVEFORM, start + Vec2::from_ints(1150, 0))
        .until_cast();
    s.wait_effect_end(morph, Ef::WAVEFORM);
    assert!((s.view(morph).pos.x - start.x).to_int() >= base_dist + 200);
}

#[test]
fn the_morph_duration_talent_lengthens_the_form() {
    let (mut s, [morph, sven]) = morph_vs(HeroId::SVEN, 1, &[], 500);
    s.hero(morph)
        .level(25)
        .talent("special_bonus_unique_morphling_8")
        .cast_on(Ab::MORPH, sven)
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(morph).effect_duration(Ef::MORPH).expect("Morph"),
        36.s(),
        "Morph duration talent adds +12s"
    );
}

#[test]
fn a_drafted_morph_copies_onto_any_body() {
    let (mut s, [axe, foe]) = ad_duel(
        vec![Ab::WAVEFORM, Ab::HEX, Ab::MANA_DRAIN, Ab::MORPH],
        rad(HeroId::AXE, 6, &[(Ab::MORPH, 1)]),
        400,
        true,
    );
    morph_into(&mut s, axe, foe);
    let shown = s.view(axe).ability_bar();
    assert!(
        shown.contains(&Ab::MORPH_REPLICATE)
            && shown.len() <= dotaoss_proto::game_limits::MAX_ABILITY_SLOTS
    );
}

/// Dota 7.42a build 6997 refuses Morph on an allied hero.
#[test]
fn morph_refuses_an_allied_hero() {
    let (mut s, [morph, friend]) = TestServer::arena([
        rad(HeroId::MORPHLING, 18, &[(Ab::MORPH, 3)]),
        ally(HeroId::SVEN, 300, 12, SVEN_SKILLS),
    ])
    .passive()
    .build();
    s.hero(morph)
        .try_cast_on(Ab::MORPH, friend)
        .expect_rejected(RejectReason::WrongTargetKind);
}

#[test]
fn rank_four_attribute_shift_moves_exactly_sixteen_points_a_second() {
    let (mut s, [morph, _]) = morph_duel(2000);
    let before = s.view(morph).attributes.agility;
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI).until_cast();
    s.advance(1.s());
    assert_eq!(
        s.view(morph).attributes.agility - before,
        Fixed::from_int(16)
    );
}

#[test]
fn shifted_points_outlive_death_and_respawn() {
    let (mut s, [morph, _]) = TestServer::arena([
        rad(HeroId::MORPHLING, 18, &[(Ab::ATTRIBUTE_SHIFT_AGI, 4)]),
        Seat::dire(HeroId::PUDGE).east(2000),
    ])
    .fixed_respawn(0.5.s())
    .passive()
    .build();

    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI).until_cast();
    s.advance(1.5.s());
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI).until_cast();
    let before = s.view(morph).attributes;

    s.hero(morph).suicide();
    s.wait_death(morph);
    s.wait_respawn(morph);
    assert_eq!(s.view(morph).attributes, before);
    s.expect_effect(morph, Ef::ATTRIBUTE_SHIFT);
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI).until_cast();
    s.advance(67.ms());
    assert!(s.view(morph).attributes.agility - before.agility <= Fixed::from_int(2));
}

#[test]
fn ebb_and_flow_turns_agility_and_strength_into_range_speed_and_resistance() {
    let (mut s, [morph, cm]) = morph_vs(HeroId::CRYSTAL_MAIDEN, 7, &[(Ab::CRYSTAL_NOVA, 4)], 500);
    let v = s.view(morph);
    // Growth is quantized once in Q16.16, then applied for 17 level-ups.
    let agility = Fixed::from_int(33) + Fixed::from_ratio(42, 10).mul_ratio(17, 1);
    let strength = Fixed::from_int(16) + Fixed::from_ratio(28, 10).mul_ratio(17, 1);
    assert_eq!(v.attributes.agility, agility);
    assert_eq!(v.attributes.strength, strength);
    assert_eq!(
        v.attack_range,
        Fixed::from_int(350) + agility.mul_ratio(1, 4)
    );

    s.hero(cm).cast_on(Ab::CRYSTAL_NOVA, ARENA_WEST).until_hit();
    let ms_unbroken = s.view(morph).move_speed;
    s.break_passives(morph, 4.s());
    assert!(
        s.view(morph).attack_range == Fixed::from_int(350)
            && ms_unbroken > s.view(morph).move_speed + Fixed::from_int(15)
    );
}

#[test]
fn scepter_does_not_echo_a_copied_point_target_spell() {
    for scepter in [false, true] {
        let (mut s, [morph, foe, lina]) = arena_passive([
            rad(HeroId::MORPHLING, 18, &[(Ab::MORPH, 3)]),
            Seat::dire(HeroId::PUDGE).east(400),
            Seat::dire(HeroId::LINA)
                .offset(0, 300)
                .level(12)
                .learn(Ab::DRAGON_SLAVE, 4),
        ]);
        if scepter {
            s.hero(morph).scepter();
        }
        morph_into(&mut s, morph, lina);
        assert_eq!(s.view(morph).ability_bar()[0], Ab::DRAGON_SLAVE);
        let foe_pos = s.view(foe).pos;
        let amounts = s
            .measure(morph, |s| {
                s.hero(morph).cast_on(Ab::DRAGON_SLAVE, foe_pos).until_hit();
                s.advance(0.6.s());
            })
            .damaged(foe)
            .by_ability(Ab::DRAGON_SLAVE)
            .amounts();
        assert_eq!(amounts, [179]);
    }
}

#[test]
fn morphling_revert_clears_invoker_orbs() {
    let (mut s, [morph, invoker]) = morph_vs(
        HeroId::INVOKER,
        12,
        &[(Ab::QUAS, 3), (Ab::WEX, 3), (Ab::EXORT, 3)],
        500,
    );
    let before = s.view(morph).attributes;

    morph_into(&mut s, morph, invoker);
    assert_eq!(
        s.view(morph).ability_bar()[..3],
        [Ab::QUAS, Ab::WEX, Ab::EXORT]
    );
    for _ in 0..3 {
        s.hero(morph).cast(Ab::QUAS).until_cast();
    }
    s.expect_effect(morph, Ef::INVOKER_QUAS_INSTANCE);

    s.wait_for_effect_end(morph, Ef::MORPH, 26.s());
    for ef in [
        Ef::INVOKER_QUAS_INSTANCE,
        Ef::INVOKER_WEX_INSTANCE,
        Ef::INVOKER_EXORT_INSTANCE,
    ] {
        s.expect_no_effect(morph, ef);
    }
    assert_eq!(s.view(morph).attributes, before);
}

#[test]
fn morph_into_a_sai_kez_stands_in_the_sai_until_it_reverts() {
    let (mut s, [morph, kez]) = morph_vs(
        HeroId::KEZ,
        18,
        &[
            (Ab::ECHO_SLASH, 4),
            (Ab::GRAPPLING_CLAW, 4),
            (Ab::KAZURAI_KATANA, 4),
        ],
        500,
    );
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    assert!(s.view(kez).ability_bar().contains(&Ab::FALCON_RUSH));

    morph_into(&mut s, morph, kez);
    assert!(s.view(morph).ability_bar().contains(&Ab::FALCON_RUSH));
    s.expect_effect(morph, Ef::KEZ_SAI_STANCE);

    s.wait_for_effect_end(morph, Ef::MORPH, 26.s());
    s.expect_no_effect(morph, Ef::KEZ_SAI_STANCE);
}

#[test]
fn morph_into_a_katana_kez_stands_in_the_katana() {
    let (mut s, [morph, kez]) = morph_vs(
        HeroId::KEZ,
        18,
        &[
            (Ab::ECHO_SLASH, 4),
            (Ab::GRAPPLING_CLAW, 4),
            (Ab::KAZURAI_KATANA, 4),
        ],
        500,
    );
    morph_into(&mut s, morph, kez);
    assert!(s.view(morph).ability_bar().contains(&Ab::ECHO_SLASH));
    s.expect_no_effect(morph, Ef::KEZ_SAI_STANCE);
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
        let skills = [(basics[0], 1), (basics[1], 1), (basics[2], 1)];
        let (mut s, [morph, donor]) = morph_vs(hero, 12, &skills, 500);
        morph_into(&mut s, morph, donor);
        let shown = s.view(morph).ability_bar();
        assert!(
            shown[..3] == basics
                && shown.contains(&companion)
                && s.view(morph).ability_level(companion) == Some(1)
        );
        s.wait_for_effect_end(morph, Ef::MORPH, 26.s());
        assert!(!s.view(morph).ability_bar().contains(&companion));
    }
}

#[test]
fn a_morphed_jaunt_moves_morphling_to_his_orb() {
    let (mut s, [morph, puck]) = morph_vs(
        HeroId::PUCK,
        12,
        &[
            (Ab::ILLUSORY_ORB, 1),
            (Ab::WANING_RIFT, 1),
            (Ab::PHASE_SHIFT, 1),
        ],
        500,
    );
    morph_into(&mut s, morph, puck);
    let start = s.view(morph).pos;
    s.hero(morph)
        .cast_on(Ab::ILLUSORY_ORB, start + Vec2::from_ints(1500, 0))
        .until_cast();
    s.advance(0.4.s());
    s.hero(morph).cast(Ab::ETHEREAL_JAUNT).until_cast();
    assert!(!s.view(morph).pos.within(start, Fixed::from_int(150)));
}

#[test]
fn morph_copies_a_shard_ability_only_for_a_shard_morphling() {
    for shard in [false, true] {
        let (mut s, [morph, cm]) = morph_vs(
            HeroId::CRYSTAL_MAIDEN,
            12,
            &[(Ab::CRYSTAL_NOVA, 1), (Ab::FROSTBITE, 1)],
            500,
        );
        s.hero(cm).shard();
        if shard {
            s.hero(morph).shard();
        }
        assert_eq!(s.view(cm).ability_level(Ab::CRYSTAL_CLONE), Some(1));
        morph_into(&mut s, morph, cm);
        let shown = s.view(morph).ability_bar();
        assert!(
            shown[..2] == [Ab::CRYSTAL_NOVA, Ab::FROSTBITE]
                && shown.contains(&Ab::CRYSTAL_CLONE) == shard
        );
    }
}

#[test]
fn a_morph_outlives_its_donors_death_and_keeps_the_ranks_it_copied() {
    let (mut s, [morph, sven]) = morph_vs(HeroId::SVEN, 12, SVEN_SKILLS, 500);
    morph_into(&mut s, morph, sven);
    s.hero(sven).suicide();
    s.wait_death(sven);
    assert_eq!(
        (
            &s.view(morph).ability_bar()[..3],
            s.view(morph).ability_level(Ab::STORM_BOLT),
            s.view(morph).ability_level(Ab::WARCRY)
        ),
        (
            &[Ab::STORM_BOLT, Ab::GREAT_CLEAVE, Ab::WARCRY][..],
            Some(4),
            Some(2)
        )
    );
    s.wait_for_effect_end(morph, Ef::MORPH, 26.s());
    assert!(!s.view(morph).ability_bar().contains(&Ab::STORM_BOLT));
}

#[test]
fn morphling_revert_and_recast_preserve_spent_copied_charges() {
    let (mut s, [morph, sniper]) = morph_vs(HeroId::SNIPER, 12, &[(Ab::SHRAPNEL, 4)], 400);
    s.hero(morph).item(ItemId::OCTARINE_CORE);
    morph_into(&mut s, morph, sniper);
    assert_eq!(s.view(morph).ability_charges(Ab::SHRAPNEL), 3);

    s.advance(20.s());
    for dy in [-100, 0, 100] {
        s.hero(morph)
            .cast_on(Ab::SHRAPNEL, ARENA_WEST + Vec2::from_ints(300, dy))
            .until_cast();
    }
    assert_eq!(s.view(morph).ability_charges(Ab::SHRAPNEL), 0);
    s.wait_effect_end(morph, Ef::MORPH);
    s.wait_until(30.s(), "Octarine L3 Morph ready", |s| {
        s.view(morph).ability_ready(Ab::MORPH)
    });
    morph_into(&mut s, morph, sniper);
    assert!(s.view(morph).ability_charges(Ab::SHRAPNEL) < 3);

    s.wait_for_effect_end(morph, Ef::MORPH, 26.s());
    s.hero(morph).refresh_hero(true, true);
    morph_into(&mut s, morph, sniper);
    assert_eq!(s.view(morph).ability_charges(Ab::SHRAPNEL), 3);
}

#[test]
fn adaptive_strike_stun_attaches_under_immunity_without_knockback() {
    let (mut s, [morph, foe]) = morph_duel(150);
    s.hero(foe).spell_immune(3.s());
    let before = s.view(foe).pos;

    s.hero(morph).cast_on(Ab::ADAPTIVE_STRIKE, foe).until_hit();
    s.expect_effect(foe, Ef::STUNNED);
    s.expect_no_status(foe, Sf::STUNNED);
    assert_eq!(s.view(foe).pos, before);
}

#[test]
fn morph_copies_base_range_and_applies_take_aim_once() {
    let (mut s, [morph, sniper]) = morph_vs(
        HeroId::SNIPER,
        10,
        &[(Ab::SHRAPNEL, 2), (Ab::HEADSHOT, 2), (Ab::TAKE_AIM, 1)],
        350,
    );
    let without_lance = s.view(sniper).attack_range;
    s.hero(sniper).item(ItemId::DRAGON_LANCE);
    assert_eq!(
        s.view(sniper).attack_range,
        without_lance + Fixed::from_int(130)
    );

    morph_into(&mut s, morph, sniper);
    s.expect_effect(morph, Ef::MORPH);
    assert_eq!(s.view(morph).ability_level(Ab::TAKE_AIM), Some(1));
    // Ebb and Flow keeps one quarter of Morphling's agility as range.
    let agility = Fixed::from_int(33) + Fixed::from_ratio(42, 10).mul_ratio(17, 1);
    assert_eq!(
        s.view(morph).attack_range,
        without_lance + agility.mul_ratio(1, 4)
    );
}

#[test]
fn morphling_scepter_echoes_copied_unit_target_storm_hammer() {
    let (mut s, [morph, sven]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(18)
            .max_abilities()
            .scepter(),
        Seat::dire(HeroId::SVEN).east(400).level(18).max_abilities(),
    ])
    .build();
    s.hero(morph)
        .cast_on(Ab::MORPH, sven)
        .until_effect(morph, Ef::MORPH);
    let hits = s
        .measure(sven, |s| {
            s.hero(morph).cast_on(Ab::STORM_BOLT, sven).until_cast();
            s.advance(2.2.s());
        })
        .damaged(sven)
        .by_ability(Ab::STORM_BOLT)
        .count();
    assert_eq!(hits, 3);
}

#[test]
fn scepter_morph_keeps_excluded_spells_on_the_ordered_target() {
    for (donor, spell, effect, dist, window) in [
        (
            HeroId::SPIRIT_BREAKER,
            Ab::CHARGE_OF_DARKNESS,
            Some(Ef::CHARGE_OF_DARKNESS_TARGET),
            525,
            1.s(),
        ),
        (
            HeroId::ENCHANTRESS,
            Ab::ENCHANT,
            Some(Ef::ENCHANT_SLOW),
            250,
            2.s(),
        ),
        (
            HeroId::PHANTOM_ASSASSIN,
            Ab::PHANTOM_STRIKE,
            None,
            250,
            0.8.s(),
        ),
    ] {
        let (mut s, [morph, target, bystander]) = TestServer::arena([
            rad(HeroId::MORPHLING, 6, &[(Ab::MORPH, 1)]).scepter(),
            Seat::dire(donor).east(dist).learn(spell, 1),
            Seat::dire(HeroId::SVEN).offset(dist, 280),
        ])
        .build();
        s.hero(morph)
            .cast_on(Ab::MORPH, target)
            .until_effect(morph, Ef::MORPH);
        s.hero(morph).cast_on(spell, target);
        if let Some(mark) = effect {
            s.wait_until(window, "primary cast takes effect", |s| {
                s.view_of(morph)
                    .seat_hero(target)
                    .is_some_and(|u| u.has_effect(mark))
            });
            s.assert_stays(window, "excluded spell never echoes onto bystander", |s| {
                !s.view_of(morph)
                    .seat_hero(bystander)
                    .is_some_and(|u| u.has_effect(mark))
            });
        } else {
            s.wait_effect(morph, Ef::PHANTOM_STRIKE);
            let closer = |s: &TestServer| {
                let c = s.view(morph).pos;
                c.distance_squared(s.view(target).pos) < c.distance_squared(s.view(bystander).pos)
            };
            assert!(closer(&s));
            s.assert_stays(window, "Phantom Strike never echoes onto bystander", closer);
        }
    }
}

#[test]
fn scepter_morph_echo_hex_expires_before_the_primary_hex() {
    let (mut s, [morph, lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(18)
            .max_abilities()
            .scepter()
            .refresh(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .build();
    s.hero(morph)
        .cast_on(Ab::MORPH, lion)
        .until_effect(morph, Ef::MORPH);
    s.hero(morph)
        .cast_on(Ab::HEX, lion)
        .until_effect(lion, Ef::LION_VOODOO);
    assert_eq!(
        s.view(lion).effect_remaining(Ef::LION_VOODOO),
        Some(3.2.s())
    );
    s.advance(160.ms());
    assert_eq!(s.view(axe).effect_remaining(Ef::LION_VOODOO), None);
    s.wait_for_effect(axe, Ef::LION_VOODOO, 100.ms());
    assert_eq!(
        (
            s.view(lion).effect_remaining(Ef::LION_VOODOO),
            s.view(axe).effect_remaining(Ef::LION_VOODOO)
        ),
        (Some(3.s()), Some(1.6.s()))
    );
}

#[test]
fn morphling_waveform_overshoots_immediately_without_walking() {
    let (mut s, morph) = far_waveform();
    assert_eq!(s.view(morph).pos, ARENA_WEST);
    s.wait_effect_end(morph, Ef::WAVEFORM);
    assert!(s.view(morph).pos.x > ARENA_WEST.x);
}

fn far_waveform() -> (TestServer, SeatHandle) {
    let (mut s, [morph, _]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).learn(Ab::WAVEFORM, 1),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();

    let far_aim = arena_east(1400);
    s.hero(morph)
        .face_toward(far_aim)
        .at(ARENA_WEST)
        .hold()
        .cast_on(Ab::WAVEFORM, far_aim);
    s.wait_effect(morph, Ef::WAVEFORM);
    (s, morph)
}

/// Waveform moves for complete steps inside the cast range. At 1250 units/s and
/// 700 range that is floor(700 * 30 / 1250) steps. Dota 7.42a build 6997 also takes nine
/// steps for a 400-unit aim and thirteen for 570.
#[test]
fn dotaoss_bug_waveform_ends_on_the_last_complete_step_inside_range() {
    let (mut s, morph) = far_waveform();
    s.wait_effect_end(morph, Ef::WAVEFORM);
    let steps = 700 * 30 / 1250;
    let x = ARENA_WEST.x + Fixed::from_ratio(1250, 30).mul_ratio(steps, 1);
    s.observe(morph).pos.assert_eq(Vec2 { x, y: ARENA_WEST.y });
}

#[test]
#[allow(clippy::float_arithmetic)]
fn morphling_adaptive_strike_is_a_disjointable_tracking_projectile() {
    let (mut s, [morph, axe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).learn(Ab::ADAPTIVE_STRIKE, 1),
        Seat::dire(HeroId::AXE).east(550).item(ItemId::BLINK_DAGGER),
    ])
    .passive()
    .build();

    let blink_dest = arena_east(1500);
    s.hero(axe).face_toward(blink_dest).hold();
    let axe_hp_before = s.view(axe).hp;
    s.hero(morph)
        .face_toward(axe)
        .cast_on(Ab::ADAPTIVE_STRIKE, axe)
        .until_cast();
    let strike_proj = |s: &TestServer| {
        s.view_of(morph)
            .projectiles
            .iter()
            .find(|p| p.inflictor == Some(Inflictor::Ability(Ab::ADAPTIVE_STRIKE)))
            .map(|p| (p.pos, p.disjointable))
    };
    s.wait_until(0.5.s(), "Adaptive Strike projectile visible", |s| {
        strike_proj(s).is_some_and(|(_, disj)| disj)
    });
    let (t0, p0) = (s.game_time(), strike_proj(&s).unwrap().0);
    s.advance(100.ms());
    let (t1, p1) = (s.game_time(), strike_proj(&s).expect("in flight").0);
    let speed = (p1.x - p0.x).to_int() as f64 / (t1 - t0).as_secs_f64();
    assert!((1050.0..=1250.0).contains(&speed));

    s.measure(axe, |s| {
        s.hero(axe)
            .use_item_on(ItemId::BLINK_DAGGER, blink_dest)
            .until_cast();
        s.advance(1.s());
    })
    .damaged(axe)
    .by_ability(Ab::ADAPTIVE_STRIKE)
    .assert_none();
    assert!(s.view(axe).hp >= axe_hp_before);
}

#[test]
fn morphling_attribute_shift_strength_respects_negative_health_restoration() {
    let measure = |with_skadi: bool| {
        let mut axe_spec = Seat::dire(HeroId::AXE).east(1500);
        if with_skadi {
            axe_spec = axe_spec.item(ItemId::SKADI);
        }
        let (mut s, [morph, axe]) = TestServer::arena([
            rad(HeroId::MORPHLING, 8, &[(Ab::ATTRIBUTE_SHIFT_AGI, 4)]),
            axe_spec,
        ])
        .build();
        s.hold_and_disarm_all(&[morph], 20.s());
        if with_skadi {
            s.hero(axe).at(arena_east(120)).hold().attack(morph);
            s.wait_effect(morph, Ef::SKADI_SLOW);
            s.hold_and_disarm_all(&[axe], 20.s());
            s.hero(axe).at(arena_east(1500)).hold();
        } else {
            s.hold_and_disarm_all(&[axe], 20.s());
        }
        s.hero(morph).set_pools(30, 100);
        let (hp0, str0, regen) = {
            let v = s.view(morph);
            (v.hp, v.attributes.strength, v.hp_regen.to_int())
        };
        s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR).until_cast();
        s.advance(1.s());
        (
            s.view(morph).hp - hp0 - regen,
            s.view(morph).attributes.strength - str0,
        )
    };

    let (base_gain, base_str) = measure(false);
    let (skadi_gain, skadi_str) = measure(true);
    assert!(
        base_str.to_int() >= 10
            && base_gain >= 200
            && skadi_str == base_str
            // Two integral HP snapshots per measurement, with the initial
            // per-second regeneration removed. Skadi halves restoration.
            && skadi_gain == base_gain/2
    );
}

#[test]
fn morphling_attribute_shift_adds_flat_hp_per_strength() {
    let (mut s, [morph, _]) = TestServer::arena([
        rad(HeroId::MORPHLING, 10, &[(Ab::ATTRIBUTE_SHIFT_AGI, 4)]).pools(20, 100),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let (hp0, max0, strength0) = {
        let v = s.view(morph);
        (v.hp, v.max_hp, v.attributes.strength)
    };
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR).until_cast();
    s.wait_until(2.s(), "Morphling shifts +15 STR", |s| {
        s.view(morph).attributes.strength - strength0 >= Fixed::from_int(15)
    });

    let d_str = (s.view(morph).attributes.strength - strength0).to_int();
    let d_max = s.view(morph).max_hp - max0;
    assert_eq!((d_str, d_max), (15, 15 * 20));
    assert!(s.view(morph).hp - hp0 >= d_max);
}
