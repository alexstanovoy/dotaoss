//! Arcane Orb (Q) scenarios for Outworld Destroyer.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId, TalentSlot};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{od_passive_vs_axe, use_bkb};

#[test]
fn od_arcane_orb_all_ranks_cd_mana_spend_pure_dmg_bkb_l25r_and_magic_stick() {
    // Arcane Orb R1..R4:
    // cd: 4.5 / 3.0 / 1.5 / 0.0s, mana_cost_percentage: 20% current mana,
    // mana_pool_damage_pct: 9 / 10 / 11 / 12% (+1.5% L25R TalentSlot::of::<7>() -> 13.5%) of remaining mana as Pure!
    // Does NOT charge enemy Magic Stick; blocked by BKB (non-piercing Pure)!
    // Break OD with Silver Edge during exact mana/dmg checks so Essence Flux (30%) cannot randomly proc!
    let (mut s, [od, foe]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER).level(25),
        Seat::dire(HeroId::AXE)
            .east(140)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item(ItemId::MAGIC_STICK)
            .item(ItemId::SILVER_EDGE)
            .item("item_black_king_bar"),
    ])
    .passive()
    .build();

    // L25 OD INT = 30 + 24*4.2 = 130.8 (floor 130) -> max_mana = 75 + 130*12 = 1635!
    // Spend 20% (327) -> remaining 1308!
    // Pure dmg of 1308: R1 9%=117, R2 10%=130, R3 11%=143, R4 12%=156, L25R 13.5%=176!
    s.observe(od).max_mana.assert_eq(1635);

    for (cd_ms, exp_pure) in [(4500u64, 117i32), (3000, 130), (1500, 143), (0, 156)] {
        s.hero(od).learn(Ab::ARCANE_ORB, 1).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());

        // Break OD so Essence Flux cannot proc!
        s.hero(foe).use_item(ItemId::SILVER_EDGE).until_cast();
        s.wait_for_effect(foe, Ef::SILVER_EDGE_INVIS, 0.8.s());
        s.hero(foe).attack(od).until_hit_on(od);
        s.hero(foe).stop();
        s.observe(od).broken.assert_true();

        let m = s.checkpoint();
        s.hero(od).cast_on(Ab::ARCANE_ORB, foe).until_hit_on(foe);
        s.observe(od).mana.assert_in(Interval::data(
            "20% current mana spent (1635 -> ~1308)",
            1304..=1320,
        ));
        if cd_ms > 0 {
            s.observe(od)
                .ability(Ab::ARCANE_ORB)
                .cooldown
                .assert_in(Interval::data(
                    "Arcane Orb rank CD",
                    (cd_ms - 800).ms()..=cd_ms.ms(),
                ));
        } else {
            s.observe(od)
                .ability(Ab::ARCANE_ORB)
                .cooldown
                .assert_eq(0.ms());
        }
        s.observe_damage_since(m, foe)
            .by_ability(Ab::ARCANE_ORB)
            .assert_in(Interval::data(
                "Arcane Orb rank Pure damage",
                (exp_pure - 4)..=(exp_pure + 4),
            ));
        s.advance(5.2.s());
    }

    // Magic Stick still has 0 charges after 4 manual Arcane Orb casts!
    s.observe(foe)
        .item(ItemId::MAGIC_STICK)
        .charges
        .assert_eq(0);

    // L25R TalentSlot::of::<7>(): +1.5% (12% -> 13.5% of 1308 = ~176 Pure)!
    s.hero(od)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(foe).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(foe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(foe).attack(od).until_hit_on(od);
    s.hero(foe).stop();
    let m_l25 = s.checkpoint();
    s.hero(od).cast_on(Ab::ARCANE_ORB, foe).until_hit_on(foe);
    s.observe_damage_since(m_l25, foe)
        .by_ability(Ab::ARCANE_ORB)
        .assert_in(Interval::data(
            "L25R +1.5% Arcane Orb Pure dmg (~176)",
            172..=181,
        ));

    // BKB blocks Arcane Orb non-piercing Pure damage (0 Arcane Orb dmg while physical attack lands)!
    s.advance(5.2.s());
    s.hero(od).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    use_bkb(&mut s, foe);
    let m_bkb = s.checkpoint();
    s.hero(od).cast_on(Ab::ARCANE_ORB, foe);
    s.advance(0.9.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::ARCANE_ORB)
        .assert_eq(0);
}

#[test]
fn od_arcane_orb_dragon_lance_range_blind_miss_and_manta_illusion() {
    // 1. Dragon Lance extends manual Arcane Orb cast range (450 -> >520u without walking!).
    // 2. Tinker Laser 100% blind: missed Arcane Orb spends 20% mana and puts R1 4.5s CD while dealing 0 Pure dmg!
    // 3. Manta illusion attacks do NOT proc Arcane Orb!
    let (mut s, [od, tinker]) = TestServer::arena([
        Seat::rad(HeroId::OBSIDIAN_DESTROYER)
            .level(10)
            .learn(Ab::ARCANE_ORB, 1)
            .item(ItemId::DRAGON_LANCE)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::TINKER)
            .east(520)
            .level(7)
            .learn(Ab::LASER, 4)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();

    // 1. Cast manual Arcane Orb at 520u (> 450+48=498 bare) with Dragon Lance -> OD stays at ARENA_WEST and hits!
    let m1 = s.checkpoint();
    s.hero(od)
        .cast_on(Ab::ARCANE_ORB, tinker)
        .until_hit_on(tinker);
    s.observe(od).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m1, tinker)
        .by_ability(Ab::ARCANE_ORB)
        .assert_in(Interval::data(
            "L10 R1 Arcane Orb Pure dmg at 520u (~60..85)",
            55..=90,
        ));

    // 2. Tinker blinds OD with Laser -> missed Arcane Orb starts CD and deals 0 Pure dmg!
    s.advance(5.0.s());
    s.hero(tinker)
        .at(arena_east(400))
        .hold()
        .set_pools(100, 100);
    s.hero(od).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(tinker).cast_on(Ab::LASER, od).until_cast();
    s.advance(100.ms());
    let m_miss = s.checkpoint();
    s.hero(od).cast_on(Ab::ARCANE_ORB, tinker);
    s.advance(1.2.s());
    s.observe_damage_since(m_miss, tinker)
        .by_ability(Ab::ARCANE_ORB)
        .assert_eq(0);
    s.observe(od)
        .ability(Ab::ARCANE_ORB)
        .cooldown
        .assert_in(Interval::data(
            "Missed R1 Arcane Orb still triggers 4.5s CD",
            2.5.s()..=4.5.s(),
        ));

    // 3. Manta illusion with Arcane Orb autocast ON deals 0 Arcane Orb damage!
    s.advance(5.0.s());
    s.hero(od)
        .learn(Ab::ARCANE_ORB, 3)
        .toggle_auto(Ab::ARCANE_ORB)
        .use_item(ItemId::MANTA)
        .until_cast();
    s.advance(200.ms());
    let illu0 = s.illusion(od, 0);
    let illu1 = s.illusion(od, 1);
    s.unit(illu0).stop();
    s.unit(illu1).stop();
    s.advance(100.ms());
    let m_illu = s.checkpoint();
    s.unit(illu0).attack(tinker).until_hit_on(tinker);
    s.unit(illu0).stop();
    s.observe_damage_since(m_illu, tinker)
        .by_ability(Ab::ARCANE_ORB)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: Arcane Orb snapshots current-mana bonus damage at launch in dotaoss (151; live Dota 7029: 134 dynamic at impact after dropping Kaya mid-flight)"]
fn od_arcane_orb_recomputes_current_mana_and_amp_at_impact() {
    // Control: launching Arcane Orb R4 with Kaya (1575 max_mana -> 1260 rem -> 12% * 1.06 = ~160..161 Pure) matches in both engines!
    // Dropping Kaya mid-flight drops max_mana 1575 -> 1383 (current mana ~1106):
    // live Dota 7029 evaluates 12% of current mana dynamically at impact (134 Pure),
    // while dotaoss snapshots bonus_damage at launch (151 Pure)!
    let (mut s, [od, foe]) = od_passive_vs_axe(20, &[(Ab::ARCANE_ORB, 4)], 140);
    s.hero(od).item(ItemId::DRAGON_LANCE).item(ItemId::KAYA);
    s.hero(foe)
        .item(ItemId::HEART)
        .item(ItemId::HEART)
        .item(ItemId::SILVER_EDGE);
    s.advance(100.ms());
    s.observe(od).max_mana.assert_eq(1575);

    // Break OD so Essence Flux cannot proc, move Axe to 520u, launch Arcane Orb WITH Kaya -> ~160..161 Pure!
    s.hero(foe).use_item(ItemId::SILVER_EDGE).until_cast();
    s.wait_for_effect(foe, Ef::SILVER_EDGE_INVIS, 0.8.s());
    s.hero(foe).attack(od).until_hit_on(od);
    s.hero(foe).stop();
    s.hero(foe).at(arena_east(520)).hold();
    s.advance(100.ms());

    let m_ctrl = s.checkpoint();
    s.hero(od).cast_on(Ab::ARCANE_ORB, foe).until_hit_on(foe);
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::ARCANE_ORB)
        .assert_in(Interval::data(
            "Control: Arcane Orb R4 with Kaya (+6% -> ~160..161 Pure)",
            157..=164,
        ));

    // Refresh, re-launch at 520u, drop Kaya mid-flight -> live evaluates post-drop mana at impact (134), dotaoss uses launch snapshot (151)!
    s.hero(od).refresh_hero(true, true);
    s.hero(foe).set_pools(100, 100);
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(od).cast_on(Ab::ARCANE_ORB, foe);
    s.advance(0.55.s());
    s.hero(od)
        .drop_item(ItemId::KAYA, offset(ARENA_WEST, -60, 0));
    s.advance(0.75.s());
    s.observe(od).max_mana.assert_eq(1383);
    s.observe_damage_since(m, foe)
        .by_ability(Ab::ARCANE_ORB)
        .assert_in(Interval::data(
            "Arcane Orb after dropping Kaya mid-flight (live 134 vs dotaoss 151)",
            131..=138,
        ));
}
