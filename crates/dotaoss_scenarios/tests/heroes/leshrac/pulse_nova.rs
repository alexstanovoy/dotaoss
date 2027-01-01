//! Pulse Nova (R) ranks, activation/drain/OOM, L15L resistance, L20L damage, L25L lightning,
//! live rank-up/talent while ON, BKB, Silence/Stun, Kaya drop, Manta illusion, and TP Scroll.

use dotaoss_proto::{
    AbilityId as Ab, CreepTier, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
    UnitKind, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    offset,
};

use super::{fx, leshrac_passive_vs_axe, leshrac_vs_axe, use_bkb};

fn toggle_pulse_nova_on(s: &mut TestServer, lesh: SeatHandle) {
    s.hero(lesh)
        .cast(Ab::PULSE_NOVA)
        .until_effect(lesh, Ef::LESHRAC_PULSE_NOVA);
}

fn toggle_pulse_nova_off(s: &mut TestServer, lesh: SeatHandle) {
    s.hero(lesh).cast(Ab::PULSE_NOVA);
    s.wait_for_effect_end(lesh, Ef::LESHRAC_PULSE_NOVA, 1.s());
}

#[test]
fn leshrac_pulse_nova_all_ranks_mana_drain_damage_cd_and_oom() {
    // Pulse Nova R1..R3:
    // activation mana: 50/60/70, drain: 20/40/60 mana/s, toggle-off mana: 0, CD on toggle-off: 1.0s,
    // damage: 80/130/180 Magical, radius: 500 (+Defilement), t=0 immediate pulse + 1.0s cadence.
    // L20 Leshrac INT 88 -> max_mana = 1131.
    // L1 Axe MR = 27.25% (0.7275): R1 58..59, R2 95, R3 131.
    let (mut s, [lesh, foe]) = leshrac_passive_vs_axe(20, &[], 300);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(lesh).max_mana.assert_eq(1131);

    for (act_mana, exp_pulse) in [(50i32, 58i32), (60, 95), (70, 131)] {
        s.hero(lesh)
            .learn(Ab::PULSE_NOVA, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        toggle_pulse_nova_on(&mut s, lesh);
        s.observe(lesh)
            .has_effect(Ef::LESHRAC_PULSE_NOVA)
            .assert_true();
        s.observe(lesh).mana.assert_in(Interval::data(
            "Pulse Nova activation mana spent from 1131",
            (1131 - act_mana - 2)..=(1131 - act_mana + 4),
        ));

        // t=0.2s: immediate pulse 1 landed!
        s.advance(200.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::PULSE_NOVA)
            .assert_in(Interval::data(
                "Pulse Nova t=0 immediate pulse",
                (exp_pulse - 3)..=(exp_pulse + 3),
            ));

        // t=1.2s: pulse 2; t=2.2s: pulse 3!
        s.advance(1.0.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::PULSE_NOVA)
            .assert_in(Interval::data(
                "Pulse Nova 2 pulses at t=1.2s",
                (exp_pulse * 2 - 4)..=(exp_pulse * 2 + 4),
            ));
        s.advance(1.0.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::PULSE_NOVA)
            .assert_in(Interval::data(
                "Pulse Nova 3 pulses at t=2.2s",
                (exp_pulse * 3 - 5)..=(exp_pulse * 3 + 5),
            ));

        // Toggle OFF: 0 mana cost, enters 1.0s cooldown, buff removed!
        toggle_pulse_nova_off(&mut s, lesh);
        s.observe(lesh)
            .has_effect(Ef::LESHRAC_PULSE_NOVA)
            .assert_false();
        s.observe(lesh)
            .ability(Ab::PULSE_NOVA)
            .cooldown
            .assert_in(Interval::data(
                "Pulse Nova toggle-off 1.0s CD",
                0.7.s()..=1.0.s(),
            ));
        s.advance(1.2.s());
    }

    // OOM auto-turn-off: set mana to 12% (~135 mana) at R3 (70 act + 60/s -> ~65 left -> 1s tick leaves ~10 -> 2s tick OOM -> OFF!).
    s.hero(lesh).set_pools(100, 12);
    s.advance(100.ms());
    toggle_pulse_nova_on(&mut s, lesh);
    s.observe(lesh)
        .has_effect(Ef::LESHRAC_PULSE_NOVA)
        .assert_true();
    s.advance(2.3.s());
    s.observe(lesh)
        .has_effect(Ef::LESHRAC_PULSE_NOVA)
        .assert_false();
}

#[test]
fn leshrac_pulse_nova_l15l_damage_resistance_and_live_upgrade_while_on() {
    // 1. Learning Pulse Nova R2 -> R3 and L20L (+30 dmg) WHILE toggled ON updates pulse damage immediately!
    // 2. L15L (+10% damage resistance) reduces 200 Pure damage to 180 when Pulse Nova is toggled ON
    //    after learning L15L, and restores full 200 when OFF!
    let (mut s, [lesh, foe]) = leshrac_passive_vs_axe(20, &[(Ab::PULSE_NOVA, 1)], 300);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // Control without Pulse Nova: 200 Pure deals 200.
    let m0 = s.checkpoint();
    s.hit(foe, lesh, 200, DamageKind::Pure);
    s.advance(150.ms());
    s.observe_damage_since(m0, lesh)
        .total()
        .assert_in(Interval::data("Control: 200 Pure without L15L", 199..=201));

    // Toggle Pulse Nova ON at R1, then upgrade to R3 + learn L20L (TalentSlot::of::<4>()) WHILE ON!
    toggle_pulse_nova_on(&mut s, lesh);
    s.advance(200.ms());
    s.hero(lesh)
        .learn(Ab::PULSE_NOVA, 2)
        .talent(TalentSlot::of::<4>());
    s.advance(1.1.s());

    let m_up = s.checkpoint();
    s.advance(1.05.s());
    // R3 (180) + L20L (30) = 210 raw -> ~153 Magical on L1 Axe!
    s.observe_damage_since(m_up, foe)
        .by_ability(Ab::PULSE_NOVA)
        .assert_in(Interval::data(
            "Upgraded R3+L20L pulse while ON (~153)",
            148..=158,
        ));

    // Learn L15L (+10% damage resistance), re-toggle Pulse Nova cleanly -> check 200 Pure -> 180!
    toggle_pulse_nova_off(&mut s, lesh);
    s.advance(1.2.s());
    s.hero(lesh)
        .talent(TalentSlot::of::<2>())
        .set_pools(100, 100);
    s.advance(100.ms());
    toggle_pulse_nova_on(&mut s, lesh);
    s.advance(1.1.s()); // clear dotaoss toggle-on CD bug (pinned in dedicated RED)

    let m_res = s.checkpoint();
    s.hit(foe, lesh, 200, DamageKind::Pure);
    s.advance(150.ms());
    s.observe_damage_since(m_res, lesh)
        .total()
        .assert_in(Interval::data(
            "L15L +10% Pulse Nova dmg resistance: 200 -> 180",
            178..=182,
        ));

    // Toggle OFF -> 200 Pure deals full 200 again!
    toggle_pulse_nova_off(&mut s, lesh);
    s.advance(150.ms());
    let m_off = s.checkpoint();
    s.hit(foe, lesh, 200, DamageKind::Pure);
    s.advance(150.ms());
    s.observe_damage_since(m_off, lesh)
        .total()
        .assert_in(Interval::data(
            "Pulse Nova OFF restores full 200 Pure",
            199..=201,
        ));
}

#[test]
fn leshrac_pulse_nova_l15l_learned_while_on_does_not_apply_until_retoggle() {
    // Positive control: re-toggling Pulse Nova OFF and ON after learning L15L reduces 200 Pure -> 180 in both engines.
    // Before re-toggling, live still takes 200 Pure.
    let (mut s, [lesh, foe]) = leshrac_passive_vs_axe(15, &[(Ab::PULSE_NOVA, 2)], 300);
    s.advance(100.ms());

    toggle_pulse_nova_on(&mut s, lesh);
    s.advance(200.ms());
    s.hero(lesh).talent(TalentSlot::of::<2>());
    s.advance(1.1.s()); // past next 1.0s pulse
    let m_before = s.checkpoint();
    s.hit(foe, lesh, 200, DamageKind::Pure);
    s.advance(150.ms());
    s.observe_damage_since(m_before, lesh)
        .total()
        .assert_in(Interval::data(
            "L15L learned while Pulse Nova ON not active until re-toggle (live 200)",
            199..=201,
        ));

    // Control: after toggling OFF & ON, L15L reduces 200 Pure -> 180 in both engines!
    toggle_pulse_nova_off(&mut s, lesh);
    s.advance(1.2.s());
    s.hero(lesh).set_pools(100, 100);
    toggle_pulse_nova_on(&mut s, lesh);
    s.advance(150.ms());
    let m_after = s.checkpoint();
    s.hit(foe, lesh, 200, DamageKind::Pure);
    s.advance(150.ms());
    s.observe_damage_since(m_after, lesh)
        .total()
        .assert_in(Interval::data(
            "Control: L15L after re-toggle reduces 200 -> 180",
            178..=182,
        ));
}

#[test]
fn leshrac_pulse_nova_toggle_on_and_off_both_start_1s_cooldown() {
    // Verified on live Dota 7029: toggling Pulse Nova ON starts its 1.0s cooldown, AND toggling OFF
    // after 1.1s also starts a 1.0s cooldown (matches in both live and dotaoss).
    let (mut s, [lesh, _foe]) = leshrac_passive_vs_axe(18, &[(Ab::PULSE_NOVA, 3)], 600);
    s.advance(100.ms());

    toggle_pulse_nova_on(&mut s, lesh);
    s.observe(lesh)
        .has_effect(Ef::LESHRAC_PULSE_NOVA)
        .assert_true();
    s.observe(lesh)
        .ability(Ab::PULSE_NOVA)
        .cooldown
        .assert_in(Interval::data(
            "Toggle-ON enters 1.0s CD",
            0.7.s()..=1.0.s(),
        ));

    s.advance(1.1.s());
    toggle_pulse_nova_off(&mut s, lesh);
    s.observe(lesh)
        .ability(Ab::PULSE_NOVA)
        .cooldown
        .assert_in(Interval::data(
            "Toggle-OFF enters 1.0s CD",
            0.7.s()..=1.0.s(),
        ));
}

#[test]
fn leshrac_pulse_nova_l25l_lightning_bkb_silence_kaya_drop_and_manta() {
    // 1. L25L TalentSlot::of::<6>(): Pulse Nova triggers Lightning Storm every 2.0s (inheriting L15R +80 dmg = 320 -> ~242..247 with Kaya + -75% slow!).
    // 2. Silence (Orchid) does NOT turn off active Pulse Nova!
    // 3. Dropping Kaya while Pulse Nova is ON dynamically reduces next pulse damage (~129..131 bare vs ~139 with Kaya).
    // 4. BKB enemy takes reduced Pulse Nova Magical damage (~52 at R3 180 raw).
    // 5. Manta illusions do NOT emit Pulse Nova damage!
    let (mut s, [lesh, foe]) =
        leshrac_vs_axe(25, &[(Ab::LIGHTNING_STORM, 4), (Ab::PULSE_NOVA, 3)], 300);
    s.hero(lesh)
        .talent(TalentSlot::of::<3>()) // L15R +80 Lightning Storm dmg
        .talent(TalentSlot::of::<6>()) // L25L Pulse Nova lightning every 2s
        .item(ItemId::KAYA)
        .item(ItemId::MANTA);
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_orchid");
    s.advance(100.ms());

    // 1. Toggle Pulse Nova ON: at t=2.2s, L25L triggers Lightning Storm on hero (~242..247 with Kaya) + slow!
    let m_l25 = s.checkpoint();
    toggle_pulse_nova_on(&mut s, lesh);
    s.advance(2.3.s());
    s.observe_damage_since(m_l25, foe)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data(
            "L25L triggers L15R Lightning Storm + Kaya (~242..247)",
            238..=256,
        ));
    s.observe(foe)
        .has_effect(Ef::LESHRAC_LIGHTNING_STORM_SLOW)
        .assert_true();

    // 2. Silence (Orchid) does NOT turn off Pulse Nova!
    s.hero(foe).use_item_on("item_orchid", lesh).until_cast();
    s.advance(150.ms());
    s.observe(lesh).silenced.assert_true();
    s.observe(lesh)
        .has_effect(Ef::LESHRAC_PULSE_NOVA)
        .assert_true();
    s.hero(lesh).dispel(false, false);

    // 3. Drop Kaya while Pulse Nova is ON -> next pulse drops to ~129..131 bare!
    s.hero(lesh)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(400.ms());
    s.observe(lesh).max_mana.assert_eq(1467);
    let m_nk = s.checkpoint();
    s.advance(1.05.s());
    s.observe_damage_since(m_nk, foe)
        .by_ability(Ab::PULSE_NOVA)
        .assert_in(Interval::data(
            "Pulse Nova after dropping Kaya (~129..131 bare)",
            127..=135,
        ));

    // 4. BKB reduces Pulse Nova R3 damage (~52):
    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.advance(1.05.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::PULSE_NOVA)
        .assert_in(Interval::data("Pulse Nova R3 vs BKB 60% MR (~52)", 52..=52));

    // 5. Manta illusions do NOT pulse damage when Leshrac himself is far away!
    s.hero(lesh).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(lesh, 0);
    let illu1 = s.illusion(lesh, 1);
    s.unit(illu0).at(offset(ARENA_WEST, 220, 100)).stop();
    s.unit(illu1).at(offset(ARENA_WEST, 220, -100)).stop();
    s.hero(lesh).at(arena_east(-1100)).hold();
    s.advance(200.ms());
    let m_ill = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_ill, foe)
        .by_ability(Ab::PULSE_NOVA)
        .assert_eq(0);
}

#[test]
fn leshrac_pulse_nova_toggle_ignore_channel_mid_tp_scroll() {
    // Pulse Nova is NO_TARGET | TOGGLE | IGNORE_CHANNEL:
    // Toggling Pulse Nova ON and OFF mid-TP Scroll MUST NOT cancel TP Scroll!
    let (mut s, [lesh, _foe]) = leshrac_passive_vs_axe(18, &[(Ab::PULSE_NOVA, 3)], 800);
    s.hero(lesh).item("item_tpscroll").refresh_hero(true, true);
    s.advance(100.ms());

    // 1. Toggle ON mid-TP Scroll -> TP still completes!
    let dest1 = arena_east(-1800);
    s.hero(lesh)
        .use_item_on("item_tpscroll", dest1)
        .until_cast();
    s.advance(0.6.s());
    toggle_pulse_nova_on(&mut s, lesh);
    s.observe(lesh)
        .has_effect(Ef::LESHRAC_PULSE_NOVA)
        .assert_true();
    s.advance(3.2.s());
    s.observe(lesh).pos.assert_outside(ARENA_WEST, fx(800));

    // 2. Toggle OFF mid-2nd TP Scroll (>=1600u away from dest1) -> TP still completes!
    s.hero(lesh)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let dest2 = Vec2::from_ints(2200, 2200);
    s.hero(lesh)
        .use_item_on("item_tpscroll", dest2)
        .until_cast();
    s.advance(0.6.s());
    toggle_pulse_nova_off(&mut s, lesh);
    s.observe(lesh)
        .has_effect(Ef::LESHRAC_PULSE_NOVA)
        .assert_false();
    s.advance(3.2.s());
    s.observe(lesh).pos.assert_outside(ARENA_WEST, fx(800));
}

#[test]
fn leshrac_pulse_nova_continues_during_euls_and_l25_lightning_single_target_needs_ls() {
    // Live Dota 7.42a build 7029:
    // 1. With L25L Pulse Nova lightning learned but Lightning Storm at level 0, Pulse Nova deals
    //    its own damage but emits 0 Lightning Storm strikes.
    // 2. Once Lightning Storm is learned, L25L strikes one enemy in Pulse Nova radius and does
    //    NOT bounce to a second enemy outside Pulse Nova radius (even inside 450 LS bounce range).
    // 3. Self-Eul's Cyclone does NOT pause Pulse Nova waves.
    let (mut s, [lesh, foe_in, foe_out]) = TestServer::arena([
        dotaoss_testkit::Seat::rad(dotaoss_proto::HeroId::LESHRAC)
            .level(25)
            .learn(Ab::PULSE_NOVA, 3)
            .item("item_cyclone"),
        dotaoss_testkit::Seat::dire(dotaoss_proto::HeroId::PUDGE)
            .east(250)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        dotaoss_testkit::Seat::dire(dotaoss_proto::HeroId::PUDGE)
            .east(650)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(lesh).talent(TalentSlot::of::<6>());
    s.advance(100.ms());

    // 1. Lightning Storm unlearned (lv 0): Pulse Nova damages foe_in, 0 Lightning Storm strikes.
    let m0 = s.checkpoint();
    toggle_pulse_nova_on(&mut s, lesh);
    s.advance(2.4.s());
    s.observe_damage_since(m0, foe_in)
        .by_ability(Ab::PULSE_NOVA)
        .assert_in(Interval::data("3 waves of R3 Pulse Nova (~394)", 380..=420));
    s.observe_damage_since(m0, foe_in)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_eq(0);

    // 2. Learn Lightning Storm R4 and re-toggle Pulse Nova -> strikes foe_in once without bouncing
    //    to foe_out (400u away, outside Pulse Nova radius, inside 450 LS bounce range).
    toggle_pulse_nova_off(&mut s, lesh);
    s.advance(1.1.s());
    s.hero(lesh).learn(Ab::LIGHTNING_STORM, 4);
    let m1 = s.checkpoint();
    toggle_pulse_nova_on(&mut s, lesh);
    s.advance(2.4.s());
    s.observe_damage_since(m1, foe_in)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data(
            "single R4 Lightning Storm strike (~175)",
            170..=182,
        ));
    s.observe_damage_since(m1, foe_out)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_eq(0);

    // 3. Self-Eul's Cyclone does NOT pause Pulse Nova waves (1.7s mid-window = 2 waves ~264).
    let m2 = s.checkpoint();
    s.hero(lesh).use_item_on("item_cyclone", lesh).until_cast();
    s.advance(1.7.s());
    s.observe_damage_since(m2, foe_in)
        .by_ability(Ab::PULSE_NOVA)
        .assert_in(Interval::data(
            "2 Pulse Nova waves during Cyclone (~262)",
            250..=280,
        ));
}

/// "Lightning Storm hits a random enemy in Pulse Nova radius [...] Prioritizes heroes." Live a
/// creep-hero is one of them: all four bolts of 8.5 s go to the bear and none to the catapults.
#[test]
#[ignore = "pv3 RED: Pulse Nova's lightning does not prefer a creep-hero to creeps"]
fn pulse_nova_lightning_prefers_a_spirit_bear_to_creeps() {
    let (mut s, [leshrac, druid]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(25)
            .learn(Ab::LIGHTNING_STORM, 1)
            .learn(Ab::PULSE_NOVA, 1)
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::LONE_DRUID).east(1500).level(20),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_offset(200, 200));
    let catapults = [arena_east(200), arena_offset(200, -200)].map(|at| {
        let catapult = s.spawn_demo_lane_creep(
            leshrac,
            Team::Dire,
            UnitKind::CreepSiege,
            CreepTier::Normal,
            at,
        );
        s.unit(catapult).hold();
        catapult
    });
    let mark = s.checkpoint();
    s.hero(leshrac)
        .cast(Ab::PULSE_NOVA)
        .until_effect(leshrac, Ef::LESHRAC_PULSE_NOVA);
    s.advance(8.5.s());
    for catapult in catapults {
        // Control: the waves reach them.
        s.observe_damage_since(mark, catapult)
            .by_ability(Ab::PULSE_NOVA)
            .assert_gt(0);
        s.observe_damage_since(mark, catapult)
            .by_ability(Ab::LIGHTNING_STORM)
            .assert_eq(0);
    }
    s.observe_damage_since(mark, bear)
        .by_ability(Ab::LIGHTNING_STORM)
        .assert_in(Interval::data("four bolts of 67", 264..=272));
}
