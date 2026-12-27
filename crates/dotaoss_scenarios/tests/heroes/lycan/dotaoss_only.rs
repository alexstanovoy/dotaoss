//! What the client is told about Lycan: his wolves' bar and the mark of his pack.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

use super::WOLF_KEYS;

/// The bar of a rank 4 wolf: the shown abilities in slot order.
fn wolf_bar(lycan: Seat) -> Vec<&'static str> {
    let (mut s, [lycan]) = TestServer::arena([lycan]).build();
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    s.advance(300.ms());
    let wolf = s.summoned(lycan, Ab::SUMMON_WOLVES, WOLF_KEYS[3], 0);
    let wolf = s.unit_view(wolf);
    let shown = wolf.abilities.iter().filter(|a| a.visible());
    shown.map(|a| a.id.key().unwrap_or_default()).collect()
}

fn lycan() -> Seat {
    Seat::rad(HeroId::LYCAN)
        .level(12)
        .learn(Ab::SUMMON_WOLVES, 4)
        .passive()
}

#[test]
#[ignore = "pv3 RED: a wolf shows Hightail without Aghanim's Shard: live [Invisibility, Cripple], dotaoss [Invisibility, Cripple, Hightail]"]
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
#[ignore = "pv3 RED: with Aghanim's Shard Hightail is told last: live [Hightail, Invisibility, Cripple], dotaoss [Invisibility, Cripple, Hightail]"]
fn hightail_takes_a_wolfs_first_slot_with_a_shard() {
    let bar = wolf_bar(lycan().shard());
    assert_eq!(bar.len(), 3, "the Shard adds one button");
    assert_eq!(bar[0], "lycan_summon_wolves_hightail");
}

/// Live 7029 keeps one mark on a victim and counts the pack members that hit it in the last 6 s.
#[test]
#[ignore = "pv3 RED: every member of the pack lays a mark of its own: after a hit of Lycan and one of a wolf live shows one mark counting 2, dotaoss two marks without a count"]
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
