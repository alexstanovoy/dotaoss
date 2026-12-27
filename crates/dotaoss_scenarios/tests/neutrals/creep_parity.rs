//! Dota 7.42a (`build 7029`) VScript-verifiable parity scenarios for:
//! - Kobold Soldier / Tunneler (`npc_dota_neutral_kobold_tunneler`)
//! - Warpine Raider (`npc_dota_neutral_warpine_raider`)
//! - Hill Troll Priest (`npc_dota_neutral_forest_troll_high_priest`, `forest_troll_high_priest_heal`,
//!   `forest_troll_high_priest_heal_amp_aura`, `creep_piercing`).

use dotaoss_core::{NeutralAbility, NeutralKind};
use dotaoss_proto::{AbilityId as Ab, DamageKind, Fixed, HeroId, ItemId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, arena_offset,
};

fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

// =============================================================================
// 1. Warpine Raider (`npc_dota_neutral_warpine_raider`)
// =============================================================================

#[test]
fn warpine_raider_base_stats_match_7029() {
    let (mut s, [rad, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).east(-400),
        Seat::dire(HeroId::LION).east(300).level(1),
    ])
    .passive()
    .build();

    let wr = s.spawn_demo_neutral_at(rad, NeutralKind::WarpineRaider, ARENA_WEST);
    s.unit(wr).hold();
    s.advance(100.ms());

    // Base stats from 7029 npc_units.txt: 850 HP, 300 mana, 6 armor, 30% MR, 310 MS.
    s.observe(wr).max_hp.assert_eq(850);
    s.observe(wr).max_mana.assert_eq(300);
    s.observe(wr).armor.assert_eq(fx(6));
    s.observe(wr).move_speed.assert_eq(fx(310));
    let m_mr = s.checkpoint();
    s.hero(foe).hit(wr, 100, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_mr, wr).assert_eq(70);
}

// =============================================================================
// 2. Hill Troll Priest (`npc_dota_neutral_forest_troll_high_priest`)
// =============================================================================

#[test]
fn forest_troll_high_priest_base_stats_heal_piercing_and_aura_break() {
    let (mut s, [omni, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(7)
            .learn(Ab::PURIFICATION, 4)
            .east(-600)
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::rad(HeroId::PUDGE).east(220).level(1),
        Seat::dire(HeroId::LION)
            .east(380)
            .level(1)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    let priest = s.spawn_demo_neutral_at(omni, NeutralKind::ForestTrollHighPriest, ARENA_WEST);
    s.unit(priest).hold();
    s.advance(100.ms());

    // Base stats from 7029 npc_units.txt: 450 HP, 500 mana, 0 armor, 290 MS.
    s.observe(priest).max_hp.assert_eq(450);
    s.observe(priest).max_mana.assert_eq(500);
    s.observe(priest).armor.assert_eq(fx(0));
    s.observe(priest).move_speed.assert_eq(fx(290));

    // Dominate High Priest -> check Heal (100 base * 1.15 own Heal Amp Aura = 115, 60 mana, 10s CD).
    s.hero(omni)
        .at(arena_east(-150))
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, priest)
        .until_cast();
    s.advance(200.ms());
    s.unit(priest).at(ARENA_WEST).hold();

    let heal_ab = NeutralAbility::Heal.id();
    s.hero(ally).set_vitals(Some(200), None);
    let ally_hp0 = s.observe(ally).hp;
    s.unit(priest).cast_on(heal_ab, ally).until_cast();
    s.advance(200.ms());
    s.observe(priest).mana.assert_in(Interval::data(
        "High Priest Heal 60 mana (500 - 60)",
        438..=444,
    ));
    s.observe(priest)
        .ability(heal_ab)
        .cooldown
        .assert_in(Interval::data(
            "High Priest Heal 10s CD",
            9.5.s()..=10.1.s(),
        ));
    (s.observe(ally).hp - ally_hp0).assert_in(Interval::data(
        "High Priest Heal 100 * 1.15 own aura = 115 (+0.7s regen)",
        114..=120,
    ));

    // Piercing attack (with Dominator +25 base dmg -> 53..59 avg 56):
    //   -50% vs Hero (56 * 0.5 * 0.8475 vs L1 Lion = 22..30)
    //   +50% vs Creep (56 * 1.5 * 0.8929 vs 2-armor melee creep = 70..88).
    let creep = s.spawn_demo_melee_creep(omni, Team::Dire, arena_offset(250, 180));
    s.unit(creep).hold();
    let m_hero = s.checkpoint();
    s.unit(priest).attack(foe).until_hit_on(foe);
    s.unit(priest).hold();
    s.observe_damage_since(m_hero, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Dominated Piercing -50% vs L1 Lion hero = 22..30",
            22..=30,
        ));

    let m_cr = s.checkpoint();
    s.unit(priest).attack(creep).until_hit_on(creep);
    s.unit(priest).hold();
    s.observe_damage_since(m_cr, creep)
        .by_attack()
        .assert_in(Interval::data(
            "Dominated Piercing +50% vs Dire melee creep = 70..88",
            70..=88,
        ));

    // Heal Amp Aura +15% boosts Omniknight Purification (300 -> 345), and Break disables the aura (300)!
    s.hero(ally).set_vitals(Some(200), None);
    let p1_hp0 = s.observe(ally).hp;
    s.hero(omni).cast_on(Ab::PURIFICATION, ally).until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - p1_hp0).assert_in(Interval::data(
        "Omniknight + High Priest aura Purification = 345",
        343..=349,
    ));

    // Break High Priest -> aura stops boosting Purification (300)!
    s.unit(priest).break_passives(3.s());
    s.advance(700.ms());
    s.hero(omni).refresh_hero(true, true);
    s.hero(ally).set_vitals(Some(200), None);
    let p2_hp0 = s.observe(ally).hp;
    s.hero(omni).cast_on(Ab::PURIFICATION, ally).until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - p2_hp0).assert_in(Interval::data(
        "Broken High Priest aura gives 0% -> Purification = 300",
        298..=304,
    ));
}

#[test]
fn forest_troll_high_priest_heal_amp_aura_stacks_with_holy_locket() {
    let (mut s, [omni, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::OMNIKNIGHT)
            .level(7)
            .learn(Ab::PURIFICATION, 4)
            .items([ItemId::HELM_OF_THE_DOMINATOR, ItemId::HOLY_LOCKET]),
        Seat::rad(HeroId::PUDGE).east(220).level(1),
        Seat::dire(HeroId::LION).east(1500).level(1),
    ])
    .passive()
    .build();

    // Control: Omniknight with Holy Locket (+10% passive heal amp) heals 300 * 1.10 = 330.
    s.hero(ally).set_vitals(Some(200), None);
    let ctrl_hp0 = s.observe(ally).hp;
    s.hero(omni).cast_on(Ab::PURIFICATION, ally).until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - ctrl_hp0).assert_in(Interval::data(
        "Control: Holy Locket (+10%) Purification = 330",
        328..=334,
    ));

    // Dominate High Priest (+15% outgoing heal amp) next to Omniknight -> stacks with Holy Locket!
    let priest = s.spawn_demo_neutral_at(
        omni,
        NeutralKind::ForestTrollHighPriest,
        arena_offset(0, 140),
    );
    s.unit(priest).hold();
    s.hero(omni)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, priest)
        .until_cast();
    s.advance(600.ms());

    s.hero(omni).refresh_hero(true, true);
    s.hero(ally).set_vitals(Some(200), None);
    let both_hp0 = s.observe(ally).hp;
    s.hero(omni).cast_on(Ab::PURIFICATION, ally).until_cast();
    s.advance(100.ms());
    // Additive (10% + 15% = 25% -> 375) vs multiplicative (300 * 1.10 * 1.15 = 379.5) vs colliding (330)!
    (s.observe(ally).hp - both_hp0).assert_in(Interval::data(
        "Holy Locket (+10%) + High Priest aura (+15%) Purification = 375..380",
        373..=383,
    ));
}

// =============================================================================
// 3. Kobold Tunneler / Soldier (`npc_dota_neutral_kobold_tunneler`)
// =============================================================================

#[test]
fn kobold_tunneler_base_stats_match_7029() {
    let (mut s, [rad, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).east(-300),
        Seat::dire(HeroId::LION).east(1200),
    ])
    .passive()
    .build();

    let kb = s.spawn_demo_neutral_at(rad, NeutralKind::KoboldTunneler, ARENA_WEST);
    s.unit(kb).hold();
    s.advance(100.ms());

    // Base stats from 7029 npc_units.txt: 325 HP, 0 mana, 1 armor, 270 MS.
    s.observe(kb).max_hp.assert_eq(325);
    s.observe(kb).max_mana.assert_eq(0);
    s.observe(kb).armor.assert_eq(fx(1));
    s.observe(kb).move_speed.assert_eq(fx(270));
}
