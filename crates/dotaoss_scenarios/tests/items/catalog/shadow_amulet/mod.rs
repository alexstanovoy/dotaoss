//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Shadow Amulet (`item_shadow_amulet`).

mod dotaoss_only;
mod legacy_non_vscript;

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{ControlKind, EffectId, Fixed, HeroId, Target, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn shadow_amulet_fade_slow_duration_movement_and_break_on_attack() {
    // Shadow Amulet (`item_shadow_amulet`, cost 900):
    //   CD 18.0s, cast_range 600, mana 0, friendly HERO only, IGNORE_CHANNEL | IMMEDIATE.
    //   fade_time = 1.25s, fade_duration = 3.5s, movement_speed_reduction = -35%.
    // Lion L1 base MS = 290; -35% MS = 290 * 0.65 = 188.5.
    // Timeline checks:
    //   - At 0.5s (during 1.25s fade): has `modifier_item_shadow_amulet_fade`, NOT invisible yet.
    //   - At 1.5s (after 1.25s fade): invisible == true, MS slowed by -35% (188.5).
    //   - Moving while invisible does NOT break Shadow Amulet (7.42a movable invis!).
    //   - After 3.5s total duration (at 3.8s): expires cleanly (invisible == false, MS == 290).
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_shadow_amulet"),
        Seat::dire(HeroId::LION).level(1).east(900),
    ])
    .passive()
    .build();

    s.observe(lion).move_speed.assert_eq(fx(290));
    s.hero(lion)
        .use_item_on("item_shadow_amulet", lion)
        .until_cast();

    // Check 18s cooldown on self-cast (no self-CD halving in 7.42a).
    s.observe(lion)
        .item("item_shadow_amulet")
        .cooldown
        .assert_in(Interval::data(
            "Shadow Amulet self-cast cooldown = 18.0s",
            17.5.s()..=18.0.s(),
        ));

    // Mid-fade (0.5s < 1.25s): modifier active, NOT invisible yet.
    s.advance(500.ms());
    s.observe(lion)
        .has_effect(EffectId::SHADOW_AMULET_FADE)
        .assert_true();
    s.observe(lion).invisible.assert_false();
    s.observe(lion).move_speed.assert_in(Interval::data(
        "Shadow Amulet -35% slow on Lion (290 * 0.65 = 188.5)",
        Fixed::from_ratio(187, 1)..=Fixed::from_ratio(190, 1),
    ));

    // Post-fade (1.5s > 1.25s): invisible == true!
    s.advance(1.s());
    s.observe(lion).invisible.assert_true();

    // Moving while invisible does NOT break Shadow Amulet.
    s.hero(lion).move_to(arena_east(250));
    s.advance(500.ms());
    s.hero(lion).stop();
    s.observe(lion).invisible.assert_true();
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(40));

    // Past 3.5s total duration (advance another 1.8s -> 3.8s total): expired!
    s.advance(1.8.s());
    s.observe(lion).invisible.assert_false();
    s.observe(lion)
        .has_effect(EffectId::SHADOW_AMULET_FADE)
        .assert_false();
    s.observe(lion).move_speed.assert_eq(fx(290));
}

#[test]
fn shadow_amulet_ally_cast_dispel_tp_ignore_channel_and_attack_break() {
    // 1. Cast on allied hero within 600u -> ally fades and turns invisible; basic dispel removes it.
    // 2. Attacking breaks Shadow Amulet invisibility immediately.
    // 3. Casting Shadow Amulet on self mid-TP Scroll does NOT cancel TP (`IGNORE_CHANNEL`).
    let (mut s, [lion, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .no_auto_attack()
            .item("item_shadow_amulet")
            .item("item_tpscroll"),
        Seat::rad(HeroId::LION).level(1).east(300).passive(),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(550)
            .passive()
            .item("item_heart"),
    ])
    .build();

    // 1. Ally cast + basic dispel.
    s.hero(lion)
        .use_item_on("item_shadow_amulet", ally)
        .until_cast();
    s.advance(1.5.s());
    s.observe(ally).invisible.assert_true();
    s.dispel(ally, false, true);
    s.advance(100.ms());
    s.observe(ally).invisible.assert_false();
    s.observe(ally)
        .has_effect(EffectId::SHADOW_AMULET_FADE)
        .assert_false();

    // 2. Attacking breaks Shadow Amulet invisibility.
    s.hero(lion).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_shadow_amulet", lion)
        .until_cast();
    s.advance(1.5.s());
    s.observe(lion).invisible.assert_true();
    s.hero(lion).attack(foe).until_hit_on(foe);
    s.hero(lion).hold();
    s.observe(lion).invisible.assert_false();

    // 3. Self-cast Shadow Amulet mid-TP Scroll (`IGNORE_CHANNEL`): TP still completes!
    s.hero(lion).refresh();
    s.advance(100.ms());
    let fpos = s.fountain_stand_pos(Team::Radiant);
    s.hero(lion).use_item_on("item_tpscroll", fpos);
    s.advance(300.ms());
    s.hero(lion).use_item_on("item_shadow_amulet", lion);
    s.advance(3.2.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(2000));
}

#[test]
fn shadow_amulet_targeting_and_silence_vs_mute() {
    // Silenced & Rooted CAN cast Shadow Amulet; cannot target enemy hero; Muted refuses active.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_shadow_amulet"),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();

    // Silenced + Rooted -> CAN self-cast.
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 2.s())
        .root_self(2.s());
    s.hero(lion)
        .use_item_on("item_shadow_amulet", lion)
        .until_cast();
    s.observe(lion)
        .has_effect(EffectId::SHADOW_AMULET_FADE)
        .assert_true();

    // Refresh & dispel; Muted -> refused (hard-stopping rejection placed last).
    s.hero(lion).refresh();
    s.dispel(lion, false, true);
    s.hero(lion).mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_shadow_amulet", lion)
        .expect_any_rejected();
    let _ = foe;
}

#[test]
fn shadow_amulet_rejects_enemy_target() {
    // Live Dota 7.42a (`7029`): Shadow Amulet (`DOTA_UNIT_TARGET_TEAM_FRIENDLY`) accepts casting
    // on an allied hero (control) and rejects targeting an enemy hero (`order_rejected=true`).
    let (mut s, [lion, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_shadow_amulet"),
        Seat::rad(HeroId::LION).level(1).east(200),
        Seat::dire(HeroId::LION).level(1).east(350),
    ])
    .passive()
    .build();

    // Control: casting on an allied hero succeeds in both engines.
    s.hero(lion)
        .use_item_on("item_shadow_amulet", ally)
        .until_cast();
    s.observe(ally)
        .has_effect(EffectId::SHADOW_AMULET_FADE)
        .assert_true();

    // Refresh CD; targeting an enemy hero must be rejected.
    s.hero(lion).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_shadow_amulet", foe)
        .expect_any_rejected();
}

#[test]
fn shadow_amulet_upgrade_into_shadow_blade_on_cd_starts_ready() {
    // Live Dota 7.42a (`7029`): Shadow Blade (`item_invis_sword`: Claymore + Blitz Knuckles +
    // `item_shadow_amulet*`) shares no `AbilitySharedCooldown` group with Shadow Amulet, so an
    // amulet on its 18s cooldown upgrades into a ready Shadow Blade; live passes a cooldown on
    // only within a shared group (Meteor Hammer -> Starforge, no star, keeps 23.41s).
    // Control (same trigger, shared group "blink"): Blink Dagger on cooldown upgrades into a Swift
    // Blink that keeps it in both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blink")
            .item("item_shadow_amulet"),
        Seat::dire(HeroId::LION).level(1).east(900),
    ])
    .passive()
    .build();

    // Settle first: a fresh live server can hold Blink-class items on cooldown for ~1.5s.
    s.advance(3.5.s());
    s.hero(lion)
        .use_item_on("item_blink", arena_east(200))
        .until_cast();
    s.hero(lion)
        .item("item_eagle")
        .item("item_recipe_swift_blink");
    s.advance(200.ms());
    s.observe(lion)
        .item("item_swift_blink")
        .cooldown
        .assert_in(Interval::data(
            "Control: Swift Blink keeps Blink's 15s cooldown, 0.2..0.3s after the cast",
            14.7.s()..=14.8.s(),
        ));

    s.hero(lion)
        .use_item_on("item_shadow_amulet", lion)
        .until_cast();
    s.hero(lion)
        .item("item_claymore")
        .item("item_blitz_knuckles");
    s.advance(200.ms());
    s.observe(lion).item("item_invis_sword").has.assert_true();
    s.observe(lion)
        .item("item_invis_sword")
        .cooldown
        .assert_eq(Duration::ZERO);
}

#[test]
fn shadow_amulet_rejects_allied_lane_creep_target() {
    // Live Dota 7029 `item_shadow_amulet`: `AbilityUnitTargetType = DOTA_UNIT_TARGET_HERO`.
    // Control (same trigger): casting Shadow Amulet on an allied hero applies `SHADOW_AMULET_FADE`.
    // Subject: targeting an allied lane melee creep is rejected and never applies fade.
    let (mut s, [lion, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_shadow_amulet"),
        Seat::rad(HeroId::LION).level(1).east(200),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(lion, Team::Radiant, arena_east(340));
    s.unit(creep).hold();
    s.advance(100.ms());

    // Control: allied hero succeeds in both engines.
    s.hero(lion)
        .use_item_on("item_shadow_amulet", ally)
        .until_cast();
    s.observe(ally)
        .has_effect(EffectId::SHADOW_AMULET_FADE)
        .assert_true();

    // Subject: allied lane creep must NOT receive Shadow Amulet fade (hard-stopping check last).
    s.hero(lion).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_shadow_amulet", creep)
        .allow_rejected();
    s.advance(200.ms());
    s.observe_unit(creep)
        .has_effect(EffectId::SHADOW_AMULET_FADE)
        .assert_false();
    s.observe(lion)
        .item("item_shadow_amulet")
        .cooldown
        .assert_eq(Duration::ZERO);
}

#[test]
fn shadow_amulet_casting_a_spell_while_invisible_breaks_invisibility() {
    // Live Dota 7029: casting an active spell (Lion Earth Spike) AFTER Shadow Amulet's 1.25s fade
    // completes breaks invisibility and removes `modifier_item_shadow_amulet_fade`.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .learn(dotaoss_proto::AbilityId::EARTH_SPIKE, 1)
            .at(ARENA_WEST)
            .item("item_shadow_amulet"),
        Seat::dire(HeroId::LION).level(1).east(900),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_shadow_amulet", lion)
        .until_cast();
    s.advance(1.5.s());
    s.observe(lion).invisible.assert_true();
    s.hero(lion)
        .cast_on(dotaoss_proto::AbilityId::EARTH_SPIKE, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    s.observe(lion).invisible.assert_false();
    s.observe(lion)
        .has_effect(EffectId::SHADOW_AMULET_FADE)
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: Casting a spell during Shadow Amulet's 1.25s fade cancels modifier_item_shadow_amulet_fade instead of letting invisibility complete (live: fade=true, invisible=true; dotaoss: false, false)"]
fn shadow_amulet_casting_a_spell_during_fade_does_not_cancel_fade() {
    // Live Dota 7029: casting an active spell (Lion Earth Spike) DURING Shadow Amulet's 1.25s fade
    // window does NOT cancel `modifier_item_shadow_amulet_fade` — the hero still finishes fading
    // into invisibility after 1.25s!
    // Control: casting the same spell AFTER becoming invisible breaks invisibility.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .learn(dotaoss_proto::AbilityId::EARTH_SPIKE, 1)
            .at(ARENA_WEST)
            .item("item_shadow_amulet"),
        Seat::dire(HeroId::LION).level(1).east(900),
    ])
    .passive()
    .build();

    // Control: casting Earth Spike while invisible breaks invisibility.
    s.hero(lion)
        .use_item_on("item_shadow_amulet", lion)
        .until_cast();
    s.advance(1.5.s());
    s.observe(lion).invisible.assert_true();
    s.hero(lion)
        .cast_on(dotaoss_proto::AbilityId::EARTH_SPIKE, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    s.observe(lion).invisible.assert_false();
    s.observe(lion)
        .has_effect(EffectId::SHADOW_AMULET_FADE)
        .assert_false();

    // Subject: casting Earth Spike during the 1.25s fade (at +0.3s) preserves the fade buff
    // and Lion finishes fading into invisibility by +1.5s!
    s.hero(lion).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_shadow_amulet", lion)
        .until_cast();
    s.advance(300.ms());
    s.observe(lion)
        .has_effect(EffectId::SHADOW_AMULET_FADE)
        .assert_true();
    s.observe(lion).invisible.assert_false();
    s.hero(lion)
        .cast_on(dotaoss_proto::AbilityId::EARTH_SPIKE, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    s.observe(lion)
        .has_effect(EffectId::SHADOW_AMULET_FADE)
        .assert_true();
    s.advance(1.2.s());
    s.observe(lion).invisible.assert_true();
}
