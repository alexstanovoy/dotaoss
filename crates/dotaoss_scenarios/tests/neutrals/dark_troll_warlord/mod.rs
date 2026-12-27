//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Dark Troll Summoner / Dark Troll
//! Warlord (`npc_dota_neutral_dark_troll_warlord`), Raise Dead (`dark_troll_warlord_raise_dead`),
//! Skeleton Warrior (`npc_dota_dark_troll_warlord_skeleton_warrior`), and Hill Troll Rally
//! (`hill_troll_rally`).

mod dotaoss_only;

use dotaoss_core::{NeutralAbility, NeutralKind};
use dotaoss_proto::{AbilityId as Ab, ControlKind, Fixed, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

/// Exact build 7029 base stats of Dark Troll Warlord (`1100` HP, `250` mana, `4` armor, `300` MS,
/// `40..45` avg `42..43` dmg), Raise Dead spawning 3 Skeleton Warriors (`250` HP, `0` armor,
/// `270` MS), Hill Troll Rally (`+2`/skeleton) buffing allied heroes AND the Dark Troll Warlord
/// itself (`+6` -> `+4` on 1 skeleton death), Break disabling a skeleton's Rally stack, and
/// skeletons surviving the Troll's death.
#[test]
fn dark_troll_warlord_stats_raise_dead_and_hill_troll_rally_on_allies() {
    let (mut s, [rad, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_helm_of_the_dominator"),
        Seat::rad(HeroId::AXE).level(1).at(arena_east(300)),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(2200)),
    ])
    .passive()
    .build();

    // 1. Raw spawned Dark Troll Warlord base stats (before Dominator HP/MS floor).
    let wild_troll =
        s.spawn_demo_neutral_at(rad, NeutralKind::DarkTrollWarlord, arena_offset(180, 220));
    s.unit(wild_troll).hold();
    s.advance(100.ms());
    s.observe(wild_troll).max_hp.assert_eq(1100);
    s.observe(wild_troll).max_mana.assert_eq(250);
    s.observe(wild_troll).armor.assert_eq(Fixed::from_int(4));
    s.observe(wild_troll)
        .move_speed
        .assert_eq(Fixed::from_int(300));
    s.observe(wild_troll)
        .attack_damage
        .assert_in(Interval::data(
            "Dark Troll Warlord base avg dmg 40..45",
            42..=43,
        ));
    s.hero(rad).destroy(wild_troll);

    // 2. Dominate Dark Troll Warlord with pre-equipped Dominator after settling.
    let troll = s.spawn_demo_neutral_at(rad, NeutralKind::DarkTrollWarlord, arena_east(150));
    s.unit(troll).hold();
    s.advance(100.ms());
    s.hero(rad)
        .use_item_on("item_helm_of_the_dominator", troll)
        .until_cast();
    s.unit(troll).hold();
    s.advance(100.ms());

    // L1 Axe base attack damage is 58; dominated Troll gets +25 dmg from Dominator -> 67..68.
    s.observe(ally).attack_damage.assert_eq(58);
    s.observe(troll).attack_damage.assert_in(Interval::data(
        "Dominated Dark Troll Warlord avg dmg (42.5 + 25 = 67..68)",
        67..=68,
    ));

    s.unit(troll)
        .cast(NeutralAbility::RaiseDead.id())
        .until_cast();
    s.advance(200.ms());
    s.observe(troll)
        .ability(NeutralAbility::RaiseDead.id())
        .cooldown
        .assert_in(Interval::data("Raise Dead 20s CD", 19.3.s()..=20.05.s()));
    s.observe(troll).mana.assert_in(Interval::data(
        "Raise Dead costs 50 mana (250 -> 200)",
        198..=204,
    ));

    let sk0 = s.summoned_by_template(rad, "npc_dota_dark_troll_warlord_skeleton_warrior", 0);
    let sk1 = s.summoned_by_template(rad, "npc_dota_dark_troll_warlord_skeleton_warrior", 1);
    let sk2 = s.summoned_by_template(rad, "npc_dota_dark_troll_warlord_skeleton_warrior", 2);
    for sk in [sk0, sk1, sk2] {
        s.unit(sk).hold();
    }
    s.advance(200.ms());

    s.observe(sk0).max_hp.assert_eq(250);
    s.observe(sk0).armor.assert_eq(Fixed::from_int(0));
    s.observe(sk0).move_speed.assert_eq(Fixed::from_int(270));

    // Hill Troll Rally (+2 per skeleton) buffs allied hero Axe (58 -> 64) AND the Troll (+6 -> 73..74).
    s.observe(ally).attack_damage.assert_eq(64);
    s.observe(troll).attack_damage.assert_in(Interval::data(
        "Dominated Dark Troll Warlord + 6 Rally (73..74)",
        73..=74,
    ));

    // Breaking all three skeletons disables Hill Troll Rally (64 -> 58), and expiry restores 64.
    for sk in [sk0, sk1, sk2] {
        s.actor(sk).control(sk, ControlKind::Break, 1.5.s());
    }
    s.advance(700.ms());
    s.observe(ally).attack_damage.assert_eq(58);
    s.advance(1.1.s());
    s.observe(ally).attack_damage.assert_eq(64);

    // Destroying one skeleton drops Rally from 64 to 62 after 0.5s aura linger; killing the Troll
    // leaves the remaining skeletons alive.
    s.hero(rad).destroy(sk2);
    s.advance(700.ms());
    s.observe(ally).attack_damage.assert_eq(62);
    s.hero(rad).destroy(troll);
    s.advance(200.ms());
    s.observe(sk0).alive.assert_true();
    s.observe(sk1).alive.assert_true();
}

/// Live Dota 7029: Rank-1 Raise Dead Skeleton Warriors have `11..13` base attack damage (`12` avg)
/// plus `3 * 2 = 6` Hill Troll Rally damage = **`18`** average attack damage (NOT `19`).
#[test]
#[ignore = "pv3 RED: Rank-1 Raise Dead Skeleton Warrior avg attack damage is 18 (12 base + 6 Rally) on live 7029 (act attack_damage=18); dotaoss SOFT adds bogus +1 damage (got 19)"]
fn dark_troll_warlord_skeleton_warrior_attack_damage_is_18_with_rally() {
    let (mut s, [doom, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::DEVOUR, 4)
            .at(ARENA_WEST),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(2200)),
    ])
    .passive()
    .build();

    let food = s.spawn_demo_neutral_at(doom, NeutralKind::DarkTrollWarlord, arena_offset(0, 120));
    s.unit(food).hold();
    s.hero(doom).cast_on(Ab::DEVOUR, food).until_cast();
    s.advance(100.ms());

    s.hero(doom)
        .cast(NeutralAbility::RaiseDead.id())
        .until_cast();
    s.advance(200.ms());
    let sk0 = s.summoned_by_template(doom, "npc_dota_dark_troll_warlord_skeleton_warrior", 0);
    let sk1 = s.summoned_by_template(doom, "npc_dota_dark_troll_warlord_skeleton_warrior", 1);
    let sk2 = s.summoned_by_template(doom, "npc_dota_dark_troll_warlord_skeleton_warrior", 2);
    for sk in [sk0, sk1, sk2] {
        s.unit(sk).hold();
    }
    s.advance(200.ms());

    // Control: Doom receives exact +6 Hill Troll Rally (82 -> 88) and Skeleton Warrior has 250 HP.
    s.observe(doom).attack_damage.assert_eq(88);
    s.observe(sk0).max_hp.assert_eq(250);

    // Probe: Skeleton Warrior base 11..13 (avg 12) + 6 Rally = exact 18 (dotaoss adds +1 -> 19).
    s.observe(sk0).attack_damage.assert_in(Interval::data(
        "Skeleton Warrior avg dmg = 12 + 3*2 Rally = 18",
        18..=18,
    ));
}

/// Doom Devour on Dark Troll Warlord inherits Raise Dead (`dark_troll_warlord_raise_dead`) and
/// spawns 3 Skeleton Warriors granting +6 Hill Troll Rally damage to Doom.
#[test]
fn dark_troll_warlord_doom_devour_inherits_raise_dead() {
    let (mut s, [doom, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::DEVOUR, 4)
            .at(ARENA_WEST),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(2200)),
    ])
    .passive()
    .build();

    let food = s.spawn_demo_neutral_at(doom, NeutralKind::DarkTrollWarlord, arena_offset(0, 120));
    s.unit(food).hold();
    // L7 Doom base avg attack damage is 82.
    s.observe(doom).attack_damage.assert_eq(82);
    s.hero(doom).cast_on(Ab::DEVOUR, food).until_cast();
    s.advance(100.ms());

    s.hero(doom)
        .cast(NeutralAbility::RaiseDead.id())
        .until_cast();
    s.advance(200.ms());
    let sk0 = s.summoned_by_template(doom, "npc_dota_dark_troll_warlord_skeleton_warrior", 0);
    let sk1 = s.summoned_by_template(doom, "npc_dota_dark_troll_warlord_skeleton_warrior", 1);
    let sk2 = s.summoned_by_template(doom, "npc_dota_dark_troll_warlord_skeleton_warrior", 2);
    for sk in [sk0, sk1, sk2] {
        s.unit(sk).hold();
    }
    s.advance(200.ms());
    s.observe(doom).attack_damage.assert_eq(88);
}
