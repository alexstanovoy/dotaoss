//! W — Eldritch Grasp (`bex_eldritch_grasp`) scenarios for Bex & Bogg.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{bex_passive_vs_axe, fx, use_bkb};
use dotaoss_testkit::arena_offset;

#[test]
fn bex_eldritch_grasp_all_ranks_timeline_slow_dot_and_pull() {
    // R1/R2/R3/R4: mana 80/90/100/110, CD 26/22/18/14s, slow 25/30/35/40% (Axe 315 -> 236.25/220.5/204.75/189),
    // DPS 10/15/20/25 over 3.0s (6 ticks starting at 0.25s), pull_damage 60/90/120/150, no stun.
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_ELDRITCH_GRASP, 1)], 380);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);

    struct RankSpec {
        rank: u8,
        mana_cost: i32,
        cd_s: u64,
        ms_x100: i32,
        mid_lo: i32,
        mid_hi: i32,
        tot_lo: i32,
        tot_hi: i32,
    }
    let ranks = [
        RankSpec {
            rank: 1,
            mana_cost: 80,
            cd_s: 26,
            ms_x100: 23625,
            mid_lo: 6,
            mid_hi: 15,
            tot_lo: 63,
            tot_hi: 70,
        },
        RankSpec {
            rank: 2,
            mana_cost: 90,
            cd_s: 22,
            ms_x100: 22050,
            mid_lo: 9,
            mid_hi: 22,
            tot_lo: 95,
            tot_hi: 103,
        },
        RankSpec {
            rank: 3,
            mana_cost: 100,
            cd_s: 18,
            ms_x100: 20475,
            mid_lo: 13,
            mid_hi: 30,
            tot_lo: 127,
            tot_hi: 136,
        },
        RankSpec {
            rank: 4,
            mana_cost: 110,
            cd_s: 14,
            ms_x100: 18900,
            mid_lo: 16,
            mid_hi: 38,
            tot_lo: 160,
            tot_hi: 170,
        },
    ];
    for RankSpec {
        rank,
        mana_cost,
        cd_s,
        ms_x100,
        mid_lo,
        mid_hi,
        tot_lo,
        tot_hi,
    } in ranks
    {
        if rank > 1 {
            s.hero(bex)
                .learn(Ab::BEX_ELDRITCH_GRASP, 1)
                .refresh_hero(true, true);
            s.hero(axe).at(arena_east(380)).dispel(true, false);
            s.advance(100.ms());
        }
        s.set_mana(bex, 300);
        let m = s.checkpoint();
        s.hero(bex)
            .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
            .until_cast();
        s.observe(bex).mana.assert_eq(300 - mana_cost);
        s.observe(bex)
            .ability(Ab::BEX_ELDRITCH_GRASP)
            .cooldown
            .assert_eq(std::time::Duration::from_secs(cd_s));
        s.observe(bex)
            .has_effect(Ef::BEX_ELDRITCH_GRASP)
            .assert_true();
        s.observe(axe)
            .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
            .assert_true();
        s.observe(axe)
            .move_speed
            .assert_eq(Fixed::from_ratio(ms_x100, 100));

        // Mid-beat DoT timeline: 0.1s (0 dmg, before 0.25s first tick), 1.0s (2-3 ticks), 3.6s (6 ticks + pull!)
        s.advance(100.ms());
        s.observe_damage_since(m, axe)
            .by_ability(Ab::BEX_ELDRITCH_GRASP)
            .assert_eq(0);
        s.advance(900.ms()); // 1.0s elapsed
        s.observe_damage_since(m, axe)
            .by_ability(Ab::BEX_ELDRITCH_GRASP)
            .assert_in(Interval::data(
                "Eldritch Grasp DoT at 1.0s",
                mid_lo..=mid_hi,
            ));
        s.advance(2.6.s()); // 3.6s elapsed: pull finished!
        s.observe(axe).pos.assert_within(
            arena_east(150),
            Interval::data("Eldritch Grasp pull stop zone", Fixed::ZERO..=fx(40)),
        );
        s.observe(axe).stunned.assert_false();
        s.observe_damage_since(m, axe)
            .by_ability(Ab::BEX_ELDRITCH_GRASP)
            .assert_in(Interval::data(
                "Eldritch Grasp total DoT + pull",
                tot_lo..=tot_hi,
            ));
    }
}

#[test]
fn bex_eldritch_grasp_no_late_latch_l10l_and_gleipnir_ranges() {
    // R4 bare: tentacle_range = 575, latch_range = 800.
    // 1. Enemy at 605u does NOT latch, and walking in after cast does NOT late-latch.
    // 2. L10L (+50 -> 625 / 850): enemy at 605u latches; teleporting to 920u snaps latch.
    // 3. Gleipnir (+60 -> 685 / 910 with L10L): enemy at 660u latches; enemy at 880u stays latched!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(10, &[(Ab::BEX_ELDRITCH_GRASP, 4)], 605);
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_false();
    s.hero(axe).at(arena_east(250));
    s.advance(0.4.s());
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_false();

    // L10L (+50 -> 625 / 850)
    s.hero(bex)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true);
    s.hero(axe).at(arena_east(605));
    s.advance(100.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();
    s.hero(axe).at(arena_east(920));
    s.advance(0.3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_false();

    // L10L + Gleipnir (+110 -> 685 / 910): latches at 660u and holds at 880u!
    s.advance(3.s());
    s.hero(bex).item("item_gungir").refresh_hero(true, true);
    s.hero(axe).at(arena_east(660));
    s.advance(100.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();
    s.hero(axe).at(arena_east(880));
    s.advance(0.3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();
}

#[test]
fn bex_eldritch_grasp_targets_undispellable_bkb_and_reject_enemy() {
    // Castable on allied hero, allied creep, and Scepter Tendril; undispellable (strong dispel);
    // BKB latches visually while suppressing slow/Madness/pull; rejects enemy hero target!
    let (mut s, [bex, ally, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(7)
            .learn(Ab::BEX_ELDRITCH_GRASP, 4)
            .scepter(),
        Seat::rad(HeroId::SVEN).east(300),
        Seat::dire(HeroId::AXE).east(600).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Cast on allied hero
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, ally)
        .until_cast();
    s.observe(ally)
        .has_effect(Ef::BEX_ELDRITCH_GRASP)
        .assert_true();
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();

    // Undispellable even by strong dispel
    s.hero(axe).dispel(true, false);
    s.advance(100.ms());
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();

    // BKB suppresses Madness & pull
    s.advance(3.6.s());
    s.hero(bex).refresh_hero(true, true);
    s.hero(axe).at(arena_east(600)).dispel(true, false);
    use_bkb(&mut s, axe);
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, ally)
        .until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();
    s.advance(3.4.s());
    s.observe(axe).pos.assert_within(
        arena_east(600),
        Interval::data(
            "BKB target stays unpulled at east(600)",
            Fixed::ZERO..=fx(40),
        ),
    );
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_TRACKER)
        .assert_false();

    // Castable on allied creep WITH enemy inside 575u (`east(450)` -> 150u from Sven at 300 & Axe at 600) and Scepter Tendril!
    let creep = s.spawn_demo_melee_creep(bex, Team::Radiant, arena_east(450));
    s.hero(bex).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, creep)
        .until_cast();
    s.observe(creep)
        .has_effect(Ef::BEX_ELDRITCH_GRASP)
        .assert_true();

    s.hero(bex).refresh_hero(true, true);
    s.hero(bex)
        .cast_on(Ab::BEX_TENDRIL, arena_east(400))
        .until_cast();
    let tendril = s.summoned(bex, Ab::BEX_TENDRIL, "npc_dota_bex_tendril", 0);
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, tendril)
        .until_cast();
    s.observe(tendril)
        .has_effect(Ef::BEX_ELDRITCH_GRASP)
        .assert_true();

    // Enemy target rejected (hard-stopping check LAST!)
    s.hero(bex).refresh_hero(true, true);
    s.hero(bex)
        .try_cast_on(Ab::BEX_ELDRITCH_GRASP, axe)
        .expect_any_rejected();
}

#[test]
fn bex_eldritch_grasp_zero_enemies_in_range_ends_buff_immediately() {
    // Positive control: with enemy Axe inside 575u (`east(350)`), `modifier_bex_eldritch_grasp ==
    // true`. Probe: with enemy Axe outside 575u (`east(1000)`), check whether live Dota 7029 ends
    // `modifier_bex_eldritch_grasp` immediately (`false`)!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_ELDRITCH_GRASP, 4)], 350);
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.observe(bex)
        .has_effect(Ef::BEX_ELDRITCH_GRASP)
        .assert_true();

    s.advance(3.6.s());
    s.hero(axe).at(arena_east(1000));
    s.hero(bex).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.advance(150.ms());
    s.observe(bex)
        .has_effect(Ef::BEX_ELDRITCH_GRASP)
        .assert_false();
}

#[test]
fn bex_eldritch_grasp_pull_break_distance_and_ally_death() {
    // 1. Blinking >425u away during pull breaks pull cleanly.
    // 2. Ally death immediately cancels latch on latched enemy.
    let (mut s, [bex, lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(7)
            .learn(Ab::BEX_ELDRITCH_GRASP, 4)
            .item("item_blink"),
        Seat::rad(HeroId::LINA).east(200),
        Seat::dire(HeroId::AXE).east(400).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.wait_for_effect(axe, Ef::BEX_ELDRITCH_GRASP_PULL, 4.s());
    s.hero(bex)
        .use_item_on("item_blink", arena_east(-800))
        .until_cast();
    s.advance(0.3.s());
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_PULL)
        .assert_false();
    s.observe(axe).stunned.assert_false();

    // Ally death cancels latch
    s.hero(bex).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(axe).at(arena_east(500));
    s.advance(100.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, lina)
        .until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();
    s.hero(lina).damage(1000, DamageKind::Pure);
    s.advance(0.2.s());
    s.observe(lina).alive.assert_false();
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_false();
}

#[test]
fn bex_eldritch_grasp_r4_dot_deals_60_post_mr_without_integer_truncation() {
    // Positive control (equal in both engines): R3 Eldritch Grasp (20 dps -> exact 10 raw/tick,
    // 120 pull) deals identical total damage on L1 Axe.
    // Failing contract: R4 (25 dps -> 12.5 raw/tick, 150 pull) deals 60 DoT + 110 pull = 170 on
    // live Dota 7029, while dotaoss truncates 25 * 3000 / 6000 to 12 raw/tick (164 total).
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_ELDRITCH_GRASP, 3)], 380);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);

    let m3 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.advance(3.6.s());
    s.observe_damage_since(m3, axe)
        .by_ability(Ab::BEX_ELDRITCH_GRASP)
        .assert_in(Interval::data(
            "Control: R3 Eldritch Grasp total",
            134..=137,
        ));

    s.hero(bex)
        .learn(Ab::BEX_ELDRITCH_GRASP, 1)
        .refresh_hero(true, true);
    s.hero(axe).at(arena_east(380)).dispel(true, false);
    s.advance(100.ms());
    let m4 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.advance(3.6.s());
    s.observe_damage_since(m4, axe)
        .by_ability(Ab::BEX_ELDRITCH_GRASP)
        .assert_in(Interval::data(
            "R4 Eldritch Grasp total on L1 Axe (live 170, dotaoss 164)",
            169..=171,
        ));
}

#[test]
fn bex_eldritch_grasp_can_target_invulnerable_cycloned_ally() {
    // KV `AbilityUnitTargetFlags`: `DOTA_UNIT_TARGET_FLAG_INVULNERABLE`.
    // Positive control: Eldritch Grasp casts normally on a non-invulnerable ally Lion.
    // Failing contract: when ally Lion is Cycloned (invulnerable) by Eul's Scepter, live Dota
    // 7029 allows casting Eldritch Grasp on Lion (applies `modifier_bex_eldritch_grasp` and puts
    // the spell on 14s CD).
    let (mut s, [bex, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(7)
            .learn(Ab::BEX_ELDRITCH_GRASP, 4),
        Seat::rad(HeroId::LION).east(250).item("item_cyclone"),
        Seat::dire(HeroId::AXE).east(500).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: normal ally target succeeds.
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, ally)
        .until_cast();
    s.observe(ally)
        .has_effect(Ef::BEX_ELDRITCH_GRASP)
        .assert_true();

    s.advance(3.5.s());
    s.hero(bex).refresh_hero(true, true);
    s.advance(100.ms());

    // Cyclone ally Lion (invulnerable for 2.5s), then cast Eldritch Grasp on him.
    s.hero(ally).use_item_on("item_cyclone", ally).until_cast();
    s.advance(100.ms());
    s.observe(ally).invulnerable.assert_true();
    s.hero(bex)
        .try_cast_on(Ab::BEX_ELDRITCH_GRASP, ally)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(Ef::BEX_ELDRITCH_GRASP)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Eldritch Grasp takes hold of an invisible enemy"]
fn eldritch_grasp_passes_an_invisible_enemy_by() {
    let (mut s, [bex, axe, riki, sven]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(20)
            .learn(Ab::BEX_ELDRITCH_GRASP, 4),
        Seat::dire(HeroId::AXE).east(300).item("item_heart"),
        Seat::dire(HeroId::RIKI)
            .offset(0, 350)
            .item("item_heart")
            .item("item_invis_sword"),
        Seat::rad(HeroId::SVEN).offset(-100, 0),
    ])
    .passive()
    .build();
    s.hero(riki).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(riki).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, sven)
        .until_cast();
    s.advance(300.ms());
    // Control: the one in sight is held.
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();
    s.observe(riki)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_false();
    s.advance(4.s());
    s.observe_damage(riki).assert_eq(0);
    s.observe(riki).pos.assert_eq(arena_offset(0, 350));
}

#[test]
#[ignore = "pv3 RED: Manta Style snaps Eldritch Grasp"]
fn manta_style_does_not_snap_eldritch_grasp() {
    let (mut s, [bex, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(20)
            .learn(Ab::BEX_ELDRITCH_GRASP, 4),
        Seat::dire(HeroId::AXE)
            .east(400)
            .item("item_heart")
            .item("item_manta"),
        Seat::rad(HeroId::SVEN).offset(0, 100).level(20),
    ])
    .passive()
    .build();
    s.hero(axe).refresh_hero(true, true);
    s.advance(500.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, sven)
        .until_cast();
    s.advance(1.s());
    s.hero(axe).use_item("item_manta").until_cast();
    s.advance(600.ms());
    s.observe(axe)
        .has_effect(Ef::BEX_ELDRITCH_GRASP_LATCH)
        .assert_true();
    s.advance(3.5.s());
    // Six ticks of the hold and the blow of the pull.
    s.observe_damage(axe)
        .by_ability(Ab::BEX_ELDRITCH_GRASP)
        .assert_in(Interval::data("the whole Grasp", 159..=171));
}
