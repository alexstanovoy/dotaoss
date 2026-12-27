//! Dota 7.42a (`build 7029`) parity tests for Chasm Stone (`item_chasm_stone`).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn chasm_stone_aoe_boundary_non_stacking_gleipnir_max_mute_break_backpack_and_drop() {
    // Chasm Stone: +40 AoE bonus (max across Chasm Stone / Gleipnir — never sums with a 2nd copy
    // or with Gleipnir's +60!). 0 HP/mana/damage bonus.
    // Test with Lina Light Strike Array (radius 250 + 24 hull = 274; +40 Chasm = 314; +60 Gleipnir = 334):
    //   Cast center at arena_east(600), Lina at arena_east(500), targets spaced >= 70u apart on clear line:
    //     - t_base at east(820)  -> dist 220 (inside bare 250 -> ALWAYS hit)
    //     - t_chasm at east(310) -> dist 290 (outside 274, inside 314 -> MISS bare, HIT +40 Chasm)
    //     - t_gleip at east(925) -> dist 325 (outside 314, inside 334 -> MISS 1x & 2x Chasm, HIT Gleipnir +60)
    //     - t_far at east(240)   -> dist 360 (outside 334, inside 374 -> MISS Chasm + Gleipnir, proving max not sum!)
    let (mut s, [lina, t_base, t_chasm, t_gleip, t_far]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(7)
            .east(500)
            .skills(&[(Ab::LIGHT_STRIKE_ARRAY, 1)]),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(820)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(310)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(925)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(240)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let center = arena_east(600);

    // 1. Control (0 Chasm Stone): only t_base (220u) is stunned; t_chasm (290u) misses!
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, center)
        .until_cast();
    s.advance(700.ms());
    s.observe(t_base).stunned.assert_true();
    s.observe(t_chasm).stunned.assert_false();
    s.advance(1.5.s());

    // 2. 1x Chasm Stone (+40 AoE) + Mute & Break: t_chasm (290u) is stunned, t_gleip (325u) misses!
    s.hero(lina)
        .item("item_chasm_stone")
        .refresh_hero(true, true)
        .mute(3.s())
        .break_passives(3.s());
    s.advance(100.ms());
    s.observe(lina).muted.assert_true();
    s.observe(lina).broken.assert_true();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, center)
        .until_cast();
    s.advance(700.ms());
    s.observe(t_base).stunned.assert_true();
    s.observe(t_chasm).stunned.assert_true();
    s.observe(t_gleip).stunned.assert_false();
    s.advance(2.5.s());

    // 3. 2x Chasm Stone does NOT stack (+40 max, NOT +80): t_gleip (325u) STILL misses!
    s.hero(lina)
        .item("item_chasm_stone")
        .refresh_hero(true, true);
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, center)
        .until_cast();
    s.advance(700.ms());
    s.observe(t_chasm).stunned.assert_true();
    s.observe(t_gleip).stunned.assert_false();
    s.advance(1.5.s());

    // 4. Chasm Stone (+40) + Gleipnir (+60): takes max (+60 -> 310+24=334), NOT sum (+100 -> 374)!
    //    t_gleip (325u) is HIT, t_far (360u) MISSES!
    s.hero(lina).item("item_gungir").refresh_hero(true, true);
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, center)
        .until_cast();
    s.advance(700.ms());
    s.observe(t_gleip).stunned.assert_true();
    s.observe(t_far).stunned.assert_false();
    s.advance(1.5.s());

    // 5. Drop Gleipnir + 1 Chasm Stone at Lina's exact position, then backpack last Chasm Stone!
    s.hero(lina)
        .at(arena_east(500))
        .drop_item("item_gungir", arena_east(500));
    s.advance(300.ms());
    s.hero(lina).drop_item("item_chasm_stone", arena_east(500));
    s.advance(300.ms());
    s.hero(lina)
        .backpack("item_chasm_stone", 0)
        .refresh_hero(true, true);
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, center)
        .until_cast();
    s.advance(700.ms());
    s.observe(t_base).stunned.assert_true();
    s.observe(t_chasm).stunned.assert_false();
    s.advance(5500.ms());

    // Unbackpack (past 5s grace; refresh BEFORE moving out of backpack so refresh does not clear mute)
    // -> muted at +3s (misses), active at +6.5s (hits)!
    s.hero(lina)
        .refresh_hero(true, true)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(3.s());
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, center)
        .until_cast();
    s.advance(700.ms());
    s.observe(t_chasm).stunned.assert_false();
    s.advance(3.5.s());
    s.hero(lina).refresh_hero(true, true);
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, center)
        .until_cast();
    s.advance(700.ms());
    s.observe(t_chasm).stunned.assert_true();
}

#[test]
fn chasm_stone_widens_pipe_of_insight_barrier_radius() {
    // Chasm Stone (+40 AoE) also widens item actives marked `affected_by_aoe_increase`,
    // such as Pipe of Insight's 1200u Barrier radius (1200 -> 1240)!
    let (mut s, [carrier, ally_edge, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).level(1).item("item_pipe"),
        Seat::rad(HeroId::LION).level(1).east(1225),
        Seat::dire(HeroId::LION).level(1).east(1550),
    ])
    .passive()
    .build();

    // Control without Chasm Stone: ally at 1225u (> 1200) does NOT get Pipe Barrier!
    s.hero(carrier).use_item("item_pipe").until_cast();
    s.observe(carrier)
        .has_effect(Ef::PIPE_BARRIER)
        .assert_true();
    s.observe(ally_edge)
        .has_effect(Ef::PIPE_BARRIER)
        .assert_false();

    // Equip Chasm Stone (+40 -> 1240u) + refresh -> ally at 1225u now receives Pipe Barrier!
    s.hero(carrier)
        .item("item_chasm_stone")
        .refresh_hero(true, true);
    s.hero(carrier).use_item("item_pipe").until_cast();
    s.observe(ally_edge)
        .has_effect(Ef::PIPE_BARRIER)
        .assert_true();
}

#[test]
fn chasm_stone_and_shivas_guard_take_max_aoe_bonus_not_sum() {
    // Live Dota 7029: Shiva's Guard grants +60 AoE bonus and Chasm Stone grants +40 AoE bonus;
    // carrying both takes the max (+60 -> Light Strike Array 250 + 24 hull + 60 = 334), NOT sum (+100 -> 374)!
    let (mut s, [lina, inside_shiva, outside_shiva]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(7)
            .east(500)
            .skills(&[(Ab::LIGHT_STRIKE_ARRAY, 1)])
            .item("item_shivas_guard")
            .item("item_chasm_stone"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(925) // dist 325 from east(600) -> inside 334 (+60 Shiva)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(240) // dist 360 from east(600) -> outside 334, inside 374 (+100 sum)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(600))
        .until_cast();
    s.advance(700.ms());
    s.observe(inside_shiva).stunned.assert_true();
    s.observe(outside_shiva).stunned.assert_false();
}
