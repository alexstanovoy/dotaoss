//! Dota 7.42a (`build 7029`) parity tests for Quelling Blade (`item_quelling_blade`).

use dotaoss_proto::{HeroId, ItemId, ItemSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

mod dotaoss_only;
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

/// Live Dota 7.42a build 7029 stacks Quelling Blade (`+8` melee) with Battle Fury (`+10` melee)
/// Quelling Blade and Battle Fury belong to the same Quell lineage and do not stack their bonus
/// creep damage (AM deals 101..106 with BF alone and 101..106 with BF + QB; live Dota 7029 stacks
/// both for +18 = 110 despite the Quell non-stacking tooltip).
#[test]
fn quelling_blade_does_not_stack_with_battle_fury_against_creeps() {
    let (mut s, [am, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE).level(1),
        Seat::dire(HeroId::LION).east(1400),
    ])
    .facing_each_other()
    .passive()
    .build();

    let lane_bf = s.spawn_demo_melee_creep(am, Team::Dire, arena_east(100));
    let lane_both = s.spawn_demo_melee_creep(am, Team::Dire, arena_offset(100, 160));
    s.unit(lane_bf).hold();
    s.unit(lane_both).hold();
    s.advance(100.ms());

    // Control: AM + Battle Fury alone (54..58 + 50 + 10 = 114..118 vs 2-armor creep 0.89286x -> 101..106).
    s.hero(am).item("item_bfury");
    let m_bf_only = s.checkpoint();
    s.hero(am).attack(lane_bf).until_damage_on(lane_bf);
    s.hero(am).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_bf_only, lane_bf)
        .by_attack()
        .assert_in(Interval::data(
            "Control AM + BFury alone (+50 + 10 = 114..118 vs 2-armor lane creep = 101..106)",
            101..=106,
        ));
    s.advance(1.5.s());

    // Subject: AM + Battle Fury + Quelling Blade stays at BF's +10 (non-stacking Quell lineage).
    s.hero(am)
        .at(arena_offset(0, 160))
        .item("item_quelling_blade")
        .hold();
    let m_both = s.checkpoint();
    s.hero(am).attack(lane_both).until_damage_on(lane_both);
    s.hero(am).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_both, lane_both)
        .by_attack()
        .expect_dota_bug(
            "dota-742a-7029-quelling-blade-stacks-with-battle-fury",
            "Quelling Blade does not stack with Battle Fury Quell bonus (live 7029 stacks both for +18)",
        )
        .assert_in(Interval::data(
            "Subject AM + BFury + Quelling Blade (non-stacking +10 = 101..106)",
            101..=106,
        ));
}

/// Quelling Blade applies its `+8` melee creep bonus against Ancient creeps (Black Dragon),
/// enemy Warlock Golems, and when carried by an allied Spirit Bear.
#[test]
fn quelling_blade_ancient_creep_warlock_golem_and_spirit_bear() {
    use dotaoss_proto::AbilityId as Ab;
    let (mut s, [am, ld, warlock]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .item("item_quelling_blade"),
        Seat::rad(HeroId::LONE_DRUID).level(7).east(450),
        Seat::dire(HeroId::WARLOCK)
            .level(6)
            .east(900)
            .learn(Ab::CHAOTIC_OFFERING, 1),
    ])
    .passive()
    .build();

    let dragon =
        s.spawn_demo_neutral_at(am, dotaoss_core::NeutralKind::BlackDragon, arena_east(100));
    s.unit(dragon).hold();
    s.advance(100.ms());

    // 1. AM + Quelling (+8 -> 62..66) vs Black Dragon Ancient (5 armor -> 0.76923x = 44..51).
    let m_anc = s.checkpoint();
    s.hero(am).attack(dragon).until_damage_on(dragon);
    s.hero(am).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_anc, dragon)
        .by_attack()
        .assert_in(Interval::data(
            "AM + Quelling vs Black Dragon Ancient (44..51)",
            44..=51,
        ));

    // 2. Enemy Warlock Golem (R1, 6 armor -> 0.73529x): AM + Quelling = 43..49.
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(780))
        .until_cast();
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    s.unit(golem).hold();
    s.hero(am).at(arena_east(690)).hold();
    let m_golem = s.checkpoint();
    s.hero(am).attack(golem).until_damage_on(golem);
    s.hero(am).hold();
    s.advance(100.ms());
    s.observe_damage_since(m_golem, golem)
        .by_attack()
        .assert_in(Interval::data(
            "AM + Quelling vs enemy Warlock Golem (43..49)",
            43..=49,
        ));

    // 3. Allied Spirit Bear carrying Quelling Blade vs enemy lane creep (2 armor, 0.89286x):
    let dire_creep = s.spawn_demo_melee_creep(ld, Team::Dire, arena_offset(550, -180));
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_offset(470, -180)).hold();
    s.advance(100.ms());
    let mb0 = s.checkpoint();
    s.unit(bear).attack(dire_creep).until_damage_on(dire_creep);
    s.unit(bear).hold();
    s.advance(100.ms());
    s.observe_damage_since(mb0, dire_creep)
        .by_attack()
        .assert_in(Interval::data(
            "R4 Spirit Bear bare vs 2-armor creep (45..52)",
            45..=52,
        ));
    s.hero(ld)
        .item("item_quelling_blade")
        .put_item("item_quelling_blade", bear);
    s.advance(1.5.s());
    let mb1 = s.checkpoint();
    s.unit(bear).attack(dire_creep).until_damage_on(dire_creep);
    s.unit(bear).hold();
    s.advance(100.ms());
    s.observe_damage_since(mb1, dire_creep)
        .by_attack()
        .assert_in(Interval::data(
            "Spirit Bear + Quelling Blade vs 2-armor creep (+8 bonus -> 53..60)",
            53..=60,
        ));
}
