//! Base stats (L1–30), L15R +30 dmg talent, and Slow Burn innate scenarios for Lina.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{arena_passive, rad};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{fx, lina_passive_vs_axe};

#[test]
fn lina_base_stats_levels_1_to_30_and_l15r_damage_talent() {
    // Lina 7.42a build 7029 (Intelligence):
    // STR 21 (+2.4), AGI 21 (+2.6), INT 28 (+4.0), base armor 0, base dmg 21..29 (avg 25),
    // base HP 200 (20/STR), base mana 75 (12/INT), MS 290, attack_range 670.
    // L15R TalentSlot::of::<3>(): +30 Attack Damage.
    let (mut s, [lina, _foe]) = lina_passive_vs_axe(1, &[], 500);
    s.observe(lina).move_speed.assert_eq(fx(290));
    s.observe(lina).ability(Ab::FLAME_CLOAK).level.assert_eq(0);

    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(lina).level(lvl);
            s.advance(100.ms());
        }
        let n = i32::from(lvl - 1);
        let sf = (210 + n * 24) / 10;
        let inf = 28 + n * 4;
        let exp_hp = 200 + sf * 20;
        let exp_mana = 75 + inf * 12;
        let exp_avg_dmg = 25 + inf;
        let armor_num = 210 + 26 * n;
        let exp_armor_raw = (i64::from(armor_num) * 65536 / 60) as i32;
        let lo_armor = Fixed {
            raw: exp_armor_raw - 4,
        };
        let hi_armor = Fixed {
            raw: exp_armor_raw + 4,
        };
        s.observe(lina)
            .max_hp
            .assert_in(Interval::data("L1-30 STR max_hp", exp_hp..=exp_hp));
        s.observe(lina)
            .max_mana
            .assert_in(Interval::data("L1-30 INT max_mana", exp_mana..=exp_mana));
        s.observe(lina).attack_damage.assert_in(Interval::data(
            "L1-30 INT avg attack_damage",
            exp_avg_dmg..=exp_avg_dmg,
        ));
        s.observe(lina)
            .armor
            .assert_in(Interval::data("L1-30 AGI armor", lo_armor..=hi_armor));
    }

    // L15R TalentSlot::of::<3>(): +30 Attack Damage (L30 base avg 25 + 144 = 169 -> 199).
    s.hero(lina).talent(TalentSlot::of::<3>());
    s.advance(100.ms());
    s.observe(lina).attack_damage.assert_in(Interval::data(
        "L15R +30 bonus attack damage at L30 (169 -> 199)",
        199..=199,
    ));
}

#[test]
fn lina_slow_burn_innate_level_is_1_at_spawn() {
    let (s, [lina, _foe]) = lina_passive_vs_axe(1, &[], 500);
    // In-test control: L1 Lina spawns with 620 max_hp in both engines.
    s.observe(lina).max_hp.assert_eq(620);
    s.observe(lina).ability(Ab::SLOW_BURN).level.assert_eq(1);
}

#[test]
fn lina_slow_burn_damage_formula_timeline_stacking_dispels_and_break() {
    // Slow Burn innate (unbreakable, undispellable, stacks independently per spell hit):
    // KV: impact_damage_pct=100, burn_damage_pct=64 over 4s (16%/s; L25R: 80% over 5s = 16%/s).
    // R4 Dragon Slave = 245 raw Magical on L1 Axe (Heart+Manta+Silver Edge -> 28 INT -> 28.5% MR -> 0.715):
    // impact = ~175..176, 4 ticks of 245*0.16*0.715 = ~28..29/s -> 4-tick total ~112..116!
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(10)
            .skills(&[(Ab::DRAGON_SLAVE, 4), (Ab::LIGHT_STRIKE_ARRAY, 4)]),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::MANTA)
            .item(ItemId::SILVER_EDGE),
    ])
    .passive()
    .build();

    // 1. Single Dragon Slave R4: check impact (~175..176) + Slow Burn timeline at t=1.5s, 2.5s, 4.6s!
    let m1 = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(350))
        .until_effect(foe, Ef::LINA_SLOW_BURN);
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "R4 Dragon Slave impact (~175..176)",
            174..=178,
        ));

    // Survives Strong Dispel!
    s.hero(foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::LINA_SLOW_BURN).assert_true();

    // Mid-beat reads: t=1.5s (1 tick ~28..29), t=2.5s (2 ticks ~56..58), t=4.6s (expired, 4 ticks ~112..116).
    s.advance(1.4.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SLOW_BURN)
        .assert_in(Interval::data("Slow Burn t=1.5s (1 tick ~28..29)", 27..=30));
    s.advance(1.0.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SLOW_BURN)
        .assert_in(Interval::data(
            "Slow Burn t=2.5s (2 ticks ~56..58)",
            55..=60,
        ));
    s.advance(2.2.s());
    s.observe(foe).has_effect(Ef::LINA_SLOW_BURN).assert_false();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::SLOW_BURN)
        .assert_in(Interval::data(
            "Slow Burn full 4s total (4 ticks ~112..116)",
            110..=118,
        ));

    // 2. Unbreakable under Silver Edge Break!
    s.hero(foe).at(arena_east(120)).hold().set_pools(100, 100);
    s.hero(lina).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(foe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(foe).attack(lina).until_hit_on(lina);
    s.hero(foe).stop();
    s.observe(lina).broken.assert_true();

    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(120))
        .until_effect(foe, Ef::LINA_SLOW_BURN);
    s.observe(foe).has_effect(Ef::LINA_SLOW_BURN).assert_true();
}

#[test]
fn lina_slow_burn_independent_stacking_pipe_barrier_and_l25_talents() {
    // 1. Pipe barrier absorbs initial hit yet STILL applies Slow Burn and grants Fiery Soul!
    // 2. L25L TalentSlot::of::<6>(): attacks against Slow-Burning target deal 150% guaranteed crit!
    // 3. L25R TalentSlot::of::<7>(): extends Slow Burn to 5.0s and 80% total burn!
    // 4. Two distinct spells (Dragon Slave + Light Strike Array) stack Slow Burn independently!
    // Use ranged L1 Lion (no melee innate 16-damage block!) with 2 Hearts + Pipe (0 armor from items).
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA).level(30).skills(&[
            (Ab::DRAGON_SLAVE, 4),
            (Ab::LIGHT_STRIKE_ARRAY, 4),
            (Ab::FIERY_SOUL, 4),
        ]),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_pipe"),
    ])
    .passive()
    .build();

    // Control: plain attack damage at L30 without Slow Burn:
    // L30 Lina INT = 28 + 29*4 = 144 -> base dmg 165..173 (avg 169).
    // L1 Lion armor = base 0 + 15/6 = 2.5 -> mult = 1 - 0.15/1.15 = 0.8696 -> 143..151!
    let m_atk0 = s.checkpoint();
    s.hero(lina).attack(foe).until_hit_on(foe);
    s.hero(lina).stop();
    s.observe_damage_since(m_atk0, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Control: L30 Lina plain attack on L1 Lion (~143..151)",
            140..=154,
        ));

    // Learn BOTH L25L (150% crit on Slow Burn) + L25R (5s / 80% burn) at L30!
    s.hero(lina)
        .talent(TalentSlot::of::<6>())
        .talent(TalentSlot::of::<7>());
    s.advance(100.ms());

    // Activate Pipe barrier on foe, cast Dragon Slave -> still grants Fiery Soul (+2.5% MS = 297.25) & Slow Burn!
    s.hero(foe).use_item("item_pipe").until_cast();
    s.advance(100.ms());
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(350))
        .until_effect(foe, Ef::LINA_SLOW_BURN);
    s.observe(lina).move_speed.assert_in(Interval::data(
        "Fiery Soul 1 stack via Pipe-absorbed Dragon Slave (297.25)",
        fx(297)..=fx(298),
    ));

    // Attack Slow-Burning foe -> guaranteed 150% crit!
    // L30 Lina dmg 165..173 on L1 Lion (18 AGI -> 3.0 armor -> 0.8475): 140..147 -> 150% crit = 210..220!
    let m_crit = s.checkpoint();
    s.hero(lina).attack(foe).until_hit_on(foe);
    s.hero(lina).stop();
    s.observe_damage_since(m_crit, foe)
        .by_attack()
        .assert_in(Interval::data(
            "L25L 150% guaranteed crit on Slow-Burning Lion (210..220)",
            209..=222,
        ));

    // L25R duration 5.0s: still burning at t=4.4s (past bare 4.0s!), expired at t=5.6s!
    s.advance(4.0.s());
    s.observe(foe).has_effect(Ef::LINA_SLOW_BURN).assert_true();
    s.advance(1.5.s());
    s.observe(foe).has_effect(Ef::LINA_SLOW_BURN).assert_false();

    // Independent stacking: Dragon Slave (245) + Light Strike Array (215) -> 460 * 0.80 = 368 raw burn!
    // L1 Lion INT = 20, Pipe +0 INT + 20% MR aura + 10% MR -> wait Pipe aura gives 20% MR + Pipe self 10%!
    // Drop Pipe first so Lion has clean base MR (20 INT -> 27.5% MR -> 0.725 -> 368 * 0.725 = ~267)!
    s.hero(foe).drop_item("item_pipe", arena_east(420));
    s.advance(0.4.s());
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m_stack = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(350))
        .until_cast();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(350))
        .until_cast();
    s.advance(6.2.s());
    s.observe_damage_since(m_stack, foe)
        .by_ability(Ab::SLOW_BURN)
        .assert_in(Interval::data(
            "Independent Slow Burn stacking (DS + LSA, L25R 80%, ~267)",
            258..=278,
        ));
}

#[test]
fn lina_slow_burn_applies_when_lina_dies_before_lsa_detonates() {
    // Probes whether Slow Burn still applies if Lina dies during LSA's 0.5s delay!
    // In dotaoss (`systems/lina.rs:379`), `if !self.alive(by) { continue; }` skips Slow Burn!
    let (mut s, [lina, foe]) = lina_passive_vs_axe(10, &[(Ab::LIGHT_STRIKE_ARRAY, 4)], 300);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // Control: while alive, LSA applies Slow Burn!
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(300))
        .until_cast();
    s.advance(0.7.s());
    s.observe(foe).has_effect(Ef::LINA_SLOW_BURN).assert_true();

    // Clear Slow Burn, cast LSA, kill Lina BEFORE 0.5s detonation!
    s.advance(4.2.s());
    s.observe(foe).has_effect(Ef::LINA_SLOW_BURN).assert_false();
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(300))
        .until_cast();
    s.set_hp(lina, 10);
    s.hit(foe, lina, 500, DamageKind::Pure);
    s.wait_death(lina);
    s.advance(0.7.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_in(Interval::data(
            "LSA still hits after Lina dies (~156)",
            152..=160,
        ));
    s.observe(foe).has_effect(Ef::LINA_SLOW_BURN).assert_true();
}

#[test]
fn lina_slow_burn_with_flame_cloak_single_amped() {
    // Probes how Flame Cloak (+30% spell amp) scales Slow Burn!
    // R4 Dragon Slave (245) on L1 Axe (18 INT -> 27.25% MR -> 0.7275):
    // - Bare Slow Burn 4s total: 245 * 0.64 * 0.7275 = ~114
    // - Single-amped (+30%): 245 * 1.30 * 0.64 * 0.7275 = ~148
    // - Double-amped (+30% twice): ~193
    let (mut s, [lina, foe]) = lina_passive_vs_axe(12, &[(Ab::DRAGON_SLAVE, 4)], 350);
    s.hero(lina).item("item_ultimate_scepter");
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(lina).cast(Ab::FLAME_CLOAK).until_cast();
    let m = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(350))
        .until_cast();
    s.advance(4.8.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Dragon Slave + Flame Cloak +30% (~232)",
            227..=237,
        ));
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SLOW_BURN)
        .assert_in(Interval::data(
            "Slow Burn with Flame Cloak (probe ~148 single-amped)",
            142..=156,
        ));
}

/// Live Dota 7029: Lina's L25L talent (`150%` guaranteed crit on Slow-Burning targets) still
/// crits after the target activates Black King Bar.
#[test]
fn lina_l25l_slow_burn_crit_pierces_bkb() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(25)
            .learn(Ab::DRAGON_SLAVE, 4)
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART])
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // Control: without Slow Burn, L25 Lina (25 + 124 = 149 avg, 145..153) vs L1 Lion (3.0 armor ->
    // 0.8475) deals 123..130; with Slow Burn before BKB she crits 150% for 184..195.
    let m_plain = s.checkpoint();
    s.hero(lina).attack(foe).until_hit_on(foe);
    s.hero(lina).stop();
    s.observe_damage_since(m_plain, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Control: plain L25 Lina hit without Slow Burn (122..131)",
            122..=131,
        ));

    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(350))
        .until_effect(foe, Ef::LINA_SLOW_BURN);
    let m_pre = s.checkpoint();
    s.hero(lina).attack(foe).until_hit_on(foe);
    s.hero(lina).stop();
    s.observe_damage_since(m_pre, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Control: 150% L25L crit before BKB (183..196)",
            183..=196,
        ));

    // Activate BKB on the burning target: L25L STILL crits for 150% (183..196, NOT 123..130).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(foe).debuff_immune.assert_true();
    let m_bkb = s.checkpoint();
    s.hero(lina).attack(foe).until_hit_on(foe);
    s.hero(lina).stop();
    s.observe_damage_since(m_bkb, foe)
        .by_attack()
        .assert_in(Interval::data(
            "L25L 150% crit pierces BKB on Slow-Burning target (183..196)",
            183..=196,
        ));
}

/// Live Dota 7029: Lina's L25L `150%` guaranteed crit against a Slow-Burning target applies to
/// real Lina's attacks, NOT to her Manta illusions (which deal plain 25% damage with or without
/// Slow Burn).
#[test]
fn lina_l25l_slow_burn_crit_does_not_proc_for_manta_illusions() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(25)
            .learn(Ab::DRAGON_SLAVE, 4)
            .talent(TalentSlot::of::<6>())
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // L25 Lina + Manta (+10 INT -> 159 avg, 155..163); ranged Manta illusion deals 25% = 38.75..40.75
    // raw -> vs L1 Lion (3.0 armor -> 0.8475) = 32.8..34.5 plain.
    s.hero(lina).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(lina, 0);
    let ill1 = s.illusion(lina, 1);
    s.hero(lina).destroy(ill1);
    s.unit(ill0).hold();

    // Control 1: Manta illusion hit without Slow Burn deals plain 25% damage (32..=36).
    let m_ctrl = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).stop();
    s.observe_damage_since(m_ctrl, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Control: Manta illusion plain hit without Slow Burn (32..=36)",
            32..=36,
        ));

    // Apply Slow Burn: Manta illusion still deals plain 25% (no 150% crit), while real Lina crits!
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(350))
        .until_effect(foe, Ef::LINA_SLOW_BURN);
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).stop();
    s.observe_damage_since(m_ill, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Manta illusion does not proc L25L crit on Slow-Burning target (32..=36)",
            32..=36,
        ));

    // Control 2: real Lina DOES crit the same Slow-Burning target for 150% (195..=212).
    let m_real = s.checkpoint();
    s.hero(lina).attack(foe).until_hit_on(foe);
    s.hero(lina).stop();
    s.observe_damage_since(m_real, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Control: real Lina procs 150% L25L crit on Slow-Burning target (195..=212)",
            195..=212,
        ));
}

#[test]
#[ignore = "pv3 RED: status resistance cuts Slow Burn short of its last beat"]
fn slow_burn_is_not_shortened_by_status_resistance() {
    let (mut s, [lina, axe]) = arena_passive([
        rad(HeroId::LINA, 18, &[(Ab::DRAGON_SLAVE, 4)]),
        Seat::dire(HeroId::AXE).east(300).level(18).items([
            "item_heart",
            "item_heart",
            "item_sange_and_yasha",
        ]),
    ]);
    let wave = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(300))
        .until_effect(axe, Ef::LINA_SLOW_BURN);
    s.advance(500.ms());
    // Control: the wave itself.
    s.observe_damage_since(wave, axe).assert_eq(170);
    s.advance(3.s());
    s.observe(axe).has_effect(Ef::LINA_SLOW_BURN).assert_true();
    s.advance(1.s());
    s.observe_damage_since(wave, axe)
        .assert_in(Interval::data("170 and four beats of 28", 280..=284));
}
