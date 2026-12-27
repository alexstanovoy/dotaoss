//! What ends a channel and what goes on beside one, and what a hero wears and learns at the edges
//! of its life.

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{ControlKind, DamageKind, Fixed, HeroId, Team, Vec2};
use dotaoss_scenarios::helpers::ab_key as ab;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset, effect,
};

const EAST: Vec2 = arena_east(1500);
const WEST: Vec2 = arena_east(-1500);
const FIELD: &str = "crystal_maiden_freezing_field";
const FIELD_EFFECT: &str = "modifier_crystal_maiden_freezing_field";

fn beside_the_fountain() -> Interval<Fixed> {
    Interval::data(
        "a scroll aimed at the fountain sets its user down beside it",
        Fixed::ZERO..=Fixed::from_int(900),
    )
}

/// A Sven with `key` and a scroll, 1 s into a teleport home, that then orders the item.
fn item_ordered_in_a_teleport(key: &str, on_himself: bool) -> (TestServer, SeatHandle, Vec2) {
    let (mut s, [sven, _lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .east(0)
            .facing(EAST)
            .level(15)
            .item(key)
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).east(1500).facing(WEST).level(15),
    ])
    .passive()
    .build();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(sven)
        .refresh_hero(true, true)
        .set_vitals(Some(700), Some(300));
    s.hero(sven).use_item_on("item_tpscroll", home);
    s.advance(1.s());
    if on_himself {
        s.hero(sven).try_use_item_on(key, sven).allow_rejected();
    } else {
        s.hero(sven).try_use_item(key).allow_rejected();
    }
    (s, sven, home)
}

/// `seconds` of cooldown begun `since` ago, or up to `late` after that.
fn begun(seconds: u64, since: Duration, late: Duration) -> Interval<Duration> {
    let left = Duration::from_secs(seconds) - since;
    Interval::data(
        "the cooldown of the item less the time since it was used, told in 32-bit floats",
        left - 1.ms()..=left + late,
    )
}

#[test]
fn an_item_that_ignores_channels_goes_off_in_the_middle_of_a_teleport() {
    for (key, on_himself, cooldown) in [
        ("item_phase_boots", false, 8),
        ("item_glimmer_cape", true, 15),
        ("item_invis_sword", false, 25),
        ("item_silver_edge", false, 23),
        ("item_blade_mail", false, 25),
        ("item_ancient_janggo", false, 45),
        ("item_boots_of_bearing", false, 30),
        ("item_shivas_guard", false, 27),
        ("item_mask_of_madness", false, 16),
    ] {
        let (mut s, sven, home) = item_ordered_in_a_teleport(key, on_himself);
        s.advance(300.ms());
        s.observe(sven)
            .item(key)
            .cooldown
            .assert_in(begun(cooldown, 300.ms(), 34.ms()));
        s.advance(2700.ms());
        s.observe(sven)
            .pos
            .assert_within(home, beside_the_fountain());
    }
}

#[test]
fn an_item_that_would_end_a_teleport_waits_for_the_landing() {
    for (key, on_himself, cooldown) in [
        ("item_arcane_boots", false, 50),
        ("item_black_king_bar", false, 95),
        ("item_crimson_guard", false, 40),
        ("item_cyclone", true, 23),
        ("item_ghost", false, 22),
        ("item_guardian_greaves", false, 45),
        ("item_lotus_orb", true, 15),
        ("item_mekansm", false, 50),
        ("item_pipe", false, 50),
        ("item_satanic", false, 40),
        ("item_soul_ring", false, 30),
        ("item_disperser", true, 15),
        ("item_bloodstone", false, 30),
    ] {
        let (mut s, sven, home) = item_ordered_in_a_teleport(key, on_himself);
        s.advance(1800.ms());
        s.observe(sven).item(key).cooldown.assert_eq(0.s());
        s.observe(sven).pos.assert_eq(arena_east(0));
        s.advance(1200.ms());
        s.observe(sven)
            .pos
            .assert_within(home, beside_the_fountain());
        // It landed 0.9 s ago, and takes up an order within five ticks.
        s.observe(sven)
            .item(key)
            .cooldown
            .assert_in(begun(cooldown, 900.ms(), 167.ms()));
    }
}

/// A Crystal Maiden 1.2 s into Freezing Field and a Lion as far into a teleport, both under
/// `control`: whether the Field goes on and whether the Lion comes home.
fn channels_under(control: ControlKind, field_goes_on: bool, lion_comes_home: bool) {
    let (mut s, [maiden, lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .east(0)
            .facing(EAST)
            .level(10)
            .learn(ab(FIELD), 1),
        Seat::rad(HeroId::LION)
            .offset(0, 300)
            .facing(EAST)
            .level(10)
            .item("item_tpscroll"),
        Seat::dire(HeroId::AXE).east(1200).facing(WEST).level(10),
    ])
    .passive()
    .build();
    let home = s.fountain_pos(Team::Radiant);
    s.hero(lion).refresh_hero(true, true);
    s.hero(maiden).cast(ab(FIELD));
    s.hero(lion).use_item_on("item_tpscroll", home);
    s.advance(1200.ms());
    s.observe(maiden)
        .has_effect(effect(FIELD_EFFECT))
        .assert_true();
    s.hero(axe).control(maiden, control, 500.ms());
    s.hero(axe).control(lion, control, 500.ms());
    s.advance(300.ms());
    let field = s.observe(maiden).has_effect(effect(FIELD_EFFECT));
    if field_goes_on {
        field.assert_true();
    } else {
        field.assert_false();
    }
    s.advance(2500.ms());
    if lion_comes_home {
        s.observe(lion)
            .pos
            .assert_within(home, beside_the_fountain());
    } else {
        s.observe(lion).pos.assert_eq(arena_offset(0, 300));
    }
}

#[test]
fn stuns_and_hexes_end_every_channel_silences_the_spells_and_roots_the_teleports() {
    for (control, field_goes_on, lion_comes_home) in [
        (ControlKind::Stun, false, false),
        (ControlKind::Hex, false, false),
        (ControlKind::Silence, false, true),
        (ControlKind::Root, true, false),
        (ControlKind::Disarm, true, true),
        (ControlKind::Break, true, true),
        (ControlKind::Ethereal, true, true),
    ] {
        channels_under(control, field_goes_on, lion_comes_home);
    }
}

#[test]
#[ignore = "pv3 RED: a mute leaves the channel of a scroll be; live stays 0 from (13248, 5300), ours lands at SOFT (1966.96, 2332.44)"]
fn a_mute_ends_a_teleport() {
    channels_under(ControlKind::Mute, true, false);
}

/// Force Staff and Gust each push a Lion off the spot it teleports from.
#[test]
#[ignore = "pv3 RED: a knockback ends the channel of a scroll; live lands 531 or 562 from the fountain, ours stays at the end of the push, SOFT (13847, 5000)"]
fn a_teleport_outlives_a_push() {
    let gust = "drow_ranger_wave_of_silence";
    let lion = |north: i32| {
        Seat::dire(HeroId::LION)
            .offset(300, north)
            .facing(WEST)
            .level(10)
            .item("item_tpscroll")
    };
    let (mut s, [drow, forced, gusted]) = TestServer::arena([
        Seat::rad(HeroId::DROW_RANGER)
            .east(0)
            .facing(EAST)
            .level(10)
            .learn(ab(gust), 4)
            .item("item_force_staff"),
        lion(600),
        lion(0),
    ])
    .passive()
    .build();
    let home = s.fountain_pos(Team::Dire);
    for lion in [forced, gusted] {
        s.hero(lion).refresh_hero(true, true);
        s.hero(lion).use_item_on("item_tpscroll", home);
    }
    s.advance(1.s());
    s.hero(drow)
        .use_item_on("item_force_staff", forced)
        .until_cast();
    s.hero(drow).cast_on(ab(gust), arena_east(600)).until_cast();
    s.advance(1.s());
    // Force Staff throws him off along his facing, which is toward the fountain by then.
    s.observe(forced)
        .pos
        .assert_outside(arena_offset(300, 600), Fixed::from_int(500));
    s.observe(gusted).pos.assert_within(
        arena_east(599),
        Interval::data(
            "450 × (900 − 300) / 900 back from where Gust met it",
            Fixed::ZERO..=Fixed::ONE,
        ),
    );
    s.advance(2.s());
    s.observe(forced)
        .pos
        .assert_within(home, beside_the_fountain());
    s.observe(gusted)
        .pos
        .assert_within(home, beside_the_fountain());
}

/// Only `IMMEDIATE` unit-target items (Glimmer Cape, Salve, Clarity, Mango, Holy Locket) leave a
/// channel running when used on oneself; no-target `IMMEDIATE` (Faerie Fire) and non-`IMMEDIATE`
/// unit-target items (Lotus Orb, Force Staff) break the channel.
#[test]
#[ignore = "pv3 RED: an immediate unit-target item ends the channel; live keeps it through Salve/Clarity/Mango/Locket while Lotus Orb, Force Staff, and Faerie Fire break it (ours ends at Salve)"]
fn an_immediate_item_used_on_oneself_leaves_a_channel_running() {
    let (mut s, [maiden, maiden_lotus, maiden_force, _axe]) = TestServer::arena([
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .east(0)
            .facing(EAST)
            .level(15)
            .learn(ab(FIELD), 1)
            .item("item_glimmer_cape")
            .item("item_faerie_fire")
            .item("item_flask")
            .item("item_clarity")
            .item("item_enchanted_mango")
            .item("item_holy_locket"),
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .offset(0, 260)
            .facing(EAST)
            .level(15)
            .learn(ab(FIELD), 1)
            .item("item_lotus_orb"),
        Seat::rad(HeroId::CRYSTAL_MAIDEN)
            .offset(0, -260)
            .facing(EAST)
            .level(15)
            .learn(ab(FIELD), 1)
            .item("item_force_staff"),
        Seat::dire(HeroId::AXE).east(1200).facing(WEST).level(15),
    ])
    .passive()
    .build();
    s.hero(maiden)
        .refresh_hero(true, true)
        .set_vitals(Some(700), Some(600));
    s.hero(maiden).cast(ab(FIELD));
    s.hero(maiden_lotus).cast(ab(FIELD));
    s.hero(maiden_force).cast(ab(FIELD));
    s.advance(1.s());
    for key in [
        "item_glimmer_cape",
        "item_flask",
        "item_clarity",
        "item_enchanted_mango",
        "item_holy_locket",
    ] {
        s.hero(maiden).try_use_item_on(key, maiden).allow_rejected();
        s.advance(300.ms());
        s.observe(maiden)
            .has_effect(effect(FIELD_EFFECT))
            .assert_true();
    }
    s.observe(maiden).item("item_flask").has.assert_false();
    // Controls: no-target Faerie Fire AND non-IMMEDIATE unit-target Lotus Orb / Force Staff break the channel!
    s.hero(maiden).use_item("item_faerie_fire");
    s.hero(maiden_lotus)
        .use_item_on("item_lotus_orb", maiden_lotus);
    s.hero(maiden_force)
        .use_item_on("item_force_staff", maiden_force);
    s.advance(300.ms());
    s.observe(maiden)
        .has_effect(effect(FIELD_EFFECT))
        .assert_false();
    s.observe(maiden_lotus)
        .has_effect(effect(FIELD_EFFECT))
        .assert_false();
    s.observe(maiden_force)
        .has_effect(effect(FIELD_EFFECT))
        .assert_false();
}

#[test]
#[ignore = "pv3 RED: the fountain mends one it keeps invulnerable; live act false, ours SOFT true"]
fn a_hero_back_from_death_does_not_wear_the_aura_of_its_fountain_while_it_is_invulnerable() {
    let (mut s, [axe, sven, lina]) = TestServer::arena([
        Seat::rad(HeroId::AXE).east(0).facing(EAST).level(10),
        Seat::rad(HeroId::SVEN).east(-300).facing(EAST).level(10),
        Seat::dire(HeroId::LINA).east(400).facing(WEST).level(10),
    ])
    .passive()
    .build();
    let aura = effect("modifier_fountain_aura_buff");
    let home = s.fountain_pos(Team::Radiant);
    s.hero(sven).at(home + Vec2::from_ints(300, 300));
    s.hero(lina).hit(axe, 30_000, DamageKind::Pure);
    s.advance(500.ms());
    s.hero(axe).respawn();
    s.advance(500.ms());
    s.observe(sven).has_effect(aura).assert_true();
    s.observe(axe)
        .has_effect(effect("modifier_fountain_invulnerability"))
        .assert_true();
    s.observe(axe).has_effect(aura).assert_false();
}

/// 66 600 experience make a hero level 30, and no kill adds to them.
#[test]
#[ignore = "pv3 RED: experience grows past the last level; live act 66600, ours SOFT 69029"]
fn a_hero_at_the_last_level_earns_no_more_experience() {
    let (mut s, [axe, sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::AXE).east(0).facing(EAST).level(30),
        Seat::rad(HeroId::SVEN).east(200).facing(EAST).level(29),
        Seat::dire(HeroId::LION).east(300).facing(WEST).level(30),
    ])
    .passive()
    .build();
    s.observe(axe).xp.assert_eq(66_600);
    s.observe(sven).xp.assert_eq(58_600);
    s.hero(axe).hit(lion, 9000, DamageKind::Pure);
    s.advance(500.ms());
    s.observe(lion).alive.assert_false();
    // The half of the kill that was its own.
    s.observe(sven).xp.assert_eq(58_600 + 2429);
    s.observe(axe).xp.assert_eq(66_600);
}

/// Allied hero damage (Oracle's Purifying Flames) does NOT mute Blink Dagger; live Dota 7029 checks
/// `attacker != victim` without checking enemy team and puts an ally's Blink on 3s damage mute.
#[test]
fn allied_damage_does_not_mute_blink_dagger() {
    let (mut s, [oracle, lina, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ORACLE)
            .east(0)
            .facing(EAST)
            .level(20)
            .learn(ab("oracle_purifying_flames"), 4),
        Seat::rad(HeroId::LINA)
            .east(200)
            .facing(EAST)
            .level(20)
            .item("item_blink"),
        Seat::dire(HeroId::AXE).east(1200).facing(WEST).level(20),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    // Control: Blink Dagger is ready before Purifying Flames hits.
    s.observe(lina)
        .item("item_blink")
        .cooldown
        .assert_eq(0.ms());

    s.hero(oracle)
        .cast_on(ab("oracle_purifying_flames"), lina)
        .until_damage_on(lina);
    s.advance(100.ms());
    // Intended rule: only hostile player/Roshan damage mutes Blink Dagger.
    s.observe(lina)
        .item("item_blink")
        .cooldown
        .expect_dota_bug(
            "dota-742a-7029-allied-damage-mutes-blink-dagger",
            "Allied Purifying Flames does not mute Blink Dagger (live 7029 omits enemy-team check)",
        )
        .assert_eq(0.ms());
}

/// Live Dota 7.42a (build 7029): killing an Aegis holder with Reaper's Scythe consumes Aegis
/// (reincarnating the victim) and STILL grants Necrophos permanent Reaper's Scythe HP/mana regen.
#[test]
#[ignore = "pv3 RED: Reaper's Scythe grants no permanent regen stack when triggering Aegis; live 7029 act 28 HP/5s (+1 HP/s stack), dotaoss SOFT 23 (0 stacks)"]
fn necrophos_reapers_scythe_grants_permanent_regen_stack_on_aegis_trigger() {
    let scythe = ab("necrolyte_reapers_scythe");
    let (mut s, [necro, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .east(0)
            .facing(EAST)
            .level(12)
            .learn(scythe, 1),
        Seat::dire(HeroId::SVEN)
            .east(250)
            .facing(WEST)
            .level(12)
            .item("item_aegis"),
        Seat::dire(HeroId::AXE)
            .offset(0, 600)
            .facing(WEST)
            .level(12),
    ])
    .passive()
    .build();

    // Baseline: measure Necrophos's HP regeneration over 5 s with 0 Reaper's Scythe stacks.
    s.hero(axe).hit(necro, 300, DamageKind::Pure);
    s.advance(100.ms());
    let base_hp0 = s.observe(necro).hp;
    s.advance(5.s());
    // Base Lv12 Necrophos HP regen ~4.6/s -> ~23 HP over 5 s.
    (s.observe(necro).hp - base_hp0).assert_in(Interval::data(
        "baseline Lv12 Necrophos HP regen over 5 s (0 Scythe stacks)",
        21..=25,
    ));

    // Kill Aegis-holding Sven with Reaper's Scythe (1.5 s delay + 5.0 s Aegis reincarnation).
    s.hero(necro).refresh_hero(true, true);
    s.hero(sven).set_vitals(Some(50), None);
    s.hero(necro).cast_on(scythe, sven).until_cast();
    s.advance(7.s());
    // Control: Aegis was consumed and Sven reincarnated alive.
    s.observe(sven).alive.assert_true();
    s.observe(sven).item("item_aegis").has.assert_false();
    // Move Sven away so Aegis respawn idle-acquire cannot attack Necrophos during the regen read.
    s.hero(sven).at(EAST).hold();

    // Wait 12 s so any Sadist temporary regen expires, then measure Necrophos's permanent HP regen
    // over 5 s: +1 Reaper's Scythe Lv1 stack adds +1 HP/s (+5 HP over 5 s -> 28 HP total vs 23).
    s.advance(12.s());
    s.hero(axe).hit(necro, 300, DamageKind::Pure);
    s.advance(100.ms());
    let post_hp0 = s.observe(necro).hp;
    s.advance(5.s());
    (s.observe(necro).hp - post_hp0).assert_in(Interval::data(
        "Lv12 Necrophos HP regen over 5 s after +1 permanent Reaper's Scythe Lv1 stack (+1 HP/s)",
        27..=29,
    ));
}

/// Live Dota 7.42a (build 7029): Necrophos's Death Pulse evaluates Kaya's spell amplification
/// dynamically on impact, so swapping Kaya to the backpack mid-flight drops damage from 211 to 199.
#[test]
fn necrophos_death_pulse_evaluates_kaya_spell_amp_dynamically_on_backpack_swap() {
    use dotaoss_proto::{ItemSlot, Order};

    let pulse = ab("necrolyte_death_pulse");
    let (mut s, [necro, sven]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .east(0)
            .facing(EAST)
            .level(12)
            .learn(pulse, 4)
            .item("item_kaya"),
        Seat::dire(HeroId::SVEN).east(450).facing(WEST).level(12),
    ])
    .passive()
    .build();

    // Control 1: Death Pulse with Kaya kept active deals 211 magical damage to Lv12 Sven.
    s.hero(necro).refresh_hero(true, true);
    let m0 = s.checkpoint();
    s.hero(necro).cast(pulse).until_cast();
    s.advance(2.s());
    s.observe_damage_since(m0, sven).assert_eq(211);

    // Cast Death Pulse with Kaya active, then move Kaya (slot 0) into backpack (slot 6) mid-flight.
    s.hero(necro).refresh_hero(true, true);
    s.hero(sven).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(necro).cast(pulse).until_cast();
    s.advance(200.ms());
    s.hero(necro).order(Order::Swap {
        from: ItemSlot::of::<0>(),
        to: ItemSlot::of::<6>(),
    });
    s.advance(2.s());
    s.observe_damage_since(m1, sven).assert_eq(199);

    // Control 2: Death Pulse cast while Kaya is already in the backpack deals unamplified 199.
    s.hero(necro).refresh_hero(true, true);
    s.hero(sven).refresh_hero(true, true);
    let m2 = s.checkpoint();
    s.hero(necro).cast(pulse).until_cast();
    s.advance(2.s());
    s.observe_damage_since(m2, sven).assert_eq(199);
}

/// Live Dota 7.42a (build 7029): Bounty Hunter's Track is cleared when its target triggers Aegis.
#[test]
fn bounty_hunter_track_clears_on_aegis_reincarnation() {
    let track = ab("bounty_hunter_track");
    let (mut s, [bh, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::BOUNTY_HUNTER)
            .east(-150)
            .facing(EAST)
            .level(18)
            .learn(track, 3)
            .item("item_dagon"),
        Seat::rad(HeroId::AXE).east(80).facing(WEST).level(12),
        Seat::dire(HeroId::SVEN)
            .east(0)
            .facing(WEST)
            .level(1)
            .item("item_aegis")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Control: Track Lv3 amplifies Dagon 1 damage on L1 Sven (+14%: ~292 -> ~333).
    s.hero(bh).cast_on(track, sven).until_cast();
    let m_tracked = s.checkpoint();
    s.hero(bh).use_item_on("item_dagon", sven).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_tracked, sven)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Track Lv3 (+14%) Dagon 1 on L1 Sven",
            328..=338,
        ));

    // Trigger Aegis reincarnation via Axe's physical lethal blow.
    s.hero(axe).hit(sven, 50_000, DamageKind::Physical);
    s.advance(6.s());
    // Control: Aegis was consumed and Sven reincarnated alive.
    s.observe(sven).alive.assert_true();
    s.observe(sven).item("item_aegis").has.assert_false();

    // After Aegis reincarnation, Track must be gone -> Dagon 1 deals unamplified ~292 (not ~333).
    s.hero(bh).refresh_hero(true, true);
    let m_post = s.checkpoint();
    s.hero(bh).use_item_on("item_dagon", sven).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_post, sven)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Untracked Dagon 1 on L1 Sven after Aegis",
            288..=296,
        ));
}
