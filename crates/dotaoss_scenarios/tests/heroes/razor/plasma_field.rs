//! Plasma Field (`razor_plasma_field`): ranks 1–4 max-range damage, slow, mana & CD,
//! Basic dispel, BKB, L10L slow duration, L25L second ring (`+0.8s`, `-30%` damage),
//! Gleipnir radius widening, death completion, mid-range distance scaling, close-range return
//! timing, and Kaya & Sange drop mid-flight.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer};

use super::{axe_l1_magic, fx, pudge_l1_magic, rz_passive_vs_axe};

#[test]
fn plasma_field_ranks_1_to_4_dispel_bkb_l10l_l25l_and_death_completion() {
    // KV 7029 `razor_plasma_field`:
    //   damage_min: 35/40/45/50, damage_max: 80/115/150/185
    //   slow_min: 5%, slow_max: 25/30/35/40%, slow_duration: 1.5s (+0.75s L10L -> 2.25s)
    //   radius: 700 (+75 Gleipnir -> 775), mana: 125, CD: 13/12/11/10s
    //   L25L (`special_bonus_unique_razor_plasmafield_second_ring`): +0.8s 2nd ring at -30% dmg!
    // Uses 890u (full max damage, unaffected by mid-range distance scaling RED!) for clean green checks.
    let (mut s, [r, far]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .level(25)
            .learn(Ab::PLASMA_FIELD, 1),
        Seat::dire(HeroId::PUDGE)
            .east(890)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // R1: 125 mana (951 -> 826), 13s CD; 2 passes at max damage 80 -> 2 * 80 * 0.73 = 116.8 -> 117!
    s.observe(r).max_mana.assert_eq(951);
    let m1 = s.checkpoint();
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.observe(r).mana.assert_in(Interval::data(
        "R1 Plasma Field mana 951 - 125 = 826 (+regen)",
        826..=830,
    ));
    s.observe(r)
        .ability(Ab::PLASMA_FIELD)
        .cooldown
        .assert_in(Interval::data(
            "R1 Plasma Field 13s CD",
            12.6.s()..=13.0.s(),
        ));
    s.advance(2.9.s());
    s.observe_damage_since(m1, far)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "R1 Plasma Field 2 max-range passes at 890u (2 * 80 * 0.73 = 117)",
            115..=119,
        ));

    // R4: 10s CD, Basic dispel clears PLASMA_FIELD_SLOW cleanly, 2 max-range passes = 2 * 185 * 0.73 = 270!
    s.hero(r)
        .learn(Ab::PLASMA_FIELD, 3)
        .refresh_hero(true, true);
    let m4 = s.checkpoint();
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.observe(r)
        .ability(Ab::PLASMA_FIELD)
        .cooldown
        .assert_in(Interval::data("R4 Plasma Field 10s CD", 9.6.s()..=10.0.s()));
    s.advance(1.35.s());
    s.observe(far)
        .has_effect(Ef::PLASMA_FIELD_SLOW)
        .assert_true();
    s.dispel(far, false, false);
    s.advance(50.ms());
    s.observe(far)
        .has_effect(Ef::PLASMA_FIELD_SLOW)
        .assert_false();
    s.advance(1.6.s());
    s.observe_damage_since(m4, far)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "R4 Plasma Field 2 max-range passes at 890u (2 * 185 * 0.73 = 270)",
            268..=273,
        ));

    // BKB on far Pudge: 40% Magical damage (270 * 0.4 = 108), slow suppressed (MS stays 280)!
    s.advance(1.8.s());
    s.hero(r).refresh_hero(true, true);
    s.hero(far).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.advance(2.9.s());
    s.observe_damage_since(m_bkb, far)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "R4 Plasma Field 2 max-range passes vs BKB Pudge (270 * 0.4 = 108)",
            106..=111,
        ));
    s.observe(far).move_speed.assert_eq(fx(280));

    // L10L (+0.75s slow -> 2.25s) + L25L (+0.8s 2nd ring at -30% -> 1.7 * 270 = 459)!
    s.advance(6.5.s());
    s.hero(r)
        .talent("special_bonus_unique_razor_4")
        .talent("special_bonus_unique_razor_plasmafield_second_ring")
        .refresh_hero(true, true);
    let m_l25 = s.checkpoint();
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.advance(3.9.s());
    s.observe_damage_since(m_l25, far)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "R4 + L25L 2 rings at 890u (1.7 * 270 = 459)",
            455..=464,
        ));
    s.observe(far)
        .has_effect(Ef::PLASMA_FIELD_SLOW)
        .assert_true();

    // Death completion: Razor dies right after casting Plasma Field -> ring STILL hits for full max dmg!
    // Level Pudge to 30 first so killing Razor doesn't change Pudge's INT/MR mid-flight!
    s.advance(2.6.s());
    s.hero(far).level(30);
    s.hero(r).refresh_hero(true, true);
    s.advance(100.ms());
    let m_alive30 = s.checkpoint();
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.advance(3.9.s());
    s.observe_damage_since(m_alive30, far)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "control: R4 + L25L Plasma Field alive on L30 Pudge (418)",
            414..=422,
        ));
    let m_dead = s.checkpoint();
    s.hero(r).refresh_hero(true, true);
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.advance(100.ms());
    s.hero(far).hit(r, 9999, dotaoss_proto::DamageKind::Pure);
    s.advance(3.8.s());
    s.observe(r).alive.assert_false();
    s.observe_damage_since(m_dead, far)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "R4 + L25L Plasma Field completes after Razor dies on L30 Pudge (418)",
            414..=422,
        ));
}

#[test]
fn plasma_field_gleipnir_radius_and_ring_width_boundary() {
    // Bare radius 700 + ring width (200) + hull (24) = 924u; Gleipnir adds +75 -> 999u!
    let (mut s, [r, inside, outside]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR).level(7).learn(Ab::PLASMA_FIELD, 4),
        Seat::dire(HeroId::AXE).east(890).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(960).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Bare: 890u hit (2 passes of max 185 -> 270 on Axe), 960u missed (0).
    let m1 = s.checkpoint();
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.advance(2.9.s());
    s.observe_damage_since(m1, inside)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "Bare R4 Plasma Field hits 890u (2 * 185 * 0.7275 = 269)",
            axe_l1_magic(185) * 2 - 4..=axe_l1_magic(185) * 2 + 4,
        ));
    s.observe_damage_since(m1, outside)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_eq(0);

    // Equip Gleipnir (+75 -> radius 775): 960u is now HIT!
    s.hero(r).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.advance(2.9.s());
    s.observe_damage_since(m2, outside)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "Gleipnir widens R4 Plasma Field to hit 960u (~270)",
            pudge_l1_magic(185) * 2 - 4..=pudge_l1_magic(185) * 2 + 4,
        ));
}

#[test]
#[ignore = "pv3 RED: Plasma Field interpolates damage by center dist/700 (dotaoss 120u=108, 500u=214, 650u=256 vs live Dota 7029 88, 195, 237)"]
fn plasma_field_mid_range_distance_scaling_matches_live_dota() {
    // Control: at 890u (max damage), BOTH live Dota 7029 and dotaoss deal ~270 on L1 Sven.
    // At close/mid-range (120u, 500u, 650u), dotaoss interpolates by exact center distance `dist/700`
    // (107 at 120u, 214 at 500u, 256 at 650u), while live Dota 7029 deals ~74 at 120u, 195 at 500u,
    // and 237 at 650u!
    let (mut s, [r, near_120, mid_500, mid_650, max_890]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR).level(7).learn(Ab::PLASMA_FIELD, 4),
        Seat::dire(HeroId::LION)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(500)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(650)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(890)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.advance(2.9.s());
    // Control: 890u takes full max damage (~270) in BOTH engines.
    s.observe_damage_since(m, max_890)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "control: R4 Plasma Field max damage at 890u (270)",
            268..=274,
        ));
    // Live Dota close/mid-range distance scaling:
    s.observe_damage_since(m, near_120)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "R4 Plasma Field 2 passes at 120u on L1 Lion (live 88 vs dotaoss 108)",
            85..=91,
        ));
    s.observe_damage_since(m, mid_500)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "R4 Plasma Field 2 passes at 500u on L1 Axe (live 195 vs dotaoss 214)",
            192..=198,
        ));
    s.observe_damage_since(m, mid_650)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "R4 Plasma Field 2 passes at 650u on L1 Pudge (live 237 vs dotaoss 256)",
            234..=240,
        ));
}

#[test]
#[ignore = "pv3 RED: Plasma Field snapshots Kaya & Sange spell amp at cast (dotaoss 298 after drop vs live Dota 7029 bare 270)"]
fn plasma_field_spell_amp_is_evaluated_dynamically_when_kaya_dropped_mid_flight() {
    // Uses 890u (full max damage = 270 bare / 297 with Kaya & Sange +10% in BOTH engines,
    // zero confound with mid-range distance scaling!):
    //   1. Control: keeping Kaya & Sange deals 297 (294..=300) in BOTH engines.
    //   2. Dropping Kaya & Sange right after cast (before ring reaches 890u):
    //      live Dota 7029 evaluates spell amp dynamically -> bare 270, whereas dotaoss snapshots
    //      `damage_amp_bp` at cast (`razor.rs:50`) -> 297!
    let (mut s, [r, far]) = rz_passive_vs_axe(7, &[(Ab::PLASMA_FIELD, 4)], 890);
    s.hero(r).item("item_kaya_and_sange");
    s.hero(far).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // Control: keep Kaya & Sange -> amplified 297 in BOTH engines.
    let m_kept = s.checkpoint();
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.advance(2.9.s());
    s.observe_damage_since(m_kept, far)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "control: R4 Plasma Field at 890u keeping Kaya & Sange (+10% = 297)",
            294..=300,
        ));

    // Drop Kaya & Sange immediately after cast (verify max_mana dropped before impact!):
    s.hero(r).refresh_hero(true, true);
    let m_drop = s.checkpoint();
    s.hero(r).cast(Ab::PLASMA_FIELD).until_cast();
    s.hero(r).drop_item("item_kaya_and_sange", ARENA_WEST);
    s.advance(2.9.s());
    s.observe(r).max_mana.assert_eq(483);
    s.observe_damage_since(m_drop, far)
        .by_ability(Ab::PLASMA_FIELD)
        .assert_in(Interval::data(
            "R4 Plasma Field at 890u after Kaya dropped mid-flight: bare 270 (dotaoss 298)",
            267..=273,
        ));
}
