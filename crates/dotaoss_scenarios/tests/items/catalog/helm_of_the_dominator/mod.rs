//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Helm of the Dominator (`item_helm_of_the_dominator` + `item_recipe_helm_of_the_dominator`).
//!
//! Build 7029 KV: cost `2550` (`item_helm_of_iron_will` 975 + `item_crown` 450 +
//! `item_recipe_helm_of_the_dominator` 1125), `AbilityCastRange = 700`, `AbilityManaCost = 50`,
//! `AbilityCooldown = 45.0`, `bonus_stats = 6`, `bonus_armor = 6`, `bonus_regen = 6`,
//! `health_min = 1000`, `speed_base = 370`, `creep_bonus_damage = 25`,
//! `creep_bonus_hp_regen = 12`, `creep_bonus_mp_regen = 4`, `creep_bonus_armor = 4`,
//! `count_limit = 1`, `NOT_ANCIENTS | MAGIC_IMMUNE_ENEMIES`.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_core::NeutralKind;
use dotaoss_proto::{ControlKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, fixed, offset,
};

/// Passive stats (`+6` all stats = `+120` HP / `+72` mana / `+1.0` armor, `+6` armor -> `+7.0`,
/// `+6` HP regen, ignores Break), active Dominate (`50` mana, `45s` CD, converts Kobold to
/// `1000` max HP, `370` MS, `+4` armor, `+25` base damage, Basic dispels Root on creep), rejects
/// Ancient (`BlackDragon`) and enemy hero without CD/mana cost, dominating a 2nd creep kills the
/// 1st (`count_limit = 1`), Mute vs Silence, backpack `0.5×` CD, and drop.
#[test]
fn helm_of_the_dominator_stats_dominate_creep_limit_rejections_mute_silence_and_backpack() {
    // L1 Mars: STR 23 (660 HP), AGI 18 (3.0 armor), INT 21 (327 mana).
    // With Helm of the Dominator (+6 all stats, +6 armor):
    //   max_hp = 660 + 120 = 780, max_mana = 327 + 72 = 399, armor = 3.0 + 1.0 + 6.0 = 10.0!
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_helm_of_the_dominator"),
        Seat::dire(HeroId::PUDGE).east(450),
    ])
    .passive()
    .build();

    let dragon = s.spawn_demo_neutral_at(foe, NeutralKind::BlackDragon, arena_east(250));
    let kobold1 = s.spawn_demo_neutral_at(foe, NeutralKind::Kobold, offset(ARENA_WEST, 200, 120));
    let kobold2 = s.spawn_demo_neutral_at(foe, NeutralKind::Kobold, offset(ARENA_WEST, 200, -120));
    s.advance(100.ms());

    // 1. Passive stats (+6 all stats, +6 armor -> HP 780, mana 399, armor 10.0).
    s.observe(mars).max_hp.assert_eq(780);
    s.observe(mars).max_mana.assert_eq(399);
    s.observe(mars).armor.assert_eq(fixed!(10));

    // Break does NOT disable passive stats.
    s.hero(mars).control(mars, ControlKind::Break, 2.s());
    s.advance(100.ms());
    s.observe(mars).broken.assert_true();
    s.observe(mars).armor.assert_eq(fixed!(10));
    s.advance(2.1.s());

    // 2. Rejects Ancient (Black Dragon) and enemy hero without spending mana or CD!
    s.hero(mars)
        .try_use_item_on("item_helm_of_the_dominator", dragon)
        .allow_rejected();
    s.hero(mars)
        .try_use_item_on("item_helm_of_the_dominator", foe)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(mars)
        .item("item_helm_of_the_dominator")
        .cooldown
        .assert_eq(0.s());

    // 3. Mute blocks Dominate; Silence allows Dominate!
    s.hero(mars).mute(2.s());
    s.advance(100.ms());
    s.hero(mars)
        .try_use_item_on("item_helm_of_the_dominator", kobold1)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(mars)
        .item("item_helm_of_the_dominator")
        .cooldown
        .assert_eq(0.s());

    s.advance(2.1.s());
    s.hero(mars).control(mars, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(mars).silenced.assert_true();
    // Root kobold1 first, then Dominate -> spends 50 mana (399 -> 349), enters 45s CD, Basic
    // dispels Root on kobold1, sets max_hp = 1000 and move_speed = 370!
    s.hero(mars).control(kobold1, ControlKind::Root, 5.s());
    s.advance(100.ms());
    s.observe(kobold1).rooted.assert_true();
    s.hero(mars)
        .use_item_on("item_helm_of_the_dominator", kobold1)
        .until_cast();
    s.observe(mars).mana.assert_in(Interval::data(
        "Helm of the Dominator 50 mana cost from 399 (+ ~0.1 regen)",
        349..=351,
    ));
    s.observe(mars)
        .item("item_helm_of_the_dominator")
        .cooldown
        .assert_in(Interval::data(
            "Helm of the Dominator 45s CD",
            44.5.s()..=45.0.s(),
        ));
    s.observe(kobold1).rooted.assert_false();
    s.observe(kobold1).max_hp.assert_eq(1000);
    s.observe(kobold1).move_speed.assert_eq(fixed!(370));

    // 4. Backpacked Helm ticks 45s CD at 0.5x (~43.0s left after 4s)!
    s.hero(mars).backpack("item_helm_of_the_dominator", 0);
    s.advance(4.s());
    s.observe(mars)
        .item("item_helm_of_the_dominator")
        .cooldown
        .assert_in(Interval::data(
            "Backpacked Helm ticks 45s CD at 0.5x (~42.9s left after 4s)",
            42.3.s()..=43.4.s(),
        ));
    s.hero(mars).unbackpack("item_helm_of_the_dominator", 0);
    s.advance(6.2.s());

    // 5. Dominating a 2nd creep kills the 1st (`count_limit = 1`) and upgrades kobold2!
    s.hero(mars).refresh_hero(true, true);
    s.hero(mars)
        .use_item_on("item_helm_of_the_dominator", kobold2)
        .until_cast();
    s.advance(100.ms());
    s.observe(kobold1).alive.assert_false();
    s.observe(kobold2).alive.assert_true();
    s.observe(kobold2).max_hp.assert_eq(1000);
    s.observe(kobold2).move_speed.assert_eq(fixed!(370));

    // 6. Drop loses +6 all stats and +6 armor immediately.
    s.hero(mars)
        .drop_item("item_helm_of_the_dominator", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars).max_hp.assert_eq(660);
    s.observe(mars).max_mana.assert_eq(327);
    s.observe(mars).armor.assert_eq(fixed!(3));
}

/// Tempest Double copies Helm of the Dominator, as it copies the Ogre Axe beside it.
#[test]
fn helm_of_the_dominator_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_helm_of_the_dominator", true);
}

/// Helm of the Dominator: Vladmir's Offering (+18% base damage aura) scales a dominated Kobold's
/// base damage to 50, taking hero damage triggers the 3 s `creep_damage_taken_cooldown`, and
/// dominated creeps are immune to Doom's Devour and Hand of Midas.
#[test]
fn helm_of_the_dominator_damage_cooldown_instant_kill_immunity_and_vladmirs_aura() {
    let (mut s, [mars, doom]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_helm_of_the_dominator")
            .item("item_vladmir"),
        Seat::dire(HeroId::DOOM_BRINGER)
            .east(350)
            .level(10)
            .learn(dotaoss_proto::AbilityId::DEVOUR, 4)
            .item("item_dagon")
            .item("item_hand_of_midas"),
    ])
    .passive()
    .build();

    let kobold = s.spawn_demo_neutral_at(doom, NeutralKind::Kobold, arena_east(120));
    s.unit(kobold).hold();
    s.advance(100.ms());

    // Dominate Kobold under Vladmir's Offering (+18% base damage aura): attack_damage = 50.
    s.hero(mars)
        .use_item_on("item_helm_of_the_dominator", kobold)
        .until_cast();
    s.advance(100.ms());
    s.observe(kobold).attack_damage.assert_eq(50);

    // 1. creep_damage_taken_cooldown = 3 s: refresh Helm to 0 s, enemy Doom hits Kobold with Dagon.
    s.hero(mars).refresh_hero(true, true);
    s.observe(mars)
        .item("item_helm_of_the_dominator")
        .cooldown
        .assert_eq(0.s());
    s.hero(doom).use_item_on("item_dagon", kobold).until_cast();
    s.advance(100.ms());
    s.observe(mars)
        .item("item_helm_of_the_dominator")
        .cooldown
        .assert_in(Interval::data(
            "3 s creep_damage_taken_cooldown",
            2.0.s()..=3.1.s(),
        ));

    // 2. Instant-kill immunity: Doom Devour and Hand of Midas do not kill the dominated Kobold.
    s.hero(doom)
        .try_cast_on(dotaoss_proto::AbilityId::DEVOUR, kobold)
        .allow_rejected();
    s.advance(500.ms());
    s.observe(kobold).alive.assert_true();

    s.hero(doom)
        .try_use_item_on("item_hand_of_midas", kobold)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(kobold).alive.assert_true();
}
