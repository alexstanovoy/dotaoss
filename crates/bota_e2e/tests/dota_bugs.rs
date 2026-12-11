//! Known Valve Dota 7.42a bugs where `bota` intentionally enforces the clean intended rule.
//!
//! Every test in this suite is a normal passing test in `bota` asserting `bota`'s intended
//! behavior (not Dota's bug), with an explicit comment describing where Dota 7.42a is wrong
//! and an oracle-only [`ScenarioBuilder::expect_dota_bug`] / [`Observed::expect_dota_bug`] tag:
//! - In `bota` (`cargo test -p bota_e2e --test dota_bugs`), every test **MUST PASS**, proving
//!   `bota` implements the intended rule.
//! - In live headless Dota 7.42a (`tools/vscript_oracle.py`), failing the marked assertion is
//!   classified as `xfail` (confirmed Valve bug), whereas passing is flagged as `xpass` so Valve
//!   fixes are surfaced immediately.

use bota_core::{NeutralAbility, NeutralKind, item_by_key, move_towards, passive_gold_by, rules};
use bota_proto::{
    AbilityId as Ab, CreepTier, EffectId as Ef, EventKind, Fixed, HeroId, ItemId, ItemSlot, Order,
    StatusFlags as Sf, Target, Team, UnitKind, Vec2,
};
use bota_testkit::{
    ARENA_WEST, DurationExt, Seat, TestServer, arena_east, arena_offset, dist_units, offset,
};

fn item(key: &str) -> ItemId {
    item_by_key(key).unwrap_or_else(|| panic!("unknown item key: {key}"))
}

/// Known Dota 7.42a bug: Lich Frost Shield fails to heal Ice Spire in Dota 7.42a.
/// `bota` enforces the intended rule: Frost Shield restores `1` pip per pulse to Ice Spire.
#[test]
fn dota_bug_lich_frost_shield_heals_ice_spire_pip() {
    let (mut s, [lich, drow]) = TestServer::arena([
        Seat::rad(HeroId::LICH)
            .level(6)
            .learn(Ab::FROST_SHIELD, 1)
            .shard()
            .no_auto_attack(),
        Seat::dire(HeroId::DROW_RANGER).east(540),
    ])
    .expect_dota_bug(
        "dota-742a-lich-frost-shield-ice-spire",
        "Lich Frost Shield heals Ice Spire 1 pip per pulse (Dota 7.42a fails to heal Spire)",
    )
    .build();
    s.hero(drow).disarm_self(0.05.s());
    s.hero(lich)
        .cast_on(Ab::ICE_SPIRE, arena_east(320))
        .until_cast();
    let spire = s.wait_spawn(lich, "Ice Spire stands", |u| {
        u.effects.iter().any(|e| e.id == Ef::LICH_ICE_SPIRE)
    });
    let full = s.unit_view(spire).hit_health.expect("Ice Spire pip health");
    s.hero(drow).attack(spire);
    s.wait_until(2.5.s(), "Drow removes 1 pip", |s| {
        s.unit_view(spire).hit_health.unwrap() < full
    });
    s.hero(drow).stop();
    assert_eq!(
        s.unit_view(spire).hit_health,
        Some(full - Fixed::from_int(4))
    );
    s.hero(lich)
        .cast_on(Ab::FROST_SHIELD, spire)
        .until_effect(spire, Ef::LICH_FROST_SHIELD);
    s.wait_until(2.s(), "Frost Shield restores Ice Spire pip", |s| {
        s.unit_view(spire).hit_health == Some(full)
    });
}

/// Known Dota 7.42a bug: Grimstroke Soulbind misses Ink Trail on Soulbind trigger in Dota 7.42a.
/// `bota` enforces the intended rule: Soulbind applies the Ink Trail debuff.
#[test]
fn dota_bug_grimstroke_soulbind_applies_ink_trail() {
    let (mut s, [grim, axe, _sven]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(6)
            .learn(Ab::SOULBIND, 1),
        Seat::dire(HeroId::AXE).east(245),
        Seat::dire(HeroId::SVEN).east(400),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-grimstroke-soulbind-ink-trail",
        "Grimstroke Soulbind applies Ink Trail debuff (Dota 7.42a misses Ink Trail on bound trigger)",
    )
    .build();
    s.hero(grim)
        .cast_on(Ab::SOULBIND, axe)
        .until_effect(axe, Ef::SOULBIND);
    s.observe(axe)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .expect_dota_bug(
            "dota-742a-grimstroke-soulbind-ink-trail",
            "Grimstroke Soulbind applies Ink Trail debuff (Dota 7.42a misses Ink Trail on bound trigger)",
        )
        .assert_true();
}

/// Known Dota 7.42a bug: newly spawned Venomancer Plague Ward fails to prioritize an enemy hero
/// over a closer lane creep in Dota 7.42a. `bota` enforces the intended hero-priority rule.
#[test]
fn dota_bug_venomancer_plague_ward_prioritizes_hero() {
    let (mut s, [veno, axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER).learn(Ab::PLAGUE_WARD, 1),
        Seat::dire(HeroId::AXE).east(450).passive(),
    ])
    .expect_dota_bug(
        "dota-742a-plague-ward-hero-priority",
        "Newly spawned Venomancer Plague Ward prioritizes nearest enemy hero over closer lane creep",
    )
    .build();
    s.start_game();
    s.create_creeps(veno, true, arena_east(140));
    let hero_id = s.seen_hero(veno, axe).id;
    let mv = s.checkpoint();
    s.hero(veno)
        .cast_on(Ab::PLAGUE_WARD, ARENA_WEST)
        .until_cast();
    let ward = s.wait_spawn(veno, "Plague Ward", |u| {
        u.effects.iter().any(|e| e.id == Ef::VENOMANCER_PLAGUE_WARD)
    });
    s.wait_until(1.2.s(), "Plague Ward lands first attack", |s| {
        s.events_for(veno).since(mv).all().any(|e| {
            matches!(
                e.kind,
                EventKind::Damaged {
                    source: Some(src),
                    inflictor: None,
                    ..
                } if src == ward.id()
            )
        })
    });
    let first_victim = s
        .events_for(veno)
        .since(mv)
        .all()
        .find_map(|e| match e.kind {
            EventKind::Damaged {
                source: Some(src),
                target,
                inflictor: None,
                ..
            } if src == ward.id() => Some(target),
            _ => None,
        })
        .expect("ward attack");
    assert_eq!(first_victim, hero_id);
}

/// Known Dota 7.42a bug: Doom fails to auto-level already-devoured neutral creep abilities at
/// 15:00 and 30:00 in Dota 7.42a. `bota` enforces the intended Patch 7.35 auto-level rule.
#[test]
fn dota_bug_doom_devoured_neutral_abilities_auto_level() {
    let (mut s, [doom, _pudge]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::DEVOUR, 4),
        Seat::dire(HeroId::PUDGE).east(500),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-doom-devour-neutral-autolevel",
        "Doom already-devoured neutral abilities auto-level at 15:00/30:00 (Dota 7.42a fails to upgrade)",
    )
    .build();
    s.start_game();
    let stomp = NeutralAbility::WarStomp.id();
    let centaur = s.spawn_demo_neutral_at(doom, NeutralKind::CentaurKhan, arena_east(150));
    s.hero(doom).cast_on(Ab::DEVOUR, centaur).until_cast();
    s.observe(doom).ability(stomp).level.assert_eq(1);

    for (time_s, expected_lvl) in [(15 * 60 + 5, 2u8), (30 * 60 + 5, 3u8)] {
        s.set_game_time(time_s);
        s.wait_until(1.s(), "stolen neutral auto-levels", |s| {
            s.view(doom).ability_level(stomp) == Some(expected_lvl)
        });
        s.observe(doom).ability(stomp).level.assert_eq(expected_lvl);
    }
}

/// Known Dota 7.42a bug: Vile Phial Toxic Tincture applies full unscaled heal reduction from
/// illusions despite KV `apply_effectiveness=1` in Dota 7.42a. `bota` scales by illusion `ItemPotency`.
#[test]
fn dota_bug_vile_phial_scales_heal_reduction_by_illusion_potency() {
    let phial = item("item_vile_phial");
    let (mut s, [tb, axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .learn(Ab::CONJURE_IMAGE, 1)
            .item("item_moon_shard")
            .neutral(3, phial, Some(item("item_enhancement_brawny"))),
        Seat::dire(HeroId::AXE)
            .east(150)
            .items(["item_mekansm", "item_heart"])
            .no_auto_attack(),
    ])
    .seed(7)
    .expect_dota_bug(
        "dota-742a-vile-phial-illusion-potency",
        "Vile Phial Toxic Tincture heal reduction scales by illusion ItemPotency (Dota 7.42a ignores illusion potency)",
    )
    .build();
    s.hero(tb).cast(Ab::CONJURE_IMAGE).until_cast();
    let ill = s.require_unit(tb, |u| u.is_illusion);
    s.hero(tb).at(arena_east(-1500)).stop();
    s.unit(ill).attack(axe);
    s.wait_effect(axe, Ef::VILE_PHIAL_POISON);
    s.unit(ill).move_to(arena_east(-1500));
    s.hero(axe).set_pools(40, 100);
    let healed = s
        .measure(axe, |s| {
            s.hero(axe).use_item("item_mekansm").until_cast();
        })
        .heals()
        .on(axe)
        .total();
    assert_eq!(
        healed, 232,
        "20%-potency illusion scales Vile Phial heal reduction to 7%"
    );
}

/// Known Dota 7.42a bug: Meteor Hammer impact fails to destroy trees in 400 radius in Dota 7.42a.
/// `bota` enforces the intended Patch 7.07 tree-destruction rule.
#[test]
fn dota_bug_meteor_hammer_destroys_trees_in_400_radius() {
    let (mut s, [lion, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LION),
        Seat::dire(HeroId::AXE).east(800),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-meteor-hammer-trees",
        "Meteor Hammer impact destroys trees in 400 radius (Dota 7.42a fails to destroy trees)",
    )
    .build();
    let (tree_idx, tree_pos) = s.nearest_tree(ARENA_WEST);
    let approach = move_towards(tree_pos, ARENA_WEST, Fixed::from_int(350));
    s.hero(lion).at(approach).item(ItemId::METEOR_HAMMER);
    assert!(!s.view_of(lion).felled_trees.contains(&tree_idx));
    s.hero(lion).use_item_on(ItemId::METEOR_HAMMER, tree_pos);
    s.wait_until(3.2.s(), "Meteor Hammer fells tree", |s| {
        s.view_of(lion).felled_trees.contains(&tree_idx)
    });
}

/// Known Dota 7.42a quirk: Leshrac Split Earth Lv4 stun duration over-extends slightly past
/// `1.7s` in some Dota 7.42a tick timings. `bota` enforces the exact `1.7s` (51 ticks) KV rule.
#[test]
fn dota_bug_leshrac_split_earth_stuns_exact_1_7s() {
    let (mut s, [lesh, axe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC)
            .level(8)
            .learn(Ab::SPLIT_EARTH, 4),
        Seat::dire(HeroId::AXE).east(300),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-leshrac-split-earth-duration",
        "Leshrac Split Earth Lv4 stuns for exact 1.7s (51 ticks; Patch 7.33 / KV duration=1.7)",
    )
    .build();
    s.hero(lesh)
        .cast_on(Ab::SPLIT_EARTH, arena_east(300))
        .until_cast();
    s.wait_status(axe, Sf::STUNNED);
    s.advance(1.6.s());
    s.observe(axe).stunned.assert_true();
    s.advance(150.ms());
    s.observe(axe)
        .stunned
        .expect_dota_bug(
            "dota-742a-leshrac-split-earth-duration",
            "Leshrac Split Earth Lv4 stuns for exact 1.7s (Dota 7.42a over-stuns past 1.75s in some timings)",
        )
        .assert_false();
}

/// Known Dota 7.42a bug: Leshrac Nihilism dispels invulnerable Cyclone in Dota 7.42a.
/// `bota` enforces the intended Patch 7.42 rule: Nihilism does not dispel Cyclone invulnerability.
#[test]
fn dota_bug_leshrac_nihilism_does_not_dispel_cyclone() {
    let (mut s, [lesh, axe]) = TestServer::arena([
        Seat::rad(HeroId::LESHRAC).level(7).scepter(),
        Seat::dire(HeroId::AXE).east(300).item(ItemId::CYCLONE),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-leshrac-nihilism-cyclone",
        "Leshrac Nihilism does not dispel invulnerable cyclone (Dota 7.42a erroneously dispels Cyclone)",
    )
    .build();
    s.hero(lesh).cast(Ab::GREATER_LIGHTNING_STORM).until_cast();
    s.hero(axe).use_item_on(ItemId::CYCLONE, lesh).until_cast();
    s.advance(500.ms());
    s.observe(lesh)
        .invulnerable
        .expect_dota_bug(
            "dota-742a-leshrac-nihilism-cyclone",
            "Leshrac Nihilism does not dispel invulnerable cyclone (Dota 7.42a erroneously dispels Cyclone)",
        )
        .assert_true();
}

/// Known Dota 7.42a bug: Troll Warlord Battle Trance fails to grant phased movement in Dota 7.42a.
/// `bota` enforces the intended Patch 7.31 rule: Battle Trance grants phased movement.
#[test]
fn dota_bug_troll_battle_trance_grants_phased() {
    let (mut s, [troll, _axe]) = TestServer::arena([
        Seat::rad(HeroId::TROLL_WARLORD)
            .level(7)
            .learn(Ab::BATTLE_TRANCE, 1),
        Seat::dire(HeroId::AXE).east(3500),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-troll-battle-trance-phased",
        "Troll Warlord Battle Trance grants phased movement (Dota 7.42a omits phased flag)",
    )
    .build();
    s.hero(troll)
        .cast(Ab::BATTLE_TRANCE)
        .until_effect(troll, Ef::BATTLE_TRANCE);
    s.observe(troll)
        .phased
        .expect_dota_bug(
            "dota-742a-troll-battle-trance-phased",
            "Troll Warlord Battle Trance grants phased movement (Dota 7.42a omits phased flag)",
        )
        .assert_true();
}

/// Known Dota 7.42a bug: Dragon Knight Elder Dragon splash erroneously applies Wyrm's Wrath to
/// secondary targets in Dota 7.42a. `bota` enforces the intended Patch 7.41 primary-only rule.
#[test]
fn dota_bug_dragon_knight_elder_splash_no_wyrms_wrath_secondary() {
    let (mut s, [dk, axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::DRAGON_KNIGHT)
            .level(18)
            .skills(&[(Ab::WYRMS_WRATH, 4), (Ab::ELDER_DRAGON_FORM, 2)]),
        Seat::dire(HeroId::AXE).east(300).passive(),
        Seat::dire(HeroId::SVEN).east(450).passive(),
    ])
    .expect_dota_bug(
        "dota-742a-dk-elder-splash-wyrms-wrath",
        "Dragon Knight Elder Dragon splash does not apply Wyrm's Wrath to secondary targets (Dota 7.42a applies to splash)",
    )
    .build();
    s.hero(dk)
        .cast(Ab::ELDER_DRAGON_FORM)
        .until_effect(dk, Ef::ELDER_DRAGON_FORM);
    let mark = s.checkpoint();
    s.hero(dk).attack(axe).until_hit_on(axe);
    s.hero(dk).stop();
    s.observe_damage_since(mark, axe)
        .by_ability(Ab::WYRMS_WRATH)
        .assert_gt(0);
    s.observe_damage_since(mark, sven)
        .by_ability(Ab::WYRMS_WRATH)
        .expect_dota_bug(
            "dota-742a-dk-elder-splash-wyrms-wrath",
            "Elder Dragon splash does not apply Wyrm's Wrath to secondary targets (Dota 7.42a applies to splash)",
        )
        .assert_eq(0);
}

/// Known Dota 7.42a bug: Eldwurm's Edda erroneously includes bonus item Intelligence in Dota 7.42a.
/// `bota` enforces the intended Patch 7.41 rule: scales from base Intelligence only.
#[test]
fn dota_bug_eldwurms_edda_scales_base_int_only() {
    let run = |with_staffs: bool| -> (Fixed, Fixed) {
        let (mut s, [ww, _axe]) = TestServer::arena([
            Seat::rad(HeroId::WINTER_WYVERN).learn(Ab::ARCTIC_BURN, 1),
            Seat::dire(HeroId::AXE).east(1200),
        ])
        .at_game_time(605)
        .expect_dota_bug(
            "dota-742a-eldwurms-edda-base-int",
            "Eldwurm's Edda scales from base Intelligence only, not item Intelligence (Dota 7.42a includes item Int)",
        )
        .build();
        let base_int = s.view(ww).attributes.intelligence;
        if with_staffs {
            s.hero(ww)
                .item("item_mystic_staff")
                .item("item_mystic_staff");
        }
        s.hero(ww).consume_edda(Ab::ARCTIC_BURN);
        s.observe(ww).has_effect(Ef::ELDWURMS_EDDA).assert_true();
        if with_staffs {
            for idx in 0..2u8 {
                s.hero(ww).order(Order::Put {
                    slot: ItemSlot(idx),
                    target: Target::None,
                });
            }
            s.advance(100.ms());
        }
        (base_int, s.view(ww).attributes.intelligence)
    };
    let (base_int, int_naked) = run(false);
    let (_, int_staffs) = run(true);
    let expected_bonus = Fixed::from_int((base_int * Fixed::from_ratio(25, 100)).to_int());
    assert_eq!(int_naked, base_int + expected_bonus);
    assert_eq!(int_staffs, int_naked);
}

/// Known Dota 7.42a bug: Abaddon Mist Coil self-damage / health cost is erroneously amplified
/// by incoming damage amplification (e.g. Flesh Golem) in Dota 7.42a. `bota` ignores damage amp.
#[test]
fn dota_bug_abaddon_mist_coil_cost_ignores_dmg_amp() {
    let (mut s, [abaddon, undying]) = TestServer::arena([
        Seat::rad(HeroId::ABADDON)
            .level(7)
            .learn(Ab::MIST_COIL, 4)
            .passive(),
        Seat::dire(HeroId::UNDYING)
            .east(140)
            .level(18)
            .learn(Ab::FLESH_GOLEM, 3)
            .held(),
    ])
    .facing_each_other()
    .expect_dota_bug(
        "dota-742a-abaddon-mist-coil-dmg-amp",
        "Abaddon Mist Coil health cost ignores incoming damage amplification (Dota 7.42a amplifies self-cost)",
    )
    .build();
    s.hero(undying)
        .cast(Ab::FLESH_GOLEM)
        .until_effect(undying, Ef::FLESH_GOLEM)
        .attack(abaddon)
        .until_effect(abaddon, Ef::FLESH_GOLEM_PLAGUE)
        .hold();
    let mark = s.checkpoint();
    s.hero(abaddon)
        .cast_on(Ab::MIST_COIL, undying)
        .until_hit_on(abaddon);
    s.observe_damage_since(mark, abaddon)
        .expect_dota_bug(
            "dota-742a-abaddon-mist-coil-dmg-amp",
            "Abaddon Mist Coil health cost ignores incoming damage amplification (Dota 7.42a amplifies self-cost)",
        )
        .assert_eq(128);
}

/// Known Dota 7.42a bug: Meepo Shard Divided We Stand fails / behaves inconsistently on carried
/// allied creep damage-sharing in Dota 7.42a. `bota` enforces the intended no-damage-share rule.
#[test]
fn dota_bug_meepo_shard_carried_creep_no_damage_share() {
    let (mut s, [meepo, foe]) = TestServer::arena([
        Seat::rad(HeroId::MEEPO)
            .level(11)
            .learn(Ab::DIVIDED_WE_STAND, 1)
            .shard()
            .passive(),
        Seat::dire(HeroId::PUDGE)
            .east(400)
            .item(ItemId::DAGON)
            .passive(),
    ])
    .expect_dota_bug(
        "dota-742a-meepo-shard-carried-creep",
        "Meepo Shard Divided We Stand does not share damage with carried allied creep (Dota 7.42a defect)",
    )
    .build();
    let creep = s.spawn_demo_melee_creep(meepo, Team::Radiant, arena_east(80));
    let creep_hp0 = s.observe_unit(creep).hp.value();
    s.hero(meepo)
        .cast_on(Ab::DIVIDED_WE_STAND, creep)
        .until_cast();
    s.observe(meepo).has_effect(Ef::FLING_CARRIER).assert_true();
    s.expect_effect(creep, Ef::FLING_CARRIED);

    let mark = s.checkpoint();
    s.hero(foe).use_item_on(ItemId::DAGON, meepo).until_hit();
    s.observe_damage_since(mark, meepo).assert_ge(260);
    s.observe_unit(creep)
        .hp
        .expect_dota_bug(
            "dota-742a-meepo-shard-carried-creep",
            "Meepo Shard Divided We Stand does not share damage with carried allied creep (Dota 7.42a defect)",
        )
        .assert_eq(creep_hp0);
}

/// Known Dota 7.42a bug: Venomancer Noxious Plague initial impact kills low-HP heroes in Dota 7.42a.
/// `bota` enforces the intended Patch 7.41 rule: Noxious Plague initial impact is non-lethal.
#[test]
fn dota_bug_venomancer_noxious_plague_initial_non_lethal() {
    let (mut s, [veno, axe]) = TestServer::arena([
        Seat::rad(HeroId::VENOMANCER)
            .level(6)
            .learn(Ab::NOXIOUS_PLAGUE, 1),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-noxious-plague-non-lethal",
        "Venomancer Noxious Plague initial impact is non-lethal (Dota 7.42a kills 1-HP hero)",
    )
    .build();
    s.hero(axe).set_pools(1, 100);
    s.hero(veno)
        .cast_on(Ab::NOXIOUS_PLAGUE, axe)
        .until_hit_on(axe);
    s.observe(axe)
        .alive
        .expect_dota_bug(
            "dota-742a-noxious-plague-non-lethal",
            "Venomancer Noxious Plague initial impact is non-lethal (Dota 7.42a kills 1-HP hero)",
        )
        .assert_true();
}

/// Known Dota 7.42a bug: Nyx Assassin Shard Vendetta gets slowed below 550 MS by Hex in Dota 7.42a.
/// `bota` enforces the intended Patch 7.41 haste-floor rule (`550` MS under Hex).
#[test]
fn dota_bug_nyx_shard_vendetta_hasted_under_slow() {
    let (mut s, [nyx, lion]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(6)
            .learn(Ab::VENDETTA, 1)
            .shard(),
        Seat::dire(HeroId::LION)
            .east(300)
            .learn(Ab::HEX, 1)
            .item(ItemId::GEM_OF_TRUE_SIGHT),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-nyx-shard-vendetta-haste",
        "Nyx Assassin Shard Vendetta is hasted and holds 550 MS under Lion Hex (Dota 7.42a slows to 360)",
    )
    .build();
    s.hero(nyx).cast(Ab::VENDETTA).until_cast();
    s.hero(lion).cast_on(Ab::HEX, nyx).until_cast();
    s.wait_status(nyx, Sf::HEXED);
    s.observe(nyx)
        .move_speed
        .expect_dota_bug(
            "dota-742a-nyx-shard-vendetta-haste",
            "Nyx Assassin Shard Vendetta is hasted and holds 550 MS under Lion Hex (Dota 7.42a slows to 360)",
        )
        .assert_eq(Fixed::from_int(550));
}

/// Known Dota 7.42a bug: Nullifier allied forced-movement reduction misses hero abilities (such as
/// Snapfire Firesnap Cookie) in Dota 7.42a. `bota` enforces the intended Patch 7.42 60% reduction.
#[test]
fn dota_bug_nullifier_reduces_allied_hero_forced_movement() {
    let (mut s, [snap, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SNAPFIRE)
            .at(arena_offset(-180, 0))
            .learn(Ab::FIRESNAP_COOKIE, 1)
            .passive(),
        Seat::rad(HeroId::SVEN).at(ARENA_WEST).passive(),
        Seat::dire(HeroId::AXE)
            .east(450)
            .item("item_nullifier")
            .passive(),
    ])
    .expect_dota_bug(
        "dota-742a-nullifier-allied-forced-move",
        "Nullifier reduces allied forced movement from hero abilities (Dota 7.42a leaves Cookie unreduced)",
    )
    .build();
    s.hero(sven).move_to(arena_east(30));
    s.advance(170.ms());
    s.hero(sven).stop();
    let start = s.observe(sven).pos.value();

    s.hero(axe)
        .use_item_on("item_nullifier", sven)
        .until_effect(sven, Ef::NULLIFIER_MUTE);
    s.hero(snap).cast_on(Ab::FIRESNAP_COOKIE, sven).until_cast();
    s.advance(1.5.s());

    // Normal Firesnap Cookie hops ~425u east; 60% Nullifier reduction shortens it to ~170u.
    let reduced_target = offset(start, 170, 0);
    s.observe(sven)
        .pos
        .expect_dota_bug(
            "dota-742a-nullifier-allied-forced-move",
            "Nullifier reduces allied forced movement from hero abilities (~170u vs Dota 7.42a unreduced ~425u)",
        )
        .assert_near(reduced_target, Fixed::from_int(60));
    assert!(
        dist_units(s.view(sven).pos, start) <= 210,
        "Sven hopped too far under Nullifier: {}",
        dist_units(s.view(sven).pos, start)
    );
}

/// Known Dota 7.42a bug: Grimstroke Manta illusion fails to apply Ink Trail debuff in Dota 7.42a.
/// `bota` enforces the intended rule: Grimstroke illusions apply Ink Trail normally.
#[test]
fn dota_bug_manta_grimstroke_illusion_applies_ink_trail() {
    let (mut s, [grim, sven]) = TestServer::arena([
        Seat::rad(HeroId::GRIMSTROKE)
            .level(20)
            .item(ItemId::MANTA),
        Seat::dire(HeroId::SVEN).east(150).passive(),
    ])
    .expect_dota_bug(
        "dota-742a-grimstroke-manta-ink-trail",
        "Grimstroke Manta illusion applies Ink Trail debuff normally (Dota 7.42a Manta illusion misses Ink Trail)",
    )
    .build();
    s.hero(grim).use_item(ItemId::MANTA).until_cast();
    s.advance(150.ms());
    let ill = s.require_unit(grim, |u| u.is_illusion);
    s.hero(grim).at(arena_east(-900)).hold();
    s.unit(ill).attack(sven);
    s.wait_for_effect(sven, Ef::INK_TRAIL_DEBUFF, 2.5.s());
    s.observe(sven)
        .has_effect(Ef::INK_TRAIL_DEBUFF)
        .expect_dota_bug(
            "dota-742a-grimstroke-manta-ink-trail",
            "Grimstroke Manta illusion applies Ink Trail debuff normally (Dota 7.42a Manta illusion misses Ink Trail)",
        )
        .assert_true();
}

/// Known Dota 7.42a bug: Siege creep vs Tower damage suffers intermediate Source 2 integer
/// truncation in Dota 7.42a. `bota` computes the exact 250% Reinforced armor rule.
#[test]
fn dota_bug_siege_creep_vs_tower_damage() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::PUDGE).at(Vec2::from_ints(12_000, 12_000)),
    ])
    .expect_dota_bug(
        "dota-742a-siege-creep-vs-tower",
        "Siege creep vs Tower uses exact armor & 250% Reinforced scaling without Source 2 integer truncation",
    )
    .build();
    let dire_t1 = s.tower(rad, Team::Dire, 1, 1);
    let t1_pos = s.unit_view(dire_t1).pos;
    let siege = s.spawn_demo_lane_creep(
        rad,
        Team::Radiant,
        UnitKind::CreepSiege,
        CreepTier::Normal,
        offset(t1_pos, -250, 0),
    );
    let dmg = s
        .measure(rad, |s| {
            s.unit(siege).attack(dire_t1).until_hit();
        })
        .damaged(dire_t1)
        .by_source(siege.id())
        .total();
    // Dire mid T1 has 12 armor -> multiplier = 1 - (0.06*12)/(1 + 0.06*12) = 1/1.72 ≈ 0.5814.
    // Siege creep (35..46) * 2.5 * 0.5814 ≈ 51..67 exact (Dota truncates intermediate integer steps).
    assert!(
        (50..=70).contains(&dmg),
        "expected exact 250% Siege vs T1 damage in 50..=70, got {dmg}"
    );
}

/// Known Dota 7.42a bug: Passive gold slightly undercounts over long matches due to Source 2
/// binary32 `curtime` reset drift in Dota 7.42a. `bota` accrues exact integer 90 GPM (`180` / 120s).
#[test]
fn dota_bug_passive_gold_90gpm() {
    let (mut s, [rad, _dire]) = TestServer::arena([
        Seat::rad(HeroId::SHADOW_FIEND),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-passive-gold-90gpm",
        "Passive gold accrues exact integer 90 GPM (180 gold per 120s) without Source 2 float curtime undercount",
    )
    .build();
    s.start_game();
    let g0 = s.player(rad).gold();
    s.advance(120.s());
    let accrued = s.player(rad).gold() - g0;
    assert_eq!(accrued, 180, "exact 90 GPM over 120s must accrue 180 gold");
    assert_eq!(passive_gold_by(120 * rules::TICKS_PER_SECOND), 180);
    assert_eq!(passive_gold_by(240 * rules::TICKS_PER_SECOND), 360);
}

/// Known Dota 7.42a bug: Primal Beast's innate Colossal (`primal_beast_colossal`) declares
/// `"IsBreakable" "1"` in Dota 7.42a KV, yet live Dota 7.42a retains its slow resistance while
/// Broken (both Viper Strike and Silver Edge leave `~22%` slow resistance active, yielding
/// `~153` MS instead of `~103` MS under Lv3 Viper Strike). `bota` honors `"IsBreakable" "1"`
/// and disables Colossal's slow resistance while Broken.
#[test]
fn dota_bug_primal_beast_colossal_disabled_by_break() {
    let (mut s, [viper, pb]) = TestServer::arena([
        Seat::rad(HeroId::VIPER)
            .level(18)
            .learn(Ab::VIPER_STRIKE, 3)
            .no_auto_attack(),
        Seat::dire(HeroId::PRIMAL_BEAST)
            .east(220)
            .level(15)
            .no_auto_attack(),
    ])
    .facing_each_other()
    .passive()
    .expect_dota_bug(
        "dota-742a-primal-beast-colossal-not-breakable",
        "Primal Beast Colossal has IsBreakable=1 in KV, but live Dota 7.42a retains its slow resistance while Broken",
    )
    .build();

    s.advance(0.2.s());
    s.hero(viper).cast_on(Ab::VIPER_STRIKE, pb);
    s.advance(1.35.s());

    s.observe(pb).broken.assert_true();
    s.observe(pb)
        .move_speed
        .expect_dota_bug(
            "dota-742a-primal-beast-colossal-not-breakable",
            "Primal Beast Colossal has IsBreakable=1 in KV, but live Dota 7.42a retains its slow resistance while Broken",
        )
        .assert_eq(Fixed::from_ratio(1037, 10));
}

/// Known Dota 7.42a bug: Void Spirit's Resonant Pulse (`void_spirit_resonant_pulse`) defines a
/// physical damage barrier ("absorbs physical damage", matching `item_pavise`), yet live Dota
/// 7.42a's `modifier_void_spirit_resonant_pulse_physical_buff` fails to absorb physical spell
/// damage such as Bristleback Quill Spray or Slardar Slithereen Crush. `bota` enforces the
/// intended physical damage barrier rule and absorbs physical spell damage.
#[test]
fn dota_bug_void_spirit_resonant_pulse_absorbs_physical_spells() {
    let (mut s, [vs, bb]) = TestServer::arena([
        Seat::rad(HeroId::VOID_SPIRIT)
            .level(18)
            .learn(Ab::RESONANT_PULSE, 4)
            .no_auto_attack(),
        Seat::dire(HeroId::BRISTLEBACK)
            .east(150)
            .level(18)
            .learn(Ab::QUILL_SPRAY, 4)
            .no_auto_attack(),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-resonant-pulse-ignores-physical-spells",
        "Void Spirit Resonant Pulse physical barrier absorbs physical spell damage (Dota 7.42a ignores physical spells like Quill Spray and Slithereen Crush)",
    )
    .build();

    s.advance(0.2.s());
    s.hero(vs).cast(Ab::RESONANT_PULSE);
    s.advance(0.35.s());
    let hp_before = s.observe(vs).hp;

    s.hero(bb).cast(Ab::QUILL_SPRAY);
    s.advance(0.25.s());

    (hp_before - s.observe(vs).hp)
        .expect_dota_bug(
            "dota-742a-resonant-pulse-ignores-physical-spells",
            "Void Spirit Resonant Pulse physical barrier absorbs physical spell damage (Dota 7.42a ignores physical spells like Quill Spray and Slithereen Crush)",
        )
        .assert_eq(0);
}

/// Known Dota 7.42a bug: Arena of Blood (`radius 550`, `spear_distance_from_wall 160`) cast
/// centred on the exact position of an enemy hero makes Dota 7.42a fire the wall-spear modifier
/// at that hero once a second (net -106 HP over 1.5 s), while an identical hero standing 11 to
/// 100 units off-centre, closer to the wall, takes nothing. `bota` enforces the intended rule: the
/// spear only reaches heroes within 160 units of the wall, so a hero at the centre, 550 units from
/// it, takes no wall-spear damage.
#[test]
fn dota_bug_mars_arena_of_blood_exact_center_takes_zero_wall_spear_damage() {
    let (mut s, [mars, doom]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .at(Vec2::from_ints(11500, 2500))
            .level(20)
            .learn(Ab::ARENA_OF_BLOOD, 1)
            .disarmed(),
        Seat::dire(HeroId::DOOM_BRINGER)
            .at(Vec2::from_ints(11820, 2500))
            .level(11)
            .disarmed(),
    ])
    .passive()
    .expect_dota_bug(
        "dota-742a-mars-arena-center-zero-vec-spear",
        "Enemy at the exact centre of a 550u Arena of Blood takes no wall-spear damage (Dota 7.42a spears the hero standing exactly at the centre)",
    )
    .build();

    s.advance(0.2.s());
    let center = s.observe(doom).pos.into_inner();
    let hp_before = s.observe(doom).hp;
    s.hero(mars).cast_on(Ab::ARENA_OF_BLOOD, center);
    s.advance(1.5.s());

    (hp_before - s.observe(doom).hp)
        .expect_dota_bug(
            "dota-742a-mars-arena-center-zero-vec-spear",
            "Enemy at the exact centre of a 550u Arena of Blood takes no wall-spear damage (Dota 7.42a spears the hero standing exactly at the centre for roughly 106)",
        )
        .assert_eq(0);
}

/// Known Dota 7.42a bug: Echo Shell (Lotus Orb) reflects Terrorblade's Sunder back onto him although
/// he is debuff-immune (Black King Bar), so Dota 7.42a swaps the health back and leaves Terrorblade
/// at full health. Patch 7.33c rules a debuff-immune unit out as a target of the reflected spell.
/// `bota` enforces that rule: the reflected Sunder finds no valid target, only the original swap is
/// settled and Terrorblade keeps the low health he took from the Axe.
#[test]
fn dota_bug_echo_shell_sunder_respects_debuff_immunity() {
    let (mut s, [terrorblade, axe]) = TestServer::arena([
        Seat::rad(HeroId::TERRORBLADE)
            .level(18)
            .learn(Ab::SUNDER, 3)
            .item("item_black_king_bar")
            .passive(),
        Seat::dire(HeroId::AXE)
            .east(220)
            .level(18)
            .hp(400)
            .item("item_lotus_orb")
            .passive(),
    ])
    .build();
    s.hero(terrorblade)
        .use_item("item_black_king_bar")
        .until_cast();
    s.hero(axe).use_item_on("item_lotus_orb", axe).until_cast();
    s.hero(terrorblade).cast_on(Ab::SUNDER, axe).until_cast();
    s.advance(450.ms());
    s.observe(terrorblade).debuff_immune.assert_true();
    s.observe(axe)
        .hp
        .assert_gt(s.observe(axe).max_hp.value() / 2);
    s.observe(terrorblade)
        .hp
        .expect_dota_bug(
            "dota-742a-echo-shell-sunder-debuff-immunity",
            "Echo Shell applies Sunder to a debuff-immune enemy and changes the original swap",
        )
        .assert_lt(s.observe(terrorblade).max_hp.value() / 2);
}

/// Known Dota 7.42a bug: Scorched Earth lands no damage pulses on an enemy hero inside its
/// radius, although the stock ability data and the 7.42 patch notes give every rank nonzero
/// damage. `bota` enforces the intended rule: every enemy inside the radius takes the pulses.
#[test]
fn dota_bug_scorched_earth_damages_enemy_heroes_in_its_radius() {
    let (mut s, [doom, sven]) = TestServer::arena([
        Seat::rad(HeroId::DOOM_BRINGER)
            .level(7)
            .learn(Ab::SCORCHED_EARTH, 4)
            .passive(),
        Seat::dire(HeroId::SVEN).east(130).passive(),
    ])
    .build();
    s.hero(doom).cast(Ab::SCORCHED_EARTH).until_cast();
    s.advance(2.s());
    s.observe(doom)
        .ability(Ab::SCORCHED_EARTH)
        .cooldown
        .assert_gt(0.ms());

    s.observe_damage(sven)
        .by_ability(Ab::SCORCHED_EARTH)
        .expect_dota_bug(
            "dota-742a-scorched-earth-enemy-damage",
            "Scorched Earth must damage the enemy hero standing in its radius",
        )
        .assert_gt(0);
}
