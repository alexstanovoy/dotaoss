//! Section B: Spirit Bear (`lone_druid_spirit_bear`), Return, Leash, Scepter Stored Spirit,
//! and Shard Fetch (`lone_druid_spirit_bear_fetch`).

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, Fixed, HeroId, ItemId, StatusFlags as Sf, Team,
    fixed,
};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::{arena_passive, dire, rad};
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, UnitHandle,
    arena_east, arena_offset,
};

use super::{fx, ld_passive_vs_pudge, summon_bear_bound};

#[test]
fn spirit_bear_base_stats_level_growth_recall_leash_and_return_channel() {
    let (mut s, [ld, _pudge]) = ld_passive_vs_pudge(1, &[], 1500);
    s.advance(100.ms());

    // Summon Spirit Bear: 1500 HP, 300 mana, -1 armor, 310 MS, 28 dmg, 120s CD!
    let bear = summon_bear_bound(&mut s, ld);
    s.observe(ld)
        .ability(Ab::SPIRIT_BEAR)
        .cooldown
        .assert_in(Interval::data("Spirit Bear CD = 120s", 119.s()..=120.s()));
    s.observe(bear).max_hp.assert_eq(1500);
    s.observe(bear).max_mana.assert_eq(300);
    s.observe(bear).armor.assert_eq(fx(-1));
    s.observe(bear).move_speed.assert_eq(fx(310));
    s.observe(bear).attack_damage.assert_eq(28);

    // Druid leveling to L11 grants Bear +45 STR (+900 HP -> 2400), +45 AGI (+7.5 armor -> 6.5), +5 INT (+60 mana -> 360)!
    s.hero(ld).level(11);
    s.advance(150.ms());
    s.observe(bear).max_hp.assert_eq(2400);
    s.observe(bear).max_mana.assert_eq(360);
    s.observe(bear)
        .armor
        .assert_ratio(13, 2, "L11 Bear -1 + 45/6 = 6.5 armor");

    // Attack leash (1100u): Bear within 1000u is not disarmed (beyond-leash probe is separate).
    s.unit(bear).at(arena_east(1000)).hold();
    s.advance(100.ms());
    s.observe(bear).disarmed.assert_false();

    // Return channels 3.0s and teleports Bear back to Druid (without refilling HP)!
    s.set_hp(bear, 500);
    s.unit(bear).at(arena_east(2200)).hold();
    s.advance(100.ms());
    s.unit(bear).cast(Ab::SPIRIT_BEAR_RETURN);
    s.advance(2.0.s());
    s.observe(bear).pos.assert_outside(ARENA_WEST, fx(500));
    s.advance(1.3.s());
    s.observe(bear).pos.assert_within(
        ARENA_WEST,
        Interval::data("Return lands Bear beside Druid", fx(0)..=fx(250)),
    );
    s.observe(bear)
        .hp
        .assert_in(Interval::data("Return does not refill HP", 495..=530));

    // Recasting Spirit Bear while alive recalls same bear and refills HP to full (2400)!
    s.unit(bear).at(arena_east(900)).hold();
    s.hero(ld).refresh_hero(true, true);
    s.hero(ld).cast(Ab::SPIRIT_BEAR).until_cast();
    s.observe(bear).hp.assert_eq(2400);
    s.observe(bear).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Recast Spirit Bear recalls Bear beside Druid",
            fx(0)..=fx(250),
        ),
    );
}

#[test]
fn spirit_bear_return_root_interrupts_channel() {
    let (mut s, [ld, axe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID),
        Seat::dire(HeroId::AXE).east(600).item("item_rod_of_atos"),
    ])
    .passive()
    .build();
    let bear = summon_bear_bound(&mut s, ld);
    s.unit(bear).at(arena_east(950)).hold();
    s.advance(100.ms());

    // Return begins channeling, then Rod of Atos root interrupts it!
    s.unit(bear).cast(Ab::SPIRIT_BEAR_RETURN);
    s.advance(200.ms());
    s.hero(axe)
        .use_item_on("item_rod_of_atos", bear)
        .until_cast();
    s.advance(400.ms());
    s.observe(bear).rooted.assert_true();
    s.advance(3.0.s());
    s.observe(bear).pos.assert_within(
        arena_east(950),
        Interval::data("Root cancelled Return channel", fx(0)..=fx(50)),
    );
}

#[test]
fn spirit_bear_return_channels_immediately_after_hero_damage() {
    let (mut s, [ld, axe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .build();
    let bear = summon_bear_bound(&mut s, ld);
    s.unit(bear).at(arena_east(480)).hold();
    s.advance(100.ms());

    // In-test control: Axe (57..=61 raw) damages the -1 armor Bear in both engines: 60..=66 with integer
    // HP deltas. About 1 in 3 live hits lands ~25% lower (46..=48 in 3 of 10 live hits; cause not found in
    // the 7029 KV; never in dotaoss), so the window spans both.
    let m_hit = s.checkpoint();
    s.hero(axe).attack(bear).until_hit().hold();
    s.observe_damage_since(m_hit, bear)
        .by_attack()
        .assert_in(Interval::data(
            "Axe hits Bear: 60..=66, or a ~25% lower live hit (46..=48)",
            45..=66,
        ));

    // Move Bear to 1200u and cast Return immediately: live Dota 7029 teleports Bear beside Druid!
    s.unit(bear).at(arena_east(1200)).hold();
    s.unit(bear)
        .try_cast(Ab::SPIRIT_BEAR_RETURN)
        .allow_rejected();
    s.advance(3.3.s());
    s.observe(bear).pos.assert_within(
        ARENA_WEST,
        Interval::data("Return succeeds after hero damage", fx(0)..=fx(250)),
    );
}

#[test]
fn spirit_bear_can_attack_at_1200u_without_disarm() {
    let (mut s, [ld, lion]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID),
        Seat::dire(HeroId::LION).east(1320).item(ItemId::HEART),
    ])
    .passive()
    .build();
    let bear = summon_bear_bound(&mut s, ld);
    // In-test control: Bear at 1000u is not disarmed in both engines.
    s.unit(bear).at(arena_east(1000)).hold();
    s.advance(100.ms());
    s.observe(bear).disarmed.assert_false();

    // Move Bear to 1200u (>1100u KV leash): live Dota 7029 does NOT disarm Bear and lands a 24-dmg hit!
    s.unit(bear).at(arena_east(1200)).hold();
    s.advance(100.ms());
    s.observe(bear).disarmed.assert_false();
    let m = s.checkpoint();
    s.unit(bear).attack(lion);
    s.advance(1.5.s());
    s.observe_damage_since(m, lion)
        .by_attack()
        .assert_in(Interval::data(
            "One R1 Bear hit on L1 Lion = 28 * 50/59 (armor 3.0) = 23.7 (live 24 in 2 runs)",
            23..=24,
        ));
}

#[test]
fn spirit_bear_scepter_6s_cd_and_stores_dying_druid_invulnerable_without_stun() {
    let (mut s, [druid, bane]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).passive(),
        Seat::dire(HeroId::BANE)
            .level(7)
            .learn(Ab::BRAIN_SAP, 4)
            .east(300)
            .passive(),
    ])
    .build();
    let bear = summon_bear_bound(&mut s, druid);
    s.unit(bear).at(arena_east(80)).hold();
    s.hero(druid)
        .item("item_ultimate_scepter")
        .put_item("item_ultimate_scepter", bear);
    s.advance(166.ms());
    s.observe(bear)
        .item("item_ultimate_scepter")
        .has
        .assert_true();
    s.observe(bear)
        .item("item_ultimate_scepter")
        .cooldown
        .assert_in(Interval::data("Bear Scepter initial 6s CD", 5.s()..=6.s()));
    s.advance(7.s());
    s.observe(bear)
        .item("item_ultimate_scepter")
        .cooldown
        .assert_eq(0.ms());

    // Fatal Brain Sap stores Lone Druid inside Bear: alive, invulnerable, NOT stunned!
    s.set_hp(druid, 100);
    s.hero(bane).cast_on(Ab::BRAIN_SAP, druid).until_cast();
    s.advance(166.ms());
    let stored = s.observe(druid);
    stored.alive.assert_true();
    stored.stunned.assert_false();
    stored.silenced.assert_false();
    stored.rooted.assert_true();
    stored.disarmed.assert_true();
    stored.muted.assert_true();
    stored.ethereal.assert_true();
    stored.invulnerable.assert_true();
    stored.invisible.assert_true();
    stored.phased.assert_true();
}

#[test]
fn true_form_adds_full_health_bonus_to_current_hp_and_keeps_it_on_expiry() {
    let (mut s, [druid]) = TestServer::arena([Seat::rad(HeroId::LONE_DRUID)
        .level(6)
        .learn(Ab::LONE_DRUID_TRUE_FORM, 1)
        .hp(200)
        .passive()])
    .build();
    s.hero(druid).cast(Ab::LONE_DRUID_TRUE_FORM).until_cast();
    s.advance(2.s());
    s.observe(druid).hp.assert_eq(707);
    s.advance(25.s());
    s.observe(druid).max_hp.assert_eq(860);
    s.observe(druid).hp.assert_eq(797);
}

#[test]
fn spirit_bear_fetch_requires_bears_own_shard_and_persists_across_resummon() {
    let (mut s, [druid, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).passive(),
        Seat::dire(HeroId::AXE).east(800).passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.observe(bear)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .level
        .assert_eq(0);

    // Lone Druid's own Shard does NOT unlock Fetch on Spirit Bear (even after resummon).
    s.hero(druid).shard();
    s.advance(0.2.s());
    s.observe(bear)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .level
        .assert_eq(0);
    s.hero(druid).destroy(bear);
    s.wait_death(bear);
    s.hero(druid).refresh_hero(true, true);
    let bear2 = summon_bear_bound(&mut s, druid);
    s.observe(bear2)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .level
        .assert_eq(0);

    // Spirit Bear's own Shard unlocks Fetch and persists across bear death & resummon.
    s.unit(bear2).shard();
    s.advance(0.2.s());
    s.observe(bear2)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .level
        .assert_eq(1);
    s.hero(druid).destroy(bear2);
    s.wait_death(bear2);
    s.hero(druid).refresh_hero(true, true);
    let bear3 = summon_bear_bound(&mut s, druid);
    s.observe(bear3)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .level
        .assert_eq(1);
}

#[test]
fn spirit_bear_fetch_roots_damages_drags_enemy_toward_druid_and_orders_attack() {
    let (mut s, [druid, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).passive(),
        Seat::dire(HeroId::AXE).east(550).level(7).passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.unit(bear).shard().at(arena_east(430)).hold();
    s.advance(0.15.s());

    let m_fetch = s.checkpoint();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .until_effect(foe, Ef::SPIRIT_BEAR_FETCH);

    s.observe(foe).rooted.assert_true();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_true();
    s.observe(bear).silenced.assert_true();
    s.observe(bear).disarmed.assert_true();
    s.observe(bear).move_speed.assert_eq(fixed!(310));
    s.observe(bear)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .cooldown
        .assert_in(Interval::data("Fetch 30s CD", 28.s()..=30.s()));

    // Manual move order away from Lone Druid is ignored while Fetch drags toward Lone Druid.
    s.unit(bear).try_move_to(arena_east(1200)).allow_rejected();
    s.wait_effect_end(foe, Ef::SPIRIT_BEAR_FETCH);

    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_false();
    s.observe(foe).rooted.assert_false();
    s.observe(foe).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Enemy dragged toward Lone Druid from 550u east",
            Fixed::ZERO..=Fixed::from_int(400),
        ),
    );
    s.observe_damage_since(m_fetch, foe)
        .by_ability(Ab::SPIRIT_BEAR_FETCH)
        .assert_in(Interval::data(
            "5x60 Fetch Magical vs Axe lv7 MR",
            214..=225,
        ));

    // When Fetch ends on an enemy, Spirit Bear automatically attacks that enemy!
    let after_fetch = s.checkpoint();
    s.advance(1.5.s());
    s.observe_damage_since(after_fetch, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Bear auto-attack after Fetch ends",
            15..=200,
        ));
}

#[test]
fn spirit_bear_fetch_drags_and_roots_ally_without_damage_and_refuses_druid() {
    let (mut s, [druid, ally, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).passive(),
        Seat::rad(HeroId::AXE).east(550).passive(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.unit(bear).shard().at(arena_east(100)).hold();
    s.advance(0.15.s());

    // Fetch refuses Lone Druid himself.
    s.unit(bear)
        .try_cast_on(Ab::SPIRIT_BEAR_FETCH, druid)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(bear)
        .ability(Ab::SPIRIT_BEAR_FETCH)
        .cooldown
        .assert_eq(0.s());

    // Fetch on allied hero roots and drags them toward Lone Druid with 0 damage.
    s.unit(bear).at(arena_east(430)).hold();
    let m = s.checkpoint();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, ally)
        .until_effect(ally, Ef::SPIRIT_BEAR_FETCH);
    s.observe(ally).rooted.assert_true();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_true();

    s.wait_effect_end(ally, Ef::SPIRIT_BEAR_FETCH);
    s.observe(ally).rooted.assert_false();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_false();
    s.observe(ally).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Ally dragged toward Lone Druid from 550u east",
            Fixed::ZERO..=Fixed::from_int(400),
        ),
    );
    s.observe_damage_since(m, ally).assert_eq(0);
}

#[test]
fn spirit_bear_fetch_respects_basic_dispel_break_distance_linkens_bkb_and_bear_stun() {
    let (mut s, [druid, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).passive(),
        Seat::dire(HeroId::AXE).east(550).level(7).passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.unit(bear).shard().at(arena_east(430)).hold();
    s.advance(0.15.s());

    // 1. Linken's Sphere blocks Fetch on cast.
    s.hero(foe).item(ItemId::LINKENS_SPHERE);
    let m_linkens = s.checkpoint();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .until_cast();
    s.advance(0.25.s());
    s.observe(foe)
        .item(ItemId::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data(
            "Linken's CD after Fetch block",
            12.s()..=14.s(),
        ));
    s.observe(foe)
        .has_effect(Ef::SPIRIT_BEAR_FETCH)
        .assert_false();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_false();
    s.observe_damage_since(m_linkens, foe)
        .by_ability(Ab::SPIRIT_BEAR_FETCH)
        .assert_eq(0);

    // 2. Debuff Immunity (BKB): Fetch does not pierce immunity while Bear still receives self-modifier.
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.wait_status(foe, Sf::DEBUFF_IMMUNE);
    s.unit(bear).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.unit(bear)
        .try_cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_BEAR_FETCH)
        .assert_false();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_true();
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::SPIRIT_BEAR_FETCH)
        .assert_eq(0);
    s.wait_status_end(foe, Sf::DEBUFF_IMMUNE);

    // 3. Basic Dispel on target ends Fetch early.
    s.unit(bear)
        .refresh_hero(true, true)
        .at(arena_east(430))
        .hold();
    s.hero(foe).at(arena_east(550)).hold();
    let m_dispel = s.checkpoint();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .until_effect(foe, Ef::SPIRIT_BEAR_FETCH);
    s.advance(0.2.s());
    s.hero(foe).dispel(false, false);
    s.advance(0.15.s());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_BEAR_FETCH)
        .assert_false();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_false();
    s.advance(2.5.s());
    s.observe_damage_since(m_dispel, foe)
        .by_ability(Ab::SPIRIT_BEAR_FETCH)
        .assert_in(Interval::data(
            "Only 1 initial Fetch tick before dispel",
            40..=50,
        ));

    // 4. Moving target beyond break_distance (425u) breaks Fetch immediately.
    s.unit(bear)
        .refresh_hero(true, true)
        .at(arena_east(430))
        .hold();
    s.hero(foe).at(arena_east(550)).hold();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .until_effect(foe, Ef::SPIRIT_BEAR_FETCH);
    s.hero(foe).at(arena_east(1200)).hold();
    s.advance(0.2.s());
    s.observe(foe)
        .has_effect(Ef::SPIRIT_BEAR_FETCH)
        .assert_false();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_false();

    // 5. Stunning Spirit Bear does NOT cancel Fetch.
    s.unit(bear)
        .refresh_hero(true, true)
        .at(arena_east(430))
        .hold();
    s.hero(foe).at(arena_east(550)).hold();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, foe)
        .until_effect(foe, Ef::SPIRIT_BEAR_FETCH);
    s.hero(foe).stun(bear, 1.s());
    s.advance(0.4.s());
    s.observe(bear).stunned.assert_true();
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_true();
    s.observe(foe)
        .has_effect(Ef::SPIRIT_BEAR_FETCH)
        .assert_true();
}

#[test]
fn spirit_bear_fetch_drags_enemy_creep_and_continues_holding_after_reaching_druid() {
    let (mut s, [druid, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(7).passive(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.unit(bear).shard().at(arena_east(120)).hold();
    s.advance(0.15.s());
    let creep = s.spawn_demo_melee_creep(druid, Team::Dire, arena_east(220));
    s.advance(0.1.s());
    s.unit(creep).hold();

    let m = s.checkpoint();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, creep)
        .until_effect(creep, Ef::SPIRIT_BEAR_FETCH);

    s.advance(1.5.s());
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_true();
    s.observe(creep)
        .has_effect(Ef::SPIRIT_BEAR_FETCH)
        .assert_true();
    s.observe(creep).rooted.assert_true();

    s.wait_effect_end(creep, Ef::SPIRIT_BEAR_FETCH);
    s.observe(bear)
        .has_effect(Ef::SPIRIT_BEAR_FETCH_SELF)
        .assert_false();
    s.observe_damage_since(m, creep)
        .by_ability(Ab::SPIRIT_BEAR_FETCH)
        .assert_eq(300);
}

#[test]
fn spirit_bear_fetch_kaya_spell_amp_applies_to_bear() {
    // Bear holding Kaya (+6%) deals amped 63..64 Magical damage on tick 1 vs 0%-MR enemy creep.
    let (mut s, [druid, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(7)
            .item("item_kaya")
            .passive(),
        Seat::dire(HeroId::PUDGE).east(1500).passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.unit(bear).shard().at(arena_east(80)).hold();
    s.hero(druid).put_item("item_kaya", bear);
    let creep = s.spawn_demo_melee_creep(druid, Team::Dire, arena_east(200));
    s.advance(0.15.s());
    s.unit(creep).hold();

    let m0 = s.checkpoint();
    s.unit(bear)
        .cast_on(Ab::SPIRIT_BEAR_FETCH, creep)
        .until_effect(creep, Ef::SPIRIT_BEAR_FETCH);
    s.advance(0.2.s());
    s.observe_damage_since(m0, creep)
        .by_ability(Ab::SPIRIT_BEAR_FETCH)
        .assert_in(Interval::data("Tick 1 Fetch with Kaya = 63..64", 62..=65));
}

/// Live Dota 7.42a (`build 7029`): Spirit Bear (`ConsideredHero = 1`, melee) receives melee hero
/// innate damage block (50% chance to block 16 physical attack damage). Over 32 hits from L1 Lion
/// (`48..54`, avg `51`) with Moon Shard + Hyperstone (`333` AS) vs L1 Bear (`-1` armor, mult
/// `1.0566`): unblocked 32 hits = `~1724` dmg (`dotaoss` = `1720`); with 50% 16-block (16.9 saved
/// per proc, `n=32, p=0.5, sigma=2.83 -> 6..26 blocks`), expected `~1454` dmg (`1260..=1620`).
#[test]
fn spirit_bear_has_innate_melee_damage_block() {
    let (mut s, [druid, attacker]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(1).passive(),
        Seat::dire(HeroId::LION)
            .east(350)
            .items(["item_moon_shard", "item_hyperstone"])
            .passive(),
    ])
    .build();

    let bear = summon_bear_bound(&mut s, druid);
    s.unit(bear).at(arena_east(150)).hold();
    s.hero(druid).at(arena_east(-400)).hold();
    s.advance(100.ms());

    // Control: Bear's L1 base armor is -1.0 and max HP is 1500 in both engines.
    s.observe(bear).armor.assert_eq(fx(-1));
    s.observe(bear).max_hp.assert_eq(1500);

    let m1 = s.checkpoint();
    s.hero(attacker).attack(bear).until_hit_on(bear);
    s.advance(7.8.s());
    s.unit(bear).set_pools(100, 100);
    s.advance(8.0.s());
    s.hero(attacker).stop();
    s.advance(400.ms());
    s.observe_damage_since(m1, bear)
        .by_attack()
        .assert_in(Interval::data(
            "32 hits vs Spirit Bear with 50% innate 16-block (n=32, p=0.5 -> 1260..=1620 vs unblocked ~1724)",
            1260..=1620,
        ));
}

/// Live Dota 7.42a (`build 7029`): Lone Druid in True Form counts as a melee hero, so Manta
/// illusions spawned during True Form deal melee illusion damage (33%) rather than ranged (25%).
#[test]
fn true_form_lone_druid_manta_illusions_deal_melee_share() {
    let (mut s, [ld, foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID)
            .level(18)
            .learn(Ab::LONE_DRUID_TRUE_FORM, 3)
            .items(["item_manta", "item_heart"])
            .passive(),
        Seat::dire(HeroId::LINA)
            .east(160)
            .items(["item_heart"; 2])
            .passive(),
    ])
    .build();

    // Control: ranged human Lone Druid Manta illusion deals 25% of white attack damage.
    s.hero(ld).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let ranged_ill = s.illusion(ld, 0);
    let ranged_ill1 = s.illusion(ld, 1);
    // Kill the second illusion and move Lone Druid clear so no hull overlaps the teleport spot.
    s.hero(foe)
        .hit(ranged_ill1, 10_000, dotaoss_proto::DamageKind::Pure);
    s.hero(ld).at(arena_east(1000)).hold();
    s.unit(ranged_ill).at(arena_east(-200)).stop();
    s.advance(100.ms());
    let m0 = s.checkpoint();
    s.unit(ranged_ill).attack(foe).until_hit_on(foe);
    s.unit(ranged_ill).stop();
    s.advance(300.ms());
    // Human L18 LD + Manta (+26 AGI) + Heart (+35 STR): white dmg ~112 * 0.25 * 0.826 = ~25.
    s.observe_damage_since(m0, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Ranged LD Manta illusion single hit (25%)",
            22..=28,
        ));

    // Probe: True Form Lone Druid Manta illusion deals 33% melee share.
    s.hero(foe)
        .hit(ranged_ill, 10_000, dotaoss_proto::DamageKind::Pure);
    s.hero(ld).at(ARENA_WEST).hold().refresh_hero(true, true);
    s.hero(ld).cast(Ab::LONE_DRUID_TRUE_FORM).until_cast();
    s.advance(2.3.s());
    s.hero(ld).use_item("item_manta").until_cast();
    s.advance(200.ms());
    let melee_ill = s.illusion(ld, 0);
    let melee_ill1 = s.illusion(ld, 1);
    s.hero(foe)
        .hit(melee_ill1, 10_000, dotaoss_proto::DamageKind::Pure);
    s.hero(ld).at(arena_east(1000)).hold();
    s.unit(melee_ill).at(arena_east(50)).stop();
    s.advance(100.ms());
    let m1 = s.checkpoint();
    s.unit(melee_ill).attack(foe).until_hit_on(foe);
    s.unit(melee_ill).stop();
    s.advance(300.ms());
    // Melee 33% share on same white dmg (~112 * 0.33 * 0.826 = ~33).
    s.observe_damage_since(m1, foe)
        .by_attack()
        .assert_in(Interval::data(
            "True Form LD Manta illusion single hit (33%)",
            30..=37,
        ));
}

fn summon_bear(s: &mut TestServer, druid: SeatHandle, at: i32) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(at)).hold();
    bear
}

fn summon_golem(s: &mut TestServer, warlock: SeatHandle, at: i32) -> UnitHandle {
    s.hero(warlock)
        .cast_on(Ab::CHAOTIC_OFFERING, arena_east(at))
        .until_cast();
    let golem = s.summoned(warlock, Ab::CHAOTIC_OFFERING, "npc_dota_warlock_golem", 0);
    // The stun of its landing passes first.
    s.advance(1500.ms());
    s.unit(golem).at(arena_east(at)).hold();
    golem
}

fn manta_image(s: &mut TestServer, owner: SeatHandle, at: i32) -> UnitHandle {
    s.hero(owner).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let image = s.illusion(owner, 0);
    s.unit(image).at(arena_east(at)).hold();
    image
}

#[test]
#[ignore = "pv3 RED: the bear's claws give a creep-hero no stack"]
fn entangling_claws_stack_on_a_creep_hero() {
    let (mut s, [druid, warlock]) = arena_passive([
        rad(HeroId::LONE_DRUID, 18, &[(Ab::LONE_DRUID_ENTANGLE, 4)]),
        dire(HeroId::WARLOCK, 700, 18, &[(Ab::CHAOTIC_OFFERING, 1)]),
    ]);
    let golem = summon_golem(&mut s, warlock, 300);
    let bear = summon_bear(&mut s, druid, 180);
    let blow = s.checkpoint();
    s.unit(bear).attack(golem).until_hit_on(golem);
    s.unit(bear).stop();
    s.advance(100.ms());
    // Control: the blow landed.
    s.observe_damage_since(blow, golem).by_attack().assert_gt(0);
    s.observe(golem)
        .has_effect(Ef::LONE_DRUID_ENTANGLE_COUNTER)
        .assert_true();
}

#[test]
#[ignore = "pv3 RED: the bear's claws give a hero's illusion no stack"]
fn entangling_claws_stack_on_an_illusion() {
    let (mut s, [druid, axe]) = arena_passive([
        rad(HeroId::LONE_DRUID, 18, &[(Ab::LONE_DRUID_ENTANGLE, 4)]),
        Seat::dire(HeroId::AXE)
            .east(1200)
            .level(18)
            .item(ItemId::MANTA)
            .item("item_heart"),
    ]);
    let image = manta_image(&mut s, axe, 300);
    let bear = summon_bear(&mut s, druid, 180);
    s.unit(bear).attack(image).until_hit_on(image);
    s.unit(bear).stop();
    s.advance(100.ms());
    s.observe(image).alive.assert_true();
    s.observe(image)
        .has_effect(Ef::LONE_DRUID_ENTANGLE_COUNTER)
        .assert_true();
}

/// The claws answer to the blow landing, not to the health it costs.
#[test]
#[ignore = "pv3 RED: a bear's blow that a barrier swallows whole leaves no Entangle stack"]
fn entangling_claws_stack_through_a_barrier() {
    let (mut s, [druid, lina, abaddon]) = arena_passive([
        rad(HeroId::LONE_DRUID, 7, &[(Ab::LONE_DRUID_ENTANGLE, 4)]),
        Seat::dire(HeroId::LINA).east(300).level(18),
        dire(HeroId::ABADDON, 900, 18, &[(Ab::APHOTIC_SHIELD, 4)]),
    ]);
    let bear = summon_bear(&mut s, druid, 180);
    // A bear on hold strikes who stands by, so it is kept from it until the shield is up.
    s.unit(bear).disarm_self(2.s());
    s.hero(abaddon)
        .cast_on(Ab::APHOTIC_SHIELD, lina)
        .until_effect(lina, Ef::APHOTIC_SHIELD);
    s.observe(lina)
        .has_effect(Ef::LONE_DRUID_ENTANGLE_COUNTER)
        .assert_false();
    let blow = s.checkpoint();
    s.unit(bear).attack(lina);
    s.advance(3.s());
    s.unit(bear).stop();
    // Control: the shield took all of it and still stands.
    s.observe_damage_since(blow, lina).assert_eq(0);
    s.observe(lina).has_effect(Ef::APHOTIC_SHIELD).assert_true();
    s.observe(lina)
        .has_effect(Ef::LONE_DRUID_ENTANGLE_COUNTER)
        .assert_true();
}

/// The backlash finds the druid wherever he is, out of reach of every other blow too.
#[test]
#[ignore = "pv3 RED: a druid in a cyclone pays nothing for the bear that falls"]
fn spirit_bear_backlash_reaches_a_druid_in_a_cyclone() {
    let (mut s, [druid, axe]) = arena_passive([
        Seat::rad(HeroId::LONE_DRUID).level(18).item("item_cyclone"),
        Seat::dire(HeroId::AXE).east(600).level(18),
    ]);
    let bear = summon_bear(&mut s, druid, 480);
    s.set_hp(bear, 5);
    s.hero(druid)
        .use_item_on("item_cyclone", druid)
        .until_cast();
    s.hero(axe).attack(bear).until_death_of(bear);
    s.hero(axe).stop();
    s.advance(200.ms());
    // Control: he is still up there.
    s.observe(druid).invulnerable.assert_true();
    s.observe(druid).max_hp.assert_eq(1500);
    s.observe(druid).hp.assert_in(Interval::data(
        "1500 less a fifth, and a moment of regeneration",
        1200..=1206,
    ));
}

fn bear_at(s: &mut TestServer, druid: SeatHandle, east: i32) -> UnitHandle {
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(east)).hold();
    bear
}

/// Live: a Spirit Bear that walks is armed at 1095 from its druid, disarmed at 1105 and armed again on
/// its way back. Set down there by a cheat it keeps the state it had, so a test has to walk it.
#[test]
#[ignore = "pv3 RED: a Spirit Bear more than 1100 from its druid is disarmed (dotaoss lets it strike)"]
fn a_spirit_bear_that_walks_beyond_its_leash_is_disarmed() {
    let (mut s, [druid, axe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(10),
        Seat::dire(HeroId::AXE).east(1400).level(20),
    ])
    .passive()
    .build();
    let bear = bear_at(&mut s, druid, 900);
    s.unit(bear).move_to(arena_east(1080));
    s.advance(1.s());
    s.observe(bear).disarmed.assert_false();
    let mark = s.checkpoint();
    s.unit(bear).attack(axe);
    s.advance(3.s());
    s.observe(bear).disarmed.assert_true();
    s.observe_damage_since(mark, axe).by_attack().assert_eq(0);
    s.unit(bear).move_to(arena_east(1000));
    s.advance(1500.ms());
    s.observe(bear).disarmed.assert_false();
}

/// Live: with an Aghanim's Scepter of its own it is armed at 1300 and disarmed at 1400.
#[test]
#[ignore = "pv3 RED: its own Scepter lets a Spirit Bear strike 1300 from its druid (dotaoss has no leash)"]
fn a_scepter_lengthens_the_leash_of_a_spirit_bear_to_1300() {
    let (mut s, [druid]) = TestServer::arena([Seat::rad(HeroId::LONE_DRUID)
        .level(10)
        .item("item_ultimate_scepter")])
    .passive()
    .build();
    let bear = bear_at(&mut s, druid, 100);
    s.hero(druid).put_item("item_ultimate_scepter", bear);
    s.advance(200.ms());
    s.unit(bear).at(arena_east(1100)).move_to(arena_east(1280));
    s.advance(1.s());
    s.observe(bear).disarmed.assert_false();
    s.unit(bear).move_to(arena_east(1340));
    s.advance(1.s());
    s.observe(bear).disarmed.assert_true();
}

/// The leash is between the two, whoever of them walks.
#[test]
#[ignore = "pv3 RED: a druid who walks more than 1100 from his Spirit Bear disarms it"]
fn a_druid_who_walks_off_disarms_his_spirit_bear() {
    let (mut s, [druid, axe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).level(10),
        Seat::dire(HeroId::AXE).east(1120).level(20),
    ])
    .passive()
    .build();
    let bear = bear_at(&mut s, druid, 1000);
    s.unit(bear).attack(axe).until_hit_on(axe);
    s.hero(druid).move_to(arena_offset(0, -900));
    s.advance(3.s());
    // Control: he did walk.
    s.observe(druid)
        .pos
        .assert_outside(arena_east(0), dotaoss_proto::Fixed::from_int(600));
    s.observe(bear).disarmed.assert_true();
}

/// `hero`, an enemy Spirit Bear 150 east of them, and an enemy Sven 250 east of them.
fn beside_a_bear(hero: SeatSpec) -> (TestServer, SeatHandle, SeatHandle, UnitHandle) {
    let (mut s, [hero, sven, druid]) = TestServer::arena([
        hero,
        Seat::dire(HeroId::SVEN).east(250).level(10),
        Seat::dire(HeroId::LONE_DRUID).east(1400).level(10),
    ])
    .passive()
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(150)).hold();
    s.advance(300.ms());
    (s, hero, sven, bear)
}

/// What the count read by `count` gains by the death of the bear, and then by that of Sven.
fn bear_death_gains(hero: SeatSpec, count: impl Fn(&TestServer, SeatHandle) -> i64) -> (i64, i64) {
    let (mut s, hero, sven, bear) = beside_a_bear(hero);
    let start = count(&s, hero);
    s.hero(hero).hit(bear, 30_000, DamageKind::Pure);
    s.advance(500.ms());
    s.observe(bear).alive.assert_false();
    let by_the_bear = count(&s, hero);
    s.hero(hero).hit(sven, 30_000, DamageKind::Pure);
    s.advance(500.ms());
    (by_the_bear - start, count(&s, hero) - by_the_bear)
}

fn bear_effect_stacks(effect: Ef) -> impl Fn(&TestServer, SeatHandle) -> i64 {
    move |s, hero| s.view(hero).effect_stacks(effect).map_or(0, i64::from)
}

#[test]
fn flesh_heap_gains_by_a_hero_and_not_by_a_spirit_bear() {
    let (bear, hero) = bear_death_gains(
        Seat::rad(HeroId::PUDGE).level(10),
        bear_effect_stacks(Ef::FLESH_HEAP),
    );
    assert_eq!((bear, hero), (0, 1));
}

#[test]
fn brain_drain_gains_by_a_hero_and_not_by_a_spirit_bear() {
    let (bear, hero) = bear_death_gains(
        Seat::rad(HeroId::SILENCER).level(10),
        bear_effect_stacks(Ef::BRAIN_DRAIN_GAIN),
    );
    assert_eq!(bear, 0);
    assert!(hero > 0);
}

#[test]
fn galvanized_gains_by_a_hero_and_not_by_a_spirit_bear() {
    let (bear, hero) = bear_death_gains(
        Seat::rad(HeroId::STORM_SPIRIT).level(10),
        bear_effect_stacks(Ef::GALVANIZED),
    );
    assert_eq!(bear, 0);
    assert!(hero > 0);
}

#[test]
fn urn_of_shadows_gains_by_a_hero_and_not_by_a_spirit_bear() {
    let (bear, hero) = bear_death_gains(
        Seat::rad(HeroId::SHADOW_FIEND).item(ItemId::URN_OF_SHADOWS),
        |s, fiend| i64::from(s.view(fiend).item_charges(ItemId::URN_OF_SHADOWS)),
    );
    assert_eq!(bear, 0);
    assert!(hero > 0);
}

#[test]
fn essence_shift_keeps_agility_for_good_by_a_hero_and_not_by_a_spirit_bear() {
    let (mut s, slark, sven, bear) = beside_a_bear(Seat::rad(HeroId::SLARK).level(10));
    let kept = bear_effect_stacks(Ef::ESSENCE_SHIFT_PERMANENT);
    s.hero(slark).attack(bear).until_hit_on(bear);
    s.hero(slark).stop();
    s.hero(slark).hit(bear, 30_000, DamageKind::Pure);
    s.advance(500.ms());
    s.observe(bear).alive.assert_false();
    assert_eq!(kept(&s, slark), 0);
    s.hero(slark).attack(sven).until_hit_on(sven);
    s.hero(slark).stop();
    s.hero(slark).hit(sven, 30_000, DamageKind::Pure);
    s.advance(500.ms());
    assert_eq!(kept(&s, slark), 1);
}

#[test]
fn jinada_steals_gold_off_a_hero_and_not_off_a_spirit_bear() {
    let hunter = Seat::rad(HeroId::BOUNTY_HUNTER)
        .level(10)
        .learn(Ab::JINADA, 4);
    let (mut s, hunter, sven, bear) = beside_a_bear(hunter);
    let stolen = |s: &mut TestServer, strike: &dyn Fn(&mut TestServer)| {
        let before = s.player(hunter).gold();
        strike(s);
        s.advance(200.ms());
        s.player(hunter).gold() - before
    };
    let off_the_bear = stolen(&mut s, &|s| {
        s.hero(hunter).attack(bear).until_hit_on(bear);
        s.hero(hunter).stop();
    });
    s.advance(10.s());
    let off_sven = stolen(&mut s, &|s| {
        s.hero(hunter).attack(sven).until_hit_on(sven);
        s.hero(hunter).stop();
    });
    assert!(off_sven >= 20, "off Sven {off_sven}");
    assert!(off_the_bear < 20, "off the bear {off_the_bear}");
}
