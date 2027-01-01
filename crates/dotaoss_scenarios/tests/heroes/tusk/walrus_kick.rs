//! Walrus Kick (Scepter, F) damage, knockback, vector targeting, landing AoE, BKB, creep CD, Linken's/Lotus, dispels.

use super::*;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Vec2, fixed};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, UnitHandle, arena_east,
    arena_offset,
};

#[test]
fn walrus_kick_scepter_damage_knockback_air_stun_cost_and_spell_amp() {
    // Requires Scepter: 550 Magical dmg (550 * 0.73 = 401.5 -> 401..=402), 1.0s air stun (stunned + phased),
    // 1200 push length, 40% slow (280 -> 168 MS), 100 mana, 12s CD.
    // L18 Tusk: INT = 18 + floor(17*1.8 = 30.6) = 48 -> max_mana = 75 + 48*12 = 651
    // (.scepter() grants Aghanim's Blessing with 0 bonus stats).
    let (mut s, [t, foe]) = duel(
        me().level(18).scepter(),
        target_pudge(150).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    let mark = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::WALRUS_KICK, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_KICK_AIR);
    s.observe(t).mana.assert_eq(651 - 100);
    s.observe(t)
        .ability(Ab::WALRUS_KICK)
        .cooldown
        .assert_eq(12.s());
    s.observe(foe).stunned.assert_true();
    s.observe(foe).phased.assert_true();
    s.observe(foe).move_speed.assert_eq(fixed!(168));

    s.wait_effect_end(foe, Ef::TUSK_WALRUS_KICK_AIR);
    s.observe(foe).stunned.assert_false();
    // Target is pushed exactly 1200u from its starting spot (arena_east(150)).
    s.observe(foe)
        .pos
        .assert_outside(arena_east(150), fixed!(1100));
    s.observe(foe).pos.assert_within(
        arena_east(150),
        Interval::data("1200 push_length", fixed!(0)..=fixed!(1260)),
    );
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::WALRUS_KICK)
        .assert_in(Interval::data("550 * 0.73 = 401.5", 401..=402));

    // Kaya (+6% spell amp): 550 * 1.06 * 0.73 = 425.59 -> 425..=426.
    s.hero(t).item("item_kaya").refresh();
    s.hero(foe).at(arena_east(150)).refresh();
    let mark_amp = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::WALRUS_KICK, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_KICK_AIR);
    s.wait_effect_end(foe, Ef::TUSK_WALRUS_KICK_AIR);
    s.observe_damage_since(mark_amp, foe)
        .by_ability(Ab::WALRUS_KICK)
        .assert_in(Interval::data("550 * 1.06 * 0.73 = 425.59", 425..=426));
}

/// Live Dota 7.42a (build 7029): Walrus Kick's 40% slow is already on while airborne (`ms == 168`,
/// `walrus_kick_scepter_damage_knockback_air_stun_cost_and_spell_amp`) and lasts 2.0s AFTER the
/// 1.0s air stun, i.e. `air_time + slow_duration = 3.0s` from the kick (still active at 2.3s, gone
/// by 3.3s). `dotaoss` lays it at cast for `slow_duration` only (`systems/tusk.rs:326, 343`),
/// expiring at 2.0s.
#[test]
fn walrus_kick_slow_lasts_2s_after_landing_and_basic_dispel_removes_slow() {
    // Live Dota 7.42a (build 7029): Walrus Kick's 40% slow lasts 2.0s AFTER landing (~3.0s from kick),
    // so at 2.3s after kick the slow is still active (ms == 168), and expires by 3.3s.
    let (mut s, [t, foe]) = duel(
        me().level(18).scepter(),
        target_pudge(150).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    s.hero(t)
        .cast_on(Ab::WALRUS_KICK, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_KICK_AIR);
    s.advance(2.3.s());
    s.observe(foe)
        .has_effect(Ef::TUSK_WALRUS_KICK_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fixed!(168));
    s.advance(1.0.s());
    s.observe(foe)
        .has_effect(Ef::TUSK_WALRUS_KICK_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(280));
}

#[test]
fn walrus_kick_basic_dispel_removes_slow_and_cast_point_cancel() {
    let (mut s, [t, foe]) = duel(
        me().level(18).scepter(),
        target_pudge(150).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    // Cast-point cancel (0.2s) spends 0 mana and 0 CD.
    let _ = s.hero(t).cast_on(Ab::WALRUS_KICK, foe);
    s.advance(66.ms());
    s.hero(t).stop();
    s.advance(250.ms());
    s.observe(t).mana.assert_eq(651);
    s.observe(t)
        .ability(Ab::WALRUS_KICK)
        .cooldown
        .assert_eq(0.s());

    // After landing, Basic Dispel removes the 40% slow.
    s.hero(t)
        .cast_on(Ab::WALRUS_KICK, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_KICK_AIR);
    s.wait_effect_end(foe, Ef::TUSK_WALRUS_KICK_AIR);
    s.observe(foe)
        .has_effect(Ef::TUSK_WALRUS_KICK_SLOW)
        .assert_true();
    s.basic_dispel_debuffs(foe);
    s.observe(foe)
        .has_effect(Ef::TUSK_WALRUS_KICK_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(280));
}

#[test]
fn walrus_kick_pierces_bkb_air_stun_slow_knockback_and_bkb_reduces_magic_damage() {
    // Pierces BKB for air stun, knockback, and 40% slow (ms == 168), while BKB +60% MR
    // still reduces Walrus Kick's Magical damage: 550 * 0.73 * 0.40 = 160.6 -> 160..=161.
    let (mut s, [t, foe]) = duel(
        me().level(18).scepter(),
        target_pudge(150).items([
            "item_vitality_booster",
            "item_vitality_booster",
            "item_black_king_bar",
        ]),
    );
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let mark = s.checkpoint();
    s.hero(t)
        .cast_on(Ab::WALRUS_KICK, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_KICK_AIR);
    s.observe(foe).stunned.assert_true();
    s.observe(foe).move_speed.assert_eq(fixed!(168));
    s.wait_effect_end(foe, Ef::TUSK_WALRUS_KICK_AIR);
    s.observe(foe)
        .pos
        .assert_outside(arena_east(150), fixed!(1100));
    s.observe(foe).pos.assert_within(
        arena_east(150),
        Interval::data("1200 push through BKB", fixed!(0)..=fixed!(1260)),
    );
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::WALRUS_KICK)
        .assert_in(Interval::data("550 * 0.73 * 0.40 = 160.6", 160..=161));
}

#[test]
fn walrus_kick_vector_targeting_and_landing_aoe_damage() {
    // Vector-target toward (-609, 930) (aligned with Dota map origin so both DotaOSS and VScript
    // land kicked Pudge at (-609, 930)): bystander Sven within 250 search_radius takes 550 * 0.73 = 401..=402
    // landing AoE damage, while kicked Pudge takes single 401..=402 hit (no double hit).
    let land_spot = arena_offset(-608, 920);
    let (mut s, [t, kicked, bystander]) = arena_passive([
        me().level(18).scepter(),
        target_pudge(150).items(["item_vitality_booster", "item_vitality_booster"]),
        Seat::dire(Hero::SVEN)
            .at(land_spot)
            .passive()
            .item("item_vitality_booster"),
    ]);
    let mark = s.checkpoint();
    s.hero(t)
        .cast_vector(Ab::WALRUS_KICK, kicked, land_spot)
        .until_effect(kicked, Ef::TUSK_WALRUS_KICK_AIR);
    s.wait_effect_end(kicked, Ef::TUSK_WALRUS_KICK_AIR);
    s.advance(100.ms());
    s.observe(kicked).pos.assert_within(
        land_spot,
        Interval::data("vector-kicked 1200u to land_spot", fixed!(0)..=fixed!(80)),
    );
    s.observe_damage_since(mark, kicked)
        .by_ability(Ab::WALRUS_KICK)
        .assert_in(Interval::data(
            "single 550 * 0.73 = 401.5 hit on kicked target",
            401..=402,
        ));
    s.observe_damage_since(mark, bystander)
        .by_ability(Ab::WALRUS_KICK)
        .assert_in(Interval::data(
            "landing AoE 550 * 0.73 = 401.5 on bystander",
            401..=402,
        ));
}

#[test]
fn walrus_kick_landing_aoe_also_damages_creeps() {
    // The 7029 tooltip says the landing deals damage to "all heroes within 250", yet a lane creep
    // ~117u from the landing spot takes the full 550 (0% MR). Same vector alignment as
    // `walrus_kick_vector_targeting_and_landing_aoe_damage`.
    let land_spot = arena_offset(-608, 920);
    let (mut s, [t, kicked]) = duel(
        me().level(18).scepter(),
        target_pudge(150).items(["item_vitality_booster", "item_vitality_booster"]),
    );
    let creep = s.spawn_demo_melee_creep(t, Team::Dire, arena_offset(-508, 980));
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(t)
        .cast_vector(Ab::WALRUS_KICK, kicked, land_spot)
        .until_effect(kicked, Ef::TUSK_WALRUS_KICK_AIR);
    s.wait_effect_end(kicked, Ef::TUSK_WALRUS_KICK_AIR);
    s.advance(100.ms());
    s.observe(kicked).pos.assert_within(
        land_spot,
        Interval::data("vector-kicked 1200u to land_spot", fixed!(0)..=fixed!(80)),
    );
    s.observe_damage_since(mark, creep)
        .by_ability(Ab::WALRUS_KICK)
        .assert_eq(550);
}

#[test]
fn walrus_kick_creep_halves_cooldown_and_stacks_with_octarine() {
    // Kicking a creep halves 12s CD by 50% -> 6.0s; Octarine (-20% CDR) -> 9.6s hero, 4.8s creep.
    let (mut s, [t, foe]) = duel(me().level(18).scepter(), target_pudge(1500));
    let creep = s.spawn_demo_melee_creep(t, Team::Dire, arena_east(120));
    s.advance(33.ms());
    s.hero(t).cast_on(Ab::WALRUS_KICK, creep).until_cast();
    s.observe(t)
        .ability(Ab::WALRUS_KICK)
        .cooldown
        .assert_eq(6.0.s());

    s.hero(t).item("item_octarine_core").refresh();
    s.hero(foe).at(arena_east(150));
    s.hero(t).cast_on(Ab::WALRUS_KICK, foe).until_cast();
    s.observe(t)
        .ability(Ab::WALRUS_KICK)
        .cooldown
        .assert_in(Interval::data("12 * 0.8 = 9.6s", 9550.ms()..=9620.ms()));

    s.hero(t).refresh();
    let creep2 = s.spawn_demo_melee_creep(t, Team::Dire, arena_east(120));
    s.advance(33.ms());
    s.hero(t).cast_on(Ab::WALRUS_KICK, creep2).until_cast();
    s.observe(t)
        .ability(Ab::WALRUS_KICK)
        .cooldown
        .assert_in(Interval::data("6 * 0.8 = 4.8s", 4750.ms()..=4820.ms()));
}

#[test]
fn walrus_kick_linkens_blocks_and_lotus_reflects_opposite_direction() {
    // Linken's Sphere blocks Walrus Kick completely.
    let (mut s, [t, foe]) = duel(
        me().level(18).scepter(),
        target_pudge(150).item("item_sphere"),
    );
    let mark = s.checkpoint();
    s.hero(t).cast_on(Ab::WALRUS_KICK, foe).until_cast();
    s.advance(200.ms());
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "14 s less the 0.2 s since",
            13.7.s()..=14.s(),
        ));
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::WALRUS_KICK)
        .assert_eq(0);
    s.observe(foe).stunned.assert_false();

    // Lotus Orb reflects Walrus Kick once in the opposite direction: Tusk kicked west, Pudge kicked east.
    let (mut s2, [t2, foe2]) = duel(
        me().level(18).scepter(),
        target_pudge(150)
            .level(18)
            .items(["item_vitality_booster", "item_lotus_orb"]),
    );
    s2.hero(foe2)
        .use_item_on("item_lotus_orb", foe2)
        .until_cast();
    let mark2 = s2.checkpoint();
    s2.hero(t2)
        .cast_on(Ab::WALRUS_KICK, foe2)
        .until_effect(foe2, Ef::TUSK_WALRUS_KICK_AIR);
    s2.wait_effect_end(foe2, Ef::TUSK_WALRUS_KICK_AIR);
    s2.observe(t2).pos.assert_outside(ARENA_WEST, fixed!(1100));
    s2.observe(foe2)
        .pos
        .assert_outside(arena_east(150), fixed!(1100));
    s2.observe_damage_since(mark2, t2)
        .by_ability(Ab::WALRUS_KICK)
        .assert_eq(380);
    s2.observe_damage_since(mark2, foe2)
        .by_ability(Ab::WALRUS_KICK)
        .assert_eq(381);
}

#[test]
fn walrus_kick_accepts_vector_target_with_scepter() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [tusk, axe]) = arena_all([
        Seat::rad(HeroId::TUSK)
            .at(ARENA)
            .level(18)
            .max_abilities()
            .scepter()
            .refresh(),
        Seat::dire(HeroId::AXE).at(east(150)),
    ]);
    let north = s.view(axe).pos + Vec2::from_ints(0, 400);
    s.hero(tusk)
        .cast_vector(AbilityId::WALRUS_KICK, axe, north)
        .until_cast_within(2.s());
}

/// A hero of the Radiant that does only what it is ordered to.
fn quiet_rad(hero: HeroId) -> SeatSpec {
    Seat::rad(hero).held().no_auto_attack()
}

/// A hero of the Dire that does only what it is ordered to.
fn quiet_dire(hero: HeroId) -> SeatSpec {
    Seat::dire(hero).held().no_auto_attack()
}

/// Status Resistance shortens no flight: a kicked hero is stunned for the whole second.
#[test]
#[ignore = "pv3 RED: Status Resistance does not shorten the flight of Walrus Kick (live 1 s at 50%; dotaoss 0.5 s)"]
fn walrus_kick_keeps_a_status_resistant_hero_in_the_air_for_a_second() {
    let (mut s, [tusk, foe]) = TestServer::arena([
        quiet_rad(HeroId::TUSK).level(18).scepter(),
        quiet_dire(HeroId::PUDGE)
            .level(18)
            .east(150)
            .item(ItemId::HEART),
    ])
    .build();
    s.set_status_resist(foe, 5_000, 30.s());
    s.hero(tusk)
        .cast_on(Ab::WALRUS_KICK, foe)
        .until_effect(foe, Ef::TUSK_WALRUS_KICK_AIR);
    s.advance(800.ms());
    s.observe(foe)
        .has_effect(Ef::TUSK_WALRUS_KICK_AIR)
        .assert_true();
}

/// Summons the Spirit Bear of `druid` and stands it at `at`.
fn spirit_bear(s: &mut TestServer, druid: SeatHandle, at: Vec2) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(at).hold();
    bear
}

/// Kicking a Spirit Bear costs the whole cooldown, as kicking a hero does.
#[test]
#[ignore = "pv3 RED: a kick at a Spirit Bear costs the whole 12 s (dotaoss 6 s)"]
fn walrus_kick_on_a_spirit_bear_is_not_refunded_like_a_creep() {
    let (mut s, [tusk, druid]) = TestServer::arena([
        quiet_rad(HeroId::TUSK).level(18).scepter(),
        quiet_dire(HeroId::LONE_DRUID).level(7).east(1100),
    ])
    .build();
    let bear = spirit_bear(&mut s, druid, arena_east(150));
    s.hero(tusk).cast_on(Ab::WALRUS_KICK, bear).until_cast();
    s.observe(tusk)
        .ability(Ab::WALRUS_KICK)
        .cooldown
        .assert_in(Interval::data("12 s", 11.8.s()..=12.s()));
}

/// A kick hurts Roshan and leaves him where he stands.
#[test]
fn walrus_kick_does_not_move_roshan() {
    let (mut s, [tusk, _foe]) = TestServer::arena([
        quiet_rad(HeroId::TUSK)
            .level(18)
            .scepter()
            .items([ItemId::HEART; 4]),
        quiet_dire(HeroId::AXE).east(1500),
    ])
    .build();
    let (roshan, at) = s.find_roshan_in_pit(tusk);
    let mark = s.checkpoint();
    // The first kick takes his spell block.
    for _ in 0..2 {
        s.hero(tusk)
            .refresh_hero(true, true)
            .cast_on(Ab::WALRUS_KICK, roshan)
            .until_cast();
        s.advance(1.2.s());
    }
    s.observe_damage_since(mark, roshan)
        .by(Ab::WALRUS_KICK)
        .assert_gt(200);
    s.observe(roshan).pos.assert_within(
        at,
        Interval::data(
            "steps of his own",
            dotaoss_proto::Fixed::ZERO..=dotaoss_proto::Fixed::from_int(250),
        ),
    );
}
