//! Gorgon's Grasp (`medusa_gorgon_grasp`) and Stone Gaze (`medusa_stone_gaze`) tests (7.42a build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

#[test]
fn gorgon_grasp_three_volleys_timeline_single_hit_ranks_dot_bkb_gleipnir_and_talents() {
    // Gorgon's Grasp (`medusa_gorgon_grasp`):
    // - 3 advancing rings (delay 0.8s, interval 0.25s, 170% spread): ring 1 behind aim (-135),
    //   ring 2 on aim (+120), ring 3 ahead (+460). Each enemy hit at most ONCE across overlaps!
    // - Ranks 1..=4: burst [60, 120, 180, 240], DoT [12, 24, 36, 48] DPS (0.2s ticks),
    //   root [0.8, 1.2, 1.6, 2.0]s (basic-dispellable), CD [30, 25, 20, 15]s.
    // - BKB reduces Magical burst to 71 and suppresses root while active.
    // - L10R (+0.4s dur -> 2.4s), L15R (+50 rad), Gleipnir (+60 AoE).
    let (mut s, [medusa, axe, sven, pudge]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(18)
            .learn(Ab::GORGON_GRASP, 1),
        Seat::dire(HeroId::AXE)
            .east(120)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN).east(-135).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(460).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Exact 3-ring volley timeline at R1 (CD 30s):
    //    delay=0.8s -> +0.9s ring 1 (-135, sven) rooted, ring 2 (+120, axe) NOT yet;
    //    +1.05s ring 2 (axe) rooted, ring 3 (+460, pudge) NOT yet; +1.3s ring 3 (pudge) rooted!
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(120))
        .until_cast();
    s.observe(medusa)
        .ability(Ab::GORGON_GRASP)
        .cooldown
        .assert_eq(30.s());
    s.advance(900.ms());
    s.observe(sven).rooted.assert_true();
    s.observe(axe).rooted.assert_false();
    s.advance(150.ms());
    s.observe(axe).rooted.assert_true();
    s.observe(pudge).rooted.assert_false();
    s.advance(250.ms());
    s.observe(pudge).rooted.assert_true();

    // 2. Ranks 2..=4 CD [25, 20, 15]s, single hit across overlap, and R4 burst+DoT on 0% MR creep!
    s.advance(2.s());
    let creep = s.spawn_demo_melee_creep(medusa, Team::Dire, arena_offset(0, 350));
    s.unit(creep).hold();
    for (rank, expected_cd_s) in [(2_u8, 25_u64), (3, 20), (4, 15)] {
        s.hero(medusa).learn(Ab::GORGON_GRASP, 1);
        s.hero(medusa).refresh();
        s.set_hp(creep, 550);
        let m = s.checkpoint();
        s.hero(medusa)
            .cast_on(Ab::GORGON_GRASP, arena_offset(0, 350))
            .until_cast();
        s.observe(medusa)
            .ability(Ab::GORGON_GRASP)
            .cooldown
            .assert_eq(DurationExt::s(expected_cd_s));
        if rank == 4 {
            // R4: 240 burst + 48 DPS over 2.0s = 240 + 96 = 336 total (never double-burst 480)!
            s.advance(3.5.s());
            s.observe_damage_since(m, creep)
                .by_ability(Ab::GORGON_GRASP)
                .assert_in(Interval::data(
                    "R4 Gorgon's Grasp single burst 240 + 2s DoT 96 (~336)",
                    320..=350,
                ));
        } else {
            s.advance(2.5.s());
        }
    }
    s.hero(medusa).destroy(creep);

    // 3. Basic dispel (Lotus Orb) clears Gorgon's Grasp root; BKB suppresses root and cuts burst to ~71!
    s.hero(medusa).refresh();
    s.hero(axe).refresh();
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(120))
        .until_effect(axe, Ef::GORGON_GRASP_ROOT);
    s.observe(axe).rooted.assert_true();
    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.observe(axe).rooted.assert_false();

    s.advance(5.5.s());
    s.hero(medusa).refresh();
    s.hero(axe).refresh();
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(120))
        .until_cast();
    s.advance(1.3.s());
    s.observe(axe).rooted.assert_false();
    s.observe_damage_since(m_bkb, axe)
        .by_ability(Ab::GORGON_GRASP)
        .assert_in(Interval::data(
            "R4 Gorgon's Grasp burst through BKB (~70..85)",
            66..=92,
        ));

    // 4. L10R (+0.4s dur -> 2.4s) + L15R (+50 rad) + Gleipnir (+60 AoE): root lasts past 2.1s!
    s.advance(10.s());
    s.hero(medusa)
        .talent(TalentSlot::of::<1>()) // +0.4s Gorgon's Grasp duration -> 2.4s
        .talent(TalentSlot::of::<3>()) // +50 radius
        .item("item_gungir")
        .refresh();
    s.hero(axe).refresh();
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(120))
        .until_effect(axe, Ef::GORGON_GRASP_ROOT);
    s.advance(2.1.s());
    s.observe(axe).rooted.assert_true();
    s.advance(0.6.s());
    s.observe(axe).rooted.assert_false();
}

#[test]
fn gorgon_grasp_kaya_backpack_during_delay_spell_amp() {
    // Gorgon's Grasp has a 0.8s delay before landing; spell amp is read dynamically on live Dota 7029:
    // R4: 240 burst + 48 DPS for 2.0s in 0.2s ticks (10 ticks of 9.6, rounded up per tick on live) on a 0% MR creep.
    // - Control: carrying Kaya & Sange (+10%) -> 264 + 10 * ceil(10.56) = 374 in both engines.
    // - Backpacking Kaya & Sange immediately after cast (during 0.8s delay) -> unamped 240 + 10 * ceil(9.6) = 340.
    let (mut s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(10)
            .learn(Ab::GORGON_GRASP, 4)
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(medusa, Team::Dire, arena_east(300));
    s.unit(creep).hold();

    // 1. Control: Kaya & Sange carried through impact and DoT. Live lands an eleventh tick in some runs.
    let m_ctrl = s.checkpoint();
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(300))
        .until_cast();
    s.advance(3.5.s());
    s.observe_damage_since(m_ctrl, creep)
        .by_ability(Ab::GORGON_GRASP)
        .assert_in(Interval::data(
            "264 and ten or eleven ticks of 11",
            374..=385,
        ));

    // 2. Backpack Kaya & Sange right after cast (during 0.8s delay before ring lands) -> unamped 340!
    s.hero(medusa).refresh();
    s.set_hp(creep, 550);
    let m_bp = s.checkpoint();
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(300))
        .until_cast();
    s.hero(medusa).backpack("item_kaya_and_sange", 0);
    s.advance(3.5.s());
    s.observe_damage_since(m_bp, creep)
        .by_ability(Ab::GORGON_GRASP)
        .assert_in(Interval::data(
            "240 and ten or eleven ticks of 10",
            340..=350,
        ));
}

#[test]
fn stone_gaze_facing_cone_slow_bkb_petrify_phys_amp_and_talents() {
    // Stone Gaze (`medusa_stone_gaze`):
    // - Grants Medusa +50% MS (275 -> 412.5), CD 90s, duration [4.5, 5.0, 5.5]s (+3s L25R -> 8.5s).
    // - Facing enemies within 1200u & vision_cone (85 deg) get -35% MS (`Ef::STONE_GAZE_FACING`)
    //   and after 2.0s are petrified (`Ef::STONE_GAZE_STONE`, stunned, piercing BKB!) taking
    //   +55% bonus Physical damage (+12% L10L -> +67%)!
    // - Enemy facing AWAY is NOT slowed and NOT petrified (negative control for `vision_cone`).
    // Use ranged Lion for `facing_foe` & `away_foe` (zero melee damage block RNG!) and issue explicit
    // tiny move orders so facing matches deterministically in BOTH dotaoss and live Dota 7029!
    let (mut s, [medusa, facing_foe, away_foe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(25)
            .learn(Ab::STONE_GAZE, 3)
            .talent(TalentSlot::of::<0>()) // +12% Stone Gaze bonus physical dmg (55% -> 67%)
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<7>()), // +3s Stone Gaze duration (5.5s -> 8.5s)
        Seat::dire(HeroId::LION)
            .east(340)
            .item("item_black_king_bar")
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .offset(300, 220)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Turn facing_foe directly WEST (toward Medusa) and away_foe directly EAST (away from Medusa).
    s.hero(facing_foe).move_to(arena_east(0));
    s.hero(away_foe).move_to(arena_offset(900, 220));
    s.advance(450.ms());
    s.hero(facing_foe).stop();
    s.hero(away_foe).stop();
    s.hero(facing_foe)
        .use_item("item_black_king_bar")
        .until_cast();

    // Cast Stone Gaze: Medusa gets +50% MS (275 * 3/2 = 412.5) and 90s CD!
    s.hero(medusa)
        .cast(Ab::STONE_GAZE)
        .until_effect(medusa, Ef::STONE_GAZE);
    s.observe(medusa)
        .ability(Ab::STONE_GAZE)
        .cooldown
        .assert_eq(90.s());
    s.observe(medusa)
        .move_speed
        .assert_eq(Fixed::from_int(275).mul_ratio(3, 2));

    // At +0.5s: facing_foe slowed -35% (290 * 0.65 = 188.5), away_foe NOT slowed (290)!
    s.advance(500.ms());
    s.observe(facing_foe)
        .has_effect(Ef::STONE_GAZE_FACING)
        .assert_true();
    s.observe(facing_foe)
        .move_speed
        .assert_eq(Fixed::from_int(290).mul_ratio(65, 100));
    s.observe(away_foe)
        .has_effect(Ef::STONE_GAZE_FACING)
        .assert_false();
    s.observe(away_foe)
        .move_speed
        .assert_eq(Fixed::from_int(290));

    // At +2.6s total: BKB'd facing_foe is petrified (stunned!), away_foe untouched!
    s.advance(2.1.s());
    s.observe(facing_foe)
        .has_effect(Ef::STONE_GAZE_STONE)
        .assert_true();
    s.observe(facing_foe).stunned.assert_true();
    s.observe(away_foe)
        .has_effect(Ef::STONE_GAZE_STONE)
        .assert_false();

    // Attack petrified facing_foe (+67% bonus physical dmg) vs non-petrified away_foe!
    // L25 Medusa AGI 108 -> dmg 134..140 (avg 137) vs L1 Lion (armor 2.5, mult 0.870):
    // normal ~115..124, petrified (+67%) ~192..210!
    let m_stone = s.checkpoint();
    s.hero(medusa)
        .attack(facing_foe)
        .until_damage_on(facing_foe);
    s.hero(medusa).stop();
    s.observe_damage_since(m_stone, facing_foe)
        .total()
        .assert_in(Interval::data(
            "Petrified + L10L (+67% phys amp) attack hit vs Lion (~192..210)",
            185..=218,
        ));

    let m_norm = s.checkpoint();
    s.hero(medusa).attack(away_foe).until_damage_on(away_foe);
    s.hero(medusa).stop();
    s.observe_damage_since(m_norm, away_foe)
        .total()
        .assert_in(Interval::data(
            "Non-petrified away_foe attack hit vs Lion (~115..124)",
            110..=130,
        ));

    // L25R (+3s -> 8.5s duration): at +6.5s after cast, Stone Gaze is STILL active on Medusa!
    s.advance(3.5.s());
    s.observe(medusa).has_effect(Ef::STONE_GAZE).assert_true();
}

#[test]
fn stone_gaze_petrifies_illusions_without_destroying_them() {
    // In Dota 7.42a build 7029, Stone Gaze petrifies facing illusions (stunned=true, alive=true)
    // instead of instant-killing them, whereas dotaoss destroys illusions on petrification!
    let (mut s, [medusa, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).level(18).learn(Ab::STONE_GAZE, 3),
        Seat::dire(HeroId::LION)
            .east(300)
            .item("item_manta")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Spawn Lion's Manta illusions and turn both Lion (control) and illusion 0 directly toward Medusa!
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let illu = s.illusion(foe, 0);
    s.hero(foe).move_to(arena_east(0));
    s.unit(illu).move_to(arena_east(0));
    s.advance(450.ms());
    s.hero(foe).stop();
    s.unit(illu).stop();

    s.hero(medusa)
        .cast(Ab::STONE_GAZE)
        .until_effect(medusa, Ef::STONE_GAZE);
    // At +0.5s: control proves BOTH real Lion and illusion are slowed by Stone Gaze facing!
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::STONE_GAZE_FACING)
        .assert_true();
    s.observe(illu)
        .has_effect(Ef::STONE_GAZE_FACING)
        .assert_true();

    // At +2.6s total: real Lion control is petrified & alive; illusion is ALSO petrified & alive!
    s.advance(2.1.s());
    s.observe(foe).alive.assert_true();
    s.observe(foe).stunned.assert_true();
    s.observe(illu).alive.assert_true();
    s.observe(illu).stunned.assert_true();
}

#[test]
fn stone_gaze_slows_again_after_the_stone_has_worn_off() {
    // Build 7029, rank 3: 5.5 s of gaze, 2 s of looking turn a hero to stone for 2.4 s. Live
    // `modifier_medusa_stone_gaze_facing` comes back with its 35 % slow as the stone wears off,
    // for the second that is left of the gaze.
    let (mut s, [medusa, lion]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).level(18).learn(Ab::STONE_GAZE, 3),
        Seat::dire(HeroId::LION)
            .east(400)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .no_auto_attack()
    .build();
    s.hero(lion).face_toward(medusa);
    s.advance(200.ms());
    s.hero(medusa)
        .cast(Ab::STONE_GAZE)
        .until_effect(medusa, Ef::STONE_GAZE);
    // Control: 290 less 35 %, before the stone.
    s.advance(1.s());
    s.observe(lion)
        .move_speed
        .assert_eq(Fixed::from_ratio(377, 2));
    s.observe(lion).stunned.assert_false();
    s.advance(1.5.s());
    s.observe(lion).stunned.assert_true();
    s.advance(2.5.s());
    s.observe(lion).stunned.assert_false();
    s.observe(medusa).has_effect(Ef::STONE_GAZE).assert_true();
    s.observe(lion)
        .move_speed
        .assert_eq(Fixed::from_ratio(377, 2));
}

#[test]
fn gorgon_grasp_damage_over_time_begins_with_its_blow() {
    // Rank 4: a blow of 240, and 48 a second every 0.2 s.
    let (mut s, [medusa, lion]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(7)
            .learn(Ab::GORGON_GRASP, 4),
        Seat::dire(HeroId::LION).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let grasp = s.checkpoint();
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(300))
        .until_damage_on(lion);
    s.advance(100.ms());
    s.observe_damage_since(grasp, lion)
        .by_ability(Ab::GORGON_GRASP)
        .assert_in(Interval::data("240 and one tick of 9.6, * 0.73", 180..=184));
    // Control: the whole of it is ten ticks in both, or eleven where live lands one more.
    s.advance(2.5.s());
    s.observe_damage_since(grasp, lion)
        .by_ability(Ab::GORGON_GRASP)
        .assert_in(Interval::data(
            "240 and ten or eleven ticks of 9.6, * 0.73",
            243..=255,
        ));
}

#[test]
fn gorgon_grasp_prevents_rooted_target_from_turning_away_from_stone_gaze() {
    // Live Dota 7029: Gorgon's Grasp root prevents the target from turning ("Rooted and taking
    // damage over time. Unable to turn."). An enemy facing Medusa when rooted by Gorgon's Grasp
    // cannot turn away when ordered to walk east, so Stone Gaze still slows them (-35% MS).
    // Control: the same enemy rooted by Rod of Atos CAN turn away and avoids Stone Gaze!
    let (mut s, [medusa, axe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(18)
            .learn(Ab::GORGON_GRASP, 4)
            .learn(Ab::STONE_GAZE, 3)
            .item("item_rod_of_atos"),
        Seat::dire(HeroId::AXE)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control 1: unrooted Axe facing Medusa turns EAST on `move_to` and avoids Stone Gaze!
    s.hero(axe).move_to(arena_east(0));
    s.advance(450.ms());
    s.hero(axe).stop();
    s.hero(axe).move_to(arena_east(1200));
    s.advance(600.ms());
    s.hero(axe).stop();
    s.hero(medusa)
        .cast(Ab::STONE_GAZE)
        .until_effect(medusa, Ef::STONE_GAZE);
    s.advance(500.ms());
    s.observe(axe)
        .has_effect(Ef::STONE_GAZE_FACING)
        .assert_false();
    s.wait_effect_end(medusa, Ef::STONE_GAZE);
    s.hero(medusa).refresh();
    s.hero(axe).at(arena_east(350)).stop();

    // Rod of Atos root lets Axe turn away from Medusa on `move_to` and avoid Stone Gaze slow!
    s.hero(axe).move_to(arena_east(0));
    s.advance(450.ms());
    s.hero(axe).stop();
    s.hero(medusa)
        .use_item_on("item_rod_of_atos", axe)
        .until_effect(axe, Ef::ROD_OF_ATOS_DEBUFF);
    s.hero(axe).move_to(arena_east(1200)); // order turn EAST away from Medusa while Atos-rooted
    s.advance(600.ms());
    s.hero(medusa)
        .cast(Ab::STONE_GAZE)
        .until_effect(medusa, Ef::STONE_GAZE);
    s.advance(500.ms());
    s.observe(axe)
        .has_effect(Ef::STONE_GAZE_FACING)
        .assert_false();

    // Reset after Stone Gaze ends; turn Axe WEST (toward Medusa) again.
    s.wait_effect_end(medusa, Ef::STONE_GAZE);
    s.hero(medusa).refresh();
    s.hero(axe).at(arena_east(350)).stop();
    s.hero(axe).move_to(arena_east(0));
    s.advance(450.ms());
    s.hero(axe).stop();

    // Control 2: Gorgon's Grasp root prevents turning away on `move_to`, so Stone Gaze slows Axe!
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(350))
        .until_effect(axe, Ef::GORGON_GRASP_ROOT);
    s.hero(axe).move_to(arena_east(1200));
    s.advance(600.ms());
    s.hero(medusa)
        .cast(Ab::STONE_GAZE)
        .until_effect(medusa, Ef::STONE_GAZE);
    s.advance(500.ms());
    s.observe(axe)
        .has_effect(Ef::STONE_GAZE_FACING)
        .assert_true();
}

#[test]
fn gorgon_grasp_prevents_turning_to_attack_target_behind_rooted_hero() {
    // Live Dota 7029: Gorgon's Grasp locks the rooted victim's facing (`prevent turning`), so
    // ordering the rooted victim to attack an enemy standing behind them (EAST, opposite Medusa)
    // does NOT turn them away from Stone Gaze — whereas Rod of Atos root DOES let them turn!
    let (mut s, [medusa, bait, axe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(18)
            .learn(Ab::GORGON_GRASP, 4)
            .learn(Ab::STONE_GAZE, 3)
            .item("item_rod_of_atos"),
        Seat::rad(HeroId::LION)
            .east(600)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Rod of Atos root lets Axe turn EAST to attack `bait` behind him -> avoids Stone Gaze!
    s.hero(axe).move_to(arena_east(0));
    s.advance(450.ms());
    s.hero(axe).stop();
    s.hero(medusa)
        .use_item_on("item_rod_of_atos", axe)
        .until_effect(axe, Ef::ROD_OF_ATOS_DEBUFF);
    s.hero(axe).attack(bait);
    s.advance(600.ms());
    s.hero(medusa)
        .cast(Ab::STONE_GAZE)
        .until_effect(medusa, Ef::STONE_GAZE);
    s.advance(500.ms());
    s.observe(axe)
        .has_effect(Ef::STONE_GAZE_FACING)
        .assert_false();

    // Reset after Stone Gaze ends; turn Axe WEST (toward Medusa) again.
    s.wait_effect_end(medusa, Ef::STONE_GAZE);
    s.hero(medusa).refresh();
    s.hero(axe).at(arena_east(350)).stop();
    s.hero(axe).move_to(arena_east(0));
    s.advance(450.ms());
    s.hero(axe).stop();

    // Root Axe with Gorgon's Grasp, order Axe to attack `bait` EAST behind him, then cast Stone Gaze!
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(350))
        .until_effect(axe, Ef::GORGON_GRASP_ROOT);
    s.hero(axe).attack(bait);
    s.advance(600.ms());
    s.hero(medusa)
        .cast(Ab::STONE_GAZE)
        .until_effect(medusa, Ef::STONE_GAZE);
    s.advance(500.ms());
    // Live Dota 7029: Gorgon's Grasp blocks turning even on attack orders -> still faces Stone Gaze!
    s.observe(axe)
        .has_effect(Ef::STONE_GAZE_FACING)
        .assert_true();
}

#[test]
fn gorgon_grasp_refresher_overlapping_casts_each_strike_target_once() {
    // Live Dota 7029: two overlapping Refresher casts of Gorgon's Grasp are independent, so even
    // when cast 2's volley 0 lands on Axe while cast 1's volley 0 has already fired (missed) and
    // cast 1's volley 1 is still pending on Axe, BOTH casts deal their 240 raw (175 post-MR) burst!
    let (mut s, [medusa, axe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(18)
            .learn(Ab::GORGON_GRASP, 4)
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .east(350)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: single R4 Gorgon's Grasp deals 1 burst (~175) + 2s DoT (~70..77) = ~245..255 on L1 Axe.
    let m_ctrl = s.checkpoint();
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(350))
        .until_cast();
    s.advance(3.5.s());
    s.observe_damage_since(m_ctrl, axe)
        .by_ability(Ab::GORGON_GRASP)
        .assert_in(Interval::data(
            "Single R4 Gorgon's Grasp burst + DoT on L1 Axe",
            235..=260,
        ));

    // Cast 1 aimed at east(350) (volley 0 is at ~+95 behind aim, misses Axe at +350; volley 1 is ON +350 at t=1.05s!).
    // Wait 0.2s, Refresh, Cast 2 aimed at east(605) so cast 2's volley 0 lands ON +350 at t=1.00s (AFTER cast 1
    // volley 0 at 0.80s and BEFORE cast 1 volley 1 at 1.05s)!
    s.hero(medusa).refresh();
    s.hero(axe).refresh();
    let m_ref = s.checkpoint();
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(350))
        .until_cast();
    s.advance(200.ms());
    s.hero(medusa).use_item("item_refresher").until_cast();
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(605))
        .until_cast();
    s.advance(3.6.s());
    // Live Dota 7029: BOTH bursts (2 * 175 = 350) + DoT (~70..84) = ~415..445 total!
    s.observe_damage_since(m_ref, axe)
        .by_ability(Ab::GORGON_GRASP)
        .assert_in(Interval::data(
            "Two overlapping Gorgon's Grasp bursts (2 * 175) + DoT (~415..450)",
            405..=455,
        ));
}

#[test]
#[ignore = "pv3 RED: A strong dispel leaves the stone of Stone Gaze on"]
fn stone_gaze_petrify_is_removed_by_a_strong_dispel() {
    let (mut s, [medusa, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA).level(18).learn(Ab::STONE_GAZE, 3),
        Seat::dire(HeroId::PUDGE).east(400).facing(ARENA_WEST),
    ])
    .passive()
    .build();
    s.hero(medusa).cast(Ab::STONE_GAZE).until_cast();
    s.advance(2200.ms());
    // Control: he has watched for two seconds and is stone.
    s.observe(foe)
        .has_effect(Ef::STONE_GAZE_STONE)
        .assert_true();
    s.strong_dispel_debuffs(foe);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::STONE_GAZE_STONE)
        .assert_false();
    s.observe(foe).stunned.assert_false();
}

#[test]
#[ignore = "pv3 RED: Stone Gaze turns nobody to stone twice, however long he watches"]
fn stone_gaze_petrifies_again_after_two_more_seconds_of_watching() {
    // The duration talent (8.5 s) leaves time for a second stone: 2.0 s of watching, 2.4 s of
    // stone, 2.0 s of watching.
    let (mut s, [medusa, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(25)
            .learn(Ab::STONE_GAZE, 3)
            .talent(TalentSlot::of::<7>()),
        Seat::dire(HeroId::PUDGE).east(400).facing(ARENA_WEST),
    ])
    .passive()
    .build();
    s.hero(medusa).cast(Ab::STONE_GAZE).until_cast();
    s.advance(2200.ms());
    // Control: the first stone comes and wears off.
    s.observe(foe)
        .has_effect(Ef::STONE_GAZE_STONE)
        .assert_true();
    s.advance(2500.ms());
    s.observe(foe)
        .has_effect(Ef::STONE_GAZE_STONE)
        .assert_false();
    s.advance(2500.ms());
    s.observe(foe)
        .has_effect(Ef::STONE_GAZE_STONE)
        .assert_true();
}

/// Lina in Gorgon's Grasp with Medusa behind her is told to cast `spell` at Medusa: whether it
/// has gone off 0.9 s later, still in the Grasp.
fn assert_grasp_keeps_her_from_casting_behind(spell: Ab) {
    let (mut s, [medusa, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(18)
            .learn(Ab::GORGON_GRASP, 4),
        Seat::dire(HeroId::LINA)
            .east(400)
            .level(18)
            .learn(Ab::DRAGON_SLAVE, 4)
            .learn(Ab::LAGUNA_BLADE, 1)
            .facing(arena_east(900)),
    ])
    .passive()
    .build();
    s.hero(medusa)
        .cast_on(Ab::GORGON_GRASP, arena_east(400))
        .until_cast();
    s.advance(1300.ms());
    // Control: she is held.
    s.observe(foe).rooted.assert_true();
    if spell == Ab::DRAGON_SLAVE {
        s.hero(foe).cast_on(spell, ARENA_WEST);
    } else {
        s.hero(foe).cast_on(spell, medusa);
    }
    s.advance(900.ms());
    s.observe(foe).ability(spell).cooldown.assert_eq(0.s());
}

#[test]
#[ignore = "pv3 RED: Who cannot turn in Gorgon's Grasp casts behind himself as if he faced there"]
fn gorgon_grasp_keeps_a_hero_from_casting_at_a_point_behind_her() {
    assert_grasp_keeps_her_from_casting_behind(Ab::DRAGON_SLAVE);
}

#[test]
#[ignore = "pv3 RED: Who cannot turn in Gorgon's Grasp casts behind himself as if he faced there"]
fn gorgon_grasp_keeps_a_hero_from_casting_on_a_foe_behind_her() {
    assert_grasp_keeps_her_from_casting_behind(Ab::LAGUNA_BLADE);
}
