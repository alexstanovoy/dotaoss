//! Live-verified (Dota 7.42a build 7029) causal E2E scenario suite for Techies
//! (`npc_dota_hero_techies`).
//!
//! Covers base stats & Universal growth across levels 1–30, L10L (`+150` mana), L25R (`+253`
//! attack damage), attack range (`600`), Mutually Assured Destruction innate (level-1 exposure,
//! passive max-mana regen & Break, death barrel & Aegis skip, Break-on-death persistence, Shard
//! active planted barrel & `30s` CD exposure, Focused Detonate `1.5s` fuse, dynamic `max_mana`
//! scaling), Sticky Bomb (ranks 1–4, `1.2s` flight + chase + `1.5s` latch slow + secondary slow,
//! L20R `+160` dmg, L25L `1.5s` stun & TP cancel, BKB, Basic dispel), Reactive Tazer (ranks 1–4,
//! MS bonus, L15L `+25%` duration & disarm, attack retaliation damage/disarm/Basic-dispel, early
//! Detonate & `0.5s` initial CD, enemy dispel detonation, allied hero & Spirit Bear targeting,
//! dual-caster teardown, BKB attacker), Blast Off! (ranks 1–4, `1.0s` cast point, `0.75s` leap,
//! `20%` current-HP non-lethal Pure self-damage, cast spells mid-leap, Root disable, TP cancel,
//! BKB, L15R `+175` dmg, L20L `-15s` CD, Kaya swap), and Proximity Mines + Scepter Minefield Sign
//! (ranks 1–3, MR burn applied before mine damage, `150..500u` distance falloff, `350u` spacing,
//! L10R `+1` charge, `1s` arm + `1s` prime, BKB, Kaya ward-source interaction, Scepter `+300`
//! cast range, Minefield Sign `+15%` mine dmg & `300` Magical per `200u` moved).

use dotaoss_proto::{
    AbilityId as Ab, EffectId as Ef, Fixed, HeroId as Hero, ItemId as Item, StatusFlags, TalentSlot,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, arena_east, arena_offset,
};

fn me() -> Seat {
    Seat::rad(Hero::TECHIES).at(ARENA_WEST)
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
// 0. Base stats (levels 1–30), Universal growth, attack range, L10L & L25R
// =============================================================================

/// Base stats & Universal hero growth at every level 1–30:
/// STR `19 + 2.6/lvl`, AGI `16 + 1.8/lvl`, INT `25 + 2.7/lvl`,
/// base armor `2 + AGI/6`, base avg dmg `21 + floor(0.45 * (STR + AGI + INT))`,
/// attack range `600` (`600 + 48 = 648` with hulls), MS `310`,
/// plus L10L (`+150` max mana) and L25R (`+253` attack damage).
#[test]
fn techies_base_stats_every_level_1_to_30_talents_and_range() {
    let (mut s, [tech, foe]) = duel(me(), lina_at(700).items([Item::HEART; 2]));

    s.observe(tech).max_hp.assert_eq(580);
    s.observe(tech).max_mana.assert_eq(375);
    s.observe(tech)
        .armor
        .assert_ratio(14, 3, "L1 Techies armor 2 + 16/6");
    s.observe(tech).attack_damage.assert_eq(48);
    s.observe(tech).move_speed.assert_eq(fx(310));
    s.observe(tech).ability(Ab::STICKY_BOMB).level.assert_eq(0);

    // Attack range 600 (+48 hulls = 648): walks at 700u, stationary at 620u.
    land_one_attack(&mut s, tech, foe);
    s.observe(tech).pos.assert_outside(ARENA_WEST, fx(10));
    s.hero(tech).at(ARENA_WEST).hold();
    s.hero(foe).at(arena_east(620)).hold();
    land_one_attack(&mut s, tech, foe);
    s.observe(tech).pos.assert_eq(ARENA_WEST);

    for lvl in 2..=30u8 {
        let d = i32::from(lvl - 1);
        let str_i = 19 + (26 * d) / 10;
        let int_i = 25 + (27 * d) / 10;
        let agi_tenths = 160 + 18 * d;
        let total_tenths = 600 + 71 * d;
        s.hero(tech).level(lvl);
        if (26 * d) % 10 != 0 {
            s.observe(tech).max_hp.assert_eq(200 + 20 * str_i);
        }
        if (27 * d) % 10 != 0 {
            s.observe(tech).max_mana.assert_eq(75 + 12 * int_i);
        }
        if (71 * d) % 20 != 0 && ((total_tenths / 10) * 9) / 20 == (total_tenths * 9) / 200 {
            s.observe(tech)
                .attack_damage
                .assert_eq(21 + (total_tenths * 9) / 200);
        }
        let lo = Fixed::from_int(2) + Fixed::from_ratio(agi_tenths, 60) - Fixed { raw: 8 };
        let hi = Fixed::from_int(2) + Fixed::from_ratio(agi_tenths, 60) + Fixed { raw: 8 };
        s.observe(tech).armor.assert_in(Interval::data(
            "Techies 2 + AGI/6 armor Q16.16 rounding",
            lo..=hi,
        ));
    }

    // L10L (+150 max mana) & L25R (+253 attack damage):
    s.observe(tech).max_mana.assert_eq(1311);
    s.observe(tech).attack_damage.assert_eq(140);
    s.hero(tech)
        .talent(TalentSlot::of::<0>())
        .talent(TalentSlot::of::<7>());
    s.observe(tech).max_mana.assert_eq(1461);
    s.observe(tech).attack_damage.assert_eq(393);
}

/// Live Dota 7029: Hidden innate `techies_mutually_assured_destruction` (`B::HIDDEN`) is
/// level 1 at L1 on live Dota 7029; `dotaoss` omits `B::HIDDEN` innates (`0`).
/// Control: unlearned active `techies_sticky_bomb` is level `0` in both engines.
#[test]
fn techies_mad_innate_exposed_at_level_one() {
    let (s, [tech, _foe]) = duel(me(), lina_at(600));
    s.observe(tech).ability(Ab::STICKY_BOMB).level.assert_eq(0);
    s.observe(tech)
        .ability(Ab::MUTUALLY_ASSURED_DESTRUCTION)
        .level
        .assert_eq(1);
}

// =============================================================================
// 1. Innate + Shard — Mutually Assured Destruction & Focused Detonate
// =============================================================================

/// M.A.D. passive mana regen (`0.1 + 0.01*lvl`% max mana/s -> disabled by Silver Edge Break),
/// real death drops `1.5s`-fuse barrel (`50 + 30%` max mana Magical in `400u`, even while
/// Broken!), and Aegis skips the death barrel cleanly before real death drops it.
#[test]
fn techies_mad_mana_regen_break_death_barrel_and_aegis() {
    let (mut s, [tech, foe]) = duel(
        me().level(20).items([
            "item_aegis",
            "item_soul_booster",
            "item_soul_booster",
            "item_soul_booster",
            "item_soul_booster",
        ]),
        Seat::dire(Hero::SVEN)
            .east(150)
            .level(20)
            .item("item_silver_edge")
            .item("item_dagon_5")
            .items([Item::HEART; 3]),
    );

    // L20 Techies + 4 Soul Boosters = 2687 max mana -> ~12.4 mana/s normal vs ~4.3/s Broken!
    // (1% of 2687 = 27 mana initial + 49 regen = ~76 normal; + 17 regen = ~44 Broken!)
    s.hero(tech).set_pools(100, 1);
    s.advance(4.0.s());
    s.observe(tech).mana.assert_in(Interval::data(
        "L20 Techies + 4 Soul Boosters regens ~49 mana in 4s with M.A.D. active (~76)",
        70..=84,
    ));
    // Wait 0.4s after Silver Edge so Shadow Walk's 0.3s fade finishes before Sven attacks!
    s.hero(foe).use_item("item_silver_edge").until_cast();
    s.advance(0.4.s());
    land_one_attack(&mut s, foe, tech);
    s.observe(tech).broken.assert_true();
    s.hero(tech).set_pools(100, 1);
    s.advance(4.0.s());
    s.observe(tech).mana.assert_in(Interval::data(
        "Broken L20 Techies loses M.A.D. mana regen (~44 vs ~76)",
        38..=52,
    ));

    // Wait for Break to wear off, kill Techies carrying Aegis via Dagon 5:
    // Aegis reincarnates without dropping a M.A.D. barrel (0 dmg to foe over 2.2s)!
    s.wait_for_status_end(tech, StatusFlags::BROKEN, 3.s());
    s.hero(tech).set_pools(1, 100);
    let m_aegis = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon_5", tech).until_cast();
    s.advance(2.2.s());
    s.observe_damage_since(m_aegis, foe).assert_eq(0);
    // Aegis reincarnation finishes at 5.0s (2.2s already elapsed + 3.2s = 5.4s).
    s.advance(3.2.s());
    s.observe(tech).alive.assert_true();

    // Kill Techies for real while Broken: M.A.D. death barrel STILL drops on death (verified live!)
    // and deals (50 + 30% * 2687 = 856) * L20 Sven MR (~0.681 -> ~583)!
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item("item_silver_edge").until_cast();
    s.advance(0.4.s());
    land_one_attack(&mut s, foe, tech);
    s.observe(tech).broken.assert_true();
    s.hero(tech).set_pools(1, 100);
    let m_dead = s.checkpoint();
    s.hero(foe).use_item_on("item_dagon_5", tech).until_cast();
    s.wait_for_death(tech, 1.s());
    s.advance(1.0.s());
    s.observe_damage_since(m_dead, foe).assert_eq(0);
    s.advance(0.8.s());
    s.observe_damage_since(m_dead, foe)
        .assert_in(Interval::data(
            "L20 M.A.D. death barrel (50 + 30% of 2687 = 856) on L20 Sven (~583)",
            575..=595,
        ));
}

/// Shard active M.A.D. barrel (`cast_range = 450`, `50 + 45%` max mana Magical) + `FOCUSED_DETONATE`
/// (`1.5s` fuse: `0` dmg at `1.25s`, full blast at `1.8s`) + dynamic Kaya spell amp!
#[test]
fn techies_shard_mad_barrel_fuse_detonate_and_damage() {
    let (mut s, [tech, foe]) = duel(
        me().level(10)
            .shard()
            .items(["item_kaya_and_sange", "item_soul_booster"]),
        Seat::dire(Hero::SVEN).east(300).items([Item::HEART; 4]),
    );

    // L10 Techies + K&S + Soul Booster = 1280 max mana.
    // Raw Shard M.A.D. = 50 + 45% * 1280 = 626 * 1.10 (K&S) * 0.73 (L1 Sven) = 503!
    let m = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, arena_east(300))
        .until_cast();
    s.advance(0.15.s());
    s.hero(tech).cast(Ab::FOCUSED_DETONATE);
    s.advance(1.25.s());
    s.observe_damage_since(m, foe).assert_eq(0);
    s.advance(0.55.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Shard M.A.D. with K&S: (50 + 45%*1280) * 1.10 * 0.73 ~ 503",
        490..=515,
    ));
}

/// Live Dota 7029: Casting Shard-active M.A.D. puts `techies_mutually_assured_destruction`
/// on its `30s` cooldown (`ability_cd == 29..30s` live); `dotaoss` reports `0ns` because the
/// innate has `B::HIDDEN`.
/// Control: Shard M.A.D. barrel plants and detonates via Focused Detonate in both engines.
#[test]
fn techies_shard_mad_barrel_cooldown_exposed_on_cast() {
    let (mut s, [tech, foe]) = duel(
        me().level(10).shard(),
        Seat::dire(Hero::SVEN).east(300).items([Item::HEART; 4]),
    );
    let m = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, arena_east(300))
        .until_cast();
    // live Dota 7029 reports 30s cooldown; dotaoss reports 0ns!
    s.observe(tech)
        .ability(Ab::MUTUALLY_ASSURED_DESTRUCTION)
        .cooldown
        .assert_in(Interval::data(
            "Shard M.A.D. 30s CD (dotaoss: 0ns)",
            29.0.s()..=30.0.s(),
        ));
    // Control: barrel actually planted and detonates cleanly in both engines.
    s.advance(0.15.s());
    s.hero(tech).cast(Ab::FOCUSED_DETONATE);
    s.advance(1.8.s());
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Control: L10 Shard M.A.D. (50 + 45%*663 = 348 * 0.73 ~ 254)",
        248..=262,
    ));
}

/// Live Dota 7029: Shard M.A.D. barrel evaluates Techies's `max_mana` dynamically on
/// detonation: backpacking 2 Soul Boosters (`-850` max mana) after planting drops damage from
/// `533` (`50 + 45%*1513 = 731 * 0.73`) to `254` (`50 + 45%*663 = 348 * 0.73`) on live Dota 7029;
/// `dotaoss` (`systems/techies.rs:480`) snapshots `max_mana_snapshot` at plant time (`533` -> `533`).
/// Control: Soul Boosters kept (`533`) matches in both engines!
#[test]
fn techies_shard_mad_barrel_reads_max_mana_dynamically_on_detonation() {
    let (mut s, [tech, foe]) = duel(
        me().level(10)
            .shard()
            .items(["item_soul_booster", "item_soul_booster"]),
        Seat::dire(Hero::SVEN).east(300).items([Item::HEART; 4]),
    );

    // Control with 2 Soul Boosters kept: L10 INT=49 -> 663 + 850 = 1513 max mana ->
    // (50 + 0.45*1513 = 731) * 0.73 = 533!
    let m_ctrl = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, arena_east(300))
        .until_cast();
    s.advance(0.15.s());
    s.hero(tech).cast(Ab::FOCUSED_DETONATE);
    s.advance(1.8.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Shard M.A.D. with 2 Soul Boosters kept: (50 + 45%*1513)*0.73 ~ 533",
            525..=542,
        ));

    // Repeat, plant barrel, arm Focused Detonate, backpack both Soul Boosters mid-fuse!
    // Dynamic live = (50 + 45%*663)*0.73 = 254; dotaoss snapshot = 533!
    s.hero(tech).refresh_hero(true, true);
    let m_bp = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, arena_east(300))
        .until_cast();
    s.advance(0.15.s());
    s.hero(tech).cast(Ab::FOCUSED_DETONATE);
    s.advance(0.15.s());
    s.hero(tech).backpack("item_soul_booster", 0);
    s.hero(tech).backpack("item_soul_booster", 1);
    s.advance(1.65.s());
    s.observe_damage_since(m_bp, foe).assert_in(Interval::data(
        "Shard M.A.D. after backpacking 2 Soul Boosters: (50 + 45%*663)*0.73 ~ 254 (dotaoss: 533)",
        248..=262,
    ));
}

// =============================================================================
// 2. Q — Sticky Bomb (`techies_sticky_bomb`)
// =============================================================================

/// Sticky Bomb rank sweep 1–4 (`CD 16/13/10/7s`, `damage 95/170/245/320`, `slow -25/35/45/55%`,
/// `secondary_slow -15/25/35/45%` for `3s` Basic dispellable), `1.2s` flight + chase timeline,
/// L20R (`+160` dmg -> `480`), L25L (`1.5s` stun & TP cancel), and BKB takes reduced Magical dmg
/// while blocking stun & slow.
#[test]
fn techies_sticky_bomb_ranks_chase_talents_bkb_and_tp() {
    let (mut s, [tech, foe]) = duel(
        me().level(25),
        Seat::dire(Hero::SVEN)
            .east(350)
            .item("item_black_king_bar")
            .item("item_tpscroll")
            .items([Item::HEART; 6]),
    );

    let raw_dmgs: [i32; 4] = [95, 170, 245, 320];
    let latch_slows: [i32; 4] = [25, 35, 45, 55];
    let sec_slows: [i32; 4] = [15, 25, 35, 45];
    let cds: [f64; 4] = [16.0, 13.0, 10.0, 7.0];
    for i in 0..4 {
        s.hero(tech).learn(Ab::STICKY_BOMB, 1);
        s.hero(tech).refresh_hero(true, true);
        s.dispel(foe, true, false);
        let m = s.checkpoint();
        let aim = if i == 0 {
            arena_east(170)
        } else {
            arena_east(350)
        };
        s.hero(tech).cast_on(Ab::STICKY_BOMB, aim).until_cast();
        s.observe(tech)
            .ability(Ab::STICKY_BOMB)
            .cooldown
            .assert_in(Interval::data(
                "Sticky Bomb rank CD",
                ((cds[i] - 0.5).s())..=(cds[i].s()),
            ));
        if i == 0 {
            s.advance(1.1.s());
            s.observe(foe)
                .has_effect(Ef::STICKY_BOMB_SLOW)
                .assert_false();
        }
        s.wait_for_effect(foe, Ef::STICKY_BOMB_SLOW, 2.5.s());
        s.observe(foe).move_speed.assert_ratio(
            325 * (100 - latch_slows[i]),
            100,
            "Sticky Bomb rank latch slow",
        );
        s.wait_for_effect(foe, Ef::STICKY_BOMB_SLOW_SECONDARY, 2.5.s());
        let exp = (raw_dmgs[i] * 73 + 50) / 100;
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Sticky Bomb rank Magical damage (27% MR)",
            (exp - 3)..=(exp + 3),
        ));
        s.observe(foe).move_speed.assert_ratio(
            325 * (100 - sec_slows[i]),
            100,
            "Sticky Bomb rank secondary slow",
        );
        s.dispel(foe, false, false);
        s.observe(foe)
            .has_effect(Ef::STICKY_BOMB_SLOW_SECONDARY)
            .assert_false();
    }

    // L20R (+160 dmg -> 480 * 0.73 = 350) + L25L (1.5s stun, cancels TP Scroll).
    s.hero(tech)
        .talent(TalentSlot::of::<5>())
        .talent(TalentSlot::of::<6>())
        .refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_tal = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::STICKY_BOMB, arena_east(350))
        .until_cast();
    s.wait_for_effect(foe, Ef::STICKY_BOMB_SLOW, 2.0.s());
    s.hero(foe).use_item_on("item_tpscroll", arena_east(1500));
    s.wait_for_effect(foe, Ef::STICKY_BOMB_SLOW_SECONDARY, 2.5.s());
    s.observe(foe).stunned.assert_true();
    s.observe_damage_since(m_tal, foe).assert_in(Interval::data(
        "L20R Sticky Bomb 480 * 0.73 ~ 350",
        346..=354,
    ));
    s.advance(1.1.s());
    s.observe(foe).stunned.assert_true();
    s.advance(0.6.s());
    s.observe(foe).stunned.assert_false();
    s.advance(1.8.s());
    s.observe(foe).pos.assert_within(
        arena_east(350),
        Interval::data(
            "TP Scroll cancelled by L25L Sticky Bomb stun",
            fx(0)..=fx(25),
        ),
    );

    // BKB: takes 60%-reduced Magical damage (480 * 0.292 = 140), stun & slow blocked!
    s.hero(tech).refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::STICKY_BOMB, arena_east(350))
        .until_cast();
    s.wait_for_damage_on(tech, foe, 3.5.s());
    s.observe(foe).stunned.assert_false();
    s.observe(foe).move_speed.assert_eq(fx(325));
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "L20R Sticky Bomb through BKB: 480 * 0.292 ~ 140",
        136..=145,
    ));
}

// =============================================================================
// 3. W — Reactive Tazer (`techies_reactive_tazer`, `techies_reactive_tazer_stop`)
// =============================================================================

/// Reactive Tazer rank sweep 1–4 (`CD 26/22/18/14s`, `MS +18/22/26/30%`, retaliation
/// `60/110/160/210` Magical + `2.25/2.5/2.75/3.0s` disarm + Basic-dispels attacker's Warcry!),
/// L15L (`+25%` duration `7.5s` & disarm `3.75s`), early `REACTIVE_TAZER_STOP` detonation (after
/// `0.5s`), enemy Basic dispel triggers AoE detonation, targets allied hero & Spirit Bear (rejects enemy).
#[test]
fn techies_reactive_tazer_ranks_retaliation_dispel_detonate_and_allies() {
    let (mut s, [tech, foe, ld]) = arena_passive([
        me().level(15),
        Seat::dire(Hero::SVEN)
            .east(150)
            .level(7)
            .learn(Ab::WARCRY, 4)
            .items([Item::HEART; 4]),
        // Lone Druid starts with Spirit Bear at L1 in 7.42a!
        Seat::rad(Hero::LONE_DRUID).offset(0, -200).level(6),
    ]);

    // L7 Sven INT = 16 + 6*1.3 = 23.8 -> MR = 25% + 2.975% = 27.975% (mult ~0.720).
    let ms_pcts: [i32; 4] = [18, 22, 26, 30];
    let raw_dmgs: [i32; 4] = [60, 110, 160, 210];
    let cds: [f64; 4] = [26.0, 22.0, 18.0, 14.0];
    for i in 0..4 {
        s.hero(tech).learn(Ab::REACTIVE_TAZER, 1);
        s.hero(tech).refresh_hero(true, true);
        s.dispel(foe, true, false);
        s.hero(foe).refresh_hero(true, true);
        if i == 0 {
            s.hero(tech)
                .try_cast_on(Ab::REACTIVE_TAZER, foe)
                .expect_any_rejected();
        }
        s.hero(tech)
            .cast_on(Ab::REACTIVE_TAZER, tech)
            .until_effect(tech, Ef::REACTIVE_TAZER);
        s.observe(tech).move_speed.assert_ratio(
            310 * (100 + ms_pcts[i]),
            100,
            "Reactive Tazer rank bonus MS",
        );
        s.hero(foe).cast(Ab::WARCRY).until_effect(foe, Ef::WARCRY);
        let m = s.checkpoint();
        land_one_attack(&mut s, foe, tech);
        s.observe(foe)
            .has_effect(Ef::REACTIVE_TAZER_DISARMED)
            .assert_true();
        s.observe(foe).disarmed.assert_true();
        s.observe(foe).has_effect(Ef::WARCRY).assert_false();
        let exp = (raw_dmgs[i] * 72 + 50) / 100;
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Reactive Tazer rank retaliation Magical dmg (L7 Sven ~28% MR)",
            (exp - 3)..=(exp + 3),
        ));
        // Wait past 0.5s initial CD before early detonation, then verify rank CD!
        s.advance(0.6.s());
        let m_det = s.checkpoint();
        s.hero(tech).cast(Ab::REACTIVE_TAZER_STOP);
        s.advance(0.15.s());
        s.observe(tech)
            .has_effect(Ef::REACTIVE_TAZER)
            .assert_false();
        s.observe(tech)
            .ability(Ab::REACTIVE_TAZER)
            .cooldown
            .assert_in(Interval::data(
                "Reactive Tazer rank CD after early detonation",
                ((cds[i] - 2.5).s())..=(cds[i].s()),
            ));
        s.observe_damage_since(m_det, foe).assert_in(Interval::data(
            "Reactive Tazer early detonate AoE Magical dmg",
            (exp - 3)..=(exp + 3),
        ));
    }

    // L15L (+25% duration 6s -> 7.5s, disarm 3.0s -> 3.75s) + enemy Basic dispel triggers detonation!
    s.hero(tech)
        .talent(TalentSlot::of::<2>())
        .refresh_hero(true, true);
    s.dispel(foe, true, false);
    s.hero(tech)
        .cast_on(Ab::REACTIVE_TAZER, tech)
        .until_effect(tech, Ef::REACTIVE_TAZER);
    s.advance(6.5.s());
    s.observe(tech).has_effect(Ef::REACTIVE_TAZER).assert_true();
    let m_disp = s.checkpoint();
    s.dispel(tech, false, true);
    s.advance(0.1.s());
    s.observe(tech)
        .has_effect(Ef::REACTIVE_TAZER)
        .assert_false();
    s.observe_damage_since(m_disp, foe)
        .assert_in(Interval::data(
            "Dispelled Reactive Tazer detonates for 210 * 0.72 ~ 151",
            148..=155,
        ));
    s.advance(3.2.s());
    s.observe(foe).disarmed.assert_true();
    s.advance(0.8.s());
    s.observe(foe).disarmed.assert_false();

    // Allied hero (Lone Druid) and allied Spirit Bear can both be targeted by Reactive Tazer!
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    s.advance(0.2.s());
    let bear = s.summoned(ld, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).stop().hold();
    s.hero(tech).refresh_hero(true, true);
    s.hero(tech)
        .cast_on(Ab::REACTIVE_TAZER, bear)
        .until_effect(bear, Ef::REACTIVE_TAZER);
    // Detonate bear's Tazer (after 0.5s initial CD) so REACTIVE_TAZER returns to the bar before casting on ld!
    s.advance(0.65.s());
    s.hero(tech).cast(Ab::REACTIVE_TAZER_STOP);
    s.advance(0.15.s());
    s.hero(tech).refresh_hero(true, true);
    s.hero(tech)
        .cast_on(Ab::REACTIVE_TAZER, ld)
        .until_effect(ld, Ef::REACTIVE_TAZER);
}

/// Live Dota 7029: Reactive Tazer's cooldown (`26s` at R1) is visible immediately while
/// Reactive Tazer is active (`ability_cd.techies_reactive_tazer in 25.5..=26s` live); `dotaoss`
/// hides `REACTIVE_TAZER` while swapped to `REACTIVE_TAZER_STOP` and reports `0ns`!
/// Control: `modifier_techies_reactive_tazer` is active in both engines.
#[test]
fn techies_reactive_tazer_cooldown_exposed_while_active() {
    let (mut s, [tech, _foe]) = duel(me().learn(Ab::REACTIVE_TAZER, 1), lina_at(700));
    s.hero(tech)
        .cast_on(Ab::REACTIVE_TAZER, tech)
        .until_effect(tech, Ef::REACTIVE_TAZER);
    s.observe(tech).has_effect(Ef::REACTIVE_TAZER).assert_true();
    s.observe(tech)
        .ability(Ab::REACTIVE_TAZER)
        .cooldown
        .assert_in(Interval::data(
            "R1 Reactive Tazer active 26s CD (dotaoss: 0ns)",
            25.5.s()..=26.0.s(),
        ));
}

/// Live Dota 7029: `REACTIVE_TAZER_STOP` has a `0.5s` initial cooldown after casting Reactive
/// Tazer (`REACTIVE_TAZER_STOP.cooldown = 0.5s`): attempting to detonate at `+0.1s` is blocked
/// (`REACTIVE_TAZER` stays active, `0` damage live), while `dotaoss` detonates immediately
/// (`REACTIVE_TAZER == false`, `154` damage)!
/// Control: at `+0.65s` total, `REACTIVE_TAZER_STOP` detonates for `154` in live Dota 7029.
#[test]
fn techies_reactive_tazer_stop_has_0_5s_initial_cooldown() {
    let (mut s, [tech, foe]) = duel(
        me().level(10).learn(Ab::REACTIVE_TAZER, 4),
        Seat::dire(Hero::SVEN).east(150).items([Item::HEART; 4]),
    );
    // Control: after 0.65s (> 0.5s initial CD), REACTIVE_TAZER_STOP detonates cleanly in both engines!
    s.hero(tech)
        .cast_on(Ab::REACTIVE_TAZER, tech)
        .until_effect(tech, Ef::REACTIVE_TAZER);
    s.advance(0.65.s());
    let m_ok = s.checkpoint();
    s.hero(tech).cast(Ab::REACTIVE_TAZER_STOP);
    s.advance(0.15.s());
    s.observe(tech)
        .has_effect(Ef::REACTIVE_TAZER)
        .assert_false();
    s.observe_damage_since(m_ok, foe).assert_in(Interval::data(
        "Control: Reactive Tazer early detonate succeeds after 0.5s initial CD (210 * 0.73 ~ 153)",
        149..=157,
    ));

    // at +0.1s (< 0.5s initial CD), REACTIVE_TAZER_STOP is blocked on live Dota 7029
    // (buff stays active, 0 dmg); dotaoss detonates immediately for 154 dmg!
    s.hero(tech).refresh_hero(true, true);
    s.dispel(foe, true, false);
    s.hero(tech)
        .cast_on(Ab::REACTIVE_TAZER, tech)
        .until_effect(tech, Ef::REACTIVE_TAZER);
    s.advance(0.1.s());
    let m_early = s.checkpoint();
    s.hero(tech)
        .try_cast(Ab::REACTIVE_TAZER_STOP)
        .allow_rejected();
    s.advance(0.15.s());
    s.observe(tech).has_effect(Ef::REACTIVE_TAZER).assert_true();
    s.observe_damage_since(m_early, foe).assert_eq(0);
}

/// BKB enemy attacking Reactive Tazer bearer: takes 60%-reduced Magical retaliation (`210*0.292 = 61`)
/// while BKB blocks both disarm and Basic dispel (Warcry remains active!).
#[test]
fn techies_reactive_tazer_bkb_attacker_retaliation() {
    let (mut s, [tech, foe]) = duel(
        me().level(10).learn(Ab::REACTIVE_TAZER, 4),
        Seat::dire(Hero::SVEN)
            .east(150)
            .level(7)
            .learn(Ab::WARCRY, 4)
            .item("item_black_king_bar")
            .items([Item::HEART; 4]),
    );
    s.hero(tech)
        .cast_on(Ab::REACTIVE_TAZER, tech)
        .until_effect(tech, Ef::REACTIVE_TAZER);
    s.hero(foe).cast(Ab::WARCRY).until_effect(foe, Ef::WARCRY);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m = s.checkpoint();
    land_one_attack(&mut s, foe, tech);
    s.observe(foe).disarmed.assert_false();
    s.observe(foe).has_effect(Ef::WARCRY).assert_true();
    s.observe_damage_since(m, foe).assert_in(Interval::data(
        "Reactive Tazer retaliation on BKB attacker: 210 * 0.288 ~ 60",
        57..=64,
    ));
}

/// Dual-caster Reactive Tazer teardown: killing a second Techies who also cast Reactive Tazer
/// on `tech1` leaves `tech1`'s own Reactive Tazer buff intact until Basic dispel!
#[test]
fn techies_reactive_tazer_dual_caster_teardown() {
    let (mut s, [tech1, tech2, foe]) = arena_passive([
        me().level(15).learn(Ab::REACTIVE_TAZER, 4),
        Seat::rad(Hero::TECHIES)
            .east(120)
            .level(15)
            .learn(Ab::REACTIVE_TAZER, 4),
        Seat::dire(Hero::SVEN)
            .east(300)
            .item("item_dagon_5")
            .items([Item::HEART; 4]),
    ]);
    s.hero(tech1)
        .cast_on(Ab::REACTIVE_TAZER, tech1)
        .until_effect(tech1, Ef::REACTIVE_TAZER);
    s.hero(tech2)
        .cast_on(Ab::REACTIVE_TAZER, tech1)
        .until_cast();
    s.hero(tech2).set_pools(1, 100);
    s.hero(foe).use_item_on("item_dagon_5", tech2).until_cast();
    s.wait_for_death(tech2, 1.s());
    s.advance(0.15.s());
    s.observe(tech1)
        .has_effect(Ef::REACTIVE_TAZER)
        .assert_true();
    s.dispel(tech1, false, true);
    s.observe(tech1)
        .has_effect(Ef::REACTIVE_TAZER)
        .assert_false();
}

// =============================================================================
// 4. E — Blast Off! (`techies_suicide`)
// =============================================================================

/// Blast Off! rank sweep 1–4 (`CD 40/35/30/25s`, `damage 200/300/400/500`, `stun 0.8/1.0/1.2/1.4s`,
/// `20%` current-HP non-lethal Pure self-damage even at 1 HP), cast spells during `0.75s` leap
/// (Reactive Tazer), Root disables Blast Off!, L15R (`+175` dmg -> `675`), L20L (`-15s` CD ->
/// `10s`), TP cancel, and BKB takes reduced Magical dmg without stun.
#[test]
fn techies_blast_off_ranks_leap_root_bkb_tp_and_talents() {
    let (mut s, [tech, foe]) = duel(
        me().level(20).learn(Ab::REACTIVE_TAZER, 1),
        Seat::dire(Hero::SVEN)
            .east(450)
            .level(7)
            .learn(Ab::STORM_BOLT, 1)
            .item("item_black_king_bar")
            .item("item_tpscroll")
            .item("item_rod_of_atos")
            .items([Item::HEART; 4]),
    );

    // L7 Sven + Rod of Atos (+15 INT) -> MR = 29.85% (mult ~0.7015 -> 140/210/280/350/473/189!).
    let raw_dmgs: [i32; 4] = [200, 300, 400, 500];
    let stuns: [f64; 4] = [0.8, 1.0, 1.2, 1.4];
    let cds: [f64; 4] = [40.0, 35.0, 30.0, 25.0];
    for i in 0..4 {
        s.hero(tech).learn(Ab::BLAST_OFF, 1);
        s.hero(tech).at(ARENA_WEST).hold().refresh_hero(true, true);
        s.dispel(foe, true, false);
        let m_foe = s.checkpoint();
        let m_self = s.checkpoint();
        s.hero(tech)
            .cast_on(Ab::BLAST_OFF, arena_east(350))
            .until_effect(tech, Ef::BLAST_OFF_LEAP);
        s.observe(tech)
            .ability(Ab::BLAST_OFF)
            .cooldown
            .assert_in(Interval::data(
                "Blast Off rank CD",
                ((cds[i] - 0.5).s())..=(cds[i].s()),
            ));
        if i == 0 {
            // Can cast Reactive Tazer mid-leap! (Don't early-detonate during leap; let it wear off or dispel after!)
            s.hero(tech)
                .cast_on(Ab::REACTIVE_TAZER, tech)
                .until_effect(tech, Ef::REACTIVE_TAZER);
        }
        s.wait_for_effect_end(tech, Ef::BLAST_OFF_LEAP, 1.5.s());
        s.observe(tech).alive.assert_true();
        s.observe_damage_since(m_self, tech)
            .assert_in(Interval::data(
                "Blast Off 20% current HP self-damage (20% of 1560 = 312)",
                306..=318,
            ));
        let exp = (raw_dmgs[i] * 70 + 50) / 100;
        s.observe_damage_since(m_foe, foe).assert_in(Interval::data(
            "Blast Off rank Magical damage (L7 Sven + Atos ~30% MR)",
            (exp - 4)..=(exp + 4),
        ));
        s.observe(foe).stunned.assert_true();
        s.advance((stuns[i] - 0.25).s());
        s.observe(foe).stunned.assert_true();
        s.advance(0.45.s());
        s.observe(foe).stunned.assert_false();
        if i == 0 {
            // Move away before waiting out Reactive Tazer so its expiry detonation doesn't touch foe!
            s.hero(tech).at(arena_east(-250)).hold();
            s.wait_for_effect_end(tech, Ef::REACTIVE_TAZER, 6.5.s());
        }
    }

    // Root disables Blast Off!
    s.hero(tech).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe)
        .use_item_on("item_rod_of_atos", tech)
        .until_cast();
    s.wait_for_status(tech, StatusFlags::ROOTED, 1.5.s());
    s.hero(tech)
        .try_cast_on(Ab::BLAST_OFF, arena_east(350))
        .expect_any_rejected();
    s.wait_for_status_end(tech, StatusFlags::ROOTED, 3.s());

    // L15R (+175 dmg -> 675 * 0.7015 = 473) + L20L (-15s CD -> 10s) + non-lethal at 1% HP + TP cancel!
    s.hero(tech)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>())
        .refresh_hero(true, true);
    s.hero(tech).set_pools(1, 100);
    s.hero(foe).refresh_hero(true, true);
    s.hero(foe).use_item_on("item_tpscroll", arena_east(1500));
    s.advance(0.2.s());
    let m_tal = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::BLAST_OFF, arena_east(350))
        .until_effect(tech, Ef::BLAST_OFF_LEAP);
    s.observe(tech)
        .ability(Ab::BLAST_OFF)
        .cooldown
        .assert_in(Interval::data("L20L Blast Off 10s CD", 9.5.s()..=10.0.s()));
    s.wait_for_effect_end(tech, Ef::BLAST_OFF_LEAP, 1.5.s());
    s.observe(tech).alive.assert_true();
    s.observe_damage_since(m_tal, foe).assert_in(Interval::data(
        "L15R Blast Off 675 * 0.7015 ~ 473",
        468..=478,
    ));
    s.advance(2.5.s());
    s.observe(foe).pos.assert_within(
        arena_east(450),
        Interval::data("TP Scroll cancelled by Blast Off stun", fx(0)..=fx(25)),
    );

    // BKB: takes 60%-reduced Magical damage (675 * 0.7015 * 0.40 = 189), stun blocked!
    s.hero(tech).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::BLAST_OFF, arena_east(350))
        .until_cast();
    s.wait_for_effect_end(tech, Ef::BLAST_OFF_LEAP, 1.5.s());
    s.observe(foe).stunned.assert_false();
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "L15R Blast Off through BKB: 675 * 0.7015 * 0.40 ~ 189",
        185..=194,
    ));
}

// =============================================================================
// 5. R — Proximity Mines (`techies_land_mines`) & Scepter Minefield Sign
// =============================================================================

/// Proximity Mines rank sweep 1–3 (`damage 400/550/700` within `150u`, `-12/-16/-20%` MR burn
/// applied BEFORE mine damage & Basic dispellable), distance falloff (`325u` = `75%`), `1.0s` arm
/// plus `1.0s` prime timeline, `350u` minimum placement spacing, and Scepter Minefield Sign
/// (`+15%` mine dmg & `300` Magical per `200u` moved).
#[test]
fn techies_proximity_mines_ranks_falloff_spacing_scepter_and_sign() {
    let (mut s, [tech, foe]) = duel(
        me().level(18),
        Seat::dire(Hero::SVEN).east(1200).items([Item::HEART; 6]),
    );

    // Rank 1..=3 point-blank damage: MR burn (-12/-16/-20%) applies BEFORE mine damage!
    // L1 Sven MR = 27.0% -> 0.73 * (1.12 / 1.16 / 1.20) = 0.8176 / 0.8468 / 0.8760 ->
    // 400*0.8176 = 327, 550*0.8468 = 466, 700*0.876 = 613!
    let raw_dmgs: [i32; 3] = [400, 550, 700];
    let mr_drops: [i32; 3] = [12, 16, 20];
    for i in 0..3 {
        s.hero(tech).learn(Ab::PROXIMITY_MINES, 1);
        s.dispel(foe, false, false);
        s.hero(foe).at(arena_east(1200)).hold();
        s.hero(tech)
            .cast_on(Ab::PROXIMITY_MINES, arena_east(250))
            .until_cast();
        s.advance(1.1.s());
        let m = s.checkpoint();
        s.hero(foe).at(arena_east(250)).hold();
        if i == 0 {
            s.advance(0.6.s());
            s.observe_damage_since(m, foe).assert_eq(0);
            s.advance(0.65.s());
        } else {
            s.advance(1.25.s());
        }
        let exp = (raw_dmgs[i] * 73 * (100 + mr_drops[i]) + 5000) / 10_000;
        s.observe_damage_since(m, foe).assert_in(Interval::data(
            "Proximity Mine rank point-blank damage (MR burn applied first)",
            (exp - 6)..=(exp + 6),
        ));
        s.observe(foe)
            .has_effect(Ef::PROXIMITY_MINE_BURN)
            .assert_true();
        s.dispel(foe, false, false);
        s.observe(foe)
            .has_effect(Ef::PROXIMITY_MINE_BURN)
            .assert_false();
    }

    // Distance falloff on R3 (700 raw): plant at east(250), move foe to east(575) (325u -> 75% = 525 * 0.876 = 460)!
    s.hero(foe).at(arena_east(1200)).hold();
    s.advance(14.0.s());
    s.hero(tech)
        .cast_on(Ab::PROXIMITY_MINES, arena_east(250))
        .until_cast();
    // Spacing < 350u refuses placement at east(450) (200u away -> mine #2 does NOT plant, so moving
    // foe to east(450) after mine #1 explodes deals 0 extra damage!).
    s.advance(0.35.s());
    s.hero(tech)
        .try_cast_on(Ab::PROXIMITY_MINES, arena_east(450))
        .allow_rejected();
    s.advance(0.8.s());
    let m_fall = s.checkpoint();
    s.hero(foe).at(arena_east(575)).hold();
    s.advance(1.25.s());
    s.observe_damage_since(m_fall, foe)
        .assert_in(Interval::data(
            "R3 Proximity Mine at 325u (75% falloff, -20% MR first): 525 * 0.876 ~ 460",
            450..=470,
        ));
    // Verify no second mine was placed at east(450)!
    let m_none = s.checkpoint();
    s.hero(foe).at(arena_east(450)).hold();
    s.advance(1.3.s());
    s.observe_damage_since(m_none, foe).assert_eq(0);

    // Scepter Minefield Sign (+15% mine damage -> 700*1.15 = 805 * 0.876 = 705) & 300 Magical per 200u moved!
    s.dispel(foe, false, false);
    s.hero(foe).at(arena_east(1200)).hold();
    s.hero(tech).scepter().set_pools(100, 100);
    s.advance(14.0.s());
    s.hero(tech)
        .cast_on(Ab::MINEFIELD_SIGN, ARENA_WEST)
        .until_cast();
    s.hero(tech)
        .cast_on(Ab::PROXIMITY_MINES, arena_east(250))
        .until_cast();
    s.advance(1.1.s());
    let m_sign_mine = s.checkpoint();
    s.hero(foe).at(arena_east(250)).hold();
    s.advance(1.25.s());
    s.observe_damage_since(m_sign_mine, foe)
        .assert_in(Interval::data(
            "R3 Proximity Mine under Minefield Sign (+15% = 805 * 0.876 ~ 705)",
            695..=716,
        ));

    // Trigger Minefield Sign (enter 200u trigger_radius at east(100)), then walk 320u -> 300 Magical!
    s.dispel(foe, false, false);
    s.hero(foe).at(arena_east(100)).hold();
    s.advance(0.2.s());
    let m_move = s.checkpoint();
    s.hero(foe).move_to(arena_east(420));
    s.advance(1.2.s());
    s.hero(foe).hold();
    s.observe_damage_since(m_move, foe)
        .assert_in(Interval::data(
            "Triggered Minefield Sign deals 300 Magical per 200u moved (300*0.73 ~ 219)",
            210..=230,
        ));
}

/// Proximity Mines L10R (`+1` charge -> 4 mines planted cleanly at 360u spacing after restore),
/// single R3 mine through BKB (`700 * 0.292 = 204`, blocks MR burn!), and Blast Off! Kaya & Sange
/// backpack swap mid-leap (`0.75s` flight) evaluates spell amp dynamically on landing.
#[test]
fn techies_l10r_mine_charges_bkb_and_blast_off_kaya_swap() {
    let (mut s, [tech, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::PROXIMITY_MINES, 3), (Ab::BLAST_OFF, 4)])
            .talent(TalentSlot::of::<1>())
            .item("item_kaya_and_sange"),
        Seat::dire(Hero::SVEN)
            .east(1400)
            .item("item_black_king_bar")
            .items([Item::HEART; 6]),
    );

    // Wait 12.5s so L10R's 4th charge fills, plant 4 mines back-to-back (>550u apart from mine #1!).
    s.advance(12.5.s());
    s.hero(tech)
        .cast_on(Ab::PROXIMITY_MINES, arena_east(420))
        .until_cast();
    s.advance(0.35.s());
    s.hero(tech)
        .cast_on(Ab::PROXIMITY_MINES, arena_offset(-200, -300))
        .until_cast();
    s.advance(0.35.s());
    s.hero(tech)
        .cast_on(Ab::PROXIMITY_MINES, arena_offset(-200, 300))
        .until_cast();
    s.advance(0.35.s());
    s.hero(tech)
        .cast_on(Ab::PROXIMITY_MINES, arena_offset(180, -360))
        .until_cast();
    // 5th cast immediately has 0 charges -> rejected!
    s.advance(0.35.s());
    s.hero(tech)
        .try_cast_on(Ab::PROXIMITY_MINES, arena_offset(180, 360))
        .expect_any_rejected();

    // Isolated mine #1 at east(420) on BKB foe (other mines are >500u away from east(550)!):
    // Move foe to east(520) (100u from mine #1, >550u from all others!) while BKB is active.
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    let m_bkb = s.checkpoint();
    s.hero(foe).at(arena_east(520)).hold();
    s.advance(1.3.s());
    // BKB blocks MR burn -> 700 * 0.292 = 204 (or 225 if K&S amps mines; tested separately below!).
    s.observe_damage_since(m_bkb, foe).assert_in(Interval::data(
        "Single R3 Proximity Mine through BKB (~204..225, no MR burn)",
        198..=232,
    ));

    // Blast Off! Kaya & Sange backpack mid-leap (0.75s leap) -> dynamic 500*0.73 = 365!
    s.wait_for_status_end(foe, StatusFlags::DEBUFF_IMMUNE, 9.s());
    s.hero(foe).at(arena_east(450)).hold();
    let m_bo = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::BLAST_OFF, arena_east(350))
        .until_effect(tech, Ef::BLAST_OFF_LEAP);
    s.hero(tech).backpack("item_kaya_and_sange", 0);
    s.wait_for_effect_end(tech, Ef::BLAST_OFF_LEAP, 1.5.s());
    s.observe_damage_since(m_bo, foe).assert_in(Interval::data(
        "Blast Off with K&S backpacked mid-leap: 500 * 0.73 ~ 365",
        360..=370,
    ));
}

/// Live Dota 7029: Aghanim's Scepter does NOT increase Proximity Mines' `450` cast range
/// in Dota 7.42a (`cast_range_scepter_bonus = 300` is unused in live Dota 7029): casting at
/// `east(700)` walks Scepter Techies `~258u` east into `450u` base range, whereas `dotaoss`
/// applies `+300` range (`750`) and casts from `ARENA_WEST` (`0u` walked)!
/// Positive control: Scepter IS active — Minefield Sign plants and boosts mine damage by `+15%`
/// (`705` dmg) in both engines.
#[test]
fn techies_proximity_mines_scepter_does_not_increase_cast_range() {
    let (mut s, [tech, foe]) = duel(
        me().level(18).learn(Ab::PROXIMITY_MINES, 3).scepter(),
        Seat::dire(Hero::SVEN).east(1200).items([Item::HEART; 6]),
    );

    // Positive control: Scepter IS active — Minefield Sign casts and boosts a mine by +15% (705)!
    s.hero(tech)
        .cast_on(Ab::MINEFIELD_SIGN, ARENA_WEST)
        .until_cast();
    s.hero(tech)
        .cast_on(Ab::PROXIMITY_MINES, arena_east(250))
        .until_cast();
    s.advance(1.1.s());
    let m_ctrl = s.checkpoint();
    s.hero(foe).at(arena_east(250)).hold();
    s.advance(1.25.s());
    s.observe_damage_since(m_ctrl, foe)
        .assert_in(Interval::data(
            "Positive control: Scepter Minefield Sign boosts mine +15% (805 * 0.876 ~ 705)",
            695..=716,
        ));

    // casting Proximity Mines at east(700) still uses base 450u range on live Dota 7029
    // (walks ~258u east to east(258)); dotaoss casts from ARENA_WEST (0u walked)!
    s.hero(foe).at(arena_east(1200)).hold();
    s.hero(tech).at(ARENA_WEST).hold().set_pools(100, 100);
    s.hero(tech)
        .cast_on(Ab::PROXIMITY_MINES, arena_east(700))
        .until_cast();
    s.observe(tech).pos.assert_outside(ARENA_WEST, fx(200));
}

/// Proximity Mines DO scale with Techies's Kaya & Sange (`+10%` spell amp) in Dota 7.42a:
/// R3 mine deals `700 * 1.10 * 0.876 = 675` (matching Sticky Bomb `320 * 1.10 * 0.73 = 257`),
/// verified in both `dotaoss` and live Dota 7029!
#[test]
fn techies_proximity_mine_scales_with_kaya_spell_amp() {
    let (mut s, [tech, foe]) = duel(
        me().level(18)
            .skills(&[(Ab::STICKY_BOMB, 4), (Ab::PROXIMITY_MINES, 3)])
            .item("item_kaya_and_sange"),
        Seat::dire(Hero::SVEN).east(1200).items([Item::HEART; 6]),
    );

    s.hero(foe).at(arena_east(400)).hold();
    let m_sb = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::STICKY_BOMB, arena_east(400))
        .until_cast();
    s.wait_for_effect(foe, Ef::STICKY_BOMB_SLOW_SECONDARY, 3.5.s());
    s.observe_damage_since(m_sb, foe).assert_in(Interval::data(
        "R4 Sticky Bomb gets +10% K&S amp (320 * 1.10 * 0.73 ~ 257)",
        252..=262,
    ));

    s.hero(foe).at(arena_east(1200)).hold();
    s.hero(tech)
        .cast_on(Ab::PROXIMITY_MINES, arena_east(250))
        .until_cast();
    s.advance(1.1.s());
    let m_mine = s.checkpoint();
    s.hero(foe).at(arena_east(250)).hold();
    s.advance(1.25.s());
    s.observe_damage_since(m_mine, foe)
        .assert_in(Interval::data(
            "R3 Proximity Mine gets +10% K&S amp (700 * 1.10 * 0.876 ~ 675)",
            668..=682,
        ));
}

#[test]
fn techies_shard_mad_barrel_takes_three_hero_hits_and_grants_bounty() {
    // Dota 7.42a build 7029 (`npc_dota_techies_innate_mine`): 12 quarter-pips (3 hero attacks
    // to destroy) and 6 XP. Its 10 gold has a test in `dotaoss_only`.
    let (mut s, [techies, axe]) = TestServer::arena([
        me().level(12).shard().at(ARENA_WEST).disarmed(),
        Seat::dire(Hero::AXE)
            .level(1)
            .east(220)
            .item("item_gem")
            .item("item_moon_shard"),
    ])
    .passive()
    .build();
    s.hero(techies)
        .cast_on(Ab::MUTUALLY_ASSURED_DESTRUCTION, arena_east(120))
        .until_cast();
    let barrel = s.summoned(
        techies,
        Ab::MUTUALLY_ASSURED_DESTRUCTION,
        "npc_dota_techies_innate_mine",
        0,
    );
    // Allow the planted barrel to finish arming before issuing the attack order.
    s.advance(1.2.s());
    let xp0 = s.observe(axe).xp;
    let _ = s.hero(axe).attack(barrel);
    // Axe L1 + Moon Shard (~0.66s/hit): still alive after 1st hit, dead by 3rd hit.
    s.advance(0.9.s());
    s.observe(barrel).alive.assert_true();
    s.wait_for_death(barrel, 2.5.s());
    s.observe(barrel).alive.assert_false();
    (s.observe(axe).xp - xp0).assert_eq(6);
}

/// Techies land on the very spot a foe stands on. Live 7029 sets them down in clear space beside it
/// and leaves the foe where it was.
#[test]
fn techies_blast_off_leaves_the_foe_it_lands_on_in_place() {
    let (mut s, [tech, foe]) = arena_passive([
        me().level(10).learn(Ab::BLAST_OFF, 4),
        Seat::dire(Hero::LION).east(500).items(["item_heart"; 2]),
    ]);
    let mark = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::BLAST_OFF, arena_east(500))
        .until_cast();
    s.advance(1.4.s());
    s.observe_damage_since(mark, foe)
        .by_ability(Ab::BLAST_OFF)
        .assert_in(Interval::data("Blast Off R4 on Lion", 363..=365));
    s.observe(foe)
        .pos
        .assert_within(arena_east(500), Interval::data("unmoved", fx(0)..=fx(1)));
    s.observe(tech).pos.assert_within(
        arena_east(500),
        Interval::data(
            "Techies lands in clear space (~58u beside Lion)",
            fx(0)..=fx(59),
        ),
    );
    s.observe(tech).pos.assert_outside(arena_east(500), fx(48));
    s.advance(5.s());
    s.observe(foe).pos.assert_eq(arena_east(500));
    s.observe(tech).pos.assert_outside(arena_east(500), fx(48));
}

#[test]
fn techies_blast_off_is_interrupted_mid_leap_by_stun() {
    // A stun (Lion Earth Spike) hitting Techies mid-Blast Off! leap cancels the leap immediately:
    // Techies stops short, takes no self-damage, and Lion takes no Blast Off! damage or stun.
    let (mut s, [tech, lion]) = arena_passive([
        me().level(15).learn(Ab::BLAST_OFF, 4),
        Seat::dire(Hero::LION)
            .level(15)
            .east(600)
            .learn(Ab::EARTH_SPIKE, 4)
            .items(["item_heart"; 2]),
    ]);
    s.advance(100.ms());

    // Control: uninterrupted Blast Off! reaches Lion at 600u east and stuns him.
    let m0 = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::BLAST_OFF, arena_east(600))
        .until_cast();
    s.advance(1.2.s());
    s.observe(lion).stunned.assert_true();
    s.observe_damage_since(m0, lion)
        .by_ability(Ab::BLAST_OFF)
        .assert_in(Interval::data(
            "Control: R4 Blast Off lands on L15 Lion (500 * 0.665 ~ 333)",
            328..=340,
        ));

    // Reset, leap again, and interrupt mid-flight with Lion Earth Spike:
    // Techies stops short of Lion, Lion takes 0 Blast Off damage and is not stunned.
    s.advance(2.0.s());
    s.hero(tech).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(lion)
        .at(arena_east(600))
        .hold()
        .refresh_hero(true, true);
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::BLAST_OFF, arena_east(600))
        .until_cast();
    s.hero(lion).cast_on(Ab::EARTH_SPIKE, tech).until_cast();
    s.advance(1.2.s());
    s.observe(tech).pos.assert_outside(arena_east(600), fx(120));
    s.observe(lion).stunned.assert_false();
    s.observe_damage_since(m1, lion)
        .by_ability(Ab::BLAST_OFF)
        .assert_eq(0);
}

#[test]
fn techies_reactive_tazer_detonation_basic_dispels_enemies() {
    // Reactive Tazer AoE detonation applies a Basic Dispel to enemies hit (removing Dark Seer's
    // Surge), in addition to dealing damage and disarming them.
    let (mut s, [tech, ds]) = arena_passive([
        me().level(15).learn(Ab::REACTIVE_TAZER, 4),
        Seat::dire(Hero::DARK_SEER)
            .level(15)
            .east(180)
            .learn(Ab::SURGE, 4)
            .items(["item_heart"; 2]),
    ]);
    s.advance(100.ms());

    // Dark Seer casts Surge on self; Techies casts Reactive Tazer on self and detonates after 0.5s.
    let surge = dotaoss_testkit::effect("modifier_dark_seer_surge");
    s.hero(ds).cast_on(Ab::SURGE, ds).until_cast();
    s.hero(tech).cast_on(Ab::REACTIVE_TAZER, tech).until_cast();
    s.advance(700.ms());
    // Control: Surge is active before Reactive Tazer detonates.
    s.observe(ds).has_effect(surge).assert_true();

    s.hero(tech).cast(Ab::REACTIVE_TAZER_STOP).until_cast();
    s.advance(150.ms());
    // Control: detonation hits and disarms Dark Seer in both engines.
    s.observe(ds).disarmed.assert_true();
    // Live Dota 7029: detonation also basic-dispels Surge.
    s.observe(ds).has_effect(surge).assert_false();
}

#[test]
fn techies_reactive_tazer_detonates_when_bearer_dies() {
    // When a hero carrying an active Reactive Tazer dies, Reactive Tazer detonates immediately
    // around the dying bearer, dealing AoE damage and disarming nearby enemies.
    let (mut s, [tech, lina, foe]) = arena_passive([
        me().level(15).learn(Ab::REACTIVE_TAZER, 4),
        Seat::dire(Hero::LINA)
            .level(15)
            .offset(0, 500)
            .learn(Ab::LAGUNA_BLADE, 3),
        Seat::dire(Hero::AXE)
            .level(15)
            .east(180)
            .items(["item_heart"; 2]),
    ]);
    s.advance(100.ms());

    // Control: detonating Reactive Tazer while alive damages and disarms foe at 180u.
    let m0 = s.checkpoint();
    s.hero(tech).cast_on(Ab::REACTIVE_TAZER, tech).until_cast();
    s.advance(700.ms());
    s.hero(tech).cast(Ab::REACTIVE_TAZER_STOP).until_cast();
    s.advance(150.ms());
    s.observe(foe).disarmed.assert_true();
    s.observe_damage_since(m0, foe)
        .by_ability(Ab::REACTIVE_TAZER)
        .assert_in(Interval::data(
            "Control: R4 Tazer detonation dmg on L15 Axe",
            140..=165,
        ));

    // Wait for disarm to expire, re-cast Reactive Tazer, lower Techies to 150 HP, and kill
    // Techies naturally with Laguna Blade: Tazer detonates on death, damaging and disarming foe.
    s.advance(3.5.s());
    s.hero(tech).refresh_hero(true, true);
    s.hero(tech).cast_on(Ab::REACTIVE_TAZER, tech).until_cast();
    s.hero(tech).set_vitals(Some(150), None);
    s.advance(100.ms());

    let m1 = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, tech).until_cast();
    s.advance(600.ms());
    s.observe(tech).alive.assert_false();
    s.observe(foe).disarmed.assert_true();
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::REACTIVE_TAZER)
        .assert_in(Interval::data(
            "R4 Tazer death detonation dmg on L15 Axe",
            140..=165,
        ));
}

/// Parity contract (code audit): Techies' Manta illusions inherit Mutually Assured Destruction
/// bonus mana regen.
#[test]
fn techies_manta_illusion_inherits_mad_mana_regen() {
    use dotaoss_proto::{HeroId, ItemId};

    let (mut s, [tech, _foe]) = TestServer::arena([
        Seat::rad(HeroId::TECHIES)
            .level(18)
            .item(ItemId::MANTA)
            .item("item_mystic_staff"),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.hero(tech).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(tech, 0);
    s.hero(tech).set_vitals(None, Some(100));
    s.unit(ill).set_pools(100, 10);
    s.advance(100.ms());
    let real_m0 = s.view(tech).mana;
    let ill_m0 = s.unit_view(ill).mana;
    s.advance(6.0.s());
    let real_gain = s.view(tech).mana - real_m0;
    let ill_gain = s.unit_view(ill).mana - ill_m0;
    assert!(
        (real_gain - 4..=real_gain + 4).contains(&ill_gain),
        "Techies Manta illusion must inherit MAD mana regen (real_gain={real_gain}, ill_gain={ill_gain})"
    );
}

#[test]
fn techies_blast_off_cancelled_by_meat_hook_suppresses_damage() {
    // Pudge Meat Hook catching Techies mid-Blast Off! leap cancels the leap with 0 enemy damage
    // and 0 self-damage, pulling Techies to Pudge.
    let (mut s, [tech, pudge, victim]) = arena_passive([
        me().level(15)
            .learn(Ab::BLAST_OFF, 4)
            .items(["item_heart"; 2]),
        Seat::dire(Hero::PUDGE)
            .east(800)
            .facing(ARENA_WEST)
            .level(15)
            .learn(Ab::MEAT_HOOK, 4)
            .items(["item_heart"; 2]),
        Seat::dire(Hero::SVEN)
            .east(1000)
            .level(15)
            .items(["item_heart"; 2]),
    ]);
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::BLAST_OFF, arena_east(1000))
        .until_effect(tech, Ef::BLAST_OFF_LEAP);
    s.hero(pudge)
        .cast_on(Ab::MEAT_HOOK, ARENA_WEST)
        .until_cast();
    s.advance(2.0.s());

    s.observe(tech).pos.assert_within(
        arena_east(800),
        Interval::data("Techies pulled to Pudge by Meat Hook", fx(0)..=fx(140)),
    );
    s.observe_damage_since(mark, victim)
        .by_ability(Ab::BLAST_OFF)
        .assert_eq(0);
    s.observe_damage_since(mark, tech)
        .by_ability(Ab::BLAST_OFF)
        .assert_eq(0);
}

#[test]
fn techies_blast_off_cancelled_by_euls_over_hero_lands_clear() {
    // Cancelling Blast Off! with Eul's directly above a standing hero suppresses landing damage
    // and sets Techies down on clear ground (not stacked at distance 0) when Cyclone ends.
    let (mut s, [tech, bystander, euls_caster]) = arena_passive([
        me().level(15)
            .learn(Ab::BLAST_OFF, 4)
            .items(["item_heart"; 2]),
        Seat::dire(Hero::SVEN)
            .east(417)
            .level(15)
            .items(["item_heart"; 2]),
        Seat::dire(Hero::LION)
            .at(arena_offset(300, -250))
            .level(15)
            .item("item_cyclone"),
    ]);
    s.advance(100.ms());

    let mark = s.checkpoint();
    s.hero(tech)
        .cast_on(Ab::BLAST_OFF, arena_east(600))
        .until_effect(tech, Ef::BLAST_OFF_LEAP);
    s.wait_until(1.s(), "Techies leaps toward bystander", |s| {
        s.view(tech).pos.x >= arena_east(280).x
    });
    s.hero(euls_caster)
        .use_item_on("item_cyclone", tech)
        .until_effect(tech, Ef::CYCLONE);
    // Confirm Eul's actually lifted Techies directly over Sven so clear-ground landing is exercised.
    let bpos = s.view(bystander).pos;
    s.observe(tech).pos.assert_within(
        bpos,
        Interval::data("Eul's lifts Techies directly over Sven", fx(0)..=fx(15)),
    );
    s.advance(3.2.s());

    s.observe_damage_since(mark, bystander)
        .by_ability(Ab::BLAST_OFF)
        .assert_eq(0);
    s.observe_damage_since(mark, tech)
        .by_ability(Ab::BLAST_OFF)
        .assert_eq(0);
    s.observe(tech).pos.assert_outside(bpos, fx(47));
}

mod dotaoss_only;
mod legacy_non_vscript;

#[test]
#[ignore = "pv3 RED: a Sticky Bomb does not chase a hero who comes after it landed (live not slowed; dotaoss chased)"]
fn sticky_bomb_does_not_chase_a_hero_who_comes_after_it_landed() {
    // Live: Lion blinks in 0.7 s after the landing, is not slowed, and stands in the blast.
    let (mut s, [techies, lion]) = TestServer::arena([
        Seat::rad(Hero::TECHIES).level(18).learn(Ab::STICKY_BOMB, 4),
        Seat::dire(Hero::LION)
            .east(1400)
            .level(10)
            .items(["item_blink", "item_heart"]),
    ])
    .passive()
    .build();
    let thrown = s.checkpoint();
    s.hero(techies)
        .cast_on(Ab::STICKY_BOMB, arena_east(700))
        .until_cast();
    s.advance(1900.ms());
    s.hero(lion)
        .use_item_on("item_blink", arena_east(800))
        .until_cast();
    s.advance(400.ms());
    s.observe(lion)
        .has_effect(Ef::STICKY_BOMB_SLOW)
        .assert_false();
    s.advance(600.ms());
    s.observe_damage_since(thrown, lion)
        .by_ability(Ab::STICKY_BOMB)
        .assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: a Sticky Bomb latches as it lands on a hero (live at 1.17 s; dotaoss 0.2 s later)"]
fn sticky_bomb_latches_as_it_lands_on_a_hero() {
    // Live: thrown at Lion's feet it holds him 1.17 s after the throw and goes off 1.5 s later.
    let (mut s, [techies, lion]) = TestServer::arena([
        Seat::rad(Hero::TECHIES).level(18).learn(Ab::STICKY_BOMB, 4),
        Seat::dire(Hero::LION)
            .east(600)
            .level(10)
            .item("item_heart"),
    ])
    .passive()
    .build();
    s.hero(techies)
        .cast_on(Ab::STICKY_BOMB, arena_east(600))
        .until_cast();
    let thrown = s.checkpoint();
    s.advance(1100.ms());
    s.observe(lion)
        .has_effect(Ef::STICKY_BOMB_SLOW)
        .assert_false();
    s.advance(150.ms());
    s.observe(lion)
        .has_effect(Ef::STICKY_BOMB_SLOW)
        .assert_true();
    s.advance(1500.ms());
    s.observe_damage_since(thrown, lion)
        .by_ability(Ab::STICKY_BOMB)
        .assert_gt(0);
}

#[test]
#[ignore = "pv3 RED: the falloff of a Proximity Mine keeps its fraction (live 495; dotaoss 497)"]
fn proximity_mine_falloff_keeps_its_fraction() {
    // 250 units off, 100 past the full reach: 700 * (1 - 0.5 * 100 / 350) = 600, not 86% = 602.
    // Lion's 6.6 + 20 points less of resistance leave 82.5% of it.
    let (mut s, [techies, lion]) = TestServer::arena([
        Seat::rad(Hero::TECHIES)
            .level(18)
            .learn(Ab::PROXIMITY_MINES, 3),
        Seat::dire(Hero::LION)
            .east(650)
            .level(10)
            .item("item_heart"),
    ])
    .passive()
    .build();
    let planted = s.checkpoint();
    s.hero(techies)
        .cast_on(Ab::PROXIMITY_MINES, arena_east(400))
        .until_cast();
    s.advance(2500.ms());
    s.observe_damage_since(planted, lion)
        .by_ability(Ab::PROXIMITY_MINES)
        .assert_in(Interval::data("600 through Lion's resistance", 494..=495));
}

#[test]
#[ignore = "pv3 RED: a Minefield Sign strikes a blink once (live 187; dotaoss four times)"]
fn minefield_sign_strikes_a_blink_once() {
    // Live: a blink of 950 units inside the minefield costs one strike of 300, 187 on Lion.
    let (mut s, [techies, lion]) = TestServer::arena([
        Seat::rad(Hero::TECHIES).level(18).scepter(),
        Seat::dire(Hero::LION).east(2000).level(25).items([
            "item_blink",
            "item_heart",
            "item_heart",
        ]),
    ])
    .passive()
    .build();
    s.hero(techies)
        .cast_on(Ab::MINEFIELD_SIGN, arena_east(5))
        .until_cast();
    s.hero(techies).at(arena_offset(0, 1500));
    s.hero(lion).at(arena_east(150)).stop();
    s.advance(1500.ms());
    let armed = s.checkpoint();
    s.hero(lion)
        .use_item_on("item_blink", arena_east(-700))
        .until_cast();
    s.advance(300.ms());
    s.observe_damage_since(armed, lion)
        .assert_in(Interval::data("300 through 37.6% resistance", 186..=188));
}
