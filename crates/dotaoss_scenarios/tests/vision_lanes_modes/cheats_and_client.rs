//! Cheats, Cheat Commands, and ClientSession folding/validation E2E tests
//! (verified against Dota 2 7.42a).

use core::convert::Infallible;

use dotaoss_bot::{AttackLaunchObservation, BotSession};
use dotaoss_client::{
    AckPolicy, ClientSession, Inbox, IngestError, IssuedOrder, MAX_RECENT_EVENTS, Observer,
    SessionError, SessionOptions,
};
use dotaoss_core::{
    DEMO_ID, DOTA_ID, ITEMS, ability_mana_cost, assist_gold, fountain_landing_aim, hero_bounty,
    hero_start_pos, map_of, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, AggroView, Angle, Audience, Body, Cheat, CreepSide, EffectId as Ef,
    EffectView, EntityId, EventKind, Heard, HeroId, ItemId, Line, LootView, MAX_MODIFIER_TICKS,
    ModifierSpec, ObjectiveKind, ObjectiveSet, Order, ProjectileView, RejectReason as Rj,
    RulePreset, ServerMsg, SkippedTick, SlotId, Speaker, StockView, Target, Team, UnitKind as Uk,
    Vec2, WorldView,
};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, Checkpoint, DurationExt, Seat, SeatHandle, TestServer, arena_east,
};

type ViewEdit = fn(&mut WorldView);

fn offset(p: Vec2, dx: i32, dy: i32) -> Vec2 {
    p + Vec2::from_ints(dx, dy)
}

fn mod_spec(edit: fn(&mut ModifierSpec)) -> ModifierSpec {
    let mut m = ModifierSpec::NOMINAL;
    edit(&mut m);
    m
}

fn sample_spec() -> ModifierSpec {
    mod_spec(|m| {
        m.magic_resist = 1000;
        m.status_resist = 500;
        m.physical_damage = 11_000;
    })
}

fn apply_mod(target: Target, spec: ModifierSpec, ticks: u32) -> Order {
    Order::Cheat {
        cheat: Cheat::ApplyModifier {
            target,
            spec,
            ticks,
        },
    }
}

fn sf_solomid() -> (TestServer, [SeatHandle; 2]) {
    TestServer::builder()
        .preset(RulePreset::SoloMid)
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build()
}

fn sf_session(
    statics: &std::sync::Arc<dotaoss_client::MatchStatic>,
    ack: Option<AckPolicy>,
) -> ClientSession {
    let mut opts = SessionOptions::default();
    if let Some(a) = ack {
        opts.ack = a;
    }
    ClientSession::seat(statics.clone(), SlotId(0), Some(HeroId::SHADOW_FIEND), opts).unwrap()
}

struct Reshape(ViewEdit);
impl Observer for Reshape {
    type Error = Infallible;
    fn prepare(&mut self, view: &mut WorldView) -> Result<(), Infallible> {
        (self.0)(view);
        Ok(())
    }
}

fn later(base: &WorldView, dt: u32) -> WorldView {
    let mut v = base.clone();
    v.tick += dt;
    v
}

fn fold_events(
    session: &mut ClientSession,
    view: WorldView,
    events: Vec<EventKind>,
) -> Result<(), SessionError> {
    let tick = view.tick;
    session.ingest(ServerMsg::Snapshot { view }, &mut ())?;
    session.ingest(ServerMsg::Events { tick, events }, &mut ())?;
    Ok(())
}

fn fold_view(session: &mut ClientSession, view: WorldView) -> Result<(), SessionError> {
    fold_events(session, view, Vec::new())
}

fn has_ev(
    s: &TestServer,
    seat: SeatHandle,
    mark: Checkpoint,
    pred: impl Fn(&EventKind) -> bool,
) -> bool {
    s.events_for(seat).since(mark).find(pred).is_some()
}

fn standing_order(s: &TestServer, seat: SeatHandle) -> Option<Order> {
    s.session(seat)
        .ledger()
        .standing(None)
        .map(|(_, i)| i.order)
}

fn expect_cheat_rejected(s: &mut TestServer, seat: SeatHandle, ord: Order, want: Rj) {
    s.hero(seat).try_order(ord).expect_rejected(want);
}

#[test]
fn cheats_refusal_without_flag_and_dead_hero_gate_across_all_commands() {
    let at = rules::DEMO_LANE_CORNERS[1];
    let cmds = [
        Cheat::Gold { amount: 1 },
        Cheat::Levels { count: 1 },
        Cheat::Refresh,
        Cheat::Item {
            item: ItemId::BUTTERFLY,
        },
        Cheat::ApplyModifier {
            target: Target::None,
            spec: ModifierSpec::NOMINAL,
            ticks: 10,
        },
        Cheat::ClearModifiers {
            target: Target::None,
        },
        Cheat::LevelBots { count: 1 },
        Cheat::Wtf { on: true },
        Cheat::Respawn,
        Cheat::CreateHero {
            hero: HeroId::PUDGE,
            enemy: true,
            at,
        },
        Cheat::SpawnCreeps,
        Cheat::CreepSpawning { on: false },
        Cheat::SpawnNeutrals,
        Cheat::KillCreeps {
            which: CreepSide::All,
        },
        Cheat::StartGame,
        Cheat::AllVision { on: true },
        Cheat::Invulnerable { on: true },
        Cheat::Teleport { at },
        Cheat::ResetHero,
        Cheat::TimeOfDay { night: false },
        Cheat::CreateCreeps { enemy: true, at },
        Cheat::Destroy {
            target: Target::None,
        },
        Cheat::LearnAbility { slot: 0 },
        Cheat::ToggleUpgrade { scepter: false },
        Cheat::RefreshHero {
            spells: true,
            health: true,
        },
    ];

    let (mut plain, [p_hero]) = TestServer::builder()
        .map(DEMO_ID)
        .cheats(false)
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    assert!(!plain.session(p_hero).statics().metadata().cheats);
    for c in cmds {
        expect_cheat_rejected(&mut plain, p_hero, Order::Cheat { cheat: c }, Rj::NoCheats);
    }

    let (mut s, [hero]) = TestServer::builder()
        .map(DEMO_ID)
        .cheats(true)
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    assert!(s.session(hero).statics().metadata().cheats);
    for c in cmds {
        assert!(
            s.server_admission(hero, None, Order::Cheat { cheat: c }, false)
                .is_ok()
        );
    }

    s.hero(hero).suicide();
    assert!(!s.is_alive(hero));
    for c in cmds {
        let want_dead = matches!(
            c,
            Cheat::Teleport { .. }
                | Cheat::Destroy { .. }
                | Cheat::LearnAbility { .. }
                | Cheat::ToggleUpgrade { .. }
                | Cheat::RefreshHero { .. }
                | Cheat::ApplyModifier { .. }
                | Cheat::ClearModifiers { .. }
        );
        let res = s.server_admission(hero, None, Order::Cheat { cheat: c }, false);
        assert_eq!(
            res,
            if want_dead { Err(Rj::HeroDead) } else { Ok(()) },
            "{c:?}"
        );
    }
}

#[test]
fn cheat_gold_levels_item_wtf_refresh_and_reset_hero() {
    let demo_mid = rules::DEMO_LANE_CORNERS[1];
    let (mut s, [hero]) = TestServer::builder()
        .map(DEMO_ID)
        .no_creeps()
        .seats([Seat::rad(HeroId::SHADOW_FIEND).at(demo_mid)])
        .build();

    let g0 = s.player(hero).gold();
    s.hero(hero).add_gold(500);
    assert_eq!(s.player(hero).gold(), g0 + 500);
    s.hero(hero).add_gold(-100_000);
    assert_eq!(s.player(hero).gold(), 0);

    let mark = s.checkpoint();
    s.hero(hero).cheat(Cheat::Levels { count: 3 });
    assert_eq!((s.player(hero).level, s.view(hero).level), (4, 4));
    assert_eq!(
        s.events_for(hero)
            .since(mark)
            .all()
            .filter(|e| matches!(e.kind, EventKind::LevelUp { .. }))
            .count(),
        3
    );
    s.hero(hero).cheat(Cheat::Levels { count: 100 });
    assert_eq!(s.player(hero).level, rules::HERO_MAX_LEVEL);

    let g_before = s.player(hero).gold();
    let mark_it = s.checkpoint();
    s.hero(hero).item(ItemId::BUTTERFLY);
    assert!(s.view(hero).has_item(ItemId::BUTTERFLY) && s.player(hero).gold() == g_before);
    assert!(
        s.events_for(hero)
            .since(mark_it)
            .find(|ev| matches!(
                ev,
                EventKind::ItemBought {
                    item: ItemId::BUTTERFLY,
                    ..
                }
            ))
            .is_some()
    );

    s.hero(hero).learn(Ab::RAZE_NEAR, 1);
    let full_cost = ability_mana_cost(Ab::RAZE_NEAR, 1);
    s.hero(hero).cast(Ab::RAZE_NEAR).until_cast();
    s.expect_cooldown(hero, Ab::RAZE_NEAR);
    s.wtf(true);
    assert!(s.view(hero).ability_ready(Ab::RAZE_NEAR));
    assert_eq!(s.view(hero).ability(Ab::RAZE_NEAR).mana_cost, Some(0));
    s.wtf(false);
    assert_eq!(
        s.view(hero).ability(Ab::RAZE_NEAR).mana_cost,
        Some(full_cost)
    );

    s.hero(hero)
        .set_pools(10, 50)
        .cast(Ab::RAZE_NEAR)
        .until_cast();
    s.hero(hero).refresh();
    assert_eq!(
        (s.view(hero).hp, s.view(hero).mana),
        (s.view(hero).max_hp, s.view(hero).max_mana)
    );
    assert!(s.view(hero).ability_ready(Ab::RAZE_NEAR));
    let g_state = s.glyph_state(hero, Team::Radiant).unwrap();
    assert!(g_state.charges.unwrap() >= 1 && g_state.ready_after == Some(0.s()));

    s.hero(hero).reset_hero();
    assert_eq!(
        (
            s.player(hero).level,
            s.player(hero).xp,
            s.player(hero).gold()
        ),
        (1, 0, rules::STARTING_GOLD)
    );
    assert!(!s.view(hero).has_item(ItemId::BUTTERFLY));
    assert!(s.view(hero).pos.within(
        fountain_landing_aim(map_of(DEMO_ID), Team::Radiant),
        rules::units(400)
    ));
}

#[test]
fn cheat_respawn_invulnerable_all_vision_create_hero_and_level_bots() {
    let map = map_of(DOTA_ID);
    let (home, spawn_spot, far) = (
        fountain_landing_aim(map, Team::Radiant),
        hero_start_pos(map, Team::Radiant),
        fountain_landing_aim(map, Team::Dire),
    );
    let (mut s, [hero, dire_seat]) = TestServer::builder()
        .with_fog()
        .no_creeps()
        .seats([Seat::rad(HeroId::SHADOW_FIEND), Seat::dire(HeroId::AXE)])
        .build();

    s.hero(hero).at(ARENA_WEST).stop().suicide().respawn();
    assert!(s.is_alive(hero) && s.view(hero).pos.within(spawn_spot, rules::units(500)));

    let id_before = s.view(hero).id;
    s.hero(hero).at(ARENA_WEST).set_pools(10, 50).respawn();
    assert_eq!(
        (s.view(hero).id, s.view(hero).hp),
        (id_before, s.view(hero).max_hp)
    );
    assert!(s.view(hero).pos.within(home, rules::units(400)));

    // Invulnerable persists across death/respawn; disabling leaves fountain invuln until command.
    s.hero(hero).invulnerable(true);
    assert!(s.view(hero).is_invulnerable());
    s.hero(hero).suicide().respawn();
    assert!(s.view(hero).is_invulnerable());
    s.hero(hero).invulnerable(false);
    assert!(s.view(hero).is_invulnerable());
    s.hero(hero).stop();
    assert!(!s.view(hero).is_invulnerable());

    // AllVision reveals fogged enemy; CreateHero + LevelBots levels only bots.
    assert!(!s.can_see(hero, dire_seat));
    s.hero(hero).create_hero(HeroId::PUDGE, true, far);
    s.all_vision(true);
    assert!(s.can_see(hero, dire_seat));
    let bot = s.require_unit(hero, |u| u.hero == Some(HeroId::PUDGE));
    assert_eq!(s.unit_view(bot).team, Team::Dire);
    assert!(s.unit_view(bot).pos.within(far, rules::units(400)));
    s.level_bots(4);
    assert_eq!(
        (
            s.unit_view(bot).level,
            s.player(hero).level,
            s.player(dire_seat).level
        ),
        (5, 1, 1)
    );
    s.all_vision(false);
    assert!(!s.can_see(hero, dire_seat));

    // Created hero stands idle without auto-attacking, even after teleport.
    s.all_vision(true);
    s.hero(hero).at(ARENA_WEST).stop();
    let enemy_bot =
        s.spawn_created_hero(hero, HeroId::SHADOW_FIEND, true, offset(ARENA_WEST, 120, 0));
    let mark = s.checkpoint();
    let bot_pos = s.unit_view(enemy_bot).pos;
    s.advance(2.s());
    assert!(
        s.events_for(hero)
            .since(mark)
            .find(|ev| matches!(ev, EventKind::Damaged { source: Some(src), .. } if *src == enemy_bot.id()))
            .is_none()
    );
    assert_eq!(s.unit_view(enemy_bot).pos, bot_pos);
    s.unit(enemy_bot).at(offset(ARENA_WEST, 180, 0));
    s.advance(1.s());
    assert!(
        s.events_for(hero)
            .since(mark)
            .find(|ev| matches!(ev, EventKind::Damaged { source: Some(src), .. } if *src == enemy_bot.id()))
            .is_none()
    );
}

#[test]
fn cheat_creeps_start_game_time_of_day_and_neutrals() {
    let demo_mid = rules::DEMO_LANE_CORNERS[1];
    let (mut s, [hero]) = TestServer::builder()
        .map(DEMO_ID)
        .all_vision(true)
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    s.spawn_creeps();
    assert_eq!(
        (
            s.lane_creeps(hero, Team::Radiant).len(),
            s.lane_creeps(hero, Team::Dire).len()
        ),
        (4, 4)
    );
    s.kill_creeps(CreepSide::Radiant);
    assert_eq!(
        (
            s.lane_creeps(hero, Team::Radiant).len(),
            s.lane_creeps(hero, Team::Dire).len()
        ),
        (0, 4)
    );
    s.kill_creeps(CreepSide::All);

    s.create_creeps(hero, true, demo_mid);
    assert_eq!(s.lane_creeps(hero, Team::Dire).len(), 4);
    s.kill_creeps(CreepSide::All);

    s.start_game();
    assert!(!s.is_night() && s.clock_secs() == 0);
    assert_eq!(
        s.lane_creeps(hero, Team::Radiant).len() + s.lane_creeps(hero, Team::Dire).len(),
        8
    );
    s.time_of_day(true);
    assert!(s.is_night());
    s.time_of_day(true);
    assert!(s.is_night());
    s.advance(300.s());
    assert!(!s.is_night());

    let (mut sf, [_]) = TestServer::arena([Seat::rad(HeroId::SHADOW_FIEND)])
        .with_spectator()
        .build();
    let count_n = |s: &TestServer| {
        s.full_view()
            .units()
            .filter(|u| u.kind == Uk::CreepNeutral)
            .count()
    };
    assert_eq!(count_n(&sf), 0);
    sf.spawn_neutrals();
    assert!(count_n(&sf) > 0);
    sf.kill_creeps(CreepSide::Neutral);
    assert_eq!(count_n(&sf), 0);
}

#[test]
fn modifier_cheat_validation_targeting_expiry_replace_and_mana_scaling() {
    let (mut s, [rad, dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND)
            .learn(Ab::RAZE_NEAR, 1)
            .item(ItemId::BUTTERFLY),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .fixed_respawn(0.5.s())
    .build();

    let bad_edits: [fn(&mut ModifierSpec); 14] = [
        |m| m.magic_resist = ModifierSpec::MAX_RESIST + 1,
        |m| m.status_resist = -1,
        |m| m.status_resist = ModifierSpec::MAX_STATUS_RESIST + 1,
        |m| m.physical_damage = ModifierSpec::MIN_SCALE - 1,
        |m| m.magic_damage = ModifierSpec::MAX_SCALE + 1,
        |m| m.pure_damage = 0,
        |m| m.cooldown_rate = ModifierSpec::MIN_SCALE - 1,
        |m| m.mana_cost_rate = ModifierSpec::MAX_SCALE + 1,
        |m| m.move_speed = ModifierSpec::MIN_SCALE - 1,
        |m| m.max_hp = ModifierSpec::MAX_SCALE + 1,
        |m| m.max_mana = ModifierSpec::MIN_SCALE - 1,
        |m| m.gold_income = ModifierSpec::MAX_SCALE + 1,
        |m| m.attack_speed = ModifierSpec::MAX_ATTACK_SPEED + 1,
        |m| m.attack_speed = -ModifierSpec::MAX_ATTACK_SPEED - 1,
    ];
    for edit in bad_edits {
        let mut spec = sample_spec();
        edit(&mut spec);
        expect_cheat_rejected(&mut s, rad, apply_mod(Target::None, spec, 10), Rj::BadCheat);
    }
    for ticks in [0, MAX_MODIFIER_TICKS + 1] {
        expect_cheat_rejected(
            &mut s,
            rad,
            apply_mod(Target::None, sample_spec(), ticks),
            Rj::BadCheat,
        );
        let stun = Order::Cheat {
            cheat: Cheat::Stun {
                target: Target::None,
                ticks,
            },
        };
        expect_cheat_rejected(&mut s, rad, stun, Rj::BadCheat);
    }
    let max_mod = apply_mod(Target::None, sample_spec(), MAX_MODIFIER_TICKS);
    let max_stun = Order::Cheat {
        cheat: Cheat::Stun {
            target: Target::None,
            ticks: MAX_MODIFIER_TICKS,
        },
    };
    assert!(s.server_admission(rad, None, max_mod, false).is_ok());
    assert!(s.server_admission(rad, None, max_stun, false).is_ok());

    let pos_mod = apply_mod(Target::Pos(ARENA_WEST), sample_spec(), 10);
    expect_cheat_rejected(&mut s, rad, pos_mod, Rj::WrongTargetKind);
    let bogus_unit = Target::Unit(EntityId {
        idx: 999,
        generation: 3,
    });
    expect_cheat_rejected(
        &mut s,
        rad,
        apply_mod(bogus_unit, sample_spec(), 10),
        Rj::UnknownTarget,
    );

    // Targeted modifier lands only on target, lifts on expiry, replaces prior, clears idempotently.
    let (dire_hp0, rad_hp0) = (s.view(dire).max_hp, s.view(rad).max_hp);
    s.hero(rad)
        .apply_modifier(dire, mod_spec(|m| m.max_hp = 15_000), 0.2.s());
    assert!(s.view(dire).max_hp > dire_hp0 && s.view(rad).max_hp == rad_hp0);
    s.wait_until(0.5.s(), "modifier expires", |s| {
        s.view(dire).max_hp == dire_hp0
    });

    let base_as = s.view(rad).attack_speed;
    s.hero(rad)
        .apply_modifier(Target::None, mod_spec(|m| m.attack_speed = 600), 5.s());
    assert_eq!(s.view(rad).attack_speed - base_as, 600);
    s.hero(rad)
        .apply_modifier(Target::None, mod_spec(|m| m.max_hp = 12_000), 5.s());
    assert_eq!(s.view(rad).attack_speed, base_as);
    s.hero(rad)
        .clear_modifiers(Target::None)
        .clear_modifiers(Target::None);
    assert_eq!(s.view(rad).max_hp, rad_hp0);

    // Scaled mana cost shown, spent on cast, cleared on death (kept kit nominal & respawn clean).
    let full_mana = ability_mana_cost(Ab::RAZE_NEAR, 1);
    s.hero(rad)
        .apply_modifier(Target::None, mod_spec(|m| m.mana_cost_rate = 5_000), 30.s());
    assert_eq!(
        s.view(rad).ability(Ab::RAZE_NEAR).mana_cost,
        Some(full_mana / 2)
    );
    let m0 = s.view(rad).mana;
    s.hero(rad).cast(Ab::RAZE_NEAR).until_cast();
    // Half the cost is spent; the cast point's regeneration gives back under one mana.
    assert!((full_mana / 2 - 1..=full_mana / 2).contains(&(m0 - s.view(rad).mana)));

    s.hero(rad).suicide();
    assert_eq!(
        s.player(rad).kit.as_ref().unwrap().abilities[0].mana_cost,
        Some(full_mana)
    );
    s.wait_for_respawn(rad, 2.s());
    assert_eq!(
        s.view(rad).ability(Ab::RAZE_NEAR).mana_cost,
        Some(full_mana)
    );
}

#[test]
fn modifier_cheat_gold_income_scales_kill_and_assist_only() {
    let (mut s, [killer, victim]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND).item(ItemId::BUTTERFLY),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ])
    .at_game_time(1)
    .build();

    let g0 = s.player(killer).gold();
    s.hero(killer)
        .apply_modifier(Target::None, mod_spec(|m| m.gold_income = 15_000), 30.s());
    assert_eq!(s.player(killer).gold(), g0);

    // Passive gold unscaled.
    let g_p0 = s.player(killer).gold();
    s.advance(0.75.s());
    assert!(s.player(killer).gold() - g_p0 <= 1);

    // Sell refund unscaled 50%.
    s.hero(killer)
        .at(fountain_landing_aim(map_of(DOTA_ID), Team::Radiant));
    s.advance(11.s());
    let g_sell0 = s.player(killer).gold();
    s.hero(killer).sell(ItemId::BUTTERFLY);
    let bfly_cost = ITEMS[usize::from(ItemId::BUTTERFLY.0)].cost;
    // Half the price back; passive income pays a gold every 20 ticks, at most one in the tick
    // the sale takes.
    assert!(
        (0..=1).contains(&(s.player(killer).gold() - g_sell0 - bfly_cost * rules::SELL_PCT / 100))
    );

    // Kill bounty + assist share scaled 1.5x.
    s.hero(killer).at(ARENA_WEST);
    s.hero(victim)
        .at(offset(ARENA_WEST, 150, 0))
        .set_pools(1, 0);
    let (g_kill0, t_kill0) = (s.player(killer).gold(), s.game_time());
    let k_nw = s.player(killer).current_net_worth.unwrap();
    let v_nw = s.player(victim).current_net_worth.unwrap();
    let loss = (v_nw / rules::DEATH_GOLD_LOSS_SHARE).min(s.player(victim).gold());
    let fallen_nw = v_nw - loss;
    let kb = hero_bounty(1, 0, true) * 15_000 / 10_000;
    let ag = assist_gold(fallen_nw, 1, i64::from(k_nw + kb), i64::from(fallen_nw));
    let expected = kb + ag * 15_000 / 10_000;
    let mark = s.checkpoint();
    s.hero(killer).attack(victim).until_hit();
    s.wait_death(victim);
    // On top of the bounty, the unscaled passive gold of the ticks the kill took at
    // `PASSIVE_GOLD_PER_MINUTE` (phase-shifted by at most one gold).
    let rate = u64::from(s.tick_rate().per_second());
    let ticks =
        ((s.game_time() - t_kill0).as_nanos() * u128::from(rate) + 500_000_000) / 1_000_000_000;
    let denom = 60 * rate;
    let scaled =
        u64::try_from(ticks).expect("elapsed ticks fit u64") * rules::PASSIVE_GOLD_PER_MINUTE;
    let passive = (scaled / denom) as i32..=scaled.div_ceil(denom) as i32;
    assert!(passive.contains(&(s.player(killer).gold() - g_kill0 - expected)));
    assert!(has_ev(&s, killer, mark, |ev| matches!(
        ev,
        EventKind::Died { bounty: Some(b), .. } if *b == expected
    )));
}

#[test]
fn client_session_ledger_standing_orders_and_tp_events() {
    let (mut s, [rad, _]) = TestServer::builder()
        .preset(RulePreset::SoloMid)
        .with_replay_parity()
        .seats([
            Seat::rad(HeroId::SHADOW_FIEND)
                .item(ItemId::HEALING_SALVE)
                .learn(Ab::RAZE_NEAR, 1),
            Seat::dire(HeroId::SHADOW_FIEND),
        ])
        .build();

    let bogus = IssuedOrder::hero(Order::Attack {
        target: Target::Unit(EntityId {
            idx: 9_000,
            generation: 1,
        }),
    });
    s.hero(rad).try_order(bogus.order).expect_any_rejected();
    assert!(!s.session(rad).ledger().repeats(bogus));

    let home = s.view(rad).pos;
    let walk = Order::Move {
        target: Target::Pos(offset(home, 1_500, 1_500)),
    };
    s.hero(rad).order(walk);
    s.advance(150.ms());
    assert_eq!(standing_order(&s, rad), Some(walk));

    s.hero(rad)
        .set_pools(50, 100)
        .use_item_on(ItemId::HEALING_SALVE, rad)
        .until_cast();
    assert_eq!(standing_order(&s, rad), Some(walk));
    s.hero(rad).cast(Ab::RAZE_NEAR).until_completed();
    assert_eq!(standing_order(&s, rad), Some(walk));

    let dir_move = Order::MoveDirection {
        toward: offset(home, 0, 700),
    };
    s.hero(rad).order(dir_move);
    assert_eq!(standing_order(&s, rad), Some(dir_move));
    assert!(!s.session(rad).ledger().repeats(IssuedOrder::hero(walk)));

    // Cancelled TP emits Teleported(landed=false); completed TP emits Teleported(landed=true) & clears ledger.
    let tp_ev = |want| move |ev: &EventKind| matches!(ev, EventKind::Teleported { slot: SlotId(0), landed } if *landed == want);
    let t1 = s.tower(rad, Team::Radiant, rules::LANE_MID, 1);
    s.hero(rad).refresh();
    let mark_tp = s.checkpoint();
    s.hero(rad).use_item_on(ItemId::TOWN_PORTAL_SCROLL, t1);
    s.advance(0.4.s());
    s.hero(rad).stop();
    assert!(has_ev(&s, rad, mark_tp, tp_ev(false)));

    s.hero(rad)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .refresh()
        .order(walk);
    let mark_tp2 = s.checkpoint();
    s.hero(rad).use_item_on(ItemId::TOWN_PORTAL_SCROLL, t1);
    s.wait_until(6.s(), "TP scroll lands", |s| {
        has_ev(s, rad, mark_tp2, tp_ev(true))
    });
    assert_eq!(standing_order(&s, rad), None);
}

#[test]
fn client_session_attack_launch_bursts_do_not_evict_recent_events() {
    let (s, [rad, _]) = sf_solomid();
    let (statics, base_view) = (
        s.session(rad).statics().clone(),
        s.view_of(rad).as_view().clone(),
    );

    for skipped in [false, true] {
        let mut cs = BotSession::new(sf_session(&statics, Some(AckPolicy::Never)));
        cs.ingest_snapshot(base_view.clone(), &mut ()).unwrap();
        cs.ingest_events(base_view.tick, &[], &mut ()).unwrap();
        let attacker = cs.own_hero().unwrap().id;
        let cast_ev = EventKind::AbilityCast {
            caster: attacker,
            ability: Ab::RAZE_NEAR,
            point: None,
            target: None,
            facing: None,
            level: None,
            audience: None,
        };
        let v1 = later(&base_view, 1);
        cs.ingest_snapshot(v1.clone(), &mut ()).unwrap();
        cs.ingest_events(v1.tick, &[cast_ev], &mut ()).unwrap();
        let before = cs.recent_events().clone();
        let mut v2 = later(cs.current().unwrap(), if skipped { 2 } else { 1 });
        let launch_t = if skipped { v2.tick - 1 } else { v2.tick };
        let burst = vec![
            EventKind::AttackLaunched {
                attacker,
                target: None
            };
            MAX_RECENT_EVENTS
        ];
        if skipped {
            v2.skipped_ticks = vec![SkippedTick {
                tick: launch_t,
                events: burst,
            }];
            let v2_tick = v2.tick;
            cs.ingest_snapshot(v2, &mut ()).unwrap();
            cs.ingest_events(v2_tick, &[], &mut ()).unwrap();
        } else {
            let v2_tick = v2.tick;
            cs.ingest_snapshot(v2, &mut ()).unwrap();
            cs.ingest_events(v2_tick, &burst, &mut ()).unwrap();
        }
        assert_eq!(cs.recent_events(), &before);
        assert_eq!(
            cs.entity(attacker).unwrap().last_attack_launched,
            Some(AttackLaunchObservation {
                tick: launch_t,
                target: None
            })
        );
    }
}

#[test]
fn client_session_hostile_snapshot_validation_rejects_tampering() {
    let (mut s, [rad, _]) = sf_solomid();
    let (statics, base_view) = (
        s.session(rad).statics().clone(),
        s.view_of(rad).as_view().clone(),
    );
    let make_session = || {
        let mut cs = sf_session(&statics, Some(AckPolicy::Never));
        fold_view(&mut cs, base_view.clone()).unwrap();
        cs
    };

    let eid = |idx| EntityId { idx, generation: 1 };
    let missile = |idx| ProjectileView {
        id: eid(idx),
        pos: Vec2::ZERO,
        facing: Angle::default(),
        team: Team::Radiant,
        source: None,
        target: None,
        inflictor: None,
        seen_by: None,
        model: None,
        disjointable: false,
        homing: false,
    };
    let loot = |idx| LootView {
        level: 1,
        id: eid(idx),
        pos: Vec2::ZERO,
        item: ItemId::HEALING_SALVE,
        charges: None,
        seen_by: None,
    };
    for ids in [[1, 2, 3], [1, 3, 2], [3, 2, 1], [1, 2, 2]] {
        let (mut cs1, mut v1) = (make_session(), later(&base_view, 1));
        v1.projectiles = ids.map(missile).to_vec();
        assert_eq!(fold_view(&mut cs1, v1).is_ok(), ids == [1, 2, 3]);
        let (mut cs2, mut v2) = (make_session(), later(&base_view, 1));
        v2.loot = ids.map(loot).to_vec();
        assert_eq!(fold_view(&mut cs2, v2).is_ok(), ids == [1, 2, 3]);
    }

    let (mut cs, mut v) = (make_session(), later(&base_view, 1));
    let eff = EffectView {
        effective_controls: 0,
        id: Ef(0),
        ticks_left: None,
        stacks: None,
        caster: None,
        inflictor: None,
        ticks_total: None,
    };
    v.units
        .iter_mut()
        .find(|u| u.kind == Uk::Hero)
        .unwrap()
        .effects = vec![eff; rules::MAX_EFFECTS_PER_UNIT];
    assert_eq!(fold_view(&mut cs, v.clone()), Ok(()));
    let mut v2 = later(&v, 1);
    v2.units
        .iter_mut()
        .find(|u| u.kind == Uk::Hero)
        .unwrap()
        .effects
        .push(eff);
    assert!(matches!(
        fold_view(&mut cs, v2),
        Err(SessionError::LimitExceeded { .. })
    ));

    let fold_edits: [ViewEdit; 2] = [
        |v| v.felled_trees = vec![3, 1],
        |v| {
            let shelf = |team| StockView {
                team,
                item: ItemId::HEALING_SALVE,
                left: 1,
                max: 1,
                restock_left: 0,
            };
            v.stock = vec![shelf(Team::Dire), shelf(Team::Radiant)];
        },
    ];
    for edit in fold_edits {
        let (mut cs, mut v) = (make_session(), later(&base_view, 1));
        edit(&mut v);
        assert!(fold_view(&mut cs, v).is_err());
    }

    let observer_edits: [ViewEdit; 3] = [
        |v| v.units.reverse(),
        |v| v.tick = 0,
        |v| {
            v.aggro.push(AggroView {
                unit: EntityId {
                    idx: 99_999,
                    generation: 1,
                },
                target: Some(EntityId {
                    idx: 99_998,
                    generation: 1,
                }),
                swing: None,
                returning: false,
                held_for: None,
                draw_wait: None,
                engaged: false,
                aggressive: false,
                chasing: false,
            });
        },
    ];
    for edit in observer_edits {
        let mut cs = make_session();
        let msg = ServerMsg::Snapshot {
            view: later(&base_view, 1),
        };
        assert!(matches!(
            cs.ingest(msg, &mut Reshape(edit)),
            Err(IngestError::Session(_))
        ));
    }

    // Untagged extra own-hero copy (missing ILLUSION effect) rejected with AmbiguousOwnHero.
    s.hero(rad).item(ItemId::MANTA);
    let _ = s.spawn_manta_illusions(rad);
    let mut bad = s.view_of(rad).as_view().clone();
    bad.units
        .iter_mut()
        .find(|u| u.is_illusion)
        .unwrap()
        .effects
        .retain(|e| e.id != Ef::ILLUSION);
    let mut cs = sf_session(&statics, Some(AckPolicy::Never));
    assert!(matches!(
        cs.ingest_snapshot(bad, &mut ()),
        Err(IngestError::Session(SessionError::AmbiguousOwnHero { .. }))
    ));
}

#[test]
fn client_session_lair_snapshot_validation() {
    let (sl, [lrad]) = TestServer::builder()
        .no_creeps()
        .rule(|r| r.objectives = ObjectiveSet::of(ObjectiveKind::Roshan))
        .seats([Seat::rad(HeroId::SHADOW_FIEND)])
        .build();
    let (lstat, lview) = (
        sl.session(lrad).statics().clone(),
        sl.view_of(lrad).as_view().clone(),
    );
    let cases: [(ViewEdit, SessionError); 5] = [
        (
            |v| v.lairs[0].falls = 1,
            SessionError::Stream("lair fall count and time disagree"),
        ),
        (|v| v.lairs[0].lair = 255, SessionError::LairOutOfRange(255)),
        (
            |v| v.lairs[0].fell_at = Some(v.game_tick() + 1),
            SessionError::LairTimeOutOfRange(0),
        ),
        (
            |v| v.lairs[0].alive_known_by.dire = true,
            SessionError::LairAudience(0),
        ),
        (
            |v| v.lairs.push(v.lairs[0]),
            SessionError::Stream("lair records are not strictly sorted by map index"),
        ),
    ];
    for (edit, want) in cases {
        let mut cs1 = sf_session(&lstat, None);
        let mut v = lview.clone();
        edit(&mut v);
        assert!(
            matches!(cs1.ingest_snapshot(v, &mut ()), Err(IngestError::Session(ref e)) if *e == want)
        );

        let mut cs2 = sf_session(&lstat, None);
        assert!(
            matches!(cs2.ingest_snapshot(lview.clone(), &mut Reshape(edit)), Err(IngestError::Session(ref e)) if *e == want)
        );
    }
}

#[test]
fn client_inbox_does_not_fold_events_across_spectator_viewer_switch() {
    let (s, [axe, lion]) =
        TestServer::arena([Seat::rad(HeroId::AXE), Seat::dire(HeroId::LION).east(250)])
            .with_replay_parity()
            .build();
    let mut session =
        ClientSession::spectator(s.session(axe).statics().clone(), SessionOptions::default());
    let mut inbox = Inbox::default();
    let (base_rad, base_dire, rad_hero) = (
        (*s.view_of(axe)).clone(),
        (*s.view_of(lion)).clone(),
        s.view(axe).id,
    );

    for step in 1u32..=34 {
        let mut rad = base_rad.clone();
        rad.tick = base_rad.tick + step;
        rad.viewer = Some(Team::Radiant);
        inbox
            .push(ServerMsg::Snapshot { view: rad.clone() })
            .unwrap();
        let events = if step == 34 {
            vec![EventKind::LevelUp {
                unit: rad_hero,
                level: 2,
            }]
        } else {
            Vec::new()
        };
        inbox
            .push(ServerMsg::Events {
                tick: rad.tick,
                events,
            })
            .unwrap();
    }
    let mut dire = base_dire;
    dire.tick = base_rad.tick + 35;
    dire.viewer = Some(Team::Dire);
    inbox.push(ServerMsg::Snapshot { view: dire }).unwrap();
    inbox
        .push(ServerMsg::Events {
            tick: base_rad.tick + 35,
            events: Vec::new(),
        })
        .unwrap();

    for msg in inbox.take_all() {
        session.ingest(msg, &mut ()).unwrap();
    }
    assert!(
        !session
            .recent_events()
            .iter()
            .any(|ev| matches!(ev.kind, EventKind::LevelUp { unit, level: 2 } if unit == rad_hero))
    );
}

#[test]
fn client_session_chat_and_passive_slot_admission() {
    // 1. Session ingests Heard for both a dead ally (respawn_left > 0) and an alive fogged enemy.
    let (mut s, [rad, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE),
        Seat::dire(HeroId::AXE).at(arena_east(4000)),
    ])
    .with_fog()
    .build();
    s.hero(rad).suicide();
    let snap = s.view_of(rad).as_view().clone();
    assert!(snap.players[0].respawn_left > 0 && snap.players[0].unit.is_some());
    assert!(snap.players[1].respawn_left == 0 && snap.players[1].unit.is_none());

    let mut session = s.session(rad).clone();
    for (slot, to, text, expect_dead) in [
        (SlotId(0), Audience::Team, "dead ally", true),
        (SlotId(1), Audience::All, "alive fogged enemy", false),
    ] {
        let msg = ServerMsg::Heard(Heard {
            tick: Some(snap.tick),
            from: Speaker::Seat(slot),
            line: Line {
                to,
                body: Body::Text(text.to_string()),
            },
        });
        assert!(matches!(
            session.ingest(msg, &mut ()),
            Ok(dotaoss_client::Ingested::Passed(_))
        ));
        let player = session.current().unwrap().player(slot).unwrap();
        assert_eq!(player.respawn_left > 0, expect_dead);
    }

    // 2. Passive Great Cleave is refused while active Storm Hammer is admitted on the server.
    let (s2, [sven, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(2)
            .skills(&[(Ab::STORM_BOLT, 1), (Ab::GREAT_CLEAVE, 1)]),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .build();
    let storm_slot = s2.view(sven).ability_slot(Ab::STORM_BOLT);
    let cleave_slot = s2.view(sven).ability_slot(Ab::GREAT_CLEAVE);
    assert!(s2.view(sven).ability(Ab::GREAT_CLEAVE).passive);
    let foe_id = s2.entity_of(sven, foe).unwrap();
    let cast_storm = Order::Cast {
        slot: storm_slot,
        target: Target::Unit(foe_id),
    };
    assert!(
        !s2.session(sven)
            .admission_facts()
            .unwrap()
            .admit(None, cast_storm, false)
            .is_illegal()
    );
    assert_eq!(s2.server_admission(sven, None, cast_storm, false), Ok(()));
    assert_eq!(
        s2.assert_exact_parity(
            sven,
            None,
            Order::Cast {
                slot: cleave_slot,
                target: Target::None,
            },
            false,
        ),
        dotaoss_core::admission::Verdict::Illegal(Rj::NotCastable)
    );
}
