//! Comprehensive parity scenarios for Prophet's Pendulum (`item_prophets_pendulum`, Tier 3
//! neutral artifact, Dota 7.42a build 7029).
//!
//! KV (`items.txt` / `neutral_items.txt`): Tier 3 (`30:00`, craft cost `10` Madstone, `pool_a`),
//! `PASSIVE`, `delay_pct = 30` (`apply_curio_bonus = 1`), `delay_time = 8`,
//! `damage_interval = 1`.
//! Delays `30%` of non-HP-removal incoming damage and repays it as `8` lethal Pure HP-removal
//! ticks (`1 s` apart, `3.75%` each). Disabled by Break on live Dota 7029; active under Mute.

mod legacy_non_vscript;

use dotaoss_proto::{DamageKind, HeroId};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

#[test]
fn prophets_pendulum_delays_30pct_over_8s_timeline_and_lethal_debt_kills() {
    // Tidehunter + 2 Vitality Boosters (1200 max_hp) + Prophet's Pendulum + Alert L3 (0 HP/regen).
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .items(["item_vitality_booster"; 2])
            .neutral(
                3,
                "item_prophets_pendulum",
                Some(item("item_enhancement_alert")),
            ),
        Seat::dire(HeroId::LINA).east(1400),
    ])
    .immortal_heroes(false)
    .passive()
    .build();

    // 1) 1000 Pure damage -> 700 immediate + 300 delayed over 8 ticks of 37.5 every 1 s!
    s.hero(tide).set_vitals(Some(1100), None);
    let hp0 = s.observe(tide).hp;
    let m_total = s.checkpoint();
    s.hero(foe).damage_on(tide, 1000, DamageKind::Pure);
    s.advance(150.ms());
    // Immediate damage = 700 (300 delayed -> HP ~400)!
    (hp0.clone() - s.observe(tide).hp).assert_in(Interval::data(
        "70% immediate (700) on 1000 Pure",
        696..=702,
    ));
    s.observe_damage_since(m_total, tide)
        .assert_in(Interval::data("700 immediate damage_taken", 698..=702));
    // Mid-beat read 1 (+1.5 s): 1 tick (37.5) paid -> ~738 HP lost total (minus ~4 HP regen).
    s.advance(1.35.s());
    (hp0.clone() - s.observe(tide).hp).assert_in(Interval::data(
        "1.5 s: 1 Pendulum tick (37.5) paid",
        728..=742,
    ));
    // Mid-beat read 2 (+4.5 s): 4 ticks (150) paid -> ~850 HP lost total (minus ~12 HP regen).
    s.advance(3.0.s());
    (hp0.clone() - s.observe(tide).hp).assert_in(Interval::data(
        "4.5 s: 4 Pendulum ticks (150) paid",
        830..=855,
    ));
    // Final read (+8.5 s): all 8 ticks (300) paid -> 1000 total minus ~20 HP regen (~980 net drop)!
    s.advance(4.0.s());
    (hp0 - s.observe(tide).hp).assert_in(Interval::data(
        "8.5 s: all 8 Pendulum ticks (300) paid minus ~20 regen",
        968..=990,
    ));

    // 2) Lethal delayed debt: carrier at 400 HP hit by 500 Pure survives immediate 350 (50 HP left),
    // then dies during the 8 s delayed repayment ticks!
    s.advance(0.5.s());
    s.hero(tide).set_vitals(Some(400), None);
    s.hero(foe).damage_on(tide, 500, DamageKind::Pure);
    s.advance(150.ms());
    s.observe(tide).alive.assert_true();
    s.observe(tide)
        .hp
        .assert_in(Interval::data("400 - 350 = ~50 HP alive", 45..=56));
    s.advance(8.5.s());
    s.observe(tide).alive.assert_false();
}

#[test]
fn prophets_pendulum_mute_does_not_disable_delay() {
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .item("item_vitality_booster")
            .neutral(
                3,
                "item_prophets_pendulum",
                Some(item("item_enhancement_alert")),
            ),
        Seat::dire(HeroId::LINA).east(1400),
    ])
    .passive()
    .build();

    // Mute does NOT disable Prophet's Pendulum (400 Pure -> 280 immediate + 120 over 8 s)!
    s.hero(tide).mute(3.s());
    let hp_m0 = s.observe(tide).hp;
    let m_mute = s.checkpoint();
    s.hero(foe).damage_on(tide, 400, DamageKind::Pure);
    s.advance(150.ms());
    s.observe_damage_since(m_mute, tide)
        .assert_in(Interval::data(
            "Mute still delays 30% -> 280 immediate",
            278..=282,
        ));
    (hp_m0.clone() - s.observe(tide).hp).assert_in(Interval::data(
        "280 immediate HP drop under Mute",
        276..=282,
    ));
    s.advance(8.5.s());
    (hp_m0 - s.observe(tide).hp).assert_in(Interval::data(
        "full 400 paid minus ~20-35 regen over 8.65 s",
        365..=390,
    ));
}

#[test]
#[ignore = "pv3 RED: item_prophets_pendulum delays Soul Ring 170 HP-removal cost by 30% in live Dota 7029 (act immediate hp_delta=-119, then continues dropping), whereas dotaoss skips removal=true and takes full -170 immediately"]
fn prophets_pendulum_delays_soul_ring_self_hp_cost_by_30pct() {
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .items(["item_vitality_booster", "item_soul_ring"])
            .neutral(
                3,
                "item_prophets_pendulum",
                Some(item("item_enhancement_alert")),
            ),
        Seat::dire(HeroId::LINA).east(1400),
    ])
    .passive()
    .build();

    // Control: a 100 Pure hit is delayed 30% (70 immediate) by the same Pendulum in both engines.
    let m_control = s.checkpoint();
    s.hero(foe).damage_on(tide, 100, DamageKind::Pure);
    s.advance(150.ms());
    s.observe_damage_since(m_control, tide).assert_eq(70);
    s.advance(8.5.s());

    s.hero(tide).set_vitals(Some(900), None);
    let hp_sr0 = s.observe(tide).hp;
    s.hero(tide).use_item("item_soul_ring").until_cast();
    s.advance(100.ms());
    // Live Dota 7029 delays 30% of Soul Ring's 170 HP cost -> 119 immediate drop!
    (hp_sr0 - s.observe(tide).hp).assert_in(Interval::data(
        "70% immediate of 170 Soul Ring cost = 119",
        117..=121,
    ));
    let hp_sr_post = s.observe(tide).hp;
    s.advance(2.5.s());
    // Delayed ticks (2 * 6.375 = 12.75) exceed Tidehunter's ~2.5/s regen -> net HP drop (~6)!
    (hp_sr_post - s.observe(tide).hp).assert_in(Interval::data(
        "delayed Soul Ring ticks drop HP over next 2.5 s (~6 net)",
        2..=12,
    ));
}

#[test]
#[ignore = "pv3 RED: Break disables item_prophets_pendulum in live Dota 7029 (400 Pure deals act=400 immediate, 0 delayed), whereas dotaoss still delays 30% (280 immediate)"]
fn prophets_pendulum_disabled_by_break() {
    let (mut s, [tide, foe]) = TestServer::arena([
        Seat::rad(HeroId::TIDEHUNTER)
            .item("item_vitality_booster")
            .neutral(
                3,
                "item_prophets_pendulum",
                Some(item("item_enhancement_alert")),
            ),
        Seat::dire(HeroId::LINA).east(1400),
    ])
    .passive()
    .build();

    // Control: the same 400 Pure without Break is delayed 30% (280 immediate) in both engines.
    let m_control = s.checkpoint();
    s.hero(foe).damage_on(tide, 400, DamageKind::Pure);
    s.advance(150.ms());
    s.observe_damage_since(m_control, tide).assert_eq(280);
    // Let the 8 delayed 1 s ticks settle before the Break hit.
    s.advance(8.5.s());

    s.hero(tide).break_passives(3.s());
    let m = s.checkpoint();
    let hp0 = s.observe(tide).hp;
    s.hero(foe).damage_on(tide, 400, DamageKind::Pure);
    s.advance(150.ms());
    // Live Dota 7029 takes 100% (400) immediately under Break; dotaoss delays 30% (280).
    s.observe_damage_since(m, tide).assert_in(Interval::data(
        "Break disables Pendulum -> 400 immediate",
        398..=402,
    ));
    (hp0 - s.observe(tide).hp).assert_in(Interval::data(
        "400 immediate HP drop under Break",
        396..=402,
    ));
}
