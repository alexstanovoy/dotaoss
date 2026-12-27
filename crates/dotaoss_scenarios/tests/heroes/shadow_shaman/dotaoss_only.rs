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

/// Live Dota 7029: Fowl Play (`total_chickens = 3`) hexes Shadow Shaman himself into a chicken
/// and spawns 2 chicken illusions beside him (3 total chickens: 1 real hero + 2 illusions).
#[test]
fn fowl_play_spawns_two_chicken_illusions_and_hexes_shaman() {
    use dotaoss_proto::DamageKind;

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
    assert_eq!(illusions, 2);
}
