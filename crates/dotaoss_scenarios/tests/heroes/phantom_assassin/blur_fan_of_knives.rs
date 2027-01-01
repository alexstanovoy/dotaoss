//! Phantom Assassin Blur (innate + Shard) and Fan of Knives (Scepter) scenarios (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east, arena_offset,
};

#[test]
fn phantom_assassin_blur_ms_scaling_disjoint_vanish_buffer_and_break_triggers() {
    // Build 7029 Blur (Innate):
    //   mana = 40, CD = 45s (35s with Shard), duration = 20s, radius = 600, fade = 0.8s, undispellable.
    //   active_movespeed_bonus = 12% + 0.4% * hero_level (L1: +12.4% -> 348.44, L10: +16% -> 359.6, L30: +24% -> 384.4).
    //   Disjoints projectiles on cast; Stifling Dagger, Fan of Knives, and lane creep attacks do NOT
    //   break Blur; attacking an enemy hero breaks Blur immediately; enemy hero entering 600u starts 0.8s vanish buffer.
    let (mut s, [pa, vs]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(1)
            .learn(Ab::STIFLING_DAGGER, 1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(900)
            .level(6)
            .learn(Ab::MAGIC_MISSILE, 1)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. L1 Blur +12.4% MS (310 * 1.124 = 348.44), 45s CD, undispellable.
    s.hero(pa).cast(Ab::BLUR).until_effect(pa, Ef::BLUR_ACTIVE);
    s.observe(pa)
        .move_speed
        .assert_ratio(34_844, 100, "L1 Blur 310 * 1.124 = 348.44");
    s.observe(pa)
        .ability(Ab::BLUR)
        .cooldown
        .assert_in(Interval::data("Blur base 45s CD", 44.5.s()..=45.0.s()));
    s.hero(pa).dispel(false, true);
    s.observe(pa).has_effect(Ef::BLUR_ACTIVE).assert_true();

    // 2. Stifling Dagger, Scepter Fan of Knives, and enemy lane creep attack do NOT break Blur.
    s.hero(pa).scepter();
    s.hero(pa).cast_on(Ab::STIFLING_DAGGER, vs).until_cast();
    s.observe(pa).has_effect(Ef::BLUR_ACTIVE).assert_true();
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    s.observe(pa).has_effect(Ef::BLUR_ACTIVE).assert_true();
    let creep = s.spawn_demo_melee_creep(vs, Team::Dire, arena_offset(100, 120));
    s.unit(creep).hold();
    s.hero(pa).attack(creep).until_hit_on(creep);
    s.hero(pa).stop();
    s.observe(pa).has_effect(Ef::BLUR_ACTIVE).assert_true();

    // 3. L10 (+16% -> 359.6) & L30 (+24% -> 384.4) MS scaling + Shard 35s CD + disjoint Magic Missile.
    s.hero(pa).level(10).shard().refresh_hero(true, true);
    s.hero(vs).at(arena_east(400)).stop();
    s.wait_effect_end(pa, Ef::BLUR_ACTIVE);
    s.hero(vs).at(arena_east(900)).stop();
    s.hero(pa).cast(Ab::BLUR).until_effect(pa, Ef::BLUR_ACTIVE);
    s.observe(pa)
        .move_speed
        .assert_ratio(3596, 10, "L10 Blur 310 * 1.16 = 359.6");
    s.observe(pa)
        .ability(Ab::BLUR)
        .cooldown
        .assert_in(Interval::data("Shard Blur 35s CD", 34.5.s()..=35.0.s()));

    // Enemy enters 600u -> 0.8s vanish buffer: still active at 0.4s, ends by 1.0s!
    s.hero(vs).at(arena_east(400)).stop();
    s.advance(400.ms());
    s.observe(pa).has_effect(Ef::BLUR_ACTIVE).assert_true();
    s.advance(600.ms());
    s.observe(pa).has_effect(Ef::BLUR_ACTIVE).assert_false();

    // Disjoint Magic Missile + L30 +24% MS (384.4).
    s.hero(vs).at(arena_east(850)).stop();
    s.hero(pa).level(30).refresh_hero(true, true);
    let m_disj = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, pa).until_cast();
    s.hero(pa).cast(Ab::BLUR).until_effect(pa, Ef::BLUR_ACTIVE);
    s.observe(pa)
        .move_speed
        .assert_ratio(3844, 10, "L30 Blur 310 * 1.24 = 384.4");
    s.advance(1.0.s());
    s.observe_damage_since(m_disj, pa)
        .by_ability(Ab::MAGIC_MISSILE)
        .assert_eq(0);
    s.observe(pa).stunned.assert_false();
}

#[test]
fn phantom_assassin_blur_persists_through_vanish_buffer_when_attacking_enemy_hero() {
    // Live Dota 7029: attacking an enemy hero does NOT immediately strip `modifier_phantom_assassin_blur_active`;
    // Blur persists for the full 0.8s vanish buffer after enemy hero proximity triggers fade.
    let (mut s, [pa, vs]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(12)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(900)
            .level(1)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(pa).cast(Ab::BLUR).until_effect(pa, Ef::BLUR_ACTIVE);
    // Positive control: Blur is active before moving enemy hero into 120u and attacking.
    s.observe(pa).has_effect(Ef::BLUR_ACTIVE).assert_true();

    s.hero(vs).at(arena_east(120)).stop();
    let m_hit = s.checkpoint();
    s.hero(pa).attack(vs).until_hit_on(vs);
    s.hero(pa).stop();
    // Positive control: melee attack landed on enemy hero.
    s.observe_damage_since(m_hit, vs)
        .by_attack()
        .assert_in(Interval::data("L12 PA melee attack hits L1 VS", 55..=105));
    // Live Dota 7029: Blur stays active during the 0.8s vanish buffer even after hitting an enemy hero!
    s.observe(pa).has_effect(Ef::BLUR_ACTIVE).assert_true();
    // And ends once the 0.8s vanish buffer finishes.
    s.advance(900.ms());
    s.observe(pa).has_effect(Ef::BLUR_ACTIVE).assert_false();
}

#[test]
fn phantom_assassin_blur_shard_kill_cooldown_refund_matrix_and_break() {
    // Build 7029 Blur Shard: killing an enemy hero refunds 60% of MAX cooldown on PA's abilities
    // (Dagger 6s -> -3.6s, Blur 35s -> -21s, Fan of Knives 14s -> -8.4s).
    // Does NOT trigger without Shard (including Scepter-only); DOES trigger even while Broken.
    let (mut s, [pa, foe1, foe2]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(12)
            .learn(Ab::STIFLING_DAGGER, 4)
            .items(["item_ultimate_scepter", "item_dagon_5"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(300, 180)
            .level(1)
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Scepter-only (no Shard): hero kill does NOT refund cooldowns.
    s.hero(pa).cast_on(Ab::STIFLING_DAGGER, foe1).until_cast();
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    s.hero(foe1).set_vitals(Some(10), None);
    s.hero(pa).use_item_on("item_dagon_5", foe1).until_cast();
    s.advance(200.ms());
    s.observe(pa)
        .ability(Ab::STIFLING_DAGGER)
        .cooldown
        .assert_in(Interval::data(
            "No refund without Shard (~5.4s left)",
            4.8.s()..=6.0.s(),
        ));
    s.observe(pa)
        .ability(Ab::FAN_OF_KNIVES)
        .cooldown
        .assert_in(Interval::data(
            "No refund without Shard (~13.5s left)",
            12.8.s()..=14.0.s(),
        ));

    // 2. With Shard (even while Broken!): hero kill refunds 60% of MAX CD on Dagger, Blur, Fan of Knives.
    s.hero(pa).shard().refresh_hero(true, true);
    s.hero(pa).cast(Ab::BLUR).until_cast();
    s.hero(pa).cast_on(Ab::STIFLING_DAGGER, foe2).until_cast();
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    s.break_passives(pa, 4.s());
    // The Dagger and the knives land before foe2 is brought to where Dagon alone kills it.
    s.advance(300.ms());
    s.hero(foe2).set_vitals(Some(10), None);
    s.hero(pa).use_item_on("item_dagon_5", foe2).until_cast();
    s.advance(200.ms());
    // 6.0 - 3.6 = 2.4s (minus ~0.5s elapsed -> ~1.6..=2.4s)
    s.observe(pa)
        .ability(Ab::STIFLING_DAGGER)
        .cooldown
        .assert_in(Interval::data(
            "Shard 60% refund on 6s Dagger (~2.0s)",
            1.2.s()..=2.5.s(),
        ));
    // 14.0 - 8.4 = 5.6s
    s.observe(pa)
        .ability(Ab::FAN_OF_KNIVES)
        .cooldown
        .assert_in(Interval::data(
            "Shard 60% refund on 14s FoK (~5.4s)",
            4.6.s()..=5.8.s(),
        ));
    // 35.0 - 21.0 = 14.0s
    s.observe(pa)
        .ability(Ab::BLUR)
        .cooldown
        .assert_in(Interval::data(
            "Shard 60% refund on 35s Blur (~13.2s)",
            12.2.s()..=14.2.s(),
        ));
}

#[test]
fn phantom_assassin_blur_shard_refund_triggers_on_aegis_kill() {
    // Live Dota 7029: killing an enemy hero carrying Aegis ALSO triggers PA's Blur Shard 60%
    // max-CD refund (Dagger 6s -> ~2.4s, Fan of Knives 14s -> ~5.6s, Blur 35s -> ~14.0s).
    let (mut s, [pa, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(12)
            .learn(Ab::STIFLING_DAGGER, 4)
            .shard()
            .items(["item_ultimate_scepter", "item_dagon_5"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(1)
            .item(ItemId::AEGIS)
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(pa).cast(Ab::BLUR).until_cast();
    s.hero(pa).cast_on(Ab::STIFLING_DAGGER, foe).until_cast();
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    s.hero(foe).set_vitals(Some(10), None);
    s.hero(pa).use_item_on("item_dagon_5", foe).until_cast();
    s.advance(200.ms());
    // Positive control: foe died into Aegis reincarnation.
    s.observe(foe).alive.assert_false();
    // 60% max-CD refund applied on Aegis kill!
    s.observe(pa)
        .ability(Ab::STIFLING_DAGGER)
        .cooldown
        .assert_in(Interval::data(
            "Shard 60% refund on Aegis kill (Dagger ~2.0s)",
            1.2.s()..=2.6.s(),
        ));
    s.observe(pa)
        .ability(Ab::FAN_OF_KNIVES)
        .cooldown
        .assert_in(Interval::data(
            "Shard 60% refund on Aegis kill (FoK ~5.4s)",
            4.6.s()..=5.8.s(),
        ));
    s.observe(pa)
        .ability(Ab::BLUR)
        .cooldown
        .assert_in(Interval::data(
            "Shard 60% refund on Aegis kill (Blur ~13.2s)",
            12.2.s()..=14.2.s(),
        ));
}

#[test]
fn phantom_assassin_fan_of_knives_scepter_damage_armor_kaya_bkb_ethereal_dispel_and_backpack() {
    // Build 7029 Fan of Knives (Scepter-only):
    //   mana = 80, CD = 14s, radius = 550, ring speed = 1000 u/s, 30% max HP Physical burst + 4.0s Break.
    //   - Reduced by armor (810 HP Lion: 3 armor -> 206; 23 armor -> 103); amplified by Kaya +6% (219 / 109).
    //   - Pierces BKB (deals damage + 4s Break); vs Ethereal: 0 phys dmg, Break STILL applies.
    //   - Undispellable (Basic & Strong dispel fail); NO DoT, NO heal reduction (Mekansm = 250).
    //   - Backpacking Scepter mid-ring still allows the expanding ring to hit.
    let (mut s, [pa, l_base, l_arm, l_eth]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(15)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(480)
            .level(1)
            .items([
                "item_vitality_booster",
                "item_black_king_bar",
                "item_mekansm",
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(200, 140)
            .level(1)
            .items(["item_vitality_booster", "item_platemail", "item_platemail"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(200, -140)
            .level(1)
            .items(["item_vitality_booster", "item_ghost"])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Scepter-only grant check.
    s.observe(pa).ability(Ab::FAN_OF_KNIVES).level.assert_eq(0);
    s.hero(pa).item("item_ultimate_scepter");
    s.observe(pa).ability(Ab::FAN_OF_KNIVES).level.assert_eq(1);

    // 1. Expanding ring travel timeline (0 dmg at cast on 480u target) + Scepter backpack mid-flight!
    //    Also BKB on l_base (+10 STR -> 1010 HP -> 303 * 0.8475 = 257 dmg), 23 armor on l_arm (810 -> 103),
    //    Ethereal on l_eth (0 phys dmg, Break still applies).
    s.hero(l_base).use_item("item_black_king_bar").until_cast();
    s.hero(l_eth).use_item("item_ghost").until_cast();
    let m1 = s.checkpoint();
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    // Ring takes 480/1000 = 0.48s to reach l_base -> still 0 damage right on cast!
    s.observe_damage_since(m1, l_base).assert_eq(0);
    s.hero(pa).backpack("item_ultimate_scepter", 0);
    s.wait_effect(l_base, Ef::FAN_OF_KNIVES);
    s.observe(l_base).broken.assert_true();
    s.observe(l_arm).broken.assert_true();
    s.observe(l_eth).broken.assert_true();
    // 1010 max HP (560 + 250 Vitality + 200 BKB) * 30% = 303 raw; Mekansm gives +5 armor (8.0 total -> 1/1.48 = 0.6757 -> 205 dmg).
    s.observe_damage_since(m1, l_base)
        .by_ability(Ab::FAN_OF_KNIVES)
        .assert_in(Interval::data(
            "1010 max HP * 30% * 0.6757 (8.0 armor w/ Mekansm) = 205",
            202..=208,
        ));
    s.observe_damage_since(m1, l_arm)
        .by_ability(Ab::FAN_OF_KNIVES)
        .assert_in(Interval::data(
            "810 max HP * 30% * 0.4202 (23 armor) = 102",
            100..=105,
        ));
    s.observe_damage_since(m1, l_eth).assert_eq(0);

    // Neither Basic nor Strong dispel removes Fan of Knives Break; NO DoT over 1.2s; Mekansm heals full 250.
    s.hero(l_arm).dispel(true, false);
    s.observe(l_arm).broken.assert_true();
    let m_dot = s.checkpoint();
    s.advance(1.2.s());
    s.observe_damage_since(m_dot, l_arm).assert_eq(0);
    s.hero(l_base).set_vitals(Some(400), None);
    let hp_pre_mek = s.observe(l_base).hp;
    s.hero(l_base).use_item("item_mekansm").until_cast();
    (s.observe(l_base).hp - hp_pre_mek).assert_in(Interval::data(
        "Mekansm heals full 250 under Fan of Knives (no heal reduction)",
        248..=255,
    ));

    // Break timeline: 4.0s total (already 1.2s elapsed -> still broken at +2.4s, gone at +3.2s).
    s.advance(2.3.s());
    s.observe(l_arm).broken.assert_true();
    s.advance(0.8.s());
    s.observe(l_arm).broken.assert_false();

    // 2. Unbackpack Scepter + Kaya (+6% spell amp): 810 * 30% * 1.06 * 0.4202 = 108..=109 on l_arm.
    s.hero(pa)
        .unbackpack("item_ultimate_scepter", 0)
        .item(ItemId::KAYA)
        .refresh_hero(true, true);
    s.advance(6.5.s()); // wait out 6s backpack mute
    let m2 = s.checkpoint();
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    s.wait_effect(l_arm, Ef::FAN_OF_KNIVES);
    s.observe_damage_since(m2, l_arm)
        .by_ability(Ab::FAN_OF_KNIVES)
        .assert_in(Interval::data(
            "Kaya +6% Fan of Knives vs 23 armor = 108.2",
            107..=111,
        ));
}

#[test]
fn phantom_assassin_fan_of_knives_radius_includes_target_hull_and_gleipnir_aoe() {
    // Build 7029 Fan of Knives radius = 550 (affected_by_aoe_increase = 1 -> 610 with Gleipnir),
    // including target collision hull (+24u -> 574u bare, 634u with Gleipnir):
    // 540u HIT bare, 560u HIT bare (<= 574u), 590u MISSED bare (> 574u), 590u HIT with Gleipnir.
    let (mut s, [pa, l_540, l_560, l_590]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN)
            .level(15)
            .scepter()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(540, 0)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(550, 105)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .offset(580, -108)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    s.advance(900.ms());
    s.observe(l_540).broken.assert_true();
    s.observe(l_560).broken.assert_true();
    s.observe(l_590).broken.assert_false();

    s.advance(3.6.s());
    s.hero(pa).item("item_gungir").refresh_hero(true, true);
    s.hero(pa).cast(Ab::FAN_OF_KNIVES).until_cast();
    s.advance(900.ms());
    s.observe(l_590).broken.assert_true();
}

/// Warlock's golem, out of its fall, held `east` of the arena's west end.
fn golem_at(s: &mut TestServer, warlock: SeatHandle, east: i32) -> UnitHandle {
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(500))
        .until_cast();
    s.advance(1500.ms());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).at(arena_east(east)).hold();
    s.advance(1500.ms());
    golem
}

/// Blur ends by an attack on Roshan or by coming near a hero or tower, not by an attack on `target`.
fn assert_blur_outlasts_an_attack_on(s: &mut TestServer, assassin: SeatHandle, target: UnitHandle) {
    s.hero(assassin).cast(Ab::BLUR).until_cast();
    s.advance(1200.ms());
    let mark = s.checkpoint();
    s.hero(assassin).attack(target);
    s.advance(800.ms());
    s.observe_damage_since(mark, target).assert_gt(0);
    s.observe(assassin)
        .has_effect(Ef::BLUR_ACTIVE)
        .assert_true();
    s.observe(assassin).invisible.assert_true();
}

#[test]
#[ignore = "pv3 RED: an attack on an illusion ends Blur"]
fn blur_outlasts_an_attack_on_an_illusion() {
    let (mut s, [assassin, lion]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN).level(20),
        Seat::dire(HeroId::LION)
            .east(1500)
            .level(20)
            .item("item_manta"),
    ])
    .passive()
    .build();
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let (struck, other) = (s.illusion(lion, 0), s.illusion(lion, 1));
    s.unit(other).at(arena_east(1500)).hold();
    s.unit(struck).at(arena_east(130)).hold();
    assert_blur_outlasts_an_attack_on(&mut s, assassin, struck);
}

#[test]
#[ignore = "pv3 RED: an attack on a golem ends Blur"]
fn blur_outlasts_an_attack_on_a_golem() {
    let (mut s, [assassin, warlock]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN).level(20),
        Seat::dire(HeroId::WARLOCK)
            .east(1500)
            .level(20)
            .learn(Ab::CHAOTIC_OFFERING, 3),
    ])
    .passive()
    .build();
    let golem = golem_at(&mut s, warlock, 170);
    s.unit(golem).disarm_self(20.s());
    assert_blur_outlasts_an_attack_on(&mut s, assassin, golem);
}

/// The 600 units of Blur reach to the body of an enemy hero: one whose center is 615 away ends it.
#[test]
#[ignore = "pv3 RED: Blur measures to the center of an enemy hero"]
fn blur_ends_when_the_body_of_an_enemy_hero_comes_within_600_units() {
    let (mut s, [assassin, foe]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN).level(20),
        Seat::dire(HeroId::PUDGE).east(1200).level(20),
    ])
    .passive()
    .build();
    s.hero(assassin).cast(Ab::BLUR).until_cast();
    s.advance(500.ms());
    s.observe(assassin)
        .has_effect(Ef::BLUR_ACTIVE)
        .assert_true();
    s.hero(foe).at(arena_east(615));
    s.advance(1500.ms());
    s.observe(assassin)
        .has_effect(Ef::BLUR_ACTIVE)
        .assert_false();
}

fn bear_at(s: &mut TestServer, druid: SeatHandle, east: i32) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(east)).hold();
    bear
}

/// Live: a Spirit Bear 400 away ends Blur; a golem or a Manta image does not.
#[test]
#[ignore = "pv3 RED: a Spirit Bear's nearness ends Blur (dotaoss passes it by)"]
fn blur_ends_as_a_spirit_bear_comes_near() {
    let (mut s, [assassin, druid]) = TestServer::arena([
        Seat::rad(HeroId::PHANTOM_ASSASSIN).level(20),
        Seat::dire(HeroId::LONE_DRUID).east(1400).level(10),
    ])
    .passive()
    .build();
    let bear = bear_at(&mut s, druid, 1400);
    s.hero(assassin).cast(Ab::BLUR).until_cast();
    s.advance(1000.ms());
    s.observe(assassin)
        .has_effect(Ef::BLUR_ACTIVE)
        .assert_true();
    s.unit(bear).at(arena_east(400)).hold();
    s.advance(1500.ms());
    s.observe(assassin)
        .has_effect(Ef::BLUR_ACTIVE)
        .assert_false();
}
