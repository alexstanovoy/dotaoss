//! Dota 7.42a (`build 7029`) parity tests for Mage Slayer (`item_mage_slayer`, 0g recipe).

use dotaoss_proto::{AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

mod dotaoss_only;
mod legacy_non_vscript;

#[test]
fn mage_slayer_combine_stats_spell_amp_debuff_all_damage_kinds_dot_timeline_and_lethality() {
    // Mage Slayer = Perseverance (1400) + Cloak (900) + Blades of Attack (450) + Orb of Venom (350) = 3100g:
    // - Passive: +18% MR (multiplicative), +5.5 HP regen, +2.5 mana regen, +12 damage.
    // - On-attack debuff (`modifier_item_mage_slayer_debuff`, 3.0s, Basic-dispellable):
    //   -40% outgoing spell damage (Magical, Pure, AND Physical spells!) + 35 DPS Physical DoT
    //   in 0.5s ticks (6 beats = 17.5 pre-armor each; lethal!).
    let (mut s, [es, lion, bane, slardar]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).level(1).item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .level(7)
            .east(120)
            .skills(&[(Ab::FINGER_OF_DEATH, 1)]),
        Seat::dire(HeroId::BANE)
            .level(7)
            .east(260)
            .skills(&[(Ab::BRAIN_SAP, 4)]),
        Seat::dire(HeroId::SLARDAR)
            .level(7)
            .east(-120)
            .skills(&[(Ab::SLITHEREEN_CRUSH, 4)]),
    ])
    .passive()
    .build();

    // Auto-combine from Perseverance + Cloak + Blades of Attack + Orb of Venom!
    s.hero(es)
        .item("item_pers")
        .item("item_cloak")
        .item("item_blades_of_attack")
        .item("item_orb_of_venom");
    s.advance(100.ms());
    s.observe(es).item("item_mage_slayer").has.assert_true();
    s.observe(es).item("item_pers").has.assert_false();
    s.observe(es).item("item_cloak").has.assert_false();
    s.observe(es)
        .item("item_blades_of_attack")
        .has
        .assert_false();
    s.observe(es).item("item_orb_of_venom").has.assert_false();

    // ES L1 base MR 27.25% + 18% multiplicative = 1 - 0.7275 * 0.82 = 40.345% -> 1000 Magic = 596.55.
    // ES L1 base avg dmg 56 + 40 (Heart STR) + 12 (Mage Slayer) = 108.
    let m_mr = s.checkpoint();
    s.hero(lion).hit(es, 1000, DamageKind::Magical);
    s.observe_damage_since(m_mr, es)
        .total()
        .assert_in(Interval::data(
            "ES base 27.25% + Mage Slayer 18% multiplicative MR (40.345%): 1000 Magic = 596.55",
            596..=597,
        ));
    s.hero(es).refresh_hero(false, true);
    s.observe(es).attack_damage.assert_eq(108);

    // 1. Clean baseline controls for Magical (Lion Finger 570), Pure (Bane Brain Sap 300),
    //    and Physical (Slardar Crush 300) against ES (40.345% MR, 4.00 armor -> phys mult 0.80645):
    let m_mag0 = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, es)
        .until_damage_on(es);
    s.observe_damage_since(m_mag0, es)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Clean Finger: 570 * 0.59655 = 340.03",
            340..=341,
        ));

    let m_pure0 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, es).until_damage_on(es);
    s.observe_damage_since(m_pure0, es)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(300);

    let m_phys0 = s.checkpoint();
    s.hero(slardar)
        .cast(Ab::SLITHEREEN_CRUSH)
        .until_damage_on(es);
    s.observe_damage_since(m_phys0, es)
        .by_ability(Ab::SLITHEREEN_CRUSH)
        .assert_in(Interval::data(
            "Clean Crush: 300 * 0.80645 = 241.94",
            241..=243,
        ));
    s.advance(1.s()); // let Crush stun wear off

    // 2. Apply Mage Slayer debuff to Lion -> verify 6-beat Physical DoT timeline (0.5s beats)!
    //    (Lion L7 has 4.70 armor -> 14/42/84: armor applies to the exact 17.5, not to 18,
    //     pinned by `mage_slayer_dot_applies_armor_to_exact_17_5_beat_not_prerounded_18`)
    s.hero(lion).refresh_hero(true, true);
    let m_dot = s.checkpoint();
    s.hero(es).attack(lion).until_hit().hold();
    s.observe(lion)
        .has_effect(Ef::MAGE_SLAYER_DEBUFF)
        .assert_true();
    s.advance(700.ms()); // 1 beat (t=0.5s)
    s.observe_damage_since(m_dot, lion)
        .by_item("item_mage_slayer")
        .assert_in(Interval::data("1 Mage Slayer DoT beat (live 14)", 14..=15));
    s.advance(1000.ms()); // 3 beats (t=0.5, 1.0, 1.5s)
    s.observe_damage_since(m_dot, lion)
        .by_item("item_mage_slayer")
        .assert_in(Interval::data("3 Mage Slayer DoT beats (live 42)", 42..=45));
    s.advance(1600.ms()); // all 6 beats + expired (t=3.3s)
    s.observe(lion)
        .has_effect(Ef::MAGE_SLAYER_DEBUFF)
        .assert_false();
    s.observe_damage_since(m_dot, lion)
        .by_item("item_mage_slayer")
        .assert_in(Interval::data(
            "All 6 Mage Slayer DoT beats (live 84)",
            84..=90,
        ));

    // 3. Re-apply debuff to Lion, Bane, Slardar -> verify -40% spell damage on Magical, Pure, Physical!
    s.hero(lion).refresh_hero(true, true);
    s.hero(es).attack(lion).until_hit().hold();
    let m_mag1 = s.checkpoint();
    s.hero(lion)
        .cast_on(Ab::FINGER_OF_DEATH, es)
        .until_damage_on(es);
    s.observe_damage_since(m_mag1, es)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Mage Slayer -40% Magical spell: 570 * 0.60 * 0.59655 = 204.02",
            204..=205,
        ));

    s.hero(bane).refresh_hero(true, true);
    s.hero(es)
        .at(arena_east(180))
        .attack(bane)
        .until_hit()
        .hold();
    let m_pure1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, es).until_damage_on(es);
    s.observe_damage_since(m_pure1, es)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(180);

    s.hero(slardar).refresh_hero(true, true);
    s.hero(es)
        .at(arena_east(-40))
        .attack(slardar)
        .until_hit()
        .hold();
    let m_phys1 = s.checkpoint();
    s.hero(slardar)
        .cast(Ab::SLITHEREEN_CRUSH)
        .until_damage_on(es);
    s.observe_damage_since(m_phys1, es)
        .by_ability(Ab::SLITHEREEN_CRUSH)
        .assert_in(Interval::data(
            "Mage Slayer -40% Physical spell: 300 * 0.60 * 0.80645 = 145.16",
            144..=146,
        ));
    s.advance(1.s());

    // 4. Lethality: 1 HP hero dies to Mage Slayer DoT!
    s.hero(es)
        .at(arena_east(40))
        .attack(lion)
        .until_hit()
        .hold();
    s.set_hp(lion, 1);
    s.wait_for_death(lion, 1500.ms());
    s.observe(lion).alive.assert_false();
}

#[test]
fn mage_slayer_dispel_bkb_miss_stacking_mute_break_backpack_and_manta_mr() {
    // 1. Manta illusion does NOT inherit Mage Slayer's +18% MR (100 * 300% * 0.715 = 214.5).
    // 2. Basic dispel cleanses Mage Slayer debuff (stops DoT beats).
    // 3. Mage Slayer applies debuff through BKB (probing live Dota 7029 DoT through BKB); Windrun miss does NOT apply it!
    // 4. 2x Mage Slayer stacks MR multiplicatively (51.92%) and +12 dmg (+24); Mute & Break preserve it; backpack removes!
    let (mut s, [es, foe, wr]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_mage_slayer")
            .item(ItemId::MANTA),
        Seat::dire(HeroId::EARTHSHAKER)
            .level(1)
            .east(150)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::WINDRUNNER)
            .level(1)
            .east(-250)
            .skills(&[(Ab::WINDRUN, 1)]),
    ])
    .passive()
    .build();

    // 1. Manta illusion does NOT inherit Mage Slayer's 18% MR!
    s.hero(es).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill1 = s.illusion(es, 0);
    let ill2 = s.illusion(es, 1);
    let m_ill = s.checkpoint();
    s.hero(es).damage_on(ill1, 100, DamageKind::Magical);
    s.observe_damage_since(m_ill, ill1)
        .total()
        .assert_in(Interval::data(
            "Manta illusion does not inherit Mage Slayer MR (100 * 300% * 0.715 = 214.5)",
            214..=215,
        ));
    s.hero(es).destroy(ill1);
    s.hero(es).destroy(ill2);

    // 2. Basic dispel cleanses debuff immediately (0 DoT damage after dispel)!
    s.hero(es).attack(foe).until_hit().hold();
    s.observe(foe)
        .has_effect(Ef::MAGE_SLAYER_DEBUFF)
        .assert_true();
    s.dispel(foe, false, false);
    s.observe(foe)
        .has_effect(Ef::MAGE_SLAYER_DEBUFF)
        .assert_false();
    let m_after = s.checkpoint();
    s.advance(1.s());
    s.observe_damage_since(m_after, foe)
        .by_item("item_mage_slayer")
        .assert_eq(0);

    // 3. BKB: attacking BKB target still places dormant/active Mage Slayer debuff; check DoT behavior!
    //    Windrun 100% evasion miss does NOT apply Mage Slayer debuff!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(es).attack(foe).until_hit().hold();
    s.observe(foe)
        .has_effect(Ef::MAGE_SLAYER_DEBUFF)
        .assert_true();
    s.advance(700.ms());
    s.observe_damage_since(m_bkb, foe)
        .by_item("item_mage_slayer")
        .assert_in(Interval::data(
            "Mage Slayer Physical DoT beat through BKB",
            13..=16,
        ));

    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.hero(es).at(arena_east(-150)).attack(wr);
    s.advance(1200.ms());
    s.hero(es).hold();
    s.observe(wr)
        .has_effect(Ef::MAGE_SLAYER_DEBUFF)
        .assert_false();

    // 4. 2x Mage Slayer stacks MR multiplicatively (51.92%) and +24 dmg; Mute & Break preserve!
    s.hero(es)
        .item("item_mage_slayer")
        .item(ItemId::HEART)
        .refresh_hero(false, true);
    let m_2x = s.checkpoint();
    s.hero(foe).hit(es, 1000, DamageKind::Magical);
    s.observe_damage_since(m_2x, es)
        .total()
        .assert_in(Interval::data(
            "ES+Manta 28.5% + 2x 18% MR (51.92%): 1000 Magic = 480.77",
            480..=481,
        ));
    s.observe(es).attack_damage.assert_eq(130);
    s.hero(es)
        .refresh_hero(false, true)
        .mute(2.s())
        .break_passives(2.s());
    s.advance(100.ms());
    let m_mb = s.checkpoint();
    s.hero(foe).hit(es, 1000, DamageKind::Magical);
    s.observe_damage_since(m_mb, es)
        .total()
        .assert_in(Interval::data(
            "Mute+Break preserve 2x Mage Slayer MR: 1000 Magic = 480.77",
            480..=481,
        ));
    s.advance(2.s());

    // 5. Backpack removes 1 copy (41.37% MR -> 1000 Magic = 586.3, dmg 118); unbackpack restores!
    s.hero(es)
        .refresh_hero(false, true)
        .backpack("item_mage_slayer", 0);
    let m_bp = s.checkpoint();
    s.hero(foe).hit(es, 1000, DamageKind::Magical);
    s.observe_damage_since(m_bp, es)
        .total()
        .assert_in(Interval::data(
            "Backpacked 1 Mage Slayer leaves 41.37% MR: 1000 Magic = 586.3",
            586..=587,
        ));
    s.observe(es).attack_damage.assert_eq(118);
    s.advance(5500.ms());
    s.hero(es)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>());
    s.advance(6.5.s());
    s.hero(es).refresh_hero(false, true);
    let m_unbp = s.checkpoint();
    s.hero(foe).hit(es, 1000, DamageKind::Magical);
    s.observe_damage_since(m_unbp, es)
        .total()
        .assert_in(Interval::data(
            "Unbackpacked 2nd Mage Slayer restores 51.92% MR: 1000 Magic = 480.77",
            480..=481,
        ));
}

#[test]
fn mage_slayer_manta_illusion_applies_debuff_and_spell_amp_cut() {
    // Live Dota 7.42a: Manta illusions DO apply `modifier_item_mage_slayer_debuff`, with
    // `spell_amp_debuff` scaled by Manta's `illusion_effectiveness = 35%` (40% * 35% = 14% ->
    // Bane Brain Sap 300 Pure * (1 - 0.14) = 258 Pure)!
    let (mut s, [es, bane]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_mage_slayer")
            .item(ItemId::MANTA)
            .item(ItemId::HEART),
        Seat::dire(HeroId::BANE)
            .level(7)
            .east(200)
            .skills(&[(Ab::BRAIN_SAP, 4)]),
    ])
    .passive()
    .build();

    // Positive control: clean Bane Brain Sap = 300 Pure.
    let m0 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, es).until_damage_on(es);
    s.observe_damage_since(m0, es)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(300);

    // Manta illusion attacks Bane -> applies `modifier_item_mage_slayer_debuff`!
    s.hero(es).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill1 = s.illusion(es, 0);
    let ill2 = s.illusion(es, 1);
    s.hero(es).destroy(ill2);
    s.unit(ill1).stop();
    s.advance(100.ms());
    s.unit(ill1).attack(bane).until_hit().hold();
    s.observe(bane)
        .has_effect(Ef::MAGE_SLAYER_DEBUFF)
        .assert_true();
    s.hero(es).destroy(ill1);

    // Probing exact spell amp cut from Manta illusion debuff (35% * 40% = 14% -> 258 vs full 40% -> 180)!
    s.hero(bane).refresh_hero(true, true);
    let m1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, es).until_damage_on(es);
    s.observe_damage_since(m1, es)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(258);
}

#[test]
fn mage_slayer_dot_applies_armor_to_exact_17_5_beat_not_prerounded_18() {
    // 35 DPS in 0.5s beats = exact 17.5 pre-armor Physical per beat.
    // - Control (0-armor Tiny L1, same DoT): 18 after 1 beat (+0.7s) and 90 at +3.3s in both engines,
    //   so the beat cadence and the half-up rounding of an unmitigated 17.5 agree.
    // - Subject (L7 Lion, 4.70 armor in both engines: phys mult = 1/1.282): live mitigates the exact
    //   17.5 -> 13.65 -> 14 per beat (14/42/84), where a pre-rounded 18 would give 15 per beat.
    let (mut s, [es, lion, tiny]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_mage_slayer"),
        Seat::dire(HeroId::LION).level(7).east(120),
        Seat::dire(HeroId::TINY).level(1).offset(120, 300),
    ])
    .passive()
    .build();

    s.observe(tiny).armor.assert_eq(Fixed::ZERO);
    s.observe(lion).armor.assert_eq(Fixed::from_ratio(47, 10));

    // Control: unmitigated beats on 0-armor Tiny.
    let m_ctrl = s.checkpoint();
    s.hero(es).attack(tiny).until_hit().hold();
    s.advance(700.ms());
    s.observe_damage_since(m_ctrl, tiny)
        .by_item("item_mage_slayer")
        .assert_eq(18);
    s.advance(2600.ms());
    s.observe_damage_since(m_ctrl, tiny)
        .by_item("item_mage_slayer")
        .assert_eq(90);
    s.advance(1.s());

    // Subject: mitigated beats on 4.70-armor Lion.
    let m_dot = s.checkpoint();
    s.hero(es).attack(lion).until_hit().hold();
    s.advance(700.ms());
    s.observe_damage_since(m_dot, lion)
        .by_item("item_mage_slayer")
        .assert_eq(14);
    s.advance(1000.ms());
    s.observe_damage_since(m_dot, lion)
        .by_item("item_mage_slayer")
        .assert_eq(42);
    s.advance(1600.ms());
    s.observe_damage_since(m_dot, lion)
        .by_item("item_mage_slayer")
        .assert_eq(84);
}

/// Mage Slayer + Kaya spell amp stacking (additive), BKB suppression of -40% spell amp cut,
/// Dagon item spell damage cut, +2.5 MP/s regen (and illusion inheritance), and S&Y Status
/// Resistance shortening Mage Slayer debuff duration.
#[test]
fn mage_slayer_kaya_bkb_dagon_regen_illusion_and_status_resist() {
    let (mut s, [es, bane, lion]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_mage_slayer")
            .item(ItemId::MANTA)
            .item(ItemId::HEART),
        Seat::dire(HeroId::BANE)
            .level(7)
            .east(120)
            .skills(&[(Ab::BRAIN_SAP, 4)])
            .item("item_kaya")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION)
            .level(7)
            .offset(0, 140)
            .item("item_dagon")
            .item("item_sange_and_yasha"),
    ])
    .passive()
    .build();

    // 1. Clean Kaya (+6%) Brain Sap = 300 * 1.06 = 318 Pure.
    let m0 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, es).until_damage_on(es);
    s.observe_damage_since(m0, es)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(318);

    // 2. Mage Slayer (-40%) + Kaya (+6%): additive 300 * 0.66 = 198 Pure.
    s.hero(bane).refresh_hero(true, true);
    s.hero(es).attack(bane).until_hit().hold();
    let m1 = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, es).until_damage_on(es);
    s.observe_damage_since(m1, es)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(198);

    // 3. BKB active on debuffed Bane suppresses -40% spell amp cut (318 Pure).
    s.hero(bane).refresh_hero(true, true);
    s.hero(bane).use_item("item_black_king_bar").until_cast();
    s.hero(es).attack(bane).until_hit().hold();
    s.observe(bane)
        .has_effect(Ef::MAGE_SLAYER_DEBUFF)
        .assert_true();
    let m_bkb = s.checkpoint();
    s.hero(bane).cast_on(Ab::BRAIN_SAP, es).until_damage_on(es);
    s.observe_damage_since(m_bkb, es)
        .by_ability(Ab::BRAIN_SAP)
        .assert_eq(318);

    // 4. Dagon 1 (400 Magical) on ES with Mage Slayer (+18% MR) + Manta (+10 INT = +1% MR):
    //    clean = 235; under Mage Slayer (-40%) = 141. S&Y 16% SR shortens 3.0s debuff to 2.52s.
    s.hero(es).refresh_hero(false, true);
    let md0 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_dagon", es)
        .until_damage_on(es);
    s.observe_damage_since(md0, es)
        .by_item("item_dagon")
        .assert_eq(235);

    s.hero(lion).refresh_hero(true, true);
    s.hero(es).attack(lion).until_hit().hold();
    let md1 = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_dagon", es)
        .until_damage_on(es);
    s.observe_damage_since(md1, es)
        .by_item("item_dagon")
        .assert_eq(141);
    s.advance(2.3.s());
    s.observe(lion)
        .has_effect(Ef::MAGE_SLAYER_DEBUFF)
        .assert_true();
    s.advance(500.ms());
    s.observe(lion)
        .has_effect(Ef::MAGE_SLAYER_DEBUFF)
        .assert_false();

    // 5. Passive +2.5 MP/s regen on ES & Manta illusion (base 1.60 + 2.5 = 4.10 MP/s -> +41 in 10s).
    s.hero(es).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(es, 0);
    s.set_mana(es, 50);
    s.set_mana(ill0, 50);
    s.advance(10.s());
    s.observe(es).mana.assert_eq(91);
    s.observe(ill0).mana.assert_eq(91);
}
