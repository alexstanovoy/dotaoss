//! Dota 7.42a (`build 7029`) parity tests for Diffusal Blade (`item_diffusal_blade`) and its
//! recipe (`item_recipe_diffusal_blade`).

use dotaoss_proto::{
    AbilityId as Ab, ControlKind, EffectId as Ef, Fixed, HeroId, ItemId, ItemSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east};
mod legacy_non_vscript;

#[test]
fn diffusal_blade_combine_stats_mana_break_low_mana_bkb_miss_non_stacking_and_manta() {
    // Diffusal Blade = Blade of Alacrity (1000) + Robe (450) + Recipe (1050) = 2500g:
    // - Passive: +15 AGI (+2.5 armor, +15 AS), +10 INT (+120 max mana, +1.25% MR).
    // - Mana Break: burns 40 mana per attack, deals 1.0 physical damage per mana burned;
    //   clamped by remaining mana (0 bonus at 0 mana); blocked by BKB; does not proc on miss;
    //   does not stack with 2nd Diffusal Blade; Manta illusion burns 35% = 14 mana!
    let (mut s, [lion, foe, wr]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item(ItemId::MANTA),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::WINDRUNNER)
            .level(1)
            .east(450)
            .skills(&[(Ab::WINDRUN, 1)]),
    ])
    .passive()
    .build();

    // Auto-combine from Blade of Alacrity + Robe + Recipe!
    s.hero(lion)
        .item("item_blade_of_alacrity")
        .item("item_robe")
        .item("item_recipe_diffusal_blade");
    s.advance(100.ms());
    s.observe(lion)
        .item("item_diffusal_blade")
        .has
        .assert_true();
    s.observe(lion)
        .item("item_blade_of_alacrity")
        .has
        .assert_false();
    s.observe(lion).item("item_robe").has.assert_false();
    s.observe(lion)
        .item("item_recipe_diffusal_blade")
        .has
        .assert_false();

    // Lion L1 + Manta (+10 STR, +26 AGI, +10 INT) + Diffusal (+15 AGI, +10 INT):
    // Total extra INT = 20 (+240 mana -> 303+240=543), extra AGI = 41 (+41/6 armor -> 3+41/6 = 59/6).
    s.observe(lion).max_mana.assert_eq(543);
    s.observe(lion).armor.assert_eq(Fixed::from_ratio(59, 6));
    // Lion L1 base avg dmg 51 + 20 INT = 71 (68..74).
    s.observe(lion).attack_damage.assert_eq(71);

    // 1. Normal Mana Break on ranged target (no melee block!):
    //    Foe Lion has 3.00 armor (phys mult = 1/1.18 = 0.84746), 200 mana -> burns 40 (200 -> 160)!
    //    Pre-armor = (68..74) + 40 = 108..114 -> * 0.84746 = 91.5..96.6 -> 91..=97!
    s.set_mana(foe, 200);
    let m1 = s.checkpoint();
    s.hero(lion).attack(foe).until_hit().stop().hold();
    s.observe(foe).mana.assert_in(Interval::data(
        "Diffusal Blade burns 40 mana (200 -> 160 plus ~1 tick regen)",
        160..=162,
    ));
    s.observe_damage_since(m1, foe)
        .total()
        .assert_in(Interval::data(
            "Mana Break adds 40 physical dmg before 3 armor ((68..74 + 40) * 0.84746 = 91..97)",
            91..=97,
        ));

    // 2. Partial mana (< 40): foe has 15 mana -> burns only 15 (15 -> 0), adds only 15 physical!
    //    (68..74 + 15) * 0.84746 = 70.3..75.4 -> 70..=76!
    s.advance(100.ms());
    s.set_mana(foe, 15);
    let m2 = s.checkpoint();
    s.hero(lion).attack(foe).until_hit().stop().hold();
    s.observe(foe).mana.assert_in(Interval::data(
        "Partial mana burn clamps to remaining 15 mana -> 0",
        0..=2,
    ));
    s.observe_damage_since(m2, foe)
        .total()
        .assert_in(Interval::data(
            "Partial Mana Break adds only 15 physical dmg ((68..74 + 15) * 0.84746 = 70..76)",
            70..=76,
        ));

    // 3. Zero mana: 0 bonus damage ((68..74) * 0.84746 = 57.6..62.7)! The target regenerates
    //    0.95 mana/s through the ~1s swing + flight, so up to 1 whole mana is burned on impact in
    //    both engines (one live run: act 64): (68..74 + 0..1) * 0.84746 = 57..=64.
    s.advance(100.ms());
    s.set_mana(foe, 0);
    let m3 = s.checkpoint();
    s.hero(lion).attack(foe).until_hit().stop().hold();
    s.observe_damage_since(m3, foe)
        .total()
        .assert_in(Interval::data(
            "0 mana target takes 0..1 Mana Break bonus ((68..74 + 0..1) * 0.84746 = 57..64)",
            57..=64,
        ));

    // 4. BKB / Debuff Immunity blocks Mana Break (set mana AFTER casting 50-mana BKB -> stays ~200)!
    s.advance(100.ms());
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.set_mana(foe, 200);
    s.hero(lion).attack(foe).until_hit().stop().hold();
    s.observe(foe).mana.assert_in(Interval::data(
        "Debuff Immunity blocks Diffusal Blade Mana Break (stays ~200)",
        199..=203,
    ));

    // 5. Missed attack (Windrun 100% evasion) does NOT burn mana (set mana AFTER 50-mana Windrun)!
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    s.set_mana(wr, 200);
    s.hero(lion).attack(wr);
    s.advance(1200.ms());
    s.hero(lion).hold();
    s.observe(wr).mana.assert_in(Interval::data(
        "Missed attack under Windrun burns 0 mana",
        199..=205,
    ));

    // 6. Manta illusion inherits +15 AGI/+10 INT (max_mana=543) AND burns 35% * 40 = 14 mana!
    s.advance(7.s()); // let BKB wear off
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill1 = s.illusion(lion, 0);
    let ill2 = s.illusion(lion, 1);
    s.unit(ill1).stop();
    s.unit(ill2).stop();
    s.advance(100.ms());
    s.observe(ill1).max_mana.assert_eq(543);
    s.set_mana(foe, 200);
    s.unit(ill1).attack(foe).until_hit().stop().hold();
    s.observe(foe).mana.assert_in(Interval::data(
        "Manta illusion Mana Break burns 35% of 40 = 14 mana (200 -> 186)",
        185..=188,
    ));
    s.hero(lion).destroy(ill1);
    s.hero(lion).destroy(ill2);
    // Let any in-flight illusion projectile clear before checking 2x Diffusal Blade.
    s.advance(1.s());

    // 7. 2x Diffusal Blade does NOT stack Mana Break (still burns 40, not 80)!
    s.hero(lion).item("item_diffusal_blade");
    s.set_mana(foe, 200);
    s.hero(lion).attack(foe).until_hit().hold();
    s.observe(foe).mana.assert_in(Interval::data(
        "2x Diffusal Blade Mana Break does not stack (burns 40: 200 -> 160)",
        160..=162,
    ));
}

#[test]
fn diffusal_blade_inhibit_decaying_slow_timeline_dispel_linkens_lotus_bkb_and_controls() {
    // Active Inhibit:
    // - 25 mana, 15.0s CD (shared cooldown group "diffusal" with Disperser), 600 range, 0s cast point.
    // - Enemy hero: decaying 100% slow over 4.0s (5 steps of 0.8s: 100%, 80%, 60%, 40%, 20%):
    //   On 315 MS Earthshaker: 100 -> 100 -> 126 -> 189 -> 252 -> 315!
    // - Non-hero lane creep: applies 4.0s decaying slow (does NOT root in 7.42a live Dota 7029).
    // - Basic-dispellable; blocked by Linken's; reflected by Lotus Orb;
    //   allowed while Silenced, blocked while Muted; 0.5x backpack CD!
    let (mut s, [lion, es, lotus_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_diffusal_blade")
            .item("item_disperser"),
        Seat::dire(HeroId::EARTHSHAKER)
            .level(1)
            .east(350)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(500)
            .item("item_sphere")
            .item("item_lotus_orb"),
    ])
    .passive()
    .build();

    // 1. Cast Inhibit on ES: 25 mana spent (200 -> 175), 15.0s CD, decaying 5-step slow timeline!
    s.set_mana(lion, 200);
    s.hero(lion)
        .use_item_on("item_diffusal_blade", es)
        .until_cast();
    s.observe(lion).mana.assert_in(Interval::data(
        "Inhibit costs 25 mana (200 -> 175)",
        175..=177,
    ));
    s.observe(lion)
        .item("item_diffusal_blade")
        .cooldown
        .assert_in(Interval::data(
            "Inhibit CD = 15.0s",
            14700.ms()..=15050.ms(),
        ));
    s.observe(es)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();

    // Step 1 (t=0.3s, 100% slow -> 100 floor):
    s.advance(300.ms());
    s.observe(es).move_speed.assert_eq(Fixed::from_int(100));
    // Step 3 (t=2.0s, 60% slow -> 315 * 0.40 = 126):
    s.advance(1700.ms());
    s.observe(es).move_speed.assert_eq(Fixed::from_int(126));
    // Step 4 (t=2.8s, 40% slow -> 315 * 0.60 = 189):
    s.advance(800.ms());
    s.observe(es).move_speed.assert_eq(Fixed::from_int(189));
    // Step 5 (t=3.6s, 20% slow -> 315 * 0.80 = 252):
    s.advance(800.ms());
    s.observe(es).move_speed.assert_eq(Fixed::from_int(252));
    // Expired (t=4.3s -> 315):
    s.advance(700.ms());
    s.observe(es)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
    s.observe(es).move_speed.assert_eq(Fixed::from_int(315));

    // 2. Non-hero lane creep: slowed for 4.0s (NOT rooted on live Dota 7.42a build 7029)!
    let creep = s.spawn_demo_melee_creep(es, Team::Dire, arena_east(220));
    s.hero(lion).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_diffusal_blade", creep)
        .until_cast();
    s.observe(creep)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
    s.observe(creep).rooted.assert_false();
    s.hero(es).destroy(creep);

    // 3. Basic dispel cleanses Inhibit immediately!
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion)
        .use_item_on("item_diffusal_blade", es)
        .until_cast();
    s.observe(es)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
    s.dispel(es, false, false);
    s.observe(es)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
    s.observe(es).move_speed.assert_eq(Fixed::from_int(315));

    // 4. Linken's Sphere blocks Inhibit; then Lotus Orb reflects Inhibit back onto caster!
    s.hero(lion).refresh_hero(true, true);
    s.hero(lion)
        .use_item_on("item_diffusal_blade", lotus_foe)
        .until_cast();
    s.observe(lotus_foe)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_false();
    s.hero(lion).refresh_hero(true, true);
    s.hero(lotus_foe)
        .use_item_on("item_lotus_orb", lotus_foe)
        .until_cast();
    s.hero(lion)
        .use_item_on("item_diffusal_blade", lotus_foe)
        .until_cast();
    s.observe(lotus_foe)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
    s.observe(lion)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
    s.dispel(lion, false, false);
    s.dispel(lotus_foe, false, false);

    // 5. Silenced CAN cast Inhibit; backpack ticks CD at 0.5x (4s -> ~13s left); Muted CANNOT cast!
    s.hero(lion)
        .refresh_hero(true, true)
        .control(lion, ControlKind::Silence, 2.s());
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_diffusal_blade", es)
        .until_cast();
    s.observe(es)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
    s.hero(lion).backpack("item_diffusal_blade", 0);
    s.advance(4.s());
    s.observe(lion)
        .item("item_diffusal_blade")
        .cooldown
        .assert_in(Interval::data(
            "Backpack ticks Diffusal Blade 15s CD at 0.5x (4s -> ~13s left)",
            12600.ms()..=13200.ms(),
        ));
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<0>())
        .refresh_hero(true, true)
        .mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_diffusal_blade", es)
        .expect_any_rejected();
}

#[test]
fn diffusal_blade_inhibit_casts_on_debuff_immune_enemy_and_applies_dormant_slow() {
    // Live Dota 7029: Diffusal Blade Inhibit can be cast on a Debuff Immune (BKB) enemy; it goes
    // on its 15s cooldown and places `modifier_item_diffusal_blade_slow` dormant on the target so
    // the slow activates if BKB ends before the 4.0s debuff expires.
    let (mut s, [lion, es]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).item("item_diffusal_blade"),
        Seat::dire(HeroId::EARTHSHAKER)
            .level(1)
            .east(350)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // Control: on a non-BKB target, Inhibit applies the slow and 15s CD in both engines.
    s.hero(lion)
        .use_item_on("item_diffusal_blade", es)
        .until_cast();
    s.observe(es)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
    s.dispel(es, false, false);
    s.hero(lion).refresh_hero(true, true);

    // Probe: cast Inhibit while BKB has ~1.5s left -> enters 15s CD, applies dormant slow,
    // no slow during BKB (315 MS), then slows once BKB expires!
    s.hero(es).use_item("item_black_king_bar").until_cast();
    s.advance(7.5.s());
    s.hero(lion)
        .use_item_on("item_diffusal_blade", es)
        .until_cast();
    s.observe(lion)
        .item("item_diffusal_blade")
        .cooldown
        .assert_in(Interval::data(
            "Inhibit enters 15s CD on BKB target",
            14.5.s()..=15.05.s(),
        ));
    s.observe(es)
        .has_effect(Ef::DIFFUSAL_BLADE_SLOW)
        .assert_true();
    s.observe(es).move_speed.assert_eq(Fixed::from_int(315));
    // Wait 2.0s (BKB ended at +1.5s, Inhibit at ~2.0s of 4.0s -> 60% slow -> 126 MS).
    s.advance(2.0.s());
    s.observe(es).move_speed.assert_eq(Fixed::from_int(126));
}

#[test]
fn diffusal_blade_shares_cooldown_and_does_not_stack_mana_break_with_disperser() {
    // Live Dota 7029: Diffusal Blade and Disperser share the `"diffusal"` cooldown group (15s)
    // and their Mana Break does not stack (single 40 mana burn per hit).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_diffusal_blade")
            .item("item_disperser"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_diffusal_blade", foe)
        .until_cast();
    s.advance(200.ms());
    s.observe(lion)
        .item("item_disperser")
        .cooldown
        .assert_in(Interval::data(
            "Disperser shares 15s `diffusal` cooldown with Diffusal Blade",
            14.3.s()..=15.05.s(),
        ));

    s.set_mana(foe, 200);
    s.hero(lion).attack(foe).until_hit().stop().hold();
    s.observe(foe).mana.assert_in(Interval::data(
        "Diffusal Blade + Disperser burns 40 mana (non-stacking: 200 -> 160)",
        160..=162,
    ));
}
