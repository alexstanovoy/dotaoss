//! Starstorm (Q) scenarios for Mirana.

use dotaoss_proto::{AbilityId as Ab, DamageKind, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{mirana_passive_vs_axe, mirana_vs_axe, use_bkb};

#[test]
fn mirana_starstorm_all_ranks_mana_cd_timeline_talents_and_bkb() {
    // Starstorm R1..R4:
    // mana: 80/90/100/110, cd: 12s (-2s L10R TalentSlot::of::<1>() -> 10s),
    // primary dmg: 75/150/225/300 (+150 L20R TalentSlot::of::<5>() -> 450),
    // secondary dmg: 80% of primary (60/120/180/240; L20R 360),
    // primary lands at ~0.53s, secondary lands at ~1.33s.
    // L20 Mirana INT = 58 -> max_mana = 75 + 58*12 = 771.
    // L1 Axe (18 INT -> 27.25% MR -> 0.7275):
    //   R1: 55 + 44 = 99; R2: 109 + 87 = 196; R3: 164 + 131 = 295; R4: 218 + 175 = 393;
    //   L20R R4: 327 + 262 = 589; vs BKB (60% MR): 131 + 105 = 236!
    let (mut s, [mirana, foe]) = mirana_vs_axe(20, &[], 350);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(mirana).max_mana.assert_eq(771);

    for (mana, p_exp, total_exp) in [
        (80i32, 55i32, 99i32),
        (90, 109, 196),
        (100, 164, 295),
        (110, 218, 393),
    ] {
        s.hero(mirana)
            .learn(Ab::STARFALL, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(mirana).cast(Ab::STARFALL).until_cast();
        s.observe(mirana).mana.assert_in(Interval::data(
            "Starstorm mana remaining from 771",
            (771 - mana)..=(771 - mana + 5),
        ));
        s.observe(mirana)
            .ability(Ab::STARFALL)
            .cooldown
            .assert_in(Interval::data("Starstorm 12s CD", 11.8.s()..=12.0.s()));

        // Mid-beat 1 (t=0.25s): before primary meteor (0.53s) -> 0 damage!
        s.advance(250.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::STARFALL)
            .assert_eq(0);

        // Mid-beat 2 (t=0.85s): primary meteor landed, secondary (1.33s) not yet!
        s.advance(600.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::STARFALL)
            .assert_in(Interval::data(
                "Starstorm primary meteor only",
                (p_exp - 3)..=(p_exp + 3),
            ));

        // Mid-beat 3 (t=1.70s): both primary + secondary (80%) landed!
        s.advance(850.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::STARFALL)
            .assert_in(Interval::data(
                "Starstorm primary + 80% secondary total",
                (total_exp - 4)..=(total_exp + 4),
            ));
    }

    // L10R (-2s CD -> 10s) + L20R (+150 dmg -> 450 primary + 360 secondary) vs BKB (60% MR -> ~236)!
    s.hero(mirana)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    use_bkb(&mut s, foe);

    let m_bkb = s.checkpoint();
    s.hero(mirana).cast(Ab::STARFALL).until_cast();
    s.observe(mirana)
        .ability(Ab::STARFALL)
        .cooldown
        .assert_in(Interval::data(
            "L10R -2s Starstorm CD (10s)",
            9.7.s()..=10.0.s(),
        ));
    s.advance(1.7.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::STARFALL)
        .assert_in(Interval::data(
            "L20R Starstorm R4 primary+secondary vs BKB (~236)",
            231..=241,
        ));
}

#[test]
fn mirana_starstorm_aoe_gleipnir_retarget_on_death_and_caster_death() {
    // 1. Bare 675u AoE (+24 hull = 699u): misses at 720u; Gleipnir (+60 -> 735 + 24 = 759u) hits!
    // 2. When primary meteor kills closer enemy (axe at 120u), secondary meteor retargets to sven at 260u!
    // 3. When Mirana dies before meteors land, meteors STILL strike!
    let (mut s, [mirana, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA).level(10).learn(Ab::STARFALL, 4),
        Seat::dire(HeroId::AXE)
            .east(720)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(1200)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Bare 675u misses Axe at 720u; Gleipnir hits at 720u!
    let m0 = s.checkpoint();
    s.hero(mirana).cast(Ab::STARFALL).until_cast();
    s.advance(1.7.s());
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::STARFALL)
        .assert_eq(0);

    s.hero(mirana).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(mirana).cast(Ab::STARFALL).until_cast();
    s.advance(1.7.s());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::STARFALL)
        .assert_in(Interval::data(
            "Gleipnir 735u Starstorm hits Axe at 720u (primary+sec ~393)",
            388..=399,
        ));

    // 2. Retarget secondary meteor when primary kills closer Axe (1 HP at 150u -> Sven at 280u takes primary+sec ~393)!
    s.hero(mirana).refresh_hero(true, true);
    s.hero(axe).at(arena_east(150)).hold();
    s.hero(sven).at(arena_east(280)).hold().set_pools(100, 100);
    s.set_hp(axe, 1);
    s.advance(100.ms());

    let m2 = s.checkpoint();
    s.hero(mirana).cast(Ab::STARFALL).until_cast();
    s.advance(1.7.s());
    s.observe(axe).alive.assert_false();
    s.observe_damage_since(m2, sven)
        .by_ability(Ab::STARFALL)
        .assert_in(Interval::data(
            "Secondary Starstorm retargets to Sven after Axe dies (~393)",
            388..=399,
        ));

    // 3. Mirana dies immediately after casting Starstorm -> meteors STILL land on Sven!
    s.hero(mirana).refresh_hero(true, true);
    s.hero(sven).set_pools(100, 100);
    s.advance(100.ms());
    let m3 = s.checkpoint();
    s.hero(mirana).cast(Ab::STARFALL).until_cast();
    s.set_hp(mirana, 10);
    s.hit(sven, mirana, 500, DamageKind::Pure);
    s.wait_death(mirana);
    s.advance(1.7.s());
    s.observe_damage_since(m3, sven)
        .by_ability(Ab::STARFALL)
        .assert_in(Interval::data(
            "Starstorm still lands after Mirana dies (~393)",
            388..=399,
        ));
}

#[test]
fn mirana_starstorm_kaya_drop_mid_delay_is_dynamic() {
    // Probes whether Starstorm evaluates Kaya (+6% spell amp) dynamically at meteor impact or snapshots at cast!
    // L10 Mirana INT = 22 + 9*1.9 = 39.1 (floor 39) -> max_mana = 75 + 39*12 = 543 (+192 Kaya = 735).
    // R4 Starstorm (300 + 240 = 540 raw) on L1 Axe (0.7275): bare ~393, with Kaya (+6%) ~416!
    let (mut s, [mirana, foe]) = mirana_passive_vs_axe(10, &[(Ab::STARFALL, 4)], 350);
    s.hero(mirana).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(mirana).max_mana.assert_eq(735);

    // Control: keeping Kaya -> ~416!
    let m_ctrl = s.checkpoint();
    s.hero(mirana).cast(Ab::STARFALL).until_cast();
    s.advance(1.7.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::STARFALL)
        .assert_in(Interval::data(
            "Control: Starstorm R4 with Kaya (+6% -> 418 in both engines)",
            412..=421,
        ));

    // Drop Kaya right after casting Starstorm (before 0.53s primary and 1.33s secondary)!
    s.hero(mirana).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(mirana).cast(Ab::STARFALL).until_cast();
    s.hero(mirana)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(0.4.s());
    s.observe(mirana).max_mana.assert_eq(543);
    s.advance(1.5.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::STARFALL)
        .assert_in(Interval::data(
            "Starstorm after dropping Kaya mid-delay (live 394)",
            389..=398,
        ));
}

#[test]
#[ignore = "pv3 RED: Starstorm secondary meteor searches 675u at impact instead of hitting a target that blinked out 0.1s after cast: live act 394, dotaoss 219"]
fn starstorm_secondary_meteor_hits_a_target_that_blinks_away_after_cast() {
    // Once Starstorm's cast completes, a target that was inside the 675u radius still receives
    // BOTH the primary meteor (~218) AND the 80% secondary meteor (~175, total ~393) even if it
    // blinks out to 1200u 0.1s after the cast point.
    let (mut s, [mirana, foe]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA).level(10).learn(Ab::STARFALL, 4),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_blink"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: standing still inside 675u takes primary + secondary (~393).
    let m_ctrl = s.checkpoint();
    s.hero(mirana).cast(Ab::STARFALL).until_cast();
    s.advance(1.7.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::STARFALL)
        .assert_in(Interval::data(
            "Control: stationary Axe takes primary + secondary (~393)",
            388..=398,
        ));

    // Wait past Blink Dagger's 3.0s hero-damage lockout, then cast Starstorm and blink out 0.1s after cast.
    s.advance(3.2.s());
    s.hero(mirana).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(mirana).cast(Ab::STARFALL).until_cast();
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on("item_blink", arena_east(1200))
        .until_cast();
    s.advance(1.7.s());
    s.observe(foe)
        .pos
        .assert_outside(ARENA_WEST, super::fx(900));
    s.observe_damage_since(m, foe)
        .by_ability(Ab::STARFALL)
        .assert_in(Interval::data(
            "Axe blinking to 1200u 0.1s after cast still takes primary + secondary (~393)",
            388..=398,
        ));
}
