//! Lifestealer (`npc_dota_hero_life_stealer`, Dota 7.42a) black-box causal E2E tests.

use dotaoss_core::NeutralKind;
use dotaoss_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, Order,
    RejectReason, StatusFlags as Sf, TalentSlot, Target, Team, UnitKind, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
};

use super::{
    ally, arena_facing, arena_passive, dire, duel_vs_pudge, hit_dmg, passive_vs_pudge, rad,
};

fn ls_passive(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    passive_vs_pudge(HeroId::LIFE_STEALER, lvl, skills, dx)
}

fn ls_duel(lvl: u8, skills: &[(Ab, u8)], dx: i32) -> (TestServer, [SeatHandle; 2]) {
    duel_vs_pudge(HeroId::LIFE_STEALER, lvl, skills, dx)
}

fn leave_allied_hero_with_shard() -> (TestServer, [SeatHandle; 3]) {
    let (mut s, [ls, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(18)
            .max_abilities()
            .shard(),
        Seat::rad(HeroId::SVEN).east(100),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .build();
    assert!(s.player(ls).upgrades.is_some_and(|u| u.shard));

    s.hero(ls)
        .cast_on(Ab::INFEST, sven)
        .until_effect(ls, Ef::INFEST);
    s.measure(axe, |s| {
        s.hero(ls).cast(Ab::CONSUME).until_cast();
        s.wait_effect_end(ls, Ef::INFEST);
    })
    .damaged(axe)
    .by_ability(Ab::INFEST)
    .assert_any();
    (s, [ls, sven, axe])
}

fn verify_controlled_infest_host(
    s: &mut TestServer,
    ls: SeatHandle,
    host: UnitHandle,
    foe: SeatHandle,
    bonus_ms_pct: i32,
    expected_max_hp: i32,
) {
    let expected_speed = s.view(ls).move_speed.mul_ratio(100 + bonus_ms_pct, 100);
    let pre_dir = s.unit_view(host).pos + Vec2::from_ints(600, 0);
    s.unit(host)
        .try_order(Order::MoveDirection { toward: pre_dir })
        .expect_rejected(RejectReason::NotYourUnit);

    s.hero(ls)
        .cast_on(Ab::INFEST, host)
        .until_effect(ls, Ef::INFEST);
    let hv = s.unit_view(host);
    assert_eq!((hv.team, hv.max_hp), (Team::Radiant, expected_max_hp));
    assert!(hv.move_speed >= expected_speed - Fixed::from_int(1));

    let start = hv.pos;
    s.unit(host).move_to(start + Vec2::from_ints(0, 300));
    s.wait_until(1.5.s(), "Infest steers creep host", |s| {
        s.unit_view(host).pos.distance_squared(start) >= 25 * 25
    });
    let foe_id = s.entity_of(ls, foe).unwrap();
    s.unit(host)
        .try_order(Order::Attack {
            target: Target::Unit(foe_id),
        })
        .expect_accepted();
}

fn check_hero_eligible_host(
    s: &mut TestServer,
    ls: SeatHandle,
    host_ls: UnitHandle,
    host_owner: UnitHandle,
    side: Team,
    toward: Vec2,
) {
    if side == Team::Dire {
        s.hero(ls).cast_on(Ab::INFEST, host_ls);
        s.advance(300.ms());
        s.expect_no_effect(ls, Ef::INFEST);
        s.hero(ls).scepter();
    }
    s.hero(ls)
        .cast_on(Ab::INFEST, host_ls)
        .until_effect(ls, Ef::INFEST);
    let mv = Order::MoveDirection { toward };
    s.unit(host_ls)
        .try_order(mv)
        .expect_rejected(RejectReason::NotYourUnit);
    s.unit(host_owner).try_order(mv).expect_accepted();
}

#[test]
fn rage_basic_dispel_debuff_immunity_80_mr_and_movespeed() {
    let (mut s, [ls, foe]) = arena_passive([
        rad(HeroId::LIFE_STEALER, 10, &[(Ab::RAGE, 4)]),
        dire(HeroId::LICH, 300, 7, &[(Ab::FROST_BLAST, 4)]),
    ]);

    s.hero(foe)
        .cast_on(Ab::FROST_BLAST, ls)
        .until_effect(ls, Ef::LICH_FROSTNOVA_SLOW);
    let ms_slowed = s.view(ls).move_speed;

    s.hero(ls).cast(Ab::RAGE).until_effect(ls, Ef::RAGE);
    let v = s.view(ls);
    assert!(
        !v.has_effect(Ef::LICH_FROSTNOVA_SLOW)
            && v.is_debuff_immune()
            && v.magic_resist_bp() == 8_578
            && v.move_speed > ms_slowed + Fixed::from_int(100)
    );
}

#[test]
fn open_wounds_decaying_slow_allied_lifesteal_and_scaling_cast_range() {
    let (mut s, [ls, foe]) = ls_passive(12, &[(Ab::OPEN_WOUNDS, 1)], 550);
    s.hero(ls).item(ItemId::DAGON);

    let start_pos = s.view(ls).pos;
    s.hero(ls).cast_on(Ab::OPEN_WOUNDS, foe);
    s.advance(150.ms());
    assert!(s.view(ls).pos.x > start_pos.x);
    s.hero(ls).hold().at(start_pos).learn(Ab::OPEN_WOUNDS, 3);
    let l4_start = s.view(ls).pos;
    s.hero(ls)
        .cast_on(Ab::OPEN_WOUNDS, foe)
        .until_effect(foe, Ef::OPEN_WOUNDS);
    s.observe(ls).pos.assert_eq(l4_start);
    assert_eq!(s.view(foe).move_speed.to_int(), 140);
    s.advance(4.s());
    assert_eq!(s.view(foe).move_speed.to_int(), 224);

    s.hero(ls).set_pools(30, 100);
    let hp_before = s.view(ls).hp;
    let dealt = s
        .hero(ls)
        .use_item_on(ItemId::DAGON, foe)
        .until_hit_on(foe)
        .damage_on(foe);
    assert!((dealt / 2 - 2..=dealt / 2 + 10).contains(&(s.view(ls).hp - hp_before)));
}

#[test]
fn feast_max_hp_damage_lifesteal_permanent_hp_on_kill_and_break() {
    let (mut s, [ls, foe]) = arena_facing([
        rad(HeroId::LIFE_STEALER, 10, &[(Ab::FEAST, 4)]).item(ItemId::DAGON_5),
        dire(HeroId::PUDGE, 140, 20, &[]).no_auto_attack(),
    ]);
    s.hero(ls).set_pools(40, 100);

    let hp_before = s.view(ls).hp;
    let feast_hit = hit_dmg(&mut s, ls, ls, foe);
    assert!(s.view(ls).hp > hp_before + 30);

    s.break_passives(ls, 4.s());
    s.hero(ls).set_pools(40, 100);
    let hp_brk = s.view(ls).hp;
    let broken_hit = hit_dmg(&mut s, ls, ls, foe);
    assert!(broken_hit + 25 < feast_hit && s.view(ls).hp <= hp_brk + 15);
    s.wait_status_end(ls, Sf::BROKEN);

    let max_hp0 = s.view(ls).max_hp;
    let creep = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(120));
    s.hero(ls).use_item_on(ItemId::DAGON_5, creep).until_cast();
    s.wait_gone(creep);
    s.expect_effect(ls, Ef::FEAST);
    assert_eq!(s.view(ls).max_hp, max_hp0 + 1);
}

#[test]
fn ghoul_frenzy_innate_scales_with_hero_level_and_respects_break() {
    let (mut s, [ls, _]) = TestServer::arena_duel_held(HeroId::LIFE_STEALER, HeroId::PUDGE, 300);
    assert_eq!(s.view(ls).attack_speed, 139);
    s.hero(ls).level(15);
    assert_eq!(s.view(ls).attack_speed, 221);
    s.break_passives(ls, 4.s());
    assert_eq!(s.view(ls).attack_speed, 161);
}

#[test]
fn infest_and_consume_creep_heals_bursts_and_applies_shard_dot() {
    let (mut s, [ls, foe]) = ls_passive(18, &[(Ab::INFEST, 3)], 250);
    s.hero(ls).shard();
    let creep = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(100));
    s.hero(ls).set_pools(20, 100);
    let normal_regen = s.view(ls).hp_regen;

    s.hero(ls)
        .cast_on(Ab::INFEST, creep)
        .until_effect(ls, Ef::INFEST);
    let hp_in = s.view(ls).hp;
    s.advance(1.s());
    // The 4% bonus truncates to Q16.16 per frame. Whole HP deltas floor or ceil the sum.
    let gain = normal_regen + Fixed::from_ratio(s.view(ls).max_hp * 4, 3000).mul_ratio(30, 1);
    assert!((gain.to_int()..=-(-gain).to_int()).contains(&(s.view(ls).hp - hp_in)));

    assert_eq!(
        s.measure(ls, |s| {
            s.hero(ls).cast(Ab::CONSUME).until_cast();
            s.wait_gone(creep);
        })
        .damaged(foe)
        .by_ability(Ab::INFEST)
        .amounts(),
        [292]
    );
    s.expect_no_effect(ls, Ef::INFEST);
    s.expect_effect(foe, Ef::INFEST_DOT);
}

#[test]
fn scepter_infest_on_enemy_hero_attacks_from_inside_and_auto_exits() {
    let (mut s, [ls, foe]) = arena_facing([
        rad(HeroId::LIFE_STEALER, 18, &[(Ab::INFEST, 3)])
            .scepter()
            .held(),
        dire(HeroId::PUDGE, 350, 20, &[]).held(),
    ]);
    let (ls_start, foe_hp0) = (s.view(ls).pos, s.view(foe).hp);
    s.hero(ls)
        .cast_on(Ab::INFEST, foe)
        .until_effect(ls, Ef::INFEST);
    assert!(ls_start.distance_squared(s.view(foe).pos) >= 300 * 300);
    s.advance(1.5.s());
    s.expect_no_status(foe, Sf::DISARMED);
    assert!(s.view(foe).hp < foe_hp0);
    s.wait_effect_end(ls, Ef::INFEST);

    s.hero(ls).reset_hero();
    s.expect_no_effect(ls, Ef::INFEST);
}

#[test]
fn feast_stacks_survive_respawn_and_clear_on_reset_hero() {
    let (mut s, [ls, _]) = ls_duel(6, &[(Ab::FEAST, 1)], 400);
    s.hero(ls).item(ItemId::DAGON_5);
    let base_hp = s.view(ls).max_hp;
    let creep = s.spawn_demo_melee_creep(ls, Team::Dire, arena_east(150));
    s.hero(ls).use_item_on(ItemId::DAGON_5, creep).until_cast();
    s.wait_gone(creep);
    assert_eq!(s.view(ls).max_hp, base_hp + 1);

    s.hero(ls).suicide().respawn();
    s.expect_effect(ls, Ef::FEAST);
    assert_eq!(s.view(ls).max_hp, base_hp + 1);

    s.hero(ls).reset_hero();
    s.expect_no_effect(ls, Ef::FEAST);
}

#[test]
fn infest_hides_and_disables_the_passenger_and_scales_the_hosts_health_once() {
    let (mut s, [ls, friend, _]) = TestServer::arena([
        rad(HeroId::LIFE_STEALER, 18, &[(Ab::RAGE, 1), (Ab::INFEST, 3)]),
        Seat::rad(HeroId::PUDGE).east(100),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .build();
    let old_max = s.view(friend).max_hp;
    let start = s.game_time();
    s.hero(friend).set_pools(50, 100);
    s.hero(ls)
        .cast_on(Ab::INFEST, friend)
        .until_effect(ls, Ef::INFEST);

    let new_max = old_max + 1200;
    assert_eq!(s.view(friend).max_hp, new_max);
    // Regeneration earned before Infest scales with the old health share.
    let frames = dotaoss_scenarios::frames(s.game_time() - start);
    let regen = s.view(friend).hp_regen;
    let gain = regen.mul_ratio(frames, 30).mul_ratio(new_max, old_max);
    assert_eq!(s.view(friend).hp, new_max / 2 + gain.to_int());
    let v = s.view(ls);
    assert!(v.is_out_of_game() && v.is_invulnerable() && v.is_phased());

    s.hero(friend).at(arena_east(250));
    assert_eq!(s.view(ls).pos, s.view(friend).pos);
    s.hero(ls).try_cast(Ab::RAGE).expect_any_rejected();
    s.expect_no_effect(ls, Ef::RAGE);

    s.hero(ls).cast(Ab::CONSUME).until_cast();
    assert!(!s.view(ls).is_out_of_game());
}

#[test]
fn infest_automatically_controls_an_enemy_creep_until_consume() {
    let (mut s, [ls, foe]) = ls_duel(6, &[(Ab::INFEST, 1)], 650);
    let host = s.spawn_wave_creep_at(ls, true, arena_east(100));
    verify_controlled_infest_host(&mut s, ls, host, foe, 15, 950);

    s.hero(ls).cast(Ab::CONSUME).until_cast();
    s.wait_gone(host);
    s.expect_no_effect(ls, Ef::INFEST);
}

#[test]
fn infest_automatically_controls_a_neutral_creep_and_restores_it_on_reset() {
    let (mut s, [ls, foe]) = TestServer::arena([
        rad(HeroId::LIFE_STEALER, 6, &[(Ab::INFEST, 1)]),
        Seat::dire(HeroId::PUDGE).east(650),
    ])
    .with_spectator()
    .build();
    let (_, pos) = s.spawn_camp_neutral(ls, NeutralKind::Kobold);
    s.hero(ls).hold().at(pos + Vec2::from_ints(120, 0));
    s.hero(foe).hold().at(pos + Vec2::from_ints(500, 0));
    let host_ls = s.require_unit(ls, |u| {
        u.neutral_creep == Some(NeutralKind::Kobold.id()) && u.pos.within(pos, Fixed::from_int(80))
    });
    verify_controlled_infest_host(&mut s, ls, host_ls, foe, 15, 680);

    s.hero(ls).reset_hero();
    let restored = s.unit_view(host_ls);
    assert!(
        restored.team == Team::Neutral
            && restored.move_speed >= Fixed::from_int(290)
            && restored.try_ability(Ab::CONSUME).is_none()
    );
}

#[test]
fn losing_infest_restores_the_living_host_without_consuming_it() {
    let (mut s, [rubick, ls, foe]) = TestServer::arena([
        rad(HeroId::RUBICK, 6, &[(Ab::SPELL_STEAL, 1)]),
        dire(HeroId::LIFE_STEALER, 500, 6, &[(Ab::INFEST, 1)]),
        Seat::dire(HeroId::PUDGE).east(650),
    ])
    .passive()
    .build();
    s.hero(ls)
        .cast_on(Ab::INFEST, foe)
        .until_effect(ls, Ef::INFEST)
        .cast(Ab::CONSUME)
        .until_cast();
    s.hero(rubick).cast_on(Ab::SPELL_STEAL, ls).until_cast();
    s.wait_until(2.s(), "Rubick steals Infest", |s| {
        s.view(rubick).ability_level(Ab::INFEST) == Some(1)
    });

    s.advance(175.s());
    let host = s.spawn_wave_creep_at(rubick, true, arena_east(100));
    s.hero(rubick)
        .cast_on(Ab::INFEST, host)
        .until_effect(rubick, Ef::INFEST);
    assert_eq!(
        (s.unit_view(host).team, s.unit_view(host).max_hp),
        (Team::Radiant, 950)
    );

    s.wait_until(15.s(), "Spell Steal expires", |s| {
        s.view(rubick).ability_level(Ab::INFEST).is_none()
    });
    assert!(!s.view(rubick).is_out_of_game());
    let r = s.unit_view(host);
    assert_eq!(
        (r.team, r.max_hp, r.move_speed),
        (Team::Dire, 550, Fixed::from_int(325))
    );
}

#[test]
fn infested_allied_lane_creep_steers_drains_and_can_cast_consume() {
    let (mut s, [ls, foe]) = TestServer::arena([
        rad(HeroId::LIFE_STEALER, 6, &[(Ab::INFEST, 1)]),
        Seat::dire(HeroId::PUDGE).east(900).passive(),
    ])
    .build();
    let host = s.spawn_wave_creep_at(ls, false, arena_east(100));
    verify_controlled_infest_host(&mut s, ls, host, foe, 15, 950);
    s.unit(host).hold();

    let ms_before_boots = s.unit_view(host).move_speed;
    s.hero(ls).item(ItemId::BOOTS);
    s.advance(100.ms());
    let expected_boots = s.view(ls).move_speed.mul_ratio(115, 100);
    assert!(
        s.unit_view(host).move_speed > ms_before_boots + Fixed::from_int(45)
            && s.unit_view(host).move_speed == expected_boots
    );

    let mark = s.checkpoint();
    s.wait_until(1.5.s(), "allied Infest creep drain beat", |s| {
        s.events_for(ls).since(mark).damaged(host).any()
    });
    assert_eq!(s.events_for(ls).since(mark).damaged(host).amounts()[0], 15);

    s.unit(host).cast(Ab::CONSUME);
    s.wait_gone(host);
    s.expect_no_effect(ls, Ef::INFEST);
}

#[test]
fn infest_takes_an_already_owned_allied_creep_then_restores_its_player() {
    let (mut s, [ls, chen, foe]) = TestServer::arena([
        rad(HeroId::LIFE_STEALER, 12, &[(Ab::INFEST, 2)]),
        ally(HeroId::CHEN, -140, 7, &[(Ab::HOLY_PERSUASION, 4)]),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .with_spectator()
    .build();
    let (_, pos) = s.spawn_camp_neutral(ls, NeutralKind::Kobold);
    s.hero(ls).hold().at(pos + Vec2::from_ints(120, 0));
    s.hero(chen).hold().at(pos + Vec2::from_ints(180, 0));
    s.hero(foe).hold().at(pos + Vec2::from_ints(600, 0));
    let is_kobold = |u: &dotaoss_proto::UnitView| {
        u.neutral_creep == Some(NeutralKind::Kobold.id()) && u.pos.within(pos, Fixed::from_int(80))
    };
    let (host_ls, host_chen) = (
        s.require_unit(ls, is_kobold),
        s.require_unit(chen, is_kobold),
    );

    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, host_chen)
        .until_cast();
    let (chen_hp, chen_ms) = (
        s.unit_view(host_chen).max_hp,
        s.unit_view(host_chen).move_speed,
    );
    let move_ord = Order::MoveDirection { toward: pos };
    s.unit(host_chen).try_order(move_ord).expect_accepted();

    verify_controlled_infest_host(&mut s, ls, host_ls, foe, 20, chen_hp + 800);
    s.unit(host_chen)
        .try_order(move_ord)
        .expect_rejected(RejectReason::NotYourUnit);

    s.hero(ls).reset_hero();
    s.unit(host_chen).try_order(move_ord).expect_accepted();
    let restored_ms = s.unit_view(host_chen).move_speed;
    assert!(
        restored_ms >= Fixed::from_int(309)
            && restored_ms <= chen_ms
            && s.unit_view(host_chen).max_hp == chen_hp
    );
}

#[test]
fn infest_controls_ordinary_summons_but_does_not_take_the_allied_golems_player() {
    let (mut s, [ls, lycan, foe]) = TestServer::arena([
        rad(HeroId::LIFE_STEALER, 6, &[(Ab::INFEST, 1)]),
        Seat::rad(HeroId::LYCAN)
            .east(100)
            .learn(Ab::SUMMON_WOLVES, 1),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .build();
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    let wolf_id = s.wait_summons(lycan, Ab::SUMMON_WOLVES, 1)[0].id();
    let wolf = s.unit_handle(ls, wolf_id);
    let wolf_hp = s.unit_view(wolf).max_hp;
    verify_controlled_infest_host(&mut s, ls, wolf, foe, 15, wolf_hp + 400);

    let (mut g, [ls2, warlock, _]) = TestServer::arena([
        rad(HeroId::LIFE_STEALER, 6, &[(Ab::INFEST, 1)]),
        ally(HeroId::WARLOCK, -300, 6, &[(Ab::CHAOTIC_OFFERING, 1)]),
        Seat::dire(HeroId::PUDGE).east(900),
    ])
    .build();
    g.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(100))
        .until_cast();
    let golem_wl = g.wait_summons(warlock, Ab::CHAOTIC_OFFERING, 1)[0];
    let golem_ls = g.unit_handle(ls2, golem_wl.id());
    check_hero_eligible_host(&mut g, ls2, golem_ls, golem_wl, Team::Radiant, ARENA_WEST);
    assert_eq!(
        (
            g.unit_view(golem_wl).max_hp,
            g.unit_view(golem_wl).move_speed
        ),
        (1900, Fixed::from_int(368))
    );
    g.advance(1.s());
    assert_eq!(g.unit_view(golem_wl).hp, 1900);
    g.hero(ls2).cast(Ab::CONSUME).until_cast();
    assert_eq!(
        (
            g.unit_view(golem_wl).max_hp,
            g.unit_view(golem_wl).move_speed
        ),
        (1500, Fixed::from_int(320))
    );
}

#[test]
fn spirit_bear_uses_hero_eligibility_and_never_transfers_its_owner() {
    for side in [Team::Radiant, Team::Dire] {
        let (mut s, [ls, druid, _]) = TestServer::arena([
            rad(HeroId::LIFE_STEALER, 6, &[(Ab::INFEST, 1)]),
            Seat::new(side, HeroId::LONE_DRUID).east(-300),
            Seat::dire(HeroId::PUDGE).east(1200),
        ])
        .build();
        s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
        let bear_ld = s.require_unit(druid, |u| u.kind == UnitKind::CreepHero);
        s.unit(bear_ld).hold().at(arena_east(100));
        let bear_ls = s.unit_handle(ls, bear_ld.id());

        check_hero_eligible_host(&mut s, ls, bear_ls, bear_ld, side, ARENA_WEST);
        let bv = s.unit_view(bear_ld);
        if side == Team::Radiant {
            assert_eq!(
                (bv.max_hp, bv.move_speed),
                (1900, Fixed::from_ratio(713, 2))
            );
        } else {
            assert_eq!((bv.max_hp, bv.move_speed), (1500, Fixed::from_int(310)));
        }
        s.hero(ls).cast(Ab::CONSUME).until_cast();
        assert!(s.try_unit_view(bear_ld).is_some());
    }
}

#[test]
fn scepter_enables_infest_on_an_enemy_warlock_golem_without_control() {
    let (mut s, [ls, warlock]) = TestServer::arena([
        rad(HeroId::LIFE_STEALER, 6, &[(Ab::INFEST, 1)]),
        dire(HeroId::WARLOCK, -300, 6, &[(Ab::CHAOTIC_OFFERING, 1)]),
    ])
    .build();
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(100))
        .until_cast();
    let golem_id = s.wait_summons(warlock, Ab::CHAOTIC_OFFERING, 1)[0].id();
    s.wait_status_end(ls, Sf::STUNNED);
    let golem_ls = s.unit_handle(ls, golem_id);
    s.hero(ls).cast_on(Ab::INFEST, golem_ls);
    s.advance(300.ms());
    s.expect_no_effect(ls, Ef::INFEST);

    s.hero(ls)
        .scepter()
        .cast_on(Ab::INFEST, golem_ls)
        .until_effect(ls, Ef::INFEST);
    let gv = s.unit_view(golem_ls);
    assert_eq!(
        (gv.team, gv.max_hp, gv.move_speed),
        (Team::Dire, 1500, Fixed::from_int(320))
    );
}

#[test]
fn helm_dominated_hosts_follow_hero_eligibility_and_keep_the_dominators_control() {
    for side in [Team::Radiant, Team::Dire] {
        let (mut s, [ls, dom, _]) = TestServer::arena([
            rad(HeroId::LIFE_STEALER, 6, &[(Ab::INFEST, 1)]),
            Seat::new(side, HeroId::WARLOCK)
                .east(-150)
                .item(ItemId::HELM_OF_THE_DOMINATOR),
            Seat::dire(HeroId::PUDGE).east(1500),
        ])
        .with_spectator()
        .build();
        let (_, pos) = s.spawn_camp_neutral(ls, NeutralKind::Kobold);
        s.hero(ls).hold().at(pos + Vec2::from_ints(120, 0));
        s.hero(dom).hold().at(pos + Vec2::from_ints(180, 0));
        let host_dom = s.require_unit(dom, |u| {
            u.neutral_creep == Some(NeutralKind::Kobold.id())
                && u.pos.within(pos, Fixed::from_int(80))
        });

        s.hero(dom)
            .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, host_dom)
            .until_completed();
        assert_eq!(s.unit_view(host_dom).team, side);
        let host_ls = s.require_unit(ls, |u| {
            u.team == side
                && u.neutral_creep == Some(NeutralKind::Kobold.id())
                && u.pos.within(pos, Fixed::from_int(80))
        });

        check_hero_eligible_host(&mut s, ls, host_ls, host_dom, side, pos);
        let hv = s.unit_view(host_dom);
        if side == Team::Radiant {
            assert!(hv.max_hp == 1400 && hv.move_speed >= Fixed::from_ratio(851, 2));
        } else {
            assert!(hv.max_hp == 1000 && hv.move_speed >= Fixed::from_int(370));
        }
        s.hero(ls).cast(Ab::CONSUME).until_cast();
        assert!(s.try_unit_view(host_dom).is_some());
    }
}

#[test]
fn scepter_infest_is_absorbed_by_echo_shell() {
    let (mut s, [ls, reflector]) = arena_facing([
        rad(HeroId::LIFE_STEALER, 18, &[(Ab::INFEST, 3)]).scepter(),
        dire(HeroId::LIFE_STEALER, 150, 18, &[(Ab::INFEST, 3)]).scepter(),
    ]);
    s.activate_lotus(ls);
    s.activate_lotus(reflector);
    s.hero(ls).cast_on(Ab::INFEST, reflector).until_cast();
    s.advance(300.ms());
    s.expect_no_effect(ls, Ef::INFEST);
    s.expect_no_effect(reflector, Ef::INFEST);
}

#[test]
fn consume_tracks_infest_levels_without_costing_points() {
    let (mut s, [ls, friend, _]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER).level(18).held(),
        Seat::rad(HeroId::PUDGE).east(100).held(),
        Seat::dire(HeroId::PUDGE).east(600).held(),
    ])
    .build();
    assert_eq!(s.view(ls).ability_level(Ab::CONSUME), None);
    for level in 1..=3u8 {
        s.hero(ls).learn_ability_order(Ab::INFEST);
        s.hero(ls)
            .cast_on(Ab::INFEST, friend)
            .until_effect(ls, Ef::INFEST);
        assert_eq!(
            (
                s.view(ls).ability_level(Ab::CONSUME),
                s.view(ls).ability(Ab::CONSUME).learnable
            ),
            (Some(level), Some(false))
        );
        s.hero(ls).cast(Ab::CONSUME).until_cast().refresh();
    }
}

#[test]
fn feast_uses_the_allied_creep_deny_threshold_and_excludes_roshan() {
    let (mut s, [ls, _]) = TestServer::arena([
        rad(HeroId::LIFE_STEALER, 10, &[(Ab::FEAST, 4)]),
        Seat::dire(HeroId::PUDGE).east(1500),
    ])
    .with_spectator()
    .at_game_time(1)
    .build();
    let creep = s.spawn_demo_melee_creep(ls, Team::Radiant, arena_east(100));
    let creep_max = s.unit_view(creep).max_hp;

    s.hero(ls)
        .damage_on(creep, (creep_max * 40 / 100) as u16, DamageKind::Pure);
    s.measure(ls, |s| {
        s.hero(ls).attack(creep);
        s.advance(1.s());
    })
    .damaged(creep)
    .assert_none();

    s.hero(ls)
        .damage_on(creep, (creep_max * 25 / 100) as u16, DamageKind::Pure);
    assert!(hit_dmg(&mut s, ls, ls, creep) < s.view(ls).attack_damage_max + 5);

    let rosh_pos = s
        .full_view()
        .units()
        .find(|u| u.kind == UnitKind::Roshan)
        .expect("Roshan on map")
        .pos;
    let dx = if rosh_pos.x.to_int() < 8000 { 80 } else { -80 };
    let dy = if rosh_pos.y.to_int() < 8000 { 80 } else { -80 };
    s.hero(ls)
        .hold()
        .at(rosh_pos + Vec2::from_ints(dx, dy))
        .set_pools(40, 100);
    let roshan = s.roshan(ls).expect("Roshan visible");
    let hp_before = s.view(ls).hp;
    let rosh_dmg = hit_dmg(&mut s, ls, ls, roshan);
    assert!(rosh_dmg <= s.view(ls).attack_damage_max && s.view(ls).hp <= hp_before + 15);
}

#[test]
fn open_wounds_resumes_after_immunity_and_does_not_heal_reflected_damage() {
    let (mut s, [ls, foe]) = ls_passive(15, &[(Ab::OPEN_WOUNDS, 4)], 300);
    s.hero(ls)
        .talent(TalentSlot(2))
        .item("item_blade_mail")
        .item(ItemId::DAGON);
    s.hero(foe).item(ItemId::DAGON).spell_immune(2.s());
    s.hero(ls)
        .cast_on(Ab::OPEN_WOUNDS, foe)
        .until_effect(foe, Ef::OPEN_WOUNDS);

    s.hero(ls).set_pools(30, 100);
    let hp_bkb = s.view(ls).hp;
    s.hero(ls).use_item_on(ItemId::DAGON, foe).until_hit();
    assert!(s.view(ls).hp <= hp_bkb + 5);

    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    s.hero(ls)
        .use_item("item_blade_mail")
        .until_completed()
        .set_pools(50, 100);
    let hp_pre_refl = s.view(ls).hp;
    s.measure(ls, |s| {
        s.hero(foe).use_item_on(ItemId::DAGON, ls).until_hit();
    })
    .damaged(foe)
    .assert_any();
    assert!(s.view(ls).hp < hp_pre_refl);

    s.hero(ls).refresh().set_pools(30, 100);
    let hp_norm = s.view(ls).hp;
    let dealt = s
        .hero(ls)
        .use_item_on(ItemId::DAGON, foe)
        .until_hit_on(foe)
        .damage_on(foe);
    assert!(s.view(ls).hp - hp_norm >= dealt / 2 - 3);
}

#[test]
fn infest_shard_burn_ticks_only_after_debuff_immunity_ends() {
    let (mut s, [ls, foe]) = ls_passive(18, &[(Ab::INFEST, 3)], 300);
    s.hero(ls).shard();
    let host = s.spawn_demo_neutral_at(ls, NeutralKind::EnragedWildkin, arena_east(100));
    s.hero(foe).spell_immune(1.5.s());

    s.hero(ls)
        .cast_on(Ab::INFEST, host)
        .until_effect(ls, Ef::INFEST)
        .cast(Ab::CONSUME)
        .until_cast();
    s.wait_gone(host);
    s.expect_effect(foe, Ef::INFEST_DOT);

    s.measure(ls, |s| s.advance(1.s()))
        .damaged(foe)
        .by_ability(Ab::INFEST)
        .assert_none();
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);
    assert!(
        s.measure(ls, |s| s.advance(1.1.s()))
            .damaged(foe)
            .by_ability(Ab::INFEST)
            .total()
            > 50
    );
}

#[test]
fn feast_heals_at_half_strength_when_an_allied_creep_is_denied() {
    let (mut s, [ls, _]) = ls_duel(10, &[(Ab::FEAST, 4)], 1000);
    let creep = s.spawn_demo_melee_creep(ls, Team::Radiant, arena_east(100));
    let creep_max = s.unit_view(creep).max_hp;
    s.hero(ls)
        .damage_on(creep, (creep_max - 10) as u16, DamageKind::Pure)
        .set_pools(40, 100);
    let hp0 = s.view(ls).hp;

    s.hero(ls).attack(creep).until_hit();
    s.wait_gone(creep);
    let expected = creep_max * 325 / 20_000;
    assert!((expected..=expected + 5).contains(&(s.view(ls).hp - hp0)));
}

#[test]
fn open_wounds_starts_at_its_first_slow_step_through_status_resistance() {
    let (mut s, [ls, foe]) = ls_duel(12, &[(Ab::OPEN_WOUNDS, 4)], 400);
    s.set_status_resist(foe, 5000, 20.s());
    s.hero(ls)
        .cast_on(Ab::OPEN_WOUNDS, foe)
        .until_effect(foe, Ef::OPEN_WOUNDS);
    assert_eq!(s.view(foe).move_speed, Fixed::from_int(140));
}

#[test]
fn open_wounds_eases_its_slow_one_listed_step_each_second() {
    let (mut s, [ls, foe]) = ls_duel(12, &[(Ab::OPEN_WOUNDS, 4)], 400);
    s.hero(ls)
        .cast_on(Ab::OPEN_WOUNDS, foe)
        .until_effect(foe, Ef::OPEN_WOUNDS);

    let mut speeds = Vec::new();
    for _ in 0..7 {
        s.advance(100.ms());
        speeds.push(s.view(foe).move_speed.to_int());
        s.advance(900.ms());
    }
    assert_eq!(speeds, [140, 140, 168, 196, 224, 252, 252]);
    s.advance(100.ms());
    s.expect_no_effect(foe, Ef::OPEN_WOUNDS);
}

#[test]
fn feast_adds_its_max_hp_damage_to_an_ordinary_swing() {
    let swing = |ranks: u8| -> i32 {
        let mut spec = Seat::rad(HeroId::LIFE_STEALER).level(10);
        if ranks > 0 {
            spec = spec.learn(Ab::FEAST, ranks);
        }
        let (mut s, [ls, foe]) =
            TestServer::arena([spec, Seat::dire(HeroId::PUDGE).east(140).no_auto_attack()])
                .seed(11)
                .facing_each_other()
                .build();
        hit_dmg(&mut s, ls, ls, foe)
    };
    assert!(swing(4) > swing(0) + 10);
}

#[test]
fn lifestealer_shard_applies_open_wounds_on_exit_from_an_allied_hero() {
    let (s, [_, _, axe]) = leave_allied_hero_with_shard();
    s.expect_effect(axe, Ef::OPEN_WOUNDS);
}

#[test]
fn lifestealer_shard_reserves_infest_burn_for_consumed_creeps() {
    let (s, [_, _, axe]) = leave_allied_hero_with_shard();
    s.expect_no_effect(axe, Ef::INFEST_DOT);
}

#[test]
fn lifestealer_shard_infest_burn_scales_with_the_consumed_wildkins_health() {
    let burn = |hp_pct: u8| -> i32 {
        let (mut s, [ls, axe]) = TestServer::arena([
            Seat::rad(HeroId::LIFE_STEALER)
                .level(18)
                .max_abilities()
                .shard(),
            dire(HeroId::AXE, 380, 18, &[]),
        ])
        .passive()
        .build();
        let wildkin = s.spawn_demo_neutral_at(ls, NeutralKind::Wildkin, arena_east(120));
        s.hero(ls)
            .cast_on(Ab::INFEST, wildkin)
            .until_effect(ls, Ef::INFEST);
        s.unit(wildkin).set_pools(hp_pct, 100);
        s.hero(ls).cast(Ab::CONSUME).until_cast();
        s.wait_gone(wildkin);
        s.wait_effect(axe, Ef::INFEST_DOT);
        s.measure(axe, |s| s.advance(3.s()))
            .damaged(axe)
            .by_ability(Ab::INFEST)
            .total()
    };
    let (full, wounded) = (burn(80), burn(25));
    assert!(full > wounded && wounded > 0);
}

#[test]
fn lifestealer_scepter_infest_cannot_enter_debuff_immune_enemy_hero() {
    let (mut s, [ls, axe]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(18)
            .max_abilities()
            .scepter(),
        dire(HeroId::AXE, 120, 18, &[]),
    ])
    .passive()
    .build();
    s.activate_bkb(axe);
    s.hero(ls).try_cast_on(Ab::INFEST, axe).allow_rejected();
    s.advance(0.5.s());
    s.expect_no_effect(ls, Ef::INFEST);
    s.expect_no_effect(axe, Ef::INFEST_EFFECT);
}

#[test]
fn lifestealer_shard_infest_dot_is_undispellable() {
    let (mut s, [ls, axe]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(18)
            .max_abilities()
            .shard(),
        dire(HeroId::AXE, 180, 18, &[]),
    ])
    .passive()
    .build();
    let creep = s.spawn_wave_creep_at(ls, true, arena_east(80));
    s.hero(ls)
        .control(creep, ControlKind::Stun, 4.s())
        .cast_on(Ab::INFEST, creep)
        .until_effect(ls, Ef::INFEST)
        .cast(Ab::CONSUME)
        .until_cast();
    s.wait_effect(axe, Ef::INFEST_DOT);
    s.activate_lotus(axe);
    s.advance(100.ms());
    s.expect_effect(axe, Ef::INFEST_DOT);
}

#[test]
fn lifestealer_casting_infest_applies_basic_dispel_to_self() {
    let (mut s, [ls, cm, sven]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER).level(18).max_abilities(),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(300)
            .level(18)
            .max_abilities(),
        Seat::rad(HeroId::SVEN).east(80),
    ])
    .passive()
    .build();
    let ls_pos = s.view(ls).pos;
    s.hero(cm)
        .cast_on(Ab::CRYSTAL_NOVA, ls_pos)
        .until_effect(ls, Ef::CRYSTAL_NOVA);
    s.hero(ls)
        .cast_on(Ab::INFEST, sven)
        .until_effect(ls, Ef::INFEST);
    s.expect_no_effect(ls, Ef::CRYSTAL_NOVA);
}

#[test]
fn lifestealer_scepter_infest_does_not_disarm_enemy_hero() {
    let (mut s, [ls, sven, axe]) = TestServer::arena([
        rad(HeroId::LIFE_STEALER, 12, &[(Ab::INFEST, 2)]).scepter(),
        Seat::rad(HeroId::SVEN).east(320),
        Seat::dire(HeroId::AXE).east(200),
    ])
    .immortal_heroes(true)
    .build();
    s.hero(ls).cast_on(Ab::INFEST, axe).until_cast();
    let sven_hp0 = s.view(sven).hp;
    s.hero(axe).attack(sven).until_hit_on(sven);
    assert!(s.view(sven).hp < sven_hp0);
}

#[test]
fn lifestealer_ghoul_frenzy_grants_no_passive_move_speed() {
    let (mut s, [ls, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER).level(20).no_auto_attack(),
        Seat::dire(HeroId::AXE).east(400).level(15).no_auto_attack(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.observe(ls).move_speed.assert_eq(Fixed::from_int(320));
}
