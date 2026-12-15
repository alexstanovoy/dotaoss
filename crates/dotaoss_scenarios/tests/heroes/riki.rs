//! Riki (`npc_dota_hero_riki`) Dota 7.42 behavioral E2E tests.

use std::cell::Cell;

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, ItemId,
    RejectReason, StatusFlags, TalentSlot, Vec2, WorldView,
};
use dotaoss_testkit::{ARENA_EAST, ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::{HOME, arena, fx, home_at, home_dx, passive_arena, pt};

fn riki() -> Seat {
    Seat::rad(HeroId::RIKI).at(HOME)
}

fn pudge(dx: i32) -> Seat {
    Seat::dire(HeroId::PUDGE).at(home_dx(dx))
}

#[test]
fn riki_base_stats_innate_backstab_angle_potency_illusion_break_and_talent() {
    let (mut s, [riki, foe]) = arena([
        riki().items([ItemId::DIFFUSAL_BLADE, ItemId::MANTA]),
        Seat::dire(HeroId::SHADOW_FIEND)
            .at(home_dx(200))
            .level(15)
            .no_auto_attack(),
    ]);
    s.hero(foe).face_toward(home_dx(320)).root_self(30.s());

    let single_hit = |s: &mut TestServer, pos: Vec2| -> (i32, i32) {
        s.hero(foe).set_pools(100, 100);
        let mp0 = s.view(foe).mana;
        s.hero(riki).at(pos);
        let dmg = s
            .measure(foe, |s| {
                let m = s.checkpoint();
                let _ = s.hero(riki).attack(foe);
                s.wait_until(2.s(), "Riki lands one attack", |s| {
                    s.events_for(foe).since(m).damaged(foe).any()
                });
                s.hero(riki).stop();
            })
            .damaged(foe)
            .total();
        (dmg, mp0 - s.view(foe).mana)
    };

    // Behind foe (West of East-facing foe) -> Backstab + +10% Diffusal mana burn potency.
    let (dmg_behind, burn_behind) = single_hit(&mut s, home_dx(120));
    let (dmg_front, burn_front) = single_hit(&mut s, home_dx(280));
    assert!(dmg_behind > dmg_front && burn_behind > burn_front);

    // Break disables Backstab.
    s.apply_pure_break(riki);
    assert!(single_hit(&mut s, home_dx(120)).0 < dmg_behind);
    s.wait_status_end(riki, StatusFlags::BROKEN);

    // L20 talent BackstabMultiplier increases Backstab damage.
    s.hero(riki).level(20).talent("special_bonus_unique_riki_5");
    s.advance(50.ms());
    let (dmg_tal_front, _) = single_hit(&mut s, home_dx(280));
    let (dmg_tal_behind, _) = single_hit(&mut s, home_dx(120));
    assert!(dmg_tal_behind - dmg_tal_front > dmg_behind - dmg_front);

    // Illusion deals NO Backstab bonus damage.
    s.hero(riki).at(home_dx(120)).stop();
    let ills = s.spawn_manta_illusions(riki);
    let ill = ills[0];
    for &extra in &ills[1..] {
        s.hero(riki).destroy(extra);
    }
    s.hero(riki).at(home_dx(-1200)).stop();
    let ill_hit = |s: &mut TestServer, pos: Vec2| {
        s.unit(ill).at(pos);
        s.measure(foe, |s| {
            let m = s.checkpoint();
            let _ = s.unit(ill).attack(foe);
            s.wait_until(2.s(), "illusion attack", |s| {
                s.events_for(foe).since(m).damaged(foe).any()
            });
            s.unit(ill).stop();
        })
        .damaged(foe)
        .total()
    };
    let (ill_behind, ill_front) = (ill_hit(&mut s, home_dx(120)), ill_hit(&mut s, home_dx(280)));
    // Two independent rolls, reduced by Manta and positive armor. No backstab term.
    let v = s.unit_view(ill);
    let difference = dotaoss_testkit::Interval::attack_difference(&v);
    difference.assert_contains(ill_behind - ill_front, "independent attacks");
}

#[test]
fn smoke_screen_silences_blinds_shard_armor_ally_block_talents_and_bkb() {
    let (mut s, [riki, foe, enemy_riki, abaddon]) = passive_arena([
        riki().level(15).learn(Ab::SMOKE_SCREEN, 4),
        pudge(250).level(15).item("item_black_king_bar"),
        Seat::dire(HeroId::RIKI)
            .at(home_at(450, 100))
            .level(6)
            .learn(Ab::BLINK_STRIKE, 1),
        Seat::dire(HeroId::ABADDON)
            .at(home_at(700, -100))
            .level(6)
            .learn(Ab::APHOTIC_SHIELD, 1),
    ]);
    for seat in [riki, foe, abaddon] {
        s.hero(seat).root_self(25.s());
    }
    let (enemy_pos, base_armor) = (s.view(foe).pos, s.view(foe).armor);

    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, enemy_pos)
        .until_cast();
    s.advance(400.ms());
    s.expect_status(foe, StatusFlags::SILENCED);
    assert_eq!(s.view(foe).armor, base_armor);
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.advance(100.ms());
    s.expect_status(foe, StatusFlags::SILENCED);

    // Shard adds -5 armor reduction AND blocks enemy's ally from targeting them.
    s.hero(riki)
        .shard()
        .refresh_hero(true, true)
        .cast_on(Ab::SMOKE_SCREEN, enemy_pos)
        .until_cast();
    s.advance(400.ms());
    assert_eq!(s.view(foe).armor, base_armor - fx(5));
    s.hero(enemy_riki)
        .try_cast_on(Ab::BLINK_STRIKE, foe)
        .expect_rejected(RejectReason::WrongTargetKind);

    // L15 talent reduces Smoke Screen cooldown 13s -> 10s.
    s.hero(riki)
        .talent("special_bonus_unique_riki_3")
        .refresh_hero(true, true)
        .cast_on(Ab::SMOKE_SCREEN, home_dx(-250))
        .until_cast();
    let cd = s.view(riki).ability_cooldown_remaining(Ab::SMOKE_SCREEN);
    assert!(cd <= 10.1.s() && cd >= 9.5.s(), "cd={cd:?}");

    // Old cloud expires; BKB blocks Smoke Screen silence.
    s.advance(7.5.s());
    s.expect_no_status(foe, StatusFlags::SILENCED);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(riki)
        .refresh_hero(true, true)
        .cast_on(Ab::SMOKE_SCREEN, enemy_pos)
        .until_cast();
    s.advance(400.ms());
    s.expect_no_status(foe, StatusFlags::SILENCED);
}

#[test]
fn blink_strike_root_bkb_ally_cloak_talents_landing_and_item_procs() {
    let (mut s, [riki, foe, ally]) = arena([
        riki()
            .level(25)
            .skills(&[(Ab::BLINK_STRIKE, 4), (Ab::CLOAK_AND_DAGGER, 3)])
            .items([ItemId::DIFFUSAL_BLADE, ItemId::DESOLATOR]),
        pudge(500)
            .level(20)
            .item("item_black_king_bar")
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .at(home_at(200, 250))
            .level(10)
            .no_auto_attack(),
    ]);
    s.hero(foe).face_toward(home_dx(620)).root_self(20.s());

    // Disabled by Root.
    s.hero(foe).control(riki, ControlKind::Root, 1.s());
    s.hero(riki)
        .try_cast_on(Ab::BLINK_STRIKE, foe)
        .expect_rejected(RejectReason::Disabled);
    s.wait_status_end(riki, StatusFlags::ROOTED);

    // Lands ~55u behind facing, deals damage + Diffusal + Desolator + slow.
    let (foe_pos, hp0, mp0, armor0) = {
        let v = s.view(foe);
        (v.pos, v.hp, v.mana, v.armor)
    };
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, foe).until_cast();
    s.advance(200.ms());
    assert!(s.view(riki).pos.within(foe_pos - pt(55, 0), fx(15)));
    assert!(s.view(foe).hp < hp0 && s.view(foe).mana < mp0 && s.view(foe).armor < armor0);
    s.expect_effect(foe, Ef::RIKI_BLINKSTRIKE_SLOW);

    // Pierces BKB: blinks behind and deals physical damage.
    s.hero(riki).at(HOME).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let bkb_hp0 = s.view(foe).hp;
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, foe).until_cast();
    s.advance(200.ms());
    assert!(s.view(foe).hp < bkb_hp0);

    // Ally jump deals 0 damage and preserves Cloak and Dagger invisibility.
    s.hero(riki).stop();
    s.hero(foe).at(home_dx(2000));
    s.wait_until(4.5.s(), "Riki fades into Cloak and Dagger", |s| {
        s.view(riki).is_invisible()
    });
    let ally_hp0 = s.view(ally).hp;
    s.hero(riki)
        .refresh_hero(true, true)
        .cast_on(Ab::BLINK_STRIKE, ally)
        .until_cast();
    s.advance(200.ms());
    assert_eq!(s.view(ally).hp, ally_hp0);
    assert!(s.view(riki).is_invisible());

    // L20 cooldown (-1s -> 3s) and L25 cast range (+500 -> 1400).
    s.hero(riki)
        .at(HOME)
        .talent("special_bonus_unique_riki_5")
        .talent("special_bonus_unique_riki_9")
        .refresh_hero(true, true);
    s.hero(ally).at(home_dx(1350)).stop();
    s.advance(50.ms());
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, ally).until_cast();
    assert!(s.view(riki).pos.within(home_dx(1350), fx(120)));
    let cd = s.view(riki).ability_cooldown_remaining(Ab::BLINK_STRIKE);
    assert!(cd <= 3.1.s() && cd >= 2.5.s(), "cd={cd:?}");
}

#[test]
fn tricks_of_the_trade_phase_smoke_scepter_pocket_and_on_hit_procs() {
    let (mut s, [riki, foe, ally]) = arena([
        riki()
            .level(25)
            .skills(&[(Ab::SMOKE_SCREEN, 1), (Ab::TRICKS_OF_THE_TRADE, 4)])
            .items([
                ItemId::DIFFUSAL_BLADE,
                ItemId::DESOLATOR,
                ItemId::MORBID_MASK,
                ItemId::DAEDALUS,
                ItemId::SKULL_BASHER,
            ])
            .pools(40, 100),
        pudge(150).level(25).no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .at(home_dx(300))
            .level(10)
            .no_auto_attack(),
    ]);
    let (riki_hp0, foe_pos, foe_hp0, foe_mp0, foe_arm0) = {
        let fv = s.view(foe);
        (s.view(riki).hp, fv.pos, fv.hp, fv.mana, fv.armor)
    };

    let m0 = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, foe_pos)
        .until_cast();
    // Dota 7.42a build 6997: Tricks conceals Riki without the invisible status.
    s.wait_until(0.6.s(), "Riki phased out during Tricks", |s| {
        s.view(riki).has_status(StatusFlags::INVULNERABLE)
            && s.view(riki).has_status(StatusFlags::OUT_OF_GAME)
    });
    // Casting Smoke Screen during Tricks does NOT cancel Tricks.
    s.hero(riki).cast_on(Ab::SMOKE_SCREEN, foe_pos).until_cast();
    s.advance(150.ms());
    s.expect_status(riki, StatusFlags::INVULNERABLE);
    s.expect_status(foe, StatusFlags::SILENCED);
    s.wait_for_channel_end(riki, 2.5.s());
    assert!(s.view(foe).hp < foe_hp0 - 300);
    assert!(s.view(foe).mana < foe_mp0 && s.view(foe).armor < foe_arm0);
    assert!(s.view(riki).hp > riki_hp0 + 100);

    // Run 2 more Tricks channels so PRD guarantees Crit (30%) and Bash (25%).
    let mut saw_bash = false;
    for _ in 0..2 {
        s.hero(foe).set_pools(100, 100);
        s.hero(riki)
            .refresh_hero(true, true)
            .cast_on(Ab::TRICKS_OF_THE_TRADE, foe_pos)
            .until_cast();
        if s.wait_until_opt(2.2.s(), |s| s.view(foe).is_stunned()) {
            saw_bash = true;
        }
        s.wait_for_channel_end(riki, 2.5.s());
    }
    assert!(
        s.events_for(foe)
            .since(m0)
            .all()
            .any(|ev| matches!(ev.kind, EventKind::Damaged { critical: true, .. })),
        "Tricks triggers Daedalus crit"
    );
    assert!(saw_bash, "Tricks triggers Skull Basher stun");

    // L25 cooldown (-4s -> 8s) + Scepter cast range 900 + pocket inside ally (+15% MS, follows ally).
    s.hero(riki)
        .at(HOME)
        .talent("special_bonus_unique_riki_6")
        .scepter()
        .refresh_hero(true, true);
    s.hero(ally).at(home_dx(850)).stop();
    s.advance(50.ms());
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ally)
        .until_cast();
    s.wait_status(riki, StatusFlags::INVULNERABLE);
    assert_eq!(s.view(ally).move_speed, Fixed::from_ratio(37_375, 100));
    let moved = s.view(ally).pos + pt(150, 0);
    s.hero(ally).at(moved).stop();
    s.advance(100.ms());
    assert_eq!(s.view(riki).pos, s.view(ally).pos);
    assert!(
        s.view(riki)
            .ability_cooldown_remaining(Ab::TRICKS_OF_THE_TRADE)
            <= 8.1.s()
    );
}

#[test]
fn cloak_and_dagger_fade_talent_ms_break_and_kill_bonus_xp() {
    let (mut s, [riki, ally, foe]) = TestServer::arena([
        riki()
            .level(18)
            .skills(&[(Ab::SMOKE_SCREEN, 1), (Ab::CLOAK_AND_DAGGER, 3)]),
        Seat::rad(HeroId::SVEN)
            .at(home_dx(200))
            .level(10)
            .item(ItemId::DAGON),
        pudge(900).level(1),
    ])
    .with_fog()
    .with_spectator()
    .build();
    let base_ms = s.view(riki).move_speed;

    // Initial fade, break invis via attack, verify R3 exact 2.0s fade delay.
    s.wait_until(4.5.s(), "initial Cloak fade", |s| {
        s.view(riki).is_invisible()
    });
    s.hero(foe).at(home_dx(120)).disarm_self(10.s());
    let _ = s.hero(riki).attack(foe);
    s.wait_until(1.5.s(), "attack breaks invis", |s| {
        !s.view(riki).is_invisible()
    });
    s.hero(riki).stop();
    s.hero(foe).at(home_dx(900)).stop();
    s.advance(1.s());
    assert!(!s.view(riki).is_invisible());
    s.wait_until(1.5.s(), "invisible after R3 2.0s fade", |s| {
        s.view(riki).is_invisible()
    });
    assert!(!s.can_see(foe, riki));

    // L10 talent grants +10% MS while invisible (315 * 1.10 = 346.5); Smoke Screen keeps invis.
    s.hero(riki).talent("special_bonus_unique_riki_8");
    s.advance(100.ms());
    assert_eq!(s.view(riki).move_speed, Fixed::from_ratio(3465, 10));
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, home_dx(-550))
        .until_cast();
    s.advance(200.ms());
    assert!(s.view(riki).is_invisible());

    // Break reveals Riki and removes invis MS bonus, then resumes after Break.
    s.apply_pure_break(riki);
    s.advance(50.ms());
    assert!(!s.view(riki).is_invisible() && s.view(riki).move_speed == base_ms);
    s.wait_until(6.s(), "invis resumes after Break", |s| {
        s.view(riki).is_invisible()
    });

    // Attacking breaks invis and hero kill grants +300 bonus XP at R3.
    s.hero(foe)
        .at(home_dx(120))
        .stop()
        .disarm_self(10.s())
        .set_pools(25, 100);
    let xp_before = s.full_view().seat_player(riki).unwrap().xp;
    let _ = s.hero(riki).attack(foe);
    s.wait_until(1.5.s(), "attack breaks Cloak", |s| {
        !s.view(riki).is_invisible()
    });
    s.hero(ally).at(home_dx(-3000));
    s.wait_until(5.s(), "Riki kills foe", |s| !s.is_alive(foe));
    assert_eq!(
        s.full_view().seat_player(riki).unwrap().xp - xp_before,
        dotaoss_core::hero_kill_xp(0, 0, 1) + 300
    );
}

#[test]
fn cloak_and_dagger_assist_bonus_xp() {
    let (mut s, [riki, ally, foe]) = TestServer::arena([
        riki().level(6).learn(Ab::CLOAK_AND_DAGGER, 1),
        Seat::rad(HeroId::SVEN)
            .at(home_dx(150))
            .level(10)
            .item(ItemId::DAGON),
        Seat::dire(HeroId::SHADOW_FIEND)
            .at(home_dx(120))
            .level(1)
            .no_auto_attack(),
    ])
    .with_spectator()
    .build();
    let xp0 = s.full_view().seat_player(riki).unwrap().xp;
    let m_hit = s.checkpoint();
    let _ = s.hero(riki).attack(foe);
    s.wait_until(2.s(), "Riki hits foe for assist credit", |s| {
        s.events_for(foe).since(m_hit).damaged(foe).any()
    });
    s.hero(riki).at(home_dx(-2500)).stop();
    s.hero(foe).damage(350, DamageKind::Pure);
    s.hero(ally).use_item_on(ItemId::DAGON, foe).until_cast();
    s.wait_until(1.s(), "ally kills foe", |s| !s.is_alive(foe));
    assert_eq!(s.full_view().seat_player(riki).unwrap().xp - xp0, 50);
}

#[test]
fn smoke_screen_and_blink_strike_cast_at_eldwurms_edda_fifth_rank() {
    for ab in [Ab::SMOKE_SCREEN, Ab::BLINK_STRIKE] {
        let (mut s, [riki, foe]) = arena([
            riki().level(7).learn(ab, 4).item(ItemId::ELDWURMS_EDDA),
            pudge(250).level(15).no_auto_attack(),
        ]);
        s.hero(riki).consume_edda(ab);
        s.advance(50.ms());
        assert_eq!(s.view(riki).ability_level(ab), Some(5));
        if ab == Ab::SMOKE_SCREEN {
            let fpos = s.view(foe).pos;
            s.hero(riki).cast_on(ab, fpos).until_cast();
            s.advance(400.ms());
            s.expect_status(foe, StatusFlags::SILENCED);
        } else {
            let hp0 = s.view(foe).hp;
            s.hero(riki).cast_on(ab, foe).until_cast();
            s.advance(200.ms());
            assert!(s.view(foe).hp < hp0);
        }
    }
}

#[test]
fn riki_smoke_screen_publishes_its_visible_zone_with_a_private_timer() {
    let (mut s, [riki, axe]) = arena([
        Seat::rad(HeroId::RIKI).learn(Ab::SMOKE_SCREEN, 1),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ]);
    let center = arena_east(200);
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, center)
        .until_effect(axe, Ef::RIKI_SMOKE_SCREEN);
    let zone = |v: &WorldView| {
        v.ground_zones
            .iter()
            .find(|z| z.ability == Ab::SMOKE_SCREEN && z.center == center && z.radius == 400)
            .map(|z| z.remaining_ticks)
    };
    assert_eq!(zone(&s.view_of(riki)), Some(dotaoss_proto::Ticks::new(135)));
    assert_eq!(zone(&s.view_of(axe)), Some(dotaoss_proto::Ticks::ZERO));
}

#[test]
fn riki_scepter_tricks_of_the_trade_ground_cast_gets_ally_bonus() {
    let (mut s, [riki, sven]) = arena([
        Seat::rad(HeroId::RIKI)
            .level(6)
            .learn(Ab::TRICKS_OF_THE_TRADE, 1)
            .scepter(),
        Seat::dire(HeroId::SVEN).east(150).no_auto_attack(),
    ]);
    s.hero(sven).root_self(10.s());
    let phase_ticks = Cell::new(0u32);
    let log = s.measure(riki, |s| {
        s.hero(riki)
            .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
            .until_cast();
        s.wait_until(4.s(), "Tricks phase finishes", |s| {
            if s.view(riki).has_effect(Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE) {
                phase_ticks.set(phase_ticks.get() + 1);
                false
            } else {
                phase_ticks.get() > 0
            }
        });
    });
    let attacks = log.damaged(sven).by_attack().positive().count();
    let backstabs = log
        .damaged(sven)
        .by(Ab::RIKI_INNATE_BACKSTAB)
        .positive()
        .count();
    assert_eq!((attacks, backstabs, phase_ticks.get()), (4, 4, 60));
}

#[test]
fn riki_l15_tricks_talent_scales_only_base_damage() {
    let measure = |with_talent: bool| {
        let (mut s, [riki, sven]) = arena([
            Seat::rad(HeroId::RIKI)
                .level(15)
                .learn(Ab::TRICKS_OF_THE_TRADE, 4)
                .items([ItemId::RAPIER; 2]),
            Seat::dire(HeroId::SVEN)
                .east(350)
                .level(25)
                .no_auto_attack(),
        ]);
        if with_talent {
            s.hero(riki).talent(TalentSlot(3));
        }
        s.hero(sven).root_self(10.s());
        // Exclude both Rapiers (100 base + 250 attack each). Only 15% of
        // white damage is added by the talent before armor.
        let white = s.view(riki).attack_damage_min - 2 * (100 + 250);
        let extra = dotaoss_core::Damage::whole(white * 15 / 100)
            .mitigate(DamageKind::Physical, s.view(sven).armor, 0)
            .health();
        let hit = s
            .measure(sven, |s| {
                let mark = s.checkpoint();
                s.hero(riki)
                    .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
                    .until_cast();
                s.wait_until(1.5.s(), "Tricks hits Sven", |s| {
                    s.events_for(sven)
                        .since(mark)
                        .damaged(sven)
                        .by_attack()
                        .any()
                });
            })
            .damaged(sven)
            .by_attack()
            .amounts()[0];
        (hit, extra)
    };
    let (boosted, extra) = measure(true);
    // Subtracting two ceiled physical packets can floor or ceil the extra damage.
    let delta = boosted - measure(false).0;
    assert!((extra.to_int()..=-(-extra).to_int()).contains(&delta));
}

/// Dota keeps Tricks of the Trade ready while Riki is rooted.
/// `crates/dotaoss_server/src/game/systems/riki.rs:158` accepts the ground cast under root
/// and starts the channel. Rule class is cast eligibility under root.
#[test]
fn dotaoss_bug_tricks_of_the_trade_is_unavailable_while_riki_is_rooted() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::ControlKind;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [riki]) = TestServer::arena([Seat::rad(HeroId::RIKI)
        .learn(Ab::TRICKS_OF_THE_TRADE, 1)
        .passive()])
    .build();
    s.hero(riki).control(riki, ControlKind::Root, 3.s());
    s.observe(riki).rooted.assert_true();
    s.hero(riki)
        .try_cast_on(Ab::TRICKS_OF_THE_TRADE, arena_east(200))
        .allow_rejected();
    s.advance(700.ms());
    s.observe(riki)
        .ability(Ab::TRICKS_OF_THE_TRADE)
        .cooldown
        .assert_eq(0.s());
}

/// Riki is ethereal and invulnerable during Tricks of the Trade.
#[test]
fn dotaoss_bug_tricks_of_the_trade_makes_riki_ethereal() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [riki]) = TestServer::arena([Seat::rad(HeroId::RIKI)
        .learn(Ab::TRICKS_OF_THE_TRADE, 1)
        .passive()])
    .build();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, arena_east(160))
        .until_cast();
    s.advance(166.ms());
    let channeling = s.observe(riki);
    channeling.invulnerable.assert_true();
    channeling.ethereal.assert_true();
}
