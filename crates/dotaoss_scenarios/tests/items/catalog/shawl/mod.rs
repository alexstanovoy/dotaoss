//! Dota 7.42a (`build 7029`) parity tests for Shawl (`item_shawl`).

use dotaoss_proto::{DamageKind, HeroId, ItemId, ItemSlot};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

mod legacy_non_vscript;

#[test]
fn shawl_multiplicative_magic_resist_stacking_pure_physical_and_cloak() {
    // Shawl: +10% magic resistance (stacks multiplicatively with base MR, INT MR, other Shawls, and Cloak).
    // Lion L1 (19 INT -> base MR 25% + 19*0.125% = 27.375%, armor 3.00 -> phys mult 0.84746):
    //   - 0 Shawl: 1000 Magic -> 726.25 (727)
    //   - 1 Shawl (10%): 1000 * 0.72625 * 0.90 = 653.625 (654)
    //   - 2 Shawls: 1000 * 0.72625 * 0.81 = 588.2625 (589)
    //   - 1 Shawl + 1 Cloak (18% in 7.42a): 1000 * 0.72625 * 0.90 * 0.82 = 535.9725 (536)
    //   - Pure (200) and Physical (1000 -> 848) are unaffected by Shawl.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION).level(1).east(800),
    ])
    .passive()
    .build();

    // Baseline control (0 Shawl).
    let m0 = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(m0, lion).assert_eq(727);
    let mp0 = s.checkpoint();
    s.hero(foe).hit(lion, 200, DamageKind::Pure);
    s.observe_damage_since(mp0, lion).assert_eq(200);
    let mph0 = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Physical);
    s.observe_damage_since(mph0, lion).assert_eq(848);

    // 1x Shawl (+10% MR): Magic drops 727 -> 654; Pure & Physical unchanged.
    s.hero(lion).item("item_shawl").refresh_hero(false, true);
    let m1 = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(m1, lion).assert_eq(654);
    let mp1 = s.checkpoint();
    s.hero(foe).hit(lion, 200, DamageKind::Pure);
    s.observe_damage_since(mp1, lion).assert_eq(200);
    let mph1 = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Physical);
    s.observe_damage_since(mph1, lion).assert_eq(848);

    // 2x Shawl stack multiplicatively -> 589.
    s.hero(lion).item("item_shawl").refresh_hero(false, true);
    let m2 = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(m2, lion).assert_eq(589);

    // Drop 1 Shawl + equip Cloak (18% MR) -> 1000 * 0.72625 * 0.90 * 0.82 = 536.
    s.hero(lion)
        .at(arena_east(400))
        .drop_item("item_shawl", arena_east(400));
    s.advance(300.ms());
    s.hero(lion).item("item_cloak").refresh_hero(false, true);
    let mc = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(mc, lion).assert_eq(536);
}

#[test]
fn shawl_mute_break_backpack_and_drop_lifecycle() {
    // Mute & Break preserve Shawl MR; backpack removes MR immediately (6s mute on return after 5.5s);
    // drop removes MR immediately.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::HEART)
            .item("item_shawl")
            .item("item_shawl"),
        Seat::dire(HeroId::LION).level(1).east(1000),
    ])
    .passive()
    .build();

    // Lion L1 (19 INT -> 27.375% MR): 2x Shawl = 1000 * 0.72625 * 0.81 = 589; 1x = 654; 0x = 727.
    // Mute & Break do NOT disable Shawl MR.
    s.hero(lion).mute(2.s()).break_passives(2.s());
    s.advance(200.ms());
    s.observe(lion).muted.assert_true();
    s.observe(lion).broken.assert_true();
    let m_mb = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(m_mb, lion).assert_eq(589);
    s.advance(2.s());

    // Backpack 1 Shawl (slot 1 -> bp slot 6) -> 1 Shawl left (654).
    s.hero(lion)
        .refresh_hero(false, true)
        .backpack("item_shawl", 0);
    let mbp = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(mbp, lion).assert_eq(654);

    // Wait past 5s first-entry grace -> unbackpack -> muted at +3s (654), active at +6.5s (589).
    s.advance(5500.ms());
    s.hero(lion)
        .move_item(ItemSlot::of::<6>(), ItemSlot::of::<1>());
    s.advance(3.s());
    s.hero(lion).refresh_hero(false, true);
    let mmuted = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(mmuted, lion).assert_eq(654);
    s.advance(3.5.s());
    s.hero(lion).refresh_hero(false, true);
    let mrestored = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(mrestored, lion).assert_eq(589);

    // Drop both Shawls at hero's exact position -> back to 727!
    s.hero(lion)
        .at(arena_east(400))
        .drop_item("item_shawl", arena_east(400));
    s.advance(300.ms());
    s.hero(lion).drop_item("item_shawl", arena_east(400));
    s.advance(300.ms());
    s.observe(lion).item("item_shawl").has.assert_false();
    s.hero(lion).refresh_hero(false, true);
    let mdrop = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(mdrop, lion).assert_eq(727);
}

#[test]
fn shawl_manta_illusion_does_not_inherit_carried_magic_resistance() {
    // Verified on live Dota 7029: Manta illusions inherit INT magic resistance, NOT carried MR
    // from Shawl!
    // Lion + Manta + Heart (29 INT -> 28.625% MR; ranged Manta illusion takes 300% incoming dmg):
    //   - Without Shawl: 100 Magic * 3 * 0.71375 = 214..215 damage.
    //   - With 2x Shawl (main hero has 42.19% MR -> 579/1000): illusion STILL has 28.625% MR and takes 215!
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::MANTA)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION).level(1).east(1000),
    ])
    .passive()
    .build();

    // Control: Manta illusion without Shawl takes 215 from 100 Magic.
    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill0 = s.illusion(lion, 0);
    let ill0_b = s.illusion(lion, 1);
    let m0 = s.checkpoint();
    s.hero(lion).damage_on(ill0, 100, DamageKind::Magical);
    s.observe_damage_since(m0, ill0).assert_eq(215);
    s.hero(lion).destroy(ill0).destroy(ill0_b);
    s.advance(200.ms());

    // Equip 2x Shawl (confirm hero MR rose to 42.19% -> 579/1000), cast Manta again -> illusion STILL takes 215!
    s.hero(lion)
        .item("item_shawl")
        .item("item_shawl")
        .refresh_hero(true, true);
    let mh = s.checkpoint();
    s.hero(foe).hit(lion, 1000, DamageKind::Magical);
    s.observe_damage_since(mh, lion).assert_eq(579);

    s.hero(lion).use_item(ItemId::MANTA).until_cast();
    s.advance(300.ms());
    let ill1 = s.illusion(lion, 0);
    let m1 = s.checkpoint();
    s.hero(lion).damage_on(ill1, 100, DamageKind::Magical);
    s.observe_damage_since(m1, ill1).assert_eq(215);
}
