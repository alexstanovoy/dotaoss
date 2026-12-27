//! Enchantress Q — Impetus (`enchantress_impetus`, build 7029).

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot, Team, TickRate};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::ench_vs;

#[test]
fn enchantress_impetus_rank_sweep_mana_cd_distance_pct_and_l25_talent() {
    // Build 7029: mana 40/45/50/55, CD 6/4/2/0s, distance_damage_pct 5/10/15/20% Pure,
    // L25R talent (TalentSlot::of::<7>()) +6.5% -> 26.5%. At 500u: 25/50/75/100 -> 132 Pure.
    let (mut s, [e, foe]) = ench_vs(HeroId::LION, 500, 25, &[]);
    s.hero(foe).level(15).item(ItemId::HEART);
    s.observe(e).max_mana.assert_eq(1491);

    let expected: [(i32, u64, i32); 4] = [
        (40, 6_000, 25),
        (45, 4_000, 50),
        (50, 2_000, 75),
        (55, 0, 100),
    ];
    for (mana, cd_ms, pure_dmg) in expected {
        s.hero(e).learn(Ab::IMPETUS, 1).refresh_hero(true, true);
        let m = s.checkpoint();
        s.hero(e).cast_on(Ab::IMPETUS, foe).until_cast();
        s.observe(e).mana.assert_in(Interval::data(
            "Impetus mana cost + 0.3s windup regen",
            (1491 - mana)..=(1491 - mana + 2),
        ));
        if cd_ms == 0 {
            s.observe(e).ability(Ab::IMPETUS).cooldown.assert_eq(0.s());
        } else {
            s.observe(e)
                .ability(Ab::IMPETUS)
                .cooldown
                .assert_tick_deadline(
                    std::time::Duration::from_millis(cd_ms),
                    TickRate::DOTA,
                    "Impetus rank cooldown",
                );
        }
        s.wait_for_damage_on(e, foe, 1.5.s());
        s.hero(e).stop();
        s.observe_damage_since(m, foe)
            .by_ability(Ab::IMPETUS)
            .assert_eq(pure_dmg);
    }

    // L25R (+6.5% -> 26.5% of 500u = 132.5 -> 132 Pure).
    s.hero(e)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(e).cast_on(Ab::IMPETUS, foe).until_cast();
    s.wait_for_damage_on(e, foe, 1.5.s());
    s.hero(e).stop();
    s.observe_damage_since(m_tal, foe)
        .by_ability(Ab::IMPETUS)
        .assert_eq(132);
}

#[test]
fn enchantress_impetus_distance_measured_at_impact_and_1750_cap() {
    let (mut s, [e, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .east(800)
            .level(10)
            .skills(&[(Ab::IMPETUS, 4)])
            .items(["item_blink", "item_dragon_lance"])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(1300)
            .level(15)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let m1 = s.checkpoint();
    s.hero(e).cast_on(Ab::IMPETUS, foe).until_cast();
    s.hero(e)
        .use_item_on("item_blink", arena_east(-200))
        .until_cast();
    s.wait_for_damage_on(e, foe, 1.5.s());
    s.hero(e).stop();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::IMPETUS)
        .assert_eq(300);

    s.hero(e)
        .at(arena_east(800))
        .refresh_hero(true, true)
        .hold();
    s.hero(foe).at(arena_east(1500)).hold();
    let m2 = s.checkpoint();
    s.hero(e).cast_on(Ab::IMPETUS, foe).until_cast();
    s.hero(e)
        .use_item_on("item_blink", arena_east(-400))
        .until_cast();
    s.wait_for_damage_on(e, foe, 1.5.s());
    s.hero(e).stop();
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::IMPETUS)
        .assert_eq(350);
}

#[test]
fn enchantress_impetus_manual_windup_cancel_miss_and_autocast_silence() {
    let (mut s, [e, foe]) = TestServer::arena([
        Seat::rad(HeroId::ENCHANTRESS)
            .level(10)
            .skills(&[(Ab::IMPETUS, 1)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::TINKER)
            .east(500)
            .level(10)
            .skills(&[(Ab::LASER, 4)])
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.observe(e).max_mana.assert_eq(771);

    // 1. Manual Impetus cancelled mid-windup pays 0 mana and 0 CD.
    s.hero(e).cast_on(Ab::IMPETUS, foe);
    s.advance(100.ms());
    s.hero(e).stop();
    s.advance(100.ms());
    s.observe(e).mana.assert_eq(771);
    s.observe(e).ability(Ab::IMPETUS).cooldown.assert_eq(0.s());

    // 2. Under 100% blind (Tinker Laser), manual Impetus pays mana & CD on release, deals 0 damage on miss.
    s.hero(foe).cast_on(Ab::LASER, e).until_cast();
    let m_miss = s.checkpoint();
    s.hero(e).cast_on(Ab::IMPETUS, foe).until_cast();
    s.hero(e).stop();
    s.observe(e).mana.assert_in(Interval::data(
        "Impetus R1 mana cost (40) + tiny regen",
        731..=733,
    ));
    s.observe(e)
        .ability(Ab::IMPETUS)
        .cooldown
        .assert_in(Interval::data("6 s from the shot", 5.9.s()..=6.s()));
    s.advance(1.s());
    s.observe_damage_since(m_miss, foe)
        .by_ability(Ab::IMPETUS)
        .assert_eq(0);
    s.observe_damage_since(m_miss, foe).by_attack().assert_eq(0);

    // 3. Autocast fires Impetus on normal attack; when Silenced, normal attack lands with 0 Impetus.
    s.advance(5.5.s());
    s.hero(e)
        .learn(Ab::IMPETUS, 3)
        .refresh_hero(true, true)
        .toggle_auto(Ab::IMPETUS);
    s.observe(e).ability(Ab::IMPETUS).on.assert_true();

    let m_auto = s.checkpoint();
    s.hero(e).attack(foe).until_hit_on(foe);
    s.hero(e).stop();
    s.observe_damage_since(m_auto, foe)
        .by_ability(Ab::IMPETUS)
        .assert_eq(100);

    s.hero(foe)
        .item("item_orchid")
        .use_item_on("item_orchid", e)
        .until_cast();
    s.observe(e).silenced.assert_true();
    let m_sil = s.checkpoint();
    s.hero(e).attack(foe).until_hit_on(foe);
    s.hero(e).stop();
    s.observe_damage_since(m_sil, foe)
        .by_ability(Ab::IMPETUS)
        .assert_eq(0);
    s.observe_damage_since(m_sil, foe)
        .by_attack()
        .assert_in(Interval::data(
            "one hit of 79..=89 through 6.9 armor",
            55..=63,
        ));
}

#[test]
fn enchantress_impetus_bkb_blocks_pure_damage() {
    let (mut s, [e, foe]) = ench_vs(HeroId::LION, 500, 10, &[(Ab::IMPETUS, 4)]);
    s.hero(foe)
        .level(15)
        .item(ItemId::HEART)
        .item("item_black_king_bar");

    let m_ctrl = s.checkpoint();
    s.hero(e).cast_on(Ab::IMPETUS, foe).until_cast();
    s.wait_for_damage_on(e, foe, 1.5.s());
    s.hero(e).stop();
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::IMPETUS)
        .assert_eq(100);

    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(e).cast_on(Ab::IMPETUS, foe).until_cast();
    s.wait_for_damage_on(e, foe, 1.5.s());
    s.hero(e).stop();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::IMPETUS)
        .assert_eq(0);
    s.observe_damage_since(m_bkb, foe)
        .by_attack()
        .assert_in(Interval::data(
            "one hit of 79..=89 through 7 armor",
            55..=63,
        ));
}

#[test]
fn enchantress_impetus_spell_amp_disjoint_and_creeps() {
    // 1. Blink Dagger disjoints Impetus projectile (run first before foe takes hero damage lock!).
    // 2. Kaya (+6% spell amp in 7.42a) amplifies R4 Impetus at 500u: 100 * 1.06 = 106 Pure.
    // 3. Impetus works on enemy lane creeps (500u -> 106 Pure with Kaya).
    let (mut s, [e, foe]) = ench_vs(HeroId::LION, 500, 10, &[(Ab::IMPETUS, 4)]);
    s.hero(e).item("item_kaya");
    s.hero(foe).level(15).item(ItemId::HEART).item("item_blink");

    // Blink disjoint first (no prior damage -> Blink Dagger is 100% ready!).
    let m_dis = s.checkpoint();
    s.hero(e).cast_on(Ab::IMPETUS, foe).until_cast();
    s.hero(e).stop();
    s.hero(foe)
        .use_item_on("item_blink", arena_east(1200))
        .until_cast();
    s.advance(1.5.s());
    s.observe_damage_since(m_dis, foe)
        .by_ability(Ab::IMPETUS)
        .assert_eq(0);
    s.observe_damage_since(m_dis, foe).by_attack().assert_eq(0);

    // Move Lion back to 500u: Kaya (+6%) deals 106 Pure.
    s.hero(foe).at(arena_east(500)).hold();
    let m1 = s.checkpoint();
    s.hero(e).cast_on(Ab::IMPETUS, foe).until_cast();
    s.wait_for_damage_on(e, foe, 1.5.s());
    s.hero(e).stop();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::IMPETUS)
        .assert_eq(106);

    // Enemy lane creep at 500u takes 106 Pure Impetus damage.
    let creep = s.spawn_demo_melee_creep(e, Team::Dire, offset(arena_east(500), 0, 120));
    s.unit(creep).hold();
    s.hero(foe).at(arena_east(900)).hold();
    s.unit(creep).at(arena_east(500)).hold();
    let m3 = s.checkpoint();
    s.hero(e).cast_on(Ab::IMPETUS, creep).until_cast();
    s.hero(e).stop();
    s.advance(1.s());
    s.observe_damage_since(m3, creep)
        .by_ability(Ab::IMPETUS)
        .assert_eq(106);
}

#[test]
fn enchantress_impetus_doubles_only_against_illusions() {
    // R4 Impetus at 500u: 100 Pure vs real Terrorblade; Conjure Image spawns strictly 1 illusion
    // (250% incoming damage in 7.42a) -> 100 * 2 (Impetus illusion mult) * 2.5 = 500 Pure!
    let (mut s, [e, tb]) = ench_vs(HeroId::TERRORBLADE, 500, 10, &[(Ab::IMPETUS, 4)]);
    s.hero(tb)
        .level(15)
        .learn(Ab::CONJURE_IMAGE, 1)
        .item(ItemId::HEART);

    let m_hero = s.checkpoint();
    s.hero(e).cast_on(Ab::IMPETUS, tb).until_cast();
    s.wait_for_damage_on(e, tb, 1.5.s());
    s.hero(e).stop();
    s.observe_damage_since(m_hero, tb)
        .by_ability(Ab::IMPETUS)
        .assert_eq(100);

    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(tb, 0);
    s.hero(tb).at(offset(arena_east(500), 0, 200)).hold();
    s.unit(ill).root_self(5.s()).hold().at(arena_east(500));
    s.advance(100.ms());
    s.observe(e).pos.assert_eq(dotaoss_testkit::ARENA_WEST);
    s.observe(ill).pos.assert_eq(arena_east(500));
    let m_ill = s.checkpoint();
    s.hero(e).cast_on(Ab::IMPETUS, ill).until_cast();
    s.hero(e).stop();
    s.advance(1.s());
    s.observe_damage_since(m_ill, ill)
        .by_ability(Ab::IMPETUS)
        .assert_eq(500);
}
