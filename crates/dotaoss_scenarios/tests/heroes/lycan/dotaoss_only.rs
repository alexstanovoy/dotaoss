//! What the client is told about Lycan: his wolves' bar and the mark of his pack.

use dotaoss_core::effect_def;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, UnitSnap, arena_east};

use super::WOLF_KEYS;

/// The bar of a rank 4 wolf: the shown abilities in slot order.
fn wolf_bar(lycan: Seat) -> Vec<&'static str> {
    let (mut s, [lycan]) = TestServer::arena([lycan]).build();
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    s.advance(300.ms());
    let wolf = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    let wolf = s.unit_view(wolf);
    let shown = wolf.visible_abilities();
    shown.map(|a| a.id.key().unwrap_or_default()).collect()
}

fn lycan() -> Seat {
    Seat::rad(HeroId::LYCAN)
        .level(12)
        .learn(Ab::SUMMON_WOLVES, 4)
        .passive()
}

#[test]
fn a_wolf_hides_hightail_without_a_shard() {
    let bar = wolf_bar(lycan());
    assert_eq!(
        bar[..2],
        [
            "lycan_summon_wolves_invisibility",
            "lycan_summon_wolves_critical_strike"
        ],
        "its own two abilities are in order"
    );
    assert_eq!(bar.len(), 2);
}

#[test]
fn hightail_takes_a_wolfs_first_slot_with_a_shard() {
    let bar = wolf_bar(lycan().shard());
    assert_eq!(bar.len(), 3, "the Shard adds one button");
    assert_eq!(bar[0], "lycan_summon_wolves_hightail");
}

/// Live 7029 keeps one mark on a victim and counts the pack members that hit it in the last 6 s.
#[test]
fn pack_hunter_counts_its_hunters_in_one_mark() {
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(12)
            .learn(Ab::SUMMON_WOLVES, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(700)
            .items(["item_heart"; 2])
            .passive(),
    ])
    .build();
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let [wolf, idle] = [0, 1].map(|n| s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], n));
    for wolf in [wolf, idle] {
        s.unit(wolf).at(arena_east(-300)).hold();
    }
    let marks = |s: &TestServer| s.view(foe).effect_count(Ef::PACK_HUNTER_MARKED);
    s.hero(foe).at(arena_east(120));
    s.hero(lycan).attack(foe).until_hit();
    s.hero(lycan).stop();
    s.advance(100.ms());
    assert_eq!(marks(&s), 1);

    s.unit(wolf)
        .at(arena_east(240))
        .attack(foe)
        .until_hit_on(foe);
    s.advance(100.ms());
    let count = s.view(foe).effect_stacks(Ef::PACK_HUNTER_MARKED);
    assert_eq!((marks(&s), count), (1, Some(2)));
}

/// The name Dota's clients know `effect` by, as the row of it that `unit` wears tells.
fn told_name(unit: UnitSnap<'_>, effect: Ef) -> Option<&'static str> {
    let row = unit.effect(effect)?;
    effect_def(row.id).map(|def| def.key)
}

#[test]
#[ignore = "pv3 RED: A wolf's Cripple goes by the name of the ability's own passive"]
fn a_wolfs_cripple_has_the_name_of_dota() {
    let (mut s, [lycan, foe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(8)
            .learn(Ab::SUMMON_WOLVES, 4),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(20)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    for nth in 0..2 {
        let wolf = s.summoned(lycan, Ab::SUMMON_WOLVES, "npc_dota_lycan_wolf4", nth);
        s.unit(wolf).attack(foe);
    }
    // 20% a bite, about two bites a second.
    s.wait_until(40.s(), "a wolf cripples", |s| {
        s.view(foe).has_effect(Ef::LYCAN_WOLF_CRIPPLE)
    });
    assert_eq!(
        told_name(*s.view(foe), Ef::LYCAN_WOLF_CRIPPLE),
        Some("modifier_lycan_summon_wolves_crit_maim")
    );
}
