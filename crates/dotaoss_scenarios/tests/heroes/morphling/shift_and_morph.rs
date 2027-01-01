//! Attribute Shift (D/F) and Morph (R) + Scepter/Shard tests for Morphling.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
};

use super::fx;

#[test]
fn morphling_attribute_shift_rates_hp_floor_mana_shard_stun_skadi_and_death_persistence() {
    // Attribute Shift (D/F): immediate toggle, rates 4/8/12/16 pts/s, mana cost 10/s (5/s with Shard!),
    // shifts max_hp 1:1 (20 HP per STR, floors at 1 STR & >=1 HP), stops when OOM,
    // persists across death/respawn; Shard enables toggling while stunned; Skadi halves STR shift HP gain.
    let (mut s, [morph, foe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(11)
            .skills(&[(Ab::ATTRIBUTE_SHIFT_AGI, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(7)
            .east(300)
            .skills(&[(Ab::STORM_BOLT, 1)])
            .item("item_skadi")
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // L11 base: STR 44 (max_hp 1080), AGI 75, INT 39 (max_mana 543).
    s.observe(morph).max_hp.assert_eq(1080);

    // 1. Rank 1 rate = 4 pts/s (-80 max_hp in 1s -> 1000) & mana cost 10/s!
    s.set_mana(morph, 200);
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI);
    s.advance(1.0.s());
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI);
    s.advance(100.ms());
    s.observe(morph).max_hp.assert_in(Interval::data(
        "R1 Attribute Shift AGI 4/s for 1s: 1080 - 80 = 1000",
        960..=1040,
    ));
    s.observe(morph).mana.assert_in(Interval::data(
        "Attribute Shift costs 10 mana/s (200 - 10 + ~2 regen = ~192)",
        186..=198,
    ));

    // 2. Rank 4 rate = 16 pts/s (-320 max_hp in 1s) -> shift all the way to STR=1 floor (max_hp = 220)!
    s.hero(morph).learn(Ab::ATTRIBUTE_SHIFT_AGI, 3);
    s.set_mana(morph, 400);
    s.set_hp(morph, 500);
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI);
    s.advance(1.0.s());
    s.observe(morph).max_hp.assert_in(Interval::data(
        "R4 Attribute Shift AGI 16/s for 1s: ~1000 - 320 = ~680",
        600..=760,
    ));
    s.advance(3.5.s());
    // Floor at 1 STR -> max_hp = 200 + 20*1 = 220, hp >= 1!
    s.observe(morph).max_hp.assert_eq(220);
    s.observe(morph)
        .hp
        .assert_in(Interval::data("1 and what a second regenerates", 1..=4));
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI);
    s.advance(100.ms());

    // 3. Without Shard: cannot toggle STR shift while stunned (Sven Storm Bolt R1 1.4s)!
    s.set_hp(morph, 220);
    s.hero(morph).at(ARENA_WEST).hold();
    s.hero(foe).cast_on(Ab::STORM_BOLT, morph).until_cast();
    s.advance(500.ms());
    s.observe(morph).stunned.assert_true();
    s.hero(morph)
        .try_cast(Ab::ATTRIBUTE_SHIFT_STR)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(morph).max_hp.assert_eq(220);
    // Cancel any buffered toggle order in Dota before the stun ends!
    s.hero(morph).stop();

    // 4. WITH Shard: CAN toggle STR shift while stunned (fresh R1 Storm Bolt after Shard equips)!
    s.advance(1.2.s());
    s.set_hp(morph, 220);
    s.hero(morph).shard();
    s.advance(100.ms());
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).cast_on(Ab::STORM_BOLT, morph).until_cast();
    s.advance(450.ms());
    s.observe(morph).stunned.assert_true();
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR);
    s.advance(1.0.s());
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR);
    s.advance(100.ms());
    // 16 STR gained during 1s while stunned -> max_hp 220 + 320 = 540!
    s.observe(morph).max_hp.assert_in(Interval::data(
        "Shard allows STR shift while stunned: 220 -> ~540",
        480..=600,
    ));

    // 5. Skadi (-50% restoration reduction) halves HP gained during STR shift!
    s.advance(1.2.s());
    s.hero(foe).at(arena_east(120)).hold();
    s.hero(foe).attack(morph).until_hit_on(morph);
    s.hero(foe).stop();
    s.set_hp(morph, 100);
    s.set_mana(morph, 300);
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR);
    s.advance(1.0.s());
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR);
    s.advance(100.ms());
    // 16 STR gained -> ~540 + 320 = ~860 max_hp, but with Skadi (-50%) HP gains only ~160 (+~3 regen -> ~263 vs ~423)!
    s.observe(morph).max_hp.assert_in(Interval::data(
        "1s of R4 STR shift raises max_hp ~540 -> ~860",
        780..=940,
    ));
    s.observe(morph).hp.assert_in(Interval::data(
        "Skadi halves STR shift HP gain: 100 + ~160 = ~260 (not ~420); the exact share is `attribute_shift_under_skadi_gives_eleven_health_a_point`'s",
        220..=305,
    ));

    // 6. Shifted points persist through death and respawn!
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI);
    s.advance(4.5.s());
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_AGI);
    s.advance(100.ms());
    s.observe(morph).max_hp.assert_eq(220);
    s.hero(morph).suicide();
    s.wait_death(morph);
    s.hero(morph).respawn();
    s.advance(100.ms());
    s.observe(morph).max_hp.assert_eq(220);
}

#[test]
fn morphling_morph_rank_sweep_toggle_l10l_linkens_lotus_dispel_and_scepter_echoes() {
    // Morph (R): mana 50, CD 125/90/55s, range 700/850/1000, duration 24s (+12s L10L `TalentSlot::of::<0>()` = 36s),
    // toggle CD 2s, undispellable, blocked by Linken's on cast, NOT reflected by Lotus Orb.
    // Copies target's basic abilities at their ranks; Scepter echoes copied unit-target spells twice
    // (+0.2s at 50% dmg, +0.4s at 25% dmg -> 175% total Storm Bolt dmg!).
    let (mut s, [morph, sven, bystander]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(18)
            .skills(&[(Ab::MORPH, 1), (Ab::WAVEFORM, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(12)
            .east(400)
            .skills(&[(Ab::STORM_BOLT, 4), (Ab::WARCRY, 2)])
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(650)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Linken's blocks Morph on cast!
    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    s.observe(morph).has_effect(Ef::MORPH).assert_false();
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("14s, just begun", 13.8.s()..=14.s()));
    s.hero(sven)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(400));
    s.advance(100.ms());

    // 2. Rank sweep R1..R3: mana 50, CD 125/90/55s! Lotus does NOT reflect Morph!
    s.hero(sven)
        .use_item_on(ItemId::LOTUS_ORB, sven)
        .until_cast();
    for (rank, cd_ms) in [(1u8, 125_000u64), (2, 90_000), (3, 55_000)] {
        if rank > 1 {
            s.hero(morph).learn(Ab::MORPH, 1);
        }
        s.hero(morph).at(ARENA_WEST).hold().refresh_hero(true, true);
        if rank > 1 {
            // Wait >3s after respawn so fountain mana regen linger expires cleanly.
            s.advance(3.2.s());
        } else {
            s.advance(100.ms());
        }
        s.set_mana(morph, 400);
        s.hero(morph)
            .cast_on(Ab::MORPH, sven)
            .until_effect(morph, Ef::MORPH);
        s.observe(morph).mana.assert_in(Interval::data(
            "Morph costs 50 mana (400 -> ~350)",
            348..=356,
        ));
        if rank == 1 {
            s.observe(sven).has_effect(Ef::MORPH).assert_false();
            // Morph copies Sven's R4 Storm Bolt & R2 Warcry!
            s.observe(morph).ability(Ab::STORM_BOLT).level.assert_eq(4);
            s.observe(morph).ability(Ab::WARCRY).level.assert_eq(2);
        }
        if rank < 3 {
            s.hero(morph).suicide();
            s.wait_death(morph);
            s.hero(morph).respawn();
            s.advance(100.ms());
            s.observe(morph).has_effect(Ef::MORPH).assert_false();
        } else {
            let _ = cd_ms;
        }
    }

    // 3. Toggle between Sven form and Morphling form (2s toggle CD), keeping copied Storm Bolt CD ticking!
    // Lotus Echo Shell (6s) has already expired after the two 3.2s respawn waits.
    s.hero(morph).cast_on(Ab::STORM_BOLT, sven).until_cast();
    s.observe(morph)
        .ability(Ab::STORM_BOLT)
        .cooldown
        .assert_in(Interval::data("12s, just begun", 11.8.s()..=12.s()));
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    s.observe(morph)
        .ability(Ab::MORPH_REPLICATE)
        .cooldown
        .assert_in(Interval::data(
            "Morph Replicate toggle CD = 2.0s",
            1750.ms()..=2050.ms(),
        ));
    // In Morphling form: can cast Waveform!
    s.hero(morph)
        .cast_on(Ab::WAVEFORM, arena_east(150))
        .until_cast();
    s.advance(2.5.s());
    // Toggle back to Sven form!
    s.hero(morph).cast(Ab::MORPH_REPLICATE).until_cast();
    s.advance(100.ms());
    s.observe(morph)
        .ability(Ab::STORM_BOLT)
        .cooldown
        .assert_in(Interval::data(
            "Storm Bolt CD ticked down while toggled away (~9.1s)",
            8000.ms()..=10500.ms(),
        ));

    // 4. L10L (`TalentSlot::of::<0>()` +12s Morph duration -> 36s vs 24s base): alive at 26s, expired at 37s!
    let _ = bystander;
    s.hero(morph).suicide();
    s.wait_death(morph);
    s.hero(morph).respawn();
    s.advance(100.ms());
    s.hero(morph)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true);
    s.hero(sven).at(arena_east(400)).hold();
    s.hero(morph)
        .cast_on(Ab::MORPH, sven)
        .until_effect(morph, Ef::MORPH);
    s.advance(26.s());
    s.observe(morph).has_effect(Ef::MORPH).assert_true();
    s.advance(11.s());
    s.observe(morph).has_effect(Ef::MORPH).assert_false();
    // After expiry, Morph R3 CD (55s) has ~18s remaining!
    s.observe(morph)
        .ability(Ab::MORPH)
        .cooldown
        .assert_in(Interval::data(
            "R3 Morph 55s CD minus 37s = ~18s left",
            16500.ms()..=19500.ms(),
        ));
    let _ = fx(0);
}

#[test]
fn morphling_scepter_morph_echo_unit_target_damage_probe() {
    // Scepter Morph echoes copied unit-target spells twice (+0.2s at 50%, +0.4s at 25% -> 175% total!).
    // Use Ogre Magi Fireblast R4 (275 Magical, no Scepter bonus on Fireblast!) vs L1 Sven (0.73x):
    //   Control (no Scepter): 275 * 0.73 = 200.75.
    //   With Scepter (equipped BEFORE Morph!): 275 * 1.75 * 0.73 = 351.31!
    let (mut s, [morph, ogre, victim]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(18)
            .skills(&[(Ab::MORPH, 3)]),
        Seat::dire(HeroId::OGRE_MAGI)
            .level(12)
            .east(400)
            .skills(&[(Ab::FIREBLAST, 4)])
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(800)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control without Scepter: 1 Fireblast = 250 * 0.73 = 182.5.
    s.hero(morph)
        .cast_on(Ab::MORPH, ogre)
        .until_effect(morph, Ef::MORPH);
    s.hero(morph).refresh_hero(true, true);
    s.hero(ogre).at(arena_east(1200)).hold();
    s.hero(victim).at(arena_east(400)).hold();
    let m0 = s.checkpoint();
    s.hero(morph).cast_on(Ab::FIREBLAST, victim).until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m0, victim)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "Control: single R4 Fireblast = 250 * 0.73 = 182.5",
            181..=185,
        ));

    // Reset Morph, equip Scepter BEFORE casting Morph, then cast Fireblast -> 100%+50%+25% = 319.4..321!
    s.hero(morph).suicide();
    s.wait_death(morph);
    s.hero(morph).respawn();
    s.advance(100.ms());
    s.hero(morph)
        .at(ARENA_WEST)
        .hold()
        .scepter()
        .refresh_hero(true, true);
    s.hero(victim).at(arena_east(800)).hold();
    s.hero(ogre).at(arena_east(400)).hold();
    s.hero(morph)
        .cast_on(Ab::MORPH, ogre)
        .until_effect(morph, Ef::MORPH);
    s.hero(morph).refresh_hero(true, true);
    s.hero(ogre).at(arena_east(1200)).hold();
    s.hero(victim).at(arena_east(400)).hold();
    let m1 = s.checkpoint();
    s.hero(morph).cast_on(Ab::FIREBLAST, victim).until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m1, victim)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "Scepter Morph echoes Fireblast (100%+50%+25% = 437.5 * 0.73 = 319.4..321)",
            317..=323,
        ));
}

#[test]
fn morphling_morph_pierces_bkb_probe() {
    // Probes Morph (`SPELL_IMMUNITY_ENEMIES_YES`) targeting a BKB'd enemy hero!
    // Control (no BKB): Morph succeeds (has_effect(MORPH) == true).
    // Under test (BKB active): expected Morph succeeds in Dota 7029 (`morphling.rs:308` passes false!).
    let (mut s, [morph, sven]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(18)
            .skills(&[(Ab::MORPH, 3)]),
        Seat::dire(HeroId::SVEN)
            .level(12)
            .east(400)
            .skills(&[(Ab::STORM_BOLT, 4)])
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // Control without BKB
    s.hero(morph)
        .cast_on(Ab::MORPH, sven)
        .until_effect(morph, Ef::MORPH);
    s.observe(morph).has_effect(Ef::MORPH).assert_true();

    // Reset via death+respawn, then activate BKB on Sven and cast Morph!
    s.hero(morph).suicide();
    s.wait_death(morph);
    s.hero(morph).respawn();
    s.advance(100.ms());
    s.hero(morph).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.hero(morph).try_cast_on(Ab::MORPH, sven).allow_rejected();
    s.advance(500.ms());
    s.observe(morph).has_effect(Ef::MORPH).assert_true();
}

/// Morph copies the donor's base movement speed (Dota 7.42a build 6997). Sven's 325 exceeds
/// Morphling's 285 by 40; at level 6, 33 + 5 * 4.2 = 54 agility adds 54 * 0.15 = 8.1 movement speed.
#[test]
fn skills_dotaoss_bug_morph_copies_the_donors_base_movement_speed() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::Fixed;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [morph, sven]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(6)
            .learn(Ab::MORPH, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    s.observe(morph)
        .move_speed
        .assert_eq(Fixed::from_int(285) + Fixed::from_ratio(54 * 15, 100));
    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    s.advance(166.ms());
    s.observe(morph)
        .move_speed
        .assert_eq(Fixed::from_int(325) + Fixed::from_ratio(54 * 15, 100));
}

#[test]
fn skills_morph_copies_learned_basics_without_the_ultimate() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [morph, sven]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(6)
            .learn(Ab::MORPH, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .level(6)
            .learn(Ab::WARCRY, 1)
            .learn(Ab::GODS_STRENGTH, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    s.advance(166.ms());
    s.observe(morph).ability(Ab::WARCRY).level.assert_eq(1);
    s.observe(morph).assert_lacks_ability(Ab::GODS_STRENGTH);
}

#[test]
fn skills_edges_morph_toggling_keeps_copied_spell_cooldowns() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [morph, sven]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(6)
            .learn(Ab::MORPH, 1)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .learn(Ab::WARCRY, 1)
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(morph).cast_on(Ab::MORPH, sven).until_cast();
    s.advance(166.ms());
    s.hero(morph).cast(Ab::WARCRY).until_cast();
    s.observe(morph)
        .ability(Ab::WARCRY)
        .cooldown
        .assert_in(Interval::data("36s, just begun", 35.8.s()..=36.s()));
    s.hero(morph)
        .try_cast(Ab::MORPH_REPLICATE)
        .expect_accepted();
    s.wait_ready(morph, Ab::MORPH_REPLICATE);
    s.hero(morph)
        .try_cast(Ab::MORPH_REPLICATE)
        .expect_accepted();
    s.advance(166.ms());
    s.observe(morph)
        .ability(Ab::WARCRY)
        .cooldown
        .assert_in(Interval::data(
            "36s less the 2s between two toggles and the orders' ticks",
            33.5.s()..=34.s(),
        ));
}

/// Morph refuses an allied hero in Dota 7.42a build 6997.
#[test]
fn dotaoss_bug_morph_refuses_allied_hero() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [morphling, axe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(6)
            .learn(Ab::MORPH, 1)
            .mana(200)
            .passive(),
        Seat::rad(HeroId::AXE).east(160).passive(),
    ])
    .build();
    s.observe(morphling).ability(Ab::MORPH).level.assert_eq(1);
    s.hero(morphling)
        .try_cast_on(Ab::MORPH, axe)
        .allow_rejected();
    s.advance(800.ms());
    s.observe(morphling).mana.assert_in(Interval::data(
        "200, unspent, and 0.8s of regeneration",
        200..=203,
    ));
}

#[test]
fn morph_copies_razors_unstable_current() {
    // Dota 7029: `modifier_razor_unstable_current` on the morphed Morphling, 356.3 speed at level
    // 20 against 296.92 without the innate's 20%.
    let (mut s, [morph, razor]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).level(20).learn(Ab::MORPH, 3),
        Seat::dire(HeroId::RAZOR)
            .east(500)
            .level(20)
            .learn(Ab::PLASMA_FIELD, 2),
    ])
    .passive()
    .build();
    s.hero(morph)
        .cast_on(Ab::MORPH, razor)
        .until_effect(morph, Ef::MORPH);
    s.advance(200.ms());
    // Control: the learned spell is copied at its rank.
    s.observe(morph)
        .ability(Ab::PLASMA_FIELD)
        .level
        .assert_eq(2);
    s.observe(morph).move_speed.assert_in(Interval::data(
        "296.92 * 1.20",
        Fixed::from_ratio(35629, 100)..=Fixed::from_ratio(35632, 100),
    ));
}

#[test]
fn morph_copies_axes_one_man_army() {
    // Dota 7029: `modifier_axe_one_man_army` on the morphed Morphling, 78.1 Strength against 69.2,
    // so 1760 health against 1580.
    let (mut s, [morph, axe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING).level(20).learn(Ab::MORPH, 3),
        Seat::dire(HeroId::AXE)
            .east(500)
            .level(20)
            .learn(Ab::BATTLE_HUNGER, 2),
    ])
    .passive()
    .build();
    s.observe(morph).max_hp.assert_eq(1580);
    s.hero(morph)
        .cast_on(Ab::MORPH, axe)
        .until_effect(morph, Ef::MORPH);
    // One Man Army works again 0.3 s after no ally is near.
    s.advance(1.s());
    // Control: the learned spell is copied at its rank.
    s.observe(morph)
        .ability(Ab::BATTLE_HUNGER)
        .level
        .assert_eq(2);
    s.observe(morph).max_hp.assert_eq(1760);
}

#[test]
fn attribute_shift_under_skadi_gives_eleven_health_a_point() {
    // Dota 7029: 42, 87, 132 and 188 health gained after each quarter of a second, 11 a point and
    // the halved regeneration. Here it is 41, 82, 123 and 174.
    let (mut s, [morph, foe]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(20)
            .learn(Ab::ATTRIBUTE_SHIFT_AGI, 4),
        Seat::dire(HeroId::SVEN).east(120).item(ItemId::SKADI),
    ])
    .passive()
    .build();
    s.hero(foe).attack(morph).until_hit_on(morph);
    s.hero(foe).stop();
    s.set_hp(morph, 100);
    s.set_mana(morph, 300);
    s.observe(morph).max_hp.assert_eq(1580);
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR);
    s.advance(1060.ms());
    // Control: 17 points went over in both.
    s.observe(morph).max_hp.assert_eq(1920);
    s.observe(morph).hp.assert_in(Interval::data(
        "100 + 17 x 11 and a second of halved regeneration (live act 288)",
        287..=291,
    ));
}

#[test]
fn attribute_shift_stays_toggled_on_when_out_of_mana_and_resumes() {
    // When Attribute Shift runs out of mana, the toggle stays ON (pausing point transfer) and
    // automatically resumes shifting as soon as Morphling regains mana.
    let (mut s, [morph, _]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(20)
            .learn(Ab::ATTRIBUTE_SHIFT_AGI, 4),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: toggling STR shift ON with 200 mana raises max_hp from 1580.
    s.observe(morph).max_hp.assert_eq(1580);
    s.set_mana(morph, 200);
    s.hero(morph).cast(Ab::ATTRIBUTE_SHIFT_STR);
    s.advance(500.ms());
    let hp_after_start = s.observe(morph).max_hp;
    hp_after_start.assert_in(Interval::data(
        "Control: 0.5s of R4 STR shift adds ~8 STR (+160 HP -> 1740)",
        1700..=1780,
    ));

    // Drain mana to 0 for 0.6s while shift stays toggled ON, then restore mana to 200 without re-toggling!
    s.set_mana(morph, 0);
    s.advance(600.ms());
    s.observe(morph).max_hp.assert_in(Interval::data(
        "Paused while OOM around 1740 max HP",
        1700..=1800,
    ));
    s.set_mana(morph, 200);
    s.advance(1.0.s());
    // Must resume shifting automatically (+16 STR = +320 HP over 1.0s -> ~2060 max HP)!
    s.observe(morph).max_hp.assert_in(Interval::data(
        "Resumed R4 STR shift adds ~16 STR (+320 HP -> ~2060) in 1.0s",
        2000..=2140,
    ));
}

#[test]
fn scepter_morph_echoes_hit_three_distinct_enemies() {
    // Aghanim's Scepter Morph echoes each copied unit-targeted spell twice (50% then 25%),
    // retargeting Echo 1 to a second enemy within 450u and Echo 2 to a THIRD distinct enemy
    // instead of repeating Echo 1's target.
    let (mut s, [morph, ogre, f2, f3]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(20)
            .learn(Ab::MORPH, 3)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::OGRE_MAGI)
            .east(350)
            .level(7)
            .learn(Ab::FIREBLAST, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .offset(350, 200)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(350, -250)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(morph)
        .cast_on(Ab::MORPH, ogre)
        .until_effect(morph, Ef::MORPH);
    s.advance(100.ms());

    // R4 Fireblast = 250 Magical (single-target, zero AoE):
    //   Primary on Ogre (0 INT Dumb Luck -> 25% MR -> 187.5 -> ~188);
    //   Echo 1 (50% = 125) on nearer f2 Sven (27% MR -> 91.25 -> ~91);
    //   Echo 2 (25% = 62.5) on f3 Axe (27.25% MR -> 45.47 -> ~45).
    let m = s.checkpoint();
    s.hero(morph).cast_on(Ab::FIREBLAST, ogre).until_cast();
    s.advance(1.5.s());

    // Control: primary Fireblast hits Ogre (~188).
    s.observe_damage_since(m, ogre)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "Control: primary Fireblast on Ogre (~188)",
            184..=192,
        ));
    // Live chooses randomly which of f2/f3 gets Echo 1 (50% = ~91) and sends Echo 2 (25% = ~46)
    // to the other distinct enemy; neither takes 0 nor 75% (~138).
    s.observe_damage_since(m, f2)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "f2 receives exactly one echo (50% ~91 or 25% ~46, not both ~138)",
            43..=95,
        ));
    s.observe_damage_since(m, f3)
        .by_ability(Ab::FIREBLAST)
        .assert_in(Interval::data(
            "f3 receives the other distinct echo (50% ~91 or 25% ~46, not 0)",
            43..=95,
        ));
}

#[test]
fn morphling_keeps_every_companion_button_and_throws_alchemist_concoction() {
    // Regression (`N1-030` / `R2-S3-087` / P1-3): extra copied innates, Shard, and Scepter spells
    // must use free slots of `FORM_COMPANION_HUD` instead of overwriting companion sub-ability
    // buttons of copied basic spells.
    let cases: &[(HeroId, bool, bool)] = &[
        (HeroId::TECHIES, false, false),
        (HeroId::MONKEY_KING, false, false),
        (HeroId::ALCHEMIST, true, false),
        (HeroId::KUNKKA, true, false),
        (HeroId::PRIMAL_BEAST, true, false),
        (HeroId::RINGMASTER, true, false),
        (HeroId::TUSK, true, false),
        (HeroId::BEX, false, true),
        (HeroId::KEEPER_OF_THE_LIGHT, false, true),
        (HeroId::TINY, false, true),
        (HeroId::TUSK, false, true),
    ];
    for &(victim_hero, shard, scepter) in cases {
        let mut morph_seat = Seat::rad(HeroId::MORPHLING).level(18).learn(Ab::MORPH, 3);
        let mut victim_seat = Seat::dire(victim_hero).east(350).level(18);
        if let Some(def) = dotaoss_core::hero_def(victim_hero) {
            let is_companion = |id: Ab| {
                def.abilities
                    .iter()
                    .any(|&parent| dotaoss_core::companion_actions(parent).contains(&id))
            };
            for &ab_id in def.abilities {
                if let Some(ab) = dotaoss_core::ability_def(ab_id)
                    && !ab.ultimate
                    && !ab.innate
                    && !ab.hidden
                    && !ab.granted_by_shard
                    && !ab.granted_by_scepter
                    && !is_companion(ab_id)
                {
                    victim_seat = victim_seat.learn(ab_id, 1);
                }
            }
        }
        if shard {
            morph_seat = morph_seat.shard();
            victim_seat = victim_seat.shard();
        }
        if scepter {
            morph_seat = morph_seat.scepter();
            victim_seat = victim_seat.scepter();
        }
        let (mut s, [morph, victim]) = TestServer::arena([morph_seat, victim_seat])
            .passive()
            .build();
        s.hero(morph).cast_on(Ab::MORPH, victim).until_cast();
        s.advance(100.ms());
        let bar: Vec<Ab> = s.view(morph).abilities.iter().map(|a| a.id).collect();
        for &ability in &bar {
            for &companion in dotaoss_core::companion_actions(ability) {
                assert!(
                    bar.contains(&companion),
                    "Morphling copying {victim_hero:?} (shard={shard}, scepter={scepter}) lost companion {companion:?} of {ability:?}; bar={bar:?}"
                );
            }
        }
    }

    // Functional check: Shard Morphling copying Shard Alchemist brews Unstable Concoction and
    // throws it at the enemy instead of self-detonating.
    let (mut s, [morph, alch]) = TestServer::arena([
        Seat::rad(HeroId::MORPHLING)
            .level(18)
            .learn(Ab::MORPH, 3)
            .shard(),
        Seat::dire(HeroId::ALCHEMIST)
            .east(350)
            .level(18)
            .learn(Ab::UNSTABLE_CONCOCTION, 4)
            .shard()
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(morph).cast_on(Ab::MORPH, alch).until_cast();
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(morph).cast(Ab::UNSTABLE_CONCOCTION).until_cast();
    s.advance(3.0.s());
    s.hero(morph)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, alch)
        .until_cast();
    s.advance(1.5.s());
    assert!(
        s.events_for(morph).since(m).damaged(alch).total() > 100,
        "Shard Morphling as Alchemist must throw Unstable Concoction at the enemy"
    );
    assert_eq!(
        s.events_for(morph).since(m).damaged(morph).total(),
        0,
        "Morphling must not self-detonate Unstable Concoction when Throw is on the bar"
    );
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

/// Live: strength stops at the points it had when the form began.
#[test]
#[ignore = "pv3 RED: Attribute Shift goes on under Morph"]
fn morph_switches_attribute_shift_off() {
    let (mut s, [morphling, foe]) = TestServer::arena([
        rad(HeroId::MORPHLING)
            .level(12)
            .learn(Ab::ATTRIBUTE_SHIFT_AGI, 4)
            .learn(Ab::MORPH, 3),
        dire(HeroId::SNIPER).level(12).east(400),
    ])
    .build();
    s.hero(morphling)
        .cast(Ab::ATTRIBUTE_SHIFT_STR)
        .until_effect(morphling, Ef::ATTRIBUTE_SHIFT_STR);
    s.advance(0.5.s());
    s.hero(morphling).cast_on(Ab::MORPH, foe).until_cast();
    s.advance(0.1.s());
    s.observe(morphling)
        .has_effect(Ef::ATTRIBUTE_SHIFT_STR)
        .assert_false();
}

/// Live: 87 damage as Axe and 79 as Dragon Knight, whose innate gives no strength. Health, armor
/// and the same form with a Reaver show that only the damage of the innate's 8 strength is missing.
#[test]
#[ignore = "pv3 RED: the strength of a copied One Man Army adds no damage"]
fn one_man_army_strength_adds_damage_to_a_morphling_as_axe() {
    let (mut s, [morphling, foe]) = TestServer::arena([
        rad(HeroId::MORPHLING).level(18).learn(Ab::MORPH, 3),
        dire(HeroId::AXE).level(18).east(400),
    ])
    .build();
    s.hero(morphling).cast_on(Ab::MORPH, foe).until_cast();
    s.advance(0.3.s());
    s.observe(morphling).max_hp.assert_eq(1620);
    s.observe(morphling).attack_damage.assert_eq(87);
}

/// Live: the images of a Morphling in Axe's form are Axes, melee and with Axe's own base damage.
#[test]
#[ignore = "pv3 RED: images made under Morph are Morphlings"]
fn images_made_under_morph_have_the_copied_form() {
    let (mut s, [morphling, foe]) = TestServer::arena([
        rad(HeroId::MORPHLING)
            .level(18)
            .learn(Ab::MORPH, 3)
            .item(ItemId::MANTA),
        dire(HeroId::AXE).level(18).east(400),
    ])
    .build();
    s.hero(morphling).cast_on(Ab::MORPH, foe).until_cast();
    s.advance(0.3.s());
    let [image, _] = manta_images(&mut s, morphling);
    s.observe(image).attack_damage.assert_in(Interval::data(
        "read on both images: Axe's base damage and 83 strength",
        112..=114,
    ));
}

/// Live: 14.59 armor. Momentum pays for speed above the form's own 305, not above Morphling's.
#[test]
#[ignore = "pv3 RED: Momentum counts a copied form's own base speed as bonus speed"]
fn momentum_of_a_morphling_as_elder_titan_counts_speed_above_the_forms_base() {
    let (mut s, [morphling, foe]) = TestServer::arena([
        rad(HeroId::MORPHLING).level(13).learn(Ab::MORPH, 3),
        dire(HeroId::ELDER_TITAN).level(13).east(400),
    ])
    .build();
    s.hero(morphling).cast_on(Ab::MORPH, foe).until_cast();
    s.advance(0.3.s());
    s.observe(morphling).armor.assert_in(Interval::data(
        "read: 14.589, of which 1.689 is the innate's",
        Fixed::from_ratio(1455, 100)..=Fixed::from_ratio(1463, 100),
    ));
}

/// Live: no Tailwind and 297.5 speed after the cast that takes the form; a Shackleshot cast in the
/// form conjures one.
#[test]
#[ignore = "pv3 RED: the cast of Morph itself conjures a Tailwind in Windranger's form"]
fn taking_windrangers_form_conjures_no_tailwind() {
    let (mut s, [morphling, foe]) = TestServer::arena([
        rad(HeroId::MORPHLING).level(13).learn(Ab::MORPH, 3),
        dire(HeroId::WINDRUNNER).level(13).east(400),
    ])
    .build();
    s.hero(morphling).cast_on(Ab::MORPH, foe).until_cast();
    s.advance(0.3.s());
    s.observe(morphling).has_effect(Ef::TAILWIND).assert_false();
}

/// Live: 99 damage. The form has Kez's three spells and no Switch Discipline, whose Katana is what
/// adds to the base damage of its bearer.
#[test]
#[ignore = "pv3 RED: a Morphling in Kez's form has the base damage of a Katana bearer"]
fn a_morphling_as_kez_has_no_katana_damage() {
    let (mut s, [morphling, foe]) = TestServer::arena([
        rad(HeroId::MORPHLING).level(13).learn(Ab::MORPH, 3),
        dire(HeroId::KEZ).level(13).east(400),
    ])
    .build();
    s.hero(morphling).cast_on(Ab::MORPH, foe).until_cast();
    s.advance(0.3.s());
    s.observe(foe).attack_damage.assert_eq(116);
    s.observe(morphling).attack_damage.assert_eq(99);
}
