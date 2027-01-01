//! Spirits (`wisp_spirits`, `wisp_spirits_in`, `wisp_spirits_out`):
//! ranks 1–4 hero & creep damage, mana/CD, L15R +40% damage, orbit radius persistence across
//! recast, per-creep touch CD, Spirit Bear hero detonation vs Manta illusion creep pass-through,
//! Scepter passive spawn + 50% CDR + active detonation + -25% slow + Scepter backpack probe,
//! and BKB interaction.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, ItemSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::io_passive_vs_pudge;

#[test]
fn spirits_ranks_1_to_4_damage_mana_cd_l15r_creep_touches_and_bkb() {
    // KV 7029 `wisp_spirits`:
    //   mana: 90/100/110/120, CD: 15s (Scepter -50% -> 7.5s), duration: 15s, 5 spirits
    //   hero_damage: 30/50/70/90 (+40% L15R `special_bonus_unique_wisp` -> 126)
    //   creep_damage: 12/18/24/30 (+40% L15R -> 42)
    //   default_radius: 425, min_range: 200, max_range: 650 (+75 Gleipnir -> 725)
    let (mut s, [io, pudge]) = io_passive_vs_pudge(15, &[(Ab::WISP_SPIRITS, 1)], 425);
    s.hero(pudge).item("item_black_king_bar");
    s.advance(100.ms());

    // R1: 90 mana (L15 INT 21 + 14*1.7 = 44.8 -> 44 -> max_mana 603 -> 513), 15s CD;
    // 5 spirits explode on Pudge at 425u (30 * 5 * 0.73 * ~1.085 = ~119)!
    s.observe(io).max_mana.assert_eq(603);
    let m1 = s.checkpoint();
    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.observe(io).has_effect(Ef::WISP_SPIRITS).assert_true();
    s.observe(io).mana.assert_in(Interval::data(
        "R1 Spirits mana 603 - 90 = 513 (+regen)",
        513..=518,
    ));
    s.observe(io)
        .ability(Ab::WISP_SPIRITS)
        .cooldown
        .assert_in(Interval::data("R1 Spirits 15s CD", 14.5.s()..=15.0.s()));
    s.advance(6.0.s());
    s.observe_damage_since(m1, pudge)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "R1 5 Spirits explode on Pudge (~119)",
            120..=120,
        ));

    // Bring Pudge back (at east(425)) & verify R2 (100 mana, 50 hero dmg), R3 (110 mana, 70 hero dmg),
    // R4 (120 mana, 90 hero dmg), and R4 + L15R (+40% -> 126 hero dmg)!
    for (mana_lo, mana_hi, dmg_lo, dmg_hi, label) in [
        (
            503,
            508,
            180,
            215,
            "R2 5 Spirits on Pudge (5 * 50 * 0.73 * 1.085 = ~198)",
        ),
        (
            493,
            498,
            255,
            295,
            "R3 5 Spirits on Pudge (5 * 70 * 0.73 * 1.085 = ~277)",
        ),
        (
            483,
            488,
            330,
            380,
            "R4 5 Spirits on Pudge (5 * 90 * 0.73 * 1.085 = ~356)",
        ),
    ] {
        s.hero(pudge).refresh_hero(true, true);
        s.hero(io)
            .learn(Ab::WISP_SPIRITS, 1)
            .refresh_hero(true, true);
        let mk = s.checkpoint();
        s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
        s.observe(io)
            .mana
            .assert_in(Interval::data("Spirits rank mana cost", mana_lo..=mana_hi));
        s.advance(6.0.s());
        s.observe_damage_since(mk, pudge)
            .by_ability(Ab::WISP_SPIRITS)
            .assert_in(Interval::data(label, dmg_lo..=dmg_hi));
    }

    // R4 + L15R (`special_bonus_unique_wisp`, +40% -> 126 hero dmg): 5 spirits -> ~499 dmg!
    s.hero(pudge).refresh_hero(true, true);
    s.hero(io)
        .talent("special_bonus_unique_wisp")
        .refresh_hero(true, true);
    let m4 = s.checkpoint();
    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.advance(6.0.s());
    s.observe_damage_since(m4, pudge)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "R4+L15R 5 Spirits on Pudge (5 * 126 * 0.73 * 1.085 = ~499)",
            470..=525,
        ));

    // BKB on Pudge: Spirits still explode on BKB'd hero for 40% Magical (~200 for 5 spirits)!
    s.hero(io).refresh_hero(true, true);
    s.hero(pudge).refresh_hero(true, true);
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.advance(6.0.s());
    s.observe_damage_since(m_bkb, pudge)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "R4+L15R 5 Spirits vs BKB Pudge (40% Magical ~200)",
            200..=200,
        ));
}

#[test]
fn spirits_creep_touch_cadence_matches_live_dota() {
    // Control: R1 5 Spirits hero explosion on Pudge at 425u deals 120 in both engines, proving
    // Spirits damage & Equilibrium amp match (14 per creep touch).
    // On two stationary melee creeps at `(425, -100)` & `(425, 100)`: live Dota 7029 deals 28 by
    // 2.5s and 112 / 126 by 6.0s (identical at oracle batch 1 and 15); dotaoss deals 56 / 154 / 168.
    // Suspects: `wisp.rs` spawns cast spirits every 6 ticks (0.2s) and re-arms a creep touch after
    // `SPIRIT_CREEP_TOUCH_COOLDOWN` = 15 ticks (0.5s).
    let (mut s, [io, pudge]) = io_passive_vs_pudge(15, &[(Ab::WISP_SPIRITS, 1)], 425);
    s.advance(100.ms());

    // Control: R1 5 Spirits hero explosion on Pudge (~120) matches in BOTH engines!
    let m_ctrl = s.checkpoint();
    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.advance(6.0.s());
    s.observe_damage_since(m_ctrl, pudge)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "control: R1 5 Spirits on Pudge (live 120)",
            120..=120,
        ));

    // Move Pudge out of range, spawn two creeps at `(425, -100)` and `(425, 100)`, recast R1 Spirits!
    s.hero(pudge).at(arena_east(1150)).hold();
    let c1 = s.spawn_demo_melee_creep(io, Team::Dire, offset(ARENA_WEST, 425, -100));
    let c2 = s.spawn_demo_melee_creep(io, Team::Dire, offset(ARENA_WEST, 425, 100));
    s.advance(100.ms());
    s.unit(c1).hold();
    s.unit(c2).hold();
    s.hero(io).refresh_hero(true, true);

    let mc = s.checkpoint();
    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(mc, c1)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "R1 Spirits creep 1 at t=2.5s (live 2 touches = 28)",
            28..=28,
        ));
    s.advance(3.5.s());
    s.observe_damage_since(mc, c1)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "R1 Spirits creep 1 at t=6.0s (live 8 touches = 112)",
            112..=112,
        ));
    s.observe_damage_since(mc, c2)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "R1 Spirits creep 2 at t=6.0s (live 9 touches = 126)",
            126..=126,
        ));
}

#[test]
fn spirits_retain_selected_orbit_radius_across_expiry_and_recast() {
    // 1. Bare recast defaults to 425u -> hits far enemy at 455u, misses near enemy at 200u?
    // 2. Toggle Spirits In to 200u, let 15s Spirits expire, recast -> starts at 200u (hits near at 200u, misses far at 550u)!
    let (mut s, [io, near, far]) = TestServer::arena([
        Seat::rad(HeroId::WISP).level(15).learn(Ab::WISP_SPIRITS, 4),
        Seat::dire(HeroId::AXE)
            .east(1050)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .at(offset(ARENA_WEST, 1050, 120))
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Pull spirits in to min_range (200u) and let them expire (16s):
    // Note: `wisp_spirits_in` is a TOGGLE (no mana/CD change), so do not call `.until_cast()`.
    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.advance(400.ms());
    s.hero(io).cast(Ab::WISP_SPIRITS_IN);
    s.advance(16.0.s());
    s.observe(io).has_effect(Ef::WISP_SPIRITS).assert_false();

    // Recast Spirits -> should start at saved 200u radius -> hits Axe at (0, 200), misses Sven at (550, 120)!
    s.hero(io).refresh_hero(true, true);
    s.hero(near).at(offset(ARENA_WEST, 0, 200)).hold();
    s.hero(far).at(offset(ARENA_WEST, 550, 120)).hold();
    let m_recast = s.checkpoint();
    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.advance(5.5.s());
    s.observe_damage_since(m_recast, near)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "Recast Spirits retain 200u orbit -> hit Axe at 200u",
            360..=360,
        ));
    s.observe_damage_since(m_recast, far)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_eq(0);
}

#[test]
fn spirits_scepter_passive_spawn_50pct_cdr_detonation_spirit_bear_vs_manta_illusion() {
    // KV 7029 Scepter Spirits:
    //   - Passive spawn 1/s up to 5 spirits, -50% CD (15s -> 7.5s), -25% slow (0.3s) on hero/CreepHero hit!
    //   - Active cast detonates all currently orbiting spirits!
    //   - Spirit Bear (CreepHero) triggers hero explosion + slow; Manta illusion takes creep pass-through (NO slow)!
    let (mut s, [io, ld]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(10)
            .learn(Ab::WISP_SPIRITS, 4)
            .scepter(),
        Seat::dire(HeroId::LONE_DRUID)
            .east(900)
            .level(2)
            .item(ItemId::MANTA),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Summon Spirit Bear & place Bear at 425u (passive Scepter spirits spawn & detonate with slow!):
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned_by_template(ld, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(425)).hold();
    let m_bear = s.checkpoint();
    s.advance(5.0.s());
    s.observe_damage_since(m_bear, bear)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "Scepter passive Spirits detonate on Spirit Bear over 5.0s (365 in both engines)",
            364..=366,
        ));

    // Active cast with Scepter: park Bear far away while 5 passive spirits build up (5.5s), then
    // bring Bear to east(650) (inside 425 + 360 explode_radius = 785u, outside 425 + 110 hero_hit = 535u!)
    // and cast active `WISP_SPIRITS` -> 7.5s CD (-50%) & immediate AoE detonation hits Bear!
    s.unit(bear).at(arena_east(1150)).hold();
    s.advance(5.5.s());
    s.unit(bear).at(arena_east(650)).hold();
    s.advance(50.ms());
    let m_det = s.checkpoint();
    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.observe(io)
        .ability(Ab::WISP_SPIRITS)
        .cooldown
        .assert_in(Interval::data(
            "Scepter Spirits 7.5s CD (-50%)",
            7.1.s()..=7.6.s(),
        ));
    s.advance(150.ms());
    s.observe_damage_since(m_det, bear)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "Active Scepter Spirits cast detonates nearby spirits on Bear (73 in both engines)",
            72..=74,
        ));

    // Move Bear away, spawn Manta illusion of LD at 425u -> takes creep damage WITHOUT hero slow!
    s.unit(bear).at(arena_east(1150)).hold();
    s.hero(ld).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(ld, 0);
    s.unit(ill).at(arena_east(425)).hold();
    let m_ill = s.checkpoint();
    s.advance(4.5.s());
    s.observe_damage_since(m_ill, ill)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "touches of 70 on the illusion in 4.5s, 6 live and 5 in dotaoss (`spirits_scepter_touch_an_illusion_six_times_after_going_off`)",
            350..=420,
        ));
    s.observe_unit(ill)
        .has_effect(Ef::WISP_SPIRITS_SLOW)
        .assert_false();
}

#[test]
fn spirits_scepter_backpack_probe() {
    // Probe live Dota 7029: when Io backpacks `item_ultimate_scepter` while passive Scepter spirits
    // are orbiting, do the passive spirits vanish (0 dmg to enemy moved to 425u) or keep orbiting?
    let (mut s, [io, pudge]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(10)
            .learn(Ab::WISP_SPIRITS, 4)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::PUDGE)
            .east(1200)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    // Let 4 passive spirits spawn over 4.5s, then backpack Scepter, then move Pudge to 425u!
    s.advance(4.5.s());
    s.hero(io)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.advance(200.ms());
    s.hero(pudge).at(arena_east(425)).hold();
    let m_bp = s.checkpoint();
    s.advance(3.5.s());
    s.observe_damage_since(m_bp, pudge)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_eq(0);
}

#[test]
fn spirits_scepter_first_creep_touch_lands_within_a_quarter_second() {
    // Scepter Io (R4 creep_damage 30) keeps 5 passive spirits orbiting at 425u; an enemy Manta
    // illusion takes creep-type touches (30 raw, 70 taken by the illusion) every 0.5s while a
    // spirit overlaps it.
    // Park the illusion on the orbit and read cumulative touches mid-cadence (0.25s offsets):
    //   live Dota 7029: 70, 140, 210, 280, 350, 420, 420 at t = 0.25 .. 3.25s;
    //   dotaoss:         0,  70, 140, 210, 280, 350, 420 (every touch lands one 0.5s step later).
    // Control: both engines total 6 touches (420) by t=3.25s.
    let (mut s, [_io, ld]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(10)
            .learn(Ab::WISP_SPIRITS, 4)
            .scepter(),
        Seat::dire(HeroId::LONE_DRUID)
            .east(1400)
            .level(2)
            .item(ItemId::MANTA),
    ])
    .passive()
    .build();
    s.advance(5.6.s());
    s.hero(ld).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(ld, 0);
    // A spirit may touch it while it is being parked.
    let m = s.checkpoint();
    s.unit(ill).at(arena_east(425)).hold();
    s.advance(250.ms());
    s.observe_damage_since(m, ill)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "first creep-type touch (70) lands by t=0.25s",
            70..=70,
        ));
    s.advance(500.ms());
    s.observe_damage_since(m, ill)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data("2 touches by t=0.75s", 140..=140));
    s.advance(2.3.s());
    s.observe_damage_since(m, ill)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data(
            "control: 6 touches (420) by t=3.05s in both engines",
            420..=420,
        ));
}

#[test]
fn spirits_scepter_touch_an_illusion_six_times_after_going_off() {
    let (mut s, [io, druid]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(10)
            .learn(Ab::WISP_SPIRITS, 4)
            .scepter(),
        Seat::dire(HeroId::LONE_DRUID)
            .east(900)
            .level(2)
            .item(ItemId::MANTA),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned_by_template(druid, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(425)).hold();
    // Control: the Spirits that come of themselves, on a hero-like unit.
    let mark = s.checkpoint();
    s.advance(5.s());
    s.observe_damage_since(mark, bear)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_in(Interval::data("5 of 73", 364..=366));
    s.unit(bear).at(arena_east(1150)).hold();
    s.advance(5.5.s());
    s.unit(bear).at(arena_east(650)).hold();
    s.advance(50.ms());
    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.advance(150.ms());
    s.unit(bear).at(arena_east(1150)).hold();
    s.hero(druid).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illusion = s.illusion(druid, 0);
    s.unit(illusion).at(arena_east(425)).hold();
    let mark = s.checkpoint();
    s.advance(4.5.s());
    s.observe_damage_since(mark, illusion)
        .by_ability(Ab::WISP_SPIRITS)
        .assert_eq(420);
}

/// Each Spirit of a cast has a place of its own in the ring, a fifth of a turn behind the last
/// one's, and the place of one that went off stays empty. With a hero on the ring the second, third
/// and fourth come by 2.3, 2.7 and 3.0 s after the cast.
#[test]
#[ignore = "pv3 RED: a Spirit takes the place of one that went off and comes round too early"]
fn a_spirit_does_not_take_the_place_of_one_that_went_off() {
    let (mut s, [io, sven]) = TestServer::arena([
        Seat::rad(HeroId::WISP)
            .level(20)
            .learn(Ab::WISP_SPIRITS, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(420)
            .level(20)
            .item("item_heart")
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(io).cast(Ab::WISP_SPIRITS);
    s.advance(1.s());
    let blast = s.observe_damage(sven).total().value();
    assert!(blast > 50, "the first Spirit goes off at once");
    s.advance(1400.ms());
    s.observe_damage(sven).assert_eq(blast);
    s.advance(1400.ms());
    s.observe_damage(sven)
        .assert_in(Interval::data("four blasts", 4 * blast - 4..=4 * blast + 4));
}

/// The Spirits go off at heroes and brush whatever else they meet.
#[test]
#[ignore = "pv3 RED: the Spirits of Io burst on a Warlock Golem (live they brush it like a creep)"]
fn spirits_go_round_past_a_warlock_golem() {
    let (mut s, [io, warlock]) = TestServer::arena([
        Seat::rad(HeroId::WISP).level(18).learn(Ab::WISP_SPIRITS, 4),
        Seat::dire(HeroId::WARLOCK)
            .level(20)
            .east(1500)
            .learn(Ab::CHAOTIC_OFFERING, 3),
    ])
    .passive()
    .build();
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(900))
        .until_cast();
    s.advance(1.s());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).at(arena_east(425)).hold();
    s.advance(200.ms());
    let mark = s.checkpoint();
    s.hero(io).cast(Ab::WISP_SPIRITS).until_cast();
    s.advance(6.s());
    // Five Spirits can go off five times.
    let hits = s.events_for(io).since(mark).damaged(golem).count();
    assert!(hits > 5, "{hits} hits");
}
