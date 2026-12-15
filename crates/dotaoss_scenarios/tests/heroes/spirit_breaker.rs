//! Protocol-only causal E2E tests for Spirit Breaker (`npc_dota_hero_spirit_breaker`, Dota 7.42a).

use dotaoss_proto::{BarrierKind, DraftedKit, SlotId};
use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::arena_offset;

fn me() -> Seat {
    Seat::rad(Hero::SPIRIT_BREAKER)
}

fn count_bashes(
    s: &mut TestServer,
    hero: SeatHandle,
    foe: SeatHandle,
    swings: usize,
    stop_on_first: bool,
) -> usize {
    let mut bashes = 0;
    for _ in 0..swings {
        s.hero(hero).attack(foe).until_hit();
        if s.view(foe).has_effect(Ef::BASHED) {
            bashes += 1;
            if stop_on_first {
                break;
            }
        }
    }
    bashes
}

#[test]
fn spirit_breaker_l1_stats_and_innate_match_742_vpk_and_replay() {
    let (s, [hero, _foe]) = TestServer::arena_duel_facing(Hero::SPIRIT_BREAKER, Hero::PUDGE, 600);
    let st = s.view(hero);
    assert_eq!(st.attributes.strength, Fixed::from_int(28));
    assert_eq!(st.attributes.agility, Fixed::from_int(17));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(14));
    assert_eq!(st.max_hp, 760);
    assert_eq!(st.max_mana, 243);
    assert_eq!(st.attack_damage_min, 62);
    assert_eq!(st.attack_damage_max, 72);
    assert_eq!(st.move_speed, Fixed::from_int(295));
    assert_eq!(st.attack_range, Fixed::from_int(170));
    assert_eq!(st.ability_level(Ab::BULL_RUSH), Some(1));
}

#[test]
fn charge_of_darkness_crosses_map_bashes_path_enemies_stuns_target_and_retargets_on_death() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(7).skills(&[
            (Ab::CHARGE_OF_DARKNESS, 4),
            (Ab::BULLDOZE, 1),
            (Ab::GREATER_BASH, 2),
        ]),
        pudge_at(2000).level(20),
    ]);
    let mid_creep = s.spawn_demo_melee_creep(foe, Team::Dire, arena_east(1500));
    let (mid_hp0, foe_hp0) = (s.unit_view(mid_creep).hp, s.view(foe).hp);

    s.hero(hero)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(hero, Ef::CHARGE_OF_DARKNESS);
    // Dota 7.42a build 6997: Cooldown starts immediately on cast; Radiant sees indicator, enemy does not.
    assert_eq!(
        s.view(hero)
            .ability_cooldown_remaining(Ab::CHARGE_OF_DARKNESS),
        13.s()
    );
    assert!(
        s.view_of(hero)
            .seat_hero(foe)
            .unwrap()
            .has_effect(Ef::CHARGE_OF_DARKNESS_TARGET)
    );
    s.expect_no_effect(foe, Ef::CHARGE_OF_DARKNESS_TARGET);
    assert!(
        !dotaoss_core::effect_def(Ef::CHARGE_OF_DARKNESS_TARGET)
            .unwrap()
            .harmful
    );

    // Casting Bulldoze mid-charge does NOT cancel Charge and raises MS past the 550 cap.
    s.hero(hero)
        .cast(Ab::BULLDOZE)
        .until_effect(hero, Ef::BULLDOZE);
    s.advance(0.5.s());
    s.expect_effect(hero, Ef::CHARGE_OF_DARKNESS);
    assert!(s.view(hero).move_speed > Fixed::from_int(550));

    // Arrival on hero + pass-through on creep = 2 undispellable BULL_RUSH stacks;
    // cooldown ticked down during the charge instead of resetting on arrival.
    s.wait_effect_end(hero, Ef::CHARGE_OF_DARKNESS);
    let cd_after_arrival = s
        .view(hero)
        .ability_cooldown_remaining(Ab::CHARGE_OF_DARKNESS);
    assert!(
        cd_after_arrival > 0.s() && cd_after_arrival < 13.s(),
        "expected Charge cooldown to tick down during the charge, got {cd_after_arrival:?}"
    );
    assert!(s.try_unit_view(mid_creep).is_none_or(|u| u.hp < mid_hp0));
    assert!(s.view(foe).hp < foe_hp0 && s.view(foe).is_stunned());
    assert_eq!(s.view(hero).effect_count(Ef::BULL_RUSH), 2);
    s.hero(hero).hold();
    s.dispel(hero, false, true);
    s.expect_effect(hero, Ef::BULL_RUSH);
    s.wait_status_end(foe, Sf::STUNNED);

    // Retargeting on primary target death + Hex cancel starts full 13s cooldown.
    s.hero(hero).refresh().at(ARENA_WEST);
    s.hero(foe).refresh().at(arena_offset(1800, 100));
    let doomed = s.spawn_demo_melee_creep(hero, Team::Dire, arena_east(1600));
    s.hero(hero)
        .cast_on(Ab::CHARGE_OF_DARKNESS, doomed)
        .until_effect(hero, Ef::CHARGE_OF_DARKNESS);
    s.expect_effect(doomed, Ef::CHARGE_OF_DARKNESS_TARGET);

    if s.try_unit_view(mid_creep).is_some() {
        s.hero(hero).destroy(mid_creep);
    }
    s.hero(hero).destroy(doomed);
    s.wait_until(1.s(), "Charge retargets to foe", |s| {
        s.view_of(hero)
            .seat_hero(foe)
            .is_some_and(|u| u.has_effect(Ef::CHARGE_OF_DARKNESS_TARGET))
    });
    s.expect_effect(hero, Ef::CHARGE_OF_DARKNESS);

    // Enemy Scythe of Vyse Hex cancels Charge of Darkness and triggers full 13s cooldown.
    let near_hero = s.view(hero).pos + Vec2::from_ints(300, 0);
    s.hero(foe)
        .item("item_sheepstick")
        .at(near_hero)
        .use_item_on("item_sheepstick", hero)
        .until_cast();
    s.wait_effect_end(hero, Ef::CHARGE_OF_DARKNESS);
    assert!(
        s.view(hero)
            .ability_cooldown_remaining(Ab::CHARGE_OF_DARKNESS)
            >= 12.5.s()
    );
}

#[test]
fn bulldoze_grants_speed_status_resistance_and_l20_universal_barrier() {
    let (mut s, [hero, foe]) = duel(
        me().level(20).learn(Ab::BULLDOZE, 4).talent(TalentSlot(4)),
        pudge_at(600),
    );
    assert_eq!(s.view(hero).move_speed, Fixed::from_int(295));

    s.hero(hero)
        .cast(Ab::BULLDOZE)
        .until_effect(hero, Ef::BULLDOZE);
    let boosted = s.view(hero);
    assert_eq!(boosted.move_speed, Fixed::from_int(354));
    assert_eq!(boosted.status_resist, Fixed::from_ratio(7, 10));
    assert_eq!(boosted.barrier_remaining(Ef::BULLDOZE_BARRIER), 375);
    assert_eq!(boosted.barrier_of_kind(BarrierKind::All), 375);

    // Pure damage is absorbed by the universal Bulldoze barrier.
    let hp_before = s.view(hero).hp;
    s.hero(foe).damage_on(hero, 200, Dk::Pure);
    assert_eq!(s.view(hero).hp, hp_before);
    assert_eq!(s.view(hero).barrier_remaining(Ef::BULLDOZE_BARRIER), 175);
}

#[test]
fn greater_bash_procs_on_attacks_pierces_bkb_and_scepter_cascades_on_collision() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().level(25)
            .skills(&[(Ab::GREATER_BASH, 4), (Ab::NETHER_STRIKE, 3)])
            .talent(TalentSlot(7))
            .item("item_moon_shard"),
        pudge_at(120).level(25).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    s.hero(foe).spell_immune(15.s());

    let mut bashed_bkb = false;
    for _ in 0..30 {
        s.hero(hero).attack(foe).until_hit();
        if s.view(foe).has_effect(Ef::GREATER_BASH_KNOCKBACK) {
            bashed_bkb = true;
            break;
        }
    }
    s.hero(hero).stop();
    assert!(
        bashed_bkb && s.view(foe).is_stunned(),
        "Greater Bash stuns through BKB"
    );

    // Scepter cascading bash when knocked-back enemy collides with a second enemy behind it.
    let (mut sc, [hero_c, foe_c, behind_c]) = TestServer::arena([
        me().level(25)
            .learn(Ab::GREATER_BASH, 4)
            .scepter()
            .items(["item_moon_shard", "item_moon_shard"]),
        pudge_at(100).passive(),
        sven_at(200).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    let (behind_x0, behind_hp0) = (sc.view(behind_c).pos.x, sc.view(behind_c).hp);
    for _ in 0..30 {
        sc.hero(foe_c).set_pools(100, 100);
        sc.hero(hero_c).attack(foe_c).until_hit();
        if sc.view(foe_c).has_effect(Ef::GREATER_BASH_KNOCKBACK) {
            break;
        }
    }
    sc.hero(hero_c).stop();
    sc.expect_effect(foe_c, Ef::GREATER_BASH_KNOCKBACK);
    sc.wait_effect_end(foe_c, Ef::GREATER_BASH_KNOCKBACK);
    assert!(
        sc.view(behind_c).hp < behind_hp0 && sc.view(behind_c).pos.x > behind_x0,
        "Scepter Greater Bash knockback must cascade onto collided enemy"
    );
}

#[test]
fn planar_pocket_redirects_enemy_offensive_spells_ignores_enemy_friendly_spells_and_cleans_up_on_death()
 {
    let (mut s, [hero, _foe, ally, enemy_dazzle, enemy_sven]) = arena_passive([
        me().level(12).shard(),
        pudge_at(400),
        Seat::rad(Hero::CRYSTAL_MAIDEN).offset(0, 450),
        Seat::dire(Hero::DAZZLE)
            .offset(150, 450)
            .level(7)
            .learn(Ab::SHALLOW_GRAVE, 4),
        Seat::dire(Hero::SVEN)
            .offset(250, 350)
            .level(7)
            .learn(Ab::STORM_BOLT, 4),
    ]);
    assert_eq!(s.view(hero).ability_level(Ab::PLANAR_POCKET), Some(1));

    let base_mr = s.view(hero).magic_resist;
    s.hero(hero)
        .cast_on(Ab::PLANAR_POCKET, ally)
        .until_effect(ally, Ef::PLANAR_POCKET_AURA);
    let keep = 10000 - dotaoss_core::magic_resist_bp(base_mr);
    assert_eq!(s.view(hero).magic_resist_bp(), 10000 - keep / 2);

    // Enemy Dazzle casting friendly Shallow Grave on enemy Sven must NOT redirect.
    s.hero(enemy_dazzle)
        .cast_on(Ab::SHALLOW_GRAVE, enemy_sven)
        .until_effect(enemy_sven, Ef::SHALLOW_GRAVE);
    s.expect_no_effect(hero, Ef::SHALLOW_GRAVE);

    // Enemy Sven casting Storm Bolt on ally redirects to Spirit Breaker.
    let sb_hp0 = s.view(hero).hp;
    assert_no_dmg(&mut s, hero, ally, |s| {
        s.hero(enemy_sven)
            .cast_on(Ab::STORM_BOLT, ally)
            .until_damage_on(hero);
    });
    assert!(s.view(hero).hp < sb_hp0);

    // Killing Spirit Breaker immediately cleans up PLANAR_POCKET_AURA on ally.
    s.deal_damage(enemy_sven, hero, 10_000, Dk::Pure);
    s.wait_death(hero);
    s.expect_no_effect(ally, Ef::PLANAR_POCKET_AURA);
}

#[test]
fn nether_strike_teleports_to_far_side_bashes_with_double_or_scepter_triple_knockback_and_pierces_bkb()
 {
    let (mut s, [hero, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::GREATER_BASH, 4), (Ab::NETHER_STRIKE, 3)]),
        pudge_at(400).level(15),
    );
    s.activate_bkb(foe);
    let foe_x0 = s.view(foe).pos.x;

    let dmg = s
        .measure(hero, |s| {
            s.hero(hero)
                .cast_on(Ab::NETHER_STRIKE, foe)
                .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
        })
        .damaged(foe)
        .by(Ab::NETHER_STRIKE)
        .total();
    assert!(
        s.view(hero).pos.x > foe_x0,
        "teleports to far side of target"
    );
    s.expect_status(foe, Sf::STUNNED);
    assert!(
        dmg > 80 && dmg < 140,
        "BKB-reduced Nether Strike damage, got {dmg}"
    );

    s.wait_effect_end(foe, Ef::GREATER_BASH_KNOCKBACK);
    let base_kb = (s.view(foe).pos.x - foe_x0).to_int().abs();
    // The exact distance has a separate pending contract. This scenario also
    // checks the Scepter follow-up, immunity and relocation.
    assert!(base_kb > 0);
    // Scepter Nether Strike applies 3x knockback.
    s.hero(hero).scepter().refresh().at(ARENA_WEST);
    s.hero(foe).refresh().at(arena_east(400));
    let foe_x1 = s.view(foe).pos.x;
    s.hero(hero)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.wait_effect_end(foe, Ef::GREATER_BASH_KNOCKBACK);
    let scepter_kb = (s.view(foe).pos.x - foe_x1).to_int().abs();
    assert!(
        scepter_kb > base_kb + 100,
        "Scepter knockback ({scepter_kb}) > base ({base_kb})"
    );
}

#[test]
fn dotaoss_bug_nether_strike_pushes_for_twice_the_full_greater_bash_distance() {
    let (mut s, [hero, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::GREATER_BASH, 4), (Ab::NETHER_STRIKE, 3)]),
        axe_at(200),
    );
    let before = s.view(foe).pos;
    s.hero(hero)
        .cast_on(Ab::NETHER_STRIKE, foe)
        .until_effect(foe, Ef::GREATER_BASH_KNOCKBACK);
    s.wait_effect_end(foe, Ef::GREATER_BASH_KNOCKBACK);
    // Level 4 is 162 units. Nether Strike doubles it and pushes west from the far side.
    assert_eq!(s.view(foe).pos, east(before, -2 * 162));
}

#[test]
fn spirit_breaker_standard_kit_never_bashes_with_skull_basher() {
    let (mut s, [hero, foe]) = TestServer::arena([
        me().items(["item_basher", "item_moon_shard"]),
        pudge_at(120).passive(),
    ])
    .immortal_heroes(true)
    .facing_each_other()
    .build();
    assert_eq!(count_bashes(&mut s, hero, foe, 25, false), 0);

    let kits = vec![
        DraftedKit::from_picks(
            SlotId(0),
            [Ab::CHARGE_OF_DARKNESS, Ab::BULLDOZE, Ab::WARCRY],
            Ab::NETHER_STRIKE,
        ),
        DraftedKit::from_picks(
            SlotId(1),
            [Ab::MEAT_HOOK, Ab::ROT, Ab::FLESH_HEAP],
            Ab::DISMEMBER,
        ),
    ];
    let (mut ad, [ad_hero, ad_foe]) = TestServer::builder()
        .arena_defaults()
        .immortal_heroes(true)
        .ability_draft(kits)
        .facing_each_other()
        .seats([
            me().at(ARENA_WEST)
                .items(["item_basher", "item_moon_shard"]),
            pudge_at(120).passive(),
        ])
        .build();
    assert!(count_bashes(&mut ad, ad_hero, ad_foe, 30, true) > 0);
}

#[test]
fn charge_of_darkness_continues_through_brief_banish() {
    let (mut s, [hero, foe]) = arena_facing([
        me().level(7)
            .skills(&[(Ab::CHARGE_OF_DARKNESS, 4), (Ab::GREATER_BASH, 2)]),
        pudge_at(1800).item("item_manta"),
    ]);
    s.hero(hero)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(hero, Ef::CHARGE_OF_DARKNESS);
    // Brief banish via real Manta split phase (0.1s out-of-world): Charge must continue.
    s.hero(foe).use_item("item_manta").until_cast();
    s.wait_until(1.s(), "Manta split completes", |s| {
        !s.illusions_of(foe).is_empty()
    });
    s.expect_effect(hero, Ef::CHARGE_OF_DARKNESS);
}

#[test]
fn spirit_breaker_empowering_haste_gains_a_stack_from_abyssal_blade_stun() {
    let (mut s, [sb, axe]) = arena_of([me().item("item_abyssal_blade"), axe_at(105)]);
    s.hero(sb).use_item_on("item_abyssal_blade", axe);
    s.wait_for_status(axe, Sf::STUNNED, 0.4.s());
    s.expect_effect(sb, Ef::BULL_RUSH);
}

#[test]
fn spirit_breaker_charge_primary_target_receives_charged_greater_bash_damage() {
    let (mut s, [sb, axe]) = arena_of([
        me().skills(&[(Ab::CHARGE_OF_DARKNESS, 4), (Ab::GREATER_BASH, 4)]),
        axe_at(1600),
    ]);
    let dmg = s
        .measure(axe, |s| {
            s.hero(sb)
                .cast_on(Ab::CHARGE_OF_DARKNESS, axe)
                .until_effect(sb, Ef::CHARGE_OF_DARKNESS);
            s.wait_effect_end(sb, Ef::CHARGE_OF_DARKNESS);
        })
        .damaged(axe)
        .by(Ab::GREATER_BASH)
        .total();
    // Charge (level 4) ramps over its 1.5 s windup to 295 + 425 = 720 and holds it over the
    // last of the 1600: Greater Bash (level 4) deals 36% of that, 259.2 Magical, through Axe's
    // 25% + 18 Intelligence x 0.125% = 27.25% resistance: 188.568, which rounds up on the wire.
    assert_eq!(dmg, 189);
}

#[test]
fn spirit_breaker_planar_pocket_redirects_enemy_ally_spell() {
    let (mut s, [sb, axe, ds]) = arena_of([
        me().shard(),
        axe_at(300),
        dire(Hero::DARK_SEER, 450).learn(Ab::SURGE, 1),
    ]);
    s.hero(sb)
        .cast_on(Ab::PLANAR_POCKET, axe)
        .until_effect(axe, Ef::PLANAR_POCKET_AURA);
    s.hero(ds).cast_on(Ab::SURGE, axe).until_cast();
    s.expect_effect(sb, Ef::DARK_SEER_SURGE);
    s.expect_no_effect(axe, Ef::DARK_SEER_SURGE);
}

#[test]
fn spirit_breaker_planar_pocket_redirects_enemy_targeted_item_dagon() {
    let (mut s, [sb, axe, lion]) = arena_of([
        me().shard(),
        Seat::rad(Hero::AXE).east(250),
        dire(Hero::LION, 500).item(Item::DAGON_2),
    ]);
    s.hero(sb)
        .cast_on(Ab::PLANAR_POCKET, axe)
        .until_effect(axe, Ef::PLANAR_POCKET_AURA);
    let mark = s.checkpoint();
    s.hero(lion).use_item_on(Item::DAGON_2, axe).until_cast();
    s.expect_damaged_by(sb, mark, sb, Item::DAGON_2);
    s.events_for(axe)
        .since(mark)
        .damaged(axe)
        .by(Item::DAGON_2)
        .assert_none();
}

#[test]
fn spirit_breaker_scepter_cascading_bash_deals_20_pct_damage_to_creeps() {
    let (mut s, [sb, axe]) = arena_of([
        me().level(18)
            .scepter()
            .skills(&[(Ab::GREATER_BASH, 4), (Ab::NETHER_STRIKE, 3)]),
        axe_at(200).held(),
    ]);
    s.create_creeps(sb, true, arena_east(330));
    let creep_ids: Vec<_> = s
        .view_of(sb)
        .units()
        .filter(|u| u.team == Team::Dire && u.kind == UnitKind::CreepMelee)
        .map(|u| u.id)
        .collect();
    assert!(!creep_ids.is_empty());
    let mark = s.checkpoint();
    s.hero(sb)
        .cast_on(Ab::NETHER_STRIKE, axe)
        .until_effect(axe, Ef::GREATER_BASH_KNOCKBACK);
    s.wait_effect_end(axe, Ef::GREATER_BASH_KNOCKBACK);
    let dmgs: Vec<i32> = creep_ids
        .iter()
        .flat_map(|&cid| {
            s.events_for(sb)
                .since(mark)
                .damaged_unit(cid)
                .by(Ab::GREATER_BASH)
                .amounts()
        })
        .collect();
    assert!(
        // L4 Bash deals 36% of hasted speed, with 20% reaching the creep.
        !dmgs.is_empty() && dmgs[0] == s.view(sb).move_speed.to_int() * 36 / 100 * 20 / 100,
        "creep_bash_dmgs={dmgs:?}"
    );
}

#[test]
fn skills_stop_cancels_charge_of_darkness() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [breaker, target]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .learn(Ab::CHARGE_OF_DARKNESS, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(1500).passive(),
    ])
    .build();
    s.hero(breaker)
        .cast_on(Ab::CHARGE_OF_DARKNESS, target)
        .until_cast();
    s.advance(166.ms());
    s.observe(breaker)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_true();
    s.hero(breaker).stop();
    s.advance(166.ms());
    s.observe(breaker)
        .has_effect(Ef::CHARGE_OF_DARKNESS)
        .assert_false();
}

/// Dota shows a cooldown while Spirit Breaker is charging. The cast returns
/// a zero cooldown at `crates/dotaoss_server/src/game/systems/spirit_breaker.rs:124`.
#[test]
fn dotaoss_bug_charge_of_darkness_shows_its_cooldown_during_the_charge() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::EffectId as Ef;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [spirit_breaker, foe]) = TestServer::arena([
        Seat::rad(HeroId::SPIRIT_BREAKER)
            .learn(Ab::CHARGE_OF_DARKNESS, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(450).passive(),
    ])
    .build();
    s.hero(spirit_breaker)
        .cast_on(Ab::CHARGE_OF_DARKNESS, foe)
        .until_effect(spirit_breaker, Ef::CHARGE_OF_DARKNESS);
    s.advance(100.ms());
    s.observe(spirit_breaker).phased.assert_true();
    s.observe(spirit_breaker)
        .ability(Ab::CHARGE_OF_DARKNESS)
        .cooldown
        .assert_gt(0.ms());
}
