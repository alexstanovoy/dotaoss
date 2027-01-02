//! Comprehensive protocol-only causal E2E tests for Chen (`npc_dota_hero_chen`).
//!
//! Verified against live Dota 7.42a (`build 7029`).

use dotaoss_core::{NeutralAbility, NeutralKind};
use dotaoss_proto::{
    AbilityId as Ab, CreepTier, DamageKind, EffectId as Ef, Fixed, HeroId as Hero, ItemId as Item,
    ItemSlot, StatusFlags as Sf, TalentSlot, Team, UnitKind,
};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{
    ARENA_WEST, DurationExt, Interval, Seat, SeatHandle, TestServer, UnitHandle, arena_east,
    arena_offset, offset,
};

use dotaoss_proto::UnitTemplateId;
use dotaoss_scenarios::helpers::{arena_facing, arena_passive, fx};

fn me() -> Seat {
    Seat::rad(Hero::CHEN)
}

fn lina_at(dx: i32) -> Seat {
    Seat::dire(Hero::LINA).east(dx)
}

fn pudge_at(dx: i32) -> Seat {
    Seat::dire(Hero::PUDGE).east(dx)
}

fn duel(rad: Seat, dire: Seat) -> (TestServer, [SeatHandle; 2]) {
    arena_passive([rad, dire])
}

/// Persuades `target` causally (waiting 1 tick after spawn so Dota accepts the target order).
fn persuade(s: &mut TestServer, chen: SeatHandle, target: UnitHandle) {
    s.advance(100.ms());
    s.hero(chen)
        .refresh_hero(true, true)
        .cast_on(Ab::HOLY_PERSUASION, target)
        .until_cast();
    s.advance(100.ms());
    s.unit(target).hold();
}

/// Kills a creep cleanly without calling `unit_view` (oracle-clean, zero raw reads).
fn execute_unit(s: &mut TestServer, killer: SeatHandle, target: UnitHandle) {
    s.hero(killer).hit(target, 10_000, DamageKind::Pure);
    s.wait_for_death(target, 2.s());
}

// =============================================================================
// 1. Base Stats, Level Growth (L1-L30), Innate (Zealot), Anoint & Martyrdom
// =============================================================================

/// Build 7029 `npc_dota_hero_chen`:
/// Primary: Intelligence. Base: STR 23 (+2.2), AGI 15 (+2.1), INT 19 (+3.2),
/// Armor -1 + AGI/6, Base HP 200 (20/STR), Base Mana 75 (12/INT),
/// Dmg 29..39 + INT (avg 34 + INT), MS 305.
/// Verifies L1, L2, L5, L10, L15, L20, L25, L30 (non-whole-multiple gain levels) and all 5 slots.
#[test]
fn chen_base_stats_level_1_and_per_level_growth() {
    let (mut s, [c, _foe]) = duel(me(), lina_at(600));

    // L1: STR 23 (660 HP), AGI 15 (armor -1 + 15/6 = 1.5), INT 19 (303 mana, avg dmg 53), MS 305.
    s.observe(c).max_hp.assert_eq(660);
    s.observe(c).max_mana.assert_eq(303);
    s.observe(c)
        .armor
        .assert_ratio(3, 2, "L1 Chen armor -1 + 15/6");
    s.observe(c).move_speed.assert_eq(fx(305));
    s.observe(c).attack_damage.assert_eq(53);
    s.observe(c).ability(Ab::ZEALOT).level.assert_eq(1);
    s.observe(c).ability(Ab::PENITENCE).level.assert_eq(0);
    s.observe(c).ability(Ab::HOLY_PERSUASION).level.assert_eq(0);
    s.observe(c).ability(Ab::DIVINE_FAVOR).level.assert_eq(0);
    s.observe(c).ability(Ab::HAND_OF_GOD).level.assert_eq(0);

    // Dota is wrong at L21: its float32 sum of the 3.2 INT gain ends just under 83 and loses the
    // point (live 116). The exact decimal is whole: 34 + 83 = 117.
    let checkpoints: [(u8, i32, i32, i32, i32, i32); 10] = [
        (2, 700, 339, 56, 37, 20),
        (5, 820, 447, 65, 29, 10),
        (6, 880, 495, 69, 13, 4),
        (10, 1040, 639, 81, 93, 20),
        (11, 1100, 687, 85, 5, 1),
        (15, 1260, 831, 97, 32, 5),
        (20, 1480, 1023, 113, 163, 20),
        (21, 1540, 1071, 117, 17, 2),
        (25, 1700, 1215, 129, 99, 10),
        (30, 1920, 1407, 145, 233, 20),
    ];
    for (lvl, hp, mana, dmg, armor_num, armor_den) in checkpoints {
        s.hero(c).level(lvl);
        s.advance(100.ms());
        s.observe(c).max_hp.assert_eq(hp);
        s.observe(c).max_mana.assert_eq(mana);
        s.observe(c).attack_damage.assert_eq(dmg);
        s.observe(c).armor.assert_in(Interval::data(
            &format!("L{lvl} Chen armor {armor_num}/{armor_den} Q16.16 rounding"),
            Fixed::from_ratio(armor_num * 1000 - 1, armor_den * 1000)
                ..=Fixed::from_ratio(armor_num * 1000 + 1, armor_den * 1000),
        ));
    }
}

/// Anointed Zealot slot isolation, transfer, refusal while alive, and resummon:
/// - Anointing a convert moves it into the dedicated Zealot slot (outside Holy Persuasion `max_units`).
/// - Casting `chen_zealot` is refused while Anointed Zealot lives.
/// - Transferring Anoint grants Martyrdom + Anointed damage to the new Zealot and puts the old one
///   back into the regular Holy Persuasion cap.
/// - Killing the Anointed Zealot lets `chen_zealot` raise a new Anointed Kobold (450 HP at L1)
///   without evicting existing regular converts, putting `chen_zealot` on `60 - lvl` CD.
#[test]
fn chen_anointed_zealot_slot_isolation_transfer_and_resummon() {
    let (mut s, [c, foe]) = duel(me().learn(Ab::HOLY_PERSUASION, 1), pudge_at(1400));

    let k1 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(180));
    let k2 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(180, 120));
    persuade(&mut s, c, k1);
    s.unit(k1).cast(Ab::ANOINT);
    s.advance(0.15.s());
    s.observe(k1).ability(Ab::MARTYRDOM).level.assert_eq(1);
    s.observe(c).ability(Ab::ZEALOT).cooldown.assert_eq(0.s());

    // Zealot cast is refused while Anointed Zealot lives.
    s.hero(c).try_cast(Ab::ZEALOT).allow_rejected();
    s.advance(0.4.s());
    s.observe(c).ability(Ab::ZEALOT).cooldown.assert_eq(0.s());

    // Dedicated Zealot slot is outside Holy Persuasion R1 cap (1): k2 & k3 evict each other, keeping k1.
    persuade(&mut s, c, k2);
    s.observe(k1).alive.assert_true();
    s.observe(k2).alive.assert_true();

    let k3 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(180, -120));
    persuade(&mut s, c, k3);
    s.observe(k1).alive.assert_true();
    s.observe(k2).alive.assert_false();
    s.observe(k3).alive.assert_true();

    // Transfer Anoint to k3 -> k3 gains Martyrdom, k1 returns to regular convert slot and is evicted by k4.
    s.unit(k3).cast(Ab::ANOINT);
    s.advance(0.15.s());
    s.observe(k3).ability(Ab::MARTYRDOM).level.assert_eq(1);
    s.observe(k1).ability(Ab::ANOINT).level.assert_eq(1);

    // Use a Ghost as k4 so the subsequently raised Anointed Kobold is Chen's only Kobold.
    let k4 = s.spawn_demo_neutral_at(c, NeutralKind::Ghost, arena_east(260));
    persuade(&mut s, c, k4);
    s.observe(k1).alive.assert_false();
    s.observe(k3).alive.assert_true();
    s.observe(k4).alive.assert_true();

    // Kill k3, then cast Zealot: raises a new Anointed Kobold (450 HP at L1) without evicting k4; CD = 59s.
    execute_unit(&mut s, foe, k3);
    s.observe(c).ability(Ab::ZEALOT).cooldown.assert_eq(0.s());
    s.hero(c).cast(Ab::ZEALOT).until_cast();
    let raised = s.summoned(c, Ab::ZEALOT, "npc_dota_neutral_kobold", 0);
    s.observe(k4).alive.assert_true();
    s.observe(raised).alive.assert_true();
    s.observe(raised).max_hp.assert_eq(450);
    s.observe(raised).ability(Ab::MARTYRDOM).level.assert_eq(1);
    s.observe(c)
        .ability(Ab::ZEALOT)
        .cooldown
        .assert_in(Interval::data(
            "L1 Zealot CD 60 - 1 = 59s",
            57.5.s()..=59.2.s(),
        ));
}

/// Zealot level scaling on regular converts, L15R/L20L talents, Break check, and Octarine 20% CDR:
/// - Regular convert: `health_min = 400 + 50*lvl` (+1300 with L20L), `movement_speed_bonus = 5 + 2*lvl`,
///   `damage_bonus = 5 + 2*lvl%` (+12% with L15R).
/// - `AbilityCooldown = 60 - lvl`, reduced by Octarine Core (20% CDR).
#[test]
fn chen_zealot_convert_scaling_talents_cdr_and_break() {
    let (mut s, [c, foe]) = duel(me().level(10).learn(Ab::HOLY_PERSUASION, 2), pudge_at(1400));
    // Kobold base stats: HP 280, MS 290, damage 18..19 (avg 18).
    let k1 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(200));
    let k2 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(200, 120));
    persuade(&mut s, c, k1);
    persuade(&mut s, c, k2);

    // L10 convert: health_min = 900; MS = 290 + 25 = 315; dmg_bonus = +25% (18 -> 22).
    s.observe(k1).max_hp.assert_eq(900);
    s.observe(k1).move_speed.assert_eq(fx(315));
    s.observe(k1).attack_damage.assert_eq(22);
    s.observe(k2).attack_damage.assert_eq(22);

    // L10L (`special_bonus_unique_chen_zealot`): +25% Anointed HP (900 -> 1125) on Anointed k1 only.
    s.unit(k1).cast(Ab::ANOINT);
    s.advance(0.15.s());
    s.hero(c).talent(TalentSlot::of::<0>());
    s.advance(0.2.s());
    s.observe(k1).max_hp.assert_eq(1125);
    s.observe(k2).max_hp.assert_eq(900);

    // Level to 20 + L15R (+12% -> +57% damage_bonus) + L20L (+1300 health_min -> 2700):
    // k2 (regular): max_hp = 2700, MS = 290 + 45 = 335, dmg = 18 * 1.57 = 28.
    s.hero(c)
        .level(20)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>());
    s.advance(0.2.s());
    s.observe(k2).max_hp.assert_eq(2700);
    s.observe(k2).move_speed.assert_eq(fx(335));
    s.observe(k2).attack_damage.assert_eq(28);

    // Break on Chen does NOT strip existing convert Zealot bonuses.
    s.break_passives(c, 2.s());
    s.advance(0.2.s());
    s.observe(c).broken.assert_true();
    s.observe(k2).move_speed.assert_eq(fx(335));

    // Kill k1 and resummon at L20 with Octarine Core (20% CDR): base CD = 60 - 20 = 40s -> 32s.
    execute_unit(&mut s, foe, k1);
    s.hero(c).item(Item::OCTARINE_CORE);
    s.advance(0.1.s());
    s.hero(c).cast(Ab::ZEALOT).until_cast();
    s.observe(c)
        .ability(Ab::ZEALOT)
        .cooldown
        .assert_in(Interval::data(
            "L20 Zealot CD 40s * 0.80 Octarine = 32s",
            31.0.s()..=32.2.s(),
        ));
}

/// Anointed Zealot's `+2*lvl` flat damage (and L10L +25%) is BASE damage
/// amplified by Zealot's `% damage_bonus`:
/// - L10 Anointed Kobold (base 18, +20 flat, +25% bonus): `(18 + 20) * 1.25 = 47`.
/// - L10 + L10L (+25% flat -> +25): `(18 + 25) * 1.25 = 53`.
/// - L20 + L10L + L15R (+57% bonus, +50 flat) + L20L (+1300 health_min): dmg `(18 + 50) * 1.57 = 106`.
///
/// L10L's +25% health holds after L20L too: `2700 * 1.25 = 3375`.
#[test]
fn chen_zealot_anointed_base_damage_amp_and_l20l_hp_stacking() {
    let (mut s, [c, _foe]) = duel(me().level(10).learn(Ab::HOLY_PERSUASION, 2), pudge_at(1400));
    let k1 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(200));
    let k2 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(200, 120));
    persuade(&mut s, c, k1);
    persuade(&mut s, c, k2);

    // Control: regular L10 converts have 900 HP and 22 damage.
    s.observe(k1).max_hp.assert_eq(900);
    s.observe(k1).attack_damage.assert_eq(22);
    s.observe(k2).attack_damage.assert_eq(22);

    // Anoint k1: (18 + 20) * 1.25 = 47.
    s.unit(k1).cast(Ab::ANOINT);
    s.advance(0.2.s());
    s.observe(k1).attack_damage.assert_eq(47);
    s.observe(k2).attack_damage.assert_eq(22);

    // L10L (+25% Anointed damage & +25% bonus HP): live gives 1125 HP and (18 + 25) * 1.25 = 53 dmg.
    s.hero(c).talent(TalentSlot::of::<0>());
    s.advance(0.2.s());
    s.observe(k1).max_hp.assert_eq(1125);
    s.observe(k1).attack_damage.assert_eq(53);

    // L20 + L15R (+57%) + L20L (+1300 health_min): live gives k1 dmg = 106.
    s.hero(c)
        .level(20)
        .talent(TalentSlot::of::<3>())
        .talent(TalentSlot::of::<4>());
    s.advance(0.2.s());
    s.observe(k2).max_hp.assert_eq(2700);
    s.observe(k2).attack_damage.assert_eq(28);
    s.observe(k1).max_hp.assert_eq(3375);
    s.observe(k1).attack_damage.assert_eq(106);
}

/// The level 10 talent raises the health of a creep that is Anointed after it was learned too.
#[test]
fn anointed_health_talent_holds_for_a_later_zealot() {
    let (mut s, [c, _foe]) = duel(me().level(10).learn(Ab::HOLY_PERSUASION, 2), pudge_at(1400));
    let creep = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(200));
    persuade(&mut s, c, creep);
    s.hero(c).talent(TalentSlot::of::<0>());
    s.advance(0.2.s());
    s.observe(creep).max_hp.assert_eq(900);

    s.unit(creep).cast(Ab::ANOINT);
    s.advance(0.2.s());
    s.observe(creep).max_hp.assert_eq(1125);
}

/// Anointing a Super Melee enemy lane creep and letting it die allows Zealot to raise a Super Melee creep.
#[test]
fn chen_zealot_raises_fallen_lane_creep_with_tier() {
    let (mut s, [c, foe]) = duel(me().level(12).learn(Ab::HOLY_PERSUASION, 4), pudge_at(1400));
    let creep = s.spawn_demo_lane_creep(
        c,
        Team::Dire,
        UnitKind::CreepMelee,
        CreepTier::Super,
        arena_east(200),
    );
    persuade(&mut s, c, creep);
    s.unit(creep).cast(Ab::ANOINT);
    s.advance(0.15.s());
    s.observe(creep).ability(Ab::MARTYRDOM).level.assert_eq(1);
    execute_unit(&mut s, foe, creep);

    s.hero(c).cast(Ab::ZEALOT).until_cast();
    let raised = s.summoned(c, Ab::ZEALOT, "npc_dota_creep_badguys_melee_upgraded", 0);
    s.observe(raised).alive.assert_true();
    s.observe(raised).ability(Ab::MARTYRDOM).level.assert_eq(1);
    // L12 health_min = 400 + 600 = 1000.
    s.observe(raised).max_hp.assert_eq(1000);
}

/// Anointed Zealot is a creep-hero (immune to Devour, Midas, HotD, Enchant, Death Pact);
/// transferring Anoint to another convert strips immunity from the old one and grants it to the new one.
#[test]
fn chen_anointed_zealot_is_immune_to_creep_instakills_and_transfers_immunity() {
    let (mut s, [c, doom, ench, clinkz]) = TestServer::arena([
        me().level(7).learn(Ab::HOLY_PERSUASION, 4).passive(),
        Seat::dire(Hero::DOOM_BRINGER)
            .east(320)
            .level(7)
            .learn(Ab::DEVOUR, 4)
            .item(Item::HAND_OF_MIDAS)
            .item(Item::HELM_OF_THE_DOMINATOR)
            .passive(),
        Seat::dire(Hero::ENCHANTRESS)
            .at(arena_offset(320, 140))
            .level(7)
            .learn(Ab::ENCHANT, 4)
            .passive(),
        Seat::dire(Hero::CLINKZ)
            .at(arena_offset(320, -140))
            .level(7)
            .learn(Ab::DEATH_PACT, 4)
            .passive(),
    ])
    .build();

    let c1 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(160));
    let c2 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_offset(160, 120));
    persuade(&mut s, c, c1);
    persuade(&mut s, c, c2);
    s.unit(c1).cast(Ab::ANOINT);
    s.advance(0.15.s());
    s.observe(c1).ability(Ab::MARTYRDOM).level.assert_eq(1);

    s.hero(doom).try_cast_on(Ab::DEVOUR, c1).allow_rejected();
    s.advance(0.35.s());
    s.observe(c1).alive.assert_true();
    s.observe(doom)
        .ability(Ab::DEVOUR)
        .cooldown
        .assert_eq(0.s());

    s.hero(doom)
        .try_use_item_on(Item::HAND_OF_MIDAS, c1)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(c1).alive.assert_true();

    s.hero(doom)
        .try_use_item_on(Item::HELM_OF_THE_DOMINATOR, c1)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(c1).alive.assert_true();
    s.observe(doom)
        .item(Item::HELM_OF_THE_DOMINATOR)
        .cooldown
        .assert_eq(0.s());

    s.hero(ench).try_cast_on(Ab::ENCHANT, c1).allow_rejected();
    s.advance(0.35.s());
    s.observe(c1).has_effect(Ef::ENCHANT_SLOW).assert_false();
    s.observe(ench)
        .ability(Ab::ENCHANT)
        .cooldown
        .assert_eq(0.s());

    s.hero(clinkz)
        .try_cast_on(Ab::DEATH_PACT, c1)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(c1).alive.assert_true();
    s.observe(clinkz)
        .ability(Ab::DEATH_PACT)
        .cooldown
        .assert_eq(0.s());

    // Transfer Anoint to c2 -> c1 becomes devourable, c2 becomes immune.
    s.unit(c2).cast(Ab::ANOINT);
    s.advance(0.15.s());
    s.observe(c2).ability(Ab::MARTYRDOM).level.assert_eq(1);

    s.hero(doom).cast_on(Ab::DEVOUR, c1).until_cast();
    s.wait_death(c1);
    s.observe(c1).alive.assert_false();
    s.observe(doom)
        .ability(Ab::DEVOUR)
        .cooldown
        .assert_in(Interval::data("Devour R1 as it lands", 65.9.s()..=66.s()));

    s.hero(clinkz)
        .try_cast_on(Ab::DEATH_PACT, c2)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(c2).alive.assert_true();
    s.observe(clinkz)
        .ability(Ab::DEATH_PACT)
        .cooldown
        .assert_eq(0.s());
}

/// Martyrdom enemy projectile:
/// - Kills Anointed Zealot immediately on cast without triggering Zealot cooldown or enemy XP.
/// - Deals `25 + 20% current HP` Magical damage amplified by Zealot spell amp (`5 + 2*lvl%`).
/// - Scales down when Zealot is damaged (current HP, not max HP), and mitigated by Cloak MR.
#[test]
fn chen_martyrdom_enemy_damage_current_hp_spell_amp_no_xp_and_cloak() {
    let (mut s, [c, foe]) = duel(
        me().level(7).learn(Ab::HOLY_PERSUASION, 4),
        Seat::dire(Hero::DOOM_BRINGER).east(1400).level(7),
    );

    let c1 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(120));
    persuade(&mut s, c, c1);
    s.unit(c1).cast(Ab::ANOINT);
    s.advance(0.15.s());
    s.observe(c1).max_hp.assert_eq(750);
    s.hero(foe).at(arena_east(420));
    s.advance(100.ms());

    // Full HP (750): raw = 25 + 150 = 175; * 1.19 (L7 Zealot spell amp) = 208.25;
    // Doom L7 MR (~27.52%) -> ~151 dmg. Zero enemy XP, zero Zealot CD.
    let xp0 = s.observe(foe).xp;
    let m1 = s.checkpoint();
    s.unit(c1).cast_on(Ab::MARTYRDOM, foe);
    s.wait_death(c1);
    s.observe(c1).alive.assert_false();
    s.observe(c).ability(Ab::ZEALOT).cooldown.assert_eq(0.s());
    s.advance(0.6.s());
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::MARTYRDOM)
        .assert_in(Interval::data("Martyrdom L7 full HP vs Doom L7", 148..=155));
    (s.observe(foe).xp - xp0).assert_eq(0);

    // Half HP (300/750): raw = 25 + 60 = 85; * 1.19 = 101.15; vs Doom L7 MR -> ~73 dmg.
    s.hero(c).cast(Ab::ZEALOT).until_cast();
    let c2 = s.summoned(c, Ab::ZEALOT, "npc_dota_neutral_centaur_khan", 0);
    s.unit(c2).at(arena_east(120)).hold();
    s.set_unit_hp(c2, 300);
    s.advance(0.1.s());
    let m2 = s.checkpoint();
    s.unit(c2).cast_on(Ab::MARTYRDOM, foe);
    s.wait_death(c2);
    s.advance(0.6.s());
    s.observe_damage_since(m2, foe)
        .by_ability(Ab::MARTYRDOM)
        .assert_in(Interval::data(
            "Martyrdom L7 damaged (300 HP) vs Doom L7",
            70..=78,
        ));

    // Full HP vs Cloak (+20% MR): ~121 dmg.
    s.hero(foe).item(Item::CLOAK);
    s.hero(c)
        .refresh_hero(true, true)
        .cast(Ab::ZEALOT)
        .until_cast();
    let c3 = s.summoned(c, Ab::ZEALOT, "npc_dota_neutral_centaur_khan", 0);
    s.unit(c3).at(arena_east(120)).hold();
    let m3 = s.checkpoint();
    s.unit(c3).cast_on(Ab::MARTYRDOM, foe);
    s.wait_death(c3);
    s.advance(0.6.s());
    s.observe_damage_since(m3, foe)
        .by_ability(Ab::MARTYRDOM)
        .assert_in(Interval::data(
            "Martyrdom L7 full HP vs Doom L7 + Cloak",
            118..=126,
        ));
}

/// Live Dota 7029: casting `chen_martyrdom` grants 1 Magic Wand charge to a nearby enemy hero.
/// The Zealot dies of the cast, which is judged from where it stood.
#[test]
fn chen_martyrdom_procs_enemy_magic_wand() {
    let (mut s, [c, foe]) = duel(
        me().level(7).learn(Ab::HOLY_PERSUASION, 4),
        Seat::dire(Hero::DOOM_BRINGER).east(1400).level(7),
    );
    let c1 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(120));
    persuade(&mut s, c, c1);
    s.unit(c1).cast(Ab::ANOINT);
    s.advance(0.15.s());

    // Control (passes in both engines): fresh Magic Wand starts at 0 charges after persuade/anoint.
    s.hero(foe).at(arena_east(420)).item(Item::MAGIC_WAND);
    s.advance(100.ms());
    s.observe(foe).item(Item::MAGIC_WAND).charges.assert_eq(0);

    // Martyrdom cast within 1200u grants 1 Magic Wand charge in live Dota 7029.
    s.unit(c1).cast_on(Ab::MARTYRDOM, foe);
    s.wait_death(c1);
    s.advance(0.6.s());
    s.observe(foe).item(Item::MAGIC_WAND).charges.assert_eq(1);
}

/// Martyrdom interactions:
/// - Allied hero heal = 50% of raw (no spell amp), amplified by Divine Favor.
/// - Linken's Sphere blocks enemy projectile on impact (Zealot still dies).
/// - BKB: pierces debuff immunity and deals MR-mitigated magical damage.
/// - Blink Dagger disjoints enemy projectile mid-flight.
#[test]
fn chen_martyrdom_ally_heal_divine_favor_linkens_bkb_and_disjoint() {
    let (mut s, [c, ally, foe]) = TestServer::arena([
        me().level(7)
            .learn(Ab::HOLY_PERSUASION, 4)
            .learn(Ab::DIVINE_FAVOR, 4)
            .passive(),
        Seat::rad(Hero::AXE).east(220).hp(200).passive(),
        Seat::dire(Hero::DOOM_BRINGER)
            .east(420)
            .level(7)
            .item("item_blink")
            .passive(),
    ])
    .build();

    let c1 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(120));
    persuade(&mut s, c, c1);
    s.unit(c1).cast(Ab::ANOINT);
    s.advance(0.15.s());

    // 1. Allied heal with Divine Favor R4 (+20% heal amp): 87.5 * 1.20 = 105 + regen.
    s.hero(c).cast_on(Ab::DIVINE_FAVOR, ally).until_cast();
    let hp_before = s.observe(ally).hp;
    s.unit(c1).cast_on(Ab::MARTYRDOM, ally);
    s.wait_death(c1);
    s.advance(0.45.s());
    (s.observe(ally).hp - hp_before).assert_in(Interval::data(
        "Martyrdom 87.5 heal * 1.20 Divine Favor + ~0.8s regen",
        104..=118,
    ));

    // 2. Blink Dagger disjoints enemy Martyrdom mid-flight (0 damage).
    s.hero(c)
        .refresh_hero(true, true)
        .cast(Ab::ZEALOT)
        .until_cast();
    let c2 = s.summoned(c, Ab::ZEALOT, "npc_dota_neutral_centaur_khan", 0);
    s.unit(c2).at(arena_east(120)).hold();
    let m_disjoint = s.checkpoint();
    s.unit(c2).cast_on(Ab::MARTYRDOM, foe);
    s.wait_death(c2);
    s.hero(foe)
        .use_item_on("item_blink", arena_east(1200))
        .until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m_disjoint, foe)
        .by_ability(Ab::MARTYRDOM)
        .assert_eq(0);

    // 3. Linken's Sphere blocks Martyrdom on impact.
    s.hero(foe).at(arena_east(420)).item(Item::LINKENS_SPHERE);
    s.hero(c)
        .refresh_hero(true, true)
        .cast(Ab::ZEALOT)
        .until_cast();
    let c3 = s.summoned(c, Ab::ZEALOT, "npc_dota_neutral_centaur_khan", 0);
    s.unit(c3).at(arena_east(120)).hold();
    let m_linkens = s.checkpoint();
    s.unit(c3).cast_on(Ab::MARTYRDOM, foe);
    s.wait_death(c3);
    s.advance(0.6.s());
    s.observe(foe)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("14 s from the block", 13.6.s()..=13.8.s()));
    s.observe_damage_since(m_linkens, foe)
        .by_ability(Ab::MARTYRDOM)
        .assert_eq(0);

    // 4. BKB: Martyrdom pierces debuff immunity (targetable) and is mitigated by BKB 60% MR.
    s.hero(foe)
        .item("item_black_king_bar")
        .use_item("item_black_king_bar");
    s.wait_status(foe, Sf::DEBUFF_IMMUNE);
    s.hero(c)
        .refresh_hero(true, true)
        .cast(Ab::ZEALOT)
        .until_cast();
    let c4 = s.summoned(c, Ab::ZEALOT, "npc_dota_neutral_centaur_khan", 0);
    s.unit(c4).at(arena_east(120)).hold();
    let m_bkb = s.checkpoint();
    s.unit(c4).cast_on(Ab::MARTYRDOM, foe);
    s.wait_death(c4);
    s.advance(0.6.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::MARTYRDOM)
        .assert_in(Interval::data(
            "Martyrdom L7 vs BKB Doom (+60% MR)",
            52..=64,
        ));
}

// =============================================================================
// 2. Penitence (Q)
// =============================================================================

/// Penitence rank sweep (ranks 1..4):
/// - Mana: 80 / 90 / 100 / 110; CD: 20 / 17 / 14 / 11s; cast range 800.
/// - Pure damage: 60 / 120 / 180 / 240; slow: -12% / -18% / -24% / -30%; duration: 5 / 6 / 7 / 8s.
/// - Timeline: 0 damage mid-flight (1400 speed over 700u = 0.5s), lands Pure + slow, expires cleanly.
#[test]
fn chen_penitence_rank_sweep_mana_cd_damage_slow_duration_and_flight() {
    let cases: [(u8, i32, u64, i32, i32, u64); 4] = [
        (1, 80, 20, 60, 88, 5),
        (2, 90, 17, 120, 82, 6),
        (3, 100, 14, 180, 76, 7),
        (4, 110, 11, 240, 70, 8),
    ];
    let (mut s, [c, foe]) = duel(me().level(7), lina_at(700));
    let max_mana = 531;

    for (rank, mana, cd_s, dmg, ms_pct, dur_s) in cases {
        s.hero(c).learn(Ab::PENITENCE, 1).refresh_hero(true, true);
        s.hero(foe).refresh_hero(true, true);
        s.advance(100.ms());

        let mark = s.checkpoint();
        s.hero(c).cast_on(Ab::PENITENCE, foe).until_cast();
        s.observe(c).mana.assert_eq(max_mana - mana);
        s.observe(c)
            .ability(Ab::PENITENCE)
            .cooldown
            .assert_in(Interval::data(
                &format!("Penitence R{rank} CD {cd_s}s"),
                (cd_s.s() - 300.ms())..=(cd_s.s() + 100.ms()),
            ));

        // Mid-flight (~0.2s < 0.5s flight over 700u): 0 damage, no debuff yet.
        s.advance(200.ms());
        s.observe(foe).has_effect(Ef::PENITENCE).assert_false();
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::PENITENCE)
            .assert_eq(0);

        // Impact by 0.6s: exact Pure damage and slow applied.
        s.advance(500.ms());
        s.observe(foe).has_effect(Ef::PENITENCE).assert_true();
        s.observe_damage_since(mark, foe)
            .by_ability(Ab::PENITENCE)
            .assert_eq(dmg);
        s.observe(foe)
            .move_speed
            .assert_eq(Fixed::from_ratio(290 * ms_pct, 100));

        // Still active near end of duration (dur - 0.5s), expired by dur + 0.5s.
        s.advance((dur_s - 1).s());
        s.observe(foe).has_effect(Ef::PENITENCE).assert_true();
        s.advance(1.2.s());
        s.observe(foe).has_effect(Ef::PENITENCE).assert_false();
        s.observe(foe).move_speed.assert_eq(fx(290));
    }
}

/// Penitence allied attack speed buff (`+20 / +40 / +60 / +80` AS):
/// - Applies to allied heroes attacking the penitent target and clears when Penitence ends.
#[test]
fn chen_penitence_allied_attack_speed_and_end_cleanup() {
    let (mut s, [c, foe, ally]) = TestServer::arena([
        me().level(7).learn(Ab::PENITENCE, 4).passive(),
        pudge_at(780).item(Item::HEART).passive(),
        Seat::rad(Hero::AXE)
            .at(arena_offset(680, 100))
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(c)
        .cast_on(Ab::PENITENCE, foe)
        .until_effect(foe, Ef::PENITENCE);
    s.observe(ally)
        .has_effect(Ef::PENITENCE_ATTACK_SPEED)
        .assert_false();

    s.hero(ally)
        .attack(foe)
        .until_effect(ally, Ef::PENITENCE_ATTACK_SPEED);
    s.observe(ally)
        .has_effect(Ef::PENITENCE_ATTACK_SPEED)
        .assert_true();

    s.hero(ally).stop();
    s.wait_for_effect_end(foe, Ef::PENITENCE, 10.s());
    s.advance(0.5.s());
    s.observe(ally)
        .has_effect(Ef::PENITENCE_ATTACK_SPEED)
        .assert_false();
}

/// Penitence talents (L10R +75 dmg, L15L -15% slow), Kaya spell amp (+6%), S&Y status resist,
/// and Aether Lens cast range (+225 -> 1025u).
#[test]
fn chen_penitence_talents_kaya_status_resist_and_aether_lens() {
    let (mut s, [c, foe]) = duel(
        me().level(15)
            .learn(Ab::PENITENCE, 4)
            .talent(TalentSlot::of::<1>()) // L10R: +75 Penitence damage (240 -> 315)
            .talent(TalentSlot::of::<2>()) // L15L: -15% Penitence slow (-30% -> -45%)
            .item(Item::KAYA)
            .item(Item::AETHER_LENS),
        lina_at(950),
    );

    let m1 = s.checkpoint();
    s.hero(c)
        .cast_on(Ab::PENITENCE, foe)
        .until_effect(foe, Ef::PENITENCE);
    s.observe(c).pos.assert_eq(ARENA_WEST);
    s.observe_damage_since(m1, foe)
        .by_ability(Ab::PENITENCE)
        .assert_in(Interval::data(
            "R4 Penitence + L10R 315 * 1.06 Kaya",
            333..=334,
        ));
    s.observe(foe)
        .move_speed
        .assert_eq(Fixed::from_ratio(290 * 55, 100));

    // Enemy Sange & Yasha (20% status resist): 8s * 0.80 = 6.4s (active at 5.5s, gone by 7.0s).
    s.hero(foe)
        .item(Item::SANGE_AND_YASHA)
        .refresh_hero(true, true);
    s.dispel(foe, false, false);
    s.hero(c).refresh_hero(true, true);
    s.advance(0.1.s());
    s.hero(c)
        .cast_on(Ab::PENITENCE, foe)
        .until_effect(foe, Ef::PENITENCE);
    s.advance(5.5.s());
    s.observe(foe).has_effect(Ef::PENITENCE).assert_true();
    s.advance(1.5.s());
    s.observe(foe).has_effect(Ef::PENITENCE).assert_false();
}

/// Penitence interactions:
/// - Blink Dagger disjoints mid-flight (0 damage, no debuff).
/// - Basic dispel removes Penitence debuff.
/// - BKB popped mid-flight blocks Pure damage (0 damage) while Penitence debuff stays dormant
///   (present on target, move speed stays un-slowed at 290 while BKB active).
/// - Linken's Sphere blocks on impact; Lotus Orb reflects Pure 240 + slow onto Chen.
/// - Works on enemy lane creeps.
#[test]
fn chen_penitence_dispel_bkb_linkens_lotus_disjoint_and_creeps() {
    let (mut s, [c, foe]) = duel(
        me().level(7).learn(Ab::PENITENCE, 4),
        lina_at(650).item("item_blink").item("item_black_king_bar"),
    );

    // 1. Blink Dagger disjoints mid-flight (0 damage).
    let m_disj = s.checkpoint();
    s.hero(c).cast_on(Ab::PENITENCE, foe).until_cast();
    s.advance(100.ms());
    s.hero(foe)
        .use_item_on("item_blink", arena_east(1400))
        .until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m_disj, foe)
        .by_ability(Ab::PENITENCE)
        .assert_eq(0);
    s.observe(foe).has_effect(Ef::PENITENCE).assert_false();

    // 2. Basic dispel removes Penitence.
    s.hero(foe).at(arena_east(650)).refresh_hero(true, true);
    s.hero(c).refresh_hero(true, true);
    s.hero(c)
        .cast_on(Ab::PENITENCE, foe)
        .until_effect(foe, Ef::PENITENCE);
    s.dispel(foe, false, false);
    s.advance(0.1.s());
    s.observe(foe).has_effect(Ef::PENITENCE).assert_false();

    // 3. BKB popped mid-flight: Pure damage is blocked (0), debuff applies dormant (MS stays 290).
    s.hero(foe).at(arena_east(650)).refresh_hero(true, true);
    s.hero(c).refresh_hero(true, true);
    let m_bkb = s.checkpoint();
    s.hero(c).cast_on(Ab::PENITENCE, foe).until_cast();
    s.advance(100.ms());
    s.hero(foe).use_item("item_black_king_bar").until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m_bkb, foe)
        .by_ability(Ab::PENITENCE)
        .assert_eq(0);
    s.observe(foe).has_effect(Ef::PENITENCE).assert_true();
    s.observe(foe).move_speed.assert_eq(fx(290));

    // 4. Linken's Sphere blocks on impact; Lotus Orb reflects Pure 240 + slow back to Chen.
    s.wait_for_status_end(foe, Sf::DEBUFF_IMMUNE, 10.s());
    s.dispel(foe, false, false);
    s.hero(foe).item(Item::LINKENS_SPHERE);
    s.hero(c).refresh_hero(true, true);
    let m_link = s.checkpoint();
    s.hero(c).cast_on(Ab::PENITENCE, foe).until_cast();
    s.advance(0.8.s());
    s.observe(foe)
        .item(Item::LINKENS_SPHERE)
        .cooldown
        .assert_in(Interval::data("14 s from the block", 13.6.s()..=13.8.s()));
    s.observe_damage_since(m_link, foe)
        .by_ability(Ab::PENITENCE)
        .assert_eq(0);

    s.hero(foe).item(Item::LOTUS_ORB);
    s.hero(c).refresh_hero(true, true);
    let m_lotus = s.checkpoint();
    s.hero(foe).use_item_on(Item::LOTUS_ORB, foe).until_cast();
    s.hero(c).cast_on(Ab::PENITENCE, foe).until_cast();
    s.advance(1.2.s());
    s.observe_damage_since(m_lotus, c)
        .by_ability(Ab::PENITENCE)
        .assert_eq(240);
    s.observe(c).has_effect(Ef::PENITENCE).assert_true();

    // 5. Works on enemy lane creep.
    let creep = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(300));
    s.advance(100.ms());
    s.hero(c).refresh_hero(true, true);
    let m_cr = s.checkpoint();
    s.hero(c)
        .cast_on(Ab::PENITENCE, creep)
        .until_effect(creep, Ef::PENITENCE);
    s.observe_damage_since(m_cr, creep)
        .by_ability(Ab::PENITENCE)
        .assert_eq(240);
}

// =============================================================================
// 3. Holy Persuasion (W)
// =============================================================================

/// Holy Persuasion rank sweep (ranks 1..4):
/// - Mana: 110 / 130 / 150 / 170; CD: 15s.
/// - `level_req`: 3 / 4 / 5 / 6; `max_units`: 1 / 2 / 3 / 4 (evicts oldest convert).
/// - Mana refills to full on persuasion; converts survive Chen's death.
#[test]
fn chen_holy_persuasion_rank_sweep_level_cap_army_eviction_mana_refill_and_death_persistence() {
    let (mut s, [c, _foe]) = duel(me().level(7), pudge_at(1400));
    let max_mana = 531;

    s.hero(c)
        .learn(Ab::HOLY_PERSUASION, 1)
        .refresh_hero(true, true);
    let k1 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(180));
    let k2 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(180, 120));
    let satyr = s.spawn_demo_neutral_at(c, NeutralKind::SatyrSoulstealer, arena_offset(240, -120));
    s.advance(100.ms());

    s.hero(c).cast_on(Ab::HOLY_PERSUASION, k1).until_cast();
    s.observe(c).mana.assert_eq(max_mana - 110);
    s.observe(c)
        .ability(Ab::HOLY_PERSUASION)
        .cooldown
        .assert_in(Interval::data(
            "Holy Persuasion 15s CD",
            14.5.s()..=15.1.s(),
        ));
    s.observe(k1).has_effect(Ef::HOLY_PERSUASION).assert_true();

    persuade(&mut s, c, k2);
    s.observe(k1).alive.assert_false();
    s.observe(k2).alive.assert_true();

    // L4 Satyr Soulstealer refused at R1, accepted at R2 (mana 130).
    s.hero(c).refresh_hero(true, true);
    s.hero(c)
        .try_cast_on(Ab::HOLY_PERSUASION, satyr)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(satyr)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_false();

    s.hero(c)
        .learn(Ab::HOLY_PERSUASION, 1)
        .refresh_hero(true, true);
    s.hero(c).cast_on(Ab::HOLY_PERSUASION, satyr).until_cast();
    s.observe(c).mana.assert_eq(max_mana - 130);
    s.observe(satyr)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_true();
    s.observe(k2).alive.assert_true();

    // L5 Centaur refused at R2, accepted at R3 (mana 150).
    let centaur = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(260));
    s.advance(100.ms());
    s.hero(c).refresh_hero(true, true);
    s.hero(c)
        .try_cast_on(Ab::HOLY_PERSUASION, centaur)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(centaur)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_false();

    s.hero(c)
        .learn(Ab::HOLY_PERSUASION, 1)
        .refresh_hero(true, true);
    s.hero(c).cast_on(Ab::HOLY_PERSUASION, centaur).until_cast();
    s.observe(c).mana.assert_eq(max_mana - 150);
    s.observe(centaur)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_true();

    // L6 Dark Troll refused at R3, accepted at R4 (mana 170) with mana refilled to max (250).
    let troll = s.spawn_demo_neutral_at(c, NeutralKind::DarkTrollWarlord, arena_offset(260, 120));
    s.advance(100.ms());
    s.set_mana(troll, 10);
    s.hero(c).refresh_hero(true, true);
    s.hero(c)
        .try_cast_on(Ab::HOLY_PERSUASION, troll)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(troll)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_false();

    s.hero(c)
        .learn(Ab::HOLY_PERSUASION, 1)
        .refresh_hero(true, true);
    s.hero(c).cast_on(Ab::HOLY_PERSUASION, troll).until_cast();
    s.observe(c).mana.assert_eq(max_mana - 170);
    s.observe(troll)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_true();
    s.observe(troll).mana.assert_eq(250);

    // Converts survive Chen's death.
    s.hero(c).suicide();
    s.wait_for_death(c, 2.s());
    s.advance(0.3.s());
    s.observe(c).alive.assert_false();
    s.observe(troll).alive.assert_true();
    s.observe(troll)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_true();
}

/// Centaur Khan (1100 base HP) persuaded by L1 Chen is brought to `health_min = 450` and gains Anoint.
#[test]
fn chen_holy_persuasion_centaur_health_min_behavior() {
    let (mut s, [c, _foe]) = duel(me().learn(Ab::HOLY_PERSUASION, 4), pudge_at(1400));
    let centaur = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(220));
    s.advance(100.ms());
    s.observe(centaur).max_hp.assert_eq(1100);

    s.hero(c).cast_on(Ab::HOLY_PERSUASION, centaur).until_cast();
    s.advance(100.ms());
    s.observe(centaur)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_true();
    s.observe(centaur).max_hp.assert_eq(450);
    s.observe(centaur).ability(Ab::ANOINT).level.assert_eq(1);
}

/// Holy Persuasion targeting matrix:
/// - Converts enemy lane creeps (controllable movement).
/// - Refuses enemy hero, allied hero, and enemy Manta illusion.
#[test]
fn chen_holy_persuasion_targets_lane_creeps_heroes_and_illusions() {
    let (mut s, [c, ally, foe]) = TestServer::arena([
        me().level(18)
            .learn(Ab::HOLY_PERSUASION, 4)
            .shard()
            .passive(),
        Seat::rad(Hero::AXE).east(-300).passive(),
        Seat::dire(Hero::BEASTMASTER)
            .east(400)
            .level(18)
            .item(Item::MANTA)
            .passive(),
    ])
    .build();

    // 1. Enemy lane creep converted and moves on command.
    let lane = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(200));
    persuade(&mut s, c, lane);
    s.advance(0.1.s());
    s.observe(lane)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_true();
    s.unit(lane).move_to(arena_offset(200, 350));
    s.advance(0.6.s());
    s.observe(lane).pos.assert_outside(arena_east(200), fx(40));

    // 2. Refuses enemy hero, allied hero, and enemy illusion.
    for refused in [foe, ally] {
        s.hero(c).refresh_hero(true, true);
        s.hero(c)
            .try_cast_on(Ab::HOLY_PERSUASION, refused)
            .allow_rejected();
        s.advance(0.3.s());
        s.observe(c)
            .ability(Ab::HOLY_PERSUASION)
            .cooldown
            .assert_eq(0.s());
    }
    s.hero(foe).use_item(Item::MANTA).until_cast();
    s.advance(0.25.s());
    let ill = s.illusion(foe, 0);
    s.unit(ill).at(arena_east(320)).hold();
    s.hero(c).refresh_hero(true, true);
    s.hero(c)
        .try_cast_on(Ab::HOLY_PERSUASION, ill)
        .allow_rejected();
    s.advance(0.3.s());
    s.observe(ill)
        .has_effect(Ef::HOLY_PERSUASION)
        .assert_false();
}

/// Live Dota 7029: enemy Hand of Midas CAN kill a regular (non-Anointed) persuaded creep,
/// whereas an Anointed Zealot (creep-hero) is immune.
#[test]
fn chen_enemy_midas_kills_regular_persuaded_creep() {
    let (mut s, [c, foe, foe2]) = TestServer::arena([
        me().level(7).learn(Ab::HOLY_PERSUASION, 4).passive(),
        Seat::dire(Hero::BEASTMASTER)
            .east(350)
            .level(7)
            .item(Item::HAND_OF_MIDAS)
            .passive(),
        Seat::dire(Hero::LINA)
            .at(arena_offset(350, 200))
            .level(7)
            .item(Item::HAND_OF_MIDAS)
            .passive(),
    ])
    .build();
    let wild = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(240, 200));
    let anointed = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(140));
    let regular = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(220));
    persuade(&mut s, c, anointed);
    persuade(&mut s, c, regular);
    s.unit(anointed).cast(Ab::ANOINT);
    s.advance(0.15.s());

    // Positive control (passes in both engines): enemy Midas kills a wild neutral creep.
    s.hero(foe2).use_item_on(Item::HAND_OF_MIDAS, wild);
    s.wait_for_death(wild, 2.s());
    s.observe(wild).alive.assert_false();

    // Negative control (passes in both engines): enemy Midas refuses Anointed Zealot (creep-hero).
    s.hero(foe)
        .try_use_item_on(Item::HAND_OF_MIDAS, anointed)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(anointed).alive.assert_true();

    // Live Dota 7029: enemy Midas kills regular persuaded creep.
    s.hero(foe)
        .try_use_item_on(Item::HAND_OF_MIDAS, regular)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(regular).alive.assert_false();
}

/// Killing a persuaded Centaur Conqueror pays half its 90 XP (45 XP) to the enemy killer
/// and 0 XP to Chen, even when Chen is far away or dead.
#[test]
fn chen_persuaded_creep_pays_half_xp_with_chen_nearby_far_or_dead() {
    let (mut s, [c, foe]) = arena_facing([
        me().level(7).learn(Ab::HOLY_PERSUASION, 4).passive(),
        pudge_at(520).item(Item::RAPIER).held().no_auto_attack(),
    ]);

    let c1 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(420));
    persuade(&mut s, c, c1);
    s.set_unit_hp(c1, 50);
    let cxp0 = s.observe(c).xp;
    let fxp0 = s.observe(foe).xp;
    s.hero(foe).attack(c1);
    s.wait_for_death(c1, 2.s());
    s.hero(foe).stop();
    (s.observe(foe).xp - fxp0).assert_eq(45);
    (s.observe(c).xp - cxp0).assert_eq(0);

    let c2 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(420));
    persuade(&mut s, c, c2);
    s.hero(c).at(arena_east(-350)).suicide();
    s.wait_for_death(c, 2.s());
    s.set_unit_hp(c2, 50);
    let fxp1 = s.observe(foe).xp;
    s.hero(foe).attack(c2);
    s.wait_for_death(c2, 2.s());
    s.hero(foe).stop();
    (s.observe(foe).xp - fxp1).assert_eq(45);
}

/// Aghanim's Shard Holy Persuasion:
/// - Without Shard or with R0 Hand of God: refuses Ancient Black Dragon.
/// - With Shard + Hand of God R1/R2/R3: persuades Ancient creeps up to quota 1/2/3.
/// - Retroactively raises existing converts' abilities by +1 level and new converts by +1 without double-upgrading.
#[test]
fn chen_holy_persuasion_shard_ancients_quota_and_ability_upgrade() {
    let (mut s, [c, _foe]) = duel(me().level(12).learn(Ab::HOLY_PERSUASION, 4), pudge_at(1400));

    let c1 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(180));
    let d1 = s.spawn_demo_neutral_at(c, NeutralKind::BlackDragon, arena_east(320));
    let d2 = s.spawn_demo_neutral_at(c, NeutralKind::BlackDragon, arena_east(460));
    persuade(&mut s, c, c1);
    s.observe(c1)
        .ability(NeutralAbility::WarStomp.id())
        .level
        .assert_eq(1);

    // Without Shard: Ancient refused.
    s.hero(c).refresh_hero(true, true);
    s.hero(c)
        .try_cast_on(Ab::HOLY_PERSUASION, d1)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(d1).has_effect(Ef::HOLY_PERSUASION).assert_false();

    // With Shard + R0 Hand of God: still refused, while c1 retroactively upgrades War Stomp 1 -> 2.
    s.hero(c).shard();
    s.advance(0.2.s());
    s.observe(c1)
        .ability(NeutralAbility::WarStomp.id())
        .level
        .assert_eq(2);
    s.hero(c)
        .try_cast_on(Ab::HOLY_PERSUASION, d1)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(d1).has_effect(Ef::HOLY_PERSUASION).assert_false();

    // Hand of God R1: allows 1 Ancient (d1 persuaded; d2 evicts d1).
    s.hero(c).learn(Ab::HAND_OF_GOD, 1);
    persuade(&mut s, c, d1);
    s.observe(d1).has_effect(Ef::HOLY_PERSUASION).assert_true();
    s.observe(c1).alive.assert_true();

    persuade(&mut s, c, d2);
    s.observe(d1).alive.assert_false();
    s.observe(d2).alive.assert_true();

    // Hand of God R2: allows 2 Ancients simultaneously; newly persuaded c2 also starts at War Stomp L2.
    s.hero(c).learn(Ab::HAND_OF_GOD, 1);
    let d3 = s.spawn_demo_neutral_at(c, NeutralKind::BlackDragon, arena_east(320));
    let c2 = s.spawn_demo_neutral_at(c, NeutralKind::CentaurKhan, arena_east(560));
    persuade(&mut s, c, d3);
    persuade(&mut s, c, c2);
    s.observe(d2).alive.assert_true();
    s.observe(d3).alive.assert_true();
    s.observe(c2)
        .ability(NeutralAbility::WarStomp.id())
        .level
        .assert_eq(2);
    s.observe(c1)
        .ability(NeutralAbility::WarStomp.id())
        .level
        .assert_eq(2);
}

/// Holy Persuasion self-cast recall:
/// - Works with no converts (starts 3s CD = 15 - 12).
/// - Recalls converts after rank delay (R1 6s; R4 3s); taking hostile damage cancels recall on
///   the damaged convert while undamaged converts still teleport.
#[test]
fn chen_holy_persuasion_self_cast_recall_delay_damage_cancel_and_no_converts() {
    // 1. Self-cast with no converts starts 3s CD; R1 teleport delay = 6s.
    let (mut s, [c, foe]) = duel(me().level(7).learn(Ab::HOLY_PERSUASION, 1), pudge_at(1500));

    s.hero(c).cast_on(Ab::HOLY_PERSUASION, c).until_cast();
    s.observe(c)
        .ability(Ab::HOLY_PERSUASION)
        .cooldown
        .assert_in(Interval::data("Self-cast recall 3s CD", 2.5.s()..=3.1.s()));

    let k1 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(180));
    persuade(&mut s, c, k1);
    s.unit(k1).at(arena_east(1200)).hold();
    s.hero(c).refresh_hero(true, true);
    s.hero(c).cast_on(Ab::HOLY_PERSUASION, c).until_cast();
    s.advance(4.5.s());
    s.observe(k1).pos.assert_outside(ARENA_WEST, fx(600));
    s.advance(2.0.s());
    s.observe(k1).pos.assert_within(
        ARENA_WEST,
        Interval::data("R1 k1 recalled near Chen after 6s", fx(0)..=fx(350)),
    );

    // 2. R4 teleport delay = 3s; hostile hit cancels k1 recall while undamaged k2 still arrives.
    s.hero(c).learn(Ab::HOLY_PERSUASION, 3);
    let k2 = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(260));
    persuade(&mut s, c, k2);
    s.unit(k1).at(arena_east(1150)).hold();
    s.unit(k2).at(arena_east(1300)).hold();
    s.hero(c).refresh_hero(true, true);
    s.hero(c).cast_on(Ab::HOLY_PERSUASION, c).until_cast();
    s.advance(0.3.s());
    s.hero(foe).hit(k1, 20, DamageKind::Pure);
    s.advance(3.2.s());
    s.observe(k1).pos.assert_outside(ARENA_WEST, fx(600));
    s.observe(k2).pos.assert_within(
        ARENA_WEST,
        Interval::data("R4 undamaged k2 recalled to Chen after 3s", fx(0)..=fx(350)),
    );
}

/// Holy Persuasion convert dismissal (`unsummon_time = 3s`, `unsummon_cooldown_reduction = 12s`):
/// - Refused within 3s of the convert taking hostile damage.
/// - Succeeds remotely (> 1000u) once 3s lockout expires, with 3s CD and 0 enemy XP.
#[test]
fn chen_holy_persuasion_dismissal_lockout_and_remote_unsummon() {
    let (mut s, [c, foe]) = duel(me().level(7).learn(Ab::HOLY_PERSUASION, 4), pudge_at(1500));

    let k = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(180));
    persuade(&mut s, c, k);
    s.unit(k).at(arena_east(1300)).hold();
    s.hero(c).refresh_hero(true, true);

    s.hero(foe).hit(k, 20, DamageKind::Pure);
    s.advance(0.5.s());
    s.hero(c)
        .try_cast_on(Ab::HOLY_PERSUASION, k)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(k).alive.assert_true();

    s.advance(3.0.s());
    let fxp0 = s.observe(foe).xp;
    s.hero(c).cast_on(Ab::HOLY_PERSUASION, k).until_cast();
    s.wait_for_death(k, 2.s());
    s.observe(k).alive.assert_false();
    s.observe(c)
        .ability(Ab::HOLY_PERSUASION)
        .cooldown
        .assert_in(Interval::data("Dismissal 3s CD", 2.5.s()..=3.1.s()));
    (s.observe(foe).xp - fxp0).assert_eq(0);
}

/// Live Dota 7029: a creep dominated by Chen via Helm of the Dominator gains Zealot damage (+29%
/// at L12 -> 55 dmg) but does NOT receive the `chen_anoint` ability (`ability_level == 0`).
#[test]
fn chen_dominated_creep_does_not_receive_anoint_ability() {
    let (mut s, [c, _foe]) = duel(
        me().level(12)
            .learn(Ab::HOLY_PERSUASION, 4)
            .item(Item::HELM_OF_THE_DOMINATOR),
        pudge_at(1400),
    );
    // In-test control (passes): persuaded Kobold DOES receive `chen_anoint` (level 1).
    let pk = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(160));
    persuade(&mut s, c, pk);
    s.observe(pk).ability(Ab::ANOINT).level.assert_eq(1);

    // Dominated Kobold receives HotD armor (4) & max HP (1000), but NOT `chen_anoint`.
    let dk = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(260));
    s.advance(100.ms());
    s.hero(c)
        .use_item_on(Item::HELM_OF_THE_DOMINATOR, dk)
        .until_cast();
    s.advance(150.ms());
    s.observe(dk).max_hp.assert_eq(1000);
    s.observe(dk).armor.assert_eq(fx(4));
    s.observe(dk).assert_lacks_ability(Ab::ANOINT);
}

/// Dominated creeps receive Divine Favor self-cast armor, Hand of God heal, and self-cast recall;
/// persuaded neutral spells (Fell Spirit Vex projectile travel, Harpy Scout Take Off mana drain).
#[test]
fn chen_dominated_creep_synergy_and_persuaded_neutral_abilities() {
    let (mut s, [c, foe]) = duel(
        me().level(12)
            .learn(Ab::HOLY_PERSUASION, 4)
            .learn(Ab::DIVINE_FAVOR, 4)
            .learn(Ab::HAND_OF_GOD, 3)
            .item(Item::HELM_OF_THE_DOMINATOR),
        Seat::dire(Hero::SVEN).east(400),
    );

    let dk = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(180));
    s.advance(100.ms());
    s.hero(c)
        .use_item_on(Item::HELM_OF_THE_DOMINATOR, dk)
        .until_cast();
    s.advance(150.ms());

    // Self-cast Divine Favor grants +20 armor to dominated creep (4 -> 24).
    s.observe(dk).armor.assert_eq(fx(4));
    s.hero(c).cast_on(Ab::DIVINE_FAVOR, c).until_cast();
    s.advance(100.ms());
    s.observe(dk).armor.assert_eq(fx(24));

    // Hand of God heals dominated creep (active Divine Favor R4 gives +20% heal amp -> 400*1.20 = 480 + regen).
    s.set_unit_hp(dk, 50);
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(150.ms());
    s.observe(dk)
        .hp
        .assert_in(Interval::data("50 + 400*1.20 HoG R3 + regen", 525..=555));

    // Recall teleports dominated creep.
    s.unit(dk).at(arena_east(1200)).hold();
    s.hero(c)
        .refresh_hero(true, true)
        .cast_on(Ab::HOLY_PERSUASION, c)
        .until_cast();
    s.advance(3.5.s());
    s.observe(dk).pos.assert_within(
        ARENA_WEST,
        Interval::data("dominated creep recalled", fx(0)..=fx(350)),
    );

    // Persuaded Fell Spirit Vex does NOT apply silence/disarm instantaneously before projectile arrives.
    // Spawn at east(200) (away from Chen/recalled dk at ARENA_WEST..east(100)) so placement is clear.
    let fel = s.spawn_demo_neutral_at(c, NeutralKind::FelBeast, arena_east(220));
    persuade(&mut s, c, fel);
    s.unit(fel)
        .cast_on(NeutralAbility::Vex.id(), foe)
        .until_cast();
    s.observe(foe).silenced.assert_false();
    s.observe(foe).disarmed.assert_false();

    // Persuaded Harpy Scout Take Off (0-CD toggle) drains mana over time.
    let scout = s.spawn_demo_neutral_at(c, NeutralKind::HarpyScout, arena_offset(220, 120));
    persuade(&mut s, c, scout);
    s.observe(scout).mana.assert_eq(200);
    s.unit(scout).cast(NeutralAbility::TakeOff.id());
    s.advance(2.5.s());
    s.observe(scout).mana.assert_in(Interval::data(
        "Harpy Scout 200 mana minus 2.5s Take Off drain (~15/s)",
        155..=170,
    ));
}

// =============================================================================
// 4. Divine Favor (E)
// =============================================================================

/// Divine Favor aura regen (+6.0 HP/s at R4), 1200u radius boundary, Gleipnir AoE (+60 -> 1260u),
/// and Break disabling aura. Uses Lina L1 (base HP regen 2.25/s, zero distance-dependent innate).
#[test]
fn chen_divine_favor_aura_regen_radius_gleipnir_and_break() {
    let (mut s, [c, ally, foe]) = TestServer::arena([
        me().east(-300)
            .level(7)
            .learn(Ab::DIVINE_FAVOR, 4)
            .passive(),
        // Ally Lina L1 at east(850) -> 1150u from Chen (inside 1200u bare radius). Base regen 2.25/s.
        Seat::rad(Hero::LINA).east(850).hp(200).passive(),
        // Enemy Lina L1 at east(100) -> 400u from Chen (enemies never get aura; base regen 2.25/s).
        lina_at(100).hp(200).passive(),
    ])
    .build();

    // 1. Inside 1200u (1150u): ally regen = 2.25 + 6.0 = 8.25/s -> 16..17 HP in 2.0s; enemy = 4..5 HP.
    s.advance(100.ms());
    let ally_in0 = s.observe(ally).hp;
    let foe_in0 = s.observe(foe).hp;
    s.advance(2.0.s());
    (s.observe(ally).hp - ally_in0).assert_in(Interval::data(
        "Lina 2.25/s + Divine Favor R4 6.0/s over 2.0s = 16.5 HP",
        15..=18,
    ));
    (s.observe(foe).hp - foe_in0).assert_in(Interval::data(
        "Enemy Lina 2.25/s (no aura) over 2.0s = 4.5 HP",
        4..=5,
    ));

    // 2. Outside 1200u (1240u: Chen -300, ally +940): regen drops back to base 2.25/s -> 4..5 HP in 2.0s.
    s.hero(ally).at(arena_east(940)).hold();
    s.advance(0.8.s());
    s.set_hp(ally, 200);
    s.advance(100.ms());
    let ally_out0 = s.observe(ally).hp;
    s.advance(2.0.s());
    (s.observe(ally).hp - ally_out0).assert_in(Interval::data(
        "Lina 2.25/s outside 1200u over 2.0s = 4.5 HP",
        4..=5,
    ));

    // 3. Gleipnir (+60 AoE -> 1260u): ally at 1240u receives +6.0/s aura again -> 16..17 HP in 2.0s!
    s.hero(c).item("item_gungir");
    s.advance(0.4.s());
    s.set_hp(ally, 200);
    s.advance(100.ms());
    let ally_gl0 = s.observe(ally).hp;
    s.advance(2.0.s());
    (s.observe(ally).hp - ally_gl0).assert_in(Interval::data(
        "Lina 2.25/s + Divine Favor R4 (Gleipnir 1260u) over 2.0s = 16.5 HP",
        15..=18,
    ));

    // 4. Break disables Divine Favor aura on ally (place at east(250), clear of foe at east(100)).
    s.hero(ally).at(arena_east(250)).hold();
    s.break_passives(c, 3.5.s());
    s.advance(0.8.s());
    s.set_hp(ally, 200);
    s.advance(100.ms());
    let ally_brk0 = s.observe(ally).hp;
    s.advance(2.0.s());
    (s.observe(ally).hp - ally_brk0).assert_in(Interval::data(
        "Lina 2.25/s while Chen Broken over 2.0s = 4.5 HP",
        4..=5,
    ));
}

/// Live Dota 7029: Chen's Manta illusions emit Divine Favor's passive HP regen aura (+6.0/s at R4,
/// giving Lina 16..17 HP over 2.0s; 4..5 HP without it).
#[test]
fn chen_divine_favor_aura_emitted_by_illusions() {
    let (mut s, [c, ally, _foe]) = TestServer::arena([
        me().east(-300)
            .level(7)
            .learn(Ab::DIVINE_FAVOR, 4)
            .item(Item::MANTA)
            .passive(),
        Seat::rad(Hero::LINA).east(100).hp(200).passive(),
        pudge_at(1550).passive(),
    ])
    .build();

    // Control: real Chen grants +6.0/s aura -> 16..17 HP over 2.0s,
    // and moving ally 1700u away drops regen to 4..5 HP over 2.0s.
    s.advance(100.ms());
    let ctrl_in = s.observe(ally).hp;
    s.advance(2.0.s());
    (s.observe(ally).hp - ctrl_in).assert_in(Interval::data(
        "Control: real Chen R4 aura + Lina 2.25/s over 2.0s = 16.5 HP",
        15..=18,
    ));

    s.hero(ally).at(arena_east(1400)).hold();
    s.advance(0.8.s());
    s.set_hp(ally, 200);
    s.advance(100.ms());
    let ctrl_out = s.observe(ally).hp;
    s.advance(2.0.s());
    (s.observe(ally).hp - ctrl_out).assert_in(Interval::data(
        "Control: Lina 1700u away (no aura) over 2.0s = 4.5 HP",
        4..=5,
    ));

    // Spawn Chen Manta illusion beside distant ally (1600u from real Chen): live Dota 7029 emits aura!
    s.hero(c).use_item(Item::MANTA).until_cast();
    s.advance(0.25.s());
    let ill = s.illusion(c, 0);
    s.unit(ill).at(arena_east(1300)).hold();
    s.advance(0.3.s());
    s.set_hp(ally, 200);
    s.advance(100.ms());
    let ill_hp0 = s.observe(ally).hp;
    s.advance(2.0.s());
    (s.observe(ally).hp - ill_hp0).assert_in(Interval::data(
        "Chen Manta illusion emits R4 Divine Favor aura (+6.0/s) + Lina 2.25/s over 2.0s = 16.5 HP",
        15..=18,
    ));
}

/// Live Dota 7029: Divine Favor aura lingers for the standard 0.5s after leaving 1200u radius
/// (Lina L1 2.25/s + 6.0/s = 8.25/s -> ~4 HP in first 0.5s; 1 HP without it).
#[test]
fn chen_divine_favor_aura_linger_on_leaving_radius() {
    let (mut s, [_c, ally, _foe]) = TestServer::arena([
        me().east(-300)
            .level(7)
            .learn(Ab::DIVINE_FAVOR, 4)
            .passive(),
        Seat::rad(Hero::LINA).east(100).hp(200).passive(),
        pudge_at(1500).passive(),
    ])
    .build();

    // Control: inside radius (400u), Lina gains 8.25/s -> 4..5 HP over 0.5s.
    s.advance(0.3.s());
    let in0 = s.observe(ally).hp;
    s.advance(0.5.s());
    (s.observe(ally).hp - in0).assert_in(Interval::data("0.5s inside R4 aura = 4.1 HP", 4..=5));

    // Move Lina to east(1250) (1550u away, clear of Pudge): with 0.5s linger, Lina gains ~4 HP in first 0.5s,
    // then drops to base 2.25/s (~2..3 HP in next 1.0s).
    let leave0 = s.observe(ally).hp;
    s.hero(ally).at(arena_east(1250)).hold();
    s.advance(0.5.s());
    (s.observe(ally).hp - leave0).assert_in(Interval::data(
        "0.5s aura linger after leaving radius (8.25/s * 0.5s = 4.1 HP)",
        4..=5,
    ));
    let after0 = s.observe(ally).hp;
    s.advance(1.0.s());
    (s.observe(ally).hp - after0).assert_in(Interval::data(
        "1.0s post-linger base Lina regen only (2.25 HP)",
        2..=3,
    ));
}

/// Divine Favor active rank sweep (ranks 1..4):
/// - Mana: 75; CD: 20 / 18 / 16 / 14s; duration: 6s; bonus armor: +5 / +10 / +15 / +20.
/// - Self-cast shares active buff to all controlled converts globally; casting on ally hero does not.
/// - Undispellable by enemy Basic/Strong dispel (Oracle Fortune's End).
#[test]
fn chen_divine_favor_active_rank_sweep_armor_self_cast_creeps_and_undispellable() {
    let cases: [(u8, u64, i32); 4] = [(1, 20, 5), (2, 18, 10), (3, 16, 15), (4, 14, 20)];
    let (mut s, [c, ally, oracle]) = TestServer::arena([
        me().level(7).learn(Ab::HOLY_PERSUASION, 1).passive(),
        Seat::rad(Hero::LINA).east(600).passive(), // Lina L1 armor: 0 + 21/6 = 3.5
        Seat::dire(Hero::ORACLE)
            .east(900)
            .level(7)
            .learn(Ab::FORTUNES_END, 4)
            .passive(),
    ])
    .build();
    let max_mana = 531;
    let k = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(180));
    persuade(&mut s, c, k);
    s.unit(k).at(arena_east(-300)).hold();
    s.observe(k).armor.assert_eq(fx(0));

    for (rank, cd_s, bonus_armor) in cases {
        s.hero(c)
            .learn(Ab::DIVINE_FAVOR, 1)
            .refresh_hero(true, true);
        s.advance(100.ms());

        s.hero(c).cast_on(Ab::DIVINE_FAVOR, ally).until_cast();
        s.observe(c).mana.assert_eq(max_mana - 75);
        s.observe(c)
            .ability(Ab::DIVINE_FAVOR)
            .cooldown
            .assert_in(Interval::data(
                &format!("Divine Favor R{rank} CD {cd_s}s"),
                (cd_s.s() - 300.ms())..=(cd_s.s() + 100.ms()),
            ));
        s.observe(ally)
            .armor
            .assert_eq(Fixed::from_ratio(7, 2) + fx(bonus_armor));
        s.observe(k).armor.assert_eq(fx(0));

        s.advance(5.4.s());
        s.observe(ally)
            .armor
            .assert_eq(Fixed::from_ratio(7, 2) + fx(bonus_armor));
        s.advance(1.0.s());
        s.observe(ally)
            .armor
            .assert_ratio(7, 2, "Lina L1 base armor 3.5");
    }

    // Undispellable by enemy Fortune's End.
    s.hero(c).refresh_hero(true, true);
    s.hero(c).cast_on(Ab::DIVINE_FAVOR, ally).until_cast();
    s.observe(ally)
        .armor
        .assert_eq(Fixed::from_ratio(7, 2) + fx(20));
    s.hero(oracle).cast_on(Ab::FORTUNES_END, ally).until_cast();
    s.advance(0.8.s());
    s.observe(ally)
        .armor
        .assert_eq(Fixed::from_ratio(7, 2) + fx(20));

    // Self-cast on Chen applies +20 armor to both Chen (3.6 -> 23.6) and convert k globally!
    s.hero(c).refresh_hero(true, true);
    s.hero(c).cast_on(Ab::DIVINE_FAVOR, c).until_cast();
    s.advance(100.ms());
    s.observe(c).armor.assert_in(Interval::data(
        "L7 Chen 3.6 + 20 Divine Favor R4 = 23.6",
        Fixed::from_ratio(2359, 100)..=Fixed::from_ratio(2361, 100),
    ));
    s.observe(k).armor.assert_eq(fx(20));
}

/// Live Dota 7029: Divine Favor CAN be cast on a Debuff-Immune (BKB'd) ally (`armor 3.5 -> 23.5`).
#[test]
fn chen_divine_favor_targets_bkb_ally() {
    let (mut s, [c, ally, _foe]) = TestServer::arena([
        me().level(7).learn(Ab::DIVINE_FAVOR, 4).passive(),
        Seat::rad(Hero::LINA)
            .east(400)
            .item("item_black_king_bar")
            .passive(),
        pudge_at(1400).passive(),
    ])
    .build();

    // In-test control (passes in both engines): Divine Favor buffs non-BKB ally (+20 -> 23.5) and wears off.
    s.hero(c).cast_on(Ab::DIVINE_FAVOR, ally).until_cast();
    s.advance(100.ms());
    s.observe(ally)
        .armor
        .assert_eq(Fixed::from_ratio(7, 2) + fx(20));
    s.advance(6.2.s());
    s.observe(ally)
        .armor
        .assert_ratio(7, 2, "Lina L1 base armor 3.5");

    // Activate BKB on ally -> live Dota 7029 still allows Divine Favor (+20 armor -> 23.5).
    s.hero(c).refresh_hero(true, true);
    s.hero(ally).use_item("item_black_king_bar").until_cast();
    s.observe(ally).debuff_immune.assert_true();
    s.hero(c)
        .try_cast_on(Ab::DIVINE_FAVOR, ally)
        .allow_rejected();
    s.advance(0.35.s());
    s.observe(ally)
        .armor
        .assert_eq(Fixed::from_ratio(7, 2) + fx(20));
}

/// Divine Favor heal amp (+20% at R4, +35% with L20R `special_bonus_unique_chen_divine_favor_healing`),
/// stacking with Holy Locket (+10%) on Hand of God & Mekansm (low-regen ally, fresh buff per case).
#[test]
fn chen_divine_favor_heal_amp_l20r_and_holy_locket() {
    let (mut s, [c, ally, _foe]) = TestServer::arena([
        me().level(20)
            .learn(Ab::DIVINE_FAVOR, 4)
            .learn(Ab::HAND_OF_GOD, 3)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .item("item_mekansm")
            .passive(),
        // Ally Sven L15 (no Heart, base regen ~7/s, ~1900 max HP so heals never cap).
        Seat::rad(Hero::SVEN).east(300).level(15).passive(),
        pudge_at(1400).passive(),
    ])
    .build();

    // 1. Control: R4 Divine Favor (+20% heal amp) -> HoG R3 burst 400 * 1.20 = 480 (+~4s regen ~6 HP).
    s.set_hp(ally, 300);
    s.advance(100.ms());
    s.hero(c).cast_on(Ab::DIVINE_FAVOR, ally).until_cast();
    let hp0 = s.observe(ally).hp;
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - hp0).assert_in(Interval::data(
        "HoG R3 400 * 1.20 Divine Favor R4 + 0.4s regen",
        480..=495,
    ));

    // Wait for Divine Favor (6s) & HoG HoT (10s) to expire cleanly before testing L20R!
    s.advance(10.5.s());

    // 2. Learn L20R (+15% -> +35% heal amp), cast fresh Divine Favor -> HoG R3 400 * 1.35 = 540 (+regen).
    s.hero(c)
        .talent(TalentSlot::of::<5>())
        .refresh_hero(true, true);
    s.set_hp(ally, 300);
    s.advance(100.ms());
    s.hero(c).cast_on(Ab::DIVINE_FAVOR, ally).until_cast();
    let hp1 = s.observe(ally).hp;
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - hp1).assert_in(Interval::data(
        "HoG R3 400 * 1.35 Divine Favor + L20R + 0.4s regen",
        540..=555,
    ));

    // 3. Add Holy Locket (+10% passive heal amp): Mekansm 250 * (1 + 0.35 + 0.10) = 362.5 (+regen).
    s.advance(10.5.s());
    s.hero(c).item(Item::HOLY_LOCKET).refresh_hero(true, true);
    s.set_hp(ally, 300);
    s.advance(100.ms());
    s.hero(c).cast_on(Ab::DIVINE_FAVOR, ally).until_cast();
    let hp2 = s.observe(ally).hp;
    s.hero(c).use_item("item_mekansm").until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - hp2).assert_in(Interval::data(
        "Mekansm 250 * 1.45 (DF L20R +35% + Locket +10%) + regen",
        360..=375,
    ));
}

// =============================================================================
// 5. Hand of God (R), Scepter & L25 Talents
// =============================================================================

/// Hand of God rank sweep (ranks 1..3):
/// - Mana: 200 / 300 / 400; CD: 150 / 130 / 110s.
/// - Instant global burst: 200 / 300 / 400; HoT: 20 / 30 / 40 HP/s over 10s (total 400 / 600 / 800).
/// - Heals distant allied heroes, Chen, converts, and banished allies (Shadow Demon Disruption);
///   does NOT heal enemies.
/// - Timeline verified across burst, mid-HoT, and post-expiry.
#[test]
fn chen_hand_of_god_rank_sweep_global_burst_hot_timeline_and_banished() {
    let (mut s, [c, far_ally, sd]) = TestServer::arena([
        me().east(-300).level(18).passive(),
        Seat::rad(Hero::PUDGE).east(1300).level(10).passive(),
        Seat::dire(Hero::SHADOW_DEMON)
            .east(1500)
            .learn(Ab::DISRUPTION, 1)
            .passive(),
    ])
    .build();
    let max_mana = 951;
    let cases: [(u8, i32, u64, i32, i32); 3] = [
        (1, 200, 150, 200, 20),
        (2, 300, 130, 300, 30),
        (3, 400, 110, 400, 40),
    ];

    for (rank, mana, cd_s, burst, hps) in cases {
        s.hero(c).learn(Ab::HAND_OF_GOD, 1).refresh_hero(true, true);
        s.set_hp(far_ally, 100);
        s.set_hp(sd, 100);
        s.advance(100.ms());

        let hp0 = s.observe(far_ally).hp;
        let sd_hp0 = s.observe(sd).hp;
        s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
        s.observe(c).mana.assert_eq(max_mana - mana);
        s.observe(c)
            .ability(Ab::HAND_OF_GOD)
            .cooldown
            .assert_in(Interval::data(
                &format!("Hand of God R{rank} CD {cd_s}s"),
                (cd_s.s() - 300.ms())..=(cd_s.s() + 100.ms()),
            ));

        // Enemy does NOT receive Hand of God heal.
        s.advance(200.ms());
        (s.observe(sd).hp - sd_hp0).assert_in(Interval::data("enemy SD passive regen only", 0..=4));

        // Instant burst on distant ally (+0.5s Pudge regen ~3.6).
        (s.observe(far_ally).hp - hp0.clone()).assert_in(Interval::data(
            &format!("HoG R{rank} instant burst {burst}"),
            (burst - 2)..=(burst + 10),
        ));

        // Mid-HoT (t = 5.2s): burst + 5*hps + ~5.5s regen (~40).
        s.advance(5.0.s());
        (s.observe(far_ally).hp - hp0.clone()).assert_in(Interval::data(
            &format!("HoG R{rank} at 5.2s"),
            (burst + 5 * hps + 30)..=(burst + 5 * hps + 55),
        ));

        // Full HoT finished (t = 10.6s): burst + 10*hps + ~10.9s regen (~78).
        s.advance(5.4.s());
        (s.observe(far_ally).hp - hp0).assert_in(Interval::data(
            &format!("HoG R{rank} total at 10.6s"),
            (burst + 10 * hps + 68)..=(burst + 10 * hps + 92),
        ));
    }

    // Heals banished ally during Shadow Demon Disruption (2.75s banish).
    s.hero(c).refresh_hero(true, true);
    s.set_hp(far_ally, 100);
    s.advance(100.ms());
    let hp_ban0 = s.observe(far_ally).hp;
    s.hero(sd)
        .face_toward(far_ally)
        .cast_on(Ab::DISRUPTION, far_ally)
        .until_cast();
    s.advance(0.2.s());
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(3.0.s());
    (s.observe(far_ally).hp - hp_ban0).assert_in(Interval::data(
        "HoG R3 heals banished ally (400 burst + ~3s HoT 120 + regen)",
        480..=580,
    ));
}

/// Hand of God L25 talents:
/// - L25L (`special_bonus_unique_chen_2`): full heals Chen and converts immediately, while other
///   allied heroes still receive normal 400 burst.
/// - L25R (`special_bonus_unique_chen_12`): applies Strong Dispel removing stuns (Earth Spike).
#[test]
fn chen_hand_of_god_l25_full_heal_and_strong_dispel() {
    let (mut s, [c, ally, lion]) = TestServer::arena([
        me().at(arena_offset(0, 300))
            .level(25)
            .learn(Ab::HOLY_PERSUASION, 1)
            .learn(Ab::HAND_OF_GOD, 3)
            .talent(TalentSlot::of::<0>())
            .talent(TalentSlot::of::<2>())
            .talent(TalentSlot::of::<4>())
            .talent(TalentSlot::of::<6>()) // L25L: full heal on Chen & creeps
            .passive(),
        Seat::rad(Hero::PUDGE)
            .east(250)
            .level(15)
            .item(Item::HEART)
            .passive(),
        Seat::dire(Hero::LION)
            .east(500)
            .level(7)
            .learn(Ab::EARTH_SPIKE, 4)
            .passive(),
    ])
    .build();
    let k = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_offset(120, 300));
    persuade(&mut s, c, k);
    s.set_hp(c, 100);
    s.set_unit_hp(k, 50);
    s.set_hp(ally, 200);
    s.advance(100.ms());

    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(150.ms());
    s.observe(c).hp.assert_eq(1700);
    s.observe(k).hp.assert_eq(2950); // L25 + L20L (+1300) -> 400 + 1250 + 1300 = 2950
    s.observe(ally).hp.assert_in(Interval::data(
        "ally hero gets 400 burst + Heart regen, not L25L full heal",
        600..=665,
    ));

    // Level to 30 (unlocks L25R Strong Dispel): removes Lion Earth Spike stun on ally immediately!
    s.hero(c)
        .level(30)
        .talent(TalentSlot::of::<7>())
        .refresh_hero(true, true);
    s.hero(lion)
        .face_toward(ally)
        .cast_on(Ab::EARTH_SPIKE, ally)
        .until_cast();
    s.wait_status(ally, Sf::STUNNED);
    s.observe(ally).stunned.assert_true();
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(100.ms());
    s.observe(ally).stunned.assert_false();
}

/// Hand of God Aghanim's Scepter:
/// - Reduces CD by 40s (R3: 110 -> 70s) and makes Hand of God a 6.0s channel.
/// - Allies within 800u (boundary 750u in vs 880u out, + Gleipnir 860u) gain Debuff Immunity,
///   +60% Magic Resistance (verified via Lina Laguna Blade), and +200% HoT boost.
/// - Chen himself does NOT receive Scepter Debuff Immunity or +60% MR.
/// - Canceling the channel ends Scepter shelter immediately.
#[test]
fn chen_hand_of_god_scepter_channel_shelter_mr_hot_boost_radius_and_cancel() {
    let (mut s, [c, near, far, lina]) = TestServer::arena([
        me().level(18).learn(Ab::HAND_OF_GOD, 3).scepter().passive(),
        Seat::rad(Hero::AXE)
            .east(750)
            .level(15)
            .item(Item::HEART)
            .passive(),
        Seat::rad(Hero::PUDGE).east(880).passive(),
        Seat::dire(Hero::LINA)
            .at(arena_offset(350, 250))
            .level(18)
            .learn(Ab::LAGUNA_BLADE, 3)
            .passive(),
    ])
    .build();

    s.set_hp(near, 400);
    s.advance(100.ms());
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.observe(c)
        .ability(Ab::HAND_OF_GOD)
        .cooldown
        .assert_in(Interval::data(
            "Scepter HoG R3 CD 110 - 40 = 70s",
            69.0.s()..=70.2.s(),
        ));

    s.advance(400.ms());
    s.observe(near).debuff_immune.assert_true();
    s.observe(far).debuff_immune.assert_false();
    s.observe(c).debuff_immune.assert_false();

    // Laguna Blade R3 on sheltered Axe L15 (+60% Scepter MR): exact 194 damage (verified live 7029).
    let m_lag = s.checkpoint();
    s.hero(lina).cast_on(Ab::LAGUNA_BLADE, near).until_cast();
    s.advance(0.4.s());
    s.observe_damage_since(m_lag, near)
        .by_ability(Ab::LAGUNA_BLADE)
        .assert_eq(194);

    s.advance(2.5.s());
    s.observe(near).debuff_immune.assert_true();
    s.hero(c).move_to(arena_east(-100));
    s.advance(0.7.s());
    s.observe(near).debuff_immune.assert_false();

    // Gleipnir (+60 AoE -> 860u): move far to 840u -> now receives Scepter shelter!
    s.hero(c)
        .at(ARENA_WEST)
        .item("item_gungir")
        .refresh_hero(true, true);
    s.hero(far).at(arena_east(840)).hold();
    s.advance(100.ms());
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(400.ms());
    s.observe(far).debuff_immune.assert_true();
}

/// Dropping physical Aghanim's Scepter mid-channel cancels Scepter shelter while active channel ran +200% HoT.
#[test]
fn chen_hand_of_god_scepter_hot_boost_timeline_and_drop_scepter() {
    let (mut s, [c, ally, _foe]) = TestServer::arena([
        me().level(18)
            .learn(Ab::HAND_OF_GOD, 3)
            .item("item_ultimate_scepter")
            .passive(),
        Seat::rad(Hero::PUDGE)
            .east(300)
            .level(15)
            .item(Item::HEART)
            .passive(),
        pudge_at(1400).passive(),
    ])
    .build();

    s.set_hp(ally, 200);
    s.advance(100.ms());
    let hp0 = s.observe(ally).hp;
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(3.2.s());
    s.observe(ally).debuff_immune.assert_true();
    (s.observe(ally).hp - hp0).assert_in(Interval::data(
        "HoG R3 Scepter 3.2s channel (400 burst + boosted HoT + Heart regen)",
        750..=1150,
    ));

    // Dropping physical Aghanim's Scepter mid-channel stops shelter immediately (live Dota 7029).
    s.hero(c).drop_item("item_ultimate_scepter", ARENA_WEST);
    s.advance(0.6.s());
    s.observe(ally).debuff_immune.assert_false();
}

// =============================================================================
// 6. Cross-Mechanics & Edge Cases (TP Scroll, Backpack Swap, Aegis, Refresher)
// =============================================================================

/// Cross-mechanics for Chen:
/// - Casting Anoint on a convert does NOT interrupt Chen's TP Scroll channel, whereas casting
///   Penitence interrupts Chen's TP channel.
/// - Refresher Orb double Hand of God bursts twice immediately.
/// - Aegis reincarnation preserves Chen's converts.
#[test]
fn chen_cross_mechanics_tp_channel_refresher_and_aegis() {
    let (mut s, [c, ally, foe]) = TestServer::arena([
        me().level(18)
            .learn(Ab::PENITENCE, 4)
            .learn(Ab::HOLY_PERSUASION, 4)
            .learn(Ab::HAND_OF_GOD, 3)
            .item("item_tpscroll")
            .item("item_refresher")
            .item(Item::AEGIS)
            .passive(),
        Seat::rad(Hero::PUDGE)
            .east(250)
            .level(15)
            .item(Item::HEART)
            .passive(),
        lina_at(600).passive(),
    ])
    .build();

    let k = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(150));
    persuade(&mut s, c, k);
    s.hero(c)
        .use_item_on("item_tpscroll", offset(ARENA_WEST, -6000, -4000))
        .until_cast();
    s.advance(0.2.s());
    s.unit(k).cast(Ab::ANOINT);
    s.advance(0.2.s());
    s.observe(k).ability(Ab::MARTYRDOM).level.assert_eq(1);
    // Issuing Stop cancels Chen's TP Scroll channel cleanly so Chen remains at ARENA_WEST after 3.5s.
    s.hero(c).stop();
    s.advance(3.5.s());
    s.observe(c).pos.assert_within(
        ARENA_WEST,
        Interval::data("TP canceled by Stop", fx(0)..=fx(20)),
    );

    // Refresher Orb double Hand of God bursts ally twice (400 + 400 = 800 + Heart regen).
    s.hero(c).item("item_mystic_staff").refresh_hero(true, true);
    s.set_hp(ally, 200);
    s.advance(100.ms());
    let hp0 = s.observe(ally).hp;
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.hero(c).use_item("item_refresher").until_cast();
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(100.ms());
    (s.observe(ally).hp - hp0).assert_in(Interval::data(
        "Double Hand of God R3 burst 800 + Heart regen",
        800..=920,
    ));

    // Aegis death & reincarnation preserves converts.
    s.hero(foe).hit(c, 5000, DamageKind::Pure);
    s.wait_for_death(c, 2.s());
    s.observe(k).alive.assert_true();
    s.advance(5.5.s());
    s.observe(c).alive.assert_true();
    s.observe(k).alive.assert_true();
}

/// Live Dota 7029: moving Kaya to backpack mid-flight of Penitence removes its +6% spell amp
/// on impact (`240` Pure dmg vs `254` when kept).
#[test]
fn chen_penitence_kaya_backpack_swap_mid_flight() {
    let (mut s, [c, foe]) = duel(
        me().level(18).learn(Ab::PENITENCE, 4).item(Item::KAYA),
        Seat::dire(Hero::ORACLE).east(750).level(7),
    );

    // Control (passes in both engines): Kaya kept in inventory -> R4 Penitence 240 * 1.06 = 254..255.
    let m_ctrl = s.checkpoint();
    s.hero(c).cast_on(Ab::PENITENCE, foe).until_cast();
    s.advance(0.8.s());
    s.observe_damage_since(m_ctrl, foe)
        .by_ability(Ab::PENITENCE)
        .assert_in(Interval::data(
            "Penitence R4 240 * 1.06 Kaya kept",
            254..=255,
        ));

    // Backpack-swap Kaya mid-flight of Penitence: live Dota 7029 deals 240.
    s.hero(c).refresh_hero(true, true);
    s.hero(foe).refresh_hero(true, true);
    let m_pen = s.checkpoint();
    s.hero(c).cast_on(Ab::PENITENCE, foe).until_cast();
    s.hero(c).move_item_to(Item::KAYA, ItemSlot::of::<6>());
    s.advance(0.8.s());
    s.observe_damage_since(m_pen, foe)
        .by_ability(Ab::PENITENCE)
        .assert_eq(240);
}

/// Chen dying mid-recall cancels pending Holy Persuasion recall (convert stays outside 600u).
#[test]
fn chen_holy_persuasion_chen_death_cancels_recall() {
    let (mut s, [c, _foe]) = duel(me().level(18).learn(Ab::HOLY_PERSUASION, 4), pudge_at(1400));
    let k = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(180));
    persuade(&mut s, c, k);
    s.unit(k).at(arena_east(1200)).hold();
    s.hero(c).refresh_hero(true, true);
    s.hero(c).cast_on(Ab::HOLY_PERSUASION, c).until_cast();
    s.advance(0.5.s());
    s.hero(c).suicide();
    s.wait_for_death(c, 2.s());
    s.advance(3.2.s());
    s.observe(k).pos.assert_outside(ARENA_WEST, fx(600));
}

/// Attacking a Penitence-debuffed target grants `modifier_chen_penitence_attack_speed_buff`,
/// which lingers after stopping attacks on live Dota 7029 (`dotaoss` clears it after 2 ticks).
#[test]
fn chen_penitence_attack_speed_buff_lingers_after_attack() {
    let (mut s, [c, ally, foe]) = TestServer::arena([
        me().level(18).learn(Ab::PENITENCE, 4).passive(),
        Seat::rad(Hero::SVEN).east(180).passive(),
        pudge_at(320).items([Item::HEART; 2]).passive(),
    ])
    .build();

    // Control: Penitence debuff lands on foe and ally's attack connects in both engines.
    s.hero(c)
        .cast_on(Ab::PENITENCE, foe)
        .until_effect(foe, Ef::PENITENCE);
    s.observe(foe).has_effect(Ef::PENITENCE).assert_true();
    let m_hit = s.checkpoint();
    s.hero(ally).attack(foe).until_hit_on(foe);
    s.hero(ally).stop();
    s.observe_damage_since(m_hit, foe)
        .by_attack()
        .assert_in(Interval::data(
            "Control: ally attack connected on Penitence target",
            40..=65,
        ));

    // Subject: attack speed buff lingers for exactly 2.0s on live Dota 7029 after stopping
    // attacks, independent of remaining Penitence duration (still ~5.7s left on Pudge).
    s.advance(200.ms());
    s.observe(ally)
        .has_effect(Ef::PENITENCE_ATTACK_SPEED)
        .assert_true();
    s.advance(1.0.s());
    s.observe(ally)
        .has_effect(Ef::PENITENCE_ATTACK_SPEED)
        .assert_true();
    s.advance(600.ms());
    s.observe(ally)
        .has_effect(Ef::PENITENCE_ATTACK_SPEED)
        .assert_true();
    s.advance(400.ms());
    s.observe(ally)
        .has_effect(Ef::PENITENCE_ATTACK_SPEED)
        .assert_false();
    s.observe(foe).has_effect(Ef::PENITENCE).assert_true();
}

/// Self-cast Holy Persuasion recall is NOT cancelled by enemy lane creep damage (only hero damage
/// cancels recall).
#[test]
fn chen_holy_persuasion_recall_not_cancelled_by_lane_creep_damage() {
    let (mut s, [c, _foe]) = duel(me().level(18).learn(Ab::HOLY_PERSUASION, 4), pudge_at(1400));

    let k = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(-150));
    persuade(&mut s, c, k);
    s.unit(k).at(arena_east(-1200)).hold();
    let enemy_creep = s.spawn_demo_melee_creep(c, Team::Dire, arena_east(-1100));
    s.unit(enemy_creep).hold();
    s.hero(c).refresh_hero(true, true);
    s.hero(c).cast_on(Ab::HOLY_PERSUASION, c).until_cast();
    s.advance(200.ms());
    s.unit(enemy_creep).attack(k).until_hit_on(k);
    s.unit(enemy_creep).hold();
    s.advance(3.2.s());
    s.observe(k).pos.assert_within(
        ARENA_WEST,
        Interval::data(
            "Convert arrives near Chen after taking lane creep hit",
            fx(0)..=fx(400),
        ),
    );
}

/// Anointed Zealot Martyrdom reflected by Lotus Orb does NOT kill the reflecting enemy hero.
#[test]
fn chen_martyrdom_vs_lotus_orb_keeps_reflector_alive() {
    let (mut s, [c, foe]) = duel(
        me().level(12).learn(Ab::HOLY_PERSUASION, 4),
        pudge_at(300).item(Item::LOTUS_ORB).items([Item::HEART; 2]),
    );
    let k = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(120));
    persuade(&mut s, c, k);
    s.unit(k).cast(Ab::ANOINT);
    s.advance(200.ms());

    s.hero(foe).use_item_on(Item::LOTUS_ORB, foe).until_cast();
    s.unit(k).cast_on(Ab::MARTYRDOM, foe);
    s.advance(1.0.s());
    s.observe(k).alive.assert_false();
    s.observe(foe).alive.assert_true();
}

/// Hand of God with Aghanim's Scepter grants Debuff Immunity to Chen's persuaded creeps inside 800u.
#[test]
fn chen_hand_of_god_scepter_grants_debuff_immunity_to_persuaded_creeps() {
    let (mut s, [c, _foe]) = duel(
        me().level(18)
            .skills(&[(Ab::HOLY_PERSUASION, 4), (Ab::HAND_OF_GOD, 3)])
            .scepter(),
        pudge_at(1600),
    );

    let k = s.spawn_demo_neutral_at(c, NeutralKind::Kobold, arena_east(200));
    persuade(&mut s, c, k);
    s.unit(k).hold();
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(300.ms());
    s.observe(k).debuff_immune.assert_true();
    s.hero(c).stop();
    s.advance(850.ms());
    s.observe(k).debuff_immune.assert_false();
}

/// Aghanim's Scepter Hand of God Debuff Immunity shelter aura lingers 0.5s after Chen stops
/// channeling on live Dota 7029 (`dotaoss` drops it after 2 ticks).
#[test]
fn chen_hand_of_god_scepter_shelter_aura_lingers_half_second() {
    let (mut s, [c, ally, _foe]) = TestServer::arena([
        me().level(18).learn(Ab::HAND_OF_GOD, 3).scepter().passive(),
        Seat::rad(Hero::AXE).east(300).passive(),
        pudge_at(1600).passive(),
    ])
    .build();

    // Control 1: ally is debuff-immune while Chen channels Scepter Hand of God.
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(300.ms());
    s.observe(ally).debuff_immune.assert_true();

    // Subject: at +250ms after stopping channel, aura lingers (debuff_immune == true).
    s.hero(c).stop();
    s.advance(250.ms());
    s.observe(ally).debuff_immune.assert_true();

    // Control 2: by +850ms after stopping channel, linger has expired in both engines.
    s.advance(600.ms());
    s.observe(ally).debuff_immune.assert_false();
}

/// Hand of God heals a banished ally (OD Astral Imprisonment) with both initial burst and HoT,
/// matching an unbanished twin control hero.
#[test]
fn chen_hand_of_god_heals_banished_ally_with_burst_and_hot() {
    let (mut s, [c, ally, ctrl, od]) = TestServer::arena([
        me().level(18).learn(Ab::HAND_OF_GOD, 3).passive(),
        Seat::rad(Hero::PUDGE).east(300).level(10).passive(),
        Seat::rad(Hero::PUDGE).offset(300, 200).level(10).passive(),
        Seat::dire(Hero::OBSIDIAN_DESTROYER)
            .east(500)
            .level(7)
            .learn(Ab::ASTRAL_IMPRISONMENT, 4)
            .passive(),
    ])
    .build();
    s.set_hp(ally, 100);
    s.set_hp(ctrl, 100);
    s.advance(100.ms());
    let hp_ban0 = s.observe(ally).hp;
    let hp_ctrl0 = s.observe(ctrl).hp;
    s.hero(od)
        .cast_on(Ab::ASTRAL_IMPRISONMENT, ally)
        .until_cast();
    s.advance(300.ms());
    s.hero(c).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(500.ms());
    (s.observe(ctrl).hp - hp_ctrl0.clone())
        .assert_in(Interval::data("ctrl +0.5s (400 burst + HoT)", 410..=430));
    (s.observe(ally).hp - hp_ban0.clone()).assert_in(Interval::data(
        "banished +0.5s (400 burst + HoT)",
        410..=430,
    ));
    s.advance(1.0.s());
    (s.observe(ctrl).hp - hp_ctrl0.clone()).assert_in(Interval::data("ctrl +1.5s", 455..=478));
    (s.observe(ally).hp - hp_ban0.clone()).assert_in(Interval::data("banished +1.5s", 455..=478));
    s.advance(1.0.s());
    (s.observe(ctrl).hp - hp_ctrl0).assert_in(Interval::data("ctrl +2.5s", 498..=522));
    (s.observe(ally).hp - hp_ban0).assert_in(Interval::data("banished +2.5s", 498..=522));
}

/// Live 7029: `modifier_chen_penitence_attack_speed_buff` is Basic-dispellable (`chen/definition.rs`
/// declares it with `buff(...)` which defaults `dispellable: false`).
#[test]
fn chen_penitence_attack_speed_buff_is_basic_dispellable() {
    let (mut s, [c, foe, ally]) = TestServer::arena([
        me().level(7).learn(Ab::PENITENCE, 4).passive(),
        Seat::dire(Hero::PUDGE)
            .east(400)
            .item(Item::HEART)
            .passive(),
        Seat::rad(Hero::AXE)
            .at(arena_offset(300, 100))
            .held()
            .no_auto_attack(),
    ])
    .build();

    s.hero(c)
        .cast_on(Ab::PENITENCE, foe)
        .until_effect(foe, Ef::PENITENCE);
    s.hero(ally)
        .attack(foe)
        .until_effect(ally, Ef::PENITENCE_ATTACK_SPEED);
    s.hero(ally).stop();
    s.observe(ally)
        .has_effect(Ef::PENITENCE_ATTACK_SPEED)
        .assert_true();

    // Basic Dispel on buffs removes Penitence attack speed buff in live Dota 7029 (check right
    // after dispel before the 2-tick renewal window lapses on its own).
    s.hero(ally).dispel(false, true);
    s.observe(ally)
        .has_effect(Ef::PENITENCE_ATTACK_SPEED)
        .assert_false();
}

/// Penitence's allied attack-speed buff (`modifier_chen_penitence_attack_speed_buff`) does NOT
/// trigger while an ally is merely chasing a Penitenced target from outside attack range; it
/// applies only once the ally enters attack wind-up.
#[test]
fn chen_penitence_attack_speed_buff_waits_for_attack_windup_while_chasing() {
    let (mut s, [c, ally, foe]) = TestServer::arena([
        me().level(18).learn(Ab::PENITENCE, 4).passive(),
        Seat::rad(Hero::SVEN).east(100).passive(),
        pudge_at(700).items([Item::HEART; 2]).passive(),
    ])
    .build();

    s.hero(c)
        .cast_on(Ab::PENITENCE, foe)
        .until_effect(foe, Ef::PENITENCE);
    s.observe(foe).has_effect(Ef::PENITENCE).assert_true();

    // Order melee Sven (600u away, outside 150u melee attack range) to attack Penitenced Pudge.
    let m_chase = s.checkpoint();
    s.hero(ally).attack(foe);

    // While chasing from outside attack range (+200ms and +600ms), Sven is actively moving toward
    // Pudge (still > 250u away) and must NOT receive `modifier_chen_penitence_attack_speed_buff`.
    s.advance(200.ms());
    s.observe(ally).pos.assert_outside(arena_east(100), fx(30));
    s.observe(ally).pos.assert_outside(arena_east(700), fx(300));
    s.observe(ally)
        .has_effect(Ef::PENITENCE_ATTACK_SPEED)
        .assert_false();

    s.advance(400.ms());
    s.observe(ally).pos.assert_outside(arena_east(100), fx(150));
    s.observe(ally).pos.assert_outside(arena_east(700), fx(250));
    s.observe(ally)
        .has_effect(Ef::PENITENCE_ATTACK_SPEED)
        .assert_false();

    // Once Sven closes into melee reach and enters attack wind-up (before the hit even lands),
    // the buff applies.
    s.wait_for_effect(ally, Ef::PENITENCE_ATTACK_SPEED, 3.s());
    s.observe(ally)
        .has_effect(Ef::PENITENCE_ATTACK_SPEED)
        .assert_true();
    s.observe(ally).pos.assert_within(
        arena_east(700),
        Interval::data("Sven reached melee attack reach of Pudge", fx(0)..=fx(220)),
    );
    s.observe_damage_since(m_chase, foe)
        .by_attack()
        .assert_eq(0);
}

mod dotaoss_only;
mod legacy_non_vscript;

fn chen_against(foe: Seat, skills: &[(Ab, u8)], item: Item) -> (TestServer, [SeatHandle; 2]) {
    TestServer::arena([
        Seat::rad(Hero::CHEN)
            .level(18)
            .skills(skills)
            .item(item)
            .held()
            .no_auto_attack(),
        foe.held().no_auto_attack(),
    ])
    .build()
}

/// "Heals all allied heroes on the map as well as all units under Chen's control": his own
/// illusions are such units, an ally's are not.
#[test]
fn hand_of_god_heals_chens_own_illusions() {
    let (mut s, [chen, _]) = chen_against(
        Seat::dire(Hero::SVEN).east(1500),
        &[(Ab::HAND_OF_GOD, 3)],
        Item::MANTA,
    );
    s.hero(chen).use_item(Item::MANTA).until_cast();
    s.advance(300.ms());
    let image = s.illusion(chen, 0);
    s.unit(image).hold();
    s.set_hp(image, 100);
    s.hero(chen).cast(Ab::HAND_OF_GOD).until_cast();
    s.advance(100.ms());

    s.observe(image).hp.assert_in(Interval::data(
        "100 + the 400 of rank 3 + a few ticks of regeneration",
        500..=508,
    ));
}

/// The first living Dire unit made from `key`, as `viewer` sees it.
fn foe_from(s: &TestServer, viewer: SeatHandle, key: &str) -> UnitHandle {
    s.find_units(viewer, |unit| {
        unit.team == Team::Dire
            && unit.hp > 0
            && unit.template.and_then(UnitTemplateId::key) == Some(key)
    })[0]
}

/// `npc_dota_unit_undying_zombie` cannot be dominated (`CanBeDominated` 0).
#[test]
fn holy_persuasion_refuses_a_tombstone_zombie() {
    let (mut s, [chen, undying]) = chen_against(
        Seat::dire(Hero::UNDYING)
            .east(450)
            .level(18)
            .skills(&[(Ab::TOMBSTONE, 4)]),
        &[(Ab::HOLY_PERSUASION, 4)],
        Item::HEART,
    );
    s.hero(undying)
        .cast_on(Ab::TOMBSTONE, arena_offset(500, 100))
        .until_cast();
    s.advance(600.ms());
    let zombie = foe_from(&s, chen, "npc_dota_unit_undying_zombie");
    s.hero(chen)
        .try_cast_on(Ab::HOLY_PERSUASION, zombie)
        .allow_rejected();
    s.advance(1.5.s());

    s.observe(chen)
        .ability(Ab::HOLY_PERSUASION)
        .cooldown
        .assert_eq(0.s());

    // Control: a plain enemy lane creep can be persuaded.
    let creep = s.spawn_demo_melee_creep(chen, Team::Dire, arena_east(400));
    s.unit(creep).hold();
    s.advance(100.ms());
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, creep)
        .until_cast();
    s.observe(chen)
        .ability(Ab::HOLY_PERSUASION)
        .cooldown
        .assert_gt(0.s());
}

/// `npc_dota_necronomicon_warrior_3` takes the same refusal from `npc_dota_necronomicon_warrior_1`.
#[test]
fn helm_of_the_dominator_refuses_a_book_of_the_dead_warrior() {
    let (mut s, [chen, sven]) = chen_against(
        Seat::dire(Hero::SVEN)
            .east(500)
            .neutral(4, "item_demonicon", None),
        &[],
        Item::HELM_OF_THE_DOMINATOR,
    );
    s.hero(sven).use_neutral().until_cast();
    s.advance(200.ms());
    let warrior = foe_from(&s, chen, "npc_dota_necronomicon_warrior_3");
    s.hero(chen)
        .try_use_item_on(Item::HELM_OF_THE_DOMINATOR, warrior)
        .allow_rejected();
    s.advance(900.ms());

    s.observe(chen)
        .item(Item::HELM_OF_THE_DOMINATOR)
        .cooldown
        .assert_eq(0.s());

    // Control: a plain enemy lane creep can be dominated.
    let creep = s.spawn_demo_melee_creep(chen, Team::Dire, arena_east(400));
    s.unit(creep).hold();
    s.advance(100.ms());
    s.hero(chen)
        .use_item_on(Item::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.observe(chen)
        .item(Item::HELM_OF_THE_DOMINATOR)
        .cooldown
        .assert_gt(0.s());
}

/// Unsummoning a convert kills it: the Mud Golem splits into its two Shard Golems, Chen's now.
#[test]
#[ignore = "pv3 RED: an unsummoned convert vanishes without dying"]
fn a_mud_golem_chen_unsummons_splits_into_shards() {
    let (mut s, [chen, _]) = chen_against(
        Seat::dire(Hero::SVEN).east(1500),
        &[(Ab::HOLY_PERSUASION, 4)],
        Item::HEART,
    );
    let golem = s.spawn_demo_neutral_at(chen, NeutralKind::MudGolem, arena_offset(250, 0));
    s.advance(100.ms());
    s.hero(chen)
        .cast_on(Ab::HOLY_PERSUASION, golem)
        .until_cast();
    s.unit(golem).hold();
    s.advance(4.s());
    s.hero(chen)
        .refresh_hero(true, true)
        .cast_on(Ab::HOLY_PERSUASION, golem)
        .until_cast();
    s.advance(200.ms());

    let shards = s.find_units(chen, |unit| {
        unit.hp > 0
            && unit.team == Team::Radiant
            && unit.neutral_creep == Some(NeutralKind::MudGolemSplit.id())
    });
    assert_eq!(shards.len(), 2, "Shard Golems of an unsummoned Mud Golem");
}

/// A Centaur Conqueror's bounty is 49 to 54 gold, rolled for a persuasion as for a kill.
#[test]
#[ignore = "pv3 RED: Holy Persuasion always pays the greatest bounty"]
fn holy_persuasion_pays_a_rolled_bounty() {
    let (mut s, [chen, _]) = chen_against(
        Seat::dire(Hero::SVEN).east(1500),
        &[(Ab::HOLY_PERSUASION, 4)],
        Item::HEART,
    );
    let paid: Vec<i32> = (0..12)
        .map(|_| {
            let khan =
                s.spawn_demo_neutral_at(chen, NeutralKind::CentaurKhan, arena_offset(250, 0));
            s.advance(100.ms());
            let before = s.player(chen).gold();
            s.hero(chen)
                .refresh_hero(true, true)
                .cast_on(Ab::HOLY_PERSUASION, khan)
                .until_cast();
            let paid = s.player(chen).gold() - before;
            s.hero(chen).destroy(khan);
            paid
        })
        .collect();

    assert!(
        paid.iter().any(|&gold| gold < 54),
        "gold of 12 persuaded Centaur Conquerors of 49 to 54: {paid:?}"
    );
}

/// Chen beside Lone Druid, an ally, and the druid's Spirit Bear.
fn chen_beside_a_bear() -> (TestServer, SeatHandle, UnitHandle) {
    let (mut s, [chen, druid, _]) = TestServer::arena([
        Seat::rad(Hero::CHEN)
            .level(18)
            .skills(&[(Ab::DIVINE_FAVOR, 4), (Ab::HAND_OF_GOD, 3)])
            .held()
            .no_auto_attack(),
        Seat::rad(Hero::LONE_DRUID)
            .east(300)
            .held()
            .no_auto_attack(),
        Seat::dire(Hero::SVEN).east(1500).held().no_auto_attack(),
    ])
    .build();
    s.hero(druid).cast(Ab::SPIRIT_BEAR).until_cast();
    let bear = s.summoned(druid, Ab::SPIRIT_BEAR, "npc_dota_lone_druid_bear1", 0);
    s.unit(bear).hold();
    (s, chen, bear)
}

/// Live, an ally's Spirit Bear is one of the "allied heroes" the spell heals.
#[test]
fn hand_of_god_heals_an_allys_spirit_bear() {
    let (mut s, chen, bear) = chen_beside_a_bear();
    s.set_hp(bear, 100);
    s.hero(chen).cast(Ab::HAND_OF_GOD).until_cast();
    s.observe(bear).hp.assert_in(Interval::data(
        "100 + the 400 of rank 3 + a few ticks of regeneration",
        500..=508,
    ));
}

/// Live, the aura reaches allied heroes and what Chen controls, not the lane's creeps.
#[test]
fn divine_favors_aura_leaves_lane_creeps_alone() {
    let (mut s, chen, _) = chen_beside_a_bear();
    let creep = s.spawn_demo_melee_creep(chen, Team::Radiant, arena_offset(200, 200));
    s.unit(creep).hold();
    s.set_hp(creep, 100);
    s.advance(10.s());
    s.observe(creep).hp.assert_in(Interval::data(
        "100 + 10 seconds of a melee creep's own half a point",
        100..=110,
    ));
}
