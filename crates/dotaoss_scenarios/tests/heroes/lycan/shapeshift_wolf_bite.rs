//! Lycan Shapeshift and Scepter Wolf Bite tests: all ranks, 1.1s transform stun timeline,
//! 550 unslowable MS on Lycan/wolves/dominated/illusions, +225/325/425 HP, 40% crit (160/200/240%),
//! L15L -15s CD + Octarine, L20R +7s duration, undispellable, Aegis/death, Wolf Bite melee transform,
//! 1.1s transform stun + modifier parity, Aether Lens range, Pack Hunter ownership, R0 Shapeshift
//! Wolf Bite, and Scepter backpack persistence (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, ItemSlot, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{WOLF_KEYS, fx};

#[test]
fn lycan_shapeshift_all_ranks_mana_cd_transform_stun_hp_unslowable_speed_and_talents() {
    // Shapeshift: mana 100, CD 105/95/85 (-15s L15L -> 70s, Octarine 20% -> 56s),
    // transform_time = 1.1s (stunned during transform!), duration = 25s (+7s L20R -> 32s),
    // speed = 550 (unslowable!), health_bonus = +225/325/425, undispellable!
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(20)
            .learn(Ab::SUMMON_WOLVES, 1),
        Seat::dire(HeroId::VENOMANCER)
            .east(300)
            .level(7)
            .learn(Ab::VENOMOUS_GALE, 4)
            .item(ItemId::DIFFUSAL_BLADE),
    ])
    .passive()
    .build();

    // L20 Lycan base max HP = 200 + floor(28 + 19*3.4 = 92.6)*20 = 2040.
    s.observe(lycan).max_hp.assert_eq(2040);

    let ranks: [(u64, i32); 3] = [(105, 225), (95, 325), (85, 425)];
    for (cd_s, hp_bonus) in ranks {
        // Summon fresh wolf each rank so it never expires at 50s across the 3 rank windows.
        s.hero(lycan)
            .learn(Ab::SHAPESHIFT, 1)
            .refresh_hero(true, true)
            .cast(Ab::SUMMON_WOLVES)
            .until_cast();
        let w0 = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[0], 0);
        s.unit(w0).hold();

        s.hero(lycan)
            .refresh_hero(true, true)
            .set_vitals(None, Some(300))
            .cast(Ab::SHAPESHIFT)
            .until_cast();
        s.observe(lycan)
            .mana
            .assert_in(Interval::data("Shapeshift 100 mana", 199..=203));
        s.observe(lycan)
            .ability(Ab::SHAPESHIFT)
            .cooldown
            .assert_in(Interval::data(
                "Shapeshift CD",
                (cd_s * 1000 - 400).ms()..=(cd_s * 1000).ms(),
            ));

        // Mid-transform (0.5s < 1.1s): STUNNED, NOT yet transformed!
        s.advance(500.ms());
        s.observe(lycan).stunned.assert_true();
        s.observe(lycan).has_effect(Ef::SHAPESHIFT).assert_false();

        // After 1.1s transform finishes: 550 MS, +hp_bonus, wolf also gets 550 MS!
        s.wait_effect(lycan, Ef::SHAPESHIFT);
        s.observe(lycan).stunned.assert_false();
        s.observe(lycan).max_hp.assert_eq(2040 + hp_bonus);
        s.observe(lycan).move_speed.assert_eq(fx(550));
        s.advance(100.ms());
        s.observe(w0).move_speed.assert_eq(fx(550));

        if cd_s > 85 {
            s.wait_for_effect_end(lycan, Ef::SHAPESHIFT, 27.s());
        }
    }

    // Venomous Gale + Diffusal Blade slow CANNOT slow Shapeshifted Lycan (stays 550 MS)!
    // Basic dispel does NOT remove Shapeshift!
    s.hero(foe)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(0))
        .until_cast();
    s.hero(foe)
        .use_item_on(ItemId::DIFFUSAL_BLADE, lycan)
        .until_cast();
    s.advance(300.ms());
    s.observe(lycan).move_speed.assert_eq(fx(550));
    s.hero(lycan).dispel(false, true);
    s.advance(100.ms());
    s.observe(lycan).has_effect(Ef::SHAPESHIFT).assert_true();

    // Wait for R3 Shapeshift to expire cleanly, then test L15L (-15s CD: 85 -> 70s) + Octarine
    // (20% CDR -> 56s) + L20R (+7s duration: 25 -> 32s)!
    s.wait_for_effect_end(lycan, Ef::SHAPESHIFT, 27.s());
    s.hero(lycan)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .item(ItemId::OCTARINE_CORE)
        .refresh_hero(true, true)
        .cast(Ab::SHAPESHIFT)
        .until_cast();
    s.observe(lycan)
        .ability(Ab::SHAPESHIFT)
        .cooldown
        .assert_in(Interval::data(
            "R3+L15L+Octarine Shapeshift CD (70*0.8 = 56s)",
            55.6.s()..=56.1.s(),
        ));
    s.wait_effect(lycan, Ef::SHAPESHIFT);
    // Still active at 28s (> 25s base!), expired by 33.5s!
    s.advance(28.s());
    s.observe(lycan).has_effect(Ef::SHAPESHIFT).assert_true();
    s.advance(5.5.s());
    s.observe(lycan).has_effect(Ef::SHAPESHIFT).assert_false();
}

#[test]
fn lycan_shapeshift_40_pct_crit_on_lycan_and_wolves_and_dominated_creep() {
    // Shapeshift R3 gives 40% crit for 240% damage (+56% average attack DPS!) to Lycan and his wolves.
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(18)
            .skills(&[(Ab::SUMMON_WOLVES, 4), (Ab::SHAPESHIFT, 3)])
            .items(["item_hyperstone", "item_hyperstone"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(lycan)
        .cast(Ab::SHAPESHIFT)
        .until_effect(lycan, Ef::SHAPESHIFT);

    // 10 attacks: without crit max possible is 10 * 114 * 0.8475 = 966.
    // With 40% 240% crit: total in 1100..=2150!
    let m = s.checkpoint();
    for _ in 0..10 {
        s.hero(lycan).attack(foe).until_hit_on(foe);
        s.hero(lycan).stop();
    }
    s.observe_damage_since(m, foe)
        .by_attack()
        .assert_in(Interval::data(
            "10 attacks under R3 Shapeshift (40% 240% crit vs L1 Lion)",
            1100..=2150,
        ));
}

#[test]
fn lycan_wolf_bite_scepter_transforms_ranged_ally_bkb_aether_range_backpack_and_pack_hunter() {
    // Wolf Bite (Scepter): mana 150, range 300 (+225 Aether Lens -> 525u), CD matches Shapeshift
    // (85s R3), friendly heroes only (rejects self & enemies), leaves Lycan in place, pierces ally
    // BKB, transforms ranged Sniper into melee (550 unslowable MS, +425 HP at R3, Pack Hunter
    // marks/damage), and backpacking Scepter AFTER cast keeps Wolf Bite active!
    // (Wait 1.5s after cast so both live Dota's 1.1s transform and dotaoss's instant transform have completed.)
    let (mut s, [lycan, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(18)
            .learn(Ab::SHAPESHIFT, 3)
            .item("item_ultimate_scepter")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SNIPER)
            .east(150)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(260)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Rejects enemy & self (check CD stays 0).
    s.hero(lycan)
        .try_cast_on(Ab::WOLF_BITE, foe)
        .allow_rejected();
    s.hero(lycan)
        .try_cast_on(Ab::WOLF_BITE, lycan)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(lycan)
        .ability(Ab::WOLF_BITE)
        .cooldown
        .assert_eq(0.ms());

    // Activate BKB on ally Sniper -> Wolf Bite pierces ally BKB!
    // L1 Sniper base HP = 200 + 19*20 = 580; +10 STR from BKB = 780 HP!
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.observe(ally).max_hp.assert_eq(780);

    // Move Sniper to +450 (> 300 bare cast range) and give Lycan Aether Lens (+225 -> 525u range)
    // so Lycan casts WITHOUT moving!
    s.hero(ally).at(arena_east(450));
    s.hero(foe).at(arena_east(560));
    s.hero(lycan).item(ItemId::AETHER_LENS);
    s.hero(lycan).cast_on(Ab::WOLF_BITE, ally).until_cast();
    s.advance(1.5.s());

    // Leaves Lycan at origin, sets 85s CD (minus ~1.5s elapsed -> 82.8..=84.0s).
    s.observe(lycan).pos.assert_eq(arena_east(0));
    s.observe(lycan)
        .ability(Ab::WOLF_BITE)
        .cooldown
        .assert_in(Interval::data(
            "R3 Wolf Bite 85s CD after 1.5s",
            82.5.s()..=84.2.s(),
        ));
    s.observe(ally).move_speed.assert_eq(fx(550));
    s.observe(ally).max_hp.assert_eq(780 + 425);

    // Backpacking Scepter AFTER cast keeps ally's Wolf Bite active (still 550 MS & 1205 HP)!
    s.hero(lycan)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.advance(300.ms());
    s.observe(ally).move_speed.assert_eq(fx(550));
    s.observe(ally).max_hp.assert_eq(780 + 425);

    // Sniper attacking foe applies the Pack Hunter mark!
    s.hero(ally).attack(foe).until_hit_on(foe);
    s.hero(ally).stop();
    s.observe(foe)
        .has_effect(Ef::PACK_HUNTER_MARKED)
        .assert_true();
}

#[test]
fn lycan_wolf_bite_scepter_has_1_1s_transform_stun_and_applies_shapeshift_modifier() {
    // Live Dota 7029 ground truth:
    //   1. Wolf Bite puts the target ally into a 1.1s stunned `modifier_lycan_shapeshift_transform`
    //      before granting 550 MS and +425 HP!
    //   2. Once transformed, the ally holds `modifier_lycan_shapeshift` (NOT `modifier_lycan_wolf_bite`).
    // dotaoss transforms the ally instantaneously with zero stun and applies `modifier_lycan_wolf_bite`.
    let (mut s, [lycan, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(18)
            .learn(Ab::SHAPESHIFT, 3)
            .item("item_ultimate_scepter"),
        Seat::rad(HeroId::SNIPER).east(150),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();

    // Positive control: ally starts un-stunned with 285 MS and 580 max HP.
    s.observe(ally).stunned.assert_false();
    s.observe(ally).move_speed.assert_eq(fx(285));
    s.observe(ally).max_hp.assert_eq(580);

    s.hero(lycan).cast_on(Ab::WOLF_BITE, ally).until_cast();

    // At 0.5s (< 1.1s transform_time): ally MUST be stunned and still at 285 MS / 580 HP!
    s.advance(500.ms());
    s.observe(ally).stunned.assert_true();
    s.observe(ally).move_speed.assert_eq(fx(285));
    s.observe(ally).max_hp.assert_eq(580);

    // After 1.1s finishes: ally has modifier_lycan_shapeshift, 550 MS, +425 HP (1005)!
    s.wait_effect(ally, Ef::SHAPESHIFT);
    s.observe(ally).stunned.assert_false();
    s.observe(ally).move_speed.assert_eq(fx(550));
    s.observe(ally).max_hp.assert_eq(580 + 425);
}

#[test]
fn lycan_wolf_bite_with_unlearned_shapeshift_spends_cast_without_transforming() {
    // Confirmed Dota 7029 rule: Wolf Bite with Shapeshift rank 0 spends mana/CD but does NOT transform target.
    let (mut s, [lycan, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(18)
            .item("item_ultimate_scepter"),
        Seat::rad(HeroId::SVEN).east(145).level(18),
        Seat::dire(HeroId::LION).east(1500),
    ])
    .passive()
    .build();

    s.hero(lycan).cast_on(Ab::WOLF_BITE, ally).until_cast();
    s.advance(1.5.s());
    s.observe(ally).move_speed.assert_eq(fx(325));
    s.observe(ally).has_effect(Ef::SHAPESHIFT).assert_false();
}

#[test]
fn lycan_shapeshift_clears_on_aegis_reincarnation() {
    // Verified on live Dota 7029: Shapeshift clears on death even when reincarnating with Aegis!
    let (mut s, [lycan, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(18)
            .learn(Ab::SHAPESHIFT, 3)
            .item(ItemId::AEGIS),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();

    s.hero(lycan)
        .cast(Ab::SHAPESHIFT)
        .until_effect(lycan, Ef::SHAPESHIFT);
    s.observe(lycan).move_speed.assert_eq(fx(550));

    // Lethal damage pops Aegis (5s reincarnation -> total elapsed ~6s < 25s Shapeshift).
    s.hero(lycan).suicide();
    s.advance(5.5.s());
    s.observe(lycan).alive.assert_true();
    s.observe(lycan).item(ItemId::AEGIS).has.assert_false();
    s.observe(lycan).has_effect(Ef::SHAPESHIFT).assert_false();
    s.observe(lycan).move_speed.assert_eq(fx(305));
}

/// Wolf Bite comes with Aghanim's Scepter at the rank Shapeshift has.
#[test]
#[ignore = "pv3 RED: Wolf Bite stays at level 1 whatever Shapeshift's rank: live 3 under rank 3, dotaoss 1"]
fn wolf_bite_takes_the_rank_of_shapeshift() {
    let (mut s, [lycan]) = TestServer::arena([Seat::rad(HeroId::LYCAN)
        .level(18)
        .learn(Ab::SHAPESHIFT, 1)
        .scepter()
        .passive()])
    .build();
    s.advance(100.ms());
    s.observe(lycan).ability(Ab::WOLF_BITE).level.assert_eq(1);
    s.hero(lycan).learn(Ab::SHAPESHIFT, 2);
    s.advance(100.ms());
    s.observe(lycan).ability(Ab::SHAPESHIFT).level.assert_eq(3);
    s.observe(lycan).ability(Ab::WOLF_BITE).level.assert_eq(3);
}

/// Live Dota 7029: casting Shapeshift while injured adds the full `+225/+325/+425` bonus health
/// directly to current HP rather than keeping the current health percentage.
#[test]
#[ignore = "pv3 RED: Shapeshift preserves HP percentage instead of adding full +425 bonus health directly to current HP (live act 1385 HP; dotaoss SOFT 1176)"]
fn lycan_shapeshift_adds_bonus_health_whole_to_injured_lycan() {
    let (mut s, [lycan, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).level(18).learn(Ab::SHAPESHIFT, 3),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();

    // L18 Lycan base max HP: STR 28 + 17*3.4 = 85.8 (85) -> 200 + 85*20 = 1900.
    // Control: max HP rises by +425 to 2325 in both engines.
    s.observe(lycan).max_hp.assert_eq(1900);
    s.set_hp(lycan, 950);
    s.advance(100.ms());
    s.hero(lycan)
        .cast(Ab::SHAPESHIFT)
        .until_effect(lycan, Ef::SHAPESHIFT);
    s.observe(lycan).max_hp.assert_eq(2325);
    // Live adds the full +425 to current HP (950 + 425 = 1375 + ~11 regen over 1.2s -> ~1386),
    // not half (+212.5 -> ~1173).
    s.observe(lycan).hp.assert_in(Interval::data(
        "Injured Lycan gains full +425 bonus HP on Shapeshift (~1375 + regen)",
        1370..=1405,
    ));
}

/// Live Dota 7029: Wolf Bite turns a ranged ally into a melee attacker (`150` range), enabling
/// melee Battle Fury cleave on nearby enemies; Shapeshift's 1.1s transform self-stun pierces BKB.
#[test]
fn lycan_wolf_bite_enables_battle_fury_cleave_on_ranged_ally_and_shapeshift_stuns_through_bkb() {
    let (mut s, [lycan, ally, foe, behind]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(18)
            .learn(Ab::SHAPESHIFT, 3)
            .scepter()
            .item("item_black_king_bar"),
        Seat::rad(HeroId::LION)
            .east(120)
            .level(10)
            .items(["item_bfury", "item_rapier"]),
        Seat::dire(HeroId::AXE)
            .east(260)
            .level(10)
            .items([ItemId::HEART, ItemId::HEART]),
        Seat::dire(HeroId::LION)
            .east(430)
            .level(10)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // 1. Control: ranged Lion with Battle Fury does NOT cleave behind Axe before Wolf Bite.
    let m0 = s.checkpoint();
    s.hero(ally).attack(foe).until_hit_on(foe);
    s.hero(ally).stop();
    s.observe_damage_since(m0, behind).total().assert_eq(0);

    // 2. After Wolf Bite transforms Lion to melee (150 range), attacking Axe cleaves Lion behind him.
    s.hero(lycan)
        .cast_on(Ab::WOLF_BITE, ally)
        .until_effect(ally, Ef::SHAPESHIFT);
    let m1 = s.checkpoint();
    s.hero(ally).attack(foe).until_hit_on(foe);
    s.hero(ally).stop();
    s.observe_damage_since(m1, behind)
        .total()
        .assert_in(Interval::data(
            "Wolf-Bitten ranged Lion cleaves with Battle Fury (non-crit ~218, 230% Shapeshift crit ~520)",
            190..=550,
        ));

    // 3. Shapeshift 1.1s self-stun still stuns Lycan through BKB.
    s.hero(lycan).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(lycan).debuff_immune.assert_true();
    s.hero(lycan).cast(Ab::SHAPESHIFT).until_cast();
    s.advance(300.ms());
    s.observe(lycan).stunned.assert_true();
    s.wait_effect(lycan, Ef::SHAPESHIFT);
    s.observe(lycan).stunned.assert_false();
}
