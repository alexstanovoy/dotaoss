//! Cross-entity status resistance compression and exemption rules across DoTs, delays, pulses, and banishes.

use std::time::Duration;

use dotaoss_proto::AbilityId as Ab;
use dotaoss_proto::DamageKind;
use dotaoss_proto::EffectId;
use dotaoss_proto::Fixed;
use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_scenarios::helpers::armor_near;
use dotaoss_scenarios::helpers::hero_key as hero;
use dotaoss_scenarios::helpers::mark_at;
use dotaoss_testkit::ARENA_WEST;
use dotaoss_testkit::DurationExt;
use dotaoss_testkit::Seat;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::TestServer;
use dotaoss_testkit::arena_east;
use dotaoss_testkit::arena_offset;
use dotaoss_testkit::effect;

/// [Track 1 / Undocumented Hunter #15] Venomous Gale under high SR must not compress DoT/slow.
///
/// - Dota `7.42a`: Venomous Gale 3.0s DoT cadence and 15.0s fading slow are NOT compressed by SR.
/// - Root cause: `crates/dotaoss_server/src/game/systems/modifiers.rs:91-103` + `effect.rs:608-617`.
#[test]
fn dotaoss_bug_venomous_gale_status_resist_compresses_dot_and_slow() {
    let (mut s, [sb, veno]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_spirit_breaker"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("spirit_breaker_bulldoze"), 4)
            .item("item_sange_and_yasha")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_venomancer"))
            .east(300)
            .level(18)
            .learn(ab("venomancer_venomous_gale"), 4)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(sb).cast(ab("spirit_breaker_bulldoze"));
    s.advance(0.2.s());
    s.hero(veno)
        .cast_on(ab("venomancer_venomous_gale"), ARENA_WEST)
        .until_damage_on(sb);
    s.advance(1.7.s());

    // Gale fades from 50% over 450 ticks. 30% slow resistance, +20% Bulldoze,
    // +10% Sange and Yasha. Sample 51 ticks after damage. The damage listener
    // runs before or after the unit think, so the effect age is 51 or 52.
    let speed = |age: i32| Fixed::from_ratio(295 * (130 * 450 - 35 * (450 - age)), 45000);
    s.observe(sb)
        .move_speed
        .assert_in(dotaoss_testkit::Interval::data(
            "Gale decay at tick 51..=52",
            speed(51)..=speed(52),
        ));
}

/// [Track 3 / NEW #1] Puck Dream Coil duration ignores Status Resistance.
///
/// - Dota `7.42a`: Lv1 Dream Coil lasts its full 5.0s duration even against Ursa Enrage + SnY (~58% SR);
///   at 3.0s after cast, `modifier_puck_coiled` is still active on Ursa.
/// - `DotaOSS`: `EffectId::DREAM_COIL` omits `ignore_status_resistance: true`, shortening Lv1 Dream Coil
///   to ~2.1s so the coil expires prematurely before 3.0s.
/// - Root cause: `crates/dotaoss_core/src/heroes/puck/definition.rs:26-29` (missing `ignore_status_resistance: true`).
#[test]
fn dotaoss_bug_puck_dream_coil_ignores_status_resistance() {
    let (mut s, [puck, ursa]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_puck"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("puck_dream_coil"), 1)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_ursa"))
            .east(250)
            .level(18)
            .learn(ab("ursa_enrage"), 3)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(ursa).cast(ab("ursa_enrage"));
    s.advance(0.2.s());
    s.hero(puck).cast_on(ab("puck_dream_coil"), arena_east(250));
    // 3.2s after cast: still coiled in Dota 7.42a (5.0s fixed duration), expired at ~2.1s in DotaOSS.
    s.advance(3.2.s());

    s.observe(ursa)
        .has_effect(EffectId::DREAM_COIL)
        .assert_true();
}

/// [Track 3 / NEW #2] Dark Willow Cursed Crown 4.0s countdown ignores Status Resistance.
///
/// - Dota `7.42a`: Cursed Crown's 4.0s countdown delay is NOT shortened by Status Resistance;
///   against Ursa Enrage + SnY (~58% SR), Ursa is NOT stunned at 2.2s after cast (stun fires at ~4.0s).
/// - `DotaOSS`: `EffectId::CURSED_CROWN` omits `ignore_status_resistance: true`, compressing the 4.0s
///   delay to ~1.7s and stunning Ursa prematurely by 2.2s.
/// - Root cause: `crates/dotaoss_core/src/heroes/dark_willow/definition.rs:21-24` (missing `ignore_status_resistance: true`).
#[test]
fn dotaoss_bug_dark_willow_cursed_crown_delay_ignores_status_resistance() {
    let (mut s, [dw, ursa]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_dark_willow"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("dark_willow_cursed_crown"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_ursa"))
            .east(250)
            .level(18)
            .learn(ab("ursa_enrage"), 3)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(ursa).cast(ab("ursa_enrage"));
    s.advance(0.2.s());
    s.hero(dw).cast_on(ab("dark_willow_cursed_crown"), ursa);
    // 2.2s after cast: countdown is still running (4.0s fixed) in Dota 7.42a -> NOT stunned yet.
    // DotaOSS compressed countdown to ~1.7s, so Cursed Crown already popped and stunned Ursa!
    s.advance(2.2.s());

    s.observe(ursa)
        .has_effect(EffectId::CURSED_CROWN)
        .assert_true();
    s.observe(ursa).stunned.assert_false();
}

/// Silencer Last Word 4.0s countdown must ignore Status Resistance.
///
/// - Dota `7.42a`: Last Word's 4.0s timer ignores Status Resistance, so at 2.3s after cast on
///   Enrage+SnY Ursa, Last Word has not detonated yet (`silenced=false`, full HP).
/// - `DotaOSS`: `EffectId::LAST_WORD` omits `ignore_status_resistance: true`, shortening the delay
///   so Last Word detonates prematurely before 2.3s (`silenced=true`, damaged).
/// - Root cause: `crates/dotaoss_core/src/heroes/silencer/definition.rs:22`.
/// - Bug class: Status Resistance exemption missing on EffectDef.
#[test]
fn dotaoss_bug_silencer_last_word_delay_scales_with_status_resistance() {
    let (mut s, [sil, ursa]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_silencer"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("silencer_last_word"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_ursa"))
            .east(300)
            .level(18)
            .learn(ab("ursa_enrage"), 3)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(ursa).cast(ab("ursa_enrage"));
    s.advance(0.2.s());
    s.hero(sil).cast_on(ab("silencer_last_word"), ursa);
    s.advance(2.3.s());

    let obs = s.observe(ursa);
    obs.silenced.assert_false();
    obs.hp.assert_ge(1800);
}

/// Ancient Apparition Cold Feet 4.0s countdown must ignore Status Resistance.
///
/// - Dota `7.42a`: Cold Feet's 4.0s countdown ignores Status Resistance, so at 2.3s after cast on
///   Enrage+SnY Ursa, Ursa is not frozen yet (`stunned=false`).
/// - `DotaOSS`: `EffectId::COLD_FEET` omits `ignore_status_resistance: true`, shortening the 4.0s
///   countdown so Cold Feet freezes prematurely before 2.3s (`stunned=true`).
/// - Root cause: `crates/dotaoss_core/src/heroes/ancient_apparition/definition.rs:28`.
/// - Bug class: Status Resistance exemption missing on EffectDef.
#[test]
fn dotaoss_bug_ancient_apparition_cold_feet_countdown_scales_with_status_resistance() {
    let (mut s, [aa, ursa]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_ancient_apparition"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("ancient_apparition_cold_feet"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_ursa"))
            .east(300)
            .level(18)
            .learn(ab("ursa_enrage"), 3)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(ursa).cast(ab("ursa_enrage"));
    s.advance(0.2.s());
    s.hero(aa).cast_on(ab("ancient_apparition_cold_feet"), ursa);
    s.advance(2.3.s());

    s.observe(ursa).stunned.assert_false();
}

/// Invoker Cold Snap debuff duration must ignore Status Resistance.
///
/// - Dota `7.42a`: Cold Snap's overall debuff duration (6.0s at Lv7 Quas) ignores Status
///   Resistance, so `modifier_invoker_cold_snap` is still active 3.2s after cast on Bulldoze+SnY
///   Spirit Breaker.
/// - `DotaOSS`: `EffectId::COLD_SNAP` omits `ignore_status_resistance: true`, expiring Cold Snap
///   early before 3.2s.
/// - Root cause: `crates/dotaoss_core/src/heroes/invoker/definition.rs:196`.
/// - Bug class: Status Resistance exemption missing on EffectDef.
#[test]
fn dotaoss_bug_invoker_cold_snap_duration_scales_with_status_resistance() {
    let (mut s, [inv, sb]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_invoker"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("invoker_quas"), 7)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_spirit_breaker"))
            .east(300)
            .level(18)
            .learn(ab("spirit_breaker_bulldoze"), 4)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(inv).cast(ab("invoker_quas"));
    s.hero(inv).cast(ab("invoker_quas"));
    s.hero(inv).cast(ab("invoker_quas"));
    s.hero(inv).cast(ab("invoker_invoke"));
    s.advance(0.2.s());
    s.hero(sb).cast(ab("spirit_breaker_bulldoze"));
    s.advance(0.2.s());
    s.hero(inv).cast_on(ab("invoker_cold_snap"), sb);
    s.advance(3.2.s());

    s.observe(sb).has_effect(EffectId::COLD_SNAP).assert_true();
}

/// Doom duration and DoT rate must ignore Status Resistance.
///
/// - Dota `7.42a`: Lv3 Doom lasts its full 16.0s without compressing its Pure DoT against high
///   Status Resistance (at 9.0s on Bulldoze+SnY Spirit Breaker: `silenced=true`, HP ~1474/2200).
/// - `DotaOSS`: `EffectId::DOOM` omits `ignore_status_resistance: true`, compressing all 16s of Pure
///   damage into <9s and expiring early (`silenced=false`, HP ~1073/2200 — 401 HP too low).
/// - Root cause: `crates/dotaoss_core/src/heroes/doom_bringer/definition.rs:26`.
/// - Bug class: Status Resistance exemption missing on EffectDef.
#[test]
fn dotaoss_bug_doom_duration_and_dot_scale_with_status_resistance() {
    let (mut s, [doom, sb]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_doom_bringer"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("doom_bringer_doom"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_spirit_breaker"))
            .east(350)
            .level(18)
            .learn(ab("spirit_breaker_bulldoze"), 4)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(sb).cast(ab("spirit_breaker_bulldoze"));
    s.advance(0.1.s());
    s.hero(doom).cast_on(ab("doom_bringer_doom"), sb);
    s.advance(9.0.s());

    let obs = s.observe(sb);
    obs.silenced.assert_true();
    obs.hp.assert_ge(1350);
}

/// Winter Wyvern Winter's Curse duration must ignore Status Resistance.
///
/// - Dota `7.42a`: Lv3 Winter's Curse lasts its full 5.5s regardless of primary target's Status
///   Resistance, so an adjacent enemy ally (Axe) is still `taunted=true` at 3.5s.
/// - `DotaOSS`: `EffectId::WINTERS_CURSE_AURA` omits `ignore_status_resistance: true`, expiring
///   early under Spirit Breaker's SR so Axe is `taunted=false` at 3.5s.
/// - Root cause: `crates/dotaoss_core/src/heroes/winter_wyvern/definition.rs:39`.
/// - Bug class: Status Resistance exemption missing on EffectDef.
#[test]
fn dotaoss_bug_winter_wyvern_winters_curse_scales_with_status_resistance() {
    let (mut s, [ww, sb, axe]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_winter_wyvern"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("winter_wyvern_winters_curse"), 3)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_spirit_breaker"))
            .east(350)
            .level(18)
            .learn(ab("spirit_breaker_bulldoze"), 4)
            .item("item_sange_and_yasha")
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_axe"))
            .east(450)
            .level(18)
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(sb).cast(ab("spirit_breaker_bulldoze"));
    s.advance(0.1.s());
    s.hero(ww).cast_on(ab("winter_wyvern_winters_curse"), sb);
    s.advance(3.5.s());

    s.observe(axe).taunted.assert_true();
}

/// Grimstroke Phantom's Embrace latch duration must scale with Status Resistance.
///
/// - Dota `7.42a`: Status Resistance shortens Phantom's Embrace latch duration so the phantom
///   finishes latching and detonates Rend early (at 3.2s on Bulldoze+SnY Spirit Breaker: HP
///   ~1949/2200).
/// - `DotaOSS`: `grimstroke.rs:304` uses unscaled `latch_duration` for `ph.ticks_left`, so Rend has
///   not triggered by 3.2s (HP ~2163/2200).
/// - Root cause: `crates/dotaoss_server/src/game/systems/grimstroke.rs:304`.
/// - Bug class: Status Resistance not applied to custom runtime timer.
#[test]
fn dotaoss_bug_grimstroke_phantoms_embrace_ignores_status_resistance() {
    let (mut s, [grim, sb]) = TestServer::arena([
        Seat::rad(hero("npc_dota_hero_grimstroke"))
            .at(ARENA_WEST)
            .level(18)
            .learn(ab("grimstroke_ink_creature"), 4)
            .disarmed(),
        Seat::dire(hero("npc_dota_hero_spirit_breaker"))
            .east(300)
            .level(18)
            .learn(ab("spirit_breaker_bulldoze"), 4)
            .item("item_sange_and_yasha")
            .disarmed(),
    ])
    .passive()
    .build();

    s.advance(0.2.s());
    s.hero(sb).cast(ab("spirit_breaker_bulldoze"));
    s.advance(0.1.s());
    s.hero(sb).hold();
    s.advance(0.1.s());
    s.hero(grim).cast_on(ab("grimstroke_ink_creature"), sb);
    s.advance(3.2.s());

    s.observe(sb).hp.assert_le(2050);
}

/// Dota keeps Malefice's scheduled pulses under status resistance. DotaOSS ends the parent
/// debuff before the second pulse. `crates/dotaoss_server/src/game/systems/enigma.rs:149`
/// uses the same duration scaling as an ordinary hostile debuff.
#[test]
fn dotaoss_bug_malefice_keeps_pulsing_under_status_resistance() {
    let (mut s, [enigma, ursa]) = TestServer::arena([
        Seat::rad(HeroId::ENIGMA)
            .level(7)
            .learn(Ab::MALEFICE, 4)
            .passive(),
        Seat::dire(HeroId::URSA)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .item("item_sange_and_yasha")
            .east(230)
            .passive(),
    ])
    .build();
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(enigma)
        .cast_on(Ab::MALEFICE, ursa)
        .until_hit_on(ursa);
    let first_pulse = s.checkpoint();
    s.advance(2.3.s());
    s.observe_damage_since(first_pulse, ursa)
        .by_ability(Ab::MALEFICE)
        .assert_gt(0);
}

/// Dota keeps Shadow Strike's late damage pulses after an impact during Enrage.
/// `crates/dotaoss_server/src/game/systems/queen_of_pain.rs:183` applies the ordinary
/// status-resistance duration scale to the modifier that drives the pulses.
#[test]
fn dotaoss_bug_shadow_strike_keeps_late_pulses_under_status_resistance() {
    let (mut s, [queen, ursa]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .level(7)
            .learn(Ab::SHADOW_STRIKE, 4)
            .passive(),
        Seat::dire(HeroId::URSA)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .item("item_sange_and_yasha")
            .east(145)
            .passive(),
    ])
    .build();
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(queen)
        .cast_on(Ab::SHADOW_STRIKE, ursa)
        .until_hit_on(ursa);
    s.advance(7.s());
    let before_third_pulse = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(before_third_pulse, ursa)
        .by_ability(Ab::SHADOW_STRIKE)
        .assert_gt(0);
}

/// Thunder Strike's four strikes are spaced two seconds apart. Status resistance affects
/// the brief strike slow, without ending the six-second strike sequence early.
#[test]
fn dotaoss_bug_thunder_strike_keeps_its_strike_sequence_under_status_resistance() {
    let (mut s, [disruptor, ursa]) = TestServer::arena([
        Seat::rad(HeroId::DISRUPTOR)
            .level(7)
            .learn(Ab::THUNDER_STRIKE, 4)
            .passive(),
        Seat::dire(HeroId::URSA)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .item("item_sange_and_yasha")
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(disruptor)
        .cast_on(Ab::THUNDER_STRIKE, ursa)
        .until_damage_on(ursa);
    s.advance(3.s());
    s.observe(ursa)
        .has_effect(EffectId::THUNDER_STRIKE)
        .assert_true();
}

/// Poison Touch's eight-second poison persists under status resistance rather than
/// shortening the poison and compressing its damage beats.
#[test]
fn dotaoss_bug_poison_touch_keeps_its_duration_under_status_resistance() {
    let (mut s, [dazzle, ursa]) = TestServer::arena([
        Seat::rad(HeroId::DAZZLE)
            .level(7)
            .learn(Ab::POISON_TOUCH, 4)
            .passive(),
        Seat::dire(HeroId::URSA)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .item("item_sange_and_yasha")
            .east(300)
            .passive(),
    ])
    .build();
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(dazzle)
        .cast_on(Ab::POISON_TOUCH, ursa)
        .until_effect(ursa, EffectId::POISON_TOUCH);
    s.advance(4.s());
    s.observe(ursa)
        .has_effect(EffectId::POISON_TOUCH)
        .assert_true();
}

/// `hero` of level 25 with `ability`, and the 16% of status resistance of a Sange and Yasha on a
/// Lion in his reach.
fn against_resistance(hero: HeroId, ability: &str, rank: u8) -> (TestServer, [SeatHandle; 2]) {
    let caster = Seat::rad(hero)
        .level(25)
        .learn(ab(ability), rank)
        .scepter()
        .shard();
    let lion = mark_at((140, 0)).item("item_sange_and_yasha");
    let (mut s, seats) = TestServer::arena([caster, lion]).passive().build();
    s.hero(seats[0]).face_toward(arena_east(800));
    s.advance(500.ms());
    (s, seats)
}

/// Asks whether `modifier` still holds on `foe` so long after it came on.
fn assert_held(s: &mut TestServer, foe: SeatHandle, modifier: &str, after: Duration, held: bool) {
    s.observe(foe).has_effect(effect(modifier)).assert_true();
    s.advance(after);
    s.observe(foe).has_effect(effect(modifier)).assert_eq(held);
}

/// One strike of `hero` lays `modifier`, which holds or not so long after.
fn assert_strike_holds(
    hero: HeroId,
    ability: &str,
    modifier: &str,
    (after, held): (Duration, bool),
) {
    let (mut s, [attacker, foe]) = against_resistance(hero, ability, 1);
    s.hero(attacker)
        .attack(foe)
        .until_effect(foe, effect(modifier));
    s.hero(attacker).stop();
    assert_held(&mut s, foe, modifier, after, held);
}

/// Poison Sting lasts 4.5 seconds and half a second for each level of Venomancer, 17 at level 25.
#[test]
#[ignore = "pv3 RED: status resistance leaves Poison Sting its time (live 17 s; dotaoss 14.3 at 16%)"]
fn poison_sting_keeps_its_time_under_status_resistance() {
    let (ability, modifier) = (
        "venomancer_venomous_gale",
        "modifier_venomancer_poison_sting",
    );
    assert_strike_holds(HeroId::VENOMANCER, ability, modifier, (15500.ms(), true));
}

/// `ability` cast at a foe lays `modifier`, which holds or not so long after.
fn assert_spell_holds(
    hero: HeroId,
    ability: &str,
    modifier: &str,
    (after, held): (Duration, bool),
) {
    let (mut s, [caster, foe]) = against_resistance(hero, ability, 3);
    s.hero(caster)
        .cast_on(ab(ability), foe)
        .until_effect(foe, effect(modifier));
    assert_held(&mut s, foe, modifier, after, held);
}

/// Hypothermia keeps its seven seconds.
#[test]
#[ignore = "pv3 RED: status resistance leaves Hypothermia its time (live 7 s; dotaoss 5.9 at 16%)"]
fn hypothermia_keeps_its_seven_seconds_under_status_resistance() {
    let (ability, modifier) = (
        "drow_ranger_frost_arrows",
        "modifier_drow_ranger_frost_arrows_hypothermia",
    );
    assert_spell_holds(HeroId::DROW_RANGER, ability, modifier, (6400.ms(), true));
}

/// The weave Dazzle's spells lay takes its 3.5 armor for 9.4 seconds at level 25, out of the 66.3
/// agility of this Lion.
#[test]
#[ignore = "pv3 RED: status resistance leaves Innate Weave its time (live 9.4 s; dotaoss 7.9 at 16%)"]
fn innate_weave_keeps_its_time_under_status_resistance() {
    let weave = effect("modifier_dazzle_innate_weave_armor_counter");
    let (mut s, [dazzle, foe]) = against_resistance(HeroId::DAZZLE, "dazzle_poison_touch", 3);
    s.hero(dazzle)
        .cast_on(ab("dazzle_poison_touch"), foe)
        .until_effect(foe, weave);
    s.observe(foe).armor.assert_in(armor_near(663, -35));
    s.advance(8600.ms());
    s.observe(foe).armor.assert_in(armor_near(663, -35));
}

/// Poison Attack slows and burns for its four seconds.
#[test]
#[ignore = "pv3 RED: status resistance leaves Poison Attack its time (live 4 s; dotaoss 3.4 at 16%)"]
fn poison_attack_keeps_its_four_seconds_under_status_resistance() {
    let (ability, modifier) = ("viper_poison_attack", "modifier_viper_poison_attack_slow");
    assert_spell_holds(HeroId::VIPER, ability, modifier, (3650.ms(), true));
}

/// The ice of Dual Breath slows for its five seconds, as its fire burns.
#[test]
#[ignore = "pv3 RED: status resistance leaves the slow of Dual Breath its time (live 5 s; dotaoss 4.2 at 16%)"]
fn dual_breath_slows_for_its_five_seconds_under_status_resistance() {
    let (ability, modifier) = ("jakiro_dual_breath", "modifier_jakiro_dual_breath_slow");
    assert_spell_holds(HeroId::JAKIRO, ability, modifier, (4600.ms(), true));
}

/// Both ends of a Static Link keep what it drained for 18 seconds after it breaks.
#[test]
#[ignore = "pv3 RED: status resistance leaves the damage Static Link took away as long (live 18 s; dotaoss 15.1 at 16%)"]
fn static_link_keeps_the_damage_of_its_victim_as_long_under_status_resistance() {
    let (taken, gained) = (
        effect("modifier_razor_static_link_debuff"),
        effect("modifier_razor_static_link_buff"),
    );
    let (mut s, [razor, foe]) = against_resistance(HeroId::RAZOR, "razor_static_link", 4);
    s.hero(razor)
        .cast_on(ab("razor_static_link"), foe)
        .until_effect(foe, taken);
    s.advance(2.s());
    s.hero(foe).at(arena_offset(-300, 1000));
    s.advance(16500.ms());
    s.observe(razor).has_effect(gained).assert_true();
    s.observe(foe).has_effect(taken).assert_true();
}

/// The burn of Icarus Dive keeps its four seconds.
#[test]
#[ignore = "pv3 RED: status resistance leaves the burn of Icarus Dive its time (live 4 s; dotaoss 3.4 at 16%)"]
fn icarus_dive_burns_its_four_seconds_under_status_resistance() {
    let modifier = "modifier_phoenix_icarus_dive_burn";
    let (mut s, [phoenix, foe]) = against_resistance(HeroId::PHOENIX, "phoenix_icarus_dive", 3);
    s.hero(phoenix)
        .cast_on(ab("phoenix_icarus_dive"), arena_east(800))
        .until_effect(foe, effect(modifier));
    s.advance(300.ms());
    s.hero(foe).at(arena_offset(-300, 500));
    assert_held(&mut s, foe, modifier, 3300.ms(), true);
}

/// Mana Drain lets go after 4.2 of its five seconds.
#[test]
#[ignore = "pv3 RED: status resistance shortens Mana Drain (live 4.2 s of 5 at 16%; dotaoss 5)"]
fn mana_drain_is_shortened_by_status_resistance() {
    let (ability, modifier) = ("lion_mana_drain", "modifier_lion_mana_drain");
    assert_spell_holds(HeroId::LION, ability, modifier, (4600.ms(), false));
}

/// The curse of Mortal Strike falls due after 2.52 of its three seconds.
#[test]
#[ignore = "pv3 RED: status resistance brings the curse of Mortal Strike due sooner (live 2.52 s of 3 at 16%; dotaoss 3)"]
fn mortal_strike_curse_falls_due_sooner_under_status_resistance() {
    let strike = "skeleton_king_mortal_strike";
    let curse = effect("modifier_skeleton_king_curse");
    let (mut s, [king, foe]) = against_resistance(HeroId::WRAITH_KING, strike, 1);
    s.hero(king).attack(foe).until_effect(foe, curse);
    s.hero(king).stop();
    let laid = s.checkpoint();
    s.advance(2750.ms());
    s.observe(foe).has_effect(curse).assert_false();
    s.observe_damage_since(laid, foe)
        .by_ability(ab(strike))
        .kind(DamageKind::Pure)
        .assert_gt(0);
}

/// The mark of LVL? Pain runs out, and its damage falls due, after 2.1 of its 2.5 seconds.
#[test]
#[ignore = "pv3 RED: status resistance shortens LVL? Pain (live 2.1 s of 2.5 at 16%; dotaoss 2.5)"]
fn lvl_pain_is_shortened_by_status_resistance() {
    let (ability, modifier) = (
        "doom_bringer_devour",
        "modifier_doom_bringer_lvl_pain_debuff",
    );
    assert_strike_holds(HeroId::DOOM_BRINGER, ability, modifier, (2300.ms(), false));
}

/// `hero`, and 300 units ahead of him a Spirit Breaker of 58% status resistance, Bulldoze and
/// Sange and Yasha.
fn against_bulldozer(hero: Seat) -> (TestServer, [SeatHandle; 2]) {
    let foe = Seat::dire(HeroId::SPIRIT_BREAKER)
        .east(300)
        .level(20)
        .learn(ab("spirit_breaker_bulldoze"), 4)
        .item("item_sange_and_yasha");
    let (mut s, [hero, foe]) = TestServer::arena([hero, foe]).passive().build();
    s.hero(hero).face_toward(arena_east(800));
    s.advance(200.ms());
    s.hero(foe).cast(ab("spirit_breaker_bulldoze")).until_cast();
    s.advance(500.ms());
    (s, [hero, foe])
}

/// An aura lingers half a second on whoever leaves it, whatever his status resistance.
#[test]
#[ignore = "pv3 RED: status resistance leaves the linger of Atrophy Aura alone (live 0.5 s; dotaoss 0.2 at 58%)"]
fn atrophy_aura_lingers_half_a_second_under_status_resistance() {
    let atrophy = effect("modifier_abyssal_underlord_atrophy_aura_effect");
    let lord = Seat::rad(HeroId::ABYSSAL_UNDERLORD)
        .level(18)
        .learn(ab("abyssal_underlord_atrophy_aura"), 4);
    let (mut s, [_, foe]) = against_bulldozer(lord);
    s.observe(foe).has_effect(atrophy).assert_true();
    s.hero(foe).at(arena_offset(-300, 1000));
    s.advance(333.ms());
    s.observe(foe).has_effect(atrophy).assert_true();
    s.advance(300.ms());
    s.observe(foe).has_effect(atrophy).assert_false();
}

/// Whoever leaves the flames of Timbersaw burns two seconds on.
#[test]
#[ignore = "pv3 RED: status resistance leaves the burn of Flamethrower its time (live 2 s; dotaoss 0.8 at 58%)"]
fn flamethrower_burns_on_for_two_seconds_under_status_resistance() {
    let burn = effect("modifier_shredder_flamethrower_damage");
    let saw = Seat::rad(HeroId::SHREDDER).level(20).shard();
    let (mut s, [saw, foe]) = against_bulldozer(saw);
    s.hero(saw).cast(Ab::FLAMETHROWER).until_cast();
    s.advance(700.ms());
    s.observe(foe).has_effect(burn).assert_true();
    s.hero(foe).at(arena_offset(-300, 1000));
    s.advance(1500.ms());
    s.observe(foe).has_effect(burn).assert_true();
}
