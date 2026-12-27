//! Self-tests for the unified causal, protocol-only `dotaoss_testkit` contract:
//! static boundary guards, causal waits, happens-before ordering, `IntoTalent`, `Duration`
//! staging, replay parity, wire order-legality parity, neutral crafting, and builder guards.

use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::ServerKits as _;
use dotaoss_scenarios::neutral_duel;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dotaoss_client_sdk::IssuedOrder;
use dotaoss_core::admission::Verdict;
use dotaoss_core::{NeutralKind, Talent, item_by_key};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Cheat, ControlKind, CreepTier, DamageKind, DemoUnit, EffectId,
    EntityId, EventKind, Fixed, GroundZoneView, HeroId, Inflictor, ItemId, ModifierSpec, Order,
    RejectReason, RuneKind, SlotId, StatusFlags, TalentSlot, Target, Team, Vec2,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, CausalEvent, DurationExt, EconomyEvent, Seat, SeatSpec, SpawnCategory,
    SpawnModifier, SpawnSelector, TestServer, neutral_tier_of, without_handles,
};

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display())) {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn static_contract_guard_forbids_server_internals_and_raw_tick_public_api() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("crates/dotaoss_scenarios -> workspace root");

    // 1. dotaoss_scenarios/Cargo.toml must have ZERO dotaoss_server dependency.
    let e2e_manifest = fs::read_to_string(manifest_dir.join("Cargo.toml"))
        .expect("read crates/dotaoss_scenarios/Cargo.toml");
    assert!(
        !e2e_manifest.contains("dotaoss_server"),
        "crates/dotaoss_scenarios/Cargo.toml must not depend on or reference dotaoss_server"
    );

    // 2. crates/dotaoss_testkit/src/ must have ZERO server-internal accesses and ZERO raw tick APIs.
    let testkit_src = workspace_root.join("crates/dotaoss_testkit/src");
    let mut files = Vec::new();
    collect_rs_files(&testkit_src, &mut files);
    assert!(
        !files.is_empty(),
        "expected Rust sources in dotaoss_testkit/src"
    );

    let forbidden = [
        ".world()",
        ".world_mut()",
        "entity_named",
        "hero_of",
        "handle_of",
        "wire_id",
        "dotaoss_server::game::Entity",
        "MatchRng",
        "DEFAULT_TICK_RATE",
        "pub fn step(",
        "pub fn tick(",
        "pub fn local(",
        "pub const fn local(",
    ];
    let mut violations = Vec::new();
    for path in &files {
        let content =
            fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        for (line_no, line) in content.lines().enumerate() {
            for needle in forbidden {
                if line.contains(needle) {
                    violations.push(format!(
                        "{}:{}: forbidden token `{needle}` -> {}",
                        path.display(),
                        line_no + 1,
                        line.trim()
                    ));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "dotaoss_testkit static contract violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn without_handles_normalizes_entity_ids_but_catches_all_world_and_player_field_diffs() {
    let (mut s, [pudge, axe]) = TestServer::arena_duel(HeroId::PUDGE, HeroId::AXE);
    s.hero(pudge).learn(AbilityId::MEAT_HOOK, 1);
    let base = s.view_of(pudge).as_view().clone();

    let mut remapped = base.clone();
    let fresh = EntityId::new(999, 7);
    for unit in &mut remapped.units {
        unit.id = fresh;
        unit.host = unit.host.map(|_| fresh);
        for eff in &mut unit.effects {
            eff.caster = eff.caster.map(|_| fresh);
        }
    }
    remapped.units.reverse();
    for player in &mut remapped.players {
        player.unit = player.unit.map(|_| fresh);
    }
    assert_eq!(without_handles(&base), without_handles(&remapped));

    let mut with_zone = base.clone();
    with_zone.ground_zones.push(GroundZoneView {
        id: 0,
        inflictor: dotaoss_proto::Inflictor::Ability(AbilityId::SPLIT_EARTH),
        team: Team::Radiant,
        at: ARENA_WEST,
        shape: dotaoss_proto::ZoneShape::Circle { radius: 225 },
        host: None,
        remaining: dotaoss_proto::Ticks::new(30),
        formation: dotaoss_proto::Ticks::ZERO,
    });
    assert_ne!(without_handles(&base), without_handles(&with_zone));

    let mut diff_gold = base.clone();
    let next_gold = diff_gold.players[0].gold().unwrap_or(0) + 1;
    diff_gold.players[0].set_gold(Some(next_gold));
    assert_ne!(without_handles(&base), without_handles(&diff_gold));

    let mut with_tree = base.clone();
    with_tree
        .planted_trees
        .push(dotaoss_proto::PlantedTreeView {
            id: 0,
            pos: ARENA_EAST,
            kind: dotaoss_proto::TreeKind::Ordinary,
        });
    assert_ne!(without_handles(&base), without_handles(&with_tree));

    let mut with_host = base.clone();
    with_host.units[0].host = Some(fresh);
    assert_ne!(without_handles(&base), without_handles(&with_host));

    let mut q1 = base.clone();
    let mut q2 = base.clone();
    q1.units[0].open_queue_mut().push(Order::Attack {
        target: dotaoss_proto::AttackTarget::Unit(EntityId::new(1, 1)),
    });
    q2.units[0].open_queue_mut().push(Order::Attack {
        target: dotaoss_proto::AttackTarget::Unit(EntityId::new(42, 9)),
    });
    assert_eq!(without_handles(&q1), without_handles(&q2));
    assert_ne!(without_handles(&base), without_handles(&q1));
    let _ = axe;
}

#[test]
fn causal_move_until_arrived_and_until_completed() {
    let (mut s, [sven, _axe]) = TestServer::arena_duel(HeroId::SVEN, HeroId::AXE);
    let start = s.view(sven).pos;
    let dest = start + Vec2::from_ints(0, 180);
    s.hero(sven).move_to(dest).until_arrived();
    assert!(
        s.view(sven).pos.within(dest, Fixed::from_int(24)),
        "expected Sven near {dest:?}, got {:?}",
        s.view(sven).pos
    );
    let mid = start + Vec2::from_ints(0, 80);
    s.hero(sven).move_to(mid).until_completed();
    assert!(
        s.view(sven).pos.within(mid, Fixed::from_int(24)),
        "expected Sven near {mid:?}, got {:?}",
        s.view(sven).pos
    );
}

#[test]
#[should_panic(expected = "stalled")]
fn causal_move_panics_loudly_when_stalled_away_from_destination() {
    let (mut s, [sven, _axe]) = TestServer::arena_duel(HeroId::SVEN, HeroId::AXE);
    s.hero(sven).move_to(ARENA_EAST).until_arrived_within(3.s());
}

#[test]
fn causal_cast_receipt_requires_new_post_issue_event_and_supports_checkpoint_queries() {
    let (mut s, [lina, axe]) = TestServer::builder()
        .arena_defaults()
        .wtf(true)
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .learn(AbilityId::LIGHT_STRIKE_ARRAY, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();

    let mark0 = s.checkpoint();
    s.hero(lina)
        .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, ARENA_EAST)
        .until_cast_within(2.s());
    s.events_for(lina)
        .since(mark0)
        .casts()
        .by_seat(lina)
        .ability(AbilityId::LIGHT_STRIKE_ARRAY)
        .assert_any();
    assert_eq!(
        s.events_for(lina)
            .since(mark0)
            .casts()
            .by_seat(lina)
            .ability(AbilityId::LIGHT_STRIKE_ARRAY)
            .count(),
        1
    );

    let mark1 = s.checkpoint();
    s.hero(lina)
        .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, ARENA_EAST)
        .until_cast();
    let second_casts = s
        .events_for(lina)
        .since(mark1)
        .casts()
        .by_seat(lina)
        .ability(AbilityId::LIGHT_STRIKE_ARRAY);
    second_casts.assert_any();
    assert_eq!(second_casts.count(), 1);
    assert_eq!(
        s.events_for(lina)
            .since(mark0)
            .casts()
            .by_seat(lina)
            .ability(AbilityId::LIGHT_STRIKE_ARRAY)
            .count(),
        2,
        "second cast receipt must wait for a new post-issue AbilityCast event"
    );
    let _ = axe;
}

#[test]
fn causal_attack_until_launched_and_until_hit_and_happens_before_ordering() {
    let (mut s, [lina, axe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();

    let mark = s.checkpoint();
    let hp_before = s.view(axe).hp;
    // Wait first for attack launch, then wait for damage on target.
    s.hero(lina).attack(axe).until_launched();
    s.wait_for_damage_on(lina, axe, 2.s());
    assert!(s.view(axe).hp < hp_before);

    let log = s.events_for(lina).since(mark);
    log.assert_happens_before(
        "attack launched",
        |ev| matches!(ev, EventKind::AttackLaunched { .. }),
        "attack damage landed",
        |ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    inflictor: None,
                    ..
                }
            )
        },
    );
    log.assert_not_after(
        "attack launched",
        |ev| matches!(ev, EventKind::AttackLaunched { .. }),
        "attack damage landed",
        |ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    inflictor: None,
                    ..
                }
            )
        },
    );
    log.assert_never("hero died", |ev| matches!(ev, EventKind::Died { .. }));
    let flight = log.elapsed_between(
        "attack launched",
        |ev| matches!(ev, EventKind::AttackLaunched { .. }),
        "attack damage landed",
        |ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    inflictor: None,
                    ..
                }
            )
        },
    );
    assert!(
        flight > Duration::ZERO && flight < 1.5.s(),
        "expected non-zero ranged projectile flight time, got {flight:?}"
    );
    assert!(!log.damaged(axe).by_attack().times().is_empty());
    assert!(log.damaged(axe).by_attack().first_seq().is_some());
    assert!(log.damaged(axe).by_attack().iter().last().is_some());
    log.deaths().assert_none();
}

#[test]
#[should_panic(expected = "to happen strictly before")]
fn assert_happens_before_panics_with_causal_trace_on_inverted_order() {
    let (mut s, [lina, axe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::LINA).at(ARENA_WEST),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(500, 0)),
        ])
        .build();

    let mark = s.checkpoint();
    s.hero(lina).attack(axe).until_hit();
    s.events_for(lina).since(mark).assert_happens_before(
        "damage",
        |ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    inflictor: None,
                    ..
                }
            )
        },
        "launch",
        |ev| matches!(ev, EventKind::AttackLaunched { .. }),
    );
}

#[test]
fn causal_spell_until_launched_until_hit_until_effect_and_effect_end() {
    let (mut s, [sven, axe]) = TestServer::builder()
        .arena_defaults()
        .facing_each_other()
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .learn(AbilityId::STORM_BOLT, 1),
            SeatSpec::dire(HeroId::AXE).at(ARENA_WEST + Vec2::from_ints(450, 0)),
        ])
        .build();

    let mark = s.checkpoint();
    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, axe)
        .until_launched();
    s.wait_for_effect(axe, EffectId::STUNNED, 2.s());
    assert!(s.view(axe).is_stunned());

    let log = s.events_for(sven).since(mark);
    log.assert_happens_before(
        "storm bolt cast",
        |ev| {
            matches!(
                ev,
                EventKind::AbilityCast {
                    ability: AbilityId::STORM_BOLT,
                    ..
                }
            )
        },
        "storm bolt damage",
        |ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::STORM_BOLT)),
                    ..
                }
            )
        },
    );
    s.wait_for_effect_end(axe, EffectId::STUNNED, 3.s());
    assert!(!s.view(axe).is_stunned());

    // Also test OrderReceipt::until_hit and OrderReceipt::until_effect directly.
    s.hero(sven).refresh();
    s.hero(sven).cast_on(AbilityId::STORM_BOLT, axe).until_hit();
    assert!(s.view(axe).is_stunned());
    s.wait_for_status_end(axe, StatusFlags::STUNNED, 3.s());

    s.hero(sven).refresh();
    s.hero(sven)
        .cast_on(AbilityId::STORM_BOLT, axe)
        .until_effect(axe, EffectId::STUNNED);
    assert!(s.view(axe).has_effect(EffectId::STUNNED));
}

#[test]
fn causal_until_damage_on_until_death_of_and_wait_for_respawn() {
    let (mut s, [lina, axe]) = TestServer::builder()
        .arena_defaults()
        .fixed_respawn(0.5.s())
        .seats([
            SeatSpec::radiant(HeroId::LINA)
                .at(ARENA_WEST)
                .level(18)
                .max_abilities()
                .refresh(),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();

    // Test until_damage_on on non-lethal cast.
    let mark_dmg = s.checkpoint();
    s.hero(lina)
        .cast_on(AbilityId::DRAGON_SLAVE, ARENA_EAST)
        .until_damage_on(axe);
    s.events_for(lina)
        .since(mark_dmg)
        .damaged(axe)
        .by(Inflictor::Ability(AbilityId::DRAGON_SLAVE))
        .by_source_seat(lina)
        .kind(DamageKind::Magical)
        .removal(false)
        .positive()
        .assert_any();

    // Test until_death_of and wait_for_respawn with fixed_respawn(Duration).
    s.hero(axe).set_pools(5, 100);
    let mark_kill = s.checkpoint();
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, axe)
        .until_death_of(axe);
    assert!(!s.is_alive(axe), "Laguna Blade must kill low-HP Axe");

    let log = s.events_for(lina).since(mark_kill);
    log.damaged(axe)
        .by(Inflictor::Ability(AbilityId::LAGUNA_BLADE))
        .positive()
        .assert_any();
    log.deaths().of_seat(axe).by_killer_seat(lina).assert_any();
    log.casts()
        .by_seat(lina)
        .ability(AbilityId::LAGUNA_BLADE)
        .assert_any();

    s.wait_for_respawn(axe, 2.s());
    assert!(s.is_alive(axe));
}

#[test]
fn causal_game_clock_advance_day_night_and_into_talent_and_config_wrappers() {
    let (mut s, [sven, cm]) = TestServer::builder()
        .arena_defaults()
        .at_game_time(1)
        .night()
        .order_delay(1, 100.ms())
        .spawn_modifiers(vec![SpawnModifier::match_long(
            SpawnSelector::category(SpawnCategory::Hero).with_team(Team::Radiant),
            ModifierSpec {
                move_speed: 11_000,
                ..ModifierSpec::NOMINAL
            },
        )])
        .economy_events(vec![EconomyEvent::gold(SlotId::of::<0>(), 0.2.s(), 250)])
        .seats([
            SeatSpec::radiant(HeroId::SVEN)
                .at(ARENA_WEST)
                .level(20)
                .gold(1500)
                .talent(Talent::WarcryArmor),
            SeatSpec::dire(HeroId::CRYSTAL_MAIDEN)
                .at(ARENA_EAST)
                .level(15)
                .talent("special_bonus_intelligence_12")
                .talent(TalentSlot::of::<2>()),
        ])
        .build();

    assert_eq!(s.clock_secs(), 1);
    assert!(s.view_of(sven).has_talent(sven, Talent::WarcryArmor));
    assert!(
        s.view_of(cm)
            .has_talent(cm, "special_bonus_intelligence_12")
    );
    assert!(s.view_of(cm).has_talent(cm, TalentSlot::of::<2>()));

    // Also test ActorCmd::talent with dotaoss_core::Talent.
    s.hero(sven).talent(Talent::WarcryDuration);
    assert!(s.view_of(sven).has_talent(sven, Talent::WarcryDuration));

    let before_time = s.game_time();
    s.advance(0.5.s());
    assert!(
        s.game_time() >= before_time + 450.ms(),
        "advance(0.5.s()) must move game_time forward"
    );

    s.wait_for_game_clock(3, 4.s());
    assert!(s.clock_secs() >= 3);
}

#[test]
fn replay_parity_and_spectator_and_simultaneous_seat_orders_and_wire_legality() {
    let (mut s, [axe, lina]) = TestServer::builder()
        .arena_defaults()
        .with_replay_parity()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE)
                .at(ARENA_WEST)
                .learn(AbilityId::BERSERKERS_CALL, 1),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();

    // Spectator sees both heroes unconditionally (fed strictly through recorded wire stream).
    assert!(s.full_view().seat_hero(axe).is_some());
    assert!(s.full_view().seat_hero(lina).is_some());

    // Order-legality parity probes real wire execution (ServerMsg::OrderRejected).
    let craft_verdict = s.assert_exact_parity(
        axe,
        None,
        Order::CraftNeutral {
            artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
            enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
        },
        dotaoss_proto::QueueMode::Now,
    );
    assert!(
        matches!(craft_verdict, Verdict::Illegal(_)),
        "expected Illegal before tier 1 unlocks, got {craft_verdict:?}"
    );
    s.hero(axe)
        .assert_cast_parity(AbilityId::BERSERKERS_CALL, Target::None, Verdict::Legal);

    // Live try_order_with_parity checks client OrderContext and executes on the live server.
    let lina_id = s.entity_of(axe, lina).expect("Axe sees Lina");
    let (verdict, outcome) = s.hero(axe).try_order_with_parity(Order::Cast {
        slot: AbilitySlot::of::<1>(),
        target: Target::Unit(lina_id),
    });
    assert_eq!(verdict, Verdict::Illegal(RejectReason::NotLearned));
    outcome.expect_rejected(RejectReason::NotLearned);

    let (wrong_target_verdict, wrong_target_outcome) =
        s.hero(axe).try_order_with_parity(Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::Pos(ARENA_EAST),
        });
    assert_eq!(
        wrong_target_verdict,
        Verdict::Illegal(RejectReason::WrongTargetKind)
    );
    wrong_target_outcome.expect_rejected(RejectReason::WrongTargetKind);

    let mark = s.checkpoint();
    let before_time = s.game_time();
    s.step_seat_orders(&[
        (
            axe,
            IssuedOrder::hero(Order::Move {
                target: dotaoss_proto::NavTarget::Pos(ARENA_WEST + Vec2::from_ints(0, 100)),
            }),
        ),
        (
            lina,
            IssuedOrder::hero(Order::Move {
                target: dotaoss_proto::NavTarget::Pos(ARENA_EAST + Vec2::from_ints(0, -100)),
            }),
        ),
    ]);
    assert!(s.game_time() > before_time);

    // Shift-queued refusal preserves standing move on real ClientSession resume.
    let queued_rej = s.step_seat_orders_raw(&[(
        axe,
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot::of::<1>(),
            target: Target::Unit(lina_id),
        })
        .queued(),
    )]);
    assert!(queued_rej[axe.index()].contains(&RejectReason::NotLearned));
    let resumed: Vec<Order> = s
        .resume_seat(axe)
        .into_iter()
        .filter_map(|o| match o.order {
            dotaoss_proto::RecordedOrder::Unit { order, .. } => Some(order),
            _ => None,
        })
        .collect();
    assert_eq!(
        resumed,
        vec![Order::Move {
            target: dotaoss_proto::NavTarget::Pos(ARENA_WEST + Vec2::from_ints(0, 100)),
        }]
    );

    // Full handle-normalized live-vs-replay parity across all teams without raw ticks.
    s.hero(axe).cast(AbilityId::BERSERKERS_CALL).until_cast();
    s.assert_all_replay_parity_since(mark);
    s.assert_replay_view_matches_at_current(Team::Radiant, |v| {
        v.seat_hero(axe).map(|u| (u.pos, u.hp, u.mana))
    });
    s.assert_replay_view_matches_at(Team::Dire, mark, |v| v.seat_hero(lina).map(|u| u.pos));
    assert!(!s.project_replay_views(Team::Radiant).is_empty());
    assert!(!s.project_replay_events(Team::Radiant).is_empty());

    // Keep Cheat import exercised cleanly.
    s.hero(axe).cheat(Cheat::Refresh);
}

#[test]
#[should_panic(expected = "cannot be combined with `.cheats(false)`")]
fn builder_rejects_cheat_dependent_setup_when_cheats_disabled() {
    let _built = TestServer::builder()
        .cheats(false)
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::SVEN)])
        .build();
    panic!("builder unexpectedly succeeded without cheats");
}

#[test]
#[should_panic(expected = "cannot be combined with `.cheats(false)`")]
fn builder_rejects_seat_position_when_cheats_disabled() {
    let _built = TestServer::builder()
        .cheats(false)
        .seats([SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST)])
        .build();
    panic!("builder unexpectedly succeeded without cheats");
}

#[test]
#[should_panic(expected = "cannot be combined with `.cheats(false)`")]
fn builder_rejects_game_time_when_cheats_disabled() {
    let _built = TestServer::builder()
        .cheats(false)
        .at_game_time(60)
        .seats([SeatSpec::radiant(HeroId::SVEN)])
        .build();
    panic!("builder unexpectedly succeeded without cheats");
}

#[test]
fn neutral_equip_and_dedicated_tp_and_neutral_slots_work_over_wire() {
    let curio = item_by_key("item_dormant_curio").expect("item_dormant_curio");
    let target = item_by_key("item_psychic_headband").expect("item_psychic_headband");
    let tier = neutral_tier_of(target).expect("tier >= 2 artifact");
    assert!(tier >= 2, "test needs a tier >= 2 artifact");

    let (mut s, [axe, lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::LINA).at(ARENA_EAST),
    ])
    .build();

    assert!(s.view(axe).try_item(ItemId::TOWN_PORTAL_SCROLL).is_some());
    assert!(s.view(axe).has_item(ItemId::TOWN_PORTAL_SCROLL));
    s.hero(axe)
        .try_use_item_on(ItemId::TOWN_PORTAL_SCROLL, ARENA_WEST)
        .allow_rejected();

    s.hero(axe).equip_neutral(tier, target, None, false);
    s.hero(lina).equip_neutral(tier, target, None, false);
    assert!(s.view(axe).has_item(target));
    assert!(s.view(lina).has_item(target));
    assert_ne!(
        s.view(axe).neutral.expect("axe neutral").artifact,
        Some(curio)
    );

    let (s2, [axe2, _]) = neutral_duel(HeroId::AXE, HeroId::LINA, tier, target, None, true);
    assert!(s2.view(axe2).has_item(target));
}

#[test]
fn view_distinguishes_clones_from_illusions_and_cross_team_unit_handles_work() {
    let (mut s, [meepo, axe]) = TestServer::builder()
        .arena_defaults()
        .seats([
            SeatSpec::radiant(HeroId::MEEPO)
                .at(ARENA_WEST)
                .level(6)
                .learn(AbilityId::DIVIDED_WE_STAND, 1)
                .item("item_manta"),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();
    assert_eq!(
        s.view(meepo).allied_illusions_of(HeroId::MEEPO).count(),
        0,
        "Meepo clones must NOT be classified as illusions"
    );
    s.hero(meepo).use_item("item_manta").until_cast();
    s.wait_until(1.s(), "Manta illusions spawn", |srv| {
        srv.view(meepo).allied_illusions_of(HeroId::MEEPO).count() == 2
    });
    let primary = s.view_of(meepo).hero(HeroId::MEEPO).expect("primary Meepo");
    assert!(!primary.is_illusion);

    // Cross-team targeting of a protocol-only UnitHandle (Radiant summon targeted by Dire Axe).
    let illusion = s.require_unit(meepo, |u| u.is_illusion && u.hero == Some(HeroId::MEEPO));
    let hp_before = s.unit_view(illusion).hp;
    s.hero(axe).attack(illusion).until_hit();
    assert!(
        s.try_unit_view(illusion).is_none_or(|u| u.hp < hp_before),
        "Dire hero must be able to target Radiant UnitHandle through protocol view resolution"
    );
}

#[test]
fn spawn_camp_neutral_locates_creeps_strictly_through_world_view() {
    let (mut s, [axe, _lina]) = TestServer::builder()
        .no_creeps()
        .with_fog()
        .with_spectator()
        .seats([
            SeatSpec::radiant(HeroId::AXE).at(ARENA_WEST),
            SeatSpec::dire(HeroId::LINA).at(ARENA_EAST),
        ])
        .build();

    // Under fog of war + spectator, spawn_camp_neutral finds the neutral via spectator WorldView.
    let (creep, pos) = s.spawn_camp_neutral(axe, NeutralKind::Kobold);
    assert!(
        s.try_unit_view(creep).is_none(),
        "creep hidden in fog before hero moves near"
    );
    s.hero(axe).at(pos + Vec2::from_ints(120, 0));
    assert!(
        s.try_unit_view(creep).is_some(),
        "once hero enters vision, UnitHandle resolves strictly via Axe's WorldView"
    );
    let hp_before = s.unit_view(creep).hp;
    s.hero(axe).attack(creep).until_hit();
    assert!(s.try_unit_view(creep).is_none_or(|u| u.hp < hp_before));
}

#[test]
fn face_toward_is_instant_via_set_facing_and_rejects_zero_delta() {
    let (mut s, [axe, lina]) = TestServer::arena_duel(HeroId::AXE, HeroId::LINA);
    let west_spot = ARENA_WEST + Vec2::from_ints(-400, 0);
    let east_spot = ARENA_WEST + Vec2::from_ints(400, 0);
    s.hero(axe).face_toward(west_spot);
    let west_facing = s.view(axe).facing;
    // SetFacing is an instant staging cheat: works even while stunned!
    s.hero(axe).control(Target::None, ControlKind::Stun, 3.s());
    s.hero(axe).face_toward(east_spot);
    assert_ne!(s.view(axe).facing, west_facing);
    let cur_pos = s.view(axe).pos;
    s.hero(axe)
        .try_cheat(Cheat::SetFacing {
            target: Target::None,
            toward: cur_pos,
        })
        .expect_rejected(RejectReason::BadCheat);
    let _ = lina;
}

#[test]
#[should_panic(expected = "has never observed seat")]
fn event_log_damaged_panics_for_unseen_victim() {
    let (s, [lina, axe]) = TestServer::builder()
        .no_creeps()
        .seats([SeatSpec::radiant(HeroId::LINA), SeatSpec::dire(HeroId::AXE)])
        .build();
    panic!(
        "expected panic for unseen victim, got {}",
        s.events_for(lina).damaged(axe).any()
    );
}

#[test]
fn actor_cheat_order_and_staging_wrappers_execute_cleanly_over_wire() {
    let (mut s, [sven, axe]) = TestServer::builder()
        .arena_defaults()
        .at_game_time(360)
        .fixed_respawn(0.5.s())
        .seats([
            SeatSpec::radiant(HeroId::SVEN).at(ARENA_WEST).gold(5000),
            SeatSpec::dire(HeroId::AXE).at(ARENA_EAST),
        ])
        .build();

    // Experience, real Order::Learn, real Order::LearnAttributeBonus, UnlearnAbilities.
    s.hero(sven).experience(1500);
    assert!(s.view(sven).level >= 2);
    s.hero(sven).learn_ability_order(AbilityId::STORM_BOLT);
    assert_eq!(s.view(sven).ability_level(AbilityId::STORM_BOLT), Some(1));
    s.hero(sven).level_attribute();
    s.hero(sven).unlearn_abilities();
    assert_eq!(s.view(sven).ability_level(AbilityId::STORM_BOLT), Some(0));

    // Duration-based stun, spell_immune, apply_modifier / clear_modifiers, restore, refresh_hero.
    s.hero(sven).stun(axe, 0.3.s());
    s.wait_for_status(axe, StatusFlags::STUNNED, 0.5.s());
    s.wait_for_status_end(axe, StatusFlags::STUNNED, 1.s());
    s.hero(sven).spell_immune(0.4.s());
    assert!(s.view(sven).is_debuff_immune());
    // The cheat grants the immunity as Dota's own modifier, the one the live oracle applies.
    assert!(
        s.view(sven)
            .has_effect(dotaoss_core::ITEM_DEBUFF_IMMUNITY_EFFECT)
    );
    s.hero(sven).apply_modifier(
        Target::None,
        ModifierSpec {
            move_speed: 12_000,
            ..ModifierSpec::NOMINAL
        },
        5.s(),
    );
    let boosted_ms = s.view(sven).move_speed;
    s.hero(sven).clear_modifiers(Target::None);
    assert!(s.view(sven).move_speed < boosted_ms);
    s.hero(sven).set_pools(50, 50).restore(2000, 2000, 0.5.s());
    s.advance(0.5.s());
    s.hero(sven).refresh_hero(true, true);
    assert_eq!(s.view(sven).hp, s.view(sven).max_hp);

    // Item orders: buy (to stash when away from shop), set_combine_lock, sell, move_item, drop_item.
    s.hero(sven).item("item_ogre_axe");
    s.hero(sven).set_combine_lock("item_ogre_axe", true);
    assert_eq!(s.view(sven).item("item_ogre_axe").locked(), Some(true));
    s.hero(sven).set_combine_lock("item_ogre_axe", false);
    assert_eq!(s.view(sven).item("item_ogre_axe").locked(), Some(false));
    s.hero(sven).move_item(
        dotaoss_proto::ItemSlot::of::<0>(),
        dotaoss_proto::ItemSlot::of::<1>(),
    );
    assert!(s.view(sven).items[1].is_some_and(|i| i.id == ItemId::OGRE_AXE));
    s.hero(sven).drop_item("item_ogre_axe", Target::None);
    s.hero(sven).buy("item_branches");
    s.hero(sven).sell("item_branches");

    // Team orders: glyph (after global Cheat::Refresh grants glyph charge), scan.
    s.hero(sven).refresh();
    s.hero(sven).glyph();
    assert!(
        s.view_of(sven)
            .glyphs
            .iter()
            .any(|g| g.team == Team::Radiant && !g.active_for.is_zero())
    );
    s.hero(sven).scan(ARENA_EAST);

    // Staging: spawn_demo_neutral_at, spawn_created_hero + remove_hero, plant_tree.
    let kobold = s.spawn_demo_neutral_at(
        sven,
        NeutralKind::Kobold,
        ARENA_WEST + Vec2::from_ints(-180, 0),
    );
    assert!(s.try_unit_view(kobold).is_some());
    let created = s.spawn_created_hero(
        sven,
        HeroId::LINA,
        true,
        ARENA_WEST + Vec2::from_ints(0, -180),
    );
    assert!(s.try_unit_view(created).is_some());
    s.unit(created).remove_hero();
    assert!(s.try_unit_view(created).is_none());

    let trees_before = s.view_of(sven).planted_trees.len();
    s.plant_tree(sven, ARENA_WEST + Vec2::from_ints(-120, 120));
    assert!(s.view_of(sven).planted_trees.len() > trees_before);

    // wait_for_death + wait_for_respawn via suicide.
    s.hero(axe).suicide();
    s.wait_for_death(axe, 1.s());
    assert!(!s.is_alive(axe));
    s.wait_for_respawn(axe, 2.s());
    assert!(s.is_alive(axe));
}

#[test]
fn v2_arena_dsl_fountain_duel_and_decoupled_match_start() {
    let (s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(6)
            .skills(&[(AbilityId::STORM_BOLT, 2), (AbilityId::WARCRY, 1)])
            .items(["item_boots", "item_branches"])
            .vitals(420, 210),
        Seat::dire(HeroId::AXE).east(350).passive(),
    ])
    .facing_each_other()
    .build();

    assert_eq!(s.view(sven).hp, 420);
    assert_eq!(s.view(sven).mana, 210);
    assert!(s.view(sven).has_item("item_boots"));
    assert!(s.view(sven).has_item("item_branches"));
    s.expect_no_effect(sven, EffectId::FOUNTAIN);
    s.expect_no_status(axe, StatusFlags::DISARMED);
    assert!(s.can_see(sven, axe));

    // match_start_msg() works without `.with_replay_parity()` and primes a watching session.
    let mut watcher =
        dotaoss_client_sdk::Seat::watching(dotaoss_client_sdk::SessionOptions::default());
    watcher
        .ingest(s.match_start_msg(), &mut ())
        .expect("match start ingests cleanly");
    assert!(watcher.session().is_some());

    // TestServer::fountain_duel keeps heroes in their home fountains with fountain aura active.
    let (mut sf, [rad, _dire]) = TestServer::fountain_duel(HeroId::SVEN, HeroId::AXE);
    sf.advance(100.ms());
    sf.expect_effect(rad, EffectId::FOUNTAIN);
}

#[test]
fn v2_action_result_measure_observe_until_and_causal_event_order() {
    let (mut s, [lina, axe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .skills(&[(AbilityId::DRAGON_SLAVE, 2)]),
        Seat::dire(HeroId::AXE).east(350).passive(),
    ])
    .facing_each_other()
    .build();

    // OrderReceipt::until_hit_on returns ActionResult with scoped events & elapsed duration.
    let res = s.hero(lina).attack(axe).until_hit_on(axe);
    assert!(res.damage_on(axe) > 0);
    assert!(!res.amounts_on(axe).is_empty());
    assert!(res.elapsed > Duration::ZERO);
    res.events().assert_order(&[
        CausalEvent::attack_launched(lina),
        CausalEvent::damaged_by_attack(axe),
    ]);
    assert!(res.events().attack_launched().by(lina).on(axe).any());

    // s.measure captures a scoped EventLog cleanly.
    let log = s.measure(lina, |s| {
        s.hero(lina)
            .cast_on(AbilityId::DRAGON_SLAVE, axe)
            .until_hit();
    });
    log.assert_order(&[
        CausalEvent::cast(lina, AbilityId::DRAGON_SLAVE),
        CausalEvent::damaged(axe, AbilityId::DRAGON_SLAVE),
    ]);
    s.expect_cooldown(lina, AbilityId::DRAGON_SLAVE);

    // s.observe_until samples a transient condition until a causal stop condition holds.
    let mut_mark = s.checkpoint();
    s.hero(lina).refresh_hero(true, true);
    s.hero(lina).cast_on(AbilityId::DRAGON_SLAVE, axe);
    let saw_cast = s.observe_until(
        "Dragon Slave damages Axe",
        |s| {
            s.events_for(lina)
                .since(mut_mark)
                .casts()
                .by_seat(lina)
                .any()
        },
        |s| {
            s.events_for(lina)
                .since(mut_mark)
                .damaged(axe)
                .by_ability(AbilityId::DRAGON_SLAVE)
                .any()
        },
    );
    assert!(saw_cast);
    s.expect_damaged_by(lina, mut_mark, axe, AbilityId::DRAGON_SLAVE);
}

#[test]
fn v2_staging_cheats_controls_waits_and_expectations() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .passive()
            .level(6)
            .skills(&[(AbilityId::STORM_BOLT, 1)]),
        Seat::dire(HeroId::AXE).east(300).passive(),
    ])
    .facing_each_other()
    .build();

    // Exact vitals, attributed hit, reliable gold, rune grant, spawn_unit.
    s.set_hp(axe, 500);
    s.set_mana(sven, 180);
    assert_eq!(s.view(axe).hp, 500);
    assert_eq!(s.view(sven).mana, 180);

    let m = s.checkpoint();
    s.hit(sven, axe, 120, DamageKind::Pure);
    assert_eq!(s.view(axe).hp, 380);
    assert_eq!(
        s.events_for(sven)
            .since(m)
            .damaged(axe)
            .by_source_seat(sven)
            .total(),
        120
    );

    s.grant_reliable_gold(sven, 750);
    assert!(s.player(sven).reliable_gold() >= 750);

    let creep = s.spawn_unit(
        sven,
        Team::Dire,
        DemoUnit::LaneCreep {
            kind: dotaoss_proto::LaneCreepKind::MELEE,
            tier: CreepTier::Normal,
        },
        ARENA_WEST + Vec2::from_ints(0, 220),
    );
    s.observe(creep)
        .pos
        .assert_eq(ARENA_WEST + Vec2::from_ints(0, 220));
    s.kill_credited(sven, creep);
    s.wait_gone(creep);

    // New ControlKind variants: Break, Mute, Hex, Ethereal + Dispel.
    s.hero(axe).break_passives(2.s());
    s.expect_status(axe, StatusFlags::BROKEN);
    s.dispel(axe, true, false);
    s.expect_no_status(axe, StatusFlags::BROKEN);

    s.hero(axe).mute(1.s());
    s.expect_status(axe, StatusFlags::MUTED);
    s.expect_effect(axe, EffectId::MUTED);
    s.hero(axe).hex(1.s());
    s.expect_status(axe, StatusFlags::HEXED);
    s.hero(axe).ethereal(1.s());
    s.expect_status(axe, StatusFlags::ETHEREAL);
    s.dispel(axe, true, false);
    s.expect_no_status(axe, StatusFlags::MUTED);
    s.expect_no_status(axe, StatusFlags::HEXED);
    s.expect_status(axe, StatusFlags::ETHEREAL);
    s.dispel(axe, false, true);
    s.expect_no_status(axe, StatusFlags::ETHEREAL);

    // Causal rune grant restores hero position.
    let before_pos = s.view(sven).pos;
    s.grant_rune(sven, RuneKind::Haste);
    s.expect_effect(sven, EffectId::RUNE_HASTE);
    s.observe(sven).pos.assert_eq(before_pos);

    // expect_no_damage sanity.
    let quiet = s.checkpoint();
    s.advance(100.ms());
    s.expect_no_damage(sven, quiet, axe);
}

#[test]
fn duration_ext_postfix_constructors_are_exact_and_non_negative() {
    assert_eq!(166.ms(), Duration::from_millis(166));
    assert_eq!(0.ms(), Duration::ZERO);
    assert_eq!(2.s(), Duration::from_secs(2));
    assert_eq!(1.5.s(), Duration::from_millis(1500));
    assert_eq!(0.25.s(), Duration::from_millis(250));
    assert_eq!(150.0.ms(), Duration::from_millis(150));
}

#[test]
#[should_panic(expected = "finite non-negative duration")]
fn duration_ext_rejects_negative_float_seconds() {
    panic!("expected panic for negative seconds, got {:?}", (-0.5).s());
}

#[test]
fn passive_suppresses_auto_attack_without_disarm_and_permits_explicit_attack() {
    let (mut s, [sven, sniper]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).passive(),
        Seat::dire(HeroId::SNIPER).east(150).passive(),
    ])
    .facing_each_other()
    .build();

    let sven_hp = s.view(sven).hp;
    let sniper_hp = s.view(sniper).hp;
    s.advance(2.s());

    assert_eq!(
        s.view(sven).hp,
        sven_hp,
        "passive Sniper must not auto-attack Sven"
    );
    assert_eq!(
        s.view(sniper).hp,
        sniper_hp,
        "passive Sven must not auto-attack Sniper"
    );
    s.observe(sven).disarmed.assert_false();
    s.observe(sniper).disarmed.assert_false();

    // Dispelling a passive hero must not re-enable idle auto-attack.
    s.dispel(sniper, true, false);
    s.advance(2.s());
    assert_eq!(
        s.view(sven).hp,
        sven_hp,
        "dispel must not break no_auto_attack"
    );

    // Explicit attack order still lands damage normally.
    let res = s.hero(sven).attack(sniper).until_hit_on(sniper);
    assert!(
        res.damage_on(sniper) > 0,
        "explicit attack must still deal damage"
    );
    assert_eq!(
        s.view(sven).hp,
        sven_hp,
        "passive victim must not auto-retaliate"
    );
}

#[test]
fn quantized_durations_select_only_the_prescribed_match_frame() {
    use dotaoss_testkit::{Interval, Rounding};

    let (s, _) = TestServer::arena_duel(HeroId::SVEN, HeroId::PUDGE);
    let one = Duration::from_nanos(33_333_333);
    let two = Duration::from_nanos(66_666_667);
    for (mode, expected) in [
        (Rounding::Floor, one),
        (Rounding::HalfUp, two),
        (Rounding::Ceil, two),
    ] {
        let half_frame = Interval::ticks(&s, 50.ms(), mode);
        half_frame.assert_contains(expected, "1.5 frames");
        assert!(!half_frame.contains(expected + Duration::from_nanos(1)));
        let integral = Interval::ticks(&s, 1.s(), mode);
        assert!(integral.contains(1.s()));
        assert!(!integral.contains(1.s() - one));
        assert!(!integral.contains(1.s() + one));
    }
}

#[test]
fn derived_intervals_reject_outside_endpoints_and_explain_the_inputs() {
    use dotaoss_testkit::{Interval, Observed};

    assert!(!Interval::exact(0).contains(1));
    let damage = Interval::whole_units("half a hit", Fixed::from_ratio(-7, 2));
    assert!(damage.contains(-4) && damage.contains(-3));
    assert!(!damage.contains(-5) && !damage.contains(-2));
    assert!(!Interval::whole_units("whole", Fixed::ONE).contains(2));
    let bounty = Interval::data("Greater Treant bounty", 18..=24);
    assert!(bounty.contains(18) && bounty.contains(24));
    assert!(!bounty.contains(17) && !bounty.contains(25));
    let hits = Interval::proc_count(400, 50);
    assert!(hits.contains(165) && hits.contains(235));
    assert!(!hits.contains(164) && !hits.contains(236));
    let error = std::panic::catch_unwind(|| {
        Observed::plain(Fixed::from_int(12)).assert_in(Interval::ratio(
            Fixed::from_int(10),
            11,
            10,
        ));
    })
    .expect_err("wrong speed passed");
    let message = error.downcast_ref::<String>().expect("assertion message");
    assert!(
        message.contains("Q16.16") && message.contains("11/10"),
        "{message}"
    );
}
