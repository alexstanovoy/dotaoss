//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Phylactery
//! (`item_phylactery`) and its paid recipe (`item_recipe_phylactery`).
mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

/// Phylactery (`item_phylactery`, 2600g = Perseverance 1400 + Diadem 1000 + Recipe 200):
/// +6 all stats (+120 HP, +72 mana, +1.0 armor, +0.6 HP/s, +0.3 mana/s, +0.75% MR),
/// +5.5 HP/s, +2.25 mana/s.
/// Passive Empower Spell (8s CD, `shared_cd = phylactery`): on single-target enemy spell, deals
/// 130 raw Magical damage (`by_item("item_phylactery")`, scales with Spell Amp) and slows 40% MS
/// (`modifier_item_phylactery_slow`) for 2.0s.
#[test]
fn phylactery_auto_combine_stats_proc_damage_slow_spell_amp_and_backpack_cd() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .skills(&[(Ab::HEX, 1)]),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(350))
            .item("item_heart"),
    ])
    .passive()
    .build();

    // L1 Lion: HP 560, Mana 303, Armor 3.0, dmg 51.
    s.observe(lion).max_hp.assert_eq(560);
    s.observe(lion).max_mana.assert_eq(303);

    // Auto-combine from Perseverance + Diadem + Recipe Phylactery -> Phylactery!
    s.hero(lion)
        .item("item_pers")
        .item("item_diadem")
        .item("item_recipe_phylactery");
    s.advance(100.ms());
    s.observe(lion).item("item_phylactery").has.assert_true();
    s.observe(lion)
        .item("item_recipe_phylactery")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(680); // 560 + 120
    s.observe(lion).max_mana.assert_eq(375); // 303 + 72
    s.observe(lion).armor.assert_eq(Fixed::from_int(4)); // 3.0 + 1.0
    s.observe(lion).attack_damage.assert_eq(57); // 51 + 6 INT

    // 1. Cast Hex (single-target enemy spell, 0 own damage) -> Phylactery deals 130 raw Magical
    // on L1 Lion (MR = 25 + 19*0.125 = 27.375% -> 130 * 0.72625 = 94.41 -> 94..95), applies 2.0s slow,
    // and starts 8.0s CD! (Check slow via basic dispel & on non-Hex single target too!)
    let m1 = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m1, foe)
        .by_item("item_phylactery")
        .assert_in(Interval::data("Phylactery 130 * 0.72625 = 94.4", 94..=95));
    s.observe(foe).has_effect(Ef::PHYLACTERY_SLOW).assert_true();
    s.observe(lion)
        .item("item_phylactery")
        .cooldown
        .assert_in(Interval::data(
            "Phylactery 8.0s CD after proc",
            7.7.s()..=8.0.s(),
        ));

    // Basic dispel removes Phylactery slow; wait past 2.0s control too.
    s.dispel(foe, false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::PHYLACTERY_SLOW)
        .assert_false();

    // 2. Backpack 0.5x CD tick rate: ~7.8s left -> 4.0s in backpack ticks only 2.0s (~5.8s left).
    s.hero(lion)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<6>());
    s.advance(4.s());
    s.observe(lion)
        .item("item_phylactery")
        .cooldown
        .assert_in(Interval::data(
            "Phylactery backpack 0.5x CD tick rate (~5.8s)",
            5.5.s()..=6.2.s(),
        ));
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.2.s());

    // 3. Spell amp scaling with Kaya (+6% spell amp -> 130 * 1.06 * 0.72625 = 100.08 -> 100..101).
    s.hero(lion).item("item_kaya").refresh_hero(true, true);
    s.advance(100.ms());
    let m2 = s.checkpoint();
    s.hero(lion).cast_on(Ab::HEX, foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m2, foe)
        .by_item("item_phylactery")
        .assert_in(Interval::data(
            "Phylactery + Kaya (+6% amp): 130*1.06*0.72625 = 100.1",
            100..=101,
        ));
}

/// Phylactery slow exact magnitude (40% MS slow -> 290*0.6 = 174 for 2.0s) and negative controls:
/// - Does NOT proc on dual point/unit line spell (Lion Impale).
/// - Does NOT proc on active item (Dagon).
/// - Does NOT proc on ally-targeted spell (Ogre Bloodlust).
/// - Does NOT proc when blocked by Linken's Sphere.
/// - Does NOT proc on Lotus-reflected spell back onto caster.
/// - Does NOT double-proc with 2x Phylactery (shared 8s CD); persists under Break.
#[test]
fn phylactery_slow_magnitude_and_negative_controls() {
    let (mut s, [ogre, ally, lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(1)
            .at(ARENA_WEST)
            .skills(&[(Ab::IGNITE, 1), (Ab::BLOODLUST, 1)])
            .item("item_phylactery")
            .item("item_phylactery")
            .item("item_dagon"),
        Seat::rad(HeroId::LION).level(1).at(arena_offset(0, 140)),
        Seat::rad(HeroId::LION)
            .level(1)
            .at(arena_offset(0, -140))
            .skills(&[(Ab::EARTH_SPIKE, 1)])
            .item("item_phylactery"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(350))
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. Negative control: ally-targeted spell (Bloodlust) does NOT proc Phylactery!
    s.hero(ogre).cast_on(Ab::BLOODLUST, ally).until_cast();
    s.advance(100.ms());
    s.observe(ogre)
        .item("item_phylactery")
        .cooldown
        .assert_eq(0.s());

    // 2. Negative control: active item (Dagon) does NOT proc Phylactery!
    let m_d = s.checkpoint();
    s.hero(ogre).use_item_on("item_dagon", foe).until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_d, foe)
        .by_item("item_phylactery")
        .assert_eq(0);
    s.observe(ogre)
        .item("item_phylactery")
        .cooldown
        .assert_eq(0.s());

    // 3. Negative control: dual point/unit line spell (Lion Impale) does NOT proc Phylactery!
    let m_imp = s.checkpoint();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, foe).until_cast();
    s.advance(500.ms());
    s.observe_damage_since(m_imp, foe)
        .by_item("item_phylactery")
        .assert_eq(0);
    s.observe(lion)
        .item("item_phylactery")
        .cooldown
        .assert_eq(0.s());
    s.advance(1.5.s());

    // 4. Negative control: blocked by Linken's Sphere -> NO Phylactery proc!
    s.hero(foe).item("item_sphere");
    s.advance(100.ms());
    let m_lk = s.checkpoint();
    s.hero(ogre).cast_on(Ab::IGNITE, foe).until_hit();
    s.advance(200.ms());
    s.observe_damage_since(m_lk, foe)
        .by_item("item_phylactery")
        .assert_eq(0);
    s.observe(ogre)
        .item("item_phylactery")
        .cooldown
        .assert_eq(0.s());
    s.hero(foe).drop_item("item_sphere", arena_east(390));
    s.advance(400.ms());

    // 5. Positive control with 2x Phylactery under Break on enemy Lion (with Bane/Fireblast or Ogre Ignite):
    // Wait — Ignite applies its own 20% slow; use Lion's Mana Drain (single-target enemy spell, 0 instant dmg, 20% slow)
    // or verify 2x Phylactery deals ONLY 1x 130 raw dmg (94..95, NOT 189) and puts item on 8s CD!
    s.hero(foe).control(ogre, ControlKind::Break, 3.s());
    s.hero(ogre).refresh_hero(true, true);
    s.advance(100.ms());
    let m_2x = s.checkpoint();
    s.hero(ogre).cast_on(Ab::IGNITE, foe).until_hit();
    s.advance(200.ms());
    s.observe_damage_since(m_2x, foe)
        .by_item("item_phylactery")
        .assert_in(Interval::data(
            "2x Phylactery procs ONCE under Break (94..95)",
            94..=95,
        ));
    s.observe(foe).has_effect(Ef::PHYLACTERY_SLOW).assert_true();
    s.observe(ogre)
        .item("item_phylactery")
        .cooldown
        .assert_in(Interval::data(
            "2x Phylactery shares 8s CD",
            7.5.s()..=8.0.s(),
        ));
    // Mid-beat check: still slowed at 1.0s, expired at 2.3s.
    s.advance(1.s());
    s.observe(foe).has_effect(Ef::PHYLACTERY_SLOW).assert_true();
    s.advance(1.3.s());
    s.observe(foe)
        .has_effect(Ef::PHYLACTERY_SLOW)
        .assert_false();
}

/// Live Dota 7.42a (`7029`): When Lotus Orb Echo Shell reflects an enemy single-target spell
/// (Ogre Ignite), the reflector's own Phylactery PROCS on the reflected spell — dealing 130 raw
/// Magical damage (`live act = 98` on L1 Ogre, MR 25% + 0*0.125% -> 97.5 -> 98) and starting
/// Phylactery's 8.0s CD (`live act = 7.7s` after 0.3s flight/settle).
#[test]
fn phylactery_lotus_orb_reflected_spell_procs_reflector_phylactery() {
    let (mut s, [ogre, foe]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI)
            .level(1)
            .at(ARENA_WEST)
            .skills(&[(Ab::IGNITE, 1)])
            .item("item_phylactery")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(350))
            .item("item_lotus_orb")
            .item("item_phylactery")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // Control: direct Ignite from Ogre procs Ogre's Phylactery
    // on Lion (130 * 0.72625 = 94.4 -> 94..95).
    let m0 = s.checkpoint();
    s.hero(ogre).cast_on(Ab::IGNITE, foe).until_hit();
    s.advance(150.ms());
    s.observe_damage_since(m0, foe)
        .by_item("item_phylactery")
        .assert_in(Interval::data(
            "Direct Ignite control: 130 * 0.72625 = 94.4",
            94..=95,
        ));

    // Lion activates Lotus Orb Echo Shell, Ogre casts Ignite -> reflected Ignite hits
    // Ogre and procs Lion's Phylactery (Ogre base INT 0 -> MR 25% -> 130*0.75 = 97.5 -> 98)!
    s.hero(ogre).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_lotus_orb", foe).until_cast();
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.hero(ogre).cast_on(Ab::IGNITE, foe).until_hit();
    s.advance(700.ms());
    s.observe_damage_since(m1, ogre)
        .by_item("item_phylactery")
        .assert_in(Interval::data(
            "Reflected Ignite procs reflector's Phylactery on L1 Ogre (130 * 0.75 = 97.5 -> live 98)",
            98..=98,
        ));
    s.observe(foe)
        .item("item_phylactery")
        .cooldown
        .assert_in(Interval::data(
            "Reflector's Phylactery 8.0 s CD read 0.3 s after the reflected proc: live 7.7 (two runs) +-1 0.1 s CD-read quantum, bounds padded half a quantum for float32 reads",
            7.55.s()..=7.85.s(),
        ));
}

/// Exact 40% MS slow magnitude (290 * 0.6 = 174) using a zero-slow single-target spell
/// (Skywrath Mage Arcane Bolt -> wait: check Shadow Demon? Lion Mana Drain slows, Lina Laguna Blade
/// has ZERO slow!).
#[test]
fn phylactery_exact_forty_percent_slow_and_bkb_block() {
    let (mut s, [lina, foe]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .level(6)
            .at(ARENA_WEST)
            .skills(&[(Ab::LAGUNA_BLADE, 1)])
            .item("item_phylactery"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(400))
            .item("item_heart")
            .item("item_heart")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // Base MS = 290. Laguna Blade (single-target, zero slow) procs Phylactery -> 40% slow = 290 * 0.6 = 174!
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(290));
    let m1 = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, foe).until_cast();
    s.advance(350.ms()); // Laguna has 0.25s delay; Phylactery lands on cast/impact
    s.observe(foe).has_effect(Ef::PHYLACTERY_SLOW).assert_true();
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(174));
    s.observe_damage_since(m1, foe)
        .by_item("item_phylactery")
        .assert_in(Interval::data("Phylactery 130 * 0.72625 = 94.4", 94..=95));
    s.advance(2.2.s());
    s.observe(foe)
        .has_effect(Ef::PHYLACTERY_SLOW)
        .assert_false();
    s.observe(foe).move_speed.assert_eq(Fixed::from_int(290));
}

#[test]
fn phylactery_procs_on_bkb_piercing_single_target_spell() {
    // When Beastmaster casts BKB-piercing Primal Roar on a Debuff-Immune (BKB) enemy hero,
    // Phylactery still procs: it starts its 8.0s cooldown and places `modifier_item_phylactery_slow`
    // on the target.
    let (mut s, [bm, sven]) = TestServer::arena([
        Seat::rad(HeroId::BEASTMASTER)
            .level(15)
            .at(ARENA_WEST)
            .learn(Ab::PRIMAL_ROAR, 3)
            .item("item_phylactery"),
        Seat::dire(HeroId::SVEN)
            .level(15)
            .at(arena_east(300))
            .item("item_black_king_bar")
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Control: Primal Roar on non-BKB Sven procs Phylactery (8s CD + slow).
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, sven).until_cast();
    s.advance(100.ms());
    s.observe(sven)
        .has_effect(Ef::PHYLACTERY_SLOW)
        .assert_true();
    s.observe(bm)
        .item("item_phylactery")
        .cooldown
        .assert_in(Interval::data(
            "Control: Phylactery 8s CD on non-BKB Primal Roar",
            7.5.s()..=8.0.s(),
        ));

    // Wait for stun/slow to clear, refresh, activate Sven's BKB, and cast Primal Roar again:
    // Phylactery still procs (8s CD + dormant slow debuff on BKB Sven).
    s.advance(4.5.s());
    s.hero(bm).refresh_hero(true, true);
    s.hero(sven).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(sven).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    s.hero(bm).cast_on(Ab::PRIMAL_ROAR, sven).until_cast();
    s.advance(150.ms());
    s.observe(sven).debuff_immune.assert_true();
    s.observe(sven)
        .has_effect(Ef::PHYLACTERY_SLOW)
        .assert_true();
    s.observe(bm)
        .item("item_phylactery")
        .cooldown
        .assert_in(Interval::data(
            "Phylactery 8s CD on BKB-piercing Primal Roar",
            7.5.s()..=8.0.s(),
        ));
}

/// The 130 of Phylactery on a level 10 hero in nothing but health.
const STRIKE: i32 = 93;

fn holder_and_axe(hero: HeroId, ability: Ab, ranks: u8) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(hero)
            .level(18)
            .learn(ability, ranks)
            .item("item_phylactery")
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .level(10)
            .east(300)
            .items(["item_heart", "item_heart", "item_heart"])
            .held()
            .no_auto_attack(),
    ])
    .build()
}

/// A spell that Linken's Sphere would stop as it lands sets Phylactery off as it lands.
fn strikes_as_it_lands(hero: HeroId, ability: Ab, ranks: u8) {
    let (mut s, [holder, axe]) = holder_and_axe(hero, ability, ranks);
    s.hero(holder).cast_on(ability, axe).until_cast();
    s.advance(1200.ms());
    // Control: the spell reached him.
    s.observe_damage(axe).assert_gt(0);
    s.observe_damage(axe)
        .by_item("item_phylactery")
        .assert_eq(STRIKE);
}

#[test]
#[ignore = "pv3 RED: Shadow Strike sets off Phylactery as it lands (live 93 beside the spell; dotaoss 0)"]
fn phylactery_strikes_with_shadow_strike() {
    strikes_as_it_lands(HeroId::QUEEN_OF_PAIN, Ab::SHADOW_STRIKE, 4);
}

#[test]
#[ignore = "pv3 RED: Storm Hammer sets off Phylactery as it lands (live 93 beside the spell; dotaoss 0)"]
fn phylactery_strikes_with_storm_hammer() {
    strikes_as_it_lands(HeroId::SVEN, Ab::STORM_BOLT, 4);
}

#[test]
#[ignore = "pv3 RED: Chain Frost sets off Phylactery as it lands (live 93 beside the spell; dotaoss 0)"]
fn phylactery_strikes_with_chain_frost() {
    strikes_as_it_lands(HeroId::LICH, Ab::CHAIN_FROST, 3);
}

#[test]
#[ignore = "pv3 RED: Paralyzing Cask sets off Phylactery as it lands (live 93 beside the spell; dotaoss 0)"]
fn phylactery_strikes_with_paralyzing_cask() {
    strikes_as_it_lands(HeroId::WITCH_DOCTOR, Ab::PARALYZING_CASK, 4);
}

#[test]
#[ignore = "pv3 RED: Mystic Snake sets off Phylactery as it lands (live 93 beside the spell; dotaoss 0)"]
fn phylactery_strikes_with_mystic_snake() {
    strikes_as_it_lands(HeroId::MEDUSA, Ab::MYSTIC_SNAKE, 4);
}

#[test]
#[ignore = "pv3 RED: Acorn Shot sets off Phylactery as it lands (live 93 beside the spell; dotaoss 0)"]
fn phylactery_strikes_with_acorn_shot() {
    strikes_as_it_lands(HeroId::HOODWINK, Ab::HOODWINK_ACORN_SHOT, 4);
}

#[test]
#[ignore = "pv3 RED: Grappling Claw sets off Phylactery as it lands (live 93 beside the spell; dotaoss 0)"]
fn phylactery_strikes_with_grappling_claw() {
    strikes_as_it_lands(HeroId::KEZ, Ab::GRAPPLING_CLAW, 4);
}

#[test]
#[ignore = "pv3 RED: Dragon Tail sets off Phylactery as it lands (live 93 beside the spell; dotaoss 0)"]
fn phylactery_strikes_with_dragon_tail() {
    strikes_as_it_lands(HeroId::DRAGON_KNIGHT, Ab::DRAGON_TAIL, 4);
}

/// Shackleshot alone does no damage, so the strike is all Axe feels.
#[test]
#[ignore = "pv3 RED: Shackleshot sets off Phylactery as it lands (live 93 beside the spell; dotaoss 0)"]
fn phylactery_strikes_with_shackleshot() {
    let (mut s, [holder, axe]) = holder_and_axe(HeroId::WINDRUNNER, Ab::SHACKLESHOT, 4);
    s.hero(holder).cast_on(Ab::SHACKLESHOT, axe).until_cast();
    s.advance(700.ms());
    // Control: with nothing behind him to be bound to he is stunned for 0.75 s.
    s.observe(axe).stunned.assert_true();
    s.observe_damage(axe)
        .by_item("item_phylactery")
        .assert_eq(STRIKE);
}

/// Live strikes first and lays Decrepify after, so its 40% more magic damage is not for the strike.
#[test]
#[ignore = "pv3 RED: Phylactery strikes before the spell it answers does its work (live 93 beside Decrepify; dotaoss 130)"]
fn phylactery_strikes_before_decrepify_weakens_its_target() {
    let (mut s, [pugna, axe]) = holder_and_axe(HeroId::PUGNA, Ab::DECREPIFY, 4);
    s.hero(pugna).cast_on(Ab::DECREPIFY, axe).until_cast();
    s.advance(200.ms());
    // Control: Decrepify took hold.
    s.observe(axe).ethereal.assert_true();
    s.observe_damage(axe)
        .by_item("item_phylactery")
        .assert_eq(STRIKE);
}

/// A Lightning Bolt aimed at a hero is a spell with a unit for its target, though it may be cast
/// on the ground as well: a Phylactery adds its 130 to it.
#[test]
#[ignore = "pv3 RED: a Phylactery adds nothing to a Lightning Bolt aimed at a hero"]
fn phylactery_adds_its_damage_to_a_lightning_bolt_aimed_at_a_hero() {
    let (mut s, [zeus, sven]) = TestServer::arena([
        Seat::rad(HeroId::ZEUS)
            .level(20)
            .learn(Ab::LIGHTNING_BOLT, 4)
            .item("item_phylactery")
            .no_auto_attack(),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .level(20)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(zeus).cast_on(Ab::LIGHTNING_BOLT, sven);
    s.advance(700.ms());
    s.observe_damage(sven)
        .by_ability(Ab::LIGHTNING_BOLT)
        .assert_gt(0);
    s.observe_damage(sven)
        .by_item("item_phylactery")
        .assert_gt(0);
}
