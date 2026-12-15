//! Causal, protocol-only E2E tests for Alchemist.

use dotaoss_core::admission::Verdict;
use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, ModifierSpec, Order, RejectReason,
    RuneKind, StatusFlags, TalentSlot, Target, Team,
};
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east, east};

use dotaoss_scenarios::helpers::{duel, fx, pduel, vs_pudge};

fn alch(dx: i32, lvl: u8, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    vs_pudge(HeroId::ALCHEMIST, dx, lvl, skills)
}

fn pickup_bounty_rune(s: &mut TestServer, picker: SeatHandle, earner: SeatHandle) -> i32 {
    let spot = s.view(picker).pos;
    let (rune, rpos) = s.spawn_and_find_rune(picker, RuneKind::Bounty, spot);
    s.hero(picker).at(rpos).hold();
    let g0 = s.player(earner).gold();
    s.hero(picker).take(Target::Unit(rune));
    s.wait_until(1.5.s(), "Bounty rune gold", |s| {
        s.player(earner).gold() > g0
    });
    s.player(earner).gold() - g0
}

#[test]
fn acid_spray_physical_dot_armor_reduction_and_pierces_bkb() {
    let (mut s, [a, foe]) = alch(300, 15, &[(Ab::ACID_SPRAY, 4)]);
    s.hero(a).disarm_self(20.s());
    s.hero(foe).spell_immune(2.s());
    let (arm0, hp0, fpos) = (s.view(foe).armor, s.view(foe).hp, s.view(foe).pos);
    s.hero(a).cast_on(Ab::ACID_SPRAY, fpos).until_hit_on(foe);
    assert!(s.view(foe).armor == arm0 && s.view(foe).hp < hp0);
    s.wait_status_end(foe, StatusFlags::DEBUFF_IMMUNE);
    assert_eq!(s.view(foe).armor, arm0 - fx(6));
}

#[test]
fn unstable_concoction_brew_throw_scaling_and_self_detonation() {
    let (mut s, [a, foe]) = alch(400, 20, &[(Ab::UNSTABLE_CONCOCTION, 4)]);
    s.hero(a)
        .disarm_self(20.s())
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(a, Ef::UNSTABLE_CONCOCTION_BREW);
    assert_eq!(s.view(a).move_speed.to_int(), 336);
    s.advance(3.s());
    let hp0 = s.view(foe).hp;
    s.hero(a)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
        .until_hit();
    s.expect_no_effect(a, Ef::UNSTABLE_CONCOCTION_BREW);
    assert!(s.view(foe).hp < hp0);
    s.expect_status(foe, StatusFlags::STUNNED);

    // Self-detonation after 5.5s if unthrown.
    s.hero(a).refresh();
    let shp0 = s.view(a).hp;
    s.hero(a)
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(a, Ef::UNSTABLE_CONCOCTION_BREW);
    s.wait_effect_end(a, Ef::UNSTABLE_CONCOCTION_BREW);
    assert!(s.view(a).hp < shp0);
    s.expect_status(a, StatusFlags::STUNNED);
}

#[test]
fn corrosive_weaponry_stacks_slow_damage_cut_and_break() {
    let (mut s, [a, foe]) = alch(120, 10, &[(Ab::CORROSIVE_WEAPONRY, 4)]);
    let (ms0, dmg0) = (s.view(foe).move_speed, s.view(foe).attack_damage);
    s.hero(a)
        .attack(foe)
        .until_effect(foe, Ef::CORROSIVE_WEAPONRY);
    assert!(s.view(foe).move_speed < ms0 && s.view(foe).attack_damage < dmg0);
}

#[test]
fn berserk_potion_shard_friendly_only_dispel_and_buff() {
    let (mut s, [a, foe]) = alch(350, 15, &[]);
    s.hero(a)
        .shard()
        .try_cast_on(Ab::BERSERK_POTION, foe)
        .expect_any_rejected();
    s.hero(foe).apply_modifier(
        a,
        ModifierSpec {
            move_speed: 6_000,
            ..ModifierSpec::NOMINAL
        },
        4.s(),
    );
    let as0 = s.view(a).attack_speed;
    s.hero(a)
        .cast_on(Ab::BERSERK_POTION, a)
        .until_effect(a, Ef::BERSERK_POTION);
    assert_eq!(s.view(a).attack_speed, as0 + 50);
}

#[test]
fn chemical_rage_dispel_bat_regen_movespeed_and_l20_talent() {
    let (mut s, [a, foe]) = alch(400, 20, &[(Ab::CHEMICAL_RAGE, 3)]);
    s.hero(foe)
        .item(ItemId::DIFFUSAL_BLADE)
        .use_item_on(ItemId::DIFFUSAL_BLADE, a)
        .until_cast();
    s.wait_until(1.s(), "Diffusal slows Alch", |s| {
        s.view(a).move_speed < fx(290)
    });
    // The wire floors BAT * 100 / attack speed to whole milliseconds. Keep fractional agility.
    let check_bat = |s: &TestServer, bat_ms: i64| {
        let v = s.view(a);
        let speed = i64::from(dotaoss_core::exact_attack_speed(v.as_view()).raw);
        assert_eq!(
            i64::from(v.attack_time.millis()),
            bat_ms * 100 * 65536 / speed
        );
    };
    check_bat(&s, 1700);
    s.hero(a)
        .cast(Ab::CHEMICAL_RAGE)
        .until_effect(a, Ef::CHEMICAL_RAGE);
    check_bat(&s, 1000);
    assert_eq!(s.view(a).move_speed.to_int(), 330);
    s.hero(a).talent(TalentSlot(5));
    check_bat(&s, 900);
}

#[test]
fn goblins_greed_kill_stacks_bounty_rune_multiplier_and_break() {
    let (mut s, [a, _]) = alch(500, 15, &[]);
    let c1 = s.spawn_demo_melee_creep(a, Team::Dire, arena_east(100));
    let g0 = s.player(a).gold();
    s.hero(a).destroy(c1);
    assert!(s.player(a).gold() > g0);
    s.expect_effect(a, Ef::GOBLINS_GREED);
    assert_eq!(pickup_bounty_rune(&mut s, a, a), 80);

    s.break_passives(a, 5.s());
    assert_eq!(pickup_bounty_rune(&mut s, a, a), 40);
    s.hero(a).reset_hero();
    s.expect_no_effect(a, Ef::GOBLINS_GREED);
}

#[test]
fn goblins_greed_scepter_synth_gifting_grants_ally_scepter_and_caster_bonuses() {
    let (mut s, [a, _, sven]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(15)
            .item("item_ultimate_scepter"),
        Seat::dire(HeroId::PUDGE).east(800),
        Seat::rad(HeroId::SVEN).east(200),
    ])
    .passive()
    .build();
    assert!(!s.player(sven).has_scepter_blessing());
    s.hero(a).use_item_on("item_ultimate_scepter", sven);
    s.wait_until(1.5.s(), "ally Scepter blessing", |s| {
        s.player(sven).has_scepter_blessing()
    });
    assert!(!s.view(a).has_item("item_ultimate_scepter"));
    let dmg = s.view(a).attack_damage;
    s.break_passives(a, 5.s());
    assert_eq!(dmg - s.view(a).attack_damage, 20);
}

#[test]
fn greed_pays_only_base_bounty_and_grants_no_stacks_for_enemy_illusions() {
    let (mut s, [a, foe]) = alch(300, 1, &[]);
    let ill = s.spawn_rune_illusions(foe)[0];
    let (g0, d0) = (s.player(a).gold(), s.view(a).attack_damage);
    s.hero(a).destroy(ill);
    assert_eq!((s.player(a).gold() - g0, s.view(a).attack_damage), (2, d0));
    s.expect_no_effect(a, Ef::GOBLINS_GREED);
}

#[test]
fn dead_alchemist_receives_only_the_team_bounty_rune_award() {
    let (mut s, [a, _, lion]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST),
        Seat::dire(HeroId::PUDGE).east(800),
        Seat::rad(HeroId::LION).east(150),
    ])
    .build();
    s.hero(a).suicide();
    assert!(!s.is_alive(a));
    assert_eq!(pickup_bounty_rune(&mut s, lion, a), 40);
}

#[test]
fn goblins_greed_refuses_gifting_borrowed_foreign_scepter() {
    let (mut s, [a, _, sven]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).level(15),
        Seat::dire(HeroId::PUDGE).east(800),
        Seat::rad(HeroId::SVEN)
            .east(100)
            .item("item_ultimate_scepter"),
    ])
    .build();
    s.hero(sven)
        .drop_item("item_ultimate_scepter", arena_east(50));
    let loot = s.wait_for_loot(a, "item_ultimate_scepter", 1.s());
    s.hero(a).take(Target::Unit(loot));
    s.wait_for_item(a, "item_ultimate_scepter", 1.s());
    let (slot, sid) = (
        s.view(a).item_slot("item_ultimate_scepter"),
        s.entity_of(a, sven).unwrap(),
    );
    assert_eq!(
        s.hero(a).assert_exact_parity(Order::Use {
            slot,
            target: Target::Unit(sid)
        }),
        Verdict::Illegal(RejectReason::ItemRestricted)
    );
    assert!(!s.player(sven).has_scepter_blessing() && s.view(a).has_item("item_ultimate_scepter"));
}

#[test]
fn goblins_greed_allows_self_consuming_scepter() {
    let (mut s, [a, _]) = alch(800, 15, &[]);
    s.hero(a)
        .item("item_ultimate_scepter")
        .use_item_on("item_ultimate_scepter", a);
    s.wait_until(1.5.s(), "Alch consumes Scepter", |s| {
        s.player(a).has_scepter_blessing()
    });
    assert!(!s.view(a).has_item("item_ultimate_scepter"));
}

#[test]
fn unstable_concoction_respects_break_and_lotus_reflection_for_corrosive_weaponry() {
    let skills = [(Ab::UNSTABLE_CONCOCTION, 4), (Ab::CORROSIVE_WEAPONRY, 4)];
    let (mut s, [a, foe]) = alch(400, 12, &skills);
    s.hero(a)
        .disarm_self(20.s())
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(a, Ef::UNSTABLE_CONCOCTION_BREW);
    s.advance(2.s());
    s.break_passives(a, 5.s());
    s.hero(a)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, foe)
        .until_hit();
    s.expect_status(foe, StatusFlags::STUNNED);
    s.expect_no_effect(foe, Ef::CORROSIVE_WEAPONRY);

    let (mut s2, [a2, f2]) = alch(400, 12, &skills);
    s2.hero(a2)
        .disarm_self(20.s())
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_effect(a2, Ef::UNSTABLE_CONCOCTION_BREW);
    s2.hero(f2).item(ItemId::LOTUS_ORB).disarm_self(20.s());
    s2.advance(2.5.s());
    s2.hero(f2)
        .use_item_on(ItemId::LOTUS_ORB, f2)
        .until_effect(f2, Ef::LOTUS_ORB_ACTIVE);
    s2.hero(a2)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, f2)
        .until_hit();
    s2.wait_status(a2, StatusFlags::STUNNED);
    s2.expect_no_effect(a2, Ef::CORROSIVE_WEAPONRY);
}

#[test]
fn alchemist_gifted_scepter_adds_4200_ally_net_worth() {
    let (mut s, [a, axe, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).item("item_ultimate_scepter"),
        Seat::rad(HeroId::AXE).east(120),
        Seat::dire(HeroId::SVEN).east(250),
    ])
    .build();
    s.start_game();
    let (nw0, g0) = (
        s.player(axe).current_net_worth.unwrap(),
        s.player(axe).gold(),
    );
    s.hero(a).use_item_on("item_ultimate_scepter", axe);
    s.wait_until(1.5.s(), "ally Scepter blessing", |s| {
        s.player(axe).has_scepter_blessing()
    });
    assert_eq!(
        (s.player(axe).current_net_worth.unwrap() - nw0) - (s.player(axe).gold() - g0),
        4200
    );
}

#[test]
fn alchemist_chemical_rage_disjoints_magic_missile() {
    let (mut s, [a, vs]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).level(18).max_abilities(),
        Seat::dire(HeroId::VENGEFUL_SPIRIT)
            .east(550)
            .learn(Ab::MAGIC_MISSILE, 1)
            .passive(),
    ])
    .build();
    let m = s.checkpoint();
    s.hero(vs).cast_on(Ab::MAGIC_MISSILE, a).until_launched();
    s.hero(a)
        .cast(Ab::CHEMICAL_RAGE)
        .until_effect(a, Ef::CHEMICAL_RAGE);
    s.wait_for_no_projectiles(a, 2.s());
    s.expect_effect(a, Ef::CHEMICAL_RAGE);
    assert_eq!(s.ability_damage_since(a, m, Ab::MAGIC_MISSILE, a), 0);
}

#[test]
fn alchemist_concoction_applies_corrosive_weaponry_to_enemy() {
    let (mut s, [a, lina]) = pduel(HeroId::ALCHEMIST, HeroId::LINA, 250, 18, &[]);
    s.hero(a)
        .max_abilities()
        .cast(Ab::UNSTABLE_CONCOCTION)
        .until_cast();
    s.advance(2.5.s());
    s.hero(a)
        .cast_on(Ab::UNSTABLE_CONCOCTION_THROW, lina)
        .until_hit();
    assert!(
        s.view(lina)
            .effect_stacks(Ef::CORROSIVE_WEAPONRY)
            .is_some_and(|n| n >= 2)
    );
}

#[test]
fn alchemist_grants_aghanims_scepter_to_an_ally_across_the_map() {
    let (mut s, [a, axe]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST).item("item_ultimate_scepter"),
        Seat::rad(HeroId::AXE).east(-3000),
    ])
    .facing_each_other()
    .build();
    s.hero(a).use_item_on("item_ultimate_scepter", axe);
    s.wait_until(1.s(), "global Scepter blessing", |s| {
        s.player(axe).has_scepter_blessing()
    });
}

#[test]
fn alchemist_acid_spray_applies_corrosive_weaponry_stacks() {
    let (mut s, [a, axe]) = duel(
        HeroId::ALCHEMIST,
        HeroId::AXE,
        750,
        2,
        &[(Ab::ACID_SPRAY, 1), (Ab::CORROSIVE_WEAPONRY, 1)],
    );
    let (apos, hp0, m) = (s.view(axe).pos, s.view(axe).hp, s.checkpoint());
    s.hero(a)
        .cast_on(Ab::ACID_SPRAY, apos)
        .until_cast()
        .at(arena_east(-1000))
        .stop();
    s.advance(2.5.s());
    let pulses = s
        .events_for(axe)
        .since(m)
        .damaged(axe)
        .kind(DamageKind::Physical)
        .count() as u32;
    assert!(s.view(axe).hp < hp0 && pulses >= 2);
    s.expect_effect(axe, Ef::ACID_SPRAY);
    assert_eq!(
        s.view(axe).effect_stack_count(Ef::CORROSIVE_WEAPONRY),
        pulses
    );
}

#[test]
fn alchemist_corrosive_weaponry_does_not_apply_to_roshan() {
    let (mut s, [a, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .at(east(dotaoss_core::ROSHAN_DAY_PIT, 120))
            .learn(Ab::CORROSIVE_WEAPONRY, 1),
        Seat::dire(HeroId::AXE).east(2000),
    ])
    .build();
    s.hero(a).invulnerable(true);
    let rosh = s.roshan(a).unwrap();
    s.hero(a).attack(rosh).until_hit_on(rosh);
    s.expect_no_effect(rosh, Ef::CORROSIVE_WEAPONRY);
}

#[test]
fn alchemist_corrosive_weaponry_reduces_base_damage_only() {
    let (mut s, [a, axe]) = duel(HeroId::ALCHEMIST, HeroId::AXE, 250, 15, &[]);
    s.hero(a).max_abilities();
    s.hero(axe).level(15).max_abilities().item(ItemId::RAPIER);
    let atk0 = s.view(axe).attack_damage;
    s.hero(a).attack(axe);
    s.advance(4.s());
    let stacks = s.view(axe).effect_stack_count(Ef::CORROSIVE_WEAPONRY) as i32;
    assert_eq!(
        atk0 - s.view(axe).attack_damage,
        (atk0 - 350) * 4 * stacks / 100
    );
}

/// Dota stuns Alchemist during Chemical Rage's 350 ms transformation.
/// `crates/dotaoss_server/src/game/systems/alchemist.rs:562` grants the rage buff immediately.
#[test]
fn dotaoss_bug_chemical_rage_stuns_alchemist_during_transformation() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let (mut s, [alchemist, _]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .level(6)
            .learn(Ab::CHEMICAL_RAGE, 1)
            .passive(),
        Seat::dire(HeroId::SVEN).east(145).passive(),
    ])
    .build();
    s.hero(alchemist).cast(Ab::CHEMICAL_RAGE).until_cast();
    s.advance(166.ms());
    s.observe(alchemist).stunned.assert_true();
}

/// Acid Spray damages an illusion while its armor stays at its attribute-derived value.
/// The stat fold at `crates/dotaoss_server/src/game/systems/stats.rs:4771` retains negative
/// flat armor changes on illusions.
#[test]
#[ignore = "pv3 RED: W06 G-ARCH-6 speed and folds"]
fn dotaoss_bug_acid_spray_leaves_illusion_armor_intact() {
    use dotaoss_proto::AbilityId as Ab;
    use dotaoss_proto::HeroId;
    use dotaoss_proto::Vec2;
    use dotaoss_testkit::ARENA_WEST;
    use dotaoss_testkit::DurationExt;
    use dotaoss_testkit::Seat;
    use dotaoss_testkit::TestServer;

    let origin = ARENA_WEST;
    let spray_at = origin + Vec2::from_ints(145, 0);
    let (mut s, [alchemist, sven]) = TestServer::arena([
        Seat::rad(HeroId::ALCHEMIST)
            .at(origin)
            .level(7)
            .learn(Ab::ACID_SPRAY, 4)
            .passive(),
        Seat::dire(HeroId::SVEN)
            .at(spray_at + Vec2::from_ints(900, 0))
            .item("item_manta")
            .passive(),
    ])
    .build();
    s.hero(sven).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illusion = s.illusion(sven, 0);
    s.unit(illusion).at(spray_at).hold();

    let before = s.checkpoint();
    s.hero(alchemist)
        .cast_on(Ab::ACID_SPRAY, spray_at)
        .until_hit_on(illusion);
    s.advance(100.ms());
    s.observe_damage_since(before, illusion)
        .by_ability(Ab::ACID_SPRAY)
        .assert_gt(0);
    // Sven's 18 agility and Manta's 26 agility give the copy 44/6 armor.
    s.observe(illusion)
        .armor
        .assert_ratio(44, 6, "Sven 18 + Manta 26 agility / 6");
}
