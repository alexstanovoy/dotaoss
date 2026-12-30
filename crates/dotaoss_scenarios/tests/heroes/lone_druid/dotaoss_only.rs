//! What the client is told of Lone Druid beside live Dota 7.42a (`build 7029`): each expected
//! modifier name, stack count, duration, or stat row here was read directly off a dedicated build
//! 7029 server (`FindAllModifiers` + `GetName`/`GetStackCount`/`GetDuration`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

use super::ld_passive_vs_pudge;

/// Live Dota 7.42a (`build 7029`): during True Form's 1.933s transformation, Lone Druid wears
/// `modifier_lone_druid_true_form_transform` (dur=1.93), NOT `modifier_lone_druid_true_form`
/// (which is applied only once the transformation finishes, dur=25.00).
#[test]
#[ignore = "pv3 RED: True Form lays modifier_lone_druid_true_form immediately during the 1.933s transform: live 7029 mid-transform [modifier_lone_druid_true_form_transform], dotaoss [modifier_lone_druid_true_form]"]
fn true_form_transform_lays_the_transform_modifier_before_true_form() {
    let (mut s, [ld, _]) = ld_passive_vs_pudge(18, &[(Ab::LONE_DRUID_TRUE_FORM, 3)], 800);
    s.hero(ld).cast(Ab::LONE_DRUID_TRUE_FORM).until_cast();
    s.advance(500.ms());
    // Control: Lone Druid is stunned during the 1.933s transform in both engines.
    s.observe(ld).stunned.assert_true();
    let mid_keys: Vec<&str> = s
        .view(ld)
        .effects
        .iter()
        .filter_map(|e| e.id.key())
        .filter(|k| k.contains("true_form"))
        .collect();
    assert_eq!(mid_keys, ["modifier_lone_druid_true_form_transform"]);

    s.advance(2.s());
    let after_keys: Vec<&str> = s
        .view(ld)
        .effects
        .iter()
        .filter_map(|e| e.id.key())
        .filter(|k| k.contains("true_form"))
        .collect();
    assert_eq!(after_keys, ["modifier_lone_druid_true_form"]);
}

/// Live Dota 7.42a (`build 7029`): Entangle active on a hero lays `modifier_lone_druid_entangle_counter`
/// with `GetStackCount() == 2` and `GetDuration() == 10.00` so the client sees the 1..4 stack buildup
/// before the 5th stack roots.
#[test]
#[ignore = "pv3 RED: Entangle buildup hides its stack counter modifier before the 5th hit: live 7029 modifier_lone_druid_entangle_counter stacks=Some(Some(2)), dotaoss None"]
fn entangle_counter_is_told_as_a_counted_modifier_before_the_fifth_hit() {
    let (mut s, [ld, foe]) = ld_passive_vs_pudge(7, &[(Ab::LONE_DRUID_ENTANGLE, 4)], 350);
    s.hero(ld)
        .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(350))
        .until_cast();
    s.advance(200.ms());
    // Control: Druid receives his own empower buff, and foe is not yet rooted (2 of 5 stacks).
    assert!(s.view(ld).has_effect(Ef::LONE_DRUID_ENTANGLE_BUFF));
    s.observe(foe).rooted.assert_false();

    let foe_view = s.view(foe);
    let counter = foe_view
        .effects
        .iter()
        .find(|e| e.id.key() == Some("modifier_lone_druid_entangle_counter"));
    assert_eq!(
        counter.map(|e| e.stacks),
        Some(Some(2)),
        "live Dota 7029 shows modifier_lone_druid_entangle_counter(st=2, dur=10.00)"
    );
}

/// Live Dota 7.42a (`build 7029`): Aghanim's Shard Savage Roar lays `modifier_lone_druid_rabid`
/// (dur=4.00) on Lone Druid and nearby allies, NOT `modifier_lone_druid_savage_roar`.
#[test]
#[ignore = "pv3 RED: Shard Savage Roar ally haste lays modifier_lone_druid_savage_roar instead of modifier_lone_druid_rabid: live 7029 [modifier_lone_druid_rabid] (control MS 319==319), dotaoss [modifier_lone_druid_savage_roar]"]
fn savage_roar_shard_lays_rabid_on_allies_not_savage_roar() {
    let (mut s, [ld, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(18)
            .learn(Ab::LONE_DRUID_SAVAGE_ROAR, 4)
            .shard(),
        Seat::rad(HeroId::LINA).east(150),
        Seat::dire(HeroId::AXE).east(1200),
    ])
    .passive()
    .build();

    s.hero(ld).cast(Ab::LONE_DRUID_SAVAGE_ROAR).until_cast();
    s.advance(150.ms());
    // Control: ally Lina received the +10% MS Shard haste in the simulation (290 * 1.10 = 319).
    s.observe(ally)
        .move_speed
        .assert_eq(dotaoss_proto::Fixed::from_int(319));
    let keys: Vec<&str> = s
        .view(ally)
        .effects
        .iter()
        .filter_map(|e| e.id.key())
        .filter(|k| k.contains("lone_druid"))
        .collect();
    assert_eq!(keys, ["modifier_lone_druid_rabid"]);
}

/// Dota 7.42a (`build 7029`, `npc_units.txt` `npc_dota_lone_druid_bear1`): Spirit Bear's ability
/// slots are `[return, entangle, savage_roar_bear, summon_druid, fetch, demolish, spirit_link]`
/// (with `summon_druid` in slot 4 — the D key — and `fetch` in slot 5 before `demolish` and
/// `spirit_link`). `dotaoss` puts `demolish` and `spirit_link` before `fetch` and appends
/// `summon_druid` at the very end.
#[test]
fn spirit_bear_ability_bar_matches_dota_slot_order() {
    let (mut s, [druid, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(18)
            .shard()
            .item("item_ultimate_scepter")
            .skills(&[
                (Ab::LONE_DRUID_ENTANGLE, 4),
                (Ab::LONE_DRUID_SPIRIT_LINK, 4),
                (Ab::LONE_DRUID_SAVAGE_ROAR, 4),
            ])
            .passive(),
        Seat::dire(HeroId::AXE).east(1200).passive(),
    ])
    .build();
    let bear = super::summon_bear_bound(&mut s, druid);
    s.unit(bear).shard();
    s.hero(druid).put_item("item_ultimate_scepter", bear);
    s.advance(400.ms());
    let shown: Vec<Ab> = s
        .unit_view(bear)
        .visible_abilities()
        .map(|a| a.id)
        .collect();
    assert_eq!(
        shown,
        [
            Ab::SPIRIT_BEAR_RETURN,
            Ab::SPIRIT_BEAR_ENTANGLE,
            Ab::SAVAGE_ROAR_BEAR,
            Ab::SPIRIT_BEAR_SUMMON_DRUID,
            Ab::SPIRIT_BEAR_FETCH,
            Ab::SPIRIT_BEAR_DEMOLISH,
            Ab::SPIRIT_BEAR_SPIRIT_LINK,
        ]
    );
}

#[test]
fn spirit_bear_loses_summon_druid_when_scepter_removed() {
    let (mut s, [druid, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(18)
            .item("item_ultimate_scepter")
            .skills(&[
                (Ab::LONE_DRUID_ENTANGLE, 4),
                (Ab::LONE_DRUID_SPIRIT_LINK, 4),
                (Ab::LONE_DRUID_SAVAGE_ROAR, 4),
            ])
            .passive(),
        Seat::dire(HeroId::AXE).east(1200).passive(),
    ])
    .build();
    let bear = super::summon_bear_bound(&mut s, druid);
    s.hero(druid).put_item("item_ultimate_scepter", bear);
    s.advance(300.ms());

    // Control: while the bear carries Aghanim's Scepter, Summon Druid is learned and visible.
    assert!(
        s.unit_view(bear)
            .visible_abilities()
            .any(|a| a.id == Ab::SPIRIT_BEAR_SUMMON_DRUID)
    );
    s.observe(bear)
        .ability(Ab::SPIRIT_BEAR_SUMMON_DRUID)
        .level
        .assert_eq(1);

    // Dropping Scepter off the bear revokes Summon Druid (level drops to 0 and ability hides).
    s.unit(bear)
        .drop_item("item_ultimate_scepter", arena_east(120));
    s.advance(300.ms());
    s.observe(bear)
        .ability(Ab::SPIRIT_BEAR_SUMMON_DRUID)
        .level
        .assert_eq(0);
    assert!(
        s.unit_view(bear)
            .visible_abilities()
            .all(|a| a.id != Ab::SPIRIT_BEAR_SUMMON_DRUID),
        "Spirit Bear must hide Summon Druid once Scepter is removed"
    );
}
