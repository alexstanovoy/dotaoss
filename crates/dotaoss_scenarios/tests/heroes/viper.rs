//! Protocol-only causal E2E tests for Viper (`npc_dota_hero_viper`).
//!
//! Note: `viper_state_contributes_to_world_hash` stays `KEPT_INTERNAL` in `dotaoss_server`.

use dotaoss_scenarios::helpers::prelude::*;

use dotaoss_core::{NeutralKind, Talent, exact_attack_speed};
use dotaoss_proto::{Order, RejectReason, RulePreset, Target};

fn me() -> Seat {
    Seat::rad(Hero::VIPER)
}

#[test]
fn poison_attack_autocast_stacking_dot_slow_mr_and_shard_building_targeting() {
    let (mut s, [v, foe]) = TestServer::arena([
        me().level(15).learn(Ab::POISON_ATTACK, 4),
        pudge_at(400).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    let (base_mr, base_armor) = (s.view(foe).magic_resist, s.view(foe).armor);

    // Toggle autocast on Poison Attack and land attacks.
    s.hero(v).toggle_auto(Ab::POISON_ATTACK);
    assert!(s.view(v).ability(Ab::POISON_ATTACK).on);
    let mana0 = s.view(v).mana;
    let mark = s.checkpoint();
    s.hero(v).attack(foe);
    s.advance(2.s());
    assert!(s.view(v).mana < mana0);
    let stacks = s
        .view(foe)
        .effect_stacks(Ef::VIPER_POISON_ATTACK_SLOW)
        .unwrap();
    // L4 Poison Attack caps at six stacks. Each landed attack applies one.
    let landed = s.events_for(v).since(mark).damaged(foe).by_attack().count();
    assert!(landed > 0);
    assert_eq!(stacks as usize, landed.min(6));
    let expected_ms = Fixed::from_int(280)
        .mul_ratio(100 - 12 * (stacks as i32), 100)
        .max(Fixed::from_int(100));
    assert_eq!(s.view(foe).move_speed, expected_ms, "Poison Attack slow");
    assert!(s.view(foe).magic_resist < base_mr);

    // Shard + L15 +15% -> stacks to 8 with -1 armor/stack.
    s.hero(v)
        .shard()
        .talent(Talent::PoisonAttackPct)
        .refresh_hero(false, true);
    s.wait_until(10.s(), "8 Poison Attack stacks with Shard", |s| {
        s.view(foe).effect_stacks(Ef::VIPER_POISON_ATTACK_SLOW) == Some(8)
    });
    assert_eq!(s.view(foe).armor, base_armor - Fixed::from_int(8));
    s.hero(v).stop();

    // Building targeting: without Shard fails; with Shard affects enemy tower, rejects allied tower.
    let (mut sb, [vb, _foeb]) =
        arena_facing([me().level(15).learn(Ab::POISON_ATTACK, 4), pudge_at(1500)]);
    let (enemy_id, enemy_pos) = sb
        .view_of(vb)
        .units()
        .find(|u| {
            u.team == Team::Dire
                && u.kind == UnitKind::Tower
                && (u.statuses.bits & Sf::INVULNERABLE) == 0
        })
        .map(|u| (u.id, u.pos))
        .expect("vulnerable Dire tower");
    let allied_id = sb
        .view_of(vb)
        .units()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower)
        .expect("Radiant tower")
        .id;
    let (enemy_tower, allied_tower) = (sb.unit_handle(vb, enemy_id), sb.unit_handle(vb, allied_id));
    sb.hero(vb).at(east(enemy_pos, -400));

    sb.hero(vb)
        .try_cast_on(Ab::POISON_ATTACK, enemy_tower)
        .expect_rejected(RejectReason::WrongTargetKind);
    sb.hero(vb)
        .shard()
        .try_cast_on(Ab::POISON_ATTACK, allied_tower)
        .expect_rejected(RejectReason::WrongTargetKind);
    sb.hero(vb)
        .cast_on(Ab::POISON_ATTACK, enemy_tower)
        .until_hit();
    sb.expect_effect(enemy_tower, Ef::VIPER_POISON_ATTACK_SLOW);
}

#[test]
fn nethertoxin_ramping_dot_attack_slow_and_l25_expanding_radius() {
    let (mut s, [v, foe]) = TestServer::arena([
        me().level(25)
            .learn(Ab::NETHERTOXIN, 4)
            .talent(Talent::NethertoxinDps)
            .talent(Talent::NethertoxinRadius),
        pudge_at(480),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .passive()
    .build();
    s.hero(v).control(foe, ControlKind::Root, 10.s());
    let base_as = exact_attack_speed(s.view(foe).as_view());

    s.hero(v).cast_on(Ab::NETHERTOXIN, ARENA_WEST).until_cast();
    s.wait_for_no_projectiles(v, 1.s());
    s.expect_no_effect(foe, Ef::VIPER_NETHERTOXIN);

    // L25 talent expands radius (+25 every 0.5s) past 480u within ~2.5s.
    let dmg = s
        .measure(v, |s| {
            s.wait_for_effect(foe, Ef::VIPER_NETHERTOXIN, 3.5.s());
            assert_eq!(
                exact_attack_speed(s.view(foe).as_view()),
                base_as - Fixed::from_int(60)
            );
            s.advance(2.s());
        })
        .damaged(foe)
        .by(Ab::NETHERTOXIN)
        .total();
    assert!(dmg > 0);
}

#[test]
fn corrosive_skin_passive_mr_retaliation_break_and_scepter() {
    let (mut s, [v, foe]) = duel(
        me().level(10)
            .skills(&[(Ab::NETHERTOXIN, 4), (Ab::CORROSIVE_SKIN, 4)])
            .talent(Talent::CorrosiveSkinDps),
        pudge_at(300).item("item_moon_shard"),
    );

    // Passive +25% multiplicative MR at L4 (~4703bp).
    // Use basis points directly to avoid flooring the displayed Q16.16 fraction twice.
    let base = 2500 + s.view(v).attributes.intelligence.mul_ratio(25, 2).to_int();
    assert_eq!(
        s.view(v).magic_resist_bp(),
        10000 - (10000 - base) * 75 / 100
    );
    s.break_passives(v, 1.5.s());
    assert_eq!(s.view(v).magic_resist_bp(), base);
    s.wait_status_end(v, Sf::BROKEN);

    // Enemy damaging Viper within 1200 receives Corrosive Skin (-36 AS + Magical DoT).
    let foe_as0 = exact_attack_speed(s.view(foe).as_view());
    let cs_dmg = s
        .measure(v, |s| {
            s.hit_with_dagon(foe, v);
            s.expect_effect(foe, Ef::VIPER_CORROSIVE_SKIN_SLOW);
            assert_eq!(
                exact_attack_speed(s.view(foe).as_view()),
                foe_as0 - Fixed::from_int(36)
            );
            s.advance(1.2.s());
        })
        .damaged(foe)
        .by(Ab::CORROSIVE_SKIN)
        .total();
    assert!(cs_dmg > 0);

    // Scepter: 4x AS slow (-144) within 500 radius, and standing in Nethertoxin boosts MR.
    s.hero(v).scepter().refresh_hero(false, true);
    s.hit_with_dagon(foe, v);
    assert_eq!(
        exact_attack_speed(s.view(foe).as_view()),
        foe_as0 - Fixed::from_int(144)
    );

    let v_pos = s.view(v).pos;
    s.hero(v).cast_on(Ab::NETHERTOXIN, v_pos).until_cast();
    s.advance(4.2.s());
    assert!(s.view(v).magic_resist_bp() > 10000 - (10000 - base) * 75 / 100);
}

#[test]
fn viper_strike_pierces_bkb_breaks_undispellable_decays_slow_and_l25_talent() {
    let (mut s, [v, foe]) = TestServer::arena([
        me().level(25)
            .learn(Ab::VIPER_STRIKE, 3)
            .talent(Talent::ViperStrikeDuration)
            .talent(Talent::ViperStrikeDps)
            .talent(Talent::ViperStrikeCost),
        pudge_at(400),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .passive()
    .build();
    assert_eq!(s.view(v).ability(Ab::VIPER_STRIKE).mana_cost, Some(100));

    s.activate_bkb(foe);
    let ms0 = s.view(foe).move_speed;
    let dmg = s
        .measure(v, |s| {
            s.hero(v).cast_on(Ab::VIPER_STRIKE, foe).until_cast();
            assert_eq!(
                s.view(v).ability_cooldown_remaining(Ab::VIPER_STRIKE),
                15.0.s()
            );
            s.wait_effect(foe, Ef::VIPER_STRIKE_SLOW);
            assert!(s.view(foe).is_broken());
            let ms_early = s.view(foe).move_speed;
            assert!(ms_early < ms0);
            // Undispellable.
            s.dispel(foe, false, false);
            s.expect_effect(foe, Ef::VIPER_STRIKE_SLOW);
            s.advance(4.s());
            assert!(s.view(foe).move_speed > ms_early);
        })
        .damaged(foe)
        .by(Ab::VIPER_STRIKE)
        .total();
    assert!(dmg > 0);
}

#[test]
fn viper_strike_is_blocked_by_linkens_on_impact() {
    let (mut s, [v, foe]) = duel(
        me().level(6).learn(Ab::VIPER_STRIKE, 1),
        pudge_at(400).item(Item::LINKENS_SPHERE),
    );
    s.hero(v).cast_on(Ab::VIPER_STRIKE, foe).until_cast();
    s.wait_until(1.5.s(), "Linken's absorbs Viper Strike", |s| {
        s.view(foe).item_cooldown(Item::LINKENS_SPHERE) > 0.s()
    });
    s.expect_no_effect(foe, Ef::VIPER_STRIKE_SLOW);
}

#[test]
fn viper_strike_emits_exact_tick_counts_base_and_l10_duration_talent() {
    for (with_talent, expected) in [(false, 6usize), (true, 7usize)] {
        let (mut s, [v, foe]) =
            TestServer::arena([me().level(10).learn(Ab::VIPER_STRIKE, 1), pudge_at(400)])
                .immortal_heroes(true)
                .facing_each_other()
                .passive()
                .build();
        if with_talent {
            s.hero(v).talent(Talent::ViperStrikeDuration);
        }
        let ticks = s
            .measure(v, |s| {
                s.hero(v)
                    .cast_on(Ab::VIPER_STRIKE, foe)
                    .until_effect(foe, Ef::VIPER_STRIKE_SLOW);
                s.wait_for_effect_end(foe, Ef::VIPER_STRIKE_SLOW, 9.s());
            })
            .damaged(foe)
            .by(Ab::VIPER_STRIKE)
            .positive()
            .count();
        assert_eq!(ticks, expected, "with_talent={with_talent}");
    }
}

#[test]
fn nose_dive_scepter_dive_spawns_nethertoxin_and_corrosive_skin_through_break() {
    let (mut s, [v, foe]) = duel(
        me().level(12)
            .skills(&[(Ab::NETHERTOXIN, 3), (Ab::CORROSIVE_SKIN, 4)]),
        pudge_at(500),
    );
    assert_eq!(s.view(v).ability_level(Ab::NOSE_DIVE).unwrap_or(0), 0);
    s.hero(v).scepter();
    assert_eq!(s.view(v).ability_level(Ab::NOSE_DIVE), Some(1));

    // Break Viper: Nose Dive still splashes Corrosive Skin on landing.
    s.break_passives(v, 4.s());
    let dest = arena_east(450);
    s.hero(v)
        .cast_on(Ab::NOSE_DIVE, dest)
        .until_effect(v, Ef::VIPER_NOSE_DIVE);
    s.wait_for_effect_end(v, Ef::VIPER_NOSE_DIVE, 2.s());
    assert!(s.view(v).pos.within(dest, Fixed::from_int(48)));
    assert!(s.ground_zone_count(v, Ab::NETHERTOXIN) >= 1);
    s.expect_effect(foe, Ef::VIPER_CORROSIVE_SKIN_SLOW);
}

#[test]
fn predator_innate_scales_with_missing_hp_bkb_pierce_and_respects_break() {
    let (mut s, [v, foe]) = TestServer::arena([
        me().level(20).talent(Talent::PredatorDamage),
        pudge_at(400).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    s.hero(foe).set_pools(50, 100);
    let predator_dmg = |s: &mut TestServer| {
        ab_dmg(s, v, foe, Ab::PREDATOR, |s| {
            s.hero(v).attack(foe).until_hit().stop();
        })
    };

    assert!(predator_dmg(&mut s) > 0);
    s.activate_bkb(foe);
    assert!(predator_dmg(&mut s) > 0);
    s.break_passives(v, 4.s());
    assert_eq!(predator_dmg(&mut s), 0);
}

#[test]
fn manual_poison_attack_matches_attack_windup_and_cadence() {
    let measure = |manual_orb: bool| {
        let (mut s, [v, foe]) =
            arena_facing([me().level(10).learn(Ab::POISON_ATTACK, 4), pudge_at(400)]);
        let t0 = s.game_time();
        if manual_orb {
            s.hero(v)
                .cast_on(Ab::POISON_ATTACK, foe)
                .until_damage_on(foe);
        } else {
            s.hero(v).attack(foe).until_damage_on(foe);
        }
        s.game_time() - t0
    };
    assert_eq!(measure(false), measure(true));
}

#[test]
fn viper_corrosive_skin_does_not_reflect_back_into_blade_mail() {
    let (mut s, [viper, sven]) = arena_of([
        me().level(7).learn(Ab::CORROSIVE_SKIN, 4).item(Item::HEART),
        Seat::dire(Hero::SVEN)
            .at(ARENA_EAST)
            .level(7)
            .learn(Ab::STORM_BOLT, 1)
            .item("item_blade_mail")
            .refresh(),
    ]);
    s.hero(sven).use_item("item_blade_mail").until_cast();
    s.hero(sven)
        .cast_on(Ab::STORM_BOLT, viper)
        .until_effect(sven, Ef::VIPER_CORROSIVE_SKIN_SLOW);
    s.hero(sven).stop();
    s.hero(viper).stop();
    let (v_hp0, s_hp0) = (s.view(viper).hp, s.view(sven).hp);
    s.advance(2.s());
    assert!(s_hp0 - s.view(sven).hp > 10 && s.view(viper).hp >= v_hp0);
}

#[test]
fn predator_does_not_add_damage_against_a_wounded_neutral_creep() {
    let (mut s, [viper, _axe]) = TestServer::arena([me().level(18).max_abilities(), axe_at(1500)])
        .with_spectator()
        .build();
    let (_cent_h, cent_pos) = s.spawn_camp_neutral(viper, NeutralKind::CentaurKhan);
    s.hero(viper).at(east(cent_pos, -120)).stop();
    let cid = s
        .view_of(viper)
        .units()
        .filter(|u| u.neutral_creep == Some(NeutralKind::CentaurKhan.id()))
        .min_by_key(|u| u.pos.distance_squared(cent_pos))
        .expect("Centaur visible")
        .id;
    s.hero(viper).damage_on(cid, 500, Dk::Pure);
    let log = s.measure(viper, |s| {
        let mark = s.checkpoint();
        s.hero(viper).order(Order::Attack {
            target: Target::Unit(cid),
        });
        s.wait_until(1.5.s(), "Viper hits Centaur", |s| {
            s.events_for(viper)
                .since(mark)
                .damaged_unit(cid)
                .by_attack()
                .any()
        });
    });
    log.damaged_unit(cid)
        .by(Ab::PREDATOR)
        .positive()
        .assert_none();
}

#[test]
fn cyclone_interrupts_viper_nose_dive_and_mirana_leap() {
    let check = |hero_id: Hero, setup: fn(&mut TestServer, SeatHandle, SeatHandle)| {
        let (mut s, [hero, axe]) = arena_of([Seat::rad(hero_id), axe_at(350).item(Item::CYCLONE)]);
        setup(&mut s, hero, axe);
        s.hero(axe).use_item_on(Item::CYCLONE, hero);
        s.wait_status(hero, Sf::INVULNERABLE);
        let at_cyc = s.view(hero).pos;
        s.advance(0.5.s());
        assert_eq!(s.view(hero).pos, at_cyc);
    };
    check(Hero::VIPER, |s, v, _| {
        s.hero(v)
            .level(7)
            .scepter()
            .cast_on(Ab::NOSE_DIVE, arena_east(450))
            .until_effect(v, Ef::VIPER_NOSE_DIVE);
    });
    check(Hero::MIRANA, |s, m, _| {
        s.hero(m)
            .learn(Ab::LEAP, 4)
            .cast(Ab::LEAP)
            .until_effect(m, Ef::MIRANA_LEAP);
    });
}

#[test]
fn dotaoss_bug_viper_illusion_scales_predator_damage_once() {
    let (mut s, [viper, axe]) = arena_of([me().level(10).item(Item::MANTA), axe_at(350)]);
    s.hero(axe).set_pools(40, 100);
    let ill = s.spawn_manta_illusions(viper)[0];
    s.hero(viper).stop();
    let dmgs = s
        .measure(viper, |s| {
            s.unit(ill).attack(axe).until_hit();
            s.advance(70.ms());
        })
        .damaged(axe)
        .by_source(ill.id())
        .by(Ab::PREDATOR)
        .amounts();
    // L10 Predator deals 0.24 + 10 × 0.06 damage per missing percent.
    // Ranged Manta keeps 25% once. At 59–60% missing health both endpoints
    // ceil to 11 after Axe’s three armor (divide by 1.18).
    let post_armor = |missing| (84 * missing * 25 + 11799) / 11800;
    assert_eq!(post_armor(59), post_armor(60));
    assert_eq!(dmgs, [post_armor(60)]);
}

/// H3-252 (M5): `viper_viper_strike` is reflected by Lotus Orb (`Echo Shell`).
#[test]
fn viper_strike_is_reflected_by_lotus_orb() {
    const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
    let (mut s, [viper, axe]) = TestServer::arena([
        me().at(RIVER).level(15).max_abilities(),
        Seat::dire(Hero::AXE)
            .at(east(RIVER, 300))
            .level(15)
            .item(Item::LOTUS_ORB),
    ])
    .preset(RulePreset::SoloMid)
    .seed(15)
    .build();

    s.hero(axe).use_item_on(Item::LOTUS_ORB, axe).until_cast();
    s.hero(viper)
        .cast_on(Ab::VIPER_STRIKE, axe)
        .until_effect(viper, Ef::VIPER_STRIKE_SLOW);
}

/// Dota stuns and phases Viper during Nose Dive.
#[test]
fn dotaoss_bug_nose_dive_stuns_and_phases_viper_during_flight() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let landing = arena_east(560);
    let (mut s, [viper]) =
        TestServer::arena([Seat::rad(HeroId::VIPER).scepter().facing(landing).passive()]).build();
    s.hero(viper).cast_on(Ab::NOSE_DIVE, landing).until_cast();
    s.advance(100.ms());
    s.observe(viper).stunned.assert_true();
    s.observe(viper).phased.assert_true();
}
