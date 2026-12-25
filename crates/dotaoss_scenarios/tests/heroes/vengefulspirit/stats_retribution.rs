//! Vengeful Spirit base stats (every level 1..=30) and Retribution innate:
//! - Retribution visible at L1 (`ability(Ab::RETRIBUTION).level == 1`),
//! - L21 & L26, where the 2.8 AGI gain adds up to a whole point,
//! - Counts as both melee AND ranged for items (Power Treads +55 melee MS AND Dragon Lance +150 ranged range),
//! - Natural killer receives `Ef::RETRIBUTION_TRACKER` and takes +20% bonus damage (unbreakable by Silver Edge),
//! - Aegis death ALSO marks killer with `Ef::RETRIBUTION_TRACKER` on live 7029.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn vengefulspirit_base_stats_every_level_1_to_30() {
    let (mut s, [vs, _]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Base L1: STR 21 (+2.6), AGI 23 (+2.8), INT 19 (+1.5), MS 300, armor 0 + agi/6,
    // base damage 28..34 (avg 31) + AGI. Retribution innate visible at level 1.
    s.observe(vs).move_speed.assert_eq(fx(300));
    s.observe(vs).ability(Ab::RETRIBUTION).level.assert_eq(1);

    let mut agi_f32: f32 = 23.0;
    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(vs).level(lvl);
            s.advance(100.ms());
            agi_f32 += 2.8_f32;
        }
        let d = i32::from(lvl - 1);
        let str_i = 21 + (26 * d) / 10;
        let int_i = 19 + (15 * d) / 10;
        let agi_exact = 23 + (28 * d) / 10;
        let agi_live = agi_f32.floor() as i32;
        let exp_hp = 200 + str_i * 20;
        let exp_mana = 75 + int_i * 12;
        let arm_raw = (((f64::from(agi_f32) / 6.0) * 65536.0).round()) as i32;
        s.observe(vs).max_hp.assert_eq(exp_hp);
        s.observe(vs).max_mana.assert_eq(exp_mana);
        s.observe(vs).attack_damage.assert_in(Interval::data(
            "Vengeful Spirit avg dmg 31 + AGI (f32 vs decimal floor at L6/11/16)",
            (31 + agi_live)..=(31 + agi_exact),
        ));
        s.observe(vs).armor.assert_in(Interval::data(
            "Vengeful Spirit armor agi/6 (±0.002)",
            Fixed { raw: arm_raw - 130 }..=Fixed { raw: arm_raw + 130 },
        ));
    }
}

#[test]
fn vengefulspirit_agi_gain_l21_and_l26_attack_damage() {
    let (mut s, [vs, _]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .build();

    // Control at L20: AGI = 23 + 19*2.8 = 76.2 -> 76 -> avg damage 107 in both engines.
    s.hero(vs).level(20);
    s.advance(100.ms());
    s.observe(vs)
        .attack_damage
        .assert_in(Interval::data("L20 VS control avg damage 107", 107..=107));

    // At L21: AGI = 79.0 -> avg damage 110 on live 7029.
    s.hero(vs).level(21);
    s.advance(100.ms());
    s.observe(vs)
        .attack_damage
        .assert_in(Interval::data("L21 VS exact avg damage 110", 110..=110));

    // At L26: AGI = 93.0 -> avg damage 124 on live 7029.
    s.hero(vs).level(26);
    s.advance(100.ms());
    s.observe(vs)
        .attack_damage
        .assert_in(Interval::data("L26 VS exact avg damage 124", 124..=124));
}

#[test]
fn retribution_melee_and_ranged_items_killer_bonus_and_unbreakable() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(1)
            .learn(Ab::MAGIC_MISSILE, 4)
            .item("item_power_treads")
            .item("item_dragon_lance")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(520)
            .level(15)
            .items([ItemId::HEART; 2])
            .item(ItemId::DAGON_5)
            .passive(),
    ])
    .facing_each_other()
    .build();

    // 1. Retribution counts as MELEE (+55 MS Power Treads: 300 -> 355) AND RANGED (+150 range Dragon Lance:
    //    400 + 150 = 550u, so rooted VS hits Pudge at 520u!).
    s.observe(vs).move_speed.assert_eq(fx(355));
    s.hero(vs).root_self(2.s());
    let m_atk = s.checkpoint();
    s.hero(vs).attack(foe).until_hit_on(foe);
    s.hero(vs).stop();
    s.observe_damage_since(m_atk, foe)
        .total()
        .assert_in(Interval::data(
            "Dragon Lance +150 ranged attack reaches 520u while rooted",
            30..=80,
        ));
    s.wait_status_end(vs, dotaoss_proto::StatusFlags::ROOTED);

    // 2. Baseline unmarked R4 Magic Missile vs L15 Pudge (+Dagon 5 -> ~31.15% MR -> ~234).
    let m_base = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_base, foe)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Unmarked R4 Magic Missile vs Pudge (~234)",
            225..=244,
        ));
    s.dispel(foe, true, false);

    // 3. Real death (natural Dagon 5 kill on 10-HP L1 VS): marks Pudge with RETRIBUTION_TRACKER!
    s.hero(vs).set_vitals(Some(10), None);
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON_5, vs)
        .until_cast();
    s.advance(200.ms());
    s.observe(vs).alive.assert_false();
    s.observe(foe)
        .has_effect(Ef::RETRIBUTION_TRACKER)
        .assert_true();

    // Wait for L1 VS natural respawn (~12s).
    s.advance(16.0.s());
    s.observe(vs).alive.assert_true();
    s.hero(vs).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).hold();

    // 4. Marked Pudge takes +20% bonus Magic Missile damage (340 * 1.20 * 0.6885 = ~281 vs ~234)!
    let m_ret = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_ret, foe)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Retribution +20% R4 Magic Missile vs marked killer (~281)",
            270..=292,
        ));
    s.dispel(foe, true, false);

    // 5. Silver Edge Break does NOT suppress Retribution +20% killer bonus (matches both engines)!
    s.apply_silver_edge_break(vs);
    s.observe(vs).broken.assert_true();
    s.hero(vs).refresh_hero(true, true);
    let m_brk = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, foe).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_brk, foe)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_in(Interval::data(
            "Broken VS keeps Retribution +20% bonus (~281)",
            270..=292,
        ));
}

#[test]
fn retribution_marks_killer_even_on_aegis_death() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(1)
            .item("item_aegis")
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .item(ItemId::DAGON_5)
            .passive(),
    ])
    .build();

    // A death the Aegis undoes marks the killer all the same.
    s.hero(vs).set_vitals(Some(10), None);
    s.hero(foe).use_item_on(ItemId::DAGON_5, vs).until_cast();
    s.advance(6.0.s());
    s.observe(vs).alive.assert_true();
    s.observe(foe)
        .has_effect(Ef::RETRIBUTION_TRACKER)
        .assert_true();

    // Control: real death (without Aegis) marks killer.
    s.hero(vs).set_vitals(Some(10), None);
    s.hero(foe)
        .refresh_hero(true, true)
        .use_item_on(ItemId::DAGON_5, vs)
        .until_cast();
    s.advance(200.ms());
    s.observe(vs).alive.assert_false();
    s.observe(foe)
        .has_effect(Ef::RETRIBUTION_TRACKER)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Vengeful Spirit Retribution pulls Harpoon at ranged 35% distance instead of melee 50%: VS landing east of ARENA_WEST live 286u (dist 0.0), dotaoss 192u (x=13440)"]
fn retribution_harpoon_pulls_both_heroes_as_melee() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(10)
            .item("item_harpoon")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(650)
            .level(15)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .facing_each_other()
    .build();

    s.hero(vs).use_item_on("item_harpoon", foe).until_cast();
    s.advance(1.2.s());
    // Control: Harpoon went on its 19s cooldown and pulled Pudge west from east(650).
    s.observe(vs)
        .item("item_harpoon")
        .cooldown
        .assert_in(Interval::data("Control: Harpoon 19s CD", 17.s()..=19.s()));
    s.observe(foe).pos.assert_within(
        arena_east(456),
        Interval::data("Control: Pudge pulled west toward VS", fx(0)..=fx(30)),
    );
    // Melee Harpoon pulls VS forward ~286u east to meet Pudge (ranged pulls only ~192u).
    s.observe(vs).pos.assert_within(
        arena_east(286),
        Interval::data(
            "VS pulled forward as melee by Harpoon (~286u east)",
            fx(0)..=fx(30),
        ),
    );
}

#[test]
fn retribution_manta_style_uses_melee_cooldown() {
    let (mut s, [vs, _foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(10)
            .item(ItemId::MANTA)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(800).passive(),
    ])
    .build();

    s.hero(vs).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    // Control: Manta Style spawned illusions.
    let ill = s.illusion(vs, 0);
    s.observe(ill).alive.assert_true();
    // Melee cooldown is 34s (not ranged 45s).
    s.observe(vs)
        .item(ItemId::MANTA)
        .cooldown
        .assert_in(Interval::data(
            "Melee Manta Style 34s CD",
            33.4.s()..=34.0.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: Vengeful Spirit Retribution Manta illusion deals ranged 25% damage instead of melee 33%: attack damage on L1 Lina live 36..37, dotaoss 28"]
fn retribution_manta_illusion_deals_melee_33_percent_damage() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(20)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(250)
            .level(1)
            .items([ItemId::HEART; 2])
            .passive(),
    ])
    .facing_each_other()
    .build();

    // L20 VS + Manta (+26 AGI): avg dmg 133; L1 Lina 3.5 armor (0.82645 mult).
    // Control: VS herself hits L1 Lina for ~110.
    let m_ctrl = s.checkpoint();
    s.hero(vs).attack(foe).until_hit_on(foe);
    s.hero(vs).stop();
    s.observe_damage_since(m_ctrl, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Control: L20 VS + Manta hit on L1 Lina",
            104..=118,
        ));

    s.hero(vs).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(vs, 0);
    let ill1 = s.illusion(vs, 1);
    s.hero(vs).destroy(ill1).hold();
    s.unit(ill0).hold();
    s.advance(100.ms());

    // Melee Manta illusion deals 33% (~36..38), not ranged 25% (~27..29).
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).stop();
    s.observe_damage_since(m_ill, foe)
        .by_attack()
        .assert_in(Interval::data(
            "VS Manta illusion melee 33% damage on L1 Lina (~36..40)",
            34..=42,
        ));
}

#[test]
#[ignore = "pv3 RED: Silver Edge Break disables Vengeful Spirit Retribution melee-item counting on Power Treads: move speed while Broken live 355, dotaoss 345"]
fn retribution_melee_item_counting_survives_silver_edge_break() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(10)
            .item("item_power_treads")
            .passive(),
        Seat::dire(HeroId::PUDGE).east(400).passive(),
    ])
    .build();

    // Control: before Break, Power Treads grants melee +55 MS (300 -> 355).
    s.observe(vs).move_speed.assert_eq(fx(355));

    s.apply_silver_edge_break(vs);
    s.observe(vs).broken.assert_true();
    let _ = foe;
    // Break does not disable Retribution's melee-item counting: MS remains 355 (not ranged 345).
    s.observe(vs).move_speed.assert_eq(fx(355));
}

#[test]
#[ignore = "pv3 RED: Vengeful Spirit Retribution marks the enemy hero owner when an enemy Manta illusion lands the killing blow: modifier_vengefulspirit_retribution_tracker live false, dotaoss true"]
fn retribution_does_not_mark_owner_when_enemy_manta_illusion_kills_venge() {
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT).level(1).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .level(15)
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
    ])
    .facing_each_other()
    .build();

    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(foe, 0);
    let ill1 = s.illusion(foe, 1);
    s.hero(foe).destroy(ill1).hold();
    s.unit(ill0).hold();
    s.advance(100.ms());

    s.hero(vs).set_vitals(Some(1), None);
    s.unit(ill0).attack(vs).until_hit_on(vs);
    s.advance(200.ms());
    // Control: the enemy Manta illusion killed Vengeful Spirit.
    s.observe(vs).alive.assert_false();
    // Enemy hero owner is NOT marked with Retribution when their illusion deals the killing blow.
    s.observe(foe)
        .has_effect(Ef::RETRIBUTION_TRACKER)
        .assert_false();
}
