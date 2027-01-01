//! Heavenly Jump (E) rank sweep, hop, slow, talents, charges, disjoint, root/leash, and dispel tests.

use super::*;
use dotaoss_proto::{AbilityId as Ab, ControlKind, CreepTier, HeroId, Team, UnitKind, Vec2, fixed};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_offset,
};

#[test]
fn heavenly_jump_rank_sweep_damage_hop_distance_mana_and_cooldown() {
    // Ranks 1..4: damage 25/50/75/100 (0% MR creep), hop_distance 375/450/525/600 over 0.5s,
    // cooldown 26/22/18/14s, mana 50/60/70/80. L10 Zeus max_mana = 699.
    let (mut s, [z, _foe]) = duel(me().level(10), target_pudge(1500));
    let creep = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(300));
    s.advance(33.ms());

    for (expected_dmg, expected_hop, expected_cd, expected_mana) in [
        (25, 375, 26.s(), 50),
        (50, 450, 22.s(), 60),
        (75, 525, 18.s(), 70),
        (100, 600, 14.s(), 80),
    ] {
        s.hero(z)
            .at(ARENA_WEST)
            .face_toward(arena_east(500))
            .learn(Ab::HEAVENLY_JUMP, 1)
            .refresh();
        s.set_hp(creep, 550);
        let mark = s.checkpoint();
        s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
        s.observe(z).mana.assert_eq(699 - expected_mana);
        // Heavenly Jump is IMMEDIATE (0.0s cast point), so cooldown starts before the 1..3-tick
        // checkpoint advance in Dota VScript (<= 0.12s elapsed).
        s.observe(z)
            .ability(Ab::HEAVENLY_JUMP)
            .cooldown
            .assert_in(Interval::data(
                "IMMEDIATE cast cooldown (0..=0.12s elapsed before checkpoint)",
                (expected_cd - 120.ms())..=expected_cd,
            ));
        // Wait for 0.5s hop + shock landing, then verify both landing position and shock damage.
        s.advance(550.ms());
        s.observe_damage_since(mark, creep)
            .by_ability(Ab::HEAVENLY_JUMP)
            .assert_eq(expected_dmg);
        s.observe(z).pos.assert_within(
            arena_east(expected_hop),
            Interval::data("hop landing tolerance", fixed!(0)..=fixed!(24)),
        );
    }
}

#[test]
fn heavenly_jump_shock_range_boundary_hero_priority_and_l10_extra_target() {
    // R1 shock range = 700, R4 = 1000. Without L10R (`special_bonus_unique_zeus`, +1 target),
    // shocks only nearest hero over closer creep. With L10R, shocks both hero and creep.
    let (mut s, [z, foe]) = duel(
        me().level(10).learn(Ab::HEAVENLY_JUMP, 1),
        target_pudge(850),
    );
    // Face west so Zeus hops away from foe (at 850 > 700 R1 range).
    s.hero(z).face_toward(arena_east(-500));
    let mark0 = s.checkpoint();
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.advance(550.ms());
    s.observe_damage_since(mark0, foe)
        .by_ability(Ab::HEAVENLY_JUMP)
        .assert_eq(0);

    // At R4 (range 1000), foe at 850 IS hit, while closer creep at 300 is NOT (hero priority, 1 target).
    let creep = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(300));
    s.advance(33.ms());
    s.hero(z)
        .at(ARENA_WEST)
        .face_toward(arena_east(500))
        .learn(Ab::HEAVENLY_JUMP, 3) // 1 + 3 = rank 4
        .refresh();
    let mark1 = s.checkpoint();
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.advance(550.ms());
    s.observe_damage_since(mark1, foe)
        .by_ability(Ab::HEAVENLY_JUMP)
        .assert_eq(73);
    s.observe_damage_since(mark1, creep)
        .by_ability(Ab::HEAVENLY_JUMP)
        .assert_eq(0);

    // With L10R (`special_bonus_unique_zeus`, +1 target): hits BOTH foe and creep.
    s.hero(z)
        .at(ARENA_WEST)
        .face_toward(arena_east(500))
        .talent("special_bonus_unique_zeus")
        .refresh();
    s.set_hp(creep, 550);
    let mark2 = s.checkpoint();
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.advance(550.ms());
    s.observe_damage_since(mark2, foe)
        .by_ability(Ab::HEAVENLY_JUMP)
        .assert_eq(73);
    s.observe_damage_since(mark2, creep)
        .by_ability(Ab::HEAVENLY_JUMP)
        .assert_eq(100);
}

#[test]
fn heavenly_jump_slow_magnitude_floor_basic_dispel_and_status_resist() {
    // 80% MS slow for 1.4s: Sven (325 MS) -> max(100, 325 * 0.2) = 100 MS floor.
    let (mut s, [z, foe]) = duel(me().level(7).learn(Ab::HEAVENLY_JUMP, 4), target_sven(400));
    s.hero(z)
        .cast(Ab::HEAVENLY_JUMP)
        .until_effect(foe, Ef::ZEUS_STATIC_FIELD_SLOW);
    s.observe(foe).move_speed.assert_eq(fixed!(100));

    // Basic Dispel removes the slow immediately.
    s.basic_dispel_debuffs(foe);
    s.observe(foe)
        .has_effect(Ef::ZEUS_STATIC_FIELD_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fixed!(325));

    // Without dispel, slow lasts 1.4s (still active at 1.0s, expired by 1.6s).
    s.advance(600.ms());
    s.hero(z).at(ARENA_WEST).refresh();
    s.hero(z)
        .cast(Ab::HEAVENLY_JUMP)
        .until_effect(foe, Ef::ZEUS_STATIC_FIELD_SLOW);
    s.advance(1.0.s());
    s.observe(foe)
        .has_effect(Ef::ZEUS_STATIC_FIELD_SLOW)
        .assert_true();
    s.advance(600.ms());
    s.observe(foe)
        .has_effect(Ef::ZEUS_STATIC_FIELD_SLOW)
        .assert_false();

    // Status Resistance (Ursa Enrage 50% + SnY 25% -> 62.5% SR): 1.4s shrinks to 0.525s.
    let (mut s2, [z2, ursa]) = duel(
        me().level(7).learn(Ab::HEAVENLY_JUMP, 4),
        dire(Hero::URSA, 400)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .item("item_sange_and_yasha")
            .passive(),
    );
    s2.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s2.hero(z2)
        .cast(Ab::HEAVENLY_JUMP)
        .until_effect(ursa, Ef::ZEUS_STATIC_FIELD_SLOW);
    s2.advance(750.ms());
    s2.observe(ursa)
        .has_effect(Ef::ZEUS_STATIC_FIELD_SLOW)
        .assert_false();
}

#[test]
fn heavenly_jump_l25_charges_count_zero_cd_between_casts_and_restore_time() {
    // Learn L25L (`special_bonus_unique_zeus_jump_charges`) via order so Dota initializes charges.
    let (mut s, [z, foe]) = duel(
        me().level(25).learn(Ab::HEAVENLY_JUMP, 4),
        target_pudge(400),
    );
    s.hero(z)
        .talent("special_bonus_unique_zeus_jump_charges")
        .refresh();
    // Allow 1 tick for Dota's charge-restore modifier to settle to full 3 charges after refresh.
    s.advance(100.ms());
    s.observe(z).ability(Ab::HEAVENLY_JUMP).charges.assert_eq(3);
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.observe(z).ability(Ab::HEAVENLY_JUMP).charges.assert_eq(2);
    s.observe(z)
        .ability(Ab::HEAVENLY_JUMP)
        .cooldown
        .assert_eq(0.s());

    s.advance(600.ms());
    s.hero(z).at(ARENA_WEST);
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.observe(z).ability(Ab::HEAVENLY_JUMP).charges.assert_eq(1);
    s.advance(600.ms());
    s.hero(z).at(ARENA_WEST);
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.observe(z).ability(Ab::HEAVENLY_JUMP).charges.assert_eq(0);
    s.advance(550.ms());
    s.observe(foe)
        .has_effect(Ef::ZEUS_STATIC_FIELD_SLOW)
        .assert_true();
    // With 0 charges left, casting is rejected until the 14s restore timer yields 1 charge.
    s.hero(z).try_cast(Ab::HEAVENLY_JUMP).expect_any_rejected();
    s.advance(14.0.s());
    s.observe(z).ability(Ab::HEAVENLY_JUMP).charges.assert_eq(1);
}

#[test]
fn heavenly_jump_disabled_by_root_and_leash_and_does_not_disjoint_projectiles() {
    let (mut s, [z, vs]) = duel(
        me().level(11).learn(Ab::HEAVENLY_JUMP, 4),
        dire(Hero::VENGEFUL_SPIRIT, 550)
            .level(11)
            .learn(Ab::MAGIC_MISSILE, 4)
            .passive(),
    );
    s.hero(z).root_self(2.s());
    s.hero(z).try_cast(Ab::HEAVENLY_JUMP).expect_any_rejected();
    s.wait_status_end(z, Sf::ROOTED);

    let mark = s.checkpoint();
    let _ = s.hero(vs).cast_on(Ab::MAGIC_MISSILE, z);
    s.advance(350.ms());
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.wait_for_damage_on(z, z, 3.s());
    s.observe_damage_since(mark, z)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_eq(232);
    s.observe(z).stunned.assert_true();

    // Leash (Slark Pounce) disables Heavenly Jump too.
    let (mut s2, [z2, slark]) = duel(
        me().level(11).learn(Ab::HEAVENLY_JUMP, 4),
        dire(Hero::SLARK, 200)
            .level(7)
            .learn(Ab::POUNCE, 4)
            .passive(),
    );
    s2.hero(slark)
        .face_toward(z2)
        .cast(Ab::POUNCE)
        .until_effect(z2, Ef::POUNCE_LEASH);
    s2.hero(z2)
        .try_cast(Ab::HEAVENLY_JUMP)
        .expect_any_rejected();
}

#[test]
fn heavenly_jump_skips_invisible_enemy() {
    let (mut s, [z, foe]) = duel(
        me().level(7).learn(Ab::HEAVENLY_JUMP, 4),
        target_pudge(350).item("item_invis_sword"),
    );
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.wait_status(foe, Sf::INVISIBLE);

    let mark = s.checkpoint();
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.advance(550.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::HEAVENLY_JUMP)
        .assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::ZEUS_STATIC_FIELD_SLOW)
        .assert_false();
}

#[test]
fn heavenly_jump_bkb_suppresses_slow_while_debuff_immune_and_reduces_damage() {
    // 7.33+ Debuff Immunity: non-piercing slow modifier applies dormantly (suppressed while
    // BKB is active so move_speed stays 280), while magical shock damage is reduced by +60% MR:
    // 100 * 0.73 * 0.40 = 29.2 -> 29..=30.
    let (mut s, [z, foe]) = duel(
        me().level(7).learn(Ab::HEAVENLY_JUMP, 4),
        target_pudge(350).item("item_black_king_bar"),
    );
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();

    let mark = s.checkpoint();
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.advance(550.ms());
    s.observe(foe)
        .has_effect(Ef::ZEUS_STATIC_FIELD_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fixed!(280));
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::HEAVENLY_JUMP)
        .assert_in(Interval::data("100 * 0.73 * 0.40 = 29.2", 29..=30));
}

/// Live Dota 7.42a (build 7029): Zeus is `phased` (`MODIFIER_STATE_NO_UNIT_COLLISION`) while
/// airborne during Heavenly Jump's 0.5s hop, and not after landing. `dotaoss` never phases Zeus
/// during `ZEUS_HEAVENLY_JUMP` (`zeus/definition.rs:61` lays a plain buff).
#[test]
fn heavenly_jump_phases_zeus_mid_hop() {
    let (mut s, [z, _foe]) = duel(me().level(7).learn(Ab::HEAVENLY_JUMP, 4), target_pudge(350));
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.advance(200.ms());
    s.observe(z).phased.assert_true();
    s.advance(500.ms());
    s.observe(z).phased.assert_false();
}

/// Live Dota 7.42a (build 7029): the shock is not dealt on the cast frame and not on landing either:
/// it lands 3 ticks (`0.1s`) into the hop, at 350u and at 850u alike (`0` at cast, `73` by `0.3s`,
/// long before the `0.5s` landing). `dotaoss` deals it on the cast frame
/// (`systems/zeus.rs:283`, `shock_heavenly_jump_targets` runs inside `cast_heavenly_jump`).
#[test]
fn heavenly_jump_shock_lands_a_tenth_of_a_second_into_the_hop() {
    let (mut s, [z, foe]) = duel(me().level(7).learn(Ab::HEAVENLY_JUMP, 4), target_pudge(350));
    let mark = s.checkpoint();
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::HEAVENLY_JUMP)
        .assert_eq(0);
    s.advance(300.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::HEAVENLY_JUMP)
        .assert_eq(73);
}

/// Live Dota 7.42a (build 7029): the shock searches its R4 `1000` range from where Zeus is 0.1s
/// into the hop, not from the cast spot: Zeus at 650 hopping west leaves Pudge at 1600 (950 behind
/// the cast spot, ~1070 from Zeus at the shock) unshocked. `dotaoss` searches from the cast spot
/// (`systems/zeus.rs:283`) and deals `73`.
#[test]
fn heavenly_jump_shock_range_is_measured_from_mid_hop_position() {
    let (mut s, [z, foe]) = duel(
        me().level(7)
            .learn(Ab::HEAVENLY_JUMP, 4)
            .at(arena_east(650)),
        target_pudge(1600),
    );
    s.hero(z).face_toward(arena_east(0));
    let mark = s.checkpoint();
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.advance(900.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::HEAVENLY_JUMP)
        .assert_eq(0);
}

#[test]
fn heavenly_jump_shocks_enemy_behind_the_hop_within_range() {
    // Zeus at 800 hops east to 1400; Pudge at 50 is 750 behind the cast spot and ~870 from Zeus
    // when the shock resolves (inside R4 1000), but 1350 from the landing spot: the shock is
    // never searched from the landing spot.
    let (mut s, [z, foe]) = duel(
        me().level(7)
            .learn(Ab::HEAVENLY_JUMP, 4)
            .at(arena_east(800)),
        target_pudge(50),
    );
    s.hero(z).face_toward(arena_east(1500));
    let mark = s.checkpoint();
    s.hero(z).cast(Ab::HEAVENLY_JUMP).until_cast();
    s.advance(700.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::HEAVENLY_JUMP)
        .assert_eq(73);
}

/// Lone Druid's Spirit Bear, called and standing beside its master.
fn call_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(200.ms());
    s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0)
}

/// `me` against Lone Druid, who stays far off while his Spirit Bear stands disarmed at `spot`.
fn against_a_bear(me: Seat, spot: Vec2) -> (TestServer, SeatHandle, UnitHandle) {
    let (mut s, [me, druid]) = TestServer::arena([
        me,
        Seat::dire(HeroId::LONE_DRUID)
            .at(arena_offset(0, 2200))
            .level(20)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let bear = call_bear(&mut s, druid);
    s.hero(me).control(bear, ControlKind::Disarm, 30.s());
    s.unit(bear).at(spot);
    s.advance(200.ms());
    (s, me, bear)
}

fn melee_creep(s: &mut TestServer, seat: SeatHandle, spot: Vec2) -> UnitHandle {
    s.spawn_demo_lane_creep(
        seat,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        spot,
    )
}

/// Heavenly Jump shocks heroes first, and a Spirit Bear is one of them.
#[test]
#[ignore = "pv3 RED: Heavenly Jump takes a Spirit Bear for a creep"]
fn heavenly_jump_shocks_a_spirit_bear_before_a_nearer_creep() {
    let zeus = Seat::rad(HeroId::ZEUS)
        .level(20)
        .learn(Ab::HEAVENLY_JUMP, 4)
        .no_auto_attack();
    let (mut s, zeus, bear) = against_a_bear(zeus, arena_offset(300, -400));
    let creep = melee_creep(&mut s, zeus, arena_offset(150, 200));
    s.advance(200.ms());
    s.hero(zeus).cast(Ab::HEAVENLY_JUMP);
    s.advance(700.ms());
    s.observe_damage(bear).assert_gt(0);
    s.observe_damage(creep).assert_eq(0);
}
