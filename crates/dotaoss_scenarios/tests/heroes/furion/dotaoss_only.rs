//! What the client is told about Nature's Prophet: cast reach, Shard ability visibility, and
//! Curse of the Oldgrowth debuff folding.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
#[ignore = "pv3 RED: Sprout's told reach stays at its first rank's: live 625/700/775/850 by rank, dotaoss 625 at every rank"]
fn sprout_reach_grows_with_its_rank() {
    let (mut s, [furion]) = TestServer::arena([Seat::rad(HeroId::FURION).level(20)]).build();
    let mut told = Vec::new();
    for _ in 0..4 {
        s.hero(furion).learn(Ab::SPROUT, 1);
        s.advance(100.ms());
        told.push(s.view(furion).ability(Ab::SPROUT).range());
    }
    assert_eq!(told[0], Some(625), "rank 1 is told right");
    assert_eq!(told, [625, 700, 775, 850].map(Some));
}

#[test]
fn curse_of_the_forest_is_hidden_until_shard_is_held() {
    // Live Dota 7029 (`GetAbilityByIndex(3)`): `furion_curse_of_the_forest` has `IsHidden() == true`
    // without Aghanim's Shard and `IsHidden() == false` once Shard is granted.
    let (mut s, [furion]) = TestServer::arena([Seat::rad(HeroId::FURION).level(10)]).build();
    s.advance(100.ms());
    let visible_bar = |s: &TestServer| {
        let mut bar = s.view(furion).ability_bar();
        bar.retain(|&spell| spell != Ab::EMPTY);
        bar
    };
    assert_eq!(
        visible_bar(&s),
        [
            Ab::SPROUT,
            Ab::TELEPORTATION,
            Ab::FORCE_OF_NATURE,
            Ab::WRATH_OF_NATURE,
        ],
        "Curse of the Oldgrowth must stay hidden before Shard"
    );
    // Control: once Shard is held, the ability appears on the bar.
    s.hero(furion).shard();
    s.advance(100.ms());
    assert_eq!(
        visible_bar(&s),
        [
            Ab::SPROUT,
            Ab::TELEPORTATION,
            Ab::FORCE_OF_NATURE,
            Ab::CURSE_OF_THE_FOREST,
            Ab::WRATH_OF_NATURE,
        ],
        "Curse of the Oldgrowth appears once Shard is held"
    );
}

#[test]
#[ignore = "pv3 RED: Curse of the Oldgrowth projects a separate visible debuff row per attacker instead of folding Prophet and Treant hits into one row: live 1, dotaoss 2"]
fn curse_of_the_forest_folds_prophet_and_treant_hits_into_one_debuff_row() {
    // Live Dota 7029: when Nature's Prophet and 2 Treants strike the same target, the HUD shows
    // one visible `modifier_furion_curse_of_the_forest` row (per-attacker instances are hidden).
    let (mut s, [np, pudge]) = TestServer::arena([
        Seat::rad(HeroId::FURION)
            .level(10)
            .skills(&[(Ab::SPROUT, 1), (Ab::FORCE_OF_NATURE, 2)])
            .shard(),
        Seat::dire(HeroId::PUDGE).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(np).cast_on(Ab::SPROUT, arena_east(120)).until_cast();
    s.hero(np)
        .cast_on(Ab::FORCE_OF_NATURE, arena_east(120))
        .until_cast();
    let t0 = s.summoned(np, Ab::FORCE_OF_NATURE, "npc_dota_furion_treant", 0);
    let t1 = s.summoned(np, Ab::FORCE_OF_NATURE, "npc_dota_furion_treant", 1);

    // Control: a single Prophet hit lays one Curse row.
    s.hero(np).attack(pudge).until_hit_on(pudge);
    s.hero(np).hold();
    let curse_rows = |s: &TestServer| {
        s.view(pudge)
            .effects
            .iter()
            .filter(|e| e.id == Ef::CURSE_OF_THE_FOREST)
            .count()
    };
    assert_eq!(curse_rows(&s), 1);

    // Two Treants also hit Pudge within the 5s window -> still one visible Curse row.
    s.unit(t0).attack(pudge).until_hit_on(pudge);
    s.unit(t0).hold();
    s.unit(t1).attack(pudge).until_hit_on(pudge);
    s.unit(t1).hold();
    assert_eq!(curse_rows(&s), 1);
}
