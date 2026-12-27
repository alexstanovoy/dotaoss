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

#[test]
#[ignore = "pv3 RED: Magic Wand/Stick charging picks lowest inventory slot instead of oldest acquired item (live act wand=1 stick=0 after swap; dotaoss wand=0 stick=1)"]
fn magic_wand_charges_oldest_acquired_item_across_slot_swaps() {
    use dotaoss_proto::ItemSlot;

    // es_ctrl acquires Stick (slot 0) then Wand (slot 1) without swapping: Stick is oldest & slot 0.
    // es_swap acquires Wand (slot 0) then Stick (slot 1), then swaps slots 0 <-> 1 so slot 0 = Stick, slot 1 = Wand.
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

    // Control: Stick acquired first in slot 0 gets the charge (Stick=1, Wand=0).
    s.observe(es_ctrl)
        .item("item_magic_stick")
        .charges
        .assert_eq(1);
    s.observe(es_ctrl)
        .item("item_magic_wand")
        .charges
        .assert_eq(0);

    // Live Dota 7029 charges oldest acquired item (Wand in slot 1: Wand=1, Stick=0); dotaoss charges slot 0 (Stick=1, Wand=0).
    s.observe(es_swap)
        .item("item_magic_wand")
        .charges
        .assert_eq(1);
    s.observe(es_swap)
        .item("item_magic_stick")
        .charges
        .assert_eq(0);
}
