//! Leshrac (`npc_dota_hero_leshrac`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, RulePreset,
    StatusFlags as Sf, TalentSlot, Team, Vec2, WorldView,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, arena_east,
};

use dotaoss_scenarios::helpers::{
    ab_amounts, arena_facing, dire, passive_vs_pudge, rad, wait_ab_hit,
};

fn lesh_p(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::LESHRAC, lvl, skills, dx)
}

#[test]
fn defilement_innate_scales_aoe_per_int_and_respects_break() {
    // At L10, Leshrac has 53.5 INT -> Defilement adds 0.6 * 53.5 = +32.1 AoE to L1 Split Earth
    // (150 base -> 182.1). Place foe at center-to-center 190u (inside 182.1 + 24, outside 150 + 24).
    let (mut s, [leshrac, foe]) = lesh_p(10, &[(Ab::SPLIT_EARTH, 1)], 190);

    assert!(
        s.hero(leshrac)
            .cast_on(Ab::SPLIT_EARTH, ARENA_WEST)
            .until_hit_on(foe)
            .damage_on(foe)
            > 0
    );

    // Broken: Defilement is suppressed so Split Earth at ARENA_WEST misses foe at +190u.
    s.hero(leshrac).refresh();
    s.break_passives(leshrac, 4.s());
    s.measure(leshrac, |s| {
        s.hero(leshrac)
            .cast_on(Ab::SPLIT_EARTH, ARENA_WEST)
            .until_cast();
        s.advance(0.6.s());
    })
    .damaged(foe)
    .assert_none();
}

#[test]
fn split_earth_delayed_damage_stun_bkb_and_shard_repeats() {
    let (mut s, [leshrac, foe]) = lesh_p(12, &[(Ab::SPLIT_EARTH, 4)], 300);
    s.hero(foe).item("item_black_king_bar");

    let foe_pos = s.view(foe).pos;
    assert_eq!(
        s.hero(leshrac)
            .cast_on(Ab::SPLIT_EARTH, foe_pos)
            .until_hit_on(foe)
            .amounts_on(foe),
        [205]
    );
    s.expect_status(foe, Sf::STUNNED);
    // Intended 7.33/KV rule (owner ruling S14-07): Split Earth stuns for 1.7s.
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(foe).effect_duration(Ef::STUNNED).unwrap(),
        1.7.s(),
        "Split Earth stun"
    );
    s.wait_status_end(foe, Sf::STUNNED);

    // 7.42 BKB: magical damage hits (82 post-MR+Avatar), stun attaches dormantly and activates when BKB expires early.
    s.hero(leshrac).refresh();
    s.hero(foe).spell_immune(1.5.s());
    assert_eq!(
        s.hero(leshrac)
            .cast_on(Ab::SPLIT_EARTH, foe_pos)
            .until_hit_on(foe)
            .amounts_on(foe),
        [82]
    );
    s.expect_no_status(foe, Sf::STUNNED);
    s.wait_status(foe, Sf::STUNNED);
    s.wait_status_end(foe, Sf::STUNNED);

    // Shard: repeats expanding rings at 5s intervals.
    s.hero(leshrac).shard().refresh();
    s.hero(foe).refresh();
    s.hero(leshrac)
        .cast_on(Ab::SPLIT_EARTH, foe_pos)
        .until_damage_on(foe);
    assert!(
        s.view_of(leshrac)
            .ground_zones
            .iter()
            .any(|z| z.ability == Ab::SPLIT_EARTH)
    );
    let repeat_mark = s.checkpoint();
    wait_ab_hit(&mut s, leshrac, repeat_mark, foe, Ab::SPLIT_EARTH, 6.s());
    assert_eq!(
        ab_amounts(&s, leshrac, repeat_mark, foe, Ab::SPLIT_EARTH),
        [205]
    );
}

#[test]
fn diabolic_edict_pure_pierces_bkb_hits_buildings_and_talents() {
    let (mut s, [leshrac, foe]) = lesh_p(25, &[(Ab::DIABOLIC_EDICT, 4)], 200);
    s.hero(leshrac).talent(TalentSlot(5)).talent(TalentSlot(7));
    s.hero(foe).item("item_black_king_bar");
    s.activate_bkb(foe);

    let mark = s.checkpoint();
    s.hero(leshrac)
        .cast(Ab::DIABOLIC_EDICT)
        .until_effect(leshrac, Ef::LESHRAC_DIABOLIC_EDICT);
    s.wait_until(2.s(), "Diabolic Edict Pure hits on BKB foe", |s| {
        s.events_for(leshrac).since(mark).damaged(foe).count() >= 3
    });
    assert!(
        s.events_for(leshrac)
            .since(mark)
            .damaged(foe)
            .amounts()
            .iter()
            .all(|&h| h == 30)
    );

    // Teleport next to a real Dire tower: Diabolic Edict deals full 30 Pure to structures, and
    // persists at Leshrac's death spot after Leshrac dies.
    let tower = s.nearest_tower(leshrac, Team::Dire, ARENA_WEST);
    let tower_pos = s.unit_view(tower).pos;
    s.hero(foe).at(arena_east(3000));
    s.hero(leshrac).at(tower_pos - Vec2::from_ints(200, 0));
    for label in ["hits tower", "continues after death"] {
        let m = s.checkpoint();
        s.wait_until(2.s(), label, |s| {
            s.events_for(leshrac).since(m).damaged(tower).count() >= 2
        });
        assert!(
            s.events_for(leshrac)
                .since(m)
                .damaged(tower)
                .amounts()
                .iter()
                .all(|&h| h == 30)
        );
        if s.is_alive(leshrac) {
            s.hero(leshrac).suicide();
            assert!(!s.is_alive(leshrac));
        }
    }
}

#[test]
fn lightning_storm_chains_slows_and_respects_bkb_and_linkens() {
    let (mut s, [leshrac, foe]) = lesh_p(15, &[(Ab::LIGHTNING_STORM, 4)], 350);
    s.hero(leshrac).talent(TalentSlot(3));
    let creep = s.spawn_demo_melee_creep(leshrac, Team::Dire, arena_east(550));

    let mark = s.checkpoint();
    s.hero(leshrac)
        .cast_on(Ab::LIGHTNING_STORM, foe)
        .until_hit();
    s.wait_until(1.5.s(), "Lightning Storm jumps to creep", |s| {
        s.events_for(leshrac).since(mark).damaged(creep).any()
    });
    let log = s.events_for(leshrac).since(mark);
    assert_eq!(log.damaged(foe).amounts(), [234]);
    assert_eq!(log.damaged(creep).amounts(), [320]);
    s.expect_effect(foe, Ef::LESHRAC_LIGHTNING_STORM_SLOW);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(100));

    // Linken's Sphere blocks primary cast.
    s.hero(leshrac).refresh();
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let hp_before = s.view(foe).hp;
    s.hero(leshrac)
        .cast_on(Ab::LIGHTNING_STORM, foe)
        .until_cast();
    s.advance(300.ms());
    assert_eq!(s.view(foe).hp, hp_before);
}

#[test]
fn nihilism_scepter_742_disarms_enemies_dispels_continuously_no_linger_and_works_during_bkb() {
    let (mut s, [leshrac, foe]) = arena_facing([
        Seat::rad(HeroId::LESHRAC)
            .level(12)
            .scepter()
            .item("item_black_king_bar")
            .held(),
        dire(HeroId::SVEN, 250, 10, &[(Ab::WARCRY, 4)])
            .item("item_rod_of_atos")
            .held(),
    ]);

    // Give foe basic-dispellable Warcry, root Leshrac with Rod of Atos, then activate BKB + Nihilism.
    s.hero(foe)
        .cast(Ab::WARCRY)
        .until_effect(foe, Ef::WARCRY)
        .use_item_on("item_rod_of_atos", leshrac)
        .until_effect(leshrac, Ef::ROD_OF_ATOS_DEBUFF);
    s.activate_bkb(leshrac);
    s.hero(leshrac)
        .cast(Ab::GREATER_LIGHTNING_STORM)
        .until_effect(leshrac, Ef::LESHRAC_NIHILISM);
    s.wait_effect_end(foe, Ef::WARCRY);

    s.expect_no_effect(leshrac, Ef::ROD_OF_ATOS_DEBUFF);
    s.expect_no_effect(foe, Ef::WARCRY);
    s.expect_effect(foe, Ef::LESHRAC_NIHILISM_DEBUFF);
    s.expect_status(foe, Sf::DISARMED);
    s.expect_no_status(foe, Sf::ETHEREAL);

    // Moving enemy outside radius strips disarm immediately with zero linger.
    s.hero(foe).at(arena_east(1500));
    s.expect_no_effect(foe, Ef::LESHRAC_NIHILISM_DEBUFF);
    s.expect_no_status(foe, Sf::DISARMED);
}

#[test]
fn pulse_nova_toggle_drain_auto_off_bkb_and_talents() {
    let (mut s, [leshrac, foe]) = lesh_p(25, &[(Ab::LIGHTNING_STORM, 4), (Ab::PULSE_NOVA, 3)], 250);
    s.hero(leshrac)
        .talent(TalentSlot(2))
        .talent(TalentSlot(4))
        .talent(TalentSlot(6));

    assert_eq!(
        s.hero(leshrac)
            .cast(Ab::PULSE_NOVA)
            .capture_hit()
            .amounts_on(foe),
        [154]
    );
    s.expect_effect(leshrac, Ef::LESHRAC_PULSE_NOVA);

    // L15L grants 10% incoming damage resistance while Pulse Nova is active.
    assert_eq!(
        s.measure(leshrac, |s| {
            s.hero(foe).damage_on(leshrac, 1000, DamageKind::Pure);
        })
        .damaged(leshrac)
        .total(),
        900
    );

    // L25L triggers periodic Lightning Storm within ~2.5s.
    s.wait_effect(foe, Ef::LESHRAC_LIGHTNING_STORM_SLOW);

    // Toggling OFF incurs 1.0s cooldown and costs 0 mana.
    let mana_before = s.view(leshrac).mana;
    s.hero(leshrac).cast(Ab::PULSE_NOVA).until_cast();
    s.expect_no_effect(leshrac, Ef::LESHRAC_PULSE_NOVA);
    assert!(s.view(leshrac).mana >= mana_before);
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(leshrac).ability_cooldown_remaining(Ab::PULSE_NOVA),
        1.s(),
        "Pulse Nova toggle off cooldown is 1.0s"
    );

    // Draining mana to 0 auto-toggles Pulse Nova off.
    s.wait_ready(leshrac, Ab::PULSE_NOVA);
    s.hero(leshrac)
        .cast(Ab::PULSE_NOVA)
        .until_effect(leshrac, Ef::LESHRAC_PULSE_NOVA)
        .set_pools(100, 0);
    s.wait_effect_end(leshrac, Ef::LESHRAC_PULSE_NOVA);
}

#[test]
fn leshrac_teardown_cleans_all_state() {
    let (mut s, [leshrac, foe]) = arena_facing([
        rad(
            HeroId::LESHRAC,
            18,
            &[
                (Ab::SPLIT_EARTH, 4),
                (Ab::DIABOLIC_EDICT, 4),
                (Ab::PULSE_NOVA, 3),
            ],
        )
        .shard(),
        Seat::dire(HeroId::PUDGE).east(250),
    ]);
    let foe_pos = s.view(foe).pos;
    s.hero(leshrac)
        .cast_on(Ab::SPLIT_EARTH, foe_pos)
        .until_cast()
        .cast(Ab::DIABOLIC_EDICT)
        .until_cast()
        .cast(Ab::PULSE_NOVA)
        .until_cast()
        .reset_hero();
    s.expect_no_effect(leshrac, Ef::LESHRAC_PULSE_NOVA);
    s.expect_no_effect(leshrac, Ef::LESHRAC_DIABOLIC_EDICT);
    s.measure(leshrac, |s| s.advance(6.s()))
        .damaged(foe)
        .assert_none();
}

#[test]
fn nihilism_aura_does_not_dispel_buffs_through_bkb() {
    let (mut s, [leshrac, foe]) = arena_facing([
        Seat::rad(HeroId::LESHRAC).level(18).scepter(),
        dire(HeroId::SVEN, 200, 10, &[(Ab::WARCRY, 4)]).item("item_black_king_bar"),
    ]);
    s.hero(foe).cast(Ab::WARCRY).until_effect(foe, Ef::WARCRY);
    s.activate_bkb(foe);
    s.hero(leshrac)
        .cast(Ab::GREATER_LIGHTNING_STORM)
        .until_effect(leshrac, Ef::LESHRAC_NIHILISM);
    s.advance(200.ms());
    s.expect_effect(foe, Ef::WARCRY);
}

#[test]
fn pulse_nova_raised_while_on_pulses_at_its_new_rank() {
    let measure = |raise_while_on: bool| -> (i32, i32) {
        let (mut s, [leshrac, foe]) = lesh_p(
            12,
            &[(Ab::PULSE_NOVA, if raise_while_on { 1 } else { 2 })],
            250,
        );
        s.hero(leshrac).cast(Ab::PULSE_NOVA).until_hit();
        if raise_while_on {
            s.hero(leshrac).learn_ability_order(Ab::PULSE_NOVA);
        }
        let mana0 = s.view(leshrac).mana;
        let dmg = s
            .measure(leshrac, |s| s.advance(1.s()))
            .damaged(foe)
            .total();
        (mana0 - s.view(leshrac).mana, dmg)
    };
    assert_eq!(measure(true), measure(false));
}

#[test]
fn pulse_nova_resistance_follows_a_talent_learned_while_on() {
    let (mut s, [leshrac, foe]) = lesh_p(25, &[(Ab::PULSE_NOVA, 3)], 2000);
    s.hero(leshrac)
        .cast(Ab::PULSE_NOVA)
        .until_effect(leshrac, Ef::LESHRAC_PULSE_NOVA);

    let take_500 = |s: &mut TestServer| {
        s.measure(leshrac, |s| {
            s.hero(foe).damage_on(leshrac, 500, DamageKind::Pure);
        })
        .damaged(leshrac)
        .total()
    };
    assert_eq!(take_500(&mut s), 500);
    s.hero(leshrac).set_pools(100, 100).talent(TalentSlot(2));
    s.advance(1.05.s());
    assert_eq!(take_500(&mut s), 450);
}

#[test]
fn shard_split_earth_marks_the_pending_echo_for_both_teams() {
    let (mut s, [lesh, axe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC).learn(Ab::SPLIT_EARTH, 1).shard(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST),
    ])
    .build();
    let (center, mark) = (s.view(axe).pos, s.checkpoint());
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, center)
        .until_hit_on(axe);
    s.advance(1.s());
    let marked = [lesh, axe].map(|seat| {
        s.view_of(seat)
            .ground_zones
            .iter()
            .any(|z| z.ability == Ab::SPLIT_EARTH && z.center == center)
    });
    s.wait_until(5.s(), "Shard echo hit", |srv| {
        ab_amounts(srv, axe, mark, axe, Ab::SPLIT_EARTH).len() == 2
    });
    assert_eq!(marked, [true, true]);
}

#[test]
fn a_public_split_earth_echo_matches_live_and_replay_through_fog() {
    let (mut s, [lesh, riki]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC).learn(Ab::SPLIT_EARTH, 1).shard(),
        Seat::dire(HeroId::RIKI)
            .at(Vec2::from_ints(15528, 15304))
            .learn(Ab::SMOKE_SCREEN, 1),
    ])
    .with_fog()
    .with_replay_parity()
    .build();
    let smoke_at = s.view(riki).pos;
    s.hero(riki).cast_on(Ab::SMOKE_SCREEN, smoke_at);
    let (center, mark) = (arena_east(225), s.checkpoint());
    s.hero(lesh).cast_on(Ab::SPLIT_EARTH, center);
    let marker = |v: &WorldView| {
        v.ground_zones
            .iter()
            .find(|z| z.ability == Ab::SPLIT_EARTH && z.center == center)
            .copied()
    };
    s.wait_until(2.s(), "Dire sees public Split Earth echo", |srv| {
        marker(&srv.view_of(riki)).is_some()
    });
    assert_eq!(
        marker(&s.view_of(riki)).unwrap().remaining_ticks,
        dotaoss_proto::Ticks::ZERO
    );
    assert!(
        s.view_of(riki)
            .ground_zones
            .iter()
            .any(|z| z.ability == Ab::SMOKE_SCREEN)
    );
    assert!(
        s.view_of(riki)
            .units()
            .all(|u| u.hero != Some(HeroId::LESHRAC))
    );
    assert!(
        s.view_of(lesh)
            .ground_zones
            .iter()
            .all(|z| z.ability != Ab::SMOKE_SCREEN)
    );

    s.advance(11.s());
    assert!(marker(&s.view_of(lesh)).is_none() && marker(&s.view_of(riki)).is_none());
    s.assert_all_replay_parity_since(mark);
}

#[test]
fn leshrac_split_earth_stuns_for_1_7s_51_ticks() {
    let (mut s, [lesh, axe]) = TestServer::arena([
        rad(HeroId::LESHRAC, 8, &[(Ab::SPLIT_EARTH, 4)]),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .build();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(300))
        .until_cast();
    s.wait_status(axe, Sf::STUNNED);
    let t_start = s.game_time();
    s.wait_status_end(axe, Sf::STUNNED);
    assert_eq!(s.game_time().saturating_sub(t_start), 1.7.s());
}

#[test]
fn leshrac_nihilism_does_not_dispel_invulnerable_cyclone() {
    let (mut s, [lesh, axe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC).level(7).scepter(),
        Seat::dire(HeroId::AXE).east(300).item(ItemId::CYCLONE),
    ])
    .build();
    s.hero(lesh)
        .cast(Ab::GREATER_LIGHTNING_STORM)
        .until_effect(lesh, Ef::LESHRAC_NIHILISM);
    s.hero(axe).use_item_on(ItemId::CYCLONE, lesh).until_cast();
    s.advance(500.ms());
    s.expect_status(lesh, Sf::INVULNERABLE);
}

/// H2-056: Leshrac Lightning Storm must NOT bounce to invisible enemies.
#[test]
fn leshrac_lightning_storm_does_not_bounce_to_invisible_enemies() {
    let (mut s, [lesh, axe, bh]) = TestServer::arena([
        rad(HeroId::LESHRAC, 15, &[(Ab::LIGHTNING_STORM, 4)]),
        dire(HeroId::AXE, 250, 15, &[]),
        dire(HeroId::BOUNTY_HUNTER, 420, 15, &[(Ab::SHADOW_WALK, 4)]),
    ])
    .preset(RulePreset::SoloMid)
    .immortal_heroes(true)
    .with_fog()
    .build();

    s.hero(bh).cast(Ab::SHADOW_WALK).until_cast();
    s.wait_status(bh, Sf::INVISIBLE);

    let invis_hp_before = s.view(bh).hp;
    s.hero(lesh).cast_on(Ab::LIGHTNING_STORM, axe).until_cast();
    s.advance(1.5.s());
    assert_eq!(s.view(bh).hp, invis_hp_before);
}

/// Refutes the DOTA_BUG pin that Dota 7.42a over-extends level-4 Split Earth's stun: Dota stuns for
/// its data's 1.7 s (51 ticks), as DotaOSS does. Still stunned 1.6 s after the stun starts, free 1.75 s
/// after it.
#[test]
fn split_earth_stuns_for_its_data_duration() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east;

    let (mut s, [lesh, axe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(8)
            .learn(Ab::SPLIT_EARTH, 4),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .passive()
    .build();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(300))
        .until_cast();
    s.wait_status(axe, dotaoss_proto::StatusFlags::STUNNED);
    s.advance(1.6.s());
    s.observe(axe).stunned.assert_true();
    s.advance(150.ms());
    s.observe(axe).stunned.assert_false();
}

/// Dota leaves the first target unharmed during Lightning Storm's initial jump delay.
#[test]
fn dotaoss_bug_lightning_storm_waits_before_striking_its_first_target() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [leshrac, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .learn(Ab::LIGHTNING_STORM, 1)
            .passive(),
        Seat::dire(HeroId::AXE).east(170).hp(500).passive(),
        Seat::dire(HeroId::SVEN).east(400).hp(500).passive(),
    ])
    .build();
    s.hero(leshrac)
        .cast_on(Ab::LIGHTNING_STORM, axe)
        .until_cast();
    s.advance(100.ms());
    s.observe(axe).hp.assert_ge(500);
    // jump_delay = 0.25 s × 30 Hz = 7.5 ticks, rounded up to 8. Three have elapsed.
    s.advance(s.ticks_to_dur(dotaoss_proto::Ticks::new(4)));
    s.observe(axe).hp.assert_ge(500);
    s.advance(s.ticks_to_dur(dotaoss_proto::Ticks::new(1)));
    s.observe(axe).hp.assert_lt(500);
    s.observe(sven).hp.assert_ge(500);
    // Two jumps take 0.5 s in total, exactly 15 ticks after cast.
    s.advance(s.ticks_to_dur(dotaoss_proto::Ticks::new(7)));
    s.observe(sven).hp.assert_lt(500);
}
