use super::fixtures::match_info;
use crate::{
    Beat, GameSpan, MatchClock, NumberError, Period, Tick, TickRate, TickRateError, Ticks,
    WorldView,
};

#[test]
fn match_info_checks_the_announced_game_rate() {
    let mut info = match_info();
    assert_eq!(info.tick_rate(), Ok(TickRate::DOTA));
    for hz in [0, 9] {
        info.tick_rate = hz;
        assert_eq!(info.tick_rate(), Err(TickRateError::TooLow(hz)));
    }
    for hz in [241, u16::MAX] {
        info.tick_rate = hz;
        assert_eq!(info.tick_rate(), Err(TickRateError::TooHigh(hz)));
    }
}

#[test]
fn every_supported_grid_rounds_exact_milliseconds_half_up() {
    for hz in 10..=240 {
        let rate = TickRate::new(hz).unwrap();
        assert_eq!(rate.per_second(), hz);
        for ms in 0..=600_000 {
            let thousandths = i128::from(ms) * i128::from(hz);
            let expected = thousandths / 1000 + i128::from(thousandths % 1000 >= 500);
            assert_eq!(
                i128::from(rate.ticks(GameSpan::from_millis(ms)).count()),
                expected
            );
        }
    }
}

#[test]
fn elapsed_time_floors_and_refuses_overflow() {
    let rate = TickRate::DOTA;
    assert_eq!(rate.span(Ticks::new(2)).unwrap().millis(), 66);
    assert_eq!(rate.span(Ticks::new(u32::MAX)), Err(NumberError::Overflow));
    assert_eq!(GameSpan::from_secs(4_294_968), Err(NumberError::Overflow));
    assert_eq!(
        GameSpan::from_secs(4_294_967).unwrap().millis(),
        4_294_967_000
    );
    let last = GameSpan::from_millis(u32::MAX);
    assert_eq!(
        TickRate::new(240).unwrap().ticks(last).count(),
        1_030_792_151
    );
}

#[test]
fn positive_minimum_and_periodic_deadlines_obey_distinct_rounding_rules() {
    let rate = TickRate::DOTA;
    assert_eq!(rate.ticks_min_one(GameSpan::ZERO), Ticks::ZERO);
    let brief = GameSpan::from_millis(1);
    assert_eq!(rate.ticks(brief), Ticks::ZERO);
    assert_eq!(rate.ticks_min_one(brief), Ticks::new(1));
    let start = Tick::new(8);
    let interval = GameSpan::from_millis(50);
    // 1.5 ticks per period. Rounding each interval separately would end a tick late.
    assert_eq!(rate.deadline(start, interval, 1), Some(Tick::new(10)));
    assert_eq!(rate.deadline(start, interval, 2), Some(Tick::new(11)));
    assert_eq!(rate.deadline(start, interval, 3), Some(Tick::new(13)));
    assert_eq!(rate.deadline(start, GameSpan::ZERO, 1), None);
    assert_eq!(
        rate.deadline(start, GameSpan::from_millis(u32::MAX), u32::MAX),
        None
    );
}

#[test]
fn match_instants_reject_regression_and_exhaustion() {
    let last = Tick::new(u32::MAX);
    assert_eq!(last.next(), None);
    assert_eq!(last.after(Ticks::new(2)), None);
    assert_eq!(Tick::ZERO.since(last), None);
    assert_eq!(last.since(Tick::ZERO), Some(Ticks::new(u32::MAX)));
    assert_eq!(
        TickRate::DOTA.deadline(last, GameSpan::from_millis(100), 1),
        None
    );
}

#[test]
fn game_clock_and_beats_keep_their_domains() {
    let mut view = WorldView {
        tick: Tick::new(10),
        clock: MatchClock {
            game: -30,
            paused: false,
            day: Ticks::new(100),
            light: None,
        },
        ..WorldView::default()
    };
    let pregame = Ticks::new(40);
    assert_eq!(view.game_time().since_horn(), -30);
    assert_eq!(view.game_tick(pregame), Tick::new(10));
    view.clock.game = 0;
    assert_eq!(view.game_time().since_horn(), 0);
    assert_eq!(view.game_tick(pregame), Tick::new(40));
    assert_eq!(view.tick, Tick::new(10));

    let b = Beat::at(Tick::new(5));
    assert_eq!(b.get(), 5_000);
    assert_eq!(b.until(Tick::new(7)), 2_000);
    assert_eq!(b.until(Tick::new(3)), 0);
}

#[test]
fn welcome_and_match_start_share_the_checked_rate_contract() {
    use crate::{PlayerId, SeatKey, ServerMsg, TickMode};
    let welcome = |tick_rate| ServerMsg::Welcome {
        player_id: PlayerId(1),
        slot: None,
        tick_rate,
        mode: TickMode::Lockstep,
        rejoin: SeatKey([0; 32]),
    };
    assert_eq!(welcome(0).announced_rate(), Err(TickRateError::TooLow(0)));
    let mut info = match_info();
    info.tick_rate = 47;
    let start = ServerMsg::MatchStart {
        info: Box::new(info),
    };
    assert_eq!(
        welcome(47).announced_rate().unwrap(),
        Some(TickRate::new(47).unwrap())
    );
    assert_eq!(start.announced_rate(), welcome(47).announced_rate());
}

#[test]
fn timed_cheats_reject_empty_and_overlong_durations_before_use() {
    use crate::{
        BoundedModifierSpec, Cheat, CheatRestore, MAX_MODIFIER_TICKS, ModifierTicks,
        NonZeroCheatRestoreBp, Target,
    };
    assert_eq!(ModifierTicks::new(0), None);
    assert_eq!(ModifierTicks::new(MAX_MODIFIER_TICKS + 1), None);
    for ticks in [1, MAX_MODIFIER_TICKS] {
        let target = Target::None;
        let ticks_val = ModifierTicks::new(ticks).expect("in-range modifier ticks");
        for cheat in [
            Cheat::ApplyModifier {
                target,
                spec: BoundedModifierSpec::NOMINAL,
                ticks: ticks_val,
            },
            Cheat::Stun {
                target,
                ticks: ticks_val,
            },
            Cheat::SpellImmunity {
                target,
                ticks: ticks_val,
            },
            Cheat::Control {
                target,
                control: crate::ControlKind::Root,
                ticks: ticks_val,
            },
            Cheat::Restore {
                amounts: CheatRestore::Health(NonZeroCheatRestoreBp::of::<1>()),
                ticks: ticks_val,
            },
        ] {
            assert_eq!(cheat.modifier_duration(), Some(ticks_val));
        }
    }
    assert_eq!(Cheat::Refresh.modifier_duration(), None);
}

#[test]
fn draft_and_chat_delays_keep_their_clock_domains() {
    use crate::{PickPhase, SayRefusal};
    let phase = PickPhase::Tactical {
        left: GameSpan::from_millis(1200),
    };
    assert_eq!(phase.time_left(), Some(GameSpan::from_millis(1200)));
    assert_eq!(PickPhase::Waiting.time_left(), None);
    let limit = SayRefusal::TooFast {
        retry_in: GameSpan::from_millis(701),
    };
    assert_eq!(
        limit.retry_on_host(),
        Some(core::time::Duration::from_millis(701))
    );
}

#[test]
fn a_period_holds_ticks_and_milliseconds_exactly() {
    for count in 1..=655 {
        let period = Period::try_ticks(u32::from(count)).expect("a period of whole ticks");
        assert_eq!(u64::from(period.get()), u64::from(count) * Period::PER_TICK);
        assert_eq!(period.nearest_ticks(), count);
        assert_eq!(period.ticks_ceil(), count);
        assert_eq!(period.fractional_millis(), None);
    }
    for ms in 1..=21_845 {
        let period = Period::try_millis(ms).expect("a period of milliseconds");
        assert_eq!(u32::from(period.get()), ms * 3);
        assert_eq!(
            period.fractional_millis(),
            (!(ms * 30).is_multiple_of(1_000)).then_some(ms)
        );
    }
    assert_eq!(Period::of_ticks::<30>(), Period::SECOND);
    assert_eq!(Period::of_millis::<1_000>(), Period::SECOND);
}

#[test]
fn a_period_rounds_to_ticks_as_the_match_rate_does() {
    for ms in 1..=21_845 {
        let period = Period::try_millis(ms).expect("a period of milliseconds");
        let span = GameSpan::from_millis(ms);
        let rate = TickRate::DOTA;
        assert_eq!(u32::from(period.nearest_ticks()), rate.ticks(span).count());
        assert_eq!(
            u32::from(period.ticks_ceil()),
            rate.ticks_ceil(span).count()
        );
    }
}

#[test]
fn a_period_of_no_time_or_past_the_longest_is_refused() {
    assert_eq!(Period::try_ticks(0), None);
    assert_eq!(Period::try_ticks(655), Some(Period::of_ticks::<655>()));
    assert_eq!(Period::try_ticks(656), None);
    assert_eq!(Period::try_ticks(u32::MAX), None);
    assert_eq!(Period::try_millis(0), None);
    assert_eq!(Period::try_millis(21_845), Some(Period::MAX));
    assert_eq!(Period::try_millis(21_846), None);
    assert_eq!(Period::try_millis(u32::MAX), None);
}
