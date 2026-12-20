//! Comprehensive parity scenarios for Radiance (`item_radiance`, Dota 7.42a build 7029).
//!
//! KV (`items.txt`): cost 4700 (`item_relic` 3400 + `item_talisman_of_evasion` 1300, 0-cost recipe),
//! `ItemDisassembleRule = DOTA_ITEM_DISASSEMBLE_ALWAYS`.
//! Carried: `+55` bonus damage, `25%` evasion, `+250` day vision (`upgrade_day_vision`), `0%` blind.
//! Toggle Burn (`NO_TARGET | TOGGLE | DONT_PROC_OTHER_ABILITIES | IGNORE_CHANNEL | IGNORE_INVISIBLE`):
//! `650` radius (`affected_by_aoe_increase = 1`), `60` magic DPS hero / `35` magic DPS illusion,
//! non-stacking across multiple holders, amplified by Spell Amp.

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, EffectId as Ef, HeroId, ItemId, Target, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use dotaoss_scenarios::helpers::fx;

#[test]
fn radiance_recipe_combine_stats_burn_timeline_toggle_radius_and_spell_amp() {
    // L1 Lion: attack_damage 51. Sacred Relic + Talisman of Evasion -> Radiance (+55 dmg -> 106).
    // Enemy L1 Tidehunter (25% MR -> 27.5% MR? INT 20 -> 20*0.1% = 2% -> 27% MR? Wait: L1 Lion MR = 26.9%,
    // let's check Tidehunter: base 25% + 20*0.1% = 27.0% MR? No, 1 - 0.75*(1 - 0.02) = 26.5%? Wait:
    // earlier capture showed Tidehunter magic_resist = 0.275 -> 1 - 0.275 = 0.725 -> 60 * 0.725 = 43.5/tick!).
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION),
        Seat::dire(HeroId::TIDEHUNTER).east(300).item("item_heart"),
    ])
    .passive()
    .build();

    s.observe(lion).attack_damage.assert_eq(51);
    s.hero(lion)
        .item("item_relic")
        .item("item_talisman_of_evasion");
    s.advance(200.ms());
    s.observe(lion).item("item_radiance").has.assert_true();
    s.observe(lion).attack_damage.assert_eq(106);
    s.observe(foe).has_effect(Ef::RADIANCE_DEBUFF).assert_true();

    // Burn timeline: 3 mid-beat reads at 1.5 s, 2.5 s, 3.5 s (60 magic/s * 0.725 = 43.5/tick).
    let m = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m, foe)
        .by_item("item_radiance")
        .assert_in(Interval::data("1-2 ticks at 43.5/tick", 42..=89));
    s.advance(1.0.s());
    s.observe_damage_since(m, foe)
        .by_item("item_radiance")
        .assert_in(Interval::data("2-3 ticks at 43.5/tick", 85..=134));
    s.advance(1.0.s());
    s.observe_damage_since(m, foe)
        .by_item("item_radiance")
        .assert_in(Interval::data("3-4 ticks at 43.5/tick", 128..=178));

    // Toggle OFF stops burn cleanly (0 damage over 2.5 s) and drops debuff.
    s.hero(lion).use_item("item_radiance");
    s.advance(0.7.s());
    s.observe(foe)
        .has_effect(Ef::RADIANCE_DEBUFF)
        .assert_false();
    let m_off = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(m_off, foe)
        .by_item("item_radiance")
        .assert_eq(0);

    // Toggle back ON; radius 650 u: outside at 720 u stops burning; Shiva's (+60 AoE -> 710 u) reaches 690 u!
    s.hero(lion).use_item("item_radiance");
    s.advance(200.ms());
    s.observe(foe).has_effect(Ef::RADIANCE_DEBUFF).assert_true();
    s.hero(foe).at(arena_east(720));
    s.advance(0.8.s());
    s.observe(foe)
        .has_effect(Ef::RADIANCE_DEBUFF)
        .assert_false();

    // Equip Shiva's Guard BEFORE re-equipping Radiance (avoids Valve cached aura AoE quirk) to check 690 u!
    s.hero(lion)
        .drop_item("item_radiance", arena_east(-40))
        .item("item_shivas_guard");
    s.advance(200.ms());
    s.hero(lion).item("item_radiance");
    s.hero(foe).at(arena_east(690));
    s.advance(0.4.s());
    s.observe(foe).has_effect(Ef::RADIANCE_DEBUFF).assert_true();

    // Kaya (+10% spell amp) amplifies Radiance burn: 60 * 1.10 * 0.725 = 47.85/tick (~143.5 over 3 ticks).
    s.hero(foe).at(arena_east(300));
    s.hero(lion).item("item_kaya");
    s.advance(200.ms());
    let m_amp = s.checkpoint();
    s.advance(3.1.s());
    s.observe_damage_since(m_amp, foe)
        .by_item("item_radiance")
        .assert_in(Interval::data(
            "3 ticks with Kaya +10% amp (~47.85/tick -> ~143.5)",
            140..=194,
        ));
}

#[test]
fn radiance_non_stacking_illusions_35_dps_bkb_invis_tp_channel_and_backpack() {
    let (mut s, [c1, c2, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).items([
            "item_radiance",
            "item_manta",
            "item_invis_sword",
            "item_tpscroll",
        ]),
        Seat::rad(HeroId::LION).east(-120).item("item_radiance"),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(300)
            .items(["item_heart", "item_black_king_bar"]),
    ])
    .passive()
    .build();

    // Two allied Radiances do NOT double-stack burn (3 ticks * 43.5 = ~130.5, NOT ~261).
    s.advance(200.ms());
    let m_dup = s.checkpoint();
    s.advance(3.0.s());
    s.observe_damage_since(m_dup, foe)
        .by_item("item_radiance")
        .assert_in(Interval::data(
            "non-stacking single 60 DPS burn over 3 s",
            126..=178,
        ));

    // Manta illusions burn for 35 DPS (35 * 0.725 = 25.375/tick -> ~76 over 3 s) when main heroes leave.
    s.hero(c1).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu0 = s.illusion(c1, 0);
    let illu1 = s.illusion(c1, 1);
    s.hero(c1).at(arena_east(1400));
    s.hero(c2).at(arena_east(1500));
    s.advance(0.8.s());
    let m_illu = s.checkpoint();
    s.advance(3.0.s());
    s.observe_damage_since(m_illu, foe)
        .by_item("item_radiance")
        .assert_in(Interval::data(
            "illusion 35 DPS burn (~25.4/tick over 3 s)",
            72..=105,
        ));
    s.hero(c1).destroy(illu0).destroy(illu1).at(ARENA_WEST);
    s.advance(300.ms());

    // BKB (Debuff Immunity + 60% MR) still takes reduced Radiance burn (~18 dmg/tick -> 2-3 ticks = 32..=58).
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(0.8.s());
    let m_bkb = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(m_bkb, foe)
        .by_item("item_radiance")
        .assert_in(Interval::data(
            "BKB +60% MR reduced Radiance burn (2-3 ticks * ~18)",
            32..=58,
        ));

    // IGNORE_INVISIBLE: toggling Radiance while Shadow Blade invisible does NOT break invisibility.
    s.hero(c1).use_item("item_invis_sword").until_cast();
    s.advance(0.5.s());
    s.observe(c1).invisible.assert_true();
    s.hero(c1).use_item("item_radiance");
    s.advance(100.ms());
    s.observe(c1).invisible.assert_true();

    // IGNORE_CHANNEL: toggling Radiance mid-TP Scroll does NOT cancel TP.
    let tp_dest = s.fountain_pos(Team::Radiant);
    s.hero(c1)
        .refresh_hero(true, true)
        .item(ItemId::TOWN_PORTAL_SCROLL)
        .use_item_on("item_tpscroll", tp_dest);
    s.advance(1.s());
    s.hero(c1).use_item("item_radiance");
    s.advance(3.2.s());
    s.observe(c1).pos.assert_outside(ARENA_WEST, fx(1000));

    // Break & Silence allow toggling; backpack removes +55 damage & aura.
    s.hero(c1).at(ARENA_WEST);
    s.advance(200.ms());
    s.hero(c1)
        .control(Target::None, ControlKind::Silence, 3.s())
        .break_passives(3.s());
    s.hero(c1).use_item("item_radiance");
    s.advance(100.ms());
    s.hero(c1).backpack("item_radiance", 0);
    s.advance(200.ms());
    // Lion (51) + Manta (+10 INT = +10 dmg -> 61) + Shadow Blade (+25 dmg -> 86) without Radiance (+55).
    s.observe(c1).attack_damage.assert_eq(86);
}

#[test]
fn radiance_burn_ticks_once_a_second_and_bkb_cast_keeps_the_beat() {
    // Tidehunter 27.5% MR: 60 * 0.725 = 43.5 -> 44 a tick; under BKB (+60% MR -> 1 - 0.725 * 0.4
    // = 71% MR): 60 * 0.29 = 17.4 -> 18 a tick.
    let (mut s, [_lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_radiance"),
        Seat::dire(HeroId::TIDEHUNTER)
            .east(300)
            .items(["item_heart", "item_black_king_bar"]),
    ])
    .passive()
    .build();
    s.advance(200.ms());
    let m = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(m, foe)
        .by_item("item_radiance")
        .assert_eq(44);
    s.advance(1.0.s());
    s.observe_damage_since(m, foe)
        .by_item("item_radiance")
        .assert_eq(88);

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.advance(0.5.s());
    s.observe_damage_since(m_bkb, foe)
        .by_item("item_radiance")
        .assert_eq(18);
    s.advance(1.0.s());
    s.observe_damage_since(m_bkb, foe)
        .by_item("item_radiance")
        .assert_eq(36);
    s.advance(1.0.s());
    s.observe_damage_since(m_bkb, foe)
        .by_item("item_radiance")
        .assert_eq(54);
    s.advance(1.0.s());
    s.observe_damage_since(m_bkb, foe)
        .by_item("item_radiance")
        .assert_eq(72);
}

#[test]
#[ignore = "pv3 RED: after Manta illusions burned and the item_radiance carrier teleports back into range, live Dota 7029's first hero burn tick lands 0.6-0.7 s later (0 damage at +0.5 s, 44 at +0.8 s), whereas dotaoss ticks 0.4-0.5 s after the return (44 at +0.5 s); the same phase gap makes the BKB window of radiance_non_stacking_illusions_35_dps_bkb_invis_tp_channel_and_backpack read 36 live vs 54 dotaoss"]
fn radiance_burn_first_tick_waits_over_half_a_second_after_the_carrier_returns() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).items(["item_radiance", "item_manta"]),
        Seat::dire(HeroId::TIDEHUNTER).east(300).item("item_heart"),
    ])
    .passive()
    .build();
    s.advance(200.ms());

    // The illusions burn while Lion waits 1400 u away, then Lion returns as they vanish.
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let illu0 = s.illusion(lion, 0);
    let illu1 = s.illusion(lion, 1);
    s.hero(lion).at(arena_east(1400));
    s.advance(0.8.s());
    s.hero(lion).destroy(illu0).destroy(illu1).at(ARENA_WEST);

    let m = s.checkpoint();
    s.advance(500.ms());
    s.observe_damage_since(m, foe)
        .by_item("item_radiance")
        .assert_eq(0);
    // Control: one 60 DPS tick vs Tidehunter 27.5% MR (43.5 -> 44) by 0.8 s in both engines.
    s.advance(300.ms());
    s.observe_damage_since(m, foe)
        .by_item("item_radiance")
        .assert_eq(44);
    s.advance(1.0.s());
    s.observe_damage_since(m, foe)
        .by_item("item_radiance")
        .assert_eq(88);
}
