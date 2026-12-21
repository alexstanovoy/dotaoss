//! Visage E (`visage_gravekeepers_cloak`) & Aghanim's Shard Stone Form:
//! rank sweep (8/12/16/20% DR/layer -> 32/48/64/80%), recovery timers (7/6/5/4s + L25R -2s),
//! 40-damage pre-Cloak shedding threshold (pv3 RED), 900u Familiar Cloak aura, Break
//! (Shadow Demon Scepter Demonic Purge), Shard Stone Form (requires Summon Familiars,
//! 125 mana, 65s CD, 0.55s delay, 6s invuln, 25% max HP heal, BKB, Gleipnir).

use super::{pudge_foe, sven_foe, vis_hero};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;

/// Ranks 1..4 4-layer DR (32/48/64/80% on R4 Bane Brain Sap 300 Pure -> 204/156/108/60),
/// shedding layers (60 -> 120 at 3 layers -> 180 at 2 layers), base R4 recovery (4s) vs
/// L25R TalentSlot::of::<7>() (-2s -> 2s), and 900u Familiar Cloak aura (60 inside vs 300 outside).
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

    // Familiar aura at 4 full layers (wait 2.3s): inside 900u takes 60; outside 900u takes full 300.
    s.advance(2.3.s());
    s.hero(bane).at(arena_east(200)).refresh_hero(true, true);
    let m_fnear = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, fam_near).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_fnear, fam_near)
        .by(Ab::BRAIN_SAP)
        .assert_eq(60);

    s.hero(bane).at(arena_east(750)).refresh_hero(true, true);
    let m_ffar = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, fam_far).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_ffar, fam_far)
        .by(Ab::BRAIN_SAP)
        .assert_eq(300);
}

/// Live Dota 7029: Break (Shadow Demon Scepter Demonic Purge) does NOT remove damage reduction
/// of existing Gravekeeper's Cloak layers (4 layers still reduce R4 Brain Sap 300 Pure to 60).
/// dotaoss: `sync_gravekeepers_cloak` sets `layers = 0` while Broken -> R4 Brain Sap deals 300.
#[test]
#[ignore = "pv3 RED: Break zeroes existing Gravekeeper's Cloak layer DR instead of preserving it (60 vs 300)"]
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
#[ignore = "pv3 RED: Cloak minimum_damage=40 checked after Cloak DR instead of before (90 Pure fails to shed)"]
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

/// Break must disable Visage's Gravekeeper's Cloak damage reduction.
///
/// While Visage is Broken, Gravekeeper's Cloak provides 0% damage reduction in Dota 7.42a build 6997.
#[test]
fn dotaoss_bug_visage_gravekeepers_cloak_not_disabled_by_break() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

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
    // Laguna Blade lands after Lina turns, her 0.3 s cast point and the 0.25 s damage delay.
    s.hero(lina)
        .cast_on(ab("lina_laguna_blade"), visage)
        .until_hit_on(visage);

    let obs = s.observe(visage);
    obs.broken.assert_true();
    obs.hp.assert_le(1380);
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
