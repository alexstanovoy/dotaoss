//! Gameplay regressions against Dota 7.42a build 6997 and the bota view contract.

mod common;

use std::time::Duration;

use bota_core::{DOTA_ID, item_by_key, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, HeroId, Inflictor,
    ItemId, ItemSlot, MatchInfo, Order, OutgoingOrder, ReplayRecord, ServerMsg, StatusFlags,
    Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::{project::TeamProjector, reader::ReplayPlayer, writer::ReplayWriter};
use bota_server::{game::OrderDelay, local::LocalMatch};

const ARENA: Vec2 = Vec2::from_ints(8000, 5000);
const SECOND: u32 = rules::TICKS_PER_SECOND;

struct Match {
    game: LocalMatch,
    streams: Vec<Vec<EventKind>>,
    views: Vec<WorldView>,
    info: MatchInfo,
}

impl Match {
    fn duel(first: HeroId, second: HeroId) -> Self {
        Self::start(first, second, false)
    }

    fn start(first: HeroId, second: HeroId, recorded: bool) -> Self {
        let mut config = common::match_config(DOTA_ID, &[Team::Radiant, Team::Dire]);
        config.immortal_heroes = false;
        config.picks[0].hero = first;
        config.picks[1].hero = second;
        let delays = [OrderDelay::NONE; 2];
        let (game, streams) = if recorded {
            LocalMatch::new_recorded(&config, &delays)
        } else {
            LocalMatch::new(&config, &delays)
        }
        .expect("start a local match");
        let mut scenario = Self {
            game,
            streams: vec![Vec::new(); 2],
            views: Vec::new(),
            info: config.info(),
        };
        scenario.read(streams);
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        scenario.place(0, ARENA);
        scenario.place(1, ARENA + Vec2::from_ints(240, 0));
        scenario.order(
            0,
            Order::Move {
                target: Target::None,
            },
        );
        scenario.order(
            1,
            Order::Move {
                target: Target::None,
            },
        );
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        scenario
    }

    fn read(&mut self, streams: Vec<Vec<ServerMsg>>) {
        self.views.clear();
        for (seat, stream) in streams.into_iter().enumerate() {
            let mut snapshot = None;
            for msg in stream {
                match msg {
                    ServerMsg::Snapshot { view } => snapshot = Some(view),
                    ServerMsg::Events { events, .. } => self.streams[seat].extend(events),
                    ServerMsg::OrderRejected { reason, .. } => {
                        panic!("fixture order from seat {seat} rejected ({reason:?})");
                    }
                    _ => {}
                }
            }
            self.views.push(snapshot.expect("snapshot for the seat"));
        }
    }

    fn order(&mut self, seat: usize, order: Order) {
        self.order_for(seat, None, order);
    }

    fn order_for(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        let tick = self.game.tick();
        let outgoing = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders: [&[OutgoingOrder]; 2] = [&[]; 2];
        orders[seat] = &outgoing;
        let streams = self.game.step(&orders).expect("step the order");
        self.read(streams);
    }

    fn advance(&mut self, ticks: u32) {
        for _ in 0..ticks {
            let streams = self.game.step(&[&[], &[]]).expect("step an idle tick");
            self.read(streams);
        }
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn place(&mut self, seat: usize, at: Vec2) {
        self.cheat(seat, Cheat::Teleport { at });
    }

    fn hero(&self, seat: usize) -> &UnitView {
        let view = &self.views[seat];
        view.unit(view.players[seat].unit.expect("own hero handle"))
            .expect("own hero is standing")
    }

    fn target(&self, viewer: usize, seat: usize) -> Target {
        Target::Unit(self.views[viewer].players[seat].unit.expect("visible hero"))
    }

    fn ability_slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let index = self
            .hero(seat)
            .abilities
            .iter()
            .position(|held| held.id == ability);
        AbilitySlot(index.unwrap_or_else(|| panic!("fixture hero lacks {ability:?}")) as u8)
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        let slot = self.ability_slot(seat, ability);
        self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.ability_slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
    }

    fn give(&mut self, seat: usize, item: ItemId) -> ItemSlot {
        self.cheat(seat, Cheat::Item { item });
        let index = self
            .hero(seat)
            .items
            .iter()
            .position(|held| held.is_some_and(|held| held.id == item));
        ItemSlot(index.unwrap_or_else(|| panic!("fixture hero lacks {item:?}")) as u8)
    }
}

fn has_effect(unit: &UnitView, effect: EffectId) -> bool {
    unit.effects.iter().any(|held| held.id == effect)
}

#[test]
fn bane_enfeeble_deals_its_first_damage_when_applied() {
    let mut scenario = Match::duel(HeroId::BANE, HeroId::AXE);
    scenario.learn(0, AbilityId::ENFEEBLE);
    scenario.cast(0, AbilityId::ENFEEBLE, scenario.target(0, 1));
    for _ in 0..SECOND {
        if has_effect(scenario.hero(1), EffectId::BANE_ENFEEBLE) {
            break;
        }
        scenario.advance(1);
    }
    assert!(
        has_effect(scenario.hero(1), EffectId::BANE_ENFEEBLE),
        "Enfeeble landed on Axe"
    );
    let damage: i32 = scenario.streams[0]
        .iter()
        .filter_map(|event| match event {
            EventKind::Damaged {
                kind: DamageKind::Pure,
                inflictor: Some(Inflictor::Ability(AbilityId::ENFEEBLE)),
                amount,
                ..
            } => Some(*amount),
            _ => None,
        })
        .sum();
    // KV `enfeeble_tick_damage` rank 1 = 12 pure; the 7.33 note puts the first tick on application.
    assert_eq!(
        damage, 12,
        "rank-one Enfeeble should deal 12 pure damage on application, got {damage}"
    );
}

fn lone_druid_with_bear() -> Match {
    let mut scenario = Match::duel(HeroId::LONE_DRUID, HeroId::BANE);
    scenario.cast(0, AbilityId::SPIRIT_BEAR, Target::None);
    scenario.advance(20);
    assert!(
        scenario.views[0]
            .units
            .iter()
            .any(|unit| unit.kind == UnitKind::CreepHero)
    );
    scenario
}

fn pass_scepter_to_bear(scenario: &mut Match) {
    let bear = scenario.views[0]
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::CreepHero)
        .expect("Spirit Bear is visible")
        .id;
    let item = item_by_key("item_ultimate_scepter").expect("Aghanim's Scepter ID");
    let slot = scenario.give(0, item);
    scenario.order(
        0,
        Order::Put {
            slot,
            target: Target::Unit(bear),
        },
    );
    assert!(
        scenario.views[0]
            .unit(bear)
            .expect("Spirit Bear view")
            .items
            .iter()
            .flatten()
            .any(|held| held.id == item),
        "fixture Spirit Bear received Aghanim's Scepter"
    );
}

#[test]
fn lone_druid_scepter_puts_the_item_on_six_second_cooldown_when_given_to_bear() {
    let mut scenario = lone_druid_with_bear();
    pass_scepter_to_bear(&mut scenario);
    let bear = scenario.views[0]
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::CreepHero)
        .expect("Spirit Bear is visible");
    let item = item_by_key("item_ultimate_scepter").expect("Aghanim's Scepter ID");
    let cooldown = bear
        .items
        .iter()
        .flatten()
        .find(|held| held.id == item)
        .expect("bear's Aghanim's Scepter")
        .cooldown_left;
    // KV `scepter_gained_cooldown` = 6 s, started on the handoff tick this snapshot shows.
    assert_eq!(
        cooldown,
        6 * SECOND,
        "Scepter handed to Spirit Bear away from a shop should start a six-second cooldown (180 ticks), got {cooldown}"
    );
}

#[test]
fn lone_druid_is_saved_from_lethal_damage_by_nearby_bear_with_ready_scepter() {
    let mut scenario = lone_druid_with_bear();
    pass_scepter_to_bear(&mut scenario);
    scenario.advance(6 * SECOND + 1);
    scenario.learn(1, AbilityId::BRAIN_SAP);
    scenario.cheat(
        0,
        Cheat::SetPools {
            health: 1,
            mana: 100,
        },
    );
    scenario.cast(1, AbilityId::BRAIN_SAP, scenario.target(1, 0));
    scenario.advance(15);
    let player = &scenario.views[0].players[0];
    assert_eq!(
        player.deaths, 0,
        "the nearby Spirit Bear's ready Scepter should store Lone Druid's spirit on lethal Brain Sap without a death, got {} death(s) and {} respawn ticks",
        player.deaths, player.respawn_left
    );
}

#[test]
fn lone_druid_entangle_reveals_an_enemy_who_turns_invisible() {
    let mut scenario = Match::duel(HeroId::LONE_DRUID, HeroId::BANE);
    scenario.learn(0, AbilityId::LONE_DRUID_ENTANGLE);
    scenario.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    let glimmer = scenario.give(1, ItemId::GLIMMER_CAPE);
    let victim = scenario.views[0].players[1]
        .unit
        .expect("visible enemy Bane");
    scenario.cast(
        0,
        AbilityId::LONE_DRUID_ENTANGLE,
        Target::Pos(scenario.hero(1).pos),
    );
    scenario.advance(12);
    assert!(has_effect(scenario.hero(1), EffectId::LONE_DRUID_ENTANGLED));
    scenario.order(
        1,
        Order::Use {
            slot: glimmer,
            target: scenario.target(1, 1),
        },
    );
    scenario.advance(17);
    assert!(has_effect(scenario.hero(1), EffectId::GLIMMER_CAPE_FADE));
    assert_ne!(
        scenario.hero(1).statuses.bits & StatusFlags::ROOTED,
        0,
        "Entangle is active"
    );
    let shown = scenario.views[0].unit(victim).is_some();
    assert!(
        shown,
        "Entangle should reveal Glimmered Bane to Lone Druid's team while rooted, visibility was {shown}"
    );
}

#[test]
fn lone_druid_entangle_roots_every_lane_creep_in_its_area() {
    let mut scenario = Match::duel(HeroId::LONE_DRUID, HeroId::AXE);
    scenario.place(1, ARENA + Vec2::from_ints(2400, 0));
    scenario.cheat(0, Cheat::AllVision { on: true });
    scenario.learn(0, AbilityId::LONE_DRUID_ENTANGLE);
    let center = scenario.hero(0).pos + Vec2::from_ints(200, 0);
    for _ in 0..8 {
        scenario.cheat(
            0,
            Cheat::CreateCreeps {
                enemy: true,
                at: center,
            },
        );
    }
    common::face_hero(&mut scenario.game, 0, center);
    scenario.cast(0, AbilityId::LONE_DRUID_ENTANGLE, Target::Pos(center));
    scenario.advance(10);
    let inside: Vec<_> = scenario.views[0]
        .units
        .iter()
        .filter(|unit| {
            unit.team == Team::Dire
                && matches!(
                    unit.kind,
                    UnitKind::CreepMelee | UnitKind::CreepFlagbearer | UnitKind::CreepRanged
                )
                && unit.pos.within(center, rules::units(300))
        })
        .collect();
    assert!(
        inside.len() > 16,
        "fixture has more than 16 creeps well inside the 350-unit radius, got {}",
        inside.len()
    );
    let rooted = inside
        .iter()
        .filter(|creep| has_effect(creep, EffectId::LONE_DRUID_ENTANGLED))
        .count();
    assert_eq!(
        rooted,
        inside.len(),
        "Entangle should root all {} enemy lane creeps in range, rooted {rooted}",
        inside.len()
    );
}

#[test]
fn shadow_demon_disruption_illusion_applies_menace_on_its_attack() {
    let mut scenario = Match::duel(HeroId::SHADOW_DEMON, HeroId::BANE);
    scenario.place(1, ARENA + Vec2::from_ints(2000, 0));
    scenario.learn(0, AbilityId::DISRUPTION);
    let caster = scenario.hero(0).id;
    scenario.cast(0, AbilityId::DISRUPTION, Target::Unit(caster));
    scenario.advance(110);
    let images: Vec<_> = scenario.views[0]
        .units
        .iter()
        .filter(|unit| unit.hero == Some(HeroId::SHADOW_DEMON) && unit.id != caster)
        .map(|unit| unit.id)
        .collect();
    let &[illusion, other] = images.as_slice() else {
        panic!("Disruption should create two controllable images, got {images:?}");
    };
    for idle in [caster, other] {
        scenario.cheat(
            0,
            Cheat::Stun {
                target: Target::Unit(idle),
                ticks: 3 * SECOND,
            },
        );
    }
    scenario.place(1, ARENA + Vec2::from_ints(240, 0));
    assert!(!has_effect(scenario.hero(1), EffectId::SHADOW_DEMON_MENACE));
    let victim = scenario.views[0].players[1]
        .unit
        .expect("Bane is visible to the images");
    scenario.order_for(
        0,
        Some(illusion),
        Order::Attack {
            target: Target::Unit(victim),
        },
    );
    let landed = |scenario: &Match| {
        scenario.streams[0].iter().any(|event| {
            matches!(event, EventKind::Damaged { source: Some(source), target, amount, .. }
            if *source == illusion && *target == victim && *amount > 0)
        })
    };
    for _ in 0..(3 * SECOND) {
        if landed(&scenario) {
            break;
        }
        scenario.advance(1);
    }
    assert!(
        landed(&scenario),
        "the Disruption image should land an attack on the ranged Bane, got combat events {:?}",
        scenario.streams[0]
            .iter()
            .filter(|event| matches!(
                event,
                EventKind::AttackLaunched { .. }
                    | EventKind::Damaged { .. }
                    | EventKind::Missed { .. }
            ))
            .collect::<Vec<_>>()
    );
    let menace = scenario
        .hero(1)
        .effects
        .iter()
        .find(|held| held.id == EffectId::SHADOW_DEMON_MENACE)
        .and_then(|held| held.stacks);
    assert_eq!(
        menace,
        Some(1),
        "the first Disruption illusion hit should apply one Menace stack, got {menace:?}"
    );
}

#[test]
fn lethal_brain_sap_is_reported_as_damage_live_and_in_the_victims_team_replay() {
    let mut scenario = Match::start(HeroId::BANE, HeroId::AXE, true);
    scenario.learn(0, AbilityId::BRAIN_SAP);
    scenario.cheat(
        1,
        Cheat::SetPools {
            health: 1,
            mana: 100,
        },
    );
    let live_axe = scenario.hero(1).id;
    scenario.cast(0, AbilityId::BRAIN_SAP, scenario.target(0, 1));
    scenario.advance(15);
    assert_eq!(
        scenario.views[1].players[1].deaths, 1,
        "Brain Sap killed Axe"
    );

    let damage_to = |event: &EventKind, axe| match event {
        EventKind::Damaged {
            target,
            kind: DamageKind::Pure,
            amount,
            inflictor: Some(Inflictor::Ability(AbilityId::BRAIN_SAP)),
            ..
        } if Some(*target) == axe && *amount > 0 => Some(*amount),
        _ => None,
    };
    let live: Vec<_> = scenario.streams[1]
        .iter()
        .filter_map(|event| damage_to(event, Some(live_axe)))
        .collect();
    assert_eq!(live.len(), 1, "Dire saw one lethal Brain Sap on its Axe");
    let records = scenario.game.take_records();
    assert!(
        records.iter().any(|record| {
            matches!(record, ReplayRecord::Msg(ServerMsg::Events { events, .. })
            if events.iter().any(|event| matches!(event, EventKind::Damaged {
                amount, inflictor: Some(Inflictor::Ability(AbilityId::BRAIN_SAP)), ..
            } if *amount > 0)))
        }),
        "full recording contains lethal Brain Sap damage"
    );
    let mut writer = ReplayWriter::buffered(None, false).expect("open replay writer");
    writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
        info: scenario.info,
    }));
    for record in &records {
        writer.record(record);
    }
    let (stats, buffers) = writer.finish_buffered();
    assert!(!stats.truncated);
    let mut player = ReplayPlayer::from_bytes(buffers.expect("buffered replay").replay);
    let mut projector = TeamProjector::new(Team::Dire);
    let mut replay = Vec::new();
    let mut replay_axe = None;
    for _ in 0..=scenario.game.tick() {
        for record in player.poll_played(Duration::ZERO) {
            match projector.project_record(&record) {
                Some(ServerMsg::Snapshot { view }) => {
                    replay_axe = view
                        .player(bota_proto::SlotId(1))
                        .and_then(|player| player.unit)
                        .or(replay_axe);
                }
                Some(ServerMsg::Events { events, .. }) => {
                    let death = events.iter().any(|event| matches!(event, EventKind::Died { unit, .. } if Some(*unit) == replay_axe));
                    if death {
                        replay.extend(
                            events
                                .iter()
                                .filter_map(|event| damage_to(event, replay_axe)),
                        );
                    }
                }
                _ => {}
            }
        }
        if player.finished() {
            break;
        }
        player.advance_ticks(1.0);
    }
    assert!(
        player.finished(),
        "fixture replay finishes, error {:?}",
        player.error()
    );
    assert_eq!(
        replay, live,
        "Dire team replay must retain the same lethal Brain Sap amount on the death tick"
    );
}

#[test]
fn spirit_bear_releases_lone_druid_with_full_pools_after_storage() {
    let mut scenario = lone_druid_with_bear();
    pass_scepter_to_bear(&mut scenario);
    scenario.advance(6 * SECOND + 1);
    scenario.learn(1, AbilityId::BRAIN_SAP);
    scenario.cheat(0, Cheat::SetPools { health: 1, mana: 1 });
    let druid = scenario.hero(0).id;
    let enemy_druid = scenario.target(1, 0);
    scenario.cast(1, AbilityId::BRAIN_SAP, enemy_druid);
    scenario.advance(SECOND);
    assert_eq!(
        scenario.views[0].players[0].deaths, 0,
        "storage preserves the seat"
    );
    assert!(
        scenario.views[1]
            .units
            .iter()
            .all(|unit| unit.hero != Some(HeroId::LONE_DRUID)),
        "an enemy does not see the stored body"
    );
    let bear = scenario.views[0]
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::CreepHero)
        .expect("Spirit Bear is still alive");
    let bear_id = bear.id;
    let summon = AbilityId::SPIRIT_BEAR_SUMMON_DRUID;
    let slot = bear
        .abilities
        .iter()
        .position(|ability| ability.id == summon)
        .expect("the Scepter grants Summon Lone Druid during storage");
    let mana_before = bear.mana;
    scenario.order_for(
        0,
        Some(bear_id),
        Order::Cast {
            slot: AbilitySlot(slot as u8),
            target: Target::None,
        },
    );
    // Build 6997 grants a 0.5 s cast after a 0.5 s storage lockout, restores
    // 100% of both pools, and charges the Spirit Bear 100 mana.
    scenario.advance(SECOND / 2);
    let restored = scenario.hero(0);
    assert_eq!(
        (restored.id, restored.hp, restored.mana),
        (druid, restored.max_hp, restored.max_mana)
    );
    let bear = scenario.views[0].unit(bear_id).expect("own Bear");
    assert_eq!(bear.mana, mana_before - 100);
    assert_eq!(
        bear.abilities
            .iter()
            .find(|ability| ability.id == summon)
            .expect("the Scepter ability remains on its cooldown")
            .cooldown_left,
        120 * SECOND
    );
}

#[test]
fn killing_the_bear_that_is_holding_lone_druids_spirit_credits_both_falls() {
    let mut scenario = lone_druid_with_bear();
    pass_scepter_to_bear(&mut scenario);
    scenario.advance(6 * SECOND + 1);
    scenario.learn(1, AbilityId::BRAIN_SAP);
    scenario.cheat(0, Cheat::SetPools { health: 1, mana: 1 });
    let druid = scenario.target(1, 0);
    scenario.cast(1, AbilityId::BRAIN_SAP, druid);
    scenario.advance(SECOND);
    assert_eq!(scenario.views[0].players[0].deaths, 0);
    let bear = scenario.views[1]
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::CreepHero)
        .expect("enemy sees the bear holding Lone Druid")
        .id;
    scenario.cheat(
        1,
        Cheat::Destroy {
            target: Target::Unit(bear),
        },
    );
    assert_eq!(scenario.views[0].players[0].deaths, 1);
    assert_eq!(scenario.views[1].players[1].kills, 1);
    assert!(scenario.views[1].unit(bear).is_none());
}
