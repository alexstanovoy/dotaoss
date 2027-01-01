//! Lightning Bolt (W) rank sweep, ground search, True Sight, talents, Linken's/Lotus, and status interactions.

use super::*;
use dotaoss_proto::{AbilityId as Ab, ControlKind, CreepTier, HeroId, Team, UnitKind, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east, arena_offset,
};

#[test]
fn lightning_bolt_rank_sweep_damage_mana_cooldown_and_cast_range() {
    // Ranks 1..4: damage 140/220/300/380 (0% MR creep), mana 120/125/130/135, CD 6.0s,
    // cast range 700/750/800/850. L10 Zeus max_mana = 699.
    let (mut s, [z, _foe]) = duel(me().level(10), target_pudge(1500));
    let creep = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(350));
    s.advance(33.ms());

    for (expected_dmg, expected_mana) in [(140, 120), (220, 125), (300, 130), (380, 135)] {
        s.hero(z).learn(Ab::LIGHTNING_BOLT, 1).refresh();
        s.set_hp(creep, 550);
        let mark = s.checkpoint();
        s.hero(z).cast_on(Ab::LIGHTNING_BOLT, creep).until_cast();
        s.observe(z)
            .ability(Ab::LIGHTNING_BOLT)
            .cooldown
            .assert_eq(6.0.s());
        s.observe(z).mana.assert_eq(699 - expected_mana);
        s.observe_damage_since(mark, creep)
            .by_ability(Ab::LIGHTNING_BOLT)
            .assert_eq(expected_dmg);
    }

    // Cast range scales from 700 at R1 to 850 at R4 (rooted caster cannot reach 820 at R1, can at R4).
    let (mut s2, [z2, foe2]) = duel(
        me().level(7).learn(Ab::LIGHTNING_BOLT, 1),
        target_pudge(820),
    );
    s2.hero(z2).root_self(5.s());
    s2.hero(z2)
        .try_cast_on(Ab::LIGHTNING_BOLT, foe2)
        .allow_rejected();
    s2.advance(400.ms());
    s2.hero(z2).stop();
    s2.observe(z2)
        .ability(Ab::LIGHTNING_BOLT)
        .cooldown
        .assert_eq(0.s());

    s2.hero(z2).learn(Ab::LIGHTNING_BOLT, 3); // 1 + 3 = rank 4
    s2.hero(z2).cast_on(Ab::LIGHTNING_BOLT, foe2).until_cast();
    s2.observe(z2)
        .ability(Ab::LIGHTNING_BOLT)
        .cooldown
        .assert_eq(6.s());
}

#[test]
fn lightning_bolt_ground_search_prioritizes_hero_over_closer_creep() {
    // Ground cast at 250 searches 325 spread_aoe: Pudge at 400 (dist 150) beats creep at 300 (dist 50).
    let (mut s, [z, foe]) = duel(
        me().level(10).learn(Ab::LIGHTNING_BOLT, 4),
        target_pudge(400),
    );
    let creep = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(300));
    s.advance(33.ms());

    let mark = s.checkpoint();
    s.hero(z)
        .cast_on(Ab::LIGHTNING_BOLT, arena_east(250))
        .until_cast();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.73 = 277.4", 277..=278));
    s.observe_damage_since(mark, creep)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(0);
    s.observe(foe).stunned.assert_true();
}

#[test]
fn lightning_bolt_ground_cast_reveals_and_strikes_invisible_hero() {
    let (mut s, [z, foe]) = duel(
        me().level(10).learn(Ab::LIGHTNING_BOLT, 4),
        target_pudge(400).item("item_invis_sword"),
    );
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.wait_status(foe, Sf::INVISIBLE);

    let mark = s.checkpoint();
    s.hero(z)
        .cast_on(Ab::LIGHTNING_BOLT, arena_east(400))
        .until_cast();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.73 = 277.4", 277..=278));
    s.observe(foe).stunned.assert_true();
}

#[test]
fn lightning_bolt_unit_cast_triggers_linkens_and_lotus() {
    // Direct unit cast pops Linken's Sphere (blocks damage on foe) and reflects via Lotus Orb onto Zeus.
    let (mut s, [z, foe]) = duel(
        me().level(10).learn(Ab::LIGHTNING_BOLT, 4),
        target_pudge(400).items([Item::LINKENS_SPHERE, Item::LOTUS_ORB]),
    );
    s.hero(foe).use_item_on(Item::LOTUS_ORB, foe).until_cast();
    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::LIGHTNING_BOLT, foe).until_cast();
    s.observe(foe)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_eq(14.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(0);
    s.observe_damage_since(mark, z)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(260);
    s.observe(z).stunned.assert_true();
}

/// Live Dota 7.42a (build 7029): ground-cast Lightning Bolt snapping to an enemy hero in
/// `spread_aoe` triggers both Linken's Sphere (blocked, `14s` CD, `0` dmg on foe) and Lotus Orb
/// (reflected back onto Zeus). `dotaoss` skips `resolve_unit_spell_target` on `Target::Pos`
/// (`systems/zeus.rs:223-240`), dealing `270` to foe with `0s` Linken's CD and `0` reflected dmg.
#[test]
fn lightning_bolt_ground_cast_snapping_to_hero_triggers_linkens_and_lotus() {
    let (mut s, [z, foe]) = duel(
        me().level(10).learn(Ab::LIGHTNING_BOLT, 4),
        target_pudge(400).items([Item::LINKENS_SPHERE, Item::LOTUS_ORB]),
    );
    s.hero(foe).use_item_on(Item::LOTUS_ORB, foe).until_cast();
    let mark = s.checkpoint();
    s.hero(z)
        .cast_on(Ab::LIGHTNING_BOLT, arena_east(370))
        .until_cast();
    s.observe(foe)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_eq(14.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(0);
    s.observe_damage_since(mark, z)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(260);
}

#[test]
fn lightning_bolt_l20_ministun_duration_and_basic_vs_strong_dispel() {
    // L20L (`special_bonus_unique_zeus_3`): +0.5s ministun (0.35 -> 0.85s).
    let (mut s, [z, foe]) = duel(
        me().level(20)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .talent("special_bonus_unique_zeus_3"),
        target_pudge(400),
    );
    s.hero(z).cast_on(Ab::LIGHTNING_BOLT, foe).until_cast();
    s.observe(foe).stunned.assert_true();
    // Still stunned at 0.65s (> 0.35s base, < 0.85s talented), unstunned by 1.0s.
    s.advance(650.ms());
    s.observe(foe).stunned.assert_true();
    s.advance(350.ms());
    s.observe(foe).stunned.assert_false();

    // Basic Dispel does NOT remove Lightning Bolt stun; Strong Dispel DOES.
    s.hero(z).refresh();
    s.hero(z).cast_on(Ab::LIGHTNING_BOLT, foe).until_cast();
    s.observe(foe).stunned.assert_true();
    s.basic_dispel_debuffs(foe);
    s.observe(foe).stunned.assert_true();
    s.strong_dispel_debuffs(foe);
    s.observe(foe).stunned.assert_false();
}

#[test]
fn lightning_bolt_l25_aoe_ground_cast_hits_and_stuns_all_and_scales_with_gleipnir() {
    // L25R (`special_bonus_unique_zeus_5`): 325 AoE Lightning Bolt (ground-targeted AoE).
    // With Gleipnir (+75 AoE -> 400 AoE radius), strikes hero at 400 and creep 360u away (at 760).
    let (mut s, [z, foe]) = duel(
        me().level(25)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .talent("special_bonus_unique_zeus_3")
            .talent("special_bonus_unique_zeus_5")
            .item("item_gungir"),
        target_pudge(400),
    );
    s.time_of_day(true); // Nighttime cast (covers sight_radius_night entry).
    let creep_near = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(550)); // 150u from foe
    let creep_gleipnir = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(760)); // 360u from foe (>325, <400)
    s.advance(33.ms());

    let mark = s.checkpoint();
    s.hero(z)
        .cast_on(Ab::LIGHTNING_BOLT, arena_east(400))
        .until_cast();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.73 = 277.4", 277..=278));
    s.observe_damage_since(mark, creep_near)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(380);
    s.observe_damage_since(mark, creep_gleipnir)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(380);
    s.observe(foe).stunned.assert_true();
    s.observe(creep_near).stunned.assert_true();
}

/// Live Dota 7.42a (build 7029): learning L25R (`special_bonus_unique_zeus_5`, `325 AoE Lightning
/// Bolt`) by a real `TRAIN_ABILITY` order turns Lightning Bolt into a ground/AoE spell that refuses
/// `DOTA_UNIT_ORDER_CAST_TARGET`; the same L25 Zeus casts it on the unit (`6s` CD) just before the
/// talent, so neither level 25 nor the harness causes the refusal.
#[test]
fn lightning_bolt_l25_aoe_rejects_unit_target_cast() {
    let (mut s, [z, foe]) = duel(
        me().level(25).learn(Ab::LIGHTNING_BOLT, 4),
        target_pudge(400),
    );
    s.hero(z).cast_on(Ab::LIGHTNING_BOLT, foe).until_cast();
    s.observe(z)
        .ability(Ab::LIGHTNING_BOLT)
        .cooldown
        .assert_eq(6.s());

    s.hero(z).talent("special_bonus_unique_zeus_5").refresh();
    s.advance(500.ms());
    s.hero(z)
        .try_cast_on(Ab::LIGHTNING_BOLT, foe)
        .allow_rejected();
    s.advance(450.ms());
    s.observe(z)
        .ability(Ab::LIGHTNING_BOLT)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn lightning_bolt_ground_cast_without_hero_strikes_nearest_creep() {
    // No hero within 325 of the ground point: the bolt strikes the nearest enemy creep (50u away,
    // 380 on 0% MR) and not the farther one (250u away).
    let (mut s, [z, _foe]) = duel(
        me().level(10).learn(Ab::LIGHTNING_BOLT, 4),
        target_pudge(1500),
    );
    let near = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(350));
    let far = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(550));
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(z)
        .cast_on(Ab::LIGHTNING_BOLT, arena_east(300))
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(mark, near)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(380);
    s.observe_damage_since(mark, far)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(0);
}

#[test]
fn lightning_bolt_ministun_shortened_by_status_resistance_and_interrupts_channel() {
    // Ursa with Enrage (+50% status resist) + Sange & Yasha (+25% -> 62.5% SR):
    // 0.85s L20L stun shrinks to ~0.32s, so unstunned by 0.50s.
    let (mut s, [z, ursa]) = duel(
        me().level(20)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .talent("special_bonus_unique_zeus_3"),
        dire(Hero::URSA, 400)
            .level(18)
            .learn(Ab::URSA_ENRAGE, 3)
            .item("item_sange_and_yasha")
            .passive(),
    );
    s.hero(ursa).cast(Ab::URSA_ENRAGE).until_cast();
    s.hero(z).cast_on(Ab::LIGHTNING_BOLT, ursa).until_cast();
    s.observe(ursa).stunned.assert_true();
    s.advance(500.ms());
    s.observe(ursa).stunned.assert_false();

    // Ministun interrupts enemy channeling (Bane Fiend's Grip on an ally).
    let (mut s2, [z2, ally, bane]) = arena_passive([
        me().level(7).learn(Ab::LIGHTNING_BOLT, 4),
        Seat::rad(Hero::SVEN).east(200),
        dire(Hero::BANE, 450).level(6).learn(Ab::FIENDS_GRIP, 1),
    ]);
    s2.hero(bane)
        .cast_on(Ab::FIENDS_GRIP, ally)
        .until_effect(ally, Ef::BANE_FIENDS_GRIP);
    s2.hero(z2).cast_on(Ab::LIGHTNING_BOLT, bane).until_cast();
    s2.wait_effect_end(ally, Ef::BANE_FIENDS_GRIP);
    s2.observe(ally).stunned.assert_false();
}

#[test]
fn lightning_bolt_cast_point_cancel_spends_no_mana_or_cooldown() {
    // Cancelling during 0.3s cast point spends 0 mana (full 699 at L10) and 0 CD.
    let (mut s, [z, foe]) = duel(
        me().level(10).learn(Ab::LIGHTNING_BOLT, 4),
        target_pudge(400),
    );
    let _ = s.hero(z).cast_on(Ab::LIGHTNING_BOLT, foe);
    s.advance(150.ms());
    s.hero(z).stop();
    s.advance(250.ms());
    s.observe(z).mana.assert_eq(699);
    s.observe(z)
        .ability(Ab::LIGHTNING_BOLT)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn lightning_bolt_l25_aoe_centers_on_cast_spot_without_snapping() {
    // Cast spot at arena_east(400): Axe at arena_east(600) (+200) and Sven at arena_east(200) (-200).
    // Both are within 325 of spot, but 400u apart (> 325 AoE if centered on one hero).
    let (mut s, [z, axe, sven]) = arena_passive([
        me().level(25)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .talent("special_bonus_unique_zeus_5"),
        target_axe(600).item("item_heart"),
        target_sven(200).item("item_heart"),
    ]);
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(z)
        .cast_on(Ab::LIGHTNING_BOLT, arena_east(400))
        .until_cast();
    s.advance(200.ms());
    // Control: at least one hero is struck by the L25 AoE Lightning Bolt.
    s.observe_damage_since(mark, axe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.7275 = 276.45", 275..=278));
    s.observe_damage_since(mark, sven)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.73 = 277.4", 276..=279));
}

#[test]
fn lightning_bolt_l25_aoe_linkens_on_one_hero_still_strikes_other_hero() {
    // Cast spot at arena_east(450): Axe with Linken's at arena_east(550) (100u, nearest) and
    // Sven without Linken's at arena_east(250) (200u, inside 325 AoE).
    let (mut s, [z, axe, sven]) = arena_passive([
        me().level(25)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .talent("special_bonus_unique_zeus_5"),
        target_axe(550).items([Item::LINKENS_SPHERE, Item::HEART]),
        target_sven(250).item("item_heart"),
    ]);
    s.advance(100.ms());
    let mark = s.checkpoint();
    s.hero(z)
        .cast_on(Ab::LIGHTNING_BOLT, arena_east(450))
        .until_cast();
    s.advance(200.ms());
    // Control: Axe's Linken's pops and blocks Axe's bolt damage.
    s.observe(axe)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's 14s CD", 13.4.s()..=14.0.s()));
    s.observe_damage_since(mark, axe)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_eq(0);
    // Sven (200u from cast spot, no Linken's) still takes full Lightning Bolt damage.
    s.observe_damage_since(mark, sven)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_in(Interval::data("380 * 0.73 = 277.4", 276..=279));
}

#[test]
fn lightning_bolt_ground_cast_blocked_by_linkens_still_grants_true_sight() {
    let (mut s, [z, foe]) = TestServer::arena([
        me().level(10).learn(Ab::LIGHTNING_BOLT, 4),
        target_pudge(400).items(["item_sphere", "item_invis_sword"]),
    ])
    .all_vision(false)
    .passive()
    .build();
    s.hero(foe).use_item("item_invis_sword").until_cast();
    // Wait past Shadow Blade's 0.3s fade time so foe is fully invisible in live Dota 7029.
    s.advance(450.ms());
    s.wait_status(foe, Sf::INVISIBLE);
    s.observe_visible(z, foe).assert_false();

    s.hero(z)
        .cast_on(Ab::LIGHTNING_BOLT, arena_east(340))
        .until_cast();
    s.advance(200.ms());
    // Control: Linken's blocked the bolt.
    s.observe(foe)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's 14s CD", 13.4.s()..=14.0.s()));
    // True Sight at the cast spot still reveals the invisible hero.
    s.observe_visible(z, foe).assert_true();
}

/// Lone Druid's Spirit Bear, called and standing beside its master.
fn call_bear(s: &mut TestServer, druid: SeatHandle) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(200.ms());
    s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0)
}

/// `me` against Lone Druid, who stays far off while his Spirit Bear stands disarmed at `spot`.
fn against_a_bear(me: Seat, spot: Vec2) -> (TestServer, SeatHandle, UnitHandle) {
    let (mut s, [me, druid]) = TestServer::arena([
        me,
        Seat::dire(HeroId::LONE_DRUID)
            .at(arena_offset(0, 2200))
            .level(20)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let bear = call_bear(&mut s, druid);
    s.hero(me).control(bear, ControlKind::Disarm, 30.s());
    s.unit(bear).at(spot);
    s.advance(200.ms());
    (s, me, bear)
}

fn melee_creep(s: &mut TestServer, seat: SeatHandle, spot: Vec2) -> UnitHandle {
    s.spawn_demo_lane_creep(
        seat,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Normal,
        spot,
    )
}

/// Cast on the ground, the bolt goes to the nearest enemy hero, which a Spirit Bear counts as.
#[test]
#[ignore = "pv3 RED: a Lightning Bolt cast on the ground takes a Spirit Bear for a creep"]
fn lightning_bolt_on_the_ground_strikes_a_spirit_bear_before_a_nearer_creep() {
    let zeus = Seat::rad(HeroId::ZEUS)
        .level(20)
        .learn(Ab::LIGHTNING_BOLT, 4)
        .no_auto_attack();
    let (mut s, zeus, bear) = against_a_bear(zeus, arena_east(650));
    let creep = melee_creep(&mut s, zeus, arena_east(450));
    s.advance(200.ms());
    s.hero(zeus)
        .cast_on(Ab::LIGHTNING_BOLT, arena_offset(450, 100));
    s.advance(700.ms());
    s.observe_damage(bear).assert_gt(0);
    s.observe_damage(creep).assert_eq(0);
}
