//! Flesh Golem (R) scenarios for Undying.

use dotaoss_proto::{
    AbilityId as Ab, DamageKind, EffectId as Ef, HeroId, ItemId, TalentSlot, Vec2,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, SeatSpec, TestServer, UnitHandle,
    arena_east,
};

use super::fx;

#[test]
fn undying_flesh_golem_all_ranks_str_pct_ms_plague_amp_dispel_decay_and_l25r() {
    // Flesh Golem R1..R3:
    // cd: 140s, mana: 100/125/150, duration: 40s, undispellable (survives enemy Eul's Cyclone!),
    // str_percentage: +40/50/60% (+50% L25R TalentSlot::of::<7>() -> +110%), movement_bonus: +25 (295 -> 320),
    // Plague attack: slow -30/35/40%, damage_amp +20/25/30% (100 Pure -> 120/125/130!), Basic Dispel removes plague!
    let (mut s, [u, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING).level(25).learn(Ab::DECAY, 4),
        Seat::dire(HeroId::AXE)
            .east(130)
            .level(1)
            .item(ItemId::HEART)
            .item(ItemId::HEART)
            .item("item_cyclone"),
    ])
    .passive()
    .build();

    // L25 Undying: STR 22 + 24*2.4 = 79.6 -> 79 (max_hp = 200 + 79*20 = 1780).
    // Axe has Eul's (+20 MS -> 335 base MS): R1 -30% = 234.5 MS!
    s.observe(u).max_hp.assert_eq(1780);
    s.observe(u).move_speed.assert_eq(fx(295));

    // 1. R1 Flesh Golem (+40% STR -> 2420, +25 MS -> 320, 140s CD, -30% slow -> 234.5, +20% amp -> 120,
    //    Basic Dispel removes plague, enemy Cyclone does NOT dispel Flesh Golem, expires after 40s)!
    s.hero(u)
        .learn(Ab::FLESH_GOLEM, 1)
        .cast(Ab::FLESH_GOLEM)
        .until_cast();
    s.advance(100.ms());
    s.observe(u)
        .ability(Ab::FLESH_GOLEM)
        .cooldown
        .assert_in(Interval::data("Flesh Golem 140s CD", 139.5.s()..=140.0.s()));
    s.observe(u).has_effect(Ef::FLESH_GOLEM).assert_true();
    s.observe(u).move_speed.assert_eq(fx(320));
    s.observe(u).max_hp.assert_in(Interval::data(
        "Flesh Golem R1 +40% STR max_hp (2420)",
        2400..=2440,
    ));

    s.hero(u).attack(foe).until_hit_on(foe);
    s.hero(u).stop();
    s.observe(foe)
        .has_effect(Ef::FLESH_GOLEM_PLAGUE)
        .assert_true();
    s.observe(foe).move_speed.assert_in(Interval::data(
        "Flesh Golem R1 Plague -30% slow (335 * 0.70 = 234.5)",
        fx(234)..=fx(235),
    ));
    let m_r1 = s.checkpoint();
    s.hit(u, foe, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_r1, foe)
        .total()
        .assert_in(Interval::data("Flesh Golem R1 +20% amp (120)", 119..=121));

    // Basic Dispel removes Flesh Golem Plague; enemy Cyclone does NOT remove Flesh Golem buff!
    s.hero(foe).dispel(false, false);
    s.advance(100.ms());
    s.observe(foe)
        .has_effect(Ef::FLESH_GOLEM_PLAGUE)
        .assert_false();
    s.hero(foe).use_item_on("item_cyclone", u).until_cast();
    s.advance(2.7.s());
    s.observe(u).has_effect(Ef::FLESH_GOLEM).assert_true();

    // Wait out 40s R1 Flesh Golem -> expires back to 1780 max_hp, 295 MS!
    s.advance(38.0.s());
    s.observe(u).has_effect(Ef::FLESH_GOLEM).assert_false();
    s.observe(u).max_hp.assert_eq(1780);
    s.observe(u).move_speed.assert_eq(fx(295));

    // 2. Fresh R3 Flesh Golem (+60% STR -> 2740, +30% amp -> 130)!
    s.hero(u)
        .learn(Ab::FLESH_GOLEM, 2)
        .refresh_hero(true, true)
        .cast(Ab::FLESH_GOLEM)
        .until_cast();
    s.advance(100.ms());
    s.observe(u).max_hp.assert_in(Interval::data(
        "Flesh Golem R3 +60% STR max_hp (2740)",
        2720..=2760,
    ));
    s.hero(foe).set_pools(100, 100);
    s.hero(u).attack(foe).until_hit_on(foe);
    s.hero(u).stop();
    let m_r3 = s.checkpoint();
    s.hit(u, foe, 100, DamageKind::Pure);
    s.advance(100.ms());
    s.observe_damage_since(m_r3, foe)
        .total()
        .assert_in(Interval::data("Flesh Golem R3 +30% amp (130)", 129..=131));

    // 3. Wait out 40s R3 Flesh Golem, learn L25R (+50% -> +110% STR -> ~3540), then Decay (+4 STR -> ~3700)!
    s.advance(40.5.s());
    s.observe(u).has_effect(Ef::FLESH_GOLEM).assert_false();
    s.hero(u)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true)
        .cast(Ab::FLESH_GOLEM)
        .until_cast();
    s.advance(100.ms());
    s.observe(u).max_hp.assert_in(Interval::data(
        "L25R +110% Flesh Golem STR max_hp (~3520..3560)",
        3500..=3580,
    ));
    s.hero(u).cast_on(Ab::DECAY, arena_east(130)).until_cast();
    s.advance(100.ms());
    s.observe(u).max_hp.assert_in(Interval::data(
        "L25R Flesh Golem multiplies Decay +4 STR (+8.4 STR -> ~3680..3720)",
        3660..=3740,
    ));
}

#[test]
fn undying_flesh_golem_immediate_does_not_cancel_tp_scroll() {
    // Flesh Golem is NO_TARGET | IMMEDIATE WITHOUT IGNORE_CHANNEL!
    // Control: bare TP Scroll completes (>800u from ARENA_WEST).
    // Test: ordering Flesh Golem mid-TP Scroll keeps TP channeling on live.
    let (mut s, [u, _foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(6)
            .learn(Ab::FLESH_GOLEM, 1)
            .item("item_tpscroll"),
        Seat::dire(HeroId::AXE).east(800).level(1),
    ])
    .passive()
    .build();

    // Control: bare TP Scroll completes!
    s.hero(u).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(u)
        .use_item_on("item_tpscroll", arena_east(-1800))
        .until_cast();
    s.advance(3.6.s());
    s.observe(u).pos.assert_outside(ARENA_WEST, fx(800));

    // Return to ARENA_WEST, 2nd TP Scroll to Radiant fountain (2200,2200), order Flesh Golem mid-TP!
    s.hero(u)
        .at(ARENA_WEST)
        .hold()
        .item("item_tpscroll")
        .refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(u)
        .use_item_on("item_tpscroll", Vec2::from_ints(2200, 2200))
        .until_cast();
    s.advance(0.6.s());
    s.hero(u).try_cast(Ab::FLESH_GOLEM).allow_rejected();
    s.advance(3.6.s());
    s.observe(u).pos.assert_outside(ARENA_WEST, fx(800));
    // Live defers the order: the ability casts right after the 3.0s TP completes (140 - 1.1 =
    // 138.8s left at +3.6s).
    s.observe(u)
        .ability(Ab::FLESH_GOLEM)
        .cooldown
        .assert_in(Interval::data(
            "Flesh Golem deferred until the TP completes: 140s CD cast ~3.1s after the TP order (live act 138.8s/138.9s in 2 runs)",
            138700.ms()..=139000.ms(),
        ));

    // Positive control (same order outside a channel): it casts and enters its 140s cooldown in BOTH engines.
    s.hero(u).refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(u).cast(Ab::FLESH_GOLEM).until_cast();
    s.observe(u)
        .ability(Ab::FLESH_GOLEM)
        .cooldown
        .assert_in(Interval::data(
            "Control: R1 Flesh Golem 140s CD right after the cast",
            139800.ms()..=140000.ms(),
        ));
}

#[test]
fn flesh_golem_does_not_spawn_zombies_when_tombstone_is_unlearned() {
    // Live Dota 7029: Flesh Golem attacks only spawn a zombie when Tombstone is learned (>= L1);
    // with Tombstone at level 0, attacking under Flesh Golem applies the plague slow/amp but
    // spawns zero zombies (so once Undying stops attacking, foe takes 0 follow-up damage).
    let (mut s, [u, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(18)
            .learn(Ab::FLESH_GOLEM, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(120)
            .level(1)
            .items([ItemId::HEART; 2])
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(u).cast(Ab::FLESH_GOLEM).until_cast();
    s.hero(u).attack(foe).until_hit_on(foe);
    s.hero(u).hold();
    // Control: Flesh Golem Plague is applied by the attack even without Tombstone.
    s.observe(foe)
        .has_effect(Ef::FLESH_GOLEM_PLAGUE)
        .assert_true();

    // With Tombstone unlearned, zero zombies spawned -> 0 follow-up damage after Undying stops!
    let m_after = s.checkpoint();
    s.advance(3.0.s());
    s.observe_damage_since(m_after, foe).total().assert_eq(0);
}

/// Parity contract (code audit): Manta illusions spawned while Undying is in Flesh Golem inherit Flesh
/// Golem form and its HP/MS bonus (`undying/definition.rs:43` omits `inherited_by_illusions`).
#[test]
fn undying_manta_illusion_inherits_flesh_golem_form() {
    let (mut s, [und, _foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(18)
            .learn(Ab::FLESH_GOLEM, 3)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .build();
    s.hero(und).cast(Ab::FLESH_GOLEM).until_cast();
    s.advance(100.ms());
    s.observe(und).has_effect(Ef::FLESH_GOLEM).assert_true();
    let real_hp = s.view(und).max_hp;
    s.hero(und).use_item(ItemId::MANTA).until_cast();
    s.advance(200.ms());
    let ill = s.illusion(und, 0);
    assert!(
        s.unit_view(ill).has_effect(Ef::FLESH_GOLEM),
        "Undying Manta illusion spawned during Flesh Golem must inherit Flesh Golem"
    );
    assert!(
        s.unit_view(ill).max_hp >= real_hp - 20,
        "Undying Flesh Golem illusion must inherit Flesh Golem max HP (real={real_hp}, ill={})",
        s.unit_view(ill).max_hp
    );
}

/// Status Resistance shortens the bite and Decay but not the plague of the Flesh Golem.
#[test]
#[ignore = "pv3 RED: Status Resistance does not shorten the plague of Flesh Golem (live 3 s at 50%; dotaoss 1.5 s)"]
fn flesh_golem_plague_lasts_its_whole_time_under_status_resistance() {
    let (mut s, [und, foe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .level(18)
            .learn(Ab::FLESH_GOLEM, 3)
            .held()
            .no_auto_attack(),
        Seat::dire(HeroId::AXE)
            .east(130)
            .level(18)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.set_status_resist(foe, 5_000, 30.s());
    s.hero(und).cast(Ab::FLESH_GOLEM).until_cast();
    s.hero(und).attack(foe).until_hit_on(foe);
    s.hero(und).stop();
    s.advance(2.s());
    s.observe(foe)
        .has_effect(Ef::FLESH_GOLEM_PLAGUE)
        .assert_true();
}

/// A hero of the Radiant that does only what it is ordered to.
fn rad(hero: HeroId) -> SeatSpec {
    Seat::rad(hero).held().no_auto_attack()
}

/// A hero of the Dire that does only what it is ordered to.
fn dire(hero: HeroId) -> SeatSpec {
    Seat::dire(hero).held().no_auto_attack()
}

/// Roshan's flesh raises no zombie.
#[test]
#[ignore = "pv3 RED: an attack of the Flesh Golem on Roshan raises no zombie (dotaoss 1)"]
fn flesh_golem_raises_no_zombie_from_roshan() {
    let (mut s, [und, _foe]) = TestServer::arena([
        rad(HeroId::UNDYING)
            .level(18)
            .skills(&[(Ab::FLESH_GOLEM, 3), (Ab::TOMBSTONE, 4)])
            .items([ItemId::HEART; 4]),
        dire(HeroId::AXE).east(1500),
    ])
    .build();
    let (roshan, _) = s.find_roshan_in_pit(und);
    s.hero(und).cast(Ab::FLESH_GOLEM).until_cast();
    s.hero(und).attack(roshan).until_hit_on(roshan);
    s.advance(100.ms());
    s.observe(roshan)
        .has_effect(Ef::FLESH_GOLEM_PLAGUE)
        .assert_true();
    assert_eq!(s.summons_of(und).len(), 0);
}

/// Undying against a Lone Druid whose Spirit Bear stands `dx` east of him.
fn against_a_spirit_bear(
    undying: dotaoss_testkit::SeatSpec,
    dx: i32,
) -> (TestServer, [SeatHandle; 2], UnitHandle) {
    let (mut s, [undying, druid]) = TestServer::arena([
        undying,
        Seat::dire(HeroId::LONE_DRUID)
            .level(7)
            .east(1100)
            .held()
            .no_auto_attack(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).at(arena_east(dx)).hold();
    s.advance(100.ms());
    (s, [undying, druid], bear)
}

#[test]
fn flesh_golem_raises_a_zombie_beside_a_spirit_bear() {
    let (mut s, [und, _druid], bear) = against_a_spirit_bear(
        Seat::rad(HeroId::UNDYING)
            .level(18)
            .skills(&[(Ab::FLESH_GOLEM, 3), (Ab::TOMBSTONE, 4)])
            .held()
            .no_auto_attack(),
        130,
    );
    s.hero(und)
        .at(ARENA_WEST)
        .cast(Ab::FLESH_GOLEM)
        .until_cast();
    s.hero(und).attack(bear).until_hit_on(bear);
    s.hero(und).stop();
    s.advance(100.ms());
    assert_eq!(s.summons_of(und).len(), 1);
}
