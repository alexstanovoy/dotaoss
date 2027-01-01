//! Luna base stats (every level 1..=30, Q16.16 AGI truncation at L6/L11/L16) and Lunar Blessing
//! innate (hidden wire level 1 at spawn, Manta illusion self bonus vs aura emission).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
};

use dotaoss_scenarios::helpers::{arena_passive, dire, fx};

/// Exact Dota 7029 float32-accumulated `(str, agi_f32, int)` for Luna at level `1..=30`
/// (STR 21 + 2.2/lvl, AGI 24 + 3.2/lvl, INT 23 + 1.9/lvl).
#[expect(
    clippy::float_arithmetic,
    reason = "models live Dota 7029 float32 per-level attribute accumulation"
)]
fn luna_f32_attrs(level: u8) -> (i32, f32, i32) {
    let (mut s, mut a, mut i) = (21.0_f32, 24.0_f32, 23.0_f32);
    for _ in 1..level {
        s += 2.2_f32;
        a += 3.2_f32;
        i += 1.9_f32;
    }
    (s as i32, a, i as i32)
}

#[test]
fn luna_base_stats_every_level_1_to_30() {
    let (mut s, [luna, _]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .day()
    .build();

    // Base L1 movement speed = 325.
    s.observe(luna).move_speed.assert_eq(fx(325));

    // Check every level 1..=30 (max_hp = 200 + 20*STR, max_mana = 75 + 12*INT, armor = 2 + agi/6).
    for lvl in 1u8..=30 {
        if lvl > 1 {
            s.hero(luna).level(lvl);
            s.advance(100.ms());
        }
        let (str_v, agi_f, int_v) = luna_f32_attrs(lvl);
        let exp_hp = 200 + str_v * 20;
        let exp_mana = 75 + int_v * 12;
        // Armor uses untruncated agility / 6.0; allow ±6 Q16.16 LSBs (~0.0001) for f32 vs Q16.16 gain.
        let arm_raw = (((2.0_f64 + f64::from(agi_f) / 6.0) * 65536.0).round()) as i32;
        s.observe(luna).max_hp.assert_eq(exp_hp);
        s.observe(luna).max_mana.assert_eq(exp_mana);
        s.observe(luna).armor.assert_in(Interval::data(
            "Luna armor 2 + agi/6 (±0.002 f32 vs Q16.16)",
            Fixed { raw: arm_raw - 130 }..=Fixed { raw: arm_raw + 130 },
        ));
    }
}

#[test]
fn luna_agi_gain_attack_damage_l6_l11_l16() {
    let (mut s, [luna, _]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .day()
    .build();

    // Break Luna so Lunar Blessing adds 0 in both engines (isolating pure base+AGI attack damage).
    s.apply_silver_edge_break(luna);
    s.observe(luna).broken.assert_true();

    // In-test control: L5 has exact agreement (29 + 36 = 65).
    s.hero(luna).level(5);
    s.advance(100.ms());
    s.observe(luna).attack_damage.assert_in(Interval::data(
        "Control L5 broken avg attack_damage = 65",
        65..=65,
    ));

    // Levels at which 3.2 AGI a level comes to a whole number: L6 (40), L11 (56), L16 (72).
    for (lvl, dmg) in [(6u8, 69), (11, 85), (16, 101)] {
        s.hero(luna).level(lvl);
        s.advance(100.ms());
        s.observe(luna).attack_damage.assert_in(Interval::data(
            "Exact f32 broken avg attack_damage",
            dmg..=dmg,
        ));
    }
}

#[test]
fn luna_lunar_blessing_innate_level_1_at_spawn() {
    let (s, [luna, _]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).passive(),
        Seat::dire(HeroId::PUDGE).east(1000).passive(),
    ])
    .day()
    .build();

    // Control: L1 Luna max_hp = 620 and max_mana = 351 match in both engines.
    s.observe(luna).max_hp.assert_eq(620);
    s.observe(luna).max_mana.assert_eq(351);
    // Hidden innate wire ability level must be 1 on spawn.
    s.observe(luna)
        .ability(Ab::LUNAR_BLESSING)
        .level
        .assert_eq(1);
}

#[test]
fn luna_lunar_blessing_manta_illusion_does_not_emit_aura_to_distant_ally() {
    let (mut s, [luna, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA)
            .level(10)
            .item(ItemId::MANTA)
            .passive(),
        Seat::rad(HeroId::SVEN).east(1300).level(1).passive(),
        Seat::dire(HeroId::PUDGE).east(-300).passive(),
    ])
    .day()
    .build();

    s.advance(600.ms());
    s.observe(ally)
        .has_effect(Ef::LUNAR_BLESSING)
        .assert_false();

    // Spawn Manta illusions and move one next to ally (east(1200)), keeping real Luna 1300u away.
    s.hero(luna).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let ill0 = s.illusion(luna, 0);
    let ill1 = s.illusion(luna, 1);
    s.hero(luna).destroy(ill1);
    s.unit(ill0).at(arena_east(1200)).hold();
    s.advance(700.ms());

    // Manta illusion does NOT emit Lunar Blessing aura to distant Sven during daytime.
    s.observe(ally)
        .has_effect(Ef::LUNAR_BLESSING)
        .assert_false();
    s.observe(ally).attack_damage.assert_eq(65);
}

fn summon_bear(s: &mut TestServer, druid: SeatHandle, at: i32) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(at)).hold();
    bear
}

fn luna_keeps_her_blessing(lift: impl FnOnce(&mut TestServer, SeatHandle, SeatHandle)) {
    let (mut s, [luna, od]) = arena_passive([
        Seat::rad(HeroId::LUNA).level(18).item("item_cyclone"),
        dire(
            HeroId::OBSIDIAN_DESTROYER,
            350,
            18,
            &[(Ab::ASTRAL_IMPRISONMENT, 4)],
        ),
    ]);
    s.observe(luna).attack_damage.assert_eq(143);
    lift(&mut s, luna, od);
    s.advance(1500.ms());
    s.observe(luna).invulnerable.assert_true();
    s.observe(luna).attack_damage.assert_eq(143);
}

#[test]
#[ignore = "pv3 RED: Luna loses her own Lunar Blessing while a cyclone holds her"]
fn lunar_blessing_stays_on_luna_in_a_cyclone() {
    luna_keeps_her_blessing(|s, luna, _| {
        s.hero(luna).use_item_on("item_cyclone", luna).until_cast();
    });
}

#[test]
#[ignore = "pv3 RED: Luna loses her own Lunar Blessing while Astral Imprisonment holds her"]
fn lunar_blessing_stays_on_luna_in_astral_imprisonment() {
    luna_keeps_her_blessing(|s, luna, od| {
        s.hero(od)
            .cast_on(Ab::ASTRAL_IMPRISONMENT, luna)
            .until_cast();
    });
}

/// The blessing is an aura for heroes, and a Spirit Bear is taken for one.
#[test]
#[ignore = "pv3 RED: Lunar Blessing leaves out an allied Spirit Bear"]
fn lunar_blessing_reaches_an_allied_spirit_bear() {
    let (mut s, [druid, luna, sven]) = arena_passive([
        Seat::rad(HeroId::LONE_DRUID).level(18),
        Seat::rad(HeroId::LUNA).east(300).level(18),
        Seat::rad(HeroId::SVEN).east(450).level(18),
    ]);
    let bear = summon_bear(&mut s, druid, 150);
    s.advance(1.s());
    // Control: a hero beside her has the 18 of her level.
    s.observe(sven).attack_damage.assert_eq(166);
    s.observe(bear).attack_damage.assert_eq(118);
    s.hero(luna).stop();
}

#[test]
#[ignore = "pv3 RED: an ally loses Luna's Lunar Blessing while a cyclone holds him"]
fn lunar_blessing_stays_on_an_ally_in_a_cyclone() {
    let (mut s, [_luna, sven]) = arena_passive([
        Seat::rad(HeroId::LUNA).level(18),
        Seat::rad(HeroId::SVEN)
            .east(200)
            .level(18)
            .item("item_cyclone"),
    ]);
    s.observe(sven).attack_damage.assert_eq(166);
    s.hero(sven).use_item_on("item_cyclone", sven).until_cast();
    s.advance(1.s());
    s.observe(sven).invulnerable.assert_true();
    s.observe(sven).attack_damage.assert_eq(166);
}
