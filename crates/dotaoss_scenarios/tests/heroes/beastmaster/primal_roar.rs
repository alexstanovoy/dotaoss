//! Primal Roar (`beastmaster_primal_roar`) tests: all 3 ranks, BKB pierce (primary stun &
//! secondary slow/shove), primary strong dispel, secondary shove timeline & Gleipnir AoE,
//! haste buff on BM & summons, Linken's & Lotus, Phase Shift immunity, L15L cast range, L25L CD.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{axe_l1_bkb_magic, axe_l1_magic, bm_passive_vs_axe, fx, pudge_l1_magic};
use dotaoss_scenarios::helpers::ab_key;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::arena_offset;

#[test]
fn primal_roar_ranks_1_to_3_damage_stun_duration_mana_cd_and_l25l_talent() {
    // KV 7029 `beastmaster_primal_roar`:
    //   mana = 100 / 125 / 150, CD = 90 / 75 / 60 (L25L -20s -> 40s at R3)
    //   duration = 3.0 / 3.5 / 4.0s, damage & side_damage = 150 / 225 / 300 Magical
    //   movement_speed = +40% for 2.0s on BM & controlled units (305 * 1.4 = 427)
    // L18 BM INT = 16 + 17*1.9 = 48.3 -> 48 -> max_mana = 75 + 48*12 = 651.
    let (mut s, [bm, axe]) = bm_passive_vs_axe(18, &[(Ab::PRIMAL_ROAR, 1)], 400);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(bm).max_mana.assert_eq(651);

    for (rank, mana, cd, stun_s, raw) in [
        (1u8, 100, 90.0_f64, 3.0_f64, 150),
        (2, 125, 75.0, 3.5, 225),
        (3, 150, 60.0, 4.0, 300),
    ] {
        if rank > 1 {
            s.hero(bm).learn(Ab::PRIMAL_ROAR, 1);
            s.advance(100.ms());
        }
        s.hero(bm).refresh_hero(true, true);
        s.hero(axe).set_pools(100, 100);
        let m = s.checkpoint();
        s.hero(bm).cast_on(Ab::PRIMAL_ROAR, axe).until_cast();
        s.observe(bm).mana.assert_in(Interval::data(
            "L18 BM mana 651 - cast cost (+cast-point regen)",
            (651 - mana)..=(651 - mana + 2),
        ));
        s.observe(bm)
            .ability(Ab::PRIMAL_ROAR)
            .cooldown
            .assert_in(Interval::data(
                "Primal Roar rank CD",
                DurationExt::s(cd - 0.3)..=DurationExt::s(cd),
            ));
        s.observe_damage_since(m, axe)
            .by_ability(Ab::PRIMAL_ROAR)
            .assert_eq(axe_l1_magic(raw));
        s.observe(axe).stunned.assert_true();

        s.observe(bm)
            .has_effect(Ef::PRIMAL_ROAR_SPEED)
            .assert_true();
        s.observe(bm).move_speed.assert_eq(fx(427));

        s.advance(DurationExt::s(stun_s - 0.4));
        s.observe(axe).stunned.assert_true();
        s.observe(bm)
            .has_effect(Ef::PRIMAL_ROAR_SPEED)
            .assert_false();
        s.advance(0.7.s());
        s.observe(axe).stunned.assert_false();
    }

    // L25L (`special_bonus_unique_beastmaster_7`, -20s CD: 60s -> 40s).
    s.hero(bm)
        .level(25)
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true)
        .cast_on(Ab::PRIMAL_ROAR, axe)
        .until_cast();
    s.observe(bm)
        .ability(Ab::PRIMAL_ROAR)
        .cooldown
        .assert_in(Interval::data(
            "Primal Roar R3 with L25L -20s CD",
            39.7.s()..=40.0.s(),
        ));
}

#[test]
fn primal_roar_bkb_pierce_secondary_push_timeline_and_haste() {
    // Orient Primal Roar NORTH-SOUTH centered on the golden y=5000 line at x=+200:
    // BM at (200, -100), primary BKB Axe at (200, +100).
    // Secondary non-BKB Pudge at (230, 0) -> pushed +450u EAST to (680, 0)!
    // Secondary BKB Pudge at (170, 0) -> pushed -450u WEST to (-280, 0)!
    // Keep <= 5 heroes in arena so Dota's entity think order stays clean.
    let (mut s, [bm, ally, foe, sec, imm]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .offset(200, -100)
            .level(18)
            .skills(&[(Ab::PRIMAL_ROAR, 3), (Ab::SUMMON_RAZORBACK, 4)]),
        Seat::rad(HeroId::LION).offset(50, -100),
        Seat::dire(HeroId::AXE)
            .offset(200, 100)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).offset(230, 0).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(170, 0)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(bm).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summoned(bm, Ab::SUMMON_RAZORBACK, "npc_dota_beastmaster_boar", 0);
    s.unit(boar).at(offset(ARENA_WEST, -100, -100)).hold();
    s.hero(bm)
        .control(boar, dotaoss_proto::ControlKind::Disarm, 15.s());

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(imm).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();

    // Primary BKB'd Axe stunned + damaged (88); BM & Boar hasted, allied Lion NOT hasted.
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m, foe)
        .by_ability(Ab::PRIMAL_ROAR)
        .assert_eq(axe_l1_bkb_magic(300));
    s.observe(bm)
        .has_effect(Ef::PRIMAL_ROAR_SPEED)
        .assert_true();
    s.observe_unit(boar)
        .has_effect(Ef::PRIMAL_ROAR_SPEED)
        .assert_true();
    s.observe_unit(boar).move_speed.assert_eq(fx(490));
    s.observe(ally)
        .has_effect(Ef::PRIMAL_ROAR_SPEED)
        .assert_false();

    // Non-BKB secondary Pudge: damaged 219, slowed -60% (280 -> 112).
    s.observe_damage_since(m, sec)
        .by_ability(Ab::PRIMAL_ROAR)
        .assert_eq(pudge_l1_magic(300));
    s.observe(sec)
        .has_effect(Ef::PRIMAL_ROAR_SLOW)
        .assert_true();
    s.observe(sec).move_speed.assert_eq(fx(112));

    // BKB secondary Pudge: damaged 88 (BKB secondary slow is pinned in its own RED below).
    s.observe_damage_since(m, imm)
        .by_ability(Ab::PRIMAL_ROAR)
        .assert_eq(88);

    // Push timeline: 450u over 1.0s (30 ticks x 15u) perpendicular (+X for sec at x=230, -X for
    // imm at x=170). Landing windows allow one 15u push frame: batch-1 live lands exactly on the
    // 450u spot like dotaoss, batch-15 live runs land one frame (15u) further (think order).
    s.advance(0.3.s());
    s.observe(sec)
        .pos
        .assert_outside(offset(ARENA_WEST, 230, 0), fx(90));
    s.observe(imm)
        .pos
        .assert_outside(offset(ARENA_WEST, 170, 0), fx(90));
    s.advance(0.8.s());
    s.observe(sec).pos.assert_within(
        offset(ARENA_WEST, 680, 0),
        Interval::data(
            "secondary push 450u +X landing (+one 15u frame)",
            fx(0)..=fx(15),
        ),
    );
    s.observe(imm).pos.assert_within(
        offset(ARENA_WEST, -280, 0),
        Interval::data(
            "BKB secondary push 450u -X landing (+one 15u frame)",
            fx(0)..=fx(15),
        ),
    );
}

#[test]
fn primal_roar_secondary_slow_pierces_bkb() {
    // Primal Roar has SPELL_IMMUNITY_ENEMIES_YES, and its slow holds the immune Pudge beside the
    // primary target, too: -60%, 280 -> 112 MS. Control: the Pudge without BKB.
    let (mut s, [bm, primary, sec_plain, sec_bkb]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .offset(200, -100)
            .level(18)
            .learn(Ab::PRIMAL_ROAR, 3),
        Seat::dire(HeroId::AXE).offset(200, 100).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).offset(230, 0).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(170, 0)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(sec_bkb).use_item("item_black_king_bar").until_cast();
    s.observe(sec_bkb).debuff_immune.assert_true();

    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, primary).until_cast();
    s.observe(sec_plain).move_speed.assert_eq(fx(112));
    s.observe(sec_bkb).move_speed.assert_eq(fx(112));
}

#[test]
fn primal_roar_dispel_polarity_strong_vs_basic_and_status_resist() {
    let (mut s, [bm, foe, sec, ursa]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(18)
            .learn(Ab::PRIMAL_ROAR, 3),
        Seat::dire(HeroId::AXE).east(450).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(225, 30)
            .item(ItemId::HEART),
        Seat::dire(HeroId::URSA)
            .offset(-350, 0)
            .level(6)
            .learn(Ab::URSA_ENRAGE, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    s.observe(foe).stunned.assert_true();
    s.observe(sec)
        .has_effect(Ef::PRIMAL_ROAR_SLOW)
        .assert_true();
    s.observe(bm)
        .has_effect(Ef::PRIMAL_ROAR_SPEED)
        .assert_true();

    // Basic dispel does NOT remove primary stun, DOES remove secondary slow & BM's haste buff.
    s.dispel(foe, false, false);
    s.dispel(sec, false, false);
    s.dispel(bm, false, true);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(sec)
        .has_effect(Ef::PRIMAL_ROAR_SLOW)
        .assert_false();
    s.observe(bm)
        .has_effect(Ef::PRIMAL_ROAR_SPEED)
        .assert_false();

    // Strong dispel DOES remove primary stun.
    s.dispel(foe, true, false);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_false();

    // Ursa Enrage 50% status resist halves R3 4.0s stun to 2.0s.
    s.hero(bm).refresh_hero(true, true);
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, ursa).until_cast();
    s.observe(ursa).stunned.assert_true();
    s.advance(1.6.s());
    s.observe(ursa).stunned.assert_true();
    s.advance(0.7.s());
    s.observe(ursa).stunned.assert_false();
}

#[test]
fn primal_roar_linkens_blocks_primary_lotus_reflects_and_phase_shift_dodges_secondary() {
    let (mut s, [bm, foe, sec, puck]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(18)
            .learn(Ab::PRIMAL_ROAR, 3)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(400)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(200, 30)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUCK)
            .offset(200, -40)
            .level(7)
            .learn(Ab::PHASE_SHIFT, 4),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Linken's Sphere blocks Primal Roar completely.
    let m1 = s.checkpoint();
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::PRIMAL_ROAR)
        .assert_eq(0);
    s.observe_damage_since(m1, sec)
        .by_ability(Ab::PRIMAL_ROAR)
        .assert_eq(0);
    s.observe(bm)
        .has_effect(Ef::PRIMAL_ROAR_SPEED)
        .assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's 14s CD popped",
            13.0.s()..=14.0.s(),
        ));

    // 2. Lotus Orb reflects Primal Roar onto BM; Phase-shifted Puck along the path is untouched.
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(400));
    s.advance(200.ms());
    s.hero(bm).refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(puck).cast(Ab::PHASE_SHIFT).until_cast();
    s.advance(100.ms());
    s.observe(puck).invulnerable.assert_true();

    let m2 = s.checkpoint();
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(bm).stunned.assert_true();
    s.observe(foe)
        .has_effect(Ef::PRIMAL_ROAR_SPEED)
        .assert_true();
    s.observe_damage_since(m2, bm)
        .by_ability(Ab::PRIMAL_ROAR)
        .assert_in(Interval::data(
            "Reflected R3 Primal Roar on L18 BM",
            206..=208,
        ));
    s.observe_damage_since(m2, puck)
        .by_ability(Ab::PRIMAL_ROAR)
        .assert_eq(0);
    s.observe(puck)
        .has_effect(Ef::PRIMAL_ROAR_SLOW)
        .assert_false();
}

#[test]
fn primal_roar_cast_range_l15l_and_gleipnir_aoe_push() {
    // Part 1: L15L (+200 range: 600 -> 800) verified along open EAST line (750u).
    // Part 2: Check bare damage_radius (300u: hits inner at 260u, misses outer at 355u) and
    // Gleipnir AoE bonus (+75 on push_distance 450 -> 525 and damage_radius 300 -> 375).
    let (mut s, [bm, foe, inner, outer]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(15)
            .learn(Ab::PRIMAL_ROAR, 2),
        Seat::dire(HeroId::AXE).east(750).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(1100, 0)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(1200, 0)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Without L15L: casting on foe at 750u forces BM to walk east first.
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    s.observe(bm).pos.assert_outside(ARENA_WEST, fx(100));

    // With L15L: casts immediately from ARENA_WEST (0 movement) at 750u!
    s.advance(4.0.s());
    s.hero(bm)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    s.observe(bm).pos.assert_within(
        ARENA_WEST,
        Interval::data("L15L casts from 750u without moving", fx(0)..=fx(1)),
    );

    // Part 2: Bare Primal Roar NORTH-SOUTH over 600u: BM at (200, -300), foe at (200, +300).
    // `inner` at (230, 0) (30u east) is hit and pushed +450u -> (680, 0).
    // `outer` at (555, 0) (355u east) is outside bare 300u damage_radius -> untouched bare,
    // then hit and pushed +525u once Gleipnir widens damage_radius (300 -> 375) & push_distance (450 -> 525).
    s.advance(4.0.s());
    s.hero(bm)
        .at(offset(ARENA_WEST, 200, -300))
        .hold()
        .refresh_hero(true, true);
    s.hero(foe).at(offset(ARENA_WEST, 200, 300)).hold();
    s.hero(inner).at(offset(ARENA_WEST, 230, 0)).hold();
    s.hero(outer).at(offset(ARENA_WEST, 555, 0)).hold();
    s.advance(100.ms());

    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    s.observe(inner)
        .has_effect(Ef::PRIMAL_ROAR_SLOW)
        .assert_true();
    s.observe(outer)
        .has_effect(Ef::PRIMAL_ROAR_SLOW)
        .assert_false();
    s.advance(1.15.s());
    s.observe(inner).pos.assert_within(
        offset(ARENA_WEST, 680, 0),
        Interval::data(
            "bare 450u secondary push +X (+one 15u frame)",
            fx(0)..=fx(15),
        ),
    );

    // With Gleipnir (+75 AoE -> 525u): both engines move the pushed unit 30 ticks x floor(525/30) =
    // 17u = 510u (batch-1 live 510u exactly; batch-15 live adds one 17u frame -> 527u).
    // `inner` lands at 230 + 510 = 740, `outer` (355u lateral) is now hit and lands at 555 + 510 = 1065.
    s.advance(3.5.s());
    s.hero(inner).at(offset(ARENA_WEST, 230, 0)).hold();
    s.hero(outer).at(offset(ARENA_WEST, 555, 0)).hold();
    s.hero(bm).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    s.observe(outer)
        .has_effect(Ef::PRIMAL_ROAR_SLOW)
        .assert_true();
    s.observe_damage_since(m, outer)
        .by_ability(Ab::PRIMAL_ROAR)
        .assert_eq(pudge_l1_magic(225));
    s.advance(1.15.s());
    s.observe(inner).pos.assert_within(
        offset(ARENA_WEST, 230 + 510, 0),
        Interval::data(
            "Gleipnir push 30 x 17u = 510u +X on inner (+one 17u frame)",
            fx(0)..=fx(17),
        ),
    );
    s.observe(outer).pos.assert_within(
        offset(ARENA_WEST, 555 + 510, 0),
        Interval::data(
            "Gleipnir push 30 x 17u = 510u +X on outer (+one 17u frame)",
            fx(0)..=fx(17),
        ),
    );
}

#[test]
fn primal_roar_secondary_does_not_hit_beyond_primary_target_distance() {
    // Control: on a 200u cast (BM (200, -100) -> Axe (200, +100)), `near` at (230, 0) (30u lateral,
    // 104u from BM) is hit for 165 and slowed. `far` at (450, 0) (250u lateral, 269u from BM —
    // inside 300u damage_radius, but farther from BM than the 200u primary target) is untouched in
    // live Dota 7029 (0 damage, no slow).
    let (mut s, [bm, foe, near, far]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .offset(200, -100)
            .level(15)
            .learn(Ab::PRIMAL_ROAR, 2),
        Seat::dire(HeroId::AXE).offset(200, 100).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).offset(230, 0).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).offset(450, 0).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, foe).until_cast();
    // Control: `near` (104u from BM) is hit & slowed.
    s.observe(near)
        .has_effect(Ef::PRIMAL_ROAR_SLOW)
        .assert_true();
    s.observe_damage_since(m, near)
        .by_ability(Ab::PRIMAL_ROAR)
        .assert_eq(pudge_l1_magic(225));
    // `far` (250u lateral, 269u from BM > 200u cast distance) is untouched in live Dota 7029.
    s.observe(far)
        .has_effect(Ef::PRIMAL_ROAR_SLOW)
        .assert_false();
    s.observe_damage_since(m, far)
        .by_ability(Ab::PRIMAL_ROAR)
        .assert_eq(0);
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: of wolves under Beastmaster's command the one 900 units away was hastened, those 1000 and
/// more away were not.
#[test]
#[ignore = "pv3 RED: Primal Roar hastens the units of Beastmaster wherever they are"]
fn primal_roar_does_not_hasten_a_razorback_across_the_map() {
    let (mut s, [beastmaster, foe]) = arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(20)
            .learn(Ab::SUMMON_RAZORBACK, 4)
            .learn(ab_key("beastmaster_primal_roar"), 3),
        Seat::dire(HeroId::AXE).east(400).level(25),
    ]);
    s.hero(beastmaster).cast(Ab::SUMMON_RAZORBACK).until_cast();
    let boar = s.summons_of(beastmaster)[0];
    s.unit(boar).at(arena_offset(0, 2500));
    s.unit(boar).hold();
    s.hero(beastmaster)
        .cast_on(ab_key("beastmaster_primal_roar"), foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(beastmaster)
        .has_effect(Ef::PRIMAL_ROAR_SPEED)
        .assert_true();
    s.observe(boar)
        .has_effect(Ef::PRIMAL_ROAR_SPEED)
        .assert_false();
}

/// Tooltip: the roar "shoves open a path to its target" and damages "all units in the path". Live
/// Dota strikes up to half a cast's length behind Beastmaster as well: a bug, and not ours to have.
#[test]
#[ignore = "pv3 RED: Primal Roar strikes an enemy 200 behind Beastmaster, who is not on the path to its target"]
fn primal_roar_leaves_an_enemy_behind_beastmaster_alone() {
    let (mut s, [beastmaster, foe, beside, behind]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(15)
            .learn(Ab::PRIMAL_ROAR, 2),
        Seat::dire(HeroId::AXE).east(500).item("item_heart"),
        Seat::dire(HeroId::PUDGE)
            .offset(250, 100)
            .item("item_heart"),
        Seat::dire(HeroId::SVEN).east(-200).item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(beastmaster)
        .cast_on(Ab::PRIMAL_ROAR, foe)
        .until_cast();
    s.observe(beside)
        .has_effect(Ef::PRIMAL_ROAR_SLOW)
        .assert_true();
    s.observe(behind)
        .has_effect(Ef::PRIMAL_ROAR_SLOW)
        .assert_false();
}
