//! Legacy Legion Commander scenarios that cannot be exported to Dota 7.42a VScript yet:
//! - Ability Draft (`TestServer::builder().ability_draft(...)`) — not supported by VScript oracle.
//! - Alchemist Scepter synthesis + fixed-respawn death persistence (kept intact from original `legion_commander.rs`).

use dotaoss_proto::{AbilityId as Ab, DraftedKit, EffectId as Ef, HeroId, ItemId, SlotId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_EAST, ARENA_WEST, DurationExt, Seat, TestServer, without_handles};

use dotaoss_scenarios::helpers::{pudge_kit, rad};

#[test]
fn legion_commander_abilities_work_on_non_lc_body_ability_draft_and_deterministic() {
    let run = || {
        let kits = vec![
            DraftedKit::new(
                SlotId::of::<0>(),
                vec![
                    Ab::OVERWHELMING_ODDS,
                    Ab::WARCRY,
                    Ab::OUTFIGHT_THEM,
                    Ab::GODS_STRENGTH,
                ],
            ),
            pudge_kit(1),
        ];
        let (mut s, [sven, foe]) = TestServer::builder()
            .arena_defaults()
            .seed(7)
            .ability_draft(kits)
            .seats([
                rad(HeroId::SVEN, 10, &[(Ab::OVERWHELMING_ODDS, 4)]).at(ARENA_WEST),
                Seat::dire(HeroId::PUDGE).east(150).item(ItemId::LOTUS_ORB),
            ])
            .build();
        let (hp_before, armor_before) = (s.view(foe).hp, s.view(sven).armor);
        s.hero(sven).cast(Ab::OVERWHELMING_ODDS).until_hit();
        assert!(s.view(foe).hp < hp_before && s.view(sven).armor > armor_before);
        without_handles(s.view_of(sven).as_view())
    };
    assert_eq!(run(), run());
}

#[test]
fn duel_victory_and_scepter_synthesis_persist_through_death_and_aegis() {
    let (mut s, [lc, cm]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(6)
            .learn(Ab::DUEL, 1),
        Seat::dire(HeroId::CRYSTAL_MAIDEN).east(120).level(1),
    ])
    .fixed_respawn(1.s())
    .build();
    s.hero(cm).set_pools(1, 0);
    s.hero(lc)
        .cast_on(Ab::DUEL, cm)
        .until_effect(lc, Ef::DUEL_DAMAGE_BOOST);

    s.hero(lc).item(ItemId::AEGIS);
    s.hero(cm).respawn();
    s.hero(cm).destroy(lc);
    s.wait_until(8.s(), "Aegis reincarnates LC", |s| s.is_alive(lc));
    s.expect_effect(lc, Ef::DUEL_DAMAGE_BOOST);

    s.hero(cm).destroy(lc);
    s.wait_for_respawn(lc, 3.s());
    s.expect_effect(lc, Ef::DUEL_DAMAGE_BOOST);

    let (mut sa, [alc, axe, dire]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).item("item_ultimate_scepter"),
        Seat::rad(HeroId::AXE).east(120),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .fixed_respawn(1.s())
    .build();
    sa.hero(alc)
        .use_item_on("item_ultimate_scepter", axe)
        .until_effect(alc, Ef::ALCHEMIST_SCEPTER_SYNTH);
    sa.hero(dire).destroy(alc);
    sa.wait_for_respawn(alc, 3.s());
    sa.expect_effect(alc, Ef::ALCHEMIST_SCEPTER_SYNTH);
}
