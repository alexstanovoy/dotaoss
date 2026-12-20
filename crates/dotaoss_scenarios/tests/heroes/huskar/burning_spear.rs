//! Burning Spear (W) ranks, 2% max HP cost, flat + 0.6% max HP DoT timeline, L15R/L25R talents, orb range, autocast, BKB, dispel, illusions (build 7029).

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

#[test]
fn burning_spear_rank_sweep_dot_timeline_l15r_l25r_and_undispellable() {
    // Build 7029: max_health_cost = 2% of Huskar's max HP,
    // burn_damage = 4/8/12/16 (+5 L15R -> 21) + 0.6% of target's max HP per second for 9s (+6s L25R -> 15s).
    // Undispellable by Basic or Strong Dispel!
    // Target: L1 Lion + 2 Hearts (let's use L1 Lion + Heart -> max_hp = 200 + 18*20 + 35*20 = 1260? Wait Heart gives +35 STR = 700 + 250? Check exact!):
    // Even cleaner: bare L1 Lion (max_hp = 560 -> 0.6% = 3.36/s) vs Lion + Heart (max_hp = 1560 -> 0.6% = 9.36/s).
    // Let's use L1 Lion + 1 Heart so Lion easily survives R4+L15R+L25R!
    let (mut s, [h, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR).level(25).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. R1 (4 + 0.6% max HP) vs R4 (16 + 0.6% max HP) over full 9s burn:
    // Use until_effect(HUSKAR_BURNING_SPEAR) so timer anchors at exact projectile impact (not 1st burn tick)!
    s.hero(h).learn(Ab::BURNING_SPEAR, 1);
    let m_r1 = s.checkpoint();
    s.hero(h)
        .cast_on(Ab::BURNING_SPEAR, foe)
        .until_effect(foe, Ef::HUSKAR_BURNING_SPEAR);
    s.hero(h).hold();
    s.observe(foe)
        .has_effect(Ef::HUSKAR_BURNING_SPEAR)
        .assert_true();
    // Undispellable by Strong Dispel!
    s.strong_dispel_debuffs(foe);
    s.observe(foe)
        .has_effect(Ef::HUSKAR_BURNING_SPEAR)
        .assert_true();
    // Read 1 (3.2s): ~3 ticks; Read 2 (8.5s): still burning; Read 3 (9.5s): expired!
    s.advance(3.2.s());
    s.observe_damage_since(m_r1, foe)
        .by(Ab::BURNING_SPEAR)
        .assert_in(Interval::data("Burning Spear R1 3.2s burn", 24..=42));
    s.advance(5.3.s());
    s.observe(foe)
        .has_effect(Ef::HUSKAR_BURNING_SPEAR)
        .assert_true();
    s.advance(1.s());
    s.observe(foe)
        .has_effect(Ef::HUSKAR_BURNING_SPEAR)
        .assert_false();

    // 2. R4 + L15R (+5 DPS -> 21 + 0.6% max HP) + L25R (+6s -> 15s duration):
    //    Still burning at 14.3s, expired at 15.5s!
    s.hero(h)
        .learn(Ab::BURNING_SPEAR, 3)
        .talent("special_bonus_unique_huskar_2")
        .talent("special_bonus_unique_huskar_5");
    s.hero(foe).set_pools(100, 100);
    let m_r4 = s.checkpoint();
    s.hero(h)
        .cast_on(Ab::BURNING_SPEAR, foe)
        .until_effect(foe, Ef::HUSKAR_BURNING_SPEAR);
    s.hero(h).hold();
    s.advance(14.3.s());
    s.observe(foe)
        .has_effect(Ef::HUSKAR_BURNING_SPEAR)
        .assert_true();
    s.advance(1.2.s());
    s.observe(foe)
        .has_effect(Ef::HUSKAR_BURNING_SPEAR)
        .assert_false();
    // 15 ticks * (21 + ~8.8) * 0.732 = ~330 dmg!
    s.observe_damage_since(m_r4, foe)
        .by(Ab::BURNING_SPEAR)
        .assert_in(Interval::data(
            "Burning Spear R4+L15R+L25R 15s total burn",
            300..=355,
        ));
}

#[test]
fn burning_spear_self_cost_mr_non_lethal_bkb_silence_and_illusions() {
    // 1. 2% max HP self-cost is Magical reduced by MR (~27 HP drop on L20 Huskar).
    // 2. Non-lethal at 10 HP.
    // 3. BKB: manual Burning Spear attaches & burns at 60% MR reduced damage!
    // 4. Silenced: autocast Burning Spear stops applying burn; Manta illusion applies 0 burn!
    let (mut s, [h, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(20)
            .skills(&[(Ab::BURNING_SPEAR, 4)])
            .items([ItemId::MANTA])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(350)
            .level(1)
            .items([ItemId::HEART, item("item_black_king_bar")])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. 2% of ~1920 max HP = 38.4 raw * ~0.732 MR = ~27 HP drop!
    let hp0 = s.observe(h).hp;
    s.hero(h)
        .cast_on(Ab::BURNING_SPEAR, foe)
        .until_effect(foe, Ef::HUSKAR_BURNING_SPEAR);
    s.hero(h).hold();
    (hp0 - s.observe(h).hp).assert_in(Interval::data(
        "Burning Spear 2% max HP MR-reduced self HP drop",
        22..=32,
    ));

    // 2. Non-lethal at 10 HP!
    s.set_hp(h, 10);
    s.hero(h)
        .cast_on(Ab::BURNING_SPEAR, foe)
        .until_effect(foe, Ef::HUSKAR_BURNING_SPEAR);
    s.hero(h).hold();
    s.observe(h).alive.assert_true();
    s.observe(h)
        .hp
        .assert_in(Interval::data("Burning Spear non-lethal floor", 1..=25));
    s.wait_effect_end(foe, Ef::HUSKAR_BURNING_SPEAR);

    // 3. BKB: manual Burning Spear attaches & burns through BKB at 60% MR reduced damage!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(h)
        .cast_on(Ab::BURNING_SPEAR, foe)
        .until_effect(foe, Ef::HUSKAR_BURNING_SPEAR);
    s.hero(h).hold();
    s.advance(2.2.s());
    s.observe_damage_since(m_bkb, foe)
        .by(Ab::BURNING_SPEAR)
        .assert_in(Interval::data(
            "Burning Spear BKB 60% MR burn over 2.2s",
            10..=26,
        ));
    s.wait_effect_end(foe, Ef::HUSKAR_BURNING_SPEAR);

    // 4. Autocast Burning Spear while Silenced deals 0 Burning Spear burn!
    s.hero(h).toggle_auto(Ab::BURNING_SPEAR);
    s.advance(50.ms());
    s.hero(foe).control(h, ControlKind::Silence, 3.s());
    let m_sil = s.checkpoint();
    s.hero(h).attack(foe).until_hit_on(foe);
    s.hero(h).hold();
    s.advance(1.5.s());
    s.observe_damage_since(m_sil, foe)
        .by(Ab::BURNING_SPEAR)
        .assert_eq(0);
    s.advance(1.6.s());

    // 5. Manta illusion with autocast enabled deals 0 Burning Spear burn!
    s.hero(h).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(h, 0);
    let ill1 = s.illusion(h, 1);
    s.hero(h).destroy(ill1);
    s.hero(h).at(arena_east(-350)).hold();
    s.unit(ill0).at(ARENA_WEST).hold();
    s.advance(100.ms());
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).hold();
    s.advance(1.5.s());
    s.observe_damage_since(m_ill, foe)
        .by(Ab::BURNING_SPEAR)
        .assert_eq(0);
}

#[test]
fn burning_spear_manual_cast_range_exceeds_base_attack_range_when_rooted() {
    // Huskar base attack_range = 400 (+48 hulls = 448), Burning Spear cast_range = 450 (+48 hulls = 498).
    // Root Huskar at ARENA_WEST so he cannot walk: at east(470), manual Burning Spear reaches while normal attack cannot!
    let (mut s, [h, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(10)
            .skills(&[(Ab::BURNING_SPEAR, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(470)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(h).root_self(5.s());
    // Normal attack at 470u while rooted cannot reach -> 0 attack damage!
    let m_atk = s.checkpoint();
    s.hero(h).attack(foe);
    s.advance(1.s());
    s.hero(h).hold();
    s.observe_damage_since(m_atk, foe).by_attack().assert_eq(0);

    // Manual Burning Spear at 470u while rooted reaches -> applies HUSKAR_BURNING_SPEAR!
    s.hero(h)
        .cast_on(Ab::BURNING_SPEAR, foe)
        .until_effect(foe, Ef::HUSKAR_BURNING_SPEAR);
    s.hero(h).hold();
    s.observe(foe)
        .has_effect(Ef::HUSKAR_BURNING_SPEAR)
        .assert_true();
}
