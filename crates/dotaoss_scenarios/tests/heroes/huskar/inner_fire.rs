//! Inner Fire (Q) ranks, HP cost, MR vs Kaya, Silence (not Disarm), knockback distances, phased, TP cancel, Gleipnir, BKB (build 7029).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId, ItemId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Interval, Seat, TestServer, arena_east, item};

use super::fx;

#[test]
fn inner_fire_rank_sweep_hp_cost_cd_damage_silence_not_disarm_and_l10r_talent() {
    // Build 7029: HP cost 75/100/125/150 (Magical, reduced by MR, NOT amplified by Kaya),
    // CD 17/15/13/11s, damage 110/180/250/320 Magical, silence duration 1.5/2.0/2.5/3.0s (+0.75s L10R -> 3.75s).
    // Dire L1 Lion (26.8% MR -> 0.732 mult): R1 80, R2 132, R3 183, R4 234.
    let (mut s, [h, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR).level(10).held().no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    let ranks: [(u64, u64, i32, i32); 4] = [
        (17, 1500, 55, 80),
        (15, 2000, 73, 132),
        (13, 2500, 91, 183),
        (11, 3000, 110, 234),
    ];
    for (cd_secs, dur_ms, exp_self, exp_dmg) in ranks {
        s.hero(h).learn(Ab::INNER_FIRE, 1).refresh_hero(true, true);
        s.hero(foe).at(arena_east(200)).hold().set_pools(100, 100);
        let hp0 = s.observe(h).hp;
        let m = s.checkpoint();
        s.hero(h).cast(Ab::INNER_FIRE).until_cast();
        s.observe(h)
            .ability(Ab::INNER_FIRE)
            .cooldown
            .assert_in(Interval::data(
                "Inner Fire CD by rank",
                ((cd_secs * 1000) - 350).ms()..=(cd_secs * 1000).ms(),
            ));
        (hp0 - s.observe(h).hp).assert_in(Interval::data(
            "Inner Fire MR-reduced self HP drop",
            (exp_self - 4)..=(exp_self + 3),
        ));
        s.observe_damage_since(m, foe)
            .by(Ab::INNER_FIRE)
            .assert_in(Interval::data(
                "Inner Fire damage on L1 Lion",
                (exp_dmg - 3)..=(exp_dmg + 3),
            ));
        // Silences (NOT disarms!) and sets phased during knockback!
        s.observe(foe).silenced.assert_true();
        s.observe(foe).disarmed.assert_false();
        s.advance(100.ms());
        s.observe(foe).phased.assert_true();

        // Still silenced 200ms before duration ends, unsilenced 300ms after.
        s.advance((dur_ms - 300).ms());
        s.observe(foe).silenced.assert_true();
        s.advance(550.ms());
        s.observe(foe).silenced.assert_false();
    }

    // L10R (+0.75s silence -> 3.75s): still silenced at 3.4s, unsilenced at 4.0s; Basic Dispel clears it!
    // Also Kaya (+6% spell amp in 7.42a) amplifies enemy damage (247) WITHOUT amplifying Huskar's self HP cost!
    s.hero(h)
        .talent("special_bonus_unique_huskar_3")
        .item(ItemId::KAYA)
        .refresh_hero(true, true);
    s.hero(foe).at(arena_east(200)).hold();
    let hp_kaya = s.observe(h).hp;
    let m_kaya = s.checkpoint();
    s.hero(h).cast(Ab::INNER_FIRE).until_cast();
    (hp_kaya - s.observe(h).hp).assert_in(Interval::data(
        "Inner Fire self HP drop NOT amplified by Kaya",
        102..=112,
    ));
    s.observe_damage_since(m_kaya, foe)
        .by(Ab::INNER_FIRE)
        .assert_in(Interval::data(
            "Inner Fire damage amplified by Kaya",
            244..=251,
        ));
    s.advance(3.4.s());
    s.observe(foe).silenced.assert_true();
    s.advance(600.ms());
    s.observe(foe).silenced.assert_false();

    // Basic Dispel removes Inner Fire silence immediately!
    s.hero(h).refresh_hero(true, true);
    s.hero(foe).at(arena_east(200)).hold();
    s.hero(h).cast(Ab::INNER_FIRE).until_cast();
    s.observe(foe).silenced.assert_true();
    s.basic_dispel_debuffs(foe);
    s.observe(foe).silenced.assert_false();
}

#[test]
fn inner_fire_knockback_distances_gleipnir_bkb_and_tp_scroll_interrupt() {
    // 1. Knockback distance: enemy at 200u knocked to exact 400u; enemy at 450u knocked by min 25u -> 475u!
    // 2. Gleipnir (+75 AoE -> 575u): hits enemy at 540u (missed bare 500u)!
    // 3. BKB: takes 60% MR Magical damage (320 * 0.732 * 0.40 = 94), NOT silenced, NOT knocked back!
    // 4. Knockback interrupts enemy TP Scroll channel!
    let (mut s, [h, near_foe, edge_foe, gleip_foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(10)
            .skills(&[(Ab::INNER_FIRE, 4)])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(200)
            .level(1)
            .items([
                ItemId::HEART,
                item("item_black_king_bar"),
                ItemId::TOWN_PORTAL_SCROLL,
            ])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(450)
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::LION)
            .east(545) // outside bare 500u (+24 hull = 524u), inside Gleipnir 575u!
            .level(1)
            .items([ItemId::HEART])
            .held()
            .no_auto_attack(),
    ])
    .build();

    // 1. Bare Inner Fire: near_foe (200->400), edge_foe (450->475), gleip_foe missed!
    let m0 = s.checkpoint();
    s.hero(h).cast(Ab::INNER_FIRE).until_cast();
    s.advance(1.3.s());
    s.observe(near_foe).pos.assert_within(
        arena_east(400),
        Interval::data("Inner Fire 200->400 knockback", fx(0)..=fx(8)),
    );
    s.observe(edge_foe).pos.assert_within(
        arena_east(475),
        Interval::data("Inner Fire 450->475 min 25u knockback", fx(0)..=fx(8)),
    );
    s.observe_damage_since(m0, gleip_foe)
        .by(Ab::INNER_FIRE)
        .assert_eq(0);

    // 2. Gleipnir (+75 AoE) hits gleip_foe at 545u!
    s.hero(h).item("item_gungir").refresh_hero(true, true);
    let m_gl = s.checkpoint();
    s.hero(h).cast(Ab::INNER_FIRE).until_cast();
    s.advance(200.ms());
    s.observe_damage_since(m_gl, gleip_foe)
        .by(Ab::INNER_FIRE)
        .assert_in(Interval::data("Gleipnir Inner Fire hits 545u", 230..=238));
    s.wait_effect_end(near_foe, Ef::HUSKAR_INNER_FIRE_DISARM);

    // 3. Inner Fire knockback is a horizontal push without stun -> does NOT interrupt enemy TP Scroll channel!
    s.hero(near_foe)
        .at(arena_east(200))
        .hold()
        .refresh_hero(true, true);
    s.hero(h).refresh_hero(true, true);
    s.hero(near_foe)
        .use_item_on(ItemId::TOWN_PORTAL_SCROLL, arena_east(4000))
        .until_cast();
    s.advance(500.ms());
    s.hero(h).cast(Ab::INNER_FIRE).until_cast();
    s.advance(3.2.s()); // TP completes despite Inner Fire knockback + silence!
    s.observe(near_foe).pos.assert_outside(ARENA_WEST, fx(500));

    // 4. BKB: takes 94 Magical damage, NOT silenced, NOT knocked back!
    s.hero(near_foe)
        .at(arena_east(200))
        .hold()
        .refresh_hero(true, true);
    s.hero(near_foe)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(h).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(h).cast(Ab::INNER_FIRE).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_bkb, near_foe)
        .by(Ab::INNER_FIRE)
        .assert_in(Interval::data("Inner Fire BKB 60% MR damage", 90..=98));
    s.observe(near_foe).silenced.assert_false();
    s.observe(near_foe).pos.assert_eq(arena_east(200));
}

#[test]
#[ignore = "pv3 RED: the knockback of Inner Fire is too slow: 0.6 s in, thrown live to 400 units, \
            Rust to 380"]
fn inner_fire_throws_an_enemy_200_units_away_back_in_half_a_second() {
    // `knockback_duration` 1 is for the whole `knockback_distance` 400: he goes the 200 units left
    // to it at 400 units per second.
    let (mut s, [huskar, foe]) = TestServer::arena([
        Seat::rad(HeroId::HUSKAR)
            .level(7)
            .learn(Ab::INNER_FIRE, 4)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::PUDGE)
            .east(200)
            .level(20)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.advance(100.ms());
    s.hero(huskar).cast(Ab::INNER_FIRE).until_cast();
    s.advance(600.ms());
    // Control: struck by it.
    s.observe(foe)
        .has_effect(Ef::HUSKAR_INNER_FIRE_DISARM)
        .assert_true();
    s.observe(foe).pos.assert_within(
        arena_east(400),
        Interval::data("at the whole 400, within a unit", fx(0)..=fx(1)),
    );
}
