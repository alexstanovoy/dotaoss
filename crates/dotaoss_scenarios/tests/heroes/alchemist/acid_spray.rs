//! Acid Spray (`alchemist_acid_spray`) rank sweep, timeline, AoE/Gleipnir boundary, L15R talent,
//! aura linger, BKB, Ethereal, Kaya spell amp, Refresher stacking, dead caster, and illusion tests.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{alch_vs_sven, fx};
use dotaoss_proto::CreepTier;
use dotaoss_proto::Team;
use dotaoss_proto::UnitKind;

#[test]
fn acid_spray_ranks_1_to_4_mana_cd_armor_and_damage() {
    // Acid Spray: mana 120, CD 21s, radius 350/400/450/500, duration 15s, tick 1.0s,
    // damage 25/30/35/40 Physical, armor_reduction 3/4/5/6.
    // L10 Alch INT = floor(25 + 9*1.8) = 41 -> max mana = 75 + 41*12 = 567 -> after 120 mana = 447.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::ACID_SPRAY, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(alch).max_mana.assert_eq(567);

    // R1: armor 3 -> 0, mana 567 - 120 = 447 (+0.5s regen ~1), CD ~20.5s.
    s.hero(alch)
        .cast_on(Ab::ACID_SPRAY, arena_east(300))
        .until_cast();
    s.advance(400.ms());
    s.observe(alch)
        .mana
        .assert_in(Interval::data("L10 mana 567 - 120 + 0.4s regen", 446..=450));
    s.observe(alch)
        .ability(Ab::ACID_SPRAY)
        .cooldown
        .assert_in(Interval::data(
            "Acid Spray CD 21s - 0.4s",
            20.3.s()..=20.8.s(),
        ));
    s.observe(foe).has_effect(Ef::ACID_SPRAY).assert_true();
    s.observe(foe).armor.assert_eq(fx(0));
    let m1 = s.checkpoint();
    s.advance(2.0.s());
    // 2 post-armor pulses of 25 raw Physical on 0 armor = 50.
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::ACID_SPRAY)
        .assert_in(Interval::data(
            "R1 Acid Spray 2 post-armor pulses (25 * 2 = 50)",
            49..=51,
        ));

    // Move Sven away so R1 spray no longer touches him, then test R2, R3, R4 at fresh clear spots
    // (keep alch 200u west of foe so they never collide on teleport).
    let spots = [
        (2, 1300, -1, 62..=65),
        (3, 300, -2, 76..=79),
        (4, 1450, -3, 91..=94),
    ];
    for (rank, dx, exp_armor, exp_dmg) in spots {
        if rank == 3 {
            // Let R1 spray at east(300) expire before testing R3 at east(300).
            s.advance(14.0.s());
        }
        s.hero(alch)
            .refresh_hero(true, true)
            .learn(Ab::ACID_SPRAY, 1);
        s.hero(alch).at(arena_east(dx - 200)).hold();
        s.hero(foe).at(arena_east(dx)).hold();
        s.advance(1.5.s());
        s.observe(foe).armor.assert_eq(fx(3));

        s.hero(alch)
            .cast_on(Ab::ACID_SPRAY, arena_east(dx))
            .until_cast();
        s.advance(400.ms());
        s.observe(foe).armor.assert_eq(fx(exp_armor));
        let mk = s.checkpoint();
        s.advance(2.0.s());
        s.observe_damage_since(mk, foe)
            .by_ability(Ab::ACID_SPRAY)
            .assert_in(Interval::data(
                &format!("R{rank} Acid Spray 2 post-armor pulses"),
                exp_dmg,
            ));
    }
}

#[test]
fn acid_spray_full_15s_timeline_first_tick_and_16_pulses() {
    // Live Dota 7029 R1 Acid Spray on L1 Sven (3.0 armor -> 0 armor):
    // - t=0.0s pulse 0 hits BEFORE aura armor debuff (25 * 0.8475 = 21.18 -> 22)
    // - t=1.0s..15.0s pulses 1..15 hit on 0 armor (15 * 25 = 375)
    // - Total over 15s = 16 pulses = 397 damage!
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(1)
            .skills(&[(Ab::ACID_SPRAY, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // Control: Sven base armor is 3.0.
    s.observe(foe).armor.assert_eq(fx(3));

    let mk = s.checkpoint();
    s.hero(alch)
        .cast_on(Ab::ACID_SPRAY, arena_east(300))
        .until_cast();

    // t = 0.3s: pulse 0 has landed (22), armor now 0.
    s.advance(300.ms());
    s.observe(foe).has_effect(Ef::ACID_SPRAY).assert_true();
    s.observe(foe).armor.assert_eq(fx(0));
    s.observe_damage_since(mk, foe)
        .by_ability(Ab::ACID_SPRAY)
        .assert_eq(22);

    // t = 5.3s: 6 pulses (22 + 5 * 25 = 147).
    s.advance(5.0.s());
    s.observe_damage_since(mk, foe)
        .by_ability(Ab::ACID_SPRAY)
        .assert_in(Interval::data("6 pulses (22 + 5*25 = 147)", 145..=149));

    // t = 16.3s: spray ended; all 16 pulses total 22 + 15 * 25 = 397.
    s.advance(11.0.s());
    s.observe(foe).has_effect(Ef::ACID_SPRAY).assert_false();
    s.observe(foe).armor.assert_eq(fx(3));
    s.observe_damage_since(mk, foe)
        .by_ability(Ab::ACID_SPRAY)
        .assert_in(Interval::data(
            "16 pulses total (22 + 15*25 = 397)",
            392..=402,
        ));
}

#[test]
fn acid_spray_aoe_boundary_bare_and_with_gleipnir() {
    // R1 Acid Spray radius = 350 (affected_by_aoe_increase = 1; Gleipnir `item_gungir` adds +75 -> 425).
    // Hero hull radius = 24 -> bare reach ~374, Gleipnir reach ~449.
    // Place `inside` at 340u, `mid` at 410u (outside 350+24, inside 425+24), `outside` at 470u.
    let (mut s, [alch, inside, mid, outside]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(7)
            .skills(&[(Ab::ACID_SPRAY, 1)]),
        Seat::dire(HeroId::SVEN).east(340),
        Seat::dire(HeroId::SVEN).east(410),
        Seat::dire(HeroId::SVEN).east(470),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Bare R1 cast centered at ARENA_WEST (0): hits `inside` (340u), misses `mid` (410u) and `outside` (470u).
    s.hero(alch)
        .cast_on(Ab::ACID_SPRAY, ARENA_WEST)
        .until_cast();
    s.advance(500.ms());
    s.observe(inside).has_effect(Ef::ACID_SPRAY).assert_true();
    s.observe(mid).has_effect(Ef::ACID_SPRAY).assert_false();
    s.observe(outside).has_effect(Ef::ACID_SPRAY).assert_false();

    // Equip Gleipnir (`item_gungir`, +75 AoE -> R1 radius 425), wait for first spray to expire, recast:
    // now hits `inside` (340u) AND `mid` (410u), still misses `outside` (470u).
    s.advance(16.0.s());
    s.hero(alch).refresh_hero(true, true).item("item_gungir");
    s.advance(100.ms());
    s.hero(alch)
        .cast_on(Ab::ACID_SPRAY, ARENA_WEST)
        .until_cast();
    s.advance(500.ms());
    s.observe(inside).has_effect(Ef::ACID_SPRAY).assert_true();
    s.observe(mid).has_effect(Ef::ACID_SPRAY).assert_true();
    s.observe(outside).has_effect(Ef::ACID_SPRAY).assert_false();
}

#[test]
fn acid_spray_l15r_armor_talent() {
    // R4 Acid Spray (-6 armor) + L15R TalentSlot::of::<3>() (+1 -> -7 armor on L1 Sven: 3 - 7 = -4).
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(15)
            .skills(&[(Ab::ACID_SPRAY, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(alch)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<3>());
    s.advance(100.ms());

    s.hero(alch)
        .cast_on(Ab::ACID_SPRAY, arena_east(300))
        .until_cast();
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::ACID_SPRAY).assert_true();
    s.observe(foe).armor.assert_eq(fx(-4));
}

#[test]
fn acid_spray_aura_linger_expires_after_half_second() {
    // Live Dota 7029: Acid Spray is a standard aura with 0.5s linger; 0.75s after leaving the zone,
    // `modifier_alchemist_acid_spray` is gone and Sven's armor is back to 3.0.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::ACID_SPRAY, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(alch)
        .cast_on(Ab::ACID_SPRAY, arena_east(300))
        .until_cast();
    s.advance(200.ms());
    // Control: debuff applied and lingers at 0.25s after leaving.
    s.observe(foe).has_effect(Ef::ACID_SPRAY).assert_true();
    s.observe(foe).armor.assert_eq(fx(-3));

    s.hero(foe).at(arena_east(1200)).hold();
    s.advance(250.ms());
    s.observe(foe).has_effect(Ef::ACID_SPRAY).assert_true();

    s.advance(500.ms());
    // 0.75s after leaving: aura linger (0.5s) expired in live Dota 7029.
    s.observe(foe).has_effect(Ef::ACID_SPRAY).assert_false();
    s.observe(foe).armor.assert_eq(fx(3));
}

#[test]
fn acid_spray_bkb_and_ethereal_interactions() {
    // Physical DoT pierces BKB, armor reduction does NOT pierce BKB; under Ghost Scepter (Ethereal),
    // Physical DoT deals 0 damage while armor reduction still applies.
    // L1 Sven (18 AGI) + Ghost Scepter (+5 AGI) = 23 AGI -> armor = 23/6 = 3.8333;
    // with R4 Acid Spray (-6 armor) = -13/6 = -2.1667.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::ACID_SPRAY, 4)]),
        Seat::dire(HeroId::SVEN).level(1).east(300).items([
            "item_black_king_bar",
            "item_ghost",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Activate BKB (6s), cast Acid Spray on Sven.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    let m_bkb = s.checkpoint();
    s.hero(alch)
        .cast_on(Ab::ACID_SPRAY, arena_east(300))
        .until_cast();
    s.advance(1.5.s());
    s.observe(foe)
        .armor
        .assert_ratio(23, 6, "Sven 18 + Ghost 5 AGI / 6 during BKB");
    // 2 pulses of 40 raw Physical against 3.833 armor (mult 1/1.23 = 0.813): ~32.5 * 2 = 65..66.
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::ACID_SPRAY)
        .assert_in(Interval::data(
            "R4 Acid Spray through BKB (2 pulses)",
            64..=68,
        ));

    // Wait for BKB to expire -> armor drops by 6 to -13/6 (-2.1667).
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    s.advance(1.2.s());
    s.observe(foe).armor.assert_in(Interval::data(
        "Sven + Ghost armor 23/6 - 6 Acid Spray = -2.1667",
        dotaoss_proto::Fixed::from_ratio(-217, 100)..=dotaoss_proto::Fixed::from_ratio(-216, 100),
    ));

    // Activate Ghost Scepter (Ethereal, 4s): Physical damage becomes 0, armor stays -13/6.
    s.hero(foe).use_item("item_ghost").until_cast();
    s.observe(foe).ethereal.assert_true();
    let m_eth = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m_eth, foe)
        .by_ability(Ab::ACID_SPRAY)
        .assert_eq(0);
    s.observe(foe).armor.assert_in(Interval::data(
        "Acid Spray armor debuff -2.1667 persists while Ethereal",
        dotaoss_proto::Fixed::from_ratio(-217, 100)..=dotaoss_proto::Fixed::from_ratio(-216, 100),
    ));
}

#[test]
fn acid_spray_kaya_spell_amp_and_refresher_double_spray_stacking() {
    // 1. Kaya (+8% spell amp in 7.42a) amplifies Acid Spray Physical spell damage.
    //    Wait 0.5s after cast before opening damage window so pulse 0 pre-armor difference doesn't confound,
    //    measuring 2 clean post-armor pulses: 40 * 1.08 * 1.1525 = 49.79 -> ~100 for 2 pulses!
    // 2. Refresher double Acid Spray: two overlapping sprays stack damage (2x), do NOT stack armor (-6).
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(15)
            .skills(&[(Ab::ACID_SPRAY, 4)])
            .items(["item_kaya", "item_refresher"]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    s.hero(alch)
        .cast_on(Ab::ACID_SPRAY, arena_east(300))
        .until_cast();
    s.advance(400.ms());
    s.observe(foe).armor.assert_eq(fx(-3));
    let m1 = s.checkpoint();
    s.advance(2.0.s());
    // 2 post-armor pulses with Kaya (+8%): 2 * 49.8 = 99..100 (without Kaya would be 2 * 46.1 = 92).
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::ACID_SPRAY)
        .assert_in(Interval::data(
            "R4 Acid Spray + Kaya 8% amp 2 post-armor pulses",
            97..=102,
        ));

    // Refresh and cast a second overlapping Acid Spray -> armor stays -3, damage doubles (~200 over 2.0s).
    s.hero(alch).use_item("item_refresher").until_cast();
    s.hero(alch)
        .cast_on(Ab::ACID_SPRAY, arena_east(300))
        .until_cast();
    s.advance(400.ms());
    let m2 = s.checkpoint();
    s.advance(2.0.s());
    s.observe(foe).armor.assert_eq(fx(-3));
    // 2 sprays * 2 pulses each = 4 pulses * 49.8 = ~199 (vs 1 spray = ~100).
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::ACID_SPRAY)
        .assert_in(Interval::data(
            "Two overlapping R4+Kaya Acid Sprays 4 pulses over 2.0s",
            190..=210,
        ));
}

#[test]
fn acid_spray_applies_corrosive_weaponry_and_persists_after_alchemist_dies() {
    // Acid Spray pulses apply Corrosive Weaponry (1 stack/pulse) and continue ticking after Alchemist dies.
    let (mut s, [alch, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(10)
            .skills(&[(Ab::ACID_SPRAY, 4), (Ab::CORROSIVE_WEAPONRY, 4)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(300)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // L1 Sven MS = 325. After 3 ticks of R4 Corrosive Weaponry (4%/stack = 12% slow): 325 * 0.88 = 286.
    s.hero(alch)
        .cast_on(Ab::ACID_SPRAY, arena_east(300))
        .until_cast();
    s.advance(2.5.s());
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fx(286));

    // Kill Alchemist naturally via enemy hit; Acid Spray keeps damaging Sven while Alchemist is dead!
    s.set_hp(alch, 10);
    s.hero(foe).hit(alch, 50, dotaoss_proto::DamageKind::Pure);
    s.wait_death(alch);
    s.observe(alch).alive.assert_false();
    let m_dead = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m_dead, foe)
        .by_ability(Ab::ACID_SPRAY)
        .assert_in(Interval::data(
            "Acid Spray keeps pulsing while Alchemist is dead",
            88..=96,
        ));
}

/// Acid Spray's armor reduction never reaches a Manta illusion in live Dota 7029, although the
/// illusion carries `modifier_alchemist_acid_spray` and takes its damage; the real hero beside it
/// loses the armor.
#[test]
fn dotaoss_bug_acid_spray_leaves_illusion_armor_intact() {
    let origin = ARENA_WEST;
    let spray_at = origin + dotaoss_proto::Vec2::from_ints(145, 0);
    let (mut s, [alchemist, sven]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .at(origin)
            .level(7)
            .learn(Ab::ACID_SPRAY, 4)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(spray_at + dotaoss_proto::Vec2::from_ints(900, 0))
            .item("item_manta")
            .passive(),
    ])
    .build();
    s.hero(sven).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illusion = s.illusion(sven, 0);
    s.unit(illusion).at(spray_at).hold();
    s.hero(sven)
        .at(spray_at + dotaoss_proto::Vec2::from_ints(0, 160))
        .hold();
    s.advance(100.ms());
    // Sven's 18 agility and Manta's 26 agility give both bodies 44/6 armor.
    s.observe(sven)
        .armor
        .assert_ratio(44, 6, "Sven 18 + Manta 26 agility / 6");

    let before = s.checkpoint();
    s.hero(alchemist)
        .cast_on(Ab::ACID_SPRAY, spray_at)
        .until_hit_on(illusion);
    s.advance(100.ms());
    // Controls: both bodies carry the spray, and the real hero loses the R4 6 armor (44/6 - 6 =
    // 8/6).
    s.observe(illusion).has_effect(Ef::ACID_SPRAY).assert_true();
    s.observe(sven)
        .armor
        .assert_ratio(8, 6, "Sven 44/6 armor - 6 R4 Acid Spray");
    s.observe(illusion).armor.assert_ratio(
        44,
        6,
        "Manta illusion keeps its 44/6 armor under Acid Spray",
    );
    s.advance(1.4.s());
    s.observe(illusion).armor.assert_ratio(
        44,
        6,
        "Manta illusion still keeps its 44/6 armor after the next pulse",
    );
    // Two R4 pulses on 44/6 armor with the melee illusion's 300% damage taken:
    // ceil(40 * (1 - 0.44 / 1.44) * 3) = 84 each.
    s.observe_damage_since(before, illusion)
        .by_ability(Ab::ACID_SPRAY)
        .assert_eq(168);
}

#[test]
fn acid_spray_out_of_mana_rejected() {
    // Acid Spray mana cost 120: casting with 80 mana is rejected cleanly.
    let (mut s, [alch, foe]) = alch_vs_sven(1, &[(Ab::ACID_SPRAY, 1)], 500);
    s.set_mana(alch, 80);
    s.advance(100.ms());
    s.hero(alch)
        .try_cast_on(Ab::ACID_SPRAY, arena_east(500))
        .expect_any_rejected();
    s.observe(alch)
        .ability(Ab::ACID_SPRAY)
        .cooldown
        .assert_eq(Duration::ZERO);
    s.observe(foe).has_effect(Ef::ACID_SPRAY).assert_false();
}

#[test]
#[ignore = "pv3 RED: Break on Alchemist stops the Corrosive Weaponry stacks of Acid Spray"]
fn acid_spray_lays_corrosive_weaponry_while_alchemist_is_broken() {
    let (mut s, [alchemist, foe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(20)
            .skills(&[(Ab::ACID_SPRAY, 4), (Ab::CORROSIVE_WEAPONRY, 4)]),
        Seat::dire(HeroId::SVEN).level(20).east(300),
    ])
    .passive()
    .build();
    s.break_passives(alchemist, 10.s());
    s.advance(100.ms());
    s.hero(alchemist)
        .cast_on(Ab::ACID_SPRAY, arena_east(300))
        .until_cast();
    s.advance(500.ms());
    s.observe(foe).has_effect(Ef::ACID_SPRAY).assert_true();
    s.observe(foe)
        .has_effect(Ef::CORROSIVE_WEAPONRY)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: a hero's physical spells hurt siege creeps in full"]
fn acid_spray_deals_a_siege_creep_half_of_its_damage() {
    let (mut s, [alchemist, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(20)
            .learn(Ab::ACID_SPRAY, 4),
        Seat::dire(HeroId::AXE).level(20).east(1400),
    ])
    .passive()
    .build();
    let siege = s.spawn_demo_lane_creep(
        alchemist,
        Team::Dire,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        arena_east(400),
    );
    let mark = s.checkpoint();
    s.hero(alchemist)
        .cast_on(Ab::ACID_SPRAY, arena_east(400))
        .until_cast();
    s.advance(200.ms());
    // The first pulse burns before any armor is taken, and a siege creep has none of its own.
    s.observe_damage_since(mark, siege).assert_eq(20);
}
