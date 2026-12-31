//! Retaliate (`centaur_return`): ranks 1–4 STR scaling, L20L +45 talent, L25L aura (1200u,
//! Gleipnir widening, allied heroes vs creeps, Break), BKB pierce, Manta illusions,
//! hit timing (disjointed attacks do NOT trigger), Ethereal immunity, and Blade Mail
//! non-reflection.

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::{cw_vs_lion, lion_l1_phys};

#[test]
fn retaliate_ranks_1_to_4_l20l_bkb_pierce_break_and_manta_illusion() {
    // KV 7029 `centaur_return`:
    //   return_damage:     15 / 25 / 35 / 45 (+45 L20L `special_bonus_unique_centaur_3` -> 90)
    //   return_damage_str: 14 / 21 / 28 / 35 % of STR
    //   Physical damage (`by_ability(RETALIATE)`), pierces BKB, Breakable, NOT on Manta illusions.
    // L20 Centaur + Manta (+10 STR -> STR 119.7) vs ranged L1 Lion (3.0 armor -> 100/118).
    let (mut s, [c, lion]) = cw_vs_lion(20, &[(Ab::RETALIATE, 1)], 350);
    s.hero(c).item(ItemId::MANTA);
    s.hero(lion)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item("item_black_king_bar");
    s.advance(100.ms());

    // R1: 15 + 119.7 * 0.14 = 16.76, in whole points 31 -> on 3-armor Lion: 27.
    let m1 = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "R1 Retaliate on 3-armor Lion (~27)",
            lion_l1_phys(31)..=lion_l1_phys(32),
        ));

    // R2: 25 + 119.7 * 0.21 = 25.14, in whole points 50 -> on 3-armor Lion: 43.
    s.hero(c).learn(Ab::RETALIATE, 1);
    let m2 = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(m2, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(43);

    // R3: 35 + 119.7 * 0.28 = 33.52, in whole points 68 -> on 3-armor Lion: 58..59.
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
fn retaliate_keeps_fractional_strength_return_damage() {
    // Return damage = return_damage + the whole points of return_damage_str% x STR, of all of STR
    // (L20 Centaur 109.7 + Manta 10 = 119.7), Physical on ranged L1 Lion (3.0 armor -> x100/118, ceiled).
    //   Control R1: 15 + 16 (16.76) = 31 -> 26.27 -> 27.
    //   R2: 25 + 25 (25.14) = 50 -> 42.37 -> 43 (of a whole STR 119 it would be 24.99, 24 and 42).
    //   Control R3: 35 + 33 (33.52) = 68 -> 57.63 -> 58.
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
    // (Defending-ally STR formula & Gleipnir non-widening are pinned in tests of their own below.)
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

    // Inside 1200u (1150u): Lion attacking Sven triggers Retaliate Aura with his own strength.
    let m1 = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(57);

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
fn retaliate_l25l_aura_uses_defending_allys_own_strength() {
    // Control: Lion attacking L25 Centaur (STR 131) directly takes 77 Retaliate damage.
    // Lion attacking allied L1 Sven + Heart (STR 64) inside Centaur's L25L aura takes
    // (45 + 22 of the 22.4) * 100/118 = 56.8 -> 57: Sven's own STR counts, not Centaur's.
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

    // Control: attacking Centaur directly deals 77.
    let m_ctrl = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(m_ctrl, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "control: L25 Centaur own Retaliate on 3-armor Lion = 77",
            76..=78,
        ));

    // Attacking allied Sven (STR 64) uses Sven's STR -> 57.
    let m_ally = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m_ally, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(57);
}

#[test]
fn retaliate_l25l_aura_radius_is_not_widened_by_gleipnir() {
    // Control: allied Sven at 1150u triggers Retaliate Aura; at 1240u without Gleipnir triggers 0.
    // Equipping Gleipnir (`item_gungir`) does NOT widen Retaliate Aura (1240u stays 0).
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

    // Control 1: inside 1200u (1150u) triggers Retaliate.
    let m1 = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(57);

    // Control 2: 1240u without Gleipnir = 0.
    s.hero(ally).at(arena_east(1240)).hold();
    s.advance(1.2.s());
    let m2 = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(m2, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);

    // With Gleipnir it stays 0 at 1240u.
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

#[test]
fn retaliate_l25l_aura_lingers_for_half_a_second_after_leaving_range() {
    // Live Dota 7029 applies Retaliate Aura as a 0.50s-linger aura modifier (`modifier_centaur_return`)
    // on allied heroes: an ally who moves outside 1200u still reflects Retaliate damage when struck
    // within 0.50s, then stops reflecting once the 0.50s linger expires.
    let (mut s, [_c, ally, attacker]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(25)
            .learn(Ab::RETALIATE, 4)
            .talent("special_bonus_unique_centaur_1")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(1100)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(1200)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_hyperstone")
            .item("item_hyperstone")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(300.ms());

    // Control: inside 1200u reflects Retaliate damage onto melee attacker (L1 Sven 3.5 armor -> 55..58).
    let m_in = s.checkpoint();
    s.hero(attacker).attack(ally).until_hit_on(ally);
    s.hero(attacker).stop();
    s.observe_damage_since(m_in, attacker)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data("Control: Retaliate inside 1200u", 50..=62));

    // Move ally to 1350u (outside 1200u) right beside attacker at 1430u: melee swing with 2x
    // Hyperstone lands in ~0.16s, well inside the 0.50s aura linger!
    s.hero(attacker).at(arena_east(1430)).hold();
    s.advance(200.ms());
    s.hero(ally).at(arena_east(1350)).hold();
    let m_linger = s.checkpoint();
    s.hero(attacker).attack(ally).until_hit_on(ally);
    s.hero(attacker).stop();
    s.observe_damage_since(m_linger, attacker)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "Retaliate during 0.50s aura linger",
            50..=62,
        ));

    // After 1.0s outside 1200u (past 0.50s linger), Retaliate no longer triggers.
    s.advance(1.0.s());
    let m_gone = s.checkpoint();
    s.hero(attacker).attack(ally).until_hit_on(ally);
    s.hero(attacker).stop();
    s.observe_damage_since(m_gone, attacker)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);
}

/// Retaliate is an ability's damage and carries no flag against amplification, so Centaur's own
/// spell amplification raises it: 45 + 38 (whole points of 35% of 109.7 strength) = 83, with
/// Kaya 83 * 1.06.
#[test]
#[ignore = "pv3 RED: Retaliate is amplified by Centaur's own spell amplification (live 83 * 1.06 with Kaya; dotaoss 83)"]
fn retaliate_is_raised_by_spell_amplification() {
    let (mut s, [c, lion]) = cw_vs_lion(20, &[(Ab::RETALIATE, 4)], 350);
    s.hero(lion).item(ItemId::HEART).item(ItemId::HEART);
    s.advance(100.ms());

    let plain = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(plain, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(lion_l1_phys(83));

    s.hero(c).item("item_kaya");
    s.advance(2.s());
    let amplified = s.checkpoint();
    s.hero(lion).attack(c).until_hit_on(c);
    s.hero(lion).stop();
    s.observe_damage_since(amplified, lion)
        .by_ability(Ab::RETALIATE)
        .assert_in(Interval::data(
            "83 * 1.06 = 87.98 on 3-armor Lion (100 / 118) = 74.56",
            74..=75,
        ));
}

/// "Retaliate triggers when the attack hits": a missile thrown at a Centaur who is broken before it
/// arrives gets no answer.
#[test]
#[ignore = "pv3 RED: Retaliate is settled when a missile hits (live silent under a Break laid in flight; dotaoss answers for 69)"]
fn retaliate_is_silent_when_centaur_is_broken_before_a_missile_lands() {
    let (mut s, [c, lina]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(20)
            .learn(Ab::RETALIATE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LINA).east(600).held().no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // Control: an unbroken Centaur answers the missile that hits him.
    let control = s.checkpoint();
    s.hero(lina).attack(c).until_hit_on(c);
    s.hero(lina).stop();
    s.advance(200.ms());
    s.observe_damage_since(control, lina)
        .by_ability(Ab::RETALIATE)
        .assert_gt(0);

    s.advance(2.s());
    let mark = s.checkpoint();
    s.hero(lina).attack(c).until_launched();
    s.hero(lina).stop();
    s.break_passives(c, 3.s());
    s.advance(1.s());
    s.observe_damage_since(mark, c).by_attack().assert_gt(0);
    s.observe_damage_since(mark, lina)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);
}

/// Retaliate answers heroes, creeps and buildings. A ward that strikes Centaur gets nothing back.
#[test]
#[ignore = "pv3 RED: Retaliate leaves wards alone (live a Plague Ward and a Serpent Ward take 0; dotaoss strikes the Plague Ward)"]
fn retaliate_does_not_answer_a_plague_ward() {
    let (mut s, [c, veno]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(20)
            .learn(Ab::RETALIATE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::VENOMANCER)
            .east(400)
            .level(20)
            .learn(Ab::PLAGUE_WARD, 4)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());

    // Control: Venomancer's own attack is answered.
    let control = s.checkpoint();
    s.hero(veno).attack(c).until_hit_on(c);
    s.hero(veno).stop();
    s.advance(100.ms());
    s.observe_damage_since(control, veno)
        .by_ability(Ab::RETALIATE)
        .assert_gt(0);

    s.hero(veno)
        .cast_on(Ab::PLAGUE_WARD, arena_east(300))
        .until_cast();
    s.advance(300.ms());
    let ward = s.summoned(veno, Ab::PLAGUE_WARD, "npc_dota_venomancer_plague_ward", 0);
    let mark = s.checkpoint();
    s.unit(ward).attack(c).until_hit_on(c);
    s.advance(100.ms());
    s.observe_damage_since(mark, ward)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);
}

/// An illusion in the aura carries the modifier but strikes nobody back, just as Centaur's own
/// illusions do not.
#[test]
#[ignore = "pv3 RED: the Retaliate aura does nothing for an illusion that is struck (live 0; dotaoss 60)"]
fn retaliate_l25l_aura_does_not_answer_for_an_allys_illusion() {
    let (mut s, [_c, ally, lion]) = TestServer::arena([
        Seat::rad(HeroId::CENTAUR)
            .level(25)
            .learn(Ab::RETALIATE, 4)
            .talent("special_bonus_unique_centaur_1")
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(300)
            .items([ItemId::HEART, ItemId::MANTA])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(600)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(500.ms());
    // Control: Sven himself strikes back under the aura.
    let control = s.checkpoint();
    s.hero(lion).attack(ally).until_hit_on(ally);
    s.hero(lion).stop();
    s.observe_damage_since(control, lion)
        .by_ability(Ab::RETALIATE)
        .assert_gt(0);

    s.hero(ally).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let image = s.illusion(ally, 0);
    s.unit(image).at(arena_east(300)).hold();
    s.advance(600.ms());
    let mark = s.checkpoint();
    s.hero(lion).attack(image).until_hit_on(image);
    s.hero(lion).stop();
    s.observe_damage_since(mark, lion)
        .by_ability(Ab::RETALIATE)
        .assert_eq(0);
}

/// The shots Lil' Shredder sends at others beside its target are attacks of Snapfire's own, and
/// each one that hits Centaur is answered.
#[test]
#[ignore = "pv3 RED: Retaliate answers Lil' Shredder's side shots at Centaur (live 7 of 7; dotaoss none)"]
fn retaliate_answers_the_side_shots_of_lil_shredder() {
    let (mut s, [snapfire, ally, c]) = TestServer::arena([
        Seat::dire(HeroId::SNAPFIRE)
            .level(25)
            .learn(Ab::LIL_SHREDDER, 4)
            .talent(TalentSlot::of::<5>())
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN)
            .east(500)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::CENTAUR)
            .offset(500, 150)
            .level(20)
            .learn(Ab::RETALIATE, 4)
            .items([ItemId::HEART; 3])
            .held()
            .no_auto_attack(),
    ])
    .build();
    let mark = s.checkpoint();
    s.hero(snapfire)
        .cast(Ab::LIL_SHREDDER)
        .until_effect(snapfire, Ef::SNAPFIRE_LIL_SHREDDER_BUFF);
    s.hero(snapfire).attack(ally);
    s.advance(3.s());
    s.hero(snapfire).stop();

    // Control: the side shots reach Centaur.
    s.observe_damage_since(mark, c).total().assert_gt(0);
    s.observe_damage_since(mark, snapfire)
        .by_ability(Ab::RETALIATE)
        .assert_gt(0);
}
