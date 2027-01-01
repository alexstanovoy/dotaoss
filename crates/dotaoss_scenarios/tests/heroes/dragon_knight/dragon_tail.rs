//! Dragon Tail (W) ranks, melee splash, Wyrm's Wrath AoE, EDF ranged projectile, Linken's/Lotus, Blink disjoint, BKB (build 7029).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item,
};

use super::fx;

#[test]
fn dragon_tail_rank_sweep_mana_cd_damage_stun_duration_dispel_and_l15r_talent() {
    // Build 7029: mana 70/80/90/100, CD 16/14/12/10s, damage 60/90/120/150 Magical,
    // stun_duration 1.8/2.0/2.2/2.4s (+0.3s L15R -> 2.7s), Strong Dispel only (Basic Dispel does NOT remove!).
    // Dire L1 Lion (26.8% MR -> 0.732 mult): R1 44, R2 66, R3 88, R4 110.
    let (mut s, [dk, foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(15)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let ranks: [(i32, u64, u64, i32); 4] = [
        (70, 16, 1800, 44),
        (80, 14, 2000, 66),
        (90, 12, 2200, 88),
        (100, 10, 2400, 110),
    ];
    for (mana_cost, cd_secs, stun_ms, exp_dmg) in ranks {
        s.hero(dk)
            .learn(Ab::DRAGON_TAIL, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.set_mana(dk, 300);
        let m = s.checkpoint();
        s.hero(dk).cast_on(Ab::DRAGON_TAIL, foe).until_cast();
        s.observe(dk).mana.assert_in(Interval::data(
            "Dragon Tail mana cost",
            (300 - mana_cost - 1)..=(300 - mana_cost + 2),
        ));
        s.observe(dk)
            .ability(Ab::DRAGON_TAIL)
            .cooldown
            .assert_in(Interval::data(
                "Dragon Tail CD by rank",
                ((cd_secs * 1000) - 300).ms()..=(cd_secs * 1000).ms(),
            ));
        s.observe(foe).stunned.assert_true();
        s.observe_damage_since(m, foe)
            .by(Ab::DRAGON_TAIL)
            .assert_in(Interval::data(
                "Dragon Tail damage on L1 Lion",
                (exp_dmg - 2)..=(exp_dmg + 2),
            ));

        // Still stunned 250ms before end, unstunned 300ms after.
        s.advance((stun_ms - 250).ms());
        s.observe(foe).stunned.assert_true();
        s.advance(550.ms());
        s.observe(foe).stunned.assert_false();
    }

    // L15R (+0.3s stun -> 2.7s): still stunned at 2.5s, unstunned at 2.9s; Basic Dispel does NOT clear, Strong Dispel DOES!
    s.hero(dk)
        .talent("special_bonus_unique_dragon_knight_2")
        .refresh_hero(true, true);
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, foe).until_cast();
    s.advance(200.ms());
    s.basic_dispel_debuffs(foe);
    s.observe(foe).stunned.assert_true();
    s.advance(2.3.s()); // t=2.5s (> 2.4s base, < 2.7s L15R)
    s.observe(foe).stunned.assert_true();
    s.advance(450.ms());
    s.observe(foe).stunned.assert_false();

    s.hero(dk).refresh_hero(true, true);
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, foe).until_cast();
    s.strong_dispel_debuffs(foe);
    s.observe(foe).stunned.assert_false();
}

#[test]
fn dragon_tail_base_splash_wyrms_wrath_and_l25l_aoe() {
    // 1. Base splash (aoe = 50) without Wyrm's Wrath hits overlapping Phase Boots hero at 40u!
    let (mut s, [dk, primary, close_side, far_side]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(25)
            .skills(&[(Ab::DRAGON_TAIL, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .items([ItemId::HEART, ItemId::PHASE_BOOTS])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(120, 215)) // 215u from primary: outside L4 Wyrm's Wrath (198u), inside L25L (248u)!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Overlap close_side 40u north of primary using Phase Boots.
    s.hero(close_side)
        .use_item(ItemId::PHASE_BOOTS)
        .until_cast()
        .at(arena_offset(120, 40))
        .hold();
    let m0 = s.checkpoint();
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, primary).until_cast();
    s.observe_damage_since(m0, primary)
        .by(Ab::DRAGON_TAIL)
        .assert_in(Interval::data("Dragon Tail primary damage", 108..=112));
    s.observe_damage_since(m0, close_side)
        .by(Ab::DRAGON_TAIL)
        .assert_in(Interval::data(
            "Dragon Tail base 50 AoE splash without Wyrm's Wrath",
            108..=112,
        ));
    s.observe(close_side).stunned.assert_true();
    s.observe_damage_since(m0, far_side)
        .by(Ab::DRAGON_TAIL)
        .assert_eq(0);
    s.wait_status_end(primary, StatusFlags::STUNNED);

    // 2. Wyrm's Wrath L4 (+100 AoE -> 150 + 48 hulls = 198u): still misses far_side at 215u.
    s.hero(dk)
        .learn(Ab::WYRMS_WRATH, 4)
        .refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, primary).until_cast();
    s.observe_damage_since(m1, far_side)
        .by(Ab::DRAGON_TAIL)
        .assert_eq(0);
    s.wait_status_end(primary, StatusFlags::STUNNED);

    // 3. L25L (+50% Wyrm's Wrath -> +150 AoE -> 200 + 48 = 248u): hits & stuns far_side at 215u!
    s.hero(dk)
        .talent("special_bonus_unique_dragon_knight_wyrms_wrath_damage")
        .refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, primary).until_cast();
    s.observe_damage_since(m2, far_side)
        .by(Ab::DRAGON_TAIL)
        .assert_in(Interval::data(
            "Dragon Tail L25L Wyrm's Wrath AoE hits 215u",
            108..=112,
        ));
    s.observe(far_side).stunned.assert_true();
}

#[test]
fn wyrms_wrath_bonus_aoe_persists_through_break() {
    // Live Dota 7029: Break disables Wyrm's Wrath on-hit magic_damage (control 2: 0 dmg),
    // but does NOT disable Wyrm's Wrath bonus_aoe (Dragon Tail still splashes 215u for 109 dmg)!
    // dotaoss: stats/mod.rs gates bonus_aoe on !wearer.broken, dealing 0 dmg to far_side at 215u.
    let (mut s, [dk, primary, far_side]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(25)
            .skills(&[(Ab::DRAGON_TAIL, 4), (Ab::WYRMS_WRATH, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(120, 215)) // 215u from primary: requires Wyrm's Wrath L4+L25L (+150 AoE)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control 1 (before Break): learning L25L widens Dragon Tail to hit far_side at 215u for 109!
    s.hero(dk)
        .talent("special_bonus_unique_dragon_knight_wyrms_wrath_damage");
    let m_ctrl = s.checkpoint();
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, primary).until_cast();
    s.observe_damage_since(m_ctrl, far_side)
        .by(Ab::DRAGON_TAIL)
        .assert_eq(109);
    s.wait_status_end(far_side, StatusFlags::STUNNED);

    // Apply Break and verify Positive control 2: Break IS active and disables Wyrm's Wrath attack magic_damage (0)!
    s.hero(dk).refresh_hero(true, true).break_passives(4.s());
    s.advance(100.ms());
    let m_atk = s.checkpoint();
    s.hero(dk).attack(primary).until_hit_on(primary);
    s.hero(dk).hold();
    s.observe_damage_since(m_atk, primary)
        .by(Ab::WYRMS_WRATH)
        .assert_eq(0);

    // RED: while Broken, Wyrm's Wrath bonus_aoe STILL widens Dragon Tail to hit far_side at 215u for 109!
    let m_tail = s.checkpoint();
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, primary).until_cast();
    s.observe_damage_since(m_tail, far_side)
        .by(Ab::DRAGON_TAIL)
        .assert_eq(109);
}

#[test]
fn dragon_tail_edf_ranged_cast_range_projectile_blink_disjoint_linkens_lotus_and_bkb() {
    // Check EDF ranged Dragon Tail cast range (150 + 350 = 500u vs unwired dragon_cast_range!),
    // Linken's Sphere (blocks melee AND ranged), Lotus Orb (reflects), Blink disjoint of 1600-speed projectile,
    // and BKB (60% MR damage, stun suppressed).
    let (mut s, [dk, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[
                (Ab::DRAGON_TAIL, 4),
                (Ab::WYRMS_WRATH, 4),
                (Ab::ELDER_DRAGON_FORM, 3),
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items([
                ItemId::HEART,
                ItemId::LINKENS_SPHERE,
                ItemId::LOTUS_ORB,
                ItemId::BLINK_DAGGER,
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(460, 140)) // clear of east(460) so foe never overlaps bkb_foe!
            .level(1)
            .items([ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Linken's Sphere blocks melee Dragon Tail (0 dmg, not stunned).
    let m_lk = s.checkpoint();
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, foe).until_cast();
    s.observe_damage_since(m_lk, foe)
        .by(Ab::DRAGON_TAIL)
        .assert_eq(0);
    s.observe(foe).stunned.assert_false();

    // 2. Lotus Orb reflects melee Dragon Tail onto DK!
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(dk).refresh_hero(true, true);
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, foe).until_cast();
    s.observe(foe).stunned.assert_true();
    s.observe(dk).stunned.assert_true();
    s.wait_status_end(foe, StatusFlags::STUNNED);
    s.wait_status_end(dk, StatusFlags::STUNNED);

    // 3. Elder Dragon Form: ranged Dragon Tail reaches 460u without moving (cast range >= 500u)!
    s.hero(dk)
        .refresh_hero(true, true)
        .cast(Ab::ELDER_DRAGON_FORM)
        .until_cast();
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, bkb_foe).until_cast();
    s.observe(dk).pos.assert_eq(ARENA_WEST);
    s.advance(450.ms()); // 460 / 1600 = 0.29s flight
    s.observe(bkb_foe).stunned.assert_false();
    s.observe_damage_since(m_bkb, bkb_foe)
        .by(Ab::DRAGON_TAIL)
        .assert_in(Interval::data(
            "Ranged Dragon Tail BKB 60% MR damage",
            42..=46,
        ));

    // 4. Ranged Dragon Tail projectile (1600 speed) is disjointable by Blink Dagger!
    s.hero(foe).at(arena_east(460)).hold();
    s.hero(dk).refresh_hero(true, true);
    let m_blink = s.checkpoint();
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, foe).until_cast();
    s.advance(100.ms()); // mid-flight (290ms flight)
    s.hero(foe)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(1200))
        .until_cast();
    s.advance(500.ms());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_blink, foe)
        .by(Ab::DRAGON_TAIL)
        .assert_eq(0);
}

#[test]
fn dragon_tail_edf_cast_range_boundary_500_vs_650_probe() {
    // Unwired KV probe: DRAGON_KNIGHT_DRAGON_TAIL_V.dragon_cast_range = 150,
    // DRAGON_KNIGHT_ELDER_DRAGON_FORM_V.bonus_ability_cast_range = 350, base cast_range = 150.
    // Check on live Dota 7029: at 560u, does EDF DK cast Dragon Tail from ARENA_WEST (range 650?)
    // or walk forward (range 500)?
    let (mut s, [dk, foe]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::DRAGON_TAIL, 4), (Ab::ELDER_DRAGON_FORM, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(560)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(dk)
        .cast(Ab::ELDER_DRAGON_FORM)
        .until_cast()
        .face_toward(arena_east(560));
    s.hero(dk).cast_on(Ab::DRAGON_TAIL, foe).until_cast();
    // Probe: assert DK walked forward (500u range); live Dota 7029 will show exact pos_dist!
    s.observe(dk).pos.assert_outside(ARENA_WEST, fx(10));
}

#[test]
#[ignore = "pv3 RED: a Dragon Tail blocked by Linken's Sphere spares the units beside its target"]
fn dragon_tail_blocked_by_linkens_still_stuns_the_unit_beside_its_target() {
    let (mut s, [knight, blocker, neighbor]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::DRAGON_TAIL, 4), (Ab::WYRMS_WRATH, 4)]),
        Seat::dire(HeroId::SVEN)
            .east(140)
            .level(10)
            .item("item_sphere"),
        Seat::dire(HeroId::PUDGE).east(230).level(10),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let tail = s.checkpoint();
    s.hero(knight)
        .cast_on(Ab::DRAGON_TAIL, blocker)
        .until_cast();
    s.advance(200.ms());

    s.observe_damage_since(tail, blocker).assert_eq(0);
    s.observe(neighbor).stunned.assert_true();
    s.observe_damage_since(tail, neighbor)
        .assert_in(Interval::data(
            "150 magic damage on Pudge's resistance",
            105..=109,
        ));
}

#[test]
#[ignore = "pv3 RED: a ranged Dragon Tail blocked by Linken's Sphere spares the units beside its target"]
fn dragon_form_tail_blocked_by_linkens_still_stuns_the_unit_beside_its_target() {
    let (mut s, [dragon, blocker, neighbor]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT).level(18).skills(&[
            (Ab::DRAGON_TAIL, 4),
            (Ab::WYRMS_WRATH, 4),
            (Ab::ELDER_DRAGON_FORM, 3),
        ]),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(10)
            .item("item_sphere"),
        Seat::dire(HeroId::PUDGE).east(490).level(10),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(dragon).cast(Ab::ELDER_DRAGON_FORM).until_cast();
    s.advance(500.ms());

    let tail = s.checkpoint();
    s.hero(dragon)
        .cast_on(Ab::DRAGON_TAIL, blocker)
        .until_cast();
    s.advance(600.ms());

    s.observe_damage_since(tail, blocker).assert_eq(0);
    s.observe(neighbor).stunned.assert_true();
    s.observe_damage_since(tail, neighbor)
        .assert_in(Interval::data(
            "150 magic damage on Pudge's resistance",
            105..=109,
        ));
}
