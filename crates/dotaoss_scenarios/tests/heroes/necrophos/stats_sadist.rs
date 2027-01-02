//! Base stats, fractional stat growth, and Sadist innate tests for Necrophos.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset,
};

use super::fx;

#[test]
fn necrophos_base_stats_and_sadist_hero_kill_l10l_duration_and_break() {
    // Necrophos 7.42a (Intelligence): STR 18 (+2.3), AGI 12 (+1.3), INT 23 (+2.7), base armor 2,
    // dmg 26..30 (L1 avg 28 + 23 = 51), MS 280, range 500, base HP regen 0.25 + 1.8 = 2.05, mana regen 1.15.
    // L1: HP 200+360=560, Mana 75+276=351, Armor 2+12/6=4.0.
    // Sadist innate (breakable): 3.3 + 0.2/lvl HP/s & MP/s per stack, 4x stacks on hero kill, 8s (+2s L10L `TalentSlot::of::<0>()` = 10s).
    let (mut s, [necro, victim, nyx]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION).level(1).east(350),
        Seat::dire(HeroId::NYX_ASSASSIN)
            .level(6)
            .offset(0, 140)
            .skills(&[(Ab::VENDETTA, 1)]),
    ])
    .passive()
    .build();

    s.advance(100.ms());
    s.observe(necro).max_hp.assert_eq(560);
    s.observe(necro).max_mana.assert_eq(351);
    s.observe(necro).move_speed.assert_eq(fx(280));
    s.observe(necro).armor.assert_in(Interval::data(
        "L1 Necrophos armor 2 + 12/6 = 4.0",
        Fixed::from_ratio(398, 100)..=Fixed::from_ratio(402, 100),
    ));
    s.observe(necro)
        .attack_damage
        .assert_in(Interval::data("L1 Necrophos avg dmg 28 + 23 = 51", 49..=53));

    // Level 10 + Heart (so max_hp > 1500) + Soul Booster (so max_mana > 1000) to cleanly measure Sadist regen!
    // At L10: base HP regen ~4 + Heart ~30? Wait: don't equip Heart (huge HP regen!). Use 2 Vitality Boosters (+500 HP)
    // and 2 Energy Boosters (+500 mana) -> 0 bonus HP/mana regen!
    // L10 Necro: STR ~38.7 (base HP regen ~4.1 HP/s), INT ~47.3 (base mana regen ~2.4 MP/s).
    // Hero kill = 4 stacks: 4 * (3.3 + 0.2*10) = 21.2 HP/s & 21.2 MP/s (or 4 * 5.1 = 20.4 if (lvl-1)).
    // Over 3.0s: HP gains ~4.1*3 + ~21*3 = ~75 HP, Mana gains ~2.4*3 + ~21*3 = ~70 MP!
    s.hero(necro)
        .level(10)
        .item(ItemId::VITALITY_BOOSTER)
        .item(ItemId::VITALITY_BOOSTER)
        .item("item_energy_booster")
        .item("item_energy_booster");
    s.advance(100.ms());

    // Kill victim credited to Necro cleanly (triggers 4x hero Sadist stacks)!
    s.kill_credited(necro, victim);
    s.wait_death(victim);
    s.advance(100.ms());
    s.observe(necro)
        .has_effect(Ef::NECROPHOS_SADIST_COUNTER)
        .assert_true();

    // Measure 3.0s of Sadist regen (HP 400 -> ~475, Mana 200 -> ~270)!
    s.set_hp(necro, 400);
    s.set_mana(necro, 200);
    s.advance(3.0.s());
    s.observe(necro).hp.assert_in(Interval::data(
        "L10 Sadist 4x hero stacks + base regen over 3s: 400 -> ~475",
        465..=488,
    ));
    s.observe(necro).mana.assert_in(Interval::data(
        "L10 Sadist 4x hero stacks + base mana regen over 3s: 200 -> ~270",
        260..=280,
    ));

    // Base duration = 8.0s: still active at +7.0s (4.0s more), expired at +8.8s (1.8s more)!
    s.advance(4.0.s());
    s.observe(necro)
        .has_effect(Ef::NECROPHOS_SADIST_COUNTER)
        .assert_true();
    s.advance(1.8.s());
    s.observe(necro)
        .has_effect(Ef::NECROPHOS_SADIST_COUNTER)
        .assert_false();

    // Break (Nyx Vendetta) prevents gaining new Sadist stacks on kill!
    s.hero(victim).respawn();
    s.advance(100.ms());
    s.hero(victim).at(arena_east(450)).move_to(arena_east(350));
    s.advance(400.ms());
    s.hero(victim).at(arena_east(350)).hold();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(nyx).attack(necro).until_hit_on(necro);
    s.hero(nyx).stop();
    s.observe(necro).broken.assert_true();
    s.kill_credited(necro, victim);
    s.wait_death(victim);
    s.advance(100.ms());
    s.observe(necro)
        .has_effect(Ef::NECROPHOS_SADIST_COUNTER)
        .assert_false();

    // Wait for Break to end, learn L10L (`TalentSlot::of::<0>()` +2s -> 10s Sadist duration)!
    s.advance(4.5.s());
    s.hero(victim).respawn();
    s.advance(100.ms());
    s.hero(victim).at(arena_east(450)).move_to(arena_east(350));
    s.advance(400.ms());
    s.hero(victim).at(arena_east(350)).hold();
    s.hero(necro).talent(TalentSlot::of::<0>());
    s.kill_credited(necro, victim);
    s.wait_death(victim);
    // Active at +9.0s (> 8s base!), expired at +10.8s!
    s.advance(9.0.s());
    s.observe(necro)
        .has_effect(Ef::NECROPHOS_SADIST_COUNTER)
        .assert_true();
    s.advance(1.8.s());
    s.observe(necro)
        .has_effect(Ef::NECROPHOS_SADIST_COUNTER)
        .assert_false();
}

#[test]
fn necrophos_exact_fractional_growth_at_l11_and_l21() {
    // Probes fractional STR (+2.3), AGI (+1.3), INT (+2.7) at exact integer milestones L11 & L21:
    // L1:  STR 18 (HP 560),  AGI 12 (armor 4.000), INT 23 (Mana 351)
    // L11: STR 41 (HP 1020), AGI 25 (armor 6.167), INT 50 (Mana 675)
    // L21: STR 64 (HP 1480), AGI 38 (armor 8.333), INT 77 (Mana 999)
    let (mut s, [necro, _]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(600),
    ])
    .passive()
    .build();

    // Control: L1 exact stats.
    s.observe(necro).max_hp.assert_eq(560);
    s.observe(necro).max_mana.assert_eq(351);

    s.hero(necro).level(11);
    s.advance(100.ms());
    s.observe(necro).max_hp.assert_eq(1020);
    s.observe(necro).max_mana.assert_eq(675);
    s.observe(necro).armor.assert_in(Interval::data(
        "L11 Necro armor = 2 + 25/6 = 6.167",
        Fixed::from_ratio(614, 100)..=Fixed::from_ratio(620, 100),
    ));

    s.hero(necro).level(21);
    s.advance(100.ms());
    s.observe(necro).max_hp.assert_eq(1480);
    s.observe(necro).max_mana.assert_eq(999);
    s.observe(necro).armor.assert_in(Interval::data(
        "L21 Necro armor = 2 + 38/6 = 8.333",
        Fixed::from_ratio(830, 100)..=Fixed::from_ratio(837, 100),
    ));
}

#[test]
fn necrophos_sadist_innate_reports_level_1_at_spawn() {
    // Live Dota 7029 reports `ability(Ab::SADIST).level == 1` at L1 spawn.
    let (mut s, [necro, _]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS).level(1),
        Seat::dire(HeroId::SVEN).level(1).east(600),
    ])
    .passive()
    .build();

    s.advance(100.ms());
    s.observe(necro).max_hp.assert_eq(560);
    s.observe(necro).ability(Ab::SADIST).level.assert_eq(1);
}

#[test]
fn sadist_grants_a_stack_when_necrophos_denies_an_allied_creep() {
    // Live Dota 7029: denying an allied lane creep grants 1 Sadist stack (+3.5 HP/s & MP/s at L1),
    // identical to killing an enemy lane creep.
    let (mut s, [necro, _]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(1)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN).east(1000).passive(),
    ])
    .build();

    // Control: killing an enemy lane creep grants Sadist.
    let enemy_creep = s.spawn_demo_melee_creep(necro, dotaoss_proto::Team::Dire, arena_east(200));
    s.unit(enemy_creep).hold().set_vitals(Some(10), None);
    s.hero(necro).attack(enemy_creep).until_hit_on(enemy_creep);
    s.advance(200.ms());
    s.observe(necro)
        .has_effect(Ef::NECROPHOS_SADIST_COUNTER)
        .assert_true();
    s.advance(8.5.s());
    s.observe(necro)
        .has_effect(Ef::NECROPHOS_SADIST_COUNTER)
        .assert_false();

    // Deny an allied lane creep (<50% HP) with a real attack -> must grant Sadist!
    let ally_creep = s.spawn_demo_melee_creep(necro, dotaoss_proto::Team::Radiant, arena_east(200));
    s.unit(ally_creep).hold().set_vitals(Some(10), None);
    s.hero(necro).attack(ally_creep).until_hit_on(ally_creep);
    s.advance(200.ms());
    s.observe(ally_creep).alive.assert_false();
    s.observe(necro)
        .has_effect(Ef::NECROPHOS_SADIST_COUNTER)
        .assert_true();
}

fn rad(hero: HeroId) -> Seat {
    Seat::rad(hero).held().no_auto_attack()
}

fn dire(hero: HeroId) -> Seat {
    Seat::dire(hero).held().no_auto_attack()
}

/// The two images of a fresh Manta Style.
fn manta_images(s: &mut TestServer, owner: SeatHandle) -> [UnitHandle; 2] {
    s.hero(owner).use_item(ItemId::MANTA).until_cast();
    s.advance(0.25.s());
    [s.illusion(owner, 0), s.illusion(owner, 1)]
}

/// Live: an illusion killed by Necrophos leaves him without a stack, a creep gives one.
#[test]
fn sadist_gives_nothing_for_an_illusion() {
    let (mut s, [necrophos, foe]) = TestServer::arena([
        rad(HeroId::NECROPHOS).level(10),
        dire(HeroId::AXE).level(1).east(300).item(ItemId::MANTA),
    ])
    .build();
    let [image, _] = manta_images(&mut s, foe);
    s.unit(image).at(arena_offset(500, 0)).hold();
    s.unit(image).set_vitals(Some(10), None);
    s.hero(necrophos).attack(image);
    s.advance(1.5.s());
    s.observe(image).alive.assert_false();
    s.observe(necrophos)
        .has_effect(Ef::NECROPHOS_SADIST_COUNTER)
        .assert_false();

    // Control: a plain enemy lane creep grants one stack.
    let creep = s.spawn_demo_melee_creep(necrophos, dotaoss_proto::Team::Dire, arena_east(350));
    s.unit(creep).hold();
    s.unit(creep).set_vitals(Some(10), None);
    s.hero(necrophos).attack(creep);
    s.advance(1.5.s());
    s.observe(creep).alive.assert_false();
    assert_eq!(
        s.view(necrophos)
            .effect_stacks(Ef::NECROPHOS_SADIST_COUNTER),
        Some(1)
    );
}

fn bear_at(s: &mut TestServer, druid: SeatHandle, east: i32) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(east)).hold();
    bear
}

/// Live: four stacks for a Spirit Bear, as for a hero; one for a golem.
#[test]
fn sadist_counts_a_spirit_bear_as_a_hero() {
    let (mut s, [necrophos, druid]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS).level(10),
        Seat::dire(HeroId::LONE_DRUID).east(1300).level(10),
    ])
    .passive()
    .build();
    let bear = bear_at(&mut s, druid, 300);
    s.kill_unit_attributed(necrophos, bear);
    s.advance(200.ms());
    assert_eq!(
        s.view(necrophos)
            .effect_stacks(Ef::NECROPHOS_SADIST_COUNTER),
        Some(4)
    );
}
