//! Section E: E — Counter Helix (`axe_counter_helix`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{axe_vs_sven, land_one_hit};
use dotaoss_scenarios::helpers::ab_key;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::arena_offset;

#[test]
fn counter_helix_rank_sweep_trigger_attacks_and_pure_damage() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // trigger_attacks = 7 / 6 / 5 / 4, Pure damage = 100 / 120 / 140 / 160, radius = 275.
    // Pierces BKB and ignores armor/MR!
    for (rank, triggers, dmg) in [(1u8, 7usize, 100), (2, 6, 120), (3, 5, 140), (4, 4, 160)] {
        let (mut s, [axe, sven]) = axe_vs_sven(7, &[(Ab::COUNTER_HELIX, rank)], 130);
        s.hero(axe).item(ItemId::HEART).item(ItemId::VANGUARD);
        s.hero(sven)
            .item(ItemId::HEART)
            .item("item_hyperstone")
            .item("item_black_king_bar");
        s.advance(100.ms());
        s.hero(sven).use_item("item_black_king_bar").until_cast();

        let m = s.checkpoint();
        for _ in 0..(triggers - 1) {
            land_one_hit(&mut s, sven, axe);
            s.advance(0.4.s());
        }
        s.observe_damage_since(m, sven)
            .by_ability(Ab::COUNTER_HELIX)
            .assert_eq(0);

        land_one_hit(&mut s, sven, axe);
        s.advance(100.ms());
        s.observe_damage_since(m, sven)
            .by_ability(Ab::COUNTER_HELIX)
            .assert_eq(dmg);
    }
}

#[test]
fn counter_helix_radius_boundary_gleipnir_l20l_and_kaya() {
    // Radius = 275 (+24 hull -> 299; test bystander at 320 outside; with Gleipnir +60 -> 335 + 24 = 359 ->
    // hits at 345, misses at 380). L20L TalentSlot::of::<4>() (+40 -> 200 Pure), Kaya (+6% -> 212 Pure).
    let (mut s, [axe, sven, bystander]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::COUNTER_HELIX, 4)
            .talent(TalentSlot::of::<4>())
            .item(ItemId::HEART)
            .item("item_kaya")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(130)
            .item(ItemId::HEART)
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(320)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    let m_spin = s.checkpoint();
    for _ in 0..4 {
        land_one_hit(&mut s, sven, axe);
        s.advance(0.35.s());
    }
    s.observe_damage_since(m_spin, sven)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(212);
    s.observe_damage_since(m_spin, bystander)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(0);

    // Equip Gleipnir (+60 AoE -> 335): bystander at 345u takes 212 Pure, at 380u takes 0!
    s.hero(axe).item("item_gungir");
    s.hero(bystander).at(arena_east(345));
    s.advance(100.ms());
    let m_gl = s.checkpoint();
    for _ in 0..4 {
        land_one_hit(&mut s, sven, axe);
        s.advance(0.35.s());
    }
    s.observe_damage_since(m_gl, bystander)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(212);

    s.hero(bystander).at(arena_east(380));
    s.advance(100.ms());
    let m_gl_out = s.checkpoint();
    for _ in 0..4 {
        land_one_hit(&mut s, sven, axe);
        s.advance(0.35.s());
    }
    s.observe_damage_since(m_gl_out, bystander)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(0);
}

#[test]
fn counter_helix_is_reflected_by_blade_mail() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::COUNTER_HELIX, 4)
            .talent(TalentSlot::of::<4>())
            .item(ItemId::HEART)
            .item("item_kaya")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(130)
            .item(ItemId::HEART)
            .item("item_blade_mail")
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    for _ in 0..3 {
        land_one_hit(&mut s, sven, axe);
        s.advance(0.35.s());
    }
    s.hero(sven).use_item("item_blade_mail").until_cast();
    let m_spin = s.checkpoint();
    land_one_hit(&mut s, sven, axe);
    s.advance(150.ms());
    // In-test control: Counter Helix deals 212 Pure (200 * 1.06 Kaya) to Sven.
    s.observe_damage_since(m_spin, sven)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(212);
    // Active Blade Mail reflects 85% of 212 = 180.2 Pure back to Axe: live Dota 7029 logs exactly
    // 181 in batch-15 and batch-1 runs.
    s.observe_damage_since(m_spin, axe)
        .by_item("item_blade_mail")
        .assert_in(Interval::data(
            "85% Blade Mail reflection of 212 Pure Helix (live 181 in 2 runs)",
            181..=181,
        ));
}

#[test]
fn counter_helix_missed_attacks_on_axe_count_and_axes_own_missed_do_not() {
    // 1. Enemy blinded by Tinker Laser attacks Axe -> 0 attack damage, STILL spins on 4th miss!
    let (mut s, [axe, foe, tinker]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::COUNTER_HELIX, 4)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(130)
            .item(ItemId::HEART)
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::TINKER)
            .offset(0, 350)
            .level(7)
            .learn(Ab::LASER, 4)
            .held()
            .no_auto_attack(),
    ])
    .build();
    for _ in 0..3 {
        land_one_hit(&mut s, foe, axe);
        s.advance(0.35.s());
    }
    s.hero(tinker)
        .cast_on(Ab::LASER, foe)
        .until_effect(foe, Ef::TINKER_LASER_BLIND);
    let m = s.checkpoint();
    s.hero(foe).attack(axe);
    s.advance(1.5.s());
    s.hero(foe).stop();
    s.observe_damage_since(m, axe).by_attack().assert_eq(0);
    s.observe_damage_since(m, foe)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(160);

    // 2. Axe's own missed attacks with Scepter count NOTHING!
    let (mut s2, [axe2, foe2, tinker2]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::COUNTER_HELIX, 4)
            .scepter()
            .item("item_hyperstone")
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(130)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::TINKER)
            .offset(0, 350)
            .level(7)
            .learn(Ab::LASER, 4)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s2.hero(tinker2)
        .cast_on(Ab::LASER, axe2)
        .until_effect(axe2, Ef::TINKER_LASER_BLIND);
    let m2 = s2.checkpoint();
    s2.hero(axe2).attack(foe2);
    s2.advance(2.5.s());
    s2.hero(axe2).stop();
    s2.observe(axe2)
        .has_effect(Ef::TINKER_LASER_BLIND)
        .assert_true();
    s2.observe_damage_since(m2, foe2)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(0);
}

#[test]
fn counter_helix_break_pauses_and_preserves_counter() {
    // 3 attacks -> Break Axe (8s) -> 4 more attacks during Break deal 0 Helix damage ->
    // Break expires -> 1st attack after Break spins (counter preserved at 3)!
    let (mut s, [axe, sven]) = axe_vs_sven(7, &[(Ab::COUNTER_HELIX, 4)], 130);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.hero(sven)
        .item(ItemId::HEART)
        .item("item_hyperstone")
        .item("item_hyperstone");
    s.advance(100.ms());

    for _ in 0..3 {
        land_one_hit(&mut s, sven, axe);
        s.advance(0.35.s());
    }
    s.hero(axe).break_passives(8.s());
    let mb = s.checkpoint();
    for _ in 0..4 {
        land_one_hit(&mut s, sven, axe);
        s.advance(0.35.s());
    }
    s.observe(axe).broken.assert_true();
    s.observe_damage_since(mb, sven)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(0);

    s.wait_status_end(axe, dotaoss_proto::StatusFlags::BROKEN);
    let ma = s.checkpoint();
    land_one_hit(&mut s, sven, axe);
    s.advance(100.ms());
    s.observe_damage_since(ma, sven)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(160);
}

#[test]
fn counter_helix_scepter_own_attacks_stacks_attack_reduction_allies_dagon_and_dispel() {
    // Scepter: Axe's own landed attacks increment Counter Helix, 0s CD, applies
    // `modifier_axe_counter_helix_damage_reduction` (-12%/stack, max 5 = -60%, 7.0s duration).
    // Reduces enemy attack damage to Axe by 60%, keeps attacks on allies & magical Dagon unreduced,
    // and IS basic-dispellable!
    let (mut s, [axe, bb, ally]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::COUNTER_HELIX, 4)
            .scepter()
            .item(ItemId::HEART)
            .item("item_moon_shard")
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::BRISTLEBACK)
            .east(130)
            .level(15)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::DAGON)
            .item("item_relic")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::LION)
            .east(260)
            .level(20)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(ally).at(arena_east(900));

    // Axe lands 20 attacks (5 spins = 5 stacks = -60% attack damage vs Axe).
    let m_spins = s.checkpoint();
    for _ in 0..20 {
        land_one_hit(&mut s, axe, bb);
    }
    s.advance(100.ms());
    s.observe_damage_since(m_spins, bb)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(800);
    s.observe(bb)
        .has_effect(Ef::COUNTER_HELIX_DAMAGE_REDUCTION)
        .assert_true();

    // L15 BB + 2x Heart (+80 STR) + Relic (+60 dmg) + Dagon: base atk ~240 -> on L20 Axe (~7.75 armor, mult 0.683)
    // unreduced ~160..168; at -60% -> ~61..66!
    s.hero(axe).set_pools(100, 100);
    let m_atk_debuffed = s.checkpoint();
    land_one_hit(&mut s, bb, axe);
    s.advance(100.ms());
    s.observe_damage_since(m_atk_debuffed, axe)
        .by_attack()
        .assert_in(Interval::data(
            "5-stack Scepter debuff -60% on Axe",
            58..=70,
        ));

    // Attack from 5-stack BB onto ally Lion is UNREDUCED (~155..170)!
    s.hero(ally).at(arena_east(260)).set_pools(100, 100);
    s.advance(100.ms());
    let m_ally_atk = s.checkpoint();
    land_one_hit(&mut s, bb, ally);
    s.advance(100.ms());
    s.observe_damage_since(m_ally_atk, ally)
        .by_attack()
        .assert_in(Interval::data("BB attack on ally unreduced", 150..=172));

    // Dagon (magical damage) onto Axe is UNREDUCED (311)!
    let m_d1 = s.checkpoint();
    s.hero(bb).use_item_on(ItemId::DAGON, axe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_d1, axe)
        .by_item(ItemId::DAGON)
        .assert_in(Interval::data(
            "Dagon magical damage unreduced by Helix Scepter",
            308..=314,
        ));

    // Basic dispel removes Scepter debuff -> full attack damage (~158..172) restored on Axe!
    s.hero(bb).dispel(false, false);
    s.advance(100.ms());
    s.observe(bb)
        .has_effect(Ef::COUNTER_HELIX_DAMAGE_REDUCTION)
        .assert_false();
    let m_atk_clean = s.checkpoint();
    land_one_hit(&mut s, bb, axe);
    s.advance(100.ms());
    s.observe_damage_since(m_atk_clean, axe)
        .by_attack()
        .assert_in(Interval::data("Dispelled BB full attack on Axe", 148..=172));
}

#[test]
fn counter_helix_scepter_reduces_physical_spell_damage_to_axe() {
    let (mut s, [axe, slardar]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::COUNTER_HELIX, 4)
            .scepter()
            .item(ItemId::HEART)
            .item("item_moon_shard")
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SLARDAR)
            .east(130)
            .level(15)
            .learn(Ab::SLITHEREEN_CRUSH, 4)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // In-test control: un-debuffed Slithereen Crush R4 (300 raw Physical) on L20 Axe (7.75 armor ->
    // mult 100/146.5 = 0.6826 -> 205 Physical) is exact 205 in both engines.
    let m_c0 = s.checkpoint();
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_c0, axe)
        .by_ability(Ab::SLITHEREEN_CRUSH)
        .assert_eq(205);

    // Wait for stun to expire, then apply 5 stacks of Scepter Counter Helix (-60%).
    s.advance(1.5.s());
    for _ in 0..20 {
        land_one_hit(&mut s, axe, slardar);
    }
    s.advance(100.ms());
    s.observe(slardar)
        .has_effect(Ef::COUNTER_HELIX_DAMAGE_REDUCTION)
        .assert_true();

    // Slithereen Crush R4 on Axe is reduced by 60% in live Dota 7029 (205 * 0.40 = 82).
    s.hero(slardar).refresh_hero(true, true);
    let m_c1 = s.checkpoint();
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_c1, axe)
        .by_ability(Ab::SLITHEREEN_CRUSH)
        .assert_eq(82);
}

#[test]
fn counter_helix_manta_illusions_and_ethereal_hit() {
    // Place Axe on Dire and Sven on Radiant so Radiant Sven attacking Dire Axe's Manta illusion
    // resolves cleanly through `dotaoss_testkit` VScript entity binding!
    let (mut s, [sven, bystander, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .east(130)
            .item(ItemId::HEART)
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::PUDGE)
            .east(220)
            .item(ItemId::HEART)
            .item("item_ghost")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .level(7)
            .learn(Ab::COUNTER_HELIX, 4)
            .item(ItemId::MANTA)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // Ethereal bystander takes full 160 Pure on Axe spin!
    s.hero(bystander).use_item("item_ghost").until_cast();
    let m_eth = s.checkpoint();
    for _ in 0..4 {
        land_one_hit(&mut s, sven, axe);
        s.advance(0.35.s());
    }
    s.observe_damage_since(m_eth, bystander)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(160);

    // Move Axe away, spawn Manta illusion next to Sven, have Sven hit illusion 4 times -> illusion spins for 160 Pure!
    s.hero(axe).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill = s.illusion(axe, 0);
    s.hero(axe).at(arena_east(-350)).hold();
    s.unit(ill).at(ARENA_WEST).hold();
    s.hero(sven).at(arena_east(130)).hold();
    s.advance(100.ms());

    let m_ill = s.checkpoint();
    for _ in 0..4 {
        s.hero(sven).attack(ill).until_hit_on(ill);
        s.hero(sven).stop();
        s.advance(0.35.s());
    }
    s.observe_damage_since(m_ill, sven)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(160);
}

#[test]
fn counter_helix_counts_creep_attacks_and_ignores_wards() {
    // Enemy lane creep attacks increment Counter Helix; Plague Ward attacks do NOT!
    let (mut s, [axe, veno]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .level(7)
            .learn(Ab::COUNTER_HELIX, 4)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENOMANCER)
            .east(450)
            .level(7)
            .learn(Ab::PLAGUE_WARD, 4)
            .held()
            .no_auto_attack(),
    ])
    .build();
    // Spawn Plague Ward within 220u of Axe: it auto-attacks Axe without issuing a redundant attack order.
    s.hero(veno)
        .cast_on(Ab::PLAGUE_WARD, arena_east(220))
        .until_cast();
    s.advance(200.ms());
    let ward = s.summoned(veno, Ab::PLAGUE_WARD, "npc_dota_venomancer_plague_ward", 0);
    let m_w = s.checkpoint();
    s.advance(6.5.s());
    s.observe_damage_since(m_w, ward)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(0);

    // Spawn an enemy melee creep at 120u -> after 4 attacks, Counter Helix hits it for 160 Pure!
    let creep = s.spawn_demo_melee_creep(axe, Team::Dire, offset(ARENA_WEST, 120, 0));
    s.advance(100.ms());
    let m_c = s.checkpoint();
    s.unit(creep).attack(axe);
    s.advance(5.0.s());
    s.observe_damage_since(m_c, creep)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(160);
}

#[test]
fn counter_helix_rank_up_preserves_accumulated_hits_taken() {
    let (mut s, [axe, sven]) = axe_vs_sven(7, &[(Ab::COUNTER_HELIX, 1)], 130);
    s.hero(axe).item(ItemId::HEART).item(ItemId::VANGUARD);
    s.hero(sven).item(ItemId::HEART).item("item_hyperstone");
    s.advance(100.ms());

    let m0 = s.checkpoint();
    for _ in 0..3 {
        land_one_hit(&mut s, sven, axe);
        s.advance(0.4.s());
    }
    s.observe_damage_since(m0, sven)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(0);
    assert_eq!(s.view(axe).effect_stacks(Ef::COUNTER_HELIX), Some(4));

    s.hero(axe).learn(Ab::COUNTER_HELIX, 3);
    let m_spin = s.checkpoint();
    land_one_hit(&mut s, sven, axe);
    s.advance(100.ms());
    s.observe_damage_since(m_spin, sven)
        .by_ability(Ab::COUNTER_HELIX)
        .assert_eq(160);
    assert_eq!(s.view(axe).effect_stacks(Ef::COUNTER_HELIX), Some(4));
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: eight attacks of an Axe with the Scepter on a Plague Ward or an Observer Ward made two
/// spins, as on a creep; on a tower they made none.
#[test]
#[ignore = "pv3 RED: attacks of Axe on wards do not feed Counter Helix"]
fn counter_helix_scepter_counts_axes_attacks_on_a_ward() {
    let (mut s, [axe, foe]) = arena([
        Seat::rad(HeroId::AXE)
            .level(20)
            .learn(Ab::COUNTER_HELIX, 4)
            .scepter(),
        Seat::dire(HeroId::VENOMANCER)
            .east(250)
            .level(20)
            .learn(ab_key("venomancer_plague_ward"), 4),
    ]);
    s.hero(foe)
        .cast_on(ab_key("venomancer_plague_ward"), arena_offset(0, 150))
        .until_cast();
    let ward = s.summoned(foe, Ab::PLAGUE_WARD, "npc_dota_venomancer_plague_ward", 0);
    let count = |s: &TestServer| s.view(axe).effect_stacks(Ef::COUNTER_HELIX);
    s.hero(axe).attack(foe).until_hit();
    s.advance(33.ms());
    let before = count(&s);
    s.hero(axe).attack(ward).until_hit();
    s.advance(33.ms());
    assert_ne!(count(&s), before, "hits left until the spin after the ward");
}
