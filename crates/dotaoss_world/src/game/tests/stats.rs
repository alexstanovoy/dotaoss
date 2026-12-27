//! Pools, regeneration, and the stats worked out every tick.

use dotaoss_core::{
    MEGA_MELEE_CREEP, MEGA_RANGED_CREEP, MELEE_CREEP, ModifierKind, SUPER_MELEE_CREEP,
    SUPER_RANGED_CREEP, UnitDef, map_of, percent_to_bp, rules, tenths_to_hundredths,
};

use crate::game::{Def, Mana, Modifier, Stats, World};
use dotaoss_proto::{Fixed, Inflictor, ItemId, MapId, Period, Team, Vec2};

use super::support::*;

#[path = "fixtures/creep_bounty_fixture.rs"]
mod creep_bounty_fixture;
use self::creep_bounty_fixture::creep_bounty_cases;

#[test]
fn upgraded_bounty_matches_the_previous_spawn_bounty_for_every_creep_and_step() {
    // The previous server was sampled exhaustively. Each row stores the first award and
    // the alternating increments verified across the entire sampled range.
    let mut rows = include_str!("fixtures/creep_bounties_025607d6.txt")
        .lines()
        .filter(|line| !line.starts_with('#'));
    for (name, def, last_step) in creep_bounty_cases() {
        let mut fields = rows
            .next()
            .expect("a row for each creep")
            .split_ascii_whitespace();
        assert_eq!(fields.next(), Some(name.as_str()));
        assert_eq!(
            fields
                .next()
                .expect("last step")
                .parse::<u32>()
                .expect("step count"),
            last_step,
            "{name}"
        );
        let [mut expected, odd, even]: [[i32; 3]; 3] = std::array::from_fn(|_| {
            std::array::from_fn(|_| {
                fields
                    .next()
                    .expect("bounty field")
                    .parse()
                    .expect("amount")
            })
        });
        assert!(fields.next().is_none(), "{name}: extra fields");
        for step in 0..=last_step {
            let (gold, experience) = def.upgraded_bounty(step);
            assert_eq!(
                [gold.min, gold.max, experience],
                expected,
                "{name} step {step}"
            );
            let increment = if step.is_multiple_of(2) { odd } else { even };
            for (value, change) in expected.iter_mut().zip(increment) {
                *value += change;
            }
        }
    }
    assert!(rows.next().is_none(), "unexpected creep rows");
}

#[test]
fn upgraded_creep_stats_and_bounties_match_both_sides_installed_rows() {
    for (def, scripts, hp_gain, damage_gain, gold_gain) in installed_creep_rows() {
        for (side, script) in [Team::Radiant, Team::Dire].into_iter().zip(scripts) {
            for intervals in [0, 2, rules::WAVE_UPGRADE_CAP + 1] {
                let combat = if def.tier == Some(dotaoss_proto::CreepTier::Mega) {
                    rules::WAVE_UPGRADE_CAP
                } else {
                    intervals.min(rules::WAVE_UPGRADE_CAP)
                } as i32;
                let mut world = World::new(&crate::KITS);
                let creep = world.spawn_creep(def, side, Vec2::from_ints(5000, 5000), 0, intervals);
                world.settle();
                let stats = world.stats.get(creep).expect("settled creep");
                assert_installed_creep_stats(&world, creep, stats, script);
                assert_eq!(
                    stats.max_hp.to_int(),
                    script.first("StatusHealth").int() + combat * hp_gain,
                    "{} health",
                    script.key
                );
                assert_eq!(
                    stats.damage,
                    script.first("AttackDamageMin").int() + combat * damage_gain,
                    "{} damage",
                    script.key
                );
                assert_eq!(
                    stats.damage + stats.damage_spread,
                    script.first("AttackDamageMax").int() + combat * damage_gain,
                    "{} damage spread",
                    script.key
                );
                assert_eq!(
                    stats.armor.to_int(),
                    script.first("ArmorPhysical").int(),
                    "{} armor",
                    script.key
                );
                let bounty = world.bounty.get(creep).expect("creep bounty");
                assert_eq!(
                    bounty.gold.min,
                    script.first("BountyGoldMin").int() + intervals as i32 * gold_gain,
                    "{} minimum gold",
                    script.key
                );
                assert_eq!(
                    bounty.gold.max,
                    script.first("BountyGoldMax").int() + intervals as i32 * gold_gain,
                    "{} maximum gold",
                    script.key
                );
                assert_eq!(
                    bounty.xp,
                    script.first("BountyXP").int(),
                    "{} experience",
                    script.key
                );
            }
        }
    }
}

fn assert_installed_creep_stats(
    world: &World,
    creep: crate::game::Entity,
    stats: &Stats,
    script: dotaoss_core::ScriptData,
) {
    assert_eq!(
        world.level.get(creep).map_or(1, |level| level.0 as i32),
        script.first("Level").int(),
        "{} NPC level",
        script.key
    );
    assert_eq!(
        stats.max_mana.to_int(),
        script.first("StatusMana").int(),
        "{} mana",
        script.key
    );
    assert_eq!(
        stats.attack_range.to_int(),
        script.first("AttackRange").int(),
        "{} attack range",
        script.key
    );
    assert_eq!(
        stats.attack_time,
        script.first("AttackRate").0 as u32,
        "{} attack time",
        script.key
    );
    assert_eq!(
        stats.hp_regen,
        Fixed::from_ratio(
            script.first("StatusHealthRegen").0,
            1000 * rules::TICKS_PER_SECOND as i32
        ),
        "{} health regeneration",
        script.key
    );
    assert_eq!(
        stats.mana_regen,
        Fixed::from_ratio(
            script.first("StatusManaRegen").0,
            1000 * rules::TICKS_PER_SECOND as i32
        ),
        "{} mana regeneration",
        script.key
    );
    assert_eq!(
        stats.magic_resist.to_basis_points(),
        100 * script.first("MagicalResistance").int(),
        "{} magic resistance",
        script.key
    );
}

type InstalledCreepRow = (
    &'static UnitDef,
    [dotaoss_core::ScriptData; 2],
    i32,
    i32,
    i32,
);

fn installed_creep_rows() -> [InstalledCreepRow; 6] {
    use dotaoss_core::creep_data::*;
    [
        (
            &SUPER_MELEE_CREEP,
            [GOODGUYS_MELEE_UPGRADED, BADGUYS_MELEE_UPGRADED],
            19,
            2,
            0,
        ),
        (
            &MEGA_MELEE_CREEP,
            [GOODGUYS_MELEE_UPGRADED_MEGA, BADGUYS_MELEE_UPGRADED_MEGA],
            19,
            2,
            0,
        ),
        (
            &SUPER_RANGED_CREEP,
            [GOODGUYS_RANGED_UPGRADED, BADGUYS_RANGED_UPGRADED],
            18,
            3,
            3,
        ),
        (
            &MEGA_RANGED_CREEP,
            [GOODGUYS_RANGED_UPGRADED_MEGA, BADGUYS_RANGED_UPGRADED_MEGA],
            18,
            3,
            3,
        ),
        (
            &dotaoss_core::SUPER_SIEGE_CREEP,
            [GOODGUYS_SIEGE_UPGRADED, BADGUYS_SIEGE_UPGRADED],
            0,
            0,
            0,
        ),
        (
            &dotaoss_core::MEGA_SIEGE_CREEP,
            [GOODGUYS_SIEGE_UPGRADED_MEGA, BADGUYS_SIEGE_UPGRADED_MEGA],
            0,
            0,
            0,
        ),
    ]
}

#[test]
fn dirty_stats_match_a_full_recompute_for_dynamic_hero_stats() {
    use super::support::HeroTestFixture;
    use dotaoss_proto::HeroId;

    for hero in [
        HeroId::HUSKAR,
        HeroId::BLOODSEEKER,
        HeroId::SLARDAR,
        HeroId::NIGHT_STALKER,
        HeroId::PUDGE,
        HeroId::SILENCER,
        HeroId::NECROPHOS,
        HeroId::LION,
        HeroId::ABYSSAL_UNDERLORD,
    ] {
        let mut fixture = HeroTestFixture::new(hero, 400);
        fixture.set_level_and_skills(fixture.hero, 18, [4, 4, 4, 3]);
        fixture.world.clock_shift.day = dotaoss_proto::Ticks::new(rules::TICKS_PER_SECOND * 300);
        fixture.world.health.get_mut(fixture.hero).unwrap().hp = Fixed::from_int(80);
        fixture.world.health.get_mut(fixture.foe).unwrap().hp = Fixed::from_int(100);
        fixture.step(2);
        fixture.world.flush_dirty_stats();
        fixture.world.assert_dirty_complete();
    }
}

#[test]
fn dirty_stats_match_a_full_recompute_for_illusions_neutrals_and_tormentor() {
    use super::support::HeroTestFixture;
    use crate::game::{IllusionLifetime, IllusionSpec, NeutralSlot};
    use dotaoss_proto::HeroId;

    let mut fixture = HeroTestFixture::new(HeroId::SVEN, 400);
    let world = &mut fixture.world;
    let tormentor = plain_creep(world);
    world
        .def
        .insert(tormentor, Def::new(&dotaoss_core::TORMENTOR));
    let bag = world.inventory.get_mut(fixture.hero).unwrap();
    let mana_draught = dotaoss_core::item_by_key("item_mana_draught").unwrap();
    bag.neutral = Some(NeutralSlot {
        artifact: fresh_stack(mana_draught, 0),
        enchantment: fresh_stack(
            dotaoss_core::item_by_key("item_enhancement_brawny").unwrap(),
            0,
        ),
        tier: 1,
    });
    let illusion = world
        .spawn_illusion(IllusionSpec {
            owner: fixture.hero,
            template_unit: fixture.hero,
            pos: fixture.mid,
            facing: Default::default(),
            dealt_bp: 5_000,
            taken_bp: rules::NOMINAL_BP,
            item_potency: dotaoss_core::ItemPotency::ILLUSION,
            inflictor: None,
            lifetime: IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .unwrap();
    world.step();
    world.flush_dirty_stats();
    world.assert_dirty_complete();
    assert!(world.stats.get(illusion).is_some());
    assert!(world.stats.get(tormentor).unwrap().min_armor.is_some());
}

#[test]
fn cross_owner_spectre_illusion_ignores_template_talents_in_phase() {
    assert_cross_owner_spectre_illusion_tracks_template(World::ensure_stats);
}

#[test]
fn cross_owner_spectre_illusion_ignores_template_talents_at_flush() {
    assert_cross_owner_spectre_illusion_tracks_template(|world, _| world.flush_dirty_stats());
}

fn assert_cross_owner_spectre_illusion_tracks_template(
    settle: impl Fn(&mut World, crate::game::Entity),
) {
    use super::support::HeroTestFixture;
    use crate::game::{IllusionLifetime, IllusionSpec};
    use dotaoss_proto::{HeroId, TalentSlot};

    let mut fixture = HeroTestFixture::new(HeroId::SPECTRE, 400);
    let spectre = fixture.hero;
    fixture.set_level_and_skills(spectre, 25, [0; 4]);
    let world = &mut fixture.world;
    let illusion = world
        .spawn_illusion(IllusionSpec {
            owner: fixture.foe,
            template_unit: spectre,
            pos: fixture.mid,
            facing: Default::default(),
            dealt_bp: 5_000,
            taken_bp: rules::NOMINAL_BP,
            item_potency: dotaoss_core::ItemPotency::ILLUSION,
            inflictor: None,
            lifetime: IllusionLifetime::OnIllusion(300),
            bounty_override: None,
            copy_hp_mana: true,
        })
        .unwrap();
    let amps = |world: &World| {
        let stats = world.stats.get(illusion).unwrap();
        [stats.physical_amp_bp, stats.magic_amp_bp, stats.pure_amp_bp]
    };
    world.flush_dirty_stats();
    let before = amps(world);
    let talent = TalentSlot::of::<7>();
    assert_eq!(
        world.abilities.get(spectre).unwrap().talent_key(talent),
        Some("special_bonus_unique_spectre_4")
    );
    assert!(world.learn_talent(spectre, talent));
    world.ensure_stats(spectre);
    settle(world, illusion);
    assert_eq!(amps(world), before);
    world.assert_dirty_complete();

    world.flush_dirty_stats();
    assert!(world.despawn(spectre));
    settle(world, illusion);
    assert_eq!(amps(world), before);
    world.assert_dirty_complete();
}

#[test]
fn idle_lane_creep_skips_stat_flush_after_its_first_tick() {
    let mut world = World::new(&crate::KITS);
    let creep = world.spawn_unit(&MELEE_CREEP, Team::Radiant, Vec2::from_ints(9000, 9000));
    world.settle();
    assert!(world.stats_were_flushed(creep));
    world.step();
    assert!(!world.stats_were_flushed(creep));
}

#[test]
fn settled_shadow_fiend_reuses_stats_with_an_unchanged_book() {
    let mut fixture =
        super::support::HeroTestFixture::new(dotaoss_proto::HeroId::SHADOW_FIEND, 400);
    fixture.world.flush_dirty_stats();
    assert!(!fixture.world.needs_stat_settlement(fixture.hero, &mut None));
    fixture.world.step();
    assert!(!fixture.world.stats_were_flushed(fixture.hero));
}

#[test]
fn bag_clock_invalidates_stats_when_boots_become_unmuted() {
    let mut fixture =
        super::support::HeroTestFixture::new(dotaoss_proto::HeroId::SHADOW_FIEND, 400);
    let world = &mut fixture.world;
    let mut boots = fresh_stack(ItemId::BOOTS, 0);
    boots.mute = 2;
    world.inventory.get_mut(fixture.hero).unwrap().slots[0] = Some(boots);
    world.flush_dirty_stats();
    let muted = world.stats.get(fixture.hero).unwrap().move_speed;

    world.tick_gear();
    world.flush_dirty_stats();
    assert!(!world.stats_were_flushed(fixture.hero));

    world.tick_gear();
    world.flush_dirty_stats();
    assert!(world.stats.get(fixture.hero).unwrap().move_speed > muted);
}

#[test]
fn a_consumed_moon_shard_invalidates_the_seats_cached_stats() {
    let mut fixture =
        super::support::HeroTestFixture::new(dotaoss_proto::HeroId::SHADOW_FIEND, 400);
    let world = &mut fixture.world;
    let before = world.stats.get(fixture.hero).unwrap().attack_speed;
    assert!(world.grant_upgrade_on(fixture.hero, dotaoss_core::HeroUpgrade::MoonShard));
    world.ensure_stats(fixture.hero);
    assert_eq!(
        world.stats.get(fixture.hero).unwrap().attack_speed - before,
        Fixed::from_int(dotaoss_core::MOON_SHARD_CONSUMED_AS)
    );
}

#[test]
fn oblivion_savant_reads_tower_losses_between_stat_flushes() {
    let mut fixture = super::support::HeroTestFixture::new(dotaoss_proto::HeroId::PUGNA, 400);
    let world = &mut fixture.world;
    world.flush_dirty_stats();
    let before = world.stats.get(fixture.hero).unwrap().spell_amp_bonus_bp;
    world.pugna.destroyed_towers += 1;
    world.ensure_stats(fixture.hero);
    assert!(world.stats.get(fixture.hero).unwrap().spell_amp_bonus_bp > before);
    world.pugna.destroyed_towers += 1;
    let before = world.stats.get(fixture.hero).unwrap().spell_amp_bonus_bp;
    world.flush_dirty_stats();
    assert!(world.stats.get(fixture.hero).unwrap().spell_amp_bonus_bp > before);
}

#[test]
fn map2_stat_flush_skips_most_bodies_in_lane_play() {
    use dotaoss_proto::{HeroId, Pick, SlotId};

    let mut config = config_with_rules(MapId(0), dotaoss_proto::RulePreset::SoloMid);
    config.picks.push(Pick {
        slot: SlotId::of::<1>(),
        team: Team::Dire,
        hero: HeroId::SHADOW_FIEND,
    });
    let mut world = World::for_match(&crate::KITS, &config, config.rng());
    world.clock_shift.game = dotaoss_proto::Ticks::new(world.schedule().first_wave() - 1);
    // Sample live waves and camps after the first minute's natural spawns.
    for _ in 0..=rules::NEUTRAL_SPAWN_PERIOD_TICKS {
        world.step();
    }
    let mut total = 0;
    let mut derived = 0;
    for _ in 0..1_800 {
        world.step();
        let (flushed, population) = world.stats_flush_counts();
        derived += flushed;
        total += population;
    }
    eprintln!(
        "Map2 stat flushes: {derived}/{total} ({:.3})",
        derived as f64 / total as f64
    );
    assert!(
        2 * derived < total,
        "Map2 should reuse the cache for most bodies"
    );
}

#[test]
fn corrosive_weaponry_rank_changes_update_a_creep_that_keeps_its_stacks() {
    use super::support::HeroTestFixture;
    use dotaoss_core::{Dispel, StatDelta};
    use dotaoss_proto::{AbilityId, EffectId, HeroId};

    let mut fixture = HeroTestFixture::new(HeroId::ALCHEMIST, 400);
    let world = &mut fixture.world;
    let creep = plain_creep(world);
    let stacks = ModifierKind::stacks_mod(
        EffectId::CORROSIVE_WEAPONRY,
        Dispel::Basic,
        5,
        5,
        StatDelta::ZERO,
    );
    world.put_modifier(
        creep,
        Modifier::from_delta(
            stacks,
            Some(fixture.hero),
            Some(Inflictor::Ability(AbilityId::CORROSIVE_WEAPONRY)),
            Some(120),
        ),
    );
    world.flush_dirty_stats();
    assert!(world.stats_were_flushed(creep));
    let speed = world.stats.get(creep).unwrap().move_speed;
    let book = world.abilities.get_mut(fixture.hero).unwrap();
    book.slots
        .iter_mut()
        .find(|slot| slot.id == AbilityId::CORROSIVE_WEAPONRY)
        .unwrap()
        .level = 4;
    world.flush_dirty_stats();
    assert!(world.stats_were_flushed(creep));
    assert!(world.stats.get(creep).unwrap().move_speed < speed);
    let speed = world.stats.get(creep).unwrap().move_speed;
    learn_stat_test_talent(
        world,
        fixture.hero,
        "special_bonus_unique_alchemist_weaponry_power",
    );
    world.ensure_stats(fixture.hero);
    world.ensure_stats(creep);
    assert!(world.stats.get(creep).unwrap().move_speed < speed);
    assert!(world.wears(creep, stacks));
}

#[test]
fn beastmaster_talent_updates_a_neutral_dominated_by_the_helm() {
    use super::support::{HeroTestFixture, give_item};
    use crate::game::wire_id;
    use dotaoss_core::NeutralKind;
    use dotaoss_proto::{HeroId, SlotId, Target};

    let mut fixture = HeroTestFixture::new(HeroId::BEASTMASTER, 400);
    let world = &mut fixture.world;
    let helm = ItemId::HELM_OF_THE_DOMINATOR;
    give_item(world, fixture.hero, SlotId::of::<0>(), helm);
    let creep = world.spawn_neutral(
        NeutralKind::Kobold,
        fixture.mid + Vec2::from_ints(200, 0),
        0,
        0,
    );
    world.settle();
    assert!(world.use_item(
        fixture.hero,
        0,
        Target::Unit(wire_id(creep)),
        &mut Vec::new()
    ));
    world.flush_dirty_stats();
    let before = world.stats.get(creep).unwrap().max_hp;
    learn_stat_test_talent(world, fixture.hero, "special_bonus_unique_beastmaster_6");
    world.flush_dirty_stats();
    assert_eq!(
        world.stats.get(creep).unwrap().max_hp,
        before + Fixed::from_int(300)
    );
}

fn learn_stat_test_talent(world: &mut World, hero: crate::game::Entity, key: &str) {
    use dotaoss_proto::TalentSlot;

    let book = world.abilities.get_mut(hero).unwrap();
    let talent = (0..TalentSlot::COUNT)
        .filter_map(TalentSlot::new)
        .find(|&slot| book.talent_key(slot) == Some(key))
        .expect("talent in current ability book");
    book.talents = book.talents.with(talent).expect("valid talent slot");
}

fn timer_stat_mod(effect: dotaoss_proto::EffectId) -> dotaoss_core::DeltaModifier {
    ModifierKind::stat_mod(
        effect,
        dotaoss_core::StatDelta {
            move_speed_bp: percent_to_bp(if effect == dotaoss_proto::EffectId::FIREFLY {
                50
            } else {
                0
            }),
            attack_speed: if effect == dotaoss_proto::EffectId::FIREFLY {
                0
            } else {
                100
            },
            ..dotaoss_core::StatDelta::ZERO
        },
        dotaoss_core::ModFlags::NONE,
    )
}

#[test]
fn countdowns_invalidate_each_decaying_stat_modifier() {
    use ModifierKind::*;
    use dotaoss_proto::EffectId;

    let cases: [(dotaoss_core::DeltaModifier, u32, u8); 8] = [
        (PurgeSlow { rate: 6 }.into(), 6, 3),
        (
            SuppressBuff {
                speed_pct: 50,
                rate: 6,
            }
            .into(),
            6,
            3,
        ),
        (
            ModifierKind::RuneInvisibility.into(),
            dotaoss_core::INVISIBILITY_FADE_TICKS + 6,
            1,
        ),
        (
            ShadowStrike {
                slow_pct: 60,
                tick_damage: 0,
                period: Period::SECOND,
                since: 0,
                scepter_scream: false,
            }
            .into(),
            90,
            1,
        ),
        (
            BloodslingerDebuff {
                slow_min_pct: 0,
                slow_max_pct: 60,
                total_ticks: 6,
                dps: 0,
                since: 0,
            }
            .into(),
            6,
            3,
        ),
        (
            ViperStrike {
                dps: 0,
                move_slow_pct: 60,
                attack_slow: 60,
                since: 0,
            }
            .into(),
            6,
            3,
        ),
        (timer_stat_mod(EffectId::TIME_DILATION_SELFBUFF), 6, 3),
        (timer_stat_mod(EffectId::FIREFLY), 6, 3),
    ];
    for (kind, duration, changes) in cases {
        assert_countdown_changes_stats(kind, duration, changes);
    }
}

fn assert_countdown_changes_stats(kind: dotaoss_core::DeltaModifier, duration: u32, changes: u8) {
    let mut world = World::new(&crate::KITS);
    let creep = plain_creep(&mut world);
    let modifier = Modifier::from_delta(kind, None, None, Some(duration));
    assert!(modifier.modifier.clock_affects_stats(), "{kind:?}");
    world.modifiers.put_raw(creep, modifier);
    let pushed = world.modifiers.get_mut(creep).unwrap().last_mut().unwrap();
    if kind.kind == ModifierKind::RuneInvisibility {
        // Begin one tick before the fade threshold.
        pushed.ticks_left = crate::game::OptTicks::some(7);
    } else if matches!(kind.kind, ModifierKind::PurgeSlow { .. }) {
        // Skip the opening buckets where the movement floor masks changes.
        pushed.ticks_left = crate::game::OptTicks::some(4);
    } else if matches!(kind.kind, ModifierKind::ShadowStrike { .. }) {
        // Begin one tick before the first 1.0s (30-tick) slow decay step.
        pushed.ticks_left = crate::game::OptTicks::some(61);
    }
    world.flush_dirty_stats();
    for _ in 0..changes {
        let before = *world.stats.get(creep).unwrap();
        world.tick_gear();
        world.flush_dirty_stats();
        assert!(world.stats_were_flushed(creep), "{kind:?}");
        assert_ne!(*world.stats.get(creep).unwrap(), before, "{kind:?}");
    }
}

#[test]
fn ensuring_an_aura_receiver_notices_break_after_the_source_was_settled() {
    use dotaoss_core::{Buff, Stat};
    use dotaoss_proto::EffectId;

    let mut world = World::new(&crate::KITS);
    let source = plain_creep(&mut world);
    let receiver = plain_creep(&mut world);
    let aura = crate::game::StatBuff {
        effect: EffectId::BATTLE_HUNGER_SELF_MOVESPEED,
        buff: Buff::flat(&[(Stat::MaxHpPct, 50)]),
        undispellable: false,
    };
    world.put_modifier(
        receiver,
        aura.modifier(Some(source), None, None).with_breakable(true),
    );
    world.flush_dirty_stats();
    world.ensure_stats(receiver);
    let with_aura = world.stats.get(receiver).unwrap().max_hp;
    world.put_modifier(
        source,
        Modifier::new(ModifierKind::Broken, None, None, None),
    );
    world.ensure_stats(source);
    world.ensure_stats(receiver);
    assert!(world.stats.get(receiver).unwrap().max_hp < with_aura);
}

#[test]
fn chilling_touch_cooldown_dirties_the_range_only_when_it_becomes_ready() {
    use crate::game::{AbilityBook, AbilityState};
    use dotaoss_proto::AbilityId;

    let mut world = World::new(&crate::KITS);
    let creep = plain_creep(&mut world);
    world.wtf = true;
    world.mana.insert(creep, Mana::new(Fixed::ZERO));
    world.abilities.insert(
        creep,
        AbilityBook {
            slots: vec![AbilityState {
                id: AbilityId::CHILLING_TOUCH,
                level: 1,
                cooldown: 2,
                auto_cast: true,
            }],
            ..AbilityBook::default()
        },
    );
    world.flush_dirty_stats();
    assert_eq!(
        world.stats.get(creep).unwrap().chilling_touch_range,
        Fixed::ZERO
    );

    world.tick_gear();
    world.flush_dirty_stats();
    assert!(!world.stats_were_flushed(creep));

    world.tick_gear();
    world.flush_dirty_stats();
    assert!(world.stats_were_flushed(creep));
    assert!(world.stats.get(creep).unwrap().chilling_touch_range > Fixed::ZERO);
}

#[test]
fn cached_structure_guard_expires_when_its_protector_falls() {
    let mut world = World::on_map(&crate::KITS, map_of(MapId(0)));
    let tower = |world: &World, tier| {
        let (_, _, at) = world
            .map
            .radiant_towers
            .iter()
            .copied()
            .find(|&(lane, level, _)| lane == rules::LANE_MID && level == tier)
            .expect("mid tower");
        structure_at(world, at)
    };
    let protector = tower(&world, 1);
    let guarded = tower(&world, 2);

    world.refresh_stats(); // Consume the initial Backdoor Protection writes.
    world.refresh_stats();
    assert!(world.stats.get(guarded).unwrap().invulnerable);
    assert!(!world.stats_were_flushed(guarded));

    world.health.get_mut(protector).unwrap().hp = Fixed::ZERO;
    world.refresh_stats();
    assert!(!world.stats.get(guarded).unwrap().invulnerable);
    assert!(!world.stats_were_flushed(guarded));
}

#[test]
fn modifier_admission_respects_pierces_and_waits_out_debuff_immunity() {
    use crate::game::{ApplyCtx, BkbRule, SrRule};

    let mut world = World::new(&crate::KITS);
    let unit = plain_creep(&mut world);
    let immunity = ModifierKind::SpellImmunity;
    world.put_modifier(unit, Modifier::new(immunity, None, None, None));
    let stun = Modifier::new(ModifierKind::Stunned, None, None, Some(90));
    let ctx = |immunity| ApplyCtx {
        target: unit,
        resistance: SrRule::Ignore,
        immunity,
    };

    world.apply_modifier(ctx(BkbRule::Respect), stun);
    assert!(!world.has_effect(unit, dotaoss_proto::EffectId::STUNNED));
    world.apply_modifier(ctx(BkbRule::Dormant), stun);
    assert!(!world.held(unit));
    world.take_modifier(unit, immunity, None);
    assert!(world.held(unit));

    world.put_modifier(unit, Modifier::new(immunity, None, None, None));
    world.apply_modifier(ctx(BkbRule::Pierce), stun);
    assert!(world.held(unit));
}

#[test]
fn slow_resistance_scales_flat_penalty_and_stat_mod_regen_and_additive_damage_taken() {
    use dotaoss_core::{ModFlags, ModifierKind, StatDelta, rules};
    use dotaoss_proto::{DamageKind, EffectId, EventKind, HeroId, ItemId, SlotId};

    let mut fx = super::support::HeroTestFixture::new(HeroId::AXE, 250);

    // 1. Declarative StatMod health regeneration (+10 HP/s = 10/30 per tick) is counted once, not twice.
    let base_regen = fx.world.stats.get(fx.hero).unwrap().hp_regen;
    fx.world.put_modifier(
        fx.hero,
        Modifier::from_delta(
            ModifierKind::stat_mod(
                EffectId(2),
                StatDelta {
                    hp_regen_hundredths: tenths_to_hundredths(100),
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            Some(fx.hero),
            None,
            Some(120),
        ),
    );
    fx.step(2);
    let delta_regen = fx.world.stats.get(fx.hero).unwrap().hp_regen - base_regen;
    assert!(
        (delta_regen.raw - Fixed::from_ratio(10, 30).raw).abs() <= 4,
        "StatMod +10 HP/s must add +10/30 per tick once, got {delta_regen:?}"
    );

    // 2. Slow Resistance reduces flat negative move_speed penalties (Sange and Yasha: 30% SR, +10% MS).
    super::support::give_item(
        &mut fx.world,
        fx.hero,
        SlotId::of::<0>(),
        ItemId::SANGE_AND_YASHA,
    );
    fx.step(2);
    assert_eq!(fx.world.stats.get(fx.hero).unwrap().slow_resist_bp, 3000);
    fx.world.put_modifier(
        fx.hero,
        Modifier::from_delta(
            ModifierKind::stat_mod(
                EffectId(1),
                StatDelta {
                    move_speed: -100,
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            Some(fx.foe),
            None,
            Some(120),
        ),
    );
    fx.step(2);
    let slowed_ms = fx.world.stats.get(fx.hero).unwrap().move_speed;
    assert!(
        (slowed_ms.raw - Fixed::from_ratio(539, 2).raw).abs() <= 4,
        "30% SR scales -100 flat slow to -70 -> (315-70)*1.10 = 269.5, got {slowed_ms:?}"
    );

    // 3. Multiple incoming damage reductions stack additively (-30% + -30% = 40% taken, not 49%).
    super::support::give_item(&mut fx.world, fx.hero, SlotId::of::<0>(), ItemId::HEART);
    for id in [EffectId(3), EffectId(4)] {
        fx.world.put_modifier(
            fx.hero,
            Modifier::from_delta(
                ModifierKind::stat_mod_stackable(
                    id,
                    StatDelta {
                        incoming_damage_bp: percent_to_bp(-30),
                        ..StatDelta::ZERO
                    },
                    ModFlags::NONE,
                ),
                Some(fx.hero),
                None,
                Some(120),
            ),
        );
    }
    fx.step(2);
    fx.world.hits.push_back(
        crate::game::Hit::spell_damage(
            Some(fx.foe),
            dotaoss_core::Credit::World,
            fx.hero,
            1000,
            DamageKind::Pure,
        )
        .at_share(rules::NOMINAL_BP),
    );
    let events = fx.world.step();
    let amounts: Vec<i32> = events
        .iter()
        .filter_map(|e| match e.kind() {
            EventKind::Damaged { target, amount, .. }
                if target == crate::game::wire_id(fx.hero) =>
            {
                Some(amount)
            }
            _ => None,
        })
        .collect();
    assert_eq!(amounts, [400]);
}

/// A bare melee creep: its def, zero health and no modifiers, nothing else.
fn plain_creep(world: &mut crate::game::World) -> crate::game::Entity {
    let creep = world.spawn();
    world
        .def
        .insert(creep, crate::game::Def::new(&dotaoss_core::MELEE_CREEP));
    world
        .health
        .insert(creep, crate::game::Health { hp: Fixed::ZERO });
    world
        .modifiers
        .insert(creep, crate::game::Modifiers::default());
    creep
}

/// Berserker's Blood mends by the share of health that Huskar lacks. A change of his maximum
/// moves his health along with it, and the stats settled with that change have to go by the health
/// he has then: settling the same world once more must change nothing.
#[test]
#[ignore = "pv3 RED: with a new maximum of health Berserker's Blood is settled by the health from before it, and mends a tick at a rate that a second settlement of the same world corrects"]
fn a_new_maximum_settles_the_regeneration_of_berserkers_blood_at_once() {
    use super::support::{HeroTestFixture, give_item};
    use dotaoss_proto::HeroId;

    let mut fixture = HeroTestFixture::new(HeroId::HUSKAR, 400);
    let huskar = fixture.hero;
    fixture.set_level_and_skills(huskar, 18, [4, 4, 4, 3]);
    let world = &mut fixture.world;
    let owner = *world.owner.get(huskar).expect("Huskar has a seat");
    world.health.get_mut(huskar).expect("Huskar's health").hp = Fixed::from_int(800);
    world.flush_dirty_stats();
    // Control: with his health alone changed, the stats are settled.
    world.assert_dirty_complete();
    let before = world.stats.get(huskar).expect("Huskar's stats").max_hp;
    let booster = dotaoss_core::item_by_key("item_vitality_booster").expect("the booster");
    // This settles the stats, with the new maximum in them.
    give_item(world, huskar, owner, booster);
    let after = world.stats.get(huskar).expect("Huskar's stats").max_hp;
    assert!(after > before);
    world.assert_dirty_complete();
}
