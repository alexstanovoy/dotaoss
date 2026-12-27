//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Vampiric
//! (`item_enhancement_vampiric`, Tier 4).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, item};

#[test]
fn enhancement_vampiric_30pct_attack_20pct_spell_lifesteal_skadi_halving_and_break() {
    // Vampiric (`item_enhancement_vampiric`, Tier 4):
    //   Passive: `+30% attack_lifesteal`, `+20% spell_lifesteal`, `+300 bonus_night_vision`.
    //   Pair with T4 `item_fallen_sky` (zero passive stat confounds!).
    // 1. 30% attack lifesteal on Lion + Rapier (+350 dmg -> 398..404 at 3 armor = 337..342 dmg):
    //    Heals 337..342 * 0.30 = 101..103 HP (200 -> 301..308 vs Fleetfooted control 200 -> 200..204)!
    // 2. 20% spell lifesteal on Dagon 5 (800 * 0.72625 = 581 dmg):
    //    Heals 581 * 0.20 = 116.2 HP (200 -> 315..320 vs Fleetfooted control 200 -> 200..203)!
    // 3. Eye of Skadi (-50% restoration reduction) halves Vampiric spell lifesteal (116.2 -> 58.1: 200 -> 257..261)!
    // 4. Break does NOT disable Vampiric lifesteal!
    let (mut s, [vamp_lion, ctrl_lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_rapier")
            .item("item_dagon_5")
            .neutral(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_vampiric")),
            ),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(150)
            .item("item_dagon_5")
            .neutral(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(450)
            .item("item_heart")
            .item("item_heart")
            .item("item_skadi"),
    ])
    .passive()
    .build();

    // Note: foe holds Skadi (+32 all stats -> 2160+640 = 2800 HP, INT 51 -> MR 25 + 6.375 = 31.375%, armor 50/6 = 8.333)!
    //   Phys mult at 8.333 armor: 1 / (1 + 0.06 * 8.333 / (1 + 0.05 * 8.333)) = 1 / 1.3529 = 0.7391!
    //   Rapier Lion (398..404 + 10 Dagon 5 = 408..414) * 0.7391 = 301.6..306.0 dmg -> 30% lifesteal = 90..92 HP!
    //   Dagon 5 (800 * (1 - 0.31375) = 549 dmg) -> 20% spell lifesteal = 109.8 HP!
    // 1. Control without Vampiric: Dagon 5 heals 0 HP (200 -> 200..202)!
    s.set_hp(ctrl_lion, 200);
    s.hero(ctrl_lion)
        .use_item_on("item_dagon_5", foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(ctrl_lion).hp.assert_in(Interval::data(
        "Control Fleetfooted Dagon 5 heals 0 HP (200 -> 200..202)",
        200..=202,
    ));

    // 2. Vampiric 20% spell lifesteal (even while Broken!): Dagon 5 (549 dmg) heals ~110 HP (200 -> 308..313)!
    s.hero(vamp_lion)
        .control(Target::None, ControlKind::Break, 4.s());
    s.set_hp(vamp_lion, 200);
    s.hero(vamp_lion)
        .use_item_on("item_dagon_5", foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(vamp_lion).hp.assert_in(Interval::data(
        "Vampiric 20% spell lifesteal on 549 Dagon 5 dmg heals ~110 HP (200 -> 308..313)",
        308..=313,
    ));

    // 3. Vampiric 30% attack lifesteal on Rapier hit (~411 * 1/(1 + 0.06*8.333) = 274 dmg -> 30% = ~82 HP: 200 -> 283..288)!
    s.set_hp(vamp_lion, 200);
    s.hero(vamp_lion).attack(foe).until_hit_on(foe);
    s.hero(vamp_lion).hold();
    s.observe(vamp_lion).hp.assert_in(Interval::data(
        "Vampiric 30% attack lifesteal on ~274 Rapier hit heals ~82 HP (200 -> 283..289)",
        282..=290,
    ));

    // 4. Skadi (-50% restoration reduction) halves Vampiric spell lifesteal: ~110 -> ~55 HP (200 -> 253..258)!
    s.hero(vamp_lion).refresh();
    s.hero(foe).attack(vamp_lion).until_hit_on(vamp_lion);
    s.hero(foe).hold();
    s.set_hp(vamp_lion, 200);
    s.hero(vamp_lion)
        .use_item_on("item_dagon_5", foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(vamp_lion).hp.assert_in(Interval::data(
        "Skadi -50% halves Vampiric spell lifesteal (110 -> 55: 200 -> 253..258)",
        252..=259,
    ));
}
