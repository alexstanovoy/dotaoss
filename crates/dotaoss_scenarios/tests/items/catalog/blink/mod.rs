//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Blink Dagger (`item_blink`).

mod legacy_non_vscript;

use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, ControlKind, DamageKind, Fixed, HeroId, Target};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn blink_exact_range_overshoot_aether_lens_and_cooldown() {
    // Blink Dagger (`item_blink`, cost 2250): cast_range 1200, cooldown 15.0s, mana 0.
    // 1. Blink <= 1200u (800u east): lands at east(800), starts 15s CD.
    // 2. Blink > 1200u (1500u east): 7.42 removed the 4/5 overshoot penalty -> lands at ~1200u.
    // 3. Aether Lens (+200 cast range -> 1400u): blinking 1350u east lands at 1350u.
    let (mut s, [lion, lens_lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blink"),
        Seat::rad(HeroId::LION)
            .level(1)
            .at(arena_offset(0, -150))
            .item("item_blink")
            .item("item_aether_lens"),
        Seat::dire(HeroId::LION).level(1).east(1500),
    ])
    .passive()
    .build();

    // 1. Sub-max range blink: 800u east -> exact landing, 15s CD.
    s.hero(lion)
        .use_item_on("item_blink", arena_east(800))
        .until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(800),
        Interval::data("Blink 800u exact landing", fx(0)..=fx(5)),
    );
    s.observe(lion)
        .item("item_blink")
        .cooldown
        .assert_in(Interval::data(
            "Blink 15s cooldown right after cast",
            14.7.s()..=15.0.s(),
        ));

    // 2. Overshoot blink (>1200u): cast at east(1500) -> clamps to 1200u (not 960u!).
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_blink", arena_east(1500))
        .until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(1200),
        Interval::data(
            "Blink overshoot clamps to 1200u (within GridNav clear-space snap, far from 960u)",
            fx(0)..=fx(20),
        ),
    );

    // 3. Aether Lens (+200 cast range -> 1400u): cast 1350u east lands at 1350u.
    s.hero(lens_lion)
        .use_item_on("item_blink", arena_offset(1350, -150))
        .until_cast();
    s.observe(lens_lion).pos.assert_within(
        arena_offset(1350, -150),
        Interval::data("Blink + Aether Lens 1350u landing", fx(0)..=fx(20)),
    );
}

#[test]
fn blink_damage_lockout_3s_vs_self_damage_and_barrier_absorption() {
    // Attributed enemy hero damage (`hit`) applies a 3.0s lockout (`blink_damage_cooldown = 3.0`);
    // after 3.0s Blink is usable again.
    // Self-damage (Pudge Rot) and damage completely absorbed by Glimmer Cape's 375 magic barrier
    // do NOT lock Blink Dagger.
    let (mut s, [pudge, foe]) = TestServer::arena([
        Seat::rad(HeroId::PUDGE)
            .level(1)
            .at(ARENA_WEST)
            .skills(&[(Ab::ROT, 1)])
            .item("item_blink")
            .item("item_glimmer_cape"),
        Seat::dire(HeroId::LION).level(1).east(400).item("item_gem"),
    ])
    .passive()
    .build();

    // 1. Self-damage via Pudge Rot does NOT lock Blink.
    s.hero(pudge).cast(Ab::ROT);
    s.advance(500.ms());
    s.hero(pudge).cast(Ab::ROT);
    s.hero(pudge)
        .use_item_on("item_blink", arena_east(250))
        .until_cast();
    s.observe(pudge).pos.assert_within(
        arena_east(250),
        Interval::data("Self-damage does not lock Blink", fx(0)..=fx(5)),
    );

    // 2. Enemy hero damage fully absorbed by Glimmer Cape magic barrier does NOT lock Blink.
    s.hero(pudge).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(pudge)
        .use_item_on("item_glimmer_cape", pudge)
        .until_cast();
    s.hero(foe).hit(pudge, 100, DamageKind::Magical);
    s.advance(100.ms());
    s.hero(pudge)
        .use_item_on("item_blink", arena_east(250))
        .until_cast();
    s.observe(pudge).pos.assert_within(
        arena_east(250),
        Interval::data(
            "Barrier-absorbed hero damage does not lock Blink",
            fx(0)..=fx(5),
        ),
    );

    // 3. Unblocked attributed enemy hero damage locks Blink for 3.0s, then expires.
    s.hero(pudge).at(ARENA_WEST).refresh();
    s.dispel(pudge, false, true);
    s.advance(100.ms());
    s.hero(foe).hit(pudge, 100, DamageKind::Magical);
    s.advance(3.2.s());
    s.hero(pudge)
        .use_item_on("item_blink", arena_east(250))
        .until_cast();
    s.observe(pudge).pos.assert_within(
        arena_east(250),
        Interval::data(
            "Blink usable after 3s damage lockout expires",
            fx(0)..=fx(5),
        ),
    );

    // 4. Immediately after attributed enemy hero damage -> Blink is rejected (hard-stopping check last).
    s.hero(pudge).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(foe).hit(pudge, 100, DamageKind::Magical);
    s.advance(100.ms());
    s.hero(pudge)
        .try_use_item_on("item_blink", arena_east(250))
        .expect_any_rejected();
}

#[test]
fn blink_disjoints_projectile_and_backpack_half_rate() {
    // 1. Blink Dagger disjoints in-flight Magic Missile (0 damage, no stun).
    // 2. Backpacked Blink ticks CD at 0.5x speed (10s in backpack = 5s ticked, ~10s remaining).
    let (mut s, [lion, venge]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blink"),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .level(1)
            .east(550)
            .skills(&[(Ab::MAGIC_MISSILE, 1)]),
    ])
    .passive()
    .build();

    // 1. Disjoint Magic Missile mid-flight.
    let m = s.checkpoint();
    s.hero(venge).cast_on(Ab::MAGIC_MISSILE, lion).until_cast();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_blink", arena_east(250))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m, lion).assert_eq(0);
    s.observe(lion).stunned.assert_false();

    // 2. Backpack 0.5x CD tick rate: cast Blink (15s CD), sit 10s in backpack -> ticks 5s -> ~10s left.
    s.hero(lion).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_blink", ARENA_WEST)
        .until_cast();
    s.hero(lion).backpack("item_blink", 0);
    s.advance(10.s());
    s.observe(lion)
        .item("item_blink")
        .cooldown
        .assert_in(Interval::data(
            "Blink 15s CD after 10s in backpack (0.5x rate = 5s elapsed -> ~10s left)",
            9.5.s()..=10.5.s(),
        ));
}

#[test]
fn blink_shared_cooldown_with_swift_blink_blocks_double_blink() {
    // Blink Dagger and Swift Blink share `AbilitySharedCooldown = "blink"`:
    // casting Blink Dagger prevents immediately casting Swift Blink as well.
    // The check is the outcome (no second blink), not the order's admission: live Dota 7.42a
    // syncs the partner's cooldown lazily (it reads 0 for 2 ticks after the cast), accepts the
    // Swift Blink order and then refuses the cast, so the oracle's admission check reads
    // "accepted" while `dotaoss` refuses the order at once.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blink")
            .item("item_swift_blink"),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    // Settle first: a fresh live server can hold Blink-class items on cooldown for ~1.5s.
    s.advance(3.5.s());
    s.hero(lion)
        .use_item_on("item_blink", arena_east(250))
        .until_cast();
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_swift_blink", arena_east(500))
        .allow_rejected();
    s.advance(300.ms());
    s.observe(lion).pos.assert_within(
        arena_east(250),
        Interval::data(
            "Swift Blink shares Blink Dagger's cooldown: no second blink toward east 500",
            fx(0)..=fx(1),
        ),
    );
}

#[test]
#[ignore = "pv3 RED: attributed enemy hero damage puts Blink Dagger on a real 3.0s cooldown on live Dota 7.42a (item_cd.item_blink 2.6s 15 ticks after the hit), while dotaoss keeps blink_damage_cooldown in the internal stack.damage_mute (item_cd 0ns)"]
fn blink_hero_damage_lockout_is_a_visible_3s_cooldown() {
    // Live Dota 7.42a (`7029`): attributed enemy hero damage starts Blink Dagger's
    // `blink_damage_cooldown = 3.0` as a real item cooldown one tick after the hit
    // (`GetCooldownTimeRemaining()` reads 3.0 at +1 tick, 2.0 at +31 ticks, 0.5 at +76 ticks, 0 at
    // +94 ticks). `dotaoss` (`modifiers/mod.rs` `break_on_blows`) keeps the lockout in the
    // internal `stack.damage_mute`, so the item cooldown reads 0 while casts are refused.
    // Control (same hit, same lockout): the Blink attempt is refused in both engines (last, as it
    // stops the test).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blink"),
        Seat::dire(HeroId::LION).level(1).east(450),
    ])
    .passive()
    .build();

    s.advance(3.5.s());
    s.hero(foe).hit(lion, 50, DamageKind::Magical);
    s.advance(500.ms());
    s.observe(lion)
        .item("item_blink")
        .cooldown
        .assert_in(Interval::data(
            "3.0s lockout from 1 tick after the hit, read 15 ticks after it: 3.0 - 14/30 = 2.533; live reads item CDs in 0.1s steps (2.6, +0.001 f32)",
            2.5.s()..=2.601.s(),
        ));
    s.hero(lion)
        .try_use_item_on("item_blink", arena_east(250))
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: Blink Dagger aimed at an enemy hero's spot lands the caster 58.0u away on live Dota 7.42a (FindClearSpaceForUnit: distance 57.9998 in 2 runs, 58.00004 in a probe), while dotaoss lands it 66u away (distance 66)"]
fn blink_onto_an_occupied_spot_finds_clear_space_58_away() {
    // Live Dota 7.42a (`7029`): Blink Dagger aimed exactly at an enemy Lion lands the caster on
    // the clear spot `FindClearSpaceForUnit` picks, 58.0u from the aimed point (the spot Fallen
    // Sky picks too, see `fallen_sky_landing_on_an_occupied_spot_finds_clear_space_58_away`).
    // `dotaoss` resolves the occupied landing 66u away.
    // Control: aimed 100u in front of the same enemy, the caster lands exactly on the point in
    // both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blink"),
        Seat::dire(HeroId::LION).level(1).east(350),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_blink", arena_east(250))
        .until_cast();
    s.advance(100.ms());
    s.observe(lion).pos.assert_within(
        arena_east(250),
        Interval::data(
            "Blink lands on a clear aimed point (Q16.16 rounding)",
            fx(0)..=fx(1),
        ),
    );

    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_blink", arena_east(350))
        .until_cast();
    s.advance(100.ms());
    // The live landing is 58.0u from the aimed point (+-0.1u float): outside 57.9, within 58.1.
    s.observe(lion)
        .pos
        .assert_outside(arena_east(350), Fixed::from_ratio(579, 10));
    s.observe(lion).pos.assert_within(
        arena_east(350),
        Interval::data(
            "live FindClearSpaceForUnit offset 58.0u (logged 57.9998 twice, 58.00004; +-0.1u float)",
            fx(0)..=Fixed::from_ratio(581, 10),
        ),
    );
}

#[test]
fn blink_controls_silence_allows_root_blocks() {
    // Silenced hero CAN Blink; Rooted (`ROOT_DISABLES`) cannot Blink.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blink"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 2.s());
    s.hero(lion)
        .use_item_on("item_blink", arena_east(250))
        .until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(250),
        Interval::data("Silenced hero can Blink", fx(0)..=fx(5)),
    );

    s.hero(lion).at(ARENA_WEST).refresh().root_self(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_blink", arena_east(250))
        .expect_any_rejected();
    s.observe(lion)
        .item("item_blink")
        .cooldown
        .assert_eq(Duration::ZERO);
}

#[test]
fn blink_muted_blocked() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blink"),
        Seat::dire(HeroId::LION).level(1).east(700),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_blink", arena_east(250))
        .until_cast();
    s.observe(lion).pos.assert_within(
        arena_east(250),
        Interval::data("Unmuted control Blink", fx(0)..=fx(5)),
    );

    s.hero(lion).at(ARENA_WEST).refresh().mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_blink", arena_east(250))
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: Blink Dagger ordered mid-TP Scroll waits for the teleport to land on live Dota 7.42a (item_cd.item_blink 0 at +1s, 14.9s just after the TP lands), while dotaoss uses it at once and cancels the TP (item_cd.item_blink 14.333s at +1s, 12.033s at the post-landing read)"]
fn blink_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`POINT`): the item stays unused mid-channel and the caster teleports, then
    // the order runs. `dotaoss` (`match_world.rs` `interrupt`) uses the item at once and cancels
    // the TP.
    // Control: the same order outside a channel uses the item at once in both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_blink")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();
    // Settle first: a fresh live server can hold Blink-class items on cooldown for ~1.5s.
    s.advance(3.5.s());

    s.hero(lion)
        .use_item_on("item_blink", arena_east(-300))
        .until_cast();
    s.observe(lion)
        .item("item_blink")
        .cooldown
        .assert_in(Interval::data(
            "Blink Dagger 15s cooldown starts at once outside a channel",
            14.9.s()..=15.s(),
        ));
    s.hero(lion).stop();
    s.advance(100.ms());
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion).use_item_on("item_blink", arena_east(-300));
    s.advance(800.ms());
    s.observe(lion)
        .item("item_blink")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.3.s());
    s.observe(lion)
        .item("item_blink")
        .cooldown
        .assert_in(Interval::data(
            "Blink Dagger 15s cooldown started after the 3s TP channel landed, 0.05..0.3s before the read",
            14.7.s()..=14.95.s(),
        ));
}
