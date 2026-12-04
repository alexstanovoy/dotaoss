//! Gameplay witnesses for Dota 2 7.42a, build 6997.

mod common;

use bota_core::{DOTA_ID, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, Fixed, HeroId,
    ItemId, ItemSlot, NeutralCraftingView, Order, OutgoingOrder, RejectReason, ServerMsg, SlotId,
    TalentSlot, Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

struct Match {
    game: LocalMatch,
    views: Vec<Option<WorldView>>,
    events: Vec<Vec<EventKind>>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        config.neutral_items = true;
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let (game, opening) =
            LocalMatch::new(&config, &vec![OrderDelay::NONE; picks.len()]).expect("start match");
        let mut scene = Self {
            game,
            views: vec![None; picks.len()],
            events: vec![Vec::new(); picks.len()],
        };
        assert!(scene.record(opening).is_empty(), "start rejected an order");
        scene.cheat(0, Cheat::CreepSpawning { on: false });
        scene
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

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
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
        let unit = self.game.hero_of(target_seat).expect("target hero");
        Target::Unit(self.game.handle_of(seat, unit).expect("visible hero"))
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
        assert_eq!(
            self.hero(seat).abilities[usize::from(slot.0)].level,
            Some(1)
        );
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.slot(seat, ability);
        self.issue(seat, None, Order::Cast { slot, target });
    }

    fn item_slot(&self, seat: usize, item: ItemId) -> ItemSlot {
        let index = self
            .hero(seat)
            .items
            .iter()
            .position(|entry| entry.is_some_and(|item_view| item_view.id == item))
            .expect("item in hero inventory");
        ItemSlot(index as u8)
    }

    fn meepo_clone(&self) -> &UnitView {
        let main = self.hero(0);
        self.view(0)
            .units
            .iter()
            .find(|unit| {
                unit.kind == UnitKind::Hero && unit.owner == main.owner && unit.id != main.id
            })
            .expect("Divided We Stand clone")
    }

    fn neutral_offer(&self) -> &NeutralCraftingView {
        self.events[0]
            .iter()
            .rev()
            .find_map(|event| match event {
                EventKind::NeutralCrafting(offer) if offer.slot == SlotId(0) => {
                    Some(offer.as_ref())
                }
                _ => None,
            })
            .expect("seat's neutral crafting offer")
    }
}

fn has_effect(unit: &UnitView, effect: EffectId) -> bool {
    unit.effects.iter().any(|entry| entry.id == effect)
}

fn walk_across_fissure(shard: bool) -> Vec2 {
    let mut scene = Match::duel(HeroId::EARTHSHAKER, HeroId::SVEN);
    scene.place(0, ARENA);
    scene.learn(0, AbilityId::FISSURE);
    if shard {
        scene.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    }
    let origin = scene.hero(0).pos;
    scene.cast(
        0,
        AbilityId::FISSURE,
        Target::Pos(origin + Vec2::from_ints(900, 0)),
    );
    scene.wait(30);
    let caster = scene.hero(0).id;
    assert!(scene.events[0].contains(&EventKind::AbilityCast {
        caster,
        ability: AbilityId::FISSURE,
    }));
    scene.place(0, origin + Vec2::from_ints(650, 160));
    scene.issue(
        0,
        None,
        Order::Move {
            target: Target::Pos(origin + Vec2::from_ints(650, -160)),
        },
    );
    scene.wait(42);
    scene.hero(0).pos - origin
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn earthshaker_with_shard_is_blocked_by_his_own_fissure() {
    let ordinary = walk_across_fissure(false);
    assert!(
        ordinary.y > Fixed::ZERO,
        "control Fissure must stop a direct crossing, got {ordinary:?}"
    );
    let upgraded = walk_across_fissure(true);
    assert!(
        upgraded.y > Fixed::ZERO,
        "Shard Fissure must still stop a direct crossing to the south side, got x={} y={} relative to the cast origin",
        upgraded.x.to_int(),
        upgraded.y.to_int(),
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn geomagnetic_grip_leaves_an_earthbound_ally_in_place() {
    let mut scene = Match::new(&[
        (Team::Radiant, HeroId::EARTH_SPIRIT),
        (Team::Radiant, HeroId::SVEN),
        (Team::Dire, HeroId::MEEPO),
    ]);
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(350, 0));
    scene.place(2, ARENA + Vec2::from_ints(440, 185));
    scene.learn(0, AbilityId::GEOMAGNETIC_GRIP);
    scene.learn(2, AbilityId::EARTHBIND);
    scene.cast(2, AbilityId::EARTHBIND, Target::Pos(scene.hero(1).pos));
    scene.wait(24);
    assert!(has_effect(scene.hero(1), EffectId::EARTHBIND));
    let rooted_at = scene.hero(1).pos;
    let slot = scene.slot(0, AbilityId::GEOMAGNETIC_GRIP);
    scene.try_issue(
        0,
        None,
        Order::Cast {
            slot,
            target: scene.target(0, 1),
        },
    );
    scene.wait(15);
    assert!(
        has_effect(scene.hero(1), EffectId::EARTHBIND),
        "the root should still be active"
    );
    assert_eq!(
        scene.hero(1).pos,
        rooted_at,
        "Geomagnetic Grip must not move an ally while Earthbind roots them"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn recasting_time_dilation_leaves_the_first_debuff_active() {
    let mut scene = Match::duel(HeroId::FACELESS_VOID, HeroId::SVEN);
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(250, 0));
    scene.learn(0, AbilityId::TIME_DILATION);
    scene.cast(0, AbilityId::TIME_DILATION, Target::None);
    scene.wait(8);
    assert!(has_effect(scene.hero(1), EffectId::TIME_DILATION_SLOW));
    scene.cheat(
        0,
        Cheat::RefreshHero {
            spells: true,
            health: false,
        },
    );
    scene.cast(0, AbilityId::TIME_DILATION, Target::None);
    scene.wait(8);
    let caster = scene.hero(0).id;
    let casts = scene.events[0]
        .iter()
        .filter(|&event| {
            *event
                == EventKind::AbilityCast {
                    caster,
                    ability: AbilityId::TIME_DILATION,
                }
        })
        .count();
    assert_eq!(casts, 2, "both Time Dilation orders completed");
    let distinct = scene
        .hero(1)
        .effects
        .iter()
        .filter(|effect| effect.id == EffectId::TIME_DILATION_SLOW)
        .count();
    assert_eq!(
        distinct, 2,
        "an overlapping Time Dilation recast should leave two debuff instances on the victim"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn scepter_morph_keeps_excluded_spells_on_the_ordered_target() {
    let cases = [
        (
            HeroId::SPIRIT_BREAKER,
            AbilityId::CHARGE_OF_DARKNESS,
            Some(EffectId::CHARGE_OF_DARKNESS_TARGET),
        ),
        (
            HeroId::ENCHANTRESS,
            AbilityId::ENCHANT,
            Some(EffectId::ENCHANT_SLOW),
        ),
        (HeroId::PHANTOM_ASSASSIN, AbilityId::PHANTOM_STRIKE, None),
    ];
    let results = cases.map(|(donor, spell, effect)| {
        let mut scene = Match::new(&[
            (Team::Radiant, HeroId::MORPHLING),
            (Team::Dire, donor),
            (Team::Dire, HeroId::SVEN),
        ]);
        scene.cheat(0, Cheat::AllVision { on: true });
        let distance = if spell == AbilityId::CHARGE_OF_DARKNESS {
            525
        } else {
            250
        };
        scene.place(0, ARENA);
        scene.place(1, ARENA + Vec2::from_ints(distance, 0));
        scene.place(2, ARENA + Vec2::from_ints(distance, 280));
        for seat in 0..3 {
            scene.issue(
                seat,
                None,
                Order::Move {
                    target: Target::None,
                },
            );
        }
        scene.cheat(0, Cheat::Levels { count: 5 });
        scene.learn(0, AbilityId::MORPH);
        scene.learn(1, spell);
        scene.cheat(0, Cheat::ToggleUpgrade { scepter: true });
        let Target::Unit(selected) = scene.target(0, 1) else {
            unreachable!()
        };
        let Target::Unit(bystander) = scene.target(0, 2) else {
            unreachable!()
        };
        scene.cast(0, AbilityId::MORPH, Target::Unit(selected));
        scene.wait(30);
        assert!(has_effect(scene.hero(0), EffectId::MORPH));
        let start = scene.hero(0).pos;
        scene.cast(0, spell, Target::Unit(selected));
        let mut primary = false;
        let mut secondary = false;
        let mut first_landing = None;
        let observe_ticks = match spell {
            AbilityId::PHANTOM_STRIKE => 25,
            AbilityId::ENCHANT => 60,
            _ => 30,
        };
        for _ in 0..observe_ticks {
            if let Some(mark) = effect {
                // The Charge target mark is disclosed to the caster's team.
                let view = scene.view(0);
                primary |= view
                    .unit(selected)
                    .is_some_and(|unit| has_effect(unit, mark));
                secondary |= view
                    .unit(bystander)
                    .is_some_and(|unit| has_effect(unit, mark));
            } else {
                let at = scene.hero(0).pos;
                if at != start {
                    let first = *first_landing.get_or_insert(at);
                    primary = true;
                    secondary |= !at.within(first, Fixed::from_ratio(1, 100));
                }
            }
            scene.wait(1);
        }
        (spell, primary, secondary)
    });
    assert!(
        results.iter().all(|(_, primary, _)| *primary),
        "the original cast must take effect in every case: {results:?}"
    );
    assert!(
        results.iter().all(|(_, _, secondary)| !secondary),
        "excluded spells must affect only the primary target: {results:?}"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn empower_cannot_be_cast_on_magnus_himself() {
    let mut scene = Match::duel(HeroId::MAGNATAUR, HeroId::SVEN);
    scene.place(0, ARENA);
    scene.learn(0, AbilityId::EMPOWER);
    let caster = scene.hero(0).id;
    let ability = AbilityId::EMPOWER;
    let slot = scene.slot(0, ability);
    let rejected = scene.try_issue(
        0,
        None,
        Order::Cast {
            slot,
            target: Target::Unit(caster),
        },
    );
    scene.wait(18);
    let casts = scene.events[0]
        .iter()
        .filter(|&event| *event == EventKind::AbilityCast { caster, ability })
        .count();
    assert_eq!(
        casts, 0,
        "Empower on Magnus is passive and zero self-casts should complete, rejections {rejected:?}"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn reverse_polarity_recast_adds_a_second_all_attributes_talent_stack() {
    let mut scene = Match::duel(HeroId::MAGNATAUR, HeroId::SVEN);
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(250, 0));
    scene.cheat(0, Cheat::Levels { count: 14 });
    scene.learn(0, AbilityId::REVERSE_POLARITY);
    scene.issue(
        0,
        None,
        Order::LearnTalent {
            talent: TalentSlot(3),
        },
    );
    let original = scene.hero(0).attributes.strength;
    scene.cast(0, AbilityId::REVERSE_POLARITY, Target::None);
    scene.wait(20);
    assert_eq!(
        scene.hero(0).attributes.strength - original,
        Fixed::from_int(14),
        "first one-hero Reverse Polarity grants one talent stack"
    );
    scene.cheat(
        0,
        Cheat::RefreshHero {
            spells: true,
            health: false,
        },
    );
    scene.cast(0, AbilityId::REVERSE_POLARITY, Target::None);
    scene.wait(20);
    let caster = scene.hero(0).id;
    let casts = scene.events[0]
        .iter()
        .filter(|&event| {
            *event
                == EventKind::AbilityCast {
                    caster,
                    ability: AbilityId::REVERSE_POLARITY,
                }
        })
        .count();
    assert_eq!(casts, 2, "both Reverse Polarity casts must complete");
    assert_eq!(
        scene.hero(0).attributes.strength - original,
        Fixed::from_int(28),
        "two one-hero Reverse Polarity casts within 20 seconds must grant +28 strength"
    );
}

fn kill_ranged_creep_with_meepo(scene: &mut Match, use_clone: bool) -> i32 {
    let (body, other) = if use_clone {
        (scene.meepo_clone(), scene.hero(0))
    } else {
        (scene.hero(0), scene.meepo_clone())
    };
    let (attacker, at, other_at) = (body.id, body.pos, other.pos);
    let poof = body
        .abilities
        .iter()
        .position(|ability| ability.id == AbilityId::POOF)
        .expect("Poof slot");
    scene.cheat(0, Cheat::CreateCreeps { enemy: true, at });
    let creep = scene
        .view(0)
        .units
        .iter()
        .find(|unit| {
            unit.kind == UnitKind::CreepRanged
                && unit.team == Team::Dire
                && unit.hp > 0
                && unit.pos.within(at, Fixed::from_int(350))
        })
        .expect("spawned Dire ranged creep");
    assert!(
        !creep.pos.within(other_at, Fixed::from_int(1500)),
        "only the attacking Meepo should be in XP range"
    );
    let creep = creep.id;
    scene.cheat(
        0,
        Cheat::Damage {
            target: Target::Unit(creep),
            amount: 290,
            kind: DamageKind::Pure,
        },
    );
    let before = scene.view(0).players[0].xp;
    scene.issue(
        0,
        use_clone.then_some(attacker),
        Order::Cast {
            slot: AbilitySlot(poof as u8),
            target: Target::Unit(attacker),
        },
    );
    for _ in 0..65 {
        if scene.events[0].iter().any(|event| matches!(event,
            EventKind::Died { unit, killer: Some(killer), .. } if *unit == creep && *killer == attacker
        )) {
            return scene.view(0).players[0].xp - before;
        }
        scene.wait(1);
    }
    panic!(
        "Meepo {attacker:?} should kill the ranged creep {creep:?} with Poof, last visible state {:?}",
        scene.view(0).unit(creep).map(|unit| (unit.pos, unit.hp))
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn meepo_earns_half_lane_experience_after_two_bodies_have_recently_farmed() {
    let mut scene = Match::duel(HeroId::MEEPO, HeroId::SVEN);
    scene.place(0, ARENA);
    scene.cheat(0, Cheat::Levels { count: 3 });
    scene.learn(0, AbilityId::DIVIDED_WE_STAND);
    scene.learn(0, AbilityId::POOF);
    scene.place(0, Vec2::from_ints(8400, 8400));
    let began = scene.game.tick();
    assert_eq!(
        kill_ranged_creep_with_meepo(&mut scene, true),
        69,
        "one Meepo farming earns the full bounty"
    );
    kill_ranged_creep_with_meepo(&mut scene, false);
    scene.cheat(
        0,
        Cheat::RefreshHero {
            spells: true,
            health: false,
        },
    );
    let gain = kill_ranged_creep_with_meepo(&mut scene, false);
    assert!(
        scene.game.tick() - began < 300,
        "all last hits must be within ten seconds"
    );
    // Rule (7.42/7.42a notes): XP divided by the Meepos that earned in the last 10 s, rounded
    // down; build 6997 replays show 57 -> 28, 69 -> 34, 69 -> 23 and 57 -> 14 for 2, 3 and 4.
    assert_eq!(
        gain, 34,
        "two Meepos gaining experience within ten seconds should halve 69 XP to 34, got {gain}"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn meepo_clone_cannot_reuse_disperser_while_the_main_item_is_cooling_down() {
    let mut scene = Match::duel(HeroId::MEEPO, HeroId::SVEN);
    scene.place(0, ARENA);
    scene.cheat(0, Cheat::Levels { count: 3 });
    scene.learn(0, AbilityId::DIVIDED_WE_STAND);
    scene.cheat(
        0,
        Cheat::Item {
            item: ItemId::DISPERSER,
        },
    );
    scene.wait(2);
    let clone = scene.meepo_clone().id;
    let slot = scene.item_slot(0, ItemId::DISPERSER);
    scene.issue(
        0,
        None,
        Order::Use {
            slot,
            target: Target::Unit(scene.hero(0).id),
        },
    );
    scene.wait(15);
    assert!(scene.hero(0).items[usize::from(slot.0)].is_some_and(|item| item.cooldown_left > 0));
    let rejected = scene.try_issue(
        0,
        Some(clone),
        Order::Use {
            slot,
            target: Target::Unit(clone),
        },
    );
    scene.wait(12);
    let uses = scene.events[0].iter().filter(|event| matches!(event,
        EventKind::ItemUsed { caster: Some(caster), item: ItemId::DISPERSER, .. } if *caster == clone
    )).count();
    assert_eq!(
        uses, 0,
        "the clone must complete zero Disperser uses while the main item cools down, rejections {rejected:?}"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn meepo_clone_does_not_copy_bottle_from_the_main_hero() {
    let mut scene = Match::duel(HeroId::MEEPO, HeroId::SVEN);
    scene.place(0, ARENA);
    scene.cheat(0, Cheat::Levels { count: 3 });
    scene.learn(0, AbilityId::DIVIDED_WE_STAND);
    scene.cheat(
        0,
        Cheat::Item {
            item: ItemId::BOTTLE,
        },
    );
    scene.wait(2);
    let slot = scene.item_slot(0, ItemId::BOTTLE);
    let copy = scene.meepo_clone().items[usize::from(slot.0)].map(|item| item.id);
    assert_eq!(
        copy, None,
        "Bottle should be excluded from the clone's mirrored inventory"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn meepo_with_one_clone_burns_half_of_dispersers_mana_per_attack() {
    let mut scene = Match::duel(HeroId::MEEPO, HeroId::SVEN);
    scene.place(0, ARENA);
    scene.place(1, ARENA + Vec2::from_ints(110, 0));
    scene.cheat(0, Cheat::Levels { count: 3 });
    scene.learn(0, AbilityId::DIVIDED_WE_STAND);
    scene.cheat(
        0,
        Cheat::Item {
            item: ItemId::DISPERSER,
        },
    );
    scene.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    scene.events[0].clear();
    let before = scene.hero(1).mana;
    let attacker = scene.hero(0).id;
    let Target::Unit(victim) = scene.target(0, 1) else {
        unreachable!()
    };
    scene.issue(
        0,
        None,
        Order::Attack {
            target: Target::Unit(victim),
        },
    );
    for _ in 0..45 {
        if scene.events[0].iter().any(|event| {
            matches!(event,
                EventKind::Damaged { source: Some(source), target, inflictor: None, .. }
                    if *source == attacker && *target == victim
            )
        }) {
            let burn = before - scene.hero(1).mana;
            assert_eq!(
                burn, 20,
                "with two Meepos the first landed attack should burn 20 of Disperser's 40 mana"
            );
            return;
        }
        scene.wait(1);
    }
    panic!("Meepo should have landed an ordinary attack");
}

fn attack_speed_with_enchantment(key: &str) -> Fixed {
    let mut scene = Match::duel(HeroId::MEEPO, HeroId::SVEN);
    let stone = bota_core::item_by_key("item_hyperstone").expect("Hyperstone");
    let item = bota_core::item_by_key(key).expect("enchantment");
    scene.cheat(0, Cheat::Item { item: stone });
    scene.cheat(0, Cheat::SetGameTime { seconds: 960 });
    scene.cheat(0, Cheat::Madstone { amount: 100 });
    assert_eq!(scene.neutral_offer().offer_tier, Some(1));
    scene.issue(
        0,
        None,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: 0,
        },
    );
    scene.wait(1);
    let offer = scene.neutral_offer();
    assert_eq!(offer.offer_tier, Some(2));
    let enchantment = offer
        .enchantments
        .iter()
        .position(|choice| choice.item == item)
        .expect("guaranteed Universal enchantment");
    scene.issue(
        0,
        None,
        Order::CraftNeutral {
            artifact: 0,
            enchantment: enchantment as u8,
        },
    );
    let hero = scene.hero(0);
    assert_eq!(
        hero.neutral
            .and_then(|slot| slot.enchantment)
            .map(|enchant| enchant.item),
        Some(item)
    );
    Fixed {
        raw: hero.attack_speed * Fixed::ONE.raw + i32::from(hero.attack_speed_fraction),
    }
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn titanic_reduces_hyperstone_attack_speed_by_nine_percent() {
    let normal = attack_speed_with_enchantment("item_enhancement_mystical");
    let titanic = attack_speed_with_enchantment("item_enhancement_titanic");
    let expected = normal * Fixed::from_ratio(91, 100);
    // Permit the fixed-point rounding of the final percentage.
    assert!(
        (titanic.raw - expected.raw).abs() <= 256,
        "Titanic should give 91% of the control attack speed, expected {expected:?} from {normal:?}, got {titanic:?}"
    );
}
