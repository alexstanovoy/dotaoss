//! Vengeful Spirit base stats (every level 1..=30) and Retribution innate:
//! - Retribution visible at L1 (`ability(Ab::RETRIBUTION).level == 1`),
//! - L21 & L26, where the 2.8 AGI gain adds up to a whole point,
//! - Counts as both melee AND ranged for items (Power Treads +55 melee MS AND Dragon Lance +150 ranged range),
//! - Natural killer receives `Ef::RETRIBUTION_TRACKER` and takes +20% bonus damage (unbreakable by Silver Edge),
//! - Aegis death ALSO marks killer with `Ef::RETRIBUTION_TRACKER` on live 7029.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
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

/// Vengeful Spirit's Retribution marks the enemy hero owner when their Manta illusion lands the
/// killing blow (consistent with kill credit belonging to the illusion owner); live Dota 7029
/// checks only the raw illusion entity and fails to mark the enemy hero owner.
#[test]
fn retribution_marks_owner_when_enemy_manta_illusion_kills_venge() {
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
    // Enemy hero owner is marked with Retribution when their illusion kills Vengeful Spirit.
    s.observe(foe)
        .has_effect(Ef::RETRIBUTION_TRACKER)
        .expect_dota_bug(
            "dota-742a-7029-retribution-skips-illusion-owner",
            "Retribution marks the enemy hero owner on illusion kill (live 7029 skips the illusion owner)",
        )
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Vengeful Spirit Retribution fails to trigger melee attack/phase item mechanics (live 7029: Echo Sabre, Harpoon, Battle Fury cleave, Quelling Blade +8, Skull Basher 25%, Phase Boots +20%, Orb of Corrosion -8% all treat VS as melee; dotaoss checks projectile_speed.is_some() instead of !counts_as_melee)"]
fn vengeful_spirit_retribution_procs_melee_attack_and_phase_items() {
    use dotaoss_proto::Team;
    use dotaoss_testkit::arena_offset;

    // 1. Echo Sabre: triggers double-strike cooldown and applies Echo Sabre slow.
    {
        let (mut s, [vs, foe]) = TestServer::arena([
            Seat::rad(HeroId::VENGEFUL_SPIRIT)
                .level(18)
                .item("item_echo_sabre"),
            Seat::dire(HeroId::AXE)
                .east(260)
                .level(18)
                .item(ItemId::HEART),
        ])
        .facing_each_other()
        .passive()
        .build();
        s.hero(vs).attack(foe).until_hit_on(foe);
        s.hero(vs).stop();
        s.observe(foe).has_effect(Ef::ECHO_SABRE_SLOW).assert_true();
        s.observe(vs)
            .item("item_echo_sabre")
            .cooldown
            .assert_in(Interval::data("Echo Sabre triggered 5s CD", 4.s()..=5.s()));
    }

    // 2. Harpoon passive double-strike + Battle Fury cleave onto secondary target behind Axe.
    {
        let (mut s, [vs, axe1, axe2]) = TestServer::arena([
            Seat::rad(HeroId::VENGEFUL_SPIRIT)
                .level(18)
                .item("item_harpoon")
                .item("item_bfury"),
            Seat::dire(HeroId::AXE)
                .east(200)
                .level(18)
                .item(ItemId::HEART),
            Seat::dire(HeroId::AXE)
                .east(350)
                .level(18)
                .item(ItemId::HEART),
        ])
        .facing_each_other()
        .passive()
        .build();
        let mark = s.checkpoint();
        s.hero(vs).attack(axe1).until_hit_on(axe1);
        s.hero(vs).stop();
        s.observe(axe1)
            .has_effect(Ef::ECHO_SABRE_SLOW)
            .assert_true();
        assert!(
            s.events_for(vs).since(mark).damaged(axe2).total() > 0,
            "Battle Fury must cleave onto secondary target behind primary for Vengeful Spirit"
        );
    }

    // 3. Phase Boots active MS: live 7029 gives +20% melee boost (not +10% ranged).
    {
        let (mut s, [vs, _foe]) = TestServer::arena([
            Seat::rad(HeroId::VENGEFUL_SPIRIT)
                .level(18)
                .item("item_phase_boots"),
            Seat::dire(HeroId::AXE).east(800),
        ])
        .passive()
        .build();
        let base_ms = s.view(vs).move_speed;
        s.hero(vs).use_item("item_phase_boots").until_cast();
        s.advance(100.ms());
        let active_ms = s.view(vs).move_speed;
        // Melee +20% -> ~426 vs ranged +10% -> ~390 on 355 base MS.
        assert!(
            active_ms >= Fixed::from_int(base_ms.to_int() * 115 / 100),
            "Vengeful Spirit Phase Boots active must give +20% melee MS (base={base_ms}, active={active_ms})"
        );
    }

    // 4. Quelling Blade melee +8 bonus vs creep (live 7029: +8 raw, not +4 ranged).
    {
        let (mut s, [vs, _foe]) = TestServer::arena([
            Seat::rad(HeroId::VENGEFUL_SPIRIT).level(18),
            Seat::dire(HeroId::AXE).east(1000),
        ])
        .passive()
        .build();
        let c1 = s.spawn_demo_melee_creep(vs, Team::Dire, arena_east(220));
        let c2 = s.spawn_demo_melee_creep(vs, Team::Dire, arena_offset(220, 120));
        s.advance(100.ms());
        let m0 = s.checkpoint();
        s.hero(vs).attack(c1).until_hit_on(c1);
        s.hero(vs).stop();
        let d0 = s.events_for(vs).since(m0).damaged(c1).by_attack().total();

        s.hero(vs).item("item_quelling_blade");
        s.advance(100.ms());
        let m1 = s.checkpoint();
        s.hero(vs).attack(c2).until_hit_on(c2);
        s.hero(vs).stop();
        let d1 = s.events_for(vs).since(m1).damaged(c2).by_attack().total();
        // Melee +8 on 2-armor creep (~0.89x) adds ~7 dmg; ranged +4 adds only ~3-4 dmg.
        assert!(
            d1 - d0 >= 6,
            "Quelling Blade must grant melee +8 bonus on VS (d0={d0}, d1={d1})"
        );
    }
}

/// Live Dota 7.42a (`build 7029`): Vengeful Spirit receives NO innate melee hero damage block and
/// receives the ranged `25` damage block from Vanguard (matching Lina, NOT melee `50`).
#[test]
#[ignore = "pv3 RED: Vengeful Spirit Vanguard blocks melee 50 instead of ranged 25 (live 7029: VS and Lina both block 25 raw; dotaoss stats/mod.rs:646 passes counts_as_melee=true into inventory_stats)"]
fn vengeful_spirit_vanguard_and_innate_block_use_ranged_defense_rules() {
    let measure_hits = |hero: HeroId, with_vanguard: bool| -> Vec<i32> {
        let mut seat = Seat::rad(hero).level(18).item(ItemId::HEART);
        if with_vanguard {
            seat = seat.item("item_vanguard");
        }
        let (mut s, [def, att]) =
            TestServer::arena([seat, Seat::dire(HeroId::AXE).east(120).level(18)])
                .facing_each_other()
                .passive()
                .build();
        let mut hits = Vec::new();
        for _ in 0..14 {
            let m = s.checkpoint();
            s.hero(att).attack(def).until_hit_on(def);
            s.hero(att).stop();
            hits.push(s.attack_damage_since(att, m, def));
            let max_hp = s.view(def).max_hp;
            s.hero(def).set_vitals(Some(max_hp), None);
            s.advance(100.ms());
        }
        hits
    };

    // 1. Without Vanguard: VS takes uniform unblocked hits (no 16-dmg innate melee hero block dips).
    let bare = measure_hits(HeroId::VENGEFUL_SPIRIT, false);
    let bare_spread = bare.iter().max().unwrap() - bare.iter().min().unwrap();
    assert!(
        bare_spread <= 6,
        "VS must not get innate 16-dmg melee hero block (bare hits={bare:?})"
    );

    // 2. With Vanguard: VS's blocked-vs-unblocked gap matches ranged Lina (~14-16 post-armor = 25 raw),
    //    NOT melee 50 raw (~28-30 post-armor).
    let vs_vg = measure_hits(HeroId::VENGEFUL_SPIRIT, true);
    let vs_gap = vs_vg.iter().max().unwrap() - vs_vg.iter().min().unwrap();
    assert!(
        (10..=20).contains(&vs_gap),
        "VS Vanguard must block ranged 25 raw (~14-16 post-armor), not melee 50 (hits={vs_vg:?}, gap={vs_gap})"
    );
}

/// Parity contract (code audit): Crimson Guard active damage block applies its ranged `-30` penalty to Vengeful
/// Spirit (matching Lina, NOT melee Sven; `hitting.rs:3977` checks `!target.counts_as_melee`).
#[test]
#[ignore = "pv3 RED: R4-028 Vengeful Spirit Crimson Guard active omits ranged penalty because hitting.rs:3977 checks counts_as_melee"]
fn vengeful_spirit_crimson_guard_active_takes_ranged_penalty() {
    let measure = |hero: HeroId| -> i32 {
        let (mut s, [def, att]) = TestServer::arena([
            Seat::rad(hero)
                .level(18)
                .item("item_crimson_guard")
                .item(ItemId::HEART),
            Seat::dire(HeroId::SVEN)
                .east(120)
                .level(18)
                .item("item_relic")
                .item("item_relic"),
        ])
        .facing_each_other()
        .passive()
        .build();
        s.hero(def).use_item("item_crimson_guard").until_cast();
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(att).attack(def).until_hit_on(def);
        s.hero(att).stop();
        // Normalize raw damage before armor via armor factor: compare raw block directly on same armor.
        let dmg = s.attack_damage_since(att, m, def);
        let armor = f64::from(s.view(def).armor.to_f32());
        let mult = 1.0 - (0.06 * armor) / (1.0 + 0.06 * armor.abs());
        (f64::from(dmg) / mult).round() as i32
    };
    let vs_raw = measure(HeroId::VENGEFUL_SPIRIT);
    let lina_raw = measure(HeroId::LINA);
    let sven_raw = measure(HeroId::SVEN);
    assert!(
        (lina_raw - 12..=lina_raw + 12).contains(&vs_raw) && vs_raw >= sven_raw + 18,
        "Vengeful Spirit Crimson Guard active must take ranged -30 block penalty like Lina (vs_raw={vs_raw}, lina_raw={lina_raw}, sven_raw={sven_raw})"
    );
}

/// Live 7029: Mask of Madness active Berserk grants Vengeful Spirit the melee `+12%` move speed
/// bonus (`300 -> 336`), NOT the ranged `+6%` (`318`) (`stats/fold.rs:137` passes `wearer.ranged`).
#[test]
#[ignore = "pv3 RED: R4-029 Vengeful Spirit Mask of Madness active grants ranged +6% MS instead of melee +12% MS (stats/fold.rs:137)"]
fn vengeful_spirit_mask_of_madness_active_grants_melee_12_pct_ms() {
    let (mut s, [vs, _foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(10)
            .item("item_mask_of_madness"),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.observe(vs).move_speed.assert_eq(fx(300));
    s.hero(vs).use_item("item_mask_of_madness").until_cast();
    s.advance(100.ms());
    // Live 7029: 300 * 1.12 = 336.0 (dotaoss gives 318.0 = +6% ranged).
    s.observe(vs).move_speed.assert_in(Interval::data(
        "VS MoM active melee +12% MS (336 vs ranged 318)",
        fx(334)..=fx(338),
    ));
}

/// Live 7029: Orb of Frost (`-6%` melee vs `-13%` ranged) and Orb of Corrosion (`-8%` melee vs
/// `-16%` ranged) slow Vengeful Spirit as a melee defender (`stats/fold.rs:437` checks `wearer.ranged`).
#[test]
#[ignore = "pv3 RED: R4-030 Vengeful Spirit takes ranged Orb of Frost/Corrosion slow instead of melee slow (stats/fold.rs:437)"]
fn vengeful_spirit_orb_of_frost_and_corrosion_slow_at_melee_rate() {
    // 1. Orb of Corrosion: 300 * 0.92 = 276.0 melee (dotaoss gives 300 * 0.84 = 252.0 ranged).
    let (mut s, [vs, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT).level(10),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(10)
            .item("item_orb_of_corrosion"),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.observe(vs).move_speed.assert_eq(fx(300));
    s.hero(foe).attack(vs).until_hit_on(vs);
    s.hero(foe).stop();
    s.advance(100.ms());
    s.observe(vs).move_speed.assert_in(Interval::data(
        "VS Orb of Corrosion melee -8% slow (276 vs ranged 252)",
        fx(274)..=fx(278),
    ));

    // 2. Orb of Frost: 300 * 0.94 = 282.0 melee (dotaoss gives 300 * 0.87 = 261.0 ranged).
    let (mut s2, [vs2, foe2]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT).level(10),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(10)
            .item("item_orb_of_frost"),
    ])
    .facing_each_other()
    .passive()
    .build();
    s2.observe(vs2).move_speed.assert_eq(fx(300));
    s2.hero(foe2).attack(vs2).until_hit_on(vs2);
    s2.hero(foe2).stop();
    s2.advance(100.ms());
    s2.observe(vs2).move_speed.assert_in(Interval::data(
        "VS Orb of Frost melee -6% slow (282 vs ranged 261)",
        fx(280)..=fx(284),
    ));
}

/// Parity contract (code audit): Berserker's Sabatons active grants Vengeful Spirit the melee `+20%` move speed boost
/// (`345 -> 414`), NOT the ranged `+10%` (`stats/fold.rs:669` checks `wearer.ranged`).
#[test]
#[ignore = "pv3 RED: R4-031 Vengeful Spirit Berserker's Sabatons active grants ranged +10% MS instead of melee +20% MS (stats/fold.rs:669)"]
fn vengeful_spirit_berserkers_sabatons_active_grants_melee_20_pct_ms() {
    let (mut s, [vs, _foe]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(10)
            .item("item_berserkers_sabatons"),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    let base = s.view(vs).move_speed;
    s.hero(vs).use_item("item_berserkers_sabatons").until_cast();
    s.advance(100.ms());
    let active = s.view(vs).move_speed;
    // Expected parity: +20% melee (ratio 1.200) vs +10% ranged (ratio 1.100).
    assert!(
        i64::from(active.raw) * 100 >= i64::from(base.raw) * 116,
        "VS Berserker's Sabatons active must grant melee +20% MS (base={base}, active={active})"
    );
}

/// Parity contract (code audit): Phase Boots active raises Vengeful Spirit's turn rate to the melee Phase turn rate
/// (`stats/fold.rs:860` gates the turn-rate boost on `!wearer.ranged`).
#[test]
#[ignore = "pv3 RED: R4-032 Vengeful Spirit Phase Boots active omits melee turn-rate boost (stats/fold.rs:860)"]
fn vengeful_spirit_phase_boots_active_grants_melee_turn_rate() {
    let measure_turn_brads = |hero: HeroId| -> u16 {
        let (mut s, [u, _foe]) = TestServer::arena([
            Seat::rad(hero)
                .level(10)
                .facing(arena_east(1500))
                .item("item_phase_boots"),
            Seat::dire(HeroId::AXE).east(1200),
        ])
        .passive()
        .build();
        s.advance(100.ms());
        let start = s.view(u).facing.brads;
        s.hero(u).use_item("item_phase_boots").until_cast();
        s.hero(u).move_to(arena_east(-800));
        s.advance(67.ms());
        let after = s.view(u).facing.brads;
        let diff = after.wrapping_sub(start);
        diff.min(diff.wrapping_neg())
    };
    let vs_turn = measure_turn_brads(HeroId::VENGEFUL_SPIRIT);
    let sven_turn = measure_turn_brads(HeroId::SVEN);
    // With melee Phase Boots turn rate (1.0 rad/s = 10430 brads/0.1s), VS turns as fast as Sven
    // (rather than her base 0.6 rad/s).
    assert!(
        vs_turn + 500 >= sven_turn,
        "VS under Phase Boots must match melee turn rate (vs_turn={vs_turn}, sven_turn={sven_turn})"
    );
}

/// Unit contract: `ItemDef::carried_for_forms(melee=true, ranged=true)` must pick ranged damage block
/// (`32`) for Vanguard / Crimson Guard on Vengeful Spirit (`core/src/item.rs:1599`).
#[test]
#[ignore = "pv3 RED: R4-033 ItemDef::carried_for_forms picks melee 64 block instead of ranged 32 block on Vanguard for Vengeful Spirit (core/src/item.rs:1599)"]
fn vengeful_spirit_vanguard_carried_for_forms_uses_ranged_block() {
    let vg = dotaoss_core::item_def(dotaoss_testkit::item("item_vanguard")).expect("vanguard def");
    let ranged = vg.carried_at(true, 1).damage_block;
    let both = vg.carried_for_forms(true, true, 1).damage_block;
    assert_eq!(
        both, ranged,
        "Vanguard carried_for_forms(melee=true, ranged=true) must use ranged block ({ranged:?}), got {both:?}"
    );
}
