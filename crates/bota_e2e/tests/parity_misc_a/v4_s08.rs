//! Dota 7.42a gameplay, item, fog, and replay parity suite (migrated from `parity_v4_s08.rs`, 28 tests).

use std::collections::BTreeSet;

use bota_proto::{
    AbilityId, AbilitySlot, DamageKind, EffectId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    Order, StatusFlags, TalentSlot, Target, Team, UnitKind, UpgradeKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, ScenarioBuilder, SeatSpec, TestServer, arena_east, arena_offset, ms, secs,
};

fn distance_int(a: Vec2, b: Vec2) -> i32 {
    let dx = f64::from(a.x.to_int() - b.x.to_int());
    let dy = f64::from(a.y.to_int() - b.y.to_int());
    dx.hypot(dy).round() as i32
}

#[test]
fn disruptor_electromagnetic_repulsion_ignores_effect_radius() {
    let (mut s, [dis, snip]) = TestServer::arena_duel_at(HeroId::DISRUPTOR, HeroId::SNIPER, 700);
    s.hero(dis)
        .level(6)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(snip)
        .level(6)
        .item(ItemId::DAGON_5)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(700));
    assert_eq!(
        s.view(dis)
            .ability(AbilityId::ELECTROMAGNETIC_REPULSION)
            .cooldown_left,
        0
    );
    let hp0 = s.view(dis).hp;
    s.hero(snip).use_item_on(ItemId::DAGON_5, dis).until_cast();
    s.advance(ms(350));
    assert!(hp0 - s.view(dis).hp >= 400);
    assert_eq!(
        s.view(dis)
            .ability(AbilityId::ELECTROMAGNETIC_REPULSION)
            .cooldown_left,
        0
    );
}

#[test]
fn disruptor_kinetic_field_lets_flying_units_pass_through() {
    let (mut s, [dis, bat]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(arena_offset(-450, 0))
                .level(7)
                .learn(AbilityId::KINETIC_FIELD, 4),
            SeatSpec::dire(HeroId::BATRIDER)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::FIREFLY, 1),
        ])
        .build();
    s.hero(dis)
        .cast_on(AbilityId::KINETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.advance(secs(1.35));
    s.hero(bat).cast(AbilityId::FIREFLY).until_cast();
    assert!(s.view(bat).has_status(StatusFlags::FLYING_MOVEMENT));
    s.hero(bat).move_to(arena_east(900));
    s.advance(secs(2.0));
    assert!(distance_int(s.view(bat).pos, ARENA_WEST) <= 350);
}

#[test]
fn disruptor_thunder_strike_fails_to_grant_continuous_target_vision() {
    let (mut s, [dis, am]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(ARENA_WEST)
                .learn(AbilityId::THUNDER_STRIKE, 1),
            SeatSpec::dire(HeroId::ANTIMAGE)
                .at(arena_east(700))
                .level(7)
                .learn(AbilityId::ANTIMAGE_BLINK, 4),
        ])
        .build();
    s.time_of_day(true);
    s.hero(dis)
        .cast_on(AbilityId::THUNDER_STRIKE, am)
        .until_cast();
    s.wait_for_effect(am, EffectId::THUNDER_STRIKE, secs(0.8));
    s.hero(am)
        .cast_on(AbilityId::ANTIMAGE_BLINK, arena_east(1900))
        .until_cast();
    s.advance(ms(600));
    assert!(s.view(am).has_effect(EffectId::THUNDER_STRIKE));
    assert!(distance_int(s.view(dis).pos, s.view(am).pos) >= 1500);
    assert!(
        s.entity_of(dis, am).is_some(),
        "Thunder Strike grants continuous vision of target"
    );
}

#[test]
fn disruptor_shard_kinetic_field_pushes_trapped_enemy_outward_instead_of_inward() {
    let (mut s, [dis, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DISRUPTOR)
                .at(arena_offset(-450, 0))
                .level(7)
                .learn(AbilityId::KINETIC_FIELD, 4),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(200)),
        ])
        .build();
    s.hero(dis).shard();
    s.hero(sven).root_self(secs(1.2));
    s.hero(dis)
        .cast_on(AbilityId::KINETIC_FIELD, ARENA_WEST)
        .until_cast();
    s.advance(secs(1.3));
    assert!(distance_int(s.view(sven).pos, ARENA_WEST) < 300);
    assert!(!s.view(sven).has_status(StatusFlags::ROOTED));

    s.hero(sven).order(Order::MoveDirection {
        toward: arena_east(800),
    });
    let mut touch_dist = None;
    for _ in 0..45 {
        s.advance(ms(33));
        if s.view(sven)
            .forced
            .is_some_and(|f| f.ability == AbilityId::ELECTROMAGNETIC_REPULSION)
        {
            touch_dist = Some(distance_int(s.view(sven).pos, ARENA_WEST));
            s.hero(sven).stop();
            break;
        }
    }
    let td = touch_dist.expect("Shard Kinetic Field touch repulsion triggered");
    s.advance(ms(500));
    let after = distance_int(s.view(sven).pos, ARENA_WEST);
    assert!(after + 100 < td && after < 250, "touch={td}, after={after}");
}

#[test]
fn grimstroke_stroke_of_fate_counts_illusions_as_heroes() {
    let cast_stroke = |with_illu: bool| -> i32 {
        let (mut s, [grim, sven]) =
            TestServer::arena_duel_at(HeroId::GRIMSTROKE, HeroId::SVEN, 700);
        s.hero(grim)
            .level(7)
            .skills(&[(AbilityId::STROKE_OF_FATE, 4)])
            .toggle_auto(AbilityId::STROKE_OF_FATE);
        s.hero(sven)
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(arena_east(700));
        if with_illu {
            s.hero(sven)
                .item(ItemId::MANTA)
                .use_item(ItemId::MANTA)
                .until_cast();
            s.advance(ms(300));
            let illus = s.illusions_on_team(sven, Team::Dire);
            assert_eq!(illus.len(), 2);
            s.hero(sven).at(arena_east(700)).root_self(secs(10.0));
            s.unit(illus[0])
                .at(arena_east(350))
                .root_self(secs(10.0))
                .disarm_self(secs(10.0));
            s.unit(illus[1])
                .at(arena_offset(700, 800))
                .root_self(secs(10.0))
                .disarm_self(secs(10.0));
        }
        let mark = s.checkpoint();
        s.hero(grim)
            .cast_on(AbilityId::STROKE_OF_FATE, arena_east(900))
            .until_cast();
        s.advance(secs(2.3));
        let hits: Vec<(bota_proto::EntityId, i32)> = s
            .events_for(sven)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::STROKE_OF_FATE)),
                    ..
                } => Some((target, amount)),
                _ => None,
            })
            .collect();
        if with_illu {
            assert_eq!(hits.len(), 2);
        }
        let sven_id = s.entity_of(sven, sven).unwrap();
        hits.into_iter()
            .find_map(|(t, a)| (t == sven_id).then_some(a))
            .expect("real Sven hit")
    };
    let delta = cast_stroke(true) - cast_stroke(false);
    assert!(
        (24..=32).contains(&delta),
        "illusion adds creep bonus (+40 raw ~26-30 post-MR), got delta={delta}"
    );
}

#[test]
fn grimstroke_soulbind_fails_to_duplicate_reflected_spells() {
    let (mut s, [grim, sven, lion, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SOULBIND, 1),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(200)),
            SeatSpec::dire(HeroId::LION)
                .at(arena_east(500))
                .learn(AbilityId::HEX, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_offset(500, 250)),
        ])
        .build();
    s.hero(sven)
        .item(ItemId::LOTUS_ORB)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(lion).root_self(secs(10.0)).disarm_self(secs(10.0));
    s.hero(axe).root_self(secs(10.0)).disarm_self(secs(10.0));

    s.hero(grim).cast_on(AbilityId::SOULBIND, lion).until_cast();
    s.wait_for_effect(lion, EffectId::SOULBIND, secs(0.8));
    assert!(s.view(axe).has_effect(EffectId::SOULBIND));
    s.hero(sven)
        .use_item_on(ItemId::LOTUS_ORB, sven)
        .until_cast();
    s.hero(lion).cast_on(AbilityId::HEX, sven).until_cast();
    s.advance(ms(350));
    assert!(s.view(lion).has_status(StatusFlags::HEXED));
    assert!(s.view(axe).has_status(StatusFlags::HEXED));
}

#[test]
fn grimstroke_soulbind_ignores_primary_status_resistance() {
    let (mut s, [grim, sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SOULBIND, 1),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(400)),
            SeatSpec::dire(HeroId::AXE).at(arena_offset(400, 250)),
        ])
        .build();
    s.hero(sven)
        .item("item_sange_and_yasha")
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    s.hero(axe).root_self(secs(15.0)).disarm_self(secs(15.0));
    assert!(s.view(sven).status_resist > Fixed::ZERO);

    s.hero(grim).cast_on(AbilityId::SOULBIND, sven).until_cast();
    s.wait_for_effect(sven, EffectId::SOULBIND, secs(0.8));
    assert!(s.view(axe).has_effect(EffectId::SOULBIND));
    s.advance(secs(4.7));
    assert!(
        s.view(sven).has_effect(EffectId::SOULBIND) && s.view(axe).has_effect(EffectId::SOULBIND)
    );
    s.advance(secs(0.6));
    assert!(
        !s.view(sven).has_effect(EffectId::SOULBIND) && !s.view(axe).has_effect(EffectId::SOULBIND)
    );
}

#[test]
fn grimstroke_dark_portrait_suffers_illusion_vision_penalty() {
    let (mut s, [grim, sven]) = TestServer::arena_duel_at(HeroId::GRIMSTROKE, HeroId::SVEN, 500);
    s.time_of_day(false);
    s.hero(grim).scepter();
    s.hero(sven)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(500));
    let sven_vis = s.view(sven).vision_radius.unwrap().to_int();
    assert_eq!(sven_vis, 1800);
    s.hero(grim)
        .cast_on(AbilityId::DARK_PORTRAIT, sven)
        .until_cast();
    s.advance(ms(500));
    let portrait_vis = s
        .view_of(grim)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.is_illusion && u.hero == Some(HeroId::SVEN))
        .expect("Dark Portrait Sven illusion")
        .vision_radius
        .unwrap()
        .to_int();
    assert_eq!(portrait_vis, sven_vis);
}

#[test]
fn grimstroke_illusion_ink_trail_grants_zero_damage_reduction_to_grimstroke() {
    for use_portrait in [false, true] {
        let (mut s, [grim, sven]) =
            TestServer::arena_duel_at(HeroId::GRIMSTROKE, HeroId::SVEN, 150);
        s.hero(grim).level(20).disarm_self(secs(30.0));
        if use_portrait {
            s.hero(grim).scepter();
        } else {
            s.hero(grim).item(ItemId::MANTA);
        }
        s.hero(sven)
            .item(ItemId::RAPIER)
            .root_self(secs(30.0))
            .at(arena_east(150));
        let m0 = s.checkpoint();
        s.hero(sven).attack(grim).until_hit();
        s.hero(sven).stop();
        let baseline = s
            .events_for(grim)
            .since(m0)
            .damaged(grim)
            .by_attack()
            .amounts()[0];
        assert!(!s.view(sven).has_effect(EffectId::INK_TRAIL_DEBUFF));

        s.hero(grim).refresh();
        if use_portrait {
            s.hero(grim)
                .at(arena_offset(-400, 0))
                .cast_on(AbilityId::DARK_PORTRAIT, sven)
                .until_cast();
        } else {
            s.hero(grim).use_item(ItemId::MANTA).until_cast();
            s.advance(ms(300));
            let ill = s.illusions_on_team(grim, Team::Radiant)[0];
            s.hero(grim).at(arena_offset(-700, 0));
            s.unit(ill).attack(sven);
        }
        s.wait_for_effect(sven, EffectId::INK_TRAIL_DEBUFF, secs(2.5));
        s.hero(grim).at(ARENA_WEST);
        let grim_pos = s.view(grim).pos;
        let grim_for_sven = s
            .view_of(sven)
            .units
            .iter()
            .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::GRIMSTROKE))
            .min_by_key(|u| (u.pos - grim_pos).length_squared())
            .expect("Grimstroke visible to Sven")
            .id;
        let m1 = s.checkpoint();
        s.hero(sven).order(Order::Attack {
            target: Target::Unit(grim_for_sven),
        });
        s.wait_until(secs(2.0), "Sven hits Grimstroke", |s| {
            s.events_for(grim)
                .since(m1)
                .damaged(grim)
                .by_attack()
                .count()
                >= 1
        });
        s.hero(sven).stop();
        let reduced = s
            .events_for(grim)
            .since(m1)
            .damaged(grim)
            .by_attack()
            .amounts()[0];
        assert!(s.view(sven).has_effect(EffectId::INK_TRAIL_DEBUFF));
        let expected = baseline * 85 / 100;
        assert!(
            (reduced - expected).abs() <= 6,
            "portrait={use_portrait}, base={baseline}, red={reduced}"
        );
    }
}

#[test]
fn grimstroke_soulbind_fails_to_duplicate_items_past_cast_range() {
    let (mut s, [grim, sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::GRIMSTROKE)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::SOULBIND, 1),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(500)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(950)),
        ])
        .build();
    s.hero(grim).item(ItemId::CYCLONE);
    s.hero(sven).root_self(secs(10.0)).disarm_self(secs(10.0));
    s.hero(axe).root_self(secs(10.0)).disarm_self(secs(10.0));
    s.hero(grim).cast_on(AbilityId::SOULBIND, sven).until_cast();
    s.wait_for_effect(sven, EffectId::SOULBIND, secs(0.8));
    assert!(s.view(axe).has_effect(EffectId::SOULBIND));
    s.hero(grim).use_item_on(ItemId::CYCLONE, sven).until_cast();
    s.advance(ms(300));
    assert!(s.view(sven).has_effect(EffectId::CYCLONE));
    assert!(s.view(axe).has_effect(EffectId::CYCLONE));
}

#[test]
fn nyx_shard_vendetta_is_not_hasted_under_slow() {
    let (mut s, [nyx, lion]) = TestServer::arena_duel_at(HeroId::NYX_ASSASSIN, HeroId::LION, 300);
    s.hero(nyx)
        .level(6)
        .skills(&[(AbilityId::VENDETTA, 1)])
        .shard();
    s.hero(lion)
        .skills(&[(AbilityId::HEX, 1)])
        .item("item_gem")
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(nyx).cast(AbilityId::VENDETTA).until_cast();
    assert!(s.view(nyx).has_effect(EffectId::NYX_VENDETTA_FAST));
    s.hero(lion).cast_on(AbilityId::HEX, nyx).until_cast();
    s.wait_for_status(nyx, StatusFlags::HEXED, secs(0.8));
    assert!(s.view(nyx).has_effect(EffectId::NYX_VENDETTA_FAST));
    assert_eq!(s.view(nyx).move_speed.to_int(), 550);
}

#[test]
fn primal_beast_l25_colossal_trample_talent_misimplemented() {
    let measure = |with_talent: bool| -> (i32, i32) {
        let (mut s, [pb, sven]) =
            TestServer::arena_duel_at(HeroId::PRIMAL_BEAST, HeroId::SVEN, 120);
        s.hero(pb).level(25).skills(&[(AbilityId::TRAMPLE, 1)]);
        if with_talent {
            s.hero(pb).talent(TalentSlot(7));
        }
        s.hero(sven)
            .item(ItemId::DIFFUSAL_BLADE)
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(arena_east(120));
        let mark = s.checkpoint();
        s.hero(pb).cast(AbilityId::TRAMPLE).until_cast();
        s.hero(sven)
            .use_item_on(ItemId::DIFFUSAL_BLADE, pb)
            .until_cast();
        let slowed_ms = s.view(pb).move_speed.to_int();
        s.hero(pb).move_to(arena_east(220));
        s.wait_until(secs(1.5), "Trample stomps Sven", |s| {
            s.events_for(sven)
                .since(mark)
                .damaged(sven)
                .by(Inflictor::Ability(AbilityId::TRAMPLE))
                .count()
                >= 1
        });
        let dmg = s
            .events_for(sven)
            .since(mark)
            .damaged(sven)
            .by(Inflictor::Ability(AbilityId::TRAMPLE))
            .amounts()[0];
        (dmg, slowed_ms)
    };
    let (d0, ms0) = measure(false);
    let (d1, ms1) = measure(true);
    assert!(
        d1 == d0 && ms1 >= ms0 + 50 && ms1 >= 180,
        "without=({d0},{ms0}), with=({d1},{ms1})"
    );
}

#[test]
fn primal_beast_rock_throw_grants_no_uproar_stacks() {
    let (mut s, [pb, sven]) = TestServer::arena_duel_at(HeroId::PRIMAL_BEAST, HeroId::SVEN, 650);
    s.hero(pb)
        .level(6)
        .skills(&[(AbilityId::UPROAR, 1)])
        .shard();
    s.hero(sven)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(650));
    assert_eq!(
        s.view(pb)
            .effect_stacks(EffectId::UPROAR_STACKS)
            .unwrap_or(0),
        0
    );
    let mark = s.checkpoint();
    s.hero(pb)
        .cast_on(AbilityId::ROCK_THROW, arena_east(650))
        .until_cast();
    s.advance(secs(2.3));
    assert!(s.ability_damage_since(sven, mark, AbilityId::ROCK_THROW, sven) > 0);
    assert_eq!(s.view(pb).effect_stacks(EffectId::UPROAR_STACKS), Some(2));
}

#[test]
fn primal_beast_onslaught_cannot_be_cancelled_with_stop() {
    let (mut s, [pb, _sven]) = TestServer::arena_duel_at(HeroId::PRIMAL_BEAST, HeroId::SVEN, 2500);
    s.hero(pb).skills(&[(AbilityId::ONSLAUGHT, 1)]);
    s.hero(pb)
        .cast_on(AbilityId::ONSLAUGHT, arena_east(1800))
        .until_cast();
    s.wait_for_effect(pb, EffectId::ONSLAUGHT_RUSH, secs(3.0));
    let pos_at_stop = s.view(pb).pos;
    s.hero(pb).stop();
    s.advance(ms(400));
    assert!(!s.view(pb).has_effect(EffectId::ONSLAUGHT_RUSH));
    assert!(distance_int(s.view(pb).pos, pos_at_stop) <= 40);
}

#[test]
fn primal_beast_scepter_uproar_projectiles_never_splinter() {
    let (mut s, [pb, sven]) = TestServer::arena_duel_at(HeroId::PRIMAL_BEAST, HeroId::SVEN, 150);
    s.hero(pb)
        .level(6)
        .skills(&[(AbilityId::UPROAR, 1)])
        .scepter();
    s.hero(sven).root_self(secs(10.0)).at(arena_east(150));
    s.hero(sven).attack(pb);
    s.wait_until(secs(2.0), "1 Uproar stack", |s| {
        s.view(pb)
            .effect_stacks(EffectId::UPROAR_STACKS)
            .unwrap_or(0)
            >= 1
    });
    s.hero(sven).stop().at(arena_offset(0, 2500));
    s.hero(pb).cast(AbilityId::UPROAR).until_cast();
    let mut seen_ids = BTreeSet::new();
    let mut max_pos_y = 0i32;
    let mut min_neg_y = 0i32;
    for _ in 0..160 {
        s.advance(ms(33));
        for p in &s.view_of(pb).projectiles {
            if p.inflictor == Some(Inflictor::Ability(AbilityId::UPROAR)) {
                seen_ids.insert(p.id);
                let dy = (p.pos.y - ARENA_WEST.y).to_int();
                max_pos_y = max_pos_y.max(dy);
                min_neg_y = min_neg_y.min(dy);
            }
        }
    }
    assert_eq!(seen_ids.len(), 18);
    assert!(max_pos_y > 100 && min_neg_y < -100);
}

#[test]
fn riki_scepter_tricks_of_the_trade_ground_cast_gets_ally_bonus() {
    let (mut s, [riki, sven]) = TestServer::arena_duel_at(HeroId::RIKI, HeroId::SVEN, 150);
    s.hero(riki)
        .level(6)
        .skills(&[(AbilityId::TRICKS_OF_THE_TRADE, 1)])
        .scepter();
    s.hero(sven)
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(150));
    let sven_id = s.entity_of(riki, sven).unwrap();
    let m0 = s.checkpoint();
    s.hero(riki)
        .cast_on(AbilityId::TRICKS_OF_THE_TRADE, ARENA_WEST)
        .until_cast();
    let mut phase_ticks = 0u32;
    let mut attacks = 0usize;
    let mut backstabs = 0usize;
    let mut count_events = |s: &bota_testkit::TestServer, mark| {
        for e in s.events_for(riki).since(mark).all() {
            match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    ..
                } if target == sven_id && amount > 0 => attacks += 1,
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::RIKI_INNATE_BACKSTAB)),
                    ..
                } if target == sven_id && amount > 0 => backstabs += 1,
                _ => {}
            }
        }
    };
    if s.view(riki)
        .has_effect(EffectId::RIKI_TRICKS_OF_THE_TRADE_PHASE)
    {
        phase_ticks += 1;
        count_events(&s, m0);
    }
    for _ in 0..110 {
        let m = s.checkpoint();
        s.advance(ms(33));
        if s.view(riki)
            .has_effect(EffectId::RIKI_TRICKS_OF_THE_TRADE_PHASE)
        {
            phase_ticks += 1;
            count_events(&s, m);
        }
    }
    assert_eq!((attacks, backstabs, phase_ticks), (4, 4, 60));
}

#[test]
fn riki_l15_tricks_base_attack_damage_talent_scales_off_bonus_damage() {
    let measure = |with_talent: bool| -> i32 {
        let (mut s, [riki, sven]) = TestServer::arena_duel_at(HeroId::RIKI, HeroId::SVEN, 350);
        s.hero(riki)
            .level(15)
            .skills(&[(AbilityId::TRICKS_OF_THE_TRADE, 4)])
            .item(ItemId::RAPIER)
            .item(ItemId::RAPIER);
        if with_talent {
            s.hero(riki).talent(TalentSlot(3));
        }
        s.hero(sven)
            .level(25)
            .root_self(secs(10.0))
            .disarm_self(secs(10.0))
            .at(arena_east(350));
        let mark = s.checkpoint();
        s.hero(riki)
            .cast_on(AbilityId::TRICKS_OF_THE_TRADE, ARENA_WEST)
            .until_cast();
        s.wait_until(secs(1.5), "Tricks hits Sven", |s| {
            s.events_for(sven)
                .since(mark)
                .damaged(sven)
                .by_attack()
                .count()
                >= 1
        });
        s.events_for(sven)
            .since(mark)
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

#[test]
fn sniper_keen_scope_uses_flat_damage_and_applies_to_buildings() {
    let (mut s, [snip, sven]) = TestServer::arena_duel_at(HeroId::SNIPER, HeroId::SVEN, 150);
    s.all_vision(true);
    s.hero(snip)
        .level(15)
        .skills(&[(AbilityId::TAKE_AIM, 4)])
        .item(ItemId::RAPIER)
        .item(ItemId::RAPIER);
    s.hero(sven)
        .level(20)
        .item("item_heart")
        .root_self(secs(25.0))
        .disarm_self(secs(25.0));

    let hit_sven = |s: &mut bota_testkit::TestServer, dist: i32| -> i32 {
        s.hero(snip).at(ARENA_WEST);
        s.hero(sven).at(arena_east(dist)).refresh();
        let m = s.checkpoint();
        s.hero(snip).attack(sven).until_hit();
        s.hero(snip).stop();
        s.events_for(sven)
            .since(m)
            .damaged(sven)
            .by_attack()
            .amounts()[0]
    };
    assert!(hit_sven(&mut s, 950) - hit_sven(&mut s, 150) >= 70);

    let (tid, tpos) = s
        .view_of(snip)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .min_by_key(|u| (u.pos - ARENA_WEST).length_squared())
        .map(|u| (u.id, u.pos))
        .expect("Dire tower");
    let hit_tower = |s: &mut bota_testkit::TestServer, dist: i32| -> i32 {
        s.hero(snip)
            .invulnerable(true)
            .at(tpos - Vec2::from_ints(dist, 0));
        let m = s.checkpoint();
        s.hero(snip).order(Order::Attack {
            target: Target::Unit(tid),
        });
        s.wait_until(secs(2.0), "Sniper hits tower", |s| {
            s.events_for(snip)
                .since(m)
                .damaged_unit(tid)
                .by_attack()
                .count()
                >= 1
        });
        s.hero(snip).stop();
        s.events_for(snip)
            .since(m)
            .damaged_unit(tid)
            .by_attack()
            .amounts()[0]
    };
    let tc = hit_tower(&mut s, 150);
    let tf = hit_tower(&mut s, 900);
    assert!(
        (tf - tc).abs() <= 8,
        "Keen Scope must not apply to buildings: close={tc}, far={tf}"
    );
}

#[test]
fn sniper_shard_concussive_grenade_knocks_sniper_back_while_rooted() {
    let (mut s, [snip, sven]) = TestServer::arena_duel_at(HeroId::SNIPER, HeroId::SVEN, 500);
    s.hero(snip).shard();
    s.hero(sven)
        .item("item_rod_of_atos")
        .root_self(secs(10.0))
        .disarm_self(secs(10.0))
        .at(arena_east(500));
    s.hero(sven)
        .use_item_on("item_rod_of_atos", snip)
        .until_cast();
    s.wait_for_status(snip, StatusFlags::ROOTED, secs(1.0));
    let before = s.view(snip).pos;
    s.hero(snip)
        .cast_on(AbilityId::CONCUSSIVE_GRENADE, arena_east(300))
        .until_cast();
    s.advance(ms(850));
    assert_eq!(distance_int(s.view(snip).pos, before), 0);
}

#[test]
fn visage_soul_assumption_counts_damage_to_illusions() {
    let (mut s, [vis, sven]) = TestServer::arena_duel_at(HeroId::VISAGE, HeroId::SVEN, 1200);
    s.hero(vis)
        .level(7)
        .skills(&[(AbilityId::SOUL_ASSUMPTION, 4)])
        .item("item_shivas_guard")
        .at(ARENA_WEST)
        .stop();
    s.hero(sven)
        .level(10)
        .item(ItemId::MANTA)
        .at(arena_east(750))
        .stop();
    s.hero(sven).use_item(ItemId::MANTA).until_cast();
    s.advance(ms(300));
    s.hero(sven).at(arena_east(3500)).stop();
    s.hero(vis).at(arena_east(750)).stop();
    let illus: Vec<_> = s
        .view_of(vis)
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Dire
                && u.hero == Some(HeroId::SVEN)
                && u.pos.within(arena_east(750), Fixed::from_int(400))
        })
        .map(|u| u.id)
        .collect();
    assert!(!illus.is_empty());
    for &ill in &illus {
        s.hero(vis).stun(ill, secs(6.0));
    }
    let m_shiva = s.checkpoint();
    s.hero(vis).use_item("item_shivas_guard").until_cast();
    s.advance(secs(1.2));
    let shiva_dmg = s
        .events_for(vis)
        .since(m_shiva)
        .damaged_unit(illus[0])
        .total();
    assert!(
        shiva_dmg >= 200,
        "Shiva must damage illusion >= 200, got {shiva_dmg}, illus={illus:?}"
    );

    s.hero(sven)
        .at(arena_east(1500))
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    let sven_pos = s.view(sven).pos;
    let sven_for_vis = s
        .view_of(vis)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.hero == Some(HeroId::SVEN))
        .min_by_key(|u| (u.pos - sven_pos).length_squared())
        .expect("Sven visible to Visage")
        .id;
    let m_soul = s.checkpoint();
    s.hero(vis)
        .cast_on(AbilityId::SOUL_ASSUMPTION, sven_for_vis)
        .until_cast();
    s.advance(secs(1.5));
    let soul_dmg = s.ability_damage_since(sven, m_soul, AbilityId::SOUL_ASSUMPTION, sven);
    assert!(
        soul_dmg > 0 && soul_dmg <= 20,
        "0 charges -> base ~15 dmg, got {soul_dmg}"
    );
}

#[test]
fn visage_silent_as_the_grave_fails_to_buff_familiar_damage() {
    let (mut s, [vis, sven]) = TestServer::arena_duel_at(HeroId::VISAGE, HeroId::SVEN, 550);
    s.hero(vis).level(6).scepter().skills(&[
        (AbilityId::GRAVE_CHILL, 1),
        (AbilityId::SUMMON_FAMILIARS, 1),
    ]);
    s.hero(sven)
        .root_self(secs(15.0))
        .disarm_self(secs(15.0))
        .at(arena_east(550));
    s.hero(vis).cast(AbilityId::SUMMON_FAMILIARS).until_cast();
    s.advance(ms(500));
    let fam = s.controlled_with_ability(vis, AbilityId::SUMMON_FAMILIARS_STONE_FORM);
    let dmg0 = s.unit_view(fam).attack_damage;
    s.hero(vis)
        .cast(AbilityId::SILENT_AS_THE_GRAVE)
        .until_cast();
    s.advance(ms(100));
    s.hero(vis)
        .cast_on(AbilityId::GRAVE_CHILL, sven)
        .until_cast();
    s.wait_for_effect(vis, EffectId::SILENT_AS_THE_GRAVE_BONUS, secs(1.0));
    assert!(s.unit_view(fam).attack_damage > dmg0);
    assert!(
        s.unit_view(fam)
            .has_effect(EffectId::SILENT_AS_THE_GRAVE_BONUS)
    );
}

#[test]
fn visage_break_strips_familiar_natural_flight_and_cloak_reduction() {
    let (mut s, [vis, sd]) = TestServer::arena_duel_at(HeroId::VISAGE, HeroId::SHADOW_DEMON, 450);
    s.hero(vis).level(6).skills(&[
        (AbilityId::GRAVEKEEPERS_CLOAK, 4),
        (AbilityId::SUMMON_FAMILIARS, 1),
    ]);
    s.hero(sd)
        .level(6)
        .scepter()
        .skills(&[(AbilityId::DEMONIC_PURGE, 1)])
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    s.hero(vis).cast(AbilityId::SUMMON_FAMILIARS).until_cast();
    s.advance(ms(500));
    let fam = s.controlled_with_ability(vis, AbilityId::SUMMON_FAMILIARS_STONE_FORM);
    assert!(s.unit_view(fam).has_status(StatusFlags::FLYING_MOVEMENT));
    assert!(s.unit_view(fam).has_status(StatusFlags::FLYING_VISION));
    s.hero(sd)
        .cast_on(AbilityId::DEMONIC_PURGE, vis)
        .until_cast();
    s.wait_for_status(vis, StatusFlags::BROKEN, secs(1.5));
    assert!(s.unit_view(fam).has_status(StatusFlags::FLYING_MOVEMENT));
    assert!(s.unit_view(fam).has_status(StatusFlags::FLYING_VISION));
    assert!(
        s.unit_view(fam)
            .has_effect(EffectId::GRAVEKEEPERS_CLOAK_AURA)
    );
}

#[test]
fn wisp_tether_latch_pulls_out_of_root_and_leash() {
    let (mut s, [io, sven, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WISP)
                .at(ARENA_WEST)
                .learn(AbilityId::WISP_TETHER, 1),
            SeatSpec::radiant(HeroId::SVEN).at(arena_east(950)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
        ])
        .build();
    s.hero(axe)
        .item("item_rod_of_atos")
        .root_self(secs(10.0))
        .disarm_self(secs(10.0));
    s.hero(axe).use_item_on("item_rod_of_atos", io).until_cast();
    s.wait_for_status(io, StatusFlags::ROOTED, secs(1.0));
    let before = s.view(io).pos;
    let _ = s.hero(io).try_cast_on(AbilityId::WISP_TETHER, sven);
    s.advance(ms(850));
    assert_eq!(distance_int(s.view(io).pos, before), 0);
}

#[test]
fn wisp_spirits_detonate_on_illusions_and_ignore_creep_heroes() {
    let (mut s, [io, ld]) = TestServer::arena_duel_at(HeroId::WISP, HeroId::LONE_DRUID, 500);
    s.hero(io)
        .level(7)
        .scepter()
        .skills(&[(AbilityId::WISP_SPIRITS, 4)]);
    s.hero(ld)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_east(500));
    s.hero(ld).cast(AbilityId::SPIRIT_BEAR).until_cast();
    s.wait_until(secs(1.5), "Spirit Bear spawns", |s| {
        s.try_controlled_unit(ld, |u| u.kind == UnitKind::CreepHero)
            .is_some()
    });
    let bear = s.controlled_unit(ld, |u| u.kind == UnitKind::CreepHero);
    s.hero(ld).at(arena_east(3000));
    s.unit(bear)
        .at(arena_east(425))
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));

    let m_bear = s.checkpoint();
    let mut bear_slowed = false;
    for _ in 0..150 {
        s.advance(ms(33));
        if s.try_unit_view(bear)
            .is_some_and(|u| u.has_effect(EffectId::WISP_SPIRITS_SLOW))
        {
            bear_slowed = true;
        }
    }
    let max_hit = s
        .events_for(ld)
        .since(m_bear)
        .damaged_unit(bear.id())
        .by(Inflictor::Ability(AbilityId::WISP_SPIRITS))
        .amounts()
        .into_iter()
        .max()
        .unwrap_or(0);
    assert!(
        bear_slowed && max_hit >= 60,
        "Spirits detonate on Spirit Bear: max_hit={max_hit}, slowed={bear_slowed}"
    );

    // Manta illusion passes through as creep (no hero slow)!
    s.unit(bear).at(arena_east(3000));
    s.hero(ld)
        .at(arena_east(425))
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    s.advance(ms(300));
    s.hero(ld).at(arena_east(3000));
    let illu = s.illusions_on_team(ld, Team::Dire)[0];
    s.unit(illu)
        .at(arena_east(425))
        .root_self(secs(15.0))
        .disarm_self(secs(15.0));
    let m_illu = s.checkpoint();
    let mut illu_slowed = false;
    for _ in 0..120 {
        s.advance(ms(33));
        if s.try_unit_view(illu)
            .is_some_and(|u| u.has_effect(EffectId::WISP_SPIRITS_SLOW))
        {
            illu_slowed = true;
        }
    }
    let illu_hits = s
        .events_for(ld)
        .since(m_illu)
        .damaged_unit(illu.id())
        .by(Inflictor::Ability(AbilityId::WISP_SPIRITS))
        .count();
    assert!(
        illu_hits > 0 && !illu_slowed,
        "Spirits treat hero illusions as creeps"
    );
}

#[test]
fn item_demonicon_summons_lack_mana_break_last_will_and_purge() {
    let (mut s, [sven, lion]) = TestServer::arena_duel_at(HeroId::SVEN, HeroId::LION, 300);
    s.hero(sven).level(6).item("item_demonicon");
    s.hero(lion)
        .level(10)
        .item(ItemId::DAGON_5)
        .root_self(secs(25.0))
        .disarm_self(secs(25.0))
        .at(arena_east(300));
    s.hero(sven).use_item("item_demonicon").until_cast();
    s.advance(ms(150));
    let summons = s.summons_on_team(sven, Team::Radiant);
    assert_eq!(summons.len(), 4);
    let archer = *summons
        .iter()
        .find(|&&u| s.unit_view(u).attack_range.to_int() > 300)
        .unwrap();
    let warrior = *summons
        .iter()
        .find(|&&u| s.unit_view(u).attack_range.to_int() <= 200)
        .unwrap();
    let purge_slot = s
        .unit_view(archer)
        .abilities
        .iter()
        .position(|a| a.id == bota_core::NECRONOMICON_ARCHER_PURGE)
        .map(|i| AbilitySlot(i as u8))
        .expect("Archer Purge");
    assert_eq!(
        s.unit_view(warrior).true_sight_radius.map(Fixed::to_int),
        Some(1000)
    );

    // Warrior Mana Break!
    let mana0 = s.view(lion).mana;
    s.unit(warrior).attack(lion).until_hit();
    s.unit(warrior).stop();
    assert!(
        mana0 - s.view(lion).mana >= 40,
        "Warrior Mana Break burns >= 40 mana"
    );

    // Archer Purge slows Lion!
    let ms0 = s.view(lion).move_speed;
    let lion_id = s.entity_of(sven, lion).unwrap();
    s.unit(archer).order(Order::Cast {
        slot: purge_slot,
        target: Target::Unit(lion_id),
    });
    s.advance(ms(500));
    assert!(s.view(lion).move_speed < ms0, "Archer Purge slows Lion");

    // Lion kills Warrior with Dagon 5 -> Warrior Last Will deals >= 400 Magical damage to Lion!
    while s.unit_view(warrior).hp > 400 {
        s.hero(sven).damage_on(warrior, 350, DamageKind::Pure);
    }
    let warrior_for_lion = s
        .view_of(lion)
        .units
        .iter()
        .find(|u| {
            u.kind == UnitKind::Summon && u.team == Team::Radiant && u.attack_range.to_int() <= 200
        })
        .unwrap()
        .id;
    let m_lw = s.checkpoint();
    s.hero(lion)
        .use_item_on(ItemId::DAGON_5, warrior_for_lion)
        .until_cast();
    s.advance(ms(200));
    assert!(s.try_unit_view(warrior).is_none());
    let lion_self = s.entity_of(lion, lion).unwrap();
    let lw_dmg: i32 = s
        .events_for(lion)
        .since(m_lw)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Magical,
                ..
            } if target == lion_self => Some(amount),
            _ => None,
        })
        .sum();
    assert!(
        lw_dmg >= 400,
        "Warrior Last Will deals >= 400 Magical dmg (got {lw_dmg})"
    );
}

#[test]
fn item_nullifier_allied_forced_movement_reduction_misses_hero_abilities() {
    let measure = |nullified: bool| -> i32 {
        let (mut s, [snap, sven, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::SNAPFIRE)
                    .at(arena_offset(-180, 0))
                    .learn(AbilityId::FIRESNAP_COOKIE, 1),
                SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST),
                SeatSpec::dire(HeroId::AXE).at(arena_east(450)),
            ])
            .build();
        s.hero(axe)
            .item("item_nullifier")
            .root_self(secs(10.0))
            .disarm_self(secs(10.0));
        // Face Sven east.
        s.hero(sven).move_to(arena_east(30));
        s.advance(ms(170));
        s.hero(sven).stop();
        if nullified {
            s.hero(axe).use_item_on("item_nullifier", sven).until_cast();
            s.wait_for_effect(sven, EffectId::NULLIFIER_MUTE, secs(1.2));
        }
        let start = s.view(sven).pos;
        s.hero(snap)
            .cast_on(AbilityId::FIRESNAP_COOKIE, sven)
            .until_cast();
        s.advance(secs(1.5));
        distance_int(s.view(sven).pos, start)
    };
    let normal = measure(false);
    let nullified = measure(true);
    assert!(
        normal >= 350 && (nullified - normal * 40 / 100).abs() <= 2,
        "normal={normal}, nullified={nullified}"
    );
}

#[test]
fn infra_fogged_wisdom_shrine_leaks_objective_ready_through_fog() {
    let (mut s, [sven, axe]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([SeatSpec::radiant(HeroId::SVEN), SeatSpec::dire(HeroId::AXE)])
        .build();
    s.set_game_time(419);
    s.advance(secs(2.0));
    let shrine_pos = s
        .view_of(sven)
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Shrine)
        .min_by_key(|u| u.pos.x)
        .expect("Radiant Wisdom Shrine")
        .pos;
    let dire_before = s
        .view_of(axe)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Shrine && u.pos == shrine_pos)
        .unwrap()
        .objective_ready;
    s.hero(sven).at(shrine_pos);
    let mark = s.checkpoint();
    s.advance(secs(4.0));
    assert!(
        s.events_for(sven)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. }))
    );
    assert!(s.entity_of(axe, sven).is_none());
    assert!(
        !s.events_for(axe)
            .since(mark)
            .all()
            .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. }))
    );
    let dire_after = s
        .view_of(axe)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Shrine && u.pos == shrine_pos)
        .unwrap()
        .objective_ready;
    assert!(dire_before.is_none() && dire_after.is_none());

    let replay_views = s.project_replay_views(Team::Dire);
    assert!(
        replay_views.values().all(|v| {
            v.units
                .iter()
                .find(|u| u.kind == UnitKind::Shrine && u.pos == shrine_pos)
                .and_then(|u| u.objective_ready)
                .is_none()
        }),
        "replay TeamProjector must redact fogged Wisdom Shrine objective_ready"
    );
    let replay_events = s.project_replay_events(Team::Dire);
    assert!(
        !replay_events
            .iter()
            .any(|e| matches!(e.kind, EventKind::ShrineActivated { .. }))
    );
}

#[test]
fn infra_replay_team_projector_leaks_scepter_max_level_and_diverges_from_live_view() {
    let (mut s, [inv, sven]) = ScenarioBuilder::new()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA_WEST)
                .learn(AbilityId::QUAS, 1),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(400)),
        ])
        .build();
    s.hero(inv)
        .scepter()
        .choose_upgrade(UpgradeKind::Scepter, 1);
    s.advance(ms(200));
    assert_eq!(s.view(inv).ability(AbilityId::QUAS).max_level, 9);
    let inv_id = s.entity_of(sven, inv).unwrap();
    let live_dire_max = s
        .view_of(sven)
        .unit(inv_id)
        .unwrap()
        .abilities
        .iter()
        .find(|a| a.id == AbilityId::QUAS)
        .unwrap()
        .max_level;
    assert_eq!(live_dire_max, 8);
    s.assert_replay_view_matches_at_current(Team::Dire, |v| {
        v.units
            .iter()
            .find(|u| u.hero == Some(HeroId::INVOKER))
            .unwrap()
            .abilities
            .iter()
            .find(|a| a.id == AbilityId::QUAS)
            .unwrap()
            .max_level
    });
}
