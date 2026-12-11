//! Gameplay divergences verified against live Dota 7.42a
//! (build 6997) through the VScript oracle. Expected values come from Dota's data.

use bota_proto::{AbilityId as Ab, EffectId, EventKind, HeroId, Vec2, fixed};
use bota_testkit::{DurationExt, Seat, TestServer, arena_east, arena_offset};

/// Drow Ranger's Glacier has a 0.1 s cast point (`AbilityCastPoint 0.1`). Dota starts the
/// cooldown after it; bota casts Glacier on the order.
#[test]
#[ignore = "pv3 RED: open bota bug, catalog part 8"]
fn bota_bug_glacier_waits_for_its_cast_point() {
    let (mut s, [drow, _]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).shard().passive(),
        Seat::dire(HeroId::SVEN).east(900).passive(),
    ])
    .build();
    s.hero(drow).try_cast(Ab::GLACIER).expect_accepted();
    s.advance(33.ms());
    s.observe(drow)
        .ability(Ab::GLACIER)
        .cooldown
        .assert_eq(0.ms());
    s.advance(200.ms());
    s.observe(drow)
        .ability(Ab::GLACIER)
        .cooldown
        .assert_gt(0.ms());
}

/// While the hook flies (65% of its flight, `self_stun_duration_percent`), Dota roots, mutes
/// and disarms Pudge without stunning him. bota stuns and mutes him.
#[test]
#[ignore = "pv3 RED: open bota bug, catalog part 8"]
fn bota_bug_meat_hook_roots_pudge_in_flight_instead_of_stunning_him() {
    let (mut s, [pudge, _]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1).passive(),
        Seat::dire(HeroId::SVEN).offset(0, 1500).passive(),
    ])
    .build();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(1300))
        .until_cast();
    s.advance(200.ms());
    s.observe(pudge).muted.assert_true();
    s.observe(pudge).stunned.assert_false();
    s.observe(pudge).rooted.assert_true();
    s.observe(pudge).disarmed.assert_true();
}

/// Dota phases the hooked hero while it is dragged back. bota leaves it stunned only.
#[test]
#[ignore = "pv3 RED: open bota bug, catalog part 8"]
fn bota_bug_meat_hook_phases_its_dragged_target() {
    let (mut s, [pudge, sven]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1).passive(),
        Seat::dire(HeroId::SVEN).east(800).passive(),
    ])
    .build();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(800))
        .until_damage_on(sven);
    s.advance(200.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}

/// The hooked hero comes back at hook speed (1600, 53 units a tick) from where it was
/// caught. Dota leaves it at the latch point on the next tick; bota's first drag step jumps it
/// 161 units, three ticks of hook travel at once.
#[test]
#[ignore = "pv3 RED: open bota bug, catalog part 8"]
fn bota_bug_meat_hook_drag_starts_without_a_jump() {
    let (mut s, [pudge, sven]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1).passive(),
        Seat::dire(HeroId::SVEN).east(800).passive(),
    ])
    .build();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(800))
        .until_damage_on(sven);
    s.advance(33.ms());
    s.observe(sven).pos.assert_near(arena_east(800), fixed!(54));
}

/// Wandering Waters adds its bonus after percentage slows. An east-facing unit at
/// `arena_east(500)` gets 150 * ((cos - 0.1) / 0.8) = 48.5586 from the stream segment (160, -416)
/// (cos = 160 / |(160, -416)|), so Pudge under Chain Frost (65%) moves 280 * 0.35 + 48.5586 =
/// 146.5586; Dota reports 146.55859. bota slows the bonus too and rounds it to whole units
/// (114.8 = (280 + 48) * 0.35). The tolerance is float rounding only.
#[test]
#[ignore = "pv3 RED: open bota bug, catalog part 8"]
fn bota_bug_wandering_waters_bonus_is_added_after_percentage_slows() {
    let (mut s, [lich, pudge]) = TestServer::arena([
        Seat::rad(HeroId::LICH)
            .level(6)
            .learn(Ab::CHAIN_FROST, 1)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .facing(arena_offset(1500, 0))
            .passive(),
    ])
    .build();
    s.advance(500.ms());
    s.hero(lich)
        .cast_on(Ab::CHAIN_FROST, pudge)
        .until_damage_on(pudge);
    s.advance(100.ms());
    s.observe(pudge)
        .move_speed
        .assert_near(fixed!(146.5586), fixed!(0.001));
}

/// Level-four Feral wolves attack every `wolf_bat` = 0.9 s (27 ticks), as the level-four wolf
/// unit's `AttackRate 0.9` also says. Dota (oracle probe `probe_wolves`, the two wolves hit on ticks
/// 23/24, 51/52, 78/79, 105/106, 132/133, 159/160, 186/187) keeps that pace; bota swings every 30 ticks.
/// The pace is read off bota's event log: the oracle cannot count hits.
#[test]
#[ignore = "pv3 RED: open bota bug, catalog part 8"]
fn bota_bug_level_four_wolves_attack_every_0_9_seconds() {
    let (mut s, [lycan, pudge]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(7)
            .learn(Ab::SUMMON_WOLVES, 4)
            .disarmed()
            .held(),
        Seat::dire(HeroId::PUDGE)
            .level(25)
            .east(300)
            .disarmed()
            .held(),
    ])
    .build();
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_damage_on(pudge);
    let first = s.checkpoint();
    s.advance(4.s());
    let mut swings = Vec::new();
    for event in s
        .events_for(lycan)
        .since(first)
        .damaged(pudge)
        .by_attack()
        .iter()
    {
        if let EventKind::Damaged {
            source: Some(wolf), ..
        } = event.kind
        {
            swings.push((wolf, event.time));
        }
    }
    let wolf = swings.first().expect("a wolf hits again").0;
    let times: Vec<_> = swings
        .iter()
        .filter(|(w, _)| *w == wolf)
        .map(|(_, t)| *t)
        .collect();
    assert!(times.len() >= 3, "wolf swings: {times:?}");
    for pair in times.windows(2) {
        assert_eq!(pair[1] - pair[0], 900.ms(), "wolf swings: {times:?}");
    }
}

/// Thunder Strike's four strikes are spaced two seconds apart. Status resistance affects
/// the brief strike slow, without ending the six-second strike sequence early.
#[test]
fn bota_bug_thunder_strike_keeps_its_strike_sequence_under_status_resistance() {
    let (mut s, [disruptor, ursa]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(7)
            .learn(Ab::THUNDER_STRIKE, 4)
            .passive(),
        Seat::dire(HeroId::URSA)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .item("item_sange_and_yasha")
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(disruptor)
        .cast_on(Ab::THUNDER_STRIKE, ursa)
        .until_damage_on(ursa);
    s.advance(3.s());
    s.observe(ursa)
        .has_effect(EffectId::THUNDER_STRIKE)
        .assert_true();
}

/// Multiple Armlets share their intrinsic passive bonuses. Sven has 18 agility / 6 = 3
/// base armor, and the inactive Armlet contributes its `bonus_armor` of 6 once.
#[test]
fn bota_bug_duplicate_armlets_share_their_passive_armor_bonus() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_armlet")
            .item("item_armlet")
            .passive(),
        Seat::dire(HeroId::AXE).east(900).passive(),
    ])
    .build();
    s.advance(166.ms());
    s.observe(sven).armor.assert_near(fixed!(9), fixed!(0.001));
}

/// Rank-four Battle Hunger applies its 25% slow to an idle target facing Axe.
/// The victim's orientation must not suppress the slow while it stands still.
#[test]
fn bota_bug_battle_hunger_slows_an_idle_target_facing_axe() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(7)
            .learn(Ab::BATTLE_HUNGER, 4)
            .at(Vec2::from_ints(11248, 14948))
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(Vec2::from_ints(11548, 14948))
            .facing(Vec2::from_ints(11248, 14948))
            .passive(),
    ])
    .build();
    s.hero(axe)
        .cast_on(Ab::BATTLE_HUNGER, sven)
        .until_effect(sven, EffectId::BATTLE_HUNGER);
    s.advance(166.ms());
    s.observe(sven)
        .move_speed
        .assert_near(fixed!(243.75), fixed!(0.001));
}

/// Poison Touch's eight-second poison persists under status resistance rather than
/// shortening the poison and compressing its damage beats.
#[test]
fn bota_bug_poison_touch_keeps_its_duration_under_status_resistance() {
    let (mut s, [dazzle, ursa]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(7)
            .learn(Ab::POISON_TOUCH, 4)
            .passive(),
        Seat::dire(HeroId::URSA)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .item("item_sange_and_yasha")
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, ursa)
        .until_effect(ursa, EffectId::POISON_TOUCH);
    s.advance(4.s());
    s.observe(ursa)
        .has_effect(EffectId::POISON_TOUCH)
        .assert_true();
}
/// Shadow Fiend can pass through units while winding up Requiem of Souls. The checkpoint
/// lies inside its data-defined 1.67 s cast point, before any outgoing Requiem line.
#[test]
fn bota_bug_requiem_phases_shadow_fiend_during_its_cast_point() {
    let (mut s, [fiend, _]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(Ab::REQUIEM, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(900).passive(),
    ])
    .build();
    s.hero(fiend).try_cast(Ab::REQUIEM).expect_accepted();
    s.advance(500.ms());
    s.observe(fiend).phased.assert_true();
}
/// Torrent disables unit collision on the lifted victim while its stun is active.
#[test]
fn bota_bug_airborne_torrent_victim_is_phased() {
    let (mut s, [kunkka, sven]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).learn(Ab::TORRENT, 1).passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    s.hero(kunkka)
        .cast_on(Ab::TORRENT, arena_east(300))
        .until_damage_on(sven);
    s.advance(100.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}

/// Walrus PUNCH! disables unit collision on its victim during the airborne stun.
#[test]
fn bota_bug_airborne_walrus_punch_victim_is_phased() {
    let (mut s, [tusk, sven]) = TestServer::arena([
        Seat::rad(HeroId::TUSK)
            .level(6)
            .learn(Ab::WALRUS_PUNCH, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(140).passive(),
    ])
    .build();
    s.hero(tusk)
        .cast_on(Ab::WALRUS_PUNCH, sven)
        .until_damage_on(sven);
    s.advance(100.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}

/// Nature's Grasp on bare ground does not count as a nearby tree for Nature's Guise.
/// Treant keeps his data-defined 280 movement speed while standing on those vines.
#[test]
fn bota_bug_bare_natures_grasp_does_not_grant_natures_guise_speed() {
    let (mut s, [treant, _]) = TestServer::arena([
        Seat::rad(HeroId::TREANT)
            .learn(Ab::NATURES_GRASP, 1)
            .at(Vec2::from_ints(11248, 14948))
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(Vec2::from_ints(11248, 15948))
            .passive(),
    ])
    .build();
    s.observe(treant)
        .move_speed
        .assert_near(fixed!(280), fixed!(0.001));
    s.hero(treant)
        .cast_on(Ab::NATURES_GRASP, Vec2::from_ints(12048, 14948))
        .until_cast();
    s.observe(treant).mana.assert_lt(279);
    s.advance(1.s());
    s.observe(treant)
        .move_speed
        .assert_near(fixed!(280), fixed!(0.001));
}
/// Rolling Thunder disables unit collision on an enemy during its collision knockback.
#[test]
fn bota_bug_rolling_thunder_phases_the_knocked_back_enemy() {
    let (mut s, [pango, sven]) = TestServer::arena([
        Seat::rad(HeroId::PANGOLIER)
            .level(6)
            .learn(Ab::GYROSHELL, 1)
            .at(Vec2::from_ints(11248, 14948))
            .facing(Vec2::from_ints(12248, 14948))
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(Vec2::from_ints(11648, 14948))
            .passive(),
    ])
    .build();
    s.hero(pango)
        .cast(Ab::GYROSHELL)
        .until_damage_on(sven);
    s.advance(100.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}
