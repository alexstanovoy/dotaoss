//! Comprehensive Dota 7.42a (`build 7029`) parity tests for Brawny (`item_enhancement_brawny`, Tiers 1–3).

mod legacy_non_vscript;

use dotaoss_proto::{ControlKind, HeroId, Target};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, item};

#[test]
fn enhancement_brawny_scales_across_all_three_tiers_hp_regen_lifesteal_and_illusion() {
    // Brawny (`item_enhancement_brawny`, MaxLevel 3, Tiers 1 / 2 / 3):
    //   L1 (T1): +110 HP, +0 HP/s, +0% lifesteal  -> Lion L1 (560 HP, 2.3/s): max_hp = 670, regen = 2.3/s.
    //   L2 (T2): +170 HP, +4 HP/s, +0% lifesteal  -> Lion L1: max_hp = 730, regen = 6.3/s (+31.5 over 5s).
    //   L3 (T3): +230 HP, +8 HP/s, +16% lifesteal -> Lion L1: max_hp = 790, regen = 10.3/s (+51.5 over 5s).
    // Note: match artifact tier (T1 polliwog, T2 psychic_headband, T3 dandelion_amulet) so VScript
    // equips Brawny at exact level 1 / 2 / 3!
    let (mut s, [t1_lion, t2_lion, t3_lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).at(ARENA_WEST).neutral(
            1,
            "item_polliwog_charm",
            Some(item("item_enhancement_brawny")),
        ),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(150)
            .item("item_rapier")
            .neutral(
                2,
                "item_psychic_headband",
                Some(item("item_enhancement_brawny")),
            ),
        Seat::rad(HeroId::LION)
            .level(1)
            .east(300)
            .item("item_rapier")
            .neutral(
                3,
                "item_dandelion_amulet",
                Some(item("item_enhancement_brawny")),
            ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(550)
            .item("item_heart")
            .item("item_heart"),
    ])
    .passive()
    .build();

    // 1. Exact HP bonuses at L1 (+110 -> 670), L2 (+170 -> 730), L3 (+230 -> 790).
    s.observe(t1_lion).max_hp.assert_eq(670);
    s.observe(t2_lion).max_hp.assert_eq(730);
    s.observe(t3_lion).max_hp.assert_eq(790);

    // 2. Exact HP regen over 5.0s from 200 HP:
    //    L1: 2.3/s * 5 = +11.5 (211..213)
    //    L2: 6.3/s * 5 = +31.5 (231..233)
    //    L3: 10.3/s * 5 = +51.5 (251..253)
    s.set_hp(t1_lion, 200);
    s.set_hp(t2_lion, 200);
    s.set_hp(t3_lion, 200);
    s.advance(5.s());
    s.observe(t1_lion).hp.assert_in(Interval::data(
        "Brawny L1 regen (+0): 2.3*5 from 200 = 211.5",
        210..=213,
    ));
    s.observe(t2_lion).hp.assert_in(Interval::data(
        "Brawny L2 regen (+4): 6.3*5 from 200 = 231.5",
        230..=233,
    ));
    s.observe(t3_lion).hp.assert_in(Interval::data(
        "Brawny L3 regen (+8): 10.3*5 from 200 = 251.5",
        250..=253,
    ));

    // 3. Lifesteal check with Rapier (+350 dmg -> Lion 398..404 dmg at 3 armor 0.8475 = 337..342 dmg):
    //    L2 has 0% lifesteal (HP stays ~300..305 after 1 hit!).
    //    L3 has 16% lifesteal -> heals 337..342 * 0.16 = 54..55 HP (300 -> 354..364)!
    //    Break does NOT disable Brawny L3 lifesteal!
    s.set_hp(t2_lion, 300);
    s.hero(t2_lion).attack(foe).until_hit_on(foe);
    s.hero(t2_lion).hold();
    s.observe(t2_lion).hp.assert_in(Interval::data(
        "Brawny L2 has 0% lifesteal (stays ~300..306 from regen only)",
        300..=308,
    ));

    s.hero(t3_lion)
        .control(Target::None, ControlKind::Break, 3.s());
    s.set_hp(t3_lion, 300);
    s.hero(t3_lion).attack(foe).until_hit_on(foe);
    s.hero(t3_lion).hold();
    s.observe(t3_lion).hp.assert_in(Interval::data(
        "Brawny L3 16% lifesteal on ~340 Rapier hit heals ~54 HP (300 -> 354..366)",
        353..=368,
    ));

    // 4. Manta illusion inherits Brawny L3 flat +230 HP: Lion (560) + Brawny L3 (230) + Manta (200) = 990 HP!
    s.hero(t3_lion).item("item_manta");
    s.advance(100.ms());
    s.hero(t3_lion).use_item("item_manta").until_cast();
    s.advance(300.ms());
    let ill = s.illusion(t3_lion, 0);
    s.observe(ill).max_hp.assert_eq(990);
}

#[test]
fn enhancement_brawny_tier3_lifesteal_vs_creeps() {
    use dotaoss_proto::Team;
    use dotaoss_testkit::arena_east;

    let (mut s, [lion, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(1)
            .at(ARENA_WEST)
            .item("item_rapier")
            .neutral(
                3,
                "item_dandelion_amulet",
                Some(item("item_enhancement_brawny")),
            ),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();

    let creep = s.spawn_demo_melee_creep(lion, Team::Dire, arena_east(250));
    s.advance(100.ms());
    s.set_hp(lion, 300);
    s.hero(lion).attack(creep).until_hit_on(creep);
    s.hero(lion).hold();
    // Lion + Rapier (~400 dmg) vs Dire melee creep (2 armor -> 0.8929 -> ~357 dmg):
    // 16% * 60% creep factor = 9.6% -> ~34 HP + ~10 regen = ~344 HP (vs 40% factor = ~23 HP -> ~333 HP; vs 100% = ~57 HP -> ~367 HP).
    s.observe(lion).hp.assert_in(Interval::data(
        "Brawny L3 creep lifesteal (60% creep factor -> ~34 HP + ~10 regen = 340..352)",
        336..=355,
    ));
}
