//! Queen of Pain (`npc_dota_hero_queenofpain`) black-box causal E2E tests.

use dotaoss_proto::{
    AbilityId as Ab, Aim, ControlKind, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId,
    Inflictor, ItemId, RuneKind, StatusFlags,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, IntoItem, Seat, TestServer, arena_east, dist_units,
};

use dotaoss_scenarios::helpers::{
    HOME, RIVER, arena, assert_no_dmg_by, dmg_by, passive_arena, pt, solo_mid_passive,
};

fn qop() -> Seat {
    Seat::rad(HeroId::QUEEN_OF_PAIN)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).east(dx)
}

#[test]
fn qop_succubus_l25_scaling_and_stat_talents() {
    let (mut s, [qop, _]) = arena([qop().level(25).max_abilities(), pudge(400)]);
    let st = s.view(qop);
    assert_eq!(
        (st.max_hp, st.max_mana, st.attack_damage_min),
        (2020, 1599, 153)
    );
    s.hero(qop).talent("special_bonus_strength_7");
    assert_eq!(s.view(qop).max_hp, 2020 + 140);
    let dmg0 = s.view(qop).attack_damage_min;
    s.hero(qop).talent("special_bonus_attack_damage_35");
    assert_eq!(s.view(qop).attack_damage_min, dmg0 + 35);
}

#[test]
fn shadow_strike_dot_decaying_slow_deny_disjoint_linkens_scepter_and_talents() {
    let (mut s, [qop, foe, foe2]) = passive_arena([
        qop()
            .level(15)
            .skills(&[(Ab::SHADOW_STRIKE, 4), (Ab::SCREAM_OF_PAIN, 4)]),
        pudge(400)
            .level(25)
            .items([ItemId::MANTA, ItemId::LOTUS_ORB]),
        Seat::dire(HeroId::SVEN).east(550).level(25),
    ]);

    // 1. Impact applies Shadow Strike + decaying slow + periodic DoT; below 25% HP ally can deny.
    let base_ms = s.view(foe).move_speed;
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, foe).until_hit();
    s.expect_effect(foe, Ef::QOP_SHADOW_STRIKE);
    let ms_early = s.view(foe).move_speed;
    assert!(ms_early < base_ms);
    let hp_after_hit = s.view(foe).hp;
    s.advance(6.s());
    let ms_mid = s.view(foe).move_speed;
    assert!(ms_mid > ms_early && ms_mid < base_ms && s.view(foe).hp < hp_after_hit);

    s.hero(foe).set_pools(30, 100);
    assert!(s.view_of(foe2).seat_hero(foe).unwrap().deny.is_none());
    s.hero(foe).set_pools(20, 100);
    assert!(s.view_of(foe2).seat_hero(foe).unwrap().deny.is_some());

    // 2. Manta disjoint avoids Shadow Strike; Linken's blocks it.
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    s.hero(qop)
        .refresh_hero(true, true)
        .cast_on(Ab::SHADOW_STRIKE, foe)
        .until_launched();
    s.hero(foe).use_item(ItemId::MANTA).until_cast();
    s.advance(0.8.s());
    s.expect_no_effect(foe, Ef::QOP_SHADOW_STRIKE);
    for ill in s.find_units(foe, |u| u.is_illusion && u.team == foe.team()) {
        s.hero(foe).destroy(ill);
    }
    s.advance(50.ms());

    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    s.hero(qop)
        .refresh_hero(true, true)
        .cast_on(Ab::SHADOW_STRIKE, foe)
        .until_cast();
    s.advance(0.8.s());
    s.expect_no_effect(foe, Ef::QOP_SHADOW_STRIKE);

    // 3. Scepter changes aim to Point, strikes AoE, and dispelling foe emits Scream hitting foe2.
    assert_eq!(s.view(qop).ability(Ab::SHADOW_STRIKE).aim, Aim::Unit);
    s.hero(qop).scepter().refresh();
    assert_eq!(s.view(qop).ability(Ab::SHADOW_STRIKE).aim, Aim::Point);
    let spot = arena_east(450);
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, spot).until_cast();
    s.wait_effect(foe, Ef::QOP_SHADOW_STRIKE);
    s.wait_effect(foe2, Ef::QOP_SHADOW_STRIKE);

    let scream_dmg = dmg_by(&mut s, qop, foe2, Ab::SCREAM_OF_PAIN, |s| {
        s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
        s.advance(0.8.s());
    });
    assert!(scream_dmg >= 150);

    // 4. L15R (-1s interval: 3s -> 2s) fires >= 2 DoT ticks + impact within 4.5s.
    s.hero(foe2)
        .item(ItemId::LOTUS_ORB)
        .use_item_on(ItemId::LOTUS_ORB, foe2)
        .until_cast();
    s.hero(qop)
        .talent("special_bonus_unique_queen_of_pain_4")
        .refresh();
    let ticks = s
        .measure(qop, |s| {
            s.hero(qop).cast_on(Ab::SHADOW_STRIKE, spot).until_cast();
            s.wait_effect(foe2, Ef::QOP_SHADOW_STRIKE);
            s.advance(4.5.s());
        })
        .damaged(foe2)
        .by(Ab::SHADOW_STRIKE)
        .count();
    assert!(ticks >= 3, "L15R ticks={ticks}");
}

#[test]
fn blink_clamp_root_disable_l25_cooldown_and_shard_departure_arrival() {
    let (mut s, [qop, foe_start, foe_end]) = arena([
        qop().level(25).learn(Ab::QOP_BLINK, 4).shard(),
        pudge(150),
        Seat::dire(HeroId::SVEN).east(950),
    ]);

    // Base L4 Blink CD = 6s; Shard silences at both departure and arrival.
    s.hero(qop)
        .cast_on(Ab::QOP_BLINK, arena_east(900))
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(qop).ability_cooldown_remaining(Ab::QOP_BLINK),
        6.s(),
        "base L4 Blink CD"
    );
    assert!(s.view(foe_start).is_silenced() && s.view(foe_end).is_silenced());

    // L25R cooldown (4s), Root disables Blink, and casting 2500u away clamps to 1300u.
    s.hero(qop)
        .at(ARENA_WEST)
        .talent("special_bonus_unique_queen_of_pain_6")
        .refresh();
    s.hero(foe_start).control(qop, ControlKind::Root, 1.s());
    s.hero(qop)
        .try_cast_on(Ab::QOP_BLINK, arena_east(500))
        .expect_any_rejected();
    s.wait_status_end(qop, StatusFlags::ROOTED);

    s.hero(qop)
        .at(HOME)
        .cast_on(Ab::QOP_BLINK, HOME + pt(0, 2500))
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(qop).ability_cooldown_remaining(Ab::QOP_BLINK),
        4.s(),
        "L25R Blink CD (4s)"
    );
    assert_eq!(dist_units(s.view(qop).pos, HOME), 1300);
}

#[test]
fn scream_of_pain_hits_invisible_enemy_without_fog_leak() {
    let (mut s, [qop, foe]) = TestServer::arena([
        qop()
            .level(20)
            .learn(Ab::SCREAM_OF_PAIN, 4)
            .talent("special_bonus_unique_queen_of_pain_2"),
        pudge(400),
    ])
    .with_fog()
    .day()
    .passive()
    .build();

    s.grant_rune(foe, RuneKind::Invisibility);
    s.wait_status(foe, StatusFlags::INVISIBLE);
    s.hero(foe).at(arena_east(400));
    s.advance(50.ms());
    assert!(!s.can_see(qop, foe));

    let m = s.checkpoint();
    let hp0 = s.view(foe).hp;
    s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
    assert!(s.view_of(qop).projectiles.is_empty());
    s.advance(0.8.s());
    assert!(hp0 - s.view(foe).hp >= 250);

    let landed = |seat| {
        s.events_for(seat).since(m).all().any(|ev| {
            matches!(
                ev.kind,
                EventKind::Landed {
                    inflictor: Inflictor::Ability(Ab::SCREAM_OF_PAIN),
                    ..
                }
            )
        })
    };
    assert!(!landed(qop) && landed(foe));
}

#[test]
fn scream_of_pain_self_reflect_is_non_lethal_and_blocked_by_bkb() {
    let (mut s, [qop, _]) = passive_arena([
        qop()
            .level(10)
            .learn(Ab::SCREAM_OF_PAIN, 4)
            .item("item_black_king_bar"),
        pudge(300).item(ItemId::MANTA),
    ]);
    s.apply_pure_break(qop);
    s.hero(qop)
        .set_pools(1, 100)
        .cast(Ab::SCREAM_OF_PAIN)
        .until_cast();
    s.advance(0.6.s());
    assert!(s.is_alive(qop) && s.view(qop).hp >= 1);

    s.hero(qop)
        .refresh()
        .use_item("item_black_king_bar")
        .until_cast();
    assert_no_dmg_by(&mut s, qop, qop, Ab::SCREAM_OF_PAIN, |s| {
        s.hero(qop).cast(Ab::SCREAM_OF_PAIN).until_cast();
        s.advance(0.6.s());
    });
}

#[test]
fn sonic_wave_pure_pierces_bkb_knockback_and_talents() {
    let (mut s, [qop, foe]) = passive_arena([
        qop()
            .level(25)
            .learn(Ab::SONIC_WAVE, 3)
            .talent("special_bonus_unique_queen_of_pain_3")
            .talent("special_bonus_unique_queen_of_pain_7"),
        pudge(500).level(25).item("item_black_king_bar"),
    ]);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let foe_start = s.view(foe).pos;
    let log = s.measure(qop, |s| {
        s.hero(qop).cast_on(Ab::SONIC_WAVE, foe_start).until_cast();
        // On the 30 Hz tick grid the duration is exact.
        assert_eq!(
            s.view(qop).ability_cooldown_remaining(Ab::SONIC_WAVE),
            35.s(),
            "L20L Sonic Wave CD (75s -> 35s)"
        );
        s.advance(2.2.s());
    });
    let hits = log.damaged(foe).by(Ab::SONIC_WAVE).kind(DamageKind::Pure);
    assert_eq!(hits.count(), 13);
    // With the talent, 800 pure damage is divided into 13 pulses. The wire ceils each.
    assert_eq!(hits.amounts(), [(585 + 215 + 12) / 13; 13]);
    assert!(!s.view(foe).is_stunned());
    assert_eq!(dist_units(s.view(foe).pos, foe_start), 350);
}

#[test]
fn succubus_proximity_lifesteal_scales_close_over_far_and_stops_under_break() {
    let measure_heal = |dist: i32, broken: bool| -> i32 {
        let (mut s, [qop, _]) = passive_arena([
            qop().level(18).learn(Ab::SONIC_WAVE, 3).pools(25, 100),
            pudge(dist).level(25),
        ]);
        if broken {
            s.apply_pure_break(qop);
        }
        let hp0 = s.view(qop).hp;
        s.hero(qop)
            .cast_on(Ab::SONIC_WAVE, arena_east(dist.min(600)))
            .until_cast();
        s.advance(2.5.s());
        s.view(qop).hp - hp0
    };
    let (close, far, broken) = (
        measure_heal(150, false),
        measure_heal(850, false),
        measure_heal(150, true),
    );
    assert!(close > far + 40 && far > broken + 8);
}

#[test]
fn sonic_wave_debuff_amp_extends_ticks_to_fifteen() {
    let timeless = "item_enhancement_timeless".resolve_item();
    let (mut s, [qop, foe]) = TestServer::arena([
        qop().level(18).learn(Ab::SONIC_WAVE, 3),
        pudge(300).level(25).no_auto_attack(),
    ])
    .neutral_items(true)
    .seed(1)
    .build();
    s.hero(qop)
        .equip_neutral(4, ItemId(219), Some(timeless), false)
        .at(ARENA_WEST);
    s.hero(foe).at(arena_east(300));
    let count = s
        .measure(qop, |s| {
            s.hero(qop)
                .cast_on(Ab::SONIC_WAVE, arena_east(300))
                .until_cast();
            s.advance(2.5.s());
        })
        .damaged(foe)
        .by(Ab::SONIC_WAVE)
        .count();
    assert_eq!(count, 15);
}

#[test]
fn qop_scepter_shadow_strike_reflect_and_blink_min_range() {
    let (mut s, [qop, axe]) = arena([
        qop()
            .level(8)
            .skills(&[
                (Ab::SHADOW_STRIKE, 1),
                (Ab::QOP_BLINK, 1),
                (Ab::SCREAM_OF_PAIN, 4),
            ])
            .scepter(),
        Seat::dire(HeroId::AXE).east(350),
    ]);
    // Dota 7.42a: Scepter Shadow Strike takes a ground position, never a unit order.
    let axe_at = s.view(axe).pos;
    s.hero(qop)
        .cast_on(Ab::SHADOW_STRIKE, axe_at)
        .until_effect(axe, Ef::QOP_SHADOW_STRIKE);
    let log = s.measure(qop, |s| {
        s.hero(qop)
            .refresh()
            .cast_on(Ab::SHADOW_STRIKE, axe_at)
            .until_cast();
        s.advance(1.s());
    });
    assert!(log.damaged(axe).by(Ab::SCREAM_OF_PAIN).total() >= 200);
    let reflect = log.damaged(qop).by(Ab::SCREAM_OF_PAIN).total();
    // 25% of the level 4 Scream is reflected as magical damage.
    assert_eq!(
        reflect,
        (345 * 25 * (10000 - s.view(qop).magic_resist_bp()) + 999999) / 1_000_000
    );

    // QoP Blink enforces 200u minimum range.
    s.hero(qop).at(ARENA_WEST).stop();
    let start = s.view(qop).pos;
    s.hero(qop)
        .cast_on(Ab::QOP_BLINK, arena_east(50))
        .until_cast();
    assert_eq!(dist_units(start, s.view(qop).pos), 200);
}

/// H3-023 (M3): Two `queenofpain_sonic_wave` casts in quick succession stack damage independently.
#[test]
fn queen_of_pain_two_sonic_waves_stack_independently() {
    let (mut s, [qop, axe]) = solo_mid_passive(
        8,
        [
            qop()
                .at(RIVER)
                .level(19)
                .max_abilities()
                .item("item_refresher")
                .items(["item_mystic_staff"; 3])
                .refresh(),
            Seat::dire(HeroId::AXE)
                .at(RIVER + pt(250, 0))
                .level(26)
                .items([ItemId::HEART; 2]),
        ],
    );
    let axe_pos = s.view(axe).pos;
    let total_pure = s
        .measure(qop, |s| {
            s.hero(qop)
                .cast_on(Ab::SONIC_WAVE, axe_pos)
                .until_damage_on(axe);
            s.hero(qop).use_item("item_refresher").until_cast();
            let axe_pos2 = s.view(axe).pos;
            s.hero(qop).cast_on(Ab::SONIC_WAVE, axe_pos2).until_cast();
            s.advance(3.s());
        })
        .damaged(axe)
        .kind(DamageKind::Pure)
        .total();
    assert_eq!(total_pure, 2 * 585);
}

#[test]
fn qop_shadow_strike_stepped_exponential_slow_decay() {
    let (mut s, [qop, axe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(18)
            .learn(Ab::SHADOW_STRIKE, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::AXE).east(260).level(15).no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(qop).cast_on(Ab::SHADOW_STRIKE, axe);
    // 0.4s cast + ~0.17s flight -> at +1.0s (~0.43s after impact), still in initial 55% slow window.
    s.advance(1.s());
    s.observe(axe)
        .move_speed
        .assert_eq(Fixed::from_ratio(14175, 100));
    // Walk Axe west on dry ground so live Dota queries GetIdealSpeed each tick and steps Shadow Strike's lazy slow timer.
    s.hero(axe).move_to(arena_east(-600));
    // At +4.0s (~3.4s after impact, 3 decay steps), slow is 28.45% -> 315 * 7155/10000 = 225.3825 MS.
    s.advance(3.s());
    s.observe(axe)
        .move_speed
        .assert_eq(Fixed::from_ratio(315 * 7155, 10_000));
}

/// [Track 1 / Hunter #10] Queen of Pain Sonic Wave knockback sets `phased`.
///
/// - Dota `7.42a`: knocked-back enemies have `phased == true`.
/// - `DotaOSS`: `ModifierKind::SonicWaveKnockback` is unhandled in `stats.rs`, leaving `phased == false`.
/// - Root cause: `crates/dotaoss_server/src/game/systems/queen_of_pain.rs:468-477` + `stats.rs`.
#[test]
fn dotaoss_bug_queen_of_pain_sonic_wave_knockback_sets_phased() {
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [qop, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_queenofpain"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("queenofpain_sonic_wave"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(250)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(0.2.s());
    s.hero(qop)
        .cast_on(ab("queenofpain_sonic_wave"), arena_east(250));
    s.advance(1.0.s());

    s.observe(axe).phased.assert_true();
}

/// Scepter Shadow Strike accepts a ground position in Dota and refuses a unit order.
/// `crates/dotaoss_server/src/game/systems/queen_of_pain.rs:40` keeps the unit-target path
/// available after the Scepter adds an area of effect.
#[test]
fn dotaoss_bug_scepter_shadow_strike_requires_a_point_order() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [queen, sven]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .learn(Ab::SHADOW_STRIKE, 1)
            .scepter()
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(queen)
        .cast_on(Ab::SHADOW_STRIKE, arena_east(145))
        .until_cast();
    s.observe(queen)
        .ability(Ab::SHADOW_STRIKE)
        .cooldown
        .assert_gt(0.ms());
    s.hero(queen).refresh_hero(true, true);
    s.hero(queen)
        .try_cast_on(Ab::SHADOW_STRIKE, sven)
        .allow_rejected();
    s.advance(500.ms());
    s.observe(queen)
        .ability(Ab::SHADOW_STRIKE)
        .cooldown
        .assert_eq(0.ms());
}
