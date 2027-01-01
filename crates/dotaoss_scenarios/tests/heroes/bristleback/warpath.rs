//! Warpath (R) ranks, independent durations, caps, triggers, interactions, and kit combos (build 7029).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

use super::{bb_vs, face_permanently, fx};
use dotaoss_proto::Fixed;

#[test]
fn warpath_rank_sweep_damage_ms_max_stacks_and_l25_talent() {
    // Build 7029: L25 Bristleback base attack damage = 126.
    //   R1: +12 dmg, +2% MS, max 8 stacks (+96 -> 222 dmg)
    //   R2: +16 dmg, +2.5% MS (2 stacks = +5% MS -> 295 * 1.05 = 309.75), max 10 stacks (+160 -> 286 dmg)
    //   R3 + L25L (+18 -> +38 dmg/stack): +3% MS, max 12 stacks (+456 -> 582 dmg, +36% MS = 401.2)
    let (mut s, [b, _]) = bb_vs(HeroId::LION, 1200, 25, &[(Ab::QUILL_SPRAY, 1)]);
    s.observe(b).attack_damage.assert_eq(126);
    s.observe(b).move_speed.assert_eq(fx(295));

    // Rank 1: 1 stack = 138 dmg; 10 casts cap at 8 stacks = 222 dmg.
    s.hero(b).learn(Ab::WARPATH, 1);
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.observe(b).attack_damage.assert_eq(138);
    for _ in 0..9 {
        s.hero(b).refresh_hero(true, true);
        s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    }
    s.observe(b).attack_damage.assert_eq(222);

    // Wait 16.5s for R1 stacks to expire cleanly, learn R2, verify 2 stacks = +5% MS and cap at 10 (+160 -> 286).
    s.advance(16.5.s());
    s.observe(b).attack_damage.assert_eq(126);
    s.hero(b).learn(Ab::WARPATH, 1).refresh_hero(true, true);
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.hero(b).refresh_hero(true, true);
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.observe(b).attack_damage.assert_eq(158);
    s.observe(b)
        .move_speed
        .assert_ratio(295 * 105, 100, "Warpath R2 2 stacks = +5% MS");
    for _ in 0..10 {
        s.hero(b).refresh_hero(true, true);
        s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    }
    s.observe(b).attack_damage.assert_eq(286);

    // Rank 3 + L25L (+18 dmg/stack -> +38/stack): cap at 12 stacks (126 + 456 = 582 dmg, +36% MS).
    s.hero(b)
        .learn(Ab::WARPATH, 1)
        .talent("special_bonus_unique_bristleback_3");
    for _ in 0..14 {
        s.hero(b).refresh_hero(true, true);
        s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    }
    s.observe(b).attack_damage.assert_eq(582);
    s.observe(b)
        .move_speed
        .assert_ratio(295 * 136, 100, "Warpath R3 12 stacks = +36% MS");
}

#[test]
fn warpath_independent_stack_duration_timeline() {
    // Control: base 84 dmg, 1 stack 96 dmg, 2 stacks 108 dmg.
    // Cast 1 at t=0, Cast 2 at t=6s (R1 stack_duration = 16s).
    // At t=17s Stack 1 has expired and 1 stack is left (96 dmg).
    let (mut s, [b, _]) = bb_vs(
        HeroId::LION,
        1200,
        10,
        &[(Ab::QUILL_SPRAY, 1), (Ab::WARPATH, 1)],
    );
    s.observe(b).attack_damage.assert_eq(84);

    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.observe(b).attack_damage.assert_eq(96);

    s.advance(6.s());
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.observe(b).attack_damage.assert_eq(108);

    s.advance(11.s()); // t=17s: Stack 1 expired at 16s, Stack 2 remains until 22s -> 96 dmg
    s.observe(b).attack_damage.assert_eq(96);

    s.advance(6.s()); // t=23s: Stack 2 expired -> 84 dmg
    s.observe(b).attack_damage.assert_eq(84);
}

#[test]
fn warpath_triggers_dispel_break_death_aegis() {
    // L18 Bristleback (106 base) + Phase Boots (+18) + BKB (+24 dmg + 10 STR -> +31 = +49 total) = 155.
    // Warpath R1 = +12 dmg/stack.
    let (mut s, [b, viper]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(18)
            .skills(&[
                (Ab::VISCOUS_NASAL_GOO, 1),
                (Ab::QUILL_SPRAY, 1),
                (Ab::WARPATH, 1),
            ])
            .items([
                ItemId::PHASE_BOOTS,
                item("item_black_king_bar"),
                ItemId::AEGIS,
            ])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VIPER)
            .east(300)
            .level(6)
            .skills(&[(Ab::VIPER_STRIKE, 1)])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.observe(b).attack_damage.assert_eq(155);

    // 1. Items (Phase Boots, BKB) do NOT grant Warpath stacks.
    s.hero(b).use_item(ItemId::PHASE_BOOTS).until_cast();
    s.observe(b).attack_damage.assert_eq(155);
    s.hero(b).use_item("item_black_king_bar").until_cast();
    s.observe(b).attack_damage.assert_eq(155);
    s.wait_status_end(b, StatusFlags::DEBUFF_IMMUNE);

    // 2. Abilities (Quill Spray, Nasal Goo, Hairball) each grant +1 stack (+12 -> 167, 179, 191).
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.observe(b).attack_damage.assert_eq(167);
    s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, viper).until_cast();
    s.observe(b).attack_damage.assert_eq(179);
    s.hero(b)
        .cast_on(Ab::HAIRBALL, arena_east(300))
        .until_cast();
    s.observe(b).attack_damage.assert_eq(191);

    // 3. Undispellable by Basic dispel.
    s.basic_dispel_buffs_on(viper, b);
    s.observe(b).attack_damage.assert_eq(191);

    // 4. Break (Viper Strike): existing stacks survive, NEW casts do NOT add stacks.
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, b).until_cast();
    s.wait_status(b, StatusFlags::BROKEN);
    s.observe(b).attack_damage.assert_eq(191);
    s.hero(b).refresh_hero(true, false);
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.observe(b).attack_damage.assert_eq(191);

    // 5. Death with Aegis clears Warpath stacks upon reincarnation!
    s.hero(b).suicide();
    s.advance(5.5.s());
    s.observe(b).alive.assert_true();
    s.observe(b).attack_damage.assert_eq(155);
}

#[test]
fn bristleback_kit_combo_goo_armor_amplifies_quill_and_prickly_stacking() {
    // 2 Nasal Goo R4 stacks -> Lion armor 3 - 12 = -9 (phys mult 1.35065)
    // Facing away (Prickly L25 = +17.5%) + Kaya (+8% spell amp) -> Quill Spray R4 (85 raw) deals
    // 143 live Dota 7029 (142 dotaoss from pre-armor int truncation of Prickly).
    let (mut s, [b, foe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(25)
            .skills(&[(Ab::VISCOUS_NASAL_GOO, 4), (Ab::QUILL_SPRAY, 4)])
            .items([ItemId::KAYA])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    for _ in 0..2 {
        s.hero(b).refresh_hero(true, true);
        s.hero(b).cast_on(Ab::VISCOUS_NASAL_GOO, foe).until_cast();
        s.advance(350.ms());
    }
    s.observe(foe).armor.assert_eq(fx(-9));

    face_permanently(&mut s, b, ARENA_WEST, arena_east(-250));
    s.hero(b).refresh_hero(true, true);
    let m0 = s.checkpoint();
    s.hero(b).cast(Ab::QUILL_SPRAY).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m0, foe)
        .by(Ab::QUILL_SPRAY)
        .assert_in(Interval::data(
            "Goo(-9 armor) * Quill(85) * Prickly(L25) * Kaya(8%)",
            143..=143,
        ));
}

#[test]
#[ignore = "pv3 RED: Bristleback's illusions gain no Warpath stacks"]
fn warpath_stacks_grow_on_an_illusion_with_each_spell_of_bristleback() {
    let (mut s, [bristleback, _axe]) = TestServer::arena([
        Seat::rad(HeroId::BRISTLEBACK)
            .level(20)
            .skills(&[(Ab::QUILL_SPRAY, 4), (Ab::WARPATH, 3)])
            .item("item_manta"),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(bristleback).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let image = s.illusion(bristleback, 0);
    s.observe(image).attack_damage.assert_eq(122);
    for _ in 0..3 {
        s.hero(bristleback)
            .refresh_hero(true, true)
            .cast(Ab::QUILL_SPRAY)
            .until_cast();
        s.advance(100.ms());
    }
    // Control: three stacks of 20 on the hero himself.
    s.observe(bristleback).attack_damage.assert_eq(182);
    s.observe(image).attack_damage.assert_eq(182);
    // 295 with Manta's 6 % and three stacks of 3 %.
    s.observe(image)
        .move_speed
        .assert_eq(Fixed::from_ratio(33_925, 100));
}
