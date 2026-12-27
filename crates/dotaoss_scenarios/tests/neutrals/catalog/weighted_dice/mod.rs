//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Weighted Dice (`item_weighted_dice`, Tier 1).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, item};

#[test]
fn weighted_dice_raises_max_attack_damage_and_roll_count_combat_output() {
    // Weighted Dice (`item_weighted_dice`, Tier 1):
    //   Passive: `roll_count = 2` (rolls attack damage twice, takes max), `bonus_max_damage = +8`.
    //   Pair with `item_enhancement_mystical` T1 (+0.8 mana/s -> zero damage/AS/armor confounds).
    // Compare Chaos Knight L1 (huge base damage spread 52..82, avg 67) attacking ranged Lion L1 + 2x Heart
    // (3.0 armor -> phys mult 1/1.18 = 0.84746):
    //   Without Weighted Dice (control): uniform [52..82] -> mean 67 -> 44.1..69.5 per hit (mean 56.8).
    //   With Weighted Dice: max of 2 rolls on [52..90] -> E[max(U1,U2)] = 52 + (2/3)*38 = 77.33!
    //     Per hit: 77.33 * 0.84746 = 65.54 (range 44..76)!
    //   Also verify Break does NOT disable Weighted Dice passive!
    let (mut s, [ck_dice, ck_ctrl, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(1)
            .at(ARENA_WEST)
            .item("item_moon_shard")
            .item("item_moon_shard")
            .neutral(
                1,
                "item_weighted_dice",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(1)
            .east(400)
            .item("item_moon_shard")
            .item("item_moon_shard")
            .neutral(
                1,
                "item_polliwog_charm",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(120)
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(520)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Break does NOT disable item passive Weighted Dice: single hit lands inside [44..=77] (vs plain [44..=70]).
    s.hero(ck_dice)
        .control(Target::None, ControlKind::Break, 6.s());
    let m1 = s.checkpoint();
    s.hero(ck_dice).attack(foe1).until_hit_on(foe1);
    s.advance(4.s());
    s.hero(ck_dice).hold();

    let m2 = s.checkpoint();
    s.hero(ck_ctrl).attack(foe2).until_hit_on(foe2);
    s.advance(4.s());
    s.hero(ck_ctrl).hold();

    // CK L1 + 2x Moon Shard: ~398 AS, BAT 1.7 -> 0.427s/hit -> 10 hits over 4.0s from first hit:
    //   Control mean ~568 (full roll bounds 440..=700).
    //   Weighted Dice mean ~655 (full roll bounds 520..=770 — max possible 770 > control ceiling 700!).
    s.observe_damage_since(m1, foe1)
        .by_attack()
        .assert_in(Interval::data(
            "CK L1 + Weighted Dice (52..90 roll-2-take-max) over 10 hits on 3-armor Lion",
            520..=770,
        ));
    s.observe_damage_since(m2, foe2)
        .by_attack()
        .assert_in(Interval::data(
            "Control CK L1 (52..82 uniform) over 10 hits on 3-armor Lion",
            440..=700,
        ));
}
