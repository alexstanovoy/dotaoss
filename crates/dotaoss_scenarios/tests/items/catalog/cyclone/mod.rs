//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Eul's Scepter of Divinity (`item_cyclone` + `item_recipe_cyclone`).
//!
//! Build 7029 KV: cost `2600` (`item_staff_of_wizardry` 1000 + `item_void_stone` 700 [Secret] +
//! `item_wind_lace` 225 + `item_recipe_cyclone` 675), `AbilityCastRange = 550`,
//! `AbilityManaCost = 175`, `AbilityCooldown = 23.0`, `AbilitySharedCooldown = "cyclone"`,
//! `bonus_intellect = 10`, `bonus_mana_regen = 2.5`, `bonus_movement_speed = 20`,
//! `cyclone_duration = 2.5`, `tooltip_drop_damage = 50`.

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset, fixed,
};

/// Passive stats (`+10` INT = `+120` mana, `+20` flat MS, `+2.5` mana regen), self-cyclone
/// (Basic dispel clearing Root, `2.5s` invulnerable + stunned, `0` landing damage, `175` mana,
/// `23s` CD), enemy-cyclone (Basic dispel clearing Ghost Scepter, `2.5s` invulnerable + stunned,
/// `50` magical landing damage credited to `item_cyclone`), ally-target rejection, and drop.
#[test]
fn cyclone_stats_self_dispel_zero_dmg_enemy_50_landing_dmg_and_ally_reject() {
    // L1 Mars: INT 21 (327 mana), MS 310. With Eul's: INT 31 (447 mana), MS 330.
    // Target: L1 Sven (16 INT -> 27.0% MR -> 0.73 mult; 50 * 0.73 = 36.5 -> 36..=37).
    let (mut s, [mars, ally, sven]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_cyclone"),
        Seat::rad(HeroId::SVEN).east(200),
        Seat::dire(HeroId::SVEN).east(350).item("item_ghost"),
    ])
    .passive()
    .build();

    // 1. Passive stats on Mars (+10 INT = +120 mana, +20 flat MS).
    s.observe(mars).max_mana.assert_eq(447);
    s.observe(mars).move_speed.assert_eq(fixed!(330));

    // 2. Ally target is rejected (unlike Wind Waker!).
    s.hero(mars)
        .try_use_item_on("item_cyclone", ally)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(ally).has_effect(Ef::CYCLONE).assert_false();
    s.observe(mars)
        .item("item_cyclone")
        .cooldown
        .assert_eq(0.s());

    // 3. Self-cast: dispels Root, spends 175 mana (447 -> 272), enters 23s CD, invulnerable +
    // stunned for 2.5s, deals ZERO landing damage on self!
    s.hero(sven).control(mars, ControlKind::Root, 5.s());
    s.advance(100.ms());
    s.observe(mars).rooted.assert_true();
    let m_self = s.checkpoint();
    s.hero(mars).use_item_on("item_cyclone", mars).until_cast();
    s.observe(mars).rooted.assert_false();
    s.observe(mars).has_effect(Ef::CYCLONE).assert_true();
    s.observe(mars).invulnerable.assert_true();
    s.observe(mars).stunned.assert_true();
    s.observe(mars).mana.assert_in(Interval::data(
        "Eul's 175 mana cost from 447 (+ ~0.1 regen)",
        272..=274,
    ));
    s.observe(mars)
        .item("item_cyclone")
        .cooldown
        .assert_in(Interval::data("Eul's 23s CD", 22.5.s()..=23.0.s()));

    // Mid-cyclone at +1.2s: still cycloned & invulnerable; past +2.7s: landed with 0 damage!
    s.advance(1.2.s());
    s.observe(mars).has_effect(Ef::CYCLONE).assert_true();
    s.advance(1.5.s());
    s.observe(mars).has_effect(Ef::CYCLONE).assert_false();
    s.observe(mars).invulnerable.assert_false();
    s.observe_damage_since(m_self, mars)
        .by_item("item_cyclone")
        .assert_eq(0);

    // 4. Enemy-cast: dispels enemy's Ghost Scepter (Basic dispel!), lifts for 2.5s (0 dmg mid-air),
    // lands for 50 magical damage (50 * 0.73 = 36.5 -> 36..=37 credited to `item_cyclone`)!
    s.hero(mars).refresh_hero(true, true);
    s.hero(sven).use_item("item_ghost").until_cast();
    s.advance(100.ms());
    s.observe(sven).ethereal.assert_true();
    let m_foe = s.checkpoint();
    s.hero(mars).use_item_on("item_cyclone", sven).until_cast();
    s.observe(sven).ethereal.assert_false();
    s.observe(sven).has_effect(Ef::CYCLONE).assert_true();
    s.observe(sven).invulnerable.assert_true();
    s.advance(1.2.s());
    s.observe_damage_since(m_foe, sven)
        .by_item("item_cyclone")
        .assert_eq(0);
    s.advance(1.6.s());
    s.observe(sven).has_effect(Ef::CYCLONE).assert_false();
    s.observe_damage_since(m_foe, sven)
        .by_item("item_cyclone")
        .assert_in(Interval::data(
            "Eul's 50 magical landing dmg on 27% MR Sven: 36.5",
            36..=37,
        ));

    // 5. Drop loses +10 INT (+120 mana) and +20 MS immediately.
    s.hero(mars).drop_item("item_cyclone", ARENA_WEST);
    s.advance(200.ms());
    s.observe(mars).max_mana.assert_eq(327);
    s.observe(mars).move_speed.assert_eq(fixed!(310));
}

/// Eul's Scepter interacts with Linken's Sphere (blocked), Lotus Orb (reflected onto caster),
/// active BKB (debuff-immune target is neither stunned nor invulnerable), Mute vs Silence, and
/// backpack `0.5×` cooldown ticking.
#[test]
fn cyclone_linkens_lotus_bkb_mute_silence_and_backpack() {
    let (mut s, [mars, sven]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_cyclone"),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .item(ItemId::LINKENS_SPHERE)
            .item("item_lotus_orb")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks enemy Cyclone; Eul's enters 23s CD.
    s.hero(mars).use_item_on("item_cyclone", sven).until_cast();
    s.observe(sven).has_effect(Ef::CYCLONE).assert_false();
    s.observe(sven)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's 14s CD popped by Cyclone",
            13.0.s()..=14.0.s(),
        ));

    // 2. Backpacked Cyclone ticks 23s CD at 0.5x (~21.0s left after 4s).
    s.hero(mars).backpack("item_cyclone", 0);
    s.advance(4.s());
    s.observe(mars)
        .item("item_cyclone")
        .cooldown
        .assert_in(Interval::data(
            "Backpacked Eul's ticks 23s CD at 0.5x (~21.0s left after 4s)",
            20.4.s()..=21.4.s(),
        ));
    s.hero(mars).unbackpack("item_cyclone", 0);
    s.advance(6.2.s());

    // 3. Lotus Orb reflects Cyclone onto Mars (both Sven and Mars cycloned!).
    s.hero(sven)
        .drop_item(ItemId::LINKENS_SPHERE, arena_east(350));
    s.advance(200.ms());
    s.hero(mars).refresh_hero(true, true);
    s.hero(sven)
        .use_item_on("item_lotus_orb", sven)
        .until_cast();
    s.advance(100.ms());
    s.hero(mars).use_item_on("item_cyclone", sven).until_cast();
    s.advance(100.ms());
    s.observe(sven).has_effect(Ef::CYCLONE).assert_true();
    s.observe(mars).has_effect(Ef::CYCLONE).assert_true();
    // Advance past full 6s Lotus Orb expiry before testing BKB!
    s.advance(6.5.s());

    // 4. Active BKB blocks enemy Cyclone stun/invulnerability (debuff stays dormant);
    // Mute blocks self-Cyclone; Silence allows self-Cyclone!
    s.hero(mars).refresh_hero(true, true);
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(mars)
        .try_use_item_on("item_cyclone", sven)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(sven).invulnerable.assert_false();
    s.observe(sven).stunned.assert_false();

    s.hero(mars).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(mars)
        .try_use_item_on("item_cyclone", mars)
        .allow_rejected();
    s.advance(100.ms());
    s.observe(mars).has_effect(Ef::CYCLONE).assert_false();

    s.advance(2.1.s());
    s.hero(mars).control(mars, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(mars).silenced.assert_true();
    s.hero(mars).use_item_on("item_cyclone", mars).until_cast();
    s.observe(mars).has_effect(Ef::CYCLONE).assert_true();
    s.observe(mars).silenced.assert_false();
}

/// Eul's Scepter and Wind Waker share the `"cyclone"` cooldown: casting Eul's puts the carried
/// Wind Waker on Eul's own `23s` (not Wind Waker's `19s`), so Wind Waker cannot be cast while it
/// runs. Live 7029 shows the shared wait on Wind Waker three ticks after the cast and one `0.1s`
/// read step below Eul's (`22.41s` vs `22.5s` at `+0.5s`).
#[test]
fn cyclone_puts_wind_waker_on_its_23s_shared_cooldown() {
    let (mut s, [mars, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_cyclone")
            .item("item_wind_waker"),
        Seat::dire(HeroId::SVEN).east(300),
        Seat::dire(HeroId::LINA).east(450),
    ])
    .passive()
    .build();

    s.hero(mars).use_item_on("item_cyclone", foe1).until_cast();
    s.observe(foe1).has_effect(Ef::CYCLONE).assert_true();
    s.observe(mars)
        .item("item_cyclone")
        .cooldown
        .assert_eq(23.s());

    s.advance(500.ms());
    s.observe(mars)
        .item("item_wind_waker")
        .cooldown
        .assert_in(Interval::data(
            "Eul's 23s - 0.5s, read one 0.1s step low on live",
            22.4.s()..=22.5.s(),
        ));
    s.hero(mars)
        .try_use_item_on("item_wind_waker", foe2)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(foe2).invulnerable.assert_false();
}

/// Eul's Scepter cast on self `0.5s` into a TP Scroll channel does not break it: the unit-target
/// order waits on live 7029 like the `IMMEDIATE` items do (no cyclone at `+0.3s`), and the TP
/// lands. Outside a channel the same self-cast cyclones at once in both engines.
#[test]
fn cyclone_self_cast_mid_tp_scroll_waits_for_the_channel() {
    let (mut s, [mars, _foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_cyclone")
            .item("item_tpscroll"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();

    s.hero(mars).use_item_on("item_cyclone", mars).until_cast();
    s.observe(mars).has_effect(Ef::CYCLONE).assert_true();
    s.advance(2.7.s());
    s.observe(mars).has_effect(Ef::CYCLONE).assert_false();

    let fountain = super::begin_second_fountain_tp(&mut s, mars);
    s.hero(mars)
        .try_use_item_on("item_cyclone", mars)
        .allow_rejected();
    s.advance(300.ms());
    s.observe(mars).has_effect(Ef::CYCLONE).assert_false();

    s.advance(2.7.s());
    super::assert_landed_at_fountain(&mut s, mars, fountain);
}

/// Tempest Double copies Eul's Scepter, as it copies the Ogre Axe beside it.
#[test]
fn cyclone_is_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_cyclone", true);
}

/// Eul's Scepter can target enemy lane creeps as well as enemy heroes (cycloning the creep and
/// starting the 23s cooldown in both live Dota 7029 and dotaoss).
#[test]
fn cyclone_can_target_enemy_lane_creeps() {
    let (mut s, [mars, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARS).item("item_cyclone"),
        Seat::dire(HeroId::SVEN).east(300),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(mars, Team::Dire, arena_offset(0, -250));
    s.unit(creep).hold();
    s.advance(100.ms());

    // Control: casting Eul's on the enemy hero cyclones him and starts the 23s cooldown.
    s.hero(mars).use_item_on("item_cyclone", foe).until_cast();
    s.observe(foe).has_effect(Ef::CYCLONE).assert_true();
    s.observe(mars)
        .item("item_cyclone")
        .cooldown
        .assert_in(Interval::data(
            "Control: Eul's 23s CD on hero",
            22.5.s()..=23.0.s(),
        ));

    // Refresh Eul's and cast on the enemy melee creep -> cyclones creep and starts 23s CD.
    s.hero(mars).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(mars).use_item_on("item_cyclone", creep).until_cast();
    s.advance(100.ms());
    s.observe(creep).has_effect(Ef::CYCLONE).assert_true();
    s.observe(mars)
        .item("item_cyclone")
        .cooldown
        .assert_in(Interval::data(
            "Eul's on enemy lane creep starts 23s CD",
            22.5.s()..=23.0.s(),
        ));
}

/// Eul's Scepter landing damage (50 Magical) is amplified by Spell Amplification (Kaya and Sange
/// +10% raises 50 * 0.73 = 36.5 to 55 * 0.73 = 40.15 on L1 Sven).
#[test]
fn cyclone_drop_damage_scales_with_spell_amp() {
    let (mut s, [mars, sven]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_cyclone")
            .item("item_kaya_and_sange"),
        Seat::dire(HeroId::SVEN).east(350).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    let m = s.checkpoint();
    s.hero(mars).use_item_on("item_cyclone", sven).until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m, sven)
        .by_item("item_cyclone")
        .assert_in(Interval::data(
            "Eul's 50 * 1.10 * 0.73 = 40.15 with Kaya and Sange",
            39..=41,
        ));
}
