//! Marci Bodyguard (`marci_bodyguard`) tests: all 4 ranks passive bonus % damage & lifesteal,
//! 40% creep lifesteal reduction (`unwired.txt`), L15L +12% dmg, self/illusion rejection,
//! active ally 75% share, L25L Strong Dispel, ally BKB pierce, shared 300-HP barrier & 30% hero-hit
//! replenish, Break behavior, and `modifier_marci_bodyguarded` on Marci (build 7029).

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, StatusFlags, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

use super::fx;

#[test]
fn marci_bodyguard_all_ranks_passive_damage_lifesteal_creep_penalty_l15l_and_illusion_reject() {
    // Bodyguard passive: +12/18/24/30% base dmg (+12% L15L -> +42%), 12/18/24/30% hero lifesteal,
    // 40% creep lifesteal reduction (30% * 0.6 = 18% on lane creeps!).
    // Rejects self and allied Manta illusions.
    let (mut s, [marci, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI).level(20).held().no_auto_attack(),
        Seat::rad(HeroId::LINA)
            .east(-300)
            .item("item_manta")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(600)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // L20 Marci base avg dmg = 31 + floor(0.45 * (23+19*3.2 + 22+19*2.2 + 19+19*1.9)) = 31 + 91 = 122!
    s.observe(marci).attack_damage.assert_in(Interval::data(
        "L20 Marci base dmg before Bodyguard",
        121..=123,
    ));

    // Rank sweep R1..R4: +12/18/24/30% of 122 = 137/144/151/159!
    for exp_dmg in [137, 144, 151, 159] {
        s.hero(marci).learn(Ab::MARCI_BODYGUARD, 1);
        s.observe(marci).attack_damage.assert_in(Interval::data(
            "L20 Marci Bodyguard passive % base damage",
            (exp_dmg - 2)..=(exp_dmg + 2),
        ));
    }

    // L15L (+12% Bodyguard damage -> +42% total -> 122 * 1.42 = 173)!
    s.hero(marci).talent(TalentSlot::of::<2>());
    s.observe(marci).attack_damage.assert_in(Interval::data(
        "L20 Marci Bodyguard R4+L15L (+42% = 173)",
        171..=175,
    ));

    // Rejects self and allied Manta illusion (CD stays 0).
    s.hero(marci)
        .try_cast_on(Ab::MARCI_BODYGUARD, marci)
        .allow_rejected();
    s.hero(ally).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu = s.illusion(ally, 0);
    s.hero(marci)
        .try_cast_on(Ab::MARCI_BODYGUARD, illu)
        .allow_rejected();
    s.advance(400.ms());
    s.observe(marci)
        .ability(Ab::MARCI_BODYGUARD)
        .cooldown
        .assert_eq(0.ms());

    // Hero lifesteal (30% of dealt dmg): Marci dmg ~173 vs L1 Lion (3.0 armor -> 0.8475) = ~147 dealt
    // -> 30% = ~44 HP healed (+ ~3 regen -> ~1045..=1058 from 1000)!
    // Stand at +480 (780u from Lina's illusions at -300 so illusions cannot shoot foe!).
    s.hero(marci)
        .at(arena_east(480))
        .set_vitals(Some(1000), None);
    s.hero(marci).attack(foe).until_hit_on(foe);
    s.hero(marci).stop();
    s.observe(marci).hp.assert_in(Interval::data(
        "R4 Bodyguard 30% hero lifesteal (~44 heal + ~3 regen)",
        1040..=1058,
    ));

    // Creep lifesteal (40% reduction -> 18% of dealt dmg!):
    // Melee creep armor 2.0 (mult 100/112 = 0.8929) -> 173 * 0.8929 = 154 dealt
    // -> 18% = ~28 HP healed (NOT 30% = ~46 HP!) -> ~1025..=1036 from 1000!
    // Spawn creep at +950 and place Marci at +840 (clear of Lina's illusions at -300 & Lion at +600).
    let creep = s.spawn_demo_melee_creep(marci, Team::Dire, arena_east(950));
    s.unit(creep).hold();
    s.hero(marci)
        .at(arena_east(840))
        .set_vitals(Some(1000), None);
    s.hero(marci).attack(creep).until_hit_on(creep);
    s.hero(marci).stop();
    s.observe(marci).hp.assert_in(Interval::data(
        "R4 Bodyguard 18% creep lifesteal (40% creep penalty: ~28 heal + ~3 regen)",
        1024..=1038,
    ));
}

#[test]
fn marci_bodyguard_active_ally_share_l25l_strong_dispel_bkb_pierce_and_shared_barrier() {
    // Active Bodyguard: mana 60, CD 21/20/19/18, dur 7.0s, Basic dispellable, pierces ally BKB.
    // Ally gets 75% of Marci's bonus dmg (+22.5% at R4 -> Sven 64 -> 78) and 75% lifesteal (22.5%).
    // L25L Strong Dispel clears Stun on ally & Marci!
    // Shared 300-HP all-damage barrier absorbs across Marci+ally; Marci hero hit replenishes 30%.
    // 7.42a: Bodyguard does NOT counter-attack when foe hits guarded ally.
    let (mut s, [marci, ally, foe]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(25)
            .learn(Ab::MARCI_BODYGUARD, 4)
            .talent(TalentSlot::of::<6>()) // L25L Strong Dispel
            .held()
            .no_auto_attack(),
        Seat::rad(HeroId::SVEN).east(120).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(300)
            .level(6)
            .learn(Ab::HEX, 4)
            .items([ItemId::HEART, ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // Control: L1 Sven base dmg = 65.
    s.observe(ally).attack_damage.assert_eq(65);

    // Lion Hexes Sven (single-target hard disable, requires Strong Dispel!) -> L25L Bodyguard Strong Dispels Sven!
    s.hero(foe).cast_on(Ab::HEX, ally);
    s.wait_status(ally, StatusFlags::HEXED);
    s.hero(marci)
        .set_vitals(None, Some(200))
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_effect(ally, Ef::MARCI_BODYGUARDED);
    s.observe(ally).hexed.assert_false();
    s.observe(marci)
        .mana
        .assert_in(Interval::data("Bodyguard 60 mana", 139..=143));
    s.observe(marci)
        .ability(Ab::MARCI_BODYGUARD)
        .cooldown
        .assert_in(Interval::data("R4 Bodyguard 18s CD", 17.5.s()..=18.0.s()));
    // Ally Sven gets 75% of +30% = +22.5% base damage -> 64 * 1.225 = 78!
    s.observe(ally).attack_damage.assert_in(Interval::data(
        "Bodyguarded Sven +22.5% dmg (64 -> 78)",
        77..=79,
    ));

    // Shared 300-HP barrier absorbs 200 Pure on Marci (100 left), then 150 Pure on ally leaves
    // 50 damage through to ally!
    s.hero(ally).set_vitals(Some(600), None);
    s.hero(foe).hit(marci, 200, DamageKind::Pure);
    s.hero(foe).hit(ally, 150, DamageKind::Pure);
    s.observe(ally).hp.assert_in(Interval::data(
        "Shared 300-HP barrier absorbs 200 on Marci + 100 on ally -> ally loses 50 HP",
        547..=554,
    ));

    // Marci's hero attack replenishes shared barrier by 30% (~177 * 0.8475 = 150 dealt -> +45 barrier):
    // Place Marci at +210 (90u from ally at +120 and 90u from foe at +300 -> zero hull overlap!).
    s.hero(marci).at(arena_east(210));
    s.hero(marci).attack(foe).until_hit_on(foe);
    s.hero(marci).stop();
    s.hero(ally).set_vitals(Some(500), None);
    s.hero(foe).hit(ally, 40, DamageKind::Pure);
    s.observe(ally).hp.assert_in(Interval::data(
        "Replenished shared barrier absorbs 40 Pure hit on ally",
        498..=504,
    ));

    // 7.42a: NO counter-attack when foe hits guarded ally!
    let m_counter = s.checkpoint();
    s.hero(foe).attack(ally).until_hit_on(ally);
    s.hero(foe).stop();
    s.advance(300.ms());
    s.observe_damage_since(m_counter, foe).assert_eq(0);

    // Bodyguard pierces ally BKB!
    s.hero(ally).dispel(false, true).item("item_black_king_bar");
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.hero(marci)
        .refresh_hero(true, true)
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_effect(ally, Ef::MARCI_BODYGUARDED);
    s.observe(ally)
        .has_effect(Ef::MARCI_BODYGUARDED)
        .assert_true();
}

#[test]
fn marci_bodyguard_passive_is_unbreakable_on_live_dota() {
    // Live Dota 7029 ground truth: Bodyguard passive (+30% base damage) is NOT breakable.
    let (mut s, [marci, _]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(20)
            .learn(Ab::MARCI_BODYGUARD, 4),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();

    // Positive control: L20 Marci + R4 Bodyguard has 159 avg dmg before Break in both engines.
    s.observe(marci).attack_damage.assert_in(Interval::data(
        "Positive control: R4 Bodyguard dmg before Break",
        157..=161,
    ));

    // Break Marci -> live Dota 7029 keeps 159 dmg.
    s.hero(marci).break_passives(3.s());
    s.observe(marci).broken.assert_true();
    s.observe(marci).attack_damage.assert_in(Interval::data(
        "Live Dota 7029 keeps Bodyguard +30% damage under Break",
        157..=161,
    ));
    s.wait_status_end(marci, StatusFlags::BROKEN);
}

#[test]
fn marci_bodyguard_applies_bodyguarded_modifier_to_marci_too() {
    // Live Dota 7029 ground truth: casting Bodyguard places `modifier_marci_bodyguarded` on BOTH
    // Marci and her ally (and Basic-dispelling the ally leaves `modifier_marci_bodyguarded` on Marci!).
    // dotaoss places `MARCI_BODYGUARDED` only on the ally and uses a synthetic `MARCI_BODYGUARD_BARRIER`.
    let (mut s, [marci, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(10)
            .learn(Ab::MARCI_BODYGUARD, 4),
        Seat::rad(HeroId::SVEN).east(140),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();

    s.hero(marci)
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_effect(ally, Ef::MARCI_BODYGUARDED);

    // Positive control: ally has MARCI_BODYGUARDED in both engines.
    s.observe(ally)
        .has_effect(Ef::MARCI_BODYGUARDED)
        .assert_true();
    // Live Dota 7029: Marci ALSO holds MARCI_BODYGUARDED (dotaoss: false)!
    s.observe(marci)
        .has_effect(Ef::MARCI_BODYGUARDED)
        .assert_true();

    // Basic dispel on ally removes ally's buff while Marci keeps hers.
    s.hero(ally).dispel(false, true);
    s.advance(100.ms());
    s.observe(ally)
        .has_effect(Ef::MARCI_BODYGUARDED)
        .assert_false();
    s.observe(marci)
        .has_effect(Ef::MARCI_BODYGUARDED)
        .assert_true();
    let _ = fx(0);
}

#[test]
fn marci_bodyguard_ally_loses_buff_when_marci_dies() {
    let (mut s, [marci, ally, _]) = TestServer::arena([
        Seat::rad(HeroId::MARCI)
            .level(10)
            .learn(Ab::MARCI_BODYGUARD, 4),
        Seat::rad(HeroId::SVEN).east(140),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();

    s.hero(marci)
        .cast_on(Ab::MARCI_BODYGUARD, ally)
        .until_effect(ally, Ef::MARCI_BODYGUARDED);

    // Positive control: ally holds Bodyguard while Marci lives.
    s.observe(ally)
        .has_effect(Ef::MARCI_BODYGUARDED)
        .assert_true();

    // When Marci dies, `modifier_marci_bodyguarded` drops off her guarded ally.
    s.hero(marci).suicide();
    s.advance(300.ms());
    s.observe(marci).alive.assert_false();
    s.observe(ally)
        .has_effect(Ef::MARCI_BODYGUARDED)
        .assert_false();
}
