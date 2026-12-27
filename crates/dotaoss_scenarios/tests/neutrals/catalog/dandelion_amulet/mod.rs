//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Dandelion Amulet
//! (`item_dandelion_amulet`, Tier 3).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, DamageKind, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, item};

#[test]
fn dandelion_amulet_blocks_300_magic_above_75_threshold_cd_10s_and_ignores_phys_pure() {
    // Dandelion Amulet (`item_dandelion_amulet`, Tier 3):
    //   Passive (`CD 10.0s`, `magic_block = 300`, `min_damage = 75`):
    //     Blocks up to 300 raw magical damage BEFORE Magic Resistance from instances >= 75, then enters 10s CD.
    //   Pair with `item_enhancement_quickened` T3 (+30 MS, +200 mana, +15% evasion -> ZERO MR/HP confounds!).
    // Lion L1 (27.375% MR -> mult 0.72625) + Heart (1360 HP):
    //   1. Magical hit < 75 (`50` raw -> `36` post-MR): does NOT trigger Dandelion (CD stays 0, takes 36).
    //   2. Physical (`200` raw at 3.0 armor -> `169.5`) & Pure (`200`): bypass Dandelion (CD stays 0)!
    //   3. Dagon 1 (`400` raw): blocks 300 pre-MR -> 100 * 0.72625 = 72.625 (72..74), enters 10s CD!
    //   4. While on CD (second caster so Dandelion CD isn't reset): Dagon 1 deals full `291` dmg!
    //   5. After 10.5s CD reset: Dagon 5 (`800` raw): blocks 300 pre-MR -> 500 * 0.72625 = 363.125 (363..365)!
    //   6. Break does NOT disable item passive Dandelion Amulet!
    let (mut s, [defender, caster1, caster2]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_heart")
            .neutral(
                3,
                "item_dandelion_amulet",
                Some(item("item_enhancement_quickened")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(350)
            .item("item_dagon")
            .item("item_dagon_5"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(450)
            .item("item_dagon"),
    ])
    .passive()
    .build();

    // 1. Sub-threshold magical damage (50 raw -> 36 post-MR < 75): does NOT trigger Dandelion!
    let m_small = s.checkpoint();
    s.hero(caster1).hit(defender, 50, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_small, defender)
        .assert_in(Interval::data(
            "50 magical (< 75 threshold) bypasses Dandelion: 50 * 0.72625 = 36.3",
            36..=37,
        ));
    s.observe(defender)
        .item("item_dandelion_amulet")
        .cooldown
        .assert_eq(0.ms());

    // 2. Physical (200 -> 170) & Pure (200) bypass Dandelion (CD stays 0).
    let m_phys = s.checkpoint();
    s.hero(caster1).hit(defender, 200, DamageKind::Physical);
    s.advance(100.ms());
    s.observe_damage_since(m_phys, defender)
        .assert_in(Interval::data(
            "200 physical bypasses Dandelion (3 armor -> 169.5)",
            169..=171,
        ));
    let m_pure = s.checkpoint();
    s.hero(caster1).hit(defender, 200, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_pure, defender).assert_eq(200);
    s.observe(defender)
        .item("item_dandelion_amulet")
        .cooldown
        .assert_eq(0.ms());

    // 3. Dagon 1 (400 raw - 300 pre-MR block = 100 * 0.72625 = 72.625 -> 72..74), enters 10s CD!
    //    Break does NOT disable Dandelion Amulet passive.
    s.hero(defender)
        .control(Target::None, ControlKind::Break, 2.s());
    let m_d1 = s.checkpoint();
    s.hero(caster1)
        .use_item_on("item_dagon", defender)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_d1, defender)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Dagon 1 (400 - 300 pre-MR Dandelion block) * 0.72625 = 72.625",
            72..=74,
        ));
    s.observe(defender)
        .item("item_dandelion_amulet")
        .cooldown
        .assert_in(Interval::data(
            "Dandelion Amulet 10s CD",
            9.5.s()..=10.0.s(),
        ));

    // 4. While on CD: caster2's Dagon 1 deals full 400 * 0.72625 = 290.5 (290..292) dmg!
    let m_cd = s.checkpoint();
    s.hero(caster2)
        .use_item_on("item_dagon", defender)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_cd, defender)
        .by_item("item_dagon")
        .assert_in(Interval::data(
            "Dagon 1 while Dandelion on CD: 400 * 0.72625 = 290.5",
            290..=292,
        ));

    // 5. Wait 10.5s for Dandelion CD to finish -> Dagon 5 (800 - 300 = 500 * 0.72625 = 363.1 -> 363..365)!
    s.advance(10.5.s());
    s.hero(caster1).refresh();
    s.set_hp(defender, 1360);
    s.advance(100.ms());
    let m_d5 = s.checkpoint();
    s.hero(caster1)
        .use_item_on("item_dagon_5", defender)
        .until_cast();
    s.advance(100.ms());
    s.observe_damage_since(m_d5, defender)
        .by_item("item_dagon_5")
        .assert_in(Interval::data(
            "Dagon 5 (800 - 300 pre-MR Dandelion block) * 0.72625 = 363.125",
            363..=365,
        ));
}

/// Carrying both Infused Raindrops (120 block) and Dandelion Amulet (300 block), a 100 raw magical
/// hit is completely absorbed by Raindrops (0 remainder < 75), so Dandelion MUST NOT waste its 10s
/// cooldown (live Dota 7029 triggers both items and wastes Dandelion's 10s CD on a 100 hit).
/// Paired with `dandelion_amulet_stacks_with_infused_raindrop_on_same_magic_hit` (200 hit -> 80
/// remainder >= 75 triggers both).
#[test]
fn dandelion_amulet_does_not_waste_cd_when_raindrop_absorbs_entire_hit() {
    let (mut s, [defender_100, caster]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_infused_raindrop")
            .neutral(
                3,
                "item_dandelion_amulet",
                Some(item("item_enhancement_quickened")),
            ),
        Seat::dire(HeroId::LION).level(1).east(350),
    ])
    .passive()
    .build();

    let m_100 = s.checkpoint();
    s.hero(caster).hit(defender_100, 100, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_100, defender_100).assert_eq(0);
    s.observe(defender_100)
        .item("item_infused_raindrop")
        .cooldown
        .assert_in(Interval::data(
            "Raindrops 7s CD on 100 hit",
            6.5.s()..=7.0.s(),
        ));
    s.observe(defender_100)
        .item("item_dandelion_amulet")
        .cooldown
        .expect_dota_bug(
            "dota-742a-7029-dandelion-raindrop-wastes-cd-on-zero-remainder",
            "Second magic shield only triggers if remainder >= 75 (live 7029 wastes Dandelion 10s CD on a 100 hit)",
        )
        .assert_eq(0.ms());
}

#[test]
#[ignore = "pv3 RED: Infused Raindrops and Dandelion Amulet fail to chain on >=75 remainder (200 magic -> 120 blocked + 80 >= 75 remainder triggers Dandelion -> 0 dmg, whereas dotaoss stops at first block -> 59 dmg); keep dandelion_amulet_does_not_waste_cd_when_raindrop_absorbs_entire_hit green too"]
fn dandelion_amulet_stacks_with_infused_raindrop_on_same_magic_hit() {
    // Carrying BOTH Infused Raindrops (120 block, 75 min_damage) and Dandelion Amulet (300 block,
    // 75 min_damage):
    //   - 50 raw magical (< 75 threshold) triggers NEITHER item (36..37 dmg, both CD 0).
    //   - 200 raw magical: Raindrops blocks 120 leaving 80 (>= 75), so Dandelion ALSO triggers ->
    //     0 damage taken and both items enter CD!
    //   - Keep `dandelion_amulet_does_not_waste_cd_when_raindrop_absorbs_entire_hit` green (do not
    //     trigger Dandelion when remaining unblocked damage is < 75!).
    let (mut s, [ctrl, defender_200, caster]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_infused_raindrop")
            .neutral(
                3,
                "item_dandelion_amulet",
                Some(item("item_enhancement_quickened")),
            ),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(120)
            .item("item_infused_raindrop")
            .neutral(
                3,
                "item_dandelion_amulet",
                Some(item("item_enhancement_quickened")),
            ),
        Seat::dire(HeroId::LION).level(1).east(350),
    ])
    .passive()
    .build();

    // Control: 50 raw magical (< 75 min_damage) triggers neither Raindrops nor Dandelion.
    let m_ctrl = s.checkpoint();
    s.hero(caster).hit(ctrl, 50, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_ctrl, ctrl)
        .assert_in(Interval::data(
            "50 magical (< 75): 50 * 0.72625 = 36.3",
            36..=37,
        ));
    s.observe(ctrl)
        .item("item_infused_raindrop")
        .cooldown
        .assert_eq(0.ms());
    s.observe(ctrl)
        .item("item_dandelion_amulet")
        .cooldown
        .assert_eq(0.ms());

    // 200 raw magical -> Raindrops blocks 120 leaving 80 >= 75, so Dandelion ALSO triggers -> 0 dmg!
    let m_both = s.checkpoint();
    s.hero(caster).hit(defender_200, 200, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m_both, defender_200).assert_eq(0);
    s.observe(defender_200)
        .item("item_infused_raindrop")
        .cooldown
        .assert_in(Interval::data(
            "Raindrops 7s CD on 200 hit",
            6.5.s()..=7.0.s(),
        ));
    s.observe(defender_200)
        .item("item_dandelion_amulet")
        .cooldown
        .assert_in(Interval::data(
            "Dandelion 10s CD also triggers on 200 magical hit (80 remainder >= 75)",
            9.5.s()..=10.0.s(),
        ));
}

#[test]
fn dandelion_amulet_octarine_core_reduces_cooldown() {
    let (mut s, [defender, caster]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_octarine_core")
            .neutral(
                3,
                "item_dandelion_amulet",
                Some(item("item_enhancement_quickened")),
            ),
        Seat::dire(HeroId::LION).level(1).east(350),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(caster).hit(defender, 150, DamageKind::Magical);
    s.advance(100.ms());
    s.observe_damage_since(m, defender).assert_eq(0);
    s.observe(defender)
        .item("item_dandelion_amulet")
        .cooldown
        .assert_in(Interval::data(
            "Octarine Core 20% CDR reduces Dandelion 10s CD to 8.0s",
            7.7.s()..=8.0.s(),
        ));
}
