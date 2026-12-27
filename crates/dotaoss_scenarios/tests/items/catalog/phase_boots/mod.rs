//! Dota 7.42a (`build 7029`) parity tests for Phase Boots (`item_phase_boots`) and its 0g recipe
//! (`item_recipe_phase_boots`).

use dotaoss_proto::{ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn phase_boots_combine_melee_ranged_passive_and_active_ms_phased_cd_and_duration() {
    // Phase Boots = Boots of Speed + Chainmail + Blades of Attack (1450g, 0g recipe):
    // - Passive: +55 MS melee / +45 MS ranged, +15 damage, +4 armor (boots MS does NOT stack; dmg & armor stack!).
    // - Active Phase: 0 mana, 8.0s CD, 3.0s duration, +20% MS melee / +10% MS ranged, Phased status
    //   (`modifier_item_phase_boots_active`, undispellable, which a test of its own shows).
    let (mut s, [es, lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).level(1),
        Seat::rad(HeroId::LION).level(1).east(220),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(900)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // Auto-combine from Boots + Chainmail + Blades of Attack on Earthshaker!
    s.hero(es)
        .item("item_boots")
        .item("item_chainmail")
        .item("item_blades_of_attack");
    s.advance(100.ms());
    s.observe(es).item("item_phase_boots").has.assert_true();
    s.observe(es).item("item_boots").has.assert_false();
    s.observe(es).item("item_chainmail").has.assert_false();
    s.observe(es)
        .item("item_blades_of_attack")
        .has
        .assert_false();

    // Melee passive: ES base MS 315 + 55 = 370, armor 4 + 4 = 8, dmg 56 + 15 = 71.
    s.observe(es).move_speed.assert_eq(Fixed::from_int(370));
    s.observe(es).armor.assert_eq(Fixed::from_int(8));
    s.observe(es).attack_damage.assert_eq(71);

    // Ranged passive: Lion base MS 290 + 45 = 335, armor 3 + 4 = 7, dmg 51 + 15 = 66.
    s.hero(lion).item("item_phase_boots");
    s.observe(lion).move_speed.assert_eq(Fixed::from_int(335));
    s.observe(lion).armor.assert_eq(Fixed::from_int(7));
    s.observe(lion).attack_damage.assert_eq(66);

    // Active Phase: Melee +20% (370 * 1.20 = 444), Ranged +10% (335 * 1.10 = 368.5), 8.0s CD, 0 mana, 3.0s dur!
    s.set_mana(es, 100);
    s.hero(es).use_item("item_phase_boots").until_cast();
    s.hero(lion).use_item("item_phase_boots").until_cast();
    s.observe(es).mana.assert_eq(100);
    s.observe(es)
        .item("item_phase_boots")
        .cooldown
        .assert_in(Interval::data(
            "Phase Boots CD = 8.0s",
            7700.ms()..=8050.ms(),
        ));
    s.observe(es).phased.assert_true();
    s.observe(es)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_true();
    s.observe(es).move_speed.assert_eq(Fixed::from_int(444));
    s.observe(lion).phased.assert_true();
    s.observe(lion)
        .move_speed
        .assert_eq(Fixed::from_ratio(737, 2)); // 368.5

    // A test of its own shows that no dispel takes the buff off;
    // verify full 3.0s Phase duration timeline on both melee ES and ranged Lion!
    s.advance(2500.ms());
    s.observe(es).phased.assert_true();
    s.observe(es).move_speed.assert_eq(Fixed::from_int(444));
    s.observe(lion).phased.assert_true();
    s.observe(lion)
        .move_speed
        .assert_eq(Fixed::from_ratio(737, 2));
    s.advance(800.ms());
    s.observe(es).phased.assert_false();
    s.observe(es)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_false();
    s.observe(es).move_speed.assert_eq(Fixed::from_int(370));
    s.observe(lion).phased.assert_false();
    s.observe(lion)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_false();
    s.observe(lion).move_speed.assert_eq(Fixed::from_int(335));
}

#[test]
fn phase_boots_active_buff_is_undispellable_by_basic_and_strong_dispel() {
    // Positive control: Ghost Scepter (`item_ghost`, ethereal) IS removed by Basic Dispel,
    // while Phase Boots active (`modifier_item_phase_boots_active`) survives BOTH Basic and Strong Dispel!
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_phase_boots")
            .item("item_ghost"),
        Seat::dire(HeroId::LION).level(1).east(1000),
    ])
    .passive()
    .build();

    s.hero(lion).use_item("item_ghost").until_cast();
    s.hero(lion).use_item("item_phase_boots").until_cast();
    s.observe(lion).ethereal.assert_true();
    s.observe(lion).phased.assert_true();
    s.observe(lion)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_true();
    s.observe(lion)
        .move_speed
        .assert_eq(Fixed::from_ratio(737, 2));

    // Basic dispel removes Ghost Scepter (control), NOT Phase Boots active!
    s.dispel(lion, false, true);
    s.observe(lion).ethereal.assert_false();
    s.observe(lion).phased.assert_true();
    s.observe(lion)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_true();
    s.observe(lion)
        .move_speed
        .assert_eq(Fixed::from_ratio(737, 2));

    // Strong dispel also preserves Phase Boots active!
    s.dispel(lion, true, true);
    s.observe(lion).phased.assert_true();
    s.observe(lion)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_true();
    s.observe(lion)
        .move_speed
        .assert_eq(Fixed::from_ratio(737, 2));
}

#[test]
fn phase_boots_ignore_channel_mid_tp_controls_stacking_backpack_and_manta_illusion() {
    // 1. `IGNORE_CHANNEL`: using Phase Boots during TP Scroll channel activates Phase (8s CD, phased=true)
    //    WITHOUT cancelling TP Scroll (hero completes teleport to destination)!
    // 2. Works while Silenced and Rooted; blocked by Mute!
    // 3. 2x Phase Boots: MS does NOT stack (stays +55 -> 370), while +15 dmg (+30 -> 86) & +4 armor (+8 -> 12) DO stack!
    // 4. Manta illusion inherits +55 flat MS, NOT +15 dmg or +4 armor!
    let (mut s, [es, ctrl, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item(ItemId::MANTA)
            .item("item_phase_boots")
            .item("item_tpscroll"),
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .east(200)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION).level(1).east(1400),
    ])
    .passive()
    .build();

    // 1. Manta illusion inherits Phase Boots' +55 MS (315+55=370 vs 315; Manta adds +6% MS ->
    //    ctrl: 315 * 1.06 = 333.9; es: 370 * 1.06 = 392.2), NOT +15 dmg or +4 armor!
    s.hero(ctrl).use_item(ItemId::MANTA).until_cast();
    s.hero(es).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill_ctrl = s.illusion(ctrl, 0);
    let ill_es = s.illusion(es, 0);
    // Manta +26 AGI = +4.3333 armor (ES base 4 + 26/6 = 25/3 = 8.3333): both illusions have 25/3 (no +4 armor!).
    s.observe(ill_ctrl)
        .armor
        .assert_eq(Fixed::from_ratio(25, 3));
    s.observe(ill_es).armor.assert_eq(Fixed::from_ratio(25, 3));
    s.observe(ill_ctrl)
        .move_speed
        .assert_eq(Fixed::from_ratio(3339, 10)); // 333.9
    s.observe(ill_es)
        .move_speed
        .assert_eq(Fixed::from_ratio(1961, 5)); // 392.2

    // 2. `IGNORE_CHANNEL` mid-TP Scroll: start TP from a clear spot to east(1000), press Phase Boots
    //    at +0.6s -> Phase activates (phased=true) AND TP completes away from origin!
    s.hero(es)
        .at(arena_east(-250))
        .hold()
        .refresh_hero(true, true);
    s.hero(es).use_item_on("item_tpscroll", arena_east(1000));
    s.advance(600.ms());
    s.hero(es).use_item("item_phase_boots").until_cast();
    s.observe(es).phased.assert_true();
    s.advance(3.s());
    s.observe(es)
        .pos
        .assert_outside(arena_east(-250), Fixed::from_int(400));

    // 3. 2x Phase Boots: MS stays max (+55 -> 392.2 with Manta), armor +8 (25/3 + 8 = 49/3), dmg +30!
    //    Wait 600ms after relocating away from Radiant tower so tower +3 armor aura linger clears!
    s.hero(es)
        .at(arena_east(500))
        .hold()
        .item("item_phase_boots")
        .refresh_hero(true, true);
    s.advance(600.ms());
    s.observe(es)
        .move_speed
        .assert_eq(Fixed::from_ratio(1961, 5));
    s.observe(es).armor.assert_eq(Fixed::from_ratio(49, 3));
    s.observe(es).attack_damage.assert_eq(96); // 56 + 10 (Manta STR) + 30 (2x Phase)

    // 4. Works while Silenced + Rooted; backpack removes 1 copy's +4 armor/+15 dmg; Mute blocks active!
    s.hero(es)
        .control(es, ControlKind::Silence, 2.s())
        .root_self(2.s());
    s.advance(100.ms());
    s.hero(es).use_item("item_phase_boots").until_cast();
    s.observe(es).phased.assert_true();
    s.advance(3.5.s());

    s.hero(es).backpack("item_phase_boots", 0);
    s.observe(es).armor.assert_eq(Fixed::from_ratio(37, 3));
    s.advance(5500.ms());
    s.hero(es)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>());
    s.advance(6.5.s());
    s.observe(es).armor.assert_eq(Fixed::from_ratio(49, 3));

    s.hero(es).refresh_hero(true, true).mute(2.s());
    s.advance(100.ms());
    s.hero(es)
        .try_use_item("item_phase_boots")
        .expect_any_rejected();
    s.observe(es).phased.assert_false();
}

#[test]
#[ignore = "pv3 RED: moving Phase Boots to backpack immediately ends modifier_item_phase_boots_active on live 7029 (act active=false, phased=false, ms=315); dotaoss SOFT leaves Phase active (true, true, 378)"]
fn phase_boots_active_buff_ends_immediately_when_backpacked() {
    // Live Dota 7029: moving Phase Boots into the backpack while Phase (`modifier_item_phase_boots_active`)
    // is active immediately strips the buff and Phased status instead of letting the 3.0s buff linger.
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_phase_boots"),
        Seat::dire(HeroId::LION).level(1).east(1000),
    ])
    .passive()
    .build();

    // Control: activating Phase Boots grants PHASE_BOOTS_ACTIVE and +20% MS (370 -> 444).
    s.hero(es).use_item("item_phase_boots").until_cast();
    s.observe(es)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_true();
    s.observe(es).move_speed.assert_eq(Fixed::from_int(444));

    // Probe: move Phase Boots to backpack slot 0 -> buff is removed immediately on live 7029.
    s.hero(es).backpack("item_phase_boots", 0);
    s.advance(150.ms());
    s.observe(es)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_false();
    s.observe(es).phased.assert_false();
    s.observe(es).move_speed.assert_eq(Fixed::from_int(315));
}

#[test]
#[ignore = "pv3 RED: dropping Phase Boots immediately ends modifier_item_phase_boots_active on live 7029 (act active=false, phased=false, ms=315); dotaoss SOFT leaves Phase active (true, true, 378)"]
fn phase_boots_active_buff_ends_immediately_when_dropped() {
    // Live Dota 7029: dropping Phase Boots onto the ground while Phase is active immediately
    // strips `modifier_item_phase_boots_active` and Phased status.
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .item("item_phase_boots"),
        Seat::dire(HeroId::LION).level(1).east(1000),
    ])
    .passive()
    .build();

    // Control: activating Phase Boots grants PHASE_BOOTS_ACTIVE and phased=true.
    s.hero(es).use_item("item_phase_boots").until_cast();
    s.observe(es)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_true();
    s.observe(es).phased.assert_true();

    // Probe: drop Phase Boots adjacent -> buff is stripped immediately on live 7029.
    s.hero(es).drop_item("item_phase_boots", arena_east(60));
    s.advance(250.ms());
    s.observe(es).item("item_phase_boots").has.assert_false();
    s.observe(es)
        .has_effect(Ef::PHASE_BOOTS_ACTIVE)
        .assert_false();
    s.observe(es).phased.assert_false();
    s.observe(es).move_speed.assert_eq(Fixed::from_int(315));
}
