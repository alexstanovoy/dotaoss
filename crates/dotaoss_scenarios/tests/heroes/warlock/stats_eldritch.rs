//! Base stats, fractional growth, and Eldritch Summoning innate tests for Warlock.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, Team, Vec2};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset, dist_units,
};

use super::fx;

#[test]
fn warlock_base_stats_and_eldritch_summoning_l1_imp_explosion() {
    // Warlock 7.42a (Intelligence): STR 22 (+2.4), AGI 10 (+1.0), INT 25 (+3.1), base armor 1,
    // dmg 27..37 (L1 avg 32 + 25 = 57), MS 300, range 600.
    // L1: HP 200+440=640, Mana 75+300=375, Armor 1+10/6=2.667.
    // Eldritch Summoning innate: level 1 at spawn; enemy dying under Shadow Word / Fatal Bonds / Upheaval
    // spawns a Minor Imp that chases nearby enemies and explodes (L1 imp_explode = 20 raw Magical -> 14.6 -> 15 on L1 Sven).
    // (L12 = 73 and L12 + Shard = 106 explosion scaling are verified in `legacy_non_vscript.rs` and live Dota 7029
    // with `SetAssignedHeroEntity`; the VScript exporter currently omits `SetAssignedHeroEntity`, leaving
    // `warlock_imp_explode` at base 20 raw unless assigned.)
    let (mut s, [warlock, victim, bystander]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(1)
            .at(ARENA_WEST)
            .skills(&[(Ab::SHADOW_WORD, 1)]),
        Seat::dire(HeroId::LION).level(1).east(300),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(620)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.advance(100.ms());
    s.observe(warlock).max_hp.assert_eq(640);
    s.observe(warlock).max_mana.assert_eq(375);
    s.observe(warlock).move_speed.assert_eq(fx(300));
    s.observe(warlock).armor.assert_in(Interval::data(
        "L1 Warlock armor 1 + 10/6 = 2.667",
        Fixed::from_ratio(264, 100)..=Fixed::from_ratio(270, 100),
    ));
    s.observe(warlock)
        .attack_damage
        .assert_in(Interval::data("L1 Warlock avg dmg 32 + 25 = 57", 57..=57));
    s.observe(warlock)
        .ability(Ab::ELDRITCH_SUMMONING)
        .level
        .assert_eq(1);

    // L1 Warlock + Shadow Word (250u AoE misses bystander at east(620) = 320u away!) -> kill victim ->
    // Minor Imp spawns at east(300), chases bystander & explodes for 20 * 0.73 = 14.6 -> 15 Magical dmg!
    s.set_hp(victim, 30);
    s.hero(warlock)
        .cast_on(Ab::SHADOW_WORD, victim)
        .until_cast();
    let m1 = s.checkpoint();
    s.hero(warlock).attack(victim);
    s.wait_death(victim);
    s.hero(warlock).stop();
    s.advance(2.5.s());
    s.observe_damage_since(m1, bystander)
        .assert_in(Interval::data(
            "L1 Minor Imp explosion on bystander Sven (20 * 0.73 = 14.6 -> 15)",
            14..=16,
        ));
}

#[test]
fn warlock_exact_fractional_growth_at_l11_and_l21() {
    // Probes fractional STR (+2.4) and INT (+3.1) growth at exact integer milestones L11 & L21!
    // L1:  STR 22 (HP 640),  AGI 10 (armor 2.667), INT 25 (Mana 375)
    // L11: STR 46 (HP 1120), AGI 20 (armor 4.333), INT 56 (Mana 747)
    // L21: STR 70 (HP 1600), AGI 30 (armor 6.000), INT 87 (Mana 1119)
    let (mut s, [warlock, _]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(600),
    ])
    .passive()
    .build();

    // Control: L1 exact stats.
    s.observe(warlock).max_hp.assert_eq(640);
    s.observe(warlock).max_mana.assert_eq(375);

    s.hero(warlock).level(11);
    s.advance(100.ms());
    s.observe(warlock).max_hp.assert_eq(1120);
    s.observe(warlock).max_mana.assert_eq(747);
    s.observe(warlock).armor.assert_in(Interval::data(
        "L11 Warlock armor = 1 + 20/6 = 4.333",
        Fixed::from_ratio(430, 100)..=Fixed::from_ratio(437, 100),
    ));

    s.hero(warlock).level(21);
    s.advance(100.ms());
    s.observe(warlock).max_hp.assert_eq(1600);
    s.observe(warlock).max_mana.assert_eq(1119);
    s.observe(warlock).armor.assert_in(Interval::data(
        "L21 Warlock armor = 1 + 30/6 = 6.000",
        Fixed::from_ratio(597, 100)..=Fixed::from_ratio(603, 100),
    ));
}

#[test]
fn warlock_eldritch_summoning_not_suppressed_by_break() {
    // Live Dota 7.42a (`7029`): `warlock_eldritch_summoning` has NO `IsBreakable=1`; when Warlock is Broken
    // by Nyx Vendetta (4s), killing a Shadow-Worded enemy STILL spawns a Minor Imp that explodes on `bystander`
    // for 15 Magical dmg (L1 `20 * 0.73 = 14.6`).
    // `dotaoss` (`warlock.rs` `on_death_warlock`) wrongly checks `!self.broken(owner)`, producing 0 damage.
    let (mut s, [warlock, victim, bystander, nyx]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(1)
            .item(ItemId::HEART)
            .skills(&[(Ab::SHADOW_WORD, 1)]),
        Seat::dire(HeroId::LION).level(1).east(300),
        Seat::dire(HeroId::SVEN)
            .level(1)
            .east(620)
            .item(ItemId::HEART),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .level(6)
            .offset(0, 140)
            .skills(&[(Ab::VENDETTA, 1)]),
    ])
    .passive()
    .build();

    // Control (passes in both engines): unbroken L1 Warlock spawns Minor Imp -> 15 dmg on bystander (east(620) = 320u > 250u SW AoE).
    s.set_hp(victim, 30);
    s.hero(warlock)
        .cast_on(Ab::SHADOW_WORD, victim)
        .until_cast();
    let m0 = s.checkpoint();
    s.hero(warlock).attack(victim);
    s.wait_death(victim);
    s.hero(warlock).stop();
    s.advance(2.5.s());
    s.observe_damage_since(m0, bystander)
        .assert_in(Interval::data(
            "Unbroken control: L1 Minor Imp deals 15 dmg (20 * 0.73)",
            14..=16,
        ));

    // Under Break (Nyx Vendetta, 4s): live Dota 7029 STILL spawns Minor Imp -> 15 dmg; dotaoss yields 0!
    s.hero(victim).respawn();
    s.advance(100.ms());
    s.hero(victim).at(arena_east(200)).move_to(arena_east(300));
    s.advance(500.ms());
    s.hero(victim).at(arena_east(300)).hold();
    s.set_hp(victim, 30);
    s.hero(warlock).refresh_hero(true, true);
    s.hero(warlock)
        .cast_on(Ab::SHADOW_WORD, victim)
        .until_cast();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(nyx).attack(warlock).until_hit_on(warlock);
    s.hero(nyx).stop();
    s.observe(warlock).broken.assert_true();
    let m1 = s.checkpoint();
    s.hero(warlock).attack(victim);
    s.wait_death(victim);
    s.hero(warlock).stop();
    s.advance(2.5.s());
    s.observe_damage_since(m1, bystander)
        .assert_in(Interval::data(
            "Under Break: L1 Minor Imp still spawns and deals 15 dmg in Dota 7029 (dotaoss: 0)",
            14..=16,
        ));
}

/// The living Minor Imps of `warlock`.
fn imps(s: &TestServer, warlock: SeatHandle) -> Vec<UnitHandle> {
    s.find_units(warlock, |unit| {
        unit.hp > 0
            && unit.summoned_by == Some(dotaoss_proto::Inflictor::Ability(Ab::ELDRITCH_SUMMONING))
    })
}

#[test]
#[ignore = "pv3 RED: no more than eight imps stand at once"]
fn every_creep_of_a_big_camp_dying_in_upheaval_raises_its_imp() {
    let (mut s, [warlock, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK).level(12).learn(Ab::UPHEAVAL, 4),
        Seat::dire(HeroId::SVEN).east(2500),
    ])
    .passive()
    .build();
    let creeps: Vec<_> = (0..12)
        .map(|at| {
            let spot = arena_offset(150 + 100 * (at % 4), 120 * (at / 4) - 120);
            s.spawn_demo_melee_creep(warlock, Team::Dire, spot)
        })
        .collect();
    s.hero(warlock)
        .cast_on(Ab::UPHEAVAL, arena_east(300))
        .until_cast();
    s.advance(300.ms());
    for &creep in &creeps {
        s.observe(creep).has_effect(Ef::UPHEAVAL).assert_true();
    }
    for &creep in &creeps {
        s.kill_credited(warlock, creep);
    }
    s.advance(100.ms());
    assert_eq!(imps(&s, warlock).len(), 12);
}

/// Kills a fresh enemy creep at `(dx, dy)` under Shadow Word, which raises one Minor Imp there.
fn raise_imp(s: &mut TestServer, warlock: SeatHandle, dx: i32, dy: i32) -> UnitHandle {
    let creep = s.spawn_demo_melee_creep(warlock, Team::Dire, arena_offset(dx, dy));
    s.hero(warlock)
        .refresh_hero(true, true)
        .cast_on(Ab::SHADOW_WORD, creep)
        .until_cast();
    s.advance(100.ms());
    s.kill_credited(warlock, creep);
    s.wait_spawn(warlock, "Minor Imp", |unit| {
        unit.summoned_by == Some(dotaoss_proto::Inflictor::Ability(Ab::ELDRITCH_SUMMONING))
    })
}

#[test]
#[ignore = "pv3 RED: an imp passes a near creep by for a farther hero"]
fn an_imp_goes_for_the_nearest_enemy_be_it_a_creep() {
    let (mut s, [warlock, hero]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(12)
            .learn(Ab::SHADOW_WORD, 4),
        Seat::dire(HeroId::SVEN)
            .offset(550, 620)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(warlock, Team::Dire, arena_offset(550, -400));
    let imp = raise_imp(&mut s, warlock, 550, 0);
    s.advance(0.7.s());
    let at = s.unit_view(imp).pos;
    assert!(
        at.y < arena_offset(0, -100).y,
        "the imp goes to the creep 400 units south, not to the hero 620 units north: {at:?}"
    );
    let _ = (creep, hero);
}

#[test]
#[ignore = "pv3 RED: an imp heeds no Fatal Bonds"]
fn an_imp_favors_a_fatally_bonded_hero_over_a_nearer_one() {
    let (mut s, [warlock, bonded, free]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(12)
            .learn(Ab::SHADOW_WORD, 4)
            .learn(Ab::FATAL_BONDS, 4),
        Seat::dire(HeroId::SVEN)
            .offset(550, 600)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE).offset(0, 2500).item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.hero(warlock)
        .cast_on(Ab::FATAL_BONDS, bonded)
        .until_effect(bonded, Ef::FATAL_BONDS);
    s.observe(free).has_effect(Ef::FATAL_BONDS).assert_false();
    s.hero(free).at(arena_offset(550, -500)).hold();
    let imp = raise_imp(&mut s, warlock, 550, 0);
    s.advance(0.6.s());
    let at = s.unit_view(imp).pos;
    assert!(
        at.y > arena_offset(0, 100).y,
        "the imp goes to the bonded hero 600 units north, not to the free one 500 south: {at:?}"
    );
}

#[test]
#[ignore = "pv3 RED: an imp explodes the moment it dies"]
fn an_imp_explodes_three_tenths_of_a_second_after_it_dies() {
    let (mut s, [warlock, foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(12)
            .learn(Ab::SHADOW_WORD, 4),
        Seat::dire(HeroId::SVEN)
            .offset(550, 600)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let imp = raise_imp(&mut s, warlock, 550, 0);
    let mark = s.checkpoint();
    s.wait_death(imp);
    s.advance(200.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ELDRITCH_SUMMONING)
        .assert_eq(0);
    s.advance(300.ms());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ELDRITCH_SUMMONING)
        .assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: an imp an ally kills does not explode"]
fn an_imp_denied_by_an_ally_explodes() {
    let (mut s, [warlock, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(12)
            .learn(Ab::SHADOW_WORD, 4),
        Seat::rad(HeroId::AXE).offset(-300, 300),
        Seat::dire(HeroId::SVEN)
            .offset(550, 300)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    let imp = raise_imp(&mut s, warlock, 550, 0);
    let mark = s.checkpoint();
    s.kill_credited(ally, imp);
    s.advance(0.6.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::ELDRITCH_SUMMONING)
        .assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: a Minor Imp stands beside a tower and does nothing"]
fn a_minor_imp_with_no_prey_marches_on_an_enemy_tower() {
    let (mut s, [warlock, _foe]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(18)
            .learn(Ab::SHADOW_WORD, 4),
        Seat::dire(HeroId::SVEN).east(-3000),
    ])
    .passive()
    .build();
    let tower = s.nearest_tower(warlock, Team::Dire, arena_east(0));
    let tower_pos = s.unit_view(tower).pos;
    s.hero(warlock)
        .at(tower_pos + Vec2::from_ints(-1500, 0))
        .stop();
    let creep =
        s.spawn_demo_melee_creep(warlock, Team::Dire, tower_pos + Vec2::from_ints(-1000, 0));
    s.hero(warlock).cast_on(Ab::SHADOW_WORD, creep).until_cast();
    s.advance(100.ms());
    s.kill_credited(warlock, creep);
    s.advance(200.ms());
    let imp = imps(&s, warlock)[0];
    let before = dist_units(s.unit_view(imp).pos, tower_pos);
    assert!(before > 500, "the imp starts {before} from the tower");
    s.advance(1.0.s());
    let after = dist_units(s.unit_view(imp).pos, tower_pos);
    assert!(
        after + 200 < before,
        "{before} to {after} units from the tower in a second"
    );
}

#[test]
#[ignore = "pv3 RED: a Spirit Bear takes a creep's half of the blast"]
fn a_minor_imp_hurts_a_spirit_bear_as_much_as_a_hero() {
    let bear_ability = dotaoss_core::ABILITIES
        .iter()
        .find(|ability| ability.key == "lone_druid_spirit_bear")
        .map(|ability| ability.id)
        .unwrap();
    let (mut s, [warlock, druid]) = TestServer::arena([
        Seat::rad(HeroId::WARLOCK)
            .level(18)
            .learn(Ab::SHADOW_WORD, 4),
        Seat::dire(HeroId::LONE_DRUID)
            .level(7)
            .max_abilities()
            .offset(2000, 2000),
    ])
    .passive()
    .build();
    s.hero(druid).cast(bear_ability).until_cast();
    let bear = s.wait_spawn(druid, "Spirit Bear", |unit| {
        unit.summoned_by == Some(dotaoss_proto::Inflictor::Ability(bear_ability))
    });
    s.unit(bear).at(arena_offset(600, 0)).hold();
    let raised = s.checkpoint();
    raise_imp(&mut s, warlock, 400, 0);
    s.advance(3.0.s());
    // 140 at level 18, a quarter of it resisted; a creep takes half of that.
    s.observe_damage_since(raised, bear)
        .by_ability(Ab::ELDRITCH_SUMMONING)
        .assert_gt(80);
}
