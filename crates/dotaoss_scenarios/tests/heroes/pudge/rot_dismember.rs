//! Rot (`pudge_rot`) and Dismember (`pudge_dismember`) tests for Pudge (`npc_dota_hero_pudge`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, TalentSlot,
};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn rot_ranks_timeline_slow_linger_non_lethal_scepter_backpack_bkb_and_ignore_channel() {
    // Rot: 30/60/90/120 Magical DPS (0.2s ticks), slow -14/-20/-26/-32% (-10% L10L -> -42%),
    // radius 250 (+200 Scepter -> 450), Scepter +90 DPS (210 DPS at R4) + 20% heal/regen reduction,
    // non-lethal self-damage (never suicides), IGNORE_CHANNEL (toggling during TP does NOT cancel TP!),
    // 0.5s slow linger with 0 further burn outside radius.
    // L1 Lina (290 MS, 0.285 MR -> 0.715 mult):
    //   R4 (120 DPS) over 1.0s = 85.8 (~84..96 with t=0 beat); slow -32% -> 197.2 MS.
    //   R4 + L10L (-42%): 290 * 0.58 = 168.2 MS.
    //   R4 + Scepter (210 DPS) over 1.0s = 150.2; Mekansm 275 heal reduced 20% -> 220!
    let (mut s, [p, foe_in, foe_out]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(10)
            .learn(Ab::ROT, 4)
            .item("item_tpscroll"),
        Seat::dire(HeroId::LINA).level(1).east(150).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_mekansm",
            "item_black_king_bar",
            "item_energy_booster",
        ]),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(380)
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. R4 Rot timeline (t=0.05s, t=0.65s, t=1.05s), slow -32% (290 -> 197.2), foe at 380u untouched!
    let mk_rot = s.checkpoint();
    s.hero(p).cast(Ab::ROT);
    s.advance(100.ms());
    s.observe(p).has_effect(Ef::ROT).assert_true();
    s.observe(foe_in).has_effect(Ef::ROT).assert_true();
    s.observe(foe_in)
        .move_speed
        .assert_ratio(1972, 10, "R4 Rot -32% slow on 290 MS Lina");
    s.observe(foe_out).has_effect(Ef::ROT).assert_false();

    s.advance(0.6.s());
    s.observe_damage_since(mk_rot, foe_in)
        .assert_in(Interval::data("R4 Rot 0.65s dmg (~60..72)", 50..=78));
    s.advance(0.4.s());
    s.observe_damage_since(mk_rot, foe_in)
        .assert_in(Interval::data("R4 Rot 1.05s dmg (~85..105)", 80..=110));
    s.observe_damage_since(mk_rot, foe_out).assert_eq(0);

    // 2. Stepping out of Rot: slow lingers ~0.5s (still active at 0.3s, gone at 0.7s).
    s.hero(foe_in).at(arena_east(650)).hold();
    s.advance(0.3.s());
    s.observe(foe_in).has_effect(Ef::ROT).assert_true();
    s.advance(0.4.s());
    s.observe(foe_in).has_effect(Ef::ROT).assert_false();

    // 3. Toggle Rot off, equip Scepter + L10L (-42% slow = 168.2 MS) and toggle Rot ON
    //    (+200 radius -> 450 hits 380u, +90 DPS = 210, and -20% heal reduction on Mekansm 250 -> 200!).
    s.hero(p).cast(Ab::ROT);
    s.advance(100.ms());
    s.hero(foe_in)
        .at(arena_east(150))
        .hold()
        .refresh_hero(true, true);
    s.hero(p)
        .talent(TalentSlot::of::<0>())
        .item("item_ultimate_scepter");
    s.advance(100.ms());
    let mk_scep = s.checkpoint();
    s.hero(p).cast(Ab::ROT);
    s.advance(100.ms());
    s.observe(foe_in)
        .move_speed
        .assert_ratio(1682, 10, "R4 + L10L Rot -42% slow on 290 MS Lina");
    s.observe(foe_out).has_effect(Ef::ROT).assert_true();

    // Scepter R4 Rot (210 DPS) over 0.7s deals ~105..135 dmg on 0.285 MR Lina.
    s.advance(0.6.s());
    s.observe_damage_since(mk_scep, foe_in)
        .assert_in(Interval::data(
            "Scepter R4 Rot (210 DPS) 0.7s dmg (~105..135)",
            95..=145,
        ));

    // Mekansm heal under Scepter Rot -20% restoration (~200..220).
    s.set_hp(foe_in, 400);
    s.advance(50.ms());
    let hp_pre_mek = s.observe(foe_in).hp;
    s.hero(foe_in).use_item("item_mekansm").until_cast();
    (s.observe(foe_in).hp - hp_pre_mek).assert_in(Interval::data(
        "Scepter Rot reduces Mekansm heal by 20% (~195..225)",
        180..=228,
    ));

    // Toggle off, backpack Scepter, toggle on -> radius shrinks back to 250u (380u untouched!).
    s.hero(p).cast(Ab::ROT);
    s.advance(100.ms());
    s.hero(p).backpack("item_ultimate_scepter", 0);
    s.advance(0.6.s());
    s.hero(p).cast(Ab::ROT);
    s.advance(100.ms());
    s.observe(foe_out).has_effect(Ef::ROT).assert_false();

    // 4. Real BKB blocks Rot slow while taking 40% Magical DPS (~34 over 1.0s)!
    s.hero(foe_in).refresh_hero(true, true);
    s.hero(foe_in).use_item("item_black_king_bar").until_cast();
    let mk_bkb = s.checkpoint();
    s.advance(1.0.s());
    s.observe(foe_in).move_speed.assert_eq(fx(290));
    s.observe_damage_since(mk_bkb, foe_in)
        .assert_in(Interval::data(
            "BKB 40% R4 Rot DPS over 1.0s (~34)",
            26..=44,
        ));
    s.wait_status_end(foe_in, StatusFlags::DEBUFF_IMMUNE);

    // 5. Non-lethal self-damage: Pudge at 5 HP stays alive at >= 1 HP!
    s.set_hp(p, 5);
    s.advance(1.0.s());
    s.observe(p).alive.assert_true();

    // Toggle Rot off, verify IGNORE_CHANNEL (toggling Rot during TP Scroll preserves TP!).
    s.hero(p).cast(Ab::ROT);
    s.advance(100.ms());
    s.hero(p).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(p).use_item_on(
        "item_tpscroll",
        dotaoss_scenarios::helpers::fountain(dotaoss_proto::Team::Radiant),
    );
    s.advance(0.5.s());
    s.hero(p).cast(Ab::ROT);
    s.advance(100.ms());
    s.observe(p).has_effect(Ef::ROT).assert_true();
    s.advance(3.1.s());
    s.observe(p).pos.assert_within(
        dotaoss_scenarios::helpers::fountain(dotaoss_proto::Team::Radiant),
        Interval::data(
            "Toggling Rot preserves TP Scroll to Radiant fountain",
            fx(0)..=fx(400),
        ),
    );
}

#[test]
fn rot_linger_continues_dealing_burn_damage_outside_radius() {
    // Live Dota 7029: `modifier_pudge_rot` runs the 0.2s burn interval on the victim itself, so
    // after leaving the 250u aura the 0.5s linger deals 2 more ticks (~34-36 dmg at R4 on Lina).
    let (mut s, [p, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(10).learn(Ab::ROT, 4),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(150)
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // R4 Rot burns every 0.2s for 24 (120 DPS * 0.2) on Lina (MR 25%): 18 per tick.
    // Control: inside the 250u radius, 3 ticks in 0.5s = 54.
    let mk_in = s.checkpoint();
    s.hero(p).cast(Ab::ROT);
    s.advance(0.5.s());
    s.observe(foe).has_effect(Ef::ROT).assert_true();
    s.observe_damage_since(mk_in, foe).assert_eq(54);

    // Move foe far outside 250u radius (east(650)): the 0.5s linger ticks twice (36) in live Dota 7029!
    let mk_out = s.checkpoint();
    s.hero(foe).at(arena_east(650)).hold();
    s.advance(0.75.s());
    s.observe(foe).has_effect(Ef::ROT).assert_false();
    s.observe_damage_since(mk_out, foe)
        .assert_in(Interval::data(
            "2 ticks of 18, or 3 when one falls on the edge of the linger (live 36 and 54)",
            36..=54,
        ));
}

#[test]
fn dismember_ranks_damage_heal_pull_phased_talents_strong_dispel_and_shard_no_ally_swallow() {
    // Dismember: 80/100/120 + 0.3/0.5/0.7*STR Magical DPS, 6 ticks over 2.75s
    // (L20R TalentSlot::of::<5>(): +0.75s -> 3.5s & +2 ticks -> 8 ticks; L25R TalentSlot::of::<7>(): 1.5x dmg+heal),
    // mana 100/130/170, CD 30/25/20s, range 200 (+200 Aether Lens), pulls at 75 u/s to 125u (phased),
    // Strong dispellable (Basic dispel does NOT end it), Shard does NOT swallow allies in 7.42a!
    let (mut s, [p, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(25)
            .shard()
            .items(["item_energy_booster", "item_energy_booster"]),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(0, 140)
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA).level(1).east(190).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // L25 Pudge: STR 25+24*3 = 97, INT 16+24*1.8 = 59 -> max_mana = 75+59*12+500 = 1283.
    // 1. Ranks 1..3 mana (1283 - 100/130/170), CD (30/25/20s), and R3 damage/pull/phased!
    for (exp_mana_left, exp_cd_ms) in [
        (1283 - 100, 30_000u64),
        (1283 - 130, 25_000),
        (1283 - 170, 20_000),
    ] {
        s.hero(p).learn(Ab::DISMEMBER, 1).refresh_hero(true, true);
        s.hero(foe)
            .at(arena_east(190))
            .hold()
            .refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(p).cast_on(Ab::DISMEMBER, foe).until_cast();
        s.advance(100.ms());
        s.observe(p).mana.assert_in(Interval::data(
            "Dismember rank remaining mana",
            (exp_mana_left - 4)..=(exp_mana_left + 4),
        ));
        s.observe(p)
            .ability(Ab::DISMEMBER)
            .cooldown
            .assert_in(Interval::data(
                "Dismember rank CD",
                Duration::from_millis(exp_cd_ms - 500)..=Duration::from_millis(exp_cd_ms + 100),
            ));
        s.observe(foe).stunned.assert_true();
        s.observe(foe).phased.assert_true();
        s.hero(p).stop();
        s.advance(100.ms());
    }

    // 2. Full R3 Dismember channel (2.75s, 6 bites):
    //    DPS = 120 + 0.7 * 97 = 187.9/s -> 2.75s total raw = 516.7 -> on 0.285 MR Lina = 369.5!
    //    Pulls foe from 190u to ~125u!
    s.hero(p).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(190))
        .hold()
        .refresh_hero(true, true);
    s.set_hp(p, 500);
    s.advance(100.ms());
    let mk_r3 = s.checkpoint();
    let p_hp0 = s.observe(p).hp;
    s.hero(p).cast_on(Ab::DISMEMBER, foe).until_cast();
    s.advance(3.0.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(mk_r3, foe).assert_in(Interval::data(
        "R3 Dismember full 6 bites on Lina (~370)",
        355..=385,
    ));
    // Heal check (also catches pre-mitigation vs post-mitigation difference — let's check both!).
    (s.observe(p).hp - p_hp0).assert_in(Interval::data(
        "R3 Dismember self-heal (~370..550)",
        340..=580,
    ));
    s.observe(foe).pos.assert_within(
        arena_east(125),
        Interval::data("Dismember pulled foe to 125u", fx(0)..=fx(35)),
    );

    // 3. Basic dispel does NOT end Dismember; Strong dispel DOES end Dismember immediately!
    s.hero(p).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(190))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(p).cast_on(Ab::DISMEMBER, foe).until_cast();
    s.advance(0.4.s());
    s.dispel(foe, false, false);
    s.advance(0.2.s());
    s.observe(foe).stunned.assert_true();
    s.dispel(foe, true, false);
    s.advance(0.2.s());
    s.observe(foe).stunned.assert_false();

    // 4. L20R (+0.75s -> 3.5s, 8 bites) + L25R (1.5x dmg & heal):
    //    Total raw = 187.9 * 1.5 * 3.5 = 986.5 -> on 0.285 MR Lina = 705.3!
    //    Still stunned at t=3.1s (proving +0.75s!), gone by t=3.8s!
    s.hero(p)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(190))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    let mk_tal = s.checkpoint();
    s.hero(p).cast_on(Ab::DISMEMBER, foe).until_cast();
    s.advance(3.1.s());
    s.observe(foe).stunned.assert_true();
    s.advance(0.7.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(mk_tal, foe)
        .assert_in(Interval::data("R3 + L20R + L25R 8 bites (~705)", 680..=735));

    // 5. Shard Dismember CANNOT swallow allied hero in Dota 7.42a build 7029!
    s.hero(p).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(p).try_cast_on(Ab::DISMEMBER, ally).allow_rejected();
    s.advance(0.4.s());
    s.observe(ally)
        .has_effect(Ef::PUDGE_SWALLOW_HIDE)
        .assert_false();
    s.observe(ally).stunned.assert_false();
}

#[test]
fn dismember_bkb_pre_mitigation_heal_and_linkens_block() {
    // Linken's Sphere blocks Dismember (0 dmg, no stun).
    // BKB: Dismember pierces BKB stun & pull, deals 40% Magical dmg (~148 over 2.75s),
    // and heals Pudge for PRE-MITIGATION bite damage (~517 + regen = ~556 in BOTH engines!).
    let (mut s, [p, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(25)
            .learn(Ab::DISMEMBER, 3)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA).level(1).east(180).items([
            "item_sphere",
            "item_black_king_bar",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Linken's Sphere blocks Dismember (0 dmg, no stun).
    let mk_link = s.checkpoint();
    s.hero(p).cast_on(Ab::DISMEMBER, foe).until_cast();
    s.advance(0.4.s());
    s.observe_damage_since(mk_link, foe).assert_eq(0);
    s.observe(foe).stunned.assert_false();

    // 2. BKB: Dismember pierces BKB stun & pull, deals 40% Magical (~148), heals pre-mitigation (~556)!
    s.hero(foe).backpack("item_sphere", 0);
    s.hero(p).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_east(180))
        .hold()
        .refresh_hero(true, true);
    s.set_hp(p, 500);
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mk_bkb = s.checkpoint();
    let p_hp0 = s.observe(p).hp;
    s.hero(p).cast_on(Ab::DISMEMBER, foe).until_cast();
    s.advance(0.4.s());
    s.observe(foe).stunned.assert_true();
    s.advance(2.6.s());
    s.observe_damage_since(mk_bkb, foe)
        .assert_in(Interval::data(
            "Dismember vs BKB 40% Magical (~148)",
            135..=165,
        ));
    (s.observe(p).hp - p_hp0).assert_in(Interval::data(
        "Dismember heals pre-mitigation damage on BKB target (~556)",
        525..=585,
    ));
}

#[test]
fn dismember_lotus_orb_reflect_mutually_cancels_both_channels() {
    // Live Dota 7029: casting Dismember onto Lotus Orb triggers the reflected Dismember (1 bite +
    // stun on Pudge) AND Pudge's Dismember still lands on the target (1 bite + stun on target),
    // which immediately interrupts the target's reflected channel so BOTH heroes are unstunned by
    // t=0.4s (Pudge takes ~44-76 dmg from 1 bite, foe takes ~62 dmg from 1 bite).
    let (mut s, [p, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(25)
            .learn(Ab::DISMEMBER, 3)
            .item("item_energy_booster"),
        Seat::dire(HeroId::LINA).level(1).east(180).items([
            "item_lotus_orb",
            "item_vitality_booster",
            "item_vitality_booster",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let mk_p = s.checkpoint();
    let mk_foe = s.checkpoint();
    s.hero(p).cast_on(Ab::DISMEMBER, foe).until_cast();
    s.advance(0.4.s());

    // Controls: the reflected Dismember lands exactly 1 bite on Pudge (42) and Pudge's own
    // Dismember 1 bite on Lina (62).
    s.observe_damage_since(mk_p, p).assert_eq(42);
    s.observe_damage_since(mk_foe, foe).assert_eq(62);
    // The two bites cancel both channels, leaving BOTH heroes unstunned at t=0.4s.
    s.observe(p).stunned.assert_false();
    s.observe(foe).stunned.assert_false();
}

#[test]
fn dismember_does_not_compress_bites_under_target_status_resistance() {
    // Positive control: against bare Spirit Breaker (0% SR), R1 Dismember deals all 6 bites over
    // 2.75s (still stunned at +1.5s, 186 post-MR).
    // Failing contract: with Bulldoze active (70% SR), Dismember ends early (~0.825s) and live
    // Dota 7029 keeps the base bite cadence so only 2 bites land (60 post-MR), whereas dotaoss
    // compresses all 6 bites into the shortened window (186 post-MR).
    let (mut s, [p, sb]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(6).learn(Ab::DISMEMBER, 1),
        Seat::dire(HeroId::SPIRIT_BREAKER)
            .east(150)
            .level(7)
            .learn(Ab::BULLDOZE, 4)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control without Bulldoze: full 6 bites over 2.75s.
    let m0 = s.checkpoint();
    s.hero(p).cast_on(Ab::DISMEMBER, sb).until_cast();
    s.advance(1.5.s());
    s.observe(sb).stunned.assert_true();
    s.advance(1.8.s());
    s.observe_damage_since(m0, sb)
        .by_ability(Ab::DISMEMBER)
        .assert_in(Interval::data(
            "Control: bare R1 Dismember 6 bites",
            182..=192,
        ));

    // Under Bulldoze (70% SR): Dismember ends by +1.5s and deals only 2 bites (live 60, Rust 186).
    s.hero(p).refresh_hero(true, true);
    s.hero(sb).at(arena_east(150)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(sb).cast(Ab::BULLDOZE).until_cast();
    let m1 = s.checkpoint();
    s.hero(p).cast_on(Ab::DISMEMBER, sb).until_cast();
    s.advance(1.5.s());
    s.observe(sb).stunned.assert_false();
    s.observe_damage_since(m1, sb)
        .by_ability(Ab::DISMEMBER)
        .assert_in(Interval::data(
            "R1 Dismember under 70% SR delivers 2 bites (live 60, Rust 186)",
            56..=66,
        ));
}

#[test]
fn dismember_continues_when_victim_is_force_staffed_away() {
    // Positive control: Dismember stuns Axe and holds `modifier_pudge_dismember`.
    // Failing contract: when an enemy ally Force Staffs Axe 600u away (> 450u), live Dota 7029
    // keeps Dismember channeling (Axe remains stunned at +1.0s), while dotaoss breaks the channel.
    let (mut s, [p, axe, helper]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(6).learn(Ab::DISMEMBER, 1),
        Seat::dire(HeroId::AXE)
            .east(120)
            .facing(arena_east(1000))
            .item("item_heart"),
        Seat::dire(HeroId::LION).east(250).item("item_force_staff"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(p).cast_on(Ab::DISMEMBER, axe).until_cast();
    s.advance(100.ms());
    // Control: Axe is dismembered before Force Staff.
    s.observe(axe).has_effect(Ef::DISMEMBERED).assert_true();
    s.hero(helper)
        .use_item_on("item_force_staff", axe)
        .until_cast();
    s.advance(1.0.s());
    s.observe(axe).pos.assert_outside(arena_east(0), fx(550));
    s.observe(axe).has_effect(Ef::DISMEMBERED).assert_true();
    s.observe(axe).stunned.assert_true();
}

/// Equipping Aghanim's Scepter while Rot is active immediately widens Rot's aura radius from 250u
/// to 450u without requiring a manual re-toggle; live Dota 7029 caches the 250u radius on toggle-on.
#[test]
fn rot_widens_radius_immediately_when_scepter_is_equipped_mid_toggle() {
    let (mut s, [p, foe_in, foe_out]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE).level(10).learn(Ab::ROT, 4),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(150)
            .item("item_vitality_booster")
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LINA)
            .level(1)
            .east(380)
            .item("item_vitality_booster")
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(p).cast(Ab::ROT);
    s.advance(200.ms());
    s.observe(foe_in).has_effect(Ef::ROT).assert_true();
    s.observe(foe_out).has_effect(Ef::ROT).assert_false();

    // Equip Scepter while Rot remains toggled ON: radius widens immediately to 450u and hits foe_out.
    let m = s.checkpoint();
    s.hero(p).item("item_ultimate_scepter");
    s.advance(1.1.s());
    s.observe(foe_out)
        .has_effect(Ef::ROT)
        .expect_dota_bug(
            "dota-742a-7029-pudge-rot-scepter-radius-stale-mid-toggle",
            "Equipping Scepter widens active Rot immediately to 450u (live 7029 keeps cached 250u until re-toggle)",
        )
        .assert_true();
    s.observe_damage_since(m, foe_out)
        .by_ability(Ab::ROT)
        .expect_dota_bug(
            "dota-742a-7029-pudge-rot-scepter-radius-stale-mid-toggle",
            "Equipping Scepter widens active Rot immediately to 450u (live 7029 keeps cached 250u until re-toggle)",
        )
        .assert_in(Interval::data("Scepter Rot damages foe_out at 380u", 100..=250));
}

/// The first bite comes with the hold and the sixth as the 2.75 s end, so one each 0.55 s: at 0,
/// 0.55, 1.1, 1.65, 2.2 and 2.75. A sixth of the channel apart the last would come at 2.29.
#[test]
#[ignore = "pv3 RED: Dismember's bites fill the whole channel (live at 0, 17, 33, 49, 65 and 81 ticks; dotaoss the sixth at 69)"]
fn dismember_spreads_its_bites_over_the_whole_channel() {
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(18)
            .learn(Ab::DISMEMBER, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .level(18)
            .east(150)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(pudge)
        .cast_on(Ab::DISMEMBER, foe)
        .until_effect(foe, Ef::DISMEMBERED);
    s.advance(2400.ms());
    // Control: the hold is not over.
    s.observe(foe).has_effect(Ef::DISMEMBERED).assert_true();
    let mark = s.checkpoint();
    s.advance(600.ms());
    s.observe(foe).has_effect(Ef::DISMEMBERED).assert_false();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::DISMEMBER)
        .assert_gt(0);
}

/// What is held is let go by a dispel, a death or the end of the channel. A friend who swaps
/// places with it 1350 units away does not end the hold.
#[test]
#[ignore = "pv3 RED: Dismember keeps hold of a target carried far away (live held from 3500; dotaoss lets go past 1050)"]
fn dismember_keeps_hold_of_a_target_swapped_far_away() {
    let (mut s, [pudge, foe, friend]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(18)
            .learn(Ab::DISMEMBER, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .level(18)
            .east(150)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .level(18)
            .east(1350)
            .facing(ARENA_WEST)
            .learn(Ab::NETHER_SWAP, 3)
            .item("item_aether_lens")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(pudge)
        .cast_on(Ab::DISMEMBER, foe)
        .until_effect(foe, Ef::DISMEMBERED);
    s.hero(friend).cast_on(Ab::NETHER_SWAP, foe).until_cast();
    s.advance(500.ms());
    // Control: the swap took him away.
    s.observe(foe)
        .pos
        .assert_outside(ARENA_WEST, Fixed::from_int(1200));
    s.observe(foe).has_effect(Ef::DISMEMBERED).assert_true();
}
