//! End-to-end simulation tests for Pugna (`npc_dota_hero_pugna`, Dota 7.42).

use bota_core::ModifierKind;
use bota_proto::{
    AbilityId, AbilitySlot, Attribute, DamageKind, EffectId, Fixed, HeroId, ItemId, ItemSlot,
    Order, TalentSlot, Target, Team, Vec2,
};

use super::hero_harness::{HeroTestFixture, give_item, grant_scepter, grant_shard, stats_of};
use crate::game::{Dispel, DispelPower, ItemStack, Modifier, RemovalReason, wire_id};

#[test]
fn pugna_l1_stats_and_ability_layout_match_742_vpk() {
    let f = HeroTestFixture::new(HeroId::PUGNA, 500);
    let st = stats_of(&f.world, f.hero);

    assert_eq!(st.primary, Some(Attribute::Intelligence));
    assert_eq!(st.attributes.strength, Fixed::from_int(19));
    assert_eq!(st.attributes.agility, Fixed::from_int(16));
    assert_eq!(st.attributes.intelligence, Fixed::from_int(29));
    assert_eq!(st.move_speed, Fixed::from_int(325));
    assert_eq!(st.attack_range, Fixed::from_int(600));
    assert_eq!(st.projectile_speed, Some(Fixed::from_int(900)));
    assert_eq!(st.attack_time, 1700);
    assert_eq!(f.world.carried_level(f.hero, AbilityId::OBLIVION_SAVANT), 1);

    let book = f.world.abilities.get(f.hero).expect("ability book");
    assert_eq!(book.slots[0].id, AbilityId::NETHER_BLAST);
    assert_eq!(book.slots[1].id, AbilityId::DECREPIFY);
    assert_eq!(book.slots[2].id, AbilityId::NETHER_WARD);
    assert_eq!(book.slots[3].id, AbilityId::LIFE_DRAIN);
    assert_eq!(book.slots[4].id, AbilityId::OBLIVION_SAVANT);
}

#[test]
fn nether_blast_delays_damages_enemies_bkb_and_structures_at_65_pct() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 350);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 1, 1]);
    // Disarm both heroes so only Nether Blast deals damage.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );

    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    let hp_before = f.hp(f.foe);

    // Cast L4 Nether Blast (320 Magical dmg, 0.8s = 24 ticks delay).
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(foe_pos))
    );
    // 10 ticks in: not yet detonated.
    f.step(10);
    assert_eq!(f.hp(f.foe), hp_before, "Nether Blast must wait 0.8s delay");

    // Step past delay: enemy hero takes Magical damage. L4 `blast_damage` 320; a level-one
    // Pudge resists 27% (25% base, 0.125% for each of his 16 intelligence): 233.6.
    assert_eq!(
        f.step_hits(20, f.foe),
        [233],
        "L4 Nether Blast must deal Magical damage on detonation"
    );

    // 7.42 BKB rule: Magical damage still hits BKB'd enemies (mitigated by +60% MR).
    f.world.fill_pools(f.hero);
    f.world.fill_pools(f.foe);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[0].cooldown = 0;
    }
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(150)),
    );
    f.world.refresh_stats();
    let bkb_hp_before = f.hp(f.foe);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(foe_pos))
    );
    f.step(30);
    assert!(
        f.hp(f.foe) < bkb_hp_before,
        "Nether Blast Magical damage must still hit BKB'd enemies in 7.42"
    );

    // Structure damage: spawn a Dire Tier-1 tower nearby, blast it, verify 65% structure damage.
    let t_pos = f.mid + Vec2::from_ints(0, 300);
    let tower = f.world.spawn_unit(&bota_core::TOWERS[0], Team::Dire, t_pos);
    f.world.refresh_stats();
    f.world.fill_pools(f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[0].cooldown = 0;
    }
    let tower_hp_before = f.hp(tower);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(t_pos))
    );
    f.step(30);
    assert!(
        f.hp(tower) < tower_hp_before - Fixed::from_int(150),
        "Nether Blast must damage enemy structures at 65% (~208 damage at L4)"
    );

    // L10R talent reduces cooldown from 5s (150 ticks) to 4s (120 ticks); L25R adds +200 damage.
    f.set_level_and_skills(f.hero, 25, [4, 4, 4, 3, 1]);
    assert!(f.world.learn_talent(f.hero, TalentSlot(1))); // L10R -1s CD
    assert!(f.world.learn_talent(f.hero, TalentSlot(7))); // L25R +200 dmg
    f.world.fill_pools(f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[0].cooldown = 0;
    }
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(t_pos))
    );
    let cd = f.world.abilities.get(f.hero).expect("book").slots[0].cooldown;
    assert_eq!(cd, 120, "L10R talent must reduce Nether Blast CD to 4.0s");
}

#[test]
fn decrepify_ally_enemy_nether_ward_and_linkens_lotus() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 1, 1]);

    // 1. Cast L4 Decrepify on enemy: ethereal, disarmed, -60% MS, -40% MR cut.
    let foe_mr_before = stats_of(&f.world, f.foe).magic_resist_bp;
    let foe_ms_before = stats_of(&f.world, f.foe).move_speed;
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::PUGNA_DECREPIFY));
    let foe_st = stats_of(&f.world, f.foe);
    assert!(foe_st.ethereal, "Decrepified enemy must be ethereal");
    assert!(
        f.world.disarmed(f.foe),
        "Decrepified enemy must be disarmed"
    );
    assert!(
        foe_st.magic_resist_bp < foe_mr_before,
        "Decrepified enemy must have reduced magic resistance"
    );
    assert!(
        foe_st.move_speed < foe_ms_before,
        "Decrepified enemy must be slowed"
    );

    // Basic dispel removes Decrepify.
    f.world.dispel(f.foe, Dispel::Debuffs, DispelPower::Basic);
    assert!(!f.has_effect(f.foe, EffectId::PUGNA_DECREPIFY));

    // 2. Cast L4 Decrepify on self (ally): ethereal, disarmed, +25% heal amp, NO MR penalty!
    f.set_level_and_skills(f.hero, 15, [1, 4, 1, 2, 1]);
    assert!(f.world.learn_talent(f.hero, TalentSlot(3))); // L15R +30% ally MS
    f.world.fill_pools(f.hero);
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[1].cooldown = 0;
    }
    let self_mr_before = stats_of(&f.world, f.hero).magic_resist_bp;
    let self_ms_before = stats_of(&f.world, f.hero).move_speed;
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.hero)))
    );
    let self_st = stats_of(&f.world, f.hero);
    assert!(self_st.ethereal, "Decrepified ally must be ethereal");
    assert_eq!(
        self_st.magic_resist_bp, self_mr_before,
        "Decrepified ally must NOT suffer magic resistance penalty"
    );
    assert!(
        self_st.move_speed > self_ms_before,
        "L15R talent must grant +30% MS to Decrepified allies"
    );

    // 3. Can target own Nether Ward with Decrepify.
    let hero_pos = f.world.pos(f.hero).expect("hero pos");
    assert!(f.world.begin_ability(
        f.hero,
        AbilitySlot(2),
        Target::Pos(hero_pos + Vec2::from_ints(100, 0))
    ));
    let ward = f.world.pugna.wards[0].ward;
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[1].cooldown = 0;
    }
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(ward))),
        "Decrepify must be able to target allied Nether Ward"
    );
    assert!(f.has_effect(ward, EffectId::PUGNA_DECREPIFY_ALLY));

    // 4. Linken's Sphere blocks Decrepify on enemy.
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellBlock, None, None, Some(300)),
    );
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[1].cooldown = 0;
    }
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
    );
    assert!(
        !f.has_effect(f.foe, EffectId::PUGNA_DECREPIFY),
        "Linken's Sphere must block Decrepify"
    );
}

#[test]
fn ally_decrepify_does_not_block_physical_damage_during_bkb() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 1, 1]);
    give_item(
        &mut f.world,
        f.hero,
        bota_proto::SlotId(0),
        bota_core::item_by_key("item_black_king_bar").unwrap(),
    );
    f.use_item(0, 0, Target::None);
    f.step(1);
    assert!(f.world.is_debuff_immune(f.hero));
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.hero)))
    );
    assert!(f.has_effect(f.hero, EffectId::PUGNA_DECREPIFY_ALLY));
    assert!(!f.world.attack_immune(f.hero));

    let hp = f.hp(f.hero);
    f.world
        .push_hit(Some(f.foe), f.hero, 100, DamageKind::Physical, None);
    f.step(1);
    assert!(f.hp(f.hero) < hp);
}

#[test]
fn enemy_decrepify_activates_when_debuff_immunity_expires() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    f.set_level_and_skills(f.hero, 7, [1, 4, 1, 1, 1]);
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::SpellImmunity, None, None, Some(10)),
    );
    f.world.refresh_stats();
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.foe)))
    );
    assert!(f.has_effect(f.foe, EffectId::PUGNA_DECREPIFY));
    assert!(!stats_of(&f.world, f.foe).ethereal);
    assert!(!f.world.disarmed(f.foe));
    f.step(10);
    assert!(stats_of(&f.world, f.foe).ethereal);
    assert!(f.world.disarmed(f.foe));
}

#[test]
fn oblivion_savant_adds_fractional_spell_amp_per_destroyed_tower_until_broken() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    let tower = f.world.spawn_unit(&bota_core::TOWERS[0], Team::Dire, f.mid);
    f.world.bury(vec![(tower, Some(f.hero))], &mut Vec::new());
    f.world.refresh_stats();
    let amp = |world: &crate::game::World| {
        stats_of(world, f.hero).spell_damage_amp_bp(DamageKind::Magical)
    };
    assert_eq!(amp(&f.world), 10_150);
    assert_eq!(
        stats_of(&f.world, f.foe).spell_damage_amp_bp(DamageKind::Magical),
        10_000
    );
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Broken, None, None, Some(60)),
    );
    f.world.refresh_stats();
    assert_eq!(amp(&f.world), 10_000);
}

#[test]
fn nether_ward_hit_count_shard_range_and_mana_spent_zap() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 1, 1]);
    let hero_pos = f.world.pos(f.hero).expect("hero pos");

    // Base cast range is 175; casting at 300 fails without Shard.
    assert!(
        !f.world.begin_ability(
            f.hero,
            AbilitySlot(2),
            Target::Pos(hero_pos + Vec2::from_ints(300, 0))
        ),
        "Nether Ward without Shard must reject 300-range cast"
    );

    // Grant Shard -> cast range becomes 375.
    grant_shard(&mut f.world, f.hero);
    assert!(
        f.world.begin_ability(
            f.hero,
            AbilitySlot(2),
            Target::Pos(hero_pos + Vec2::from_ints(300, 0))
        ),
        "Shard must extend Nether Ward cast range to 375"
    );
    assert_eq!(f.world.pugna.wards.len(), 1);
    let ward = f.world.pugna.wards[0].ward;
    assert_eq!(
        stats_of(&f.world, ward).max_hp,
        Fixed::from_int(24),
        "L4 Nether Ward must have 24 pips (6 hero hits * 4 pips per hero hit)"
    );

    // Tick once so aura applies to nearby enemy hero.
    f.step(2);
    assert!(f.has_effect(f.foe, EffectId::PUGNA_NETHER_WARD_AURA));

    // When enemy spends 100 mana on a spell within 1400 radius, Nether Ward zaps them for
    // base_damage (110) + 100 * 1.6 = 270 Magical damage!
    f.world.on_mana_spent_nether_ward(f.foe, 100);
    // 270 * 73% = 197.1.
    assert_eq!(
        f.step_hits(2, f.foe),
        [197],
        "Nether Ward must zap enemy casters for Magical damage scaled by mana spent"
    );
    assert_eq!(f.world.bounty.get(ward).unwrap().gold.min, 80);
    f.world.fill_pools(f.hero);
    f.world.abilities.get_mut(f.hero).unwrap().slots[2].cooldown = 0;
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Pos(hero_pos))
    );
    assert!(!f.world.alive(ward));
    assert_eq!(f.world.pugna.wards.len(), 1);
}

#[test]
fn life_drain_enemy_ally_mana_overflow_shard_ward_and_oblivion_savant() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    f.set_level_and_skills(f.hero, 18, [4, 4, 4, 3, 1]);
    // Disarm both heroes so auto-attacks don't interfere.
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(600)),
    );

    // Damage Pugna's HP and mana so we can verify both healing and mana overflow.
    if let Some(h) = f.world.health.get_mut(f.hero) {
        h.hp = (h.hp - Fixed::from_int(150)).max(Fixed::ONE);
    }
    if let Some(m) = f.world.mana.get_mut(f.hero) {
        m.mana = Fixed::from_int(300);
    }
    let hero_hp_start = f.hp(f.hero);
    let foe_hp_start = f.hp(f.foe);

    // Issue real Order::Cast for Life Drain so channeling runs through actions.rs.
    f.order(
        0,
        Order::Cast {
            slot: AbilitySlot(3),
            target: Target::Unit(wire_id(f.foe)),
        },
    );
    f.step(12); // past 0.2s cast point into channel
    assert!(
        f.world.is_channelling_oblivion_drain(f.hero),
        "Pugna must be channeling Life Drain with Oblivion Savant active"
    );

    // Oblivion Savant: cast Nether Blast WHILE channeling Life Drain -> channel MUST NOT break!
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    f.order(
        0,
        Order::Cast {
            slot: AbilitySlot(0),
            target: Target::Pos(foe_pos),
        },
    );
    assert!(
        f.world.is_channelling_oblivion_drain(f.hero),
        "Oblivion Savant must let Pugna cast abilities without cancelling Life Drain"
    );

    // Let Life Drain tick several times: enemy loses HP, Pugna heals to full and overflows mana.
    f.step(60);
    assert!(f.hp(f.foe) < foe_hp_start - Fixed::from_int(300));
    assert!(f.hp(f.hero) > hero_hp_start);

    f.world.cancel_action(f.hero);
    f.world.fill_pools(f.hero);

    // Shard Life Drain on own Nether Ward refracts onto nearby enemy hero!
    grant_shard(&mut f.world, f.hero);
    let hero_pos = f.world.pos(f.hero).expect("hero pos");
    if let Some(book) = f.world.abilities.get_mut(f.hero) {
        book.slots[2].cooldown = 0;
        book.slots[3].cooldown = 0;
    }
    assert!(f.world.begin_ability(
        f.hero,
        AbilitySlot(2),
        Target::Pos(hero_pos + Vec2::from_ints(150, 0))
    ));
    let ward = f.world.pugna.wards.last().expect("ward").ward;
    f.world.fill_pools(f.foe);
    let foe_hp_before_refract = f.hp(f.foe);
    f.order(
        0,
        Order::Cast {
            slot: AbilitySlot(3),
            target: Target::Unit(wire_id(ward)),
        },
    );
    f.step(40);
    assert!(
        f.hp(f.foe) < foe_hp_before_refract - Fixed::from_int(100),
        "Shard Life Drain on Nether Ward must refract Magical damage onto nearby enemy heroes"
    );

    // Ensure item use during Oblivion Savant channel also does not cancel channel.
    let clarity = ItemStack::bought(ItemId::CLARITY, bota_proto::SlotId(0), f.world.tick)
        .expect("valid clarity");
    f.world
        .inventory
        .get_mut(f.hero)
        .expect("bag")
        .receive(clarity);
    f.order(
        0,
        Order::Use {
            slot: ItemSlot(0),
            target: Target::Unit(wire_id(f.hero)),
        },
    );
    assert!(
        f.world.is_channelling_oblivion_drain(f.hero),
        "Oblivion Savant must let Pugna use items without cancelling Life Drain"
    );
}

#[test]
fn life_drain_ally_transfer_scales_with_spell_amp_and_hits_magical_barriers() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    f.set_level_and_skills(f.hero, 7, [1, 1, 1, 1, 1]);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::CRYSTAL_MAIDEN, (200, 0));
    f.world.put_modifier(
        f.hero,
        Modifier::new(
            ModifierKind::Barrier {
                effect: EffectId::RUNE_SHIELD,
                dispel: bota_core::Dispel::Basic,
                kind: bota_core::BarrierKind::Magical,
                remaining: 500,
            },
            None,
            None,
            Some(150),
        ),
    );
    f.world.put_modifier(
        f.hero,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(150)),
    );
    f.world.put_modifier(
        f.foe,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(150)),
    );
    f.world.put_modifier(
        ally,
        Modifier::new(ModifierKind::Disarmed, None, None, Some(150)),
    );
    f.world.refresh_sight();
    f.cast(0, 3, Target::Unit(wire_id(ally)));
    f.step(25);
    assert!(f.world.is_channelling_oblivion_drain(f.hero));
    let caster = f.hero;
    let barrier = |world: &crate::game::World| {
        world
            .modifiers
            .get(caster)
            .unwrap()
            .active()
            .find_map(|held| match held.kind {
                ModifierKind::Barrier { remaining, .. } => Some(remaining),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(barrier(&f.world), 500);
    f.world.health.get_mut(ally).unwrap().hp -= Fixed::from_int(300);
    let hp = f.hp(ally);
    f.world.stats.get_mut(f.hero).unwrap().spell_amp_pct = 100;
    let interval = f.world.pugna.drains[0].tick_interval;
    for _ in 0..interval {
        assert!(
            f.world
                .life_drain_during(f.hero, Target::Unit(wire_id(ally)))
        );
    }
    assert_eq!(f.hp(ally) - hp, Fixed::from_int(80));
    f.step(1);
    assert!(barrier(&f.world) < 500);
    assert_eq!(f.hp(f.hero), f.max_hp(f.hero));
}

#[test]
fn life_drain_heals_damaged_ally_without_mana_overflow_and_stops_at_one_hp() {
    // 7.42a: `health_to_mana_rate = 0`, so draining a full-HP ally restores no mana and deals no
    // self-damage to Pugna.
    let mut f0 = HeroTestFixture::new(HeroId::PUGNA, 400);
    f0.set_level_and_skills(f0.hero, 7, [1, 1, 1, 1, 1]);
    let full_ally = f0.spawn_seated(2, Team::Radiant, HeroId::CRYSTAL_MAIDEN, (200, 0));
    f0.world.refresh_sight();
    f0.world.mana.get_mut(full_ally).unwrap().mana = Fixed::ZERO;
    let target0 = Target::Unit(wire_id(full_ally));
    assert!(f0.world.begin_ability(f0.hero, AbilitySlot(3), target0));
    let interval0 = f0.world.pugna.drains[0].tick_interval;
    for _ in 0..interval0 {
        assert!(f0.world.life_drain_during(f0.hero, target0));
    }
    assert_eq!(f0.world.mana.get(full_ally).unwrap().mana, Fixed::ZERO);
    assert!(
        f0.world.hits.is_empty(),
        "7.42a: Life Drain on full-HP ally must not queue self-damage"
    );

    // Damaged ally: heals only missing HP (10), does not overflow into mana, charges Pugna 10
    // sparing Magical self-damage, and breaks the channel if Pugna is at 1 HP.
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    f.set_level_and_skills(f.hero, 7, [1, 1, 1, 1, 1]);
    let ally = f.spawn_seated(2, Team::Radiant, HeroId::CRYSTAL_MAIDEN, (200, 0));
    f.world.refresh_sight();
    f.world.health.get_mut(ally).unwrap().hp -= Fixed::from_int(10);
    f.world.mana.get_mut(ally).unwrap().mana = Fixed::ZERO;
    let target = Target::Unit(wire_id(ally));
    assert!(f.world.begin_ability(f.hero, AbilitySlot(3), target));
    let interval = f.world.pugna.drains[0].tick_interval;
    for _ in 0..interval {
        assert!(f.world.life_drain_during(f.hero, target));
    }
    assert_eq!(f.world.mana.get(ally).unwrap().mana, Fixed::ZERO);
    let cost = f
        .world
        .hits
        .back()
        .expect("Life Drain HP transfer queues self-damage");
    assert_eq!(cost.target, f.hero);
    assert_eq!(cost.amount, 10);
    assert_eq!(cost.kind, DamageKind::Magical);
    assert!(cost.spares);

    f.world.health.get_mut(ally).unwrap().hp -= Fixed::from_int(20);
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::ONE;
    for _ in 1..interval {
        assert!(f.world.life_drain_during(f.hero, target));
    }
    assert!(!f.world.life_drain_during(f.hero, target));
    assert!(f.world.pugna.drains.is_empty());
}

#[test]
fn life_drain_supplies_vision_of_its_enemy_target() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    f.set_level_and_skills(f.hero, 7, [1, 1, 1, 1, 1]);
    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    f.step(15);
    assert!(f.world.is_channelling_oblivion_drain(f.hero));
    f.world.all_vision = false;
    f.world.stats.get_mut(f.hero).unwrap().vision = Fixed::ZERO;
    f.world.refresh_sight();
    assert!(f.world.can_see_of(f.hero, f.foe));
    f.world.cancel_action(f.hero);
    f.world.refresh_sight();
    assert!(!f.world.can_see_of(f.hero, f.foe));
}

#[test]
fn reflected_life_drain_preserves_the_reflectors_channel() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    let reflector = f.spawn_seated(2, Team::Dire, HeroId::PUGNA, (350, 0));
    for caster in [f.hero, reflector] {
        f.set_level_and_skills(caster, 7, [1, 1, 1, 1, 1]);
    }
    f.world.refresh_sight();
    f.cast(2, 3, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert!(f.world.is_channelling_oblivion_drain(reflector));
    f.world.put_modifier(
        reflector,
        Modifier::new(ModifierKind::EchoShell, None, None, Some(150)),
    );
    f.cast(0, 3, Target::Unit(wire_id(reflector)));
    f.step(20);
    assert!(f.world.is_channelling_oblivion_drain(reflector));
    assert_eq!(f.world.pugna.drains.len(), 3);
    assert!(
        f.world
            .pugna
            .drains
            .iter()
            .any(|link| { link.caster == reflector && link.target == f.foe && link.channeled })
    );
    assert!(
        f.world
            .pugna
            .drains
            .iter()
            .any(|link| { link.caster == reflector && link.target == f.hero && !link.channeled })
    );
}

#[test]
fn channeled_item_clears_life_drain_when_it_takes_over() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    f.set_level_and_skills(f.hero, 7, [1, 1, 1, 1, 1]);
    let item =
        ItemStack::bought(ItemId::METEOR_HAMMER, bota_proto::SlotId(0), f.world.tick).unwrap();
    f.world.inventory.get_mut(f.hero).unwrap().receive(item);
    f.cast(0, 3, Target::Unit(wire_id(f.foe)));
    f.step(20);
    assert!(f.world.is_channelling_oblivion_drain(f.hero));
    f.use_item(0, 0, Target::Pos(f.mid));
    assert!(f.world.is_channelling(f.hero));
    assert!(f.world.pugna.drains.is_empty());
    assert!(!f.has_effect(f.hero, EffectId::PUGNA_LIFE_DRAIN_CASTER));
    assert!(!f.has_effect(f.foe, EffectId::PUGNA_LIFE_DRAIN));
}

#[test]
fn oblivion_savant_spends_charges_only_on_cooldown_recasts_after_the_buffer() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 1, 1]);
    let before = f.world.pugna.clone();
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(1), Target::Unit(wire_id(f.hero)))
    );
    assert_eq!(f.world.pugna, before);

    grant_scepter(&mut f.world, f.hero);
    let target = Target::Pos(f.mid);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), target));
    assert_eq!(f.world.oblivion_savant_charges(f.hero), 2);
    assert_eq!(
        f.world.abilities.get(f.hero).unwrap().slots[0].cooldown,
        150
    );
    f.step(7);
    assert!(!f.world.begin_ability(f.hero, AbilitySlot(0), target));
    f.step(1);
    assert!(f.world.begin_ability(f.hero, AbilitySlot(0), target));
    assert_eq!(f.world.oblivion_savant_charges(f.hero), 1);
    assert_eq!(
        f.world.abilities.get(f.hero).unwrap().slots[0].cooldown,
        142
    );
    assert!(!f.world.begin_ability(f.hero, AbilitySlot(0), target));
    f.step(20 * bota_core::rules::TICKS_PER_SECOND - 1);
    assert_eq!(f.world.oblivion_savant_charges(f.hero), 1);
    f.step(1);
    assert_eq!(f.world.oblivion_savant_charges(f.hero), 2);
    assert!(f.world.pugna.oblivion_charges.is_empty());
}

#[test]
fn pugna_teardown_and_reset_cleans_all_state() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 400);
    f.set_level_and_skills(f.hero, 7, [4, 1, 4, 1, 1]);
    let hero_pos = f.world.pos(f.hero).expect("hero pos");

    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(hero_pos))
    );
    assert!(f.world.begin_ability(
        f.hero,
        AbilitySlot(2),
        Target::Pos(hero_pos + Vec2::from_ints(100, 0))
    ));
    assert!(!f.world.pugna.blasts.is_empty());
    assert!(!f.world.pugna.wards.is_empty());

    f.world.teardown_pugna(f.hero, true);
    assert!(f.world.pugna.blasts.is_empty());
    assert!(f.world.pugna.wards.is_empty());
    assert!(f.world.pugna.drains.is_empty());
    assert!(f.world.pugna.oblivion_charges.is_empty());
    let _ = RemovalReason::Teardown;
}

#[test]
fn nether_ward_ignores_blood_magic_spending_health_instead_of_mana() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 1200);
    f.set_level_and_skills(f.hero, 1, [0, 0, 1, 0, 1]);
    let huskar = f.spawn_seated(2, Team::Dire, HeroId::HUSKAR, (300, 0));
    // Blood Magic also pays the mana costs of drafted abilities in health.
    let spell = &mut f.world.abilities.get_mut(huskar).unwrap().slots[0];
    spell.id = AbilityId::FIREBLAST;
    spell.level = 1;
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Pos(f.mid))
    );
    assert!(f.world.has_blood_magic(huskar));
    assert!(
        f.world
            .begin_ability(huskar, AbilitySlot(0), Target::Unit(wire_id(f.hero)))
    );
    let events = f.world.advance_trusted(&[]);
    assert!(events.iter().any(|event| matches!(
        event.kind(),
        bota_proto::EventKind::Damaged {
            inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::BLOOD_MAGIC)),
            ..
        }
    )));
    assert!(!events.iter().any(|event| matches!(
        event.kind(),
        bota_proto::EventKind::Damaged {
            inflictor: Some(bota_proto::Inflictor::Ability(AbilityId::NETHER_WARD)),
            ..
        }
    )));
}

#[test]
fn life_drain_keeps_draining_strong_illusions() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 1100);
    f.set_level_and_skills(f.hero, 6, [0, 0, 0, 1, 1]);
    let knight = f.spawn_seated(2, Team::Dire, HeroId::CHAOS_KNIGHT, (350, 0));
    let book = f.world.abilities.get_mut(knight).unwrap();
    let phantasm = book
        .slots
        .iter()
        .position(|slot| slot.id == AbilityId::PHANTASM)
        .unwrap();
    book.slots[phantasm].level = 1;
    assert!(
        f.world
            .begin_ability(knight, AbilitySlot(phantasm as u8), Target::None)
    );
    f.step(20);
    let image = f
        .world
        .entities
        .iter()
        .find(|&unit| {
            f.world
                .illusion
                .get(unit)
                .is_some_and(|illusion| illusion.strong)
        })
        .expect("Phantasm summoned a strong illusion");
    f.world.set_order(knight, crate::game::UnitOrder::Stand);
    f.world.set_order(image, crate::game::UnitOrder::Stand);
    f.world.health.get_mut(f.hero).unwrap().hp = Fixed::from_int(300);
    let before = f.hp(image);
    f.cast(0, 3, Target::Unit(wire_id(image)));
    f.step(30);
    assert!(f.world.is_channelling_oblivion_drain(f.hero));
    assert!(f.world.alive(image));
    assert!(f.hp(image) < before);
    assert!(f.hp(f.hero) > Fixed::from_int(330));
}

/// Eldwurm's Edda's fifth rank reaches Nether Blast's damage: half the step past rank four's
/// `320` is `357`, not the fourth rank's number again.
#[test]
fn nether_blast_reads_eldwurms_edda_fifth_rank_damage() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 350);
    f.set_level_and_skills(f.hero, 7, [4, 1, 1, 1, 1]);
    super::hero_harness::consume_edda(&mut f.world, f.hero, AbilityId::NETHER_BLAST);
    let foe_pos = f.world.pos(f.foe).expect("foe pos");
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(0), Target::Pos(foe_pos))
    );
    f.step(1);
    let blast = f.world.pugna.blasts.last().expect("a pending Nether Blast");
    assert_eq!(blast.damage, 357);
}

/// Eldwurm's Edda's fifth rank reaches Nether Ward's zap: `110` at rank four, `120` at Edda's.
#[test]
fn nether_ward_reads_eldwurms_edda_fifth_rank_base_damage() {
    let mut f = HeroTestFixture::new(HeroId::PUGNA, 350);
    f.set_level_and_skills(f.hero, 7, [1, 1, 4, 1, 1]);
    super::hero_harness::consume_edda(&mut f.world, f.hero, AbilityId::NETHER_WARD);
    let spot = f.mid + Vec2::from_ints(150, 0);
    assert!(
        f.world
            .begin_ability(f.hero, AbilitySlot(2), Target::Pos(spot))
    );
    f.step(1);
    let ward = f.world.pugna.wards.last().expect("a Nether Ward");
    assert_eq!(ward.base_damage, 120);
}
