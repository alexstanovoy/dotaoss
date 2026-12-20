//! Base stats, per-level growth, stat talents, and Prickly innate for Bristleback (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, item,
};

use super::{bb_passive_vs, face_permanently, fx};

#[test]
fn bristleback_base_stats_level_1_growth_and_stat_talents() {
    // Build 7029: STR primary, STR 22 (+2.8), AGI 17 (+1.8), INT 15 (+2.8),
    // armor 1.0, damage 34..=40 (+22 STR -> avg 59), MS 295, HP 640, Mana 255,
    // base HP regen 1.0 (+0.1/STR), base Mana regen 0.4 (+0.05/INT).
    let (mut s, [b, _]) = bb_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(b).max_hp.assert_eq(640);
    s.observe(b).max_mana.assert_eq(255);
    s.observe(b).move_speed.assert_eq(fx(295));
    s.observe(b).attack_damage.assert_eq(59);
    s.observe(b)
        .armor
        .assert_ratio(23, 6, "L1 Bristleback armor 1 + 17/6");

    // Level 2: STR 24.8 (floor 24 -> 680 HP, 61 dmg), INT 17.8 (floor 17 -> 279 mana).
    s.hero(b).level(2);
    s.observe(b).max_hp.assert_eq(680);
    s.observe(b).max_mana.assert_eq(279);
    s.observe(b).attack_damage.assert_eq(61);

    // Level 10: STR 47.2 (47 -> 1140 HP, 84 dmg), INT 40.2 (40 -> 555 mana).
    s.hero(b).level(10);
    s.observe(b).max_hp.assert_eq(1140);
    s.observe(b).max_mana.assert_eq(555);
    s.observe(b).attack_damage.assert_eq(84);

    // L10 base mana regen 2.41/s -> 4s = ~9.64; L10L (+1.5) -> 3.91/s -> 4s = ~15.64.
    s.set_mana(b, 100);
    s.advance(4.s());
    s.observe(b)
        .mana
        .assert_in(Interval::data("L10 base mana regen 2.41/s * 4s", 109..=111));

    s.hero(b).talent("special_bonus_mp_regen_150");
    s.set_mana(b, 100);
    s.advance(4.s());
    s.observe(b).mana.assert_in(Interval::data(
        "L10L (+1.5) mana regen 3.91/s * 4s",
        115..=117,
    ));

    // Level 20: STR 75.2 (75 -> 1700 HP, 112 dmg), HP regen 8.52/s -> 4s = ~34; L20R (+25) -> ~134.
    s.hero(b).level(20);
    s.observe(b).max_hp.assert_eq(1700);
    s.observe(b).attack_damage.assert_eq(112);

    s.set_hp(b, 500);
    let hp_base = s.observe(b).hp;
    s.advance(4.s());
    (s.observe(b).hp - hp_base).assert_in(Interval::data("L20 base HP regen 8.52/s * 4s", 33..=36));

    s.hero(b).talent("special_bonus_hp_regen_25");
    s.set_hp(b, 500);
    let hp_tal = s.observe(b).hp;
    s.advance(4.s());
    (s.observe(b).hp - hp_tal).assert_in(Interval::data(
        "L20R (+25) HP regen 33.52/s * 4s",
        133..=136,
    ));

    // Level 30: STR 103.2 (103 -> 2260 HP, 140 dmg), INT 96.2 (96 -> 1227 mana).
    s.hero(b).level(30);
    s.observe(b).max_hp.assert_eq(2260);
    s.observe(b).max_mana.assert_eq(1227);
    s.observe(b).attack_damage.assert_eq(140);
}

#[test]
fn bristleback_l10r_attack_speed_talent_increases_attack_cadence() {
    // L10 BB attack roll 81..=87 vs L1 Lion (armor 3.0, mult 100/118 = 0.8475): 69..=74/hit.
    // BAT 1.8, AS 133.2 -> 1.351s/atk (3 hits in 3.9s = 205..=225);
    // L10R (+25 AS -> 158.2) -> 1.138s/atk (4 hits in 3.9s = 274..=298).
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(120)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m0 = s.checkpoint();
    s.hero(b).attack(foe);
    s.advance(3.9.s());
    s.hero(b).hold();
    s.observe_damage_since(m0, foe)
        .by_attack()
        .assert_in(Interval::data(
            "L10 Bristleback 3 attacks in 3.9s (69..=74/hit vs L1 Lion)",
            205..=225,
        ));

    s.hero(b).talent("special_bonus_attack_speed_25");
    s.advance(1.5.s());
    let m1 = s.checkpoint();
    s.hero(b).attack(foe);
    s.advance(3.9.s());
    s.hero(b).hold();
    s.observe_damage_since(m1, foe)
        .by_attack()
        .assert_in(Interval::data(
            "L10R (+25 AS) Bristleback 4 attacks in 3.9s (69..=74/hit vs L1 Lion)",
            274..=298,
        ));
}

#[test]
#[ignore = "pv3 RED: Q16.16 stores 2.8 STR / 1.8 AGI gains slightly low, so L21 Bristleback gets 114 attack damage and 9.83328 armor instead of live Dota 7029's 115 damage and 9.83333 armor"]
fn bristleback_exact_integer_growth_at_l21() {
    // Controls at L1 (59 dmg) and L10 (84 dmg) pass in both engines.
    // At L21: STR = 22 + 20*2.8 = 78.0 -> 1760 HP, 115 dmg; AGI = 53.0 -> 59/6 (9.83333) armor.
    let (mut s, [b, _]) = bb_passive_vs(HeroId::LION, 900, 1, &[]);
    s.observe(b).max_hp.assert_eq(640);
    s.observe(b).attack_damage.assert_eq(59);
    s.hero(b).level(10);
    s.observe(b).max_hp.assert_eq(1140);
    s.observe(b).attack_damage.assert_eq(84);

    s.hero(b).level(21);
    s.observe(b).max_hp.assert_eq(1760);
    s.observe(b).max_mana.assert_eq(927);
    // Exact: the oracle's whole-point slack would also accept dotaoss's 114.
    s.observe(b).attack_damage.assert_in(Interval::exact(115));
    s.observe(b)
        .armor
        .assert_ratio(59, 6, "L21 Bristleback armor 1 + 53/6");
}

#[test]
fn bristleback_prickly_innate_level_scaling_and_break_on_hero() {
    // Prickly (innate, level 1 at spawn): amps damage & debuff duration dealt to enemies in the
    // 110 deg rear/side half-angle behind Bristleback by 5% + 0.5%*hero_level. Break disables.
    // Dire L1 Lion (armor 3.0, mult 100/118 = 0.847458), Quill Spray R4 (85 phys):
    //   Front:       85 * 0.847458 = 72.03 -> 73
    //   L1 Rear:     85 * 1.055 * 0.847458 = 76.00 -> 76
    //   L25 Broken:  73
    // The L25 rear value (85) is pinned by `bristleback_prickly_amp_is_not_truncated_before_armor`.
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(1)
            .skills(&[(Ab::QUILL_SPRAY, 4)])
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

    s.observe(b).ability(Ab::PRICKLY).level.assert_eq(1);

    // 1. Front facing east: unamped 73.
    face_permanently(&mut s, b, ARENA_WEST, arena_east(200));
    let mf = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(250.ms());
    s.observe_damage_since(mf, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(73);

    // 2. Rear facing west at L1 (+5.5%): 76.
    s.advance(14.5.s());
    face_permanently(&mut s, b, ARENA_WEST, arena_east(-250));
    s.hero(b).refresh_hero(true, true);
    let mr1 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(250.ms());
    s.observe_damage_since(mr1, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(76);

    // 3. Break disables Prickly at L25 -> back to 73.
    s.advance(15.5.s());
    s.hero(b)
        .level(25)
        .refresh_hero(true, true)
        .break_passives(4.s());
    s.advance(100.ms());
    let mb = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(250.ms());
    s.observe_damage_since(mb, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(73);
}

#[test]
#[ignore = "pv3 RED: amplify_prickly truncates the amplified damage to whole points before armor, so L25 rear R4 Quill Spray deals 84 (and 142 through 2 Goo stacks + Kaya) instead of live Dota 7029's 85 (143)"]
fn bristleback_prickly_amp_is_not_truncated_before_armor() {
    // L25 Prickly = +17.5%: R4 Quill Spray 85 * 1.175 = 99.875 before armor. Live Dota 7029 keeps the
    // fraction through armor (L1 Lion: 85; Lion at -9 armor with Kaya: 143); dotaoss drops it first (84, 142).
    // Controls in both engines, where the fraction does not cross a whole point: front 73, L1 rear 76.
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(1)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::VISCOUS_NASAL_GOO, 4)])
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

    face_permanently(&mut s, b, ARENA_WEST, arena_east(200));
    let mf = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(250.ms());
    s.observe_damage_since(mf, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(73);

    s.advance(14.5.s());
    face_permanently(&mut s, b, ARENA_WEST, arena_east(-250));
    s.hero(b).refresh_hero(true, true);
    let mr1 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(250.ms());
    s.observe_damage_since(mr1, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(76);

    // L25 rear: exact, because the oracle's half-point slack would also accept dotaoss's 84.
    s.advance(15.5.s());
    s.hero(b).level(25).refresh_hero(true, true);
    let mr25 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(250.ms());
    s.observe_damage_since(mr25, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::exact(85));

    // 2 R4 Goo stacks (armor 3 - 12 = -9) + Kaya (+8% spell amp), L25 rear: 143 on live Dota 7029.
    s.advance(15.s());
    s.hero(b).item(ItemId::KAYA);
    face_permanently(&mut s, b, ARENA_WEST, arena_east(200));
    for _ in 0..2 {
        s.hero(b).refresh_hero(true, true);
        s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
        s.advance(350.ms());
    }
    s.observe(foe).armor.assert_eq(fx(-9));
    face_permanently(&mut s, b, ARENA_WEST, arena_east(-250));
    s.hero(b).refresh_hero(true, true);
    let mk = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(mk, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::exact(143));
}

#[test]
#[ignore = "pv3 RED: Prickly excludes creeps in dotaoss (hitting.rs checks UnitKind::Hero), but live Dota 7029 amplifies rear creep damage (76 front -> 81 L1 rear -> 90 L25 rear vs dotaoss 76)"]
fn bristleback_prickly_amplifies_creeps_too() {
    // In-test control passing in both engines: facing east (front), Dire melee creep (armor 2,
    // mult 0.8929) takes 76 from Quill Spray R4.
    // Facing west (rear) at L25 (+17.5%): live Dota 7029 deals 90 (85 * 1.175 * 0.8929 = 89.2 -> 90);
    // dotaoss restricts Prickly to UnitKind::Hero and deals unamped 76.
    let (mut s, [b, _]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(25)
            .skills(&[(Ab::QUILL_SPRAY, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(900).held().no_auto_attack(),
    ])
    .build();

    let creep = s.spawn_demo_melee_creep(b, Team::Dire, arena_east(250));
    s.unit(creep).hold();

    // Control (front): 76 in both engines.
    face_permanently(&mut s, b, ARENA_WEST, arena_east(250));
    let mf = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(250.ms());
    s.observe_damage_since(mf, creep)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(76);

    // Rear at L25: 90 in live Dota 7029 (dotaoss deals 76).
    s.advance(14.5.s());
    face_permanently(&mut s, b, ARENA_WEST, arena_east(-250));
    s.hero(b).refresh_hero(true, true);
    let mr = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(250.ms());
    s.observe_damage_since(mr, creep)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(90);
}

#[test]
fn bristleback_prickly_angle_110_deg_boundary_and_debuff_duration_amp() {
    // Prickly cone: 110 deg half-angle from rear = 70 deg half-angle from front excluded.
    // Facing east (+X), radius 200u:
    //   - 60 deg from front: (100, 173) -> OUTSIDE Prickly (unamped 73, 14.0s stack)
    //   - 80 deg from front (100 deg from rear): (35, -197) -> INSIDE Prickly
    //     (L1 +5.5%: 85 * 1.055 -> 76, 14.0s * 1.055 = 14.77s stack).
    // L1 keeps both engines exact; the L25 amp is pinned by `bristleback_prickly_amp_is_not_truncated_before_armor`.
    let (mut s, [b, front_foe, side_foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(1)
            .skills(&[(Ab::QUILL_SPRAY, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(100, 173))
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .at(arena_offset(35, -197))
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    face_permanently(&mut s, b, ARENA_WEST, arena_east(300));
    let m0 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m0, front_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(73);
    s.observe_damage_since(m0, side_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(76);

    // Debuff duration: at t=14.4s front_foe (14.0s) expired, side_foe (14.77s) still active.
    s.advance(14.2.s());
    s.observe(front_foe)
        .has_effect(Ef::BRISTLEBACK_QUILL_SPRAY)
        .assert_false();
    s.observe(side_foe)
        .has_effect(Ef::BRISTLEBACK_QUILL_SPRAY)
        .assert_true();

    // At t=15.1s side_foe amplified stack has expired.
    s.advance(700.ms());
    s.observe(side_foe)
        .has_effect(Ef::BRISTLEBACK_QUILL_SPRAY)
        .assert_false();
}

#[test]
fn bristleback_prickly_vs_bkb_with_permanent_rear_facing() {
    // Verify whether Prickly amplifies Quill Spray against a BKB'd enemy hero when Bristleback
    // permanently faces away (no SetForwardVector yaw snap-back confound).
    // L1 Prickly (+5.5%): 85 * 1.055 -> 76 in both engines (physical Quill Spray ignores BKB).
    let (mut s, [b, non_bkb, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(1)
            .skills(&[(Ab::QUILL_SPRAY, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    face_permanently(&mut s, b, ARENA_WEST, arena_east(-250));
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.observe(bkb_foe).debuff_immune.assert_true();

    let m0 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(250.ms());
    // Control: non-BKB rear target takes Prickly-amped Quill Spray.
    s.observe_damage_since(m0, non_bkb)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(76);
    // BKB does not block Prickly's amp on physical Quill Spray (unamped would be 73).
    s.observe_damage_since(m0, bkb_foe)
        .by(Ab::QUILL_SPRAY)
        .assert_eq(76);
}
