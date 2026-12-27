//! Comprehensive parity scenarios for Rod of Atos (`item_rod_of_atos` +
//! `item_recipe_rod_of_atos`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 2250 (`item_staff_of_wizardry` 1000 + `item_vitality_booster` 1000 +
//! `item_recipe_rod_of_atos` 250).
//! Carried: `+15` INT, `+275` HP.
//! Active Cripple (`UNIT_TARGET`, enemy hero/basic, `1100` cast range, `100` mana, `18 s` CD,
//! `1900` projectile speed, `2.0 s` root, `SPELL_DISPELLABLE_YES`, disjointable, blocked by BKB /
//! Linken's Sphere, reflected by Lotus Orb).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn rod_of_atos_recipe_combine_stats_1100_range_root_duration_dispel_aether_and_backpack() {
    // L1 Lion: max_hp 560, max_mana 303, dmg 51.
    // Rod of Atos: +275 HP -> 835, +15 INT (+180 mana -> 483, +15 dmg -> 66).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION),
        Seat::dire(HeroId::TIDEHUNTER).east(1050),
    ])
    .passive()
    .build();

    s.hero(lion).item("item_recipe_rod_of_atos");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_rod_of_atos")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(560);

    s.hero(lion)
        .item("item_staff_of_wizardry")
        .item("item_vitality_booster");
    s.advance(200.ms());
    s.observe(lion).item("item_rod_of_atos").has.assert_true();
    s.observe(lion)
        .item("item_recipe_rod_of_atos")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(835);
    s.observe(lion).max_mana.assert_eq(483);
    s.observe(lion).attack_damage.assert_eq(66);

    // Cast from 1050 u (inside 1100 u bare cast range): costs 100 mana, 18 s CD,
    // projectile flight 1050/1900 = ~0.55 s -> roots foe for 2.0 s!
    s.hero(lion).set_vitals(None, Some(250));
    s.hero(lion)
        .use_item_on("item_rod_of_atos", foe)
        .until_cast();
    s.advance(100.ms());
    s.observe(lion)
        .mana
        .assert_in(Interval::data("250 - 100 mana = 150", 149..=153));
    s.observe(lion)
        .item("item_rod_of_atos")
        .cooldown
        .assert_in(Interval::data("18 s Atos CD", 17.4.s()..=18.1.s()));
    // Mid-flight (100 ms): not rooted yet.
    s.observe(foe).rooted.assert_false();
    // Landed (+650 ms total): rooted! Still rooted at +1.4 s after land, free at +2.3 s!
    s.advance(600.ms());
    s.observe(foe).rooted.assert_true();
    s.observe(foe)
        .has_effect(Ef::ROD_OF_ATOS_DEBUFF)
        .assert_true();
    s.advance(1.2.s());
    s.observe(foe).rooted.assert_true();
    s.advance(1.1.s());
    s.observe(foe).rooted.assert_false();
    s.observe(foe)
        .has_effect(Ef::ROD_OF_ATOS_DEBUFF)
        .assert_false();

    // Aether Lens (+225 cast range -> 1325 u): casts at 1250 u without moving; basic dispel clears root!
    s.hero(lion)
        .item("item_aether_lens")
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(1250));
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_rod_of_atos", foe)
        .until_cast();
    s.observe(lion).pos.assert_within(
        ARENA_WEST,
        Interval::data("cast at 1250 u without moving", fx(0)..=fx(20)),
    );
    s.advance(800.ms());
    s.observe(foe).rooted.assert_true();
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe).rooted.assert_false();

    // Backpack ticks CD at 0.5x and removes stats; unbackpack restores after 6 s mute; drop removes stats.
    s.hero(lion).backpack("item_rod_of_atos", 0);
    s.advance(4.s());
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion)
        .item("item_rod_of_atos")
        .cooldown
        .assert_in(Interval::data(
            "backpack 0.5x CD ~15.1 s left",
            14.3.s()..=16.0.s(),
        ));
    s.hero(lion).unbackpack("item_rod_of_atos", 0);
    s.advance(6.5.s());
    s.observe(lion).max_hp.assert_eq(835);
    s.hero(lion).drop_item("item_rod_of_atos", arena_east(-40));
    s.advance(200.ms());
    s.observe(lion).max_hp.assert_eq(560);
}

#[test]
fn rod_of_atos_disjoint_linkens_lotus_bkb_silence_break_and_mute() {
    let (mut s, [lion, foe_blink, foe_linkens, foe_lotus]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_rod_of_atos", "item_energy_booster"]),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(800)
            .items(["item_blink", "item_black_king_bar"]),
        Seat::dire(HeroId::SVEN).east(400).item("item_sphere"),
        Seat::dire(HeroId::LINA).east(-350).item("item_lotus_orb"),
    ])
    .passive()
    .build();

    // 1) Disjointable by Blink Dagger mid-flight: foe blinks away -> never rooted!
    s.hero(lion)
        .use_item_on("item_rod_of_atos", foe_blink)
        .until_cast();
    s.advance(150.ms());
    s.hero(foe_blink)
        .use_item_on("item_blink", arena_east(1300))
        .until_cast();
    s.advance(700.ms());
    s.observe(foe_blink).rooted.assert_false();

    // 2) Linken's Sphere blocks Rod of Atos (Sphere enters 14 s CD, foe not rooted).
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion)
        .use_item_on("item_rod_of_atos", foe_linkens)
        .until_cast();
    s.advance(400.ms());
    s.observe(foe_linkens).rooted.assert_false();
    s.observe(foe_linkens)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's blocked Atos (14 s CD)",
            13.0.s()..=14.1.s(),
        ));

    // 3) Lotus Orb reflects Rod of Atos back onto Lion (both rooted!).
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe_lotus)
        .use_item_on("item_lotus_orb", foe_lotus)
        .until_cast();
    s.hero(lion)
        .use_item_on("item_rod_of_atos", foe_lotus)
        .until_cast();
    s.advance(500.ms());
    s.observe(foe_lotus).rooted.assert_true();
    s.observe(lion).rooted.assert_true();

    // 4) BKB blocks Rod of Atos; Silence & Break allow casting; Mute blocks casting!
    s.advance(2.3.s());
    s.hero(foe_blink)
        .at(arena_east(500))
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(lion)
        .refresh_hero(true, true)
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s());
    s.hero(lion)
        .use_item_on("item_rod_of_atos", foe_blink)
        .until_cast();
    s.advance(500.ms());
    s.observe(foe_blink).rooted.assert_false();

    // Mute blocks Rod of Atos (put rejected check last).
    s.advance(2.8.s());
    s.hero(lion).refresh_hero(true, true).mute(3.s());
    s.hero(lion)
        .try_use_item_on("item_rod_of_atos", foe_linkens)
        .expect_any_rejected();
}

#[test]
fn rod_of_atos_cast_locks_gleipnir_on_shared_atos_cooldown() {
    // Live Dota 7029 enforces the "atos" AbilitySharedCooldown lazily: right after Atos the
    // Gleipnir still reads 0 s, but ordering it is refused and it then shows the group's remaining
    // cooldown, exactly as dotaoss (which shows it eagerly) does.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_rod_of_atos", "item_gungir"]),
        Seat::dire(HeroId::TIDEHUNTER).east(400),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_rod_of_atos", foe)
        .until_cast();
    s.observe(lion)
        .item("item_rod_of_atos")
        .cooldown
        .assert_eq(18.s());
    s.hero(lion)
        .try_use_item_on("item_gungir", arena_east(400))
        .allow_rejected();
    s.advance(300.ms());
    // Refused: Gleipnir carries the 18 s group cooldown, 10 ticks spent (not its own 17 s).
    s.observe(lion)
        .item("item_gungir")
        .cooldown
        .assert_in(Interval::data(
            "18 s atos group - 10 ticks (+-1 tick; live 17.677, dotaoss 17.667)",
            17.63.s()..=17.7.s(),
        ));
}

#[test]
fn rod_of_atos_cooldown_carries_into_gleipnir_on_upgrade() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_rod_of_atos"),
        Seat::dire(HeroId::TIDEHUNTER).east(400),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_rod_of_atos", foe)
        .until_cast();
    s.advance(1.s());
    s.hero(lion)
        .item("item_point_booster")
        .item("item_chasm_stone")
        .item("item_recipe_gungir");
    s.advance(100.ms());
    s.observe(lion).item("item_gungir").has.assert_true();
    s.observe(lion)
        .item("item_gungir")
        .cooldown
        .assert_in(Interval::data(
            "18 s Atos CD - 1.1 s - 0..=3 combine frames (live 16.843, dotaoss 16.8)",
            16.75.s()..=16.9.s(),
        ));
}

#[test]
fn rod_of_atos_interrupts_tp_scroll_and_scales_with_status_resistance() {
    // Rod of Atos 2.0s root cancels an active TP Scroll channel and is shortened by Sange & Yasha
    // Status Resistance (20% -> 1.6s: rooted at 1.1s, unrooted by 1.85s, before bare 2.0s).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_rod_of_atos"),
        Seat::dire(HeroId::SVEN)
            .east(500)
            .item("item_tpscroll")
            .item("item_sange_and_yasha"),
    ])
    .passive()
    .build();

    let dire_home = s.fountain_pos(dotaoss_proto::Team::Dire);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_tpscroll", dire_home);
    s.advance(400.ms());
    s.hero(lion)
        .use_item_on("item_rod_of_atos", foe)
        .until_effect(foe, Ef::ROD_OF_ATOS_DEBUFF);
    s.observe(foe).rooted.assert_true();

    // Status Resistance shortens 2.0s root to 1.6s: still rooted at +1.0s, free by +1.85s.
    s.advance(1.0.s());
    s.observe(foe).rooted.assert_true();
    s.advance(850.ms());
    s.observe(foe).rooted.assert_false();

    // TP Scroll was interrupted: foe remains at east(500) well after the 3.0s channel would finish.
    s.advance(2.0.s());
    s.observe(foe).pos.assert_within(
        arena_east(500),
        Interval::data("Atos interrupted TP Scroll", fx(0)..=fx(30)),
    );
}
