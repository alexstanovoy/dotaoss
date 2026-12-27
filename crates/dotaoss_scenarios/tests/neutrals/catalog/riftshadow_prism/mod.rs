//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Riftshadow Prism
//! (`item_riftshadow_prism`, Tier 4).

mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{ControlKind, EffectId, Fixed, HeroId, Target};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn riftshadow_prism_hp_cost_60pct_out_200pct_in_100pct_effectiveness_and_20s_duration() {
    // Riftshadow Prism (`item_riftshadow_prism`, Tier 4):
    //   Active (`CD 27.0s`, `0 mana`, `health_cost = 4%` current HP, `duration = 20s`):
    //     Spawns 1 illusion dealing `60%` outgoing damage, taking `200%` incoming damage,
    //     with `illusion_effectiveness = 100%` (FULL Skadi -40% slow = 174 MS, unlike Manta's 35% -> 249.4 MS!).
    //   Pair with `item_enhancement_fleetfooted` (+115 MS, zero HP/dmg/armor confounds!).
    // Spawn foe at east(1100) (> 800u acquisition range) so illusion never auto-acquires before order!
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_skadi")
            .neutral(
                4,
                "item_riftshadow_prism",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1100)
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Lion L1 + Skadi (+32 all stats): max_hp = 1200, base dmg = 48..54 + 32 = 80..86!
    // Silenced hero CAN cast Riftshadow Prism; spends 4% current HP (1200 * 0.04 = 48 -> 1152 HP), 0 mana, 27s CD!
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 2.s());
    s.hero(lion).use_neutral().until_cast();
    s.advance(100.ms());
    s.observe(lion).hp.assert_in(Interval::data(
        "Riftshadow Prism 4% current HP cost: 1200 - 48 = 1152",
        1150..=1156,
    ));
    s.observe(lion)
        .item("item_riftshadow_prism")
        .cooldown
        .assert_in(Interval::data(
            "Riftshadow Prism 27s CD",
            26.5.s()..=27.0.s(),
        ));

    let ill = s.illusion(lion, 0);
    s.observe(ill).max_hp.assert_eq(1200);

    // 1. Outgoing 60% damage + 100% illusion_effectiveness on Skadi (-40% ranged slow -> 174 MS!):
    //    Lion + Skadi dmg 80..86 * 0.60 = 48..51.6 -> on Lion 3.0 armor (0.8475) = 40.7..43.7 (40..45)!
    let m_out = s.checkpoint();
    s.unit(ill).attack(foe).until_hit_on(foe);
    s.unit(ill).stop();
    s.observe_damage_since(m_out, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Riftshadow illusion 60% outgoing dmg: (80..86)*0.60*0.8475 = 40.7..43.7",
            40..=45,
        ));
    s.observe(foe)
        .has_effect(EffectId::SKADI_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_eq(fx(174));

    // 2. Incoming 200% damage via NO_TARGET Shiva's Guard Arctic Blast (225 magic dmg, 900u radius;
    //    grant Shiva's Guard AFTER outgoing damage check so foe stays at 3.0 armor for step 1!):
    //    Lion + Skadi = 51 INT -> MR 31.375% (mult 0.68625).
    //    225 * 0.68625 * 2.0 (200% incoming) = 308.81 (308..311, vs real hero 154)!
    s.hero(foe).item("item_shivas_guard");
    s.advance(100.ms());
    let m_in = s.checkpoint();
    s.hero(foe).use_item("item_shivas_guard").until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m_in, ill)
        .by_item("item_shivas_guard")
        .assert_in(Interval::data(
            "Riftshadow illusion 200% incoming dmg on Shiva's Guard (225 magic): 225 * 0.68625 * 2.0 = 308.81",
            308..=311,
        ));

    // 3. Duration 20.0s: alive at ~17s, expired by ~21s!
    s.advance(11.5.s());
    s.observe(ill).alive.assert_true();
    s.advance(6.s());
    s.observe(ill).alive.assert_false();
}

#[test]
fn riftshadow_prism_blocked_by_mute() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            4,
            "item_riftshadow_prism",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::LION).level(1).east(400),
    ])
    .passive()
    .build();

    s.hero(lion).mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item("item_riftshadow_prism")
        .expect_any_rejected();
}

#[test]
fn riftshadow_prism_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`IMMEDIATE | NO_TARGET` without `IGNORE_CHANNEL`): the item stays unused
    // mid-channel and the caster teleports, then the order runs.
    // Control: the same order outside a channel uses the item at once in both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .neutral(
                4,
                "item_riftshadow_prism",
                Some(item("item_enhancement_fleetfooted")),
            )
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(900),
    ])
    .passive()
    .build();

    s.hero(lion).use_neutral().until_cast();
    s.observe(lion)
        .item("item_riftshadow_prism")
        .cooldown
        .assert_in(Interval::data(
            "Riftshadow Prism 27s cooldown starts at once outside a channel",
            26.9.s()..=27.s(),
        ));
    s.hero(lion).stop();
    s.advance(100.ms());
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion).use_neutral();
    s.advance(800.ms());
    s.observe(lion)
        .item("item_riftshadow_prism")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.3.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(1000));
}

/// Live Dota 7029: casting Riftshadow Prism at 50% HP and 20% mana spawns its illusion at full
/// 100% HP while copying the caster's current mana (~20% mana, not 100% mana).
#[test]
#[ignore = "pv3 RED: Riftshadow Prism sets copy_hp_mana=false so illusion spawns at full max mana instead of caster's current mana (live Dota 7029 illusion mana at 1620/1620 HP: 211; dotaoss: 1059)"]
fn riftshadow_prism_illusion_copies_casters_current_mana_at_full_hp() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(10)
            .at(ARENA_WEST)
            .item("item_skadi")
            .neutral(
                4,
                "item_riftshadow_prism",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();

    // L10 Lion + Skadi: 1620 max HP, 1059 max mana. Set to 810 HP (50%) and 211 mana (~20%).
    s.observe(lion).max_hp.assert_eq(1620);
    s.observe(lion).max_mana.assert_eq(1059);
    s.hero(lion).set_vitals(Some(810), Some(211));
    s.advance(100.ms());

    s.hero(lion).use_neutral().until_cast();
    s.advance(100.ms());
    let ill = s.illusion(lion, 0);
    // Control: illusion spawns at full 1620 HP in both engines.
    s.observe(ill).hp.assert_eq(1620);
    // Illusion copies caster's ~211 current mana on live Dota 7029 (dotaoss spawns it at full 1059).
    s.observe(ill).mana.assert_in(Interval::data(
        "Riftshadow Prism illusion copies ~211 current mana (not full 1059)",
        205..=230,
    ));
}

/// Live Dota 7029: casting Riftshadow Prism a second time (after refreshing cooldown) leaves the
/// first illusion alive alongside the second illusion.
#[test]
fn riftshadow_prism_recast_keeps_previous_illusion_alive() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(10).at(ARENA_WEST).neutral(
            4,
            "item_riftshadow_prism",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();

    s.hero(lion).use_neutral().until_cast();
    s.advance(100.ms());
    let ill1 = s.illusion(lion, 0);
    s.observe(ill1).alive.assert_true();

    s.hero(lion).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion).use_neutral().until_cast();
    s.advance(200.ms());
    s.observe(ill1).alive.assert_true();
}

/// Live Dota 7029: Riftshadow Prism's 4% current-health cost is non-lethal at 1 HP, casting it
/// breaks Shadow Blade invisibility, and the spawned illusion enters alive at full max HP.
#[test]
fn riftshadow_prism_nonlethal_at_1hp_and_breaks_shadow_blade() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(10)
            .at(ARENA_WEST)
            .item("item_invis_sword")
            .neutral(
                4,
                "item_riftshadow_prism",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();

    // Activate Shadow Blade, set caster to 1 HP, then cast Riftshadow Prism:
    // breaks Shadow Blade invisibility and stays alive at 1 HP!
    s.hero(lion).use_item("item_invis_sword").until_cast();
    s.advance(500.ms());
    s.observe(lion).invisible.assert_true();
    s.hero(lion).set_vitals(Some(1), None);
    s.hero(lion).use_neutral().until_cast();
    s.advance(100.ms());
    s.observe(lion).alive.assert_true();
    s.observe(lion).invisible.assert_false();

    let ill = s.illusion(lion, 0);
    s.observe(ill).alive.assert_true();
}
