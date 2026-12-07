//! Black-box causal E2E tests for Dota 7.42a behavioral parity (`v3_a`).
//! (TCP server-lifecycle test `match_over_stays_terminal_when_another_spectator_disconnects_during_linger`
//! lives in `crates/bota_server/tests/match_lifecycle/departed_watchers.rs`.)

use std::collections::BTreeSet;
use std::io::Cursor;

use bota_client_core::IssuedOrder;
use bota_client_core::order_legality::{OrderContext, Verdict};
use bota_core::{
    Catalogue, DOTA_ID, NeutralAbility, NeutralKind, item_by_key, map_of, rules, rules_for,
};
use bota_proto::{
    AbilityId as Ab, ControlKind, DamageKind, EffectId as Ef, EntityId, EventKind, Fixed, HeroId,
    Inflictor, ItemId, ModifierSpec, Order, RejectReason, RulePreset, ServerMsg, SlotId,
    StatusFlags, Target, Team, UnitKind, UnitView, UpgradeKind, Vec2,
};
use bota_replay::{
    meta::{self, MetaRecord, stat},
    project::TeamProjector,
    reader::meta_of_replay,
};
use bota_testkit::{
    ScenarioBuilder, SeatHandle, SeatSpec, TestServer, UnitHandle, arena_east,
    assert_duration_approx, master_key_for_neutral, ms, secs,
};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

fn dominate_camp_neutral(
    s: &mut TestServer,
    seat: SeatHandle,
    kind: NeutralKind,
    at: Option<Vec2>,
) -> UnitHandle {
    let (creep, pos) = s.spawn_camp_neutral(seat, kind);
    s.hero(seat).at(pos + Vec2::from_ints(150, 0)).stop();
    let helm = ItemId::HELM_OF_THE_DOMINATOR;
    if s.view(seat).try_item(helm).is_none() {
        s.hero(seat).item(helm);
    }
    s.hero(seat).use_item_on(helm, creep).until_cast();
    s.wait_until(secs(1.5), "neutral dominated by seat", |s| {
        s.try_unit_view(creep)
            .is_some_and(|u| u.team == seat.team() && u.owner == Some(SlotId(seat.index() as u8)))
    });
    if let Some(dest) = at {
        s.unit(creep).at(dest).stop();
    } else {
        s.unit(creep).stop();
    }
    creep
}

fn check_client_legality(s: &TestServer, seat: SeatHandle, order: Order) -> Verdict {
    let view = s.view_of(seat).as_view();
    OrderContext::new(
        view,
        &view.players[seat.index()],
        map_of(DOTA_ID),
        rules_for(DOTA_ID, RulePreset::Default),
        Catalogue::FULL,
        true,
    )
    .check(None, order, false)
}

// ===========================================================================
// S01 (12 witnesses)
// ===========================================================================

#[test]
fn s01_wrath_of_nature_hits_past_16_and_breaks_ties_by_seed() {
    // 1. Hits every visible target past 16th bounce.
    let (mut s, [np, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::FURION)
                .at(ARENA)
                .learn(Ab::WRATH_OF_NATURE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(550)),
        ])
        .build();
    for dy in [-320, -160, 0, 160, 320] {
        s.create_creeps(np, true, ARENA + Vec2::from_ints(550, dy));
    }
    let creeps: Vec<EntityId> = s
        .view_of(np)
        .units()
        .filter(|u| {
            u.team == Team::Dire
                && matches!(
                    u.kind,
                    UnitKind::CreepMelee | UnitKind::CreepFlagbearer | UnitKind::CreepRanged
                )
        })
        .map(|u| u.id)
        .collect();
    assert!(creeps.len() >= 18, "fixture spawns >= 18 creeps");
    let axe_id = s.seen_hero(np, axe).id;
    let eligible: BTreeSet<EntityId> = creeps.into_iter().chain([axe_id]).collect();
    let m = s.checkpoint();
    s.hero(np).cast_on(Ab::WRATH_OF_NATURE, ARENA).until_cast();
    s.advance(secs(5.0));
    let hit: BTreeSet<EntityId> = s
        .events_for(np)
        .since(m)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                inflictor: Some(Inflictor::Ability(Ab::WRATH_OF_NATURE)),
                ..
            } => Some(target),
            _ => None,
        })
        .collect();
    assert_eq!(
        hit, eligible,
        "Wrath of Nature must hit every visible enemy past 16th bounce"
    );

    // 2. Equal-distance ties break using match seed (not spawn order).
    let first_target = |seed: u8| -> (usize, usize) {
        let (mut st, [np_t, a_t, s_t]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .master_key([seed; 32])
            .seats([
                SeatSpec::radiant(HeroId::FURION)
                    .at(ARENA)
                    .learn(Ab::WRATH_OF_NATURE, 1),
                SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(15528, 15304)),
                SeatSpec::dire(HeroId::SVEN).at(Vec2::from_ints(15578, 15160)),
            ])
            .build();
        let p1 = st.seen_hero(np_t, a_t).pos;
        let p2 = st.seen_hero(np_t, s_t).pos;
        let adj = Vec2 {
            x: Fixed {
                raw: (p1.x.raw ^ p2.x.raw) & 1,
            },
            y: Fixed {
                raw: (p1.y.raw ^ p2.y.raw) & 1,
            },
        };
        if adj != Vec2::ZERO {
            st.hero(s_t).at(p2 + adj).stop();
        }
        let e1 = st.seen_hero(np_t, a_t);
        let e2 = st.seen_hero(np_t, s_t);
        let aim = e1.pos + (e2.pos - e1.pos) * Fixed::from_ratio(1, 2);
        assert_eq!(e1.pos.distance_squared(aim), e2.pos.distance_squared(aim));
        let cands = [e1.id, e2.id];
        let mk = st.checkpoint();
        st.hero(np_t).cast_on(Ab::WRATH_OF_NATURE, aim).until_cast();
        st.advance(secs(1.2));
        let hits: Vec<EntityId> = st
            .events_for(np_t)
            .since(mk)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(Ab::WRATH_OF_NATURE)),
                    ..
                } => Some(target),
                _ => None,
            })
            .collect();
        let first = hits.first().expect("Wrath hit an enemy");
        let idx = cands
            .iter()
            .position(|id| id == first)
            .expect("hit candidate");
        (idx, hits.len())
    };
    let mut wins = [0usize; 2];
    for seed in 1..=8 {
        let (first, hits) = first_target(seed);
        assert_eq!(hits, 2);
        wins[first] += 1;
    }
    assert!(
        wins.into_iter().all(|c| c > 0),
        "equal-distance Wrath ties must vary by seed, got {wins:?}"
    );
}

#[test]
fn s01_spirit_vessel_excludes_own_urn_and_homing_missile_crosshair_replay_and_meat_hook_replay() {
    // 1. Spirit Vessel excludes same holder's Urn in either slot order.
    let urn = ItemId::URN_OF_SHADOWS;
    let vessel = ItemId::SPIRIT_VESSEL;
    for items in [[urn, vessel], [vessel, urn]] {
        let (mut s, [lion, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LION).at(ARENA),
                SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
            ])
            .build();
        for item in items {
            s.hero(lion).item(item);
            assert_eq!(s.view(lion).item_charges(item), 0);
        }
        s.hero(lion).destroy(axe);
        assert_eq!(
            (
                s.view(lion).item_charges(urn),
                s.view(lion).item_charges(vessel)
            ),
            (0, 2),
            "only Vessel charges in either slot order"
        );
    }

    // 2. Homing Missile crosshair visible only to Gyrocopter's team (live + TeamProjector replay).
    let (mut sg, [gyro, axeg]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::GYROCOPTER)
                .at(ARENA)
                .learn(Ab::HOMING_MISSILE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(350)),
        ])
        .build();
    sg.hero(gyro).cast_on(Ab::HOMING_MISSILE, axeg).until_cast();
    sg.advance(ms(800));
    let crosshairs = |u: &UnitView| {
        u.effects
            .iter()
            .filter(|e| e.id == Ef::HOMING_MISSILE)
            .count()
    };
    assert_eq!(crosshairs(sg.seen_hero(gyro, axeg).as_view()), 1);
    assert_eq!(crosshairs(sg.view(axeg).as_view()), 0);
    let mark = sg.checkpoint();
    let rad_views = sg.project_replay_views(Team::Radiant);
    let dire_views = sg.project_replay_views(Team::Dire);
    for (team, views, expected) in [(Team::Radiant, &rad_views, 1), (Team::Dire, &dire_views, 0)] {
        let view = views
            .get(&mark.time())
            .expect("replay snapshot at crosshair time");
        let axe_u = view
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::AXE))
            .expect("Axe visible on crosshair tick");
        assert_eq!(crosshairs(axe_u), expected, "{team:?} replay crosshair");
    }

    // 3. Team replay matches live Meat Hook followthrough stun (own team sees STUNNED, Dire does not).
    let (mut sp, [pudge, axep]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::PUDGE)
                .at(ARENA)
                .learn(Ab::MEAT_HOOK, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA + Vec2::from_ints(0, 650)),
        ])
        .build();
    sp.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, arena_east(450))
        .until_cast();
    sp.wait_until(secs(2.0), "Pudge followthrough stunned", |s| {
        s.view(pudge).has_status(StatusFlags::STUNNED)
    });
    let hook_stun = |v: bota_testkit::TeamView<'_>| {
        let u = v
            .as_view()
            .units
            .iter()
            .find(|u| u.hero == Some(HeroId::PUDGE))
            .expect("Pudge visible");
        (
            u.statuses.bits & StatusFlags::STUNNED != 0,
            u.effects.iter().any(|e| e.id == Ef::HOOK_FOLLOWTHROUGH),
        )
    };
    assert_eq!(hook_stun(sp.view_of(pudge)), (true, false));
    assert_eq!(hook_stun(sp.view_of(axep)), (false, false));
    sp.assert_replay_view_matches_at_current(Team::Radiant, hook_stun);
    sp.assert_replay_view_matches_at_current(Team::Dire, hook_stun);
}

#[test]
fn s01_cold_blooded_range_radigull_egg_starforge_burn_and_rocket_barrage_rng_isolation() {
    // 1. Medusa Cold Blooded ignores unit-target Wrath from > 2000u.
    let counter_cd = |dist: i32| {
        let (mut s, [np, medusa]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::FURION)
                    .at(arena_east(dist))
                    .learn(Ab::WRATH_OF_NATURE, 1),
                SeatSpec::dire(HeroId::MEDUSA)
                    .at(ARENA)
                    .learn(Ab::MYSTIC_SNAKE, 1)
                    .shard(),
            ])
            .build();
        assert_eq!(
            s.view(medusa).ability_cooldown_remaining(Ab::COLD_BLOODED),
            ms(0)
        );
        let m = s.checkpoint();
        s.hero(np).cast_on(Ab::WRATH_OF_NATURE, medusa).until_cast();
        s.wait_until(secs(2.2), "Wrath hits Medusa", |s| {
            s.events_for(np)
                .since(m)
                .damaged(medusa)
                .by(Inflictor::Ability(Ab::WRATH_OF_NATURE))
                .any()
        });
        s.view(medusa).ability_cooldown_remaining(Ab::COLD_BLOODED)
    };
    assert!(
        counter_cd(550) > ms(0),
        "within 2000u triggers Cold Blooded"
    );
    assert_eq!(
        counter_cd(2800),
        ms(0),
        "beyond 2000u leaves Cold Blooded ready"
    );

    // 2. Radigull Egg survives first illusion attack with 3/4 pips.
    let (mut sr, [axe, tb]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA),
            SeatSpec::dire(HeroId::TERRORBLADE)
                .at(arena_east(600))
                .learn(Ab::CONJURE_IMAGE, 1),
        ])
        .build();
    let radigull = dominate_camp_neutral(&mut sr, axe, NeutralKind::Radigull, Some(ARENA));
    let rpos = sr.unit_view(radigull).pos;
    sr.hero(tb).at(rpos + Vec2::from_ints(330, 0)).stop();
    sr.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    sr.wait_until(secs(1.5), "TB illusion spawns", |s| {
        s.view_of(tb)
            .units()
            .any(|u| u.team == Team::Dire && u.has_effect(Ef::ILLUSION))
    });
    let ill = sr.controlled_unit(tb, |u| {
        u.team == Team::Dire && u.effects.iter().any(|e| e.id == Ef::ILLUSION)
    });
    sr.unit(radigull)
        .cast_on(
            NeutralAbility::Eggstremism.id(),
            rpos + Vec2::from_ints(250, 0),
        )
        .until_cast();
    sr.wait_until(secs(1.6), "2 Radigull eggs spawn", |s| {
        s.view_of(tb)
            .units()
            .filter(|u| {
                u.team == Team::Radiant
                    && u.kind == UnitKind::WardCombat
                    && u.pos.within(rpos, Fixed::from_int(300))
            })
            .count()
            == 2
    });
    let egg_id = sr
        .view_of(tb)
        .units()
        .filter(|u| {
            u.team == Team::Radiant
                && u.kind == UnitKind::WardCombat
                && u.pos.within(rpos, Fixed::from_int(300))
        })
        .min_by_key(|u| u.pos.distance_squared(sr.unit_view(ill).pos))
        .expect("egg")
        .id;
    let egg_pos = sr.view_of(tb).unit(egg_id).expect("egg").pos;
    sr.unit(ill).at(egg_pos + Vec2::from_ints(60, 0)).stop();
    let m_atk = sr.checkpoint();
    sr.unit(ill).attack(egg_id);
    sr.wait_until(secs(1.8), "illusion hits egg", |s| {
        s.events_for(tb).since(m_atk).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged { source: Some(src), target, .. }
                    | EventKind::Died { killer: Some(src), unit: target, .. }
                if src == ill.id() && target == egg_id
            )
        })
    });
    assert_eq!(
        sr.view_of(tb).unit(egg_id).and_then(|u| u.hit_health),
        Some(Fixed::from_int(3)),
        "one illusion attack leaves 3/4 pip on Radigull egg"
    );

    // 3. Starforge Celestial Flare starts when Lion's Hex expires during Lion's own Earth Spike stun.
    let (mut ss, [lion, axes]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LION)
                .at(ARENA)
                .learn(Ab::EARTH_SPIKE, 1)
                .item("item_starforge")
                .item("item_sheepstick"),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
        ])
        .build();
    ss.hero(lion).control(lion, ControlKind::Disarm, secs(15.0));
    ss.hero(axes).control(axes, ControlKind::Disarm, secs(15.0));
    ss.hero(lion)
        .use_item_on("item_sheepstick", axes)
        .until_cast();
    ss.wait_for_status(axes, StatusFlags::HEXED, secs(1.0));
    assert!(ss.view(axes).has_status(StatusFlags::HEXED));
    ss.advance(secs(2.0));
    ss.hero(lion).cast_on(Ab::EARTH_SPIKE, axes).until_cast();
    ss.wait_until(secs(1.5), "Hex expires while Earth Spike stuns", |s| {
        !s.view(axes).has_status(StatusFlags::HEXED)
    });
    assert!(ss.view(axes).has_status(StatusFlags::STUNNED));
    assert_eq!(
        ss.view(axes)
            .effects
            .iter()
            .filter(|e| e.id == Ef::STARFORGE_FROSTFIRE_BURN)
            .count(),
        1,
        "Starforge triggers Celestial Flare when Hex ends during Earth Spike stun"
    );

    // 4. Rocket Barrage RNG draws do not alter simultaneous Dagon hit order in a separate fight.
    let simultaneous_hits = |seed: u8, fire_rockets: bool| -> [usize; 2] {
        let other = arena_east(2300);
        let (mut sb, [gyro, lion, pugna, axe, sven]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .master_key([seed; 32])
            .seats([
                SeatSpec::radiant(HeroId::GYROCOPTER)
                    .at(ARENA)
                    .learn(Ab::ROCKET_BARRAGE, 1),
                SeatSpec::radiant(HeroId::LION).at(other).item("item_dagon"),
                SeatSpec::radiant(HeroId::PUGNA)
                    .at(other + Vec2::from_ints(-100, 0))
                    .item("item_dagon"),
                SeatSpec::dire(HeroId::AXE).at(arena_east(180)),
                SeatSpec::dire(HeroId::SVEN).at(other + Vec2::from_ints(150, 0)),
            ])
            .build();
        for seat in [gyro, lion, pugna, axe, sven] {
            sb.hero(seat).control(seat, ControlKind::Disarm, secs(15.0));
        }
        // Face Lion & Pugna toward Sven via a brief move step so simultaneous Dagons fire on same frame.
        sb.hero(lion).move_to(other + Vec2::from_ints(10, 0));
        sb.hero(pugna).move_to(other + Vec2::from_ints(-90, 0));
        sb.advance(ms(400));
        sb.hero(lion).at(other).stop();
        sb.hero(pugna).at(other + Vec2::from_ints(-100, 0)).stop();
        let m_rb = sb.checkpoint();
        let sync_time = sb.game_time() + secs(4.8);
        if fire_rockets {
            sb.hero(gyro).cast(Ab::ROCKET_BARRAGE).until_cast();
        }
        let rem = sync_time.saturating_sub(sb.game_time());
        if !rem.is_zero() {
            sb.advance(rem);
        }
        if fire_rockets {
            assert!(
                sb.events_for(gyro)
                    .since(m_rb)
                    .damaged(axe)
                    .by(Inflictor::Ability(Ab::ROCKET_BARRAGE))
                    .any()
            );
        }
        let dagon = ItemId::DAGON;
        let l_slot = sb.view(lion).item_slot(dagon);
        let p_slot = sb.view(pugna).item_slot(dagon);
        let sven_for_l = sb.seen_hero(lion, sven).id;
        let sven_for_p = sb.seen_hero(pugna, sven).id;
        let left_id = sb.view(lion).id;
        let right_id = sb.seen_hero(lion, pugna).id;
        let m_d = sb.checkpoint();
        sb.step_seat_orders(&[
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
        assert!(sb.view(sven).hp > 0);
        let hits: Vec<usize> = sb
            .events_for(lion)
            .since(m_d)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    inflictor: Some(Inflictor::Item(it)),
                    ..
                } if target == sven_for_l && it == dagon => {
                    [left_id, right_id].iter().position(|id| *id == src)
                }
                _ => None,
            })
            .collect();
        hits.try_into()
            .expect("both Dagon hits landed on same step")
    };
    for seed in 1..=8 {
        assert_eq!(
            simultaneous_hits(seed, false),
            simultaneous_hits(seed, true),
            "seed {seed}: Rocket Barrage RNG must not perturb separate fight hit order"
        );
    }
}

#[test]
fn s01_onslaught_ally_knockback_fixed_radius_and_marci_balmhook_rebound() {
    // 1. Onslaught knocks back allied hero in its path.
    let (mut s, [pb, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .seats([
            SeatSpec::radiant(HeroId::PRIMAL_BEAST)
                .at(ARENA)
                .learn(Ab::ONSLAUGHT, 1),
            SeatSpec::radiant(HeroId::AXE).at(arena_east(250)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(550)),
        ])
        .build();
    let m = s.checkpoint();
    s.hero(pb)
        .cast_on(Ab::ONSLAUGHT, arena_east(1000))
        .until_cast();
    let ally_forced = std::cell::Cell::new(false);
    s.wait_until(secs(4.5), "Onslaught damages Sven after passing Axe", |s| {
        if s.view(axe).is_forced_moving() {
            ally_forced.set(true);
        }
        s.events_for(pb)
            .since(m)
            .damaged(sven)
            .by(Inflictor::Ability(Ab::ONSLAUGHT))
            .any()
    });
    assert!(
        ally_forced.get(),
        "Onslaught must knock back allied Axe in its path"
    );

    // 2. Onslaught collision radius ignores Chasm Stone AoE bonus.
    let hits_bystander = |with_chasm: bool| {
        let (mut sc, [pbc, axec, svenc]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::PRIMAL_BEAST)
                    .at(ARENA)
                    .learn(Ab::ONSLAUGHT, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(530)),
                SeatSpec::dire(HeroId::SVEN).at(ARENA + Vec2::from_ints(420, 244)),
            ])
            .build();
        if with_chasm {
            sc.hero(pbc).item("item_chasm_stone");
        }
        let mc = sc.checkpoint();
        sc.hero(pbc)
            .cast_on(Ab::ONSLAUGHT, arena_east(1000))
            .until_cast();
        sc.advance(secs(4.2));
        assert!(
            sc.events_for(pbc)
                .since(mc)
                .damaged(axec)
                .by(Inflictor::Ability(Ab::ONSLAUGHT))
                .any()
        );
        sc.events_for(pbc)
            .since(mc)
            .damaged(svenc)
            .by(Inflictor::Ability(Ab::ONSLAUGHT))
            .any()
    };
    assert!(!hits_bystander(false));
    assert!(
        !hits_bystander(true),
        "Chasm Stone must not widen Onslaught hit radius"
    );

    // 3. Balmhook procs on Marci's vector Rebound anchor (positive control: Bodyguard).
    let balmhook = item_by_key("item_balmhook").expect("item_balmhook");
    let key = master_key_for_neutral(0, HeroId::MARCI, 7, 3, balmhook, None, false);
    let (mut sm, [marci, ally, _foe]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::MARCI)
                .at(ARENA)
                .learn(Ab::MARCI_REBOUND, 1)
                .learn(Ab::MARCI_BODYGUARD, 1),
            SeatSpec::radiant(HeroId::AXE).at(arena_east(200)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(1200)),
        ])
        .build();
    sm.hero(marci).craft_neutral_item(3, balmhook, None, false);
    assert_eq!(sm.view(marci).neutral.expect("neutral").artifact, balmhook);
    let ally_id = sm.seen_hero(marci, ally).id;
    let end = sm.view(ally).pos + Vec2::from_ints(300, 0);
    sm.hero(marci)
        .cast_on(Ab::MARCI_REBOUND, Target::VectorUnit { unit: ally_id, end })
        .until_effect(ally, Ef::MARCI_REBOUND_SPEED);
    let rebound_balm = sm.view(ally).has_effect(Ef::BALMHOOK_PROTECTION);
    sm.wait_until(secs(2.0), "Marci lands", |s| {
        !s.view(marci).is_forced_moving()
    });
    sm.hero(marci).at(ARENA).stop();
    sm.hero(marci)
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_effect(ally, Ef::MARCI_BODYGUARD_BARRIER);
    assert!(
        sm.view(ally).has_effect(Ef::BALMHOOK_PROTECTION),
        "Bodyguard procs Balmhook"
    );
    assert!(
        rebound_balm,
        "vector Rebound procs Balmhook on allied anchor"
    );
}

// ===========================================================================
// S02 (9 witnesses)
// ===========================================================================

#[test]
fn s02_shift_queue_resume_stun_queue_and_client_legality_parity() {
    // 1. Refused shift-queued order preserves previous Move on ClientSession::resume.
    let (mut s, [sf, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_FIEND),
            SeatSpec::dire(HeroId::AXE),
        ])
        .build();
    let walk = Order::Move {
        target: Target::Pos(ARENA),
    };
    s.step_issued(sf, &[IssuedOrder::hero(walk)]);
    let raze = Order::Cast {
        slot: bota_proto::AbilitySlot(0),
        target: Target::None,
    };
    let queued = s.issue(sf, IssuedOrder::hero(raze).queued());
    let rejected = s.step_orders_raw(&[&[queued], &[]]);
    assert_eq!(rejected[0], vec![RejectReason::NotLearned]);
    assert!(s.view(sf).queue.is_empty());
    let resumed: Vec<Order> = s.resume_seat(sf).into_iter().map(|o| o.order).collect();
    assert_eq!(
        resumed,
        vec![walk],
        "refused shift order preserves active Move on resume"
    );

    // 2. Stun interrupting Epicenter cast point preserves queued Burrowstrike.
    let (mut sk, [sand_king, _axe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SAND_KING)
                .at(ARENA)
                .level(6)
                .learn(Ab::EPICENTER, 1)
                .learn(Ab::BURROWSTRIKE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(600)),
        ])
        .build();
    let epi_slot = sk.view(sand_king).ability_slot(Ab::EPICENTER);
    let bur_slot = sk.view(sand_king).ability_slot(Ab::BURROWSTRIKE);
    sk.step_issued(
        sand_king,
        &[IssuedOrder::hero(Order::Cast {
            slot: epi_slot,
            target: Target::None,
        })],
    );
    assert!(sk.view(sand_king).has_status(StatusFlags::CASTING));
    sk.step_issued(
        sand_king,
        &[IssuedOrder::hero(Order::Cast {
            slot: bur_slot,
            target: Target::Pos(sk.view(sand_king).pos + Vec2::from_ints(300, 0)),
        })
        .queued()],
    );
    assert_eq!(sk.view(sand_king).queue.len(), 1);
    sk.hero(sand_king).stun(sand_king, secs(1.0));
    sk.advance(ms(150));
    assert!(sk.view(sand_king).has_status(StatusFlags::STUNNED));
    assert!(!sk.view(sand_king).has_status(StatusFlags::CASTING));
    assert_eq!(
        sk.view(sand_king).queue.len(),
        1,
        "Burrowstrike stays queued during stun"
    );
    sk.wait_until(
        secs(4.5),
        "queued Burrowstrike casts after stun ends",
        |s| {
            s.view(sand_king)
                .ability_cooldown_remaining(Ab::BURROWSTRIKE)
                > ms(0)
        },
    );

    // 3. Client legality cannot certify attacking a teammate's dropped item (hidden ownership).
    let (mut sl, [axe_l, am, _sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA).item("item_diadem"),
            SeatSpec::radiant(HeroId::ANTIMAGE).at(arena_east(160)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(500)),
        ])
        .build();
    let diadem = item_by_key("item_diadem").expect("diadem");
    sl.hero(axe_l).drop_item(diadem, ARENA);
    sl.wait_until(secs(1.0), "teammate sees dropped Diadem", |s| {
        s.view_of(am).loot.iter().any(|l| l.item == diadem)
    });
    let loot_id = sl
        .view_of(am)
        .loot
        .iter()
        .find(|l| l.item == diadem)
        .expect("loot")
        .id;
    let atk_loot = Order::Attack {
        target: Target::Unit(loot_id),
    };
    let verdict = check_client_legality(&sl, am, atk_loot);
    let out_atk = sl.issue(am, IssuedOrder::hero(atk_loot));
    let rej_atk = sl.step_orders_raw(&[&[], &[out_atk], &[]]);
    assert_eq!(rej_atk[1], vec![RejectReason::WrongTargetKind]);
    assert!(
        !verdict.is_legal(),
        "client legality must not certify attacking teammate loot: {verdict:?}"
    );

    // 4. Client legality refuses Patrol while taunted by Berserker's Call.
    let (mut st, [dk, axe_t]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::DRAGON_KNIGHT).at(ARENA),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(160))
                .learn(Ab::BERSERKERS_CALL, 1),
        ])
        .build();
    st.hero(axe_t).cast(Ab::BERSERKERS_CALL).until_cast();
    st.wait_for_status(dk, StatusFlags::TAUNTED, secs(1.5));
    let patrol = Order::Patrol {
        to: st.view(dk).pos + Vec2::from_ints(400, 0),
    };
    let verdict = check_client_legality(&st, dk, patrol);
    let out = st.issue(dk, IssuedOrder::hero(patrol));
    let rej = st.step_orders_raw(&[&[out], &[]]);
    assert_eq!(rej[0], vec![RejectReason::Disabled]);
    assert_eq!(verdict, Verdict::Illegal(RejectReason::Disabled));
}

#[test]
fn s02_galvanized_break_hivemind_bear_wildkin_tornado_and_plague_ward_hero_priority() {
    // 1. Storm Spirit Galvanized gains its L3 charge while Broken.
    let measure_galv = |broken: bool| {
        let (mut s, [storm, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::STORM_SPIRIT).at(ARENA),
                SeatSpec::dire(HeroId::AXE)
                    .at(arena_east(110))
                    .item("item_silver_edge"),
            ])
            .build();
        if broken {
            s.hero(axe).use_item("item_silver_edge").until_cast();
            s.advance(ms(500));
            s.hero(axe).attack(storm);
            s.wait_for_status(storm, StatusFlags::BROKEN, secs(2.0));
        }
        s.hero(storm).level(3);
        assert_eq!(s.view(storm).level, 3);
        assert_eq!(s.view(storm).has_status(StatusFlags::BROKEN), broken);
        s.view(storm).mana_regen
    };
    assert_eq!(
        measure_galv(true),
        measure_galv(false),
        "Galvanized L3 regen survives Break"
    );

    // 2. Helm of the Hivemind counts Spirit Bear wearing its copy (92% -> 84% max HP).
    let helm = item_by_key("item_helm_of_the_hivemind").expect("hivemind");
    let key = master_key_for_neutral(0, HeroId::LONE_DRUID, 7, 4, helm, None, false);
    let (mut sh, [ld, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::LONE_DRUID).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(400)),
        ])
        .build();
    sh.hero(ld).craft_neutral_item(4, helm, None, false);
    let hp_one = sh.view(ld).max_hp;
    sh.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    sh.wait_until(secs(1.5), "Spirit Bear spawns with copied Helm", |s| {
        s.view_of(ld).units().any(|u| {
            u.kind == UnitKind::CreepHero
                && u.owner == Some(SlotId(0))
                && u.neutral.is_some_and(|n| n.artifact == helm)
        })
    });
    sh.advance(secs(0.6));
    let expected = (hp_one * 84 * 2 + 92) / (92 * 2);
    assert_eq!(
        sh.view(ld).max_hp,
        expected,
        "Hivemind counts Spirit Bear wearer"
    );

    // 3. Wildkin Tornado channels (10s) and lingers 10s both after early Stop and after full completion.
    let summon_tornado = || {
        let (mut sw, [axe, _sven]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA),
                SeatSpec::dire(HeroId::SVEN).at(arena_east(1200)),
            ])
            .build();
        let wildkin = dominate_camp_neutral(&mut sw, axe, NeutralKind::Wildkin, None);
        let at = sw.unit_view(wildkin).pos;
        sw.unit(wildkin)
            .cast_on(NeutralAbility::Tornado.id(), at)
            .until_cast();
        sw.wait_until(secs(1.5), "Tornado summoned", |s| {
            s.view_of(axe)
                .units()
                .any(|u| u.neutral_creep == Some(NeutralKind::WildkinTornado.id()))
        });
        let tornado = sw.controlled_unit(axe, |u| {
            u.neutral_creep == Some(NeutralKind::WildkinTornado.id())
        });
        (sw, wildkin, tornado)
    };
    {
        let (mut sw, wildkin, tornado) = summon_tornado();
        assert!(sw.unit_view(wildkin).is_channeling());
        assert_eq!(
            sw.unit_view(wildkin).channel.map(|c| c.ability),
            Some(NeutralAbility::Tornado.id())
        );
        sw.unit(wildkin).stop();
        assert!(!sw.unit_view(wildkin).is_channeling());
        let stopped = sw.game_time();
        sw.advance(secs(9.9));
        assert!(
            sw.try_unit_view(tornado).is_some(),
            "Tornado still lingers at 9.9s after Stop"
        );
        sw.wait_for_unit_gone(tornado, secs(0.3));
        assert_duration_approx(
            sw.game_time() - stopped,
            secs(10.0),
            ms(100),
            "Tornado post-stop linger",
        );
    }
    {
        let (mut sw, wildkin, tornado) = summon_tornado();
        sw.wait_until(secs(10.5), "Wildkin 10s channel completes", |s| {
            !s.unit_view(wildkin).is_channeling()
        });
        let completed = sw.game_time();
        sw.advance(secs(9.9));
        assert!(
            sw.try_unit_view(tornado).is_some(),
            "Tornado still lingers at 9.9s after completion"
        );
        sw.wait_for_unit_gone(tornado, secs(0.3));
        assert_duration_approx(
            sw.game_time() - completed,
            secs(10.0),
            ms(100),
            "Tornado post-completion linger",
        );
    }

    // 4. Newly spawned Plague Ward targets nearest enemy hero before nearer lane creep (DOTA_BUG S02-11).
    let (mut sv, [veno, axe_v]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::VENOMANCER)
                .at(ARENA)
                .learn(Ab::PLAGUE_WARD, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(450)),
        ])
        .build();
    sv.start_game();
    sv.create_creeps(veno, true, arena_east(140));
    let hero_id = sv.seen_hero(veno, axe_v).id;
    let mv = sv.checkpoint();
    sv.hero(veno).cast_on(Ab::PLAGUE_WARD, ARENA).until_cast();
    sv.wait_until(secs(1.2), "Plague Ward lands first attack", |s| {
        let Some(ward) = s
            .view_of(veno)
            .units()
            .find(|u| u.has_effect(Ef::VENOMANCER_PLAGUE_WARD))
        else {
            return false;
        };
        s.events_for(veno).since(mv).all().any(|e| {
            matches!(e.kind, EventKind::Damaged { source: Some(src), inflictor: None, .. } if src == ward.id)
        })
    });
    let ward_id = sv
        .view_of(veno)
        .units()
        .find(|u| u.has_effect(Ef::VENOMANCER_PLAGUE_WARD))
        .expect("Plague Ward")
        .id;
    let first_victim = sv
        .events_for(veno)
        .since(mv)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                inflictor: None,
                ..
            } if src == ward_id => Some(target),
            _ => None,
        })
        .expect("ward attack");
    assert_eq!(
        first_victim, hero_id,
        "Plague Ward prioritizes enemy hero over closer lane creep"
    );
}

// ===========================================================================
// S03 (10 witnesses)
// ===========================================================================

#[test]
fn s03_admirals_rum_blur_warpath_return_harpoon_and_cold_embrace() {
    // 1. Hit below 65% HP during Ghostship Rum keeps Admiral's Rum ready; L6 Admiral's Rum adds +9.25% MS.
    let (mut sk, [kunkka, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA)
                .level(6)
                .learn(Ab::GHOSTSHIP, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(110)),
        ])
        .build();
    sk.hero(kunkka)
        .control(kunkka, ControlKind::Disarm, secs(15.0));
    sk.hero(kunkka)
        .cast_on(Ab::GHOSTSHIP, ARENA + Vec2::from_ints(0, 650))
        .until_cast();
    sk.wait_until(secs(4.0), "Ghostship grants Rum", |s| {
        s.view(kunkka).effects.iter().any(|e| {
            e.id == Ef::GHOSTSHIP_RUM_ABSORB
                && e.inflictor == Some(Inflictor::Ability(Ab::GHOSTSHIP))
        })
    });
    sk.hero(kunkka).set_pools(66, 100);
    sk.hero(axe).attack(kunkka);
    sk.wait_until(secs(2.0), "Axe drops Kunkka below 65%", |s| {
        s.view(kunkka).hp * 100 < s.view(kunkka).max_hp * 65
    });
    assert_eq!(
        sk.view(kunkka).ability_cooldown_remaining(Ab::ADMIRALS_RUM),
        ms(0)
    );

    let (mut sk2, [k2, axe2]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA).at(ARENA).level(6),
            SeatSpec::dire(HeroId::AXE).at(arena_east(110)),
        ])
        .build();
    sk2.hero(k2).set_pools(66, 100);
    let base_ms = sk2.view(k2).move_speed;
    sk2.hero(axe2).attack(k2);
    sk2.wait_until(secs(2.0), "Admiral's Rum triggers", |s| {
        s.view(k2).effects.iter().any(|e| {
            e.id == Ef::GHOSTSHIP_RUM_ABSORB
                && e.inflictor == Some(Inflictor::Ability(Ab::ADMIRALS_RUM))
        })
    });
    let expected = base_ms * Fixed::from_ratio(10_925, 10_000);
    assert!((sk2.view(k2).move_speed - expected).abs() < Fixed::from_ratio(1, 100));

    // 2. L1 PA Blur grants +12.4% movement speed.
    let (mut sp, [pa, _axep]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::PHANTOM_ASSASSIN).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(Vec2::from_ints(9400, 5000)),
        ])
        .build();
    let pa_base = sp.view(pa).move_speed;
    sp.hero(pa).cast(Ab::BLUR).until_effect(pa, Ef::BLUR_ACTIVE);
    let pa_exp = pa_base * Fixed::from_ratio(11_240, 10_000);
    assert!((sp.view(pa).move_speed - pa_exp).abs() < Fixed::from_ratio(1, 100));

    // 3. Existing Warpath stack damage survives Viper Strike Break.
    let (mut sb, [bb, viper]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BRISTLEBACK)
                .at(ARENA)
                .level(6)
                .learn(Ab::WARPATH, 1)
                .learn(Ab::QUILL_SPRAY, 1),
            SeatSpec::dire(HeroId::VIPER)
                .at(arena_east(250))
                .level(6)
                .learn(Ab::VIPER_STRIKE, 1),
        ])
        .build();
    let bb_dmg0 = sb.view(bb).attack_damage;
    sb.hero(bb).cast(Ab::QUILL_SPRAY).until_cast();
    sb.wait_until(secs(1.0), "Warpath grants +12 damage", |s| {
        s.view(bb).attack_damage == bb_dmg0 + 12
    });
    sb.hero(viper).cast_on(Ab::VIPER_STRIKE, bb).until_cast();
    sb.wait_for_status(bb, StatusFlags::BROKEN, secs(2.0));
    assert_eq!(
        sb.view(bb).attack_damage,
        bb_dmg0 + 12,
        "existing Warpath stack survives Break"
    );

    // 4. Kunkka Return interrupts marked Crystal Maiden's Freezing Field channel.
    let (mut sr, [kr, cm]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::KUNKKA)
                .at(ARENA)
                .level(6)
                .learn(Ab::X_MARKS_THE_SPOT, 1),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(arena_east(250))
                .level(6)
                .learn(Ab::FREEZING_FIELD, 1),
        ])
        .build();
    let marked = sr.view(cm).pos;
    sr.hero(kr)
        .cast_on(Ab::X_MARKS_THE_SPOT, cm)
        .until_effect(cm, Ef::X_MARKS_THE_SPOT);
    sr.hero(cm).at(Vec2::from_ints(8750, 5000)).stop();
    sr.hero(cm).cast(Ab::FREEZING_FIELD).until_cast();
    sr.wait_until(secs(1.0), "CM channeling Freezing Field", |s| {
        s.view(cm)
            .channel
            .is_some_and(|c| c.ability == Ab::FREEZING_FIELD)
    });
    sr.hero(kr).cast(Ab::KUNKKA_RETURN).until_cast();
    sr.wait_until(secs(1.0), "Return relocates CM to mark", |s| {
        s.view(cm).pos == marked
    });
    assert!(
        sr.view(cm).channel.is_none(),
        "Return interrupts Freezing Field"
    );

    // 5. Harpoon from rooted caster pulls enemy and leaves caster in place.
    let (mut sh, [sven, axeh]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA)
                .item(ItemId::HARPOON),
            SeatSpec::dire(HeroId::AXE).at(arena_east(500)),
        ])
        .build();
    sh.hero(sven).control(sven, ControlKind::Root, secs(4.0));
    let (caster_at, enemy_at) = (sh.view(sven).pos, sh.view(axeh).pos);
    sh.hero(sven)
        .use_item_on(ItemId::HARPOON, axeh)
        .until_cast();
    sh.wait_until(secs(1.5), "Harpoon pulls Axe", |s| {
        s.view(axeh).pos != enemy_at
    });
    sh.advance(ms(400));
    assert!(sh.view(sven).has_status(StatusFlags::ROOTED));
    assert_eq!(
        sh.view(sven).pos,
        caster_at,
        "rooted Harpoon caster stays in place"
    );

    // 6. Cold Embrace R1 delivers 16 quarter-second heal pulses over 4s.
    let (mut sw, [ww, _axew]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::WINTER_WYVERN)
                .at(ARENA)
                .learn(Ab::COLD_EMBRACE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(500)),
        ])
        .build();
    sw.hero(ww).set_pools(50, 100);
    let max_hp = sw.view(ww).max_hp;
    let m_ce = sw.checkpoint();
    sw.hero(ww)
        .cast_on(Ab::COLD_EMBRACE, ww)
        .until_effect(ww, Ef::COLD_EMBRACE);
    sw.wait_for_effect_end(ww, Ef::COLD_EMBRACE, secs(4.5));
    let ww_id = sw.view(ww).id;
    let pulses: Vec<i32> = sw
        .events_for(ww)
        .since(m_ce)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Healed {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(Ab::COLD_EMBRACE)),
                ..
            } if target == ww_id => Some(amount),
            _ => None,
        })
        .collect();
    let per_pulse = (32_000 + max_hp * 15) / 4_000;
    assert_eq!(
        pulses,
        vec![per_pulse; 16],
        "Cold Embrace delivers 16 exact quarter-second pulses"
    );
}

#[test]
fn s03_high_priest_autocast_shard_ghost_walk_and_prowler_petrify() {
    // 1. Dominated Forest Troll High Priest with Heal autocast heals wounded owner.
    let (mut s, [lina, _axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let priest = dominate_camp_neutral(&mut s, lina, NeutralKind::ForestTrollHighPriest, None);
    let heal_id = NeutralAbility::Heal.id();
    if !s.unit_view(priest).ability_on(heal_id) {
        s.unit(priest).toggle_auto(heal_id);
    }
    assert!(s.unit_view(priest).ability_on(heal_id));
    let m = s.checkpoint();
    s.hero(lina).set_pools(50, 100);
    s.advance(secs(2.5));
    assert!(
        s.healed_on_by(lina, lina, Inflictor::Ability(heal_id), m) > 0,
        "autocasting High Priest heals wounded owner"
    );

    // 2. Invoker Shard Ghost Walk damages enemy hero and leaves enemy lane creeps unhurt.
    let (mut si, [invoker, axei]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::INVOKER)
                .at(ARENA)
                .level(25)
                .max_abilities()
                .shard(),
            SeatSpec::dire(HeroId::AXE).at(arena_east(250)),
        ])
        .build();
    si.hero(invoker)
        .choose_upgrade(UpgradeKind::Shard, 1)
        .refresh_hero(true, true);
    for orb in [Ab::QUAS, Ab::QUAS, Ab::WEX, Ab::INVOKE] {
        si.hero(invoker).cast(orb).until_cast();
    }
    let creeps = si.spawn_wave_creeps_at(invoker, true, arena_east(180));
    let melee = creeps
        .into_iter()
        .find(|&c| si.unit_view(c).kind == UnitKind::CreepMelee)
        .expect("Dire melee creep");
    si.hero(invoker).stun(melee, secs(3.0));
    let mi = si.checkpoint();
    si.hero(invoker).cast(Ab::GHOST_WALK).until_cast();
    si.advance(secs(1.6));
    assert!(
        si.events_for(invoker)
            .since(mi)
            .damaged(axei)
            .by(Inflictor::Ability(Ab::GHOST_WALK))
            .any()
    );
    let creep_dmg: i32 = si
        .events_for(invoker)
        .since(mi)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(Ab::GHOST_WALK)),
                ..
            } if target == melee.id() => Some(amount),
            _ => None,
        })
        .sum();
    assert_eq!(
        creep_dmg, 0,
        "Shard Ghost Walk does not damage enemy lane creeps"
    );

    // 3. Wild Prowler Shaman swing started above 90% HP does NOT petrify; player-controlled Prowler petrifies at 100% HP.
    let (mut sp, [axep, _linap]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA),
            SeatSpec::dire(HeroId::LINA).at(arena_east(1200)),
        ])
        .build();
    sp.start_game();
    let (prowler, spot) = sp.spawn_camp_neutral(axep, NeutralKind::ProwlerShaman);
    sp.hero(axep).control(axep, ControlKind::Disarm, secs(10.0));
    let mp = sp.checkpoint();
    sp.hero(axep).at(spot + Vec2::from_ints(100, 0)).stop();
    // Prowler Shaman attack point is 0.4s; damage below 90% HP mid-swing before first hit lands.
    sp.advance(ms(180));
    assert!(
        !sp.events_for(axep).since(mp).all().any(|e| matches!(
            e.kind,
            EventKind::Damaged { source: Some(src), inflictor: None, .. } if src == prowler.id()
        )),
        "first swing has not landed yet when Prowler drops below 90% HP"
    );
    assert!(sp.unit_view(prowler).hp * 100 > sp.unit_view(prowler).max_hp * 90);
    let prowler_id = sp
        .view_of(axep)
        .units()
        .find(|u| u.neutral_creep == Some(NeutralKind::ProwlerShaman.id()))
        .expect("Axe sees Prowler Shaman")
        .id;
    sp.step_issued(
        axep,
        &[IssuedOrder::hero(Order::Cheat {
            cheat: bota_proto::Cheat::Damage {
                target: Target::Unit(prowler_id),
                amount: 240,
                kind: DamageKind::Pure,
            },
        })],
    );
    assert!(sp.unit_view(prowler).hp * 100 < sp.unit_view(prowler).max_hp * 90);
    sp.wait_until(secs(1.5), "first swing lands on Axe", |s| {
        s.events_for(axep).since(mp).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged { source: Some(src), inflictor: None, .. } if src == prowler_id
            )
        })
    });
    assert!(
        !sp.view(axep)
            .has_effect_from(Inflictor::Ability(NeutralAbility::Petrify.id())),
        "wild Prowler swing started above 90% HP does not petrify"
    );

    // Player-controlled Prowler Shaman (via Helm of the Overlord) petrifies at 100% HP.
    let (mut so, [axeo, linao]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA)
                .item("item_helm_of_the_overlord"),
            SeatSpec::dire(HeroId::LINA).at(arena_east(1200)),
        ])
        .build();
    so.start_game();
    let (shaman, spot_o) = so.spawn_camp_neutral(axeo, NeutralKind::ProwlerShaman);
    so.hero(axeo).at(spot_o + Vec2::from_ints(-200, 0)).stop();
    so.hero(axeo)
        .use_item_on("item_helm_of_the_overlord", shaman)
        .until_cast();
    so.wait_until(secs(1.5), "Overlord dominates Prowler Shaman", |s| {
        s.unit_view(shaman).team == Team::Radiant
    });
    so.hero(linao).at(spot_o + Vec2::from_ints(100, 0)).stop();
    so.unit(shaman).attack(linao);
    so.wait_for_effect_from(
        linao,
        Inflictor::Ability(NeutralAbility::Petrify.id()),
        secs(3.0),
    );
}

// ===========================================================================
// S04 (11 witnesses)
// ===========================================================================

#[test]
fn s04_lich_ice_spire_frost_shield_chain_frost_frost_blast_and_bounty() {
    let spawn_spire = |ab: Ab| {
        let (mut s, [lich, drow]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LICH)
                    .at(ARENA)
                    .level(6)
                    .shard()
                    .learn(ab, 1),
                SeatSpec::dire(HeroId::DROW_RANGER).at(arena_east(540)),
            ])
            .build();
        s.hero(lich).control(lich, ControlKind::Disarm, secs(30.0));
        s.hero(drow).control(drow, ControlKind::Disarm, secs(0.05));
        s.hero(lich)
            .cast_on(Ab::ICE_SPIRE, arena_east(320))
            .until_cast();
        s.wait_until(secs(1.0), "Ice Spire stands", |s| {
            s.view_of(lich)
                .units()
                .any(|u| u.has_effect(Ef::LICH_ICE_SPIRE))
        });
        let spire = s.controlled_unit(lich, |u| {
            u.effects.iter().any(|e| e.id == Ef::LICH_ICE_SPIRE)
        });
        (s, lich, drow, spire)
    };

    // 1. Frost Shield pulse restores 1 Ice Spire pip (DOTA_BUG S04-04 settled ruling).
    {
        let (mut s, lich, drow, spire) = spawn_spire(Ab::FROST_SHIELD);
        let full = s.unit_view(spire).hit_health.expect("pip health");
        s.hero(drow).attack(spire);
        s.wait_until(secs(2.5), "Drow removes 1 pip", |s| {
            s.unit_view(spire).hit_health.expect("pip") < full
        });
        s.hero(drow).stop();
        assert_eq!(
            s.unit_view(spire).hit_health,
            Some(full - Fixed::from_int(4))
        );
        s.hero(lich).cast_on(Ab::FROST_SHIELD, spire).until_cast();
        s.wait_until(secs(2.0), "Frost Shield restores pip", |s| {
            s.unit_view(spire).has_effect(Ef::LICH_FROST_SHIELD)
                && s.unit_view(spire).hit_health == Some(full)
        });
    }

    // 2. Chain Frost bounce costs Ice Spire 1 pip.
    {
        let (mut s, lich, drow, spire) = spawn_spire(Ab::CHAIN_FROST);
        let full = s.unit_view(spire).hit_health.expect("pip health");
        let spire_pos = s.unit_view(spire).pos;
        let m = s.checkpoint();
        s.hero(lich).cast_on(Ab::CHAIN_FROST, drow).until_cast();
        s.wait_until(secs(3.0), "Chain Frost bounces onto Ice Spire", |s| {
            s.events_for(lich).since(m).all().any(|e| {
                matches!(
                    e.kind,
                    EventKind::Landed { at, inflictor: Inflictor::Ability(Ab::CHAIN_FROST), .. }
                        if at == spire_pos
                )
            })
        });
        assert_eq!(
            s.unit_view(spire).hit_health,
            Some(full - Fixed::from_int(4))
        );
    }

    // 3 & 4. Destroyed Ice Spire casts Frost Blast on nearby Drow and pays 20 unreliable gold.
    {
        let (mut s, _lich, drow, spire) = spawn_spire(Ab::FROST_BLAST);
        s.hero(drow).at(arena_east(470)).stop();
        let unreliable = |s: &TestServer| {
            let p = s.player(drow);
            p.gold.unwrap() - p.reliable_gold.unwrap()
        };
        let gold0 = unreliable(&s);
        let m = s.checkpoint();
        s.hero(drow).attack(spire);
        s.wait_for_unit_gone(spire, secs(9.0));
        s.advance(ms(100));
        assert_eq!(
            s.events_for(drow)
                .since(m)
                .damaged(drow)
                .by(Inflictor::Ability(Ab::FROST_BLAST))
                .count(),
            1,
            "destroyed Ice Spire blasts nearby Drow once"
        );
        assert_eq!(
            unreliable(&s) - gold0,
            20,
            "Ice Spire pays 20 unreliable gold"
        );
    }
}

#[test]
fn s04_astral_spirit_chen_persuasion_muerta_gunslinger_and_fogged_death_replays() {
    // 1. Astral Spirit matches Elder Titan's move speed with and without Wind Lace.
    for with_lace in [false, true] {
        let (mut s, [et, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::ELDER_TITAN)
                    .at(ARENA)
                    .learn(Ab::ANCESTRAL_SPIRIT, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(800)),
            ])
            .build();
        if with_lace {
            s.hero(et).item(ItemId::WIND_LACE);
        }
        let owner_ms = s.view(et).move_speed;
        s.hero(et)
            .cast_on(Ab::ANCESTRAL_SPIRIT, arena_east(250))
            .until_cast();
        s.wait_until(secs(1.0), "Astral Spirit spawns", |s| {
            s.view_of(et).units().any(|u| {
                u.owner == Some(SlotId(0))
                    && u.kind != UnitKind::Hero
                    && u.kind != UnitKind::Courier
            })
        });
        let spirit_ms = s
            .view_of(et)
            .units()
            .find(|u| {
                u.owner == Some(SlotId(0))
                    && u.kind != UnitKind::Hero
                    && u.kind != UnitKind::Courier
            })
            .expect("spirit")
            .move_speed;
        assert_eq!(
            spirit_ms, owner_ms,
            "Astral Spirit matches ET speed (lace={with_lace})"
        );
    }

    // 2. Chen unsummons remote Kobold Soldier past 3s damage lockout; refills Dark Troll Summoner mana on persuade.
    {
        let (mut sc, [chen, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::CHEN).learn(Ab::HOLY_PERSUASION, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
            ])
            .build();
        let fountain = sc.view(chen).pos;
        let (kobold, kpos) = sc.spawn_camp_neutral(chen, NeutralKind::KoboldTunneler);
        sc.hero(chen).at(kpos + Vec2::from_ints(0, 175)).stop();
        sc.hero(chen)
            .cast_on(Ab::HOLY_PERSUASION, kobold)
            .until_cast();
        sc.wait_until(secs(1.5), "Kobold persuaded", |s| {
            s.unit_view(kobold).owner == Some(SlotId(0))
        });
        sc.unit(kobold).at(ARENA).stop();
        sc.hero(chen).at(fountain).stop();
        sc.advance(secs(3.5));
        sc.hero(chen).refresh_hero(true, true);
        assert!(
            !sc.view(chen)
                .pos
                .within(sc.unit_view(kobold).pos, Fixed::from_int(1000))
        );
        sc.hero(chen)
            .cast_on(Ab::HOLY_PERSUASION, kobold)
            .until_cast();
        sc.wait_for_unit_gone(kobold, secs(1.2));
    }
    {
        let (mut st, [chen, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::CHEN)
                    .level(9)
                    .learn(Ab::HOLY_PERSUASION, 4),
                SeatSpec::dire(HeroId::AXE).at(arena_east(2000)),
            ])
            .build();
        st.start_game();
        let (troll, tpos) = st.spawn_camp_neutral(chen, NeutralKind::DarkTrollWarlord);
        st.hero(chen).at(tpos + Vec2::from_ints(0, 155)).stop();
        let troll_id = st
            .view_of(chen)
            .units()
            .find(|u| u.neutral_creep == Some(NeutralKind::DarkTrollWarlord.id()))
            .expect("Chen sees Dark Troll")
            .id;
        st.step_issued(
            chen,
            &[IssuedOrder::hero(Order::Cheat {
                cheat: bota_proto::Cheat::Damage {
                    target: Target::Unit(troll_id),
                    amount: 600,
                    kind: DamageKind::Pure,
                },
            })],
        );
        st.wait_until(secs(2.5), "Dark Troll casts Raise Dead", |s| {
            s.unit_view(troll).max_mana - s.unit_view(troll).mana >= 30
        });
        st.hero(chen)
            .cast_on(Ab::HOLY_PERSUASION, troll)
            .until_cast();
        st.wait_until(secs(1.0), "Chen persuades Dark Troll", |s| {
            s.unit_view(troll).owner == Some(SlotId(0))
        });
        assert_eq!(st.unit_view(troll).mana, st.unit_view(troll).max_mana);
    }

    // 3. Muerta Gunslinger toggle state + secondary shots target nearby Dire tower.
    {
        let (mut sm, [muerta, axem]) = ScenarioBuilder::new()
            .arena_defaults()
            .immortal_structures(false)
            .seats([
                SeatSpec::radiant(HeroId::MUERTA)
                    .level(7)
                    .learn(Ab::GUNSLINGER, 4),
                SeatSpec::dire(HeroId::AXE),
            ])
            .build();
        assert!(sm.view(muerta).ability_on(Ab::GUNSLINGER));
        sm.hero(muerta).cast(Ab::GUNSLINGER).until_cast();
        assert!(!sm.view(muerta).ability_on(Ab::GUNSLINGER));
        sm.hero(muerta).cast(Ab::GUNSLINGER).until_cast();
        assert!(sm.view(muerta).ability_on(Ab::GUNSLINGER));

        let tower = sm.find_tower(axem, Team::Dire, false).0;
        let tpos = sm.unit_view(tower).pos;
        sm.hero(muerta)
            .at(tpos + Vec2::from_ints(-300, -260))
            .stop()
            .invulnerable(true);
        sm.hero(axem)
            .at(tpos + Vec2::from_ints(-185, -145))
            .stop()
            .apply_modifier(
                axem,
                ModifierSpec {
                    max_hp: 40_000,
                    ..ModifierSpec::NOMINAL
                },
                secs(30.0),
            )
            .refresh_hero(false, true);
        sm.advance(ms(100));
        let tower_id_rad = sm
            .view_of(muerta)
            .units()
            .find(|u| u.kind == UnitKind::Tower && u.team == Team::Dire && u.pos == tpos)
            .expect("Dire tower visible to Muerta")
            .id;
        let muerta_id = sm.view(muerta).id;
        sm.hero(muerta).attack(axem);
        sm.wait_until(
            secs(15.0),
            "Gunslinger fires secondary shot at Dire tower",
            |s| {
                s.view_of(muerta)
                    .projectiles
                    .iter()
                    .any(|p| p.source == Some(muerta_id) && p.target == Some(tower_id_rad))
            },
        );
    }

    // 4. Team replay keeps public kill credit + bounty for fogged killer (Zeus Ult).
    {
        let (mut sz, [zeus, axez]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(false)
            .with_replay_parity()
            .seats([
                SeatSpec::radiant(HeroId::ZEUS).learn(Ab::THUNDERGODS_WRATH, 1),
                SeatSpec::dire(HeroId::AXE).at(ARENA),
            ])
            .build();
        sz.hero(axez).set_pools(10, 100);
        assert!(sz.try_seen_hero(axez, zeus).is_none(), "Zeus is in fog");
        let axe_id = sz.view(axez).id;
        let mz = sz.checkpoint();
        sz.hero(zeus).cast(Ab::THUNDERGODS_WRATH).until_cast();
        sz.wait_until(secs(1.5), "Zeus ult kills Axe", |s| {
            s.events_for(axez)
                .since(mz)
                .all()
                .any(|e| matches!(e.kind, EventKind::Died { unit, .. } if unit == axe_id))
        });
        let live = sz
            .events_for(axez)
            .since(mz)
            .all()
            .find_map(|e| match e.kind {
                EventKind::Died {
                    unit,
                    killer,
                    bounty,
                    ..
                } if unit == axe_id => Some((killer.is_some(), bounty)),
                _ => None,
            })
            .expect("live death");
        assert!(live.0 && live.1.is_some_and(|g| g > 0));
        let replay = sz
            .project_replay_events(Team::Dire)
            .into_iter()
            .find_map(|e| match e.kind {
                EventKind::Died { killer, bounty, .. } => Some((killer.is_some(), bounty)),
                _ => None,
            });
        assert_eq!(
            replay,
            Some(live),
            "Dire replay matches live kill credit & bounty"
        );
    }

    // 5. Team replay announces fogged courier killed by Roshan (killer: None).
    {
        let (mut sr, [lich, axer]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(false)
            .with_replay_parity()
            .seats([SeatSpec::radiant(HeroId::LICH), SeatSpec::dire(HeroId::AXE)])
            .build();
        sr.start_game();
        let courier = sr.controlled_unit(lich, |u| {
            u.kind == UnitKind::Courier && u.owner == Some(SlotId(0))
        });
        sr.unit(courier)
            .at(bota_core::ROSHAN_DAY_PIT + Vec2::from_ints(100, 0))
            .stop();
        assert!(
            sr.view_of(axer)
                .units()
                .all(|u| !(u.team == Team::Radiant && u.kind == UnitKind::Courier))
        );
        sr.wait_until(secs(6.5), "Roshan kills Radiant courier", |s| {
            s.player(lich).courier_respawn_left.is_some()
        });
        assert!(
            sr.events_for(axer)
                .all()
                .any(|e| matches!(e.kind, EventKind::Died { killer: None, .. }))
        );
        assert!(
            sr.project_replay_events(Team::Dire)
                .into_iter()
                .any(|e| matches!(e.kind, EventKind::Died { killer: None, .. }))
        );
    }
}

// ===========================================================================
// S05 (10 witnesses)
// ===========================================================================

#[test]
fn s05_luna_lucent_glaive_tiny_witch_blade_and_ground_item_replay() {
    // 1. Luna L25 Lucent Beam talent picks 2 closest units (creeps over farther hero).
    let (mut s, [luna, axe, sven]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA)
                .level(25)
                .learn(Ab::LUCENT_BEAM, 1)
                .talent(bota_proto::TalentSlot(6)),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(530)),
        ])
        .build();
    s.create_creeps(luna, true, ARENA + Vec2::from_ints(230, 80));
    let m = s.checkpoint();
    s.hero(luna).cast_on(Ab::LUCENT_BEAM, axe).until_cast();
    s.wait_until(secs(1.0), "Lucent Beam damages Axe", |s| {
        s.events_for(luna)
            .since(m)
            .damaged(axe)
            .by(Inflictor::Ability(Ab::LUCENT_BEAM))
            .any()
    });
    assert_eq!(
        s.events_for(luna)
            .since(m)
            .damaged(sven)
            .by(Inflictor::Ability(Ab::LUCENT_BEAM))
            .total(),
        0,
        "farther hero takes 0 Lucent Beam damage when two creeps are closer"
    );

    // 2. Luna Moon Glaive first bounce burns 60% of Diffusal Blade's 40 mana (= 24).
    let (mut sg, [lg, axeg, sveng]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA)
                .learn(Ab::MOON_GLAIVE, 1)
                .item(ItemId::DIFFUSAL_BLADE),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
            SeatSpec::dire(HeroId::SVEN).at(arena_east(400)),
        ])
        .build();
    let m1 = sg.view(axeg).mana;
    let m2 = sg.view(sveng).mana;
    let mg = sg.checkpoint();
    sg.hero(lg).attack(axeg);
    sg.wait_until(secs(1.5), "Luna launches primary attack", |s| {
        let lid = s.view(lg).id;
        let aid = s.seen_hero(lg, axeg).id;
        s.events_for(lg).since(mg).all().any(|e| matches!(
            e.kind,
            EventKind::AttackLaunched { attacker, target: Some(t) } if attacker == lid && t == aid
        ))
    });
    sg.hero(lg).stop();
    sg.wait_until(secs(1.2), "Moon Glaive bounces to Sven", |s| {
        s.events_for(lg).since(mg).damaged(sveng).any()
    });
    assert_eq!(m1 - sg.view(axeg).mana, 40, "primary burns 40 mana");
    assert_eq!(
        m2 - sg.view(sveng).mana,
        24,
        "first bounce burns 60% = 24 mana"
    );

    // 3. Tiny Tree Throw applies Witch Blade poison to target beyond melee range.
    let (mut st, [tiny, axet, hood]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA)
                .learn(Ab::TINY_TREE_GRAB, 1)
                .item(ItemId::WITCH_BLADE),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
            SeatSpec::radiant(HeroId::HOODWINK)
                .at(arena_east(120))
                .learn(Ab::HOODWINK_ACORN_SHOT, 1),
        ])
        .build();
    for seat in [axet, hood] {
        st.hero(seat).control(seat, ControlKind::Disarm, secs(15.0));
    }
    let tree = ARENA + Vec2::from_ints(10, 150);
    st.hero(hood)
        .cast_on(Ab::HOODWINK_ACORN_SHOT, tree)
        .until_cast();
    st.wait_until(secs(1.2), "Acorn tree planted", |s| {
        s.view_of(tiny).planted_trees.contains(&tree)
    });
    st.hero(tiny)
        .cast_on(Ab::TINY_TREE_GRAB, tree)
        .until_effect(tiny, Ef::TINY_TREE_GRAB);
    st.hero(axet).at(arena_east(550)).stop();
    let m_toss = st.checkpoint();
    let hp0 = st.view(axet).hp;
    st.hero(tiny).cast_on(Ab::TINY_TOSS_TREE, axet).until_cast();
    st.wait_until(secs(1.5), "Tree Throw hits Axe", |s| {
        s.events_for(tiny)
            .since(m_toss)
            .damaged(axet)
            .by(Inflictor::Ability(Ab::TINY_TOSS_TREE))
            .any()
    });
    assert!(st.view(axet).hp < hp0, "Tree Throw damages Axe");
    assert!(
        st.view(axet).has_effect(Ef::WITCH_BLADE_SLOW),
        "Tree Throw applies ready Witch Blade poison"
    );

    // 4. Team playback preserves visible ground item target of ranged attack.
    let blades = item_by_key("item_blades_of_attack").expect("blades");
    let (mut sr, [lr, axer]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::LUNA).at(ARENA),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)).item(blades),
        ])
        .build();
    sr.hero(axer).drop_item(blades, Target::None);
    sr.wait_until(secs(0.5), "Blades visible as loot", |s| {
        s.view_of(lr).loot.iter().any(|l| l.item == blades)
    });
    let ground_id = sr
        .view_of(lr)
        .loot
        .iter()
        .find(|l| l.item == blades)
        .expect("loot")
        .id;
    let ml = sr.checkpoint();
    sr.hero(lr).attack(ground_id);
    sr.wait_until(secs(1.5), "Luna launches attack at ground Blades", |s| {
        let lid = s.view(lr).id;
        s.events_for(lr).since(ml).all().any(|e| matches!(
            e.kind,
            EventKind::AttackLaunched { attacker, target: Some(t) } if attacker == lid && t == ground_id
        ))
    });
    let launch_time = sr
        .events_for(lr)
        .since(ml)
        .all()
        .find_map(|e| match e.kind {
            EventKind::AttackLaunched {
                target: Some(t), ..
            } if t == ground_id => Some(e.time),
            _ => None,
        })
        .expect("launch time");
    let views = sr.project_replay_views(Team::Radiant);
    let expected_loot = views
        .get(&launch_time)
        .expect("snapshot at launch time")
        .loot
        .iter()
        .find(|l| l.item == blades)
        .expect("loot in replay")
        .id;
    let replayed_target = sr
        .project_replay_events(Team::Radiant)
        .into_iter()
        .find_map(|e| match e.kind {
            EventKind::AttackLaunched { target, .. } if e.time == launch_time => Some(target),
            _ => None,
        });
    assert_eq!(replayed_target, Some(Some(expected_loot)));
}

#[test]
fn s05_bloodthorn_wolves_skywrath_scion_harmonizer_metadata_aa_and_froglet() {
    // 1. Bloodthorn Soul Rend gives Lycan wolves True Strike against 3x Butterfly.
    let (mut s, [lycan, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::LYCAN)
                .at(ARENA)
                .learn(Ab::SUMMON_WOLVES, 1)
                .item("item_bloodthorn"),
            SeatSpec::dire(HeroId::AXE)
                .at(arena_east(200))
                .item(ItemId::BUTTERFLY)
                .item(ItemId::BUTTERFLY)
                .item(ItemId::BUTTERFLY),
        ])
        .build();
    s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
    s.wait_until(secs(1.0), "wolf summoned", |s| {
        s.view_of(lycan)
            .units()
            .any(|u| u.has_effect(Ef::LYCAN_WOLF))
    });
    let wolf = s.controlled_unit(lycan, |u| u.effects.iter().any(|e| e.id == Ef::LYCAN_WOLF));
    s.hero(lycan).apply_modifier(
        wolf,
        ModifierSpec {
            attack_speed: 1000,
            ..ModifierSpec::NOMINAL
        },
        secs(10.0),
    );
    s.hero(lycan)
        .use_item_on("item_bloodthorn", axe)
        .until_effect(axe, Ef::BLOODTHORN_DEBUFF);
    let m = s.checkpoint();
    s.unit(wolf).attack(axe);
    s.advance(secs(2.5));
    let axe_id = s.seen_hero(lycan, axe).id;
    let attacks = s
        .events_for(lycan)
        .since(m)
        .all()
        .filter(|e| matches!(
            e.kind,
            EventKind::AttackLaunched { attacker, target: Some(t) } if attacker == wolf.id() && t == axe_id
        ))
        .count();
    let misses = s
        .events_for(lycan)
        .since(m)
        .all()
        .filter(|e| matches!(
            e.kind,
            EventKind::Missed { source: Some(src), target } if src == wolf.id() && target == axe_id
        ))
        .count();
    assert!(
        attacks >= 4 && misses == 0,
        "Soul Rend gives wolf True Strike (attacks={attacks}, misses={misses})"
    );

    // 2. Skywrath Shield of the Scion expires +1 INT independently per Arcane Bolt (25s).
    let (mut sw, [sky, axes]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SKYWRATH_MAGE)
                .at(ARENA)
                .learn(Ab::ARCANE_BOLT, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
        ])
        .build();
    let int0 = sw.view(sky).attributes.intelligence;
    let m1 = sw.checkpoint();
    sw.hero(sky).cast_on(Ab::ARCANE_BOLT, axes).until_cast();
    sw.wait_until(secs(2.0), "first Arcane Bolt lands", |s| {
        s.events_for(sky)
            .since(m1)
            .damaged(axes)
            .by(Inflictor::Ability(Ab::ARCANE_BOLT))
            .any()
    });
    let t_hit1 = sw.game_time();
    assert_eq!(
        sw.view(sky).attributes.intelligence - int0,
        Fixed::from_int(1)
    );
    sw.advance(secs(4.0));
    sw.hero(sky).refresh_hero(true, true);
    let m2 = sw.checkpoint();
    sw.hero(sky).cast_on(Ab::ARCANE_BOLT, axes).until_cast();
    sw.wait_until(secs(2.0), "second Arcane Bolt lands", |s| {
        s.events_for(sky)
            .since(m2)
            .damaged(axes)
            .by(Inflictor::Ability(Ab::ARCANE_BOLT))
            .any()
    });
    assert_eq!(
        sw.view(sky).attributes.intelligence - int0,
        Fixed::from_int(2)
    );
    let remaining = (t_hit1 + secs(25.1)).saturating_sub(sw.game_time());
    sw.advance(remaining);
    assert_eq!(
        sw.view(sky).attributes.intelligence - int0,
        Fixed::from_int(1),
        "first Arcane Bolt INT stack expires while second remains"
    );

    // 3. Harmonizer mana discount shrinks when Lunar Orbit goes on cooldown.
    let harmonizer = item_by_key("item_harmonizer").expect("harmonizer");
    let key = master_key_for_neutral(0, HeroId::LUNA, 7, 3, harmonizer, None, false);
    let (mut sh, [lh, _axeh]) = ScenarioBuilder::new()
        .arena_defaults()
        .neutral_items(true)
        .master_key(key)
        .seats([
            SeatSpec::radiant(HeroId::LUNA)
                .at(ARENA)
                .level(4)
                .learn(Ab::LUCENT_BEAM, 1)
                .learn(Ab::LUNAR_ORBIT, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(400)),
        ])
        .build();
    sh.start_game();
    sh.hero(lh).craft_neutral_item(3, harmonizer, None, false);
    let before = sh.view(lh).try_ability_mana_cost(Ab::LUCENT_BEAM).unwrap();
    sh.hero(lh).cast(Ab::LUNAR_ORBIT).until_cast();
    assert!(sh.view(lh).ability_cooldown_remaining(Ab::LUNAR_ORBIT) > ms(0));
    let after = sh.view(lh).try_ability_mana_cost(Ab::LUCENT_BEAM).unwrap();
    let cost = |ready| bota_core::cost_after(90, rules::NOMINAL_BP - 700 * ready);
    assert_eq!((before, after), (cost(2), cost(1)));

    // 4. Replay metadata counts hero damage landing on the 1:00 minute boundary.
    let (mut sm, [tiny, axem]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::TINY)
                .at(ARENA)
                .item(ItemId::DAGON),
            SeatSpec::dire(HeroId::AXE).at(arena_east(200)),
        ])
        .build();
    sm.start_game();
    // Face Tiny east toward Axe before calibrating Dagon lead time.
    sm.hero(tiny).move_to(arena_east(20));
    sm.advance(ms(300));
    sm.hero(tiny).at(ARENA).stop();
    let m_c1 = sm.checkpoint();
    let t_use1 = sm.game_time();
    sm.hero(tiny).use_item_on(ItemId::DAGON, axem).until_cast();
    let dmg1 = sm
        .events_for(tiny)
        .since(m_c1)
        .damaged(axem)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];
    let hit1_time = sm
        .events_for(tiny)
        .since(m_c1)
        .all()
        .find_map(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Item(ItemId::DAGON)),
                    ..
                }
            )
            .then_some(e.time)
        })
        .expect("first Dagon hit");
    let lead = hit1_time.saturating_sub(t_use1);
    sm.hero(tiny).refresh_hero(true, true);
    sm.hero(axem).refresh_hero(true, true);
    sm.set_game_time(59);
    // Advance until exactly `lead` before 60s so Dagon lands right on the 1:00 minute boundary.
    let target_wait = secs(1.0).saturating_sub(lead);
    if !target_wait.is_zero() {
        sm.advance(target_wait);
    }
    let m_c2 = sm.checkpoint();
    sm.hero(tiny).use_item_on(ItemId::DAGON, axem).until_cast();
    sm.advance(ms(400));
    assert_eq!(sm.clock_secs(), 60, "second Dagon landed at 1:00");
    let dmg2 = sm
        .events_for(tiny)
        .since(m_c2)
        .damaged(axem)
        .by(Inflictor::Item(ItemId::DAGON))
        .amounts()[0];
    let meta_bytes = meta_of_replay(Cursor::new(sm.replay_bytes())).expect("meta");
    let decoded = meta::decode(meta_bytes.bytes()).expect("decode meta");
    let minute_sample = decoded
        .records
        .iter()
        .filter_map(|r| match r {
            MetaRecord::Sample {
                tick,
                slot: 0,
                stats,
            } => stats
                .iter()
                .find(|(id, _)| *id == stat::HERO_DAMAGE)
                .map(|(_, v)| (*tick, *v)),
            _ => None,
        })
        .max_by_key(|(tick, _)| *tick)
        .map(|(_, v)| v);
    assert_eq!(
        minute_sample,
        Some(i64::from(dmg1 + dmg2)),
        "1:00 metadata sample includes Dagon damage on the minute boundary"
    );

    // 5. Ancient Apparition without Bone Chill talent does not mark Centaur Outrunner.
    let (mut saa, [aa, _axea]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::ANCIENT_APPARITION)
                .at(ARENA)
                .learn(Ab::COLD_FEET, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    let (centaur, cpos) = saa.spawn_camp_neutral(aa, NeutralKind::CentaurOutrunner);
    saa.hero(aa).at(cpos + Vec2::from_ints(180, 0)).stop();
    let centaur_id = saa
        .view_of(aa)
        .units()
        .find(|u| u.neutral_creep == Some(NeutralKind::CentaurOutrunner.id()))
        .expect("AA sees Centaur Outrunner")
        .id;
    let maa = saa.checkpoint();
    saa.hero(aa).cast_on(Ab::COLD_FEET, centaur_id).until_cast();
    saa.advance(secs(1.0));
    assert!(saa.events_for(aa).since(maa).all().any(|e| matches!(
        e.kind,
        EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(Ab::COLD_FEET)), amount, .. }
            if target == centaur_id && amount > 0
    )));
    assert!(!saa.unit_view(centaur).has_effect(Ef::BONE_CHILL_DEBUFF));

    // 6. Dominated Froglet Mage cannot cast Water Bubble on an allied Observer Ward.
    let (mut sf, [cm, _axef]) = ScenarioBuilder::new()
        .arena_defaults()
        .all_vision(true)
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA)
                .item(ItemId::HELM_OF_THE_DOMINATOR)
                .item("item_ward_observer"),
            SeatSpec::dire(HeroId::AXE).at(arena_east(1200)),
        ])
        .build();
    sf.set_game_time(5 * 60 + 1);
    let (frog, fpos) = sf.spawn_camp_neutral(cm, NeutralKind::FrogletMage);
    sf.hero(cm).at(fpos + Vec2::from_ints(180, 0)).stop();
    sf.hero(cm)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, frog)
        .until_cast();
    sf.wait_until(secs(1.0), "Froglet dominated", |s| {
        s.unit_view(frog).owner == Some(SlotId(0))
    });
    sf.hero(cm)
        .use_item_on("item_ward_observer", fpos + Vec2::from_ints(120, 0))
        .until_cast();
    sf.wait_until(secs(0.5), "Observer Ward placed", |s| {
        s.view_of(cm)
            .units()
            .any(|u| u.team == Team::Radiant && u.kind == UnitKind::Ward)
    });
    let ward = sf.controlled_unit(cm, |u| u.team == Team::Radiant && u.kind == UnitKind::Ward);
    let bubble = NeutralAbility::WaterBubbleSmall.entry().def.id;
    sf.unit(frog)
        .try_cast_on(bubble, ward)
        .expect_rejected(RejectReason::WrongTargetKind);
    sf.advance(ms(700));
    assert!(
        !sf.unit_view(ward)
            .has_effect_from(Inflictor::Ability(bubble))
    );
}

// ===========================================================================
// S06 (9 witnesses)
// ===========================================================================

#[test]
fn s06_bane_enfeeble_lethal_brain_sap_replay_and_sd_disruption_menace() {
    // 1. Bane Enfeeble deals first 12 Pure damage on application.
    let (mut sb, [bane, axe]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA)
                .learn(Ab::ENFEEBLE, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(240)),
        ])
        .build();
    let m = sb.checkpoint();
    sb.hero(bane)
        .cast_on(Ab::ENFEEBLE, axe)
        .until_effect(axe, Ef::BANE_ENFEEBLE);
    assert_eq!(
        sb.events_for(bane)
            .since(m)
            .damaged(axe)
            .by(Inflictor::Ability(Ab::ENFEEBLE))
            .total(),
        12,
        "R1 Enfeeble deals 12 pure on application"
    );

    // 2. Lethal Brain Sap damage reported live and on death tick in victim's team replay.
    let (mut sl, [banel, axel]) = ScenarioBuilder::new()
        .arena_defaults()
        .with_replay_parity()
        .seats([
            SeatSpec::radiant(HeroId::BANE)
                .at(ARENA)
                .learn(Ab::BRAIN_SAP, 1),
            SeatSpec::dire(HeroId::AXE).at(arena_east(240)),
        ])
        .build();
    sl.hero(axel).set_pools(1, 100);
    let axe_id = sl.view(axel).id;
    let ml = sl.checkpoint();
    sl.hero(banel).cast_on(Ab::BRAIN_SAP, axel).until_cast();
    sl.wait_until(secs(1.0), "Brain Sap kills Axe", |s| {
        s.player(axel).deaths == 1
    });
    let live: Vec<i32> = sl
        .events_for(axel)
        .since(ml)
        .all()
        .filter_map(|e| match e.kind {
            EventKind::Damaged {
                target,
                kind: DamageKind::Pure,
                amount,
                inflictor: Some(Inflictor::Ability(Ab::BRAIN_SAP)),
                ..
            } if target == axe_id && amount > 0 => Some(amount),
            _ => None,
        })
        .collect();
    assert_eq!(live.len(), 1);
    let mut projector = TeamProjector::new(Team::Dire);
    let mut replay_axe = None;
    let mut replay_dmg = Vec::new();
    for rec in sl.replay_records() {
        match projector.project_record(&rec) {
            Some(ServerMsg::Snapshot { view }) => {
                replay_axe = view.player(SlotId(1)).and_then(|p| p.unit).or(replay_axe);
            }
            Some(ServerMsg::Events { events, .. })
                if events.iter().any(
                    |e| matches!(e, EventKind::Died { unit, .. } if Some(*unit) == replay_axe),
                ) =>
            {
                for e in events {
                    if let EventKind::Damaged {
                        target,
                        kind: DamageKind::Pure,
                        amount,
                        inflictor: Some(Inflictor::Ability(Ab::BRAIN_SAP)),
                        ..
                    } = e
                        && Some(target) == replay_axe
                        && amount > 0
                    {
                        replay_dmg.push(amount);
                    }
                }
            }
            _ => {}
        }
    }
    assert_eq!(
        replay_dmg, live,
        "Dire team replay preserves lethal Brain Sap damage on death tick"
    );

    // 3. Shadow Demon Disruption illusion applies Menace stack on its attack.
    let (mut sd, [demon, bane_d]) = ScenarioBuilder::new()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::SHADOW_DEMON)
                .at(ARENA)
                .learn(Ab::DISRUPTION, 1),
            SeatSpec::dire(HeroId::BANE).at(arena_east(2000)),
        ])
        .build();
    let caster_id = sd.view(demon).id;
    sd.hero(demon).cast_on(Ab::DISRUPTION, demon).until_cast();
    sd.wait_until(secs(4.0), "Disruption spawns 2 illusions", |s| {
        s.view_of(demon)
            .units()
            .filter(|u| u.hero == Some(HeroId::SHADOW_DEMON) && u.id != caster_id)
            .count()
            == 2
    });
    let ills = sd.controlled_units(demon, |u| {
        u.hero == Some(HeroId::SHADOW_DEMON) && u.id != caster_id
    });
    sd.hero(demon)
        .stun(demon, secs(3.0))
        .stun(ills[1], secs(3.0));
    sd.hero(bane_d).at(arena_east(240)).stop();
    let md = sd.checkpoint();
    sd.unit(ills[0]).attack(bane_d);
    let victim_id = sd.seen_hero(demon, bane_d).id;
    sd.wait_until(secs(3.0), "Disruption illusion damages Bane", |s| {
        s.events_for(demon).since(md).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged { source: Some(src), target, amount, .. }
                    if src == ills[0].id() && target == victim_id && amount > 0
            )
        })
    });
    assert_eq!(
        sd.view(bane_d).effect_stacks(Ef::SHADOW_DEMON_MENACE),
        Some(1)
    );
}

#[test]
fn s06_lone_druid_scepter_bear_storage_and_entangle_truesight_and_creeps() {
    let setup_ld_bear_scepter = || {
        let (mut s, [ld, bane]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::LONE_DRUID)
                    .at(ARENA)
                    .item("item_ultimate_scepter"),
                SeatSpec::dire(HeroId::BANE)
                    .at(arena_east(240))
                    .learn(Ab::BRAIN_SAP, 1),
            ])
            .build();
        s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
        s.wait_until(secs(1.0), "Spirit Bear summoned", |s| {
            s.view_of(ld).units().any(|u| u.kind == UnitKind::CreepHero)
        });
        let bear = s.controlled_unit(ld, |u| u.kind == UnitKind::CreepHero);
        s.hero(ld).put_item("item_ultimate_scepter", bear);
        (s, ld, bane, bear)
    };

    // 1, 2 & 3. Scepter given to Bear starts 6s cooldown; once ready, saves LD from lethal Brain Sap,
    //           stores LD hidden from enemy, Summon Lone Druid releases with full pools (100 mana, 120s CD).
    {
        let (mut s, ld, bane, bear) = setup_ld_bear_scepter();
        assert_duration_approx(
            s.unit_view(bear).item_cooldown("item_ultimate_scepter"),
            secs(6.0),
            ms(50),
            "Scepter given to Spirit Bear starts 6s cooldown",
        );
        s.advance(secs(6.1));
        s.hero(ld).set_pools(1, 1);
        let ld_id = s.view(ld).id;
        s.hero(bane).cast_on(Ab::BRAIN_SAP, ld).until_cast();
        s.advance(secs(1.0));
        assert_eq!(
            s.player(ld).deaths,
            0,
            "Bear Scepter stores LD on lethal damage"
        );
        assert!(
            s.try_seen_hero(bane, ld).is_none(),
            "stored LD hidden from enemy"
        );
        let bear_mana0 = s.unit_view(bear).mana;
        s.unit(bear).cast(Ab::SPIRIT_BEAR_SUMMON_DRUID).until_cast();
        s.wait_until(secs(1.0), "Spirit Bear releases LD", |s| {
            s.try_view(ld)
                .is_some_and(|u| u.hp == u.max_hp && u.mana == u.max_mana)
        });
        let restored = s.view(ld);
        assert_eq!(
            (restored.id, restored.hp, restored.mana),
            (ld_id, restored.max_hp, restored.max_mana)
        );
        assert_eq!(s.unit_view(bear).mana, bear_mana0 - 100);
        assert_duration_approx(
            s.unit_view(bear)
                .ability_cooldown_remaining(Ab::SPIRIT_BEAR_SUMMON_DRUID),
            secs(120.0),
            ms(200),
            "Summon Lone Druid cooldown is 120s",
        );
    }

    // 4. Killing Spirit Bear holding LD's spirit credits both LD death and Bane kill.
    {
        let (mut s, ld, bane, bear) = setup_ld_bear_scepter();
        s.advance(secs(6.1));
        s.hero(ld).set_pools(1, 1);
        s.hero(bane).cast_on(Ab::BRAIN_SAP, ld).until_cast();
        s.advance(secs(1.0));
        assert_eq!(s.player(ld).deaths, 0);
        s.hero(bane).destroy(bear);
        assert_eq!(s.player(ld).deaths, 1);
        assert_eq!(s.player(bane).kills, 1);
        assert!(s.try_unit_view(bear).is_none());
    }

    // 5. Lone Druid Entangle reveals Glimmered enemy.
    {
        let (mut se, [ld, bane]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(false)
            .seats([
                SeatSpec::radiant(HeroId::LONE_DRUID)
                    .at(ARENA)
                    .learn(Ab::LONE_DRUID_ENTANGLE, 1)
                    .scepter(),
                SeatSpec::dire(HeroId::BANE)
                    .at(arena_east(240))
                    .item(ItemId::GLIMMER_CAPE),
            ])
            .build();
        se.hero(ld)
            .cast_on(Ab::LONE_DRUID_ENTANGLE, arena_east(240))
            .until_effect(bane, Ef::LONE_DRUID_ENTANGLED);
        se.hero(bane)
            .use_item_on(ItemId::GLIMMER_CAPE, bane)
            .until_effect(bane, Ef::GLIMMER_CAPE_FADE);
        assert!(se.view(bane).has_status(StatusFlags::ROOTED));
        assert!(
            se.try_seen_hero(ld, bane).is_some(),
            "Entangle reveals Glimmered enemy"
        );
    }

    // 6. Lone Druid Entangle roots every enemy lane creep (>16) in its 350u radius.
    {
        let (mut sc, [ld, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .seats([
                SeatSpec::radiant(HeroId::LONE_DRUID)
                    .at(ARENA)
                    .learn(Ab::LONE_DRUID_ENTANGLE, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(2400)),
            ])
            .build();
        let center = arena_east(200);
        for _ in 0..8 {
            sc.create_creeps(ld, true, center);
        }
        sc.hero(ld)
            .cast_on(Ab::LONE_DRUID_ENTANGLE, center)
            .until_cast();
        sc.advance(ms(350));
        let inside: Vec<_> = sc
            .view_of(ld)
            .units()
            .filter(|u| {
                u.team == Team::Dire
                    && matches!(
                        u.kind,
                        UnitKind::CreepMelee | UnitKind::CreepFlagbearer | UnitKind::CreepRanged
                    )
                    && u.pos.within(center, rules::units(300))
            })
            .collect();
        assert!(inside.len() > 16);
        assert!(
            inside
                .iter()
                .all(|c| c.has_effect(Ef::LONE_DRUID_ENTANGLED))
        );
    }
}

// ===========================================================================
// S07 (7 behavioral witnesses; TCP lifecycle stays KEPT_INTERNAL)
// ===========================================================================

#[test]
fn s07_tusk_snowball_drinking_buddies_tag_team_wildkin_brick_shuriken_and_crush_puddle() {
    // 1. Tusk right-clicking ally during rolling Snowball boards ally; Drinking Buddies +30% MS.
    {
        let (mut s, [tusk, sven, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::TUSK)
                    .at(ARENA)
                    .learn(Ab::SNOWBALL, 1)
                    .shard(),
                SeatSpec::radiant(HeroId::SVEN).at(arena_east(120)),
                SeatSpec::dire(HeroId::AXE).at(arena_east(600)),
            ])
            .build();
        s.hero(tusk)
            .cast_on(Ab::SNOWBALL, axe)
            .until_effect(tusk, Ef::TUSK_SNOWBALL_MOVEMENT);
        let start = s.view(tusk).pos;
        s.hero(tusk).cast(Ab::LAUNCH_SNOWBALL).until_cast();
        s.wait_until(secs(0.5), "Snowball starts rolling", |s| {
            s.view(tusk).pos != start
        });
        assert!(!s.view(sven).has_effect(Ef::TUSK_SNOWBALL_MOVEMENT));
        let sven_id = s.seen_hero(tusk, sven).id;
        s.step_issued(
            tusk,
            &[IssuedOrder::hero(Order::Move {
                target: Target::Unit(sven_id),
            })],
        );
        assert!(
            s.view(sven).has_effect(Ef::TUSK_SNOWBALL_MOVEMENT),
            "right-click boards ally mid-roll"
        );
    }
    {
        let (mut s, [tusk, sven, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::TUSK).at(ARENA).shard(),
                SeatSpec::radiant(HeroId::SVEN).at(arena_east(140)),
                SeatSpec::dire(HeroId::AXE).at(arena_east(1000)),
            ])
            .build();
        let base_ms = s.view(sven).move_speed;
        s.hero(tusk)
            .cast_on(Ab::DRINKING_BUDDIES, sven)
            .until_effect(sven, Ef::TUSK_DRINKING_BUDDIES_BUFF);
        let expected = base_ms.mul_ratio(130, 100);
        assert!((s.view(sven).move_speed - expected).abs() <= Fixed::from_ratio(1, 100));
    }

    // 2. Tusk Tag Team does not proc on another hero's summoned wolf attack.
    {
        let (mut s, [tusk, lycan, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::TUSK)
                    .at(ARENA)
                    .learn(Ab::TAG_TEAM, 1),
                SeatSpec::radiant(HeroId::LYCAN)
                    .at(arena_east(220))
                    .learn(Ab::SUMMON_WOLVES, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(130)),
            ])
            .build();
        s.hero(lycan).cast(Ab::SUMMON_WOLVES).until_cast();
        s.wait_until(secs(1.0), "wolf spawns", |s| {
            s.view_of(lycan)
                .units()
                .any(|u| u.has_effect(Ef::LYCAN_WOLF))
        });
        let wolf = s.controlled_unit(lycan, |u| u.effects.iter().any(|e| e.id == Ef::LYCAN_WOLF));
        s.hero(tusk)
            .cast(Ab::TAG_TEAM)
            .until_effect(axe, Ef::TUSK_TAG_TEAM);
        let m = s.checkpoint();
        s.unit(wolf).attack(axe);
        s.advance(secs(2.2));
        let axe_id = s.seen_hero(lycan, axe).id;
        let hits: Vec<Option<Inflictor>> = s
            .events_for(lycan)
            .since(m)
            .all()
            .filter_map(|e| match e.kind {
                EventKind::Damaged {
                    source: Some(src),
                    target,
                    inflictor,
                    ..
                } if src == wolf.id() && target == axe_id => Some(inflictor),
                _ => None,
            })
            .collect();
        assert!(hits.contains(&None), "wolf landed ordinary hit");
        assert!(
            !hits.contains(&Some(Inflictor::Ability(Ab::TAG_TEAM))),
            "wolf does not proc Tag Team"
        );
    }

    // 3. Dominated Enraged Wildkin Hurricane pushes both allies and enemies 400u along cast vector.
    for push_enemy in [false, true] {
        let (mut sw, [axe, sven]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(true)
            .with_spectator()
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA),
                SeatSpec::dire(HeroId::SVEN).at(arena_east(800)),
            ])
            .build();
        let wildkin = dominate_camp_neutral(&mut sw, axe, NeutralKind::EnragedWildkin, Some(ARENA));
        let target_seat = if push_enemy { sven } else { axe };
        sw.hero(target_seat).at(arena_east(180)).stop();
        let start = sw.view(target_seat).pos;
        let target_id = sw.seen_hero(axe, target_seat).id;
        let end = start + Vec2::from_ints(0, 400);
        sw.unit(wildkin)
            .cast_on(
                NeutralAbility::Hurricane.id(),
                Target::VectorUnit {
                    unit: target_id,
                    end,
                },
            )
            .until_cast();
        sw.advance(secs(2.0));
        let disp = sw.view(target_seat).pos - start;
        assert!(
            disp.within(Vec2::from_ints(0, 400), Fixed::from_ratio(1, 100)),
            "Hurricane pushes target 400u north (enemy={push_enemy}, disp={disp:?})"
        );
    }

    // 4. Brick drains Marci's shared Bodyguard barrier (180) before dealing 150 physical damage.
    {
        let brick = item_by_key("item_brick").expect("brick");
        let key = master_key_for_neutral(0, HeroId::AXE, 7, 2, brick, None, false);
        let (mut sb, [axe, marci, sven]) = ScenarioBuilder::new()
            .arena_defaults()
            .neutral_items(true)
            .master_key(key)
            .seats([
                SeatSpec::radiant(HeroId::AXE).at(ARENA),
                SeatSpec::dire(HeroId::MARCI)
                    .at(arena_east(340))
                    .level(3)
                    .learn(Ab::MARCI_BODYGUARD, 2),
                SeatSpec::dire(HeroId::SVEN).at(arena_east(250)),
            ])
            .build();
        sb.hero(axe).craft_neutral_item(2, brick, None, false);
        sb.hero(marci)
            .cast_on(Ab::MARCI_BODYGUARD, sven)
            .until_effect(sven, Ef::MARCI_BODYGUARD_BARRIER);
        let armor = f64::from(sb.view(sven).armor.to_f32());
        let mb = sb.checkpoint();
        sb.hero(axe).use_neutral_on(sven).until_cast();
        sb.advance(secs(1.0));
        let dmg = sb
            .events_for(sven)
            .since(mb)
            .damaged(sven)
            .by(Inflictor::Item(brick))
            .total();
        let expected = (150.0 / (1.0 + 0.06 * armor)).ceil() as i32;
        assert_eq!(
            dmg, expected,
            "Brick drains 180 shared barrier before 150 physical damage"
        );
    }

    // 5. Bounty Hunter Shuriken Toss is projected as in-flight missile; Slardar Crush publishes 325u puddle ground zone.
    {
        let (mut sbh, [bh, axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::BOUNTY_HUNTER)
                    .at(ARENA)
                    .learn(Ab::SHURIKEN_TOSS, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(340)),
            ])
            .build();
        let shuriken = Some(Inflictor::Ability(Ab::SHURIKEN_TOSS));
        let mbh = sbh.checkpoint();
        sbh.hero(bh).cast_on(Ab::SHURIKEN_TOSS, axe);
        let saw_missile = std::cell::Cell::new(false);
        sbh.wait_until(secs(1.2), "Shuriken flies and damages Axe", |s| {
            if s.view_of(bh)
                .projectiles
                .iter()
                .any(|p| p.inflictor == shuriken)
            {
                saw_missile.set(true);
            }
            s.events_for(bh)
                .since(mbh)
                .damaged(axe)
                .by(Inflictor::Ability(Ab::SHURIKEN_TOSS))
                .any()
        });
        assert!(saw_missile.get(), "Shuriken Toss missile visible in flight");
    }
    {
        let (mut ssl, [slardar, _axe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(HeroId::SLARDAR)
                    .at(ARENA)
                    .learn(Ab::SLITHEREEN_CRUSH, 1),
                SeatSpec::dire(HeroId::AXE).at(arena_east(1000)),
            ])
            .build();
        let center = ssl.view(slardar).pos;
        assert!(
            !ssl.view(slardar)
                .has_effect(Ef::SLARDAR_SEABORN_SENTINEL_RIVER)
        );
        ssl.hero(slardar)
            .cast(Ab::SLITHEREEN_CRUSH)
            .until_effect(slardar, Ef::SLARDAR_SEABORN_SENTINEL_RIVER);
        let sv = ssl.view_of(slardar);
        let puddles: Vec<_> = sv
            .ground_zones
            .iter()
            .filter(|z| z.ability == Ab::SLITHEREEN_CRUSH && z.team == Team::Radiant)
            .collect();
        assert!(
            matches!(puddles.as_slice(), [p] if p.center == center && p.radius == 325 && p.remaining_ticks > 0),
            "Crush publishes active 325u puddle ground zone: {puddles:?}"
        );
    }
}
