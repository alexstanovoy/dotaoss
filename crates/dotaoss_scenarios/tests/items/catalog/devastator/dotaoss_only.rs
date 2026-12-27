//! What the client is told of Parasma beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

/// The modifiers told on a hero, in order.
fn told(s: &TestServer, seat: SeatHandle) -> Vec<&'static str> {
    s.view(seat)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .collect()
}

#[test]
#[ignore = "pv3 RED: the two debuffs of Parasma are told under names no tooltip has: live Dota 7029 shows modifier_item_witch_blade_slow and modifier_devastator_debuff, dotaoss modifier_item_devastator_reduce_magic_resistance and modifier_item_devastator_slow"]
fn the_debuffs_of_parasma_go_by_the_names_their_tooltips_have() {
    let (mut s, [lina, sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_devastator"),
        Seat::dire(HeroId::SVEN).item("item_heart").east(400),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(lina).attack(sven).until_hit_on(sven);
    s.hero(lina).stop();
    s.advance(100.ms());
    s.observe(sven).alive.assert_true();
    let mut debuffs = told(&s, sven);
    debuffs.sort_unstable();
    assert_eq!(
        debuffs,
        [
            "modifier_devastator_debuff",
            "modifier_item_witch_blade_slow"
        ]
    );
}

#[test]
#[ignore = "pv3 RED: Parasma debuffs have no effect_stat tooltip rows (live: -25% move speed slow on modifier_item_witch_blade_slow and -15% magic resistance; dotaoss: (None, None))"]
fn parasma_debuffs_tell_their_slow_and_magic_resistance_numbers() {
    use dotaoss_core::{Laying, effect_stat};
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_testkit::item;

    let laying = Laying::unbonused(0).with_item(item("item_devastator"), 1, 0);
    // Live Dota 7029 Parasma applies `modifier_item_witch_blade_slow` (-25% MS) alongside
    // `modifier_devastator_debuff` (-15% MR).
    let slow = effect_stat(Ef::WITCH_BLADE_SLOW, &laying).map(|stat| stat.delta.move_speed_bp);
    let mr =
        effect_stat(Ef::DEVASTATOR_MAGIC_RESIST, &laying).map(|stat| stat.delta.magic_resist_pct);
    assert_eq!((slow, mr), (Some(-2500), Some(-15)));
}
