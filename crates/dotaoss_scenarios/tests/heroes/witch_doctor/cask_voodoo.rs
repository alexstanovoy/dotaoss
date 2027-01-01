//! Paralyzing Cask (`witch_doctor_paralyzing_cask`) and Voodoo Restoration
//! (`witch_doctor_voodoo_restoration`, Dota 7.42a build 7029).

use dotaoss_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, HeroId, ItemId, TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn paralyzing_cask_ranks_bounces_non_disjointable_l15r_l25r_linkens_lotus_and_farther_bounce() {
    // Paralyzing Cask ranks 1-4:
    //   base dmg 55/70/85/100 (+20 per bounce), bounces 3/4/5/6 (+6 L25R), 0.8s stun
    //   CD 20/18/16/14s (-3s L15R -> 11s), mana 80/100/120/140
    //   non-disjointable by Blink, blocked by Linken's, reflected by Lotus, bounces beyond nearest enemy.
    let (mut s, [wd, foe1, foe2, foe3]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(15)
            .learn(Ab::PARALYZING_CASK, 1),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(15)
            .item("item_blink")
            .item("item_sphere")
            .item("item_lotus_orb")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(450)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .offset(0, 1200)
            .level(15)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(foe1).backpack(ItemId::LINKENS_SPHERE, 0);
    s.advance(100.ms());

    // 1. R1 lone target + Blink Dagger: non-disjointable! 80 mana (L15 WD max mana 855 -> 775), 20s CD,
    //    hits once for 55 * (1 - 0.3005) = 38..39 Magical damage. The Cask takes 12 ticks over 450u,
    //    long enough for foe1 to turn a quarter and blink.
    s.hero(foe2).at(arena_offset(0, -1200));
    s.hero(foe1).at(arena_east(450));
    s.advance(100.ms());
    let m_lone = s.checkpoint();
    s.hero(wd).cast_on(Ab::PARALYZING_CASK, foe1).until_cast();
    s.observe(wd).mana.assert_eq(775);
    s.observe(wd)
        .ability(Ab::PARALYZING_CASK)
        .cooldown
        .assert_in(Interval::data(
            "R1 Paralyzing Cask 20s CD",
            19.6.s()..=20.s(),
        ));
    s.advance(80.ms());
    s.hero(foe1)
        .use_item_on("item_blink", arena_offset(450, 550))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m_lone, foe1)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_in(Interval::data(
            "R1 Paralyzing Cask is non-disjointable by Blink (~38..40 Magical on L15 Axe)",
            37..=41,
        ));

    // 2. Two targets in bounce range (575u): R1 3 bounces (4 total hits: 55, 75, 95, 115 ->
    //    foe1 gets 55+95=150 raw (~105), foe2 gets 75+115=190 raw (~133) -> foe2 > foe1!).
    s.hero(wd).refresh();
    s.hero(foe1).refresh().at(arena_east(300));
    s.hero(foe2).refresh().at(arena_east(460));
    s.advance(100.ms());
    let m_two = s.checkpoint();
    s.hero(wd).cast_on(Ab::PARALYZING_CASK, foe1).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m_two, foe1)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_in(Interval::data(
            "R1 Cask escalating bounces on foe1 (55+95 raw -> ~104..107)",
            100..=112,
        ));
    s.observe_damage_since(m_two, foe2)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_in(Interval::data(
            "R1 Cask escalating bounces on foe2 (75+115 raw -> ~132..136)",
            128..=140,
        ));

    // 3. L15R (-3s CD -> 11s at R4) + L25R (+6 bounces -> 12 bounces, 13 hits total across 2 targets > 1500!).
    s.hero(wd)
        .level(25)
        .learn(Ab::PARALYZING_CASK, 3)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<7>())
        .refresh();
    s.hero(foe1).refresh();
    s.hero(foe2).refresh();
    s.advance(100.ms());
    let m_l25 = s.checkpoint();
    s.hero(wd).cast_on(Ab::PARALYZING_CASK, foe1).until_cast();
    s.observe(wd)
        .ability(Ab::PARALYZING_CASK)
        .cooldown
        .assert_in(Interval::data(
            "L15R -3s R4 Paralyzing Cask CD = 11s",
            10.6.s()..=11.s(),
        ));
    s.advance(5.5.s());
    // 13 hits: 100 + 120 + ... + 340 = 2860 raw (~2000 post-MR split across foe1 & foe2).
    s.observe_damage_since(m_l25, foe1)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_in(Interval::data(
            "L25R R4 Cask foe1 damage (7 hits)",
            950..=1180,
        ));
    s.observe_damage_since(m_l25, foe2)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_in(Interval::data(
            "L25R R4 Cask foe2 damage (6 hits)",
            850..=1080,
        ));

    // 4. Can bounce beyond nearest enemy (foe1 at 140, foe2 at 235, foe3 at 520 within 575u):
    //    With 12 bounces over 2 casts, farther foe3 MUST be struck!
    s.hero(foe1).refresh().at(arena_east(140));
    s.hero(foe2).refresh().at(arena_east(235));
    s.hero(foe3).refresh().at(arena_east(520));
    s.advance(100.ms());
    let m_far = s.checkpoint();
    s.hero(wd)
        .refresh()
        .cast_on(Ab::PARALYZING_CASK, foe1)
        .until_cast();
    s.advance(5.5.s());
    s.observe_damage_since(m_far, foe3)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_in(Interval::data(
            "Paralyzing Cask bounces beyond nearest enemy to farther foe3",
            60..=1600,
        ));

    // 5. Lotus Orb reflects Paralyzing Cask onto WD; Linken's Sphere blocks primary Cask!
    s.hero(foe2).at(arena_offset(0, -1200));
    s.hero(foe3).at(arena_offset(0, 1200));
    s.hero(wd).refresh();
    s.hero(foe1).refresh().at(arena_east(350));
    s.advance(100.ms());
    s.hero(foe1)
        .use_item_on("item_lotus_orb", foe1)
        .until_cast();
    let m_lotus = s.checkpoint();
    s.hero(wd).cast_on(Ab::PARALYZING_CASK, foe1).until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m_lotus, wd)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_in(Interval::data(
            "Lotus Orb reflects R4 Paralyzing Cask onto WD (~62..72)",
            58..=76,
        ));

    s.hero(wd).refresh();
    s.hero(foe1)
        .unbackpack(ItemId::LINKENS_SPHERE, 1)
        .refresh()
        .at(arena_east(350));
    s.advance(6.5.s());
    let m_linkens = s.checkpoint();
    s.hero(wd).cast_on(Ab::PARALYZING_CASK, foe1).until_cast();
    s.advance(1.s());
    s.observe_damage_since(m_linkens, foe1)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_eq(0);
    s.observe(foe1)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere triggers 14s CD on Paralyzing Cask",
            13.s()..=14.s(),
        ));
}

#[test]
fn paralyzing_cask_kaya_and_sange_backpack_mid_flight_spell_amp() {
    // R4 Paralyzing Cask (100 Magical) with Kaya & Sange (+10% spell amp):
    // Carried control = 81 in both engines; backpacked mid-flight = 73 on live Dota 7029.
    let (mut s, [wd, foe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(15)
            .learn(Ab::PARALYZING_CASK, 4)
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::AXE).east(550).level(1),
    ])
    .passive()
    .build();

    // Control: Kaya & Sange carried (100 * 1.10 * 0.7275 = 80.025 -> 81 in both engines).
    let m_carried = s.checkpoint();
    s.hero(wd).cast_on(Ab::PARALYZING_CASK, foe).until_cast();
    s.advance(1.s());
    s.observe_damage_since(m_carried, foe)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_eq(81);

    // Backpacked mid-flight (0.1s into 0.46s flight over 550u): unamped 73 on live Dota 7029.
    s.hero(wd).refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(wd).cast_on(Ab::PARALYZING_CASK, foe).until_cast();
    s.advance(100.ms());
    s.hero(wd).backpack(ItemId::KAYA_AND_SANGE, 0);
    s.advance(1.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_eq(73);
}

#[test]
fn voodoo_restoration_heals_allies_and_creeps_linger_talents_zero_mana_ice_blast_and_walk() {
    // Voodoo Restoration (`TOGGLE | IGNORE_CHANNEL`):
    //   25 activation mana, 9/12/15/18 mana/s (x0.75 L10R), 20/30/40/50 heal/s (+1% max HP/s L20L),
    //   0.5s aura linger, heals allied heroes AND allied creeps (`does_heal_all_allies = 1`),
    //   auto-toggles OFF on 0 mana, blocked by AA Ice Blast, toggling ON does NOT stop a walk,
    //   toggling OFF during Death Ward channel does NOT cancel Death Ward!
    let (mut s, [wd, ally, aa]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(20)
            .learn(Ab::VOODOO_RESTORATION, 4)
            .learn(Ab::DEATH_WARD, 1),
        Seat::rad(HeroId::AXE).east(200).level(15),
        Seat::dire(HeroId::ANCIENT_APPARITION)
            .east(800)
            .level(6)
            .learn(Ab::ICE_BLAST, 1),
    ])
    .passive()
    .build();

    // 1. Heals wounded allied hero (50 heal/s + Axe regen over 2s -> ~115 HP gained) AND allied creep
    //    (`does_heal_all_allies = 1`), and toggling OFF during Death Ward keeps Death Ward channeling
    //    while heal aura lingers 0.5s!
    let ally_creep = s.spawn_demo_melee_creep(wd, Team::Radiant, arena_offset(0, 200));
    s.unit(ally_creep).hold();
    s.hero(ally).set_pools(30, 100);
    s.advance(100.ms());
    let ally_hp0 = s.observe(ally).hp;
    // Toggle ON (never call until_cast on TOGGLE!).
    s.hero(wd).cast(Ab::VOODOO_RESTORATION);
    s.wait_effect(ally, Ef::VOODOO_RESTORATION_HEAL);
    s.observe(wd)
        .ability(Ab::VOODOO_RESTORATION)
        .on
        .assert_true();
    s.observe(ally_creep)
        .has_effect(Ef::VOODOO_RESTORATION_HEAL)
        .assert_true();
    s.advance(2.s());
    (s.observe(ally).hp - ally_hp0).assert_in(Interval::data(
        "R4 Voodoo Restoration heals wounded ally over 2s (~100..130 HP with regen)",
        95..=145,
    ));

    // Start Death Ward channel, wait 150ms into channel, then toggle Voodoo Restoration OFF (`IGNORE_CHANNEL`):
    // Death Ward continues dealing Pure damage AND Voodoo heal aura lingers 0.5s then drops!
    let m_ward = s.checkpoint();
    s.hero(wd)
        .cast_on(Ab::DEATH_WARD, arena_east(300))
        .until_cast();
    s.advance(150.ms());
    s.hero(wd).cast(Ab::VOODOO_RESTORATION);
    s.advance(150.ms());
    s.observe(ally)
        .has_effect(Ef::VOODOO_RESTORATION_HEAL)
        .assert_true();
    s.advance(1.2.s());
    s.observe(wd)
        .ability(Ab::VOODOO_RESTORATION)
        .on
        .assert_false();
    s.observe(ally)
        .has_effect(Ef::VOODOO_RESTORATION_HEAL)
        .assert_false();
    // Live Dota attributes Death Ward attacks to the ward summon unit (empty inflictor), so assert `.total()`.
    // 240 in dotaoss vs 300 on live Dota 7029 (pinned by RED death_ward_initial_shot_cadence_fires_immediately_on_spawn).
    s.observe_damage_since(m_ward, aa)
        .total()
        .assert_in(Interval::data(
            "Death Ward keeps channeling and firing Pure shots after Voodoo Restoration toggle OFF (240 dotaoss..300 live; RED death_ward_initial_shot_cadence_fires_immediately_on_spawn)",
            240..=300,
        ));
    s.hero(wd).stop();

    // 2. L10R (-25% mana upkeep) + L20L (+1% max HP/s) + auto-toggle OFF at 0 mana.
    s.hero(wd)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>())
        .refresh();
    s.advance(100.ms());
    s.hero(wd).cast(Ab::VOODOO_RESTORATION);
    s.advance(200.ms());
    s.observe(wd)
        .ability(Ab::VOODOO_RESTORATION)
        .on
        .assert_true();
    s.hero(wd).set_pools(100, 0);
    s.advance(1.s());
    s.observe(wd)
        .ability(Ab::VOODOO_RESTORATION)
        .on
        .assert_false();

    // 3. Ancient Apparition Ice Blast prevents Voodoo Restoration healing!
    s.hero(wd).refresh();
    s.hero(aa).refresh();
    s.advance(100.ms());
    s.hero(aa)
        .cast_on(Ab::ICE_BLAST, arena_east(0))
        .until_cast();
    s.advance(300.ms());
    s.hero(aa)
        .cast(Ab::ICE_BLAST_RELEASE)
        .until_effect(wd, Ef::ICE_BLAST);
    s.hero(wd).set_pools(45, 100);
    s.advance(100.ms());
    let hp_frozen = s.observe(wd).hp;
    s.hero(wd).cast(Ab::VOODOO_RESTORATION);
    s.advance(1.2.s());
    // HP cannot rise above frozen HP (Ice Blast DoT ticks it down slightly).
    (s.observe(wd).hp - hp_frozen).assert_in(Interval::data(
        "Ice Blast blocks Voodoo Restoration healing (HP drops from Ice Blast DoT)",
        -60..=0,
    ));
    s.hero(wd).cast(Ab::VOODOO_RESTORATION);
}

#[test]
fn voodoo_restoration_toggle_ignores_walk_and_tp_scroll_channel() {
    // Voodoo Restoration has `TOGGLE | IGNORE_CHANNEL`:
    // 1. Toggling ON during a walk does NOT stop the walk (`(8400, 4384) -> (9300, 4384)`).
    // 2. Toggling ON mid-TP Scroll channel completes TP to Radiant fountain with Voodoo ON!
    let start = Vec2::from_ints(8400, 4384);
    let target = Vec2::from_ints(9300, 4384);
    let (mut s, [wd, _]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .at(start)
            .level(6)
            .learn(Ab::VOODOO_RESTORATION, 1)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();

    // 1. Walk uninterrupted by Voodoo Restoration toggle.
    s.hero(wd).move_to(target);
    s.advance(500.ms());
    s.hero(wd).cast(Ab::VOODOO_RESTORATION);
    s.advance(4.s());
    s.observe(wd).pos.assert_within(
        target,
        Interval::data(
            "Voodoo Restoration toggle does not interrupt walk",
            fx(0)..=fx(20),
        ),
    );
    s.observe(wd)
        .ability(Ab::VOODOO_RESTORATION)
        .on
        .assert_true();
    s.hero(wd).cast(Ab::VOODOO_RESTORATION);
    s.advance(100.ms());

    // 2. Mid-TP Scroll channel (`IGNORE_CHANNEL`): toggling ON mid-TP keeps TP completing!
    let rad_fountain = s.fountain_pos(Team::Radiant);
    s.hero(wd)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_fountain);
    s.advance(500.ms());
    s.hero(wd).cast(Ab::VOODOO_RESTORATION);
    s.advance(3.2.s());
    s.observe(wd).pos.assert_within(
        rad_fountain,
        Interval::data("TP Scroll completes to Radiant fountain", fx(0)..=fx(900)),
    );
    s.observe(wd)
        .ability(Ab::VOODOO_RESTORATION)
        .on
        .assert_true();
}

#[test]
fn voodoo_restoration_toggle_off_reports_off_immediately_during_linger() {
    // On live Dota 7029, toggling Voodoo Restoration OFF immediately flips `ability_on` to `false`
    // even while the 0.5s `modifier_voodoo_restoration_heal` aura lingers on WD and nearby allies.
    // In dotaoss (`project.rs:3794`), `ability_on` matches ANY self-sourced modifier with inflictor
    // `VOODOO_RESTORATION`, so WD's own lingering heal buff wrongly keeps `ability_on == true` for 0.5s!
    let (mut s, [wd, ally]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(6)
            .learn(Ab::VOODOO_RESTORATION, 1),
        Seat::rad(HeroId::AXE).east(200).level(1),
    ])
    .passive()
    .build();

    // Control 1: toggled ON -> `ability_on == true` and ally gets heal buff in both engines.
    s.hero(wd).cast(Ab::VOODOO_RESTORATION);
    s.wait_effect(ally, Ef::VOODOO_RESTORATION_HEAL);
    s.observe(wd)
        .ability(Ab::VOODOO_RESTORATION)
        .on
        .assert_true();

    // Toggle OFF and check at +150ms (inside 0.5s aura linger):
    // Control 2: ally still wears lingering `VOODOO_RESTORATION_HEAL` (`true` in both engines).
    // RED: `ability_on` is already `false` on live Dota 7029 vs `true` in dotaoss!
    s.advance(200.ms());
    s.hero(wd).cast(Ab::VOODOO_RESTORATION);
    s.advance(150.ms());
    s.observe(ally)
        .has_effect(Ef::VOODOO_RESTORATION_HEAL)
        .assert_true();
    s.observe(wd)
        .ability(Ab::VOODOO_RESTORATION)
        .on
        .assert_false();

    // Control 3: after 0.5s linger expires (+600ms), both `has_effect` and `ability_on` are `false` in both engines.
    s.advance(600.ms());
    s.observe(ally)
        .has_effect(Ef::VOODOO_RESTORATION_HEAL)
        .assert_false();
    s.observe(wd)
        .ability(Ab::VOODOO_RESTORATION)
        .on
        .assert_false();
}

#[test]
fn voodoo_restoration_pulses_every_330_ms_without_drift() {
    // Live Dota 7029: `heal_interval` 0.33 s lands on ticks 10, 20, ... 90 and then 99, 109, ...:
    // the tenth pulse is 9 ticks after the ninth. Each heals 0.33 s' worth, 16.5 at rank 4.
    let (mut s, [wd, ally]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(10)
            .learn(Ab::VOODOO_RESTORATION, 4),
        Seat::rad(HeroId::PUDGE).east(150).level(20),
    ])
    .passive()
    .build();
    s.hero(ally).set_vitals(Some(500), None);
    s.advance(100.ms());
    s.hero(wd).cast(Ab::VOODOO_RESTORATION);
    s.wait_effect(ally, Ef::VOODOO_RESTORATION_HEAL);
    let mut pulses = Vec::new();
    let mut last = s.view(ally).hp;
    for tick in 1..=125 {
        s.advance(33.ms());
        let now = s.view(ally).hp;
        if now - last >= 10 {
            pulses.push(tick);
        }
        last = now;
    }
    let gaps: Vec<i32> = pulses.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert_eq!(
        gaps.iter().filter(|&&gap| gap == 9).count(),
        1,
        "{pulses:?}"
    );
    assert!(gaps.iter().all(|&gap| gap == 9 || gap == 10), "{pulses:?}");
}

#[test]
fn paralyzing_cask_bounces_onto_bkb_enemy_and_deals_reduced_magic_damage() {
    // R4 Paralyzing Cask (100 base + 20 per bounce, 6 bounces). On live Dota 7.42a (`build 7029`),
    // Cask bounces back and forth between a non-BKB target and an adjacent BKB target, dealing
    // BKB-reduced (60% MR) Magical damage to the BKB hero while BKB blocks the stun.
    let (mut s, [wd, foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(15)
            .learn(Ab::PARALYZING_CASK, 4),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(10)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(450)
            .level(10)
            .items(["item_black_king_bar", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    let mk = s.checkpoint();
    s.hero(wd).cast_on(Ab::PARALYZING_CASK, foe).until_cast();
    s.advance(3.5.s());

    // Positive control: primary non-BKB Axe takes Cask hits.
    s.observe_damage_since(mk, foe)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_in(Interval::data(
            "Non-BKB primary takes 4 Cask hits (100+140+180+220 raw * ~0.71 MR = ~456)",
            430..=485,
        ));
    // BKB Axe takes 3 bounced hits (120+160+200 = 480 raw * ~0.285 BKB MR = ~138) on live 7029.
    s.observe(bkb_foe).stunned.assert_false();
    s.observe_damage_since(mk, bkb_foe)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_in(Interval::data(
            "BKB enemy receives 3 Cask bounces (480 raw through BKB MR = ~138)",
            125..=155,
        ));
}

/// `caster` and a holder of Linken's Sphere at 300 units with Pudge 200 units behind him.
fn linkens_arena(caster: dotaoss_testkit::SeatSpec) -> (TestServer, [SeatHandle; 3]) {
    let (mut s, seats) = TestServer::arena([
        caster.level(25),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(20)
            .item("item_sphere"),
        Seat::dire(HeroId::PUDGE).east(500).level(20),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    (s, seats)
}

#[test]
#[ignore = "pv3 RED: a Paralyzing Cask blocked by Linken's Sphere does not bounce on"]
fn paralyzing_cask_blocked_by_linkens_bounces_on_to_the_next_enemy() {
    let (mut s, [doctor, blocker, next]) =
        linkens_arena(Seat::rad(HeroId::WITCH_DOCTOR).learn(Ab::PARALYZING_CASK, 4));
    s.hero(doctor)
        .cast_on(Ab::PARALYZING_CASK, blocker)
        .until_cast();
    s.advance(400.ms());
    s.observe_damage(blocker).assert_eq(0);
    s.advance(500.ms());
    s.observe(next).stunned.assert_true();
    s.observe_damage(next)
        .by_ability(Ab::PARALYZING_CASK)
        .assert_gt(0);
}

/// Each bounce waits 0.1 s and then flies at 1,200: over 250 units six of them take 1.85 s.
#[test]
#[ignore = "pv3 RED: a Paralyzing Cask leaves for its next target before its 0.1 s are over"]
fn paralyzing_cask_waits_a_tenth_of_a_second_before_every_bounce() {
    let (mut s, [wd, foe]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(20)
            .learn(Ab::PARALYZING_CASK, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(20)
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    let creep = s.spawn_demo_lane_creep(
        wd,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        arena_offset(300, 250),
    );
    s.hero(wd)
        .cast_on(Ab::PARALYZING_CASK, foe)
        .until_damage_on(foe);
    s.advance(1750.ms());
    s.observe_damage(creep).assert_eq(120 + 160 + 200);
    s.observe_damage(foe).assert_in(Interval::data(
        "the first, third and fifth blow, 100 + 140 + 180 less 30%",
        290..=296,
    ));
}
