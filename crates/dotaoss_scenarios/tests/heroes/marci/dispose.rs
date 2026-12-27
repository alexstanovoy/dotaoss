//! Marci Dispose (`marci_grapple`) tests: all 4 ranks, mana/CD, damage/slow/duration/airborne
//! stunned+phased, throw behind 250u, L10R +1.5s slow, L15R +115 dmg, Kaya amp, Basic dispel,
//! Status Resist, ally throw + landing AoE + Gleipnir +60 radius, BKB, Linken's, Lotus reflect,
//! TP Scroll interrupt, Astral Imprisonment interrupt, and tree felling (build 7029).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, ItemSlot, TalentSlot, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use super::fx;

const DIRE_FOUNTAIN_POS: Vec2 = Vec2::from_ints(16_368, 15_808);

#[test]
fn marci_dispose_all_ranks_mana_cd_damage_slow_duration_airborne_dispel_l10r_l15r_and_kaya() {
    // Dispose: mana 80, CD 16/14/12/10, cast range 175, air 0.5s (stunned + phased),
    // throw 250u behind Marci, damage 60/150/240/330 (+115 L15R -> 445),
    // slow 20/30/40/50%, debuff dur 3.0s (+1.5s L10R -> 4.5s), Basic dispellable.
    // Target: L1 Pudge (INT 16 -> exact 27.0% MR -> mag_mult 0.73, base MS 280).
    //   R1: 60*0.73 = 44, MS 280*0.8 = 224
    //   R2: 150*0.73 = 110, MS 280*0.7 = 196
    //   R3: 240*0.73 = 175, MS 280*0.6 = 168
    //   R4: 330*0.73 = 241, MS 280*0.5 = 140
    //   R4+L15R (445): 445*0.73 = 325; +Kaya (+6% -> 471.7*0.73 = 344)!
    let (mut s, [marci, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).level(15),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    let ranks: [(u64, i32, i32); 4] = [
        (16, 44, 224),
        (14, 110, 196),
        (12, 175, 168),
        (10, 241, 140),
    ];

    for (cd_s, exp_dmg, exp_ms) in ranks {
        s.hero(marci)
            .at(arena_east(0))
            .learn(Ab::MARCI_DISPOSE, 1)
            .refresh_hero(true, true)
            .set_vitals(None, Some(200));
        s.hero(foe).at(arena_east(150)).dispel(false, false);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(marci).cast_on(Ab::MARCI_DISPOSE, foe).until_cast();
        s.observe(marci)
            .mana
            .assert_in(Interval::data("Dispose 80 mana", 119..=123));
        s.observe(marci)
            .ability(Ab::MARCI_DISPOSE)
            .cooldown
            .assert_in(Interval::data(
                "Dispose CD",
                (cd_s * 1000 - 400).ms()..=(cd_s * 1000).ms(),
            ));

        // Mid-air (0.3s < 0.5s): stunned & phased!
        s.advance(250.ms());
        s.observe(foe).stunned.assert_true();
        s.observe(foe).phased.assert_true();

        // After landing: thrown 250u behind Marci (-250), damaged & slowed!
        s.wait_effect(foe, Ef::MARCI_DISPOSE_SLOW);
        s.observe(foe).pos.assert_within(
            arena_east(-250),
            Interval::data("Dispose lands 250u behind Marci", fx(0)..=fx(20)),
        );
        s.observe(foe).move_speed.assert_eq(fx(exp_ms));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::MARCI_DISPOSE)
            .assert_in(Interval::data(
                "Dispose magical damage vs Pudge 27% MR",
                (exp_dmg - 1)..=(exp_dmg + 1),
            ));
    }

    // Basic dispel removes Dispose slow cleanly!
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::MARCI_DISPOSE_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(280));

    // L10R (+1.5s slow -> 4.5s) + L15R (+115 dmg -> 445) + Kaya (+6% -> 471.7 * 0.73 = 344)!
    s.hero(foe).at(arena_east(150));
    s.hero(marci)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .item(ItemId::KAYA)
        .refresh_hero(true, true);
    let m_amp = s.checkpoint();
    s.hero(marci)
        .cast_on(Ab::MARCI_DISPOSE, foe)
        .until_effect(foe, Ef::MARCI_DISPOSE_SLOW);
    s.observe_damage_since(m_amp, foe)
        .by_ability(Ab::MARCI_DISPOSE)
        .assert_in(Interval::data(
            "R4+L15R+Kaya Dispose (445 * 1.06 * 0.73 = 344)",
            342..=347,
        ));

    // L10R duration timeline: still slowed at 4.0s (> 3.0s base!), expired by 4.9s!
    s.advance(4.0.s());
    s.observe(foe)
        .has_effect(Ef::MARCI_DISPOSE_SLOW)
        .assert_true();
    s.advance(900.ms());
    s.observe(foe)
        .has_effect(Ef::MARCI_DISPOSE_SLOW)
        .assert_false();

    // Status Resistance (S&Y 20%): 4.5s * 0.8 = 3.6s -> on at 3.2s, off by 4.0s!
    s.hero(foe)
        .at(arena_east(150))
        .item(ItemId::SANGE_AND_YASHA);
    s.hero(marci)
        .refresh_hero(true, true)
        .cast_on(Ab::MARCI_DISPOSE, foe)
        .until_effect(foe, Ef::MARCI_DISPOSE_SLOW);
    s.advance(3.2.s());
    s.observe(foe)
        .has_effect(Ef::MARCI_DISPOSE_SLOW)
        .assert_true();
    s.advance(800.ms());
    s.observe(foe)
        .has_effect(Ef::MARCI_DISPOSE_SLOW)
        .assert_false();
}

#[test]
fn marci_dispose_ally_throw_landing_aoe_gleipnir_bkb_linkens_lotus_and_tp_interrupt() {
    // 1. Throwing an ally deals 0 damage & no slow to ally, while damaging+slowing enemy in landing 300u AoE!
    // 2. Gleipnir (+60 AoE) expands landing radius 300 -> 360u (enemy at -250 - 345 = -595 misses bare, hits with Gleipnir).
    // 3. BKB blocks enemy Dispose movement & slow; Linken's blocks enemy Dispose; Lotus Orb reflects Dispose onto Marci!
    // 4. Dispose interrupts enemy TP Scroll channel!
    let (mut s, [marci, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .east(350)
            .level(10)
            .learn(Ab::MARCI_DISPOSE, 4),
        Seat::rad(HeroId::SVEN).east(490),
        Seat::dire(HeroId::PUDGE)
            .east(-245) // 345u west of landing (+100): outside bare 300+24=324, inside Gleipnir 360+24=384!
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // 1. Bare ally throw -> ally lands at +100 (250u behind +350) unharmed, foe at -245 (345u > 324u) misses!
    let m_ally = s.checkpoint();
    s.hero(marci).cast_on(Ab::MARCI_DISPOSE, ally).until_cast();
    s.advance(700.ms());
    s.observe(ally).pos.assert_within(
        arena_east(100),
        Interval::data("Ally thrown 250u behind Marci", fx(0)..=fx(20)),
    );
    s.observe_damage_since(m_ally, ally).assert_eq(0);
    s.observe(ally)
        .has_effect(Ef::MARCI_DISPOSE_SLOW)
        .assert_false();
    s.observe(foe)
        .has_effect(Ef::MARCI_DISPOSE_SLOW)
        .assert_false();

    // 2. Gleipnir (+60 AoE -> 360u + 24 hull = 384u): ally throw NOW damages & slows foe at -245!
    s.hero(ally).at(arena_east(490));
    s.hero(marci)
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast_on(Ab::MARCI_DISPOSE, ally)
        .until_effect(foe, Ef::MARCI_DISPOSE_SLOW);
    s.observe(foe).move_speed.assert_eq(fx(140));

    // 3. BKB blocks Dispose on foe (foe stays at +500, un-slowed).
    s.hero(ally).at(arena_east(1100));
    s.hero(foe)
        .at(arena_east(500))
        .dispel(false, false)
        .item("item_black_king_bar");
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(marci)
        .refresh_hero(true, true)
        .cast_on(Ab::MARCI_DISPOSE, foe)
        .until_cast();
    s.advance(600.ms());
    s.observe(foe).pos.assert_eq(arena_east(500));
    s.observe(foe).move_speed.assert_eq(fx(280));
    s.wait_status_end(foe, dotaoss_proto::StatusFlags::DEBUFF_IMMUNE);

    // 4. Linken's Sphere blocks enemy Dispose (foe stays at +500, Linken's goes on CD).
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(marci)
        .refresh_hero(true, true)
        .cast_on(Ab::MARCI_DISPOSE, foe)
        .until_cast();
    s.advance(400.ms());
    s.observe(foe).pos.assert_eq(arena_east(500));
    s.observe(foe)
        .has_effect(Ef::MARCI_DISPOSE_SLOW)
        .assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's triggered by Dispose",
            11.s()..=14.s(),
        ));

    // Move Linken's to backpack before Lotus & TP Scroll so refresh_hero doesn't re-arm Linken's!
    s.hero(foe)
        .move_item_to(ItemId::LINKENS_SPHERE, ItemSlot::of::<6>());
    s.advance(100.ms());

    // 5. Lotus Orb reflects Dispose -> Marci gets thrown & slowed too!
    s.hero(foe).item(ItemId::LOTUS_ORB);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(marci)
        .refresh_hero(true, true)
        .cast_on(Ab::MARCI_DISPOSE, foe)
        .until_cast();
    s.advance(700.ms());
    s.observe(marci)
        .has_effect(Ef::MARCI_DISPOSE_SLOW)
        .assert_true();

    // 6. Dispose interrupts enemy TP Scroll channel!
    s.hero(marci).at(arena_east(350)).dispel(false, false);
    s.hero(foe)
        .at(arena_east(500))
        .dispel(false, false)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh_hero(true, true);
    s.hero(foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN_POS);
    s.advance(500.ms());
    s.hero(marci)
        .refresh_hero(true, true)
        .cast_on(Ab::MARCI_DISPOSE, foe)
        .until_effect(foe, Ef::MARCI_DISPOSE_SLOW);
    s.advance(3.5.s());
    // TP was cancelled -> foe is still near +100, NOT in Dire fountain!
    s.observe(foe).pos.assert_within(
        arena_east(100),
        Interval::data("Dispose interrupted enemy TP Scroll", fx(0)..=fx(40)),
    );
}

#[test]
fn marci_dispose_banish_interrupts_throw_without_landing_slow() {
    // Astral Imprisonment mid-Dispose throw interrupts the push and prevents landing slow/damage.
    let (mut s, [marci, foe, od]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(7)
            .learn(Ab::MARCI_DISPOSE, 4),
        Seat::dire(HeroId::PUDGE).east(150),
        Seat::dire(HeroId::OBSIDIAN_DESTROYER)
            .east(350)
            .level(7)
            .learn(Ab::ASTRAL_IMPRISONMENT, 4),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(marci).cast_on(Ab::MARCI_DISPOSE, foe);
    s.advance(130.ms());
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, foe)
        .until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::MARCI_DISPOSE)
        .assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::MARCI_DISPOSE_SLOW)
        .assert_false();
}

fn dispose_onto_tree() -> (TestServer, SeatHandle, SeatHandle, Vec2) {
    let (mut s, [marci, axe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(18)
            .learn(Ab::MARCI_DISPOSE, 4),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    let tree = arena_offset(32, 24);
    s.plant_tree(marci, tree);
    s.hero(marci).at(tree + Vec2::from_ints(250, 0)).stop();
    s.hero(axe).at(tree + Vec2::from_ints(400, 0)).stop();
    s.hero(marci).cast_on(Ab::MARCI_DISPOSE, axe).until_cast();
    s.advance(1.s());
    (s, marci, axe, tree)
}

#[test]
fn marci_dispose_fells_the_tree_at_the_thrown_enemy_landing() {
    let (s, _, axe, tree) = dispose_onto_tree();
    s.observe(axe).pos.assert_within(
        tree,
        Interval::data(
            "felled tree footprint",
            Fixed::ZERO..=Fixed::from_int(dotaoss_core::rules::TREE_RADIUS),
        ),
    );
}

/// Dispose throws 250 behind Marci. On Dota 7.42a (build 7029) a tree there
/// is destroyed and the unit lands at the same point as on open ground.
#[test]
fn dispose_lands_at_the_center_of_the_tree_it_fells() {
    let (s, _, axe, tree) = dispose_onto_tree();
    s.observe(axe).pos.assert_eq(tree);
}

#[test]
fn marci_dispose_throws_bkb_ally_behind_marci() {
    let (mut s, [marci, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(10)
            .learn(Ab::MARCI_DISPOSE, 4),
        Seat::rad(HeroId::SVEN)
            .east(120)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .passive()
    .build();

    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(marci).cast_on(Ab::MARCI_DISPOSE, ally).until_cast();
    s.advance(700.ms());
    s.observe(ally).pos.assert_within(
        arena_east(-150),
        Interval::data("BKB ally thrown behind Marci", fx(0)..=fx(120)),
    );
}
