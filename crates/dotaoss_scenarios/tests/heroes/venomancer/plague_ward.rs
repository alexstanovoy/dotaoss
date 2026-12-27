//! Plague Ward (E) scenarios for Venomancer.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

#[test]
fn venomancer_plague_ward_cd_l20l_and_ward_sting_stacks_with_hero() {
    // Plague Ward R4:
    // cd: 5s (-2s L20L TalentSlot::of::<4>() -> 3s), mana: 30, cast range: 850,
    // Ward attacks apply VENOMANCER_POISON_STING_WARD (50% potency), stacking simultaneously with
    // Venomancer's own VENOMANCER_POISON_STING!
    let (mut s, [v, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(20)
            .learn(Ab::PLAGUE_WARD, 4),
        Seat::dire(HeroId::LION)
            .east(260)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Hero attacks Lion -> applies VENOMANCER_POISON_STING; R4 Plague Ward (5s CD) attacks Lion ->
    //    applies VENOMANCER_POISON_STING_WARD stacking simultaneously with hero Poison Sting!
    s.hero(v).attack(foe).until_hit_on(foe);
    s.hero(v).stop();
    s.observe(foe)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_true();

    s.hero(v)
        .cast_on(Ab::PLAGUE_WARD, offset(ARENA_WEST, 120, 150))
        .until_cast();
    s.observe(v)
        .ability(Ab::PLAGUE_WARD)
        .cooldown
        .assert_in(Interval::data("R4 Plague Ward 5s CD", 4.7.s()..=5.0.s()));
    s.wait_for_effect(foe, Ef::VENOMANCER_POISON_STING_WARD, 3.0.s());
    s.observe(foe)
        .has_effect(Ef::VENOMANCER_POISON_STING)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::VENOMANCER_POISON_STING_WARD)
        .assert_true();

    // 2. L20L (-2s CD -> 3s)!
    s.hero(v)
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true)
        .cast_on(Ab::PLAGUE_WARD, offset(ARENA_WEST, 120, -150))
        .until_cast();
    s.observe(v)
        .ability(Ab::PLAGUE_WARD)
        .cooldown
        .assert_in(Interval::data(
            "L20L -2s Plague Ward CD (3s)",
            2.7.s()..=3.0.s(),
        ));
}

#[test]
fn venomancer_plague_ward_uses_piercing_50_pct_hero_damage() {
    // Control: L25 Venomancer hero attack (Hero class, 100% vs Heroes) deals ~103 dmg to L1 Lion (3.0 armor -> 0.847).
    // L25L 2.5x R4 Plague Ward (100 base damage): deals 43 dmg (Piercing 50% vs Heroes: 100 * 0.50 * 0.847 = 42.4 -> 43)!
    let (mut s, [v, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(25)
            .learn(Ab::PLAGUE_WARD, 4)
            .talent(TalentSlot::of::<6>()),
        Seat::dire(HeroId::LION)
            .east(260)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: Venomancer hero attack deals ~103 Physical dmg to L1 Lion (121 avg * 0.847 = ~103)!
    let m_hero = s.checkpoint();
    s.hero(v).attack(foe).until_hit_on(foe);
    s.hero(v).stop();
    s.observe_damage_since(m_hero, foe)
        .total()
        .assert_in(Interval::data(
            "Control: L25 Venomancer Hero attack on L1 Lion (~103)",
            95..=112,
        ));

    // Dispel Lion, summon L25L 2.5x Plague Ward (100 base dmg), measure 1st Piercing hit (~43)!
    s.hero(foe).dispel(false, false).set_pools(100, 100);
    s.advance(100.ms());
    let m_ward = s.checkpoint();
    s.hero(v)
        .cast_on(Ab::PLAGUE_WARD, offset(ARENA_WEST, 180, 100))
        .until_cast();
    s.advance(0.9.s());
    s.observe_damage_since(m_ward, foe)
        .total()
        .assert_in(Interval::data(
            "L25L 2.5x Plague Ward Piercing 50% hit on L1 Lion (~43)",
            38..=48,
        ));
}

#[test]
fn venomancer_plague_ward_poison_sting_suppressed_by_owner_break() {
    // Control: Plague Ward attacks Lion while Venomancer is unbroken -> applies VENOMANCER_POISON_STING_WARD (true) in both engines.
    // Silver Edge Breaks Venomancer (broken=true) and Lion dispels -> Plague Ward keeps attacking Lion
    // (15..=90 dmg) WITHOUT applying VENOMANCER_POISON_STING_WARD on live Dota 7029 (false),
    // whereas dotaoss exempts Plague Wards (`!from_ward && broken(owner)`) -> true!
    let (mut s, [v, foe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(10)
            .learn(Ab::PLAGUE_WARD, 4),
        Seat::dire(HeroId::LION)
            .east(260)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::SILVER_EDGE),
    ])
    .passive()
    .build();

    // Control: unbroken Venomancer's Plague Ward applies VENOMANCER_POISON_STING_WARD!
    s.hero(v)
        .cast_on(Ab::PLAGUE_WARD, offset(ARENA_WEST, 120, 150))
        .until_cast();
    s.wait_for_effect(foe, Ef::VENOMANCER_POISON_STING_WARD, 3.0.s());
    s.observe(foe)
        .has_effect(Ef::VENOMANCER_POISON_STING_WARD)
        .assert_true();

    // Silver Edge Break Venomancer, dispel Lion -> Ward still attacks Lion, but Poison Sting is suppressed!
    s.hero(foe).at(arena_east(130)).hold();
    s.advance(100.ms());
    s.hero(foe).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(foe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(foe).attack(v).until_hit_on(v);
    s.hero(foe).stop();
    s.observe(v).broken.assert_true();
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    let m_brk = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(m_brk, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Plague Ward still attacks Lion while Venomancer is Broken: 2 ward hits",
            30..=40,
        ));
    s.observe(foe)
        .has_effect(Ef::VENOMANCER_POISON_STING_WARD)
        .assert_false();
}

#[test]
fn venomancer_plague_ward_magic_immunity_against_lina_dragon_slave() {
    // Check whether Plague Ward takes 0 Magical damage from Lina Dragon Slave (spell immune)
    // or 40% Magical damage (debuff immune). Control: Venomancer takes normal Magical damage.
    let (mut s, [v, lina]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(10)
            .learn(Ab::PLAGUE_WARD, 4)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .east(420)
            .level(10)
            .learn(Ab::DRAGON_SLAVE, 4),
    ])
    .passive()
    .build();

    s.hero(v)
        .cast_on(Ab::PLAGUE_WARD, offset(ARENA_WEST, 200, 0))
        .until_cast();
    let ward = s.summoned(v, Ab::PLAGUE_WARD, "npc_dota_venomancer_plague_ward", 0);
    s.observe_unit(ward).max_hp.assert_eq(450);

    let m = s.checkpoint();
    s.hero(lina)
        .cast_on(Ab::DRAGON_SLAVE, ARENA_WEST)
        .until_cast();
    s.advance(1.0.s());
    // Control: Dragon Slave hit Venomancer behind the ward (~173 post-MR).
    s.observe_damage_since(m, v)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_in(Interval::data(
            "Control: Dragon Slave hits Venomancer",
            168..=178,
        ));
    // Subject: check Plague Ward damage (0 if spell immune vs ~136 if 40% debuff immune).
    s.observe_damage_since(m, ward)
        .by_ability(Ab::DRAGON_SLAVE)
        .assert_eq(0);
}
