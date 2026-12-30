use dotaoss_bot::StockBot;
use dotaoss_bot_sdk::{Bot, BotError, Commands, Turn};
use dotaoss_gym::{GymError, MatchSpec, Player, Privileged, Seated, play_match};
use dotaoss_proto::{HeroId, Pick, SlotId, Team};

fn match_spec() -> MatchSpec {
    let picks = [Team::Radiant, Team::Dire]
        .into_iter()
        .enumerate()
        .map(|(slot, team)| Pick {
            slot: SlotId::new(slot as u8).expect("slot"),
            hero: HeroId::SHADOW_FIEND,
            team,
        })
        .collect();
    MatchSpec::solo_mid(picks, 123, 12)
}

struct Probe {
    seats: Vec<SlotId>,
    draws: Vec<u64>,
    fail: bool,
}

impl Probe {
    fn single(slot: u8) -> Self {
        Self {
            seats: vec![SlotId::new(slot).expect("slot")],
            draws: vec![],
            fail: false,
        }
    }
}

impl Bot for Probe {
    fn seats(&self) -> &[SlotId] {
        &self.seats
    }
    fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
        let session = turn.validate(&self.seats, out)?;
        assert_eq!(turn.sessions.len(), 1);
        assert_eq!(session.slot(), Some(self.seats[0]));
        self.draws.push(turn.rng.next_u64());
        if self.fail {
            return Err(BotError::new(std::io::Error::other("turn refused")));
        }
        Ok(())
    }
}

#[test]
fn invalid_ownership_is_refused_before_any_policy_runs() {
    let mut game = Seated::<Player>::new(&match_spec()).unwrap();
    let mut left = Probe::single(0);
    let mut right = Probe::single(0);
    let tick = game.tick();
    assert!(matches!(
        game.step_with(&mut [&mut left, &mut right]),
        Err(GymError::Config("bot seats overlap"))
    ));
    assert!(left.draws.is_empty());
    assert!(right.draws.is_empty());
    left.seats.push(SlotId::of::<1>());
    assert!(matches!(
        game.step_with(&mut [&mut left]),
        Err(GymError::Config("a bot cannot control both teams"))
    ));
    assert_eq!(game.tick(), tick);
}

#[test]
fn failed_bot_discards_the_turn_and_ends_the_episode() {
    let mut game = Seated::<Player>::new(&match_spec()).unwrap();
    let before = game.session(SlotId::of::<0>()).unwrap().clone();
    let mut stock = StockBot::new(vec![SlotId::of::<0>()]).unwrap();
    let mut right = Probe::single(1);
    right.fail = true;
    let error = game.step_with(&mut [&mut stock, &mut right]).unwrap_err();
    assert!(error.to_string().contains("turn refused"));
    assert_eq!(game.session(SlotId::of::<0>()).unwrap(), &before);
    assert_eq!(game.step().unwrap_err(), GymError::Poisoned);
}

#[test]
fn controller_sequences_fork_with_the_match_and_remain_independent() {
    let mut game = Seated::<Privileged>::new(&match_spec()).unwrap();
    let mut left = Probe::single(0);
    let mut right = Probe::single(1);
    game.step_with(&mut [&mut left, &mut right]).unwrap();
    let mut other = game.fork();
    let mut a = Probe::single(0);
    let mut b = Probe::single(1);
    game.step_with(&mut [&mut left, &mut right]).unwrap();
    other.step_with(&mut [&mut a, &mut b]).unwrap();
    assert_eq!(game.hash(), other.hash());
    assert_eq!(&left.draws[1..], a.draws);
    assert_eq!(&right.draws[1..], b.draws);
    assert_ne!(left.draws, right.draws);
}

#[test]
fn a_match_cap_has_no_fictitious_draw() {
    let mut left = StockBot::new(vec![SlotId::of::<0>()]).unwrap();
    let mut right = StockBot::new(vec![SlotId::of::<1>()]).unwrap();
    assert_eq!(
        play_match(&match_spec(), &mut [&mut left, &mut right]).unwrap_err(),
        GymError::TickLimit {
            tick: 12,
            limit: 12
        }
    );
}

#[test]
fn sparse_slots_send_orders_to_their_own_session() {
    use dotaoss_client_sdk::IssuedOrder;
    use dotaoss_proto::{ItemId, Order};
    let mut spec = match_spec();
    spec.picks[0].slot = SlotId::of::<2>();
    spec.picks[1].slot = SlotId::of::<7>();
    let mut game = Seated::<Player>::new(&spec).unwrap();
    let item = ItemId::IRON_BRANCH;
    game.issue(SlotId::of::<7>(), IssuedOrder::hero(Order::Buy { item }))
        .unwrap();
    game.step().unwrap();
    for (slot, held) in [(2, false), (7, true)] {
        let hero = game
            .session(SlotId::new(slot).expect("slot"))
            .unwrap()
            .own_hero()
            .unwrap();
        assert_eq!(hero.items.iter().flatten().any(|row| row.id == item), held);
    }
    let mut bots = [Probe::single(2), Probe::single(7)];
    let [left, right] = &mut bots;
    game.step_with(&mut [left, right]).unwrap();
    assert!(bots.iter().all(|bot| bot.draws.len() == 1));
}

#[test]
fn play_teams_with_stack_anchors_dire_worker_stack_bytes_once() {
    struct StackProbe {
        seats: [SlotId; 1],
        stack_calls: Vec<(Option<String>, usize)>,
        think_count: usize,
    }

    impl Bot for StackProbe {
        fn seats(&self) -> &[SlotId] {
            &self.seats
        }

        fn set_stack_bytes(&mut self, bytes: usize) {
            let thread = std::thread::current().name().map(str::to_owned);
            self.stack_calls.push((thread, bytes));
        }

        fn think(&mut self, turn: Turn<'_>, out: &mut Commands) -> Result<(), BotError> {
            turn.validate(&self.seats, out)?;
            if self.seats[0] == SlotId::of::<1>() {
                assert_eq!(
                    self.stack_calls,
                    vec![(Some("arena-dire".to_owned()), 16 << 20)],
                    "arena-dire must call set_stack_bytes before Bot::think"
                );
            }
            self.think_count += 1;
            Ok(())
        }
    }

    let mut spec = match_spec();
    spec.tick_limit = Some(3);
    let mut game = Seated::<Privileged>::new(&spec).unwrap();
    let radiant = Box::new(StackProbe {
        seats: [SlotId::of::<0>()],
        stack_calls: Vec::new(),
        think_count: 0,
    });
    let dire = Box::new(StackProbe {
        seats: [SlotId::of::<1>()],
        stack_calls: Vec::new(),
        think_count: 0,
    });
    let mut observed_dire_calls = Vec::new();
    let mut observed_dire_thinks = 0usize;
    let _totals = game
        .play_teams_with_stack([radiant, dire], true, 16 << 20, |[_rad, dir]| {
            observed_dire_calls = dir.stack_calls.clone();
            observed_dire_thinks = dir.think_count;
        })
        .expect("parallel play_teams_with_stack finishes cleanly at tick limit");
    assert!(observed_dire_thinks >= 3);
    assert_eq!(
        observed_dire_calls,
        vec![(Some("arena-dire".to_owned()), 16 << 20)]
    );
}
