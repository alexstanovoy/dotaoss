//! Protocol-only causal E2E tests for Slardar (`npc_dota_hero_slardar`, Dota 7.42a).

use dotaoss_proto::{DraftedKit, SlotId};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::SLARDAR)
}

fn count_bashes(
    s: &mut TestServer,
    hero: SeatHandle,
    foe: SeatHandle,
    swings: usize,
    stop_on_first: bool,
) -> usize {
    let mut bashes = 0;
    for _ in 0..swings {
        s.hero(hero).attack(foe).until_hit();
        if s.view(foe).has_effect(Ef::BASHED) {
            bashes += 1;
            if stop_on_first {
                break;
            }
        }
    }
    bashes
}

#[test]
fn slardar_base_stats_seaborn_sentinel_puddle_scepter_talent_and_break() {
    let (mut s, [hero, _foe]) = TestServer::arena_duel_facing(Hero::SLARDAR, Hero::PUDGE, 200);
    let s1 = s.view(hero);
    assert_eq!(s1.max_hp, 620);
    assert_eq!(s1.max_mana, 255);
    assert_eq!(s1.attack_damage_min, 51);
    assert_eq!(s1.attack_damage_max, 59);
    assert_eq!(s1.move_speed, Fixed::from_int(300));
    assert_eq!(s1.attack_range, Fixed::from_int(150));

    // L10L (+175 HP) stat talent.
    s.hero(hero).level(20).skills(&[
        (Ab::GUARDIAN_SPRINT, 4),
        (Ab::SLITHEREEN_CRUSH, 4),
        (Ab::BASH_OF_THE_DEEP, 4),
        (Ab::CORROSIVE_HAZE, 3),
    ]);
    let hp_before = s.view(hero).max_hp;
    s.hero(hero).talent("special_bonus_hp_175");
    assert_eq!(s.view(hero).max_hp, hp_before + 175);

    // Move onto dry land (away from river) -> Seaborn Sentinel is off.
    s.hero(hero).at(arena_offset(1500, 1500));
    s.wait_effect_end(hero, Ef::SLARDAR_SEABORN_SENTINEL_RIVER);
    let (dry_ms, dry_armor, dry_regen, dry_dmg) = {
        let v = s.view(hero);
        (v.move_speed, v.armor, v.hp_regen, v.attack_damage)
    };
    assert_eq!(dry_ms, Fixed::from_int(300));

    // Slithereen Crush creates a Water Puddle underfoot -> activates Seaborn Sentinel.
    s.hero(hero)
        .cast(Ab::SLITHEREEN_CRUSH)
        .until_effect(hero, Ef::SLARDAR_SEABORN_SENTINEL_RIVER);
    let wet = s.view(hero);
    assert_eq!(wet.move_speed, Fixed::from_int(354));
    assert_eq!(
        wet.armor - dry_armor,
        Fixed::from_ratio(29, 5),
        "puddle armor 1.8 + 0.2 * 20 = 5.8"
    );
    assert_eq!(
        wet.hp_regen - dry_regen,
        Fixed::from_ratio(675, 100 * 30).mul_ratio(30, 1),
        "puddle hp_regen +6.75/s at L20"
    );
    assert!(wet.attack_damage > dry_dmg);
    let (wet_armor, wet_dmg) = (wet.armor, wet.attack_damage);

    // L20L (+16% river damage) increases attack damage in puddle.
    s.hero(hero).talent(TalentSlot(4));
    s.wait_until(1.s(), "L20L river damage applies", |s| {
        s.view(hero).attack_damage > wet_dmg
    });
    assert_eq!(s.view(hero).status_resist, Fixed::ZERO);

    // Aghanim's Scepter boosts puddle armor (+8), regen (+20), and status resist (+40%).
    s.hero(hero).scepter();
    s.wait_until(1.s(), "Scepter puddle bonus applies", |s| {
        s.view(hero).status_resist > Fixed::ZERO
    });
    let wet_scepter = s.view(hero);
    assert_eq!(
        wet_scepter.armor - wet_armor,
        Fixed::from_int(8),
        "Scepter puddle +8 armor"
    );
    assert_eq!(
        wet_scepter.status_resist,
        Fixed::from_ratio(4, 10),
        "Scepter puddle +40% status resist"
    );

    // Break disables Seaborn Sentinel even inside a puddle.
    s.break_passives(hero, 5.s());
    s.wait_effect_end(hero, Ef::SLARDAR_SEABORN_SENTINEL_RIVER);
}

#[test]
fn slardar_guardian_sprint_phased_unslowable_burst_and_talent() {
    let (mut s, [hero, foe]) = duel(
        me().offset(1500, 1500)
            .level(10)
            .learn(Ab::GUARDIAN_SPRINT, 4),
        Seat::dire(Hero::PUDGE)
            .offset(1700, 1500)
            .item("item_shivas_guard"),
    );
    assert_eq!(s.view(hero).move_speed, Fixed::from_int(300));

    s.hero(hero)
        .cast(Ab::GUARDIAN_SPRINT)
        .until_effect(hero, Ef::SLARDAR_SPRINT);
    s.expect_status(hero, Sf::PHASED);
    let sprint_ms = s.view(hero).move_speed;
    assert_eq!(sprint_ms, Fixed::from_int(402));

    // Unslowable during initial 2.5s burst (Shiva's Guard 30% blast slow lasts 4.0s).
    s.hero(foe)
        .use_item("item_shivas_guard")
        .until_effect(hero, Ef::SHIVAS_GUARD_BLAST);
    assert_eq!(
        s.view(hero).move_speed,
        sprint_ms,
        "Guardian Sprint must be unslowable during initial 2.5s burst"
    );

    // After 2.5s burst, slow takes effect while Sprint continues.
    s.advance(2.7.s());
    s.expect_effect(hero, Ef::SLARDAR_SPRINT);
    assert!(
        s.view(hero).move_speed < sprint_ms,
        "slows affect Slardar after 2.5s burst"
    );

    // Basic dispellable.
    s.dispel(hero, false, true);
    s.expect_no_effect(hero, Ef::SLARDAR_SPRINT);

    // L10R (+2s Guardian Sprint duration: 10s -> 12s).
    s.hero(hero)
        .talent(TalentSlot(1))
        .refresh()
        .cast(Ab::GUARDIAN_SPRINT)
        .until_effect(hero, Ef::SLARDAR_SPRINT);
    assert_eq!(
        s.view(hero).effect_duration(Ef::SLARDAR_SPRINT),
        Some(12.s())
    );
    s.advance(11.9.s());
    s.expect_effect(hero, Ef::SLARDAR_SPRINT);
    s.wait_for_effect_end(hero, Ef::SLARDAR_SPRINT, 0.5.s());
}

#[test]
fn slardar_slithereen_crush_damage_stun_slow_puddle_bkb_shard_and_talents() {
    let (mut s, [hero, foe]) = duel(
        me().level(20)
            .skills(&[(Ab::SLITHEREEN_CRUSH, 4), (Ab::CORROSIVE_HAZE, 3)]),
        pudge_at(200),
    );

    let dmg = s
        .hero(hero)
        .cast(Ab::SLITHEREEN_CRUSH)
        .until_hit_on(foe)
        .damage_on(foe);
    assert_eq!(dmg, 266);
    s.expect_effect(foe, Ef::STUNNED);
    s.expect_effect(foe, Ef::SLITHEREEN_CRUSH_SLOW);
    assert!(s.ground_zone_count(hero, Ab::SLITHEREEN_CRUSH) >= 1);

    // BKB: Physical damage lands, stun & slow blocked, Shard Corrosive Haze pierces BKB.
    s.dispel(foe, true, false);
    s.hero(foe).refresh();
    s.hero(hero).shard().refresh();
    s.activate_bkb(foe);
    let (bkb_ms, bkb_as, hp_bkb) = {
        let v = s.view(foe);
        (v.move_speed, v.attack_speed, v.hp)
    };
    s.hero(hero).cast(Ab::SLITHEREEN_CRUSH).until_damage_on(foe);
    assert!(s.view(foe).hp < hp_bkb);
    s.expect_no_status(foe, Sf::STUNNED);
    assert_eq!(s.view(foe).move_speed, bkb_ms);
    assert_eq!(s.view(foe).attack_speed, bkb_as);
    s.expect_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);

    // L15R (-1.5s Crush CD) + L20R (+125 Crush damage).
    let cd_before = s
        .view(hero)
        .ability_cooldown_remaining(Ab::SLITHEREEN_CRUSH);
    s.hero(foe).refresh();
    let dmg_tal = s
        .hero(hero)
        .talent(TalentSlot(3))
        .talent(TalentSlot(5))
        .refresh()
        .cast(Ab::SLITHEREEN_CRUSH)
        .until_hit_on(foe)
        .damage_on(foe);
    assert!(
        s.view(hero)
            .ability_cooldown_remaining(Ab::SLITHEREEN_CRUSH)
            < cd_before
    );
    assert!(
        dmg_tal > 350,
        "L20R +125 Crush + Corrosive Haze > 350, got {dmg_tal}"
    );
}

#[test]
fn slardar_bash_of_the_deep_deterministic_fourth_hit_bkb_talent_and_break() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(25).learn(Ab::BASH_OF_THE_DEEP, 4),
        pudge_at(120).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    s.hero(foe).spell_immune(15.s());

    for expected in 1..=3u32 {
        s.hero(hero).attack(foe).until_hit().stop();
        s.expect_no_effect(foe, Ef::BASHED);
        assert_eq!(
            s.view(hero).effect_stacks(Ef::SLARDAR_BASH_COUNTER),
            Some(expected)
        );
    }

    // 4th attack procs Bash of the Deep (+200 Physical -> 177 through 13/6 armor), pierces BKB.
    let bash_dmg = s
        .measure(hero, |s| {
            s.hero(hero).attack(foe).until_hit().stop();
        })
        .damaged(foe)
        .by(Ab::BASH_OF_THE_DEEP)
        .total();
    assert_eq!(bash_dmg, 177);
    s.expect_effect(foe, Ef::BASHED);
    s.expect_status(foe, Sf::STUNNED);
    s.expect_no_effect(hero, Ef::SLARDAR_BASH_COUNTER);

    // L25R (+200 Bash damage -> 400 raw -> 354 through 13/6 armor).
    s.hero(hero).talent(TalentSlot(7));
    while s.view(hero).effect_stacks(Ef::SLARDAR_BASH_COUNTER) != Some(3) {
        s.hero(foe).set_pools(100, 100);
        s.hero(hero).attack(foe).until_hit().stop();
    }
    s.hero(foe).set_pools(100, 100);
    let tal_dmg = s
        .measure(hero, |s| {
            s.hero(hero).attack(foe).until_hit().stop();
        })
        .damaged(foe)
        .by(Ab::BASH_OF_THE_DEEP)
        .total();
    assert_eq!(tal_dmg, 354);

    // Break prevents Bash counter buildup.
    s.wait_status_end(foe, Sf::STUNNED);
    s.break_passives(hero, 5.s());
    s.hero(hero).attack(foe).until_hit().stop();
    s.expect_no_effect(hero, Ef::SLARDAR_BASH_COUNTER);
}

#[test]
fn slardar_corrosive_haze_armor_vision_puddle_trail_bkb_talents_and_teardown() {
    let (mut s, [hero, foe, bystander]) = TestServer::arena([
        me().level(25).learn(Ab::CORROSIVE_HAZE, 3),
        pudge_at(500).item("item_invis_sword"),
        dire(Hero::LION, 550).item("item_invis_sword"),
    ])
    .with_fog()
    .with_spectator()
    .facing_each_other()
    .passive()
    .build();
    let base_armor = s.view(foe).armor;

    // Pierces BKB, reduces armor by 20, grants target-local True Sight, creates 1 Water Puddle.
    s.hero(foe).spell_immune(2.s());
    s.hero(hero)
        .cast_on(Ab::CORROSIVE_HAZE, foe)
        .until_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);
    assert_eq!(s.view(foe).armor, base_armor - Fixed::from_int(20));

    // Target-local True Sight reveals marked invisible target through fog without revealing bystander.
    let saved_pos = s.view(hero).pos;
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.hero(bystander).use_item("item_invis_sword").until_cast();
    s.wait_status(foe, Sf::INVISIBLE);
    s.wait_status(bystander, Sf::INVISIBLE);
    s.hero(hero).at(arena_east(4500));
    assert!(
        s.can_see(hero, foe),
        "Corrosive Haze reveals marked invisible target"
    );
    assert!(
        !s.can_see(hero, bystander),
        "Corrosive Haze must not reveal adjacent enemy"
    );
    s.hero(hero).at(saved_pos);

    let puddles_initial = s.ground_zone_count(hero, Ab::CORROSIVE_HAZE);
    assert_eq!(puddles_initial, 1);

    // Moving the marked target leaves additional Water Puddles in its trail.
    let next = s.view(foe).pos + dotaoss_proto::Vec2::from_ints(250, 0);
    s.hero(foe).at(next);
    s.wait_until(1.s(), "Corrosive Haze leaves Water Puddle trail", |s| {
        s.ground_zone_count(hero, Ab::CORROSIVE_HAZE) > puddles_initial
    });

    // Basic dispellable by default.
    s.dispel(foe, false, false);
    s.expect_no_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);

    // L15L (-3 armor -> -23 total) + L25L (undispellable).
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.hero(hero)
        .talent(TalentSlot(2))
        .talent(TalentSlot(6))
        .item("item_gem")
        .refresh();
    s.hero(foe).at(arena_east(300));
    s.hero(hero)
        .cast_on(Ab::CORROSIVE_HAZE, foe)
        .until_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);
    assert_eq!(s.view(foe).armor, base_armor - Fixed::from_int(23));
    s.dispel(foe, true, false);
    s.expect_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);

    // ResetHero tears down Slardar puddles cleanly.
    s.hero(hero).reset_hero();
    assert_eq!(s.ground_zone_count(hero, Ab::CORROSIVE_HAZE), 0);
}

#[test]
fn slardar_corrosive_haze_is_blocked_by_linkens() {
    let (mut s, [hero, foe]) = duel(
        me().level(18).learn(Ab::CORROSIVE_HAZE, 3),
        dire(Hero::PUDGE, 500).item(Item::LINKENS_SPHERE),
    );
    s.hero(hero).cast_on(Ab::CORROSIVE_HAZE, foe).until_cast();
    s.wait_until(1.s(), "Linken's triggers", |s| {
        s.view(foe).item_cooldown(Item::LINKENS_SPHERE) > 0.s()
    });
    s.expect_no_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);
}

#[test]
fn slardar_corrosive_haze_lotus_single_reflection_and_linkens() {
    for with_linkens in [false, true] {
        let mut rad = me().level(18).learn(Ab::CORROSIVE_HAZE, 3);
        if with_linkens {
            rad = rad.item(Item::LINKENS_SPHERE);
        }
        let (mut s, [hero, foe]) = duel(rad, pudge_at(500));
        s.activate_lotus(foe);
        s.hero(hero)
            .cast_on(Ab::CORROSIVE_HAZE, foe)
            .until_effect(foe, Ef::SLARDAR_AMPLIFY_DAMAGE);
        if with_linkens {
            s.expect_no_effect(hero, Ef::SLARDAR_AMPLIFY_DAMAGE);
        } else {
            s.expect_effect(hero, Ef::SLARDAR_AMPLIFY_DAMAGE);
            assert_eq!(s.ground_zone_count(hero, Ab::CORROSIVE_HAZE), 2);
        }
    }
}

#[test]
fn slardar_standard_kit_never_bashes_with_skull_basher() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().items(["item_basher", "item_moon_shard"]),
        pudge_at(120).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    assert_eq!(
        count_bashes(&mut s, hero, foe, 25, false),
        0,
        "Standard-kit Slardar must never proc Skull Basher"
    );

    // Ability Draft kit without Bash of the Deep keeps item Bash.
    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::GUARDIAN_SPRINT, Ab::SLITHEREEN_CRUSH, Ab::WARCRY],
            Ab::CORROSIVE_HAZE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut ad, [ad_hero, ad_foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            me().at(ARENA_WEST)
                .items(["item_basher", "item_moon_shard"]),
            pudge_at(120).passive(),
        ])
        .build();
    assert!(
        count_bashes(&mut ad, ad_hero, ad_foe, 30, true) > 0,
        "drafted kits without Bash of the Deep keep item Bash"
    );
}

#[test]
fn slardar_slithereen_crush_publishes_325u_puddle_ground_zone() {
    let (mut s, [slardar, _axe]) = arena_of([me().learn(Ab::SLITHEREEN_CRUSH, 1), axe_at(1000)]);
    let center = s.view(slardar).pos;
    s.expect_no_effect(slardar, Ef::SLARDAR_SEABORN_SENTINEL_RIVER);
    s.hero(slardar)
        .cast(Ab::SLITHEREEN_CRUSH)
        .until_effect(slardar, Ef::SLARDAR_SEABORN_SENTINEL_RIVER);
    let sv = s.view_of(slardar);
    let puddles: Vec<_> = sv
        .ground_zones
        .iter()
        .filter(|z| z.ability == Ab::SLITHEREEN_CRUSH && z.team == Team::Radiant)
        .collect();
    assert!(
        matches!(puddles.as_slice(), [p] if p.center == center && p.radius == 325)
            && sv
                .ground_zone_remaining(Ab::SLITHEREEN_CRUSH)
                .is_some_and(|d| d > 0.s()),
        "Crush publishes active 325u puddle ground zone: {puddles:?}"
    );
}

#[test]
fn slardar_guardian_sprint_slow_resistance_fades_after_the_initial_burst() {
    let (mut s, [slardar, sniper]) = arena_of([
        me().level(18).max_abilities().refresh().held(),
        dire(Hero::SNIPER, 250)
            .level(7)
            .learn(Ab::SHRAPNEL, 4)
            .held(),
    ]);
    s.hero(sniper)
        .cast_on(Ab::SHRAPNEL, ARENA_WEST)
        .until_effect(slardar, Ef::SHRAPNEL_SLOW);
    s.hero(slardar).cast(Ab::GUARDIAN_SPRINT).until_cast();
    s.advance(1.7.s());
    let unslowed = s.view(slardar).move_speed;
    s.advance(1.3.s());
    s.expect_effect(slardar, Ef::SLARDAR_SPRINT);
    let midway = s.view(slardar).move_speed;
    s.advance(1.7.s());
    s.expect_effect(slardar, Ef::SLARDAR_SPRINT);
    let later = s.view(slardar).move_speed;
    assert!(midway > later && midway < unslowed);
}

#[test]
fn slardar_shard_slithereen_crush_does_not_shorten_active_corrosive_haze() {
    let (mut s, [slardar, axe]) = arena_of([
        me().level(6)
            .skills(&[(Ab::SLITHEREEN_CRUSH, 1), (Ab::CORROSIVE_HAZE, 1)])
            .shard(),
        axe_at(150),
    ]);
    s.hero(slardar)
        .cast_on(Ab::CORROSIVE_HAZE, axe)
        .until_effect(axe, Ef::SLARDAR_AMPLIFY_DAMAGE);
    let rem0 = s
        .view(axe)
        .effect_remaining(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .unwrap();
    assert!(rem0 > 15.s());
    s.hero(slardar).cast(Ab::SLITHEREEN_CRUSH).until_cast();
    let rem1 = s
        .view(axe)
        .effect_remaining(Ef::SLARDAR_AMPLIFY_DAMAGE)
        .unwrap();
    assert!(
        rem1 >= rem0.saturating_sub(550.ms()),
        "Shard Slithereen Crush preserves 18s Corrosive Haze deadline ({rem0:?} -> {rem1:?})"
    );
}

/// Catalog case DotaOSS already matches: it passes in DotaOSS and in live Dota 7.42a (build 6997).
///
/// [Track 1 / Undocumented Hunter #14] Slardar puddle must not trigger Wandering Waters stream speed.
///
/// - Dota `7.42a`: enemy Sven in Slardar's puddle on dry land gets 325 * 0.65 = 211.25 MS.
/// - `DotaOSS`: `in_water` treats Slardar's `GroundWater` puddle as a river stream, granting +48 MS -> 242.45.
/// - Root cause: `crates/dotaoss_server/src/game/systems/stats.rs:1940-1950` + `terrain.rs:93-134`.
#[test]
fn slardar_water_puddle_triggers_wandering_waters_speed() {
    use dotaoss_proto::Fixed;
    use dotaoss_scenarios::helpers::ab_key as ab;
    use dotaoss_scenarios::helpers::hero_key as hero;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [sven, slardar]) = TestServer::arena([
        // On the arena's dry land, away from any river stream.
        Seat::rad(hero("npc_dota_hero_sven"))
            .at(arena_east(350))
            .level(18)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_slardar"))
            .at(arena_east(480))
            .level(18)
            .learn(ab("slardar_slithereen_crush"), 4)
            .disarmed(),
    ])
    .passive()
    .facing_each_other()
    .build();

    s.advance(0.2.s());
    s.observe(sven).move_speed.assert_eq(Fixed::from_int(325));

    s.hero(slardar).cast(ab("slardar_slithereen_crush"));
    s.advance(0.9.s());

    s.observe(sven)
        .move_speed
        // Crush slows 35%, so 325 × 0.65 = 211.25.
        .assert_eq(Fixed::from_ratio(845, 4));
}
