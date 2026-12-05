use bota_proto::{
    AbilityId as Ab, AbilitySlot, Cheat, DamageKind, EffectId as Ef, EffectView, EntityId, Fixed,
    HeroId, Inflictor, ItemId, ItemSlot, Order, ReplayRecord, ServerMsg, SlotId, StatusFlags,
    Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::project::TeamProjector;

use crate::harness::{ContractHarness, MAP0, config_for, pick};

struct Arena {
    game: ContractHarness,
    start: ReplayRecord,
    foe: usize,
}

impl Arena {
    fn new(caster: HeroId, ally: Option<HeroId>) -> Self {
        Self::with_opponent(caster, ally, HeroId::AXE, true)
    }

    fn with_opponent(
        caster: HeroId,
        ally: Option<HeroId>,
        opponent: HeroId,
        immortal: bool,
    ) -> Self {
        let mut picks = vec![pick(0, Team::Radiant, caster)];
        if let Some(ally) = ally {
            picks.push(pick(1, Team::Radiant, ally));
        }
        let foe = picks.len();
        picks.push(pick(foe as u8, Team::Dire, opponent));
        let mut cfg = config_for(MAP0, picks, true);
        cfg.immortal_heroes = immortal;
        cfg.neutral_items = true;
        let start = ReplayRecord::Msg(ServerMsg::MatchStart { info: cfg.info() });
        let mut game = ContractHarness::new(cfg);
        let center = Vec2::from_ints(7500, 7500);
        game.cheat(0, Cheat::CreepSpawning { on: false });
        game.cheat(0, Cheat::Levels { count: 29 });
        game.cheat(0, Cheat::MaxAbilities);
        game.cheat(0, Cheat::Refresh);
        for seat in 0..=foe {
            let offset = if seat == foe { 450 } else { 100 * seat as i32 };
            game.cheat(
                seat,
                Cheat::Teleport {
                    at: center + Vec2::from_ints(offset, 0),
                },
            );
        }
        // A Gem-like reveal makes a hidden body observably different from normal invisibility.
        for team in [Team::Radiant, Team::Dire] {
            game.local.world_mut().add_fow_viewer_with_truesight(
                team,
                center,
                1800,
                Fixed::from_int(1800),
                900,
            );
        }
        game.step_idle(1);
        Self { game, start, foe }
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.game.sessions[seat]
            .own_hero()
            .expect("owner can still select the hero")
    }

    fn slot(&self, seat: usize, ability: Ab) -> AbilitySlot {
        let index = self
            .hero(seat)
            .abilities
            .iter()
            .position(|slot| slot.id == ability)
            .unwrap_or_else(|| panic!("seat {seat} has {ability:?}"));
        AbilitySlot(index as u8)
    }

    fn target(&self, viewer: usize, seat: usize) -> EntityId {
        let entity = self.game.local.hero_of(seat).expect("live hero");
        self.game
            .handle_of(viewer, entity)
            .expect("target in sight")
    }

    fn cast(&mut self, seat: usize, ability: Ab, target: Target) {
        let slot = self.slot(seat, ability);
        let order = Order::Cast { slot, target };
        assert_eq!(
            self.game.server_admission(seat, None, order),
            Ok(()),
            "{ability:?} cast fixture"
        );
        self.game.step_orders(&[(seat, None, order)]);
    }

    fn stand(&mut self, seat: usize) {
        let entity = self.game.local.hero_of(seat).expect("live hero");
        let world = self.game.local.world_mut();
        world.target.remove(entity);
        world.forget_walk(entity);
        world.set_order(entity, bota_server::game::UnitOrder::Stand);
    }

    fn use_item(&mut self, item: ItemId, target: Target) {
        self.game.cheat(0, Cheat::Item { item });
        let slot = self
            .hero(0)
            .items
            .iter()
            .position(|slot| slot.is_some_and(|slot| slot.id == item))
            .expect("the granted item is carried");
        self.game.step_orders(&[(
            0,
            None,
            Order::Use {
                slot: ItemSlot(slot as u8),
                target,
            },
        )]);
    }

    fn upgrade(&mut self, scepter: bool) {
        self.game.cheat(0, Cheat::ToggleUpgrade { scepter });
    }

    fn effect(&self, seat: usize, effect: Ef) -> Option<&EffectView> {
        self.game.sessions[seat]
            .own_hero()?
            .effects
            .iter()
            .find(|held| held.id == effect)
    }

    fn wait_for_effect(&mut self, seat: usize, effect: Ef) {
        for _ in 0..180 {
            if self.effect(seat, effect).is_some() {
                return;
            }
            self.game.step_idle(1);
        }
        panic!("seat {seat} never acquired {effect:?}");
    }

    fn settle_effect(&mut self, seat: usize, effect: Ef) {
        for _ in 0..240 {
            if self.effect(seat, effect).is_none() {
                return;
            }
            self.game.step_idle(1);
        }
        panic!("seat {seat} never lost {effect:?}");
    }

    fn body_in_the_way(
        &mut self,
        mover: usize,
        through: usize,
    ) -> Option<bota_server::game::Entity> {
        let from = self.hero(mover).pos;
        let through = self.hero(through).pos;
        let entity = self.game.local.hero_of(mover).unwrap();
        let world = self.game.local.world_mut();
        world.lay_bodies();
        world.body_in_the_way(entity, from, through)
    }

    fn assert_duration(&self, seat: usize, effect: Ef, ticks: u32) {
        assert_eq!(
            self.effect(seat, effect)
                .expect("active effect")
                .ticks_total,
            Some(ticks),
            "{effect:?}"
        );
    }

    fn replay(&self, team: Team) -> WorldView {
        let mut projector = TeamProjector::new(team);
        let _ = projector.project_record(&self.start);
        let raw = self.game.local.world().view_full();
        let Some(ServerMsg::Snapshot { view }) =
            projector.project_record(&ReplayRecord::Msg(ServerMsg::Snapshot { view: raw }))
        else {
            panic!("expected a team replay snapshot");
        };
        view
    }

    fn assert_body(&self, seat: usize, body: bool, out_of_game: bool) {
        let own = self.hero(seat);
        assert_eq!(own.has_world_body(), body, "{:?} live body", own.hero);
        assert_eq!(
            own.statuses.bits & StatusFlags::OUT_OF_GAME != 0,
            out_of_game,
            "{:?} play state",
            own.hero
        );
        let opponent = if seat == self.foe { 0 } else { self.foe };
        let enemy = self.game.seat_view(opponent);
        assert_eq!(
            seated_unit(enemy, seat).is_some(),
            body,
            "{:?} enemy body",
            own.hero
        );
        assert_eq!(
            enemy.player(SlotId(seat as u8)).unwrap().unit.is_some(),
            body,
            "{:?} live scoreboard handle",
            own.hero
        );

        let own_replay = self.replay(own.team);
        let replayed = seated_unit(&own_replay, seat).expect("own replay keeps hero");
        assert_eq!(
            (replayed.has_world_body(), replayed.pos, replayed.hp),
            (body, own.pos, own.hp),
            "{:?} own replay body",
            own.hero,
        );
        let enemy_replay = self.replay(enemy.viewer.expect("team view"));
        assert_eq!(
            enemy_replay
                .player(SlotId(seat as u8))
                .unwrap()
                .unit
                .is_some(),
            body,
            "{:?} enemy replay scoreboard handle",
            own.hero
        );
        assert_eq!(
            seated_unit(&enemy_replay, seat).is_some(),
            body,
            "{:?} enemy replay body",
            own.hero
        );
    }
}

fn seated_unit(view: &WorldView, seat: usize) -> Option<&UnitView> {
    view.unit(view.player(SlotId(seat as u8))?.unit?)
}

#[test]
fn phase_shift_hides_puck_from_the_map_without_removing_its_collision_hull() {
    let mut arena = Arena::new(HeroId::PUCK, None);
    arena.assert_body(0, true, false);
    let (collision, pos) = (arena.hero(0).collision, arena.hero(0).pos);
    let attack = Order::Attack {
        target: Target::Unit(arena.target(arena.foe, 0)),
    };
    assert_eq!(arena.game.server_admission(arena.foe, None, attack), Ok(()));
    arena.cast(0, Ab::PHASE_SHIFT, Target::None);
    arena.wait_for_effect(0, Ef::PHASE_SHIFT);

    // Rank four is 3.25 seconds, rounded to 98 ticks at 30 Hz.
    arena.assert_duration(0, Ef::PHASE_SHIFT, 98);
    arena.assert_body(0, false, true);
    assert_eq!(
        (arena.hero(0).collision, arena.hero(0).pos),
        (collision, pos)
    );
    assert_eq!(arena.hero(0).statuses.bits & StatusFlags::PHASED, 0);
    let shifted = arena.game.local.hero_of(0).expect("Puck is alive");
    assert_eq!(arena.body_in_the_way(arena.foe, 0), Some(shifted));
    assert_eq!(
        arena.game.server_admission(arena.foe, None, attack),
        Err(bota_proto::RejectReason::UnknownTarget),
    );

    arena.settle_effect(0, Ef::PHASE_SHIFT);
    arena.assert_body(0, true, false);
}

#[test]
fn timed_banishes_publish_hidden_bodies_and_restore_them_on_expiry() {
    // Build 6997 duration, in ticks, at the fully learned rank.
    for (hero, ability, effect, duration) in [
        (
            HeroId::VOID_SPIRIT,
            Ab::DISSIMILATE,
            Ef::DISSIMILATE_PHASE,
            33,
        ),
        (
            HeroId::PHANTOM_LANCER,
            Ab::DOPPELGANGER,
            Ef::DOPPELGANGER_PHASE,
            30,
        ),
        (HeroId::CHAOS_KNIGHT, Ab::PHANTASM, Ef::PHANTASM_INVULN, 15),
    ] {
        let mut arena = Arena::new(hero, None);
        arena.assert_body(0, true, false);
        let target = if ability == Ab::DOPPELGANGER {
            Target::Pos(arena.hero(0).pos + Vec2::from_ints(220, 0))
        } else {
            Target::None
        };
        arena.cast(0, ability, target);
        arena.wait_for_effect(0, effect);
        let started = arena.game.local.tick();
        arena.assert_body(0, false, true);
        arena.settle_effect(0, effect);
        assert_eq!(arena.game.local.tick() - started, duration, "{ability:?}");
        // Phantasm and Doppelganger mask the player handle among visible copies.
        assert!(
            arena.hero(0).has_world_body(),
            "{ability:?} returns the original"
        );
        assert_eq!(arena.hero(0).statuses.bits & StatusFlags::OUT_OF_GAME, 0);
    }
}

#[test]
fn astral_uses_a_hidden_body_for_imprisonment_and_a_visible_body_for_the_movable_shard() {
    for shard in [false, true] {
        let mut arena = Arena::new(HeroId::OBSIDIAN_DESTROYER, Some(HeroId::SVEN));
        arena.assert_body(1, true, false);
        if shard {
            arena.upgrade(false);
        }
        let victim = arena.target(0, 1);
        let base_speed = arena.hero(1).move_speed;
        arena.cast(0, Ab::ASTRAL_IMPRISONMENT, Target::Unit(victim));
        arena.wait_for_effect(1, Ef::ASTRAL_IMPRISONMENT_PRISON);

        arena.assert_duration(1, Ef::ASTRAL_IMPRISONMENT_PRISON, 120);
        arena.assert_body(1, shard, true);
        if shard {
            assert_eq!(arena.hero(1).move_speed, base_speed.mul_ratio(70, 100));
        }
        arena.settle_effect(1, Ef::ASTRAL_IMPRISONMENT_PRISON);
        arena.assert_body(1, true, false);
    }
}

#[test]
fn disruption_retains_the_owners_body_and_hides_it_from_enemies_until_release() {
    let mut arena = Arena::new(HeroId::SHADOW_DEMON, Some(HeroId::SVEN));
    arena.assert_body(1, true, false);
    let body = arena.game.local.hero_of(1).expect("Sven is alive");
    assert_eq!(arena.body_in_the_way(arena.foe, 1), Some(body));
    let victim = arena.target(0, 1);
    arena.cast(0, Ab::DISRUPTION, Target::Unit(victim));
    arena.wait_for_effect(1, Ef::SHADOW_DEMON_DISRUPTION);

    // 2.75 seconds is 83 ticks at 30 Hz.
    arena.assert_duration(1, Ef::SHADOW_DEMON_DISRUPTION, 83);
    arena.assert_body(1, false, true);
    assert_eq!(arena.body_in_the_way(arena.foe, 1), None);
    arena.settle_effect(1, Ef::SHADOW_DEMON_DISRUPTION);
    assert!(arena.hero(1).has_world_body());
    assert_eq!(arena.hero(1).statuses.bits & StatusFlags::OUT_OF_GAME, 0);
}

#[test]
fn the_cart_passenger_keeps_its_body_and_actions_with_the_melee_range_bonus() {
    let mut arena = Arena::new(HeroId::CENTAUR, Some(HeroId::SVEN));
    arena.assert_body(1, true, false);
    arena.upgrade(true);
    let victim = arena.target(0, 1);
    let base_range = arena.hero(1).attack_range;
    let warcry = arena.slot(1, Ab::WARCRY);
    arena.game.cheat(1, Cheat::LearnAbility { slot: warcry.0 });
    arena.cast(0, Ab::WORK_HORSE, Target::None);
    arena.wait_for_effect(0, Ef::CENTAUR_WORK_HORSE);
    arena.cast(0, Ab::CENTAUR_MOUNT, Target::Unit(victim));
    arena.wait_for_effect(1, Ef::CENTAUR_CART);

    arena.assert_duration(1, Ef::CENTAUR_CART, 240);
    arena.assert_body(1, true, false);
    assert_eq!(
        arena.hero(1).attack_range,
        base_range + Fixed::from_int(200)
    );
    assert_eq!(
        arena.game.assert_exact_parity(
            1,
            Order::Cast {
                slot: warcry,
                target: Target::None
            }
        ),
        bota_client_core::order_legality::Verdict::Legal,
    );
}

#[test]
fn escape_act_keeps_the_mobile_box_visible_but_untargetable() {
    let mut arena = Arena::new(HeroId::RINGMASTER, Some(HeroId::SVEN));
    arena.assert_body(1, true, false);
    let target = arena.target(0, 1);
    let base_speed = arena.hero(1).move_speed;
    let ally = arena.game.local.hero_of(1).unwrap();
    let enemy = arena.game.local.hero_of(arena.foe).unwrap();
    assert!(arena.game.local.world().may_attack_on_order(enemy, ally));

    arena.cast(0, Ab::ESCAPE_ACT, Target::Unit(target));
    arena.wait_for_effect(1, Ef::RINGMASTER_ESCAPE_ACT);

    // The rank-four box lasts 3.2 seconds and grants 24% movement speed.
    arena.assert_duration(1, Ef::RINGMASTER_ESCAPE_ACT, 96);
    arena.assert_body(1, true, false);
    assert_eq!(arena.hero(1).move_speed, base_speed.mul_ratio(124, 100));
    assert!(!arena.game.local.world().may_attack_on_order(enemy, ally));
    arena.settle_effect(1, Ef::RINGMASTER_ESCAPE_ACT);
    assert!(arena.game.local.world().may_attack_on_order(enemy, ally));
}

#[test]
fn meepo_fling_keeps_the_carried_creep_visible_and_stunned_for_five_seconds() {
    let mut arena = Arena::new(HeroId::MEEPO, None);
    let creep = bota_core::lane_creep_def(UnitKind::CreepMelee).expect("melee creep");
    let at = arena.hero(0).pos + Vec2::from_ints(140, 0);
    let carried = arena
        .game
        .local
        .world_mut()
        .spawn_creep(creep, Team::Radiant, at, 1, 0);
    arena.game.step_idle(1);
    let allied_handle = arena.game.handle_of(0, carried).expect("friendly creep");
    let enemy_handle = arena
        .game
        .handle_of(arena.foe, carried)
        .expect("enemy sees creep");
    arena.upgrade(false);
    arena.cast(0, Ab::DIVIDED_WE_STAND, Target::Unit(allied_handle));
    arena.wait_for_effect(0, Ef::FLING_CARRIER);

    let started = arena.game.local.tick();
    arena.assert_duration(0, Ef::FLING_CARRIER, 150);
    arena.game.step_idle(1);
    for (seat, handle) in [(0, allied_handle), (arena.foe, enemy_handle)] {
        let body = arena
            .game
            .seat_view(seat)
            .unit(handle)
            .expect("carried creep remains visible");
        assert!(body.has_world_body());
        assert_ne!(body.statuses.bits & StatusFlags::STUNNED, 0);
        // Fling follows Meepo within the two active collision hulls.
        assert!(
            body.pos
                .within(arena.hero(0).pos, body.collision + arena.hero(0).collision)
        );
    }
    assert!(
        arena
            .game
            .local
            .world()
            .may_attack_on_order(arena.game.local.hero_of(arena.foe).unwrap(), carried,)
    );
    arena.settle_effect(0, Ef::FLING_CARRIER);
    assert_eq!(arena.game.local.tick() - started, 150);
    let body = arena.game.seat_view(0).unit(allied_handle).unwrap();
    assert!(body.has_world_body());
    assert_eq!(body.statuses.bits & StatusFlags::STUNNED, 0);
}

#[test]
fn gobble_hides_the_passenger_and_spit_restores_the_same_body() {
    let mut arena = Arena::new(HeroId::SNAPFIRE, Some(HeroId::SVEN));
    arena.assert_body(1, true, false);
    arena.upgrade(true);
    let passenger = arena.target(0, 1);
    let own = arena.hero(1).id;
    arena.cast(0, Ab::GOBBLE_UP, Target::Unit(passenger));
    arena.wait_for_effect(1, Ef::SNAPFIRE_GOBBLE_UP_UNIT);
    arena.assert_duration(0, Ef::SNAPFIRE_GOBBLE_UP_BELLY, 90);
    arena.game.step_idle(1);
    arena.assert_body(1, false, true);
    assert_eq!(arena.hero(0).pos, arena.hero(1).pos);

    let aim = arena.hero(0).pos + Vec2::from_ints(0, 250);
    arena.cast(0, Ab::SPIT_CREEP, Target::Pos(aim));
    arena.settle_effect(1, Ef::SNAPFIRE_GOBBLE_UP_UNIT);
    arena.assert_body(1, true, false);
    assert_eq!(arena.hero(1).id, own);
}

#[test]
fn pocket_riki_hides_with_a_visible_host_and_the_exact_speed_bonus() {
    let mut arena = Arena::new(HeroId::RIKI, Some(HeroId::SVEN));
    arena.assert_body(0, true, false);
    arena.upgrade(true);
    let host = arena.target(0, 1);
    let base_speed = arena.hero(1).move_speed;
    arena.cast(0, Ab::TRICKS_OF_THE_TRADE, Target::Unit(host));
    arena.wait_for_effect(0, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE);

    arena.assert_duration(0, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE, 90);
    arena.assert_body(0, false, true);
    arena.assert_body(1, true, false);
    assert_eq!(arena.hero(0).pos, arena.hero(1).pos);
    assert_eq!(arena.hero(1).move_speed, base_speed.mul_ratio(115, 100));

    arena.settle_effect(0, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE);
    arena.assert_body(0, true, false);
    assert_eq!(arena.hero(1).move_speed, base_speed);
}

#[test]
fn snowball_hides_both_riders_and_releases_the_ally_on_impact() {
    let mut arena = Arena::new(HeroId::TUSK, Some(HeroId::SVEN));
    arena.assert_body(0, true, false);
    arena.assert_body(1, true, false);
    let ally = arena.target(0, 1);
    let target = arena.target(0, arena.foe);
    arena.cast(0, Ab::SNOWBALL, Target::Unit(target));
    arena.wait_for_effect(0, Ef::TUSK_SNOWBALL_MOVEMENT);
    arena.assert_body(0, false, true);
    arena.game.step_orders(&[(
        0,
        None,
        Order::Move {
            target: Target::Unit(ally),
        },
    )]);
    arena.wait_for_effect(1, Ef::TUSK_SNOWBALL_MOVEMENT);
    arena.assert_body(1, false, true);

    // Build 6997 gives the ball a 325-unit boarding radius and a 90-tick roll cap.
    let ball = &arena.game.local.world().tusk.snowballs[0];
    assert_eq!((ball.grab_radius, ball.roll_left), (325, 90));
    arena.cast(0, Ab::LAUNCH_SNOWBALL, Target::None);
    arena.game.step_idle(1);
    assert_eq!(
        arena.hero(0).pos,
        arena.hero(1).pos,
        "passenger moves with the ball"
    );
    arena.settle_effect(1, Ef::TUSK_SNOWBALL_MOVEMENT);
    arena.assert_body(0, true, false);
    arena.assert_body(1, true, false);
}

#[test]
fn supernova_hides_both_occupants_and_publishes_the_scepter_egg() {
    let mut arena = Arena::new(HeroId::PHOENIX, Some(HeroId::SVEN));
    arena.assert_body(0, true, false);
    arena.assert_body(1, true, false);
    arena.upgrade(true);
    let passenger = arena.target(0, 1);
    arena.cast(0, Ab::SUPERNOVA, Target::Unit(passenger));
    arena.wait_for_effect(0, Ef::SUPERNOVA_HIDING);

    for seat in [0, 1] {
        // The active egg lasts 6 seconds. The occupants' modifier is refreshed by the egg.
        arena.assert_body(seat, false, true);
    }
    let nova = &arena.game.local.world().phoenix.novas[0];
    for viewer in [0, arena.foe] {
        let handle = arena.game.handle_of(viewer, nova.sun).expect("visible egg");
        let egg = arena.game.seat_view(viewer).unit(handle).expect("egg body");
        assert!(egg.has_world_body());
        assert_eq!(egg.pos, nova.pos);
    }

    let started = arena.game.local.tick();
    arena.settle_effect(0, Ef::SUPERNOVA_HIDING);
    assert_eq!(arena.game.local.tick() - started, 180);
    for seat in [0, 1] {
        arena.assert_body(seat, true, false);
    }
}

#[test]
fn ordinary_tricks_replace_rikis_world_body_for_two_seconds() {
    let mut arena = Arena::new(HeroId::RIKI, None);
    arena.assert_body(0, true, false);
    let center = arena.hero(0).pos + Vec2::from_ints(200, 0);
    arena.cast(0, Ab::TRICKS_OF_THE_TRADE, Target::Pos(center));
    arena.wait_for_effect(0, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE);

    arena.assert_duration(0, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE, 60);
    arena.assert_body(0, false, true);
    arena.settle_effect(0, Ef::RIKI_TRICKS_OF_THE_TRADE_PHASE);
    arena.assert_body(0, true, false);
}

#[test]
fn switcheroo_keeps_the_ward_visible_and_the_seated_hero_hidden() {
    let mut arena = Arena::new(HeroId::WITCH_DOCTOR, None);
    arena.assert_body(0, true, false);
    arena.upgrade(false);
    arena.cast(0, Ab::VOODOO_SWITCHEROO, Target::None);
    arena.wait_for_effect(0, Ef::VOODOO_SWITCHEROO);

    arena.assert_duration(0, Ef::VOODOO_SWITCHEROO, 75);
    arena.assert_body(0, false, true);
    for seat in [0, arena.foe] {
        let wards = arena.game.seat_view(seat).units.iter().filter(|unit| {
            unit.kind == UnitKind::Summon && unit.team == Team::Radiant && unit.has_world_body()
        });
        assert_eq!(wards.count(), 1);
    }
    arena.settle_effect(0, Ef::VOODOO_SWITCHEROO);
    arena.assert_body(0, true, false);
}

#[test]
fn traveling_sven_and_necrophos_hide_their_bodies_and_keep_their_flights() {
    for (hero, ability, effect, scepter, speed) in [
        (HeroId::SVEN, Ab::STORM_BOLT, Ef::STORMBOLT_HIDE, true, 1300),
        (
            HeroId::NECROPHOS,
            Ab::DEATH_SEEKER,
            Ef::NECROPHOS_DEATH_SEEKER_HIDE,
            false,
            1100,
        ),
    ] {
        let mut arena = Arena::new(hero, None);
        arena.assert_body(0, true, false);
        arena.upgrade(scepter);
        arena.stand(arena.foe);
        let enemy = arena.target(0, arena.foe);
        arena.cast(0, ability, Target::Unit(enemy));
        arena.wait_for_effect(0, effect);
        arena.game.step_idle(1);
        arena.assert_body(0, false, true);

        let inflictor = Some(Inflictor::Ability(ability));
        let projectile = arena
            .game
            .seat_view(0)
            .projectiles
            .iter()
            .find(|projectile| projectile.inflictor == inflictor)
            .expect("flight remains rendered");
        let at = projectile.pos;
        assert_eq!(arena.hero(0).pos, at);

        // Derive the next position from the exact projectile data and the homing direction.
        arena.game.step_idle(1);
        let next = arena
            .game
            .seat_view(0)
            .projectiles
            .iter()
            .find(|projectile| projectile.inflictor == inflictor)
            .expect("the flight has not reached its target");
        assert_eq!(
            next.pos,
            bota_core::move_towards(at, arena.hero(arena.foe).pos, Fixed::from_ratio(speed, 30))
        );
        assert_eq!(arena.hero(0).pos, next.pos);

        arena.settle_effect(0, effect);
        arena.assert_body(0, true, false);
    }
}

#[test]
fn solar_guardian_hides_only_the_airborne_phase_and_returns_the_body_on_landing() {
    let mut arena = Arena::new(HeroId::DAWNBREAKER, Some(HeroId::SVEN));
    arena.assert_body(0, true, false);
    let pos = arena.hero(1).pos + Vec2::from_ints(0, 210);
    arena.cast(0, Ab::SOLAR_GUARDIAN, Target::Pos(pos));
    arena.wait_for_effect(0, Ef::SOLAR_GUARDIAN_AIR);

    // The unupgraded airtime is 0.8 seconds.
    let started = arena.game.local.tick();
    arena.assert_body(0, false, true);
    arena.settle_effect(0, Ef::SOLAR_GUARDIAN_AIR);
    assert_eq!(arena.game.local.tick() - started, 24);
    arena.assert_body(0, true, false);
}

#[test]
fn sleight_hides_embers_model_while_his_ability_state_stays_in_the_world() {
    let mut arena = Arena::new(HeroId::EMBER_SPIRIT, None);
    arena.assert_body(0, true, false);
    // Keep the target outside auto-attack acquisition. The cast is inside the 650 cast range
    // and its rank-four radius of 550 reaches the target.
    let origin = arena.hero(0).pos;
    arena.game.cheat(
        arena.foe,
        Cheat::Teleport {
            at: origin + Vec2::from_ints(900, 0),
        },
    );
    arena.stand(arena.foe);
    arena.stand(0);
    let start = arena.hero(0).pos;
    let aim = start + Vec2::from_ints(450, 0);
    arena.cast(0, Ab::SLEIGHT_OF_FIST, Target::Pos(aim));
    arena.wait_for_effect(0, Ef::SLEIGHT_OF_FIST_CASTER);
    // Keep ordinary movement from following the return on the same tick.
    arena.stand(0);

    let started = arena.game.local.tick();
    arena.assert_body(0, false, false);
    arena.settle_effect(0, Ef::SLEIGHT_OF_FIST_CASTER);
    assert_eq!(arena.game.local.tick() - started, 8);
    arena.assert_body(0, true, false);
    assert_eq!(
        arena.hero(0).pos,
        start,
        "Sleight returns Ember to his departure point"
    );
}

#[test]
fn manta_hides_the_seated_hero_during_the_three_tick_split() {
    let mut arena = Arena::new(HeroId::ANTIMAGE, None);
    arena.assert_body(0, true, false);
    arena.use_item(ItemId::MANTA, Target::None);
    arena.wait_for_effect(0, Ef::MANTA_PHASE);

    arena.assert_duration(0, Ef::MANTA_PHASE, 3);
    arena.assert_body(0, false, true);
    arena.settle_effect(0, Ef::MANTA_PHASE);
    assert!(arena.hero(0).has_world_body());
    assert_eq!(arena.hero(0).statuses.bits & StatusFlags::OUT_OF_GAME, 0);
}

#[test]
fn primal_split_replaces_brewmasters_map_body_with_three_owned_brewlings() {
    let mut arena = Arena::new(HeroId::BREWMASTER, None);
    arena.assert_body(0, true, false);
    let original = arena.hero(0).id;
    arena.cast(0, Ab::PRIMAL_SPLIT, Target::None);

    for _ in 0..90 {
        if !arena.hero(0).has_world_body() {
            break;
        }
        arena.game.step_idle(1);
    }
    arena.assert_body(0, false, true);
    assert_eq!(arena.hero(0).id, original);
    let live = arena.game.seat_view(0);
    let replay = arena.replay(Team::Radiant);
    let kinds = [Ab::HURL_BOULDER, Ab::DISPEL_MAGIC, Ab::CINDER_DASH];
    for view in [live, &replay] {
        for ability in kinds {
            assert_eq!(
                view.units
                    .iter()
                    .filter(|unit| unit.owner == Some(SlotId(0))
                        && unit.has_world_body()
                        && unit.abilities.iter().any(|slot| slot.id == ability))
                    .count(),
                1,
                "the seat owns the {ability:?} Brewling"
            );
        }
        let hidden = seated_unit(view, 0).expect("the parent hero remains in the HUD");
        assert!(!hidden.has_world_body());
        assert_eq!(hidden.controllable_by, Some(0));
        assert_eq!(hidden.vision_radius, Some(Fixed::ZERO));
    }

    // Rank three lasts 24 seconds after the split completes.
    arena.game.step_idle(719);
    arena.assert_body(0, false, true);
    arena.game.step_idle(1);
    arena.assert_body(0, true, false);
    assert_eq!(arena.hero(0).id, original);
}

#[test]
fn a_stored_druid_has_one_health_zero_vision_and_no_enemy_body() {
    let mut arena = Arena::with_opponent(HeroId::LONE_DRUID, None, HeroId::BANE, false);
    arena.assert_body(0, true, false);
    arena.cast(0, Ab::SPIRIT_BEAR, Target::None);
    arena.game.step_idle(20);
    let bear = arena
        .game
        .seat_view(0)
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::CreepHero)
        .expect("Spirit Bear")
        .id;
    let item = bota_core::item_by_key("item_ultimate_scepter").expect("Aghanim's Scepter");
    arena.game.cheat(0, Cheat::Item { item });
    let bag = arena
        .hero(0)
        .items
        .iter()
        .position(|slot| slot.is_some_and(|slot| slot.id == item))
        .expect("owned Scepter");
    arena.game.step_orders(&[(
        0,
        None,
        Order::Put {
            slot: ItemSlot(bag as u8),
            target: Target::Unit(bear),
        },
    )]);
    arena.game.cheat(arena.foe, Cheat::Levels { count: 29 });
    arena.game.cheat(arena.foe, Cheat::MaxAbilities);
    arena.game.cheat(arena.foe, Cheat::Refresh);
    arena.game.step_idle(181); // The Scepter's transfer cooldown is six seconds.
    arena.game.cheat(0, Cheat::SetPools { health: 1, mana: 1 });
    let target = arena.target(arena.foe, 0);
    arena.cast(arena.foe, Ab::BRAIN_SAP, Target::Unit(target));
    arena.wait_for_effect(0, Ef::LONE_DRUID_STORED_SPIRIT);

    arena.assert_body(0, false, true);
    assert_eq!(arena.hero(0).hp, 1);
    assert_eq!(arena.hero(0).vision_radius, Some(Fixed::ZERO));
    assert_eq!(arena.game.seat_view(0).player(SlotId(0)).unwrap().deaths, 0);

    let slot = arena
        .game
        .seat_view(0)
        .unit(bear)
        .unwrap()
        .abilities
        .iter()
        .position(|slot| slot.id == Ab::SPIRIT_BEAR_SUMMON_DRUID)
        .expect("Scepter ability is visible on Spirit Bear");
    arena.game.step_idle(15);
    arena.game.step_orders(&[(
        0,
        Some(bear),
        Order::Cast {
            slot: AbilitySlot(slot as u8),
            target: Target::None,
        },
    )]);
    arena.settle_effect(0, Ef::LONE_DRUID_STORED_SPIRIT);
    arena.assert_body(0, true, false);
    assert_eq!(
        (arena.hero(0).hp, arena.hero(0).mana),
        (arena.hero(0).max_hp, arena.hero(0).max_mana)
    );
}

#[test]
fn a_reincarnating_bone_guard_skeleton_is_hidden_for_three_seconds() {
    use bota_server::game::wire_id;

    let mut arena = Arena::new(HeroId::WRAITH_KING, None);
    let owner = arena.game.local.hero_of(0).unwrap();
    let foe = arena.game.local.hero_of(arena.foe).unwrap();
    let center = arena.hero(0).pos;
    let creep = bota_core::lane_creep_def(UnitKind::CreepMelee).expect("melee creep");
    for x in [180, 220] {
        let world = arena.game.local.world_mut();
        let enemy = world.spawn_creep(creep, Team::Dire, center + Vec2::from_ints(x, 0), 1, 0);
        world.push_hit(Some(owner), enemy, 5000, DamageKind::Pure, None);
    }
    arena.game.step_idle(1);
    arena.cast(0, Ab::BONE_GUARD, Target::None);
    arena.game.step_idle(8);
    let summoned = &arena.game.local.world().timed_summons;
    let mut skeletons = summoned
        .iter()
        .filter(|summon| summon.owner == owner && summon.ability == Ab::BONE_GUARD);
    let skeleton = skeletons
        .next()
        .expect("two creep kills grant one charge")
        .entity;
    assert!(skeletons.next().is_none());
    let own = arena.game.handle_of(0, skeleton).expect("owned skeleton");
    let enemy = arena
        .game
        .handle_of(arena.foe, skeleton)
        .expect("visible skeleton");
    arena
        .game
        .local
        .world_mut()
        .push_hit(Some(foe), skeleton, 5000, DamageKind::Pure, None);
    arena.game.step_idle(1);
    let hidden = arena
        .game
        .seat_view(0)
        .unit(own)
        .expect("the owner keeps the skeleton");
    assert!(!hidden.has_world_body());
    assert_ne!(hidden.statuses.bits & StatusFlags::OUT_OF_GAME, 0);
    assert!(arena.game.seat_view(arena.foe).unit(enemy).is_none());

    let raw = ReplayRecord::Msg(ServerMsg::Snapshot {
        view: arena.game.local.world().view_full(),
    });
    for (team, authorized) in [(Team::Radiant, true), (Team::Dire, false)] {
        let mut replay = TeamProjector::new(team);
        let _ = replay.project_record(&arena.start);
        let Some(ServerMsg::Snapshot { view }) = replay.project_record(&raw) else {
            panic!("expected a team replay snapshot");
        };
        let body = replay
            .remapped_id(wire_id(skeleton))
            .and_then(|id| view.unit(id));
        assert_eq!(body.is_some(), authorized);
        if let Some(body) = body {
            assert!(!body.has_world_body());
        }
    }

    arena.game.step_idle(89);
    assert!(!arena.game.seat_view(0).unit(own).unwrap().has_world_body());
    arena.game.step_idle(1);
    let reborn = arena.game.seat_view(0).unit(own).unwrap();
    assert!(reborn.has_world_body());
    assert_eq!(reborn.hp, reborn.max_hp);
}

#[test]
fn fallen_sky_keeps_the_caster_hidden_during_its_one_second_meteor() {
    use bota_server::game::{ItemStack, NeutralSlot};

    let mut arena = Arena::new(HeroId::AXE, None);
    arena.stand(arena.foe);
    arena.stand(0);
    let artifact = bota_core::item_by_key("item_fallen_sky").expect("Fallen Sky");
    let enchantment = bota_core::item_by_key("item_enhancement_brawny").expect("Brawny");
    let hero = arena.game.local.hero_of(0).unwrap();
    let tick = arena.game.local.tick();
    let grant = |id| ItemStack::granted(id, SlotId(0), tick, 1);
    arena
        .game
        .local
        .world_mut()
        .inventory
        .get_mut(hero)
        .unwrap()
        .neutral = Some(NeutralSlot {
        artifact: grant(artifact),
        enchantment: grant(enchantment),
        tier: 4,
    });
    arena.game.step_idle(1);
    let aim = arena.hero(0).pos + Vec2::from_ints(0, 250);
    let order = Order::Use {
        slot: ItemSlot::NEUTRAL,
        target: Target::Pos(aim),
    };
    assert_eq!(arena.game.server_admission(0, None, order), Ok(()));
    arena.game.step_orders(&[(0, None, order)]);
    arena.wait_for_effect(0, Ef::MANTA_PHASE);
    // Keep ordinary movement from following the landing on the same tick.
    arena.stand(0);
    arena.assert_duration(0, Ef::MANTA_PHASE, 30);
    arena.assert_body(0, false, true);

    arena.settle_effect(0, Ef::MANTA_PHASE);
    arena.assert_body(0, true, false);
    assert_eq!(arena.hero(0).pos, aim);
}

#[test]
fn funhouse_mirror_hides_ringmaster_for_its_six_tick_split() {
    let mut arena = Arena::with_opponent(HeroId::RINGMASTER, None, HeroId::AXE, false);
    let starting_pos = arena.hero(0).pos;
    let foe_pos = arena.hero(arena.foe).pos;
    // Nearby enemy deaths grant souvenirs. Consume each earlier result rather than arranging
    // the souvenir tracker or slot, so the mirror cast goes through its normal grant path.
    for _ in 0..16 {
        arena.game.cheat(arena.foe, Cheat::Suicide);
        arena.game.step_idle(1);
        let souvenir = arena
            .hero(0)
            .abilities
            .iter()
            .map(|slot| slot.id)
            .find(|ability| {
                matches!(
                    *ability,
                    Ab::FUNHOUSE_MIRROR
                        | Ab::STRONGMAN_TONIC
                        | Ab::WHOOPEE_CUSHION
                        | Ab::SUMMON_UNICYCLE
                )
            })
            .expect("nearby enemy death grants a souvenir");
        arena.game.cheat(arena.foe, Cheat::Respawn);
        arena.game.cheat(arena.foe, Cheat::Teleport { at: foe_pos });
        arena.game.cheat(0, Cheat::Refresh);
        if souvenir == Ab::FUNHOUSE_MIRROR {
            arena.assert_body(0, true, false);
            arena.cast(0, Ab::FUNHOUSE_MIRROR, Target::None);
            arena.wait_for_effect(0, Ef::MANTA_PHASE);
            arena.assert_duration(0, Ef::MANTA_PHASE, 6);
            arena.assert_body(0, false, true);
            arena.settle_effect(0, Ef::MANTA_PHASE);
            assert!(arena.hero(0).has_world_body());
            return;
        }
        let target = if souvenir == Ab::STRONGMAN_TONIC {
            Target::Unit(arena.target(0, 0))
        } else {
            Target::None
        };
        arena.cast(0, souvenir, target);
        arena.game.step_idle(20);
        arena.game.cheat(0, Cheat::Teleport { at: starting_pos });
    }
    panic!("the seeded souvenir sequence never granted Funhouse Mirror");
}
