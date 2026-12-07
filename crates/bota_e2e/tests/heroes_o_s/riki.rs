//! Riki (`npc_dota_hero_riki`) Dota 7.42 behavioral E2E tests.

use std::cell::Cell;

use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, EventKind, Fixed, HeroId, ItemId,
    RejectReason, StatusFlags, TalentSlot, Vec2, WorldView,
};
use bota_testkit::{ARENA_EAST, ARENA_WEST, Seat, TestServer, arena_east, ms, secs};

use super::{HOME, arena, fx, home_at, home_dx, passive_arena, pt};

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
            .disarmed(),
    ]);
    s.hero(foe).face_toward(home_dx(320)).root_self(secs(30.0));

    let single_hit = |s: &mut TestServer, pos: Vec2| -> (i32, i32) {
        s.hero(foe).set_pools(100, 100);
        let mp0 = s.view(foe).mana;
        s.hero(riki).at(pos);
        let dmg = s
            .measure(foe, |s| {
                let m = s.checkpoint();
                let _ = s.hero(riki).attack(foe);
                s.wait_until(secs(2.0), "Riki lands one attack", |s| {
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
    s.advance(ms(50));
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
            s.wait_until(secs(2.0), "illusion attack", |s| {
                s.events_for(foe).since(m).damaged(foe).any()
            });
            s.unit(ill).stop();
        })
        .damaged(foe)
        .total()
    };
    let (ill_behind, ill_front) = (ill_hit(&mut s, home_dx(120)), ill_hit(&mut s, home_dx(280)));
    assert!((ill_behind - ill_front).abs() <= 15);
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
        s.hero(seat).root_self(secs(25.0));
    }
    let (enemy_pos, base_armor) = (s.view(foe).pos, s.view(foe).armor);

    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, enemy_pos)
        .until_cast();
    s.advance(ms(400));
    s.expect_status(foe, StatusFlags::SILENCED);
    assert_eq!(s.view(foe).armor, base_armor);
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, foe)
        .until_cast();
    s.advance(ms(100));
    s.expect_status(foe, StatusFlags::SILENCED);

    // Shard adds -5 armor reduction AND blocks enemy's ally from targeting them.
    s.hero(riki)
        .shard()
        .refresh_hero(true, true)
        .cast_on(Ab::SMOKE_SCREEN, enemy_pos)
        .until_cast();
    s.advance(ms(400));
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
    assert!(cd <= secs(10.1) && cd >= secs(9.5), "cd={cd:?}");

    // Old cloud expires; BKB blocks Smoke Screen silence.
    s.advance(secs(7.5));
    s.expect_no_status(foe, StatusFlags::SILENCED);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(riki)
        .refresh_hero(true, true)
        .cast_on(Ab::SMOKE_SCREEN, enemy_pos)
        .until_cast();
    s.advance(ms(400));
    s.expect_no_status(foe, StatusFlags::SILENCED);
}

#[test]
fn blink_strike_root_bkb_ally_cloak_talents_landing_and_item_procs() {
    let (mut s, [riki, foe, ally]) = arena([
        riki()
            .level(25)
            .skills(&[(Ab::BLINK_STRIKE, 4), (Ab::CLOAK_AND_DAGGER, 3)])
            .items([ItemId::DIFFUSAL_BLADE, ItemId::DESOLATOR]),
        pudge(500).level(20).item("item_black_king_bar").disarmed(),
        Seat::rad(HeroId::SVEN)
            .at(home_at(200, 250))
            .level(10)
            .disarmed(),
    ]);
    s.hero(foe).face_toward(home_dx(620)).root_self(secs(20.0));

    // Disabled by Root.
    s.hero(foe).control(riki, ControlKind::Root, secs(1.0));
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
    s.advance(ms(200));
    assert!(s.view(riki).pos.within(foe_pos - pt(55, 0), fx(15)));
    assert!(s.view(foe).hp < hp0 && s.view(foe).mana < mp0 && s.view(foe).armor < armor0);
    s.expect_effect(foe, Ef::RIKI_BLINKSTRIKE_SLOW);

    // Pierces BKB: blinks behind and deals physical damage.
    s.hero(riki).at(HOME).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let bkb_hp0 = s.view(foe).hp;
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, foe).until_cast();
    s.advance(ms(200));
    assert!(s.view(foe).hp < bkb_hp0);

    // Ally jump deals 0 damage and preserves Cloak and Dagger invisibility.
    s.hero(riki).stop();
    s.hero(foe).at(home_dx(2000));
    s.wait_until(secs(4.5), "Riki fades into Cloak and Dagger", |s| {
        s.view(riki).is_invisible()
    });
    let ally_hp0 = s.view(ally).hp;
    s.hero(riki)
        .refresh_hero(true, true)
        .cast_on(Ab::BLINK_STRIKE, ally)
        .until_cast();
    s.advance(ms(200));
    assert_eq!(s.view(ally).hp, ally_hp0);
    assert!(s.view(riki).is_invisible());

    // L20 cooldown (-1s -> 3s) and L25 cast range (+500 -> 1400).
    s.hero(riki)
        .at(HOME)
        .talent("special_bonus_unique_riki_5")
        .talent("special_bonus_unique_riki_9")
        .refresh_hero(true, true);
    s.hero(ally).at(home_dx(1350)).stop();
    s.advance(ms(50));
    s.hero(riki).cast_on(Ab::BLINK_STRIKE, ally).until_cast();
    assert!(s.view(riki).pos.within(home_dx(1350), fx(120)));
    let cd = s.view(riki).ability_cooldown_remaining(Ab::BLINK_STRIKE);
    assert!(cd <= secs(3.1) && cd >= secs(2.5), "cd={cd:?}");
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
        pudge(150).level(25).disarmed(),
        Seat::rad(HeroId::SVEN)
            .at(home_dx(300))
            .level(10)
            .disarmed(),
    ]);
    let (riki_hp0, foe_pos, foe_hp0, foe_mp0, foe_arm0) = {
        let fv = s.view(foe);
        (s.view(riki).hp, fv.pos, fv.hp, fv.mana, fv.armor)
    };

    let m0 = s.checkpoint();
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, foe_pos)
        .until_cast();
    s.wait_until(secs(0.6), "Riki phased out during Tricks", |s| {
        s.view(riki).has_status(StatusFlags::INVULNERABLE) && s.view(riki).is_invisible()
    });
    // Casting Smoke Screen during Tricks does NOT cancel Tricks.
    s.hero(riki).cast_on(Ab::SMOKE_SCREEN, foe_pos).until_cast();
    s.advance(ms(150));
    s.expect_status(riki, StatusFlags::INVULNERABLE);
    s.expect_status(foe, StatusFlags::SILENCED);
    s.wait_for_channel_end(riki, secs(2.5));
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
        if s.wait_until_opt(secs(2.2), |s| s.view(foe).is_stunned()) {
            saw_bash = true;
        }
        s.wait_for_channel_end(riki, secs(2.5));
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
    s.advance(ms(50));
    s.hero(riki)
        .cast_on(Ab::TRICKS_OF_THE_TRADE, ally)
        .until_cast();
    s.wait_status(riki, StatusFlags::INVULNERABLE);
    assert_eq!(s.view(ally).move_speed, Fixed::from_ratio(37_375, 100));
    let moved = s.view(ally).pos + pt(150, 0);
    s.hero(ally).at(moved).stop();
    s.advance(ms(100));
    assert_eq!(s.view(riki).pos, s.view(ally).pos);
    assert!(
        s.view(riki)
            .ability_cooldown_remaining(Ab::TRICKS_OF_THE_TRADE)
            <= secs(8.1)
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
    s.wait_until(secs(4.5), "initial Cloak fade", |s| {
        s.view(riki).is_invisible()
    });
    s.hero(foe).at(home_dx(120)).disarm_self(secs(10.0));
    let _ = s.hero(riki).attack(foe);
    s.wait_until(secs(1.5), "attack breaks invis", |s| {
        !s.view(riki).is_invisible()
    });
    s.hero(riki).stop();
    s.hero(foe).at(home_dx(900)).stop();
    s.advance(secs(1.0));
    assert!(!s.view(riki).is_invisible());
    s.wait_until(secs(1.5), "invisible after R3 2.0s fade", |s| {
        s.view(riki).is_invisible()
    });
    assert!(!s.can_see(foe, riki));

    // L10 talent grants +10% MS while invisible (315 * 1.10 = 346.5); Smoke Screen keeps invis.
    s.hero(riki).talent("special_bonus_unique_riki_8");
    s.advance(ms(100));
    assert_eq!(s.view(riki).move_speed, Fixed::from_ratio(3465, 10));
    s.hero(riki)
        .cast_on(Ab::SMOKE_SCREEN, home_dx(-550))
        .until_cast();
    s.advance(ms(200));
    assert!(s.view(riki).is_invisible());

    // Break reveals Riki and removes invis MS bonus, then resumes after Break.
    s.apply_pure_break(riki);
    s.advance(ms(50));
    assert!(!s.view(riki).is_invisible() && s.view(riki).move_speed == base_ms);
    s.wait_until(secs(6.0), "invis resumes after Break", |s| {
        s.view(riki).is_invisible()
    });

    // Attacking breaks invis and hero kill grants +300 bonus XP at R3.
    s.hero(foe)
        .at(home_dx(120))
        .stop()
        .disarm_self(secs(10.0))
        .set_pools(25, 100);
    let xp_before = s.full_view().seat_player(riki).unwrap().xp;
    let _ = s.hero(riki).attack(foe);
    s.wait_until(secs(1.5), "attack breaks Cloak", |s| {
        !s.view(riki).is_invisible()
    });
    s.hero(ally).at(home_dx(-3000));
    s.wait_until(secs(5.0), "Riki kills foe", |s| !s.is_alive(foe));
    assert_eq!(
        s.full_view().seat_player(riki).unwrap().xp - xp_before,
        bota_core::hero_kill_xp(0, 0, 1) + 300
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
            .disarmed(),
    ])
    .with_spectator()
    .build();
    let xp0 = s.full_view().seat_player(riki).unwrap().xp;
    let m_hit = s.checkpoint();
    let _ = s.hero(riki).attack(foe);
    s.wait_until(secs(2.0), "Riki hits foe for assist credit", |s| {
        s.events_for(foe).since(m_hit).damaged(foe).any()
    });
    s.hero(riki).at(home_dx(-2500)).stop();
    s.hero(foe).damage(350, DamageKind::Pure);
    s.hero(ally).use_item_on(ItemId::DAGON, foe).until_cast();
    s.wait_until(secs(1.0), "ally kills foe", |s| !s.is_alive(foe));
    assert_eq!(s.full_view().seat_player(riki).unwrap().xp - xp0, 50);
}

#[test]
fn smoke_screen_and_blink_strike_cast_at_eldwurms_edda_fifth_rank() {
    for ab in [Ab::SMOKE_SCREEN, Ab::BLINK_STRIKE] {
        let (mut s, [riki, foe]) = arena([
            riki().level(7).learn(ab, 4).item(ItemId::ELDWURMS_EDDA),
            pudge(250).level(15).disarmed(),
        ]);
        s.hero(riki).consume_edda(ab);
        s.advance(ms(50));
        assert_eq!(s.view(riki).ability_level(ab), Some(5));
        if ab == Ab::SMOKE_SCREEN {
            let fpos = s.view(foe).pos;
            s.hero(riki).cast_on(ab, fpos).until_cast();
            s.advance(ms(400));
            s.expect_status(foe, StatusFlags::SILENCED);
        } else {
            let hp0 = s.view(foe).hp;
            s.hero(riki).cast_on(ab, foe).until_cast();
            s.advance(ms(200));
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
    assert_eq!(zone(&s.view_of(riki)), Some(135));
    assert_eq!(zone(&s.view_of(axe)), Some(0));
}

#[test]
fn riki_scepter_tricks_of_the_trade_ground_cast_gets_ally_bonus() {
    let (mut s, [riki, sven]) = arena([
        Seat::rad(HeroId::RIKI)
            .level(6)
            .learn(Ab::TRICKS_OF_THE_TRADE, 1)
            .scepter(),
        Seat::dire(HeroId::SVEN).east(150).disarmed(),
    ]);
    s.hero(sven).root_self(secs(10.0));
    let phase_ticks = Cell::new(0u32);
    let log = s.measure(riki, |s| {
        s.hero(riki)
            .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
            .until_cast();
        s.wait_until(secs(4.0), "Tricks phase finishes", |s| {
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
fn riki_l15_tricks_base_attack_damage_talent_scales_off_bonus_damage() {
    let measure = |with_talent: bool| -> i32 {
        let (mut s, [riki, sven]) = arena([
            Seat::rad(HeroId::RIKI)
                .level(15)
                .learn(Ab::TRICKS_OF_THE_TRADE, 4)
                .items([ItemId::RAPIER; 2]),
            Seat::dire(HeroId::SVEN).east(350).level(25).disarmed(),
        ]);
        if with_talent {
            s.hero(riki).talent(TalentSlot(3));
        }
        s.hero(sven).root_self(secs(10.0));
        s.measure(sven, |s| {
            let mark = s.checkpoint();
            s.hero(riki)
                .cast_on(Ab::TRICKS_OF_THE_TRADE, ARENA_WEST)
                .until_cast();
            s.wait_until(secs(1.5), "Tricks hits Sven", |s| {
                s.events_for(sven)
                    .since(mark)
                    .damaged(sven)
                    .by_attack()
                    .any()
            });
        })
        .damaged(sven)
        .by_attack()
        .amounts()[0]
    };
    let delta = measure(true) - measure(false);
    assert!(
        (1..=15).contains(&delta),
        "L15 Tricks scales off base dmg only, got delta={delta}"
    );
}
