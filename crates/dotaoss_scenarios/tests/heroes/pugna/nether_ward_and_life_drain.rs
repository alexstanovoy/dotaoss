//! Nether Ward (E) and Life Drain (R) tests for Pugna.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn pugna_nether_ward_rank_sweep_zap_l25l_decrepify_bkb_lethal_before_cast_shard_and_death() {
    // Nether Ward (E): mana 75/100/125/150, CD 40s, range 175 (Shard = 375), radius 1400,
    // zap Magical dmg = base (50/70/90/110) + mana_spent * mult (1.0/1.2/1.4/1.6; +1.9 L25L `TalentSlot::of::<6>()` = 3.5!).
    // Enemy L7 Lion casting R4 Earth Spike (150 mana, L7 Lion INT = 40 -> MR = 30.0% -> 0.70x):
    //   R1: (50 + 150*1.0) = 200 * 0.70 = 140.0 dmg
    //   R4: (110 + 150*1.6) = 350 * 0.70 = 245.0 dmg
    //   R4 + L25L: (110 + 150*3.5) = 635 * 0.70 = 444.5 dmg
    //   R4 + L25L + R4 Decrepify (-40% MR -> 1.40x): 635 * 0.70 * 1.40 = 622.3 dmg!
    //   R4 + L25L vs BKB (0.70 * 0.40 = 0.28x): 635 * 0.28 = 177.8 dmg!
    // Also verifies: lethal zap kills caster BEFORE spell effect fires; Shard range 375; ward survives Pugna death!
    let (mut s, [pugna, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(25)
            .skills(&[(Ab::NETHER_WARD, 1), (Ab::DECREPIFY, 4)]),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(0, -240)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .level(7)
            .east(450)
            .skills(&[(Ab::EARTH_SPIKE, 4), (Ab::FINGER_OF_DEATH, 1)])
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. R1 Nether Ward: mana 75, CD 40s, zap on Lion R4 Earth Spike (150 mana) = 140 dmg!
    s.set_mana(pugna, 300);
    s.hero(pugna)
        .cast_on(Ab::NETHER_WARD, arena_east(120))
        .until_cast();
    s.observe(pugna).mana.assert_in(Interval::data(
        "R1 Nether Ward mana = 75 (300 -> 225)",
        223..=229,
    ));
    s.observe(pugna)
        .ability(Ab::NETHER_WARD)
        .cooldown
        .assert_in(Interval::data(
            "Nether Ward CD = 40s",
            39750.ms()..=40050.ms(),
        ));
    s.advance(200.ms());
    let m1 = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ally).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::NETHER_WARD)
        .assert_in(Interval::data(
            "R1 Nether Ward zap on 150-mana spell = 140",
            137..=143,
        ));

    // 2. R4 + Shard (375 cast range places ward at east(320) without walking!) + L25L (+1.9 -> 3.5x = 445 dmg)!
    s.hero(pugna)
        .learn(Ab::NETHER_WARD, 3)
        .shard()
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.set_mana(pugna, 300);
    s.hero(pugna)
        .cast_on(Ab::NETHER_WARD, arena_east(320))
        .until_cast();
    s.observe(pugna).mana.assert_in(Interval::data(
        "R4 Nether Ward mana = 150 (300 -> 150)",
        148..=155,
    ));
    s.observe(pugna).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Shard 375 cast range places ward at 320u without walking",
            super::fx(0)..=super::fx(5),
        ),
    );
    s.hero(lion).refresh_hero(true, true);
    let m4 = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ally).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m4, lion)
        .by_ability(Ab::NETHER_WARD)
        .assert_in(Interval::data(
            "R4 + L25L Nether Ward zap (110 + 150*3.5) * 0.70 = 445",
            440..=450,
        ));

    // 3. Decrepify (-40% MR -> 1.40x) amplifies Nether Ward zap to 623!
    s.hero(lion).refresh_hero(true, true);
    s.hero(pugna).cast_on(Ab::DECREPIFY, lion).until_cast();
    let m_dec = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ally).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_dec, lion)
        .by_ability(Ab::NETHER_WARD)
        .assert_in(Interval::data("R4 + L25L + Decrepify zap = 623", 616..=630));
    s.advance(3.6.s());

    // 4. BKB reduces Nether Ward zap (635 * 0.28 = 178)!
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ally).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, lion)
        .by_ability(Ab::NETHER_WARD)
        .assert_in(Interval::data(
            "R4 + L25L Nether Ward zap vs BKB = 178",
            174..=182,
        ));
    s.advance(9.2.s());

    // 5. Lethal Nether Ward zap kills caster BEFORE Finger of Death fires (ally takes 0 dmg)
    //    AND ward persists & keeps zapping even while Pugna is DEAD!
    s.kill_credited(lion, pugna);
    s.wait_death(pugna);
    s.hero(lion).refresh_hero(true, true);
    s.set_hp(lion, 50);
    let m_lethal = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, ally);
    s.wait_death(lion);
    s.advance(500.ms());
    s.observe_damage_since(m_lethal, ally)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(0);
    s.observe_damage_since(m_lethal, lion)
        .by_ability(Ab::NETHER_WARD)
        .assert_in(Interval::data(
            "the 50 he had left and what he regained before he cast (live act 83)",
            50..=100,
        ));
}

#[test]
fn pugna_nether_ward_amplifies_with_kaya_spell_amp() {
    // Verifies Kaya (+6% spell amp) on Pugna amplifies Nether Ward zap damage in Dota 7.42a:
    //   - Control: without Kaya, R4 Nether Ward zap on 150-mana Earth Spike (L7 Lion 0.70x) = 350 * 0.70 = 245.
    //   - With Kaya (+6%): 350 * 0.70 * 1.06 = 259.7 (~260)!
    let (mut s, [pugna, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(10)
            .skills(&[(Ab::NETHER_WARD, 4)]),
        Seat::rad(HeroId::SVEN).level(1).offset(0, -240),
        Seat::dire(HeroId::LION)
            .level(7)
            .east(450)
            .skills(&[(Ab::EARTH_SPIKE, 4)])
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(pugna)
        .cast_on(Ab::NETHER_WARD, arena_east(120))
        .until_cast();
    let m0 = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ally).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m0, lion)
        .by_ability(Ab::NETHER_WARD)
        .assert_in(Interval::data(
            "Control: R4 Nether Ward zap without Kaya = 245",
            242..=248,
        ));

    // Equip Kaya, place fresh R4 Nether Ward -> zap scales +6% to 260!
    s.hero(pugna).item("item_kaya").refresh_hero(true, true);
    s.hero(pugna)
        .cast_on(Ab::NETHER_WARD, arena_east(140))
        .until_cast();
    s.hero(lion).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, ally).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::NETHER_WARD)
        .assert_in(Interval::data(
            "R4 Nether Ward zap with Kaya (+6% amp) = 260",
            257..=263,
        ));
}

#[test]
fn pugna_life_drain_rank_sweep_enemy_ally_linkens_lotus_break_distance_l15l_l20r_and_bkb() {
    // Life Drain (R): mana 100/150/200, CD 7s (-3s L15L `TalentSlot::of::<2>()` = 4s), range 700,
    // break distance 700 + 200 = 900u, DPS 150/250/350 (+50 L20R `TalentSlot::of::<5>()` = 400),
    // tick_rate 0.25s, health_to_mana_rate = 0 (draining full-HP ally transfers 0 mana & deals 0 self-dmg;
    // draining damaged ally transfers HP & damages Pugna). Linken's blocks; Lotus reflects non-channeled!
    let (mut s, [pugna, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(20)
            .skills(&[(Ab::LIFE_DRAIN, 1)]),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(0, -240)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::LINKENS_SPHERE)
            .item(ItemId::LOTUS_ORB)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks Life Drain!
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, foe).until_cast();
    s.observe(foe)
        .has_effect(Ef::PUGNA_LIFE_DRAIN)
        .assert_false();
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("14s, just begun", 13.8.s()..=14.s()));
    s.hero(foe)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(450));
    s.advance(100.ms());

    // 2. Rank sweep R1..R3: mana 100/150/200, CD 7s, 1.1s drain damage & Pugna self heal!
    //    On L1 Sven (0.73x): R1 150 DPS (~110/s), R2 250 DPS (~182/s), R3 350 DPS (~255/s).
    // In 1.1s it drains 4 times, a quarter of its second each, every hit rounded up on live.
    for (rank, mana_cost, exp_min, exp_max) in
        [(1u8, 100, 109, 112), (2, 150, 182, 184), (3, 200, 255, 256)]
    {
        if rank > 1 {
            s.hero(pugna).learn(Ab::LIFE_DRAIN, 1);
        }
        s.hero(pugna).refresh_hero(true, true);
        s.set_mana(pugna, 400);
        s.set_hp(pugna, 600);
        let m = s.checkpoint();
        s.hero(pugna).cast_on(Ab::LIFE_DRAIN, foe).until_cast();
        s.observe(pugna).mana.assert_in(Interval::data(
            "Life Drain mana 100/150/200",
            (400 - mana_cost - 2)..=(400 - mana_cost + 8),
        ));
        s.observe(pugna)
            .ability(Ab::LIFE_DRAIN)
            .cooldown
            .assert_in(Interval::data("Life Drain CD = 7s", 6750.ms()..=7050.ms()));
        s.advance(1.1.s());
        s.hero(pugna).stop();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::LIFE_DRAIN)
            .assert_in(Interval::data(
                "Life Drain R1..R3 dmg over ~1.1s",
                exp_min..=exp_max,
            ));
        s.observe(pugna).hp.assert_in(Interval::data(
            "600, what was drained, and 1.1s of 6.7 regeneration",
            (600 + exp_min + 6)..=(600 + exp_max + 9),
        ));
    }

    // 3. L15L (`TalentSlot::of::<2>()` -3s -> 4s CD) + L20R (`TalentSlot::of::<5>()` +50 -> 400 DPS) + break distance (900u)!
    s.hero(pugna)
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, foe).until_cast();
    s.observe(pugna)
        .ability(Ab::LIFE_DRAIN)
        .cooldown
        .assert_in(Interval::data(
            "L15L -3s Life Drain CD = 4s",
            3750.ms()..=4050.ms(),
        ));
    // Move foe to 840u (< 900u break distance) -> tether HOLDS!
    s.hero(foe).at(arena_east(840)).hold();
    s.advance(300.ms());
    s.observe(foe)
        .has_effect(Ef::PUGNA_LIFE_DRAIN)
        .assert_true();
    // Move foe to 960u (> 900u break distance) -> tether BREAKS!
    s.hero(foe).at(arena_east(960)).hold();
    s.advance(300.ms());
    s.observe(foe)
        .has_effect(Ef::PUGNA_LIFE_DRAIN)
        .assert_false();

    // 4. Lotus Orb reflects Life Drain onto Pugna (non-channeled drain damages Pugna)!
    s.hero(foe).at(arena_east(450)).hold();
    s.hero(pugna).refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_lot = s.checkpoint();
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, foe).until_cast();
    s.advance(1.1.s());
    s.hero(pugna).stop();
    s.observe_damage_since(m_lot, pugna)
        .by_ability(Ab::LIFE_DRAIN)
        .assert_in(Interval::data(
            "reflected: 4 x 100 x 0.61 (live act 244)",
            243..=245,
        ));
    // Break foe's 10s reflected non-channeled Life Drain link by moving foe outside 900u!
    s.hero(foe).at(arena_east(1000)).hold();
    s.advance(400.ms());

    // 5. Ally Life Drain: full-HP low-mana ally gets 0 mana transfer & 0 Pugna self-dmg;
    //    damaged ally heals & Pugna takes self-damage!
    s.hero(pugna).refresh_hero(true, true);
    s.hero(ally).refresh_hero(false, true);
    s.set_mana(ally, 10);
    let m_ally_full = s.checkpoint();
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, ally).until_cast();
    s.advance(1.1.s());
    s.observe_damage_since(m_ally_full, pugna)
        .by_ability(Ab::LIFE_DRAIN)
        .assert_eq(0);
    s.observe(ally).mana.assert_in(Interval::data(
        "Full-HP ally gets 0 mana from Life Drain",
        10..=20,
    ));
    // Now damage ally -> Life Drain transfers HP to ally & costs Pugna HP (via HPLOSS/self-dmg)!
    s.set_hp(ally, 500);
    s.advance(1.1.s());
    s.hero(pugna).stop();
    s.observe(ally).hp.assert_in(Interval::data(
        "500 + 4 x 100 + 1.1s of 32 regeneration (live act 936..940)",
        933..=943,
    ));
    s.observe(pugna).hp.assert_in(Interval::data(
        "Ally Life Drain transfers Pugna HP to ally (1340 -> ~1000..1150)",
        950..=1180,
    ));

    // 6. BKB enemy during Life Drain: drains reduced Magical damage through BKB!
    s.hero(foe).at(arena_east(450)).hold();
    s.hero(pugna).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, foe).until_cast();
    s.advance(1.1.s());
    s.hero(pugna).stop();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::LIFE_DRAIN)
        .assert_in(Interval::data(
            "4 x 100 x 0.73 x 0.4 through BKB, rounded up on live",
            116..=120,
        ));
}

#[test]
fn pugna_nether_ward_zaps_spell_mana_but_not_item_mana() {
    // R1 Nether Ward zaps an enemy hero spending mana on a spell within 1400u for
    // base 50 + 1.0 x mana spent (Magical). L6 Sven (27.94% MR): Warcry (45 mana) -> 95 * 0.7206 = 68.5.
    // Spending 75 mana on an item (Shiva's Guard) does not trigger the ward.
    let (mut s, [pugna, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(6)
            .skills(&[(Ab::NETHER_WARD, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(6)
            .east(600)
            .skills(&[(Ab::WARCRY, 1)])
            .item(ItemId::HEART)
            .item("item_shivas_guard"),
    ])
    .passive()
    .build();
    s.hero(pugna)
        .cast_on(Ab::NETHER_WARD, arena_east(150))
        .until_cast();
    s.advance(300.ms());

    let m_spell = s.checkpoint();
    s.hero(foe).cast(Ab::WARCRY).until_cast();
    s.advance(300.ms());
    s.observe_damage_since(m_spell, foe)
        .by_ability(Ab::NETHER_WARD)
        .assert_eq(69);

    let m_item = s.checkpoint();
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(300.ms());
    s.observe(foe)
        .item("item_shivas_guard")
        .cooldown
        .assert_in(Interval::data(
            "Shiva's Guard was used (27s cooldown)",
            26500.ms()..=27.s(),
        ));
    s.observe_damage_since(m_item, foe)
        .by_ability(Ab::NETHER_WARD)
        .assert_eq(0);
}

#[test]
fn pugna_life_drain_r1_ticks_every_quarter_second_for_40_ticks() {
    // Live Dota 7029: R1 Life Drain (150/s, tick_rate 0.25s, 10s) on L1 Sven (27% MR) reports one hit of 28 a
    // tick: nothing at +0.15s, 28 at +0.4s, 40 ticks = 1120 by +10.1s, and Sven falls 1400 -> 313.
    // A quarter of a second is 7.5 server ticks, so the beats fall 7 and 8 ticks apart.
    // Dota is wrong about the fraction: a beat is 37.5 * 0.73 = 27.375, of which its whole-numbered
    // health loses 28, 25 too many by the end. dotaoss reports 28, too, and takes 27.375.
    let (mut s, [pugna, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(6)
            .skills(&[(Ab::LIFE_DRAIN, 1)]),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(450)
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_vitality_booster"),
    ])
    .passive()
    .build();

    s.set_hp(foe, 1400);
    let m = s.checkpoint();
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, foe).until_cast();
    // Control: the first tick comes after 0.25s.
    s.advance(150.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LIFE_DRAIN)
        .assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::PUGNA_LIFE_DRAIN)
        .assert_true();

    s.advance(250.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LIFE_DRAIN)
        .assert_eq(28);
    s.advance(9700.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LIFE_DRAIN)
        .assert_eq(1120);
    s.observe(foe).hp.assert_in(Interval::data(
        "1400 - 40 * 27.375 (live - 40 * 28) + ~32.6 of 3x Vitality Booster Sven regen",
        312..=338,
    ));
}

#[test]
fn pugna_ally_life_drain_keeps_healing_while_pugna_sits_at_one_hp() {
    // R1 Life Drain on a damaged ally heals 37.5 a tick and costs Pugna the same as Magical self-damage that
    // cannot kill him. From 60 HP Pugna reaches 1 HP within the first second.
    // Live Dota 7029: Pugna stays at 1 HP and the ally keeps healing (+307 by +2.1s: 8 ticks + regen).
    // Ending the drain at 1 HP would give the ally +124 and then only regen (+127).
    let (mut s, [pugna, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::PUGNA)
            .level(6)
            .skills(&[(Ab::LIFE_DRAIN, 1)]),
        Seat::rad(HeroId::SVEN)
            .level(1)
            .offset(0, -240)
            .item("item_vitality_booster")
            .item("item_vitality_booster"),
        Seat::dire(HeroId::LION).level(1).east(1500),
    ])
    .passive()
    .build();

    s.set_hp(ally, 200);
    s.set_hp(pugna, 60);
    let a0 = s.observe(ally).hp;
    s.hero(pugna).cast_on(Ab::LIFE_DRAIN, ally).until_cast();
    s.advance(1100.ms());
    // Control: the self-damage leaves Pugna alive at 1 HP.
    s.observe(pugna).alive.assert_true();
    s.observe(pugna).hp.assert_eq(1);

    // Live Dota 7029: still draining a second later.
    s.advance(1.s());
    s.observe(pugna).hp.assert_eq(1);
    (s.observe(ally).hp - a0).assert_eq(307);
}
