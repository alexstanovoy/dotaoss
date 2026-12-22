//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Gleipnir (`item_gungir`)
//! and its paid recipe (`item_recipe_gungir`).

mod legacy_non_vscript;

use std::time::Duration;

use dotaoss_proto::{ControlKind, EffectId, Fixed, HeroId, Target};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

#[test]
fn gungir_recipe_combine_stats_aoe_400_boundary_non_stacking_and_duration() {
    // Gleipnir (`item_gungir`, cost 4650):
    //   Recipe: item_rod_of_atos* (2250) + item_point_booster (1200) +
    //           item_chasm_stone (900) + item_recipe_gungir (300) = 4650.
    //   Passive: +450 HP, +200 mana, +20 INT (+240 mana -> +440 total mana), +60 AoE bonus.
    //   Active (`CD 17s`, `mana 150`, `cast_range 1100`, `proj_speed 1900`, `shared_cd "atos"`):
    //     base radius 340 + own bonus_aoe 60 = 400 effective radius; 2.0s root (`modifier_gungnir_debuff`).
    //   Duplicate Gleipnir / Chasm Stone does NOT stack +60 AoE (effective radius stays 400u, NOT 460u!).
    // Lion L1: base HP 560, mana 303 -> + Gleipnir: HP 1010, mana 743.
    let (mut s, [lion, in_foe, out_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST),
        Seat::dire(HeroId::LION).level(1).east(880),
        Seat::dire(HeroId::LION).level(1).east(950),
    ])
    .passive()
    .build();

    // Standalone recipe grants zero stats.
    s.hero(lion).item("item_recipe_gungir");
    s.advance(100.ms());
    s.observe(lion).item("item_recipe_gungir").has.assert_true();
    s.observe(lion).max_hp.assert_eq(560);

    // Combine Rod of Atos + Point Booster + Chasm Stone + Recipe -> Gleipnir.
    s.hero(lion)
        .item("item_rod_of_atos")
        .item("item_point_booster")
        .item("item_chasm_stone");
    s.advance(200.ms());
    s.observe(lion).item("item_gungir").has.assert_true();
    s.observe(lion)
        .item("item_recipe_gungir")
        .has
        .assert_false();
    s.observe(lion).max_hp.assert_eq(1010);
    s.observe(lion).max_mana.assert_eq(743);

    // Aim at east(500): in_foe at east(880) (380u from center <= 400u) IS rooted;
    // out_foe at east(950) (450u from center > 400u) is NOT rooted!
    s.hero(lion)
        .use_item_on("item_gungir", arena_east(500))
        .until_cast();
    s.observe(lion).mana.assert_in(Interval::data(
        "Gleipnir 150 mana cost: 743 - 150 = 593",
        592..=595,
    ));
    s.observe(lion)
        .item("item_gungir")
        .cooldown
        .assert_in(Interval::data("Gleipnir 17s CD", 16.5.s()..=17.0.s()));
    s.advance(600.ms());
    s.observe(in_foe)
        .has_effect(EffectId::GUNGIR_DEBUFF)
        .assert_true();
    s.observe(in_foe).rooted.assert_true();
    s.observe(out_foe)
        .has_effect(EffectId::GUNGIR_DEBUFF)
        .assert_false();

    // Root duration 2.0s: still rooted at +1.4s from hit (2.0s from cast -> wait 1.0s), gone at +2.3s from hit.
    s.advance(1.0.s());
    s.observe(in_foe).rooted.assert_true();
    s.advance(1.3.s());
    s.observe(in_foe).rooted.assert_false();

    // Duplicate Gleipnir stacks HP (+450 -> 1460) and mana (+440 -> 1183), does NOT stack AoE (450u still missed!).
    s.hero(lion).item("item_gungir").refresh();
    s.advance(100.ms());
    s.observe(lion).max_hp.assert_eq(1460);
    s.observe(lion).max_mana.assert_eq(1183);
    s.hero(lion)
        .use_item_on("item_gungir", arena_east(500))
        .until_cast();
    s.advance(600.ms());
    s.observe(in_foe).rooted.assert_true();
    s.observe(out_foe).rooted.assert_false();
}

#[test]
fn gungir_invis_reveal_disjoint_tp_cancel_bkb_dispel_and_shared_cd() {
    // 1. Reveals and roots an already-invisible Shadow Amulet target inside the AoE!
    // 2. Basic dispel removes Gleipnir root; BKB blocks Gleipnir root.
    // 3. Blink Dagger mid-flight disjoints Gleipnir projectile (`1900` speed).
    // 4. Root interrupts TP Scroll channel.
    // 5. Upgrading Rod of Atos mid-CD (`item_rod_of_atos*`, shared `"atos"`) inherits CD!
    let (mut s, [lion, inv_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_gungir"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_shadow_amulet")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(950)
            .item("item_black_king_bar")
            .item("item_blink"),
    ])
    .passive()
    .build();

    // 1. Invisible enemy inside AoE gets rooted; basic dispel strips root!
    s.hero(inv_foe)
        .use_item_on("item_shadow_amulet", inv_foe)
        .until_cast();
    s.advance(1.5.s());
    s.observe(inv_foe).invisible.assert_true();

    s.hero(lion)
        .use_item_on("item_gungir", arena_east(350))
        .until_cast();
    s.advance(400.ms());
    s.observe(inv_foe).rooted.assert_true();
    s.dispel(inv_foe, false, false);
    s.advance(100.ms());
    s.observe(inv_foe).rooted.assert_false();

    // 2. Blink Dagger disjoints Gleipnir projectile at 950u (950/1900 = 0.50s flight; Blink at 0.15s).
    s.hero(lion).refresh();
    s.advance(3.5.s());
    s.hero(lion)
        .use_item_on("item_gungir", arena_east(950))
        .until_cast();
    s.advance(150.ms());
    s.hero(bkb_foe)
        .use_item_on("item_blink", arena_east(1400))
        .until_cast();
    s.advance(600.ms());
    s.observe(bkb_foe).rooted.assert_false();

    // 3. BKB blocks Gleipnir root (place bkb_foe at east(850), >400u from inv_foe at east(350)).
    s.hero(lion).refresh();
    s.hero(bkb_foe).at(arena_east(850));
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.hero(lion)
        .use_item_on("item_gungir", arena_east(850))
        .until_cast();
    s.advance(600.ms());
    s.observe(bkb_foe).rooted.assert_false();

    // 4. Gleipnir root interrupts TP Scroll channel on inv_foe.
    s.hero(lion).refresh();
    s.hero(inv_foe).refresh();
    s.advance(100.ms());
    s.hero(inv_foe)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion)
        .use_item_on("item_gungir", arena_east(350))
        .until_cast();
    s.advance(3.5.s());
    s.observe(inv_foe).pos.assert_within(
        arena_east(350),
        Interval::data(
            "Gleipnir root cancels TP Scroll (stays at east 350)",
            dotaoss_proto::Fixed::ZERO..=dotaoss_proto::Fixed::from_int(5),
        ),
    );

    // 5. Upgrading Rod of Atos mid-CD (`item_rod_of_atos*`) into Gleipnir inherits `"atos"` CD!
    s.hero(inv_foe).item("item_rod_of_atos");
    s.advance(100.ms());
    s.hero(inv_foe)
        .use_item_on("item_rod_of_atos", lion)
        .until_cast();
    s.advance(100.ms());
    s.hero(inv_foe)
        .item("item_point_booster")
        .item("item_chasm_stone")
        .item("item_recipe_gungir");
    s.advance(100.ms());
    s.observe(inv_foe).item("item_gungir").has.assert_true();
    s.observe(inv_foe)
        .item("item_gungir")
        .cooldown
        .assert_in(Interval::data(
            "Upgrading Rod of Atos mid-CD (18s in 7.42a) into Gleipnir inherits CD (~17.8s)",
            16.8.s()..=18.0.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: a Gleipnir root projectile is blocked by Linken's Sphere on live Dota 7.42a (linkens_foe rooted=false, item_cd.item_sphere=13.6s), while dotaoss AreaEffectSpec skips spell block (rooted=true, item_cd.item_sphere=0)"]
fn gungir_projectile_is_blocked_by_linkens_sphere() {
    // Live Dota 7.42a (`7029`): Gleipnir (`item_gungir`) sends one tracking root projectile to
    // each enemy in its 400u AoE; Linken's Sphere blocks the one aimed at its carrier (no root)
    // and goes on its 14s cooldown (13.6s read 0.6s after the cast). `dotaoss` (`AreaEffectSpec`)
    // roots the carrier and leaves the Sphere ready.
    // Control: a plain enemy in the same AoE is rooted in both engines.
    let (mut s, [lion, control_foe, linkens_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_gungir"),
        Seat::dire(HeroId::LION).level(1).east(300),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(400)
            .item("item_sphere"),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_gungir", arena_east(400))
        .until_cast();
    s.advance(600.ms());
    s.observe(control_foe).rooted.assert_true();
    s.observe(linkens_foe).rooted.assert_false();
    s.observe(linkens_foe)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere 14s cooldown, popped by the projectile 0.3..0.45s before the read",
            13.5.s()..=13.7.s(),
        ));
}

#[test]
#[ignore = "pv3 RED: a Gleipnir root projectile is reflected by an active Lotus Orb on live Dota 7.42a (caster lion rooted=true), while dotaoss AreaEffectSpec skips spell reflect (lion rooted=false)"]
fn gungir_projectile_is_reflected_by_lotus_orb() {
    // Live Dota 7.42a (`7029`): the root projectile Gleipnir sends to an enemy under an active
    // Lotus Orb roots that enemy AND is reflected back, rooting the caster. `dotaoss`
    // (`AreaEffectSpec`) roots the Lotus carrier but never reflects (caster not rooted).
    // Control: a plain enemy and the Lotus carrier are both rooted in both engines.
    let (mut s, [lion, control_foe, lotus_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_gungir"),
        Seat::dire(HeroId::LION).level(1).east(300),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(500)
            .item("item_lotus_orb"),
    ])
    .passive()
    .build();

    s.hero(lotus_foe)
        .use_item_on("item_lotus_orb", lotus_foe)
        .until_cast();
    s.hero(lion)
        .use_item_on("item_gungir", arena_east(400))
        .until_cast();
    s.advance(600.ms());
    s.observe(control_foe).rooted.assert_true();
    s.observe(lotus_foe).rooted.assert_true();
    s.observe(lion).rooted.assert_true();
}

/// Live Dota 7029: a Lotus Orb answers the projectile with a whole Gleipnir around the hero who
/// used the first, and his own Linken's Sphere covers him alone.
#[test]
fn gungir_sent_back_by_a_lotus_orb_goes_off_around_its_user_and_his_linkens_covers_him_alone() {
    let (mut s, [lion, ally, lotus_foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .items(["item_gungir", "item_sphere"]),
        Seat::rad(HeroId::LION).level(1).offset(0, 200),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(500)
            .item("item_lotus_orb"),
    ])
    .passive()
    .build();

    s.hero(lotus_foe)
        .use_item_on("item_lotus_orb", lotus_foe)
        .until_cast();
    s.hero(lion)
        .use_item_on("item_gungir", arena_east(400))
        .until_cast();
    s.advance(900.ms());
    s.observe(ally).rooted.assert_true();
    s.observe(lion).rooted.assert_false();
    s.observe(lion)
        .item("item_sphere")
        .cooldown
        .assert_in(Interval::data(
            "Linken's Sphere 14s cooldown, popped by the copy",
            13.0.s()..=14.0.s(),
        ));
}

#[test]
fn gungir_silence_mute_illusion_and_recipe_non_activatable() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_gungir")
            .item("item_manta"),
        Seat::dire(HeroId::LION).level(1).east(350),
    ])
    .passive()
    .build();

    // Manta illusion inherits +450 HP and +440 mana: Lion (560/303) + Gleipnir (450/440) + Manta (200/120) = 1210 / 863.
    s.hero(lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(lion, 0);
    s.observe(ill).max_hp.assert_eq(1210);
    s.observe(ill).max_mana.assert_eq(863);

    // Silenced -> CAN cast Gleipnir; Muted -> CANNOT (hard-stopping check last).
    s.hero(lion)
        .control(Target::None, ControlKind::Silence, 2.s());
    s.hero(lion)
        .use_item_on("item_gungir", arena_east(350))
        .until_cast();
    s.advance(500.ms());
    s.observe(foe).rooted.assert_true();

    s.hero(lion).refresh().mute(2.s());
    s.advance(100.ms());
    s.hero(lion)
        .try_use_item_on("item_gungir", arena_east(350))
        .expect_any_rejected();
}

#[test]
fn gungir_recipe_non_activatable() {
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_recipe_gungir"),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();

    s.observe(lion).item("item_recipe_gungir").has.assert_true();
    s.hero(lion)
        .try_use_item("item_recipe_gungir")
        .expect_any_rejected();
}

#[test]
#[ignore = "pv3 RED: Gleipnir ordered mid-TP Scroll waits for the teleport to land on live Dota 7.42a (item_cd.item_gungir 0 at +1s, then the TP lands >1000u away), while dotaoss uses it at once and cancels the TP (item_cd.item_gungir 16.2s at +1s, caster still at the start)"]
fn gungir_ordered_mid_tp_scroll_waits_for_the_teleport_to_land() {
    // Live Dota 7.42a (`7029`): an item order given while a TP Scroll channels is queued until the
    // teleport lands (`POINT | AOE`): the item stays unused mid-channel and the caster teleports,
    // then the order runs. `dotaoss` (`match_world.rs` `interrupt`) uses the item at once and
    // cancels the TP.
    // Control: the same order outside a channel uses the item at once in both engines.
    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_gungir")
            .item("item_tpscroll"),
        Seat::dire(HeroId::LION).level(1).east(1200),
    ])
    .passive()
    .build();

    s.hero(lion)
        .use_item_on("item_gungir", arena_east(600))
        .until_cast();
    s.observe(lion)
        .item("item_gungir")
        .cooldown
        .assert_in(Interval::data(
            "Gleipnir 17s cooldown starts at once outside a channel",
            16.9.s()..=17.s(),
        ));
    s.hero(lion).stop();
    s.advance(100.ms());
    s.hero(lion).at(ARENA_WEST).refresh();
    s.advance(100.ms());
    s.hero(lion)
        .use_item_on("item_tpscroll", arena_east(1200))
        .until_cast();
    s.advance(200.ms());
    s.hero(lion).use_item_on("item_gungir", arena_east(600));
    s.advance(800.ms());
    s.observe(lion)
        .item("item_gungir")
        .cooldown
        .assert_eq(Duration::ZERO);
    s.advance(2.3.s());
    s.observe(lion).pos.assert_outside(ARENA_WEST, fx(1000));
}
