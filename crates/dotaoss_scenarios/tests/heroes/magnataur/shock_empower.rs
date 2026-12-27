//! Shockwave (`magnataur_shockwave`) and Empower (`magnataur_empower`) tests (7.42a build 7029).

use dotaoss_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn shockwave_ranks_pull_slow_dispel_bkb_gleipnir_l20r_and_l25r_return() {
    // Ranks 1..=4 vs L1 Pudge (MR 27%, mult 0.73):
    // - Damage [90, 160, 230, 300] -> [66, 117, 168, 219]; CD [13, 12, 11, 10]s; mana [85, 90, 95, 100].
    // - Pulls toward Magnus + -75% MS slow (basic-dispellable).
    // - BKB target still takes Magical dmg (300*0.73*0.40 = 88), NO pull, MS stays un-slowed (280).
    // - Gleipnir (+60 AoE) widens shock_width 200 -> 260 (hits side target at y=250; bare misses).
    // - L20R (+125 dmg -> 425 raw = 310.25 -> 310..311 per hit) + L25R return wave hits twice
    //   (620..622 total) and does NOT extend outgoing 1200u reach to hero at 1510u!
    let (mut s, [magnus, foe, side_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(25)
            .learn(Ab::SHOCKWAVE, 1),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item("item_black_king_bar")
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(400, 250)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE).east(1510),
    ])
    .passive()
    .build();

    // 1. Ranks 1..=4 damage, cooldown, pull, slow, and basic dispel.
    for (rank, expected_dmg, expected_cd_s) in
        [(1_u8, 66, 13_u64), (2, 117, 12), (3, 168, 11), (4, 219, 10)]
    {
        if rank > 1 {
            s.hero(magnus).learn(Ab::SHOCKWAVE, 1);
        }
        s.hero(magnus).refresh();
        s.hero(foe).at(arena_east(400)).refresh();
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(magnus)
            .cast_on(Ab::SHOCKWAVE, arena_east(400))
            .until_cast();
        s.observe(magnus)
            .ability(Ab::SHOCKWAVE)
            .cooldown
            .assert_eq(DurationExt::s(expected_cd_s));
        s.advance(600.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SHOCKWAVE)
            .assert_eq(expected_dmg);
        if rank == 4 {
            // Pull moved Pudge ~150u closer to Magnus (400 -> ~250u east of ARENA_WEST), slow active.
            s.observe(foe).pos.assert_within(
                arena_east(250),
                Interval::data(
                    "R4 Shockwave pulls Pudge ~150u closer (400 -> ~250u)",
                    fx(0)..=fx(30),
                ),
            );
            s.observe(foe)
                .has_effect(Ef::MAGNATAUR_SHOCKWAVE)
                .assert_true();
            // Bare 200u width + 24u hull = 224 < 250 -> side_foe missed!
            s.observe_damage_since(m, side_foe).total().assert_eq(0);
            // Lotus Orb basic dispel clears Shockwave slow.
            s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
            s.observe(foe)
                .has_effect(Ef::MAGNATAUR_SHOCKWAVE)
                .assert_false();
        }
    }

    // 2. Gleipnir (+60 AoE) widens shock_width 200 -> 260 (+24 hull = 284 >= 250) -> hits side_foe!
    s.hero(magnus).item("item_gungir").refresh();
    let m_gl = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_east(800))
        .until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_gl, side_foe)
        .by_ability(Ab::SHOCKWAVE)
        .assert_eq(219);

    // 3. BKB target takes Magical dmg (300*0.73*0.40 = 88), NO pull, MS remains un-slowed (280).
    s.advance(5.s()); // let Lotus Orb expire cleanly
    s.hero(foe).at(arena_east(400)).refresh();
    s.hero(magnus).refresh();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_east(400))
        .until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::SHOCKWAVE)
        .assert_eq(88);
    s.observe(foe).pos.assert_within(
        arena_east(400),
        Interval::data("BKB blocks Shockwave pull (0u moved)", fx(0)..=fx(5)),
    );
    s.observe(foe).move_speed.assert_eq(fx(280));

    // 4. L20R (+125 dmg -> 425 raw = 310.25 -> 310..311 each) + L25R return wave hits twice
    //    (620..622 total) & does NOT extend outgoing 1200u reach to far_foe at 1510u!
    s.advance(10.s()); // wait past 9s first-use BKB
    s.hero(foe).at(arena_east(400)).refresh();
    s.hero(magnus)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>()) // +125 Shockwave damage
        .talent(TalentSlot::of::<7>()) // Shockwave return wave (+200 bonus return distance)
        .refresh();
    let m_ret = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_east(800))
        .until_cast();
    s.advance(3.4.s());
    s.observe_damage_since(m_ret, foe)
        .by_ability(Ab::SHOCKWAVE)
        .assert_in(Interval::data(
            "L20R + L25R outgoing + returning Shockwave (2 * 310.25)",
            620..=622,
        ));
    s.observe_damage_since(m_ret, far_foe)
        .by_ability(Ab::SHOCKWAVE)
        .assert_eq(0);
}

#[test]
fn shockwave_applies_dormant_slow_debuff_during_bkb() {
    // Control: without BKB, Shockwave applies modifier_magnataur_shockwave (true in both engines).
    // During BKB: live Dota 7029 places dormant modifier_magnataur_shockwave (true, MS stays 280),
    // whereas dotaoss skips the debuff entirely (false).
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(10)
            .learn(Ab::SHOCKWAVE, 4),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Control without BKB: modifier applied and Pudge slowed.
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_east(400))
        .until_cast();
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::MAGNATAUR_SHOCKWAVE)
        .assert_true();

    // 2. Under BKB: modifier is still applied dormant (MS remains 280).
    s.advance(2.s());
    s.hero(foe).at(arena_east(400)).refresh();
    s.hero(magnus).refresh();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_east(400))
        .until_cast();
    s.advance(500.ms());
    s.observe(foe).move_speed.assert_eq(fx(280));
    s.observe(foe)
        .has_effect(Ef::MAGNATAUR_SHOCKWAVE)
        .assert_true();
}

#[test]
fn shockwave_kaya_backpack_mid_flight_spell_amp() {
    // Shockwave spell amp is read dynamically at impact on live Dota 7029:
    // - Control: carrying Kaya (+6% in 7.42a) at impact -> 300 * 1.06 * 0.73 = 232.14 -> 233 dmg.
    // - Backpacking Kaya mid-flight (before wave reaches Pudge at 900u, ~0.75s travel) -> 219 dmg.
    let (mut s, [magnus, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(10)
            .learn(Ab::SHOCKWAVE, 4)
            .item(ItemId::KAYA),
        Seat::dire(HeroId::PUDGE).east(900).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Control: Kaya carried through impact -> 233 dmg.
    let m_ctrl = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_east(900))
        .until_damage_on(foe);
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::SHOCKWAVE)
        .assert_eq(233);

    // 2. Backpack Kaya immediately after cast completes (mid-flight before 0.75s impact) -> 219 dmg!
    s.advance(1.5.s());
    s.hero(foe).at(arena_east(900)).refresh();
    s.hero(magnus).refresh();
    let m_bp = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_east(900))
        .until_cast();
    s.hero(magnus).backpack(ItemId::KAYA, 0);
    s.advance(1.2.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::SHOCKWAVE)
        .assert_eq(219);
}

#[test]
fn shockwave_ignores_linkens_and_lotus_and_slow_expires_after_1s() {
    // In Dota 7.42a, unit-targeted Shockwave is a linear wave and does NOT trigger Linken's Sphere
    // or Lotus Orb reflection; its slow lasts `basic_slow_duration` = 1.0s at R4.
    let (mut s, [magnus, foe_link, foe_lotus]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(10)
            .learn(Ab::SHOCKWAVE, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(0, 350)
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Unit-targeted Shockwave bypasses Linken's Sphere (hits for 213 dmg against +16 INT MR).
    let m_link = s.checkpoint();
    s.hero(magnus).cast_on(Ab::SHOCKWAVE, foe_link).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_link, foe_link)
        .by_ability(Ab::SHOCKWAVE)
        .assert_eq(213);

    // 2. Unit-targeted Shockwave is NOT reflected by Lotus Orb (0 dmg on Magnus).
    s.hero(magnus).refresh();
    s.hero(foe_lotus)
        .use_item_on(ItemId::LOTUS_ORB, foe_lotus)
        .until_cast();
    let m_lot = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, foe_lotus)
        .until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_lot, foe_lotus)
        .by_ability(Ab::SHOCKWAVE)
        .assert_eq(219);
    s.observe_damage_since(m_lot, magnus).total().assert_eq(0);

    // 3. Slow duration check: active at +0.4s after hit, expired +1.2s later.
    s.observe(foe_lotus)
        .has_effect(Ef::MAGNATAUR_SHOCKWAVE)
        .assert_true();
    s.advance(1.2.s());
    s.observe(foe_lotus)
        .has_effect(Ef::MAGNATAUR_SHOCKWAVE)
        .assert_false();
}

#[test]
fn empower_passive_self_bonus_is_not_breakable() {
    // Empower (`magnataur_empower`) is `always_on` on Magnus with +30% self_multiplier and is NOT
    // breakable in Dota 7.42a: under Silver Edge Break, Magnus keeps his passive Empower bonus damage
    // (live: 136 before and 136 during Break).
    let (mut s, [magnus, _]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).level(10).learn(Ab::EMPOWER, 4),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    // Control: before Break, passive R4 Empower (+52%) raises L10 Magnus attack_damage to 136..138.
    s.observe(magnus).attack_damage.assert_in(Interval::data(
        "L10 Magnus pre-Break passive R4 Empower attack_damage (live 136)",
        136..=138,
    ));

    // Under Silver Edge Break (`broken = true`), passive self Empower stays active (135..140)!
    s.apply_silver_edge_break(magnus);
    s.observe(magnus).broken.assert_true();
    s.observe(magnus).attack_damage.assert_in(Interval::data(
        "Broken L10 Magnus retains unbreakable passive Empower (live 136)",
        135..=140,
    ));
}

#[test]
fn empower_ranks_passive_self_ally_cleave_gleipnir_and_rejections() {
    // Empower (`magnataur_empower`):
    // - Active cast on allied hero (CD 8s, mana 75): grants +40% base dmg (`Ef::MAGNATAUR_EMPOWER`),
    //   pierces ally BKB, and grants 40% melee cleave.
    // - Passive self melee cleave (52%) hits creep behind primary target, and Gleipnir (+60 AoE)
    //   extends cleave_distance 650 -> 710 (hits creep at 670u; bare misses; 730u misses both).
    // - Rejects self-cast and enemy-cast (asserted LAST).
    // Magnus starts at east(-350) so all creeps (-80, +320, +380) stand on wide-open arena ground.
    let (mut s, [magnus, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .east(-350)
            .level(10)
            .learn(Ab::EMPOWER, 4),
        Seat::rad(HeroId::SVEN)
            .offset(-350, 220)
            .level(10)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::PUDGE).east(-200).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Active cast on BKB'd ally pierces ally spell immunity and grants +40% base damage.
    // L10 Sven + BKB (+10 STR, +24 dmg): base 119 + 24 = 143 -> Empower +40% adds 40..41 -> 183..184.
    s.observe(ally).attack_damage.assert_eq(143);
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(magnus).cast_on(Ab::EMPOWER, ally).until_cast();
    s.observe(magnus)
        .ability(Ab::EMPOWER)
        .cooldown
        .assert_eq(8.s());
    s.observe(ally)
        .has_effect(Ef::MAGNATAUR_EMPOWER)
        .assert_true();
    s.observe(ally).attack_damage.assert_in(Interval::data(
        "L10 Sven + BKB + R4 Empower (+40% base dmg: 183..184)",
        183..=184,
    ));

    // 2. Melee cleave hits creep 270u ahead; bare misses 670u & 730u; Gleipnir hits 670u, misses 730u!
    let near_creep = s.spawn_demo_melee_creep(magnus, Team::Dire, arena_east(-80));
    let mid_creep = s.spawn_demo_melee_creep(magnus, Team::Dire, arena_east(320));
    let far_creep = s.spawn_demo_melee_creep(magnus, Team::Dire, arena_east(420));
    s.unit(near_creep).hold();
    s.unit(mid_creep).hold();
    s.unit(far_creep).hold();
    let m_bare = s.checkpoint();
    s.hero(magnus).attack(foe).until_damage_on(foe);
    s.hero(magnus).stop();
    s.observe_damage_since(m_bare, near_creep)
        .by_ability(Ab::EMPOWER)
        .assert_in(Interval::data(
            "Empower 52% cleave hits creep 270u ahead",
            45..=90,
        ));
    s.observe_damage_since(m_bare, mid_creep)
        .total()
        .assert_eq(0);
    s.observe_damage_since(m_bare, far_creep)
        .total()
        .assert_eq(0);

    // Equip Gleipnir (+60 AoE -> 710u cleave distance): now hits mid_creep 670u ahead, misses 730u!
    s.hero(magnus).item("item_gungir");
    s.advance(1.5.s());
    let m_gl = s.checkpoint();
    s.hero(magnus).attack(foe).until_damage_on(foe);
    s.hero(magnus).stop();
    s.observe_damage_since(m_gl, mid_creep)
        .by_ability(Ab::EMPOWER)
        .assert_in(Interval::data(
            "Gleipnir +60 AoE widens Empower cleave to hit 670u ahead",
            45..=95,
        ));
    s.observe_damage_since(m_gl, far_creep).total().assert_eq(0);

    // 3. Negative casts LAST: Empower refuses self-cast and enemy-cast.
    s.hero(magnus).refresh();
    s.hero(magnus)
        .try_cast_on(Ab::EMPOWER, magnus)
        .expect_any_rejected();
    s.hero(magnus)
        .try_cast_on(Ab::EMPOWER, foe)
        .expect_any_rejected();
}

#[test]
fn empower_manta_illusion_inherits_passive_empower_damage() {
    // A Manta illusion of Magnus shows the bonus damage of his passive R4 Empower on live Dota 7029
    // (194, like Magnus), and deals its base damage.
    let (mut s, [magnus, _]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(15)
            .learn(Ab::EMPOWER, 4)
            .item("item_manta"),
        Seat::dire(HeroId::PUDGE).east(400),
    ])
    .passive()
    .build();

    s.hero(magnus).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let illu = s.illusion(magnus, 0);
    // Control: real L15 Magnus + Manta + R4 Empower has attack_damage 194 in both engines.
    s.observe(magnus).attack_damage.assert_in(Interval::data(
        "Control: real L15 Magnus + Manta + R4 Empower attack_damage = 194",
        192..=196,
    ));
    s.observe(illu).attack_damage.assert_in(Interval::data(
        "Manta illusion shows passive Empower like Magnus",
        192..=196,
    ));
}

#[test]
fn reverse_polarity_l15r_ignores_enemy_illusions_and_is_basic_dispellable() {
    // Reverse Polarity L15R stats buff (`modifier_magnataur_reverse_polarity_stats`):
    // - Only real enemy heroes grant stacks (NOT Manta illusions: +14 STR -> +280 HP, not +840).
    // - Basic dispel (enemy Oracle Fortune's End) dispels the RP stats buff!
    let (mut s, [magnus, foe, oracle]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(15)
            .learn(Ab::REVERSE_POLARITY, 2)
            .talent(TalentSlot::of::<3>()), // +14 all stats per hero hit
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item("item_manta")
            .item(ItemId::HEART),
        Seat::dire(HeroId::ORACLE)
            .east(520)
            .level(7)
            .learn(Ab::FORTUNES_END, 4),
    ])
    .passive()
    .build();

    // Enemy Pudge uses Manta (1 real hero + 2 illusions inside 430u; Oracle at 470u is outside
    // 430 + 24 = 454u): RP counts ONLY 1 real hero (+14 STR -> +280 max HP: 1540 -> 1820)!
    // L15 Magnus STR 24 + 14*3.1 = 67.4 -> 67 -> 200 + 67*20 = 1540 HP.
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(200.ms());
    s.observe(magnus).max_hp.assert_eq(1540);
    s.hero(magnus).cast(Ab::REVERSE_POLARITY).until_cast();
    s.observe(magnus)
        .has_effect(Ef::MAGNATAUR_RP_STATS)
        .assert_true();
    s.observe(magnus).max_hp.assert_eq(1820);

    // Oracle Fortune's End (stop after 100ms to release channelled dispel projectile) dispels RP stats!
    s.hero(oracle)
        .cast_on(Ab::FORTUNES_END, magnus)
        .until_cast();
    s.advance(100.ms());
    s.hero(oracle).stop();
    s.advance(1.2.s());
    s.observe(magnus)
        .has_effect(Ef::MAGNATAUR_RP_STATS)
        .assert_false();
}

#[test]
fn empower_cleave_is_not_breakable() {
    // Live Dota 7029: Magnus cleaves with his passive Empower while broken as he does unbroken
    // (61 and 59 on the one behind), just as he keeps its damage.
    let (mut s, [magnus, front, behind]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).level(10).learn(Ab::EMPOWER, 4),
        Seat::dire(HeroId::LION).east(120).item(ItemId::HEART),
        Seat::dire(HeroId::LION).east(260).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(magnus).break_passives(5.s());
    s.advance(100.ms());
    s.observe(magnus).broken.assert_true();
    let m = s.checkpoint();
    s.hero(magnus).attack(front).until_damage_on(front);
    s.hero(magnus).stop();
    s.observe_damage_since(m, behind)
        .by_ability(Ab::EMPOWER)
        .assert_in(Interval::data(
            "52% cleave of a broken Magnus on L1 Lion (live 59..63)",
            55..=66,
        ));
}

#[test]
#[ignore = "pv3 RED: Shockwave flies too slowly: 22 frames in, hit at 1150 units live true, Rust \
            false"]
fn shockwave_reaches_an_enemy_1150_units_away_within_22_frames() {
    // The wave crosses the 600 units between two enemies in 13 frames, so it is 200 units short of
    // one at 1150 after about 20; at `shock_speed` 1200 it would need 24.
    let (mut s, [magnus, near, far]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(10)
            .learn(Ab::SHOCKWAVE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(550).held().no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(1150).held().no_auto_attack(),
    ])
    .build();
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_east(1150))
        .until_cast();
    s.advance(733.ms());
    // Control: the wave has hit the enemy on its way.
    s.observe(near)
        .has_effect(Ef::MAGNATAUR_SHOCKWAVE)
        .assert_true();
    s.observe(far)
        .has_effect(Ef::MAGNATAUR_SHOCKWAVE)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Shockwave travel distance ignores cast_range_bonus from Aether Lens (live act: 1460u damage=219; dotaoss SOFT: damage_taken.magnataur_shockwave=0)"]
fn shockwave_travel_range_scales_with_aether_lens() {
    // Shockwave travels 1200u bare (width 200u reaches ~1424u); Aether Lens (+200 cast range)
    // extends its travel distance to 1400u, hitting an enemy at 1460u east.
    let (mut s, [magnus, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR)
            .level(18)
            .learn(Ab::SHOCKWAVE, 4),
        Seat::dire(HeroId::AXE).east(1100).items([ItemId::HEART; 2]),
        Seat::dire(HeroId::AXE).east(1460).items([ItemId::HEART; 2]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control without Aether Lens: aim east at 400u (within bare cast range so Magnus does not
    // walk forward) -> hits near_foe (1100u) and misses far_foe (1460u).
    let m0 = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_east(400))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m0, near_foe)
        .by_ability(Ab::SHOCKWAVE)
        .assert_in(Interval::data(
            "Control: bare R4 Shockwave hits 1100u",
            205..=225,
        ));
    s.observe_damage_since(m0, far_foe)
        .by_ability(Ab::SHOCKWAVE)
        .assert_eq(0);

    // With Aether Lens (+200 cast range), Shockwave aimed at 400u reaches far_foe at 1460u.
    s.hero(magnus)
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(magnus)
        .cast_on(Ab::SHOCKWAVE, arena_east(400))
        .until_cast();
    s.advance(1.7.s());
    s.observe_damage_since(m1, far_foe)
        .by_ability(Ab::SHOCKWAVE)
        .assert_in(Interval::data(
            "R4 Shockwave + Aether Lens hits 1460u",
            205..=225,
        ));
}

#[test]
fn empower_can_target_allied_summons() {
    // Magnus can cast Empower on allied player summons (such as Nature's Prophet Treants).
    let (mut s, [magnus, np, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).level(10).learn(Ab::EMPOWER, 4),
        Seat::rad(HeroId::FURION)
            .level(7)
            .east(200)
            .skills(&[(Ab::SPROUT, 1), (Ab::FORCE_OF_NATURE, 1)]),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Empower works on allied hero Nature's Prophet.
    s.hero(magnus).cast_on(Ab::EMPOWER, np).until_cast();
    s.observe(np)
        .has_effect(Ef::MAGNATAUR_EMPOWER)
        .assert_true();

    // Summon Treants via Sprout + Force of Nature and cast Empower on a Treant.
    s.hero(np).cast_on(Ab::SPROUT, arena_east(250)).until_cast();
    s.hero(np)
        .cast_on(Ab::FORCE_OF_NATURE, arena_east(250))
        .until_cast();
    let treant = s.summoned(np, Ab::FORCE_OF_NATURE, "npc_dota_furion_treant", 0);
    s.hero(magnus).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(magnus)
        .try_cast_on(Ab::EMPOWER, treant)
        .allow_rejected();
    s.advance(500.ms());
    s.observe(treant)
        .has_effect(Ef::MAGNATAUR_EMPOWER)
        .assert_true();
}

#[test]
fn empower_can_target_allied_siege_creeps() {
    // Magnus can cast Empower on both ordinary allied lane creeps (melee) and allied siege creeps
    // (`npc_dota_goodguys_siege`).
    let (mut s, [magnus, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).level(10).learn(Ab::EMPOWER, 4),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let ally_melee = s.spawn_demo_melee_creep(magnus, Team::Radiant, arena_east(180));
    let ally_siege = s.spawn_demo_lane_creep(
        magnus,
        Team::Radiant,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        arena_east(-180),
    );
    s.advance(100.ms());

    // Control: Empower succeeds on allied melee creep.
    s.hero(magnus).cast_on(Ab::EMPOWER, ally_melee).until_cast();
    s.observe(ally_melee)
        .has_effect(Ef::MAGNATAUR_EMPOWER)
        .assert_true();

    // Casting Empower on allied siege creep also succeeds on live Dota 7029.
    s.hero(magnus).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(magnus).cast_on(Ab::EMPOWER, ally_siege).until_cast();
    s.observe(ally_siege)
        .has_effect(Ef::MAGNATAUR_EMPOWER)
        .assert_true();
}

#[test]
fn empower_can_target_allied_spirit_bear() {
    // Magnus can cast Empower on an allied Lone Druid Spirit Bear (`UnitKind::CreepHero`),
    // granting `modifier_magnataur_empower` just like on allied heroes.
    let (mut s, [magnus, druid, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).level(10).learn(Ab::EMPOWER, 4),
        Seat::rad(HeroId::LONE_DRUID).level(1).east(180),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Empower works on allied Lone Druid himself.
    s.hero(magnus).cast_on(Ab::EMPOWER, druid).until_cast();
    s.observe(druid)
        .has_effect(Ef::MAGNATAUR_EMPOWER)
        .assert_true();

    // Summon Spirit Bear and cast Empower on it.
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).hold();
    s.hero(magnus).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(magnus)
        .try_cast_on(Ab::EMPOWER, bear)
        .allow_rejected();
    s.advance(500.ms());
    s.observe(bear)
        .has_effect(Ef::MAGNATAUR_EMPOWER)
        .assert_true();
}
