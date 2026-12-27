//! Comprehensive parity scenarios for Flicker (`item_flicker`, Tier 4 neutral artifact,
//! Dota 7.42a build 7029).
//!
//! KV (`items.txt` / `neutral_items.txt`): Tier 4 (`50:00`, craft cost `14` / recraft `6`
//! Madstone, `pool_a`), `IMMEDIATE | NO_TARGET | ROOT_DISABLES`, `8 s` CD, `0` mana,
//! `min_range = 200`, `max_range = 600` (`apply_curio_bonus = 1`), `bonus_movement_speed = 0`.
//! Performs a basic dispel, disjoints projectiles, and blinks `200..600 u` forward unless the
//! carrier took player-sourced damage within the last `3 s` (in which case it blinks in place
//! while still dispelling).

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId, ControlKind, HeroId, Target, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

use dotaoss_scenarios::helpers::fx;

#[test]
fn flicker_blinks_200_to_600_dispel_disjoint_8s_cd_and_3s_hero_damage_in_place() {
    let origin = arena_east(400);
    let (mut s, [lion, foe, cm]) = TestServer::arena([
        Seat::rad(HeroId::LION).east(400).neutral(
            4,
            "item_flicker",
            Some(item("item_enhancement_vampiric")),
        ),
        Seat::dire(HeroId::SVEN)
            .east(1000)
            .level(6)
            .learn(AbilityId::STORM_BOLT, 1),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .east(850)
            .level(6)
            .learn(AbilityId::CRYSTAL_NOVA, 1),
    ])
    .passive()
    .build();

    // bonus_movement_speed = 0: L1 Lion stays at exact 290 MS.
    s.observe(lion).move_speed.assert_eq(fx(290));

    // 1) Basic dispel + 200..600 u blink + 8 s CD + disjoints Storm Hammer!
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 4.s());
    s.hero(foe)
        .cast_on(AbilityId::STORM_BOLT, lion)
        .until_cast();
    s.advance(150.ms());
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion)
        .item("item_flicker")
        .cooldown
        .assert_in(Interval::data("8 s Flicker CD", 7.4.s()..=8.1.s()));
    s.observe(lion).silenced.assert_false();
    s.observe(lion).pos.assert_within(
        origin,
        Interval::data("Flicker max range 600 u", fx(0)..=fx(605)),
    );
    s.observe(lion).pos.assert_outside(origin, fx(195));
    // Storm Hammer disjointed -> never stuns Lion!
    s.advance(1.0.s());
    s.observe(lion).stunned.assert_false();

    // 2) Within 3 s of enemy hero damage (Crystal Nova): blinks IN PLACE (0 u move) AND STILL dispels slow!
    s.hero(lion).at(origin).refresh_hero(true, true);
    s.hero(cm)
        .cast_on(AbilityId::CRYSTAL_NOVA, origin)
        .until_cast();
    s.advance(200.ms());
    // Crystal Nova slows L1 Lion (290 * 0.8 = 232).
    s.observe(lion).move_speed.assert_eq(fx(232));
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion).pos.assert_within(
        origin,
        Interval::data("blinks in place within 3 s of hero damage", fx(0)..=fx(5)),
    );
    s.observe(lion).move_speed.assert_eq(fx(290));

    // 3) After 3.3 s (past 3 s window): blinks 200..600 u again!
    s.advance(3.3.s());
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion).pos.assert_within(
        origin,
        Interval::data("blinks <= 600 u after 3 s window", fx(0)..=fx(605)),
    );
    s.observe(lion).pos.assert_outside(origin, fx(195));

    // 4) Enemy lane creep damage does NOT lock Flicker distance (blinks 200..600 u)!
    s.hero(lion).at(origin).refresh_hero(true, true);
    let creep = s.spawn_demo_melee_creep(lion, Team::Dire, arena_east(500));
    s.advance(100.ms());
    s.unit(creep).attack(lion).until_hit().stop();
    s.advance(100.ms());
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion).pos.assert_outside(origin, fx(195));
}

#[test]
fn flicker_root_disables_mute_blocks_and_break_allows() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(4, "item_flicker", Some(item("item_enhancement_vampiric"))),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(400)
            .item("item_rod_of_atos"),
    ])
    .passive()
    .build();

    // 1) Break does NOT disable Flicker.
    s.hero(lion).break_passives(3.s());
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(195));

    // 2) Root (Rod of Atos) disables Flicker (ROOT_DISABLES)!
    s.advance(3.2.s());
    s.hero(lion).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(foe)
        .use_item_on("item_rod_of_atos", lion)
        .until_cast();
    s.advance(400.ms());
    s.observe(lion).rooted.assert_true();
    s.hero(lion)
        .try_use_item("item_flicker")
        .expect_any_rejected();
    s.observe(lion).pos.assert_within(
        ARENA_WEST,
        Interval::data("rooted carrier did not blink", fx(0)..=fx(5)),
    );
}

#[test]
fn flicker_mute_blocks_cast() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).neutral(4, "item_flicker", Some(item("item_enhancement_vampiric"))),
        Seat::dire(HeroId::TIDEHUNTER).east(1500),
    ])
    .passive()
    .build();

    s.hero(lion).mute(3.s());
    s.hero(lion)
        .try_use_item("item_flicker")
        .expect_any_rejected();
}

#[test]
fn flicker_ordered_mid_tp_scroll_does_not_cancel_tp() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .neutral(4, "item_flicker", Some(item("item_enhancement_vampiric")))
            .items(["item_tpscroll", "item_ancient_janggo"]),
        Seat::dire(HeroId::TIDEHUNTER).east(2200),
    ])
    .passive()
    .build();

    let fountain = s.fountain_pos(Team::Radiant);
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion).use_item_on("item_tpscroll", fountain);
    s.advance(400.ms());
    // Control: an IGNORE_CHANNEL item ordered mid-channel goes off at once in both engines.
    s.hero(lion).use_item("item_ancient_janggo").until_cast();
    s.observe(lion)
        .item("item_ancient_janggo")
        .cooldown
        .assert_eq(45.s());
    s.hero(lion).use_neutral();
    s.advance(200.ms());
    // Live 7029 holds the order behind the channel: nothing has gone off yet...
    s.observe(lion)
        .item("item_flicker")
        .cooldown
        .assert_eq(0.s());
    s.advance(3.3.s());
    // ...the TP lands at the fountain...
    s.observe(lion).pos.assert_within(
        fountain,
        Interval::data("TP Scroll completes to Radiant Fountain", fx(0)..=fx(900)),
    );
    // ...and the held order goes off right after the landing.
    s.observe(lion)
        .item("item_flicker")
        .cooldown
        .assert_in(Interval::data(
            "held order fires as the TP lands, 0.6..=1.0 s before this read (live 7.2)",
            7.0.s()..=7.4.s(),
        ));
}

#[test]
fn flicker_leash_disables_cast_and_octarine_reduces_cd() {
    let (mut s, [lion, slark]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_octarine_core").neutral(
            4,
            "item_flicker",
            Some(item("item_enhancement_vampiric")),
        ),
        Seat::dire(HeroId::SLARK)
            .east(120)
            .learn(AbilityId::POUNCE, 1),
    ])
    .passive()
    .facing_each_other()
    .build();

    // Control: Octarine Core 20% CDR reduces Flicker's 8s CD to 6.4s when unimpeded.
    s.hero(lion).use_neutral().until_cast();
    s.observe(lion)
        .item("item_flicker")
        .cooldown
        .assert_in(Interval::data(
            "Octarine 20% CDR: 8s * 0.8 = 6.4s",
            6.1.s()..=6.5.s(),
        ));

    // Wait out CD, reset position, let Slark Pounce leash Lion -> Flicker is disabled by Leash!
    s.advance(6.6.s());
    s.hero(lion).at(ARENA_WEST).refresh_hero(true, true);
    s.hero(slark).at(arena_east(120)).face_toward(ARENA_WEST);
    s.advance(100.ms());
    s.hero(slark).cast(AbilityId::POUNCE).until_cast();
    s.advance(300.ms());
    let leashed_pos = s.view(lion).pos;
    s.hero(lion)
        .try_use_item("item_flicker")
        .expect_any_rejected();
    s.observe(lion)
        .item("item_flicker")
        .cooldown
        .assert_eq(0.ms());
    s.observe(lion).pos.assert_within(
        leashed_pos,
        Interval::data("leashed carrier cannot blink with Flicker", fx(0)..=fx(5)),
    );
}
