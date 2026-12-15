//! Black-box causal end-to-end tests for Gyrocopter (`npc_dota_hero_gyrocopter`, Dota 7.42a).

use dotaoss_client::IssuedOrder;
use dotaoss_core::Talent;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, DraftedKit, EffectId as Ef, EventKind, Fixed, HeroId, Inflictor,
    ItemId, ModifierSpec, Order, SlotId, StatusFlags, Target, Team, UnitKind, UnitView, Vec2,
};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, ScenarioBuilder, Seat, SeatHandle, SeatSpec, TestServer, arena_east,
    arena_offset,
};

fn gyro_duel(lvl: u8, skills: &[(Ab, u8)], foe: HeroId, dx: i32) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER).level(lvl).skills(skills),
        Seat::dire(foe).east(dx),
    ])
    .passive()
    .build()
}

#[test]
fn gyrocopter_stats_hp_talent_and_afterburner_stacking_break_expiry_and_l25_talent() {
    let (mut s, [gyro, foe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER),
        Seat::dire(HeroId::SHADOW_DEMON).east(300).passive(),
    ])
    .build();
    s.hero(gyro).root_self(40.s());

    // L10L +175 HP talent (`Talent::Hp175`).
    assert_eq!(s.view(gyro).move_speed, Fixed::from_int(315));
    s.hero(gyro).level(10);
    let hp0 = s.view(gyro).max_hp;
    s.hero(gyro).talent(Talent::Hp175);
    assert_eq!(s.view(gyro).max_hp, hp0 + 175);

    // Afterburner: hero hit grants +1 MS (316), creep hit grants +0.5 MS (316.5).
    s.hero(gyro).attack(foe).until_hit();
    s.hero(gyro).stop();
    s.advance(50.ms());
    assert_eq!(s.view(gyro).move_speed, Fixed::from_int(316));
    let creep = s.spawn_demo_melee_creep(gyro, Team::Dire, arena_east(200));
    s.unit(creep).root_self(40.s()).disarm_self(40.s());
    s.hero(gyro).attack(creep).until_hit();
    s.hero(gyro).stop();
    s.advance(50.ms());
    assert_eq!(s.view(gyro).move_speed, Fixed::from_ratio(633, 2));

    // Break prevents new stacks while preserving existing stacks.
    s.hero(gyro).break_passives(2.s());
    s.expect_status(gyro, StatusFlags::BROKEN);
    let ms_broken = s.view(gyro).move_speed;
    s.hero(gyro).attack(foe).until_hit();
    s.hero(gyro).stop();
    s.advance(50.ms());
    assert_eq!(s.view(gyro).move_speed, ms_broken);

    // Existing stacks expire back to 315 MS after L1 duration (5.0s).
    s.advance(5.5.s());
    assert_eq!(s.view(gyro).move_speed, Fixed::from_int(315));

    // L25L 2x Afterburner Move Speed talent: +2 MS hero + +1 MS creep = +3 MS (318).
    s.hero(gyro).level(25).talent(Talent::AfterburnerSpeed);
    s.hero(gyro).attack(foe).until_hit();
    s.hero(gyro).stop();
    s.hero(gyro).attack(creep).until_hit();
    s.hero(gyro).stop();
    s.advance(50.ms());
    assert_eq!(s.view(gyro).move_speed, Fixed::from_int(318));
}

#[test]
fn rocket_barrage_cadence_flight_time_and_l20_talent() {
    let run_barrage = |with_talent: bool| {
        let (mut s, [gyro, foe]) = gyro_duel(20, &[(Ab::ROCKET_BARRAGE, 4)], HeroId::PUDGE, 250);
        s.hero(foe).level(15);
        if with_talent {
            s.hero(gyro).talent(Talent::RocketBarrageDamage);
        }
        let mark = s.checkpoint();
        let cast_t = s.game_time();
        s.hero(gyro).cast(Ab::ROCKET_BARRAGE).until_cast();
        s.expect_no_damage(gyro, mark, foe);
        s.advance(3.8.s());
        let foe_id = s.entity_of(gyro, foe);
        s.events_for(gyro)
            .since(mark)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(Ab::ROCKET_BARRAGE)),
                    ..
                } if Some(target) == foe_id => Some((e.time.saturating_sub(cast_t), amount)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    let base_hits = run_barrage(false);
    assert_eq!(base_hits.len(), 30);
    assert!(base_hits[0].0 > 100.ms());
    assert!(
        base_hits
            .windows(2)
            .all(|w| (95.ms()..=105.ms()).contains(&w[1].0.saturating_sub(w[0].0)))
    );
    assert!(base_hits.iter().all(|&(_, a)| a == 19));

    let talent_hits = run_barrage(true);
    assert_eq!(talent_hits.len(), 30);
    assert!(talent_hits.iter().all(|&(_, a)| a == 28));
}

#[test]
fn rocket_barrage_skips_invis_and_is_basic_dispellable() {
    let (mut s, [gyro, nyx]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(7)
            .learn(Ab::ROCKET_BARRAGE, 4),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(250)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .item(ItemId::CYCLONE),
    ])
    .with_fog()
    .passive()
    .build();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();

    let nyx_hp0 = s.view(nyx).hp;
    s.hero(gyro)
        .cast(Ab::ROCKET_BARRAGE)
        .until_effect(gyro, Ef::ROCKET_BARRAGE);
    s.advance(1.s());
    assert_eq!(s.view(nyx).hp, nyx_hp0, "skips invisible enemies");

    s.hero(nyx).use_item_on(ItemId::CYCLONE, gyro).until_cast();
    s.advance(50.ms());
    s.expect_no_effect(gyro, Ef::ROCKET_BARRAGE);
}

#[test]
fn rocket_barrage_in_flight_lands_beyond_range_and_chasm_stone_widens_aoe() {
    let (mut s, [gyro, foe]) = gyro_duel(7, &[(Ab::ROCKET_BARRAGE, 4)], HeroId::PUDGE, 380);
    s.hero(foe).item(ItemId::CYCLONE);

    let hp0 = s.view(foe).hp;
    s.hero(gyro).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.advance(120.ms());
    assert_eq!(s.view(foe).hp, hp0);
    s.hero(foe)
        .use_item_on(ItemId::CYCLONE, gyro)
        .until_cast()
        .at(arena_east(500));
    s.advance(0.8.s());
    assert!(s.view(foe).hp < hp0, "in-flight rocket lands beyond 400u");

    // Chasm Stone (+40 AoE -> 440u) widens acquisition radius to hit enemy at 430u.
    s.wait_effect_end(gyro, Ef::CYCLONE);
    s.hero(foe).root_self(20.s()).at(arena_east(430));
    let hp_aoe = s.view(foe).hp;
    s.hero(gyro).refresh().cast(Ab::ROCKET_BARRAGE).until_cast();
    s.advance(0.7.s());
    assert!(s.view(foe).hp >= hp_aoe, "base 400u misses at 430u");
    s.hero(gyro).item(ItemId::CHASM_STONE);
    s.advance(1.s());
    assert!(s.view(foe).hp < hp_aoe, "Chasm Stone 440u hits at 430u");
}

#[test]
fn rocket_barrage_in_flight_disjointed_by_blink() {
    let (mut s, [gyro, foe]) = gyro_duel(7, &[(Ab::ROCKET_BARRAGE, 4)], HeroId::PUDGE, 380);
    s.hero(foe).item(ItemId::CYCLONE).item("item_blink");
    let hp0 = s.view(foe).hp;
    s.hero(gyro).cast(Ab::ROCKET_BARRAGE).until_cast();
    s.advance(120.ms());
    s.hero(foe)
        .use_item_on(ItemId::CYCLONE, gyro)
        .until_cast()
        .use_item_on("item_blink", arena_east(900))
        .until_cast();
    s.advance(0.8.s());
    assert_eq!(s.view(foe).hp, hp0, "Blink disjoints in-flight rocket");
}

#[test]
fn homing_missile_arms_tracks_invis_talents_and_leaves_vision() {
    let (mut s, [gyro, nyx, bystander]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(15)
            .learn(Ab::HOMING_MISSILE, 4)
            .talent(Talent::HomingMissileDamage)
            .talent(Talent::HomingMissileStun),
        Seat::dire(HeroId::PUDGE)
            .east(600)
            .level(15)
            .item(ItemId::SHADOW_BLADE),
        Seat::dire(HeroId::LION).east(800),
    ])
    .with_fog()
    .passive()
    .build();

    let mark = s.checkpoint();
    s.hero(gyro).cast_on(Ab::HOMING_MISSILE, nyx).until_cast();
    assert!(s.seen_hero(gyro, nyx).has_effect(Ef::HOMING_MISSILE));
    s.hero(nyx).use_item(ItemId::SHADOW_BLADE).until_cast();
    s.advance(2.s());
    s.expect_no_damage(nyx, mark, nyx);
    s.wait_until(3.s(), "Homing Missile impacts", |s| {
        s.ability_damage_since(nyx, mark, Ab::HOMING_MISSILE, nyx) > 0
    });
    assert_eq!(
        s.ability_damage_since(nyx, mark, Ab::HOMING_MISSILE, nyx),
        315
    );
    s.expect_status(nyx, StatusFlags::STUNNED);

    // 4s lingering 400u impact vision still reveals bystander 200u from impact.
    s.hero(gyro).at(arena_offset(-2200, 0));
    s.advance(150.ms());
    assert!(s.can_see(gyro, bystander));
}

#[test]
fn homing_missile_destroyed_by_three_hero_attacks() {
    let (mut s, [gyro, foe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(7)
            .learn(Ab::HOMING_MISSILE, 4)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(250)
            .items(["item_hyperstone"; 3]),
    ])
    .build();
    s.hero(gyro).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    let missile = s.wait_spawn(foe, "Dire sees Homing Missile ward", |u| {
        u.team == Team::Radiant && u.kind == UnitKind::WardCombat
    });
    let hits = s
        .measure(foe, |s| {
            s.hero(foe).attack(missile);
            s.wait_gone(missile);
        })
        .damaged_unit(missile.id())
        .by_attack()
        .count();
    assert_eq!(hits, 3, "3 hero attacks must destroy Homing Missile");
    s.expect_no_status(foe, StatusFlags::STUNNED);
}

#[test]
fn homing_missile_blocked_by_linkens_and_shard_fires_barrage_without_afterburner() {
    // Linken's Sphere blocks Homing Missile on impact.
    let (mut s, [gyro, foe]) = gyro_duel(7, &[(Ab::HOMING_MISSILE, 4)], HeroId::PUDGE, 700);
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let hp0 = s.view(foe).hp;
    s.hero(gyro).cast_on(Ab::HOMING_MISSILE, foe).until_cast();
    s.advance(4.5.s());
    s.expect_no_status(foe, StatusFlags::STUNNED);
    assert_eq!(s.view(foe).hp, hp0);
    assert!(!s.view(foe).item_ready(ItemId::LINKENS_SPHERE));

    // Aghanim's Shard: fires Rocket Barrage after 1.0s delay while arming without triggering Afterburner.
    let (mut s4, [gyro4, foe4]) = gyro_duel(
        7,
        &[(Ab::ROCKET_BARRAGE, 4), (Ab::HOMING_MISSILE, 4)],
        HeroId::PUDGE,
        450,
    );
    s4.hero(gyro4).shard();
    let (hp4, ms0) = (s4.view(foe4).hp, s4.view(gyro4).move_speed);
    s4.hero(gyro4)
        .cast_on(Ab::HOMING_MISSILE, foe4)
        .until_cast();
    s4.advance(2.2.s());
    assert!(s4.view(foe4).hp < hp4 - 100 && s4.view(gyro4).move_speed == ms0);
}

#[test]
fn flak_cannon_charges_bkb_undispellable_and_talents() {
    let (mut s, [gyro, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(25)
            .learn(Ab::FLAK_CANNON, 4)
            .talent(Talent::FlakCannonAttacks)
            .talent(Talent::FlakCannonCooldown),
        Seat::dire(HeroId::PUDGE)
            .east(300)
            .item(ItemId::CYCLONE)
            .passive(),
        Seat::dire(HeroId::PUDGE).east(700).passive(),
    ])
    .build();
    s.hero(gyro).root_self(25.s());
    s.activate_bkb(foe2);

    s.hero(gyro).cast(Ab::FLAK_CANNON).until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(gyro).ability_cooldown_remaining(Ab::FLAK_CANNON),
        18.s(),
        "L25R -6s Flak CD (24s -> 18s)"
    );
    // Undispellable (survives enemy Cyclone dispel).
    s.hero(foe1).use_item_on(ItemId::CYCLONE, gyro).until_cast();
    s.wait_effect_end(gyro, Ef::CYCLONE);
    s.expect_effect(gyro, Ef::FLAK_CANNON);

    // L4 (7) + L20R (+3) = 10 total Flak attacks hit debuff-immune foe2 at 700u.
    s.hero(gyro)
        .item("item_hyperstone")
        .item("item_hyperstone")
        .item("item_hyperstone");
    for _ in 0..10 {
        s.expect_effect(gyro, Ef::FLAK_CANNON);
        s.hero(foe1).set_pools(100, 100);
        s.hero(foe2).set_pools(100, 100);
        s.hero(gyro).attack(foe1).until_hit();
        s.hero(gyro).stop();
    }
    s.advance(0.8.s());
    s.expect_no_effect(gyro, Ef::FLAK_CANNON);
    assert!(s.events_for(gyro).damaged(foe2).count() >= 10);
}

#[test]
fn flak_cannon_secondary_attacks_do_not_lifesteal() {
    let run_lifesteal = |with_flak: bool| {
        let (mut s, [g, f1, f2]) = TestServer::arena([
            Seat::rad(HeroId::GYROCOPTER)
                .level(12)
                .learn(Ab::FLAK_CANNON, 4)
                .item(ItemId::MORBID_MASK)
                .pools(30, 100),
            Seat::dire(HeroId::PUDGE).east(300).passive(),
            Seat::dire(HeroId::PUDGE).east(700).passive(),
        ])
        .build();
        if with_flak {
            s.hero(g).cast(Ab::FLAK_CANNON).until_cast();
        }
        let f2_hp0 = s.view(f2).hp;
        let healed = s
            .measure(g, |s| {
                s.hero(g).attack(f1).until_hit();
                s.hero(g).stop();
                s.advance(0.8.s());
            })
            .heals()
            .on(g)
            .total();
        if with_flak {
            assert!(s.view(f2).hp < f2_hp0);
        }
        healed
    };
    assert_eq!(run_lifesteal(true), run_lifesteal(false));
}

#[test]
fn call_down_cast_range_three_line_strikes_slow_dispel_and_cooldown_talent() {
    // 1. Out-of-range Call Down does not fire while rooted; 300u casts in place.
    let (mut sr, [gyro_r, _]) = gyro_duel(6, &[(Ab::CALL_DOWN, 1)], HeroId::PUDGE, 1600);
    sr.hero(gyro_r).root_self(10.s());
    let mana0 = sr.view(gyro_r).mana;
    sr.hero(gyro_r).cast_on(Ab::CALL_DOWN, arena_east(4000));
    sr.advance(0.6.s());
    assert!(sr.view(gyro_r).mana == mana0 && sr.view(gyro_r).ability_ready(Ab::CALL_DOWN));
    sr.hero(gyro_r)
        .cast_on(Ab::CALL_DOWN, arena_east(300))
        .until_cast();
    sr.expect_cooldown(gyro_r, Ab::CALL_DOWN);

    // 2. Three sequential line strikes (+400 at 2s, +900 at 3s, +1400 at 4s), 365 dmg each, dispellable slow, L15L -10s CD.
    let (mut s, [gyro, foe1, foe2, foe3]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(18)
            .learn(Ab::CALL_DOWN, 3)
            .talent(Talent::CallDownCooldown),
        Seat::dire(HeroId::PUDGE).east(400),
        Seat::dire(HeroId::PUDGE).east(900),
        Seat::dire(HeroId::PUDGE).east(1400),
    ])
    .passive()
    .build();

    let mark = s.checkpoint();
    s.hero(gyro)
        .cast_on(Ab::CALL_DOWN, arena_east(400))
        .until_cast();
    // On the 30 Hz tick grid the duration is exact.
    assert_eq!(
        s.view(gyro).ability_cooldown_remaining(Ab::CALL_DOWN),
        45.s(),
        "L15L -10s Call Down L3 CD must be 45s"
    );

    s.advance(2.1.s());
    assert_eq!(s.ability_damage_since(gyro, mark, Ab::CALL_DOWN, foe1), 365);
    s.expect_effect(foe1, Ef::CALL_DOWN_SLOW);
    s.expect_no_damage(gyro, mark, foe2);

    s.hero(foe1)
        .item(ItemId::MANTA)
        .use_item(ItemId::MANTA)
        .until_cast();
    s.expect_no_effect(foe1, Ef::CALL_DOWN_SLOW);

    s.advance(1.s());
    assert_eq!(s.ability_damage_since(gyro, mark, Ab::CALL_DOWN, foe2), 365);
    s.expect_no_damage(gyro, mark, foe3);

    s.advance(1.s());
    assert_eq!(s.ability_damage_since(gyro, mark, Ab::CALL_DOWN, foe3), 365);
}

#[test]
fn side_gunner_scepter_targets_furthest_while_stunned_and_is_breakable() {
    let (mut s, [gyro, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(12)
            .learn(Ab::ROCKET_BARRAGE, 4)
            .scepter(),
        Seat::dire(HeroId::SHADOW_DEMON).east(250).passive(),
        Seat::dire(HeroId::PUDGE).east(650).passive(),
    ])
    .build();
    s.hero(gyro).root_self(25.s()).stun_self(3.s());

    let (near_hp0, far_hp0) = (s.view(near_foe).hp, s.view(far_foe).hp);
    s.advance(1.4.s());
    assert!(s.view(far_foe).hp < far_hp0 && s.view(near_foe).hp == near_hp0);

    // Break suspends Side Gunner.
    s.hero(gyro).break_passives(5.s());
    s.expect_status(gyro, StatusFlags::BROKEN);
    s.advance(0.5.s());
    let far_hp_broken = s.view(far_foe).hp;
    s.advance(2.s());
    assert!(s.view(far_foe).hp >= far_hp_broken);
}

#[test]
fn afterburner_talent_doubles_rocket_barrage_speed_per_hit() {
    for talented in [false, true] {
        let (mut s, [gyro, _]) = gyro_duel(25, &[(Ab::ROCKET_BARRAGE, 4)], HeroId::PUDGE, 250);
        if talented {
            s.hero(gyro).talent(Talent::AfterburnerSpeed);
        }
        let base = s.view(gyro).move_speed;
        s.hero(gyro).cast(Ab::ROCKET_BARRAGE).until_cast();
        s.wait_until(1.s(), "first Rocket Barrage hit boosts MS", |s| {
            s.view(gyro).move_speed > base
        });
        assert_eq!(
            s.view(gyro).move_speed,
            base + Fixed::from_int(if talented { 2 } else { 1 })
        );
    }
}

#[test]
fn melee_hero_with_drafted_flak_cannon_and_split_shot_fires_secondary_targets() {
    for ability in [Ab::FLAK_CANNON, Ab::SPLIT_SHOT] {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId(0),
                [ability, Ab::STORM_BOLT, Ab::WARCRY],
                Ab::GODS_STRENGTH,
            ),
            DraftedKit::from_picks(
                SlotId(1),
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
            DraftedKit::from_picks(
                SlotId(2),
                [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
                Ab::DISMEMBER,
            ),
        ];
        let (mut s, [sven, foe1, extra]) = ScenarioBuilder::new()
            .arena_defaults()
            .ability_draft(kits)
            .seats([
                SeatSpec::radiant(HeroId::SVEN)
                    .at(ARENA_WEST)
                    .level(10)
                    .learn(ability, 4),
                SeatSpec::dire(HeroId::LION).at(arena_east(140)).passive(),
                SeatSpec::dire(HeroId::PUDGE).at(arena_east(300)).passive(),
            ])
            .build();
        s.hero(sven).cast(ability).until_cast();
        let extra_hp0 = s.view(extra).hp;
        s.hero(sven).attack(foe1).until_hit();
        s.hero(sven).stop();
        s.advance(0.6.s());
        assert!(s.view(extra).hp < extra_hp0);
    }
}

#[test]
fn gyrocopter_homing_missile_crosshair_visible_only_to_own_team_live_and_replay() {
    let (mut s, [gyro, axe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER).learn(Ab::HOMING_MISSILE, 1),
        Seat::dire(HeroId::AXE).east(350),
    ])
    .with_replay_parity()
    .build();
    s.hero(gyro).cast_on(Ab::HOMING_MISSILE, axe).until_cast();
    s.advance(800.ms());
    let crosshairs = |u: &UnitView| {
        u.effects
            .iter()
            .filter(|e| e.id == Ef::HOMING_MISSILE)
            .count()
    };
    assert_eq!(crosshairs(s.seen_hero(gyro, axe).as_view()), 1);
    assert_eq!(crosshairs(s.view(axe).as_view()), 0);
    let mark = s.checkpoint();
    for (team, expected) in [(Team::Radiant, 1), (Team::Dire, 0)] {
        let views = s.project_replay_views(team);
        let axe_u = views
            .get(&mark.time())
            .expect("replay snapshot")
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::AXE))
            .expect("Axe visible");
        assert_eq!(crosshairs(axe_u), expected, "{team:?} replay crosshair");
    }
}

#[test]
fn rocket_barrage_rng_does_not_perturb_separate_fight_dagon_hit_order() {
    let simultaneous_hits = |seed: u8, fire_rockets: bool| -> [usize; 2] {
        let other = arena_east(2300);
        let sven_pos = other + Vec2::from_ints(150, 0);
        let (mut sb, [gyro, lion, pugna, axe, sven]) = TestServer::arena([
            Seat::rad(HeroId::GYROCOPTER).learn(Ab::ROCKET_BARRAGE, 1),
            Seat::rad(HeroId::LION)
                .at(other)
                .item(ItemId::DAGON)
                .facing(sven_pos),
            Seat::rad(HeroId::PUGNA)
                .at(other + Vec2::from_ints(-100, 0))
                .item(ItemId::DAGON)
                .facing(sven_pos),
            Seat::dire(HeroId::AXE).east(180),
            Seat::dire(HeroId::SVEN).at(sven_pos),
        ])
        .master_key([seed; 32])
        .passive()
        .build();
        let m_rb = sb.checkpoint();
        let sync_time = sb.game_time() + 4.8.s();
        if fire_rockets {
            sb.hero(gyro).cast(Ab::ROCKET_BARRAGE).until_cast();
        }
        let rem = sync_time.saturating_sub(sb.game_time());
        if !rem.is_zero() {
            sb.advance(rem);
        }
        if fire_rockets {
            sb.expect_damaged_by(gyro, m_rb, axe, Ab::ROCKET_BARRAGE);
        }
        let (l_slot, p_slot) = (
            sb.view(lion).item_slot(ItemId::DAGON),
            sb.view(pugna).item_slot(ItemId::DAGON),
        );
        let (sven_for_l, sven_for_p) = (sb.seen_hero(lion, sven).id, sb.seen_hero(pugna, sven).id);
        let (left_id, right_id) = (sb.view(lion).id, sb.seen_hero(lion, pugna).id);
        let hits: Vec<usize> = sb
            .measure(lion, |s| {
                s.step_seat_orders(&[
                    (
                        lion,
                        IssuedOrder::hero(Order::Use {
                            slot: l_slot,
                            target: Target::Unit(sven_for_l),
                        }),
                    ),
                    (
                        pugna,
                        IssuedOrder::hero(Order::Use {
                            slot: p_slot,
                            target: Target::Unit(sven_for_p),
                        }),
                    ),
                ]);
            })
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    inflictor: Some(Inflictor::Item(ItemId::DAGON)),
                    ..
                } if target == sven_for_l => [left_id, right_id].iter().position(|id| *id == src),
                _ => None,
            })
            .collect();
        assert!(sb.view(sven).hp > 0);
        hits.try_into()
            .expect("both Dagon hits landed on same step")
    };
    for seed in 1..=8 {
        assert_eq!(
            simultaneous_hits(seed, false),
            simultaneous_hits(seed, true),
            "seed {seed}"
        );
    }
}

#[test]
fn gyrocopter_flak_cannon_scales_diffusal_mana_burn_on_secondary_attacks() {
    let (mut s, [gyro, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(18)
            .max_abilities()
            .item("item_diffusal_blade")
            .refresh(),
        Seat::dire(HeroId::AXE).east(175).refresh(),
        Seat::dire(HeroId::SVEN).offset(250, 100).refresh(),
    ])
    .build();
    s.hero(gyro).cast(Ab::FLAK_CANNON).until_cast();
    let (axe_m0, sven_m0) = (s.view(axe).mana, s.view(sven).mana);
    let mark = s.checkpoint();
    s.hero(gyro).attack(axe).until_hit();
    s.hero(gyro).stop();
    let loss0 = axe_m0 - s.view(axe).mana;
    s.wait_until(1.s(), "Flak secondary hits Sven", |s| {
        s.events_for(gyro).since(mark).damaged(sven).any()
    });
    assert_eq!((loss0, sven_m0 - s.view(sven).mana), (40, 20));
}

#[test]
fn gyrocopter_flak_cannon_secondary_attacks_cannot_crit_with_daedalus() {
    let (mut s, [gyro, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(18)
            .max_abilities()
            .item("item_greater_crit")
            .refresh(),
        Seat::dire(HeroId::AXE).east(175).level(30),
        Seat::dire(HeroId::SVEN).offset(250, 100).level(30),
    ])
    .wtf(true)
    .build();
    for foe in [axe, sven] {
        s.hero(foe)
            .items(&[ItemId::HEART; 3])
            .apply_modifier(
                foe,
                ModifierSpec {
                    max_hp: 40_000,
                    ..ModifierSpec::NOMINAL
                },
                20.s(),
            )
            .refresh();
    }
    let gyro_id = s.view(gyro).id;
    let log = s.measure(gyro, |s| {
        for _ in 0..3 {
            s.hero(axe).set_pools(100, 100);
            s.hero(sven).set_pools(100, 100);
            s.hero(gyro).cast(Ab::FLAK_CANNON);
            s.hero(gyro).attack(axe);
            s.advance(4.s());
        }
    });
    let p_crits = log.damaged(axe).by_source(gyro_id).critical().count();
    let s_hits = log
        .damaged(sven)
        .by_source(gyro_id)
        .by_ability(Ab::FLAK_CANNON)
        .count();
    let s_crits = log.damaged(sven).by_source(gyro_id).critical().count();
    assert!(p_crits > 0 && s_hits >= 8 && s_crits == 0);
}

#[test]
fn gyrocopter_flak_cannon_attributes_secondary_damage_to_the_ability() {
    let (mut s, [gyro, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).east(175),
        Seat::dire(HeroId::SVEN).offset(250, 100),
    ])
    .build();
    s.hero(gyro).cast(Ab::FLAK_CANNON);
    let gyro_id = s.view(gyro).id;
    let log = s.measure(gyro, |s| {
        let m = s.checkpoint();
        s.hero(gyro).attack(axe).until_hit_within(1.5.s());
        s.wait_until(1.s(), "Flak secondary hit Sven", |s| {
            s.events_for(gyro)
                .since(m)
                .damaged(sven)
                .kind(DamageKind::Physical)
                .any()
        });
    });
    log.damaged(sven)
        .by_source(gyro_id)
        .kind(DamageKind::Physical)
        .by_ability(Ab::FLAK_CANNON)
        .assert_any();
}

#[test]
fn gyrocopter_flak_cannon_split_attacks_proc_desolator_on_secondary_targets() {
    let (mut s, [gyro, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(13)
            .max_abilities()
            .item(ItemId::DESOLATOR),
        Seat::dire(HeroId::AXE).east(250).level(13).max_abilities(),
        Seat::dire(HeroId::SVEN).east(400).level(13).max_abilities(),
    ])
    .build();

    let sven_armor_before = s.view(sven).armor;
    s.hero(gyro).cast(Ab::FLAK_CANNON).until_cast();
    s.hero(gyro).attack(axe).until_damage_on(sven);
    assert_eq!(sven_armor_before - s.view(sven).armor, Fixed::from_int(3));
}

#[test]
fn gyrocopter_homing_missile_awards_gold_and_xp_when_destroyed_by_enemy_attacks() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::EventKind;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Inflictor;
    use dotaoss_proto::ModifierSpec;
    use dotaoss_proto::Target;
    use dotaoss_scenarios::helpers::arena_all;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;
    use dotaoss_testkit::arena_offset as offset;

    let (mut s, [gyro, axe, drow]) = arena_all([
        Seat::rad(HeroId::GYROCOPTER)
            .at(ARENA)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).at(east(580)),
        Seat::dire(HeroId::DROW_RANGER)
            .at(offset(190, 50))
            .level(18)
            .max_abilities()
            .refresh(),
    ]);
    s.hero(drow).apply_modifier(
        Target::None,
        ModifierSpec {
            attack_speed: 600,
            ..ModifierSpec::NOMINAL
        },
        6.s(),
    );
    s.hero(gyro)
        .cast_on(AbilityId::HOMING_MISSILE, axe)
        .until_cast_within(1.5.s());
    let missile = s.wait_spawn(drow, "Homing Missile", |u| {
        u.summoned_by == Some(Inflictor::Ability(AbilityId::HOMING_MISSILE))
    });
    let missile_id = missile.id();

    let xp0 = s.player(axe).xp + s.player(drow).xp;
    let mark = s.checkpoint();
    s.hero(drow).attack(missile_id);
    s.wait_until(3.s(), "Drow destroys Homing Missile", |s| {
        s.events_for(drow)
            .since(mark)
            .deaths()
            .of_unit(missile_id)
            .any()
    });
    let bounty = s
        .events_for(drow)
        .since(mark)
        .all()
        .find_map(|ev| match ev.kind {
            EventKind::Died { unit, bounty, .. } if unit == missile_id => Some(bounty),
            _ => None,
        });
    assert_eq!(
        (bounty, (s.player(axe).xp + s.player(drow).xp) - xp0),
        (Some(Some(50)), 20)
    );
}
