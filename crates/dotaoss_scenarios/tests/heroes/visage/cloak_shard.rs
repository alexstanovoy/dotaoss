//! Visage E (`visage_gravekeepers_cloak`) & Aghanim's Shard Stone Form:
//! rank sweep (8/12/16/20% DR/layer -> 32/48/64/80%), recovery timers (7/6/5/4s + L25R -2s),
//! 40-damage pre-Cloak shedding threshold, 900u Familiar Cloak aura, Break
//! (Shadow Demon Scepter Demonic Purge), Shard Stone Form (requires Summon Familiars,
//! 125 mana, 65s CD, 0.55s delay, 6s invuln, 25% max HP heal, BKB, Gleipnir).

use super::{pudge_foe, sven_foe, vis_hero};
use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{DurationExt, Interval, Seat, SeatHandle, TestServer, arena_offset};

/// Ranks 1..4 4-layer DR (32/48/64/80% on R4 Bane Brain Sap 300 Pure -> 204/156/108/60),
/// shedding layers (60 -> 120 at 3 layers -> 180 at 2 layers), base R4 recovery (4s) vs
/// L25R TalentSlot::of::<7>() (-2s -> 2s), and 900u Familiar Cloak aura (20 of 100 inside vs 100 outside).
#[test]
fn gravekeepers_cloak_rank_sweep_recovery_and_familiar_aura() {
    let (mut s, [vis, bane]) = TestServer::arena([
        vis_hero()
            .level(25)
            .learn(Ab::SUMMON_FAMILIARS, 1)
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(Hero::BANE)
            .east(400)
            .level(10)
            .learn(Ab::BRAIN_SAP, 4)
            .passive()
            .held(),
    ])
    .build();

    s.hero(vis).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let fam_near = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar1", 0);
    let fam_far = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar1", 1);
    s.unit(fam_near).at(arena_east(-150)).hold();
    s.unit(fam_far).at(arena_east(1050)).hold();
    s.advance(100.ms());

    // Ranks 1..4 4-layer DR on Bane R4 Brain Sap (300 Pure -> 60..204 post-Cloak, >= 40 so sheds 1 layer):
    // R1 32% -> 204 (recovers in 7s); R2 48% -> 156 (6s); R3 64% -> 108 (5s); R4 80% -> 60 (4s).
    let ranks: [(i32, u64); 4] = [(204, 7400), (156, 6400), (108, 5400), (60, 0)];
    for (expected, wait_ms) in ranks {
        s.hero(vis).learn(Ab::GRAVEKEEPERS_CLOAK, 1);
        s.hero(bane).refresh_hero(true, true);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
        s.advance(100.ms());
        s.observe_damage_since(m, vis)
            .by(Ab::BRAIN_SAP)
            .assert_eq(expected);
        if wait_ms > 0 {
            s.advance(std::time::Duration::from_millis(wait_ms));
        }
    }

    // R4 Brain Sap just shed 1 layer -> now 3 layers (60% DR): 2nd Brain Sap deals 300 * 0.40 = 120!
    s.hero(bane).refresh_hero(true, true);
    let m_3l = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_3l, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(120);

    // Base R4 recovery is 4.0s: at 3.1s after 1st hit, still 2 layers (40% DR) -> 300 * 0.60 = 180.
    s.advance(2.9.s());
    s.hero(bane).refresh_hero(true, true);
    let m_2l = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_2l, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(180);

    // Wait 4.5s -> all lost layers recovered (4 layers = 80% DR -> 60 Pure).
    s.advance(4.5.s());
    s.hero(bane).refresh_hero(true, true);
    let m_full = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_full, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(60);

    // L25R TalentSlot::of::<7>(): -2s recovery time (4s -> 2s). Wait 4.5s for full layers, take L25R,
    // shed 1 layer (60), wait 2.3s -> recovered back to 4 layers (60)!
    s.advance(4.5.s());
    s.hero(vis).talent(TalentSlot::of::<7>());
    s.hero(bane).refresh_hero(true, true);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(2.3.s());
    s.hero(bane).refresh_hero(true, true);
    let m_l25 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_l25, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(60);

    // Familiar aura at 4 full layers (wait 2.3s): inside 900u 80% is off the blow; outside none.
    s.advance(2.3.s());
    let m_familiars = s.checkpoint();
    s.hero(bane).hit(fam_near, 100, DamageKind::Pure);
    s.hero(bane).hit(fam_far, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_familiars, fam_near).assert_eq(20);
    s.observe_damage_since(m_familiars, fam_far).assert_eq(100);
}

/// Live Dota 7029: Break (Shadow Demon Scepter Demonic Purge) does NOT remove damage reduction
/// of existing Gravekeeper's Cloak layers (4 layers still reduce R4 Brain Sap 300 Pure to 60).
/// dotaoss: `sync_gravekeepers_cloak` sets `layers = 0` while Broken -> R4 Brain Sap deals 300.
#[test]
fn gravekeepers_cloak_break_preserves_existing_layer_dr() {
    let (mut s, [vis, bane, sd]) = TestServer::arena([
        vis_hero()
            .level(18)
            .learn(Ab::GRAVEKEEPERS_CLOAK, 4)
            .item("item_heart"),
        Seat::dire(Hero::BANE)
            .east(400)
            .level(10)
            .learn(Ab::BRAIN_SAP, 4)
            .passive()
            .held(),
        Seat::dire(Hero::SHADOW_DEMON)
            .east(550)
            .level(18)
            .learn(Ab::DEMONIC_PURGE, 3)
            .scepter()
            .passive()
            .held(),
    ])
    .build();

    // Control: before Break, 4-layer Cloak reduces R4 Brain Sap 300 Pure to 60 in both engines.
    let m_pre = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_pre, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(60);

    // Wait 4.5s to recover back to 4 layers, apply Break, verify `broken == true`, then cast Brain Sap.
    s.advance(4.5.s());
    s.hero(sd).cast_on(Ab::DEMONIC_PURGE, vis).until_cast();
    s.advance(150.ms());
    s.observe(vis).broken.assert_true();

    // Live Dota 7029: existing 4 layers still apply 80% DR -> 60 Pure (dotaoss: 300 Pure).
    s.hero(bane).refresh_hero(true, true);
    let m_brk = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_brk, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(60);
}

/// Live Dota 7029: Gravekeeper's Cloak `minimum_damage = 40` is checked BEFORE Cloak's own 80% DR
/// (R1 Bane Brain Sap 90 Pure -> 18 post-Cloak sheds a layer, so 2nd R1 Brain Sap deals 36).
/// dotaoss: `try_shed_cloak_layer` checks `blow.health_lost >= 40` AFTER Cloak DR -> 18 < 40 does
/// not shed a layer, so 2nd R1 Brain Sap still deals 18.
#[test]
fn gravekeepers_cloak_minimum_damage_checked_before_cloak_reduction() {
    let (mut s, [vis, bane, cm]) = TestServer::arena([
        vis_hero()
            .level(10)
            .learn(Ab::GRAVEKEEPERS_CLOAK, 4)
            .item("item_heart")
            .item("item_platemail"),
        Seat::dire(Hero::BANE)
            .east(400)
            .level(1)
            .learn(Ab::BRAIN_SAP, 1)
            .passive()
            .held(),
        Seat::dire(Hero::CRYSTAL_MAIDEN)
            .east(500)
            .level(1)
            .passive()
            .held(),
    ])
    .build();

    // Control: CM L1 attack (~45 raw vs Visage ~14 armor -> ~25 post-armor < 40) does NOT shed Cloak.
    // First Brain Sap (R1 = 90 Pure) after CM attack still takes 80% DR: 90 * 0.20 = 18 Pure.
    s.hero(cm).attack(vis).until_hit_on(vis);
    s.hero(cm).hold();
    let m_sap1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_sap1, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(18);

    // R1 Brain Sap (90 Pure >= 40 pre-Cloak, 18 < 40 post-Cloak) sheds 1 Cloak layer -> 3 layers
    // (60% DR) -> 2nd R1 Brain Sap deals 90 * 0.40 = 36 Pure (dotaoss: stays 18).
    s.hero(bane).refresh_hero(true, true);
    let m_sap2 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_sap2, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(36);
}

/// Aghanim's Shard activates Gravekeeper's Cloak as Stone Form:
/// 125 mana, 65s CD, 0.55s delay, 6s invulnerable + stunned stone form restoring 25% max HP,
/// stuns and damages non-BKB enemies (R3 140 Magical, 1.2s stun), and deals 60%-reduced
/// Magical damage through BKB without stunning.
#[test]
fn gravekeepers_cloak_shard_stone_form_heal_invuln_stun_and_bkb() {
    let (mut s, [vis, pudge]) = TestServer::arena([
        vis_hero()
            .level(18)
            .skills(&[(Ab::GRAVEKEEPERS_CLOAK, 4), (Ab::SUMMON_FAMILIARS, 3)])
            .shard(),
        pudge_foe(180)
            .level(1)
            .item("item_heart")
            .item("item_black_king_bar"),
    ])
    .build();

    // Set Visage HP to 50% (max_hp = 1580 -> 790 HP) to observe 25% max HP (~395) restoration.
    s.hero(vis).set_pools(50, 100);
    s.advance(100.ms());
    s.observe(vis)
        .hp
        .assert_in(Interval::data("Visage HP at 50% (~790)", 785..=805));

    // Cast Shard Gravekeeper's Cloak near non-BKB Pudge.
    let m_stun = s.checkpoint();
    s.hero(vis).cast(Ab::GRAVEKEEPERS_CLOAK).until_cast();
    s.observe(vis)
        .ability(Ab::GRAVEKEEPERS_CLOAK)
        .cooldown
        .assert_in(Interval::data("Shard Cloak 65s CD", 64.5.s()..=65.1.s()));

    // Before 0.55s delay (at 0.25s): Visage is NOT invulnerable yet, Pudge NOT stunned yet.
    s.advance(250.ms());
    s.observe(vis).invulnerable.assert_false();
    s.observe(pudge).stunned.assert_false();

    // After 0.55s delay (at 0.70s total): Visage is invulnerable & stunned; Pudge stunned & damaged.
    // R3 Stone Form: 140 raw Magical * 0.738 (Pudge L1 26.2% MR) = 103.3 (102..=105).
    s.advance(450.ms());
    s.observe(vis).invulnerable.assert_true();
    s.observe(vis).stunned.assert_true();
    s.observe(pudge).stunned.assert_true();
    s.observe_damage_since(m_stun, pudge)
        .assert_in(Interval::data(
            "Shard Stone Form R3 140 Magical on Pudge",
            102..=105,
        ));

    // R3 stun is 1.2s: Pudge still stunned at +0.8s, unstunned by +1.4s.
    s.advance(800.ms());
    s.observe(pudge).stunned.assert_true();
    s.advance(600.ms());
    s.observe(pudge).stunned.assert_false();
    s.observe(vis).invulnerable.assert_true();

    // Wait for 6s Stone Form to finish -> Visage leaves Stone Form and restored ~25% max HP (~395 + base regen ~40).
    s.advance(4.8.s());
    s.observe(vis).invulnerable.assert_false();
    s.observe(vis).stunned.assert_false();
    s.observe(vis).hp.assert_in(Interval::data(
        "Visage HP after 6s Shard Stone Form 25% heal (~1225)",
        1195..=1265,
    ));

    // BKB check: Shard Stone Form deals 60%-reduced Magical damage (~41) without stunning BKB Pudge.
    s.hero(vis).refresh_hero(true, true);
    s.hero(pudge)
        .refresh_hero(true, true)
        .use_item("item_black_king_bar")
        .until_cast();
    let m_bkb = s.checkpoint();
    s.hero(vis).cast(Ab::GRAVEKEEPERS_CLOAK).until_cast();
    s.advance(0.75.s());
    s.observe(vis).invulnerable.assert_true();
    s.observe(pudge).stunned.assert_false();
    s.observe_damage_since(m_bkb, pudge)
        .assert_in(Interval::data(
            "Shard Stone Form R3 140 * 0.4 * 0.738 = 41.3 vs BKB",
            40..=43,
        ));
}

/// Gleipnir AoE increase (+75 radius) widens Stone Form `stun_radius` (375 -> 450u).
#[test]
fn stone_form_gleipnir_widens_stun_radius() {
    let (mut s, [vis, sven]) = TestServer::arena([
        vis_hero()
            .level(18)
            .skills(&[(Ab::GRAVEKEEPERS_CLOAK, 4), (Ab::SUMMON_FAMILIARS, 3)])
            .shard(),
        sven_foe(420).level(1).item("item_heart"),
    ])
    .build();

    // Control without Gleipnir: Sven at 420u (> 375u) is NOT hit by Stone Form.
    let m_no = s.checkpoint();
    s.hero(vis).cast(Ab::GRAVEKEEPERS_CLOAK).until_cast();
    s.advance(0.8.s());
    s.observe(sven).stunned.assert_false();
    s.observe_damage_since(m_no, sven).assert_eq(0);

    // Wait for Stone Form to end, equip Gleipnir (+75 AoE -> 450u), recast -> hits Sven at 420u!
    s.advance(6.2.s());
    s.hero(vis).item("item_gungir").refresh_hero(true, true);
    let m_gl = s.checkpoint();
    s.hero(vis).cast(Ab::GRAVEKEEPERS_CLOAK).until_cast();
    s.advance(0.8.s());
    s.observe(sven).stunned.assert_true();
    s.observe_damage_since(m_gl, sven).assert_in(Interval::data(
        "Gleipnir-widened R3 Stone Form dmg on Sven",
        102..=105,
    ));
}

/// Shard Gravekeeper's Cloak active Stone Form requires Summon Familiars to be learned
/// (verified on live Dota 7029: casting before learning Summon Familiars does nothing;
/// once Summon Familiars R1 is learned, Shard Cloak casts Stone Form normally).
#[test]
fn gravekeepers_cloak_shard_stone_form_requires_summon_familiars() {
    let (mut s, [vis, pudge]) = TestServer::arena([
        vis_hero().level(6).learn(Ab::GRAVEKEEPERS_CLOAK, 1).shard(),
        pudge_foe(180).level(1),
    ])
    .build();

    // Negative: without Summon Familiars learned, Shard Cloak cast does not enter Stone Form.
    s.hero(vis).cast(Ab::GRAVEKEEPERS_CLOAK);
    s.advance(0.8.s());
    s.observe(vis).invulnerable.assert_false();
    s.observe(pudge).stunned.assert_false();

    // Positive: learning Summon Familiars R1 enables Shard Cloak Stone Form (60 Magical, 0.8s stun).
    s.hero(vis)
        .learn(Ab::SUMMON_FAMILIARS, 1)
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(vis).cast(Ab::GRAVEKEEPERS_CLOAK).until_cast();
    s.advance(0.75.s());
    s.observe(vis).invulnerable.assert_true();
    s.observe(pudge).stunned.assert_true();
    s.observe_damage_since(m, pudge).assert_in(Interval::data(
        "Shard Stone Form R1 60 * 0.738 = 44.3 on Pudge",
        43..=46,
    ));
}

/// Visage Shard Stone Form on Gravekeeper's Cloak must not activate when Summon Familiars is unlearned.
///
/// Casting Shard Gravekeeper's Cloak without Summon Familiars learned does not turn Visage
/// into Stone Form in Dota 7.42a build 6997.
#[test]
fn dotaoss_bug_visage_shard_stone_form_works_without_familiars_learned() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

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

#[test]
fn gravekeepers_cloak_does_not_reduce_damage_below_minimum_threshold() {
    // Gravekeeper's Cloak minimum_damage = 40: damage below 40 is neither reduced by Cloak nor
    // sheds a layer on live Dota 7029.
    let (mut s, [vis, bane]) = TestServer::arena([
        vis_hero()
            .level(10)
            .learn(Ab::GRAVEKEEPERS_CLOAK, 4)
            .item(Item::HEART),
        Seat::dire(Hero::BANE)
            .east(400)
            .level(1)
            .learn(Ab::BRAIN_SAP, 1)
            .passive()
            .held(),
    ])
    .build();

    // Probe: 25 Pure (< 40 threshold) takes full 25 damage on live 7029 (not 80%-reduced to 5!).
    let m_small = s.checkpoint();
    s.hero(bane).hit(vis, 25, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_small, vis).total().assert_eq(25);

    // Positive control: 90 Pure Brain Sap (>= 40) IS reduced by 80% Cloak DR to 18 Pure in both engines.
    let m_sap = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_sap, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(18);
}

#[test]
fn gravekeepers_cloak_does_not_shed_layers_from_neutral_creeps() {
    // Only player-controlled / Roshan damage >= 40 sheds Gravekeeper's Cloak layers on live 7029;
    // a neutral Ancient Frog dealing 60 damage does NOT strip any layer.
    let (mut s, [vis, bane]) = TestServer::arena([
        vis_hero()
            .level(10)
            .learn(Ab::GRAVEKEEPERS_CLOAK, 4)
            .item(Item::HEART),
        Seat::dire(Hero::BANE)
            .east(400)
            .level(1)
            .learn(Ab::BRAIN_SAP, 1)
            .passive()
            .held(),
    ])
    .build();

    let frog = s.spawn_demo_neutral_at(
        vis,
        dotaoss_core::NeutralKind::AncientFrog,
        dotaoss_testkit::arena_offset(0, 120),
    );
    s.unit(frog).hold();
    s.advance(100.ms());

    // Probe: wild neutral Ancient Frog deals 60 Pure (>= 40) -> does NOT shed a Cloak layer, so
    // Bane's 90 Pure Brain Sap right afterward is still reduced by 80% (all 4 layers) to 18 Pure!
    s.unit(frog).hit(vis, 60, DamageKind::Pure);
    s.advance(100.ms());
    let m_sap1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_sap1, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(18);

    // Positive control: Bane's 90 Pure Brain Sap DID shed a layer (4 -> 3 layers, 60% DR), so a
    // second Brain Sap deals 36 Pure in both engines.
    s.hero(bane).refresh_hero(true, true);
    let m_sap2 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_sap2, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(36);
}

#[test]
fn gravekeepers_cloak_familiar_aura_reduces_damage_below_40_too() {
    // Unlike Visage's own Gravekeeper's Cloak (which ignores <40 damage), live Dota 7029's
    // Familiar Cloak aura reduces ALL damage by 80%, including <40 R4 Sand Storm ticks (18 raw /
    // 11.7 post-35%-MR per 0.2s tick -> ~20..26 over 2.0s, vs ~117 unreduced) as well as >=40
    // R1 Burrowstrike (~10..11).
    let (mut s, [vis, sk]) = TestServer::arena([
        vis_hero()
            .level(12)
            .learn(Ab::GRAVEKEEPERS_CLOAK, 4)
            .learn(Ab::SUMMON_FAMILIARS, 1)
            .passive(),
        Seat::dire(Hero::SAND_KING)
            .east(220)
            .level(7)
            .skills(&[(Ab::BURROWSTRIKE, 1), (Ab::SAND_STORM, 4)])
            .item(Item::HEART)
            .passive()
            .held(),
    ])
    .build();

    s.hero(vis).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let fam = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar1", 0);
    s.unit(fam).at(arena_east(120)).hold();
    s.advance(400.ms());

    // Control: R1 Burrowstrike (80 raw -> 52 post-35%-MR >= 40) is reduced by 80% Cloak aura (~10..11).
    let m_big = s.checkpoint();
    s.hero(sk)
        .cast_on(Ab::BURROWSTRIKE, arena_east(120))
        .until_cast();
    s.advance(800.ms());
    s.observe_damage_since(m_big, fam)
        .by(Ab::BURROWSTRIKE)
        .assert_in(Interval::data(
            "Familiar under Cloak aura reduces >=40 R1 Burrowstrike by 80% (~10..11)",
            8..=13,
        ));

    // Probe: R4 Sand Storm ticks (18 raw / 11.7 post-MR < 40) are ALSO reduced by 80% (~20..28 over 2.0s)!
    // Use `.total()` since `dotaoss` strips inflictor on victim events while Sand King is invisible.
    s.advance(6.5.s());
    let m_small = s.checkpoint();
    s.hero(sk).cast(Ab::SAND_STORM).until_cast();
    s.advance(2.0.s());
    s.observe_damage_since(m_small, fam)
        .total()
        .assert_in(Interval::data(
            "Familiar under Cloak aura reduces <40 R4 Sand Storm ticks by 80% (~27 live / 30 dotaoss over 2.0s)",
            20..=32,
        ));
}

#[test]
fn gravekeepers_cloak_checks_minimum_damage_after_barriers() {
    // Gravekeeper's Cloak checks `minimum_damage = 40` against post-barrier remaining damage:
    // on L7 Visage with R4 Cloak (80% DR) and Glimmer Cape (375 magic barrier, ~43.76% MR),
    // 712 Magical (~400.4 post-MR, ~25.4 past barrier < 40) deals 26 unreduced without shedding
    // a layer, while 2850 Magical (~1602.8 post-MR, ~1227.8 past barrier >= 40) is reduced by
    // 80% to 246 and sheds one layer.
    let (mut s, [vis, bane]) = TestServer::arena([
        vis_hero()
            .level(7)
            .learn(Ab::GRAVEKEEPERS_CLOAK, 4)
            .item(Item::HEART)
            .item(Item::GLIMMER_CAPE),
        Seat::dire(Hero::BANE)
            .east(400)
            .level(1)
            .learn(Ab::BRAIN_SAP, 1)
            .passive()
            .held(),
    ])
    .build();

    // Case 1: ~25.4 remaining past the 375 barrier (< 40) is NOT reduced and does NOT shed a layer.
    s.hero(vis)
        .use_item_on(Item::GLIMMER_CAPE, vis)
        .until_cast();
    let m_small = s.checkpoint();
    s.hero(bane).hit(vis, 712, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_small, vis).total().assert_eq(26);
    // All 4 Cloak layers remain intact -> R1 Brain Sap (90 Pure) still takes 80% DR (18).
    let m_sap1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_sap1, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(18);

    // Case 2: ~1227.8 remaining past a fresh 375 barrier (>= 40) IS reduced by 80% and sheds a layer.
    s.advance(4.5.s());
    s.hero(vis).refresh_hero(true, true);
    s.hero(bane).refresh_hero(true, true);
    s.hero(vis)
        .use_item_on(Item::GLIMMER_CAPE, vis)
        .until_cast();
    let m_big = s.checkpoint();
    s.hero(bane).hit(vis, 2850, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_big, vis).total().assert_eq(246);
    // 1 layer was shed (3 layers = 60% DR) -> R1 Brain Sap (90 Pure) deals 36.
    let m_sap2 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_sap2, vis)
        .by(Ab::BRAIN_SAP)
        .assert_eq(36);
}

/// Visage in his whole cloak beside an enemy Axe.
fn cloaked_visage(foe_item: &str) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, seats) = TestServer::arena([
        Seat::rad(HeroId::VISAGE)
            .level(20)
            .learn(Ab::GRAVEKEEPERS_CLOAK, 4)
            .items([ItemId::HEART; 2])
            .passive(),
        Seat::dire(HeroId::AXE)
            .level(20)
            .item(ItemId::HEART)
            .item(foe_item)
            .east(300)
            .passive(),
    ])
    .build();
    s.advance(500.ms());
    (s, seats)
}

#[test]
#[ignore = "pv3 RED: Gravekeeper's Cloak softens the blows of lane creeps"]
fn gravekeepers_cloak_leaves_the_damage_of_a_lane_creep_whole() {
    let (mut s, [visage, _axe]) = cloaked_visage("item_branches");
    let creep = s.spawn_demo_melee_creep(visage, Team::Dire, arena_offset(300, 300));
    let mark = s.checkpoint();
    s.unit(creep).hit(visage, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(mark, visage).total().assert_eq(100);
}

#[test]
#[ignore = "pv3 RED: Gravekeeper's Cloak softens what Visage does to himself"]
fn gravekeepers_cloak_leaves_self_inflicted_damage_whole() {
    let (mut s, [visage, _axe]) = cloaked_visage("item_branches");
    let mark = s.checkpoint();
    s.hero(visage).hit(visage, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(mark, visage).total().assert_eq(100);
}

#[test]
#[ignore = "pv3 RED: Gravekeeper's Cloak keeps its layer when the damage is returned"]
fn gravekeepers_cloak_loses_a_layer_to_blade_mail() {
    let (mut s, [visage, axe]) = cloaked_visage("item_blade_mail");
    let layers = |s: &TestServer| {
        s.view(visage)
            .effects
            .iter()
            .find(|held| held.id == Ef::GRAVEKEEPERS_CLOAK)
            .and_then(|held| held.stacks)
    };
    assert_eq!(layers(&s), Some(4));
    s.hero(axe).use_item("item_blade_mail").until_cast();
    let mark = s.checkpoint();
    s.hero(visage).hit(axe, 400, DamageKind::Physical);
    s.advance(100.ms());
    // A whole cloak lets a fifth through, so this much came back with 40 or more before it.
    s.observe_damage_since(mark, visage)
        .by_item("item_blade_mail")
        .assert_ge(8);
    assert_eq!(layers(&s), Some(3));
}

/// Any player's damage but his own tears the cloak, whichever side it comes from.
#[test]
#[ignore = "pv3 RED: an ally's damage takes no layer off Gravekeeper's Cloak (live one)"]
fn gravekeepers_cloak_loses_a_layer_to_an_allys_damage() {
    let (mut s, [visage, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::VISAGE)
            .level(20)
            .learn(Ab::GRAVEKEEPERS_CLOAK, 4)
            .items([ItemId::HEART; 2]),
        Seat::rad(HeroId::SVEN).offset(300, 0),
        Seat::dire(HeroId::AXE).offset(2500, 0),
    ])
    .passive()
    .build();
    s.advance(500.ms());
    let layers = |s: &TestServer| {
        s.view(visage)
            .effects
            .iter()
            .find(|held| held.id == Ef::GRAVEKEEPERS_CLOAK)
            .and_then(|held| held.stacks)
    };
    assert_eq!(layers(&s), Some(4));
    let mark = s.checkpoint();
    s.hero(ally).hit(visage, 100, DamageKind::Pure);
    s.advance(100.ms());
    // Control: a whole cloak lets a fifth of it through.
    s.observe_damage_since(mark, visage).total().assert_eq(20);
    assert_eq!(layers(&s), Some(3));
}
