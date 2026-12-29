//! Preserved DotaOSS-only legacy Elder Titan tests exercising modes that `ScenarioRecorder` marks
//! `UnsupportedReason` (`AbilityDraft`, `ResetHero`).
//!
//! All standard Dota 7.42a gameplay coverage lives in the sibling oracle-verified modules.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, DraftedKit, EffectId as Ef, HeroId, SlotId, Team, UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
fn echo_stomp_draft_without_astral_spirit_fires_both_damage_types() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId::of::<0>(),
            [Ab::ECHO_STOMP, Ab::NATURAL_ORDER, Ab::BREATHE_FIRE],
            Ab::EARTH_SPLITTER,
        ),
        DraftedKit::from_picks(
            SlotId::of::<1>(),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut s, [et, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            Seat::rad(HeroId::ELDER_TITAN)
                .at(ARENA_WEST)
                .level(20)
                .skills(&[(Ab::ECHO_STOMP, 4), (Ab::NATURAL_ORDER, 4)]),
            Seat::dire(HeroId::PUDGE).east(200).passive(),
        ])
        .build();

    let log = s.measure(et, |s| {
        s.hero(et)
            .cast(Ab::ECHO_STOMP)
            .until_effect(foe, Ef::ECHO_STOMP_SLEEP);
    });
    assert!(
        log.damaged(foe)
            .by_ability(Ab::ECHO_STOMP)
            .kind(DamageKind::Physical)
            .any()
    );
    assert!(
        log.damaged(foe)
            .by_ability(Ab::ECHO_STOMP)
            .kind(DamageKind::Magical)
            .any()
    );
    s.observe(foe)
        .has_effect(Ef::NATURAL_ORDER_ARMOR)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::NATURAL_ORDER_MAGIC_RESIST)
        .assert_false();
}

#[test]
fn a_drafted_meepo_clone_carries_its_own_natural_order() {
    let kits = vec![
        DraftedKit::from_picks(
            SlotId::of::<0>(),
            [Ab::ECHO_STOMP, Ab::ANCESTRAL_SPIRIT, Ab::NATURAL_ORDER],
            Ab::DIVIDED_WE_STAND,
        ),
        DraftedKit::from_picks(
            SlotId::of::<1>(),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut s, [axe, foe]) = TestServer::builder()
        .arena_defaults()
        .ability_draft(kits)
        .seats([
            Seat::rad(HeroId::AXE)
                .at(ARENA_WEST)
                .level(6)
                .skills(&[(Ab::NATURAL_ORDER, 1), (Ab::DIVIDED_WE_STAND, 1)]),
            Seat::dire(HeroId::PUDGE).east(300).passive(),
        ])
        .build();

    let clone = s.require_unit(axe, |u| {
        u.team == Team::Radiant && u.id != s.view(axe).id && u.kind == UnitKind::Hero
    });
    s.observe(clone)
        .ability(Ab::NATURAL_ORDER)
        .level
        .assert_eq(1);

    // Move prime Axe far away while keeping clone next to foe.
    s.unit(clone).at(arena_east(200));
    s.hero(axe).at(arena_east(-4000));
    s.wait_effect(foe, Ef::NATURAL_ORDER_ARMOR);
}

#[test]
fn elder_titan_earth_splitter_reset_hero_teardown() {
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(18)
            .learn(Ab::EARTH_SPLITTER, 3)
            .passive(),
        Seat::dire(HeroId::PUDGE).offset(500, 180).passive(),
    ])
    .build();

    s.hero(et)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(800))
        .until_cast()
        .reset_hero();
    let mark_post = s.checkpoint();
    s.advance(3.5.s());
    s.observe_damage_since(mark_post, foe).assert_eq(0);
}

#[test]
fn elder_titan_echo_stomp_shard_altcast_teleports_to_deployed_spirit() {
    // Preserved here because dotaoss_testkit's VScript compiler currently emits
    // DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO instead of DOTA_UNIT_ORDER_CAST_TOGGLE_ALT for ALT_CASTABLE
    // abilities like Shard Echo Stomp.
    use dotaoss_proto::ItemId;
    use dotaoss_testkit::Interval;

    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(10)
            .skills(&[(Ab::ECHO_STOMP, 4), (Ab::ANCESTRAL_SPIRIT, 4)])
            .shard(),
        Seat::dire(HeroId::PUDGE).east(600).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(et)
        .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(600))
        .until_cast();
    let _sp = s.summoned(et, Ab::ANCESTRAL_SPIRIT, super::SPIRIT_KEY, 0);
    s.hero(et)
        .toggle_auto(Ab::ECHO_STOMP)
        .cast(Ab::ECHO_STOMP)
        .until_effect(foe, Ef::ECHO_STOMP_SLEEP);
    s.observe(et).pos.assert_within(
        arena_east(600),
        Interval::data(
            "Shard alt-cast ON teleports ET to Spirit at +600",
            super::fx(0)..=super::fx(60),
        ),
    );
}
