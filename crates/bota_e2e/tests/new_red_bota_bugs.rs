//! Gameplay divergences verified against live Dota 7.42a
//! (build 6997) through the VScript oracle. Expected values come from Dota's data.

use bota_proto::{AbilityId as Ab, EffectId, EffectId as Ef, EventKind, HeroId, Vec2, fixed};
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
    s.hero(pango).cast(Ab::GYROSHELL).until_damage_on(sven);
    s.advance(100.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}

/// Morph copies the donor's base movement speed. Sven's 325 exceeds Morphling's 285 by 40;
/// At level 6, 33 + 5 * 4.2 = 54 agility adds 54 * 0.15 = 8.1 movement speed.
#[test]
fn skills_bota_bug_morph_copies_the_donors_base_movement_speed() {
    let (mut s, [morph, sven]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(6)
            .learn(Ab::MORPH, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    s.observe(morph)
        .move_speed
        .assert_near(fixed!(293.1), fixed!(0.001));
    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    s.advance(166.ms());
    s.observe(morph)
        .move_speed
        .assert_near(fixed!(333.1), fixed!(0.001));
}

/// Geomancy's bonuses stack: each Meepo grants its terrain bonus to the other Meepos.
/// Two bodies on dirt give 2 * 2% movement speed: 305 * 1.04 = 317.2.
#[test]
fn skills_bota_bug_geomancy_shares_each_clones_dirt_bonus() {
    let (mut s, [meepo, _]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(4)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .at(bota_proto::Vec2::from_ints(11248, 14948))
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(bota_proto::Vec2::from_ints(12748, 14948))
            .passive(),
    ])
    .build();
    let _clone = s.summoned(meepo, Ab::DIVIDED_WE_STAND, "npc_dota_hero_meepo", 0);
    s.advance(2.s());
    s.observe(meepo)
        .move_speed
        .assert_near(fixed!(317.2), fixed!(0.001));
}

/// Scepter Laser's Shrink Ray is suppressed by debuff immunity. Black King Bar adds
/// 10 Strength (200 HP) to level-one Sven's 680 HP. It must keep 880 maximum HP
/// after immunity ends too: Laser must not bank a reduction that activates later.
#[test]
fn skills_bota_bug_shrink_ray_respects_debuff_immunity() {
    let (mut s, [tinker, sven]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(6)
            .learn(Ab::LASER, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN)
            .item("item_black_king_bar")
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.observe(sven).debuff_immune.assert_true();
    s.observe(sven).max_hp.assert_eq(880);
    s.hero(tinker).cast_on(Ab::LASER, sven).until_cast();
    s.hero(tinker).stop();
    s.advance(166.ms());
    s.observe(sven).max_hp.assert_eq(880);
    s.wait_status_end(sven, bota_proto::StatusFlags::DEBUFF_IMMUNE);
    s.observe(sven).debuff_immune.assert_false();
    s.observe(sven).max_hp.assert_eq(880);
}

/// When the bear's Scepter saves Lone Druid, the stored spirit is out of the game without
/// the stunned flag. The stored-body modifier must not project a conventional stun.
#[test]
fn skills_bota_bug_spirit_bear_does_not_stun_the_stored_druid() {
    let (mut s, [druid, bane]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).passive(),
        Seat::dire(HeroId::BANE)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(80)).hold();
    s.hero(druid)
        .item("item_ultimate_scepter")
        .put_item("item_ultimate_scepter", bear);
    s.advance(7.s());
    s.set_hp(druid, 100);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, druid).until_cast();
    s.advance(166.ms());
    s.observe(druid).alive.assert_true();
    s.observe(druid).stunned.assert_false();
}

/// A hero's hull intersects the data-defined 500-unit Chronosphere at 510 units.
#[test]
fn skills_bota_bug_chronosphere_includes_the_targets_hull() {
    let (mut s, [void, sven, outside]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(6)
            .learn(Ab::CHRONOSPHERE, 1)
            .at(bota_proto::Vec2::from_ints(11248, 14948))
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(bota_proto::Vec2::from_ints(11758, 14948))
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(bota_proto::Vec2::from_ints(10648, 14948))
            .passive(),
    ])
    .build();
    s.hero(void)
        .cast_on(Ab::CHRONOSPHERE, bota_proto::Vec2::from_ints(11248, 14948))
        .until_cast();
    s.advance(166.ms());
    s.observe(outside).stunned.assert_false();
    s.observe(sven).stunned.assert_true();
}

/// Rank-one burst is 150; blood adds 30% of the consumed creep's 400 HP in total.
/// Sven has 27% magic resistance. Reported damage is ceil(150*0.73) +
/// 3*ceil(40*0.73) = 200. Capture host health before removing its Infest bonus.
#[test]
fn skills_bota_bug_shard_infest_uses_the_hosts_health_before_exiting() {
    let (mut s, [naix, sven]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .shard()
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    let host = s.spawn_demo_neutral_at(naix, bota_core::NeutralKind::Kobold, arena_east(100));
    s.hero(naix).cast_on(Ab::INFEST, host).until_cast();
    s.unit(host).hold();
    s.set_hp(host, 400);
    s.observe(host).hp.assert_near(400, 0);
    let before = s.checkpoint();
    s.hero(naix).try_cast(Ab::CONSUME).expect_accepted();
    s.wait_status_end(naix, bota_proto::StatusFlags::INVULNERABLE);
    s.hero(naix).stop();
    s.observe(sven).has_effect(Ef::INFEST_DOT).assert_true();
    s.wait_effect_end(sven, Ef::INFEST_DOT);
    s.observe_damage_since(before, sven)
        .by_ability(Ab::INFEST)
        .assert_near(200, 0);
}

/// False Promise's ordinary allied-hero filter excludes invulnerable targets.
#[test]
fn skills_bota_bug_false_promise_refuses_an_invulnerable_ally() {
    let (mut s, [oracle, ally]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(6)
            .learn(Ab::FALSE_PROMISE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.hero(ally).invulnerable(true);
    s.observe(ally).invulnerable.assert_true();
    let _ = s.hero(oracle).try_cast_on(Ab::FALSE_PROMISE, ally);
    s.advance(1.s());
    s.observe(oracle)
        .ability(Ab::FALSE_PROMISE)
        .cooldown
        .assert_near(0.ms(), 0.ms());
}

/// Scepter changes Supernova to a unit-target ability, including an explicit self target.
/// A no-target order must leave the spell ready rather than creating an egg.
#[test]
fn skills_bota_bug_scepter_supernova_requires_a_unit_target() {
    let (mut s, [phoenix, _]) = TestServer::arena([
        Seat::rad(HeroId::PHOENIX)
            .level(6)
            .learn(Ab::SUPERNOVA, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let _ = s.hero(phoenix).try_cast(Ab::SUPERNOVA);
    s.advance(1.s());
    s.observe(phoenix)
        .ability(Ab::SUPERNOVA)
        .cooldown
        .assert_near(0.ms(), 0.ms());
}

/// Infest cannot select an invulnerable host, including an allied hero.
#[test]
fn skills_bota_bug_infest_refuses_an_invulnerable_allied_host() {
    let (mut s, [naix, ally]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(100).passive(),
    ])
    .build();
    s.hero(ally).invulnerable(true);
    s.observe(ally).invulnerable.assert_true();
    let _ = s.hero(naix).try_cast_on(Ab::INFEST, ally);
    s.advance(1.s());
    s.observe(naix)
        .ability(Ab::INFEST)
        .cooldown
        .assert_near(0.ms(), 0.ms());
}

/// Trance phases Troll only while it controls an eligible attack target.
#[test]
fn skills_bota_bug_battle_trance_does_not_phase_without_an_eligible_target() {
    let (mut s, [troll, enemy]) = TestServer::arena([
        Seat::rad(HeroId::TROLL_WARLORD)
            .level(6)
            .learn(Ab::BATTLE_TRANCE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    s.hero(enemy).invulnerable(true);
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.advance(166.ms());
    s.observe(troll).has_effect(Ef::BATTLE_TRANCE).assert_true();
    s.observe(troll).phased.assert_false();
}
