//! Cast start: a caster that has to turn to its aim begins the cast while still coming round.
//!
//! Dota's server settles once, the first tick the cast is in reach, how far off its aim the
//! caster may still be and begin: the further round it was ordered, and the faster it turns, the
//! further off. The cast begins on the first tick that starts within that. The ticks below are
//! Dota's own, from a probe that orders one cast at a point `degrees` round from the caster's
//! facing and reads the tick its cast begins (a Blink Dagger moves the hero, a Meat Hook's cast
//! point opens); the held gaps are from a second probe that sets the caster's facing to `held`
//! degrees short of the point every tick and bisects `held` to the one the cast still begins at
//! (Dota 7.42a build 6997).
//!
//! Held casts: what becomes of a cast that goes off at once when a stun, a channel or another order
//! comes in its way (Dota 7.42a build 7029, headless server).
#![expect(
    clippy::float_arithmetic,
    reason = "the probe's angles are measured in degrees, to a hundredth"
)]

use dotaoss_core::facing_towards;
use dotaoss_proto::{
    AbilityId, Angle, AttackTarget, EffectId, HeroId, ItemId, ItemSlot, NavTarget, Order,
    QueueMode, RejectReason, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::support::*;
use crate::game::{Command, Entity, TrustedCommand, UnitOrder, World, wire_id};

const START: Vec2 = Vec2::from_ints(6000, 6000);

/// The brads of `degrees`, to the nearest.
fn brads_nearest(degrees: f64) -> u16 {
    (degrees * 65536.0 / 360.0).round() as i32 as u16
}

/// A hero with a Blink Dagger in its first slot, facing `degrees` round from a point due east of
/// it, and that point.
fn blinker(hero_id: HeroId, degrees: f64) -> (World, Entity, Vec2) {
    let mut world = World::new(&crate::KITS);
    let hero = seated_hero(&mut world, START, hero_id);
    world.transform.get_mut(hero).expect("alive").facing = Angle {
        brads: brads_nearest(-degrees),
    };
    hand_item(&mut world, hero, ItemId::BLINK_DAGGER, 0);
    world.settle();
    (world, hero, START + Vec2::from_ints(700, 0))
}

fn blink_order(spot: Vec2) -> Order {
    Order::Use {
        slot: ItemSlot::of::<0>(),
        target: Target::Pos(spot),
    }
}

/// The tick a hero ordered to blink `degrees` round goes when its facing is set `held` degrees
/// short of the point every tick after the order, as the probe does; none if it has not gone in
/// six ticks.
fn blink_start_held(hero_id: HeroId, degrees: i32, held_brads: u16) -> Option<u32> {
    let (mut world, hero, spot) = blinker(hero_id, f64::from(degrees));
    let start = world.pos(hero).expect("alive");
    seat_order(&mut world, blink_order(spot));
    for tick in 2..=6 {
        if world.pos(hero) != Some(start) {
            return Some(tick - 1);
        }
        let aim = facing_towards(world.pos(hero).expect("alive"), spot);
        world.transform.get_mut(hero).expect("alive").facing = Angle {
            brads: aim.brads.wrapping_sub(held_brads),
        };
        world.step();
    }
    (world.pos(hero) != Some(start)).then_some(6)
}

fn brads_of_degrees(degrees: f64, round_up: bool) -> u16 {
    let brads = degrees * 65536.0 / 360.0;
    (if round_up {
        brads.ceil()
    } else {
        brads.floor()
    }) as u16
}

/// How far the probe's brackets may be off, in degrees: a frame that comes late in a loaded
/// server moves one trial's reading by that much, and the same gap read twice shows it.
const PROBE_NOISE_DEGREES: f64 = 0.1;

/// Dota's server: how far short of its point a hero's facing is held, in degrees, from the
/// largest gap the Blink Dagger still goes at, on the first tick after the held one, to the
/// smallest it does not go at in six ticks. Measured for each (hero, degrees round) as a bracket.
#[test]
fn a_blink_goes_at_the_held_gap_dotas_server_measured_and_not_beyond_it() {
    for (hero_id, degrees, goes_at, holds_at) in [
        (HeroId::JUGGERNAUT, 20, 18.281, 18.291),
        (HeroId::JUGGERNAUT, 30, 23.921, 23.936),
        (HeroId::JUGGERNAUT, 45, 32.388, 32.410),
        (HeroId::JUGGERNAUT, 60, 41.191, 41.221),
        (HeroId::JUGGERNAUT, 75, 49.988, 50.024),
        (HeroId::JUGGERNAUT, 90, 58.799, 58.843),
        (HeroId::JUGGERNAUT, 112, 71.094, 71.148),
        (HeroId::JUGGERNAUT, 135, 83.979, 84.045),
        (HeroId::JUGGERNAUT, 157, 96.898, 96.975),
        (HeroId::JUGGERNAUT, 175, 107.410, 107.495),
        (HeroId::PUDGE, 20, 18.672, 18.682),
        (HeroId::PUDGE, 30, 24.756, 24.771),
        (HeroId::PUDGE, 45, 33.882, 33.904),
        (HeroId::PUDGE, 60, 43.359, 43.389),
        (HeroId::PUDGE, 75, 52.881, 52.917),
        (HeroId::PUDGE, 90, 62.314, 62.358),
        (HeroId::PUDGE, 112, 75.852, 75.906),
        (HeroId::PUDGE, 135, 89.978, 90.044),
        (HeroId::PUDGE, 157, 103.721, 103.798),
        (HeroId::PUDGE, 175, 115.015, 115.100),
        (HeroId::MARS, 20, 19.072, 19.082),
        (HeroId::MARS, 30, 25.605, 25.620),
        (HeroId::MARS, 45, 35.398, 35.420),
        (HeroId::MARS, 60, 45.586, 45.615),
        (HeroId::MARS, 75, 55.774, 55.811),
        (HeroId::MARS, 90, 65.962, 66.006),
        (HeroId::MARS, 112, 80.664, 80.719),
        (HeroId::MARS, 135, 95.977, 96.042),
        (HeroId::MARS, 157, 110.621, 110.697),
        (HeroId::MARS, 175, 122.620, 122.705),
        (HeroId::SHADOW_FIEND, 20, 19.473, 19.482),
        (HeroId::SHADOW_FIEND, 30, 26.440, 26.455),
        (HeroId::SHADOW_FIEND, 45, 36.892, 36.914),
        (HeroId::SHADOW_FIEND, 60, 47.783, 47.813),
        (HeroId::SHADOW_FIEND, 75, 58.667, 58.704),
        (HeroId::SHADOW_FIEND, 90, 69.565, 69.609),
        (HeroId::SHADOW_FIEND, 112, 85.422, 85.477),
        (HeroId::SHADOW_FIEND, 135, 101.975, 102.041),
        (HeroId::SHADOW_FIEND, 157, 117.520, 117.597),
        (HeroId::SHADOW_FIEND, 175, 130.225, 130.310),
        (HeroId::KEZ, 20, 19.863, 19.873),
        (HeroId::KEZ, 30, 27.275, 27.290),
        (HeroId::KEZ, 45, 38.386, 38.408),
        (HeroId::KEZ, 60, 49.980, 50.010),
        (HeroId::KEZ, 75, 61.597, 61.633),
        (HeroId::KEZ, 90, 73.169, 73.213),
        (HeroId::KEZ, 112, 90.180, 90.234),
        (HeroId::KEZ, 135, 107.974, 108.040),
        (HeroId::KEZ, 157, 124.419, 124.496),
        (HeroId::KEZ, 175, 137.830, 137.915),
    ] {
        let (goes_at, holds_at) = (
            goes_at - PROBE_NOISE_DEGREES,
            holds_at + PROBE_NOISE_DEGREES,
        );
        assert_eq!(
            blink_start_held(hero_id, degrees, brads_of_degrees(goes_at, false)),
            Some(2),
            "{hero_id:?} held {goes_at} degrees short of a point {degrees} round"
        );
        assert_eq!(
            blink_start_held(hero_id, degrees, brads_of_degrees(holds_at, true)),
            None,
            "{hero_id:?} held {holds_at} degrees short of a point {degrees} round"
        );
    }
}

const KING_BAR: u8 = 0;
const PHASE_BOOTS: u8 = 1;
const BLADE_MAIL: u8 = 2;
const PIPE: u8 = 3;
const BLINK: u8 = 4;
const HAMMER: u8 = 5;
const STOP: Order = Order::Move {
    target: NavTarget::None,
};
const HOLD: Order = Order::Attack {
    target: AttackTarget::None,
};
const WALK: Order = Order::Move {
    target: NavTarget::Pos(Vec2::from_ints(9000, 9600)),
};

/// An order of the held hero's seat and the tick it is given on, counted from the first.
type Given = (u32, Order, QueueMode);

fn now(tick: u32, order: Order) -> Given {
    (tick, order, QueueMode::Now)
}

fn use_slot(slot: u8) -> Order {
    Order::Use {
        slot: ItemSlot::new(slot).expect("a bag slot"),
        target: Target::None,
    }
}

fn blink_to(dx: i32, dy: i32) -> Order {
    Order::Use {
        slot: ItemSlot::of::<BLINK>(),
        target: Target::Pos(Vec2::from_ints(9000 + dx, 9000 + dy)),
    }
}

/// A hero with a Black King Bar, Phase Boots, a Blade Mail, a Pipe of Insight, a Blink Dagger and
/// a Meteor Hammer, whom two enemy Lions stand ready to stun.
struct HeldHero {
    f: HeroTestFixture,
    ticks: u32,
    /// The tick each item went off on, by its slot.
    used: [Option<u32>; 6],
    /// Whether the hero ended each tick stunned.
    stunned: Vec<bool>,
}

impl HeldHero {
    fn new(hero: HeroId) -> Self {
        let mut f = HeroTestFixture::new(hero, 900);
        for (seat, dy) in [(2, 400), (3, -400)] {
            let lion = f.spawn_seated(seat, Team::Dire, HeroId::LION, (400, dy));
            f.set_level_and_skills(lion, 10, [4]);
            f.world.fill_pools(lion);
            f.world.set_order(lion, UnitOrder::Stand);
        }
        f.world.set_order(f.foe, UnitOrder::Stand);
        for (slot, key) in [
            (KING_BAR, "item_black_king_bar"),
            (PHASE_BOOTS, "item_phase_boots"),
            (BLADE_MAIL, "item_blade_mail"),
            (PIPE, "item_pipe"),
            (BLINK, "item_blink"),
            (HAMMER, "item_meteor_hammer"),
        ] {
            give_item_key(&mut f.world, f.hero, usize::from(slot), key);
        }
        f.set_level_and_skills(f.hero, 25, [4, 4, 4, 3]);
        f.world.fill_pools(f.hero);
        Self {
            f,
            ticks: 0,
            used: [None; 6],
            stunned: Vec::new(),
        }
    }

    /// The Lion of `seat` casts his Earth Spike, whose wave strikes before the tick's casts go off,
    /// and a tick runs.
    fn send_spikes(&mut self, seat: u8) {
        let on = Target::Unit(wire_id(self.f.hero));
        self.f.cast(seat, 0, on);
        self.note();
    }

    /// Runs `ticks` more, the seat's orders given as they come due.
    fn run(&mut self, orders: &[Given], ticks: u32) {
        for _ in 0..ticks {
            let commands: Vec<TrustedCommand> = orders
                .iter()
                .filter(|(at, ..)| *at == self.ticks)
                .map(|&(_, order, queue)| {
                    Command::unit(SlotId::of::<0>(), None, order, queue, self.ticks).into()
                })
                .collect();
            self.f.world.advance_trusted(&commands);
            assert!(
                self.f.world.refused.is_empty(),
                "{commands:?} refused: {:?}",
                self.f.world.refused
            );
            self.note();
        }
    }

    fn note(&mut self) {
        let hero = self.f.hero;
        let bag = self.f.world.inventory.get(hero).expect("a bag");
        for (slot, used) in self.used.iter_mut().enumerate() {
            if used.is_none() && bag.slots[slot].is_some_and(|held| held.cooldown > 0) {
                *used = Some(self.ticks);
            }
        }
        self.stunned.push(self.f.world.held(hero));
        self.ticks += 1;
    }

    fn at(&self) -> Vec2 {
        self.f.pos(self.f.hero)
    }
}

/// The tick the Earth Spike cast on the first strikes on, and the one its stun is over on.
fn one_stun(hero: HeroId) -> (u32, u32) {
    let mut held = HeldHero::new(hero);
    held.send_spikes(2);
    held.run(&[], 120);
    let landing = held.stunned.iter().position(|&stunned| stunned);
    let landing = landing.expect("the spikes strike");
    let over = held.stunned[landing..].iter().position(|&stunned| !stunned);
    let over = landing + over.expect("the stun ends");
    (landing as u32, over as u32)
}

/// A hero stunned once and given `orders`, left alone long after.
fn stunned_and_given(hero: HeroId, orders: &[Given]) -> HeldHero {
    let mut held = HeldHero::new(hero);
    held.send_spikes(2);
    held.run(orders, 140);
    held
}

#[test]
fn a_cast_caught_by_a_stun_goes_off_on_the_tick_the_stun_ends() {
    let (landing, over) = one_stun(HeroId::DRAGON_KNIGHT);
    for given in landing - 1..=over + 1 {
        let held = stunned_and_given(HeroId::DRAGON_KNIGHT, &[now(given, use_slot(KING_BAR))]);
        let expected = if given < landing {
            given
        } else {
            given.max(over)
        };
        assert_eq!(
            held.used[usize::from(KING_BAR)],
            Some(expected),
            "given on tick {given}, stunned on {landing}..{over}"
        );
    }
}

#[test]
fn a_stop_or_a_hold_given_in_a_stun_takes_away_the_cast_it_holds() {
    let (landing, over) = one_stun(HeroId::DRAGON_KNIGHT);
    for halt in [STOP, HOLD] {
        // The stun lands on the very tick of the first order, and holds the second from the start.
        for given in [landing, landing + 1] {
            for halted in [landing + 1, over] {
                let orders = [now(given, use_slot(KING_BAR)), now(halted, halt)];
                let held = stunned_and_given(HeroId::DRAGON_KNIGHT, &orders);
                assert_eq!(
                    held.used[usize::from(KING_BAR)],
                    None,
                    "given on tick {given}, {halt:?} on {halted}"
                );
            }
        }
    }
}

#[test]
fn a_walk_or_an_attack_given_in_a_stun_stands_in_the_place_of_the_cast_it_holds() {
    let (landing, over) = one_stun(HeroId::DRAGON_KNIGHT);
    let foe = wire_id(HeldHero::new(HeroId::DRAGON_KNIGHT).f.foe);
    let attack = Order::Attack {
        target: AttackTarget::Unit(foe),
    };
    for body in [WALK, attack] {
        for given in [landing, landing + 1] {
            let orders = [now(given, use_slot(KING_BAR)), now(landing + 2, body)];
            let mut held = HeldHero::new(HeroId::DRAGON_KNIGHT);
            held.send_spikes(2);
            held.run(&orders, over);
            let from = held.at();
            held.run(&orders, 40);
            assert_eq!(
                held.used[usize::from(KING_BAR)],
                None,
                "given on tick {given}"
            );
            assert_ne!(held.at(), from, "{body:?} is carried out after the stun");
        }
    }
}

#[test]
fn casts_given_around_the_end_of_a_stun_all_go_off_one_a_tick() {
    let (landing, over) = one_stun(HeroId::DRAGON_KNIGHT);
    for given in over - 2..=over + 3 {
        let orders = [
            now(landing + 2, use_slot(KING_BAR)),
            now(given, use_slot(PHASE_BOOTS)),
        ];
        let held = stunned_and_given(HeroId::DRAGON_KNIGHT, &orders);
        assert_eq!(
            held.used[..2],
            [Some(over), Some(given.max(over + 1))],
            "the Phase Boots given on tick {given}, the stun over on {over}"
        );
    }
}

#[test]
fn a_cast_nothing_holds_leaves_the_one_a_stun_holds_to_go_off() {
    let (landing, _) = one_stun(HeroId::ABADDON);
    let borrowed_time = Order::Cast {
        slot: HeldHero::new(HeroId::ABADDON)
            .f
            .projected_slot(AbilityId::BORROWED_TIME),
        target: Target::None,
    };
    for given in [landing, landing + 1] {
        for freed in [landing + 1, landing + 4] {
            let orders = [now(given, use_slot(KING_BAR)), now(freed, borrowed_time)];
            let held = stunned_and_given(HeroId::ABADDON, &orders);
            assert!(
                !held.stunned[freed as usize],
                "Borrowed Time dispels the stun on tick {freed}"
            );
            assert_eq!(
                held.used[usize::from(KING_BAR)],
                Some(freed),
                "given on tick {given}, Borrowed Time on {freed}"
            );
        }
    }
}

#[test]
fn a_second_stun_does_not_lose_the_cast_the_first_holds() {
    let (landing, over) = one_stun(HeroId::DRAGON_KNIGHT);
    let mut caught_again = 0;
    for second in over - landing - 2..=over - landing + 2 {
        let orders = [now(landing + 2, use_slot(KING_BAR))];
        let mut held = HeldHero::new(HeroId::DRAGON_KNIGHT);
        held.send_spikes(2);
        held.run(&orders, second - 1);
        held.send_spikes(3);
        held.run(&orders, 160);
        let used = held.used[usize::from(KING_BAR)];
        let used = used.unwrap_or_else(|| panic!("lost behind the spikes cast on tick {second}"));
        assert!(!held.stunned[used as usize], "went off in a stun");
        assert!(
            held.stunned[used as usize - 1],
            "went off late behind the spikes cast on tick {second}"
        );
        caught_again += u32::from(used > over);
    }
    assert!(
        caught_again > 0,
        "the second spikes strike before the first stun ends"
    );
}

#[test]
fn casts_given_in_one_tick_all_go_off_whatever_is_ordered_after_them() {
    let foe = wire_id(HeldHero::new(HeroId::DRAGON_KNIGHT).f.foe);
    let attack = Order::Attack {
        target: AttackTarget::Unit(foe),
    };
    for last in [
        None,
        Some(STOP),
        Some(HOLD),
        Some(WALK),
        Some(attack),
        Some(blink_to(300, 0)),
    ] {
        let mut orders = vec![
            now(0, use_slot(KING_BAR)),
            now(0, use_slot(PHASE_BOOTS)),
            now(0, use_slot(BLADE_MAIL)),
        ];
        orders.extend(last.map(|order| now(0, order)));
        let mut held = HeldHero::new(HeroId::DRAGON_KNIGHT);
        held.run(&orders, 10);
        assert_eq!(held.used[..3], [Some(0); 3], "{last:?} after them");
        assert_eq!(
            held.used[usize::from(BLINK)].is_some(),
            last == Some(blink_to(300, 0))
        );
    }
}

/// Switch Discipline trades what stands on Kez's bar. Falcon Rush given behind it in the same tick
/// has left the bar when its turn comes and is refused, as one taken up from the queue is.
#[test]
fn a_cast_is_refused_once_one_given_before_it_in_the_tick_took_its_ability_off_the_bar() {
    let switch = |f: &HeroTestFixture| Order::Cast {
        slot: f.projected_slot(AbilityId::SWITCH_DISCIPLINE),
        target: Target::None,
    };
    let rush = |f: &HeroTestFixture| Order::Cast {
        slot: f.projected_slot(AbilityId::FALCON_RUSH),
        target: Target::None,
    };
    // Kez with the Sais in hand is given two orders in one tick. Which were refused, by their
    // place, and whether Falcon Rush and the Black King Bar went off.
    let given = |orders: fn(Order, Order) -> [Order; 2]| {
        let mut f = HeroTestFixture::new(HeroId::KEZ, 900);
        // Falcon Rush has the rank of the skill it trades places with.
        f.set_level_and_skills(f.hero, 12, [1]);
        give_item_key(
            &mut f.world,
            f.hero,
            usize::from(KING_BAR),
            "item_black_king_bar",
        );
        f.cast_hero_projected(AbilityId::SWITCH_DISCIPLINE, Target::None);
        let book = f.world.abilities.get_mut(f.hero).expect("a book");
        for held in &mut book.slots {
            held.cooldown = 0;
        }
        let commands: Vec<TrustedCommand> = orders(switch(&f), rush(&f))
            .into_iter()
            .zip(0..)
            .map(|(order, seq)| {
                Command::unit(SlotId::of::<0>(), None, order, QueueMode::Now, seq).into()
            })
            .collect();
        f.world.advance_trusted(&commands);
        let refused: Vec<_> = f
            .world
            .refused
            .iter()
            .map(|no| (no.seq, no.reason))
            .collect();
        let rushed = f.world.has_effect(f.hero, EffectId::FALCON_RUSH);
        let bag = f.world.inventory.get(f.hero).expect("a bag");
        let barred = bag.slots[usize::from(KING_BAR)].is_some_and(|held| held.cooldown > 0);
        (refused, rushed, barred)
    };
    assert_eq!(
        given(|switch, rush| [switch, rush]),
        (vec![(1, RejectReason::EmptySlot)], false, false),
        "Falcon Rush behind the switch"
    );
    assert_eq!(
        given(|switch, rush| [rush, switch]),
        (Vec::new(), true, false),
        "Falcon Rush ahead of the switch"
    );
    assert_eq!(
        given(|switch, _| [switch, use_slot(KING_BAR)]),
        (Vec::new(), false, true),
        "an item behind the switch"
    );
}

#[test]
fn an_order_to_the_body_takes_away_the_casts_still_due_after_a_stun() {
    let (landing, over) = one_stun(HeroId::DRAGON_KNIGHT);
    let held_casts = [
        now(landing + 1, use_slot(KING_BAR)),
        now(landing + 2, use_slot(PHASE_BOOTS)),
        now(landing + 3, use_slot(BLADE_MAIL)),
    ];
    for order in [STOP, HOLD, WALK, blink_to(300, 0)] {
        let mut orders = held_casts.to_vec();
        orders.push(now(over + 1, order));
        let held = stunned_and_given(HeroId::DRAGON_KNIGHT, &orders);
        assert_eq!(held.used[..3], [Some(over), None, None], "{order:?}");
    }
    // One that goes off at once goes beside them.
    let mut orders = held_casts.to_vec();
    orders.push(now(over + 1, use_slot(PIPE)));
    let held = stunned_and_given(HeroId::DRAGON_KNIGHT, &orders);
    assert_eq!(
        held.used[..4],
        [Some(over), Some(over + 1), Some(over + 2), Some(over + 1)]
    );
}

/// A hero five ticks into the channel of its Meteor Hammer.
fn channelling_hero(hero: HeroId) -> HeldHero {
    let mut held = HeldHero::new(hero);
    // With no enemy near it stays where its orders leave it.
    for seat in 1..held.f.world.seats.len() {
        let enemy = held.f.world.seats[seat].unit.expect("stands");
        held.f.world.transform.get_mut(enemy).expect("stands").pos = Vec2::from_ints(3000, 3000);
    }
    let hammer = Order::Use {
        slot: ItemSlot::of::<HAMMER>(),
        target: Target::Pos(Vec2::from_ints(9300, 9000)),
    };
    held.run(&[now(0, hammer)], 20);
    assert!(
        held.f.world.is_channelling(held.f.hero),
        "the hammer channels"
    );
    held
}

#[test]
fn a_cast_that_ends_a_channel_takes_away_what_waited_for_it() {
    let mut held = channelling_hero(HeroId::ABADDON);
    let borrowed_time = Order::Cast {
        slot: held.f.projected_slot(AbilityId::BORROWED_TIME),
        target: Target::None,
    };
    let orders = [
        (20, use_slot(KING_BAR), QueueMode::ReplaceQueued),
        (21, WALK, QueueMode::Append),
        now(23, borrowed_time),
    ];
    let from = held.at();
    held.run(&orders, 60);
    assert!(!held.f.world.is_channelling(held.f.hero));
    assert_eq!(held.used[usize::from(KING_BAR)], None);
    assert_eq!(held.at(), from, "the queued walk went with the channel");
}

/// What a stun does not stop waits for no channel either, whatever lets it through the stun and
/// though its player asks for the wait.
#[test]
fn what_is_cast_through_a_stun_ends_the_channel_it_is_asked_to_wait_for() {
    for (hero, ability, upgraded) in [
        (HeroId::ABADDON, AbilityId::BORROWED_TIME, true),
        (HeroId::URSA, AbilityId::URSA_ENRAGE, true),
        (HeroId::URSA, AbilityId::URSA_ENRAGE, false),
        (HeroId::TROLL_WARLORD, AbilityId::BATTLE_TRANCE, true),
        (HeroId::TROLL_WARLORD, AbilityId::BATTLE_TRANCE, false),
    ] {
        let mut held = channelling_hero(hero);
        let unit = held.f.hero;
        let book = held.f.world.abilities.get_mut(unit).expect("a book");
        let known = book.slots.iter_mut().find(|slot| slot.id == ability);
        known.expect("the ability").level = 3;
        if upgraded && hero == HeroId::URSA {
            grant_scepter(&mut held.f.world, unit);
        }
        if upgraded && hero == HeroId::TROLL_WARLORD {
            // His level 25 talent among them.
            let book = held.f.world.abilities.get_mut(unit).expect("a book");
            for talent in (0..8).filter_map(TalentSlot::new) {
                book.talents = book.talents.with(talent).unwrap_or(book.talents);
            }
        }
        let cast = Order::Cast {
            slot: held.f.projected_slot(ability),
            target: Target::None,
        };
        let orders = [
            (20, use_slot(KING_BAR), QueueMode::ReplaceQueued),
            (22, cast, QueueMode::ReplaceQueued),
        ];
        held.run(&orders, 5);
        assert_eq!(
            held.f.world.is_channelling(unit),
            !upgraded,
            "{ability:?}, upgraded: {upgraded}"
        );
        held.run(&orders, 120);
        assert_eq!(
            held.used[usize::from(KING_BAR)].is_some(),
            !upgraded,
            "{ability:?}, upgraded: {upgraded}"
        );
    }
}

#[test]
fn a_cast_that_waits_for_a_channel_leaves_the_other_casts_that_wait() {
    let waits = |tick, order| (tick, order, QueueMode::ReplaceQueued);
    for (orders, used, spot) in [
        // Aimed again, a Blink Dagger takes its own place alone.
        (
            vec![
                waits(20, use_slot(KING_BAR)),
                waits(21, blink_to(0, 300)),
                waits(22, blink_to(300, 0)),
            ],
            [KING_BAR, BLINK].as_slice(),
            Vec2::from_ints(9300, 9000),
        ),
        // Given again, a Black King Bar goes off once, after the pipe.
        (
            vec![
                waits(20, use_slot(KING_BAR)),
                waits(21, use_slot(PIPE)),
                waits(22, use_slot(KING_BAR)),
            ],
            [PIPE, KING_BAR].as_slice(),
            Vec2::from_ints(9000, 9000),
        ),
        // A walk takes the place of everything.
        (
            vec![
                waits(20, use_slot(KING_BAR)),
                waits(21, blink_to(300, 0)),
                waits(22, WALK),
            ],
            [].as_slice(),
            Vec2::from_ints(9000, 9600),
        ),
        // And a cast that of a walk, but not that of a cast before the walk.
        (
            vec![
                waits(20, use_slot(KING_BAR)),
                (21, WALK, QueueMode::Append),
                waits(22, blink_to(300, 0)),
            ],
            [KING_BAR, BLINK].as_slice(),
            Vec2::from_ints(9300, 9000),
        ),
    ] {
        let mut held = channelling_hero(HeroId::DRAGON_KNIGHT);
        held.run(&orders, 180);
        let went_off: Vec<u32> = used
            .iter()
            .map(|&slot| held.used[usize::from(slot)].expect("it goes off"))
            .collect();
        assert!(
            went_off.is_sorted_by(|one, next| one < next),
            "{orders:?} went off on ticks {went_off:?}"
        );
        for slot in [KING_BAR, PHASE_BOOTS, PIPE, BLINK] {
            assert_eq!(
                held.used[usize::from(slot)].is_some(),
                used.contains(&slot),
                "slot {slot} after {orders:?}"
            );
        }
        assert_eq!(held.at(), spot, "{orders:?}");
    }
}
