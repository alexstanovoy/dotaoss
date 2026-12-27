//! Section E: R — Chronosphere (`faceless_void_chronosphere`) & L25R Backtrack (`TalentSlot::of::<7>()`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fv_passive_vs, fx};

#[test]
fn chronosphere_rank_sweep_mana_cd_duration_haste_and_talents_l20r_l25l_gleipnir() {
    // Ranks 1..3 (Dota 7.42a build 7029):
    // Mana = 125 / 200 / 275, CD = 155 / 145 / 135s, duration = 3.75 / 4.25 / 4.75s, radius = 500.
    // Caster gets unbounded 1000 MS inside Chronosphere!
    for (rank, mana_cost, cd_s, dur_ms) in [
        (1u8, 125, 155u64, 3750u64),
        (2, 200, 145, 4250),
        (3, 275, 135, 4750),
    ] {
        let (mut s, [fv, sven]) = fv_passive_vs(18, &[(Ab::CHRONOSPHERE, rank)], HeroId::SVEN, 250);
        s.hero(fv).set_vitals(None, Some(400));
        s.advance(100.ms());

        s.hero(fv)
            .cast_on(Ab::CHRONOSPHERE, arena_east(150))
            .until_cast();
        s.observe(fv).mana.assert_in(Interval::data(
            "Chronosphere rank mana cost",
            (400 - mana_cost - 2)..=(400 - mana_cost + 3),
        ));
        s.observe(fv)
            .ability(Ab::CHRONOSPHERE)
            .cooldown
            .assert_in(Interval::data(
                "Chronosphere rank CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));
        s.advance(100.ms());
        s.observe(sven).stunned.assert_true();
        s.observe(fv).stunned.assert_false();
        s.observe(fv).move_speed.assert_eq(fx(1000));

        // Still frozen 0.3s before end, unfrozen 0.4s after end!
        s.advance(Duration::from_millis(dur_ms - 400));
        s.observe(sven).stunned.assert_true();
        s.advance(700.ms());
        s.observe(sven).stunned.assert_false();
    }

    // L20R TalentSlot::of::<5>() (+80 AS inside Chrono) + L25L TalentSlot::of::<6>() (+125 AoE -> 625) + Gleipnir (+60 -> 685)!
    // Measure L20R +80 AS behaviorally via total attack damage dealt on adjacent ranged Lina over 4.0s inside Chrono:
    //   Base L25 FV (203 AS, BAT 1.7 -> 0.837s/atk): ~4 hits * 114 = ~456 dmg
    //   With L20R (+80 -> 283 AS -> 0.601s/atk):     ~6..7 hits * 114 = ~684..798 dmg!
    let (mut s2, [fv2, lina2, edge_l25, edge_gl]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(25)
            .learn(Ab::CHRONOSPHERE, 3),
        Seat::dire(HeroId::LINA)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(580), // 580u from ARENA_WEST: outside 500, inside 625 (L25L)!
        Seat::dire(HeroId::PUDGE).east(660), // 660u from ARENA_WEST: outside 625, inside 685 (L25L+Gleipnir)!
    ])
    .passive()
    .build();
    // Base 500 radius misses edge_l25 at 580u; 4.0s attacking Lina deals ~4..5 hits (~456..570)!
    let m_base = s2.checkpoint();
    s2.hero(fv2)
        .cast_on(Ab::CHRONOSPHERE, ARENA_WEST)
        .until_cast();
    s2.advance(100.ms());
    s2.observe(edge_l25).stunned.assert_false();
    s2.hero(fv2).attack(lina2);
    s2.advance(3.6.s());
    s2.hero(fv2).hold();
    s2.observe_damage_since(m_base, lina2)
        .by_attack()
        .assert_in(Interval::data(
            "Base Chronosphere 3.6s attacks on Lina (~4 hits, ~456)",
            390..=590,
        ));

    // Pick L20R (+80 AS) + L25L (+125 AoE -> 625u): freezes edge_l25 (580u), misses edge_gl (660u),
    // and 3.6s attacking Lina deals ~6 hits (~684)!
    s2.advance(1.5.s());
    s2.hero(fv2)
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s2.hero(lina2).refresh_hero(true, true);
    let m_l20 = s2.checkpoint();
    s2.hero(fv2)
        .cast_on(Ab::CHRONOSPHERE, ARENA_WEST)
        .until_cast();
    s2.advance(100.ms());
    s2.observe(edge_l25).stunned.assert_true();
    s2.observe(edge_gl).stunned.assert_false();
    s2.hero(fv2).attack(lina2);
    s2.advance(3.6.s());
    s2.hero(fv2).hold();
    s2.observe_damage_since(m_l20, lina2)
        .by_attack()
        .assert_in(Interval::data(
            "L20R +80 AS Chronosphere 3.6s attacks on Lina (~6 hits, ~684)",
            620..=860,
        ));

    // Add Gleipnir (+60 AoE -> 685u): now freezes edge_gl at 660u too!
    s2.advance(1.5.s());
    s2.hero(fv2)
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast_on(Ab::CHRONOSPHERE, ARENA_WEST)
        .until_cast();
    s2.advance(100.ms());
    s2.observe(edge_gl).stunned.assert_true();
}

#[test]
fn chronosphere_freezes_ally_and_bkb_spares_enemy_void_preserves_evasion_blocks_force_reveals_invis()
 {
    // 1. Freezes allied hero & BKB enemy, spares enemy Faceless Void (unfrozen, no selfbuff),
    //    blocks Force Staff push on frozen unit, AND True Sight reveals invisible enemy Nyx!
    let (mut s, [fv, ally, bkb_pudge, enemy_fv, invis_nyx]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(18)
            .learn(Ab::CHRONOSPHERE, 3)
            .item(ItemId::FORCE_STAFF),
        Seat::rad(HeroId::SVEN).at(offset(ARENA_WEST, 200, -100)),
        Seat::dire(HeroId::PUDGE)
            .at(offset(ARENA_WEST, 200, 0))
            .item("item_black_king_bar")
            .item(ItemId::HEART),
        Seat::dire(HeroId::FACELESS_VOID).at(offset(ARENA_WEST, 320, 0)),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .at(offset(ARENA_WEST, 200, -200))
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(bkb_pudge)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(invis_nyx).cast(Ab::VENDETTA).until_cast();
    s.advance(150.ms());

    s.hero(fv)
        .cast_on(Ab::CHRONOSPHERE, offset(ARENA_WEST, 220, -80))
        .until_cast();
    s.advance(100.ms());

    // Allied Sven & BKB Pudge & invisible Nyx are frozen; caster FV and enemy FV are NOT frozen!
    s.observe(ally).stunned.assert_true();
    s.observe(bkb_pudge).stunned.assert_true();
    s.observe(invis_nyx).stunned.assert_true();
    s.observe(fv).stunned.assert_false();
    s.observe(enemy_fv).stunned.assert_false();
    s.observe(enemy_fv)
        .has_effect(Ef::CHRONOSPHERE_SELFBUFF)
        .assert_false();

    // Force Staff cannot push frozen BKB Pudge inside Chronosphere!
    s.hero(fv)
        .try_use_item_on(ItemId::FORCE_STAFF, bkb_pudge)
        .allow_rejected();
    s.advance(0.7.s());
    s.observe(bkb_pudge)
        .pos
        .assert_eq(offset(ARENA_WEST, 200, 0));

    // Chronosphere True Sight reveals invisible Nyx -> caster Void attacks & damages Nyx!
    let m_nyx = s.checkpoint();
    s.hero(fv).attack(invis_nyx);
    s.advance(1.5.s());
    s.hero(fv).hold();
    s.observe_damage_since(m_nyx, invis_nyx)
        .by_attack()
        .assert_in(Interval::data(
            "Chronosphere True Sight allows attacking Vendetta Nyx",
            60..=450,
        ));

    // Caster Void dying mid-Chronosphere does NOT end the Chronosphere early!
    s.deal_damage(bkb_pudge, fv, 10_000, dotaoss_proto::DamageKind::Pure);
    s.advance(0.5.s());
    s.observe(fv).alive.assert_false();
    s.observe(ally).stunned.assert_true();
    s.observe(bkb_pudge).stunned.assert_true();
    s.advance(3.5.s()); // now past 4.75s R3 Chronosphere duration -> unfrozen!
    s.observe(ally).stunned.assert_false();
    s.observe(bkb_pudge).stunned.assert_false();

    // 2. Chronosphere preserves Windrun 100% evasion (attacks miss frozen Windranger)!
    let (mut s2, [fv2, wr]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(6)
            .learn(Ab::CHRONOSPHERE, 1),
        Seat::dire(HeroId::WINDRUNNER)
            .east(150)
            .level(7)
            .learn(Ab::WINDRUN, 4),
    ])
    .passive()
    .build();
    s2.hero(wr).cast(Ab::WINDRUN).until_cast();
    s2.hero(fv2)
        .cast_on(Ab::CHRONOSPHERE, arena_east(150))
        .until_cast();
    s2.advance(100.ms());
    s2.observe(wr).stunned.assert_true();
    let m_ev = s2.checkpoint();
    s2.hero(fv2).attack(wr);
    s2.advance(2.5.s());
    s2.hero(fv2).hold();
    s2.observe_damage_since(m_ev, wr).by_attack().assert_eq(0);

    // 3. Void's own Manta illusions are NOT frozen inside his Chronosphere!
    let (mut s3, [fv3, _sven3]) = fv_passive_vs(12, &[(Ab::CHRONOSPHERE, 2)], HeroId::SVEN, 1200);
    s3.hero(fv3)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    s3.advance(0.3.s());
    let ill0 = s3.illusion(fv3, 0);
    s3.hero(fv3)
        .cast_on(Ab::CHRONOSPHERE, ARENA_WEST)
        .until_cast();
    s3.advance(150.ms());
    s3.observe(ill0).stunned.assert_false();
}

#[test]
fn l25r_backtrack_negates_damage_linkens_blocks_first_and_break_suppresses() {
    // L25R TalentSlot::of::<7>(): 20% chance to negate any damage instance.
    // 1. Linken's Sphere blocks targeted spell BEFORE Backtrack rolls (pops Linken's CD, 0 dmg).
    // 2. Under Break: Backtrack is completely suppressed -> 10 Dagon 1 hits deal 100% full damage (10 * ~285 = ~2850)!
    // 3. Without Break: across 30 Dagon 1 hits, Backtrack negates a non-zero fraction (strictly < 30 hits, > 15 hits)!
    let (mut s, [fv, foe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(25)
            .learn(Ab::TIME_WALK, 4)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(400).item(ItemId::DAGON),
    ])
    .passive()
    .build();
    s.hero(fv).talent(TalentSlot::of::<7>());
    s.advance(100.ms());

    // Linken's pops before Backtrack!
    let m_lk = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, fv).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_lk, fv).assert_eq(0);
    s.observe(fv)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere popped before Backtrack",
            10.s()..=14.5.s(),
        ));

    // Drop Linken's + apply Break: all 10 Dagon 1 hits (400 raw Magical * ~0.70 = ~280 each -> ~2800 total) land!
    s.hero(fv)
        .drop_item(ItemId::LINKENS_SPHERE, ARENA_WEST)
        .break_passives(10.s());
    s.advance(100.ms());
    let m_brk = s.checkpoint();
    for _ in 0..10 {
        s.hero(fv).set_vitals(Some(2000), None);
        s.hero(foe).refresh_hero(true, true);
        s.hero(foe).use_item_on(ItemId::DAGON, fv).until_cast();
        s.advance(100.ms());
    }
    // L25 FV INT = 15 + 24*1.5 = 51 -> MR = 25% + 5.1% = ~28.8% (or 30.1%) -> keep ~0.70 -> 400*0.70 = ~280 * 10 = ~2800!
    s.observe_damage_since(m_brk, fv)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Break suppresses Backtrack: all 10 Dagon 1 hits land (~2800)",
            2720..=2920,
        ));

    // Wait for Break to expire, then cast 30 Dagon 1 hits -> 20% Backtrack negates ~6 hits (expected ~24 * 280 = ~6720; strictly < 29 hits = 8000)!
    s.advance(10.s());
    let m_bt = s.checkpoint();
    for _ in 0..30 {
        s.hero(fv).set_vitals(Some(2000), None);
        s.hero(foe).refresh_hero(true, true);
        s.hero(foe).use_item_on(ItemId::DAGON, fv).until_cast();
        s.advance(100.ms());
    }
    s.observe_damage_since(m_bt, fv)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "L25R 20% Backtrack negates part of 30 Dagon 1 hits (~6720, < 29 hits)",
            4500..=7900,
        ));
}

/// A hero's hull intersects the data-defined 500-unit Chronosphere at 510 units.
#[test]
fn skills_dotaoss_bug_chronosphere_includes_the_targets_hull() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [void, sven, outside]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(6)
            .learn(Ab::CHRONOSPHERE, 1)
            .at(dotaoss_proto::Vec2::from_ints(11248, 14948))
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(dotaoss_proto::Vec2::from_ints(11758, 14948))
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(dotaoss_proto::Vec2::from_ints(10648, 14948))
            .passive(),
    ])
    .build();
    s.hero(void)
        .cast_on(
            Ab::CHRONOSPHERE,
            dotaoss_proto::Vec2::from_ints(11248, 14948),
        )
        .until_cast();
    s.advance(166.ms());
    s.observe(outside).stunned.assert_false();
    s.observe(sven).stunned.assert_true();
}

#[test]
fn skills_chronosphere_freezes_allies_and_exempts_enemy_faceless_void() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [void, ally, enemy_void]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID)
            .level(6)
            .learn(Ab::CHRONOSPHERE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).east(200).passive(),
        Seat::dire(HeroId::FACELESS_VOID).offset(200, 200).passive(),
    ])
    .build();
    s.hero(void)
        .cast_on(Ab::CHRONOSPHERE, arena_east(100))
        .until_cast();
    s.advance(166.ms());
    s.observe(ally).stunned.assert_true();
    s.observe(enemy_void).stunned.assert_false();
    s.observe(void).stunned.assert_false();
}

#[test]
fn skills_rules_chronosphere_radius_talent_reaches_a_six_hundred_unit_target() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    for with_talent in [false, true] {
        let seat = Seat::rad(HeroId::FACELESS_VOID)
            .level(25)
            .learn(Ab::CHRONOSPHERE, 1)
            .at(dotaoss_proto::Vec2::from_ints(11248, 14948))
            .passive();
        let seat = if with_talent {
            seat.talent("special_bonus_unique_faceless_void_2")
        } else {
            seat
        };
        let (mut s, [void, sven]) = TestServer::arena([
            seat,
            Seat::dire(HeroId::SVEN)
                .at(dotaoss_proto::Vec2::from_ints(11848, 14948))
                .passive(),
        ])
        .build();
        s.hero(void)
            .cast_on(
                Ab::CHRONOSPHERE,
                dotaoss_proto::Vec2::from_ints(11248, 14948),
            )
            .until_cast();
        s.advance(166.ms());
        if with_talent {
            s.observe(sven).stunned.assert_true();
        } else {
            s.observe(sven).stunned.assert_false();
        }
    }
}

/// [Track 2 / Run #1 C0084] Faceless Void Chronosphere sets caster MS to 1000 instead of adding +1000.
///
/// - Dota `7.42a`: inside Chronosphere, Faceless Void has exact `move_speed = 1000`.
/// - `DotaOSS`: adds `+1000` flat MS onto base 300 MS, yielding `1300` MS.
/// - Root cause: `crates/dotaoss_server/src/game/systems/faceless_void.rs:484`.
#[test]
fn dotaoss_bug_faceless_void_chronosphere_sets_1000_ms_not_plus_1000() {
    use dotaoss_proto::Fixed;
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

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

    s.advance(0.2.s());
    s.hero(fv)
        .cast_on(ab("faceless_void_chronosphere"), ARENA_WEST);
    s.advance(0.7.s());

    s.observe(fv).move_speed.assert_eq(Fixed::from_int(1000));
}
