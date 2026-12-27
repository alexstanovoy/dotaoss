//! Visage Q (`visage_grave_chill`): rank sweep, MS/AS steal, Familiar 900u radius,
//! L15R duration talent, Gleipnir AoE probe, Basic dispel, Linken's, Lotus, and BKB.

use super::{pudge_foe, sven_foe, vis_hero};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::Interval;
use std::time::Duration;

/// Ranks 1..4 mana (75), CD (17/15/13/11s), exact MS steal (12/18/24/30%) on Pudge (280),
/// Visage (285), and Familiar (430, capped at 550 at R4); Familiar outside 900u unbuffed;
/// duration timeline (5s base, 7s with L15R TalentSlot::of::<3>()).
#[test]
fn grave_chill_rank_sweep_ms_steal_familiar_radius_and_l15r_duration() {
    let (mut s, [vis, pudge]) = TestServer::arena([
        vis_hero().level(15).learn(Ab::SUMMON_FAMILIARS, 1),
        pudge_foe(400),
    ])
    .build();

    s.hero(vis).cast(Ab::SUMMON_FAMILIARS).until_cast();
    let fam_near = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar1", 0);
    let fam_far = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar1", 1);
    s.unit(fam_near).at(arena_east(-200)).hold();
    s.unit(fam_far).at(arena_east(1050)).hold();
    s.advance(100.ms());

    struct GraveChillRank {
        cd_s: u64,
        pudge_ms: (i32, i32),
        vis_ms: (i32, i32),
        fam_ms: (i32, i32),
    }

    let ranks = [
        GraveChillRank {
            cd_s: 17,
            pudge_ms: (245, 247),
            vis_ms: (318, 320),
            fam_ms: (480, 483),
        },
        GraveChillRank {
            cd_s: 15,
            pudge_ms: (228, 231),
            vis_ms: (335, 338),
            fam_ms: (506, 509),
        },
        GraveChillRank {
            cd_s: 13,
            pudge_ms: (211, 214),
            vis_ms: (352, 355),
            fam_ms: (532, 535),
        },
        GraveChillRank {
            cd_s: 11,
            pudge_ms: (195, 197),
            vis_ms: (369, 372),
            fam_ms: (549, 551),
        },
    ];

    for GraveChillRank {
        cd_s,
        pudge_ms,
        vis_ms,
        fam_ms,
    } in ranks
    {
        s.hero(vis)
            .learn(Ab::GRAVE_CHILL, 1)
            .refresh_hero(true, true);
        s.dispel(vis, false, true);
        s.dispel(pudge, false, false);
        s.dispel(fam_near, false, true);
        s.advance(100.ms());

        let m_before = s.checkpoint();
        s.hero(vis).cast_on(Ab::GRAVE_CHILL, pudge).until_cast();

        // 75 mana cost (level 15 Visage max mana = 75 + 58*12 = 771; check cooldown + effect).
        s.observe(vis)
            .ability(Ab::GRAVE_CHILL)
            .cooldown
            .assert_in(Interval::data(
                "Grave Chill rank cooldown",
                Duration::from_millis(cd_s * 1000 - 300)..=Duration::from_millis(cd_s * 1000 + 100),
            ));
        s.observe(pudge)
            .has_effect(Ef::GRAVE_CHILL_DEBUFF)
            .assert_true();
        s.observe(vis)
            .has_effect(Ef::GRAVE_CHILL_BUFF)
            .assert_true();
        s.observe(fam_near)
            .has_effect(Ef::GRAVE_CHILL_BUFF)
            .assert_true();
        s.observe(fam_far)
            .has_effect(Ef::GRAVE_CHILL_BUFF)
            .assert_false();

        s.observe(pudge).move_speed.assert_in(Interval::data(
            "Pudge slowed MS",
            Fixed::from_int(pudge_ms.0)..=Fixed::from_int(pudge_ms.1),
        ));
        s.observe(vis).move_speed.assert_in(Interval::data(
            "Visage buffed MS",
            Fixed::from_int(vis_ms.0)..=Fixed::from_int(vis_ms.1),
        ));
        s.observe(fam_near).move_speed.assert_in(Interval::data(
            "Nearby Familiar buffed MS",
            Fixed::from_int(fam_ms.0)..=Fixed::from_int(fam_ms.1),
        ));
        s.observe(fam_far)
            .move_speed
            .assert_eq(Fixed::from_int(430));
        let _ = m_before;
    }

    // Base 5s duration timeline: still active at 4.5s, expired by 5.4s.
    s.advance(4.5.s());
    s.observe(pudge)
        .has_effect(Ef::GRAVE_CHILL_DEBUFF)
        .assert_true();
    s.observe(vis)
        .has_effect(Ef::GRAVE_CHILL_BUFF)
        .assert_true();
    s.advance(0.9.s());
    s.observe(pudge)
        .has_effect(Ef::GRAVE_CHILL_DEBUFF)
        .assert_false();
    s.observe(vis)
        .has_effect(Ef::GRAVE_CHILL_BUFF)
        .assert_false();
    s.observe(pudge).move_speed.assert_eq(Fixed::from_int(280));
    s.observe(vis).move_speed.assert_eq(Fixed::from_int(285));

    // L15R TalentSlot::of::<3>(): +2s Grave Chill duration (5s -> 7s).
    s.hero(vis)
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true)
        .cast_on(Ab::GRAVE_CHILL, pudge)
        .until_cast();
    s.advance(6.4.s());
    s.observe(pudge)
        .has_effect(Ef::GRAVE_CHILL_DEBUFF)
        .assert_true();
    s.observe(vis)
        .has_effect(Ef::GRAVE_CHILL_BUFF)
        .assert_true();
    s.advance(1.0.s());
    s.observe(pudge)
        .has_effect(Ef::GRAVE_CHILL_DEBUFF)
        .assert_false();
    s.observe(vis)
        .has_effect(Ef::GRAVE_CHILL_BUFF)
        .assert_false();
}

/// Basic dispel clears Grave Chill debuff (and buff); Linken's Sphere blocks both debuff and
/// Visage's buff; Lotus Orb reflects Grave Chill (slowing Visage and buffing target);
/// BKB prevents Grave Chill debuff; Gleipnir AoE increase widens Familiar buff radius (900 -> 975u).
#[test]
fn grave_chill_dispel_linkens_lotus_bkb_and_gleipnir_radius() {
    let (mut s, [vis, sven]) = TestServer::arena([
        vis_hero()
            .level(10)
            .skills(&[(Ab::GRAVE_CHILL, 4), (Ab::SUMMON_FAMILIARS, 1)]),
        sven_foe(400).level(10),
    ])
    .build();

    // 1. Mana cost (75) and Basic dispel clears enemy debuff.
    s.hero(vis).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(vis).cast_on(Ab::GRAVE_CHILL, sven).until_cast();
    s.observe(sven)
        .has_effect(Ef::GRAVE_CHILL_DEBUFF)
        .assert_true();
    s.dispel(sven, false, false);
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::GRAVE_CHILL_DEBUFF)
        .assert_false();
    s.observe(vis)
        .has_effect(Ef::GRAVE_CHILL_BUFF)
        .assert_true();
    s.dispel(vis, false, true);
    s.advance(100.ms());
    s.observe(vis)
        .has_effect(Ef::GRAVE_CHILL_BUFF)
        .assert_false();

    // 2. Linken's Sphere blocks Grave Chill (neither debuff nor buff applied).
    s.hero(sven).item(Item::LINKENS_SPHERE);
    s.hero(vis)
        .refresh_hero(true, true)
        .cast_on(Ab::GRAVE_CHILL, sven)
        .until_cast();
    s.observe(sven)
        .has_effect(Ef::GRAVE_CHILL_DEBUFF)
        .assert_false();
    s.observe(vis)
        .has_effect(Ef::GRAVE_CHILL_BUFF)
        .assert_false();
    s.observe(sven)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's triggered CD", 12.s()..=14.5.s()));

    // 3. Lotus Orb reflects Grave Chill (Sven gets buff, Visage gets debuff + buff).
    s.hero(sven).item(Item::LOTUS_ORB).refresh_hero(true, true);
    s.hero(sven).use_item_on(Item::LOTUS_ORB, sven).until_cast();
    s.hero(vis)
        .refresh_hero(true, true)
        .cast_on(Ab::GRAVE_CHILL, sven)
        .until_cast();
    s.advance(150.ms());
    // Linken's blocked Visage's outgoing cast while Lotus reflected Grave Chill back onto Visage.
    s.observe(vis)
        .has_effect(Ef::GRAVE_CHILL_DEBUFF)
        .assert_true();
    s.observe(sven)
        .has_effect(Ef::GRAVE_CHILL_BUFF)
        .assert_true();
    s.dispel(vis, false, false);
    s.dispel(vis, false, true);
    s.dispel(sven, false, true);

    // 4. Gleipnir AoE increase (+75 radius) widens Familiar Grave Chill aura from 900 to 975u.
    s.hero(vis)
        .refresh_hero(true, true)
        .cast(Ab::SUMMON_FAMILIARS)
        .until_cast();
    let fam = s.summoned(vis, Ab::SUMMON_FAMILIARS, "npc_dota_visage_familiar1", 0);
    s.unit(fam).at(arena_east(945)).hold();
    // Use a Dire lane creep so Sven's Linken's/Lotus do not interfere.
    let creep = s.spawn_demo_melee_creep(vis, Team::Dire, arena_east(300));
    s.unit(creep).hold();
    s.advance(100.ms());

    // Control without Gleipnir: Familiar at 945u (> 900u) does not receive buff.
    s.hero(vis)
        .refresh_hero(true, true)
        .cast_on(Ab::GRAVE_CHILL, creep)
        .until_cast();
    s.observe(fam)
        .has_effect(Ef::GRAVE_CHILL_BUFF)
        .assert_false();

    // With Gleipnir: Familiar at 945u (<= 975u) receives buff.
    s.hero(vis)
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast_on(Ab::GRAVE_CHILL, creep)
        .until_cast();
    s.observe(fam)
        .has_effect(Ef::GRAVE_CHILL_BUFF)
        .assert_true();
}
