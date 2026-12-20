//! Comprehensive parity tests for Mekansm (`item_mekansm` + `item_recipe_mekansm`).
//!
//! Verified against live Dota 7.42a (`build 7029`):
//! - Cost 1775g = Headdress (425g) + Chainmail (500g) + Recipe (850g).
//! - Passive `+5` armor, `+2.5` HP/s aura within `1200u` (`modifier_item_mekansm_aura`,
//!   `affected_by_aoe_increase = 1`, `0.5s` linger).
//! - Active: `100` mana, `50s` CD, heals self & allies within `1200u` for `250` HP, applies
//!   `modifier_item_mekansm_noheal` lockout preventing double-heal from a second Mekansm.

mod legacy_non_vscript;

use dotaoss_scenarios::helpers::prelude::*;
use dotaoss_testkit::{Interval, fixed};

/// Auto-combining Headdress + Chainmail + Recipe builds Mekansm (`+5` armor, `+2.5` HP/s aura),
/// active restores exact `+250` HP within `1200u` (not at `1240u`, not enemies), costs `100` mana,
/// enters `50s` CD, and Gleipnir AoE bonus widens both aura and active heal to reach `1240u`.
#[test]
fn mekansm_combine_stats_aura_active_heal_radius_and_aoe_expansion() {
    let (mut s, [carrier, ally_near, ally_far, foe]) = arena_passive([
        Seat::rad(Hero::LINA).hp(200),
        Seat::rad(Hero::LINA).east(1100).hp(200),
        Seat::rad(Hero::LINA).east(1240).hp(200),
        Seat::dire(Hero::LINA).east(200).hp(200),
    ]);

    // Auto-combine Headdress + Chainmail + Recipe -> Mekansm (+5 armor -> 3.5 + 5 = 8.5).
    s.hero(carrier)
        .item("item_headdress")
        .item("item_chainmail")
        .item("item_recipe_mekansm");
    s.advance(200.ms());
    s.observe(carrier).item("item_mekansm").has.assert_true();
    s.observe(carrier).item("item_headdress").has.assert_false();
    s.observe(carrier).item("item_chainmail").has.assert_false();
    s.observe(carrier)
        .item("item_recipe_mekansm")
        .has
        .assert_false();
    s.observe(carrier)
        .armor
        .assert_eq(fixed!(5) + Fixed::from_ratio(21, 6));
    s.observe(ally_near)
        .has_effect(Ef::MEKANSM_AURA)
        .assert_true();
    s.observe(ally_far)
        .has_effect(Ef::MEKANSM_AURA)
        .assert_false();
    s.observe(foe).has_effect(Ef::MEKANSM_AURA).assert_false();

    // Active heal: +250 HP on carrier & ally_near, 0 on ally_far & foe; -100 mana; 50s CD.
    for u in [carrier, ally_near, ally_far, foe] {
        s.hero(u).set_vitals(Some(200), None);
    }
    let mp0 = s.observe(carrier).mana;
    let c_hp0 = s.observe(carrier).hp;
    let near_hp0 = s.observe(ally_near).hp;
    let far_hp0 = s.observe(ally_far).hp;
    let foe_hp0 = s.observe(foe).hp;
    s.hero(carrier).use_item("item_mekansm").until_cast();

    (s.observe(carrier).hp - c_hp0).assert_in(Interval::data("Mekansm self heal +250", 249..=252));
    (s.observe(ally_near).hp - near_hp0)
        .assert_in(Interval::data("Mekansm ally heal +250 at 1100u", 249..=252));
    (s.observe(ally_far).hp - far_hp0)
        .assert_in(Interval::data("Mekansm misses ally at 1240u", 0..=2));
    (s.observe(foe).hp - foe_hp0).assert_in(Interval::data("Mekansm ignores enemy", 0..=2));
    s.observe(carrier).mana.assert_in(Interval::data(
        "Mekansm costs 100 mana (411 - 100 = 311)",
        310..=313,
    ));
    let _ = mp0;
    s.observe(carrier)
        .item("item_mekansm")
        .cooldown
        .assert_in(Interval::data("Mekansm 50s cooldown", 49.s()..=50.s()));
    s.observe(ally_near)
        .has_effect(Ef::MEKANSM_NOHEAL)
        .assert_true();
    s.observe(ally_far)
        .has_effect(Ef::MEKANSM_NOHEAL)
        .assert_false();

    // Gleipnir (+75 AoE -> 1275u radius) expands Mekansm aura and active heal to ally_far at 1240u!
    // Equip Gleipnir before equipping a fresh Mekansm so the aura attaches with the AoE bonus.
    s.hero(carrier).drop_item("item_mekansm", arena_east(-40));
    s.advance(300.ms());
    s.hero(carrier)
        .item("item_gungir")
        .item("item_mekansm")
        .refresh_hero(true, true);
    s.advance(200.ms());
    s.observe(ally_far)
        .has_effect(Ef::MEKANSM_AURA)
        .assert_true();
    s.hero(ally_far).set_vitals(Some(200), None);
    let far_hp1 = s.observe(ally_far).hp;
    s.hero(carrier).use_item("item_mekansm").until_cast();
    (s.observe(ally_far).hp - far_hp1).assert_in(Interval::data(
        "Gleipnir-widened Mekansm heals ally at 1240u (+250)",
        249..=252,
    ));
}

/// Second Mekansm cast during `MEKANSM_NOHEAL` lockout heals 0 HP; Holy Locket passive `+10%`
/// amplifies Mekansm heal to `275`; Orb of Frost `-15%` reduces Mekansm heal to `212`; Silence
/// allows Mekansm while Mute and insufficient mana block it.
#[test]
fn mekansm_lockout_heal_amp_anti_heal_silence_mute_and_mana_gate() {
    let (mut s, [c1, c2, foe]) = arena_facing([
        Seat::rad(Hero::LINA)
            .items(["item_mekansm", "item_holy_locket"])
            .hp(200)
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::LINA)
            .east(200)
            .item("item_mekansm")
            .hp(200)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::LINA)
            .east(400)
            .item("item_orb_of_frost")
            .held()
            .no_auto_attack(),
    ]);

    // 1. Caster with Holy Locket (+10% outgoing heal amp) heals ally for 250 * 1.10 = 275 HP;
    //    also works while Silenced!
    s.hero(foe).control(c1, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.observe(c1).silenced.assert_true();
    let hp_c2 = s.observe(c2).hp;
    s.hero(c1).use_item("item_mekansm").until_cast();
    (s.observe(c2).hp - hp_c2).assert_in(Interval::data(
        "Mekansm + Holy Locket +10% heals 275 HP under Silence",
        273..=277,
    ));
    s.observe(c2).has_effect(Ef::MEKANSM_NOHEAL).assert_true();

    // 2. Second Mekansm during MEKANSM_NOHEAL heals 0 HP (even after Basic dispel attempt).
    s.dispel(c2, false, false);
    s.hero(c2).set_vitals(Some(200), None);
    let hp_lock = s.observe(c2).hp;
    s.hero(c2).use_item("item_mekansm").until_cast();
    (s.observe(c2).hp - hp_lock).assert_in(Interval::data(
        "Second Mekansm blocked by MEKANSM_NOHEAL lockout (0 heal)",
        0..=2,
    ));

    // 3. Anti-heal (Orb of Frost -15%) on c1 after lockout clears reduces Mekansm heal:
    //    Wait for lockout (50s) to clear, drop Holy Locket, apply Orb of Frost -> 250 * 0.85 = 212.5!
    s.hero(c1).drop_item("item_holy_locket", arena_east(-40));
    s.advance(51.s());
    s.observe(c1).has_effect(Ef::MEKANSM_NOHEAL).assert_false();
    s.hero(foe).attack(c1).until_hit_on(c1);
    s.hero(foe).stop();
    s.observe(c1).has_effect(Ef::FROST).assert_true();
    s.hero(c1).set_vitals(Some(200), Some(300));
    let hp_fr = s.observe(c1).hp;
    s.hero(c1).use_item("item_mekansm").until_cast();
    (s.observe(c1).hp - hp_fr).assert_in(Interval::data(
        "Mekansm under Orb of Frost -15% heals 250 * 0.85 = 212.5",
        211..=215,
    ));

    // 4. Insufficient mana (< 100) and Mute both reject Mekansm.
    s.hero(c2)
        .refresh_hero(true, false)
        .set_vitals(None, Some(50));
    s.hero(c2)
        .try_use_item("item_mekansm")
        .expect_any_rejected();
    s.hero(c2).set_vitals(None, Some(300));
    s.hero(foe).control(c2, ControlKind::Mute, 2.s());
    s.advance(100.ms());
    s.hero(c2)
        .try_use_item("item_mekansm")
        .expect_any_rejected();
}

/// Backpack removes Mekansm `+5` armor immediately and aura after `0.5s` linger, and ticks CD
/// at `0.5×` rate in backpack; Manta illusions do NOT inherit raw `+5` armor but DO project aura.
#[test]
fn mekansm_backpack_half_cd_and_illusion_rules() {
    let (mut s, [carrier, ally, _foe]) = arena_passive([
        Seat::rad(Hero::LINA).items(["item_mekansm", "item_manta"]),
        Seat::rad(Hero::LINA).east(200),
        Seat::dire(Hero::AXE).east(800),
    ]);
    // Lina + Manta (+26 AGI) = 47 AGI -> 47/6 base armor; with Mekansm = 5 + 47/6.
    s.observe(carrier)
        .armor
        .assert_eq(fixed!(5) + Fixed::from_ratio(47, 6));

    // Cast Mekansm (50s CD), move to backpack for 10s -> ticks only ~5s (44..=46s left).
    s.hero(carrier).use_item("item_mekansm").until_cast();
    s.hero(carrier).backpack("item_mekansm", 0);
    s.advance(700.ms());
    s.observe(carrier).armor.assert_eq(Fixed::from_ratio(47, 6));
    s.observe(ally).has_effect(Ef::MEKANSM_AURA).assert_false();
    s.advance(10.s());
    s.observe(carrier)
        .item("item_mekansm")
        .cooldown
        .assert_in(Interval::data(
            "Mekansm CD ticks at 0.5x in backpack (50 - 10.7*0.5 = 44.65s, +-1 tick)",
            44.59.s()..=44.71.s(),
        ));

    // Unbackpack after >5s, wait 6.2s mute -> armor returns; Manta illusion has 47/6 armor (not +5) and aura.
    s.hero(carrier).unbackpack("item_mekansm", 0);
    s.advance(6.2.s());
    s.observe(carrier)
        .armor
        .assert_eq(fixed!(5) + Fixed::from_ratio(47, 6));
    s.hero(carrier).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill = s.illusion(carrier, 0);
    s.observe(ill).armor.assert_eq(Fixed::from_ratio(47, 6));
    s.observe(ally).has_effect(Ef::MEKANSM_AURA).assert_true();
}

/// Ordering Mekansm (`IMMEDIATE | NO_TARGET`, no `IGNORE_CHANNEL`) while channeling a Town Portal
/// Scroll: live Dota 7029 keeps the TP channel and defers the order until the TP lands (Mekansm
/// stays off cooldown at `+0.1s`, the hero lands beside the Radiant fountain, then Mekansm is cast
/// right after landing); `dotaoss` breaks the channel and casts at once (`match_world.rs`
/// immediate-cast path calls `cancel_action` for every item without `IGNORE_CHANNEL`).
#[test]
#[ignore = "pv3 RED: Mekansm ordered mid-TP Scroll breaks the TP in dotaoss and casts at once (SOFT item_cd=49.9s at +0.1s, dist=11806, item_cd=47.4s at +2.6s) while live 7029 keeps the TP and casts it only after the TP lands (act item_cd=0 at +0.1s, dist=200.57, item_cd=49.5-49.6s at +2.6s); match_world.rs immediate-cast path cancels channels for every non-IGNORE_CHANNEL item"]
fn mekansm_ordered_mid_tp_scroll_is_deferred_until_the_tp_lands() {
    let (mut s, [axe, _foe]) = duel(
        Seat::rad(Hero::AXE).items(["item_mekansm", "item_tpscroll"]),
        Seat::dire(Hero::LINA).east(800),
    );
    // Control (equal in both engines): Mekansm ordered outside a channel starts its 50s cooldown.
    s.hero(axe).use_item("item_mekansm").until_cast();
    s.observe(axe)
        .item("item_mekansm")
        .cooldown
        .assert_in(Interval::data(
            "Mekansm 50s CD read on the cast tick (live 0.1s steps in float32, +-0.01)",
            49.89.s()..=50.01.s(),
        ));

    s.hero(axe).refresh_hero(true, true);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(axe).use_item_on("item_tpscroll", home);
    s.advance(1.s());
    s.hero(axe).use_item("item_mekansm");
    s.advance(100.ms());
    s.observe(axe)
        .item("item_mekansm")
        .cooldown
        .assert_eq(std::time::Duration::ZERO);
    s.advance(2.5.s());
    s.observe(axe).pos.assert_within(
        home,
        Interval::data(
            "TP Scroll landed beside the Radiant fountain (not at the arena 11806u away)",
            fixed!(0)..=fixed!(1200),
        ),
    );
    s.observe(axe)
        .item("item_mekansm")
        .cooldown
        .assert_in(Interval::data(
            "Deferred Mekansm cast right after the TP lands, 3.1-3.2s after the TP order: 50s CD read at +2.6s \
             (live 49.5 or 49.6 in 0.1s float32 steps, +-0.01)",
            49.49.s()..=49.61.s(),
        ));
}

/// Mekansm's aura radius (`1200`, `affected_by_aoe_increase`) is snapshotted when Mekansm is
/// equipped on live Dota 7029: Gleipnir (`+75`) added AFTER Mekansm leaves an ally at `1240u`
/// outside the aura, while a Mekansm equipped with Gleipnir already held reaches it. `dotaoss`
/// re-reads the AoE bonus every aura pulse.
#[test]
#[ignore = "pv3 RED: dotaoss re-reads Gleipnir's AoE bonus for the Mekansm aura (SOFT ally at 1240u has modifier_item_mekansm_aura=true) while live 7029 snapshots the 1200u radius when Mekansm is equipped (act false; fresh-Mekansm control true in both)"]
fn mekansm_gleipnir_added_after_mekansm_does_not_widen_aura() {
    let (mut s, [carrier, ally_far, _foe]) = arena_passive([
        Seat::rad(Hero::LINA).item("item_mekansm"),
        Seat::rad(Hero::LINA).east(1240),
        Seat::dire(Hero::LINA).east(200),
    ]);
    s.hero(carrier).item("item_gungir");
    s.advance(700.ms());
    s.observe(ally_far)
        .has_effect(Ef::MEKANSM_AURA)
        .assert_false();
    // Control (equal in both engines): a fresh Mekansm equipped while Gleipnir is held reaches
    // the 1240u ally (1275u radius).
    s.hero(carrier).item("item_mekansm");
    s.advance(700.ms());
    s.observe(ally_far)
        .has_effect(Ef::MEKANSM_AURA)
        .assert_true();
}
