//! Section D: D (Shard) — Warp Flare (`tinker_warp_grenade`).

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn warp_grenade_shard_mana_cd_damage_teleport_range_reduction_dispel_bkb_max_range_and_reflection()
{
    // Shard Warp Flare (Dota 7.42a build 7029):
    // Mana = 80, CD = 15s, cast_range = 700, speed = 1900 u/s, damage = 150 Magical,
    // warp_distance_factor = 0.6 (teleports target further away when closer, 0 at max range 700),
    // range_reduction = 40% for 3.0s, Basic dispel, dormant through BKB, Linken's/Lotus reflection!
    let (mut s, [tinker, lina]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(10)
            .shard()
            .item(ItemId::HEART),
        Seat::dire(HeroId::LINA)
            .east(250)
            .level(7)
            .learn(Ab::LAGUNA_BLADE, 1)
            .item(ItemId::LOTUS_ORB)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(tinker).set_vitals(None, Some(200));
    s.advance(100.ms());

    // 1. Close range (250u): 80 mana, 150 Magical (~105 on L7 Lina), teleports Lina away by 0.6*(700-250)=270u -> east(520)!
    let m1 = s.checkpoint();
    s.hero(tinker).cast_on(Ab::WARP_GRENADE, lina).until_cast();
    s.observe(tinker)
        .mana
        .assert_in(Interval::data("Warp Flare 80 mana cost", 118..=123));
    s.advance(0.45.s());
    s.observe(lina)
        .has_effect(Ef::TINKER_WARP_GRENADE)
        .assert_true();
    s.observe_damage_since(m1, lina)
        .by_ability(Ab::WARP_GRENADE)
        .assert_in(Interval::data(
            "Warp Flare 150 Magical on L7 Lina (~105)",
            100..=112,
        ));
    s.observe(lina).pos.assert_within(
        arena_east(520),
        Interval::data(
            "Warp Flare teleports Lina from east(250) to east(520) (+270u)",
            fx(0)..=fx(40),
        ),
    );

    // -40% cast range: rooted Lina at 600u (< 750 base Laguna range, > 450 reduced range) CANNOT cast Laguna Blade!
    s.hero(lina)
        .at(arena_east(600))
        .hold()
        .control(lina, ControlKind::Root, 2.5.s());
    s.advance(50.ms());
    let m_lag = s.checkpoint();
    s.hero(lina)
        .try_cast_on(Ab::LAGUNA_BLADE, tinker)
        .allow_rejected();
    s.advance(0.6.s());
    s.hero(lina).hold();
    s.observe_damage_since(m_lag, tinker)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_eq(0);

    // Basic dispel clears Warp Flare -> Lina at 600u CAN now cast Laguna Blade!
    s.hero(lina).dispel(false, false);
    s.advance(100.ms());
    s.observe(lina)
        .has_effect(Ef::TINKER_WARP_GRENADE)
        .assert_false();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, tinker).until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(m_lag, tinker)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_in(Interval::data(
            "After Basic dispel, Lina casts Laguna Blade at 600u",
            220..=290,
        ));

    // 2. At max cast range (700u): 0 teleport displacement!
    s.advance(2.5.s());
    s.hero(tinker).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(lina)
        .at(arena_east(700))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(tinker).cast_on(Ab::WARP_GRENADE, lina).until_cast();
    s.advance(0.55.s()); // 700u / 1900 = 0.37s flight
    s.observe(lina).pos.assert_within(
        arena_east(700),
        Interval::data(
            "Warp Flare at max range 700u causes ~0 displacement",
            fx(0)..=fx(25),
        ),
    );

    // 3. BKB blocks teleport, debuff stays dormant until short immunity ends!
    s.hero(lina).dispel(false, false).at(arena_east(250)).hold();
    s.hero(tinker).refresh_hero(true, true);
    s.hero(lina).spell_immune(0.9.s());
    s.hero(tinker).cast_on(Ab::WARP_GRENADE, lina).until_cast();
    s.advance(0.45.s());
    s.observe(lina).pos.assert_within(
        arena_east(250),
        Interval::data("Debuff immunity blocks Warp Flare teleport", fx(0)..=fx(15)),
    );
    s.advance(0.65.s()); // immunity expired -> Warp Flare debuff active!
    s.observe(lina)
        .has_effect(Ef::TINKER_WARP_GRENADE)
        .assert_true();

    // 4. Lotus Orb reflects Warp Flare, Linken's on Tinker absorbs reflection (0 dmg on Tinker)!
    s.advance(3.2.s());
    s.hero(tinker)
        .item(ItemId::LINKENS_SPHERE)
        .refresh_hero(true, true);
    s.hero(lina)
        .at(arena_east(250))
        .hold()
        .refresh_hero(true, true)
        .use_item_on(ItemId::LOTUS_ORB, lina)
        .until_cast();
    s.advance(100.ms());
    let m_lot = s.checkpoint();
    s.hero(tinker).cast_on(Ab::WARP_GRENADE, lina).until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(m_lot, tinker).assert_eq(0);
    s.observe(tinker)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's absorbs Lotus-reflected Warp Flare",
            4.s()..=14.s(),
        ));
}
