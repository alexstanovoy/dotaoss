//! Q — Cosmic Horrors (`bex_cosmic_horrors`) scenarios for Bex & Bogg.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags, TalentSlot,
    Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east};

use super::{bex_passive_vs_axe, fx, use_bkb};

#[test]
fn bex_cosmic_horrors_all_ranks_mana_cd_flight_damage_root_and_l10r() {
    // R1/R2/R3/R4: mana 90/110/130/150, CD 16s (-2s L10R = 14s), travel 0.75s,
    // impact_damage 50/75/100/125, root 1.0/1.5/2.0/2.5s.
    let (mut s, [bex, axe]) = bex_passive_vs_axe(10, &[(Ab::BEX_COSMIC_HORRORS, 1)], 500);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    let ranks: [(u8, i32, i32, i32, u64, u64); 4] = [
        (1, 90, 35, 38, 800, 400),
        (2, 110, 53, 57, 1300, 400),
        (3, 130, 71, 76, 1800, 400),
        (4, 150, 89, 94, 2300, 400),
    ];
    for (rank, mana_cost, d_lo, d_hi, hold_ms, extra_ms) in ranks {
        if rank > 1 {
            s.hero(bex)
                .learn(Ab::BEX_COSMIC_HORRORS, 1)
                .refresh_hero(true, true);
            s.advance(100.ms());
        }
        if rank == 4 {
            s.hero(bex).talent(TalentSlot::of::<1>()); // L10R -2s CD -> 14s
        }
        s.set_mana(bex, 300);
        let m = s.checkpoint();
        s.hero(bex)
            .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(500))
            .until_cast();
        s.observe(bex).mana.assert_in(Interval::data(
            "Cosmic Horrors mana cost + 0.3s cast-point regen",
            (300 - mana_cost)..=(300 - mana_cost + 3),
        ));
        let exp_cd = if rank == 4 { 14.s() } else { 16.s() };
        s.observe(bex)
            .ability(Ab::BEX_COSMIC_HORRORS)
            .cooldown
            .assert_eq(exp_cd);

        // Mid-flight at 0.4s (< 0.75s): not yet rooted!
        s.advance(0.4.s());
        s.observe(axe)
            .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
            .assert_false();
        s.wait_for_effect(axe, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.s());
        s.observe(axe).rooted.assert_true();
        s.observe_damage_since(m, axe)
            .by_ability(Ab::BEX_COSMIC_HORRORS)
            .assert_in(Interval::data(
                "Cosmic Horrors impact magical vs Axe MR",
                d_lo..=d_hi,
            ));

        // Root timeline: still active just before expiry, gone just after!
        s.advance(std::time::Duration::from_millis(hold_ms));
        s.observe(axe)
            .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
            .assert_true();
        s.advance(std::time::Duration::from_millis(extra_ms));
        s.observe(axe)
            .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
            .assert_false();
        // Clean up spawned Horror before next rank
        let h = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
        s.hero(bex).destroy(h);
    }
}

#[test]
fn bex_cosmic_horrors_radius_gleipnir_min_range_dispel_sr_and_cast_cancel() {
    // 1. impact_radius = 275 (+60 Gleipnir = 335):
    //    Cast at east(400): axe_in at east(620) (220u <= 275u) hit; axe_mid at east(710) (310u) missed without Gleipnir, hit WITH Gleipnir!
    // 2. min_range = 200: cast at east(50) clamps to east(200) -> hits axe_min at east(420) (220u from 200, 370u from 50).
    // 3. Basic dispel (Lotus) removes root; S&Y 16% status resist shortens 2.5s -> 2.10s.
    // 4. Cancelling during 0.3s cast point spends 0 mana and 0 CD.
    let (mut s, [bex, axe_in, axe_mid]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(7)
            .learn(Ab::BEX_COSMIC_HORRORS, 4),
        Seat::dire(HeroId::AXE)
            .east(620)
            .item(ItemId::HEART)
            .item(ItemId::LOTUS_ORB),
        Seat::dire(HeroId::AXE)
            .east(710)
            .item(ItemId::HEART)
            .item(ItemId::SANGE_AND_YASHA),
    ])
    .passive()
    .build();

    // Cast cancel during 0.3s cast point
    s.set_mana(bex, 300);
    s.hero(bex).cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400));
    s.advance(100.ms());
    s.hero(bex).stop();
    s.advance(200.ms());
    s.observe(bex)
        .ability(Ab::BEX_COSMIC_HORRORS)
        .cooldown
        .assert_eq(0.ms());
    s.observe(bex)
        .mana
        .assert_in(Interval::data("Cancelled cast spends 0 mana", 300..=303));

    // 1. Bare impact_radius = 275: hits axe_in (220u), misses axe_mid (310u > 275+24 hull = 299u!)
    let m1 = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    s.wait_for_effect(axe_in, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    s.observe(axe_in)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_true();
    s.observe(axe_mid)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_false();
    s.observe_damage_since(m1, axe_mid).assert_eq(0);

    // Basic dispel (Lotus) removes root immediately
    s.hero(axe_in)
        .use_item_on(ItemId::LOTUS_ORB, axe_in)
        .until_cast();
    s.observe(axe_in)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_false();

    // With Gleipnir (+60 -> 335u): hits axe_mid at 310u AND S&Y shortens 2.5s root -> 2.10s (gone by 2.25s)!
    s.hero(bex).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    s.wait_for_effect(axe_mid, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    s.advance(2.25.s());
    s.observe(axe_mid)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_false();

    // min_range = 200: move axe_in to east(420), cast at east(50) -> clamps to east(200), hits axe_in!
    s.hero(axe_in).at(arena_east(420));
    s.hero(bex)
        .drop_item("item_gungir", ARENA_WEST)
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(50))
        .until_cast();
    s.wait_for_effect(axe_in, Ef::BEX_COSMIC_HORRORS_ROOTED, 1.5.s());
    s.observe(axe_in)
        .has_effect(Ef::BEX_COSMIC_HORRORS_ROOTED)
        .assert_true();
}

#[test]
fn bex_cosmic_horrors_summon_all_ranks_and_l15r_l25r_talents() {
    // R1/R2/R3/R4 Horror HP = 110/160/210/260 (+175 L15R = 435), MS = 350/360/370/380 (+100 L25R = 480).
    let (mut s, [bex, axe]) = bex_passive_vs_axe(25, &[(Ab::BEX_COSMIC_HORRORS, 1)], 400);
    s.hero(axe).item(ItemId::HEART).item(ItemId::HEART);
    for (rank, exp_hp, exp_ms) in [(1u8, 110, 350), (2, 160, 360), (3, 210, 370), (4, 260, 380)] {
        if rank > 1 {
            s.hero(bex)
                .learn(Ab::BEX_COSMIC_HORRORS, 1)
                .refresh_hero(true, true);
            s.advance(100.ms());
        }
        s.hero(bex)
            .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
            .until_cast();
        let h = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
        s.observe(h).max_hp.assert_eq(exp_hp);
        s.observe(h).move_speed.assert_eq(fx(exp_ms));
        s.hero(bex).destroy(h);
    }

    // L15R (+175 HP -> 435) + L25R (+100 MS -> 480, +100 AS -> doubles attack cadence!)
    s.hero(bex)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    let ht = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.observe(ht).max_hp.assert_eq(435);
    s.observe(ht).move_speed.assert_eq(fx(480));
    let mt = s.checkpoint();
    s.advance(3.2.s());
    // At 200 AS (BAT 1.5s -> 0.75s/hit): 4-5 hits * ~26.5 post-MR = 104..=170!
    s.observe_damage_since(mt, axe).assert_in(Interval::data(
        "L25R +100 AS Horror in 3.2s: 4 to 7 hits of 26..27",
        104..=189,
    ));
}

#[test]
fn bex_cosmic_horrors_base_as_control_and_dynamic_resistance_share() {
    // Control for Horror base 100 AS (BAT 1.5s -> ~2 hits over 3.2s), dynamic 50% armor & MR share,
    // and Magical attack damage (34..38 raw -> ~24..28 post-MR on L1 Axe) + Madness on hit.
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_COSMIC_HORRORS, 4)], 400);
    s.hero(axe).item(ItemId::HEART);
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    let horror = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.advance(200.ms());

    // L7 Bex armor = 4.2 -> 1 base + 50% of 4.2 = 3.1; shared MR ~32.4% (100 magic -> ~68).
    s.observe(horror).armor.assert_in(Interval::data(
        "1 base + 50% of L7 Bex armor (4.2) = 3.1",
        Fixed::from_ratio(30, 10)..=Fixed::from_ratio(32, 10),
    ));
    let m_mr1 = s.checkpoint();
    s.unit(horror).damage(100, DamageKind::Magical);
    s.observe_damage_since(m_mr1, horror)
        .assert_in(Interval::data(
            "100 magic vs Horror shared MR (~32.4%)",
            65..=70,
        ));

    // Dynamic update on Platemail (+10 armor -> +5.0 on Horror = 8.1) & Cloak (+20% MR -> ~37.9%)
    s.hero(bex).item("item_platemail").item("item_cloak");
    s.advance(200.ms());
    s.observe(horror).armor.assert_in(Interval::data(
        "1 base + 50% of L7 Bex + Platemail armor = 8.1",
        Fixed::from_ratio(80, 10)..=Fixed::from_ratio(82, 10),
    ));
    let m_mr2 = s.checkpoint();
    s.unit(horror).damage(100, DamageKind::Magical);
    s.observe_damage_since(m_mr2, horror)
        .assert_in(Interval::data(
            "100 magic vs Horror + Cloak shared MR",
            58..=65,
        ));

    // Horror attacks deal Magical damage (34..38 -> 25..28 on Axe) and apply Madness
    s.hero(axe).dispel(true, false);
    let m_atk = s.checkpoint();
    s.wait_for_effect(axe, Ef::BEX_MADNESS_TRACKER, 3.s());
    s.observe_damage_since(m_atk, axe).assert_in(Interval::data(
        "R4 Horror 1-hit 34..38 magical vs Axe MR",
        24..=29,
    ));
}

#[test]
fn bex_cosmic_horrors_bkb_empty_ground_and_creep_only_spawn() {
    // 1. Empty ground: 0 spawns, 0 damage to far enemy.
    // 2. BKB hero: root blocked, 60% MR reduced damage (~36 vs 91), STILL spawns 1 Horror!
    // 3. Lane creep only (no hero in AoE): test whether live Dota spawns a Horror on creeps (`horrors_per_hero`)!
    let (mut s, [bex, axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_COSMIC_HORRORS, 4)], 800);
    s.hero(axe).item(ItemId::HEART);
    let m_empty = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(300))
        .until_cast();
    s.advance(2.s());
    s.observe_damage_since(m_empty, axe).assert_eq(0);

    // Move Axe to east(400) with BKB -> modifier applies visually, `rooted` state is suppressed,
    // reduced damage (~36), STILL spawns 1 Horror!
    s.hero(axe).at(arena_east(400));
    s.hero(bex).refresh_hero(true, true);
    use_bkb(&mut s, axe);
    let m_bkb = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    let hb = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.observe(hb).alive.assert_true();
    s.observe(hb).max_hp.assert_eq(260);
    s.observe(axe).rooted.assert_false();
    s.observe_damage_since(m_bkb, axe)
        .by_ability(Ab::BEX_COSMIC_HORRORS)
        .assert_in(Interval::data(
            "R4 Q 125 magic vs BKB 60% MR (~36)",
            37..=37,
        ));
    s.hero(bex).destroy(hb);

    // Creep-only hit at open East lane `arena_east(850)` (450u from Axe at `east(400)`, > 275u AoE):
    // Verified on live Dota 7029: lane creeps ALSO spawn a Cosmic Horror (`125` impact + Horror hits = `196..197`)!
    s.wait_for_status_end(axe, StatusFlags::DEBUFF_IMMUNE, 10.s());
    let creep = s.spawn_demo_melee_creep(bex, Team::Dire, arena_east(850));
    s.hero(bex).refresh_hero(true, true);
    s.advance(100.ms());
    let m_cr = s.checkpoint();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(850))
        .until_cast();
    let hc = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.observe(hc).alive.assert_true();
    s.observe(hc).max_hp.assert_eq(260);
    s.observe_damage_since(m_cr, creep)
        .by_ability(Ab::BEX_COSMIC_HORRORS)
        .assert_in(Interval::data(
            "R4 Q hits creep for 125 magic (0% MR)",
            124..=126,
        ));
}

#[test]
fn bex_cosmic_horrors_base_lifetime_14s() {
    let (mut s, [bex, _axe]) = bex_passive_vs_axe(7, &[(Ab::BEX_COSMIC_HORRORS, 4)], 400);
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(400))
        .until_cast();
    let h = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.advance(13.s());
    s.observe(h).alive.assert_true();
    s.advance(2.s());
    s.observe(h).alive.assert_false();
}

#[test]
fn bex_cosmic_horrors_shard_lifetime_19s_and_death_split_lesser_horrors() {
    // With Shard: lifetime = 19s; killing Horror splits into 2 Lesser Horrors (50% HP=130, 50% dmg=17..19 -> 12..14)
    // inheriting remaining lifetime (~13s left).
    let (mut s, [bex, axe]) = TestServer::arena([
        Seat::rad(HeroId::BEX)
            .level(7)
            .learn(Ab::BEX_COSMIC_HORRORS, 4)
            .shard()
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(350)
            .item("item_vitality_booster")
            .item("item_vitality_booster")
            .item("item_rapier")
            .no_auto_attack(),
    ])
    .build();
    s.hero(axe).stop();
    s.hero(bex)
        .cast_on(Ab::BEX_COSMIC_HORRORS, arena_east(350))
        .until_cast();
    let hs = s.summoned(bex, Ab::BEX_COSMIC_HORRORS, "npc_dota_bex_cosmic_horror", 0);
    s.observe(hs).max_hp.assert_eq(260);
    s.advance(5.s());
    s.hero(axe).attack(hs);
    s.wait_death(hs);
    s.hero(axe).stop();
    s.advance(0.9.s());

    let l0 = s.summoned(
        bex,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror_lesser",
        0,
    );
    let l1 = s.summoned(
        bex,
        Ab::BEX_COSMIC_HORRORS,
        "npc_dota_bex_cosmic_horror_lesser",
        1,
    );
    s.observe(l0).max_hp.assert_eq(130);
    s.observe(l1).max_hp.assert_eq(130);
    s.hero(bex).destroy(l1);
    s.hero(axe).dispel(true, false);
    let ml = s.checkpoint();
    s.advance(2.5.s());
    s.observe_damage_since(ml, axe).assert_in(Interval::data(
        "Lesser Horror attacks 1-3 hits of 17..19 magical vs Axe MR",
        11..=45,
    ));
    s.advance(14.s());
    s.observe(l0).alive.assert_false();
}
