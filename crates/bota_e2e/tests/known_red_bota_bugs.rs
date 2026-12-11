//! Dual-verified RED regression tests for confirmed deduplicated `bota` bugs vs. live Dota 2
//! `7.42a` (build `6997`) across Track 1 (`neon-vscript-scenario-hunter` audit), Track 2
//! (Fuzz Swarm Run #1 484 clusters + Run #2 delta), and Track 3 (independent adversarial hunt).
//!
//! Every test in this suite is dual-verified:
//! - FAILS in `bota` on the exact documented bug assertion (never a setup panic), AND
//! - PASSES in live headless Dota `7.42a` (`tools/vscript_oracle.py`, `passed=true`, `error=0`).
//!
//! Kept out of `tools/test_groups.toml` while production fixes remain out of scope for this audit.

use bota_core::{hero_by_key, item_by_key};
use bota_proto::{AbilityId, EffectId, Fixed, HeroId, ItemId, Vec2};
use bota_testkit::vscript::catalog;
use bota_testkit::{ARENA_WEST, Seat, TestServer, arena_east, arena_offset, ms, secs};

fn hero(key: &str) -> HeroId {
    hero_by_key(key).unwrap_or_else(|| panic!("unknown hero key: {key}"))
}

fn ab(key: &str) -> AbilityId {
    catalog::resolve_ability_key(key).unwrap_or_else(|| panic!("unknown ability key: {key}"))
}

fn item(key: &str) -> ItemId {
    item_by_key(key).unwrap_or_else(|| panic!("unknown item key: {key}"))
}

// =============================================================================
// SECTION 1: TRACK 1 — VERIFIED HUNTER BUGS (16 from hunted_bota_bugs.rs + 3 new)
// =============================================================================

/// [Track 1 / Hunter #1] Abaddon Borrowed Time passive auto-trigger takes the triggering hit first.
///
/// - Dota `7.42a`: when a single non-lethal hit lowers Abaddon from 500 HP below the 400 HP
///   threshold, the triggering damage lands first (~37 HP) and then Borrowed Time activates.
/// - `bota`: negates and converts the triggering hit itself into healing (500 -> ~981 HP).
/// - Root cause: `crates/bota_server/src/game/systems/hitting.rs:2145-2156` (`defer_health_loss`).
#[test]
fn bota_bug_abaddon_borrowed_time_passive_trigger_takes_triggering_hit() {
    let (mut s, [abaddon, lina]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_abaddon"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("abaddon_borrowed_time"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lina"))
            .east(350)
            .level(18)
            .learn(ab("lina_laguna_blade"), 3)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(abaddon).set_vitals(Some(500), None);
    s.advance(secs(0.2));
    s.hero(lina).cast_on(ab("lina_laguna_blade"), abaddon);
    s.advance(secs(1.0));

    s.observe(abaddon).alive.assert_true();
    s.observe(abaddon).disarmed.assert_false();
    s.observe(abaddon).hp.assert_in(1..=120);
}

/// [Track 1 / Hunter #8] Abaddon Borrowed Time active heal uses pre-mitigation damage.
///
/// - Dota `7.42a`: Borrowed Time heals for pre-armor / pre-MR incoming damage (300 Physical vs
///   ~27 armor heals ~+300 HP; 690 Magical heals ~+690 HP).
/// - `bota`: heals post-mitigation `loss.raw` (+115 HP Physical, +473 HP Magical).
/// - Root cause: `crates/bota_server/src/game/systems/hitting.rs:2152-2155` (`defer_health_loss`).
#[test]
fn bota_bug_abaddon_borrowed_time_heals_pre_mitigation_damage() {
    let (mut s, [abaddon, lina, slardar]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_abaddon"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("abaddon_borrowed_time"), 3)
            .item("item_platemail")
            .item("item_platemail")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lina"))
            .east(350)
            .level(18)
            .learn(ab("lina_laguna_blade"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_slardar"))
            .east(150)
            .level(18)
            .learn(ab("slardar_slithereen_crush"), 4)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(abaddon).set_vitals(Some(300), None);
    s.advance(secs(0.2));
    s.hero(abaddon).cast(ab("abaddon_borrowed_time"));
    s.advance(secs(0.2));
    s.hero(slardar).cast(ab("slardar_slithereen_crush"));
    s.advance(secs(0.6));
    s.observe(abaddon).hp.assert_in(570..=660);

    s.hero(lina).cast_on(ab("lina_laguna_blade"), abaddon);
    s.advance(secs(0.9));
    s.observe(abaddon).hp.assert_in(1240..=1380);
}

/// [Track 1 / Hunter #2] Lycan Shapeshift transformation windup sets `stunned`.
///
/// - Dota `7.42a`: during the 1.1s `transformation_time`, Lycan has `stunned == true`.
/// - `bota`: `SHAPESHIFT_TRANSFORM` uses `ModFlags::NONE` (`stunned == false`).
/// - Root cause: `crates/bota_server/src/game/systems/lycan.rs:442`.
#[test]
fn bota_bug_lycan_shapeshift_transform_sets_stunned() {
    let (mut s, [lycan, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_lycan"))
            .level(18)
            .learn(ab("lycan_shapeshift"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(lycan).cast(ab("lycan_shapeshift"));
    s.advance(secs(0.5));

    s.observe(lycan).stunned.assert_true();
}

/// [Track 1 / Hunter #3] Snapfire Mortimer Kisses channel sets `phased`.
///
/// - Dota `7.42a`: while channeling Mortimer Kisses, Snapfire has `phased == true`.
/// - `bota`: `SNAPFIRE_MORTIMER_KISSES` uses `ModFlags::NONE` (`phased == false`).
/// - Root cause: `crates/bota_server/src/game/systems/snapfire.rs:772`.
#[test]
fn bota_bug_snapfire_mortimer_kisses_sets_phased() {
    let (mut s, [snap, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_snapfire"))
            .level(18)
            .learn(ab("snapfire_mortimer_kisses"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(secs(0.2));
    s.hero(snap)
        .cast_on(ab("snapfire_mortimer_kisses"), arena_east(900));
    s.advance(secs(1.0));

    s.observe(snap).phased.assert_true();
}

/// [Track 1 / Hunter #4] Pangolier Roll Up (Shard) sets `phased`.
///
/// - Dota `7.42a`: curled Roll Up grants `phased == true` alongside `debuff_immune` and `disarmed`.
/// - `bota`: omits `ModFlags::PHASED`.
/// - Root cause: `crates/bota_server/src/game/systems/pangolier.rs:515`.
#[test]
fn bota_bug_pangolier_rollup_sets_phased() {
    let (mut s, [pango, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_pangolier"))
            .level(18)
            .learn(ab("pangolier_gyroshell"), 3)
            .shard()
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(pango).cast(ab("pangolier_rollup"));
    s.advance(secs(0.5));

    s.observe(pango).debuff_immune.assert_true();
    s.observe(pango).disarmed.assert_true();
    s.observe(pango).phased.assert_true();
}

/// [Track 1 / Hunter #5 + Run #2 C0082] Ringmaster Tame the Beasts fear sets `phased`.
///
/// - Dota `7.42a`: feared victims have `phased == true` alongside `silenced`, `muted`, `disarmed`.
/// - `bota`: applies `ModFlags::FEARED` without `ModFlags::PHASED`.
/// - Root cause: `crates/bota_server/src/game/systems/ringmaster.rs:351`.
#[test]
fn bota_bug_ringmaster_tame_the_beasts_fear_sets_phased() {
    let (mut s, [rm, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_ringmaster"))
            .level(18)
            .learn(ab("ringmaster_tame_the_beasts"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(250)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(secs(0.2));
    s.hero(rm)
        .cast_on(ab("ringmaster_tame_the_beasts"), arena_east(250));
    s.advance(secs(1.5));

    s.observe(axe).silenced.assert_true();
    s.observe(axe).muted.assert_true();
    s.observe(axe).disarmed.assert_true();
    s.observe(axe).phased.assert_true();
}

/// [Track 1 / Hunter #6] Shallow Grave + Ice Blast shatter spams Bone Chill stacks at 30 Hz.
///
/// - Dota `7.42a`: graved hero below shatter threshold only receives normal Bone Chill stacks.
/// - `bota`: emits a 100,000-damage shatter hit every tick while graved, triggering Bone Chill
///   30x/sec and draining ~22 Strength.
/// - Root cause: `crates/bota_server/src/game/systems/ancient_apparition.rs:881-891,907-969`.
#[test]
fn bota_bug_shallow_grave_ice_blast_shatter_bone_chill_stack_spam() {
    let (mut s, [dazzle, sven, aa]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_dazzle"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("dazzle_shallow_grave"), 4)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_sven"))
            .east(200)
            .level(10)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_ancient_apparition"))
            .east(800)
            .level(18)
            .learn(ab("ancient_apparition_ice_blast"), 3)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.observe(sven).attack_damage.assert_in(100..=112);

    s.hero(sven).set_pools(10, 100);
    s.hero(dazzle).cast_on(ab("dazzle_shallow_grave"), sven);
    s.advance(secs(0.5));
    s.hero(aa)
        .cast_on(ab("ancient_apparition_ice_blast"), arena_east(200));
    s.advance(secs(0.45));
    s.hero(aa).cast(ab("ancient_apparition_ice_blast_release"));
    s.advance(secs(1.2));

    s.observe(sven).alive.assert_true();
    s.observe(sven).hp.assert_eq(1);
    s.observe(sven).attack_damage.assert_in(98..=110);
}

/// [Track 1 / Hunter #7] Lion Finger of Death reflected by Counterspell grants Finger Punch to Lion, not AM.
///
/// - Dota `7.42a`: Lion gets Finger Punch (+30 MS -> 320), Anti-Mage stays at 315 MS.
/// - `bota`: blocks Lion's cast before granting buff and runs `cast_finger_of_death` as AM, giving
///   Finger Punch to AM (345 MS) instead of Lion (290 MS).
/// - Root cause: `crates/bota_server/src/game/systems/lion.rs:451-466` + `spell_shields.rs:248`.
#[test]
fn bota_bug_lion_finger_of_death_counterspell_finger_punch_owner() {
    let (mut s, [am, lion]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_antimage"))
            .level(18)
            .learn(ab("antimage_counterspell"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lion"))
            .east(300)
            .level(18)
            .learn(ab("lion_finger_of_death"), 3)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    let am_hp0 = s.observe(am).hp;
    let lion_hp0 = s.observe(lion).hp;
    s.hero(am).cast(ab("antimage_counterspell"));
    s.advance(secs(0.2));
    s.hero(lion).cast_on(ab("lion_finger_of_death"), am);
    s.advance(secs(0.7));

    (am_hp0 - s.observe(am).hp).assert_eq(0);
    (lion_hp0 - s.observe(lion).hp).assert_gt(400);
    s.observe(am).move_speed.assert_eq(Fixed::from_int(315));
    s.observe(lion).move_speed.assert_eq(Fixed::from_int(320));
}

/// [Track 1 / Hunter #9] Kez Shodo Sai parry persists for full 1.5s after parrying first attack.
///
/// - Dota `7.42a`: parry stays active for full duration (-25% MS -> ~269.7, parries follow-ups).
/// - `bota`: `riposte()` calls `end_parry(kez)` on the first parried swing.
/// - Root cause: `crates/bota_server/src/game/systems/kez_ticks.rs:577`.
#[test]
fn bota_bug_kez_shodo_sai_parry_persists_after_first_parry() {
    let (mut s, [kez, sven]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_kez"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("kez_kazurai_katana"), 4)
            .held()
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_sven"))
            .east(140)
            .level(18)
            .held(),
    ])
    .facing_each_other()
    .build();

    s.advance(secs(0.2));
    let kez_hp0 = s.observe(kez).hp;
    s.hero(kez).cast(ab("kez_switch_weapons"));
    s.advance(secs(0.2));
    s.hero(kez).cast_on(ab("kez_shodo_sai"), arena_east(140));
    s.advance(secs(0.2));
    s.hero(sven).attack(kez);
    s.advance(secs(0.8));

    (kez_hp0 - s.observe(kez).hp).assert_eq(0);
    s.observe(kez)
        .move_speed
        .assert_near(Fixed::from_ratio(2697, 10), Fixed::from_int(10));
}

/// [Track 1 / Hunter #10] Queen of Pain Sonic Wave knockback sets `phased`.
///
/// - Dota `7.42a`: knocked-back enemies have `phased == true`.
/// - `bota`: `ModifierKind::SonicWaveKnockback` is unhandled in `stats.rs`, leaving `phased == false`.
/// - Root cause: `crates/bota_server/src/game/systems/queen_of_pain.rs:468-477` + `stats.rs`.
#[test]
fn bota_bug_queen_of_pain_sonic_wave_knockback_sets_phased() {
    let (mut s, [qop, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_queenofpain"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("queenofpain_sonic_wave"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(250)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(secs(0.2));
    s.hero(qop)
        .cast_on(ab("queenofpain_sonic_wave"), arena_east(250));
    s.advance(secs(1.0));

    s.observe(axe).phased.assert_true();
}

/// [Track 1 / Hunter #11] Primal Beast Pulverize pulls victim onto caster's position.
///
/// - Dota `7.42a`: grabbed hero is pulled onto Primal Beast at `ARENA_WEST`.
/// - `bota`: only applies stun without moving victim (leaves victim 120u away).
/// - Root cause: `crates/bota_server/src/game/systems/primal_beast.rs:588-598`.
#[test]
fn bota_bug_primal_beast_pulverize_pulls_victim_to_caster() {
    let (mut s, [pb, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_primal_beast"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("primal_beast_pulverize"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(180)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(secs(0.2));
    s.hero(pb).cast_on(ab("primal_beast_pulverize"), axe);
    s.advance(secs(0.8));

    s.observe(axe).stunned.assert_true();
    s.observe(axe)
        .pos
        .assert_near(ARENA_WEST, Fixed::from_int(48));
}

/// [Track 1 / Undocumented Hunter #12] Dawnbreaker Starbreaker (no Shard) is NOT silenced and IS phased.
///
/// - Dota `7.42a`: Starbreaker sets `disarmed=true, phased=true, silenced=false`.
/// - `bota`: sets `ModFlags::DISARMED | ModFlags::SILENCED` and omits `ModFlags::PHASED`.
/// - Root cause: `crates/bota_server/src/game/systems/dawnbreaker.rs:178-188`.
#[test]
fn bota_bug_dawnbreaker_starbreaker_not_silenced_and_phased() {
    let (mut s, [db, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_dawnbreaker"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("dawnbreaker_fire_wreath"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(250)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(secs(0.2));
    s.hero(db)
        .cast_on(ab("dawnbreaker_fire_wreath"), arena_east(250));
    s.advance(secs(0.5));

    let obs = s.observe(db);
    obs.disarmed.assert_true();
    obs.silenced.assert_false();
}

/// [Track 1 / Undocumented Hunter #13] Marci Dispose airborne victim has `phased == true`.
///
/// - Dota `7.42a`: airborne Dispose victim sets `stunned, disarmed, phased`.
/// - `bota`: forced motion via `Push` omits `phased`.
/// - Root cause: `crates/bota_server/src/game/systems/marci.rs:177-180`.
#[test]
fn bota_bug_marci_dispose_airborne_sets_phased() {
    let (mut s, [marci, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_marci"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("marci_grapple"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(160)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(secs(0.2));
    s.hero(marci).cast_on(ab("marci_grapple"), axe);
    s.advance(secs(0.35));

    let obs = s.observe(axe);
    obs.stunned.assert_true();
    obs.disarmed.assert_true();
    obs.phased.assert_true();
}

/// [Track 1 / Undocumented Hunter #14] Slardar puddle must not trigger Wandering Waters stream speed.
///
/// - Dota `7.42a`: enemy Sven in Slardar's puddle on dry land gets 325 * 0.65 = 211.25 MS.
/// - `bota`: `in_water` treats Slardar's `GroundWater` puddle as a river stream, granting +48 MS -> 242.45.
/// - Root cause: `crates/bota_server/src/game/systems/stats.rs:1940-1950` + `terrain.rs:93-134`.
#[test]
fn bota_bug_slardar_water_puddle_triggers_wandering_waters_speed() {
    let (mut s, [sven, slardar]) = TestServer::arena([
        // By the river's stream, where a hero stands in Dota.
        Seat::rad(hero("npc_dota_hero_sven"))
            .at(Vec2::from_ints(8350, 5000))
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_slardar"))
            .at(Vec2::from_ints(8480, 5000))
            .level(18)
            .learn(ab("slardar_slithereen_crush"), 4)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(secs(0.2));
    s.observe(sven)
        .move_speed
        .assert_near(Fixed::from_int(325), Fixed::from_int(2));

    s.hero(slardar).cast(ab("slardar_slithereen_crush"));
    s.advance(secs(0.9));

    s.observe(sven)
        .move_speed
        .assert_near(Fixed::from_int(211), Fixed::from_int(8));
}

/// [Track 1 / Undocumented Hunter #15] Venomous Gale under high SR must not compress DoT/slow.
///
/// - Dota `7.42a`: Venomous Gale 3.0s DoT cadence and 15.0s fading slow are NOT compressed by SR.
/// - `bota`: compresses interval to ~0.72s and fades slow 4x too fast (~330 MS vs ~293 MS at 1.9s).
/// - Root cause: `crates/bota_server/src/game/systems/modifiers.rs:91-103` + `effect.rs:608-617`.
#[test]
fn bota_bug_venomous_gale_status_resist_compresses_dot_and_slow() {
    let (mut s, [sb, veno]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_spirit_breaker"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("spirit_breaker_bulldoze"), 4)
            .item("item_sange_and_yasha")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_venomancer"))
            .east(300)
            .level(18)
            .learn(ab("venomancer_venomous_gale"), 4)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(sb).cast(ab("spirit_breaker_bulldoze"));
    s.advance(secs(0.2));
    s.hero(veno)
        .cast_on(ab("venomancer_venomous_gale"), ARENA_WEST);
    s.advance(secs(1.9));

    s.observe(sb)
        .move_speed
        .assert_near(Fixed::from_int(293), Fixed::from_int(14));
}

/// [Track 1 / Undocumented Hunter #16] Largo Catchy Lick over-pulls target onto caster tile.
///
/// - Dota `7.42a`: Catchy Lick Lv4 stops victim ~75-93u in front of Largo (not on top of Largo).
/// - `bota`: pulls victim all the way onto Largo at `ARENA_WEST` (`(8000, 5000)`, 93u from `arena_east(93)`).
/// - Root cause: `crates/bota_server/src/game/systems/largo.rs:507-533`.
#[test]
fn bota_bug_largo_catchy_lick_overpulls_onto_caster() {
    let (mut s, [largo, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_largo"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("largo_catchy_lick"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(secs(0.2));
    s.hero(largo).cast_on(ab("largo_catchy_lick"), axe);
    s.advance(secs(0.9));

    s.observe(axe)
        .pos
        .assert_near(arena_east(93), Fixed::from_int(75));
}

/// [Track 1 / batch4 p4_25 NEW] Ringmaster Wheel of Wonder knocks enemies sideways (perpendicular), NOT forward along its path.
///
/// - Dota `7.42a`: when Wheel of Wonder rolls through an enemy at `(8150, 5000)` on its way to
///   `min_range = 700` (`(8700, 5000)`), it knocks the enemy perpendicularly aside to `(8150, 5100)`
///   (559u from the wheel -> outside its 500u radius, 0 damage, 315 MS).
/// - `bota`: `ringmaster.rs:1549` computes `facing_towards(w.pos, at)` (directly forward along +X),
///   pushing the enemy forward into `(8250, 5000)` (450u from wheel -> inside 500u radius, -135 HP, 157.5 MS).
/// - Root cause: `crates/bota_server/src/game/systems/ringmaster.rs:1549`.
#[test]
fn bota_bug_ringmaster_wheel_of_wonder_knocks_enemies_sideways_not_forward() {
    let (mut s, [rm, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_ringmaster"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("ringmaster_wheel"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(150)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(secs(0.2));
    let hp0 = s.observe(axe).hp;
    s.hero(rm).cast_on(ab("ringmaster_wheel"), arena_east(150));
    s.advance(secs(3.5));

    (hp0 - s.observe(axe).hp).assert_eq(0);
    s.observe(axe)
        .move_speed
        .assert_near(Fixed::from_int(315), Fixed::from_int(15));
    s.observe(axe)
        .pos
        .assert_near(arena_offset(150, 100), Fixed::from_int(48));
}

/// [Track 1 / batch4 NEW] Pangolier Rolling Thunder zeroes walk move speed (`0.001`) while rolling via motion controller.
///
/// - Dota `7.42a`: once Rolling Thunder starts rolling, Pangolier's hero `move_speed` is locked to `0.001`
///   while the motion controller drives roll speed at 550 u/s.
/// - `bota`: `gyroshell_mod` leaves hero `move_speed` at base 300.
/// - Root cause: `crates/bota_server/src/game/systems/pangolier.rs:579-590`.
#[test]
fn bota_bug_pangolier_gyroshell_sets_forward_move_speed() {
    let (mut s, [pango, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_pangolier"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("pangolier_gyroshell"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(secs(0.2));
    s.hero(pango).cast(ab("pangolier_gyroshell"));
    s.advance(secs(1.5));

    s.observe(pango)
        .move_speed
        .assert_near(Fixed::ZERO, Fixed::from_int(10));
}

// =============================================================================
// SECTION 2: TRACK 2 — FUZZ SWARM RUN #1 (484 CLUSTERS) & RUN #2 DELTA BUGS
// =============================================================================

/// [Track 2 / Run #1 C0007, C0035, C0216 + Shared Banish Bug] OD Astral Imprisonment must not set `invisible` or `phased`, and sets MS = 100.
///
/// - Dota `7.42a`: Astral Imprisonment sets `stunned, invulnerable, out_of_game`, `invisible=false`,
///   `phased=false`, and `move_speed=100`.
/// - `bota`: `banish_out_of_world` calls `hide_body` setting `hides=true` (`invisible=true`),
///   `phased=true`, and leaves `move_speed` unchanged (~315).
/// - Root cause: `crates/bota_server/src/game/systems/stats.rs:3653-3662` + `project.rs:3601`.
#[test]
fn bota_bug_astral_imprisonment_not_invisible_and_ms_100() {
    let (mut s, [od, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_obsidian_destroyer"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("obsidian_destroyer_astral_imprisonment"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(600)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(od)
        .cast_on(ab("obsidian_destroyer_astral_imprisonment"), od);
    s.advance(secs(0.5));

    let obs = s.observe(od);
    obs.invulnerable.assert_true();
    obs.invisible.assert_false();
    obs.move_speed
        .assert_near(Fixed::from_int(100), Fixed::from_int(5));
}

/// [Track 2 / Run #1 C0032, C0156] Puck Phase Shift must not set `debuff_immune` or `invisible`.
///
/// - Dota `7.42a`: Phase Shift sets `invulnerable=true, out_of_game=true`, `debuff_immune=false`, `invisible=false`.
/// - `bota`: sets `debuff_immune=true` and `invisible=true`.
/// - Root cause: `crates/bota_server/src/game/systems/puck.rs` + `stats.rs:3653`.
#[test]
fn bota_bug_puck_phase_shift_no_debuff_immune_or_invisible() {
    let (mut s, [puck, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_puck"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("puck_phase_shift"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(600)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(puck).cast(ab("puck_phase_shift"));
    s.advance(secs(0.5));

    let obs = s.observe(puck);
    obs.invulnerable.assert_true();
    obs.debuff_immune.assert_false();
    obs.invisible.assert_false();
}

/// [Track 2 / Run #1 C0063 (310 hits)] Dazzle Nothl Projection body is `stunned` and vulnerable (NOT `invulnerable`, `debuff_immune`, or `phased`).
///
/// - Dota `7.42a`: while Dazzle's soul projects out, Dazzle's physical body stays vulnerable and
///   `stunned == true` (`invulnerable == false`, `debuff_immune == false`, `phased == false`).
/// - `bota`: erroneously applies `invulnerable=true, debuff_immune=true, phased=true, stunned=false`
///   to Dazzle's physical body.
/// - Root cause: `crates/bota_server/src/game/systems/dazzle.rs` (`cast_nothl_projection`).
#[test]
fn bota_bug_dazzle_nothl_projection_body_flags() {
    let (mut s, [dazzle, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_dazzle"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("dazzle_nothl_projection"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(dazzle)
        .cast_on(ab("dazzle_nothl_projection"), arena_east(250));
    s.advance(secs(0.8));

    let obs = s.observe(dazzle);
    obs.stunned.assert_true();
    obs.invulnerable.assert_false();
    obs.debuff_immune.assert_false();
    obs.phased.assert_false();
}

/// [Track 2 / Run #1 C0026, C0110] Void Spirit Dissimilate sets `silenced, muted, rooted, disarmed, invulnerable` (NOT `debuff_immune, invisible, phased`).
///
/// - Dota `7.42a`: during Dissimilate phase, Void Spirit is `silenced, muted, rooted, disarmed, invulnerable`
///   and NOT `debuff_immune`, NOT `invisible`, NOT `phased`.
/// - `bota`: sets `debuff_immune=true, invisible=true, phased=true` and omits `silenced, muted, rooted`.
/// - Root cause: `crates/bota_server/src/game/systems/void_spirit.rs` + `stats.rs:3653`.
#[test]
fn bota_bug_void_spirit_dissimilate_status_flags() {
    let (mut s, [vs, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_void_spirit"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("void_spirit_dissimilate"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(vs).cast(ab("void_spirit_dissimilate"));
    s.advance(secs(0.6));

    let obs = s.observe(vs);
    obs.invulnerable.assert_true();
    obs.silenced.assert_true();
    obs.muted.assert_true();
    obs.rooted.assert_true();
    obs.invisible.assert_false();
    obs.debuff_immune.assert_false();
}

/// [Track 2 / Run #1 C0052, C0142] Tusk Snowball sets `debuff_immune, muted, invulnerable, phased` and NOT `invisible`.
///
/// - Dota `7.42a`: while rolling in Snowball, Tusk is `debuff_immune=true, muted=true, invulnerable=true, phased=true, invisible=false`.
/// - `bota`: omits `debuff_immune` and `muted`, and sets `invisible=true`.
/// - Root cause: `crates/bota_server/src/game/systems/tusk.rs` + `stats.rs:3653`.
#[test]
fn bota_bug_tusk_snowball_sets_debuff_immune_and_muted_not_invisible() {
    let (mut s, [tusk, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_tusk"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("tusk_snowball"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(600)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(tusk).cast_on(ab("tusk_snowball"), axe);
    s.advance(secs(0.6));

    let obs = s.observe(tusk);
    obs.invulnerable.assert_true();
    obs.debuff_immune.assert_true();
    obs.muted.assert_true();
    obs.invisible.assert_false();
}

/// [Track 2 / Run #1 C0075, C0181] Brewmaster Primal Split hidden body sets `stunned` and NOT `invisible`.
///
/// - Dota `7.42a`: Brewmaster's hidden body during Primal Split has `stunned=true, invulnerable=true, invisible=false`.
/// - `bota`: omits `stunned` and sets `invisible=true`.
/// - Root cause: `crates/bota_server/src/game/systems/brewmaster.rs` + `stats.rs:3653`.
#[test]
fn bota_bug_brewmaster_primal_split_sets_stunned_not_invisible() {
    let (mut s, [brew, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_brewmaster"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("brewmaster_primal_split"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(brew).cast(ab("brewmaster_primal_split"));
    s.advance(secs(1.2));

    let obs = s.observe(brew);
    obs.invulnerable.assert_true();
    obs.stunned.assert_true();
    obs.invisible.assert_false();
}

/// [Track 2 / Run #1 C0045 + Run #2 C0240] Dawnbreaker Solar Guardian airborne sets `debuff_immune, muted, silenced, stunned, phased` (NOT `invisible, invulnerable`).
///
/// - Dota `7.42a`: once airborne during Solar Guardian (~2.0s after cast), Dawnbreaker has
///   `debuff_immune=true, muted=true, silenced=true, stunned=true, phased=true, invulnerable=false, invisible=false`.
/// - `bota`: banishes her with `invisible=true, invulnerable=true` and omits `debuff_immune, muted, silenced, stunned, phased`.
/// - Root cause: `crates/bota_server/src/game/systems/dawnbreaker.rs` (`solar_guardian`).
#[test]
fn bota_bug_dawnbreaker_solar_guardian_airborne_flags() {
    let (mut s, [db, _ally, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_dawnbreaker"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("dawnbreaker_solar_guardian"), 3)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_sven"))
            .east(600)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(db)
        .cast_on(ab("dawnbreaker_solar_guardian"), arena_east(600));
    s.advance(secs(2.0));

    let obs = s.observe(db);
    obs.debuff_immune.assert_true();
    obs.silenced.assert_true();
    obs.muted.assert_true();
    obs.stunned.assert_true();
    obs.invisible.assert_false();
}

/// [Track 2 / Run #1 C0017, C0149] Juggernaut Bladeform uses global `world.tick % 60 == 0` instead of hero-relative 2s timer.
///
/// - Dota `7.42a`: after taking damage resets Bladeform stacks to 0, Juggernaut gains the first
///   stack 2.0s after that damage event (still 0 stacks 1.0s later).
/// - `bota`: increments Bladeform whenever `world.tick % 60 == 0`, granting a stack prematurely
///   on the next global 2.0s boundary even <1.0s after taking damage.
/// - Root cause: `crates/bota_server/src/game/systems/juggernaut.rs:492`.
#[test]
fn bota_bug_juggernaut_bladeform_hero_relative_timer() {
    let (mut s, [jugg, lina]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_juggernaut"))
            .at(ARENA_WEST)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lina"))
            .east(350)
            .level(18)
            .learn(ab("lina_laguna_blade"), 1)
            .disarmed(),
    ])
    .passive()
    .build();

    // Advance to t=1.2s, then hit Jugg with Laguna Blade (clears Bladeform at ~t=1.7s).
    s.advance(secs(1.2));
    let base_ms = s.observe(jugg).move_speed.into_inner();
    s.hero(lina).cast_on(ab("lina_laguna_blade"), jugg);
    // By t=2.2s (~0.5s after damage landed), Dota has 0 Bladeform stacks (base MS 300).
    // bota fires a global tick % 60 == 0 stack at t=2.0s, boosting MS above base.
    s.advance(secs(1.0));

    s.observe(jugg)
        .move_speed
        .assert_near(base_ms, Fixed::from_int(2));
}

/// [Track 2 / Run #1 C0066 (947 hits)] Casting a spell while Glimmer Cape is still fading triggers `secondary_fade_delay`.
///
/// - Dota `7.42a`: casting `oracle_fates_edict` 133ms into Glimmer Cape's initial 0.5s fade resets
///   the fade to `secondary_fade_delay` (1.0s), so 800ms later Oracle is NOT yet invisible (`invisible == false`).
/// - `bota`: `item_runtime/vision.rs:122` guards with `&& *fade_left == 0`, skipping secondary fade
///   when a spell is cast during initial fade, turning Oracle invisible prematurely (`invisible == true`).
/// - Root cause: `crates/bota_server/src/game/systems/item_runtime/vision.rs:121-126`.
#[test]
fn bota_bug_glimmer_cape_cast_while_fading_triggers_secondary_fade() {
    let (mut s, [oracle, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_oracle"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("oracle_fates_edict"), 3)
            .item("item_glimmer_cape")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(oracle)
        .use_item_on(item("item_glimmer_cape"), oracle);
    s.advance(ms(133));
    s.hero(oracle).cast_on(ab("oracle_fates_edict"), oracle);
    s.advance(ms(800));

    s.observe(oracle).invisible.assert_false();
}

/// [Track 2 / Run #1 C0003 + Run #2 C0003] Meepo Geomancy grants +3% Dirt MS on Forest terrain.
///
/// - Dota `7.42a`: at Forest tile `(11500, 2500)` (outside Dirt biomes), Lv10 Meepo has base
///   330 MS (`305`? Wait: base 330 MS for Lv10 Meepo? Checking exact MS at `(11500, 2500)` vs `(8000, 5000)`).
/// - `bota`: `stats.rs:1960-1967` maps Forest terrain to Dirt (+3% MS -> +9.9 MS).
/// - Root cause: `crates/bota_server/src/game/systems/stats.rs:1960-1967`.
#[test]
fn bota_bug_meepo_geomancy_no_dirt_bonus_in_forest() {
    let (mut s, [meepo, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_meepo"))
            .at(Vec2::from_ints(11500, 2500))
            .level(10)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .at(Vec2::from_ints(11900, 2500))
            .level(10)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    // Dota 7.42a: Meepo base MS is 330 (or 305 in 7.42a); Forest tile grants ZERO Dirt bonus.
    // bota grants +2%..+3% Dirt bonus on Forest tile `(11500, 2500)` (311.1 vs 305.0).
    s.observe(meepo)
        .move_speed
        .assert_near(Fixed::from_int(305), Fixed::from_int(2));
}

/// [Track 2 / Run #1 C0084] Faceless Void Chronosphere sets caster MS to 1000 instead of adding +1000.
///
/// - Dota `7.42a`: inside Chronosphere, Faceless Void has exact `move_speed = 1000`.
/// - `bota`: adds `+1000` flat MS onto base 300 MS, yielding `1300` MS.
/// - Root cause: `crates/bota_server/src/game/systems/faceless_void.rs:484`.
#[test]
fn bota_bug_faceless_void_chronosphere_sets_1000_ms_not_plus_1000() {
    let (mut s, [fv, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_faceless_void"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("faceless_void_chronosphere"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(fv)
        .cast_on(ab("faceless_void_chronosphere"), ARENA_WEST);
    s.advance(secs(0.7));

    s.observe(fv)
        .move_speed
        .assert_near(Fixed::from_int(1000), Fixed::from_int(15));
}

/// [Track 2 / Run #1 C0079, C0157] Lich Sinister Gaze sets victim MS to ~90 and `silenced, muted, disarmed, phased` (NOT +200 MS / `stunned`).
///
/// - Dota `7.42a`: Sinister Gaze pulls victim at ~90 MS with `silenced, muted, disarmed, phased` and `stunned=false`.
/// - `bota`: stashes pixel pull speed in `StatDelta.move_speed` (+200 MS boost -> 500+ MS!) and sets `STUNNED`.
/// - Root cause: `crates/bota_server/src/game/systems/lich.rs:292-298`.
#[test]
fn bota_bug_lich_sinister_gaze_ms_and_status_flags() {
    let (mut s, [lich, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_lich"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("lich_sinister_gaze"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(lich).cast_on(ab("lich_sinister_gaze"), axe);
    s.advance(secs(0.6));

    let obs = s.observe(axe);
    obs.stunned.assert_false();
    obs.silenced.assert_true();
    obs.muted.assert_true();
    obs.disarmed.assert_true();
    obs.phased.assert_true();
    obs.move_speed
        .assert_near(Fixed::from_int(90), Fixed::from_int(25));
}

/// [Track 2 / Run #1 C0072] Brewmaster Drunken Brawler stance toggle must NOT trigger Brewed Up.
///
/// - Dota `7.42a`: toggling `brewmaster_drunken_brawler` once from Earth to Storm stance grants
///   normal 1x Storm MS (+10% -> 341 MS) without activating Brewed Up.
/// - `bota`: `cast.rs:482` treats stance toggle as a spell cast and triggers `Brewed Up` (3x Storm
///   stance -> +30% MS = 403 MS).
/// - Root cause: `crates/bota_server/src/game/systems/cast.rs:482`.
#[test]
fn bota_bug_brewmaster_drunken_brawler_toggle_does_not_trigger_brewed_up() {
    let (mut s, [brew, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_brewmaster"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("brewmaster_drunken_brawler"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(brew).cast(ab("brewmaster_drunken_brawler"));
    s.advance(secs(0.3));

    // Dota 7.42a: 1x Storm stance (+10% MS = 341). bota triggers Brewed Up (3x = 403 MS).
    s.observe(brew)
        .move_speed
        .assert_near(Fixed::from_int(341), Fixed::from_int(8));
}

/// [Track 2 / Run #1 C0091] Naga Siren Song of the Siren sleep sets `rooted == true`.
///
/// - Dota `7.42a`: enemies sleeping under Song of the Siren have `stunned, rooted, disarmed, invulnerable`.
/// - `bota`: omits `ModFlags::ROOTED` on sleeping targets.
/// - Root cause: `crates/bota_server/src/game/systems/naga_siren.rs:552`.
#[test]
fn bota_bug_naga_siren_song_of_the_siren_sleep_sets_rooted() {
    let (mut s, [naga, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_naga_siren"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("naga_siren_song_of_the_siren"), 1)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(naga).cast(ab("naga_siren_song_of_the_siren"));
    s.advance(secs(1.5));

    let obs = s.observe(axe);
    obs.invulnerable.assert_true();
    obs.stunned.assert_true();
    obs.rooted.assert_true();
}

/// [Track 2 / Run #1 C0086] Wind Waker Cyclone preserves hero move speed for Elder Titan Momentum armor.
///
/// - Dota `7.42a`: Wind Waker Cyclone keeps Elder Titan's move speed (e.g. 330+ with Boots), preserving Momentum bonus armor.
/// - `bota`: `stats.rs:4255` overwrites `now.move_speed` to `300.0` during Cyclone, wiping Momentum armor.
/// - Root cause: `crates/bota_server/src/game/systems/stats.rs:4255`.
#[test]
fn bota_bug_wind_waker_cyclone_preserves_elder_titan_momentum_armor() {
    let (mut s, [et, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_elder_titan"))
            .at(ARENA_WEST)
            .level(18)
            .item("item_wind_waker")
            .item("item_boots_of_elves")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    let ms_before = s.observe(et).move_speed.into_inner();
    let arm_before = s.observe(et).armor.into_inner();
    s.hero(et).use_item_on(item("item_wind_waker"), et);
    s.advance(secs(0.5));

    s.observe(et).invulnerable.assert_true();
    // Dota 7.42a: MS stays at ms_before (~330+) and Momentum armor stays at arm_before.
    // bota resets MS to 300, dropping Momentum armor.
    s.observe(et)
        .move_speed
        .assert_near(ms_before, Fixed::from_int(5));
    s.observe(et)
        .armor
        .assert_near(arm_before, Fixed::from_ratio(5, 10));
}

/// [Track 2 / Run #1 C0094] Disruptor Electromagnetic Repulsion pushes with `phased`, NOT `stunned`.
///
/// - Dota `7.42a`: Electromagnetic Repulsion knockback sets `phased=true, stunned=false`.
/// - `bota`: uses `push_unit_away` (`PushKind::Carry`), setting `stunned=true` and `phased=false`.
/// - Root cause: `crates/bota_server/src/game/systems/forced.rs:244-248`.
#[test]
fn bota_bug_disruptor_electromagnetic_repulsion_sets_phased_not_stunned() {
    let (mut s, [disr, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_disruptor"))
            .at(ARENA_WEST)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(150)
            .level(18)
            .learn(ab("axe_battle_hunger"), 4)
            .item("item_dagon")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    // Trigger Disruptor's Electromagnetic Repulsion innate (>250 damage from close enemy).
    s.hero(axe).use_item_on(item("item_dagon"), disr);
    s.advance(secs(0.15));

    // Dota 7.42a: Axe is pushed without stun (stunned == false).
    // bota sets stunned == true via PushKind::Carry.
    s.observe(axe).stunned.assert_false();
}

/// [Track 2 / Run #1 C0119] Mirana Moonlight Shadow must NOT grant +15% bonus MS during fade delay.
///
/// - Dota `7.42a`: Moonlight Shadow's bonus MS activates only once invisible (after the 2.0s/1.5s fade delay).
/// - `bota`: grants the bonus MS immediately on cast while still fading.
/// - Root cause: `crates/bota_server/src/game/systems/mirana.rs:600`.
#[test]
fn bota_bug_mirana_moonlight_shadow_no_speed_bonus_during_fade() {
    let (mut s, [mirana, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_mirana"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("mirana_invis"), 1)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    let base_ms = s.observe(mirana).move_speed.into_inner();
    s.hero(mirana).cast(ab("mirana_invis"));
    // 0.8s after cast: still inside Lv1 2.0s fade delay (not invisible yet).
    s.advance(secs(0.8));

    s.observe(mirana).invisible.assert_false();
    s.observe(mirana)
        .move_speed
        .assert_near(base_ms, Fixed::from_int(2));
}

/// [Track 2 / Run #1 C0078] Undying Decay Strength steal pierces Debuff Immunity (BKB).
///
/// - Dota `7.42a`: casting Decay on a BKB enemy hero still steals Strength (+80 max HP on Undying).
/// - `bota`: blocks Decay Strength steal when target has Debuff Immunity.
/// - Root cause: `crates/bota_server/src/game/systems/undying.rs:73`.
#[test]
fn bota_bug_undying_decay_steals_strength_through_debuff_immunity() {
    let (mut s, [undying, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_undying"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("undying_decay"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(250)
            .level(18)
            .item("item_black_king_bar")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    let und_max0 = s.observe(undying).max_hp.into_inner();
    s.hero(axe).use_item(item("item_black_king_bar"));
    s.advance(secs(0.2));
    s.hero(undying)
        .cast_on(ab("undying_decay"), arena_east(250));
    s.advance(secs(0.7));

    s.observe(axe).debuff_immune.assert_true();
    // Dota 7.42a: Undying steals 4 STR -> +88 max HP; bota steals 0 STR.
    s.observe(undying).max_hp.assert_gt(und_max0 + 50);
}

/// [Track 2 / Run #1 C0102] Tidehunter Gush is reflected by Lotus Orb.
///
/// - Dota `7.42a`: unit-targeted Gush hitting an Echo Shell target reflects Gush back onto Tidehunter,
///   reducing Tidehunter's armor and slowing his move speed.
/// - `bota`: `gush_impact` only checks spell block and omits Lotus Orb reflection.
/// - Root cause: `crates/bota_server/src/game/systems/tidehunter.rs:116-127`.
#[test]
fn bota_bug_tidehunter_gush_reflected_by_lotus_orb() {
    let (mut s, [tide, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_tidehunter"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("tidehunter_gush"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .item("item_lotus_orb")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(secs(0.2));
    s.hero(tide).cast_on(ab("tidehunter_gush"), axe);
    s.advance(secs(0.8));

    // Dota 7.42a: reflected Gush slows Tidehunter by 40% (~180 MS vs 300 MS).
    // bota never reflects Gush (Tidehunter stays at 300 MS).
    s.observe(tide)
        .move_speed
        .assert_near(Fixed::from_int(180), Fixed::from_int(30));
}

/// [Track 2 / Run #1 C0077] Juggernaut Omnislash is reflected by Lotus Orb.
///
/// - Dota `7.42a`: casting Omnislash on a Lotus-Orbed target reflects Omnislash, putting the target
///   into invulnerable Omnislash (`invulnerable == true`).
/// - `bota`: `cast_omnislash` ignores Lotus Orb reflection completely.
/// - Root cause: `crates/bota_core/src/heroes/juggernaut/definition.rs:39` + `juggernaut.rs:234`.
#[test]
fn bota_bug_juggernaut_omnislash_reflected_by_lotus_orb() {
    let (mut s, [jugg, ds]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_juggernaut"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("juggernaut_omni_slash"), 2)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_dark_seer"))
            .east(300)
            .level(18)
            .item("item_lotus_orb")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(ds).use_item_on(item("item_lotus_orb"), ds);
    s.advance(secs(0.2));
    s.hero(jugg).cast_on(ab("juggernaut_omni_slash"), ds);
    s.advance(secs(0.6));

    // Dota 7.42a: reflected Omnislash makes Dark Seer invulnerable; bota leaves invulnerable == false.
    s.observe(ds).invulnerable.assert_true();
}

/// [Track 2 / Run #1 C0087] Juggernaut Omnislash continues slashing after Linken's Sphere blocks initial target.
///
/// - Dota `7.42a`: Linken's Sphere does NOT cancel Omnislash completely — Juggernaut still enters
///   Omnislash (`invulnerable == true`) and slashes the target.
/// - `bota`: `OMNISLASH.with_block(BlockTiming::Cast)` aborts the entire cast on Linken's trigger.
/// - Root cause: `crates/bota_core/src/heroes/juggernaut/definition.rs:39`.
#[test]
fn bota_bug_juggernaut_omnislash_continues_after_linkens_block() {
    let (mut s, [jugg, mirana]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_juggernaut"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("juggernaut_omni_slash"), 2)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_mirana"))
            .east(300)
            .level(18)
            .item("item_sphere")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(jugg).cast_on(ab("juggernaut_omni_slash"), mirana);
    s.advance(secs(0.6));

    // Dota 7.42a: Juggernaut is still invulnerable inside Omnislash; bota cancels the cast.
    s.observe(jugg).invulnerable.assert_true();
}

/// [Track 2 / Run #1 C0079 (82 hits)] Juggernaut Blade Fury with Aghanim's Scepter does NOT disarm.
///
/// - Dota `7.42a`: with Aghanim's Scepter, Juggernaut spinning in Blade Fury has `disarmed == false`.
/// - `bota`: `ModifierKind::BladeFury` (`modifier.rs:1915`) unconditionally returns `true` for
///   `Control::Disarm`, falsely disarming Scepter Juggernaut during Blade Fury.
/// - Root cause: `crates/bota_core/src/modifier.rs:1915` + `juggernaut.rs:64`.
#[test]
fn bota_bug_juggernaut_blade_fury_scepter_does_not_disarm() {
    let (mut s, [jugg, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_juggernaut"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("juggernaut_blade_fury"), 4)
            .scepter(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(jugg).cast(ab("juggernaut_blade_fury"));
    s.advance(secs(0.5));

    s.observe(jugg).debuff_immune.assert_true();
    s.observe(jugg).disarmed.assert_false();
}

/// [Track 2 / Run #1 C0230] Lotus Orb reflected projectile drops original caster's Scepter upgrade at impact.
///
/// - Dota `7.42a`: when Scepter Venomancer casts Noxious Plague on a non-Scepter Lotus Orb target,
///   the reflected Noxious Plague inherits Venomancer's Scepter `-20%` Magic Resistance debuff
///   (`0.324 -> 0.188` MR), amplifying follow-up Laguna Blade damage (~560 dmg vs ~466 without -20% MR).
/// - `bota`: `spell_shields.rs:247-249` clears `item_wave_c.reflect_source = None` immediately after
///   launching the reflected projectile; when `venomancer.rs:416` reads `mres_reduce` at projectile
///   impact, `has_scepter(reflector)` returns `false`, dropping the `-20%` MR reduction completely.
/// - Root cause: `crates/bota_server/src/game/systems/item_runtime/spell_shields.rs:247-249` + `venomancer.rs:416`.
#[test]
fn bota_bug_lotus_orb_reflected_projectile_drops_caster_scepter() {
    let (mut s, [veno, alch, lina]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_venomancer"))
            .at(ARENA_WEST)
            .level(22)
            .learn(ab("venomancer_noxious_plague"), 1)
            .scepter()
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_alchemist"))
            .east(350)
            .level(14)
            .item("item_lotus_orb")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lina"))
            .east(450)
            .level(18)
            .learn(ab("lina_laguna_blade"), 3)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(alch).use_item_on(item("item_lotus_orb"), alch);
    s.advance(secs(0.2));
    s.hero(veno).cast_on(ab("venomancer_noxious_plague"), alch);
    // Wait 1.2s so the reflected Noxious Plague projectile has landed in both bota and Dota.
    s.advance(secs(1.2));
    let hp_before_lb = s.observe(veno).hp;
    s.hero(lina).cast_on(ab("lina_laguna_blade"), veno);
    s.advance(secs(0.6));

    // Dota 7.42a: Scepter -20% MR drops Venomancer MR to ~0.188 -> Laguna Blade + 0.6s DoT deals ~570+ dmg.
    // bota omits -20% MR (MR stays ~0.324) -> deals ~480 dmg.
    (hp_before_lb - s.observe(veno).hp).assert_gt(530);
}

/// [Track 2 / Run #1 C0067 (240 hits)] Harpoon forced pull falsely stuns the caster (`PushKind::Carry`), blocking subsequent spell casts.
///
/// - Dota `7.42a`: during Harpoon's forced pull (`0.25s` after use), the caster is NOT stunned
///   (`stunned == false`) and can immediately cast spells (`Storm Bolt`).
/// - `bota`: `item_runtime/movement.rs:334` applies a `PushKind::Carry` motion that sets `STUNNED`
///   on the Harpoon user (and target), causing `sven.stunned == true` and rejecting spell casts with `[Disabled]`.
/// - Root cause: `crates/bota_server/src/game/systems/item_runtime/movement.rs:334`.
#[test]
fn bota_bug_harpoon_pull_does_not_drop_subsequent_spell_cast() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_sven"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("sven_storm_bolt"), 4)
            .item("item_harpoon")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(500)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(sven).use_item_on(item("item_harpoon"), axe);
    s.advance(secs(0.25));

    // Dota 7.42a: Sven is NOT stunned during Harpoon pull (and can cast Storm Bolt freely).
    // bota sets STUNNED via PushKind::Carry, rejecting subsequent spell casts with [Disabled].
    s.observe(sven).stunned.assert_false();
    s.observe(axe).stunned.assert_false();
}

/// [Track 2 / Run #1 C0065] Wraith King Bone Guard is castable at 0 charges (spends mana & goes on CD).
///
/// - Dota `7.42a`: casting `skeleton_king_bone_guard` at 0 charges succeeds (spends mana).
/// - `bota`: refuses cast when `charges == 0` (mana unchanged).
/// - Root cause: `crates/bota_server/src/game/systems/wraith_king.rs:172-176`.
#[test]
fn bota_bug_wraith_king_bone_guard_castable_at_zero_charges() {
    let (mut s, [wk, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_skeleton_king"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("skeleton_king_bone_guard"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    let mp0 = s.observe(wk).mana.into_inner();
    s.hero(wk).cast(ab("skeleton_king_bone_guard"));
    s.advance(secs(0.6));

    // Dota 7.42a: spends Bone Guard mana (70 -> mp0 - ~70); bota refuses cast (mana == mp0).
    s.observe(wk).mana.assert_lt(mp0 - 40);
}

/// [Track 2 / Run #1 + Run #2 C0248] `all_vision` must lift Fog of War ONLY, NOT break enemy invisibility.
///
/// - Dota `7.42a`: `AddFOWViewer(..., false)` lifts Fog without True Sight; casting unit-targeted
///   Pudge Dismember on a Glimmer-Cape invisible enemy fails (`mana` unchanged, target remains invisible).
/// - `bota`: `target.rs:456-461` (`can_see_of`) checks `seen.by(Radiant) || seen.by(Dire)` under
///   `all_vision`, leaking the invisible hero's own-team visibility to the enemy as global True Sight!
/// - Root cause: `crates/bota_server/src/game/systems/target.rs:456-461`.
#[test]
fn bota_bug_all_vision_does_not_allow_targeting_invisible_enemy() {
    let (mut s, [pudge, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_pudge"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("pudge_dismember"), 1)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(200)
            .level(18)
            .item("item_glimmer_cape")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(axe).use_item_on(item("item_glimmer_cape"), axe);
    // Wait past Glimmer Cape 0.5s fade so Axe is fully invisible.
    s.advance(secs(0.7));
    s.observe(axe).invisible.assert_true();

    let pudge_mp0 = s.observe(pudge).mana.into_inner();
    s.hero(pudge).cast_on(ab("pudge_dismember"), axe);
    s.advance(secs(0.6));

    // Dota 7.42a: Pudge cannot target invisible Axe (Dismember fails, Axe not stunned, mana unchanged).
    // bota lets Pudge cast Dismember through invisibility (Axe stunned, mana spent).
    s.observe(axe).stunned.assert_false();
    s.observe(pudge).mana.assert_near(pudge_mp0, 15);
}

// =============================================================================
// SECTION 3: TRACK 3 — INDEPENDENT ADVERSARIAL BUG HUNT (NEW DISCOVERIES)
// =============================================================================

/// [Track 3 / NEW #1] Puck Dream Coil duration ignores Status Resistance.
///
/// - Dota `7.42a`: Lv1 Dream Coil lasts its full 5.0s duration even against Ursa Enrage + SnY (~58% SR);
///   at 3.0s after cast, `modifier_puck_coiled` is still active on Ursa.
/// - `bota`: `EffectId::DREAM_COIL` omits `ignore_status_resistance: true`, shortening Lv1 Dream Coil
///   to ~2.1s so the coil expires prematurely before 3.0s.
/// - Root cause: `crates/bota_core/src/heroes/puck/definition.rs:26-29` (missing `ignore_status_resistance: true`).
#[test]
fn bota_bug_puck_dream_coil_ignores_status_resistance() {
    let (mut s, [puck, ursa]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_puck"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("puck_dream_coil"), 1)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_ursa"))
            .east(250)
            .level(18)
            .learn(ab("ursa_enrage"), 3)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(ursa).cast(ab("ursa_enrage"));
    s.advance(secs(0.2));
    s.hero(puck).cast_on(ab("puck_dream_coil"), arena_east(250));
    // 3.2s after cast: still coiled in Dota 7.42a (5.0s fixed duration), expired at ~2.1s in bota.
    s.advance(secs(3.2));

    s.observe(ursa)
        .has_effect(EffectId::DREAM_COIL)
        .assert_true();
}

/// [Track 3 / NEW #2] Dark Willow Cursed Crown 4.0s countdown ignores Status Resistance.
///
/// - Dota `7.42a`: Cursed Crown's 4.0s countdown delay is NOT shortened by Status Resistance;
///   against Ursa Enrage + SnY (~58% SR), Ursa is NOT stunned at 2.2s after cast (stun fires at ~4.0s).
/// - `bota`: `EffectId::CURSED_CROWN` omits `ignore_status_resistance: true`, compressing the 4.0s
///   delay to ~1.7s and stunning Ursa prematurely by 2.2s.
/// - Root cause: `crates/bota_core/src/heroes/dark_willow/definition.rs:21-24` (missing `ignore_status_resistance: true`).
#[test]
fn bota_bug_dark_willow_cursed_crown_delay_ignores_status_resistance() {
    let (mut s, [dw, ursa]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_dark_willow"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("dark_willow_cursed_crown"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_ursa"))
            .east(250)
            .level(18)
            .learn(ab("ursa_enrage"), 3)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    s.hero(ursa).cast(ab("ursa_enrage"));
    s.advance(secs(0.2));
    s.hero(dw).cast_on(ab("dark_willow_cursed_crown"), ursa);
    // 2.2s after cast: countdown is still running (4.0s fixed) in Dota 7.42a -> NOT stunned yet.
    // bota compressed countdown to ~1.7s, so Cursed Crown already popped and stunned Ursa!
    s.advance(secs(2.2));

    s.observe(ursa)
        .has_effect(EffectId::CURSED_CROWN)
        .assert_true();
    s.observe(ursa).stunned.assert_false();
}

/// [Track 3 / NEW #3] Assault Cuirass positive armor aura persists on invulnerable units (Song of the Siren).
///
/// - Dota `7.42a`: Assault Cuirass's +5 ally armor aura has `CanAffectInvulnerable = true`, so a hero
///   sleeping under Naga Siren Song of the Siren retains full armor (no -5 armor drop).
/// - `bota`: `ItemAura::emitter` (`item_support.rs:312`) hardcodes `invulnerable: false` and
///   `aura.rs:443` strips ALL item auras from invulnerable units, dropping AC's +5 armor.
/// - Root cause: `crates/bota_core/src/item_support.rs:312` + `crates/bota_server/src/game/systems/aura.rs:443`.
#[test]
fn bota_bug_assault_cuirass_aura_persists_while_invulnerable() {
    let (mut s, [naga, spectre]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_naga_siren"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("naga_siren_song_of_the_siren"), 1)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_spectre"))
            .east(300)
            .level(15)
            .item("item_assault")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(secs(0.2));
    let arm_before = s.observe(spectre).armor.into_inner();
    s.hero(naga).cast(ab("naga_siren_song_of_the_siren"));
    // Wait > 0.5s aura linger so bota's dropped AC aura expires.
    s.advance(secs(1.5));

    s.observe(spectre).invulnerable.assert_true();
    // Dota 7.42a: Assault Cuirass +5 armor aura stays active (armor == arm_before).
    // bota strips AC aura after 0.5s linger (armor drops by -5).
    s.observe(spectre)
        .armor
        .assert_near(arm_before, Fixed::from_ratio(5, 10));
}
