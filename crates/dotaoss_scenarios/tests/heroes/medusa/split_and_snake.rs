//! Split Shot (`medusa_split_shot`), Mystic Snake (`medusa_mystic_snake`), and
//! Cold Blooded Shard (`medusa_cold_blooded`) tests (7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

use super::fx;

#[test]
fn split_shot_ranks_primary_reduction_secondary_arrows_scepter_l20l_break_manta_and_silence() {
    // Split Shot (`medusa_split_shot`):
    // - TOGGLE | IMMEDIATE | IGNORE_SILENCE: can be toggled ON even while silenced (Orchid)!
    // - R1 (-50%) halves primary attack damage vs OFF (ranged Lion target has zero melee block RNG!).
    // - Secondary arrows hit nearby Dire creeps; Scepter enables attack procs (Desolator) on
    //   secondary arrows; L20L (+12%) raises R4 damage 80% -> 92%; Break disables secondary arrows;
    //   Manta illusions created with Split Shot active inherit `Ef::MEDUSA_SPLIT_SHOT`!
    let (mut s, [medusa, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(20)
            .learn(Ab::SPLIT_SHOT, 1)
            .item("item_manta"),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(15)
            .item("item_orchid")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Primary attack OFF vs R1 Split Shot ON (-50% damage reduction) against ranged L15 Lion.
    // L20 Medusa + Manta (+26 AGI = 116 AGI -> dmg 142..148, avg 145) vs L15 Lion (armor 5.0 -> mult 0.769):
    // OFF ~108..116; R1 ON (-50%) ~53..59!
    let m_off = s.checkpoint();
    s.hero(medusa).attack(foe).until_damage_on(foe);
    s.hero(medusa).stop();
    s.observe_damage_since(m_off, foe)
        .total()
        .assert_in(Interval::data(
            "Split Shot OFF primary hit vs ranged L15 Lion (~101..109)",
            98..=114,
        ));

    // 2. Silenced by Orchid, Medusa STILL toggles Split Shot ON (`IGNORE_SILENCE`)!
    s.hero(foe).use_item_on("item_orchid", medusa).until_cast();
    s.observe(medusa).silenced.assert_true();
    s.hero(medusa)
        .cast(Ab::SPLIT_SHOT)
        .until_effect(medusa, Ef::MEDUSA_SPLIT_SHOT);
    s.observe(medusa)
        .has_effect(Ef::MEDUSA_SPLIT_SHOT)
        .assert_true();

    // Wait for Orchid to expire, check R1 Split Shot primary damage is halved (~53..59) & secondary arrows hit creeps!
    s.advance(5.5.s());
    let c1 = s.spawn_demo_melee_creep(medusa, Team::Dire, arena_offset(300, 150));
    let c2 = s.spawn_demo_melee_creep(medusa, Team::Dire, arena_offset(300, -150));
    s.unit(c1).hold();
    s.unit(c2).hold();
    let m_on = s.checkpoint();
    s.hero(medusa).attack(foe).until_damage_on(foe);
    s.hero(medusa).stop();
    s.advance(500.ms());
    s.observe_damage_since(m_on, foe)
        .total()
        .assert_in(Interval::data(
            "R1 Split Shot ON halves primary hit (~53..59)",
            50..=62,
        ));
    s.observe_damage_since(m_on, c1)
        .total()
        .assert_in(Interval::data(
            "Split Shot secondary arrow hits c1",
            40..=90,
        ));
    s.observe_damage_since(m_on, c2)
        .total()
        .assert_in(Interval::data(
            "Split Shot secondary arrow hits c2",
            40..=90,
        ));

    // 3. Scepter + Desolator + R4 + L20L (+12% -> 92%): BEFORE spawning Manta illusions (so real
    //    Medusa's own attack triggers `until_damage_on`), secondary arrow applies Desolator corruption!
    s.hero(medusa)
        .learn(Ab::SPLIT_SHOT, 3)
        .scepter()
        .item(ItemId::DESOLATOR)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<4>());
    let c3 = s.spawn_demo_melee_creep(medusa, Team::Dire, arena_offset(420, 180));
    s.unit(c3).hold();
    s.advance(1.s());
    s.hero(medusa).attack(foe).until_damage_on(foe);
    s.hero(medusa).stop();
    s.advance(500.ms());
    s.observe(c3)
        .has_effect(Ef::DESOLATOR_CORRUPTION)
        .assert_true();

    // 4. Break disables secondary Split Shot arrows!
    let c4 = s.spawn_demo_melee_creep(medusa, Team::Dire, arena_offset(420, -180));
    s.unit(c4).hold();
    s.apply_silver_edge_break(medusa);
    s.observe(medusa).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(medusa).attack(foe).until_damage_on(foe);
    s.hero(medusa).stop();
    s.advance(500.ms());
    s.observe_damage_since(m_brk, c4).total().assert_eq(0);

    // 5. Manta illusions created with Split Shot active inherit `Ef::MEDUSA_SPLIT_SHOT`!
    s.advance(4.5.s());
    s.hero(medusa).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let illu = s.illusion(medusa, 0);
    s.observe(illu)
        .has_effect(Ef::MEDUSA_SPLIT_SHOT)
        .assert_true();
}

#[test]
fn split_shot_toggle_mid_tp_scroll_channel() {
    // Split Shot is `NO_TARGET | TOGGLE | IMMEDIATE | IGNORE_SILENCE | IGNORE_INVISIBLE` (NO
    // `IGNORE_CHANNEL`). Ordering Split Shot toggle mid-TP Scroll channel keeps TP Scroll
    // completing to Radiant fountain AND toggles Split Shot ON!
    let (mut s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .learn(Ab::SPLIT_SHOT, 4)
            .item(ItemId::TOWN_PORTAL_SCROLL),
        Seat::dire(HeroId::LION).east(600),
    ])
    .passive()
    .build();
    let rad_fountain = s.fountain_pos(Team::Radiant);

    // Control: Split Shot starts OFF.
    s.observe(medusa)
        .has_effect(Ef::MEDUSA_SPLIT_SHOT)
        .assert_false();

    // Channel TP Scroll to Radiant fountain, order Split Shot toggle mid-channel.
    s.hero(medusa)
        .refresh_hero(true, false)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, rad_fountain);
    s.advance(500.ms());
    s.hero(medusa).cast(Ab::SPLIT_SHOT);
    s.advance(3.5.s());
    // TP Scroll completes to Radiant fountain AND Split Shot toggled ON!
    s.observe(medusa).pos.assert_within(
        rad_fountain,
        Interval::data("TP Scroll completes to Radiant fountain", fx(0)..=fx(900)),
    );
    s.observe(medusa)
        .has_effect(Ef::MEDUSA_SPLIT_SHOT)
        .assert_true();
}

#[test]
fn mystic_snake_ranks_bounces_mana_return_lotus_linkens_bkb_l15l_l20r_and_cold_blooded() {
    // Mystic Snake (`medusa_mystic_snake`):
    // - Ranks 1..=4: base dmg [90, 140, 190, 240] (+25% per bounce), CD [15, 14, 13, 12]s,
    //   restores 15% max mana per target WITHOUT draining target mana.
    // - L15L (-4s CD -> 8s), L20R (+40% dmg & mana -> 336 base -> 246 vs L1 Pudge).
    // - Linken's Sphere blocks primary Snake; Lotus Orb reflects Snake while original bounces on.
    // - BKB mid-flight: Magical dmg reduced to 71, no petrify.
    // - Shard Cold Blooded: normal Mystic Snake does NOT petrify; enemy Lion Hex triggers
    //   Cold Blooded counter-snake (12s CD, damages & petrifies Lion when Stone Gaze is learned);
    //   Break disables Cold Blooded.
    let (mut s, [medusa, foe, lion, link_foe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(20)
            .learn(Ab::MYSTIC_SNAKE, 1)
            .learn(Ab::STONE_GAZE, 1),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(350, 250)
            .level(6)
            .learn(Ab::HEX, 1)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .east(-350)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Ranks 1..=4 base damage on isolated foe (MR 27% -> [66, 103, 139, 176]) and CD [15..12]s.
    s.hero(lion).at(arena_offset(1200, 250));
    for (rank, expected_dmg, expected_cd_s) in
        [(1_u8, 66, 15_u64), (2, 103, 14), (3, 139, 13), (4, 176, 12)]
    {
        if rank > 1 {
            s.hero(medusa).learn(Ab::MYSTIC_SNAKE, 1);
        }
        s.hero(medusa).refresh();
        s.hero(foe).refresh();
        let m = s.checkpoint();
        s.hero(medusa).cast_on(Ab::MYSTIC_SNAKE, foe).until_cast();
        s.observe(medusa)
            .ability(Ab::MYSTIC_SNAKE)
            .cooldown
            .assert_eq(DurationExt::s(expected_cd_s));
        s.advance(1.5.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::MYSTIC_SNAKE)
            .assert_eq(expected_dmg);
    }

    // 2. Bounce scaling (+25%: R4 240 -> 300 on 0% MR creep), mana return without draining foe mana,
    //    AND Lotus Orb reflects Snake back at Medusa while original bounces on to creep!
    let creep = s.spawn_demo_melee_creep(medusa, Team::Dire, arena_east(500));
    s.unit(creep).hold();
    s.hero(medusa).refresh().set_pools(100, 30);
    s.hero(foe).refresh();
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_lot = s.checkpoint();
    s.hero(medusa).cast_on(Ab::MYSTIC_SNAKE, foe).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m_lot, foe)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_eq(176);
    s.observe_damage_since(m_lot, creep)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_eq(300);
    s.observe_damage_since(m_lot, medusa)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_in(Interval::data(
            "Reflected Mystic Snake hits Medusa (98% to Mana Shield)",
            1..=20,
        ));
    s.hero(medusa).destroy(creep);

    // 3. Linken's Sphere blocks primary Mystic Snake (0 dmg on link_foe).
    s.hero(medusa).refresh();
    let m_link = s.checkpoint();
    s.hero(medusa)
        .cast_on(Ab::MYSTIC_SNAKE, link_foe)
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_link, link_foe)
        .total()
        .assert_eq(0);

    // 4. BKB popped mid-flight: Magical dmg reduced to 71, no petrify.
    s.advance(4.s()); // let Lotus expire
    s.hero(medusa).shard().refresh();
    s.hero(foe).refresh();
    let m_bkb = s.checkpoint();
    s.hero(medusa).cast_on(Ab::MYSTIC_SNAKE, foe).until_cast();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_eq(71);
    s.observe(foe)
        .has_effect(Ef::STONE_GAZE_STONE)
        .assert_false();

    // 5. L15L (-4s CD -> 8s) + L20R (+40% dmg -> 336 raw -> 246 vs non-BKB foe); normal Snake does NOT petrify with Shard!
    s.advance(10.s()); // wait past 9s BKB
    s.hero(medusa)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>()) // -4s CD -> 8s
        .talent(TalentSlot::of::<5>()) // +40% Snake dmg & mana
        .refresh();
    s.hero(foe).refresh();
    let m_t = s.checkpoint();
    s.hero(medusa).cast_on(Ab::MYSTIC_SNAKE, foe).until_cast();
    s.observe(medusa)
        .ability(Ab::MYSTIC_SNAKE)
        .cooldown
        .assert_eq(8.s());
    s.advance(1.2.s());
    s.observe_damage_since(m_t, foe)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_eq(246);
    s.observe(foe)
        .has_effect(Ef::STONE_GAZE_STONE)
        .assert_false();

    // 6. Shard Cold Blooded: Lion Hex triggers counter-snake (12s CD) hitting & petrifying Lion; Break disables it!
    s.hero(lion).at(arena_offset(350, 200)).refresh();
    s.hero(medusa).refresh();
    s.advance(100.ms());
    let m_cb = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, medusa).until_cast();
    s.observe(medusa)
        .ability(Ab::COLD_BLOODED)
        .cooldown
        .assert_eq(12.s());
    s.advance(1.s());
    s.observe_damage_since(m_cb, lion)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_in(Interval::data(
            "Cold Blooded counter-snake hits Lion (336 * 0.72)",
            215..=255,
        ));
    s.observe(lion)
        .has_effect(Ef::STONE_GAZE_STONE)
        .assert_true();

    // Under Silver Edge Break, Cold Blooded does NOT trigger (CD stays 0).
    s.advance(4.s());
    s.hero(medusa).refresh();
    s.hero(lion).refresh();
    s.apply_silver_edge_break(medusa);
    s.hero(lion).cast_on(Ab::HEX, medusa).until_cast();
    s.observe(medusa)
        .ability(Ab::COLD_BLOODED)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn cold_blooded_without_stone_gaze_does_not_petrify_target() {
    // Probe whether Cold Blooded Shard counter-snake requires Stone Gaze learned to petrify:
    // - Control: counter-snake fires (12s CD) and deals R4 Mystic Snake damage (~170) to Lion.
    // - Without Stone Gaze learned (`STONE_GAZE` level 0), check whether Lion gets petrified on live 7029!
    let (mut s, [medusa, lion]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(12)
            .learn(Ab::MYSTIC_SNAKE, 4)
            .shard(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(6)
            .learn(Ab::HEX, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, medusa).until_cast();
    s.observe(medusa)
        .ability(Ab::COLD_BLOODED)
        .cooldown
        .assert_eq(12.s());
    s.advance(1.s());
    s.observe_damage_since(m, lion)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_in(Interval::data(
            "Control: Cold Blooded counter-snake hits Lion (~160..176)",
            155..=180,
        ));
    s.observe(lion)
        .has_effect(Ef::STONE_GAZE_STONE)
        .assert_false();
}

#[test]
fn cold_blooded_range_boundary_ignores_wrath_beyond_2000u() {
    // Cold Blooded retaliates against unit-targeted spells within 2000u (550u control triggers
    // 12s CD), and ignores Nature's Prophet Wrath of Nature cast from beyond 2000u (2800u -> CD 0).
    let (mut s, [medusa, np]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).learn(Ab::MYSTIC_SNAKE, 1).shard(),
        Seat::dire(HeroId::FURION)
            .east(2800)
            .level(6)
            .learn(Ab::WRATH_OF_NATURE, 1),
    ])
    .passive()
    .build();

    // 1. Beyond 2000u (2800u): Wrath of Nature does NOT trigger Cold Blooded (CD remains 0).
    s.hero(np)
        .cast_on(Ab::WRATH_OF_NATURE, medusa)
        .until_damage_on(medusa);
    s.observe(medusa)
        .ability(Ab::COLD_BLOODED)
        .cooldown
        .assert_eq(0.s());

    // 2. Positive control within 2000u (550u): Wrath of Nature triggers Cold Blooded (12s CD)!
    s.hero(np).at(arena_east(550)).refresh();
    s.hero(medusa).refresh();
    s.advance(100.ms());
    s.hero(np)
        .cast_on(Ab::WRATH_OF_NATURE, medusa)
        .until_damage_on(medusa);
    s.observe(medusa)
        .ability(Ab::COLD_BLOODED)
        .cooldown
        .assert_in(Interval::data(
            "Cold Blooded triggers within 2000u (~12s CD)",
            11.s()..=12.s(),
        ));
}

#[test]
fn mystic_snake_kaya_backpack_mid_flight_spell_amp() {
    // Mystic Snake spell amp is read dynamically at impact on live Dota 7029:
    // - Control: carrying Kaya & Sange (+10% spell amp in 7.42a) -> 240*1.10*0.73 = 192.7 -> 193.
    // - Backpacking Kaya & Sange mid-flight (before 0.875s travel to Pudge at 700u) -> 176 dmg!
    let (mut s, [medusa, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(10)
            .learn(Ab::MYSTIC_SNAKE, 4)
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::PUDGE).east(700).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Control: Kaya & Sange carried through impact -> 193 dmg in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(medusa)
        .cast_on(Ab::MYSTIC_SNAKE, foe)
        .until_damage_on(foe);
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_eq(193);

    // 2. Backpack Kaya & Sange immediately after cast (mid-flight before 0.875s impact) -> 176 dmg!
    s.advance(2.s());
    s.hero(medusa).refresh();
    s.hero(foe).refresh();
    let m_bp = s.checkpoint();
    s.hero(medusa).cast_on(Ab::MYSTIC_SNAKE, foe).until_cast();
    s.hero(medusa).backpack("item_kaya_and_sange", 0);
    s.advance(1.5.s());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_eq(176);
}

#[test]
fn split_shot_side_arrow_is_the_damage_of_the_ability() {
    // Medusa at level 7: 26..=32 and 43 agility, 80 % of it through the 3 armor of Lion.
    let arrow = || Interval::data("80 % of 69..=75 through 3 armor", 46..=51);
    let (mut s, [medusa, target, aside]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).level(7).learn(Ab::SPLIT_SHOT, 4),
        Seat::dire(HeroId::LION).east(400).item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(400, 200)
            .item(ItemId::HEART),
    ])
    .no_auto_attack()
    .build();
    s.hero(medusa)
        .cast(Ab::SPLIT_SHOT)
        .until_effect(medusa, Ef::MEDUSA_SPLIT_SHOT);
    let volley = s.checkpoint();
    s.hero(medusa).attack(target).until_damage_on(aside);
    s.hero(medusa).stop();
    s.advance(300.ms());
    // Control: one arrow has struck who stands beside her target.
    s.observe_damage_since(volley, aside)
        .total()
        .assert_in(arrow());
    s.observe_damage_since(volley, aside)
        .by_ability(Ab::SPLIT_SHOT)
        .assert_in(arrow());
}

#[test]
fn cold_blooded_triggers_on_single_target_item_dagon() {
    // Live Dota 7029: Aghanim's Shard Cold Blooded triggers when targeted by a single-target ITEM
    // (e.g. Dagon), putting Cold Blooded on 12s CD and firing a Mystic Snake back at the caster!
    let (mut s, [medusa, lion]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(10)
            .learn(Ab::MYSTIC_SNAKE, 1)
            .shard(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(6)
            .learn(Ab::HEX, 1)
            .item("item_dagon")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Lion's single-target ability (Hex) triggers Cold Blooded in BOTH engines!
    let m_ctrl = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, medusa).until_cast();
    s.advance(1.2.s());
    s.observe(medusa)
        .ability(Ab::COLD_BLOODED)
        .cooldown
        .assert_in(Interval::data(
            "Cold Blooded on CD after Hex (12s - 1.2s)",
            10.4.s()..=11.2.s(),
        ));
    s.observe_damage_since(m_ctrl, lion)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_in(Interval::data(
            "Cold Blooded R1 Mystic Snake damages Lion (~65)",
            58..=70,
        ));

    // Wait for Hex to end & refresh both; now target Shard Medusa with Dagon (single-target item)!
    s.advance(2.5.s());
    s.hero(medusa).refresh();
    s.hero(lion).refresh();
    let m_dag = s.checkpoint();
    s.hero(lion).use_item_on("item_dagon", medusa).until_cast();
    s.advance(1.2.s());
    s.observe(medusa)
        .ability(Ab::COLD_BLOODED)
        .cooldown
        .assert_in(Interval::data(
            "Cold Blooded triggers on enemy Dagon (12s CD - 1.2s elapsed)",
            10.4.s()..=11.2.s(),
        ));
    s.observe_damage_since(m_dag, lion)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_in(Interval::data(
            "Cold Blooded fires Mystic Snake back at Dagon caster (~65)",
            58..=70,
        ));
}

#[test]
fn cold_blooded_with_unlearned_mystic_snake_deals_zero_damage() {
    // Live Dota 7029: when Aghanim's Shard Medusa has Mystic Snake at level 0 (unlearned),
    // targeting her with a single-target spell (Lion Hex) still puts Cold Blooded on its 12s CD,
    // but the counter-snake deals 0 damage (whereas dotaoss clamps level to `.max(1)` -> 65 dmg).
    let (mut s, [medusa, lion]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).level(10).shard(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(6)
            .learn(Ab::HEX, 1)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Unlearned Mystic Snake (level 0): Cold Blooded enters 12s CD in BOTH engines,
    //    but live deals 0 Mystic Snake damage (dotaoss deals 65!).
    let m0 = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, medusa).until_cast();
    s.advance(1.2.s());
    s.observe(medusa)
        .ability(Ab::COLD_BLOODED)
        .cooldown
        .assert_in(Interval::data(
            "Control: Cold Blooded enters 12s CD even at Mystic Snake level 0",
            10.4.s()..=11.2.s(),
        ));
    s.observe_damage_since(m0, lion)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_eq(0);

    // 2. Positive control: learn Mystic Snake level 1 -> counter-snake now deals ~65 in BOTH!
    s.advance(2.5.s());
    s.hero(medusa).learn(Ab::MYSTIC_SNAKE, 1).refresh();
    s.hero(lion).refresh();
    let m1 = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, medusa).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_in(Interval::data(
            "Positive control: R1 Mystic Snake counter-snake deals ~65",
            58..=70,
        ));
}

/// `caster` and a holder of Linken's Sphere at 300 units with Pudge 200 units behind him.
fn linkens_arena(caster: dotaoss_testkit::SeatSpec) -> (TestServer, [SeatHandle; 3]) {
    let (mut s, seats) = TestServer::arena([
        caster.level(25),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(20)
            .item("item_sphere"),
        Seat::dire(HeroId::PUDGE).east(500).level(20),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    (s, seats)
}

#[test]
#[ignore = "pv3 RED: a Mystic Snake blocked by Linken's Sphere does not jump on"]
fn mystic_snake_blocked_by_linkens_jumps_on_to_the_next_enemy() {
    let (mut s, [medusa, blocker, next]) =
        linkens_arena(Seat::rad(HeroId::MEDUSA).learn(Ab::MYSTIC_SNAKE, 4));
    s.hero(medusa)
        .cast_on(Ab::MYSTIC_SNAKE, blocker)
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage(blocker).assert_eq(0);
    s.observe_damage(next)
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: Mystic Snake brings no mana back from a debuff immune hero"]
fn mystic_snake_returns_the_mana_of_a_debuff_immune_hero() {
    let (mut s, [medusa, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(20)
            .learn(Ab::MYSTIC_SNAKE, 4),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(25)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();
    s.set_mana(medusa, 500);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(medusa).cast_on(Ab::MYSTIC_SNAKE, foe).until_cast();
    s.advance(2.s());
    // 500 less the 125 of the cast, and 15% of his 1,300: as much as without the immunity (581).
    s.observe(medusa).mana.assert_ge(520);
}

#[test]
#[ignore = "pv3 RED: Mystic Snake brings mana back from an image"]
fn mystic_snake_returns_no_mana_of_an_image() {
    let (mut s, [medusa, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(20)
            .learn(Ab::MYSTIC_SNAKE, 1),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(25)
            .item("item_manta"),
    ])
    .passive()
    .build();
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let images = [s.illusion(foe, 0), s.illusion(foe, 1)];
    for image in images {
        s.unit(image).disarm_self(20.s()).hold();
    }
    // The one image alone is in reach of the snake.
    s.unit(images[1]).at(arena_offset(0, 1900)).hold();
    s.hero(foe).at(arena_offset(0, 2000)).hold();
    s.advance(100.ms());
    s.set_mana(medusa, 500);
    let mark = s.checkpoint();
    s.hero(medusa)
        .cast_on(Ab::MYSTIC_SNAKE, images[0])
        .until_cast();
    s.advance(3.s());
    // Control: the image is bitten.
    s.observe_damage_since(mark, images[0])
        .by_ability(Ab::MYSTIC_SNAKE)
        .assert_gt(0);
    s.observe(medusa).mana.assert_in(Interval::data(
        "500 less the 80 of the cast and three seconds of her own regeneration",
        420..=450,
    ));
}

#[test]
#[ignore = "pv3 RED: Cold Blooded answers a spell that Linken's Sphere has blocked"]
fn cold_blooded_stays_ready_when_linkens_sphere_blocks_the_spell() {
    let (mut s, [medusa, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(20)
            .learn(Ab::MYSTIC_SNAKE, 4)
            .learn(Ab::STONE_GAZE, 1)
            .shard()
            .item("item_sphere"),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(20)
            .learn(Ab::HEX, 4),
    ])
    .passive()
    .build();
    s.hero(foe).cast_on(Ab::HEX, medusa).until_cast();
    s.advance(200.ms());
    // Control: the sphere has taken it.
    s.observe(medusa).hexed.assert_false();
    s.observe(medusa)
        .item("item_sphere")
        .cooldown
        .assert_gt(1.s());
    s.observe(medusa)
        .ability(Ab::COLD_BLOODED)
        .cooldown
        .assert_eq(0.s());
}

#[test]
#[ignore = "pv3 RED: Split Shot sends its side arrows when Medusa denies"]
fn split_shot_sends_no_side_arrows_while_medusa_denies_a_creep() {
    let (mut s, [medusa, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).level(20).learn(Ab::SPLIT_SHOT, 4),
        Seat::dire(HeroId::LION).east(400).level(25),
    ])
    .passive()
    .build();
    let own = s.spawn_demo_melee_creep(medusa, Team::Radiant, arena_offset(300, 200));
    s.unit(own).hold();
    s.set_unit_hp(own, 100);
    s.hero(medusa)
        .cast(Ab::SPLIT_SHOT)
        .until_effect(medusa, Ef::MEDUSA_SPLIT_SHOT);
    let mark = s.checkpoint();
    s.hero(medusa).attack(own);
    s.advance(2.s());
    s.hero(medusa).stop();
    // Control: the creep is denied.
    s.observe(own).alive.assert_false();
    s.observe_damage_since(mark, foe).assert_eq(0);
}
