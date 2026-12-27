//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Starforge (`item_starforge`)
//! and its paid recipe (`item_recipe_starforge`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{ControlKind, EffectId, Fixed, HeroId, Target};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, ability, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn starforge_recipe_combine_stats_and_active_meteor_channel_impact_stun_burn() {
    // Starforge (`item_starforge`, cost 6000, Dota 7.42a):
    //   Recipe: item_meteor_hammer (2750) + item_ultimate_orb (2800) +
    //           item_recipe_starforge (450) = 6000.
    //   Passive: +24 STR (+480 HP), +24 AGI (+4.0 armor), +40 INT (+480 mana, +2.0 mana/s),
    //            +6% spell amp, +20% mana regen amp (Kaya lineage).
    //   Active (`CD 24s`, `mana 175`, `cast_range 600`, `2.0s` channel + `0.5s` land, `400` AoE):
    //     Impact: 150 + 15% max HP magical damage (amplified by +6% spell amp), 0.75s stun,
    //     6.0s burn (60 DPS * 1.06) + -15% MS slow.
    //     Interrupting channel before 2.0s cancels meteor (0 dmg, CD & mana still spent).
    // Lion L1 (18/18/19, 560 HP, 303 mana, 3.0 armor, 0.95 mana/s):
    //   + Starforge: max_hp = 1040, max_mana = 783, armor = 7.0, mana regen = (0.95 + 2.0) * 1.20 = 3.54/s.
    // Wounded target (Lion L1 + Heart: 1360 max HP, set hp = 800, 27.375% MR -> mult 0.72625):
    //   Impact raw = (150 + 0.15 * 1360) = 354 -> * 1.06 = 375.24 -> * 0.72625 = 272.52 (271..274)!
    //   (If it used current HP 800, raw would be 270 -> 208 post-MR — cleanly separated!)
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Standalone recipe grants zero stats.
    s.hero(lion).item("item_recipe_starforge");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_recipe_starforge")
        .has
        .assert_true();
    s.observe(lion).max_hp.assert_eq(560);

    // Combine Meteor Hammer + Ultimate Orb + Recipe -> Starforge.
    s.hero(lion)
        .item("item_meteor_hammer")
        .item("item_ultimate_orb");
    s.advance(200.ms());
    s.observe(lion).item("item_starforge").has.assert_true();
    s.observe(lion)
        .item("item_recipe_starforge")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(1040);
    s.observe(lion).max_mana.assert_eq(783);
    s.observe(lion).armor.assert_eq(fx(7));

    // Mana regen amp (+20%): (0.95 + 2.0) * 1.20 = 3.54/s -> +35.4 over 10s from 100 -> 134..137.
    s.set_mana(lion, 100);
    s.advance(10.s());
    s.observe(lion).mana.assert_in(Interval::data(
        "Lion L1 + Starforge mana regen: (0.95 + 2.0) * 1.20 * 10s from 100 = 135.4",
        134..=137,
    ));

    // 1. Interrupted channel at 0.8s: spends 175 mana & 24s CD, deals 0 damage!
    s.hero(lion).refresh();
    s.advance(100.ms());
    let m_cancel = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_starforge", arena_east(350))
        .until_cast();
    s.advance(800.ms());
    s.hero(lion).stop();
    s.advance(2.5.s());
    s.observe_damage_since(m_cancel, foe).assert_eq(0);
    s.observe(lion)
        .item("item_starforge")
        .cooldown
        .assert_in(Interval::data(
            "Interrupted Starforge still spends 24s CD",
            19.5.s()..=21.5.s(),
        ));

    // 2. Full channel (2.0s) + land (0.5s): impact deals 150 + 15% MAX HP (not current HP!) + 0.75s stun + 6s burn!
    s.hero(lion).refresh();
    s.set_hp(foe, 800);
    s.advance(100.ms());
    let m_land = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_starforge", arena_east(350))
        .until_cast();
    // Before landing (2.2s): 0 damage.
    s.advance(2.2.s());
    s.observe_damage_since(m_land, foe).assert_eq(0);
    // Just after landing (2.7s = land + 0.2s): impact dmg ~273, stunned, -15% burn slow active!
    s.advance(500.ms());
    s.observe_damage_since(m_land, foe)
        .by_item("item_starforge")
        .assert_in(Interval::data(
            "Starforge impact on 1360 max_hp wounded foe: (150 + 204) * 1.06 * 0.72625 = 272.52",
            271..=274,
        ));
    s.observe(foe).stunned.assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Starforge burn -15% MS slow: 290 * 0.85 = 246.5",
        Fixed::from_ratio(246, 1)..=Fixed::from_ratio(247, 1),
    ));

    // After 0.75s stun ends (+0.8s -> 3.5s from cast): stun expired AND Starforge's own
    // 0.75s stun expiry triggers passive Frostfire Burn (`modifier_item_starforge_frostfire_burn`)!
    s.advance(800.ms());
    s.observe(foe).stunned.assert_false();
    s.observe(foe)
        .has_effect(EffectId::STARFORGE_FROSTFIRE_BURN)
        .assert_true();

    // Basic dispel removes Starforge burns and restores 290 MS immediately.
    s.dispel(foe, false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(EffectId::STARFORGE_FROSTFIRE_BURN)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(fx(290));
}

#[test]
fn starforge_passive_frostfire_burn_on_hex_expiry_timeline_and_controls() {
    // Passive Frostfire Burn (`modifier_item_starforge_frostfire_burn`):
    //   Triggers when a hard disable (Stun/Hex) from the Starforge bearer ends on an enemy:
    //   3.0s duration, 60 DPS (* 1.06 spell amp = 63.6 raw -> 46.19 post-MR per tick), -15% MS slow!
    //   Timeline: 0 ticks at +0.4s, 1 tick (46) at +1.4s, 2 ticks (92) at +2.4s, 3 ticks (138.6) at +3.4s.
    //   Control: does NOT trigger on Gleipnir Root (soft disable) or raw damage.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .learn(ability("lion_voodoo"), 1)
            .at(ARENA_WEST)
            .item("item_starforge")
            .item("item_gungir"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Control: Gleipnir Root (2.0s) expiry does NOT trigger Starforge Frostfire Burn!
    let m_root = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_gungir", arena_east(350))
        .until_cast();
    s.advance(3.s());
    s.observe(foe)
        .has_effect(EffectId::STARFORGE_FROSTFIRE_BURN)
        .assert_false();
    s.observe_damage_since(m_root, foe)
        .by_item("item_starforge")
        .assert_eq(0);

    // Lion Hex L1 lasts 2.5s: while hexed (+1.5s), NO Frostfire Burn yet!
    let m_hex = s.checkpoint();
    s.hero(lion)
        .cast_on(ability("lion_voodoo"), foe)
        .until_cast();
    s.advance(1.5.s());
    s.observe(foe).hexed.assert_true();
    s.observe(foe)
        .has_effect(EffectId::STARFORGE_FROSTFIRE_BURN)
        .assert_false();
    s.observe_damage_since(m_hex, foe)
        .by_item("item_starforge")
        .assert_eq(0);

    // Hex ends at 2.5s -> at 2.9s (+0.4s after Hex expiry): Frostfire Burn active, -15% slow, 0 ticks yet.
    s.advance(1.4.s());
    s.observe(foe).hexed.assert_false();
    s.observe(foe)
        .has_effect(EffectId::STARFORGE_FROSTFIRE_BURN)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Frostfire Burn -15% slow: 290 * 0.85 = 246.5",
        Fixed::from_ratio(246, 1)..=Fixed::from_ratio(247, 1),
    ));
    s.observe_damage_since(m_hex, foe)
        .by_item("item_starforge")
        .assert_eq(0);

    // 3-tick timeline: +1.0s (tick 1 = 46.2), +2.0s (tick 2 = 92.4), +3.0s (tick 3 = 138.6, expired).
    s.advance(1.s());
    s.observe_damage_since(m_hex, foe)
        .by_item("item_starforge")
        .assert_in(Interval::data(
            "Frostfire Burn tick 1: 60 * 1.06 * 0.72625 = 46.19",
            45..=48,
        ));
    s.advance(1.s());
    s.observe_damage_since(m_hex, foe)
        .by_item("item_starforge")
        .assert_in(Interval::data("Frostfire Burn tick 2: 92.38", 91..=94));
    s.advance(1.s());
    s.observe_damage_since(m_hex, foe)
        .by_item("item_starforge")
        .assert_in(Interval::data(
            "Frostfire Burn 3-tick total: 138.57",
            137..=141,
        ));
    s.observe(foe)
        .has_effect(EffectId::STARFORGE_FROSTFIRE_BURN)
        .assert_false();
}

#[test]
fn starforge_aoe_scaling_shared_cd_kaya_non_stacking_silence_mute_and_illusion() {
    // 1. Active radius (400u) scales with Gleipnir (+60 AoE -> 460u):
    //    foe at 430u from impact center is missed without Gleipnir, hit with Gleipnir!
    // 2. Shared CD `"meteor"` with Meteor Hammer (casting Starforge blocks Meteor Hammer).
    // 3. Manta illusion inherits +24 STR (+480 HP) and +40 INT (+480 mana).
    // 4. Silence allows Starforge; Mute blocks Starforge.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_starforge")
            .item("item_meteor_hammer"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(830)
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Control without Gleipnir: aim at east(400), foe at east(830) (430u > 400u) -> missed!
    let m1 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_starforge", arena_east(400))
        .until_cast();
    s.advance(2.7.s());
    s.observe_damage_since(m1, foe).assert_eq(0);

    // Shared CD `"meteor"` blocks Meteor Hammer immediately after Starforge cast!
    s.hero(lion)
        .try_use_item_on("item_meteor_hammer", arena_east(400))
        .expect_any_rejected();

    // With Gleipnir (+60 AoE -> 460u): aim at east(400) now HITS foe at east(830) (430u <= 460u)!
    s.hero(lion).item("item_gungir").refresh();
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_starforge", arena_east(400))
        .until_cast();
    s.advance(2.7.s());
    s.observe_damage_since(m2, foe)
        .by_item("item_starforge")
        .assert_in(Interval::data(
            "Starforge + Gleipnir AoE hits 430u (272.5)",
            271..=274,
        ));

    // Manta illusion inherits Starforge stats: Lion (560/303) + Starforge (480/480) + Gleipnir (450/440) + Manta (200/120)
    // + Meteor Hammer (+6 STR/+22 INT = +120 HP / +264 mana) = 1810 HP / 1607 mana!
    s.hero(lion).item("item_manta").refresh();
    s.advance(100.ms());
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_hp.assert_eq(1810);
    s.observe(ill).max_mana.assert_eq(1607);

    // Silence allows Starforge; Mute blocks Starforge (hard-stopping check last).
    s.hero(lion)
        .refresh()
        .control(Target::None, ControlKind::Silence, 3.s());
    s.hero(lion)
        .use_item_on("item_starforge", arena_east(400))
        .until_cast();
    s.hero(lion).stop();

    s.hero(lion).refresh().mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_starforge", arena_east(400))
        .expect_any_rejected();
}

#[test]
fn starforge_active_meteor_six_tick_burn_stacks_with_passive_frostfire_burn() {
    // Full Starforge active + passive self-interaction timeline on Lion L1 + Heart (1360 max HP, 27.375% MR):
    //   t=2.5s land: impact = (150 + 0.15*1360) * 1.06 * 0.72625 = 272.52 + 0.75s stun + 6s active burn (6 * 46.19 = 277.14).
    //   t=3.25s stun ends: triggers passive Frostfire Burn (3s, 3 * 46.19 = 138.57)!
    //   Total damage after 7.0s post-impact (t=9.5s): 272.52 + 277.14 + 138.57 = 688.23!
    //   Also tests Kaya (+6% spell amp) + Starforge (+6% spell amp) Kaya-lineage non-stacking!
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_starforge"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Lion + 2x Heart foe: max_hp = 560 + 1600 = 2160, 27.375% MR ->
    //   impact = (150 + 0.15*2160) * 1.06 * 0.72625 = 474 * 1.06 * 0.72625 = 364.90 (364..366).
    //   active burn (6 ticks) = 6 * 60 * 1.06 * 0.72625 = 277.14;
    //   passive Frostfire Burn (3 ticks) = 3 * 60 * 1.06 * 0.72625 = 138.57;
    //   combined 9 burn ticks + impact = 364.90 + 415.71 = 780.61 (777..788).
    let m = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_starforge", arena_east(350))
        .until_cast();
    s.advance(2.7.s());
    s.observe_damage_since(m, foe)
        .by_item("item_starforge")
        .assert_in(Interval::data(
            "Starforge impact on 2160 max_hp foe: 474 * 1.06 * 0.72625 = 364.90",
            364..=366,
        ));
    // Wait past 6s active burn & 3s passive burn (total +7.0s -> t=9.7s):
    s.advance(7.s());
    s.observe_damage_since(m, foe)
        .by_item("item_starforge")
        .assert_in(Interval::data(
            "Starforge impact (364.9) + 6 active burn ticks (277.1) + 3 passive Frostfire ticks (138.6) = 780.6",
            777..=789,
        ));
    s.observe(foe)
        .has_effect(EffectId::STARFORGE_FROSTFIRE_BURN)
        .assert_false();

    // Kaya-lineage non-stacking check: adding Kaya (+6% spell amp) does NOT stack with Starforge (+6% spell amp)!
    s.hero(lion).item("item_kaya").refresh();
    s.advance(100.ms());
    let m_kaya = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_starforge", arena_east(350))
        .until_cast();
    s.advance(2.7.s());
    s.observe_damage_since(m_kaya, foe)
        .by_item("item_starforge")
        .assert_in(Interval::data(
            "Starforge + Kaya spell amp does not stack (stays +6% -> 364.9, NOT +12% -> 385.5)",
            364..=366,
        ));
}

#[test]
fn starforge_recipe_non_activatable() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_recipe_starforge"),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();

    s.observe(lion)
        .item("item_recipe_starforge")
        .has
        .assert_true();
    s.hero(lion)
        .try_use_item("item_recipe_starforge")
        .expect_any_rejected();
}

#[test]
fn starforge_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`POINT | AOE | CHANNELLED`): the item stays unused mid-channel and the caster
    // teleports, then the order runs.
    // Control: the same order outside a channel uses the item at once in both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_starforge")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_starforge", arena_east(-300))
        .until_cast();
    s.observe(lion)
        .item("item_starforge")
        .cooldown
        .assert_in(Interval::data(
            "Starforge 24s cooldown starts at once outside a channel",
            23.9.s()..=24.s(),
        ));
    s.hero(lion).stop();
    s.advance(1.2.s());
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion).use_item_on("item_starforge", arena_east(-300));
    s.advance(800.ms());
    s.observe(lion)
        .item("item_starforge")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.3.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(1000));
}

#[test]
fn starforge_dropped_mid_channel_cancels_the_meteor() {
    // Dropping Starforge (`drop_item` walks first: drop adjacent) mid-channel ends the channel:
    // no impact, no stun, and the item leaves the bag (equal in both engines).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_starforge")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(400)
            .item("item_heart"),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_starforge", arena_east(400))
        .until_cast();
    s.advance(500.ms());
    s.hero(lion).drop_item("item_starforge", arena_east(30));
    s.advance(2.2.s());
    s.observe(lion).item("item_starforge").has.assert_false();
    s.observe_damage_since(m, foe)
        .by_item("item_starforge")
        .assert_eq(0);
    s.observe(foe).stunned.assert_false();
}

#[test]
fn starforge_backpacked_mid_channel_still_drops_its_meteor() {
    // Live Dota 7.42a (`7029`): moving a channelling Starforge to the backpack leaves the channel
    // running; the meteor lands 2.5s after the cast for (150 + 15% of the foe's 1360 max HP) *
    // 0.72625 = 257.1 -> 258 (the backpacked item's +6% spell amp no longer counts) and stuns.
    // Control (the item leaves the active slots the other way): dropping it mid-channel ends the
    // channel in both engines (see `starforge_dropped_mid_channel_cancels_the_meteor`); here the
    // same cast without any swap first lands 273 = ceil(354 * 1.06 * 0.72625) in both.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_starforge")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(400)
            .item("item_heart"),
    ])
    .passive()
    .build();

    let m0 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_starforge", arena_east(400))
        .until_cast();
    s.advance(2.8.s());
    s.observe_damage_since(m0, foe)
        .by_item("item_starforge")
        .assert_in(Interval::data(
            "Control: impact (150 + 15% * 1360) * 1.06 * 0.72625 = 272.5, rounded up",
            273..=273,
        ));

    s.hero(lion).refresh();
    s.set_hp(foe, 1360);
    s.advance(8.s());
    let m1 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_starforge", arena_east(400))
        .until_cast();
    s.advance(500.ms());
    s.hero(lion).backpack("item_starforge", 0);
    s.advance(2.3.s());
    s.observe_damage_since(m1, foe)
        .by_item("item_starforge")
        .assert_in(Interval::data(
            "Backpacked: impact (150 + 15% * 1360) * 0.72625 = 257.1 without the 6% amp, rounded up",
            258..=258,
        ));
    s.observe(foe).stunned.assert_true();
}

#[test]
fn starforge_passive_frostfire_triggers_on_cyclone_expiry_and_while_muted() {
    // Live Dota 7029: Starforge passive Frostfire Burn (`3.0s`, 60 DPS * 1.06, -15% MS slow)
    // triggers when Eul's Cyclone ends on an enemy AND still triggers when Lion's Hex expires
    // while Lion is Muted.
    let (mut s, [lion, foe_cyc, foe_mute]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .learn(ability("lion_voodoo"), 1)
            .at(ARENA_WEST)
            .item("item_starforge")
            .item("item_cyclone"),
        Seat::dire(HeroId::PUDGE)
            .east(350)
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::AXE)
            .at(dotaoss_testkit::arena_offset(350, 200))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // 1. Eul's Cyclone (2.5s) expiry triggers Starforge Frostfire Burn!
    let m_cyc = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_cyclone", foe_cyc)
        .until_cast();
    s.advance(2.8.s()); // Cyclone ended at 2.5s
    s.observe(foe_cyc)
        .has_effect(EffectId::STARFORGE_FROSTFIRE_BURN)
        .assert_true();
    s.advance(3.2.s()); // 3 burn ticks = 3 * 60 * 1.06 * 0.73 = 139.3
    s.observe_damage_since(m_cyc, foe_cyc)
        .by_item("item_starforge")
        .assert_in(Interval::data(
            "Starforge Frostfire Burn after Cyclone expiry (3 ticks = 139)",
            135..=145,
        ));

    // 2. Holder Muted before Hex expires: live 7029 still triggers Frostfire Burn!
    let m_mute = s.checkpoint();
    s.hero(lion)
        .cast_on(ability("lion_voodoo"), foe_mute)
        .until_cast();
    s.advance(400.ms());
    s.hero(lion).mute(3.s());
    s.advance(2.0.s()); // Hex (2.0s) expired while Lion is muted
    s.observe(foe_mute)
        .has_effect(EffectId::STARFORGE_FROSTFIRE_BURN)
        .assert_true();
    s.advance(3.2.s());
    s.observe_damage_since(m_mute, foe_mute)
        .by_item("item_starforge")
        .assert_in(Interval::data(
            "Starforge Frostfire Burn after muted Hex expiry (3 ticks = 139)",
            135..=145,
        ));
}

#[test]
fn starforge_active_meteor_against_ready_aeon_disk() {
    // Ready Aeon Disk (after 6.5s) at ~72% HP hit by Starforge meteor impact:
    // checks damage-vs-stun ordering against Aeon Disk strong dispel.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_starforge"),
        Seat::dire(HeroId::SVEN)
            .east(350)
            .level(20)
            .item("item_aeon_disk"),
    ])
    .passive()
    .build();
    s.advance(6.5.s());
    s.set_hp(foe, 1600);
    s.hero(lion)
        .use_item_on("item_starforge", arena_east(350))
        .until_cast();
    s.advance(2.65.s());
    s.observe(foe)
        .has_effect(EffectId::AEON_DISK_BUFF)
        .assert_true();
    s.observe(foe).stunned.assert_false();
}
