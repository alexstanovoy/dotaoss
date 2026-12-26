//! What the client is told about Techies: their bar while the Tazer runs and the reach of their casts.

use dotaoss_scenarios::helpers::prelude::*;

use super::me;

#[test]
fn detonate_takes_the_tazers_slot_while_it_runs() {
    let (mut s, [tech]) = arena_of([me().level(12).learn(Ab::REACTIVE_TAZER, 4)]);
    let bar = |s: &TestServer| -> Vec<Ab> {
        let hero = s.view(tech);
        let shown = hero.abilities.iter().filter(|a| a.visible());
        shown.map(|a| a.id).collect()
    };
    let around = |second| [Ab::STICKY_BOMB, second, Ab::BLAST_OFF, Ab::PROXIMITY_MINES];
    assert_eq!(bar(&s), around(Ab::REACTIVE_TAZER));

    s.hero(tech).cast_on(Ab::REACTIVE_TAZER, tech).until_cast();
    s.advance(1.s());
    assert_eq!(bar(&s), around(Ab::REACTIVE_TAZER_STOP));
}

#[test]
#[ignore = "pv3 RED: the told reach of the Minefield Sign is that of its KV: live 150, dotaoss 10"]
fn minefield_sign_tells_its_150_reach() {
    let (s, [tech]) = arena_of([me().level(12).learn(Ab::STICKY_BOMB, 1).scepter()]);
    assert_eq!(s.view(tech).ability(Ab::STICKY_BOMB).range(), Some(1000));
    assert_eq!(s.view(tech).ability(Ab::MINEFIELD_SIGN).range(), Some(150));
}

/// The replay reads no gold, so the barrel's bounty is checked here alone.
#[test]
fn a_destroyed_mad_barrel_pays_ten_gold() {
    let (mut s, [tech, axe]) = arena_of([
        me().level(12).shard().disarmed(),
        Seat::dire(Hero::AXE)
            .east(220)
            .items(["item_gem", "item_moon_shard"]),
    ]);
    s.hero(tech)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, arena_east(120))
        .until_cast();
    let barrel = s.summoned(
        tech,
        Ab::MUTUALLY_ASSURED_DESTRUCTION,
        "npc_dota_techies_innate_mine",
        0,
    );
    s.advance(1.2.s());
    let before = s.player(axe).gold();
    s.hero(axe).attack(barrel);
    s.wait_for_death(barrel, 4.s());
    assert_eq!(s.player(axe).gold() - before, 10);
}

#[test]
fn techies_shard_ability_bar_order_and_focused_detonate_swap() {
    // Live Dota 7029: with Aghanim's Shard and no barrel planted, the ability bar has 5 visible
    // buttons in order `[Sticky Bomb, Reactive Tazer, Blast Off!, M.A.D., Proximity Mines]`
    // (`Focused Detonate` hidden). Once a barrel is planted, `Focused Detonate` swaps into
    // M.A.D.'s 4th slot while keeping 5 visible buttons.
    let (mut s, [tech, _foe]) = arena_of([
        me().level(12).shard().skills(&[
            (Ab::STICKY_BOMB, 1),
            (Ab::REACTIVE_TAZER, 1),
            (Ab::BLAST_OFF, 1),
            (Ab::PROXIMITY_MINES, 1),
        ]),
        Seat::dire(Hero::AXE).east(900),
    ]);
    let bar = |s: &TestServer| -> Vec<Ab> {
        s.view(tech)
            .abilities
            .iter()
            .filter(|a| a.visible())
            .map(|a| a.id)
            .collect()
    };
    assert_eq!(
        bar(&s),
        [
            Ab::STICKY_BOMB,
            Ab::REACTIVE_TAZER,
            Ab::BLAST_OFF,
            Ab::MUTUALLY_ASSURED_DESTRUCTION,
            Ab::PROXIMITY_MINES,
        ]
    );

    s.hero(tech)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, arena_east(120))
        .until_cast();
    s.advance(100.ms());
    assert_eq!(
        bar(&s),
        [
            Ab::STICKY_BOMB,
            Ab::REACTIVE_TAZER,
            Ab::BLAST_OFF,
            Ab::FOCUSED_DETONATE,
            Ab::PROXIMITY_MINES,
        ]
    );
}
