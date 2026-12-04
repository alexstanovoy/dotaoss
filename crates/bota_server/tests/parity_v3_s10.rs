//! Gameplay regressions for Dota 7.42a, build 6997.

mod common;

use bota_core::{DOTA_ID, NeutralAbility, NeutralKind, item_by_key, map_of, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId,
    Inflictor, ItemSlot, Order, OutgoingOrder, RejectReason, RuneKind, ServerMsg, SlotId, Target,
    Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

struct Scenario {
    game: LocalMatch,
    views: Vec<WorldView>,
    events: Vec<Vec<(u32, EventKind)>>,
}

impl Scenario {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, 3, false)
    }

    fn start(picks: &[(Team, HeroId)], seed: u8, neutral_items: bool) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        config.master_key = [seed; 32];
        config.neutral_items = neutral_items;
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let (game, streams) = LocalMatch::new(&config, &vec![OrderDelay::NONE; picks.len()])
            .expect("local match starts");
        let mut scenario = Self {
            game,
            views: vec![WorldView::default(); picks.len()],
            events: vec![Vec::new(); picks.len()],
        };
        assert!(
            scenario.record(streams).is_empty(),
            "the opening stream has no rejections"
        );
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        scenario
    }

    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)])
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) -> Vec<RejectReason> {
        let mut rejections = Vec::new();
        for (seat, messages) in streams.into_iter().enumerate() {
            for message in messages {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = view,
                    ServerMsg::Events { tick, events } => {
                        self.events[seat].extend(events.into_iter().map(|event| (tick, event)));
                    }
                    ServerMsg::OrderRejected { reason, .. } => rejections.push(reason),
                    _ => {}
                }
            }
        }
        rejections
    }

    fn issue(&mut self, seat: usize, order: Order) {
        let rejections = self.submit(seat, order);
        assert!(
            rejections.is_empty(),
            "{order:?} for seat {seat} was rejected: {rejections:?}"
        );
    }

    fn submit(&mut self, seat: usize, order: Order) -> Vec<RejectReason> {
        self.submit_as(seat, None, order)
    }

    fn submit_as(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Vec<RejectReason> {
        let tick = self.game.tick();
        let outgoing = [OutgoingOrder {
            seq: tick,
            seen: self.views[seat].tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        orders[seat] = &outgoing;
        let streams = self.game.step(&orders).expect("order tick advances");
        self.record(streams)
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.issue(seat, Order::Cheat { cheat });
    }

    fn advance(&mut self, ticks: u32) {
        let idle = vec![&[][..]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&idle).expect("idle tick advances");
            assert!(
                self.record(streams).is_empty(),
                "a standing order was rejected"
            );
        }
    }

    fn until(&mut self, limit: u32, ready: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..limit {
            if ready(self) {
                return true;
            }
            self.advance(1);
        }
        ready(self)
    }

    fn stop(&mut self, seat: usize) {
        self.issue(
            seat,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.stop(seat);
    }

    fn move_to(&mut self, seat: usize, at: Vec2) {
        self.issue(
            seat,
            Order::Move {
                target: Target::Pos(at),
            },
        );
    }

    fn handle(&self, viewer: usize, owner: usize) -> EntityId {
        let hero = self.game.hero_of(owner).expect("seat has a hero");
        self.game
            .handle_of(viewer, hero)
            .expect("hero has a handle")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.views[seat]
            .unit(self.handle(seat, seat))
            .expect("own hero is visible")
    }

    fn ability_slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|slot| slot.id == ability)
            .unwrap_or_else(|| panic!("seat {seat} has no {ability:?}"));
        AbilitySlot(u8::try_from(slot).expect("ability slot fits in u8"))
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        self.cheat(
            seat,
            Cheat::LearnAbility {
                slot: self.ability_slot(seat, ability).0,
            },
        );
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        self.issue(
            seat,
            Order::Cast {
                slot: self.ability_slot(seat, ability),
                target,
            },
        );
    }

    fn item(&mut self, seat: usize, key: &str) -> ItemSlot {
        let item = item_by_key(key).expect("catalogued item");
        self.cheat(seat, Cheat::Item { item });
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|held| held.is_some_and(|held| held.id == item))
            .unwrap_or_else(|| panic!("seat {seat} did not receive {key}"));
        ItemSlot(u8::try_from(slot).expect("item slot fits in u8"))
    }

    fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
        self.issue(seat, Order::Use { slot, target });
    }

    fn cast_seen(&self, ability: AbilityId) -> bool {
        self.events[0].iter().any(|(_, event)| {
            matches!(event, EventKind::AbilityCast { ability: cast, .. } if *cast == ability)
        })
    }

    fn dominate(&mut self, kind: NeutralKind) -> EntityId {
        let helm = self.item(0, "item_helm_of_the_dominator");
        self.cheat(0, Cheat::SpawnNeutrals);
        let world = self.game.world();
        let (neutral, pos) = world
            .neutral
            .iter()
            .find_map(|(unit, &present)| {
                (present == kind).then_some(unit).and_then(|unit| {
                    world
                        .transform
                        .get(unit)
                        .map(|transform| (unit, transform.pos))
                })
            })
            .expect("the seeded camps include the required neutral");
        self.place(0, pos + Vec2::from_ints(90, 0));
        let id = self
            .game
            .handle_of(0, neutral)
            .expect("the hero can see the neutral after moving to its camp");
        self.use_item(0, helm, Target::Unit(id));
        assert!(
            self.until(35, |m| m.views[0]
                .unit(id)
                .is_some_and(|unit| unit.owner == Some(SlotId(0)))),
            "Helm of the Dominator transferred the neutral to Radiant"
        );
        id
    }

    fn cast_from_creep(&mut self, creep: EntityId, ability: NeutralAbility, target: Target) {
        let slot = self.views[0]
            .unit(creep)
            .expect("controlled creep in the owner view")
            .abilities
            .iter()
            .position(|slot| slot.id == ability.id())
            .expect("controlled creep has the spell");
        let slot = AbilitySlot(u8::try_from(slot).expect("creep ability slot fits in u8"));
        assert!(
            self.submit_as(0, Some(creep), Order::Cast { slot, target })
                .is_empty(),
            "creep cast order was accepted"
        );
    }
}

#[test]
fn magnetic_field_draws_a_visible_haste_rune_from_outside_its_evasion_radius() {
    let mut m = Scenario::duel(HeroId::ARC_WARDEN, HeroId::LINA);
    m.cheat(0, Cheat::AllVision { on: true });
    let spot = map_of(DOTA_ID)
        .rune_spots
        .iter()
        .min_by_key(|spot| spot.at.distance_squared(ARENA))
        .expect("a rune spot on Dota")
        .at;
    let center = spot + Vec2::from_ints(450, 0);
    m.place(0, center);
    m.learn(0, AbilityId::MAGNETIC_FIELD);
    m.cheat(
        0,
        Cheat::SpawnRune {
            kind: RuneKind::Haste,
            at: spot,
        },
    );
    let rune = *m.views[0]
        .runes
        .iter()
        .find(|rune| rune.kind == RuneKind::Haste)
        .expect("the visible Haste Rune spawned");
    assert!(!rune.pos.within(center, Fixed::from_int(330)));
    assert!(rune.pos.within(center, Fixed::from_int(800)));

    m.cast(0, AbilityId::MAGNETIC_FIELD, Target::Pos(center));
    m.advance(75);
    assert!(m.cast_seen(AbilityId::MAGNETIC_FIELD));

    let current = m.views[0].runes.iter().find(|now| now.id == rune.id);
    let arc = m.handle(0, 0);
    let activated = m.events[0].iter().any(|(_, event)| {
        matches!(event, EventKind::RuneActivated { unit, kind: RuneKind::Haste, .. } if *unit == arc)
    });
    assert!(
        activated
            || current.is_some_and(
                |now| now.pos.distance_squared(center) < rune.pos.distance_squared(center)
            ),
        "rank-one Magnetic Field should draw the Haste Rune toward the center or activate it, got position {:?} from {:?} and no activation",
        current.map(|now| now.pos),
        rune.pos
    );
}

#[test]
fn hammer_of_purity_healing_includes_the_physical_attack_against_a_hero() {
    let mut m = Scenario::duel(HeroId::OMNIKNIGHT, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.place(0, ARENA);
    m.place(1, ARENA + Vec2::from_ints(180, 0));
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    m.learn(0, AbilityId::HAMMER_OF_PURITY);
    m.cheat(
        0,
        Cheat::SetPools {
            health: 20,
            mana: 100,
        },
    );
    let caster = m.handle(0, 0);
    let enemy = m.handle(0, 1);
    m.events[0].clear();
    m.cast(0, AbilityId::HAMMER_OF_PURITY, Target::Unit(enemy));
    m.advance(135);

    let mut attack = 0;
    let mut pure = 0;
    let mut heal = 0;
    let hammer = Some(Inflictor::Ability(AbilityId::HAMMER_OF_PURITY));
    let impact = m.events[0]
        .iter()
        .find_map(|&(tick, ref event)| match event {
            EventKind::Damaged {
                target, inflictor, ..
            } if *target == enemy && *inflictor == hammer => Some(tick),
            _ => None,
        })
        .expect("Hammer's pure damage lands");
    for &(tick, ref event) in &m.events[0] {
        match *event {
            EventKind::Damaged {
                source: Some(source),
                target,
                amount,
                kind,
                inflictor,
                ..
            } if source == caster && target == enemy => match (kind, inflictor) {
                (DamageKind::Physical, None) if tick == impact => attack += amount,
                (DamageKind::Pure, inflictor) if inflictor == hammer => pure += amount,
                _ => {}
            },
            EventKind::Healed {
                target,
                amount,
                inflictor,
                ..
            } if target == caster && inflictor == hammer => heal += amount,
            _ => {}
        }
    }
    assert!(m.cast_seen(AbilityId::HAMMER_OF_PURITY));
    assert!(
        attack > 0 && pure > 0 && heal > 0,
        "an isolated Hammer lands and its heal runs"
    );
    // 40% (KV `heal_pct`) of the pure damage plus the attack's physical damage before armor
    // (7.42 notes; the 6997 server heals 55 from a Hammer on a 23-armor target where 40% of the
    // landed damage would be 35). The attack's damage before armor is the landed amount times
    // Dota's armor factor (1 + 0.06 armor). The only slack is rounding: the landed amount is whole
    // HP and each of the four pulses heals whole HP.
    let armor = m.views[0]
        .unit(enemy)
        .expect("the hammered hero is in view")
        .armor;
    assert!(
        armor >= Fixed::ZERO,
        "fixture: the target's armor is not negative"
    );
    let unit = 100 * i64::from(Fixed::ONE.raw);
    let factor = unit + i64::from(bota_core::rules::ARMOR_SCALE) * i64::from(armor.raw);
    let attack_before_armor = i64::from(attack) * factor / unit;
    let expected = (i64::from(pure) + attack_before_armor) * 40 / 100;
    let heal = i64::from(heal);
    assert!(
        heal <= expected + 1 && heal >= expected - 5,
        "Hammer should heal 40% of {pure} pure + {attack_before_armor} attack damage before armor ({expected} HP up to rounding), got {heal}"
    );
}

#[test]
fn armlet_unholy_strength_shows_its_health_drain_in_the_owners_regeneration() {
    let mut m = Scenario::duel(HeroId::AXE, HeroId::LINA);
    m.place(0, ARENA);
    m.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    let armlet = m.item(0, "item_armlet");
    let off = m.hero(0).hp_regen;
    m.use_item(0, armlet, Target::None);
    m.advance(25);
    assert!(
        m.hero(0)
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::UNHOLY_STRENGTH)
    );
    let on = m.hero(0).hp_regen;
    assert!(
        on < Fixed::ZERO,
        "Unholy Strength's 45 HP/s drain should make the health-bar regeneration negative (inactive {off:?}), got {on:?}"
    );
}

#[test]
fn take_aim_hides_an_enemy_behind_a_sniper_who_is_his_teams_only_vision_source() {
    let mut m = Scenario::new(&[
        (Team::Radiant, HeroId::SNIPER),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    m.place(0, ARENA + Vec2::from_ints(240, 0));
    m.place(1, ARENA);
    m.place(2, ARENA + Vec2::from_ints(550, 0));
    m.move_to(0, ARENA + Vec2::from_ints(335, 0));
    m.advance(12);
    m.stop(0);
    let visible = |m: &Scenario, hero| {
        m.views[0]
            .units
            .iter()
            .any(|unit| unit.team == Team::Dire && unit.hero == Some(hero))
    };
    for (seat, hero) in [(1, HeroId::AXE), (2, HeroId::SVEN)] {
        assert!(
            visible(&m, hero),
            "{hero:?} at {:?} is visible with Sniper at {:?}",
            m.hero(seat).pos,
            m.hero(0).pos
        );
    }
    assert!(
        m.hero(0).facing.brads.wrapping_add(2048) < 4096,
        "Sniper is facing east"
    );

    m.learn(0, AbilityId::TAKE_AIM);
    m.cast(0, AbilityId::TAKE_AIM, Target::None);
    m.advance(4);
    assert!(m.cast_seen(AbilityId::TAKE_AIM));
    assert!(
        visible(&m, HeroId::SVEN),
        "Sven should remain visible inside Take Aim's cone"
    );
    assert!(
        !visible(&m, HeroId::AXE),
        "Take Aim's 140-degree vision cone should hide Axe directly behind Sniper, but the Radiant snapshot still includes him"
    );
}

fn turret_match() -> (Scenario, Vec2) {
    let mut m = Scenario::new(&[
        (Team::Radiant, HeroId::TINKER),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    m.cheat(0, Cheat::AllVision { on: true });
    let drop = ARENA + Vec2::from_ints(380, 0);
    m.place(0, ARENA);
    m.place(1, drop + Vec2::from_ints(490, 0));
    m.learn(0, AbilityId::DEPLOY_TURRETS);
    (m, drop)
}

fn turret_hits(m: &Scenario, victim: EntityId) -> Vec<u32> {
    m.events[0].iter().filter_map(|&(tick, ref event)| {
        matches!(event, EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(AbilityId::DEPLOY_TURRETS)), .. } if *target == victim).then_some(tick)
    }).collect()
}

#[test]
fn deployed_turrets_stagger_the_first_three_missiles_from_one_drop() {
    let (mut m, drop) = turret_match();
    let axe = m.handle(0, 1);
    // Out of the turrets' reach until they stand, then equidistant from all three (they stand
    // around the drop point), so the impacts differ only by the activation delays.
    m.place(1, drop + Vec2::from_ints(1400, 0));
    m.cast(0, AbilityId::DEPLOY_TURRETS, Target::Pos(drop));
    assert!(
        m.until(60, |m| m.views[0]
            .units
            .iter()
            .any(|unit| unit.team == Team::Radiant
                && unit.hero.is_none()
                && unit.pos.within(drop, bota_core::rules::units(150)))),
        "the turrets stand around the drop point"
    );
    m.place(1, drop);
    let target = m.hero(1).pos;
    let mut turrets: Vec<_> = m.views[0]
        .units
        .iter()
        .filter(|unit| {
            unit.team == Team::Radiant
                && unit.hero.is_none()
                && unit.pos.within(drop, bota_core::rules::units(150))
        })
        .map(|unit| (unit.id, unit.pos))
        .collect();
    turrets.sort_by_key(|&(id, _)| id);
    assert_eq!(turrets.len(), 3, "fixture: one drop stands three turrets");
    // Whole world units from the target, in spawn (activation) order.
    let reach: Vec<i64> = turrets
        .iter()
        .map(|&(_, at)| bota_core::isqrt64(at.distance_squared(target)) >> 16)
        .collect();
    assert!(
        m.until(85, |m| turret_hits(m, axe).len() >= 3),
        "three opening missiles reach the only enemy in range"
    );
    let hits = turret_hits(&m, axe);
    // Activation every 0.5 s = 15 ticks (7.41 notes, `activation_time` 0); missiles fly 1350/s =
    // 45 units a tick. The only slack is the rounding of a flight to whole ticks.
    for i in 0..2 {
        let gap = i64::from(hits[i + 1] - hits[i]);
        let expected_x45 = 15 * 45 + reach[i + 1] - reach[i];
        assert!(
            (gap * 45 - expected_x45).abs() <= 45,
            "Deploy Turrets activate one turret every 15 ticks, so impact {} should follow impact {} by 15 ticks plus the flight difference ({} units at 45 a tick), got hits at {:?}",
            i + 2,
            i + 1,
            reach[i + 1] - reach[i],
            &hits[..3]
        );
    }
}

#[test]
fn deployed_turrets_keep_their_first_target_when_a_closer_enemy_arrives() {
    let (mut m, drop) = turret_match();
    let axe = m.handle(0, 1);
    let sven = m.handle(0, 2);
    m.cast(0, AbilityId::DEPLOY_TURRETS, Target::Pos(drop));
    assert!(
        m.until(85, |m| turret_hits(m, axe).len() >= 3),
        "all three turrets have fired at Axe"
    );
    m.place(2, drop + Vec2::from_ints(0, 315));
    m.events[0].clear();
    m.advance(51);

    let redirected = turret_hits(&m, sven);
    assert!(
        redirected.is_empty(),
        "Deploy Turrets should keep firing at Axe while he remains in range, so Sven should take zero missile hits, got {}",
        redirected.len()
    );
    assert!(
        !turret_hits(&m, axe).is_empty(),
        "the turrets continued to fire while Axe was in range"
    );
}

fn pulled_lane_creep_after_invisible_hero_turns(turn: i32) -> Vec2 {
    let mut m = Scenario::duel(HeroId::DROW_RANGER, HeroId::AXE);
    m.cheat(0, Cheat::SetGameTime { seconds: 330 });
    m.place(0, ARENA);
    m.place(1, ARENA + Vec2::from_ints(550, 0));
    let blade = m.item(0, "item_invis_sword");
    m.cheat(
        1,
        Cheat::CreateCreeps {
            enemy: false,
            at: ARENA + Vec2::from_ints(415, 0),
        },
    );
    let puller = m.handle(1, 0);
    let enemy = m.handle(0, 1);
    assert!(m.views[0].unit(enemy).is_some(), "the puller can see Axe");
    assert!(
        m.views[1].unit(puller).is_some(),
        "the Dire team can see Drow before the pull"
    );
    m.issue(
        0,
        Order::Attack {
            target: Target::Unit(enemy),
        },
    );
    let creep = m.views[1]
        .units
        .iter()
        .filter(|unit| {
            unit.team == Team::Dire
                && unit.kind == UnitKind::CreepMelee
                && m.views[1].aggro.iter().any(|aggro| {
                    aggro.unit == unit.id
                        && aggro.target == Some(puller)
                        && aggro.held_for.is_some_and(|ticks| ticks > 50)
                })
        })
        .max_by_key(|unit| unit.pos.distance_squared(m.hero(0).pos))
        .expect("Drow's visible attack order pulls a melee creep")
        .id;
    m.stop(0);
    m.use_item(0, blade, Target::None);
    assert!(
        m.until(20, |m| m.views[1].unit(puller).is_none()),
        "Shadow Blade hides Drow from Dire"
    );
    m.move_to(0, ARENA + Vec2::from_ints(0, 450 * turn));
    for _ in 0..8 {
        m.advance(1);
        assert!(
            m.views[1].unit(puller).is_none(),
            "Drow's movement remains unseen"
        );
        let creep_pos = m.views[1]
            .unit(creep)
            .expect("Dire still sees its own creep")
            .pos;
        assert!(
            !creep_pos.within(m.hero(0).pos, Fixed::from_int(64)),
            "the creep at {creep_pos:?} and Drow at {:?} stay far enough apart to rule out contact",
            m.hero(0).pos
        );
    }
    m.views[1]
        .unit(creep)
        .expect("Dire still sees its own creep")
        .pos
}

#[test]
fn deploy_turrets_destroys_a_tree_at_the_drop_impact() {
    let mut m = Scenario::duel(HeroId::TINKER, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.place(0, ARENA);
    m.learn(0, AbilityId::DEPLOY_TURRETS);
    let branch = m.item(0, "item_branches");
    let plant_at = m.hero(0).pos + Vec2::from_ints(85, 0);
    m.use_item(0, branch, Target::Pos(plant_at));
    assert!(
        m.until(20, |m| !m.views[0].planted_trees.is_empty()),
        "the branch planted a tree"
    );
    let tree = m.views[0].planted_trees[0];
    m.place(0, tree - Vec2::from_ints(390, 0));
    m.cast(0, AbilityId::DEPLOY_TURRETS, Target::Pos(tree));
    m.advance(35);
    assert!(m.cast_seen(AbilityId::DEPLOY_TURRETS));
    assert!(
        !m.views[0].planted_trees.contains(&tree),
        "Deploy Turrets should destroy the tree at its impact point, but the tree remains at {tree:?}"
    );
}

#[test]
fn foragers_kit_places_a_food_reward_in_an_empty_inventory_slot() {
    let kit = item_by_key("item_foragers_kit").expect("Forager's Kit is catalogued");
    let picks = [(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)];
    let (mut m, offer_index) = (0..12)
        .find_map(|seed| {
            let m = Scenario::start(&picks, seed, true);
            let offer_index = m.events[0].iter().find_map(|(_, event)| match event {
                EventKind::NeutralCrafting(offer) if offer.slot == SlotId(0) => {
                    offer.artifacts.iter().position(|&item| item == kit)
                }
                _ => None,
            })?;
            Some((
                m,
                u8::try_from(offer_index).expect("artifact offer index fits in u8"),
            ))
        })
        .expect("a deterministic tier-one offer includes Forager's Kit");

    m.cheat(0, Cheat::SetGameTime { seconds: 480 });
    m.cheat(0, Cheat::Madstone { amount: 35 });
    let branch = m.item(0, "item_branches");
    m.place(0, ARENA);
    let plant_at = m.hero(0).pos + Vec2::from_ints(85, 0);
    m.use_item(0, branch, Target::Pos(plant_at));
    assert!(
        m.until(20, |m| !m.views[0].planted_trees.is_empty()),
        "the branch planted a forageable tree"
    );
    m.issue(
        0,
        Order::CraftNeutral {
            artifact: offer_index,
            enchantment: 0,
        },
    );
    assert_eq!(m.hero(0).neutral.map(|slot| slot.artifact), Some(kit));
    let inventory_food = |m: &Scenario| {
        m.hero(0).items.iter().flatten().any(|item| {
            bota_core::item_def(item.id).is_some_and(|def| {
                matches!(
                    def.key,
                    "item_foragers_health" | "item_foragers_mana" | "item_foragers_stats"
                )
            })
        })
    };

    let starting_gold = m.views[0]
        .player(SlotId(0))
        .and_then(|seat| seat.gold)
        .expect("own gold");
    assert!(
        m.until(75, |m| {
            let hero = m.game.hero_of(0).expect("seat hero");
            m.game
                .world()
                .inventory
                .get(hero)
                .and_then(|bag| bag.neutral)
                .is_some_and(|slot| slot.artifact.cooldown > 0)
                || inventory_food(m)
        }),
        "the hero foraged beside the tree"
    );
    let gold_gain = m.views[0]
        .player(SlotId(0))
        .and_then(|seat| seat.gold)
        .expect("own gold")
        - starting_gold;
    assert!(
        gold_gain < 30,
        "this deterministic forage found food, with {gold_gain} gold gained"
    );
    assert!(
        inventory_food(&m),
        "Forager's Kit should place the food it found into the hero's empty inventory, got {:?}",
        m.hero(0)
            .items
            .iter()
            .flatten()
            .map(|item| item.id)
            .collect::<Vec<_>>()
    );
}

#[test]
fn morph_with_scepter_does_not_echo_enchant_onto_a_second_enemy() {
    let mut m = Scenario::new(&[
        (Team::Radiant, HeroId::MORPHLING),
        (Team::Dire, HeroId::ENCHANTRESS),
        (Team::Dire, HeroId::AXE),
    ]);
    m.cheat(0, Cheat::AllVision { on: true });
    m.place(0, ARENA);
    m.place(1, ARENA + Vec2::from_ints(220, 0));
    m.place(2, ARENA + Vec2::from_ints(275, 160));
    m.cheat(0, Cheat::Levels { count: 5 });
    m.issue(
        0,
        Order::Learn {
            slot: m.ability_slot(0, AbilityId::MORPH),
        },
    );
    m.learn(1, AbilityId::ENCHANT);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    let donor = m.handle(0, 1);
    m.cast(0, AbilityId::MORPH, Target::Unit(donor));
    assert!(
        m.until(35, |m| m
            .hero(0)
            .abilities
            .iter()
            .any(|ability| ability.id == AbilityId::ENCHANT)),
        "Morphling copied Enchant from Enchantress"
    );
    m.cast(0, AbilityId::ENCHANT, Target::Unit(donor));
    m.advance(60);

    assert!(
        m.hero(1)
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::ENCHANT_SLOW),
        "the original Enchant slows Enchantress"
    );
    let slow = m
        .hero(2)
        .effects
        .iter()
        .find(|effect| effect.id == EffectId::ENCHANT_SLOW);
    assert!(
        slow.is_none(),
        "7.42a suppresses Morph's Scepter echoes of Enchant, so Axe should have no Enchant slow, got {slow:?}"
    );
}

#[test]
fn refresher_shard_cannot_let_razor_relink_a_hero_he_is_still_draining() {
    let mut m = Scenario::duel(HeroId::RAZOR, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.place(0, ARENA);
    m.place(1, ARENA + Vec2::from_ints(275, 0));
    m.learn(0, AbilityId::STATIC_LINK);
    let shard = m.item(0, "item_refresher_shard");
    let axe = m.handle(0, 1);
    m.cast(0, AbilityId::STATIC_LINK, Target::Unit(axe));
    m.advance(45);
    assert!(m.cast_seen(AbilityId::STATIC_LINK));
    assert!(
        m.hero(1)
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::STATIC_LINK_DEBUFF)
    );
    m.use_item(0, shard, Target::None);
    m.advance(2);
    let link = m.ability_slot(0, AbilityId::STATIC_LINK);
    assert_eq!(
        m.hero(0).abilities[usize::from(link.0)].cooldown_left,
        0,
        "Refresher Shard restored Static Link's cooldown"
    );
    m.events[0].clear();
    let refusal = m.submit(
        0,
        Order::Cast {
            slot: link,
            target: Target::Unit(axe),
        },
    );
    m.advance(20);

    assert!(
        !m.cast_seen(AbilityId::STATIC_LINK),
        "Razor should complete zero repeat casts on the hero his existing Static Link is draining, got a repeat cast with order response {refusal:?}"
    );
}

#[test]
fn ogre_frostmage_ice_armor_slows_a_ranged_attacker_on_a_landed_hit() {
    let mut m = Scenario::duel(HeroId::AXE, HeroId::DROW_RANGER);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::TimeOfDay { night: true });
    let ogre = m.dominate(NeutralKind::OgreMagi);
    let protected = m.handle(0, 0);
    let spell = Some(Inflictor::Ability(NeutralAbility::IceArmor.id()));
    m.cast_from_creep(ogre, NeutralAbility::IceArmor, Target::Unit(protected));
    assert!(
        m.until(42, |m| m
            .hero(0)
            .effects
            .iter()
            .any(|effect| effect.inflictor == spell)),
        "Ogre Frostmage applied Ice Armor to Axe"
    );

    m.place(0, ARENA + Vec2::from_ints(240, 0));
    m.place(1, ARENA + Vec2::from_ints(550, 0));
    let axe = m.handle(1, 0);
    let drow = m.handle(1, 1);
    let before = (m.hero(1).move_speed, m.hero(1).attack_speed);
    m.events[1].clear();
    m.issue(
        1,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    assert!(m.until(50, |m| m.events[1].iter().any(|(_, event)| {
        matches!(event, EventKind::Damaged { source: Some(source), target, kind: DamageKind::Physical, inflictor: None, .. } if *source == drow && *target == axe)
    })), "Drow's ranged physical attack hit Axe while Ice Armor was up");
    m.advance(1);

    let after = (m.hero(1).move_speed, m.hero(1).attack_speed);
    let slow = m
        .hero(1)
        .effects
        .iter()
        .find(|effect| effect.inflictor == spell);
    // The rank-one Ice Armor slow from the shipped values, exact; movement speed is a fixed-point
    // product, so it may differ by the last bit of rounding.
    let (move_pct, attack_slow, _) = bota_core::ogre_ice_armor_slow(1);
    let expected_move = before.0 * Fixed::from_ratio(100 + move_pct, 100);
    assert!(
        slow.is_some()
            && (after.0 - expected_move).raw.abs() <= 1
            && after.1 == before.1 + attack_slow,
        "Ice Armor should slow ranged Drow by {move_pct}% movement and {attack_slow} attack speed on impact, got {before:?} → {after:?} and slow {slow:?}"
    );
}

#[test]
fn controlled_wildkin_channels_after_summoning_its_tornado() {
    let mut m = Scenario::duel(HeroId::AXE, HeroId::LINA);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::TimeOfDay { night: true });
    let wildkin = m.dominate(NeutralKind::Wildkin);
    let pos = m.views[0]
        .unit(wildkin)
        .expect("controlled Wildkin in view")
        .pos;
    m.cast_from_creep(wildkin, NeutralAbility::Tornado, Target::Pos(pos));
    let tornado = |m: &Scenario| {
        m.views[0]
            .units
            .iter()
            .find(|unit| {
                unit.team == Team::Radiant
                    && unit.neutral_creep == Some(NeutralKind::WildkinTornado.id())
            })
            .map(|unit| unit.id)
    };
    assert!(
        m.until(55, |m| tornado(m).is_some()),
        "Wildkin summoned the Tornado"
    );
    m.advance(2);

    let channel = m.views[0]
        .unit(wildkin)
        .expect("controlled Wildkin in view")
        .channel;
    assert_eq!(
        channel.map(|channel| channel.ability),
        Some(NeutralAbility::Tornado.id()),
        "Wildkin should be channeling Tornado for 10 seconds after summoning it, got {channel:?}"
    );
}

#[test]
fn a_pulled_lane_creep_follows_last_seen_position_when_its_hero_target_goes_invisible() {
    let north = pulled_lane_creep_after_invisible_hero_turns(1);
    let south = pulled_lane_creep_after_invisible_hero_turns(-1);
    assert_eq!(
        north, south,
        "Dire's creep should take the same path to Drow's last visible position in both runs, but the path depends on which direction invisible Drow walked"
    );
}

#[test]
fn a_camp_stacker_earns_at_least_thirty_percent_gold_when_an_ally_kills_a_stacked_creep() {
    let mut m = Scenario::new(&[
        (Team::Radiant, HeroId::KUNKKA),
        (Team::Radiant, HeroId::LINA),
        (Team::Dire, HeroId::AXE),
    ]);
    m.cheat(0, Cheat::TimeOfDay { night: true });
    m.learn(0, AbilityId::TORRENT);
    let dagon = m.item(1, "item_dagon_5");
    m.cheat(0, Cheat::SpawnNeutrals);
    let camp = map_of(DOTA_ID)
        .camps
        .iter()
        .find(|camp| {
            camp.kind == bota_core::CampKind::Large
                && camp.pullable
                && !camp.flooded
                && camp.pos.x > Fixed::from_int(12_000)
        })
        .expect("Radiant's dry large pull camp");
    let outside = [
        Vec2::from_ints(650, 0),
        Vec2::from_ints(-650, 0),
        Vec2::from_ints(0, -650),
    ];
    for offset in outside {
        m.place(0, camp.pos + offset);
        if !camp.spawn_box.contains(m.hero(0).pos) {
            break;
        }
    }
    assert!(
        !camp.spawn_box.contains(m.hero(0).pos),
        "Kunkka stands outside the spawn box"
    );
    let outside = m.hero(0).pos;
    m.cheat(0, Cheat::SetGameTime { seconds: 115 });
    m.cast(0, AbilityId::TORRENT, Target::Pos(camp.pos));
    assert!(
        m.until(50, |m| m.cast_seen(AbilityId::TORRENT)),
        "Kunkka cast Torrent at the camp"
    );
    m.place(0, outside);
    let on_torrent = |m: &Scenario| {
        m.views[0]
            .units
            .iter()
            .filter(|unit| unit.team == Team::Neutral && camp.spawn_box.contains(unit.pos))
            .map(|unit| {
                unit.effects
                    .iter()
                    .any(|effect| effect.id == EffectId::TORRENT_STUN)
            })
            .collect::<Vec<_>>()
    };
    assert!(
        m.until(90, |m| {
            let lifted = on_torrent(m);
            !lifted.is_empty() && lifted.into_iter().all(|airborne| airborne)
        }),
        "Torrent lifted the entire camp"
    );
    assert!(
        !camp.spawn_box.contains(m.hero(0).pos),
        "Kunkka remains outside while Torrent lifts the camp"
    );
    m.cheat(0, Cheat::CreepSpawning { on: true });
    m.cheat(0, Cheat::SetGameTime { seconds: 119 });
    m.advance(31);

    m.place(1, camp.pos + Vec2::from_ints(150, 0));
    let stacked = m.views[1]
        .units
        .iter()
        .filter(|unit| {
            unit.team == Team::Neutral
                && camp.spawn_box.contains(unit.pos)
                && unit
                    .effects
                    .iter()
                    .any(|effect| effect.id == EffectId::STACKED_NEUTRAL)
        })
        .max_by_key(|unit| unit.max_hp)
        .expect("the camp refilled at 2:00 while Torrent lifted the original pack");
    let (stacked, hp) = (stacked.id, stacked.hp);
    if hp > 650 {
        m.cheat(
            1,
            Cheat::Damage {
                target: Target::Unit(stacked),
                amount: u16::try_from(hp - 300).expect("bounded creep health"),
                kind: DamageKind::Pure,
            },
        );
    }
    let stacker_gold = |m: &Scenario| {
        let seat = m.views[0].player(SlotId(0)).expect("Kunkka's seat");
        seat.gold.expect("own gold") - seat.reliable_gold.expect("own reliable gold")
    };
    let before = stacker_gold(&m);
    m.use_item(1, dagon, Target::Unit(stacked));
    m.advance(16);
    let bounty = m.events[1]
        .iter()
        .find_map(|(_, event)| match event {
            EventKind::Died { unit, bounty, .. } if *unit == stacked => *bounty,
            _ => None,
        })
        .expect("Lina killed the stacked neutral with Dagon and earned its bounty");
    let bonus = stacker_gold(&m) - before;
    assert!(
        bounty * 30 / 100 > bounty * 25 / 100,
        "the {bounty}-gold bounty distinguishes the two rates"
    );
    // 30% of the killer's bounty (7.33c notes); the only slack is rounding to whole gold.
    assert!(
        (bonus * 100 - bounty * 30).abs() < 100,
        "the stacker should get 30% of Lina's {bounty} gold ({}.{:02}), got {bonus}",
        bounty * 30 / 100,
        bounty * 30 % 100
    );
}
