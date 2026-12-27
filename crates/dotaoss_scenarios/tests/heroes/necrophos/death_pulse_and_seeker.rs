//! Death Pulse (Q) and Shard Death Seeker (D) tests for Necrophos.

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn necrophos_death_pulse_rank_sweep_heal_kaya_locket_skadi_bkb_ally_and_talents() {
    // Death Pulse (Q): mana 115/130/145/160, CD 8/7/6/5s (-2.5s L25L `TalentSlot::of::<6>()` = 2.5s),
    // cast point 0s, radius 500 (+50 L20R `TalentSlot::of::<5>()` = 550), speed 400,
    // Magical dmg 100/160/220/280 (on L1 Sven 0.73x: 73/116.8/160.6/204.4; +Kaya 0.7738x: 216.7),
    // Heal 70/90/110/130 (+60 L15L `TalentSlot::of::<2>()` = 190; +Holy Locket 10% = 209; Skadi -50% halves heal).
    // Self heal fires on cast; ally & enemy projectiles fly at 400 u/s; heals BKB allies!
    let (mut s, [necro, ally, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(25)
            .skills(&[(Ab::DEATH_PULSE, 1)]),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(0, -240)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(280)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(530)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Rank sweep R1..R4: mana 115/130/145/160, CD 8/7/6/5s, self heal 70/90/110/130, dmg 73/117/161/204!
    for (rank, mana_cost, cd_ms, heal, exp_dmg) in [
        (1u8, 115, 8_000u64, 70, 73),
        (2, 130, 7_000, 90, 117),
        (3, 145, 6_000, 110, 161),
        (4, 160, 5_000, 130, 204),
    ] {
        if rank > 1 {
            s.hero(necro).learn(Ab::DEATH_PULSE, 1);
        }
        s.hero(necro).refresh_hero(true, true);
        s.set_hp(necro, 500);
        s.set_mana(necro, 400);
        let m = s.checkpoint();
        s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
        s.advance(100.ms());
        s.observe(necro).mana.assert_in(Interval::data(
            "Death Pulse mana 115/130/145/160",
            (400 - mana_cost - 2)..=(400 - mana_cost + 6),
        ));
        s.observe(necro)
            .ability(Ab::DEATH_PULSE)
            .cooldown
            .assert_in(Interval::data(
                "Death Pulse CD 8/7/6/5s minus 0.1s",
                (cd_ms - 350).ms()..=(cd_ms + 50).ms(),
            ));
        // Self heal on cast (+~0.8 regen in 100ms)!
        s.observe(necro).hp.assert_in(Interval::data(
            "Death Pulse self heal 70/90/110/130",
            (500 + heal - 2)..=(500 + heal + 6),
        ));
        // Flight to foe at 280u = 0.70s; check landed at +1.0s!
        s.advance(900.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::DEATH_PULSE)
            .assert_in(Interval::data(
                "Death Pulse dmg on L1 Sven (0.73x)",
                (exp_dmg - 2)..=(exp_dmg + 2),
            ));
        if rank == 4 {
            // Base 500u AoE misses edge_foe at 530u!
            s.observe_damage_since(m, edge_foe)
                .by_ability(Ab::DEATH_PULSE)
                .assert_eq(0);
        }
    }

    // L15L (+60 heal -> 190), L20R (+50 AoE -> 550u hits edge_foe at 530u), L25L (-2.5s CD -> 2.5s),
    // Kaya (+6% amp -> 217 dmg), Holy Locket (+10% heal -> 190 * 1.1 = 209 self & BKB ally heal)!
    s.hero(necro)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .item("item_kaya")
        .item("item_holy_locket")
        .refresh_hero(true, true);
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.set_hp(necro, 500);
    s.set_hp(ally, 300);
    let m2 = s.checkpoint();
    s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
    s.advance(100.ms());
    s.observe(necro)
        .ability(Ab::DEATH_PULSE)
        .cooldown
        .assert_in(Interval::data(
            "R4 + L25L -2.5s CD = 2.5s minus 0.1s",
            2200.ms()..=2500.ms(),
        ));
    s.observe(necro).hp.assert_in(Interval::data(
        "R4 + L15L (190) + Holy Locket (+10%) = 209 self heal",
        705..=716,
    ));
    // Wait 1.5s more (edge_foe at 530u takes 530/400 = 1.325s; ally at 240u takes 0.6s)!
    s.advance(1.5.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Death Pulse heals BKB ally by 209 (+~4 regen -> ~513)",
        504..=522,
    ));
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::DEATH_PULSE)
        .assert_in(Interval::data(
            "R4 + Kaya Death Pulse dmg = 216.7",
            214..=219,
        ));
    s.observe_damage_since(m2, edge_foe)
        .by_ability(Ab::DEATH_PULSE)
        .assert_in(Interval::data(
            "L20R +50 AoE (550u) hits edge_foe at 530u",
            214..=219,
        ));

    // Eye of Skadi (-50% restoration reduction) reduces Necro's self Death Pulse heal!
    // Drop Holy Locket so clean R4+L15L = 190 * 0.5 = 95!
    s.hero(necro).drop_item("item_holy_locket", ARENA_WEST);
    s.hero(foe).item("item_skadi");
    s.advance(100.ms());
    s.hero(foe).attack(necro).until_hit_on(necro);
    s.hero(foe).stop();
    s.hero(necro).refresh_hero(true, true);
    s.set_hp(necro, 500);
    s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
    s.advance(100.ms());
    s.observe(necro).hp.assert_in(Interval::data(
        "Skadi -50% halves R4+L15L Death Pulse self heal (190 -> ~95)",
        590..=604,
    ));
}

#[test]
fn necrophos_death_pulse_damages_bkb_enemy_with_reduced_mr() {
    // Under Dota 7.42a Debuff Immunity (BKB +60% MR -> 0.292x on L1 Sven):
    // Control: non-BKB Sven takes 204 dmg from R4 Death Pulse (280 * 0.73).
    // With BKB active: Death Pulse still fires and deals 280 * 0.292 = 81.8 dmg!
    let (mut s, [necro, foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(10)
            .skills(&[(Ab::DEATH_PULSE, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(240)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    let m0 = s.checkpoint();
    s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::DEATH_PULSE)
        .assert_in(Interval::data(
            "Control: non-BKB R4 Death Pulse = 204",
            202..=207,
        ));

    s.hero(necro).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m1 = s.checkpoint();
    s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::DEATH_PULSE)
        .assert_in(Interval::data(
            "BKB R4 Death Pulse: 280 * 0.292 = 81.8",
            80..=84,
        ));
}

#[test]
fn necrophos_shard_death_seeker_enemy_ally_root_linkens_lotus_and_corporeal_target() {
    // Shard unlocks Death Seeker (D): mana 160, CD 20s, cast point 0.2s, range 600, speed 1100,
    // Root disables cast (`ROOT_DISABLES`), Linken's blocks on impact, Lotus does NOT reflect,
    // casts on BOTH enemy and ally, Necro is invulnerable while flying, emits Death Pulse on arrival,
    // and in Dota 7.42a target stays corporeal (NOT ethereal!).
    let (mut s, [necro, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(12)
            .skills(&[(Ab::DEATH_PULSE, 4)]),
        Seat::rad(HeroId::SVEN).level(1).offset(0, -240),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_rod_of_atos")
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB),
    ])
    .passive()
    .build();

    // 1. Shard unlocks Death Seeker at level 1!
    s.hero(necro).shard();
    s.advance(100.ms());
    s.observe(necro)
        .ability(Ab::DEATH_SEEKER)
        .level
        .assert_eq(1);

    // 2. Root (Rod of Atos) prevents casting Death Seeker!
    s.hero(foe)
        .use_item_on("item_rod_of_atos", necro)
        .until_cast();
    s.advance(400.ms());
    s.observe(necro).rooted.assert_true();
    s.hero(necro)
        .try_cast_on(Ab::DEATH_SEEKER, foe)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(necro)
        .ability(Ab::DEATH_SEEKER)
        .cooldown
        .assert_eq(0.ms());
    s.observe(necro).invulnerable.assert_false();
    s.hero(foe).drop_item("item_rod_of_atos", arena_east(450));
    s.advance(2.0.s());
    s.observe(necro).rooted.assert_false();

    // 3. Activate Lotus Orb on foe -> Death Seeker NOT reflected, Necro is invulnerable mid-flight,
    //    target stays corporeal (NOT ethereal!), and emitted R4 Death Pulse damages foe (204)!
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(450));
    s.advance(100.ms());
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_lot = s.checkpoint();
    s.set_mana(necro, 400);
    s.hero(necro).cast_on(Ab::DEATH_SEEKER, foe).until_cast();
    s.observe(necro).mana.assert_in(Interval::data(
        "Death Seeker mana = 160 (400 -> 240)",
        238..=245,
    ));
    s.observe(necro)
        .ability(Ab::DEATH_SEEKER)
        .cooldown
        .assert_in(Interval::data(
            "Death Seeker CD = 20s",
            19750.ms()..=20050.ms(),
        ));
    // Mid-flight (~450/1100 = 0.41s): Necro is invulnerable!
    s.advance(150.ms());
    s.observe(necro).invulnerable.assert_true();
    s.advance(1.25.s());
    s.observe(necro).invulnerable.assert_false();
    s.observe(foe).ethereal.assert_false();
    s.observe(necro).ethereal.assert_false();
    s.observe(necro).pos.assert_within(
        arena_east(450),
        Interval::data(
            "Death Seeker teleports Necro to foe position",
            fx(0)..=fx(90),
        ),
    );
    s.observe_damage_since(m_lot, foe)
        .by_ability(Ab::DEATH_PULSE)
        .assert_in(Interval::data(
            "Death Seeker emits R4 Death Pulse = 204 dmg",
            202..=207,
        ));
    s.observe_damage_since(m_lot, necro)
        .by_ability(Ab::DEATH_PULSE)
        .assert_eq(0);

    // 4. Cast Death Seeker on ALLY -> flies to ally at (0, -240)!
    s.hero(necro).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(necro).cast_on(Ab::DEATH_SEEKER, ally).until_cast();
    s.advance(1.2.s());
    s.observe(necro).pos.assert_within(
        dotaoss_testkit::arena_offset(0, -240),
        Interval::data("Death Seeker flies to ally at (0, -240)", fx(0)..=fx(90)),
    );
}

#[test]
fn necrophos_death_seeker_blocked_by_linkens_on_cast_without_flying() {
    // Live Dota 7029:
    //   - Target property: WITH Linken's, live Dota 7029 pops Linken's ON CAST — Necro stays at
    //     ARENA_WEST (never turns invulnerable or flies).
    //   - Control: once Linken's is dropped, Death Seeker flies Necro to east(450) and deals 204 dmg.
    let (mut s, [necro, foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(12)
            .skills(&[(Ab::DEATH_PULSE, 4)])
            .shard(),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE),
    ])
    .passive()
    .build();

    let m_link = s.checkpoint();
    s.hero(necro).cast_on(Ab::DEATH_SEEKER, foe).until_cast();
    s.advance(150.ms());
    s.observe(necro).invulnerable.assert_false();
    s.advance(1.0.s());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere: 14 s of cooldown, less the time since",
            12.7.s()..=12.9.s(),
        ));
    s.observe(necro).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Linken's blocks Death Seeker on cast (Necro stays at ARENA_WEST)",
            fx(0)..=fx(15),
        ),
    );
    s.observe_damage_since(m_link, foe)
        .by_ability(Ab::DEATH_PULSE)
        .assert_eq(0);

    // Control: drop Linken's -> Death Seeker flies to foe & deals 204 Death Pulse dmg!
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(450));
    s.hero(necro).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.advance(100.ms());
    let m_ctrl = s.checkpoint();
    s.hero(necro).cast_on(Ab::DEATH_SEEKER, foe).until_cast();
    s.advance(1.2.s());
    s.observe(necro).pos.assert_within(
        arena_east(450),
        Interval::data(
            "Control: unblocked Death Seeker flies to foe",
            fx(0)..=fx(90),
        ),
    );
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::DEATH_PULSE)
        .assert_in(Interval::data(
            "Control: unblocked Death Seeker emits R4 Death Pulse = 204",
            202..=207,
        ));
}

#[test]
fn necrophos_death_seeker_on_ally_heals_once_on_arrival() {
    // Verifies Death Seeker cast on a damaged ally (R4 Death Pulse heal = 130):
    // Flies Necro to ally at (0, -240) and emits one R4 Death Pulse healing ally (+130 + ~4 regen -> 484).
    let (mut s, [necro, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(12)
            .skills(&[(Ab::DEATH_PULSE, 4)])
            .shard(),
        Seat::rad(HeroId::SVEN).level(1).offset(0, -240),
        Seat::dire(HeroId::SVEN).level(1).east(900),
    ])
    .passive()
    .build();

    s.set_hp(ally, 350);
    s.hero(necro).cast_on(Ab::DEATH_SEEKER, ally).until_cast();
    s.advance(1.2.s());
    s.observe(necro).pos.assert_within(
        dotaoss_testkit::arena_offset(0, -240),
        Interval::data("Death Seeker flies to ally", fx(0)..=fx(90)),
    );
    s.observe(ally).hp.assert_in(Interval::data(
        "Death Seeker on ally emits R4 Death Pulse healing ally (+130 + ~4 regen -> ~484)",
        476..=492,
    ));
}

/// Dota starts Death Seeker's cooldown on an explicit self-cast.
#[test]
fn death_seeker_can_target_necrophos_himself() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [necro]) = TestServer::arena([Seat::rad(HeroId::NECROPHOS)
        .learn(Ab::DEATH_PULSE, 1)
        .shard()
        .passive()])
    .build();
    s.hero(necro)
        .try_cast_on(Ab::DEATH_SEEKER, necro)
        .allow_rejected();
    s.advance(700.ms());
    s.observe(necro)
        .ability(Ab::DEATH_SEEKER)
        .cooldown
        .assert_in(Interval::data(
            "20 s of cooldown, less the time since",
            19.2.s()..=19.7.s(),
        ));
}

/// Dota spends Death Seeker's cooldown and leaves Necrophos in place when Death Pulse is unlearned.
#[test]
fn death_seeker_does_not_move_necrophos_without_death_pulse() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [necro, axe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS).shard().passive(),
        Seat::dire(HeroId::AXE).east(250).passive(),
    ])
    .build();
    s.hero(necro).cast_on(Ab::DEATH_SEEKER, axe).until_cast();
    s.advance(1.s());
    let caster = s.observe(necro);
    caster
        .ability(Ab::DEATH_SEEKER)
        .cooldown
        .assert_in(Interval::data(
            "20 s of cooldown, less the second since",
            18.8.s()..=19.0.s(),
        ));
    caster.pos.assert_eq(ARENA_WEST);
}

/// Dota's Death Seeker lands and emits Death Pulse while its enemy target stays corporeal.
#[test]
fn death_seeker_leaves_an_enemy_target_corporeal() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [necro, axe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .learn(Ab::DEATH_PULSE, 1)
            .shard()
            .passive(),
        Seat::dire(HeroId::AXE).east(250).passive(),
    ])
    .build();
    let before = s.checkpoint();
    s.hero(necro).cast_on(Ab::DEATH_SEEKER, axe).until_cast();
    s.advance(900.ms());
    // Death Pulse of rank 1: 100, through 27 % magic resistance.
    s.observe_damage_since(before, axe).assert_eq(73);
    s.observe(axe).ethereal.assert_false();
}

#[test]
#[ignore = "pv3 RED: arriving by Death Seeker pushes its target out of the way (live: (13748, 5000); dotaoss: (13775, 5000))"]
fn death_seeker_leaves_its_target_where_it_stands() {
    // Live, Necrophos is set down beside his target, 58 units off the spot, and it does not
    // move. dotaoss sets both on one spot and pushes them apart: the target moves by 27.
    let (mut s, [necro, lion]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(7)
            .learn(Ab::DEATH_PULSE, 4)
            .shard(),
        Seat::dire(HeroId::LION).east(500).item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(necro)
        .cast_on(Ab::DEATH_SEEKER, lion)
        .until_damage_on(lion);
    s.advance(1.s());
    // Control: he has arrived.
    s.observe(necro).pos.assert_within(
        arena_east(500),
        Interval::data("the two hulls and a step", fx(0)..=fx(60)),
    );
    s.observe(lion).pos.assert_eq(arena_east(500));
}
