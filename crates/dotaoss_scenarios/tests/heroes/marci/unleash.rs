//! Marci Unleash (`marci_unleash`) tests: all 3 ranks (mana/CD/MS/flurry AS/pulse dmg),
//! 5-hit flurry burst > 700 AS, 1.5s recovery pause, 1.0s max window per hit, 800u pulse radius
//! and Gleipnir +60 (860u), attack slow debuff vs AoE pulse no-slow, undispellable
//! Unleash, L20L +15% MS, Scepter (-10s CD, Basic Dispel on cast, ability-cast pulse + 1.0s
//! Silence, backpack swap), L25R +6s extend on real hero kill (NOT illusion), and Aegis cleanup (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, ItemSlot, TalentSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn marci_unleash_all_ranks_mana_cd_ms_flurry_5_hits_recovery_pulse_gleipnir_and_l20l() {
    // Unleash: mana 100/125/150, CD 80/70/60, duration 16s, MS +15% (+15% L20L -> +30%),
    // 5-hit flurry -> pulse dmg 50/100/150 Magical in 800u (+60 Gleipnir -> 860u),
    // direct attack hits apply -30% MS / -60/80/100 AS slow for 2.0s (Basic dispellable), 1.5s recovery!
    // Witness: L1 Lion (27.375% MR -> mult 0.72625):
    //   R1: 50*0.72625 = 36; R2: 100*0.72625 = 73; R3: 150*0.72625 = 109!
    let (mut s, [marci, target, witness]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).level(20).held().no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(25)
            .items([ItemId::HEART, ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(845) // 725u from target (+120) -> inside bare 800u!
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let ranks: [(i32, u64, i32); 3] = [(100, 80, 36), (125, 70, 73), (150, 60, 109)];

    for (mana_cost, cd_s, exp_pulse) in ranks {
        s.hero(marci)
            .learn(Ab::MARCI_UNLEASH, 1)
            .refresh_hero(true, true)
            .set_vitals(None, Some(300));
        s.hero(target).dispel(false, false);
        s.advance(100.ms());

        s.hero(marci).cast(Ab::MARCI_UNLEASH).until_cast();
        s.observe(marci).mana.assert_in(Interval::data(
            "Unleash mana cost",
            (300 - mana_cost - 1)..=(300 - mana_cost + 3),
        ));
        s.observe(marci)
            .ability(Ab::MARCI_UNLEASH)
            .cooldown
            .assert_in(Interval::data(
                "Unleash CD",
                (cd_s * 1000 - 400).ms()..=(cd_s * 1000).ms(),
            ));
        s.observe(marci)
            .move_speed
            .assert_ratio(315 * 115, 100, "Unleash +15% MS");

        // 5-hit flurry completes rapidly (< 1.1s), slows target (-30% MS -> Sven 325*0.7=227.5),
        // and fires pulse hitting witness at 725u for exact Magical damage!
        let m_pulse = s.checkpoint();
        s.hero(marci).attack(target);
        s.wait_for_effect(marci, Ef::MARCI_UNLEASH_FLURRY_CD, 2.s());
        s.hero(marci).stop();
        s.observe(target)
            .has_effect(Ef::MARCI_UNLEASH_PULSE_DEBUFF)
            .assert_true();
        s.observe(target).move_speed.assert_ratio(
            325 * 70,
            100,
            "Unleash attack slow -30% MS on target",
        );
        s.observe_damage_since(m_pulse, witness)
            .by_ability(Ab::MARCI_UNLEASH)
            .assert_in(Interval::data(
                "Unleash pulse Magical damage vs Lion 27.375% MR",
                (exp_pulse - 1)..=(exp_pulse + 1),
            ));

        // Wait out 1.5s recovery so flurry restarts cleanly.
        s.wait_effect_end(marci, Ef::MARCI_UNLEASH_FLURRY_CD);
        s.observe(marci)
            .has_effect(Ef::MARCI_UNLEASH_FLURRY)
            .assert_true();
    }

    // Basic dispel removes slow from target, but does NOT dispel Unleash from Marci!
    s.hero(target).dispel(false, false);
    s.hero(marci).dispel(false, true);
    s.advance(100.ms());
    s.observe(target)
        .has_effect(Ef::MARCI_UNLEASH_PULSE_DEBUFF)
        .assert_false();
    s.observe(marci).has_effect(Ef::MARCI_UNLEASH).assert_true();

    // 1.0s max window per hit: 1 hit then stop -> enters Flurry CD after 1.0s!
    s.hero(marci).attack(target).until_hit_on(target);
    s.hero(marci).stop();
    s.advance(1.2.s());
    s.observe(marci)
        .has_effect(Ef::MARCI_UNLEASH_FLURRY_CD)
        .assert_true();

    // Wait for prior Unleash to expire so fresh cast picks up L20L (+15% MS -> +30% = 409.5)
    // and Gleipnir (+60 pulse radius -> 860u hitting witness at +970 = 850u from target)!
    s.wait_for_effect_end(marci, Ef::MARCI_UNLEASH, 17.s());
    s.hero(witness).at(arena_east(970));
    s.hero(marci)
        .talent(TalentSlot::of::<4>())
        .item("item_gungir")
        .refresh_hero(true, true)
        .cast(Ab::MARCI_UNLEASH)
        .until_cast();
    s.observe(marci)
        .move_speed
        .assert_ratio(315 * 130, 100, "Unleash + L20L (+30% MS = 409.5)");
    let m_gleip = s.checkpoint();
    s.hero(marci).attack(target);
    s.wait_for_effect(marci, Ef::MARCI_UNLEASH_FLURRY_CD, 2.s());
    s.hero(marci).stop();
    s.observe_damage_since(m_gleip, witness)
        .by_ability(Ab::MARCI_UNLEASH)
        .assert_in(Interval::data(
            "Gleipnir +60 pulse radius hits at 850u (109 dmg)",
            108..=110,
        ));
}

#[test]
fn marci_unleash_aoe_pulse_does_not_slow_non_attack_targets() {
    // Live Dota 7029 ground truth:
    //   - Enemies struck directly by Marci's Unleash attacks receive `modifier_marci_unleash_flurry_pulse_debuff`
    //     (-30% MS: Sven 325 -> 227.5).
    //   - Enemies hit ONLY by the 800u Unleash AoE pulse take 150 Magical damage (109 on Lion) WITHOUT
    //     receiving `modifier_marci_unleash_flurry_pulse_debuff` (Lion stays 290 MS!).
    // dotaoss (systems/marci.rs:463) wrongly applies MARCI_UNLEASH_PULSE_DEBUFF to all 800u AoE pulse victims!
    let (mut s, [marci, target, witness]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(18)
            .learn(Ab::MARCI_UNLEASH, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(120)
            .level(25)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(500)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(marci).cast(Ab::MARCI_UNLEASH).until_cast();
    let m = s.checkpoint();
    s.hero(marci).attack(target);
    s.wait_for_effect(marci, Ef::MARCI_UNLEASH_FLURRY_CD, 2.s());
    s.hero(marci).stop();

    // Positive controls (pass in both engines): target IS slowed, witness DOES take 109 pulse damage!
    s.observe(target)
        .has_effect(Ef::MARCI_UNLEASH_PULSE_DEBUFF)
        .assert_true();
    s.observe_damage_since(m, witness)
        .by_ability(Ab::MARCI_UNLEASH)
        .assert_in(Interval::data(
            "Witness takes 150 * 0.72625 = 109 pulse damage",
            108..=110,
        ));

    // Live Dota 7029: witness does NOT get pulse slow debuff (stays at 290 MS; dotaoss slows to 203)!
    s.observe(witness)
        .has_effect(Ef::MARCI_UNLEASH_PULSE_DEBUFF)
        .assert_false();
    s.observe(witness).move_speed.assert_eq(fx(290));
}

#[test]
fn marci_unleash_scepter_cd_basic_dispel_ability_cast_pulse_silence_and_octarine() {
    // Scepter Unleash: -10s CD (60 -> 50s; +Octarine 20% -> 40s), Basic Dispel on cast (clears
    // Venomous Gale!), casting another ability (Bodyguard) during Unleash emits pulse + 1.0s Silence!
    // Backpacking Scepter mid-Unleash stops subsequent ability casts from emitting pulses.
    let (mut s, [marci, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(18)
            .skills(&[(Ab::MARCI_BODYGUARD, 4), (Ab::MARCI_UNLEASH, 3)])
            .item("item_ultimate_scepter")
            .item(ItemId::OCTARINE_CORE),
        Seat::rad(HeroId::SVEN).east(120),
        Seat::dire(HeroId::VENOMANCER)
            .east(300)
            .level(7)
            .learn(Ab::VENOMOUS_GALE, 4)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();

    // Venomancer casts Venomous Gale on Marci -> Scepter Unleash Basic Dispels Gale on cast!
    s.hero(foe)
        .cast_on(Ab::VENOMOUS_GALE, arena_east(0))
        .until_effect(marci, Ef::VENOMANCER_VENOMOUS_GALE);
    s.hero(marci).cast(Ab::MARCI_UNLEASH).until_cast();
    s.observe(marci)
        .has_effect(Ef::VENOMANCER_VENOMOUS_GALE)
        .assert_false();
    // R3 Scepter (50s) * Octarine (0.8) = 40.0s CD!
    s.observe(marci)
        .ability(Ab::MARCI_UNLEASH)
        .cooldown
        .assert_in(Interval::data(
            "R3 Scepter+Octarine Unleash CD (40s)",
            39.5.s()..=40.1.s(),
        ));

    // Casting Bodyguard while Scepter Unleash is active emits pulse damage + 1.0s Silence on foe!
    let m_cast = s.checkpoint();
    s.hero(marci)
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_cast();
    s.observe(foe).silenced.assert_true();
    s.observe_damage_since(m_cast, foe)
        .by_ability(Ab::MARCI_UNLEASH)
        .assert_in(Interval::data("one pulse, live 107", 106..=108));

    // Silence lasts 1.0s (gone by 1.3s).
    s.advance(1.3.s());
    s.observe(foe).silenced.assert_false();

    // Backpack Scepter mid-Unleash -> casting Bodyguard again does NOT emit a pulse!
    s.hero(marci)
        .move_item_to("item_ultimate_scepter", ItemSlot::of::<6>());
    s.advance(200.ms());
    s.hero(foe).dispel(false, false);
    let m_bp = s.checkpoint();
    s.hero(marci)
        .refresh_hero(true, true)
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_bp, foe)
        .by_ability(Ab::MARCI_UNLEASH)
        .assert_eq(0);
    s.observe(foe).silenced.assert_false();
}

#[test]
fn marci_unleash_l25r_extends_on_real_hero_kill_not_illusion_and_aegis_clears_unleash() {
    // 1. L25R (`extend_duration = 6s`): killing a real enemy hero extends Unleash 16s -> 22s
    //    (still active at 18s, expired by 23.5s)!
    // 2. Killing an enemy Manta illusion does NOT extend Unleash!
    // 3. Dying & reincarnating with Aegis clears Unleash!
    let (mut s, [marci, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(25)
            .learn(Ab::MARCI_UNLEASH, 3)
            .talent(TalentSlot::of::<7>())
            .item(ItemId::DAGON_5)
            .item(ItemId::AEGIS)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(250)
            .item("item_manta")
            .held()
            .no_auto_attack(),
    ])
    .build();

    // First verify killing a Manta illusion does NOT extend Unleash beyond 16s:
    s.hero(foe).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu = s.illusion(foe, 0);
    s.hero(marci).cast(Ab::MARCI_UNLEASH).until_cast();
    s.hero(marci)
        .use_item_on(ItemId::DAGON_5, illu)
        .until_death_of(illu);
    s.advance(17.0.s());
    s.observe(marci)
        .has_effect(Ef::MARCI_UNLEASH)
        .assert_false();

    // Let the 2nd Manta illusion expire cleanly (20s total) so foe is undisguised, then kill real
    // foe via Unleash attack -> extends Unleash 16s -> 22s (still on at 18.5s, off by 23.5s)!
    s.advance(3.5.s());
    s.hero(foe).at(arena_east(120)).set_vitals(Some(100), None);
    s.hero(marci)
        .refresh_hero(true, true)
        .cast(Ab::MARCI_UNLEASH)
        .until_cast();
    s.hero(marci).attack(foe).until_death_of(foe);
    s.hero(marci).stop();
    s.advance(18.5.s());
    s.observe(marci).has_effect(Ef::MARCI_UNLEASH).assert_true();
    s.advance(5.0.s());
    s.observe(marci)
        .has_effect(Ef::MARCI_UNLEASH)
        .assert_false();

    // Cast Unleash again and trigger Aegis Reincarnation -> Unleash clears on death/Aegis!
    s.hero(marci)
        .refresh_hero(true, true)
        .cast(Ab::MARCI_UNLEASH)
        .until_cast();
    s.observe(marci).has_effect(Ef::MARCI_UNLEASH).assert_true();
    s.hero(marci).suicide();
    s.advance(5.5.s());
    s.observe(marci).alive.assert_true();
    s.observe(marci)
        .has_effect(Ef::MARCI_UNLEASH)
        .assert_false();
    s.observe(marci).move_speed.assert_eq(fx(315));
}

#[test]
fn marci_unleash_l25r_does_not_extend_on_untouched_dagon_kill() {
    // Live Dota 7029 ground truth:
    //   - Killing a hero with an Unleash attack extends Unleash by +6s (16s -> 22s).
    //   - Killing an untouched enemy hero with Dagon 5 does NOT extend Unleash (expires at 16s!).
    // dotaoss (on_kill_marci) extends Unleash on every non-illusion hero kill regardless of source.
    let (mut s, [marci, foe_atk, foe_dagon]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(25)
            .learn(Ab::MARCI_UNLEASH, 3)
            .talent(TalentSlot::of::<7>())
            .item(ItemId::DAGON_5)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION).east(120).held().no_auto_attack(),
        Seat::dire(HeroId::LION).east(260).held().no_auto_attack(),
    ])
    .build();

    // Positive control: killing foe_atk with an Unleash attack extends Unleash past 18s in BOTH engines!
    s.hero(foe_atk).set_vitals(Some(100), None);
    s.hero(marci).cast(Ab::MARCI_UNLEASH).until_cast();
    s.hero(marci).attack(foe_atk).until_death_of(foe_atk);
    s.hero(marci).stop();
    s.advance(18.0.s());
    s.observe(marci).has_effect(Ef::MARCI_UNLEASH).assert_true();
    s.advance(5.0.s());
    s.observe(marci)
        .has_effect(Ef::MARCI_UNLEASH)
        .assert_false();

    // Fresh Unleash + kill untouched foe_dagon with Dagon 5:
    // Live Dota 7029 expires at 16s (false at 17.5s); dotaoss wrongly extends to 22s (true at 17.5s)!
    s.hero(foe_dagon).set_vitals(Some(200), None);
    s.hero(marci)
        .refresh_hero(true, true)
        .cast(Ab::MARCI_UNLEASH)
        .until_cast();
    s.hero(marci)
        .use_item_on(ItemId::DAGON_5, foe_dagon)
        .until_death_of(foe_dagon);
    s.advance(17.5.s());
    s.observe(marci)
        .has_effect(Ef::MARCI_UNLEASH)
        .assert_false();
}

#[test]
fn marci_unleash_recovery_allows_slow_attack_at_fixed_rate() {
    // Live Dota 7.42a (build 7029): after the 5th flurry strike starts
    // `modifier_marci_unleash_flurry_cooldown`, Marci still delivers an attack at
    // `recovery_fixed_attack_rate = 2.0` (~0.50 s attack point) while the cooldown is active.
    let (mut s, [marci, target]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(20)
            .learn(Ab::MARCI_UNLEASH, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(120)
            .level(20)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(marci).cast(Ab::MARCI_UNLEASH).until_cast();
    s.hero(marci).attack(target);
    s.wait_for_effect(marci, Ef::MARCI_UNLEASH_FLURRY_CD, 2.s());

    // Positive control: the flurry cooldown is active on Marci.
    s.observe(marci)
        .has_effect(Ef::MARCI_UNLEASH_FLURRY_CD)
        .assert_true();

    // Keep attacking during the recovery cooldown (read after 0.8 s, still inside recovery):
    // live lands 1 attack (~100+ phys damage) at ~0.5 s; dotaoss blocks attacks completely (0).
    let m_recov = s.checkpoint();
    s.advance(800.ms());
    s.hero(marci).stop();
    s.observe_damage_since(m_recov, target)
        .by_attack()
        .assert_in(Interval::data(
            "one recovery attack during flurry cooldown",
            70..=160,
        ));
}

/// A strike that misses spends a Fury charge like any other: five misses end the flurry.
#[test]
#[ignore = "pv3 RED: a Fury strike that misses spends its charge (live 5 misses end the flurry; dotaoss spends none)"]
fn unleash_missed_strikes_spend_fury_charges() {
    let (mut s, [marci, wind]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(20)
            .learn(Ab::MARCI_UNLEASH, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::WINDRUNNER)
            .east(130)
            .level(20)
            .learn(Ab::WINDRUN, 4)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(marci).cast(Ab::MARCI_UNLEASH).until_cast();
    s.hero(wind).cast(Ab::WINDRUN).until_cast();
    let mark = s.checkpoint();
    s.hero(marci).attack(wind);
    s.advance(1.5.s());
    // Control: every strike missed.
    s.observe_damage_since(mark, wind).by_attack().assert_eq(0);
    s.observe(marci)
        .has_effect(Ef::MARCI_UNLEASH_FLURRY)
        .assert_false();
}
