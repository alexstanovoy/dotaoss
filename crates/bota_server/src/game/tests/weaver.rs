//! End-to-end simulation tests for Weaver (`npc_dota_hero_weaver`, Dota 7.42).

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, Attribute, DamageKind, EffectId, Fixed, HeroId, Inflictor, ItemId,
    Order, SlotId, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{
    HeroTestFixture, damage_from, give_item, grant_scepter, grant_shard, spawn_creep, stats_of,
};
use crate::game::{Entity, Event, HitEffect, Modifier, RemovalReason, UnitOrder, wire_id};

/// Steps `ticks` and returns every event they told.
fn step_events(f: &mut HeroTestFixture, ticks: u32) -> Vec<Event> {
    (0..ticks)
        .flat_map(|_| f.world.advance_trusted(&[]))
        .collect()
}

/// The health `target` lost to each blow among `events` that `inflictor` dealt, in order.
fn blows_by(events: &[Event], target: Entity, inflictor: AbilityId) -> Vec<i32> {
    events
        .iter()
        .filter_map(|event| match event.kind() {
            bota_proto::EventKind::Damaged {
                target: hit,
                amount,
                inflictor: Some(Inflictor::Ability(id)),
                ..
            } if hit == wire_id(target) && id == inflictor => Some(amount),
            _ => None,
        })
        .collect()
}

#[test]
fn weaver_l1_stats_and_innate_threads_of_fate_match_742_vpk_and_replay() {
    let mut f = HeroTestFixture::new(HeroId::WEAVER, 400);
    let st = stats_of(&f.world, f.hero);

    // Agility hero: STR 16, AGI 17, INT 20;
    // Base HP 200 + 16*22 = 552; Base Mana 75 + 20*12 = 315;
    // Damage 37..43 + 17 = 54..60 (spread 6); MS 275, Range 425, Projectile 900, BAT 1800ms.
    assert_eq!(st.primary, Some(Attribute::Agility));
    assert_eq!(st.attributes.strength, Fixed::from_int(16));
    assert_eq!(st.attributes.agility, Fixed::from_int(17));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(20));
    assert_eq!(st.max_hp, Fixed::from_int(520));
    assert_eq!(st.max_mana, Fixed::from_int(315));
    assert_eq!(st.damage, 54);
    assert_eq!(st.damage_spread, 6);
    assert_eq!(st.move_speed, Fixed::from_int(275));
    assert_eq!(st.attack_range, Fixed::from_int(425));
    assert_eq!(st.projectile_speed, Some(Fixed::from_int(900)));
    assert_eq!(st.attack_time, 1800);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::THREADS_OF_FATE), 1);

    // Disarm both heroes so they stand still within thread_setup_distance (700).
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    let base = stats_of(&f.world, f.hero).damage;
    f.step(45);
    assert!(!f.has_effect(f.foe, EffectId::THREADS_OF_FATE_ESTABLISHED));
    wound_for_thread(&mut f);
    f.step(20);
    f.world.transform.get_mut(f.foe).unwrap().pos = f.mid + Vec2::from_ints(800, 0);
    f.step(20);
    assert!(!f.has_effect(f.foe, EffectId::THREADS_OF_FATE_ESTABLISHED));

    f.world.transform.get_mut(f.foe).unwrap().pos = f.mid + Vec2::from_ints(400, 0);
    wound_for_thread(&mut f);
    f.step(39);
    assert!(f.has_effect(f.foe, EffectId::THREADS_OF_FATE_ESTABLISHED));
    assert!(f.has_effect(f.foe, EffectId::SHUKUCHI_SLOW));
    assert_eq!(stats_of(&f.world, f.hero).damage, base + base * 10 / 100);
    f.step(178);
    assert!(!f.has_effect(f.foe, EffectId::SHUKUCHI_SLOW));
    f.step(2);
    assert!(f.has_effect(f.foe, EffectId::SHUKUCHI_SLOW));
    assert!(f.has_effect(f.foe, EffectId::THREADS_OF_FATE_ESTABLISHED));

    f.world.level.insert(f.hero, crate::game::Level(10));
    f.world.refresh_stats();
    let without_talent = stats_of(&f.world, f.hero).damage;
    assert!(f.world.learn_talent(f.hero, TalentSlot(0)));
    f.world.refresh_stats();
    let with_talent = stats_of(&f.world, f.hero).damage;
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.refresh_stats();
    let base = stats_of(&f.world, f.hero).damage;
    assert_eq!(without_talent, base + base * 10 / 100);
    assert_eq!(with_talent, base + base * 15 / 100);
}

fn wound_for_thread(f: &mut HeroTestFixture) {
    f.world.push_spell_hit(
        Some(f.hero),
        AbilityId::SHUKUCHI,
        f.foe,
        40,
        DamageKind::Magical,
        bota_core::rules::NOMINAL_BP,
    );
}

#[test]
fn the_swarm_latches_beetle_reduces_armor_deals_physical_dot_and_can_be_destroyed() {
    let mut f = HeroTestFixture::new(HeroId::WEAVER, 300);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 0, 1, 1]);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );

    let foe_armor_before = stats_of(&f.world, f.foe).armor;
    let foe_hp_before = f.hp(f.foe);
    let foe_pos = f.world.pos(f.foe).unwrap();

    // Cast L4 The Swarm toward foe.
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(foe_pos))
    );
    f.step(45); // beetle flies 300 units at 750 u/s (~12 ticks) and ticks damage/armor

    assert!(
        f.has_effect(f.foe, EffectId::WEAVER_SWARM_DEBUFF),
        "Swarm beetle must latch onto enemy and apply armor-reduction debuff"
    );
    assert!(
        stats_of(&f.world, f.foe).armor < foe_armor_before,
        "Swarm debuff must reduce enemy armor"
    );
    assert!(
        f.hp(f.foe) < foe_hp_before,
        "Swarm beetle must deal periodic Physical damage"
    );
    let latched_summon = f
        .world
        .weaver
        .beetles
        .iter()
        .find(|b| b.host == Some(f.foe))
        .and_then(|b| b.summon)
        .expect("latched beetle summon entity");
    assert!(f.world.alive(latched_summon));
    assert_eq!(
        f.hp(latched_summon),
        Fixed::from_int(5 * bota_core::QUARTERS_A_PIP)
    );
    let bounty = f.world.bounty.get(latched_summon).unwrap().gold;
    assert_eq!((bounty.min, bounty.max), (32, 34));

    // Destroying the beetle summon cleans up the Swarm debuff on host.
    f.world.despawn(latched_summon);
    f.step(2);
    assert!(
        !f.has_effect(f.foe, EffectId::WEAVER_SWARM_DEBUFF),
        "Removing/killing the beetle must remove the Swarm debuff"
    );
}

#[test]
fn shukuchi_grants_unslowable_haste_invis_contact_damage_and_shard_mark() {
    let mut f = HeroTestFixture::new(HeroId::WEAVER, 100);
    f.set_level_and_skills(f.hero, 10, [1, 4, 1, 0, 1, 1]);
    grant_shard(&mut f.world, f.hero);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    // Apply a 50% slow to Weaver to verify Shukuchi is unslowable and hits >= 550 MS.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Slowed { pct: 50 }, None, None, Some(120)),
    );

    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    assert!(f.has_effect(f.hero, EffectId::WEAVER_SHUKUCHI));
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        Fixed::from_int(550),
        "Shukuchi must enforce 550 unslowable move speed"
    );

    // L10R talent (+50 Shukuchi move speed) raises minimum speed to 600.
    f.world.learn_talent(f.hero, TalentSlot(1));
    f.world.refresh_stats();
    assert_eq!(
        stats_of(&f.world, f.hero).move_speed,
        Fixed::from_int(600),
        "L10R talent must raise Shukuchi min move speed to 600"
    );

    // Step past fade_time (0.25s = 8 ticks): becomes invisible and hits foe once (190 Magical).
    let damage = f.step_hits_of(10, f.foe, Inflictor::Ability(AbilityId::SHUKUCHI));
    assert!(
        stats_of(&f.world, f.hero).hides,
        "Shukuchi must turn Weaver invisible after 0.25s fade time"
    );
    // Rank-four Shukuchi deals 190 Magical through 27% resistance.
    assert_eq!(damage, [139]);

    assert!(
        f.has_effect(f.foe, EffectId::SHUKUCHI_GEMINATE_MARK),
        "Shard Shukuchi must apply Geminate Attack mark"
    );

    // Stepping further must NOT damage the same enemy a second time in the same cast (HP only regens).
    let later = step_events(&mut f, 15);
    assert_eq!(
        blows_by(&later, f.foe, AbilityId::SHUKUCHI),
        Vec::<i32>::new(),
        "Shukuchi must only damage each enemy once per cast"
    );
}

#[test]
fn geminate_autocast_queues_at_launch_and_shukuchi_strikes_its_own_marks_on_exit() {
    let mut f = HeroTestFixture::new(HeroId::WEAVER, 300);
    f.set_level_and_skills(f.hero, 7, [1, 4, 4, 0, 1, 1]);
    grant_shard(&mut f.world, f.hero);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let creep = spawn_creep(&mut f.world, Team::Dire, f.mid + Vec2::from_ints(0, 120));
    assert!(f.world.begin_ability(f.hero, AbilitySlot(1), Target::None));
    f.step(10);
    let creep_hp = f.hp(creep);
    assert!(f.has_effect(creep, EffectId::SHUKUCHI_GEMINATE_MARK));
    assert!(stats_of(&f.world, f.hero).hides);
    assert!(
        !f.world
            .ability_auto_cast(f.hero, AbilityId::GEMINATE_ATTACK)
    );

    f.world.launch_orb_attack(f.hero, f.foe, HitEffect::None);
    assert!(!f.has_effect(creep, EffectId::SHUKUCHI_GEMINATE_MARK));
    assert!(!stats_of(&f.world, f.hero).hides);
    let queued = &f.world.weaver.geminate_queue;
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].target, creep);
    assert_eq!(queued[0].bonus_potency_bp, 1_500);
    f.step(25);
    assert!(f.hp(creep) < creep_hp);

    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(2),
        },
    );
    assert!(
        f.world
            .ability_auto_cast(f.hero, AbilityId::GEMINATE_ATTACK)
    );
    let hp = f.hp(f.foe);
    f.world.launch_orb_attack(f.hero, f.foe, HitEffect::None);
    assert_eq!(f.hp(f.foe), hp);
    assert_eq!(f.world.weaver.geminate_queue.len(), 1);
    let geminate = f.world.weaver.geminate_queue[0];
    assert_eq!(geminate.target, f.foe);
    assert_eq!(geminate.bonus_damage, 65);
    assert_eq!(geminate.bonus_potency_bp, 1_500);
    // Rank 4's cooldown of 3 s.
    assert_eq!(f.world.abilities.get(f.hero).unwrap().slots[2].cooldown, 90);
    f.step(25);
    assert!(hp - f.hp(f.foe) > Fixed::from_int(110));
}

#[test]
fn geminate_shard_finds_swarm_hosts_near_the_original_attack_target() {
    let mut f = HeroTestFixture::new(HeroId::WEAVER, 400);
    f.set_level_and_skills(f.hero, 7, [1, 4, 4, 0, 1, 1]);
    grant_shard(&mut f.world, f.hero);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let host_at = f.mid + Vec2::from_ints(1_420, 10);
    let host = spawn_creep(&mut f.world, Team::Dire, host_at);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(host_at))
    );
    f.step(60);
    assert!(f.has_effect(host, EffectId::WEAVER_SWARM_DEBUFF));
    f.order(
        0,
        Order::ToggleAuto {
            slot: AbilitySlot(2),
        },
    );
    f.world.launch_orb_attack(f.hero, f.foe, HitEffect::None);
    assert!(
        f.world
            .weaver
            .geminate_queue
            .iter()
            .any(|strike| strike.target == host)
    );
}

#[test]
fn time_lapse_rewinds_pos_hp_mana_strong_dispels_and_scepter_targets_ally() {
    let mut f = HeroTestFixture::new(HeroId::WEAVER, 500);
    f.set_level_and_skills(f.hero, 6, [1, 1, 1, 1, 1, 1]);
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );

    let start_pos = f.world.pos(f.hero).unwrap();
    let start_hp = f.hp(f.hero);
    let start_mana = Fixed::from_int(195);
    f.world.mana.get_mut(f.hero).unwrap().mana = start_mana;
    f.step(1);

    // From the next tick through cast completion, Weaver has different pools and position.
    if let Some(tr) = f.world.transform.get_mut(f.hero) {
        tr.pos = start_pos + Vec2::from_ints(800, 0);
    }
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = Fixed::from_int(150);
    }
    f.world.mana.get_mut(f.hero).unwrap().mana = Fixed::from_int(290);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.step(150);
    f.world.set_order(
        f.hero,
        UnitOrder::Move {
            pos: f.mid + Vec2::from_ints(1_100, 0),
        },
    );
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SHUKUCHI_SLOW,
                stackable: false,
                delta: bota_core::StatDelta {
                    move_speed_pct: -40,
                    ..bota_core::StatDelta::ZERO
                },
                flags: bota_core::ModFlags::NONE,
            },
            Some(f.foe),
            None,
            Some(150),
        ),
    );

    assert!(f.world.begin_ability(f.hero, AbilitySlot(4), Target::None));
    assert_eq!(
        f.world.pos(f.hero).unwrap(),
        start_pos,
        "Time Lapse must rewind position"
    );
    assert_eq!(
        f.hp(f.hero),
        start_hp,
        "Time Lapse must rewind HP to 5s-ago snapshot"
    );
    assert!(
        !f.has_effect(f.hero, EffectId::SHUKUCHI_SLOW),
        "Time Lapse must apply Strong Dispel"
    );

    assert_eq!(f.world.mana.get(f.hero).unwrap().mana, start_mana);
    assert_eq!(
        f.world.orders.get(f.hero).unwrap().current,
        UnitOrder::Stand
    );

    // Scepter Ally Time Lapse on an allied hero.
    grant_scepter(&mut f.world, f.hero);
    let ally = f.world.spawn_hero(
        Team::Radiant,
        start_pos + Vec2::from_ints(200, 0),
        bota_proto::SlotId(2),
        HeroId::SVEN,
    );
    f.world.refresh_stats();
    let ally_start_hp = f.hp(ally);
    f.step(151);
    if let Some(h) = f.world.health.get_mut(ally) {
        h.hp = Fixed::from_int(100);
    }
    // Reset Time Lapse cooldown so we can test Scepter Ally cast immediately.
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        for s in &mut book.slots {
            s.cooldown = 0;
        }
    }
    f.world.fill_pools(f.hero);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(3), Target::Unit(wire_id(ally))),
        "Scepter Time Lapse Ally must succeed on allied hero within 500 range"
    );
    assert_eq!(
        f.hp(ally),
        ally_start_hp,
        "Scepter Time Lapse Ally must restore ally's HP to 5s-ago snapshot"
    );
}

#[test]
fn time_lapse_rewinds_to_living_history_after_buyback_and_aegis() {
    for aegis in [false, true] {
        let mut f = HeroTestFixture::new(HeroId::WEAVER, 1000);
        f.set_level_and_skills(f.hero, 6, [1, 1, 1, 0, 1, 1]);
        f.world.set_order(f.hero, UnitOrder::Stand);
        f.world.set_order(f.foe, UnitOrder::Stand);
        let before = f.pos(f.hero);
        let hp = Fixed::from_int(350);
        f.world.health.get_mut(f.hero).unwrap().hp = hp;
        if aegis {
            super::support::hand_item(&mut f.world, f.hero, ItemId::AEGIS, 1);
        } else {
            f.world.seats[0].earn_gold(2000, crate::game::GoldPool::Reliable);
        }
        f.step(8);
        f.world.transform.get_mut(f.hero).unwrap().pos += Vec2::from_ints(450, 0);
        f.world
            .push_hit(Some(f.foe), f.hero, 10_000, DamageKind::Pure, None);
        f.step(1);
        assert!(!f.world.alive(f.hero));
        if f.world.seats[0].reincarnating_at.is_some() {
            assert!(aegis);
            f.step(155);
        } else {
            assert!(!aegis);
            f.order(0, Order::Buyback);
            f.step(1);
        }
        assert!(f.world.alive(f.hero));
        assert_ne!(f.pos(f.hero), before);
        f.cast(0, 4, Target::None);
        f.step(12);
        assert_eq!(f.pos(f.hero), before);
        assert!((f.hp(f.hero) - hp).abs() < Fixed::from_int(5));
    }
}

#[test]
fn swarm_applies_its_debuff_on_latch_and_reserves_hosts_of_unprocessed_beetles() {
    let mut f = HeroTestFixture::new(HeroId::WEAVER, 150);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 0, 1, 1]);
    f.world.set_order(f.hero, UnitOrder::Stand);
    f.world.set_order(f.foe, UnitOrder::Stand);
    let at = f.pos(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(at))
    );
    for _ in 0..12 {
        if f.world
            .weaver
            .beetles
            .iter()
            .any(|beetle| beetle.host.is_some())
        {
            break;
        }
        f.step(1);
    }
    assert!(f.has_effect(f.foe, EffectId::WEAVER_SWARM_DEBUFF));

    f.world
        .remove_modifiers_where(f.foe, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == EffectId::WEAVER_SWARM_DEBUFF
        });
    let beetles = &mut f.world.weaver.beetles;
    let incumbent = beetles
        .iter()
        .position(|beetle| beetle.host == Some(f.foe))
        .unwrap();
    let last = beetles.len() - 1;
    beetles.swap(incumbent, last);
    let challenger = beetles
        .iter_mut()
        .find(|beetle| beetle.host.is_none())
        .unwrap();
    challenger.pos = at;
    challenger.dest = at;

    f.step(1);
    assert_eq!(
        f.world
            .weaver
            .beetles
            .iter()
            .filter(|beetle| beetle.host == Some(f.foe))
            .count(),
        1,
    );
}

#[test]
fn swarm_and_shukuchi_use_spell_amplification() {
    for (slot, ability, kind, raw) in [
        (0, AbilityId::THE_SWARM, DamageKind::Physical, 33),
        (1, AbilityId::SHUKUCHI, DamageKind::Magical, 190),
    ] {
        let mut f = HeroTestFixture::new(HeroId::WEAVER, 150);
        f.set_level_and_skills(f.hero, 7, [4, 4, 1, 0, 1, 1]);
        give_item(&mut f.world, f.hero, SlotId(0), ItemId::KAYA);
        f.world.fill_pools(f.hero);
        f.world.set_order(f.hero, UnitOrder::Stand);
        f.world.set_order(f.foe, UnitOrder::Stand);
        let target = if slot == 0 {
            Target::Pos(f.pos(f.foe))
        } else {
            Target::None
        };
        assert!(f.world.begin_ability(f.hero, AbilitySlot(slot), target));
        let amp = stats_of(&f.world, f.hero).spell_damage_amp_bp(kind);
        assert!(amp > bota_core::rules::NOMINAL_BP);
        let amount = (0..24).find_map(|_| {
            let events = f.world.step();
            damage_from(&events, f.hero, f.foe, Some(Inflictor::Ability(ability)))
        });
        if ability == AbilityId::SHUKUCHI {
            // Kaya adds 6% to the rank-four 190 Magical hit, then Pudge resists 27%.
            assert_eq!(amount, Some(148));
        } else {
            let target_stats = stats_of(&f.world, f.foe);
            let expected = bota_core::Damage::whole(raw)
                .basis_points(amp)
                .mitigate(kind, target_stats.armor, target_stats.magic_resist_bp)
                .ceil();
            assert_eq!(amount, Some(expected), "{ability:?}");
        }
    }
}

#[test]
fn time_lapse_rewinds_health_in_both_directions_under_ice_blast() {
    for (sampled_hp, current_hp) in [(500, 250), (250, 500)] {
        let mut f = HeroTestFixture::new(HeroId::WEAVER, 1000);
        f.set_level_and_skills(f.hero, 6, [0, 0, 0, 0, 1, 1]);
        let before = f.pos(f.hero);
        f.world.apply_ability_mod(
            f.hero,
            ModifierKind::IceBlast {
                dps: 0,
                kill_pct: 12,
                since: 0,
                damage_amp_bp: 10_000,
            },
            Some(f.foe),
            AbilityId::ICE_BLAST,
            Some(300),
        );
        f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(sampled_hp);
        f.step(5);
        f.world.transform.get_mut(f.hero).unwrap().pos += Vec2::from_ints(450, 0);
        f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(current_hp);
        f.cast(0, 4, Target::None);
        f.step(12);
        assert!(f.has_effect(f.hero, EffectId::ICE_BLAST));
        assert_eq!(f.pos(f.hero), before);
        assert_eq!(f.hp(f.hero), Fixed::from_int(sampled_hp));
    }
}
