//! What the client is told of Caduceus beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_core::{Laying, effect_stat};
use dotaoss_proto::{EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, ability, item};

/// The modifiers of Caduceus told on a hero, in order.
fn told(s: &TestServer, seat: SeatHandle) -> Vec<&'static str> {
    s.view(seat)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("caduceus"))
        .collect()
}

#[test]
#[ignore = "pv3 RED: the wait before the next strike of Caduceus at an enemy is not told: live Dota 7029 shows modifier_item_caduceus_enemy_cooldown for 8 s on its owner, dotaoss nothing"]
fn caduceus_shows_the_wait_before_its_next_strike_at_an_enemy() {
    let (mut s, [lina, sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .learn(ability("lina_laguna_blade"), 1)
            .item("item_caduceus"),
        Seat::dire(HeroId::SVEN).item("item_heart").east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(lina)
        .cast_on(ability("lina_laguna_blade"), sven)
        .until_cast();
    s.advance(1.s());
    // Control: the strike.
    s.observe(sven).alive.assert_true();
    assert_eq!(told(&s, lina), ["modifier_item_caduceus_enemy_cooldown"]);
}

/// The change of move and attack speed `effect` has a row for, as Caduceus lays it.
fn row(effect: Ef) -> Option<(i32, i32)> {
    let item = item("item_caduceus");
    let laying = Laying::unbonused(0).with_item(item, 1, 0);
    effect_stat(effect, &laying)
        .map(|stat| (stat.delta.move_speed_bp, stat.delta.attack_speed.into()))
}

/// Live: "Movement slowed by 40%".
#[test]
fn the_slow_of_caduceus_has_a_row_for_its_tooltip() {
    assert_eq!(row(Ef::CADUCEUS_SLOW), Some((-4000, 0)));
}

/// Live: "Movement speed increased by 20%".
#[test]
fn the_haste_of_caduceus_has_a_row_for_its_tooltip() {
    assert_eq!(row(Ef::CADUCEUS_HASTE), Some((2000, 0)));
}
#[test]
#[ignore = "pv3 RED: Caduceus ally-heal cooldown is tracked internally without a client-visible modifier_item_caduceus_ally_cooldown row (live: 8s row; dotaoss: none)"]
fn caduceus_shows_the_wait_before_its_next_heal_of_an_ally() {
    // Live Dota 7029 (`FindAllModifiers`): casting an allied spell (Ogre Bloodlust) puts
    // `modifier_item_caduceus_ally_cooldown` (8.0s) on the Caduceus carrier.
    let (mut s, [ogre, ally]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(1)
            .learn(ability("ogre_magi_bloodlust"), 1)
            .item("item_caduceus"),
        Seat::rad(HeroId::LION).east(200),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(ogre)
        .cast_on(ability("ogre_magi_bloodlust"), ally)
        .until_cast();
    s.advance(200.ms());
    // Control: the ally received Caduceus haste.
    assert!(
        s.view(ally)
            .effects
            .iter()
            .any(|row| row.id == Ef::CADUCEUS_HASTE)
    );
    assert_eq!(told(&s, ogre), ["modifier_item_caduceus_ally_cooldown"]);
}

#[test]
#[ignore = "pv3 RED: Caduceus ItemView.range omits Aether Lens +200 (live: 750; dotaoss: 550)"]
fn caduceus_told_reach_includes_aether_lens() {
    // Live Dota 7029 (`GetEffectiveCastRange`): Caduceus bare cast range is 550 (ally) / 850 (enemy),
    // and with Aether Lens (+200) becomes 750 / 1050.
    let (mut s, [ogre, _]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI).item("item_caduceus"),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();
    assert_eq!(s.view(ogre).item("item_caduceus").range().unwrap(), 550);
    s.hero(ogre).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(ogre).item("item_caduceus").range().unwrap(), 750);
}
