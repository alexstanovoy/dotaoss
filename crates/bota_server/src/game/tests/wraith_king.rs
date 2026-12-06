//! Wraith King (`npc_dota_hero_skeleton_king`) Dota 7.42 end-to-end tests.

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, DamageKind, EffectId, Fixed, HeroId, ItemId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, give_item_key, give_spell_block, grant_scepter, grant_shard, spawn_creep,
    stats_of,
};
use crate::game::{Dispel, DispelPower, Entity, InstantAttackSpec, Modifier, World, wire_id};
use bota_core::heroes::wraith_king::data::SKELETON_KING_HELLFIRE_BLAST_V as HELLFIRE_BLAST_V;

fn wk_arena(enemy_offset: i32) -> HeroTestFixture {
    HeroTestFixture::new(HeroId::WRAITH_KING, enemy_offset)
}

fn set_wk_skills(f: &mut HeroTestFixture, hero_level: u8, q: u8, w: u8, e: u8, r: u8) {
    let skills: Vec<u8> = f
        .world
        .abilities
        .get(f.hero)
        .map(|book| {
            book.slots
                .iter()
                .map(|slot| match slot.id {
                    AbilityId::WRAITHFIRE_BLAST => q,
                    AbilityId::BONE_GUARD => w,
                    AbilityId::MORTAL_STRIKE => e,
                    AbilityId::REINCARNATION => r,
                    _ => slot.level,
                })
                .collect()
        })
        .unwrap_or_default();
    f.set_level_and_skills(f.hero, hero_level, &skills);
}

fn learn_slot(world: &mut World, hero: Entity, slot: u8) {
    let book = world.abilities.get_mut(hero).expect("book");
    book.talents = book.talents.with(TalentSlot(slot));
    world.refresh_stats();
}

fn wk_skeletons(world: &World, wk: Entity) -> Vec<Entity> {
    world
        .timed_summons
        .iter()
        .filter(|s| s.owner == wk && s.ability == AbilityId::BONE_GUARD && world.alive(s.entity))
        .map(|s| s.entity)
        .collect()
}

#[test]
fn wraithfire_blast_projectile_stun_dot_slow_skeleton_focus_and_talents() {
    let mut f = wk_arena(360);
    set_wk_skills(&mut f, 15, 4, 4, 0, 0);
    // Disarm both heroes so auto-attacks do not alter HP during projectile flight and DoT ticks.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(400)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(400)),
    );
    f.world.refresh_stats();

    let ms_before = stats_of(&f.world, f.foe).move_speed;

    // Cast Q (Wraithfire Blast L4: 140 impact dmg, 1.8s stun, 2.0s -20% slow + 80 Magical DPS).
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    let impact = f.step_hits(25, f.foe); // 0.35s cast point (11 ticks) + 360u @ 1200 speed (9 ticks)

    assert!(f.world.held(f.foe), "target must be stunned on impact");
    assert!(f.has_effect(f.foe, EffectId::WRAITHFIRE_BLAST_DOT));
    assert!(stats_of(&f.world, f.foe).move_speed < ms_before);
    // A level-one Pudge resists 27% (25% base, 0.125% for each of his 16 intelligence): 140 -> 102.2.
    assert_eq!(impact, [103], "L4 Wraithfire Blast impact");

    // During the 1.8s (54-tick) stun, no DoT ticks fire yet.
    assert!(
        f.step_hits(54, f.foe).is_empty(),
        "Wraithfire Blast DoT must not tick while the 1.8s stun is still running"
    );
    assert!(
        f.has_effect(f.foe, EffectId::WRAITHFIRE_BLAST_DOT),
        "Wraithfire Blast 2.0s DoT must remain active after the stun expires"
    );

    // Step 65 more ticks for the two 1.0s post-stun DoT ticks (80 Magical each -> 58.4).
    assert_eq!(
        f.step_hits(65, f.foe),
        [59, 59],
        "L4 Wraithfire Blast DoT over 2.0s after stun ends"
    );
    assert!(!f.has_effect(f.foe, EffectId::WRAITHFIRE_BLAST_DOT));

    // Spawn 2 Bone Guard skeletons and verify Wraithfire Blast orders them onto the target and
    // grants EffectId::WRAITHFIRE_BLAST_SKELETON_BUFF (+25 AS, +25 MS).
    f.world.spawn_wk_skeletons(f.hero, f.mid, 3, 2, None);
    let skels = wk_skeletons(&f.world, f.hero);
    assert_eq!(skels.len(), 2);
    let skel_as_before = stats_of(&f.world, skels[0]).attack_speed;
    let skel_ms_before = stats_of(&f.world, skels[0]).move_speed;

    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.world.fire_wraithfire_blast(f.hero, f.foe, 3);
    for &s in &skels {
        assert!(f.has_effect(s, EffectId::WRAITHFIRE_BLAST_SKELETON_BUFF));
        assert_eq!(f.world.target_of(s), Some(f.foe));
        assert_eq!(
            stats_of(&f.world, s).attack_speed,
            skel_as_before + Fixed::from_int(25)
        );
        assert!(stats_of(&f.world, s).move_speed > skel_ms_before);
    }

    // L10 left talent (slot 0: +2s Wraithfire Blast Slow/Damage Duration: 2s -> 4s = 120 ticks)
    // and L15 right talent (slot 3: +0.4s Stun Duration: 1.8s -> 2.2s = 66 ticks).
    learn_slot(&mut f.world, f.hero, 0);
    learn_slot(&mut f.world, f.hero, 3);
    assert_eq!(
        f.world
            .lv_ticks(f.hero, &HELLFIRE_BLAST_V.blast_dot_duration, 3),
        120
    );
    assert_eq!(
        f.world
            .lv_ticks(f.hero, &HELLFIRE_BLAST_V.blast_stun_duration, 3),
        66
    );

    // Linken's / SpellBlock absorbs Wraithfire Blast on impact.
    for s in skels {
        f.world.despawn(s);
    }
    f.step(15);
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Strong);
    assert!(!f.has_effect(f.foe, EffectId::WRAITHFIRE_BLAST_DOT));
    give_spell_block(&mut f.world, f.foe);
    f.world.abilities.get_mut(f.hero).unwrap().slots[0].cooldown = 0;
    f.cast(0, 0, Target::Unit(wire_id(f.foe)));
    f.step(25);
    assert!(!f.has_effect(f.foe, EffectId::WRAITHFIRE_BLAST_DOT));
}

#[test]
fn bone_guard_charge_accumulation_summon_respawn_once_and_l20_min_spawn_talent() {
    let mut f = wk_arena(1500);
    set_wk_skills(&mut f, 20, 0, 4, 0, 0);
    assert_eq!(f.world.bone_guard_charges(f.hero), 0);

    // 1 creep kill = 0.5 charge (0 full charges); 2nd creep kill = 1 charge.
    let c1 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(120, 0));
    let c2 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(140, 0));
    f.world.kill_by_hp_removal(f.hero, c1);
    assert_eq!(f.world.bone_guard_charges(f.hero), 0);
    f.world.kill_by_hp_removal(f.hero, c2);
    assert_eq!(f.world.bone_guard_charges(f.hero), 1);

    // Enemy hero kill grants +2 charges (1 -> 3).
    let enemy_hero = f.spawn_seated(2, Team::Dire, HeroId::LION, (200, 0));
    f.world.kill_by_hp_removal(f.hero, enemy_hero);
    assert_eq!(f.world.bone_guard_charges(f.hero), 3);

    // While Broken, killing creeps grants 0 charges.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, Some(f.foe), None, Some(90)),
    );
    f.world.refresh_stats();
    let c3 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(120, 0));
    let c4 = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(140, 0));
    f.world.kill_by_hp_removal(f.hero, c3);
    f.world.kill_by_hp_removal(f.hero, c4);
    assert_eq!(f.world.bone_guard_charges(f.hero), 3);
    f.world
        .take_modifier(f.hero, ModifierKind::Broken, Some(f.foe));
    f.world.refresh_stats();

    // Casting Bone Guard consumes the 3 charges and spawns 3 skeletons.
    f.cast(0, 1, Target::None);
    f.step(8);
    assert_eq!(f.world.bone_guard_charges(f.hero), 0);
    let skels = wk_skeletons(&f.world, f.hero);
    assert_eq!(skels.len(), 3);

    // Skeleton inherits Vampiric Spirit lifesteal and deals +15 bonus damage at L4 Bone Guard.
    let skel = skels[0];
    assert!(
        stats_of(&f.world, skel).lifesteal_pct >= 30,
        "skeleton must inherit Vampiric Spirit lifesteal"
    );
    assert_eq!(stats_of(&f.world, skel).damage, 29 + 15);

    // Killing a skeleton the first time triggers its 1-time 3.0s (90 ticks) reincarnation:
    // while respawning it is out_of_world + invulnerable, then stands up at full HP after 90 ticks.
    f.world
        .push_hit(Some(f.foe), skel, 5000, DamageKind::Pure, None);
    f.step(1);
    assert!(
        f.world.alive(skel),
        "skeleton must survive first death to reincarnate"
    );
    assert!(stats_of(&f.world, skel).out_of_world);
    assert!(stats_of(&f.world, skel).invulnerable);

    f.step(92);
    assert!(!stats_of(&f.world, skel).out_of_world);
    assert_eq!(f.hp(skel), f.max_hp(skel));

    // Killing the same skeleton a second time kills it permanently.
    f.world
        .push_hit(Some(f.foe), skel, 5000, DamageKind::Pure, None);
    f.step(1);
    assert!(
        !f.world.alive(skel),
        "skeleton must die permanently on second death"
    );

    // With 0 charges and no L20 talent, Bone Guard cast is refused; with L20 left talent
    // (slot 4: +5 min_skeleton_spawn), casting at 0 charges spawns 5 skeletons.
    for s in wk_skeletons(&f.world, f.hero) {
        f.world.despawn(s);
    }
    f.world.abilities.get_mut(f.hero).unwrap().slots[1].cooldown = 0;
    assert!(!f.world.cast_bone_guard(f.hero, 3));
    learn_slot(&mut f.world, f.hero, 4);
    assert!(f.world.cast_bone_guard(f.hero, 3));
    assert_eq!(wk_skeletons(&f.world, f.hero).len(), 5);
}

#[test]
fn mortal_strike_cooldown_crit_shard_pure_curse_lifesteal_and_l25_cd_talent() {
    let mut f = wk_arena(150);
    set_wk_skills(&mut f, 25, 0, 0, 4, 0);
    grant_shard(&mut f.world, f.hero);
    // Disarm both heroes so we control exact attacks via `perform_instant_attack`.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();

    // Wound Wraith King so we can measure Vampiric Spirit heal from both the crit and the Shard curse.
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(500);
    let foe_hp_before = f.hp(f.foe);

    // 1. Off-cooldown Mortal Strike L4 guarantees a 280% critical hit, puts slot 2 on 5.0s (150 ticks)
    //    cooldown, and with Shard applies EffectId::MORTAL_STRIKE_CURSE for 3.0s (90 ticks).
    f.world
        .perform_instant_attack(InstantAttackSpec::with_procs(f.hero, f.foe));
    let crit_hits = f.step_hits(1, f.foe);
    let crit_dealt = foe_hp_before - f.hp(f.foe);
    assert_eq!(
        crit_hits,
        [bota_core::Damage::fixed(crit_dealt).ceil()],
        "one blow, nothing mended in its tick"
    );
    assert!(
        crit_dealt >= Fixed::from_int(220),
        "expected L4 Mortal Strike 280% crit damage, got {crit_dealt}"
    );
    let cd = f.world.abilities.get(f.hero).unwrap().slots[2].cooldown;
    assert_eq!(cd, 150);
    assert!(f.has_effect(f.foe, EffectId::MORTAL_STRIKE_CURSE));

    // 2. While on cooldown, a follow-up attack is a plain 100% hit.
    let foe_hp_mid = f.hp(f.foe);
    f.world
        .perform_instant_attack(InstantAttackSpec::with_procs(f.hero, f.foe));
    f.step(1);
    let plain_dealt = foe_hp_mid - f.hp(f.foe);
    assert!(
        plain_dealt.mul_ratio(2, 1) < crit_dealt,
        "attack while Mortal Strike is on cooldown must not crit: plain={plain_dealt}, crit={crit_dealt}"
    );

    // 3. After 3.0s (90 ticks total), the Shard curse expires and deals 75% of the initial crit
    //    damage as Pure damage, healing Wraith King via Vampiric Spirit lifesteal.
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(500);
    let curse = f.step_hits(90, f.foe);
    assert!(!f.has_effect(f.foe, EffectId::MORTAL_STRIKE_CURSE));
    assert_eq!(
        curse,
        [bota_core::Damage::fixed(crit_dealt.scale_pct(75)).ceil()],
        "75% of the crit's {crit_dealt} as Pure curse damage"
    );
    assert!(
        f.hp(f.hero) > Fixed::from_int(520),
        "Mortal Strike Shard curse must heal WK via Vampiric Spirit lifesteal"
    );

    // 4. L25 right talent (slot 7: -2s Mortal Strike Cooldown: 5.0s -> 3.0s = 90 ticks).
    learn_slot(&mut f.world, f.hero, 7);
    assert_eq!(
        f.world
            .ability_cooldown(f.hero, AbilityId::MORTAL_STRIKE, 4),
        90
    );
}

#[test]
fn vampiric_spirit_lifesteal_wraith_delay_and_scepter_ally_aura() {
    let mut f = wk_arena(200);
    // 0. Freshly spawned Level 1 Wraith King naturally has VAMPIRIC_SPIRIT at level 1 (20% lifesteal),
    //    and retains it after Cheat::ResetHero.
    assert_eq!(
        f.world.carried_level(f.hero, AbilityId::VAMPIRIC_SPIRIT),
        1,
        "freshly spawned L1 WK must have innate VAMPIRIC_SPIRIT at level 1"
    );
    assert_eq!(stats_of(&f.world, f.hero).lifesteal_pct, 20);
    f.world.cheats = true;
    f.world.cheat(
        bota_proto::SlotId(0),
        Some(f.hero),
        bota_proto::Cheat::ResetHero,
        &mut Vec::new(),
    );
    assert_eq!(
        f.world.carried_level(f.hero, AbilityId::VAMPIRIC_SPIRIT),
        1,
        "ResetHero must keep innate VAMPIRIC_SPIRIT at level 1"
    );
    assert_eq!(stats_of(&f.world, f.hero).lifesteal_pct, 20);

    // Keep Reincarnation unlearned (level 0) so lethal damage triggers Wraith Delay.
    set_wk_skills(&mut f, 12, 0, 0, 0, 0);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(500)),
    );
    f.world.refresh_stats();

    // 1. Lifesteal scales with hero level (20 + 0.5 * 12 = 26%) and +8% L10 right talent (slot 1 -> 34%).
    assert_eq!(stats_of(&f.world, f.hero).lifesteal_pct, 26);
    learn_slot(&mut f.world, f.hero, 1);
    assert_eq!(stats_of(&f.world, f.hero).lifesteal_pct, 34);

    // 2. Lethal damage puts Wraith King into Wraith Delay at 1 HP for 4.5s (4.25 + 0.25*(12/6) = 135 ticks)
    //    with +55 AS, +20% MS, phased movement, and basic dispel.
    let base_as = stats_of(&f.world, f.hero).attack_speed;
    f.world
        .push_hit(Some(f.foe), f.hero, 10_000, DamageKind::Pure, None);
    f.step(1);

    assert!(
        f.world.alive(f.hero),
        "WK must survive fatal damage in Wraith Delay"
    );
    assert_eq!(f.hp(f.hero), Fixed::ONE);
    assert!(f.world.has_wraith_delay(f.hero));
    assert_eq!(
        stats_of(&f.world, f.hero).attack_speed,
        base_as + Fixed::from_int(55)
    );
    assert!(stats_of(&f.world, f.hero).phased);

    // Additional lethal hits during Wraith Delay keep WK at 1 HP.
    f.world
        .push_hit(Some(f.foe), f.hero, 5_000, DamageKind::Pure, None);
    f.step(1);
    assert!(f.world.alive(f.hero));
    assert_eq!(f.hp(f.hero), Fixed::ONE);

    // When Wraith Delay expires, WK dies credited to the original killer (`f.foe`).
    f.step(145);
    assert!(
        !f.world.alive(f.hero),
        "WK must die when Wraith Delay expires"
    );
    assert_eq!(f.world.seats[1].kills, 1);

    // 3. With Scepter on a living Wraith King, an allied hero dying within 1200 radius enters
    //    Wraith Delay (+55 AS, +20% MS, +1.0s duration).
    let mut f2 = wk_arena(300);
    set_wk_skills(&mut f2, 12, 0, 0, 0, 0);
    grant_scepter(&mut f2.world, f2.hero);
    let ally = f2.spawn_seated(2, Team::Radiant, HeroId::SVEN, (400, 0));
    let ally_as_before = stats_of(&f2.world, ally).attack_speed;

    f2.world
        .push_hit(Some(f2.foe), ally, 10_000, DamageKind::Pure, None);
    f2.step(1);
    assert!(
        f2.world.alive(ally) && f2.world.has_wraith_delay(ally),
        "allied hero in WK Scepter aura must enter Wraith Delay on fatal damage"
    );
    assert_eq!(
        stats_of(&f2.world, ally).attack_speed,
        ally_as_before + Fixed::from_int(55)
    );

    // 4. Break disables only Vampiric Spirit's lifesteal: a Broken WK still turns himself and,
    // with his Scepter, an ally in his aura into a wraith (Build 6997 note: "Break only
    // disables the passive lifesteal component").
    let mut f3 = wk_arena(200);
    set_wk_skills(&mut f3, 12, 0, 0, 0, 0);
    grant_scepter(&mut f3.world, f3.hero);
    let ally3 = f3.spawn_seated(2, Team::Radiant, HeroId::SVEN, (400, 0));
    f3.world.put_modifier(
        f3.hero,
        Modifier::new(ModifierKind::Broken, Some(f3.foe), None, Some(200)),
    );
    f3.world.refresh_stats();
    assert_eq!(
        f3.world.vampiric_spirit_lifesteal_pct(f3.hero),
        0,
        "Break disables the lifesteal"
    );
    f3.world
        .push_hit(Some(f3.foe), ally3, 10_000, DamageKind::Pure, None);
    f3.step(1);
    assert!(
        f3.world.alive(ally3) && f3.world.has_wraith_delay(ally3),
        "an allied hero in a Broken Scepter WK's aura still enters Wraith Delay"
    );
    f3.world
        .push_hit(Some(f3.foe), f3.hero, 10_000, DamageKind::Pure, None);
    f3.step(1);
    assert!(
        f3.world.alive(f3.hero) && f3.world.has_wraith_delay(f3.hero),
        "a Broken WK still enters Wraith Delay on fatal damage"
    );
}

#[test]
fn reincarnation_passive_and_self_cast_slow_skeletons_aegis_priority_scepter_and_l25_blast() {
    let mut f = wk_arena(300);
    set_wk_skills(&mut f, 25, 4, 4, 4, 3);
    f.set_level_and_skills(f.foe, 25, [0, 0, 0, 0]);
    // Give WK an Aegis as well: Reincarnation must trigger BEFORE Aegis is consumed!
    give_item_key(&mut f.world, f.hero, 0, "item_aegis");
    // Learn L25 left talent (slot 6: Reincarnation Casts Wraithfire Blast).
    learn_slot(&mut f.world, f.hero, 6);
    grant_scepter(&mut f.world, f.hero);

    // Scepter reduces L3 Reincarnation cooldown by 10s (120s -> 110s = 3300 ticks).
    assert_eq!(
        f.world
            .ability_cooldown(f.hero, AbilityId::REINCARNATION, 3),
        3300
    );

    // 1. Lethal damage triggers Reincarnation: slows `f.foe` (`REINCARNATE_SLOW`), spawns 4
    //    skeletons on `f.foe`, fires Wraithfire Blast at `f.foe`, leaves Aegis untouched, and
    //    revives WK at full HP/mana after 3.0s (90 ticks) with 0 deaths credited.
    f.world
        .push_hit(Some(f.foe), f.hero, 10_000, DamageKind::Pure, None);
    f.step(1);

    assert!(!f.world.alive(f.hero), "WK is reincarnating off the map");
    assert_eq!(f.world.seats[0].deaths, 0, "Reincarnation is not a death");
    assert!(
        f.world.inventory.get(f.hero).unwrap().slots[0]
            .as_ref()
            .is_some_and(|s| s.id == ItemId::AEGIS),
        "Aegis must not be consumed when Reincarnation triggers"
    );
    assert!(f.has_effect(f.foe, EffectId::REINCARNATE_SLOW));
    assert_eq!(wk_skeletons(&f.world, f.hero).len(), 4);

    // Step 15 ticks so the L25 Reincarnation Wraithfire Blast projectile lands on `f.foe`.
    f.step(15);
    assert!(
        f.world.held(f.foe),
        "L25 Reincarnation Wraithfire Blast must stun foe"
    );

    // Finish the 3.0s (90 ticks) reincarnation timer: WK stands back up at full HP.
    f.step(80);
    assert!(
        f.world.alive(f.hero),
        "WK must rise after 3.0s Reincarnation"
    );
    assert_eq!(f.hp(f.hero), f.max_hp(f.hero));
    assert!(!f.world.has_wraith_delay(f.hero));

    // 2. Active self-cast Reincarnation (`Target::None` or `Target::Unit(wire_id(f.hero))`):
    //    rejects targeting another ally (`RejectReason::WrongTargetKind`), charges nearby enemy
    //    Magic Stick, sets cooldown, and never leaves WK with negative mana while dead.
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::SVEN, (250, 0));
    f.world.refresh_sight();
    {
        let slot = &mut f.world.abilities.get_mut(f.hero).unwrap().slots[4];
        slot.level = 1; // L1 Reincarnation costs 220 mana
        slot.cooldown = 0;
    }
    assert_eq!(
        f.world.validate_order(
            bota_proto::SlotId(0),
            None,
            &bota_proto::Order::Cast {
                slot: bota_proto::AbilitySlot(4),
                target: Target::Unit(wire_id(ally)),
            },
        ),
        Err(bota_proto::RejectReason::WrongTargetKind),
        "Reincarnation must reject targeting another ally"
    );
    assert_eq!(
        f.world.validate_order(
            bota_proto::SlotId(0),
            None,
            &bota_proto::Order::Cast {
                slot: bota_proto::AbilitySlot(4),
                target: Target::None,
            },
        ),
        Ok(())
    );
    assert_eq!(
        f.world.validate_order(
            bota_proto::SlotId(0),
            None,
            &bota_proto::Order::Cast {
                slot: bota_proto::AbilitySlot(4),
                target: Target::Unit(wire_id(f.hero)),
            },
        ),
        Ok(())
    );

    give_item_key(&mut f.world, f.foe, 0, "item_magic_stick");
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Strong);
    assert!(!f.has_effect(f.foe, EffectId::REINCARNATE_SLOW));

    assert!(f.world.begin_ability(
        f.hero,
        bota_proto::AbilitySlot(4),
        Target::Unit(wire_id(f.hero)),
    ));
    assert!(f.has_effect(f.foe, EffectId::REINCARNATE_SLOW));
    assert_eq!(f.world.seats[0].respawn_left, 90);
    assert!(
        f.world.mana.get(f.hero).unwrap().mana >= Fixed::ZERO,
        "WK mana must never be negative after self-cast Reincarnation"
    );
    assert!(f.world.abilities.get(f.hero).unwrap().slots[4].cooldown > 0);
    assert_eq!(
        f.world.inventory.get(f.foe).unwrap().slots[0]
            .as_ref()
            .unwrap()
            .charges,
        1,
        "nearby visible enemy Magic Stick must gain 1 charge on self-cast Reincarnation"
    );
}

#[test]
fn idle_bone_guard_skeletons_do_not_acquire_an_invisible_hero() {
    let mut f = wk_arena(3000);
    set_wk_skills(&mut f, 20, 0, 4, 0, 0);
    let lion = f.spawn_seated(2, Team::Dire, HeroId::LION, (200, 0));
    f.world.kill_by_hp_removal(f.hero, lion);
    assert_eq!(f.world.bone_guard_charges(f.hero), 2);
    f.world.all_vision = false;
    let sven = f.spawn_seated(3, Team::Dire, HeroId::SVEN, (350, 0));
    let invis = ModifierKind::StatMod {
        effect: EffectId::SHADOW_BLADE_INVIS,
        stackable: false,
        delta: bota_core::StatDelta::ZERO,
        flags: bota_core::ModFlags::INVISIBLE,
    };
    f.world
        .put_modifier(sven, Modifier::new(invis, None, None, Some(600)));
    f.world.refresh_stats();
    assert!(stats_of(&f.world, sven).hides);

    f.cast(0, 1, Target::None);
    f.step(20);
    let skels = wk_skeletons(&f.world, f.hero);
    assert_eq!(skels.len(), 2);
    for &skel in &skels {
        f.world.set_order(skel, crate::game::UnitOrder::Idle);
    }
    f.step(2);
    for &skel in &skels {
        assert!(f.pos(skel).within(f.pos(sven), Fixed::from_int(600)));
        assert!(
            matches!(
                f.world.orders.get(skel).map(|o| o.current),
                Some(crate::game::UnitOrder::Idle)
            ),
            "an idle skeleton must not be sent after an invisible hero"
        );
    }

    f.world
        .remove_modifiers_where(sven, crate::game::RemovalReason::Expired, |held| {
            held.kind.effect_id() == EffectId::SHADOW_BLADE_INVIS
        });
    f.step(5);
    assert!(
        skels
            .iter()
            .any(|&skel| f.world.target_of(skel) == Some(sven)),
        "an idle skeleton acquires the hero once it is seen"
    );
}
