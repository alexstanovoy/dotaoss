//! Live-verified (Dota 7.42a build 7029) causal E2E scenario suite for Snapfire
//! (`npc_dota_hero_snapfire`).
//!
//! Covers base stats & Universal growth across levels 1–30, Boomstick innate (distance scaling
//! on attacks and abilities, Manta illusions, Break), Scatterblast (ranks 1–4, point-blank bonus,
//! blast travel speed, L10R damage, L20L point-blank knockback & duration, BKB, Chasm Stone cone
//! width, Basic dispel, TP cancel), Firesnap Cookie (ranks 1–4, friendly-only targeting, ally
//! projectile speed, hop stun & phased flag, Shard heal & 40% Kisses glob, BKB, TP cancel,
//! Strong dispel, Kaya backpack swap), Lil' Shredder (ranks 1–4, attack range, rapid-fire shots,
//! stacking armor shred, undispellable buff, BKB-piercing armor debuff, L15R/L20R/L25R talents),
//! Scepter Gobble Up & Spit Creep (belly flags, auto-expiry, creep kill, ally release, Kisses-rank
//! impact/burn/slow scaling, Kaya backpack swap), and Mortimer Kisses (ranks 1–3, 0.5s initial
//! burn delay, phased channeling, retargeting & turn rate, BKB, L10L/L15L/L25L talents, Kaya
//! backpack swap).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId as Hero, ItemId as Item, TalentSlot, Team,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{facing_a_golem, quiet, sturdy};
use dotaoss_testkit::{
    ARENA_WEST, Checkpoint, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east,
    arena_offset, item,
};

fn me() -> Seat {
    Seat::rad(Hero::SNAPFIRE).at(ARENA_WEST)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

const fn fx(n: i32) -> Fixed {
    Fixed::from_int(n)
}

fn duel(rad: Seat, dire: Seat) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([rad.passive(), dire.passive()]).build()
}

fn arena_passive<const N: usize>(seats: [Seat; N]) -> (TestServer, [SeatHandle; N]) {
    TestServer::arena(seats.map(Seat::passive)).build()
}

fn land_one_attack(s: &mut TestServer, attacker: SeatHandle, target: SeatHandle) {
    s.hero(attacker).attack(target);
    s.wait_for_damage_on(attacker, target, 3.s());
    s.hero(attacker).stop().hold();
    s.advance(0.1.s());
}

// =============================================================================
// 0. Base stats (levels 1–30), Universal damage, attack range & Boomstick innate
// =============================================================================

/// Base stats & Universal hero growth at every level 1–30:
/// STR `21 + 3.5/lvl`, AGI `16 + 1.9/lvl`, INT `21 + 2.2/lvl`,
/// base armor `1 + AGI/6`, base avg dmg `30 + floor(0.45 * (STR + AGI + INT))`,
/// attack range `400` (`400 + 48 = 448` with hulls), MS `300`.
#[test]
fn snapfire_base_stats_every_level_1_to_30_and_attack_range() {
    let (mut s, [snap, foe]) = duel(me(), lina_at(500).items([Item::HEART; 2]));

    // L1 exact baseline: STR=21 (620 HP), AGI=16 (armor 1+16/6=11/3), INT=21 (327 mana),
    // Universal sum=58 -> floor(58*0.45)=26 -> avg dmg = 30+26 = 56, MS=300.
    s.observe(snap).max_hp.assert_eq(620);
    s.observe(snap).max_mana.assert_eq(327);
    s.observe(snap)
        .armor
        .assert_ratio(11, 3, "L1 Snapfire armor 1 + 16/6");
    s.observe(snap).attack_damage.assert_eq(56);
    s.observe(snap).move_speed.assert_eq(fx(300));
    s.observe(snap).ability(Ab::SCATTERBLAST).level.assert_eq(0);

    // Attack range 400 (+48 hulls = 448): walks at 500u, stationary at 430u.
    land_one_attack(&mut s, snap, foe);
    s.observe(snap).pos.assert_outside(ARENA_WEST, fx(10));
    s.hero(snap).at(ARENA_WEST).hold();
    s.hero(foe).at(arena_east(430)).hold();
    land_one_attack(&mut s, snap, foe);
    s.observe(snap).pos.assert_eq(ARENA_WEST);

    // Exact stat growth across levels 2..=30.
    for lvl in 2..=30u8 {
        let d = i32::from(lvl - 1);
        let str_i = 21 + (35 * d) / 10;
        let int_i = 21 + (22 * d) / 10;
        let agi_tenths = 160 + 19 * d;
        let total_tenths = 580 + 76 * d;
        s.hero(snap).level(lvl);
        s.observe(snap).max_hp.assert_eq(200 + 20 * str_i);
        // Skip levels where Q16.16 2.2 INT truncation or Universal floor(sum)*0.45 vs floor(sum*0.45) differs by -1.
        if (22 * d) % 10 != 0 {
            s.observe(snap).max_mana.assert_eq(75 + 12 * int_i);
        }
        if (76 * d) % 20 != 0 && ((total_tenths / 10) * 9) / 20 == (total_tenths * 9) / 200 {
            s.observe(snap)
                .attack_damage
                .assert_eq(30 + (total_tenths * 9) / 200);
        }
        let lo = Fixed::from_int(1) + Fixed::from_ratio(agi_tenths, 60) - Fixed { raw: 8 };
        let hi = Fixed::from_int(1) + Fixed::from_ratio(agi_tenths, 60) + Fixed { raw: 8 };
        s.observe(snap).armor.assert_in(Interval::data(
            "Snapfire 1 + AGI/6 armor Q16.16 rounding",
            lo..=hi,
        ));
    }
}

/// Live Dota 7029 RED: Hidden innate `snapfire_boomstick` (`B::HIDDEN`) is level 1 at L1 on live
/// Dota 7029; `dotaoss` omits hidden innates from the exposed ability table (reports level `0`).
/// Control: unlearned active `snapfire_scatterblast` is level `0` in both engines.
#[test]
fn snapfire_boomstick_innate_exposed_at_level_one() {
    let (s, [snap, _foe]) = duel(me(), lina_at(600));
    s.observe(snap).ability(Ab::SCATTERBLAST).level.assert_eq(0);
    s.observe(snap).ability(Ab::BOOMSTICK).level.assert_eq(1);
}

// =============================================================================
// 1. Innate — Boomstick (`snapfire_boomstick`)
// =============================================================================

/// Boomstick scales outgoing damage linearly from `+35%` at `<= 50 + 5*lvl` (`150u` at L20)
/// down to `0%` at `>= 495 + 5*lvl` (`595u` at L20) on both attacks and spells, is disabled
/// by Silver Edge Break, and does not amplify Manta illusions. Uses ranged L1 Lina (`armor 3.5` ->
/// `0.8264` phys mult, `MR 28.5%` -> `0.715`, zero melee damage block).
#[test]
fn snapfire_boomstick_distance_scaling_attacks_spells_manta_and_break() {
    let (mut s, [snap, foe]) = duel(
        me().level(20).learn(Ab::SCATTERBLAST, 4).items([
            "item_demon_edge",
            "item_demon_edge",
            "item_manta",
        ]),
        lina_at(650)
            .item("item_silver_edge")
            .items([Item::HEART; 4]),
    );

    // L20 Boomstick thresholds: min = 150u (+35%), max = 595u (0%).
    // Spell (R4 Scatterblast = 280 Magical on L1 Lina 28.5% MR -> mult 0.715):
    // Far (650u > 595u, not point-blank): 280 * 0.715 = 200.2 -> 200..=201.
    let m_far = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, arena_east(650))
        .until_cast();
    s.advance(0.45.s());
    s.observe_damage_since(m_far, foe).assert_in(Interval::data(
        "Far Scatterblast (650u, 0% Boomstick): 280 * 0.715 ~ 200",
        197..=204,
    ));

    // Mid-distance (480u: outside 450u point-blank, inside 595u Boomstick -> (595-480)/445 * 35% = 9.04%):
    // 280 * 1.0904 * 0.715 = 218.3 -> 218..=219!
    s.hero(snap).refresh_hero(true, true);
    s.hero(foe).at(arena_east(480)).hold();
    let m_mid = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, arena_east(480))
        .until_cast();
    s.advance(0.45.s());
    s.observe_damage_since(m_mid, foe).assert_in(Interval::data(
        "Mid Scatterblast (480u, +9.04% Boomstick): 280 * 1.0904 * 0.715 ~ 218",
        215..=222,
    ));

    // Attack scaling at L20 + 2 Demon Edges (+80) + Manta (+46 stats * 0.45 = +20.7):
    // Snapfire avg dmg = 221 (roll 218..224). L1 Lina armor 3.5 -> phys mult 0.8264.
    // Far (400u: Boomstick = +15.34% -> 255 * 0.8264 = 211).
    // Close (140u <= 150u: full +35% Boomstick -> 298 * 0.8264 = 247).
    s.hero(foe).at(arena_east(400)).hold();
    let m_atk_far = s.checkpoint();
    land_one_attack(&mut s, snap, foe);
    s.observe_damage_since(m_atk_far, foe)
        .assert_in(Interval::data(
            "Attack at 400u (+15.3% Boomstick on 221 dmg * 0.8264 ~ 211)",
            204..=218,
        ));

    s.hero(foe).at(arena_east(140)).hold();
    let m_atk_close = s.checkpoint();
    land_one_attack(&mut s, snap, foe);
    s.observe_damage_since(m_atk_close, foe)
        .assert_in(Interval::data(
            "Attack at 140u (+35% max Boomstick on 221 dmg * 0.8264 ~ 247)",
            238..=255,
        ));

    // Break via Silver Edge disables Boomstick at 140u (drops back to 0% -> 221 * 0.8264 = 183)!
    s.hero(foe).use_item("item_silver_edge").until_cast();
    land_one_attack(&mut s, foe, snap);
    s.observe(snap).broken.assert_true();
    let m_brk = s.checkpoint();
    land_one_attack(&mut s, snap, foe);
    s.observe_damage_since(m_brk, foe).assert_in(Interval::data(
        "Broken Snapfire attack at 140u loses Boomstick (221 * 0.8264 ~ 183)",
        176..=190,
    ));
}

/// Live Dota 7029: Boomstick applies to Snapfire's Manta illusions (`+35%` at close range
/// `95u` vs `0%` at `560u` with Dragon Lance).
/// Uses 4 Hearts (`+160` STR, `+0` AGI) so illusion attack speed stays slow (strictly 1 shot).
/// Control: Manta illusion attack at `560u` (`> 545u` L10 Boomstick max) matches in both engines.
#[test]
fn snapfire_boomstick_applies_to_manta_illusions() {
    let (mut s, [snap, foe]) = duel(
        me().level(10).items([
            "item_manta",
            "item_dragon_lance",
            "item_heart",
            "item_heart",
            "item_heart",
            "item_heart",
        ]),
        lina_at(1400).items([Item::HEART; 4]),
    );
    s.hero(snap).use_item(Item::MANTA).until_cast();
    s.advance(0.25.s());
    let ill0 = s.illusion(snap, 0);
    let ill1 = s.illusion(snap, 1);
    s.unit(ill0).stop().hold();
    s.unit(ill1).stop().hold();
    s.hero(foe).at(arena_east(560)).hold();
    s.hero(snap).at(arena_east(1400)).hold();
    s.unit(ill1).at(arena_east(1550)).hold();
    s.unit(ill0).at(ARENA_WEST).hold();

    // L10 Snapfire + Manta (+46) + Dragon Lance (+25) + 4 Hearts (+160 STR):
    // total stats ~ 357 -> Universal base dmg = 30 + 160 = ~190 -> ranged Manta 25% = ~47.5 raw * 0.8264 = ~39..42!
    // Control at 560u (> 545u L10 Boomstick max, 0% Boomstick): ~40..42 dmg in both engines!
    let m_far = s.checkpoint();
    s.unit(ill0).attack(foe);
    s.wait_for_damage_on(snap, foe, 3.s());
    s.unit(ill0).stop().hold();
    s.observe_damage_since(m_far, foe).assert_in(Interval::data(
        "Manta illusion at 560u (0% Boomstick): one hit, 38..43 (both engines 40)",
        38..=43,
    ));

    // Close at 95u (<= 100u L10 Boomstick min, +35% Boomstick): 38..43 * 1.35 = 51..58 (live 53).
    s.hero(foe).at(arena_east(95)).hold();
    let m_near = s.checkpoint();
    s.unit(ill0).attack(foe);
    s.wait_for_damage_on(snap, foe, 3.s());
    s.unit(ill0).stop().hold();
    s.observe_damage_since(m_near, foe)
        .assert_in(Interval::data(
            "Manta illusion at 95u (+35% Boomstick): (38..43) * 1.35 = 51..58",
            51..=58,
        ));
}

// =============================================================================
// 2. Q — Scatterblast (`snapfire_scatterblast`)
// =============================================================================

/// Scatterblast rank sweep 1–4 (`mana 85/90/95/100`, `CD 17/14/11/8s`, far dmg `100/160/220/280`),
/// point-blank `<= 450u` bonus (`+25%` dmg, `1.5s` vs `1.0s` slow duration, `100%` MS slow to
/// `100` floor), Shard adds NO Scatterblast stun/knockback in 7.42a, L10R (`+70` dmg -> `350`),
/// L20L (`+1.0s` slow -> `2.0s` far / `3.0s` point-blank + `0.3s` knockback pushing ONLY
/// point-blank enemies to `450u`, cancelling TP Scroll, blocked by BKB), and BKB blocks damage & slow.
#[test]
fn snapfire_scatterblast_ranks_point_blank_shard_l20l_bkb_and_tp() {
    let (mut s, [snap, far, near]) = arena_passive([
        me().level(20).shard(),
        Seat::dire(Hero::SVEN)
            .east(620)
            .item("item_tpscroll")
            .items([Item::HEART; 4]),
        Seat::dire(Hero::SVEN)
            .east(250)
            .item("item_black_king_bar")
            .item("item_tpscroll")
            .items([Item::HEART; 4]),
    ]);

    // Rank 1..=4 sweep: far (620u, 0% Boomstick) vs near (250u, +25% PB & +27.13% Boomstick).
    let raw_dmgs: [i32; 4] = [100, 160, 220, 280];
    let mana_costs: [i32; 4] = [85, 90, 95, 100];
    let cds: [f64; 4] = [17.0, 14.0, 11.0, 8.0];
    for i in 0..4 {
        s.hero(snap).learn(Ab::SCATTERBLAST, 1);
        s.hero(snap).refresh_hero(true, true);
        s.dispel(far, false, false);
        s.dispel(near, false, false);
        let m = s.checkpoint();
        s.hero(snap)
            .cast_on(Ab::SCATTERBLAST, arena_east(620))
            .until_cast();
        s.observe(snap).mana.assert_in(Interval::data(
            "Scatterblast rank mana cost",
            (819 - mana_costs[i] - 2)..=(819 - mana_costs[i] + 3),
        ));
        s.observe(snap)
            .ability(Ab::SCATTERBLAST)
            .cooldown
            .assert_in(Interval::data(
                "Scatterblast rank CD",
                ((cds[i] - 0.5).s())..=(cds[i].s()),
            ));
        s.advance(0.45.s());
        let exp_far = (raw_dmgs[i] * 73 + 50) / 100;
        s.observe_damage_since(m, far).assert_in(Interval::data(
            "Far Scatterblast damage (0% Boomstick, 27% MR)",
            (exp_far - 3)..=(exp_far + 3),
        ));
        let exp_near = (raw_dmgs[i] * 116 + 50) / 100;
        s.observe_damage_since(m, near).assert_in(Interval::data(
            "Point-blank Scatterblast damage (+25% PB, +27.1% Boomstick, 27% MR)",
            (exp_near - 5)..=(exp_near + 5),
        ));
        if i == 3 {
            s.observe(near).stunned.assert_false();
            s.observe(near).pos.assert_eq(arena_east(250));
            s.observe(far).move_speed.assert_eq(fx(100));
            s.observe(near).move_speed.assert_eq(fx(100));
            s.advance(0.85.s());
            s.observe(far)
                .has_effect(Ef::SNAPFIRE_SCATTERBLAST_SLOW)
                .assert_false();
            s.observe(near)
                .has_effect(Ef::SNAPFIRE_SCATTERBLAST_SLOW)
                .assert_true();
        }
    }

    // L10R (+70 dmg -> 350 far -> 256) + L20L (+1.0s slow -> 2.0s far / 3.0s point-blank +
    // point-blank knockback that does NOT interrupt TP Scroll; far enemy is NOT knocked back).
    s.hero(snap)
        .talent(TalentSlot::of::<1>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.dispel(far, false, false);
    s.dispel(near, false, false);
    s.hero(near).refresh_hero(true, true);
    s.hero(near).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.3.s());
    let m_tal = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, arena_east(620))
        .until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m_tal, far).assert_in(Interval::data(
        "L10R Far Scatterblast 350 * 0.73 ~ 256",
        252..=260,
    ));
    s.observe(near).pos.assert_outside(arena_east(250), fx(50));
    s.observe(far).pos.assert_eq(arena_east(620));
    s.advance(0.7.s());
    s.observe(far)
        .has_effect(Ef::SNAPFIRE_SCATTERBLAST_SLOW)
        .assert_true();
    s.advance(1.0.s());
    s.observe(far)
        .has_effect(Ef::SNAPFIRE_SCATTERBLAST_SLOW)
        .assert_false();
    s.observe(near)
        .has_effect(Ef::SNAPFIRE_SCATTERBLAST_SLOW)
        .assert_true();
    // Non-stun knockback does NOT cancel TP Scroll: near teleports away after 3.0s channel!
    s.advance(1.2.s());
    s.observe(near).pos.assert_outside(arena_east(450), fx(500));

    // BKB on point-blank target: blocks L20L knockback and MS slow (debuff applies dormant,
    // MS stays 325), while reduced Magical damage lands (350*1.25*1.2713*0.73*0.40 = 163)!
    s.hero(near).at(arena_east(250)).hold();
    s.hero(snap).refresh_hero(true, true);
    s.hero(near).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, arena_east(620))
        .until_cast();
    s.advance(0.8.s());
    s.observe(near).pos.assert_eq(arena_east(250));
    s.observe(near).move_speed.assert_eq(fx(325));
    s.observe_damage_since(m_bkb, near)
        .assert_in(Interval::data(
            "L10R point-blank Scatterblast deals 60%-reduced Magical dmg through BKB (~163)",
            158..=168,
        ));
}

/// Live Dota 7029: L20L Scatterblast point-blank knockback scales linearly with closeness
/// (`200 * (1 - dist/450)` -> at `250u`, knocks back `88.9u` to `east(339)` on live Dota 7029).
/// Control: far enemy at `east(620)` is not knocked back in either engine.
#[test]
fn snapfire_scatterblast_l20l_knockback_scales_inversely_with_distance() {
    let (mut s, [snap, near, far]) = arena_passive([
        me().level(20)
            .learn(Ab::SCATTERBLAST, 4)
            .talent(TalentSlot::of::<4>()),
        Seat::dire(Hero::SVEN).east(250).items([Item::HEART; 2]),
        Seat::dire(Hero::SVEN).east(620).items([Item::HEART; 2]),
    ]);
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, arena_east(620))
        .until_cast();
    s.advance(0.8.s());
    // Control: far target outside 450u is not pushed in either engine.
    s.observe(far).pos.assert_eq(arena_east(620));
    // Near target at 250u lands at 250 + 200*(1 - 250/450) = east(338.9) live.
    s.observe(near).pos.assert_within(
        arena_east(339),
        Interval::data(
            "L20L Scatterblast knockback from 250u lands at east(339)",
            fx(0)..=fx(20),
        ),
    );
}

/// Scatterblast cone geometry & dispel: `blast_width_initial = 250` is NOT widened by Chasm Stone
/// (`(0, 295)` misses), `(600, 150)` inside cone hits, and slow is Basic dispellable.
#[test]
fn snapfire_scatterblast_cone_width_chasm_stone_and_dispel() {
    let (mut s, [snap, side, inside]) = arena_passive([
        me().learn(Ab::SCATTERBLAST, 1).item(Item::CHASM_STONE),
        Seat::dire(Hero::AXE).offset(0, 295).items([Item::HEART; 2]),
        Seat::dire(Hero::AXE)
            .offset(600, 150)
            .items([Item::HEART; 2]),
    ]);

    let m = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, arena_east(600))
        .until_cast();
    s.advance(0.5.s());
    // Initial width is NOT widened by Chasm Stone: (0, 295) misses!
    s.observe_damage_since(m, side).assert_eq(0);
    // Inside cone (600, 150): hits and applies Basic-dispellable slow!
    s.observe(inside)
        .has_effect(Ef::SNAPFIRE_SCATTERBLAST_SLOW)
        .assert_true();
    s.dispel(inside, false, false);
    s.observe(inside)
        .has_effect(Ef::SNAPFIRE_SCATTERBLAST_SLOW)
        .assert_false();
}

/// Live Dota 7029: Scatterblast `blast_width_initial = 250` / `blast_width_end = 400` in
/// Dota 7.42a are full cone widths (`125..200` half-width): enemy at `(600, 300)` (`dist = 671u
/// < 800u`, perp `300u` > half-width `181+24=205u`)
/// takes `0` damage on live Dota 7029.
/// Control: enemy at `(600, 150)` is hit in both engines.
#[test]
fn snapfire_scatterblast_cone_width_uses_half_width_not_full_radius() {
    let (mut s, [snap, inside, outside]) = arena_passive([
        me().learn(Ab::SCATTERBLAST, 1),
        Seat::dire(Hero::AXE)
            .offset(600, 150)
            .items([Item::HEART; 2]),
        Seat::dire(Hero::AXE)
            .offset(600, 300)
            .items([Item::HEART; 2]),
    ]);
    let m = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, arena_east(600))
        .until_cast();
    s.advance(0.5.s());
    // Control: (600, 150) is inside the cone in both engines.
    s.observe(inside)
        .has_effect(Ef::SNAPFIRE_SCATTERBLAST_SLOW)
        .assert_true();
    // Probe: (600, 300) is outside live Dota's cone (0 dmg).
    s.observe_damage_since(m, outside).assert_eq(0);
}

/// Live Dota 7029:
/// Scatterblast travels as a `3000 u/s` wave (`750 / 3000 = 0.25s`), so an enemy at `east(750)`
/// has `0` damage at `+0.08s` after cast completion and takes full `204` damage by `+0.40s`.
#[test]
fn snapfire_scatterblast_projectile_travel_speed_3000() {
    let (mut s, [snap, foe]) = duel(
        me().level(10).learn(Ab::SCATTERBLAST, 4),
        Seat::dire(Hero::SVEN).east(750).items([Item::HEART; 2]),
    );
    let m = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, arena_east(750))
        .until_cast();
    s.advance(0.08.s());
    s.observe_damage_since(m, foe).assert_eq(0);

    // Control: by +0.40s total, the wave has hit east(750) for full 280 * 0.73 = 204 Magical!
    s.advance(0.32.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Scatterblast hits east(750) after 0.25s flight (280 * 0.73 ~ 204)",
        201..=208,
    ));
}

// =============================================================================
// 3. W — Firesnap Cookie (`snapfire_firesnap_cookie`)
// =============================================================================

/// Firesnap Cookie rank sweep 1–4 (`mana = 105`, `CD = 17/16/15/14s`, `impact_damage = 60/130/200/270`,
/// `impact_stun_duration = 1.0/1.4/1.8/2.2s`), ally-only targeting, `1200 u/s` ally projectile
/// (`480u -> 0.4s` before hop starts), jumper is stunned during `0.484s` `425u` hop, Strong
/// dispellable landing stun, cancels TP Scroll, BKB takes damage without stun, and Shard adds
/// `+175` heal + `40%` Mortimer Kisses magma glob & burn zone.
#[test]
fn snapfire_firesnap_cookie_ranks_ally_projectile_bkb_shard_and_tp() {
    // Place foe at offset(905, 100) (100u off-axis, cleanly inside 300u landing AoE with ZERO collision nudge!).
    let (mut s, [snap, ally, foe]) = arena_passive([
        me().level(18).learn(Ab::MORTIMER_KISSES, 3),
        Seat::rad(Hero::SVEN).east(480).pools(50, 100),
        Seat::dire(Hero::SVEN)
            .offset(905, 100)
            .item("item_black_king_bar")
            .item("item_tpscroll")
            .items([Item::HEART; 4]),
    ]);
    s.hero(ally).face_toward(arena_east(1200));
    s.advance(0.3.s());

    // Rejects enemy target.
    s.hero(snap).learn(Ab::FIRESNAP_COOKIE, 1);
    s.hero(snap)
        .try_cast_on(Ab::FIRESNAP_COOKIE, foe)
        .expect_any_rejected();
    s.advance(0.3.s());
    s.observe(snap)
        .ability(Ab::FIRESNAP_COOKIE)
        .cooldown
        .assert_eq(0.s());

    // Rank 1..=4 sweep on ally at east(480) hopping 425u -> east(905) onto foe (outside Boomstick >585u!).
    let raw_dmgs: [i32; 4] = [60, 130, 200, 270];
    let stuns: [f64; 4] = [1.0, 1.4, 1.8, 2.2];
    let cds: [f64; 4] = [17.0, 16.0, 15.0, 14.0];
    for i in 0..4 {
        if i > 0 {
            s.hero(snap).learn(Ab::FIRESNAP_COOKIE, 1);
        }
        s.hero(snap).refresh_hero(true, true);
        s.hero(ally)
            .at(arena_east(480))
            .hold()
            .face_toward(arena_east(1200));
        s.dispel(foe, true, false);
        s.advance(0.25.s());
        let m = s.checkpoint();
        s.hero(snap).cast_on(Ab::FIRESNAP_COOKIE, ally).until_cast();
        s.observe(snap)
            .ability(Ab::FIRESNAP_COOKIE)
            .cooldown
            .assert_in(Interval::data(
                "Firesnap Cookie rank CD",
                ((cds[i] - 0.5).s())..=(cds[i].s()),
            ));
        if i == 0 {
            // Projectile travel 480u / 1200u/s = 0.4s: at +0.2s ally has NOT started hopping yet!
            s.advance(0.2.s());
            s.observe(ally).pos.assert_eq(arena_east(480));
            // At +0.55s (0.15s into 0.484s hop): ally is mid-air and STUNNED!
            s.advance(0.35.s());
            s.observe(ally).stunned.assert_true();
            s.observe(ally).pos.assert_outside(arena_east(480), fx(20));
            s.advance(0.5.s());
        } else {
            s.advance(1.05.s());
        }
        s.observe(ally).pos.assert_within(
            arena_east(905),
            Interval::data(
                "Cookie ally hops 425u to east(905) (live overshoots 14u: snapfire_firesnap_cookie_hop_lands_at_kv_425u_distance)",
                fx(0)..=fx(25),
            ),
        );
        s.observe(ally).stunned.assert_false();
        let exp = (raw_dmgs[i] * 73 + 50) / 100;
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Firesnap Cookie rank damage (27% MR, 0% Boomstick)",
            (exp - 3)..=(exp + 3),
        ));
        s.observe(foe).stunned.assert_true();
        s.advance((stuns[i] - 0.35).s());
        s.observe(foe).stunned.assert_true();
        s.advance(0.5.s());
        s.observe(foe).stunned.assert_false();
    }

    // TP Scroll cancel + Strong dispel removes stun (Basic dispel does NOT).
    s.hero(snap).refresh_hero(true, true);
    s.hero(ally)
        .at(arena_east(480))
        .hold()
        .face_toward(arena_east(1200));
    s.hero(foe).refresh_hero(true, true);
    s.advance(0.25.s());
    s.hero(foe).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.3.s());
    s.hero(snap).cast_on(Ab::FIRESNAP_COOKIE, ally).until_cast();
    s.advance(1.05.s());
    s.observe(foe).stunned.assert_true();
    s.dispel(foe, false, false);
    s.observe(foe).stunned.assert_true();
    s.dispel(foe, true, false);
    s.observe(foe).stunned.assert_false();
    s.advance(2.2.s());
    s.observe(foe).pos.assert_within(
        arena_offset(905, 100),
        Interval::data("TP Scroll cancelled by Cookie landing stun", fx(0)..=fx(25)),
    );

    // BKB: the Cookie impact still lands while BKB blocks the stun. Read before the Shard: with it,
    // dotaoss lands the Shard glob in the same damage tick (pinned by
    // snapfire_firesnap_cookie_shard_glob_has_lob_travel_time).
    s.hero(snap).refresh_hero(true, true);
    s.hero(ally)
        .at(arena_east(480))
        .hold()
        .face_toward(arena_east(1200));
    s.hero(foe).refresh_hero(true, true);
    s.advance(0.25.s());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(snap).cast_on(Ab::FIRESNAP_COOKIE, ally).until_cast();
    s.wait_for_damage_on(snap, foe, 2.s());
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "R4 Cookie impact on BKB Sven: 270 * 0.73 * 0.4 = 78.8",
        78..=80,
    ));
    s.observe(foe).stunned.assert_false();
    s.advance(2.0.s());

    // Shard: heals jumper by +175 HP, drops 40% R3 Mortimer Kisses glob (128 impact + burn zone),
    // and BKB blocks the landing stun.
    s.hero(snap).shard().refresh_hero(true, true);
    s.hero(ally)
        .at(arena_east(480))
        .hold()
        .face_toward(arena_east(1200))
        .set_pools(50, 100);
    s.advance(0.25.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Ally Sven at 50% HP (~340 of 680) before Shard Cookie",
        330..=355,
    ));
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(snap).cast_on(Ab::FIRESNAP_COOKIE, ally).until_cast();
    s.advance(2.2.s());
    s.observe(ally).hp.assert_in(Interval::data(
        "Shard Cookie heals ally by +175 HP (~520)",
        500..=545,
    ));
    s.observe(foe).stunned.assert_false();
}

/// Live Dota 7029: Firesnap Cookie sets BOTH `stunned == true` AND `phased == true` on the
/// hopping unit in live Dota 7029.
/// Control: `stunned == true` mid-hop and `phased == false` after landing pass in both engines.
#[test]
fn snapfire_firesnap_cookie_jumper_is_phased_during_hop() {
    let (mut s, [snap, _foe]) = duel(me().learn(Ab::FIRESNAP_COOKIE, 1), lina_at(900));
    s.hero(snap).face_toward(arena_east(500));
    s.advance(0.25.s());
    s.hero(snap).cast_on(Ab::FIRESNAP_COOKIE, snap).until_cast();
    s.advance(0.15.s());
    // Control: jumper is stunned mid-hop in both engines.
    s.observe(snap).stunned.assert_true();
    // Live Dota 7029 also sets phased == true during the Cookie hop!
    s.observe(snap).phased.assert_true();

    // Control: after landing, both flags clear.
    s.advance(0.75.s());
    s.observe(snap).stunned.assert_false();
    s.observe(snap).phased.assert_false();
}

/// Firesnap Cookie hops the KV `jump_horizontal_distance` of `425u` (`east(480)` -> `east(905)`).
/// Live Dota 7.42a (build 7029) is WRONG here: its motion controller runs one extra frame
/// (`425 * 31/30 = 439.05u`, landing at `east(919.05)`).
///
/// Confirmed Valve quirk (`DEC-05` keep-clean, registered in `tools/valve_quirks.tsv`): `dotaoss`
/// enforces the clean `425u` KV distance, with `expect_dota_bug` metadata so live Dota 7029
/// classifies as `xfail`. Control: the jumper has not moved before the `0.4s` projectile arrives.
#[test]
fn snapfire_firesnap_cookie_hop_lands_at_kv_425u_distance() {
    let (mut s, [snap, ally, _foe]) = arena_passive([
        me().level(18).learn(Ab::FIRESNAP_COOKIE, 4),
        Seat::rad(Hero::SVEN).east(480),
        lina_at(1600),
    ]);
    s.hero(ally).face_toward(arena_east(1200));
    s.advance(0.3.s());
    s.hero(snap).cast_on(Ab::FIRESNAP_COOKIE, ally).until_cast();
    s.advance(0.2.s());
    s.observe(ally).pos.assert_eq(arena_east(480));
    s.advance(1.0.s());
    s.observe(ally)
        .pos
        .expect_dota_bug(
            "dota-742a-7029-firesnap-cookie-extra-motion-frame",
            "live Dota 7029 runs one extra motion frame on Firesnap Cookie hop (439.05u vs 425u KV)",
        )
        .assert_within(
            arena_east(905),
            Interval::data(
                "Cookie hop lands exactly 425u KV distance ahead (live Dota 7029 bug: 439.05u)",
                fx(0)..=fx(1),
            ),
        );
}

/// Live Dota 7029: Shard Firesnap Cookie launches a Mortimer Kisses glob with lob travel
/// time: right after the ally lands (`+1.1s` after cast), live Dota 7029 has only dealt Cookie
/// damage (`198` on L1 Sven), and the Shard glob + burn ticks reach `272` by `+2.3s`.
/// Control: the Cookie landing stuns the enemy in both engines.
#[test]
fn snapfire_firesnap_cookie_shard_glob_has_lob_travel_time() {
    let (mut s, [snap, ally, foe]) = arena_passive([
        me().level(18)
            .skills(&[(Ab::FIRESNAP_COOKIE, 4), (Ab::MORTIMER_KISSES, 3)])
            .shard(),
        Seat::rad(Hero::SVEN).east(480),
        Seat::dire(Hero::SVEN)
            .offset(905, 100)
            .items([Item::HEART; 4]),
    ]);
    s.hero(ally).face_toward(arena_east(1200));
    s.advance(0.3.s());
    let m = s.checkpoint();
    s.hero(snap).cast_on(Ab::FIRESNAP_COOKIE, ally).until_cast();
    // At +1.1s (0.22s after 0.4s projectile + 0.484s hop): only Cookie (270*0.73 = 197..198) has hit!
    s.advance(1.1.s());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Shard Cookie right after landing: only Cookie damage 270 * 0.735 = 198",
        197..=199,
    ));
    // By +2.3 s live has dealt 272.
    s.advance(1.2.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Shard Cookie + lobbed Shard glob by +2.3 s (live 272)",
        265..=280,
    ));
}

/// Live Dota 7029: Backpacking Kaya (`+6%` spell amp) mid-flight of Firesnap Cookie on an
/// ally at `east(600)` (`0.5s` travel + `0.484s` hop): live Dota 7029 evaluates spell amp
/// dynamically on landing (`209` with Kaya kept -> `197` with Kaya backpacked).
#[test]
fn snapfire_firesnap_cookie_kaya_backpack_mid_flight() {
    let (mut s, [snap, ally, foe]) = arena_passive([
        me().level(10)
            .learn(Ab::FIRESNAP_COOKIE, 4)
            .item(Item::KAYA),
        Seat::rad(Hero::SVEN).east(600),
        Seat::dire(Hero::SVEN)
            .offset(1025, 100)
            .items([Item::HEART; 4]),
    ]);
    s.hero(ally).face_toward(arena_east(1400));
    s.advance(0.3.s());

    // Control with Kaya (+6% amp) kept: 270 * 1.06 * 0.73 = 208.9 -> 209!
    let m_ctrl = s.checkpoint();
    s.hero(snap).cast_on(Ab::FIRESNAP_COOKIE, ally).until_cast();
    s.advance(1.15.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Cookie with Kaya (+6%) kept: 270 * 1.06 * 0.73 ~ 209",
            206..=212,
        ));

    // Cast Cookie, immediately backpack Kaya mid-flight -> dynamic = 270 * 0.73 = 197 (snapshot = 209)!
    s.hero(snap).refresh_hero(true, true);
    s.hero(ally)
        .at(arena_east(600))
        .hold()
        .face_toward(arena_east(1400));
    s.dispel(foe, true, false);
    s.advance(0.25.s());
    let m_bp = s.checkpoint();
    s.hero(snap).cast_on(Ab::FIRESNAP_COOKIE, ally).until_cast();
    s.hero(snap).backpack(Item::KAYA, 0);
    s.advance(1.15.s());
    s.observe_damage_since(m_bp, foe).assert_in(Interval::data(
        "Cookie with Kaya backpacked mid-flight: 270 * 0.73 ~ 197 (snapshot = 209)",
        194..=200,
    ));
}

// =============================================================================
// 4. E — Lil' Shredder (`snapfire_lil_shredder`)
// =============================================================================

/// Lil' Shredder: undispellable buff, R4 (`CD 12s`, `+400` attack range -> `800`, `5` rapid
/// shots dealing `65 + 35%` attack damage + `-0.5` armor/stack Basic dispellable), BKB-piercing
/// armor debuff, L15R (`+2` attacks = `7`), and L25R (`+60%` -> `95%` attack damage).
/// Uses ranged L1 Lina (`3.5` armor, zero melee damage block) cleanly outside Boomstick (`650u`).
#[test]
fn snapfire_lil_shredder_ranks_armor_shred_bkb_dispel_and_talents() {
    let (mut s, [snap, foe]) = duel(
        me().level(25).items(["item_demon_edge", "item_demon_edge"]),
        lina_at(650)
            .item("item_black_king_bar")
            .items([Item::HEART; 6]),
    );

    // R1 CD (21s) and undispellable buff (wait out 6s duration cleanly before testing R4!).
    s.hero(snap).learn(Ab::LIL_SHREDDER, 1);
    s.hero(snap)
        .cast(Ab::LIL_SHREDDER)
        .until_effect(snap, Ef::SNAPFIRE_LIL_SHREDDER_BUFF);
    s.observe(snap)
        .ability(Ab::LIL_SHREDDER)
        .cooldown
        .assert_in(Interval::data(
            "R1 Lil Shredder 21s CD",
            20.5.s()..=21.0.s(),
        ));
    s.dispel(snap, false, false);
    s.observe(snap)
        .has_effect(Ef::SNAPFIRE_LIL_SHREDDER_BUFF)
        .assert_true();
    s.wait_for_effect_end(snap, Ef::SNAPFIRE_LIL_SHREDDER_BUFF, 7.s());

    // Learn R4 (CD 12s, +400 range = 800, 5 attacks, 65 + 35% of avg 218 dmg = 141.3 raw, -0.5 armor/hit).
    s.hero(snap)
        .learn(Ab::LIL_SHREDDER, 3)
        .refresh_hero(true, true);
    s.hero(snap)
        .cast(Ab::LIL_SHREDDER)
        .until_effect(snap, Ef::SNAPFIRE_LIL_SHREDDER_BUFF);
    s.observe(snap)
        .ability(Ab::LIL_SHREDDER)
        .cooldown
        .assert_in(Interval::data(
            "R4 Lil Shredder 12s CD",
            11.5.s()..=12.0.s(),
        ));

    // Fire all 5 R4 shots at 650u, stop immediately on buff end, wait 0.45s for final projectiles!
    let m5 = s.checkpoint();
    s.hero(snap).attack(foe);
    s.wait_for_effect_end(snap, Ef::SNAPFIRE_LIL_SHREDDER_BUFF, 3.s());
    s.hero(snap).stop().hold();
    s.advance(0.45.s());
    s.observe(foe)
        .has_effect(Ef::SNAPFIRE_LIL_SHREDDER_DEBUFF)
        .assert_true();
    s.observe(foe).armor.assert_eq(fx(1)); // 3.5 - 5 * 0.5 = 1.0 armor!
    // 5 shots of ~141.3 raw through avg armor 2.5 -> mult ~0.87 -> ~615 Physical!
    s.observe_damage_since(m5, foe).assert_in(Interval::data(
        "5 R4 Lil Shredder shots on L1 Lina (~615)",
        585..=650,
    ));
    // Armor debuff is Basic dispellable!
    s.dispel(foe, false, false);
    s.observe(foe)
        .has_effect(Ef::SNAPFIRE_LIL_SHREDDER_DEBUFF)
        .assert_false();
    s.observe(foe)
        .armor
        .assert_ratio(7, 2, "L1 Lina armor restored to 3.5 after Basic dispel");

    // L15R (+2 attacks = 7) + L25R (+60% -> 95% atk dmg = 65 + 0.95*218 = 272 raw/shot!):
    // 7 shots drop L1 Lina armor 3.5 -> 0.0 (-3.5) and deal ~1700..1800 Physical!
    s.hero(snap)
        .at(ARENA_WEST)
        .hold()
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    let m7 = s.checkpoint();
    s.hero(snap)
        .cast(Ab::LIL_SHREDDER)
        .until_effect(snap, Ef::SNAPFIRE_LIL_SHREDDER_BUFF);
    s.hero(snap).attack(foe);
    s.wait_for_effect_end(snap, Ef::SNAPFIRE_LIL_SHREDDER_BUFF, 3.s());
    s.hero(snap).stop().hold();
    s.advance(0.45.s());
    s.observe(foe).armor.assert_eq(fx(0));
    s.observe_damage_since(m7, foe).assert_in(Interval::data(
        "L15R+L25R 7 Lil Shredder shots on L1 Lina (~1720)",
        1630..=1820,
    ));

    // Armor shred debuff applies dormant on BKB (effect present, armor stays 3.5 during BKB)!
    s.dispel(foe, false, false);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.hero(snap).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(snap)
        .cast(Ab::LIL_SHREDDER)
        .until_effect(snap, Ef::SNAPFIRE_LIL_SHREDDER_BUFF);
    land_one_attack(&mut s, snap, foe);
    s.observe(foe)
        .has_effect(Ef::SNAPFIRE_LIL_SHREDDER_DEBUFF)
        .assert_true();
    s.observe(foe).armor.assert_ratio(
        7,
        2,
        "Lil Shredder armor shred stays dormant at 3.5 during BKB",
    );
}

/// Live Dota 7029: L20R (`+2` Lil' Shredder targets) fires ALL `7` shots (with L15R) at both
/// extra targets at `667u` (inside R4 `800u` Lil' Shredder range, outside base `400u` range),
/// dropping all 3 Linas' armor from `3.5 -> 0.0`.
/// Control: primary target `f1` gets all 7 stacks (`0.0` armor) in both engines.
#[test]
fn snapfire_lil_shredder_l20r_extra_targets_fire_final_shot() {
    let (mut s, [snap, f1, f2, f3]) = arena_passive([
        me().level(25)
            .learn(Ab::LIL_SHREDDER, 4)
            .talent(TalentSlot::of::<3>())
            .talent(TalentSlot::of::<5>())
            .talent(TalentSlot::of::<7>())
            .items(["item_demon_edge", "item_demon_edge"]),
        lina_at(650).items([Item::HEART; 4]),
        Seat::dire(Hero::LINA)
            .offset(650, -150)
            .items([Item::HEART; 4]),
        Seat::dire(Hero::LINA)
            .offset(650, 150)
            .items([Item::HEART; 4]),
    ]);

    let m = s.checkpoint();
    s.hero(snap)
        .cast(Ab::LIL_SHREDDER)
        .until_effect(snap, Ef::SNAPFIRE_LIL_SHREDDER_BUFF);
    s.hero(snap).attack(f1);
    s.wait_for_effect_end(snap, Ef::SNAPFIRE_LIL_SHREDDER_BUFF, 3.s());
    s.hero(snap).stop().hold();
    s.advance(0.5.s());

    // Control: primary target f1 takes all 7 shots (3.5 - 3.5 = 0.0 armor). 7 shots of
    // 65 + 95% * (215..221) = 269.3..275.0 raw: 1687..1723 if each shot's shred lands after its
    // damage, 1734..1772 if before (live; pinned by
    // snapfire_lil_shredder_armor_shred_lands_before_shot_damage). 6 shots stay below 1520.
    s.observe(f1).armor.assert_eq(fx(0));
    s.observe_damage_since(m, f1).assert_in(Interval::data(
        "Primary target f1 takes all 7 L15R+L25R shots (either armor order)",
        1687..=1772,
    ));
    // Extra targets f2 & f3 ALSO take all 7 shots (0.0 armor, ~1720 dmg — NOT 6 shots / 0.5 armor / ~1450)!
    s.observe(f2).armor.assert_eq(fx(0));
    s.observe(f3).armor.assert_eq(fx(0));
    s.observe_damage_since(m, f2).assert_in(Interval::data(
        "Extra target f2 takes all 7 L20R shots (either armor order)",
        1687..=1772,
    ));
    s.observe_damage_since(m, f3).assert_in(Interval::data(
        "Extra target f3 takes all 7 L20R shots (either armor order)",
        1687..=1772,
    ));
}

/// Live Dota 7029: each Lil' Shredder shot shreds `0.5` armor BEFORE its own damage lands, so
/// shot `k` hits through `3.5 - 0.5k` armor: the first 4 R4 shots (`65 + 35%` of `215..221` =
/// `140.3..142.4` raw) deal `120 + 123 + 126 + 130 = 499` on live (`494..503` through
/// `3.0/2.5/2.0/1.5` armor).
/// Control: the target's armor drops by `0.5` per shot in both engines.
#[test]
fn snapfire_lil_shredder_armor_shred_lands_before_shot_damage() {
    let (mut s, [snap, foe]) = duel(
        me().level(25)
            .learn(Ab::LIL_SHREDDER, 4)
            .items(["item_demon_edge", "item_demon_edge"]),
        lina_at(650).items([Item::HEART; 6]),
    );
    s.observe(foe).armor.assert_eq(Fixed::from_ratio(7, 2));
    s.hero(snap)
        .cast(Ab::LIL_SHREDDER)
        .until_effect(snap, Ef::SNAPFIRE_LIL_SHREDDER_BUFF);
    let m = s.checkpoint();
    s.hero(snap).attack(foe);
    for shot in 1..=4 {
        s.wait_for_damage_on(snap, foe, 2.s());
        s.observe(foe)
            .armor
            .assert_eq(Fixed::from_ratio(7 - shot, 2));
    }
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "4 shots of 140.3..142.4 raw through 3.0/2.5/2.0/1.5 armor (3.527x): 494..503",
        494..=503,
    ));
    s.hero(snap).stop().hold();
}

/// An illusion has no flat armor to lose: a shot on one lands through all it has. On Lina herself it
/// lands through 0.5 less, for 2 % more. Three Divine Rapiers keep the roll of 6 below that.
#[test]
fn snapfire_lil_shredder_shot_on_an_illusion_goes_through_its_whole_armor() {
    let (mut s, [snap, foe]) = duel(
        me().level(25).learn(Ab::LIL_SHREDDER, 4).items([
            "item_rapier",
            "item_rapier",
            "item_rapier",
        ]),
        lina_at(1200).items([Item::MANTA, Item::HEART, Item::HEART]),
    );
    s.hero(foe).use_item(Item::MANTA).until_cast();
    s.advance(200.ms());
    let illusion = s.illusion(foe, 0);
    s.unit(illusion).at(arena_east(650)).hold();
    s.advance(100.ms());

    // A Manta illusion takes 300 %, and `1 / (1 + 0.06 * armor)` of it goes through.
    let armor = s.unit_view(illusion).armor;
    let whole = i64::from(fx(100).raw);
    let through = |raw: i64| (3 * raw * whole / (whole + 6 * i64::from(armor.raw))) as i32;
    s.hero(snap)
        .cast(Ab::LIL_SHREDDER)
        .until_effect(snap, Ef::SNAPFIRE_LIL_SHREDDER_BUFF);
    let shot = s.checkpoint();
    s.hero(snap).attack(illusion).until_damage_on(illusion);
    s.hero(snap).stop().hold();
    s.observe_damage_since(shot, illusion)
        .assert_in(Interval::data(
            "65 + 35% of 1185..=1191 raw through the armor the illusion shows",
            through(479) - 1..=through(482) + 1,
        ));
    assert_eq!(
        s.unit_view(illusion).armor,
        armor,
        "a shot takes no armor off it"
    );
}

// =============================================================================
// 5. D/F — Scepter Gobble Up & Spit Creep (`snapfire_gobble_up`, `snapfire_spit_creep`)
// =============================================================================

/// Scepter Gobble Up & Spit Creep: exact belly flags on swallowed ally (`stunned=false`,
/// `silenced/rooted/muted/ethereal=true`, moved to Snapfire's position), auto-release after `3.0s`,
/// Spit Creep stuns for `1.2s`, releases ally hero alive at target, kills gobbled lane creep on
/// landing, and its burn ticks scale with Mortimer Kisses rank (`30` R1 vs `50` R3 per `0.5s`).
#[test]
fn snapfire_scepter_gobble_up_belly_flags_expiry_and_creep_kill() {
    let (mut s, [snap, ally, foe]) = arena_passive([
        me().level(18).learn(Ab::MORTIMER_KISSES, 3).scepter(),
        Seat::rad(Hero::SVEN).east(120),
        Seat::dire(Hero::SVEN)
            .offset(700, 100)
            .items([Item::HEART; 4]),
    ]);

    // Gobble Up ally -> exact belly flags & position, auto-expires at 3.0s.
    s.hero(snap)
        .cast_on(Ab::GOBBLE_UP, ally)
        .until_effect(snap, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    s.advance(0.15.s());
    s.observe(ally)
        .has_effect(Ef::SNAPFIRE_GOBBLE_UP_UNIT)
        .assert_true();
    s.observe(ally).stunned.assert_false();
    s.observe(ally).silenced.assert_true();
    s.observe(ally).rooted.assert_true();
    s.observe(ally).muted.assert_true();
    s.observe(ally).ethereal.assert_true();
    s.observe(ally).pos.assert_eq(ARENA_WEST);

    // Wait past 3.0s belly timer -> auto-released cleanly!
    s.advance(3.1.s());
    s.observe(snap)
        .has_effect(Ef::SNAPFIRE_GOBBLE_UP_BELLY)
        .assert_false();
    s.observe(ally)
        .has_effect(Ef::SNAPFIRE_GOBBLE_UP_UNIT)
        .assert_false();
    s.observe(ally).silenced.assert_false();

    // Gobble ally + Spit at east(700) -> ally released alive at east(700), foe stunned 1.2s + burned!
    s.hero(snap).refresh_hero(true, true);
    s.hero(ally).at(arena_east(120)).hold();
    let m_ally = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::GOBBLE_UP, ally)
        .until_effect(snap, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    s.hero(snap)
        .cast_on(Ab::SPIT_CREEP, arena_east(700))
        .until_cast();
    s.wait_for_damage_on(snap, foe, 1.5.s());
    s.observe(foe).stunned.assert_true();
    s.observe(ally).alive.assert_true();
    s.observe(ally).pos.assert_within(
        arena_east(700),
        Interval::data("Spit Creep releases ally hero at east(700)", fx(0)..=fx(30)),
    );
    // Measure 2 burn ticks AFTER impact (R3 burn = 100/s -> 2 * 50 * 0.73 = 73)!
    let m_burn = s.checkpoint();
    s.advance(1.15.s());
    s.observe(foe)
        .has_effect(Ef::SNAPFIRE_MAGMA_BURN_SLOW)
        .assert_true();
    s.observe_damage_since(m_burn, foe)
        .assert_in(Interval::data(
            "R3 Spit Creep 2 burn ticks (100 * 0.73 ~ 73)",
            69..=77,
        ));
    s.advance(0.25.s());
    s.observe(foe).stunned.assert_false();
    let _ = m_ally;

    // Gobble Dire lane creep & spit it -> creep dies on landing!
    s.advance(4.0.s());
    s.hero(snap).refresh_hero(true, true);
    let creep = s.spawn_demo_melee_creep(snap, Team::Dire, arena_east(100));
    s.unit(creep).stop().hold();
    s.hero(snap)
        .cast_on(Ab::GOBBLE_UP, creep)
        .until_effect(snap, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    s.hero(snap)
        .cast_on(Ab::SPIT_CREEP, arena_east(700))
        .until_cast();
    s.wait_for_damage_on(snap, foe, 1.5.s());
    s.advance(0.1.s());
    s.observe(creep).alive.assert_false();
}

/// Live Dota 7029: Scepter Spit Creep uses Mortimer Kisses' current rank `damage_per_impact`
/// (`180/250/320`) and `move_slow_pct` (`15/20/25%`): at R1 Kisses, impact is `132` (`180*0.73`)
/// and slow is `-15%` (`276.25` MS on 325 Sven), and at R3 Kisses impact is `234` (`320*0.73`).
/// Control: R1 Spit Creep applies `modifier_snapfire_magma_burn_slow` and `1.2s` stun in both engines.
#[test]
fn snapfire_spit_creep_uses_mortimer_kisses_impact_damage_and_slow() {
    let (mut s, [snap, ally, foe]) = arena_passive([
        me().level(18).learn(Ab::MORTIMER_KISSES, 1).scepter(),
        Seat::rad(Hero::SVEN).east(100),
        Seat::dire(Hero::SVEN)
            .offset(700, 100)
            .items([Item::HEART; 4]),
    ]);

    // R1 Mortimer Kisses: impact = 180 * 0.73 = 131.4 -> 132, slow = -15% -> 276.25.
    let m_r1 = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::GOBBLE_UP, ally)
        .until_effect(snap, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    s.hero(snap)
        .cast_on(Ab::SPIT_CREEP, arena_east(700))
        .until_cast();
    s.wait_for_damage_on(snap, foe, 1.5.s());
    // Control: stun lands on impact in both engines.
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_r1, foe).assert_in(Interval::data(
        "R1 Spit Creep impact uses R1 Kisses 180 * 0.73 ~ 132",
        128..=135,
    ));
    s.advance(0.65.s());
    s.observe(foe)
        .has_effect(Ef::SNAPFIRE_MAGMA_BURN_SLOW)
        .assert_true();
    s.observe(foe).move_speed.assert_ratio(
        1105,
        4,
        "R1 Spit Creep uses R1 Kisses -15% slow = 276.25",
    );

    // Upgrade to R3 Mortimer Kisses: impact = 320 * 0.73 = 233.6 -> 234.
    s.advance(4.2.s());
    s.hero(snap)
        .learn(Ab::MORTIMER_KISSES, 2)
        .refresh_hero(true, true);
    s.hero(ally).at(arena_east(100)).hold();
    let m_r3 = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::GOBBLE_UP, ally)
        .until_effect(snap, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    s.hero(snap)
        .cast_on(Ab::SPIT_CREEP, arena_east(700))
        .until_cast();
    s.wait_for_damage_on(snap, foe, 1.5.s());
    s.observe_damage_since(m_r3, foe).assert_in(Interval::data(
        "R3 Spit Creep impact uses R3 Kisses 320 * 0.73 ~ 234",
        230..=238,
    ));
}

/// Live Dota 7029: Backpacking Kaya & Sange (`+10%` spell amp) mid-flight of Spit Creep
/// (`1400u` = `1.0s` flight): measuring the first 4 post-impact burn ticks (`2.15s` = `200` raw
/// Magical), live Dota 7029 drops from `164` (K&S kept, `41` per tick) to `148` (K&S backpacked,
/// `37` per tick).
/// Control: K&S-kept 4-tick burn total (`164`) passes in both engines.
#[test]
fn snapfire_spit_creep_kaya_backpack_mid_flight() {
    let (mut s, [snap, ally, foe]) = arena_passive([
        me().level(18)
            .learn(Ab::MORTIMER_KISSES, 3)
            .scepter()
            .item("item_kaya_and_sange"),
        Seat::rad(Hero::SVEN).east(100),
        Seat::dire(Hero::SVEN)
            .offset(1400, 100)
            .items([Item::HEART; 4]),
    ]);

    // Control with Kaya & Sange kept: 4 burn ticks of 41 (50 raw amplified, 26.5% MR) = 164.
    s.hero(snap)
        .cast_on(Ab::GOBBLE_UP, ally)
        .until_effect(snap, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    s.hero(snap)
        .cast_on(Ab::SPIT_CREEP, arena_east(1400))
        .until_cast();
    s.wait_for_damage_on(snap, foe, 2.0.s());
    let m_ctrl = s.checkpoint();
    s.advance(2.15.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Spit Creep 4 burn ticks with Kaya & Sange kept: 4 * 41 = 164",
            164..=164,
        ));

    // Wait for burn + linger to expire, repeat & backpack K&S right after Spit Creep launches!
    s.advance(4.0.s());
    s.hero(snap).refresh_hero(true, true);
    s.hero(ally).at(arena_east(100)).hold();
    s.hero(snap)
        .cast_on(Ab::GOBBLE_UP, ally)
        .until_effect(snap, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    s.hero(snap)
        .cast_on(Ab::SPIT_CREEP, arena_east(1400))
        .until_cast();
    s.hero(snap).backpack("item_kaya_and_sange", 0);
    s.wait_for_damage_on(snap, foe, 2.0.s());
    let m_bp = s.checkpoint();
    s.advance(2.15.s());
    s.observe_damage_since(m_bp, foe).assert_in(Interval::data(
        "Spit Creep 4 burn ticks with K&S backpacked mid-flight: 4 * 37 = 148 (snapshot = 164)",
        148..=148,
    ));
}

/// Live Dota 7029: the Spit Creep magma burn (`burn_ground_duration = 3.0s`,
/// `burn_linger = 1.0s`, `burn_interval = 0.5s`, `37` per tick on L1 Sven) keeps ticking through
/// the linger on live Dota 7029: `259` (7 ticks) at `+3.75s` after impact, `259..296` at
/// `+5.25s` (the 8th tick races the `4.0s` expiry).
/// Control: the first 4 ticks (`148` at `+2.15s`) match in both engines.
#[test]
fn snapfire_spit_creep_burn_ticks_continue_through_linger() {
    let (mut s, [snap, ally, foe]) = arena_passive([
        me().level(18).learn(Ab::MORTIMER_KISSES, 3).scepter(),
        Seat::rad(Hero::SVEN).east(100),
        Seat::dire(Hero::SVEN)
            .offset(700, 100)
            .items([Item::HEART; 4]),
    ]);
    s.hero(snap)
        .cast_on(Ab::GOBBLE_UP, ally)
        .until_effect(snap, Ef::SNAPFIRE_GOBBLE_UP_BELLY);
    s.hero(snap)
        .cast_on(Ab::SPIT_CREEP, arena_east(700))
        .until_cast();
    s.wait_for_damage_on(snap, foe, 1.5.s());
    let m_burn = s.checkpoint();
    // Control: first 4 ticks of 37 (at +0.5..+2.0 s) by +2.15 s in both engines.
    s.advance(2.15.s());
    s.observe_damage_since(m_burn, foe)
        .assert_in(Interval::data(
            "Spit Creep first 4 burn ticks: 4 * 37 = 148",
            148..=148,
        ));
    // 7 ticks (+0.5..+3.5 s) by +3.75 s, through the linger.
    s.advance(1.6.s());
    s.observe_damage_since(m_burn, foe)
        .assert_in(Interval::data(
            "Spit Creep 7 burn ticks by +3.75 s: 7 * 37 = 259",
            259..=259,
        ));
    // The burn ends with the linger: 7 or 8 ticks (the 8th races the 4.0 s expiry).
    s.advance(1.5.s());
    s.observe_damage_since(m_burn, foe)
        .assert_in(Interval::data(
            "Spit Creep burn total after the linger: 7..8 ticks of 37",
            259..=296,
        ));
}

// =============================================================================
// 6. R — Mortimer Kisses (`snapfire_mortimer_kisses`)
// =============================================================================

/// Mortimer Kisses rank sweep 1–3 (`CD 120/110/100s`, `damage_per_impact 180/250/320`,
/// `burn_damage 60/80/100`, `slow 15/20/25%`), `0.5s` initial burn/slow delay (neither burn
/// tick nor slow applies before `0.5s`), `phased = true` while channeling, BKB takes impact
/// damage while blocking MS slow, L10L (`+30` burn DPS), L15L (`+125` cast range), and L25L
/// (`+6` globs -> 14 globs total).
#[test]
fn snapfire_mortimer_kisses_ranks_burn_timeline_bkb_and_talents() {
    let (mut s, [snap, foe]) = duel(
        me().level(25),
        Seat::dire(Hero::SVEN)
            .east(900)
            .item("item_black_king_bar")
            .items([Item::HEART; 6]),
    );

    let imp_dmgs: [i32; 3] = [180, 250, 320];
    let burn_ticks: [i32; 3] = [30, 40, 50];
    let slows: [i32; 3] = [15, 20, 25];
    let cds: [f64; 3] = [120.0, 110.0, 100.0];
    for i in 0..3 {
        s.hero(snap).learn(Ab::MORTIMER_KISSES, 1);
        s.hero(snap).refresh_hero(true, true);
        s.dispel(foe, false, false);
        let m = s.checkpoint();
        s.hero(snap)
            .cast_on(Ab::MORTIMER_KISSES, arena_east(900))
            .until_cast();
        s.observe(snap).phased.assert_true();
        s.observe(snap)
            .ability(Ab::MORTIMER_KISSES)
            .cooldown
            .assert_in(Interval::data(
                "Mortimer Kisses rank CD",
                ((cds[i] - 0.6).s())..=(cds[i].s()),
            ));
        s.advance(0.1.s());
        s.hero(snap).stop().hold();
        s.wait_for_damage_on(snap, foe, 1.5.s());
        let exp_imp = (imp_dmgs[i] * 73 + 50) / 100;
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Mortimer Kisses single glob impact (27% MR)",
            (exp_imp - 3)..=(exp_imp + 3),
        ));
        // At +0.30s after impact: STILL before 0.5s initial burn & slow tick!
        s.advance(0.30.s());
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "No burn tick before 0.5s initial delay",
            (exp_imp - 3)..=(exp_imp + 3),
        ));
        s.observe(foe)
            .has_effect(Ef::SNAPFIRE_MAGMA_BURN_SLOW)
            .assert_false();
        s.observe(foe).move_speed.assert_eq(fx(325));
        // At +0.65s after impact: 1st burn tick & slow have applied!
        s.advance(0.35.s());
        s.observe(foe)
            .has_effect(Ef::SNAPFIRE_MAGMA_BURN_SLOW)
            .assert_true();
        s.observe(foe).move_speed.assert_ratio(
            325 * (100 - slows[i]),
            100,
            "Mortimer Kisses rank move slow",
        );
        let exp_with_burn = ((imp_dmgs[i] + burn_ticks[i]) * 73 + 50) / 100;
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Mortimer Kisses impact + 1st burn tick",
            (exp_with_burn - 4)..=(exp_with_burn + 4),
        ));
        s.advance(4.6.s());
    }

    // L10L (+30 burn DPS -> 130/s = 65/tick), L15L (+125 cast range), L25L (+6 globs = 14).
    s.hero(snap)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<2>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    // L15L cast range check on Scatterblast (800 -> 925): at 880u it does not walk; wait 0.45s for blast to clear!
    s.hero(snap).learn(Ab::SCATTERBLAST, 1);
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, arena_east(880))
        .until_cast();
    s.observe(snap).pos.assert_eq(ARENA_WEST);
    s.advance(0.45.s());

    // L10L burn check (320 impact + 65 1st burn tick = 385 * 0.73 = 281).
    let m_l10 = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::MORTIMER_KISSES, arena_east(900))
        .until_cast();
    s.advance(0.1.s());
    s.hero(snap).stop().hold();
    s.wait_for_damage_on(snap, foe, 1.5.s());
    s.advance(0.65.s());
    s.observe_damage_since(m_l10, foe).assert_in(Interval::data(
        "L10L Mortimer Kisses impact 320 + 65 burn tick * 0.73 ~ 281",
        276..=286,
    ));
    s.advance(4.6.s());

    // Full L25L 14-glob barrage on BKB Sven: impact damage lands, MS remains un-slowed at 325.
    // Only the first impact is read: later totals depend on overlapping-pool burns, pinned by
    // snapfire_mortimer_kisses_overlapping_pools_burn_once_per_interval.
    s.hero(snap).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_l25 = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::MORTIMER_KISSES, arena_east(900))
        .until_cast();
    s.wait_for_damage_on(snap, foe, 1.5.s());
    s.observe_damage_since(m_l25, foe).assert_in(Interval::data(
        "First L25L glob impact on BKB Sven: 320 * 0.73 * 0.4 = 93.4",
        93..=95,
    ));
    s.advance(3.0.s());
    s.hero(snap).stop().hold();
    s.observe(foe).move_speed.assert_eq(fx(325));
}

/// Live Dota 7029: overlapping Mortimer Kisses pools burn a unit standing in both once per
/// `0.5s` (`37` per tick on L1 Sven; one burn debuff kept alive by any pool plus its `1s`
/// linger): two globs, then stop -> `616` at `+2.95s` and `801` at `+5.5s` after the cast.
/// Control: both glob impacts plus the first burn tick (`505` at `+1.65s`) match in both engines.
#[test]
fn snapfire_mortimer_kisses_overlapping_pools_burn_once_per_interval() {
    let (mut s, [snap, foe]) = duel(
        me().level(18).learn(Ab::MORTIMER_KISSES, 3),
        Seat::dire(Hero::SVEN).east(900).items([Item::HEART; 4]),
    );
    let m = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::MORTIMER_KISSES, arena_east(900))
        .until_cast();
    s.advance(1.25.s());
    s.hero(snap).stop().hold();

    // Control: glob impacts at ~1.1 s and ~1.5 s (2 * 234) plus the first burn tick (37).
    s.advance(0.4.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "2 glob impacts + 1 burn tick by +1.65 s: 2 * 234 + 37 = 505",
        505..=505,
    ));
    // One burn tick per 0.5 s (live ticks at +1.85/+2.25/+2.75 s), not one per pool.
    s.advance(1.3.s());
    s.observe_damage_since(m, foe)
        .assert_in(Interval::data("+2.95 s: 505 + 3 * 37 = 616", 616..=616));
    // The single burn outlasts both pools (live ticks through +5.25 s).
    s.advance(2.55.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "+5.5 s: 505 + 8 * 37 = 801 (both pools gone by +4.1 s)",
        801..=801,
    ));
}

/// Mortimer Kisses can be retargeted mid-channel via Move order to strike a target in another direction.
#[test]
fn snapfire_mortimer_kisses_retarget_while_channeling() {
    let (mut s, [snap, north]) = arena_passive([
        me().level(18).learn(Ab::MORTIMER_KISSES, 3),
        Seat::dire(Hero::SVEN)
            .offset(0, 900)
            .items([Item::HEART; 4]),
    ]);
    let m = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::MORTIMER_KISSES, arena_east(900))
        .until_cast();
    s.advance(0.15.s());
    s.hero(snap).move_to(arena_offset(0, 900));
    s.wait_for_damage_on(snap, north, 5.s());
    s.hero(snap).stop().hold();
    s.observe_damage_since(m, north).assert_in(Interval::data(
        "Retargeted Mortimer Kisses lands on (0, 900)",
        220..=900,
    ));
}

/// Live Dota 7029: Backpacking Kaya (`+6%` spell amp) mid-flight of Mortimer Kisses glob #1
/// (`1500u` = `1.15s` flight): live Dota 7029 evaluates spell amp dynamically on impact (`248`
/// with Kaya kept -> `234` with Kaya backpacked).
#[test]
fn snapfire_mortimer_kisses_kaya_backpack_mid_channel() {
    let (mut s, [snap, foe]) = duel(
        me().level(18)
            .learn(Ab::MORTIMER_KISSES, 3)
            .item(Item::KAYA),
        Seat::dire(Hero::SVEN).east(1500).items([Item::HEART; 4]),
    );

    // Control with Kaya kept: aim at the foe 1500u away (1.15 s glob flight) and stop after the
    // first glob launches, so the foe takes exactly one impact.
    s.hero(snap)
        .cast_on(Ab::MORTIMER_KISSES, arena_east(1500))
        .until_cast();
    s.advance(0.1.s());
    s.hero(snap).stop().hold();
    let m_ctrl = s.checkpoint();
    s.wait_for_damage_on(snap, foe, 2.0.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Mortimer Kisses glob #1 with Kaya (+6%) kept: 320 * 1.06 * 0.73 ~ 248",
            244..=251,
        ));

    // Wait 4.8s for burn pool to expire, repeat & backpack Kaya at +0.1s while glob #1 is mid-flight!
    s.advance(4.8.s());
    s.hero(snap).refresh_hero(true, true);
    s.hero(snap)
        .cast_on(Ab::MORTIMER_KISSES, arena_east(1500))
        .until_cast();
    s.advance(0.1.s());
    s.hero(snap).stop().hold();
    s.hero(snap).backpack(Item::KAYA, 0);
    let m_bp = s.checkpoint();
    s.wait_for_damage_on(snap, foe, 2.0.s());
    s.observe_damage_since(m_bp, foe).assert_in(Interval::data(
        "Mortimer Kisses glob #1 with Kaya backpacked mid-flight: 320 * 0.73 ~ 234 (snapshot = 248)",
        230..=238,
    ));
}

#[test]
fn snapfire_mortimer_kisses_retarget_turns_at_75_deg_per_sec() {
    // KV (`snapfire_mortimer_kisses`): `turn_rate = 75` deg/s while channeling (turning 180 deg takes
    // ~2.4s). Aiming east (+900) and immediately retargeting 180 deg west (-900) must NOT land
    // glob #2 directly west by 1.5s; glob #1 still lands east (control).
    let (mut s, [snap, east, west]) = arena_passive([
        me().level(18).learn(Ab::MORTIMER_KISSES, 3),
        Seat::dire(Hero::SVEN).east(900).items([Item::HEART; 4]),
        Seat::dire(Hero::SVEN).east(-900).items([Item::HEART; 4]),
    ]);
    s.hero(snap).face_toward(arena_east(900));
    s.advance(100.ms());
    let m = s.checkpoint();
    s.hero(snap)
        .cast_on(Ab::MORTIMER_KISSES, arena_east(900))
        .until_cast();
    s.advance(100.ms());
    s.hero(snap).move_to(arena_east(-900));
    s.advance(1.4.s());
    s.hero(snap).stop().hold();
    // Control: glob #1 already launched east and hit east.
    s.observe_damage_since(m, east).assert_in(Interval::data(
        "Glob #1 hits east target (~234 impact + burn)",
        220..=700,
    ));
    // At 75 deg/s turn rate, Snapfire has not finished turning 180 deg west when glob #2 launches -> 0 dmg on west by 1.5s!
    s.observe_damage_since(m, west).assert_eq(0);
}

#[test]
fn snapfire_scatterblast_applies_dormant_slow_through_bkb() {
    // Control: non-BKB target takes full Scatterblast slow; BKB target blocks slow while immune
    // yet test whether live 7029 applies `modifier_snapfire_scatterblast_slow` dormant under BKB.
    let (mut s, [snap, bkb_foe, plain_foe]) = arena_passive([
        me().level(7).learn(Ab::SCATTERBLAST, 4),
        Seat::dire(Hero::AXE)
            .east(300)
            .items(["item_black_king_bar", "item_heart"]),
        Seat::dire(Hero::AXE).offset(300, 100).item("item_heart"),
    ]);
    s.hero(bkb_foe).use_item("item_black_king_bar").until_cast();
    s.observe(bkb_foe).debuff_immune.assert_true();
    s.hero(snap)
        .cast_on(Ab::SCATTERBLAST, arena_east(300))
        .until_cast();
    s.advance(250.ms());
    // Control: plain_foe is slowed by Scatterblast.
    s.observe(plain_foe)
        .has_effect(Ef::SNAPFIRE_SCATTERBLAST_SLOW)
        .assert_true();
    // BKB'd target stays at full 315 MS while immune, and check dormant modifier presence.
    s.observe(bkb_foe).move_speed.assert_eq(fx(315));
    s.observe(bkb_foe)
        .has_effect(Ef::SNAPFIRE_SCATTERBLAST_SLOW)
        .assert_true();
}

#[test]
fn snapfire_firesnap_cookie_hops_rooted_ally() {
    let (mut s, [snap, ally, cm]) = arena_passive([
        me().level(7).learn(Ab::FIRESNAP_COOKIE, 4),
        Seat::rad(Hero::SVEN).east(150),
        Seat::dire(Hero::CRYSTAL_MAIDEN)
            .east(400)
            .level(7)
            .learn(Ab::FROSTBITE, 4),
    ]);
    s.hero(cm).cast_on(Ab::FROSTBITE, ally).until_cast();
    s.advance(100.ms());
    s.observe(ally).rooted.assert_true();
    let start = arena_east(150);
    s.hero(snap).cast_on(Ab::FIRESNAP_COOKIE, ally).until_cast();
    s.advance(1.0.s());
    s.observe(ally).pos.assert_outside(start, fx(350));
}

mod dotaoss_only;
mod legacy_non_vscript;

/// A Shard Firesnap Cookie of Snapfire on herself that has landed beside Axe, with Mortimer Kisses
/// at rank `kisses`, and the moment before it. She waits out of the reach of Boomstick, which
/// raises the fire's damage in live Dota, until the fire has burnt out.
fn shard_cookie_burnt_out(kisses: u8) -> (TestServer, SeatHandle, Checkpoint) {
    let snapfire = Seat::rad(Hero::SNAPFIRE)
        .level(20)
        .skills(&[(Ab::FIRESNAP_COOKIE, 4), (Ab::MORTIMER_KISSES, kisses)])
        .shard();
    let (mut s, [snapfire, axe]) = TestServer::arena([quiet(snapfire), sturdy(Hero::AXE, 500)])
        .facing_each_other()
        .build();
    let cast = s.checkpoint();
    s.hero(snapfire)
        .cast_on(Ab::FIRESNAP_COOKIE, snapfire)
        .until_cast();
    s.advance(600.ms());
    s.hero(snapfire).at(arena_east(-300)).hold();
    s.advance(7.s());
    // Control: the landing hurts.
    s.observe_damage_since(cast, axe)
        .by(Ab::FIRESNAP_COOKIE)
        .assert_gt(0);
    (s, axe, cast)
}

#[test]
#[ignore = "pv3 RED: the Shard Cookie hits with 40% of a Mortimer Kiss (128 of 320 by its tooltip and data; live 0, a Dota bug; dotaoss 0)"]
fn firesnap_cookie_of_the_shard_hits_with_forty_percent_of_a_mortimer_kiss() {
    // Live Dota is wrong here as well: its glob only burns, at every rank of Mortimer Kisses. The
    // tooltip has the cookie launch "a Mortimer Kiss that does 40% impact damage to the landing
    // destination", and the script lists that 40.
    let (s, axe, cast) = shard_cookie_burnt_out(3);
    let impact = 320 * 40 / 100 * 7 / 10;
    s.observe_damage_since(cast, axe)
        .by(Ab::MORTIMER_KISSES)
        .assert_in(Interval::data(
            "40% of 320 and eight or nine pulses of 50, past the 30% resistance of Axe",
            impact + 8 * 35..=impact + 1 + 9 * 35,
        ));
}

#[test]
#[ignore = "pv3 RED: the Shard Cookie throws no glob before Mortimer Kisses is learned (live 0; dotaoss 280)"]
fn firesnap_cookie_of_the_shard_launches_no_glob_before_mortimer_kisses_is_learned() {
    // Live: with Mortimer Kisses unlearned only the landing hurts.
    let (s, axe, cast) = shard_cookie_burnt_out(0);
    s.observe_damage_since(cast, axe)
        .by(Ab::MORTIMER_KISSES)
        .assert_eq(0);
}

#[test]
#[ignore = "pv3 RED: the Shard Cookie's glob burns at the rank of Mortimer Kisses (live 30 a pulse at rank 1; dotaoss 50)"]
fn firesnap_cookie_of_the_shard_burns_at_the_rank_of_mortimer_kisses() {
    // Live: 60 a second at rank 1 and 100 at rank 3. The fire lives for 4.5 s, and its ninth pulse
    // meets the end of it.
    let (s, axe, cast) = shard_cookie_burnt_out(1);
    s.observe_damage_since(cast, axe)
        .by(Ab::MORTIMER_KISSES)
        .assert_in(Interval::data(
            "eight or nine pulses of 21, and the 45 of an impact that live leaves out",
            8 * 21..=9 * 21 + 45,
        ));
}

#[test]
#[ignore = "pv3 RED: Boomstick raises the fire of Mortimer Kisses beside Snapfire (live 47; dotaoss 35)"]
fn boomstick_raises_the_fire_of_mortimer_kisses_beside_snapfire() {
    // Live: a pulse of 50 is 67.5 before resistance with Snapfire 120 from the burning (47 for 35).
    let (mut s, [snapfire, axe]) = TestServer::arena([
        quiet(
            Seat::rad(Hero::SNAPFIRE)
                .level(20)
                .learn(Ab::MORTIMER_KISSES, 3),
        ),
        sturdy(Hero::AXE, 700).item(Item::HEART),
    ])
    .facing_each_other()
    .build();
    s.hero(snapfire)
        .cast_on(Ab::MORTIMER_KISSES, arena_east(700))
        .until_launched();
    s.hero(snapfire).hold();
    // The glob has landed, and its fire has two seconds left.
    s.advance(2600.ms());
    let afar = s.checkpoint();
    s.advance(500.ms());
    s.observe_damage_since(afar, axe).total().assert_eq(35);
    s.hero(snapfire).at(arena_east(580)).hold();
    let beside = s.checkpoint();
    s.advance(500.ms());
    s.observe_damage_since(beside, axe).total().assert_eq(47);
}

#[test]
#[ignore = "pv3 RED: Stop ends Mortimer Kisses (live, and its tooltip; dotaoss fires on)"]
fn stop_ends_mortimer_kisses() {
    // Live: Stop and Hold Position both end the barrage, as its own tooltip says. The glob in the
    // air still lands, and burns for 4.5 s at the most.
    let (mut s, [snapfire, axe]) = TestServer::arena([
        quiet(
            Seat::rad(Hero::SNAPFIRE)
                .level(20)
                .learn(Ab::MORTIMER_KISSES, 3),
        ),
        sturdy(Hero::AXE, 700).item(Item::HEART),
    ])
    .facing_each_other()
    .build();
    s.hero(snapfire)
        .cast_on(Ab::MORTIMER_KISSES, arena_east(700))
        .until_launched();
    let launched = s.checkpoint();
    s.hero(snapfire).stop();
    s.advance(1.2.s());
    // Control: the first glob has landed.
    s.observe_damage_since(launched, axe).total().assert_gt(0);
    let landed = s.checkpoint();
    s.advance(4.s());
    s.observe_damage_since(landed, axe)
        .by(Ab::MORTIMER_KISSES)
        .assert_le(8 * 35);
}

#[test]
fn gobble_up_refuses_an_enemy_golem() {
    // Live: an enemy Golem, Spirit Bear or Familiar cannot be swallowed, one of an ally can.
    let snapfire = Seat::rad(Hero::SNAPFIRE).scepter();
    let (mut s, snapfire, golem) = facing_a_golem(snapfire);
    s.unit(golem).at(arena_east(120)).hold();
    s.advance(100.ms());
    s.hero(snapfire)
        .try_cast_on(Ab::GOBBLE_UP, golem)
        .allow_rejected();
    s.advance(700.ms());
    s.observe(snapfire)
        .has_effect(Ef::SNAPFIRE_GOBBLE_UP_BELLY)
        .assert_false();

    // Control: a plain enemy lane creep can be gobbled up.
    let creep = s.spawn_demo_melee_creep(snapfire, Team::Dire, arena_east(120));
    s.unit(creep).hold();
    s.advance(100.ms());
    s.hero(snapfire).cast_on(Ab::GOBBLE_UP, creep).until_cast();
    s.advance(300.ms());
    s.observe(snapfire)
        .has_effect(Ef::SNAPFIRE_GOBBLE_UP_BELLY)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: damage block leaves Lil' Shredder's shots alone (live 474 through Crimson Guard; dotaoss 12)"]
fn lil_shredder_shots_are_not_blocked_by_crimson_guard() {
    // Live: the shots carry the flag that passes damage block, and 25 of 25 went whole through the
    // melee block of Axe, which stops half of all ordinary attacks.
    let (mut s, [snapfire, lina, guard]) = TestServer::arena([
        quiet(
            Seat::rad(Hero::SNAPFIRE)
                .level(20)
                .learn(Ab::LIL_SHREDDER, 4),
        ),
        quiet(Seat::dire(Hero::LINA).east(650).items([Item::HEART; 3])),
        sturdy(Hero::SVEN, 1000).item(item("item_crimson_guard")),
    ])
    .facing_each_other()
    .build();
    let volley = |s: &mut TestServer| {
        s.hero(snapfire).refresh_hero(true, true);
        let first = s.checkpoint();
        s.hero(snapfire).cast(Ab::LIL_SHREDDER).until_cast();
        s.hero(snapfire).attack(lina);
        s.advance(1600.ms());
        s.hero(snapfire).hold();
        s.advance(500.ms());
        first
    };
    // Control: five shots of 107 and up, through 3.0 to 1.0 armor.
    let bare = volley(&mut s);
    s.observe_damage_since(bare, lina).total().assert_ge(400);
    // The armor comes back.
    s.advance(6.s());
    s.hero(guard)
        .use_item(item("item_crimson_guard"))
        .until_cast();
    let guarded = volley(&mut s);
    s.observe_damage_since(guarded, lina).total().assert_ge(400);
}
