//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Audacious
//! (`item_enhancement_audacious`, Tier 4).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, DamageKind, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, item};

#[test]
fn enhancement_audacious_grants_80_attack_magic_100_as_and_10pct_incoming_amp() {
    // Audacious (`item_enhancement_audacious`, Tier 4):
    //   Passive: `+100 attack_speed`, `+80 magic_damage` on attacks, `+10% incoming_damage`!
    //   Pair with T4 `item_fallen_sky` (zero passive stat confounds!).
    // 1. +80 attack magic damage on Lion L1 foe (27.375% MR -> mult 0.72625):
    //    Single attack deals 48..54 * 0.8475 = 40.7..45.8 phys + 80 * 0.72625 = 58.1 magic = 98..105 total!
    //    Control (Fleetfooted): single attack deals 40..46 total (0 magic!).
    // 2. +10% incoming damage across Magical (Dagon 5: 800 * 0.72625 * 1.10 = 639.1 vs control 581),
    //    Physical (200 * 0.8475 * 1.10 = 186.4 vs 170), and Pure (200 * 1.10 = 220 vs 200)!
    // 3. Break does NOT disable Audacious!
    let (mut s, [aud_lion, ctrl_lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heart")
            .neutral(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_audacious")),
            ),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(150)
            .item("item_heart")
            .neutral(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_fleetfooted")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(450)
            .item("item_heart")
            .item("item_dagon_5"),
    ])
    .passive()
    .build();

    // Note: foe carries Dagon 5 (+10 all stats -> armor 4.667, phys mult 1/(1+0.06*4.667) = 0.7813;
    //   INT 29 -> MR 28.625%, magic mult 0.71375)!
    //   Plain Lion single hit: (48..54) * 0.7813 = 37.5..42.2 (37..43).
    //   Audacious Lion single hit: (37.5..42.2 phys) + (80 * 0.71375 = 57.1 magic) = 94.6..99.3 (94..101)!
    // 1. Control attack (no Audacious): 37..43 physical only.
    let m_ctrl_atk = s.checkpoint();
    s.hero(ctrl_lion).attack(foe).until_hit_on(foe);
    s.hero(ctrl_lion).hold();
    s.observe_damage_since(m_ctrl_atk, foe)
        .assert_in(Interval::data(
            "Control Lion single hit on 4.67-armor foe: 37.5..42.2",
            37..=43,
        ));

    // Audacious attack (even while Broken!): 37.5..42.2 physical + 57.1 magic = 94.6..99.3!
    s.hero(aud_lion)
        .control(Target::None, ControlKind::Break, 3.s());
    let m_aud_atk = s.checkpoint();
    s.hero(aud_lion).attack(foe).until_hit_on(foe);
    s.hero(aud_lion).hold();
    s.observe_damage_since(m_aud_atk, foe)
        .assert_in(Interval::data(
            "Audacious Lion single hit: (37.5..42.2 phys) + (80 * 0.71375 = 57.1 magic) = 94.6..99.3",
            94..=101,
        ));

    // 2. +10% incoming damage on Audacious wearer vs control:
    //    Magical Dagon 5: 800 * 0.72625 * 1.10 = 639.1 (638..640).
    let m_mag = s.checkpoint();
    s.hero(foe)
        .use_item_on("item_dagon_5", aud_lion)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_mag, aud_lion)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Audacious +10% incoming dmg on Dagon 5: 800 * 0.72625 * 1.10 = 639.1",
            638..=640,
        ));

    //    Physical 200: 200 * 0.8475 * 1.10 = 186.4 (185..188); Pure 200: 220!
    let m_phys = s.checkpoint();
    s.hero(foe).hit(aud_lion, 200, DamageKind::Physical);
    s.advance(100.ms());
    s.observe_damage_since(m_phys, aud_lion)
        .assert_in(Interval::data(
            "Audacious +10% incoming on 200 phys (3 armor): 186.4",
            185..=188,
        ));
    let m_pure = s.checkpoint();
    s.hero(foe).hit(aud_lion, 200, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_pure, aud_lion).assert_eq(220);

    // 3. +100 Attack Speed: over 3.2s from first landed hit:
    //    Control Lion (133 AS, 1.28s/hit): 3 hits -> 3 * (37.5..42.2) = 112..128 dmg.
    //    Audacious Lion (233 AS, 0.73s/hit): 5-6 hits -> ~475..605 dmg,
    //    strictly proving both +100 AS cadence and +80 magic per hit!
    s.set_hp(foe, 1560);
    let m_cad_ctrl = s.checkpoint();
    s.hero(ctrl_lion).attack(foe).until_hit_on(foe);
    s.advance(3.2.s());
    s.hero(ctrl_lion).hold();
    s.advance(500.ms());
    s.observe_damage_since(m_cad_ctrl, foe)
        .assert_in(Interval::data(
            "Control Lion 3 hits over 3.2s on 4.67-armor foe = 112..130",
            110..=135,
        ));

    s.set_hp(foe, 1560);
    let m_cad_aud = s.checkpoint();
    s.hero(aud_lion).attack(foe).until_hit_on(foe);
    s.advance(3.2.s());
    s.hero(aud_lion).hold();
    s.advance(500.ms());
    s.observe_damage_since(m_cad_aud, foe)
        .assert_in(Interval::data(
            "Audacious Lion (+100 AS, +80 magic) 5-6 hits over 3.2s = 470..610",
            465..=615,
        ));
}

/// Live Dota 7029: Audacious's `+80` bonus magic damage on attacks is folded into the attack hit
/// itself (`inflictor = attack`, `by_item("item_enhancement_audacious") == 0`), NOT emitted as a
/// separate item-inflictor damage event.
#[test]
#[ignore = "pv3 RED: Audacious +80 bonus magic attack damage reports no item inflictor on live 7029 (act damage_taken.item_enhancement_audacious=0, total=101); dotaoss SOFT reports item_enhancement_audacious=59"]
fn enhancement_audacious_bonus_magic_damage_fires_as_attack_without_item_inflictor() {
    let (mut s, [aud_lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            4,
            "item_fallen_sky",
            Some(item("item_enhancement_audacious")),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_heart"),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(aud_lion).attack(foe).until_hit_on(foe);
    s.hero(aud_lion).hold();
    // Control: total damage includes both physical attack (~43) and +80 magic (~58) = ~98..105.
    s.observe_damage_since(m, foe)
        .total()
        .assert_in(Interval::data(
            "Audacious single attack total damage (~98..105)",
            95..=108,
        ));
    // Probe: on live Dota 7029, all of it arrives under `attack` with 0 `by_item` damage.
    s.observe_damage_since(m, foe)
        .by_item("item_enhancement_audacious")
        .assert_eq(0);
}

/// Live Dota 7029:
/// - Audacious `+10%` incoming damage does NOT amplify HP Removal (Soul Ring sacrifices 170 HP,
///   NOT 187).
/// - Manta illusions inherit `+100` attack speed, do NOT deal `+80` attack magic damage.
/// - BKB reduces Audacious `+80` magic damage by 60% (`80 * 0.726 * 0.4 = 23.2` instead of `58.1`).
#[test]
fn enhancement_audacious_soul_ring_hploss_manta_illusion_and_bkb() {
    let (mut s, [aud_lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_soul_ring")
            .item("item_manta")
            .item("item_heart")
            .neutral(
                4,
                "item_fallen_sky",
                Some(item("item_enhancement_audacious")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_heart")
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // 1. Soul Ring sacrifices 170 HP (HPLOSS): NOT amplified by Audacious +10% incoming (not 187)!
    s.advance(100.ms());
    let hp_before = s.observe(aud_lion).hp;
    s.hero(aud_lion).use_item("item_soul_ring").until_cast();
    (hp_before - s.observe(aud_lion).hp).assert_in(Interval::data(
        "Soul Ring HPLOSS is 170 (not 187 under Audacious +10% incoming)",
        166..=172,
    ));

    // 2. BKB reduces Audacious +80 magic by 60% (~23 instead of ~58 -> total ~70..82 vs ~105..118)!
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(aud_lion).attack(foe).until_hit_on(foe);
    s.hero(aud_lion).hold();
    // Lion + Manta (+10 INT) = 58..64 phys * 0.8475 = 49..54 + 23.2 magic = 72..78!
    s.observe_damage_since(m_bkb, foe)
        .total()
        .assert_in(Interval::data(
            "Audacious attack on BKB foe: 49..54 phys + 23 magic = 71..79",
            70..=81,
        ));
    s.advance(9.2.s());

    // 3. Manta illusion does NOT deal +80 magic damage (ranged illusion deals 28% of 58..64 * 0.8475 = ~14..16)!
    s.hero(aud_lion).use_item("item_manta").until_cast();
    s.advance(250.ms());
    let ill0 = s.illusion(aud_lion, 0);
    let ill1 = s.illusion(aud_lion, 1);
    s.unit(ill0).hold();
    s.unit(ill1).hold();
    let m_ill = s.checkpoint();
    s.unit(ill0).attack(foe).until_hit_on(foe);
    s.unit(ill0).stop();
    s.observe_damage_since(m_ill, foe)
        .total()
        .assert_in(Interval::data(
            "Audacious Manta illusion deals no +80 magic (~13..18 physical only)",
            12..=20,
        ));
}
