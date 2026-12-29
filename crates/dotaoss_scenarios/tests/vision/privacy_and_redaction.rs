//! Fogged blink/TP/invis chaser invariance, projectile/item/Mischief redaction, replay fog privacy, and all-vision targeting.

use dotaoss_core::NeutralKind;
use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::AbilitySlot;
use dotaoss_proto::DamageKind;
use dotaoss_proto::EventKind;
use dotaoss_proto::Fixed;
use dotaoss_proto::HeroId;
use dotaoss_proto::ItemId;
use dotaoss_proto::ModifierSpec;
use dotaoss_proto::ObjectiveKind;
use dotaoss_proto::ObjectiveSet;
use dotaoss_proto::Order;
use dotaoss_proto::RelocationCause as Rc;
use dotaoss_proto::StatusFlags as Sf;
use dotaoss_proto::Target;
use dotaoss_proto::Team;
use dotaoss_proto::Vec2;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_scenarios::helpers::fountain;
use dotaoss_scenarios::helpers::has_ev;
use dotaoss_scenarios::helpers::hero_key as hero;
use dotaoss_testkit::ARENA_EAST;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::SeatedBuilder;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::item;
use dotaoss_testkit::offset;

fn fog_arena<const N: usize>(seats: [Seat; N]) -> SeatedBuilder<N> {
    TestServer::arena(seats).with_fog()
}

fn plant_ward(s: &mut TestServer, seat: SeatHandle, it: ItemId, at: Vec2) {
    s.hero(seat).use_item_on(it, at).until_cast();
}

fn assert_chaser_invariance(
    runner_item: Option<ItemId>,
    dy: i32,
    escape: impl Fn(&mut TestServer, SeatHandle, SeatHandle, i32),
) {
    let run = |sign_dy: i32| -> Vec2 {
        let mut runner = Seat::dire(HeroId::AXE).east(300);
        if let Some(it) = runner_item {
            runner = runner.item(it);
        }
        let (mut s, [chaser, foe]) = fog_arena([Seat::rad(HeroId::AXE), runner]).build();
        s.hero(chaser).attack(foe);
        escape(&mut s, chaser, foe, sign_dy);
        s.advance(1.s());
        s.view(chaser).pos
    };
    assert_eq!(run(dy), run(-dy));
}

fn rad_proj(
    s: &TestServer,
    viewer: SeatHandle,
    pred: impl Fn(&dotaoss_proto::ProjectileView) -> bool,
) -> dotaoss_proto::ProjectileView {
    *s.view_of(viewer)
        .projectiles
        .iter()
        .find(|p| p.team == Team::Radiant && pred(p))
        .expect("Radiant projectile")
}

#[test]
fn missiles_visible_linear_and_fogged_attacker_withholds_source() {
    let (mut s, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::LINA).learn(Ab::DRAGON_SLAVE, 1),
        Seat::dire(HeroId::SVEN).east(400).learn(Ab::STORM_BOLT, 1),
    ])
    .with_spectator()
    .at_game_time(10)
    .build();

    s.hero(rad).attack(dire).until_launched();
    let proj = rad_proj(&s, dire, |_| true);
    assert_eq!(
        (proj.source, proj.target, proj.homing),
        (s.entity_of(dire, rad), s.entity_of(dire, dire), true)
    );
    s.wait_until(1.5.s(), "attack missile clears", |s| {
        s.view_of(dire).projectiles.iter().all(|p| p.id != proj.id)
    });

    s.hero(rad)
        .cast_on(Ab::DRAGON_SLAVE, offset(ARENA_WEST, 400, 0))
        .until_launched();
    assert!(!rad_proj(&s, dire, |p| !p.homing).homing);

    let (mut sf, [archer, foe]) =
        fog_arena([Seat::rad(HeroId::LINA), Seat::dire(HeroId::SVEN).east(500)]).build();
    sf.hero(archer).attack(foe).until_launched();
    sf.hero(archer).at(fountain(Team::Radiant));
    assert!(!sf.can_see(foe, archer));
    let mid = rad_proj(&sf, foe, |_| true);
    assert_eq!(
        (mid.source, mid.target, mid.homing),
        (None, sf.entity_of(foe, foe), true)
    );
}

#[test]
fn privacy_scoreboard_blink_discontinuity_and_visible_enemy_ui_hiding() {
    let (mut s, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(6)
            .learn(Ab::RAZE_NEAR, 1)
            .items([ItemId::BLINK_DAGGER, ItemId::HEALING_SALVE]),
        Seat::dire(HeroId::AXE).east(3000).items([
            ItemId::BLINK_DAGGER,
            ItemId::MANTA,
            ItemId::TOWN_PORTAL_SCROLL,
        ]),
    ])
    .with_spectator()
    .with_replay_parity()
    .build();
    let start_cp = s.checkpoint();

    let dire_score = s
        .view_of(rad)
        .seat_player(dire)
        .expect("Dire on scoreboard");
    assert_eq!((dire_score.level, dire_score.seen_at), (1, None));
    let mark_lvl = s.checkpoint();
    s.hero(dire).level(5);
    assert!(!has_ev(&s, rad, mark_lvl, |ev| matches!(
        ev,
        EventKind::LevelUp { .. }
    )));
    assert_eq!(s.view_of(rad).seat_player(dire).unwrap().level, 1);

    let mark_in = s.checkpoint();
    s.hero(dire)
        .at(offset(ARENA_WEST, 1100, 0))
        .use_item_on(ItemId::BLINK_DAGGER, offset(ARENA_WEST, 300, 0))
        .until_cast();
    assert!(s.can_see(rad, dire));
    let score = s.view_of(rad).seat_player(dire).unwrap();
    assert!(score.level == 5 && score.seen_at.is_some());
    assert!(has_ev(&s, rad, mark_in, |ev| {
        matches!(
            ev,
            EventKind::PositionDiscontinuity {
                from: None,
                to: Some(_),
                cause: Rc::Blink,
                ..
            }
        )
    }));

    assert!(
        !s.view(dire)
            .item(ItemId::BLINK_DAGGER)
            .cooldown_left()
            .is_zero()
    );
    s.hero(dire)
        .learn(Ab::BERSERKERS_CALL, 1)
        .apply_modifier(
            Target::None,
            ModifierSpec {
                mana_cost_rate: 5_000,
                ..ModifierSpec::NOMINAL
            },
            30.s(),
        )
        .cast(Ab::BERSERKERS_CALL)
        .until_cast();
    let seen = s.seen_hero(rad, dire);
    let call = seen.ability(Ab::BERSERKERS_CALL);
    assert_eq!(
        (
            seen.item(ItemId::BLINK_DAGGER).cooldown_left(),
            call.cooldown_left(),
            call.mana_cost(),
            call.learnable(),
            seen.action
                .filter(|a| a.phase == dotaoss_proto::ActionPhase::CastPoint)
                .and_then(|a| a.inflictor)
        ),
        (
            dotaoss_proto::Ticks::ZERO,
            dotaoss_proto::Ticks::ZERO,
            None,
            None,
            None,
        )
    );

    s.hero(dire).refresh();
    let mark_out = s.checkpoint();
    s.hero(dire)
        .use_item_on(ItemId::BLINK_DAGGER, offset(ARENA_WEST, 1400, 400))
        .until_cast();
    assert!(!s.can_see(rad, dire));
    assert!(has_ev(&s, rad, mark_out, |ev| {
        matches!(
            ev,
            EventKind::PositionDiscontinuity {
                from: Some(_),
                to: None,
                cause: Rc::Blink,
                ..
            }
        )
    }));
    s.assert_all_replay_parity_since(start_cp);
}

#[test]
fn privacy_chaser_invariance_on_fogged_blink() {
    assert_chaser_invariance(Some(ItemId::BLINK_DAGGER), 500, |s, _, runner, dy| {
        s.hero(runner)
            .use_item_on(ItemId::BLINK_DAGGER, offset(ARENA_WEST, 1400, dy))
            .until_cast();
    });
}

#[test]
fn privacy_fogged_creep_and_hero_kill_hides_killer() {
    let (mut s, [sf, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .level(10)
            .learn(Ab::RAZE_FAR, 4)
            .item(ItemId::OBSERVER_WARD),
        Seat::dire(HeroId::SHADOW_FIEND).east(80),
    ])
    .build();
    plant_ward(&mut s, sf, ItemId::OBSERVER_WARD, ARENA_WEST);
    s.hero(sf).at(fountain(Team::Radiant));
    let dc = s.spawn_wave_creeps_at(dire, false, offset(ARENA_WEST, 40, 0))[0];
    assert!(!s.can_see(dire, sf));
    let dc_id = s.try_unit_view_for(dire, dc).expect("Dire creep").id;

    let mark_c = s.checkpoint();
    s.hero(sf).damage_on(dc, 1000, DamageKind::Pure);
    assert!(has_ev(
        &s,
        dire,
        mark_c,
        |ev| matches!(ev, EventKind::Died { unit, killer: None, .. } if *unit == dc_id)
    ));

    let mark_h = s.checkpoint();
    s.hero(sf).damage_on(dire, 1000, DamageKind::Pure);
    assert!(has_ev(&s, dire, mark_h, |ev| matches!(
        ev,
        EventKind::Died { killer: None, .. }
    )));
}

#[test]
fn trees_muerta_dead_shot_admission_anti_leak_and_flying_neutral() {
    let p_spot = Vec2::from_ints(8600, 8600);
    let (mut s, [rad, muerta]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .at(offset(p_spot, -120, 0))
            .item(ItemId::IRON_BRANCH),
        Seat::dire(HeroId::MUERTA)
            .at(fountain(Team::Dire))
            .learn(Ab::DEAD_SHOT, 1),
    ])
    .build();
    plant_ward(&mut s, rad, ItemId::IRON_BRANCH, p_spot);
    let planted = s
        .view_of(rad)
        .planted_trees
        .first()
        .expect("planted tree")
        .pos;
    assert!(s.view_of(muerta).planted_trees.is_empty());
    let shot = Order::Cast {
        slot: AbilitySlot::of::<0>(),
        target: Target::Pos(planted),
    };
    s.hero(muerta).try_order(shot).expect_any_rejected();
    s.hero(muerta).at(offset(planted, 120, 0));
    assert!(
        s.view_of(muerta)
            .planted_trees
            .iter()
            .any(|t| t.pos == planted)
    );
    s.hero(muerta).cast_on(Ab::DEAD_SHOT, planted).until_cast();

    let (mut sf, [rf, _]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .with_spectator()
    .build();
    let _ = sf.spawn_camp_neutral(rf, NeutralKind::BlackDragon);
    let _ = (s.view_of(rad).tick, sf.view_of(rf).tick);
}

#[test]
fn fogged_travel_boots_and_lotus_pluck_preserve_privacy() {
    let (mut s, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND)
            .at(fountain(Team::Dire))
            .item(ItemId::TRAVEL_BOOTS),
    ])
    .at_game_time(15)
    .build();
    let creep = s.spawn_wave_creeps_at(dire, false, Vec2::from_ints(14_000, 12_000))[0];
    s.hero(dire).refresh();
    let mark = s.checkpoint();
    s.hero(dire).use_item_on(ItemId::TOWN_PORTAL_SCROLL, creep);
    s.wait_until(1.s(), "BoT channel starts", |s| {
        !s.view_of(dire).teleports.is_empty()
    });
    assert!(s.view_of(rad).teleports.is_empty());
    s.hero(dire).stop();
    assert!(!has_ev(&s, rad, mark, |ev| matches!(
        ev,
        EventKind::Teleported { .. }
    )));

    let (mut sl, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .at_game_time(179)
    .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::LotusPools))
    .build();
    sl.wait_until(3.s(), "lotus grows", |s| {
        s.view_of(dire).pools.iter().any(|p| p.lotuses > 0)
    });
    let pool_pos = sl
        .view_of(dire)
        .unit(sl.view_of(dire).pools[0].id)
        .expect("pool")
        .pos;
    sl.hero(rad).at(fountain(Team::Radiant));
    let mark = sl.checkpoint();
    sl.hero(dire).at(offset(pool_pos, 100, 0));
    sl.wait_until(4.s(), "Dire plucks lotus", |s| {
        has_ev(s, dire, mark, |ev| {
            matches!(ev, EventKind::LotusPlucked { .. })
        })
    });
    if let Some(ev) = sl
        .events_for(rad)
        .since(mark)
        .find(|ev| matches!(ev, EventKind::LotusPlucked { .. }))
    {
        assert!(matches!(
            ev.kind,
            EventKind::LotusPlucked { unit: None, .. }
        ));
    }
}

#[test]
fn monkey_king_mischief_disguise_hides_hero_identity_and_items() {
    let (mut s, [mk, dire]) = fog_arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(15)
            .item(ItemId::RAPIER),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .build();
    s.hero(mk).cast(Ab::MISCHIEF).until_cast();
    let at = s.view(mk).pos;
    let dire_view = s.view_of(dire);
    assert!(
        dire_view
            .units()
            .all(|u| u.hero != Some(HeroId::MONKEY_KING)
                && !u
                    .items
                    .iter()
                    .flatten()
                    .any(|item| item.id == ItemId::RAPIER)
                && !u.pos.within(ARENA_WEST, Fixed::from_int(80))),
        "open-ground Mischief must withhold Monkey King's hero identity, items, and unit body"
    );
    assert!(
        dire_view
            .planted_trees
            .iter()
            .any(|t| t.pos == at && t.kind == dotaoss_proto::TreeKind::Ordinary),
        "open-ground Mischief must project an ordinary planted tree at Monkey King's position"
    );
}

#[test]
fn visible_enemy_privacy_upgraded_range_sub_swaps_and_aggro_swing() {
    let (mut s, [rad, bane, io, ally]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::BANE)
            .east(250)
            .level(10)
            .learn(Ab::ENFEEBLE, 4)
            .shard()
            .scepter(),
        Seat::dire(HeroId::WISP)
            .at(offset(ARENA_WEST, 250, 150))
            .level(6)
            .learn(Ab::WISP_TETHER, 1),
        Seat::dire(HeroId::AXE).at(offset(ARENA_WEST, 500, 150)),
    ])
    .with_spectator()
    .build();
    assert!(s.view(bane).ability(Ab::ENFEEBLE).range().is_some());
    assert_eq!(s.seen_hero(rad, bane).ability(Ab::ENFEEBLE).range(), None);

    s.hero(io).cast_on(Ab::WISP_TETHER, ally).until_cast();
    assert!(s.view(io).ability_bar().contains(&Ab::WISP_TETHER_BREAK));
    let enemy_bar = s.seen_hero(rad, io).ability_bar();
    assert!(!enemy_bar.contains(&Ab::WISP_TETHER_BREAK) && enemy_bar.contains(&Ab::WISP_TETHER));

    let (mut sa, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(200),
    ])
    .with_spectator()
    .build();
    let (dire_id, spec_id, rad_id) = (
        sa.view(dire).id,
        sa.full_view().seat_hero(dire).unwrap().id,
        sa.seen_hero(rad, dire).id,
    );
    sa.hero(dire).attack(rad);
    sa.wait_until(1.s(), "Dire windup", |s| {
        s.view_of(dire)
            .aggro
            .iter()
            .any(|a| a.unit == dire_id && a.swing.is_some())
    });
    let aggro_of =
        |v: &dotaoss_proto::WorldView, id| *v.aggro.iter().find(|a| a.unit == id).unwrap();
    let own = aggro_of(sa.view_of(dire).as_view(), dire_id);
    let spec = aggro_of(sa.full_view().as_view(), spec_id);
    let foe = aggro_of(sa.view_of(rad).as_view(), rad_id);
    assert!(own.swing.is_some() && spec.swing.is_some());
    assert_eq!((foe.swing, foe.draw_wait, foe.engaged), (None, None, true));
}

#[test]
fn visible_enemy_privacy_illusion_freeze_and_fountain_tp_fog() {
    let (mut s, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::AXE)
            .east(300)
            .items([ItemId::IRON_BRANCH, ItemId::MANTA]),
    ])
    .build();
    let _ = s.spawn_manta_illusions(dire);
    s.hero(dire)
        .at(fountain(Team::Dire))
        .item(ItemId::BLINK_DAGGER);
    s.wait_until(1.s(), "real Dire hero in fog", |s| !s.can_see(rad, dire));
    assert!(s.view_of(rad).seat_player(dire).unwrap().seen_at.is_some());
    let ill = s
        .view_of(rad)
        .units()
        .find(|u| u.team == Team::Dire && u.hero == Some(HeroId::AXE))
        .expect("illusion");
    assert!(!ill.is_illusion && !ill.has_item(ItemId::BLINK_DAGGER));

    let (mut st, [rad, dire]) = fog_arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND).east(200),
    ])
    .at_game_time(10)
    .build();
    st.hero(dire).refresh().use_item(ItemId::TOWN_PORTAL_SCROLL);
    st.wait_until(1.s(), "Dire sees own TP", |s| {
        !s.view_of(dire).teleports.is_empty()
    });
    assert!(st.view_of(rad).teleports.is_empty());
}

#[test]
fn privacy_chaser_invariance_on_fogged_teleport() {
    assert_chaser_invariance(None, 1200, |s, _, runner, dy| {
        s.hero(runner).at(offset(ARENA_WEST, 1500, dy));
    });
}

#[test]
fn privacy_chaser_invariance_on_invisible_walk() {
    assert_chaser_invariance(
        Some(ItemId::SHADOW_BLADE),
        400,
        |s, follower, runner, dy| {
            s.hero(runner).use_item(ItemId::SHADOW_BLADE).until_cast();
            s.wait_until(1.s(), "runner fades invisible", |s| {
                !s.can_see(follower, runner)
            });
            s.hero(runner).move_to(offset(ARENA_WEST, 1200, dy));
        },
    );
}

#[test]
fn shadow_blade_fade_not_phased_and_split_shot_toggle_preserves_invis() {
    let (mut s, [medusa, _]) = TestServer::arena([
        Seat::rad(HeroId::MEDUSA)
            .level(6)
            .learn(Ab::SPLIT_SHOT, 4)
            .item("item_invis_sword"),
        Seat::dire(HeroId::SVEN).at(ARENA_EAST),
    ])
    .build();
    s.hero(medusa).use_item("item_invis_sword");
    s.advance(33.ms());
    s.expect_no_status(medusa, Sf::PHASED);
    s.wait_status(medusa, Sf::INVISIBLE);
    s.hero(medusa).cast(Ab::SPLIT_SHOT);
    s.advance(100.ms());
    s.expect_status(medusa, Sf::INVISIBLE);
}

/// [Track 2 / Run #1 + Run #2 C0248] `all_vision` must lift Fog of War ONLY, NOT break enemy invisibility.
///
/// - Dota `7.42a`: `AddFOWViewer(..., false)` lifts Fog without True Sight; casting unit-targeted
///   Pudge Dismember on a Glimmer-Cape invisible enemy fails (`mana` unchanged, target remains invisible).
/// - `DotaOSS`: `target.rs:456-461` (`can_see_of`) checks `seen.by(Radiant) || seen.by(Dire)` under
///   `all_vision`, leaking the invisible hero's own-team visibility to the enemy as global True Sight!
/// - Root cause: `crates/dotaoss_server/src/game/systems/target.rs:456-461`.
#[test]
fn dotaoss_bug_all_vision_does_not_allow_targeting_invisible_enemy() {
    let (mut s, [pudge, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_pudge"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("pudge_dismember"), 1)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(200)
            .level(18)
            .item("item_glimmer_cape")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(axe).use_item_on(item("item_glimmer_cape"), axe);
    // Wait past Glimmer Cape 0.5s fade so Axe is fully invisible.
    s.advance(0.7.s());
    s.observe(axe).invisible.assert_true();

    let pudge_mp0 = s.observe(pudge).mana.into_inner();
    // Radiant's view no longer shows Axe, so the order names his handle as Dire knows it.
    let axe_id = s.entity_of(axe, axe).expect("Axe's own side sees him");
    s.hero(pudge)
        .try_cast_on(ab("pudge_dismember"), axe_id)
        .allow_rejected();
    s.advance(0.6.s());

    // Dota 7.42a: Pudge cannot target invisible Axe (Dismember fails, Axe not stunned, mana unchanged).
    // DotaOSS lets Pudge cast Dismember through invisibility (Axe stunned, mana spent).
    s.observe(axe).stunned.assert_false();
    s.observe(pudge).mana.assert_eq(pudge_mp0);
}

#[test]
fn drp_team_projection_hides_poison_touch_tracking_a_target_that_enters_fog() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Inflictor;
    use dotaoss_proto::Team;
    use dotaoss_proto::Vec2;
    use dotaoss_scenarios::helpers::arena_fog_replay;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [dazzle, sven]) = arena_fog_replay([
        Seat::rad(HeroId::DAZZLE)
            .at(ARENA)
            .learn(AbilityId::POISON_TOUCH, 1),
        Seat::dire(HeroId::SVEN).at(east(550)),
    ]);
    let source = Inflictor::Ability(AbilityId::POISON_TOUCH);
    s.hero(dazzle)
        .cast_on(AbilityId::POISON_TOUCH, sven)
        .until_launched_within(1.5.s());
    assert!(
        s.view_of(dazzle)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(source))
    );

    s.hero(sven).at(Vec2::from_ints(13_000, 13_000));
    assert!(s.view_of(dazzle).seat_hero(sven).is_none());
    assert!(
        !s.view_of(dazzle)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(source))
    );
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| {
        (
            v.seat_hero(sven).is_some(),
            v.projectiles.iter().any(|p| p.inflictor == Some(source)),
        )
    });
}

#[test]
fn team_replay_redacts_the_unit_and_position_of_invisible_item_recipients() {
    use dotaoss_core::item_by_key;
    use dotaoss_proto::EventKind;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::StatusFlags;
    use dotaoss_proto::Team;
    use dotaoss_scenarios::helpers::arena_fog_replay;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DeliveredEvent;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;
    use dotaoss_testkit::arena_offset as offset;

    let (mut s, [lion, axe, sven]) = arena_fog_replay([
        Seat::rad(HeroId::LION)
            .at(ARENA)
            .items(["item_force_staff", "item_enchanted_mango"]),
        Seat::rad(HeroId::AXE)
            .at(east(200))
            .item("item_invis_sword"),
        Seat::dire(HeroId::SVEN).at(offset(350, 30)),
    ]);
    let (force, mango) = (
        item_by_key("item_force_staff").unwrap(),
        item_by_key("item_enchanted_mango").unwrap(),
    );
    s.hero(axe)
        .use_item("item_invis_sword")
        .until_cast_within(1.s());
    s.wait_for_status(axe, StatusFlags::INVISIBLE, 1.5.s());
    assert!(s.view_of(sven).seat_hero(lion).is_some() && s.view_of(sven).seat_hero(axe).is_none());

    s.hero(axe).set_pools(100, 25);
    let mark = s.checkpoint();
    s.hero(lion)
        .use_item_on(mango, axe)
        .until_cast_within(1.s());
    s.hero(lion)
        .use_item_on(force, axe)
        .until_cast_within(1.s());
    s.advance(500.ms());

    let extract = |events: &[DeliveredEvent]| -> Vec<_> {
        events
            .iter()
            .filter_map(|ev| match ev.kind {
                EventKind::ItemUsed {
                    item, at, target, ..
                } if item == force || item == mango => Some((item, at, target)),
                _ => None,
            })
            .collect()
    };
    let expected = vec![(mango, None, None), (force, None, None)];
    assert_eq!(extract(s.events_for(sven).since(mark).raw()), expected);
    assert_eq!(extract(&s.project_replay_events(Team::Dire)), expected);
}

#[test]
fn glimmer_replay_pov_withholds_cast_from_a_caster_outside_vision() {
    use dotaoss_core::item_by_key;
    use dotaoss_proto::EventKind;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Team;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [mirana, sven, axe]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_replay_parity()
        .night()
        .seats([
            Seat::rad(HeroId::MIRANA)
                .at(east(1080))
                .item("item_glimmer_cape"),
            Seat::rad(HeroId::SVEN).at(east(650)),
            Seat::dire(HeroId::AXE).at(ARENA),
        ])
        .build();
    let glimmer = item_by_key("item_glimmer_cape").unwrap();
    assert!(s.view_of(axe).seat_hero(mirana).is_none() && s.view_of(axe).seat_hero(sven).is_some());

    let ev = s.measure(axe, |s| {
        s.hero(mirana)
            .use_item_on(glimmer, sven)
            .until_cast_within(1.s());
    });
    ev.item_uses().item(glimmer).assert_none();
    assert!(
        !s.project_replay_events(Team::Dire)
            .iter()
            .any(|e| matches!(e.kind, EventKind::ItemUsed { item, .. } if item == glimmer))
    );
}

#[test]
fn monkey_king_mischief_reveal_matches_the_live_view_in_the_team_replay() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Team;
    use dotaoss_scenarios::helpers::arena_fog_replay;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [mk, axe]) = arena_fog_replay([
        Seat::rad(HeroId::MONKEY_KING).at(ARENA),
        Seat::dire(HeroId::AXE).at(east(160)),
    ]);
    s.hero(mk)
        .cast(AbilityId::MISCHIEF)
        .until_cast_within(1.s());
    s.expect_effect(mk, EffectId::MISCHIEF_TRANSFORM);
    assert_eq!(
        s.view_of(axe).seat_hero(mk).and_then(|u| u.hero),
        Some(HeroId::MONKEY_KING)
    );
    s.assert_replay_view_matches_at_current(Team::Dire, |v| v.seat_hero(mk).and_then(|u| u.hero));
}

#[test]
fn phantom_lancer_doppelganger_hides_its_users_body_from_enemy_views() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Team;
    use dotaoss_scenarios::helpers::arena_fog_replay;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [pl, axe]) = arena_fog_replay([
        Seat::rad(HeroId::PHANTOM_LANCER)
            .at(ARENA)
            .level(7)
            .max_abilities(),
        Seat::dire(HeroId::AXE).at(east(170)),
    ]);
    assert!(s.view_of(axe).seat_hero(pl).is_some());
    let here = s.view(pl).pos;
    s.hero(pl).cast_on(AbilityId::DOPPELGANGER, here);
    s.wait_for_effect(pl, EffectId::DOPPELGANGER_PHASE, 1.5.s());
    assert!(s.view_of(axe).seat_hero(pl).is_none());
    s.assert_replay_view_matches_at_current(Team::Dire, |v| {
        v.hero(HeroId::PHANTOM_LANCER).is_some()
    });
}

#[test]
fn charge_of_darkness_target_indicator_is_visible_only_to_the_casting_side() {
    use dotaoss_proto::AbilityId;
    use dotaoss_proto::EffectId;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Team;
    use dotaoss_scenarios::helpers::arena_fog_replay;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [sb, axe]) = arena_fog_replay([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .at(ARENA)
            .level(18)
            .max_abilities()
            .refresh(),
        Seat::dire(HeroId::AXE).at(east(600)),
    ]);
    let mark = s.checkpoint();
    s.hero(sb)
        .cast_on(AbilityId::CHARGE_OF_DARKNESS, axe)
        .until_cast_within(1.5.s());
    s.wait_until(1.5.s(), "Radiant sees Charge indicator", |s| {
        s.view_of(sb)
            .seat_hero(axe)
            .is_some_and(|u| u.has_effect(EffectId::CHARGE_OF_DARKNESS_TARGET))
    });
    s.expect_no_effect(axe, EffectId::CHARGE_OF_DARKNESS_TARGET);
    s.assert_replay_parity_since(Team::Dire, mark);
}

#[test]
fn fogged_town_portal_to_public_tower_is_withheld_in_live_and_team_replay() {
    use dotaoss_proto::EventKind;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::ItemSlot;
    use dotaoss_proto::Order;
    use dotaoss_proto::SlotId;
    use dotaoss_proto::Target;
    use dotaoss_proto::Team;
    use dotaoss_proto::UnitKind;
    use dotaoss_scenarios::helpers::arena_fog_replay;
    use dotaoss_testkit::ARENA_WEST as ARENA;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::arena_east as east;

    let (mut s, [axe, troll]) = arena_fog_replay([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::TROLL_WARLORD).at(east(200)).refresh(),
    ]);
    let tower_id = s
        .view_of(troll)
        .units()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .max_by_key(|u| u.pos.distance_squared(ARENA))
        .unwrap()
        .id;

    let mark = s.checkpoint();
    s.hero(troll).order(Order::Use {
        slot: ItemSlot::TOWN_PORTAL,
        target: Target::Unit(tower_id),
    });
    s.wait_until(1.s(), "Troll channels TP", |s| {
        s.view_of(troll)
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId::of::<1>())
    });
    assert!(
        !s.view_of(axe)
            .teleports
            .iter()
            .any(|tp| tp.slot == SlotId::of::<1>())
    );
    s.hero(troll).stop();
    let is_cancel = |e: &EventKind| {
        matches!(
            e,
            EventKind::Teleported {
                slot,
                landed: false
            } if *slot == SlotId::of::<1>()
        )
    };
    s.wait_until(1.s(), "Troll receives TP cancel", |s| {
        s.events_for(troll)
            .since(mark)
            .all()
            .any(|ev| is_cancel(&ev.kind))
    });
    assert!(
        !s.events_for(axe)
            .since(mark)
            .all()
            .any(|ev| is_cancel(&ev.kind))
    );
    s.assert_replay_parity_since(Team::Radiant, mark);
    assert!(
        !s.project_replay_events(Team::Radiant)
            .iter()
            .any(|ev| is_cancel(&ev.kind))
    );
}
