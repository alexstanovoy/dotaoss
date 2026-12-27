//! Comprehensive Dota 7.42a (`build 7029`) oracle-verified parity tests for Wind Lace
//! (`item_wind_lace`).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, Fixed, HeroId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset};

fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

/// Wind Lace (`item_wind_lace`, 225g): +15 flat movement speed.
/// - Does NOT stack with a second Wind Lace (+15 once).
/// - DOES stack with Boots of Speed (+45 -> +60), Solar Crest (+25 -> +40), and Eul's Scepter (+20 -> +35).
/// - Backpack immediately removes +15 (and 6s mute on return after 5.5s); drop removes +15.
#[test]
fn wind_lace_move_speed_non_stacking_upgrade_stacking_backpack_and_drop() {
    let (mut s, [lion, axe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::AXE).level(1).at(arena_east(500)),
    ])
    .passive()
    .build();

    // L1 Lion base MS = 290.
    s.observe(lion).move_speed.assert_eq(fx(290));

    // 1x Wind Lace: +15 -> 305.
    s.hero(lion).item("item_wind_lace");
    s.advance(100.ms());
    s.observe(lion).item("item_wind_lace").has.assert_true();
    s.observe(lion).move_speed.assert_eq(fx(305));

    // 2x Wind Lace: non-stacking! Still 305 (NOT 320).
    s.hero(lion).item("item_wind_lace");
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(fx(305));

    // Break, Mute, Silence, Hex keep passive flat MS? Note Hex sets MS to 140 — test Break/Mute/Silence.
    for ctrl in [ControlKind::Break, ControlKind::Mute, ControlKind::Silence] {
        s.hero(axe).control(lion, ctrl, 1.s());
        s.advance(100.ms());
        s.observe(lion).move_speed.assert_eq(fx(305));
        s.advance(1.1.s());
    }

    // Drop one copy: still 305 from remaining Wind Lace.
    s.hero(lion)
        .drop_item("item_wind_lace", arena_offset(40, 0));
    s.advance(400.ms());
    s.observe(lion).move_speed.assert_eq(fx(305));

    // Stacks with Boots of Speed (+45 -> 350), Solar Crest (+25 -> 375), and Eul's Scepter (+20 -> 395).
    s.hero(lion).item("item_boots");
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(fx(350));
    s.hero(lion).item("item_solar_crest");
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(fx(375));
    s.hero(lion).item("item_cyclone");
    s.advance(100.ms());
    s.observe(lion).move_speed.assert_eq(fx(395));

    // Backpack Wind Lace -> slot 6: loses +15 immediately -> 380; wait 5.5s, return to empty slot 5 -> muted 6s.
    s.hero(lion).backpack("item_wind_lace", 0);
    s.advance(5.5.s());
    s.observe(lion).move_speed.assert_eq(fx(380));
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<5>());
    s.advance(3.s());
    s.observe(lion).move_speed.assert_eq(fx(380));
    s.advance(3.2.s());
    s.observe(lion).move_speed.assert_eq(fx(395));

    // Drop Wind Lace -> back to 380.
    s.hero(lion)
        .drop_item("item_wind_lace", arena_offset(40, 40));
    s.advance(400.ms());
    s.observe(lion).item("item_wind_lace").has.assert_false();
    s.observe(lion).move_speed.assert_eq(fx(380));
}

/// Manta illusions inherit flat +15 MS from Wind Lace; foreign-owned Wind Lace given to an ally
/// is muted (+0 MS).
#[test]
fn wind_lace_illusion_inheritance_and_foreign_owner_mute() {
    let (mut s, [lion, ally]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_wind_lace")
            .item("item_manta"),
        Seat::rad(HeroId::AXE).level(1).at(arena_offset(0, 110)),
    ])
    .passive()
    .build();

    // Lion (290) + Wind Lace (+15 = 305) * Manta (1.06) = 323.3.
    let exp_ms = Fixed::from_ratio(305 * 106, 100);
    s.observe(lion).move_speed.assert_eq(exp_ms);
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).move_speed.assert_eq(exp_ms);

    // Give Wind Lace to ally Axe (base MS 315): foreign-owned -> muted -> stays 315.
    s.observe(ally).move_speed.assert_eq(fx(315));
    s.hero(lion).put_item("item_wind_lace", ally);
    s.advance(500.ms());
    s.observe(ally).item("item_wind_lace").has.assert_true();
    s.observe(ally).move_speed.assert_eq(fx(315));
}
