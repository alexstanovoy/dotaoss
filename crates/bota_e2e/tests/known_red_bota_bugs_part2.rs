//! Regression candidates for build 6997. Retain passing controls when moving the cases.

use bota_core::{hero_by_key, item_by_key};
use bota_proto::{AbilityId, EffectId, Fixed, HeroId, ItemId};
use bota_testkit::vscript::catalog;
use bota_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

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
// SECTION 1: DAMAGE PIPELINE, BREAK, BARRIERS & ORDER OF OPERATIONS
// =============================================================================

/// Nyx Assassin Spiked Carapace reflects post-mitigation damage as Pure, not the incoming damage type.
///
/// - Dota `7.42a`: When Lina (with Cloak) casts Lv3 Laguna Blade on Carapaced Nyx, Carapace
///   reflects the post-mitigation damage as Pure damage (~500 dmg -> Lina HP ~922/1420).
/// - `bota`: `on_damage_nyx_assassin` reflects post-mitigation damage using the incoming
///   `DamageKind::Magical`, causing Lina's own Magic Resistance + Cloak to mitigate it a second
///   time (Lina HP ~1087/1420).
/// - Root cause: `crates/bota_server/src/game/systems/nyx_assassin.rs:257-266` and
///   `crates/bota_server/src/game/systems/hitting.rs:1941-1949`.
/// - Bug class: Damage pipeline (post-mitigation reflection damage kind).
#[test]
fn bota_bug_nyx_spiked_carapace_double_mitigates_reflected_damage() {
    let (mut s, [nyx, lina]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_nyx_assassin"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("nyx_assassin_spiked_carapace"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lina"))
            .east(350)
            .level(18)
            .learn(ab("lina_laguna_blade"), 3)
            .item("item_cloak")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(nyx).cast(ab("nyx_assassin_spiked_carapace"));
    s.advance(0.15.s());
    s.hero(lina).cast_on(ab("lina_laguna_blade"), nyx);
    s.advance(0.8.s());

    let obs = s.observe(lina);
    obs.stunned.assert_true();
    obs.hp.assert_le(980);
}

/// Break must disable Visage's Gravekeeper's Cloak damage reduction.
///
/// - Dota `7.42a`: While Visage is Broken by Viper Strike, Gravekeeper's Cloak provides 0%
///   damage reduction, so Laguna Blade deals full post-MR damage (Visage HP ~1249/1580).
/// - `bota`: `sync_gravekeepers_cloak` never checks `is_passive_broken`, keeping Cloak's -80%
///   incoming damage modifier active while Broken (Visage HP ~1455/1580).
/// - Root cause: `crates/bota_server/src/game/systems/visage.rs:880-905`.
/// - Bug class: Break / passive disable handling.
#[test]
fn bota_bug_visage_gravekeepers_cloak_not_disabled_by_break() {
    let (mut s, [visage, viper, lina]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_visage"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("visage_gravekeepers_cloak"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_viper"))
            .east(250)
            .level(18)
            .learn(ab("viper_viper_strike"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_lina"))
            .east(350)
            .level(18)
            .learn(ab("lina_laguna_blade"), 3)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(viper).cast_on(ab("viper_viper_strike"), visage);
    s.advance(0.8.s());
    s.hero(lina)
        .cast_on(ab("lina_laguna_blade"), visage)
        .until_cast();
    s.advance(0.6.s());

    let obs = s.observe(visage);
    obs.broken.assert_true();
    obs.hp.assert_le(1380);
}

/// Bane's Brain Sap heals after Abaddon's Aphotic Shield breaks and bursts.
///
/// - Dota `7.42a`: When full-HP Bane casts Brain Sap on an Aphotic-Shielded Abaddon, the shield
///   breaks and immediately explodes on Bane (~149 dmg), after which Brain Sap heals Bane for
///   the post-barrier health lost (Bane ends at ~1431/1500 HP).
/// - `bota`: `on_damage_bane` runs before the queued Aphotic Shield explosion resolves, wasting
///   Brain Sap's heal as overheal at 1500/1500 HP before the burst drops Bane to ~1354/1500.
/// - Root cause: `crates/bota_server/src/game/world.rs:2486` and
///   `crates/bota_server/src/game/systems/bane.rs:743-759`.
/// - Bug class: Damage/heal event resolution ordering.
#[test]
fn bota_bug_bane_brain_sap_heals_before_aphotic_shield_burst() {
    let (mut s, [abaddon, bane]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_abaddon"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("abaddon_aphotic_shield"), 4)
            .item("item_kaya")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_bane"))
            .east(450)
            .level(18)
            .learn(ab("bane_brain_sap"), 4)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(abaddon)
        .cast_on(ab("abaddon_aphotic_shield"), abaddon);
    s.advance(0.4.s());
    s.hero(abaddon).hold();
    s.hero(bane).cast_on(ab("bane_brain_sap"), abaddon);
    s.advance(0.8.s());

    s.observe(bane).hp.assert_ge(1400);
}

// =============================================================================
// SECTION 2: HEALING & RESTORATION MECHANICS
// =============================================================================

/// Io's Equilibrium innate must amplify Io's own self-heals, not only heals on allies.
///
/// - Dota `7.42a`: At 400/1600 HP, Io using Mekansm receives Equilibrium's outgoing heal amp on
///   self as well as incoming restoration amp (Io heals to ~692/1600 HP).
/// - `bota`: `stats.rs:1795` routes Equilibrium into `outgoing_ally_heal_amp_bp`, which
///   `restoration.rs:115` skips when `source == Some(target)` (Io only heals to ~674/1600 HP).
/// - Root cause: `crates/bota_server/src/game/systems/stats.rs:1795` and
///   `crates/bota_server/src/game/systems/restoration.rs:114-118`.
/// - Bug class: Healing / restoration amplification scope.
#[test]
fn bota_bug_io_equilibrium_does_not_amplify_self_heals() {
    let (mut s, [io, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_wisp"))
            .at(ARENA_WEST)
            .level(18)
            .item("item_mekansm")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(io).set_vitals(Some(400), None);
    s.advance(0.2.s());
    s.hero(io).use_item(item("item_mekansm"));
    s.advance(0.4.s());

    s.observe(io).hp.assert_ge(684);
}

/// Oracle's False Promise settlement heal must be amplified by Oracle's Holy Locket.
///
/// - Dota `7.42a`: When Oracle (holding Holy Locket) settles False Promise with positive net
///   healing (e.g. Omniknight Purification during False Promise), Oracle's +10% outgoing heal
///   amp amplifies the settled heal (Sven ends at ~1310/1860 HP).
/// - `bota`: `heal_false_promise` calls `restoration::settle_promise_healing` directly without
///   applying `outgoing_heal(caster, target, ...)`, dropping +72 HP (Sven ends at ~1238/1860 HP).
/// - Root cause: `crates/bota_server/src/game/systems/oracle.rs:677-688`.
/// - Bug class: Healing / outgoing heal amplification pipeline.
#[test]
fn bota_bug_oracle_false_promise_settlement_ignores_holy_locket() {
    let (mut s, [oracle, omni, sven, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_oracle"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("oracle_false_promise"), 1)
            .item("item_holy_locket")
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_omniknight"))
            .east(150)
            .level(18)
            .learn(ab("omniknight_purification"), 4)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_sven"))
            .east(250)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(sven).set_vitals(Some(500), None);
    s.advance(0.2.s());
    s.hero(oracle).cast_on(ab("oracle_false_promise"), sven);
    s.advance(0.5.s());
    s.hero(omni).cast_on(ab("omniknight_purification"), sven);
    s.advance(7.5.s());

    s.observe(sven).hp.assert_ge(1280);
}

/// Phoenix's Supernova restores full mana immediately upon entering the Egg.
///
/// - Dota `7.42a`: Casting Supernova immediately restores Phoenix's mana to full (~627/627) while
///   inside the Egg.
/// - `bota`: Supernova leaves Phoenix's mana spent (~378/627) until rebirth completes.
/// - Root cause: `crates/bota_server/src/game/systems/phoenix.rs:673`.
/// - Bug class: Ability cast state / mana restoration timing.
#[test]
fn bota_bug_phoenix_supernova_does_not_restore_mana_on_cast() {
    let (mut s, [phx, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_phoenix"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("phoenix_supernova"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(600)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(phx).set_vitals(Some(300), None);
    s.advance(0.2.s());
    s.hero(phx).cast(ab("phoenix_supernova"));
    s.advance(0.8.s());

    s.observe(phx).mana.assert_ge(600);
}

/// Meepo Scepter Dig (`meepo_petrify`) must set `rooted` + `ethereal` and heal continuously.
///
/// - Dota `7.42a`: During Dig, Meepo is `stunned, rooted, ethereal, invulnerable` and heals
///   smoothly (at `t+1.5s` from 500 HP, Meepo reaches ~729/1340 HP).
/// - `bota`: `cast_meepo_petrify` omits `ROOTED` and `ETHEREAL` and uses a coarse 1.0s periodic
///   tick with truncated `lv_int(duration)` (at `t+1.5s`, Meepo is only ~679/1340 HP).
/// - Root cause: `crates/bota_server/src/game/systems/meepo.rs:272-299`.
/// - Bug class: Status flags & periodic healing cadence.
#[test]
fn bota_bug_meepo_dig_scepter_flags_and_heal_cadence() {
    let (mut s, [meepo, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_meepo"))
            .at(ARENA_WEST)
            .level(18)
            .scepter()
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(meepo).set_vitals(Some(500), None);
    s.advance(0.2.s());
    s.hero(meepo).cast(ab("meepo_petrify"));
    s.advance(1.5.s());

    let obs = s.observe(meepo);
    obs.stunned.assert_true();
    obs.invulnerable.assert_true();
    obs.rooted.assert_true();
    obs.ethereal.assert_true();
    obs.hp.assert_ge(705);
}

// =============================================================================
// SECTION 3: LOTUS ORB REFLECTION & SPELL SHIELDS
// =============================================================================

/// Cast-time Lotus Orb reflection must execute BEFORE the original spell's effect.
///
/// - Dota `7.42a`: When Vengeful Spirit casts Nether Swap on Lotus-Orbed Axe, Axe's reflected
///   Nether Swap runs first (granting Axe a 450 barrier and dealing ~313 dmg to unshielded VS ->
///   VS HP ~1190/1500), and then VS's Nether Swap hits Axe's barrier (0 dmg to Axe). The same
///   inverted order also affects Chaos Knight Reality Rift, OD Astral Imprisonment, PA Phantom
///   Strike, and Riki Blink Strike.
/// - `bota`: `cast.rs:447-449` runs `reflect_ability` AFTER the original spell finishes, so VS
///   already has her barrier when Axe reflects and VS takes 0 damage (~1500/1500 HP).
/// - Root cause: `crates/bota_server/src/game/systems/cast.rs:447-449`.
/// - Bug class: Spell reflection execution ordering (cast-time Lotus Orb).
#[test]
fn bota_bug_cast_lotus_reflection_executes_after_original_spell() {
    let (mut s, [vs, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_vengefulspirit"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("vengefulspirit_nether_swap"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(450)
            .level(18)
            .item("item_lotus_orb")
            .held(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.1.s());
    s.hero(axe).hold();
    s.advance(0.1.s());
    s.hero(vs).cast_on(ab("vengefulspirit_nether_swap"), axe);
    s.advance(0.8.s());

    s.observe(vs).hp.assert_le(1300);
}

/// Gyrocopter Homing Missile impact must be reflected by Lotus Orb.
///
/// - Dota `7.42a`: When Homing Missile hits a target protected by Echo Shell, Lotus Orb reflects
///   a Homing Missile back at Gyrocopter, stunning him and dealing ~243 dmg (HP ~1243/1480).
/// - `bota`: `tick_homing_missiles` only checks `try_spell_block` (Linken's) and omits Lotus Orb
///   reflection, leaving Gyrocopter unstunned at full HP (1480/1480).
/// - Root cause: `crates/bota_server/src/game/systems/gyrocopter.rs:367`.
/// - Bug class: Missing Lotus Orb reflection on impact projectile.
#[test]
fn bota_bug_gyrocopter_homing_missile_not_reflected_by_lotus_orb() {
    let (mut s, [gyro, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_gyrocopter"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("gyrocopter_homing_missile"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(400)
            .level(18)
            .item("item_lotus_orb")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(gyro).cast_on(ab("gyrocopter_homing_missile"), axe);
    s.advance(2.0.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(4.5.s());

    let obs = s.observe(gyro);
    obs.stunned.assert_true();
    obs.hp.assert_le(1350);
}

/// Tusk Snowball hitting a Lotus-Orbed target must still deal Snowball damage to the reflector.
///
/// - Dota `7.42a`: When Tusk's Snowball impacts Lotus-Orbed Axe, Axe takes Snowball damage (~181
///   dmg -> HP ~1622/1780) even as Axe reflects Snowball.
/// - `bota`: `hit_snowball_targets` reflects Snowball first, immediately turning Axe invulnerable
///   inside his reflected Snowball before `push_spell_hit` runs, dealing 0 damage (1780/1780).
/// - Root cause: `crates/bota_server/src/game/systems/tusk.rs:776-785`.
/// - Bug class: Spell reflection vs impact damage ordering.
#[test]
fn bota_bug_tusk_snowball_lotus_reflection_negates_incoming_damage() {
    let (mut s, [tusk, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_tusk"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("tusk_snowball"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .item("item_lotus_orb")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(tusk).cast_on(ab("tusk_snowball"), axe);
    s.advance(0.3.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.hero(tusk).cast(ab("tusk_launch_snowball"));
    s.advance(1.5.s());

    s.observe(axe).hp.assert_le(1700);
}

/// Lotus-reflected Skywrath Mage Arcane Bolt must scale with the reflector's Intelligence, not Skywrath's.
///
/// - Dota `7.42a`: When low-INT Axe (~45 INT) reflects high-INT Skywrath Mage's (~95 INT) Arcane
///   Bolt via Lotus Orb, the reflected bolt uses Axe's INT (~97 net dmg after Shield of the Scion
///   -> Skywrath HP ~1224/1320).
/// - `bota`: `reflect_tracking_projectile` copies `TrackingPayload::SpellHit` verbatim with
///   Skywrath's precomputed `damage` from Skywrath's 95 INT (~145 net dmg -> HP ~1175/1320).
/// - Root cause: `crates/bota_server/src/game/systems/tracking.rs:681-720`.
/// - Bug class: Reflected tracking projectile stat recomputation.
#[test]
fn bota_bug_tracking_lotus_reflection_reuses_original_caster_damage() {
    let (mut s, [sky, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_skywrath_mage"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("skywrath_mage_arcane_bolt"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .item("item_lotus_orb")
            .held(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.1.s());
    s.hero(axe).hold();
    s.advance(0.1.s());
    s.hero(sky).cast_on(ab("skywrath_mage_arcane_bolt"), axe);
    s.advance(1.5.s());

    s.observe(sky).hp.assert_ge(1205);
}

/// Huskar Life Break must trigger Lotus Orb reflection on impact, not at cast time.
///
/// - Dota `7.42a`: Life Break reflects on impact, so Huskar leaps all the way to Axe (`~(8371, 5007)`)
///   while Axe stays near his starting position (`~(8429, 5007)`), and Huskar takes ~951 dmg
///   (`~829/1780`) while Axe takes ~606 dmg (`~1174/1780`).
/// - `bota`: `LIFE_BREAK` is declared with `BlockTiming::Cast`, so Axe reflects Life Break at cast
///   time and leaps west to collide with Huskar at the midpoint (`~(8200, 5003)` / `~(8280, 5005)`),
///   inverting damage totals as well (Huskar `~1141`, Axe `~877`).
/// - Root cause: `crates/bota_core/src/heroes/huskar/definition.rs:19` (`BlockTiming::Cast`) and
///   `crates/bota_server/src/game/systems/huskar.rs:610-635`.
/// - Bug class: Spell block/reflection timing (BlockTiming::Cast vs Impact).
#[test]
fn bota_bug_huskar_life_break_reflects_on_cast_instead_of_impact() {
    let (mut s, [huskar, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_huskar"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("huskar_life_break"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(450)
            .level(18)
            .item("item_lotus_orb")
            .held(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.1.s());
    s.hero(axe).hold();
    s.advance(0.1.s());
    s.hero(huskar)
        .cast_on(ab("huskar_life_break"), axe)
        .until_cast();
    // 1200 / 30 = 40 per tick. Five ticks into the charge the original
    // cannot have reached the target 450 away. A reflected jump has not begun.
    s.advance(166.ms());
    s.observe(axe).pos.assert_eq(arena_east(450));
    s.advance(600.ms());
    // Both finish at the target end, inside one impact radius of the cast target.
    s.observe(huskar)
        .pos
        .assert_near(arena_east(450), Fixed::from_int(128));
    s.observe(axe)
        .pos
        .assert_near(arena_east(450), Fixed::from_int(48));
}

/// Lotus-reflected Oracle Fortune's End must channel rather than releasing at 0s.
///
/// - Dota `7.42a`: When Axe reflects Fortune's End via Lotus Orb, Axe channels Fortune's End so
///   the resulting long root is still active on Oracle 3.5s after Oracle stops channeling.
/// - `bota`: `fortunes_end_begins` explicitly releases immediately when `item_wave_c.reflecting`
///   is set, firing a minimum 0.5s root that expires long before 3.5s (`rooted=false`).
/// - Root cause: `crates/bota_server/src/game/systems/oracle.rs:197-199`.
/// - Bug class: Reflected channeled ability immediate release.
#[test]
fn bota_bug_oracle_fortunes_end_lotus_reflection_cancels_channel_immediately() {
    let (mut s, [oracle, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_oracle"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("oracle_fortunes_end"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .item("item_lotus_orb")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.2.s());
    s.hero(oracle).cast_on(ab("oracle_fortunes_end"), axe);
    s.advance(0.4.s());
    s.hero(oracle).stop();
    s.advance(3.5.s());

    s.observe(oracle).rooted.assert_true();
}

/// Lotus-reflected Shadow Shaman Shackles must deal periodic damage, not only stun.
///
/// - Dota `7.42a`: Reflected Shackles both stuns and damages Shadow Shaman (~60 dmg over 1.5s ->
///   HP ~1332/1380).
/// - `bota`: `shackles_begins` guards pushing `ShacklesLink` with `if !self.item_wave_c.reflecting`,
///   so reflected Shackles deals 0 damage (HP stays 1380/1380).
/// - Root cause: `crates/bota_server/src/game/systems/shadow_shaman.rs:231-235`.
/// - Bug class: Reflected channeled ability damage link omitted.
#[test]
fn bota_bug_shadow_shaman_shackles_lotus_reflection_deals_zero_damage() {
    let (mut s, [ss, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_shadow_shaman"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("shadow_shaman_shackles"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .item("item_lotus_orb")
            .held(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.1.s());
    s.hero(axe).hold();
    s.advance(0.1.s());
    s.hero(ss).cast_on(ab("shadow_shaman_shackles"), axe);
    s.advance(1.5.s());

    let obs = s.observe(ss);
    obs.stunned.assert_true();
    obs.hp.assert_le(1360);
}

/// Lotus-reflected channeled spells (e.g. Lion Mana Drain) must tick their channel on the reflector.
///
/// - Dota `7.42a`: When Axe reflects Lion's Mana Drain via Lotus Orb, Axe actively channels Mana
///   Drain back on Lion, restoring Axe's mana as fast as Lion drains it (Axe stays at ~701/865 MP).
/// - `bota`: `cast_reflected_hero_ability` invokes `on_cast` without starting a channel state on
///   the reflector, so `mana_drain_holds` never ticks for Axe (Axe drops to ~557/865 MP).
/// - Root cause: `crates/bota_server/src/game/systems/item_runtime/spell_shields.rs:377-431`.
/// - Bug class: Reflected channeled ability channel lifecycle omitted.
#[test]
fn bota_bug_lion_mana_drain_lotus_reflection_never_ticks() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_lion"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("lion_mana_drain"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .item("item_lotus_orb")
            .held(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_lotus_orb"), axe);
    s.advance(0.1.s());
    s.hero(axe).hold();
    s.advance(0.1.s());
    s.hero(lion).cast_on(ab("lion_mana_drain"), axe);
    s.advance(1.5.s());

    s.observe(axe).mana.assert_ge(660);
}

// =============================================================================
// SECTION 4: GRIMSTROKE SOULBIND CHANNELED DUPLICATION
// =============================================================================

/// Grimstroke Soulbind + Shadow Shaman Shackles must shackle both bound targets.
///
/// - Dota `7.42a`: Casting Shackles on a Soulbound enemy shackles and stuns both bound enemies.
/// - `bota`: `shackles_begins` unconditionally calls `self.shackles_ends`, so the Soulbind
///   duplicate tears down the primary shackle and breaks both (`stunned=false` on both targets).
/// - Root cause: `crates/bota_server/src/game/systems/shadow_shaman.rs:192`.
/// - Bug class: Soulbind duplicate overwrites single-slot channel state.
#[test]
fn bota_bug_grimstroke_soulbind_shadow_shaman_shackles_cancels_both() {
    let (mut s, [grim, ss, axe, sven]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_grimstroke"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("grimstroke_soul_chain"), 3)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_shadow_shaman"))
            .east(100)
            .level(18)
            .learn(ab("shadow_shaman_shackles"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_sven"))
            .east(400)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(grim).cast_on(ab("grimstroke_soul_chain"), axe);
    s.advance(0.5.s());
    s.hero(ss).cast_on(ab("shadow_shaman_shackles"), axe);
    s.advance(1.2.s());

    s.observe(axe).stunned.assert_true();
    s.observe(sven).stunned.assert_true();
}

/// Grimstroke Soulbind + Lion Mana Drain must keep draining and slowing the primary target.
///
/// - Dota `7.42a`: Casting Mana Drain on a Soulbound enemy drains and slows both bound enemies
///   (primary Axe loses mana to ~523/615 and is slowed to ~220.5 MS).
/// - `bota`: `cast_mana_drain` calls `mana_drain_ends` and overwrites `self.mana_drain` on the
///   Soulbind duplicate, dropping the primary target (Axe stays at 615/615 MP and 315.0 MS).
/// - Root cause: `crates/bota_server/src/game/systems/lion.rs:229, 287`.
/// - Bug class: Soulbind duplicate tears down primary channel target.
#[test]
fn bota_bug_grimstroke_soulbind_lion_mana_drain_drops_primary_target() {
    let (mut s, [grim, lion, axe, _sven]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_grimstroke"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("grimstroke_soul_chain"), 3)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_lion"))
            .east(100)
            .level(18)
            .learn(ab("lion_mana_drain"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_sven"))
            .east(500)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(grim).cast_on(ab("grimstroke_soul_chain"), axe);
    s.advance(0.5.s());
    s.hero(lion).cast_on(ab("lion_mana_drain"), axe);
    s.advance(1.2.s());

    let obs = s.observe(axe);
    obs.mana.assert_le(560);
    obs.move_speed
        .assert_near(Fixed::from_ratio(2205, 10), Fixed::from_ratio(1, 1000));
}

/// Grimstroke Soulbind + Pudge Dismember must also pull the Soulbound secondary target.
///
/// - Dota `7.42a`: Dismembering a Soulbound target pulls both bound enemies toward Pudge
///   (secondary Sven is pulled west from ~8537 to ~8470).
/// - `bota`: `dismember_keeps_holding` only calls `dismember_pulls` on the channel's single
///   primary target, leaving the secondary victim stationary at ~8537.
/// - Root cause: `crates/bota_server/src/game/systems/pudge.rs:351`.
/// - Bug class: Soulbind channel tick ignores secondary bound target.
#[test]
fn bota_bug_grimstroke_soulbind_pudge_dismember_does_not_pull_secondary() {
    let (mut s, [grim, pudge, axe, sven]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_grimstroke"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("grimstroke_soul_chain"), 3)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_pudge"))
            .east(180)
            .level(18)
            .learn(ab("pudge_dismember"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_sven"))
            .east(550)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(grim).cast_on(ab("grimstroke_soul_chain"), axe);
    s.advance(0.5.s());
    s.hero(pudge)
        .cast_on(ab("pudge_dismember"), axe)
        .until_cast();
    s.advance(1.s());
    // Pull 75 units/s. Thirty steps after release plus the release step
    // if the pull ran on it: x in [550 − 31 × 2.5, 550 − 30 × 2.5].
    s.observe(sven).pos.assert_near(
        arena_east(475)
            - bota_proto::Vec2 {
                x: Fixed::from_ratio(5, 4),
                y: Fixed::ZERO,
            },
        Fixed::from_ratio(5, 4),
    );
}

// =============================================================================
// SECTION 5: STATUS RESISTANCE SEMANTICS
// =============================================================================

/// Silencer Last Word 4.0s countdown must ignore Status Resistance.
///
/// - Dota `7.42a`: Last Word's 4.0s timer ignores Status Resistance, so at 2.3s after cast on
///   Enrage+SnY Ursa, Last Word has not detonated yet (`silenced=false`, full HP).
/// - `bota`: `EffectId::LAST_WORD` omits `ignore_status_resistance: true`, shortening the delay
///   so Last Word detonates prematurely before 2.3s (`silenced=true`, damaged).
/// - Root cause: `crates/bota_core/src/heroes/silencer/definition.rs:22`.
/// - Bug class: Status Resistance exemption missing on EffectDef.
#[test]
fn bota_bug_silencer_last_word_delay_scales_with_status_resistance() {
    let (mut s, [sil, ursa]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_silencer"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("silencer_last_word"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_ursa"))
            .east(300)
            .level(18)
            .learn(ab("ursa_enrage"), 3)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(ursa).cast(ab("ursa_enrage"));
    s.advance(0.2.s());
    s.hero(sil).cast_on(ab("silencer_last_word"), ursa);
    s.advance(2.3.s());

    let obs = s.observe(ursa);
    obs.silenced.assert_false();
    obs.hp.assert_ge(1800);
}

/// Ancient Apparition Cold Feet 4.0s countdown must ignore Status Resistance.
///
/// - Dota `7.42a`: Cold Feet's 4.0s countdown ignores Status Resistance, so at 2.3s after cast on
///   Enrage+SnY Ursa, Ursa is not frozen yet (`stunned=false`).
/// - `bota`: `EffectId::COLD_FEET` omits `ignore_status_resistance: true`, shortening the 4.0s
///   countdown so Cold Feet freezes prematurely before 2.3s (`stunned=true`).
/// - Root cause: `crates/bota_core/src/heroes/ancient_apparition/definition.rs:28`.
/// - Bug class: Status Resistance exemption missing on EffectDef.
#[test]
fn bota_bug_ancient_apparition_cold_feet_countdown_scales_with_status_resistance() {
    let (mut s, [aa, ursa]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_ancient_apparition"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("ancient_apparition_cold_feet"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_ursa"))
            .east(300)
            .level(18)
            .learn(ab("ursa_enrage"), 3)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(ursa).cast(ab("ursa_enrage"));
    s.advance(0.2.s());
    s.hero(aa).cast_on(ab("ancient_apparition_cold_feet"), ursa);
    s.advance(2.3.s());

    s.observe(ursa).stunned.assert_false();
}

/// Invoker Cold Snap debuff duration must ignore Status Resistance.
///
/// - Dota `7.42a`: Cold Snap's overall debuff duration (6.0s at Lv7 Quas) ignores Status
///   Resistance, so `modifier_invoker_cold_snap` is still active 3.2s after cast on Bulldoze+SnY
///   Spirit Breaker.
/// - `bota`: `EffectId::COLD_SNAP` omits `ignore_status_resistance: true`, expiring Cold Snap
///   early before 3.2s.
/// - Root cause: `crates/bota_core/src/heroes/invoker/definition.rs:196`.
/// - Bug class: Status Resistance exemption missing on EffectDef.
#[test]
fn bota_bug_invoker_cold_snap_duration_scales_with_status_resistance() {
    let (mut s, [inv, sb]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_invoker"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("invoker_quas"), 7)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_spirit_breaker"))
            .east(300)
            .level(18)
            .learn(ab("spirit_breaker_bulldoze"), 4)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(inv).cast(ab("invoker_quas"));
    s.hero(inv).cast(ab("invoker_quas"));
    s.hero(inv).cast(ab("invoker_quas"));
    s.hero(inv).cast(ab("invoker_invoke"));
    s.advance(0.2.s());
    s.hero(sb).cast(ab("spirit_breaker_bulldoze"));
    s.advance(0.2.s());
    s.hero(inv).cast_on(ab("invoker_cold_snap"), sb);
    s.advance(3.2.s());

    s.observe(sb).has_effect(EffectId::COLD_SNAP).assert_true();
}

/// Doom duration and DoT rate must ignore Status Resistance.
///
/// - Dota `7.42a`: Lv3 Doom lasts its full 16.0s without compressing its Pure DoT against high
///   Status Resistance (at 9.0s on Bulldoze+SnY Spirit Breaker: `silenced=true`, HP ~1474/2200).
/// - `bota`: `EffectId::DOOM` omits `ignore_status_resistance: true`, compressing all 16s of Pure
///   damage into <9s and expiring early (`silenced=false`, HP ~1073/2200 — 401 HP too low).
/// - Root cause: `crates/bota_core/src/heroes/doom_bringer/definition.rs:26`.
/// - Bug class: Status Resistance exemption missing on EffectDef.
#[test]
fn bota_bug_doom_duration_and_dot_scale_with_status_resistance() {
    let (mut s, [doom, sb]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_doom_bringer"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("doom_bringer_doom"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_spirit_breaker"))
            .east(350)
            .level(18)
            .learn(ab("spirit_breaker_bulldoze"), 4)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(sb).cast(ab("spirit_breaker_bulldoze"));
    s.advance(0.1.s());
    s.hero(doom).cast_on(ab("doom_bringer_doom"), sb);
    s.advance(9.0.s());

    let obs = s.observe(sb);
    obs.silenced.assert_true();
    obs.hp.assert_ge(1350);
}

/// Winter Wyvern Winter's Curse duration must ignore Status Resistance.
///
/// - Dota `7.42a`: Lv3 Winter's Curse lasts its full 5.5s regardless of primary target's Status
///   Resistance, so an adjacent enemy ally (Axe) is still `taunted=true` at 3.5s.
/// - `bota`: `EffectId::WINTERS_CURSE_AURA` omits `ignore_status_resistance: true`, expiring
///   early under Spirit Breaker's SR so Axe is `taunted=false` at 3.5s.
/// - Root cause: `crates/bota_core/src/heroes/winter_wyvern/definition.rs:39`.
/// - Bug class: Status Resistance exemption missing on EffectDef.
#[test]
fn bota_bug_winter_wyvern_winters_curse_scales_with_status_resistance() {
    let (mut s, [ww, sb, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_winter_wyvern"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("winter_wyvern_winters_curse"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_spirit_breaker"))
            .east(350)
            .level(18)
            .learn(ab("spirit_breaker_bulldoze"), 4)
            .item("item_sange_and_yasha")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(450)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(sb).cast(ab("spirit_breaker_bulldoze"));
    s.advance(0.1.s());
    s.hero(ww).cast_on(ab("winter_wyvern_winters_curse"), sb);
    s.advance(3.5.s());

    s.observe(axe).taunted.assert_true();
}

/// Grimstroke Phantom's Embrace latch duration must scale with Status Resistance.
///
/// - Dota `7.42a`: Status Resistance shortens Phantom's Embrace latch duration so the phantom
///   finishes latching and detonates Rend early (at 3.2s on Bulldoze+SnY Spirit Breaker: HP
///   ~1949/2200).
/// - `bota`: `grimstroke.rs:304` uses unscaled `latch_duration` for `ph.ticks_left`, so Rend has
///   not triggered by 3.2s (HP ~2163/2200).
/// - Root cause: `crates/bota_server/src/game/systems/grimstroke.rs:304`.
/// - Bug class: Status Resistance not applied to custom runtime timer.
#[test]
fn bota_bug_grimstroke_phantoms_embrace_ignores_status_resistance() {
    let (mut s, [grim, sb]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_grimstroke"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("grimstroke_ink_creature"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_spirit_breaker"))
            .east(300)
            .level(18)
            .learn(ab("spirit_breaker_bulldoze"), 4)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(sb).cast(ab("spirit_breaker_bulldoze"));
    s.advance(0.1.s());
    s.hero(sb).hold();
    s.advance(0.1.s());
    s.hero(grim).cast_on(ab("grimstroke_ink_creature"), sb);
    s.advance(3.2.s());

    s.observe(sb).hp.assert_le(2050);
}

// =============================================================================
// SECTION 6: CAST RULES, ORDERS & FORCED RELOCATION
// =============================================================================

/// Oracle must be able to cast Purifying Flames on a Debuff-Immune (BKB) allied hero.
///
/// - Dota `7.42a`: Purifying Flames resolves normally on an allied hero who activates BKB during
///   the cast point (spends 75 mana and applies the Purifying Flames heal over time).
/// - `bota`: `validate_oracle_unit_target` rejects `is_debuff_immune` allies for Purifying Flames
///   and Fate's Edict, aborting the cast (0 mana spent, 0 heal).
/// - Root cause: `crates/bota_server/src/game/systems/oracle.rs:169-173, 400-404`.
/// - Bug class: Cast targeting / Debuff Immunity ally restriction.
#[test]
fn bota_bug_oracle_cannot_cast_purifying_flames_on_bkb_ally() {
    let (mut s, [oracle, sven, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_oracle"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("oracle_purifying_flames"), 4)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_sven"))
            .east(200)
            .level(18)
            .item("item_black_king_bar")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(sven).set_vitals(Some(600), None);
    s.advance(0.2.s());
    let mp0 = s.observe(oracle).mana.into_inner();
    s.hero(oracle).cast_on(ab("oracle_purifying_flames"), sven);
    // Activate BKB mid-cast-point (Purifying Flames cast point is 0.1s = 3 ticks).
    s.advance(33.ms());
    s.hero(sven).use_item(item("item_black_king_bar"));
    s.advance(2.0.s());

    s.observe(oracle).mana.assert_lt(mp0 - 40);
}

/// Forced relocation (Kunkka X Marks Return / Disruptor Glimpse) must cancel active move orders.
///
/// - Dota `7.42a`: Returning a moving hero via X Marks the Spot (or Glimpse) stops their move
///   order so they remain at the mark position (~(8289, 5006)).
/// - `bota`: `commit_relocation` only calls `cancel_action` when `is_channelling`, leaving
///   `UnitOrder::Move` active so the victim walks across the map immediately after return.
/// - Root cause: `crates/bota_server/src/game/systems/forced.rs:74-79`.
/// - Bug class: Forced relocation order cancellation.
#[test]
fn bota_bug_forced_relocation_does_not_cancel_move_order() {
    let (mut s, [kunkka, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_kunkka"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("kunkka_x_marks_the_spot"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(kunkka).cast_on(ab("kunkka_x_marks_the_spot"), axe);
    s.advance(0.6.s());
    s.hero(axe).move_to(arena_east(950));
    s.advance(3.5.s());

    s.observe(axe).pos.assert_eq(arena_east(300));
}

/// Casting a `Behavior::DONT_RESUME_ATTACK` spell (Terrorblade Sunder) must not chase the target.
///
/// - Dota `7.42a`: After casting Sunder on an enemy, Terrorblade stays at his cast position
///   `(8000, 5000)`.
/// - `bota`: `Order::Cast` ignores `Behavior::DONT_RESUME_ATTACK`, causing Terrorblade to walk
///   toward Axe (~146 units east to `(8146, 5024)`).
/// - Root cause: `crates/bota_server/src/game/match_world.rs:780-786` (compare `Order::Use` at `match_world.rs:705`).
/// - Bug class: Order state transition / Behavior::DONT_RESUME_ATTACK.
#[test]
fn bota_bug_cast_ignores_dont_resume_attack_behavior_flag() {
    let (mut s, [tb, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_terrorblade"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("terrorblade_sunder"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(tb).set_vitals(Some(400), None);
    s.advance(0.2.s());
    s.hero(tb).cast_on(ab("terrorblade_sunder"), axe);
    s.advance(1.0.s());

    s.observe(tb).pos.assert_eq(ARENA_WEST);
}

/// Visage Shard Stone Form on Gravekeeper's Cloak must not activate when Summon Familiars is unlearned.
///
/// - Dota `7.42a`: Casting Shard `visage_gravekeepers_cloak` with `visage_summon_familiars` at
///   level 0 does not turn Visage into an invulnerable healing stone (`stunned=false`,
///   `invulnerable=false`, HP ~510/1580).
/// - `bota`: `cast_cloak_stone_form` computes `carried_level(SUMMON_FAMILIARS).saturating_sub(1)`,
///   mapping level 0 to rank 0 (Lv1 Stone Form) so Visage turns invulnerable and heals (~554/1580).
/// - Root cause: `crates/bota_server/src/game/systems/visage.rs:227-231`.
/// - Bug class: Shard ability prerequisite / unlearned dependency check.
#[test]
fn bota_bug_visage_shard_stone_form_works_without_familiars_learned() {
    let (mut s, [visage, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_visage"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("visage_gravekeepers_cloak"), 4)
            .shard()
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(visage).set_vitals(Some(500), None);
    s.advance(0.2.s());
    s.hero(visage).cast(ab("visage_gravekeepers_cloak"));
    s.advance(1.2.s());

    let obs = s.observe(visage);
    obs.stunned.assert_false();
    obs.invulnerable.assert_false();
}

/// Kez Raptor Dance windup must not stun Kez or spend mana before the cast point finishes.
///
/// - Dota `7.42a`: At 0.4s into Raptor Dance's 1.0s cast point, Kez is not stunned
///   (`stunned=false`) and mana is still unspent (~675/675).
/// - `bota`: `kez.rs` immediately stuns Kez and deducts mana (~525/675) at cast start.
/// - Root cause: `crates/bota_server/src/game/systems/kez.rs:633-659`.
/// - Bug class: Ability cast-point windup state & mana spend timing.
#[test]
fn bota_bug_kez_raptor_dance_windup_stuns_and_spends_mana_early() {
    let (mut s, [kez, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_kez"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("kez_raptor_dance"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(kez).cast(ab("kez_raptor_dance"));
    s.advance(0.4.s());

    let obs = s.observe(kez);
    obs.stunned.assert_false();
    obs.mana.assert_ge(660);
}

// =============================================================================
// SECTION 7: HERO-SPECIFIC STATUS FLAGS & ABILITY STATE
// =============================================================================

/// Bane Nightmare sleep must set `rooted` and `phased` in addition to `stunned`.
///
/// - Dota `7.42a`: A Nightmared hero has `stunned=true, rooted=true, disarmed=true, phased=true`.
/// - `bota`: `begin_nightmare` omits `rooted`, `disarmed`, and `phased`.
/// - Root cause: `crates/bota_server/src/game/systems/bane.rs:321-325` (`begin_nightmare`).
/// - Bug class: Hero ability ModFlags omission.
#[test]
fn bota_bug_bane_nightmare_missing_rooted_and_phased_flags() {
    let (mut s, [bane, ursa]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_bane"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("bane_nightmare"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_ursa"))
            .east(300)
            .level(18)
            .learn(ab("ursa_enrage"), 3)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(ursa).cast(ab("ursa_enrage"));
    s.advance(0.2.s());
    s.hero(bane).cast_on(ab("bane_nightmare"), ursa);
    s.advance(1.5.s());

    let obs = s.observe(ursa);
    obs.stunned.assert_true();
    obs.rooted.assert_true();
    obs.phased.assert_true();
}

/// Lifestealer Scepter Infest on an enemy hero must set `rooted` and `ethereal` on Lifestealer.
///
/// - Dota `7.42a`: While Infesting an enemy hero via Scepter, Lifestealer has `rooted=true`,
///   `ethereal=true`, `invulnerable=true` (and deals higher attack/infest damage: Axe ~1589/1680).
/// - `bota`: `stats.rs:4509` returns early after `banish_out_of_world`, omitting `rooted` and
///   `ethereal` (and Axe ends at ~1622/1680).
/// - Root cause: `crates/bota_server/src/game/systems/life_stealer.rs:475-485` and
///   `crates/bota_server/src/game/systems/stats.rs:4508-4511`.
/// - Bug class: Hero ability ModFlags omission & early stats return.
#[test]
fn bota_bug_lifestealer_scepter_infest_enemy_missing_rooted_and_ethereal() {
    let (mut s, [ls, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_life_stealer"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("life_stealer_infest"), 3)
            .scepter()
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(350)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(ls).cast_on(ab("life_stealer_infest"), axe);
    s.advance(1.5.s());

    let obs = s.observe(ls);
    obs.invulnerable.assert_true();
    obs.rooted.assert_true();
    obs.ethereal.assert_true();
}

/// Earth Spirit Enchant Remnant (Petrify) must set `ethereal` and `phased` on the stone target.
///
/// - Dota `7.42a`: Petrified hero has `stunned, disarmed, ethereal, invulnerable, phased`.
/// - `bota`: `earth_spirit.rs:850` omits `ModFlags::ETHEREAL` and `ModFlags::PHASED`.
/// - Root cause: `crates/bota_server/src/game/systems/earth_spirit.rs:850-852`.
/// - Bug class: Hero ability ModFlags omission.
#[test]
fn bota_bug_earth_spirit_enchant_remnant_missing_ethereal_and_phased() {
    let (mut s, [es, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_earth_spirit"))
            .at(ARENA_WEST)
            .level(18)
            .scepter()
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(200)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(es).cast_on(ab("earth_spirit_petrify"), axe);
    s.advance(0.6.s());

    let obs = s.observe(axe);
    obs.stunned.assert_true();
    obs.invulnerable.assert_true();
    obs.ethereal.assert_true();
    obs.phased.assert_true();
}

/// Earth Spirit Rolling Boulder must set `rooted` and `phased` during the roll.
///
/// - Dota `7.42a`: While rolling, Earth Spirit has `rooted=true, invulnerable=true, phased=true`.
/// - `bota`: `ROLLING_BOULDER_CASTER` only sets `ModFlags::INVULNERABLE`, omitting `ROOTED` and
///   `PHASED`.
/// - Root cause: `crates/bota_server/src/game/systems/earth_spirit.rs:1221`.
/// - Bug class: Hero ability ModFlags omission.
#[test]
fn bota_bug_earth_spirit_rolling_boulder_missing_rooted_and_phased() {
    let (mut s, [es, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_earth_spirit"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("earth_spirit_rolling_boulder"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(es)
        .cast_on(ab("earth_spirit_rolling_boulder"), arena_east(700));
    s.advance(0.8.s());

    let obs = s.observe(es);
    obs.invulnerable.assert_true();
    obs.rooted.assert_true();
    obs.phased.assert_true();
}

/// Snapfire Scepter Gobble Up must move the gobbled ally onto Snapfire and set exact belly flags.
///
/// - Dota `7.42a`: A gobbled ally moves to Snapfire's position `(8000, 5000)`, is NOT `stunned`,
///   and has `silenced, rooted, muted, disarmed, ethereal, invulnerable, invisible, phased`.
/// - `bota`: `snapfire.rs:633` leaves the ally at their pre-gobble position `(8137, 5022)`,
///   wrongly sets `stunned=true`, and omits `silenced`, `rooted`, `muted`, and `ethereal`.
/// - Root cause: `crates/bota_server/src/game/systems/snapfire.rs:633`.
/// - Bug class: Hero ability ModFlags & passenger position sync.
#[test]
fn bota_bug_snapfire_gobble_up_wrong_flags_and_stale_position() {
    let (mut s, [snap, sven, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_snapfire"))
            .at(ARENA_WEST)
            .level(18)
            .scepter()
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_sven"))
            .east(150)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(snap).cast_on(ab("snapfire_gobble_up"), sven);
    s.advance(0.6.s());

    let obs = s.observe(sven);
    obs.stunned.assert_false();
    obs.silenced.assert_true();
    obs.rooted.assert_true();
    obs.muted.assert_true();
    obs.ethereal.assert_true();
    obs.pos.assert_eq(ARENA_WEST);
}

/// Centaur Warrunner Scepter Work Horse (Hitch a Ride) must set `rooted`, `ethereal`, and `phased`.
///
/// - Dota `7.42a`: A mounted ally in the cart has `rooted, disarmed, ethereal, invulnerable,
///   phased`.
/// - `bota`: `CENTAUR_CART` only sets `ModFlags::INVULNERABLE`, omitting `rooted`, `ethereal`,
///   and `phased`.
/// - Root cause: `crates/bota_server/src/game/systems/centaur.rs:484`.
/// - Bug class: Hero ability ModFlags omission.
#[test]
fn bota_bug_centaur_work_horse_cart_missing_rooted_ethereal_phased() {
    let (mut s, [cent, sven, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_centaur"))
            .at(ARENA_WEST)
            .level(18)
            .scepter()
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_sven"))
            .east(150)
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(cent).cast(ab("centaur_work_horse"));
    s.advance(0.3.s());
    s.hero(cent).cast_on(ab("centaur_mount"), sven);
    s.advance(0.6.s());

    let obs = s.observe(sven);
    obs.invulnerable.assert_true();
    obs.rooted.assert_true();
    obs.ethereal.assert_true();
    obs.phased.assert_true();
}

/// Chaos Knight Phantasm split invulnerability must set `stunned` and `disarmed`.
///
/// - Dota `7.42a`: During Phantasm's split invulnerability, Chaos Knight has `stunned=true,
///   disarmed=true, invulnerable=true`.
/// - `bota`: `PHANTASM_INVULN` omits `stunned` and `disarmed` (and returns early after
///   `banish_out_of_world` in `stats.rs:4509`).
/// - Root cause: `crates/bota_server/src/game/systems/chaos_knight.rs:614` and
///   `crates/bota_server/src/game/systems/stats.rs:4508-4511`.
/// - Bug class: Hero ability ModFlags omission & early stats return.
#[test]
fn bota_bug_chaos_knight_phantasm_invuln_missing_stunned_and_disarmed() {
    let (mut s, [ck, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_chaos_knight"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("chaos_knight_phantasm"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(ck).cast(ab("chaos_knight_phantasm"));
    s.advance(0.55.s());

    let obs = s.observe(ck);
    obs.invulnerable.assert_true();
    obs.stunned.assert_true();
    obs.disarmed.assert_true();
}

/// Naga Siren Mirror Image split invulnerability must set `disarmed`.
///
/// - Dota `7.42a`: After Mirror Image's basic dispel clears prior disarm, Mirror Image itself
///   applies `stunned=true, disarmed=true, invulnerable=true` during the split window.
/// - `bota`: `cast_mirror_image` omits `ModFlags::DISARMED` (`disarmed=false`).
/// - Root cause: `crates/bota_server/src/game/systems/naga_siren.rs:124-127`.
/// - Bug class: Hero ability ModFlags omission.
#[test]
fn bota_bug_naga_siren_mirror_image_invuln_missing_disarmed() {
    let (mut s, [naga, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_naga_siren"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("naga_siren_mirror_image"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(naga).cast(ab("naga_siren_mirror_image"));
    s.advance(0.55.s());

    let obs = s.observe(naga);
    obs.invulnerable.assert_true();
    obs.stunned.assert_true();
    obs.disarmed.assert_true();
}

/// Phantom Lancer Doppelganger vanish must set `stunned` and `ethereal`.
///
/// - Dota `7.42a`: During Doppelganger banish, Phantom Lancer has `stunned=true, ethereal=true,
///   invulnerable=true`.
/// - `bota`: `cast_doppelganger` / `DOPPELGANGER_PHASE` omits `stunned` and `ethereal`.
/// - Root cause: `crates/bota_server/src/game/systems/phantom_lancer.rs:413-416`.
/// - Bug class: Hero ability ModFlags omission.
#[test]
fn bota_bug_phantom_lancer_doppelganger_missing_stunned_and_ethereal() {
    let (mut s, [pl, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_phantom_lancer"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("phantom_lancer_doppelwalk"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(pl)
        .cast_on(ab("phantom_lancer_doppelwalk"), ARENA_WEST);
    s.advance(0.5.s());

    let obs = s.observe(pl);
    obs.invulnerable.assert_true();
    obs.stunned.assert_true();
    obs.ethereal.assert_true();
}

/// Morphling Waveform must set `phased` while traveling.
///
/// - Dota `7.42a`: During Waveform, Morphling has `invulnerable=true, phased=true`.
/// - `bota`: `morphling.rs:119` only sets `ModFlags::INVULNERABLE`, omitting `ModFlags::PHASED`.
/// - Root cause: `crates/bota_server/src/game/systems/morphling.rs:119`.
/// - Bug class: Hero ability ModFlags omission.
#[test]
fn bota_bug_morphling_waveform_missing_phased() {
    let (mut s, [morph, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_morphling"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("morphling_waveform"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(900)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(morph)
        .cast_on(ab("morphling_waveform"), arena_east(800));
    s.advance(0.3.s());

    let obs = s.observe(morph);
    obs.invulnerable.assert_true();
    obs.phased.assert_true();
}

/// Void Spirit Aether Remnant pull must NOT set `stunned`.
///
/// - Dota `7.42a`: Aether Remnant deals impact damage (~167 dmg) and pulls the victim with
///   `stunned=false`.
/// - `bota`: `trigger_aether_remnant` applies `ModFlags::STUNNED` (`stunned=true`) for the pull.
/// - Root cause: `crates/bota_server/src/game/systems/void_spirit.rs:661`.
/// - Bug class: Hero ability ModFlags over-application (spurious Stunned).
#[test]
fn bota_bug_void_spirit_aether_remnant_pull_wrongly_sets_stunned() {
    let (mut s, [vs, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_void_spirit"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("void_spirit_aether_remnant"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(300)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(vs)
        .cast_vector(
            ab("void_spirit_aether_remnant"),
            arena_east(150),
            arena_east(600),
        )
        .until_damage_on(axe);
    // Inside the 1.6 s pull, after the 240 magical impact.
    s.advance(100.ms());
    let obs = s.observe(axe);
    obs.hp.assert_le(1560);
    obs.stunned.assert_false();
}
