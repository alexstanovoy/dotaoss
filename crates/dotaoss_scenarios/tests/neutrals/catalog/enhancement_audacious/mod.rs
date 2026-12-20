//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Audacious
//! (`item_enhancement_audacious`, Tier 4).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, DamageKind, HeroId, Target};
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
