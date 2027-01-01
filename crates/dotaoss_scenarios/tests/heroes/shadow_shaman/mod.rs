//! Comprehensive Dota 7.42a (`build 7029`) black-box E2E tests for Shadow Shaman
//! (`npc_dota_hero_shadow_shaman`):
//! - Base stats, attribute growth, and L10L mana regen talent
//! - Innate — Fowl Play (`shadow_shaman_fowl_play`)
//! - Q — Ether Shock (`shadow_shaman_ether_shock`)
//! - W — Hex (`shadow_shaman_voodoo`)
//! - E — Shackles (`shadow_shaman_shackles`, Scepter Ether Shock + ally cast + break range)
//! - Shard — Urnaconda (`shadow_shaman_urnaconda`)
//! - R — Mass Serpent Ward (`shadow_shaman_mass_serpent_ward`, L15R/L20L/L25L talents)

mod dotaoss_only;

use dotaoss_proto::{AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, HeroId as Hero};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::mark_at;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
    fixed,
};

fn me() -> Seat {
    Seat::rad(Hero::SHADOW_SHAMAN)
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

// =============================================================================
// 1. Base Stats, Level Growth, and L10L Mana Regen Talent
// =============================================================================

/// Shadow Shaman (`npc_dota_hero_shadow_shaman`) L1 / L10 stats + L10L (`+1.75` mana regen):
/// - L1: STR 20 (640 HP), AGI 16 (4.67 armor), INT 23 (351 mana, 27.875% MR), atk 63..70, MS 285.
/// - L10: STR 40.7 (1080 HP), AGI 30.4 (7.07 armor), INT 52.7 (699 mana, 31.59% MR), atk 92..99.
/// - L10L (`special_bonus_mp_regen_175`) adds +1.75 mana/s (`+8.75` extra mana over 5s).
#[test]
fn shadow_shaman_base_stats_and_level_growth() {
    let (mut s, [ss, _foe]) = duel(me(), lina_at(600));

    // L1 exact build 7029 numbers: STR 20 -> 200 + 20*20 = 600 HP.
    s.observe(ss).max_hp.assert_eq(600);
    s.observe(ss).max_mana.assert_eq(351);
    s.observe(ss).move_speed.assert_eq(fixed!(285));
    s.observe(ss).armor.assert_in(Interval::data(
        "L1 armor 2 + 16/6 = 4.667",
        Fixed::from_ratio(46, 10)..=Fixed::from_ratio(48, 10),
    ));
    s.observe(ss)
        .attack_damage
        .assert_in(Interval::data("L1 attack damage 63..=70", 63..=70));

    // L10 exact level growth (+2.3 STR -> floor 40 -> 1000 HP, +1.6 AGI, +3.3 INT).
    s.hero(ss).level(10);
    s.observe(ss).max_hp.assert_eq(1000);
    s.observe(ss).max_mana.assert_eq(699);
    s.observe(ss).armor.assert_in(Interval::data(
        "L10 armor 2 + 30.4/6 = 7.067",
        Fixed::from_ratio(70, 10)..=Fixed::from_ratio(72, 10),
    ));
    s.observe(ss)
        .attack_damage
        .assert_in(Interval::data("L10 attack damage 92..=99", 92..=99));
}

#[test]
fn shadow_shaman_mana_regeneration_talent_gives_its_whole_1_75() {
    // Level 10 Shadow Shaman has 23 + 9 * 3.3 = 52.7 intelligence, 2.635 mana a second, and the
    // talent (`special_bonus_mp_regen_175`) adds 1.75: 4.385 a second, 175.4 in 40 seconds.
    let (mut s, [shaman, _]) = duel(me().level(10), lina_at(1500));
    // Control: 105.4 in 40 seconds without it.
    s.set_mana(shaman, 0);
    s.advance(40.s());
    s.observe(shaman)
        .mana
        .assert_in(Interval::data("40 s of 2.635, within one point", 104..=106));
    s.hero(shaman).talent("special_bonus_mp_regen_175");
    s.set_mana(shaman, 0);
    s.advance(40.s());
    s.observe(shaman)
        .mana
        .assert_in(Interval::data("40 s of 4.385, within one point", 174..=176));
}

// =============================================================================
// 2. Ether Shock (Q)
// =============================================================================

/// Ether Shock rank sweep (ranks 1..4) + target cap + Gleipnir cone + L25R + Linken's/Lotus + BKB:
/// - Mana 90 / 105 / 120 / 135, CD 14 / 12 / 10 / 8s, range 600u.
/// - Magical damage 125 / 190 / 255 / 320 (+250 L25R -> 570); targets 3 / 5 / 7 / 9.
/// - Expanding cone 200..300u over 600u widened by Gleipnir (+60 -> 260..360u).
/// - Blocked by Linken's, reflected by Lotus, BKB rejects direct cast (secondary BKB takes 40%).
#[test]
fn shadow_shaman_ether_shock_rank_sweep_cone_talents_gleipnir_linkens_lotus_and_bkb() {
    let cases: [(u8, i32, u64, i32, i32); 4] = [
        // (rank, mana, cd_s, dmg_lo, dmg_hi) on L1 Lina (28.5% MR -> 0.715)
        (1, 90, 14, 87, 92),    // 125 * 0.715 = 89.4
        (2, 105, 12, 133, 139), // 190 * 0.715 = 135.9
        (3, 120, 10, 179, 186), // 255 * 0.715 = 182.3
        (4, 135, 8, 225, 233),  // 320 * 0.715 = 228.8
    ];
    let (mut s, [ss, foe1, foe2, foe3, foe4]) = arena_passive([
        me().level(10),
        lina_at(350).items(["item_heart", "item_heart", "item_black_king_bar"]),
        Seat::dire(Hero::LINA).east(420).item("item_heart"),
        Seat::dire(Hero::LINA).east(490).item("item_heart"),
        Seat::dire(Hero::LINA).east(560).item("item_heart"),
    ]);
    let max_mana = 699;

    for (rank, mana_cost, cd_s, lo, hi) in cases {
        s.hero(ss)
            .learn(Ab::ETHER_SHOCK, 1)
            .refresh_hero(true, true);
        for f in [foe1, foe2, foe3, foe4] {
            s.hero(f).refresh_hero(true, true);
        }
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe1).until_cast();
        s.advance(100.ms());
        s.observe(ss).mana.assert_in(Interval::data(
            &format!("Ether Shock R{rank} mana {mana_cost}"),
            (max_mana - mana_cost)..=(max_mana - mana_cost + 3),
        ));
        s.observe(ss)
            .ability(Ab::ETHER_SHOCK)
            .cooldown
            .assert_in(Interval::data(
                &format!("Ether Shock R{rank} CD"),
                (cd_s.s() - 0.3.s())..=cd_s.s(),
            ));
        s.observe_damage_since(mark, foe1)
            .by_ability(Ab::ETHER_SHOCK)
            .assert_in(Interval::data(
                &format!("Ether Shock R{rank} primary dmg"),
                lo..=hi,
            ));
        s.observe_damage_since(mark, foe2)
            .by_ability(Ab::ETHER_SHOCK)
            .assert_in(Interval::data(
                &format!("Ether Shock R{rank} secondary dmg"),
                lo..=hi,
            ));
        s.observe_damage_since(mark, foe3)
            .by_ability(Ab::ETHER_SHOCK)
            .assert_in(Interval::data(
                &format!("Ether Shock R{rank} 3rd target dmg"),
                lo..=hi,
            ));
        if rank == 1 {
            // R1 hits at most 3 targets -> 4th farthest enemy takes 0!
            s.observe_damage_since(mark, foe4)
                .by_ability(Ab::ETHER_SHOCK)
                .assert_eq(0);
        } else {
            // R2+ hits 5/7/9 targets -> 4th enemy IS hit!
            s.observe_damage_since(mark, foe4)
                .by_ability(Ab::ETHER_SHOCK)
                .assert_in(Interval::data(
                    &format!("Ether Shock R{rank} 4th target dmg"),
                    lo..=hi,
                ));
        }
    }

    // Gleipnir (+60 AoE): foe1 at east(200), foe2 at (200, 268) -> strictly outside base cone
    // (200..233 + 24 hull <= 257 < 268), strictly inside Gleipnir cone (260..293 + 24 >= 284 > 268)!
    s.hero(foe1).at(arena_east(200)).refresh_hero(true, true);
    s.hero(foe2)
        .at(arena_offset(200, 268))
        .refresh_hero(true, true);
    s.hero(foe3).at(arena_east(1050));
    s.hero(foe4).at(arena_east(1150));
    s.hero(ss).refresh_hero(true, true);
    s.advance(100.ms());
    let m_no_gl = s.checkpoint();
    s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_no_gl, foe2)
        .by_ability(Ab::ETHER_SHOCK)
        .assert_eq(0);

    s.hero(ss).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_gl, foe2)
        .by_ability(Ab::ETHER_SHOCK)
        .assert_in(Interval::data(
            "Ether Shock hits (200, 268) with Gleipnir",
            225..=233,
        ));

    // L25R (`special_bonus_unique_shadow_shaman_3`, +250 damage -> 570 * 0.715 = 407.5).
    s.hero(ss)
        .level(25)
        .talent("special_bonus_unique_shadow_shaman_3")
        .refresh_hero(true, true);
    s.hero(foe1).refresh_hero(true, true);
    s.advance(100.ms());
    let m_l25 = s.checkpoint();
    s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe1).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_l25, foe1)
        .by_ability(Ab::ETHER_SHOCK)
        .assert_in(Interval::data(
            "R4 + L25R (+250) Ether Shock damage (~408)",
            402..=414,
        ));

    // Linken's Sphere blocks Ether Shock; Lotus Orb reflects Ether Shock back onto Shadow Shaman!
    s.hero(foe1)
        .item("item_sphere")
        .item("item_lotus_orb")
        .refresh_hero(true, true);
    s.hero(ss).refresh_hero(true, true);
    s.advance(100.ms());
    let m_link = s.checkpoint();
    s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe1).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_link, foe1)
        .by_ability(Ab::ETHER_SHOCK)
        .assert_eq(0);

    // Pop Lotus Orb while Linken's is on CD -> Lotus inherits original caster's L25R (+250 -> 570)!
    // L25 SS (+ Gleipnir 14 INT -> 116.2 INT -> 39.5% MR) takes ~341!
    s.hero(ss).refresh_hero(true, true);
    s.hero(foe1)
        .use_item_on("item_lotus_orb", foe1)
        .until_cast();
    let m_lotus = s.checkpoint();
    s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe1).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_lotus, ss)
        .by_ability(Ab::ETHER_SHOCK)
        .assert_in(Interval::data(
            "Lotus reflected L25R Ether Shock on L25 SS (~341)",
            332..=354,
        ));
    s.observe_damage_since(m_lotus, foe1)
        .by_ability(Ab::ETHER_SHOCK)
        .assert_in(Interval::data(
            "Original L25R Ether Shock still lands on foe1",
            390..=414,
        ));

    // BKB: secondary enemy with BKB inside cone takes 40% magical damage (570 * 0.715 * 0.4 = 163).
    s.hero(foe2).at(arena_east(420)).refresh_hero(true, true);
    s.hero(foe1).at(arena_east(480)).refresh_hero(true, true);
    s.hero(ss).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe1).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe2).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, foe1)
        .by_ability(Ab::ETHER_SHOCK)
        .assert_in(Interval::data(
            "Secondary BKB target takes 40% Ether Shock dmg (~163)",
            155..=172,
        ));
}

// =============================================================================
// 3. Hex / Voodoo (W)
// =============================================================================

/// Hex (`shadow_shaman_voodoo`) rank sweep (ranks 1..4) + Strong Dispel + L15L Break +
/// illusion instant kill + Linken's & Lotus:
/// - 0.0s cast point, mana 120 / 140 / 160 / 180, CD 24 / 20 / 16 / 12s, range 550u.
/// - Duration 2.0 / 2.3 / 2.6 / 2.9s, 100 MS, hexed/silenced/disarmed/muted, NOT broken at base.
/// - Basic dispel does NOT remove Hex; Strong dispel DOES remove Hex.
/// - L15L (`special_bonus_unique_shadow_shaman_7`) adds Break (`broken == true`).
/// - Instantly destroys enemy illusions; blocked by Linken's; reflected by Lotus Orb.
#[test]
fn shadow_shaman_voodoo_hex_rank_sweep_dispel_l15l_break_linkens_and_lotus() {
    let cases: [(u8, i32, u64, u64); 4] = [
        // (rank, mana, cd_s, dur_ms)
        (1, 120, 24, 2000),
        (2, 140, 20, 2300),
        (3, 160, 16, 2600),
        (4, 180, 12, 2900),
    ];
    let (mut s, [ss, foe]) = duel(
        me().level(15),
        lina_at(350).items(["item_heart", "item_sphere", "item_lotus_orb"]),
    );
    // L15 SS INT = 23 + 14*3.3 = 69.2 (floor 69 -> max_mana 75 + 828 = 903).
    let max_mana = 903;

    // Pop Linken's first so rank sweep lands cleanly.
    s.hero(ss).learn(Ab::ETHER_SHOCK, 1);
    s.hero(ss).cast_on(Ab::ETHER_SHOCK, foe).until_cast();
    s.advance(100.ms());

    for (rank, mana_cost, cd_s, dur_ms) in cases {
        s.hero(ss)
            .learn(Ab::SHADOW_SHAMAN_VOODOO, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());

        s.hero(ss)
            .cast_on(Ab::SHADOW_SHAMAN_VOODOO, foe)
            .until_effect(foe, Ef::SHADOW_SHAMAN_VOODOO);
        s.observe(ss).mana.assert_in(Interval::data(
            &format!("Hex R{rank} mana {mana_cost}"),
            (max_mana - mana_cost)..=(max_mana - mana_cost + 3),
        ));
        s.observe(ss)
            .ability(Ab::SHADOW_SHAMAN_VOODOO)
            .cooldown
            .assert_in(Interval::data(
                &format!("Hex R{rank} CD"),
                (cd_s.s() - 0.3.s())..=cd_s.s(),
            ));
        s.observe(foe).hexed.assert_true();
        s.observe(foe).silenced.assert_true();
        s.observe(foe).disarmed.assert_true();
        s.observe(foe).muted.assert_true();
        s.observe(foe).broken.assert_false();
        s.observe(foe).move_speed.assert_eq(fixed!(100));

        // Timeline: still hexed near end, unhexed after dur_ms.
        s.advance((dur_ms - 350).ms());
        s.observe(foe).hexed.assert_true();
        s.advance(550.ms());
        s.observe(foe).hexed.assert_false();
        s.observe(foe).move_speed.assert_eq(fixed!(290));
    }

    // Basic dispel does NOT remove Hex; Strong dispel DOES remove Hex!
    s.hero(ss).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ss)
        .cast_on(Ab::SHADOW_SHAMAN_VOODOO, foe)
        .until_effect(foe, Ef::SHADOW_SHAMAN_VOODOO);
    s.dispel(foe, false, false);
    s.advance(100.ms());
    s.observe(foe).hexed.assert_true();
    s.dispel(foe, true, false);
    s.advance(100.ms());
    s.observe(foe).hexed.assert_false();

    // L15L (`special_bonus_unique_shadow_shaman_7`) causes Hex to Break!
    s.hero(ss)
        .talent("special_bonus_unique_shadow_shaman_7")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ss)
        .cast_on(Ab::SHADOW_SHAMAN_VOODOO, foe)
        .until_effect(foe, Ef::SHADOW_SHAMAN_VOODOO);
    s.observe(foe).hexed.assert_true();
    s.observe(foe).broken.assert_true();
    s.dispel(foe, true, false);
    s.advance(100.ms());

    // Linken's Sphere blocks Hex; Lotus Orb reflects Hex back onto Shadow Shaman!
    s.hero(foe).refresh_hero(true, true);
    s.hero(ss).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ss)
        .cast_on(Ab::SHADOW_SHAMAN_VOODOO, foe)
        .until_cast();
    s.advance(150.ms());
    s.observe(foe).hexed.assert_false();

    s.hero(ss).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(ss)
        .cast_on(Ab::SHADOW_SHAMAN_VOODOO, foe)
        .until_cast();
    s.advance(150.ms());
    s.observe(ss).hexed.assert_true();
    s.observe(foe).hexed.assert_true();
}

// =============================================================================
// 4. Shackles (E) & Scepter Upgrade
// =============================================================================

/// Shackles rank sweep (ranks 1..4) + 100% self-heal + Strong Dispel + interrupt + L10R/L20R +
/// Linken's & Lotus:
/// - Mana 125 / 140 / 155 / 170, CD 15 / 14 / 13 / 12s, range 450u.
/// - Channel 2.4 / 3.0 / 3.6 / 4.2s (+1.5s L20R -> 5.7s), total magical damage 100 / 160 / 220 / 280
///   (+170 L10R -> 450), heals Shadow Shaman for 100% of post-mitigation damage dealt.
/// - Interrupting channel releases victim immediately; Basic dispel fails, Strong dispel clears.
#[test]
fn shadow_shaman_shackles_rank_sweep_heal_dispel_talents_linkens_and_lotus() {
    let cases: [(u8, i32, u64, u64, i32, i32); 4] = [
        // (rank, mana, cd_s, chan_ms, dmg_lo, dmg_hi) on L1 Lina (0.715, 0.1s per-tick integer beats)
        (1, 125, 15, 2400, 68, 76),   // 24 ticks -> ~72
        (2, 140, 14, 3000, 110, 124), // 30 ticks -> ~120
        (3, 155, 13, 3600, 174, 186), // 36 ticks * 5 = 180
        (4, 170, 12, 4200, 204, 216), // 42 ticks * 5 = 210
    ];
    let (mut s, [ss, foe]) = duel(
        me().level(20),
        lina_at(350).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    // L20 SS INT = 23 + 19*3.3 = 85.7 (floor 85 -> max_mana 75 + 1020 = 1095).
    let max_mana = 1095;

    for (rank, mana_cost, cd_s, chan_ms, lo, hi) in cases {
        s.hero(ss).learn(Ab::SHACKLES, 1).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(ss)
            .cast_on(Ab::SHACKLES, foe)
            .until_effect(foe, Ef::SHADOW_SHAMAN_SHACKLES);
        s.observe(ss).mana.assert_in(Interval::data(
            &format!("Shackles R{rank} mana {mana_cost}"),
            (max_mana - mana_cost)..=(max_mana - mana_cost + 4),
        ));
        s.observe(ss)
            .ability(Ab::SHACKLES)
            .cooldown
            .assert_in(Interval::data(
                &format!("Shackles R{rank} CD"),
                (cd_s.s() - 0.5.s())..=cd_s.s(),
            ));
        s.observe(foe).stunned.assert_true();

        // Still bound near end, released after full channel!
        s.advance((chan_ms - 400).ms());
        s.observe(foe).stunned.assert_true();
        s.advance(600.ms());
        s.observe(foe).stunned.assert_false();
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::SHACKLES)
            .assert_in(Interval::data(
                &format!("Shackles R{rank} total channel damage"),
                lo..=hi,
            ));
    }

    // L10R (+170 dmg -> 450 raw -> ~342..348 over 57 ticks) + L20R (+1.5s -> 5.7s channel)!
    s.hero(ss)
        .talent("special_bonus_unique_shadow_shaman_6")
        .talent("special_bonus_unique_shadow_shaman_2")
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m_tal = s.checkpoint();
    s.hero(ss)
        .cast_on(Ab::SHACKLES, foe)
        .until_effect(foe, Ef::SHADOW_SHAMAN_SHACKLES);
    s.advance(5.2.s()); // > 4.2s base, < 5.7s L20R!
    s.observe(foe).stunned.assert_true();
    s.advance(0.8.s()); // 6.0s total -> channel ended
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::SHACKLES)
        .assert_in(Interval::data(
            "R4 + L10R (+170) + L20R (+1.5s) Shackles total damage (~342..348)",
            336..=354,
        ));

    // Basic dispel does NOT remove Shackles; Strong dispel DOES; caster stop releases victim!
    s.hero(ss).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ss)
        .cast_on(Ab::SHACKLES, foe)
        .until_effect(foe, Ef::SHADOW_SHAMAN_SHACKLES);
    s.dispel(foe, false, false);
    s.advance(150.ms());
    s.observe(foe).stunned.assert_true();
    s.dispel(foe, true, false);
    s.advance(150.ms());
    s.observe(foe).stunned.assert_false();

    // Caster Stop ends Shackles immediately.
    s.hero(ss).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ss)
        .cast_on(Ab::SHACKLES, foe)
        .until_effect(foe, Ef::SHADOW_SHAMAN_SHACKLES);
    s.advance(300.ms());
    s.hero(ss).stop();
    s.advance(150.ms());
    s.observe(foe).stunned.assert_false();
}

/// Scepter Shackles (`shadow_shaman_shackles` + Scepter):
/// - +150 cast range (`450 -> 600u`: hits enemy at `560u` without walking).
/// - Cast on enemy does NOT hit the shackled primary enemy with Scepter Ether Shock, while zapping
///   a second enemy within `600u` of the shackled target.
/// - Cast on an ally applies `SHADOW_SHAMAN_SHACKLES` without stunning or damaging the ally, while
///   still zapping enemies within `600u` of the ally with Ether Shock!
#[test]
fn shadow_shaman_scepter_shackles_range_ally_cast_and_ether_shock() {
    let (mut s, [ss, ally, foe1, foe2]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::ETHER_SHOCK, 4), (Ab::SHACKLES, 4)])
            .scepter(),
        Seat::rad(Hero::SVEN).east(250),
        lina_at(560).items(["item_heart", "item_heart"]),
        Seat::dire(Hero::LINA)
            .east(800)
            .items(["item_heart", "item_heart"]),
    ]);

    // 1. Scepter +150 cast range (450 -> 600u): casts on foe1 at 560u from ARENA_WEST without walking!
    let m_en = s.checkpoint();
    s.hero(ss)
        .cast_on(Ab::SHACKLES, foe1)
        .until_effect(foe1, Ef::SHADOW_SHAMAN_SHACKLES);
    s.observe(ss).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Scepter Shackles casts at 560u without moving",
            fixed!(0)..=fixed!(25),
        ),
    );
    s.advance(1.2.s());
    s.hero(ss).stop();
    s.advance(100.ms());
    // Primary shackled enemy takes 0 Ether Shock damage; nearby foe2 (240u away) takes Scepter shocks!
    s.observe_damage_since(m_en, foe1)
        .by_ability(Ab::ETHER_SHOCK)
        .assert_eq(0);
    s.observe_damage_since(m_en, foe2).assert_in(Interval::data(
        "Scepter Shackles zaps nearby foe2 with Ether Shock",
        220..=470,
    ));

    // 2. Scepter Shackles on ALLY: no stun/damage to ally, zaps nearby enemy foe1 (310u from ally)!
    s.hero(ss).refresh_hero(true, true);
    s.hero(foe1).refresh_hero(true, true);
    s.advance(100.ms());
    let m_ally = s.checkpoint();
    s.hero(ss)
        .cast_on(Ab::SHACKLES, ally)
        .until_effect(ally, Ef::SHADOW_SHAMAN_SHACKLES);
    s.advance(1.2.s());
    s.observe(ally)
        .has_effect(Ef::SHADOW_SHAMAN_SHACKLES)
        .assert_true();
    s.observe(ally).stunned.assert_false();
    s.observe_damage_since(m_ally, ally).assert_eq(0);
    s.observe_damage_since(m_ally, foe1)
        .assert_in(Interval::data(
            "Ally Scepter Shackles zaps nearby enemy with Ether Shock",
            220..=470,
        ));
    s.hero(ss).stop();
}

/// Shackles self-heal (`heal_percentage = 100`):
/// - Live Dota 7029: Shackles heals Shadow Shaman for 100% of PRE-MITIGATION `total_damage`
///   (`280` at R4, even against a high-MR target taking only ~88 post-MR damage!).
#[test]
fn shadow_shaman_shackles_heals_pre_mitigation_damage() {
    let (mut s, [ss, foe]) = duel(
        me().level(18).skills(&[(Ab::SHACKLES, 4)]),
        lina_at(350).items([
            "item_pipe",
            "item_cloak",
            "item_cloak",
            "item_cloak",
            "item_vitality_booster",
        ]),
    );
    // L18 SS max_hp = 200 + floor(20 + 17*2.3)*20 = 1380; damage 800 -> 580 HP.
    s.hero(ss).damage(800, Dk::Pure);
    s.advance(100.ms());

    // Control (PASS in both engines): Shackles deals ~85-135 post-MR magical damage to high-MR Lina.
    let mark = s.checkpoint();
    s.hero(ss)
        .cast_on(Ab::SHACKLES, foe)
        .until_effect(foe, Ef::SHADOW_SHAMAN_SHACKLES);
    s.advance(4.5.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SHACKLES)
        .assert_in(Interval::data(
            "R4 Shackles post-MR dmg on high-MR Lina",
            80..=140,
        ));

    // Shadow Shaman heals full 280 pre-mitigation + ~31 regen (~580 + 280 + 31 = ~891 HP),
    // NOT post-mitigation (~580 + 110 + 31 = ~721 HP)!
    s.observe(ss).hp.assert_in(Interval::data(
        "Shackles heals 100% pre-mitigation 280 + ~31 regen (~891 HP)",
        850..=940,
    ));
}

/// Scepter Shackles ally break range (`SHADOW_SHAMAN_SHACKLES_V.ally_break_range = 2000`):
/// - Live Dota 7029: moving a shackled ally more than `2000u` away from Shadow Shaman immediately
///   breaks Shackles (`has_effect(SHADOW_SHAMAN_SHACKLES) == false`).
#[test]
fn shadow_shaman_scepter_shackles_breaks_past_ally_break_range() {
    let (mut s, [ss, ally, _foe]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::ETHER_SHOCK, 4), (Ab::SHACKLES, 4)])
            .scepter(),
        Seat::rad(Hero::SVEN).east(250),
        lina_at(1400),
    ]);

    // Control (PASS in both engines): Scepter Shackles binds ally cleanly at 250u without stunning.
    s.hero(ss)
        .cast_on(Ab::SHACKLES, ally)
        .until_effect(ally, Ef::SHADOW_SHAMAN_SHACKLES);
    s.advance(300.ms());
    s.observe(ally)
        .has_effect(Ef::SHADOW_SHAMAN_SHACKLES)
        .assert_true();
    s.observe(ally).stunned.assert_false();

    // Control (passes in both engines): 1900u is still inside the 2000u ally_break_range.
    s.hero(ally).at(arena_east(1900));
    s.advance(300.ms());
    s.observe(ally)
        .has_effect(Ef::SHADOW_SHAMAN_SHACKLES)
        .assert_true();

    // 2100u (just past the 2000u ally_break_range) breaks Shackles.
    s.hero(ally).at(arena_east(2100));
    s.advance(300.ms());
    s.observe(ally)
        .has_effect(Ef::SHADOW_SHAMAN_SHACKLES)
        .assert_false();
}

/// Scepter Shackles tooltip: "Shackles can now also be cast on allies and Mass Serpent Wards".
/// Live Dota 7029 accepts a Scepter Shackles cast on Shadow Shaman's own Serpent Ward: the ward
/// wears `modifier_shadow_shaman_shackles`. Control: the same Scepter cast on an allied hero works in both engines.
#[test]
fn shadow_shaman_scepter_shackles_binds_own_serpent_ward() {
    let (mut s, [ss, ally, _foe]) = arena_passive([
        me().level(18)
            .skills(&[
                (Ab::ETHER_SHOCK, 4),
                (Ab::SHACKLES, 4),
                (Ab::MASS_SERPENT_WARD, 1),
            ])
            .scepter(),
        Seat::rad(Hero::SVEN).east(-250),
        lina_at(1400),
    ]);
    // Control (passes in both engines): Scepter Shackles binds an allied hero.
    s.hero(ss).cast_on(Ab::SHACKLES, ally).until_cast();
    s.advance(400.ms());
    s.observe(ally)
        .has_effect(Ef::SHADOW_SHAMAN_SHACKLES)
        .assert_true();
    s.hero(ss).stop();
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(Ef::SHADOW_SHAMAN_SHACKLES)
        .assert_false();

    s.hero(ss)
        .cast_on(Ab::MASS_SERPENT_WARD, arena_east(300))
        .until_cast();
    s.advance(200.ms());
    let ward = s.summoned(
        ss,
        Ab::MASS_SERPENT_WARD,
        "npc_dota_shadow_shaman_ward_1",
        0,
    );
    s.hero(ss).refresh_hero(true, true);
    s.advance(100.ms());

    // The cast on the own ward is accepted and binds it in live Dota 7029.
    s.hero(ss).try_cast_on(Ab::SHACKLES, ward).allow_rejected();
    s.advance(600.ms());
    s.observe(ward)
        .has_effect(Ef::SHADOW_SHAMAN_SHACKLES)
        .assert_true();
}

/// Scepter Shackles initial Ether Shock timing:
/// - Live Dota 7029: Scepter Shackles fires its 1st Ether Shock at channel start (0.0s), then every
///   0.9s: a nearby Lina has taken 1 / 2 / 3 shocks (229 / 458 / 687) by 0.4s / 1.4s / 2.3s.
#[test]
fn shadow_shaman_scepter_shackles_fires_first_ether_shock_on_start() {
    let (mut s, [ss, foe1, foe2]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::ETHER_SHOCK, 4), (Ab::SHACKLES, 4)])
            .scepter(),
        lina_at(350).items(["item_heart", "item_heart"]),
        Seat::dire(Hero::LINA)
            .east(550)
            .items(["item_heart", "item_heart"]),
    ]);

    let mark = s.checkpoint();
    s.hero(ss)
        .cast_on(Ab::SHACKLES, foe1)
        .until_effect(foe1, Ef::SHADOW_SHAMAN_SHACKLES);
    // Shocks at 0.0s, 0.9s and 1.8s of the channel (`320 * 0.715 = 229` each on foe2)
    // -> 1 shock by 0.4s, 2 by 1.4s, 3 by 2.3s in live Dota 7029.
    s.advance(0.4.s());
    s.observe_damage_since(mark, foe2).assert_eq(229);
    s.advance(1.0.s());
    s.observe_damage_since(mark, foe2).assert_eq(458);
    s.advance(0.9.s());
    s.observe_damage_since(mark, foe2).assert_eq(687);
    s.hero(ss).stop();
    s.advance(100.ms());
    // Control (PASS in both engines): the shackled foe1 itself never takes the radiated Ether Shock.
    s.observe_damage_since(mark, foe1)
        .by_ability(Ab::ETHER_SHOCK)
        .assert_eq(0);
}

// =============================================================================
// 5. Innate — Fowl Play
// =============================================================================

/// Innate Fowl Play (`shadow_shaman_fowl_play`):
/// - Lethal damage saves Shadow Shaman alive (120s CD), applies Strong Dispel (clears stun),
///   disjoints in-flight projectiles, grants 1.0s of 100% damage reduction (0 follow-up damage),
///   and transforms Shadow Shaman into a hexed chicken for 3.0s.
/// - Break disables Fowl Play (lethal damage kills Shadow Shaman).
/// - Execute bypass: Axe Culling Blade below threshold kills through Fowl Play without triggering CD.
#[test]
fn shadow_shaman_fowl_play_save_dr_dispel_disjoint_break_and_culling_blade() {
    let (mut s, [ss, ss_cull, axe, wk, lion]) = arena_passive([
        me().level(6),
        Seat::rad(Hero::SHADOW_SHAMAN).east(900).level(6),
        Seat::dire(Hero::AXE)
            .east(1050)
            .level(6)
            .skills(&[(Ab::CULLING_BLADE, 1)]),
        Seat::dire(Hero::WRAITH_KING)
            .east(500)
            .skills(&[(Ab::WRAITHFIRE_BLAST, 1)]),
        Seat::dire(Hero::LION)
            .east(300)
            .skills(&[(Ab::EARTH_SPIKE, 4)]),
    ]);

    // 1. Enemy stun (Lion Earth Spike, no DoT) + in-flight Wraithfire Blast -> lethal damage triggers Fowl Play:
    // Strong Dispel clears enemy stun, disjoints Wraithfire Blast, grants 1.0s 100% DR + 3.0s hex + 120s CD!
    s.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, ss)
        .until_damage_on(ss);
    s.observe(ss).stunned.assert_true();
    s.hero(wk)
        .cast_on(Ab::WRAITHFIRE_BLAST, ss)
        .until_launched();
    s.hero(ss).damage(1000, Dk::Pure);
    s.wait_effect(ss, Ef::FOWL_PLAY_CHICKEN);
    s.advance(150.ms()); // past 0.1s Fowl Play transformation invulnerability
    s.observe(ss).alive.assert_true();
    s.observe(ss).hexed.assert_true();
    s.observe(ss).stunned.assert_false(); // Strong dispel cleared enemy Earth Spike stun!
    s.observe(ss)
        .ability(Ab::FOWL_PLAY)
        .cooldown
        .assert_in(Interval::data("Fowl Play 120s CD", 118.0.s()..=120.0.s()));

    // During 1.0s of 100% DR, follow-up damage deals 0 and disjointed Wraithfire Blast never lands!
    let m_dr = s.checkpoint();
    s.advance(300.ms());
    s.hero(ss).damage(200, Dk::Pure);
    s.advance(300.ms());
    s.observe_damage_since(m_dr, ss).assert_eq(0);
    s.observe(ss)
        .has_effect(Ef::WRAITHFIRE_BLAST_DOT)
        .assert_false();

    // 3.0s chicken hex expires cleanly by +3.0s.
    s.advance(2.7.s());
    s.observe(ss).hexed.assert_false();

    // 2. Break prevents Fowl Play from saving Shadow Shaman!
    s.hero(ss).refresh_hero(true, true);
    s.advance(100.ms());
    s.break_passives(ss, 5.0.s());
    s.hero(ss).damage(1000, Dk::Pure);
    s.advance(150.ms());
    s.observe(ss).alive.assert_false();

    // 3. Axe Culling Blade (275 threshold at R1) kills a fresh ready-Fowl-Play Shadow Shaman without triggering CD!
    s.hero(ss_cull).set_pools(20, 100); // ~164 HP < 275 threshold
    s.advance(100.ms());
    s.hero(axe).cast_on(Ab::CULLING_BLADE, ss_cull).until_cast();
    s.advance(150.ms());
    s.observe(ss_cull).alive.assert_false();
    s.observe(ss_cull)
        .ability(Ab::FOWL_PLAY)
        .cooldown
        .assert_eq(0.s());
}

/// Fowl Play chicken move speed scaling (`5% + 1% * hero_level`):
/// - Live Dota 7029: L1 Shadow Shaman gets `+6%` (`285 * 1.06 = 302.1` MS); L18 gets `+23%` (`350.55`).
#[test]
fn shadow_shaman_fowl_play_chicken_speed_scales_with_level() {
    let (mut s, [ss, _foe]) = duel(me().level(1), lina_at(600));

    // L1: 285 * 1.06 = 302.1 MS.
    s.hero(ss).damage(1000, Dk::Pure);
    s.wait_effect(ss, Ef::FOWL_PLAY_CHICKEN);
    s.advance(150.ms());
    s.observe(ss).move_speed.assert_in(Interval::data(
        "L1 Fowl Play chicken MS (285 * 1.06 = 302.1)",
        Fixed::from_ratio(301, 1)..=Fixed::from_ratio(304, 1),
    ));
    s.advance(3.2.s());

    // L18: max_hp = 1380 -> drop to 10% HP (~138) then lethal 1000 Pure -> 285 * 1.23 = 350.55 MS.
    s.hero(ss).level(18).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(ss).set_pools(10, 100);
    s.advance(100.ms());
    s.hero(ss).damage(1000, Dk::Pure);
    s.wait_effect(ss, Ef::FOWL_PLAY_CHICKEN);
    s.advance(150.ms());
    s.observe(ss).move_speed.assert_in(Interval::data(
        "L18 Fowl Play chicken MS (285 * 1.23 = 350.55)",
        Fixed::from_ratio(349, 1)..=Fixed::from_ratio(352, 1),
    ));
}

// =============================================================================
// 6. Shard (Urnaconda) & R (Mass Serpent Ward)
// =============================================================================

/// Shard Urnaconda (`shadow_shaman_urnaconda`):
/// - Granted by Shard (`50s` CD, `125` mana, `900` range, `300u` impact radius — NOT widened by Gleipnir).
/// - Impact deals `275` magical AoE damage (`275 * 0.715 = 196.6` on L1 Lina) and spawns a 4x Mega
///   Serpent Ward (`480` Piercing physical damage at R3 -> `480 * 0.5 / 1.21 = 198.3` per hit vs Hero).
#[test]
fn shadow_shaman_shard_urnaconda_impact_mega_ward_and_aoe_boundary() {
    let (mut s, [ss, foe]) = duel(
        me().level(18).skills(&[(Ab::MASS_SERPENT_WARD, 3)]),
        lina_at(500).items(["item_heart", "item_heart"]),
    );
    s.observe(ss).ability(Ab::URNACONDA).level.assert_eq(0);
    s.hero(ss).shard();
    s.observe(ss).ability(Ab::URNACONDA).level.assert_eq(1);

    // 1. Direct Urnaconda hit at east(500): 50s CD, 275 magical impact (~197) + Mega Ward hit (~199)!
    let m_hit = s.checkpoint();
    s.hero(ss)
        .cast_on(Ab::URNACONDA, arena_east(500))
        .until_damage_on(foe);
    s.observe(ss)
        .ability(Ab::URNACONDA)
        .cooldown
        .assert_in(Interval::data("Urnaconda 50s CD", 48.5.s()..=50.0.s()));
    s.observe_damage_since(m_hit, foe)
        .by_ability(Ab::URNACONDA)
        .assert_in(Interval::data(
            "Urnaconda 275 magical impact (~197)",
            192..=202,
        ));

    // Wait for spawned Mega Serpent Ward to land 1 Piercing attack (480 * 0.5 / 1.21 = ~198 -> total ~396)!
    s.advance(1.5.s());
    s.observe_damage_since(m_hit, foe).assert_in(Interval::data(
        "Urnaconda impact (~197) + 1 Mega Serpent Ward hit (~199) = ~396",
        385..=410,
    ));

    // 2. Negative AoE boundary: Urnaconda impact_radius (300u) is NOT affected by Gleipnir (+60 AoE)!
    s.hero(foe).at(arena_east(1200));
    s.advance(16.0.s()); // wait for Mega Ward (15s) to despawn
    s.hero(foe).at(arena_east(500)).refresh_hero(true, true);
    s.hero(ss).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    s.hero(ss)
        .cast_on(Ab::URNACONDA, arena_east(160))
        .until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_gl, foe)
        .by_ability(Ab::URNACONDA)
        .assert_eq(0);
}

/// Mass Serpent Ward (`shadow_shaman_mass_serpent_ward`):
/// - Ranks 1..3: mana 200 / 350 / 550, CD 110s, Piercing physical attacks (50% vs Hero armor)
///   pierce BKB (`50 / 85 / 120` base damage -> `21 / 35 / 50` per hit on L1 Lina).
/// - L15R (`special_bonus_unique_shadow_shaman_8`, `+160` attack range: `650 -> 810u`).
/// - L25L (`special_bonus_unique_shadow_shaman_4`, `+1` split-shot target).
#[test]
fn shadow_shaman_mass_serpent_ward_ranks_bkb_and_l15r_l25l_talents() {
    let (mut s, [ss, foe1, foe2]) = arena_passive([
        me().east(-300).level(25),
        lina_at(-150).items(["item_heart", "item_heart", "item_black_king_bar"]),
        Seat::dire(Hero::LINA)
            .east(900)
            .items(["item_heart", "item_heart"]),
    ]);
    // L25 SS INT = 23 + 24*3.3 = 102.2 (floor 102 -> max_mana 75 + 1224 = 1299).
    let max_mana = 1299;

    // Rank 1 mana (200), CD (110s), and BKB-piercing Piercing attacks (10 * 21 = ~210 first volley)!
    s.hero(ss)
        .learn(Ab::MASS_SERPENT_WARD, 1)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe1).use_item("item_black_king_bar").until_cast();
    let m_r1 = s.checkpoint();
    s.hero(ss)
        .cast_on(Ab::MASS_SERPENT_WARD, arena_east(-300))
        .until_cast();
    s.observe(ss).mana.assert_in(Interval::data(
        "Mass Serpent Ward R1 mana 200",
        (max_mana - 200)..=(max_mana - 196),
    ));
    s.observe(ss)
        .ability(Ab::MASS_SERPENT_WARD)
        .cooldown
        .assert_in(Interval::data(
            "Mass Serpent Ward 110s CD",
            109.5.s()..=110.0.s(),
        ));
    s.advance(1.5.s());
    s.observe_damage_since(m_r1, foe1).assert_in(Interval::data(
        "10 R1 Serpent Wards pierce BKB (~210 first volley, Piercing 50% vs Hero)",
        190..=230,
    ));

    // Move foe2 out first so foe1 can stand cleanly at east(950) without overlapping foe2 at east(900)!
    s.hero(foe2).at(arena_east(1450)).refresh_hero(true, true); // 700u from east(750) -> needs L15R!
    s.hero(foe1).at(arena_east(900)).refresh_hero(true, true);
    s.hero(ss)
        .at(arena_east(750))
        .learn(Ab::MASS_SERPENT_WARD, 2)
        .talent("special_bonus_unique_shadow_shaman_8")
        .talent("special_bonus_unique_shadow_shaman_4")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m_r3 = s.checkpoint();
    s.hero(ss)
        .cast_on(Ab::MASS_SERPENT_WARD, arena_east(750))
        .until_cast();
    s.observe(ss).mana.assert_in(Interval::data(
        "Mass Serpent Ward R3 mana 550",
        (max_mana - 550)..=(max_mana - 545),
    ));
    s.advance(1.5.s());
    // 10 R3 wards (120 * 0.5 / 1.21 = 49.6 -> ~50 each) hit foe1 (~500) and split-shot foe2 (~350)!
    s.observe_damage_since(m_r3, foe1).assert_in(Interval::data(
        "10 R3 Serpent Wards volley on primary foe1 (~500)",
        460..=540,
    ));
    s.observe_damage_since(m_r3, foe2).assert_in(Interval::data(
        "R3 + L15R + L25L split-shot hits distant foe2 at 750u (~300..500)",
        240..=520,
    ));
}

/// Shackles damage starts on the channel's first frame: live Dota 7029 deals the first R1 tick
/// (`100 / 24 * 0.715 = 3`) on the frame the target is bound and the next 0.1s (3 frames) later, so
/// Lina has taken 3 one frame in and 6 four frames in.
/// The channel's last tick is not asserted: Dota's total jitters between 24 and 25 ticks (72 / 75)
/// with its float clock. Control: the 2.4s channel binds Lina until it ends in both engines.
#[test]
fn shadow_shaman_shackles_first_damage_tick_lands_on_bind() {
    let (mut s, [ss, foe]) = duel(
        me().level(20).skills(&[(Ab::SHACKLES, 1)]),
        lina_at(350).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    let mark = s.checkpoint();
    s.hero(ss)
        .cast_on(Ab::SHACKLES, foe)
        .until_effect(foe, Ef::SHADOW_SHAMAN_SHACKLES);
    s.advance(33.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SHACKLES)
        .assert_eq(3);
    s.advance(100.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::SHACKLES)
        .assert_eq(6);
    s.advance(2.0.s());
    s.observe(foe).stunned.assert_true();
    s.advance(500.ms());
    s.observe(foe).stunned.assert_false();
}

#[test]
fn shadow_shaman_scepter_shackles_can_target_allied_hero() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [shaman, ally, _]) = arena_all([
        Seat::rad(HeroId::SHADOW_SHAMAN)
            .at(ARENA)
            .learn(AbilityId::SHACKLES, 1)
            .item("item_ultimate_scepter"),
        Seat::rad(HeroId::AXE).at(east(250)),
        Seat::dire(HeroId::LINA).at(east(900)),
    ]);
    s.hero(shaman)
        .cast_on(AbilityId::SHACKLES, ally)
        .until_effect(ally, EffectId::SHADOW_SHAMAN_SHACKLES);
    s.observe(ally)
        .has_effect(EffectId::SHADOW_SHAMAN_SHACKLES)
        .assert_true();
}

#[test]
fn shadow_shaman_shackles_status_resistance_shortens_channel_and_damage() {
    // Shackles L4: 4.2s duration, 280 total magic damage. Against Sange & Yasha (20% status
    // resistance), live Dota 7029 shortens the bind & channel to ~3.36s and deals proportionally
    // less damage (~164 vs ~204 control).
    let (mut s, [ss1, ss2, ctrl, sny]) = arena_passive([
        me().level(12).skills(&[(Ab::SHACKLES, 4)]),
        Seat::rad(Hero::SHADOW_SHAMAN)
            .offset(0, -350)
            .level(12)
            .skills(&[(Ab::SHACKLES, 4)]),
        Seat::dire(Hero::AXE).east(300).item("item_heart"),
        Seat::dire(Hero::AXE)
            .offset(300, -350)
            .items(["item_sange_and_yasha", "item_heart"]),
    ]);
    let m = s.checkpoint();
    s.hero(ss1)
        .cast_on(Ab::SHACKLES, ctrl)
        .until_effect(ctrl, Ef::SHADOW_SHAMAN_SHACKLES);
    s.hero(ss2)
        .cast_on(Ab::SHACKLES, sny)
        .until_effect(sny, Ef::SHADOW_SHAMAN_SHACKLES);
    // At 3.6s: control (4.2s) is still stunned; S&Y target (~3.36s) is already free!
    s.advance(3.6.s());
    s.observe(ctrl).stunned.assert_true();
    s.observe(sny).stunned.assert_false();
    s.advance(1.2.s());
    // Control full L4 Shackles: 280 * 0.7275 = ~204.
    s.observe_damage_since(m, ctrl).assert_in(Interval::data(
        "Full L4 Shackles vs 0% SR Axe = ~204",
        195..=215,
    ));
    // Shortened L4 Shackles vs 20% SR S&Y Axe: ~80% of 204 = ~163 (NOT full 204!).
    s.observe_damage_since(m, sny).assert_in(Interval::data(
        "Shortened L4 Shackles vs 20% SR Axe deals ~80% damage (~155..175)",
        145..=180,
    ));
}

#[test]
fn shadow_shaman_fowl_play_triggers_before_aegis_and_scales_with_octarine() {
    let (mut s, [ss, _foe]) = duel(
        me().level(1).items(["item_aegis", "item_octarine_core"]),
        lina_at(600),
    );
    s.set_hp(ss, 200);
    s.hero(ss).damage(500, Dk::Pure);
    s.wait_effect(ss, Ef::FOWL_PLAY_CHICKEN);
    s.advance(200.ms());
    // Fowl Play triggers BEFORE Aegis (Aegis remains in inventory!) and Octarine Core reduces 120s CD to 96s.
    s.observe(ss).alive.assert_true();
    s.observe(ss).hexed.assert_true();
    s.observe(ss).item("item_aegis").has.assert_true();
    s.observe(ss)
        .ability(Ab::FOWL_PLAY)
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR on Fowl Play: 120 * 0.8 = 96s",
            94.0.s()..=96.5.s(),
        ));
}

/// Parity contract (code audit): casting Shard Urnaconda while Mass Serpent Ward is unlearned (level 0)
/// deals impact damage but spawns ZERO Serpent Wards (`shadow_shaman.rs:496` clamps `.max(1) - 1`).
#[test]
fn shard_urnaconda_with_unlearned_mass_serpent_ward_spawns_no_wards() {
    let (mut s, [ss, foe]) = duel(
        me().level(10).shard(),
        lina_at(500).items(["item_heart", "item_heart"]),
    );
    s.observe(ss)
        .ability(Ab::MASS_SERPENT_WARD)
        .level
        .assert_eq(0);
    s.hero(ss)
        .cast_on(Ab::URNACONDA, arena_east(500))
        .until_damage_on(foe);
    let m_after = s.checkpoint();
    s.advance(1.6.s());
    let extra_units = s
        .view_of(ss)
        .units()
        .filter(|u| {
            u.team == dotaoss_proto::Team::Radiant
                && u.id != s.view(ss).id
                && u.hp > 0
                && !dotaoss_core::kind_def(u.kind).structure
                && u.kind != dotaoss_proto::UnitKind::Courier
        })
        .count();
    assert_eq!(
        extra_units, 0,
        "Shard Urnaconda with unlearned Mass Serpent Ward must spawn 0 Serpent Wards (got {extra_units})"
    );
    s.observe_damage_since(m_after, foe).total().assert_eq(0);
}

fn shaman_with_ether_shock() -> Seat {
    Seat::rad(Hero::SHADOW_SHAMAN)
        .level(18)
        .learn(Ab::ETHER_SHOCK, 4)
}

/// "Can hit secondary targets up to 1000 distance away."
#[test]
#[ignore = "pv3 RED: Ether Shock reaches a second hero 1000 away (live 206; dotaoss 0 past 600)"]
fn ether_shock_strikes_a_second_hero_a_thousand_units_away() {
    let (mut s, [shaman, primary, second, third, aside]) = TestServer::arena([
        shaman_with_ether_shock(),
        mark_at((350, 0)),
        mark_at((800, 250)),
        mark_at((1000, -60)),
        mark_at((700, 340)),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(shaman)
        .cast_on(Ab::ETHER_SHOCK, primary)
        .until_cast();
    s.advance(300.ms());
    for (unit, damage) in [(primary, 206), (aside, 0), (second, 206), (third, 206)] {
        s.observe_damage_since(mark, unit).assert_eq(damage);
    }
}

/// The cone opens from a circle 200 units in radius whose middle is 200 units ahead of Shadow
/// Shaman, so that a hero right at his side is left out.
#[test]
#[ignore = "pv3 RED: Ether Shock leaves a hero beside Shadow Shaman alone (live 0; dotaoss 206)"]
fn ether_shock_leaves_a_hero_beside_shadow_shaman_alone() {
    let (mut s, [shaman, primary, inside, beside, beside_ahead]) = TestServer::arena([
        shaman_with_ether_shock(),
        mark_at((350, 0)),
        mark_at((100, 200)),
        mark_at((20, -190)),
        mark_at((110, -240)),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(shaman)
        .cast_on(Ab::ETHER_SHOCK, primary)
        .until_cast();
    s.advance(300.ms());
    for (unit, damage) in [
        (primary, 206),
        (inside, 206),
        (beside, 0),
        (beside_ahead, 0),
    ] {
        s.observe_damage_since(mark, unit).assert_eq(damage);
    }
}

/// At rank one Ether Shock strikes two more than its target: the two nearest to the target, not
/// to Shadow Shaman.
#[test]
#[ignore = "pv3 RED: Ether Shock goes on to the enemies nearest to its target (live; dotaoss nearest to Shadow Shaman)"]
fn ether_shock_takes_the_enemies_nearest_to_its_target_first() {
    let (mut s, [shaman, target, beside, near, near_too, beside_too]) = TestServer::arena([
        Seat::rad(Hero::SHADOW_SHAMAN)
            .level(18)
            .learn(Ab::ETHER_SHOCK, 1),
        mark_at((450, 0)),
        mark_at((200, 100)),
        mark_at((300, -80)),
        mark_at((550, 80)),
        mark_at((100, -100)),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(shaman).cast_on(Ab::ETHER_SHOCK, target).until_cast();
    s.advance(300.ms());
    for (unit, damage) in [
        (target, 81),
        (near, 81),
        (near_too, 81),
        (beside, 0),
        (beside_too, 0),
    ] {
        s.observe_damage(unit).assert_eq(damage);
    }
}
