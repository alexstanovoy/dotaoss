//! Retaliate (`centaur_return`): ranks 1–4 STR scaling, L20L +45 talent, L25L aura (1200u,
//! Gleipnir widening, allied heroes vs creeps, Break), BKB pierce, Manta illusions,
//! hit timing (disjointed attacks do NOT trigger), Ethereal immunity, and Blade Mail
//! non-reflection.

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId, ItemId, Team};
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{cw_vs_lion, lion_l1_phys};

#[test]
fn retaliate_ranks_1_to_4_l20l_bkb_pierce_break_and_manta_illusion() {
    // KV 7029 `centaur_return`:
    //   return_damage:     15 / 25 / 35 / 45 (+45 L20L `special_bonus_unique_centaur_3` -> 90)
    //   return_damage_str: 14 / 21 / 28 / 35 % of STR
    //   Physical damage (`by_ability(RETALIATE)`), pierces BKB, Breakable, NOT on Manta illusions.
    // L20 Centaur + Manta (+10 STR -> STR 119.7 -> 119 whole) vs ranged L1 Lion (3.0 armor -> 100/118).
    let (mut s, [c, lion]) = cw_vs_lion(20, &[(Ab::RETALIATE, 1)], 350);
    s.hero(c).item(ItemId::MANTA);
    s.hero(lion)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_black_king_bar");
    s.advance(100.ms());

    // R1: 15 + 119 * 0.14 = 31.66 -> on 3-armor Lion: 26..27.
    let m1 = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "R1 Retaliate on 3-armor Lion (~27)",
            lion_l1_phys(31)..=lion_l1_phys(32),
        ));

    // R2: 25 + 119 * 0.21 = 49.99 -> on 3-armor Lion: live 43 / dotaoss 42 (truncated to 49).
    s.hero(c).learn(Ab::RETALIATE, 1);
    let m2 = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(m2, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "R2 Retaliate on 3-armor Lion (dotaoss 42 / live 43; retaliate_keeps_fractional_strength_return_damage RED)",
            lion_l1_phys(49)..=lion_l1_phys(50),
        ));

    // R3: 35 + 119 * 0.28 = 68.32 -> on 3-armor Lion: 58..59.
    s.hero(c).learn(Ab::RETALIATE, 1);
    let m3 = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(m3, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "R3 Retaliate on 3-armor Lion (~58)",
            lion_l1_phys(68)..=lion_l1_phys(69),
        ));

    // R4 + L20L (+45 -> 90 + 119 * 0.35 = 131.65 -> on 3-armor Lion: 111..112) AND pierces BKB!
    s.hero(c)
        .learn(Ab::RETALIATE, 1)
        .talent("special_bonus_unique_centaur_3");
    s.hero(lion).use_item("item_black_king_bar").until_cast();
    let m4 = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe(lion).debuff_immune.assert_true();
    s.observe_damage_since(m4, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "R4+L20L Retaliate pierces BKB on 3-armor Lion (~112)",
            lion_l1_phys(131)..=lion_l1_phys(132),
        ));

    // Break disables Retaliate -> 0 damage.
    s.break_passives(c, 3.0.s());
    s.advance(100.ms());
    s.observe(c).broken.assert_true();
    let m_brk = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(m_brk, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);

    // Manta illusion of Centaur does NOT trigger Retaliate (use attack_move so VScript doesn't
    // need enemy-masked illusion EntityId!).
    s.advance(3.2.s());
    s.observe(c).broken.assert_false();
    s.hero(c).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(c, 0);
    let ill2 = s.illusion(c, 1);
    s.hero(c).at(arena_east(-350)).hold();
    s.unit(ill2).at(arena_east(-280)).hold();
    s.unit(ill).at(arena_east(250)).hold();
    s.advance(100.ms());
    let m_ill = s.checkpoint();
    s.hero(lion).attack(arena_east(250));
    s.advance(1.5.s());
    s.hero(lion).stop();
    s.observe_damage_since(m_ill, ill)
        .by_attack()
        .assert_in(Interval::data(
            "control: Lion actually hit Centaur Manta illusion",
            80..=260,
        ));
    s.observe_damage_since(m_ill, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Retaliate keeps the fractional `return_damage_str% x STR` part before armor in Dota 7029 (live: R2 on L20 Centaur + Manta (STR 119) returns 25 + 24.99 = 49.99 -> 43 to a 3-armor Lion; dotaoss integer-divides 24.99 -> 24 -> 49 -> 42)"]
fn retaliate_keeps_fractional_strength_return_damage() {
    // Return damage = return_damage + return_damage_str% x STR, using whole STR 119
    // (L20 Centaur 109.7 + Manta 10 = 119.7), Physical on ranged L1 Lion (3.0 armor -> x100/118, ceiled).
    //   Control R1: 15 + 14% x 119 = 31.66 -> 26.83 -> 27 in both engines (dotaoss 31 -> 26.27 -> 27).
    //   R2: 25 + 21% x 119 = 49.99 -> 42.36 -> 43 live; dotaoss (`centaur.rs` `retaliation`)
    //       integer-divides 119 x 21 / 100 = 24 -> 49 -> 41.53 -> 42.
    //   Control R3: 35 + 28% x 119 = 68.32 -> 57.90 -> 58 in both engines (dotaoss 68 -> 57.63 -> 58).
    let (mut s, [c, lion]) = cw_vs_lion(20, &[(Ab::RETALIATE, 1)], 350);
    s.hero(c).item(ItemId::MANTA);
    s.hero(lion).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "control: R1 Retaliate 31.66 raw on 3-armor Lion = 27",
            27..=27,
        ));

    s.hero(c).learn(Ab::RETALIATE, 1);
    let m2 = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(m2, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "R2 Retaliate 49.99 raw on 3-armor Lion = 43",
            43..=43,
        ));

    s.hero(c).learn(Ab::RETALIATE, 1);
    let m3 = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(m3, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "control: R3 Retaliate 68.32 raw on 3-armor Lion = 58",
            58..=58,
        ));
}

#[test]
fn retaliate_l25l_aura_radius_break_and_allied_heroes() {
    // L25L (`special_bonus_unique_centaur_1`): grants Retaliate Aura to allied heroes within 1200u,
    // disabled outside 1200u and when Centaur is Broken!
    // (Defending-ally STR formula & Gleipnir non-widening are pinned in dedicated REDs below.)
    let (mut s, [c, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(25)
            .learn(Ab::RETALIATE, 4)
            .talent("special_bonus_unique_centaur_1")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(1150)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(1450)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(250.ms());

    // Inside 1200u (1150u): Lion attacking Sven triggers Retaliate Aura (live 57 / dotaoss 77; pinned in RED below).
    let m1 = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "L25L Retaliate Aura active at 1150u (live 57 ally STR / dotaoss 77 Centaur STR; pinned in RED)",
            56..=78,
        ));

    // Move Sven to 1240u (outside 1200u, wait past 0.5s aura linger) -> 0 Retaliate.
    s.hero(ally).at(arena_east(1240)).hold();
    s.advance(1.2.s());
    let m2 = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m2, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);

    // Move Sven back inside 1150u, Break Centaur -> Retaliate Aura disabled (0 damage)!
    s.hero(ally).at(arena_east(1150)).hold();
    s.break_passives(c, 3.0.s());
    s.advance(800.ms());
    let m_brk = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m_brk, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: L25L Retaliate Aura computes return damage from the defending ally's own STR in Dota 7029 (live: 57 for STR-62 Sven, dotaoss: 77 using Centaur's STR-131)"]
fn retaliate_l25l_aura_uses_defending_allys_own_strength() {
    // Control: Lion attacking L25 Centaur (STR 131) directly takes 77 Retaliate damage in both engines.
    // Lion attacking allied L1 Sven + Heart (STR 62) inside Centaur's L25L aura takes
    // (45 + 62 * 0.35) * 100/118 = 56.5 -> 57 in live Dota 7029, whereas dotaoss uses Centaur's STR -> 77!
    let (mut s, [c, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(25)
            .learn(Ab::RETALIATE, 4)
            .talent("special_bonus_unique_centaur_1")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(300)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(250.ms());

    // Control: attacking Centaur directly deals 77 in both engines.
    let m_ctrl = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(m_ctrl, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "control: L25 Centaur own Retaliate on 3-armor Lion = 77",
            76..=78,
        ));

    // Attacking allied Sven (STR 62): live Dota 7029 uses Sven's STR -> 57 (dotaoss: 77)!
    let m_ally = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m_ally, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "L25L Retaliate Aura on STR-62 Sven = 57 (dotaoss 77)",
            56..=58,
        ));
}

#[test]
#[ignore = "pv3 RED: L25L Retaliate Aura 1200u radius is not widened by Gleipnir in Dota 7029 (live: 0 dmg at 1240u with Gleipnir, dotaoss: 77 dmg via 1275u)"]
fn retaliate_l25l_aura_radius_is_not_widened_by_gleipnir() {
    // Control: allied Sven at 1150u triggers Retaliate Aura in both engines; at 1240u without Gleipnir triggers 0.
    // Equipping Gleipnir (`item_gungir`) does NOT widen Retaliate Aura in live Dota 7029 (1240u stays 0),
    // whereas dotaoss widens aura_radius to 1275u and deals 77 damage!
    let (mut s, [c, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(25)
            .learn(Ab::RETALIATE, 4)
            .talent("special_bonus_unique_centaur_1")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(1150)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(1450)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(250.ms());

    // Control 1: inside 1200u (1150u) triggers Retaliate in both engines.
    let m1 = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "control: ally at 1150u triggers Retaliate (57 live / 77 dotaoss)",
            56..=78,
        ));

    // Control 2: 1240u without Gleipnir = 0 in both engines.
    s.hero(ally).at(arena_east(1240)).hold();
    s.advance(1.2.s());
    let m2 = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m2, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);

    // With Gleipnir: live Dota 7029 stays 0 at 1240u (dotaoss widens to 1275u -> 77).
    s.hero(c).item("item_gungir");
    s.advance(300.ms());
    let m3 = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m3, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);
}

#[test]
fn retaliate_l25l_aura_does_not_apply_to_allied_creeps() {
    // Confirmed on live Dota 7029: L25L Retaliate Aura applies to allied heroes only, NOT creeps (0 dmg).
    let (mut s, [c, lion]) = cw_vs_lion(25, &[(Ab::RETALIATE, 4)], 500);
    s.hero(c).talent("special_bonus_unique_centaur_1");
    s.hero(lion).item(ItemId::HEART).item(ItemId::HEART);
    let creep = s.spawn_demo_melee_creep(c, Team::Radiant, arena_east(250));
    s.advance(250.ms());
    s.unit(creep).hold();

    let m = s.checkpoint();
    s.hero(lion).attack(creep).until_hit_on(creep);
    s.hero(lion).stop();
    s.observe_damage_since(m, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);
}

#[test]
fn retaliate_hit_timing_disjoint_ethereal_and_blade_mail_no_reflection() {
    // 1. Disjointed ranged attack (Blink Dagger while projectile is in flight) does NOT trigger Retaliate.
    // 2. Ethereal attacker takes 0 Physical Retaliate damage (Ghost Scepter).
    // 3. Blade Mail does NOT reflect Retaliate back onto Centaur (REFLECTION flag).
    // L20 Centaur + Heart (STR 149.7): R4 Retaliate raw = 45 + 149 * 0.35 = 97.15;
    // on L1 Lina (armor 3.83 -> 100/123) + Blade Mail (+7 armor = 10.83 -> 100/165 = 0.606): 58..59!
    let (mut s, [c, lina]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(20)
            .learn(Ab::RETALIATE, 4)
            .item(ItemId::BLINK_DAGGER)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(550)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_ghost")
            .item("item_blade_mail")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // Control: normal landed Lina attack triggers Retaliate (~58 on 10.8-armor Lina).
    let m_hit = s.checkpoint();
    s.hero(lina).attack(c).until_hit_on(c);
    s.hero(lina).stop();
    s.observe_damage_since(m_hit, lina)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "control: landed Lina attack triggers Retaliate (~58)",
            56..=62,
        ));

    // Disjoint: wait 3.2s for Blink Dagger's 3s hero-damage mute to expire, then Blink while Lina projectile flies!
    s.advance(3.2.s());
    let m_disj = s.checkpoint();
    s.hero(lina).attack(c);
    s.advance(0.80.s());
    s.hero(c)
        .use_item_on(ItemId::BLINK_DAGGER, arena_east(-350))
        .until_cast();
    s.hero(lina)
        .control(lina, ControlKind::Disarm, 2.0.s())
        .stop();
    s.advance(1.2.s());
    s.observe_damage_since(m_disj, lina)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);

    // Ghost Scepter makes Lina Ethereal mid-flight -> 0 Physical Retaliate damage when attack hits!
    s.advance(1.0.s());
    s.hero(c).at(arena_east(0)).hold();
    s.advance(100.ms());
    let m_eth = s.checkpoint();
    s.hero(lina).attack(c);
    s.advance(0.80.s());
    s.hero(lina).use_item("item_ghost").until_cast();
    s.hero(lina).stop();
    s.advance(1.0.s());
    s.observe(lina).ethereal.assert_true();
    s.observe_damage_since(m_eth, lina)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);

    // Blade Mail active on Lina: Retaliate damages Lina (~58), does NOT reflect back via Blade Mail!
    s.advance(4.2.s());
    s.observe(lina).ethereal.assert_false();
    s.hero(lina).use_item("item_blade_mail").until_cast();
    let m_bm = s.checkpoint();
    s.hero(lina).attack(c).until_hit_on(c);
    s.hero(lina).stop();
    s.advance(100.ms());
    s.observe_damage_since(m_bm, lina)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "Retaliate hits Blade Mail Lina (~58)",
            56..=62,
        ));
    s.observe_damage_since(m_bm, c)
        .by_item("item_blade_mail")
        .assert_eq(0);
}
