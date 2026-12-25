//! What the client is told about Shadow Shaman: the reach of his abilities. `observe()` does not
//! see it, so every value below was read off live Dota 7029 (`GetEffectiveCastRange`).

use dotaoss_scenarios::helpers::prelude::*;

#[test]
#[ignore = "pv3 RED: the reach told of Shackles leaves out the 150 its Scepter adds: live 600, \
            Rust 450"]
fn shackles_reach_grows_by_150_with_the_scepter() {
    let reach = |shaman: Seat| {
        let (s, [shaman, _]) = duel(
            shaman.level(7).learn(Ab::SHACKLES, 1),
            dire(Hero::SVEN, 600),
        );
        s.view(shaman).ability_range(Ab::SHACKLES)
    };
    assert_eq!(reach(Seat::rad(Hero::SHADOW_SHAMAN)), 450);
    assert_eq!(reach(Seat::rad(Hero::SHADOW_SHAMAN).scepter()), 600);
}

#[test]
#[ignore = "pv3 RED: Fowl Play spawns 3 chicken illusions beside Shadow Shaman in live Dota 7029 (total_chickens=3 illusions), whereas dotaoss subtracts 1 and spawns only 2"]
fn fowl_play_spawns_three_chicken_illusions() {
    use dotaoss_proto::DamageKind;

    // Live Dota 7029: Fowl Play spawns 3 chicken illusions beside Shadow Shaman (total_chickens = 3
    // illusions, verified at L1/L6/L18/L24/L30). dotaoss subtracts 1 and spawns only 2 illusions.
    let (mut s, [ss, _foe]) = duel(
        Seat::rad(Hero::SHADOW_SHAMAN).level(1),
        dire(Hero::SVEN, 600),
    );
    s.hero(ss).damage(1000, DamageKind::Pure);
    s.wait_effect(ss, Ef::FOWL_PLAY_CHICKEN);
    s.advance(150.ms());
    // Control: Fowl Play saved Shadow Shaman and hexed him.
    s.observe(ss).alive.assert_true();
    s.observe(ss).hexed.assert_true();
    let illusions = s.illusions_of(ss).len();
    assert_eq!(illusions, 3);
}
