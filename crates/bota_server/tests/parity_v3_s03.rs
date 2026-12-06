//! Gameplay witnesses for Dota 7.42a, build 6997.

mod common;

use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, ControlKind, CreepSide, DamageKind, EffectId, EntityId,
    EventKind, Fixed, HeroId, Inflictor, ItemId, ItemSlot, Order, OutgoingOrder, ServerMsg,
    StatusFlags, Target, Team, UnitKind, UnitView, UpgradeKind, Vec2, WorldView,
};
use bota_server::{
    game::{ActionPhase, ActionState, Entity, OrderDelay},
    local::LocalMatch,
};

const RADIANT: Vec2 = Vec2::from_ints(8000, 5000);
const DIRE: Vec2 = Vec2::from_ints(8250, 5000);

struct Duel {
    game: LocalMatch,
    views: [Option<WorldView>; 2],
    events: [Vec<EventKind>; 2],
}

impl Duel {
    fn new(radiant: HeroId, dire: HeroId) -> Self {
        let mut config = common::match_config(DOTA_ID, &[Team::Radiant, Team::Dire]);
        config.immortal_heroes = false;
        config.picks[0].hero = radiant;
        config.picks[1].hero = dire;
        let (game, initial) = LocalMatch::new(&config, &[OrderDelay::NONE; 2]).expect("start duel");
        let mut duel = Self {
            game,
            views: [None, None],
            events: [Vec::new(), Vec::new()],
        };
        duel.record(initial);
        duel.cheat(0, Cheat::CreepSpawning { on: false });
        duel.place(0, RADIANT);
        duel.place(1, DIRE);
        duel.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        duel
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) {
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = Some(view),
                    ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                    _ => {}
                }
            }
        }
    }

    fn order_from(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        let tick = self.game.tick();
        let outgoing = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders: [&[OutgoingOrder]; 2] = [&[], &[]];
        orders[seat] = &outgoing;
        let streams = self.game.step(&orders).expect("step order");
        let rejected: Vec<_> = streams[seat]
            .iter()
            .filter_map(|message| match message {
                ServerMsg::OrderRejected { reason, .. } => Some(*reason),
                _ => None,
            })
            .collect();
        assert!(
            rejected.is_empty(),
            "order {order:?} was rejected: {rejected:?}"
        );
        self.record(streams);
    }

    fn order(&mut self, seat: usize, order: Order) {
        self.order_from(seat, None, order);
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.stop(seat);
    }

    fn stop(&mut self, seat: usize) {
        self.order(
            seat,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn advance(&mut self, ticks: u32) {
        for _ in 0..ticks {
            let streams = self.game.step(&[&[], &[]]).expect("step duel");
            self.record(streams);
        }
    }

    fn until(&mut self, ticks: u32, ready: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..ticks {
            if ready(self) {
                return true;
            }
            self.advance(1);
        }
        ready(self)
    }

    fn view(&self, seat: usize) -> &WorldView {
        self.views[seat].as_ref().expect("seat snapshot")
    }

    fn handle(&self, viewer: usize, seat: usize) -> EntityId {
        let entity = self.game.hero_of(seat).expect("seat hero");
        self.game
            .handle_of(viewer, entity)
            .expect("visible hero handle")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.view(seat)
            .unit(self.handle(seat, seat))
            .expect("own hero")
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let index = self
            .hero(seat)
            .abilities
            .iter()
            .position(|entry| entry.id == ability)
            .unwrap_or_else(|| panic!("seat {seat} lacks {ability:?}"));
        AbilitySlot(index as u8)
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        self.cheat(
            seat,
            Cheat::LearnAbility {
                slot: self.slot(seat, ability).0,
            },
        );
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        self.order(
            seat,
            Order::Cast {
                slot: self.slot(seat, ability),
                target,
            },
        );
    }

    fn attack(&mut self, seat: usize, target: usize) {
        self.order(
            seat,
            Order::Attack {
                target: Target::Unit(self.handle(seat, target)),
            },
        );
    }

    fn give_item(&mut self, seat: usize, item: ItemId) -> ItemSlot {
        self.cheat(seat, Cheat::Item { item });
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|entry| entry.is_some_and(|held| held.id == item))
            .unwrap_or_else(|| panic!("seat {seat} lacks {item:?}"));
        ItemSlot(slot as u8)
    }

    fn spawn_camp_neutral(&mut self, kind: NeutralKind) -> (Entity, Vec2) {
        for _ in 0..6 {
            self.cheat(0, Cheat::SpawnNeutrals);
            let world = self.game.world();
            if let Some((entity, _)) = world.neutral.iter().find(|(_, actual)| **actual == kind) {
                return (
                    entity,
                    world.transform.get(entity).expect("neutral position").pos,
                );
            }
            self.cheat(
                0,
                Cheat::KillCreeps {
                    which: CreepSide::Neutral,
                },
            );
        }
        panic!("no camp spawned {kind:?} in six draws");
    }
}

#[test]
fn a_hit_below_rum_threshold_during_ghostship_keeps_admirals_rum_ready() {
    let mut duel = Duel::new(HeroId::KUNKKA, HeroId::AXE);
    duel.cheat(0, Cheat::Levels { count: 5 });
    duel.learn(0, AbilityId::GHOSTSHIP);
    duel.cheat(0, Cheat::Refresh);
    duel.place(1, RADIANT + Vec2::from_ints(110, 0));
    duel.cast(
        0,
        AbilityId::GHOSTSHIP,
        Target::Pos(RADIANT + Vec2::from_ints(0, 650)),
    );
    let ship_rum = |duel: &Duel| {
        duel.hero(0).effects.iter().any(|effect| {
            effect.id == EffectId::GHOSTSHIP_RUM_ABSORB
                && effect.inflictor == Some(Inflictor::Ability(AbilityId::GHOSTSHIP))
        })
    };
    assert!(
        duel.until(120, ship_rum),
        "Ghostship must give Kunkka Rum first"
    );
    duel.cheat(
        0,
        Cheat::SetPools {
            health: 66,
            mana: 100,
        },
    );
    let below_threshold = |duel: &Duel| duel.hero(0).hp * 100 < duel.hero(0).max_hp * 65;
    assert!(
        !below_threshold(&duel),
        "Kunkka starts above the 65% threshold"
    );
    let innate = usize::from(duel.slot(0, AbilityId::ADMIRALS_RUM).0);
    assert_eq!(duel.hero(0).abilities[innate].cooldown_left, 0);
    duel.attack(1, 0);
    assert!(
        duel.until(60, below_threshold),
        "Axe's attack must cross the threshold"
    );
    assert!(ship_rum(&duel), "Ghostship Rum is still active at the hit");
    assert_eq!(
        duel.hero(0).abilities[innate].cooldown_left,
        0,
        "expected Admiral's Rum to stay ready while Ghostship Rum was active, in cooldown ticks"
    );
}

#[test]
fn level_six_admirals_rum_adds_nine_and_a_quarter_percent_movement_speed() {
    let mut duel = Duel::new(HeroId::KUNKKA, HeroId::AXE);
    duel.cheat(0, Cheat::Levels { count: 5 });
    duel.cheat(
        0,
        Cheat::SetPools {
            health: 66,
            mana: 100,
        },
    );
    duel.place(1, RADIANT + Vec2::from_ints(110, 0));
    assert_eq!(duel.hero(0).level, 6);
    let base = duel.hero(0).move_speed;
    duel.attack(1, 0);
    assert!(
        duel.until(60, |duel| duel.hero(0).effects.iter().any(|effect| {
            effect.id == EffectId::GHOSTSHIP_RUM_ABSORB
                && effect.inflictor == Some(Inflictor::Ability(AbilityId::ADMIRALS_RUM))
        })),
        "Axe's attack must trigger the innate"
    );
    let observed = duel.hero(0).move_speed;
    // The build-6997 script gives 7.75 + 0.25 percentage points per hero level.
    let expected = base * Fixed::from_ratio(10_925, 10_000);
    assert!(
        (observed - expected).abs() < Fixed::from_ratio(1, 100),
        "expected {expected:?} movement speed from +9.25%, got {observed:?} from base {base:?}"
    );
}

#[test]
fn level_one_blur_grants_twelve_point_four_percent_movement_speed() {
    let mut duel = Duel::new(HeroId::PHANTOM_ASSASSIN, HeroId::AXE);
    duel.place(1, Vec2::from_ints(9400, 5000));
    let base = duel.hero(0).move_speed;
    duel.cast(0, AbilityId::BLUR, Target::None);
    assert!(
        duel.until(30, |duel| duel
            .hero(0)
            .effects
            .iter()
            .any(|effect| { effect.id == EffectId::BLUR_ACTIVE })),
        "Blur must finish casting"
    );
    let observed = duel.hero(0).move_speed;
    // Build 6997 grants 12% plus 0.4 percentage points per hero level.
    let expected = base * Fixed::from_ratio(11_240, 10_000);
    assert!(
        (observed - expected).abs() < Fixed::from_ratio(1, 100),
        "expected {expected:?} movement speed from +12.4% Blur, got {observed:?} from base {base:?}"
    );
}

#[test]
fn existing_warpath_damage_survives_viper_strikes_break() {
    let mut duel = Duel::new(HeroId::BRISTLEBACK, HeroId::VIPER);
    duel.cheat(0, Cheat::Levels { count: 5 });
    duel.learn(0, AbilityId::WARPATH);
    duel.learn(0, AbilityId::QUILL_SPRAY);
    duel.cheat(1, Cheat::Levels { count: 5 });
    duel.learn(1, AbilityId::VIPER_STRIKE);
    duel.cheat(1, Cheat::Refresh);
    let base = duel.hero(0).attack_damage;
    duel.cast(0, AbilityId::QUILL_SPRAY, Target::None);
    assert!(
        duel.until(30, |duel| duel.hero(0).attack_damage == base + 12),
        "rank-one Warpath must first grant its 12 attack damage"
    );
    duel.cast(1, AbilityId::VIPER_STRIKE, Target::Unit(duel.handle(1, 0)));
    assert!(
        duel.until(60, |duel| duel.hero(0).statuses.bits & StatusFlags::BROKEN
            != 0),
        "Viper Strike must apply Break"
    );
    assert_eq!(
        duel.hero(0).attack_damage,
        base + 12,
        "expected the existing Warpath stack's +12 attack damage to survive Break (base {base})"
    );
}

#[test]
fn kunkka_return_interrupts_the_marked_crystal_maidens_channel() {
    let mut duel = Duel::new(HeroId::KUNKKA, HeroId::CRYSTAL_MAIDEN);
    duel.cheat(0, Cheat::Levels { count: 5 });
    duel.cheat(1, Cheat::Levels { count: 5 });
    duel.learn(0, AbilityId::X_MARKS_THE_SPOT);
    duel.learn(1, AbilityId::FREEZING_FIELD);
    duel.cheat(0, Cheat::Refresh);
    duel.cheat(1, Cheat::Refresh);
    let marked = duel.hero(1).pos;
    duel.cast(
        0,
        AbilityId::X_MARKS_THE_SPOT,
        Target::Unit(duel.handle(0, 1)),
    );
    assert!(
        duel.until(30, |duel| duel
            .hero(1)
            .effects
            .iter()
            .any(|effect| { effect.id == EffectId::X_MARKS_THE_SPOT })),
        "X must mark Crystal Maiden's starting position"
    );
    duel.place(1, Vec2::from_ints(8750, 5000));
    assert_ne!(duel.hero(1).pos, marked);
    duel.cast(1, AbilityId::FREEZING_FIELD, Target::None);
    assert!(
        duel.until(30, |duel| duel.hero(1).channel.is_some_and(|channel| {
            channel.ability == AbilityId::FREEZING_FIELD
        })),
        "Freezing Field must be channeling before Return"
    );
    duel.cast(0, AbilityId::KUNKKA_RETURN, Target::None);
    assert!(
        duel.until(30, |duel| duel.hero(1).pos == marked),
        "Return must reach the mark"
    );
    let channel = duel.hero(1).channel;
    assert!(
        channel.is_none(),
        "expected Return to end Freezing Field, got {channel:?}"
    );
}

#[test]
fn harpoon_from_a_rooted_caster_pulls_the_enemy_and_leaves_the_caster_in_place() {
    let mut duel = Duel::new(HeroId::SVEN, HeroId::AXE);
    duel.place(1, RADIANT + Vec2::from_ints(500, 0));
    let harpoon = duel.give_item(0, ItemId::HARPOON);
    duel.cheat(
        0,
        Cheat::Control {
            target: Target::None,
            control: ControlKind::Root,
            ticks: 120,
        },
    );
    let (caster_at, enemy_at) = (duel.hero(0).pos, duel.hero(1).pos);
    duel.order(
        0,
        Order::Use {
            slot: harpoon,
            target: Target::Unit(duel.handle(0, 1)),
        },
    );
    assert!(
        duel.until(45, |duel| duel.hero(1).pos != enemy_at),
        "Harpoon must reach and pull Axe"
    );
    duel.advance(12);
    assert_ne!(duel.hero(0).statuses.bits & StatusFlags::ROOTED, 0);
    assert_eq!(
        duel.hero(0).pos,
        caster_at,
        "expected a rooted Harpoon caster to stay at the casting position"
    );
}

#[test]
fn a_dominated_high_priest_with_heal_autocast_mends_its_wounded_owner() {
    let mut duel = Duel::new(HeroId::LINA, HeroId::AXE);
    let helm = duel.give_item(
        0,
        item_by_key("item_helm_of_the_dominator").expect("Helm item"),
    );
    let (entity, location) = duel.spawn_camp_neutral(NeutralKind::ForestTrollHighPriest);
    duel.place(0, location + Vec2::from_ints(120, 0));
    let priest = duel
        .game
        .handle_of(0, entity)
        .expect("nearby priest is visible");
    duel.order(
        0,
        Order::Use {
            slot: helm,
            target: Target::Unit(priest),
        },
    );
    assert!(
        duel.until(45, |duel| duel
            .view(0)
            .unit(priest)
            .is_some_and(|unit| { unit.team == Team::Radiant })),
        "Helm must finish converting the priest"
    );
    let priest = duel
        .game
        .handle_of(0, entity)
        .expect("controlled priest handle");
    duel.order_from(
        0,
        Some(priest),
        Order::Move {
            target: Target::None,
        },
    );
    let controlled = duel.view(0).unit(priest).expect("controlled priest");
    assert_eq!(controlled.team, Team::Radiant);
    let heal = controlled
        .abilities
        .iter()
        .position(|ability| ability.id == NeutralAbility::Heal.id())
        .expect("priest has Heal");
    assert!(
        controlled
            .pos
            .within(duel.hero(0).pos, Fixed::from_int(300))
    );
    assert!(controlled.mana >= 60);
    assert_eq!(controlled.abilities[heal].cooldown_left, 0);
    if !controlled.abilities[heal].on {
        duel.order_from(
            0,
            Some(priest),
            Order::ToggleAuto {
                slot: AbilitySlot(heal as u8),
            },
        );
    }
    assert!(
        duel.view(0)
            .unit(priest)
            .expect("controlled priest")
            .abilities[heal]
            .on
    );
    duel.cheat(
        0,
        Cheat::SetPools {
            health: 50,
            mana: 100,
        },
    );
    duel.advance(75);
    let hero = duel.hero(0).id;
    let healing: i32 = duel.events[0]
        .iter()
        .filter_map(|event| match event {
            EventKind::Healed {
                target,
                source,
                inflictor,
                amount,
                ..
            } if *target == hero
                && *source == Some(priest)
                && *inflictor == Some(Inflictor::Ability(NeutralAbility::Heal.id())) =>
            {
                Some(*amount)
            }
            _ => None,
        })
        .sum();
    assert!(
        healing > 0,
        "expected the autocasting High Priest to heal its nearby wounded owner, got {healing} HP of Heal"
    );
}

#[test]
fn shard_ghost_walk_damages_the_enemy_hero_and_leaves_enemy_lane_creeps_unhurt() {
    let mut duel = Duel::new(HeroId::INVOKER, HeroId::AXE);
    duel.cheat(0, Cheat::Levels { count: 24 });
    duel.cheat(0, Cheat::MaxAbilities);
    duel.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    duel.order(
        0,
        Order::ChooseUpgrade {
            upgrade: UpgradeKind::Shard,
            option: 1,
        },
    );
    duel.cheat(0, Cheat::Refresh);
    for orb in [AbilityId::QUAS, AbilityId::QUAS, AbilityId::WEX] {
        duel.cast(0, orb, Target::None);
    }
    duel.cast(0, AbilityId::INVOKE, Target::None);
    duel.cheat(
        1,
        Cheat::CreateCreeps {
            enemy: false,
            at: RADIANT + Vec2::from_ints(180, 0),
        },
    );
    let creep = duel
        .view(0)
        .units
        .iter()
        .find(|unit| {
            unit.team == Team::Dire
                && unit.kind == UnitKind::CreepMelee
                && unit.pos.within(duel.hero(0).pos, Fixed::from_int(350))
        })
        .expect("a Dire melee creep inside Ghost Walk's radius")
        .id;
    duel.cheat(
        0,
        Cheat::Stun {
            target: Target::Unit(creep),
            ticks: 90,
        },
    );
    duel.cast(0, AbilityId::GHOST_WALK, Target::None);
    duel.advance(48);
    let hero = duel.handle(0, 1);
    let damage_to = |id| -> i32 {
        duel.events[0]
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::GHOST_WALK)),
                    ..
                } if *target == id => Some(*amount),
                _ => None,
            })
            .sum()
    };
    assert!(
        damage_to(hero) > 0,
        "Ghost Walk's Shard damage must hit Axe as a positive control"
    );
    assert_eq!(
        damage_to(creep),
        0,
        "expected no Ghost Walk Shard damage to the Dire lane creep"
    );
}

#[test]
fn cold_embrace_delivers_its_rank_one_healing_over_four_seconds() {
    let mut duel = Duel::new(HeroId::WINTER_WYVERN, HeroId::AXE);
    duel.learn(0, AbilityId::COLD_EMBRACE);
    duel.cheat(
        0,
        Cheat::SetPools {
            health: 50,
            mana: 100,
        },
    );
    let wyvern = duel.hero(0).id;
    let maximum = duel.hero(0).max_hp;
    duel.cast(0, AbilityId::COLD_EMBRACE, Target::Unit(wyvern));
    assert!(
        duel.until(30, |duel| duel
            .hero(0)
            .effects
            .iter()
            .any(|effect| { effect.id == EffectId::COLD_EMBRACE })),
        "Cold Embrace must finish casting"
    );
    let applied = duel.game.tick();
    let mut pulses = Vec::new();
    // Build 6997 KV: 32 + 1.5% of max HP per second, paid in quarter-second pulses.
    // These reports use the simulator's existing whole-HP heal report (floor per pulse).
    let per_pulse = (32_000 + maximum * 15) / 4_000;
    for _ in 0..120 {
        let start = duel.events[0].len();
        duel.advance(1);
        let elapsed = duel.game.tick() - applied;
        pulses.extend(
            duel.events[0][start..]
                .iter()
                .filter_map(|event| match event {
                    EventKind::Healed {
                        target,
                        amount,
                        inflictor: Some(Inflictor::Ability(AbilityId::COLD_EMBRACE)),
                        ..
                    } if *target == wyvern => Some((elapsed, *amount)),
                    _ => None,
                }),
        );
    }
    // The first tick at or after each quarter second is ceil(pulse * 30 / 4).
    let expected: Vec<_> = (1_u32..=16)
        .map(|pulse| ((pulse * rules::TICKS_PER_SECOND).div_ceil(4), per_pulse))
        .collect();
    assert_eq!(
        pulses, expected,
        "Cold Embrace's sixteen quarter-second pulses"
    );
}

#[test]
fn a_prowler_swing_started_above_ninety_percent_health_does_not_petrify() {
    let mut duel = Duel::new(HeroId::AXE, HeroId::LINA);
    duel.cheat(0, Cheat::StartGame);
    let (entity, location) = duel.spawn_camp_neutral(NeutralKind::ProwlerShaman);
    duel.place(0, location + Vec2::from_ints(100, 0));
    let prowler = duel
        .game
        .handle_of(0, entity)
        .expect("nearby Prowler Shaman");
    let victim = duel.hero(0).id;
    let axe = duel.game.hero_of(0).expect("Axe entity");
    // The windup is private to the attacker's side, so inspect it only to time the fixture.
    let winding_up = |duel: &Duel| {
        duel.game.world().action.get(entity).is_some_and(|action| {
        matches!(action.state, ActionState::Attack { target, phase: ActionPhase::Before { .. } } if target == axe)
    })
    };
    assert!(
        duel.until(90, winding_up),
        "Prowler Shaman must start swinging at Axe"
    );
    let before = duel.view(0).unit(prowler).expect("prowler before damage");
    assert!(before.hp * 100 > before.max_hp * 90);
    duel.cheat(
        0,
        Cheat::Damage {
            target: Target::Unit(prowler),
            amount: 240,
            kind: DamageKind::Pure,
        },
    );
    let after = duel.view(0).unit(prowler).expect("prowler after damage");
    assert!(after.hp * 100 < after.max_hp * 90);
    assert!(
        winding_up(&duel),
        "the health must cross 90% during the swing"
    );
    let landed = |duel: &Duel| {
        duel.events[0].iter().any(|event| {
            matches!(event,
                EventKind::Damaged { source: Some(source), target, inflictor: None, .. }
                    if *source == prowler && *target == victim
            )
        })
    };
    assert!(duel.until(15, landed), "the first swing must hit Axe");
    let petrified =
        duel.hero(0).effects.iter().any(|effect| {
            effect.inflictor == Some(Inflictor::Ability(NeutralAbility::Petrify.id()))
        });
    assert!(
        !petrified,
        "expected no Petrify on a wild Prowler hit started above 90% HP, got Petrify"
    );

    // Player-controlled Prowler Shaman is exempt from the wild 90% HP gate and petrifies at 100% HP.
    let mut owned = Duel::new(HeroId::AXE, HeroId::LINA);
    owned.cheat(0, Cheat::StartGame);
    let (shaman, spot) = owned.spawn_camp_neutral(NeutralKind::ProwlerShaman);
    owned.place(1, spot + Vec2::from_ints(100, 0));
    owned.place(0, spot + Vec2::from_ints(-200, 0));
    let world = owned.game.world_mut();
    world.set_team(shaman, Team::Radiant);
    world.owner.insert(shaman, bota_proto::SlotId(0));
    world.fill_pools(shaman);
    let shaman_id = owned
        .game
        .handle_of(0, shaman)
        .expect("player-owned Prowler handle");
    let lina_for_rad = owned
        .game
        .handle_of(0, owned.game.hero_of(1).expect("Lina"))
        .expect("Lina visible to Radiant");
    owned.order_from(
        0,
        Some(shaman_id),
        Order::Attack {
            target: Target::Unit(lina_for_rad),
        },
    );
    assert!(
        owned.until(90, |d| {
            d.hero(1).effects.iter().any(|effect| {
                effect.inflictor == Some(Inflictor::Ability(NeutralAbility::Petrify.id()))
            })
        }),
        "expected player-controlled Prowler Shaman to trigger Petrify at 100% HP"
    );
}
