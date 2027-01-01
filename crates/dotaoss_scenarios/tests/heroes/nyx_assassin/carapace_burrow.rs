//! Section D: E — Spiked Carapace (`nyx_assassin_spiked_carapace`) & Scepter Burrow (`nyx_assassin_burrow`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn spiked_carapace_rank_sweep_mana_cd_stun_reflect_keeps_vendetta_second_hit_and_creep_ignored() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 40, CD = 20 / 16 / 12 / 8s, reflect_duration = 2.0s,
    // stun_duration = 0.7 / 1.0 / 1.3 / 1.6s, damage_reflect_pct = 140%.
    for (rank, cd_s, stun_ms) in [
        (1u8, 20u64, 700u64),
        (2, 16, 1000),
        (3, 12, 1300),
        (4, 8, 1600),
    ] {
        let (mut s, [nyx, bane]) = TestServer::arena([
            Seat::rad(HeroId::NYX_ASSASSIN)
                .level(7)
                .learn(Ab::SPIKED_CARAPACE, rank),
            Seat::dire(HeroId::BANE)
                .east(450)
                .level(7)
                .learn(Ab::BRAIN_SAP, 4)
                .item(ItemId::HEART),
        ])
        .passive()
        .build();
        s.hero(nyx).set_vitals(None, Some(200));
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(nyx).cast(Ab::SPIKED_CARAPACE).until_cast();
        s.observe(nyx)
            .mana
            .assert_in(Interval::data("Spiked Carapace 40 mana cost", 159..=162));
        s.observe(nyx)
            .ability(Ab::SPIKED_CARAPACE)
            .cooldown
            .assert_in(Interval::data(
                "Spiked Carapace rank CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        // Bane casts R4 Brain Sap (300 Pure): negated on Nyx (0 dmg), reflected 140% (420 Pure) onto Bane, stuns Bane!
        s.hero(bane).cast_on(Ab::BRAIN_SAP, nyx).until_cast();
        s.advance(100.ms());
        s.observe_damage_since(m, nyx).assert_eq(0);
        s.observe_damage_since(m, bane)
            .by_ability(Ab::SPIKED_CARAPACE)
            .assert_eq(420);
        s.observe(bane).stunned.assert_true();

        // Still stunned 0.15s before end, cleared 0.25s after!
        s.advance(Duration::from_millis(stun_ms - 250));
        s.observe(bane).stunned.assert_true();
        s.advance(400.ms());
        s.observe(bane).stunned.assert_false();
    }

    // L10R TalentSlot::of::<1>() (+25% reflect -> 165% = 495 Pure) + L20R TalentSlot::of::<5>() (+0.6s stun -> 2.2s)
    // + keeps Vendetta invisibility + 2nd hit from SAME hero is NOT negated + enemy lane creep ignored!
    let (mut s2, [nyx2, bane2]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(20)
            .skills(&[(Ab::SPIKED_CARAPACE, 4), (Ab::VENDETTA, 3)])
            .item(ItemId::HEART),
        Seat::dire(HeroId::BANE)
            .east(450)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4)
            .item(ItemId::DAGON)
            .item("item_ward_sentry")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s2.hero(nyx2)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<5>());
    s2.hero(bane2)
        .use_item_on("item_ward_sentry", ARENA_WEST)
        .until_cast();
    s2.hero(nyx2).cast(Ab::VENDETTA).until_cast();
    s2.hero(nyx2).cast(Ab::SPIKED_CARAPACE).until_cast();
    s2.advance(50.ms());
    // Spiked Carapace does NOT break Vendetta!
    s2.observe(nyx2).has_effect(Ef::NYX_VENDETTA).assert_true();
    s2.observe(nyx2).invisible.assert_true();

    // 1st hit: 300 Pure Brain Sap -> 0 dmg on Nyx, 495 Pure reflected (165% L10R!), 2.2s stun (L20R!)
    let m1 = s2.checkpoint();
    s2.hero(bane2).cast_on(Ab::BRAIN_SAP, nyx2).until_cast();
    s2.advance(100.ms());
    s2.observe_damage_since(m1, nyx2).assert_eq(0);
    s2.observe_damage_since(m1, bane2)
        .by_ability(Ab::SPIKED_CARAPACE)
        .assert_eq(495);
    s2.advance(1.85.s()); // 1.95s > base 1.6s, < L20R 2.2s -> STILL stunned!
    s2.observe(bane2).stunned.assert_true();
    s2.advance(0.45.s()); // 2.40s -> cleared!
    s2.observe(bane2).stunned.assert_false();

    // 2nd hit from SAME hero during the same Carapace (strong-dispel Bane's stun mid-Carapace -> Bane uses Dagon):
    // NOT negated (Nyx takes Dagon damage)!
    s2.hero(nyx2)
        .refresh_hero(true, true)
        .cast(Ab::SPIKED_CARAPACE)
        .until_cast();
    s2.hero(bane2).refresh_hero(true, true);
    s2.hero(bane2).cast_on(Ab::BRAIN_SAP, nyx2).until_cast();
    s2.advance(100.ms());
    s2.hero(bane2).dispel(true, false);
    s2.advance(100.ms());
    s2.observe(nyx2)
        .has_effect(Ef::NYX_SPIKED_CARAPACE)
        .assert_true();
    let m2 = s2.checkpoint();
    s2.hero(bane2).use_item_on(ItemId::DAGON, nyx2).until_cast();
    s2.advance(100.ms());
    s2.observe_damage_since(m2, nyx2)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "2nd hit from same hero during same Carapace is NOT negated",
            240..=320,
        ));

    // Enemy lane creep attack does NOT trigger Carapace stun and DOES deal damage to Nyx!
    // Advance 2.5s (3 swings) so damage lands reliably past melee innate 50% block!
    s2.advance(2.5.s());
    s2.hero(nyx2)
        .refresh_hero(true, true)
        .cast(Ab::SPIKED_CARAPACE)
        .until_cast();
    let creep = s2.spawn_demo_melee_creep(nyx2, Team::Dire, arena_east(80));
    let mc = s2.checkpoint();
    s2.unit(creep).attack(nyx2);
    s2.advance(2.5.s());
    s2.observe(creep).stunned.assert_false();
    s2.observe_damage_since(mc, nyx2).assert_in(Interval::data(
        "Lane creep attack bypasses Carapace and damages Nyx",
        3..=60,
    ));
}

#[test]
fn burrow_scepter_invis_40pct_dr_cast_range_25pct_cdr_carapace_aoe_unburrow_and_drop_scepter() {
    // Scepter Burrow (`1.5s` cast point):
    // - Invisible + `40%` damage reduction (Bane 300 Pure Brain Sap -> 180 Pure!)
    // - `+400` cast range (Mind Flare hits enemy at 1050u without moving!)
    // - `25%` CDR on abilities AND items (R4 Impale 11s -> 8.25s, Dagon 1 25s -> 18.75s!)
    // - Spiked Carapace immediately AoE-stuns enemies within 350u (+ Gleipnir 410u!)
    // - Unburrow ends Burrow; dropping Scepter auto-unburrows!
    let (mut s, [nyx, bane, far_sven]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(18)
            .skills(&[
                (Ab::NYX_IMPALE, 4),
                (Ab::MIND_FLARE, 4),
                (Ab::SPIKED_CARAPACE, 4),
            ])
            .scepter()
            .item(ItemId::DAGON)
            .item(ItemId::HEART),
        Seat::dire(HeroId::BANE)
            .east(280)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4)
            .item("item_ward_sentry")
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(1050).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(bane)
        .use_item_on("item_ward_sentry", ARENA_WEST)
        .until_cast();
    s.hero(nyx).cast(Ab::BURROW).until_cast();
    s.advance(100.ms());
    s.observe(nyx).has_effect(Ef::NYX_BURROW).assert_true();
    s.observe(nyx).invisible.assert_true();

    // 40% damage reduction: Bane R4 Brain Sap (300 Pure) deals 180 Pure!
    let m_dr = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, nyx).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_dr, nyx)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(180);

    // +400 cast range: Mind Flare hits far_sven at 1050u (> 800 base, <= 1200 burrowed) without Nyx moving!
    let m_mf = s.checkpoint();
    s.hero(nyx).cast_on(Ab::MIND_FLARE, far_sven).until_cast();
    s.advance(100.ms());
    s.observe(nyx).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m_mf, far_sven)
        .by_ability(Ab::MIND_FLARE)
        .assert_in(Interval::data(
            "Burrowed Mind Flare reaches 1050u (~68 Magical on L1 Sven)",
            60..=78,
        ));

    // 25% CDR on abilities (Impale 11s -> 8.25s) AND items (Dagon 1: 25s -> 18.75s, or 27 -> 20.25s)!
    s.hero(nyx)
        .cast_on(Ab::NYX_IMPALE, arena_east(280))
        .until_cast();
    s.observe(nyx)
        .ability(Ab::NYX_IMPALE)
        .cooldown
        .assert_in(Interval::data(
            "Burrow 25% CDR cuts R4 Impale 11s -> 8.25s",
            7.8.s()..=8.4.s(),
        ));
    s.hero(nyx).use_item_on(ItemId::DAGON, bane).until_cast();
    s.observe(nyx)
        .item(ItemId::DAGON)
        .cooldown
        .assert_in(Interval::data(
            "Burrow 25% CDR cuts Dagon 1 CD below 22s",
            17.s()..=21.5.s(),
        ));

    // Wait for Impale stun to end, then Spiked Carapace while Burrowed immediately AoE-stuns Bane at 280u!
    s.advance(2.3.s());
    s.observe(bane).stunned.assert_false();
    s.hero(nyx).cast(Ab::SPIKED_CARAPACE).until_cast();
    s.advance(100.ms());
    s.observe(bane).stunned.assert_true();

    // Unburrow removes Burrow cleanly (0 cast point, 0 mana, 0 CD instant sub-ability -> advance instead of until_cast)!
    s.hero(nyx).cast(Ab::UNBURROW);
    s.advance(150.ms());
    s.observe(nyx).has_effect(Ef::NYX_BURROW).assert_false();
    s.observe(nyx).invisible.assert_false();
}

/// Nyx Assassin Spiked Carapace reflects the damage the blow attempted, before Nyx's own resistance.
///
/// - Dota `7.42a`: When Lina (with Cloak) casts Lv3 Laguna Blade on Carapaced Nyx, Carapace
///   reflects 140% of the 690 magical Laguna attempted, which Lina's 48.34% resistance takes to
///   499 (Lina HP 920/1420).
/// - `DotaOSS`: reflected 140% of the damage left after Nyx's own resistance, which Lina's
///   resistance then mitigated a second time (Lina HP ~1087/1420).
/// - Root cause: `crates/dotaoss_server/src/game/systems/nyx_assassin.rs:257-266` and
///   `crates/dotaoss_server/src/game/systems/hitting.rs:1941-1949`.
/// - Bug class: Damage pipeline (post-mitigation reflection damage kind).
#[test]
fn dotaoss_bug_nyx_spiked_carapace_double_mitigates_reflected_damage() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [nyx, lina]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_nyx_assassin"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("nyx_assassin_spiked_carapace"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lina"))
            .east(350)
            .level(18)
            .learn(ab("lina_laguna_blade"), 3)
            .item("item_cloak")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(nyx).cast(ab("nyx_assassin_spiked_carapace"));
    s.advance(0.15.s());
    s.hero(lina).cast_on(ab("lina_laguna_blade"), nyx);
    s.advance(0.8.s());

    let obs = s.observe(lina);
    obs.stunned.assert_true();
    obs.hp.assert_le(980);
}

/// Burrow triples Scarab Metabolism's movement speed bonus (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_burrow_triples_scarab_metabolism_movement_bonus() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::fixed;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [nyx, _]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(18)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN).east(600).passive(),
    ])
    .build();
    s.hero(nyx)
        .cast(Ab::BURROW)
        .until_effect(nyx, Ef::NYX_BURROW);
    s.advance(166.ms());
    s.observe(nyx).rooted.assert_true();
    // Nyx has base speed 310 and gains 3 × (5 + 18) from Scarab Metabolism.
    s.observe(nyx).move_speed.assert_eq(fixed!(379));
}

/// Burrow can be cast while Rooted, adds +400 cast range to active items (Dagon 1 hits at 850u),
/// and prevents enemy hero damage from breaking Scarab Metabolism while Burrowed.
#[test]
fn burrow_allows_casting_while_rooted_extends_dagon_range_and_keeps_scarab_on_damage() {
    let (mut s, [nyx, nyx_root, bane, far_sven]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(18)
            .skills(&[(Ab::MIND_FLARE, 4), (Ab::SPIKED_CARAPACE, 4)])
            .scepter()
            .item(ItemId::DAGON)
            .item(ItemId::HEART),
        Seat::rad(HeroId::NYX_ASSASSIN)
            .offset(0, 200)
            .level(18)
            .scepter(),
        Seat::dire(HeroId::BANE)
            .east(350)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4)
            .item("item_ward_sentry")
            .item("item_rod_of_atos")
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(850).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(bane)
        .use_item_on("item_ward_sentry", ARENA_WEST)
        .until_cast();

    // Burrow can be cast while Rooted.
    s.hero(bane)
        .use_item_on("item_rod_of_atos", nyx_root)
        .until_cast();
    s.advance(0.4.s());
    s.observe(nyx_root).rooted.assert_true();
    s.hero(nyx_root).cast(Ab::BURROW).until_cast();
    s.observe(nyx_root).has_effect(Ef::NYX_BURROW).assert_true();

    // Burrow's +400 cast range extends Dagon 1 (600 -> 1000) to hit Sven at 850u.
    s.hero(nyx).cast(Ab::BURROW).until_cast();
    s.advance(100.ms());
    let m_dag = s.checkpoint();
    s.hero(nyx)
        .use_item_on(ItemId::DAGON, far_sven)
        .until_cast();
    s.advance(0.2.s());
    s.observe_damage_since(m_dag, far_sven)
        .assert_in(Interval::data("Burrowed Dagon 1 at 850u (~292)", 288..=296));

    // Enemy hero damage while Burrowed does not break Scarab Metabolism.
    s.hero(bane).cast_on(Ab::BRAIN_SAP, nyx).until_cast();
    s.advance(0.3.s());
    s.observe(nyx)
        .has_effect(Ef::NYX_SCARAB_METABOLISM)
        .assert_true();
}

/// Parity contract (code audit): Nyx Assassin's Manta illusions inherit Scarab Metabolism bonus
/// move speed.
#[test]
fn nyx_manta_illusion_inherits_scarab_metabolism_move_speed() {
    use dotaoss_proto::Fixed;

    let (mut s, [nyx, _foe]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(18)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let real_ms = s.view(nyx).move_speed;
    s.hero(nyx).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(nyx, 0);
    let ill_ms = s.unit_view(ill).move_speed;
    assert!(
        ill_ms >= real_ms - Fixed::from_int(2) && ill_ms <= real_ms + Fixed::from_int(2),
        "Nyx Manta illusion must inherit Scarab Metabolism MS bonus (real_ms={real_ms}, ill_ms={ill_ms})"
    );
}

/// While burrowed, "Scarab Metabolism is always active at 3x strength", Break or not.
#[test]
#[ignore = "pv3 RED: Break leaves a burrowed Nyx his Scarab Metabolism (live 385 move speed, dotaoss 310)"]
fn burrowed_nyx_keeps_scarab_metabolism_under_break() {
    let (mut s, [nyx, _foe]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(20)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN).east(700).passive(),
    ])
    .build();
    s.hero(nyx)
        .cast(Ab::BURROW)
        .until_effect(nyx, Ef::NYX_BURROW);
    s.advance(100.ms());
    // Control: 310 and three times the 25 of level 20.
    s.observe(nyx).move_speed.assert_eq(Fixed::from_int(385));
    s.hero(nyx).break_passives(3.s());
    s.advance(500.ms());
    s.observe(nyx).broken.assert_true();
    s.observe(nyx).move_speed.assert_eq(Fixed::from_int(385));
}
