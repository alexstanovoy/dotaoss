//! Gameplay parity witnesses for Dota 2 7.42a, build 6997.

mod common;

use std::collections::BTreeSet;

use bota_core::{DOTA_ID, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, ControlKind, DamageKind, EffectId, EntityId, EventKind, Fixed,
    HeroId, Inflictor, ItemId, ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, SlotId,
    StatusFlags, TalentSlot, Target, Team, UnitKind, UnitView, UpgradeKind, Vec2, WorldView,
};
use bota_replay::project::TeamProjector;
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
const SECOND: u32 = rules::TICKS_PER_SECOND;

struct Match {
    game: LocalMatch,
    views: Vec<Option<WorldView>>,
    events: Vec<Vec<EventKind>>,
}

impl Match {
    fn start(picks: &[(Team, HeroId)], recorded: bool) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        config.neutral_items = true;
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let delays = vec![OrderDelay::NONE; picks.len()];
        let (game, opening) = if recorded {
            LocalMatch::new_recorded(&config, &delays).expect("start recorded match")
        } else {
            LocalMatch::new(&config, &delays).expect("start match")
        };
        let mut scene = Self {
            game,
            views: vec![None; picks.len()],
            events: vec![Vec::new(); picks.len()],
        };
        assert!(scene.record(opening).is_empty(), "start rejected an order");
        scene.cheat(0, Cheat::CreepSpawning { on: false });
        scene
    }

    fn new(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, false)
    }

    fn recorded(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, true)
    }

    fn duel(first: HeroId, second: HeroId) -> Self {
        Self::new(&[(Team::Radiant, first), (Team::Dire, second)])
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) -> Vec<(usize, RejectReason)> {
        let mut rejects = Vec::new();
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = Some(view),
                    ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                    ServerMsg::OrderRejected { reason, .. } => {
                        rejects.push((seat, reason));
                    }
                    _ => {}
                }
            }
        }
        rejects
    }

    fn step(&mut self, orders: &[&[OutgoingOrder]]) -> Vec<(usize, RejectReason)> {
        let streams = self.game.step(orders).expect("server tick");
        self.record(streams)
    }

    fn wait(&mut self, ticks: u32) {
        let orders = vec![&[][..]; self.views.len()];
        for _ in 0..ticks {
            let rejects = self.step(&orders);
            assert!(rejects.is_empty(), "deferred rejection: {rejects:?}");
        }
    }

    fn issue(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        let rejects = self.try_issue(seat, unit, order);
        assert!(
            rejects.is_empty(),
            "seat {seat} rejected {order:?}: {rejects:?}"
        );
    }

    fn try_issue(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Vec<(usize, RejectReason)> {
        let tick = self.game.tick();
        let outgoing = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders = vec![&[][..]; self.views.len()];
        orders[seat] = &outgoing;
        self.step(&orders)
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.issue(seat, None, Order::Cheat { cheat });
    }

    fn level_to(&mut self, seat: usize, target_level: u8) {
        let current = self.hero(seat).level;
        if target_level > current {
            self.cheat(
                seat,
                Cheat::Levels {
                    count: target_level - current,
                },
            );
        }
        assert_eq!(self.hero(seat).level, target_level, "hero level setup");
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
    }

    fn give_item(&mut self, seat: usize, item: ItemId) -> ItemSlot {
        self.cheat(seat, Cheat::Item { item });
        self.item_slot(seat, item)
    }

    fn view(&self, seat: usize) -> &WorldView {
        self.views[seat].as_ref().expect("seat snapshot")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        let view = self.view(seat);
        view.unit(view.players[seat].unit.expect("hero handle"))
            .expect("hero view")
    }

    fn target(&self, seat: usize, target_seat: usize) -> Target {
        Target::Unit(self.handle(seat, target_seat))
    }

    fn handle(&self, seat: usize, target_seat: usize) -> EntityId {
        let unit = self.game.hero_of(target_seat).expect("target hero");
        self.game.handle_of(seat, unit).expect("visible hero")
    }

    fn sees_hero(&self, seat: usize, target_seat: usize) -> bool {
        let Some(unit) = self.game.hero_of(target_seat) else {
            return false;
        };
        self.game
            .handle_of(seat, unit)
            .is_some_and(|handle| self.view(seat).unit(handle).is_some())
    }

    fn slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|entry| entry.id == ability)
            .unwrap_or_else(|| panic!("seat {seat} lacks {ability:?}"));
        AbilitySlot(slot as u8)
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        let slot = self.slot(seat, ability);
        self.issue(seat, None, Order::Learn { slot });
        assert!(
            self.hero(seat).abilities[usize::from(slot.0)]
                .level
                .is_some_and(|level| level >= 1),
            "expected seat {seat} to learn {ability:?}"
        );
    }

    fn learn_to(&mut self, seat: usize, ability: AbilityId, level: u8) {
        let slot = self.slot(seat, ability);
        while self.hero(seat).abilities[usize::from(slot.0)]
            .level
            .unwrap_or(0)
            < level
        {
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
        }
        assert_eq!(
            self.hero(seat).abilities[usize::from(slot.0)].level,
            Some(level),
            "expected seat {seat} {ability:?} at level {level}"
        );
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.slot(seat, ability);
        self.issue(seat, None, Order::Cast { slot, target });
    }

    fn item_slot(&self, seat: usize, item: ItemId) -> ItemSlot {
        let hero = self.hero(seat);
        if let Some(index) = hero
            .items
            .iter()
            .position(|entry| entry.is_some_and(|item_view| item_view.id == item))
        {
            return ItemSlot(index as u8);
        }
        if hero
            .neutral
            .is_some_and(|equipped| equipped.artifact == item)
        {
            return ItemSlot::NEUTRAL;
        }
        panic!("item {item:?} missing from seat {seat} inventory");
    }

    fn use_item(&mut self, seat: usize, item: ItemId, target: Target) {
        let slot = self.item_slot(seat, item);
        self.issue(seat, None, Order::Use { slot, target });
    }

    fn clear_events(&mut self) {
        for log in &mut self.events {
            log.clear();
        }
    }
}

fn has_effect(unit: &UnitView, effect: EffectId) -> bool {
    unit.effects.iter().any(|entry| entry.id == effect)
}

fn effect_stacks(unit: &UnitView, effect: EffectId) -> u32 {
    unit.effects
        .iter()
        .find(|entry| entry.id == effect)
        .and_then(|entry| entry.stacks)
        .unwrap_or(0)
}

fn has_status(unit: &UnitView, flag: u32) -> bool {
    unit.statuses.bits & flag != 0
}

fn distance_int(a: Vec2, b: Vec2) -> i32 {
    let dx = f64::from(a.x.to_int() - b.x.to_int());
    let dy = f64::from(a.y.to_int() - b.y.to_int());
    dx.hypot(dy).round() as i32
}

// ---------------------------------------------------------------------------
// Disruptor
// ---------------------------------------------------------------------------

/// Electromagnetic Repulsion only accumulates enemy hero damage taken
/// from sources within its 400-unit effect radius.
#[test]
fn disruptor_electromagnetic_repulsion_ignores_effect_radius() {
    let mut scene = Match::duel(HeroId::DISRUPTOR, HeroId::SNIPER);
    scene.level_to(0, 6);
    scene.level_to(1, 6);
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(700, 0));
    scene.give_item(1, ItemId::DAGON_5);
    scene.wait(2);

    let repulsion_slot = scene.slot(0, AbilityId::ELECTROMAGNETIC_REPULSION);
    assert_eq!(
        scene.hero(0).abilities[usize::from(repulsion_slot.0)].cooldown_left,
        0,
        "Electromagnetic Repulsion must start off cooldown"
    );

    let disruptor_hp_before = scene.hero(0).hp;
    let target = scene.target(1, 0);
    scene.use_item(1, ItemId::DAGON_5, target);
    scene.wait(10);

    let damage_taken = disruptor_hp_before - scene.hero(0).hp;
    assert!(
        damage_taken >= 400,
        "Dagon 5 from 700 units away must exceed the 250-damage threshold, dealt {damage_taken}"
    );
    let cooldown = scene.hero(0).abilities[usize::from(repulsion_slot.0)].cooldown_left;
    assert_eq!(
        cooldown, 0,
        "Electromagnetic Repulsion must not accumulate damage from an enemy 700 units away \
         (outside its 400-unit effect radius), but triggered with cooldown {cooldown}"
    );
}

/// Kinetic Field blocks flying movement (such as Batrider Firefly);
/// only debuff immunity or teleports may cross the barrier.
#[test]
fn disruptor_kinetic_field_lets_flying_units_pass_through() {
    let mut scene = Match::duel(HeroId::DISRUPTOR, HeroId::BATRIDER);
    scene.level_to(0, 7);
    scene.level_to(1, 6);
    scene.learn_to(0, AbilityId::KINETIC_FIELD, 4);
    scene.learn(1, AbilityId::FIREFLY);
    scene.place(0, ARENA + Vec2::from_ints(-450, 0));
    scene.place(1, ARENA);
    scene.wait(2);

    scene.cast(0, AbilityId::KINETIC_FIELD, Target::Pos(ARENA));
    scene.wait(40);
    let caster = scene.hero(0).id;
    assert!(
        scene.events[0].iter().any(|event| matches!(
            event,
            EventKind::AbilityCast { caster: unit, ability: AbilityId::KINETIC_FIELD, .. }
                if *unit == caster
        )),
        "Kinetic Field must be cast and formed"
    );

    scene.cast(1, AbilityId::FIREFLY, Target::None);
    scene.wait(2);
    assert!(
        has_status(scene.hero(1), StatusFlags::FLYING_MOVEMENT),
        "Batrider must have flying movement from Firefly"
    );

    scene.issue(
        1,
        None,
        Order::Move {
            target: Target::Pos(ARENA + Vec2::from_ints(900, 0)),
        },
    );
    scene.wait(60);

    let dist_from_center = distance_int(scene.hero(1).pos, ARENA);
    assert!(
        dist_from_center <= 350,
        "Flying Batrider must remain trapped inside Kinetic Field (radius 350), \
         but flew {dist_from_center} units from center"
    );
}

/// Thunder Strike grants continuous vision of the debuffed target for
/// its duration, not just a stationary ground viewer at each impact point.
#[test]
fn disruptor_thunder_strike_fails_to_grant_continuous_target_vision() {
    let mut scene = Match::duel(HeroId::DISRUPTOR, HeroId::ANTIMAGE);
    scene.cheat(0, Cheat::TimeOfDay { night: true });
    scene.level_to(1, 7);
    scene.learn(0, AbilityId::THUNDER_STRIKE);
    scene.learn_to(1, AbilityId::ANTIMAGE_BLINK, 4);
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(700, 0));
    scene.wait(2);

    let target = scene.target(0, 1);
    scene.cast(0, AbilityId::THUNDER_STRIKE, target);
    scene.wait(10);
    assert!(
        has_effect(scene.hero(1), EffectId::THUNDER_STRIKE),
        "Anti-Mage must carry Thunder Strike debuff"
    );

    // Blink 1200 units east (total 1900 units from Disruptor, outside 800-unit night vision
    // and outside the 260-unit stationary impact viewer at ARENA + 700).
    let blink_dest = ARENA + Vec2::from_ints(1900, 0);
    scene.cast(1, AbilityId::ANTIMAGE_BLINK, Target::Pos(blink_dest));
    scene.wait(18);

    assert!(
        has_effect(scene.hero(1), EffectId::THUNDER_STRIKE),
        "Thunder Strike debuff must still be active between strikes"
    );
    let dist = distance_int(scene.hero(0).pos, scene.hero(1).pos);
    assert!(
        dist >= 1500,
        "Anti-Mage must have blinked outside Disruptor's night vision, distance {dist}"
    );
    assert!(
        scene.sees_hero(0, 1),
        "Disruptor must maintain continuous vision of a Thunder Strike debuffed target \
         even after it blinks away between strikes"
    );
}

/// Aghanim's Shard Kinetic Field touch repulsion must knock a trapped
/// enemy inward away from the barrier rim, not radially outward into the wall.
#[test]
fn disruptor_shard_kinetic_field_pushes_trapped_enemy_outward_instead_of_inward() {
    let mut scene = Match::duel(HeroId::DISRUPTOR, HeroId::SVEN);
    scene.level_to(0, 7);
    scene.learn_to(0, AbilityId::KINETIC_FIELD, 4);
    scene.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let center = ARENA;
    scene.place(0, center + Vec2::from_ints(-450, 0));
    scene.place(1, center + Vec2::from_ints(200, 0));
    scene.cheat(
        1,
        Cheat::Control {
            target: Target::None,
            control: ControlKind::Root,
            ticks: 36,
        },
    );
    scene.wait(2);

    scene.clear_events();
    let caster = scene.hero(0).id;
    scene.cast(0, AbilityId::KINETIC_FIELD, Target::Pos(center));
    scene.wait(38);
    assert!(
        scene.events[0].iter().any(|event| matches!(
            event,
            EventKind::AbilityCast { caster: unit, ability: AbilityId::KINETIC_FIELD, .. }
                if *unit == caster
        )),
        "Kinetic Field must be cast"
    );
    assert!(
        distance_int(scene.hero(1).pos, center) < 300,
        "Sven must remain inside Kinetic Field after formation, got dist {}",
        distance_int(scene.hero(1).pos, center)
    );
    assert!(
        !has_status(scene.hero(1), StatusFlags::ROOTED),
        "Sven root must have expired before walking into the rim"
    );

    // Walk Sven straight east into the inner rim of Kinetic Field until Shard touch repulsion triggers.
    scene.issue(
        1,
        None,
        Order::MoveDirection {
            toward: center + Vec2::from_ints(800, 0),
        },
    );
    let mut touched_dist = None;
    for _ in 0..45 {
        scene.wait(1);
        let repulsed = scene
            .hero(1)
            .forced
            .is_some_and(|forced| forced.ability == AbilityId::ELECTROMAGNETIC_REPULSION);
        if repulsed {
            touched_dist = Some(distance_int(scene.hero(1).pos, center));
            scene.issue(
                1,
                None,
                Order::Move {
                    target: Target::None,
                },
            );
            break;
        }
    }
    let touch_dist = touched_dist.expect(
        "Sven must touch Kinetic Field rim and trigger Shard Electromagnetic Repulsion push",
    );

    // Let the knockback finish while Sven is stopped.
    scene.wait(15);
    let after_dist = distance_int(scene.hero(1).pos, center);
    assert!(
        after_dist + 100 < touch_dist && after_dist < 250,
        "Shard Kinetic Field touch must knock a trapped enemy inward toward the field center \
         (touched at {touch_dist}u from center, ended at {after_dist}u)"
    );
}

// ---------------------------------------------------------------------------
// Grimstroke
// ---------------------------------------------------------------------------

/// Stroke of Fate must count illusions as creeps (+40 dmg/target at L4)
/// rather than real heroes (+80 dmg/target at L4).
#[test]
fn grimstroke_stroke_of_fate_counts_illusions_as_heroes() {
    let cast_stroke = |with_illusion: bool| -> i32 {
        let mut scene = Match::duel(HeroId::GRIMSTROKE, HeroId::SVEN);
        scene.level_to(0, 7);
        scene.learn_to(0, AbilityId::STROKE_OF_FATE, 4);
        // Toggle straight-line alt-cast so the stroke travels straight along the X axis.
        let stroke_slot = scene.slot(0, AbilityId::STROKE_OF_FATE);
        scene.issue(0, None, Order::ToggleAuto { slot: stroke_slot });
        scene.place(0, ARENA);
        scene.place(1, ARENA + Vec2::from_ints(700, 0));
        scene.cheat(
            1,
            Cheat::Control {
                target: Target::None,
                control: ControlKind::Root,
                ticks: 240,
            },
        );
        if with_illusion {
            scene.give_item(1, ItemId::MANTA);
            scene.wait(2);
            scene.use_item(1, ItemId::MANTA, Target::None);
            scene.wait(8);
            let illusions: Vec<EntityId> = scene
                .view(1)
                .units
                .iter()
                .filter(|unit| unit.is_illusion && unit.team == Team::Dire)
                .map(|unit| unit.id)
                .collect();
            assert_eq!(illusions.len(), 2, "Manta must create two Dire illusions");
            // Keep real Sven at +700, move one illusion onto the Stroke line at +350,
            // and move the other illusion far off-axis so only one illusion is hit.
            scene.place(1, ARENA + Vec2::from_ints(700, 0));
            scene.cheat(
                1,
                Cheat::Control {
                    target: Target::None,
                    control: ControlKind::Root,
                    ticks: 240,
                },
            );
            scene.issue(
                1,
                Some(illusions[0]),
                Order::Move {
                    target: Target::Pos(ARENA + Vec2::from_ints(350, 0)),
                },
            );
            scene.issue(
                1,
                Some(illusions[1]),
                Order::Move {
                    target: Target::Pos(ARENA + Vec2::from_ints(700, 800)),
                },
            );
            scene.wait(45);
            scene.issue(
                1,
                Some(illusions[0]),
                Order::Move {
                    target: Target::None,
                },
            );
            let illu_pos = scene
                .view(1)
                .unit(illusions[0])
                .expect("path illusion alive")
                .pos;
            assert!(
                illu_pos.x > ARENA.x + Fixed::from_int(150)
                    && illu_pos.x < ARENA.x + Fixed::from_int(650)
                    && (illu_pos.y - ARENA.y).abs() < Fixed::from_int(60),
                "path illusion must stand on the Stroke of Fate line, got {illu_pos:?}"
            );
        } else {
            scene.wait(2);
        }

        scene.clear_events();
        let sven_id = scene.hero(1).id;
        scene.cast(
            0,
            AbilityId::STROKE_OF_FATE,
            Target::Pos(ARENA + Vec2::from_ints(900, 0)),
        );
        scene.wait(70);

        let hits: Vec<(EntityId, i32)> = scene.events[1]
            .iter()
            .filter_map(|event| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::STROKE_OF_FATE)),
                    ..
                } => Some((*target, *amount)),
                _ => None,
            })
            .collect();
        if with_illusion {
            assert_eq!(
                hits.len(),
                2,
                "Stroke of Fate must hit exactly one illusion plus real Sven, got {hits:?}"
            );
        }
        hits.into_iter()
            .find_map(|(target, amount)| (target == sven_id).then_some(amount))
            .expect("real Sven must be hit by Stroke of Fate")
    };

    let solo_dmg = cast_stroke(false);
    let after_illusion_dmg = cast_stroke(true);
    let delta = after_illusion_dmg - solo_dmg;
    // Level 4 Stroke of Fate adds +40 raw per creep/illusion (~26-30 post-MR accounting for Manta +10 INT),
    // versus +80 raw per hero (~55-60 post-MR).
    assert!(
        (24..=32).contains(&delta),
        "Passing through one illusion must add exact creep/illusion bonus (+40 raw = ~26-30 post-MR), \
         not hero bonus (+80 raw = ~55-60 post-MR): solo={solo_dmg}, after_illusion={after_illusion_dmg}, delta={delta}"
    );
}

/// Reflected spells (such as Lotus Orb Echo Shell) targeting a Soulbound
/// hero must also duplicate onto the bound partner.
#[test]
fn grimstroke_soulbind_fails_to_duplicate_reflected_spells() {
    let mut scene = Match::new(&[
        (Team::Radiant, HeroId::GRIMSTROKE),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::LION),
        (Team::Dire, HeroId::AXE),
    ]);
    scene.level_to(0, 6);
    scene.learn(0, AbilityId::SOULBIND);
    scene.learn(2, AbilityId::HEX);
    scene.give_item(1, ItemId::LOTUS_ORB);

    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(200, 0));
    scene.place(2, ARENA + Vec2::from_ints(500, 0));
    scene.place(3, ARENA + Vec2::from_ints(500, 250));
    scene.wait(2);

    // Soulbind Dire Lion and Dire Axe together.
    let lion_from_grim = scene.target(0, 2);
    scene.cast(0, AbilityId::SOULBIND, lion_from_grim);
    scene.wait(8);
    assert!(
        has_effect(scene.hero(2), EffectId::SOULBIND)
            && has_effect(scene.hero(3), EffectId::SOULBIND),
        "Lion and Axe must both be Soulbound"
    );

    // Radiant Sven activates Lotus Orb on himself, then Dire Lion casts Hex on Sven.
    let self_sven = scene.target(1, 1);
    scene.use_item(1, ItemId::LOTUS_ORB, self_sven);
    scene.wait(2);
    assert!(
        has_effect(scene.hero(1), EffectId::LOTUS_ORB_ACTIVE),
        "Sven must carry Lotus Orb Echo Shell"
    );

    let sven_from_lion = scene.target(2, 1);
    scene.cast(2, AbilityId::HEX, sven_from_lion);
    scene.wait(10);

    assert!(
        has_status(scene.hero(2), StatusFlags::HEXED),
        "Lotus Orb must reflect Hex onto Dire Lion"
    );
    assert!(
        has_status(scene.hero(3), StatusFlags::HEXED),
        "Soulbind must duplicate Lotus-reflected Hex from Dire Lion onto Soulbound Dire Axe"
    );
}

/// Soulbind duration must respect the primary target's status resistance
/// and end the link on both heroes when the primary debuff expires.
#[test]
fn grimstroke_soulbind_ignores_primary_status_resistance() {
    let mut scene = Match::new(&[
        (Team::Radiant, HeroId::GRIMSTROKE),
        (Team::Dire, HeroId::SVEN),
        (Team::Dire, HeroId::AXE),
    ]);
    scene.level_to(0, 6);
    scene.learn(0, AbilityId::SOULBIND);
    scene.give_item(1, ItemId::SANGE_AND_YASHA);

    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(400, 0));
    scene.place(2, ARENA + Vec2::from_ints(400, 250));
    scene.wait(2);

    assert!(
        scene.hero(1).status_resist > Fixed::ZERO,
        "Sven carrying Sange and Yasha must have positive status resistance"
    );

    let sven_target = scene.target(0, 1);
    scene.cast(0, AbilityId::SOULBIND, sven_target);
    scene.wait(6);
    assert!(
        has_effect(scene.hero(1), EffectId::SOULBIND)
            && has_effect(scene.hero(2), EffectId::SOULBIND),
        "Both Sven and Axe must be Soulbound initially"
    );

    // Level 1 Soulbind is 6.0s (180 ticks). With 16% status resistance on primary Sven (S&Y 7.42a),
    // Soulbind expires at 5.04s (~151 ticks): still bound at tick 146 (4.87s), unbound by tick 160 (5.33s).
    scene.wait(140);
    assert!(
        has_effect(scene.hero(1), EffectId::SOULBIND)
            && has_effect(scene.hero(2), EffectId::SOULBIND),
        "Soulbind must still bind both heroes just before 5.04s expiry under 16% SR"
    );
    scene.wait(14);
    let primary_bound = has_effect(scene.hero(1), EffectId::SOULBIND);
    let secondary_bound = has_effect(scene.hero(2), EffectId::SOULBIND);
    assert!(
        !primary_bound && !secondary_bound,
        "Soulbind must expire early under primary target's status resistance (~5.04s vs 6.0s): \
         at 5.3s primary_bound={primary_bound}, secondary_bound={secondary_bound}"
    );
}

/// Grimstroke's Scepter Dark Portrait illusion must copy the target
/// hero's vision rather than being clamped to standard illusion 800/400 vision.
#[test]
fn grimstroke_dark_portrait_suffers_illusion_vision_penalty() {
    let mut scene = Match::duel(HeroId::GRIMSTROKE, HeroId::SVEN);
    scene.cheat(0, Cheat::TimeOfDay { night: false });
    scene.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(500, 0));
    scene.wait(2);

    let sven_vision = scene
        .hero(1)
        .vision_radius
        .expect("Sven has daytime vision radius");
    assert_eq!(
        sven_vision.to_int(),
        1800,
        "Sven daytime vision must be 1800"
    );

    let sven_target = scene.target(0, 1);
    scene.cast(0, AbilityId::DARK_PORTRAIT, sven_target);
    scene.wait(15);

    let portrait = scene
        .view(0)
        .units
        .iter()
        .find(|unit| {
            unit.team == Team::Radiant && unit.is_illusion && unit.hero == Some(HeroId::SVEN)
        })
        .expect("Dark Portrait must spawn a Radiant illusion of Sven");
    let portrait_vision = portrait
        .vision_radius
        .expect("Dark Portrait has vision radius")
        .to_int();
    assert_eq!(
        portrait_vision,
        sven_vision.to_int(),
        "Dark Portrait must copy the target hero's 1800 daytime vision instead of clamping to 800, \
         got {portrait_vision}"
    );
}

/// Ink Trail debuff applied by Grimstroke's illusion must still reduce
/// the debuffed enemy's outgoing damage against real Grimstroke.
#[test]
fn grimstroke_illusion_ink_trail_grants_zero_damage_reduction_to_grimstroke() {
    let verify_illusion_ink_trail = |use_dark_portrait: bool| {
        let mut scene = Match::duel(HeroId::GRIMSTROKE, HeroId::SVEN);
        // Level 20 Grimstroke gives 15% Ink Trail reduction; Rapier on Sven makes 15% (~50 dmg)
        // far larger than base attack damage spread (+/- 1). Equip Manta before baseline so
        // Grimstroke's armor is identical in both measurements.
        scene.level_to(0, 20);
        if use_dark_portrait {
            scene.cheat(0, Cheat::ToggleUpgrade { scepter: true });
        } else {
            scene.give_item(0, ItemId::MANTA);
        }
        scene.give_item(1, ItemId::RAPIER);
        // Disarm real Grimstroke for the whole test so only his illusion can apply Ink Trail.
        scene.cheat(
            0,
            Cheat::Control {
                target: Target::None,
                control: ControlKind::Disarm,
                ticks: 600,
            },
        );
        scene.place(0, ARENA);
        scene.place(1, ARENA + Vec2::from_ints(150, 0));
        scene.wait(2);

        // Prevent Grimstroke from auto-attacking Sven before baseline measurement.
        scene.issue(
            0,
            None,
            Order::Move {
                target: Target::None,
            },
        );
        scene.clear_events();
        let grim_from_sven = scene.target(1, 0);
        scene.issue(
            1,
            None,
            Order::Attack {
                target: grim_from_sven,
            },
        );
        let mut baseline_dmg = None;
        for _ in 0..45 {
            scene.wait(1);
            if let Some(dmg) = scene.events[0].iter().find_map(|event| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    ..
                } if *target == scene.hero(0).id && *amount > 0 => Some(*amount),
                _ => None,
            }) {
                baseline_dmg = Some(dmg);
                break;
            }
        }
        let baseline = baseline_dmg.expect("Sven must land a baseline attack on Grimstroke");
        assert!(
            !has_effect(scene.hero(1), EffectId::INK_TRAIL_DEBUFF),
            "Sven must not have Ink Trail during baseline hit"
        );

        scene.cheat(
            0,
            Cheat::RefreshHero {
                spells: true,
                health: true,
            },
        );
        if use_dark_portrait {
            scene.place(0, ARENA + Vec2::from_ints(-400, 0));
            let sven_from_grim = scene.target(0, 1);
            scene.cast(0, AbilityId::DARK_PORTRAIT, sven_from_grim);
        } else {
            scene.use_item(0, ItemId::MANTA, Target::None);
            scene.wait(8);
            let illusions: Vec<EntityId> = scene
                .view(0)
                .units
                .iter()
                .filter(|unit| unit.is_illusion && unit.team == Team::Radiant)
                .map(|unit| unit.id)
                .collect();
            assert_eq!(
                illusions.len(),
                2,
                "Manta must create two Grimstroke illusions"
            );
            scene.place(0, ARENA + Vec2::from_ints(-700, 0));
            let sven_from_grim = scene.target(0, 1);
            scene.issue(
                0,
                Some(illusions[0]),
                Order::Attack {
                    target: sven_from_grim,
                },
            );
        }
        for _ in 0..60 {
            scene.wait(1);
            if has_effect(scene.hero(1), EffectId::INK_TRAIL_DEBUFF) {
                break;
            }
        }
        assert!(
            has_effect(scene.hero(1), EffectId::INK_TRAIL_DEBUFF),
            "Grimstroke illusion (dark_portrait={use_dark_portrait}) must apply Ink Trail debuff to Sven"
        );

        // Move real Grimstroke back next to Sven and measure Sven's attack damage against real Grimstroke.
        scene.place(0, ARENA);
        scene.issue(
            0,
            None,
            Order::Move {
                target: Target::None,
            },
        );
        scene.clear_events();
        let grim_from_sven = scene.target(1, 0);
        scene.issue(
            1,
            None,
            Order::Attack {
                target: grim_from_sven,
            },
        );
        let mut reduced_dmg = None;
        for _ in 0..45 {
            scene.wait(1);
            if let Some(dmg) = scene.events[0].iter().find_map(|event| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    ..
                } if *target == scene.hero(0).id && *amount > 0 => Some(*amount),
                _ => None,
            }) {
                reduced_dmg = Some(dmg);
                break;
            }
        }
        let reduced = reduced_dmg.expect("Sven must land an attack on Grimstroke while debuffed");
        assert!(
            has_effect(scene.hero(1), EffectId::INK_TRAIL_DEBUFF),
            "Ink Trail debuff must still be active on Sven when the hit lands"
        );
        let expected_reduced = baseline * 85 / 100;
        assert!(
            (reduced - expected_reduced).abs() <= 6,
            "Ink Trail applied by Grimstroke illusion (dark_portrait={use_dark_portrait}) must reduce \
             damage dealt to real Grimstroke by exact 15% at L20 (baseline={baseline}, expected~={expected_reduced}, got={reduced})"
        );
    };

    verify_illusion_ink_trail(false);
    verify_illusion_ink_trail(true);
}

/// Soulbind must duplicate unit-targeted items (such as Eul's Scepter)
/// onto the bound partner even when the partner stands outside item cast range.
#[test]
fn grimstroke_soulbind_fails_to_duplicate_items_past_cast_range() {
    let mut scene = Match::new(&[
        (Team::Radiant, HeroId::GRIMSTROKE),
        (Team::Dire, HeroId::SVEN),
        (Team::Dire, HeroId::AXE),
    ]);
    scene.level_to(0, 6);
    scene.learn(0, AbilityId::SOULBIND);
    scene.give_item(0, ItemId::CYCLONE);

    // Sven is 500u from Grimstroke (inside Eul's 550 range); Axe is 950u from Grimstroke
    // (outside Eul's 550 range, but 450u <= 600u from Sven so Soulbind binds them).
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(500, 0));
    scene.place(2, ARENA + Vec2::from_ints(950, 0));
    scene.wait(2);

    let sven_target = scene.target(0, 1);
    scene.cast(0, AbilityId::SOULBIND, sven_target);
    scene.wait(8);
    assert!(
        has_effect(scene.hero(1), EffectId::SOULBIND)
            && has_effect(scene.hero(2), EffectId::SOULBIND),
        "Sven and Axe must both be Soulbound"
    );

    let sven_target = scene.target(0, 1);
    scene.use_item(0, ItemId::CYCLONE, sven_target);
    scene.wait(8);

    assert!(
        has_effect(scene.hero(1), EffectId::CYCLONE),
        "Eul's Scepter must cyclone primary target Sven"
    );
    assert!(
        has_effect(scene.hero(2), EffectId::CYCLONE),
        "Soulbind must duplicate Eul's Scepter onto bound partner Axe even past Eul's cast range"
    );
}

// ---------------------------------------------------------------------------
// Nyx Assassin
// ---------------------------------------------------------------------------

/// Aghanim's Shard Vendetta must haste Nyx Assassin for the first 15s
/// (cannot be slowed below 550 MS, including by Hex, per Patch 7.41 "is hasted").
#[test]
fn nyx_shard_vendetta_is_not_hasted_under_slow() {
    let mut scene = Match::duel(HeroId::NYX_ASSASSIN, HeroId::LION);
    scene.level_to(0, 6);
    scene.learn(0, AbilityId::VENDETTA);
    scene.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    scene.learn(1, AbilityId::HEX);
    let gem = item_by_key("item_gem").expect("Gem of True Sight ID");
    scene.give_item(1, gem);

    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(300, 0));
    scene.wait(2);

    scene.cast(0, AbilityId::VENDETTA, Target::None);
    scene.wait(3);
    assert!(
        has_effect(scene.hero(0), EffectId::NYX_VENDETTA_FAST),
        "Shard Vendetta must apply its 15s fast/haste buff"
    );

    let nyx_target = scene.target(1, 0);
    scene.cast(1, AbilityId::HEX, nyx_target);
    scene.wait(5);
    assert!(
        has_status(scene.hero(0), StatusFlags::HEXED),
        "Lion must Hex Nyx Assassin"
    );
    assert!(
        has_effect(scene.hero(0), EffectId::NYX_VENDETTA_FAST),
        "Vendetta 15s haste buff must still be active under Hex"
    );

    let speed = scene.hero(0).move_speed.to_int();
    assert_eq!(
        speed, 550,
        "Shard Vendetta must enforce exact 550 haste floor during its first 15s even under Hex, \
         got {speed}"
    );
}

// ---------------------------------------------------------------------------
// Primal Beast
// ---------------------------------------------------------------------------

/// Level 25 Colossal Trample talent must double Colossal slow resistance
/// and AoE during Trample without adding bogus HP-scaled flat Trample damage.
#[test]
fn primal_beast_l25_colossal_trample_talent_misimplemented() {
    let measure_trample = |with_talent: bool| -> (i32, i32) {
        let mut scene = Match::duel(HeroId::PRIMAL_BEAST, HeroId::SVEN);
        scene.level_to(0, 25);
        scene.learn_to(0, AbilityId::TRAMPLE, 1);
        if with_talent {
            scene.issue(
                0,
                None,
                Order::LearnTalent {
                    talent: TalentSlot(7),
                },
            );
        }
        scene.give_item(1, ItemId::DIFFUSAL_BLADE);
        scene.place(0, ARENA);
        scene.place(1, ARENA + Vec2::from_ints(120, 0));
        scene.wait(5);

        scene.clear_events();
        scene.cast(0, AbilityId::TRAMPLE, Target::None);
        scene.wait(2);
        assert!(
            has_effect(scene.hero(0), EffectId::TRAMPLE),
            "Primal Beast must have Trample active"
        );

        // Apply Diffusal Blade's 100% slow to Primal Beast during Trample.
        let pb_target = scene.target(1, 0);
        scene.use_item(1, ItemId::DIFFUSAL_BLADE, pb_target);
        scene.wait(2);
        let slowed_ms = scene.hero(0).move_speed.to_int();

        // Walk 220u so at least one Trample stomp hits Sven.
        scene.issue(
            0,
            None,
            Order::Move {
                target: Target::Pos(ARENA + Vec2::from_ints(220, 0)),
            },
        );
        let mut first_stomp = None;
        for _ in 0..40 {
            scene.wait(1);
            if let Some(dmg) = scene.events[1].iter().find_map(|event| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::TRAMPLE)),
                    ..
                } if *target == scene.hero(1).id && *amount > 0 => Some(*amount),
                _ => None,
            }) {
                first_stomp = Some(dmg);
                break;
            }
        }
        (first_stomp.expect("Trample must stomp Sven"), slowed_ms)
    };

    let (dmg_without, ms_without) = measure_trample(false);
    let (dmg_with, ms_with) = measure_trample(true);
    // Colossal grants slow resistance doubled during Trample with L25 talent:
    // under Diffusal Blade's 100% slow, L25 Trample boosts slowed MS from ~130 to ~184 (+54 MS)
    // while keeping identical Trample stomp damage (no bogus HP-based flat damage).
    assert!(
        dmg_with == dmg_without && ms_with >= ms_without + 50 && ms_with >= 180,
        "L25 Colossal Trample talent must double Colossal slow resistance during Trample \
         without adding bogus HP-based Trample damage: \
         without=(dmg={dmg_without}, ms={ms_without}), with=(dmg={dmg_with}, ms={ms_with})"
    );
}

/// Aghanim's Shard Rock Throw must grant Uproar stacks when hitting an
/// enemy hero.
#[test]
fn primal_beast_rock_throw_grants_no_uproar_stacks() {
    let mut scene = Match::duel(HeroId::PRIMAL_BEAST, HeroId::SVEN);
    scene.level_to(0, 6);
    scene.learn(0, AbilityId::UPROAR);
    scene.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(650, 0));
    scene.wait(2);

    assert_eq!(
        effect_stacks(scene.hero(0), EffectId::UPROAR_STACKS),
        0,
        "Primal Beast must start with 0 Uproar stacks"
    );

    scene.clear_events();
    scene.cast(
        0,
        AbilityId::ROCK_THROW,
        Target::Pos(ARENA + Vec2::from_ints(650, 0)),
    );
    scene.wait(70);

    let hit_sven = scene.events[1].iter().any(|event| {
        matches!(
            event,
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::ROCK_THROW)),
                ..
            } if *target == scene.hero(1).id && *amount > 0
        )
    });
    assert!(hit_sven, "Rock Throw must land on Sven");

    let stacks = effect_stacks(scene.hero(0), EffectId::UPROAR_STACKS);
    assert_eq!(
        stacks, 2,
        "Rock Throw hitting one enemy hero must grant exactly 2 Uproar stacks, got {stacks}"
    );
}

/// Primal Beast must be able to cancel Onslaught rush by issuing a Stop command.
#[test]
fn primal_beast_onslaught_cannot_be_cancelled_with_stop() {
    let mut scene = Match::duel(HeroId::PRIMAL_BEAST, HeroId::SVEN);
    scene.learn(0, AbilityId::ONSLAUGHT);
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(2500, 0));
    scene.wait(2);

    scene.cast(
        0,
        AbilityId::ONSLAUGHT,
        Target::Pos(ARENA + Vec2::from_ints(1800, 0)),
    );
    // Wait until windup finishes and Primal Beast enters active Onslaught rush.
    let mut entered_rush = false;
    for _ in 0..90 {
        scene.wait(1);
        if has_effect(scene.hero(0), EffectId::ONSLAUGHT_RUSH) {
            entered_rush = true;
            break;
        }
    }
    assert!(
        entered_rush,
        "fixture: Primal Beast must enter Onslaught rush after windup"
    );

    let pos_at_stop = scene.hero(0).pos;
    // Issue Stop (Order::Move with Target::None) during the rush.
    scene.issue(
        0,
        None,
        Order::Move {
            target: Target::None,
        },
    );
    scene.wait(12);

    let still_rushing = has_effect(scene.hero(0), EffectId::ONSLAUGHT_RUSH);
    let moved_after_stop = distance_int(scene.hero(0).pos, pos_at_stop);
    assert!(
        !still_rushing && moved_after_stop <= 40,
        "Issuing Stop during Onslaught rush must cancel the rush immediately \
         (still_rushing={still_rushing}, moved_after_stop={moved_after_stop})"
    );
}

/// Aghanim's Scepter Uproar projectiles must splinter into two angled
/// projectiles after split_delay (1.25s) instead of flying strictly unsplit.
#[test]
fn primal_beast_scepter_uproar_projectiles_never_splinter() {
    let mut scene = Match::duel(HeroId::PRIMAL_BEAST, HeroId::SVEN);
    scene.level_to(0, 6);
    scene.learn(0, AbilityId::UPROAR);
    scene.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(150, 0));
    scene.wait(2);

    // Let Sven hit Primal Beast once to build 1 Uproar stack.
    let pb_target = scene.target(1, 0);
    scene.issue(1, None, Order::Attack { target: pb_target });
    for _ in 0..45 {
        scene.wait(1);
        if effect_stacks(scene.hero(0), EffectId::UPROAR_STACKS) >= 1 {
            break;
        }
    }
    assert_eq!(
        effect_stacks(scene.hero(0), EffectId::UPROAR_STACKS),
        1,
        "Primal Beast must have 1 Uproar stack before casting Scepter Uproar"
    );

    // Move Sven out of the way so no projectiles are affected by hero death, then cast Uproar.
    scene.place(1, ARENA + Vec2::from_ints(0, 2500));
    scene.cast(0, AbilityId::UPROAR, Target::None);

    let mut seen_ids = BTreeSet::new();
    let mut max_pos_y = 0i32;
    let mut min_neg_y = 0i32;
    for _ in 0..160 {
        scene.wait(1);
        for proj in &scene.view(0).projectiles {
            if proj.inflictor == Some(Inflictor::Ability(AbilityId::UPROAR)) {
                seen_ids.insert(proj.id);
                let dy = (proj.pos.y - ARENA.y).to_int();
                if dy > max_pos_y {
                    max_pos_y = dy;
                }
                if dy < min_neg_y {
                    min_neg_y = dy;
                }
            }
        }
    }

    // With 1 stack, 3 waves spawn 6 initial projectiles along the X axis (y == ARENA.y).
    // After split_delay (1.25s), each of the 6 projectiles splinters into 2 angled projectiles
    // at +-30 deg -> 6 initial + 12 splinters = 18 unique projectiles deflecting both +Y and -Y.
    assert_eq!(
        seen_ids.len(),
        18,
        "Scepter Uproar with 1 stack must emit 6 initial + 12 splinter = 18 projectiles (got {})",
        seen_ids.len()
    );
    assert!(
        max_pos_y > 100 && min_neg_y < -100,
        "Scepter Uproar splinters must deflect symmetrically into both +Y and -Y angles \
         (max_pos_y={max_pos_y}, min_neg_y={min_neg_y})"
    );
}

// ---------------------------------------------------------------------------
// Riki
// ---------------------------------------------------------------------------

/// Aghanim's Scepter Tricks of the Trade must only grant +1s duration
/// and +2 attacks when targeting an allied hero, NOT on ground-targeted casts.
#[test]
fn riki_scepter_tricks_of_the_trade_ground_cast_gets_ally_bonus() {
    let mut scene = Match::duel(HeroId::RIKI, HeroId::SVEN);
    scene.level_to(0, 6);
    scene.learn(0, AbilityId::TRICKS_OF_THE_TRADE);
    scene.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(150, 0));
    scene.wait(2);

    scene.clear_events();
    let Target::Unit(sven_id) = scene.target(0, 1) else {
        unreachable!("Sven must be visible to Riki");
    };
    scene.cast(0, AbilityId::TRICKS_OF_THE_TRADE, Target::Pos(ARENA));
    let mut phase_ticks = 0u32;
    let mut tricks_attacks = 0usize;
    let mut backstab_procs = 0usize;
    for _ in 0..110 {
        let start = scene.events[0].len();
        scene.wait(1);
        let in_phase = has_effect(scene.hero(0), EffectId::RIKI_TRICKS_OF_THE_TRADE_PHASE);
        if in_phase {
            phase_ticks += 1;
        }
        for event in &scene.events[0][start..] {
            if in_phase {
                match event {
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: None,
                        ..
                    } if *target == sven_id && *amount > 0 => tricks_attacks += 1,
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(Inflictor::Ability(AbilityId::RIKI_INNATE_BACKSTAB)),
                        ..
                    } if *target == sven_id && *amount > 0 => backstab_procs += 1,
                    _ => {}
                }
            }
        }
    }

    assert_eq!(
        (tricks_attacks, backstab_procs, phase_ticks),
        (4, 4, 60),
        "Ground-targeted Tricks of the Trade with Scepter must land exact 4 base attacks \
         (with 4 Backstab procs) over 2.0s (60 ticks), not the ally-cast +1s/+2 attacks bonus \
         (attacks={tricks_attacks}, backstab={backstab_procs}, phase_ticks={phase_ticks})"
    );
}

/// Riki's Level 15 Tricks of the Trade damage talent must scale off base
/// attack damage rather than green bonus attack damage (e.g. Divine Rapier).
#[test]
fn riki_l15_tricks_base_attack_damage_talent_scales_off_bonus_damage() {
    let measure_tricks_hit = |with_talent: bool| -> i32 {
        let mut scene = Match::duel(HeroId::RIKI, HeroId::SVEN);
        scene.level_to(0, 15);
        scene.level_to(1, 25);
        scene.learn_to(0, AbilityId::TRICKS_OF_THE_TRADE, 4);
        if with_talent {
            scene.issue(
                0,
                None,
                Order::LearnTalent {
                    talent: TalentSlot(3),
                },
            );
        }
        // Two Divine Rapiers add +700 green bonus damage without changing base attack damage.
        scene.give_item(0, ItemId::RAPIER);
        scene.give_item(0, ItemId::RAPIER);
        // Keep Sven 350u away (outside melee auto-attack range, inside Tricks 425u AoE) and rooted.
        scene.place(0, ARENA);
        scene.place(1, ARENA + Vec2::from_ints(350, 0));
        scene.cheat(
            1,
            Cheat::Control {
                target: Target::None,
                control: ControlKind::Root,
                ticks: 120,
            },
        );
        scene.wait(2);
        scene.clear_events();

        scene.cast(0, AbilityId::TRICKS_OF_THE_TRADE, Target::Pos(ARENA));
        let sven_id = scene.hero(1).id;
        for _ in 0..40 {
            scene.wait(1);
            if let Some(dmg) = scene.events[1].iter().find_map(|event| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    ..
                } if *target == sven_id && *amount > 0 => Some(*amount),
                _ => None,
            }) {
                return dmg;
            }
        }
        panic!("Tricks of the Trade must land a hit on Sven");
    };

    let without_talent = measure_tricks_hit(false);
    let with_talent = measure_tricks_hit(true);
    let delta = with_talent - without_talent;
    // Riki L15 base damage is ~80, so +15% base damage adds ~12 raw (~6-9 post-armor).
    // Scaling off +700 Rapier bonus damage instead adds ~117 raw (~60+ post-armor).
    assert!(
        (1..=15).contains(&delta),
        "L15 Tricks of the Trade talent (+15% base attack damage) must scale off base damage \
         only (1..=15 post-armor), not +700 Rapier bonus damage: without={without_talent}, \
         with={with_talent}, delta={delta}"
    );
}

// ---------------------------------------------------------------------------
// Sniper
// ---------------------------------------------------------------------------

/// Keen Scope must grant percentage attack damage per 100 units (not
/// flat damage) and must not apply to buildings.
#[test]
fn sniper_keen_scope_uses_flat_damage_and_applies_to_buildings() {
    let mut scene = Match::duel(HeroId::SNIPER, HeroId::SVEN);
    scene.level_to(0, 15);
    scene.learn_to(0, AbilityId::TAKE_AIM, 4);
    scene.give_item(0, ItemId::RAPIER);
    scene.give_item(0, ItemId::RAPIER);
    scene.level_to(1, 20);
    scene.give_item(1, item_by_key("item_heart").expect("Heart ID"));

    let measure_hero_hit = |scene: &mut Match, dist: i32| -> i32 {
        scene.place(0, ARENA);
        scene.place(1, ARENA + Vec2::from_ints(dist, 0));
        scene.issue(
            1,
            None,
            Order::Move {
                target: Target::None,
            },
        );
        scene.cheat(
            1,
            Cheat::RefreshHero {
                spells: false,
                health: true,
            },
        );
        scene.wait(3);
        scene.clear_events();
        let sven_target = scene.target(0, 1);
        scene.issue(
            0,
            None,
            Order::Attack {
                target: sven_target,
            },
        );
        let sven_id = scene.hero(1).id;
        for _ in 0..45 {
            scene.wait(1);
            if let Some(dmg) = scene.events[1].iter().find_map(|event| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    ..
                } if *target == sven_id && *amount > 0 => Some(*amount),
                _ => None,
            }) {
                scene.issue(
                    0,
                    None,
                    Order::Move {
                        target: Target::None,
                    },
                );
                return dmg;
            }
        }
        panic!("Sniper must hit Sven at distance {dist}");
    };

    let close_dmg = measure_hero_hit(&mut scene, 150);
    let far_dmg = measure_hero_hit(&mut scene, 950);
    let hero_delta = far_dmg - close_dmg;
    // At L15 with 2x Rapier (~800 attack damage), +800u yields +(1.5 + 0.05*15)*8 = +18% raw.
    // Flat Keen Scope adds only +18 raw (~12 post-armor).
    assert!(
        hero_delta >= 70,
        "Keen Scope must add percentage attack damage per 100u (expected >= +70 post-armor over \
         +800u with 2x Rapier), got close={close_dmg}, far={far_dmg}, delta={hero_delta}"
    );

    // Patch 7.41d: Keen Scope must not apply to buildings.
    let tower = scene
        .view(0)
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::Tower)
        .min_by_key(|u| (u.pos - ARENA).length_squared())
        .expect("Dire tower present");
    let (tower_id, tower_pos) = (tower.id, tower.pos);
    let measure_tower_hit = |scene: &mut Match, dist: i32| -> i32 {
        scene.place(0, tower_pos - Vec2::from_ints(dist, 0));
        scene.wait(3);
        scene.clear_events();
        scene.issue(
            0,
            None,
            Order::Attack {
                target: Target::Unit(tower_id),
            },
        );
        for _ in 0..45 {
            scene.wait(1);
            if let Some(dmg) = scene.events[0].iter().find_map(|event| match event {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: None,
                    ..
                } if *target == tower_id && *amount > 0 => Some(*amount),
                _ => None,
            }) {
                scene.issue(
                    0,
                    None,
                    Order::Move {
                        target: Target::None,
                    },
                );
                return dmg;
            }
        }
        panic!("Sniper must hit Dire tower at distance {dist}");
    };
    let tower_close = measure_tower_hit(&mut scene, 150);
    let tower_far = measure_tower_hit(&mut scene, 900);
    assert!(
        (tower_far - tower_close).abs() <= 8,
        "Keen Scope must not apply to buildings (tower_close={tower_close}, tower_far={tower_far})"
    );
}

/// Aghanim's Shard Concussive Grenade must not knock Sniper backward
/// when Sniper is rooted.
#[test]
fn sniper_shard_concussive_grenade_knocks_sniper_back_while_rooted() {
    let mut scene = Match::duel(HeroId::SNIPER, HeroId::SVEN);
    scene.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let atos = item_by_key("item_rod_of_atos").expect("Rod of Atos ID");
    scene.give_item(1, atos);

    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(500, 0));
    scene.wait(2);

    let sniper_target = scene.target(1, 0);
    scene.use_item(1, atos, sniper_target);
    for _ in 0..25 {
        scene.wait(1);
        if has_status(scene.hero(0), StatusFlags::ROOTED) {
            break;
        }
    }
    assert!(
        has_status(scene.hero(0), StatusFlags::ROOTED),
        "Sniper must be rooted by Rod of Atos"
    );

    let before = scene.hero(0).pos;
    scene.clear_events();
    scene.cast(
        0,
        AbilityId::CONCUSSIVE_GRENADE,
        Target::Pos(ARENA + Vec2::from_ints(300, 0)),
    );
    scene.wait(25);

    let sniper_id = scene.hero(0).id;
    assert!(
        scene.events[0].iter().any(|event| matches!(
            event,
            EventKind::AbilityCast { caster, ability: AbilityId::CONCUSSIVE_GRENADE, .. }
                if *caster == sniper_id
        )),
        "Rooted Sniper must be able to cast Concussive Grenade"
    );
    let moved = distance_int(scene.hero(0).pos, before);
    assert_eq!(
        moved, 0,
        "Concussive Grenade must not knock Sniper back while rooted (expected exact 0 displacement, got {moved}u)"
    );
}

// ---------------------------------------------------------------------------
// Visage
// ---------------------------------------------------------------------------

/// Soul Assumption must not accumulate damage charges from damage dealt
/// to hero illusions.
#[test]
fn visage_soul_assumption_counts_damage_to_illusions() {
    let mut scene = Match::duel(HeroId::VISAGE, HeroId::SVEN);
    scene.level_to(0, 7);
    scene.level_to(1, 10);
    scene.learn_to(0, AbilityId::SOUL_ASSUMPTION, 4);
    let shivas = item_by_key("item_shivas_guard").expect("Shiva's Guard ID");
    scene.give_item(0, shivas);
    scene.give_item(1, ItemId::MANTA);

    scene.place(0, ARENA);
    // Keep real Sven beyond Visage's 600u attack range during setup so Visage never auto-attacks
    // real Sven and generates a spurious hero-damage Soul Assumption charge.
    scene.place(1, ARENA + Vec2::from_ints(750, 0));
    scene.issue(
        0,
        None,
        Order::Move {
            target: Target::None,
        },
    );
    scene.issue(
        1,
        None,
        Order::Move {
            target: Target::None,
        },
    );
    scene.wait(2);

    scene.use_item(1, ItemId::MANTA, Target::None);
    scene.wait(8);
    // Teleport real Sven far beyond Soul Assumption's 1800-unit gather radius (and out of sight).
    scene.place(1, ARENA + Vec2::from_ints(3500, 0));
    scene.wait(2);

    // Move Visage right next to the illusions and stun all illusions so they cannot hit Visage.
    scene.place(0, ARENA + Vec2::from_ints(750, 0));
    scene.wait(1);
    let illusions: Vec<_> = scene
        .view(0)
        .units
        .iter()
        .filter(|unit| unit.team == Team::Dire && unit.hero == Some(HeroId::SVEN))
        .map(|unit| unit.id)
        .collect();
    let illusion = *illusions
        .first()
        .expect("Dire Sven illusion must be visible to Visage");
    for &ill in &illusions {
        scene.cheat(
            0,
            Cheat::Stun {
                target: Target::Unit(ill),
                ticks: 180,
            },
        );
    }
    scene.wait(1);

    // Shiva's Guard deals non-lethal AoE magical damage to the Manta illusions (without instant
    // illusion removal like Dagon).
    scene.clear_events();
    scene.use_item(0, shivas, Target::None);
    scene.wait(35);

    let damaged_illusion = scene.events[0].iter().any(|event| {
        matches!(
            event,
            EventKind::Damaged { target, amount, .. } if *target == illusion && *amount >= 200
        )
    });
    assert!(
        damaged_illusion,
        "Shiva's Guard must deal non-lethal damage to the Sven illusion"
    );

    // Bring real Sven inside Soul Assumption's 1000u cast range (but beyond Visage's 600u attack
    // range): with 0 charges it deals only 20 base magical damage (~15 post-MR).
    scene.place(1, ARENA + Vec2::from_ints(1500, 0));
    scene.wait(2);
    scene.clear_events();
    let sven_target = scene.target(0, 1);
    scene.cast(0, AbilityId::SOUL_ASSUMPTION, sven_target);
    scene.wait(45);

    let sven_id = scene.hero(1).id;
    let soul_dmg = scene.events[1]
        .iter()
        .find_map(|event| match event {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::SOUL_ASSUMPTION)),
                ..
            } if *target == sven_id && *amount > 0 => Some(*amount),
            _ => None,
        })
        .expect("Soul Assumption projectile must hit Sven");
    assert!(
        soul_dmg <= 20,
        "Soul Assumption must gain 0 charges from damage dealt to illusions \
         (expected ~15 post-MR base damage from 20 raw, got {soul_dmg})"
    );
}

/// Silent as the Grave's post-attack/cast bonus attack damage must apply
/// to Visage's Familiars when Visage breaks Silent as the Grave, not only Visage.
#[test]
fn visage_silent_as_the_grave_fails_to_buff_familiar_damage() {
    let mut scene = Match::duel(HeroId::VISAGE, HeroId::SVEN);
    scene.level_to(0, 6);
    scene.learn(0, AbilityId::GRAVE_CHILL);
    scene.learn(0, AbilityId::SUMMON_FAMILIARS);
    scene.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    // Keep Sven 550u away (outside Familiar 400u acquisition range, inside Grave Chill 625u range)
    // so only Visage breaks Silent as the Grave.
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(550, 0));
    scene.cheat(
        1,
        Cheat::Control {
            target: Target::None,
            control: ControlKind::Root,
            ticks: 180,
        },
    );
    scene.wait(2);

    scene.cast(0, AbilityId::SUMMON_FAMILIARS, Target::None);
    scene.wait(15);
    let visage_id = scene.hero(0).id;
    let fam_id = scene
        .view(0)
        .units
        .iter()
        .find(|unit| {
            unit.owner == Some(SlotId(0)) && unit.id != visage_id && unit.kind != UnitKind::Courier
        })
        .expect("Visage must have summoned Familiars")
        .id;
    let fam_dmg_before = scene
        .view(0)
        .unit(fam_id)
        .expect("Familiar view")
        .attack_damage;

    scene.cast(0, AbilityId::SILENT_AS_THE_GRAVE, Target::None);
    scene.wait(3);
    // Visage casts Grave Chill on Sven to break Silent as the Grave and trigger the 2s damage buff.
    let sven_target = scene.target(0, 1);
    scene.cast(0, AbilityId::GRAVE_CHILL, sven_target);
    for _ in 0..25 {
        scene.wait(1);
        if has_effect(scene.hero(0), EffectId::SILENT_AS_THE_GRAVE_BONUS) {
            break;
        }
    }
    assert!(
        has_effect(scene.hero(0), EffectId::SILENT_AS_THE_GRAVE_BONUS),
        "Visage must gain Silent as the Grave bonus upon casting Grave Chill"
    );

    let fam_after = scene.view(0).unit(fam_id).expect("Familiar alive");
    assert!(
        fam_after.attack_damage > fam_dmg_before
            && has_effect(fam_after, EffectId::SILENT_AS_THE_GRAVE_BONUS),
        "Silent as the Grave must also buff Visage's Familiars' attack damage when Visage breaks it \
         (before={fam_dmg_before}, after={}, has_buff={})",
        fam_after.attack_damage,
        has_effect(fam_after, EffectId::SILENT_AS_THE_GRAVE_BONUS)
    );
}

/// Breaking Visage must not strip his Familiars' natural flying movement,
/// flying vision, or existing Gravekeeper's Cloak aura damage reduction (which are
/// wrongly bundled into one breakable aura modifier sourced from Visage).
#[test]
fn visage_break_strips_familiar_natural_flight_and_cloak_reduction() {
    let mut scene = Match::duel(HeroId::VISAGE, HeroId::SHADOW_DEMON);
    scene.level_to(0, 6);
    scene.level_to(1, 6);
    scene.learn_to(0, AbilityId::GRAVEKEEPERS_CLOAK, 4);
    scene.learn(0, AbilityId::SUMMON_FAMILIARS);
    scene.learn(1, AbilityId::DEMONIC_PURGE);
    scene.cheat(1, Cheat::ToggleUpgrade { scepter: true });

    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(450, 0));
    scene.wait(2);

    scene.cast(0, AbilityId::SUMMON_FAMILIARS, Target::None);
    scene.wait(15);
    let visage_id = scene.hero(0).id;
    let fam = scene
        .view(0)
        .units
        .iter()
        .find(|unit| {
            unit.owner == Some(SlotId(0)) && unit.id != visage_id && unit.kind != UnitKind::Courier
        })
        .expect("Familiar must be spawned");
    let fam_id = fam.id;
    assert!(
        has_status(fam, StatusFlags::FLYING_MOVEMENT)
            && has_status(fam, StatusFlags::FLYING_VISION),
        "Familiar must naturally have flying movement and flying vision"
    );

    // Shadow Demon casts Scepter Demonic Purge on Visage to Break Visage.
    let visage_from_sd = scene.target(1, 0);
    scene.cast(1, AbilityId::DEMONIC_PURGE, visage_from_sd);
    for _ in 0..30 {
        scene.wait(1);
        if has_status(scene.hero(0), StatusFlags::BROKEN) {
            break;
        }
    }
    assert!(
        has_status(scene.hero(0), StatusFlags::BROKEN),
        "Scepter Demonic Purge must apply Break to Visage"
    );
    let fam_while_visage_broken = scene.view(0).unit(fam_id).expect("Familiar alive");
    assert!(
        has_status(fam_while_visage_broken, StatusFlags::FLYING_MOVEMENT)
            && has_status(fam_while_visage_broken, StatusFlags::FLYING_VISION)
            && has_effect(fam_while_visage_broken, EffectId::GRAVEKEEPERS_CLOAK_AURA),
        "Breaking Visage must not strip his Familiars' natural flying movement, flying vision, or existing Cloak aura \
         (flying_move={}, flying_vision={}, cloak_aura={})",
        has_status(fam_while_visage_broken, StatusFlags::FLYING_MOVEMENT),
        has_status(fam_while_visage_broken, StatusFlags::FLYING_VISION),
        has_effect(fam_while_visage_broken, EffectId::GRAVEKEEPERS_CLOAK_AURA)
    );
}

// ---------------------------------------------------------------------------
// Io / Wisp
// ---------------------------------------------------------------------------

/// Io's Tether latch must not pull Io out of Root (e.g. Rod of Atos).
#[test]
fn wisp_tether_latch_pulls_out_of_root_and_leash() {
    let mut scene = Match::new(&[
        (Team::Radiant, HeroId::WISP),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::AXE),
    ]);
    scene.learn(0, AbilityId::WISP_TETHER);
    let atos = item_by_key("item_rod_of_atos").expect("Rod of Atos ID");
    scene.give_item(2, atos);

    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(950, 0));
    scene.place(2, ARENA + Vec2::from_ints(250, 0));
    scene.wait(2);

    let io_from_axe = scene.target(2, 0);
    scene.use_item(2, atos, io_from_axe);
    for _ in 0..25 {
        scene.wait(1);
        if has_status(scene.hero(0), StatusFlags::ROOTED) {
            break;
        }
    }
    assert!(
        has_status(scene.hero(0), StatusFlags::ROOTED),
        "Io must be rooted by Rod of Atos"
    );

    let before = scene.hero(0).pos;
    let sven_target = scene.target(0, 1);
    let _ = scene.try_issue(
        0,
        None,
        Order::Cast {
            slot: scene.slot(0, AbilityId::WISP_TETHER),
            target: sven_target,
        },
    );
    scene.wait(25);

    let moved = distance_int(scene.hero(0).pos, before);
    assert_eq!(
        moved, 0,
        "Rooted Io must not be pulled toward an ally by Tether latch (expected exact 0 displacement, got {moved}u)"
    );
}

/// Wisp Spirits must detonate on creep-heroes (Lone Druid Spirit Bear)
/// for hero explosion damage + slow, and must NOT detonate on hero illusions.
#[test]
fn wisp_spirits_detonate_on_illusions_and_ignore_creep_heroes() {
    let mut scene = Match::duel(HeroId::WISP, HeroId::LONE_DRUID);
    scene.level_to(0, 7);
    scene.learn_to(0, AbilityId::WISP_SPIRITS, 4);
    // Dota 7.42a: Spirits' 25% hero-explosion slow (`scepter_slow_pct`) requires Aghanim's Scepter.
    scene.cheat(0, Cheat::ToggleUpgrade { scepter: true });

    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(500, 0));
    scene.wait(2);

    scene.cast(1, AbilityId::SPIRIT_BEAR, Target::None);
    scene.wait(25);
    let druid_id = scene.hero(1).id;
    let bear_id = scene
        .view(1)
        .units
        .iter()
        .find(|unit| {
            unit.owner == Some(SlotId(1)) && unit.id != druid_id && unit.kind != UnitKind::Courier
        })
        .expect("Lone Druid must summon Spirit Bear")
        .id;

    // Move Lone Druid far away and place Spirit Bear right on Io's default Spirits ring (425u).
    scene.place(1, ARENA + Vec2::from_ints(3000, 0));
    scene.issue(
        1,
        Some(bear_id),
        Order::Move {
            target: Target::Pos(ARENA + Vec2::from_ints(425, 0)),
        },
    );
    scene.wait(25);
    scene.issue(
        1,
        Some(bear_id),
        Order::Move {
            target: Target::None,
        },
    );

    scene.clear_events();
    let mut max_single_hit = 0i32;
    let mut bear_slowed = false;
    for _ in 0..150 {
        scene.wait(1);
        if scene
            .view(1)
            .unit(bear_id)
            .is_some_and(|u| has_effect(u, EffectId::WISP_SPIRITS_SLOW))
        {
            bear_slowed = true;
        }
        for event in &scene.events[1] {
            if let EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::WISP_SPIRITS)),
                ..
            } = event
                && *target == bear_id
                && *amount > max_single_hit
            {
                max_single_hit = *amount;
            }
        }
    }

    assert!(
        max_single_hit > 0,
        "Spirits must collide with Spirit Bear during orbit"
    );
    // Level 4 Spirits hero explosion is 90 raw (~67-72 post-MR) + Scepter WISP_SPIRITS_SLOW;
    // creep touch is only 30 raw (~24 post-MR) with no slow.
    assert!(
        bear_slowed && max_single_hit >= 60,
        "Spirits must treat creep-hero Spirit Bear as a hero (detonate for hero damage and slow), \
         got max_single_hit={max_single_hit}, bear_slowed={bear_slowed}"
    );

    // Hero illusions must NOT detonate Spirits (receive only creep-touch damage and no hero slow).
    scene.place(1, ARENA + Vec2::from_ints(425, 0));
    scene.give_item(1, ItemId::MANTA);
    scene.wait(2);
    scene.use_item(1, ItemId::MANTA, Target::None);
    scene.wait(8);
    scene.place(1, ARENA + Vec2::from_ints(3000, 0));
    scene.issue(
        1,
        Some(bear_id),
        Order::Move {
            target: Target::Pos(ARENA + Vec2::from_ints(3000, 0)),
        },
    );
    scene.wait(25);
    let illu_id = scene
        .view(1)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.is_illusion)
        .expect("Dire Lone Druid Manta illusion present")
        .id;
    scene.issue(
        1,
        Some(illu_id),
        Order::Move {
            target: Target::Pos(ARENA + Vec2::from_ints(425, 0)),
        },
    );
    scene.wait(15);
    scene.cheat(
        0,
        Cheat::Stun {
            target: Target::Unit(illu_id),
            ticks: 180,
        },
    );
    scene.clear_events();
    let mut illu_slowed = false;
    let mut illu_hit_count = 0usize;
    for _ in 0..120 {
        scene.wait(1);
        if scene
            .view(1)
            .unit(illu_id)
            .is_some_and(|u| has_effect(u, EffectId::WISP_SPIRITS_SLOW))
        {
            illu_slowed = true;
        }
        illu_hit_count += scene.events[1]
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    EventKind::Damaged {
                        target,
                        amount,
                        inflictor: Some(Inflictor::Ability(AbilityId::WISP_SPIRITS)),
                        ..
                    } if *target == illu_id && *amount > 0
                )
            })
            .count();
        scene.clear_events();
    }
    assert!(
        illu_hit_count > 0 && !illu_slowed,
        "Spirits must pass through hero illusions as creeps (hit_count={illu_hit_count}, illu_slowed={illu_slowed})"
    );
}

// ---------------------------------------------------------------------------
// Items
// ---------------------------------------------------------------------------

/// Book of the Dead (`item_demonicon`) Demonic Warriors must have Mana
/// Break and Last Will, and Demonic Archers must have their active Purge ability.
#[test]
fn item_demonicon_summons_lack_mana_break_last_will_and_purge() {
    let mut scene = Match::duel(HeroId::SVEN, HeroId::LION);
    scene.level_to(0, 6);
    scene.level_to(1, 10);
    let demonicon = item_by_key("item_demonicon").expect("Book of the Dead ID");
    scene.give_item(0, demonicon);
    scene.give_item(1, ItemId::DAGON_5);

    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(300, 0));
    scene.wait(2);

    scene.use_item(0, demonicon, Target::None);
    scene.wait(3);

    let summons: Vec<UnitView> = scene
        .view(0)
        .units
        .iter()
        .filter(|unit| unit.kind == UnitKind::Summon && unit.team == Team::Radiant)
        .cloned()
        .collect();
    assert_eq!(
        summons.len(),
        4,
        "Book of the Dead must summon 2 Demonic Warriors and 2 Demonic Archers"
    );

    // Demonic Archers are ranged (attack_range > 300) and must carry Purge.
    let archer = summons
        .iter()
        .find(|u| u.attack_range.to_int() > 300)
        .expect("Demonic Archer present");
    let warrior = summons
        .iter()
        .find(|u| u.attack_range.to_int() <= 200)
        .expect("Demonic Warrior present");
    let archer_purge_slot = archer
        .abilities
        .iter()
        .position(|ab| ab.id == bota_core::NECRONOMICON_ARCHER_PURGE)
        .map(|idx| AbilitySlot(idx as u8));
    let archer_has_purge = archer_purge_slot.is_some();
    assert_eq!(
        warrior.true_sight_radius.map(Fixed::to_int),
        Some(1000),
        "Demonic Warrior must have 1000 True Sight radius"
    );

    // Order the Demonic Warrior to attack Dire Lion and verify Mana Break burns mana.
    let mana_before = scene.hero(1).mana;
    assert!(mana_before >= 200, "Lion must have mana to burn");
    scene.clear_events();
    let lion_target = scene.target(0, 1);
    scene.issue(
        0,
        Some(warrior.id),
        Order::Attack {
            target: lion_target,
        },
    );
    let mut warrior_hit = false;
    for _ in 0..60 {
        scene.wait(1);
        if scene.events[1].iter().any(|event| {
            matches!(
                event,
                EventKind::Damaged { target, amount, .. } if *target == scene.hero(1).id && *amount > 0
            )
        }) {
            warrior_hit = true;
            break;
        }
    }
    assert!(warrior_hit, "Demonic Warrior must hit Dire Lion");
    let mana_burned = mana_before - scene.hero(1).mana;

    // Kill the Demonic Warrior with Dire Lion and verify Last Will damages the killer.
    let warrior_from_lion = scene
        .view(1)
        .units
        .iter()
        .find(|u| {
            u.kind == UnitKind::Summon && u.team == Team::Radiant && u.attack_range.to_int() <= 200
        })
        .expect("Warrior visible to Lion")
        .id;
    // Bring the Demonic Warrior low enough for Lion's Dagon 5 to finish it cleanly.
    while scene.view(0).unit(warrior.id).is_some_and(|u| u.hp > 400) {
        scene.cheat(
            0,
            Cheat::Damage {
                target: Target::Unit(warrior.id),
                amount: 350,
                kind: DamageKind::Pure,
            },
        );
    }
    scene.clear_events();
    scene.wait(1);
    let lion_id = scene.hero(1).id;
    scene.use_item(1, ItemId::DAGON_5, Target::Unit(warrior_from_lion));
    scene.wait(5);
    assert!(
        scene.view(0).unit(warrior.id).is_none(),
        "Dire Lion must have killed the Demonic Warrior"
    );
    let last_will_dmg: i32 = scene.events[1]
        .iter()
        .filter_map(|event| match event {
            EventKind::Damaged {
                target,
                amount,
                kind: DamageKind::Magical,
                ..
            } if *target == lion_id && *amount > 0 => Some(*amount),
            _ => None,
        })
        .sum();

    assert!(
        archer_has_purge && mana_burned >= 40 && last_will_dmg >= 400,
        "Book of the Dead summons must implement Archer Purge, Warrior Mana Break (50 mana), \
         and Warrior Last Will (800 magical dmg): archer_has_purge={archer_has_purge}, \
         mana_burned={mana_burned}, last_will_dmg={last_will_dmg}"
    );

    if let Some(purge_slot) = archer_purge_slot {
        let lion_ms_before = scene.hero(1).move_speed;
        let lion_target = scene.target(0, 1);
        scene.issue(
            0,
            Some(archer.id),
            Order::Cast {
                slot: purge_slot,
                target: lion_target,
            },
        );
        scene.wait(15);
        assert!(
            scene.hero(1).move_speed < lion_ms_before,
            "Demonic Archer Purge must slow Lion ({:?} -> {:?})",
            lion_ms_before,
            scene.hero(1).move_speed
        );
    }
}

/// Nullifier's 60% allied forced movement reduction must also apply to
/// allied hero abilities (such as Snapfire Firesnap Cookie), not only Force Staff.
#[test]
fn item_nullifier_allied_forced_movement_reduction_misses_hero_abilities() {
    let measure_cookie_hop = |nullified: bool| -> i32 {
        let mut scene = Match::new(&[
            (Team::Radiant, HeroId::SNAPFIRE),
            (Team::Radiant, HeroId::SVEN),
            (Team::Dire, HeroId::AXE),
        ]);
        scene.learn(0, AbilityId::FIRESNAP_COOKIE);
        let nullifier = item_by_key("item_nullifier").expect("Nullifier ID");
        scene.give_item(2, nullifier);

        scene.place(0, ARENA + Vec2::from_ints(-180, 0));
        scene.place(1, ARENA);
        scene.place(2, ARENA + Vec2::from_ints(450, 0));
        scene.wait(2);

        // Face Sven east before cookie cast.
        scene.issue(
            1,
            None,
            Order::Move {
                target: Target::Pos(ARENA + Vec2::from_ints(30, 0)),
            },
        );
        scene.wait(5);
        scene.issue(
            1,
            None,
            Order::Move {
                target: Target::None,
            },
        );

        if nullified {
            let sven_from_axe = scene.target(2, 1);
            scene.use_item(2, nullifier, sven_from_axe);
            for _ in 0..35 {
                scene.wait(1);
                if has_effect(scene.hero(1), EffectId::NULLIFIER_MUTE) {
                    break;
                }
            }
            assert!(
                has_effect(scene.hero(1), EffectId::NULLIFIER_MUTE),
                "Sven must carry Nullifier debuff"
            );
        }

        let start = scene.hero(1).pos;
        let sven_from_snap = scene.target(0, 1);
        scene.cast(0, AbilityId::FIRESNAP_COOKIE, sven_from_snap);
        scene.wait(45);
        distance_int(scene.hero(1).pos, start)
    };

    let normal_hop = measure_cookie_hop(false);
    let nullified_hop = measure_cookie_hop(true);
    assert!(
        normal_hop >= 350,
        "Baseline Firesnap Cookie hop must travel ~425u, got {normal_hop}"
    );
    // 60% reduction leaves exact 40% of normal hop distance (425 * 40% = 170u).
    let expected_nullified = normal_hop * 40 / 100;
    assert!(
        (nullified_hop - expected_nullified).abs() <= 2,
        "Nullifier must reduce allied Firesnap Cookie hop distance by exact 60% (40% remaining = {expected_nullified}u): \
         normal={normal_hop}u, nullified={nullified_hop}u"
    );
}

// ---------------------------------------------------------------------------
// Infrastructure & Fog-of-War Parity
// ---------------------------------------------------------------------------

/// Fogged Wisdom Shrines must not expose `objective_ready` through fog
/// of war (leaking the exact tick a hidden enemy hero collects the shrine) on
/// either live `WorldView` or replay `TeamProjector`.
#[test]
fn infra_fogged_wisdom_shrine_leaks_objective_ready_through_fog() {
    let mut scene = Match::recorded(&[(Team::Radiant, HeroId::SVEN), (Team::Dire, HeroId::AXE)]);
    // Advance to 6:59 and step across 7:00 so Wisdom Shrines activate on schedule.
    scene.cheat(0, Cheat::SetGameTime { seconds: 419 });
    scene.wait(2 * SECOND);

    // Find Radiant's Wisdom Shrine (westernmost shrine).
    let radiant_shrine_pos = scene
        .view(0)
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Shrine)
        .min_by_key(|u| u.pos.x)
        .expect("Wisdom Shrine must exist on Dota map")
        .pos;

    let dire_shrine_before = scene
        .view(1)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Shrine && u.pos == radiant_shrine_pos)
        .expect("Shrine entity present in Dire view")
        .objective_ready;

    // Teleport Radiant Sven onto Radiant's Wisdom Shrine and collect it in fog.
    scene.place(0, radiant_shrine_pos);
    scene.clear_events();
    scene.wait(4 * SECOND);

    assert!(
        scene.events[0]
            .iter()
            .any(|event| matches!(event, EventKind::ShrineActivated { .. })),
        "Radiant Sven must collect Radiant's Wisdom Shrine"
    );
    assert!(
        !scene.sees_hero(1, 0),
        "Dire must not have vision of Radiant Sven collecting the shrine"
    );

    assert!(
        !scene.events[1]
            .iter()
            .any(|event| matches!(event, EventKind::ShrineActivated { .. })),
        "Dire in fog must not receive live EventKind::ShrineActivated"
    );

    let dire_shrine_after = scene
        .view(1)
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Shrine && u.pos == radiant_shrine_pos)
        .expect("Shrine entity present in Dire view")
        .objective_ready;

    // Also project recorded frames through TeamProjector(Team::Dire).
    let mut projector = TeamProjector::new(Team::Dire);
    let mut replay_readiness_states = Vec::new();
    let mut replay_shrine_events = 0usize;
    for record in scene.game.take_records() {
        match projector.project_record(&record) {
            Some(ServerMsg::Snapshot { view }) => {
                if let Some(shrine) = view
                    .units
                    .iter()
                    .find(|u| u.kind == UnitKind::Shrine && u.pos == radiant_shrine_pos)
                {
                    replay_readiness_states.push(shrine.objective_ready);
                }
            }
            Some(ServerMsg::Events { events, .. }) => {
                replay_shrine_events += events
                    .iter()
                    .filter(|event| matches!(event, EventKind::ShrineActivated { .. }))
                    .count();
            }
            _ => {}
        }
    }
    let replay_leaked = replay_readiness_states.iter().any(|state| state.is_some());

    assert!(
        dire_shrine_before.is_none()
            && dire_shrine_after.is_none()
            && !replay_leaked
            && replay_shrine_events == 0,
        "Fogged Wisdom Shrine must redact objective_ready (None, like fogged Watchers) and \
         withhold ShrineActivated through fog: live_before={dire_shrine_before:?}, \
         live_after={dire_shrine_after:?}, replay_leaked={replay_leaked}, \
         replay_shrine_events={replay_shrine_events}"
    );
}

/// Replay `TeamProjector` must redact enemy Aghanim's Scepter raised
/// `max_level` (e.g. Invoker Quas 8 -> 9) identically to live enemy projection.
#[test]
fn infra_replay_team_projector_leaks_scepter_max_level_and_diverges_from_live_view() {
    let mut scene =
        Match::recorded(&[(Team::Radiant, HeroId::INVOKER), (Team::Dire, HeroId::SVEN)]);
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(400, 0));
    scene.learn(0, AbilityId::QUAS);
    scene.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    scene.issue(
        0,
        None,
        Order::ChooseUpgrade {
            upgrade: UpgradeKind::Scepter,
            option: 1,
        },
    );
    scene.wait(5);

    let own_quas_max = scene
        .hero(0)
        .abilities
        .iter()
        .find(|ab| ab.id == AbilityId::QUAS)
        .expect("Invoker has Quas")
        .max_level;
    assert_eq!(
        own_quas_max, 9,
        "Invoker with Quas Scepter choice must see Quas max_level == 9 in own view"
    );

    let invoker_for_dire = scene.handle(1, 0);
    let live_dire_quas_max = scene
        .view(1)
        .unit(invoker_for_dire)
        .expect("Dire sees Invoker")
        .abilities
        .iter()
        .find(|ab| ab.id == AbilityId::QUAS)
        .expect("Invoker Quas visible")
        .max_level;
    assert_eq!(
        live_dire_quas_max, 8,
        "Live enemy projection must redact Invoker's Scepter-raised Quas max_level back to 8"
    );

    let mut projector = TeamProjector::new(Team::Dire);
    let mut last_replay_view = None;
    for record in scene.game.take_records() {
        if let Some(ServerMsg::Snapshot { view }) = projector.project_record(&record) {
            last_replay_view = Some(view);
        }
    }
    let replay_view = last_replay_view.expect("TeamProjector must yield Dire snapshots");
    let replay_dire_quas_max = replay_view
        .units
        .iter()
        .find(|u| u.hero == Some(HeroId::INVOKER))
        .expect("Invoker visible in Dire replay view")
        .abilities
        .iter()
        .find(|ab| ab.id == AbilityId::QUAS)
        .expect("Invoker Quas in Dire replay view")
        .max_level;

    assert_eq!(
        replay_dire_quas_max, live_dire_quas_max,
        "Replay TeamProjector must match live enemy view and redact Invoker's Scepter max_level \
         (live={live_dire_quas_max}, replay={replay_dire_quas_max})"
    );
}
