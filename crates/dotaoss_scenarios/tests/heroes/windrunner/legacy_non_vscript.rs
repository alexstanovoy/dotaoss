//! Legacy non-VScript coverage preserved from the previous suite: Scepter Tailwind stacks from
//! attacking towers. These scenarios use fog of war, Ability Draft, buildings or gold, which the
//! live VScript oracle (`dota_all_vision 1`, fixed hero kits) cannot replay, so they run in dotaoss
//! only.

use dotaoss_scenarios::helpers::prelude::*;

fn me() -> Seat {
    Seat::rad(Hero::WINDRUNNER)
}

/// S10-05: Windranger Scepter Tailwind grants stacks when attacking enemy towers.
#[test]
fn windranger_scepter_tailwind_grants_stacks_attacking_enemy_towers() {
    let (mut s, [wr, _axe]) = arena_of([me().scepter(), axe_at(3000).passive()]);
    let tower = s.nearest_tower(wr, Team::Dire, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(wr).at(east(tower_pos, -400)).hold();

    let hp0 = s.unit_view(tower).hp;
    s.hero(wr).attack(tower);
    s.wait_until(2.s(), "Windranger attacks enemy tower", |s| {
        s.unit_view(tower).hp < hp0
    });
    s.expect_effect(wr, Ef::TAILWIND);
}
