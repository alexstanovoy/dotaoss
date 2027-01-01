//! Base stats, per-level growth, Switch Discipline innate (Katana/Sai stats, CD scaling, L10R swap bonus, Silence/Invis/TP, shared CD, Scepter window & backpack) (build 7029).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_offset, item,
};

use super::fx;

#[test]
fn kez_base_stats_level_1_l2_l30_and_sai_discipline_stats() {
    // Build 7029: AGI primary, STR 20 (+2.8), AGI 27 (+3.5), INT 18 (+1.9),
    // armor 1 (+27/6 = 11/2 = 5.5), Sai base dmg 22..28 (+27 AGI = 52 avg),
    // MS 310, HP 200 + 20*20 = 600, Mana 75 + 18*12 = 291, Switch Discipline innate L1!
    // Exact integer growth at L6 (STR 34.0 -> 880 HP), L11 (STR 48.0 -> 1160 HP, INT 37.0 -> 519 mana,
    // AGI 62.0 -> 34/3 armor), L21 (STR 76.0 -> 1720 HP, INT 56.0 -> 747 mana, AGI 97.0 -> 103/6 armor)!
    let (mut s, [kez, _]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    s.observe(kez).max_hp.assert_eq(600);
    s.observe(kez).max_mana.assert_eq(291);
    s.observe(kez).move_speed.assert_eq(fx(310));
    s.observe(kez)
        .armor
        .assert_ratio(11, 2, "L1 Kez armor 1 + 27/6");
    s.observe(kez)
        .ability(Ab::SWITCH_DISCIPLINE)
        .level
        .assert_eq(1);

    // Switch to Sai: base dmg = 52 (49..55), gains +12% Sai swap MS (310 * 1.12 = 347.2) for 2.0s!
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.observe(kez).attack_damage.assert_eq(52);
    s.observe(kez).move_speed.assert_in(Interval::data(
        "Sai swap +12% MS (347.2)",
        fx(347)..=fx(348),
    ));
    s.advance(2.2.s());
    s.observe(kez).move_speed.assert_eq(fx(310));

    // Level 2, 6, 11, 21, 30 (in Sai stance).
    s.hero(kez).level(2);
    s.observe(kez).max_hp.assert_eq(640);
    s.observe(kez).max_mana.assert_eq(303);
    s.observe(kez).attack_damage.assert_eq(55);

    s.hero(kez).level(6);
    s.observe(kez).max_hp.assert_eq(880);

    s.hero(kez).level(11);
    s.observe(kez).max_hp.assert_eq(1160);
    s.observe(kez).max_mana.assert_eq(519);
    s.observe(kez)
        .armor
        .assert_ratio(34, 3, "L11 Kez armor 1 + 62/6");

    s.hero(kez).level(21);
    s.observe(kez).max_hp.assert_eq(1720);
    s.observe(kez).max_mana.assert_eq(747);
    s.observe(kez)
        .armor
        .assert_ratio(103, 6, "L21 Kez armor 1 + 97/6");

    s.hero(kez).level(30);
    s.observe(kez).max_hp.assert_eq(2220);
    s.observe(kez).max_mana.assert_eq(951);
    s.observe(kez).attack_damage.assert_eq(153);
}

#[test]
fn kez_spawns_with_katana_swap_bonus_active() {
    // Live Dota 7029: Kez spawns in Katana stance WITH the +12% Katana swap bonus already active:
    //   - L1 spawn Katana attack_damage = 63 (60..66 = base 52 + 12% AGI +3 + 12% Katana swap bonus)!
    //   - After switching to Sai (control): attack_damage = 52 (49..55) in BOTH engines!
    let (mut s, [kez, _]) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(1).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Initial Katana spawn damage includes the +12% Katana swap bonus (63)!
    s.observe(kez).attack_damage.assert_eq(63);

    // Control: switching to Sai gives exact base 52 attack_damage and 347.2 swap MS in both engines!
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.observe(kez).attack_damage.assert_eq(52);
    s.observe(kez).move_speed.assert_in(Interval::data(
        "Control: Sai swap +12% MS (347.2)",
        fx(347)..=fx(348),
    ));
}

#[test]
fn switch_discipline_cd_scaling_swap_bonus_silence_invis_scepter_and_shared_cd() {
    // 1. Switch CD scales by -0.25s/hero_level: L18 = 3.5s, with Octarine (-20%) = 2.8s.
    // 2. Sai swap +12% MS (347.2); Katana swap +12% first-hit dmg consumed on first attack.
    // 3. Usable while Silenced (IGNORE_SILENCE) & preserves Shadow Blade Invis (IGNORE_INVISIBLE).
    // 4. Shared CD without Scepter (Echo Slash -> Falcon Rush on 9.6s Octarine CD);
    //    with Scepter, 3s window spares counterpart, resets Switch CD, preserves window if counterpart already on CD;
    //    backpacking Scepter mid-window cancels the Scepter spare!
    let (mut s, [kez, dp, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(18)
            .skills(&[
                (Ab::ECHO_SLASH, 4),
                (Ab::GRAPPLING_CLAW, 4),
                (Ab::KAZURAI_KATANA, 4),
                (Ab::RAPTOR_DANCE, 3),
            ])
            .items([ItemId::SHADOW_BLADE, ItemId::RAPIER])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::DEATH_PROPHET)
            .east(500)
            .level(7)
            .skills(&[(Ab::SILENCE, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. L18 Switch CD = 3.5s, Sai swap MS = 310 * 1.12 = 347.2!
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.observe(kez)
        .ability(Ab::SWITCH_DISCIPLINE)
        .cooldown
        .assert_in(Interval::data(
            "Switch Discipline L18 3.5s CD",
            3.1.s()..=3.6.s(),
        ));
    s.observe(kez).move_speed.assert_in(Interval::data(
        "Sai swap +12% MS (347.2)",
        fx(347)..=fx(348),
    ));

    // 2. Octarine Core (-20% CDR -> 2.8s CD) + Katana swap +12% bonus consumed on first hit!
    s.hero(kez)
        .item(ItemId::OCTARINE_CORE)
        .refresh_hero(true, true)
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast();
    s.observe(kez)
        .ability(Ab::SWITCH_DISCIPLINE)
        .cooldown
        .assert_in(Interval::data(
            "Switch Discipline L18 + Octarine 2.8s CD",
            2.4.s()..=2.9.s(),
        ));
    let m_hit1 = s.checkpoint();
    s.hero(kez).attack(foe).until_hit_on(foe);
    s.hero(kez).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_hit1, foe)
        .by_attack()
        .assert_in(Interval::data("Katana +12% first hit damage", 435..=505));
    let m_hit2 = s.checkpoint();
    s.hero(kez).attack(foe).until_hit_on(foe);
    s.hero(kez).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_hit2, foe)
        .by_attack()
        .assert_in(Interval::data("Katana plain second hit damage", 385..=445));

    // 3. Usable while Silenced (Death Prophet Silence) & preserves Shadow Blade Invis!
    s.hero(kez).refresh_hero(true, true);
    s.hero(dp).cast_on(Ab::SILENCE, ARENA_WEST).until_cast();
    s.advance(700.ms()); // DP Silence projectile travels 500u at 1000 u/s
    s.observe(kez).silenced.assert_true();
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.observe(kez).move_speed.assert_in(Interval::data(
        "Switch while Silenced grants Sai swap MS",
        fx(347)..=fx(348),
    ));
    s.advance(6.2.s()); // wait Silence off

    s.hero(kez).refresh_hero(true, true);
    s.hero(kez).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(450.ms()); // past 0.3s fade
    s.observe(kez).invisible.assert_true();
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.observe(kez).invisible.assert_true();
    s.advance(1.s());

    // 4. Shared CD without Scepter: casting Echo Slash puts Falcon Rush on ~9.6s (Octarine) CD!
    s.hero(kez).refresh_hero(true, true);
    s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.observe(kez)
        .ability(Ab::FALCON_RUSH)
        .cooldown
        .assert_in(Interval::data(
            "Shared CD Echo Slash -> Falcon Rush (~9.6s Octarine)",
            8.5.s()..=10.s(),
        ));

    // 5. With Scepter: Switch -> Falcon Rush spares Echo Slash & resets Switch CD -> Switch back -> Echo Slash ready!
    s.hero(kez)
        .item("item_ultimate_scepter")
        .refresh_hero(true, true);
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast(); // Katana
    s.hero(kez).refresh_hero(true, true);
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast(); // Sai + 3s Scepter window
    s.hero(kez).cast(Ab::FALCON_RUSH).until_cast();
    s.observe(kez)
        .ability(Ab::SWITCH_DISCIPLINE)
        .cooldown
        .assert_eq(0.s());
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast(); // back to Katana
    s.observe(kez)
        .ability(Ab::ECHO_SLASH)
        .cooldown
        .assert_eq(0.s());
    // Cast Echo Slash while Falcon Rush is ALREADY on CD -> preserves window -> Grappling Claw spares Talon Toss!
    s.hero(kez).cast(Ab::ECHO_SLASH).until_cast();
    s.hero(kez).cast_on(Ab::GRAPPLING_CLAW, foe).until_cast();
    s.observe(kez)
        .ability(Ab::SWITCH_DISCIPLINE)
        .cooldown
        .assert_eq(0.s());
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.observe(kez)
        .ability(Ab::TALON_TOSS)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn switch_discipline_scepter_backpack_mid_window_and_l10r_probe() {
    // 1. Backpacking Scepter mid-window cancels Scepter CD spare (Switch stays on ~3.4s CD in both engines!).
    // 2. Probe L10R talent (special_bonus_unique_kez_switch_weapons_swap_bonus) with plenty of unspent skill points at L10!
    let (mut s, [kez, _]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(18)
            .skills(&[(Ab::ECHO_SLASH, 4)])
            .items([item("item_ultimate_scepter")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast(); // Sai + Scepter window
    s.hero(kez)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.advance(100.ms());
    s.hero(kez).cast(Ab::FALCON_RUSH).until_cast();
    s.observe(kez)
        .ability(Ab::SWITCH_DISCIPLINE)
        .cooldown
        .assert_in(Interval::data(
            "Switch CD stays on cooldown when Scepter backpacked",
            2.s()..=3.6.s(),
        ));

    // L10R probe: learn talent with 14 unspent skill points, refresh & switch to Katana -> Sai -> check MS!
    s.hero(kez)
        .talent("special_bonus_unique_kez_switch_weapons_swap_bonus")
        .refresh_hero(true, true)
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast(); // Katana
    s.hero(kez)
        .refresh_hero(true, true)
        .cast(Ab::SWITCH_DISCIPLINE)
        .until_cast(); // Sai with L10R!
    s.observe(kez).move_speed.assert_in(Interval::data(
        "Sai swap L10R +18% MS probe (365.8)",
        fx(365)..=fx(367),
    ));
}

#[test]
fn switch_discipline_mid_tp_scroll_completes_teleport() {
    // Live Dota 7029: Switch Discipline (IMMEDIATE) cast mid-TP Scroll channel does NOT cancel TP!
    let (mut s, [kez, _]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .level(18)
            .items([ItemId::TOWN_PORTAL_SCROLL, ItemId::TOWN_PORTAL_SCROLL])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    // Control: TP Scroll without Switch Discipline completes!
    s.hero(kez).refresh_hero(true, true);
    s.hero(kez)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_offset(-11488, -2722))
        .until_cast();
    s.advance(3.5.s());
    s.observe(kez).pos.assert_outside(ARENA_WEST, fx(500));

    // Switch Discipline mid-TP Scroll channel still completes TP!
    s.hero(kez)
        .at(ARENA_WEST)
        .hold()
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true);
    s.hero(kez)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_offset(-11488, -2722))
        .until_cast();
    s.advance(500.ms());
    // `until_cast` also holds on live Dota 7029: Switch Discipline is cast (goes on cooldown) mid-channel.
    s.hero(kez).cast(Ab::SWITCH_DISCIPLINE).until_cast();
    s.advance(3.s());
    s.observe(kez).pos.assert_outside(ARENA_WEST, fx(500));
}

/// Kez of level 20 facing an enemy Lion, who as a ranged hero blocks no attack damage.
fn kez_and_lion(east: i32, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, seats) = TestServer::arena([
        Seat::rad(HeroId::KEZ).level(20).skills(skills),
        Seat::dire(HeroId::LION)
            .east(east)
            .level(20)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(300.ms());
    (s, seats)
}

#[test]
#[ignore = "pv3 RED: a hex bars Switch Discipline"]
fn switch_discipline_works_under_a_hex() {
    let (mut s, [kez, _]) = kez_and_lion(700, &[]);
    s.hero(kez).hex(1.s());
    s.advance(66.ms());
    s.observe(kez).hexed.assert_true();
    s.hero(kez)
        .try_cast(Ab::SWITCH_DISCIPLINE)
        .expect_accepted();
}
