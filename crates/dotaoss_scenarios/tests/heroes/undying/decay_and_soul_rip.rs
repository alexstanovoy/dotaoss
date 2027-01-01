//! Decay (Q) and Soul Rip (W) scenarios for Undying.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::against_half_dead_pudge;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{und_passive_vs_axe, use_bkb};

#[test]
fn undying_decay_all_ranks_dmg_cd_str_steal_scepter_bkb_gleipnir_and_talents() {
    // Decay R1..R4:
    // damage: 20/60/100/140 (+30 L10R TalentSlot::of::<1>() -> 170) Magical,
    // cd: 13/10/7/4 (-2s L20R TalentSlot::of::<5>() -> 2s), mana: 110, radius: 325 (+60 Gleipnir -> 385),
    // str_steal: 4 (+4 Scepter -> 8) -> +80/+160 max_hp, undispellable,
    // BKB: Undying's STR gain pierces BKB while Axe's STR drain debuff is suppressed during BKB (dmg mitigated 60%)!
    // L20 Undying STR = 67 -> max_hp 1540. L1 Axe (26 base + 10 BKB = 36 STR -> max_hp 920; 18 INT -> 0.7275).
    let (mut s, [u, foe]) = und_passive_vs_axe(20, &[], 300);
    s.hero(foe).item("item_black_king_bar");
    s.advance(100.ms());
    s.observe(u).max_hp.assert_eq(1540);
    s.observe(foe).max_hp.assert_eq(920);

    // 1. R1..R4 sweep (dmg, CD, cumulative +4 STR = +80/-80 max_hp per cast, undispellable)!
    for (idx, (cd_s, exp_dmg)) in [(13u64, 15i32), (10, 44), (7, 73), (4, 102)]
        .into_iter()
        .enumerate()
    {
        s.hero(u).learn(Ab::DECAY, 1).refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(u).cast_on(Ab::DECAY, arena_east(300)).until_cast();
        s.observe(u)
            .ability(Ab::DECAY)
            .cooldown
            .assert_in(Interval::data(
                "Decay rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
        s.observe_damage_since(m, foe)
            .by_ability(Ab::DECAY)
            .assert_in(Interval::data(
                "Decay rank Magical dmg",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));
        let steals = (idx as i32 + 1) * 4;
        s.observe(u).max_hp.assert_eq(1540 + steals * 20);
        s.observe(foe).max_hp.assert_eq(920 - steals * 20);
    }

    // Undispellable by Strong Dispel!
    s.hero(foe).dispel(true, false);
    s.advance(100.ms());
    s.observe(foe).has_effect(Ef::DECAY_DEBUFF).assert_true();
    s.observe(foe).max_hp.assert_eq(600);

    // 2. L10R (+30 dmg -> 170 -> ~124) + L20R (-2s CD -> 2s) + BKB:
    // Undying still gains +4 STR (1860 -> 1940), Axe's debuff is suppressed during BKB (920), dmg mitigated 60% (~49)!
    s.hero(u)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(u).cast_on(Ab::DECAY, arena_east(300)).until_cast();
    s.observe(u)
        .ability(Ab::DECAY)
        .cooldown
        .assert_in(Interval::data("L20R -2s Decay CD (2s)", 1.7.s()..=2.0.s()));
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::DECAY)
        .assert_in(Interval::data("L10R Decay vs BKB 60% MR (~49)", 45..=53));
    s.observe(u).max_hp.assert_eq(1940);
    s.observe(foe).max_hp.assert_eq(920);

    // 3. After BKB ends, Scepter steals 8 STR (+160 max_hp: Undying 1940 -> 2100; Axe 920 - 28*20 = 360)!
    s.advance(9.5.s());
    s.hero(u).scepter().refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m_scep = s.checkpoint();
    s.hero(u).cast_on(Ab::DECAY, arena_east(300)).until_cast();
    s.observe_damage_since(m_scep, foe)
        .by_ability(Ab::DECAY)
        .assert_in(Interval::data("L10R Decay bare dmg (~124)", 120..=128));
    s.observe(foe).max_hp.assert_eq(360);
    s.observe(u).max_hp.assert_eq(2100);

    // 4. Gleipnir widens Decay radius 325 (+24 hull = 349) -> 385 (+24 = 409): misses at 370u bare, hits with Gleipnir!
    s.hero(foe).at(arena_east(370)).hold().set_pools(100, 100);
    s.hero(u).refresh_hero(true, true);
    s.advance(100.ms());
    let m_miss = s.checkpoint();
    s.hero(u).cast_on(Ab::DECAY, ARENA_WEST).until_cast();
    s.observe_damage_since(m_miss, foe)
        .by_ability(Ab::DECAY)
        .assert_eq(0);

    s.hero(u).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    let m_gleip = s.checkpoint();
    s.hero(u).cast_on(Ab::DECAY, ARENA_WEST).until_cast();
    s.observe_damage_since(m_gleip, foe)
        .by_ability(Ab::DECAY)
        .assert_in(Interval::data(
            "Gleipnir 385u Decay hits at 370u (~124)",
            120..=128,
        ));
}

#[test]
fn undying_decay_scepter_drains_victim_to_zero_str_200_max_hp() {
    // Control: 1st Scepter Decay steals 8 STR from bare L1 Axe (26 STR -> 18 STR; max_hp 720 -> 560) in both engines.
    // After 4 Scepter Decays (32 STR stolen > 26 STR), live Dota 7029 drains Axe to 0 STR (max_hp 200),
    // whereas dotaoss clamps victim STR at 1 (max_hp 220)!
    let (mut s, [u, foe]) = und_passive_vs_axe(10, &[(Ab::DECAY, 4)], 300);
    s.hero(u).scepter();
    s.advance(100.ms());
    s.observe(foe).max_hp.assert_eq(720);

    // Control: 1st Scepter Decay (720 -> 560).
    s.hero(u).cast_on(Ab::DECAY, arena_east(300)).until_cast();
    s.observe(foe).max_hp.assert_eq(560);

    // 3 more Scepter Decays (total -32 STR on 26-STR Axe -> 0 STR -> 200 max_hp on live vs 220 in dotaoss)!
    for _ in 0..3 {
        s.hero(foe).set_pools(100, 100);
        s.hero(u).refresh_hero(true, true);
        s.advance(100.ms());
        s.hero(u).cast_on(Ab::DECAY, arena_east(300)).until_cast();
    }
    s.observe(foe).max_hp.assert_in(Interval::data(
        "0-STR floor max_hp (live 200 vs dotaoss 240)",
        200..=200,
    ));
}

#[test]
fn undying_decay_independent_35s_clocks() {
    // Each Decay steal runs on its own independent 35s clock (recast does NOT refresh earlier steals)!
    let (mut s, [u, foe]) = und_passive_vs_axe(7, &[(Ab::DECAY, 4)], 300);
    // L7 Undying STR = 36 -> max_hp 920. L1 Axe STR = 26 -> max_hp 720.
    s.observe(u).max_hp.assert_eq(920);
    s.observe(foe).max_hp.assert_eq(720);

    // t=0: 1st Decay (+4 STR -> 1000 / 640).
    s.hero(u).cast_on(Ab::DECAY, arena_east(300)).until_cast();
    s.observe(u).max_hp.assert_eq(1000);
    s.observe(foe).max_hp.assert_eq(640);

    // t=20s: 2nd Decay (+8 STR -> 1080 / 560).
    s.advance(20.0.s());
    s.hero(u).cast_on(Ab::DECAY, arena_east(300)).until_cast();
    s.observe(u).max_hp.assert_eq(1080);
    s.observe(foe).max_hp.assert_eq(560);

    // t=36s: 1st Decay expires (35s), 2nd remains -> +4 STR (1000 / 640)!
    s.advance(16.0.s());
    s.observe(u).max_hp.assert_eq(1000);
    s.observe(foe).max_hp.assert_eq(640);

    // t=56s: 2nd Decay expires -> back to base (920 / 720) and effects gone!
    s.advance(20.0.s());
    s.observe(u).max_hp.assert_eq(920);
    s.observe(foe).max_hp.assert_eq(720);
    s.observe(u).has_effect(Ef::DECAY_BUFF).assert_false();
    s.observe(foe).has_effect(Ef::DECAY_DEBUFF).assert_false();
}

#[test]
fn undying_soul_rip_linkens_rank_cds_self_heal_and_spares_1hp() {
    // Soul Rip R1..R4:
    // cd: 15/12/9/6, mana: 80/90/100/110, Linken's blocks enemy cast,
    // self-cast heal on Undying draws from 3 nearby heroes (ally, src1, src2) and spares low-HP source at 1 HP!
    // Self-cast target == caster so both engines count the exact same 3 source units (R4 3*50=150, L15R 3*62=186)!
    let (mut s, [u, foe, ally, src1]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(15),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(1)
            .item(ItemId::LINKENS_SPHERE),
        Seat::rad(HeroId::SVEN).offset(-120, 0).level(1),
        Seat::dire(HeroId::LION).offset(300, 200).level(1),
    ])
    .passive()
    .build();

    // 1. Linken's Sphere blocks enemy-targeted Soul Rip!
    s.hero(u).learn(Ab::SOUL_RIP, 1);
    s.advance(100.ms());
    let m_lnk = s.checkpoint();
    s.hero(u).cast_on(Ab::SOUL_RIP, foe).until_cast();
    s.observe_damage_since(m_lnk, foe)
        .by_ability(Ab::SOUL_RIP)
        .assert_eq(0);
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("Linken's CD (~14s)", 12.0.s()..=14.0.s()));

    // 2. R1..R4 CD sweep (15 / 12 / 9 / 6s) via self-cast heal (3 sources: foe, ally, src1)!
    for (idx, (cd_s, exp_heal)) in [(15u64, 42i32), (12, 78), (9, 114), (6, 150)]
        .into_iter()
        .enumerate()
    {
        if idx > 0 {
            s.hero(u).learn(Ab::SOUL_RIP, 1);
        }
        s.hero(u).refresh_hero(true, true);
        s.set_hp(u, 400);
        s.advance(100.ms());
        s.hero(u).cast_on(Ab::SOUL_RIP, u).until_cast();
        s.observe(u)
            .ability(Ab::SOUL_RIP)
            .cooldown
            .assert_in(Interval::data(
                "Soul Rip rank CD",
                (cd_s * 1000 - 200).ms()..=(cd_s * 1000).ms(),
            ));
        s.observe(u).hp.assert_in(Interval::data(
            "Self-cast Soul Rip heals 3 * rank dmg_per_unit",
            (400 + exp_heal - 4)..=(400 + exp_heal + 10),
        ));
    }

    // 3. L15R (+12/unit -> 3 * 62 = 186 heal) AND spares low-HP source src1 (10 HP -> 1 HP alive)!
    s.hero(u)
        .talent(TalentSlot::of::<3>())
        .refresh_hero(true, true);
    s.set_hp(u, 400);
    s.set_hp(src1, 10);
    s.advance(100.ms());
    s.hero(u).cast_on(Ab::SOUL_RIP, u).until_cast();
    s.observe(u).hp.assert_in(Interval::data(
        "L15R self-cast Soul Rip heals 3 * 62 = 186 (400 -> ~586)",
        582..=596,
    ));
    s.observe(src1).alive.assert_true();
    s.observe(src1)
        .hp
        .assert_in(Interval::data("Spared at 1 HP", 1..=3));
    let _ = ally;
}

#[test]
fn undying_soul_rip_counts_and_drains_caster_undying() {
    // Control: self-cast R4 Soul Rip on Undying (with 3 nearby heroes) heals 3 * 50 = 150 HP in both engines.
    // Casting Soul Rip on enemy Axe (4 units other than Axe: Undying + ally + src1 + src2):
    //   live Dota 7029 counts & drains Undying himself -> 4 sources (R1..R4+L15R: 41/76/111/146/181 dmg,
    //   and Undying loses 14/26/38/50/62 HP from 1300)!
    //   dotaoss excludes caster (`e != u`) -> only 3 sources (31/57/83/109/135 dmg, Undying stays 1300 HP)!
    let (mut s, [u, foe, ally, src1, src2]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(15),
        Seat::dire(HeroId::AXE)
            .east(300)
            .level(1)
            .item(ItemId::HEART),
        Seat::rad(HeroId::SVEN).offset(-120, 0).level(1),
        Seat::dire(HeroId::LION).offset(300, 200).level(1),
        Seat::dire(HeroId::LINA).offset(300, -200).level(1),
    ])
    .passive()
    .build();

    // Control: self-cast R1 Soul Rip heals 4 * 14 = 56 HP (4 sources: foe, ally, src1, src2) in both engines!
    s.hero(u).learn(Ab::SOUL_RIP, 1);
    s.set_hp(u, 400);
    s.advance(100.ms());
    s.hero(u).cast_on(Ab::SOUL_RIP, u).until_cast();
    s.observe(u).hp.assert_in(Interval::data(
        "Control: self-cast R1 Soul Rip heals 4 * 14 = 56 (400 -> ~456)",
        452..=466,
    ));

    // Enemy-targeted R1..R4 + L15R: live counts 4 units (including Undying!) -> 41/76/111/146/181 vs dotaoss 31/57/83/109/135!
    for (idx, (exp_dmg, self_loss)) in [(41i32, 14i32), (76, 26), (111, 38), (146, 50), (181, 62)]
        .into_iter()
        .enumerate()
    {
        if idx > 0 && idx < 4 {
            s.hero(u).learn(Ab::SOUL_RIP, 1);
        } else if idx == 4 {
            s.hero(u).talent(TalentSlot::of::<3>());
        }
        s.hero(u).refresh_hero(true, true);
        s.hero(foe).set_pools(100, 100);
        s.advance(100.ms());
        let m = s.checkpoint();
        s.hero(u).cast_on(Ab::SOUL_RIP, foe).until_cast();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::SOUL_RIP)
            .assert_in(Interval::data(
                "Enemy Soul Rip counts caster Undying (4 sources)",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));
        s.observe(u).hp.assert_in(Interval::data(
            "Undying self-drained by Soul Rip",
            (1300 - self_loss - 4)..=(1300 - self_loss + 4),
        ));
    }
    let _ = (ally, src1, src2);
}

#[test]
fn undying_decay_deals_double_damage_to_creeps() {
    // Promoted from legacy (was `assert!(creep_dmg > hero_dmg)` with the creep spawned inside Pudge's hull).
    // R4 Decay: decay_damage 140 Magical, creep_damage_multiplier 2, radius 325:
    // L1 Pudge (25% base + 14 INT x 0.125% = 26.75% MR) takes 140 x 0.7325 = 102.6 -> 103;
    // a demo melee creep (0% MR) takes 140 x 2 = 280.
    let (mut s, [u, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(7).learn(Ab::DECAY, 4),
        Seat::dire(HeroId::PUDGE).east(300).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let creep = s.spawn_demo_melee_creep(u, Team::Dire, offset(ARENA_WEST, 300, 140));
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(u)
        .cast_on(Ab::DECAY, offset(ARENA_WEST, 300, 70))
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m, foe)
        .by_ability(Ab::DECAY)
        .assert_eq(103);
    s.observe_damage_since(m, creep)
        .by_ability(Ab::DECAY)
        .assert_eq(280);
}

#[test]
fn undying_soul_rip_blocked_by_linkens_still_draws_health_from_the_units_around() {
    // The Sphere spares its bearer; what Soul Rip took from the caster for him is gone all the same.
    let (mut s, [und, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(10)
            .learn(Ab::SOUL_RIP, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(300)
            .item("item_sphere")
            .held()
            .no_auto_attack(),
    ])
    .build();
    let before = s.observe(und).hp;
    s.hero(und).cast_on(Ab::SOUL_RIP, foe).until_cast();
    s.advance(100.ms());
    // Control: blocked, and the Sphere is spent.
    s.observe_damage(foe).assert_eq(0);
    s.observe(foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data("14 s, just spent", 13.7.s()..=14.s()));
    // `damage_per_unit` 50, less a frame or two of his own regeneration.
    (before - s.observe(und).hp).assert_in(Interval::data("50 drawn from himself", 49..=50));
}

/// Decay takes the 80 health of the strength it steals off whole, and 95 damage.
#[test]
#[ignore = "pv3 RED: Decay takes the health of the strength it steals whole (live 920 to 745; dotaoss 789)"]
fn decay_takes_the_health_of_the_strength_it_steals_whole() {
    let (mut s, [undying, pudge]) = against_half_dead_pudge(HeroId::UNDYING, Ab::DECAY);
    s.hero(undying)
        .cast_on(Ab::DECAY, arena_east(200))
        .until_cast();
    s.advance(200.ms());
    s.observe(pudge).max_hp.assert_eq(1760);
    s.observe(pudge)
        .hp
        .assert_in(Interval::data("920 - 80 - 95, regeneration", 743..=758));
}

/// A Spirit Bear is a hero to Decay.
#[test]
#[ignore = "pv3 RED: Decay takes a Spirit Bear for a creep (live steals 4 strength and deals the damage for a hero)"]
fn decay_steals_strength_from_a_spirit_bear() {
    let (mut s, [undying, druid]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(12).learn(Ab::DECAY, 4),
        Seat::dire(HeroId::LONE_DRUID).level(7).offset(1200, 2200),
    ])
    .passive()
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(400)).hold();
    s.advance(200.ms());
    s.hero(undying)
        .cast_on(Ab::DECAY, arena_east(400))
        .until_cast();
    s.advance(200.ms());
    s.observe(undying).has_effect(Ef::DECAY_BUFF).assert_true();
}
