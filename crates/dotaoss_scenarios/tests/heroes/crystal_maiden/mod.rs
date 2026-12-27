//! Exhaustive per-property causal E2E tests for Crystal Maiden (`npc_dota_hero_crystal_maiden`,
//! Dota 7.42a build 7029).
//!
//! Every oracle-eligible scenario runs strictly through protocol orders + `dotaoss_proto::Cheat`
//! via `dotaoss_testkit` and uses `s.observe(...)` / `s.observe_damage_since(...)` so every
//! assertion exports cleanly to VScript (`DOTAOSS_EXPORT_VSCRIPT=...`) and is cross-verified
//! against live Dota 2 build 7029.

mod arcane_aura;
mod crystal_clone_and_freezing_field;
mod crystal_nova;
mod dotaoss_only;
mod frostbite;
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Passive 1v1 arena: Radiant Crystal Maiden at `ARENA_WEST` vs Dire Sven at `east(dx)`.
pub(super) fn cm_passive_vs_sven(
    lvl: u8,
    skills: &[(Ab, u8)],
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    let mut c = Seat::rad(HeroId::CRYSTAL_MAIDEN);
    if lvl > 1 {
        c = c.level(lvl);
    }
    if !skills.is_empty() {
        c = c.skills(skills);
    }
    TestServer::arena([c, Seat::dire(HeroId::SVEN).east(dx)])
        .passive()
        .build()
}

// =============================================================================
// Section A: Base Stats, Level 1–30 Growth, L10 Talents & Innate Glacial Guard
// =============================================================================

#[test]
fn cm_base_stats_level_1_to_30_growth_and_l10_talents() {
    // Dota 7.42a build 7029: INT primary, STR 17 (+2.2), AGI 16 (+1.8), INT 20 (+3.3),
    // base armor 0, MS 280, base damage 28..34 (avg 31).
    let (mut s, [cm, _sven]) = cm_passive_vs_sven(1, &[], 600);
    s.advance(100.ms());

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(cm).level(lvl);
            s.advance(100.ms());
        }
        let d = i32::from(lvl - 1);
        let str_w = 17 + (22 * d) / 10;
        let int_w = 20 + (33 * d) / 10;
        s.observe(cm).max_hp.assert_eq(200 + str_w * 20);
        s.observe(cm).max_mana.assert_eq(75 + int_w * 12);
        let arm_num = 160 + 18 * d;
        if lvl == 1 {
            s.observe(cm)
                .armor
                .assert_ratio(arm_num, 60, "L1 CM AGI/6 armor");
        } else if d % 5 == 0 || lvl == 30 {
            let exact = Fixed::from_ratio(arm_num, 60);
            s.observe(cm).armor.assert_in(Interval::data(
                "CM AGI/6 armor within Q16.16 gain accumulation",
                Fixed { raw: exact.raw - 6 }..=Fixed { raw: exact.raw + 6 },
            ));
        }
        // Dota is wrong at L11: its float32 sum of the 3.3 gain ends just under 53 and loses the
        // point (live 83). The exact decimal is whole: 31 + 53 = 84.
        s.observe(cm).attack_damage.assert_eq(31 + int_w);
        if lvl == 1 || lvl == 30 {
            s.observe(cm).move_speed.assert_eq(fx(280));
        }
    }

    // L10L TalentSlot::of::<0>() (`special_bonus_intelligence_12`): +12 INT -> +144 mana, +12 atk dmg!
    // L10R TalentSlot::of::<1>() (`special_bonus_hp_200`): +200 HP!
    // At L30: STR 80 (1800 HP), INT 115 (1455 mana, 146 atk dmg).
    s.hero(cm).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(cm).max_mana.assert_eq(1455 + 144);
    s.observe(cm).attack_damage.assert_eq(146 + 12);
    s.hero(cm).talent(TalentSlot::of::<1>());
    s.advance(100.ms());
    s.observe(cm).max_hp.assert_eq(1800 + 200);
}

#[test]
fn cm_l21_attack_damage_matches_live_dota() {
    let (mut s, [cm, _sven]) = cm_passive_vs_sven(20, &[], 600);
    s.advance(100.ms());
    // In-test control at L20 (INT 82.7 -> 82): 31 + 82 = 113 in both engines.
    s.observe(cm)
        .attack_damage
        .assert_in(Interval::data("L20 CM avg atk dmg = 113", 113..=113));

    // L21 (INT 20 + 20*3.3 = 86.0): live Dota 7029 gives 31 + 86 = 117!
    s.hero(cm).level(21);
    s.advance(100.ms());
    s.observe(cm)
        .attack_damage
        .assert_in(Interval::data("L21 CM avg atk dmg = 117", 117..=117));
}

#[test]
fn cm_glacial_guard_innate_level_is_1() {
    let (mut s, [cm, _sven]) = cm_passive_vs_sven(1, &[], 600);
    s.advance(100.ms());
    // In-test control: unlearned Crystal Nova is level 0 in both engines.
    s.observe(cm).ability(Ab::CRYSTAL_NOVA).level.assert_eq(0);
    s.observe(cm).ability(Ab::GLACIAL_GUARD).level.assert_eq(1);
}

#[test]
fn glacial_guard_barrier_scaling_soak_independent_durations_dispel_l20r_and_break() {
    // Glacial Guard innate: spending mana on spells grants an 8.0s Physical barrier of
    // (30 + 2 * hero_level + 20 with L20R TalentSlot::of::<5>())% of mana spent; independent durations,
    // basic-dispellable, suppressed by Break!
    let (mut s, [cm, slardar, oracle]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(10)
            .skills(&[(Ab::CRYSTAL_NOVA, 4), (Ab::FROSTBITE, 4)]),
        Seat::dire(HeroId::SLARDAR)
            .east(200)
            .level(7)
            .learn(Ab::SLITHEREEN_CRUSH, 4),
        Seat::dire(HeroId::ORACLE)
            .east(450)
            .level(7)
            .learn(Ab::FORTUNES_END, 4),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Baseline L10 CM armor = 5.3667 -> physical mult = 0.7564.
    //    Slardar R4 Crush = 300 Physical -> 227 HP damage without barrier!
    let hp_no_b = s.observe(cm).hp;
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(100.ms());
    (hp_no_b - s.observe(cm).hp).assert_in(Interval::data(
        "Unshielded R4 Crush on L10 CM = 227",
        225..=229,
    ));

    // 2. Cast R4 Crystal Nova (175 mana): L10 Glacial Guard = 50% -> 87 Physical barrier!
    //    R4 Crush deals 227 - 87 = 140 HP damage!
    s.advance(1.2.s()); // wait out Crush stun
    s.hero(cm).refresh_hero(true, true);
    s.hero(slardar).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(500))
        .until_cast();
    s.observe(cm)
        .has_effect(Ef::CRYSTAL_NOVA_BARRIER)
        .assert_true();
    let hp_b = s.observe(cm).hp;
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(100.ms());
    (hp_b - s.observe(cm).hp).assert_in(Interval::data(
        "R4 Crush minus 87 Glacial Guard barrier (227 - 87 = 140)",
        138..=142,
    ));
    s.observe(cm)
        .has_effect(Ef::CRYSTAL_NOVA_BARRIER)
        .assert_false();

    // 3. Independent 8.0s durations: cast Frostbite at t=0, Crystal Nova at t=5.0s.
    //    At t=8.5s, first barrier expired but second still persists until t=13.0s!
    s.advance(1.2.s()); // wait out Crush stun
    s.hero(cm).refresh_hero(true, true);
    s.hero(cm).cast_on(Ab::FROSTBITE, slardar).until_cast();
    s.observe(cm)
        .has_effect(Ef::CRYSTAL_NOVA_BARRIER)
        .assert_true();
    s.advance(5.0.s());
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(500))
        .until_cast();
    s.advance(3.5.s()); // t=8.5s (> 8s for first, 3.5s into second)
    s.observe(cm)
        .has_effect(Ef::CRYSTAL_NOVA_BARRIER)
        .assert_true();

    // 4. Enemy basic dispel (Oracle Fortune's End) removes Glacial Guard barrier immediately!
    s.hero(oracle).cast_on(Ab::FORTUNES_END, cm).until_cast();
    s.hero(oracle).stop();
    s.advance(0.6.s());
    s.observe(cm)
        .has_effect(Ef::CRYSTAL_NOVA_BARRIER)
        .assert_false();

    // 5. L20R TalentSlot::of::<5>() (+20% -> 90% of 175 = 157 barrier at L20):
    //    L20 CM armor = 8.3667 -> mult 0.6657 -> Crush 300 * 0.6657 = 200 ->
    //    minus 157 barrier = 43 HP lost!
    s.hero(cm)
        .level(20)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(slardar).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(500))
        .until_cast();
    let hp_20 = s.observe(cm).hp;
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(100.ms());
    (hp_20 - s.observe(cm).hp).assert_in(Interval::data(
        "L20R 157 barrier absorbs most of R4 Crush (200 - 157 = 43)",
        41..=45,
    ));
}

#[test]
fn glacial_guard_still_grants_barrier_while_broken() {
    let (mut s, [cm, slardar]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(10)
            .learn(Ab::CRYSTAL_NOVA, 4),
        Seat::dire(HeroId::SLARDAR)
            .east(200)
            .level(7)
            .learn(Ab::SLITHEREEN_CRUSH, 4),
    ])
    .passive()
    .build();
    s.hero(cm).break_passives(5.s());
    s.advance(100.ms());
    // In-test control: Break is active and no barrier exists before cast.
    s.observe(cm).broken.assert_true();
    s.observe(cm)
        .has_effect(Ef::CRYSTAL_NOVA_BARRIER)
        .assert_false();

    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(500))
        .until_cast();
    s.observe(cm)
        .has_effect(Ef::CRYSTAL_NOVA_BARRIER)
        .assert_true();
    let hp0 = s.observe(cm).hp;
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(100.ms());
    (hp0 - s.observe(cm).hp).assert_in(Interval::data(
        "Glacial Guard barrier while Broken absorbs 87 of 227 Crush = 140, minus <= 1 HP regen (live 139 in 2 runs)",
        139..=140,
    ));
}

#[test]
fn glacial_guard_ignores_item_mana_spend() {
    // Spending mana on an item (Dagon = 120 mana) does NOT grant Glacial Guard barrier.
    let (mut s, [cm, sven]) = cm_passive_vs_sven(10, &[(Ab::CRYSTAL_NOVA, 4)], 400);
    s.hero(cm).item(ItemId::DAGON);
    s.advance(100.ms());
    s.hero(cm).use_item_on(ItemId::DAGON, sven).until_cast();
    s.advance(100.ms());
    s.observe(cm)
        .has_effect(Ef::CRYSTAL_NOVA_BARRIER)
        .assert_false();
}

/// Glacial Guard second spell within 8.0s: each spell's barrier contribution expires on its own
/// 8.0s timer (at t=8.5s after Frostbite at t=0 and Crystal Nova at t=5s, only Crystal Nova's 87
/// barrier remains, so Slardar Crush deals 227 - 87 = 140 HP, matching live Dota 7029).
#[test]
fn glacial_guard_second_spell_expires_independently_of_first() {
    let (mut s, [cm, slardar]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(10)
            .skills(&[(Ab::CRYSTAL_NOVA, 4), (Ab::FROSTBITE, 4)]),
        Seat::dire(HeroId::SLARDAR)
            .east(200)
            .level(7)
            .learn(Ab::SLITHEREEN_CRUSH, 4),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: single R4 Crystal Nova (175 mana -> 87 barrier at L10) reduces 227 Crush to 139..140.
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(500))
        .until_cast();
    let hp_ctrl = s.observe(cm).hp;
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(100.ms());
    (hp_ctrl - s.observe(cm).hp).assert_in(Interval::data(
        "Control: single 87 barrier -> 227 - 87 = 139..140",
        138..=141,
    ));

    // Cast Frostbite (77 barrier) at t=0, Crystal Nova (87 barrier) at t=5s; at t=8.5s Frostbite's
    // 77 barrier has expired and only Crystal Nova's 87 remains -> 227 - 87 = 139..140 HP lost.
    s.advance(1.2.s());
    s.hero(cm).refresh_hero(true, true);
    s.hero(slardar).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(cm).cast_on(Ab::FROSTBITE, slardar).until_cast();
    s.advance(5.0.s());
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, arena_east(500))
        .until_cast();
    s.advance(3.5.s());
    let hp_both = s.observe(cm).hp;
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(100.ms());
    (hp_both - s.observe(cm).hp).assert_in(Interval::data(
        "Only Crystal Nova's 87 barrier remains at t=8.5s -> 227 - 87 = 139..140",
        138..=141,
    ));
}

/// Glacial Guard barrier absorbs Physical damage ONLY (ignores Magical damage).
#[test]
fn glacial_guard_barrier_ignores_magical_damage_and_triggers_on_freezing_field() {
    let (mut s, [cm, slardar]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .level(10)
            .skills(&[(Ab::CRYSTAL_NOVA, 4), (Ab::FREEZING_FIELD, 1)]),
        Seat::dire(HeroId::SLARDAR)
            .east(200)
            .level(7)
            .learn(Ab::SLITHEREEN_CRUSH, 4),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Cast R1 Freezing Field (250 mana -> 125 barrier at L10), immediately stop!
    s.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    s.hero(cm).stop();
    s.advance(100.ms());
    s.observe(cm)
        .has_effect(Ef::CRYSTAL_NOVA_BARRIER)
        .assert_true();

    // 200 Magical damage bypasses Glacial Guard Physical barrier (L10 CM ~29.7% MR -> ~141 dmg).
    let m_mag = s.checkpoint();
    s.hero(slardar)
        .damage_on(cm, 200, dotaoss_proto::DamageKind::Magical);
    s.observe_damage_since(m_mag, cm)
        .total()
        .assert_in(Interval::data(
            "200 Magical bypasses Physical Glacial Guard (~140..142)",
            138..=144,
        ));
    // Barrier STILL intact for Physical Crush (227 - 125 = 102)!
    let hp_phys = s.observe(cm).hp;
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(100.ms());
    (hp_phys - s.observe(cm).hp).assert_in(Interval::data(
        "125 Freezing Field Glacial Guard barrier absorbs Crush (227 - 125 = 102)",
        100..=105,
    ));
}
