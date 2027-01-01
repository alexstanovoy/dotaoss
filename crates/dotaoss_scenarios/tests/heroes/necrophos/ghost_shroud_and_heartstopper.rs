//! Ghost Shroud (W) and Heartstopper Aura (E, incl. Scepter + L20L + L20R) tests for Necrophos.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
};

use super::fx;

#[test]
fn necrophos_ghost_shroud_rank_sweep_ethereal_mr_cut_heal_amp_slow_dispel_bkb_and_talents() {
    // Ghost Shroud (W): mana 75, CD 28/24/20/16s (-2.5s L10R `TalentSlot::of::<1>()` = 13.5s),
    // duration 3.0/3.5/4.0/4.5s, ethereal (blocks attacks), -20% MR (`1 - MR` * 1.20),
    // self heal amp +45/55/65/75%, slow aura 700u (+50 L20R `TalentSlot::of::<5>()` = 750u) by
    // 16/19/22/25% (+15% L15R `TalentSlot::of::<3>()` = 40%), Basic-dispellable (Eul's), BKB ignores slow!
    // Ogre Magi + Eul's Scepter (+20 MS) has base MS = 315:
    //   R1 -16%: 264.6 | R2 -19%: 255.15 | R3 -22%: 245.7 | R4 -25%: 236.25.
    let (mut s, [necro, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(20)
            .skills(&[(Ab::DEATH_PULSE, 4), (Ab::GHOST_SHROUD, 1)]),
        Seat::dire(HeroId::OGRE_MAGI)
            .level(7)
            .east(350)
            .skills(&[(Ab::FIREBLAST, 4)])
            .item(ItemId::CYCLONE)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN).level(1).east(730),
    ])
    .passive()
    .build();

    // Control: L20 Necro INT = 23 + 19*2.7 = 74.3 -> MR = 25 + 74.3*0.125 = 34.2875% (0.657125x).
    // Ogre Fireblast R4 = 250 Magical:
    //   Normal: 250 * 0.657125 = 164.3 dmg!
    //   Under Ghost Shroud (-20% MR -> 1.20x Magic dmg taken): 250 * 0.657125 * 1.20 = 197.1 dmg!
    let m_norm = s.checkpoint();
    s.hero(foe).cast_on(Ab::FIREBLAST, necro).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_norm, necro)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "Control: Ogre Fireblast R4 without Ghost Shroud = 164",
            162..=167,
        ));
    s.advance(1.6.s());

    // Rank sweep R1..R4: mana 75, CD 28/24/20/16s, slow on Ogre (315 MS -> 264.6/255.15/245.7/236.25)!
    for (rank, cd_ms, exp_ms_cents) in [
        (1u8, 28_000u64, 26_460),
        (2, 24_000, 25_515),
        (3, 20_000, 24_570),
        (4, 16_000, 23_625),
    ] {
        if rank > 1 {
            s.hero(necro).learn(Ab::GHOST_SHROUD, 1);
        }
        s.hero(necro).refresh_hero(true, true);
        s.set_mana(necro, 300);
        s.hero(necro).cast(Ab::GHOST_SHROUD).until_cast();
        s.observe(necro).mana.assert_in(Interval::data(
            "Ghost Shroud mana = 75 (300 -> 225)",
            223..=229,
        ));
        s.observe(necro)
            .ability(Ab::GHOST_SHROUD)
            .cooldown
            .assert_in(Interval::data(
                "Ghost Shroud CD 28/24/20/16s",
                (cd_ms - 250).ms()..=(cd_ms + 50).ms(),
            ));
        s.advance(200.ms());
        s.observe(necro).ethereal.assert_true();
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Ghost Shroud slow -16/-19/-22/-25% on Ogre (315 MS)",
            Fixed::from_ratio(exp_ms_cents - 100, 100)..=Fixed::from_ratio(exp_ms_cents + 100, 100),
        ));
        if rank == 1 {
            // R1 duration 3.0s: active at +2.6s, expired + 0.5s aura linger cleared by +4.0s!
            s.advance(2.4.s());
            s.observe(necro).ethereal.assert_true();
            s.advance(1.4.s());
            s.observe(necro).ethereal.assert_false();
            s.observe(foe).move_speed.assert_eq(fx(315));
        } else if rank == 4 {
            // 1. Base 700u slow misses edge_foe at 730u (L1 Sven MS = 325)!
            s.observe(edge_foe).move_speed.assert_eq(fx(325));
            // 2. -20% MR cut -> Ogre Fireblast R4 deals 197 dmg!
            s.hero(foe).refresh_hero(true, true);
            let m_eth = s.checkpoint();
            s.hero(foe).cast_on(Ab::FIREBLAST, necro).until_cast();
            s.advance(100.ms());
            s.observe_damage_since(m_eth, necro)
                .by_ability(Ab::FIREBLAST)
                .assert_in(Interval::data(
                    "Ghost Shroud -20% MR -> Fireblast R4 = 197",
                    194..=200,
                ));
            s.advance(1.6.s());
            // 3. +75% self heal amp: Death Pulse R4 (130) heals 130 * 1.75 = 227.5!
            s.set_hp(necro, 500);
            s.hero(necro).cast(Ab::DEATH_PULSE).until_cast();
            s.advance(100.ms());
            s.observe(necro).hp.assert_in(Interval::data(
                "R4 Ghost Shroud +75% amplifies Death Pulse R4 self heal (130 -> 227.5)",
                725..=736,
            ));
            // 4. Basic dispel (Eul's Cyclone) removes Ghost Shroud immediately!
            s.hero(foe).use_item_on(ItemId::CYCLONE, necro).until_cast();
            s.observe(necro)
                .has_effect(Ef::NECROPHOS_GHOST_SHROUD)
                .assert_false();
            s.advance(2.7.s());
        } else {
            s.advance(5.0.s());
        }
    }

    // L10R (`TalentSlot::of::<1>()` -2.5s CD -> 13.5s), L15R (`TalentSlot::of::<3>()` +15% slow -> 40%: Sven 325 -> 195),
    // L20R (`TalentSlot::of::<5>()` +50 AoE -> 750u slows edge_foe at 730u!), AND BKB foe ignores slow (Ogre stays 315)!
    s.hero(necro)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(necro).cast(Ab::GHOST_SHROUD).until_cast();
    s.observe(necro)
        .ability(Ab::GHOST_SHROUD)
        .cooldown
        .assert_in(Interval::data(
            "R4 + L10R -2.5s CD = 13.5s",
            13250.ms()..=13550.ms(),
        ));
    s.advance(200.ms());
    s.observe(foe).move_speed.assert_eq(fx(315));
    s.observe(edge_foe).move_speed.assert_in(Interval::data(
        "L20R (750u) + L15R (-40%) slows edge_foe Sven at 730u (325 -> 195)",
        fx(193)..=fx(197),
    ));
}

#[test]
fn necrophos_ghost_shroud_slow_aura_lingers_half_second_after_expiry() {
    // Measured on live Dota 7029, 5 runs of 5:
    //   - Control 1: during Ghost Shroud (+0.2s), L1 Sven (325 MS) is slowed -16% -> 273 MS.
    //   - Target property (+3.3s, 0.3s after R1 3.0s expiry): Ghost Shroud is gone, yet live Dota 7029
    //     retains the slow during its 0.5s aura linger (273 MS)!
    //   - Control 2 (+3.9s, after 0.5s linger): Sven returns to 325 MS.
    let (mut s, [necro, foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(6)
            .skills(&[(Ab::GHOST_SHROUD, 1)]),
        Seat::dire(HeroId::SVEN).level(1).east(350),
    ])
    .passive()
    .build();

    s.hero(necro).cast(Ab::GHOST_SHROUD).until_cast();
    s.advance(200.ms());
    // Control 1: slowed during Ghost Shroud.
    s.observe(necro).ethereal.assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "R1 Ghost Shroud slow: 325 * 0.84 = 273",
        fx(271)..=fx(275),
    ));

    // 3.3s total (0.3s after 3.0s Ghost Shroud ends): ethereal is false, slow aura STILL lingers!
    s.advance(3.1.s());
    s.observe(necro).ethereal.assert_false();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Ghost Shroud aura lingers 0.5s after expiry (still 273 MS at +0.3s)",
        fx(271)..=fx(275),
    ));

    // Control 2: +0.6s more (3.9s total) -> linger expired, Sven back to 325 MS!
    s.advance(600.ms());
    s.observe(foe).move_speed.assert_eq(fx(325));
}

#[test]
fn necrophos_heartstopper_r4_bkb_break_l20r_and_scepter_ghost_shroud() {
    // Heartstopper Aura (E): passive, breakable, 700u (+50 L20R `TalentSlot::of::<5>()` = 750u),
    // 0.8/1.3/1.8/2.3% max HP/s Magical HP-removal (pierces BKB, reduced by MR & BKB MR, does NOT cancel Blink!).
    // Scepter: adds 45% of Necrophos's HP regen as bonus Heartstopper DPS (amplified by Heart + Ghost Shroud!).
    // Note: Heartstopper uses HPLOSS (`entity_hurt` reports 0 in VScript), so assert observed `hp` directly!
    let (mut s, [necro, foe, edge_foe, nyx]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(20)
            .skills(&[(Ab::HEARTSTOPPER_AURA, 4), (Ab::GHOST_SHROUD, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::BLINK_DAGGER)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN).level(1).east(730),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .level(6)
            .offset(0, 140)
            .skills(&[(Ab::VENDETTA, 1)]),
    ])
    .passive()
    .build();

    // L1 Sven + 3 Vitality Boosters + BKB = 1630 max_hp, HP regen ~3.65/s (+11 HP over 3s).
    // R4 (2.3%/s): 37.5 raw DPS * 0.73 = 27.4 DPS -> ~82 dmg over 3s -> net -71 HP (1630 -> ~1559; dotaoss ~1551)!
    s.set_hp(foe, 1630);
    s.advance(3.0.s());
    s.observe(foe).hp.assert_in(Interval::data(
        "R4 Heartstopper decays 1630 HP Sven over 3s (~1545..1568)",
        1542..=1572,
    ));
    // HP-removal does NOT put Blink Dagger on cooldown!
    s.observe(foe)
        .item(ItemId::BLINK_DAGGER)
        .cooldown
        .assert_eq(0.ms());
    // Outside 700u base radius: edge_foe at 730u stays at full 680 HP!
    s.observe(edge_foe).hp.assert_eq(680);

    // BKB: Heartstopper pierces BKB AND BKB +60% MR reduces decay (~-34 HP over 3s: 1500 -> ~1466)!
    s.set_hp(foe, 1500);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(3.0.s());
    s.observe(foe).hp.assert_in(Interval::data(
        "R4 Heartstopper pierces BKB with reduced decay over 3s (1500 -> ~1465)",
        1455..=1482,
    ));

    // Break (Nyx Vendetta, 4s): stops Heartstopper Aura decay -> Sven regenerates HP (+9 HP over 2.5s)!
    s.advance(6.2.s());
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(nyx).attack(necro).until_hit_on(necro);
    s.hero(nyx).stop();
    s.advance(600.ms());
    s.set_hp(foe, 1200);
    s.advance(2.5.s());
    s.observe(foe).hp.assert_in(Interval::data(
        "Broken Heartstopper deals 0 decay -> Sven regens (+9 HP over 2.5s: 1200 -> ~1209)",
        1205..=1215,
    ));
    s.advance(1.5.s());

    // L20R (`TalentSlot::of::<5>()` +50 AoE -> 750u hits edge_foe at 730u!) + Scepter (+45% Necro HP regen as DPS)
    // + 2x Heart + Ghost Shroud (+75% HP regen) massively increases Heartstopper decay on BOTH foe & edge_foe!
    s.hero(necro)
        .talent(TalentSlot::of::<5>())
        .scepter()
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .refresh_hero(true, true);
    s.hero(necro).cast(Ab::GHOST_SHROUD).until_cast();
    s.advance(200.ms());
    s.set_hp(foe, 1500);
    s.set_hp(edge_foe, 680);
    s.advance(3.0.s());
    s.observe(edge_foe).hp.assert_in(Interval::data(
        "L20R (750u) + Scepter decays edge_foe at 730u over 3s (680 -> ~500..570)",
        480..=580,
    ));
    s.observe(foe).hp.assert_in(Interval::data(
        "R4 + Scepter + 2x Heart + Ghost Shroud decays foe by ~200+ HP over 3s (1500 -> ~1230..1330)",
        1200..=1340,
    ));
    let _ = ARENA_WEST;
}

#[test]
fn necrophos_heartstopper_r1_exact_decay_without_double_rounding() {
    // Probes R1 Heartstopper (0.8%/s) exact decay on 1630 max-HP Sven over 3.0s:
    //   - Exact formula: 1630 * 0.008 * 0.73 * 3.0s = 28.6 dmg minus 11.0 regen = -17.6 net HP (1630 -> ~1612).
    //   - Control: outside 700u (edge_foe at 730u) takes 0 decay (stays 680 HP).
    //   - Live Dota 7029: foe.hp = 1612.
    //   - dotaoss: double-rounds each 0.2s tick (2.608 -> 3 raw -> *0.73 = 2.19 -> 3 post-MR = 45 dmg -> hp = 1596)!
    let (mut s, [necro, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(6)
            .skills(&[(Ab::HEARTSTOPPER_AURA, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN).level(1).east(730),
    ])
    .passive()
    .build();

    s.set_hp(foe, 1630);
    s.advance(3.0.s());
    // Control: outside 700u takes 0 decay.
    s.observe(edge_foe).hp.assert_eq(680);
    // Target property: exact R1 Heartstopper decay (1630 -> ~1612, not 1596!).
    s.observe(foe).hp.assert_in(Interval::data(
        "R1 Heartstopper exact 3s decay on 1630 HP Sven (28.6 dmg - 11 regen -> ~1612)",
        1606..=1618,
    ));
    let _ = necro;
}

#[test]
fn necrophos_heartstopper_l20l_reduces_enemy_hp_regen_by_20pct() {
    // L20L (`TalentSlot::of::<4>()` `special_bonus_unique_necrophos_5`): "+20% Heartstopper Regen Reduction".
    // Verify it reduces enemy Heart HP regen by 20% over 3.0s!
    // L7 Omni + 2x Heart: max_hp = ~2650, base + 2x Heart regen = ~48 HP/s -> ~144 HP over 3s outside aura.
    // Inside R4 Heartstopper (no L20L): ~144 regen - ~133 decay = +11 net HP.
    // Inside R4 Heartstopper + L20L (-20% regen -> -29 HP over 3s!): net ~-18 HP!
    let (mut s, [necro, omni]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(20)
            .skills(&[(Ab::HEARTSTOPPER_AURA, 4)]),
        Seat::dire(HeroId::OMNIKNIGHT)
            .level(7)
            .east(300)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control without L20L: over 3.0s, 2x Heart regen outpaces R4 Heartstopper decay (1500 -> ~1605..1614)!
    s.set_hp(omni, 1500);
    s.advance(3.0.s());
    s.observe(omni).hp.assert_in(Interval::data(
        "Without L20L: 2x Heart regen outpaces R4 Heartstopper over 3s (1500 -> ~1605..1614)",
        1595..=1625,
    ));

    // With L20L (`TalentSlot::of::<4>()` -20% regen reduction): loses ~48 HP of regen over 3.0s (1500 -> ~1558..1566)!
    s.hero(necro).talent(TalentSlot::of::<4>());
    s.advance(400.ms());
    s.set_hp(omni, 1500);
    s.advance(3.0.s());
    s.observe(omni).hp.assert_in(Interval::data(
        "With L20L (-20% regen): Omni ends ~48 HP lower over 3s (1500 -> ~1558..1566)",
        1545..=1575,
    ));
}

#[test]
fn necrophos_heartstopper_l20l_does_not_reduce_burst_healing() {
    // Measured on live Dota 7029, 2 runs of 2:
    //   - Control: outside Heartstopper (900u), R4 Purification heals Omniknight by +300 (400 -> 700).
    //   - Target property: inside R4 Heartstopper + L20L (300u), live Dota 7029 STILL heals the full +300
    //     (400 -> 695 minus Heartstopper decay)!
    let (mut s, [necro, omni]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(20)
            .skills(&[(Ab::HEARTSTOPPER_AURA, 4)]),
        Seat::dire(HeroId::OMNIKNIGHT)
            .level(7)
            .east(900)
            .skills(&[(Ab::PURIFICATION, 4)])
            .item(ItemId::VITALITY_BOOSTER),
    ])
    .passive()
    .build();

    // Control outside aura (900u > 700u): R4 Purification heals +300 (400 -> 700).
    s.set_hp(omni, 400);
    s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
    s.observe(omni).hp.assert_in(Interval::data(
        "Control: R4 Purification +300 outside the aura",
        700..=701,
    ));

    // Inside aura (300u) with L20L (`TalentSlot::of::<4>()`): burst heal is NOT reduced (400 -> ~695, not 636)!
    // The same talent does cut regen on live Dota: `necrophos_heartstopper_l20l_reduces_enemy_hp_regen_by_20pct`.
    s.hero(necro).talent(TalentSlot::of::<4>());
    s.hero(omni)
        .at(arena_east(300))
        .hold()
        .refresh_hero(true, true);
    s.advance(600.ms());
    s.set_hp(omni, 400);
    s.hero(omni).cast_on(Ab::PURIFICATION, omni).until_cast();
    s.observe(omni).hp.assert_in(Interval::data(
        "Full +300 burst heal minus Heartstopper decay: 696 on live Dota 7029 (695 with set_hp frac reset)",
        695..=696,
    ));
}

#[test]
fn heartstopper_aura_lingers_half_second_after_leaving_range() {
    // Live Dota 7029: `modifier_necrolyte_heartstopper_aura_effect` has 0.50 s aura linger
    // (still present at +200 ms after leaving 700 u, gone by +700 ms).
    let (mut s, [_necro, foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(7)
            .skills(&[(Ab::HEARTSTOPPER_AURA, 4)]),
        Seat::dire(HeroId::SVEN).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    // Control 1: active inside 700 u.
    s.observe(foe)
        .has_effect(Ef::NECROPHOS_HEARTSTOPPER_AURA)
        .assert_true();

    // Relocate outside 700 u (1500 u): still present at +200 ms during 0.5 s aura linger!
    s.hero(foe).at(arena_east(1500)).hold();
    s.advance(200.ms());
    s.observe(foe)
        .has_effect(Ef::NECROPHOS_HEARTSTOPPER_AURA)
        .assert_true();

    // Control 2: expired by +700 ms total.
    s.advance(500.ms());
    s.observe(foe)
        .has_effect(Ef::NECROPHOS_HEARTSTOPPER_AURA)
        .assert_false();
}

#[test]
fn ghost_shroud_amplifies_arcane_boots_mana_restoration() {
    // Live Dota 7029: R4 Ghost Shroud (+75% restoration amp) amplifies Arcane Boots
    // (+150 -> +262.5 mana: 125 -> 387.5).
    let (mut s, [necro, _]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(10)
            .skills(&[(Ab::GHOST_SHROUD, 4)])
            .item("item_arcane_boots"),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .passive()
    .build();

    // Control: Arcane Boots without Ghost Shroud restores +150 mana (200 -> ~350).
    s.set_mana(necro, 200);
    s.hero(necro).use_item("item_arcane_boots").until_cast();
    s.advance(100.ms());
    s.observe(necro).mana.assert_in(Interval::data(
        "Control: bare Arcane Boots +150 mana from 200",
        349..=352,
    ));

    // Under R4 Ghost Shroud (+75%): Arcane Boots restores 150 * 1.75 = 262.5 mana!
    s.hero(necro).refresh_hero(true, true);
    s.set_mana(necro, 200);
    s.hero(necro).cast(Ab::GHOST_SHROUD).until_cast();
    s.advance(100.ms());
    // 200 - 75 Ghost Shroud cost = 125; + 262.5 = 387.5!
    s.hero(necro).use_item("item_arcane_boots").until_cast();
    s.advance(100.ms());
    s.observe(necro).mana.assert_in(Interval::data(
        "Ghost Shroud R4 (+75%) amplifies Arcane Boots (125 + 262.5 = 387.5)",
        386..=390,
    ));
}

#[test]
fn ghost_shroud_persists_when_necrophos_activates_black_king_bar() {
    // Live Dota 7029: activating Black King Bar while in Ghost Shroud does NOT dispel Ghost Shroud.
    let (mut s, [necro, _]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(10)
            .skills(&[(Ab::GHOST_SHROUD, 4)])
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN).east(900),
    ])
    .passive()
    .build();

    s.hero(necro).cast(Ab::GHOST_SHROUD).until_cast();
    s.advance(100.ms());
    s.observe(necro)
        .has_effect(Ef::NECROPHOS_GHOST_SHROUD)
        .assert_true();

    s.hero(necro).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.observe(necro).debuff_immune.assert_true();
    s.observe(necro)
        .has_effect(Ef::NECROPHOS_GHOST_SHROUD)
        .assert_true();
}

#[test]
fn heartstopper_aura_r4_decay_over_6s_matches_live() {
    // Live Dota 7029: R4 Heartstopper (2.3%/s) on 1630 max-HP Sven (27% MR -> 0.73x, ~4.0 HP/s
    // regen) ticks every 0.2 s for ceil(1630 * 0.023 * 0.2 * 0.73) = 6 HP/tick (180 dmg over 6.0 s,
    // net -156 HP: 1630 -> ~1474).
    // In dotaoss, `heartstopper_tick_damage` pre-rounds 7.498 -> 7 and skips per-tick integer
    // rounding on HP removal (30 * 5.11 = 153.3 dmg -> ~1501 HP, 27 HP short!).
    let (mut s, [necro, foe, edge_foe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(20)
            .skills(&[(Ab::HEARTSTOPPER_AURA, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .item(ItemId::VITALITY_BOOSTER)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::SVEN).level(1).east(730),
    ])
    .passive()
    .build();

    s.set_hp(foe, 1630);
    s.advance(6.0.s());
    // Control: outside 700 u radius, edge_foe takes 0 decay.
    s.observe(edge_foe).hp.assert_eq(680);
    // Target property: 6.0 s of R4 Heartstopper on 1630 HP Sven leaves ~1474 HP (dotaoss ~1501).
    s.observe(foe).hp.assert_in(Interval::data(
        "R4 Heartstopper 6.0 s decay on 1630 HP Sven (1630 - 180 + 24 -> ~1474)",
        1468..=1482,
    ));
    let _ = necro;
}

fn rad(hero: HeroId) -> Seat {
    Seat::rad(hero).held().no_auto_attack()
}

fn dire(hero: HeroId) -> Seat {
    Seat::dire(hero).held().no_auto_attack()
}

/// The two images of a fresh Manta Style.
fn manta_images(s: &mut TestServer, owner: SeatHandle) -> [UnitHandle; 2] {
    s.hero(owner).use_item(ItemId::MANTA).until_cast();
    s.advance(0.25.s());
    [s.illusion(owner, 0), s.illusion(owner, 1)]
}

/// Live: the images go from 1380 health to 1328, a hero of 1480 beside them to 1422: the same 2.3%
/// a second for both, without the threefold damage an image takes.
#[test]
#[ignore = "pv3 RED: Heartstopper Aura takes an image's health at the image's damage rate"]
fn heartstopper_aura_wears_an_image_down_no_faster_than_a_hero() {
    let (mut s, [necrophos, axe]) = TestServer::arena([
        rad(HeroId::NECROPHOS)
            .level(18)
            .learn(Ab::HEARTSTOPPER_AURA, 4),
        dire(HeroId::AXE).level(10).east(300).item(ItemId::MANTA),
    ])
    .build();
    let [image, _] = manta_images(&mut s, axe);
    s.unit(image).at(arena_east(450)).hold();
    s.hero(necrophos).stop();
    s.advance(3.s());
    s.observe(image)
        .has_effect(Ef::NECROPHOS_HEARTSTOPPER_AURA)
        .assert_true();
    s.observe(image).hp.assert_in(Interval::data(
        "1380 less three seconds of 31.7, and some regeneration",
        1300..=1345,
    ));
}
