//! Comprehensive parity tests for Overwhelming Blink (`item_overwhelming_blink` +
//! `item_recipe_overwhelming_blink`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 6800g = Blink Dagger (2250) + Reaver (2800, Secret Shop) + Recipe (1750).
//! - Passive `+25` Strength (`+500` HP, `+2.5` HP/s, `+25` dmg on STR heroes; inherited by illusions).
//! - Active (`0` mana, `15.0s` CD, `1200` max range — Dota 7.42 removed the 4/5 overshoot penalty,
//!   `3.0s` hero-damage lockout, `ROOT_DISABLES`):
//!   - Landing AoE (`800` radius, `affected_by_aoe_increase = 1`): deals `100 + 50% caster STR` instant
//!     magical damage + `100% caster STR` magical DoT over `4.5s`, `-35%` MS slow, `-70` AS slow
//!     (`Ef::OVERWHELMING_BLINK`, basic dispellable, blocked by BKB, amplified by Spell Amp).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed, offset};

/// Auto-combining Blink Dagger + Reaver + Recipe creates Overwhelming Blink (`+25 STR`); verifies
/// `1200u` range cap (no 4/5 overshoot penalty in 7.42a), `15s` CD, `800u` AoE boundary, Gleipnir
/// widening to `875u`, instant damage (`100 + 50% STR`), `>=3` mid-beat DoT timeline reads over
/// `4.5s`, `-35%` MS slow, and Kaya `+6%` Spell Amp.
#[test]
fn overwhelming_blink_combine_range_dot_timeline_aoe_and_spell_amp() {
    // Pudge L1: base STR 25 + 25 Overwhelming Blink = 50 STR (max_hp 700 + 500 = 1200).
    //   Instant magic dmg: 100 + 0.50 * 50 = 125 raw.
    // Lina L1 defender: 28 INT -> MR 28.5% (magic factor 0.715):
    //   Instant net: 125 * 0.715 = 89.4 (88..=92).
    //   With Kaya (+6% Spell Amp): 125 * 1.06 * 0.715 = 94.7 (93..=98).
    //   MS slow -35%: 290 * 0.65 = 188.5.
    let (mut s, [pudge, foe_in, foe_out]) = arena_facing([
        Seat::rad(Hero::PUDGE).held().no_auto_attack(),
        Seat::dire(Hero::LINA)
            .offset(400, 150)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(600).held().no_auto_attack(),
    ]);

    // 1. Auto-combine Blink + Reaver + Recipe -> item_overwhelming_blink (+25 STR -> 1200 HP).
    s.hero(pudge)
        .item("item_blink")
        .item("item_reaver")
        .item("item_recipe_overwhelming_blink");
    s.advance(100.ms());
    s.observe(pudge)
        .item("item_overwhelming_blink")
        .has
        .assert_true();
    s.observe(pudge)
        .item("item_recipe_overwhelming_blink")
        .has
        .assert_false();
    s.observe(pudge).max_hp.assert_eq(1200);

    // 2. Blink >1200u (to east(1350)) clamps to 1200u in 7.42a (no 4/5 overshoot penalty)
    //    and puts Overwhelming Blink on 15s CD! (Wait past 1.5s initial spawn lockout in live Dota.)
    s.advance(1.6.s());
    s.hero(pudge)
        .use_item_on("item_overwhelming_blink", arena_east(1350))
        .until_cast();
    s.observe(pudge).pos.assert_within(
        arena_east(1200),
        Interval::data(
            "Overwhelming Blink >1200u clamps to 1200u in 7.42a",
            fixed!(0)..=fixed!(40),
        ),
    );
    s.observe(pudge)
        .item("item_overwhelming_blink")
        .cooldown
        .assert_in(Interval::data(
            "Overwhelming Blink 15s CD read on the cast tick (live 0.1s steps in float32, +-0.01)",
            14.89.s()..=15.01.s(),
        ));

    // 3. AoE boundary (800u) + instant damage + >=3 mid-beat DoT timeline reads over 4.5s!
    //    Blink onto EMPTY ground east(300) (zero collision displacement!):
    //    - foe_in at (400, 150) -> distance 180u (inside 800u).
    //    - foe_out at east(1140) -> distance 840u (outside 800u bare, INSIDE 875u with Gleipnir!).
    s.hero(pudge).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe_out).at(arena_east(1140));
    s.advance(5.s()); // let any earlier debuff expire completely
    s.hero(foe_in).set_vitals(Some(620), None);
    s.hero(foe_out).set_vitals(Some(620), None);

    let m = s.checkpoint();
    s.hero(pudge)
        .use_item_on("item_overwhelming_blink", arena_east(300))
        .until_cast();
    s.advance(100.ms());

    // Beat 0 (t=0.1s): instant damage (~89..91), -35% MS slow (188.5), foe_out untouched!
    s.observe(foe_in)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_true();
    s.observe(foe_out)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_false();
    s.observe(foe_in).move_speed.assert_in(Interval::data(
        "Overwhelming Blink -35% MS slow (290 * 0.65 = 188.5)",
        fixed!(187)..=fixed!(190),
    ));
    s.observe_damage_since(m, foe_in)
        .by_item("item_overwhelming_blink")
        .assert_in(Interval::data(
            "OB instant dmg (125 * 0.715 = 89.4)",
            88..=93,
        ));
    s.observe_damage_since(m, foe_out)
        .by_item("item_overwhelming_blink")
        .assert_eq(0);

    // Beat 1 (t=1.6s): DoT progressing (1 beat landed -> ~98..102 cumulative).
    s.advance(1.5.s());
    s.observe(foe_in)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_true();
    s.observe_damage_since(m, foe_in)
        .by_item("item_overwhelming_blink")
        .assert_in(Interval::data(
            "OB cumulative dmg at t=1.6s (instant + 1s beat)",
            96..=105,
        ));

    // Beat 2 (t=3.1s): DoT progressing (3 beats landed -> ~114..120 cumulative).
    s.advance(1.5.s());
    s.observe(foe_in)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_true();
    s.observe_damage_since(m, foe_in)
        .by_item("item_overwhelming_blink")
        .assert_in(Interval::data(
            "OB cumulative dmg at t=3.1s (instant + 3s beats)",
            110..=123,
        ));

    // Beat 3 (t=4.8s, past 4.5s expiry): debuff gone, MS restored.
    s.advance(1.7.s());
    s.observe(foe_in)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_false();
    s.observe(foe_in).move_speed.assert_eq(fixed!(290));

    // 4. Gleipnir (+75 AoE -> 875u radius) hits foe_out at 853u + Kaya (+6% Spell Amp) amplifies
    //    instant dmg (125 * 1.06 * 0.715 = 94.7)!
    s.hero(pudge)
        .at(ARENA_WEST)
        .item("item_gungir")
        .item("item_kaya")
        .refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(pudge)
        .use_item_on("item_overwhelming_blink", arena_east(300))
        .until_cast();
    s.advance(100.ms());
    s.observe(foe_out)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_true();
    s.observe_damage_since(m2, foe_out)
        .by_item("item_overwhelming_blink")
        .assert_in(Interval::data(
            "Gleipnir-widened OB + Kaya +6% Spell Amp instant dmg (125*1.06*0.715 = 94.7)",
            93..=98,
        ));
}

/// Behavioral 3.0s hero-damage lockout (Zeus Arc Lightning blocks Blink until 3.2s; Pavise
/// physical barrier absorbing 100% of an attack does NOT lock out Blink); BKB blocks OB damage &
/// debuff; Lotus Orb basic-dispels OB debuff; Root & Mute block blink while Silence allows it;
/// Manta illusion inherits `+25 STR`.
#[test]
fn overwhelming_blink_damage_lockout_bkb_dispel_root_mute_and_illusion() {
    let (mut s, [pudge, zeus]) = arena_passive([
        Seat::rad(Hero::PUDGE).items(["item_overwhelming_blink", "item_pavise", "item_manta"]),
        Seat::dire(Hero::ZEUS)
            .east(300)
            .level(1)
            .learn(Ab::ARC_LIGHTNING, 1)
            .items(["item_black_king_bar", "item_lotus_orb"]),
    ]);

    // 1. Enemy hero spell damage (Zeus Arc Lightning, single instant hit, no DoT) locks out
    //    Overwhelming Blink for 3.0s; after 3.2s Blink succeeds cleanly!
    s.hero(zeus)
        .cast_on(Ab::ARC_LIGHTNING, pudge)
        .until_hit_on(pudge);
    s.advance(100.ms());
    s.hero(pudge)
        .try_use_item_on("item_overwhelming_blink", arena_east(200))
        .expect_any_rejected();
    s.advance(3.2.s());

    // 2. Enemy hero attack fully absorbed by Pavise physical barrier (300 shield vs ~55 attack)
    //    does NOT lock out Overwhelming Blink! (Break Zeus so innate Static Field's magical proc
    //    does not bypass Pavise's physical-only barrier once the attack lands.)
    s.hero(pudge).use_item_on("item_pavise", pudge).until_cast();
    s.hero(pudge).control(zeus, ControlKind::Break, 1.s());
    s.hero(zeus).attack(pudge);
    s.advance(700.ms());
    s.hero(zeus).stop();
    // Blink succeeds immediately onto empty ground east(200) -> under BKB Debuff Immunity
    // (+60% MR), Overwhelming Blink still deals reduced magic damage (~36..40) and places the
    // dormant debuff (while MS slow is suppressed by Debuff Immunity)!
    s.hero(zeus).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(pudge)
        .use_item_on("item_overwhelming_blink", arena_east(200))
        .until_cast();
    s.advance(100.ms());
    s.observe(zeus)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_true();
    s.observe(zeus).move_speed.assert_eq(fixed!(305));
    s.observe_damage_since(m_bkb, zeus)
        .by_item("item_overwhelming_blink")
        .assert_in(Interval::data(
            "OB instant magic damage reduced by BKB +60% MR (~36..40)",
            38..=38,
        ));

    // 3. Wait past BKB, blink under Silence -> hits Zeus, then Lotus Orb basic-dispels debuff!
    s.advance(9.2.s());
    s.hero(pudge).refresh_hero(true, true);
    s.hero(zeus).control(pudge, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(pudge)
        .use_item_on("item_overwhelming_blink", arena_east(250))
        .until_cast();
    s.advance(100.ms());
    s.observe(zeus)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_true();
    s.hero(zeus)
        .use_item_on("item_lotus_orb", zeus)
        .until_cast();
    s.advance(100.ms());
    s.observe(zeus)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_false();

    // 4. Root and Mute both block Overwhelming Blink.
    s.advance(2.1.s());
    s.hero(pudge).refresh_hero(true, true);
    s.hero(zeus).control(pudge, ControlKind::Root, 2.s());
    s.advance(100.ms());
    s.hero(pudge)
        .try_use_item_on("item_overwhelming_blink", offset(ARENA_WEST, 400, 0))
        .expect_any_rejected();
    s.advance(2.1.s());

    s.hero(zeus).control(pudge, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.hero(pudge)
        .try_use_item_on("item_overwhelming_blink", offset(ARENA_WEST, 400, 0))
        .expect_any_rejected();
    s.advance(2.1.s());

    // 5. Manta illusion inherits +25 STR (Pudge base 700 + 200 Manta + 500 OB + 175 Pavise = 1575 HP).
    s.hero(pudge).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(pudge, 0);
    s.observe(ill).max_hp.assert_eq(1575);
}

/// Taking hero damage puts Overwhelming Blink on a `3.0s` item cooldown (`GetCooldownTimeRemaining`
/// == `~2.9s`) on live Dota 7029.
#[test]
fn overwhelming_blink_hero_damage_sets_three_second_item_cooldown() {
    let (mut s, [pudge, zeus]) = arena_passive([
        Seat::rad(Hero::PUDGE).item("item_overwhelming_blink"),
        Seat::dire(Hero::ZEUS)
            .east(300)
            .level(1)
            .learn(Ab::ARC_LIGHTNING, 1),
    ]);

    s.hero(zeus)
        .cast_on(Ab::ARC_LIGHTNING, pudge)
        .until_hit_on(pudge);
    s.advance(100.ms());
    s.observe(pudge)
        .item("item_overwhelming_blink")
        .cooldown
        .assert_in(Interval::data(
            "Hero damage puts Overwhelming Blink on 3s CD",
            2.5.s()..=3.1.s(),
        ));
}

#[test]
fn overwhelming_blink_burns_once_a_second() {
    // L1 Pudge, 50 STR: 100 + 50% of it at once and 100% of it over 4.5 s, Magical, on L1 Lina.
    let (mut s, [pudge, lina]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_overwhelming_blink")
            .passive(),
        Seat::dire(Hero::LINA)
            .east(500)
            .item("item_heart")
            .passive(),
    ]);
    s.advance(1.6.s());
    let mark = s.checkpoint();
    s.hero(pudge)
        .use_item_on("item_overwhelming_blink", arena_east(300))
        .until_cast();
    s.advance(100.ms());
    let landing = || Interval::data("125 * 0.715 = 89.4", 89..=90);
    // Control: the landing.
    s.observe_damage_since(mark, lina)
        .by_item("item_overwhelming_blink")
        .assert_in(landing());
    s.advance(650.ms());
    s.observe_damage_since(mark, lina)
        .by_item("item_overwhelming_blink")
        .assert_in(landing());
    // Control: a second's worth, 50 / 4.5 * 0.715 = 7.9, after a second.
    s.advance(0.5.s());
    s.observe_damage_since(mark, lina)
        .by_item("item_overwhelming_blink")
        .assert_in(Interval::data("89.4 + 7.9, each hit in whole HP", 97..=99));
}

/// Blinking 180 degrees behind the hero's facing requires turning first (Pudge turn rate 0.7 takes
/// ~5 ticks = 0.17s on live Dota 7029 before blinking).
#[test]
fn overwhelming_blink_180_degree_turn_delays_blink_until_turned() {
    let (mut s, [pudge, _foe]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_overwhelming_blink")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(600).passive(),
    ]);
    s.advance(1.6.s());

    // Facing east toward Lina, blink 180 degrees west to arena_east(-400).
    s.hero(pudge)
        .use_item_on("item_overwhelming_blink", arena_east(-400));
    // After 2 ticks (66ms), Pudge is still turning and has not blinked yet.
    s.advance(66.ms());
    s.observe(pudge).pos.assert_eq(ARENA_WEST);
    // Control: after 350ms total, Pudge has completed turning and landed at arena_east(-400).
    s.advance(300.ms());
    s.observe(pudge).pos.assert_within(
        arena_east(-400),
        Interval::data(
            "Control: Pudge landed at west(-400) after turning",
            fixed!(0)..=fixed!(20),
        ),
    );
}

/// Aether Lens (+200 cast range) extends Overwhelming Blink's max blink distance from 1200 to 1400.
#[test]
fn overwhelming_blink_aether_lens_extends_blink_range_to_1400() {
    let (mut s, [pudge, _foe]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .items(["item_overwhelming_blink", "item_aether_lens"])
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA).east(1600).passive(),
    ]);
    s.advance(1.6.s());
    s.hero(pudge)
        .use_item_on("item_overwhelming_blink", arena_east(1350))
        .until_cast();
    s.observe(pudge).pos.assert_within(
        arena_east(1350),
        Interval::data(
            "Overwhelming Blink + Aether Lens lands at 1350u",
            fixed!(0)..=fixed!(20),
        ),
    );
}

/// Status Resistance (`item_sange_and_yasha` 16%) shortens Overwhelming Blink's 4.5s debuff
/// duration to ~3.78s, while an unresisted control still carries it at 4.05s.
#[test]
fn overwhelming_blink_status_resistance_shortens_debuff_and_dot() {
    let (mut s, [pudge, bare, sny]) = arena_facing([
        Seat::rad(Hero::PUDGE)
            .item("item_overwhelming_blink")
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(450)
            .item("item_heart")
            .passive(),
        Seat::dire(Hero::LINA)
            .offset(450, 150)
            .items(["item_heart", "item_sange_and_yasha"])
            .passive(),
    ]);
    s.advance(1.6.s());
    s.hero(pudge)
        .use_item_on("item_overwhelming_blink", arena_east(300))
        .until_cast();
    s.advance(100.ms());
    // Control: both targets have Overwhelming Blink debuff right after landing.
    s.observe(bare)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_true();
    s.observe(sny)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_true();
    // At t=4.05s: bare (4.5s) still wears the debuff, while S&Y (16% SR -> 3.78s) has expired.
    s.advance(3.95.s());
    s.observe(bare)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_true();
    s.observe(sny)
        .has_effect(Ef::OVERWHELMING_BLINK)
        .assert_false();
}
