use crate::{
    DOTA_ID, RuneSpotKind, ScanLedger, grown_at, latest_wave, neutral_ability_level,
    neutral_game_seconds, neutral_spawn_due, next_growth_in, rules, rules_for_rate,
    rune_expires_at, runes_due, shrine_activations, time_of_day, tormentor_intervals, wave_at,
};
use dotaoss_proto::{LotusTier, RulePreset, Tick, TickRate, Ticks};

#[test]
fn game_milestones_follow_the_announced_rate() {
    for hz in [10, 23, 30, 59, 240] {
        let rate = TickRate::new(hz).unwrap();
        let setup = rules_for_rate(DOTA_ID, RulePreset::Default, rate);
        let schedule = rules::MatchSchedule::new(&setup, rate).unwrap();
        let at = |seconds: u32| (90 + seconds) * u32::from(hz);
        assert_eq!(schedule.pregame(), Ticks::new(at(0)));
        assert_eq!(schedule.minute(7), Some(Tick::new(at(420))));
        assert_eq!(schedule.minute(u32::MAX), None);
        assert_eq!(neutral_game_seconds(at(0) - 1, schedule), None);
        assert_eq!(neutral_game_seconds(at(1), schedule), Some(1));
        assert_eq!(latest_wave(at(30) - 1, schedule), Some(1));
        assert_eq!(wave_at(at(30), schedule), Some(2));
        assert!(!neutral_spawn_due(at(60) - 1, schedule));
        assert!(neutral_spawn_due(at(60), schedule));
        assert_eq!(neutral_ability_level(at(900), schedule), 2);
        assert_eq!(tormentor_intervals(at(120) - 1, schedule), 1);
        assert_eq!(shrine_activations(at(420), schedule), 1);
        assert!(!time_of_day(at(300) - 1, schedule).night);
        assert!(time_of_day(at(300), schedule).night);
        assert_eq!(ScanLedger::untouched(schedule, at(330) - 1).charges, 1);
        assert_eq!(ScanLedger::untouched(schedule, at(330)).charges, 2);
        assert!(runes_due(at(120), schedule, true).water);
        assert!(runes_due(at(240), schedule, true).jungle_bounty);
        assert!(runes_due(at(360), schedule, true).power);
        assert_eq!(
            rune_expires_at(RuneSpotKind::River, at(120), schedule, true),
            Some(at(240))
        );
        assert_eq!(next_growth_in(at(180) - 1, schedule), 1);
        assert_eq!(grown_at(at(3000) - 1, schedule), LotusTier::Healing);
        assert_eq!(grown_at(at(3000), schedule), LotusTier::Greater);
    }
}

#[test]
fn supplied_pregame_ticks_are_already_on_the_match_grid() {
    let rate = TickRate::new(17).unwrap();
    let mut setup = rules_for_rate(DOTA_ID, RulePreset::HeroDemo, rate);
    assert_eq!(setup.fixed_respawn_ticks, Some(Ticks::new(68)));
    assert_eq!(setup.pregame_ticks, Ticks::new(1));
    setup.pregame_ticks = Ticks::new(103);
    let schedule = rules::MatchSchedule::new(&setup, rate).unwrap();
    assert_eq!(schedule.minute(1), Some(Tick::new(103 + 60 * 17)));
    setup.pregame_ticks = Ticks::new(u32::MAX);
    assert_eq!(
        rules::MatchSchedule::new(&setup, rate).unwrap_err().field,
        "pregame_ticks"
    );
}

#[test]
fn one_second_of_movement_regen_and_attack_progress_uses_the_same_grid() {
    use dotaoss_proto::{Attributes, Fixed, GameSpan};
    let rate = TickRate::new(20).unwrap();
    assert_eq!(
        crate::per_tick_at(Fixed::from_int(300), rate),
        Fixed::from_int(15)
    );
    let attributes = Attributes {
        strength: Fixed::from_int(10),
        agility: Fixed::ZERO,
        intelligence: Fixed::from_int(20),
    };
    let paid = crate::attribute_regen_at(attributes, rate);
    // 10 strength mend 1 health a second and 20 intelligence 1 mana, each over 20 ticks.
    assert_eq!(paid.hp, Fixed::from_ratio(1, 20));
    assert_eq!(paid.mana, Fixed::from_ratio(1, 20));
    let attack = GameSpan::from_millis(1500);
    assert_eq!(
        crate::phase_ticks_left_at(attack, 500, Fixed::from_int(100), rate),
        Some(Ticks::new(30))
    );
    assert_eq!(
        crate::phase_ticks_left_at(
            GameSpan::from_millis(u32::MAX),
            0,
            Fixed::ZERO,
            TickRate::new(240).unwrap()
        ),
        None
    );
    assert_eq!(crate::Ms::secs("0.125").ticks_at(rate), Ticks::new(3));
}

#[test]
fn respawn_and_income_keep_game_time_at_a_non_integral_gold_interval() {
    let rate = TickRate::new(20).unwrap();
    assert_eq!(
        crate::respawn_wait_at(1, Ticks::new(17), false, rate),
        Ticks::new(12 * 20 + 17)
    );
    assert_eq!(
        crate::respawn_wait_at(1, Ticks::ZERO, true, rate),
        Ticks::new(26 * 20)
    );
    // At 90 gold/minute the first three payments round from 13⅓, 26⅔ and 40 ticks.
    for (tick, expected) in [(12, 0), (13, 1), (26, 1), (27, 2), (40, 3), (1200, 90)] {
        assert_eq!(
            crate::passive_gold_through(Ticks::new(tick), rate),
            expected
        );
    }
}
