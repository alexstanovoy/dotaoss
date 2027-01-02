//! Boulder Smash (Q) and Rolling Boulder (W) scenarios for Earth Spirit.

use dotaoss_core::NeutralKind;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

use super::{DIRE_FOUNTAIN, fx};

// =============================================================================
// Boulder Smash (Q)
// =============================================================================

#[test]
fn boulder_smash_rank_sweep_talents_gleipnir_creep_and_basic_dispel() {
    // R1..R4: mana 100, CD 20/17/14/11 (-2 L10R = 9s), rock_damage 110/180/250/320 (+80 L15L = 400),
    // 40% MS slow duration 1.75/2.5/3.25/4.0s, rock_distance hits 1100u, creep_multiplier = 1.0,
    // Gleipnir widens radius (180->240, hits 225u) & rock_search_aoe (200->260, kicks stone at +235u),
    // Manta Basic dispel clears slow.
    let (mut s, [es, foe, off_axis_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).level(18),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::MANTA), // 27.76% MR (0.7224), 325 * 1.10 = 357.5 MS
        Seat::dire(HeroId::PUDGE)
            .offset(350, 190)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE).east(1100).item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(off_axis_foe).at(arena_offset(350, 225));
    s.advance(100.ms());

    for (exp_cd, exp_dmg, exp_dur) in [
        (20.s(), 79, 1.75.s()),
        (17.s(), 130, 2.5.s()),
        (14.s(), 180, 3.25.s()),
        (11.s(), 231, 4.0.s()),
    ] {
        s.hero(es)
            .learn(Ab::BOULDER_SMASH, 1)
            .refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(80));
        s.advance(100.ms());
        s.hero(es)
            .cast_on(Ab::BOULDER_SMASH, arena_east(350))
            .until_cast();
        s.observe(es)
            .ability(Ab::BOULDER_SMASH)
            .cooldown
            .assert_in(Interval::data(
                "Boulder Smash R1..R4 CD",
                (exp_cd - 250.ms())..=exp_cd,
            ));
        // Stone travels 270u at 900u/s = 0.30s -> hits foe at ~0.30s; read at +0.55s.
        s.advance(550.ms());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::BOULDER_SMASH)
            .assert_in(Interval::data(
                "Boulder Smash R1..R4 dmg on Sven+Manta",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));
        s.observe(foe)
            .has_effect(Ef::BOULDER_SMASH_SLOW)
            .assert_true();
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Sven+Manta (357.5) * 0.60 = 214.5",
            Fixed::from_ratio(213, 1)..=Fixed::from_ratio(216, 1),
        ));
        s.observe(off_axis_foe)
            .has_effect(Ef::BOULDER_SMASH_SLOW)
            .assert_false();

        // Since hit was at ~0.30s (elapsed 0.55s -> 0.25s into slow), advance exp_dur - 0.60s (still active),
        // then +0.70s (expired).
        s.advance(exp_dur - 600.ms());
        s.observe(foe)
            .has_effect(Ef::BOULDER_SMASH_SLOW)
            .assert_true();
        s.advance(700.ms());
        s.observe(foe)
            .has_effect(Ef::BOULDER_SMASH_SLOW)
            .assert_false();
    }

    s.observe_damage(far_foe)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_in(Interval::data(
            "every rank's Smash on far_foe (627 in both engines)",
            627..=627,
        ));

    // L10R (-2s CD -> 9s) + L15L (+80 dmg -> 400*0.7224=289) + Gleipnir (+60 AoE -> rock_search_aoe
    // reaches stone at +235u & radius widens 180->240 to hit off_axis_foe at 225u) + creep_multiplier=1.0!
    s.hero(es)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(off_axis_foe).refresh_hero(true, true);
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(500));
    s.unit(creep).root_self(10.s()).disarm_self(10.s());
    s.advance(100.ms());

    let mt = s.checkpoint();
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(235));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::BOULDER_SMASH, arena_east(350))
        .until_cast();
    s.observe(es)
        .ability(Ab::BOULDER_SMASH)
        .cooldown
        .assert_in(Interval::data(
            "L10R Boulder Smash CD 9s",
            8750.ms()..=9.s(),
        ));
    s.advance(600.ms());
    s.observe_damage_since(mt, foe)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_in(Interval::data("L15L 400 * 0.7224 = 289", 285..=293));
    s.observe(off_axis_foe)
        .has_effect(Ef::BOULDER_SMASH_SLOW)
        .assert_true();
    s.observe_damage_since(mt, creep)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_in(Interval::data(
            "creep_multiplier = 1.0 (400 dmg)",
            397..=403,
        ));

    // Basic dispel (Manta) removes Boulder Smash slow.
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    s.observe(foe)
        .has_effect(Ef::BOULDER_SMASH_SLOW)
        .assert_false();
}

#[test]
fn boulder_smash_kaya_spell_amp_is_dynamic_not_snapshotted() {
    // Control: keeping Kaya (+8%) equipped deals ~314 dmg (400*1.08*0.727) on Axe at 1100u in both engines.
    // Moving Kaya to backpack mid-flight (at +0.2s of ~1.13s flight) drops damage to unamped ~291
    // in live Dota 7029.
    let (mut s, [es, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .skills(&[(Ab::BOULDER_SMASH, 4)])
            .item(ItemId::KAYA),
        Seat::dire(HeroId::AXE).east(1100).item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.hero(es).talent(TalentSlot::of::<2>()); // +80 dmg -> 400 base
    s.advance(100.ms());

    // Control with Kaya kept active.
    let m_ctrl = s.checkpoint();
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(80));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::BOULDER_SMASH, arena_east(1100))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m_ctrl, far_foe)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_in(Interval::data(
            "Control: Kaya kept active (400*1.08*0.727=314)",
            306..=318,
        ));

    // Move Kaya to backpack mid-flight -> dynamic unamped 291.
    s.hero(es).refresh_hero(true, true);
    s.hero(far_foe).refresh_hero(true, true);
    s.advance(100.ms());
    let m_swap = s.checkpoint();
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(80));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::BOULDER_SMASH, arena_east(1100))
        .until_cast();
    s.advance(200.ms());
    s.hero(es).backpack(ItemId::KAYA, 0);
    s.advance(1.4.s());
    s.observe_damage_since(m_swap, far_foe)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_in(Interval::data(
            "Dynamic unamped impact after Kaya backpacked mid-flight (400*0.727=291)",
            286..=296,
        ));
}

#[test]
fn boulder_smash_unit_kick_distances_ally_kick_bkb_stone_linkens_lotus_and_counterspell() {
    let (mut s, [es, ally, foe, am]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(15)
            .skills(&[(Ab::BOULDER_SMASH, 1)]),
        Seat::rad(HeroId::LION).east(-280).item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_lotus_orb")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::ANTIMAGE)
            .offset(0, 140)
            .level(10)
            .skills(&[(Ab::COUNTERSPELL, 4)])
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Point-cast fallback kicks foe 500u without slowing.
    s.hero(foe).backpack(ItemId::LINKENS_SPHERE, 0);
    s.advance(100.ms());
    let m_fb = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::BOULDER_SMASH, arena_east(120))
        .until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m_fb, foe)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_in(Interval::data(
            "R1 point-fallback unit kick 110*0.73=80",
            77..=83,
        ));
    s.observe(foe)
        .has_effect(Ef::BOULDER_SMASH_SLOW)
        .assert_false();
    s.observe(foe).pos.assert_within(
        arena_east(620),
        Interval::data(
            "R1 Boulder Smash pushes unit 500u (120 -> 620)",
            fx(0)..=fx(40),
        ),
    );

    // 2. R4 ally kick pushes ally 800u, deals R4 damage to enemy in path without damaging ally or slowing.
    s.hero(es)
        .learn(Ab::BOULDER_SMASH, 3)
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(450)).refresh_hero(true, true);
    s.hero(ally).at(arena_east(100)).refresh_hero(true, true);
    s.advance(100.ms());
    let m_ally = s.checkpoint();
    s.hero(es).cast_on(Ab::BOULDER_SMASH, ally).until_cast();
    s.advance(1.2.s());
    s.observe(ally).pos.assert_within(
        arena_east(900),
        Interval::data(
            "R4 Boulder Smash pushes ally 800u (100 -> 900)",
            fx(0)..=fx(40),
        ),
    );
    s.observe_damage_since(m_ally, ally).assert_eq(0);
    s.observe_damage_since(m_ally, foe)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_in(Interval::data(
            "Ally kick hits enemy for R4 320*0.73=233",
            230..=237,
        ));
    s.observe(foe)
        .has_effect(Ef::BOULDER_SMASH_SLOW)
        .assert_false();

    // 3. Kicked Stone Remnant deals mitigated Magical damage (320 * 0.292 = 94) through BKB!
    s.hero(es).refresh_hero(true, true);
    s.hero(foe).at(arena_east(300)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(80));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::BOULDER_SMASH, arena_east(300))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_in(Interval::data(
            "Kicked stone vs BKB Sven 320*0.292=93.4",
            90..=98,
        ));

    // 4. Linken's Sphere blocks & Lotus Orb reflects unit-target Boulder Smash!
    s.advance(9.0.s());
    s.hero(foe)
        .at(arena_east(120))
        .item(ItemId::LINKENS_SPHERE)
        .refresh_hero(true, true);
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let m_lot = s.checkpoint();
    s.hero(es).cast_on(Ab::BOULDER_SMASH, foe).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_lot, foe)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_eq(0);
    s.observe_damage_since(m_lot, es)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_in(Interval::data(
            "Lotus reflects Smash onto ES (222 in both engines)",
            222..=222,
        ));

    // 5. Anti-Mage Counterspell absorbs and reflects unit-target Boulder Smash!
    s.hero(es).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(am).at(arena_offset(0, 120)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(am).cast(Ab::COUNTERSPELL).until_cast();
    let m_cs = s.checkpoint();
    s.hero(es).cast_on(Ab::BOULDER_SMASH, am).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(m_cs, am)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_eq(0);
    s.observe_damage_since(m_cs, es)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_in(Interval::data(
            "Counterspell reflects Smash onto ES (222 in both engines)",
            222..=222,
        ));
}

#[test]
fn boulder_smash_unit_target_does_not_damage_bkb_enemy() {
    // Control: kicking a Stone Remnant through BKB Sven deals 94 Magical damage in both engines.
    // Bug: directly unit-targeting BKB Sven with Boulder Smash is blocked (0 damage) in live Dota
    // 7029 (`SPELL_IMMUNITY_ENEMIES_NO`), whereas dotaoss (`earth_spirit.rs:501`) deals 93 damage.
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(15)
            .skills(&[(Ab::BOULDER_SMASH, 4)]),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());

    // Control: kicked Stone Remnant hits BKB Sven for ~94 Magical damage in both engines.
    let m_stone = s.checkpoint();
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(60));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::BOULDER_SMASH, arena_east(300))
        .until_cast();
    s.advance(350.ms());
    s.observe_damage_since(m_stone, foe)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_in(Interval::data(
            "Control: kicked stone vs BKB Sven (94)",
            90..=98,
        ));

    // Direct unit-target Boulder Smash on BKB Sven -> 0 damage live vs 93 in dotaoss!
    s.hero(es).refresh_hero(true, true);
    s.advance(100.ms());
    let m_unit = s.checkpoint();
    s.hero(es)
        .try_cast_on(Ab::BOULDER_SMASH, foe)
        .allow_rejected();
    s.advance(400.ms());
    s.observe_damage_since(m_unit, foe)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_eq(0);
}

// =============================================================================
// Rolling Boulder (W)
// =============================================================================

#[test]
fn rolling_boulder_ranks_travel_states_talents_stone_boost_bkb_and_creeps() {
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(25)
            .skills(&[(Ab::ROLLING_BOULDER, 1)]),
        Seat::dire(HeroId::SVEN)
            .offset(1100, 220) // off y=0 axis during bare 950u creep roll!
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Bare R1 roll east: invulnerable+rooted+phased during travel (+0.8s), lands at 800u,
    //    16s CD starts on roll completion!
    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(800))
        .until_cast();
    s.advance(800.ms());
    s.observe(es)
        .has_effect(Ef::ROLLING_BOULDER_CASTER)
        .assert_true();
    s.observe(es).invulnerable.assert_true();
    s.observe(es).rooted.assert_true();
    s.observe(es).phased.assert_true();
    s.advance(800.ms());
    s.observe(es)
        .has_effect(Ef::ROLLING_BOULDER_CASTER)
        .assert_false();
    s.observe(es).pos.assert_within(
        arena_east(800),
        Interval::data("Bare R1 Rolling Boulder travels 800u", fx(0)..=fx(40)),
    );
    s.observe(es)
        .ability(Ab::ROLLING_BOULDER)
        .cooldown
        .assert_in(Interval::data(
            "R1 Rolling Boulder CD 16s starts on completion",
            15.5.s()..=16.s(),
        ));

    // 2. R4 + L10L (+150 dist -> 950u) bare roll + stuns enemy creep without stopping + 4s CD!
    s.hero(es)
        .at(ARENA_WEST)
        .learn(Ab::ROLLING_BOULDER, 3)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true);
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(350));
    s.unit(creep).root_self(10.s()).disarm_self(10.s());
    s.advance(100.ms());
    let mc = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(950))
        .until_cast();
    s.advance(1.1.s());
    s.observe(creep).stunned.assert_true();
    s.advance(0.6.s());
    s.observe(es).pos.assert_within(
        arena_east(950),
        Interval::data(
            "L10L bare Rolling Boulder travels 950u past creep",
            fx(0)..=fx(40),
        ),
    );
    s.observe_damage_since(mc, creep)
        .by_ability(Ab::ROLLING_BOULDER)
        .assert_in(Interval::data(
            "R4 Rolling Boulder creep dmg 90 + 114 STR = 204",
            200..=208,
        ));
    s.observe(es)
        .ability(Ab::ROLLING_BOULDER)
        .cooldown
        .assert_in(Interval::data(
            "R4 Rolling Boulder CD 4s starts on completion",
            3.5.s()..=4.s(),
        ));

    // 3. Stone boost + L15R (+0.4s stun -> 2.2s) + L25L (+250% STR -> 489*0.73 = 357) hits Sven at 1100u!
    s.hero(es)
        .at(ARENA_WEST)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(1100)).refresh_hero(true, true);
    s.advance(100.ms());
    let mf = s.checkpoint();
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(100));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(1100))
        .until_cast();
    s.advance(1.5.s());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(mf, foe)
        .by_ability(Ab::ROLLING_BOULDER)
        .assert_in(Interval::data(
            "L25L R4 Rolling Boulder 489*0.73=357",
            351..=363,
        ));
    s.advance(1.5.s());
    s.observe(foe).stunned.assert_true();
    s.advance(0.9.s());
    s.observe(foe).stunned.assert_false();

    // 4. Rolling into BKB enemy deals mitigated Magical damage (489 * 0.292 = 143) without stunning!
    s.hero(es).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe).at(arena_east(300)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let mb = s.checkpoint();
    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(700))
        .until_cast();
    s.advance(1.4.s());
    s.observe_damage_since(mb, foe)
        .by_ability(Ab::ROLLING_BOULDER)
        .assert_in(Interval::data(
            "L25L Rolling Boulder vs BKB Sven 489*0.292=143",
            138..=148,
        ));
    s.observe(foe).stunned.assert_false();
}

#[test]
fn rolling_boulder_root_disables_strong_dispel_and_tp_interrupt() {
    let (mut s, [es, lc, foe, tp_foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(10)
            .skills(&[(Ab::ROLLING_BOULDER, 4)]),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .offset(300, -150)
            .level(7)
            .skills(&[(Ab::PRESS_THE_ATTACK, 4)]),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item("item_rod_of_atos")
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(-260, 140) // > 184u from (0,0) so east rolls don't clip tp_foe!
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Root disables Rolling Boulder.
    s.hero(foe).use_item_on("item_rod_of_atos", es).until_cast();
    s.advance(400.ms());
    s.observe(es).rooted.assert_true();
    s.hero(es)
        .try_cast_on(Ab::ROLLING_BOULDER, arena_east(-300))
        .allow_rejected();
    s.advance(100.ms());
    s.observe(es)
        .ability(Ab::ROLLING_BOULDER)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.1.s());

    // 2. Strong dispel (Press the Attack) clears Rolling Boulder stun.
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(80));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(300))
        .until_cast();
    s.advance(1.0.s());
    s.observe(foe).stunned.assert_true();
    s.hero(lc).cast_on(Ab::PRESS_THE_ATTACK, foe).until_cast();
    s.advance(200.ms());
    s.observe(foe).stunned.assert_false();

    // 3. TP Scroll interrupt!
    s.hero(es).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(tp_foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(tp_foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN);
    s.advance(0.4.s());
    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, arena_offset(-260, 140))
        .until_cast();
    s.advance(3.2.s());
    s.observe(tp_foe).pos.assert_within(
        arena_offset(-260, 140),
        Interval::data(
            "Rolling Boulder interrupts TP Scroll channel",
            fx(0)..=fx(120),
        ),
    );
}

#[test]
fn rolling_boulder_caster_modifier_and_states_active_during_windup() {
    let (mut s, [es, _]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(7)
            .skills(&[(Ab::ROLLING_BOULDER, 4)]),
        Seat::dire(HeroId::SVEN).east(1100),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(800))
        .until_cast();

    // During 0.6s windup (+0.2s): live Dota already applies ROLLING_BOULDER_CASTER (rooted, phased; not yet invulnerable).
    s.advance(200.ms());
    s.observe(es)
        .has_effect(Ef::ROLLING_BOULDER_CASTER)
        .assert_true();
    s.observe(es).rooted.assert_true();
    s.observe(es).phased.assert_true();
    s.observe(es).invulnerable.assert_false();

    // Control: during travel (+0.8s) both engines have ROLLING_BOULDER_CASTER + invulnerable + rooted + phased.
    s.advance(600.ms());
    s.observe(es)
        .has_effect(Ef::ROLLING_BOULDER_CASTER)
        .assert_true();
    s.observe(es).invulnerable.assert_true();
    s.observe(es).rooted.assert_true();
    s.observe(es).phased.assert_true();
}

#[test]
fn rolling_boulder_lands_past_enemy_hero_on_far_side() {
    // Control: bare roll with no hero in path travels 800u in both engines.
    // Bug: rolling into an enemy hero at east(300) lands ES at east(380) (+80u past hero) in live
    // Dota 7029, whereas dotaoss (`earth_spirit.rs:1203`) stops early at east(132) (-168u short).
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(10)
            .skills(&[(Ab::ROLLING_BOULDER, 4)]),
        Seat::dire(HeroId::SVEN)
            .offset(300, 220)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: unobstructed roll travels 800u.
    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(800))
        .until_cast();
    s.advance(1.6.s());
    s.observe(es).pos.assert_within(
        arena_east(800),
        Interval::data("Control: bare Rolling Boulder travels 800u", fx(0)..=fx(40)),
    );

    // Move foe onto roll path at east(300) -> live Dota lands ES at east(380), dotaoss at east(132)!
    s.hero(es).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe).at(arena_east(300)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(700))
        .until_cast();
    s.advance(1.5.s());
    s.observe(foe).stunned.assert_true();
    s.observe(es).pos.assert_within(
        arena_east(380),
        Interval::data(
            "Rolling Boulder lands +80u past enemy hero at east(380) (dotaoss stops at east(132))",
            fx(0)..=fx(40),
        ),
    );
}

#[test]
fn rolling_boulder_mid_roll_stone_doubles_full_distance_not_remaining() {
    // Control: bare 800u roll without stone stops at 800u in both engines.
    // Bug: placing a Stone Remnant mid-roll at +550u doubles FULL roll distance to ~1567u in live
    // Dota 7029, whereas dotaoss (`earth_spirit.rs:1188`) doubles remaining distance_left only
    // (~390 + 410*2 = ~1210u).
    let (mut s, [es, _]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(10)
            .skills(&[(Ab::ROLLING_BOULDER, 4)]),
        Seat::dire(HeroId::SVEN).east(-300),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: bare roll travels 800u.
    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(800))
        .until_cast();
    s.advance(1.6.s());
    s.observe(es).pos.assert_within(
        arena_east(800),
        Interval::data("Control: bare Rolling Boulder travels 800u", fx(0)..=fx(40)),
    );

    // Mid-roll stone at +550u east -> live lands at ~1567u vs dotaoss ~1200u!
    s.hero(es).at(ARENA_WEST).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(550));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(800))
        .until_cast();
    s.advance(2.2.s());
    s.observe(es).pos.assert_within(
        arena_east(1567),
        Interval::data(
            "Mid-roll stone at +550u doubles full distance to ~1567u (dotaoss stops at ~1200u)",
            fx(0)..=fx(80),
        ),
    );
}

/// Boulder Smash at the ground kicks what stands within reach of Earth Spirit. With nothing there it
/// does nothing on live: he neither walks nor pays.
#[test]
fn boulder_smash_at_the_ground_does_not_walk_to_the_enemy_there() {
    let (mut s, [earth, sven]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(10)
            .learn(Ab::BOULDER_SMASH, 4),
        Seat::dire(HeroId::SVEN).east(140).level(10),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(earth).cast_on(Ab::BOULDER_SMASH, arena_east(140));
    s.advance(1.5.s());
    // Control: one within reach is kicked 800 units, give or take a tick of 30.
    s.observe(sven).pos.assert_within(
        arena_east(940),
        Interval::data("the last step may fall short", fx(0)..=fx(30)),
    );
    s.hero(earth).refresh_hero(true, true);
    s.hero(sven).at(arena_east(280)).hold();
    s.advance(300.ms());
    s.hero(earth).cast_on(Ab::BOULDER_SMASH, arena_east(280));
    s.advance(1.s());
    s.observe(earth).pos.assert_eq(ARENA_WEST);
}

#[test]
fn rolling_boulder_disarms_earth_spirit() {
    let (mut s, [earth, _]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(10)
            .learn(Ab::ROLLING_BOULDER, 4),
        Seat::dire(HeroId::PUDGE).east(1500),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.observe(earth).disarmed.assert_false();
    s.hero(earth)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(600))
        .until_cast();
    s.advance(300.ms());
    // Control: he has not set off yet.
    s.observe(earth).pos.assert_eq(ARENA_WEST);
    s.observe(earth).disarmed.assert_true();
}

#[test]
fn rolling_boulder_rolls_on_through_an_illusion() {
    let (mut s, [spirit, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .learn(Ab::ROLLING_BOULDER, 4),
        Seat::dire(HeroId::TERRORBLADE)
            .offset(400, 900)
            .level(10)
            .learn(Ab::CONJURE_IMAGE, 4),
    ])
    .passive()
    .build();
    s.hero(foe).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let image = s.illusion(foe, 0);
    s.unit(image).at(arena_east(400)).hold();
    s.advance(100.ms());

    s.hero(spirit)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(800))
        .until_cast();
    s.advance(1.8.s());
    s.observe(spirit).pos.assert_within(
        arena_east(800),
        Interval::data("one step of the roll", fx(0)..=fx(34)),
    );
}

#[test]
fn rolling_boulder_stops_behind_a_spirit_bear() {
    let (mut s, [spirit, druid]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .learn(Ab::ROLLING_BOULDER, 4),
        Seat::dire(HeroId::LONE_DRUID).level(7).east(1100),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_east(400));

    s.hero(spirit)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(800))
        .until_cast();
    s.advance(1.8.s());
    s.observe_damage(bear)
        .by_ability(Ab::ROLLING_BOULDER)
        .assert_gt(0);
    s.observe(spirit).pos.assert_within(
        arena_east(480),
        Interval::data("80 units past the bear", fx(0)..=fx(2)),
    );
}

/// Earth Spirit beside Sven, who holds `item`.
fn smash_arena(item: &str) -> (TestServer, [SeatHandle; 2]) {
    let (mut s, seats) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .learn(Ab::BOULDER_SMASH, 4),
        Seat::dire(HeroId::SVEN).east(130).level(18).item(item),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());
    (s, seats)
}

#[test]
#[ignore = "pv3 RED: Linken's Sphere does not block a Boulder Smash cast at the ground"]
fn boulder_smash_at_the_ground_is_blocked_by_linkens_sphere() {
    let (mut s, [spirit, foe]) = smash_arena("item_sphere");
    s.hero(spirit)
        .cast_on(Ab::BOULDER_SMASH, arena_east(400))
        .until_cast();
    s.advance(1.s());
    s.observe_damage(foe).assert_eq(0);
    s.observe(foe)
        .pos
        .assert_within(arena_east(130), Interval::data("not kicked", fx(0)..=fx(2)));
}

#[test]
#[ignore = "pv3 RED: Lotus Orb does not send back a Boulder Smash cast at the ground"]
fn boulder_smash_at_the_ground_is_sent_back_by_lotus_orb() {
    let (mut s, [spirit, foe]) = smash_arena("item_lotus_orb");
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(spirit)
        .cast_on(Ab::BOULDER_SMASH, arena_east(400))
        .until_cast();
    s.advance(1.s());
    s.observe_damage(spirit)
        .by_ability(Ab::BOULDER_SMASH)
        .assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: Earth Spirit rolls on when he is hexed as he gathers himself"]
fn rolling_boulder_ends_when_earth_spirit_is_hexed_before_he_rolls() {
    let (mut s, [spirit, lion]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .learn(Ab::ROLLING_BOULDER, 4),
        Seat::dire(HeroId::LION)
            .offset(200, 250)
            .level(18)
            .learn(Ab::HEX, 4),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(spirit)
        .cast_on(Ab::ROLLING_BOULDER, arena_east(800))
        .until_cast();
    s.hero(lion).cast_on(Ab::HEX, spirit).until_cast();
    s.observe(spirit).hexed.assert_true();
    s.advance(1.8.s());
    s.observe(spirit).pos.assert_within(
        ARENA_WEST,
        Interval::data("where he was hexed", fx(0)..=fx(2)),
    );
}

#[test]
fn boulder_smash_at_the_ground_leaves_an_ancient_alone() {
    let (mut s, [spirit, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .learn(Ab::BOULDER_SMASH, 4),
        Seat::dire(HeroId::SVEN).offset(900, 600).level(10),
    ])
    .passive()
    .build();
    let dragon = s.spawn_demo_neutral_at(spirit, NeutralKind::BlackDragon, arena_east(160));
    s.unit(dragon).hold();
    s.advance(100.ms());
    s.hero(spirit)
        .try_cast_on(Ab::BOULDER_SMASH, arena_east(400))
        .allow_rejected();
    s.advance(1.5.s());
    s.observe_damage(dragon).assert_eq(0);

    // Control: a plain enemy lane creep at the same distance is kicked.
    let creep = s.spawn_demo_melee_creep(spirit, Team::Dire, arena_offset(-160, 0));
    s.unit(creep).hold();
    s.advance(100.ms());
    s.hero(spirit)
        .cast_on(Ab::BOULDER_SMASH, arena_offset(-400, 0))
        .until_cast();
    s.advance(500.ms());
    s.observe_damage(creep).assert_gt(0);
    s.observe_damage(dragon).assert_eq(0);
}

fn stone_before_an_enemy() -> (TestServer, SeatHandle, SeatHandle, UnitHandle) {
    let (mut s, [spirit, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(18)
            .learn(Ab::BOULDER_SMASH, 4),
        Seat::dire(HeroId::AXE).offset(700, 300).level(10),
    ])
    .passive()
    .build();
    s.hero(spirit)
        .cast_on(Ab::STONE_CALLER, arena_east(100))
        .until_cast();
    s.advance(200.ms());
    let stone = s.summoned(spirit, Ab::STONE_CALLER, "npc_dota_earth_spirit_stone", 0);
    (s, spirit, foe, stone)
}

/// A Stone Remnant is a thing of the world: an enemy with sight of the ground sees it stand there.
#[test]
#[ignore = "pv3 RED: an enemy is never told of a Stone Remnant in his plain sight"]
fn stone_remnant_is_seen_by_an_enemy_beside_it() {
    let (s, _spirit, foe, stone) = stone_before_an_enemy();
    s.observe_visible(foe, stone).assert_true();
}

/// ... and sees it fly when Earth Spirit kicks it.
#[test]
#[ignore = "pv3 RED: an enemy is never told of a kicked Stone Remnant that flies past him"]
fn kicked_stone_remnant_is_seen_by_an_enemy_it_flies_past() {
    let (mut s, spirit, foe, stone) = stone_before_an_enemy();
    s.hero(spirit)
        .cast_on(Ab::BOULDER_SMASH, arena_east(900))
        .until_cast();
    s.advance(400.ms());
    // Control: it is on its way.
    s.observe(stone)
        .pos
        .assert_outside(arena_east(100), Fixed::from_int(250));
    s.observe_visible(foe, stone).assert_true();
}
