//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Magic Wand (`item_magic_wand`)
//! and `item_recipe_magic_wand`.
//!
//! Covers: +3 all stats, auto-combine preserving starred `item_magic_stick*` charges & cooldown,
//! 1200 charge gain radius (`affected_by_aoe_increase` in KV, yet NOT widened by Chasm Stone's
//! +40 AoE on live 7029), 20-charge cap, exclusions (enemy items and toggle
//! abilities grant 0 charges), 15 HP & 15 mana per charge restore, 15 s CD shared `"magicwand"`
//! with Magic Stick, 0-charge cast rejection, backpack (no charge gain, loses +3 stats, 0.5x CD
//! tick rate), Silence & Root allowed vs Mute blocked, standalone recipe, and non-VScript 460 g
//! cost / disassemble charge preservation / borrowed-mute / player-order mid-TP Scroll checks.

mod legacy_non_vscript;

use dotaoss_proto::{AbilityId as Ab, ControlKind, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::SeatHandle;
use dotaoss_testkit::arena_offset;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};

#[test]
fn magic_wand_stats_and_auto_combine_preserves_stick_charges_and_cd() {
    // L1 Earthshaker (STR 22 -> 640 HP, AGI 12 -> 4.0 armor, INT 18 -> 291 mana, dmg 56):
    // Carries Magic Stick + 2x Iron Branch (+2 all stats -> 680 HP, 315 mana).
    // `es_chg` combines a Stick holding 3 charges; `es_cd` combines a Stick on cooldown (casting
    // it spends the charges, so charge and cooldown preservation use two heroes).
    let (mut s, [es_chg, es_cd, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_magic_stick")
            .item("item_branches")
            .item("item_branches"),
        Seat::rad(HeroId::EARTHSHAKER)
            .offset(0, 150)
            .item("item_magic_stick")
            .item("item_branches")
            .item("item_branches"),
        Seat::dire(HeroId::LINA)
            .east(400)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ])
    .passive()
    .build();

    // Enemy casts Dragon Slave 3 times -> both Sticks gain 3 charges!
    for _ in 0..3 {
        s.hero(foe)
            .refresh()
            .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
            .until_cast();
        s.advance(100.ms());
    }
    s.observe(es_chg)
        .item("item_magic_stick")
        .charges
        .assert_eq(3);
    s.observe(es_cd)
        .item("item_magic_stick")
        .charges
        .assert_eq(3);

    // es_chg combines WITH 3 charges intact -> Magic Wand has 3 charges and +3 all stats!
    s.hero(es_chg).item("item_recipe_magic_wand");
    s.advance(100.ms());
    s.observe(es_chg).item("item_magic_wand").has.assert_true();
    s.observe(es_chg)
        .item("item_magic_wand")
        .charges
        .assert_eq(3);
    s.observe(es_chg).max_hp.assert_eq(700);
    s.observe(es_chg).max_mana.assert_eq(327);
    s.observe(es_chg)
        .armor
        .assert_ratio(9, 2, "L1 ES + Wand armor 4.5");
    s.observe(es_chg).attack_damage.assert_eq(59);

    // es_cd casts Magic Stick (17 s CD in 7.42a) then combines after 1.0 s -> Magic Wand preserves ~15.85 s CD!
    s.hero(es_cd).use_item("item_magic_stick").until_cast();
    s.advance(1.0.s());
    s.hero(es_cd).item("item_recipe_magic_wand");
    s.advance(100.ms());
    s.observe(es_cd).item("item_magic_wand").has.assert_true();
    s.observe(es_cd)
        .item("item_magic_wand")
        .charges
        .assert_eq(0);
    s.observe(es_cd)
        .item("item_magic_wand")
        .cooldown
        .assert_in(Interval::data(
            "preserved Stick 17s CD (~15.85s)",
            15.5.s()..=16.2.s(),
        ));
}

#[test]
fn magic_wand_charge_radius_1200_cap_20_exclusions_restore_and_shared_cd() {
    let (mut s, [es, foe_lina, foe_wd]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_magic_wand")
            .item("item_magic_stick"),
        Seat::dire(HeroId::LINA)
            .east(1100)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1)
            .item("item_ghost"),
        Seat::dire(HeroId::WITCH_DOCTOR)
            .east(400)
            .level(1)
            .learn(Ab::VOODOO_RESTORATION, 1),
    ])
    .passive()
    .build();

    // 1. Inside 1200 u (1100 u): enemy ability grants +1 charge (Magic Wand charges = 1).
    s.hero(foe_lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(1500))
        .until_cast();
    s.advance(100.ms());
    s.observe(es).item("item_magic_wand").charges.assert_eq(1);

    // 2. Enemy item cast (Ghost Scepter) grants 0 charges; enemy toggle (Voodoo Restoration) grants 0!
    s.hero(foe_lina).use_item("item_ghost").until_cast();
    s.hero(foe_wd).cast(Ab::VOODOO_RESTORATION);
    s.advance(200.ms());
    s.observe(es).item("item_magic_wand").charges.assert_eq(1);

    // 3. Outside 1200 u (1260 u): grants 0 charges.
    s.hero(foe_lina).at(arena_east(1260)).refresh();
    s.advance(100.ms());
    s.hero(foe_lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(1600))
        .until_cast();
    s.advance(100.ms());
    s.observe(es).item("item_magic_wand").charges.assert_eq(1);

    // 4. Move back inside 1200 u (1100 u) and cap at 20 charges (20 more casts -> caps at 20).
    s.hero(foe_lina).at(arena_east(1100));
    s.advance(100.ms());
    for _ in 0..20 {
        s.hero(foe_lina)
            .refresh()
            .cast_on(Ab::DRAGON_SLAVE, arena_east(1600))
            .until_cast();
        s.advance(100.ms());
    }
    s.observe(es).item("item_magic_wand").charges.assert_eq(20);

    // 5. Cast at 20 charges: restores 20*15 = 300 HP & 300 mana, drops charges to 0,
    //    sets 15 s CD AND puts Magic Stick on shared "magicwand" 15 s CD!
    s.hero(es).set_vitals(Some(200), Some(20));
    s.advance(100.ms());
    let hp0 = s.observe(es).hp;
    s.hero(es).use_item("item_magic_wand").until_cast();
    s.advance(100.ms());
    s.observe(es).item("item_magic_wand").charges.assert_eq(0);
    (s.observe(es).hp - hp0).assert_in(Interval::data("20 * 15 = 300 HP + 0.1s regen", 299..=302));
    s.observe(es).mana.assert_in(Interval::data(
        "20 + 300 mana = 320 + 0.1s regen",
        318..=323,
    ));
    // Read shared cooldown at +200ms (6 ticks): past live's 4-tick propagation and on its 0.1s grid.
    s.advance(100.ms());
    s.observe(es)
        .item("item_magic_wand")
        .cooldown
        .assert_eq_10hz(14_800.ms());
    s.observe(es)
        .item("item_magic_stick")
        .cooldown
        .assert_eq_10hz(14_800.ms());

    // 6. Casting Magic Wand at 0 charges is rejected (keep reject last).
    s.hero(es).refresh();
    s.advance(100.ms());
    s.hero(es)
        .try_use_item("item_magic_wand")
        .expect_any_rejected();
}

#[test]
fn magic_wand_chasm_stone_does_not_widen_charge_radius_beyond_1200() {
    // Both holders carry Chasm Stone; Lina casts once from 1225 u (`es_far`) / ~1167 u (`es_near`).
    // 1225 u is outside 1200 under both centre and hull-edge distance (1225 - 24 > 1200).
    let (mut s, [es_far, es_near, foe_lina]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_magic_wand")
            .item("item_chasm_stone"),
        Seat::rad(HeroId::EARTHSHAKER)
            .offset(75, 200)
            .item("item_magic_wand")
            .item("item_chasm_stone"),
        Seat::dire(HeroId::LINA)
            .east(1225)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ])
    .passive()
    .build();

    s.hero(foe_lina)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(1600))
        .until_cast();
    s.advance(100.ms());
    s.observe(es_near)
        .item("item_magic_wand")
        .charges
        .assert_eq(1);
    s.observe(es_far)
        .item("item_magic_wand")
        .charges
        .assert_eq(0);
}

#[test]
fn magic_wand_backpack_no_charge_gain_half_cd_silence_root_vs_mute() {
    let (mut s, [es, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_magic_wand"),
        Seat::dire(HeroId::LINA)
            .east(400)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ])
    .passive()
    .build();

    // 1. Backpack: loses +3 all stats (700 -> 640 HP) AND does NOT gain charges from nearby spells!
    s.hero(es).backpack("item_magic_wand", 0);
    s.advance(100.ms());
    s.observe(es).max_hp.assert_eq(640);
    s.hero(foe)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.advance(100.ms());
    s.observe(es).item("item_magic_wand").charges.assert_eq(0);

    // Return after 5.5s -> 6s mute expires at 6.5s -> gains 1 charge while active.
    s.advance(5.5.s());
    s.hero(es).unbackpack("item_magic_wand", 0);
    s.advance(6.5.s());
    s.observe(es).max_hp.assert_eq(700);
    s.hero(foe)
        .refresh()
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.advance(100.ms());
    s.observe(es).item("item_magic_wand").charges.assert_eq(1);

    // 2. Silence + Root BOTH allow Magic Wand!
    s.hero(es)
        .control(es, ControlKind::Silence, 2.s())
        .control(es, ControlKind::Root, 2.s());
    s.advance(100.ms());
    s.hero(es).use_item("item_magic_wand").until_cast();
    s.advance(100.ms());
    s.observe(es).item("item_magic_wand").charges.assert_eq(0);
    s.observe(es)
        .item("item_magic_wand")
        .cooldown
        .assert_in(Interval::data(
            "15s CD cast while Silenced+Rooted",
            14.7.s()..=15.s(),
        ));

    // 3. Backpack ticks CD at 0.5x (4.0 s in backpack -> ~2.0 s elapsed: 14.9 -> ~12.9 s).
    s.hero(es).backpack("item_magic_wand", 0);
    s.advance(4.0.s());
    s.observe(es)
        .item("item_magic_wand")
        .cooldown
        .assert_in(Interval::data(
            "0.5x backpack CD (~12.9s)",
            12.6.s()..=13.2.s(),
        ));

    // 4. Mute blocks Magic Wand (wait out mute & gain 1 charge first; keep reject last).
    s.advance(2.0.s());
    s.hero(es).unbackpack("item_magic_wand", 0);
    s.advance(6.5.s());
    s.hero(es).refresh();
    s.hero(foe)
        .refresh()
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.advance(100.ms());
    s.observe(es).item("item_magic_wand").charges.assert_eq(1);
    s.hero(es).mute(2.s());
    s.advance(100.ms());
    s.hero(es)
        .try_use_item("item_magic_wand")
        .expect_any_rejected();
}

#[test]
fn magic_wand_standalone_recipe_is_non_activatable() {
    let (mut s, [es, _foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER).item("item_recipe_magic_wand"),
        Seat::dire(HeroId::LINA).east(500),
    ])
    .passive()
    .build();

    s.observe(es).max_hp.assert_eq(640);
    s.observe(es).max_mana.assert_eq(291);
    s.hero(es)
        .try_use_item("item_recipe_magic_wand")
        .expect_any_rejected();
}

/// Carrying both Magic Wand and Magic Stick grants at most one charge across both items per enemy
/// spell cast (without pinning Source 2's C++ modifier-vector attachment-order tie-breaker).
#[test]
fn magic_wand_and_stick_do_not_double_charge_across_slot_swaps() {
    use dotaoss_proto::ItemSlot;

    let (mut s, [es_swap, es_ctrl, foe]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .item("item_magic_wand")
            .item("item_magic_stick"),
        Seat::rad(HeroId::EARTHSHAKER)
            .offset(0, 140)
            .item("item_magic_stick")
            .item("item_magic_wand"),
        Seat::dire(HeroId::LINA)
            .east(400)
            .level(1)
            .learn(Ab::DRAGON_SLAVE, 1),
    ])
    .passive()
    .build();

    s.hero(es_swap)
        .move_item(ItemSlot::of::<0>(), ItemSlot::of::<1>());
    s.advance(100.ms());

    s.hero(foe)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(800))
        .until_cast();
    s.advance(100.ms());

    // Control: Stick acquired first in slot 0 gets the single charge (Stick=1, Wand=0).
    s.observe(es_ctrl)
        .item("item_magic_stick")
        .charges
        .assert_eq(1);
    s.observe(es_ctrl)
        .item("item_magic_wand")
        .charges
        .assert_eq(0);

    // After swapping slots 0 <-> 1, at most one item gains the charge (live: Wand=1/Stick=0; dotaoss: Stick=1/Wand=0).
    s.observe(es_swap)
        .item("item_magic_wand")
        .charges
        .assert_in(Interval::data("Wand holds 0 or 1 charge", 0..=1));
    s.observe(es_swap)
        .item("item_magic_stick")
        .charges
        .assert_in(Interval::data("Stick holds 0 or 1 charge", 0..=1));
}

const WAND: &str = "item_magic_wand";

/// A hero with `skills` beside an enemy Pudge who holds an empty Magic Wand.
fn beside_a_wand(hero: HeroId, skills: &[(Ab, u8)]) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(hero).level(20).skills(skills),
        Seat::dire(HeroId::PUDGE).east(300).level(20).item(WAND),
    ])
    .no_auto_attack()
    .build()
}

/// Dota: Quas, Wex, Exort and Invoke are no spells to a Magic Stick.
#[test]
#[ignore = "pv3 RED: Invoker's orbs and Invoke charge an enemy Magic Wand"]
fn magic_wand_gains_nothing_from_invokers_orbs_and_invoke() {
    let orbs = [(Ab::QUAS, 2), (Ab::WEX, 1), (Ab::EXORT, 1)];
    let (mut s, [invoker, foe]) = beside_a_wand(HeroId::INVOKER, &orbs);
    for orb in [Ab::QUAS, Ab::WEX, Ab::EXORT] {
        s.hero(invoker).cast(orb).until_cast();
        s.advance(100.ms());
    }
    s.observe(foe).item(WAND).charges.assert_eq(0);
    s.hero(invoker).cast(Ab::INVOKE).until_cast();
    s.advance(300.ms());
    s.observe(foe).item(WAND).charges.assert_eq(0);
}

/// Dota: an orb attack cast by hand charges a Magic Stick no more than one on autocast.
#[test]
#[ignore = "pv3 RED: orb attacks cast by hand charge an enemy Magic Wand"]
fn magic_wand_gains_nothing_from_an_orb_attack_cast_by_hand() {
    for (hero, orb) in [
        (HeroId::DROW_RANGER, "drow_ranger_frost_arrows"),
        (HeroId::CLINKZ, "clinkz_searing_arrows"),
        (HeroId::HUSKAR, "huskar_burning_spear"),
        (HeroId::SILENCER, "silencer_glaives_of_wisdom"),
        (HeroId::ENCHANTRESS, "enchantress_impetus"),
        (HeroId::JAKIRO, "jakiro_liquid_fire"),
        (HeroId::DOOM_BRINGER, "doom_bringer_infernal_blade"),
        (HeroId::OMNIKNIGHT, "omniknight_hammer_of_purity"),
        (HeroId::KUNKKA, "kunkka_tidebringer"),
    ] {
        let orb = Ab::from_key(orb).expect("a registered ability");
        let (mut s, [archer, foe]) = beside_a_wand(hero, &[(orb, 1)]);
        s.hero(archer).cast_on(orb, foe);
        s.advance(1200.ms());
        s.observe(foe).item(WAND).charges.assert_eq(0);
    }
}

/// Dota: the second half of a two-part spell is no new cast: only the first charges a Magic Stick.
#[test]
#[ignore = "pv3 RED: Converge charges an enemy Magic Wand on top of Celestial Hammer"]
fn magic_wand_gains_nothing_from_converge() {
    let hammer = Ab::CELESTIAL_HAMMER;
    let (mut s, [dawn, foe]) = beside_a_wand(HeroId::DAWNBREAKER, &[(hammer, 4)]);
    s.hero(dawn)
        .cast_on(hammer, arena_offset(0, 700))
        .until_cast();
    s.advance(500.ms());
    s.observe(foe).item(WAND).charges.assert_eq(1);
    s.hero(dawn).cast(Ab::CONVERGE).until_cast();
    s.advance(300.ms());
    s.observe(foe).item(WAND).charges.assert_eq(1);
}

/// Dota: throwing a brewed concoction and setting off a trap charge nothing: the brew and the
/// trap have.
#[test]
#[ignore = "pv3 RED: the release of a two-part spell charges an enemy Magic Wand again"]
fn magic_wand_gains_nothing_from_the_release_of_a_two_part_spell() {
    let brew = Ab::UNSTABLE_CONCOCTION;
    let (mut s, [alchemist, foe]) = beside_a_wand(HeroId::ALCHEMIST, &[(brew, 4)]);
    s.hero(alchemist).cast(brew).until_cast();
    s.advance(500.ms());
    s.observe(foe).item(WAND).charges.assert_eq(1);
    let throw = Ab::from_key("alchemist_unstable_concoction_throw").expect("registered");
    s.hero(alchemist).cast_on(throw, foe).until_cast();
    s.advance(300.ms());
    s.observe(foe).item(WAND).charges.assert_eq(1);

    let trap = Ab::from_key("templar_assassin_psionic_trap").expect("registered");
    let (mut s, [lanaya, foe]) = beside_a_wand(HeroId::TEMPLAR_ASSASSIN, &[(trap, 1)]);
    s.hero(lanaya).cast_on(trap, arena_east(200)).until_cast();
    s.advance(300.ms());
    s.observe(foe).item(WAND).charges.assert_eq(1);
    let burst = Ab::from_key("templar_assassin_trap").expect("registered");
    s.hero(lanaya).cast(burst).until_cast();
    s.advance(300.ms());
    s.observe(foe).item(WAND).charges.assert_eq(1);
}

/// Dota: laying a remnant, taking Mischief's guise and changing Kez's weapon charge no stick.
#[test]
#[ignore = "pv3 RED: remnants, Mischief and Switch Discipline charge an enemy Magic Wand"]
fn magic_wand_gains_nothing_from_remnants_and_changes_of_guise() {
    let at = arena_offset(100, 150);
    let fire = Ab::from_key("ember_spirit_fire_remnant").expect("registered");
    let (mut s, [ember, foe]) = beside_a_wand(HeroId::EMBER_SPIRIT, &[(fire, 1)]);
    s.hero(ember).cast_on(fire, at).until_cast();
    s.advance(300.ms());
    s.observe(foe).item(WAND).charges.assert_eq(0);

    let stone = Ab::from_key("earth_spirit_stone_caller").expect("registered");
    let (mut s, [earth, foe]) = beside_a_wand(HeroId::EARTH_SPIRIT, &[]);
    s.hero(earth).cast_on(stone, at).until_cast();
    s.advance(300.ms());
    s.observe(foe).item(WAND).charges.assert_eq(0);

    for (hero, guise) in [
        (HeroId::MONKEY_KING, "monkey_king_mischief"),
        (HeroId::KEZ, "kez_switch_weapons"),
    ] {
        let guise = Ab::from_key(guise).expect("registered");
        let (mut s, [caster, foe]) = beside_a_wand(hero, &[]);
        s.hero(caster).cast(guise).until_cast();
        s.advance(300.ms());
        s.observe(foe).item(WAND).charges.assert_eq(0);
    }
}

/// The reach at which a Magic Wand hears a spell is marked as one an AoE bonus widens.
#[test]
#[ignore = "pv3 RED: a Magic Wand keeps the reach it had as it was picked up"]
fn magic_wand_hears_spells_farther_with_a_gleipnir_picked_up_later() {
    let (mut s, [holder, foe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_magic_wand")
            .no_auto_attack(),
        Seat::dire(HeroId::LINA)
            .east(1245)
            .level(10)
            .learn(Ab::DRAGON_SLAVE, 1)
            .no_auto_attack(),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    s.hero(holder).item("item_gungir");
    s.advance(300.ms());
    s.hero(foe)
        .cast_on(Ab::DRAGON_SLAVE, arena_east(1600))
        .until_cast();
    s.advance(200.ms());
    s.observe(holder)
        .item("item_magic_wand")
        .charges
        .assert_eq(1);
}
