//! Base stats, level growth, Eelskin innate (incl. L15L + Break), Mirror Image (Q), and stat talents for Naga Siren.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn naga_siren_base_stats_eelskin_break_and_l25l_agi_talent() {
    // Naga Siren 7.42a (Agility): STR 21 (+2.4), AGI 22 (+3.4), INT 19 (+2.0), base armor 1,
    // dmg 23..25 (L1 avg 24 + 22 = 46), MS 330, range 150.
    // L1: HP 200+420=620, Mana 75+228=303, Armor 1+22/6=4.667.
    // Eelskin Innate (breakable): 5% + 0.1%/lvl evasion (+3% L15L `TalentSlot::of::<2>()`) per Naga in 1200u.
    // (6-Naga Eelskin + L15L evasion vs Break is also covered in `legacy_non_vscript.rs`,
    // because dotaoss illusion disguise blocks enemy `attack(naga)` while VScript `SetIdleAcquire(false)`
    // disables `AttackMove` acquisition in Dota 7029.)
    // L25L (`TalentSlot::of::<6>()`): +25 AGI (+25 dmg, +4.167 armor).
    let (mut s, [naga, nyx]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .level(6)
            .offset(0, 140)
            .skills(&[(Ab::VENDETTA, 1)]),
    ])
    .passive()
    .build();

    s.advance(100.ms());
    s.observe(naga).max_hp.assert_eq(620);
    s.observe(naga).max_mana.assert_eq(303);
    s.observe(naga).move_speed.assert_eq(fx(330));
    s.observe(naga).armor.assert_in(Interval::data(
        "L1 Naga armor 1 + 22/6 = 4.667",
        Fixed::from_ratio(464, 100)..=Fixed::from_ratio(470, 100),
    ));
    s.observe(naga)
        .attack_damage
        .assert_in(Interval::data("L1 Naga avg dmg 24 + 22 = 46", 45..=47));
    s.observe(naga).has_effect(Ef::NAGA_EELSKIN).assert_true();

    // Break (Nyx Vendetta, 4s) applies cleanly and clears after 4s!
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(nyx).attack(naga).until_hit_on(naga);
    s.hero(nyx).stop();
    s.observe(naga).broken.assert_true();
    s.advance(4.2.s());
    s.observe(naga).broken.assert_false();

    // L25 + L25L (+25 AGI `TalentSlot::of::<6>()`):
    // L25 base AGI = 22 + 24*3.4 = 103.6 -> avg dmg 24 + 103.6 = 127.6, armor 1 + 103.6/6 = 18.27.
    // +25 AGI -> avg dmg 152.6, armor 22.43!
    s.hero(naga).level(25);
    s.advance(100.ms());
    s.observe(naga)
        .attack_damage
        .assert_in(Interval::data("L25 base avg dmg = 127..128", 126..=129));
    s.hero(naga).talent(TalentSlot::of::<6>());
    s.advance(100.ms());
    s.observe(naga).attack_damage.assert_in(Interval::data(
        "L25 + L25L (+25 AGI) avg dmg = 152..153",
        151..=154,
    ));
    s.observe(naga).armor.assert_in(Interval::data(
        "L25 + L25L armor = 1 + 128.6/6 = 22.43",
        Fixed::from_ratio(2220, 100)..=Fixed::from_ratio(2260, 100),
    ));
}

#[test]
fn naga_siren_exact_str_agi_growth_at_l6_l11_and_l21() {
    // Probes fractional STR (+2.4) and AGI (+3.4) growth at exact integer milestones L6, L11, L21.
    // L6:  STR 33 (HP 860),  AGI 39 (armor 7.500),  INT 29 (Mana 423)
    // L11: STR 45 (HP 1100), AGI 56 (armor 10.333), INT 39 (Mana 543)
    // L21: STR 69 (HP 1580), AGI 90 (armor 16.000), INT 59 (Mana 783)
    let (mut s, [naga, _]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(600),
    ])
    .passive()
    .build();

    // Control: L1 exact stats.
    s.observe(naga).max_hp.assert_eq(620);
    s.observe(naga).max_mana.assert_eq(303);

    s.hero(naga).level(6);
    s.advance(100.ms());
    s.observe(naga).max_hp.assert_eq(860);
    s.observe(naga).max_mana.assert_eq(423);
    s.observe(naga).armor.assert_in(Interval::data(
        "L6 Naga armor = 7.50",
        Fixed::from_ratio(748, 100)..=Fixed::from_ratio(752, 100),
    ));

    s.hero(naga).level(11);
    s.advance(100.ms());
    s.observe(naga).max_hp.assert_eq(1100);
    s.observe(naga).max_mana.assert_eq(543);
    s.observe(naga).armor.assert_in(Interval::data(
        "L11 Naga armor = 10.333",
        Fixed::from_ratio(1030, 100)..=Fixed::from_ratio(1037, 100),
    ));

    s.hero(naga).level(21);
    s.advance(100.ms());
    s.observe(naga).max_hp.assert_eq(1580);
    s.observe(naga).max_mana.assert_eq(783);
    s.observe(naga).armor.assert_in(Interval::data(
        "L21 Naga armor = 16.00",
        Fixed::from_ratio(1597, 100)..=Fixed::from_ratio(1603, 100),
    ));
}

#[test]
fn naga_siren_eelskin_innate_reports_level_1_at_spawn() {
    // Verifies Eelskin innate reports level 1 at L1 spawn in both Dota 7029 and dotaoss.
    let (mut s, [naga, _]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(600),
    ])
    .passive()
    .build();

    s.advance(100.ms());
    s.observe(naga).max_hp.assert_eq(620);
    s.observe(naga).ability(Ab::EELSKIN).level.assert_eq(1);
}

#[test]
fn naga_siren_mirror_image_rank_sweep_dispel_invuln_disjoint_l15r_l20l_l25r_and_duration() {
    // Mirror Image (Q): mana 75/90/105/120, CD 40/35/30/25s (-6s L20L `TalentSlot::of::<4>()` = 19s),
    // cast point 0.4s, invuln 0.5s, Basic dispel on cast, disjoints projectiles,
    // 3 illusions (+1 L25R `TalentSlot::of::<7>()` = 4),
    // outgoing 25/30/35/40% (+10% L15R `TalentSlot::of::<3>()` = 50%), incoming 350%, duration 26s.
    let (mut s, [naga, foe, sven]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(25)
            .skills(&[(Ab::MIRROR_IMAGE, 1)]),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(6)
            .east(550)
            .skills(&[(Ab::STORM_BOLT, 1)])
            .item(ItemId::DIFFUSAL_BLADE)
            .item("item_shivas_guard"),
    ])
    .passive()
    .build();

    // Rank sweep R1..R4: mana 75/90/105/120, CD 40/35/30/25s; R1 Basic-dispels Diffusal slow,
    // disjoints Sven Storm Bolt mid-flight (550u / 950 speed = 0.58s > 0.4s cast point), & grants 0.5s invuln!
    for (rank, mana_cost, cd_ms) in [
        (1u8, 75, 40_000u64),
        (2, 90, 35_000),
        (3, 105, 30_000),
        (4, 120, 25_000),
    ] {
        if rank > 1 {
            s.hero(naga).learn(Ab::MIRROR_IMAGE, 1);
        }
        s.hero(naga).refresh_hero(true, true);
        let m_disj = s.checkpoint();
        if rank == 1 {
            s.hero(sven)
                .use_item_on(ItemId::DIFFUSAL_BLADE, naga)
                .until_cast();
            s.observe(naga)
                .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
                .assert_true();
            s.hero(sven).cast_on(Ab::STORM_BOLT, naga).until_cast();
        }
        s.set_mana(naga, 400);
        s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
        s.observe(naga).mana.assert_in(Interval::data(
            "Mirror Image mana cost 75/90/105/120",
            (400 - mana_cost - 2)..=(400 - mana_cost + 6),
        ));
        s.observe(naga)
            .ability(Ab::MIRROR_IMAGE)
            .cooldown
            .assert_in(Interval::data(
                "Mirror Image CD 40/35/30/25s",
                (cd_ms - 250).ms()..=(cd_ms + 50).ms(),
            ));
        if rank == 1 {
            // Invuln lasts 0.5s; Storm Bolt disjointed; Basic dispel removes Diffusal slow by split end!
            s.advance(200.ms());
            s.observe(naga).invulnerable.assert_true();
            s.advance(600.ms());
            s.observe(naga)
                .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
                .assert_false();
            s.observe(naga).move_speed.assert_eq(fx(330));
            s.observe(naga).stunned.assert_false();
            s.observe_damage_since(m_disj, naga)
                .by_ability(Ab::STORM_BOLT)
                .assert_eq(0);
        } else {
            s.advance(600.ms());
        }
    }

    // Check 350% incoming damage via Shiva's Guard Arctic Blast (200 Magical, no-target AoE):
    // Illusions have flat 25% base MR (0.75x, no INT MR): 200 * 0.75 * 3.5 = 525 dmg!
    let ill_base = s.illusion(naga, 0);
    s.unit(ill_base).at(arena_east(460)).hold();
    let m_inc = s.checkpoint();
    s.hero(sven).use_item("item_shivas_guard").until_cast();
    s.advance(700.ms());
    s.observe_damage_since(m_inc, ill_base)
        .assert_in(Interval::data(
            "Mirror Image 350% incoming Shiva's Blast (200 * 0.75 * 3.5 = 525)",
            515..=535,
        ));

    // R4 base outgoing (40%) on clean L1 Lion (armor 3.0 -> 0.8475x, L25 Naga avg dmg ~127.6):
    //   127.6 * 0.40 * 0.8475 = 43.2 dmg!
    s.unit(ill_base).at(arena_east(230)).hold();
    let m_base = s.checkpoint();
    s.unit(ill_base).attack(foe).until_hit_on(foe);
    s.unit(ill_base).stop();
    s.observe_damage_since(m_base, foe)
        .by_attack()
        .assert_in(Interval::data(
            "R4 Mirror Image 40% outgoing dmg on L1 Lion = ~43",
            38..=49,
        ));

    // L20L (-6s -> 19s CD), L15R (+10% -> 50% outgoing), L25R (+1 -> 4th illusion index 3)!
    s.hero(naga)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.observe(naga)
        .ability(Ab::MIRROR_IMAGE)
        .cooldown
        .assert_in(Interval::data(
            "R4 + L20L -6s CD = 19s",
            18750.ms()..=19050.ms(),
        ));
    s.advance(600.ms());

    // 4th illusion (ordinal 3) spawned & deals 50% outgoing (~54 dmg on L1 Lion)!
    let ill_4th = s.illusion(naga, 3);
    s.observe(ill_4th).alive.assert_true();
    s.unit(ill_4th).at(arena_east(230)).hold();
    let m_l15 = s.checkpoint();
    s.unit(ill_4th).attack(foe).until_hit_on(foe);
    s.unit(ill_4th).stop();
    s.observe_damage_since(m_l15, foe)
        .by_attack()
        .assert_in(Interval::data(
            "R4 + L15R 50% outgoing dmg on L1 Lion = ~54",
            49..=60,
        ));

    // Duration 26s: alive at +24s, expired at +27s!
    s.advance(23.5.s());
    s.observe(ill_4th).alive.assert_true();
    s.advance(3.5.s());
    s.observe(ill_4th).alive.assert_false();
}

#[test]
fn naga_siren_mirror_image_basic_dispel_fires_at_split_end_not_cast_start() {
    // Measured on live Dota 7029, 5 runs of 5:
    // Diffusal Blade slow lasts 4.0s. Cast Mirror Image (0.5s invuln split):
    //   - Control 1: Diffusal slow is present before Mirror Image.
    //   - Target property (+0.2s mid-invuln split): live Dota 7029 STILL has Diffusal slow active
    //     (`true`).
    //   - Control 2 (+0.7s after split ends, well before 4.0s): slow IS dispelled (`false`, 330 MS).
    let (mut s, [naga, foe]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(1)
            .skills(&[(Ab::MIRROR_IMAGE, 1)]),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item(ItemId::DIFFUSAL_BLADE),
    ])
    .passive()
    .build();

    s.hero(foe)
        .use_item_on(ItemId::DIFFUSAL_BLADE, naga)
        .until_cast();
    // Control 1: Diffusal slow applied.
    s.observe(naga)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();

    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.advance(200.ms());
    // Mid-split (+0.2s into 0.5s invuln): live Dota 7029 has NOT dispelled yet (slow still active)!
    s.observe(naga).invulnerable.assert_true();
    s.observe(naga)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();

    // Control 2: After 0.5s split completes (+0.7s total, well before 4s slow expiry), slow IS dispelled!
    s.advance(500.ms());
    s.observe(naga)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
    s.observe(naga).move_speed.assert_eq(fx(330));
}

/// Naga Siren Mirror Image split invulnerability must set `disarmed`.
///
/// - Dota `7.42a`: After Mirror Image's basic dispel clears prior disarm, Mirror Image itself
///   applies `stunned=true, disarmed=true, invulnerable=true` during the split window.
/// - `DotaOSS`: `cast_mirror_image` omits `ModFlags::DISARMED` (`disarmed=false`).
/// - Root cause: `crates/dotaoss_server/src/game/systems/naga_siren.rs:124-127`.
/// - Bug class: Hero ability ModFlags omission.
#[test]
fn dotaoss_bug_naga_siren_mirror_image_invuln_missing_disarmed() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [naga, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_naga_siren"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("naga_siren_mirror_image"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(naga).cast(ab("naga_siren_mirror_image"));
    s.advance(0.55.s());

    let obs = s.observe(naga);
    obs.invulnerable.assert_true();
    obs.stunned.assert_true();
    obs.disarmed.assert_true();
}

#[test]
fn mirror_image_illusions_attack_an_enemy_nearby_on_their_own() {
    // Dota 7029: no order given, the three illusions reach Lion 500 units away and hit it first
    // 1.6 s after they appear.
    let (mut s, [naga, foe]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(20)
            .learn(Ab::MIRROR_IMAGE, 4)
            .disarmed(),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(20)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();
    let start = s.checkpoint();
    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.advance(1.s());
    // Control: all three are out and may act.
    for index in 0..3 {
        let image = s.illusion(naga, index);
        s.observe(image).stunned.assert_false();
        s.observe(image).disarmed.assert_false();
    }
    s.advance(3.s());
    s.observe_damage_since(start, foe).assert_in(Interval::data(
        "3 illusions, 2 or 3 hits of 30 each (live act 240..270)",
        180..=270,
    ));
}

#[test]
fn mirror_image_projects_out_of_game_and_hidden_body_like_manta() {
    use dotaoss_proto::StatusFlags;

    // Control: Manta Style sets INVULNERABLE | OUT_OF_GAME | HIDDEN_BODY.
    {
        let (mut s, [jugg, _foe]) = TestServer::arena([
            Seat::rad(HeroId::JUGGERNAUT).level(18).item(ItemId::MANTA),
            Seat::dire(HeroId::AXE).east(800),
        ])
        .passive()
        .build();
        s.hero(jugg).use_item(ItemId::MANTA).until_cast();
        s.advance(34.ms());
        let v = s.view(jugg);
        assert!(v.has_status(StatusFlags::INVULNERABLE));
        assert!(v.has_status(StatusFlags::OUT_OF_GAME));
        assert!(v.has_status(StatusFlags::HIDDEN_BODY));
        assert!(!v.has_world_body());
    }

    // Naga Siren Mirror Image (0.5s split): must set OUT_OF_GAME & HIDDEN_BODY.
    {
        let (mut s, [naga, _foe]) = TestServer::arena([
            Seat::rad(HeroId::NAGA_SIREN)
                .level(18)
                .learn(Ab::MIRROR_IMAGE, 4),
            Seat::dire(HeroId::AXE).east(800),
        ])
        .passive()
        .build();
        s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
        s.advance(150.ms());
        let v = s.view(naga);
        assert!(v.has_status(StatusFlags::INVULNERABLE));
        assert!(
            v.has_status(StatusFlags::OUT_OF_GAME) && v.has_status(StatusFlags::HIDDEN_BODY),
            "Naga Mirror Image must project OUT_OF_GAME and HIDDEN_BODY (bits={:#x})",
            v.statuses.bits
        );
    }
}

/// Parity contract (code audit): breaking real Naga Siren drops Eelskin evasion ONLY on real Naga; her
/// unbroken Mirror Image illusions keep Eelskin (`naga_siren.rs:635` applies `owner_broken` to all).
#[test]
fn breaking_real_naga_does_not_suppress_unbroken_illusions_eelskin() {
    let (mut s, [naga, _foe]) = TestServer::arena([
        Seat::rad(HeroId::NAGA_SIREN)
            .level(18)
            .learn(Ab::MIRROR_IMAGE, 4),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.advance(700.ms());
    let ill = s.illusion(naga, 0);
    s.advance(200.ms());
    let ev_before = s.unit_view(ill).evasion;
    assert!(
        ev_before >= Fixed::from_ratio(15, 100),
        "control: Naga Mirror Image illusion has Eelskin evasion before Break (got {ev_before})"
    );
    // Break ONLY real Naga Siren (NOT the illusion).
    s.hero(naga).break_passives(5.s());
    s.advance(200.ms());
    assert_eq!(
        s.view(naga).evasion,
        Fixed::ZERO,
        "control: Broken real Naga loses Eelskin evasion"
    );
    let ev_after = s.unit_view(ill).evasion;
    assert!(
        ev_after >= Fixed::from_ratio(15, 100),
        "unbroken Naga illusion must keep Eelskin evasion when only real Naga is Broken (got {ev_after})"
    );
}

#[test]
fn blink_onto_splitting_naga_siren_ends_separated() {
    // Regression (`OS-014` / P1-2): Mirror Image sets `PHASED` during the split; when an enemy
    // blinks onto Naga's spot at 0, 67, or 134 ms after cast, Naga must settle clear when the
    // split finishes instead of staying stacked at distance 0.
    for delay_ms in [0u64, 67, 134] {
        let (mut s, [naga, axe]) = TestServer::arena([
            Seat::rad(HeroId::NAGA_SIREN)
                .level(18)
                .learn(Ab::MIRROR_IMAGE, 4),
            Seat::dire(HeroId::AXE)
                .east(500)
                .level(18)
                .item("item_blink"),
        ])
        .passive()
        .build();
        s.advance(100.ms());
        let naga_spot = s.view(naga).pos;

        s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
        if delay_ms > 0 {
            s.advance(delay_ms.ms());
        }
        s.hero(axe)
            .use_item_on("item_blink", naga_spot)
            .until_cast();
        s.advance(2.s());

        let npos = s.view(naga).pos;
        let apos = s.view(axe).pos;
        let dist = dotaoss_core::isqrt64(npos.distance_squared(apos)) / i64::from(Fixed::ONE.raw);
        assert!(
            dist >= 48,
            "delay={delay_ms}ms: Naga and Blinking Axe must end cleanly separated (>=48u), got dist={dist} (naga={npos:?}, axe={apos:?})"
        );
    }
}
