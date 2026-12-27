//! Life Break (R) ranks, CD/L20L, damage/L25L, self-cost MR vs 80% immunity_resist, slow/L10L, Scepter range/taunt, BKB, Linken's, Lotus, interrupts (build 7029).

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_offset, item,
};

use super::fx;

#[test]
fn life_break_rank_sweep_cd_damage_self_cost_slow_l10l_l20l_l25l_and_dispel() {
    // Build 7029: CD 15/13/11s (-5s L20L -> 6s), cast_range 550 (+250 Scepter -> 800),
    // health_damage 32/38/44% (+22% L25L -> 66%) Magical (pierces BKB),
    // health_cost_percent 32/38/44% (Magical, reduced by MR — check whether 80% immunity_resist applies on live Dota!),
    // movespeed -60%, duration 3/4/5s (+2s L10L -> 7s), Basic Dispel on cast start & Basic-dispellable on target!
    let (mut s, [h, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR).level(25).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // On ~1045 HP L1 Lion (1000 + ~45 Heart regen during cast/leap; 26.8% MR -> 0.732 mult):
    //   R1 32% -> 243, R2 38% -> 290, R3 44% -> 336, R3+L25L 66% -> 503!
    // Slow: 290 * 0.40 = 116 MS!
    let ranks: [(u64, u64, i32); 3] = [(15, 3000, 243), (13, 4000, 289), (11, 5000, 335)];
    for (cd_secs, slow_ms, exp_dmg) in ranks {
        s.hero(h)
            .at(ARENA_WEST)
            .hold()
            .learn(Ab::LIFE_BREAK, 1)
            .refresh_hero(true, true);
        s.set_hp(foe, 1000);
        let m = s.checkpoint();
        s.hero(h).cast_on(Ab::LIFE_BREAK, foe).until_cast();
        s.observe(h)
            .ability(Ab::LIFE_BREAK)
            .cooldown
            .assert_in(Interval::data(
                "Life Break CD by rank",
                ((cd_secs * 1000) - 350).ms()..=(cd_secs * 1000).ms(),
            ));
        s.wait_effect(foe, Ef::HUSKAR_LIFE_BREAK_SLOW);
        s.hero(h).hold();
        s.observe_damage_since(m, foe)
            .by(Ab::LIFE_BREAK)
            .assert_in(Interval::data(
                "Life Break damage on 1000 HP Lion",
                (exp_dmg - 5)..=(exp_dmg + 5),
            ));
        s.observe(foe).move_speed.assert_in(Interval::data(
            "Life Break -60% slow on 290 MS Lion",
            fx(115)..=fx(117),
        ));

        // Slow duration: still slowed 250ms before end, unslowed 350ms after.
        s.advance((slow_ms - 250).ms());
        s.observe(foe)
            .has_effect(Ef::HUSKAR_LIFE_BREAK_SLOW)
            .assert_true();
        s.advance(600.ms());
        s.observe(foe)
            .has_effect(Ef::HUSKAR_LIFE_BREAK_SLOW)
            .assert_false();
    }

    // L20L (-5s CD -> 6s) + L25L (+22% -> 66% dmg = ~483 on 1000 HP Lion) + L10L (+2s slow -> 7s)!
    s.hero(h)
        .at(ARENA_WEST)
        .hold()
        .talent("special_bonus_unique_huskar_7")
        .talent("special_bonus_unique_huskar")
        .talent("special_bonus_unique_huskar_4")
        .refresh_hero(true, true);
    s.set_hp(foe, 1000);
    let m_tal = s.checkpoint();
    s.hero(h).cast_on(Ab::LIFE_BREAK, foe).until_cast();
    s.observe(h)
        .ability(Ab::LIFE_BREAK)
        .cooldown
        .assert_in(Interval::data("Life Break R3+L20L 6s CD", 5.6.s()..=6.s()));
    s.wait_effect(foe, Ef::HUSKAR_LIFE_BREAK_SLOW);
    s.hero(h).hold();
    s.observe_damage_since(m_tal, foe)
        .by(Ab::LIFE_BREAK)
        .assert_in(Interval::data(
            "Life Break R3+L25L 66% on ~1045 HP Lion",
            495..=512,
        ));
    s.advance(6.5.s()); // > 5s base, < 7s L10L
    s.observe(foe)
        .has_effect(Ef::HUSKAR_LIFE_BREAK_SLOW)
        .assert_true();
    // Basic Dispel clears Life Break slow immediately!
    s.basic_dispel_debuffs(foe);
    s.observe(foe)
        .has_effect(Ef::HUSKAR_LIFE_BREAK_SLOW)
        .assert_false();
}

#[test]
fn life_break_self_damage_mr_vs_immunity_resist_and_flight_80_pct_mr_probe() {
    // Check TWO huge things on live Dota 7029:
    // 1. In flight (HUSKAR_LIFE_BREAK_CHARGE): Huskar is debuff_immune + disarmed + has 80% immunity_resist
    //    (400 Magical hit in flight deals 400 * 0.732 * 0.20 = ~58 dmg, vs 60% BKB = 117 dmg!).
    // 2. On landing (R3 44% self-cost at 1000 HP -> 440 raw):
    //    Does Life Break self-cost use normal MR (~26.8% -> ~322 dmg, dotaoss) OR 80% immunity_resist (~64 dmg)?!
    let (mut s, [h, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(18)
            .skills(&[(Ab::LIFE_BREAK, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(540)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.set_hp(h, 1000);
    s.hero(h).cast_on(Ab::LIFE_BREAK, foe).until_cast();
    s.advance(100.ms());
    s.observe(h).debuff_immune.assert_true();
    s.observe(h).disarmed.assert_true();

    // Probe 1: 400 Magical hit DURING leap checks immunity_resist = 80%!
    let m_fly = s.checkpoint();
    s.hero(foe).hit(h, 400, DamageKind::Magical);
    s.advance(66.ms());
    s.observe_damage_since(m_fly, h)
        .total()
        .assert_in(Interval::data(
            "Life Break flight 80% immunity_resist on 400 Magical",
            50..=66,
        ));

    // Probe 2: landing self-cost (44% of remaining ~940 HP = ~413 raw -> ~302 normal MR vs ~60 with 80% MR)!
    let m_land = s.checkpoint();
    s.wait_effect(foe, Ef::HUSKAR_LIFE_BREAK_SLOW);
    s.hero(h).hold();
    s.observe_damage_since(m_land, h)
        .by(Ab::LIFE_BREAK)
        .assert_in(Interval::data(
            "Life Break R3 self-damage on landing",
            285..=325,
        ));
}

#[test]
fn life_break_dispel_scepter_range_taunt_bkb_pierce_and_auto_attack_on_landing() {
    // 1. Cast start applies Basic Dispel to Huskar (clears Grimstroke slow).
    // 2. Scepter adds +250 cast range (550 -> 800, casts at 760u without walking!) & 3.0s Taunt piercing BKB!
    // 3. Life Break pierces BKB: deals FULL Magical damage (does NOT get 60% MR reduced!) + slow + Scepter Taunt!
    // 4. On landing, Huskar automatically starts attacking the Life Break target!
    let (mut s, [h, grim, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(18)
            .skills(&[(Ab::LIFE_BREAK, 3), (Ab::BERSERKERS_BLOOD, 4)])
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::GRIMSTROKE)
            .at(arena_offset(0, 260))
            .level(7)
            .skills(&[(Ab::STROKE_OF_FATE, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(760)
            .level(1)
            .items([
                item("item_heart"),
                item("item_heart"),
                item("item_black_king_bar"),
            ])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(grim)
        .cast_on(Ab::STROKE_OF_FATE, ARENA_WEST)
        .until_effect(h, Ef::STROKE_OF_FATE_SLOW);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.set_hp(foe, 1000);

    let m_lb = s.checkpoint();
    s.hero(h).cast_on(Ab::LIFE_BREAK, foe).until_cast();
    s.observe(h)
        .has_effect(Ef::STROKE_OF_FATE_SLOW)
        .assert_false();
    s.wait_effect(foe, Ef::HUSKAR_LIFE_BREAK_SLOW);
    s.observe(foe)
        .has_effect(Ef::HUSKAR_LIFE_BREAK_TAUNT)
        .assert_true();
    s.observe(foe).taunted.assert_true();
    // Pierces BKB targeting/slow/taunt; BKB's +60% MR reduces Magical damage (~1045 * 0.44 * 0.732 * 0.40 = ~137..138)!
    s.observe_damage_since(m_lb, foe)
        .by(Ab::LIFE_BREAK)
        .assert_in(Interval::data(
            "Life Break R3 BKB-reduced Magical damage",
            132..=144,
        ));

    // Auto-attack on landing: within 850ms Huskar lands an auto-attack on foe!
    let m_aa = s.checkpoint();
    s.advance(850.ms());
    s.observe_damage_since(m_aa, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Life Break auto-attack on landing",
            40..=250,
        ));
}

#[test]
fn life_break_lotus_reflect_and_interrupts() {
    // 1. Lotus Orb reflects Life Break (both leap and take Life Break damage!).
    // 2. Non-piercing stun (Sven Storm Bolt) does NOT interrupt leap;
    //    BKB-piercing disable (Bane Fiend's Grip) DOES stop leap mid-flight with 0 slow/damage!
    let (mut s, [h, foe, sven, bane]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(18)
            .skills(&[(Ab::LIFE_BREAK, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(1)
            .items([ItemId::HEART, ItemId::LOTUS_ORB])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .at(arena_offset(500, 220))
            .level(7)
            .skills(&[(Ab::STORM_BOLT, 4)])
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::BANE)
            .at(arena_offset(535, 100)) // distance 544u < 550u Life Break range, clear of foe (500,0) and Sven (500,220)!
            .level(6)
            .skills(&[(Ab::FIENDS_GRIP, 1)])
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Lotus Orb reflects Life Break -> BOTH take Life Break damage!
    s.hero(foe).use_item_on(ItemId::LOTUS_ORB, foe).until_cast();
    let m_lot = s.checkpoint();
    s.hero(h).cast_on(Ab::LIFE_BREAK, foe).until_cast();
    s.advance(1.5.s());
    s.hero(h).hold();
    s.observe_damage_since(m_lot, foe)
        .by(Ab::LIFE_BREAK)
        .assert_in(Interval::data("Lotus Life Break hits foe", 200..=700));
    s.observe_damage_since(m_lot, h)
        .by(Ab::LIFE_BREAK)
        .assert_in(Interval::data("Lotus Life Break hits Huskar", 200..=1500));

    // 2. Non-piercing Sven Storm Bolt does NOT stop leap!
    s.hero(foe).at(arena_offset(1200, 0)).hold();
    s.hero(h).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(sven).cast_on(Ab::STORM_BOLT, h).until_cast();
    s.hero(h)
        .cast_on(Ab::LIFE_BREAK, sven)
        .until_effect(sven, Ef::HUSKAR_LIFE_BREAK_SLOW);
    s.hero(h).hold();

    // 3. Piercing Bane Fiend's Grip (0.4s cast point) lands mid-leap (0.3s cast point + 0.35s flight)
    //    and STOPS leap mid-flight (no slow on Bane)!
    s.strong_dispel_debuffs(h);
    s.hero(h).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(bane).move_to(arena_offset(420, 100));
    s.advance(300.ms());
    s.hero(bane).hold().at(arena_offset(535, 100)).hold();
    s.hero(h).cast_on(Ab::LIFE_BREAK, bane);
    s.advance(50.ms());
    s.hero(bane).cast_on(Ab::FIENDS_GRIP, h).until_cast();
    s.advance(1.s());
    s.observe(h)
        .has_effect(Ef::HUSKAR_LIFE_BREAK_CHARGE)
        .assert_false();
    s.observe(bane)
        .has_effect(Ef::HUSKAR_LIFE_BREAK_SLOW)
        .assert_false();
}

#[test]
fn life_break_linkens_blocks_at_cast_start_without_leaping() {
    // Live Dota 7029: casting Life Break on a Linken's Sphere target consumes Linken's at cast start
    // without leaping at all (pos == ARENA_WEST, 0 damage, no slow); a second cast after Linken's is
    // popped DOES leap and apply Life Break slow (positive control).
    let (mut s, [h, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(18)
            .skills(&[(Ab::LIFE_BREAK, 3)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(500)
            .level(1)
            .items([ItemId::HEART, ItemId::LINKENS_SPHERE])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m_lk = s.checkpoint();
    s.hero(h).cast_on(Ab::LIFE_BREAK, foe).until_cast();
    s.advance(1.s());
    s.hero(h).hold();
    s.observe(h).pos.assert_eq(ARENA_WEST);
    s.observe(foe)
        .has_effect(Ef::HUSKAR_LIFE_BREAK_SLOW)
        .assert_false();
    s.observe_damage_since(m_lk, foe)
        .by(Ab::LIFE_BREAK)
        .assert_eq(0);

    // Positive control: Linken's is now on CD -> 2nd Life Break leaps > 300u and applies slow!
    s.hero(h).refresh_hero(true, true);
    s.hero(h)
        .cast_on(Ab::LIFE_BREAK, foe)
        .until_effect(foe, Ef::HUSKAR_LIFE_BREAK_SLOW);
    s.hero(h).hold();
    s.observe(h).pos.assert_outside(ARENA_WEST, fx(300));
}

#[test]
fn life_break_euls_abort_and_scepter_taunt_dispel_probe() {
    // 1. Target casting Eul's Cyclone mid-Life Break leap aborts Life Break with 0 damage & 0 slow!
    // 2. Scepter Taunt (with Scepter kept equipped): check whether Basic Dispel clears Scepter Taunt!
    let (mut s, [h, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(18)
            .skills(&[(Ab::LIFE_BREAK, 3)])
            .items([item("item_ultimate_scepter")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(720)
            .level(1)
            .items([ItemId::HEART, ItemId::CYCLONE])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Target Cyclones itself mid-leap -> aborts Life Break (0 dmg, no slow, no taunt)!
    let m_cy = s.checkpoint();
    s.hero(h)
        .cast_on(Ab::LIFE_BREAK, foe)
        .until_effect(h, Ef::HUSKAR_LIFE_BREAK_CHARGE);
    s.advance(100.ms());
    s.hero(foe).use_item_on(ItemId::CYCLONE, foe).until_cast();
    s.advance(1.s());
    s.observe_damage_since(m_cy, foe)
        .by(Ab::LIFE_BREAK)
        .assert_eq(0);
    s.observe(foe)
        .has_effect(Ef::HUSKAR_LIFE_BREAK_SLOW)
        .assert_false();
    s.advance(2.s()); // wait Cyclone end

    // 2. Normal Scepter Life Break applies Taunt; check Basic Dispel on Scepter Taunt!
    s.hero(h).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(h)
        .cast_on(Ab::LIFE_BREAK, foe)
        .until_effect(foe, Ef::HUSKAR_LIFE_BREAK_SLOW);
    s.hero(h).hold();
    s.observe(foe).taunted.assert_true();
    s.basic_dispel_debuffs(foe);
    s.observe(foe).taunted.assert_true();
}

#[test]
fn life_break_scepter_backpack_mid_leap_cancels_taunt() {
    // Live Dota 7029: Life Break checks HasScepter() ON LANDING — backpacking Scepter mid-leap
    // still deals damage & slow (control) but applies NO Taunt (taunted == false).
    let (mut s, [h, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(18)
            .skills(&[(Ab::LIFE_BREAK, 3)])
            .items([item("item_ultimate_scepter")])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(720)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Positive control: keeping Scepter equipped applies Taunt on landing!
    s.hero(h)
        .cast_on(Ab::LIFE_BREAK, foe)
        .until_effect(foe, Ef::HUSKAR_LIFE_BREAK_SLOW);
    s.hero(h).hold();
    s.observe(foe).taunted.assert_true();
    s.advance(5.2.s());

    // Cast Life Break WITH Scepter, backpack Scepter mid-leap -> slow lands, NO Taunt!
    s.hero(h).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(h)
        .cast_on(Ab::LIFE_BREAK, foe)
        .until_effect(h, Ef::HUSKAR_LIFE_BREAK_CHARGE);
    s.hero(h)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.wait_effect(foe, Ef::HUSKAR_LIFE_BREAK_SLOW);
    s.hero(h).hold();
    s.observe(foe).taunted.assert_false();
}

/// Level 18 Huskar with rank 3 Life Break and a Scepter who has just broken a level 20 Sven, whose
/// Aeon Disk it set off.
fn life_broken_under_aeon_disk() -> (TestServer, SeatHandle) {
    let (mut s, [huskar, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(18)
            .learn(Ab::LIFE_BREAK, 3)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(20)
            .item("item_aeon_disk")
            .held()
            .no_auto_attack(),
    ])
    .build();
    // The disk is ready 6 seconds after it is picked up, and goes off below 70% of 2250 health.
    s.advance(6.5.s());
    s.set_hp(foe, 1600);
    s.hero(huskar)
        .cast_on(Ab::LIFE_BREAK, foe)
        .until_effect(foe, Ef::AEON_DISK_BUFF);
    s.advance(100.ms());
    (s, foe)
}

#[test]
#[ignore = "pv3 RED: the slow of Life Break is lost when its damage sets off Aeon Disk: move \
            speed live 130, Rust 325"]
fn life_break_slows_the_enemy_whose_aeon_disk_it_sets_off() {
    let (s, foe) = life_broken_under_aeon_disk();
    // Control: the disk is shielding him.
    s.observe(foe).has_effect(Ef::AEON_DISK_BUFF).assert_true();
    // 60% off Sven's 325.
    s.observe(foe).move_speed.assert_eq(fx(130));
}

#[test]
#[ignore = "pv3 RED: the taunt runs its whole 3 seconds under the 75% status resistance of Aeon \
            Disk: 1 s in, taunted live false, Rust true"]
fn life_break_scepter_taunt_is_shortened_by_the_status_resistance_of_aeon_disk() {
    // 3 seconds under 75% status resistance are 0.75.
    let (mut s, foe) = life_broken_under_aeon_disk();
    // Control: taunted by the hit.
    s.observe(foe).taunted.assert_true();
    s.advance(1.s());
    s.observe(foe).taunted.assert_false();
}

#[test]
#[ignore = "pv3 RED: an item ordered under a taunt is refused instead of used as the taunt ends: \
            3.3 s in, debuff immune live true, Rust false"]
fn black_king_bar_ordered_under_the_taunt_of_life_break_is_used_as_the_taunt_ends() {
    let (mut s, [huskar, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(18)
            .learn(Ab::LIFE_BREAK, 3)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(20)
            .item("item_black_king_bar")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(huskar)
        .cast_on(Ab::LIFE_BREAK, foe)
        .until_effect(foe, Ef::HUSKAR_LIFE_BREAK_TAUNT);
    s.advance(1.s());
    s.hero(foe)
        .try_use_item("item_black_king_bar")
        .allow_rejected();
    s.advance(100.ms());
    // Control: the order waits while the 3 seconds of the taunt run.
    s.observe(foe).taunted.assert_true();
    s.observe(foe).debuff_immune.assert_false();
    s.advance(2.2.s());
    s.observe(foe).debuff_immune.assert_true();
}
