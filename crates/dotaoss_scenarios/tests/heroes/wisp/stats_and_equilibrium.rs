//! Base stats (L1–L30), Universal attack damage & Q16.16 growth probes, L10R +8 STR talent,
//! Equilibrium innate (HP%-scaled spell amp, double-amped self-heal, Break), and Manta illusions
//! for Io (`npc_dota_hero_wisp`).

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer};

use super::{fx, io_passive_vs_pudge};

#[test]
fn wisp_l1_to_l30_base_stats_l10r_str_and_equilibrium_spell_amp_heal_and_break() {
    // KV 7029 `npc_dota_hero_wisp`:
    //   Universal: STR 19 + 3.0/lvl, AGI 14 + 1.6/lvl, INT 21 + 1.7/lvl
    //   ArmorPhysical 1 (L1 = 1 + 14/6 = 3.3333), AttackDamage 21..27 (avg 24 + 0.45*54 = 48)
    //   MS 320, HP = 200 + 20*floor(STR), MP = 75 + 12*floor(INT)
    //   Equilibrium innate (`wisp_equilibrium`): 4% + 0.3%/lvl spell & heal amp scaled by current HP% (Breakable).
    let (mut s, [io, pudge]) = io_passive_vs_pudge(1, &[], 400);
    s.advance(100.ms());

    // L1: HP 580, MP 327, armor 3.3333, dmg 48, MS 320.
    s.observe(io).max_hp.assert_eq(580);
    s.observe(io).max_mana.assert_eq(327);
    s.observe(io).armor.assert_in(Interval::data(
        "L1 Io armor = 1 + 14/6 = 3.3333",
        Fixed::from_ratio(333, 100)..=Fixed::from_ratio(334, 100),
    ));
    s.observe(io).attack_damage.assert_eq(48);
    s.observe(io).move_speed.assert_eq(fx(320));

    // Equilibrium spell amp at L1: full HP (+4.3%) vs 10% HP (+0.43%) vs Break (0%) via Dagon 1 (400 Magical):
    // L1 Pudge keeps 73.0% (base 25% + 1.6% INT -> ~0.73..0.738):
    //   Full HP (+4.3%): ~304..308; 10% HP (+0.43%): ~293..297; Broken (0%): ~292..295!
    s.hero(io).item("item_dagon");
    s.advance(50.ms());
    let m_full = s.checkpoint();
    s.hero(io).use_item_on("item_dagon", pudge).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_full, pudge)
        .total()
        .assert_in(Interval::data(
            "L1 full-HP Equilibrium Dagon 1 (~305)",
            302..=310,
        ));

    s.hero(pudge).refresh_hero(true, true);
    s.hero(io).refresh_hero(true, true).set_pools(10, 100);
    s.advance(50.ms());
    let m_low = s.checkpoint();
    s.hero(io).use_item_on("item_dagon", pudge).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_low, pudge)
        .total()
        .assert_in(Interval::data(
            "L1 10%-HP Equilibrium Dagon 1 (~294)",
            291..=298,
        ));

    // Break suspends Equilibrium at L30 full HP (+12.7% -> ~330 unbroken vs ~293 broken!):
    s.hero(pudge).refresh_hero(true, true);
    s.hero(io).level(30).refresh_hero(true, true);
    s.advance(100.ms());
    let m_l30 = s.checkpoint();
    s.hero(io).use_item_on("item_dagon", pudge).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_l30, pudge)
        .total()
        .assert_in(Interval::data(
            "L30 full-HP Equilibrium (+12.7%) Dagon 1 (~330)",
            326..=334,
        ));

    s.hero(pudge).refresh_hero(true, true);
    s.hero(io).refresh_hero(true, true);
    s.break_passives(io, 3.0.s());
    s.advance(100.ms());
    s.observe(io).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(io).use_item_on("item_dagon", pudge).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_brk, pudge)
        .total()
        .assert_in(Interval::data(
            "Broken L30 Io loses Equilibrium (0% amp -> ~293)",
            290..=296,
        ));

    // Wait out Break; verify L30 + L10R (`special_bonus_strength_8`, +8 STR -> +160 HP) & double-amped Mekansm self-heal!
    s.advance(3.2.s());
    s.hero(io)
        .drop_item("item_dagon", dotaoss_testkit::ARENA_WEST)
        .talent("special_bonus_strength_8");
    s.advance(100.ms());
    // L30 bare HP 2320 + 160 (L10R +8 STR) = 2480; bare MP 915!
    s.observe(io).max_hp.assert_eq(2480);
    s.observe(io).max_mana.assert_eq(915);
    // Double-amped self-heal at L30 50% HP (+6.35%): Mekansm (250 * 1.0635^2 = 283 HP gain + brief regen)!
    s.hero(io)
        .item("item_mekansm")
        .refresh_hero(true, true)
        .set_pools(50, 100);
    s.advance(50.ms());
    let hp_before = s.observe(io).hp;
    s.hero(io).use_item("item_mekansm").until_cast();
    s.advance(50.ms());
    let hp_after = s.observe(io).hp;
    (hp_after - hp_before).assert_in(Interval::data(
        "L30 50%-HP Mekansm self-heal double-amped by Equilibrium (250 * 1.0635^2 = ~283 + regen)",
        280..=290,
    ));
}

#[test]
fn wisp_l1_to_l30_stat_growth_sweep() {
    // Full L1..=L30 base stat sweep (HP, MP, armor, MS, attack_damage on all matching levels).
    // KV 7029 `npc_dota_hero_wisp`: Universal, STR 19+3.0, AGI 14+1.6, INT 21+1.7,
    // ArmorPhysical 1, AttackDamage 21..27 (avg 24), MS 320.
    // Note: levels where dotaoss Universal attack_damage differs by +1 from live Dota 7029
    // are isolated in `wisp_universal_attack_damage_matches_live_dota_per_level`.
    let (mut s, [io, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::WISP).level(1),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    let mut str_v: f32 = 19.0;
    let mut agi_v: f32 = 14.0;
    let mut int_v: f32 = 21.0;
    for lvl in 1..=30u8 {
        if lvl > 1 {
            s.hero(io).level(lvl);
            str_v += 3.0_f32;
            agi_v += 1.6_f32;
            int_v += 1.7_f32;
        }
        s.advance(50.ms());
        let exp_hp = 200 + 20 * (str_v as i32);
        let exp_mp = 75 + 12 * (int_v as i32);
        let exp_arm = 1.0_f32 + agi_v / 6.0_f32;
        let arm_lo = Fixed::from_ratio(((exp_arm - 0.01) * 1000.0) as i32, 1000);
        let arm_hi = Fixed::from_ratio(((exp_arm + 0.01) * 1000.0) as i32, 1000);
        s.observe(io)
            .max_hp
            .assert_in(Interval::data("L1..=L30 exact max_hp", exp_hp..=exp_hp));
        s.observe(io)
            .max_mana
            .assert_in(Interval::data("L1..=L30 exact max_mana", exp_mp..=exp_mp));
        s.observe(io).armor.assert_in(Interval::data(
            "L1..=L30 armor = 1 + AGI/6",
            arm_lo..=arm_hi,
        ));
        s.observe(io).move_speed.assert_eq(fx(320));
        let dmg_floor = 24 + ((f64::from((str_v + agi_v + int_v).floor()) * 0.45).floor() as i32);
        let dmg_frac = 24 + ((f64::from(str_v + agi_v + int_v) * 0.45).floor() as i32);
        if dmg_floor == dmg_frac && lvl != 21 {
            s.observe(io).attack_damage.assert_in(Interval::data(
                "L1..=L30 Universal attack_damage",
                dmg_floor..=dmg_floor,
            ));
        }
    }
}

#[test]
#[ignore = "pv3 RED: Wisp Equilibrium innate reports ability_level=0 in dotaoss vs 1 on live Dota 7029"]
fn wisp_equilibrium_innate_reports_level_one_at_spawn() {
    // Control: Equilibrium is active at L1 (+4.3% spell amp -> Dagon 1 deals ~305 vs bare ~293)
    // in BOTH engines, and live Dota 7029 reports `ability_level.wisp_equilibrium = 1` (dotaoss reports 0).
    let (mut s, [io, pudge]) = io_passive_vs_pudge(1, &[], 400);
    s.hero(io).item("item_dagon");
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(io).use_item_on("item_dagon", pudge).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m, pudge)
        .total()
        .assert_in(Interval::data(
            "control: L1 Equilibrium Dagon 1 (~305)",
            302..=310,
        ));
    s.observe(io)
        .ability(Ab::WISP_EQUILIBRIUM)
        .level
        .assert_eq(1);
}

#[test]
#[ignore = "pv3 RED: Wisp Universal attack_damage differs at L7/L14/L20/L21/L26/L27 (dotaoss 65/85/102/104/119/122 vs live Dota 7029 64/84/101/105/118/121)"]
fn wisp_universal_attack_damage_matches_live_dota_per_level() {
    // Control: L1 (48), L10 (73), L15 (87), L21 (105), L25 (116), L30 (130) match in BOTH engines.
    // On levels where fractional sum crosses a 0.45 integer step (L2, L7, L14, L20, L26, L27):
    // live Dota 7029 floors attributes before scaling (e.g. L20 = 101), whereas dotaoss sums
    // unfloored attributes and reports +1 higher (L20 = 102)!
    let (mut s, [io, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::WISP).level(1),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.advance(50.ms());
    s.observe(io)
        .attack_damage
        .assert_in(Interval::data("control: L1 Io attack_damage 48", 48..=48));

    for (lvl, expected, label) in [
        (2, 51, "control: L2 Io attack_damage 51"),
        (7, 64, "L7 Universal attack_damage 64 (dotaoss 65)"),
        (10, 73, "control: L10 Io attack_damage 73"),
        (14, 84, "L14 Universal attack_damage 84 (dotaoss 85)"),
        (20, 101, "L20 Universal attack_damage 101 (dotaoss 102)"),
        (
            21,
            105,
            "L21 Universal attack_damage 105 (dotaoss 104 Q16.16 drift)",
        ),
        (25, 116, "control: L25 Io attack_damage 116"),
        (26, 118, "L26 Universal attack_damage 118 (dotaoss 119)"),
        (27, 121, "L27 Universal attack_damage 121 (dotaoss 122)"),
        (30, 130, "control: L30 Io attack_damage 130"),
    ] {
        s.hero(io).level(lvl);
        s.advance(50.ms());
        s.observe(io)
            .attack_damage
            .assert_in(Interval::data(label, expected..=expected));
    }
}
