//! Exort invoked spells: Chaos Meteor, Sun Strike, Forge Spirit / Melting Strike,
//! Ice Wall, Deafening Blast, plus owner-death persistence across delayed/moving spells.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, arena_east,
    arena_offset,
};

use super::{E, FORGED_SPIRIT_KEY, Q, W, fx, invoke_orbs, invoker_passive_vs};
use dotaoss_scenarios::helpers::fountain;

#[test]
fn invoker_chaos_meteor_delay_roll_burn_stacks_dispel_and_aoe() {
    // Chaos Meteor (EEW): 200 mana, 50s CD, 1.3s land delay, 275 AoE (+60 Gleipnir -> 335).
    // L1 Sven MR = 27.0% -> 0.73x damage mult.
    // E8/W8: 195 * 0.73 = 142.35 (142..=143) main per 0.5s, 40 * 0.73 = 29.2/s burn x 3s (87..=90), Basic dispellable.
    let (mut s, [inv, foe]) = invoker_passive_vs(HeroId::SVEN, 300, 25, &[(Q, 8), (W, 8), (E, 8)]);
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::LOTUS_ORB);
    invoke_orbs(&mut s, inv, [E, E, W]);

    s.set_mana(inv, 400);
    let m0 = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::CHAOS_METEOR, arena_east(300))
        .until_cast();
    s.observe(inv).mana.assert_in(Interval::data(
        "Chaos Meteor costs 200 mana (400 -> ~200)",
        198..=205,
    ));
    s.observe(inv)
        .ability(Ab::CHAOS_METEOR)
        .cooldown
        .assert_in(Interval::data(
            "Chaos Meteor CD = 50s",
            49750.ms()..=50050.ms(),
        ));

    s.advance(1.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::CHAOS_METEOR)
        .assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::CHAOS_METEOR_BURN)
        .assert_false();

    s.advance(500.ms());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::CHAOS_METEOR)
        .assert_in(Interval::data(
            "1st Meteor contact 195 * 0.73 = 142.35",
            142..=143,
        ));
    s.observe(foe)
        .has_effect(Ef::CHAOS_METEOR_BURN)
        .assert_true();

    // Teleport foe far away after 1 contact so only the 1 burn stack ticks for 3s (3 * 29.2 = 87.6).
    s.hero(foe).at(arena_offset(0, 2000)).hold();
    let m_burn = s.checkpoint();
    s.advance(3.3.s());
    s.observe(foe)
        .has_effect(Ef::CHAOS_METEOR_BURN)
        .assert_false();
    s.observe_damage_since(m_burn, foe)
        .by_ability(Ab::CHAOS_METEOR)
        .assert_in(Interval::data("3 burn ticks of 40 * 0.73 = 29.2", 87..=90));

    // Basic dispel (Lotus self-cast) removes burn immediately -> 0 further burn damage.
    s.hero(inv).refresh_hero(true, true);
    s.hero(foe).at(arena_east(300)).hold();
    s.hero(inv)
        .cast_on(Ab::CHAOS_METEOR, arena_east(300))
        .until_cast();
    s.advance(1.5.s());
    s.observe(foe)
        .has_effect(Ef::CHAOS_METEOR_BURN)
        .assert_true();
    s.hero(foe)
        .at(arena_offset(0, 2000))
        .hold()
        .use_item_on(ItemId::LOTUS_ORB, foe)
        .until_cast();
    s.observe(foe)
        .has_effect(Ef::CHAOS_METEOR_BURN)
        .assert_false();
    let m_after_disp = s.checkpoint();
    s.advance(2.s());
    s.observe_damage_since(m_after_disp, foe)
        .by_ability(Ab::CHAOS_METEOR)
        .assert_eq(0);

    // Gleipnir (+60 AoE) widens Meteor radius from 275 to 335 (+24 hull = 359): target 320u south is hit!
    s.hero(inv).item("item_gungir").refresh_hero(true, true);
    s.hero(foe).at(arena_offset(400, -320)).hold();
    let m_aoe = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::CHAOS_METEOR, arena_east(400))
        .until_cast();
    s.advance(1.6.s());
    s.observe_damage_since(m_aoe, foe)
        .by_ability(Ab::CHAOS_METEOR)
        .assert_in(Interval::data(
            "Gleipnir-widened Meteor hits at 320u",
            142..=143,
        ));
}

#[test]
fn invoker_chaos_meteor_kaya_amps_burn_dot_and_bkb_takes_reduced_magic_damage() {
    // 1. Kaya (+6% spell amp) amps BOTH main impact (195*1.06*0.73 = 150.89 -> 150..=151)
    //    AND burn DoT (3 * 40*1.06*0.73 = 92.86 -> 92..=96).
    // 2. BKB (Debuff Immunity + 60% MR -> 0.292x): 195*1.06*0.292 = 60.36 -> 60..=61.
    let (mut s, [inv, foe_kaya, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 8), (W, 8), (E, 8)])
            .item("item_kaya"),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(350, 100)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [E, E, W]);

    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    let m_hit = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::CHAOS_METEOR, arena_east(350))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m_hit, foe_kaya)
        .by_ability(Ab::CHAOS_METEOR)
        .assert_in(Interval::data("Meteor main + Kaya = 150.89", 150..=151));
    s.observe_damage_since(m_hit, foe_bkb)
        .by_ability(Ab::CHAOS_METEOR)
        .assert_in(Interval::data("Meteor main vs BKB + Kaya = 60.36", 60..=61));

    s.hero(foe_kaya).at(arena_offset(0, 2000)).hold();
    let m_burn = s.checkpoint();
    s.advance(3.3.s());
    s.observe_damage_since(m_burn, foe_kaya)
        .by_ability(Ab::CHAOS_METEOR)
        .assert_in(Interval::data(
            "3 Meteor burn ticks + Kaya = 92.86",
            92..=96,
        ));
}

#[test]
fn invoker_chaos_meteor_l25l_extra_meteors_geometry() {
    // L25L (`TalentSlot::of::<6>()`): +2 Chaos Meteors hit both center target and flanking target at offset(450, -350).
    let (mut s, [inv, foe_center, foe_side]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 8), (W, 8), (E, 8)])
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(450, -350)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [E, E, W]);

    let m = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::CHAOS_METEOR, arena_east(400))
        .until_cast();
    s.advance(2.2.s());
    s.observe(foe_center)
        .has_effect(Ef::CHAOS_METEOR_BURN)
        .assert_true();
    s.observe(foe_side)
        .has_effect(Ef::CHAOS_METEOR_BURN)
        .assert_true();
    s.observe_damage_since(m, foe_side)
        .by_ability(Ab::CHAOS_METEOR)
        .assert_in(Interval::data(
            "Side meteor hits flanking target",
            140..=500,
        ));
}

#[test]
fn invoker_sun_strike_rank_scaling_global_split_bkb_kaya_and_aoe() {
    // Sun Strike (EEE): 175 mana, 23s CD, 1.7s delay, global, 175 AoE (+60 Gleipnir -> 235), Pure, pierces BKB.
    // E1: 175 Pure. E8: 455 Pure (+Kaya 6% -> 482.3 -> 482..=483). Splits 455/2 = 227..=228 across 2 heroes.
    let (mut s, [inv, f1, f2]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 1), (W, 1), (E, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(1100)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE)
            .level(1)
            .east(1550)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [E, E, E]);

    s.set_mana(inv, 400);
    s.hero(f1).use_item("item_black_king_bar").until_cast();
    let m1 = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::SUN_STRIKE, arena_east(1100))
        .until_cast();
    s.observe(inv).mana.assert_in(Interval::data(
        "Sun Strike costs 175 mana (400 -> ~225)",
        223..=230,
    ));
    s.observe(inv)
        .ability(Ab::SUN_STRIKE)
        .cooldown
        .assert_in(Interval::data(
            "Sun Strike CD = 23s",
            22750.ms()..=23050.ms(),
        ));
    s.advance(1.4.s());
    s.observe_damage_since(m1, f1)
        .by_ability(Ab::SUN_STRIKE)
        .assert_eq(0);
    s.advance(500.ms());
    s.observe_damage_since(m1, f1)
        .by_ability(Ab::SUN_STRIKE)
        .assert_eq(175);

    // E8 + Kaya (+6%): 455 * 1.06 = 482.3 (482..=483) Pure solo.
    s.hero(inv)
        .skills(&[(E, 7)])
        .item("item_kaya")
        .refresh_hero(true, true);
    let m8 = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::SUN_STRIKE, arena_east(1100))
        .until_cast();
    s.advance(1.9.s());
    s.observe_damage_since(m8, f1)
        .by_ability(Ab::SUN_STRIKE)
        .assert_in(Interval::data(
            "E8 Sun Strike + Kaya = 482.3 Pure",
            482..=483,
        ));

    // E8 split across 2 heroes along clear y=5000 corridor: 455 / 2 = 227.5 -> 227..=228 each.
    s.hero(inv)
        .drop_item("item_kaya", ARENA_WEST)
        .refresh_hero(true, true);
    s.hero(f2).at(arena_east(1180)).hold();
    let m_split = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::SUN_STRIKE, arena_east(1100))
        .until_cast();
    s.advance(1.9.s());
    s.observe_damage_since(m_split, f1)
        .by_ability(Ab::SUN_STRIKE)
        .assert_in(Interval::data(
            "E8 Sun Strike split 455/2 = 227.5",
            227..=228,
        ));
    s.observe_damage_since(m_split, f2)
        .by_ability(Ab::SUN_STRIKE)
        .assert_in(Interval::data(
            "E8 Sun Strike split 455/2 = 227.5",
            227..=228,
        ));

    // Gleipnir (+60 AoE) widens Sun Strike from 175 to 235 (+24 hull = 259): f2 at 220u from center is hit!
    s.hero(inv).item("item_gungir").refresh_hero(true, true);
    s.hero(f2).at(arena_east(1320)).hold();
    s.hero(f1).at(arena_east(1600)).hold();
    let m_aoe = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::SUN_STRIKE, arena_east(1100))
        .until_cast();
    s.advance(1.9.s());
    s.observe_damage_since(m_aoe, f2)
        .by_ability(Ab::SUN_STRIKE)
        .assert_eq(455);
}

#[test]
fn invoker_sun_strike_splits_with_creeps_and_kills_remote_neutral() {
    // 1. Sun Strike splits damage evenly between a hero and a lane creep in its AoE (455/2 = 227..=228).
    // 2. Global Sun Strike kills an isolated neutral Kobold at east(1550) (outside 1500 XP radius).
    let (mut s, [inv, foe]) = invoker_passive_vs(HeroId::SVEN, 1100, 18, &[(Q, 8), (W, 8), (E, 8)]);
    s.hero(foe).item(ItemId::HEART);
    invoke_orbs(&mut s, inv, [E, E, E]);

    let creep = s.spawn_demo_melee_creep(inv, Team::Dire, arena_east(1180));
    s.unit(creep).root_self(10.s()).hold().at(arena_east(1180));

    let m = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::SUN_STRIKE, arena_east(1100))
        .until_cast();
    s.advance(1.9.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SUN_STRIKE)
        .assert_in(Interval::data(
            "Sun Strike splits with creep (455/2)",
            227..=228,
        ));

    s.hero(inv).refresh_hero(true, true);
    let kobold = s.spawn_demo_neutral_at(inv, NeutralKind::Kobold, arena_east(1550));
    s.unit(kobold).root_self(10.s()).hold().at(arena_east(1550));
    s.hero(inv)
        .cast_on(Ab::SUN_STRIKE, arena_east(1550))
        .until_cast();
    s.advance(1.9.s());
    s.observe(kobold).alive.assert_false();
}

#[test]
fn invoker_forge_spirit_counts_stats_and_recast_replaces_old_spirits() {
    // Forge Spirit (EEQ): 75 mana, 27s CD.
    // Count = min(extra_spirit_count_quas, extra_spirit_count_exort): 1 at Q1/E1, 2 at Q4/E4, 3 at Q8/E8.
    // Stats: HP 300..1000 (Quas), dmg 20..90 (Exort), armor 0..7 (Exort), MS 320.
    // Recasting replaces existing spirits.
    let (mut s, [inv, _]) = invoker_passive_vs(HeroId::SVEN, 900, 25, &[(Q, 1), (W, 1), (E, 1)]);
    invoke_orbs(&mut s, inv, [E, E, Q]);

    s.set_mana(inv, 400);
    s.hero(inv).cast(Ab::FORGE_SPIRIT).until_cast();
    s.observe(inv).mana.assert_in(Interval::data(
        "Forge Spirit costs 75 mana (400 -> ~325)",
        323..=330,
    ));
    s.observe(inv)
        .ability(Ab::FORGE_SPIRIT)
        .cooldown
        .assert_in(Interval::data(
            "Forge Spirit CD = 27s",
            26750.ms()..=27050.ms(),
        ));
    let sp1 = s.summoned(inv, Ab::FORGE_SPIRIT, FORGED_SPIRIT_KEY, 0);
    s.observe(sp1).max_hp.assert_eq(300);
    s.observe(sp1).attack_damage.assert_eq(20);
    s.observe(sp1).armor.assert_eq(fx(0));
    s.observe(sp1).move_speed.assert_eq(fx(320));

    // Q4/E4: recast replaces sp1 and spawns 2 spirits (HP 600, dmg 50, armor 3).
    s.hero(inv)
        .skills(&[(Q, 3), (E, 3)])
        .refresh_hero(true, true)
        .cast(Ab::FORGE_SPIRIT)
        .until_cast();
    s.advance(100.ms());
    s.observe(sp1).alive.assert_false();
    let sp2a = s.summoned(inv, Ab::FORGE_SPIRIT, FORGED_SPIRIT_KEY, 0);
    let sp2b = s.summoned(inv, Ab::FORGE_SPIRIT, FORGED_SPIRIT_KEY, 1);
    for sp in [sp2a, sp2b] {
        s.observe(sp).max_hp.assert_eq(600);
        s.observe(sp).attack_damage.assert_eq(50);
        s.observe(sp).armor.assert_eq(fx(3));
    }

    // Q8/E8: recast replaces sp2a/sp2b and spawns 3 spirits (HP 1000, dmg 90, armor 7).
    s.hero(inv)
        .skills(&[(Q, 4), (E, 4)])
        .refresh_hero(true, true)
        .cast(Ab::FORGE_SPIRIT)
        .until_cast();
    s.advance(100.ms());
    s.observe(sp2a).alive.assert_false();
    s.observe(sp2b).alive.assert_false();
    for i in 0..3u8 {
        let sp = s.summoned(inv, Ab::FORGE_SPIRIT, FORGED_SPIRIT_KEY, i);
        s.observe(sp).max_hp.assert_eq(1000);
        s.observe(sp).attack_damage.assert_eq(90);
        s.observe(sp).armor.assert_eq(fx(7));
    }
}

#[test]
fn invoker_forged_spirit_melting_strike_scaling_dispel_bkb_and_neutral() {
    // Melting Strike (Exort): -0.8 (E1) to -1.5 (E8) armor/hit, 5.0s duration, undispellable,
    // PIERCES BKB (verified on live Dota 7029), does NOT apply to neutral creeps (Ogre Mauler, base armor 1).
    // Note: Lotus Orb adds +10 armor to Sven (base 3.0 -> 13.0).
    let (mut s, [inv, foe]) = invoker_passive_vs(HeroId::SVEN, 400, 25, &[(Q, 1), (W, 1), (E, 1)]);
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::LOTUS_ORB)
        .item("item_black_king_bar");
    invoke_orbs(&mut s, inv, [E, E, Q]);

    s.observe(foe).armor.assert_eq(fx(13));
    s.hero(inv).cast(Ab::FORGE_SPIRIT).until_cast();
    let sp1 = s.summoned(inv, Ab::FORGE_SPIRIT, FORGED_SPIRIT_KEY, 0);
    s.unit(sp1)
        .at(arena_east(250))
        .hold()
        .attack(foe)
        .until_hit_on(foe);
    s.unit(sp1).stop();
    s.observe(foe).has_effect(Ef::MELTING_STRIKE).assert_true();
    s.observe(foe).armor.assert_in(Interval::data(
        "E1 Melting Strike: 13.0 - 0.8 = 12.2",
        Fixed::from_ratio(1218, 100)..=Fixed::from_ratio(1222, 100),
    ));

    // Basic dispel (Lotus self-cast) does NOT remove Melting Strike; expires after 5.0s.
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe).has_effect(Ef::MELTING_STRIKE).assert_true();
    s.advance(4.6.s());
    s.observe(foe).has_effect(Ef::MELTING_STRIKE).assert_true();
    s.advance(700.ms());
    s.observe(foe).has_effect(Ef::MELTING_STRIKE).assert_false();
    s.observe(foe).armor.assert_eq(fx(13));

    // Verified on live Dota 7029: under Debuff Immunity (BKB), Melting Strike places its debuff
    // dormant (present on target, but 0 armor reduction while BKB is active).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.unit(sp1).attack(foe).until_hit_on(foe);
    s.unit(sp1).stop();
    s.observe(foe).has_effect(Ef::MELTING_STRIKE).assert_true();
    s.observe(foe).armor.assert_eq(fx(13));

    // Does NOT melt neutral Ogre Mauler armor (base armor 1).
    let ogre = s.spawn_demo_neutral_at(inv, NeutralKind::OgreMauler, arena_offset(0, 260));
    s.unit(ogre)
        .root_self(10.s())
        .hold()
        .at(arena_offset(0, 260));
    s.observe(ogre).armor.assert_eq(fx(1));
    s.unit(sp1).at(arena_offset(0, 120)).hold().attack(ogre);
    s.advance(1.5.s());
    s.unit(sp1).stop();
    s.observe(ogre)
        .has_effect(Ef::MELTING_STRIKE)
        .assert_false();
    s.observe(ogre).armor.assert_eq(fx(1));
}

#[test]
fn invoker_forged_spirit_l20l_melting_strike_exact_quarter_armor_per_stack() {
    // Live Dota 7029 PASS: L20L (`TalentSlot::of::<4>()` +50% Forged Spirit armor reduction) at E8 (1.5 base)
    // removes -2.25 armor per hit -> 2 hits = -4.5 armor (Sven 3.0 -> -1.5).
    // In-test control (passes both): E8 without L20L removes -1.5/hit -> 2 hits = -3.0 (3.0 -> 0.0).
    let (mut s, [inv, foe_ctrl, foe_tal]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 1), (W, 1), (E, 8)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(350)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(350, 200)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [E, E, Q]);

    s.hero(inv).cast(Ab::FORGE_SPIRIT).until_cast();
    let sp0 = s.summoned(inv, Ab::FORGE_SPIRIT, FORGED_SPIRIT_KEY, 0);
    s.unit(sp0).at(arena_east(200)).hold();
    for _ in 0..2 {
        s.unit(sp0).attack(foe_ctrl).until_hit_on(foe_ctrl);
        s.unit(sp0).stop();
        s.advance(100.ms());
    }
    s.observe(foe_ctrl).armor.assert_eq(fx(0));

    s.hero(inv)
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true)
        .cast(Ab::FORGE_SPIRIT)
        .until_cast();
    let sp1 = s.summoned(inv, Ab::FORGE_SPIRIT, FORGED_SPIRIT_KEY, 0);
    s.unit(sp1).at(arena_offset(200, 200)).hold();
    for _ in 0..2 {
        s.unit(sp1).attack(foe_tal).until_hit_on(foe_tal);
        s.unit(sp1).stop();
        s.advance(100.ms());
    }
    s.observe(foe_tal).armor.assert_in(Interval::data(
        "E8 + L20L 2x Melting Strike: 3.0 - 4.5 = -1.5",
        Fixed::from_ratio(-155, 100)..=Fixed::from_ratio(-145, 100),
    ));
}

#[test]
fn invoker_ice_wall_scaling_l10r_slow_and_linger_duration() {
    // Ice Wall (QQE): 125 mana, 23s CD, 0.5s tick interval, placed 200u ahead, 2.0s slow linger.
    // Q1/E1: 3.0s dur, -30% slow (325 -> 227.5), 30 DPS (15 * 0.73 = 10.95/tick -> 2 ticks = 21..=24).
    // Q8/E8 + L10R (`TalentSlot::of::<1>()` +40 DPS = 112 DPS): 56 * 0.73 = 40.88/tick -> 3 ticks = 121..=126, 100 MS floor.
    let (mut s, [inv, foe]) = invoker_passive_vs(HeroId::SVEN, 200, 25, &[(Q, 1), (W, 1), (E, 1)]);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    invoke_orbs(&mut s, inv, [Q, Q, E]);

    s.hero(inv).face_toward(arena_east(200));
    s.set_mana(inv, 400);
    let m1 = s.checkpoint();
    s.hero(inv).cast(Ab::ICE_WALL).until_cast();
    s.observe(inv).mana.assert_in(Interval::data(
        "Ice Wall costs 125 mana (400 -> ~275)",
        273..=280,
    ));
    s.observe(inv)
        .ability(Ab::ICE_WALL)
        .cooldown
        .assert_in(Interval::data("Ice Wall CD = 23s", 22750.ms()..=23050.ms()));
    s.advance(600.ms());
    s.observe(foe).has_effect(Ef::ICE_WALL_SLOW).assert_true();
    s.observe(foe)
        .move_speed
        .assert_ratio(325 * 70, 100, "Q1 Ice Wall slow -30% (227.5)");
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::ICE_WALL)
        .assert_in(Interval::data(
            "Q1/E1 Ice Wall 2 pulses (2 * 10.95)",
            21..=24,
        ));

    // Move foe out of wall without dispelling -> slow lingers for 2.0s.
    s.hero(foe).at(arena_east(900)).hold();
    s.advance(1.6.s());
    s.observe(foe).has_effect(Ef::ICE_WALL_SLOW).assert_true();
    s.advance(700.ms());
    s.observe(foe).has_effect(Ef::ICE_WALL_SLOW).assert_false();

    // Q8/E8 + L10R (`TalentSlot::of::<1>()` +40 DPS -> 112 DPS = 56/0.5s = 40.88/tick), -135% slow -> 100 MS floor.
    s.advance(1.5.s());
    s.hero(inv)
        .skills(&[(Q, 7), (E, 7)])
        .talent(TalentSlot::of::<1>())
        .refresh_hero(true, true)
        .face_toward(arena_east(200));
    s.hero(foe).at(arena_east(200)).hold();
    let m8 = s.checkpoint();
    s.hero(inv).cast(Ab::ICE_WALL).until_cast();
    s.advance(1.1.s());
    s.observe(foe).move_speed.assert_eq(fx(100));
    s.observe_damage_since(m8, foe)
        .by_ability(Ab::ICE_WALL)
        .assert_in(Interval::data(
            "Q8/E8 + L10R Ice Wall 3 pulses (3 * 40.88)",
            121..=126,
        ));
}

#[test]
fn invoker_ice_wall_continues_damaging_during_two_second_linger_and_hits_bkb() {
    // Live Dota 7029: `modifier_invoker_ice_wall_slow_debuff` continues ticking DPS every 0.5s
    // during its 2.0s linger after the target leaves the wall (3 ticks * 36 * 0.73 = 78.8 over 1.5s),
    // and Ice Wall deals 60%-MR Magical damage through BKB (2 ticks * 36 * 0.292 = 21.0).
    // In-test control (passes both): foe_linger inside wall takes 2 ticks (~52.6) and BKB takes ~21.0.
    let (mut s, [inv, foe_linger, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 8), (W, 8), (E, 8)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(200)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(200, 150)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [Q, Q, E]);

    s.hero(inv).face_toward(arena_east(200));
    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    let m_wall = s.checkpoint();
    s.hero(inv).cast(Ab::ICE_WALL).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_wall, foe_linger)
        .by_ability(Ab::ICE_WALL)
        .assert_in(Interval::data(
            "Control inside wall takes 2 ticks (~52.6)",
            51..=55,
        ));
    s.observe_damage_since(m_wall, foe_bkb)
        .by_ability(Ab::ICE_WALL)
        .assert_in(Interval::data(
            "BKB inside Ice Wall 2 ticks = 21.02",
            20..=23,
        ));

    s.hero(foe_linger).at(arena_east(1200)).hold();
    let m_out = s.checkpoint();
    s.advance(1.5.s());
    s.observe(foe_linger)
        .has_effect(Ef::ICE_WALL_SLOW)
        .assert_true();
    s.observe_damage_since(m_out, foe_linger)
        .by_ability(Ab::ICE_WALL)
        .assert_in(Interval::data(
            "Ice Wall linger ticks 3 * 26.28 = 78.8",
            75..=84,
        ));
}

#[test]
fn invoker_ice_wall_slow_is_basic_dispellable() {
    // Live Dota 7029: Lotus Orb Basic dispel removes `modifier_invoker_ice_wall_slow_debuff`
    // immediately after leaving the wall, restoring MS from 227.5 to 325.0.
    // In-test control (passes both): non-dispelled foe_ctrl leaving the wall retains the slow for 2s.
    let (mut s, [inv, foe_disp, foe_ctrl]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 1), (W, 1), (E, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(200)
            .item(ItemId::HEART)
            .item(ItemId::LOTUS_ORB),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(200, 150)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [Q, Q, E]);

    s.hero(inv).face_toward(arena_east(200));
    s.hero(inv).cast(Ab::ICE_WALL).until_cast();
    s.advance(600.ms());
    s.observe(foe_disp)
        .has_effect(Ef::ICE_WALL_SLOW)
        .assert_true();
    s.observe(foe_ctrl)
        .has_effect(Ef::ICE_WALL_SLOW)
        .assert_true();

    // Both leave the wall; only foe_disp Basic-dispels with Lotus Orb.
    s.hero(foe_disp)
        .at(arena_east(900))
        .hold()
        .use_item_on(ItemId::LOTUS_ORB, foe_disp)
        .until_cast();
    s.hero(foe_ctrl).at(arena_offset(900, 150)).hold();
    s.advance(200.ms());
    // Control keeps Ice Wall slow (227.5 MS); dispelled target loses it (325 MS).
    s.observe(foe_ctrl)
        .has_effect(Ef::ICE_WALL_SLOW)
        .assert_true();
    s.observe(foe_disp)
        .has_effect(Ef::ICE_WALL_SLOW)
        .assert_false();
    s.observe(foe_disp).move_speed.assert_eq(fx(325));
}

#[test]
fn invoker_deafening_blast_scaling_disarm_dispel_bkb_and_l25r_radial() {
    // Deafening Blast (QWE): 250 mana, 36s CD, 1000 travel distance (+60 Gleipnir).
    // Q1/W1/E1: 70 * 0.73 = 51.1 (51..=52), 1.1s knockback, 1.5s disarm (starts on hit, Basic dispellable).
    // Q8/W8/E8: 350 * 0.73 = 255.5 (255..=256 on Sven; 254..=255 on Axe; 102..=103 vs BKB without KB/disarm).
    // L25R (`TalentSlot::of::<7>()`): 12 radial waves hit enemy behind Invoker and hit front enemy only once.
    let (mut s, [inv, foe_front, foe_behind]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 1), (W, 1), (E, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .item(ItemId::HEART)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::AXE)
            .level(1)
            .east(-250)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [Q, W, E]);

    s.set_mana(inv, 400);
    let m1 = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::DEAFENING_BLAST, arena_east(300))
        .until_cast();
    s.observe(inv).mana.assert_in(Interval::data(
        "Deafening Blast costs 250 mana (400 -> ~150)",
        148..=156,
    ));
    s.observe(inv)
        .ability(Ab::DEAFENING_BLAST)
        .cooldown
        .assert_in(Interval::data(
            "Deafening Blast CD = 36s",
            35750.ms()..=36050.ms(),
        ));
    // At +0.4s: hit landed (~0.1s after cast); disarmed immediately (1.5s from hit) while foe_behind took 0.
    s.advance(400.ms());
    s.observe_damage_since(m1, foe_front)
        .by_ability(Ab::DEAFENING_BLAST)
        .assert_in(Interval::data("E1 Blast 70 * 0.73 = 51.1", 51..=52));
    s.observe_damage_since(m1, foe_behind)
        .by_ability(Ab::DEAFENING_BLAST)
        .assert_eq(0);
    s.observe(foe_front)
        .has_effect(Ef::DEAFENING_BLAST_DISARM)
        .assert_true();
    s.observe(foe_front).disarmed.assert_true();

    // Wait for 1.1s KB to finish (+0.8s = 1.2s after cast, ~0.35s left on 1.5s disarm), then Basic-dispel with Lotus!
    s.advance(800.ms());
    s.observe(foe_front)
        .has_effect(Ef::DEAFENING_BLAST_DISARM)
        .assert_true();
    s.hero(foe_front)
        .use_item_on(ItemId::LOTUS_ORB, foe_front)
        .until_cast();
    s.observe(foe_front)
        .has_effect(Ef::DEAFENING_BLAST_DISARM)
        .assert_false();
    s.observe(foe_front).disarmed.assert_false();

    // Q8/W8/E8 + L25R (`TalentSlot::of::<7>()`): hits foe_front (with BKB -> 102..=103, no KB, no disarm)
    // AND foe_behind (254..=255, disarmed for 5.0s from hit -> present at +2.3s, gone by +5.8s)!
    s.hero(foe_front)
        .at(arena_east(250))
        .hold()
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(inv)
        .skills(&[(Q, 7), (W, 7), (E, 7)])
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    let m8 = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::DEAFENING_BLAST, arena_east(250))
        .until_cast();
    s.advance(2.3.s());
    s.observe_damage_since(m8, foe_front)
        .by_ability(Ab::DEAFENING_BLAST)
        .assert_in(Interval::data(
            "L25R Blast vs BKB hits once (350*0.292 = 102.2)",
            102..=103,
        ));
    s.observe(foe_front).disarmed.assert_false();
    s.observe(foe_front).pos.assert_within(
        arena_east(250),
        Interval::data("BKB not knocked back", fx(0)..=fx(5)),
    );
    s.observe_damage_since(m8, foe_behind)
        .by_ability(Ab::DEAFENING_BLAST)
        .assert_in(Interval::data(
            "L25R radial Blast hits behind once (254.6)",
            254..=255,
        ));
    s.observe(foe_behind).disarmed.assert_true();
    s.advance(3.5.s()); // +5.8s after cast (> 5.0s disarm from hit) -> disarm ended!
    s.observe(foe_behind).disarmed.assert_false();
}

#[test]
fn invoker_deafening_blast_knockback_distance_matches_dota() {
    // Live Dota 7029: Q8 Deafening Blast (1.8s knockback) pushes target from east(300) to
    // east(582.8) (~283u pushed via decelerating knockback curve).
    // In-test control (passes both): damage is 255..=256 and BKB target stays at east(300, 120).
    let (mut s, [inv, foe, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 8), (W, 8), (E, 8)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .offset(300, 120)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [Q, W, E]);

    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::DEAFENING_BLAST, arena_east(300))
        .until_cast();
    s.advance(2.3.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::DEAFENING_BLAST)
        .assert_in(Interval::data(
            "Control Deafening Blast 350 * 0.73 = 255.5",
            255..=256,
        ));
    s.observe(foe_bkb).pos.assert_within(
        arena_offset(300, 120),
        Interval::data("Control BKB unmoved", fx(0)..=fx(5)),
    );
    s.observe(foe).pos.assert_within(
        arena_east(583),
        Interval::data(
            "Q8 Deafening Blast pushes ~283u to east(583)",
            fx(0)..=fx(15),
        ),
    );
}

#[test]
fn invoker_delayed_and_moving_spells_persist_after_owner_death() {
    // If Invoker dies immediately after casting Sun Strike and EMP, both continue and deal full damage.
    let (mut s, [inv, foe]) = invoker_passive_vs(HeroId::SVEN, 400, 25, &[(Q, 8), (W, 8), (E, 8)]);
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_soul_booster")
        .item("item_soul_booster")
        .refresh_hero(true, true);
    s.set_mana(foe, 800);

    invoke_orbs(&mut s, inv, [E, E, E]);
    invoke_orbs(&mut s, inv, [W, W, W]);
    let m = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::SUN_STRIKE, arena_east(400))
        .until_cast()
        .cast_on(Ab::EMP, arena_east(400))
        .until_cast()
        .suicide();
    s.wait_death(inv);
    s.observe(inv).alive.assert_false();

    s.advance(3.2.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::SUN_STRIKE)
        .assert_eq(455);
    s.observe_damage_since(m, foe)
        .by_ability(Ab::EMP)
        .assert_in(Interval::data(
            "EMP lands after Invoker death (273.75)",
            273..=274,
        ));
}

#[test]
fn forged_spirits_leave_invoker_where_he_stands() {
    // Live he does not move. dotaoss sets him 51 units back.
    let (mut s, [inv, _]) = invoker_passive_vs(HeroId::LION, 1200, 25, &[(Q, 7), (W, 7), (E, 7)]);
    invoke_orbs(&mut s, inv, [E, E, Q]);
    let before = s.observe(inv).pos;
    before.assert_eq(ARENA_WEST);
    s.hero(inv).cast(Ab::FORGE_SPIRIT).until_cast();
    s.advance(1.s());
    // Control: both spirits stand on distinct clear spots without moving Invoker.
    let spirit0 = s.summoned(inv, Ab::FORGE_SPIRIT, FORGED_SPIRIT_KEY, 0);
    let spirit1 = s.summoned(inv, Ab::FORGE_SPIRIT, FORGED_SPIRIT_KEY, 1);
    s.observe(spirit0).alive.assert_true();
    s.observe(spirit1).alive.assert_true();
    s.advance(4.s());
    s.observe(inv).pos.assert_eq(ARENA_WEST);
    let p0 = s.unit_view(spirit0).pos;
    let p1 = s.unit_view(spirit1).pos;
    assert_ne!(p0, ARENA_WEST, "Forge Spirit 0 must not stack on Invoker");
    assert_ne!(p1, ARENA_WEST, "Forge Spirit 1 must not stack on Invoker");
    assert_ne!(p0, p1, "Forge Spirits must not stack on each other");
    assert!(
        !p0.within(ARENA_WEST, fx(32)),
        "Forge Spirit 0 must clear Invoker's hull (p0={p0:?})"
    );
    assert!(
        !p1.within(ARENA_WEST, fx(32)),
        "Forge Spirit 1 must clear Invoker's hull (p1={p1:?})"
    );
    assert!(
        !p0.within(p1, fx(24)),
        "Forge Spirits must not overlap each other (p0={p0:?}, p1={p1:?})"
    );
}

#[test]
fn deafening_blast_does_not_break_off_a_town_portal() {
    // Live a Lion blasted 0.6 s into the 3 s of his Town Portal Scroll is pushed, disarmed and
    // home on time. dotaoss ends the channel with the blow.
    let (mut s, [inv, lion]) = invoker_passive_vs(HeroId::LION, 500, 25, &[(Q, 7), (W, 7), (E, 7)]);
    invoke_orbs(&mut s, inv, [Q, W, E]);
    let home = fountain(Team::Dire);
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_item_on(ItemId::TOWN_PORTAL_SCROLL, home);
    s.advance(400.ms());
    let blast = s.checkpoint();
    s.hero(inv)
        .cast_on(Ab::DEAFENING_BLAST, arena_east(900))
        .until_damage_on(lion);
    // Control: the blast has him, in both engines.
    s.observe(lion).disarmed.assert_true();
    s.observe_damage_since(blast, lion)
        .by_ability(Ab::DEAFENING_BLAST)
        .assert_eq(226);
    s.advance(3.s());
    s.observe(lion).pos.assert_within(
        home,
        Interval::data("a landing beside the fountain", fx(0)..=fx(700)),
    );
}

#[test]
fn deafening_blast_throws_back_who_walks_into_it() {
    let (mut s, [inv, walker, standing]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 7), (W, 7), (E, 7)]),
        Seat::dire(HeroId::LION)
            .offset(350, 100)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(350, -100)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [Q, W, E]);
    s.hero(walker).move_to(arena_offset(-800, 100));
    s.hero(inv)
        .cast_on(Ab::DEAFENING_BLAST, arena_east(900))
        .until_damage_on(walker);
    // The knockback of Quas 7 lasts 1.7 s.
    s.advance(1.6.s());
    // Control: who stands in it is thrown from 350 units away to more than 500.
    s.observe(standing).pos.assert_outside(ARENA_WEST, fx(500));
    s.observe(walker).disarmed.assert_true();
    s.observe(walker).pos.assert_outside(ARENA_WEST, fx(450));
}

#[test]
fn deafening_blast_pushes_along_wave_direction_after_invoker_blinks_behind() {
    let (mut s, [inv, ctrl_foe, foe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Q, 7), (W, 7), (E, 7)])
            .item("item_blink"),
        Seat::dire(HeroId::SVEN)
            .east(450)
            .level(1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(1500)
            .level(1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    invoke_orbs(&mut s, inv, [Q, W, E]);

    // Control: without blinking, east-bound Q7 Deafening Blast pushes ctrl_foe from east(450) to ~east(720).
    s.hero(inv)
        .cast_on(Ab::DEAFENING_BLAST, arena_east(450))
        .until_cast();
    s.advance(2.2.s());
    s.observe(ctrl_foe).pos.assert_within(
        arena_east(720),
        Interval::data("control: normal east push (~east(720))", fx(0)..=fx(70)),
    );

    // Swap in fresh foe on the same flat y=0 track, refresh Invoker, cast east-bound Deafening Blast,
    // and Blink behind foe to east(900) before the wave arrives.
    s.hero(ctrl_foe).at(arena_east(1600)).hold();
    s.hero(foe).at(arena_east(450)).hold();
    s.hero(inv).refresh_hero(true, true);
    s.advance(100.ms());

    s.hero(inv)
        .cast_on(Ab::DEAFENING_BLAST, arena_east(450))
        .until_cast();
    s.advance(100.ms());
    s.hero(inv)
        .use_item_on("item_blink", arena_east(900))
        .until_cast();
    s.advance(2.2.s());

    s.observe(foe).disarmed.assert_true();
    // Live Dota 7029 pushes foe east along the wave (~east(720)) even after Invoker blinked to 900;
    // dotaoss pushes away from Invoker's new pos (west to ~east(184)).
    s.observe(foe).pos.assert_within(
        arena_east(720),
        Interval::data(
            "blink-behind still pushes east along wave (~east(720))",
            fx(0)..=fx(70),
        ),
    );
}

/// Live 7029: Invoker Chaos Meteor `3.0s` burn ignores Status Resistance (stays
/// active past `2.52s` against Sange & Yasha; `invoker/definition.rs` omits `.with_fixed_duration()`).
#[test]
fn chaos_meteor_burn_ignores_status_resistance() {
    let (mut s, [inv, foe]) = invoker_passive_vs(HeroId::SVEN, 300, 25, &[(Q, 8), (W, 8), (E, 8)]);
    s.hero(foe).item("item_sange_and_yasha").item(ItemId::HEART);
    invoke_orbs(&mut s, inv, [E, E, W]);
    s.hero(inv)
        .cast_on(Ab::CHAOS_METEOR, arena_east(300))
        .until_effect(foe, Ef::CHAOS_METEOR_BURN);
    // Move Sven out of the rolling meteor immediately so burn isn't refreshed.
    s.hero(foe).at(arena_east(1400)).hold();
    // 3.0s fixed burn: at +2.75s (> 2.52s SR-cut), Chaos Meteor burn must still be active!
    s.advance(2.75.s());
    s.observe(foe)
        .has_effect(Ef::CHAOS_METEOR_BURN)
        .assert_true();
}

/// Invoker with level 7 orbs, and what he is to invoke ready in his first slot.
fn invoker_with(orbs: [Ab; 3], foe: SeatSpec) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, [invoker, foe]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Ab::QUAS, 7), (Ab::WEX, 7), (Ab::EXORT, 7)])
            .item(ItemId::HEART),
        foe,
    ])
    .facing_each_other()
    .passive()
    .build();
    for orb in orbs {
        s.hero(invoker).cast(orb);
        s.advance(66.ms());
    }
    s.hero(invoker).cast(Ab::INVOKE).until_cast();
    s.advance(100.ms());
    (s, [invoker, foe])
}

#[test]
#[ignore = "pv3 RED: Melting Strike strips the armor of a Warlock's golem"]
fn melting_strike_leaves_a_golem_its_armor() {
    let warlock = Seat::dire(HeroId::WARLOCK)
        .east(600)
        .level(20)
        .skills(&[(Ab::CHAOTIC_OFFERING, 3)]);
    let (mut s, [invoker, warlock]) = invoker_with([Ab::EXORT, Ab::EXORT, Ab::QUAS], warlock);
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(300))
        .until_cast();
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.advance(1.5.s());
    s.hero(invoker).cast(Ab::FORGE_SPIRIT).until_cast();
    let spirit = s.summoned(
        invoker,
        Ab::FORGE_SPIRIT,
        "npc_dota_invoker_forged_spirit",
        0,
    );
    let mark = s.checkpoint();
    s.unit(spirit).attack(golem);
    s.advance(2.s());
    s.observe_damage_since(mark, golem).total().assert_gt(0);
    s.observe(golem)
        .has_effect(Ef::MELTING_STRIKE)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: the talent's Chaos Meteors land 550 to the sides and roll alongside"]
fn extra_chaos_meteors_land_close_by_and_roll_outwards() {
    // Live, cast 500 ahead, they land at (453, 411) and (453, -411) and roll some 23 degrees
    // outwards, so nobody at (430, -780) is ever within their 275.
    let (mut s, [invoker, lion]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .skills(&[(Ab::QUAS, 7), (Ab::WEX, 7), (Ab::EXORT, 7)])
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::LION)
            .at(arena_offset(430, -780))
            .level(25)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    for orb in [Ab::EXORT, Ab::EXORT, Ab::WEX] {
        s.hero(invoker).cast(orb);
        s.advance(66.ms());
    }
    s.hero(invoker).cast(Ab::INVOKE).until_cast();
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(invoker)
        .cast_on(Ab::CHAOS_METEOR, arena_east(500))
        .until_cast();
    s.advance(4.s());
    s.observe_damage_since(mark, lion)
        .by_ability(Ab::CHAOS_METEOR)
        .assert_eq(0);
}
