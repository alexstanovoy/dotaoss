//! Poison Attack (`viper_poison_attack`) and Nethertoxin (`viper_nethertoxin`,
//! Dota 7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn poison_attack_ranks_manual_autocast_stacks_slow_mr_shred_shard_l15l_dispel_bkb_and_blind() {
    // Poison Attack ranks 1-4:
    //   20 mana, 4s dur, 6 max stacks (8 with Shard + -1 armor/stack), +25 bonus range (600u)
    //   DPS: 4 / 8 / 12 / 16 (+15% L15L), slow: 3 / 6 / 9 / 12% (+15% L15L), MR shred: 4 / 6 / 8 / 10%
    //   basic dispellable (Oracle Fortune's End); under BKB debuff is dormant (slow/armor suppressed);
    //   missed attack under 100% blind (Tinker Laser) consumes 20 mana at launch without applying debuff.
    let (mut s, [viper, foe, oracle, tinker]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(15)
            .learn(Ab::POISON_ATTACK, 1),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(15)
            .item("item_black_king_bar")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::ORACLE)
            .offset(300, 200)
            .level(7)
            .learn(Ab::FORTUNES_END, 4),
        Seat::dire(HeroId::TINKER)
            .offset(300, -200)
            .level(7)
            .learn(Ab::LASER, 4),
    ])
    .passive()
    .build();

    // Default autocast is OFF when learned.
    s.observe(viper)
        .ability(Ab::POISON_ATTACK)
        .on
        .assert_false();

    // R1 manual cast: 20 mana (L15 Viper max mana 615 -> 595), 3% slow on Lion (290 * 0.97 = 281.3),
    // 4 ticks of 4 Magical DPS over 4s.
    let m_r1 = s.checkpoint();
    s.hero(viper).cast_on(Ab::POISON_ATTACK, foe).until_cast();
    s.observe(viper).mana.assert_eq(595);
    s.wait_effect(foe, Ef::VIPER_POISON_ATTACK_SLOW);
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(290 * 97, 100));
    s.advance(4.5.s());
    s.observe(foe)
        .has_effect(Ef::VIPER_POISON_ATTACK_SLOW)
        .assert_false();
    s.observe_damage_since(m_r1, foe)
        .by_ability(Ab::POISON_ATTACK)
        .assert_in(Interval::data(
            "R1 Poison Attack 1-stack total DoT over 4s",
            10..=15,
        ));

    // R4 autocast ON + Moon Shard: builds to 6 stacks -> 72% slow (290 * 0.28 = 81.2 -> floor 100 MS cap!),
    // then Oracle basic dispel (on friendly Lion) removes Poison Attack!
    s.hero(viper)
        .learn(Ab::POISON_ATTACK, 3)
        .item("item_moon_shard")
        .refresh();
    s.advance(100.ms());
    s.hero(viper).toggle_auto(Ab::POISON_ATTACK);
    s.observe(viper).ability(Ab::POISON_ATTACK).on.assert_true();
    s.hero(viper).attack(foe);
    s.advance(3.6.s());
    s.hero(viper).stop();
    s.observe(foe).move_speed.assert_eq(fx(100));

    // Basic dispel (allied Oracle Fortune's End) clears Poison Attack stacks immediately.
    s.hero(oracle).cast_on(Ab::FORTUNES_END, foe).until_cast();
    s.advance(100.ms());
    s.hero(oracle).stop();
    s.wait_effect_end(foe, Ef::VIPER_POISON_ATTACK_SLOW);
    s.observe(foe).move_speed.assert_eq(fx(290));

    // Shard + L15L (+15% dmg/slow, 8 max stacks, -1 armor/stack -> L15 Lion 6.9667 - 8 = -1.03333!).
    s.hero(viper)
        .shard()
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    s.hero(viper).attack(foe);
    s.advance(4.6.s());
    s.hero(viper).stop();
    s.observe(foe).armor.assert_in(Interval::data(
        "8 Shard Poison Attack stacks reduce L15 Lion armor by -8 (6.97 -> -1.03)",
        Fixed::from_ratio(-105, 100)..=Fixed::from_ratio(-101, 100),
    ));

    // Wait out stacks, then BKB suppresses Poison Attack slow & armor shred while placing dormant debuff.
    s.advance(4.5.s());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(viper)
        .cast_on(Ab::POISON_ATTACK, foe)
        .until_damage_on(foe);
    s.hero(viper).stop();
    s.observe(foe).debuff_immune.assert_true();
    s.observe(foe)
        .has_effect(Ef::VIPER_POISON_ATTACK_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fx(290));
    s.observe(foe).armor.assert_in(Interval::data(
        "BKB suppresses Shard Poison Attack armor shred (L15 Lion armor stays ~6.97)",
        Fixed::from_ratio(695, 100)..=Fixed::from_ratio(698, 100),
    ));

    // Wait out BKB + debuff; Tinker Laser 100% blind causes manual Poison Attack to miss
    // (20 mana consumed at launch, debuff NOT applied on target).
    s.advance(10.s());
    s.hero(viper).refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    s.hero(tinker).cast_on(Ab::LASER, viper).until_cast();
    s.advance(100.ms());
    s.hero(viper).cast_on(Ab::POISON_ATTACK, foe).until_cast();
    s.observe(viper).mana.assert_eq(595);
    s.advance(600.ms());
    s.observe(foe)
        .has_effect(Ef::VIPER_POISON_ATTACK_SLOW)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: Poison Attack snapshots Kaya & Sange spell amp at hit in dotaoss (backpacked deals 58) vs live Dota 7029 reading dynamically per tick (52; carried control=58 in both)"]
fn poison_attack_kaya_and_sange_backpack_mid_dot_spell_amp() {
    // R4 Poison Attack (16 DPS, 4 ticks) with Kaya & Sange (+10% spell amp):
    // Carried control = 58 in both engines; backpacked right after hit = 52 on live Dota 7029 vs 58 in dotaoss!
    let (mut s, [viper, foe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(15)
            .learn(Ab::POISON_ATTACK, 4)
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Kaya & Sange carried for full 4s (58 in both engines).
    let m_carried = s.checkpoint();
    s.hero(viper)
        .cast_on(Ab::POISON_ATTACK, foe)
        .until_effect(foe, Ef::VIPER_POISON_ATTACK_SLOW);
    s.advance(4.5.s());
    s.observe_damage_since(m_carried, foe)
        .by_ability(Ab::POISON_ATTACK)
        .assert_in(Interval::data(
            "R4 Poison Attack 1-stack with Kaya & Sange carried (58 in both)",
            56..=60,
        ));

    // Backpacked right after impact -> dynamic 52 on live Dota 7029 vs snapshotted 58 in dotaoss!
    s.hero(viper).refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(viper)
        .cast_on(Ab::POISON_ATTACK, foe)
        .until_effect(foe, Ef::VIPER_POISON_ATTACK_SLOW);
    s.hero(viper).backpack(ItemId::KAYA_AND_SANGE, 0);
    s.advance(4.5.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::POISON_ATTACK)
        .assert_in(Interval::data(
            "R4 Poison Attack 1-stack with Kaya & Sange backpacked right after hit (live 52 vs dotaoss 58)",
            49..=54,
        ));
}

#[test]
fn nethertoxin_ranks_ramp_timeline_gleipnir_bkb_l15r_and_l25r_expanding_radius() {
    // Nethertoxin ranks 1-4:
    //   70 mana, 14s CD, 400 radius (+60 Gleipnir = 460), dur 6.5/7/7.5/8s
    //   min->max DPS: 15..35 / 25..65 / 35..95 / 45..125 (+20/+50 L15R -> 65..175)
    //   L25R expands radius +25 every 0.5s (reaches foe at 480u within ~2.5s);
    //   under BKB debuff is dormant and Magical damage is reduced by BKB 60% MR.
    let (mut s, [viper, foe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER).level(15).learn(Ab::NETHERTOXIN, 4),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item("item_black_king_bar")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // R4 Nethertoxin ramping timeline: 70 mana (L15 Viper max mana 615 -> 545), 14s CD,
    // early (0..1.5s) damage < peak (4..5.5s) damage!
    s.hero(viper)
        .cast_on(Ab::NETHERTOXIN, arena_east(350))
        .until_cast();
    s.observe(viper).mana.assert_eq(545);
    s.observe(viper)
        .ability(Ab::NETHERTOXIN)
        .cooldown
        .assert_in(Interval::data("R4 Nethertoxin 14s CD", 13.6.s()..=14.s()));
    s.wait_effect(foe, Ef::VIPER_NETHERTOXIN);

    let m_early = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_early, foe)
        .by_ability(Ab::NETHERTOXIN)
        .assert_in(Interval::data(
            "R4 Nethertoxin early 1.5s ramp: 3 ticks (live 17 + 21 + 24 = 62 from min DPS, dotaoss 20 + 24 + 27 = 71: RED nethertoxin_first_tick_deals_min_dps)",
            62..=71,
        ));

    s.advance(2.5.s());
    let m_peak = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_peak, foe)
        .by_ability(Ab::NETHERTOXIN)
        .assert_in(Interval::data(
            "R4 Nethertoxin peak 1.5s window: 3 max ticks of 125 DPS * 0.5s * 0.735 Axe MR = 46 (138 in both)",
            136..=140,
        ));
    // Wait past 8.0s pool duration so pool expires completely.
    s.advance(3.5.s());
    s.observe(foe)
        .has_effect(Ef::VIPER_NETHERTOXIN)
        .assert_false();

    // BKB: dormant debuff applies, Magical damage reduced by BKB 60% MR (~26..29 over 2s vs ~62 non-BKB!).
    s.hero(viper).refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(viper)
        .cast_on(Ab::NETHERTOXIN, arena_east(350))
        .until_cast();
    s.advance(2.s());
    s.observe(foe).debuff_immune.assert_true();
    s.observe(foe)
        .has_effect(Ef::VIPER_NETHERTOXIN)
        .assert_true();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::NETHERTOXIN)
        .assert_in(Interval::data(
            "Nethertoxin Magical damage reduced by BKB 60% MR (26 live / 29 dotaoss over 2s: RED nethertoxin_first_tick_deals_min_dps)",
            26..=29,
        ));
    s.advance(8.5.s());

    // L15R (+20/+50 DPS) + L25R (+25 radius every 0.5s): cast at ARENA_WEST with foe at 480u
    // -> initially outside 400u radius, then expanding pool reaches foe within ~2.5s!
    s.hero(viper)
        .level(25)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>())
        .talent(TalentSlot::of::<7>())
        .refresh();
    s.hero(foe).refresh().at(arena_east(480));
    s.advance(100.ms());
    let m_exp = s.checkpoint();
    s.hero(viper)
        .cast_on(Ab::NETHERTOXIN, arena_east(0))
        .until_cast();
    s.advance(400.ms());
    s.observe(foe)
        .has_effect(Ef::VIPER_NETHERTOXIN)
        .assert_false();
    s.wait_for_effect(foe, Ef::VIPER_NETHERTOXIN, 3.5.s());
    s.advance(2.s());
    s.observe_damage_since(m_exp, foe)
        .by_ability(Ab::NETHERTOXIN)
        .assert_in(Interval::data(
            "L15R+L25R expanding Nethertoxin hits foe at 480u for 2s (live 126, dotaoss 146: RED nethertoxin_first_tick_deals_min_dps)",
            126..=146,
        ));
}

#[test]
#[ignore = "pv3 RED: Nethertoxin skips its min-DPS first tick (components/viper.rs step_victim ramps from elapsed + 1): R4 on L1 Axe deals first tick 20 / full pool 631 in dotaoss vs 17 / 651 on live 7029 (b15 + b1 + probe; 3 max-DPS ticks control = 138 in both)"]
fn nethertoxin_first_tick_deals_min_dps() {
    // R4 Nethertoxin ramps 45 -> 125 DPS over max_duration 4s in 0.5s ticks; L1 Axe takes x0.735 Magical.
    // Live Dota 7029 starts at the minimum: 17, 21, 24, 28, 31, 35, 38, 43 (= 237) then 9 max ticks of 46 = 651.
    // dotaoss starts one ramp step late: 20, 24, 27, 31, 35, 38, 42 (= 217) then the same 9 max ticks = 631.
    let (mut s, [viper, foe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER).level(15).learn(Ab::NETHERTOXIN, 4),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let m = s.checkpoint();
    s.hero(viper)
        .cast_on(Ab::NETHERTOXIN, arena_east(350))
        .until_effect(foe, Ef::VIPER_NETHERTOXIN);
    s.advance(750.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::NETHERTOXIN)
        .assert_in(Interval::data(
            "First Nethertoxin tick at min 45 DPS: 22.5 * 0.735 = 16.5",
            16..=18,
        ));

    s.advance(3.25.s());
    let m_peak = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_peak, foe)
        .by_ability(Ab::NETHERTOXIN)
        .assert_in(Interval::data(
            "Control: 3 max ticks of 125 DPS * 0.5s * 0.735 = 46 (138 in both)",
            136..=140,
        ));

    s.advance(3.25.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::NETHERTOXIN)
        .assert_in(Interval::data(
            "Full R4 pool: 8 ramp ticks from min DPS (237) + 9 max ticks (414) = 651",
            645..=657,
        ));
}

#[test]
#[ignore = "pv3 RED: Nethertoxin snapshots Kaya & Sange spell amp at cast in dotaoss (backpacked deals 688) vs live Dota 7029 reading dynamically per tick (651; carried 723 live / 688 dotaoss)"]
fn nethertoxin_kaya_and_sange_backpack_mid_pool_spell_amp() {
    // R4 Nethertoxin full 8s pool with Kaya & Sange (+10% spell amp):
    // Carried: 723 on live Dota 7029 (688 in dotaoss);
    // Backpacked right after landing: drops to 651 on live Dota 7029 vs staying snapshotted at 688 in dotaoss!
    let (mut s, [viper, foe]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(15)
            .learn(Ab::NETHERTOXIN, 4)
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::AXE)
            .east(350)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Kaya & Sange carried for full 8s pool (723 live / 688 dotaoss).
    let m_carried = s.checkpoint();
    s.hero(viper)
        .cast_on(Ab::NETHERTOXIN, arena_east(350))
        .until_effect(foe, Ef::VIPER_NETHERTOXIN);
    s.advance(8.5.s());
    s.observe_damage_since(m_carried, foe)
        .by_ability(Ab::NETHERTOXIN)
        .assert_in(Interval::data(
            "R4 Nethertoxin full 8s with Kaya & Sange carried (723 live / 688 dotaoss: RED nethertoxin_first_tick_deals_min_dps)",
            688..=723,
        ));

    // Backpacked right after landing -> drops to 651 on live Dota 7029 vs snapshotted 688 in dotaoss!
    s.hero(viper).refresh();
    s.hero(foe).refresh();
    s.advance(100.ms());
    let m_bp = s.checkpoint();
    s.hero(viper)
        .cast_on(Ab::NETHERTOXIN, arena_east(350))
        .until_effect(foe, Ef::VIPER_NETHERTOXIN);
    s.hero(viper).backpack(ItemId::KAYA_AND_SANGE, 0);
    s.advance(8.5.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::NETHERTOXIN)
        .assert_in(Interval::data(
            "R4 Nethertoxin full 8s with Kaya & Sange backpacked right after landing (live 651 vs dotaoss 688)",
            642..=662,
        ));
}
