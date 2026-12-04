//! Gameplay witnesses for Dota 7.42a build 6997, parity review part 12.

mod common;

use bota_core::{DOTA_ID, rules};
use bota_proto::{
    AbilityId, AbilitySlot, Cheat, ControlKind, EffectId, EntityId, EventKind, Fixed, HeroId,
    Inflictor, Order, OutgoingOrder, RejectReason, ServerMsg, StatusFlags, Target, Team, UnitKind,
    UnitView, Vec2, WorldView,
};
use bota_server::{game::OrderDelay, local::LocalMatch};

const WEST: Vec2 = Vec2::from_ints(8000, 5000);
const EAST: Vec2 = Vec2::from_ints(8250, 5000);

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
        let (game, opening) =
            LocalMatch::new(&config, &vec![OrderDelay::NONE; picks.len()]).expect("match starts");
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

    fn order(&mut self, seat: usize, order: Order) {
        let rejected = self.issue(seat, order);
        assert!(
            rejected.is_none(),
            "order {order:?} was rejected with {rejected:?}"
        );
    }

    fn issue(&mut self, seat: usize, order: Order) -> Option<RejectReason> {
        let tick = self.game.tick();
        let batch = [OutgoingOrder {
            seq: tick,
            seen: tick,
            unit: None,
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

    fn cast(&mut self, seat: usize, ability: AbilityId, target: Target) {
        self.order(seat, self.cast_order(seat, ability, target));
    }

    fn cast_order(&self, seat: usize, ability: AbilityId, target: Target) -> Order {
        let slot = self
            .hero(seat)
            .abilities
            .iter()
            .position(|entry| entry.id == ability && entry.level.is_some_and(|level| level > 0))
            .expect("learned ability is available");
        Order::Cast {
            slot: AbilitySlot(u8::try_from(slot).expect("HUD slot")),
            target,
        }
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

    fn cast_witness(&self, seat: usize, ability: AbilityId) -> bool {
        let own = self.handle(seat, seat);
        self.facts[seat].iter().any(|fact| {
            matches!(fact, EventKind::AbilityCast { caster, ability: cast }
                if *caster == own && *cast == ability)
        })
    }
}

#[test]
fn scepter_morph_phantom_strike_leaves_morphling_at_the_ordered_target() {
    let mut scenario = Scenario::new(&[
        (Team::Radiant, HeroId::MORPHLING),
        (Team::Dire, HeroId::PHANTOM_ASSASSIN),
        (Team::Dire, HeroId::AXE),
    ]);
    scenario.place(2, Vec2::from_ints(8600, 5000));
    scenario.prepare(0);
    scenario.prepare(1);
    scenario.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    let phantom_assassin = scenario.handle(0, 1);
    scenario.cast(0, AbilityId::MORPH, Target::Unit(phantom_assassin));
    scenario.advance(30);
    assert!(
        scenario.cast_witness(0, AbilityId::MORPH),
        "Morph took effect"
    );

    let before = scenario.hero(0).pos;
    scenario.cast(0, AbilityId::PHANTOM_STRIKE, Target::Unit(phantom_assassin));
    let mut ticks = 1;
    while scenario.hero(0).pos == before && ticks < 25 {
        scenario.advance(1);
        ticks += 1;
    }
    let landed = scenario.hero(0).pos;
    assert_ne!(landed, before, "the copied Phantom Strike moved Morphling");
    scenario.advance(25 - ticks);
    assert!(
        scenario.cast_witness(0, AbilityId::PHANTOM_STRIKE),
        "the copied Phantom Strike took effect"
    );
    let actual = scenario.hero(0).pos;
    let secondary = scenario.hero(2).pos;
    // 7.42a: Phantom Strike is excluded from Scepter echoes, so Morphling stays exactly where his own strike put him
    // (epsilon only for fixed-point rounding).
    assert!(
        actual.within(landed, Fixed::from_ratio(1, 100)),
        "7.42a excludes Phantom Strike from Scepter echoes. Expected Morphling to stay at his own landing {landed:?}, got {actual:?} with the second enemy at {secondary:?}"
    );
}

#[test]
fn disarmed_dazzle_deals_spell_damage_without_a_scepter_shadow_wave_attack() {
    let mut scenario = Scenario::duel(HeroId::DAZZLE, HeroId::AXE);
    scenario.prepare(0);
    scenario.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    scenario.cheat(
        0,
        Cheat::Control {
            target: Target::None,
            control: ControlKind::Disarm,
            ticks: 120,
        },
    );
    let dazzle = scenario.handle(0, 0);
    let axe = scenario.handle(0, 1);
    scenario.facts[0].clear();
    scenario.cast(0, AbilityId::SHADOW_WAVE, Target::Unit(dazzle));
    scenario.advance(30);
    assert_ne!(scenario.hero(0).statuses.bits & StatusFlags::DISARMED, 0);

    let wave = Some(Inflictor::Ability(AbilityId::SHADOW_WAVE));
    let damage: Vec<_> = scenario.facts[0]
        .iter()
        .filter_map(|fact| match fact {
            EventKind::Damaged {
                source: Some(source),
                target,
                amount,
                inflictor,
                ..
            } if (*source, *target) == (dazzle, axe) => Some((*amount, *inflictor)),
            _ => None,
        })
        .collect();
    assert!(
        damage
            .iter()
            .any(|&(amount, inflictor)| inflictor == wave && amount > 0),
        "Shadow Wave still deals spell damage while Dazzle is disarmed. Observed {damage:?}"
    );
    assert_eq!(
        damage
            .iter()
            .filter(|(_, inflictor)| inflictor.is_none())
            .count(),
        0,
        "Scepter Shadow Wave should perform zero attacks while Dazzle is disarmed. Observed damage {damage:?}"
    );
}

#[test]
fn scepter_shadow_wave_accepts_an_enemy_hero_as_its_primary_target() {
    let mut scenario = Scenario::duel(HeroId::DAZZLE, HeroId::AXE);
    scenario.prepare(0);
    scenario.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    let axe = scenario.handle(0, 1);
    let order = scenario.cast_order(0, AbilityId::SHADOW_WAVE, Target::Unit(axe));
    let rejected = scenario.issue(0, order);
    scenario.advance(25);
    assert!(
        scenario.cast_witness(0, AbilityId::SHADOW_WAVE),
        "Expected Scepter Shadow Wave to take effect when aimed at an enemy hero. Order rejection was {rejected:?}"
    );
}

#[test]
fn through_the_realm_cannot_pull_dazzles_rooted_body() {
    let mut scenario = Scenario::duel(HeroId::DAZZLE, HeroId::AXE);
    scenario.place(1, Vec2::from_ints(9000, 5000));
    scenario.prepare(0);
    scenario.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    scenario.cast(
        0,
        AbilityId::NOTHL_PROJECTION,
        Target::Pos(Vec2::from_ints(8400, 5000)),
    );
    scenario.advance(35);

    let body = scenario
        .view(0)
        .units
        .iter()
        .find(|unit| {
            unit.effects
                .iter()
                .any(|effect| effect.id == EffectId::NOTHL_PROJECTION_BODY)
        })
        .expect("Dazzle's body stays in the match")
        .id;
    scenario.cheat(
        0,
        Cheat::Control {
            target: Target::Unit(body),
            control: ControlKind::Root,
            ticks: 120,
        },
    );
    let body_before = scenario.view(0).unit(body).expect("body is visible");
    assert_ne!(body_before.statuses.bits & StatusFlags::ROOTED, 0);
    let start = body_before.pos;
    assert!(!scenario.hero(0).pos.within(start, Fixed::from_int(200)));

    let order = scenario.cast_order(0, AbilityId::THROUGH_THE_REALM, Target::None);
    scenario.issue(0, order);
    scenario.advance(12);
    let actual = scenario.view(0).unit(body).map(|unit| unit.pos);
    // 7.42 note: a rooted body cannot be pulled, so it stays exactly where it was; epsilon only for fixed-point rounding.
    assert!(
        actual.is_some_and(|at| at.within(start, Fixed::from_ratio(1, 100))),
        "Through the Realm should leave the rooted body at its original position {start:?}, got {actual:?}"
    );
}

#[test]
fn press_the_attack_keeps_each_overlapping_casts_movement_bonus() {
    let mut scenario = Scenario::new(&[
        (Team::Radiant, HeroId::LEGION_COMMANDER),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    scenario.place(1, Vec2::from_ints(8150, 5000));
    scenario.place(2, Vec2::from_ints(9200, 5000));
    scenario.prepare(0);
    let axe = scenario.handle(0, 1);
    let base = scenario.hero(1).move_speed;
    scenario.cast(0, AbilityId::PRESS_THE_ATTACK, Target::Unit(axe));
    scenario.advance(20);
    let single = scenario.hero(1).move_speed;
    assert!(
        single > base,
        "the first Press the Attack grants movement speed"
    );

    scenario.cheat(
        0,
        Cheat::RefreshHero {
            spells: true,
            health: false,
        },
    );
    scenario.facts[0].clear();
    scenario.cast(0, AbilityId::PRESS_THE_ATTACK, Target::Unit(axe));
    scenario.advance(20);
    assert!(scenario.cast_witness(0, AbilityId::PRESS_THE_ATTACK));
    let expected = single + (single - base);
    let actual = scenario.hero(1).move_speed;
    // KV `move_speed` percent per instance, added independently (7.41): base × (1 + 2p); only fixed-point rounding is tolerated.
    assert!(
        (actual - expected).abs() <= Fixed::from_ratio(1, 100),
        "Expected both Press the Attack casts to contribute movement speed (base {base:?}, one {single:?}, both {expected:?}), got {actual:?}"
    );
}

#[test]
fn scepter_press_the_attack_can_cleanse_an_ally_by_targeting_the_ground() {
    let mut scenario = Scenario::new(&[
        (Team::Radiant, HeroId::LEGION_COMMANDER),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    scenario.place(1, Vec2::from_ints(8350, 5000));
    scenario.place(2, Vec2::from_ints(9200, 5000));
    scenario.prepare(0);
    scenario.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    scenario.cheat(
        1,
        Cheat::Stun {
            target: Target::None,
            ticks: 150,
        },
    );
    assert_ne!(scenario.hero(1).statuses.bits & StatusFlags::STUNNED, 0);

    let order = scenario.cast_order(
        0,
        AbilityId::PRESS_THE_ATTACK,
        Target::Pos(Vec2::from_ints(8300, 5000)),
    );
    let rejected = scenario.issue(0, order);
    scenario.advance(20);
    let has_press_the_attack = scenario
        .hero(1)
        .effects
        .iter()
        .any(|effect| effect.id == EffectId::PRESS_THE_ATTACK);
    let stunned = scenario.hero(1).statuses.bits & StatusFlags::STUNNED != 0;
    assert_eq!(
        (has_press_the_attack, stunned),
        (true, false),
        "A ground-targeted Scepter Press the Attack should buff the nearby ally and strongly dispel their stun. Order rejection was {rejected:?}"
    );
}

#[test]
fn mars_dauntless_keeps_the_same_regen_when_an_allied_hero_arrives() {
    let mut scenario = Scenario::new(&[
        (Team::Radiant, HeroId::MARS),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
        (Team::Dire, HeroId::LION),
    ]);
    scenario.place(1, Vec2::from_ints(6500, 5000));
    scenario.place(3, Vec2::from_ints(8500, 5000));
    scenario.advance(4);
    let without_ally = scenario.hero(0).hp_regen;
    assert!(
        scenario
            .hero(0)
            .effects
            .iter()
            .any(|effect| effect.id == EffectId::MARS_DAUNTLESS)
    );

    scenario.place(1, Vec2::from_ints(7750, 5000));
    scenario.advance(4);
    let with_ally = scenario.hero(0).hp_regen;
    // 7.41 note: allies do not change the hostile-hero count, so regen is unchanged; epsilon only for fixed-point rounding.
    assert!(
        (with_ally - without_ally).abs() <= Fixed::from_ratio(1, 100),
        "Dauntless should keep the same HP regeneration with the same enemy heroes in range after an ally arrives: {without_ally:?} alone, {with_ally:?} with the ally"
    );
}

#[test]
fn scepter_morph_echo_hex_expires_before_the_primary_hex() {
    let mut scenario = Scenario::new(&[
        (Team::Radiant, HeroId::MORPHLING),
        (Team::Dire, HeroId::LION),
        (Team::Dire, HeroId::AXE),
    ]);
    scenario.place(2, Vec2::from_ints(8600, 5000));
    scenario.prepare(0);
    scenario.prepare(1);
    scenario.cheat(0, Cheat::ToggleUpgrade { scepter: true });
    let lion = scenario.handle(0, 1);
    scenario.cast(0, AbilityId::MORPH, Target::Unit(lion));
    scenario.advance(30);
    scenario.cast(0, AbilityId::HEX, Target::Unit(lion));
    scenario.advance(28);
    let remaining = |seat| {
        scenario
            .hero(seat)
            .effects
            .iter()
            .find(|effect| effect.id == EffectId::LION_VOODOO)
            .and_then(|effect| effect.ticks_left)
            .expect("Hex landed on the target")
    };
    let primary = remaining(1);
    let echo = remaining(2);
    assert!(
        echo < primary,
        "Expected the later, weaker Morph echoes to expire before the original Hex, got {echo} ticks remaining on the echo target and {primary} on the original target"
    );
}

const FUSE: u32 = 45;

#[test]
fn techies_shard_mad_does_no_damage_until_the_detonation_fuse_runs_out() {
    let mut scenario = Scenario::duel(HeroId::TECHIES, HeroId::AXE);
    scenario.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    scenario.cast(
        0,
        AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
        Target::Pos(WEST),
    );
    scenario.advance(36);
    assert!(scenario.cast_witness(0, AbilityId::MUTUALLY_ASSURED_DESTRUCTION));
    let axe = scenario.handle(0, 1);
    scenario.facts[0].clear();
    scenario.cast(0, AbilityId::FOCUSED_DETONATE, Target::None);
    // KV `explosion_delay` = 1.5 s = 45 ticks from the detonation tick (the cast step above).
    scenario.advance(FUSE - 1);
    assert!(scenario.cast_witness(0, AbilityId::FOCUSED_DETONATE));

    let mad_blasts = |scenario: &Scenario| {
        scenario.facts[0].iter().filter(|fact| {
            matches!(fact, EventKind::Damaged {
                target, amount, inflictor: Some(Inflictor::Ability(AbilityId::MUTUALLY_ASSURED_DESTRUCTION)), ..
            } if *target == axe && *amount > 0)
        }).count()
    };
    assert_eq!(
        mad_blasts(&scenario),
        0,
        "Expected zero M.A.D. blasts during the first {} ticks of its {FUSE}-tick fuse",
        FUSE - 1
    );
    scenario.advance(1);
    assert_eq!(
        mad_blasts(&scenario),
        1,
        "The planted M.A.D. should explode exactly {FUSE} ticks after detonation"
    );
}

#[test]
fn techies_shard_mad_stays_hidden_from_enemies_before_detonation() {
    let mut scenario = Scenario::duel(HeroId::TECHIES, HeroId::AXE);
    scenario.cheat(0, Cheat::ToggleUpgrade { scepter: false });
    scenario.cheat(0, Cheat::AllVision { on: false });
    assert!(scenario.view(1).unit(scenario.handle(1, 0)).is_some());
    let planting_site = Vec2::from_ints(8130, 5000);
    scenario.cast(
        0,
        AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
        Target::Pos(planting_site),
    );
    // 1 s cast point, then the barrel fades: on the 6997 server it was still visible to the enemy at 0.87 s of age and
    // hidden from 1.13 s on. Check it at 2 s of age, well past the fade.
    scenario.advance(30 + 60);
    assert!(
        scenario.cast_witness(0, AbilityId::MUTUALLY_ASSURED_DESTRUCTION),
        "M.A.D. was planted"
    );
    let barrel_at = |seat| {
        scenario
            .view(seat)
            .units
            .iter()
            .find(|unit| {
                unit.kind == UnitKind::WardCombat
                    && unit.team == Team::Radiant
                    && unit.pos.within(planting_site, Fixed::from_int(48))
            })
            .map(|unit| unit.pos)
    };
    assert!(
        barrel_at(0).is_some(),
        "the planted M.A.D. appears in its team's snapshot"
    );
    assert_eq!(
        barrel_at(1),
        None,
        "Expected no undetonated M.A.D. in the enemy snapshot without true sight"
    );
}

#[test]
fn io_tether_latch_stops_pulling_when_io_is_stunned() {
    let mut scenario = Scenario::new(&[
        (Team::Radiant, HeroId::WISP),
        (Team::Radiant, HeroId::AXE),
        (Team::Dire, HeroId::SVEN),
    ]);
    scenario.place(1, Vec2::from_ints(9050, 5000));
    scenario.place(2, Vec2::from_ints(9850, 5000));
    scenario.prepare(0);
    let axe = scenario.handle(0, 1);
    let origin = scenario.hero(0).pos;
    scenario.cast(0, AbilityId::WISP_TETHER, Target::Unit(axe));
    scenario.advance(2);
    let before_stun = scenario.hero(0).pos;
    assert_ne!(origin, before_stun, "Tether started to pull Io");
    assert!(
        !before_stun.within(scenario.hero(1).pos, Fixed::from_int(500)),
        "Io still has room to be pulled"
    );
    scenario.cheat(
        0,
        Cheat::Stun {
            target: Target::None,
            ticks: 60,
        },
    );
    let stunned_at = scenario.hero(0).pos;
    scenario.advance(8);
    assert_ne!(scenario.hero(0).statuses.bits & StatusFlags::STUNNED, 0);
    let after = scenario.hero(0).pos;
    // 7.22 note: a stun interrupts the latch pull, so Io stays exactly where the stun found him; epsilon only for fixed-point rounding.
    assert!(
        after.within(stunned_at, Fixed::from_ratio(1, 100)),
        "Expected Io's position to stay at {stunned_at:?} after the stun interrupted Tether's pull, got {after:?}"
    );
}
