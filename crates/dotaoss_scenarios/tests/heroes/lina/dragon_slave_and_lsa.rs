//! Dragon Slave (Q) and Light Strike Array (W) scenarios for Lina.

use dotaoss_proto::{AbilityId as Ab, DamageKind, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{lina_passive_vs_axe, lina_vs_axe, use_bkb};

#[test]
fn lina_dragon_slave_all_ranks_mana_cd_damage_l10l_gleipnir_and_bkb() {
    // Dragon Slave R1..R4:
    // mana: 90/100/110/120, cd: 11/10/9/8 (-3s L10L TalentSlot::of::<0>() -> 5s),
    // damage: 65/125/185/245 Magical, width: 275 -> 200 (+60 Gleipnir), distance: 1075.
    // L10 Lina INT = 28 + 9*4 = 64 -> max_mana = 75 + 64*12 = 843.
    // L1 Axe (18 INT -> 27.25% MR -> 0.7275): 47..48, 91, 135, 178..179.
    let (mut s, [lina, foe]) = lina_vs_axe(10, &[], 400);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(lina).max_mana.assert_eq(843);

    for (mana, cd_s, exp_dmg) in [
        (90i32, 11u64, 47i32),
        (100, 10, 91),
        (110, 9, 135),
        (120, 8, 178),
    ] {
        s.hero(lina)
            .learn(Ab::DRAGON_SLAVE, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(lina)
            .cast_on(Ab::DRAGON_SLAVE, arena_east(400))
            .until_cast();
        s.observe(lina).mana.assert_in(Interval::data(
            "Dragon Slave mana remaining from 843",
            (843 - mana)..=(843 - mana + 5),
        ));
        s.observe(lina)
            .ability(Ab::DRAGON_SLAVE)
            .cooldown
            .assert_in(Interval::data(
                "Dragon Slave rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
        s.advance(0.6.s());
        s.observe_damage_since(m, foe)
            .by_ability(Ab::DRAGON_SLAVE)
            .assert_in(Interval::data(
                "Dragon Slave rank Magical damage",
                (exp_dmg - 2)..=(exp_dmg + 3),
            ));
    }

    // L10L TalentSlot::of::<0>(): -3s CD (8s -> 5s), and BKB takes reduced Magical damage (~71..72)!
    s.hero(lina)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(400))
        .until_cast();
    s.observe(lina)
        .ability(Ab::DRAGON_SLAVE)
        .cooldown
        .assert_in(Interval::data(
            "L10L -3s Dragon Slave CD (5s)",
            4.7.s()..=5.0.s(),
        ));
    s.advance(0.6.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Dragon Slave R4 vs BKB 60% MR (~71..72)",
            69..=74,
        ));
    let _ = HeroId::LINA;
}

#[test]
fn lina_dragon_slave_unit_target_ignores_linkens_and_lotus() {
    // Dragon Slave has UNIT_TARGET | POINT behavior, yet ignores both Linken's Sphere and Lotus Orb!
    // Axe has Linken's (+16 INT) + Heart -> 34 INT -> 29.25% MR (0.7075) -> 245 * 0.7075 = ~173..174.
    let (mut s, [lina, foe]) = lina_passive_vs_axe(10, &[(Ab::DRAGON_SLAVE, 4)], 400);
    s.hero(foe)
        .item(ItemId::LINKENS_SPHERE)
        .item(ItemId::LOTUS_ORB)
        .item(ItemId::HEART);
    s.advance(100.ms());

    // 1. Unit-target Dragon Slave ignores Linken's Sphere (CD stays 0, full damage ~173..174).
    let m_link = s.checkpoint();
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, foe).until_cast();
    s.advance(0.6.s());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.ms());
    s.observe_damage_since(m_link, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Dragon Slave ignores Linken's (~173..174)",
            171..=177,
        ));

    // 2. Unit-target Dragon Slave is NOT reflected by Lotus Orb!
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_lot = s.checkpoint();
    s.hero(lina).cast_on(Ab::DRAGON_SLAVE, foe).until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(m_lot, lina)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_eq(0);
}

#[test]
fn lina_dragon_slave_kaya_drop_mid_flight_is_dynamic() {
    // L10 Lina max_mana = 843 (+192 Kaya = 1035). At 900u (speed 1200 -> 0.75s flight):
    // with Kaya (+6%): ~189; bare after dropping Kaya mid-flight: ~178..179.
    let (mut s, [lina, foe]) = lina_passive_vs_axe(10, &[(Ab::DRAGON_SLAVE, 4)], 900);
    s.hero(lina).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(lina).max_mana.assert_eq(1035);

    // Positive control: keeping Kaya amplifies Dragon Slave to ~189 in both engines!
    let m_ctrl = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(900))
        .until_cast();
    s.advance(1.0.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Control: Dragon Slave R4 with Kaya (+6% -> ~189)",
            187..=192,
        ));

    // Drop Kaya mid-flight -> live evaluates amp dynamically at impact (~178..179).
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(900))
        .until_cast();
    s.hero(lina)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(0.4.s());
    s.observe(lina).max_mana.assert_eq(843);
    s.advance(0.6.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Dragon Slave after dropping Kaya mid-flight (live ~179)",
            176..=181,
        ));
}

#[test]
fn lina_light_strike_array_all_ranks_mana_cd_delay_stun_and_talents() {
    // Light Strike Array R1..R4:
    // mana: 100/110/120/130, cd: 13/11/9/7, cast_range: 700 (+100 L10R TalentSlot::of::<1>() -> 800),
    // aoe: 250 (+60 Gleipnir = 310), delay: 0.5s, stun: 1.2/1.6/2.0/2.4s,
    // damage: 80/125/170/215 (+110 L15L TalentSlot::of::<2>() -> 325).
    // L15 Lina INT = 28 + 14*4 = 84 -> max_mana = 75 + 84*12 = 1083.
    // L1 Axe (18 INT -> 27.25% MR -> 0.7275): 58..59, 91, 124, 156..157; L15L 325 -> 236..237.
    let (mut s, [lina, foe]) = lina_passive_vs_axe(15, &[], 350);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(lina).max_mana.assert_eq(1083);

    for (mana, cd_s, exp_dmg, stun_ms) in [
        (100i32, 13u64, 58i32, 1200u64),
        (110, 11, 91, 1600),
        (120, 9, 124, 2000),
        (130, 7, 156, 2400),
    ] {
        s.hero(lina)
            .learn(Ab::LIGHT_STRIKE_ARRAY, 1)
            .refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(lina)
            .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(350))
            .until_cast();
        s.observe(lina).mana.assert_in(Interval::data(
            "LSA mana remaining from 1083",
            (1083 - mana)..=(1083 - mana + 5),
        ));
        s.observe(lina)
            .ability(Ab::LIGHT_STRIKE_ARRAY)
            .cooldown
            .assert_in(Interval::data(
                "LSA rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));

        // Mid-delay (t=0.25s < 0.50s): no damage or stun yet!
        s.advance(250.ms());
        s.observe(foe).stunned.assert_false();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::LIGHT_STRIKE_ARRAY)
            .assert_eq(0);

        // Post-impact (t=0.65s): damaged & stunned!
        s.advance(400.ms());
        s.observe(foe).stunned.assert_true();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::LIGHT_STRIKE_ARRAY)
            .assert_in(Interval::data(
                "LSA rank Magical damage",
                (exp_dmg - 2)..=(exp_dmg + 3),
            ));

        // Verify stun duration: still stunned at stun_ms - 300ms, unstunned at stun_ms + 300ms!
        s.advance((stun_ms - 450).ms());
        s.observe(foe).stunned.assert_true();
        s.advance(650.ms());
        s.observe(foe).stunned.assert_false();
    }

    // L10R (+100 cast range: 700 -> 800) & L15L (+110 dmg: 215 -> 325 -> ~236..237):
    s.hero(lina)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(760)).hold().set_pools(100, 100);
    s.advance(100.ms());
    let m_tal = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(760))
        .until_cast();
    s.observe(lina).pos.assert_eq(ARENA_WEST);
    s.advance(0.65.s());
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_in(Interval::data(
            "L15L +110 LSA damage (~236..237)",
            233..=240,
        ));
}

#[test]
fn lina_light_strike_array_gleipnir_bkb_dispels_and_death() {
    // 1. Gleipnir widens LSA AoE from 250 (+24 hull = 274) to 310 (+24 = 334): test at 300u!
    // 2. BKB takes reduced Magical dmg (~62..63) without stun; Strong Dispel clears stun while Basic does NOT.
    // 3. Lina dying during 0.5s delay leaves LSA detonating!
    let (mut s, [lina, foe]) = lina_vs_axe(10, &[(Ab::LIGHT_STRIKE_ARRAY, 4)], 300);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    // 1. Bare 250u AoE misses Axe at 300u from ARENA_WEST; Gleipnir (+60 -> 310u) hits!
    let m0 = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, ARENA_WEST)
        .until_cast();
    s.advance(0.65.s());
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_eq(0);

    s.hero(lina).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, ARENA_WEST)
        .until_cast();
    s.advance(0.65.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_in(Interval::data(
            "Gleipnir 310u LSA hits at 300u (~156..157)",
            153..=159,
        ));

    // Basic dispel does NOT remove LSA stun; Strong Dispel DOES!
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_true();
    s.hero(foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe).stunned.assert_false();

    // 2. BKB: takes reduced Magical damage (~62..63) without stun!
    s.hero(lina).refresh_hero(true, true);
    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(300))
        .until_cast();
    s.advance(0.65.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_in(Interval::data("LSA R4 vs BKB 60% MR (~62..63)", 60..=65));

    // 3. Lina dies during 0.5s LSA delay: LSA STILL detonates on foe!
    s.advance(9.5.s());
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m_dead = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(300))
        .until_cast();
    s.set_hp(lina, 10);
    s.hit(foe, lina, 500, DamageKind::Pure);
    s.wait_death(lina);
    s.advance(0.65.s());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_dead, foe)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_in(Interval::data(
            "LSA still detonates after Lina dies (~156)",
            153..=159,
        ));
}

#[test]
fn lina_light_strike_array_kaya_drop_mid_delay_is_dynamic() {
    // L10 Lina max_mana = 843 (+192 Kaya = 1035). R4 LSA (215): with Kaya (+6%) ~166, bare ~156..157.
    let (mut s, [lina, foe]) = lina_passive_vs_axe(10, &[(Ab::LIGHT_STRIKE_ARRAY, 4)], 300);
    s.hero(lina).item(ItemId::KAYA);
    s.hero(foe).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());
    s.observe(lina).max_mana.assert_eq(1035);

    // Positive control: keeping Kaya amplifies LSA to ~166 in both engines!
    let m_ctrl = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(300))
        .until_cast();
    s.advance(0.7.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_in(Interval::data(
            "Control: LSA R4 with Kaya (+6% -> ~166)",
            163..=168,
        ));

    // Wait stun out, refresh, drop Kaya mid-delay -> live ~157 dynamic.
    s.advance(2.4.s());
    s.hero(lina).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::LIGHT_STRIKE_ARRAY, arena_east(300))
        .until_cast();
    s.hero(lina)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(0.35.s());
    s.observe(lina).max_mana.assert_eq(843);
    s.advance(0.35.s());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::LIGHT_STRIKE_ARRAY)
        .assert_in(Interval::data(
            "LSA after dropping Kaya mid-delay (live ~157)",
            154..=159,
        ));
}

/// One wave passes a foe 500 units out and another 1000 units out. Live 7029 hits the second 10 ticks
/// after the first, 1500 units a second for all the 1200 its KV names; a wave of 1200 needs 13.
#[test]
#[ignore = "pv3 RED: Dragon Slave flies too slowly: 0.53 s after the cast live has dealt 178 to a foe 1000 units away, dotaoss 0 (it lands at 0.63 s)"]
fn lina_dragon_slave_reaches_a_foe_1000_units_away_in_half_a_second() {
    let (mut s, [lina, near, far]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(10)
            .learn(Ab::DRAGON_SLAVE, 4)
            .passive(),
        Seat::dire(HeroId::AXE).east(500).passive(),
        Seat::dire(HeroId::AXE).east(1000).passive(),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(900))
        .until_cast();
    s.advance(533.ms());
    for foe in [near, far] {
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::DRAGON_SLAVE)
            .assert_in(Interval::data("R4: 245 at 27.25% resistance", 178..=179));
    }
}
