//! Section F: R — Culling Blade (`axe_culling_blade`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{axe_passive_vs_sven, fx};
use dotaoss_testkit::SeatHandle;

#[test]
fn culling_blade_rank_sweep_mana_cd_threshold_above_and_exact_execute() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 100 / 125 / 150, CD = 80 / 75 / 70s, cast_point = 0.3s, cast_range = 175.
    // threshold/damage = 275 / 375 / 475 Pure, boost_armor = 10 / 15 / 20, boost_ms = +25%,
    // boost_duration = 6s, permanent armor per stack = 1 / 1.5 / 2.
    for (rank, mana_cost, cd_s, thresh, boost_armor, perm_num, perm_den) in [
        (1u8, 100, 80u64, 275, 10, 1, 1),
        (2, 125, 75, 375, 15, 3, 2),
        (3, 150, 70, 475, 20, 2, 1),
    ] {
        // Use L1 Pudge (700 max HP, low regen, NO Heart so exact threshold HP doesn't regen above during cast point).
        let (mut s, [axe, ally, foe]) = TestServer::arena([
            Seat::rad(HeroId::AXE)
                .level(18)
                .learn(Ab::CULLING_BLADE, rank),
            Seat::rad(HeroId::SVEN).east(400),
            Seat::dire(HeroId::PUDGE).east(120),
        ])
        .passive()
        .build();
        s.hero(axe).set_vitals(None, Some(400));
        // Put foe at threshold + 100 HP -> fails execute, deals exact Pure `thresh`, full CD, no boost!
        s.hero(foe).set_vitals(Some(thresh + 100), None);
        s.advance(100.ms());

        let m_fail = s.checkpoint();
        s.hero(axe).cast_on(Ab::CULLING_BLADE, foe).until_cast();
        s.observe(axe).mana.assert_in(Interval::data(
            "400 - mana_cost + 0.3s regen",
            (400 - mana_cost)..=(400 - mana_cost + 2),
        ));
        s.observe(axe)
            .ability(Ab::CULLING_BLADE)
            .cooldown
            .assert_in(Interval::data(
                "Culling Blade full CD on non-kill",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.observe(foe).alive.assert_true();
        s.observe_damage_since(m_fail, foe)
            .by_ability(Ab::CULLING_BLADE)
            .assert_eq(thresh);
        s.observe(ally)
            .has_effect(Ef::CULLING_BLADE_BOOST)
            .assert_false();

        // Set foe to `thresh - 2` (accounts for <=1.5 HP regen over 0.3s cast point) -> executes!
        s.hero(axe).refresh_hero(true, true);
        s.hero(foe).set_vitals(Some(thresh - 2), None);
        s.hero(axe).cast_on(Ab::CULLING_BLADE, foe).until_cast();
        s.observe(foe).alive.assert_false();
        s.observe(axe)
            .ability(Ab::CULLING_BLADE)
            .cooldown
            .assert_eq(Duration::ZERO);
        s.observe(ally)
            .has_effect(Ef::CULLING_BLADE_BOOST)
            .assert_true();
        s.observe(ally).armor.assert_eq(fx(3 + boost_armor));
        s.observe(ally)
            .move_speed
            .assert_ratio(325 * 125, 100, "Sven +25% Culling Blade MS");

        // Dispel boost from Axe -> check permanent armor stack on L18 Axe (base armor = 7.25 = 29/4).
        s.hero(axe).dispel(false, true);
        s.advance(100.ms());
        s.observe(axe)
            .has_effect(Ef::CULLING_BLADE_BOOST)
            .assert_false();
        s.observe(axe)
            .has_effect(Ef::CULLING_BLADE_PERMANENT)
            .assert_true();
        s.observe(axe).armor.assert_ratio(
            29 * perm_den + 4 * perm_num,
            4 * perm_den,
            "L18 Axe + 1 permanent Culling Blade armor stack",
        );
    }
}

#[test]
fn culling_blade_bypasses_shallow_grave_borrowed_time_bkb_ethereal_and_barrier() {
    // 1. L25L (+150 -> 625) executes through Shallow Grave + BKB + Ghost Scepter + Aphotic Shield!
    let (mut s, [axe, foe, dazzle, aba]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(25)
            .learn(Ab::CULLING_BLADE, 3)
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .item("item_black_king_bar")
            .item("item_ghost"),
        Seat::dire(HeroId::DAZZLE)
            .offset(120, 250)
            .level(7)
            .learn(Ab::SHALLOW_GRAVE, 4),
        Seat::dire(HeroId::ABADDON)
            .offset(120, -250)
            .level(7)
            .learn(Ab::APHOTIC_SHIELD, 4),
    ])
    .passive()
    .build();
    s.hero(foe)
        .use_item("item_black_king_bar")
        .until_cast()
        .use_item("item_ghost")
        .until_cast();
    s.hero(dazzle).cast_on(Ab::SHALLOW_GRAVE, foe).until_cast();
    s.hero(aba).cast_on(Ab::APHOTIC_SHIELD, foe).until_cast();
    s.hero(foe).set_vitals(Some(600), None);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, foe).until_cast();
    s.observe(foe).alive.assert_false();
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_eq(Duration::ZERO);

    // 2. Executes Abaddon through active Borrowed Time (place Abaddon at clear spot offset(0, -120))!
    s.hero(aba)
        .at(offset(ARENA_WEST, 0, -120))
        .level(6)
        .learn(Ab::BORROWED_TIME, 1);
    s.advance(100.ms());
    s.hero(aba).cast(Ab::BORROWED_TIME).until_cast();
    s.hero(aba).set_vitals(Some(580), None);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, aba).until_cast();
    s.observe(aba).alive.assert_false();
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_eq(Duration::ZERO);
}

#[test]
fn culling_blade_boost_aoe_gleipnir_l10r_duration_dispel_and_break_persistence() {
    // 1. Boost AoE = 900 bare (ally at 940u misses), widened by Gleipnir (+60 -> 960, ally at 940u gets boost!).
    // 2. L10R TalentSlot::of::<1>() (+3s boost duration: 6s -> 9s).
    // 3. Permanent armor persists through Break, and basic dispel removes boost from ally.
    let (mut s, [axe, ally, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(10)
            .learn(Ab::CULLING_BLADE, 1)
            .talent(TalentSlot::of::<1>()), // L10R +3s boost duration -> 9s
        Seat::rad(HeroId::SVEN).east(940),
        Seat::dire(HeroId::PUDGE).east(120),
        Seat::dire(HeroId::LION).offset(0, 120),
    ])
    .passive()
    .build();
    s.hero(foe1).set_vitals(Some(200), None);
    s.hero(foe2).set_vitals(Some(200), None);
    s.advance(100.ms());

    // Bare 900 AoE: ally at 940u does NOT receive boost (Axe does, for 9s).
    s.hero(axe).cast_on(Ab::CULLING_BLADE, foe1).until_cast();
    s.observe(axe)
        .has_effect(Ef::CULLING_BLADE_BOOST)
        .assert_true();
    s.observe(ally)
        .has_effect(Ef::CULLING_BLADE_BOOST)
        .assert_false();

    // Verify 9.0s duration on Axe: still active at 8.4s (past base 6s!), gone at 9.4s.
    s.advance(8.4.s());
    s.observe(axe)
        .has_effect(Ef::CULLING_BLADE_BOOST)
        .assert_true();
    s.advance(1.0.s());
    s.observe(axe)
        .has_effect(Ef::CULLING_BLADE_BOOST)
        .assert_false();

    // L10 Axe base armor = 5.25 (21/4) + 1 R1 permanent stack = 6.25 (25/4), unaffected by Break!
    s.observe(axe)
        .armor
        .assert_ratio(25, 4, "L10 Axe + 1 R1 perm armor stack = 6.25");
    s.hero(axe).break_passives(1.s());
    s.advance(150.ms());
    s.observe(axe)
        .armor
        .assert_ratio(25, 4, "Perm armor unaffected by Break");
    s.advance(1.1.s());

    // Equip Gleipnir (+60 AoE -> 960): execute foe2 -> ally at 940u now receives boost!
    s.hero(axe).item("item_gungir");
    s.hero(foe2).set_vitals(Some(200), None);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, foe2).until_cast();
    s.observe(ally)
        .has_effect(Ef::CULLING_BLADE_BOOST)
        .assert_true();

    // Basic dispel removes boost from ally!
    s.hero(ally).dispel(false, true);
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::CULLING_BLADE_BOOST)
        .assert_false();
}

#[test]
fn culling_blade_permanent_armor_does_not_retroactively_scale_old_stacks() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(18).learn(Ab::CULLING_BLADE, 1),
        Seat::dire(HeroId::PUDGE).east(120),
    ])
    .passive()
    .build();
    s.hero(foe).set_vitals(Some(200), None);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, foe).until_cast();
    s.hero(axe).dispel(false, true);
    s.advance(100.ms());
    // In-test control: L18 base armor 7.25 + 1.0 (R1 kill) = 8.25.
    s.observe(axe)
        .armor
        .assert_ratio(33, 4, "L18 Axe + 1 R1 perm armor stack = 8.25");

    // Level Culling Blade to R2 and R3: live Dota 7029 keeps the R1 kill at +1.0 (8.25 total).
    s.hero(axe).learn(Ab::CULLING_BLADE, 1);
    s.advance(100.ms());
    s.observe(axe)
        .armor
        .assert_ratio(33, 4, "Old R1 kill stays +1.0 after leveling R2");
    s.hero(axe).learn(Ab::CULLING_BLADE, 1);
    s.advance(100.ms());
    s.observe(axe)
        .armor
        .assert_ratio(33, 4, "Old R1 kill stays +1.0 after leveling R3");
}

#[test]
fn culling_blade_creep_kill_puts_on_cd_and_grants_no_permanent_armor() {
    let (mut s, [axe, _foe]) = axe_passive_vs_sven(6, &[(Ab::CULLING_BLADE, 1)], 800);
    let creep = s.spawn_demo_melee_creep(axe, Team::Dire, arena_east(120));
    s.unit(creep).set_vitals(Some(100), None);
    s.advance(100.ms());
    s.hero(axe).cast_on(Ab::CULLING_BLADE, creep).until_cast();
    s.observe(creep).alive.assert_false();
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_in(Interval::data(
            "Creep kill puts Culling Blade on CD",
            78.s()..=80.s(),
        ));
    s.observe(axe)
        .has_effect(Ef::CULLING_BLADE_PERMANENT)
        .assert_false();
}

#[test]
fn culling_blade_creep_kill_grants_boost_buff() {
    let (mut s, [axe, _foe]) = axe_passive_vs_sven(6, &[(Ab::CULLING_BLADE, 1)], 800);
    let creep = s.spawn_demo_melee_creep(axe, Team::Dire, arena_east(120));
    s.unit(creep).set_vitals(Some(100), None);
    s.advance(100.ms());
    s.hero(axe).cast_on(Ab::CULLING_BLADE, creep).until_cast();
    // In-test control: creep dies and Culling Blade goes on 80s CD.
    s.observe(creep).alive.assert_false();
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_in(Interval::data(
            "Creep kill puts Culling Blade on CD",
            78.s()..=80.s(),
        ));
    s.observe(axe)
        .has_effect(Ef::CULLING_BLADE_BOOST)
        .assert_true();
}

#[test]
fn culling_blade_illusion_kill_resets_cd_and_grants_boost_without_perm_armor() {
    let (mut s, [axe, tb]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(6).learn(Ab::CULLING_BLADE, 1),
        Seat::dire(HeroId::TERRORBLADE)
            .east(600)
            .learn(Ab::CONJURE_IMAGE, 1),
    ])
    .passive()
    .build();
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(tb, 0);
    s.unit(ill).at(arena_east(120)).hold();
    s.unit(ill).set_vitals(Some(100), None);
    s.advance(100.ms());
    s.hero(axe).cast_on(Ab::CULLING_BLADE, ill).until_cast();
    // In-test controls: illusion dies, real TB stays alive, and NO permanent armor stack is
    // granted.
    s.observe(ill).alive.assert_false();
    s.observe(tb).alive.assert_true();
    s.observe(axe)
        .has_effect(Ef::CULLING_BLADE_PERMANENT)
        .assert_false();
    // Live Dota 7029 resets Culling Blade CD to 0s and grants boost on illusion execute.
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(axe)
        .has_effect(Ef::CULLING_BLADE_BOOST)
        .assert_true();
}

#[test]
fn culling_blade_aegis_reincarnation_resets_cd_and_grants_boost_and_perm_armor() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(6).learn(Ab::CULLING_BLADE, 1),
        Seat::dire(HeroId::PUDGE).east(120).item(ItemId::AEGIS),
    ])
    .passive()
    .build();
    s.hero(foe).set_vitals(Some(200), None);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, foe).until_cast();
    s.advance(0.5.s());
    // In-test control: victim dies into Aegis reincarnation.
    s.observe(foe).alive.assert_false();
    // Live Dota 7029 resets Culling Blade CD to 0s and grants both boost and permanent armor stack.
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(axe)
        .has_effect(Ef::CULLING_BLADE_BOOST)
        .assert_true();
    s.observe(axe)
        .has_effect(Ef::CULLING_BLADE_PERMANENT)
        .assert_true();
    // Positive control: Aegis actually reincarnates Pudge within 5.0s -> alive at +5.5s!
    s.advance(5.5.s());
    s.observe(foe).alive.assert_true();
}

#[test]
fn culling_blade_spirit_bear_kill_resets_cd_and_grants_boost() {
    let (mut s, [axe, ld]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(6).learn(Ab::CULLING_BLADE, 1),
        Seat::dire(HeroId::LONE_DRUID).east(350),
    ])
    .passive()
    .build();
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(200.ms());
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(120)).hold();
    s.unit(bear).set_vitals(Some(100), None);
    s.advance(100.ms());
    s.hero(axe).cast_on(Ab::CULLING_BLADE, bear).until_cast();
    s.observe(bear).alive.assert_false();
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(axe)
        .has_effect(Ef::CULLING_BLADE_BOOST)
        .assert_true();
}

#[test]
fn culling_blade_kaya_failed_damage_linkens_lotus_and_creep_range() {
    // 1. Kaya (+6% spell amp): failed Culling Blade R1 deals 275 * 1.06 = 291.5 -> 292 Pure!
    let (mut s, [axe, sven]) = axe_passive_vs_sven(6, &[(Ab::CULLING_BLADE, 1)], 120);
    s.hero(axe).item("item_kaya");
    s.hero(sven).set_vitals(Some(500), None);
    s.advance(100.ms());
    let m_k = s.checkpoint();
    s.hero(axe).cast_on(Ab::CULLING_BLADE, sven).until_cast();
    s.observe(sven).alive.assert_true();
    s.observe_damage_since(m_k, sven)
        .by_ability(Ab::CULLING_BLADE)
        .assert_eq(292);

    // 2. Linken's blocks Culling Blade even at <= threshold HP!
    s.hero(axe).refresh_hero(true, true);
    s.hero(sven)
        .item(ItemId::LINKENS_SPHERE)
        .set_vitals(Some(200), None);
    s.advance(100.ms());
    s.hero(axe).cast_on(Ab::CULLING_BLADE, sven).until_cast();
    s.observe(sven).alive.assert_true();
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's blocked Culling Blade",
            12.s()..=14.s(),
        ));

    // 3. Lotus Orb reflects Culling Blade: low-HP Axe dies to reflected Culling Blade!
    s.hero(axe)
        .refresh_hero(true, true)
        .set_vitals(Some(200), None);
    s.hero(sven)
        .item("item_lotus_orb")
        .set_vitals(Some(500), None);
    s.hero(sven)
        .use_item_on("item_lotus_orb", sven)
        .until_cast();
    s.advance(100.ms());
    s.hero(axe).cast_on(Ab::CULLING_BLADE, sven);
    s.wait_death(axe);
    s.advance(150.ms());
    s.observe(axe).alive.assert_false();
    s.observe(sven).alive.assert_true();

    // 4. Range boundary: Culling Blade reaches a creep at exact 175u cast range without walking!
    let (mut s2, [axe2, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(6)
            .learn(Ab::CULLING_BLADE, 1)
            .facing(arena_east(175))
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let creep = s2.spawn_demo_melee_creep(axe2, Team::Dire, arena_east(175));
    s2.advance(33.ms());
    s2.hero(axe2).cast_on(Ab::CULLING_BLADE, creep).until_cast();
    s2.observe(axe2).pos.assert_eq(ARENA_WEST);
    s2.observe(axe2)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_in(Interval::data(
            "Culling Blade cast at 175u",
            78.s()..=80.s(),
        ));
}

#[test]
fn culling_blade_reaches_creep_at_187u_without_walking() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(6)
            .learn(Ab::CULLING_BLADE, 1)
            .facing(arena_east(187))
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    // In-test control: creep at 175u north casts from ARENA_WEST without walking in both engines.
    let c_close = s.spawn_demo_melee_creep(axe, Team::Dire, offset(ARENA_WEST, 0, 175));
    s.advance(33.ms());
    s.hero(axe).cast_on(Ab::CULLING_BLADE, c_close).until_cast();
    s.observe(axe).pos.assert_eq(ARENA_WEST);

    // Creep at 187u east (clear of c_close; inside 175 + 24 Axe hull + creep hull): live Dota 7029
    // casts from ARENA_WEST without walking.
    s.hero(axe).refresh_hero(true, true);
    let c_hull = s.spawn_demo_melee_creep(axe, Team::Dire, arena_east(187));
    s.advance(33.ms());
    s.hero(axe).cast_on(Ab::CULLING_BLADE, c_hull).until_cast();
    s.observe(axe).pos.assert_eq(ARENA_WEST);
}

#[test]
fn culling_blade_executes_through_ready_aeon_disk_without_triggering_it() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE).level(6).learn(Ab::CULLING_BLADE, 1),
        Seat::dire(HeroId::PUDGE).east(120).item("item_aeon_disk"),
    ])
    .passive()
    .build();
    // Aeon Disk starts on its 6s initial cooldown.
    s.advance(6.5.s());
    s.observe(foe)
        .item("item_aeon_disk")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.hero(foe).set_vitals(Some(200), None);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, foe).until_cast();
    s.advance(100.ms());
    s.observe(foe).alive.assert_false();
    s.observe(foe).has_effect(Ef::AEON_DISK_BUFF).assert_false();
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_eq(Duration::ZERO);
}

/// A cast on a fleeing target applies the shared `runner_lead` reach law (`actions.rs:651` and
/// `walk.rs:638`, reading target step displacement rather than `Motion.delta`): Culling Blade
/// starts from 193u on a standing target, 247u at 200 MS, 309u at 280 MS, and 342u at 330 MS.
#[test]
fn culling_blade_begins_from_further_off_a_target_who_runs_away() {
    let (mut s, [axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::CULLING_BLADE, 3)
            .item("item_travel_boots"),
        Seat::dire(HeroId::PUDGE).east(350).level(20),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(pudge).move_to(arena_east(2500));
    s.advance(400.ms());
    s.hero(axe).cast_on(Ab::CULLING_BLADE, pudge);
    s.advance(1.s());
    // Control: a second in, both are still running.
    s.observe(axe).mana.assert_eq(651);
    s.advance(900.ms());
    s.observe(axe)
        .mana
        .assert_in(Interval::data("651 less Culling Blade's 150", 500..=505));
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// "Now each hero kill made with Culling Blade provides a permanent stack, which provides 1/1.5/2
/// armor depending on the current level of Culling Blade". Live every stack stays worth what the
/// first one was: two at rank 1 and one at rank 3 came to 3 armor.
#[test]
#[ignore = "pv3 RED: a Culling Blade stack stays worth the rank it was won at"]
fn culling_blade_stacks_are_worth_the_armor_of_its_present_rank() {
    let (mut s, [axe, victim]) = arena([
        Seat::rad(HeroId::AXE).level(20).learn(Ab::CULLING_BLADE, 1),
        Seat::dire(HeroId::LINA).east(130),
    ]);
    let bare = s.observe(axe).armor.value();
    s.hero(victim).set_vitals(Some(50), None);
    s.hero(axe).cast_on(Ab::CULLING_BLADE, victim).until_cast();
    s.advance(7.s());
    assert_eq!(
        s.observe(axe).armor.value() - bare,
        dotaoss_proto::Fixed::from_int(1),
        "control: one stack at rank 1"
    );
    for _ in 0..2 {
        s.hero(axe).learn(Ab::CULLING_BLADE, 1);
    }
    s.advance(200.ms());
    assert_eq!(
        s.observe(axe).armor.value() - bare,
        dotaoss_proto::Fixed::from_int(2),
        "armor of one stack at rank 3"
    );
}
