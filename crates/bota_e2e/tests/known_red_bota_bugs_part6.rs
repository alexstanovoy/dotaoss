//! Gameplay divergences verified against live Dota 7.42a (build 6997).
//! Source: rule-parity hunter amber, branch ruleparity-amber ca2c30ee.

use bota_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, Vec2, fixed};
use bota_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

/// Dota phases the thrown unit throughout Toss. bota stuns it and leaves collision enabled.
/// The Toss modifier at `crates/bota_server/src/game/systems/tiny.rs:389` omits phasing.
#[test]
#[ignore = "pv3 RED: W11 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_tiny_toss_phases_the_airborne_unit() {
    let (mut s, [tiny, foe]) = TestServer::arena([
        Seat::rad(HeroId::TINY).learn(Ab::TINY_TOSS, 1).passive(),
        Seat::dire(HeroId::SVEN).east(120).passive(),
    ])
    .build();
    s.hero(tiny).cast_on(Ab::TINY_TOSS, foe).until_cast();
    s.advance(166.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(foe).phased.assert_true();
}

/// Dota keeps Malefice's scheduled pulses under status resistance. bota ends the parent
/// debuff before the second pulse. `crates/bota_server/src/game/systems/enigma.rs:149`
/// uses the same duration scaling as an ordinary hostile debuff.
#[test]
#[ignore = "pv3 RED: W07 G-ARCH-2 status resistance"]
fn bota_bug_malefice_keeps_pulsing_under_status_resistance() {
    let (mut s, [enigma, ursa]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(7)
            .learn(Ab::MALEFICE, 4)
            .passive(),
        Seat::dire(HeroId::URSA)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .item("item_sange_and_yasha")
            .east(230)
            .passive(),
    ])
    .build();
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(enigma)
        .cast_on(Ab::MALEFICE, ursa)
        .until_hit_on(ursa);
    let first_pulse = s.checkpoint();
    s.advance(2.3.s());
    s.observe_damage_since(first_pulse, ursa)
        .by_ability(Ab::MALEFICE)
        .assert_gt(0);
}

/// Dota slows an idle enemy who faces Enigma. `enigma.rs:762` tests the unit's facing
/// for every enemy in range, so bota excludes the idle hero from the aura.
#[test]
#[ignore = "pv3 RED: W07 G-ARCH-2 status resistance"]
fn bota_bug_event_horizon_slows_an_idle_enemy_facing_enigma() {
    let enigma_position = ARENA_WEST;
    let (mut s, [_, sven]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).at(enigma_position).passive(),
        Seat::dire(HeroId::SVEN)
            .at(enigma_position + Vec2::from_ints(500, 0))
            .facing(enigma_position)
            .passive(),
    ])
    .build();
    s.advance(500.ms());
    // Level 1 Event Horizon reduces Sven's base 325 movement speed by 6%.
    s.observe(sven)
        .move_speed
        .assert_near(fixed!(305.5), fixed!(0.001));
}

/// The caster phases on Glacier's hill. The hilltop modifier omits phasing
/// at `crates/bota_server/src/game/systems/drow_ranger.rs:626`.
#[test]
#[ignore = "pv3 RED: W08 G-ARCH-7 cast settlement"]
fn bota_bug_glacier_phases_drow_on_the_hill() {
    let (mut s, [drow, _]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER).shard().passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(drow).cast(Ab::GLACIER).until_cast();
    s.advance(166.ms());
    s.observe(drow).phased.assert_true();
}

/// Tidal Wave phases the disarmed target during displacement. The modifier at
/// `crates/bota_server/src/game/systems/kunkka.rs:1014` sets only the disarm.
#[test]
#[ignore = "pv3 RED: W02 G-ARCH-4 motion"]
fn bota_bug_tidal_wave_phases_the_displaced_target() {
    let (mut s, [kunkka, foe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).shard().passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(kunkka)
        .cast_on(Ab::TIDAL_WAVE, arena_east(145))
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe(foe).disarmed.assert_true();
    s.observe(foe).phased.assert_true();
}

/// Dota lets the user hop without a stun. The default carry motion at
/// `crates/bota_server/src/game/systems/item_runtime/neutral.rs:716` stuns them.
#[test]
#[ignore = "pv3 RED: W10 layers of G-ARCH-1/3/4"]
fn bota_bug_pogo_stick_keeps_the_user_unstunned_while_hopping() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_pogo_stick").passive(),
        Seat::dire(HeroId::SVEN).east(160).passive(),
    ])
    .build();
    s.hero(axe).use_item("item_pogo_stick").until_cast();
    s.advance(166.ms());
    s.observe(axe).stunned.assert_false();
}

/// Fallen Sky makes its airborne caster ethereal. The Manta Phase state at
/// `crates/bota_server/src/game/systems/item_runtime/neutral.rs:1276` omits that flag.
#[test]
#[ignore = "pv3 RED: W10 layers of G-ARCH-1/3/4"]
fn bota_bug_fallen_sky_makes_the_caster_ethereal_during_descent() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_fallen_sky").passive(),
        Seat::dire(HeroId::SVEN).east(160).passive(),
    ])
    .build();
    s.hero(axe)
        .use_item_on("item_fallen_sky", arena_east(350))
        .until_cast();
    s.advance(166.ms());
    s.observe(axe).invulnerable.assert_true();
    s.observe(axe).ethereal.assert_true();
}

/// Dota's Disruption target is stunned and invulnerable with its phased flag clear.
/// `crates/bota_server/src/game/systems/shadow_demon.rs:237` sets the phased flag.
#[test]
#[ignore = "pv3 RED: W12 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_disruption_does_not_phase_the_banished_target() {
    let (mut s, [shadow_demon, foe]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_DEMON)
            .learn(Ab::DISRUPTION, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(shadow_demon)
        .cast_on(Ab::DISRUPTION, foe)
        .until_cast();
    s.advance(166.ms());
    s.observe(foe).stunned.assert_true();
    s.observe(foe).invulnerable.assert_true();
    s.observe(foe).phased.assert_false();
}

/// Dota casts Rock Throw within its minimum landing distance and can damage
/// a nearby enemy. `crates/bota_server/src/game/systems/primal_beast.rs:489`
/// aborts the cast at short aim points.
#[test]
#[ignore = "pv3 RED: W15 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_rock_throw_casts_at_nearby_aim_points() {
    let (mut s, [primal_beast, foe]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST).level(18).shard().passive(),
        Seat::dire(HeroId::SVEN).east(450).level(18).passive(),
    ])
    .build();
    let before = s.checkpoint();
    let _ = s
        .hero(primal_beast)
        .try_cast_on(Ab::ROCK_THROW, arena_east(450));
    s.advance(2.1.s());
    s.observe_damage_since(before, foe)
        .by_ability(Ab::ROCK_THROW)
        .assert_gt(0);
}

/// Dota shows a cooldown while Spirit Breaker is charging. The cast returns
/// a zero cooldown at `crates/bota_server/src/game/systems/spirit_breaker.rs:124`.
#[test]
#[ignore = "pv3 RED: W16 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_charge_of_darkness_shows_its_cooldown_during_the_charge() {
    let (mut s, [spirit_breaker, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .learn(Ab::CHARGE_OF_DARKNESS, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(450).passive(),
    ])
    .build();
    s.hero(spirit_breaker)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(spirit_breaker, Ef::CHARGE_OF_DARKNESS);
    s.advance(100.ms());
    s.observe(spirit_breaker).phased.assert_true();
    s.observe(spirit_breaker)
        .ability(Ab::CHARGE_OF_DARKNESS)
        .cooldown
        .assert_gt(0.ms());
}

/// During the Onslaught rush, Dota reduces ordinary walking speed to its
/// movement floor. The rush state at `crates/bota_server/src/game/systems/primal_beast.rs:203`
/// leaves bota's walking speed unchanged.
#[test]
#[ignore = "pv3 RED: W15 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_onslaught_suppresses_walking_speed_during_the_rush() {
    let (mut s, [primal_beast, _]) = TestServer::arena([
        Seat::rad(HeroId::PRIMAL_BEAST)
            .learn(Ab::ONSLAUGHT, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(primal_beast)
        .cast_on(Ab::ONSLAUGHT, arena_east(145))
        .until_effect(primal_beast, Ef::ONSLAUGHT_RUSH);
    s.advance(100.ms());
    // The walk speed exported by build 6997 has a 0.001 positive floor.
    s.observe(primal_beast)
        .move_speed
        .assert_near(fixed!(0), fixed!(0.002));
}

/// Dota stuns Alchemist during Chemical Rage's 350 ms transformation.
/// `crates/bota_server/src/game/systems/alchemist.rs:562` grants the rage buff immediately.
#[test]
#[ignore = "pv3 RED: W12 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_chemical_rage_stuns_alchemist_during_transformation() {
    let (mut s, [alchemist, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(6)
            .learn(Ab::CHEMICAL_RAGE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(alchemist).cast(Ab::CHEMICAL_RAGE).until_cast();
    s.advance(166.ms());
    s.observe(alchemist).stunned.assert_true();
}

/// Dota subtracts Raindrop's block before magic resistance. The inventory block at
/// `crates/bota_server/src/game/systems/hitting.rs:3823` subtracts it from mitigated damage.
#[test]
#[ignore = "pv3 RED: W03 G-ARCH-5 damage stages"]
fn bota_bug_infused_raindrop_blocks_magical_damage_before_resistance() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(18)
            .item("item_infused_raindrop")
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    let before = s.checkpoint();
    s.hero(foe).hit(axe, 400, DamageKind::Magical);
    s.advance(33.ms());
    // The damage event rounds (400 - 120) × (1 - 0.3065) up to 195.
    s.observe_damage_since(before, axe).assert_eq(195);
}

/// Tree Dance disarms Monkey King while he perches. The perch modifier in
/// `crates/bota_server/src/game/systems/monkey_king.rs:1282` omits the disarm.
#[test]
#[ignore = "pv3 RED: W11 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_tree_dance_disarms_monkey_king_on_the_perch() {
    let origin = ARENA_WEST;
    let tree = origin + Vec2::from_ints(145, 0);
    let (mut s, [monkey_king, _]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .at(origin)
            .learn(Ab::TREE_DANCE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(origin + Vec2::from_ints(350, 0))
            .passive(),
    ])
    .build();
    s.plant_tree(monkey_king, tree);
    s.hero(monkey_king)
        .cast_on(Ab::TREE_DANCE, tree)
        .until_cast();
    s.advance(333.ms());
    s.observe(monkey_king).phased.assert_true();
    s.observe(monkey_king).disarmed.assert_true();
}

/// Will-O-Wisp lowers the pulled target's movement speed to 60. The hypnosis
/// state at `crates/bota_server/src/game/systems/keeper_of_the_light.rs:28`
/// applies control flags without changing the movement speed.
#[test]
#[ignore = "pv3 RED: W17 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_will_o_wisp_limits_movement_speed_during_hypnosis() {
    let (mut s, [keeper, foe]) = TestServer::arena([
        Seat::rad(HeroId::KEEPER_OF_THE_LIGHT).scepter().passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(keeper)
        .cast_on(Ab::WILL_O_WISP, arena_east(145))
        .until_effect(foe, Ef::WILL_O_WISP);
    s.advance(100.ms());
    s.observe(foe)
        .move_speed
        .assert_near(fixed!(60), fixed!(0.001));
}

/// Berserker's Sabatons add active armor once their strength ramp completes.
/// `crates/bota_server/src/game/systems/stats.rs:4332` applies it at toggle time.
#[test]
#[ignore = "pv3 RED: W06 G-ARCH-6 speed and folds"]
fn bota_bug_berserkers_sabatons_delay_the_bonus_armor() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(18)
            .item("item_berserkers_sabatons")
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(axe).use_item("item_berserkers_sabatons");
    s.advance(166.ms());
    s.observe(axe).phased.assert_true();
    // Level 18 Axe with the Sabatons' passive armor has 17.25 armor.
    s.observe(axe)
        .armor
        .assert_near(fixed!(17.25), fixed!(0.001));
}

/// Wolf Bite only transforms an ally once Lycan has learned Shapeshift.
/// `crates/bota_server/src/game/systems/lycan.rs:406` substitutes rank one for rank zero.
#[test]
#[ignore = "pv3 RED: W11 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_wolf_bite_requires_a_learned_shapeshift_to_transform_its_target() {
    let (mut s, [lycan, ally]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(18)
            .item("item_ultimate_scepter")
            .passive(),
        Seat::rad(HeroId::SVEN).east(145).level(18).passive(),
    ])
    .build();
    let _ = s.hero(lycan).try_cast_on(Ab::WOLF_BITE, ally);
    s.advance(2.s());
    s.observe(ally)
        .move_speed
        .assert_near(fixed!(325), fixed!(0.001));
}

/// Dota accepts an explicit self target for Famango. The ordinary aim check in
/// `crates/bota_core/src/order_rules.rs:251` refuses the optional unit target.
#[test]
#[ignore = "pv3 RED: W04 G-ARCH-3 admission"]
fn bota_bug_famango_accepts_an_explicit_self_target() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item("item_famango")
            .mana(50)
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    let _ = s.hero(axe).try_use_item_on("item_famango", axe);
    s.advance(166.ms());
    s.observe(axe).item("item_famango").has.assert_false();
}

/// Dota places Sticky Snare on bare ground. The placement check in
/// `crates/bota_server/src/game/systems/broodmother.rs:217` requires a web.
#[test]
#[ignore = "pv3 RED: W13 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_sticky_snare_can_be_placed_without_a_web() {
    let origin = ARENA_WEST;
    let (mut s, [broodmother, _]) = TestServer::arena([
        Seat::rad(HeroId::BROODMOTHER)
            .at(origin)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(origin + Vec2::from_ints(145, 0))
            .passive(),
    ])
    .build();
    let _ = s.hero(broodmother).try_cast_vector(
        Ab::STICKY_SNARE,
        origin + Vec2::from_ints(145, 0),
        origin + Vec2::from_ints(410, 0),
    );
    s.advance(600.ms());
    s.observe(broodmother)
        .ability(Ab::STICKY_SNARE)
        .charges
        .assert_eq(1);
}

/// Dota refuses Shallow Grave on an invulnerable ally. The target checks at
/// `crates/bota_server/src/game/systems/dazzle.rs:370` omit invulnerability.
#[test]
#[ignore = "pv3 RED: W04 G-ARCH-3 admission"]
fn bota_bug_shallow_grave_rejects_an_invulnerable_ally() {
    let (mut s, [dazzle, ally]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .learn(Ab::SHALLOW_GRAVE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(ally).invulnerable(true);
    s.observe(ally).invulnerable.assert_true();
    let _ = s.hero(dazzle).try_cast_on(Ab::SHALLOW_GRAVE, ally);
    s.advance(600.ms());
    s.observe(dazzle)
        .ability(Ab::SHALLOW_GRAVE)
        .cooldown
        .assert_eq(0.ms());
}

/// Dota lets Eul's Scepter cast against a debuff-immune enemy. The shared
/// enemy item target check at `crates/bota_server/src/game/systems/item_runtime.rs:98`
/// applies the effect's immunity check to the order itself.
#[test]
#[ignore = "pv3 RED: W10 layers of G-ARCH-1/3/4"]
fn bota_bug_euls_accepts_a_debuff_immune_enemy_target() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item("item_cyclone")
            .mana(200)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .item("item_black_king_bar")
            .east(145)
            .passive(),
    ])
    .build();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    let _ = s.hero(axe).try_use_item_on("item_cyclone", foe);
    s.advance(250.ms());
    // Spending Eul's 175 mana takes Axe below 100 mana even with regeneration.
    s.observe(axe).mana.assert_lt(100);
}

/// Acid Spray damages an illusion while its armor stays at its attribute-derived value.
/// The stat fold at `crates/bota_server/src/game/systems/stats.rs:4771` retains negative
/// flat armor changes on illusions.
#[test]
#[ignore = "pv3 RED: W06 G-ARCH-6 speed and folds"]
fn bota_bug_acid_spray_leaves_illusion_armor_intact() {
    let origin = ARENA_WEST;
    let spray_at = origin + Vec2::from_ints(145, 0);
    let (mut s, [alchemist, sven]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .at(origin)
            .level(7)
            .learn(Ab::ACID_SPRAY, 4)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(spray_at + Vec2::from_ints(900, 0))
            .item("item_manta")
            .passive(),
    ])
    .build();
    s.hero(sven).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let sven_at = s.observe(sven).pos.into_inner();
    let illusion = s
        .illusions_of(sven)
        .into_iter()
        .min_by_key(|&copy| {
            s.observe_unit(copy)
                .pos
                .into_inner()
                .distance_squared(sven_at)
        })
        .expect("Manta created a copy");
    s.unit(illusion).at(spray_at).hold();

    let before = s.checkpoint();
    s.hero(alchemist)
        .cast_on(Ab::ACID_SPRAY, spray_at)
        .until_hit_on(illusion);
    s.advance(100.ms());
    s.observe_damage_since(before, illusion)
        .by_ability(Ab::ACID_SPRAY)
        .assert_gt(0);
    // Sven's 18 agility and Manta's 26 agility give the copy 44/6 armor.
    s.observe(illusion)
        .armor
        .assert_near(fixed!(7.3333), fixed!(0.001));
}

/// Dota completes Reality Rift while the target has Rage and starts its cooldown.
/// `crates/bota_server/src/game/systems/chaos_knight.rs:235` exits before the cast takes effect.
#[test]
#[ignore = "pv3 RED: W12 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_reality_rift_casts_against_a_debuff_immune_target() {
    let origin = ARENA_WEST;
    let (mut s, [knight, lifestealer]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .at(origin)
            .learn(Ab::REALITY_RIFT, 1)
            .passive(),
        Seat::dire(HeroId::LIFE_STEALER)
            .at(origin + Vec2::from_ints(450, 0))
            .learn(Ab::RAGE, 1)
            .passive(),
    ])
    .build();
    s.hero(lifestealer)
        .cast(Ab::RAGE)
        .until_effect(lifestealer, Ef::RAGE);
    let _ = s.hero(knight).try_cast_on(Ab::REALITY_RIFT, lifestealer);
    s.advance(500.ms());
    s.observe(knight)
        .ability(Ab::REALITY_RIFT)
        .cooldown
        .assert_gt(0.ms());
}

/// Dota grants Spirit Breaker the Planar Pocket buff when he targets an enemy with Rage.
/// `spirit_breaker.rs:508` rejects that target before giving the caster his buff.
#[test]
#[ignore = "pv3 RED: W16 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_planar_pocket_buffs_the_caster_against_debuff_immunity() {
    let (mut s, [spirit_breaker, lifestealer]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER).shard().passive(),
        Seat::dire(HeroId::LIFE_STEALER)
            .east(145)
            .learn(Ab::RAGE, 1)
            .passive(),
    ])
    .build();
    s.hero(lifestealer)
        .cast(Ab::RAGE)
        .until_effect(lifestealer, Ef::RAGE);
    let _ = s
        .hero(spirit_breaker)
        .try_cast_on(Ab::PLANAR_POCKET, lifestealer);
    s.advance(500.ms());
    let before = s.checkpoint();
    s.hit(lifestealer, spirit_breaker, 200, DamageKind::Magical);
    s.advance(100.ms());
    let damage = s.observe_damage_since(before, spirit_breaker);
    damage.assert_gt(0);
    damage.assert_lt(100);
}

/// Demonic Conversion pays HP without a damage event in Dota. The shared health-cost path
/// at `crates/bota_server/src/game/systems/hitting.rs:744` queues the cost as landed damage.
#[test]
#[ignore = "pv3 RED: W03 G-ARCH-5 damage stages"]
fn bota_bug_demonic_conversion_pays_health_without_a_damage_event() {
    let (mut s, [enigma, _]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .learn(Ab::DEMONIC_CONVERSION, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(650).passive(),
    ])
    .build();
    let hp = s.observe(enigma).hp;
    let before = s.checkpoint();
    s.hero(enigma)
        .cast_on(Ab::DEMONIC_CONVERSION, arena_east(140))
        .until_cast();
    s.advance(100.ms());
    (hp - s.observe(enigma).hp).assert_gt(0);
    s.observe_damage_since(before, enigma).assert_eq(0);
}

/// Dota damages the target before Horn Toss lands. `magnataur.rs:989` queues all of its
/// magical damage when the airborne state ends.
#[test]
#[ignore = "pv3 RED: W13 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_horn_toss_damages_the_airborne_target() {
    let (mut s, [magnus, sven]) = TestServer::arena([
        Seat::rad(HeroId::MAGNATAUR).scepter().passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    let before = s.checkpoint();
    s.hero(magnus).cast(Ab::HORN_TOSS).until_cast();
    // This check falls inside the 600 ms toss.
    s.advance(266.ms());
    s.observe(sven).stunned.assert_true();
    s.observe_damage_since(before, sven)
        .by_ability(Ab::HORN_TOSS)
        .assert_gt(0);
}

/// Dota starts Invoke's cooldown when Invoker casts with no active orbs.
/// `crates/bota_server/src/game/systems/invoker.rs:416` exits on the missing orb ring.
#[test]
#[ignore = "pv3 RED: W15 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_invoke_starts_cooldown_with_no_orbs() {
    let (mut s, [invoker, _]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER).passive(),
        Seat::dire(HeroId::SVEN).east(600).passive(),
    ])
    .build();
    let _ = s.hero(invoker).try_cast(Ab::INVOKE);
    s.advance(233.ms());
    s.observe(invoker)
        .ability(Ab::INVOKE)
        .cooldown
        .assert_gt(0.ms());
}

/// Dota keeps Shadow Strike's late damage pulses after an impact during Enrage.
/// `crates/bota_server/src/game/systems/queen_of_pain.rs:183` applies the ordinary
/// status-resistance duration scale to the modifier that drives the pulses.
#[test]
#[ignore = "pv3 RED: W07 G-ARCH-2 status resistance"]
fn bota_bug_shadow_strike_keeps_late_pulses_under_status_resistance() {
    let (mut s, [queen, ursa]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(7)
            .learn(Ab::SHADOW_STRIKE, 4)
            .passive(),
        Seat::dire(HeroId::URSA)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .item("item_sange_and_yasha")
            .east(145)
            .passive(),
    ])
    .build();
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(queen)
        .cast_on(Ab::SHADOW_STRIKE, ursa)
        .until_hit_on(ursa);
    s.advance(7.s());
    let before_third_pulse = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(before_third_pulse, ursa)
        .by_ability(Ab::SHADOW_STRIKE)
        .assert_gt(0);
}

/// Burrow triples Scarab Metabolism's movement speed bonus in Dota.
/// `crates/bota_server/src/game/systems/stats.rs:1883` uses the unburrowed multiplier.
#[test]
#[ignore = "pv3 RED: W17 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_burrow_triples_scarab_metabolism_movement_bonus() {
    let (mut s, [nyx, _]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(18)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN).east(600).passive(),
    ])
    .build();
    s.hero(nyx)
        .cast(Ab::BURROW)
        .until_effect(nyx, Ef::NYX_BURROW);
    s.advance(166.ms());
    s.observe(nyx).rooted.assert_true();
    // Nyx has base speed 310 and gains 3 × (5 + 18) from Scarab Metabolism.
    s.observe(nyx)
        .move_speed
        .assert_near(fixed!(379), fixed!(0.001));
}

/// Dota refuses Mind Flare on a lane creep with no mana pool.
/// `crates/bota_server/src/game/systems/nyx_assassin.rs:170` uses zero max mana to
/// compute zero damage while still allowing the cast to spend its cooldown.
#[test]
#[ignore = "pv3 RED: W17 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_mind_flare_refuses_a_creep_without_a_mana_pool() {
    let (mut s, [nyx, _]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(7)
            .learn(Ab::MIND_FLARE, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(600).passive(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(nyx, bota_proto::Team::Dire, arena_east(145));
    // Dota lets an order target a unit a cheat spawned only from the next tick on.
    s.advance(33.ms());
    let _ = s.hero(nyx).try_cast_on(Ab::MIND_FLARE, creep);
    s.advance(650.ms());
    s.observe(nyx)
        .ability(Ab::MIND_FLARE)
        .cooldown
        .assert_eq(0.ms());
}

/// Spell Steal leaves Linken's Sphere ready when the target has cast no stealable spell.
/// `crates/bota_server/src/game/systems/cast.rs:268` checks the shield before
/// `rubick_steal.rs:254` checks the donor's spell history.
#[test]
#[ignore = "pv3 RED: W04 G-ARCH-3 admission"]
fn bota_bug_spell_steal_checks_donor_history_before_spell_block() {
    let (mut s, [rubick, sven]) = TestServer::arena([
        Seat::rad(HeroId::RUBICK)
            .level(6)
            .learn(Ab::SPELL_STEAL, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(145)
            .item("item_sphere")
            .passive(),
    ])
    .build();
    s.observe(sven).item("item_sphere").has.assert_true();
    let _ = s.hero(rubick).try_cast_on(Ab::SPELL_STEAL, sven);
    s.advance(500.ms());
    s.observe(sven)
        .item("item_sphere")
        .cooldown
        .assert_eq(0.ms());
}

/// Scepter Shadow Strike accepts a ground position in Dota and refuses a unit order.
/// `crates/bota_server/src/game/systems/queen_of_pain.rs:40` keeps the unit-target path
/// available after the Scepter adds an area of effect.
#[test]
#[ignore = "pv3 RED: W04 G-ARCH-3 admission"]
fn bota_bug_scepter_shadow_strike_requires_a_point_order() {
    let (mut s, [queen, sven]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .learn(Ab::SHADOW_STRIKE, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(queen)
        .cast_on(Ab::SHADOW_STRIKE, arena_east(145))
        .until_cast();
    s.observe(queen)
        .ability(Ab::SHADOW_STRIKE)
        .cooldown
        .assert_gt(0.ms());
    s.hero(queen).refresh_hero(true, true);
    let _ = s.hero(queen).try_cast_on(Ab::SHADOW_STRIKE, sven);
    s.advance(500.ms());
    s.observe(queen)
        .ability(Ab::SHADOW_STRIKE)
        .cooldown
        .assert_eq(0.ms());
}

/// Dota starts Liquid Ice's cooldown when the empowered attack is released.
/// `crates/bota_server/src/game/systems/jakiro.rs:187` spends it at the order's execution.
#[test]
#[ignore = "pv3 RED: W16 hero lane (layers of G-ARCH-1..8)"]
fn bota_bug_liquid_ice_waits_for_attack_windup_before_cooldown() {
    let (mut s, [jakiro, sven]) = TestServer::arena([
        Seat::rad(HeroId::JAKIRO)
            .level(18)
            .learn(Ab::LIQUID_FIRE, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.observe(jakiro).ability(Ab::LIQUID_ICE).level.assert_eq(4);
    s.hero(jakiro).cast_on(Ab::LIQUID_ICE, sven);
    s.advance(366.ms());
    s.observe(jakiro)
        .ability(Ab::LIQUID_ICE)
        .cooldown
        .assert_eq(0.ms());
}
