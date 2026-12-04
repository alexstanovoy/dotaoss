//! Gameplay regressions for Dota 7.42a (build 6997) and the replay contract.

mod common;

use std::time::Duration;

use bota_core::{
    DOTA_ID, NEUTRAL_CRAFTING, NeutralAbility, NeutralKind, item_by_key, rules,
    rules::TICKS_PER_SECOND,
};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, EffectId, EntityId, EventKind, Fixed, HeroId, Inflictor, ItemId,
    ItemSlot, MatchInfo, ModifierSpec, Order, OutgoingOrder, RejectReason, ReplayRecord, ServerMsg,
    SlotId, TalentSlot, Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::{
    meta::{self, MetaRecord, stat},
    project::TeamProjector,
    reader::{ReplayPlayer, meta_of_replay},
    writer::ReplayWriter,
};
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);

struct Match {
    game: LocalMatch,
    info: MatchInfo,
    views: Vec<WorldView>,
    events: Vec<Vec<(u32, EventKind)>>,
}

impl Match {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        Self::start(picks, false, None)
    }

    fn start(picks: &[(Team, HeroId)], recorded: bool, neutral_seed: Option<u8>) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        config.immortal_heroes = false;
        if let Some(seed) = neutral_seed {
            config.neutral_items = true;
            config.master_key = [seed; 32];
        }
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        let info = config.info();
        let delays = vec![OrderDelay::NONE; picks.len()];
        let (game, opening) = if recorded {
            LocalMatch::new_recorded(&config, &delays)
        } else {
            LocalMatch::new(&config, &delays)
        }
        .expect("start a local match");
        let mut scenario = Self {
            game,
            info,
            views: vec![WorldView::default(); picks.len()],
            events: vec![Vec::new(); picks.len()],
        };
        assert_eq!(scenario.record(opening), None, "fixture opening");
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        for seat in 0..picks.len() {
            scenario.place(seat, ARENA + Vec2::from_ints(200 * seat as i32, 0));
        }
        scenario.wait(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        scenario
    }

    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)])
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) -> Option<(usize, RejectReason)> {
        let mut rejected = None;
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = view,
                    ServerMsg::Events { tick, events } => {
                        self.events[seat].extend(events.into_iter().map(|event| (tick, event)));
                    }
                    ServerMsg::OrderRejected { reason, .. } => {
                        assert!(
                            rejected.replace((seat, reason)).is_none(),
                            "fixture expected at most one order rejection"
                        );
                    }
                    _ => {}
                }
            }
        }
        rejected
    }

    fn order(&mut self, seat: usize, order: Order) {
        self.order_unit(seat, None, order);
    }

    fn order_unit(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        assert_eq!(
            self.submit(seat, unit, order),
            None,
            "fixture order {order:?} rejected"
        );
    }

    fn submit(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Option<(usize, RejectReason)> {
        let tick = self.game.tick();
        let sent = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        orders[seat] = &sent;
        let streams = self.game.step(&orders).expect("step with order");
        self.record(streams)
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
        self.order(
            seat,
            Order::Move {
                target: Target::None,
            },
        );
    }

    fn wait(&mut self, ticks: u32) {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&orders).expect("idle tick");
            assert_eq!(self.record(streams), None, "fixture idle tick");
        }
    }

    fn hero(&self, seat: usize) -> &UnitView {
        let side = &self.views[seat];
        let unit = side
            .player(SlotId(seat as u8))
            .and_then(|player| player.unit)
            .expect("own hero handle");
        side.unit(unit).expect("own living hero")
    }

    fn handle(&self, viewer: usize, seat: usize) -> EntityId {
        let hero = self.game.hero_of(seat).expect("seat hero");
        self.game.handle_of(viewer, hero).expect("visible hero")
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
        let slot = self.slot(seat, ability);
        self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
    }

    fn give(&mut self, seat: usize, item: ItemId) -> ItemSlot {
        self.cheat(seat, Cheat::Item { item });
        let index = self
            .hero(seat)
            .items
            .iter()
            .position(|entry| entry.is_some_and(|entry| entry.id == item))
            .unwrap_or_else(|| panic!("seat {seat} lacks {item:?}"));
        ItemSlot(index as u8)
    }

    fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
        self.order(seat, Order::Use { slot, target });
    }

    fn neutral(&mut self, kind: NeutralKind) -> (EntityId, Vec2) {
        let full = self.game.world().view_full();
        let unit = full
            .units
            .iter()
            .find(|unit| unit.neutral_creep == Some(kind.id()))
            .unwrap_or_else(|| panic!("fixture must spawn {kind:?}"));
        let entity = self
            .game
            .world()
            .of_wire(unit.id)
            .expect("fixture neutral entity");
        self.place(0, unit.pos + Vec2::from_ints(180, 0));
        (
            self.game
                .handle_of(0, entity)
                .expect("fixture neutral in sight"),
            unit.pos,
        )
    }

    fn replay_bytes(&mut self) -> Vec<u8> {
        let mut writer = ReplayWriter::buffered(None, false).expect("open buffered replay");
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: self.info.clone(),
        }));
        for record in self.game.take_records() {
            writer.record(&record);
        }
        let (stats, buffers) = writer.finish_buffered();
        assert!(!stats.truncated, "fixture replay must be complete");
        buffers.expect("recorded replay").replay
    }

    fn replay_messages(&mut self) -> Vec<ServerMsg> {
        let last_tick = self.game.tick();
        let mut replay = ReplayPlayer::from_bytes(self.replay_bytes());
        let mut messages = Vec::new();
        replay.advance_ticks(f64::from(last_tick));
        for _ in 0..128 {
            messages.extend(replay.poll_elapsed(Duration::ZERO));
            if replay.finished() || replay.error().is_some() {
                break;
            }
        }
        assert!(
            replay.finished(),
            "fixture replay must reach clean EOF, got {:?} / {:?}",
            replay.status(),
            replay.error()
        );
        messages
    }
}

fn ability_damage(events: &[(u32, EventKind)], ability: AbilityId, target: EntityId) -> i32 {
    events
        .iter()
        .filter_map(|(_, event)| match *event {
            EventKind::Damaged {
                inflictor: Some(Inflictor::Ability(by)),
                target: on,
                amount,
                ..
            } if by == ability && on == target => Some(amount),
            _ => None,
        })
        .sum()
}

#[test]
fn luna_lucent_beam_talent_selects_the_two_closest_units() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::LUNA),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    game.cheat(0, Cheat::Levels { count: 24 });
    game.learn(0, AbilityId::LUCENT_BEAM);
    game.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(6),
        },
    );
    game.place(2, ARENA + Vec2::from_ints(530, 0));
    game.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: ARENA + Vec2::from_ints(230, 80),
        },
    );
    let primary = game.handle(0, 1);
    let farther_hero = game.handle(0, 2);
    game.cast(0, AbilityId::LUCENT_BEAM, Target::Unit(primary));
    for _ in 0..20 {
        if ability_damage(&game.events[0], AbilityId::LUCENT_BEAM, primary) > 0 {
            break;
        }
        game.wait(1);
    }
    let view = &game.views[0];
    let center = view.unit(primary).expect("primary target").pos;
    let farther = view.unit(farther_hero).expect("farther target").pos;
    let farther_distance = farther.distance_squared(center);
    let closer_creeps = view
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && bota_core::kind_def(u.kind).creep)
        .filter(|u| u.pos.distance_squared(center) < farther_distance)
        .count();
    assert!(
        closer_creeps >= 2,
        "fixture must have at least two closer creeps, got {closer_creeps} (hero positions {center:?}, {farther:?}, creeps {:?})",
        view.units
            .iter()
            .filter(|u| u.team == Team::Dire && bota_core::kind_def(u.kind).creep)
            .map(|u| u.pos)
            .collect::<Vec<_>>()
    );
    assert!(
        ability_damage(&game.events[0], AbilityId::LUCENT_BEAM, primary) > 0,
        "fixture must hit the primary target"
    );
    let dealt = ability_damage(&game.events[0], AbilityId::LUCENT_BEAM, farther_hero);
    assert_eq!(
        dealt, 0,
        "the farther hero must take zero Lucent Beam damage with two closer enemies"
    );
}

#[test]
fn luna_moon_glaive_uses_diffusal_manabreak_on_its_first_bounce() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::LUNA),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    game.learn(0, AbilityId::MOON_GLAIVE);
    game.give(0, ItemId::DIFFUSAL_BLADE);
    let primary_mana = game.hero(1).mana;
    let bounce_mana = game.hero(2).mana;
    let luna = game.handle(0, 0);
    let primary = game.handle(0, 1);
    let bounced = game.handle(0, 2);
    let start = game.events[0].len();
    game.order(
        0,
        Order::Attack {
            target: Target::Unit(primary),
        },
    );
    for _ in 0..45 {
        if game.events[0][start..].iter().any(|(_, event)| {
            matches!(event,
                EventKind::AttackLaunched { attacker, target: Some(target) }
                if *attacker == luna && *target == primary
            )
        }) {
            break;
        }
        game.wait(1);
    }
    game.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    let bounced_on = |event: &EventKind| matches!(event, EventKind::Damaged { target, .. } if *target == bounced);
    for _ in 0..30 {
        if game.events[0][start..]
            .iter()
            .any(|(_, event)| bounced_on(event))
        {
            break;
        }
        game.wait(1);
    }
    let primary_burn = primary_mana - game.hero(1).mana;
    let bounce_burn = bounce_mana - game.hero(2).mana;
    assert_eq!(
        primary_burn, 40,
        "fixture must burn 40 mana on the primary attack"
    );
    assert!(
        game.events[0][start..]
            .iter()
            .any(|(_, event)| bounced_on(event)),
        "fixture must hit Sven with the first bounce"
    );
    // Rule: the first bounce's item potency is 60%, so it burns 60% of the 40 mana (KV): 24.
    assert_eq!(
        bounce_burn, 24,
        "the first Moon Glaive bounce must burn 60% of Diffusal Blade's 40 mana"
    );
}

#[test]
fn tiny_tree_throw_applies_witch_blade_poison_to_its_attack_target() {
    let mut game = Match::new(&[
        (Team::Radiant, HeroId::TINY),
        (Team::Dire, HeroId::AXE),
        (Team::Radiant, HeroId::HOODWINK),
    ]);
    game.learn(0, AbilityId::TINY_TREE_GRAB);
    game.learn(2, AbilityId::HOODWINK_ACORN_SHOT);
    game.give(0, ItemId::WITCH_BLADE);
    game.place(1, ARENA + Vec2::from_ints(550, 0));
    let tree = ARENA + Vec2::from_ints(10, 150);
    game.cast(2, AbilityId::HOODWINK_ACORN_SHOT, Target::Pos(tree));
    game.wait(TICKS_PER_SECOND);
    assert!(
        game.views[0].planted_trees.contains(&tree),
        "fixture must plant the Acorn tree"
    );
    game.cast(0, AbilityId::TINY_TREE_GRAB, Target::Pos(tree));
    game.wait(12);
    assert!(
        game.hero(0)
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::TINY_TREE_GRAB),
        "fixture must have Tiny holding a tree"
    );
    let target = game.handle(0, 1);
    let starting_hp = game.hero(1).hp;
    assert!(
        !game
            .hero(0)
            .pos
            .within(game.hero(1).pos, Fixed::from_int(400)),
        "fixture Axe must be out of range of Tiny's regular attacks"
    );
    game.cast(0, AbilityId::TINY_TOSS_TREE, Target::Unit(target));
    game.wait(35);
    assert!(
        game.hero(1).hp < starting_hp,
        "fixture must hit Axe with the thrown tree"
    );
    let poison = game
        .hero(1)
        .effects
        .iter()
        .any(|effect| effect.id == EffectId::WITCH_BLADE_SLOW);
    assert!(
        poison,
        "Tree Throw's attack must apply the ready Witch Blade poison to Axe, got {poison}"
    );
}

#[test]
fn team_playback_preserves_the_damage_that_killed_its_visible_hero() {
    let mut game = Match::start(
        &[(Team::Radiant, HeroId::LUNA), (Team::Dire, HeroId::AXE)],
        true,
        None,
    );
    game.learn(0, AbilityId::LUCENT_BEAM);
    game.cheat(
        1,
        Cheat::SetPools {
            health: 5,
            mana: 100,
        },
    );
    let dire_axe = game.handle(1, 1);
    game.cast(0, AbilityId::LUCENT_BEAM, Target::Unit(game.handle(0, 1)));
    game.wait(15);
    let died = game.events[1]
        .iter()
        .find_map(|(tick, event)| {
            matches!(event, EventKind::Died { unit, .. } if *unit == dire_axe).then_some(*tick)
        })
        .expect("fixture Axe must die to the beam");
    let live_events: Vec<_> = game.events[1]
        .iter()
        .filter(|(tick, _)| *tick == died)
        .cloned()
        .collect();
    let live_damage = ability_damage(&live_events, AbilityId::LUCENT_BEAM, dire_axe);
    assert!(
        live_damage > 0,
        "fixture: Dire must see the lethal Lucent Beam in live play, saw {live_events:?}"
    );

    let mut projector = TeamProjector::new(Team::Dire);
    let messages: Vec<_> = game
        .replay_messages()
        .iter()
        .filter_map(|msg| projector.project_msg(msg))
        .collect();
    let replay_axe = messages
        .iter()
        .find_map(|msg| match msg {
            ServerMsg::Snapshot { view } => view.player(SlotId(1)).and_then(|player| player.unit),
            _ => None,
        })
        .expect("fixture: projected Dire view names its Axe");
    let replay_events: Vec<_> = messages
        .into_iter()
        .filter_map(|msg| match msg {
            ServerMsg::Events { tick, events } if tick == died => Some(events),
            _ => None,
        })
        .flatten()
        .map(|event| (died, event))
        .collect();
    let replay_damage = ability_damage(&replay_events, AbilityId::LUCENT_BEAM, replay_axe);
    assert_eq!(
        replay_damage, live_damage,
        "Dire team playback must preserve the lethal Lucent Beam damage event"
    );
}

#[test]
fn team_playback_keeps_the_visible_ground_item_target_of_a_ranged_attack() {
    let mut game = Match::start(
        &[(Team::Radiant, HeroId::LUNA), (Team::Dire, HeroId::AXE)],
        true,
        None,
    );
    let blades = item_by_key("item_blades_of_attack").expect("Blades of Attack ID");
    let slot = game.give(1, blades);
    game.order(
        1,
        Order::Put {
            slot,
            target: Target::None,
        },
    );
    game.wait(2);
    let ground = game.views[0]
        .loot
        .iter()
        .find(|entry| entry.item == blades)
        .expect("fixture must drop visible Blades of Attack")
        .id;
    let luna = game.handle(0, 0);
    game.order(
        0,
        Order::Attack {
            target: Target::Unit(ground),
        },
    );
    game.wait(40);
    let launch_tick = game.events[0]
        .iter()
        .find_map(|(tick, event)| {
            matches!(event, EventKind::AttackLaunched { attacker, target: Some(target) }
            if *attacker == luna && *target == ground)
            .then_some(*tick)
        })
        .expect("fixture must name Blades of Attack as Luna's live attack target");
    let mut projector = TeamProjector::new(Team::Radiant);
    let messages = game.replay_messages();
    let mut expected_target = None;
    let mut observed = None;
    for message in &messages {
        match projector.project_msg(message) {
            Some(ServerMsg::Snapshot { view }) if view.tick == launch_tick => {
                expected_target = view
                    .loot
                    .iter()
                    .find(|entry| entry.item == blades)
                    .map(|entry| entry.id);
            }
            Some(ServerMsg::Events { tick, events }) if tick == launch_tick => {
                observed = events.iter().find_map(|event| match event {
                    EventKind::AttackLaunched { target, .. } => Some(*target),
                    _ => None,
                });
            }
            _ => {}
        }
    }
    let expected_target =
        expected_target.expect("fixture: recorded loot is still visible at launch");
    assert_eq!(
        observed,
        Some(Some(expected_target)),
        "Radiant team playback must name the visible ground item that Luna attacked"
    );
}

#[test]
fn bloodthorn_soul_rend_gives_lycan_wolves_true_strike() {
    let mut game = Match::duel(HeroId::LYCAN, HeroId::AXE);
    game.learn(0, AbilityId::SUMMON_WOLVES);
    let bloodthorn = game.give(0, item_by_key("item_bloodthorn").expect("Bloodthorn ID"));
    for _ in 0..3 {
        game.give(1, ItemId::BUTTERFLY);
    }
    game.cast(0, AbilityId::SUMMON_WOLVES, Target::None);
    game.wait(18);
    let wolf = game.views[0]
        .units
        .iter()
        .find(|unit| {
            unit.owner == Some(SlotId(0))
                && unit
                    .effects
                    .iter()
                    .any(|effect| effect.id == EffectId::LYCAN_WOLF)
        })
        .expect("fixture must summon a controllable wolf")
        .id;
    game.cheat(
        0,
        Cheat::ApplyModifier {
            target: Target::Unit(wolf),
            spec: ModifierSpec {
                attack_speed: 1_000,
                ..ModifierSpec::NOMINAL
            },
            ticks: 300,
        },
    );
    let axe = game.handle(0, 1);
    game.use_item(0, bloodthorn, Target::Unit(axe));
    assert!(
        game.hero(1)
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::BLOODTHORN_DEBUFF),
        "fixture must apply Soul Rend to Axe"
    );
    let start = game.game.tick();
    game.order_unit(
        0,
        Some(wolf),
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    game.wait(75);
    let attacks = game.events[0]
        .iter()
        .filter(|(tick, event)| {
            *tick > start
                && matches!(event,
                    EventKind::AttackLaunched { attacker, target: Some(target) }
                    if *attacker == wolf && *target == axe
                )
        })
        .count();
    let misses = game.events[0].iter().filter(|(tick, event)| {
        *tick > start && matches!(event,
            EventKind::Missed { source: Some(source), target } if *source == wolf && *target == axe
        )
    }).count();
    assert!(
        attacks >= 4,
        "fixture must have at least four wolf attacks, got {attacks}"
    );
    assert_eq!(
        misses, 0,
        "a wolf controlled by the Soul Rend caster must miss zero of {attacks} attacks"
    );
}

#[test]
fn skywrath_shield_of_the_scion_expires_intelligence_per_arcane_bolt() {
    let mut game = Match::duel(HeroId::SKYWRATH_MAGE, HeroId::AXE);
    game.learn(0, AbilityId::ARCANE_BOLT);
    let target = game.handle(0, 1);
    let bolt = Target::Unit(target);
    let initial = game.hero(0).attributes.intelligence;
    game.cast(0, AbilityId::ARCANE_BOLT, bolt);
    game.wait(60);
    let first_hit = game.events[0]
        .iter()
        .find_map(|(tick, event)| match event {
            EventKind::Damaged {
                target: on,
                inflictor: Some(Inflictor::Ability(AbilityId::ARCANE_BOLT)),
                ..
            } if *on == target => Some(*tick),
            _ => None,
        })
        .expect("fixture must land the first Arcane Bolt");
    let one_stack = game.hero(0).attributes.intelligence;
    assert_eq!(
        one_stack - initial,
        Fixed::from_int(1),
        "fixture must grant +1 intelligence per bolt"
    );
    game.wait(120);
    game.cheat(0, Cheat::Refresh);
    game.cast(0, AbilityId::ARCANE_BOLT, bolt);
    game.wait(60);
    assert_eq!(
        game.hero(0).attributes.intelligence - initial,
        Fixed::from_int(2),
        "fixture must have two overlapping stacks"
    );
    let after_first_expiry = first_hit + 25 * TICKS_PER_SECOND + 2;
    game.wait(after_first_expiry - game.game.tick());
    let actual = game.hero(0).attributes.intelligence - initial;
    assert_eq!(
        actual,
        Fixed::from_int(1),
        "only the +1 intelligence from the second Arcane Bolt should remain after the first stack expires"
    );
}

#[test]
fn harmonizer_mana_discount_shrinks_when_lunar_orbit_goes_on_cooldown() {
    let picks = [(Team::Radiant, HeroId::LUNA), (Team::Dire, HeroId::AXE)];
    let harmonizer = item_by_key("item_harmonizer").expect("Harmonizer ID");
    let mut game = (1..=16)
        .find_map(|seed| {
            let mut game = Match::start(&picks, false, Some(seed));
            game.cheat(0, Cheat::StartGame);
            for (index, tier) in NEUTRAL_CRAFTING.tiers.iter().take(3).enumerate() {
                if tier.start_seconds > 0 {
                    game.cheat(
                        0,
                        Cheat::SetGameTime {
                            seconds: tier.start_seconds + 1,
                        },
                    );
                }
                game.cheat(0, Cheat::Madstone { amount: 20 });
                let offer = game.events[0]
                    .iter()
                    .rev()
                    .find_map(|(_, event)| match event {
                        EventKind::NeutralCrafting(offer) if offer.slot == SlotId(0) => Some(offer),
                        _ => None,
                    })
                    .expect("fixture crafting offer");
                assert_eq!(
                    offer.offer_tier,
                    Some(index as u8 + 1),
                    "fixture crafting tier"
                );
                let artifact = if index == 2 {
                    offer
                        .artifacts
                        .iter()
                        .position(|&item| item == harmonizer)? as u8
                } else {
                    0
                };
                game.order(
                    0,
                    Order::CraftNeutral {
                        artifact,
                        enchantment: 0,
                    },
                );
            }
            Some(game)
        })
        .expect("fixture must offer Harmonizer at tier three");
    assert_eq!(
        game.hero(0)
            .neutral
            .expect("fixture crafted neutral")
            .artifact,
        harmonizer
    );
    game.cheat(0, Cheat::Levels { count: 3 });
    game.learn(0, AbilityId::LUCENT_BEAM);
    game.learn(0, AbilityId::LUNAR_ORBIT);
    let beam_slot = usize::from(game.slot(0, AbilityId::LUCENT_BEAM).0);
    let orbit_slot = usize::from(game.slot(0, AbilityId::LUNAR_ORBIT).0);
    let before = game.hero(0).abilities[beam_slot]
        .mana_cost
        .expect("own mana cost");
    game.cast(0, AbilityId::LUNAR_ORBIT, Target::None);
    game.wait(12);
    assert!(
        game.hero(0).abilities[orbit_slot].cooldown_left > 0,
        "fixture must put Lunar Orbit on cooldown"
    );
    let after = game.hero(0).abilities[beam_slot]
        .mana_cost
        .expect("own mana cost");
    // Rule: 7% of the 90 mana rank-one cost per ready ability (KV): one fewer ready ability
    // adds 6.3 mana; only the rounding of that float is tolerated.
    assert!(
        (6..=7).contains(&(after - before)),
        "Lucent Beam should cost 6.3 mana more with one fewer ready ability, got {after:?} after {before:?}"
    );
}

#[test]
fn replay_metadata_counts_damage_on_the_minute_boundary() {
    let mut game = Match::start(
        &[(Team::Radiant, HeroId::TINY), (Team::Dire, HeroId::AXE)],
        true,
        None,
    );
    let dagon = game.give(0, ItemId::DAGON);
    let axe = game.handle(0, 1);
    game.cheat(0, Cheat::StartGame);
    let use_tick = game.game.tick();
    let dagon_hits = |game: &Match| -> Vec<(u32, i32)> {
        game.events[0]
            .iter()
            .filter_map(|(tick, event)| match *event {
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Item(ItemId::DAGON)),
                    target,
                    amount,
                    ..
                } if target == axe => Some((*tick, amount)),
                _ => None,
            })
            .collect()
    };
    game.use_item(0, dagon, Target::Unit(axe));
    game.wait(12);
    let hits = dagon_hits(&game);
    let &[(first_tick, first_damage)] = hits.as_slice() else {
        panic!("fixture must land one calibration Dagon hit, got {hits:?}");
    };
    let lead = first_tick - use_tick;
    game.cheat(0, Cheat::Refresh);
    game.cheat(1, Cheat::Refresh);
    game.cheat(0, Cheat::SetGameTime { seconds: 59 });
    let minute = game.info.rules.pregame_ticks + 60 * TICKS_PER_SECOND;
    game.wait(minute - lead - game.views[0].game_tick());
    let sample_tick = game.game.tick() + lead;
    game.use_item(0, dagon, Target::Unit(axe));
    game.wait(12);
    let hits = dagon_hits(&game);
    let &[_, (second_tick, second_damage)] = hits.as_slice() else {
        panic!("fixture must land both Dagon hits, got {hits:?}");
    };
    assert_eq!(
        second_tick, sample_tick,
        "fixture must land the second hit on the minute boundary"
    );
    let metadata = meta_of_replay(std::io::Cursor::new(game.replay_bytes()))
        .expect("read the metadata from the complete replay");
    let records = meta::decode(metadata.bytes()).expect("decode recovered metadata");
    let sampled = records.records.iter().find_map(|record| match record {
        MetaRecord::Sample {
            tick,
            slot: 0,
            stats,
        } if *tick == sample_tick => stats
            .iter()
            .find(|(id, _)| *id == stat::HERO_DAMAGE)
            .map(|(_, value)| *value),
        _ => None,
    });
    assert_eq!(
        sampled,
        Some(i64::from(first_damage + second_damage)),
        "the one-minute metadata sample must include both Dagon hits through its stated tick"
    );
}

#[test]
fn ancient_apparition_without_the_bone_chill_talent_does_not_mark_a_centaur_outrunner() {
    let mut game = Match::duel(HeroId::ANCIENT_APPARITION, HeroId::AXE);
    game.learn(0, AbilityId::COLD_FEET);
    game.cheat(0, Cheat::AllVision { on: true });
    game.cheat(0, Cheat::SpawnNeutrals);
    let (target, _) = game.neutral(NeutralKind::CentaurOutrunner);
    game.cast(0, AbilityId::COLD_FEET, Target::Unit(target));
    game.wait(TICKS_PER_SECOND);
    assert!(
        ability_damage(&game.events[0], AbilityId::COLD_FEET, target) > 0,
        "fixture must hit the Outrunner with Cold Feet"
    );
    let count = game.views[0]
        .unit(target)
        .expect("fixture Outrunner survives")
        .effects
        .iter()
        .filter(|effect| effect.id == EffectId::BONE_CHILL_DEBUFF)
        .count();
    assert_eq!(
        count, 0,
        "an Outrunner should have zero Bone Chill instances without the level-15 talent"
    );
}

#[test]
fn dominated_froglet_mage_cannot_cast_water_bubble_on_an_allied_ward() {
    let mut game = Match::duel(HeroId::CRYSTAL_MAIDEN, HeroId::AXE);
    let helm = game.give(
        0,
        item_by_key("item_helm_of_the_dominator").expect("Helm ID"),
    );
    let observer = game.give(
        0,
        item_by_key("item_ward_observer").expect("Observer Ward ID"),
    );
    game.cheat(0, Cheat::AllVision { on: true });
    game.cheat(
        0,
        Cheat::SetGameTime {
            seconds: rules::FLOODED_EVOLUTION_PERIOD_TICKS / TICKS_PER_SECOND + 1,
        },
    );
    game.cheat(0, Cheat::SpawnNeutrals);
    let (frog_id, spot) = game.neutral(NeutralKind::FrogletMage);
    game.use_item(0, helm, Target::Unit(frog_id));
    game.wait(4);
    let frog = game.views[0]
        .unit(frog_id)
        .expect("fixture Froglet is visible");
    assert_eq!(
        frog.owner,
        Some(SlotId(0)),
        "fixture must dominate the Froglet"
    );
    let bubble = NeutralAbility::WaterBubbleSmall.entry().def.id;
    let index = frog
        .abilities
        .iter()
        .position(|entry| entry.id == bubble)
        .expect("fixture Froglet has Water Bubble");
    game.use_item(0, observer, Target::Pos(spot + Vec2::from_ints(120, 0)));
    game.wait(4);
    let ward = game.views[0]
        .units
        .iter()
        .find(|unit| unit.team == Team::Radiant && unit.kind == UnitKind::Ward)
        .expect("fixture placed an allied Observer Ward")
        .id;
    let refusal = game.submit(
        0,
        Some(frog_id),
        Order::Cast {
            slot: AbilitySlot(index as u8),
            target: Target::Unit(ward),
        },
    );
    game.wait(20);
    let bubbled = game.views[0]
        .unit(ward)
        .expect("fixture ward survives")
        .effects
        .iter()
        .any(|effect| effect.inflictor == Some(Inflictor::Ability(bubble)));
    assert_eq!(
        (refusal, bubbled),
        (Some((0, RejectReason::WrongTargetKind)), false),
        "Water Bubble targets allied heroes and basic units; a ward order must be rejected without applying a barrier"
    );
}
