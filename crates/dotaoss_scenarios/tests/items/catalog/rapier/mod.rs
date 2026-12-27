//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified black-box E2E tests for
//! Divine Rapier (`item_rapier`).
//!
//! Build 7029 KV: cost `5600` (`item_relic` 3400 + `item_demon_edge` 2200, 0-cost recipe),
//! `AbilityBehavior: TOGGLE`, `AbilityCooldown = 6`, `bonus_damage_base = 100`,
//! `bonus_damage = 250` (physical mode = `+350` dmg), `bonus_spell_amp = 25` (spell mode =
//! `+100` dmg + `+25%` spell amp), `AllowedInBackpack = 0`, `ItemSellable = 0`,
//! `IsTempestDoubleClonable = 0`, `ItemDisassembleRule = NEVER`.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

/// Sacred Relic + Demon Edge auto-combine into Divine Rapier (`+350` physical dmg in default
/// attack mode), ignores Mute and Break for passive damage, does NOT deal bonus damage on Manta
/// illusion attacks, drops on real death, and stays in inventory on Aegis reincarnation.
#[test]
fn rapier_combine_350_damage_mute_break_illusions_death_drop_and_aegis() {
    // L1 Mars: base dmg 53 (49..57). With Rapier (physical mode): 53 + 350 = 403.
    // Ranged target Lina (armor 3.5 -> /1.21, zero melee block):
    // Manta melee illusion deals 33% of 63 base dmg (49+10..57+10 = 59..67) / 1.21 = 16..=19/hit
    // (NOT 413 * 0.33 / 1.21 = 113/hit!).
    let (mut s, [mars, target]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .item("item_relic")
            .item("item_demon_edge"),
        Seat::dire(HeroId::LINA).east(1000).item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.observe(mars).item("item_rapier").has.assert_true();
    s.observe(mars).item("item_relic").has.assert_false();
    s.observe(mars).item("item_demon_edge").has.assert_false();
    s.observe(mars).attack_damage.assert_eq(403);

    // Mute and Break do not strip Rapier's +350 attack damage.
    s.hero(mars).mute(2.s()).break_passives(2.s());
    s.advance(100.ms());
    s.observe(mars).muted.assert_true();
    s.observe(mars).broken.assert_true();
    s.observe(mars).attack_damage.assert_eq(403);

    // Manta illusion does NOT deal Rapier's +350 green bonus damage on attacks.
    s.advance(2.1.s());
    s.hero(mars).item(ItemId::MANTA);
    s.advance(100.ms());
    s.observe(mars).attack_damage.assert_eq(413);
    s.hero(mars).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill0 = s.illusion(mars, 0);
    let ill1 = s.illusion(mars, 1);
    s.hero(mars).destroy(ill1);
    s.unit(ill0).hold();
    s.advance(100.ms());
    s.hero(target).at(arena_east(220)).hold();
    s.advance(100.ms());

    let m_ill = s.checkpoint();
    s.unit(ill0).attack(target).until_hit_on(target);
    s.unit(ill0).stop();
    s.observe_damage_since(m_ill, target)
        .by_attack()
        .assert_in(Interval::data(
            "Manta illusion deals 33% of 59..67 base dmg on 3.5 armor (no +350 Rapier dmg): 16..=19",
            16..=19,
        ));

    // With Aegis of the Immortal: dying reincarnates WITH Rapier still carried (does not drop).
    s.hero(mars).item("item_aegis");
    s.advance(100.ms());
    s.hero(mars).suicide();
    s.advance(5.5.s());
    s.observe(mars).alive.assert_true();
    s.observe(mars).item("item_rapier").has.assert_true();
    s.observe(mars).attack_damage.assert_eq(413);

    // Without Aegis: real death drops Rapier from inventory (gone after respawn).
    s.hero(mars).suicide();
    s.advance(200.ms());
    s.observe(mars).alive.assert_false();
    s.hero(mars).respawn();
    s.advance(100.ms());
    s.observe(mars).item("item_rapier").has.assert_false();
    s.observe(mars).attack_damage.assert_eq(63);
}

/// Divine Rapier toggles between physical mode (`+350` dmg, `0%` spell amp) and spell mode
/// (`+100` dmg, `+25%` spell amp) on a `6s` cooldown, and Mute blocks toggling.
#[test]
fn rapier_toggle_spell_amp_mode_6s_cd_and_mute_block() {
    // L6 Lion (R1 Finger of Death) vs L1 Sven (27% MR):
    // - Attack mode: 417 damage, +350 attack dmg.
    // - Spell mode (+25% spell amp): 417 * 1.25 = 521 damage, +100 attack dmg.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .learn(Ab::FINGER_OF_DEATH, 1)
            .item("item_rapier"),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Attack mode control: Finger deals 417 (0% spell amp).
    let m_atk = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_atk, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(417);

    // While Muted: toggling Rapier is blocked (cooldown remains 0, Finger stays 417).
    s.hero(lion).refresh_hero(true, true).mute(2.s());
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion).try_use_item("item_rapier").allow_rejected();
    s.advance(100.ms());
    s.observe(lion)
        .item("item_rapier")
        .cooldown
        .assert_eq(0.s());
    let m_muted = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_muted, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(417);

    // Wait for Mute to end, then toggle to spell mode -> 6s CD, +25% spell amp (521 dmg).
    s.advance(2.s());
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(lion).use_item("item_rapier").until_cast();
    s.observe(lion)
        .item("item_rapier")
        .cooldown
        .assert_in(Interval::data("Rapier toggle 6s CD", 5.5.s()..=6.0.s()));

    let m_spl = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_spl, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(521);

    // Wait out 6s CD, then toggle back to attack mode -> Finger returns to 417.
    s.advance(6.2.s());
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(lion).use_item("item_rapier").until_cast();
    let m_back = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_back, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(417);
}

/// Two Divine Rapiers stack physical attack damage (`+700` both attack, `+518` mixed, `+200`
/// both spell), while spell-mode `+25%` spell amplification does NOT stack across copies
/// (verified `521` Finger damage in both `dotaoss` and live Dota 7029).
#[test]
fn rapier_two_copies_stack_physical_damage_but_not_spell_amp() {
    // L6 Lion: INT 19 + 5*3.5 = 36.5 -> 36; base dmg 29..35 (avg 32) + 36 = 68.
    // - 2 physical Rapiers: 68 + 700 = 768 dmg, Finger = 417.
    // - 1 physical + 1 spell Rapier: 68 + 350 + 100 = 518 dmg, Finger = 521 (+25%).
    // - 2 spell Rapiers: 68 + 200 = 268 dmg, Finger stays 521 (non-stacking +25% spell amp).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .learn(Ab::FINGER_OF_DEATH, 1)
            .item("item_rapier")
            .item("item_rapier"),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 2 physical Rapiers stack +700 attack damage (68 + 700 = 768).
    s.observe(lion).attack_damage.assert_eq(768);

    // Toggle slot 0 Rapier -> spell mode (+25% amp, dmg 518).
    s.hero(lion).use_item("item_rapier").until_cast();
    s.advance(100.ms());
    s.observe(lion).attack_damage.assert_eq(518);

    // Wait 6.2s, swap slot 0 and slot 1 so the 2nd (physical) Rapier is in slot 0, toggle it too.
    s.advance(6.2.s());
    s.hero(lion).move_item(
        dotaoss_proto::ItemSlot::of::<0>(),
        dotaoss_proto::ItemSlot::of::<1>(),
    );
    s.advance(100.ms());
    s.hero(lion).use_item("item_rapier").until_cast();
    s.advance(100.ms());
    s.observe(lion).attack_damage.assert_eq(268);

    let m2 = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_eq(521);
}

/// Toggling Divine Rapier `0.5s` into a TP Scroll channel switches it to spell mode at once in
/// both engines (`401 -> 151` attack damage on Lion), and on live 7029 the TP still lands.
#[test]
fn rapier_toggle_mid_tp_scroll_switches_mode_and_keeps_the_channel() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .item("item_rapier")
            .item("item_tpscroll"),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    let fountain = super::begin_second_fountain_tp(&mut s, lion);
    s.observe(lion).attack_damage.assert_eq(401);

    s.hero(lion).try_use_item("item_rapier").allow_rejected();
    s.advance(300.ms());
    s.observe(lion).attack_damage.assert_eq(151);

    s.advance(2.7.s());
    super::assert_landed_at_fountain(&mut s, lion, fountain);
}

/// Tempest Double does not copy Divine Rapier (`IsTempestDoubleClonable = 0`), though it copies the
/// Ogre Axe beside it.
#[test]
fn rapier_is_not_copied_by_tempest_double() {
    super::assert_tempest_double_copies("item_rapier", false);
}

/// Live Dota 7029: Divine Rapier's spell-mode `+25%` spell amp stacks additively with Kaya (`+6%`
/// -> `+31%` total), and Divine Rapier cannot be moved into the backpack (`AllowedInBackpack = 0`).
#[test]
fn rapier_spell_mode_stacks_with_kaya_and_cannot_be_backpacked() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(6)
            .learn(Ab::FINGER_OF_DEATH, 1)
            .item("item_rapier")
            .item("item_kaya"),
        Seat::dire(HeroId::SVEN)
            .east(400)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Attack mode + Kaya (+6%): R1 Finger (600) vs L1 Sven (~26.6% MR -> 417 * 1.06 = ~442).
    let m_atk = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_atk, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Finger + Kaya (+6%) in attack mode (~442)",
            440..=444,
        ));

    // Toggle Rapier to spell mode (+25% + 6% = +31%): 417 * 1.31 = ~546!
    s.hero(lion).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.hero(lion).use_item("item_rapier").until_cast();
    let m_spl = s.checkpoint();
    s.hero(lion).cast_on(Ab::FINGER_OF_DEATH, foe).until_cast();
    s.advance(400.ms());
    s.observe_damage_since(m_spl, foe)
        .by_ability(Ab::FINGER_OF_DEATH)
        .assert_in(Interval::data(
            "Finger + Rapier spell mode (+25%) + Kaya (+6%) = +31% (~546)",
            544..=548,
        ));

    // Cannot move Divine Rapier to backpack (AllowedInBackpack = 0); stays in active inventory.
    s.hero(lion)
        .try_order(dotaoss_proto::Order::Swap {
            from: dotaoss_proto::ItemSlot::of::<0>(),
            to: dotaoss_proto::ItemSlot::of::<6>(),
        })
        .expect_any_rejected();
    s.observe(lion).item("item_rapier").has.assert_true();
}
