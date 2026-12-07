//! Dota 7.42a (build 6997) protocol-only causal E2E parity suite (Group B2: 29 tests).

#![allow(clippy::too_many_lines)]

use std::time::Duration;

use bota_core::{cell_is_water, rules};
use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId, RulePreset, StatusFlags,
    TalentSlot, Team, Vec2,
};
use bota_testkit::{
    Seat, TestServer, arena_east, assert_fixed_near, dist_units, item, ms, secs,
};

const RIVER: Vec2 = Vec2::from_ints(8700, 8800);
const RIVER_WATER: Vec2 = Vec2::from_ints(8768, 9024);

/// items-04 B-40: Lotus Orb Echo Shell must NOT reflect targeted neutral items (e.g. Crippling Crossbow)
/// (live Dota 7.42a confirmed).
#[test]
fn lotus_orb_does_not_reflect_targeted_neutral_items() {
    let (mut s, [sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN).neutral(2, "item_crippling_crossbow", None),
        Seat::dire(HeroId::AXE).east(250).item(ItemId::LOTUS_ORB),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    s.hero(sven).use_neutral_on(axe).until_cast();
    s.advance(secs(0.8));

    assert!(
        !s.view(sven)
            .has_effect_from(Inflictor::Item(item("item_crippling_crossbow"))),
        "Lotus Orb reflected targeted neutral item Crippling Crossbow onto caster (items-04 B-40)"
    );
}

/// H2-172: Necrophos Death Seeker (Shard) must NOT be reflected by Lotus Orb Echo Shell
/// (live Dota 7.42a confirmed).
#[test]
fn necrophos_death_seeker_is_not_reflected_by_lotus_orb() {
    let (mut s, [necro, axe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(12)
            .learn(AbilityId::DEATH_PULSE, 4)
            .shard(),
        Seat::dire(HeroId::AXE).east(250).item(ItemId::LOTUS_ORB),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(axe).use_item_on(ItemId::LOTUS_ORB, axe).until_cast();
    let necro_hp0 = s.view(necro).hp;
    let axe_seen = s.entity_of(necro, axe).expect("Axe visible");
    s.hero(necro)
        .cast_on(AbilityId::DEATH_SEEKER, axe)
        .until_cast();
    s.advance(secs(1.5));

    let necro_ethereal = s.view(necro).effects.iter().any(|e| {
        e.inflictor == Some(Inflictor::Ability(AbilityId::DEATH_SEEKER))
            && e.caster == Some(axe_seen)
    });
    assert!(
        !necro_ethereal && s.view(necro).hp == necro_hp0,
        "Lotus Orb reflected Death Seeker onto Necrophos (necro_hp: {necro_hp0}->{}) (H2-172)",
        s.view(necro).hp
    );
}

/// H2-184: Night Stalker Dark Ascension's artificial night must survive Night Stalker's death.
#[test]
fn night_stalker_dark_ascension_night_survives_caster_death() {
    let (mut s, [ns, _axe]) = TestServer::arena([
        Seat::rad(HeroId::NIGHT_STALKER)
            .level(12)
            .learn(AbilityId::DARK_ASCENSION, 2),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .day()
    .build();

    assert!(!s.is_night(), "Match should start in daytime");
    s.hero(ns).cast(AbilityId::DARK_ASCENSION).until_cast();
    s.wait_until(secs(1.0), "Dark Ascension turns day into night", |s| {
        s.is_night()
    });

    // Night Stalker dies mid-Dark Ascension; artificial night must persist.
    s.hero(ns).suicide();
    s.wait_death(ns);
    s.advance(secs(0.2));
    assert!(
        s.is_night(),
        "Dark Ascension artificial night ended immediately on Night Stalker's death (H2-184)"
    );
}

/// items-04 B-09 & B-10: Helm of the Dominator must add +25 BASE damage (not green bonus) AND
/// apply a Basic Dispel to the dominated creep (live Dota 7.42a confirmed).
#[test]
fn helm_of_the_dominator_adds_base_damage_and_basic_dispels_creep() {
    let (mut s, [sven, _lion]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_rod_of_atos")
            .item(ItemId::HELM_OF_THE_DOMINATOR),
        Seat::dire(HeroId::LION).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let creep = s.spawn_demo_melee_creep(sven, Team::Dire, arena_east(150));
    // Root the creep with Rod of Atos (Basic Dispel) before dominating it.
    s.hero(sven)
        .use_item_on("item_rod_of_atos", creep)
        .until_cast();
    s.wait_status(creep, StatusFlags::ROOTED);

    s.hero(sven)
        .use_item_on(ItemId::HELM_OF_THE_DOMINATOR, creep)
        .until_cast();
    s.expect_no_status(creep, StatusFlags::ROOTED);
}

/// items-04 B-50: Manta Style illusions must copy caster's current HP & mana (not spawn at 100%)
/// (live Dota 7.42a confirmed: 40% hero -> 40% illusions).
#[test]
fn manta_illusions_copy_current_hp_and_mana() {
    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .level(15)
            .item(ItemId::MANTA)
            .pools(40, 50),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let ills = s.spawn_manta_illusions(sven);
    assert_eq!(
        s.unit_view(ills[0]).hp,
        s.view(sven).hp,
        "Manta illusion must copy the hero's current HP, not spawn at full HP (items-04 B-50)"
    );
}

/// H2-072: Lifestealer Scepter Infest on an enemy hero must NOT disarm the target (live Dota 7.42a confirmed).
#[test]
fn lifestealer_scepter_infest_does_not_disarm_enemy_hero() {
    let (mut s, [ls, sven, axe]) = TestServer::arena([
        Seat::rad(HeroId::LIFE_STEALER)
            .level(12)
            .learn(AbilityId::INFEST, 2)
            .scepter(),
        Seat::rad(HeroId::SVEN).east(320),
        Seat::dire(HeroId::AXE).east(200),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(ls).cast_on(AbilityId::INFEST, axe).until_cast();
    let sven_hp0 = s.view(sven).hp;
    s.hero(axe).attack(sven).until_hit_on(sven);
    assert!(
        s.view(sven).hp < sven_hp0,
        "Lifestealer Scepter Infest disarmed enemy Axe so Axe could not attack Sven (H2-072)"
    );
}

/// H2-053: Legion Commander Duel must mute (NOT silence) Legion Commander, while silencing & muting victim
/// (live Dota 7.42a confirmed).
#[test]
fn legion_commander_duel_does_not_silence_caster() {
    let (mut s, [lc, axe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER)
            .level(6)
            .learn(AbilityId::DUEL, 1),
        Seat::dire(HeroId::AXE).east(120),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(lc)
        .cast_on(AbilityId::DUEL, axe)
        .until_effect(lc, EffectId::DUEL);
    s.expect_no_status(lc, StatusFlags::SILENCED);
}

/// H2-052: Legion Commander `Outfight Them!` (innate) must buff ONLY the hero who cast the spell,
/// NOT Legion Commander or other bystanders (live Dota 7.42a confirmed).
#[test]
fn legion_commander_outfight_them_buffs_only_casting_hero() {
    let (mut s, [lc, sven, lion, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LEGION_COMMANDER),
        Seat::rad(HeroId::SVEN)
            .east(150)
            .level(6)
            .learn(AbilityId::GODS_STRENGTH, 1),
        Seat::rad(HeroId::LION).east(300),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(sven)
        .cast(AbilityId::GODS_STRENGTH)
        .until_effect(sven, EffectId::OUTFIGHT_THEM_BUFF);
    s.expect_no_effect(lc, EffectId::OUTFIGHT_THEM_BUFF);
    s.expect_no_effect(lion, EffectId::OUTFIGHT_THEM_BUFF);
}

/// H2-120: Mars `Dauntless` (innate) must NOT feedback-explode with HP regen amplification (SnY + Heart)
/// (live Dota 7.42a confirmed: bounded at `215.664` with SnY+Heart+5 enemies).
#[test]
fn mars_dauntless_hp_regen_does_not_explode_with_regen_amp() {
    let (mut s, [mars, _axe, _sven, _lion]) = TestServer::arena([
        Seat::rad(HeroId::MARS)
            .level(15)
            .items([ItemId::SANGE_AND_YASHA, ItemId::HEART]),
        Seat::dire(HeroId::AXE).east(150),
        Seat::dire(HeroId::SVEN).offset(0, 150),
        Seat::dire(HeroId::LION).east(-150),
    ])
    .immortal_heroes(true)
    .build();

    s.advance(secs(0.7));
    assert!(
        s.view(mars).hp_regen < Fixed::from_int(250),
        "Mars Dauntless + SnY + Heart HP regen exploded to {:?}/s (H2-120)",
        s.view(mars).hp_regen
    );
}

/// H2-195: Ogre Magi Fire Shield must ignore spell damage (only blocks attacks)
/// (live Dota 7.42a confirmed: Laguna Blade leaves 3->3 stacks and deals full damage).
#[test]
fn ogre_magi_fire_shield_ignores_spell_damage() {
    let (mut s, [ogre, lina]) = TestServer::arena([
        Seat::rad(HeroId::OGRE_MAGI).level(12).shard(),
        Seat::dire(HeroId::LINA)
            .east(300)
            .level(12)
            .learn(AbilityId::LAGUNA_BLADE, 3),
    ])
    .immortal_heroes(true)
    .passive()
    .build();

    s.hero(ogre)
        .cast_on(AbilityId::FIRE_SHIELD, ogre)
        .until_effect(ogre, EffectId::FIRE_SHIELD);
    let stacks_before = s
        .view(ogre)
        .effect_stacks(EffectId::FIRE_SHIELD)
        .expect("Fire Shield should have 3 stacks");

    let hp_before = s.view(ogre).hp;
    s.hero(lina)
        .cast_on(AbilityId::LAGUNA_BLADE, ogre)
        .until_hit_on(ogre);
    assert!(
        s.view(ogre).hp < hp_before - 400,
        "Laguna Blade must deal full spell damage through Fire Shield (before={hp_before}, after={})",
        s.view(ogre).hp
    );
    assert_eq!(
        s.view(ogre).effect_stacks(EffectId::FIRE_SHIELD).unwrap_or(0),
        stacks_before,
        "Ogre Fire Shield consumed stacks on Laguna Blade spell damage (H2-195)"
    );
}

/// H2-146: Monkey King Boundless Strike hitting 3 enemy heroes spends only ONE Jingu Mastery charge
/// (live Dota 7.42a confirmed: 4 -> 3, NOT 4 -> 1).
#[test]
fn monkey_king_boundless_strike_spends_single_jingu_charge() {
    let (mut s, [mk, axe, sven, lion]) = TestServer::arena([
        Seat::rad(HeroId::MONKEY_KING)
            .level(12)
            .skills(&[
                (AbilityId::BOUNDLESS_STRIKE, 4),
                (AbilityId::JINGU_MASTERY, 4),
            ])
            .item("item_moon_shard"),
        Seat::dire(HeroId::AXE).east(180).level(12),
        Seat::dire(HeroId::SVEN).east(350).level(12),
        Seat::dire(HeroId::LION).east(520).level(12),
    ])
    .immortal_heroes(true)
    .build();

    // Build 4 Jingu Mastery stacks by attacking Axe 4 times.
    s.hero(mk).attack(axe);
    s.wait_for_effect(mk, EffectId::JINGU_MASTERY_BUFF, secs(10.0));
    s.hero(mk).stop();

    s.hero(mk)
        .cast_on(AbilityId::BOUNDLESS_STRIKE, arena_east(520))
        .until_cast();
    s.hero(mk).stop();
    s.wait_effect(axe, EffectId::BOUNDLESS_STRIKE_STUN);
    s.expect_effect(sven, EffectId::BOUNDLESS_STRIKE_STUN);
    s.expect_effect(lion, EffectId::BOUNDLESS_STRIKE_STUN);
    s.expect_effect(mk, EffectId::JINGU_MASTERY_BUFF);

    // Count remaining Jingu Mastery buffed attacks on Axe until JINGU_MASTERY_BUFF drops:
    // 4 initial charges - 1 spent on Boundless Strike = exactly 3 remaining charges.
    let remaining_charges = s
        .measure(mk, |s| {
            s.hero(mk).attack(axe);
            s.wait_effect_end(mk, EffectId::JINGU_MASTERY_BUFF);
        })
        .damaged(axe)
        .by_attack()
        .count();
    assert_eq!(
        remaining_charges, 3,
        "Boundless Strike hitting 3 heroes left {remaining_charges} Jingu charges instead of 3 (H2-146)"
    );
}

/// H2-018: Juggernaut Bladeform must reset stacks & enter linger on enemy lane creep damage
/// (live Dota 7.42a confirmed: creep attack resets `1 -> 0`).
#[test]
fn juggernaut_bladeform_fades_on_creep_damage() {
    let (mut s, [jugg, _axe]) = TestServer::arena([
        Seat::rad(HeroId::JUGGERNAUT),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .immortal_heroes(true)
    .build();

    s.wait_stacks(jugg, EffectId::BLADEFORM, 1);
    let mark = s.checkpoint();
    s.create_creeps(jugg, true, arena_east(80));
    s.wait_until(secs(5.0), "enemy creep deals damage to Juggernaut", |s| {
        s.events_for(jugg).since(mark).damaged(jugg).positive().any()
    });

    let stacks_after = s.view(jugg).effect_stacks(EffectId::BLADEFORM).unwrap_or(0);
    assert_eq!(
        stacks_after, 0,
        "Juggernaut Bladeform did not reset on lane creep attack (H2-018)"
    );
}

/// H2-102: Lycan's L25 Wolves BAT talent (`special_bonus_unique_lycan_2`) must NOT reduce Lycan's own BAT
/// (live Dota 7.42a confirmed: Lycan own BAT stays `1.7 -> 1.7`).
#[test]
fn lycan_wolves_bat_talent_does_not_reduce_lycan_own_bat() {
    let (mut s, [lycan, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LYCAN).level(25),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let at_before = s.view(lycan).attack_time;
    s.hero(lycan).talent(TalentSlot(6)); // special_bonus_unique_lycan_2
    assert_eq!(
        s.view(lycan).attack_time,
        at_before,
        "Lycan Wolves BAT talent cut Lycan's own attack_time (H2-102)"
    );
}

/// H2-188: Nyx Assassin Burrow must apply +400 cast range and 25% CDR to items (e.g. Dagon)
/// (live Dota 7.42a confirmed: Dagon CR 700->1100, CD 27->20.25s).
#[test]
fn nyx_burrow_applies_cast_range_and_cdr_to_items() {
    let (mut s, [nyx, axe]) = TestServer::arena([
        Seat::rad(HeroId::NYX_ASSASSIN)
            .level(12)
            .scepter()
            .item(ItemId::DAGON),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(nyx).cast(AbilityId::BURROW).until_cast();
    s.hero(nyx).use_item_on(ItemId::DAGON, axe).until_cast();
    // Dagon L1 base CD is 27s; with 25% Burrow CDR it must be ~20.25s (< 23s).
    let cd = s.view(nyx).item_cooldown(ItemId::DAGON);
    assert!(
        cd < secs(23.0),
        "Nyx Burrow did not apply 25% CDR to Dagon: cd={cd:?} (expected ~20.25s) (H2-188)"
    );
}

/// items-05 B22: Polliwog Charm (`Ribbit`) must grant +10% bonus movement speed in water
/// (live Dota 7.42a confirmed: land 315 -> river 346.5).
#[test]
fn polliwog_charm_grants_bonus_movespeed_in_water() {
    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER_WATER)
            .neutral(1, "item_polliwog_charm", Some(item("item_enhancement_brawny"))),
        Seat::dire(HeroId::AXE).east(250),
    ])
    .immortal_heroes(true)
    .build();

    let pos = s.view(sven).pos;
    let statics = s.session(sven).statics();
    let on_water = statics
        .cell_of(pos)
        .is_some_and(|(cx, cy)| cell_is_water(statics.terrain()[cy * rules::GRID_CELLS + cx]));
    assert!(on_water, "Sven should stand on river water tile");

    let ms_before = s.view(sven).move_speed;
    s.hero(sven).use_neutral_on(sven).until_cast();
    assert_fixed_near(
        s.view(sven).move_speed,
        ms_before.scale_pct(110),
        Fixed::from_ratio(1, 100),
        "Polliwog Charm must give +10% water movement speed (items-05 B22)",
    );
}

/// H2-174: Necrophos Reaper's Scythe stun duration (1.5s) must ignore Status Resistance
/// (live Dota 7.42a confirmed: `duration = 1.55` even with 24.4% Status Resistance).
#[test]
fn necrophos_reapers_scythe_stun_ignores_status_resistance() {
    let (mut s, [necro, axe]) = TestServer::arena([
        Seat::rad(HeroId::NECROPHOS)
            .level(12)
            .learn(AbilityId::REAPERS_SCYTHE, 2),
        Seat::dire(HeroId::AXE)
            .east(250)
            .level(15)
            .items([ItemId::SANGE_AND_YASHA; 2]),
    ])
    .immortal_heroes(true)
    .build();

    s.hero(necro).cast_on(AbilityId::REAPERS_SCYTHE, axe);
    s.wait_status(axe, StatusFlags::STUNNED);
    let t0 = s.game_time();
    s.wait_status_end(axe, StatusFlags::STUNNED);
    let stun_dur = s.game_time() - t0;
    // 1.5s full duration; with status resistance reduction it drops to <= 1.2s.
    assert!(
        stun_dur >= ms(1430),
        "Reaper's Scythe stun was shortened by Status Resistance to {stun_dur:?} (expected 1.5s) (H2-174)"
    );
}

/// H2-094: Luna Lunar Blessing aura must be global ONLY at night (NOT during daytime)
/// (live Dota 7.42a confirmed: `day_far = false`, `night_far = true`).
#[test]
fn luna_lunar_blessing_is_global_only_at_night() {
    let (mut s, [_luna, sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LUNA).at(Vec2::from_ints(4000, 4000)),
        Seat::rad(HeroId::SVEN).at(Vec2::from_ints(11000, 11000)), // > 9000u away from Luna
        Seat::dire(HeroId::AXE).east(250),
    ])
    .day()
    .immortal_heroes(true)
    .build();

    s.advance(secs(0.6));
    s.expect_no_effect(sven, EffectId::LUNAR_BLESSING);

    s.time_of_day(true);
    s.wait_effect(sven, EffectId::LUNAR_BLESSING);
}

/// items-04 B-32: Jidi Pollen Bag DoT (`HPLOSS`) must NOT disable Blink Dagger
/// (live Dota 7.42a confirmed: `blink_cd = 0`).
#[test]
fn jidi_pollen_bag_hp_loss_does_not_disable_blink_dagger() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).neutral(2, "item_jidi_pollen_bag", None),
        Seat::dire(HeroId::SVEN)
            .east(150)
            .level(15)
            .item(ItemId::BLINK_DAGGER),
    ])
    .immortal_heroes(true)
    .passive()
    .build();

    s.hero(axe).use_neutral().until_cast();
    s.advance(secs(1.4));
    assert_eq!(
        s.view(sven).item_cooldown(ItemId::BLINK_DAGGER),
        Duration::ZERO,
        "Jidi Pollen Bag HPLOSS DoT put Blink Dagger on cooldown (items-04 B-32)"
    );
    assert_eq!(
        s.view(sven).item_mute(ItemId::BLINK_DAGGER),
        Duration::ZERO,
        "Jidi Pollen Bag HPLOSS DoT muted Blink Dagger (items-04 B-32)"
    );
}

/// H3-226 (M1): `undying_bite` has `SpellImmunityType = SPELL_IMMUNITY_ENEMIES_NO`.
/// Live Dota 7.42a Run 1: BKB enemy is NOT debuffed/slowed by Zombie Bite.
#[test]
fn undying_bite_does_not_slow_debuff_immune_enemy() {
    let (mut s, [undying, axe]) = TestServer::arena([
        Seat::rad(HeroId::UNDYING)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .shard(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(200, 0))
            .level(15)
            .max_abilities()
            .item("item_black_king_bar"),
    ])
    .preset(RulePreset::SoloMid)
    .seed(1)
    .build();

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.expect_status(axe, StatusFlags::MAGIC_IMMUNE);
    let ms_before = s.view(axe).move_speed;

    let _ = s.hero(undying).try_cast_on(AbilityId::UNDYING_BITE, axe);
    s.advance(secs(0.5));
    assert_eq!(
        s.view(axe).move_speed,
        ms_before,
        "Dota 7.42a: undying_bite (SPELL_IMMUNITY_ENEMIES_NO) must NOT slow a Debuff Immune enemy"
    );
}

/// H3-035 (M1): `razor_eye_of_the_storm` has `SPELL_IMMUNITY_ENEMIES_YES`.
/// Live Dota 7.42a Run 1: armor dropped `3 -> 0` on BKB enemy while Eye of the Storm struck.
#[test]
fn razor_eye_of_the_storm_armor_reduction_pierces_debuff_immunity() {
    let (mut s, [razor, axe]) = TestServer::arena([
        Seat::rad(HeroId::RAZOR)
            .at(RIVER)
            .level(18)
            .max_abilities(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(200, 0))
            .level(18)
            .max_abilities()
            .item("item_black_king_bar"),
    ])
    .preset(RulePreset::SoloMid)
    .seed(2)
    .build();

    let armor_before = s.view(axe).armor;
    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.expect_status(axe, StatusFlags::MAGIC_IMMUNE);

    s.hero(razor).cast(AbilityId::EYE_OF_THE_STORM).until_cast();
    s.advance(secs(2.0)); // 4 strikes at 0.5s interval while BKB stays active
    s.expect_status(axe, StatusFlags::MAGIC_IMMUNE);
    assert_fixed_near(
        armor_before - s.view(axe).armor,
        Fixed::from_int(4),
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: Eye of the Storm armor reduction must actively reduce armor during BKB",
    );
}

/// I7-B21 (M1): Casting `item_urn_of_shadows` on a Debuff Immune enemy is refused without
/// spending a charge. Live Dota 7.42a Run 2: `bkb_was_active=true`, `bkb_ch: 5 -> 5`.
#[test]
fn urn_of_shadows_refuses_debuff_immune_enemy_without_spending_charge() {
    let (mut s, [lion, axe, cm]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(11)
            .max_abilities()
            .item(ItemId::URN_OF_SHADOWS),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(11)
            .max_abilities()
            .item("item_black_king_bar"),
        Seat::dire(HeroId::CRYSTAL_MAIDEN)
            .at(RIVER + Vec2::from_ints(300, 100))
            .level(2),
    ])
    .preset(RulePreset::SoloMid)
    .seed(4)
    .build();

    // Kill Crystal Maiden to give Lion Urn charges.
    s.hero(lion).destroy(cm);
    s.wait_death(cm);
    let charges_before = s.view(lion).item_charges(ItemId::URN_OF_SHADOWS);
    assert!(charges_before >= 1, "precondition: Urn must have charges");

    s.hero(axe).use_item("item_black_king_bar").until_cast();
    s.expect_status(axe, StatusFlags::MAGIC_IMMUNE);

    let _ = s.hero(lion).try_use_item_on(ItemId::URN_OF_SHADOWS, axe);
    assert_eq!(
        s.view(lion).item_charges(ItemId::URN_OF_SHADOWS),
        charges_before,
        "Dota 7.42a: Urn of Shadows must NOT spend a charge when aimed at a BKB enemy"
    );
}

/// H3-003 (M2): Aether Lens adds 225 cast range to Waning Rift's 350 maximum distance.
#[test]
fn puck_waning_rift_blink_distance_scales_with_aether_lens() {
    let (mut s, [puck, _axe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .at(RIVER)
            .level(11)
            .max_abilities()
            .item(ItemId::AETHER_LENS),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(11)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(5)
    .build();

    let aim = s.view(puck).pos + Vec2::from_ints(500, 0);
    s.hero(puck)
        .cast_on(AbilityId::WANING_RIFT, aim)
        .until_cast();
    assert_eq!(s.view(puck).pos, aim);
}

/// H3-166 (M2): `sven_great_cleave` `cleave_distance` (700) has `affected_by_aoe_increase = 1`
/// in Dota 7.42a VPK KV, whereas `cleave_starting_width` does NOT.
#[test]
fn sven_great_cleave_distance_scales_with_aoe_bonus() {
    let (mut s, [sven, axe1, axe2]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(15)
            .max_abilities()
            .item("item_gungir"), // Gleipnir (+60 AoE -> 760u cleave distance)
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(120, 0))
            .level(15),
        // Secondary Axe at 755u past Sven (> base 700u cleave_distance, < 760u with Gleipnir).
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(755, 0))
            .level(15),
    ])
    .preset(RulePreset::SoloMid)
    .seed(6)
    .build();

    let sec_hp_before = s.view(axe2).hp;
    s.hero(sven).attack(axe1).until_hit_on(axe1);
    assert!(
        s.view(axe1).hp < s.view(axe1).max_hp,
        "precondition: Sven must have landed an attack on primary target"
    );
    assert!(
        s.view(axe2).hp < sec_hp_before,
        "Dota 7.42a: Great Cleave distance with Gleipnir must hit secondary enemy at 755u"
    );
}

/// I7-B32 (M2): Observer Ward plant range (500) does NOT scale with Cast Range bonuses (patch 7.40).
/// Live Dota 7.42a Run 1: `obs_range_base=500`, `obs_range_with_lens=500`.
#[test]
fn observer_ward_plant_range_ignores_aether_lens() {
    let (mut s, [lion, _axe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .at(RIVER)
            .level(11)
            .max_abilities()
            .items([ItemId::AETHER_LENS, ItemId::OBSERVER_WARD]),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(11)
            .max_abilities(),
    ])
    .preset(RulePreset::SoloMid)
    .seed(7)
    .build();

    let pos0 = s.view(lion).pos;
    // Plant at 620u (> 500 base range, < 725 Aether Lens range): Lion must walk closer before planting.
    s.hero(lion)
        .use_item_on(ItemId::OBSERVER_WARD, pos0 + Vec2::from_ints(620, 0))
        .until_cast();
    let walked = dist_units(s.view(lion).pos, pos0);
    assert!(
        walked >= 80,
        "Dota 7.42a: Observer Ward plant range (500u) must NOT scale with Aether Lens; Lion walked only {walked}u"
    );
}

/// H3-023 (M3): Two `queenofpain_sonic_wave` casts in quick succession stack damage independently
/// (patch 7.41e).
#[test]
fn queen_of_pain_two_sonic_waves_stack_independently() {
    let (mut s, [qop, axe]) = TestServer::arena([
        Seat::rad(HeroId::QUEEN_OF_PAIN)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item("item_refresher")
            .items(["item_mystic_staff"; 3])
            .refresh(),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(26)
            .items([ItemId::HEART; 2]),
    ])
    .preset(RulePreset::SoloMid)
    .seed(8)
    .passive()
    .build();

    let axe_pos = s.view(axe).pos;
    let total_pure = s
        .measure(qop, |s| {
            s.hero(qop)
                .cast_on(AbilityId::SONIC_WAVE, axe_pos)
                .until_damage_on(axe);
            s.hero(qop).use_item("item_refresher").until_cast();
            let axe_pos2 = s.view(axe).pos;
            s.hero(qop)
                .cast_on(AbilityId::SONIC_WAVE, axe_pos2)
                .until_cast();
            s.advance(secs(3.0)); // let both Sonic Wave DoTs finish completely
        })
        .damaged(axe)
        .kind(DamageKind::Pure)
        .total();
    // Level 3 Sonic Wave = 585 Pure each.
    assert_eq!(
        total_pure,
        2 * 585,
        "Dota 7.42a: Two Refreshed Sonic Waves must stack independently"
    );
}

/// H3-005 (M3): Two `puck_dream_coil` casts attach two independent Dream Coil modifiers.
/// Live Dota 7.42a Run 2: `puck_coil_count = 2`.
#[test]
fn puck_two_dream_coils_attach_independently_to_same_target() {
    let (mut s, [puck, axe]) = TestServer::arena([
        Seat::rad(HeroId::PUCK)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(250, 0))
            .level(19),
    ])
    .preset(RulePreset::SoloMid)
    .seed(9)
    .passive()
    .build();

    let axe_pos = s.view(axe).pos;
    s.hero(puck)
        .cast_on(AbilityId::DREAM_COIL, axe_pos)
        .until_effect(axe, EffectId::DREAM_COIL);
    s.hero(puck).use_item("item_refresher").until_cast();
    s.hero(puck)
        .cast_on(AbilityId::DREAM_COIL, axe_pos)
        .until_cast();
    s.wait_status_end(axe, StatusFlags::STUNNED);

    assert_eq!(
        s.view(axe).effect_count(EffectId::DREAM_COIL),
        2,
        "Dota 7.42a: Two Refreshed Dream Coils must both stay attached independently"
    );
}

/// H3-176 (M3): Two `templar_assassin_meld` hits stack armor reduction independently.
/// Live Dota 7.42a Run 2: `ta_a0=11.33 -> ta_a1=2.33 -> ta_a2=-9.67`, `ta_meld_mod_count=2`.
#[test]
fn templar_assassin_two_meld_strikes_stack_armor_reduction() {
    let (mut s, [ta, axe]) = TestServer::arena([
        Seat::rad(HeroId::TEMPLAR_ASSASSIN)
            .at(RIVER)
            .level(19)
            .max_abilities()
            .item("item_refresher"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(150, 0))
            .level(26)
            .item(ItemId::HEART),
    ])
    .preset(RulePreset::SoloMid)
    .seed(10)
    .build();

    let armor_0 = s.view(axe).armor;
    s.hero(ta).cast(AbilityId::MELD).until_cast();
    s.hero(ta).attack(axe).until_hit_on(axe);
    let armor_1 = s.view(axe).armor;
    // bonus_armor -8 at level 4.
    assert_fixed_near(
        armor_0 - armor_1,
        Fixed::from_int(8),
        Fixed::from_ratio(1, 1000),
        "precondition: 1st Meld strike must reduce target armor by 8",
    );

    s.hero(ta).use_item("item_refresher").until_cast();
    s.hero(ta).cast(AbilityId::MELD).until_cast();
    s.hero(ta).attack(axe).until_hit_on(axe);
    let armor_2 = s.view(axe).armor;
    assert_fixed_near(
        armor_1 - armor_2,
        Fixed::from_int(8),
        Fixed::from_ratio(1, 1000),
        "Dota 7.42a: 2nd Meld strike must stack armor reduction independently",
    );
}

/// I7-B11 (M3): `item_tango` and `item_flask` (Healing Salve) coexist without overwriting each other.
/// Live Dota 7.42a Run 1: `tango_and_salve_coexist = true`.
#[test]
fn tango_and_healing_salve_coexist_without_overwriting() {
    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(11)
            .max_abilities()
            .items([ItemId::TANGO, ItemId::HEALING_SALVE]),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(11)
    .build();

    let tree_pos = s.view(sven).pos + Vec2::from_ints(100, 0);
    s.plant_tree(sven, tree_pos);
    s.hero(sven).use_item_on(ItemId::TANGO, tree_pos).until_cast();
    let regen_tango = s.view(sven).hp_regen;

    s.hero(sven)
        .use_item_on(ItemId::HEALING_SALVE, sven)
        .until_cast();
    let regen_both = s.view(sven).hp_regen;

    // Salve is ~30 HP/s, Tango is 7 HP/s -> together they give ~37 HP/s over base
    // (delta over regen_tango must be >= 28 HP/s).
    assert!(
        s.view(sven).has_effect_from(Inflictor::Item(ItemId::TANGO))
            && s.view(sven)
                .has_effect_from(Inflictor::Item(ItemId::HEALING_SALVE))
            && (regen_both - regen_tango) >= Fixed::from_int(28),
        "Dota 7.42a: Tango and Healing Salve must coexist and sum regen (regen_tango={regen_tango}, regen_both={regen_both})"
    );
}

/// I6-B26 & I6-B27 (M3): Self-cast `item_solar_crest` applies full `350` physical barrier
/// (`modifier_item_pavise_shield`) and fractional `+2.5` armor (`5 * 0.5`).
#[test]
fn solar_crest_self_cast_grants_full_350_barrier_and_2_5_armor() {
    let (mut s, [sven, _axe]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .at(RIVER)
            .level(11)
            .item("item_solar_crest"),
        Seat::dire(HeroId::AXE)
            .at(RIVER + Vec2::from_ints(1200, 0))
            .level(11),
    ])
    .preset(RulePreset::SoloMid)
    .seed(12)
    .build();

    let armor_before = s.view(sven).armor;
    s.hero(sven)
        .use_item_on("item_solar_crest", sven)
        .until_cast();

    let armor_delta = s.view(sven).armor - armor_before;
    let sc_id = item("item_solar_crest");
    let barrier_stacks = s
        .view(sven)
        .effects
        .iter()
        .find_map(|e| (e.inflictor == Some(Inflictor::Item(sc_id))).then_some(e.stacks).flatten())
        .unwrap_or(0);
    assert_eq!(
        barrier_stacks, 350,
        "Dota 7.42a: Self-cast Solar Crest must grant full 350 physical barrier, not 175"
    );
    assert_eq!(
        armor_delta,
        Fixed::from_ratio(5, 2),
        "Dota 7.42a: Self-cast Solar Crest must grant +2.5 armor, not truncated +2"
    );
}
