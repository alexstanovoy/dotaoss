//! Gameplay reproductions against Dota 7.42a, build 6997.

mod common;

use std::collections::BTreeSet;

use bota_core::NeutralKind;
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, EffectId, EntityId, EventKind, Fixed, FrameReader,
    HeroId, Inflictor, ItemId, ModifierSpec, Order, OutgoingOrder, RejectReason, ReplayRecord,
    ServerMsg, SlotId, StatusFlags, Target, Team, UnitKind, UnitView, Vec2, WorldView,
    encode_frame_to_vec,
};
use bota_server::{
    game::{Entity, OrderDelay, wire_id},
    local::LocalMatch,
};

const ARENA: Vec2 = Vec2::from_ints(8_000, 5_000);

struct Match {
    game: LocalMatch,
    views: Vec<WorldView>,
    events: [Vec<EventKind>; 2],
}

impl Match {
    fn duel(first: HeroId, second: HeroId) -> Self {
        let mut config = common::match_config(bota_core::DOTA_ID, &[Team::Radiant, Team::Dire]);
        config.picks[0].hero = first;
        config.picks[1].hero = second;
        config.immortal_heroes = false;
        config.immortal_structures = false;
        let (game, streams) =
            LocalMatch::new_recorded(&config, &[OrderDelay::NONE; 2]).expect("start local match");
        let mut scenario = Self {
            game,
            views: Vec::new(),
            events: [Vec::new(), Vec::new()],
        };
        assert!(scenario.record(streams).is_empty());
        scenario
    }

    fn record(&mut self, streams: Vec<Vec<ServerMsg>>) -> Vec<RejectReason> {
        let mut rejects = Vec::new();
        for (seat, stream) in streams.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } if seat == self.views.len() => {
                        self.views.push(view);
                    }
                    ServerMsg::Snapshot { view } => self.views[seat] = view,
                    ServerMsg::Events { events, .. } => self.events[seat].extend(events),
                    ServerMsg::OrderRejected { reason, .. } => rejects.push(reason),
                    _ => {}
                }
            }
        }
        rejects
    }

    fn send(&mut self, seat: usize, unit: Option<EntityId>, order: Order) -> Vec<RejectReason> {
        let tick = self.game.tick();
        let outgoing = [OutgoingOrder {
            seq: tick + 1,
            seen: tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders: [&[OutgoingOrder]; 2] = [&[], &[]];
        orders[seat] = &outgoing;
        let streams = self.game.step(&orders).expect("order tick");
        self.record(streams)
    }

    fn order(&mut self, seat: usize, order: Order) {
        let rejects = self.send(seat, None, order);
        assert!(
            rejects.is_empty(),
            "seat {seat} rejected {order:?}: {rejects:?}"
        );
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn wait(&mut self, ticks: u32) {
        for _ in 0..ticks {
            let streams = self.game.step(&[&[], &[]]).expect("idle tick");
            let rejects = self.record(streams);
            assert!(rejects.is_empty(), "deferred order rejection: {rejects:?}");
        }
    }

    fn hero(&self, seat: usize) -> &UnitView {
        let view = &self.views[seat];
        view.unit(view.players[seat].unit.expect("seat hero handle"))
            .expect("own hero visible")
    }

    fn hero_handle(&self, seat: usize, target: usize) -> EntityId {
        self.game
            .handle_of(seat, self.game.hero_of(target).expect("seat hero"))
            .expect("hero visible to issuing seat")
    }

    fn skill_slot(&self, seat: usize, ability: AbilityId) -> AbilitySlot {
        let index = self
            .hero(seat)
            .abilities
            .iter()
            .position(|skill| skill.id == ability)
            .unwrap_or_else(|| panic!("seat {seat} lacks {ability:?}"));
        AbilitySlot(u8::try_from(index).expect("ability slot"))
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        let slot = self.skill_slot(seat, ability);
        self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
        assert_eq!(
            self.hero(seat).abilities[usize::from(slot.0)].level,
            Some(1)
        );
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.skill_slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
    }

    fn neutral(&self, wanted: NeutralKind) -> (Entity, Vec2) {
        let world = self.game.world();
        world
            .neutral
            .iter()
            .find_map(|(creep, &kind)| {
                (kind == wanted).then(|| {
                    (
                        creep,
                        world.transform.get(creep).expect("neutral position").pos,
                    )
                })
            })
            .unwrap_or_else(|| panic!("a camp with {wanted:?} spawned"))
    }

    fn handle(&self, seat: usize, entity: Entity) -> EntityId {
        self.game.handle_of(seat, entity).expect("visible unit")
    }

    fn replay_death(&mut self, team: Team, raw_victim: EntityId) -> Option<EventKind> {
        let mut reader = FrameReader::new();
        for record in self.game.take_records() {
            reader.push(&encode_frame_to_vec(&record).expect("encode recorded frame"));
        }
        let mut projector = bota_replay::project::TeamProjector::new(team);
        while let Some(record) = reader
            .next_message::<ReplayRecord>()
            .expect("decode replay frame")
        {
            let ReplayRecord::Msg(message) = record else {
                continue;
            };
            let Some(ServerMsg::Events { events, .. }) = projector.project_msg(&message) else {
                continue;
            };
            let victim = projector.remapped_id(raw_victim);
            if let Some(death) = events.into_iter().find(|event| {
                matches!(
                    event,
                    EventKind::Died { unit, .. } if Some(*unit) == victim
                )
            }) {
                return Some(death);
            }
        }
        None
    }
}

fn lich_with_ice_spire(ability: AbilityId) -> (Match, EntityId, EntityId) {
    let mut scenario = Match::duel(HeroId::LICH, HeroId::DROW_RANGER);
    scenario.cheat(0, Cheat::CreepSpawning { on: false });
    scenario.cheat(0, Cheat::Teleport { at: ARENA });
    scenario.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(540, 0),
        },
    );
    scenario.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    scenario.learn(0, ability);
    scenario.wait(bota_core::rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    scenario.cast(
        0,
        AbilityId::ICE_SPIRE,
        Target::Pos(ARENA + Vec2::from_ints(320, 0)),
    );
    scenario.wait(24);
    let spire = scenario.views[0]
        .units
        .iter()
        .find(|unit| {
            unit.effects
                .iter()
                .any(|effect| effect.id == EffectId::LICH_ICE_SPIRE)
        })
        .expect("Lich summoned an Ice Spire");
    let own_id = spire.id;
    let entity = scenario
        .game
        .entity_named(0, own_id)
        .expect("Ice Spire entity");
    let enemy_id = scenario
        .game
        .handle_of(1, entity)
        .expect("Drow sees Ice Spire");
    (scenario, own_id, enemy_id)
}

fn spire_health(scenario: &Match, spire: EntityId) -> Fixed {
    scenario.views[0]
        .unit(spire)
        .expect("Ice Spire still stands")
        .hit_health
        .expect("Ice Spire has hit-count health")
}

fn destroy_spire_with_attacks(scenario: &mut Match, spire: EntityId, enemy_spire: EntityId) {
    scenario.order(
        1,
        Order::Attack {
            target: Target::Unit(enemy_spire),
        },
    );
    for _ in 0..260 {
        if scenario.views[0].unit(spire).is_none() {
            break;
        }
        scenario.wait(1);
    }
    assert!(
        scenario.views[0].unit(spire).is_none(),
        "setup: Drow destroyed the spire before expiry"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn lich_frost_shield_pulse_restores_one_ice_spire_pip() {
    let (mut scenario, spire, enemy_spire) = lich_with_ice_spire(AbilityId::FROST_SHIELD);
    let full = spire_health(&scenario, spire);
    scenario.order(
        1,
        Order::Attack {
            target: Target::Unit(enemy_spire),
        },
    );
    for _ in 0..70 {
        if spire_health(&scenario, spire) < full {
            break;
        }
        scenario.wait(1);
    }
    scenario.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    let damaged = spire_health(&scenario, spire);
    assert_eq!(
        damaged,
        full - Fixed::from_int(4),
        "setup: Drow removed one four-quarter pip"
    );
    scenario.cast(0, AbilityId::FROST_SHIELD, Target::Unit(spire));
    scenario.wait(55);
    assert!(
        scenario.views[0]
            .unit(spire)
            .expect("Ice Spire")
            .effects
            .iter()
            .any(|effect| { effect.id == EffectId::LICH_FROST_SHIELD }),
        "setup: the Ice Spire has Frost Shield"
    );
    assert_eq!(
        spire_health(&scenario, spire),
        full,
        "the first Frost Shield pulse must restore the Ice Spire's missing pip"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn lich_chain_frost_bounce_costs_ice_spire_one_pip() {
    let (mut scenario, spire, _) = lich_with_ice_spire(AbilityId::CHAIN_FROST);
    let full = spire_health(&scenario, spire);
    let at = scenario.views[0].unit(spire).expect("Ice Spire").pos;
    let drow = scenario.hero_handle(0, 1);
    scenario.cast(0, AbilityId::CHAIN_FROST, Target::Unit(drow));
    let landed_on_spire = |scenario: &Match| {
        scenario.events[0].iter().any(|event| matches!(
            event,
            EventKind::Landed { at: impact, inflictor: Inflictor::Ability(AbilityId::CHAIN_FROST), .. }
                if *impact == at
        ))
    };
    for _ in 0..75 {
        if landed_on_spire(&scenario) {
            break;
        }
        scenario.wait(1);
    }
    assert!(
        landed_on_spire(&scenario),
        "setup: Chain Frost bounced from Drow to Ice Spire"
    );
    assert_eq!(
        spire_health(&scenario, spire),
        full - Fixed::from_int(4),
        "the Chain Frost bounce must take one Ice Spire pip"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn lich_ice_spire_casts_frost_blast_when_destroyed_by_attacks() {
    let (mut scenario, spire, enemy_spire) = lich_with_ice_spire(AbilityId::FROST_BLAST);
    // Inside Frost Blast's 200 radius (KV `radius`): 150 from the spire at +320.
    scenario.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(470, 0),
        },
    );
    let drow = scenario.hero(1).id;
    destroy_spire_with_attacks(&mut scenario, spire, enemy_spire);
    scenario.wait(2);
    let hits = scenario.events[1].iter().filter(|event| matches!(
        event,
        EventKind::Damaged { target, inflictor: Some(Inflictor::Ability(AbilityId::FROST_BLAST)), .. }
            if *target == drow
    )).count();
    assert_eq!(
        hits, 1,
        "destroyed Ice Spire must hit the nearby Drow with one Frost Blast"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn lich_ice_spire_pays_twenty_unreliable_gold_to_its_killer() {
    let (mut scenario, spire, enemy_spire) = lich_with_ice_spire(AbilityId::FROST_BLAST);
    let unreliable = |scenario: &Match| {
        let player = &scenario.views[1].players[1];
        player.gold.expect("own gold") - player.reliable_gold.expect("own reliable gold")
    };
    let before = unreliable(&scenario);
    destroy_spire_with_attacks(&mut scenario, spire, enemy_spire);
    assert_eq!(
        unreliable(&scenario) - before,
        20,
        "Drow's last hit on an Ice Spire must pay 20 unreliable gold"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn astral_spirit_moves_at_elder_titans_speed_with_wind_lace() {
    let spirit_speed = |with_lace| {
        let mut scenario = Match::duel(HeroId::ELDER_TITAN, HeroId::AXE);
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        scenario.cheat(0, Cheat::Teleport { at: ARENA });
        scenario.learn(0, AbilityId::ANCESTRAL_SPIRIT);
        if with_lace {
            let lace = ItemId::WIND_LACE;
            scenario.cheat(0, Cheat::Item { item: lace });
            assert!(
                scenario
                    .hero(0)
                    .items
                    .iter()
                    .flatten()
                    .any(|item| item.id == lace)
            );
        }
        scenario.cast(
            0,
            AbilityId::ANCESTRAL_SPIRIT,
            Target::Pos(ARENA + Vec2::from_ints(250, 0)),
        );
        let owner = scenario.hero(0).move_speed;
        scenario.wait(25);
        let spirit = scenario.views[0]
            .units
            .iter()
            .find(|unit| {
                unit.owner == Some(SlotId(0))
                    && unit.kind != UnitKind::Hero
                    && unit.kind != UnitKind::Courier
            })
            .expect("Elder Titan summoned a spirit")
            .move_speed;
        (owner, spirit)
    };
    // Rule (7.41d fix; build 6997 client: 305 plain, 320 with Wind Lace): the spirit moves at
    // Elder Titan's own movement speed at the cast, Wind Lace's +15 included.
    for lace in [false, true] {
        let (owner, spirit) = spirit_speed(lace);
        assert_eq!(
            spirit, owner,
            "Astral Spirit must move at Elder Titan's speed (Wind Lace {lace})"
        );
    }
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn chen_can_unsummon_his_out_of_range_kobold_soldier() {
    let mut scenario = Match::duel(HeroId::CHEN, HeroId::AXE);
    let fountain = scenario.hero(0).pos;
    scenario.cheat(0, Cheat::CreepSpawning { on: false });
    scenario.cheat(0, Cheat::SpawnNeutrals);
    scenario.learn(0, AbilityId::HOLY_PERSUASION);
    let (creep, home) = scenario.neutral(NeutralKind::KoboldTunneler);
    scenario.cheat(
        0,
        Cheat::Teleport {
            at: home + Vec2::from_ints(0, 175),
        },
    );
    let kobold = scenario
        .game
        .handle_of(0, creep)
        .expect("Chen sees the Kobold Soldier");
    scenario.cast(0, AbilityId::HOLY_PERSUASION, Target::Unit(kobold));
    scenario.wait(30);
    let kobold = scenario
        .game
        .handle_of(0, creep)
        .expect("Chen sees the persuaded Kobold Soldier");
    assert_eq!(
        scenario.views[0]
            .unit(kobold)
            .expect("persuaded Kobold")
            .owner,
        Some(SlotId(0))
    );
    let relocation = scenario.send(
        0,
        Some(kobold),
        Order::Cheat {
            cheat: Cheat::Teleport { at: ARENA },
        },
    );
    assert!(
        relocation.is_empty(),
        "setup: the persuaded Kobold can leave the camp: {relocation:?}"
    );
    scenario.cheat(0, Cheat::Teleport { at: fountain });
    let damage_check_start = scenario.events[0].len();
    scenario.wait(100);
    scenario.cheat(
        0,
        Cheat::RefreshHero {
            spells: true,
            health: true,
        },
    );
    let kobold_pos = scenario.views[0]
        .unit(kobold)
        .expect("persuaded Kobold")
        .pos;
    assert!(
        !scenario
            .hero(0)
            .pos
            .within(kobold_pos, Fixed::from_int(1_000)),
        "setup: Chen is beyond ordinary Persuasion range"
    );
    assert!(
        !scenario.events[0][damage_check_start..]
            .iter()
            .any(|event| matches!(event, EventKind::Damaged { target, .. } if *target == kobold)),
        "setup: the Kobold took no damage during the three-second lockout"
    );

    let slot = scenario.skill_slot(0, AbilityId::HOLY_PERSUASION);
    let rejected = scenario.send(
        0,
        None,
        Order::Cast {
            slot,
            target: Target::Unit(kobold),
        },
    );
    scenario.wait(25);
    let still_summoned = scenario.views[0].unit(kobold).is_some();
    assert!(
        !still_summoned,
        "Holy Persuasion must unsummon Chen's remote Kobold Soldier after the damage lockout; expected absent, got present, order rejections {rejected:?}"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn chen_refills_a_dark_troll_summoners_mana_when_persuading_it() {
    let mut scenario = Match::duel(HeroId::CHEN, HeroId::AXE);
    scenario.cheat(0, Cheat::CreepSpawning { on: false });
    scenario.cheat(0, Cheat::StartGame);
    scenario.cheat(0, Cheat::SpawnNeutrals);
    scenario.cheat(0, Cheat::Levels { count: 8 });
    let persuasion = scenario.skill_slot(0, AbilityId::HOLY_PERSUASION);
    for _ in 0..4 {
        scenario.cheat(0, Cheat::LearnAbility { slot: persuasion.0 });
    }
    let (creep, home) = scenario.neutral(NeutralKind::DarkTrollWarlord);
    scenario.cheat(
        0,
        Cheat::Teleport {
            at: home + Vec2::from_ints(0, 155),
        },
    );
    let troll = scenario.handle(0, creep);
    scenario.cheat(
        0,
        Cheat::Damage {
            target: Target::Unit(troll),
            amount: 600,
            kind: DamageKind::Pure,
        },
    );
    let mana_spent = |scenario: &Match| {
        scenario.views[0]
            .unit(troll)
            .is_some_and(|unit| unit.max_mana - unit.mana >= 30)
    };
    for _ in 0..65 {
        if mana_spent(&scenario) {
            break;
        }
        scenario.wait(1);
    }
    assert!(
        mana_spent(&scenario),
        "setup: Dark Troll Summoner cast Raise Dead"
    );
    scenario.cast(0, AbilityId::HOLY_PERSUASION, Target::Unit(troll));
    scenario.wait(20);
    let converted = scenario.views[0]
        .unit(troll)
        .expect("converted Dark Troll Summoner");
    assert_eq!(
        converted.owner,
        Some(SlotId(0)),
        "setup: Chen persuaded the Summoner"
    );
    assert_eq!(
        converted.mana, converted.max_mana,
        "Holy Persuasion must restore the Dark Troll Summoner's spent mana"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn muerta_gunslinger_uses_the_nearby_tower_as_its_secondary_target() {
    let mut scenario = Match::duel(HeroId::MUERTA, HeroId::AXE);
    scenario.cheat(0, Cheat::CreepSpawning { on: false });
    let tower = scenario.views[1]
        .units
        .iter()
        .filter(|unit| unit.kind == UnitKind::Tower && unit.team == Team::Dire)
        .min_by_key(|unit| unit.pos.distance_squared(Vec2::from_ints(8192, 8192)))
        .expect("Dire mid tower");
    let at = tower.pos;
    let tower_body = scenario.game.entity_named(1, tower.id).expect("tower body");
    scenario.cheat(
        0,
        Cheat::Teleport {
            at: at + Vec2::from_ints(-300, -260),
        },
    );
    scenario.cheat(
        1,
        Cheat::Teleport {
            at: at + Vec2::from_ints(-185, -145),
        },
    );
    scenario.cheat(0, Cheat::Invulnerable { on: true });
    scenario.cheat(
        1,
        Cheat::ApplyModifier {
            target: Target::None,
            spec: ModifierSpec {
                max_hp: 40_000,
                ..ModifierSpec::NOMINAL
            },
            ticks: 900,
        },
    );
    scenario.cheat(
        1,
        Cheat::RefreshHero {
            spells: false,
            health: true,
        },
    );
    let skill = scenario.skill_slot(0, AbilityId::GUNSLINGER);
    for _ in 0..4 {
        scenario.cheat(0, Cheat::LearnAbility { slot: skill.0 });
    }
    scenario.wait(bota_core::rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    let tower = scenario.handle(0, tower_body);
    let building = scenario.views[0].unit(tower).expect("visible Dire tower");
    assert_eq!(
        building.statuses.bits & StatusFlags::INVULNERABLE,
        0,
        "setup: the nearby tower is attackable"
    );
    assert!(
        scenario
            .hero(0)
            .pos
            .within(building.pos, scenario.hero(0).attack_range),
        "setup: the tower is within Muerta's normal attack range"
    );
    let muerta = scenario.hero(0).id;
    let axe = scenario.hero_handle(0, 1);
    scenario.order(
        0,
        Order::Attack {
            target: Target::Unit(axe),
        },
    );
    let mut seen_shots = BTreeSet::new();
    let mut tower_shots = 0;
    for _ in 0..450 {
        for shot in &scenario.views[0].projectiles {
            if shot.source == Some(muerta)
                && seen_shots.insert(shot.id)
                && shot.target == Some(tower)
            {
                tower_shots += 1;
            }
        }
        scenario.wait(1);
    }
    let swings = scenario.events[0].iter().filter(|event| matches!(
        event,
        EventKind::AttackLaunched { attacker, target: Some(target) } if *attacker == muerta && *target == axe
    )).count();
    assert!(
        swings > 0 && seen_shots.len() > swings,
        "setup: a Gunslinger shot launched during the attacks; {} missiles over {swings} swings",
        seen_shots.len()
    );
    assert!(
        tower_shots > 0,
        "Gunslinger must shoot the available Dire tower while Muerta attacks Axe; expected at least one tower shot, got {tower_shots}"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn muerta_gunslinger_snapshot_shows_enabled_then_disabled_after_toggle() {
    let mut scenario = Match::duel(HeroId::MUERTA, HeroId::AXE);
    scenario.learn(0, AbilityId::GUNSLINGER);
    let slot = scenario.skill_slot(0, AbilityId::GUNSLINGER);
    let shown_on = |scenario: &Match| scenario.hero(0).abilities[usize::from(slot.0)].on;
    let learned = shown_on(&scenario);
    scenario.cast(0, AbilityId::GUNSLINGER, Target::None);
    assert_eq!(
        [learned, shown_on(&scenario)],
        [true, false],
        "Gunslinger's owning snapshot must show on at learn and off after toggling"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn team_replay_keeps_public_kill_credit_for_an_unseen_hero() {
    let mut scenario = Match::duel(HeroId::ZEUS, HeroId::AXE);
    scenario.cheat(0, Cheat::CreepSpawning { on: false });
    scenario.cheat(1, Cheat::Teleport { at: ARENA });
    scenario.learn(0, AbilityId::THUNDERGODS_WRATH);
    scenario.wait(bota_core::rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
    scenario.cheat(
        1,
        Cheat::SetPools {
            health: 10,
            mana: 100,
        },
    );
    assert_eq!(
        scenario.views[1].players[0].unit, None,
        "setup: Zeus is in the fog"
    );
    let axe = scenario.hero(1).id;
    scenario.cast(0, AbilityId::THUNDERGODS_WRATH, Target::None);
    scenario.wait(40);
    let live = scenario.events[1]
        .iter()
        .find_map(|event| match event {
            EventKind::Died {
                unit,
                killer,
                bounty,
                ..
            } if *unit == axe => Some((killer.is_some(), *bounty)),
            _ => None,
        })
        .expect("setup: Dire received Axe's death");
    assert!(
        live.0 && live.1.is_some_and(|gold| gold > 0),
        "setup: live kill feed names the killer and pays a bounty"
    );

    let axe_raw = wire_id(scenario.game.hero_of(1).expect("Axe's persistent body"));
    let replay = scenario
        .replay_death(Team::Dire, axe_raw)
        .map(|event| match event {
            EventKind::Died { killer, bounty, .. } => (killer.is_some(), bounty),
            _ => unreachable!("only a death comes back from the reader"),
        });
    assert_eq!(
        replay,
        Some(live),
        "Dire replay kill feed must carry the same public killer and bounty as live"
    );
}

#[test]
#[ignore = "pv3 RED: un-ignored by its fix wave (w1204/pv3/FINAL_PLAN.md)"]
fn team_replay_announces_a_fogged_courier_killed_by_roshan() {
    let mut scenario = Match::duel(HeroId::LICH, HeroId::AXE);
    scenario.cheat(0, Cheat::CreepSpawning { on: false });
    scenario.cheat(0, Cheat::StartGame);
    let courier = scenario.views[0]
        .units
        .iter()
        .find(|unit| unit.kind == UnitKind::Courier && unit.owner == Some(SlotId(0)))
        .expect("Radiant courier")
        .id;
    let body = scenario
        .game
        .entity_named(0, courier)
        .expect("courier body");
    let rejects = scenario.send(
        0,
        Some(courier),
        Order::Cheat {
            cheat: Cheat::Teleport {
                at: bota_core::ROSHAN_DAY_PIT + Vec2::from_ints(100, 0),
            },
        },
    );
    assert!(
        rejects.is_empty(),
        "setup: courier can enter the pit: {rejects:?}"
    );
    assert!(
        scenario.game.handle_of(1, body).is_none(),
        "setup: Dire does not see the courier"
    );

    for _ in 0..180 {
        if scenario.views[0].players[0].courier_respawn_left.is_some() {
            break;
        }
        scenario.wait(1);
    }
    assert!(
        scenario.views[0].players[0].courier_respawn_left.is_some(),
        "setup: Roshan killed the courier"
    );
    assert!(
        scenario.events[1]
            .iter()
            .any(|event| matches!(event, EventKind::Died { .. })),
        "setup: live Dire received the only death in the match"
    );
    let replay = scenario.replay_death(Team::Dire, wire_id(body));
    assert!(
        replay.is_some(),
        "Dire replay must announce Roshan killing the fogged courier; expected a death event, got {replay:?}"
    );
}
