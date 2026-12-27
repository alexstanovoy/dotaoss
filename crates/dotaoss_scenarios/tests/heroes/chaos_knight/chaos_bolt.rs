//! Section C: Q — Chaos Bolt (`chaos_knight_chaos_bolt`).

use dotaoss_scenarios::Build as _;
use std::time::Duration;

use dotaoss_proto::{AbilityId as Ab, HeroId, ItemId, TalentSlot, Team};
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, offset};

use super::{ck_passive_vs_pudge, pudge_l1_magic};

#[test]
fn chaos_bolt_rank_sweep_mana_cd_damage_and_stun_bounds() {
    // Ranks 1..4 (Dota 7.42a build 7029):
    // Mana = 110, CD = 13 / 12 / 11 / 10s, cast_point = 0.4s, cast_range = 600, speed = 900.
    // damage_min..max = 90..155 / 120..240 / 150..325 / 180..410 Magical.
    // stun_min..max = 1.25..1.75 / 1.5..2.25 / 1.75..2.75 / 2.0..3.25s.
    for (rank, cd_s, dmin, dmax, smin_ms, smax_ms) in [
        (1u8, 13u64, 90, 155, 1250u64, 1750u64),
        (2, 12, 120, 240, 1500, 2250),
        (3, 11, 150, 325, 1750, 2750),
        (4, 10, 180, 410, 2000, 3250),
    ] {
        let (mut s, [ck, pudge]) = ck_passive_vs_pudge(7, &[(Ab::CHAOS_BOLT, rank)], 450);
        s.hero(ck).set_vitals(None, Some(250));
        s.hero(pudge).item(ItemId::HEART);
        s.advance(100.ms());

        let m = s.checkpoint();
        s.hero(ck).cast_on(Ab::CHAOS_BOLT, pudge).until_cast();
        s.observe(ck).mana.assert_in(Interval::data(
            "110 mana cost + 0.4s cast-point regen",
            140..=142,
        ));
        s.observe(ck)
            .ability(Ab::CHAOS_BOLT)
            .cooldown
            .assert_in(Interval::data(
                "Chaos Bolt CD right after cast",
                Duration::from_secs(cd_s - 1)..=Duration::from_secs(cd_s),
            ));

        // Flight time at 450u / 900 speed = 0.5s: still in flight at 0.2s (0 dmg, not stunned).
        s.advance(0.2.s());
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::CHAOS_BOLT)
            .assert_eq(0);
        s.observe(pudge).stunned.assert_false();

        // Impact by 0.6s: Magical damage within exact [pudge_l1_magic(dmin), pudge_l1_magic(dmax)]
        // and target is stunned!
        s.advance(0.5.s());
        s.observe_damage_since(m, pudge)
            .by_ability(Ab::CHAOS_BOLT)
            .assert_in(Interval::data(
                "Chaos Bolt rank Magical damage range on L1 Pudge (27% MR)",
                (pudge_l1_magic(dmin) - 1)..=(pudge_l1_magic(dmax) + 1),
            ));
        s.observe(pudge).stunned.assert_true();

        // Still stunned before smin_ms (at smin_ms - 350ms after impact);
        // guaranteed NOT stunned after smax_ms + 300ms!
        s.advance(Duration::from_millis(smin_ms - 450));
        s.observe(pudge).stunned.assert_true();
        s.advance(Duration::from_millis(smax_ms - smin_ms + 750));
        s.observe(pudge).stunned.assert_false();
    }
}

#[test]
fn chaos_bolt_talents_l15r_cd_l20r_stun_and_kaya_spell_amp() {
    // 1. L15R TalentSlot::of::<3>() (-3s CD -> 7s at R4) + L20R TalentSlot::of::<5>() (+0.6s stun -> min 2.6s, max 3.85s)!
    let (mut s, [ck, pudge]) = ck_passive_vs_pudge(20, &[(Ab::CHAOS_BOLT, 4)], 450);
    s.hero(ck)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<5>());
    s.hero(pudge).item(ItemId::HEART);
    s.advance(100.ms());

    s.hero(ck).cast_on(Ab::CHAOS_BOLT, pudge).until_cast();
    s.observe(ck)
        .ability(Ab::CHAOS_BOLT)
        .cooldown
        .assert_in(Interval::data("L15R R4 Chaos Bolt CD = 7s", 6.s()..=7.s()));

    // Wait for impact (~0.5s), then advance 2.2s -> STILL stunned (guaranteed > 2.0s base min, proves +0.6s)!
    s.advance(0.6.s());
    s.observe(pudge).stunned.assert_true();
    s.advance(2.1.s()); // ~2.2s after impact < 2.6s L20R min!
    s.observe(pudge).stunned.assert_true();
    s.advance(2.0.s()); // ~4.2s > 3.85s L20R max!
    s.observe(pudge).stunned.assert_false();
}

#[test]
fn chaos_bolt_bkb_linkens_lotus_disjoint_dispel_status_resist_and_creep() {
    // 1. BKB: takes 40% MR-reduced Magical damage (`[180..410] * 0.73 * 0.40 = 52..120`), NOT stunned!
    let (mut s, [ck, pudge]) = ck_passive_vs_pudge(7, &[(Ab::CHAOS_BOLT, 4)], 450);
    s.hero(pudge)
        .item(ItemId::HEART)
        .item("item_black_king_bar");
    s.hero(pudge).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, pudge).until_cast();
    s.advance(0.7.s());
    s.observe_damage_since(m_bkb, pudge)
        .by_ability(Ab::CHAOS_BOLT)
        .assert_in(Interval::data(
            "Chaos Bolt BKB-reduced Magical damage",
            50..=123,
        ));
    s.observe(pudge).stunned.assert_false();

    // 2. Linken's Sphere blocks Chaos Bolt on impact (0 damage, no stun)!
    let (mut s2, [ck2, pudge2]) = ck_passive_vs_pudge(7, &[(Ab::CHAOS_BOLT, 4)], 450);
    s2.hero(pudge2)
        .item(ItemId::HEART)
        .item(ItemId::LINKENS_SPHERE);
    let m2 = s2.checkpoint();
    s2.hero(ck2).cast_on(Ab::CHAOS_BOLT, pudge2).until_cast();
    s2.advance(0.8.s());
    s2.observe_damage_since(m2, pudge2)
        .by_ability(Ab::CHAOS_BOLT)
        .assert_eq(0);
    s2.observe(pudge2).stunned.assert_false();

    // 3. Lotus Orb reflects Chaos Bolt back onto Chaos Knight!
    let (mut s3, [ck3, pudge3]) = ck_passive_vs_pudge(7, &[(Ab::CHAOS_BOLT, 4)], 450);
    s3.hero(ck3).item(ItemId::HEART);
    s3.hero(pudge3).item(ItemId::HEART).item("item_lotus_orb");
    s3.hero(pudge3)
        .use_item_on("item_lotus_orb", pudge3)
        .until_cast();
    let m3 = s3.checkpoint();
    s3.hero(ck3).cast_on(Ab::CHAOS_BOLT, pudge3).until_cast();
    s3.advance(1.5.s());
    s3.observe_damage_since(m3, pudge3)
        .by_ability(Ab::CHAOS_BOLT)
        .assert_in(Interval::data("Original Chaos Bolt hits Pudge", 130..=302));
    s3.observe_damage_since(m3, ck3)
        .by_ability(Ab::CHAOS_BOLT)
        .assert_in(Interval::data(
            "Lotus reflected Chaos Bolt hits CK",
            125..=302,
        ));

    // 4. Disjointable by Blink Dagger mid-flight -> 0 damage, no stun!
    let (mut s4, [ck4, pudge4]) = ck_passive_vs_pudge(7, &[(Ab::CHAOS_BOLT, 4)], 550);
    s4.hero(pudge4).item(ItemId::HEART).item("item_blink");
    let m4 = s4.checkpoint();
    s4.hero(ck4).cast_on(Ab::CHAOS_BOLT, pudge4).until_cast();
    s4.advance(0.15.s());
    s4.hero(pudge4)
        .use_item_on("item_blink", arena_east(1100))
        .until_cast();
    s4.advance(1.2.s());
    s4.observe_damage_since(m4, pudge4)
        .by_ability(Ab::CHAOS_BOLT)
        .assert_eq(0);
    s4.observe(pudge4).stunned.assert_false();

    // 5. Basic dispel does NOT remove stun; Strong dispel DOES remove stun; enemy lane creep is targetable!
    let (mut s5, [ck5, pudge5]) = ck_passive_vs_pudge(7, &[(Ab::CHAOS_BOLT, 4)], 450);
    s5.hero(pudge5).item(ItemId::HEART);
    let creep = s5.spawn_demo_melee_creep(ck5, Team::Dire, offset(ARENA_WEST, 0, 300));
    s5.hero(ck5).cast_on(Ab::CHAOS_BOLT, pudge5).until_cast();
    s5.advance(0.7.s());
    s5.observe(pudge5).stunned.assert_true();
    s5.hero(pudge5).dispel(false, false);
    s5.advance(100.ms());
    s5.observe(pudge5).stunned.assert_true();
    s5.hero(pudge5).dispel(true, false);
    s5.advance(100.ms());
    s5.observe(pudge5).stunned.assert_false();

    let mc = s5.checkpoint();
    s5.hero(ck5)
        .refresh_hero(true, true)
        .cast_on(Ab::CHAOS_BOLT, creep)
        .until_cast();
    s5.advance(0.6.s());
    s5.observe_damage_since(mc, creep)
        .by_ability(Ab::CHAOS_BOLT)
        .assert_in(Interval::data(
            "Chaos Bolt Magical damage on melee creep (0% MR)",
            179..=412,
        ));
}

#[test]
fn chaos_bolt_shard_illusion_full_damage_25pct_potency_and_duration() {
    // Aghanim's Shard: on Chaos Bolt impact, spawns 1 illusion lasting 6.0s
    // with 100% outgoing damage (even at R1 Phantasm!) and 25% item potency (Diffusal burns 10 mana vs 40).
    let (mut s, [ck, pudge]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(11)
            .skills(&[(Ab::CHAOS_BOLT, 4), (Ab::PHANTASM, 1)])
            .shard()
            .item(ItemId::DIFFUSAL_BLADE)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::HEART)
            .item("item_point_booster")
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, pudge).until_cast();
    s.advance(0.6.s());
    let illu = s.illusion(ck, 0);
    s.unit(illu).hold();
    s.observe(illu).alive.assert_true();

    // Measure 1 attack from Shard illusion:
    // - 100% outgoing damage (L11 CK base ~92..102 + 10 Diffusal mana-burn physical) vs L1 Pudge (~2.17 armor, keep ~0.88)
    //   -> ~85..105 physical damage (would be ~55..65 if it used R1 Phantasm 60% outgoing!).
    // - 25% item potency: Diffusal Blade burns 10 mana (not 40)!
    s.hero(pudge).set_vitals(None, Some(200));
    s.advance(100.ms());
    let m = s.checkpoint();
    s.unit(illu).attack(pudge).until_hit_on(pudge);
    s.unit(illu).hold();
    s.advance(100.ms());
    s.observe_damage_since(m, pudge).assert_in(Interval::data(
        "Shard illusion 100% outgoing attack damage",
        75..=118,
    ));
    s.observe(pudge).mana.assert_in(Interval::data(
        "200 - 10 Shard 25% Diffusal burn + regen",
        188..=193,
    ));

    // Expires after 6.0s total lifetime!
    s.advance(6.s());
    s.observe(illu).alive.assert_false();
}

#[test]
fn chaos_bolt_shard_illusion_instant_killed_by_hex() {
    // Control: Shard illusion spawns alive and survives normal physical attack from Lion.
    // Live Dota 7029: Chaos Knight's deprecated Phantasmagoria facet was removed; Shard illusions are
    // regular illusions and Lion Hex instant-kills them (alive == false).
    let (mut s, [ck, lion]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(18)
            .skills(&[(Ab::CHAOS_BOLT, 4), (Ab::PHANTASM, 3)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(400)
            .level(7)
            .learn(Ab::HEX, 4)
            .item(ItemId::HEART)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, lion).until_cast();
    s.advance(0.6.s());
    let illu = s.illusion(ck, 0);
    s.unit(illu).hold();
    s.observe(illu).alive.assert_true();

    s.hero(lion).dispel(true, false);
    s.advance(100.ms());
    s.hero(lion).attack(illu).until_hit_on(illu);
    s.hero(lion).hold();
    s.observe(illu).alive.assert_true();

    s.hero(lion).cast_on(Ab::HEX, illu).until_cast();
    s.advance(100.ms());
    s.observe(illu).alive.assert_false();
}

#[test]
fn chaos_bolt_shard_illusion_instant_killed_by_dagon() {
    // Control: Shard illusion spawns alive and survives normal physical attack from Pudge.
    // Live Dota 7029: Dagon 1 instant-kills the regular Shard illusion (alive == false).
    let (mut s, [ck, pudge]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(18)
            .skills(&[(Ab::CHAOS_BOLT, 4), (Ab::PHANTASM, 3)])
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::HEART)
            .item(ItemId::DAGON)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, pudge).until_cast();
    s.advance(0.6.s());
    let illu = s.illusion(ck, 0);
    s.unit(illu).hold();
    s.observe(illu).alive.assert_true();

    s.hero(pudge).dispel(true, false);
    s.advance(100.ms());
    s.hero(pudge).attack(illu).until_hit_on(illu);
    s.hero(pudge).hold();
    s.observe(illu).alive.assert_true();

    s.hero(pudge).use_item_on(ItemId::DAGON, illu).until_cast();
    s.advance(100.ms());
    s.observe(illu).alive.assert_false();
}

#[test]
fn chaos_bolt_shard_spawns_illusion_on_mid_flight_bkb_target() {
    // Live Dota 7.42a (`build 7029`) and dotaoss: when Aghanim's Shard Chaos Bolt hits an enemy
    // that activated BKB mid-flight, both engines deal BKB-reduced Magical damage AND spawn the
    // Shard illusion which attacks the BKB enemy.
    let (mut s, [ck, ctrl_foe, bkb_foe]) = TestServer::arena([
        Seat::rad(HeroId::CHAOS_KNIGHT)
            .level(18)
            .skills(&[(Ab::CHAOS_BOLT, 4), (Ab::PHANTASM, 3)])
            .shard(),
        Seat::dire(HeroId::AXE)
            .east(450)
            .level(10)
            .item(ItemId::HEART),
        Seat::dire(HeroId::AXE)
            .offset(450, 350)
            .level(10)
            .items(["item_black_king_bar", "item_heart"]),
    ])
    .passive()
    .build();
    s.advance(100.ms());

    // First: cast Shard Chaos Bolt at bkb_foe; bkb_foe pops BKB mid-flight (~150ms after cast).
    let m_bkb = s.checkpoint();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, bkb_foe).until_cast();
    s.advance(150.ms());
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.advance(2.5.s());

    s.observe_damage_since(m_bkb, bkb_foe)
        .by_ability(Ab::CHAOS_BOLT)
        .assert_in(Interval::data(
            "Chaos Bolt lands on BKB Axe for BKB-reduced Magical damage",
            45..=140,
        ));
    s.observe_damage_since(m_bkb, bkb_foe)
        .by_attack()
        .assert_in(Interval::data(
            "Shard illusion spawns on mid-flight BKB target and attacks Axe",
            100..=350,
        ));

    // Control: non-BKB ctrl_foe also spawns a Shard illusion that attacks it.
    s.hero(ck).refresh_hero(true, true);
    s.advance(100.ms());
    let m_ctrl = s.checkpoint();
    s.hero(ck).cast_on(Ab::CHAOS_BOLT, ctrl_foe).until_cast();
    s.advance(2.5.s());
    s.observe_damage_since(m_ctrl, ctrl_foe)
        .by_attack()
        .assert_in(Interval::data(
            "Non-BKB Shard Chaos Bolt spawns an illusion that attacks Axe",
            100..=1200,
        ));
}
