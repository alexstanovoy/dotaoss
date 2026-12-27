//! DotaOSS-only view, `effect_stat`, and `at_game_time` checks for Dark Troll Warlord /
//! Skeleton Warrior / Hill Troll Rally (Dota 7.42a build 7029).

use dotaoss_core::{Laying, NeutralAbility, NeutralKind, effect_stat};
use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spell_fx;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset};

#[test]
#[ignore = "pv3 RED: modifier_hill_troll_rally adds +2 attack damage per skeleton on live 7029 (Some(2)); dotaoss effect_stat returns None"]
fn hill_troll_rally_has_a_stat_row_for_its_two_damage() {
    // Live Dota 7029: `modifier_hill_troll_rally` adds +2 attack damage per nearby Skeleton Warrior.
    let laying = Laying::unbonused(0).with_neutral(NeutralAbility::Rally, 1);
    let row = effect_stat(spell_fx(NeutralAbility::Rally), &laying);
    assert_eq!(row.map(|s| s.delta.damage), Some(2));
}

#[test]
#[ignore = "pv3 RED: Rank-2 Raise Dead Skeleton Warriors have 275 max HP on live 7029 (neutral_upgrade stays rank 1); dotaoss SOFT double-scales neutral_upgrade +60 and skeleton_health +25 (got 335)"]
fn dark_troll_warlord_raise_dead_at_15_min_skeleton_hp_is_275() {
    // Live Dota 7029 (`neutral_upgrade` rank 2 at 15:00): rank-2 `dark_troll_warlord_raise_dead`
    // spawns Skeleton Warriors with `275` max HP (`skeleton_health = 275`; `neutral_upgrade` on
    // the skeleton stays at level 1 and does NOT add another +60 HP on top -> NOT `335` HP).
    let (mut s, [doom, _foe]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::DEVOUR, 4)
            .at(ARENA_WEST),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(2200)),
    ])
    .at_game_time(15 * 60 + 5)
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
    s.unit(sk0).hold();
    s.advance(100.ms());

    // Live Dota 7029: 275 max HP (dotaoss double-scales neutral_upgrade +60 AND +25 = 335).
    s.observe(sk0).max_hp.assert_eq(275);
}
