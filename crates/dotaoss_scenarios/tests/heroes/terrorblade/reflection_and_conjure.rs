//! Reflection (`terrorblade_reflection`) & Conjure Image (`terrorblade_conjure_image`):
//! ranks 1–4 slow/mana/CD/damage, L10L +1s Reflection duration, Gleipnir AoE widening,
//! Basic dispel, BKB dormancy, Spirit Bear, multi-caster Reflection, Conjure Image 250%
//! incoming damage, L10R -2s CD, L20R +8s duration, enemy-illusion exclusion, and the 10-illusion cap.

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{fx, tb_passive_vs_pudge};

#[test]
fn reflection_ranks_1_to_4_slow_damage_mana_cd_l10l_gleipnir_and_basic_dispel() {
    // KV 7029 `terrorblade_reflection`:
    //   mana: 60/65/70/75, CD: 23/20/17/14s, radius: 400 (+75 Gleipnir -> 475)
    //   move_slow & attack_slow: 15/20/25/30%, duration: 5s (+1s L10L `special_bonus_unique_terrorblade_2` -> 6s)
    //   Basic dispellable!
    let (mut s, [tb, pudge]) = tb_passive_vs_pudge(10, &[(Ab::REFLECTION, 1)], 350);
    s.advance(100.ms());

    // R1: 60 mana (471 -> 411), 23s CD, -15% MS slow on Pudge (280 * 0.85 = 238)!
    s.observe(tb).max_mana.assert_eq(471);
    let m_r1 = s.checkpoint();
    s.hero(tb)
        .cast_on(Ab::REFLECTION, arena_east(350))
        .until_cast();
    s.observe(tb).mana.assert_in(Interval::data(
        "R1 Reflection mana 471 - 60 = 411 (+regen)",
        411..=415,
    ));
    s.observe(tb)
        .ability(Ab::REFLECTION)
        .cooldown
        .assert_in(Interval::data("R1 Reflection 23s CD", 22.5.s()..=23.0.s()));
    s.advance(100.ms());
    s.observe(pudge)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_true();
    s.observe(pudge).move_speed.assert_eq(fx(238));
    // Reflection illusion attacks Pudge during the 5s window!
    s.advance(2.5.s());
    s.observe_damage_since(m_r1, pudge)
        .by_attack()
        .assert_in(Interval::data(
            "R1 Reflection illusion damages Pudge",
            10..=180,
        ));

    // Basic dispel removes REFLECTION_SLOW cleanly & restores Pudge's 280 MS!
    s.dispel(pudge, false, false);
    s.advance(100.ms());
    s.observe(pudge)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_false();
    s.observe(pudge).move_speed.assert_eq(fx(280));
    // After dispel, illusion is despawned -> 0 further attack damage!
    let m_after_dispel = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m_after_dispel, pudge)
        .by_attack()
        .assert_eq(0);

    // R4: 75 mana, 14s CD, -30% slow (280 * 0.70 = 196), expires at 5.0s!
    s.hero(tb).learn(Ab::REFLECTION, 3).refresh_hero(true, true);
    s.hero(tb)
        .cast_on(Ab::REFLECTION, arena_east(350))
        .until_cast();
    s.observe(tb).mana.assert_in(Interval::data(
        "R4 Reflection mana 471 - 75 = 396 (+regen)",
        396..=400,
    ));
    s.observe(tb)
        .ability(Ab::REFLECTION)
        .cooldown
        .assert_in(Interval::data("R4 Reflection 14s CD", 13.5.s()..=14.0.s()));
    s.advance(100.ms());
    s.observe(pudge).move_speed.assert_eq(fx(196));
    s.advance(5.2.s());
    s.observe(pudge)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_false();

    // L10L (`special_bonus_unique_terrorblade_2`, +1s -> 6s duration) + Gleipnir AoE (400 -> 475):
    // Target at east(455) when cast at ARENA_WEST (455u > 400+24=424u): missed bare, hit with Gleipnir!
    s.hero(pudge).at(arena_east(455)).hold();
    s.hero(tb)
        .talent("special_bonus_unique_terrorblade_2")
        .refresh_hero(true, true);
    s.hero(tb).cast_on(Ab::REFLECTION, ARENA_WEST).until_cast();
    s.advance(150.ms());
    s.observe(pudge)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_false();

    s.hero(tb).item("item_gungir").refresh_hero(true, true);
    s.hero(tb).cast_on(Ab::REFLECTION, ARENA_WEST).until_cast();
    s.advance(150.ms());
    s.observe(pudge)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_true();
    // Still active at 5.3s (> bare 5.0s!), expired by 6.4s!
    s.advance(5.2.s());
    s.observe(pudge)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_true();
    s.advance(1.1.s());
    s.observe(pudge)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_false();
}

#[test]
fn reflection_spirit_bear_and_multi_caster_stacking() {
    // 1. Reflection works on Lone Druid's Spirit Bear (`npc_dota_lone_druid_bear1`).
    // 2. Two allied Terrorblades casting Reflection staggered by 1.2s keep slow active past TB1's expiry.
    let (mut s, [tb, tb2, pudge, ld]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(7)
            .learn(Ab::REFLECTION, 4),
        Seat::rad(HeroId::TERRORBLADE)
            .at(offset(ARENA_WEST, 0, 220))
            .level(7)
            .learn(Ab::REFLECTION, 4),
        Seat::dire(HeroId::PUDGE).east(350).item(ItemId::HEART),
        Seat::dire(HeroId::LONE_DRUID)
            .at(offset(ARENA_WEST, 350, -240))
            .level(2),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Summon Spirit Bear & move LD away FIRST (avoids bear/LD overlap!), then Reflection hits Spirit Bear!
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned_by_template(ld, "npc_dota_lone_druid_bear1", 0);
    s.hero(ld).at(arena_east(1100)).hold();
    s.advance(50.ms());
    s.unit(bear).at(offset(ARENA_WEST, 350, -200)).hold();
    s.advance(100.ms());
    s.hero(tb)
        .cast_on(Ab::REFLECTION, offset(ARENA_WEST, 350, -200))
        .until_cast();
    s.advance(150.ms());
    s.observe_unit(bear)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_true();

    // Two staggered Reflections on Pudge (t=0 and t=1.2s): at t=5.4s TB1 expired, TB2 still active!
    s.hero(tb).refresh_hero(true, true);
    s.hero(tb)
        .cast_on(Ab::REFLECTION, arena_east(350))
        .until_cast();
    s.advance(1.2.s());
    s.hero(tb2)
        .cast_on(Ab::REFLECTION, arena_east(350))
        .until_cast();
    s.advance(4.2.s());
    s.observe(pudge)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_true();
    s.advance(1.5.s());
    s.observe(pudge)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_false();
}

#[test]
fn reflection_is_blocked_by_bkb_without_activating_after_bkb_expires() {
    // Control: casting Reflection on non-BKB Pudge applies `modifier_terrorblade_reflection_slow`
    // and slows Pudge 280 -> 196 in BOTH engines.
    // Casting Reflection on BKB'd Pudge (1.2s left of 9s BKB) and waiting past BKB expiry:
    // live Dota 7029 completely blocks Reflection (`has_effect == false`, MS stays 280), whereas
    // dotaoss (`terrorblade.rs:124`) applies a dormant slow that activates when BKB ends (196 MS)!
    let (mut s, [tb, pudge]) = tb_passive_vs_pudge(7, &[(Ab::REFLECTION, 4)], 350);
    s.hero(pudge).item("item_black_king_bar");
    s.advance(100.ms());

    // Control: non-BKB Pudge gets slowed to 196!
    s.hero(tb)
        .cast_on(Ab::REFLECTION, arena_east(350))
        .until_cast();
    s.advance(100.ms());
    s.observe(pudge)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_true();
    s.observe(pudge).move_speed.assert_eq(fx(196));
    s.dispel(pudge, false, false);
    s.advance(100.ms());

    // Activate 9s BKB, wait 7.8s (1.2s BKB left), cast Reflection, wait 1.6s (past BKB expiry!):
    s.hero(tb).refresh_hero(true, true);
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    s.advance(7.8.s());
    s.hero(tb)
        .cast_on(Ab::REFLECTION, arena_east(350))
        .until_cast();
    s.advance(100.ms());
    s.observe(pudge).move_speed.assert_eq(fx(280));
    s.advance(1.6.s());
    s.observe(pudge)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_false();
    s.observe(pudge).move_speed.assert_eq(fx(280));
}

#[test]
fn conjure_image_ranks_1_to_4_incoming_250pct_cd_duration_and_l10r_l20r_talents() {
    // KV 7029 `terrorblade_conjure_image`:
    //   mana: 50/60/70/80, CD: 16s (-2s L10R `special_bonus_unique_terrorblade_4` -> 14s)
    //   duration: 34s (+8s L20R `special_bonus_unique_terrorblade_5` -> 42s)
    //   incoming_damage: 250% (+150%), outgoing: 25/30/35/40%
    let (mut s, [tb, pudge]) = tb_passive_vs_pudge(20, &[(Ab::CONJURE_IMAGE, 1)], 400);
    s.advance(100.ms());

    // R1: 50 mana (663 -> 613), 16s CD!
    s.observe(tb).max_mana.assert_eq(663);
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.observe(tb).mana.assert_in(Interval::data(
        "R1 Conjure Image mana 663 - 50 = 613 (+regen)",
        613..=617,
    ));
    s.observe(tb)
        .ability(Ab::CONJURE_IMAGE)
        .cooldown
        .assert_in(Interval::data(
            "R1 Conjure Image 16s CD",
            15.5.s()..=16.0.s(),
        ));
    s.advance(200.ms());
    let ill1 = s.illusion(tb, 0);
    s.unit(ill1).hold();
    // 250% incoming damage: 100 Pure hit deals 250 damage to Conjure Image!
    let m_inc = s.checkpoint();
    s.hero(pudge).hit(ill1, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_inc, ill1).total().assert_eq(250);
    // Kill ill1 so ordinal 0 is clean for R4+L20R!
    s.hero(pudge).hit(ill1, 9999, DamageKind::Pure);
    s.advance(100.ms());

    // R4 + L10R (-2s -> 14s CD) + L20R (+8s -> 42s duration): 80 mana (663 -> 583), 14s CD!
    s.hero(tb)
        .learn(Ab::CONJURE_IMAGE, 3)
        .talent("special_bonus_unique_terrorblade_4")
        .talent("special_bonus_unique_terrorblade_5")
        .refresh_hero(true, true);
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.observe(tb).mana.assert_in(Interval::data(
        "R4 Conjure Image mana 663 - 80 = 583 (+regen)",
        583..=587,
    ));
    s.observe(tb)
        .ability(Ab::CONJURE_IMAGE)
        .cooldown
        .assert_in(Interval::data(
            "R4 + L10R Conjure Image 14s CD",
            13.5.s()..=14.0.s(),
        ));
    s.advance(200.ms());
    let ill2 = s.illusion(tb, 0);
    s.unit(ill2).hold();
    // Alive at 36s (> bare 34s!), expired by 43s!
    s.advance(36.0.s());
    s.observe_unit(ill2).alive.assert_true();
    s.advance(7.0.s());
    s.observe_unit(ill2).alive.assert_false();
}

#[test]
fn conjure_image_has_no_ten_illusion_cap_on_eleventh_cast() {
    // Control: with 10 Conjure Images in play, parked illusion #0 is alive at full 800 HP in both engines.
    // The 11th cast keeps illusion #0 in play in live Dota 7029 (alive, full HP, on its parked spot,
    // not hidden off-map); dotaoss enforces `MAX_CONJURE_ILLUSIONS_PER_OWNER = 10` and evicts it.
    let (mut s, [tb, _pudge]) = tb_passive_vs_pudge(7, &[(Ab::CONJURE_IMAGE, 4)], 1200);
    s.advance(100.ms());

    // Cast #1: bind illusion #0 and park it safely nearby so all 11 spawns have room!
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(100.ms());
    let first = s.illusion(tb, 0);
    s.unit(first).at(offset(ARENA_WEST, 0, 260)).hold();
    s.observe_unit(first).alive.assert_true();

    // Casts #2..#10 (control: at 10 total, #0 is alive in BOTH engines!):
    for _ in 0..9 {
        s.hero(tb)
            .refresh_hero(true, true)
            .cast(Ab::CONJURE_IMAGE)
            .until_cast();
        s.advance(100.ms());
    }
    s.observe_unit(first).alive.assert_true();

    s.observe_unit(first).hp.assert_eq(800);

    // Cast #11: illusion #0 stays in play in live Dota 7029 (dotaoss evicts it).
    s.hero(tb)
        .refresh_hero(true, true)
        .cast(Ab::CONJURE_IMAGE)
        .until_cast();
    s.advance(150.ms());
    s.observe_unit(first).alive.assert_true();
    s.observe_unit(first).hp.assert_eq(800);
    s.observe_unit(first).pos.assert_within(
        offset(ARENA_WEST, 0, 260),
        Interval::data(
            "illusion #0 still holds its parked spot (one hero hull, 24u)",
            fx(0)..=fx(24),
        ),
    );
}

#[test]
fn reflection_ignores_enemy_manta_illusions_in_the_area() {
    // Reflection only affects real enemy heroes: a Manta illusion standing next to Pudge inside
    // the 400 radius is not slowed (live Dota 7029 and dotaoss agree).
    let (mut s, [tb, pudge]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(7)
            .learn(Ab::REFLECTION, 4),
        Seat::dire(HeroId::PUDGE).east(350).item(ItemId::MANTA),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(pudge).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let illusion = s.illusion(pudge, 0);
    s.hero(pudge).at(arena_east(400)).hold();
    s.unit(illusion).at(arena_east(300)).hold();
    s.advance(100.ms());
    let spot = || Interval::data("parked within one hero hull (24u)", fx(0)..=fx(24));
    s.observe(pudge).pos.assert_within(arena_east(400), spot());
    s.observe_unit(illusion)
        .pos
        .assert_within(arena_east(300), spot());

    s.hero(tb)
        .cast_on(Ab::REFLECTION, arena_east(350))
        .until_cast();
    s.advance(150.ms());
    // Control: the real Pudge 50u from the center is slowed.
    s.observe(pudge)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_true();
    s.observe_unit(illusion)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_false();
    s.observe_unit(illusion)
        .move_speed
        .assert_in(Interval::data(
            "unslowed Manta illusion 280 * 1.06 = 296.8",
            Fixed::from_ratio(2967, 10)..=Fixed::from_ratio(2969, 10),
        ));
}

#[test]
fn reflection_illusion_sets_off_the_aeon_disk_of_the_hero_it_attacks() {
    let (mut s, [tb, sven]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(7)
            .learn(Ab::REFLECTION, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .level(20)
            .east(300)
            .item("item_aeon_disk")
            .held()
            .no_auto_attack(),
    ])
    .build();
    // Aeon Disk rests for its first 6 seconds.
    s.advance(6.5.s());
    s.set_hp(sven, 1000);
    s.hero(tb)
        .cast_on(Ab::REFLECTION, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    // Control: Reflection is on him, and its illusion has not hit him yet.
    s.observe(sven)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_true();
    s.observe(sven)
        .has_effect(Ef::AEON_DISK_BUFF)
        .assert_false();
    s.advance(1.4.s());
    s.observe(sven).has_effect(Ef::AEON_DISK_BUFF).assert_true();
}

#[test]
#[ignore = "pv3 RED: the image of Reflection stands idle while its victim is in the fog"]
fn reflection_fights_a_victim_in_the_fog() {
    let (mut s, [terrorblade, lion]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(18)
            .learn(Ab::REFLECTION, 4),
        Seat::dire(HeroId::LION).east(1050),
    ])
    .passive()
    .with_fog()
    .night()
    .build();
    s.advance(500.ms());
    // He sees 800 units by night.
    let cast = s.checkpoint();
    s.hero(terrorblade)
        .cast_on(Ab::REFLECTION, arena_east(690))
        .until_cast();
    s.advance(200.ms());
    // Control: it copies whom he does not see.
    s.observe(lion)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_true();
    s.advance(4.s());
    s.observe_damage_since(cast, lion).total().assert_gt(50);
}

#[test]
#[ignore = "pv3 RED: Reflection copies an invisible hero nobody on Terrorblade's side sees"]
fn reflection_passes_by_an_invisible_hero() {
    let (mut s, [terrorblade, lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(18)
            .learn(Ab::REFLECTION, 4),
        Seat::dire(HeroId::LION).east(500).item("item_invis_sword"),
        Seat::dire(HeroId::AXE).offset(500, 200),
    ])
    .passive()
    .with_fog()
    .build();
    s.advance(100.ms());
    s.hero(lion).use_item("item_invis_sword").until_cast();
    s.advance(1.s());
    s.observe(lion).invisible.assert_true();
    s.hero(terrorblade)
        .cast_on(Ab::REFLECTION, arena_east(500))
        .until_cast();
    s.advance(200.ms());
    // Control: the hero beside him is copied.
    s.observe(axe).has_effect(Ef::REFLECTION_SLOW).assert_true();
    s.observe(lion)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_false();
}

/// Reflection copies heroes, and no other creep-hero than the Spirit Bear.
#[test]
fn reflection_passes_by_a_warlock_golem() {
    let (mut s, [terrorblade, warlock]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(7)
            .learn(Ab::REFLECTION, 4),
        Seat::dire(HeroId::WARLOCK)
            .level(20)
            .east(1500)
            .learn(Ab::CHAOTIC_OFFERING, 3),
    ])
    .passive()
    .build();
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(900))
        .until_cast();
    s.advance(1.s());
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).at(arena_east(500)).hold();
    s.advance(200.ms());
    s.hero(terrorblade)
        .cast_on(Ab::REFLECTION, arena_east(500))
        .until_cast();
    s.advance(300.ms());
    s.observe(golem)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_false();

    // Control: a real enemy hero standing in the same area is reflected while the golem is still skipped.
    s.hero(warlock).at(arena_east(500)).hold();
    s.hero(terrorblade).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(terrorblade)
        .cast_on(Ab::REFLECTION, arena_east(500))
        .until_cast();
    s.advance(300.ms());
    s.observe(warlock)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_true();
    s.observe(golem)
        .has_effect(Ef::REFLECTION_SLOW)
        .assert_false();
}
