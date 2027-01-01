//! Comprehensive Dota 7.42a (`build 7029`) black-box E2E tests for Pangolier
//! (`npc_dota_hero_pangolier`):
//! - Base stats, Universal attribute growth, and Innate Fortune Favors the Bold
//! - Q — Swashbuckle (`pangolier_swashbuckle`, vector target, 60% potency, talents, Gleipnir, BKB, Root)
//! - W — Shield Crash (`pangolier_shield_crash`, flat barrier, dispel, talents, Gleipnir, Scepter)
//! - E — Lucky Shot (`pangolier_lucky_shot`, armor reduction, L10R, dispel, BKB, Break)
//! - R — Rolling Thunder (`pangolier_gyroshell` + `pangolier_gyroshell_stop`, talents, Root, cancel)
//! - Shard — Roll Up (`pangolier_rollup` + `pangolier_rollup_stop`, pauses Gyroshell, reactive roll-away)

mod dotaoss_only;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind as Dk, EffectId as Ef, Fixed, HeroId as Hero, ItemId,
    StatusFlags as Sf, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset, fixed,
};

fn me() -> Seat {
    Seat::rad(Hero::PANGOLIER)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

fn duel(a: Seat, b: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([a, b]).passive().build()
}

fn arena_passive<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

fn arena_facing<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).facing_each_other().build()
}

// =============================================================================
// 1. Base Stats, Universal Growth, and Innate (Fortune Favors the Bold)
// =============================================================================

/// Pangolier (`npc_dota_hero_pangolier`) L1 / L10 Universal stats + Innate Fortune Favors the Bold:
/// - L1: STR 20 (600 HP), AGI 17 (armor 1 + 17/6 = 3.833), INT 16 (267 mana), MS 300,
///   Universal (+0.45 dmg/attr * 53 = +23.85 -> 50..=56 attack dmg).
/// - L10: STR 44.3 (floor 44 -> 1080 HP), AGI 45.8 (armor 8.633), INT 38.5 (floor 38 -> 531 mana).
/// - Innate Fortune Favors the Bold applies aura debuff within 1200u (1260u with Gleipnir),
///   disabled by Break.
#[test]
fn pangolier_base_stats_level_growth_and_fortune_favors_the_bold_aura() {
    let (mut s, [pango, foe]) = duel(me(), lina_at(1235));

    // L1 exact build 7029 numbers.
    s.observe(pango).max_hp.assert_eq(600);
    s.observe(pango).max_mana.assert_eq(267);
    s.observe(pango).move_speed.assert_eq(fixed!(300));
    s.observe(pango).armor.assert_in(Interval::data(
        "L1 armor 1 + 17/6 = 3.833",
        Fixed::from_ratio(378, 100)..=Fixed::from_ratio(388, 100),
    ));
    s.observe(pango)
        .attack_damage
        .assert_in(Interval::data("L1 Universal attack damage (~53)", 49..=57));

    // L10 exact level growth (+2.7 STR, +3.2 AGI, +2.5 INT per level).
    s.hero(pango).level(10);
    s.observe(pango).max_hp.assert_eq(1080);
    s.observe(pango).max_mana.assert_eq(531);
    s.observe(pango).armor.assert_in(Interval::data(
        "L10 armor 1 + 45.8/6 = 8.633",
        Fixed::from_ratio(858, 100)..=Fixed::from_ratio(868, 100),
    ));

    // Fortune Favors the Bold aura (1200u base, widened to 1260u by Gleipnir):
    // At 1235u (> 1200 + 24 hull = 1224u -> outside base aura), Gleipnir pulls foe into aura!
    s.advance(600.ms());
    s.observe(foe)
        .has_effect(Ef::FORTUNE_FAVORS_THE_BOLD)
        .assert_false();

    s.hero(pango).item("item_gungir");
    s.advance(800.ms());
    s.observe(foe)
        .has_effect(Ef::FORTUNE_FAVORS_THE_BOLD)
        .assert_true();

    // Moving foe outside Gleipnir's 1260u aura (to 1400u) clears the aura debuff cleanly.
    s.hero(foe).at(arena_east(1400));
    s.advance(1.0.s());
    s.observe(foe)
        .has_effect(Ef::FORTUNE_FAVORS_THE_BOLD)
        .assert_false();
}

// =============================================================================
// 2. Swashbuckle (Q)
// =============================================================================

/// Swashbuckle (`pangolier_swashbuckle`) rank sweep (1..4) + 60% item potency +
/// L15R/L25R talents + BKB piercing damage & slow + Root:
/// - Mana 85 / 90 / 95 / 100, CD 19 / 16 / 13 / 10s (-2s L15R -> 8s).
/// - 4 slashes of 25 / 50 / 75 / 100 physical dmg (+20% attack dmg L25R), 100% MS slow for 0.6s.
/// - Diffusal Blade at 60% potency burns 24 mana/slash (96 total over 4 slashes).
/// - Both physical damage AND 100% MS slow pierce BKB; Root disables casting Swashbuckle.
#[test]
fn pangolier_swashbuckle_rank_sweep_potency_talents_bkb_and_root() {
    let cases: [(u8, i32, u64, i32, i32); 4] = [
        // (rank, mana, cd_s, 4_slash_dmg_lo, 4_slash_dmg_hi) on L1 Lina (armor 3.5 -> 1/1.21)
        (1, 85, 19, 78, 88),    // 4 * 25 / 1.21 = 82.6
        (2, 90, 16, 158, 172),  // 4 * 50 / 1.21 = 165.3
        (3, 95, 13, 240, 256),  // 4 * 75 / 1.21 = 247.9
        (4, 100, 10, 320, 342), // 4 * 100 / 1.21 = 330.6
    ];
    let (mut s, [pango, foe_slash, foe_root]) = arena_passive([
        me().level(10),
        // Placed 290u NW of dash endpoint east(50) (along the NW ray toward map origin, NOT on dash path):
        // hit by exactly 4 slashes (no dash-through strike) in both engines!
        Seat::dire(Hero::LINA).offset(-150, 210).items([
            "item_heart",
            "item_heart",
            "item_black_king_bar",
        ]),
        Seat::dire(Hero::LINA)
            .east(450)
            .items(["item_heart", "item_rod_of_atos"]),
    ]);
    let max_mana = 531;

    // 1. Rank sweep R1..R4 dashing to east(50) and slashing NW toward offset(-450, 500).
    for (rank, mana_cost, cd_s, lo, hi) in cases {
        s.hero(pango)
            .at(ARENA_WEST)
            .learn(Ab::SWASHBUCKLE, 1)
            .refresh_hero(true, true);
        s.hero(foe_slash).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(pango)
            .cast_vector(Ab::SWASHBUCKLE, arena_east(50), arena_offset(-450, 500))
            .until_cast();
        s.observe(pango).mana.assert_in(Interval::data(
            &format!("Swashbuckle R{rank} mana {mana_cost}"),
            (max_mana - mana_cost)..=(max_mana - mana_cost + 3),
        ));
        s.observe(pango)
            .ability(Ab::SWASHBUCKLE)
            .cooldown
            .assert_in(Interval::data(
                &format!("Swashbuckle R{rank} CD"),
                (cd_s.s() - 0.5.s())..=cd_s.s(),
            ));
        // Mid-slash: 100% MS slow drops Lina 290 -> 100 MS.
        s.advance(350.ms());
        s.observe(foe_slash).move_speed.assert_eq(fixed!(100));
        s.advance(550.ms());
        s.observe_damage_since(mark, foe_slash)
            .assert_in(Interval::data(
                &format!("Swashbuckle R{rank} 4-slash physical damage"),
                lo..=hi,
            ));
        // Slow (0.6s) clears cleanly after slashes finish.
        s.advance(450.ms());
        s.observe(foe_slash).move_speed.assert_eq(fixed!(290));
    }

    // 2. 60% item potency (Diffusal Blade: 40 * 0.60 = 24 mana/slash -> 96 mana burned over 4 slashes!).
    s.hero(pango)
        .at(ARENA_WEST)
        .item("item_diffusal_blade")
        .refresh_hero(true, true);
    s.hero(foe_slash).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(pango)
        .cast_vector(Ab::SWASHBUCKLE, arena_east(50), arena_offset(-450, 500))
        .until_cast();
    s.advance(800.ms());
    // Lina max_mana = 411; 411 - 96 = 315 (+ ~1.5 regen = ~316).
    s.observe(foe_slash).mana.assert_in(Interval::data(
        "Diffusal Blade at 60% potency burns 4 * 24 = 96 mana (411 - 96 = ~316)",
        310..=324,
    ));

    // 3. L15R (-2s CD -> 8s) + L25R (+20% attack dmg per slash)!
    s.hero(pango)
        .at(ARENA_WEST)
        .level(25)
        .talent("special_bonus_unique_pangolier_4")
        .talent("special_bonus_unique_pangolier_3")
        .refresh_hero(true, true);
    s.hero(foe_slash).refresh_hero(true, true);
    s.advance(100.ms());
    let m_tal = s.checkpoint();
    s.hero(pango)
        .cast_vector(Ab::SWASHBUCKLE, arena_east(50), arena_offset(-450, 500))
        .until_cast();
    s.observe(pango)
        .ability(Ab::SWASHBUCKLE)
        .cooldown
        .assert_in(Interval::data(
            "R4 + L15R (-2s) Swashbuckle CD = 8s",
            7.4.s()..=8.1.s(),
        ));
    s.advance(800.ms());
    // L25 Pango atk ~160 (+ Diffusal 15 AGI) -> +20% (~32/slash) -> 4 * (132 + 24 Diffusal) / 1.21 = ~515!
    s.observe_damage_since(m_tal, foe_slash)
        .assert_in(Interval::data(
            "L25R (+20% atk) + Diffusal (60% potency) 4-slash damage",
            470..=565,
        ));

    // 4. BKB: Swashbuckle physical slashes AND 100% MS slow pierce BKB (Diffusal burn blocked)!
    s.hero(pango).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe_slash).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe_slash)
        .use_item("item_black_king_bar")
        .until_cast();
    let m_bkb = s.checkpoint();
    s.hero(pango)
        .cast_vector(Ab::SWASHBUCKLE, arena_east(50), arena_offset(-450, 500))
        .until_cast();
    s.advance(350.ms());
    s.observe(foe_slash).move_speed.assert_eq(fixed!(100)); // 100% slow pierces BKB!
    s.advance(550.ms());
    s.observe_damage_since(m_bkb, foe_slash)
        .assert_in(Interval::data(
            "Swashbuckle physical slashes pierce BKB (Diffusal burn blocked)",
            400..=485,
        ));

    // 5. Root disables Swashbuckle (`try_cast_vector` rejected!).
    s.hero(pango).at(ARENA_WEST).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe_root)
        .use_item_on("item_rod_of_atos", pango)
        .until_cast();
    s.wait_status(pango, Sf::ROOTED);
    s.hero(pango)
        .try_cast_vector(Ab::SWASHBUCKLE, arena_east(250), arena_east(700))
        .expect_any_rejected();
}

/// Swashbuckle dash-through strike: an enemy Pangolier dashes through takes a 100-raw
/// contact strike during the dash itself, before any slash.
/// - Live Dota 7029: 150ms into the 0.25s dash (Pangolier ~333u along, past Lina at 250u), the
///   dashed-through Lina has already taken `100 / 1.21 = 83` physical damage.
///
/// The read happens before the slashes start, so it does not depend on the slash direction: the
/// exported vector order does not reproduce the drawn slash direction on live Dota (testkit gap).
#[test]
fn pangolier_swashbuckle_dash_through_deals_extra_strike() {
    let (mut s, [pango, foe_dash]) = arena_passive([
        me().level(10).skills(&[(Ab::SWASHBUCKLE, 4)]),
        lina_at(250).items(["item_heart", "item_heart"]),
    ]);

    let mark = s.checkpoint();
    s.hero(pango)
        .cast_vector(Ab::SWASHBUCKLE, arena_east(500), arena_offset(500, 600))
        .until_cast();
    // Control: Pangolier has not left the cast spot yet.
    s.observe(pango).pos.assert_eq(ARENA_WEST);
    s.advance(150.ms());
    // The dashed-through Lina already took the contact strike mid-dash.
    s.observe_damage_since(mark, foe_dash).assert_eq(83);
    s.advance(900.ms());
    // Control: the dash ends at the vector start.
    s.observe(pango).pos.assert_eq(arena_east(500));
}

// =============================================================================
// 3. Shield Crash (W) + Scepter
// =============================================================================

/// Shield Crash (`pangolier_shield_crash`) rank sweep (1..4) + flat barrier + dispel +
/// L15L (+125 barrier) + L20L (-1.5s CD) + Gleipnir (+60 radius) + Scepter 4-way slashes:
/// - 0.0s cast point, 75 mana, CD 15 / 12 / 9 / 6s (-1.5s L20L -> 4.5s), hops 225u forward.
/// - Physical AoE damage 60 / 120 / 180 / 240 in 500u radius (560u with Gleipnir).
/// - Flat all-damage barrier 60 / 120 / 180 / 240 (+125 L15L -> 365) on hitting >=1 enemy hero
///   (does NOT multiply by hero count); Basic dispel removes barrier.
/// - Scepter fires 2 Swashbuckle slashes at 75% damage in all 4 cardinal directions (reaches 850u!).
#[test]
fn pangolier_shield_crash_rank_sweep_barrier_dispel_talents_gleipnir_and_scepter() {
    let cases: [(u8, u64, i32, i32, i32); 4] = [
        // (rank, cd_s, dmg_lo, dmg_hi, barrier) on L1 Lina (1/1.21)
        (1, 15, 47, 53, 60),
        (2, 12, 95, 104, 120),
        (3, 9, 144, 154, 180),
        (4, 6, 193, 204, 240),
    ];
    let (mut s, [pango, foe1, foe2]) = arena_facing([
        me().level(20).held().no_auto_attack(),
        lina_at(225).items(["item_heart", "item_heart"]).passive(),
        Seat::dire(Hero::LINA)
            .offset(225, 120)
            .items(["item_heart", "item_heart"])
            .passive(),
    ]);

    // 1. Rank sweep R1..R4 hitting TWO enemy heroes: verifies flat barrier (NOT 2x!).
    for (rank, cd_s, lo, hi, barrier) in cases {
        s.hero(pango)
            .at(ARENA_WEST)
            .learn(Ab::SHIELD_CRASH, 1)
            .refresh_hero(true, true);
        s.hero(foe1).refresh_hero(true, true);
        s.hero(foe2).refresh_hero(true, true);
        s.dispel(pango, false, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
        s.observe(pango)
            .ability(Ab::SHIELD_CRASH)
            .cooldown
            .assert_in(Interval::data(
                &format!("Shield Crash R{rank} CD"),
                (cd_s.s() - 0.3.s())..=cd_s.s(),
            ));
        s.wait_effect(pango, Ef::SHIELD_CRASH_BUFF);
        s.observe_damage_since(mark, foe1)
            .by_ability(Ab::SHIELD_CRASH)
            .assert_in(Interval::data(
                &format!("Shield Crash R{rank} physical dmg"),
                lo..=hi,
            ));
        // Probe exact flat barrier size via 500 Pure damage (net HP loss = 500 - barrier, NOT 500 - 2*barrier!).
        let m_abs = s.checkpoint();
        s.hero(pango).damage(500, Dk::Pure);
        s.advance(100.ms());
        let expected_loss = 500 - barrier;
        s.observe_damage_since(m_abs, pango)
            .assert_in(Interval::data(
                &format!("Shield Crash R{rank} flat barrier {barrier} (even hitting 2 heroes)"),
                (expected_loss - 5)..=(expected_loss + 5),
            ));
    }

    // 2. L15L (+125 barrier -> 365), L20L (-1.5s CD -> 4.5s), and Basic Dispel removes barrier!
    s.hero(pango)
        .at(ARENA_WEST)
        .talent("special_bonus_unique_pangolier_shield_crash_herostacks")
        .talent("special_bonus_unique_pangolier_shield_crash_cooldown")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.observe(pango)
        .ability(Ab::SHIELD_CRASH)
        .cooldown
        .assert_in(Interval::data(
            "R4 + L20L (-1.5s) Shield Crash CD = 4.5s",
            4.1.s()..=4.6.s(),
        ));
    s.wait_effect(pango, Ef::SHIELD_CRASH_BUFF);
    let m_l15 = s.checkpoint();
    s.hero(pango).damage(500, Dk::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_l15, pango)
        .assert_in(Interval::data(
            "R4 + L15L (+125) barrier = 365 (500 - 365 = 135 dmg through)",
            130..=142,
        ));

    // Basic enemy dispel removes Shield Crash buff!
    s.hero(pango).at(ARENA_WEST).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.wait_effect(pango, Ef::SHIELD_CRASH_BUFF);
    s.dispel(pango, false, true);
    s.advance(100.ms());
    s.observe(pango)
        .has_effect(Ef::SHIELD_CRASH_BUFF)
        .assert_false();

    // 3. Gleipnir (+60 AoE -> 560u) + Scepter (2x 75% Swashbuckle slashes in 4 cardinal directions)!
    // Landing at east(225): foe1 at east(760) is 535u from landing (> 500u base, < 560u Gleipnir!),
    // foe2 at east(925) is 700u from landing (> 560u Shield Crash, inside 850u Scepter slash!).
    s.hero(foe1).at(arena_east(760)).refresh_hero(true, true);
    s.hero(foe2).at(arena_east(925)).refresh_hero(true, true);
    s.hero(pango)
        .at(ARENA_WEST)
        .learn(Ab::SWASHBUCKLE, 4)
        .item("item_gungir")
        .scepter()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_scep = s.checkpoint();
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(750.ms());
    // foe1 hit by Shield Crash (535u via Gleipnir -> ~198) + 2 Scepter slashes (2 * 75 / 1.21 = ~124) = ~322!
    s.observe_damage_since(m_scep, foe1)
        .by_ability(Ab::SHIELD_CRASH)
        .assert_in(Interval::data(
            "Shield Crash hits 535u via Gleipnir",
            193..=204,
        ));
    // foe2 (700u from landing) missed by Shield Crash (0), hit by 2x 75% Scepter slashes (~124)!
    s.observe_damage_since(m_scep, foe2)
        .by_ability(Ab::SHIELD_CRASH)
        .assert_eq(0);
    s.observe_damage_since(m_scep, foe2)
        .assert_in(Interval::data(
            "Scepter 2x 75% Swashbuckle slashes hit foe2 at 700u (~124)",
            118..=132,
        ));
}

// =============================================================================
// 4. Lucky Shot (E)
// =============================================================================

/// Lucky Shot (`pangolier_lucky_shot`):
/// - 17% PRD proc on attacks & abilities -> reduces armor by -8 at R4 (`3.5 -> -4.5`),
///   -10 with L10R (`special_bonus_unique_pangolier_luckyshot_armor`, `3.5 -> -6.5`).
/// - Basic dispellable, blocked by BKB, disabled by Break.
#[test]
fn pangolier_lucky_shot_armor_reduction_l10r_dispel_bkb_and_break() {
    let (mut s, [pango, foe]) = duel(
        me().level(10)
            .skills(&[(Ab::LUCKY_SHOT, 4)])
            .items(["item_moon_shard", "item_hyperstone"]),
        lina_at(130).items([
            "item_heart",
            "item_heart",
            "item_heart",
            "item_black_king_bar",
        ]),
    );

    // 1. Rapid attacks proc Lucky Shot (causal wait_effect): reduces Lina armor 3.5 -> -4.5 (-8)!
    s.hero(pango).attack(foe);
    s.wait_effect(foe, Ef::LUCKY_SHOT);
    s.hero(pango).hold();
    s.observe(foe).armor.assert_in(Interval::data(
        "R4 Lucky Shot reduces Lina armor 3.5 -> -4.5",
        Fixed::from_ratio(-46, 10)..=Fixed::from_ratio(-44, 10),
    ));

    // Basic dispel clears Lucky Shot immediately (armor returns to 3.5).
    s.dispel(foe, false, false);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::LUCKY_SHOT).assert_false();
    s.observe(foe).armor.assert_in(Interval::data(
        "Lina armor restored to 3.5 after basic dispel",
        Fixed::from_ratio(34, 10)..=Fixed::from_ratio(36, 10),
    ));

    // 2. L10R (`special_bonus_unique_pangolier_luckyshot_armor`, +2 -> -10 armor -> -6.5)!
    s.hero(pango)
        .talent("special_bonus_unique_pangolier_luckyshot_armor");
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    s.hero(pango).attack(foe);
    s.wait_effect(foe, Ef::LUCKY_SHOT);
    s.hero(pango).hold();
    s.observe(foe).armor.assert_in(Interval::data(
        "R4 + L10R Lucky Shot reduces Lina armor 3.5 -> -6.5",
        Fixed::from_ratio(-66, 10)..=Fixed::from_ratio(-64, 10),
    ));
    s.dispel(foe, false, false);
    s.advance(100.ms());

    // 3. BKB suppresses Lucky Shot armor reduction while Debuff Immunity is active!
    s.hero(foe).set_pools(100, 100);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(pango).attack(foe);
    s.advance(3.0.s());
    s.hero(pango).hold();
    s.observe(foe).armor.assert_in(Interval::data(
        "BKB suppresses Lucky Shot armor reduction (Lina stays at 3.5 armor)",
        Fixed::from_ratio(34, 10)..=Fixed::from_ratio(36, 10),
    ));
    s.advance(6.5.s()); // wait for BKB to expire
    s.dispel(foe, false, false);
    s.advance(100.ms());

    // 4. Break disables Lucky Shot across 3.0s of rapid attacks (~10+ hits)!
    s.hero(foe).set_pools(100, 100);
    s.break_passives(pango, 4.0.s());
    s.hero(pango).attack(foe);
    s.advance(3.0.s());
    s.hero(pango).hold();
    s.observe(foe).has_effect(Ef::LUCKY_SHOT).assert_false();
}

/// Lucky Shot dormant application through BKB:
/// - Live Dota 7029: a Lucky Shot proc on a BKB (debuff immune) target still applies
///   `modifier_pangolier_luckyshot_disarm`, dormant while BKB holds (armor stays 3.5), and the
///   `-8` armor takes effect the moment BKB (9s) ends (`3.5 - 8 = -4.5`).
///
/// Pangolier attacks only between 4.4s and 8.5s of the BKB: ~17 attacks at 700 AS make a 17% PRD
/// proc all but certain (under 0.02% odds of none), and any proc is still inside the 5s R4
/// duration at the 9.4s read.
#[test]
fn pangolier_lucky_shot_applies_dormantly_through_bkb() {
    let (mut s, [pango, foe]) = duel(
        me().level(18).skills(&[(Ab::LUCKY_SHOT, 4)]).items([
            "item_moon_shard",
            "item_moon_shard",
            "item_moon_shard",
            "item_moon_shard",
        ]),
        lina_at(130).items([
            "item_heart",
            "item_heart",
            "item_heart",
            "item_black_king_bar",
        ]),
    );
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(4.4.s());
    s.hero(pango).attack(foe);
    s.advance(4.1.s());
    s.hero(pango).hold();
    // Control: BKB still holds and suppresses the armor reduction at 8.5s.
    s.observe(foe).debuff_immune.assert_true();
    s.observe(foe).armor.assert_eq(Fixed::from_ratio(7, 2));
    // The dormant modifier sits on the BKB target and bites once BKB ends.
    s.observe(foe).has_effect(Ef::LUCKY_SHOT).assert_true();
    s.advance(0.9.s());
    s.observe(foe).debuff_immune.assert_false();
    s.observe(foe).armor.assert_eq(Fixed::from_ratio(-9, 2));
}

// =============================================================================
// 5. Rolling Thunder (R) & Shard Roll Up (D)
// =============================================================================

/// Rolling Thunder (`pangolier_gyroshell` + `pangolier_gyroshell_stop`):
/// - 1.2s cast point, mana 100 / 125 / 150, CD 100 / 90 / 80s (-15s L25L -> 65s).
/// - Basic dispel on cast, Debuff Immunity + 80% MR, disarms Pangolier.
/// - Physical collision damage = 100 / 200 / 300 + 80% attack damage, 1.2s stun + knockback.
/// - `GYROSHELL_STOP` cancels early; Swashbuckle cancels Gyroshell; Root disables casting.
#[test]
fn pangolier_rolling_thunder_dispel_immunity_damage_stop_swashbuckle_cancel_talents_and_root() {
    let (mut s, [pango, foe]) = arena_facing([
        me().level(25)
            .skills(&[
                (Ab::SWASHBUCKLE, 4),
                (Ab::SHIELD_CRASH, 4),
                (Ab::GYROSHELL, 3),
            ])
            .held()
            .no_auto_attack(),
        lina_at(320)
            .items([
                "item_heart",
                "item_heart",
                "item_rod_of_atos",
                "item_diffusal_blade",
            ])
            .passive(),
    ]);

    // 1. Root disables Rolling Thunder!
    s.hero(foe)
        .use_item_on("item_rod_of_atos", pango)
        .until_cast();
    s.wait_status(pango, Sf::ROOTED);
    s.hero(pango).try_cast(Ab::GYROSHELL).expect_any_rejected();
    s.dispel(pango, false, false);
    s.advance(100.ms());

    // 2. Basic dispel on cast (clears Diffusal slow) + Debuff Immunity + disarm + physical hit + stun!
    // L25 Pango attack damage ~155 -> R3 Gyroshell = 300 + 0.8 * 155 = ~424 raw -> 424 / 1.21 = ~350!
    s.hero(foe)
        .use_item_on("item_diffusal_blade", pango)
        .until_cast();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(pango)
        .cast(Ab::GYROSHELL)
        .until_effect(pango, Ef::GYROSHELL);
    s.observe(pango)
        .ability(Ab::GYROSHELL)
        .cooldown
        .assert_in(Interval::data("R3 Gyroshell 80s CD", 78.0.s()..=80.0.s()));
    s.observe(pango).debuff_immune.assert_true();
    s.observe(pango).disarmed.assert_true();
    // Wait for Pangolier to roll east into Lina at 320u (~1.0s ramp-up) -> stun + physical hit!
    s.wait_status(foe, Sf::STUNNED);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::GYROSHELL)
        .assert_in(Interval::data(
            "R3 Gyroshell collision damage (300 + 80% atk) on 6-armor Lina (~304)",
            295..=315,
        ));

    // `GYROSHELL_STOP` cancels Rolling Thunder early!
    s.hero(pango).try_cast(Ab::GYROSHELL_STOP).expect_accepted();
    s.advance(150.ms());
    s.observe(pango).has_effect(Ef::GYROSHELL).assert_false();
    s.observe(pango).disarmed.assert_false();

    // 3. L25L (`special_bonus_unique_pangolier_5`, -15s CD -> 65s) + Swashbuckle cancels Gyroshell!
    s.hero(pango)
        .at(ARENA_WEST)
        .talent("special_bonus_unique_pangolier_5")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(pango)
        .cast(Ab::GYROSHELL)
        .until_effect(pango, Ef::GYROSHELL);
    s.observe(pango)
        .ability(Ab::GYROSHELL)
        .cooldown
        .assert_in(Interval::data(
            "R3 + L25L (-15s) Gyroshell CD = 65s",
            63.0.s()..=65.2.s(),
        ));
    s.advance(300.ms());
    s.hero(pango)
        .cast_vector(Ab::SWASHBUCKLE, arena_east(250), arena_east(600))
        .until_cast();
    s.advance(150.ms());
    s.observe(pango).has_effect(Ef::GYROSHELL).assert_false();
}

/// Shard Roll Up (`pangolier_rollup` + `pangolier_rollup_stop`):
/// - Granted by Shard (`40s` CD, `75` mana, `2.25s` duration), grants Debuff Immunity + 80% MR.
/// - Stationary until attacked -> melee attack triggers reactive roll-away (`0.75s`), knocking back
///   and stunning an enemy standing behind Pangolier.
/// - Casting Roll Up during Rolling Thunder pauses Gyroshell and resumes it upon `ROLLUP_STOP`.
/// - Shield Crash during Roll Up hops in place (`0u` horizontal movement).
#[test]
fn pangolier_shard_rollup_pauses_gyroshell_shield_crash_in_place_and_reactive_roll() {
    let (mut s, [pango, sven, foe_behind]) = arena_facing([
        me().level(18)
            .skills(&[(Ab::SHIELD_CRASH, 4), (Ab::GYROSHELL, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::SVEN)
            .east(120)
            .item("item_heart")
            .passive(),
        Seat::dire(Hero::LINA)
            .east(-200)
            .items(["item_heart", "item_heart"])
            .passive(),
    ]);
    s.observe(pango).ability(Ab::ROLLUP).level.assert_eq(0);
    s.hero(pango).shard();
    s.observe(pango).ability(Ab::ROLLUP).level.assert_eq(1);

    // 1. Activate Roll Up (40s CD, Debuff Immunity) + Shield Crash hops in place (0u movement)!
    s.hero(pango)
        .cast(Ab::ROLLUP)
        .until_effect(pango, Ef::ROLLUP);
    s.observe(pango)
        .ability(Ab::ROLLUP)
        .cooldown
        .assert_in(Interval::data("Roll Up 40s CD", 39.0.s()..=40.0.s()));
    s.observe(pango).debuff_immune.assert_true();

    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(550.ms());
    s.observe(pango).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Shield Crash inside Roll Up hops in place (0u)",
            fixed!(0)..=fixed!(25),
        ),
    );

    // 2. Enemy melee attack triggers reactive roll-away west into foe_behind (-200u), stunning foe_behind!
    s.hero(sven).attack(pango);
    s.wait_status(foe_behind, Sf::STUNNED);
    s.advance(600.ms()); // let the 0.75s reactive roll complete
    s.observe(pango).pos.assert_outside(ARENA_WEST, fixed!(150));

    // Wait for Roll Up to finish, then verify Roll Up pauses Rolling Thunder and resumes on ROLLUP_STOP!
    s.advance(2.0.s());
    s.hero(sven).at(arena_east(1200)).hold();
    s.hero(foe_behind).at(arena_east(-1200));
    s.hero(pango).at(ARENA_WEST).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(pango)
        .cast(Ab::GYROSHELL)
        .until_effect(pango, Ef::GYROSHELL);
    s.advance(300.ms());
    s.hero(pango)
        .cast(Ab::ROLLUP)
        .until_effect(pango, Ef::ROLLUP);
    s.advance(200.ms());
    s.observe(pango).has_effect(Ef::ROLLUP).assert_true();
    s.hero(pango).try_cast(Ab::ROLLUP_STOP).expect_accepted();
    s.advance(150.ms());
    s.observe(pango).has_effect(Ef::ROLLUP).assert_false();
    s.observe(pango).has_effect(Ef::GYROSHELL).assert_true();
    s.hero(pango).try_cast(Ab::GYROSHELL_STOP).expect_accepted();
}

/// Shard Roll Up collision damage type:
/// - Live Dota 7029: `pangolier_rollup` has `AbilityUnitDamageType = DAMAGE_TYPE_MAGICAL`, so its
///   300 R3 collision damage is reduced by Magic Resistance (against Lina with 3 Cloaks -> ~59% MR,
///   deals `300 * 0.41 = ~123` magical damage).
#[test]
fn pangolier_shard_rollup_collision_damage_is_magical() {
    let (mut s, [pango, sven, foe_behind]) = arena_facing([
        me().level(18)
            .skills(&[(Ab::GYROSHELL, 3)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::SVEN)
            .east(120)
            .item("item_heart")
            .passive(),
        Seat::dire(Hero::LINA)
            .east(-200)
            .items([
                "item_cloak",
                "item_cloak",
                "item_cloak",
                "item_vitality_booster",
            ])
            .passive(),
    ]);

    // Control: Roll Up reactive roll-away stuns foe_behind and moves Pangolier west.
    s.hero(pango)
        .cast(Ab::ROLLUP)
        .until_effect(pango, Ef::ROLLUP);
    let mark = s.checkpoint();
    s.hero(sven).attack(pango);
    s.wait_status(foe_behind, Sf::STUNNED);
    s.observe(foe_behind).stunned.assert_true();
    s.advance(600.ms()); // let the 0.75s reactive roll complete
    s.observe(pango).pos.assert_outside(ARENA_WEST, fixed!(150));

    // Magical damage on 3-Cloak Lina (~59% MR: 1 - 0.715 * 0.8^3 = 0.634 -> 300 * 0.366 =
    // ~110..130), NOT Physical damage (300 / 1.21 = 248)!
    s.observe_damage_since(mark, foe_behind)
        .assert_in(Interval::data(
            "Roll Up R3 deals 300 Magical damage (~110..135 through 3 Cloaks), not 248 Physical",
            105..=145,
        ));
}

/// Rolling Thunder disables unit collision on an enemy during its collision knockback.
#[test]
fn dotaoss_bug_rolling_thunder_phases_the_knocked_back_enemy() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [pango, sven]) = TestServer::arena([
        Seat::rad(HeroId::PANGOLIER)
            .level(6)
            .learn(Ab::GYROSHELL, 1)
            .at(Vec2::from_ints(11248, 14948))
            .facing(Vec2::from_ints(12248, 14948))
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(Vec2::from_ints(11648, 14948))
            .passive(),
    ])
    .build();
    s.hero(pango).cast(Ab::GYROSHELL).until_damage_on(sven);
    s.advance(100.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}

/// Pangolier Roll Up (Shard) sets `phased` alongside `debuff_immune` and `disarmed`
/// (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_pangolier_rollup_sets_phased() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [pango, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_pangolier"))
            .level(18)
            .learn(ab("pangolier_gyroshell"), 3)
            .shard(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(pango).cast(ab("pangolier_rollup"));
    s.advance(0.5.s());

    s.observe(pango).debuff_immune.assert_true();
    s.observe(pango).disarmed.assert_true();
    s.observe(pango).phased.assert_true();
}

/// Pangolier Rolling Thunder locks walk move speed to `0.001` while rolling via its motion
/// controller (Dota 7.42a build 6997).
#[test]
fn dotaoss_bug_pangolier_gyroshell_sets_forward_move_speed() {
    use dotaoss_proto::Fixed;
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [pango, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_pangolier"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("pangolier_gyroshell"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(0.2.s());
    s.hero(pango).cast(ab("pangolier_gyroshell"));
    s.advance(1.5.s());

    // Dota 7.42a build 6997 locks Rolling Thunder walk speed to 0.001 u/s.
    s.observe(pango)
        .move_speed
        .assert_eq(Fixed::from_ratio(1, 1000));
}

/// Dota 7.42a build 6997 stuns and phases Pangolier during the Shield Crash jump.
#[test]
fn dotaoss_bug_shield_crash_stuns_pangolier_in_flight() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [pangolier]) = TestServer::arena([Seat::rad(HeroId::PANGOLIER)
        .learn(Ab::SHIELD_CRASH, 1)
        .passive()])
    .build();
    s.hero(pangolier).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(166.ms());
    s.observe(pangolier).phased.assert_true();
    s.observe(pangolier).stunned.assert_true();
}

/// Dota 7.42a build 6997 stuns Pangolier through Swashbuckle's slashes.
#[test]
fn dotaoss_bug_swashbuckle_stuns_pangolier_while_slashing() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [pangolier, _sven]) = TestServer::arena([
        Seat::rad(HeroId::PANGOLIER)
            .learn(Ab::SWASHBUCKLE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(240).passive(),
    ])
    .build();
    s.hero(pangolier)
        .cast_vector(Ab::SWASHBUCKLE, arena_east(130), arena_east(400))
        .until_cast();
    s.advance(166.ms());
    s.observe(pangolier).stunned.assert_true();
}

/// A hop of 225 units ends on a foe standing at 200. Live 7029 sets Pangolier down in clear space
/// beside it and leaves the foe where it was.
#[test]
fn pangolier_shield_crash_leaves_the_foe_it_lands_on_in_place() {
    let (mut s, [pango, foe]) = arena_facing([
        me().level(10).learn(Ab::SHIELD_CRASH, 4).passive(),
        Seat::dire(Hero::LION).east(200).passive(),
    ]);
    let mark = s.checkpoint();
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SHIELD_CRASH)
        .assert_in(Interval::data("Shield Crash R4 at 3 armor", 202..=204));
    s.observe(foe).pos.assert_within(
        arena_east(200),
        Interval::data("unmoved", fixed!(0)..=fixed!(1)),
    );
}

/// Rolling Thunder carries a foe it hits over 0.67 s. Live 7029 moves it 7.7 units a tick, 153 in
/// the end; the read, 0.4 s in, falls on its tenth to thirteenth step.
#[test]
fn pangolier_rolling_thunder_carries_its_victim_over_two_thirds_of_a_second() {
    let (mut s, [pango, foe]) = arena_facing([
        me().level(10).learn(Ab::GYROSHELL, 1).passive(),
        Seat::dire(Hero::LION)
            .east(500)
            .items(["item_heart"; 2])
            .passive(),
    ]);
    s.hero(pango).cast(Ab::GYROSHELL).until_cast();
    s.wait_for_damage_on(foe, foe, 4.s());
    s.advance(400.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(foe).pos.assert_within(
        arena_east(588),
        Interval::data("10 to 13 steps of 7.7", fixed!(0)..=fixed!(13)),
    );
}

/// Recasting Shield Crash while its barrier is active stacks the barrier amount (`240 + 240 = 480`)
/// rather than replacing it.
#[test]
fn pangolier_shield_crash_barrier_stacks_on_recast() {
    let (mut s, [pango, _foe]) = arena_facing([
        me().level(10)
            .learn(Ab::SHIELD_CRASH, 4)
            .items(["item_heart", "item_refresher"])
            .passive(),
        lina_at(225).items(["item_heart", "item_heart"]).passive(),
    ]);

    // Control: a single R4 Shield Crash absorbs 240 of 700 Pure damage (460 through).
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.wait_effect(pango, Ef::SHIELD_CRASH_BUFF);
    let m1 = s.checkpoint();
    s.hero(pango).damage(700, Dk::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m1, pango)
        .assert_in(Interval::data("700 - 240 single barrier = 460", 455..=465));

    // Cast twice via Refresher Orb while standing next to Lina -> stacked 480 barrier!
    s.hero(pango).at(ARENA_WEST).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.wait_effect(pango, Ef::SHIELD_CRASH_BUFF);
    s.hero(pango).use_item("item_refresher").until_cast();
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(550.ms());

    let m2 = s.checkpoint();
    s.hero(pango).damage(700, Dk::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m2, pango)
        .assert_in(Interval::data("700 - 480 stacked barrier = 220", 215..=225));
}

/// Shield Crash deals Physical damage (`DAMAGE_TYPE_PHYSICAL`), so it still damages a Debuff
/// Immune (BKB) enemy hero and grants Pangolier the Shield Crash barrier.
#[test]
fn pangolier_shield_crash_damages_bkb_enemy_and_grants_barrier() {
    let (mut s, [pango, foe]) = arena_facing([
        me().level(10).learn(Ab::SHIELD_CRASH, 4).passive(),
        lina_at(225)
            .items(["item_black_king_bar", "item_heart"])
            .passive(),
    ]);

    // Control: without BKB, Shield Crash damages Lina (~199) and grants Shield Crash barrier.
    let m_ctrl = s.checkpoint();
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.wait_effect(pango, Ef::SHIELD_CRASH_BUFF);
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::SHIELD_CRASH)
        .assert_in(Interval::data("Shield Crash R4 on non-BKB Lina", 190..=210));

    // Reset and repeat with BKB active on Lina: Physical damage (199) and barrier still apply.
    s.hero(pango).at(ARENA_WEST).refresh_hero(true, true);
    s.dispel(pango, false, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    let m_bkb = s.checkpoint();
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::SHIELD_CRASH)
        .assert_in(Interval::data(
            "Shield Crash R4 physical dmg through BKB (199)",
            190..=210,
        ));
    s.observe(pango)
        .has_effect(Ef::SHIELD_CRASH_BUFF)
        .assert_true();
}

/// Casting Shield Crash while Rooted hops in place (`0u` horizontal travel) instead of leaping 225u.
#[test]
fn pangolier_shield_crash_while_rooted_hops_in_place() {
    let (mut s, [pango, foe]) = arena_facing([
        me().level(10).learn(Ab::SHIELD_CRASH, 4).passive(),
        lina_at(400)
            .items(["item_rod_of_atos", "item_heart"])
            .passive(),
    ]);

    // Control: unrooted Shield Crash leaps 225u east.
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(600.ms());
    s.observe(pango).pos.assert_within(
        arena_east(225),
        Interval::data("unrooted 225u hop", fixed!(0)..=fixed!(12)),
    );

    // Return to ARENA_WEST, root with Rod of Atos, and cast Shield Crash: must land in place.
    s.hero(pango).at(ARENA_WEST).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on("item_rod_of_atos", pango)
        .until_cast();
    s.wait_effect(pango, Ef::ROD_OF_ATOS_DEBUFF);
    s.observe(pango).rooted.assert_true();

    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(600.ms());
    s.observe(pango).pos.assert_within(
        ARENA_WEST,
        Interval::data("rooted Shield Crash stays in place", fixed!(0)..=fixed!(12)),
    );
}

/// Rolling Thunder ramps forward speed from Pangolier's move speed up to 550 u/s (reaching ~494u
/// east at +1.1s), not from 0 u/s (~339u in dotaoss).
#[test]
fn pangolier_rolling_thunder_ramps_from_hero_speed_not_zero() {
    let (mut s, [pango, _foe]) = arena_facing([
        me().level(10).learn(Ab::GYROSHELL, 1).passive(),
        lina_at(1400).passive(),
    ]);

    s.hero(pango).cast(Ab::GYROSHELL).until_cast();
    s.advance(1.1.s());
    // Control: Pangolier is rolling.
    s.observe(pango).has_effect(Ef::GYROSHELL).assert_true();
    // Live reaches (13742.2, 5000) = east(494); dotaoss reaches only (13587.2, 5000) = east(339).
    s.observe(pango).pos.assert_within(
        arena_east(494),
        Interval::data(
            "1.1s Rolling Thunder distance (east(494))",
            fixed!(0)..=fixed!(25),
        ),
    );
}

/// Casting Shield Crash during Rolling Thunder carries Pangolier forward at roll speed (`550 u/s`,
/// landing ~458u further east at `east(952)` and hitting a foe at `east(1400)` inside its 500u
/// AoE), whereas dotaoss hops only 225u (`east(601)`, dealing 0 damage to `east(1400)`).
#[test]
fn pangolier_shield_crash_during_rolling_thunder_travels_at_roll_speed() {
    let (mut s, [pango, foe]) = arena_facing([
        me().level(10)
            .skills(&[(Ab::SHIELD_CRASH, 4), (Ab::GYROSHELL, 1)])
            .passive(),
        lina_at(1400).passive(),
    ]);

    s.hero(pango).cast(Ab::GYROSHELL).until_cast();
    s.advance(1.1.s());
    // Control: Pangolier is rolling and has not damaged foe at east(1400) yet.
    s.observe(pango).has_effect(Ef::GYROSHELL).assert_true();

    let hop = s.checkpoint();
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(767.ms());
    s.observe(pango).pos.assert_within(
        arena_east(952),
        Interval::data(
            "rolling Shield Crash lands at east(952) (dotaoss only reaches east(601))",
            fixed!(0)..=fixed!(30),
        ),
    );
    s.observe_damage_since(hop, foe)
        .by_ability(Ab::SHIELD_CRASH)
        .assert_in(Interval::data(
            "east(952) landing hits east(1400) inside 500u AoE (199)",
            190..=210,
        ));
}

/// Swashbuckle while Disarmed (Heaven's Halberd) still dashes, spends cooldown, and deals full
/// slash damage (`272` on Lina carrying Halberd).
#[test]
fn pangolier_swashbuckle_while_disarmed_still_deals_slash_damage() {
    let (mut s, [pango, foe]) = arena_passive([
        me().level(10).learn(Ab::SWASHBUCKLE, 4),
        Seat::dire(Hero::LINA).offset(-150, 210).items([
            "item_heavens_halberd",
            "item_heart",
            "item_heart",
        ]),
    ]);

    // Control: undisarmed Swashbuckle R4 deals 272 physical damage on Lina with Halberd's armor.
    let m_ctrl = s.checkpoint();
    s.hero(pango)
        .cast_vector(Ab::SWASHBUCKLE, arena_east(50), arena_offset(-450, 500))
        .until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data("undisarmed R4 Swashbuckle (272)", 260..=284));

    // Reset, disarm Pangolier with Heaven's Halberd, and cast the exact same Swashbuckle.
    s.hero(pango).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on("item_heavens_halberd", pango)
        .until_cast();
    s.advance(100.ms());
    s.observe(pango).disarmed.assert_true();

    let m_dis = s.checkpoint();
    s.hero(pango)
        .cast_vector(Ab::SWASHBUCKLE, arena_east(50), arena_offset(-450, 500))
        .until_cast();
    s.advance(800.ms());
    s.observe(pango)
        .ability(Ab::SWASHBUCKLE)
        .cooldown
        .assert_in(Interval::data("R4 Swashbuckle CD spent", 8.5.s()..=10.s()));
    s.observe_damage_since(m_dis, foe).assert_in(Interval::data(
        "disarmed R4 Swashbuckle still deals 272",
        260..=284,
    ));
}

/// Scepter Shield Crash fires no Swashbuckle slashes when Swashbuckle is unlearned (`level == 0`).
#[test]
fn pangolier_scepter_shield_crash_fires_no_slashes_when_swashbuckle_unlearned() {
    let (mut s, [pango, foe_near, foe_far]) = arena_facing([
        me().level(10)
            .learn(Ab::SHIELD_CRASH, 4)
            .scepter()
            .passive(),
        lina_at(225).item("item_heart").passive(),
        // 700u from landing at east(225): outside 500u Shield Crash, inside 850u Scepter slash ray.
        lina_at(925).item("item_heart").passive(),
    ]);

    let mark = s.checkpoint();
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(900.ms());

    // Control: Shield Crash itself still lands and damages the enemy within 500u.
    s.observe_damage_since(mark, foe_near)
        .by_ability(Ab::SHIELD_CRASH)
        .assert_in(Interval::data("Shield Crash R4 on near foe", 190..=210));
    // With Swashbuckle unlearned, Scepter must NOT fire Swashbuckle slashes at foe_far.
    s.observe_damage_since(mark, foe_far).total().assert_eq(0);
}

/// Shield Crash mid-air is cancelled (no landing damage, no barrier) by Cyclone, Meat Hook, and
/// Banish, while a mid-air Root halts horizontal travel yet still lands damage and barrier.
#[test]
fn pangolier_shield_crash_cancelled_by_cyclone_hook_banish_and_halted_by_mid_air_root() {
    // 1. Cyclone (Eul's) cancels Shield Crash mid-air: 0 damage, no barrier.
    let (mut s, [pango, foe]) = arena_passive([
        me().level(10)
            .learn(Ab::SHIELD_CRASH, 4)
            .facing(arena_east(1000)),
        lina_at(150).item("item_cyclone").item("item_heart"),
    ]);
    let m_cyc = s.checkpoint();
    s.hero(pango).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_cyclone", pango).until_cast();
    s.advance(3.s());
    s.observe_damage_since(m_cyc, foe)
        .by_ability(Ab::SHIELD_CRASH)
        .assert_eq(0);
    s.observe(pango)
        .has_effect(Ef::SHIELD_CRASH_BUFF)
        .assert_false();

    // 2. Meat Hook catching Pangolier mid-air cancels Shield Crash: 0 damage, no barrier.
    let (mut s2, [p2, pudge]) = arena_passive([
        me().level(10)
            .learn(Ab::SHIELD_CRASH, 4)
            .facing(arena_east(1000)),
        Seat::dire(Hero::PUDGE)
            .offset(100, -250)
            .facing(arena_offset(100, 0))
            .level(7)
            .learn(Ab::MEAT_HOOK, 4)
            .item("item_heart"),
    ]);
    let m_hook = s2.checkpoint();
    s2.hero(pudge).cast_on(Ab::MEAT_HOOK, arena_offset(100, 0));
    s2.advance(200.ms());
    s2.hero(p2).cast(Ab::SHIELD_CRASH).until_cast();
    s2.advance(1.5.s());
    s2.observe_damage_since(m_hook, pudge)
        .by_ability(Ab::SHIELD_CRASH)
        .assert_eq(0);
    s2.observe(p2)
        .has_effect(Ef::SHIELD_CRASH_BUFF)
        .assert_false();

    // 3. Banish (Disruption) mid-air cancels Shield Crash: 0 damage, no barrier.
    let (mut s3, [p3, sd]) = arena_passive([
        me().level(10)
            .learn(Ab::SHIELD_CRASH, 4)
            .facing(arena_east(1000)),
        Seat::dire(Hero::SHADOW_DEMON)
            .offset(100, -200)
            .facing(arena_offset(100, 0))
            .level(7)
            .learn(Ab::DISRUPTION, 1)
            .item("item_heart"),
    ]);
    let m_ban = s3.checkpoint();
    s3.hero(sd).cast_on(Ab::DISRUPTION, p3);
    s3.advance(150.ms());
    s3.hero(p3).cast(Ab::SHIELD_CRASH).until_cast();
    s3.advance(3.5.s());
    s3.observe_damage_since(m_ban, sd)
        .by_ability(Ab::SHIELD_CRASH)
        .assert_eq(0);
    s3.observe(p3)
        .has_effect(Ef::SHIELD_CRASH_BUFF)
        .assert_false();

    // 4. Mid-air Root (Rod of Atos) halts horizontal travel while preserving impact & barrier.
    let (mut s4, [p4, cm]) = arena_passive([
        me().level(10)
            .learn(Ab::SHIELD_CRASH, 4)
            .facing(arena_east(1000)),
        Seat::dire(Hero::CRYSTAL_MAIDEN)
            .offset(80, -140)
            .facing(arena_offset(80, 0))
            .item("item_rod_of_atos")
            .item("item_heart"),
    ]);
    let m_root = s4.checkpoint();
    s4.hero(p4).cast(Ab::SHIELD_CRASH).until_cast();
    s4.advance(100.ms());
    s4.hero(cm).use_item_on("item_rod_of_atos", p4).until_cast();
    s4.advance(1.s());
    assert!(
        s4.view(p4).pos.x > ARENA_WEST.x && s4.view(p4).pos.x < arena_east(170).x,
        "mid-air Root must halt Shield Crash horizontally between 0 and 170u, got {:?}",
        s4.view(p4).pos
    );
    s4.observe_damage_since(m_root, cm)
        .by_ability(Ab::SHIELD_CRASH)
        .assert_in(Interval::data("Shield Crash impact still fires", 150..=260));
    s4.observe(p4)
        .has_effect(Ef::SHIELD_CRASH_BUFF)
        .assert_true();
}

/// Bane's channel stuns through the debuff immunity of the ball, which then lies where it is.
#[test]
#[ignore = "pv3 RED: a stunned Pangolier rolls on"]
fn rolling_thunder_stands_still_while_fiends_grip_holds_pangolier() {
    let (mut s, [pangolier, bane]) = TestServer::arena([
        Seat::rad(Hero::PANGOLIER).level(20).learn(Ab::GYROSHELL, 3),
        Seat::dire(Hero::BANE)
            .offset(500, 200)
            .level(20)
            .learn(Ab::FIENDS_GRIP, 3),
    ])
    .passive()
    .build();
    s.hero(pangolier).cast(Ab::GYROSHELL).until_cast();
    s.advance(200.ms());
    s.hero(bane)
        .cast_on(Ab::FIENDS_GRIP, pangolier)
        .until_cast();
    s.advance(1500.ms());
    s.observe(pangolier).stunned.assert_true();
    s.observe(pangolier).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "a third of a second's roll before the grip",
            fixed!(0)..=fixed!(400),
        ),
    );
}

/// A lane creep's attack hurts a rolled up Pangolier but does not send him off: only the attack of
/// a hero, or of a hero's illusion, does.
#[test]
#[ignore = "pv3 RED: a creep's attack rolls Pangolier away"]
fn roll_up_stays_in_place_when_a_lane_creep_attacks() {
    let (mut s, [pangolier, _]) = TestServer::arena([
        Seat::rad(Hero::PANGOLIER).level(20).shard(),
        Seat::dire(Hero::LION).east(1500).level(20),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(pangolier, Team::Dire, arena_east(-110));
    s.hero(pangolier).cast(Ab::ROLLUP).until_cast();
    s.unit(creep).attack(pangolier);
    s.advance(1300.ms());
    s.observe(pangolier).pos.assert_within(
        ARENA_WEST,
        Interval::data("where he curled up", fixed!(0)..=fixed!(30)),
    );
}

/// Nor does the attack of a creep-hero: Warlock's golem.
#[test]
#[ignore = "pv3 RED: a golem's attack rolls Pangolier away"]
fn roll_up_stays_in_place_when_a_golem_attacks() {
    let (mut s, [pangolier, warlock]) = TestServer::arena([
        Seat::rad(Hero::PANGOLIER).level(20).shard(),
        Seat::dire(Hero::WARLOCK)
            .east(1000)
            .level(20)
            .learn(Ab::CHAOTIC_OFFERING, 3),
    ])
    .passive()
    .build();
    let golem = golem_at(&mut s, warlock, 150);
    s.hero(pangolier).at(ARENA_WEST);
    s.hero(pangolier).cast(Ab::ROLLUP).until_cast();
    let mark = s.checkpoint();
    s.unit(golem).attack(pangolier);
    s.advance(1300.ms());
    s.observe_damage_since(mark, pangolier).assert_gt(0);
    s.observe(pangolier).pos.assert_within(
        ARENA_WEST,
        Interval::data("where he curled up", fixed!(0)..=fixed!(30)),
    );
}

/// Warlock's golem, out of its fall, held `east` of the arena's west end.
fn golem_at(s: &mut TestServer, warlock: SeatHandle, east: i32) -> UnitHandle {
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(500))
        .until_cast();
    s.advance(1500.ms());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).at(arena_east(east)).hold();
    s.advance(1500.ms());
    golem
}

/// Level 20 Pangolier with rank 4 Swashbuckle, and `foe` 300 units past the end of a 100 unit dash.
/// The dash points at the middle of the map, where the live oracle aims its slashes.
fn swashbuckle_at(foe: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(Hero::PANGOLIER)
            .level(20)
            .learn(Ab::SWASHBUCKLE, 4),
        foe.offset(-276, 289).level(20),
    ])
    .passive()
    .build()
}

fn swashbuckle(s: &mut TestServer, pangolier: SeatHandle) {
    s.hero(pangolier)
        .cast_on(Ab::SWASHBUCKLE, arena_offset(-69, 72))
        .until_cast();
}

/// The slashes are no attacks that can miss: Windrun's 100 % evasion stops none of the four.
#[test]
#[ignore = "pv3 RED: the slashes of Swashbuckle can be evaded"]
fn swashbuckle_slashes_through_evasion() {
    let (mut s, [pangolier, foe]) =
        swashbuckle_at(Seat::dire(Hero::WINDRUNNER).learn(Ab::WINDRUN, 4));
    s.hero(foe).cast(Ab::WINDRUN).until_cast();
    let mark = s.checkpoint();
    swashbuckle(&mut s, pangolier);
    s.advance(700.ms());
    s.observe_damage_since(mark, foe).assert_in(Interval::data(
        "four slashes of 100 on Windranger's armor",
        240..=260,
    ));
}

/// Nor are they attacks to a damage block: 100 a slash meets Pudge's armor whole, where Crimson
/// Guard's block of more than 100 would leave nothing.
#[test]
#[ignore = "pv3 RED: a damage block stops the slashes of Swashbuckle"]
fn swashbuckle_slashes_through_crimson_guard() {
    let (mut s, [pangolier, foe]) =
        swashbuckle_at(Seat::dire(Hero::PUDGE).item("item_crimson_guard"));
    s.hero(foe).use_item("item_crimson_guard").until_cast();
    let mark = s.checkpoint();
    swashbuckle(&mut s, pangolier);
    s.advance(700.ms());
    s.observe_damage_since(mark, foe).assert_in(Interval::data(
        "four slashes of 100 on Pudge's armor with the Guard's",
        216..=232,
    ));
}

/// The line of the slashes is 155 units wide to either side, and an enemy's body counts: one whose
/// center is 165 off it is struck.
#[test]
#[ignore = "pv3 RED: the slashes of Swashbuckle pass by a body at their edge"]
fn swashbuckle_slashes_reach_a_body_at_the_edge_of_their_line() {
    let (mut s, [pangolier, foe]) = swashbuckle_at(Seat::dire(Hero::PUDGE));
    s.hero(foe).at(arena_offset(-395, 175));
    s.advance(200.ms());
    let mark = s.checkpoint();
    swashbuckle(&mut s, pangolier);
    s.advance(1.s());
    s.observe_damage_since(mark, foe).assert_gt(0);
}

/// The damage is Swashbuckle's, and is told so.
#[test]
#[ignore = "pv3 RED: the damage of Swashbuckle is told as an attack's"]
fn swashbuckle_damage_names_swashbuckle() {
    let (mut s, [pangolier, foe]) = swashbuckle_at(Seat::dire(Hero::PUDGE));
    let mark = s.checkpoint();
    swashbuckle(&mut s, pangolier);
    s.advance(700.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SWASHBUCKLE)
        .assert_gt(0);
}

/// `attack_interval` is 0.1 s: the four slashes take three tenths of a second, not four.
#[test]
#[ignore = "pv3 RED: the slashes of Swashbuckle come a tick too late each"]
fn swashbuckle_slashes_every_tenth_of_a_second() {
    let (mut s, [pangolier, foe]) = swashbuckle_at(Seat::dire(Hero::LINA).item("item_heart"));
    swashbuckle(&mut s, pangolier);
    let mut hit_ticks = Vec::new();
    let mut mark = s.checkpoint();
    for tick in 0..24 {
        s.advance(TICK);
        if s.observe_damage_since(mark, foe).total().value() > 0 {
            hit_ticks.push(tick);
        }
        mark = s.checkpoint();
    }
    let gaps: Vec<i32> = hit_ticks.windows(2).map(|pair| pair[1] - pair[0]).collect();
    assert_eq!(gaps, [3, 3, 3], "ticks between the slashes");
}

const TICK: core::time::Duration = core::time::Duration::from_nanos(33_333_333);

/// Pangolier is held for a while past the last slash: half a second after the cast he still is.
#[test]
#[ignore = "pv3 RED: Swashbuckle lets Pangolier go at the last slash"]
fn swashbuckle_holds_pangolier_past_the_last_slash() {
    let (mut s, [pangolier, _]) = swashbuckle_at(Seat::dire(Hero::PUDGE));
    swashbuckle(&mut s, pangolier);
    s.advance(500.ms());
    s.observe(pangolier).stunned.assert_true();
    s.advance(200.ms());
    s.observe(pangolier).stunned.assert_false();
}

/// A stun does not end Swashbuckle, in its dash or in its slashes.
#[test]
#[ignore = "pv3 RED: a stun ends Swashbuckle"]
fn swashbuckle_goes_on_while_pangolier_is_stunned() {
    let (mut s, [pangolier, foe]) = swashbuckle_at(Seat::dire(Hero::PUDGE));
    let mark = s.checkpoint();
    swashbuckle(&mut s, pangolier);
    s.hero(foe).stun(pangolier, 1.s());
    s.advance(700.ms());
    s.observe(pangolier).stunned.assert_true();
    s.observe_damage_since(mark, foe).assert_in(Interval::data(
        "four slashes of 100 on Pudge's armor",
        260..=295,
    ));
}

/// A hex does end the slashes: two of the four have fallen by then, or one.
#[test]
#[ignore = "pv3 RED: a hexed Pangolier goes on slashing"]
fn swashbuckle_slashes_end_when_pangolier_is_hexed() {
    let (mut s, [pangolier, foe]) = swashbuckle_at(Seat::dire(Hero::PUDGE));
    swashbuckle(&mut s, pangolier);
    s.advance(200.ms());
    s.hero(foe).control(pangolier, ControlKind::Hex, 2.s());
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.advance(700.ms());
    s.observe_damage_since(mark, foe).assert_eq(0);
}

/// Live: 183 damage and the barrier, from within the banish.
#[test]
#[ignore = "pv3 RED: a banish in the air does not call Shield Crash off (live 183; dotaoss 0)"]
fn shield_crash_lands_from_within_a_disruption() {
    let (mut s, [pangolier, demon]) = TestServer::arena([
        Seat::rad(Hero::PANGOLIER)
            .level(10)
            .learn(Ab::SHIELD_CRASH, 4)
            .facing(arena_east(1000)),
        Seat::dire(Hero::SHADOW_DEMON)
            .offset(100, -200)
            .facing(arena_offset(100, 0))
            .level(7)
            .learn(Ab::DISRUPTION, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(demon).cast_on(Ab::DISRUPTION, pangolier);
    s.advance(200.ms());
    s.hero(pangolier).cast(Ab::SHIELD_CRASH);
    s.advance(300.ms());
    // Control: he is banished with the crash still to come.
    s.observe(pangolier)
        .has_effect(Ef::SHADOW_DEMON_DISRUPTION)
        .assert_true();
    s.advance(900.ms());
    // Who struck is not told while he is hidden, so all the damage counts.
    s.observe_damage_since(mark, demon)
        .assert_in(Interval::data("rank 4 after armor", 170..=195));
}
