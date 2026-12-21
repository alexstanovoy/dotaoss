//! Dota 7.42a (`build 7029`) parity tests for Quelling Blade (`item_quelling_blade`).

use dotaoss_proto::{HeroId, ItemId, ItemSlot, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn quelling_blade_melee_and_ranged_creep_bonus_non_stacking_heroes_denies_and_backpack() {
    // Quelling Blade: +8 melee / +4 ranged bonus attack damage vs enemy creeps ONLY.
    // Does NOT apply to heroes, allied creeps (denies), or Manta illusions; does NOT stack with
    // a 2nd Quelling Blade; works under Mute & Break; disabled in backpack / when dropped.
    let (mut s, [am, techies, foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(1),
        Seat::rad(HeroId::TECHIES).level(1).east(520),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(1100)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    let enemy_creep = s.spawn_demo_melee_creep(am, Team::Dire, arena_east(100));
    let ally_creep = s.spawn_demo_melee_creep(am, Team::Radiant, arena_east(340));
    let r_creep = s.spawn_demo_melee_creep(am, Team::Dire, arena_east(700));
    s.advance(100.ms());

    // 1. Melee control (AM 54..58 vs 2-armor melee creep, 0.89286x): without Quelling = 48..52.
    let m0 = s.checkpoint();
    s.hero(am).attack(enemy_creep).until_damage_on(enemy_creep);
    s.hero(am).hold();
    s.observe_damage_since(m0, enemy_creep)
        .by_attack()
        .assert_in(Interval::data(
            "AM without Quelling vs 2-armor creep: 54..58 * 0.89286 (48..52)",
            48..=52,
        ));
    s.advance(1.2.s());

    // 2. Melee + 1x Quelling (+8 -> 62..66 * 0.89286 = 55..59, disjoint from 48..52) + Mute & Break!
    s.hero(am)
        .item("item_quelling_blade")
        .mute(3.s())
        .break_passives(3.s());
    s.advance(100.ms());
    s.observe(am).attack_damage.assert_eq(56);
    let m1 = s.checkpoint();
    s.hero(am).attack(enemy_creep).until_damage_on(enemy_creep);
    s.hero(am).hold();
    s.observe_damage_since(m1, enemy_creep)
        .by_attack()
        .assert_in(Interval::data(
            "AM + 1x Quelling (+8) under Mute+Break: 62..66 * 0.89286 (55..59)",
            55..=59,
        ));
    s.advance(3.s());

    // 3. 2x Quelling does NOT stack (still +8 -> 55..59, NOT +16 -> 62..67)!
    s.hero(am).item("item_quelling_blade");
    let m2 = s.checkpoint();
    s.hero(am).attack(enemy_creep).until_damage_on(enemy_creep);
    s.hero(am).hold();
    s.observe_damage_since(m2, enemy_creep)
        .by_attack()
        .assert_in(Interval::data(
            "AM + 2x Quelling (non-stacking, still +8): 55..59",
            55..=59,
        ));
    s.advance(1.2.s());

    // 4. Allied creep deny: set ally creep to 200 HP (<50%), AM with Quelling gets +0 bonus (48..52)!
    s.set_hp(ally_creep, 200);
    s.hero(am).at(arena_east(240)).hold();
    let m_deny = s.checkpoint();
    s.hero(am).attack(ally_creep).until_damage_on(ally_creep);
    s.hero(am).hold();
    s.observe_damage_since(m_deny, ally_creep)
        .by_attack()
        .assert_in(Interval::data(
            "AM + Quelling deny vs allied creep (+0 bonus): 48..52",
            48..=52,
        ));
    s.advance(1.2.s());

    // 5. Enemy hero: AM + Quelling deals +0 bonus vs Lion (3 armor, 0.84746x -> 45..50)!
    s.hero(am).at(arena_east(1000)).hold();
    let m_hero = s.checkpoint();
    s.hero(am).attack(foe).until_damage_on(foe);
    s.hero(am).hold();
    s.observe_damage_since(m_hero, foe)
        .by_attack()
        .assert_in(Interval::data(
            "AM + Quelling vs enemy hero (+0 bonus): 54..58 * 0.84746 (45..50)",
            45..=50,
        ));

    // 6. Ranged hero (Techies L1: 47..49) vs 2-armor enemy creep (0.89286x):
    //    without Quelling = 41..44; with Quelling (+4 -> 51..53) = 45..48 (disjoint!).
    let mr0 = s.checkpoint();
    s.hero(techies).attack(r_creep).until_damage_on(r_creep);
    s.hero(techies).hold();
    s.observe_damage_since(mr0, r_creep)
        .by_attack()
        .assert_in(Interval::data(
            "Techies without Quelling vs 2-armor creep: 47..49 * 0.89286 (41..44)",
            41..=44,
        ));
    s.advance(1.8.s());
    s.hero(techies).item("item_quelling_blade");
    let mr1 = s.checkpoint();
    s.hero(techies).attack(r_creep).until_damage_on(r_creep);
    s.hero(techies).hold();
    s.observe_damage_since(mr1, r_creep)
        .by_attack()
        .assert_in(Interval::data(
            "Techies + Quelling (+4 ranged): 51..53 * 0.89286 (45..48)",
            45..=48,
        ));

    // 7. Backpack & drop remove Quelling bonus (Techies back to 41..44).
    s.advance(1.8.s());
    s.hero(techies).backpack("item_quelling_blade", 0);
    let mrbp = s.checkpoint();
    s.hero(techies).attack(r_creep).until_damage_on(r_creep);
    s.hero(techies).hold();
    s.observe_damage_since(mrbp, r_creep)
        .by_attack()
        .assert_in(Interval::data(
            "Techies Quelling in backpack (+0): 41..44",
            41..=44,
        ));
    s.advance(5500.ms());
    s.hero(techies)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.5.s());
    s.hero(techies)
        .drop_item("item_quelling_blade", arena_east(520));
    s.advance(300.ms());
    s.observe(techies)
        .item("item_quelling_blade")
        .has
        .assert_false();
}

#[test]
fn quelling_blade_manta_illusion_gets_no_creep_bonus() {
    // Manta illusions do NOT get Quelling Blade's +8 creep bonus!
    // AM + Manta (80..84 dmg, melee illusion 33% = 26.4..27.72 -> *0.89286 = 23..26 vs 2-armor creep).
    let (mut s, [am, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_quelling_blade"),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(am, Team::Dire, arena_east(600));
    s.hero(am).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(am, 0);
    let ill1 = s.illusion(am, 1);
    s.hero(am).destroy(ill1);
    s.unit(ill0).at(arena_east(520)).hold();
    let mi = s.checkpoint();
    s.unit(ill0).attack(creep).until_damage_on(creep);
    s.unit(ill0).hold();
    s.observe_damage_since(mi, creep)
        .by_attack()
        .assert_in(Interval::data(
            "AM Manta illusion + Quelling gets +0 creep bonus (23..26)",
            23..=26,
        ));
}
