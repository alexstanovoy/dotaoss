//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Tinker (`npc_dota_hero_tinker`).
//!
//! Covers:
//! - Base stats, L1/L11/L25 growth, Innate Eureka! (`tinker_eureka`: 1% item CDR per 3 INT,
//!   max 60% cap, Break suppression, Linken's Sphere passive CD), L10L -10% mana cost & mana loss reduction.
//! - Q — Laser (`tinker_laser`): ranks 1..4 mana/CD/Pure dmg/100% blind duration, L15L +50 dmg, Kaya,
//!   L25R 300u AoE splash + Gleipnir, Scepter Shrink Ray -9%/-18% max HP stacking, Basic dispel,
//!   Linken's Sphere, Lotus Orb reflection, BKB interaction.
//! - W — March of the Machines (`tinker_march_of_the_machines`): ranks 1..4 mana/CD/bot dmg,
//!   L10R +1s duration, Scepter 45 HP/s Repair Bots HoT.
//! - E — Deploy Turrets (`tinker_deploy_turrets`): ranks 1..4 mana/CD/drop dmg/missile dmg,
//!   self-push 400 (+L15R +100), enemy knockback 100, L20R +45 missile dmg, Scepter speed/interval/range,
//!   ignores invisible targets until Dust reveal, target range not widened by AoE bonuses.
//! - D (Shard) — Warp Flare (`tinker_warp_grenade`): 80 mana, 15s CD, 150 Magical, 1900 speed projectile,
//!   teleport distance scaling (close vs max range 700), -40% cast/attack range, Basic dispel, BKB dormant,
//!   Linken's & Lotus reflection.
//! - R — Rearm (`tinker_rearm`) & F — Keen Conveyance (`tinker_keen_teleport`): ranks 1..3 mana/CD/channel,
//!   L25L -0.25s channel, refreshes abilities NOT items, mid-channel cancel does not refresh,
//!   Keen Conveyance level sync, 20s initial CD, L20L -0.5s channel, global cast under Warp Flare, Root disables.

mod laser;
mod march_turrets;
mod rearm_keen;
mod warp_grenade;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east,
};

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

pub(super) fn tinker_passive_vs(
    lvl: u8,
    skills: &[(Ab, u8)],
    foe: HeroId,
    dx: i32,
) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(HeroId::TINKER).level(lvl).skills(skills),
        Seat::dire(foe).east(dx).item(ItemId::HEART),
    ])
    .passive()
    .build()
}

#[test]
fn tinker_base_stats_eureka_item_cdr_cap_break_linkens_and_l10l_mana_reduction() {
    // Base stats (Dota 7.42a build 7029):
    // INT primary: STR 20 (+2.3), AGI 17 (+1.4), INT 30 (+3.3), base dmg 22..28 + 30 INT = 52..58 (avg 55),
    // HP = 600, Mana = 435, MS = 305!
    // Eureka!: 1% item CDR per 3 INT, max 60% cap! At L1 (30 INT -> 10% CDR): Blink 15s -> 13.5s!
    let (mut s, [tinker, foe, am]) = TestServer::arena([
        Seat::rad(HeroId::TINKER).item(ItemId::BLINK_DAGGER),
        Seat::dire(HeroId::PUDGE).east(300).item(ItemId::DAGON),
        Seat::dire(HeroId::ANTIMAGE)
            .east(1200)
            .level(10)
            .learn(Ab::MANA_BREAK, 4),
    ])
    .passive()
    .build();
    s.observe(tinker).max_hp.assert_eq(600);
    s.observe(tinker).max_mana.assert_eq(435);
    s.observe(tinker).move_speed.assert_eq(fx(305));
    s.observe(tinker).attack_damage.assert_eq(55);

    // Eureka! at L1 (30 INT -> 10% CDR): Blink Dagger 15s -> 13.5s!
    s.hero(tinker)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(-200))
        .until_cast();
    s.observe(tinker)
        .item(ItemId::BLINK_DAGGER)
        .cooldown
        .assert_in(Interval::data(
            "L1 Eureka! (30 INT -> 10% CDR) Blink CD = 13.5s",
            13.1.s()..=13.7.s(),
        ));

    // Break suppresses Eureka! -> Blink Dagger gets full 15.0s CD!
    s.hero(tinker).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(tinker).break_passives(2.s());
    s.advance(100.ms());
    s.hero(tinker)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(-200))
        .until_cast();
    s.observe(tinker)
        .item(ItemId::BLINK_DAGGER)
        .cooldown
        .assert_in(Interval::data(
            "Break suppresses Eureka! -> Blink CD = 15.0s",
            14.7.s()..=15.1.s(),
        ));

    // Wait for Break to end; L10L TalentSlot::of::<0>() (-10% mana cost & mana loss reduction):
    // Laser R1 costs 95 * 0.9 = 85.5 (86 mana), and AM Mana Break burns 10% less mana!
    s.advance(2.2.s());
    s.hero(tinker)
        .at(ARENA_WEST)
        .level(10)
        .learn(Ab::LASER, 1)
        .talent(TalentSlot::of::<0>())
        .refresh_hero(true, true);
    s.hero(tinker).set_vitals(None, Some(300));
    s.advance(100.ms());
    s.hero(tinker).cast_on(Ab::LASER, foe).until_cast();
    // 300 - 86 = 214 (+ ~1 regen = 213..218; without L10L would be 300 - 95 = 205)!
    s.observe(tinker).mana.assert_in(Interval::data(
        "L10L -10% mana cost cuts R1 Laser 95 -> 86 mana (~214 left)",
        212..=219,
    ));

    // AM R4 Mana Break (40 + 4.5% max mana): with L10L -10% mana loss reduction vs Tinker max_mana!
    // L10 Tinker INT = 30 + 9*3.3 = 59.7 -> 59 -> max_mana = 75 + 59*12 = 783;
    // base burn = 40 + 783*0.045 = 75.2 -> with -10% = 67.7 (~68 burned -> 232 left from 300)!
    s.hero(tinker).set_vitals(None, Some(300));
    s.hero(am).at(arena_east(120)).hold();
    s.advance(100.ms());
    s.hero(am).attack(tinker).until_hit_on(tinker);
    s.hero(am).hold();
    s.observe(tinker).mana.assert_in(Interval::data(
        "L10L -10% mana loss cuts AM Mana Break burn (~68 -> ~232 left)",
        227..=238,
    ));

    // Eureka! also shortens passive Linken's Sphere cooldown when popped (~14s * 0.81 = ~11.3s at 59+14=73 INT -> 24% CDR -> ~10.6s)!
    s.hero(tinker)
        .item(ItemId::LINKENS_SPHERE)
        .refresh_hero(true, true);
    s.hero(foe).use_item_on(ItemId::DAGON, tinker).until_cast();
    s.observe(tinker)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Eureka! shortens popped Linken's Sphere CD (< 12s vs 14s base)",
            9.0.s()..=12.0.s(),
        ));

    // High INT (L25 + 3x Mystic Staff = ~184 INT >= 180) hits 60% Eureka! CDR cap -> Blink 15s * 0.4 = 6.0s!
    // Wait 3.2s first so AM's hit damage-mute on Blink Dagger clears!
    s.advance(3.2.s());
    s.hero(tinker)
        .level(25)
        .item("item_mystic_staff")
        .item("item_mystic_staff")
        .item("item_mystic_staff")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(tinker)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(-200))
        .until_cast();
    s.observe(tinker)
        .item(ItemId::BLINK_DAGGER)
        .cooldown
        .assert_in(Interval::data(
            "Eureka! 60% CDR cap cuts Blink 15s -> 6.0s",
            5.6.s()..=6.2.s(),
        ));
}

#[test]
fn tinker_l11_float_int_growth_floors_attack_damage_like_live_dota() {
    // Live Dota 7029 accumulates INT gain as float32 per level (x += f32(3.3) = 3.2999999):
    // L11 INT = 62.99999 -> max mana rounds to 75 + 63 * 12 = 831 while attack damage floors INT to
    // 62 -> 25 + 62 = 87 (captured 84..90). dotaoss's Q16.16 gain agrees.
    let (mut s, [tinker, _sven]) = tinker_passive_vs(1, &[], HeroId::SVEN, 1200);
    // L1: 30 INT + 25 avg base = 55.
    s.observe(tinker).attack_damage.assert_eq(55);
    s.hero(tinker).level(11);
    s.advance(100.ms());
    s.observe(tinker).max_mana.assert_eq(831);
    s.observe(tinker).attack_damage.assert_eq(87);
}

#[test]
#[ignore = "pv3 RED: Q16.16 INT gain truncates below Dota's float32 accumulation (live Dota 7029 L21: 121, dotaoss: 120)"]
fn tinker_l21_float_int_accumulation_reaches_96_int() {
    // Live Dota 7029 adds f32(3.3) twenty times in float32 and lands on exactly 96.0 INT at L21
    // (captured damage 118..124 -> 121); dotaoss's truncated Q16.16 gain gives 95.9998 -> 95 -> 120.
    // NOTE: the oracle reads `attack_damage` with +-1 slack, so only the logged `act` separates
    // 121 from 120 on Dota.
    let (mut s, [tinker, _sven]) = tinker_passive_vs(1, &[], HeroId::SVEN, 1200);
    // Control: L20 INT = 30 + 19 * 3.3 = 92.7 -> 92 -> 117 in both engines (captured 114..120).
    s.hero(tinker).level(20);
    s.advance(100.ms());
    s.observe(tinker).attack_damage.assert_eq(117);
    s.hero(tinker).level(21);
    s.advance(100.ms());
    s.observe(tinker).attack_damage.assert_eq(121);
}

#[test]
fn tinker_eureka_innate_level_probe() {
    let (s, [tinker, _sven]) = tinker_passive_vs(1, &[], HeroId::SVEN, 1200);
    s.observe(tinker).ability(Ab::EUREKA).level.assert_eq(1);
}
