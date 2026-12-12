use crate::{
    DOTA_ID, RuneSpotKind, ScanLedger, grown_at, latest_wave, neutral_ability_level,
    neutral_game_seconds, neutral_spawn_due, next_growth_in, rules, rules_for_rate,
    rune_expires_at, runes_due, shrine_activations, time_of_day, tormentor_intervals, wave_at,
};
use bota_proto::{LotusTier, RulePreset, Tick, TickRate, Ticks};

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
    assert_eq!(setup.fixed_respawn(), Some(Ticks::new(68)));
    assert_eq!(setup.pregame(), Ticks::new(1));
    setup.pregame_ticks = 103;
    let schedule = rules::MatchSchedule::new(&setup, rate).unwrap();
    assert_eq!(schedule.minute(1), Some(Tick::new(103 + 60 * 17)));
    setup.pregame_ticks = u32::MAX;
    assert_eq!(
        rules::MatchSchedule::new(&setup, rate).unwrap_err().field,
        "pregame_ticks"
    );
}
