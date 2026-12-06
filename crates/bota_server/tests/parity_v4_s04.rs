//! Gameplay parity reproductions against Dota 7.42a, build 6997.

mod common;

use bota_core::{NeutralKind, hero_talent_keys, item_by_key, map_of};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, DamageKind, DemoUnit, EffectId, EntityId, EventKind, Fixed,
    HeroId, Inflictor, ItemId, ItemSlot, Order, OutgoingOrder, RejectReason, ServerMsg, SlotId,
    TalentSlot, Target, Team, UnitKind, UnitView, Vec2, WorldView,
};
use bota_server::{
    game::{Entity, OrderDelay},
    local::LocalMatch,
};

const ARENA: Vec2 = Vec2::from_ints(8_000, 5_000);

struct Match {
    game: LocalMatch,
    views: Vec<WorldView>,
    events: Vec<Vec<EventKind>>,
}

impl Match {
    fn setup(roster: &[(Team, HeroId)]) -> Self {
        Self::setup_on(bota_core::DOTA_ID, roster, None)
    }

    fn setup_on(
        map: bota_proto::MapId,
        roster: &[(Team, HeroId)],
        fixed_respawn: Option<u32>,
    ) -> Self {
        Self::setup_with_seed(map, roster, fixed_respawn, 1)
    }

    fn setup_with_seed(
        map: bota_proto::MapId,
        roster: &[(Team, HeroId)],
        fixed_respawn: Option<u32>,
        match_id: u64,
    ) -> Self {
        let teams: Vec<Team> = roster.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(map, &teams);
        config.match_id = match_id;
        config.master_key = [match_id as u8; 32];
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(roster) {
            pick.hero = hero;
        }
        config.immortal_heroes = false;
        config.immortal_structures = false;
        config.neutral_items = true;
        config.fixed_respawn_override = fixed_respawn;
        let delays = vec![OrderDelay::NONE; roster.len()];
        let (game, streams) =
            LocalMatch::new_recorded(&config, &delays).expect("start local match");
        let mut scenario = Self {
            game,
            views: Vec::new(),
            events: vec![Vec::new(); roster.len()],
        };
        assert!(scenario.record(streams).is_empty());
        scenario
    }

    fn duel_with_neutral(first: HeroId, second: HeroId, seat: usize, artifact: ItemId) -> Self {
        let roster = [(Team::Radiant, first), (Team::Dire, second)];
        for seed in 1..=200u64 {
            let mut m = Self::setup_with_seed(bota_core::DOTA_ID, &roster, None, seed);
            m.cheat(seat, Cheat::SetGameTime { seconds: 600 });
            m.cheat(seat, Cheat::Madstone { amount: 1000 });
            let offer = m.events[seat]
                .iter()
                .rev()
                .find_map(|event| match event {
                    EventKind::NeutralCrafting(offer) if offer.slot == SlotId(seat as u8) => {
                        Some(offer.clone())
                    }
                    _ => None,
                })
                .expect("neutral crafting offer");
            if let Some(chosen) = offer.artifacts.iter().position(|&item| item == artifact) {
                m.order(
                    seat,
                    Order::CraftNeutral {
                        artifact: chosen as u8,
                        enchantment: 0,
                    },
                );
                assert_eq!(
                    m.hero(seat)
                        .neutral
                        .expect("neutral artifact equipped")
                        .artifact,
                    artifact,
                    "failed to equip neutral artifact {artifact:?}"
                );
                return m;
            }
        }
        panic!("no match seed in 1..=200 offered Tier 1 artifact {artifact:?}");
    }

    fn duel(first: HeroId, second: HeroId) -> Self {
        Self::setup(&[(Team::Radiant, first), (Team::Dire, second)])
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
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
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

    fn order_unit(&mut self, seat: usize, unit: EntityId, order: Order) {
        let rejects = self.send(seat, Some(unit), order);
        assert!(
            rejects.is_empty(),
            "seat {seat} unit {unit:?} rejected {order:?}: {rejects:?}"
        );
    }

    fn cheat(&mut self, seat: usize, cheat: Cheat) {
        self.order(seat, Order::Cheat { cheat });
    }

    fn wait(&mut self, ticks: u32) {
        let idle: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let streams = self.game.step(&idle).expect("idle tick");
            let rejects = self.record(streams);
            assert!(rejects.is_empty(), "deferred order rejection: {rejects:?}");
        }
    }

    fn clear_events(&mut self) {
        for log in &mut self.events {
            log.clear();
        }
    }

    fn hero(&self, seat: usize) -> &UnitView {
        let view = &self.views[seat];
        view.unit(view.players[seat].unit.expect("seat hero handle"))
            .expect("own hero visible")
    }

    fn hero_handle(&self, viewer: usize, target_seat: usize) -> EntityId {
        self.game
            .handle_of(viewer, self.game.hero_of(target_seat).expect("seat hero"))
            .expect("hero visible to viewer")
    }

    fn handle(&self, seat: usize, entity: Entity) -> EntityId {
        self.game.handle_of(seat, entity).expect("visible unit")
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

    fn item_slot(&self, seat: usize, item: ItemId) -> ItemSlot {
        let index = self
            .hero(seat)
            .items
            .iter()
            .position(|held| held.is_some_and(|view| view.id == item))
            .unwrap_or_else(|| panic!("seat {seat} lacks item {item:?}"));
        ItemSlot(u8::try_from(index).expect("item slot"))
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        self.learn_to(seat, ability, 1);
    }

    fn learn_to(&mut self, seat: usize, ability: AbilityId, target_level: u8) {
        for _ in 0..target_level {
            let cur = self
                .hero(seat)
                .abilities
                .iter()
                .find(|skill| skill.id == ability)
                .and_then(|skill| skill.level)
                .unwrap_or(0);
            if cur >= target_level {
                break;
            }
            // Re-read the current HUD slot each iteration: learning Rubick's Spell Steal at level 1
            // expands the stolen-spell HUD bar and shifts Spell Steal from slot 3 to slot 5.
            let slot = self.skill_slot(seat, ability);
            self.cheat(seat, Cheat::LearnAbility { slot: slot.0 });
        }
        assert_eq!(
            self.hero(seat)
                .abilities
                .iter()
                .find(|skill| skill.id == ability)
                .and_then(|skill| skill.level),
            Some(target_level),
            "seat {seat} failed to learn {ability:?} to level {target_level}"
        );
    }

    fn learn_talent_key(&mut self, seat: usize, key: &str) {
        let hero = self.hero(seat).hero.expect("hero id");
        let keys = hero_talent_keys(hero).expect("hero talent keys");
        let index = keys
            .iter()
            .position(|&candidate| candidate == key)
            .unwrap_or_else(|| panic!("hero {hero:?} has no talent {key}"));
        self.order(
            seat,
            Order::LearnTalent {
                talent: TalentSlot(u8::try_from(index).expect("talent slot")),
            },
        );
    }

    fn give_item(&mut self, seat: usize, item: ItemId) -> ItemSlot {
        self.cheat(seat, Cheat::Item { item });
        self.item_slot(seat, item)
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let slot = self.skill_slot(seat, ability);
        self.order(seat, Order::Cast { slot, target });
    }

    fn use_item(&mut self, seat: usize, item: ItemId, target: Target) {
        let slot = self.item_slot(seat, item);
        self.order(seat, Order::Use { slot, target });
    }

    fn has_effect(&self, seat: usize, effect: EffectId) -> bool {
        self.hero(seat).effects.iter().any(|e| e.id == effect)
    }

    fn damage_to(
        &self,
        viewer: usize,
        target: EntityId,
        inflictor: Option<Inflictor>,
    ) -> Vec<(i32, DamageKind)> {
        self.events[viewer]
            .iter()
            .filter_map(|ev| match *ev {
                EventKind::Damaged {
                    target: t,
                    amount,
                    kind,
                    inflictor: inf,
                    ..
                } if t == target && (inflictor.is_none() || inf == inflictor) => {
                    Some((amount, kind))
                }
                _ => None,
            })
            .collect()
    }
}

fn dist_units(a: Vec2, b: Vec2) -> i64 {
    bota_core::isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS
}

// =========================================================================
// Dark Seer
// =========================================================================

#[test]
fn dark_seer_shard_surge_trail_overlapping_zones_do_not_stack_dps() {
    let mut m = Match::duel(HeroId::DARK_SEER, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(200, 0),
        },
    );
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    m.learn(0, AbilityId::SURGE);
    m.clear_events();

    let self_handle = m.hero_handle(0, 0);
    m.cast(0, AbilityId::SURGE, Target::Unit(self_handle));
    m.order(
        0,
        Order::Move {
            target: Target::Pos(ARENA + Vec2::from_ints(520, 0)),
        },
    );
    let axe_handle = m.hero_handle(1, 1);
    let mut pulses: Vec<(u32, i32)> = Vec::new();
    for _ in 0..60 {
        m.clear_events();
        m.wait(1);
        for &(dmg, _) in &m.damage_to(1, axe_handle, Some(Inflictor::Ability(AbilityId::SURGE))) {
            pulses.push((m.game.tick(), dmg));
        }
    }
    let total: i32 = pulses.iter().map(|&(_, dmg)| dmg).sum();
    assert!(!pulses.is_empty(), "Shard Surge Trail must damage Axe");
    let spacing_ok = pulses.windows(2).all(|w| w[1].0 == w[0].0 + 15);
    // Dota 7.42a: Surge Trail deals 40 magic DPS in 0.5s (15t) pulses (15 post-25%-MR/pulse -> <= 60 in 2.0s).
    assert!(
        total <= 60 && spacing_ok,
        "overlapping Surge Trail zones must not stack DPS and must pulse every 15 ticks: got total={total} across {} hits ({pulses:?})",
        pulses.len()
    );
}

#[test]
fn dark_seer_vacuum_strong_dispel_stops_pull() {
    let mut m = Match::setup(&[
        (Team::Radiant, HeroId::DARK_SEER),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::ABADDON),
    ]);
    m.cheat(0, Cheat::AllVision { on: true });
    let center = ARENA + Vec2::from_ints(100, 0);
    let axe_start = ARENA + Vec2::from_ints(450, 0);
    // Keep Dark Seer 650u west of Axe (>600u acquisition, within L4 Vacuum's 600u cast range of `center`).
    m.cheat(
        0,
        Cheat::Teleport {
            at: ARENA - Vec2::from_ints(200, 0),
        },
    );
    m.cheat(1, Cheat::Teleport { at: axe_start });
    m.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    // Place Abaddon outside L4 Vacuum's 550u radius (650u from center) and inside Aphotic Shield's 550u cast range of Axe (300u).
    m.cheat(
        2,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(750, 0),
        },
    );
    m.order(
        2,
        Order::Move {
            target: Target::None,
        },
    );
    common::face_hero_toward_hero(&mut m.game, 2, 1);
    m.learn_to(0, AbilityId::VACUUM, 4); // 0.6s (18 ticks) pull, 250 dmg
    m.learn(2, AbilityId::APHOTIC_SHIELD); // strong dispel, 0.3s (9 ticks) cast point
    m.clear_events();

    m.cast(0, AbilityId::VACUUM, Target::Pos(center));
    let mut pulled = false;
    for _ in 0..20 {
        m.wait(1);
        if m.has_effect(1, EffectId::DARK_SEER_VACUUM) {
            pulled = true;
            break;
        }
    }
    assert!(pulled, "Vacuum must start pulling Axe");

    let axe_for_abaddon = m.hero_handle(2, 1);
    m.cast(2, AbilityId::APHOTIC_SHIELD, Target::Unit(axe_for_abaddon));
    m.wait(25);

    let axe_pos = m.hero(1).pos;
    let dist_to_center = dist_units(axe_pos, center);
    let vac_hits = m.damage_to(
        1,
        m.hero_handle(1, 1),
        Some(Inflictor::Ability(AbilityId::VACUUM)),
    );
    // Dota 7.42a: strong-dispelling Vacuum mid-pull halts the pull (damage still applies on removal).
    assert!(
        dist_to_center > 80 && !vac_hits.is_empty(),
        "strong-dispelling Vacuum mid-pull must halt pull and still deal Vacuum damage: dist_to_center={dist_to_center}, vac_hits={vac_hits:?}"
    );
}

// =========================================================================
// Dawnbreaker
// =========================================================================

#[test]
fn dawnbreaker_l10_celestial_hammer_ally_trail_grants_movespeed_not_heal() {
    let mut m = Match::setup(&[
        (Team::Radiant, HeroId::DAWNBREAKER),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::LION),
    ]);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::Levels { count: 9 });
    m.learn(0, AbilityId::CELESTIAL_HAMMER);
    m.learn_talent_key(
        0,
        "special_bonus_unique_dawnbreaker_celestial_hammer_targets_allies",
    );
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(250, 0),
        },
    );
    m.cheat(
        2,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(1500, 0),
        },
    );
    m.cheat(
        1,
        Cheat::Damage {
            target: Target::None,
            amount: 250,
            kind: DamageKind::Pure,
        },
    );
    let base_ms = m.hero(1).move_speed;
    let hp_before = m.hero(1).hp;
    m.clear_events();

    m.cast(
        0,
        AbilityId::CELESTIAL_HAMMER,
        Target::Pos(ARENA + Vec2::from_ints(600, 0)),
    );
    m.wait(20);
    m.cast(0, AbilityId::CONVERGE, Target::None);

    let mut max_ms = base_ms;
    for _ in 0..45 {
        m.wait(1);
        max_ms = max_ms.max(m.hero(1).move_speed);
    }
    let hammer_heals: i32 = m.events[1]
        .iter()
        .filter_map(|ev| match *ev {
            EventKind::Healed {
                amount, inflictor, ..
            } if inflictor == Some(Inflictor::Ability(AbilityId::CELESTIAL_HAMMER)) => Some(amount),
            _ => None,
        })
        .sum();
    let expected_ms = Fixed::from_ratio(base_ms.to_int() * 124, 100);
    assert!(
        (max_ms.raw - expected_ms.raw).abs() <= 1 && hammer_heals == 0,
        "L10 Celestial Hammer ally trail must grant exact +24% MS ({expected_ms:?}) and not heal: base_ms={base_ms:?}, max_ms={max_ms:?}, hammer_heals={hammer_heals}, hp_before={hp_before}, hp_after={}",
        m.hero(1).hp
    );
}

#[test]
fn dawnbreaker_starbreaker_cannot_be_cast_while_hammer_is_out() {
    let mut m = Match::duel(HeroId::DAWNBREAKER, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn(0, AbilityId::STARBREAKER);
    m.learn(0, AbilityId::CELESTIAL_HAMMER);
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(800, 0),
        },
    );

    m.cast(
        0,
        AbilityId::CELESTIAL_HAMMER,
        Target::Pos(ARENA + Vec2::from_ints(950, 0)),
    );
    m.wait(12); // Hammer is currently out.

    let q_slot = m.skill_slot(0, AbilityId::STARBREAKER);
    let _ = m.send(
        0,
        None,
        Order::Cast {
            slot: q_slot,
            target: Target::Pos(ARENA + Vec2::from_ints(200, 0)),
        },
    );
    m.wait(12);

    let q_cd = m.hero(0).abilities[usize::from(q_slot.0)].cooldown_left;
    assert!(
        !m.has_effect(0, EffectId::STARBREAKER_CASTER) && q_cd == 0,
        "Starbreaker must not be castable while Celestial Hammer is out (q_cd={q_cd})"
    );
}

#[test]
fn dawnbreaker_shard_starbreaker_blocks_celestial_hammer_during_combo() {
    let mut m = Match::duel(HeroId::DAWNBREAKER, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    m.learn(0, AbilityId::STARBREAKER);
    m.learn(0, AbilityId::CELESTIAL_HAMMER);
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(500, 0),
        },
    );

    m.cast(
        0,
        AbilityId::STARBREAKER,
        Target::Pos(ARENA + Vec2::from_ints(200, 0)),
    );
    m.wait(10);
    assert!(
        m.has_effect(0, EffectId::STARBREAKER_CASTER),
        "Shard Starbreaker must be active"
    );

    let w_slot = m.skill_slot(0, AbilityId::CELESTIAL_HAMMER);
    let _ = m.send(
        0,
        None,
        Order::Cast {
            slot: w_slot,
            target: Target::Pos(ARENA + Vec2::from_ints(500, 0)),
        },
    );
    m.wait(10);

    let w_cd = m.hero(0).abilities[usize::from(w_slot.0)].cooldown_left;
    assert_eq!(
        w_cd, 0,
        "Celestial Hammer must not be castable during Shard Starbreaker combo (w_cd={w_cd})"
    );
}

#[test]
fn dawnbreaker_shard_starbreaker_respects_215_movespeed_floor() {
    let mut m = Match::duel(HeroId::DAWNBREAKER, HeroId::AXE);
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    m.learn(0, AbilityId::STARBREAKER);
    m.cheat(0, Cheat::Teleport { at: ARENA });
    assert_eq!(
        m.hero(0).move_speed,
        Fixed::from_int(300),
        "bare Dawnbreaker base MS must be 300"
    );

    m.cast(
        0,
        AbilityId::STARBREAKER,
        Target::Pos(ARENA + Vec2::from_ints(200, 0)),
    );
    m.wait(10);
    assert!(
        m.has_effect(0, EffectId::STARBREAKER_CASTER),
        "Shard Starbreaker must be active"
    );
    let ms = m.hero(0).move_speed;
    assert_eq!(
        ms,
        Fixed::from_int(215),
        "Shard Starbreaker slows bare 300 MS Dawnbreaker down to exact 215 MS floor, got {ms:?}"
    );
}

#[test]
fn dawnbreaker_break_of_dawn_vision_bonus_decays_through_day() {
    let mut m = Match::duel(HeroId::DAWNBREAKER, HeroId::AXE);
    m.cheat(0, Cheat::SetGameTime { seconds: 5 });
    m.wait(2);
    let early_vision = m.hero(0).vision_radius.expect("own vision radius");
    assert!(
        early_vision > Fixed::from_int(1800),
        "Break of Dawn must grant bonus daytime vision near start of day (got {early_vision:?})"
    );

    // 4:30 into the 5:00 day -> only 10% of day remains, bonus vision should decay near +1.5% (~1827).
    m.cheat(0, Cheat::SetGameTime { seconds: 270 });
    m.wait(2);
    let late_vision = m.hero(0).vision_radius.expect("own vision radius");
    assert!(
        late_vision < early_vision - Fixed::from_int(150),
        "Break of Dawn vision bonus must decrease throughout the day: early={early_vision:?}, late={late_vision:?}"
    );
}

#[test]
fn dawnbreaker_solar_guardian_scepter_aura_follows_dawnbreaker_after_landing() {
    let mut m = Match::setup(&[
        (Team::Radiant, HeroId::DAWNBREAKER),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::LION),
    ]);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    m.learn(0, AbilityId::SOLAR_GUARDIAN);
    m.give_item(0, ItemId::BLINK_DAGGER);

    let land_spot = ARENA + Vec2::from_ints(1000, 0);
    let blink_spot = ARENA + Vec2::from_ints(1900, 0);
    let lion_spot = ARENA + Vec2::from_ints(2050, 0);
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(1, Cheat::Teleport { at: land_spot });
    m.cheat(2, Cheat::Teleport { at: lion_spot });

    m.cast(0, AbilityId::SOLAR_GUARDIAN, Target::Pos(land_spot));
    // Wait until Dawnbreaker lands near `land_spot` (Scepter: 1.0s channel + 3.5s airtime ≈ 135t).
    let mut landed = false;
    for _ in 0..200 {
        m.wait(1);
        if dist_units(m.hero(0).pos, land_spot) < 120
            && !m.has_effect(0, EffectId::SOLAR_GUARDIAN_AIR)
        {
            landed = true;
            break;
        }
    }
    assert!(landed, "Dawnbreaker must land from Solar Guardian");
    m.clear_events();

    // Immediately Blink 900u east next to Lion; Scepter aura must follow Dawnbreaker for 2s.
    m.use_item(0, ItemId::BLINK_DAGGER, Target::Pos(blink_spot));
    assert!(
        dist_units(m.hero(0).pos, lion_spot) < 300,
        "Dawnbreaker must have blinked next to Lion"
    );
    m.wait(60);

    let lion_hits = m.damage_to(
        2,
        m.hero_handle(2, 2),
        Some(Inflictor::Ability(AbilityId::SOLAR_GUARDIAN)),
    );
    assert!(
        !lion_hits.is_empty(),
        "Scepter Solar Guardian aura must follow Dawnbreaker for 2s after landing and damage Lion near her"
    );
}

#[test]
fn dawnbreaker_celestial_hammer_fire_trail_does_not_stack_overlapping_burn() {
    let mut m = Match::duel(HeroId::DAWNBREAKER, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn(0, AbilityId::CELESTIAL_HAMMER); // L1: 20 magic DPS for 2.5s (50 pre-MR -> 37.5 post-MR)
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(100, 0),
        },
    );

    m.cast(
        0,
        AbilityId::CELESTIAL_HAMMER,
        Target::Pos(ARENA + Vec2::from_ints(700, 0)),
    );
    m.wait(20);
    // Clear initial hammer impact damage so we measure ONLY the Fire Trail burn.
    m.clear_events();
    m.cast(0, AbilityId::CONVERGE, Target::None);
    let axe_handle = m.hero_handle(1, 1);
    let mut pulses: Vec<(u32, i32)> = Vec::new();
    for _ in 0..90 {
        m.clear_events();
        m.wait(1);
        for &(dmg, _) in &m.damage_to(
            1,
            axe_handle,
            Some(Inflictor::Ability(AbilityId::CELESTIAL_HAMMER)),
        ) {
            pulses.push((m.game.tick(), dmg));
        }
    }
    let total: i32 = pulses.iter().map(|&(_, dmg)| dmg).sum();
    assert!(
        !pulses.is_empty(),
        "Celestial Hammer Fire Trail must burn Axe"
    );
    let spacing_ok = pulses.windows(2).all(|w| w[1].0 == w[0].0 + 15);
    // Single non-stacking trail aura: 20 DPS * 2.5s * 0.75 MR = 37.5 in 0.5s (15t) pulses.
    assert!(
        total <= 45 && spacing_ok,
        "overlapping Celestial Hammer Fire Trail zones must not stack burn DPS and must pulse every 15 ticks: got total={total} across {} hits ({pulses:?})",
        pulses.len()
    );
}

#[test]
fn dawnbreaker_converge_movement_capped_at_celestial_hammer_cast_range() {
    let mut m = Match::duel(HeroId::DAWNBREAKER, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn(0, AbilityId::CELESTIAL_HAMMER); // L1 cast range = 700 (7.32+: 700/900/1100/1300)
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(1500, 0),
        },
    );

    m.cast(
        0,
        AbilityId::CELESTIAL_HAMMER,
        Target::Pos(ARENA + Vec2::from_ints(700, 0)),
    );
    m.wait(25); // Hammer landed at ARENA + 700.

    // Relocate Dawnbreaker 2400u west so she is 3100u away from the landed hammer (midpoint = 1550u > 700u L1 cast range).
    let far_west = ARENA - Vec2::from_ints(2400, 0);
    m.cheat(0, Cheat::Teleport { at: far_west });
    let before_converge = m.hero(0).pos;
    m.cast(0, AbilityId::CONVERGE, Target::None);
    m.wait(90);

    let traveled = dist_units(before_converge, m.hero(0).pos);
    assert!(
        traveled > 500,
        "Converge must pull Dawnbreaker toward the hammer (traveled {traveled}u)"
    );
    // Dota 7.42a: Converge caps Dawnbreaker's travel at Celestial Hammer's cast range (L1: 700u).
    assert!(
        (699..=701).contains(&traveled),
        "Converge movement distance must be capped at exact L1 Celestial Hammer cast range (700u), traveled {traveled}u"
    );
}

#[test]
fn dawnbreaker_starbreaker_applies_self_stun_recovery_after_final_smash() {
    let mut m = Match::duel(HeroId::DAWNBREAKER, HeroId::AXE);
    m.learn(0, AbilityId::STARBREAKER); // duration = 1.1s (33 ticks), self_stun_duration = 0.2s (6 ticks)
    m.cheat(0, Cheat::Teleport { at: ARENA });

    m.cast(
        0,
        AbilityId::STARBREAKER,
        Target::Pos(ARENA + Vec2::from_ints(200, 0)),
    );
    // Wait until STARBREAKER_CASTER begins, then wait until the final smash tick.
    let mut started = false;
    for _ in 0..15 {
        m.wait(1);
        if m.has_effect(0, EffectId::STARBREAKER_CASTER) {
            started = true;
            break;
        }
    }
    assert!(started, "Starbreaker must start");
    let mut ended_tick = None;
    for _ in 0..50 {
        m.wait(1);
        if !m.has_effect(0, EffectId::STARBREAKER_CASTER) {
            ended_tick = Some(m.game.tick());
            break;
        }
    }
    assert!(ended_tick.is_some(), "Starbreaker combo must end");

    // Immediately try to walk away on the tick after smash; 0.2s (6 ticks) recovery stun must prevent movement.
    let pos_at_smash = m.hero(0).pos;
    m.order(
        0,
        Order::Move {
            target: Target::Pos(pos_at_smash + Vec2::from_ints(600, 0)),
        },
    );
    m.wait(4);
    let moved_during_recovery = dist_units(pos_at_smash, m.hero(0).pos);
    assert_eq!(
        moved_during_recovery, 0,
        "Starbreaker must apply 0.2s (6t) self_stun_duration recovery after final smash, but Dawnbreaker moved {moved_during_recovery}u in 4 ticks"
    );
    // After the remaining recovery ticks elapse, Dawnbreaker regains control and moves.
    m.wait(6);
    m.order(
        0,
        Order::Move {
            target: Target::Pos(pos_at_smash + Vec2::from_ints(600, 0)),
        },
    );
    m.wait(6);
    let moved_after = dist_units(pos_at_smash, m.hero(0).pos);
    assert!(
        moved_after > 20,
        "Dawnbreaker must regain movement once the 6-tick self-stun expires (moved_after={moved_after}u)"
    );
}

// =========================================================================
// Lion
// =========================================================================

#[test]
fn lion_l25_aoe_hex_talent_allows_ground_target_cast() {
    let mut m = Match::duel(HeroId::LION, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::Levels { count: 24 });
    m.learn(0, AbilityId::HEX);
    m.learn_talent_key(0, "special_bonus_unique_lion_4");
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(300, 0),
        },
    );

    let hex_slot = m.skill_slot(0, AbilityId::HEX);
    let rejects = m.send(
        0,
        None,
        Order::Cast {
            slot: hex_slot,
            target: Target::Pos(ARENA + Vec2::from_ints(360, 0)),
        },
    );
    m.wait(10);
    assert!(
        rejects.is_empty() && m.has_effect(1, EffectId::LION_VOODOO),
        "L25 +250 AoE Hex talent must accept ground target (Target::Pos) and hex Axe within 250u: rejects={rejects:?}"
    );
}

#[test]
fn lion_mana_drain_rejects_zero_mana_melee_creeps() {
    let mut m = Match::duel(HeroId::LION, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn(0, AbilityId::MANA_DRAIN);
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(2000, 0),
        },
    );
    m.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: ARENA + Vec2::from_ints(250, 0),
        },
    );
    let melee_creep = m.views[0]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee && u.max_mana == 0)
        .expect("enemy 0-mana melee creep")
        .id;

    let slot = m.skill_slot(0, AbilityId::MANA_DRAIN);
    let _ = m.send(
        0,
        None,
        Order::Cast {
            slot,
            target: Target::Unit(melee_creep),
        },
    );
    m.wait(15);

    let cd = m.hero(0).abilities[usize::from(slot.0)].cooldown_left;
    let drained = m.views[0]
        .unit(melee_creep)
        .is_some_and(|u| u.effects.iter().any(|e| e.id == EffectId::LION_MANA_DRAIN));
    assert!(
        !drained && cd == 0,
        "Mana Drain must not target or channel on zero-max-mana creeps (drained={drained}, cd={cd})"
    );
}

// =========================================================================
// Medusa
// =========================================================================

#[test]
fn medusa_split_shot_reduces_primary_target_attack_damage() {
    // Use ranged target Lion so innate melee damage block does not confound single-hit damage.
    let mut m = Match::duel(HeroId::MEDUSA, HeroId::LION);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn(0, AbilityId::SPLIT_SHOT); // L1: damage_modifier = -50 (50% attack damage)
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(300, 0),
        },
    );
    let lion_for_medusa = m.hero_handle(0, 1);
    let lion_self = m.hero_handle(1, 1);

    // Measure 1 normal attack with Split Shot OFF.
    m.clear_events();
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(lion_for_medusa),
        },
    );
    let mut off_dmg = None;
    for _ in 0..45 {
        m.wait(1);
        let hits = m.damage_to(1, lion_self, None);
        if let Some(&(dmg, _)) = hits.first() {
            off_dmg = Some(dmg);
            break;
        }
    }
    let off_dmg = off_dmg.expect("baseline attack must land");
    m.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    m.wait(20);

    // Toggle Split Shot ON and measure 1 attack on primary target Lion.
    m.cast(0, AbilityId::SPLIT_SHOT, Target::None);
    assert!(
        m.has_effect(0, EffectId::MEDUSA_SPLIT_SHOT),
        "Split Shot must be active"
    );
    m.clear_events();
    m.order(
        0,
        Order::Attack {
            target: Target::Unit(lion_for_medusa),
        },
    );
    let mut on_dmg = None;
    for _ in 0..45 {
        m.wait(1);
        let hits = m.damage_to(1, lion_self, None);
        if let Some(&(dmg, _)) = hits.first() {
            on_dmg = Some(dmg);
            break;
        }
    }
    let on_dmg = on_dmg.expect("Split Shot attack must land");
    let expected = off_dmg / 2;
    assert!(
        (on_dmg - expected).abs() <= 4 && on_dmg * 100 <= off_dmg * 56,
        "L1 Split Shot must reduce primary target attack damage to 50% (~{expected}): off={off_dmg}, on={on_dmg}"
    );
}

#[test]
fn medusa_illusions_created_with_split_shot_active_inherit_split_shot() {
    let mut m = Match::duel(HeroId::MEDUSA, HeroId::AXE);
    m.learn(0, AbilityId::SPLIT_SHOT);
    m.give_item(0, ItemId::MANTA);
    m.cheat(0, Cheat::Teleport { at: ARENA });

    m.cast(0, AbilityId::SPLIT_SHOT, Target::None);
    assert!(
        m.has_effect(0, EffectId::MEDUSA_SPLIT_SHOT),
        "Split Shot must be active on Medusa before Manta"
    );
    m.use_item(0, ItemId::MANTA, Target::None);
    m.wait(10);

    let illusions: Vec<&UnitView> = m.views[0]
        .units
        .iter()
        .filter(|u| u.team == Team::Radiant && u.hero == Some(HeroId::MEDUSA) && u.is_illusion)
        .collect();
    assert_eq!(illusions.len(), 2, "Manta must spawn 2 Medusa illusions");
    assert!(
        illusions.iter().all(|ill| ill
            .effects
            .iter()
            .any(|e| e.id == EffectId::MEDUSA_SPLIT_SHOT)),
        "Split Shot Note1: illusions created while Split Shot is active must inherit Split Shot"
    );
}

#[test]
fn medusa_mystic_snake_projectile_speed_increases_per_jump() {
    let mut m = Match::setup(&[
        (Team::Radiant, HeroId::MEDUSA),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::LION),
        (Team::Dire, HeroId::ZEUS),
    ]);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn_to(0, AbilityId::MYSTIC_SNAKE, 4); // initial speed 800, +25% speed per jump, 0.25s jump delay
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(400, 0),
        },
    );
    m.cheat(
        2,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(800, 0),
        },
    );
    m.cheat(
        3,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(1200, 0),
        },
    );
    // Keep targets stationary at exact 400u intervals.
    for seat in 1..=3 {
        m.cheat(
            seat,
            Cheat::Stun {
                target: Target::None,
                ticks: 180,
            },
        );
    }
    m.clear_events();

    let axe_for_medusa = m.hero_handle(0, 1);
    m.cast(0, AbilityId::MYSTIC_SNAKE, Target::Unit(axe_for_medusa));

    let mut hit_ticks = [None; 3];
    for _ in 0..180 {
        m.wait(1);
        let tick = m.game.tick();
        for (i, slot) in hit_ticks.iter_mut().enumerate() {
            if slot.is_none() {
                let seat = i + 1;
                let h = m.hero_handle(seat, seat);
                if !m
                    .damage_to(seat, h, Some(Inflictor::Ability(AbilityId::MYSTIC_SNAKE)))
                    .is_empty()
                {
                    *slot = Some(tick);
                }
            }
        }
        if hit_ticks.iter().all(Option::is_some) {
            break;
        }
    }
    let [t0, t1, t2] = [
        hit_ticks[0].expect("Axe hit"),
        hit_ticks[1].expect("Lion hit"),
        hit_ticks[2].expect("Zeus hit"),
    ];
    let leg1 = t1 - t0;
    let leg2 = t2 - t1;
    // Equal 400u legs with 0.25s (~8t) jump delay:
    // leg1 = 800 * 1.25 = 1000 u/s (~12t travel + 8t delay = ~20t);
    // leg2 = 1000 * 1.25 = 1250 u/s (~10t travel + 8t delay = ~18t).
    assert!(
        leg2 < leg1 && (18..=22).contains(&leg1) && (15..=19).contains(&leg2),
        "Mystic Snake speed must increase by +25% per jump across equal 400u legs (1000 u/s -> 1250 u/s): leg1={leg1}t, leg2={leg2}t (t0={t0}, t1={t1}, t2={t2})"
    );
}

#[test]
fn medusa_gorgons_grasp_volleys_advance_forward_by_volley_spread() {
    let mut m = Match::duel(HeroId::MEDUSA, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn(0, AbilityId::GORGON_GRASP); // L1: radius 150, +50/volley, volley_spread_pct = 170%
    m.cheat(0, Cheat::Teleport { at: ARENA });
    // Target point is ARENA + (400, 0). Axe stands 400u past center along the cast line:
    // outside concentric volley 3 (r=250 around center), well inside forward-marching volley 2/3.
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(800, 0),
        },
    );
    // Keep Axe pinned at +800 so he does not auto-walk into the concentric +400 center.
    m.cheat(
        1,
        Cheat::Stun {
            target: Target::None,
            ticks: 120,
        },
    );
    m.clear_events();

    let start_tick = m.game.tick();
    m.cast(
        0,
        AbilityId::GORGON_GRASP,
        Target::Pos(ARENA + Vec2::from_ints(400, 0)),
    );
    let mut first_hit_elapsed = None;
    let mut rooted_by_grasp = false;
    for _ in 0..90 {
        m.wait(1);
        if first_hit_elapsed.is_none()
            && !m
                .damage_to(
                    1,
                    m.hero_handle(1, 1),
                    Some(Inflictor::Ability(AbilityId::GORGON_GRASP)),
                )
                .is_empty()
        {
            first_hit_elapsed = Some(m.game.tick() - start_tick);
        }
        if m.has_effect(1, EffectId::GORGON_GRASP_ROOT) {
            rooted_by_grasp = true;
        }
    }

    let elapsed = first_hit_elapsed.expect(
        "Gorgon's Grasp volleys must march forward in a line (volley_spread_pct = 170%) and hit Axe 400u beyond the initial center",
    );
    // Volley 0 lands at initial center (+400, r=150 -> misses +800); volley 2 lands after cast
    // point + delay + 2 * volley_interval (~50+ ticks) and reaches +800 via 170% volley spread.
    assert!(
        elapsed >= 35 && rooted_by_grasp,
        "Axe at +800u must be hit and rooted by a forward-advancing volley (elapsed={elapsed}t, rooted={rooted_by_grasp})"
    );
}

// =========================================================================
// Shadow Fiend
// =========================================================================

#[test]
fn shadow_fiend_l25_shadowraze_attack_damage_not_amplified_by_kaya_or_spell_rapier() {
    let mut m = Match::duel(HeroId::SHADOW_FIEND, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::Levels { count: 24 });
    m.learn_to(0, AbilityId::RAZE_NEAR, 4);
    m.learn_talent_key(0, "special_bonus_unique_nevermore_raze_procsattacks");
    // Kaya (+10% spell amp, 0 dmg for Agi SF) + Divine Rapier toggled to Spell Amp mode (+25% spell amp, 0 attack dmg).
    m.give_item(0, ItemId::KAYA);
    let rapier_slot = m.give_item(0, ItemId::RAPIER);
    m.order(
        0,
        Order::Use {
            slot: rapier_slot,
            target: Target::None,
        },
    );
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(200, 0),
        },
    );
    let sf_max_atk = m.hero(0).attack_damage_max;
    let axe_armor = m.hero(1).armor;
    let scale = 100 * i64::from(Fixed::ONE.raw);
    let armor_term = 6 * i64::from(axe_armor.raw).abs();
    let max_unamped_phys = if axe_armor.raw >= 0 {
        (i64::from(sf_max_atk) * scale / (scale + armor_term)) as i32 + 3
    } else {
        sf_max_atk + 3
    };
    m.clear_events();

    m.cast(0, AbilityId::RAZE_NEAR, Target::None);
    m.wait(25);

    let raze_hits = m.damage_to(
        1,
        m.hero_handle(1, 1),
        Some(Inflictor::Ability(AbilityId::RAZE_NEAR)),
    );
    let phys_hits: Vec<i32> = raze_hits
        .iter()
        .filter_map(|&(dmg, kind)| (kind == DamageKind::Physical).then_some(dmg))
        .collect();
    let magic_hits: Vec<i32> = raze_hits
        .iter()
        .filter_map(|&(dmg, kind)| (kind == DamageKind::Magical).then_some(dmg))
        .collect();
    assert!(
        !phys_hits.is_empty() && !magic_hits.is_empty(),
        "L25 Shadowraze must emit both Magical spell and Physical attack damage packets (got {raze_hits:?})"
    );
    // Rank 4 Shadowraze base 270 Magical amplified by +35% (Kaya 10% + Spell Rapier 25%) = 364.5 raw.
    let mr = m.hero(1).magic_resist;
    let expected_magic = 270 * 135 / 100 * (Fixed::ONE.raw - mr.raw) / Fixed::ONE.raw;
    assert!(
        (magic_hits[0] - expected_magic).abs() <= 5,
        "Shadowraze Magical packet must still receive +35% Spell Amp: got {}, expected ~{expected_magic}",
        magic_hits[0]
    );
    assert!(
        phys_hits[0] <= max_unamped_phys,
        "L25 Shadowraze physical attack damage must not be amplified by Spell Amp (+35%): got {}, max unamped expected <= {max_unamped_phys} (sf_max_atk={sf_max_atk}, axe_armor={axe_armor})",
        phys_hits[0]
    );
}

// =========================================================================
// Phantom Lancer
// =========================================================================

#[test]
fn phantom_lancer_phantom_rush_view_on_flag_matches_enabled_state() {
    let mut m = Match::duel(HeroId::PHANTOM_LANCER, HeroId::AXE);
    m.learn(0, AbilityId::PHANTOM_RUSH);
    let rush_slot = m.skill_slot(0, AbilityId::PHANTOM_RUSH);

    let initial_on = m.hero(0).abilities[usize::from(rush_slot.0)].on;
    m.cast(0, AbilityId::PHANTOM_RUSH, Target::None);
    let toggled_on = m.hero(0).abilities[usize::from(rush_slot.0)].on;

    assert_eq!(
        (initial_on, toggled_on),
        (true, false),
        "Phantom Rush is enabled by default (on=true) and disabled after toggling (on=false)"
    );
}

#[test]
fn phantom_lancer_illusory_armaments_not_disabled_by_break() {
    let mut m = Match::duel(HeroId::PHANTOM_LANCER, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn(0, AbilityId::SPIRIT_LANCE);
    m.give_item(1, ItemId::SILVER_EDGE);
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(120, 0),
        },
    );

    // Axe triggers Silver Edge backstab on PL to apply Break (`StatusFlags::BROKEN`).
    m.order(
        0,
        Order::Move {
            target: Target::None,
        },
    );
    m.order(
        1,
        Order::Move {
            target: Target::None,
        },
    );
    m.use_item(1, ItemId::SILVER_EDGE, Target::None);
    m.wait(15); // past 0.3s fade
    let pl_for_axe = m.hero_handle(1, 0);
    m.order(
        1,
        Order::Attack {
            target: Target::Unit(pl_for_axe),
        },
    );
    let mut broken = false;
    for _ in 0..35 {
        m.wait(1);
        if (m.hero(0).statuses.bits & bota_proto::StatusFlags::BROKEN) != 0 {
            broken = true;
            break;
        }
    }
    assert!(
        broken,
        "setup precondition: Silver Edge backstab must Break Phantom Lancer"
    );

    // Cast Spirit Lance while PL is Broken: Illusory Armaments lacks IsBreakable in 7.42a KV,
    // so the spawned Spirit Lance illusion must still receive `ILLUSORY_ARMAMENTS_BUFF`.
    let axe_for_pl = m.hero_handle(0, 1);
    m.cast(0, AbilityId::SPIRIT_LANCE, Target::Unit(axe_for_pl));
    m.wait(25);
    let illusions: Vec<&UnitView> = m.views[0]
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::PHANTOM_LANCER) && u.is_illusion
        })
        .collect();
    assert!(
        !illusions.is_empty(),
        "setup precondition: Spirit Lance must spawn a PL illusion"
    );
    let has_armaments = illusions.iter().any(|u| {
        u.effects
            .iter()
            .any(|e| e.id == EffectId::ILLUSORY_ARMAMENTS_BUFF)
    });
    assert!(
        has_armaments,
        "Illusory Armaments lacks IsBreakable in 7.42a KV, so illusions created while PL is Broken must still receive ILLUSORY_ARMAMENTS_BUFF"
    );
}

#[test]
fn phantom_lancer_scepter_phantom_rush_illusions_do_not_spawn_juxtapose() {
    let mut m = Match::duel(HeroId::PHANTOM_LANCER, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    m.learn_to(0, AbilityId::PHANTOM_RUSH, 4); // Scepter max range 1050 + 250 = 1300; travel threshold 600
    m.learn(0, AbilityId::JUXTAPOSE);
    m.give_item(0, ItemId::MANTA);
    m.cheat(0, Cheat::Teleport { at: ARENA });
    let axe_spot = ARENA + Vec2::from_ints(1050, 0);
    m.cheat(1, Cheat::Teleport { at: axe_spot });
    m.cheat(
        1,
        Cheat::Stun {
            target: Target::None,
            ticks: 120,
        },
    );

    m.use_item(0, ItemId::MANTA, Target::None);
    m.wait(10);
    // Move real PL far away so only the Manta illusion rushes.
    m.cheat(
        0,
        Cheat::Teleport {
            at: ARENA - Vec2::from_ints(2500, 0),
        },
    );
    let ill_id = m.views[0]
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::PHANTOM_LANCER) && u.is_illusion
        })
        .expect("Manta illusion")
        .id;
    let initial_ills = m.views[0]
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::PHANTOM_LANCER) && u.is_illusion
        })
        .count();
    let axe_for_pl = m.hero_handle(0, 1);

    // Order the single illusion to attack Axe 1050u away (> 600u Scepter spawn distance); cancel before melee swing.
    m.order_unit(
        0,
        ill_id,
        Order::Attack {
            target: Target::Unit(axe_for_pl),
        },
    );
    let mut rushed = false;
    let mut max_ills = initial_ills;
    for _ in 0..45 {
        m.wait(1);
        if let Some(u) = m.views[0].unit(ill_id) {
            if u.effects
                .iter()
                .any(|e| e.id == EffectId::PHANTOM_RUSH_BOOST)
            {
                rushed = true;
            }
            let cur_ills = m.views[0]
                .units
                .iter()
                .filter(|u| {
                    u.team == Team::Radiant
                        && u.hero == Some(HeroId::PHANTOM_LANCER)
                        && u.is_illusion
                })
                .count();
            max_ills = max_ills.max(cur_ills);
            if dist_units(u.pos, axe_spot) < 200 {
                break;
            }
        }
    }
    assert!(
        rushed,
        "setup precondition: PL illusion must trigger Phantom Rush across 1050u"
    );
    assert_eq!(
        max_ills, initial_ills,
        "Phantom Rush Scepter must not spawn Juxtapose illusions when an illusion rushes (before={initial_ills}, max={max_ills})"
    );
}

// =========================================================================
// Rubick
// =========================================================================

#[test]
fn rubick_spell_steal_can_steal_toggle_abilities_such_as_pulse_nova() {
    let mut m = Match::duel(HeroId::RUBICK, HeroId::LESHRAC);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(1, Cheat::Levels { count: 5 });
    m.learn(0, AbilityId::SPELL_STEAL);
    m.learn(1, AbilityId::PULSE_NOVA);
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(300, 0),
        },
    );

    m.cast(1, AbilityId::PULSE_NOVA, Target::None);
    assert!(
        m.has_effect(1, EffectId::LESHRAC_PULSE_NOVA),
        "Leshrac must toggle Pulse Nova on"
    );

    let leshrac_for_rubick = m.hero_handle(0, 1);
    m.cast(0, AbilityId::SPELL_STEAL, Target::Unit(leshrac_for_rubick));
    m.wait(30);

    let stole_pulse_nova = m
        .hero(0)
        .abilities
        .iter()
        .any(|ab| ab.id == AbilityId::PULSE_NOVA);
    assert!(
        stole_pulse_nova,
        "Rubick Spell Steal must be able to steal toggle abilities like Leshrac Pulse Nova"
    );
}

#[test]
fn rubick_l25_stolen_spell_amp_applies_to_stolen_shadowraze() {
    let run_stolen_raze = |with_l25: bool| -> i32 {
        let mut m = Match::duel(HeroId::RUBICK, HeroId::SHADOW_FIEND);
        m.cheat(0, Cheat::AllVision { on: true });
        m.cheat(0, Cheat::Levels { count: 24 });
        m.learn_to(0, AbilityId::SPELL_STEAL, 3);
        if with_l25 {
            m.learn_talent_key(0, "special_bonus_unique_rubick_5"); // +30% Spell Amp For Stolen Spells
        }
        m.learn_to(1, AbilityId::RAZE_NEAR, 4);
        m.cheat(0, Cheat::Teleport { at: ARENA });
        m.cheat(
            1,
            Cheat::Teleport {
                at: ARENA + Vec2::from_ints(200, 0),
            },
        );

        m.cast(1, AbilityId::RAZE_NEAR, Target::None);
        m.wait(25);
        let sf_for_rubick = m.hero_handle(0, 1);
        m.cast(0, AbilityId::SPELL_STEAL, Target::Unit(sf_for_rubick));
        m.wait(30);
        assert!(
            m.hero(0)
                .abilities
                .iter()
                .any(|ab| ab.id == AbilityId::RAZE_NEAR),
            "Rubick must have stolen Shadowraze"
        );
        // Face SF before casting stolen Shadowraze.
        m.order(
            0,
            Order::Move {
                target: Target::Pos(ARENA + Vec2::from_ints(15, 0)),
            },
        );
        m.wait(5);
        m.clear_events();
        m.cast(0, AbilityId::RAZE_NEAR, Target::None);
        m.wait(30);

        m.damage_to(
            1,
            m.hero_handle(1, 1),
            Some(Inflictor::Ability(AbilityId::RAZE_NEAR)),
        )
        .into_iter()
        .map(|(dmg, _)| dmg)
        .sum()
    };

    let base_dmg = run_stolen_raze(false);
    let boosted_dmg = run_stolen_raze(true);
    assert!(base_dmg > 0, "stolen Shadowraze must damage SF");
    let expected_boosted = base_dmg * 130 / 100;
    assert!(
        (boosted_dmg - expected_boosted).abs() <= 5,
        "Rubick L25 +30% Stolen Spell Amp must boost stolen Shadowraze by exact +30%: base={base_dmg}, expected~={expected_boosted}, boosted={boosted_dmg}"
    );
}

#[test]
fn rubick_spell_steal_uses_150ms_cast_point_for_non_normal_when_stolen_spells() {
    let mut m = Match::duel(HeroId::RUBICK, HeroId::SHADOW_FIEND);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn(0, AbilityId::SPELL_STEAL);
    m.learn(1, AbilityId::RAZE_NEAR); // 0.55s (17 ticks) cast point, NOT NORMAL_WHEN_STOLEN
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(200, 0),
        },
    );

    m.cast(1, AbilityId::RAZE_NEAR, Target::None);
    m.wait(25);
    let sf_for_rubick = m.hero_handle(0, 1);
    m.cast(0, AbilityId::SPELL_STEAL, Target::Unit(sf_for_rubick));
    m.wait(30);
    // Pre-face SF so turn time is 0.
    m.order(
        0,
        Order::Move {
            target: Target::Pos(ARENA + Vec2::from_ints(15, 0)),
        },
    );
    m.wait(5);
    m.clear_events();

    let start_tick = m.game.tick();
    m.cast(0, AbilityId::RAZE_NEAR, Target::None);
    let mut hit_tick = None;
    for _ in 0..30 {
        m.wait(1);
        if !m
            .damage_to(
                1,
                m.hero_handle(1, 1),
                Some(Inflictor::Ability(AbilityId::RAZE_NEAR)),
            )
            .is_empty()
        {
            hit_tick = Some(m.game.tick());
            break;
        }
    }
    let elapsed = hit_tick.expect("stolen Shadowraze must land") - start_tick;
    // Rubick's 0.15s stolen cast point = 5 ticks (not SF's 0.55s = 17 ticks).
    assert!(
        (4..=6).contains(&elapsed),
        "Rubick must cast stolen non-NORMAL_WHEN_STOLEN spells at 0.15s (5 ticks), took {elapsed} ticks"
    );
}

#[test]
fn rubick_stolen_celestial_hammer_exposes_usable_converge_companion() {
    let mut m = Match::duel(HeroId::RUBICK, HeroId::DAWNBREAKER);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn(0, AbilityId::SPELL_STEAL);
    m.learn(1, AbilityId::CELESTIAL_HAMMER);
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(400, 0),
        },
    );

    m.cast(
        1,
        AbilityId::CELESTIAL_HAMMER,
        Target::Pos(ARENA + Vec2::from_ints(900, 0)),
    );
    m.wait(15);
    let db_for_rubick = m.hero_handle(0, 1);
    m.cast(0, AbilityId::SPELL_STEAL, Target::Unit(db_for_rubick));
    m.wait(30);
    assert!(
        m.hero(0)
            .abilities
            .iter()
            .any(|ab| ab.id == AbilityId::CELESTIAL_HAMMER),
        "Rubick must steal Celestial Hammer"
    );

    m.cast(
        0,
        AbilityId::CELESTIAL_HAMMER,
        Target::Pos(ARENA + Vec2::from_ints(700, 0)),
    );
    m.wait(18);

    // Like Ethereal Jaunt / Return Chakram / Telekinesis Land, Converge must replace Celestial
    // Hammer in Rubick's primary stolen HUD slot (slot 3) while the stolen hammer is active.
    let stolen_slot_id = m.hero(0).abilities[3].id;
    assert_eq!(
        stolen_slot_id,
        AbilityId::CONVERGE,
        "Rubick's stolen HUD slot 3 must swap from Celestial Hammer to Converge while the hammer is out (got {stolen_slot_id:?})"
    );
}

// =========================================================================
// Spirit Breaker
// =========================================================================

#[test]
fn spirit_breaker_charge_primary_target_receives_charged_greater_bash_damage() {
    let mut m = Match::duel(HeroId::SPIRIT_BREAKER, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn_to(0, AbilityId::CHARGE_OF_DARKNESS, 4); // +425 bonus MS -> ~720 MS
    m.learn_to(0, AbilityId::GREATER_BASH, 4); // 40% MS magic damage -> 288 pre-MR (~216 post-MR)
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(1600, 0),
        },
    );
    m.clear_events();

    let axe_for_sb = m.hero_handle(0, 1);
    m.cast(0, AbilityId::CHARGE_OF_DARKNESS, Target::Unit(axe_for_sb));
    m.wait(120);

    let bash_dmg: i32 = m
        .damage_to(
            1,
            m.hero_handle(1, 1),
            Some(Inflictor::Ability(AbilityId::GREATER_BASH)),
        )
        .into_iter()
        .map(|(dmg, _)| dmg)
        .sum();
    // Charged (~720 MS): 720 * 0.40 * 0.75 = 216. Uncharged bug (~295 MS): 295 * 0.40 * 0.75 = 88.
    assert!(
        bash_dmg >= 190,
        "Charge of Darkness arrival must apply Greater Bash using charged speed (~216 post-MR), got {bash_dmg}"
    );
}

#[test]
fn spirit_breaker_planar_pocket_redirects_enemy_ally_spell() {
    let mut m = Match::setup(&[
        (Team::Radiant, HeroId::SPIRIT_BREAKER),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::DARK_SEER),
    ]);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    m.learn(0, AbilityId::PLANAR_POCKET);
    m.learn(2, AbilityId::SURGE);
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(300, 0),
        },
    );
    m.cheat(
        2,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(450, 0),
        },
    );

    let axe_for_sb = m.hero_handle(0, 1);
    m.cast(0, AbilityId::PLANAR_POCKET, Target::Unit(axe_for_sb));
    m.wait(3);
    assert!(
        m.has_effect(1, EffectId::PLANAR_POCKET_AURA),
        "Planar Pocket must be placed on enemy Axe"
    );

    // Enemy Dark Seer casts allied Surge on Planar-Pocketed enemy Axe -> must redirect onto Spirit Breaker.
    // Surge has a 0.4s (12-tick) cast point plus turn time.
    let axe_for_ds = m.hero_handle(2, 1);
    m.cast(2, AbilityId::SURGE, Target::Unit(axe_for_ds));
    m.wait(20);

    assert!(
        m.has_effect(0, EffectId::DARK_SEER_SURGE) && !m.has_effect(1, EffectId::DARK_SEER_SURGE),
        "Planar Pocket on an enemy hero must redirect the first allied targeted spell cast on them onto Spirit Breaker"
    );
}

#[test]
fn spirit_breaker_planar_pocket_redirects_enemy_targeted_item_dagon() {
    let mut m = Match::setup(&[
        (Team::Radiant, HeroId::SPIRIT_BREAKER),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::LION),
    ]);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    m.learn(0, AbilityId::PLANAR_POCKET);
    m.give_item(2, ItemId::DAGON_2);
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(250, 0),
        },
    );
    m.cheat(
        2,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(500, 0),
        },
    );

    let axe_for_sb = m.hero_handle(0, 1);
    m.cast(0, AbilityId::PLANAR_POCKET, Target::Unit(axe_for_sb));
    m.wait(3);
    assert!(
        m.has_effect(1, EffectId::PLANAR_POCKET_AURA),
        "Planar Pocket must be placed on allied Axe"
    );
    m.clear_events();

    let axe_for_lion = m.hero_handle(2, 1);
    m.use_item(2, ItemId::DAGON_2, Target::Unit(axe_for_lion));
    m.wait(10);

    let sb_hits = m.damage_to(
        0,
        m.hero_handle(0, 0),
        Some(Inflictor::Item(ItemId::DAGON_2)),
    );
    let axe_hits = m.damage_to(
        1,
        m.hero_handle(1, 1),
        Some(Inflictor::Item(ItemId::DAGON_2)),
    );
    assert!(
        !sb_hits.is_empty() && axe_hits.is_empty(),
        "Planar Pocket must redirect unit-targeted items like Dagon 2 to Spirit Breaker: sb={sb_hits:?}, axe={axe_hits:?}"
    );
}

#[test]
fn spirit_breaker_scepter_cascading_bash_deals_20_pct_damage_to_creeps() {
    let mut m = Match::duel(HeroId::SPIRIT_BREAKER, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    m.learn_to(0, AbilityId::GREATER_BASH, 4); // 40% MS -> ~118 base magic damage
    m.learn_to(0, AbilityId::NETHER_STRIKE, 3); // 2x Greater Bash knockback
    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(200, 0),
        },
    );
    m.cheat(
        0,
        Cheat::CreateCreeps {
            enemy: true,
            at: ARENA + Vec2::from_ints(330, 0),
        },
    );
    m.clear_events();

    let axe_for_sb = m.hero_handle(0, 1);
    m.cast(0, AbilityId::NETHER_STRIKE, Target::Unit(axe_for_sb));
    m.wait(45);

    let creep_ids: Vec<EntityId> = m.views[0]
        .units
        .iter()
        .filter(|u| u.team == Team::Dire && u.kind != UnitKind::Hero)
        .map(|u| u.id)
        .collect();
    let creep_bash_dmg: Vec<i32> = m.events[0]
        .iter()
        .filter_map(|ev| match *ev {
            EventKind::Damaged {
                target,
                amount,
                inflictor,
                ..
            } if creep_ids.contains(&target)
                && inflictor == Some(Inflictor::Ability(AbilityId::GREATER_BASH)) =>
            {
                Some(amount)
            }
            _ => None,
        })
        .collect();
    assert!(
        !creep_bash_dmg.is_empty(),
        "Scepter cascading bash must hit an enemy creep behind knocked-back Axe"
    );
    // 20% of ~118 base dmg = ~24 (exact range 20..=28; buggy 80% deals ~94).
    assert!(
        (18..=28).contains(&creep_bash_dmg[0]),
        "Scepter cascading bash must deal 20% damage to creeps (~24), got {}",
        creep_bash_dmg[0]
    );
}

// =========================================================================
// Zeus
// =========================================================================

#[test]
fn zeus_nimbus_does_not_fire_lightning_bolt_when_bolt_is_unlearned() {
    let mut m = Match::duel(HeroId::ZEUS, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    m.learn(0, AbilityId::NIMBUS);
    // Keep LIGHTNING_BOLT explicitly at level 0.
    let bolt_slot = m.skill_slot(0, AbilityId::LIGHTNING_BOLT);
    assert_eq!(m.hero(0).abilities[usize::from(bolt_slot.0)].level, Some(0));

    m.cheat(0, Cheat::Teleport { at: ARENA });
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(300, 0),
        },
    );
    m.clear_events();

    m.cast(
        0,
        AbilityId::NIMBUS,
        Target::Pos(ARENA + Vec2::from_ints(300, 0)),
    );
    m.wait(20);

    let hits = m.damage_to(
        1,
        m.hero_handle(1, 1),
        Some(Inflictor::Ability(AbilityId::LIGHTNING_BOLT)),
    );
    assert!(
        hits.is_empty(),
        "Nimbus must not fire Lightning Bolt when Zeus has Lightning Bolt at level 0: {hits:?}"
    );
}

// =========================================================================
// Items & Neutrals
// =========================================================================

#[test]
fn meteor_hammer_impact_destroys_trees_in_400_radius() {
    let mut m = Match::duel(HeroId::LION, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.give_item(0, ItemId::METEOR_HAMMER);
    let map = map_of(bota_core::DOTA_ID);
    let trees = bota_server::game::tree_positions(map, bota_server::game::terrain_of(map));
    let (tree_idx, tree_pos) = trees
        .iter()
        .enumerate()
        .min_by_key(|&(_, &pos)| {
            let dx = i64::from(pos.x.raw - ARENA.x.raw);
            let dy = i64::from(pos.y.raw - ARENA.y.raw);
            dx * dx + dy * dy
        })
        .map(|(i, &p)| (i as u32, p))
        .expect("tree near arena");
    m.cheat(0, Cheat::Teleport { at: ARENA });
    // Ensure Lion stands within Meteor Hammer's 600 cast range of the chosen tree.
    let approach = bota_core::move_towards(tree_pos, ARENA, Fixed::from_int(350));
    m.cheat(0, Cheat::Teleport { at: approach });
    assert!(
        !m.views[0].felled_trees.contains(&tree_idx),
        "target tree must start standing"
    );

    m.use_item(0, ItemId::METEOR_HAMMER, Target::Pos(tree_pos));
    m.wait(90); // 2.0s channel (60t) + 0.5s land (15t) + margin

    assert!(
        m.views[0].felled_trees.contains(&tree_idx),
        "Meteor Hammer impact must destroy trees in its 400 AoE (tree {tree_idx} at {tree_pos:?} still standing)"
    );
}

#[test]
fn stonefeather_satchel_scales_greater_bash_knockback_distance() {
    let satchel = item_by_key("item_stonefeather_satchel").expect("Stonefeather Satchel ID");

    let measure_bash_kb = |rocks_mode: bool| -> i64 {
        let mut m = Match::duel_with_neutral(HeroId::SPIRIT_BREAKER, HeroId::AXE, 1, satchel);
        m.cheat(0, Cheat::AllVision { on: true });
        m.learn_to(0, AbilityId::GREATER_BASH, 4);
        m.learn_to(0, AbilityId::NETHER_STRIKE, 3);
        if rocks_mode {
            m.order(
                1,
                Order::Use {
                    slot: ItemSlot::NEUTRAL,
                    target: Target::None,
                },
            );
            m.wait(2);
        }
        let start = ARENA + Vec2::from_ints(200, 0);
        m.cheat(0, Cheat::Teleport { at: ARENA });
        m.cheat(1, Cheat::Teleport { at: start });

        let axe_for_sb = m.hero_handle(0, 1);
        m.cast(0, AbilityId::NETHER_STRIKE, Target::Unit(axe_for_sb));
        m.wait(45);
        dist_units(start, m.hero(1).pos)
    };

    let feathers_kb = measure_bash_kb(false);
    let rocks_kb = measure_bash_kb(true);
    // Level 4 Greater Bash (162u) * Nether Strike 2x = 324u base knockback scaled once at admission:
    // Feathers (+30%) -> 421u (~392u over active steps); Rocks (-30%) -> 226u (~211u), ratio = 1.30/0.70 ≈ 1.857x.
    assert!(
        feathers_kb >= 370 && (195..=235).contains(&rocks_kb),
        "Stonefeather Satchel must scale Nether Strike Greater Bash once at admission (+30% Feathers / -30% Rocks): feathers={feathers_kb}u, rocks={rocks_kb}u"
    );
    assert!(
        feathers_kb * 100 >= rocks_kb * 180 && feathers_kb * 100 <= rocks_kb * 192,
        "Stonefeather Satchel Feathers/Rocks ratio must match 1.30/0.70 (~1.857x): feathers={feathers_kb}u, rocks={rocks_kb}u"
    );
}

#[test]
fn odobenus_frostmage_snowball_shot_does_not_bounce_to_spell_immune_courier() {
    let mut m = Match::duel(HeroId::CHEN, HeroId::AXE);
    m.cheat(0, Cheat::AllVision { on: true });
    m.learn_to(0, AbilityId::HOLY_PERSUASION, 4);
    m.cheat(0, Cheat::Teleport { at: ARENA });
    // Keep Axe parked safely away while Dire's courier travels from Dire fountain to ARENA.
    m.cheat(
        1,
        Cheat::Teleport {
            at: ARENA + Vec2::from_ints(2500, 0),
        },
    );

    // Move Dire's spell-immune Courier to `courier_spot` first.
    let dire_courier = m.views[1]
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::Courier)
        .expect("Dire courier")
        .id;
    let axe_spot = ARENA + Vec2::from_ints(450, 0);
    let courier_spot = ARENA + Vec2::from_ints(550, 0);
    m.order_unit(
        1,
        dire_courier,
        Order::Move {
            target: Target::Pos(courier_spot),
        },
    );
    for _ in 0..1800 {
        m.wait(1);
        if let Some(c) = m.views[1].unit(dire_courier)
            && dist_units(c.pos, courier_spot) < 80
        {
            break;
        }
    }

    // Now place Axe at 450u east of ARENA (within Snowball Shot's 500u cast range) and stun him.
    m.cheat(1, Cheat::Teleport { at: axe_spot });
    m.cheat(
        1,
        Cheat::Stun {
            target: Target::None,
            ticks: 120,
        },
    );
    let courier_pos = m.views[1].unit(dire_courier).expect("courier").pos;
    assert!(
        dist_units(courier_pos, m.hero(1).pos) < 250,
        "Dire courier must be within Snowball Shot 500u bounce range of Axe (dist={})",
        dist_units(courier_pos, m.hero(1).pos)
    );

    // Spawn an Odobenus Frostmage at ARENA, dominate it with Chen, then relocate Chen well outside
    // the 500u bounce radius so only Axe and Dire's Courier are near impact.
    m.cheat(
        0,
        Cheat::DemoSpawnUnit {
            unit: DemoUnit::Neutral {
                id: NeutralKind::OdobenusFrostmage.id(),
            },
        },
    );
    let mage_entity = m
        .game
        .world()
        .neutral
        .iter()
        .find_map(|(e, &k)| (k == NeutralKind::OdobenusFrostmage).then_some(e))
        .expect("spawned Odobenus Frostmage");
    let mage_handle = m.handle(0, mage_entity);
    m.cast(0, AbilityId::HOLY_PERSUASION, Target::Unit(mage_handle));
    m.wait(20);
    m.cheat(
        0,
        Cheat::Teleport {
            at: ARENA - Vec2::from_ints(1500, 0),
        },
    );
    m.clear_events();

    let mage_for_chen = m.handle(0, mage_entity);
    let axe_for_chen = m.hero_handle(0, 1);
    m.order_unit(
        0,
        mage_for_chen,
        Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Unit(axe_for_chen),
        },
    );
    // Once Snowball Shot launches (~10t cast point), walk the Frostmage west past 500u from Axe so
    // Dire's spell-immune Courier is the ONLY unit within Snowball Shot's 500u bounce radius.
    m.wait(12);
    m.order_unit(
        0,
        mage_for_chen,
        Order::Move {
            target: Target::Pos(ARENA - Vec2::from_ints(600, 0)),
        },
    );
    let mut courier_slowed = false;
    for _ in 0..70 {
        m.wait(1);
        if m.views[1].unit(dire_courier).is_some_and(|c| {
            c.effects.iter().any(|e| {
                bota_core::effect_def(e.id)
                    .is_some_and(|d| d.key == "modifier_warpine_raider_seed_shot_slow")
            })
        }) {
            courier_slowed = true;
            break;
        }
    }

    let axe_hits = m.damage_to(1, m.hero_handle(1, 1), None);
    assert!(
        !axe_hits.is_empty(),
        "setup precondition: Snowball Shot must hit Axe first"
    );
    let courier_hits = m.damage_to(1, dire_courier, None);
    assert!(
        !courier_slowed && courier_hits.is_empty(),
        "Snowball Shot (HERO | CREEP) must not bounce onto a spell-immune Courier: slowed={courier_slowed}, hits={courier_hits:?}"
    );
}
