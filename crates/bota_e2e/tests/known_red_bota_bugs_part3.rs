//! Gameplay divergences verified against live Dota 7.42a (build 6997).

use bota_proto::{AbilityId as Ab, EffectId as Ef, HeroId, Vec2, fixed};
use bota_testkit::{DurationExt, Seat, TestServer, arena_east};

/// Dota 7.42a phases an enemy while Bushwhack holds it. `bota` leaves collision enabled.
/// `crates/bota_server/src/game/systems/hoodwink.rs:573` omits the phased flag from the trap.
/// Bug class: disable state.
#[test]
#[ignore = "pv3 RED: W17 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_bushwhack_phases_trapped_enemy() {
    let (mut s, [hoodwink, pudge]) = TestServer::arena([
        Seat::rad(HeroId::HOODWINK)
            .level(8)
            .learn(Ab::HOODWINK_BUSHWHACK, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(260).passive(),
    ])
    .build();
    s.plant_tree(hoodwink, arena_east(310));
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(260))
        .until_effect(pudge, Ef::HOODWINK_BUSHWHACK_TRAP);
    s.advance(400.ms());
    s.observe(pudge).phased.assert_true();
}

/// Dota 7.42a sets phased during Inner Fire knockback. `bota` omits that state.
/// `crates/bota_server/src/game/systems/huskar.rs:110` uses the generic linear push on the victim.
/// Bug class: forced-movement state.
#[test]
#[ignore = "pv3 RED: W16 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_inner_fire_phases_knocked_back_enemy() {
    let (mut s, [huskar, sven]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(8)
            .learn(Ab::INNER_FIRE, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(140).passive(),
    ])
    .build();
    s.hero(huskar).cast(Ab::INNER_FIRE).until_cast();
    s.advance(100.ms());
    s.observe(sven).phased.assert_true();
}

/// Dota 7.42a slows the target of Harpoon's Draw Forth to minimum speed as the pull lands.
/// `bota` only moves the two units in `crates/bota_server/src/game/systems/item_runtime/movement.rs:298`.
/// Bug class: missing item debuff.
#[test]
#[ignore = "pv3 RED: W02 G-ARCH-4 motion"]
fn bota_bug_harpoon_draw_forth_slows_its_target() {
    let (mut s, [kunkka, axe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).item("item_harpoon").passive(),
        Seat::dire(HeroId::AXE).east(360).passive(),
    ])
    .build();
    s.hero(kunkka).use_item_on("item_harpoon", axe).until_cast();
    s.advance(600.ms());
    s.observe(axe).move_speed.assert_eq(fixed!(100));
}

/// Dota 7.42a delays Chain Frost's next launch after the first impact. `bota` relaunches
/// immediately from `crates/bota_server/src/game/systems/lich.rs:640`.
/// Bug class: tracking projectile bounce cadence.
#[test]
#[ignore = "pv3 RED: W17 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_chain_frost_waits_before_bouncing() {
    let (mut s, [lich, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::LICH)
            .level(6)
            .learn(Ab::CHAIN_FROST, 1)
            .passive(),
        Seat::dire(HeroId::AXE).east(240).level(15).passive(),
        Seat::dire(HeroId::SVEN)
            .offset(240, 100)
            .level(15)
            .passive(),
    ])
    .build();
    let hp_before = s.observe(sven).hp;
    s.hero(lich).cast_on(Ab::CHAIN_FROST, axe).until_hit_on(axe);
    s.advance(200.ms());
    (hp_before - s.observe(sven).hp).assert_eq(0);
}

/// Dota 7.42a soldiers travel out to the ring before attacking. `bota` places them in attack
/// positions with zero initial cooldown in `crates/bota_server/src/game/systems/monkey_king.rs:203`.
/// Bug class: summon activation timing.
#[test]
#[ignore = "pv3 RED: W11 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_wukongs_command_soldiers_do_not_attack_immediately() {
    let (mut s, [monkey, beast]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(19)
            .learn(Ab::WUKONGS_COMMAND, 1)
            .passive(),
        Seat::dire(HeroId::PRIMAL_BEAST)
            .east(240)
            .level(11)
            .passive(),
    ])
    .build();
    let hp_before = s.observe(beast).hp;
    s.hero(monkey)
        .cast_on(Ab::WUKONGS_COMMAND, arena_east(240))
        .until_cast();
    s.advance(500.ms());
    (hp_before - s.observe(beast).hp).assert_eq(0);
}

/// Dota 7.42a leaves Primal Beast's disarmed state clear during Pulverize. `bota` disarms
/// the caster via `PULVERIZE_SELF` in `crates/bota_server/src/game/systems/primal_beast.rs:570`.
/// Bug class: caster channel state.
#[test]
#[ignore = "pv3 RED: W15 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_pulverize_does_not_disarm_its_caster() {
    let (mut s, [beast, axe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .level(18)
            .learn(Ab::PULVERIZE, 3)
            .passive(),
        Seat::dire(HeroId::AXE).east(180).passive(),
    ])
    .build();
    s.hero(beast).cast_on(Ab::PULVERIZE, axe).until_cast();
    s.advance(400.ms());
    s.observe(axe).stunned.assert_true();
    s.observe(beast).disarmed.assert_false();
}

/// Dota 7.42a's Spear of Mars displaces the second hero hit without stunning that hero.
/// `crates/bota_server/src/game/systems/mars.rs:597` uses a push that stuns the secondary victim.
/// Bug class: secondary knockback control.
#[test]
#[ignore = "pv3 RED: W13 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_spear_of_mars_secondary_knockback_does_not_stun() {
    let (mut s, [mars, _axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(9)
            .learn(Ab::MARS_SPEAR, 4)
            .passive(),
        Seat::dire(HeroId::AXE).east(220).passive(),
        Seat::dire(HeroId::SVEN).east(390).passive(),
    ])
    .build();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(500))
        .until_damage_on(sven);
    s.advance(66.ms());
    s.observe(sven).stunned.assert_false();
}

/// Dota 7.42a exposes a tracked hero as visible while Silver Edge's windwalk is active.
/// `crates/bota_server/src/game/project.rs:3601` reports raw concealment as invisibility even
/// when Track supplies True Sight. Bug class: client-visible status projection.
#[test]
#[ignore = "pv3 RED: W01 G-ARCH-1 unit states"]
fn bota_bug_track_clears_invisible_status_during_windwalk() {
    let (mut s, [bounty, pudge]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .level(18)
            .learn(Ab::TRACK, 3)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(260)
            .item("item_silver_edge")
            .passive(),
    ])
    .build();
    s.hero(bounty).cast_on(Ab::TRACK, pudge).until_cast();
    s.hero(pudge).use_item("item_silver_edge").until_cast();
    s.advance(700.ms());
    s.observe(pudge)
        .has_effect(Ef::SILVER_EDGE_INVIS)
        .assert_true();
    s.observe(pudge).invisible.assert_false();
}

/// Dota 7.42a grants no Wandering Waters speed at this riverbank position, (8300, 5000), the
/// nearest spot to the first probe's (8260, 5000) where Dota leaves a hero. `bota` gives Axe
/// the full downstream bonus because `crates/bota_core/src/terrain.rs:97` expands the stream
/// by an extra 384 units in water. Bug class: map stream coverage.
#[test]
#[ignore = "pv3 RED: W06 G-ARCH-6 speed and folds"]
fn bota_bug_wandering_waters_speed_stays_inside_stream() {
    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE)
        .at(Vec2::from_ints(8300, 5000))
        .passive()])
    .build();
    s.advance(500.ms());
    s.hero(axe).face_toward(Vec2::from_ints(8300, 4800));
    s.advance(330.ms());
    s.observe(axe)
        .move_speed
        .assert_near(fixed!(315), fixed!(0.1));
}

/// Dota 7.42a lets Shadow Wave's physical spell damage bypass Resonant Pulse's attack barrier.
/// `bota` gives the shield `BarrierKind::Physical` at
/// `crates/bota_server/src/game/systems/void_spirit.rs:305`. Its damage-type check at
/// `crates/bota_server/src/game/systems/hitting.rs:3336` absorbs physical spells too.
/// Bug class: barrier damage eligibility.
#[test]
#[ignore = "pv3 RED: W03 G-ARCH-5 damage stages"]
fn bota_bug_resonant_pulse_lets_physical_spell_damage_through() {
    let (mut s, [void_spirit, dazzle]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(8)
            .learn(Ab::RESONANT_PULSE, 4)
            .passive(),
        Seat::dire(HeroId::DAZZLE)
            .east(150)
            .level(8)
            .learn(Ab::SHADOW_WAVE, 4)
            .passive(),
    ])
    .build();
    s.hero(void_spirit).cast(Ab::RESONANT_PULSE).until_cast();
    s.advance(700.ms());
    s.observe(void_spirit)
        .has_effect(Ef::RESONANT_PULSE_BARRIER)
        .assert_true();
    let hp_before = s.observe(void_spirit).hp;
    s.hero(dazzle).cast_on(Ab::SHADOW_WAVE, dazzle).until_cast();
    s.advance(200.ms());
    (hp_before - s.observe(void_spirit).hp).assert_gt(0);
}

/// Dota 7.42a disarms Bane while he channels Fiend's Grip on two Soulbound heroes.
/// `crates/bota_server/src/game/systems/bane.rs:490` stores separate victim grips without
/// applying the caster disarm. Bug class: state for a duplicated channel.
#[test]
#[ignore = "pv3 RED: W14 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_soulbind_fiends_grip_disarms_caster() {
    let (mut s, [grim, bane, axe, pudge]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(18)
            .learn(Ab::SOULBIND, 3)
            .passive(),
        Seat::rad(HeroId::BANE)
            .offset(0, 140)
            .level(18)
            .learn(Ab::FIENDS_GRIP, 3)
            .passive(),
        Seat::dire(HeroId::AXE).east(260).level(18).passive(),
        Seat::dire(HeroId::PUDGE)
            .offset(300, 160)
            .level(18)
            .passive(),
    ])
    .build();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, axe)
        .until_effect(axe, Ef::SOULBIND);
    s.advance(300.ms());
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, axe).until_cast();
    s.advance(400.ms());
    s.observe(axe).stunned.assert_true();
    s.observe(pudge).stunned.assert_true();
    s.observe(bane).disarmed.assert_true();
}

/// Dota 7.42a starts attacking the Life Break target after Huskar lands. `bota` finishes
/// the leap at `crates/bota_server/src/game/systems/huskar.rs:512` without an attack follow-up.
/// Bug class: attack order after forced movement.
#[test]
#[ignore = "pv3 RED: W16 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_life_break_starts_attacking_on_landing() {
    let (mut s, [huskar, axe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(15)
            .hp(120)
            .learn(Ab::LIFE_BREAK, 2)
            .learn(Ab::BERSERKERS_BLOOD, 4)
            .passive(),
        Seat::dire(HeroId::AXE).east(260).level(15).passive(),
    ])
    .build();
    s.hero(huskar)
        .cast_on(Ab::LIFE_BREAK, axe)
        .until_damage_on(axe);
    let hp_at_landing = s.observe(axe).hp;
    s.advance(850.ms());
    (hp_at_landing - s.observe(axe).hp).assert_gt(0);
}

/// Dota 7.42a has the melee caster attack the enemy pulled by Draw Forth. `bota` stops at
/// the pull and returns from `crates/bota_server/src/game/systems/item_runtime/movement.rs:307`
/// without ordering the follow-up attack. Bug class: item-specific attack order after a pull.
#[test]
#[ignore = "pv3 RED: W02 G-ARCH-4 motion"]
fn bota_bug_harpoon_draw_forth_starts_attacking_after_pull() {
    let (mut s, [kunkka, axe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .level(12)
            .item("item_harpoon")
            .passive(),
        Seat::dire(HeroId::AXE).east(360).level(15).passive(),
    ])
    .build();
    let hp_before = s.observe(axe).hp;
    s.hero(kunkka).use_item_on("item_harpoon", axe).until_cast();
    s.advance(1.25.s());
    (hp_before - s.observe(axe).hp).assert_gt(0);
}

/// Dota 7.42a casts Eclipse and spends its mana while Lucent Beam is unlearned.
/// `crates/bota_server/src/game/systems/cast.rs:812` rejects the order on that skill check.
/// Bug class is an extra ability prerequisite.
#[test]
#[ignore = "pv3 RED: W04 G-ARCH-3 admission"]
fn bota_bug_eclipse_casts_without_lucent_beam() {
    let (mut s, [luna, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(18)
            .learn(Ab::ECLIPSE, 3)
            .mana(450)
            .passive(),
        Seat::dire(HeroId::AXE).east(240).passive(),
    ])
    .build();
    s.observe(luna).ability(Ab::LUCENT_BEAM).level.assert_eq(0);
    let _ = s.hero(luna).try_cast(Ab::ECLIPSE);
    s.advance(1.s());
    s.observe(luna).mana.assert_lt(300);
}
