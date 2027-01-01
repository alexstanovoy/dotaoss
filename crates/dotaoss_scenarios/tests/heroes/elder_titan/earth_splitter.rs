//! Elder Titan Earth Splitter tests: all ranks, 2.718s delay timeline, max-HP 50/50 physical+magical
//! split, Natural Order synergy, Kaya amp, BKB pierce, pull geometry, crack width + Gleipnir,
//! L25R -60s CD + Octarine, dispel, status resist, TP interrupt, owner death, Refresher, Aegis (build 7029).

use dotaoss_core::NeutralKind;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Ticks, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

use super::{et_passive_vs, fx};

#[test]
fn elder_titan_earth_splitter_all_ranks_mana_cd_delay_timeline_max_hp_damage_and_slow() {
    // Earth Splitter: mana 125/175/225, CD 100/95/90 (L25R -60s -> 40/35/30; Octarine 20% -> 24s).
    // Damage: 34% / 42% / 50% of target's MAX HP (50% Physical + 50% Magical).
    // Target: L1 Pudge + Heart (1500 HP, armor 13/6 -> 100/113, MR 27% -> 0.73, MS 280), set to 900 HP.
    //   R1 (34% = 510): 412 dmg; slow 40% -> 168 MS for 3.0s
    //   R2 (42% = 630): 509 dmg; slow 45% -> 154 MS for 4.0s
    //   R3 (50% = 750): 606 dmg; slow 50% -> 140 MS for 5.0s
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN).level(25),
        Seat::dire(HeroId::PUDGE)
            .offset(500, 180)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(foe).max_hp.assert_eq(1500);

    let cases: [(i32, u64, i32, i32, u64); 3] = [
        (125, 100, 412, 168, 3000),
        (175, 95, 509, 154, 4000),
        (225, 90, 606, 140, 5000),
    ];

    for (mana_cost, cd_s, exp_dmg, slow_ms, slow_dur_ms) in cases {
        s.hero(et)
            .learn(Ab::EARTH_SPLITTER, 1)
            .refresh_hero(true, true)
            .set_vitals(None, Some(400));
        s.hero(foe)
            .at(arena_offset(500, 180))
            .dispel(true, false)
            .set_vitals(Some(900), None);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(et)
            .cast_on(Ab::EARTH_SPLITTER, arena_east(800))
            .until_cast();
        s.observe(et).mana.assert_in(Interval::data(
            "Earth Splitter mana cost spent",
            (400 - mana_cost)..=(400 - mana_cost + 3),
        ));
        s.observe(et)
            .ability(Ab::EARTH_SPLITTER)
            .cooldown
            .assert_in(Interval::data(
                "Earth Splitter CD",
                (cd_s * 1000 - 300).ms()..=(cd_s * 1000).ms(),
            ));

        // Timeline read 1 (at 2.3s, before 2.718s crack_time): no damage, no pull, no slow.
        s.advance(2.3.s());
        s.observe_damage_since(m, foe).assert_eq(0);
        s.observe(foe).has_effect(Ef::EARTH_SPLITTER).assert_false();
        s.observe(foe).pos.assert_within(
            arena_offset(500, 180),
            Interval::data("Not pulled before crack detonation", fx(0)..=fx(10)),
        );

        // Timeline read 2 (wait detonation): damage + pull to centerline + slow!
        s.wait_effect(foe, Ef::EARTH_SPLITTER);
        s.observe_damage_since(m, foe)
            .by_ability(Ab::EARTH_SPLITTER)
            .assert_in(Interval::data(
                "Earth Splitter max-HP 50/50 Phys+Mag damage vs 1500 HP Pudge",
                (exp_dmg - 2)..=(exp_dmg + 2),
            ));
        s.observe(foe).move_speed.assert_eq(fx(slow_ms));
        s.observe(foe).pos.assert_within(
            Vec2 {
                x: arena_east(500).x,
                y: ARENA_WEST.y,
            },
            Interval::data(
                "Earth Splitter pulls perpendicular to crack centerline",
                fx(0)..=fx(25),
            ),
        );

        // Timeline read 3 (slow duration): active 300ms before end, gone 300ms after end.
        s.advance((slow_dur_ms - 300).ms());
        s.observe(foe).has_effect(Ef::EARTH_SPLITTER).assert_true();
        s.advance(600.ms());
        s.observe(foe).has_effect(Ef::EARTH_SPLITTER).assert_false();
    }

    // L25R (-60s CD: 90s -> 30s) + Octarine Core (20% CDR: 30 * 0.8 = 24.0s).
    s.hero(et)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(800))
        .until_cast();
    s.observe(et)
        .ability(Ab::EARTH_SPLITTER)
        .cooldown
        .assert_in(Interval::data(
            "L25R Earth Splitter 30s CD",
            29.7.s()..=30.0.s(),
        ));

    s.hero(et)
        .item(ItemId::OCTARINE_CORE)
        .refresh_hero(true, true)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(800))
        .until_cast();
    s.observe(et)
        .ability(Ab::EARTH_SPLITTER)
        .cooldown
        .assert_in(Interval::data(
            "L25R + Octarine (20% CDR) 24.0s CD",
            23.7.s()..=24.1.s(),
        ));
}

#[test]
fn elder_titan_earth_splitter_natural_order_synergy_kaya_and_bkb_pierce() {
    // 1. Natural Order R4 strips Pudge's base armor & MR to 0 -> R3 Earth Splitter = full 750 damage!
    // 2. With Kaya (+6% spell amp): 750 * 1.06 = 795..=796 damage!
    // 3. BKB'd enemy (Heart + BKB = 1700 HP): pierces BKB -> pulls + slows +
    //    Phys (425*1.06*100/113 = 398.7) + 60%-MR Mag (425*1.06*0.73*0.40 = 131.5) = 530..=532!
    let (mut s, [et, foe_no, foe_bkb]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(18)
            .skills(&[(Ab::NATURAL_ORDER, 4), (Ab::EARTH_SPLITTER, 3)]),
        Seat::dire(HeroId::PUDGE).east(250).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(700, 180)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    s.advance(600.ms());
    s.observe(foe_no).armor.assert_eq(fx(0));

    // 1. Natural Order R4 + Earth Splitter R3 = 750 damage.
    let m1 = s.checkpoint();
    s.hero(et)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(800))
        .until_cast();
    s.wait_effect(foe_no, Ef::EARTH_SPLITTER);
    s.observe_damage_since(m1, foe_no)
        .by_ability(Ab::EARTH_SPLITTER)
        .assert_in(Interval::data(
            "R3 Earth Splitter + R4 Natural Order = 50% of 1500 HP",
            749..=751,
        ));

    // 2. Add Kaya (+6% spell amp) -> 795..=796 on foe_no, and activate BKB on foe_bkb (1700 HP -> 531)!
    s.hero(et).item(ItemId::KAYA).refresh_hero(true, true);
    s.hero(foe_no).dispel(true, false).set_pools(100, 100);
    s.hero(foe_bkb)
        .at(arena_offset(700, 180))
        .dispel(true, false)
        .set_pools(100, 100);
    s.advance(100.ms());

    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    let m2 = s.checkpoint();
    s.hero(et)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(800))
        .until_cast();
    s.wait_effect(foe_bkb, Ef::EARTH_SPLITTER);

    s.observe_damage_since(m2, foe_no)
        .by_ability(Ab::EARTH_SPLITTER)
        .assert_in(Interval::data(
            "R3 Earth Splitter + Natural Order + Kaya (+6%)",
            794..=797,
        ));

    // BKB'd target IS pulled to centerline and slowed!
    s.observe(foe_bkb).debuff_immune.assert_true();
    s.observe(foe_bkb).move_speed.assert_eq(fx(140));
    s.observe(foe_bkb).pos.assert_within(
        Vec2 {
            x: arena_east(700).x,
            y: ARENA_WEST.y,
        },
        Interval::data(
            "Earth Splitter pulls BKB'd enemy to centerline",
            fx(0)..=fx(25),
        ),
    );
    s.observe_damage_since(m2, foe_bkb)
        .by_ability(Ab::EARTH_SPLITTER)
        .assert_in(Interval::data(
            "R3 Earth Splitter + Kaya vs BKB'd 1700 HP Pudge (Phys 399 + Mag 132 = 531)",
            529..=533,
        ));
}

#[test]
fn elder_titan_earth_splitter_width_boundary_gleipnir_dispel_and_status_resist() {
    // crack_width = 315 (+ hull 24 = 339); Gleipnir (+60) -> 375 (+ hull 24 = 399, or 375 center-to-center).
    // Test 320 (inside bare), 355 (outside bare, inside Gleipnir), 420 (outside Gleipnir).
    // Slow is Basic dispellable and reduced by Status Resistance (S&Y 20%: 5.0s -> 4.0s).
    let (mut s, [et, inside, mid, outside]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(18)
            .learn(Ab::EARTH_SPLITTER, 3),
        Seat::dire(HeroId::PUDGE)
            .offset(500, 310)
            .items([ItemId::HEART, ItemId::SANGE_AND_YASHA]),
        Seat::dire(HeroId::PUDGE)
            .offset(700, 355)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(900, 420)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Bare: 310 inside, 355 and 420 outside.
    s.hero(et)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(1000))
        .until_cast();
    s.wait_effect(inside, Ef::EARTH_SPLITTER);
    s.observe(mid).has_effect(Ef::EARTH_SPLITTER).assert_false();
    s.observe(outside)
        .has_effect(Ef::EARTH_SPLITTER)
        .assert_false();

    // S&Y 20% status resist shortens 5.0s slow to 4.0s (still slowed at 3.6s, gone at 4.3s).
    s.advance(3.6.s());
    s.observe(inside)
        .has_effect(Ef::EARTH_SPLITTER)
        .assert_true();
    s.advance(700.ms());
    s.observe(inside)
        .has_effect(Ef::EARTH_SPLITTER)
        .assert_false();

    // With Gleipnir (+60 -> 375): 355 now hit, 420 still missed; Basic dispel removes slow!
    s.hero(et).item("item_gungir").refresh_hero(true, true);
    s.hero(et)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(1000))
        .until_cast();
    s.wait_effect(mid, Ef::EARTH_SPLITTER);
    s.observe(outside)
        .has_effect(Ef::EARTH_SPLITTER)
        .assert_false();

    s.hero(mid).dispel(false, false);
    s.advance(100.ms());
    s.observe(mid).has_effect(Ef::EARTH_SPLITTER).assert_false();
}

#[test]
fn elder_titan_earth_splitter_owner_death_refresher_and_aegis() {
    // 1. Refresher double-cast spawns two independent cracks that both deal full damage.
    // 2. ET dying during the 2.718s crack delay does NOT cancel detonation!
    // 3. Lethal Earth Splitter triggers Aegis reincarnation cleanly.
    let (mut s, [et, foe]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(18)
            .learn(Ab::EARTH_SPLITTER, 3)
            .item("item_refresher")
            .item("item_mystic_staff"),
        Seat::dire(HeroId::PUDGE)
            .offset(500, 150)
            .items([ItemId::HEART, ItemId::AEGIS]),
    ])
    .passive()
    .build();

    // 1. Refresher double-cast (staggered by 0.5s): both cracks detonate for ~606 each (~1212 total).
    let m_dbl = s.checkpoint();
    s.hero(et)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(800))
        .until_cast();
    s.hero(et).use_item("item_refresher").until_cast();
    s.advance(500.ms());
    s.hero(et)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(800))
        .until_cast();
    s.wait_effect(foe, Ef::EARTH_SPLITTER);
    // 2nd crack was cast 0.5s + 0.4s cast_point = 0.9s after 1st -> wait 1.3s for both to land!
    s.advance(1.3.s());
    s.observe_damage_since(m_dbl, foe)
        .by_ability(Ab::EARTH_SPLITTER)
        .assert_in(Interval::data(
            "Refresher double Earth Splitter (~606 x 2)",
            1208..=1216,
        ));

    // 2. ET dies 0.5s after casting while foe is at 100 HP with Aegis -> crack still detonates and pops Aegis!
    s.hero(et).refresh_hero(true, true);
    s.hero(foe)
        .at(arena_offset(500, 150))
        .dispel(true, false)
        .set_vitals(Some(100), None);
    s.advance(100.ms());
    s.hero(et)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(800))
        .until_cast();
    s.advance(500.ms());
    s.hero(et).suicide();
    s.wait_death(et);
    // Crack detonates at ~2.72s -> Aegis consumed, reincarnates after 5s -> alive with full HP!
    s.advance(2.6.s());
    s.observe(foe).item(ItemId::AEGIS).has.assert_false();
    s.advance(5.5.s());
    s.observe(foe).alive.assert_true();
    s.observe(foe).hp.assert_eq(1500);
}

#[test]
fn elder_titan_earth_splitter_pull_interrupts_enemy_tp_scroll() {
    // Control: Earth Splitter pulls foe to centerline (y = ARENA_WEST.y) and slows foe.
    // On live Dota 7029: the forced pull cancels foe's in-progress TP Scroll channel, so foe stays at +500!
    // On dotaoss: foe finishes TP Scroll and teleports back to Dire fountain (> 2000u away).
    let (mut s, [et, foe]) = et_passive_vs(HeroId::PUDGE, 500, 18, &[(Ab::EARTH_SPLITTER, 3)]);
    s.hero(foe)
        .at(arena_offset(500, 180))
        .item(ItemId::HEART)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true);

    s.hero(et)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(800))
        .until_cast();
    s.advance(1.5.s());
    s.hero(foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, Vec2::from_ints(15_000, 15_000));
    s.wait_effect(foe, Ef::EARTH_SPLITTER);
    // Positive control: Earth Splitter hit and slowed foe.
    s.observe(foe).move_speed.assert_eq(fx(140));
    // Wait past TP completion time (2.5s more): TP was interrupted, so foe stays at centerline (+500)!
    s.advance(2.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(500),
        Interval::data("Earth Splitter pull interrupts TP Scroll", fx(0)..=fx(100)),
    );
}

/// Live build 7029: the crack lights a further 200 units (500 around) every 0.22 s, its fourth,
/// seventh and tenth steps 20, 40 and 60 ticks after the first: twenty apart, not three times seven.
#[test]
fn elder_titan_earth_splitter_sight_runs_down_the_crack_every_220_ms() {
    let (mut s, [et, near, middle, far]) = TestServer::arena([
        Seat::rad(HeroId::ELDER_TITAN)
            .level(18)
            .learn(Ab::EARTH_SPLITTER, 3),
        Seat::dire(HeroId::PUDGE).east(1250),
        Seat::dire(HeroId::PUDGE).east(1850),
        Seat::dire(HeroId::PUDGE).east(2450),
    ])
    .all_vision(false)
    .night()
    .passive()
    .build();
    s.advance(1.s());
    let foes = [near, middle, far];
    for foe in foes {
        s.observe_visible(et, foe).assert_eq(false);
    }

    s.hero(et)
        .cast_on(Ab::EARTH_SPLITTER, arena_east(2000))
        .until_cast();
    let mut lit = [None; 3];
    for tick in 0..=70_u32 {
        for (first, foe) in lit.iter_mut().zip(foes) {
            if first.is_none() && s.observe_visible(et, foe).value() {
                *first = Some(tick);
            }
        }
        s.advance(s.ticks_to_dur(Ticks::new(1)));
    }
    let [Some(near), Some(middle), Some(far)] = lit else {
        panic!("the crack lit not all of them: {lit:?}");
    };
    assert_eq!([middle - near, far - middle], [20, 20], "{lit:?}");
}

/// Casts `spell` on a neutral of `kind` and tells the damage it dealt by the end of `wait`.
fn cast_on_neutral(caster: Seat, spell: Ab, kind: NeutralKind, wait: u64) -> TestServer {
    let (mut s, [hero, _foe]) = TestServer::arena([caster, Seat::dire(HeroId::PUDGE).east(1900)])
        .passive()
        .build();
    let creep = s.spawn_demo_neutral_at(hero, kind, arena_east(320));
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(hero).cast_on(spell, arena_east(320)).until_cast();
    s.advance(wait.ms());
    let struck = s.observe_damage_since(mark, creep).by_ability(spell);
    if kind.def().ancient {
        struck.assert_eq(0);
    } else {
        struck.assert_gt(0);
    }
    s
}

#[test]
#[ignore = "pv3 RED: Earth Splitter leaves ancient creeps alone (live 0 damage and no slow; dotaoss 703)"]
fn earth_splitter_leaves_an_ancient_creep_alone() {
    let titan = || {
        Seat::rad(HeroId::ELDER_TITAN)
            .level(20)
            .learn(Ab::EARTH_SPLITTER, 3)
    };
    cast_on_neutral(titan(), Ab::EARTH_SPLITTER, NeutralKind::CentaurKhan, 3000);
    cast_on_neutral(titan(), Ab::EARTH_SPLITTER, NeutralKind::BlackDragon, 3000);
}
