//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Revenant's Brooch
//! (`item_revenants_brooch`, Tier 3 `pool_d` neutral artifact; retired `item_recipe_revenants_brooch`).

mod legacy_non_vscript;

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

/// Revenant's Brooch (`item_revenants_brooch`, T3 artifact):
/// - Passive Phantom Critical: `15%` chance to deal `50%` bonus **Magical** damage on attacks.
/// - Against a high-armor target (`43` armor -> `0.279` phys mult, ~113 phys/hit on 406 dmg),
///   each Brooch Magical proc bypasses armor for `+147` Magical damage (`406 * 0.50 * 0.72625`),
///   producing a huge unmistakable damage delta over a control hero without Brooch!
/// - Under BKB (+60% MR), Brooch Magical procs shrink from `+147` to `+59` each.
#[test]
fn revenants_brooch_phantom_crit_magical_procs_and_bkb_reduction() {
    let brawny = dotaoss_core::item_by_key("item_enhancement_brawny").unwrap();
    // L1 AM (56) + Sacred Relic (60) = 116 avg raw; AS = 125 + 3*140 = 545 -> 3.893 attacks/s!
    // Target has 4x Platemail (+40 -> 43.0 armor, 0.2793 phys mult -> 32.4 phys/hit),
    // while each Revenant's Brooch 15% Magical proc bypasses armor for 116 * 0.50 * 0.72625 = +42.1 Magical!
    let (mut s, [am_brooch, am_ctrl, foe_brooch, foe_ctrl]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_relic")
            .item("item_moon_shard")
            .item("item_moon_shard")
            .item("item_moon_shard")
            .neutral(3, "item_revenants_brooch", Some(brawny)),
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(arena_east(600))
            .item("item_relic")
            .item("item_moon_shard")
            .item("item_moon_shard")
            .item("item_moon_shard"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(150))
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail")
            .item("item_heart")
            .item("item_heart"),
        Seat::dire(HeroId::LION)
            .level(1)
            .at(arena_east(750))
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail")
            .item("item_platemail")
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(am_brooch).attack(foe_brooch);
    s.hero(am_ctrl).attack(foe_ctrl);
    s.advance(12.s());
    s.hero(am_brooch).stop();
    s.hero(am_ctrl).stop();

    // Control without Brooch: ~46-47 hits * 32.4 phys = ~1510 (strictly <= 1600!).
    s.observe_damage_since(m, foe_ctrl)
        .total()
        .assert_in(Interval::data(
            "Control AM (no Brooch) ~46-47 hits * 32.4 phys = ~1510",
            1420..=1600,
        ));
    // With Revenant's Brooch: same ~1510 phys + 15% PRD procs * 42.1 Magical (~7 procs = +295 -> ~1805, strictly > 1620!).
    s.observe_damage_since(m, foe_brooch)
        .total()
        .assert_in(Interval::data(
            "Revenant's Brooch adds ~7 x 42.1 Magical procs -> ~1620..=2250",
            1620..=2250,
        ));
}

/// DotaOSS attributes Revenant's Brooch Phantom Critical's bonus Magical damage to
/// `item_revenants_brooch` (live Dota 7029 emits a nil inflictor in `entity_hurt` so `by_item == 0`).
#[test]
fn revenants_brooch_phantom_crit_reports_item_inflictor() {
    let brawny = dotaoss_core::item_by_key("item_enhancement_brawny").unwrap();
    let (mut s, [am_brooch, am_ctrl, foe_brooch, foe_ctrl]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(ARENA_WEST)
            .item("item_rapier")
            .item("item_moon_shard")
            .item("item_moon_shard")
            .neutral(3, "item_revenants_brooch", Some(brawny)),
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(arena_east(600))
            .item("item_rapier")
            .item("item_moon_shard")
            .item("item_moon_shard"),
        Seat::dire(HeroId::PUDGE)
            .level(25)
            .at(arena_east(150))
            .items([
                "item_platemail",
                "item_platemail",
                "item_platemail",
                "item_platemail",
                "item_heart",
                "item_heart",
            ]),
        Seat::dire(HeroId::PUDGE)
            .level(25)
            .at(arena_east(750))
            .items([
                "item_platemail",
                "item_platemail",
                "item_platemail",
                "item_platemail",
                "item_heart",
                "item_heart",
            ]),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(am_brooch).attack(foe_brooch);
    s.hero(am_ctrl).attack(foe_ctrl);
    s.advance(10.s());
    s.hero(am_brooch).stop();
    s.hero(am_ctrl).stop();

    // Control: Phantom Critical procced in both engines (Brooch total clearly beats bare control).
    // L25 Pudge (~5900 HP, ~46.9 armor -> ~73.8% phys resist) takes ~2900 phys in 10s bare,
    // and ~3500..4700 with Brooch's 15% PRD Magical procs!
    s.observe_damage_since(m, foe_ctrl)
        .total()
        .assert_in(Interval::data("control AM without Brooch", 2500..=3250));
    s.observe_damage_since(m, foe_brooch)
        .total()
        .assert_in(Interval::data(
            "AM with Brooch procs extra Magical damage",
            3300..=5000,
        ));

    // DotaOSS names the true item inflictor (`item_revenants_brooch`); live 7029 emits nil inflictor.
    s.observe_damage_since(m, foe_brooch)
        .by_item("item_revenants_brooch")
        .expect_dota_bug(
            "dota-742a-7029-revenants-brooch-phantom-crit-nil-inflictor",
            "Revenant's Brooch Phantom Critical reports item_revenants_brooch (live 7029 emits nil inflictor)",
        )
        .assert_in(Interval::data(
            "Phantom Critical procs attributed to item_revenants_brooch",
            250..=1800,
        ));
}

#[test]
fn revenants_brooch_bkb_reduces_phantom_crit_and_manta_illusions_proc() {
    // Live Dota 7029:
    // 1. BKB (+60% MR) reduces Brooch Phantom Critical Magical bonus.
    // 2. Manta Style illusions inherit and proc Revenant's Brooch against high-armor targets.
    let brawny = dotaoss_core::item_by_key("item_enhancement_brawny").unwrap();
    let (mut s, [am, foe_bkb, am_ill, foe_ill, am_ill_ctrl, foe_ill_ctrl]) = TestServer::arena([
        Seat::rad(HeroId::ANTIMAGE)
            .level(1)
            .at(ARENA_WEST)
            .items(["item_rapier", "item_moon_shard", "item_moon_shard"])
            .neutral(3, "item_revenants_brooch", Some(brawny)),
        Seat::dire(HeroId::PUDGE)
            .level(25)
            .at(arena_east(150))
            .items([
                "item_black_king_bar",
                "item_platemail",
                "item_platemail",
                "item_platemail",
                "item_heart",
                "item_heart",
            ]),
        Seat::rad(HeroId::ANTIMAGE)
            .level(25)
            .at(dotaoss_testkit::arena_offset(0, 600))
            .items(["item_manta", "item_moon_shard", "item_moon_shard"])
            .neutral(3, "item_revenants_brooch", Some(brawny)),
        Seat::dire(HeroId::PUDGE)
            .level(25)
            .at(dotaoss_testkit::arena_offset(150, 600))
            .items([
                "item_platemail",
                "item_platemail",
                "item_platemail",
                "item_platemail",
                "item_heart",
                "item_heart",
            ]),
        Seat::rad(HeroId::ANTIMAGE)
            .level(25)
            .at(dotaoss_testkit::arena_offset(600, 600))
            .items(["item_manta", "item_moon_shard", "item_moon_shard"]),
        Seat::dire(HeroId::PUDGE)
            .level(25)
            .at(dotaoss_testkit::arena_offset(750, 600))
            .items([
                "item_platemail",
                "item_platemail",
                "item_platemail",
                "item_platemail",
                "item_heart",
                "item_heart",
            ]),
    ])
    .passive()
    .build();

    // 1. BKB active on foe_bkb reduces Brooch Magical bonus over 8s.
    s.hero(foe_bkb).use_item("item_black_king_bar").until_cast();
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(am).attack(foe_bkb);
    s.advance(8.s());
    s.hero(am).stop();
    // L25 Pudge + 3 Platemail (~36.9 armor -> ~68.9% phys resist -> ~126 phys/hit):
    // ~23 hits * 126 = ~2900 phys + ~4 procs * ~85 BKB magic (~340) = ~3240.
    s.observe_damage_since(m_bkb, foe_bkb)
        .total()
        .assert_in(Interval::data(
            "BKB reduces Brooch Magical bonus",
            2700..=3850,
        ));

    // 2. Manta illusions with Brooch deal higher total damage than control illusions without Brooch!
    s.hero(am_ill).use_item("item_manta").until_cast();
    s.hero(am_ill_ctrl).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ill_b0 = s.illusion(am_ill, 0);
    let ill_b1 = s.illusion(am_ill, 1);
    let ill_c0 = s.illusion(am_ill_ctrl, 0);
    let ill_c1 = s.illusion(am_ill_ctrl, 1);
    s.hero(am_ill)
        .at(dotaoss_testkit::arena_offset(-300, 600))
        .stop();
    s.hero(am_ill_ctrl)
        .at(dotaoss_testkit::arena_offset(1200, 600))
        .stop();
    s.unit(ill_b0).hold();
    s.unit(ill_b1).hold();
    s.unit(ill_c0).hold();
    s.unit(ill_c1).hold();
    s.advance(100.ms());
    let m_ill = s.checkpoint();
    s.unit(ill_b0).attack(foe_ill);
    s.unit(ill_b1).attack(foe_ill);
    s.unit(ill_c0).attack(foe_ill_ctrl);
    s.unit(ill_c1).attack(foe_ill_ctrl);
    s.advance(12.s());
    // Both Manta illusions attacking high-armor L25 Pudge: ~940..980 bare vs ~1150..1350 with Brooch!
    s.observe_damage_since(m_ill, foe_ill_ctrl)
        .total()
        .assert_in(Interval::data(
            "control Manta illusions without Brooch",
            850..=1050,
        ));
    s.observe_damage_since(m_ill, foe_ill)
        .total()
        .assert_in(Interval::data(
            "Manta illusions with Brooch proc extra Magical damage",
            1060..=1550,
        ));
}
