//! Kunkka (`npc_dota_hero_kunkka`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId, Inflictor, ItemId, StatusFlags as Sf,
    TalentSlot, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, CausalEvent, DurationExt, Seat, SeatHandle, TestServer, arena_east,
    arena_offset,
};

use dotaoss_scenarios::helpers::{
    ab_amounts, arena_facing, arena_passive, dire, passive_vs_pudge, rad,
};

fn kk_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::KUNKKA, lvl, skills, dx)
}

#[test]
fn kunkka_l1_stats_and_innate_match_742_vpk_and_replay() {
    let (s, [kunkka, _]) = TestServer::arena_duel_held(HeroId::KUNKKA, HeroId::PUDGE, 600);
    let v = s.view(kunkka);
    assert_eq!(
        (
            v.attributes.strength,
            v.attributes.agility,
            v.attributes.intelligence
        ),
        (
            Fixed::from_int(24),
            Fixed::from_int(14),
            Fixed::from_int(18)
        )
    );
    assert_eq!((v.max_hp, v.max_mana), (680, 291));
    assert_eq!((v.attack_damage_min, v.attack_damage_max), (54, 60));
    assert_eq!(
        (v.move_speed, v.attack_range, v.attack_time),
        (
            Fixed::from_int(315),
            Fixed::from_int(150),
            dotaoss_proto::GameSpan::from_millis(1491),
        )
    );
    assert_eq!(v.ability_level(Ab::ADMIRALS_RUM), Some(1));
}

#[test]
fn torrent_delays_erupts_for_magical_damage_stun_slow_and_respects_742_bkb() {
    let (mut s, [kunkka, foe]) = kk_p(7, &[(Ab::TORRENT, 4)], 400);
    s.hero(foe).level(15).item("item_black_king_bar");

    let foe_pos = s.view(foe).pos;
    let mark = s.checkpoint();
    s.hero(kunkka).cast_on(Ab::TORRENT, foe_pos).until_cast();
    // 1.6s eruption delay: still not erupted after 0.9s.
    s.advance(0.9.s());
    s.expect_no_effect(foe, Ef::TORRENT_STUN);

    let hp_before = s.view(foe).hp;
    s.wait_effect(foe, Ef::TORRENT_STUN);
    s.expect_effect(foe, Ef::TORRENT_SLOW);
    s.wait_effect_end(foe, Ef::TORRENT_STUN);

    let log = s.events_for(kunkka).since(mark);
    log.assert_order(&[
        CausalEvent::cast(kunkka, Ab::TORRENT),
        CausalEvent::damaged(foe, Ab::TORRENT),
    ]);
    assert_eq!(log.damaged(foe).by_ability(Ab::TORRENT).amounts(), [32; 7]);
    assert!(s.view(foe).hp < hp_before - 200);

    // 7.42 BKB: magical damage still hits (mitigated by 60% Avatar MR), stun & slow do NOT apply.
    s.hero(kunkka).refresh();
    s.activate_bkb(foe);
    let bkb_hp_before = s.view(foe).hp;
    let bkb_mark = s.checkpoint();
    s.hero(kunkka).cast_on(Ab::TORRENT, foe_pos).until_cast();
    s.wait_until(4.5.s(), "7 BKB torrent ticks", |s| {
        ab_amounts(s, kunkka, bkb_mark, foe, Ab::TORRENT).len() == 7
    });
    s.expect_no_effect(foe, Ef::TORRENT_STUN);
    s.expect_no_effect(foe, Ef::TORRENT_SLOW);
    assert_eq!(ab_amounts(&s, kunkka, bkb_mark, foe, Ab::TORRENT), [13; 7]);
    assert!(s.view(foe).hp < bkb_hp_before);
}

#[test]
fn tidebringer_cleaves_adds_bonus_damage_l10_slow_and_respects_break() {
    let (mut s, [kunkka, foe]) = arena_facing([
        rad(HeroId::KUNKKA, 15, &[(Ab::TIDEBRINGER, 4)]).talent(TalentSlot(0)),
        Seat::dire(HeroId::PUDGE).east(120).no_auto_attack(),
    ]);
    s.hero(kunkka).toggle_auto(Ab::TIDEBRINGER);
    let behind = s.spawn_demo_melee_creep(kunkka, Team::Dire, arena_east(350));

    let log = s.measure(kunkka, |s| {
        s.hero(kunkka).attack(foe).until_hit().stop();
    });
    let primary = log.damaged(foe).by_attack().amounts();
    assert!(primary.len() == 1 && primary[0] >= 180);
    let cleave = log.damaged(behind).by_ability(Ab::TIDEBRINGER).amounts();
    // L4 adds 140 and cleaves 150% of the pre-armor roll onto the creep.
    let roll = |base| {
        dotaoss_core::Damage::whole(base + 140)
            .percent(150)
            .mitigate(
                dotaoss_proto::DamageKind::Physical,
                s.unit_view(behind).armor,
                0,
            )
            .ceil()
    };
    let v = s.view(kunkka);
    assert_eq!(cleave.len(), 1);
    assert!((roll(v.attack_damage_min)..=roll(v.attack_damage_max)).contains(&cleave[0]));
    s.expect_effect(foe, Ef::TIDEBRINGER_SLOW);
    s.expect_cooldown(kunkka, Ab::TIDEBRINGER);

    // Break disables Tidebringer even when off cooldown.
    s.hero(kunkka).refresh();
    let behind2 = s.spawn_demo_melee_creep(kunkka, Team::Dire, arena_east(350));
    s.break_passives(kunkka, 4.s());
    s.measure(kunkka, |s| {
        s.hero(kunkka).attack(foe).until_hit().stop();
    })
    .damaged(behind2)
    .by_ability(Ab::TIDEBRINGER)
    .assert_none();
    assert!(s.view(kunkka).ability_ready(Ab::TIDEBRINGER));
}

#[test]
fn manual_tidebringer_with_autocast_off_hits_after_its_attack_windup() {
    let (mut s, [kunkka, foe]) = arena_facing([
        rad(HeroId::KUNKKA, 7, &[(Ab::TIDEBRINGER, 4)]),
        Seat::dire(HeroId::PUDGE).east(120).no_auto_attack(),
    ]);
    assert!(!s.view(kunkka).ability_on(Ab::TIDEBRINGER));

    let (hp_before, mark) = (s.view(foe).hp, s.checkpoint());
    s.hero(kunkka).cast_on(Ab::TIDEBRINGER, foe);
    // Mid-windup (~100ms): attack has not landed yet and Tidebringer is still ready.
    s.advance(100.ms());
    assert_eq!(s.view(foe).hp, hp_before);
    assert!(s.view(kunkka).ability_ready(Ab::TIDEBRINGER));

    s.wait_for_damage_on(kunkka, foe, 1.5.s());
    let dealt = s
        .events_for(kunkka)
        .since(mark)
        .damaged(foe)
        .by_attack()
        .amounts();
    // Pudge may block 16 before armor. A single swing rolls between the two endpoints.
    let v = s.view(kunkka);
    let roll = |base| {
        dotaoss_core::Damage::whole(base + 140)
            .mitigate(dotaoss_proto::DamageKind::Physical, s.view(foe).armor, 0)
            .ceil()
    };
    assert_eq!(dealt.len(), 1);
    assert!([0, 16].into_iter().any(|block| {
        (roll(v.attack_damage_min - block)..=roll(v.attack_damage_max - block)).contains(&dealt[0])
    }));
    s.expect_cooldown(kunkka, Ab::TIDEBRINGER);
}

#[test]
fn manual_tidebringer_waits_for_the_existing_attack_cooldown() {
    let (mut s, [kunkka, foe]) = arena_facing([
        rad(HeroId::KUNKKA, 7, &[(Ab::TIDEBRINGER, 4)]).held(),
        Seat::dire(HeroId::PUDGE).east(120).passive(),
    ]);

    // Spend Kunkka's attack cooldown with one plain swing (autocast is OFF).
    s.hero(kunkka).attack(foe).until_hit().stop();
    assert!(s.view(kunkka).ability_ready(Ab::TIDEBRINGER));

    // Issue manual Tidebringer immediately: it must wait out the remaining attack cooldown.
    let (wait_mark, cast_time) = (s.checkpoint(), s.game_time());
    s.hero(kunkka).cast_on(Ab::TIDEBRINGER, foe);
    s.advance(500.ms());
    s.expect_no_damage(kunkka, wait_mark, foe);
    assert!(s.view(kunkka).ability_ready(Ab::TIDEBRINGER));

    s.wait_until(3.s(), "manual Tidebringer fires after attack CD", |s| {
        !s.view(kunkka).ability_ready(Ab::TIDEBRINGER)
    });
    assert!(s.game_time() - cast_time >= 900.ms());
}

#[test]
fn evading_manual_tidebringer_does_not_spend_its_cooldown_or_cleave() {
    let (mut s, [kunkka, wr]) = arena_facing([
        rad(HeroId::KUNKKA, 7, &[(Ab::TIDEBRINGER, 4)]),
        dire(HeroId::WINDRUNNER, 120, 7, &[(Ab::WINDRUN, 4)]).no_auto_attack(),
    ]);
    s.hero(wr).cast(Ab::WINDRUN).until_completed();
    let behind = s.spawn_demo_melee_creep(kunkka, Team::Dire, arena_east(350));

    let (wr_hp, creep_hp, mark) = (s.view(wr).hp, s.unit_view(behind).hp, s.checkpoint());
    s.hero(kunkka).cast_on(Ab::TIDEBRINGER, wr);
    s.wait_until(2.s(), "evaded Tidebringer miss event", |s| {
        s.events_for(kunkka).since(mark).misses().any()
    });
    assert_eq!((s.view(wr).hp, s.unit_view(behind).hp), (wr_hp, creep_hp));
    assert!(s.view(kunkka).ability_ready(Ab::TIDEBRINGER));
}

#[test]
fn tidebringer_bonus_crits_and_the_primary_attack_pierces_armor_with_l25_left() {
    let measure_crit = |with_talent: bool| -> i32 {
        let mut spec = rad(HeroId::KUNKKA, 25, &[(Ab::TIDEBRINGER, 4)])
            .item(ItemId::DAEDALUS)
            .held();
        if with_talent {
            spec = spec.talent(TalentSlot(6));
        }
        let (mut s, [kunkka, foe]) = TestServer::arena([
            spec,
            dire(HeroId::PUDGE, 120, 20, &[])
                .item("item_assault")
                .passive(),
        ])
        .seed(42)
        .facing_each_other()
        .build();
        s.hero(kunkka).toggle_auto(Ab::TIDEBRINGER);
        (0..12)
            .flat_map(|_| {
                s.hero(kunkka).refresh();
                s.hero(foe).set_pools(100, 100);
                s.measure(kunkka, |s| {
                    s.hero(kunkka).attack(foe).until_hit().stop();
                })
                .damaged(foe)
                .by_attack()
                .critical()
                .amounts()
            })
            .max()
            .unwrap_or(0)
    };

    let (crit_plain, crit_pierced) = (measure_crit(false), measure_crit(true));
    assert!(crit_plain > 300 && crit_pierced > crit_plain + 30);
}

#[test]
fn x_marks_the_spot_returns_enemy_on_return_cast_and_respects_bkb_and_linkens() {
    let (mut s, [kunkka, foe]) = kk_p(1, &[], 500);
    s.hero(foe).level(15);

    // Return is hidden until X Marks is active and levels alongside X Marks without spending an extra point.
    assert_eq!(s.view(kunkka).ability_level(Ab::KUNKKA_RETURN), None);
    s.hero(kunkka).learn_ability_order(Ab::X_MARKS_THE_SPOT);
    assert_eq!(s.view(kunkka).ability(Ab::TORRENT).learnable, Some(false));

    let mark_pos = s.view(foe).pos;
    s.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, foe)
        .until_effect(foe, Ef::X_MARKS_THE_SPOT);
    assert_eq!(s.view(kunkka).ability_level(Ab::KUNKKA_RETURN), Some(1));
    assert_eq!(
        s.view(kunkka).ability(Ab::KUNKKA_RETURN).learnable,
        Some(false)
    );

    // Move foe 400u away, then cast Return -> foe snaps back to mark_pos.
    s.hero(foe).at(mark_pos + Vec2::from_ints(400, 0));
    s.hero(kunkka).cast(Ab::KUNKKA_RETURN).until_cast();
    s.wait_effect_end(foe, Ef::X_MARKS_THE_SPOT);
    assert_eq!(s.view(foe).pos, mark_pos);

    // Debuff immunity (BKB) prevents Return from pulling foe back to the mark.
    s.hero(kunkka).refresh();
    s.activate_bkb(foe);
    let bkb_mark_pos = s.view(foe).pos;
    s.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, foe)
        .until_cast();
    let bkb_moved = bkb_mark_pos + Vec2::from_ints(400, 0);
    s.hero(foe).at(bkb_moved).hold();
    if s.view(kunkka).ability_level(Ab::KUNKKA_RETURN).is_some() {
        s.hero(kunkka).cast(Ab::KUNKKA_RETURN).until_cast();
        s.advance(200.ms());
    }
    assert_eq!(s.view(foe).pos, bkb_moved);

    // Linken's Sphere blocks X Marks the Spot.
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.hero(foe)
        .at(bkb_mark_pos)
        .hold()
        .item(ItemId::LINKENS_SPHERE);
    s.hero(kunkka)
        .refresh()
        .cast_on(Ab::X_MARKS_THE_SPOT, foe)
        .until_cast();
    s.advance(200.ms());
    s.expect_no_effect(foe, Ef::X_MARKS_THE_SPOT);
    assert!(!s.view(foe).item_ready(ItemId::LINKENS_SPHERE));
}

#[test]
fn tidal_wave_shard_pushes_and_damages_and_hits_bkb_for_magical_damage() {
    let (mut s, [kunkka, foe]) = arena_passive([
        Seat::rad(HeroId::KUNKKA).offset(-400, 0).level(7).shard(),
        Seat::dire(HeroId::PUDGE)
            .at(ARENA_WEST)
            .item("item_black_king_bar"),
    ]);

    let foe_start = s.view(foe).pos;
    assert_eq!(
        s.hero(kunkka)
            .cast_on(Ab::TIDAL_WAVE, foe_start)
            .until_hit_on(foe)
            .amounts_on(foe),
        [132]
    );
    s.hero(kunkka).hold();
    s.wait_until(3.s(), "Tidal Wave push settles at +600u", |s| {
        s.view(foe).pos.x >= foe_start.x + Fixed::from_int(590)
    });
    assert_eq!(s.view(foe).pos.x, foe_start.x + Fixed::from_int(600));

    // 7.42 BKB: magical damage hits BKB'd enemy, knockback is suppressed.
    s.hero(kunkka).refresh();
    s.hero(foe).hold().at(foe_start);
    s.activate_bkb(foe);
    s.hero(foe).hold();
    let bkb_pos = s.view(foe).pos;
    assert!(
        s.hero(kunkka)
            .cast_on(Ab::TIDAL_WAVE, bkb_pos)
            .until_hit_on(foe)
            .damage_on(foe)
            > 0
    );
    assert_eq!(s.view(foe).pos, bkb_pos);
}

#[test]
fn ghostship_grants_rum_crashes_for_damage_and_stun_and_scepter_fires_fleet() {
    let (mut s, [kunkka, foe]) = kk_p(18, &[(Ab::GHOSTSHIP, 3)], 600);
    s.hero(kunkka).scepter();
    s.hero(foe).level(20);

    let (foe_pos, mark) = (s.view(foe).pos, s.checkpoint());
    s.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, foe_pos)
        .until_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);
    let hits_of = |s: &TestServer| ab_amounts(s, kunkka, mark, foe, Ab::GHOSTSHIP);
    s.wait_until(5.s(), "Ghostship crash hits foe", |s| {
        hits_of(s).iter().any(|&d| d >= 300)
    });
    s.expect_status(foe, Sf::STUNNED);
    s.wait_until(5.s(), "Scepter Ghostship cannonball fleet hits", |s| {
        hits_of(s).iter().filter(|&&d| d > 0 && d < 300).count() >= 6
    });
    let hits = hits_of(&s);
    assert_eq!(hits.iter().filter(|&&d| d >= 300).count(), 1);
    assert!(hits.iter().filter(|&&d| d > 0 && d < 300).count() >= 6);
}

#[test]
fn admirals_rum_keeps_the_stronger_ghostship_rum_and_its_remaining_duration() {
    let (mut s, [kunkka, foe]) = arena_passive([
        rad(HeroId::KUNKKA, 6, &[(Ab::GHOSTSHIP, 1)]),
        dire(HeroId::LION, 500, 18, &[(Ab::FINGER_OF_DEATH, 3)]),
    ]);

    let foe_pos = s.view(foe).pos;
    s.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, foe_pos)
        .until_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);
    let rem_before = s
        .view(kunkka)
        .effect_remaining(Ef::GHOSTSHIP_RUM_ABSORB)
        .unwrap();

    // Heavy enemy hero spell drops Kunkka well below 65% HP while Ghostship Rum is active.
    s.hero(foe).cast_on(Ab::FINGER_OF_DEATH, kunkka).until_hit();
    assert!(s.view(kunkka).hp < s.view(kunkka).max_hp * 65 / 100);
    assert!(s.view(kunkka).ability_ready(Ab::ADMIRALS_RUM));
    assert!(
        s.view(kunkka)
            .effect_remaining(Ef::GHOSTSHIP_RUM_ABSORB)
            .unwrap()
            < rem_before
    );
}

#[test]
fn admirals_rum_innate_triggers_below_threshold_absorbs_and_delays_non_lethally() {
    let (mut s, [kunkka, foe]) = kk_p(10, &[], 500);
    s.hero(foe)
        .item(ItemId::DAGON_5)
        .use_item_on(ItemId::DAGON_5, kunkka)
        .until_hit();
    s.expect_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);

    // Deal additional damage during Rum Absorb so delayed pool is non-empty, then drop HP to 1%.
    s.hero(foe)
        .refresh()
        .use_item_on(ItemId::DAGON_5, kunkka)
        .until_hit();
    s.hero(kunkka).set_pools(1, 100);

    s.wait_effect(kunkka, Ef::GHOSTSHIP_RUM_DELAY);
    s.wait_for_effect_end(kunkka, Ef::GHOSTSHIP_RUM_DELAY, 11.s());
    assert!(s.is_alive(kunkka));

    s.hero(kunkka).reset_hero();
    s.expect_no_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);
    s.expect_no_effect(kunkka, Ef::GHOSTSHIP_RUM_DELAY);
}

#[test]
fn admirals_rum_ignores_allies_lane_creeps_and_hp_removal() {
    let (mut s, [kunkka, ally, necro]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(10),
        rad(HeroId::ORACLE, 7, &[(Ab::PURIFYING_FLAMES, 1)]).offset(0, 200),
        dire(HeroId::NECROPHOS, 300, 7, &[(Ab::HEARTSTOPPER_AURA, 4)]).item(ItemId::DAGON),
    ])
    .passive()
    .build();
    s.hero(kunkka).set_pools(50, 100);

    // 1. Allied hero damage (Oracle Purifying Flames) does NOT trigger Admiral's Rum.
    s.hero(ally)
        .cast_on(Ab::PURIFYING_FLAMES, kunkka)
        .until_hit();
    s.expect_no_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);

    // 2. Enemy HP-removal aura (Necrophos Heartstopper Aura) does NOT trigger Admiral's Rum.
    s.hero(kunkka).set_pools(50, 100);
    s.advance(1.s());
    s.expect_no_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);

    // 3. Enemy lane creep attack does NOT trigger Admiral's Rum.
    let creep = s.spawn_demo_melee_creep(kunkka, Team::Dire, arena_east(100));
    s.hero(kunkka).set_pools(50, 100);
    s.unit(creep).attack(kunkka).until_hit().stop();
    s.expect_no_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);

    // 4. Enemy hero non-HP-removal damage (Dagon) DOES trigger Admiral's Rum.
    s.hero(kunkka).set_pools(50, 100);
    s.hero(necro).use_item_on(ItemId::DAGON, kunkka).until_hit();
    s.expect_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);
}

#[test]
fn admirals_rum_stays_ready_when_attacked_below_threshold_during_ghostship_rum() {
    let (mut s, [kunkka, axe]) = TestServer::arena([
        rad(HeroId::KUNKKA, 6, &[(Ab::GHOSTSHIP, 1)]).no_auto_attack(),
        Seat::dire(HeroId::AXE).east(110),
    ])
    .build();
    s.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, arena_offset(0, 650))
        .until_cast();
    s.wait_until(4.s(), "Ghostship grants Rum", |s| {
        s.view(kunkka)
            .effect_from(Inflictor::Ability(Ab::GHOSTSHIP))
            .is_some_and(|e| e.id == Ef::GHOSTSHIP_RUM_ABSORB)
    });
    s.hero(kunkka).set_pools(66, 100);
    s.hero(axe).attack(kunkka);
    s.wait_until(2.s(), "Axe drops Kunkka below 65%", |s| {
        s.view(kunkka).hp * 100 < s.view(kunkka).max_hp * 65
    });
    assert!(s.view(kunkka).ability_ready(Ab::ADMIRALS_RUM));
}

#[test]
fn admirals_rum_l6_adds_bonus_move_speed() {
    let (mut s, [kunkka, axe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(6).pools(66, 100),
        Seat::dire(HeroId::AXE).east(110),
    ])
    .build();
    let base_ms = s.view(kunkka).move_speed;
    s.hero(axe).attack(kunkka);
    s.wait_until(2.s(), "Admiral's Rum triggers", |s| {
        s.view(kunkka)
            .effect_from(Inflictor::Ability(Ab::ADMIRALS_RUM))
            .is_some_and(|e| e.id == Ef::GHOSTSHIP_RUM_ABSORB)
    });
    assert_eq!(s.view(kunkka).move_speed, base_ms.mul_ratio(10925, 10000));
}

#[test]
fn kunkka_return_interrupts_channel() {
    let (mut s, [kunkka, cm]) = TestServer::arena([
        rad(HeroId::KUNKKA, 6, &[(Ab::X_MARKS_THE_SPOT, 1)]),
        dire(HeroId::CRYSTAL_MAIDEN, 250, 6, &[(Ab::FREEZING_FIELD, 1)]),
    ])
    .build();
    let marked = s.view(cm).pos;
    s.hero(kunkka)
        .cast_on(Ab::X_MARKS_THE_SPOT, cm)
        .until_effect(cm, Ef::X_MARKS_THE_SPOT);
    s.hero(cm)
        .at(arena_east(750))
        .stop()
        .cast(Ab::FREEZING_FIELD)
        .until_cast();
    s.wait_until(1.s(), "CM channeling Freezing Field", |s| {
        s.view(cm)
            .channel
            .is_some_and(|c| c.ability == Ab::FREEZING_FIELD)
    });
    s.hero(kunkka).cast(Ab::KUNKKA_RETURN).until_cast();
    s.wait_until(1.s(), "Return relocates CM to mark", |s| {
        s.view(cm).pos == marked
    });
    assert!(s.view(cm).channel.is_none());
}

#[test]
fn kunkka_admirals_rum_triggers_when_a_tower_hit_crosses_the_threshold() {
    let tower_pos = Vec2::from_ints(10048, 10064);
    let (mut s, [kunkka, _]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA)
            .at(tower_pos + Vec2::from_ints(-220, 0))
            .pools(66, 100),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .build();
    let tower = s.require_unit(kunkka, |u| {
        u.kind == UnitKind::Tower && u.team == Team::Dire && u.pos == tower_pos
    });
    let mark = s.checkpoint();
    s.wait_until(3.5.s(), "tower hits Kunkka", |srv| {
        srv.events_for(kunkka)
            .since(mark)
            .damaged(kunkka)
            .by_source(tower.id())
            .any()
    });
    assert!(s.view(kunkka).hp * 100 < s.view(kunkka).max_hp * 65);
    s.expect_effect(kunkka, Ef::GHOSTSHIP_RUM_ABSORB);
}

#[test]
fn kunkka_scepter_ghostship_fires_two_forward_cannonballs() {
    let (mut s, [kk, axe]) = TestServer::arena([
        rad(HeroId::KUNKKA, 6, &[(Ab::GHOSTSHIP, 1)]).scepter(),
        Seat::dire(HeroId::AXE)
            .east(150)
            .item(ItemId::OBSERVER_WARD),
    ])
    .with_fog()
    .build();
    s.hero(axe)
        .use_item_on(ItemId::OBSERVER_WARD, arena_east(100))
        .until_cast()
        .root_self(15.s())
        .disarm_self(15.s())
        .at(arena_east(1300));
    let hits = s
        .measure(axe, |s| {
            s.hero(kk)
                .cast_on(Ab::GHOSTSHIP, arena_east(600))
                .until_cast();
            s.advance(6.s());
        })
        .damaged(axe)
        .by_ability(Ab::GHOSTSHIP)
        .count();
    assert_eq!(hits, 4, "2 fleet ships x 2 forward cannonballs = 4 hits");
}

#[test]
fn kunkka_tidal_wave_disarms_without_stunning_spell_or_item_casts() {
    let (mut s, [kk, axe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).shard(),
        Seat::dire(HeroId::AXE)
            .east(250)
            .item("item_black_king_bar"),
    ])
    .build();
    s.hero(axe).root_self(10.s()).at(arena_east(250));
    s.hero(kk)
        .cast_on(Ab::TIDAL_WAVE, arena_east(250))
        .until_effect(axe, Ef::TIDAL_WAVE_KNOCKBACK);
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.expect_status(axe, Sf::DEBUFF_IMMUNE);
}

/// Torrent disables unit collision on the lifted victim while its stun is active.
#[test]
fn dotaoss_bug_airborne_torrent_victim_is_phased() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [kunkka, sven]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).learn(Ab::TORRENT, 1).passive(),
        Seat::dire(HeroId::SVEN).east(300).passive(),
    ])
    .build();
    s.hero(kunkka)
        .cast_on(Ab::TORRENT, arena_east(300))
        .until_damage_on(sven);
    s.advance(100.ms());
    s.observe(sven).stunned.assert_true();
    s.observe(sven).phased.assert_true();
}

/// Tidal Wave phases the disarmed target during displacement. The modifier at
/// `crates/dotaoss_server/src/game/systems/kunkka.rs:1014` sets only the disarm.
#[test]
fn dotaoss_bug_tidal_wave_phases_the_displaced_target() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [kunkka, foe]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).shard().passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(kunkka)
        .cast_on(Ab::TIDAL_WAVE, arena_east(145))
        .until_hit_on(foe);
    s.advance(100.ms());
    s.observe(foe).disarmed.assert_true();
    s.observe(foe).phased.assert_true();
}

/// Kunkka's Tidal Wave (`radius` 750) strikes a hero 460 to the side of its course in Dota
/// (probes: 472 struck, 502 missed); DotaOSS reaches only `radius / 2` (375) plus the hull.
#[test]
#[ignore = "pv3 RED: W02 G-ARCH-4 motion"]
fn dotaoss_bug_tidal_wave_strikes_a_hero_460_to_the_side() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [kunkka, _, aside]) = TestServer::arena([
        Seat::rad(HeroId::KUNKKA).level(7).shard(),
        Seat::dire(HeroId::AXE).offset(500, 100),
        Seat::dire(HeroId::SVEN).offset(500, 460),
    ])
    .passive()
    .build();
    let mark = s.checkpoint();
    s.hero(kunkka)
        .cast_on(Ab::TIDAL_WAVE, arena_east(500))
        .until_cast();
    s.advance(3.s());
    s.observe_damage_since(mark, aside)
        .by_ability(Ab::TIDAL_WAVE)
        .assert_gt(0);
}
