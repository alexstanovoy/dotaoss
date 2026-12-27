//! Legacy Morphling tests covering non-VScript features (`AbilityDraft`, planted trees,
//! `RejectReason::EmptySlot` queued toggle, HUD slot layout, Kez/Invoker/Puck/CM/Sniper/Shrapnel
//! Morph edge cases, and Scepter echo exclusions).

use dotaoss_proto::{
    AbilityId as Ab, AbilitySlot, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, Order,
    RejectReason, Target, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east};

use dotaoss_scenarios::helpers::{ad_duel, ally, arena_passive, dire, passive_vs_pudge, rad};

const FULL_MORPH_SKILLS: &[(Ab, u8)] = &[
    (Ab::WAVEFORM, 4),
    (Ab::ADAPTIVE_STRIKE, 4),
    (Ab::ATTRIBUTE_SHIFT_AGI, 4),
    (Ab::MORPH, 3),
];

const SVEN_SKILLS: &[(Ab, u8)] = &[(Ab::STORM_BOLT, 4), (Ab::GREAT_CLEAVE, 3), (Ab::WARCRY, 2)];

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
fn morphling_legacy_hud_slots_planted_tree_and_step_discretization() {
    let (s, [morph, _]) = passive_vs_pudge(HeroId::MORPHLING, 18, FULL_MORPH_SKILLS, 500);
    assert_eq!(
        s.view(morph).ability_bar(),
        [
            Ab::WAVEFORM,
            Ab::ADAPTIVE_STRIKE,
            Ab::EMPTY,
            Ab::ATTRIBUTE_SHIFT_AGI,
            Ab::ATTRIBUTE_SHIFT_STR,
            Ab::MORPH,
        ]
    );

    // Planted tree landing & exact step discretization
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
    s.wait_effect_end(morph, Ef::WAVEFORM);
    let steps = 700 * 30 / 1250;
    let x = ARENA_WEST.x + Fixed::from_ratio(1250, 30).mul_ratio(steps, 1);
    s.observe(morph).pos.assert_eq(Vec2 { x, y: ARENA_WEST.y });
}

#[test]
fn morphling_legacy_morph_refuses_ally_ad_draft_queued_empty_slot_and_donor_death() {
    // Refuses allied hero
    let (mut s, [morph, friend]) = TestServer::arena([
        rad(HeroId::MORPHLING, 18, &[(Ab::MORPH, 3)]),
        ally(HeroId::SVEN, 300, 12, SVEN_SKILLS),
    ])
    .passive()
    .build();
    s.hero(morph)
        .try_cast_on(Ab::MORPH, friend)
        .expect_rejected(RejectReason::WrongTargetKind);

    // Ability Draft Morph copies onto any hero
    let (mut s, [axe, foe]) = ad_duel(
        vec![Ab::WAVEFORM, Ab::HEX, Ab::MANA_DRAIN, Ab::MORPH],
        rad(HeroId::AXE, 6, &[(Ab::MORPH, 1)]),
        400,
        true,
    );
    morph_into(&mut s, axe, foe);
    assert!(s.view(axe).ability_bar().contains(&Ab::MORPH_REPLICATE));

    // Queued click on form slot refused after toggle
    let (mut s, [morph, sven]) = morph_vs(HeroId::SVEN, 12, SVEN_SKILLS, 500);
    morph_into(&mut s, morph, sven);
    s.hero(morph).move_to(arena_east(120));
    s.hero(morph).order_queued(Order::Cast {
        slot: AbilitySlot::of::<2>(),
        target: Target::None,
    });
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    assert_eq!(s.view(morph).ability_bar()[2], Ab::EMPTY);
    assert!((0..30).any(|_| s.step_orders_raw(&[&[], &[]])[0].contains(&RejectReason::EmptySlot)));

    // Morph outlives donor death
    let (mut s, [morph, sven]) = morph_vs(HeroId::SVEN, 12, SVEN_SKILLS, 500);
    morph_into(&mut s, morph, sven);
    s.hero(sven).suicide();
    s.wait_death(sven);
    assert_eq!(s.view(morph).ability_level(Ab::STORM_BOLT), Some(4));
}

#[test]
fn morphling_legacy_special_donors_innate_orbs_kez_companions_shard_range_and_charges() {
    // Copied Nyx innate held only while form worn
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
    morph_into(&mut s, morph, nyx);
    s.advance(0.1.s());
    s.expect_effect(morph, Ef::NYX_SCARAB_METABOLISM);
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    s.advance(0.1.s());
    s.expect_no_effect(morph, Ef::NYX_SCARAB_METABOLISM);

    // Invoker orbs cleared on revert
    let (mut s, [morph, invoker]) = morph_vs(
        HeroId::INVOKER,
        12,
        &[(Ab::QUAS, 3), (Ab::WEX, 3), (Ab::EXORT, 3)],
        500,
    );
    morph_into(&mut s, morph, invoker);
    s.hero(morph).cast(Ab::QUAS).until_cast();
    s.expect_effect(morph, Ef::INVOKER_QUAS_INSTANCE);
    s.wait_for_effect_end(morph, Ef::MORPH, 26.s());
    s.expect_no_effect(morph, Ef::INVOKER_QUAS_INSTANCE);

    // Kez Sai stance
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
    morph_into(&mut s, morph, kez);
    assert!(s.view(morph).ability_bar().contains(&Ab::FALCON_RUSH));
    s.expect_effect(morph, Ef::KEZ_SAI_STANCE);

    // Puck companion Jaunt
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

    // CM Shard ability copied only when Morphling owns Shard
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
        morph_into(&mut s, morph, cm);
        assert_eq!(
            s.view(morph).ability_bar().contains(&Ab::CRYSTAL_CLONE),
            shard
        );
    }

    // Sniper base range copied without donor's Dragon Lance
    let (mut s, [morph, sniper]) = morph_vs(
        HeroId::SNIPER,
        10,
        &[(Ab::SHRAPNEL, 2), (Ab::HEADSHOT, 2), (Ab::TAKE_AIM, 1)],
        350,
    );
    let without_lance = s.view(sniper).attack_range;
    s.hero(sniper).item(ItemId::DRAGON_LANCE);
    morph_into(&mut s, morph, sniper);
    let agility = Fixed::from_ratio(330 + 42 * 17, 10);
    assert_eq!(
        s.view(morph).attack_range,
        without_lance + agility.mul_ratio(1, 4)
    );

    // Sniper Shrapnel spent charges remembered across revert & recast
    let (mut s, [morph, sniper]) = morph_vs(HeroId::SNIPER, 12, &[(Ab::SHRAPNEL, 4)], 400);
    s.hero(morph).item(ItemId::OCTARINE_CORE);
    morph_into(&mut s, morph, sniper);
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
}

#[test]
fn morphling_legacy_scepter_echo_exclusions_hex_duration_and_adaptive_proj_speed() {
    // Point-target Dragon Slave never echoed
    let (mut s, [morph, foe, lina]) = arena_passive([
        rad(HeroId::MORPHLING, 18, &[(Ab::MORPH, 3)]).scepter(),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::dire(HeroId::LINA)
            .offset(0, 300)
            .level(12)
            .learn(Ab::DRAGON_SLAVE, 4),
    ]);
    morph_into(&mut s, morph, lina);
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

    // Excluded spells (Charge / Enchant / Phantom Strike) stay on primary target
    let (mut s, [morph, target, bystander]) = TestServer::arena([
        rad(HeroId::MORPHLING, 6, &[(Ab::MORPH, 1)]).scepter(),
        Seat::dire(HeroId::ENCHANTRESS)
            .east(250)
            .learn(Ab::ENCHANT, 1),
        Seat::dire(HeroId::SVEN).offset(250, 280),
    ])
    .build();
    s.hero(morph)
        .cast_on(Ab::MORPH, target)
        .until_effect(morph, Ef::MORPH);
    s.hero(morph).cast_on(Ab::ENCHANT, target);
    s.wait_until(2.s(), "Enchant lands", |s| {
        s.view_of(morph)
            .seat_hero(target)
            .is_some_and(|u| u.has_effect(Ef::ENCHANT_SLOW))
    });
    s.assert_stays(1.5.s(), "Enchant never echoes onto bystander", |s| {
        !s.view_of(morph)
            .seat_hero(bystander)
            .is_some_and(|u| u.has_effect(Ef::ENCHANT_SLOW))
    });

    // Scepter echo Hex lasts 50% (1.6s vs 3.2s)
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
    s.wait_for_effect(axe, Ef::LION_VOODOO, 300.ms());
    assert_eq!(s.view(axe).effect_remaining(Ef::LION_VOODOO), Some(1.6.s()));

    // Adaptive Strike projectile speed check via projectiles view
    let (mut s, [morph, axe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).learn(Ab::ADAPTIVE_STRIKE, 1),
        Seat::dire(HeroId::AXE).east(550),
    ])
    .passive()
    .build();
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
    #[allow(clippy::float_arithmetic)]
    let speed = (p1.x - p0.x).to_int() as f64 / (t1 - t0).as_secs_f64();
    assert!((1050.0..=1250.0).contains(&speed));
}
