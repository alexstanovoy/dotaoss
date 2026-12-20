//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Earth Spirit (`npc_dota_hero_earth_spirit`).

mod grip_petrify_magnetize;
mod smash_roll;

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId, Vec2};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

pub(super) const DIRE_FOUNTAIN: Vec2 = Vec2::from_ints(16368, 15808);

pub(super) const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn earth_spirit_base_stats_growth_l1_to_l30_and_stone_caller_restore() {
    // Earth Spirit 7.42a (`build 7029`, Strength):
    // STR 23 (+3.8), AGI 17 (+2.4), INT 17 (+2.1), base armor 0, dmg 25..29 (avg 27 + floor(STR)),
    // MS 290, melee attack range 150.
    // Stone Caller innate: level 1, 7 charges at L1, 18s restore, +3% base attack dmg per charge.
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).level(1),
        Seat::dire(HeroId::SVEN)
            .east(175)
            .level(10)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    // L1: HP 660, Mana 279, Armor 2.833, MS 290, 7 charges (+21% -> 50*1.21 = 60).
    s.observe(es).max_hp.assert_eq(660);
    s.observe(es).max_mana.assert_eq(279);
    s.observe(es).move_speed.assert_eq(fx(290));
    s.observe(es).armor.assert_in(Interval::data(
        "L1 Earth Spirit armor 17/6 = 2.833",
        Fixed::from_ratio(282, 100)..=Fixed::from_ratio(285, 100),
    ));
    s.observe(es).ability(Ab::STONE_CALLER).level.assert_eq(1);
    s.observe(es).ability(Ab::STONE_CALLER).charges.assert_eq(7);
    s.observe(es).attack_damage.assert_eq(60);

    // Melee range 150 (+48 hull = 198): attacks Sven at 175u without walking!
    s.hero(es).attack(foe).until_hit_on(foe);
    s.hero(es).hold();
    s.observe(es).pos.assert_eq(ARENA_WEST);

    // Spend all 7 charges -> passive bonus drops from +21% to 0 (60 -> 50).
    for i in 0..7 {
        s.hero(es)
            .cast_on(Ab::STONE_CALLER, arena_east(100 + i * 25));
        s.advance(66.ms());
    }
    s.advance(100.ms());
    s.observe(es).ability(Ab::STONE_CALLER).charges.assert_eq(0);
    s.observe(es).attack_damage.assert_eq(50);

    // Casting at 0 charges is rejected cleanly.
    s.hero(es)
        .try_cast_on(Ab::STONE_CALLER, arena_east(-150))
        .allow_rejected();
    s.advance(100.ms());
    s.observe(es).ability(Ab::STONE_CALLER).charges.assert_eq(0);

    // After 18s, 1 charge restores (+3% of 50 = +1.5 -> 51).
    s.advance(18.2.s());
    s.observe(es).ability(Ab::STONE_CALLER).charges.assert_eq(1);
    s.observe(es).attack_damage.assert_eq(51);

    // Level growth: L11, L21, L30 HP, Mana, Armor (charges differ after level-up -> tested in RED below).
    s.hero(es).level(11);
    s.advance(100.ms());
    s.observe(es).max_hp.assert_eq(1420);
    s.observe(es).max_mana.assert_eq(531);
    s.observe(es).armor.assert_in(Interval::data(
        "L11 Earth Spirit armor 41/6 = 6.833",
        Fixed::from_ratio(682, 100)..=Fixed::from_ratio(685, 100),
    ));

    s.hero(es).level(21);
    s.advance(100.ms());
    s.observe(es).max_hp.assert_eq(2180);
    s.observe(es).max_mana.assert_eq(783);
    s.observe(es).armor.assert_in(Interval::data(
        "L21 Earth Spirit armor 65/6 = 10.833",
        Fixed::from_ratio(1082, 100)..=Fixed::from_ratio(1085, 100),
    ));

    s.hero(es).level(30);
    s.advance(100.ms());
    s.observe(es).max_hp.assert_eq(2860);
    s.observe(es).max_mana.assert_eq(999);
    s.observe(es).armor.assert_in(Interval::data(
        "L30 Earth Spirit armor 86.6/6 = 14.433",
        Fixed::from_ratio(1430, 100)..=Fixed::from_ratio(1455, 100),
    ));
}

#[test]
fn stone_caller_used_buff_non_stacking_10s_expiry_and_break() {
    // At L4 (max 7 charges in both engines; STR 34.4 -> 34, base avg 27 + 34 = 61):
    // - 7 charges (+21%) -> 61 * 1.21 = 73.8 -> 73..74.
    // - Place 1 stone -> 6 charges (+18%) -> 61 * 1.18 = 71.98 -> 71..72.
    // - Kick stone -> +7.5% used buff (non-stacking, 10s) -> 61 * 1.255 = 76.5 -> 76..77.
    // - Place & kick 2nd stone -> 5 charges (+15%) + 7.5% (refreshes, does NOT stack!) -> 61 * 1.225 = 74.7 -> 74..75.
    // - After 10s expiry -> 5 charges (+15%) -> 61 * 1.15 = 70.1 -> 70.
    // - Silver Edge Break disables passive charge bonus (IsBreakable=1) -> bare 61!
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT)
            .level(4)
            .skills(&[(Ab::BOULDER_SMASH, 2)]),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .level(10)
            .item(ItemId::SILVER_EDGE)
            .item(ItemId::HEART),
    ])
    .facing_each_other()
    .passive()
    .build();
    s.advance(100.ms());

    s.observe(es).ability(Ab::STONE_CALLER).charges.assert_eq(7);
    s.observe(es)
        .attack_damage
        .assert_in(Interval::data("L4 ES 7 charges: 61*1.21=73.8", 73..=75));

    // Place 1 stone (6 charges) and kick it (+7.5% used buff).
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(80));
    s.advance(100.ms());
    s.observe(es)
        .attack_damage
        .assert_in(Interval::data("L4 ES 6 charges: 61*1.18=72", 71..=73));

    s.hero(es)
        .cast_on(Ab::BOULDER_SMASH, arena_east(300))
        .until_cast();
    s.advance(150.ms());
    s.observe(es).attack_damage.assert_in(Interval::data(
        "L4 ES 6 charges + 1 stone used: 61*1.255=76.5",
        75..=78,
    ));

    // Wait 17.5s? No, refresh Boulder Smash CD (charges stay 6 in VScript, refill to 7 in dotaoss —
    // avoid refresh_hero! Use Rolling Boulder at R1? No, Boulder Smash R4 is 11s; wait 11.2s would
    // expire 10s buff! Instead use Geomagnetic Grip at R1 to pull a 2nd stone immediately!).
    s.hero(es).learn(Ab::GEOMAGNETIC_GRIP, 1);
    s.hero(es).cast_on(Ab::STONE_CALLER, arena_east(220));
    s.advance(100.ms());
    s.hero(es)
        .cast_on(Ab::GEOMAGNETIC_GRIP, arena_east(220))
        .until_cast();
    s.advance(200.ms());
    // 5 charges (+15%) + non-stacking +7.5% = +22.5% -> 61 * 1.225 = 74.7 (would be 79 if stacked!).
    s.observe(es).ability(Ab::STONE_CALLER).charges.assert_eq(5);
    s.observe(es).attack_damage.assert_in(Interval::data(
        "L4 ES 5 charges + 2nd stone used (refreshes +7.5%, non-stacking): 61*1.225=74.7",
        73..=76,
    ));

    // After 10s, used-stone buff expires -> 5 charges only (+15% -> 61*1.15 = 70.1).
    s.advance(10.3.s());
    s.observe(es).attack_damage.assert_in(Interval::data(
        "L4 ES 5 charges after 10s expiry: 61*1.15=70",
        69..=71,
    ));

    // Break via Silver Edge disables Stone Caller passive -> drops to bare 61!
    s.hero(foe)
        .at(arena_east(120))
        .use_item(ItemId::SILVER_EDGE);
    s.advance(150.ms());
    s.hero(foe).attack(es).until_hit_on(es);
    s.hero(foe).hold();
    s.advance(100.ms());
    s.observe(es).broken.assert_true();
    s.observe(es).attack_damage.assert_eq(61);
}

#[test]
#[ignore = "pv3 RED: leveling Earth Spirit to L10 keeps 7 Stone Caller charges in live Dota 7029 and recharges over 18s (dotaoss instantly jumps to 9)"]
fn stone_caller_charges_do_not_instant_fill_on_level_up() {
    // Control: at L1 both engines have 7 charges.
    // Bug: leveling to L10 raises max charges to 9 without granting free current charges in live
    // Dota 7029 (stays at 7 immediately, then recharges 1 to 8 after 18s), whereas dotaoss
    // immediately jumps current charges to 9 (attack_damage 106 vs live 101).
    let (mut s, [es, _]) = TestServer::arena([
        Seat::rad(HeroId::EARTH_SPIRIT).level(1),
        Seat::dire(HeroId::SVEN).east(600),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.observe(es).ability(Ab::STONE_CALLER).charges.assert_eq(7);

    s.hero(es).level(10);
    s.advance(100.ms());
    s.observe(es).ability(Ab::STONE_CALLER).charges.assert_eq(7);
    s.observe(es).attack_damage.assert_eq(101);
    s.advance(18.2.s());
    s.observe(es).ability(Ab::STONE_CALLER).charges.assert_eq(8);
}
