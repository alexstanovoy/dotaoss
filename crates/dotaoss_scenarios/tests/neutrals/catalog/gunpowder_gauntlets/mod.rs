//! Dota 7.42a (`build 7029`) parity tests for Gunpowder Gauntlets (`item_gunpowder_gauntlets`, T2).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, item};

mod legacy_non_vscript;

#[test]
fn gunpowder_gauntlets_bonus_magic_splash_radius_cd_octarine_miss_bkb_and_manta() {
    // Gunpowder Gauntlets (T2 artifact, `cd = 10s`):
    // - On attack hit: +40 Magical bonus damage on primary target (rolled into total damage on
    //   primary; ~53 phys + 29.4 magic = ~82 vs ~53 on CD).
    // - Splash in 250u around primary (`by_item("item_gunpowder_gauntlets")`):
    //   60% of attack damage (Physical) + 60% of 40 bonus damage (24 Magical).
    // - Missed attack (Windrun) does NOT proc or consume the 10s CD.
    // - Octarine Core cuts 10s CD by 20% -> 8.0s.
    // - BKB reduces magical part by 60% MR (~12 bonus on primary; ~38 total splash on BKB neighbor).
    // - Manta illusions do NOT proc Gunpowder Gauntlets.
    let (mut s, [lion, primary, near, edge, wr]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item(ItemId::MANTA)
            .neutral(
                2,
                "item_gunpowder_gauntlets",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(520) // 220u from primary (inside 250u splash!)
            .item(ItemId::HEART)
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(575) // 275u from primary (outside 250u bare splash!)
            .item(ItemId::HEART),
        Seat::dire(HeroId::WINDRUNNER)
            .level(1)
            .east(400)
            .skills(&[(Ab::WINDRUN, 1)]),
    ])
    .passive()
    .build();

    // 1. Missed attack on Windrun does NOT consume 10s CD!
    s.hero(wr).cast(Ab::WINDRUN).until_cast();
    let m_miss = s.checkpoint();
    s.hero(lion).attack(wr).until_launched().stop().hold();
    s.advance(600.ms());
    s.observe_damage_since(m_miss, wr).total().assert_eq(0);

    // 2. Immediate attack on `primary` still procs (proving miss did NOT burn CD!):
    //    Lion L1 + Manta (+10 INT) = 58..64 attack dmg -> * 0.84746 (3 armor) = 49.2..54.2 phys.
    //    +40 Magical bonus after 26.425% MR = 29.43 -> primary total = 78.6..83.7 (78..=85)!
    //    `near` (220u): 24 * 0.73575 (17.7 magic) + 60% attack splash (~29..33) = 46..=54 under item.
    //    `edge` (275u): 0 (outside 250u splash!).
    let m1 = s.checkpoint();
    s.hero(lion).attack(primary).until_hit().stop().hold();
    s.advance(100.ms());
    s.observe_damage_since(m1, primary)
        .total()
        .assert_in(Interval::data(
            "Gunpowder Gauntlets primary attack (49..54 phys) + 40 magic (29.4) = 78..85",
            78..=85,
        ));
    s.observe_damage_since(m1, near)
        .by_item("item_gunpowder_gauntlets")
        .assert_in(Interval::data(
            "Gunpowder Gauntlets 60% splash to 220u neighbor (magic 17.7 + phys ~29..33)",
            46..=54,
        ));
    s.observe_damage_since(m1, edge)
        .by_item("item_gunpowder_gauntlets")
        .assert_eq(0);

    // 3. On 10s CD: attacking again at +3s deals ONLY bare attack damage (49..55) & 0 splash!
    s.advance(3.s());
    let m_cd = s.checkpoint();
    s.hero(lion).attack(primary).until_hit().stop().hold();
    s.advance(100.ms());
    s.observe_damage_since(m_cd, primary)
        .total()
        .assert_in(Interval::data(
            "Gunpowder Gauntlets on CD deals only base attack damage (49..55)",
            49..=55,
        ));
    s.observe_damage_since(m_cd, near)
        .by_item("item_gunpowder_gauntlets")
        .assert_eq(0);

    // 4. After 10.5s total: re-procs cleanly!
    s.advance(7500.ms());
    let m2 = s.checkpoint();
    s.hero(lion).attack(primary).until_hit().stop().hold();
    s.advance(100.ms());
    s.observe_damage_since(m2, primary)
        .total()
        .assert_in(Interval::data(
            "Gunpowder Gauntlets re-procs after 10s CD (78..85)",
            78..=85,
        ));
    s.observe_damage_since(m2, near)
        .by_item("item_gunpowder_gauntlets")
        .assert_in(Interval::data(
            "Gunpowder Gauntlets splashes again after 10s CD (46..54)",
            46..=54,
        ));

    // 5. Octarine Core (-20% CD -> 8.0s): wait 10.5s, equip Octarine, proc, then wait 8.3s!
    s.advance(10_500.ms());
    s.hero(lion).item("item_octarine_core");
    s.advance(100.ms());
    s.hero(lion).attack(primary).until_hit().stop().hold();
    s.advance(8300.ms()); // < 10.0s bare, > 8.0s with Octarine Core!
    let m_oct = s.checkpoint();
    s.hero(lion).attack(primary).until_hit().stop().hold();
    s.advance(100.ms());
    s.observe_damage_since(m_oct, near)
        .by_item("item_gunpowder_gauntlets")
        .assert_in(Interval::data(
            "Octarine Core cuts Gunpowder Gauntlets CD 10s -> 8.0s (splashes at +8.3s)",
            46..=54,
        ));

    // 6. BKB (60% MR Debuff Immunity) on primary & near:
    //    Primary takes attack (49..54) + 40 * 0.73575 * 0.40 (11.8) = 60..67!
    //    Near takes 60% phys splash (~29..33) + 24 * 0.73575 * 0.40 (7.1) = 36..41!
    s.advance(8500.ms());
    s.hero(primary).use_item("item_black_king_bar");
    s.hero(near).use_item("item_black_king_bar");
    s.advance(100.ms());
    let m_bkb = s.checkpoint();
    s.hero(lion).attack(primary).until_hit().stop().hold();
    s.advance(100.ms());
    s.observe_damage_since(m_bkb, primary)
        .total()
        .assert_in(Interval::data(
            "Gunpowder Gauntlets vs BKB primary: attack (49..54) + 60%-MR bonus (11.8) = 60..67",
            60..=67,
        ));
    s.observe_damage_since(m_bkb, near)
        .by_item("item_gunpowder_gauntlets")
        .assert_in(Interval::data(
            "Gunpowder Gauntlets vs BKB neighbor: 60% phys splash + 60%-MR magic splash = 36..41",
            36..=41,
        ));

    // 7. Manta illusion does NOT proc Gunpowder Gauntlets (0 splash, bare ~13..16 illusion attack dmg)!
    s.advance(8500.ms());
    s.hero(lion).use_item(ItemId::MANTA);
    s.advance(200.ms());
    let ill1 = s.illusion(lion, 0);
    let ill2 = s.illusion(lion, 1);
    s.hero(lion).destroy(ill2);
    s.unit(ill1).stop();
    s.advance(700.ms()); // Drain any auto-acquired illusion shot before checkpoint!
    let m_ill = s.checkpoint();
    s.unit(ill1).attack(primary).until_hit().stop();
    s.advance(100.ms());
    s.observe_damage_since(m_ill, near)
        .by_item("item_gunpowder_gauntlets")
        .assert_eq(0);
    s.observe_damage_since(m_ill, primary)
        .total()
        .assert_in(Interval::data(
            "Manta illusion deals bare 25% attack damage (~13) with 0 Gunpowder bonus",
            11..=16,
        ));
    s.hero(lion).destroy(ill1);
}

#[test]
fn gunpowder_gauntlets_aoe_increase_widens_splash_radius() {
    // Verify `affected_by_aoe_increase: 1` on `splash_radius: 250` with Chasm Stone (+40 AoE -> 290u)
    // equipped at spawn hitting a target at 275u!
    let (mut s, [lion, primary, edge]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .item("item_chasm_stone") // +40 AoE -> 290u!
            .neutral(
                2,
                "item_gunpowder_gauntlets",
                Some(item("item_enhancement_mystical")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .item(ItemId::HEART),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(575)
            .item(ItemId::HEART), // 275u from primary!
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(lion).attack(primary).until_hit().stop().hold();
    s.advance(100.ms());
    s.observe_damage_since(m, edge)
        .by_item("item_gunpowder_gauntlets")
        .assert_in(Interval::data(
            "Chasm Stone (+40 AoE) widens Gunpowder splash 250 -> 290u hitting 275u target",
            38..=56,
        ));
}

/// Attacking (denying) a low-HP allied lane creep does NOT proc Gunpowder Gauntlets or spend its
/// 10s cooldown: the immediately following attack on an enemy still triggers the full splash.
#[test]
fn gunpowder_gauntlets_does_not_proc_on_allied_creep_deny() {
    use dotaoss_proto::Team;
    use dotaoss_testkit::arena_east;

    let (mut s, [es, primary, near]) = TestServer::arena([
        Seat::rad(HeroId::EARTHSHAKER)
            .level(1)
            .neutral(2, "item_gunpowder_gauntlets", None),
        Seat::dire(HeroId::LINA)
            .east(260)
            .item(ItemId::VITALITY_BOOSTER),
        Seat::dire(HeroId::LINA)
            .east(400) // 140u from primary (inside 250u splash)
            .item(ItemId::VITALITY_BOOSTER),
    ])
    .passive()
    .build();
    let ally_creep = s.spawn_demo_melee_creep(es, Team::Radiant, arena_east(100));
    s.advance(100.ms());
    s.unit(ally_creep).root_self(15.s()).disarm_self(15.s());
    s.unit(ally_creep).set_vitals(Some(200), None);
    s.advance(50.ms());

    // Deny-attack the allied creep: must NOT put Gunpowder Gauntlets on cooldown.
    s.hero(es).attack(ally_creep).until_hit_on(ally_creep);
    s.hero(es).stop();
    s.advance(100.ms());
    s.observe(es)
        .item("item_gunpowder_gauntlets")
        .cooldown
        .assert_eq(0.s());

    // Control: immediately attacking enemy `primary` still procs full Gunpowder splash onto `near`.
    let m = s.checkpoint();
    s.hero(es).attack(primary).until_hit_on(primary);
    s.hero(es).stop();
    s.advance(100.ms());
    s.observe_damage_since(m, near)
        .by_item("item_gunpowder_gauntlets")
        .assert_in(Interval::data(
            "Gunpowder Gauntlets still splashes after allied creep deny",
            40..=55,
        ));
}
