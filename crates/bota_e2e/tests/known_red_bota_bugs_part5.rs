//! Gameplay divergences verified against live Dota 7.42a (build 6997).
//! Source: rule-parity hunter olive, branch ruleparity-olive be5d1686.

use bota_proto::{AbilityId as Ab, ControlKind, DamageKind, HeroId, Vec2, fixed};
use bota_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

/// Dota reveals a hero partway up this ramp from its base during daylight.
/// `crates/bota_server/src/game/systems/visibility.rs:327` treats that part of
/// the ramp as a higher tier and hides the hero there.
#[test]
#[ignore = "pv3 RED: W06 G-ARCH-6 speed and folds"]
fn bota_bug_ascending_ramp_target_is_visible_from_below_by_day() {
    let foot = Vec2::from_ints(11248, 14948);
    let approach = Vec2::from_ints(12038, 14948);
    let ramp = Vec2::from_ints(12198, 14948);
    let (mut s, [kunkka, sven]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).at(foot).passive(),
        Seat::dire(HeroId::SVEN).at(approach).passive(),
    ])
    .day()
    .with_fog()
    .build();
    s.advance(166.ms());
    assert!(
        s.can_see(kunkka, sven),
        "Kunkka sees Sven at the ramp's approach"
    );
    s.hero(sven).at(ramp);
    s.advance(166.ms());
    assert!(
        s.can_see(kunkka, sven),
        "Kunkka sees Sven partway up the ramp"
    );
}

/// Dota disarms Ember Spirit during Sleight of Fist. The caster modifier in
/// `crates/bota_server/src/game/systems/ember_spirit.rs:198` leaves the disarm flag clear.
#[test]
#[ignore = "pv3 RED: W15 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_sleight_of_fist_disarms_ember() {
    let (mut s, [ember, _, _]) = TestServer::arena([
        Seat::rad(HeroId::EMBER_SPIRIT)
            .level(7)
            .learn(Ab::SLEIGHT_OF_FIST, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(170).passive(),
        Seat::dire(HeroId::AXE).offset(255, 150).passive(),
    ])
    .build();
    s.hero(ember)
        .cast_on(Ab::SLEIGHT_OF_FIST, arena_east(240))
        .until_cast();
    s.advance(66.ms());
    s.observe(ember).invulnerable.assert_true();
    s.observe(ember).disarmed.assert_true();
}

/// Dota disarms Huskar during Life Break's leap. The leap modifier in
/// `crates/bota_server/src/game/systems/huskar.rs:372` leaves the disarm flag clear.
#[test]
#[ignore = "pv3 RED: W21 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_life_break_disarms_huskar_in_flight() {
    let (mut s, [huskar, sven]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(6)
            .learn(Ab::LIFE_BREAK, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(500).passive(),
    ])
    .build();
    s.hero(huskar).cast_on(Ab::LIFE_BREAK, sven).until_cast();
    s.advance(100.ms());
    s.observe(huskar).debuff_immune.assert_true();
    s.observe(huskar).disarmed.assert_true();
}

/// Dota moves Clockwerk forward throughout Jetpack. The modifier applied in
/// `crates/bota_server/src/game/systems/rattletrap.rs:393` leaves him parked if he has no move order.
#[test]
#[ignore = "pv3 RED: W16 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_jetpack_moves_forward_without_a_move_order() {
    let (mut s, [clockwerk]) =
        TestServer::arena([Seat::rad(HeroId::RATTLETRAP).shard().passive()]).build();
    s.hero(clockwerk).face_toward(arena_east(500));
    s.hero(clockwerk).cast(Ab::JETPACK).until_cast();
    s.advance(1.s());
    s.observe(clockwerk).disarmed.assert_true();
    s.observe(clockwerk)
        .pos
        .assert_outside(ARENA_WEST, fixed!(1));
}

/// Burrowstrike stuns on contact and damages the victim when the knock-up ends.
#[test]
fn bota_bug_burrowstrike_stuns_before_damage() {
    let (mut s, [sand_king, sven]) = TestServer::arena([
        Seat::rad(HeroId::SAND_KING)
            .level(7)
            .learn(Ab::BURROWSTRIKE, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(180).passive(),
    ])
    .build();
    s.hero(sand_king)
        .cast_on(Ab::BURROWSTRIKE, arena_east(400))
        .until_cast();
    s.advance(66.ms());
    s.observe(sven).stunned.assert_true();
    s.observe_damage(sven)
        .by_ability(Ab::BURROWSTRIKE)
        .assert_eq(0);
    // The 0.52 s knock-up lasts ceil(0.52 × 30) = 16 ticks. Rank four deals
    // 290 magical damage against Sven's 27% resistance, rounded up to 212.
    s.advance(500.ms());
    s.observe_damage(sven)
        .by_ability(Ab::BURROWSTRIKE)
        .assert_eq(212);
}

/// Dota disarms Clinkz during Burning Barrage. Its channel modifier in
/// `crates/bota_server/src/game/systems/clinkz.rs:423` leaves the disarm flag clear.
#[test]
#[ignore = "pv3 RED: W16 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_burning_barrage_disarms_clinkz() {
    let (mut s, [clinkz]) =
        TestServer::arena([Seat::rad(HeroId::CLINKZ).shard().passive()]).build();
    s.hero(clinkz)
        .cast_on(Ab::BURNING_BARRAGE, arena_east(300))
        .until_cast();
    s.advance(300.ms());
    s.observe(clinkz).disarmed.assert_true();
}

/// In Dota Skeleton Walk grants phasing when the fade completes.
/// `crates/bota_server/src/game/systems/clinkz.rs:583` grants it during the fade as well.
#[test]
#[ignore = "pv3 RED: W16 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_skeleton_walk_delays_phasing_until_invisibility() {
    let (mut s, [clinkz]) = TestServer::arena([Seat::rad(HeroId::CLINKZ)
        .level(6)
        .learn(Ab::SKELETON_WALK, 1)
        .passive()])
    .build();
    s.hero(clinkz).cast(Ab::SKELETON_WALK).until_cast();
    s.advance(166.ms());
    s.observe(clinkz).invisible.assert_false();
    s.observe(clinkz).phased.assert_false();
}

/// Dota stuns Pangolier during the Shield Crash jump. Its jump modifier in
/// `crates/bota_server/src/game/systems/pangolier.rs:348` leaves the stun flag clear.
#[test]
#[ignore = "pv3 RED: W18 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_shield_crash_stuns_pangolier_in_flight() {
    let (mut s, [pangolier]) = TestServer::arena([Seat::rad(HeroId::PANGOLIER)
        .learn(Ab::SHIELD_CRASH, 1)
        .passive()])
    .build();
    s.hero(pangolier).cast(Ab::SHIELD_CRASH).until_cast();
    s.advance(166.ms());
    s.observe(pangolier).phased.assert_true();
    s.observe(pangolier).stunned.assert_true();
}

/// Dota phases Templar Assassin while Meld persists.
/// `crates/bota_server/src/game/systems/templar_assassin.rs:221` grants invisibility alone.
#[test]
#[ignore = "pv3 RED: W15 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_meld_phases_templar_assassin() {
    let (mut s, [templar]) = TestServer::arena([Seat::rad(HeroId::TEMPLAR_ASSASSIN)
        .learn(Ab::MELD, 1)
        .passive()])
    .build();
    s.hero(templar).cast(Ab::MELD).until_cast();
    s.advance(300.ms());
    s.observe(templar).invisible.assert_true();
    s.observe(templar).phased.assert_true();
}

/// Dota phases Electric Vortex victims during the pull.
/// `crates/bota_server/src/game/systems/storm_spirit.rs:265` only marks the victim stunned.
#[test]
#[ignore = "pv3 RED: W14 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_electric_vortex_phases_pulled_victim() {
    let (mut s, [storm, sven]) = TestServer::arena([
        Seat::rad(HeroId::STORM_SPIRIT)
            .level(7)
            .learn(Ab::ELECTRIC_VORTEX, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(180).passive(),
    ])
    .build();
    s.hero(storm)
        .cast_on(Ab::ELECTRIC_VORTEX, sven)
        .until_cast();
    s.advance(200.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}

/// Dota phases victims while Ravage lifts them. The Ravage state applied in
/// `crates/bota_server/src/game/systems/tidehunter.rs:317` leaves the phase flag clear.
#[test]
#[ignore = "pv3 RED: W18 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_ravage_phases_victim_during_lift() {
    let (mut s, [tidehunter, sven]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .level(6)
            .learn(Ab::RAVAGE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(130).passive(),
    ])
    .build();
    s.hero(tidehunter).cast(Ab::RAVAGE).until_cast();
    s.advance(200.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}

/// Sand Storm conceals its caster immediately. Its fade delay applies after revealing actions.
#[test]
fn bota_bug_sand_storm_conceals_sand_king_on_cast() {
    let (mut s, [sand_king]) = TestServer::arena([Seat::rad(HeroId::SAND_KING)
        .learn(Ab::SAND_STORM, 1)
        .item("item_phase_boots")
        .passive()])
    .build();
    s.hero(sand_king).cast(Ab::SAND_STORM).until_cast();
    s.advance(166.ms());
    s.observe(sand_king).invisible.assert_true();
    s.hero(sand_king).use_item("item_phase_boots").until_cast();
    let revealed = s.observe(sand_king);
    revealed.invisible.assert_false();
    revealed
        .has_effect(bota_proto::EffectId::SAND_STORM)
        .assert_true();
    // Only a reveal makes the caster wait the 0.7 s fade delay (21 ticks).
    s.advance(700.ms());
    s.observe(sand_king).invisible.assert_true();
}

/// Dota's Depth Shroud conceals Slark without setting the invisible status.
/// The Shadow Dance stats in `crates/bota_server/src/game/systems/stats.rs:4421`
/// set ordinary invisibility for the shroud as well.
#[test]
#[ignore = "pv3 RED: W12 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_depth_shroud_leaves_invisible_status_clear() {
    let (mut s, [slark]) = TestServer::arena([Seat::rad(HeroId::SLARK).shard().passive()]).build();
    s.hero(slark)
        .cast_on(Ab::DEPTH_SHROUD, ARENA_WEST)
        .until_cast();
    s.advance(200.ms());
    s.observe(slark)
        .ability(Ab::DEPTH_SHROUD)
        .cooldown
        .assert_gt(0.ms());
    s.observe(slark).invisible.assert_false();
}

/// Dota starts attacking the hero caught by Pounce. In
/// `crates/bota_server/src/game/systems/slark.rs:466` the hit ends with a leash and no attack order.
#[test]
#[ignore = "pv3 RED: W12 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_pounce_starts_attacking_the_leashed_hero() {
    let (mut s, [slark, sven]) = TestServer::arena([
        Seat::rad(HeroId::SLARK).learn(Ab::POUNCE, 1).passive(),
        Seat::dire(HeroId::SVEN).east(140).passive(),
    ])
    .build();
    s.hero(slark).face_toward(arena_east(300));
    s.hero(slark).cast(Ab::POUNCE).until_cast();
    s.advance(2.s());
    s.observe_damage(sven).by_attack().assert_gt(0);
}

/// Dota leaves the enemy at base speed when it stands beside the tether.
/// `crates/bota_server/src/game/systems/wisp.rs:21` detects enemies up to 80 units from the segment.
#[test]
#[ignore = "pv3 RED: W15 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_tether_does_not_slow_an_enemy_outside_the_beam() {
    let (mut s, [io, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::WISP).learn(Ab::WISP_TETHER, 1).passive(),
        Seat::rad(HeroId::AXE).offset(130, 100).passive(),
        Seat::dire(HeroId::SVEN).east(130).passive(),
    ])
    .build();
    s.hero(io).cast_on(Ab::WISP_TETHER, axe).until_cast();
    s.advance(300.ms());
    s.observe(sven).move_speed.assert_eq(fixed!(325));
}

/// Dota refuses Morph on an allied hero. The target filter in
/// `crates/bota_core/src/heroes/morphling/definition.rs:29` admits allied heroes.
#[test]
#[ignore = "pv3 RED: W20 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_morph_refuses_allied_hero() {
    let (mut s, [morphling, axe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(6)
            .learn(Ab::MORPH, 1)
            .mana(200)
            .passive(),
        Seat::rad(HeroId::AXE).east(160).passive(),
    ])
    .build();
    s.observe(morphling).ability(Ab::MORPH).level.assert_eq(1);
    let _ = s.hero(morphling).try_cast_on(Ab::MORPH, axe);
    s.advance(800.ms());
    s.observe(morphling).mana.assert_ge(200);
}

/// Dota refuses to target Bounty Hunter with his own Friendly Shadow.
/// `crates/bota_server/src/game/systems/bounty_hunter.rs:278` accepts him as a friendly hero.
#[test]
#[ignore = "pv3 RED: W14 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_friendly_shadow_refuses_its_caster() {
    let (mut s, [bounty]) = TestServer::arena([Seat::rad(HeroId::BOUNTY_HUNTER)
        .learn(Ab::SHADOW_WALK, 1)
        .shard()
        .mana(200)
        .passive()])
    .build();
    s.observe(bounty)
        .ability(Ab::FRIENDLY_SHADOW)
        .level
        .assert_eq(1);
    let _ = s.hero(bounty).try_cast_on(Ab::FRIENDLY_SHADOW, bounty);
    s.advance(800.ms());
    s.observe(bounty).mana.assert_ge(200);
}

/// In Dota a basic debuff dispel removes the enemy Ethereal Blade's ethereal state.
/// `crates/bota_server/src/game/systems/support.rs:211` leaves the shared Ghost Form
/// modifier with friendly allegiance even when it came from an enemy.
#[test]
#[ignore = "pv3 RED: W10 layers of G-ARCH-1/3/4"]
fn bota_bug_enemy_ethereal_blade_is_a_dispellable_debuff() {
    let (mut s, [kunkka, sven]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .item("item_ethereal_blade")
            .passive(),
        Seat::dire(HeroId::SVEN).east(180).passive(),
    ])
    .build();
    s.hero(kunkka)
        .use_item_on("item_ethereal_blade", sven)
        .until_hit_on(sven);
    s.advance(66.ms());
    s.observe(sven).ethereal.assert_true();
    s.hero(sven).dispel(false, false);
    s.advance(100.ms());
    s.observe(sven).ethereal.assert_false();
}

/// Wind Waker spends mana when cast on a debuff-immune enemy in Dota. The target
/// check used by `crates/bota_server/src/game/systems/item_runtime/movement.rs:514`
/// refuses the cast entirely when the effect would be blocked.
#[test]
#[ignore = "pv3 RED: W10 layers of G-ARCH-1/3/4"]
fn bota_bug_wind_waker_casts_on_debuff_immune_enemy() {
    let (mut s, [kunkka, sven]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .item("item_wind_waker")
            .mana(300)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(180)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    let _ = s.hero(kunkka).try_use_item_on("item_wind_waker", sven);
    s.advance(250.ms());
    s.observe(sven).debuff_immune.assert_true();
    s.observe(sven).invulnerable.assert_false();
    s.observe(kunkka).mana.assert_lt(300);
}

/// Dota stuns the Firesnap Cookie recipient during the hop.
/// `crates/bota_server/src/game/systems/snapfire.rs:367` starts the hop without a stun.
#[test]
#[ignore = "pv3 RED: W13 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_firesnap_cookie_stuns_its_jumper() {
    let (mut s, [snapfire, sven]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .learn(Ab::FIRESNAP_COOKIE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(130).passive(),
    ])
    .build();
    s.hero(snapfire)
        .cast_on(Ab::FIRESNAP_COOKIE, sven)
        .until_cast();
    s.advance(266.ms());
    s.observe(sven).stunned.assert_true();
}

/// Kez retains his mana during Kazurai Katana's windup in Dota. The instant attack
/// in `crates/bota_server/src/game/systems/kez.rs:586` resolves with immediate mana payment.
#[test]
#[ignore = "pv3 RED: W22 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_kazurai_katana_spends_mana_after_its_windup() {
    let (mut s, [kez, sven]) = TestServer::arena([
        Seat::rad(HeroId::KEZ)
            .learn(Ab::KAZURAI_KATANA, 1)
            .mana(200)
            .passive(),
        Seat::dire(HeroId::SVEN).east(130).passive(),
    ])
    .build();
    s.observe(kez)
        .ability(Ab::KAZURAI_KATANA)
        .level
        .assert_eq(1);
    let _ = s.hero(kez).try_cast_on(Ab::KAZURAI_KATANA, sven);
    s.advance(200.ms());
    s.observe(kez).mana.assert_ge(200);
}

/// Friendly Shadow grants no invisibility in Dota while Shadow Walk is unlearned.
/// `crates/bota_server/src/game/systems/bounty_hunter.rs:281` treats rank zero as rank one.
#[test]
#[ignore = "pv3 RED: W14 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_friendly_shadow_invisibility_requires_learned_shadow_walk() {
    let (mut s, [bounty, axe]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER).shard().passive(),
        Seat::rad(HeroId::AXE).east(160).passive(),
    ])
    .build();
    s.observe(bounty)
        .ability(Ab::SHADOW_WALK)
        .level
        .assert_eq(0);
    s.hero(bounty)
        .cast_on(Ab::FRIENDLY_SHADOW, axe)
        .until_cast();
    s.advance(800.ms());
    s.observe(axe).invisible.assert_false();
}

/// Dota stuns Pangolier through Swashbuckle's slashes. The state started in
/// `crates/bota_server/src/game/systems/pangolier.rs:242` leaves the stun flag clear.
#[test]
#[ignore = "pv3 RED: W18 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_swashbuckle_stuns_pangolier_while_slashing() {
    let (mut s, [pangolier, _sven]) = TestServer::arena([
        Seat::rad(HeroId::PANGOLIER)
            .learn(Ab::SWASHBUCKLE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(240).passive(),
    ])
    .build();
    s.hero(pangolier)
        .cast_vector(Ab::SWASHBUCKLE, arena_east(130), arena_east(400))
        .until_cast();
    s.advance(166.ms());
    s.observe(pangolier).stunned.assert_true();
}

/// Dota lets rooted Io begin Relocate and pay its mana cost. The override in
/// `crates/bota_core/src/heroes/wisp/definition.rs:15` refuses the cast while rooted.
#[test]
#[ignore = "pv3 RED: W04 G-ARCH-3 admission"]
fn bota_bug_relocate_can_begin_while_io_is_rooted() {
    let (mut s, [io]) = TestServer::arena([Seat::rad(HeroId::WISP)
        .level(6)
        .learn(Ab::WISP_RELOCATE, 1)
        .mana(300)
        .passive()])
    .build();
    s.hero(io).control(io, ControlKind::Root, 6.s());
    s.advance(66.ms());
    s.observe(io).rooted.assert_true();
    let _ = s.hero(io).try_cast_on(Ab::WISP_RELOCATE, arena_east(130));
    s.advance(200.ms());
    s.observe(io).mana.assert_lt(300);
}

/// Dota starts Ceaseless Dirge on cooldown. The fresh ability book in
/// `crates/bota_server/src/game/systems/spawn.rs:245` leaves the innate ready.
#[test]
fn bota_bug_ceaseless_dirge_starts_on_cooldown() {
    let (mut s, [undying, sven]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(7).passive(),
        Seat::dire(HeroId::SVEN).east(150).passive(),
    ])
    .build();
    s.hit(sven, undying, 5000, DamageKind::Pure);
    s.advance(166.ms());
    s.observe(undying).alive.assert_false();
    s.advance(3.s());
    s.observe(undying).alive.assert_false();
}

/// Dota disarms a respawned hero during fountain protection. The protection in
/// `crates/bota_server/src/game/systems/stats.rs:4138` sets only invulnerability.
#[test]
fn bota_bug_fountain_respawn_protection_disarms_the_hero() {
    let (mut s, [antimage, sven]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).passive(),
        Seat::dire(HeroId::SVEN).east(150).passive(),
    ])
    .build();
    s.hit(sven, antimage, 5000, DamageKind::Pure);
    s.advance(166.ms());
    s.observe(antimage).alive.assert_false();
    s.hero(antimage).respawn();
    s.wait_respawn(antimage);
    s.advance(166.ms());
    s.observe(antimage).invulnerable.assert_true();
    s.observe(antimage).disarmed.assert_true();
    s.observe(antimage).ethereal.assert_true();
}

/// Dota applies Bite's silence after Undying lunges. The relocation in
/// `crates/bota_server/src/game/systems/undying.rs:343` resolves the attack immediately.
#[test]
#[ignore = "pv3 RED: W13 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_undying_bite_silences_after_the_lunge() {
    let (mut s, [undying, sven]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).shard().passive(),
        Seat::dire(HeroId::SVEN).east(250).passive(),
    ])
    .facing_each_other()
    .build();
    s.hero(undying).cast_on(Ab::UNDYING_BITE, sven).until_cast();
    s.advance(66.ms());
    s.observe(sven).silenced.assert_false();
    s.advance(333.ms());
    s.observe(sven).silenced.assert_true();
}

/// Dota stuns and phases Viper during Nose Dive. The flight modifier applied at
/// `crates/bota_server/src/game/systems/viper.rs:335` leaves both flags clear.
#[test]
#[ignore = "pv3 RED: W13 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_nose_dive_stuns_and_phases_viper_during_flight() {
    let landing = arena_east(560);
    let (mut s, [viper]) =
        TestServer::arena([Seat::rad(HeroId::VIPER).scepter().facing(landing).passive()]).build();
    s.hero(viper).cast_on(Ab::NOSE_DIVE, landing).until_cast();
    s.advance(100.ms());
    s.observe(viper).stunned.assert_true();
    s.observe(viper).phased.assert_true();
}

/// Dota gives Sacred Arrow bonus damage for the victim's distance at impact.
/// `crates/bota_server/src/game/systems/mirana.rs:765` uses the distance to hull contact.
#[test]
#[ignore = "pv3 RED: W21 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_sacred_arrow_damage_scales_with_distance_to_victim() {
    let (mut s, [mirana, sven]) = TestServer::arena([
        Seat::rad(HeroId::MIRANA)
            .level(7)
            .learn(Ab::SACRED_ARROW, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).level(18).east(130).passive(),
    ])
    .facing_each_other()
    .build();
    s.hero(mirana)
        .cast_on(Ab::SACRED_ARROW, arena_east(400))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage(sven)
        .by_ability(Ab::SACRED_ARROW)
        .assert_ge(260);
}
