//! Visage W (`visage_soul_assumption`): rank sweep (stack_limit 3/4/5/6), L10R (-1s CD),
//! L15L (target_count=3), L20R (+30/charge), Kaya spell amp, BKB (no self-recharge),
//! pre-reduction vs post-reduction charge counting, damage source filtering
//! (hero/Familiar vs self/lane-creep/illusion), 6s stack expiration, Blink disjoint,
//! Linken's, and Lotus Orb.

use super::{pudge_foe, sven_foe, vis_hero};
use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
};

/// Ranks 1..4 stack limits (3 / 4 / 5 / 6), exact damage formula (20 + 70*charges),
/// 0-charge base 20 damage, L10R (-1s CD: 4s -> 3s), L20R (+30/charge -> 100/charge),
/// and Kaya +6% spell amp.
#[test]
fn soul_assumption_rank_sweep_stack_limits_talents_and_kaya() {
    let (mut s, [vis, sven]) = TestServer::arena([
        vis_hero().level(20).item("item_heart").item("item_heart"),
        sven_foe(500)
            .level(1)
            .item("item_heart")
            .item("item_dagon_5"),
    ])
    .build();

    // 0-charge baseline on Dire melee creep (0% MR): exact 20 Magical damage, 4s CD.
    s.hero(vis).learn(Ab::SOUL_ASSUMPTION, 1);
    let creep0 = s.spawn_demo_melee_creep(vis, Team::Dire, arena_east(400));
    s.unit(creep0).hold();
    s.advance(100.ms());

    let m0 = s.checkpoint();
    s.hero(vis)
        .cast_on(Ab::SOUL_ASSUMPTION, creep0)
        .until_damage_on(creep0);
    s.observe(vis)
        .ability(Ab::SOUL_ASSUMPTION)
        .cooldown
        .assert_in(Interval::data(
            "Soul Assumption base 4s CD",
            3.2.s()..=4.0.s(),
        ));
    s.observe_damage_since(m0, creep0)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(20);

    // Ranks 1..4 capped at 3/4/5/6 charges after 2x Dagon 5 from Sven on Visage (>1000 post-MR dmg):
    // Raw Magical = 20 + 70 * stack_limit = 230, 300, 370, 440.
    // On L1 Sven holding Dagon 5 (+26 INT -> 42 INT -> 4.2% MR, total factor = 0.75 * 0.958 = 0.7185):
    // 230*0.7185=165.3, 300*0.7185=215.6, 370*0.7185=265.8, 440*0.7185=316.1.
    let ranks: [(u8, i32, i32); 4] = [(1, 164, 167), (2, 214, 217), (3, 264, 267), (4, 315, 318)];
    for (idx, (_rank, lo, hi)) in ranks.into_iter().enumerate() {
        if idx > 0 {
            s.hero(vis).learn(Ab::SOUL_ASSUMPTION, 1);
        }
        s.hero(vis).refresh_hero(true, true);
        s.hero(sven).refresh_hero(true, true);
        s.advance(100.ms());

        s.hero(sven)
            .use_item_on("item_dagon_5", vis)
            .until_damage_on(vis);
        s.hero(sven)
            .refresh_hero(true, true)
            .use_item_on("item_dagon_5", vis)
            .until_damage_on(vis);

        let m = s.checkpoint();
        s.hero(vis)
            .cast_on(Ab::SOUL_ASSUMPTION, sven)
            .until_damage_on(sven);
        s.observe_damage_since(m, sven)
            .by(Ab::SOUL_ASSUMPTION)
            .assert_in(Interval::data(
                "Soul Assumption rank capped dmg on Sven",
                lo..=hi,
            ));
    }

    // L10R TalentSlot::of::<1>() (-1s CD: 4 -> 3s) + L20R TalentSlot::of::<5>() (+30/charge: 70 -> 100/charge):
    // 6 charges = 20 + 600 = 620 raw * 0.7185 = 445.5 (444..=447).
    s.hero(vis)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(sven).refresh_hero(true, true);
    s.hero(sven)
        .use_item_on("item_dagon_5", vis)
        .until_damage_on(vis);
    s.hero(sven)
        .refresh_hero(true, true)
        .use_item_on("item_dagon_5", vis)
        .until_damage_on(vis);

    let m_tal = s.checkpoint();
    s.hero(vis).cast_on(Ab::SOUL_ASSUMPTION, sven).until_cast();
    s.observe(vis)
        .ability(Ab::SOUL_ASSUMPTION)
        .cooldown
        .assert_in(Interval::data("L10R 3s CD", 2.7.s()..=3.1.s()));
    s.advance(0.8.s());
    s.observe_damage_since(m_tal, sven)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_in(Interval::data("R4 + L20R 6-charge dmg (445.5)", 444..=447));

    // Kaya (+6% spell amp in 7.42a): 620 * 1.06 * 0.7185 = 472.2 (470..=474).
    s.hero(vis).item("item_kaya").refresh_hero(true, true);
    s.hero(sven).refresh_hero(true, true);
    s.hero(sven)
        .use_item_on("item_dagon_5", vis)
        .until_damage_on(vis);
    s.hero(sven)
        .refresh_hero(true, true)
        .use_item_on("item_dagon_5", vis)
        .until_damage_on(vis);

    let m_kaya = s.checkpoint();
    s.hero(vis)
        .cast_on(Ab::SOUL_ASSUMPTION, sven)
        .until_damage_on(sven);
    s.observe_damage_since(m_kaya, sven)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_in(Interval::data(
            "R4 + L20R + Kaya 6-charge dmg (472.2)",
            470..=474,
        ));
}

/// L15L (`target_count = 3`) hits primary + 2 nearby enemies; BKB target takes 60%-reduced
/// Magical damage without recharging Soul Assumption; 6.0s stack_duration expiration.
/// Uses Bane R4 Brain Sap (300 Pure, zero reduction) so both engines get exact 3 charges.
#[test]
fn soul_assumption_l15l_multi_target_bkb_no_self_recharge_and_expiry() {
    let (mut s, [vis, pudge, bane]) = TestServer::arena([
        vis_hero()
            .level(20)
            .learn(Ab::SOUL_ASSUMPTION, 4)
            .talent(TalentSlot::of::<2>()) // L15L target_count = 3
            .talent(TalentSlot::of::<5>()) // L20R +30/charge -> 100/charge
            .item("item_heart"),
        pudge_foe(500)
            .level(1)
            .item("item_heart")
            .item("item_black_king_bar"),
        Seat::dire(Hero::BANE)
            .east(350)
            .level(10)
            .learn(Ab::BRAIN_SAP, 4)
            .item("item_heart")
            .passive()
            .held(),
    ])
    .build();

    let extra_creep = s.spawn_demo_melee_creep(vis, Team::Dire, arena_east(620));
    s.unit(extra_creep).hold();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());

    // 300 Pure Brain Sap -> exact 3 charges -> raw = 20 + 3*100 = 320.
    // L15L target_count = 3 hits primary Pudge + extra hero Bane + extra_creep!
    // L1 Pudge (26.2% MR -> 236.2); L10 Bane (~30.6% MR -> ~222); creep (0% MR -> 320).
    let m_multi = s.checkpoint();
    s.hero(vis).cast_on(Ab::SOUL_ASSUMPTION, pudge).until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m_multi, pudge)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_in(Interval::data(
            "Primary Pudge 3-charge + L20R dmg",
            234..=238,
        ));
    s.observe_damage_since(m_multi, bane)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_in(Interval::data(
            "Extra hero Bane 3-charge + L20R dmg",
            220..=225,
        ));
    s.observe_damage_since(m_multi, extra_creep)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(320);

    // BKB: hits BKB target for 60%-reduced Magical damage and does NOT recharge itself.
    // 300 Pure -> 3 charges -> 320 raw * 0.40 (BKB) * 0.738 = 94.5 (93..=97).
    // Immediate recast: 0 charges -> 20 * 0.40 * 0.738 = 5.9 (5..=8).
    s.hero(vis).refresh_hero(true, true);
    s.hero(pudge)
        .refresh_hero(true, true)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(bane)
        .at(arena_east(350))
        .refresh_hero(true, true)
        .cast_on(Ab::BRAIN_SAP, vis)
        .until_cast();
    s.hero(bane).at(arena_east(1200));
    s.advance(100.ms());

    let m_bkb1 = s.checkpoint();
    s.hero(vis)
        .cast_on(Ab::SOUL_ASSUMPTION, pudge)
        .until_damage_on(pudge);
    s.observe_damage_since(m_bkb1, pudge)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_in(Interval::data("Soul Assumption 3-charge vs BKB", 93..=97));

    let m_bkb2 = s.checkpoint();
    s.hero(vis)
        .refresh_hero(true, true)
        .cast_on(Ab::SOUL_ASSUMPTION, pudge)
        .until_damage_on(pudge);
    s.observe_damage_since(m_bkb2, pudge)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_in(Interval::data(
            "Soul Assumption did not self-recharge (0 charges vs BKB)",
            5..=8,
        ));

    // Stack duration expiration (6.0s): wait for BKB to expire, charge 300 Pure, wait 6.4s -> 0 charges.
    s.advance(6.5.s());
    s.hero(vis).refresh_hero(true, true);
    s.hero(pudge).refresh_hero(true, true);
    s.hero(bane)
        .at(arena_east(350))
        .refresh_hero(true, true)
        .cast_on(Ab::BRAIN_SAP, vis)
        .until_cast();
    s.hero(bane).at(arena_east(1200));
    s.advance(6.4.s());

    let m_exp = s.checkpoint();
    s.hero(vis)
        .cast_on(Ab::SOUL_ASSUMPTION, pudge)
        .until_damage_on(pudge);
    s.observe_damage_since(m_exp, pudge)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_in(Interval::data(
            "Expired stacks deal base 20 * 0.738 = 14.8",
            14..=16,
        ));
}

/// Live Dota 7029: Soul Assumption counts PRE-REDUCTION damage (Dagon 2 500 raw Magical -> ~369
/// post-MR on L1 Pudge grants 5 charges -> 20 + 5*70 = 370 raw on 0%-MR creep).
/// dotaoss: `record_soul_assumption_damage` stores `blow.health_lost` (post-MR ~369 -> 3 charges -> 230).
#[test]
fn soul_assumption_counts_pre_reduction_damage() {
    let (mut s, [vis, pudge]) = TestServer::arena([
        vis_hero()
            .level(7)
            .learn(Ab::SOUL_ASSUMPTION, 4)
            .item("item_dagon_2"),
        pudge_foe(500).level(1).item("item_heart"),
    ])
    .build();

    let creep = s.spawn_demo_melee_creep(vis, Team::Dire, arena_east(350));
    s.unit(creep).hold();
    s.advance(100.ms());

    // Control: 0-charge Soul Assumption deals exact 20 Magical on Dire melee creep in both engines.
    let m0 = s.checkpoint();
    s.hero(vis)
        .cast_on(Ab::SOUL_ASSUMPTION, creep)
        .until_damage_on(creep);
    s.observe_damage_since(m0, creep)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(20);

    // Dagon 2 deals 500 raw Magical (~369 post-MR on Pudge):
    // Live Dota 7029: 500 / 100 = 5 charges -> 20 + 5*70 = 370 on 0%-MR creep.
    // dotaoss: 369 / 100 = 3 charges -> 20 + 3*70 = 230 on creep.
    s.hero(vis)
        .refresh_hero(true, true)
        .use_item_on("item_dagon_2", pudge)
        .until_damage_on(pudge);
    let m5 = s.checkpoint();
    s.hero(vis)
        .cast_on(Ab::SOUL_ASSUMPTION, creep)
        .until_damage_on(creep);
    s.observe_damage_since(m5, creep)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(370);
}

/// Enemy Manta illusion taking AoE spell damage (Shiva's Guard) grants 0 Soul Assumption charges.
#[test]
fn soul_assumption_ignores_illusion_damage() {
    let (mut s, [vis, sven]) = TestServer::arena([
        vis_hero()
            .level(7)
            .learn(Ab::SOUL_ASSUMPTION, 4)
            .item("item_shivas_guard"),
        sven_foe(500).level(10).item(Item::MANTA),
    ])
    .build();

    let creep = s.spawn_demo_melee_creep(vis, Team::Dire, arena_east(300));
    s.unit(creep).hold();

    s.hero(sven).use_item(Item::MANTA).until_cast();
    s.advance(250.ms());
    let illu0 = s.illusion(sven, 0);
    let illu1 = s.illusion(sven, 1);
    // Move real Sven far away (> 1200u) so Shiva's Guard hits ONLY the illusions!
    s.hero(sven).at(arena_east(1400));
    s.unit(illu0).at(arena_east(180)).hold();
    s.unit(illu1).at(arena_east(-180)).hold();
    s.advance(100.ms());

    let m_shiva = s.checkpoint();
    s.hero(vis).use_item("item_shivas_guard").until_cast();
    s.advance(1.2.s());
    // Control: illusion actually took >= 200 damage from Shiva's Guard (200 * 300% * ~0.73 = ~438).
    s.observe_damage_since(m_shiva, illu0)
        .assert_in(Interval::data(
            "Illusion took heavy Shiva's Guard dmg",
            250..=700,
        ));

    // Soul Assumption on Dire creep still has 0 charges -> exact 20 Magical.
    let m_sa = s.checkpoint();
    s.hero(vis)
        .cast_on(Ab::SOUL_ASSUMPTION, creep)
        .until_damage_on(creep);
    s.observe_damage_since(m_sa, creep)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(20);
}

/// Damage source filtering (ignores self-damage and lane creep attacks; counts Familiar damage
/// within 1800u), Blink disjoint, Linken's block, and Lotus Orb reflection (0 charges on reflector).
#[test]
fn soul_assumption_sources_disjoint_linkens_and_lotus() {
    let (mut s, [vis, sven]) = TestServer::arena([
        vis_hero()
            .level(18)
            .skills(&[(Ab::SOUL_ASSUMPTION, 4), (Ab::SUMMON_FAMILIARS, 3)])
            .item("item_heart"),
        sven_foe(500).level(1).item("item_heart"),
    ])
    .build();

    let target_creep = s.spawn_demo_melee_creep(vis, Team::Dire, arena_east(350));
    s.unit(target_creep).hold();

    // 1. Self-damage and real lane creep attacks grant 0 charges -> exact 20 on creep.
    let attacker_creep = s.spawn_demo_melee_creep(vis, Team::Dire, arena_east(100));
    s.hero(sven).damage(150, Dk::Pure);
    s.unit(attacker_creep).attack(vis);
    s.advance(3.5.s());
    s.unit(attacker_creep).at(arena_east(-300)).hold();

    let m_zero = s.checkpoint();
    s.hero(vis)
        .cast_on(Ab::SOUL_ASSUMPTION, target_creep)
        .until_damage_on(target_creep);
    s.observe_damage_since(m_zero, target_creep)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(20);

    // 2. Familiar Stone Form (R3 = 140 raw Magical, ~103 post-MR on bare L1 Sven with 26.2% MR)
    // -> BOTH pre-reduction (140/100 == 1) and post-reduction (103/100 == 1) give exact 1 charge (90)!
    s.hero(vis).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let fam = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar3", 0);
    s.unit(fam).at(arena_east(420)).hold();
    s.unit(fam).cast(Ab::SUMMON_FAMILIARS_STONE_FORM);
    s.advance(750.ms());
    s.unit(fam).at(arena_east(-200)).hold();

    let far_creep = s.spawn_demo_melee_creep(vis, Team::Dire, arena_east(220));
    s.unit(far_creep).hold();
    s.advance(100.ms());

    let m_fam = s.checkpoint();
    s.hero(vis)
        .refresh_hero(true, true)
        .cast_on(Ab::SOUL_ASSUMPTION, far_creep)
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_fam, far_creep)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(90);

    // 3. Blink Dagger disjoints Soul Assumption in flight (wait for Familiar stun on Sven to expire).
    s.advance(1.0.s());
    s.hero(vis).at(ARENA_WEST);
    s.hero(sven)
        .at(arena_east(850))
        .item("item_dagon_2")
        .item(Item::BLINK_DAGGER)
        .refresh_hero(true, true);
    s.hero(sven)
        .use_item_on("item_dagon_2", vis)
        .until_damage_on(vis);

    let m_dis = s.checkpoint();
    s.hero(vis)
        .refresh_hero(true, true)
        .cast_on(Ab::SOUL_ASSUMPTION, sven)
        .until_cast();
    s.advance(200.ms());
    s.hero(sven)
        .use_item_on(Item::BLINK_DAGGER, arena_east(1400))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_dis, sven)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(0);

    // 4. Linken's Sphere blocks; Lotus Orb reflects a 0-charge cast back onto Visage (base 20 mitigated).
    // Wait for prior Soul Assumption stacks to expire (>6s) so both engines have 0 charges here.
    s.advance(6.2.s());
    s.hero(sven)
        .at(arena_east(400))
        .item(Item::LINKENS_SPHERE)
        .item(Item::LOTUS_ORB)
        .refresh_hero(true, true);
    s.hero(sven).use_item_on(Item::LOTUS_ORB, sven).until_cast();

    let m_ref = s.checkpoint();
    s.hero(vis)
        .refresh_hero(true, true)
        .cast_on(Ab::SOUL_ASSUMPTION, sven)
        .until_cast();
    s.advance(0.9.s());
    s.observe_damage_since(m_ref, sven)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(0);
    s.observe_damage_since(m_ref, vis)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_in(Interval::data(
            "Reflected 0-charge Soul Assumption on Visage (20 * ~0.67)",
            12..=15,
        ));
}

/// Live Dota 7029: Lotus Orb reflecting a charged Soul Assumption fires with Visage's
/// accumulated Soul charges (3 charges from 300 Pure Brain Sap -> 230 raw -> ~153 on L18 Visage).
/// dotaoss: `cast_soul_assumption` reads `soul_assumption_charges(reflector)` which is 0 -> ~13 dmg.
#[test]
fn soul_assumption_lotus_reflection_inherits_charges() {
    let (mut s, [vis, sven, bane]) = TestServer::arena([
        vis_hero()
            .level(18)
            .learn(Ab::SOUL_ASSUMPTION, 4)
            .item("item_heart"),
        sven_foe(400)
            .level(1)
            .item(Item::LINKENS_SPHERE)
            .item(Item::LOTUS_ORB),
        Seat::dire(Hero::BANE)
            .east(300)
            .level(10)
            .learn(Ab::BRAIN_SAP, 4)
            .passive()
            .held(),
    ])
    .build();

    // Charge exact 3 Soul Assumption charges via Bane R4 Brain Sap (300 Pure, zero MR confound).
    s.hero(bane).cast_on(Ab::BRAIN_SAP, vis).until_cast();
    s.advance(100.ms());
    s.hero(sven).use_item_on(Item::LOTUS_ORB, sven).until_cast();

    let m = s.checkpoint();
    s.hero(vis).cast_on(Ab::SOUL_ASSUMPTION, sven).until_cast();
    s.advance(0.9.s());

    // Control: Linken's Sphere blocks Visage's outgoing cast onto Sven in both engines.
    s.observe_damage_since(m, sven)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(0);
    // Live Dota 7029: reflected bolt inherits 3 charges -> 230 * 0.6673 (L18 Visage MR) = 153.5.
    // dotaoss: reflected bolt uses Sven's 0 charges -> 20 * 0.6673 = 13.
    s.observe_damage_since(m, vis)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(154); // ceil(230 * 0.6673) on L18 Visage
}

/// The bolt flies and Linken's Sphere meets it as it lands: live 7029 blocks it 0.5 s after a cast
/// from 550 units.
#[test]
fn linkens_sphere_blocks_soul_assumption_as_it_lands() {
    let (mut s, [vis, sven]) = TestServer::arena([
        vis_hero().level(18).learn(Ab::SOUL_ASSUMPTION, 4),
        sven_foe(550).item(Item::HEART).item(Item::HEART),
    ])
    .build();
    let mark = s.checkpoint();
    let hurt = |s: &TestServer| s.observe_damage_since(mark, sven).total();
    s.hero(vis).cast_on(Ab::SOUL_ASSUMPTION, sven).until_cast();
    s.advance(300.ms());
    hurt(&s).assert_eq(0);
    s.advance(400.ms());
    hurt(&s).assert_eq(15);

    s.hero(sven).item(Item::LINKENS_SPHERE);
    s.hero(vis)
        .refresh_hero(true, true)
        .cast_on(Ab::SOUL_ASSUMPTION, sven)
        .until_cast();
    s.advance(300.ms());
    s.observe(sven)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn soul_assumption_l15l_secondary_bolts_extend_with_aether_lens() {
    // L15L Soul Assumption (+2 targets) searches for secondary targets up to effective cast range:
    // base 1000u + 200u Aether Lens = 1200u on live Dota 7029.
    let (mut s, [vis, primary, near_e2, far_e2]) = TestServer::arena([
        vis_hero()
            .level(15)
            .learn(Ab::SOUL_ASSUMPTION, 4)
            .talent(TalentSlot::of::<2>()) // L15L +2 targets
            .item("item_aether_lens"),
        pudge_foe(500).item(Item::HEART),
        pudge_foe(900).item(Item::HEART),
        pudge_foe(1120).item(Item::HEART),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(vis)
        .cast_on(Ab::SOUL_ASSUMPTION, primary)
        .until_cast();
    s.advance(1.5.s());
    // Positive control: primary (500u) and near secondary (900u) both take 0-charge Soul Assumption (15 dmg).
    s.observe_damage_since(m, primary)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(15);
    s.observe_damage_since(m, near_e2)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(15);
    // Probe: far secondary at 1120u (> 1000 base, < 1200 with Aether Lens) ALSO takes 15 dmg!
    s.observe_damage_since(m, far_e2)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(15);
}

#[test]
fn soul_assumption_only_primary_bolt_is_blocked_by_linkens() {
    let (mut s, [vis, primary, secondary]) = TestServer::arena([
        vis_hero()
            .level(15)
            .learn(Ab::SOUL_ASSUMPTION, 4)
            .talent(TalentSlot::of::<2>()), // L15L +2 targets
        pudge_foe(500).item(Item::HEART).item(Item::LINKENS_SPHERE),
        pudge_foe(700).item(Item::HEART).item(Item::LINKENS_SPHERE),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(vis)
        .cast_on(Ab::SOUL_ASSUMPTION, primary)
        .until_cast();
    s.advance(1.5.s());

    // Primary bolt IS blocked by Linken's Sphere (0 damage, Linken's on cooldown).
    s.observe_damage_since(m, primary)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(0);
    s.observe(primary)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Primary Linken's Sphere consumed by Soul Assumption",
            5.s()..=15.s(),
        ));

    // Secondary L15L bolt is NOT blocked by Linken's Sphere (deals damage, Linken's untouched).
    s.observe_damage_since(m, secondary)
        .by(Ab::SOUL_ASSUMPTION)
        .assert_eq(15);
    s.observe(secondary)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
}

/// Two seats, and the Spirit Bear of an enemy Lone Druid put where the test wants it.
fn with_spirit_bear(seats: [Seat; 2], bear_at: i32) -> (TestServer, [SeatHandle; 3], UnitHandle) {
    let [first, second] = seats;
    let druid = Seat::dire(HeroId::LONE_DRUID)
        .level(7)
        .offset(900, 900)
        .passive();
    let (mut s, seats) = TestServer::arena([first, second, druid]).build();
    s.hero(seats[2]).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(seats[2], Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(bear_at)).hold();
    (s, seats, bear)
}

#[test]
#[ignore = "pv3 RED: Soul Assumption gathers nothing from damage dealt to a Spirit Bear"]
fn soul_assumption_gathers_damage_dealt_to_a_spirit_bear() {
    let (mut s, [visage, ally, _], bear) = with_spirit_bear(
        [
            Seat::rad(HeroId::VISAGE)
                .level(20)
                .learn(Ab::SOUL_ASSUMPTION, 4)
                .passive(),
            Seat::rad(HeroId::SVEN).offset(-300, 0).passive(),
        ],
        300,
    );
    s.hero(ally).hit(bear, 250, DamageKind::Pure);
    s.advance(300.ms());
    let charges = s
        .view(visage)
        .effects
        .iter()
        .find(|held| held.id == Ef::VISAGE_SOUL_ASSUMPTION)
        .and_then(|held| held.stacks);
    assert_eq!(charges, Some(2));
}
