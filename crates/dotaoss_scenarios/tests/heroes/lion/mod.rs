//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Lion (`npc_dota_hero_lion`).

mod dotaoss_only;

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{
    AbilityId as Ab, CreepTier, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot,
    Team, UnitKind, Vec2,
};
use dotaoss_scenarios::helpers::{ab_key, arena_passive, rad};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};
use dotaoss_testkit::{SeatHandle, UnitHandle};

const DIRE_FOUNTAIN: Vec2 = Vec2::from_ints(16368, 15808);

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

// =============================================================================
// Section A: Base Stats, Growth (L1..L30), L10L MS, and To Hell and Back Innate
// =============================================================================

#[test]
fn lion_base_stats_growth_l1_to_l30_and_l10l_move_speed() {
    // Lion 7.42a (`build 7029`, Intelligence):
    // STR 18 (+2.4), AGI 18 (+1.7), INT 19 (+3.5), base armor 0, dmg 29..35 (avg 32 + floor(INT)),
    // MS 290 (+20 L10L = 310), attack range 600.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // L1: HP 560 (200+20*18), Mana 303 (75+12*19), Armor 3.0 (0+18/6), MS 290, avg dmg 51 (32+19).
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);
    s.observe(lion).move_speed.assert_eq(fx(290));
    s.observe(lion).armor.assert_in(Interval::data(
        "L1 Lion armor 0 + 18/6 = 3.0",
        Fixed::from_ratio(299, 100)..=Fixed::from_ratio(301, 100),
    ));
    s.observe(lion).attack_damage.assert_eq(51);

    // L6: STR 30, AGI 26.5, INT 36.5 -> HP 800, Mana 507, avg dmg 68.
    s.hero(lion).level(6);
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(800);
    s.observe(lion).max_mana.assert_eq(507);
    s.observe(lion).attack_damage.assert_eq(68);

    // L25: STR 75.6->75, AGI 58.8, INT 103 -> HP 1700, Mana 1311, avg dmg 135.
    s.hero(lion).level(25);
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(1700);
    s.observe(lion).max_mana.assert_eq(1311);
    s.observe(lion).attack_damage.assert_eq(135);

    // L30: STR 87.6->87, AGI 67.3, INT 120.5->120 -> HP 1940, Mana 1515, avg dmg 152.
    s.hero(lion).level(30);
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(1940);
    s.observe(lion).max_mana.assert_eq(1515);
    s.observe(lion).attack_damage.assert_eq(152);

    // L10L +20 MS -> 310.
    s.hero(lion).talent(TalentSlot::of::<0>());
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(fx(310));
}

#[test]
fn to_hell_and_back_debuff_amp_respawn_spell_amp_nullifier_and_kill_clear() {
    // 1. Killing an enemy hero grants TO_HELL_AND_BACK_BUFF (+20% debuff amp -> R4 Hex 3.2s -> 3.84s)
    //    until the victim respawns; Nullifier Basic Dispel removes it (confirmed on live Dota 7029).
    // 2. Lion respawning grants TO_HELL_AND_BACK_RESPAWN_BUFF (+15% spell amp -> R1 Earth Spike
    //    105*1.15*0.73 = 88..89 vs 77 unamped); Nullifier removes it and scoring a hero kill clears it.
    let (mut s, [lion, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .skills(&[(Ab::EARTH_SPIKE, 1)]),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(1)
            .item("item_nullifier")
            .item(ItemId::HEART), // 27% MR (0.73)
        Seat::dire(HeroId::PUDGE)
            .offset(400, 150)
            .level(1)
            .item("item_nullifier")
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Kill L1 Lion -> wait 13s respawn -> Back From Hell (+15% spell amp) active!
    s.hero(foe1).hit(lion, 2000, DamageKind::Pure);
    s.advance(100.ms());
    s.observe(lion).alive.assert_false();
    s.advance(13.0.s());
    s.observe(lion).alive.assert_true();
    s.hero(lion).at(arena_east(0));
    s.advance(100.ms());
    s.observe(lion)
        .has_effect(Ef::LION_TO_HELL_AND_BACK_RESPAWN_BUFF)
        .assert_true();

    // R1 Earth Spike (105) * 1.15 * 0.73 = 88..89!
    let m1 = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe1).until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m1, foe1)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_in(Interval::data(
            "Back From Hell +15% spell amp R1 Earth Spike (105*1.15*0.73=88)",
            84..=92,
        ));

    // Nullifier Basic Dispel removes Back From Hell respawn buff in both engines!
    s.advance(700.ms()); // wait out 1.3s stun
    s.hero(foe1)
        .use_item_on("item_nullifier", lion)
        .until_cast();
    s.advance(600.ms());
    s.observe(lion)
        .has_effect(Ef::LION_TO_HELL_AND_BACK_RESPAWN_BUFF)
        .assert_false();

    // Wait out Nullifier's 5s continuous dispel debuff, then level Lion to 18 -> kill foe1!
    s.advance(5.2.s());
    s.hero(lion)
        .level(18)
        .learn(Ab::HEX, 4)
        .learn(Ab::FINGER_OF_DEATH, 3)
        .refresh_hero(true, true);
    s.hero(foe1).hit(foe1, 1300, DamageKind::Pure);
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe1).until_cast();
    s.advance(500.ms());
    s.observe(foe1).alive.assert_false();
    s.observe(lion)
        .has_effect(Ef::LION_TO_HELL_AND_BACK_BUFF)
        .assert_true();

    // While TO_HELL_AND_BACK_BUFF is active, R4 Hex on foe2 lasts 3.84s (> 3.2s base -> still Hexed at +3.5s)!
    s.hero(lion).cast_on(Ab::HEX, foe2).until_cast();
    s.advance(3.5.s());
    s.observe(foe2).hexed.assert_true();
    s.advance(500.ms());
    s.observe(foe2).hexed.assert_false();

    // Nullifier Basic Dispel removes TO_HELL_AND_BACK_BUFF too!
    s.hero(foe2)
        .use_item_on("item_nullifier", lion)
        .until_cast();
    s.advance(600.ms());
    s.observe(lion)
        .has_effect(Ef::LION_TO_HELL_AND_BACK_BUFF)
        .assert_false();
}

#[test]
fn lion_to_hell_and_back_innate_level_is_1() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion)
        .ability(Ab::TO_HELL_AND_BACK)
        .level
        .assert_eq(1);
}

#[test]
fn to_hell_and_back_is_not_breakable() {
    // Live Dota 7.42a (`build 7029`): killing an enemy hero while Lion is Broken by Silver Edge
    // STILL grants `modifier_lion_to_hell_and_back_buff = true`.
    // dotaoss (`systems/lion.rs:658`) checks `if !self.broken(lion)` -> false.
    let (mut s, [lion, breaker, victim]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(18)
            .skills(&[(Ab::FINGER_OF_DEATH, 3)]),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .item(ItemId::SILVER_EDGE)
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(400).item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(breaker).use_item(ItemId::SILVER_EDGE);
    s.advance(150.ms());
    s.hero(breaker).attack(lion).until_hit_on(lion);
    s.hero(breaker).hold();
    s.advance(100.ms());
    // In-test control: Lion IS Broken and kills victim in both engines.
    s.observe(lion).broken.assert_true();

    s.hero(victim).hit(victim, 1300, DamageKind::Pure);
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, victim)
        .until_cast();
    s.advance(450.ms());
    s.observe(victim).alive.assert_false();
    s.observe(lion)
        .has_effect(Ef::LION_TO_HELL_AND_BACK_BUFF)
        .assert_true();
}

// =============================================================================
// Section B: Earth Spike (Q)
// =============================================================================

#[test]
fn earth_spike_ranks_air_time_overlapping_dispel_bkb_linkens_talents_and_tp() {
    // R1..R4: CD 14/13/12/11, dmg 105/170/235/300, stun 1.3/1.6/1.9/2.2s, 0.5s air time before dmg,
    // unit-target ignores Linken's & Lotus, Strong dispel during air time ends stun & deals landing dmg,
    // overlapping casts within air time both deal full dmg, BKB takes mitigated dmg (88) without stun,
    // L20L 30-deg cone, L25L +600 range, TP Scroll interrupt.
    let (mut s, [lion, foe, foe_side, lc, tp_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).offset(0, -100).level(25),
        Seat::dire(HeroId::SVEN)
            .offset(400, -100)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_lotus_orb")
            .item("item_black_king_bar")
            .item(ItemId::HEART), // 28.44% MR w/ Linken's (0.7156), 27% MR (0.73) without
        Seat::dire(HeroId::PUDGE)
            .offset(650, 140) // 240u north of y=-100 line: outside bare 140+24, inside L20L cone!
            .item(ItemId::HEART),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .offset(-100, 120) // behind Lion, within 700u Press the Attack range of foe
            .level(7)
            .skills(&[(Ab::PRESS_THE_ATTACK, 4)]),
        Seat::dire(HeroId::AXE)
            .offset(-300, -100)
            .item(ItemId::TOWN_PORTAL_SCROLL)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Unit-target R1 Earth Spike vs Linken's + Lotus + 0.5s air time (105*0.7156 = 75)!
    s.hero(lion).learn(Ab::EARTH_SPIKE, 1);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let m1 = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe).until_cast();
    s.observe(lion)
        .ability(Ab::EARTH_SPIKE)
        .cooldown
        .assert_in(Interval::data("R1 Earth Spike CD 14s", 13.6.s()..=14.s()));
    s.advance(250.ms()); // hit at ~143ms -> stunned in air, 0 damage yet!
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_eq(0);
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(lion).stunned.assert_false();
    s.advance(500.ms()); // landed after 0.5s air time!
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_in(Interval::data(
            "R1 Earth Spike landing dmg 105*0.7156=75",
            73..=78,
        ));
    s.observe_damage(foe_side)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_eq(0);

    // 2. R4 Earth Spike (300 raw, CD 11s) + Strong dispel during 0.5s air time -> ends stun & deals 219!
    s.advance(1.0.s());
    s.hero(lion)
        .learn(Ab::EARTH_SPIKE, 3)
        .refresh_hero(true, true);
    s.hero(foe)
        .backpack(ItemId::LINKENS_SPHERE, 0)
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m4 = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe).until_cast();
    s.observe(lion)
        .ability(Ab::EARTH_SPIKE)
        .cooldown
        .assert_in(Interval::data("R4 Earth Spike CD 11s", 10.6.s()..=11.s()));
    s.advance(200.ms()); // in air -> Strong dispel!
    s.hero(lc).cast_on(Ab::PRESS_THE_ATTACK, foe).until_cast();
    s.advance(150.ms());
    s.observe(foe).stunned.assert_false();
    s.advance(450.ms());
    s.observe_damage_since(m4, foe)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_in(Interval::data(
            "R4 Earth Spike Strong dispel mid-air dmg (300*0.73=219)",
            214..=224,
        ));

    // 3. Overlapping casts within 0.5s air time: BOTH deal full 219 dmg (= 438)!
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    let mov = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe).until_cast();
    s.advance(180.ms()); // mid-air -> refresh and cast 2nd Earth Spike!
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(mov, foe)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_in(Interval::data(
            "Overlapping R4 Earth Spikes both deal full dmg (2*219=438)",
            428..=448,
        ));

    // 4. BKB: takes mitigated Magical dmg (300*0.292=88) and is NOT stunned!
    s.advance(1.4.s());
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mb = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, arena_offset(400, -100))
        .until_cast();
    s.advance(900.ms());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(mb, foe)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_in(Interval::data(
            "R4 Earth Spike vs BKB Sven (300*0.292=88)",
            84..=92,
        ));

    // 5. L20L cone + L25L +600 range hits foe_side (650, 140) and far foe (1200, -100)!
    s.advance(8.5.s()); // wait out 9s BKB
    s.hero(lion)
        .talent(TalentSlot::of::<4>()) // L20L cone
        .talent(TalentSlot::of::<6>()) // L25L +600 range
        .refresh_hero(true, true);
    s.hero(foe)
        .at(arena_offset(1200, -100))
        .refresh_hero(true, true);
    s.advance(100.ms());
    let mc = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, arena_offset(1100, -100))
        .until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(mc, foe_side)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_in(Interval::data(
            "L20L cone hits foe_side (300*0.73=219)",
            214..=224,
        ));
    s.observe_damage_since(mc, foe)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_in(Interval::data(
            "L25L +600 range hits 1200u (300*0.73=219)",
            214..=224,
        ));

    // 6. TP Scroll interrupt!
    s.hero(lion).refresh_hero(true, true);
    s.hero(tp_foe).refresh_hero(true, true);
    s.hero(tp_foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN);
    s.advance(0.4.s());
    s.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, arena_offset(-300, -100))
        .until_cast();
    s.advance(3.2.s());
    s.observe(tp_foe).pos.assert_within(
        arena_offset(-300, -100),
        Interval::data("Earth Spike interrupts TP Scroll", fx(0)..=fx(100)),
    );
}

#[test]
fn earth_spike_kaya_spell_amp_is_dynamic_not_snapshotted() {
    // Live Dota 7.42a (`build 7029`): backpacking Kaya (+6% spell amp) during Earth Spike's 0.5s
    // air time drops landing damage to unamped (R4 300*0.73 = 219).
    let (mut s, [lion, foe, ctrl_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(18)
            .skills(&[(Ab::EARTH_SPIKE, 4)])
            .item(ItemId::KAYA),
        Seat::dire(HeroId::SVEN).east(400).item(ItemId::HEART), // 27% MR (0.73)
        Seat::dire(HeroId::PUDGE).east(-400).item(ItemId::HEART), // Kaya positive control
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Positive control: Kaya (+6% spell amp in 7.42a) IS live -> Earth Spike WITH Kaya deals 300*1.06*0.73 = 232..233!
    let m_ctrl = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ctrl_foe).until_cast();
    s.advance(900.ms());
    s.observe_damage_since(m_ctrl, ctrl_foe)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_in(Interval::data(
            "Positive control: R4 Earth Spike w/ Kaya (+6%) = 233",
            228..=238,
        ));

    // Now cast R4 Earth Spike on foe and backpack Kaya during the 0.5s air time!
    s.hero(lion).refresh_hero(true, true);
    let m_swap = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe).until_cast();
    s.advance(250.ms()); // stunned in air, 0 dmg yet -> backpack Kaya!
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_swap, foe)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_eq(0);
    s.hero(lion).backpack(ItemId::KAYA, 0);
    s.advance(550.ms());
    s.observe_damage_since(m_swap, foe)
        .by_ability(Ab::EARTH_SPIKE)
        .assert_in(Interval::data(
            "R4 Earth Spike Kaya backpacked mid-air lands unamped (219 vs 236 snap)",
            214..=224,
        ));
}

// =============================================================================
// Section C: Hex (W)
// =============================================================================

#[test]
fn hex_ranks_ms_stacking_linkens_lotus_dispel_l15r_l25r_gleipnir_and_tp() {
    // R4 Hex: 0s cast point, CD 12s (-2s L15R = 10s), base MS 120 + Boots (+45) + Wind Lace (+15)
    // = 180 * 1.06 (Yasha) = 190.8; silences/mutes/disarms (not Break); Strong dispel clears;
    // Linken's blocks & Lotus reflects; L25R converts to 250 AoE ground-target (+Gleipnir 310 AoE);
    // TP Scroll interrupt!
    let (mut s, [lion, foe, foe2, lc, tp_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(25),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::BOOTS)
            .item("item_wind_lace")
            .item("item_yasha"),
        Seat::dire(HeroId::PUDGE)
            .east(690) // 290u east of foe: > 250+24 bare L25R AoE, < 310+24 Gleipnir
            .item(ItemId::LINKENS_SPHERE)
            .item("item_lotus_orb"),
        Seat::dire(HeroId::LEGION_COMMANDER)
            .offset(400, -160)
            .level(7)
            .skills(&[(Ab::PRESS_THE_ATTACK, 4)]),
        Seat::dire(HeroId::AXE)
            .east(-300)
            .item(ItemId::TOWN_PORTAL_SCROLL),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. R4 Hex: 12s CD, MS 190.8, silenced/disarmed/not-broken, Strong dispel clears!
    s.hero(lion).learn(Ab::HEX, 4);
    s.advance(100.ms());
    s.hero(lion).cast_on(Ab::HEX, foe).until_cast();
    s.observe(lion)
        .ability(Ab::HEX)
        .cooldown
        .assert_in(Interval::data("R4 Hex CD 12s", 11.7.s()..=12.s()));
    s.observe(foe).hexed.assert_true();
    s.observe(foe).silenced.assert_true();
    s.observe(foe).disarmed.assert_true();
    s.observe(foe).broken.assert_false();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Hex MS (120 + 45 Boots + 15 Wind Lace) * 1.06 Yasha = 190.8",
        Fixed::from_ratio(1898, 10)..=Fixed::from_ratio(1918, 10),
    ));

    // Strong dispel (Press the Attack) removes Hex!
    s.hero(lc).cast_on(Ab::PRESS_THE_ATTACK, foe).until_cast();
    s.advance(150.ms());
    s.observe(foe).hexed.assert_false();

    // 2. Linken's blocks primary Hex, Lotus reflects Hex onto Lion!
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe2)
        .use_item_on("item_lotus_orb", foe2)
        .until_cast();
    s.hero(lion).cast_on(Ab::HEX, foe2).until_cast();
    s.advance(150.ms());
    s.observe(foe2).hexed.assert_false();
    s.observe(foe2)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's 14s CD - 0.1s (live 13.9) / 0.17s (dotaoss 13.83, blocks 2 ticks earlier)",
            13.8.s()..=13.9.s(),
        ));
    s.observe(lion).hexed.assert_true();
    s.advance(3.4.s());

    // 3. TP Scroll interrupt (before L25R converts Hex to ground-target)!
    s.hero(lion).refresh_hero(true, true);
    s.hero(tp_foe).refresh_hero(true, true);
    s.hero(tp_foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, DIRE_FOUNTAIN);
    s.advance(0.4.s());
    s.hero(lion).cast_on(Ab::HEX, tp_foe).until_cast();
    s.advance(3.2.s());
    s.observe(tp_foe).pos.assert_within(
        arena_east(-300),
        Interval::data("Hex interrupts TP Scroll", fx(0)..=fx(100)),
    );

    // 4. L15R (-2s CD -> 10s) + L25R (250 AoE ground-target) + Gleipnir (+60 -> 310 hits foe2 at 290u)!
    s.hero(lion)
        .talent(TalentSlot::of::<3>()) // L15R -2s Hex CD
        .talent(TalentSlot::of::<7>()) // L25R 250 AoE Hex
        .refresh_hero(true, true);
    s.hero(foe2)
        .backpack(ItemId::LINKENS_SPHERE, 0)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion).cast_on(Ab::HEX, arena_east(400)).until_cast();
    s.observe(lion)
        .ability(Ab::HEX)
        .cooldown
        .assert_in(Interval::data("L15R Hex CD 10s", 9.7.s()..=10.s()));
    s.observe(foe).hexed.assert_true();
    s.observe(foe2).hexed.assert_false();

    s.hero(lion).item("item_gungir").refresh_hero(true, true);
    s.hero(lion).cast_on(Ab::HEX, arena_east(400)).until_cast();
    s.observe(foe2).hexed.assert_true();
}

// =============================================================================
// Section D: Mana Drain (E)
// =============================================================================

#[test]
fn mana_drain_enemy_empty_slow_ally_transfer_talents_shard_and_linkens_lotus() {
    // R4: CD 6s, 120 mana/s (+45 L15L = 165/s), -30% slow (+10% L10R = -40%), +15% empty-mana slow
    // (-45% bare), 0 damage, 1100 break dist (+200 Shard = 1300), ally +15% MS (50% of 30%),
    // Shard grants Debuff Immunity + 60% MR while channeling; Linken's blocks & Lotus reflects!
    let (mut s, [lion, ally, foe, stunner, lk_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(18)
            .skills(&[(Ab::MANA_DRAIN, 4)]),
        Seat::rad(HeroId::SVEN).offset(0, 150).item(ItemId::HEART), // 325 MS
        Seat::dire(HeroId::PUDGE).east(400).item(ItemId::HEART),    // 280 MS, 267 mana
        Seat::dire(HeroId::LION)
            .offset(500, 100)
            .level(10)
            .skills(&[(Ab::EARTH_SPIKE, 4)])
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(500, -100)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_lotus_orb")
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. R4 Mana Drain on foe: -30% slow (280*0.7=196) -> empties mana -> -45% slow (154), 0 dmg, breaks >1100u!
    let m0 = s.checkpoint();
    s.hero(lion).cast_on(Ab::MANA_DRAIN, foe).until_cast();
    s.advance(250.ms());
    s.observe(foe).has_effect(Ef::LION_MANA_DRAIN).assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "R4 Mana Drain -30% slow on Pudge (280*0.70=196)",
        fx(194)..=fx(198),
    ));
    s.advance(2.5.s()); // Pudge's 267 mana emptied at 120/s -> -45% slow!
    s.observe(foe)
        .mana
        .assert_in(Interval::data("Foe mana drained to 0", 0..=10));
    s.observe(foe).move_speed.assert_in(Interval::data(
        "R4 Mana Drain empty-mana -45% slow (280*0.55=154)",
        fx(152)..=fx(156),
    ));
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::MANA_DRAIN)
        .assert_eq(0);
    // Move foe beyond 1100u -> breaks channel!
    s.hero(foe).at(arena_east(1200));
    s.advance(200.ms());
    s.observe(foe)
        .has_effect(Ef::LION_MANA_DRAIN)
        .assert_false();

    // 2. Ally transfer: R4 grants ally +15% MS (325*1.15=373.75)!
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).cast_on(Ab::MANA_DRAIN, ally).until_cast();
    s.advance(400.ms());
    s.observe(ally).move_speed.assert_in(Interval::data(
        "R4 Mana Drain ally +15% MS on Sven (325*1.15=373.75)",
        fx(372)..=fx(376),
    ));
    s.hero(lion).stop();
    s.advance(100.ms());

    // 3. Shard (+200 break dist = 1300, Debuff Immunity vs Earth Spike) + L10R (-40% slow = 168) + L15L!
    s.hero(lion)
        .shard()
        .talent(TalentSlot::of::<1>()) // L10R +10% slow
        .talent(TalentSlot::of::<2>()) // L15L +45 mana/s
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(400)).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion).cast_on(Ab::MANA_DRAIN, foe).until_cast();
    s.advance(350.ms());
    s.observe(foe).has_effect(Ef::LION_MANA_DRAIN).assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "L10R Mana Drain -40% slow on Pudge (280*0.60=168)",
        fx(166)..=fx(170),
    ));
    // Enemy Earth Spike does NOT stun Debuff-Immune Shard-channeling Lion!
    s.hero(stunner).cast_on(Ab::EARTH_SPIKE, lion).until_cast();
    s.advance(400.ms());
    s.observe(lion).stunned.assert_false();
    // Shard +200 break dist (1300): foe at 1200u stays tethered!
    s.hero(foe).at(arena_east(1200));
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::LION_MANA_DRAIN).assert_true();
    s.hero(lion).stop();
    s.advance(2.2.s()); // wait out dormant Earth Spike stun waking after Shard immunity ends

    // 4. Linken's blocks primary Mana Drain & Lotus reflects Mana Drain back onto Lion!
    s.hero(lion).refresh_hero(true, true);
    s.hero(lk_foe)
        .use_item_on("item_lotus_orb", lk_foe)
        .until_cast();
    s.hero(lion).cast_on(Ab::MANA_DRAIN, lk_foe).until_cast();
    s.advance(250.ms());
    s.observe(lk_foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's 14s CD - 0.2s (live 13.8) / 0.27s (dotaoss 13.73, blocks 2 ticks earlier)",
            13.7.s()..=13.8.s(),
        ));
    s.observe(lk_foe)
        .has_effect(Ef::LION_MANA_DRAIN)
        .assert_false();
    s.observe(lion)
        .has_effect(Ef::LION_MANA_DRAIN)
        .assert_true();
}

#[test]
fn mana_drain_shard_extra_targets_search_around_lion_not_primary() {
    // Live Dota 7.42a (`build 7029`): Shard Mana Drain searches for +2 bonus enemy targets around
    // LION (tethering foe_near_lion at -300u, NOT foe_near_pri at +900u).
    // dotaoss (`systems/lion.rs:216`) searches around `pos(primary)` -> tethers foe_near_pri instead!
    let (mut s, [lion, foe_pri, foe_near_lion, foe_near_pri]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(18)
            .skills(&[(Ab::MANA_DRAIN, 4)])
            .shard(),
        Seat::dire(HeroId::PUDGE).east(500).item(ItemId::HEART),
        Seat::dire(HeroId::AXE).east(-300).item(ItemId::HEART), // 300u from Lion, 800u from primary
        Seat::dire(HeroId::SVEN).east(900).item(ItemId::HEART), // 900u from Lion, 400u from primary
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(lion).cast_on(Ab::MANA_DRAIN, foe_pri).until_cast();
    s.advance(500.ms());
    // In-test control: primary target is tethered in both engines!
    s.observe(foe_pri)
        .has_effect(Ef::LION_MANA_DRAIN)
        .assert_true();
    // RED assertions: bonus target searches around Lion (hits foe_near_lion, skips foe_near_pri)!
    s.observe(foe_near_lion)
        .has_effect(Ef::LION_MANA_DRAIN)
        .assert_true();
    s.observe(foe_near_pri)
        .has_effect(Ef::LION_MANA_DRAIN)
        .assert_false();
}

#[test]
fn mana_drain_shard_takes_further_targets_from_all_of_its_cast_range() {
    let pudge_at = |east, north| {
        Seat::dire(HeroId::PUDGE)
            .offset(east, north)
            .item(ItemId::HEART)
    };
    let (mut s, [lion, target, inside, outside]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(18)
            .skills(&[(Ab::MANA_DRAIN, 4)])
            .shard(),
        pudge_at(500, 0),
        pudge_at(500, 680),  // 844u from Lion
        pudge_at(500, -780), // 926u from Lion
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(lion).cast_on(Ab::MANA_DRAIN, target).until_cast();
    s.advance(500.ms());
    s.observe(inside)
        .has_effect(Ef::LION_MANA_DRAIN)
        .assert_true();
    s.observe(outside)
        .has_effect(Ef::LION_MANA_DRAIN)
        .assert_false();
}

#[test]
fn lion_mana_drain_rejects_zero_mana_melee_creeps() {
    let (mut s, [lion, _]) = TestServer::arena([
        Seat::rad(HeroId::LION).learn(Ab::MANA_DRAIN, 1),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_lane_creep(
        lion,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        arena_east(250),
    );
    s.advance(100.ms());
    s.hero(lion).cast_on(Ab::MANA_DRAIN, creep);
    s.advance(500.ms());
    s.observe(lion)
        .ability(Ab::MANA_DRAIN)
        .cooldown
        .assert_eq(Duration::ZERO);
}

#[test]
fn l25r_area_hex_destroys_enemy_illusions_inside_its_radius_only() {
    // The exporter cannot target an illusion with a unit order, so the illusion is hit by the
    // L25R ground-target Hex (250 radius) instead.
    let (mut s, [lion, naga]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(25).skills(&[(Ab::HEX, 4)]),
        Seat::dire(HeroId::NAGA_SIREN)
            .east(600)
            .level(18)
            .skills(&[(Ab::MIRROR_IMAGE, 4)])
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(lion).talent(TalentSlot::of::<7>()); // L25R 250 AoE Hex
    s.advance(100.ms());

    s.hero(naga).cast(Ab::MIRROR_IMAGE).until_cast();
    s.advance(500.ms());
    let hexed_illusion = s.illusion(naga, 0);
    let spared_illusion = s.illusion(naga, 1);
    s.unit(hexed_illusion).at(arena_east(400)).hold();
    s.unit(spared_illusion).at(arena_east(900)).hold();
    s.hero(naga).at(arena_offset(400, -300)).hold();
    s.advance(100.ms());
    s.observe_unit(hexed_illusion).alive.assert_true();

    s.hero(lion).cast_on(Ab::HEX, arena_east(400)).until_cast();
    s.advance(100.ms());
    s.observe_unit(hexed_illusion).alive.assert_false();
    s.observe_unit(spared_illusion).alive.assert_true();
}

// =============================================================================
// Section E: Finger of Death (R) & Fist of Death (Finger Punch)
// =============================================================================

#[test]
fn finger_of_death_delay_euls_scepter_gleipnir_bkb_linkens_lotus_and_unmarked_kill() {
    // 1. Linken's blocks primary Finger, Lotus reflects onto Lion; Lion STILL receives Finger Punch
    //    (+30 MS -> 320, undispellable by Nullifier), while the reflecting hero does NOT.
    // 2. 0.25s delay dodged by Eul's invulnerability, while Scepter STILL splashes nearby enemies
    //    (widened to 385u by Gleipnir) and deals mitigated Magical damage through BKB!
    // 3. Unmarked Dagon kill while Finger Punch is active grants NO Finger kill stack.
    let (mut s, [lion, foe, splash_foe, far_splash, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(20)
            .skills(&[(Ab::FINGER_OF_DEATH, 3)])
            .item(ItemId::DAGON),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::CYCLONE)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_lotus_orb")
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE)
            .offset(400, 150) // 150u from foe (< 325 Scepter splash)
            .item("item_nullifier")
            .item(ItemId::HEART), // 27% MR (0.73)
        Seat::dire(HeroId::AXE)
            .east(765) // 365u from foe (> 325+24 bare, < 385+24 Gleipnir)
            .item(ItemId::HEART), // 27.25% MR (0.7275)
        Seat::dire(HeroId::LION)
            .offset(400, -150) // 150u from foe (< 325 Scepter splash)
            .item("item_black_king_bar")
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Linken's + Lotus: blocks primary, reflects onto Lion, Lion gets Finger Punch (+30 MS -> 320), foe does NOT!
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    let m_lk = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(450.ms());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's 14s CD - 0.4s (live 13.6) / 0.47s (dotaoss 13.53, blocks 2 ticks earlier)",
            13.5.s()..=13.6.s(),
        ));
    s.observe_damage_since(m_lk, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(0);
    s.observe_damage_since(m_lk, lion)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Lotus-reflected Finger of Death on Lion (509 in both engines)",
            509..=509,
        ));
    s.observe(lion)
        .has_effect(Ef::LION_FINGER_PUNCH)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::LION_FINGER_PUNCH)
        .assert_false();
    s.observe(lion).move_speed.assert_eq(fx(320));

    // Nullifier does NOT dispel Finger Punch!
    s.hero(splash_foe)
        .use_item_on("item_nullifier", lion)
        .until_cast();
    s.advance(600.ms());
    s.observe(lion)
        .has_effect(Ef::LION_FINGER_PUNCH)
        .assert_true();

    // Unmarked Dagon kill on far_splash grants NO Finger kill stack (attack_damage unchanged)!
    s.hero(far_splash).hit(far_splash, 1300, DamageKind::Pure);
    s.hero(lion)
        .use_item_on(ItemId::DAGON, far_splash)
        .until_cast();
    s.advance(200.ms());
    s.observe(far_splash).alive.assert_false();
    // L20 Lion (117 base) + Dagon (+14 INT -> 131) + Finger Punch R3 (+40, 0 stacks) = 171!
    s.observe(lion).attack_damage.assert_in(Interval::data(
        "0-stack Finger Punch after unmarked Dagon kill",
        155..=178,
    ));

    // 2. Scepter + Gleipnir + Eul's dodge on primary + BKB splash!
    s.hero(lion)
        .scepter()
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(foe)
        .backpack(ItemId::LINKENS_SPHERE, 0)
        .refresh_hero(true, true);
    s.hero(splash_foe).refresh_hero(true, true);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let me = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.hero(foe).use_item_on(ItemId::CYCLONE, foe).until_cast();
    s.advance(450.ms());
    // Primary dodged with Eul's (0 dmg), Scepter STILL splashes splash_foe (900*0.73=657) AND BKB bkb_foe (900*0.292=263)!
    s.observe_damage_since(me, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(0);
    s.observe_damage_since(me, splash_foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Scepter Finger splash while primary in Eul's (900*0.73=657)",
            648..=666,
        ));
    s.observe_damage_since(me, bkb_foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Scepter Finger splash vs BKB (900*0.292=263)",
            254..=272,
        ));
}

#[test]
fn finger_punch_cleave_grace_stacks_and_l20r_spell_scaling() {
    // 1. Finger kill grants +1 stack (+20 Finger Punch dmg -> 197 on L20 Lion + Scepter + Gleipnir).
    // 2. Finger Punch melee cleave marks cleaved enemy hero with 3s grace debuff -> ally Dagon kill
    //    credits Lion +1 stack!
    // 3. L20R (+20 Finger Damage Per Kill) scales Finger SPELL damage to +40/stack (900+80=980 * 0.73 = 715)!
    let (mut s, [lion, ally, foe1, foe_pri, foe_cleave]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(20)
            .skills(&[(Ab::FINGER_OF_DEATH, 3)])
            .scepter(),
        Seat::rad(HeroId::SVEN)
            .offset(250, -160)
            .item(ItemId::DAGON_5),
        Seat::dire(HeroId::SVEN).east(-400).item(ItemId::HEART), // isolated west of Lion so Scepter splash skips foe_pri/foe_cleave
        Seat::dire(HeroId::PUDGE).east(180).item(ItemId::HEART), // 27% MR (0.73)
        Seat::dire(HeroId::AXE).east(320).item(ItemId::HEART),   // cleaved behind foe_pri!
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Kill foe1 with Finger -> stack #1!
    s.hero(foe1).hit(foe1, 1300, DamageKind::Pure);
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe1).until_cast();
    s.advance(450.ms());
    s.observe(foe1).alive.assert_false();
    // L20 Lion (117 base) + Aghanim's Blessing (0 stats) + R3 Punch (+40) + 1 stack (+20) = 177!
    s.observe(lion).attack_damage.assert_eq(177);

    // Finger Punch melee attack on foe_pri cleaves foe_cleave -> ally Dagon kills foe_cleave within 3s grace -> stack #2!
    s.hero(lion).attack(foe_pri).until_hit_on(foe_pri);
    s.hero(lion).hold();
    s.advance(100.ms());
    s.hero(foe_cleave).hit(foe_cleave, 1300, DamageKind::Pure);
    s.hero(ally)
        .use_item_on(ItemId::DAGON_5, foe_cleave)
        .until_cast();
    s.advance(200.ms());
    s.observe(foe_cleave).alive.assert_false();
    // 2 stacks (no L20R yet): 177 + 20 = 197!
    s.observe(lion).attack_damage.assert_eq(197);

    // Learn L20R (+20 Finger dmg/kill -> +40/stack on Finger SPELL): R3 Scepter 900 + 2*40 = 980 * 0.73 = 715!
    s.hero(lion)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(foe_pri).refresh_hero(true, true);
    s.advance(100.ms());
    let mf = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, foe_pri)
        .until_cast();
    s.advance(450.ms());
    s.observe_damage_since(mf, foe_pri)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "L20R 2-stack Scepter Finger spell dmg (980*0.73=715 vs 686 without L20R)",
            706..=724,
        ));
}

#[test]
fn finger_of_death_kaya_spell_amp_is_dynamic_not_snapshotted() {
    // Live Dota 7.42a (`build 7029`): backpacking Kaya (+6% spell amp) during Finger's 0.25s delay
    // drops settled damage to unamped (R3 800 * 0.73 = 584).
    let (mut s, [lion, foe, ctrl_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(18)
            .skills(&[(Ab::FINGER_OF_DEATH, 3)])
            .item(ItemId::KAYA),
        Seat::dire(HeroId::SVEN).east(400).item(ItemId::HEART), // 27% MR (0.73)
        Seat::dire(HeroId::PUDGE).east(-400).item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Positive control: Kaya (+6% spell amp in 7.42a) IS live -> Finger WITH Kaya deals 800*1.06*0.73 = 620!
    let m_ctrl = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, ctrl_foe)
        .until_cast();
    s.advance(450.ms());
    s.observe_damage_since(m_ctrl, ctrl_foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Positive control: R3 Finger w/ Kaya (+6%) = 620",
            612..=628,
        ));

    // Cast Finger on foe, backpack Kaya at +60ms inside 0.25s delay -> settles unamped (584)!
    s.hero(lion).refresh_hero(true, true);
    let m_swap = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(60.ms());
    s.observe_damage_since(m_swap, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(0);
    s.hero(lion).backpack(ItemId::KAYA, 0);
    s.advance(350.ms());
    s.observe_damage_since(m_swap, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "R3 Finger Kaya backpacked mid-delay settles unamped (584 vs 631 snap)",
            576..=592,
        ));
}

#[test]
fn finger_punch_l20r_talent_does_not_scale_punch_bonus_damage() {
    // Live Dota 7.42a (`build 7029`): L20R (+20 Finger of Death Damage Per Kill) increases Finger
    // SPELL damage to +40/stack (positive control: 940*0.73 = 686..687) while Finger Punch attack
    // damage stays +20/stack (L20 Lion + Blessing + R3 Punch + 1 stack = 177, NOT 197!).
    let (mut s, [lion, victim, spell_ctrl]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(20)
            .skills(&[(Ab::FINGER_OF_DEATH, 3)])
            .scepter(),
        Seat::dire(HeroId::SVEN).east(400).item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(-400).item(ItemId::HEART), // 27% MR (0.73)
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // Kill victim -> 1 stack, Finger Punch attack_damage = 177 in both engines!
    s.hero(victim).hit(victim, 1300, DamageKind::Pure);
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, victim)
        .until_cast();
    s.advance(450.ms());
    s.observe(victim).alive.assert_false();
    s.observe(lion).attack_damage.assert_eq(177);

    // Learn L20R: positive control proves L20R IS active on Finger SPELL (900+40=940 * 0.73 = 686),
    // while Finger Punch attack_damage remains 177 (live) vs 197 (dotaoss)!
    s.hero(lion)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.observe(lion).attack_damage.assert_eq(177);

    let ms = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, spell_ctrl)
        .until_cast();
    s.advance(450.ms());
    s.observe_damage_since(ms, spell_ctrl)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Positive control: L20R IS live on Finger spell (940*0.73=686)",
            678..=695,
        ));
}

#[test]
fn earth_spike_victim_has_no_collision_while_he_is_in_the_air() {
    // Live, `modifier_lion_impale` lifts for half a second, and units walk under its victim.
    let (mut s, [lion, sven]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(7).learn(Ab::EARTH_SPIKE, 4),
        Seat::dire(HeroId::SVEN).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(lion)
        .cast_on(Ab::EARTH_SPIKE, arena_east(600))
        .until_cast();
    s.advance(400.ms());
    // Control: he is stunned, in the air on Dota, and down again half a second later.
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
    s.advance(500.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_false();
}

#[test]
fn scepter_finger_of_death_blocked_by_linkens_still_splashes_neighbors() {
    // Scepter Finger of Death blocked by Linken's Sphere on the primary target still splashes
    // enemies within 325u of the primary target on live 7029.
    let (mut s, [lion, primary, neighbor]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(18)
            .learn(Ab::FINGER_OF_DEATH, 3)
            .scepter(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item("item_sphere")
            .item(ItemId::HEART),
        Seat::dire(HeroId::PUDGE).east(500).item(ItemId::HEART),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, primary)
        .until_cast();
    s.advance(500.ms());
    // Positive control: Linken's Sphere blocked Finger of Death on primary.
    s.observe_damage_since(m, primary)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(0);
    s.observe(primary)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's popped on primary",
            13.0.s()..=14.1.s(),
        ));
    // Probe: neighbor 100u away takes Scepter R3 Finger splash (900 * 0.73 = 657)!
    s.observe_damage_since(m, neighbor)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Scepter R3 Finger splash on neighbor (900 * 0.73 = 657)",
            645..=670,
        ));
}

#[test]
fn mana_drain_ally_rank_1_and_3_give_exact_half_percent_move_speed() {
    // Ally Mana Drain grants 50% of enemy slow (R1 15% -> +7.5%, R2 20% -> +10%, R3 25% -> +12.5%).
    // On Sven (325 base MS): R2 = 357.5, R1 = 349.375, R3 = 365.625.
    let (mut s, [lion, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(7).learn(Ab::MANA_DRAIN, 1),
        Seat::rad(HeroId::SVEN).east(250),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .passive()
    .build();

    // Probe R1: 325 * 1.075 = 349.375 (2795 / 8).
    s.hero(lion).cast_on(Ab::MANA_DRAIN, ally).until_cast();
    s.advance(200.ms());
    s.observe(ally)
        .move_speed
        .assert_ratio(2795, 8, "R1 ally Mana Drain +7.5% on Sven = 349.375");
    s.hero(lion).stop();
    s.advance(100.ms());

    // Positive control R2: 325 * 1.10 = 357.5 (715 / 2) matches in both engines.
    s.hero(lion)
        .learn(Ab::MANA_DRAIN, 1)
        .refresh_hero(true, true);
    s.hero(lion).cast_on(Ab::MANA_DRAIN, ally).until_cast();
    s.advance(200.ms());
    s.observe(ally)
        .move_speed
        .assert_ratio(715, 2, "R2 ally Mana Drain +10% on Sven = 357.5");
    s.hero(lion).stop();
    s.advance(100.ms());

    // Probe R3: 325 * 1.125 = 365.625 (2925 / 8).
    s.hero(lion)
        .learn(Ab::MANA_DRAIN, 1)
        .refresh_hero(true, true);
    s.hero(lion).cast_on(Ab::MANA_DRAIN, ally).until_cast();
    s.advance(200.ms());
    s.observe(ally)
        .move_speed
        .assert_ratio(2925, 8, "R3 ally Mana Drain +12.5% on Sven = 365.625");
}

#[test]
fn mana_drain_prevents_enemy_hero_from_going_invisible() {
    // Live Dota 7029: Mana Drain prevents enemy heroes from becoming invisible while tethered.
    let (mut s, [lion, foe_ctrl, foe_drain]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(7).learn(Ab::MANA_DRAIN, 4),
        Seat::dire(HeroId::SVEN)
            .offset(350, 220)
            .item("item_invis_sword"),
        Seat::dire(HeroId::SVEN).east(350).item("item_invis_sword"),
    ])
    .passive()
    .build();

    // Positive control: Shadow Blade turns an untethered enemy invisible in both engines.
    s.hero(foe_ctrl).use_item("item_invis_sword").until_cast();
    s.advance(400.ms());
    s.observe(foe_ctrl).invisible.assert_true();

    // Probe: start Mana Drain on foe_drain, then foe_drain activates Shadow Blade -> stays visible!
    s.hero(lion).cast_on(Ab::MANA_DRAIN, foe_drain).until_cast();
    s.advance(200.ms());
    s.observe(foe_drain)
        .has_effect(Ef::LION_MANA_DRAIN)
        .assert_true();
    s.hero(foe_drain).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.observe(foe_drain)
        .has_effect(Ef::LION_MANA_DRAIN)
        .assert_true();
    s.observe(foe_drain).invisible.assert_false();
}

#[test]
fn mana_drain_break_distance_extends_with_aether_lens() {
    // Base R4 Mana Drain break distance is 1100u; Aether Lens (+200 cast range) extends it to 1300u.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(7).learn(Ab::MANA_DRAIN, 4),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .passive()
    .build();

    // Positive control: without Aether Lens, moving foe to 1200u breaks Mana Drain.
    s.hero(lion).cast_on(Ab::MANA_DRAIN, foe).until_cast();
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::LION_MANA_DRAIN).assert_true();
    s.hero(foe).at(arena_east(1200)).hold();
    s.advance(200.ms());
    s.observe(foe)
        .has_effect(Ef::LION_MANA_DRAIN)
        .assert_false();

    // Probe: with Aether Lens (+200), moving foe to 1200u keeps Mana Drain active!
    s.hero(foe).at(arena_east(500)).hold();
    s.hero(lion)
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion).cast_on(Ab::MANA_DRAIN, foe).until_cast();
    s.advance(200.ms());
    s.hero(foe).at(arena_east(1200)).hold();
    s.advance(300.ms());
    s.observe(foe).has_effect(Ef::LION_MANA_DRAIN).assert_true();
}

#[test]
fn finger_punch_turns_lion_melee_for_battle_fury_cleave() {
    // Under Finger Punch, live Dota 7029 turns Lion into a melee attacker so Battle Fury cleaves
    // on top of Finger Punch's own 25% cleave (60% BF + 25% Finger Punch = 85% raw cleave).
    // Uses ranged Lion as `behind` target to eliminate melee innate damage-block RNG.
    let (mut s, [lion, primary, behind]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(18)
            .learn(Ab::FINGER_OF_DEATH, 3)
            .item("item_bfury")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .items([ItemId::HEART, ItemId::HEART])
            .passive(),
        Seat::dire(HeroId::LION)
            .east(280)
            .item(ItemId::HEART)
            .passive(),
    ])
    .facing_each_other()
    .build();

    // Control: normal ranged Lion with Battle Fury deals 0 cleave damage to `behind`.
    let m_ranged = s.checkpoint();
    s.hero(lion).attack(primary).until_hit_on(primary);
    s.hero(lion).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_ranged, behind)
        .total()
        .assert_eq(0);

    // Cast Finger of Death -> gains Finger Punch (melee) + Battle Fury cleave!
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, primary)
        .until_effect(lion, Ef::LION_FINGER_PUNCH);
    s.advance(400.ms());
    let m_punch = s.checkpoint();
    s.hero(lion).attack(primary).until_hit_on(primary);
    s.hero(lion).stop();
    s.advance(100.ms());
    // L18 Lion (200 avg dmg w/ BF + R3 Punch) * 85% cleave * L1 Lion armor mult (100/118 = 0.8475) = ~144!
    s.observe_damage_since(m_punch, behind)
        .total()
        .assert_in(Interval::data(
            "Finger Punch (25%) + Battle Fury (60%) melee cleave on ranged behind (~144)",
            135..=155,
        ));
}

#[test]
fn finger_punch_turns_lion_melee_for_echo_sabre() {
    // Under Finger Punch, Lion becomes a true melee attacker on live Dota 7029, enabling melee-only
    // Echo Sabre (enters 6s CD and applies its 100% move slow on hit).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(18)
            .learn(Ab::FINGER_OF_DEATH, 3)
            .item("item_echo_sabre")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(150)
            .items([ItemId::HEART, ItemId::HEART])
            .passive(),
    ])
    .facing_each_other()
    .build();

    // Control: normal ranged Lion does NOT trigger Echo Sabre (CD stays 0s).
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).stop();
    s.advance(100.ms());
    s.observe(lion)
        .item("item_echo_sabre")
        .cooldown
        .assert_eq(0.s());

    // Probe: after casting Finger of Death (Finger Punch active), Lion's melee hit triggers Echo Sabre!
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, foe)
        .until_effect(lion, Ef::LION_FINGER_PUNCH);
    s.advance(400.ms());
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).stop();
    s.advance(100.ms());
    s.observe(lion)
        .item("item_echo_sabre")
        .cooldown
        .assert_in(Interval::data(
            "Echo Sabre triggered by melee Finger Punch (~5s CD)",
            4.4.s()..=5.1.s(),
        ));
}

#[test]
fn earth_spike_landing_separates_from_hero_underneath() {
    use dotaoss_testkit::dist;

    // 1. Axe blinks directly onto a hero lifted in the air by Earth Spike -> on landing, both
    //    heroes end solid and separated (>= 48u clear, never stacked at distance 0).
    let (mut s, [lion, victim, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(7)
            .learn(Ab::EARTH_SPIKE, 4)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::AXE)
            .offset(300, 300)
            .item("item_blink")
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    let vic_spot = s.observe(victim).pos.value();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, victim).until_cast();
    s.advance(250.ms()); // victim is airborne (phased)
    s.hero(axe).use_item_on("item_blink", vic_spot).until_cast();
    s.advance(2.5.s());
    let gap_blink = dist(s.observe(victim).pos.value(), s.observe(axe).pos.value());
    assert!(
        gap_blink >= 48.0,
        "Earth Spike landing after Blink onto victim must separate solid heroes (got {gap_blink:.1})"
    );

    // 2. Axe walks directly under a lifted victim -> on landing, both end separated (>= 48u).
    s.hero(lion).refresh_hero(true, true);
    s.hero(victim).at(arena_east(300)).hold();
    s.hero(axe)
        .at(dotaoss_testkit::arena_offset(300, 90))
        .hold();
    s.advance(100.ms());
    let vic_spot2 = s.observe(victim).pos.value();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, victim).until_cast();
    s.advance(200.ms());
    s.hero(axe).move_to(vic_spot2);
    s.advance(2.5.s());
    let gap_walk = dist(s.observe(victim).pos.value(), s.observe(axe).pos.value());
    assert!(
        gap_walk >= 48.0,
        "Earth Spike landing after walking under victim must separate solid heroes (got {gap_walk:.1})"
    );
}

fn arena<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats).passive().build()
}

/// Live: an illusion lived through the drain with all of its health; "No longer instantly kills
/// enemy illusions".
#[test]
#[ignore = "pv3 RED: Mana Drain destroys illusions"]
fn mana_drain_does_not_destroy_an_illusion() {
    let drain = ab_key("lion_mana_drain");
    let (mut s, [lion, foe]) = arena([
        Seat::rad(HeroId::LION).level(20).learn(drain, 4),
        Seat::dire(HeroId::AXE)
            .east(2000)
            .level(25)
            .item("item_heart"),
    ]);
    let illusion = s.spawn_manta_illusions(foe)[0];
    s.unit(illusion).at(arena_east(300)).hold();
    s.hero(lion).cast_on(drain, illusion).until_cast();
    s.advance(500.ms());
    s.observe(illusion).alive.assert_true();
}

#[test]
#[ignore = "pv3 RED: a Lotus Orb cuts the Mana Drain of a Shard Lion off"]
fn mana_drain_of_a_shard_lion_goes_on_through_its_lotus_orb_reflection() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(18)
            .learn(Ab::MANA_DRAIN, 4)
            .shard(),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(20)
            .item("item_lotus_orb"),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.hero(lion).cast_on(Ab::MANA_DRAIN, foe).until_cast();
    s.advance(1.s());
    s.observe(foe).has_effect(Ef::LION_MANA_DRAIN).assert_true();
    s.observe(lion).debuff_immune.assert_true();
}

fn summon_bear(s: &mut TestServer, druid: SeatHandle, at: i32) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(at)).hold();
    bear
}

/// "Finger of Death only gains damage if the enemy hero dies within 3 seconds": whoever he is.
#[test]
#[ignore = "pv3 RED: status resistance shortens the three seconds in which Finger of Death is owed a kill"]
fn finger_of_death_grace_is_not_shortened_by_status_resistance() {
    let (mut s, [lion, axe]) = arena_passive([
        rad(HeroId::LION, 18, &[(Ab::FINGER_OF_DEATH, 3)]),
        Seat::dire(HeroId::AXE).east(300).level(18).items([
            "item_heart",
            "item_heart",
            "item_sange_and_yasha",
        ]),
    ]);
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, axe)
        .until_effect(axe, Ef::LION_FINGER_OF_DEATH_DELAY);
    s.advance(2700.ms());
    s.observe(axe)
        .has_effect(Ef::LION_FINGER_OF_DEATH_DELAY)
        .assert_true();
    // Control: it does run out.
    s.advance(600.ms());
    s.observe(axe)
        .has_effect(Ef::LION_FINGER_OF_DEATH_DELAY)
        .assert_false();
}

/// "Most spells interact with the Spirit Bear in the same way as they do with heroes": its death by
/// Finger of Death is worth the 20 a hero's is.
#[test]
#[ignore = "pv3 RED: Finger of Death gains nothing from a Spirit Bear it kills"]
fn finger_of_death_gains_from_a_spirit_bear() {
    let (mut s, [lion, druid, pudge]) = arena_passive([
        rad(HeroId::LION, 18, &[(Ab::FINGER_OF_DEATH, 3)]),
        Seat::dire(HeroId::LONE_DRUID).east(900).level(18),
        Seat::dire(HeroId::PUDGE)
            .east(500)
            .level(25)
            .items(["item_heart"; 4]),
    ]);
    let bear = summon_bear(&mut s, druid, 300);
    // Control: 800 before any kill.
    let first = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, pudge)
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(first, pudge).assert_eq(541);

    s.hero(lion).refresh_hero(true, true);
    s.set_hp(bear, 20);
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, bear)
        .until_death_of(bear);
    s.advance(500.ms());
    s.hero(lion).refresh_hero(true, true);
    let second = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, pudge)
        .until_cast();
    s.advance(600.ms());
    s.observe_damage_since(second, pudge)
        .assert_in(Interval::data("541 * 820 / 800 = 554.5", 554..=555));
}
