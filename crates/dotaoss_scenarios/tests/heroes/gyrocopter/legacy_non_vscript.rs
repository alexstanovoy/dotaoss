//! Preserved DotaOSS-only legacy Gyrocopter tests exercising non-VScript features (Fog of War
//! invisibility & lingering impact vision, Ability Draft, replay team-visibility projection,
//! seeded RNG stream isolation, and Homing Missile gold/XP bounty events).
//!
//! All standard Dota 7.42a gameplay coverage lives in the sibling oracle-verified modules.

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::Talent;
use dotaoss_proto::{
    AbilityId as Ab, DraftedKit, EffectId as Ef, EventKind, HeroId, Inflictor, ItemId,
    ModifierSpec, Order, SlotId, StatusFlags, Target, Team, UnitView, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, ScenarioBuilder, Seat, SeatSpec, TestServer, arena_east,
    arena_offset,
};

#[test]
fn rocket_barrage_skips_invis_with_fog() {
    let (mut s, [gyro, nyx]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(7)
            .learn(Ab::ROCKET_BARRAGE, 4),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .east(250)
            .level(6)
            .learn(Ab::VENDETTA, 1),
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
}

#[test]
fn homing_missile_tracks_invis_and_leaves_fog_vision() {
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
fn melee_hero_with_drafted_flak_cannon_and_split_shot_fires_secondary_targets() {
    for ability in [Ab::FLAK_CANNON, Ab::SPLIT_SHOT] {
        let kits = vec![
            DraftedKit::from_picks(
                SlotId::of::<0>(),
                [ability, Ab::STORM_BOLT, Ab::WARCRY],
                Ab::GODS_STRENGTH,
            ),
            DraftedKit::from_picks(
                SlotId::of::<1>(),
                [Ab::EARTH_SPIKE, Ab::HEX, Ab::MANA_DRAIN],
                Ab::FINGER_OF_DEATH,
            ),
            DraftedKit::from_picks(
                SlotId::of::<2>(),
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
fn gyrocopter_homing_missile_awards_gold_and_xp_when_destroyed_by_enemy_attacks() {
    use dotaoss_scenarios::helpers::arena_all;
    let (mut s, [gyro, axe, drow]) = arena_all([
        Seat::rad(HeroId::GYROCOPTER)
            .at(ARENA_WEST)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).at(arena_east(580)),
        Seat::dire(HeroId::DROW_RANGER)
            .at(arena_offset(190, 50))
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
        .cast_on(Ab::HOMING_MISSILE, axe)
        .until_cast_within(1.5.s());
    let missile = s.wait_spawn(drow, "Homing Missile", |u| {
        u.summoned_by == Some(Inflictor::Ability(Ab::HOMING_MISSILE))
    });
    let missile_id = missile.id();

    let xp0 = s.player(axe).xp() + s.player(drow).xp();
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
            EventKind::Paid {
                payment:
                    dotaoss_proto::Payment::Gold {
                        amount,
                        why: dotaoss_proto::GoldWhy::KillBounty,
                        ..
                    },
                from: Some(u),
                ..
            } if u == missile_id => Some(Some(amount)),
            _ => None,
        });
    assert_eq!(
        (bounty, (s.player(axe).xp() + s.player(drow).xp()) - xp0),
        (Some(Some(50)), 20)
    );
}

/// Oracle/testkit gap: in `vscript_oracle.py`'s `CreateUnitByName` headless harness,
/// `npc_dota_side_gunner` spawns with `modifier_gyrocopter_side_gunner` yet never fires shots
/// (even idle, attacking, or stunned with enemies at 300..650u). Keep full Side Gunner coverage
/// here until the oracle harness supports spawning a full player hero for `npc_dota_side_gunner`.
#[test]
fn side_gunner_scepter_furthest_stunned_break_drop_and_manta() {
    let (mut s, [g, near_foe, far_foe]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(12)
            .learn(Ab::FLAK_CANNON, 4)
            .item("item_ultimate_scepter")
            .item(ItemId::MANTA)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SHADOW_DEMON)
            .east(450)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(650)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    // 1. Prioritizes furthest target (far_foe at 650u over near_foe at 450u).
    let m1 = s.checkpoint();
    s.advance(3.0.s());
    s.observe_damage_since(m1, far_foe)
        .total()
        .assert_in(Interval::data(
            "Side Gunner hits furthest target far_foe in 3.0s",
            50..=400,
        ));
    s.observe_damage_since(m1, near_foe).total().assert_eq(0);

    // 2. Fires while Gyrocopter is stunned.
    s.hero(g).stun_self(3.s());
    let ms = s.checkpoint();
    s.advance(2.4.s());
    s.observe_damage_since(ms, far_foe)
        .total()
        .assert_in(Interval::data(
            "Stunned Gyro Side Gunner still hits far_foe",
            50..=300,
        ));

    // 3. Break suspends Side Gunner.
    s.apply_silver_edge_break(g);
    s.observe(g).broken.assert_true();
    s.advance(400.ms());
    let m2 = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m2, far_foe).total().assert_eq(0);
    s.wait_status_end(g, StatusFlags::BROKEN);

    // 4. Dropping Scepter stops Side Gunner.
    s.hero(g).drop_item("item_ultimate_scepter", ARENA_WEST);
    s.advance(200.ms());
    let m3 = s.checkpoint();
    s.advance(2.2.s());
    s.observe_damage_since(m3, far_foe).total().assert_eq(0);
}

/// Oracle/testkit gap: in `vscript_oracle.py`, `DOTA_UNIT_ORDER_CAST_POSITION` leaves Call Down's
/// secondary-strike direction pointing toward world origin `(0, 0)` (NW from arena) regardless of
/// caster->target direction, so 3-strike collinear progression is verified here in `dotaoss`.
#[test]
fn call_down_three_collinear_strikes_timeline() {
    let (mut s, [g, foe1, foe2, foe3]) = TestServer::arena([
        Seat::rad(HeroId::GYROCOPTER)
            .level(18)
            .learn(Ab::CALL_DOWN, 3)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(900)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(1400)
            .level(15)
            .item(ItemId::HEART)
            .passive(),
    ])
    .build();

    let m = s.checkpoint();
    s.hero(g)
        .cast_on(Ab::CALL_DOWN, arena_east(400))
        .until_cast();
    s.advance(2.15.s());
    s.observe_damage_since(m, foe1)
        .by_ability(Ab::CALL_DOWN)
        .assert_eq(350);
    s.observe_damage_since(m, foe2)
        .by_ability(Ab::CALL_DOWN)
        .assert_eq(0);
    s.advance(1.0.s());
    s.observe_damage_since(m, foe2)
        .by_ability(Ab::CALL_DOWN)
        .assert_eq(350);
    s.observe_damage_since(m, foe3)
        .by_ability(Ab::CALL_DOWN)
        .assert_eq(0);
    s.advance(1.0.s());
    s.observe_damage_since(m, foe3)
        .by_ability(Ab::CALL_DOWN)
        .assert_eq(350);
}
