//! R — The Howling Mass (`bex_howling_mass`) & Engorge (`bex_engorge`) scenarios for Bex & Bogg.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, offset,
};

use super::{bex_passive_vs_axe, fx, use_bkb};
use dotaoss_scenarios::helpers::fountain;

#[test]
fn bex_howling_mass_all_ranks_barrier_duration_cd_l15l_and_undispellable() {
    // R1/R2/R3: mana 200/275/350, CD 110/100/90s (-15s L15L -> 75s), barrier 600/1200/1800 all-damage,
    // breaking barrier keeps Mass active, duration 12/13/14s (+0.5s transform), undispellable.
    let (mut s, [bex, _foe]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 1)], 500);

    // 1. R1: mana 200, barrier 600 absorbs Phys+Magic+Pure, breaking barrier keeps Mass active, strong dispel fails, CD 110s!
    s.set_mana(bex, 400);
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.observe(bex).mana.assert_in(Interval::data(
        "R1 Howling Mass mana 200 (400 -> 200 + 1.0s regen)",
        200..=208,
    ));
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS_TRANSFORM)
        .assert_true();
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS)
        .assert_true();
    s.observe(bex).disarmed.assert_true();

    s.advance(0.7.s());
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS_TRANSFORM)
        .assert_false();

    // Strong dispel does NOT remove Howling Mass
    s.hero(bex).dispel(true, true);
    s.advance(100.ms());
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS)
        .assert_true();

    // Barrier 600 absorbs 200 Phys + 200 Magic + 150 Pure -> 0 HP lost; then 300 Pure overflows remaining barrier!
    let hp0 = s.observe(bex).hp;
    s.hero(bex).damage(200, DamageKind::Physical);
    s.hero(bex).damage(200, DamageKind::Magical);
    s.hero(bex).damage(150, DamageKind::Pure);
    s.advance(100.ms());
    (hp0.clone() - s.observe(bex).hp)
        .assert_in(Interval::data("Barrier absorbs 550 <= 600", -2..=2));
    s.hero(bex).damage(300, DamageKind::Pure);
    s.advance(100.ms());
    (hp0 - s.observe(bex).hp).assert_in(Interval::data(
        "300 Pure overflows remaining barrier (~110..260)",
        85..=260,
    ));
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS)
        .assert_true();

    // Ends at ~12.5s -> remaining CD ~97.5s of 110s
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS, 14.s());
    s.observe(bex)
        .ability(Ab::BEX_HOWLING_MASS)
        .cooldown
        .assert_in(Interval::data(
            "R1 110s CD minus 12.5s Mass",
            96.s()..=99.s(),
        ));

    // 3. R3 + L15L (-15s CD -> 75s): mana 350, barrier 1800 absorbs 1700 Pure, remaining CD ~60.5s after 14.5s!
    s.hero(bex)
        .learn(Ab::BEX_HOWLING_MASS, 2)
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.hero(bex).set_pools(100, 100);
    s.advance(100.ms());
    s.set_mana(bex, 500);
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.observe(bex).mana.assert_in(Interval::data(
        "R3 Howling Mass mana 350 (500 -> 150 + 1.0s regen)",
        150..=158,
    ));
    s.advance(0.6.s());
    let hp3 = s.observe(bex).hp;
    s.hero(bex).damage(850, DamageKind::Pure);
    s.hero(bex).damage(850, DamageKind::Pure);
    s.advance(100.ms());
    (hp3 - s.observe(bex).hp)
        .assert_in(Interval::data("R3 1800 barrier absorbs 1700 Pure", -2..=2));
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS, 16.s());
    s.observe(bex)
        .ability(Ab::BEX_HOWLING_MASS)
        .cooldown
        .assert_in(Interval::data(
            "R3 + L15L 75s CD minus 14.5s Mass",
            59.s()..=62.s(),
        ));
}

#[test]
fn bex_howling_mass_chew_aura_ranks_mid_beat_timeline_radius_and_gleipnir() {
    // Chew aura: damage_tick_rate = 0.25s, DPS 100/140/180 (25/35/45 per tick), damage_radius = 250 (+60 Gleipnir = 310).
    // Read between the beats: 2 ticks by 0.37s (at 0 and 0.25s), 4 by 0.87s, 6 by 1.37s.
    let (mut s, [bex, axe_in, axe_edge]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .learn(Ab::BEX_HOWLING_MASS, 1),
        Seat::dire(HeroId::AXE)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE).offset(0, 290).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // R1 (25/tick -> ~18.4/tick on Axe): 19 each: 38, 76, 114
    let m1 = s.checkpoint();
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).root_self(3.s());
    s.advance(0.37.s());
    s.observe_damage_since(m1, axe_in)
        .by_ability(Ab::BEX_HOWLING_MASS)
        .assert_in(Interval::data(
            "R1 chew aura at 0.37s: 2 ticks of 19",
            38..=38,
        ));
    s.advance(0.50.s()); // 0.87s total
    s.observe_damage_since(m1, axe_in)
        .by_ability(Ab::BEX_HOWLING_MASS)
        .assert_in(Interval::data(
            "R1 chew aura at 0.87s: 4 ticks of 19",
            76..=76,
        ));
    s.advance(0.50.s()); // 1.37s total
    s.observe_damage_since(m1, axe_in)
        .by_ability(Ab::BEX_HOWLING_MASS)
        .assert_in(Interval::data(
            "R1 chew aura at 1.37s: 6 ticks of 19",
            114..=114,
        ));
    // axe_edge at 290u (> 250+24 hull = 274u) takes 0 bare!
    s.observe_damage_since(m1, axe_edge).assert_eq(0);

    // Wait out R1, upgrade to R3 + Gleipnir (+60 -> 310u): axe_edge at 290u NOW takes R3 chew ticks (45/tick -> ~33/tick)!
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS, 13.s());
    s.hero(bex)
        .at(ARENA_WEST)
        .learn(Ab::BEX_HOWLING_MASS, 2)
        .item("item_gungir")
        .refresh_hero(true, true);
    s.advance(100.ms());
    let m3 = s.checkpoint();
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).root_self(2.s());
    s.advance(1.37.s());
    s.observe_damage_since(m3, axe_in)
        .by_ability(Ab::BEX_HOWLING_MASS)
        .assert_in(Interval::data(
            "R3 chew aura at 1.37s: 6 ticks of 33",
            198..=198,
        ));
    s.observe_damage_since(m3, axe_edge)
        .by_ability(Ab::BEX_HOWLING_MASS)
        .assert_in(Interval::data(
            "R3 chew aura + Gleipnir reaches 290u: 6 ticks of 33",
            198..=198,
        ));
}

#[test]
fn bex_howling_mass_chew_aura_ticks_at_transform_end() {
    // KV: damage_tick_rate = 0.25s, R1 100 DPS -> 25/tick x (1 - 0.2725 Axe MR) = 18.2 -> 19 per
    // tick. Positive control (same aura): the mid-beat window 0.37s -> 0.87s holds exactly 2 ticks
    // = 38. By +0.87s after the transform ends, live Dota 7029 dealt 4 ticks (t=0/0.25/0.5/0.75s)
    // = 76.
    let (mut s, [bex, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .learn(Ab::BEX_HOWLING_MASS, 1),
        Seat::dire(HeroId::AXE)
            .east(120)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // The window opens before the first beat, which falls on the tick the transform ends.
    let m0 = s.checkpoint();
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).root_self(3.s());
    s.advance(0.37.s());
    let m1 = s.checkpoint();
    s.advance(0.50.s());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::BEX_HOWLING_MASS)
        .assert_eq(38);
    s.observe_damage_since(m0, axe)
        .by_ability(Ab::BEX_HOWLING_MASS)
        .assert_eq(76);
}

#[test]
fn bex_howling_mass_chew_madness_rate_r1_18_vs_r3_22() {
    // R1 (18/s -> 5.56s to 100): at 4.9s = ~88 (<100 false), at 6.0s = 108 (>=100 true).
    // R3 (22/s -> 4.55s to 100): at 4.9s = ~108 (>=100 true!).
    let (mut s, [bex, axe]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 1)], 120);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).root_self(7.s());
    s.advance(4.9.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_false();
    s.advance(1.1.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();

    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS, 8.s());
    s.hero(axe).dispel(true, false);
    s.hero(bex)
        .at(ARENA_WEST)
        .learn(Ab::BEX_HOWLING_MASS, 2)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).root_self(6.s());
    s.advance(4.9.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}

#[test]
fn bex_howling_mass_rolling_physics_inertia_and_phased_passthrough() {
    // Newtonian rolling physics + phased passthrough through Axe at east(200) + inertia reversal!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 3)], 200);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.observe(bex).phased.assert_true();

    // Roll East through Axe at east(200) -> 0.5s, 1.0s, 1.5s checkpoints
    s.hero(bex).move_to(arena_east(2500));
    s.advance(0.5.s());
    s.observe(bex).pos.assert_within(
        arena_east(105),
        Interval::data("Howling Mass 0.5s acceleration ramp", Fixed::ZERO..=fx(45)),
    );
    s.advance(0.5.s());
    s.observe(bex).pos.assert_within(
        arena_east(380),
        Interval::data(
            "Howling Mass 1.0s phased cruise envelope",
            Fixed::ZERO..=fx(50),
        ),
    );
    s.advance(0.5.s());
    s.observe(bex).pos.assert_within(
        arena_east(645),
        Interval::data("Howling Mass 1.5s cruise envelope", Fixed::ZERO..=fx(50)),
    );

    // Issue stop() + 100ms settle before move_to West so `order_taken` sees clean idle->moving!
    s.hero(bex).stop();
    s.advance(100.ms());
    s.hero(bex).move_to(arena_east(-2000));
    s.advance(0.25.s());
    s.observe(bex).pos.assert_within(
        arena_east(750),
        Interval::data("Howling Mass 0.25s inertia overshoot", Fixed::ZERO..=fx(60)),
    );
    s.advance(1.s());
    s.observe(bex).pos.assert_within(
        arena_east(300),
        Interval::data(
            "Howling Mass 1.25s reversal trajectory",
            Fixed::ZERO..=fx(65),
        ),
    );
}

#[test]
fn bex_howling_mass_heavy_engorge_physics() {
    let (mut s, [bex, _axe]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 3)], 150);
    s.hero(bex).move_to(arena_east(2500));
    s.advance(100.ms());
    s.hero(bex).at(ARENA_WEST).stop();
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).cast(Ab::BEX_ENGORGE).until_cast();
    s.hero(bex).move_to(arena_east(2500));
    s.advance(1.5.s());
    s.observe(bex).has_effect(Ef::BEX_ENGORGE).assert_true();
    s.observe(bex).pos.assert_within(
        arena_east(300),
        Interval::data("Heavy Engorge 1.5s roll", Fixed::ZERO..=fx(75)),
    );
    s.advance(1.3.s());
    s.observe(bex).has_effect(Ef::BEX_ENGORGE).assert_false();
    s.observe(bex).pos.assert_outside(ARENA_WEST, fx(600));
}

#[test]
fn bex_howling_mass_tree_destruction_250_radius() {
    // Control (tree intact at east(180) -> Bushwhack stuns Axe), then replant tree at east(180)
    // and cast Howling Mass at ARENA_WEST (180u <= 250u tree_destroy_radius -> tree felled -> Bushwhack does NOT stun!).
    let (mut s, [bex, hw, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .learn(Ab::BEX_HOWLING_MASS, 3),
        Seat::rad(HeroId::HOODWINK)
            .offset(0, -300)
            .level(7)
            .learn(Ab::HOODWINK_BUSHWHACK, 4),
        Seat::dire(HeroId::AXE).east(180).item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Control: tree intact -> Bushwhack stuns Axe!
    s.plant_tree(hw, arena_east(180));
    s.advance(100.ms());
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(180))
        .until_cast();
    s.wait_for_effect(axe, Ef::HOODWINK_BUSHWHACK_TRAP, 1.5.s());
    s.observe(axe).stunned.assert_true();
    s.wait_for_effect_end(axe, Ef::HOODWINK_BUSHWHACK_TRAP, 3.s());

    // Now Howling Mass fells the still-intact tree within 250u -> Bushwhack finds NO tree -> Axe NOT stunned!
    s.hero(hw).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.advance(150.ms());
    s.hero(hw)
        .cast_on(Ab::HOODWINK_BUSHWHACK, arena_east(180))
        .until_cast();
    s.advance(1.s());
    s.observe(axe).stunned.assert_false();
}

#[test]
fn bex_howling_mass_cast_point_cancelled_by_stun() {
    // 1.0s cast point: Magic Missile stun mid-windup cancels Howling Mass with 0 CD spent.
    let (mut s, [bex, vs]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(6)
            .learn(Ab::BEX_HOWLING_MASS, 1),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(350)
            .level(7)
            .learn(Ab::MAGIC_MISSILE, 4),
    ])
    .passive()
    .build();
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS);
    s.advance(100.ms());
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, bex).until_cast();
    s.wait_for_status(bex, dotaoss_proto::StatusFlags::STUNNED, 1.s());
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS)
        .assert_false();
    s.observe(bex)
        .ability(Ab::BEX_HOWLING_MASS)
        .cooldown
        .assert_eq(0.ms());
}

#[test]
fn bex_howling_mass_shard_retaliation_on_barrier_damage() {
    // Shard retaliation: >= 300 barrier damage releases a Cosmic Horror (260 HP at R4 Q).
    // R2 Mass (1200 barrier): 350 Pure -> Horror #0, then 350 Pure -> Horror #1 (check ordinal 1 without destroy)!
    let (mut s, [bex, _axe]) = bex_passive_vs_axe(
        18,
        &[(Ab::BEX_COSMIC_HORRORS, 4), (Ab::BEX_HOWLING_MASS, 2)],
        1200,
    );
    s.hero(bex).shard().item(ItemId::HEART);
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());

    s.hero(bex).damage(350, DamageKind::Pure);
    let h0 = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.observe(h0).alive.assert_true();
    s.observe(h0).max_hp.assert_eq(260);

    s.advance(200.ms());
    s.hero(bex).damage(350, DamageKind::Pure);
    let h1 = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 1);
    s.observe(h1).alive.assert_true();
    s.observe(h1).max_hp.assert_eq(260);
}

#[test]
fn bex_howling_mass_shard_retaliation_does_not_carry_over_excess_damage() {
    // KV (Shard): horror_release_threshold = 300 barrier damage, horror_release_interval = 0.05s.
    // Positive controls: 305 Pure on the R1 600 barrier spawns Horror #0 (260 HP),
    // and a spawned Horror reaches and damages Axe at 700u within 3.0s (validates the Axe-damage
    // proxy below). The next 295 Pure (exactly the remaining barrier, < 300)
    // spawns NO Horror on live Dota 7029.
    let (mut s, [bex, axe]) = bex_passive_vs_axe(
        18,
        &[(Ab::BEX_COSMIC_HORRORS, 4), (Ab::BEX_HOWLING_MASS, 1)],
        700,
    );
    s.hero(bex).shard().item(ItemId::HEART);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).root_self(10.s());

    s.hero(bex).damage(305, DamageKind::Pure);
    let h0 = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.observe(h0).max_hp.assert_eq(260);
    let m0 = s.checkpoint();
    s.advance(3.s());
    s.observe_damage_since(m0, axe).assert_in(Interval::data(
        "Control (proxy validity): Horror #0 reaches and hits Axe within 3.0s, 1..=3 hits x 26..27 (live 54 and 81 in 3 runs)",
        26..=81,
    ));
    s.hero(bex).stun(h0, 10.s());
    s.advance(200.ms());
    s.observe(h0).stunned.assert_true();

    let m = s.checkpoint();
    s.hero(bex).damage(295, DamageKind::Pure);
    s.advance(3.s());
    s.observe_damage_since(m, axe).assert_eq(0);
}

#[test]
fn bex_howling_mass_slow_resistance_diffusal() {
    // Howling Mass KV `slow_resistance = 100`: Diffusal Blade slow does NOT slow rolling movement.
    // Check live Dota 7029 `move_speed` stat sheet vs rolling distance.
    let (mut s, [bex, axe]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 3)], 350);
    s.hero(axe).item("item_diffusal_blade");
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(axe)
        .use_item_on("item_diffusal_blade", bex)
        .until_cast();
    s.advance(200.ms());
    s.observe(bex)
        .move_speed
        .expect_dota_bug(
            "dota-742a-7029-bex-howling-mass-slow-resist-stat",
            "Dota 7.42a build 7029 drops GetIdealSpeed() to 100 under Diffusal during Howling Mass while rolling movement itself stays unslowed",
        )
        .assert_eq(fx(295));
    s.advance(1.5.s());
    s.observe(bex).pos.assert_outside(ARENA_WEST, fx(220));
}

#[test]
fn bex_engorge_r1_swallow_bkb_skip_mana_and_knockback() {
    // R1 Engorge: mana 100, swallows non-BKB Axe (invulnerable + stunned), skips BKB Sven,
    // disgorges after 2.0s with R1 150 raw magical (~110 post-MR) and knockback >120u from origin!
    let (mut s, [bex, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(6)
            .learn(Ab::BEX_HOWLING_MASS, 1),
        Seat::dire(HeroId::AXE)
            .east(160)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .offset(0, 180)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    use_bkb(&mut s, sven);
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).root_self(3.s());
    let m1 = s.checkpoint();
    s.set_mana(bex, 300);
    s.hero(bex).cast(Ab::BEX_ENGORGE).until_cast();
    s.observe(bex).mana.assert_in(Interval::data(
        "Engorge mana 100 (300 -> 200 + 0.3s regen)",
        200..=205,
    ));
    s.observe(bex).has_effect(Ef::BEX_ENGORGE).assert_true();
    s.observe(axe)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_true();
    s.observe(axe).invulnerable.assert_true();
    s.observe(axe).stunned.assert_true();
    s.observe(sven)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_false();
    s.wait_for_effect_end(axe, Ef::BEX_ENGORGE_VICTIM, 3.s());
    s.advance(0.6.s());
    s.observe_damage_since(m1, axe)
        .by_ability(Ab::BEX_ENGORGE)
        .assert_in(Interval::data(
            "R1 Engorge 150 magical vs Axe MR",
            106..=114,
        ));
    s.observe(axe).pos.assert_outside(ARENA_WEST, fx(120));
}

#[test]
fn bex_engorge_l20l_shield_per_hero_and_mass_extension() {
    // L20L TalentSlot::of::<4>(): +350 shield per swallowed enemy hero (creeps excluded).
    // R1 Mass base 600 + 2 heroes * 350 = 1300 barrier (absorbs 1200 Pure -> 0 HP lost!)
    // AND extends Howling Mass by +2.0s (12.5s -> 14.5s: still active at 13.3s!).
    let (mut s, [bex, _axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(20)
            .learn(Ab::BEX_HOWLING_MASS, 1),
        Seat::dire(HeroId::AXE)
            .east(180)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::SVEN)
            .offset(0, 180)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(bex, Team::Dire, offset(ARENA_WEST, -200, 0));
    s.hero(bex).stun(creep, 20.s());
    s.hero(bex).talent(TalentSlot::of::<4>());
    s.advance(100.ms());

    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.advance(0.6.s());
    s.hero(bex).cast(Ab::BEX_ENGORGE).until_cast();
    s.advance(0.2.s());
    let hp2 = s.observe(bex).hp;
    s.hero(bex).damage(600, DamageKind::Pure);
    s.hero(bex).damage(600, DamageKind::Pure);
    s.advance(0.2.s());
    (hp2 - s.observe(bex).hp).assert_in(Interval::data(
        "L20L 600+2*350=1300 barrier absorbs 1200 Pure",
        -2..=2,
    ));
    s.advance(12.3.s());
    s.observe(bex)
        .has_effect(Ef::BEX_HOWLING_MASS)
        .assert_true();
}

#[test]
fn bex_engorge_r3_gleipnir_radius_and_blink_break_distance() {
    // R3 Engorge (300 raw -> ~218 post-MR) + Gleipnir (+60 radius 350 -> 410 swallows Axe at 390u!)
    // + Blink >425u break_distance immediately ejects Axe near pre-blink origin while keeping Engorge on Bex!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 3)], 390);
    s.hero(bex).item("item_blink").item("item_gungir");
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).cast(Ab::BEX_ENGORGE).until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_true();
    let m_ej = s.checkpoint();
    s.hero(bex)
        .use_item_on("item_blink", arena_east(900))
        .until_cast();
    s.advance(0.2.s());
    s.observe(axe)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_false();
    s.observe(bex).has_effect(Ef::BEX_ENGORGE).assert_true();
    s.observe_damage_since(m_ej, axe)
        .by_ability(Ab::BEX_ENGORGE)
        .assert_in(Interval::data(
            "R3 Engorge break_distance eject 300 magic vs Axe MR",
            214..=226,
        ));
    s.observe(axe).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Ejected within knockback radius of pre-blink origin",
            Fixed::ZERO..=fx(350),
        ),
    );
}

#[test]
fn bex_engorge_pauses_active_madness_debuff() {
    let (mut s, [bex, axe]) = bex_passive_vs_axe(
        18,
        &[
            (Ab::BEX_HOWLING_MASS, 3),
            (Ab::BEX_SHRIEK, 4),
            (Ab::BEX_COSMIC_HORRORS, 4),
            (Ab::BEX_ELDRITCH_GRASP, 4),
        ],
        220,
    );
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    s.hero(bex)
        .cast_on(Ab::BEX_ELDRITCH_GRASP, bex)
        .until_cast();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(220))
        .until_cast();
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).move_to(arena_east(220));
    s.hero(bex).cast(Ab::BEX_SHRIEK).until_cast();
    s.wait_for_effect(axe, Ef::BEX_MADNESS_DEBUFF, 4.s());
    s.hero(bex).at(arena_east(220));
    s.hero(bex).cast(Ab::BEX_ENGORGE).until_cast();
    s.observe(axe)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_true();
    s.wait_for_effect_end(axe, Ef::BEX_ENGORGE_VICTIM, 3.s());
    s.advance(1.s());
    s.observe(axe)
        .has_effect(Ef::BEX_MADNESS_DEBUFF)
        .assert_true();
}

#[test]
fn bex_engorge_force_staff_pushes_full_600_with_swallowed_victim() {
    // Verified on live Dota 7029: Force Staff pushes Engorging Bex the full 600u (NOT reduced by
    // `knockback_reduction`), carrying the swallowed victim along without breaking Engorge!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(18, &[(Ab::BEX_HOWLING_MASS, 3)], 160);
    s.hero(bex).item(ItemId::FORCE_STAFF);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bex).move_to(arena_east(500));
    s.advance(100.ms());
    s.hero(bex).at(ARENA_WEST).stop();
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex).cast(Ab::BEX_ENGORGE).until_cast();
    s.hero(bex).root_self(1.5.s());
    s.hero(bex).at(ARENA_WEST);
    s.hero(bex)
        .use_item_on(ItemId::FORCE_STAFF, bex)
        .until_cast();
    s.advance(0.6.s());
    s.observe(bex).pos.assert_outside(ARENA_WEST, fx(550));
    s.observe(axe)
        .has_effect(Ef::BEX_ENGORGE_VICTIM)
        .assert_true();
}

#[test]
fn bex_howling_mass_without_an_order_comes_to_rest() {
    let (mut s, [bex, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .learn(Ab::BEX_HOWLING_MASS, 3),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.advance(12.s());
    s.observe(bex).phased.assert_true();
    s.observe(axe).alive.assert_true();
    s.observe(bex).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "the 500 units it swings about, live 487..=506 in 3 runs",
            fx(0)..=fx(520),
        ),
    );
}

#[test]
fn bex_howling_mass_blink_resets_idle_anchor_forward() {
    let (mut s, [bex, _axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(18)
            .learn(Ab::BEX_HOWLING_MASS, 3)
            .item("item_blink"),
        Seat::dire(HeroId::AXE).east(3000),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.hero(bex)
        .use_item_on("item_blink", arena_east(1150))
        .until_cast();
    s.hero(bex).stop();
    s.advance(6.s());
    s.observe(bex).pos.assert_within(
        arena_east(1650),
        Interval::data(
            "Howling Mass settles ~500u forward of Blink landing instead of dragging back",
            fx(0)..=fx(150),
        ),
    );
}

#[test]
#[ignore = "pv3 RED: The turn of a cast steers the Howling Mass aside"]
fn howling_mass_rolls_straight_on_while_bex_channels_a_teleport() {
    let (mut s, [bex]) = TestServer::arena([Seat::rad(HeroId::BEX)
        .level(20)
        .learn(Ab::BEX_HOWLING_MASS, 3)
        .facing(arena_east(2000))])
    .passive()
    .build();
    s.hero(bex).refresh_hero(true, true);
    s.advance(200.ms());
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    s.advance(200.ms());
    s.hero(bex)
        .use_item_on("item_tpscroll", fountain(Team::Radiant));
    s.advance(1.5.s());
    s.observe(bex).pos.assert_within(
        arena_east(418),
        Interval::data(
            "the 418 units it rolls by then",
            Fixed::ZERO..=Fixed::from_int(120),
        ),
    );
}

/// Bex as the Howling Mass, done changing, with nothing in her way.
fn rolling_bex() -> (TestServer, SeatHandle) {
    let (mut s, [bex]) = TestServer::arena([Seat::rad(HeroId::BEX)
        .level(20)
        .learn(Ab::BEX_HOWLING_MASS, 3)
        .facing(arena_east(2000))])
    .passive()
    .build();
    s.hero(bex).refresh_hero(true, true);
    s.advance(200.ms());
    s.hero(bex).cast(Ab::BEX_HOWLING_MASS).until_cast();
    s.wait_for_effect_end(bex, Ef::BEX_HOWLING_MASS_TRANSFORM, 1.5.s());
    (s, bex)
}

/// Dota: stopped at 531 on its way, it is at 560, 544, 505, 553 after two seconds and more.
#[test]
#[ignore = "pv3 RED: the Howling Mass rolls 500 on from where a Stop catches it (live it sways about the spot, 13 to 48 away)"]
fn howling_mass_rests_where_a_stop_catches_it() {
    let (mut s, bex) = rolling_bex();
    s.hero(bex).move_to(arena_east(1600));
    s.advance(1.3.s());
    let caught = s.view(bex).pos;
    s.hero(bex).stop();
    s.advance(5.s());
    s.observe(bex).pos.assert_within(
        caught,
        Interval::data("where the Stop caught it", fx(0)..=fx(60)),
    );
}
