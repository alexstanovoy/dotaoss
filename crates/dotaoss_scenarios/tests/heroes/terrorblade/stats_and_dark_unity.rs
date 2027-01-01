//! Base stats (L1–L30), fractional INT growth (1.6/lvl), L20L +10 All Stats talent,
//! and Dark Unity innate (+60% illusion outgoing damage inside 1200u, +75 Gleipnir,
//! 0.5s linger, Manta illusions, and Break) for Terrorblade.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Interval, Seat, TestServer, arena_east, arena_offset};

use super::{fx, tb_passive_vs_pudge};

#[test]
fn terrorblade_l1_to_l30_base_stats_growth_l20l_all_stats_and_dark_unity_innate() {
    // KV 7029 `npc_dota_hero_terrorblade`:
    //   AGI primary: STR 18 + 2.0/lvl, AGI 23 + 4.0/lvl, INT 19 + 1.6/lvl
    //   ArmorPhysical 6 (L1 = 6 + 23/6 = 9.8333), AttackDamage 26..32 (avg 29 + AGI -> L1 52)
    //   MS 315, AttackRange 150, HP = 200 + 20*floor(STR), MP = 75 + 12*floor(INT)
    let (mut s, [tb, _pudge]) = tb_passive_vs_pudge(1, &[], 1200);
    s.advance(100.ms());

    // L1: HP 560, MP 303, armor 9.8333, dmg 52, MS 315, Dark Unity level 1.
    s.observe(tb).max_hp.assert_eq(560);
    s.observe(tb).max_mana.assert_eq(303);
    s.observe(tb).armor.assert_in(Interval::data(
        "L1 Terrorblade armor = 6 + 23/6 = 9.8333",
        Fixed::from_ratio(983, 100)..=Fixed::from_ratio(984, 100),
    ));
    s.observe(tb).attack_damage.assert_eq(52);
    s.observe(tb).move_speed.assert_eq(fx(315));
    s.observe(tb).ability(Ab::DARK_UNITY).level.assert_eq(1);

    // L10: STR 36.0 -> HP 920, AGI 59.0 -> arm 15.8333 & dmg 88, INT 33.4 -> MP 471.
    s.hero(tb).level(10);
    s.advance(100.ms());
    s.observe(tb).max_hp.assert_eq(920);
    s.observe(tb).max_mana.assert_eq(471);
    s.observe(tb).armor.assert_in(Interval::data(
        "L10 Terrorblade armor = 6 + 59/6 = 15.8333",
        Fixed::from_ratio(1583, 100)..=Fixed::from_ratio(1584, 100),
    ));
    s.observe(tb).attack_damage.assert_eq(88);

    // L20 + L20L (`special_bonus_all_stats_10`, +10 all stats):
    // STR 56+10=66 -> HP 1520, AGI 99+10=109 -> dmg 138, INT 49.4+10=59.4 -> MP 783!
    s.hero(tb).level(20).talent("special_bonus_all_stats_10");
    s.advance(100.ms());
    s.observe(tb).max_hp.assert_eq(1520);
    s.observe(tb).max_mana.assert_eq(783);
    s.observe(tb).attack_damage.assert_eq(138);

    // L30 (with L20L +10 + standard +2 all stats per bonus attr level? No: cheat level(30) adds no
    // attribute bonus skill points unless learned -> bare STR 76+10=86 -> HP 1920, AGI 139+10=149 -> dmg 178,
    // INT 65.4+10=75.4 -> MP 975!).
    s.hero(tb).level(30);
    s.advance(100.ms());
    s.observe(tb).max_hp.assert_eq(1920);
    s.observe(tb).max_mana.assert_eq(975);
    s.observe(tb).attack_damage.assert_eq(178);
}

#[test]
fn terrorblade_fractional_int_growth_l6_l11_l21_probe() {
    // INT 19 + 1.6/lvl hits exact integers at L6 (27.0 -> MP 399), L11 (35.0 -> MP 495),
    // L21 (51.0 -> MP 687), L26 (59.0 -> MP 783): probe Q16.16 truncation vs live Dota 7029!
    let (mut s, [tb, _pudge]) = tb_passive_vs_pudge(6, &[], 1200);
    s.advance(100.ms());
    s.observe(tb)
        .max_mana
        .assert_in(Interval::data("L6 exact max_mana 399", 399..=399));

    s.hero(tb).level(11);
    s.advance(100.ms());
    s.observe(tb)
        .max_mana
        .assert_in(Interval::data("L11 exact max_mana 495", 495..=495));

    s.hero(tb).level(21);
    s.advance(100.ms());
    s.observe(tb)
        .max_mana
        .assert_in(Interval::data("L21 exact max_mana 687", 687..=687));
}

#[test]
fn dark_unity_conjure_manta_distance_gleipnir_linger_and_break() {
    // KV 7029 `terrorblade_dark_unity`:
    //   radius: 1200 (+75 Gleipnir -> 1275), inside_radius_bonus_damage_pct: +60%, outside: 0%,
    //   0.5s aura linger, Breakable!
    // Uses ranged Lion (zero innate melee damage block!) at east(1050) and TB at east(870) / east(-300)
    // (all coordinates inside [-300, +1050], tree-free!).
    let (mut s, [tb, lion]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .east(870)
            .level(10)
            .learn(Ab::CONJURE_IMAGE, 4)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::LION)
            .east(1050)
            .item(ItemId::HEART)
            .item(ItemId::HEART),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // Conjure Image right next to TB (inside 1200u): has DARK_UNITY!
    // L10 TB + Manta (+26 AGI): base avg dmg = 29 + 59 + 26 = 114 (111..117).
    // L1 Lion armor = 15/6 = 2.5 -> mult = 1 - 0.15/1.15 = 0.8696.
    // R4 Conjure Image = 40% outgoing:
    //   - Inside 1200u (+60% Dark Unity): 114 * 0.40 * 1.60 * 0.8696 = 63.4 (~61..67) OR additive (100% -> ~99)?
    //   - Outside 1200u (0% Dark Unity): 114 * 0.40 * 0.8696 = 39.6 (~37..43)!
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(tb, 0);
    s.unit(ill).at(arena_east(950)).hold();
    s.advance(100.ms());
    s.observe_unit(ill).has_effect(Ef::DARK_UNITY).assert_true();

    // Attack ranged Lion once while inside 1200u (with Dark Unity):
    let m_near = s.checkpoint();
    s.unit(ill).attack(lion).until_hit_on(lion);
    s.unit(ill).stop();
    s.observe_damage_since(m_near, lion)
        .by_attack()
        .assert_in(Interval::data(
            "R4 Conjure Image inside Dark Unity hits ranged L1 Lion (~63)",
            58..=69,
        ));

    // Move TB to east(-350) -> exact 1300u (> 1200u)!
    // Wait 0.8s (> 0.5s linger) -> Dark Unity inactive: hit damage drops from ~63 to ~40!
    // (Note: on live Dota 7029, `modifier_terrorblade_dark_unity` stays present passively on
    // illusions while its bonus drops to 0%, so assert the actual attack damage dealt!)
    s.unit(ill).at(arena_east(950)).hold();
    s.hero(tb).at(arena_east(-350)).hold();
    s.advance(0.8.s());
    let m_far = s.checkpoint();
    s.unit(ill).attack(lion).until_hit_on(lion);
    s.unit(ill).stop();
    s.observe_damage_since(m_far, lion)
        .by_attack()
        .assert_in(Interval::data(
            "R4 Conjure Image outside Dark Unity hits ranged L1 Lion (~40)",
            36..=44,
        ));

    // Gleipnir widening check at exact 1240u: ill at east(950), TB at east(-290) -> dist = 1240u!
    s.unit(ill).at(arena_east(950)).hold();
    s.hero(tb).at(arena_east(-290)).hold();
    s.advance(0.8.s());
    let m_1240_bare = s.checkpoint();
    s.unit(ill).attack(lion).until_hit_on(lion);
    s.unit(ill).stop();
    s.observe_damage_since(m_1240_bare, lion)
        .by_attack()
        .assert_in(Interval::data(
            "R4 Conjure Image at 1240u bare has no Dark Unity (~40)",
            36..=44,
        ));

    s.unit(ill).at(arena_east(950)).hold();
    s.hero(tb).item("item_gungir");
    s.advance(0.4.s());
    let m_1240_gl = s.checkpoint();
    s.unit(ill).attack(lion).until_hit_on(lion);
    s.unit(ill).stop();
    s.observe_damage_since(m_1240_gl, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Gleipnir widens Dark Unity to 1275u -> 1240u hits for ~63",
            58..=69,
        ));

    // Break on TB suspends Dark Unity even right next to TB (hit damage drops ~63 -> ~40)!
    s.unit(ill).at(arena_east(950)).hold();
    s.hero(tb).at(arena_east(850)).hold();
    s.advance(0.3.s());
    s.break_passives(tb, 2.5.s());
    s.advance(0.8.s());
    s.observe(tb).broken.assert_true();
    let m_brk = s.checkpoint();
    s.unit(ill).attack(lion).until_hit_on(lion);
    s.unit(ill).stop();
    s.observe_damage_since(m_brk, lion)
        .by_attack()
        .assert_in(Interval::data(
            "Break suspends Dark Unity -> nearby Conjure Image hits for ~40",
            36..=44,
        ));

    // Wait out Break, cast Manta -> Manta illusion ALSO receives Dark Unity inside 1200u!
    s.advance(2.0.s());
    s.observe(tb).broken.assert_false();
    s.hero(tb).use_item(ItemId::MANTA).until_cast();
    s.advance(0.3.s());
    let manta_ill = s.illusion(tb, 1);
    s.unit(manta_ill).hold();
    s.observe_unit(manta_ill)
        .has_effect(Ef::DARK_UNITY)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: Dark Unity lingers half a second on an illusion that left its reach"]
fn dark_unity_leaves_an_illusion_as_soon_as_it_is_out_of_reach() {
    let (mut s, [terrorblade, lion]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(18)
            .learn(Ab::CONJURE_IMAGE, 4),
        Seat::dire(HeroId::LION)
            .east(-200)
            .level(25)
            .items([ItemId::HEART, ItemId::HEART]),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(terrorblade).cast(Ab::CONJURE_IMAGE).until_cast();
    s.advance(200.ms());
    let image = s.illusion(terrorblade, 0);
    s.unit(image).at(arena_offset(-200, 120)).hold();
    s.advance(500.ms());
    let near = s.checkpoint();
    s.unit(image).attack(lion).until_hit_on(lion);
    s.unit(image).hold();
    // Control: beside him it strikes 60 % harder.
    s.observe_damage_since(near, lion)
        .total()
        .assert_in(Interval::data(
            "40 % of 117..=123 * 1.6 through 8.5 armor",
            46..=53,
        ));
    s.advance(1.s());
    s.hero(terrorblade).at(arena_east(1400)).hold();
    let away = s.checkpoint();
    s.unit(image).attack(lion).until_hit_on(lion);
    s.observe_damage_since(away, lion)
        .total()
        .assert_in(Interval::data(
            "40 % of 117..=123 through 8.5 armor",
            28..=33,
        ));
}
