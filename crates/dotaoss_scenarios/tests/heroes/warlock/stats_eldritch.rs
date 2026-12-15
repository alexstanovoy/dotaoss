//! Base stats, fractional growth, and Eldritch Summoning innate tests for Warlock.

use dotaoss_proto::{AbilityId as Ab, Fixed, HeroId, ItemId};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn warlock_base_stats_and_eldritch_summoning_l1_imp_explosion() {
    // Warlock 7.42a (Intelligence): STR 22 (+2.4), AGI 10 (+1.0), INT 25 (+3.1), base armor 1,
    // dmg 27..37 (L1 avg 32 + 25 = 57), MS 300, range 600.
    // L1: HP 200+440=640, Mana 75+300=375, Armor 1+10/6=2.667.
    // Eldritch Summoning innate: level 1 at spawn; enemy dying under Shadow Word / Fatal Bonds / Upheaval
    // spawns a Minor Imp that chases nearby enemies and explodes (L1 imp_explode = 20 raw Magical -> 14.6 -> 15 on L1 Sven).
    // (L12 = 73 and L12 + Shard = 106 explosion scaling are verified in `legacy_non_vscript.rs` and live Dota 7029
    // with `SetAssignedHeroEntity`; the VScript exporter currently omits `SetAssignedHeroEntity`, leaving
    // `warlock_imp_explode` at base 20 raw unless assigned.)
    let (mut s, [warlock, victim, bystander]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(1)
            .at(ARENA_WEST)
            .skills(&[(Ab::SHADOW_WORD, 1)]),
        Seat::dire(HeroId::LION).level(1).east(300),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(620)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.advance(100.ms());
    s.observe(warlock).max_hp.assert_eq(640);
    s.observe(warlock).max_mana.assert_eq(375);
    s.observe(warlock).move_speed.assert_eq(fx(300));
    s.observe(warlock).armor.assert_in(Interval::data(
        "L1 Warlock armor 1 + 10/6 = 2.667",
        Fixed::from_ratio(264, 100)..=Fixed::from_ratio(270, 100),
    ));
    s.observe(warlock)
        .attack_damage
        .assert_in(Interval::data("L1 Warlock avg dmg 32 + 25 = 57", 52..=62));
    s.observe(warlock)
        .ability(Ab::ELDRITCH_SUMMONING)
        .level
        .assert_eq(1);

    // L1 Warlock + Shadow Word (250u AoE misses bystander at east(620) = 320u away!) -> kill victim ->
    // Minor Imp spawns at east(300), chases bystander & explodes for 20 * 0.73 = 14.6 -> 15 Magical dmg!
    s.set_hp(victim, 30);
    s.hero(warlock)
        .cast_on(Ab::SHADOW_WORD, victim)
        .until_cast();
    let m1 = s.checkpoint();
    s.hero(warlock).attack(victim);
    s.wait_death(victim);
    s.hero(warlock).stop();
    s.advance(2.5.s());
    s.observe_damage_since(m1, bystander)
        .assert_in(Interval::data(
            "L1 Minor Imp explosion on bystander Sven (20 * 0.73 = 14.6 -> 15)",
            14..=16,
        ));
}

#[test]
fn warlock_exact_fractional_growth_at_l11_and_l21() {
    // Probes fractional STR (+2.4) and INT (+3.1) growth at exact integer milestones L11 & L21!
    // L1:  STR 22 (HP 640),  AGI 10 (armor 2.667), INT 25 (Mana 375)
    // L11: STR 46 (HP 1120), AGI 20 (armor 4.333), INT 56 (Mana 747)
    // L21: STR 70 (HP 1600), AGI 30 (armor 6.000), INT 87 (Mana 1119)
    let (mut s, [warlock, _]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(600),
    ])
    .passive()
    .build();

    // Control: L1 exact stats.
    s.observe(warlock).max_hp.assert_eq(640);
    s.observe(warlock).max_mana.assert_eq(375);

    s.hero(warlock).level(11);
    s.advance(100.ms());
    s.observe(warlock).max_hp.assert_eq(1120);
    s.observe(warlock).max_mana.assert_eq(747);
    s.observe(warlock).armor.assert_in(Interval::data(
        "L11 Warlock armor = 1 + 20/6 = 4.333",
        Fixed::from_ratio(430, 100)..=Fixed::from_ratio(437, 100),
    ));

    s.hero(warlock).level(21);
    s.advance(100.ms());
    s.observe(warlock).max_hp.assert_eq(1600);
    s.observe(warlock).max_mana.assert_eq(1119);
    s.observe(warlock).armor.assert_in(Interval::data(
        "L21 Warlock armor = 1 + 30/6 = 6.000",
        Fixed::from_ratio(597, 100)..=Fixed::from_ratio(603, 100),
    ));
}

#[test]
#[ignore = "pv3 RED: Eldritch Summoning is unbreakable in Dota 7.42a (KV lacks IsBreakable=1), but dotaoss suppresses imp spawn when Warlock is Broken"]
fn warlock_eldritch_summoning_not_suppressed_by_break() {
    // Live Dota 7.42a (`7029`): `warlock_eldritch_summoning` has NO `IsBreakable=1`; when Warlock is Broken
    // by Nyx Vendetta (4s), killing a Shadow-Worded enemy STILL spawns a Minor Imp that explodes on `bystander`
    // for 15 Magical dmg (L1 `20 * 0.73 = 14.6`).
    // `dotaoss` (`warlock.rs` `on_death_warlock`) wrongly checks `!self.broken(owner)`, producing 0 damage.
    let (mut s, [warlock, victim, bystander, nyx]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(1)
            .item(ItemId::HEART)
            .skills(&[(Ab::SHADOW_WORD, 1)]),
        Seat::dire(HeroId::LION).level(1).east(300),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(620)
            .item(ItemId::HEART),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .level(6)
            .offset(0, 140)
            .skills(&[(Ab::VENDETTA, 1)]),
    ])
    .passive()
    .build();

    // Control (passes in both engines): unbroken L1 Warlock spawns Minor Imp -> 15 dmg on bystander (east(620) = 320u > 250u SW AoE).
    s.set_hp(victim, 30);
    s.hero(warlock)
        .cast_on(Ab::SHADOW_WORD, victim)
        .until_cast();
    let m0 = s.checkpoint();
    s.hero(warlock).attack(victim);
    s.wait_death(victim);
    s.hero(warlock).stop();
    s.advance(2.5.s());
    s.observe_damage_since(m0, bystander)
        .assert_in(Interval::data(
            "Unbroken control: L1 Minor Imp deals 15 dmg (20 * 0.73)",
            14..=16,
        ));

    // Under Break (Nyx Vendetta, 4s): live Dota 7029 STILL spawns Minor Imp -> 15 dmg; dotaoss yields 0!
    s.hero(victim).respawn();
    s.advance(100.ms());
    s.hero(victim).at(arena_east(200)).move_to(arena_east(300));
    s.advance(500.ms());
    s.hero(victim).at(arena_east(300)).hold();
    s.set_hp(victim, 30);
    s.hero(warlock).refresh_hero(true, true);
    s.hero(warlock)
        .cast_on(Ab::SHADOW_WORD, victim)
        .until_cast();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(nyx).attack(warlock).until_hit_on(warlock);
    s.hero(nyx).stop();
    s.observe(warlock).broken.assert_true();
    let m1 = s.checkpoint();
    s.hero(warlock).attack(victim);
    s.wait_death(victim);
    s.hero(warlock).stop();
    s.advance(2.5.s());
    s.observe_damage_since(m1, bystander)
        .assert_in(Interval::data(
            "Under Break: L1 Minor Imp still spawns and deals 15 dmg in Dota 7029 (dotaoss: 0)",
            14..=16,
        ));
}
