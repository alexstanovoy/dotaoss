//! Gameplay divergences verified against live Dota 7.42a (build 6997).
//! Source: rule-parity hunter cobalt, branch ruleparity-cobalt 3592a016.

use bota_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, HeroId};
use bota_testkit::{DurationExt, Seat, TestServer, arena_east, arena_offset, neutral_tier_of};

/// Dota disarms enemies for the Echo Stomp sleep. The sleep modifier at
/// `crates/bota_server/src/game/systems/elder_titan.rs:276` only sets stun.
/// Rule class is sleep status.
#[test]
#[ignore = "pv3 RED: W13 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_echo_stomp_disarms_sleeping_enemies() {
    let (mut s, [titan, axe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .learn(Ab::ECHO_STOMP, 1)
            .passive(),
        Seat::dire(HeroId::AXE).east(165).passive(),
    ])
    .build();
    s.hero(titan).cast(Ab::ECHO_STOMP).until_damage_on(axe);
    s.advance(200.ms());
    let sleeping = s.observe(axe);
    sleeping.stunned.assert_true();
    sleeping.disarmed.assert_true();
}

/// Dota leaves the victim's stunned flag clear during Flamebreak's knockback.
/// `crates/bota_server/src/game/systems/batrider.rs:286` adds a stun to the displacement.
/// Rule class is forced-movement control.
#[test]
#[ignore = "pv3 RED: W24 G-ARCH-4 motion (wire)"]
fn bota_bug_flamebreak_knockback_does_not_stun() {
    let (mut s, [batrider, axe]) = TestServer::arena([
        Seat::rad(HeroId::BATRIDER)
            .learn(Ab::FLAMEBREAK, 1)
            .passive(),
        Seat::dire(HeroId::AXE).east(220).passive(),
    ])
    .build();
    s.hero(batrider)
        .cast_on(Ab::FLAMEBREAK, arena_east(185))
        .until_damage_on(axe);
    s.advance(100.ms());
    s.observe(axe).stunned.assert_false();
}

/// Dota stuns the caster during Manta Style's split invulnerability.
/// `crates/bota_server/src/game/systems/stats.rs:3972` takes the common banish path,
/// which lacks the split's stun. Rule class is item activation status.
#[test]
fn bota_bug_manta_style_stuns_the_caster_during_split() {
    let (mut s, [axe]) =
        TestServer::arena([Seat::rad(HeroId::AXE).item("item_manta").passive()]).build();
    s.hero(axe).use_item("item_manta").until_cast();
    let splitting = s.observe(axe);
    splitting.invulnerable.assert_true();
    splitting.stunned.assert_true();
}

/// Dota starts the cooldown at windup and spends the mana when Hoof Stomp lands.
/// `crates/bota_server/src/game/systems/centaur.rs:82` schedules the windup as a separate effect
/// after the cast, whose normal mana debit is at `crates/bota_server/src/game/systems/cast.rs:652`.
/// Rule class is mana payment timing.
#[test]
#[ignore = "pv3 RED: W19 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_hoof_stomp_spends_mana_when_the_stomp_lands() {
    let (mut s, [centaur]) = TestServer::arena([Seat::rad(HeroId::CENTAUR)
        .learn(Ab::HOOF_STOMP, 1)
        .mana(200)
        .passive()])
    .build();
    let _ = s.hero(centaur).cast(Ab::HOOF_STOMP);
    s.advance(166.ms());
    s.observe(centaur).mana.assert_eq(200);
}

/// Dota leaves Centaur's disarmed flag clear during the Hoof Stomp windup.
/// `crates/bota_server/src/game/systems/centaur.rs:72` applies a disarm throughout the windup.
/// Rule class is windup status.
#[test]
#[ignore = "pv3 RED: W19 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_hoof_stomp_does_not_disarm_centaur_during_windup() {
    let (mut s, [centaur]) = TestServer::arena([Seat::rad(HeroId::CENTAUR)
        .learn(Ab::HOOF_STOMP, 1)
        .passive()])
    .build();
    let _ = s.hero(centaur).cast(Ab::HOOF_STOMP);
    s.advance(166.ms());
    s.observe(centaur).disarmed.assert_false();
}

/// Dota applies phasing when Shadow Realm finishes fading.
/// `crates/bota_server/src/game/systems/dark_willow.rs:306` applies it immediately.
/// Rule class is status activation timing.
#[test]
#[ignore = "pv3 RED: W21 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_shadow_realm_grants_phasing_after_its_fade() {
    let (mut s, [willow]) = TestServer::arena([Seat::rad(HeroId::DARK_WILLOW)
        .learn(Ab::SHADOW_REALM, 1)
        .passive()])
    .build();
    s.hero(willow).cast(Ab::SHADOW_REALM).until_cast();
    s.advance(100.ms());
    s.observe(willow).phased.assert_false();
}

/// Dota phases Crystal Maiden while Crystal Clone slides her.
/// `crates/bota_server/src/game/systems/crystal_maiden.rs:427` schedules the slide without
/// the associated collision state. Rule class is forced-movement collision.
#[test]
#[ignore = "pv3 RED: W21 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_crystal_clone_phases_crystal_maiden_during_the_slide() {
    let (mut s, [maiden]) =
        TestServer::arena([Seat::rad(HeroId::CRYSTAL_MAIDEN).shard().passive()]).build();
    s.hero(maiden)
        .cast_on(Ab::CRYSTAL_CLONE, arena_east(275))
        .until_cast();
    s.advance(100.ms());
    s.observe(maiden).phased.assert_true();
}

/// Dota starts Freezing Field Stop's one-second cooldown as the upgraded field activates.
/// `crates/bota_server/src/game/systems/crystal_maiden.rs:232` applies the field without
/// starting the stop ability's cooldown. Rule class is companion ability activation.
#[test]
#[ignore = "pv3 RED: W21 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_freezing_field_stop_starts_on_cooldown() {
    let (mut s, [maiden]) = TestServer::arena([Seat::rad(HeroId::CRYSTAL_MAIDEN)
        .level(6)
        .learn(Ab::FREEZING_FIELD, 1)
        .scepter()
        .passive()])
    .build();
    s.hero(maiden).cast(Ab::FREEZING_FIELD).until_cast();
    s.advance(166.ms());
    s.observe(maiden)
        .ability(Ab::FREEZING_FIELD_STOP)
        .cooldown
        .assert_gt(0.s());
}

/// Dota triggers Normal Punch on the first eligible melee attack even while Dark Seer stands still.
#[test]
fn bota_bug_normal_punch_can_trigger_without_travelling() {
    let (mut s, [seer, axe]) = TestServer::arena([
        Seat::rad(HeroId::DARK_SEER).scepter().passive(),
        Seat::dire(HeroId::AXE).east(120).passive(),
    ])
    .build();
    let before = s.checkpoint();
    s.hero(seer).attack(axe).until_hit().stop();
    // At zero travel the punch still stuns for 0.2 s. Axe takes
    // ceil(10 × (1 − 25% base resistance − 18 × 0.125% from intelligence)) = 8.
    s.advance(100.ms());
    s.observe(axe).stunned.assert_true();
    s.observe_damage_since(before, axe)
        .by_ability(Ab::NORMAL_PUNCH)
        .assert_eq(8);
    s.advance(100.ms());
    s.observe(seer)
        .ability(Ab::NORMAL_PUNCH)
        .cooldown
        .assert_gt(0.s());
}

/// Dota lets Enchantress remain unstunned during Sproink.
/// `crates/bota_server/src/game/systems/enchantress.rs:589` uses the default carry motion,
/// which stuns the moving unit. Rule class is forced-movement control.
#[test]
#[ignore = "pv3 RED: W24 G-ARCH-4 motion (wire)"]
fn bota_bug_sproink_does_not_stun_enchantress() {
    let (mut s, [enchantress]) =
        TestServer::arena([Seat::rad(HeroId::ENCHANTRESS).shard().passive()]).build();
    s.hero(enchantress).cast(Ab::BUNNY_HOP).until_cast();
    s.advance(100.ms());
    s.observe(enchantress).stunned.assert_false();
}

/// Dota follows Abyssal Blade's Overwhelm with an attack against its target.
/// `crates/bota_server/src/game/systems/support.rs:307` applies the item effect and returns
/// without starting the attack. Rule class is item order follow-up.
#[test]
#[ignore = "pv3 RED: W10 layers of G-ARCH-1/3/4"]
fn bota_bug_overwhelm_follows_with_an_attack() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_abyssal_blade").passive(),
        Seat::dire(HeroId::SVEN).east(120).passive(),
    ])
    .build();
    let before = s.observe(sven).hp;
    s.hero(axe)
        .use_item_on("item_abyssal_blade", sven)
        .until_cast();
    s.advance(1.2.s());
    (before - s.observe(sven).hp).assert_gt(0);
}

/// Dota leaves the ally 110 units to the side of Fissure in place.
/// `crates/bota_server/src/game/components/earthshaker.rs:121` uses the collision radius
/// of the wall plus the unit radius to decide which units to move. Rule class is wall placement.
#[test]
#[ignore = "pv3 RED: W12 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_fissure_leaves_nearby_allies_outside_its_wall_in_place() {
    let at = arena_offset(90, 110);
    let (mut s, [shaker, axe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .learn(Ab::FISSURE, 1)
            .passive(),
        Seat::rad(HeroId::AXE).at(at).passive(),
    ])
    .build();
    s.hero(shaker)
        .cast_on(Ab::FISSURE, arena_east(400))
        .until_cast();
    s.advance(166.ms());
    s.observe(axe).pos.assert_eq(at);
}

/// Dota leaves Scepter Enchant Totem ready after a no-target order.
/// `crates/bota_server/src/game/systems/earthshaker.rs:161` applies the Enchant Totem buff
/// before validating the upgraded spell's target. Rule class is upgraded cast targeting.
#[test]
fn bota_bug_scepter_enchant_totem_requires_a_targeted_order() {
    let (mut s, [shaker]) = TestServer::arena([Seat::rad(HeroId::EARTHSHAKER)
        .learn(Ab::ENCHANT_TOTEM, 1)
        .scepter()
        .passive()])
    .build();
    let _ = s.hero(shaker).try_cast(Ab::ENCHANT_TOTEM);
    s.advance(800.ms());
    s.observe(shaker)
        .ability(Ab::ENCHANT_TOTEM)
        .cooldown
        .assert_eq(0.s());
}

/// Dota phases the first hero carried by Spear of Mars during the flight.
/// `crates/bota_server/src/game/systems/mars.rs:570` applies only `STUNNED` to that hero.
/// Rule class is forced-movement collision.
#[test]
#[ignore = "pv3 RED: W13 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_spear_of_mars_phases_the_hero_it_carries() {
    let (mut s, [mars, axe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).learn(Ab::MARS_SPEAR, 1).passive(),
        Seat::dire(HeroId::AXE).east(210).passive(),
    ])
    .build();
    s.hero(mars)
        .cast_on(Ab::MARS_SPEAR, arena_east(800))
        .until_damage_on(axe);
    s.advance(100.ms());
    let carried = s.observe(axe);
    carried.stunned.assert_true();
    carried.phased.assert_true();
}

/// Dota phases the holder during Silver Edge's fade while they are still visible.
/// `crates/bota_server/src/game/systems/stats.rs:4266` gates collision and invisibility on
/// the same fade timer. Rule class is item status activation timing.
#[test]
fn bota_bug_silver_edge_phases_its_user_during_fade() {
    let (mut s, [axe]) =
        TestServer::arena([Seat::rad(HeroId::AXE).item("item_silver_edge").passive()]).build();
    s.hero(axe).use_item("item_silver_edge").until_cast();
    s.advance(100.ms());
    let fading = s.observe(axe);
    fading.invisible.assert_false();
    fading.phased.assert_true();
}

/// Dota deals the first Ignite burn when the projectile hits.
#[test]
fn bota_bug_ignite_burns_on_projectile_impact() {
    let (mut s, [ogre, axe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI).learn(Ab::IGNITE, 1).passive(),
        Seat::dire(HeroId::AXE).east(180).passive(),
    ])
    .build();
    let before = s.checkpoint();
    s.hero(ogre)
        .cast_on(Ab::IGNITE, axe)
        .until_effect(axe, Ef::OGRE_IGNITE);
    // One burn against level-one Axe is ceil(10 × (1 − 27.25%)) = 8.
    s.observe_damage_since(before, axe)
        .by_ability(Ab::IGNITE)
        .assert_eq(8);

    let again = s.checkpoint();
    s.hero(ogre).refresh().cast_on(Ab::IGNITE, axe).until_cast();
    // At speed 1000 the second shot covers 180 units in 6 ticks, well
    // before the first burn's one-second interval would have elapsed.
    s.advance(s.ticks_to_dur(6));
    s.observe_damage_since(again, axe)
        .by_ability(Ab::IGNITE)
        .assert_eq(8);
}

/// Dota adds True Form's full health bonus to the druid's current health.
/// `crates/bota_server/src/game/systems/lone_druid.rs:1058` only raises maximum health,
/// leaving the stat refresh to preserve the health ratio. Rule class is transformation health.
#[test]
#[ignore = "pv3 RED: W11 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_true_form_adds_its_full_health_bonus_to_current_health() {
    let (mut s, [druid]) = TestServer::arena([Seat::rad(HeroId::LONE_DRUID)
        .level(6)
        .learn(Ab::LONE_DRUID_TRUE_FORM, 1)
        .hp(200)
        .passive()])
    .build();
    s.hero(druid).cast(Ab::LONE_DRUID_TRUE_FORM).until_cast();
    s.advance(2.s());
    s.observe(druid).hp.assert_ge(700);
}

/// Dota leaves the first target unharmed during Lightning Storm's initial jump delay.
#[test]
fn bota_bug_lightning_storm_waits_before_striking_its_first_target() {
    let (mut s, [leshrac, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .learn(Ab::LIGHTNING_STORM, 1)
            .passive(),
        Seat::dire(HeroId::AXE).east(170).hp(500).passive(),
        Seat::dire(HeroId::SVEN).east(400).hp(500).passive(),
    ])
    .build();
    s.hero(leshrac)
        .cast_on(Ab::LIGHTNING_STORM, axe)
        .until_cast();
    s.advance(100.ms());
    s.observe(axe).hp.assert_ge(500);
    // jump_delay = 0.25 s × 30 Hz = 7.5 ticks, rounded up to 8. Three have elapsed.
    s.advance(s.ticks_to_dur(4));
    s.observe(axe).hp.assert_ge(500);
    s.advance(s.ticks_to_dur(1));
    s.observe(axe).hp.assert_lt(500);
    s.observe(sven).hp.assert_ge(500);
    // Two jumps take 0.5 s in total, exactly 15 ticks after cast.
    s.advance(s.ticks_to_dur(7));
    s.observe(sven).hp.assert_lt(500);
}

/// Dota waits for the attack windup to finish before charging mana for Walrus PUNCH!
/// `crates/bota_server/src/game/systems/tusk.rs:411` resolves the attack immediately on cast,
/// so the cast pays at once. Rule class is attack ability windup.
#[test]
#[ignore = "pv3 RED: W19 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_walrus_punch_spends_mana_after_the_attack_windup() {
    let (mut s, [tusk, axe]) = TestServer::arena([
        Seat::rad(HeroId::TUSK)
            .level(6)
            .learn(Ab::WALRUS_PUNCH, 1)
            .mana(200)
            .passive(),
        Seat::dire(HeroId::AXE).east(120).passive(),
    ])
    .build();
    let _ = s.hero(tusk).cast_on(Ab::WALRUS_PUNCH, axe);
    s.advance(100.ms());
    s.observe(tusk).mana.assert_eq(200);
}

/// Dota starts Voodoo Switcheroo's cooldown even with Death Ward unlearned.
/// `crates/bota_server/src/game/systems/witch_doctor.rs:849` requires a Death Ward rank.
/// Rule class is upgrade ability cast eligibility.
#[test]
#[ignore = "pv3 RED: W20 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_switcheroo_starts_cooldown_without_death_ward_learned() {
    let (mut s, [doctor]) =
        TestServer::arena([Seat::rad(HeroId::WITCH_DOCTOR).shard().passive()]).build();
    let _ = s.hero(doctor).try_cast(Ab::VOODOO_SWITCHEROO);
    s.advance(400.ms());
    s.observe(doctor)
        .ability(Ab::VOODOO_SWITCHEROO)
        .cooldown
        .assert_gt(0.s());
}

/// Dota can bounce Paralyzing Cask to a farther enemy within range.
/// `crates/bota_server/src/game/systems/witch_doctor.rs:1142` selects the nearest
/// enemy on every bounce. Rule class is projectile retargeting.
#[test]
#[ignore = "pv3 RED: W20 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_paralyzing_cask_can_bounce_beyond_the_nearest_enemy() {
    let (mut s, [doctor, first, nearest, farther]) = TestServer::arena([
        Seat::rad(HeroId::WITCH_DOCTOR)
            .level(7)
            .learn(Ab::PARALYZING_CASK, 4)
            .passive(),
        Seat::dire(HeroId::AXE).level(18).east(140).passive(),
        Seat::dire(HeroId::SVEN).level(18).east(235).passive(),
        Seat::dire(HeroId::LINA).level(18).east(550).passive(),
    ])
    .build();
    let before = s.checkpoint();
    for _ in 0..2 {
        s.hero(doctor)
            .refresh_hero(true, true)
            .cast_on(Ab::PARALYZING_CASK, first)
            .until_cast();
        s.advance(3.2.s());
    }
    s.observe(first).alive.assert_true();
    s.observe(nearest).alive.assert_true();
    s.observe_damage_since(before, farther).assert_gt(0);
}

/// Dota leaves Hunter's Boomerang ready when Hoodwink issues a unit cast on herself.
/// `crates/bota_server/src/game/systems/hoodwink.rs:845` accepts her own unit target as a point.
/// Rule class is self-target eligibility.
#[test]
#[ignore = "pv3 RED: W20 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_hunters_boomerang_rejects_the_caster_as_a_unit_target() {
    let (mut s, [hoodwink]) =
        TestServer::arena([Seat::rad(HeroId::HOODWINK).shard().passive()]).build();
    let _ = s
        .hero(hoodwink)
        .try_cast_on(Ab::HOODWINK_HUNTERS_BOOMERANG, hoodwink);
    s.advance(550.ms());
    s.observe(hoodwink)
        .ability(Ab::HOODWINK_HUNTERS_BOOMERANG)
        .cooldown
        .assert_eq(0.s());
}

/// Dota starts Holy Persuasion's recall cooldown when Chen casts it on himself with no converts.
/// `crates/bota_server/src/game/systems/chen.rs:409` rejects the cast on an empty control group.
/// Rule class is self-cast eligibility.
#[test]
#[ignore = "pv3 RED: W11 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_chen_can_cast_holy_persuasion_on_himself_without_converts() {
    let (mut s, [chen]) = TestServer::arena([Seat::rad(HeroId::CHEN)
        .learn(Ab::HOLY_PERSUASION, 1)
        .passive()])
    .build();
    let _ = s.hero(chen).try_cast_on(Ab::HOLY_PERSUASION, chen);
    s.advance(800.ms());
    s.observe(chen)
        .ability(Ab::HOLY_PERSUASION)
        .cooldown
        .assert_gt(0.s());
}

/// Dota starts Death Seeker's cooldown on an explicit self-cast.
/// `crates/bota_server/src/game/systems/necrophos.rs:261` rejects the caster as a target.
/// Rule class is self-target eligibility.
#[test]
#[ignore = "pv3 RED: W12 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_death_seeker_can_target_necrophos_himself() {
    let (mut s, [necro]) = TestServer::arena([Seat::rad(HeroId::NECROPHOS)
        .learn(Ab::DEATH_PULSE, 1)
        .shard()
        .passive()])
    .build();
    let _ = s.hero(necro).try_cast_on(Ab::DEATH_SEEKER, necro);
    s.advance(700.ms());
    s.observe(necro)
        .ability(Ab::DEATH_SEEKER)
        .cooldown
        .assert_gt(0.s());
}

/// Dota spends Death Seeker's cooldown and leaves Necrophos in place when Death Pulse is unlearned.
/// `crates/bota_server/src/game/systems/necrophos.rs:269` launches the travel projectile even when
/// the linked Death Pulse rank is zero. Rule class is upgrade ability prerequisite.
#[test]
#[ignore = "pv3 RED: W12 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_death_seeker_does_not_move_necrophos_without_death_pulse() {
    let (mut s, [necro, axe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS).shard().passive(),
        Seat::dire(HeroId::AXE).east(250).passive(),
    ])
    .build();
    let origin = s.observe(necro).pos.value();
    s.hero(necro).cast_on(Ab::DEATH_SEEKER, axe).until_cast();
    s.advance(1.s());
    let caster = s.observe(necro);
    caster.ability(Ab::DEATH_SEEKER).cooldown.assert_gt(0.s());
    caster.pos.assert_eq(origin);
}

/// Dota's Death Seeker lands and emits Death Pulse while its enemy target stays corporeal.
/// `crates/bota_server/src/game/systems/necrophos.rs:330` applies the former ethereal effect
/// on arrival. Rule class is projectile impact status.
#[test]
#[ignore = "pv3 RED: W12 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_death_seeker_leaves_an_enemy_target_corporeal() {
    let (mut s, [necro, axe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .learn(Ab::DEATH_PULSE, 1)
            .shard()
            .passive(),
        Seat::dire(HeroId::AXE).east(250).passive(),
    ])
    .build();
    let before = s.checkpoint();
    s.hero(necro).cast_on(Ab::DEATH_SEEKER, axe).until_cast();
    s.advance(900.ms());
    s.observe_damage_since(before, axe).assert_gt(0);
    s.observe(axe).ethereal.assert_false();
}

/// The first volley lands behind the aim point. The second lands on it.
#[test]
fn bota_bug_gorgons_grasp_waits_for_its_first_volley_to_land() {
    // With 170% spread and radii 150, 200, 250 the centers are
    // 120 - 150 × 1.7, 120, and 120 + 200 × 1.7.
    let (mut s, [medusa, axe, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .learn(Ab::GORGON_GRASP, 1)
            .passive(),
        Seat::dire(HeroId::AXE).east(120).passive(),
        Seat::dire(HeroId::SVEN).east(-135).passive(),
        Seat::dire(HeroId::PUDGE).east(460).passive(),
    ])
    .build();
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(120))
        .until_cast();
    // delay = 0.8 s, then volley_interval = 0.25 s between impacts.
    s.advance(900.ms());
    s.observe(sven).rooted.assert_true();
    s.observe(axe).rooted.assert_false();
    s.advance(150.ms());
    s.observe(axe).rooted.assert_true();
    s.observe(pudge).rooted.assert_false();
    s.advance(250.ms());
    s.observe(pudge).rooted.assert_true();
}

/// Dota starts Work Horse's cooldown when the cart disappears.
/// `crates/bota_server/src/game/systems/centaur.rs:358` returns to the normal cast cooldown
/// path at the start of the cart. Rule class is cooldown start timing.
#[test]
#[ignore = "pv3 RED: W19 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_work_horse_starts_its_cooldown_when_the_cart_expires() {
    let (mut s, [centaur]) = TestServer::arena([Seat::rad(HeroId::CENTAUR)
        .level(6)
        .learn(Ab::STAMPEDE, 1)
        .scepter()
        .passive()])
    .build();
    s.hero(centaur).cast(Ab::WORK_HORSE).until_cast();
    // The cart lasts 6 seconds and the cooldown is 35 seconds.
    s.advance(36.s());
    s.observe(centaur)
        .ability(Ab::WORK_HORSE)
        .cooldown
        .assert_gt(0.s());
}

/// Dota allows Aphotic Shield on an ally protected by Black King Bar.
/// `crates/bota_server/src/game/match_world.rs:1599` treats debuff immunity as magic immunity
/// for the allied target filter. Rule class is allied targeting under debuff immunity.
#[test]
fn bota_bug_aphotic_shield_can_target_a_debuff_immune_ally() {
    let (mut s, [abaddon, axe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .learn(Ab::APHOTIC_SHIELD, 1)
            .passive(),
        Seat::rad(HeroId::AXE)
            .east(150)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.observe(axe).debuff_immune.assert_true();
    let _ = s.hero(abaddon).try_cast_on(Ab::APHOTIC_SHIELD, axe);
    s.advance(500.ms());
    s.observe(abaddon)
        .ability(Ab::APHOTIC_SHIELD)
        .cooldown
        .assert_gt(0.s());
}

/// Dota lets a rooted Enchantress cast Sproink and leap.
/// `crates/bota_server/src/game/systems/enchantress.rs:539` refuses the cast while rooted.
/// Rule class is cast eligibility under root.
#[test]
#[ignore = "pv3 RED: W16 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_sproink_can_cast_while_enchantress_is_rooted() {
    let (mut s, [enchantress]) =
        TestServer::arena([Seat::rad(HeroId::ENCHANTRESS).shard().passive()]).build();
    s.hero(enchantress)
        .control(enchantress, ControlKind::Root, 3.s());
    s.observe(enchantress).rooted.assert_true();
    let _ = s.hero(enchantress).try_cast(Ab::BUNNY_HOP);
    s.advance(500.ms());
    s.observe(enchantress)
        .ability(Ab::BUNNY_HOP)
        .cooldown
        .assert_gt(0.s());
}

/// Dota preserves Scurry's second charge on an immediate repeat cast.
/// `crates/bota_server/src/game/systems/hoodwink.rs:678` consumes the charge and reapplies
/// the effect. Rule class is charge recast eligibility.
#[test]
#[ignore = "pv3 RED: W20 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_scurry_preserves_the_second_charge_on_an_immediate_recast() {
    let (mut s, [hoodwink]) = TestServer::arena([Seat::rad(HeroId::HOODWINK)
        .level(7)
        .learn(Ab::HOODWINK_SCURRY, 4)
        .passive()])
    .build();
    s.hero(hoodwink).cast(Ab::HOODWINK_SCURRY).until_cast();
    s.advance(100.ms());
    let _ = s.hero(hoodwink).try_cast(Ab::HOODWINK_SCURRY);
    s.advance(100.ms());
    s.observe(hoodwink)
        .ability(Ab::HOODWINK_SCURRY)
        .charges
        .assert_eq(1);
}

/// Dota keeps Hoodwink phased during Sharpshooter's recoil after the disarm ends.
/// `crates/bota_server/src/game/systems/hoodwink.rs:1216` only grants flight to the recoil.
/// Rule class is forced-movement collision.
#[test]
#[ignore = "pv3 RED: W20 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_sharpshooter_phases_hoodwink_during_recoil() {
    let (mut s, [hoodwink]) = TestServer::arena([Seat::rad(HeroId::HOODWINK)
        .level(6)
        .learn(Ab::HOODWINK_SHARPSHOOTER, 1)
        .passive()])
    .build();
    s.hero(hoodwink)
        .cast_on(Ab::HOODWINK_SHARPSHOOTER, arena_east(500))
        .until_cast();
    s.observe(hoodwink).disarmed.assert_true();
    let _ = s.hero(hoodwink).try_cast(Ab::HOODWINK_SHARPSHOOTER_RELEASE);
    s.advance(166.ms());
    let recoil = s.observe(hoodwink);
    recoil.disarmed.assert_false();
    recoil.phased.assert_true();
}

/// Dota leaves Largo's disarmed flag clear after entering Amphibian Rhapsody
/// before playing a song. `crates/bota_server/src/game/systems/largo.rs:813`
/// attaches the disarm to the stance itself. Rule class is stance status.
#[test]
#[ignore = "pv3 RED: W12 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_entering_amphibian_rhapsody_does_not_immediately_disarm_largo() {
    let (mut s, [largo]) = TestServer::arena([Seat::rad(HeroId::LARGO)
        .level(6)
        .learn(Ab::AMPHIBIAN_RHAPSODY, 1)
        .passive()])
    .build();
    let _ = s.hero(largo).cast(Ab::AMPHIBIAN_RHAPSODY);
    s.advance(300.ms());
    s.observe(largo).disarmed.assert_false();
}

/// Dota leaves Mjollnir ready when its target is an invulnerable ally.
/// `crates/bota_server/src/game/systems/item_runtime/special.rs:738` accepts that ally
/// and grants Static Charge. Rule class is item targeting under invulnerability.
#[test]
fn bota_bug_mjollnir_cannot_apply_static_charge_to_an_invulnerable_ally() {
    let (mut s, [holder, ally]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_mjollnir").passive(),
        Seat::rad(HeroId::LINA).east(130).passive(),
    ])
    .build();
    s.hero(ally).invulnerable(true);
    s.observe(ally).invulnerable.assert_true();
    let _ = s.hero(holder).try_use_item_on("item_mjollnir", ally);
    s.advance(300.ms());
    s.observe(holder)
        .item("item_mjollnir")
        .cooldown
        .assert_eq(0.s());
}

/// Dota starts Psychic Headband's cooldown on a debuff-immune enemy and suppresses the push.
/// `crates/bota_server/src/game/systems/item_runtime.rs:98` rejects the target entirely.
/// Rule class is enemy item targeting under debuff immunity.
#[test]
#[ignore = "pv3 RED: W10 layers of G-ARCH-1/3/4"]
fn bota_bug_psychic_headband_can_target_a_debuff_immune_enemy() {
    let headband = "item_psychic_headband";
    let (mut s, [holder, enemy]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .neutral(
                neutral_tier_of(headband).expect("Psychic Headband has a tier"),
                headband,
                None,
            )
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(150)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();
    s.hero(enemy).use_item("item_black_king_bar").until_cast();
    s.observe(enemy).debuff_immune.assert_true();
    let _ = s.hero(holder).try_use_item_on(headband, enemy);
    s.advance(300.ms());
    s.observe(holder).item(headband).cooldown.assert_gt(0.s());
}

/// Dota spends a Holy Locket charge on a living allied illusion.
/// `crates/bota_server/src/game/systems/item_runtime/charges.rs:170` requires a real hero.
/// Rule class is item targeting of illusions.
#[test]
#[ignore = "pv3 RED: W10 layers of G-ARCH-1/3/4"]
fn bota_bug_holy_locket_can_spend_a_charge_on_an_allied_illusion() {
    let (mut s, [holder, ally]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_holy_locket").passive(),
        Seat::rad(HeroId::LINA)
            .east(130)
            .item("item_manta")
            .passive(),
    ])
    .build();
    s.hero(ally).use_item("item_manta").until_cast();
    s.advance(400.ms());
    let illusion = s.illusion(ally, 0);
    s.observe(holder)
        .item("item_holy_locket")
        .charges
        .assert_eq(1);
    let _ = s.hero(holder).try_use_item_on("item_holy_locket", illusion);
    s.advance(300.ms());
    s.observe(holder)
        .item("item_holy_locket")
        .charges
        .assert_eq(0);
}

/// Dota leaves Phantom Rush ready when its automatic activation is toggled.
/// `crates/bota_server/src/game/systems/cast.rs:417` applies the default cooldown after
/// `crates/bota_server/src/game/systems/phantom_lancer.rs:585` toggles the setting.
/// Rule class is toggle cooldown.
#[test]
fn bota_bug_toggling_phantom_rush_does_not_start_its_cooldown() {
    let (mut s, [lancer]) = TestServer::arena([Seat::rad(HeroId::PHANTOM_LANCER)
        .learn(Ab::PHANTOM_RUSH, 1)
        .passive()])
    .build();
    let _ = s.hero(lancer).try_cast(Ab::PHANTOM_RUSH);
    s.advance(300.ms());
    s.observe(lancer)
        .ability(Ab::PHANTOM_RUSH)
        .cooldown
        .assert_eq(0.s());
}

/// Dota keeps Tricks of the Trade ready while Riki is rooted.
/// `crates/bota_server/src/game/systems/riki.rs:158` accepts the ground cast under root
/// and starts the channel. Rule class is cast eligibility under root.
#[test]
fn bota_bug_tricks_of_the_trade_is_unavailable_while_riki_is_rooted() {
    let (mut s, [riki]) = TestServer::arena([Seat::rad(HeroId::RIKI)
        .learn(Ab::TRICKS_OF_THE_TRADE, 1)
        .passive()])
    .build();
    s.hero(riki).control(riki, ControlKind::Root, 3.s());
    s.observe(riki).rooted.assert_true();
    let _ = s
        .hero(riki)
        .try_cast_on(Ab::TRICKS_OF_THE_TRADE, arena_east(200));
    s.advance(700.ms());
    s.observe(riki)
        .ability(Ab::TRICKS_OF_THE_TRADE)
        .cooldown
        .assert_eq(0.s());
}

/// Dota gives Riki the ethereal flag during Tricks of the Trade.
/// `crates/bota_server/src/game/systems/stats.rs:3973` applies the generic banish flags
/// for the channel without setting Ethereal. Rule class is channel status.
#[test]
#[ignore = "pv3 RED: W11 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_tricks_of_the_trade_makes_riki_ethereal() {
    let (mut s, [riki]) = TestServer::arena([Seat::rad(HeroId::RIKI)
        .learn(Ab::TRICKS_OF_THE_TRADE, 1)
        .passive()])
    .build();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, arena_east(160))
        .until_cast();
    s.advance(166.ms());
    let channeling = s.observe(riki);
    channeling.invulnerable.assert_true();
    channeling.ethereal.assert_true();
}

/// Dota leaves Bodyguard ready when Marci targets an allied illusion.
/// `crates/bota_server/src/game/systems/marci.rs:337` accepts the illusion as a hero target.
/// Rule class is spell targeting of illusions.
#[test]
#[ignore = "pv3 RED: W12 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_bodyguard_refuses_an_allied_illusion() {
    let (mut s, [marci, ally]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .learn(Ab::MARCI_BODYGUARD, 1)
            .passive(),
        Seat::rad(HeroId::LINA)
            .east(130)
            .item("item_manta")
            .passive(),
    ])
    .build();
    s.hero(ally).use_item("item_manta").until_cast();
    s.advance(400.ms());
    let illusion = s.illusion(ally, 0);
    let _ = s.hero(marci).try_cast_on(Ab::MARCI_BODYGUARD, illusion);
    s.advance(600.ms());
    s.observe(marci)
        .ability(Ab::MARCI_BODYGUARD)
        .cooldown
        .assert_eq(0.s());
}
