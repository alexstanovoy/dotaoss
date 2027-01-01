//! Bristleback passive (E) directional reduction, angle cones, quill threshold, and Scepter barrage (build 7029).

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, ItemSlot, StatusFlags,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item,
};

use super::{face_permanently, fx};
use dotaoss_proto::Fixed;
use dotaoss_testkit::SeatHandle;

#[test]
fn bristleback_passive_rank_sweep_front_side_rear_and_l15_talent() {
    // Build 7029: Bane Brain Sap R3 = 230 Pure damage.
    // Side reduction: 8/12/16/20% (+4% L15L -> 24% at R4).
    // Back reduction: 16/24/32/40% (+8% L15L -> 48% at R4).
    let (mut s, [b, bane]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(15)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::BANE)
            .east(250)
            .level(10)
            .skills(&[(Ab::BRAIN_SAP, 3)])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let expected: [(i32, i32); 4] = [(212, 193), (202, 175), (193, 156), (184, 138)];
    for (exp_side, exp_rear) in expected {
        s.hero(b).learn(Ab::BRISTLEBACK, 1);

        // Front (0 deg): full 230 Pure.
        face_permanently(&mut s, b, ARENA_WEST, arena_east(250));
        s.hero(bane).refresh_hero(true, true);
        let mf = s.checkpoint();
        s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
        s.observe_damage_since(mf, b)
            .by(Ab::BRAIN_SAP)
            .assert_eq(230);

        // Side (90 deg): side_damage_reduction.
        face_permanently(&mut s, b, ARENA_WEST, arena_offset(0, 200));
        s.hero(bane).refresh_hero(true, true);
        let ms = s.checkpoint();
        s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
        s.observe_damage_since(ms, b)
            .by(Ab::BRAIN_SAP)
            .assert_in(Interval::data(
                "Bristleback side reduction on 230 Pure",
                (exp_side - 1)..=(exp_side + 1),
            ));

        // Rear (180 deg): back_damage_reduction.
        face_permanently(&mut s, b, ARENA_WEST, arena_east(-250));
        s.hero(bane).refresh_hero(true, true);
        let mr = s.checkpoint();
        s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
        s.observe_damage_since(mr, b)
            .by(Ab::BRAIN_SAP)
            .assert_in(Interval::data(
                "Bristleback rear reduction on 230 Pure",
                (exp_rear - 1)..=(exp_rear + 1),
            ));
    }

    // L15L (+4% side / +8% rear -> 24% / 48% at R4).
    s.hero(b).talent("special_bonus_unique_bristleback_6");
    face_permanently(&mut s, b, ARENA_WEST, arena_offset(0, 200));
    s.hero(bane).refresh_hero(true, true);
    let msl = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
    s.observe_damage_since(msl, b)
        .by(Ab::BRAIN_SAP)
        .assert_in(Interval::data("L15L R4 side 24% on 230 Pure", 174..=176));

    face_permanently(&mut s, b, ARENA_WEST, arena_east(-250));
    s.hero(bane).refresh_hero(true, true);
    let mrl = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
    s.observe_damage_since(mrl, b)
        .by(Ab::BRAIN_SAP)
        .assert_in(Interval::data("L15L R4 rear 48% on 230 Pure", 119..=121));
}

#[test]
fn bristleback_passive_angle_boundaries_70_and_110_deg() {
    // Facing east (+X): back_angle = 70 deg from rear (>=110 from front),
    // side_angle = 110 deg from rear (70..110 from front), front < 70 from front.
    let (mut s, [b, bane]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(10)
            .skills(&[(Ab::BRISTLEBACK, 4)])
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::BANE)
            .east(600)
            .level(10)
            .skills(&[(Ab::BRAIN_SAP, 3)])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Bane is far east at 600u so walking 100u east has clear straight pathfinding (exact 0 deg).
    face_permanently(&mut s, b, ARENA_WEST, arena_east(100));
    let cases: [((i32, i32), i32); 4] = [
        ((127, 272), 230),  // 65 deg from front -> FRONT
        ((78, 290), 184),   // 75 deg from front (105 from rear) -> SIDE
        ((-78, 290), 184),  // 105 deg from front (75 from rear) -> SIDE
        ((-127, 272), 138), // 115 deg from front (65 from rear) -> REAR
    ];
    for ((dx, dy), expected) in cases {
        s.hero(bane)
            .at(arena_offset(dx, dy))
            .refresh_hero(true, true)
            .hold();
        let m = s.checkpoint();
        s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
        s.observe_damage_since(m, b)
            .by(Ab::BRAIN_SAP)
            .assert_eq(expected);
    }
}

#[test]
fn bristleback_passive_quill_threshold_side_vs_rear() {
    // R4 threshold = 200 post-mitigation rear damage. Bane Brain Sap R2 = 155 Pure -> 93 rear, 124 side.
    let (mut s, [b, bane]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(10)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4)])
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::BANE)
            .east(250)
            .level(10)
            .skills(&[(Ab::BRAIN_SAP, 2)])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Two side hits (2 * 124 = 248 > 200) release ZERO passive Quills!
    face_permanently(&mut s, b, ARENA_WEST, arena_offset(0, 200));
    let m_side = s.checkpoint();
    for _ in 0..2 {
        s.hero(bane).refresh_hero(true, true);
        s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
    }
    s.advance(250.ms());
    s.observe_damage_since(m_side, bane)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);

    // 2. Two rear hits (2 * 93 = 186 < 200) release ZERO passive Quills at bare R4.
    face_permanently(&mut s, b, ARENA_WEST, arena_east(-250));
    let m_r2 = s.checkpoint();
    for _ in 0..2 {
        s.hero(bane).refresh_hero(true, true);
        s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
    }
    s.advance(250.ms());
    s.observe_damage_since(m_r2, bane)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);

    // 3rd rear hit crosses 200 (279 >= 200) -> releases 1 passive Quill Spray!
    s.hero(bane).refresh_hero(true, true);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
    s.advance(250.ms());
    s.observe(bane)
        .has_effect(Ef::BRISTLEBACK_QUILL_SPRAY)
        .assert_true();
}

#[test]
fn bristleback_passive_l25r_reduces_quill_release_threshold_to_165() {
    // With L25R (-35 -> threshold 165): two rear Brain Sap R2 hits (2 * 93 = 186 >= 165) DO trigger!
    let (mut s, [b, bane]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(25)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4)])
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::BANE)
            .east(250)
            .level(10)
            .skills(&[(Ab::BRAIN_SAP, 2)])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(b).talent("special_bonus_unique_bristleback");
    face_permanently(&mut s, b, ARENA_WEST, arena_east(-250));

    // 1st rear hit (93 < 165): no Quill yet.
    s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
    s.advance(250.ms());
    s.observe(bane)
        .has_effect(Ef::BRISTLEBACK_QUILL_SPRAY)
        .assert_false();

    // 2nd rear hit (186 >= 165): releases passive Quill Spray!
    s.hero(bane).refresh_hero(true, true);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
    s.advance(250.ms());
    s.observe(bane)
        .has_effect(Ef::BRISTLEBACK_QUILL_SPRAY)
        .assert_true();
}

#[test]
fn bristleback_passive_excess_rear_damage_multi_release_and_warpath() {
    // 700 Pure rear hit -> 40% reduction = 420 post-mitigation at R4 threshold 200 -> 2 passive
    // Quill releases spaced 0.1s apart AND +2 Warpath stacks (+40 dmg: 186 -> 226)!
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4), (Ab::WARPATH, 3)])
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(b).attack_damage.assert_eq(186); // 106 base + 80 from 2 Hearts
    face_permanently(&mut s, b, ARENA_WEST, arena_east(-250));
    let m0 = s.checkpoint();
    s.hit(foe, b, 700, DamageKind::Pure);
    s.advance(500.ms());
    s.observe_damage_since(m0, b).assert_eq(420);
    // 2 passive Quill Sprays vs rear L1 Lion (with L18 Prickly +14%):
    //   85*1.14*0.8475 (82) + 115*1.14*0.8475 (111) = ~193!
    s.observe_damage_since(m0, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data(
            "2 L18 Prickly-amped passive Quill Sprays",
            195..=195,
        ));
    s.observe(b).attack_damage.assert_eq(226);
}

#[test]
fn bristleback_passive_break_stun_and_hex() {
    let (mut s, [b, bane]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4)])
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::BANE)
            .east(250)
            .level(10)
            .skills(&[(Ab::BRAIN_SAP, 3)])
            .held()
            .no_auto_attack(),
    ])
    .build();

    face_permanently(&mut s, b, ARENA_WEST, arena_east(-250));

    // 1. Stunned: Bristleback STILL reduces rear damage (138).
    s.hero(b).stun_self(3.s());
    s.observe(b).stunned.assert_true();
    let ms = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
    s.observe_damage_since(ms, b)
        .by(Ab::BRAIN_SAP)
        .assert_eq(138);
    s.wait_status_end(b, StatusFlags::STUNNED);

    // 2. Hexed: Bristleback STILL reduces rear damage (138; Hex does NOT apply Break).
    s.hero(b).hex(3.s());
    s.observe(b).hexed.assert_true();
    s.hero(bane).refresh_hero(true, true);
    let mh = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
    s.observe_damage_since(mh, b)
        .by(Ab::BRAIN_SAP)
        .assert_eq(138);
    s.wait_status_end(b, StatusFlags::HEXED);

    // 3. Broken: NO rear reduction (full 230) and NO quill release!
    s.hero(b).break_passives(3.s());
    s.observe(b).broken.assert_true();
    s.hero(bane).refresh_hero(true, true);
    let mb = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, b).until_cast();
    s.advance(250.ms());
    s.observe_damage_since(mb, b)
        .by(Ab::BRAIN_SAP)
        .assert_eq(230);
    s.observe_damage_since(mb, bane)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);
    s.wait_status_end(b, StatusFlags::BROKEN);
}

#[test]
fn bristleback_passive_illusions_inherit_rear_damage_reduction() {
    // Control passing in both engines: Manta melee illusion facing EAST (toward Lina) takes full
    // 300% Dragon Slave R4 (485 dmg).
    // Facing WEST (rear toward Lina): live Dota 7029 applies Bristleback's 40% rear reduction
    // (485 * 0.60 = 291 dmg) without releasing Quills.
    let (mut s, [b, lina]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4)])
            .items([ItemId::HEART, ItemId::MANTA])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .at(arena_offset(350, 120))
            .level(7)
            .skills(&[(Ab::DRAGON_SLAVE, 4)])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(b).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(b, 0);
    let ill1 = s.illusion(b, 1);
    s.hero(b).destroy(ill1);

    // Control: illusion facing EAST (front toward Lina) takes full 300% Dragon Slave R4 (~485).
    s.unit(ill0).at(arena_offset(100, 120)).hold();
    s.advance(100.ms());
    s.unit(ill0).move_to(arena_offset(200, 120));
    s.advance(350.ms());
    s.unit(ill0).hold().at(arena_offset(100, 120)).hold();
    s.advance(100.ms());
    let mf = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_offset(100, 120))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(mf, ill0)
        .by(Ab::DRAGON_SLAVE)
        .assert_eq(485);

    // Rear: illusion facing WEST (back toward Lina) takes 40% reduced damage (~291) on live Dota 7029!
    s.hero(lina).refresh_hero(true, true);
    s.unit(ill0).move_to(arena_offset(-200, 120));
    s.advance(350.ms());
    s.unit(ill0).hold().at(arena_offset(100, 120)).hold();
    s.advance(100.ms());
    let mr = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_offset(100, 120))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(mr, ill0)
        .by(Ab::DRAGON_SLAVE)
        .assert_eq(291);
    // Illusions do NOT release passive Quill Sprays on rear damage.
    s.observe_damage_since(mr, lina)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);
}

#[test]
fn bristleback_scepter_barrage_timeline_cone_disarm_and_cost() {
    // Scepter active on Bristleback (E):
    //   rejected without Scepter, mana 125, CD 24s, cast point 0, turns back toward target point,
    //   Disarmed, 0.5s delay then 5 sprays spaced 0.4s apart in 45 deg rear cone (misses side & front).
    let (mut s, [b, behind_foe, side_foe, front_foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(20)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .at(arena_offset(0, 250))
            .level(20)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(-300)
            .level(20)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(b)
        .try_cast_on(Ab::BRISTLEBACK, arena_east(300))
        .expect_any_rejected();

    s.hero(b).scepter();
    s.set_mana(b, 300);
    let m0 = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::BRISTLEBACK, arena_east(300))
        .until_cast();

    s.observe(b).mana.assert_in(Interval::data(
        "Scepter Bristleback 125 mana cost",
        174..=177,
    ));
    s.observe(b)
        .ability(Ab::BRISTLEBACK)
        .cooldown
        .assert_in(Interval::data(
            "Scepter Bristleback 24s CD",
            23.5.s()..=24.s(),
        ));
    s.observe(b).disarmed.assert_true();
    // -40% MS slow with no Warpath learned: 295 * 0.60 = 177 exact!
    s.observe(b).move_speed.assert_eq(fx(177));

    // t=0.25s (before 0.5s delay): 0 damage.
    s.advance(250.ms());
    s.observe_damage_since(m0, behind_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);

    // t=0.75s (after spray 1 at 0.5s).
    s.advance(500.ms());
    s.observe_damage_since(m0, behind_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data("Scepter spray 1 on rear Pudge", 70..=70));

    // t=1.55s (after sprays 1..=3).
    s.advance(800.ms());
    s.observe_damage_since(m0, behind_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data("Scepter sprays 1..=3 cumulative", 283..=283));

    // t=2.6s (after all 5 sprays): Disarm cleared, side & front took 0.
    s.advance(1.05.s());
    s.observe(b).disarmed.assert_false();
    s.observe(b).move_speed.assert_eq(fx(295));
    s.observe_damage_since(m0, behind_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data("Scepter all 5 sprays cumulative", 594..=594));
    s.observe_damage_since(m0, side_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);
    s.observe_damage_since(m0, front_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);
}

#[test]
fn bristleback_scepter_barrage_grants_warpath_per_spray_not_on_cast() {
    // Control: L18 Bristleback starts at 106 attack damage and 295 MS.
    // On Scepter cast (before spray 1) it stays at 106 dmg / 177 MS (0 Warpath);
    // after all 5 sprays it has 5 Warpath stacks (106 + 5*20 = 206 dmg).
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4), (Ab::WARPATH, 3)])
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(20)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.observe(b).attack_damage.assert_eq(106);
    s.observe(b).move_speed.assert_eq(fx(295));

    s.hero(b)
        .cast_on(Ab::BRISTLEBACK, arena_east(300))
        .until_cast();
    s.observe(b).disarmed.assert_true();
    s.observe(b).attack_damage.assert_eq(106);
    s.observe(b).move_speed.assert_eq(fx(177));

    s.advance(2.6.s());
    s.observe(b).disarmed.assert_false();
    s.observe(b).attack_damage.assert_eq(206);
    let _ = foe;
}

#[test]
fn bristleback_scepter_barrage_stun_dispel_death_and_backpack_swap() {
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4)])
            .items([item("item_ultimate_scepter")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(20)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Stunned mid-barrage & Basic Dispel: barrage continues firing.
    let m1 = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::BRISTLEBACK, arena_east(300))
        .until_cast();
    s.advance(200.ms());
    s.hero(b).stun_self(1.5.s());
    s.basic_dispel_buffs_on(foe, b);
    s.advance(2.4.s());
    s.observe_damage_since(m1, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data(
            "Scepter barrage 5 sprays persist through stun + basic dispel",
            594..=594,
        ));

    // 2. Backpacking Scepter prevents casting Bristleback active.
    s.advance(17.s());
    s.hero(b).refresh_hero(true, true);
    s.hero(b)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.advance(100.ms());
    s.hero(b)
        .try_cast_on(Ab::BRISTLEBACK, arena_east(300))
        .expect_any_rejected();

    // 3. Move Scepter back, cast, die after spray 1 -> remaining sprays cancelled.
    s.hero(b)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<0>());
    s.advance(6.2.s());
    let m2 = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::BRISTLEBACK, arena_east(300))
        .until_cast();
    s.advance(750.ms());
    s.hero(b).suicide();
    s.wait_death(b);
    s.advance(2.s());
    s.observe_damage_since(m2, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data(
            "Death after spray 1 cancels sprays 2..=5",
            70..=70,
        ));
}

#[test]
fn bristleback_scepter_barrage_buff_ends_after_fifth_spray() {
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4)])
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(20)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(b)
        .cast_on(Ab::BRISTLEBACK, arena_east(300))
        .until_cast();
    // At +1.0s Bristleback is disarmed and slowed -40% (295 -> 177 MS) during the barrage.
    s.advance(1.0.s());
    s.observe(b).disarmed.assert_true();
    s.observe(b).move_speed.assert_eq(fx(177));

    // After the 5th spray (~2.1s), the active barrage buff has already ended in Dota 7.42a.
    s.advance(1.30.s());
    s.observe(b).disarmed.assert_false();
    s.observe(b).move_speed.assert_eq(fx(295));
    let _ = foe;
}

#[test]
fn bristleback_scepter_barrage_spins_with_euls_cyclone() {
    let (mut s, [b, foe_east, foe_west, lion]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4)])
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(20)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(-300)
            .level(20)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(0, 250)
            .level(10)
            .item("item_cyclone")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: un-cycloned Scepter barrage aimed east hits foe_east for all 5 sprays (594) and misses foe_west (0).
    let m_ctrl = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::BRISTLEBACK, arena_east(300))
        .until_cast();
    s.advance(2.6.s());
    s.observe_damage_since(m_ctrl, foe_east)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data(
            "un-cycloned Scepter barrage hits east foe",
            590..=600,
        ));
    s.observe_damage_since(m_ctrl, foe_west)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);

    // Wait for stacks to expire, cast Scepter barrage east, then Eul's Cyclone Bristleback at +0.1s.
    // Live Dota 7029 spins Bristleback while cycloned so cones sweep onto foe_west and miss east sprays.
    s.advance(15.s());
    s.hero(b).refresh_hero(true, true);
    s.advance(100.ms());
    let m_cyc = s.checkpoint();
    s.hero(b)
        .cast_on(Ab::BRISTLEBACK, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    s.hero(lion).use_item_on("item_cyclone", b).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m_cyc, foe_east)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data(
            "Cycloned spinning barrage hits east foe with fewer sprays (live 70, not 594)",
            60..=260,
        ));
    s.observe_damage_since(m_cyc, foe_west)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data(
            "Cycloned spinning barrage may sweep onto west foe depending on spin phase (0..=260)",
            0..=260,
        ));
}

#[test]
fn bristleback_scepter_barrage_zero_quill_and_voodoo_mask_lifesteal() {
    let (mut s, [b_zero, b_life, foe_zero, foe_life]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .skills(&[(Ab::BRISTLEBACK, 4)])
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::BRISTLEBACK)
            .offset(0, 500)
            .level(18)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4)])
            .items([item("item_ultimate_scepter"), item("item_voodoo_mask")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .level(20)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .offset(300, 500)
            .level(20)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 0 points in Quill Spray -> Scepter barrage deals 0 damage.
    let m0 = s.checkpoint();
    s.hero(b_zero)
        .cast_on(Ab::BRISTLEBACK, arena_east(300))
        .until_cast();
    s.advance(2.6.s());
    s.observe_damage_since(m0, foe_zero)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);

    // Voodoo Mask spell-lifesteals off Scepter barrage sprays.
    s.set_hp(b_life, 1000);
    let m1 = s.checkpoint();
    s.hero(b_life)
        .cast_on(Ab::BRISTLEBACK, dotaoss_testkit::arena_offset(300, 500))
        .until_cast();
    s.advance(2.6.s());
    s.observe_damage_since(m1, foe_life)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data("Scepter barrage deals 594 dmg", 590..=600));
    // 594 * 10% Voodoo Mask spell lifesteal (~59 HP) + ~20 base regen over 2.6s -> ~1075..=1120 HP.
    s.observe(b_life).hp.assert_in(Interval::data(
        "Voodoo Mask spell lifesteals off Scepter barrage",
        1060..=1125,
    ));
}

#[test]
fn bristleback_passive_ignores_rear_damage_absorbed_by_pipe_barrier() {
    let (mut s, [b, lina]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4)])
            .item("item_pipe")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(18)
            .skills(&[(Ab::LAGUNA_BLADE, 3)])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(b).face_toward(arena_east(-300));
    s.hero(b).use_item("item_pipe").until_cast();
    let m = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, b).until_cast();
    s.advance(500.ms());
    // Rear Laguna (~382 magic dmg after 40% rear reduction & 25% MR) is fully absorbed by Pipe
    // barrier (425) -> 0 health lost -> does NOT trigger passive Quill Spray.
    s.observe_damage_since(m, lina)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Bristleback's Scepter barrage lets its quills out of a hexed Bristleback"]
fn bristleback_barrage_lets_no_quills_out_while_he_is_hexed() {
    let (mut s, [bristleback, lina]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(20)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::BRISTLEBACK, 4), (Ab::WARPATH, 3)])
            .scepter(),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(20)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(bristleback).refresh_hero(true, true);
    s.advance(200.ms());
    s.observe(bristleback).attack_damage.assert_eq(112);
    let cast = s.checkpoint();
    s.hero(bristleback)
        .cast_on(Ab::BRISTLEBACK, arena_east(300))
        .until_cast();
    // Two of the five sprays are out by now, 0.5 s and 0.9 s from the cast.
    s.advance(1.1.s());
    s.hero(bristleback).hex(3.s());
    s.advance(2.s());
    s.observe_damage_since(cast, lina)
        .by_ability(Ab::QUILL_SPRAY)
        .assert_eq(136);
    // A stack of Warpath, 20 damage, for each spray.
    s.observe(bristleback).attack_damage.assert_eq(152);
}

/// A Bristleback half a second into the barrage of his Scepter, with his back to Lina.
fn bristleback_in_his_barrage() -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [bristleback, lina]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(20)
            .skills(&[
                (Ab::VISCOUS_NASAL_GOO, 4),
                (Ab::QUILL_SPRAY, 4),
                (Ab::BRISTLEBACK, 4),
            ])
            .scepter()
            .item("item_blink"),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(20)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(bristleback).refresh_hero(true, true);
    s.advance(200.ms());
    s.hero(bristleback)
        .cast_on(Ab::BRISTLEBACK, arena_east(300))
        .until_cast();
    s.advance(600.ms());
    (s, [bristleback, lina])
}

#[test]
#[ignore = "pv3 RED: A blink to the side waits for the barrage to end"]
fn bristleback_blinks_to_his_side_during_his_barrage() {
    let (mut s, [bristleback, _lina]) = bristleback_in_his_barrage();
    s.hero(bristleback)
        .use_item_on("item_blink", arena_offset(0, 300));
    s.advance(300.ms());
    s.observe(bristleback).pos.assert_within(
        arena_offset(0, 300),
        Interval::data("where he blinked", Fixed::ZERO..=Fixed::from_int(5)),
    );
}

#[test]
#[ignore = "pv3 RED: Nasal Goo at the enemy behind him waits for the barrage to end"]
fn bristleback_spits_goo_at_the_enemy_behind_him_during_his_barrage() {
    let (mut s, [bristleback, lina]) = bristleback_in_his_barrage();
    s.hero(bristleback).cast_on(Ab::VISCOUS_NASAL_GOO, lina);
    s.advance(800.ms());
    s.observe(lina)
        .has_effect(Ef::BRISTLEBACK_VISCOUS_NASAL_GOO)
        .assert_true();
}
