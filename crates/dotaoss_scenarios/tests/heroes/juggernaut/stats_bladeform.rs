//! Base stats, per-level growth, and Bladeform innate (12-stack cap, hero-level scaling, linger, Break, L10L, hero-relative timer) (build 7029).

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer};

use super::{fx, jugg_passive_vs};

#[test]
fn juggernaut_base_stats_level_1_growth_and_bladeform_innate_at_l1() {
    // Build 7029: AGI primary, STR 20 (+2.0), AGI 32 (+2.8), INT 14 (+1.4),
    // armor 0.0 (32/6 = 16/3), damage 22..=24 (+32 AGI -> avg 55), MS 305,
    // HP 200 + 20*20 = 600, Mana 75 + 14*12 = 243. Read at t=0 before Bladeform stacks!
    let (mut s, [j, _]) = jugg_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(j).max_hp.assert_eq(600);
    s.observe(j).max_mana.assert_eq(243);
    s.observe(j).move_speed.assert_eq(fx(305));
    s.observe(j).attack_damage.assert_eq(55);
    s.observe(j)
        .armor
        .assert_ratio(16, 3, "L1 Juggernaut armor 32/6");
    s.observe(j).ability(Ab::BLADEFORM).level.assert_eq(1);

    // Level 2: STR 22 (640 HP), AGI 34.8 (floor 34 -> 57 dmg), INT 15.4 (floor 15 -> 255 mana).
    s.hero(j).level(2);
    s.observe(j).max_hp.assert_eq(640);
    s.observe(j).max_mana.assert_eq(255);
    s.observe(j).attack_damage.assert_eq(57);

    // Level 30: STR 78 (1760 HP), AGI 32 + 29*2.8 = 113.2 (floor 113 -> 136 dmg), INT 14 + 29*1.4 = 54.6 (floor 54 -> 723 mana).
    s.hero(j).level(30);
    s.observe(j).max_hp.assert_eq(1760);
    s.observe(j).max_mana.assert_eq(723);
    s.observe(j).attack_damage.assert_eq(136);
}

#[test]
fn juggernaut_exact_integer_growth_at_l11_and_l21() {
    // AGI = 32 + 2.8*(L-1): L11 = 60.0 (10.0 armor), L21 = 88.0 (44/3 armor, 111 dmg).
    // Note: at L6 and L11 live Dota 7029's own float32 `5*2.8f`/`10*2.8f` also truncates attack_damage
    // to 68/82 (excluded here); at L21 live Dota 7029 gives exact 111 dmg & 14.66667 armor (L11
    // 10.0 armor).
    let (mut s, [j, _]) = jugg_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(j).attack_damage.assert_eq(55);

    s.hero(j).level(11);
    s.observe(j).max_mana.assert_eq(411);
    s.observe(j).armor.assert_eq(fx(10));

    s.hero(j).level(21);
    s.observe(j).max_mana.assert_eq(579);
    // Exact: the oracle's whole-point slack would also accept 110.
    s.observe(j).attack_damage.assert_in(Interval::exact(111));
    s.observe(j)
        .armor
        .assert_ratio(44, 3, "L21 Juggernaut armor 88/6");
}

#[test]
fn bladeform_12_stack_cap_linger_break_preserves_and_halts_and_l10l_talent() {
    // Build 7029 Bladeform innate:
    //   max_stacks = 12, stack_gain_time = 2.0s (-1.0s L10L -> 1.0s),
    //   agi_bonus_pct_per_stack = 2.5% + 0.1%/hero_level, movement_speed_pct_per_stack = 1%,
    //   linger_duration = 2.0s on hostile non-removal damage.
    // At L10: base AGI = 32 + 9*2.8 = 57.2, MS = 305 -> at 12 stacks (+12% MS = 341.6):
    //   Check exact MS & attack_damage at 12 stacks, during 2.0s linger, after linger expires,
    //   when Broken (preserves existing stacks, halts new stacks), and with L10L (1.0s stack gain)!
    let (mut s, [j, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Base L10: MS 305, attack_damage 80 (23 + 57).
    s.observe(j).move_speed.assert_eq(fx(305));
    s.observe(j).attack_damage.assert_eq(80);

    // After 25s out of combat -> capped at 12 stacks: +12% MS = 305 * 1.12 = 341.6!
    // AGI bonus at L10 (12 * (2.5 + 1.0)% = +42% of 57.2 = +24.0 -> 81.2 AGI -> dmg 104)!
    s.advance(25.s());
    s.observe(j).has_effect(Ef::BLADEFORM).assert_true();
    s.observe(j).move_speed.assert_in(Interval::data(
        "Bladeform 12 stacks +12% MS (341.6)",
        fx(341)..=fx(342),
    ));
    s.observe(j).attack_damage.assert_in(Interval::data(
        "Bladeform L10 12 stacks AGI attack damage",
        102..=106,
    ));

    // Break preserves existing Bladeform MS & attack damage!
    s.hero(j).break_passives(3.s());
    s.advance(100.ms());
    s.observe(j).move_speed.assert_in(Interval::data(
        "Break preserves Bladeform 12-stack MS",
        fx(341)..=fx(342),
    ));
    s.observe(j).attack_damage.assert_in(Interval::data(
        "Break preserves Bladeform 12-stack AGI",
        102..=106,
    ));
    s.advance(3.1.s());

    // Hostile hit triggers 2.0s linger (retaining 12-stack MS & AGI during linger), then drops after linger ends!
    s.hero(foe).hit(j, 20, DamageKind::Pure);
    s.advance(200.ms());
    s.observe(j).move_speed.assert_in(Interval::data(
        "Bladeform linger retains +12% MS",
        fx(341)..=fx(342),
    ));
    s.observe(j).attack_damage.assert_in(Interval::data(
        "Bladeform linger retains 12-stack AGI",
        102..=106,
    ));

    s.advance(2.1.s()); // linger ended -> no longer at 12-stack MS (341.6) or 12-stack AGI (104)!
    s.observe(j).move_speed.assert_in(Interval::data(
        "Bladeform dropped after 2.0s linger (live 1 stack 308.05; dotaoss 0 stacks 305 until RED bladeform_stack_clock_runs_during_linger_from_damage_time)",
        fx(305)..=Fixed::from_ratio(305 * 101, 100),
    ));
    s.observe(j).attack_damage.assert_in(Interval::data(
        "Bladeform AGI dropped after 2.0s linger (live 82; dotaoss 80 until RED bladeform_stack_clock_runs_during_linger_from_damage_time)",
        80..=82,
    ));

    // L10L (-1.0s gain time -> 1.0s/stack): gain stacks rapidly after linger!
    s.hero(j).talent("special_bonus_unique_juggernaut_3");
    s.advance(5.s());
    s.observe(j).move_speed.assert_in(Interval::data(
        "Bladeform L10L 5s after linger (live 6 stacks 323.3; dotaoss 5 stacks 320.25 until RED bladeform_stack_clock_runs_during_linger_from_damage_time)",
        Fixed::from_ratio(305 * 105, 100)..=Fixed::from_ratio(305 * 106, 100),
    ));
}

#[test]
fn bladeform_stack_clock_runs_during_linger_from_damage_time() {
    // Live Dota 7029: Bladeform's stack timer runs in parallel with the 2.0s linger starting at the
    // moment damage is taken:
    //   - Bare (2.0s/stack): at 2.2s after taking damage from 12 stacks, linger ends AND stack #1 is
    //     already active (+1% MS = 308.05, 82 dmg)!
    //   - L10L (1.0s/stack): at 2.2s after taking damage, linger ends AND 2 stacks are already active
    //     (+2% MS = 311.10)!
    let (mut s, [j, foe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: at t=0, base MS = 305, attack_damage = 80; after 25s, 12 stacks = 341.6 MS.
    s.observe(j).move_speed.assert_eq(fx(305));
    s.observe(j).attack_damage.assert_eq(80);
    s.advance(25.s());
    s.observe(j)
        .move_speed
        .assert_ratio(305 * 112, 100, "Bladeform 12 stacks = +12% MS control");

    // 1: hit resets 12 stacks -> 2.2s later (linger over), stack #1 is ALREADY active (308.05 MS, 82 dmg)!
    s.hero(foe).hit(j, 20, DamageKind::Pure);
    s.advance(2.2.s());
    s.observe(j).move_speed.assert_ratio(
        305 * 101,
        100,
        "Bladeform stack #1 active 2.2s after hit",
    );
    s.observe(j).attack_damage.assert_eq(82);

    // 2: with L10L (1.0s/stack), hit resets -> 2.2s later, 2 stacks are ALREADY active (311.10 MS)!
    s.hero(j).talent("special_bonus_unique_juggernaut_3");
    s.hero(foe).hit(j, 20, DamageKind::Pure);
    s.advance(2.2.s());
    s.observe(j).move_speed.assert_ratio(
        305 * 102,
        100,
        "Bladeform L10L 2 stacks active 2.2s after hit",
    );
}

/// A Juggernaut with Bladeform stacks beside an ally.
fn juggernaut_with_bladeform() -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [juggernaut, ally]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT).level(1),
        Seat::rad(HeroId::LION).east(200).level(10),
    ])
    .passive()
    .build();
    s.advance(6500.ms());
    s.observe(juggernaut)
        .has_effect(Ef::BLADEFORM)
        .assert_true();
    s.observe(juggernaut)
        .has_effect(Ef::BLADEFORM_LINGER)
        .assert_false();
    (s, [juggernaut, ally])
}

#[test]
#[ignore = "pv3 RED: only an enemy's damage makes the Bladeform stacks fade"]
fn bladeform_stacks_fade_after_damage_from_an_ally() {
    // "Stacks fade after 2 s upon taking any damage": a deny counts like any other blow.
    let (mut s, [juggernaut, ally]) = juggernaut_with_bladeform();
    s.hero(ally).hit(juggernaut, 30, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(juggernaut)
        .has_effect(Ef::BLADEFORM_LINGER)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: images of Juggernaut never gain Bladeform stacks"]
fn images_of_juggernaut_gain_bladeform_stacks_of_their_own() {
    let (mut s, [juggernaut, _]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT).level(20).item(ItemId::MANTA),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();
    s.hero(juggernaut).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let image = s.illusions_of(juggernaut)[0];
    // A stack every 2 s, as for the hero himself.
    s.advance(5.s());
    s.observe(image).has_effect(Ef::BLADEFORM).assert_true();
}
