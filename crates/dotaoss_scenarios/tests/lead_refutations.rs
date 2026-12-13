//! Leads and catalog cases where live Dota 7.42a (build 6997) agrees with DotaOSS: each test passes in
//! DotaOSS and in the VScript oracle on live Dota.

use dotaoss_core::{hero_by_key, item_by_key};
use dotaoss_proto::{AbilityId, AbilityId as Ab, Fixed, HeroId, ItemId, Team, Vec2, fixed};
use dotaoss_testkit::vscript::catalog;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

fn hero(key: &str) -> HeroId {
    hero_by_key(key).unwrap_or_else(|| panic!("unknown hero key: {key}"))
}

fn ab(key: &str) -> AbilityId {
    catalog::resolve_ability_key(key).unwrap_or_else(|| panic!("unknown ability key: {key}"))
}

fn item(key: &str) -> ItemId {
    item_by_key(key).unwrap_or_else(|| panic!("unknown item key: {key}"))
}

#[test]
fn meat_hook_frees_pudge_once_it_latches() {
    let (mut s, [pudge, sven]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).learn(Ab::MEAT_HOOK, 1).passive(),
        Seat::dire(HeroId::SVEN).east(600).passive(),
    ])
    .build();
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(600))
        .until_damage_on(sven);
    s.advance(100.ms());
    s.observe(pudge).muted.assert_false();
    s.observe(pudge).rooted.assert_false();
}

#[test]
fn wolf_bite_leaves_lycan_where_he_cast_it() {
    let (mut s, [lycan, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN)
            .level(18)
            .learn(Ab::SHAPESHIFT, 1)
            .scepter()
            .facing(arena_east(200))
            .passive(),
        Seat::rad(HeroId::SVEN).east(200).passive(),
        Seat::dire(HeroId::AXE).east(1500).passive(),
    ])
    .build();
    s.hero(lycan).cast_on(Ab::WOLF_BITE, ally).until_cast();
    s.advance(500.ms());
    s.observe(lycan).pos.assert_eq(arena_east(0));
}

#[test]
fn culling_blade_reaches_a_creep_187_units_away_without_walking() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(6)
            .learn(Ab::CULLING_BLADE, 1)
            .facing(arena_east(187))
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let creep = s.spawn_demo_melee_creep(axe, Team::Dire, arena_east(187));
    // Dota lets an order target a unit a cheat spawned only from the next tick on.
    s.advance(33.ms());
    s.hero(axe)
        .try_cast_on(Ab::CULLING_BLADE, creep)
        .expect_accepted();
    // Cast point 0.3 s.
    s.advance(400.ms());
    s.observe(axe)
        .ability(Ab::CULLING_BLADE)
        .cooldown
        .assert_gt(0.ms());
}

#[test]
fn radiant_base_spot_west_of_mid_tier_three_gets_tower_armor() {
    let (mut s, [pudge, _]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    let own = s.observe(pudge).armor.into_inner();
    // Dota world (-3900, -3500): the tower aura's +5 armor applies there in Dota too.
    s.hero(pudge).at(Vec2::from_ints(4292, 4692));
    s.advance(1.s());
    s.observe(pudge).armor.assert_eq(own + fixed!(5));
}

#[test]
fn visage_familiars_attack_a_nearby_enemy() {
    let (mut s, [visage, sven]) = TestServer::arena([
        Seat::rad(HeroId::VISAGE)
            .level(6)
            .learn(Ab::SUMMON_FAMILIARS, 1)
            .disarmed()
            .held(),
        Seat::dire(HeroId::SVEN).east(400).disarmed().held(),
    ])
    .build();
    s.hero(visage).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let summoned = s.checkpoint();
    s.advance(4.s());
    s.observe_damage_since(summoned, sven).assert_gt(0);
}

#[test]
fn multishot_channels_and_lands_arrows_without_attacks() {
    let (mut s, [drow, sven]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(4)
            .learn(Ab::MULTISHOT, 1)
            .facing(arena_east(500))
            .passive(),
        Seat::dire(HeroId::SVEN).east(500).passive(),
    ])
    .build();
    s.hero(drow)
        .cast_on(Ab::MULTISHOT, arena_east(500))
        .until_cast();
    let cast = s.checkpoint();
    s.advance(500.ms());
    s.observe(drow)
        .has_effect(dotaoss_proto::EffectId::MULTISHOT_CHANNEL)
        .assert_true();
    s.advance(1.s());
    s.observe_damage_since(cast, sven)
        .by_ability(Ab::MULTISHOT)
        .assert_gt(0);
    s.observe_damage_since(cast, sven).by_attack().assert_eq(0);
}

#[test]
fn drow_does_not_resume_her_attack_order_after_gust() {
    let (mut s, [drow, sven]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .level(4)
            .learn(Ab::GUST, 1)
            .facing(arena_east(500))
            .passive(),
        Seat::dire(HeroId::SVEN).east(500).passive(),
    ])
    .build();
    s.hero(drow).attack(sven).until_damage_on(sven);
    s.hero(drow).cast_on(Ab::GUST, arena_east(500)).until_cast();
    let gust = s.checkpoint();
    s.advance(3.s());
    s.observe_damage_since(gust, sven).by_attack().assert_eq(0);
}

/// `StatusMana 300` in Dota's unit data.
#[test]
fn spirit_bear_has_a_300_mana_pool() {
    let (mut s, [druid, _]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).held(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.observe(bear).max_mana.assert_eq(300);
}

/// Refutes the lead that Meepo's Geomancy gives no dirt bonus on the forest floor: once Geomancy
/// has thought after Meepo's spawn, Dota 7.42a gives a level-10 Meepo at (11488, 2560) its
/// `dirt_move_speed` 2% (305 * 1.02 = 311.1), as on any ground out of the water. The lead read his
/// speed 0.2 s after the spawn, before that first think.
#[test]
fn geomancy_gives_its_dirt_bonus_on_the_forest_floor() {
    let (mut s, [meepo, _axe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .at(Vec2::from_ints(11488, 2560))
            .level(10)
            .disarmed(),
        Seat::dire(HeroId::AXE)
            .at(Vec2::from_ints(13248, 5000))
            .level(10)
            .disarmed(),
    ])
    .passive()
    .build();
    s.advance(2.s());
    s.observe(meepo)
        .move_speed
        .assert_in(dotaoss_testkit::Interval::ratio(
            Fixed::from_int(305),
            102,
            100,
        ));
}

/// Refutes the DOTA_BUG candidate that Dota 7.42a slides Crystal Clone past its hop: on ground
/// where Dota keeps the hero, it slides exactly `hop_distance` 275 units, as DotaOSS does (the 304
/// came from the old arena spot, where Dota first moved the hero off blocked ground).
#[test]
fn crystal_clone_slides_its_hop_distance() {
    let (mut s, [cm, _]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .shard()
            .facing(arena_east(600))
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_CLONE, arena_east(600))
        .until_cast();
    s.advance(600.ms());
    s.observe(cm).pos.assert_eq(arena_east(275));
}

/// Refutes the DOTA_BUG pin that Dota 7.42a over-extends level-4 Split Earth's stun: Dota stuns for
/// its data's 1.7 s (51 ticks), as DotaOSS does. Still stunned 1.6 s after the stun starts, free 1.75 s
/// after it.
#[test]
fn split_earth_stuns_for_its_data_duration() {
    let (mut s, [lesh, axe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(8)
            .learn(Ab::SPLIT_EARTH, 4),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .passive()
    .build();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(300))
        .until_cast();
    s.wait_status(axe, dotaoss_proto::StatusFlags::STUNNED);
    s.advance(1.6.s());
    s.observe(axe).stunned.assert_true();
    s.advance(150.ms());
    s.observe(axe).stunned.assert_false();
}

/// Refutes the DOTA_BUG pin that Dota 7.42a never phases Troll in Battle Trance: Dota phases him
/// while an enemy is inside the trance's `range` 900 (here Axe at 300), as DotaOSS does. The pin's
/// Axe stood 3500 away, where Dota rightly leaves Troll unphased (that half is the red test
/// `skills_dotaoss_bug_battle_trance_does_not_phase_without_an_eligible_target`).
#[test]
fn battle_trance_phases_troll_while_an_enemy_is_in_range() {
    let (mut s, [troll, _axe]) = TestServer::arena([
        Seat::rad(HeroId::TROLL_WARLORD)
            .level(7)
            .learn(Ab::BATTLE_TRANCE, 1),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .passive()
    .build();
    s.hero(troll).cast(Ab::BATTLE_TRANCE).until_cast();
    s.advance(166.ms());
    s.observe(troll).phased.assert_true();
}

/// Catalog case DotaOSS already matches: it passes in DotaOSS and in live Dota 7.42a (build 6997).
///
/// [Track 2 / Run #1 C0067 (240 hits)] Harpoon forced pull falsely stuns the caster (`PushKind::Carry`), blocking subsequent spell casts.
///
/// - Dota `7.42a`: during Harpoon's forced pull (`0.25s` after use), the caster is NOT stunned
///   (`stunned == false`) and can immediately cast spells (`Storm Bolt`).
/// - `DotaOSS`: `item_runtime/movement.rs:334` applies a `PushKind::Carry` motion that sets `STUNNED`
///   on the Harpoon user (and target), causing `sven.stunned == true` and rejecting spell casts with `[Disabled]`.
/// - Root cause: `crates/dotaoss_server/src/game/systems/item_runtime/movement.rs:334`.
#[test]
fn harpoon_pull_does_not_drop_subsequent_spell_cast() {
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

    s.advance(0.2.s());
    s.hero(sven).use_item_on(item("item_harpoon"), axe);
    s.advance(0.25.s());

    // Dota 7.42a: Sven is NOT stunned during Harpoon pull (and can cast Storm Bolt freely).
    // DotaOSS sets STUNNED via PushKind::Carry, rejecting subsequent spell casts with [Disabled].
    s.observe(sven).stunned.assert_false();
    s.observe(axe).stunned.assert_false();
}

/// Catalog case DotaOSS already matches: it passes in DotaOSS and in live Dota 7.42a (build 6997).
///
/// [Track 1 / Undocumented Hunter #16] Largo Catchy Lick over-pulls target onto caster tile.
///
/// - Dota `7.42a`: Catchy Lick Lv4 stops victim ~75-93u in front of Largo (not on top of Largo).
/// - `DotaOSS`: pulls victim all the way onto Largo at `ARENA_WEST` (`(8000, 5000)`, 93u from `arena_east(93)`).
/// - Root cause: `crates/dotaoss_server/src/game/systems/largo.rs:507-533`.
#[test]
fn largo_catchy_lick_overpulls_onto_caster() {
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

    s.advance(0.2.s());
    s.hero(largo).cast_on(ab("largo_catchy_lick"), axe);
    s.advance(0.9.s());

    // Rank four pulls up to 325 of 350. Clearance may move the landing by
    // a grid cell (64), but it must stay in front of Largo outside his hull.
    let landing = s.observe(axe).pos;
    landing.assert_outside(ARENA_WEST, Fixed::from_int(24));
    landing.assert_within(
        arena_east(25),
        dotaoss_testkit::Interval::data(
            "adjacent clear GridNav cell",
            Fixed::ZERO..=Fixed::from_int(64),
        ),
    );
}

/// Catalog case DotaOSS already matches: it passes in DotaOSS and in live Dota 7.42a (build 6997).
///
/// [Track 1 / Undocumented Hunter #14] Slardar puddle must not trigger Wandering Waters stream speed.
///
/// - Dota `7.42a`: enemy Sven in Slardar's puddle on dry land gets 325 * 0.65 = 211.25 MS.
/// - `DotaOSS`: `in_water` treats Slardar's `GroundWater` puddle as a river stream, granting +48 MS -> 242.45.
/// - Root cause: `crates/dotaoss_server/src/game/systems/stats.rs:1940-1950` + `terrain.rs:93-134`.
#[test]
fn slardar_water_puddle_triggers_wandering_waters_speed() {
    let (mut s, [sven, slardar]) = TestServer::arena([
        // On the arena's dry land, away from any river stream.
        Seat::rad(hero("npc_dota_hero_sven"))
            .at(arena_east(350))
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_slardar"))
            .at(arena_east(480))
            .level(18)
            .learn(ab("slardar_slithereen_crush"), 4)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(0.2.s());
    s.observe(sven).move_speed.assert_eq(Fixed::from_int(325));

    s.hero(slardar).cast(ab("slardar_slithereen_crush"));
    s.advance(0.9.s());

    s.observe(sven)
        .move_speed
        // Crush slows 35%, so 325 × 0.65 = 211.25.
        .assert_eq(Fixed::from_ratio(845, 4));
}

/// Catalog case DotaOSS already matches: it passes in DotaOSS and in live Dota 7.42a (build 6997).
///
/// Casting a `Behavior::DONT_RESUME_ATTACK` spell (Terrorblade Sunder) must not chase the target.
///
/// - Dota `7.42a`: After casting Sunder on an enemy, Terrorblade stays at his cast position
///   `(8000, 5000)`.
/// - `DotaOSS`: `Order::Cast` ignores `Behavior::DONT_RESUME_ATTACK`, causing Terrorblade to walk
///   toward Axe (~146 units east to `(8146, 5024)`).
/// - Root cause: `crates/dotaoss_server/src/game/match_world.rs:780-786` (compare `Order::Use` at `match_world.rs:705`).
/// - Bug class: Order state transition / Behavior::DONT_RESUME_ATTACK.
#[test]
fn cast_ignores_dont_resume_attack_behavior_flag() {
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

/// Catalog case DotaOSS already matches: it passes in DotaOSS and in live Dota 7.42a (build 6997).
///
/// Lotus-reflected Skywrath Mage Arcane Bolt must scale with the reflector's Intelligence, not Skywrath's.
///
/// - Dota `7.42a`: When low-INT Axe (~45 INT) reflects high-INT Skywrath Mage's (~95 INT) Arcane
///   Bolt via Lotus Orb, the reflected bolt uses Axe's INT (~97 net dmg after Shield of the Scion
///   -> Skywrath HP ~1224/1320).
/// - `DotaOSS`: `reflect_tracking_projectile` copies `TrackingPayload::SpellHit` verbatim with
///   Skywrath's precomputed `damage` from Skywrath's 95 INT (~145 net dmg -> HP ~1175/1320).
/// - Root cause: `crates/dotaoss_server/src/game/systems/tracking.rs:681-720`.
/// - Bug class: Reflected tracking projectile stat recomputation.
#[test]
fn tracking_lotus_reflection_reuses_original_caster_damage() {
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

/// Refutes the red case that Event Horizon slows an idle enemy facing Enigma: Dota 7.42a slows by
/// the level-one 6 % only an enemy facing away from him (325 -> 305.5); one facing him keeps 325,
/// as in DotaOSS. The red case asked for a facing the oracle did not keep (the hero faced away).
#[test]
fn event_horizon_leaves_an_idle_enemy_facing_enigma_at_full_speed() {
    let (mut s, [_, sven]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).at(arena_east(500)).passive(),
        Seat::dire(HeroId::SVEN)
            .at(arena_east(0))
            .facing(arena_east(1000))
            .passive(),
    ])
    .build();
    s.advance(500.ms());
    s.observe(sven).move_speed.assert_eq(fixed!(325));
}

/// The other half of the Event Horizon rule: an idle enemy facing away from Enigma is slowed by 6 %.
#[test]
fn event_horizon_slows_an_idle_enemy_facing_away_from_enigma() {
    let (mut s, [_, sven]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA).at(arena_east(0)).passive(),
        Seat::dire(HeroId::SVEN)
            .at(arena_east(500))
            .facing(arena_east(1000))
            .passive(),
    ])
    .build();
    s.advance(500.ms());
    s.observe(sven).move_speed.assert_eq(fixed!(305.5));
}
