//! Arc Lightning (Q) rank sweep, bounces, talents, Linken's/Lotus, and lifecycle tests for Zeus.

use super::*;
use dotaoss_proto::fixed;
use dotaoss_testkit::Interval;

#[test]
fn arc_lightning_rank_sweep_damage_mana_and_cooldown() {
    // Ranks 1..4: damage 105/130/155/180 (0% MR lane creep), mana 85/90/95/100, CD 1.6s.
    // L10 Zeus max_mana = 699 -> at full mana (zero regen), exact post-cast mana = 699 - cost.
    let (mut s, [z, _foe]) = duel(me().level(10), target_pudge(1500));
    let creep = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(350));
    s.advance(33.ms());

    for (expected_dmg, expected_mana) in [(105, 85), (130, 90), (155, 95), (180, 100)] {
        s.hero(z).learn(Ab::ARC_LIGHTNING, 1).refresh();
        s.set_hp(creep, 550);
        let mark = s.checkpoint();
        s.hero(z).cast_on(Ab::ARC_LIGHTNING, creep).until_cast();
        s.observe(z)
            .ability(Ab::ARC_LIGHTNING)
            .cooldown
            .assert_eq(1.6.s());
        s.observe(z).mana.assert_eq(699 - expected_mana);
        s.observe_damage_since(mark, creep)
            .by_ability(Ab::ARC_LIGHTNING)
            .assert_eq(expected_dmg);
    }
}

#[test]
fn arc_lightning_bounces_nearest_order_delay_and_rank1_jump_cap() {
    // R1 jump_count = 5 (primary + 4 bounces). Place 6 creeps spaced 220u apart (< 450).
    // First 5 take 105 each with 0.25s jump delay; 6th creep takes 0.
    let (mut s, [z, _foe]) = duel(
        me().level(4).learn(Ab::ARC_LIGHTNING, 1),
        target_pudge(1500),
    );
    let mut creeps = Vec::new();
    for i in 0..6 {
        creeps.push(s.spawn_demo_melee_creep(z, Team::Dire, arena_east(200 + i * 220)));
    }
    s.advance(33.ms());

    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, creeps[0]).until_cast();
    s.observe_damage_since(mark, creeps[0])
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(105);
    s.observe_damage_since(mark, creeps[1])
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(0);

    s.advance(1.3.s());
    for c in &creeps[0..5] {
        s.observe_damage_since(mark, *c)
            .by_ability(Ab::ARC_LIGHTNING)
            .assert_eq(105);
    }
    s.observe_damage_since(mark, creeps[5])
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(0);
}

#[test]
fn arc_lightning_bounce_radius_boundary_and_aoe_bonus() {
    // Base bounce radius = 450. Creep 500u away does NOT bounce without Gleipnir, DOES with it (+75 -> 525).
    let (mut s, [z, _foe]) = duel(
        me().level(7).learn(Ab::ARC_LIGHTNING, 4),
        target_pudge(1500),
    );
    let c0 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(250));
    let c_far = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(750)); // 500u from c0
    s.advance(33.ms());

    let mark1 = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, c0).until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(mark1, c0)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(180);
    s.observe_damage_since(mark1, c_far)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(0);

    s.hero(z).item("item_gungir").refresh();
    s.set_hp(c0, 550);
    s.set_hp(c_far, 550);
    let mark2 = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, c0).until_cast();
    s.advance(0.5.s());
    s.observe_damage_since(mark2, c_far)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(180);
}

#[test]
fn arc_lightning_l15_cd_mana_talent_l20_damage_talent_and_octarine_cdr() {
    // L15L (`special_bonus_unique_zeus_6`): -20% CD (1.6 -> 1.28s) & -20% mana (100 -> 80).
    // L20R (`special_bonus_unique_zeus_2`): +60 Arc damage (180 -> 240).
    // L20 Zeus: INT = 23 + floor(19*3.3 = 62.7) = 85 -> max_mana = 75 + 85*12 = 1095.
    let (mut s, [z, _foe]) = duel(
        me().level(20)
            .learn(Ab::ARC_LIGHTNING, 4)
            .talent("special_bonus_unique_zeus_6")
            .talent("special_bonus_unique_zeus_2"),
        target_pudge(1500),
    );
    let c = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(350));
    s.advance(33.ms());
    s.hero(z).refresh();
    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, c).until_cast();
    s.observe(z).mana.assert_eq(1095 - 80);
    s.observe(z)
        .ability(Ab::ARC_LIGHTNING)
        .cooldown
        .assert_in(Interval::data(
            "1.28s (38 frames in 30Hz, 1.28s in Dota)",
            1266.ms()..=1290.ms(),
        ));
    s.observe_damage_since(mark, c)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(240);

    // Octarine Core (-20% CDR in 7.42a) stacks multiplicatively: 1.28 * 0.8 = 1.024s (30 frames = 1.0s in 30Hz).
    s.hero(z).item("item_octarine_core").refresh();
    s.set_hp(c, 550);
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, c).until_cast();
    s.observe(z)
        .ability(Ab::ARC_LIGHTNING)
        .cooldown
        .assert_in(Interval::data(
            "1.024s (30 frames in 30Hz, 1.024s in Dota)",
            1000.ms()..=1034.ms(),
        ));
}

#[test]
fn arc_lightning_cast_range_aether_lens_and_cast_point_cancel() {
    // Base cast range = 800; rooted Zeus cannot cast at 920 without Aether Lens, succeeds with it.
    let (mut s, [z, foe]) = duel(me().level(7).learn(Ab::ARC_LIGHTNING, 4), target_pudge(920));
    s.hero(z).root_self(5.s());
    s.hero(z)
        .try_cast_on(Ab::ARC_LIGHTNING, foe)
        .allow_rejected();
    s.advance(350.ms());
    s.hero(z).stop();
    s.observe(z)
        .ability(Ab::ARC_LIGHTNING)
        .cooldown
        .assert_eq(0.s());

    s.hero(z).item("item_aether_lens");
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe).until_cast();
    s.observe(z)
        .ability(Ab::ARC_LIGHTNING)
        .cooldown
        .assert_eq(1.6.s());

    // Cancelling during the 0.2s cast point spends 0 mana and triggers 0 cooldown.
    // L7 Zeus: INT = 23 + floor(6*3.3 = 19.8) = 42 -> 75 + 42*12 = 579 + Aether Lens (+300) = 879.
    s.wait_status_end(z, Sf::ROOTED);
    s.hero(z).refresh();
    let _ = s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe);
    s.advance(100.ms());
    s.hero(z).stop();
    s.advance(200.ms());
    s.observe(z).mana.assert_eq(879);
    s.observe(z)
        .ability(Ab::ARC_LIGHTNING)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn arc_lightning_negative_controls_silence_no_mana_and_ally_target() {
    let (mut s, [z, ally, foe]) = arena_passive([
        me().level(7).learn(Ab::ARC_LIGHTNING, 4),
        Seat::rad(Hero::SVEN).east(200),
        target_pudge(400),
    ]);
    // Cannot target ally.
    s.hero(z)
        .try_cast_on(Ab::ARC_LIGHTNING, ally)
        .expect_any_rejected();
    // Cannot cast with insufficient mana (< 100 at R4).
    s.set_mana(z, 50);
    s.hero(z)
        .try_cast_on(Ab::ARC_LIGHTNING, foe)
        .expect_any_rejected();
    // Cannot cast while silenced.
    s.hero(z).refresh();
    s.hero(z).control(z, ControlKind::Silence, 2.s());
    s.observe(z).silenced.assert_true();
    s.hero(z)
        .try_cast_on(Ab::ARC_LIGHTNING, foe)
        .allow_rejected();
    s.advance(350.ms());
    s.hero(z).stop();
    s.observe(z)
        .ability(Ab::ARC_LIGHTNING)
        .cooldown
        .assert_eq(0.s());
}

#[test]
fn arc_lightning_linkens_blocks_primary_still_bounces_and_ignores_secondary_linkens() {
    // Primary Linken's pops and blocks primary Arc + Static Field, but chain still bounces to Sven.
    // Sven also has Linken's (+16 INT -> +2% MR -> 29% MR, *0.71): bounce does NOT pop Sven's Linken's
    // and deals 180 * 0.71 = 127.8 -> 127..=128!
    let (mut s, [z, axe, sven]) = arena_passive([
        me().level(11).learn(Ab::ARC_LIGHTNING, 4),
        target_axe(250).item(Item::LINKENS_SPHERE),
        target_sven(450).item(Item::LINKENS_SPHERE),
    ]);
    let mark = s.checkpoint();
    s.hero(z)
        .cast_on(Ab::ARC_LIGHTNING, axe)
        .until_damage_on(sven);
    s.observe(axe)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "14 s less the flight to Sven, live in steps of 0.1 s",
            13.7.s()..=13.8.s(),
        ));
    s.observe_damage_since(mark, axe)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(0);
    s.observe_damage_since(mark, axe)
        .by_ability(Ab::STATIC_FIELD)
        .assert_eq(0);
    s.observe(sven)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_eq(0.s());
    s.observe_damage_since(mark, sven)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data("180 * 0.71 = 127.8", 127..=128));
}

#[test]
fn arc_lightning_lotus_reflects_back_and_bounces_to_zeus_ally() {
    let (mut s, [z, ally, foe]) = arena_passive([
        me().level(11).learn(Ab::ARC_LIGHTNING, 4),
        Seat::rad(Hero::SVEN).east(-200),
        target_pudge(350).item(Item::LOTUS_ORB),
    ]);
    s.hero(foe).use_item_on(Item::LOTUS_ORB, foe).until_cast();
    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe).until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(mark, z)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(123);
    s.observe_damage_since(mark, ally)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data("180 * 0.73 = 131.4", 131..=132));
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data("180 * 0.73 = 131.4", 131..=132));
}

/// Live Dota 7.42a (build 7029): Arc Lightning stops bouncing if Zeus dies mid-chain
/// (`c1 = 0, c2 = 0`), even while an allied Sven keeps the creeps in sight, so the stop is not
/// a fog-of-war effect. `dotaoss` uses `ChainLife::Outlives` (`systems/zeus.rs:72`) and deals
/// `180` to `c1` and `c2` after Zeus's death.
#[test]
fn arc_lightning_stops_bouncing_when_zeus_dies() {
    let (mut s, [z, _ally_eyes, _foe]) = arena_passive([
        me().level(7).learn(Ab::ARC_LIGHTNING, 4),
        Seat::rad(Hero::SVEN).at(dotaoss_testkit::arena_offset(500, 1000)),
        target_pudge(1500),
    ]);
    let c0 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(250));
    let c1 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(500));
    let c2 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(750));
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, c0).until_cast();
    s.hero(z).suicide();
    s.wait_death(z);
    s.advance(0.8.s());

    s.observe_damage_since(mark, c0)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(180);
    s.observe_damage_since(mark, c1)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(0);
    s.observe_damage_since(mark, c2)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(0);
}

#[test]
fn arc_lightning_does_not_bounce_to_invisible_enemy() {
    let (mut s, [z, foe]) = duel(
        me().level(7).learn(Ab::ARC_LIGHTNING, 4),
        target_pudge(500).item("item_invis_sword"),
    );
    let c0 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(300));
    s.advance(33.ms());
    s.hero(foe).use_item("item_invis_sword").until_cast();
    s.wait_status(foe, Sf::INVISIBLE);

    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, c0).until_cast();
    s.advance(0.6.s());
    s.observe_damage_since(mark, c0)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(180);
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(0);
}

#[test]
fn arc_lightning_deals_bkb_reduced_magical_damage_under_debuff_immunity() {
    // Dota 7.33+ / 7.42a: BKB grants +60% magic resist, so non-piercing magical damage still lands
    // reduced to 40%: 180 * 0.73 * 0.40 = 52.56 -> 52..=53.
    let (mut s, [z, foe]) = duel(
        me().level(7).learn(Ab::ARC_LIGHTNING, 4),
        target_pudge(350).item("item_black_king_bar"),
    );
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.observe(foe).debuff_immune.assert_true();

    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, foe).until_cast();
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_in(Interval::data("180 * 0.73 * 0.40 = 52.56", 52..=53));
    s.observe(foe).move_speed.assert_eq(fixed!(280));
}

#[test]
fn arc_lightning_snapshots_damage_at_cast_when_leveled_mid_chain() {
    // Cast R1 Arc Lightning (105), immediately level to R4 (180) mid-chain: bounce keeps 105 or updates?
    let (mut s, [z, _foe]) = duel(
        me().level(7).learn(Ab::ARC_LIGHTNING, 1),
        target_pudge(1500),
    );
    let c0 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(250));
    let c1 = s.spawn_demo_melee_creep(z, Team::Dire, arena_east(500));
    s.advance(33.ms());

    let mark = s.checkpoint();
    s.hero(z).cast_on(Ab::ARC_LIGHTNING, c0).until_cast();
    s.hero(z).learn(Ab::ARC_LIGHTNING, 3);
    s.advance(450.ms());
    s.observe_damage_since(mark, c0)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(105);
    s.observe_damage_since(mark, c1)
        .by_ability(Ab::ARC_LIGHTNING)
        .assert_eq(105);
}
