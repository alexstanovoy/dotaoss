//! Cross-entity debuff immunity (BKB/Rage), invulnerability, and dispel hierarchy.

use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::DamageKind;
use dotaoss_proto::EffectId as Ef;
use dotaoss_proto::Fixed;
use dotaoss_proto::HeroId;
use dotaoss_proto::ItemId;
use dotaoss_proto::Vec2;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_scenarios::helpers::hero_key as hero;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::arena_east;
use dotaoss_testkit::arena_offset;
use dotaoss_testkit::item;

/// Known Dota 7.42a bug: Leshrac Nihilism dispels invulnerable Cyclone in Dota 7.42a.
/// `DotaOSS` enforces the intended Patch 7.42 rule: Nihilism does not dispel Cyclone invulnerability.
#[test]
fn dota_bug_leshrac_nihilism_does_not_dispel_cyclone() {
    let (mut s, [lesh, axe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC).level(7).scepter(),
        Seat::dire(HeroId::AXE).east(300).item(ItemId::CYCLONE),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-leshrac-nihilism-cyclone",
        "Leshrac Nihilism does not dispel invulnerable cyclone (Dota 7.42a erroneously dispels Cyclone)",
    )
    .build();
    s.hero(lesh).cast(Ab::GREATER_LIGHTNING_STORM).until_cast();
    s.hero(axe).use_item_on(ItemId::CYCLONE, lesh).until_cast();
    s.advance(500.ms());
    s.observe(lesh)
        .invulnerable
        .expect_dota_bug(
            "dota-742a-leshrac-nihilism-cyclone",
            "Leshrac Nihilism does not dispel invulnerable cyclone (Dota 7.42a erroneously dispels Cyclone)",
        )
        .assert_true();
}

/// Known Dota 7.42a bug: Nullifier allied forced-movement reduction misses hero abilities (such as
/// Snapfire Firesnap Cookie) in Dota 7.42a. `DotaOSS` enforces the intended Patch 7.42 60% reduction.
#[test]
fn dota_bug_nullifier_reduces_allied_hero_forced_movement() {
    let (mut s, [snap, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .at(arena_offset(-180, 0))
            .learn(Ab::FIRESNAP_COOKIE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).at(ARENA_WEST).passive(),
        Seat::dire(HeroId::AXE)
            .east(450)
            .item("item_nullifier")
            .passive(),
    ])
    .expect_dota_bug(
        "dota-742a-nullifier-allied-forced-move",
        "Nullifier reduces allied forced movement from hero abilities (Dota 7.42a leaves Cookie unreduced)",
    )
    .build();
    s.hero(sven).move_to(arena_east(30));
    s.advance(170.ms());
    s.hero(sven).stop();
    let start = arena_east(30);
    s.observe(sven).pos.assert_eq(start);

    s.hero(axe)
        .use_item_on("item_nullifier", sven)
        .until_effect(sven, Ef::NULLIFIER_MUTE);
    s.hero(snap).cast_on(Ab::FIRESNAP_COOKIE, sven).until_cast();
    s.advance(1.5.s());

    // 425 × (1 − 0.60) = 170 units. Face east by walking before the cast.
    // The walk may finish after a turn. Check the hop length, independent of yaw.
    // Q16.16 heading, speed and per-step rounding are below 0.01 units over the hop.
    let reduced = Fixed::from_int(170);
    let quantum = Fixed::from_ratio(1, 100);
    s.observe(sven)
        .pos
        .expect_dota_bug(
            "dota-742a-nullifier-allied-forced-move",
            "Nullifier reduces allied forced movement from hero abilities (~170u vs Dota 7.42a unreduced ~425u)",
        )
        .assert_within(
            start,
            dotaoss_testkit::Interval::data(
                "Firesnap Cookie 425 × 40% + Q16.16 step rounding",
                Fixed::ZERO..=reduced + quantum,
            ),
        );
    s.observe(sven).pos.assert_outside(start, reduced - quantum);
}

/// [Track 2 / Run #1 C0086] Wind Waker Cyclone preserves hero move speed for Elder Titan Momentum armor.
///
/// - Dota `7.42a`: Wind Waker Cyclone keeps Elder Titan's move speed (e.g. 330+ with Boots), preserving Momentum bonus armor.
/// - `DotaOSS`: `stats.rs:4255` overwrites `now.move_speed` to `300.0` during Cyclone, wiping Momentum armor.
/// - Root cause: `crates/dotaoss_server/src/game/systems/stats.rs:4255`.
#[test]
fn dotaoss_bug_wind_waker_cyclone_preserves_elder_titan_momentum_armor() {
    let (mut s, [et, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_elder_titan"))
            .at(ARENA_WEST)
            .level(18)
            .item("item_wind_waker")
            .item("item_boots_of_elves")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let ms_before = s.observe(et).move_speed.into_inner();
    let arm_before = s.observe(et).armor.into_inner();
    s.hero(et).use_item_on(item("item_wind_waker"), et);
    s.advance(0.5.s());

    s.observe(et).invulnerable.assert_true();
    // Dota 7.42a: MS stays at ms_before (~330+) and Momentum armor stays at arm_before.
    // DotaOSS resets MS to 300, dropping Momentum armor. Nothing about either changes inside the
    // cyclone, so both stay to the last fixed-point bit.
    s.observe(et).move_speed.assert_eq(ms_before);
    s.observe(et).armor.assert_eq(arm_before);
}

/// [Track 2 / Run #1 C0078] Undying Decay Strength steal pierces Debuff Immunity (BKB).
///
/// - Dota `7.42a`: casting Decay on a BKB enemy hero still steals Strength (+80 max HP on Undying).
#[test]
fn dotaoss_bug_undying_decay_steals_strength_through_debuff_immunity() {
    let (mut s, [undying, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_undying"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("undying_decay"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(250)
            .level(18)
            .item("item_black_king_bar")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    let und_max0 = s.observe(undying).max_hp.into_inner();
    s.hero(axe).use_item(item("item_black_king_bar"));
    s.advance(0.2.s());
    s.hero(undying)
        .cast_on(ab("undying_decay"), arena_east(250));
    s.advance(0.7.s());

    s.observe(axe).debuff_immune.assert_true();
    // Dota 7.42a: Undying steals 4 STR × 20 HP -> +80 max HP; DotaOSS steals 0 STR.
    s.observe(undying).max_hp.assert_eq(und_max0 + 80);
}

/// Oracle must be able to cast Purifying Flames on a Debuff-Immune (BKB) allied hero.
///
/// - Dota `7.42a`: Purifying Flames resolves normally on an allied hero who activates BKB during
///   the cast point (spends 75 mana and applies the Purifying Flames heal over time).
/// - `DotaOSS`: `validate_oracle_unit_target` rejects `is_debuff_immune` allies for Purifying Flames
///   and Fate's Edict, aborting the cast (0 mana spent, 0 heal).
/// - Root cause: `crates/dotaoss_server/src/game/systems/oracle.rs:169-173, 400-404`.
/// - Bug class: Cast targeting / Debuff Immunity ally restriction.
#[test]
fn dotaoss_bug_oracle_cannot_cast_purifying_flames_on_bkb_ally() {
    let (mut s, [oracle, sven, _axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_oracle"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("oracle_purifying_flames"), 4)
            .disarmed(),
        Seat::rad(hero("npc_dota_hero_sven"))
            .east(200)
            .level(18)
            .item("item_black_king_bar")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(800)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.hero(sven).set_vitals(Some(600), None);
    s.advance(0.2.s());
    let mp0 = s.observe(oracle).mana.into_inner();
    s.hero(oracle).cast_on(ab("oracle_purifying_flames"), sven);
    // Activate BKB mid-cast-point (Purifying Flames cast point is 0.1s = 3 ticks).
    s.advance(33.ms());
    s.hero(sven).use_item(item("item_black_king_bar"));
    s.advance(2.0.s());

    s.observe(oracle).mana.assert_lt(mp0 - 40);
}

/// Dota allows Aphotic Shield on an ally protected by Black King Bar.
/// `crates/dotaoss_server/src/game/match_world.rs:1599` treats debuff immunity as magic immunity
/// for the allied target filter. Rule class is allied targeting under debuff immunity.
#[test]
fn dotaoss_bug_aphotic_shield_can_target_a_debuff_immune_ally() {
    let (mut s, [abaddon, axe]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .learn(Ab::APHOTIC_SHIELD, 1)
            .passive(),
        Seat::rad(HeroId::AXE)
            .east(150)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.observe(axe).debuff_immune.assert_true();
    s.hero(abaddon)
        .try_cast_on(Ab::APHOTIC_SHIELD, axe)
        .allow_rejected();
    s.advance(500.ms());
    s.observe(abaddon)
        .ability(Ab::APHOTIC_SHIELD)
        .cooldown
        .assert_gt(0.s());
}

/// Wind Waker spends mana and leaves the lift dormant during enemy debuff immunity.
#[test]
fn dotaoss_bug_wind_waker_casts_on_debuff_immune_enemy() {
    let (mut s, [kunkka, sven]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .item("item_wind_waker")
            .mana(300)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(180)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.hero(kunkka)
        .try_use_item_on("item_wind_waker", sven)
        .allow_rejected();
    s.advance(250.ms());
    s.observe(sven).debuff_immune.assert_true();
    s.observe(sven).invulnerable.assert_false();
    s.observe(kunkka).mana.assert_lt(300);
    s.observe(sven)
        .has_effect(dotaoss_proto::EffectId::WIND_WAKER)
        .assert_true();
}

/// Eul's spends mana on a debuff-immune enemy. The cyclone is dormant until immunity ends.
#[test]
fn dotaoss_bug_euls_accepts_a_debuff_immune_enemy_target() {
    let (mut s, [axe, foe]) = TestServer::arena([
        Seat::rad(HeroId::AXE)
            .item("item_cyclone")
            .mana(200)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .item("item_black_king_bar")
            .east(145)
            .passive(),
    ])
    .build();
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();
    s.hero(axe)
        .try_use_item_on("item_cyclone", foe)
        .allow_rejected();
    s.advance(250.ms());
    // Spending Eul's 175 mana takes Axe below 100 mana even with regeneration.
    s.observe(axe).mana.assert_lt(100);
    s.observe(foe).has_effect(Ef::CYCLONE).assert_true();
    s.observe(foe).invulnerable.assert_false();
    s.observe(foe).stunned.assert_false();
    s.observe(foe).phased.assert_false();
}

/// Dota completes Reality Rift while the target has Rage and starts its cooldown.
/// `crates/dotaoss_server/src/game/systems/chaos_knight.rs:235` exits before the cast takes effect.
#[test]
fn dotaoss_bug_reality_rift_casts_against_a_debuff_immune_target() {
    let origin = ARENA_WEST;
    let (mut s, [knight, lifestealer]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .at(origin)
            .learn(Ab::REALITY_RIFT, 1)
            .passive(),
        Seat::dire(HeroId::LIFE_STEALER)
            .at(origin + Vec2::from_ints(450, 0))
            .learn(Ab::RAGE, 1)
            .passive(),
    ])
    .build();
    s.hero(lifestealer)
        .cast(Ab::RAGE)
        .until_effect(lifestealer, Ef::RAGE);
    s.hero(knight)
        .try_cast_on(Ab::REALITY_RIFT, lifestealer)
        .allow_rejected();
    s.advance(500.ms());
    s.observe(knight)
        .ability(Ab::REALITY_RIFT)
        .cooldown
        .assert_gt(0.ms());
}

/// Dota grants Spirit Breaker the Planar Pocket buff when he targets an enemy with Rage.
/// `spirit_breaker.rs:508` rejects that target before giving the caster his buff.
#[test]
fn dotaoss_bug_planar_pocket_buffs_the_caster_against_debuff_immunity() {
    let (mut s, [spirit_breaker, lifestealer]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER).shard().passive(),
        Seat::dire(HeroId::LIFE_STEALER)
            .east(145)
            .learn(Ab::RAGE, 1)
            .passive(),
    ])
    .build();
    s.hero(lifestealer)
        .cast(Ab::RAGE)
        .until_effect(lifestealer, Ef::RAGE);
    s.hero(spirit_breaker)
        .try_cast_on(Ab::PLANAR_POCKET, lifestealer)
        .allow_rejected();
    s.advance(500.ms());
    let before = s.checkpoint();
    s.hit(lifestealer, spirit_breaker, 200, DamageKind::Magical);
    s.advance(100.ms());
    let damage = s.observe_damage_since(before, spirit_breaker);
    damage.assert_gt(0);
    damage.assert_lt(100);
}

/// Scepter Laser's Shrink Ray is suppressed by debuff immunity. Black King Bar adds
/// 10 Strength (200 HP) to level-one Sven's 680 HP. It must keep 880 maximum HP
/// after immunity ends too: Laser must not bank a reduction that activates later.
#[test]
fn skills_dotaoss_bug_shrink_ray_respects_debuff_immunity() {
    let (mut s, [tinker, sven]) = TestServer::arena([
        Seat::rad(HeroId::TINKER)
            .level(6)
            .learn(Ab::LASER, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN)
            .item("item_black_king_bar")
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.observe(sven).debuff_immune.assert_true();
    s.observe(sven).max_hp.assert_eq(880);
    s.hero(tinker).cast_on(Ab::LASER, sven).until_cast();
    s.hero(tinker).stop();
    s.advance(166.ms());
    s.observe(sven).max_hp.assert_eq(880);
    s.wait_status_end(sven, dotaoss_proto::StatusFlags::DEBUFF_IMMUNE);
    s.observe(sven).debuff_immune.assert_false();
    s.observe(sven).max_hp.assert_eq(880);
}

#[test]
fn skills_extra_scepter_infest_refuses_a_debuff_immune_enemy() {
    let (mut s, [naix, sven]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(6)
            .learn(Ab::INFEST, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN)
            .east(100)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.hero(naix).try_cast_on(Ab::INFEST, sven).allow_rejected();
    s.advance(500.ms());
    s.observe(naix)
        .ability(Ab::INFEST)
        .cooldown
        .assert_eq(0.ms());
    s.observe(naix).invulnerable.assert_false();
}

#[test]
fn skills_extra_false_promise_accepts_a_debuff_immune_ally() {
    let (mut s, [oracle, ally]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .level(6)
            .learn(Ab::FALSE_PROMISE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN)
            .east(100)
            .item("item_black_king_bar")
            .passive(),
    ])
    .build();
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(oracle).cast_on(Ab::FALSE_PROMISE, ally).until_cast();
    s.observe(ally)
        .has_effect(Ef::ORACLE_FALSE_PROMISE)
        .assert_true();
    s.observe(ally).debuff_immune.assert_true();
}
