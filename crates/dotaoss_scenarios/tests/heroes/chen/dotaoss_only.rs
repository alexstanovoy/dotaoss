//! What the client is told about Chen: a persuaded creep's bar and the reach of his casts.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilitySlot, Order, OutgoingOrder, RejectReason, Target};
use dotaoss_scenarios::helpers::prelude::*;

use super::{me, persuade, pudge_at};
use dotaoss_core::effect_def;
use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::HeroId as Hero;
use dotaoss_proto::ItemId as Item;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::TestServer;

#[test]
fn persuaded_creep_shows_its_neutral_upgrade() {
    let (mut s, [chen]) = arena_of([me().level(10).learn(Ab::HOLY_PERSUASION, 4).passive()]);
    let creep = s.spawn_demo_neutral_at(chen, NeutralKind::CentaurKhan, arena_east(300));
    assert!(
        s.view(chen)
            .visible_abilities()
            .any(|a| a.id == Ab::HOLY_PERSUASION)
    );
    persuade(&mut s, chen, creep);
    let shown = s.unit_view(creep);
    let keys: Vec<_> = shown
        .visible_abilities()
        .map(|a| a.id.key().unwrap_or_default())
        .collect();
    assert_eq!(
        keys,
        ["centaur_khan_war_stomp", "neutral_upgrade", "chen_anoint"]
    );
}

/// Read off live Dota with `GetAbilityByIndex`: the fourth slot of a convert is kept for Anoint, with
/// an empty slot before it on a creep of two abilities. Four abilities leave it the fifth.
#[test]
fn anoint_stands_in_the_fourth_slot_or_behind_four_abilities() {
    for (kind, slot) in [
        (NeutralKind::CentaurKhan, 3),
        (NeutralKind::MudGolem, 3),
        (NeutralKind::ForestTrollHighPriest, 4),
    ] {
        let (mut s, [chen]) = arena_of([me().level(10).learn(Ab::HOLY_PERSUASION, 4).passive()]);
        let creep = s.spawn_demo_neutral_at(chen, kind, arena_east(300));
        let stands = |s: &TestServer, id| {
            let shown = s.unit_view(creep);
            shown.abilities.iter().position(|a| a.id == id)
        };
        persuade(&mut s, chen, creep);
        assert_eq!(stands(&s, Ab::ANOINT), Some(slot), "{kind:?}");

        // Martyrdom takes the button of the creep that is Anointed.
        s.unit(creep).cast(Ab::ANOINT);
        s.advance(200.ms());
        assert_eq!(stands(&s, Ab::ANOINT), None, "{kind:?}");
        assert_eq!(stands(&s, Ab::MARTYRDOM), Some(slot), "{kind:?}");
    }
}

/// Two converts of Chen, the first of them Anointed, and an order for its Martyrdom on a far enemy.
fn two_converts() -> (TestServer, [UnitHandle; 2], Order) {
    let (mut s, [chen, foe]) = arena_of([
        me().level(10).learn(Ab::HOLY_PERSUASION, 4).passive(),
        pudge_at(2500).passive(),
    ]);
    let converts = [300, 400].map(|east| {
        let creep = s.spawn_demo_neutral_at(chen, NeutralKind::CentaurKhan, arena_east(east));
        persuade(&mut s, chen, creep);
        creep
    });
    s.unit(converts[0]).cast(Ab::ANOINT);
    s.advance(200.ms());
    let foe = s.entity_of(chen, foe).expect("the enemy is in sight");
    let martyrdom = Order::Cast {
        slot: AbilitySlot::of::<3>(),
        target: Target::Unit(foe),
    };
    (s, converts, martyrdom)
}

/// Anoint takes the slot of Martyrdom on a Zealot once Chen anoints another creep. The old Zealot, on
/// its way to a target of Martyrdom, does not anoint itself again.
#[test]
fn a_zealot_on_its_way_to_martyrdom_drops_the_order_when_chen_anoints_another() {
    let (mut s, [first, second], martyrdom) = two_converts();
    s.unit(first).order(martyrdom);
    s.advance(200.ms());
    s.unit(second).cast(Ab::ANOINT);
    s.advance(8.s());

    let stands = |creep, id| {
        let shown = s.unit_view(creep);
        shown.abilities.iter().any(|held| held.id == id)
    };
    assert!(stands(first, Ab::ANOINT));
    assert!(stands(second, Ab::MARTYRDOM));
}

#[test]
fn a_queued_martyrdom_is_refused_as_an_empty_slot_when_chen_anoints_another() {
    let (mut s, [first, second], martyrdom) = two_converts();
    s.unit(first).move_to(arena_east(600));
    s.unit(first).order_queued(martyrdom);
    s.unit(second).cast(Ab::ANOINT);
    let nobody: [&[OutgoingOrder]; 2] = [&[], &[]];
    let refused: Vec<_> = (0..60)
        .flat_map(|_| s.step_orders_raw(&nobody).swap_remove(0))
        .collect();
    assert_eq!(refused, [RejectReason::EmptySlot]);
}

/// The Zealot that Chen starts with has no ability of its own, so three empty slots stand before it.
#[test]
fn the_first_zealot_has_martyrdom_in_the_fourth_slot() {
    let (mut s, [chen]) = arena_of([me().level(1).passive()]);
    s.advance(100.ms());
    let martyrdom = |id| id == Ab::MARTYRDOM;
    let zealot = s.require_unit(chen, |u| u.abilities.iter().any(|a| martyrdom(a.id)));
    let shown = s.unit_view(zealot);
    let stands = shown.abilities.iter().position(|a| martyrdom(a.id));
    assert_eq!(stands, Some(3));
}

fn bar_of(s: &TestServer, creep: UnitHandle) -> Vec<Option<&'static str>> {
    let shown = s.unit_view(creep);
    shown.abilities.iter().map(|held| held.id.key()).collect()
}

/// A neutral creep, or one of the lane, that Chen persuades, with Enchantress and Lifestealer against
/// him. Answers with the bar it had before as well.
fn a_convert_among_enemies(
    kind: Option<NeutralKind>,
) -> (
    TestServer,
    [SeatHandle; 2],
    UnitHandle,
    Vec<Option<&'static str>>,
) {
    let (mut s, [chen, enchantress, ls]) = arena_of([
        me().level(12).learn(Ab::HOLY_PERSUASION, 4).passive(),
        Seat::dire(Hero::ENCHANTRESS)
            .east(500)
            .level(12)
            .learn(Ab::ENCHANT, 4)
            .passive(),
        Seat::dire(Hero::LIFE_STEALER)
            .east(400)
            .level(18)
            .learn(Ab::INFEST, 3)
            .passive(),
    ]);
    let creep = match kind {
        Some(kind) => s.spawn_demo_neutral_at(ls, kind, arena_east(300)),
        None => s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(300)),
    };
    s.advance(100.ms());
    let own = bar_of(&s, creep);
    persuade(&mut s, chen, creep);
    (s, [enchantress, ls], creep, own)
}

/// A creep that Chen has lost to another has its own abilities alone on the bar: Anoint takes its
/// slot and the empty ones before it along. Lifestealer then drives an Enchanted creep from inside,
/// with Consume behind its abilities; one under a Helm counts as a hero, and he only rides it.
#[test]
fn a_convert_that_chen_loses_keeps_no_trace_of_anoint_on_its_bar() {
    let takers = [
        None,
        Some("item_helm_of_the_dominator"),
        Some("item_helm_of_the_overlord"),
    ];
    for (kind, helm) in [Some(NeutralKind::CentaurKhan), None]
        .into_iter()
        .flat_map(|kind| takers.map(|helm| (kind, helm)))
    {
        let (mut s, [enchantress, ls], creep, own) = a_convert_among_enemies(kind);
        // Control: the convert has the button of Chen in the fourth slot.
        assert_eq!(bar_of(&s, creep).get(3), Some(&Some("chen_anoint")));

        let taker = s.hero(enchantress);
        if let Some(helm) = helm {
            taker.item(helm).use_item_on(helm, creep);
        } else {
            taker.cast_on(Ab::ENCHANT, creep).until_cast();
        }
        s.advance(300.ms());
        assert_eq!(bar_of(&s, creep), own, "{kind:?} taken by {helm:?}");

        s.hero(ls)
            .cast_on(Ab::INFEST, creep)
            .until_effect(ls, Ef::INFEST);
        s.advance(100.ms());
        if helm.is_none() {
            let ridden = [own, vec![Ab::CONSUME.key()]].concat();
            assert_eq!(bar_of(&s, creep), ridden, "{kind:?}");
            s.unit(creep).cast(Ab::CONSUME);
        } else {
            assert_eq!(bar_of(&s, creep), own, "{kind:?} under {helm:?}");
            s.hero(ls).cast(Ab::CONSUME);
        }
        s.advance(500.ms());
        assert!(!s.view(ls).has_effect(Ef::INFEST), "{kind:?} {helm:?}");
    }
}

#[test]
fn penitence_reach_includes_an_aether_lens() {
    let (mut s, [chen]) = arena_of([me().level(10).learn(Ab::PENITENCE, 1)]);
    assert_eq!(s.view(chen).ability(Ab::PENITENCE).range(), Some(800));
    s.hero(chen).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(s.view(chen).ability(Ab::PENITENCE).range(), Some(1000));
}

fn chen_against(foe: Seat, skills: &[(Ab, u8)], item: Item) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(Hero::CHEN)
            .level(18)
            .skills(skills)
            .item(item)
            .held()
            .no_auto_attack(),
        foe.held().no_auto_attack(),
    ])
    .build()
}

/// Bots and recordings know a buff by its name in Dota.
#[test]
#[ignore = "pv3 RED: Chen's buffs go by names Dota does not have"]
fn chens_buffs_go_by_their_names_in_dota() {
    let (mut s, [chen, _]) = chen_against(
        Seat::dire(Hero::SVEN).east(1500),
        &[(Ab::DIVINE_FAVOR, 4), (Ab::HAND_OF_GOD, 3)],
        Item::HEART,
    );
    s.hero(chen).cast_on(Ab::DIVINE_FAVOR, chen).until_cast();
    s.hero(chen).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(100.ms());
    let told: Vec<_> = s
        .view(chen)
        .effects
        .iter()
        .filter_map(|row| effect_def(row.id))
        .map(|def| def.key)
        .collect();

    for name in [
        "modifier_chen_divine_favor",
        "modifier_chen_divine_favor_armor_buff",
        "modifier_chen_hand_of_god_hot",
    ] {
        assert!(told.contains(&name), "no {name} on Chen among {told:?}");
    }
}
