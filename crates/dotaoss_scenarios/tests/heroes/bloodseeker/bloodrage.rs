//! Section C: Q — Bloodrage (`bloodseeker_bloodrage`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{axe_l1_magic, bs_passive_vs_axe};
use dotaoss_scenarios::helpers::fx;

#[test]
fn bloodrage_rank_sweep_mana_cd_spell_amp_and_kaya_stacking() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 0, CD = 14 / 12 / 10 / 8s, duration = 8.0s, immediate cast.
    // spell_amp = 12 / 16 / 20 / 24% (verify exact Dagon 400 raw amplified damage!).
    for (rank, cd_s, amp_pct) in [(1u8, 14u64, 12), (2, 12, 16), (3, 10, 20), (4, 8, 24)] {
        let (mut s, [bs, axe]) = bs_passive_vs_axe(7, &[(Ab::BLOODRAGE, rank)], 400);
        s.hero(bs).item(ItemId::DAGON).set_vitals(None, Some(250));
        s.hero(axe).item(ItemId::HEART);
        s.advance(100.ms());

        s.hero(bs).cast(Ab::BLOODRAGE).until_cast();
        // Zero mana cost!
        s.observe(bs)
            .mana
            .assert_in(Interval::data("0 mana cost + regen", 250..=251));
        s.observe(bs).has_effect(Ef::BLOODRAGE).assert_true();
        s.observe(bs)
            .ability(Ab::BLOODRAGE)
            .cooldown
            .assert_in(Interval::data(
                "Bloodrage CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        let m = s.checkpoint();
        s.hero(bs).use_item_on(ItemId::DAGON, axe).until_cast();
        s.advance(100.ms());
        // 400 * (100 + amp_pct) / 100 * 0.7275
        let raw_amp = 400 * (100 + amp_pct) / 100;
        s.observe_damage_since(m, axe)
            .by_item(ItemId::DAGON)
            .assert_eq(axe_l1_magic(raw_amp));
    }

    // Additive Spell Amp stacking: R4 Bloodrage (+24%) + Kaya (+6% in 7.42a) = +30% -> 400 * 1.30 = 520 raw!
    let (mut s2, [bs2, axe2]) = bs_passive_vs_axe(7, &[(Ab::BLOODRAGE, 4)], 400);
    s2.hero(bs2).item(ItemId::DAGON).item("item_kaya");
    s2.hero(axe2).item(ItemId::HEART);
    s2.hero(bs2).cast(Ab::BLOODRAGE).until_cast();
    let m2 = s2.checkpoint();
    s2.hero(bs2).use_item_on(ItemId::DAGON, axe2).until_cast();
    s2.advance(100.ms());
    s2.observe_damage_since(m2, axe2)
        .by_item(ItemId::DAGON)
        .assert_eq(axe_l1_magic(520));
}

#[test]
fn bloodrage_attack_speed_and_l10l_talent() {
    // Verify R4 (+130 AS) and L10L TalentSlot::of::<0>() (+30 AS -> +160 AS) via attack output over 4.0s
    // (facing each other so turn-rate never confounds hit count).
    // L10 Bloodseeker (152 AS, BAT 1.7s -> 1.12s/hit -> 3..4 hits in 4.0s -> ~210..310 dmg).
    // With R4 + L10L (+160 AS -> 312 AS -> 0.545s/hit -> 6..8 hits in 4.0s -> ~430..620 dmg).
    let (mut s_base, [bs_b, axe_b]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(10)
            .learn(Ab::BLOODRAGE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .facing_each_other()
    .build();
    let mb = s_base.checkpoint();
    s_base.hero(bs_b).attack(axe_b);
    s_base.advance(4.s());
    s_base.hero(bs_b).stop();
    s_base
        .observe_damage_since(mb, axe_b)
        .assert_in(Interval::data(
            "Base L10 BS 4.0s attack damage (3-4 hits)",
            200..=340,
        ));

    let (mut s_rage, [bs_r, axe_r]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(10)
            .learn(Ab::BLOODRAGE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .facing_each_other()
    .build();
    s_rage.hero(bs_r).talent(TalentSlot::of::<0>());
    s_rage.hero(bs_r).cast(Ab::BLOODRAGE).until_cast();
    let mr = s_rage.checkpoint();
    s_rage.hero(bs_r).attack(axe_r);
    s_rage.advance(4.s());
    s_rage.hero(bs_r).stop();
    s_rage
        .observe_damage_since(mr, axe_r)
        .assert_in(Interval::data(
            "Bloodrage R4+L10L 4.0s attack damage (6-8 hits)",
            420..=640,
        ));
}

#[test]
fn bloodrage_hp_drain_timeline_unamplified_nonlethal_hp_removal_and_l15r() {
    // 1. Timeline (1.2% max HP/s over 8.0s), unamplified by Kaya + Bloodrage's own 24% spell amp,
    //    and HP removal does NOT cancel Blink Dagger!
    //    L15 BS (1420 base HP) + 3x Vitality Booster (+750 HP, 0 extra regen -> 2170 max HP):
    //    hp_regen ~= 6.43/s; 1.2% of 2170 = 26.04/s drain -> net ~ -19.61/s.
    //    Over 2.0s: ~37..42 HP (if spell-amped +30% would be ~54 HP!);
    //    Over 5.0s: ~95..103 HP; after 8.5s: buff expired!
    let (mut s, [bs, _axe]) = bs_passive_vs_axe(15, &[(Ab::BLOODRAGE, 4)], 600);
    s.hero(bs)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_kaya")
        .item("item_blink");
    s.advance(100.ms());
    s.observe(bs).max_hp.assert_eq(2170);

    let hp0 = s.observe(bs).hp;
    s.hero(bs).cast(Ab::BLOODRAGE).until_cast();

    // Checkpoint 1 (t=3.0s): net drop ~59 continuous vs lump-tick phase (±13 HP; +30% amped would be ~82!).
    s.advance(3.s());
    s.observe(bs).has_effect(Ef::BLOODRAGE).assert_true();
    (hp0.clone() - s.observe(bs).hp).assert_in(Interval::data(
        "3.0s unamplified 1.2%/s drain (lump vs continuous)",
        46..=72,
    ));

    // HP Removal does NOT put Blink Dagger on cooldown -> Blink works cleanly!
    s.hero(bs)
        .use_item_on("item_blink", arena_east(300))
        .until_cast();
    s.observe(bs).pos.assert_eq(arena_east(300));
    s.hero(bs).at(ARENA_WEST);

    // Checkpoint 2 (t=6.0s): net drop ~118 continuous vs lump-tick phase (±13 HP; +30% amped would be ~165!).
    s.advance(3.s());
    s.observe(bs).has_effect(Ef::BLOODRAGE).assert_true();
    (hp0.clone() - s.observe(bs).hp).assert_in(Interval::data(
        "6.0s unamplified 1.2%/s drain (lump vs continuous)",
        105..=131,
    ));

    // Checkpoint 3 (t=8.5s > 8.0s): buff expired, total unamplified drain ~150..156 HP (vs ~210 if amped!).
    s.advance(2.5.s());
    s.observe(bs).has_effect(Ef::BLOODRAGE).assert_false();
    (hp0 - s.observe(bs).hp).assert_in(Interval::data(
        "Full 8.0s unamplified drain (+0.5s regen)",
        145..=160,
    ));

    // 2. Non-lethal: at 5 HP, 3s of drain leaves Bloodseeker alive at >= 1 HP!
    s.hero(bs)
        .refresh_hero(true, true)
        .set_vitals(Some(5), None)
        .cast(Ab::BLOODRAGE)
        .until_cast();
    s.advance(3.s());
    s.observe(bs).alive.assert_true();
    s.observe(bs)
        .hp
        .assert_in(Interval::data("Non-lethal Bloodrage >= 1 HP", 1..=10));

    // 3. L15R TalentSlot::of::<3>() (`special_bonus_unique_bloodseeker`, -0.7% -> 0.5%/s drain):
    //    With 3x Vitality Booster (2170 max HP): 0.5% = 10.85/s vs 6.43/s regen -> net ~ -4.42/s.
    //    Over 4.0s loses ~16..22 HP (vs ~78 HP without talent!).
    let (mut s2, [bs2, _axe2]) = bs_passive_vs_axe(15, &[(Ab::BLOODRAGE, 4)], 600);
    s2.hero(bs2)
        .talent(TalentSlot::of::<3>())
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    s2.advance(100.ms());
    s2.observe(bs2).max_hp.assert_eq(2170);
    let hp2 = s2.observe(bs2).hp;
    s2.hero(bs2).cast(Ab::BLOODRAGE).until_cast();
    s2.advance(4.s());
    (hp2 - s2.observe(bs2).hp).assert_in(Interval::data(
        "L15R 0.5%/s drain over 4s on 2170 HP",
        14..=24,
    ));
}

#[test]
fn bloodrage_dispel_no_magic_stick_and_silence_refusal() {
    // 1. No Magic Stick charge on cast (`procs_magic_stick = false`), basic dispellable by enemy Eul's!
    let (mut s, [bs, axe]) = bs_passive_vs_axe(7, &[(Ab::BLOODRAGE, 4)], 300);
    s.hero(axe).item(ItemId::MAGIC_STICK).item(ItemId::CYCLONE);
    s.hero(bs).cast(Ab::BLOODRAGE).until_cast();
    s.advance(100.ms());
    s.observe(bs).has_effect(Ef::BLOODRAGE).assert_true();
    s.observe(axe)
        .item(ItemId::MAGIC_STICK)
        .charges
        .assert_eq(0);

    // Enemy Eul's basic-dispels Bloodrage.
    s.hero(axe).use_item_on(ItemId::CYCLONE, bs).until_cast();
    s.advance(100.ms());
    s.observe(bs).has_effect(Ef::BLOODRAGE).assert_false();

    // 2. Silenced Bloodseeker cannot cast Bloodrage.
    s.wait_for_effect_end(bs, Ef::CYCLONE, 3.5.s());
    s.hero(bs)
        .refresh_hero(true, true)
        .control(bs, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(bs).try_cast(Ab::BLOODRAGE).allow_rejected();
    s.advance(200.ms());
    s.observe(bs).has_effect(Ef::BLOODRAGE).assert_false();
    s.observe(bs)
        .ability(Ab::BLOODRAGE)
        .cooldown
        .assert_eq(Duration::ZERO);
}

#[test]
fn bloodrage_shard_pure_max_hp_damage_no_heal_and_bkb_probe() {
    // 1. Shard (`max_health_dmg_pct = 1.5%`) vs non-Shard control on L1 Sven + 2x Heart + 3x Platemail:
    //    Sven L1 = 23 STR (660 HP) + 2x Heart (+1600 HP) = 2260 max HP; armor = 0 + 21/6 + 30 = 33.5 (~33.2% phys keep).
    //    L10 BS attack damage = 86..92 (~29..31 post-armor physical).
    //    Shard adds 1.5% of 2260 = 33.9 Pure damage (ignores 33.5 armor!) -> total ~63..66 (vs ~29..31 without Shard)!
    //    And 7.42a Bloodrage Shard does NOT heal Bloodseeker on attack.
    let (mut s_ctrl, [bs_c, sven_c]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(10)
            .learn(Ab::BLOODRAGE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s_ctrl.advance(100.ms());
    s_ctrl.observe(sven_c).max_hp.assert_eq(2280);
    s_ctrl.hero(bs_c).cast(Ab::BLOODRAGE).until_cast();
    let mc = s_ctrl.checkpoint();
    s_ctrl.hero(bs_c).attack(sven_c).until_hit_on(sven_c);
    s_ctrl.hero(bs_c).stop();
    s_ctrl.advance(100.ms());
    s_ctrl
        .observe_damage_since(mc, sven_c)
        .assert_in(Interval::data(
            "86..=92 through 33 armor, less a tenth of a second of Sven's 57.7 regeneration",
            23..=31,
        ));

    let (mut s, [bs, sven]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(10)
            .learn(Ab::BLOODRAGE, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(bs).set_vitals(Some(400), None);
    s.advance(100.ms());
    s.observe(sven).max_hp.assert_eq(2280);
    s.hero(bs).cast(Ab::BLOODRAGE).until_cast();
    let m = s.checkpoint();
    s.hero(bs).attack(sven).until_hit_on(sven);
    s.hero(bs).stop();
    s.advance(100.ms());
    // Physical (~30) + Shard Pure (1.5% of 2280 = 34.2 -> 34) = ~62..68 total damage!
    s.observe_damage_since(m, sven).assert_in(Interval::data(
        "the hit of the control and 1.5 % of 2280",
        57..=65,
    ));
    // 7.42a: Bloodrage Shard does NOT heal Bloodseeker on attack.
    s.observe(bs)
        .hp
        .assert_in(Interval::data("No heal from Bloodrage Shard", 385..=406));

    // 2. Does Bloodrage Shard 1.5% Pure damage pierce BKB?
    //    Sven + 2x Heart + 3x Platemail + BKB (+10 STR -> 2480 max HP; 1.5% = 37.2 Pure).
    //    Total if pierces BKB: ~30 phys + 37 Pure = ~67; if blocked by BKB: ~30!
    let (mut s2, [bs2, sven2]) = TestServer::arena([
        Seat::rad(HeroId::BLOODSEEKER)
            .level(10)
            .learn(Ab::BLOODRAGE, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail")
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s2.advance(100.ms());
    s2.observe(sven2).max_hp.assert_eq(2480);
    s2.hero(bs2).cast(Ab::BLOODRAGE).until_cast();
    s2.hero(sven2).use_item("item_black_king_bar").until_cast();
    let m2 = s2.checkpoint();
    s2.hero(bs2).attack(sven2).until_hit_on(sven2);
    s2.hero(bs2).stop();
    s2.advance(100.ms());
    s2.observe_damage_since(m2, sven2).assert_in(Interval::data(
        "the hit of the control and 1.5 % of 2480",
        60..=68,
    ));
    let _ = fx(0);
}

#[test]
#[ignore = "pv3 RED: Bloodrage drains health on every tick, not once in 0.75 s (live: 2170 at 0.5 s; dotaoss: 2160)"]
fn bloodrage_drains_health_once_in_three_quarters_of_a_second() {
    // 1.2 % of 2170 a second: 19.5 health at 0.75 s, 1.5 s and so on.
    let (mut s, [bloodseeker, _]) = bs_passive_vs_axe(15, &[(Ab::BLOODRAGE, 4)], 600);
    s.hero(bloodseeker)
        .item("item_vitality_booster")
        .item("item_vitality_booster")
        .item("item_vitality_booster");
    s.advance(100.ms());
    s.hero(bloodseeker).cast(Ab::BLOODRAGE).until_cast();
    s.advance(500.ms());
    s.observe(bloodseeker).hp.assert_eq(2170);
    // Control: by the first second either has taken a second of it, to a tick.
    s.advance(500.ms());
    s.observe(bloodseeker).hp.assert_in(Interval::data(
        "2170 less 19.5, and up to 6.4 of regeneration",
        2149..=2157,
    ));
}
