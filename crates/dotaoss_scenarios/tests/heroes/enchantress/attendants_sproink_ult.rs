//! Enchantress E (Nature's Attendants), D (Sproink Shard), F (Little Friends Scepter), and
//! R (Untouchable) tests (build 7029).

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot, Team, TickRate,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::spirit_bear_at;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east, offset,
};

use super::{ench_passive_vs, ench_vs, fx};

#[test]
fn enchantress_natures_attendants_rank_sweep_timeline_and_duration() {
    // Build 7029: mana 140, CD 35s, interval 0.5s, 9 wisps.
    //   R1: 4 HP/s/wisp = 18/pulse, 7s; R2: 36/pulse, 9s; R3: 54/pulse, 11s; R4: 72/pulse, 13s.
    let (mut s, [e, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(10)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::PUGNA)
            .east(150)
            .level(1)
            .items([
                "item_vitality_booster",
                "item_vitality_booster",
                "item_vitality_booster",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(1200).held().no_auto_attack(),
    ])
    .build();
    s.observe(e).max_mana.assert_eq(771);

    // R1 timeline: +0.6s (1 pulse), +1.6s (3 pulses), +4.1s (8 pulses), ended by +7.8s.
    s.hero(e)
        .learn(Ab::NATURES_ATTENDANTS, 1)
        .refresh_hero(true, true);
    s.set_hp(ally, 100);
    s.hero(e).cast(Ab::NATURES_ATTENDANTS).until_cast();
    s.observe(e).mana.assert_eq(771 - 140);
    s.observe(e)
        .ability(Ab::NATURES_ATTENDANTS)
        .cooldown
        .assert_tick_deadline(35.s(), TickRate::DOTA, "Nature's Attendants CD");
    s.observe(e)
        .has_effect(Ef::NATURES_ATTENDANTS)
        .assert_true();

    s.advance(600.ms());
    s.observe(ally).hp.assert_in(Interval::data(
        "R1 Attendants +0.6s (1 pulse * 18 + ~1.3 regen)",
        118..=121,
    ));
    s.advance(1.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "R1 Attendants +1.6s (3 pulses * 18 + ~3.4 regen)",
        156..=160,
    ));
    s.advance(2.5.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "R1 Attendants +4.1s (8 pulses * 18 + ~8.8 regen)",
        251..=256,
    ));
    s.advance(3.7.s());
    s.observe(e)
        .has_effect(Ef::NATURES_ATTENDANTS)
        .assert_false();

    // R2 (36/pulse, 9s), R3 (54/pulse, 11s), R4 (72/pulse, 13s): 2 pulses (+1.1s) and duration.
    let checks: [(i32, i32, u64); 3] = [(72, 76, 9_000), (108, 113, 11_000), (144, 149, 13_000)];
    for (lo, hi, dur_ms) in checks {
        s.hero(e)
            .learn(Ab::NATURES_ATTENDANTS, 1)
            .refresh_hero(true, true);
        s.set_hp(ally, 100);
        s.hero(e).cast(Ab::NATURES_ATTENDANTS).until_cast();
        s.advance(1.1.s());
        s.observe(ally).hp.assert_in(Interval::data(
            "Attendants 2 pulses + regen",
            (100 + lo)..=(100 + hi),
        ));
        s.advance(std::time::Duration::from_millis(dur_ms - 1_400));
        s.observe(e)
            .has_effect(Ef::NATURES_ATTENDANTS)
            .assert_true();
        s.advance(1.s());
        s.observe(e)
            .has_effect(Ef::NATURES_ATTENDANTS)
            .assert_false();
    }
}

#[test]
fn enchantress_natures_attendants_r1_fires_15_pulses_total() {
    // R1: 9 wisps * 4 HP/s * 0.5s = 18 HP a pulse, heal_duration 7s, first pulse 0.5s after the cast.
    // Live Dota 7029: +268 at 7.25s (14 pulses = 252 + regen) with the buff still on, then +287 at 7.75s
    // (15th pulse) with the buff gone. dotaoss: +268, then only regen (+269).
    let (mut s, [e, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(10)
            .skills(&[(Ab::NATURES_ATTENDANTS, 1)])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::PUGNA)
            .east(150)
            .level(1)
            .items(["item_vitality_booster", "item_vitality_booster"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(1200).held().no_auto_attack(),
    ])
    .build();

    s.set_hp(ally, 100);
    let h0 = s.observe(ally).hp;
    s.hero(e).cast(Ab::NATURES_ATTENDANTS).until_cast();
    s.advance(600.ms());
    (s.observe(ally).hp - h0.clone()).assert_in(Interval::data(
        "R1 pulse 1 = 18 + 1..2 regen (set_hp costs dotaoss one extra tick)",
        19..=20,
    ));

    // Control (both engines): 14 pulses by 7.25s, buff still on.
    s.advance(6650.ms());
    (s.observe(ally).hp - h0.clone()).assert_eq(268);
    s.observe(e)
        .has_effect(Ef::NATURES_ATTENDANTS)
        .assert_true();

    // Live Dota 7029: the 15th pulse lands by 7.75s and the buff is gone.
    s.advance(500.ms());
    s.observe(e)
        .has_effect(Ef::NATURES_ATTENDANTS)
        .assert_false();
    (s.observe(ally).hp - h0).assert_eq(287);
}

#[test]
fn enchantress_natures_attendants_talents_ms_heal_and_wisps() {
    let (mut s, [e, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(20)
            .skills(&[(Ab::NATURES_ATTENDANTS, 4)])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::PUGNA)
            .east(150)
            .level(1)
            .items([
                "item_vitality_booster",
                "item_vitality_booster",
                "item_vitality_booster",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(1200).held().no_auto_attack(),
    ])
    .build();

    s.hero(e)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>());
    s.observe(e).move_speed.assert_eq(fx(320));
    s.set_hp(ally, 100);
    s.hero(e).cast(Ab::NATURES_ATTENDANTS).until_cast();
    s.observe(e).move_speed.assert_eq(fx(350));
    s.advance(600.ms());
    s.observe(ally).hp.assert_in(Interval::data(
        "L15L (+8 heal/s/wisp) 1 pulse = 108 + regen",
        208..=211,
    ));

    s.advance(13.5.s());
    s.observe(e)
        .has_effect(Ef::NATURES_ATTENDANTS)
        .assert_false();
    s.observe(e).move_speed.assert_eq(fx(320));

    s.hero(e)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.set_hp(ally, 100);
    s.hero(e).cast(Ab::NATURES_ATTENDANTS).until_cast();
    s.advance(600.ms());
    s.observe(ally).hp.assert_in(Interval::data(
        "L15L + L20R (18 wisps * 12/pulse) 1 pulse = 216 + regen",
        316..=319,
    ));
}

#[test]
fn enchantress_natures_attendants_refresher_stacks_independent_clouds() {
    // R4: 9 wisps * 16 HP/s * 0.5s = 72 HP a pulse, first pulse 0.5s after each cast.
    // Cloud 1 starts at T0, cloud 2 at T1 = T0 + 0.3s cast point + Refresher frames. Reading at
    // T1 + 0.85s sits >= 0.15s from every pulse: cloud 1 pulsed at T0+0.5 and T0+1.0, cloud 2 at T1+0.5.
    // Live Dota 7029: 3 pulses (216 + regen). dotaoss replaced cloud 1 before its first pulse: 1 pulse.
    let (mut s, [e, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(10)
            .skills(&[(Ab::NATURES_ATTENDANTS, 4)])
            .items(["item_refresher"])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::PUGNA)
            .east(150)
            .level(1)
            .items([
                "item_vitality_booster",
                "item_vitality_booster",
                "item_vitality_booster",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(1200).held().no_auto_attack(),
    ])
    .build();

    // Control (both engines): one cast pulses once by +0.6s.
    s.set_hp(ally, 100);
    let h0 = s.observe(ally).hp;
    s.hero(e).cast(Ab::NATURES_ATTENDANTS).until_cast();
    s.advance(600.ms());
    (s.observe(ally).hp - h0).assert_in(Interval::data(
        "R4 pulse 1 = 72 + 1..2 regen (set_hp costs dotaoss one extra tick)",
        73..=74,
    ));

    s.advance(13.5.s());
    s.observe(e)
        .has_effect(Ef::NATURES_ATTENDANTS)
        .assert_false();
    s.hero(e).refresh_hero(true, true);
    s.set_hp(ally, 100);
    let h1 = s.observe(ally).hp;
    s.hero(e).cast(Ab::NATURES_ATTENDANTS).until_cast();
    s.hero(e).use_item("item_refresher").until_cast();
    s.hero(e).cast(Ab::NATURES_ATTENDANTS).until_cast();
    s.advance(850.ms());
    (s.observe(ally).hp - h1).assert_in(Interval::data(
        "3 pulses = 216 + 3..4 regen over the ~1.5s since set_hp",
        219..=220,
    ));
}

#[test]
fn enchantress_natures_attendants_persists_after_owner_death() {
    let (mut s, [e, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(10)
            .skills(&[(Ab::NATURES_ATTENDANTS, 4)])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::PUGNA)
            .east(150)
            .level(1)
            .items(["item_vitality_booster", "item_vitality_booster"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(1200).held().no_auto_attack(),
    ])
    .build();

    s.set_hp(ally, 100);
    s.hero(e).cast(Ab::NATURES_ATTENDANTS).until_cast();
    s.advance(600.ms());
    s.observe(ally).hp.assert_in(Interval::data(
        "Alive Attendants control pulse (72)",
        172..=175,
    ));

    s.hero(e).suicide();
    s.wait_death(e);
    s.set_hp(ally, 100);
    s.advance(1.1.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Attendants persists after Enchantress death (2 pulses = 144 + regen)",
        244..=249,
    ));
}

#[test]
fn enchantress_natures_attendants_radius_boundary_and_gleipnir_aoe() {
    let (mut s, [e, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(10)
            .skills(&[(Ab::NATURES_ATTENDANTS, 4)])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::PUGNA)
            .east(310)
            .level(1)
            .items(["item_vitality_booster"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(1200).held().no_auto_attack(),
    ])
    .build();

    s.set_hp(ally, 100);
    s.hero(e).cast(Ab::NATURES_ATTENDANTS).until_cast();
    s.advance(600.ms());
    s.observe(ally).hp.assert_in(Interval::data(
        "Outside 275u radius: no Attendants pulse",
        100..=103,
    ));

    s.hero(ally).at(arena_east(250)).hold();
    s.set_hp(ally, 100);
    s.advance(600.ms());
    s.observe(ally).hp.assert_in(Interval::data(
        "Inside 250u radius: 1 Attendants pulse (72)",
        172..=175,
    ));

    s.advance(13.s());
    s.hero(e).item("item_gungir").refresh_hero(true, true);
    s.hero(ally).at(arena_east(310)).hold();
    s.set_hp(ally, 100);
    s.hero(e).cast(Ab::NATURES_ATTENDANTS).until_cast();
    s.advance(600.ms());
    s.observe(ally).hp.assert_in(Interval::data(
        "Gleipnir (+60 AoE -> 335u) heals ally at 310u",
        172..=175,
    ));
}

#[test]
fn enchantress_natures_attendants_bkb_holy_locket_skadi_and_break() {
    let (mut s, [e, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(10)
            .skills(&[(Ab::NATURES_ATTENDANTS, 4)])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::PUGNA)
            .east(150)
            .level(1)
            .items([
                "item_vitality_booster",
                "item_vitality_booster",
                "item_black_king_bar",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .items(["item_skadi"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.set_hp(ally, 100);
    s.hero(e).cast(Ab::NATURES_ATTENDANTS).until_cast();
    s.advance(600.ms());
    s.observe(ally).hp.assert_in(Interval::data(
        "Attendants heals BKB ally (72 + regen)",
        172..=175,
    ));

    s.hero(e).break_passives(3.s());
    s.set_hp(ally, 100);
    s.advance(600.ms());
    s.observe(ally).hp.assert_in(Interval::data(
        "Active Attendants continues pulsing under Break",
        172..=175,
    ));

    s.wait_status_end(ally, StatusFlags::DEBUFF_IMMUNE);
    s.hero(foe).attack(ally).until_hit_on(ally);
    s.hero(foe).stop();
    s.set_hp(ally, 100);
    s.advance(600.ms());
    s.observe(ally).hp.assert_in(Interval::data(
        "Skadi (-50% restoration) halves R4 Attendants pulse (72 -> 36 + regen)",
        135..=138,
    ));

    s.advance(8.s());
    s.observe(e)
        .has_effect(Ef::NATURES_ATTENDANTS)
        .assert_false();
    s.hero(e)
        .item("item_holy_locket")
        .refresh_hero(true, true)
        .cast(Ab::NATURES_ATTENDANTS)
        .until_cast();
    s.set_hp(ally, 100);
    s.advance(600.ms());
    s.observe(ally).hp.assert_in(Interval::data(
        "Holy Locket (+10% passive heal amp) boosts R4 Attendants pulse (72 -> 79.2 + regen)",
        179..=183,
    ));
}

#[test]
fn enchantress_sproink_shard_distance_disjoint_and_two_free_impetus_spears() {
    // Place foe1 at east(900) (500u < 575u attack range so Enchantress never walks forward!) and
    // foe2 at east(1040) (640u > 575 base range, <= 675 Sproink bonus range).
    // Backward 500u hop lands cleanly at east(-100) from east(400).
    let (mut s, [e, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .east(400)
            .level(10)
            .skills(&[(Ab::IMPETUS, 1)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(900)
            .level(10)
            .skills(&[(Ab::MAGIC_MISSILE, 4)])
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(1040)
            .level(10)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(e).cast_on(Ab::IMPETUS, foe1).until_cast();
    s.wait_for_damage_on(e, foe1, 1.5.s());
    s.hero(e).stop();
    s.observe(e)
        .ability(Ab::IMPETUS)
        .cooldown
        .assert_in(Interval::data("6 s less its flight", 5.3.s()..=5.6.s()));

    let m_vs = s.checkpoint();
    let m_foe1 = s.checkpoint();
    let m_foe2 = s.checkpoint();
    s.hero(foe1).cast_on(Ab::MAGIC_MISSILE, e).until_cast();
    s.hero(e).cast(Ab::BUNNY_HOP).until_cast();
    s.observe(e)
        .ability(Ab::BUNNY_HOP)
        .cooldown
        .assert_tick_deadline(10.s(), TickRate::DOTA, "Sproink cooldown 10s");

    s.advance(1.5.s());
    s.observe(e).pos.assert_within(
        arena_east(-100),
        Interval::data("Sproink 500u backward hop (400 -> -100)", fx(0)..=fx(25)),
    );
    s.observe_damage_since(m_vs, e)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_eq(0);
    // foe1 at 900 -> 1000u separation (5% = 50); foe2 at 1040 -> 1140u separation (5% = 57).
    s.observe_damage_since(m_foe1, foe1)
        .by_ability(Ab::IMPETUS)
        .assert_in(Interval::data(
            "Sproink free R1 Impetus on foe1 (~1000u)",
            48..=53,
        ));
    s.observe_damage_since(m_foe2, foe2)
        .by_ability(Ab::IMPETUS)
        .assert_in(Interval::data(
            "Sproink free R1 Impetus on foe2 (~1140u)",
            55..=60,
        ));
}

#[test]
fn enchantress_sproink_unlearned_impetus_mana_and_cyclone_interrupt() {
    // Shadow Demon with Eul's Scepter (instant 0.0s cast point) at east(550) interrupts Sproink mid-hop.
    let (mut s, [e, sd]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .east(400)
            .level(10)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SHADOW_DEMON)
            .east(550)
            .level(10)
            .items(["item_cyclone", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(e).attack(sd).until_hit_on(sd);
    s.hero(e).stop();
    s.hero(e).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(e).cast(Ab::BUNNY_HOP).until_cast();
    s.observe(e).mana.assert_eq(771 - 60);
    s.advance(1.2.s());
    s.observe_damage_since(m1, sd)
        .by_attack()
        .assert_in(Interval::data(
            "one hit of 79..=89 through 6.3 armor",
            57..=65,
        ));
    s.observe_damage_since(m1, sd)
        .by_ability(Ab::IMPETUS)
        .assert_eq(0);

    // Eul's Cyclone (instant cast) 50ms into 0.4s hop interrupts leap before reaching -100.
    s.hero(e)
        .at(arena_east(400))
        .refresh_hero(true, true)
        .hold();
    s.hero(e).cast(Ab::BUNNY_HOP).until_cast();
    s.advance(50.ms());
    s.hero(sd).use_item_on("item_cyclone", e).until_cast();
    s.advance(3.s());
    s.observe(e).pos.assert_outside(arena_east(-100), fx(50));
}

#[test]
fn enchantress_sproink_castable_while_rooted() {
    // Sproink has no ROOT_DISABLES flag: casts & goes on 10s CD while rooted by Rod of Atos!
    let (mut s, [e, sd]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .east(400)
            .level(10)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SHADOW_DEMON)
            .east(900)
            .level(10)
            .items(["item_rod_of_atos", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(e).attack(sd).until_hit_on(sd);
    s.hero(e).stop();
    s.hero(sd).use_item_on("item_rod_of_atos", e).until_cast();
    s.advance(500.ms());
    s.observe(e).rooted.assert_true();

    s.hero(e).cast(Ab::BUNNY_HOP).until_cast();
    s.observe(e)
        .ability(Ab::BUNNY_HOP)
        .cooldown
        .assert_in(Interval::data("10 s from the hop", 9.9.s()..=10.s()));
}

#[test]
fn enchantress_little_friends_scepter_root_scaling_cap_and_self_attack() {
    let (mut s, [e, foe]) = ench_passive_vs(HeroId::LION, 500, 12, &[(Ab::ENCHANT, 4)]);
    s.hero(e).scepter();
    s.hero(foe).level(15).item(ItemId::HEART);
    s.observe(e).max_mana.assert_eq(867);

    // 1. 0 creeps: root lasts 2.0s.
    s.hero(e).cast_on(Ab::LITTLE_FRIENDS, foe).until_cast();
    s.observe(e).mana.assert_eq(867 - 75);
    s.observe(e)
        .ability(Ab::LITTLE_FRIENDS)
        .cooldown
        .assert_tick_deadline(20.s(), TickRate::DOTA, "Little Friends CD");
    s.observe(foe).rooted.assert_true();
    s.advance(1700.ms());
    s.observe(foe).rooted.assert_true();
    s.advance(600.ms());
    s.observe(foe).rooted.assert_false();

    // 2. 2 enemy Dire creeps: root lasts 3.0s, enemy creeps attack own Dire hero, frenzy lasts 6.0s.
    let c1 = s.spawn_demo_melee_creep(e, Team::Dire, arena_east(420));
    let c2 = s.spawn_demo_melee_creep(e, Team::Dire, offset(arena_east(420), 0, 100));
    s.unit(c1).hold();
    s.unit(c2).hold();
    s.hero(e).refresh_hero(true, true);
    let m_hit = s.checkpoint();
    s.hero(e).cast_on(Ab::LITTLE_FRIENDS, foe).until_cast();
    s.observe(c1).has_effect(Ef::LITTLE_FRIENDS).assert_true();
    s.wait_for_damage_on(e, foe, 2.s());
    s.observe_damage_since(m_hit, foe)
        .by_attack()
        .assert_in(Interval::data(
            "one to three creep hits of 10..=12",
            10..=36,
        ));

    s.advance(3.2.s());
    s.observe(foe).rooted.assert_false();
    s.observe(c1).has_effect(Ef::LITTLE_FRIENDS).assert_true();
    s.advance(3.5.s());
    s.observe(c1).has_effect(Ef::LITTLE_FRIENDS).assert_false();
    s.observe(c1).move_speed.assert_eq(fx(325));

    // 3. 7 creeps (spread cleanly east of foe along clear corridor east(620..1020)) -> root capped at 5.0s.
    for dx in [620, 720, 820, 920, 1020] {
        let c = s.spawn_demo_melee_creep(e, Team::Radiant, arena_east(dx));
        s.unit(c).hold();
    }
    s.hero(e).refresh_hero(true, true);
    s.hero(e).cast_on(Ab::LITTLE_FRIENDS, foe).until_cast();
    s.advance(4700.ms());
    s.observe(foe).rooted.assert_true();
    s.advance(600.ms());
    s.observe(foe).rooted.assert_false();
}

#[test]
fn enchantress_little_friends_frenzy_grants_100pct_move_speed() {
    let (mut s, [e, foe]) = ench_passive_vs(HeroId::LION, 500, 12, &[(Ab::ENCHANT, 4)]);
    s.hero(e).scepter();
    let satyr = s.spawn_demo_neutral_at(e, NeutralKind::SatyrSoulstealer, arena_east(300));
    let creep = s.spawn_demo_melee_creep(e, Team::Radiant, offset(arena_east(300), 0, 120));
    s.unit(satyr).hold();
    s.unit(creep).hold();

    s.observe(satyr).move_speed.assert_eq(fx(270));
    s.observe(creep).move_speed.assert_eq(fx(325));

    s.hero(e).cast_on(Ab::LITTLE_FRIENDS, foe).until_cast();
    s.observe(satyr)
        .has_effect(Ef::LITTLE_FRIENDS)
        .assert_true();
    s.observe(creep)
        .has_effect(Ef::LITTLE_FRIENDS)
        .assert_true();
    s.observe(satyr).move_speed.assert_eq(fx(540));
    s.observe(creep).move_speed.assert_eq(fx(550));
}

#[test]
fn enchantress_little_friends_gleipnir_radius_dispel_bkb_linkens_and_lotus() {
    let (mut s, [e, foe]) = ench_passive_vs(HeroId::SVEN, 370, 12, &[(Ab::ENCHANT, 4)]);
    s.hero(e).scepter();
    s.hero(foe)
        .item(ItemId::HEART)
        .item("item_black_king_bar")
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB);

    let far_creep = s.spawn_demo_melee_creep(e, Team::Radiant, arena_east(1600));
    s.unit(far_creep).hold();

    // 1. Linken's blocks Little Friends.
    s.hero(e).cast_on(Ab::LITTLE_FRIENDS, foe).until_cast();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("14 s from the block", 13.8.s()..=14.s()));
    s.observe(foe).rooted.assert_false();

    // 2. Without Gleipnir: far_creep at 1230u NOT frenzied; root undispellable by Lotus Basic dispel.
    s.hero(e).refresh_hero(true, true);
    s.hero(e).cast_on(Ab::LITTLE_FRIENDS, foe).until_cast();
    s.observe(foe).rooted.assert_true();
    s.observe(far_creep)
        .has_effect(Ef::LITTLE_FRIENDS)
        .assert_false();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe).rooted.assert_true();

    // 3. Lotus Echo Shell reflects Little Friends onto Enchantress even when Sven has no Scepter!
    s.hero(e).refresh_hero(true, true);
    s.hero(e).cast_on(Ab::LITTLE_FRIENDS, foe).until_cast();
    s.advance(100.ms());
    s.observe(e)
        .has_effect(Ef::LITTLE_FRIENDS_ROOT)
        .assert_true();
    s.observe(e).rooted.assert_true();
    s.advance(6.2.s()); // Echo Shell & roots expire

    // 4. With Gleipnir (+60 AoE -> 1260u): far_creep at 1230u IS frenzied!
    s.hero(e).item("item_gungir").refresh_hero(true, true);
    s.hero(e).cast_on(Ab::LITTLE_FRIENDS, foe).until_cast();
    s.observe(far_creep)
        .has_effect(Ef::LITTLE_FRIENDS)
        .assert_true();
    s.advance(2.5.s());

    // 5. BKB blocks Little Friends.
    s.hero(e).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(e)
        .try_cast_on(Ab::LITTLE_FRIENDS, foe)
        .allow_rejected();
    s.advance(200.ms());
    s.observe(foe).rooted.assert_false();
}

#[test]
fn enchantress_untouchable_rank_sweep_l25_talent_and_applied_on_attack_start() {
    let (mut s, [e, foe]) = ench_vs(HeroId::LION, 400, 25, &[]);
    s.hero(e).item(ItemId::HEART);
    s.hero(foe).item("item_moon_shard");

    // 1. Applied on attack START (at +300ms while still winding up, before hit lands!).
    s.hero(e).learn(Ab::UNTOUCHABLE, 3);
    let m0 = s.checkpoint();
    s.hero(foe).attack(e);
    s.advance(300.ms());
    s.observe(foe)
        .has_effect(Ef::UNTOUCHABLE_SLOW)
        .assert_true();
    s.observe_damage_since(m0, e).by_attack().assert_eq(0);

    // Let attack complete and verify Untouchable slow is active upon hit, then wait for expiry.
    s.wait_for_damage_on(e, e, 2.5.s());
    s.observe(foe)
        .has_effect(Ef::UNTOUCHABLE_SLOW)
        .assert_true();
    s.hero(foe).stop();
    s.advance(4.2.s());
    s.observe(foe)
        .has_effect(Ef::UNTOUCHABLE_SLOW)
        .assert_false();

    // 2. R3 (-210 AS) hits within 1.5s; R3 + L25L (-290 AS) has NOT hit at 1.5s, hits by 3.1s.
    let m_r3 = s.checkpoint();
    s.hero(foe).attack(e);
    s.advance(1.5.s());
    s.hero(foe).stop();
    s.observe_damage_since(m_r3, e)
        .by_attack()
        .assert_in(Interval::data(
            "one hit of 48..=54 through 12.6 armor",
            27..=31,
        ));

    s.advance(4.5.s());
    s.hero(e).talent(TalentSlot::of::<6>());
    let m_l25 = s.checkpoint();
    s.hero(foe).attack(e);
    s.advance(1.5.s());
    s.observe_damage_since(m_l25, e).by_attack().assert_eq(0);
    s.advance(1.6.s());
    s.hero(foe).stop();
    s.observe_damage_since(m_l25, e)
        .by_attack()
        .assert_in(Interval::data(
            "one hit of 48..=54 through 12.6 armor",
            27..=31,
        ));
}

#[test]
fn enchantress_untouchable_removed_when_attacker_cancels_windup() {
    // Control: while attacker is actively winding up (300ms into R3 slow), UNTOUCHABLE_SLOW == true.
    // After cancelling with stop() before projectile launches: live Dota 7029 removes UNTOUCHABLE_SLOW
    // immediately; DotaOSS keeps it for 4.0s.
    let (mut s, [e, foe]) = ench_vs(HeroId::LION, 400, 18, &[(Ab::UNTOUCHABLE, 3)]);
    s.hero(e).item(ItemId::HEART);
    s.hero(foe).item("item_moon_shard");

    s.hero(foe).attack(e);
    s.advance(300.ms());
    s.observe(foe)
        .has_effect(Ef::UNTOUCHABLE_SLOW)
        .assert_true();

    s.hero(foe).stop();
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::UNTOUCHABLE_SLOW)
        .assert_false();
}

#[test]
fn enchantress_untouchable_pierces_bkb_basic_dispel_and_break() {
    let (mut s, [e, foe]) = ench_vs(HeroId::LION, 400, 18, &[(Ab::UNTOUCHABLE, 3)]);
    s.hero(e).item(ItemId::HEART);
    s.hero(foe)
        .item("item_moon_shard")
        .item("item_black_king_bar")
        .item(ItemId::LOTUS_ORB);

    // 1. Pierces BKB!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(foe).attack(e).until_hit_on(e);
    s.observe(foe)
        .has_effect(Ef::UNTOUCHABLE_SLOW)
        .assert_true();

    // 2. Basic dispel (Lotus self-cast) removes Untouchable slow immediately.
    s.hero(foe).stop();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::UNTOUCHABLE_SLOW)
        .assert_false();

    // 3. Break disables Untouchable.
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.hero(e).break_passives(4.s());
    s.advance(100.ms());
    s.hero(foe).attack(e).until_hit_on(e);
    s.hero(foe).stop();
    s.observe(foe)
        .has_effect(Ef::UNTOUCHABLE_SLOW)
        .assert_false();
}

#[test]
fn enchantress_untouchable_applies_from_manta_illusion() {
    let (mut s, [e, foe]) = ench_vs(HeroId::LION, 400, 18, &[(Ab::UNTOUCHABLE, 3)]);
    s.hero(e).item(ItemId::HEART).item(ItemId::MANTA);

    // Control: Broken real Enchantress does not apply Untouchable.
    s.hero(e).break_passives(4.s());
    s.advance(100.ms());
    s.hero(foe).attack(e).until_hit_on(e);
    s.hero(foe).stop();
    s.observe(foe)
        .has_effect(Ef::UNTOUCHABLE_SLOW)
        .assert_false();

    s.wait_status_end(e, StatusFlags::BROKEN);
    s.hero(e).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(e, 0);
    let ill1 = s.illusion(e, 1);
    s.hero(e).destroy(ill1);
    s.unit(ill0).at(offset(arena_east(200), 0, 120)).hold();
    s.hero(foe).attack(ill0).until_hit_on(ill0);
    s.hero(foe).stop();
    s.observe(foe)
        .has_effect(Ef::UNTOUCHABLE_SLOW)
        .assert_true();
}

/// Dota lets Enchantress remain unstunned during Sproink.
/// Rule class is forced-movement control.
#[test]
fn dotaoss_bug_sproink_does_not_stun_enchantress() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [enchantress]) =
        TestServer::arena([Seat::rad(HeroId::ENCHANTRESS).shard().passive()]).build();
    s.hero(enchantress).cast(Ab::BUNNY_HOP).until_cast();
    s.advance(100.ms());
    s.observe(enchantress).stunned.assert_false();
}

/// Dota lets a rooted Enchantress cast Sproink and leap.
/// `crates/dotaoss_server/src/game/systems/enchantress.rs:539` refuses the cast while rooted.
/// Rule class is cast eligibility under root.
#[test]
fn dotaoss_bug_sproink_can_cast_while_enchantress_is_rooted() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::ControlKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [enchantress]) =
        TestServer::arena([Seat::rad(HeroId::ENCHANTRESS).shard().passive()]).build();
    s.hero(enchantress)
        .control(enchantress, ControlKind::Root, 3.s());
    s.observe(enchantress).rooted.assert_true();
    s.hero(enchantress).try_cast(Ab::BUNNY_HOP).allow_rejected();
    s.advance(500.ms());
    s.observe(enchantress)
        .ability(Ab::BUNNY_HOP)
        .cooldown
        .assert_in(Interval::data(
            "10 s less the half second since",
            9.4.s()..=9.6.s(),
        ));
}

/// Little Friends cast on Pudge 100 ms ago, with an allied bear and an enemy creep in reach.
fn little_friends_beside_a_bear() -> (TestServer, UnitHandle, UnitHandle, SeatHandle) {
    let (mut s, [enchantress, foe, druid]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS).level(20).scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .level(20)
            .item(ItemId::HEART),
        Seat::rad(HeroId::LONE_DRUID).east(-300).level(20),
    ])
    .passive()
    .build();
    let bear = spirit_bear_at(&mut s, druid, arena_east(200));
    let creep = s.spawn_demo_melee_creep(enchantress, Team::Dire, arena_east(800));
    s.advance(200.ms());
    s.hero(enchantress)
        .cast_on(Ab::LITTLE_FRIENDS, foe)
        .until_cast();
    s.advance(100.ms());
    (s, bear, creep, foe)
}

/// Little Friends calls creeps, and a creep-hero is none of them.
#[test]
#[ignore = "pv3 RED: Little Friends does not call a Spirit Bear (live no frenzy; dotaoss frenzies it)"]
fn little_friends_does_not_call_a_spirit_bear() {
    let (s, bear, creep, _foe) = little_friends_beside_a_bear();
    s.observe(creep)
        .has_effect(Ef::LITTLE_FRIENDS)
        .assert_true();
    s.observe(bear)
        .has_effect(Ef::LITTLE_FRIENDS)
        .assert_false();
}

/// The root lasts 2 s and half a second for every creep called: 2.5 s for the one creep here.
#[test]
#[ignore = "pv3 RED: a Spirit Bear does not lengthen Little Friends' root (live 2.5 s; dotaoss 3 s)"]
fn little_friends_root_is_not_lengthened_by_a_spirit_bear() {
    let (mut s, _bear, _creep, foe) = little_friends_beside_a_bear();
    s.advance(2.1.s());
    s.observe(foe).rooted.assert_true();
    s.advance(500.ms());
    s.observe(foe).rooted.assert_false();
}

/// Two spears fly at a foe in reach, but a disarmed Enchantress has none to throw.
#[test]
#[ignore = "pv3 RED: Sproink throws no spears while Enchantress is disarmed (live 0; dotaoss 257)"]
fn sproink_throws_no_spears_while_disarmed() {
    let (mut s, [enchantress, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(20)
            .learn(Ab::IMPETUS, 4)
            .shard(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(20)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let armed = s.checkpoint();
    s.hero(enchantress).cast(Ab::BUNNY_HOP).until_cast();
    s.advance(1500.ms());
    s.observe_damage_since(armed, foe)
        .by_ability(Ab::IMPETUS)
        .assert_gt(0);

    s.hero(enchantress)
        .at(arena_east(0))
        .face_toward(foe)
        .refresh_hero(true, true)
        .disarm_self(3.s());
    s.advance(100.ms());
    let disarmed = s.checkpoint();
    s.hero(enchantress).cast(Ab::BUNNY_HOP).until_cast();
    s.advance(1500.ms());
    s.observe_damage_since(disarmed, foe).assert_eq(0);
}

/// The spears leave at the top of the 0.4 s hop, 250 units behind where it began. At 900 speed they
/// reach a creep 300 units ahead 0.8 s after the cast.
#[test]
#[ignore = "pv3 RED: Sproink's spears leave at the top of the hop (live they land after 0.8 s; dotaoss after 0.27 s)"]
fn sproink_throws_its_spears_at_the_top_of_the_hop() {
    let (mut s, [enchantress, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(20)
            .learn(Ab::IMPETUS, 4)
            .shard(),
        Seat::dire(HeroId::PUDGE).east(1900),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(enchantress, Team::Dire, arena_east(300));
    s.advance(200.ms());
    let mark = s.checkpoint();
    s.hero(enchantress).cast(Ab::BUNNY_HOP).until_cast();
    s.advance(600.ms());
    s.observe_damage_since(mark, creep).assert_eq(0);
    s.advance(500.ms());
    s.observe_damage_since(mark, creep).assert_gt(0);
}
