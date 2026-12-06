//! Gameplay parity witnesses for Dota 7.42a build 6997, parity review part 12.

mod common;

use bota_client_core::order_legality::{OrderContext, Verdict};
use bota_core::{
    Catalogue, DOTA_ID, NeutralKind, item_by_key, map_of, rosters_of, rules, rules_for,
};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, ControlKind, CreepSide, EffectId, EntityId, EventKind, HeroId,
    Inflictor, ItemId, ItemSlot, Order, OutgoingOrder, RejectReason, RulePreset, ServerMsg,
    StatusFlags, TalentSlot, Target, Team, UnitKind, UnitView, UpgradeKind, Vec2, WorldView,
};
use bota_server::{game::OrderDelay, local::LocalMatch};

const WEST: Vec2 = Vec2::from_ints(8000, 5000);
const EAST: Vec2 = Vec2::from_ints(8250, 5000);

fn item(key: &str) -> ItemId {
    item_by_key(key).unwrap_or_else(|| panic!("catalogue lacks item {key}"))
}

struct Scenario {
    game: LocalMatch,
    views: Vec<Option<WorldView>>,
    facts: Vec<Vec<EventKind>>,
}

impl Scenario {
    fn new(picks: &[(Team, HeroId)]) -> Self {
        let teams: Vec<_> = picks.iter().map(|&(team, _)| team).collect();
        let mut config = common::match_config(DOTA_ID, &teams);
        for (pick, &(_, hero)) in config.picks.iter_mut().zip(picks) {
            pick.hero = hero;
        }
        config.immortal_heroes = false;
        let delays = vec![OrderDelay::NONE; picks.len()];
        let (game, opening) = LocalMatch::new(&config, &delays).expect("match starts");
        let mut scenario = Self {
            game,
            views: vec![None; picks.len()],
            facts: vec![Vec::new(); picks.len()],
        };
        scenario.record(opening);
        scenario.cheat(0, Cheat::CreepSpawning { on: false });
        scenario.cheat(0, Cheat::AllVision { on: true });
        for (seat, &(team, _)) in picks.iter().enumerate() {
            scenario.place(seat, if team == Team::Radiant { WEST } else { EAST });
        }
        scenario.advance(rules::FOUNTAIN_HEAL_LINGER_TICKS + 2);
        scenario
    }

    fn duel(radiant: HeroId, dire: HeroId) -> Self {
        Self::new(&[(Team::Radiant, radiant), (Team::Dire, dire)])
    }

    fn record(&mut self, messages: Vec<Vec<ServerMsg>>) {
        for (seat, stream) in messages.into_iter().enumerate() {
            for message in stream {
                match message {
                    ServerMsg::Snapshot { view } => self.views[seat] = Some(view),
                    ServerMsg::Events { events, .. } => self.facts[seat].extend(events),
                    _ => {}
                }
            }
        }
    }

    fn order_unit(&mut self, seat: usize, unit: Option<EntityId>, order: Order) {
        let rejected = self.issue_unit(seat, unit, order);
        assert!(
            rejected.is_none(),
            "order {order:?} for seat {seat} ({unit:?}) was rejected with {rejected:?}"
        );
    }

    fn order(&mut self, seat: usize, order: Order) {
        self.order_unit(seat, None, order);
    }

    fn issue(&mut self, seat: usize, order: Order) -> Option<RejectReason> {
        self.issue_unit(seat, None, order)
    }

    fn issue_unit(
        &mut self,
        seat: usize,
        unit: Option<EntityId>,
        order: Order,
    ) -> Option<RejectReason> {
        let tick = self.game.tick();
        let batch = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit,
            order,
            queue: false,
        }];
        let mut orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        orders[seat] = &batch;
        let messages = self.game.step(&orders).expect("order step");
        let rejected = messages[seat].iter().find_map(|message| match message {
            ServerMsg::OrderRejected { reason, .. } => Some(*reason),
            _ => None,
        });
        self.record(messages);
        rejected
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

    fn prepare(&mut self, seat: usize) {
        self.cheat(seat, Cheat::Levels { count: 17 });
        self.cheat(seat, Cheat::MaxAbilities);
        self.cheat(seat, Cheat::Refresh);
    }

    fn prepare_max(&mut self, seat: usize) {
        self.cheat(seat, Cheat::Levels { count: 29 });
        self.cheat(seat, Cheat::MaxAbilities);
        self.cheat(seat, Cheat::Refresh);
    }

    fn give(&mut self, seat: usize, item_id: ItemId) -> ItemSlot {
        self.cheat(seat, Cheat::Item { item: item_id });
        let slot = self
            .hero(seat)
            .items
            .iter()
            .position(|entry| entry.is_some_and(|held| held.id == item_id))
            .unwrap_or_else(|| panic!("seat {seat} lacks {item_id:?} after Cheat::Item"));
        ItemSlot(slot as u8)
    }

    fn use_item(&mut self, seat: usize, slot: ItemSlot, target: Target) {
        self.order(seat, Order::Use { slot, target });
    }

    fn learn(&mut self, seat: usize, ability: AbilityId) {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|entry| entry.id == ability)
            .unwrap_or_else(|| panic!("seat {seat} has no slot for {ability:?}"));
        self.order(
            seat,
            Order::Learn {
                slot: AbilitySlot(slot as u8),
            },
        );
    }

    fn cast_order(&self, seat: usize, ability: AbilityId, target: Target) -> Order {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|entry| entry.id == ability && entry.level.is_some_and(|level| level > 0))
            .unwrap_or_else(|| panic!("seat {seat} has no learned slot for {ability:?}"));
        Order::Cast {
            slot: AbilitySlot(slot as u8),
            target,
        }
    }

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        let order = self.cast_order(seat, ability, target);
        self.order(seat, order);
    }

    fn invoke(&mut self, seat: usize, orbs: [AbilityId; 3]) {
        for orb in orbs {
            self.cast(seat, orb, Target::None);
        }
        self.cast(seat, AbilityId::INVOKE, Target::None);
    }

    fn advance(&mut self, ticks: u32) {
        let orders: Vec<&[OutgoingOrder]> = vec![&[]; self.views.len()];
        for _ in 0..ticks {
            let messages = self.game.step(&orders).expect("idle step");
            self.record(messages);
        }
    }

    fn view(&self, seat: usize) -> &WorldView {
        self.views[seat].as_ref().expect("seat snapshot")
    }

    fn handle(&self, viewer: usize, seat: usize) -> EntityId {
        let hero = self.game.hero_of(seat).expect("seat hero");
        self.game.handle_of(viewer, hero).expect("hero handle")
    }

    fn hero(&self, seat: usize) -> &UnitView {
        self.view(seat)
            .unit(self.handle(seat, seat))
            .expect("own hero")
    }

    fn has_effect(&self, seat: usize, effect: EffectId) -> bool {
        self.hero(seat).effects.iter().any(|e| e.id == effect)
    }

    fn barrier_total(&self, seat: usize, effect: EffectId) -> u32 {
        self.hero(seat)
            .barriers
            .iter()
            .filter(|b| b.effect == Some(effect))
            .map(|b| b.remaining)
            .sum()
    }

    fn check_legality(&self, seat: usize, order: Order) -> Verdict {
        let view = self.view(seat);
        OrderContext::new(
            view,
            &view.players[seat],
            map_of(DOTA_ID),
            rules_for(DOTA_ID, RulePreset::Default),
            Catalogue::FULL,
            true,
        )
        .check(None, order, false)
    }

    fn spawn_camp_neutral(&mut self, kind: NeutralKind) -> (EntityId, Vec2) {
        let camps: Vec<_> = map_of(DOTA_ID)
            .camps
            .iter()
            .filter(|camp| rosters_of(camp).any(|(_, roster)| roster.creeps.contains(&kind)))
            .map(|camp| camp.pos)
            .collect();
        assert!(
            !camps.is_empty(),
            "fixture: DOTA_ID map must have at least one camp roster containing {kind:?}"
        );
        for _ in 0..12 {
            self.place(0, WEST);
            self.cheat(0, Cheat::SpawnNeutrals);
            for &camp_pos in &camps {
                self.place(0, camp_pos + Vec2::from_ints(150, 0));
                if let Some(hit) = self
                    .view(0)
                    .units
                    .iter()
                    .find(|u| u.neutral_creep == Some(kind.id()))
                    .map(|u| (u.id, u.pos))
                {
                    return hit;
                }
            }
            self.cheat(
                0,
                Cheat::KillCreeps {
                    which: CreepSide::Neutral,
                },
            );
            self.advance(2);
        }
        panic!("no neutral camp spawned {kind:?} in twelve draws");
    }
}

// ---------------------------------------------------------------------------
// Crystal Maiden
// ---------------------------------------------------------------------------

#[test]
fn crystal_maiden_glacial_guard_barriers_keep_independent_eight_second_durations() {
    let mut s = Scenario::duel(HeroId::CRYSTAL_MAIDEN, HeroId::AXE);
    s.prepare(0);
    let axe = s.handle(0, 1);

    // First cast: Frostbite (level 4 mana cost = 150 -> 50% = 75 barrier for 8.0s = 240 ticks).
    s.cast(0, AbilityId::FROSTBITE, Target::Unit(axe));
    s.advance(15);
    let first_barrier = s.barrier_total(0, EffectId::CRYSTAL_NOVA_BARRIER);
    assert!(
        first_barrier > 0,
        "fixture: Frostbite must grant Glacial Guard barrier, got {first_barrier}"
    );

    // Wait 5.0s (150 ticks), then cast Crystal Nova (adds a second 8.0s barrier instance).
    s.advance(150);
    let cast_pos = s.hero(1).pos;
    s.cast(0, AbilityId::CRYSTAL_NOVA, Target::Pos(cast_pos));
    s.advance(15);
    let combined = s.barrier_total(0, EffectId::CRYSTAL_NOVA_BARRIER);
    let second_barrier = combined.saturating_sub(first_barrier);
    assert!(
        second_barrier > 0,
        "fixture: second spell must add Glacial Guard barrier (first={first_barrier}, combined={combined})"
    );

    // Advance 3.5s (105 ticks): total elapsed since Frostbite is ~9.0s (> 8.0s),
    // while total elapsed since Crystal Nova is ~4.0s (< 8.0s).
    // Dota 7.41: "Barriers stack, but each instance has independent duration."
    s.advance(105);
    let remaining = s.barrier_total(0, EffectId::CRYSTAL_NOVA_BARRIER);
    assert_eq!(
        remaining, second_barrier,
        "first Glacial Guard barrier ({first_barrier}) should have expired after 8s leaving only second ({second_barrier}), got {remaining}"
    );
}

// ---------------------------------------------------------------------------
// Puck
// ---------------------------------------------------------------------------

#[test]
fn puck_dream_coil_does_not_apply_removed_initial_stun() {
    let mut s = Scenario::duel(HeroId::PUCK, HeroId::AXE);
    s.prepare(0);
    let target_pos = s.hero(1).pos;

    s.cast(0, AbilityId::DREAM_COIL, Target::Pos(target_pos));
    for _ in 0..15 {
        s.advance(1);
        if s.has_effect(1, EffectId::DREAM_COIL) {
            break;
        }
    }
    assert!(
        s.has_effect(1, EffectId::DREAM_COIL),
        "fixture: Axe must be tethered by Dream Coil"
    );
    assert_eq!(
        s.hero(1).statuses.bits & StatusFlags::STUNNED,
        0,
        "Dream Coil must not apply an initial stun (removed in 7.30), but Axe has STUNNED set"
    );
    assert_ne!(
        s.hero(1).statuses.bits & StatusFlags::LEASHED,
        0,
        "Dream Coil must still leash the coiled hero without applying an initial stun"
    );
}

#[test]
fn puck_curved_illusory_orb_persists_past_linear_travel_time() {
    let mut s = Scenario::duel(HeroId::PUCK, HeroId::AXE);
    s.prepare(0);

    // Cast curved Illusory Orb (vector with perpendicular curve direction).
    let start = WEST + Vec2::from_ints(900, 0);
    let end = start + Vec2::from_ints(0, 400);
    s.cast(0, AbilityId::ILLUSORY_ORB, Target::Vector { start, end });
    s.advance(5);
    let has_orb = |sc: &Scenario| {
        sc.view(0)
            .projectiles
            .iter()
            .any(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ILLUSORY_ORB)))
    };
    assert!(
        has_orb(&s),
        "fixture: curved Illusory Orb must be in flight"
    );

    // Linear orb expires at 1950 / 750 = 2.6s (78 ticks). Curved orb curves laterally (+Y) and has
    // curve_orb_duration_multiplier = 100 (up to 5.2s = 156 ticks) while inside range.
    let mut max_dy = 0i32;
    let mut last_seen_elapsed = 0u32;
    for step in 1..=170 {
        s.advance(1);
        if let Some(orb) = s
            .view(0)
            .projectiles
            .iter()
            .find(|p| p.inflictor == Some(Inflictor::Ability(AbilityId::ILLUSORY_ORB)))
        {
            last_seen_elapsed = 5 + step;
            let dy = (orb.pos.y - WEST.y).to_int();
            if dy > max_dy {
                max_dy = dy;
            }
        }
    }
    assert!(
        (90..=165).contains(&last_seen_elapsed) && max_dy > 50,
        "curved Illusory Orb must curve laterally (max_dy={max_dy}) and persist past 78t linear \
         travel time up to ~156t max curved duration (last_seen_elapsed={last_seen_elapsed}t)"
    );
}

#[test]
fn puck_scepter_dream_coil_rapid_fire_launches_ranged_projectile_from_coil_center() {
    let mut s = Scenario::duel(HeroId::PUCK, HeroId::AXE);
    s.prepare(0);
    s.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    s.place(1, WEST + Vec2::from_ints(350, 0));

    // Place coil center 300u away from Axe (inside 375u latch radius) so a 900-speed
    // ranged attack projectile from the coil center takes ~10 ticks in flight.
    let coil_center = WEST + Vec2::from_ints(50, 0);
    s.cast(0, AbilityId::DREAM_COIL, Target::Pos(coil_center));
    for _ in 0..15 {
        s.advance(1);
        if s.has_effect(1, EffectId::DREAM_COIL) {
            break;
        }
    }
    assert!(
        s.has_effect(1, EffectId::DREAM_COIL),
        "fixture: Axe must be coiled"
    );

    // Move Puck away so Puck cannot normal-attack Axe.
    s.place(0, WEST - Vec2::from_ints(2000, 0));
    s.advance(2);
    let hp_before = s.hero(1).hp;
    let mut coil_projectile_origin = None;
    let mut saw_attack_damage = false;

    for _ in 0..90 {
        s.advance(1);
        if let Some(proj) = s
            .view(0)
            .projectiles
            .iter()
            .find(|p| p.team == Team::Radiant && p.inflictor.is_none() && p.homing)
        {
            coil_projectile_origin = Some(proj.pos);
            break;
        }
        if s.hero(1).hp < hp_before {
            saw_attack_damage = true;
            break;
        }
    }

    let origin = coil_projectile_origin.unwrap_or_else(|| {
        panic!(
            "Scepter Dream Coil Rapid Fire must launch a ranged attack projectile from coil center \
             (instant_damage_before_projectile={saw_attack_damage})"
        )
    });
    assert!(
        origin.within(coil_center, bota_proto::Fixed::from_int(100)),
        "Scepter Dream Coil Rapid Fire projectile must originate at coil center {coil_center:?}, \
         not Puck's distant position (observed origin {origin:?})"
    );
}

// ---------------------------------------------------------------------------
// Invoker
// ---------------------------------------------------------------------------

#[test]
fn invoker_scepter_ice_floe_accepts_vector_targeting() {
    let mut s = Scenario::duel(HeroId::INVOKER, HeroId::AXE);
    s.prepare_max(0);
    s.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    s.order(
        0,
        Order::ChooseUpgrade {
            upgrade: UpgradeKind::Scepter,
            option: 1,
        },
    );
    s.cheat(0, Cheat::Refresh);
    s.invoke(0, [AbilityId::QUAS, AbilityId::QUAS, AbilityId::EXORT]);

    let start = WEST + Vec2::from_ints(450, 0);
    let end = start + Vec2::from_ints(0, 300);
    let order = s.cast_order(0, AbilityId::ICE_WALL, Target::Vector { start, end });
    let rejected = s.issue(0, order);
    assert!(
        rejected.is_none(),
        "Scepter Ice Wall (Ice Floe) must accept Target::Vector within 600 range, got rejected with {rejected:?}"
    );
}

#[test]
fn invoker_tornado_deals_landing_damage_immediately_when_cyclone_is_dispelled_early() {
    let mut s = Scenario::new(&[
        (Team::Radiant, HeroId::INVOKER),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::ORACLE),
    ]);
    s.prepare_max(0);
    s.prepare(2);
    s.place(1, WEST + Vec2::from_ints(300, 0));
    s.place(2, WEST + Vec2::from_ints(0, 1500));
    s.invoke(0, [AbilityId::WEX, AbilityId::WEX, AbilityId::QUAS]);

    let axe = s.handle(0, 1);
    let axe_pos = s.hero(1).pos;
    let hp_before = s.hero(1).hp;

    s.cast(0, AbilityId::TORNADO, Target::Pos(axe_pos));
    for _ in 0..30 {
        s.advance(1);
        if s.has_effect(1, EffectId::INVOKER_TORNADO) {
            break;
        }
    }
    assert!(
        s.has_effect(1, EffectId::INVOKER_TORNADO),
        "fixture: Axe must be lifted by Tornado"
    );

    // Wait 18 ticks (~600u of Tornado travel) so the 200u-radius Tornado wave clears Axe's spot,
    // then place allied Dire Oracle beside cycloned Axe and cast Fortune's End on himself.
    s.advance(18);
    let lifted_pos = s.hero(1).pos;
    s.place(2, lifted_pos + Vec2::from_ints(0, 100));
    let oracle_self = s.handle(2, 2);
    s.cast(2, AbilityId::FORTUNES_END, Target::Unit(oracle_self));
    s.advance(8);
    s.order(
        2,
        Order::Move {
            target: Target::None,
        },
    );

    let mut landed_tick = None;
    for _ in 0..40 {
        s.advance(1);
        if !s.has_effect(1, EffectId::INVOKER_TORNADO) {
            landed_tick = Some(s.view(0).tick);
            break;
        }
    }
    assert!(
        landed_tick.is_some(),
        "fixture: Fortune's End must dispel Tornado early"
    );
    let tornado_dmg_on_land: i32 = s.facts[0]
        .iter()
        .filter_map(|ev| match ev {
            EventKind::Damaged {
                target,
                amount,
                inflictor: Some(Inflictor::Ability(AbilityId::TORNADO)),
                ..
            } if *target == axe => Some(*amount),
            _ => None,
        })
        .sum();
    // Max-Wex (7) + Quas (7) Tornado deals base 50 + 7*45 = 365 raw Magical (~270 post-25% MR).
    assert!(
        (230..=320).contains(&tornado_dmg_on_land),
        "Tornado must deal full landing damage when Cyclone dispels early (hp_before={hp_before}, tornado_dmg_on_land={tornado_dmg_on_land})"
    );
}

#[test]
fn invoker_scepter_tornado_twisters_deal_half_damage_to_creeps() {
    let mut s = Scenario::duel(HeroId::INVOKER, HeroId::AXE);
    s.prepare_max(0);
    s.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    s.order(
        0,
        Order::ChooseUpgrade {
            upgrade: UpgradeKind::Scepter,
            option: 2,
        },
    );
    s.cheat(0, Cheat::Refresh);
    s.invoke(0, [AbilityId::WEX, AbilityId::WEX, AbilityId::QUAS]);

    // Put Axe and a Dire melee creep off to the side at distance 100u from the 400u twister spawn
    // (past Tornado's 200u path? No — let Tornado pass them so both get lifted/miss tornado
    // if placed after Tornado passes, or let Tornado spawn twister at 400u and walk both in!).
    // Even cleaner: fire Tornado east from WEST, wait for first twister at WEST + (400, 0),
    // then teleport Axe and spawn a Dire creep right onto WEST + (400, 0).
    s.place(1, WEST + Vec2::from_ints(0, 1500));
    s.cast(
        0,
        AbilityId::TORNADO,
        Target::Pos(WEST + Vec2::from_ints(1200, 0)),
    );
    // At speed 1000, Tornado crosses 400u at tick 12 and leaves a twister at WEST+(400,0),
    // and passes well beyond by tick 25.
    s.advance(25);
    let twister_spot = WEST + Vec2::from_ints(400, 0);
    s.place(1, twister_spot);
    s.cheat(
        1,
        Cheat::CreateCreeps {
            enemy: false,
            at: twister_spot,
        },
    );
    s.advance(2);

    let axe = s.handle(0, 1);
    let creep = s
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("fixture: Dire melee creep at twister")
        .id;

    s.facts[0].clear();
    s.advance(30);

    let dmg_to = |who: EntityId| -> i32 {
        s.facts[0]
            .iter()
            .filter_map(|ev| match ev {
                EventKind::Damaged {
                    target,
                    amount,
                    inflictor: Some(Inflictor::Ability(AbilityId::TORNADO)),
                    ..
                } if *target == who => Some(*amount),
                _ => None,
            })
            .sum()
    };
    let hero_dmg = dmg_to(axe);
    let creep_dmg = dmg_to(creep);
    assert!(
        hero_dmg > 0 && creep_dmg > 0,
        "fixture: both Axe ({hero_dmg}) and creep ({creep_dmg}) must take Twister damage"
    );
    // Axe has ~25% base magic resistance (takes ~75% of raw); melee creep has 0% magic resist
    // (takes 100% of raw). With 50% creep multiplier, creep takes 50% / 75% = 2/3 of Axe's damage.
    assert!(
        creep_dmg < hero_dmg && (creep_dmg * 3 - hero_dmg * 2).abs() <= 12,
        "Scepter Tornado Twisters must deal exact 0.5x damage to creeps (0% MR creep should take ~2/3 of 25% MR hero damage; got creep={creep_dmg}, hero={hero_dmg})"
    );
}

#[test]
fn invoker_chaos_meteor_burn_stacks_independently_on_each_contact_tick() {
    let mut s = Scenario::duel(HeroId::INVOKER, HeroId::AXE);
    s.prepare_max(0);
    s.prepare_max(1);
    s.give(1, item("item_heart"));
    s.place(1, WEST + Vec2::from_ints(300, 0));
    s.invoke(0, [AbilityId::EXORT, AbilityId::EXORT, AbilityId::WEX]);

    // Hold Axe on the meteor line during impact + 2 contact pulses so he survives and
    // doesn't walk away toward Invoker before the second contact tick.
    let axe = s.handle(0, 1);
    s.cheat(
        0,
        Cheat::Control {
            target: Target::Unit(axe),
            control: ControlKind::Root,
            ticks: 80,
        },
    );

    // Land Chaos Meteor at WEST + (250, 0) rolling east across Axe at WEST + (300, 0).
    let land = WEST + Vec2::from_ints(250, 0);
    s.cast(0, AbilityId::CHAOS_METEOR, Target::Pos(land));

    // Wait for meteor impact delay (1.3s = 39 ticks) plus 2 contact ticks (~18 ticks)
    // while Axe stands inside the rolling meteor, then teleport Axe away so only burn ticks run.
    s.advance(60);
    assert!(
        s.has_effect(1, EffectId::CHAOS_METEOR_BURN),
        "fixture: Axe must carry Chaos Meteor burn after contact"
    );
    s.place(1, WEST + Vec2::from_ints(0, 3000));
    s.facts[0].clear();

    // Advance 3.5s (105 ticks) for all burn instances to finish.
    s.advance(105);
    let burn_hits = s.facts[0]
        .iter()
        .filter(|ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::CHAOS_METEOR)),
                    ..
                } if *target == axe
            )
        })
        .count();

    // Each 3.0s burn instance ticks 3 times (once per second); two independent contact
    // ticks must deliver 6 burn pulses.
    assert_eq!(
        burn_hits, 6,
        "Chaos Meteor burn must stack independently per contact tick (3 burn pulses per contact = 6 total), got {burn_hits}"
    );
}

#[test]
fn invoker_emp_does_not_restore_mana_from_creeps() {
    let mut s = Scenario::duel(HeroId::INVOKER, HeroId::AXE);
    s.prepare_max(0);
    s.place(1, WEST + Vec2::from_ints(3000, 0)); // Keep enemy hero far away.
    s.invoke(0, [AbilityId::WEX, AbilityId::WEX, AbilityId::WEX]);

    let spot = WEST + Vec2::from_ints(300, 0);
    s.cheat(
        1,
        Cheat::CreateCreeps {
            enemy: false,
            at: spot,
        },
    );
    s.advance(2);
    let ranged_creep = s
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepRanged)
        .expect("fixture: Dire ranged creep with mana pool");
    assert!(
        ranged_creep.mana >= 300,
        "fixture: Dire ranged creep must have mana to burn, got {}",
        ranged_creep.mana
    );
    let creep_id = ranged_creep.id;
    let creep_pos = ranged_creep.pos;
    // Hold the ranged creep in place so it stays inside the EMP blast during the 2.9s delay.
    s.cheat(
        0,
        Cheat::Control {
            target: Target::Unit(creep_id),
            control: ControlKind::Stun,
            ticks: 150,
        },
    );

    s.cast(0, AbilityId::EMP, Target::Pos(creep_pos));
    // Advance close to EMP detonation (~2.9s = 87 ticks), then zero Invoker's mana just before pop.
    s.advance(75);
    s.cheat(
        0,
        Cheat::SetPools {
            health: 100,
            mana: 1,
        },
    );
    let mana_before = s.hero(0).mana;
    let mana_regen_per_sec = s.hero(0).mana_regen.to_int();
    let invoker_id = s.hero(0).id;
    s.facts[0].clear();

    // Cross the EMP detonation window (~25 ticks = 0.83s).
    s.advance(25);
    let creep_mana_after = s.view(0).unit(creep_id).map_or(0, |u| u.mana);
    assert!(
        creep_mana_after < 50,
        "fixture: EMP must have burned the ranged creep's mana (left={creep_mana_after})"
    );
    let emp_mana_restored: i32 = s.facts[0]
        .iter()
        .filter_map(|ev| match ev {
            EventKind::Healed {
                target,
                mana,
                inflictor: Some(Inflictor::Ability(AbilityId::EMP)),
                ..
            } if *target == invoker_id && *mana > 0 => Some(*mana),
            _ => None,
        })
        .sum();
    assert_eq!(
        emp_mana_restored, 0,
        "EMP must restore 0 mana from creeps (got {emp_mana_restored})"
    );
    let mana_after = s.hero(0).mana;
    let max_regen_only = mana_before + mana_regen_per_sec + 5;
    assert!(
        mana_after <= max_regen_only,
        "EMP must restore mana only from enemy heroes, not creeps (mana_before={mana_before}, mana_after={mana_after}, regen_ceiling={max_regen_only})"
    );
}

#[test]
fn invoker_shard_sun_strike_spawns_one_forged_spirit_even_when_hitting_two_heroes() {
    let mut s = Scenario::new(&[
        (Team::Radiant, HeroId::INVOKER),
        (Team::Dire, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    s.prepare_max(0);
    s.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    s.order(
        0,
        Order::ChooseUpgrade {
            upgrade: UpgradeKind::Shard,
            option: 3,
        },
    );
    s.cheat(0, Cheat::Refresh);
    s.invoke(0, [AbilityId::EXORT, AbilityId::EXORT, AbilityId::EXORT]);

    let spot = EAST;
    s.place(1, spot);
    s.place(2, spot + Vec2::from_ints(40, 0));

    s.cast(0, AbilityId::SUN_STRIKE, Target::Pos(spot));
    // Sun Strike delay is 1.7s (51 ticks).
    s.advance(60);

    let forged_spirits = s
        .view(0)
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Radiant
                && u.summoned_by == Some(Inflictor::Ability(AbilityId::FORGE_SPIRIT))
        })
        .count();
    assert_eq!(
        forged_spirits, 1,
        "Shard Sun Strike must spawn exactly 1 Forged Spirit per Sun Strike even when hitting 2 enemy heroes (7.38), got {forged_spirits}"
    );
}

#[test]
fn invoker_forged_spirit_melting_strike_caps_at_twenty_stacks_not_twenty_armor() {
    let mut s = Scenario::duel(HeroId::INVOKER, HeroId::AXE);
    s.prepare_max(0);
    // Learn L20 left talent: +50% Forged Spirit Melting Strike armor reduction (slot 4).
    s.order(
        0,
        Order::LearnTalent {
            talent: TalentSlot(4),
        },
    );
    // Give Axe massive HP + Heart so he survives 12 Forged Spirit attacks.
    s.prepare_max(1);
    s.give(1, item("item_heart"));
    s.give(1, item("item_heart"));
    s.cheat(1, Cheat::Refresh);
    s.invoke(0, [AbilityId::EXORT, AbilityId::EXORT, AbilityId::QUAS]);
    s.cast(0, AbilityId::FORGE_SPIRIT, Target::None);
    s.advance(5);

    // Order ALL spawned Forged Spirits (2 at Quas 7 + Exort 7) to attack Axe so they quickly
    // reach the exact 20-stack cap and keep attacking past 20 hits to prove the cap stops at 20.
    let spirits: Vec<EntityId> = s
        .view(0)
        .units
        .iter()
        .filter(|u| {
            u.team == Team::Radiant
                && u.summoned_by == Some(Inflictor::Ability(AbilityId::FORGE_SPIRIT))
        })
        .map(|u| u.id)
        .collect();
    assert!(!spirits.is_empty(), "fixture: Forged Spirit spawned");
    let axe = s.handle(0, 1);
    s.place(0, WEST - Vec2::from_ints(1500, 0)); // Keep Invoker from attacking Axe.
    for spirit in spirits {
        s.order_unit(
            0,
            Some(spirit),
            Order::Attack {
                target: Target::Unit(axe),
            },
        );
    }

    // Advance enough ticks for 2 Forged Spirits to land > 24 attacks (~20s = 600 ticks),
    // refreshing Axe's HP every second so he never dies and drops Melting Strike stacks.
    for _ in 0..20 {
        s.advance(30);
        s.cheat(
            1,
            Cheat::SetPools {
                health: 100,
                mana: 100,
            },
        );
    }

    let stacks = s
        .hero(1)
        .effects
        .iter()
        .find(|e| e.id == EffectId::MELTING_STRIKE)
        .and_then(|e| e.stacks)
        .unwrap_or(0);
    // With L20 +50% talent, Exort 7 Melting Strike shreds 2.25 armor/stack.
    // The buggy 20-armor cap truncates at floor(20 / 2.25) = 8 stacks (-18.0 armor).
    // Dota 7.31 removed the 20-armor cap in favor of an exact 20-stack cap.
    assert_eq!(
        stacks, 20,
        "Melting Strike must cap at exactly 20 stacks even with +50% armor talent (7.31), got {stacks} stacks"
    );
}

// ---------------------------------------------------------------------------
// Lifestealer
// ---------------------------------------------------------------------------

#[test]
fn lifestealer_scepter_infest_cannot_enter_debuff_immune_enemy_hero() {
    let mut s = Scenario::duel(HeroId::LIFE_STEALER, HeroId::AXE);
    s.prepare(0);
    s.prepare(1);
    s.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    let bkb = s.give(1, item("item_black_king_bar"));
    s.place(1, WEST + Vec2::from_ints(120, 0));

    s.use_item(1, bkb, Target::None);
    s.advance(2);
    assert_ne!(
        s.hero(1).statuses.bits & StatusFlags::MAGIC_IMMUNE,
        0,
        "fixture: Axe must be Debuff Immune (BKB)"
    );

    let axe = s.handle(0, 1);
    let _ = s.issue(0, s.cast_order(0, AbilityId::INFEST, Target::Unit(axe)));
    s.advance(15);

    assert!(
        !s.has_effect(0, EffectId::INFEST) && !s.has_effect(1, EffectId::INFEST_EFFECT),
        "Scepter Infest must not target or enter a Debuff Immune enemy hero (7.42), but Lifestealer infested BKB'd Axe"
    );
}

#[test]
fn lifestealer_shard_infest_dot_is_undispellable() {
    let mut s = Scenario::duel(HeroId::LIFE_STEALER, HeroId::AXE);
    s.prepare(0);
    s.prepare(1);
    s.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    let lotus = s.give(1, item("item_lotus_orb"));
    let creep_spot = WEST + Vec2::from_ints(80, 0);
    s.place(1, WEST + Vec2::from_ints(180, 0));
    s.cheat(
        1,
        Cheat::CreateCreeps {
            enemy: false,
            at: creep_spot,
        },
    );
    s.advance(2);
    let host_creep = s
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .expect("fixture: Dire melee creep to infest and consume")
        .id;
    s.cheat(
        0,
        Cheat::Control {
            target: Target::Unit(host_creep),
            control: ControlKind::Stun,
            ticks: 120,
        },
    );

    s.cast(0, AbilityId::INFEST, Target::Unit(host_creep));
    s.advance(15);
    assert!(
        s.has_effect(0, EffectId::INFEST),
        "fixture: Lifestealer must be infesting the creep"
    );

    s.cast(0, AbilityId::CONSUME, Target::None);
    s.advance(5);
    assert!(
        s.has_effect(1, EffectId::INFEST_DOT),
        "fixture: Shard Infest Consume must apply INFEST_DOT to nearby enemy Axe"
    );

    // Basic Dispel via Lotus Orb self-cast.
    let axe_self = s.handle(1, 1);
    s.use_item(1, lotus, Target::Unit(axe_self));
    s.advance(2);

    assert!(
        s.has_effect(1, EffectId::INFEST_DOT),
        "Shard Infest DoT must be undispellable (7.39 / SPELL_DISPELLABLE_NO), but Basic Dispel removed it"
    );
}

#[test]
fn lifestealer_casting_infest_applies_basic_dispel_to_self() {
    let mut s = Scenario::new(&[
        (Team::Radiant, HeroId::LIFE_STEALER),
        (Team::Dire, HeroId::CRYSTAL_MAIDEN),
        (Team::Radiant, HeroId::SVEN),
    ]);
    s.prepare(0);
    s.prepare(1);
    s.place(2, WEST + Vec2::from_ints(80, 0));
    s.place(1, WEST + Vec2::from_ints(300, 0));

    // Apply a basic-dispellable debuff (Crystal Nova slow) to Lifestealer.
    let ls_pos = s.hero(0).pos;
    s.cast(1, AbilityId::CRYSTAL_NOVA, Target::Pos(ls_pos));
    s.advance(12);
    assert!(
        s.has_effect(0, EffectId::CRYSTAL_NOVA),
        "fixture: Lifestealer must carry basic-dispellable Crystal Nova debuff"
    );

    let sven = s.handle(0, 2);
    s.cast(0, AbilityId::INFEST, Target::Unit(sven));
    s.advance(10);
    assert!(
        s.has_effect(0, EffectId::INFEST),
        "fixture: Lifestealer must be infesting Sven"
    );
    assert!(
        !s.has_effect(0, EffectId::CRYSTAL_NOVA),
        "Casting Infest must apply a Basic Dispel to Lifestealer, but CRYSTAL_NOVA remained on Lifestealer"
    );
}

// ---------------------------------------------------------------------------
// Pugna
// ---------------------------------------------------------------------------

#[test]
fn pugna_life_drain_does_not_instantly_destroy_enemy_illusion() {
    let mut s = Scenario::duel(HeroId::PUGNA, HeroId::AXE);
    s.prepare(0);
    s.prepare(1);
    let manta = s.give(1, item("item_manta"));
    s.use_item(1, manta, Target::None);
    s.advance(10);

    let illusion = s
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Dire && u.hero == Some(HeroId::AXE) && u.id != s.handle(0, 1))
        .expect("fixture: Dire Axe Manta illusion")
        .id;

    let hp_before = s.view(0).unit(illusion).expect("illusion alive").hp;
    s.cast(0, AbilityId::LIFE_DRAIN, Target::Unit(illusion));
    s.advance(35);

    let after = s.view(0).unit(illusion);
    let survived_and_damaged = after.is_some_and(|u| u.hp > 0 && u.hp < hp_before);
    assert!(
        survived_and_damaged,
        "Life Drain must damage enemy illusions normally without instantly killing them (7.38): \
         hp_before={hp_before}, after={:?}",
        after.map(|u| u.hp)
    );
}

#[test]
fn pugna_oblivion_savant_allows_blink_during_town_portal_scroll_without_cancelling_tp() {
    let mut s = Scenario::duel(HeroId::PUGNA, HeroId::AXE);
    s.prepare(0);
    let blink = s.give(0, ItemId::BLINK_DAGGER);
    s.cheat(0, Cheat::Refresh);

    // Find an allied Radiant tower far from WEST to TP to.
    let tower = s
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::Tower)
        .expect("fixture: Radiant tower")
        .pos;

    s.use_item(0, ItemSlot::TOWN_PORTAL, Target::Pos(tower));
    s.advance(10);
    assert!(
        !s.view(0).teleports.is_empty(),
        "fixture: Pugna must be channeling Town Portal Scroll"
    );

    // Dota 7.36 Oblivion Savant: "Pugna can't use Life Drain during the Town Portal Scroll,
    // but still can Blink during it."
    s.use_item(0, blink, Target::Pos(WEST + Vec2::from_ints(0, 400)));
    s.advance(5);

    assert!(
        !s.view(0).teleports.is_empty(),
        "Oblivion Savant must let Pugna Blink during Town Portal Scroll without cancelling TP, but TP channel ended"
    );
}

#[test]
fn pugna_decrepify_on_debuff_immune_ally_does_not_disarm_them() {
    let mut s = Scenario::new(&[
        (Team::Radiant, HeroId::PUGNA),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    s.prepare(0);
    s.prepare(1);
    let bkb = s.give(1, item("item_black_king_bar"));
    s.place(1, WEST + Vec2::from_ints(150, 0));

    s.use_item(1, bkb, Target::None);
    s.advance(2);
    assert_ne!(
        s.hero(1).statuses.bits & StatusFlags::MAGIC_IMMUNE,
        0,
        "fixture: allied Axe must be Debuff Immune (BKB)"
    );

    let axe = s.handle(0, 1);
    s.cast(0, AbilityId::DECREPIFY, Target::Unit(axe));
    s.advance(10);

    // Dota 7.39e: "Ethereal form is not applied if the target is Debuff Immune."
    assert_eq!(
        s.hero(1).statuses.bits & StatusFlags::ETHEREAL,
        0,
        "fixture: BKB'd ally must not be Ethereal"
    );
    assert_eq!(
        s.hero(1).statuses.bits & StatusFlags::DISARMED,
        0,
        "Decrepify must not disarm a Debuff Immune ally when Ethereal form is not applied (7.39e), but Axe is DISARMED"
    );
}

// ---------------------------------------------------------------------------
// Shadow Shaman
// ---------------------------------------------------------------------------

#[test]
fn shadow_shaman_scepter_shackles_on_ally_does_not_stun_or_damage_ally() {
    let mut s = Scenario::new(&[
        (Team::Radiant, HeroId::SHADOW_SHAMAN),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    s.prepare(0);
    s.prepare(1);
    s.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    s.place(1, WEST + Vec2::from_ints(150, 0));
    s.place(2, WEST + Vec2::from_ints(2000, 0));

    let hp_before = s.hero(1).hp;
    let axe = s.handle(0, 1);
    s.cast(0, AbilityId::SHACKLES, Target::Unit(axe));
    s.advance(30);

    assert!(
        s.has_effect(1, EffectId::SHADOW_SHAMAN_SHACKLES),
        "fixture: allied Axe must be shackled by Scepter Shackles"
    );
    assert_eq!(
        s.hero(1).statuses.bits & StatusFlags::STUNNED,
        0,
        "Scepter Shackles on an ally must not stun the ally (7.38), but Axe has STUNNED set"
    );
    assert!(
        s.hero(1).hp >= hp_before,
        "Scepter Shackles on an ally must not damage the ally (hp_before={hp_before}, hp_after={})",
        s.hero(1).hp
    );
}

#[test]
fn shadow_shaman_scepter_shackles_ether_shock_does_not_damage_the_shackled_enemy() {
    let mut s = Scenario::duel(HeroId::SHADOW_SHAMAN, HeroId::AXE);
    s.prepare(0);
    s.prepare(1);
    s.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    s.place(1, WEST + Vec2::from_ints(150, 0));

    let axe = s.handle(0, 1);
    s.facts[0].clear();
    s.cast(0, AbilityId::SHACKLES, Target::Unit(axe));
    // Radial Ether Shock fires every 0.9s (27 ticks); advance 45 ticks past the first pulse.
    s.advance(45);

    let shock_hits_on_shackled = s.facts[0]
        .iter()
        .filter(|ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    target,
                    inflictor: Some(Inflictor::Ability(AbilityId::ETHER_SHOCK)),
                    ..
                } if *target == axe
            )
        })
        .count();
    assert_eq!(
        shock_hits_on_shackled, 0,
        "Scepter Shackles radial Ether Shock must not damage the shackled target itself (7.38), got {shock_hits_on_shackled} Ether Shock hits"
    );
}

// ---------------------------------------------------------------------------
// Tinker
// ---------------------------------------------------------------------------

#[test]
fn tinker_level_one_deploy_turrets_awards_five_gold_and_five_xp_bounty() {
    let mut s = Scenario::duel(HeroId::TINKER, HeroId::AXE);
    // Level 1 Deploy Turrets only. Keep Axe 500u away while turrets drop so Axe does not
    // auto-attack the 40-HP turret before we measure the kill bounty.
    s.learn(0, AbilityId::DEPLOY_TURRETS);
    s.cheat(0, Cheat::Refresh);
    s.place(1, WEST + Vec2::from_ints(500, 0));

    s.cast(
        0,
        AbilityId::DEPLOY_TURRETS,
        Target::Pos(WEST + Vec2::from_ints(80, 0)),
    );
    s.advance(30);
    let turret_unit = s
        .view(1)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
        .expect("fixture: Tinker Turret (WardCombat) spawned");
    let turret = turret_unit.id;
    let turret_def = &bota_core::heroes::tinker::TURRET_UNITS[0];
    assert_eq!(
        (turret_def.day_vision, turret_def.night_vision),
        (700, 700),
        "Tinker Turret KV vision must be 700/700"
    );

    let gold_before = s.view(1).players[1].gold.expect("Axe gold");
    let xp_before = s.view(1).players[1].xp;
    s.cheat(
        1,
        Cheat::Destroy {
            target: Target::Unit(turret),
        },
    );
    s.advance(1);

    let gold_gained = s.view(1).players[1].gold.expect("Axe gold") - gold_before;
    let xp_gained = s.view(1).players[1].xp - xp_before;
    // Dota 7.41: "Gold Bounty: 5/10/15/20. XP Bounty: 5/10/15/20."
    assert!(
        (5..=6).contains(&gold_gained) && xp_gained == 5,
        "Level 1 Deploy Turrets must award 5 gold and 5 XP (7.41 / npc_dota_tinker_turret1), got gold_gained={gold_gained}, xp_gained={xp_gained}"
    );
}

#[test]
fn tinker_deploy_turrets_target_range_is_not_widened_by_aoe_bonuses() {
    // Level 4 missile_target_range is 800 (no affected_by_aoe_increase in KV).
    // Place Axe 845u east of the actual east-most spawned turret (> 800 + 24 hull bound = 824
    // base reach, < 860 + 24 = 884 with Shiva's Guard +60 AoE bonus, and < 900 missile_range).
    let run_with_shiva = |give_shiva: bool| -> (i32, i32) {
        let mut s = Scenario::duel(HeroId::TINKER, HeroId::AXE);
        let open_mid = Vec2::from_ints(8400, 8400);
        s.place(0, open_mid);
        s.place(1, open_mid + Vec2::from_ints(2000, 0));
        s.prepare(0);
        s.prepare(1);
        if give_shiva {
            s.give(0, item("item_shivas_guard")); // +60 AoE bonus
        }
        s.cheat(0, Cheat::Refresh);

        let drop_pos = open_mid + Vec2::from_ints(100, 0);
        s.cast(0, AbilityId::DEPLOY_TURRETS, Target::Pos(drop_pos));
        s.advance(22);

        let east_turret_pos = s
            .view(0)
            .units
            .iter()
            .filter(|u| u.team == Team::Radiant && u.kind == UnitKind::WardCombat)
            .max_by_key(|u| u.pos.x.raw)
            .expect("fixture: deployed turrets spawned")
            .pos;
        let axe_target_pos = east_turret_pos + Vec2::from_ints(845, 0);
        s.place(1, axe_target_pos);
        let axe = s.handle(0, 1);
        s.cheat(
            0,
            Cheat::Control {
                target: Target::Unit(axe),
                control: ControlKind::Stun,
                ticks: 150,
            },
        );
        let actual_dx = (s.hero(1).pos.x.raw - east_turret_pos.x.raw) / bota_proto::Fixed::ONE.raw;
        assert!(
            (840..=850).contains(&actual_dx),
            "fixture: Axe must stand ~845u east of east-most turret (got dx={actual_dx})"
        );

        let hp_before = s.hero(1).hp;
        s.advance(110);
        (hp_before, s.hero(1).hp)
    };

    let (base_before, base_after) = run_with_shiva(false);
    assert_eq!(
        base_after, base_before,
        "fixture: without AoE bonus, 845u must be outside level-4 missile_target_range 800 (before={base_before}, after={base_after})"
    );
    let (shiva_before, shiva_after) = run_with_shiva(true);
    assert_eq!(
        shiva_after, shiva_before,
        "Deploy Turrets missile_target_range (800) has no affected_by_aoe_increase and must not acquire Axe at 845u with Shiva's Guard (before={shiva_before}, after={shiva_after})"
    );
}

// ---------------------------------------------------------------------------
// Scoped Items
// ---------------------------------------------------------------------------

#[test]
fn urn_of_shadows_gains_one_charge_when_owner_dies_with_zero_charges() {
    let mut s = Scenario::duel(HeroId::AXE, HeroId::SVEN);
    let urn = s.give(0, ItemId::URN_OF_SHADOWS);
    assert_eq!(
        s.hero(0).items[usize::from(urn.0)].expect("urn").charges,
        Some(0),
        "fixture: Urn starts at 0 charges"
    );

    let axe_for_sven = s.handle(1, 0);
    s.cheat(
        1,
        Cheat::Destroy {
            target: Target::Unit(axe_for_sven),
        },
    );
    s.advance(2);

    let kit = s.view(0).players[0]
        .kit
        .as_ref()
        .expect("fixture: dead Axe kit");
    let charges = kit.items[usize::from(urn.0)]
        .expect("Urn in dead kit")
        .charges
        .unwrap_or(0);
    // Dota 7.33: "If the owner dies with Urn having 0 charges, it now gains one."
    assert_eq!(
        charges, 1,
        "Empty Urn of Shadows must gain 1 charge when its owner dies (7.33), got {charges}"
    );
}

#[test]
fn urn_of_shadows_on_tempest_double_does_not_gain_charges_from_enemy_death() {
    let mut s = Scenario::duel(HeroId::ARC_WARDEN, HeroId::AXE);
    s.prepare(0);
    let urn = s.give(0, ItemId::URN_OF_SHADOWS);
    s.cheat(0, Cheat::Refresh);

    // Spawn Tempest Double near Axe, then teleport real Arc Warden > 2000u away.
    s.cast(
        0,
        AbilityId::TEMPEST_DOUBLE,
        Target::Pos(EAST - Vec2::from_ints(100, 0)),
    );
    s.advance(10);
    let double = s
        .view(0)
        .units
        .iter()
        .find(|u| {
            u.team == Team::Radiant && u.hero == Some(HeroId::ARC_WARDEN) && u.id != s.handle(0, 0)
        })
        .expect("fixture: Tempest Double spawned")
        .id;
    s.place(0, WEST - Vec2::from_ints(2500, 0));
    s.advance(2);

    let axe = s.handle(0, 1);
    s.cheat(
        0,
        Cheat::Destroy {
            target: Target::Unit(axe),
        },
    );
    s.advance(2);

    let double_urn_charges = s.view(0).unit(double).expect("Tempest Double alive").items
        [usize::from(urn.0)]
    .expect("Tempest Double Urn")
    .charges
    .unwrap_or(0);
    // Dota 7.36c: "Charges are no longer added when item is duplicated
    // (Meepo's Pack Rat, Arc Warden's Tempest Double)."
    assert_eq!(
        double_urn_charges, 0,
        "Duplicated Urn of Shadows on Arc Warden's Tempest Double must not gain death charges (7.36c), got {double_urn_charges}"
    );
}

#[test]
fn echo_sabre_procs_on_lone_druid_spirit_bear_attacks() {
    let mut s = Scenario::duel(HeroId::LONE_DRUID, HeroId::AXE);
    s.prepare(0);
    s.prepare(1);
    let echo = s.give(0, item("item_echo_sabre"));

    s.cast(0, AbilityId::SPIRIT_BEAR, Target::None);
    s.advance(15);
    let bear = s
        .view(0)
        .units
        .iter()
        .find(|u| u.team == Team::Radiant && u.kind == UnitKind::CreepHero)
        .expect("fixture: Spirit Bear spawned")
        .id;

    // Transfer Echo Sabre from Lone Druid to Spirit Bear.
    s.order(
        0,
        Order::Put {
            slot: echo,
            target: Target::Unit(bear),
        },
    );
    s.advance(10);
    let bear_echo = s
        .view(0)
        .unit(bear)
        .expect("bear")
        .items
        .iter()
        .position(|st| st.is_some_and(|it| it.id == item("item_echo_sabre")))
        .expect("fixture: Spirit Bear carries Echo Sabre");

    // Move Lone Druid away and order Spirit Bear to attack Axe.
    s.place(0, WEST - Vec2::from_ints(1500, 0));
    let axe = s.handle(0, 1);
    s.order_unit(
        0,
        Some(bear),
        Order::Attack {
            target: Target::Unit(axe),
        },
    );

    let mut echo_procced = false;
    for _ in 0..75 {
        s.advance(1);
        let cd = s
            .view(0)
            .unit(bear)
            .and_then(|u| u.items[bear_echo])
            .map_or(0, |it| it.cooldown_left);
        if cd > 0 || s.has_effect(1, EffectId::ECHO_SABRE_SLOW) {
            echo_procced = true;
            break;
        }
    }

    assert!(
        echo_procced,
        "Melee Lone Druid Spirit Bear carrying Echo Sabre must proc Echo Strike on attacks, but Echo Sabre never triggered"
    );
}

// ---------------------------------------------------------------------------
// Scoped Neutral Units
// ---------------------------------------------------------------------------

#[test]
fn player_controlled_prowler_shaman_procs_petrify_at_full_health() {
    let mut s = Scenario::duel(HeroId::AXE, HeroId::SVEN);
    s.prepare(0);
    s.prepare(1);
    let helm = s.give(0, ItemId::HELM_OF_THE_OVERLORD);

    let (shaman, shaman_pos) = s.spawn_camp_neutral(NeutralKind::ProwlerShaman);
    s.place(0, shaman_pos + Vec2::from_ints(150, 0));
    s.use_item(0, helm, Target::Unit(shaman));
    s.advance(5);

    // Move Axe away, place Sven next to the full-HP dominated Prowler Shaman, and attack.
    s.place(0, shaman_pos + Vec2::from_ints(2000, 0));
    s.place(1, shaman_pos + Vec2::from_ints(90, 0));
    let shaman_view = s.view(0).unit(shaman).expect("dominated Prowler Shaman");
    assert_eq!(
        shaman_view.hp, shaman_view.max_hp,
        "fixture: dominated Prowler Shaman must be at 100% HP"
    );

    let sven = s.handle(0, 1);
    s.order_unit(
        0,
        Some(shaman),
        Order::Attack {
            target: Target::Unit(sven),
        },
    );

    let mut petrified = false;
    for _ in 0..60 {
        s.advance(1);
        if s.hero(1).statuses.bits & StatusFlags::ROOTED != 0 {
            petrified = true;
            break;
        }
    }

    // Dota 7.39c: "Petrify: No longer has a health threshold restriction when the Shaman
    // is controlled by a player."
    assert!(
        petrified,
        "Player-controlled Ancient Prowler Shaman must proc Petrify at 100% HP (7.39c), but it never triggered"
    );
}

#[test]
fn prowler_shaman_petrify_roots_debuff_immune_enemy() {
    let mut s = Scenario::duel(HeroId::AXE, HeroId::SVEN);
    s.prepare(0);
    s.prepare(1);
    let helm = s.give(0, ItemId::HELM_OF_THE_OVERLORD);
    let bkb = s.give(1, item("item_black_king_bar"));

    let (shaman, shaman_pos) = s.spawn_camp_neutral(NeutralKind::ProwlerShaman);
    s.place(0, shaman_pos + Vec2::from_ints(150, 0));
    s.use_item(0, helm, Target::Unit(shaman));
    s.advance(5);

    // Drop Prowler Shaman below 90% HP so this isolates BKB piercing from the 90% threshold bug.
    s.order_unit(
        0,
        Some(shaman),
        Order::Cheat {
            cheat: Cheat::SetPools {
                health: 50,
                mana: 100,
            },
        },
    );
    s.place(0, shaman_pos + Vec2::from_ints(2000, 0));
    s.place(1, shaman_pos + Vec2::from_ints(90, 0));
    s.use_item(1, bkb, Target::None);
    s.advance(2);
    assert_ne!(
        s.hero(1).statuses.bits & StatusFlags::MAGIC_IMMUNE,
        0,
        "fixture: Sven must be Debuff Immune (BKB)"
    );

    let sven = s.handle(0, 1);
    s.order_unit(
        0,
        Some(shaman),
        Order::Attack {
            target: Target::Unit(sven),
        },
    );

    let mut rooted_through_bkb = false;
    for _ in 0..60 {
        s.advance(1);
        if s.hero(1).statuses.bits & StatusFlags::ROOTED != 0 {
            rooted_through_bkb = true;
            break;
        }
    }

    // KV spawnlord_master_freeze: SpellImmunityType = SPELL_IMMUNITY_ENEMIES_YES.
    assert!(
        rooted_through_bkb,
        "Ancient Prowler Shaman Petrify (SPELL_IMMUNITY_ENEMIES_YES) must root a Debuff Immune hero, but BKB suppressed the root"
    );
}

// ---------------------------------------------------------------------------
// Infrastructure: Replay Live == TeamProjector Parity
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Infrastructure: Client Order Legality vs Server Admission
// ---------------------------------------------------------------------------

#[test]
fn client_order_legality_does_not_certify_legal_when_server_rejects_ally_cast_in_riki_shard_smoke()
{
    let mut s = Scenario::new(&[
        (Team::Radiant, HeroId::ABADDON),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::RIKI),
    ]);
    s.prepare(0);
    s.prepare(1);
    s.prepare(2);
    // Dire Riki Aghanim's Shard Smoke Screen prevents enemies inside it from being targeted by allies.
    s.cheat(2, Cheat::ToggleUpgrade { scepter: false });
    let axe_spot = WEST + Vec2::from_ints(180, 0);
    s.place(1, axe_spot);
    s.place(2, WEST + Vec2::from_ints(360, 0));

    s.cast(2, AbilityId::SMOKE_SCREEN, Target::Pos(axe_spot));
    s.advance(12);
    assert_ne!(
        s.hero(1).statuses.bits & StatusFlags::SILENCED,
        0,
        "fixture: allied Axe must be inside Dire Riki's Shard Smoke Screen"
    );

    let axe = s.handle(0, 1);
    let order = s.cast_order(0, AbilityId::APHOTIC_SHIELD, Target::Unit(axe));
    let client_verdict = s.check_legality(0, order);
    let server_reject = s.issue(0, order);

    assert_eq!(
        server_reject,
        Some(RejectReason::WrongTargetKind),
        "fixture: server must reject allied Aphotic Shield on an ally inside enemy Riki Shard Smoke Screen"
    );
    assert_ne!(
        client_verdict,
        Verdict::Legal,
        "bota_client_core::OrderContext must never certify Legal when server rejects (client={client_verdict:?}, server={server_reject:?})"
    );
}
