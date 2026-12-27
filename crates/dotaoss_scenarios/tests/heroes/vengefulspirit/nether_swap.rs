//! Nether Swap (R) tests for Vengeful Spirit:
//! - Ranks 1..=3 range (850/975/1100), CD (46/38/30s), mana (100/150/200), Magical damage (150/300/450
//!   `by_ability(Ab::NETHER_SWAP)`), All-damage barrier (150/300/450, basic dispellable),
//! - L10R (+150 dmg/barrier -> 600), L25L (-18s CD -> 12s),
//! - Pierces BKB (swaps + 60% reduced Magical dmg),
//! - Enemy Linken's blocks swap; Ally Linken's does NOT block ally swap (both swap & gain barrier),
//! - Enemy Lotus Orb reflects Nether Swap once returning both to starting positions,
//! - Interrupts BOTH enemy TP Scroll AND allied TP Scroll.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use dotaoss_scenarios::helpers::fx;

fn stage_trio(s: &mut TestServer, vs: SeatHandle, foe: SeatHandle, ally: SeatHandle, foe_x: i32) {
    s.hero(vs).at(arena_east(900)).hold();
    s.hero(foe).at(arena_east(1200)).hold();
    s.hero(ally).at(arena_offset(0, -250)).hold();
    s.hero(vs).at(ARENA_WEST).hold();
    s.hero(foe).at(arena_east(foe_x)).hold();
}

#[test]
fn nether_swap_ranks_range_dmg_talents_bkb_barrier_linkens_lotus_and_tp_interrupt() {
    let (mut s, [vs, foe, ally]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT).level(25).passive(),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .level(15)
            .items([ItemId::HEART; 2])
            .item("item_sphere")
            .item("item_lotus_orb")
            .item("item_black_king_bar")
            .item("item_tpscroll")
            .item(ItemId::DAGON)
            .passive(),
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .east(300)
            .level(10)
            .item("item_sphere")
            .item("item_tpscroll")
            .passive(),
    ])
    .build();

    // 1. Enemy Linken's blocks Nether Swap (neither moves, 0 dmg, Linken's on CD).
    s.hero(vs)
        .learn(Ab::NETHER_SWAP, 1)
        .refresh_hero(true, true);
    let m_lk = s.checkpoint();
    s.hero(vs).cast_on(Ab::NETHER_SWAP, foe).until_cast();
    s.advance(100.ms());
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's blocks enemy Nether Swap",
            10.0.s()..=14.0.s(),
        ));
    s.observe_damage_since(m_lk, foe)
        .by_ability(Ab::NETHER_SWAP)
        .assert_eq(0);
    s.observe(vs).pos.assert_within(
        ARENA_WEST,
        Interval::data("VS stays at ARENA_WEST on Linken's block", fx(0)..=fx(20)),
    );

    // Drop enemy Linken's Sphere now that Linken's block was verified so later Lotus/TP tests stay unconfounded.
    s.hero(foe).drop_item("item_sphere", arena_east(560));
    s.advance(150.ms());

    // 2. Ally Linken's does NOT block ally Nether Swap: both swap AND BOTH gain NETHER_SWAP_SHIELD!
    s.hero(vs).refresh_hero(true, true);
    s.hero(vs).cast_on(Ab::NETHER_SWAP, ally).until_cast();
    s.observe(vs).pos.assert_within(
        arena_east(300),
        Interval::data("VS swapped to ally's spot", fx(0)..=fx(40)),
    );
    s.observe(ally).pos.assert_within(
        ARENA_WEST,
        Interval::data("Ally swapped to VS's spot", fx(0)..=fx(40)),
    );
    s.observe(vs)
        .has_effect(Ef::NETHER_SWAP_SHIELD)
        .assert_true();
    s.observe(ally)
        .has_effect(Ef::NETHER_SWAP_SHIELD)
        .assert_true();
    s.observe(ally)
        .item("item_sphere")
        .cooldown
        .assert_eq(0.ms());
    // Basic dispel clears NETHER_SWAP_SHIELD.
    s.dispel(vs, false, true);
    s.observe(vs)
        .has_effect(Ef::NETHER_SWAP_SHIELD)
        .assert_false();
    s.dispel(ally, false, true);

    // 3. Ranks 1..=3 CD (46/38/30s) & enemy Magical dmg (150/300/450 * 0.68 -> ~102/204/306).
    for (rank_up, cd_secs, dmg_lo, dmg_hi) in [
        (false, 46u64, 96, 110),
        (true, 38, 195, 215),
        (true, 30, 295, 320),
    ] {
        if rank_up {
            s.hero(vs).learn(Ab::NETHER_SWAP, 1);
        }
        stage_trio(&mut s, vs, foe, ally, 500);
        s.hero(vs).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(vs).cast_on(Ab::NETHER_SWAP, foe).until_cast();
        s.advance(350.ms());
        s.observe(vs)
            .ability(Ab::NETHER_SWAP)
            .cooldown
            .assert_in(Interval::data(
                "Nether Swap rank CD (after 0.35s)",
                (cd_secs * 1000 - 800).ms()..=(cd_secs * 1000).ms(),
            ));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::NETHER_SWAP)
            .assert_in(Interval::data(
                "Nether Swap rank enemy damage",
                dmg_lo..=dmg_hi,
            ));
        s.observe(vs).pos.assert_within(
            arena_east(500),
            Interval::data("VS swaps into foe's spot", fx(0)..=fx(40)),
        );
        s.observe(foe).pos.assert_within(
            ARENA_WEST,
            Interval::data("Foe swaps into VS's spot", fx(0)..=fx(40)),
        );
        s.observe(vs)
            .has_effect(Ef::NETHER_SWAP_SHIELD)
            .assert_true();
        s.dispel(vs, false, true);
    }

    // 4. L10R (+150 dmg/barrier -> 600 raw -> ~408) + L25L (-18s CD -> 12s) + barrier absorbs Dagon 1 (0 HP dmg)!
    stage_trio(&mut s, vs, foe, ally, 500);
    s.hero(vs)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(vs).cast_on(Ab::NETHER_SWAP, foe).until_cast();
    s.advance(350.ms());
    s.observe(vs)
        .ability(Ab::NETHER_SWAP)
        .cooldown
        .assert_in(Interval::data(
            "L25L Nether Swap 12s CD (after 0.35s)",
            11.2.s()..=12.0.s(),
        ));
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::NETHER_SWAP)
        .assert_in(Interval::data("L10R Nether Swap 600 raw (~408)", 395..=425));
    // All-damage 600 barrier absorbs enemy Dagon 1 (~280 Magical -> 0 HP damage).
    let m_sh = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, vs).until_cast();
    s.advance(150.ms());
    s.observe_damage_since(m_sh, vs).total().assert_eq(0);
    s.dispel(vs, false, true);

    // 5. Pierces BKB (1050u within R3 1100 range while rooted: swaps + 60% reduced Magical dmg -> ~163)!
    stage_trio(&mut s, vs, foe, ally, 1050);
    s.hero(vs).refresh_hero(true, true).root_self(3.s());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(vs).cast_on(Ab::NETHER_SWAP, foe).until_cast();
    s.observe(vs).pos.assert_within(
        arena_east(1050),
        Interval::data(
            "Nether Swap pierces BKB at 1050u while rooted",
            fx(0)..=fx(40),
        ),
    );
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::NETHER_SWAP)
        .assert_in(Interval::data("L10R Nether Swap vs BKB (~163)", 152..=178));
    s.wait_status_end(vs, StatusFlags::ROOTED);
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);

    // 6. Lotus Orb reflects Nether Swap once -> both return to starting positions!
    stage_trio(&mut s, vs, foe, ally, 500);
    s.hero(vs).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(vs).cast_on(Ab::NETHER_SWAP, foe).until_cast();
    s.advance(200.ms());
    s.observe(vs).pos.assert_within(
        ARENA_WEST,
        Interval::data("Lotus double-swap returns VS to ARENA_WEST", fx(0)..=fx(50)),
    );
    s.observe(foe).pos.assert_within(
        arena_east(500),
        Interval::data("Lotus double-swap returns foe to east(500)", fx(0)..=fx(50)),
    );

    // 7. Nether Swap interrupts BOTH allied TP Scroll AND enemy TP Scroll!
    let rad_fountain = Vec2::from_ints(2200, 2600);
    let dire_fountain = Vec2::from_ints(14200, 13800);
    stage_trio(&mut s, vs, foe, ally, 600);
    s.hero(vs).refresh_hero(true, true);
    s.hero(ally).refresh_hero(true, true);
    s.hero(ally)
        .use_item_on("item_tpscroll", rad_fountain)
        .until_cast();
    s.advance(300.ms());
    s.hero(vs).cast_on(Ab::NETHER_SWAP, ally).until_cast();
    s.advance(3.5.s());
    s.observe(ally).pos.assert_within(
        ARENA_WEST,
        Interval::data("Nether Swap interrupted allied TP Scroll", fx(0)..=fx(80)),
    );

    // Enemy TP Scroll interrupted by Nether Swap!
    stage_trio(&mut s, vs, foe, ally, 500);
    s.hero(vs).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on("item_tpscroll", dire_fountain)
        .until_cast();
    s.advance(300.ms());
    s.hero(vs).cast_on(Ab::NETHER_SWAP, foe).until_cast();
    s.advance(3.5.s());
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data("Nether Swap interrupted enemy TP Scroll", fx(0)..=fx(80)),
    );
}

#[test]
#[ignore = "pv3 RED: Nether Swap leaves its victim walking: 1.5 s later live's Pudge still stands where she stood, dotaoss's is 420 units on his way"]
fn nether_swap_stops_a_victim_who_walks() {
    let (mut s, [vengeful, pudge]) = TestServer::arena([
        Seat::rad(HeroId::VENGEFUL_SPIRIT)
            .level(20)
            .learn(Ab::NETHER_SWAP, 3),
        Seat::dire(HeroId::PUDGE).east(600),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    s.hero(pudge).move_to(arena_offset(600, 1500));
    s.advance(300.ms());
    s.hero(vengeful)
        .cast_on(Ab::NETHER_SWAP, pudge)
        .until_cast();
    // Control: he stands where she stood.
    s.observe(pudge).pos.assert_eq(ARENA_WEST);
    s.advance(1.5.s());
    s.observe(pudge).pos.assert_eq(ARENA_WEST);
}
