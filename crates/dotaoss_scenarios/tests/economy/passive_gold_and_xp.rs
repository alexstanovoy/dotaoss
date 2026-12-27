//! Passive gold (90 GPM), reliable vs unreliable payouts, and XP/level-30 thresholds.

use dotaoss_core::hero_kill_xp;
use dotaoss_core::passive_gold_by;
use dotaoss_core::rules;
use dotaoss_proto::HeroId;
use dotaoss_proto::ItemId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::ARENA_EAST;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::SeatedBuilder;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::offset;

fn sf_pair() -> [Seat; 2] {
    [
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::SHADOW_FIEND),
    ]
}

fn arena_sf_pair() -> [Seat; 2] {
    [
        Seat::rad(HeroId::SHADOW_FIEND).at(ARENA_WEST),
        Seat::dire(HeroId::SHADOW_FIEND).at(ARENA_EAST),
    ]
}

fn pregame<const N: usize>(ticks: u32, seats: [Seat; N]) -> SeatedBuilder<N> {
    TestServer::builder()
        .no_creeps()
        .rule(move |r| r.pregame_ticks = dotaoss_proto::Ticks::new(ticks))
        .all_vision(true)
        .seats(seats)
}

fn pregame_pair(pregame_ticks: u32, rad_gold: Option<i32>) -> (TestServer, [SeatHandle; 2]) {
    let rad = match rad_gold {
        Some(g) => Seat::rad(HeroId::SHADOW_FIEND).gold(g),
        None => Seat::rad(HeroId::SHADOW_FIEND),
    };
    pregame(pregame_ticks, [rad, Seat::dire(HeroId::SHADOW_FIEND)]).build()
}

#[test]
fn passive_gold_and_xp_start_after_horn_continue_while_dead_and_pay_reliable_gold() {
    let (mut s, [r, d]) = TestServer::arena(arena_sf_pair())
        .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(300))
        .build();
    assert_eq!((s.player(r).gold(), s.player(d).gold()), (600, 600));
    s.advance(1.s());
    assert_eq!((s.player(r).gold(), s.player(r).xp()), (600, 0));

    s.start_game();
    s.hero(d).destroy(r);
    assert!(!s.is_alive(r));
    let (g_dead, xp_dead) = (s.player(r).gold(), s.player(r).xp());
    s.advance(6.s());
    assert!(s.player(r).gold() >= g_dead + 8 && s.player(r).xp() >= xp_dead + 4);
    assert_eq!(passive_gold_by(120 * rules::TICKS_PER_SECOND), 180);
    assert_eq!(passive_gold_by(240 * rules::TICKS_PER_SECOND), 360);

    // Passive gold is reliable (untouched by death gold loss).
    let (mut rs, [rr, rd]) = pregame_pair(0, None);
    rs.hero(rr)
        .buy(ItemId::BOOTS)
        .buy(ItemId::SENTRY_WARD)
        .buy(ItemId::SENTRY_WARD);
    assert!(rs.player(rr).gold() <= 2);
    rs.advance(10.s());
    let before = rs.player(rr).gold();
    assert!(before >= 14);
    rs.hero(rd).destroy(rr);
    assert!(rs.player(rr).gold() >= before);
}

#[test]
fn last_hits_and_objectives_pay_unreliable_gold_only() {
    let (mut s, [r, d]) = pregame_pair(900, None);
    s.hero(r)
        .buy(ItemId::BOOTS)
        .buy(ItemId::SENTRY_WARD)
        .buy(ItemId::SENTRY_WARD);
    assert_eq!(s.player(r).gold(), 0);
    let r_pos = s.view(r).pos;
    let creep = s.spawn_wave_creeps_at(r, true, offset(r_pos, 120, 0))[0];
    s.hero(r).destroy(creep);
    let after_lh = s.player(r).gold();
    assert!(after_lh > 0);
    s.hero(d).destroy(r);
    assert!(s.player(r).gold() < after_lh);
}

#[test]
fn hero_xp_level_thresholds_and_level_30_at_66600() {
    let (mut s, [r, _]) = TestServer::arena(sf_pair())
        .rule(|r| r.pregame_ticks = dotaoss_proto::Ticks::new(900))
        .build();
    s.hero(r).experience(66_599);
    assert_eq!(s.player(r).level, 29);
    s.hero(r).experience(1);
    assert_eq!(s.player(r).level, 30);

    let increments = [
        0, 250, 400, 550, 800, 850, 925, 1050, 1150, 1225, 1300, 1375, 1450, 1525, 1600, 1675,
        1750, 1825, 1900, 2000, 2200, 2400, 2600, 2800, 3000, 4000, 5000, 6000, 7000, 8000,
    ];
    let mut total = 0;
    for (idx, inc) in increments.into_iter().enumerate() {
        total += inc;
        assert_eq!(rules::XP_THRESHOLDS[idx], total, "level {}", idx + 1);
    }
    assert_eq!(
        (hero_kill_xp(36_600, 0, 25), hero_kill_xp(60_000, 0, 29)),
        (4858, 4858)
    );
}

/// Known Dota 7.42a bug: Passive gold slightly undercounts over long matches due to Source 2
/// binary32 `curtime` reset drift in Dota 7.42a. `DotaOSS` accrues exact integer 90 GPM (`180` / 120s).
#[test]
fn dota_bug_passive_gold_90gpm() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-passive-gold-90gpm",
        "Passive gold accrues exact integer 90 GPM (180 gold per 120s) without Source 2 float curtime undercount",
    )
    .build();
    s.start_game();
    let g0 = s.player(rad).gold();
    s.advance(120.s());
    let accrued = s.player(rad).gold() - g0;
    assert_eq!(accrued, 180, "exact 90 GPM over 120s must accrue 180 gold");
    assert_eq!(passive_gold_by(120 * rules::TICKS_PER_SECOND), 180);
    assert_eq!(passive_gold_by(240 * rules::TICKS_PER_SECOND), 360);
}
