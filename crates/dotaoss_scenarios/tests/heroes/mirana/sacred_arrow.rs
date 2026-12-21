//! Sacred Arrow (W) scenarios for Mirana.

use dotaoss_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, UnitKind,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{mirana_passive_vs_axe, mirana_vs_axe, use_bkb};

#[test]
fn mirana_sacred_arrow_all_ranks_distance_scaling_dispels_and_bkb() {
    // Sacred Arrow R1..R4:
    // mana: 90, cd: 19/18/17/16, base dmg: 60/160/260/360 + up to 180 bonus dmg at 1500u,
    // speed: 900, min_stun: 0.01s, max_stun: 2.3/3.2/4.1/5.0s, Strong Dispel only.
    // L10 Mirana max_mana = 543.
    // At 750u (half of 1500u -> +90 bonus dmg): raw = 150/250/350/450 -> on L1 Axe (0.7275): 109/182/255/327!
    let (mut s, [mirana, foe]) = mirana_vs_axe(10, &[], 750);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(mirana).max_mana.assert_eq(543);

    for (cd_s, exp_dmg) in [(19u64, 109i32), (18, 182), (17, 255), (16, 327)] {
        s.hero(mirana)
            .learn(Ab::SACRED_ARROW, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(mirana)
            .cast_on(Ab::SACRED_ARROW, arena_east(750))
            .until_cast();
        s.observe(mirana)
            .mana
            .assert_in(Interval::data("Sacred Arrow 90 mana from 543", 452..=457));
        s.observe(mirana)
            .ability(Ab::SACRED_ARROW)
            .cooldown
            .assert_in(Interval::data(
                "Sacred Arrow rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
        s.advance(1.1.s());
        s.observe(foe).stunned.assert_true();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SACRED_ARROW)
            .assert_in(Interval::data(
                "Sacred Arrow 750u Magical damage",
                (exp_dmg - 6)..=(exp_dmg + 6),
            ));
        // Clear stun before next rank
        s.hero(foe).dispel(true, false);
        s.advance(100.ms());
        s.observe(foe).stunned.assert_false();
    }

    // Distance scaling: close range (130u -> 360 + 15.6 = 375.6 -> ~273) vs max range (1550u -> 540 -> ~393, 5.0s stun)!
    s.hero(mirana).refresh_hero(true, true);
    s.hero(foe).at(arena_east(130)).hold().set_pools(100, 100);
    s.advance(100.ms());
    let m_close = s.checkpoint();
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, arena_east(400))
        .until_cast();
    s.advance(0.4.s());
    s.observe_damage_since(m_close, foe)
        .by_ability(Ab::SACRED_ARROW)
        .assert_in(Interval::data("R4 Sacred Arrow at 130u (~273)", 268..=279));

    // Max range (1550u, 1.72s flight): 540 raw -> ~393, 5.0s stun; Basic Dispel fails, Strong Dispel clears!
    s.hero(foe).dispel(true, false);
    s.hero(mirana).refresh_hero(true, true);
    s.hero(foe).at(arena_east(1550)).hold().set_pools(100, 100);
    s.advance(100.ms());
    let m_far = s.checkpoint();
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, arena_east(1550))
        .until_cast();
    s.advance(2.0.s());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_far, foe)
        .by_ability(Ab::SACRED_ARROW)
        .assert_in(Interval::data(
            "R4 Sacred Arrow at 1550u max range (~393)",
            388..=398,
        ));
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_true();
    // Still stunned at ~4.5s post-hit, unstunned past 5.0s!
    s.advance(4.1.s());
    s.observe(foe).stunned.assert_true();
    s.advance(1.1.s());
    s.observe(foe).stunned.assert_false();

    // BKB: takes reduced Magical damage (~131 at 750u) without stun!
    s.hero(mirana).refresh_hero(true, true);
    s.hero(foe).at(arena_east(750)).hold().set_pools(100, 100);
    s.advance(100.ms());
    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, arena_east(750))
        .until_cast();
    s.advance(1.1.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::SACRED_ARROW)
        .assert_in(Interval::data(
            "R4 Sacred Arrow at 750u vs BKB (~131)",
            126..=137,
        ));
}

#[test]
fn mirana_sacred_arrow_creep_instakill_and_fatal_bonds_zero_overkill() {
    // Non-ancient lane creep is instantly killed by Sacred Arrow via HP removal with 0 Fatal Bonds overkill!
    let (mut s, [mirana, warlock, axe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .level(7)
            .learn(Ab::SACRED_ARROW, 1),
        Seat::rad(HeroId::WARLOCK)
            .offset(0, 200)
            .level(7)
            .learn(Ab::FATAL_BONDS, 4),
        Seat::dire(HeroId::AXE)
            .offset(300, 150)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_lane_creep(
        mirana,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        arena_east(350),
    );
    s.unit(creep).stop();
    s.hero(warlock)
        .cast_on(Ab::FATAL_BONDS, creep)
        .until_effect(axe, Ef::FATAL_BONDS);
    s.hero(warlock).at(offset(ARENA_WEST, -250, 0)).hold();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, arena_east(350))
        .until_cast();
    s.advance(0.8.s());
    s.observe(creep).alive.assert_false();
    s.observe_damage_since(m, axe)
        .by_ability(Ab::FATAL_BONDS)
        .assert_eq(0);
}

#[test]
fn mirana_sacred_arrow_scepter_starstorm_and_l25r_triple_arrows() {
    // Scepter: primary arrow releases Starstorm (100% R4 = 300 -> ~218) on enemies within 500u along path,
    // AND releases 75% Starstorm (225 -> ~164) on the impact victim!
    // L25R TalentSlot::of::<7>(): fires +2 extra arrows at ±25°!
    // Place passerby north of flight path at (450, 350) (within 500u scepter_radius, outside 115u arrow width),
    // center target at (900, 0), and +25° side target at (700, 326) (tan(25°)*700 = 326)!
    let (mut s, [mirana, center, flanker]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .level(25)
            .skills(&[(Ab::STARFALL, 4), (Ab::SACRED_ARROW, 4)])
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::AXE)
            .east(900)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .offset(450, 240)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Scepter single arrow east toward center (900, 0):
    // - flanker at (450, 240) gets path Starstorm (300 raw -> ~219 on L1 Sven 16 INT -> 27% MR)!
    // - center at (900, 0) gets arrow + Scepter Starstorm (probe exact Starstorm total on center: 100%+75% = ~382 vs 75% = ~164)!
    let m1 = s.checkpoint();
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, arena_east(900))
        .until_cast();
    s.advance(1.6.s());
    s.observe_damage_since(m1, flanker)
        .by_ability(Ab::STARFALL)
        .assert_in(Interval::data(
            "Scepter path Starstorm hits passerby at 240u (~219)",
            214..=224,
        ));
    s.observe_damage_since(m1, center)
        .by_ability(Ab::STARFALL)
        .assert_in(Interval::data(
            "Scepter Starstorm on impact victim (probe 382 vs 164)",
            376..=388,
        ));

    // 2. Learn L25R TalentSlot::of::<7>() (+2 arrows at ±25°): place flanker at (550, 256) (tan(25°)*550 = 256) -> side arrow hits & stuns!
    s.hero(center).dispel(true, false).set_pools(100, 100);
    s.hero(flanker)
        .at(offset(ARENA_WEST, 550, 256))
        .hold()
        .set_pools(100, 100);
    s.hero(mirana)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.advance(100.ms());

    let m2 = s.checkpoint();
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, arena_east(900))
        .until_cast();
    s.advance(1.5.s());
    s.observe(flanker).stunned.assert_true();
    s.observe_damage_since(m2, flanker)
        .by_ability(Ab::SACRED_ARROW)
        .assert_in(Interval::data(
            "L25R +25 deg side arrow hits flanker at (550,256) (~316)",
            306..=328,
        ));
}

#[test]
#[ignore = "pv3 RED: Sacred Arrow snapshots Kaya spell amp at launch (dotaoss: 389; live Dota 7029: 367 dynamic at impact)"]
fn mirana_sacred_arrow_kaya_drop_mid_flight_is_dynamic() {
    // Probes whether Sacred Arrow evaluates Kaya (+6% spell amp) dynamically at impact or snapshots at launch!
    // L10 Mirana max_mana = 543 (+192 Kaya = 735). R4 arrow at 1200u (1.33s flight):
    // raw = 360 + 180*(1200/1500) = 504 -> on L1 Axe (0.7275): bare ~367, with Kaya (+6%) ~389!
    let (mut s, [mirana, foe]) = mirana_passive_vs_axe(10, &[(Ab::SACRED_ARROW, 4)], 1200);
    s.hero(mirana).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(mirana).max_mana.assert_eq(735);

    // Control: keeping Kaya -> ~389!
    let m_ctrl = s.checkpoint();
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, arena_east(1200))
        .until_cast();
    s.advance(1.6.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::SACRED_ARROW)
        .assert_in(Interval::data(
            "Control: Sacred Arrow R4 at 1200u with Kaya (~389)",
            384..=395,
        ));

    // Drop Kaya mid-flight -> probe ~367 dynamic vs ~389 snapshotted!
    s.hero(foe).dispel(true, false).set_pools(100, 100);
    s.hero(mirana).refresh_hero(true, true);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, arena_east(1200))
        .until_cast();
    s.hero(mirana)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(0.4.s());
    s.observe(mirana).max_mana.assert_eq(543);
    s.advance(1.4.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SACRED_ARROW)
        .assert_in(Interval::data(
            "Sacred Arrow after dropping Kaya mid-flight (live 367 vs dotaoss 389)",
            362..=373,
        ));
}
