use crate::support;

use dotaoss_bot_sdk::BotSession;
use dotaoss_lua::{Limits, ScriptKind};
use dotaoss_proto::{AbilityId, EntityId, HeroId, SlotId, Team};
use std::sync::LazyLock;

/// The Radiant seat of a fresh match. Building the match dominates the catalogue sweeps, and the match is deterministic,
/// so every case starts from a clone of this one session.
static OPENING: LazyLock<BotSession> = LazyLock::new(|| {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    sessions.remove(0)
});

/// The Radiant seat after buying one Healing Salve, the item slot each item case rewrites.
static STOCKED: LazyLock<BotSession> = LazyLock::new(|| {
    let (mut local, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let buy = crate::support::issue(
        &mut sessions[0],
        dotaoss_client::IssuedOrder::hero(dotaoss_proto::Order::Buy {
            item: dotaoss_proto::ItemId::HEALING_SALVE,
        }),
    );
    let streams = local.step(&[&[buy], &[]]).expect("step");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        support::fold(session, stream);
    }
    sessions.remove(0)
});

fn ability_session(id: AbilityId, level: u8) -> BotSession {
    let mut session = OPENING.clone();
    let own = session.own_hero().expect("hero").id;
    support::advance(&mut session, |view| {
        let actor = view
            .units
            .iter_mut()
            .find(|unit| unit.id == own)
            .expect("actor");
        let mut ability = actor.abilities[0];
        ability.id = id;
        ability.level = Some(level);
        ability.set_cooldown_left(dotaoss_proto::Ticks::ZERO);
        ability.set_mana_cost(Some(dotaoss_core::ability_mana_cost(id, level)));
        actor.abilities = vec![ability];
        actor.mana = actor.max_mana;
        actor.attack_damage = 0;
        let mut target = actor.clone();
        target.id = EntityId::new(100_000, 0);
        target.team = Team::Dire;
        support::redact_enemy_unit(&mut target);
        target.owner = None;
        target.abilities.clear();
        target.items.clear();
        target.town_portal = None;
        target.effects.clear();
        if let Some(queue) = target.queue_mut() {
            queue.clear();
        }
        view.units.push(target);
        view.units.sort_by_key(|unit| unit.id);
    });
    session
}

fn assert_script(session: &BotSession, source: &str) {
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "catalogue",
        source.as_bytes(),
    )
    .expect("source");
    let turn = lua.think(session).expect("think");
    support::assert_ran_clean(&turn);
}

#[test]
fn a_neutral_stomp_exposes_its_core_damage_and_special_values() {
    let ability = dotaoss_core::NeutralAbility::WarStomp;
    let dotaoss_core::Spell::Cast {
        act: dotaoss_core::Act::Stomp { damage, radius, .. },
        ..
    } = ability.spell()
    else {
        panic!("stomp data")
    };
    let session = ability_session(ability.id(), 2);
    assert_script(
        &session,
        &format!(
            "function Think() local a=GetBot():GetAbilityByName('{}') assert(a) assert(a:GetSpecialValueInt('damage')=={}, 'neutral special damage') assert(a:GetSpecialValueInt('radius')=={}, 'neutral special radius') assert(a:GetAbilityDamage()=={}, 'neutral ability damage') end",
            ability.entry().def.key,
            dotaoss_core::at_level(damage, 2),
            dotaoss_core::at_level(radius, 2),
            dotaoss_core::at_level(damage, 2)
        ),
    );
}

#[test]
fn estimates_include_a_neutral_stomps_authoritative_damage() {
    let ability = dotaoss_core::NeutralAbility::WarStomp;
    let session = ability_session(ability.id(), 2);
    assert_script(
        &session,
        "function Think() local b=GetBot() local target=b:GetNearbyHeroes(1600,true,0)[1] assert(target) assert(b:GetEstimatedDamageToTarget(false,target,3,DAMAGE_TYPE_MAGICAL)>0, 'neutral spell estimate') end",
    );
}

fn existing_damage_value(ability: &dotaoss_core::AbilityDef, level: u8) -> i32 {
    if let Some(neutral) = dotaoss_core::NeutralAbility::of(ability.id) {
        return match *neutral.spell() {
            dotaoss_core::Spell::Cast {
                act:
                    dotaoss_core::Act::Stomp { damage, .. }
                    | dotaoss_core::Act::Chain { damage, .. }
                    | dotaoss_core::Act::Smash { damage, .. }
                    | dotaoss_core::Act::Pulses { damage, .. }
                    | dotaoss_core::Act::Ricochet { damage, .. }
                    | dotaoss_core::Act::Spikes { damage, .. },
                ..
            } => dotaoss_core::at_level(&damage, level),
            dotaoss_core::Spell::Cast {
                act: dotaoss_core::Act::Bolt { hero_damage, .. },
                ..
            } => hero_damage,
            dotaoss_core::Spell::Cast {
                act: dotaoss_core::Act::Roar(spec),
                ..
            } => spec.damage,
            dotaoss_core::Spell::Cast {
                act: dotaoss_core::Act::Grab(spec),
                ..
            } => spec.damage,
            dotaoss_core::Spell::Storm { near_dps, .. } => near_dps,
            dotaoss_core::Spell::Strike(dotaoss_core::Strike::Bash { damage, .. }) => {
                dotaoss_core::at_level(&damage, level)
            }
            dotaoss_core::Spell::Strike(dotaoss_core::Strike::Lay { dps, .. }) => {
                dotaoss_core::at_level(&dps, level)
            }
            dotaoss_core::Spell::Strike(dotaoss_core::Strike::Petrify { dps, .. }) => dps,
            _ => 0,
        };
    }
    let rank = usize::from(level - 1);
    let Some(data) = dotaoss_core::ability_data(ability.key) else {
        return 0;
    };
    if data.damage.is_none() {
        return 0;
    }
    let val = [
        "damage",
        "AbilityDamage",
        "base_damage",
        "strike_damage",
        "damage_per_second",
    ]
    .into_iter()
    .find_map(|key| data.find(key))
    .or_else(|| {
        data.values
            .iter()
            .find(|v| v.name.ends_with("_initial_damage"))
    })
    .or_else(|| {
        data.values.iter().find(|v| {
            v.name.ends_with("_damage")
                && !v.name.starts_with("bonus_")
                && !v.name.starts_with("scepter_")
                && !v.name.starts_with("shard_")
                && !v.name.starts_with("stack_")
                && !v.name.starts_with("bounce_")
                && !v.name.starts_with("strength_")
                && !v.name.starts_with("duration_")
                && !v.name.starts_with("cleave_")
                && !v.name.contains("_bonus_")
                && !v.name.contains("_echo_")
                && !v.name.contains("_per_")
        })
    });
    val.map_or(0, |v| v.at(rank).0 / 1000)
}

#[test]
fn every_catalogued_ability_reads_its_rank_and_shared_core_metadata() {
    for ability in dotaoss_core::ABILITIES
        .iter()
        .filter(|ability| !ability.retired)
    {
        for level in 1..=ability.max_level.max(1) {
            let session = ability_session(ability.id, level);
            let source = format!(
                "function Think() local a=GetBot():GetAbilityByName('{}') assert(a,'catalogue handle') assert(a:GetName()=='{}') assert(a:GetLevel()=={}) assert(a:GetSpecialValueInt('AbilityManaCost')=={}) assert(a:GetSpecialValueInt('AbilityCooldown')=={}) assert(a:GetSpecialValueInt('AbilityCastRange')=={}) assert(a:GetAbilityDamage()=={},'base damage') assert(a:GetSpecialValueInt('__unknown_catalogue_field')==0) end",
                ability.dota_key(),
                ability.dota_key(),
                level,
                dotaoss_core::ability_mana_cost(ability.id, level),
                dotaoss_core::ability_cooldown(ability.id, level)
                    / dotaoss_core::rules::TICKS_PER_SECOND,
                dotaoss_core::ability_cast_range(ability.id, level),
                existing_damage_value(ability, level)
            );
            assert_script(&session, &source);
        }
    }
}

#[test]
fn every_damaging_neutral_cast_uses_its_typed_core_values_in_lua() {
    for entry in dotaoss_core::NEUTRAL_ABILITIES {
        if !matches!(entry.spell, dotaoss_core::Spell::Cast { .. }) {
            continue;
        }
        let level = entry.def.max_level.max(1);
        if existing_damage_value(&entry.def, level) == 0 {
            continue;
        }
        let session = ability_session(entry.def.id, level);
        assert_script(
            &session,
            "function Think() local b=GetBot() local t=b:GetNearbyHeroes(1600,true,0)[1] assert(t) assert(b:GetEstimatedDamageToTarget(false,t,10,DAMAGE_TYPE_ALL)>0,'catalogue cast contributes damage') end",
        );
    }
}

fn item_session(id: dotaoss_proto::ItemId, level: u8) -> BotSession {
    let mut session = STOCKED.clone();
    let own = session.own_hero().expect("hero").id;
    support::advance(&mut session, |view| {
        let unit = view
            .units
            .iter_mut()
            .find(|unit| unit.id == own)
            .expect("actor");
        let item = unit.items[0].as_mut().expect("fixture item");
        item.id = id;
        item.level = level;
    });
    session
}

#[test]
fn item_special_values_follow_the_received_rank_instead_of_the_first_rank() {
    let item = dotaoss_core::item_by_key("item_roshans_banner").expect("ranked catalogue item");
    let session = item_session(item, 3);
    let expected = dotaoss_core::item_def(item)
        .expect("item")
        .value("radius")
        .expect("radius")[2]
        .0
        / 1000;
    assert_script(
        &session,
        &format!(
            "function Think() local item=GetBot():GetItemInSlot(0) assert(item) assert(item:GetLevel()==3) assert(item:GetSpecialValueInt('radius')=={expected},'ranked item value') end"
        ),
    );
}

#[test]
fn every_item_numeric_field_is_read_from_the_catalogue_at_its_received_rank() {
    for item in dotaoss_core::ITEMS
        .iter()
        .filter(|item| !item.retired && !item.values.is_empty())
    {
        let levels = item
            .values
            .iter()
            .map(|(_, values)| values.len())
            .max()
            .expect("fields")
            .max(1);
        for level in 1..=levels {
            let mut source =
                String::from("function Think() local item=GetBot():GetItemInSlot(0) assert(item) ");
            for (key, values) in item.values {
                let value = values
                    .get(level - 1)
                    .or_else(|| values.last())
                    .expect("nonempty catalogue field")
                    .0
                    / 1000;
                source.push_str(&format!(
                    "assert(item:GetSpecialValueInt('{key}')=={value},'{key}') "
                ));
            }
            source.push_str("end");
            assert_script(
                &item_session(item.id, u8::try_from(level).expect("bounded item ranks")),
                &source,
            );
        }
    }
}

#[test]
fn utility_abilities_expose_core_effect_values_separately_from_channel_time() {
    // courier_burst: duration 6, movement_speed 50; courier_shield: duration 2;
    // ability_capture: base_capture_time 6.0; ability_lamp_use: active 420, inactive 120.
    let cases = [
        (AbilityId::BURST, "duration", 6),
        (AbilityId::BURST, "bonus_movement_speed", 50),
        (AbilityId::SHIELD, "duration", 2),
        (AbilityId::CAPTURE, "base_capture_time", 6),
        (AbilityId::LAMP_USE, "active_duration", 420),
        (AbilityId::LAMP_USE, "inactive_duration", 120),
    ];
    for (id, key, expected) in cases {
        let definition = dotaoss_core::ability_def(id).expect("utility ability");
        assert_script(
            &ability_session(id, 1),
            &format!(
                "function Think() local a=GetBot():GetAbilityByName('{}') assert(a) assert(a:GetSpecialValueInt('{key}')=={expected},'{key}') assert(a:GetSpecialValueInt('AbilityChannelTime')=={}) end",
                definition.key,
                definition.duration / dotaoss_core::rules::TICKS_PER_SECOND
            ),
        );
    }
}

fn changed_view(
    mut session: BotSession,
    change: impl FnOnce(&mut dotaoss_proto::WorldView, EntityId),
) -> BotSession {
    let own = session.own_hero().expect("actor").id;
    support::advance(&mut session, |view| change(view, own));
    session
}

#[test]
fn petrify_projects_physical_damage_without_a_magical_contribution() {
    let session = changed_view(
        ability_session(dotaoss_core::NeutralAbility::Petrify.id(), 2),
        |view, own| {
            let actor = view
                .units
                .iter_mut()
                .find(|unit| unit.id == own)
                .expect("actor");
            actor.hp = 1;
            actor.attack_damage = 0;
        },
    );
    assert_script(
        &session,
        "function Think() local b=GetBot() local t=b:GetNearbyHeroes(1600,true,0)[1] assert(t) assert(b:GetEstimatedDamageToTarget(false,t,2,DAMAGE_TYPE_PHYSICAL)>0,'physical petrify burn') assert(b:GetEstimatedDamageToTarget(false,t,2,DAMAGE_TYPE_MAGICAL)==0,'no magical petrify burn') end",
    );
}

#[test]
fn a_grab_estimate_waits_for_its_channel_and_landing() {
    let ability = dotaoss_core::NeutralAbility::GrabAndThrow;
    let dotaoss_core::Spell::Cast {
        act: dotaoss_core::Act::Grab(spec),
        ..
    } = ability.spell()
    else {
        panic!("grab data")
    };
    let before_landing_ms = ability.entry().def.point
        + spec.duration * 1000 / dotaoss_core::rules::TICKS_PER_SECOND / 2;
    assert_script(
        &ability_session(ability.id(), 1),
        &format!(
            "function Think() local b=GetBot() local t=b:GetNearbyHeroes(1600,true,0)[1] assert(t) assert(b:GetEstimatedDamageToTarget(false,t,{before_landing_ms}/1000,DAMAGE_TYPE_ALL)==0,'no damage before the throw lands') end"
        ),
    );
}

#[test]
fn a_grab_estimate_rejects_creep_targets() {
    let session = changed_view(
        ability_session(dotaoss_core::NeutralAbility::GrabAndThrow.id(), 1),
        |view, _| {
            let target = view
                .units
                .iter_mut()
                .find(|unit| unit.id.index() == 100_000)
                .expect("target");
            target.kind = dotaoss_proto::UnitKind::CreepMelee;
            target.hero = None;
        },
    );
    assert_script(
        &session,
        "function Think() local b=GetBot() local t=b:GetNearbyCreeps(1600,true)[1] assert(t) assert(b:GetEstimatedDamageToTarget(false,t,10,DAMAGE_TYPE_ALL)==0,'creeps cannot be grabbed') end",
    );
}

#[test]
fn growing_spells_use_the_received_game_clock_instead_of_the_transport_tick() {
    let ability = dotaoss_core::NeutralAbility::RoshanSlam;
    let session = changed_view(ability_session(ability.id(), 1), |view, _| {
        view.clock = Some(dotaoss_proto::ClockShift {
            game: dotaoss_proto::Ticks::new(10 * 60 * dotaoss_core::rules::TICKS_PER_SECOND),
            day: dotaoss_proto::Ticks::ZERO,
        });
    });
    let view = session.current().expect("view");
    let target = view
        .units
        .iter()
        .find(|unit| unit.id.index() == 100_000)
        .expect("target");
    let dotaoss_core::Spell::Cast {
        act:
            dotaoss_core::Act::Stomp {
                damage,
                growth: Some(growth),
                kind,
                ..
            },
        ..
    } = ability.spell()
    else {
        panic!("growing stomp")
    };
    let amount = growth.amount(
        dotaoss_core::at_level(damage, 1),
        1,
        view.game_tick().index(),
        dotaoss_core::rules::Schedule::of(session.statics().metadata().rules.pregame_ticks.count()),
    );
    let ratio = dotaoss_core::mitigate(
        1_000_000,
        *kind,
        target.armor,
        dotaoss_core::magic_resist_bp(target.magic_resist),
    );
    let expected = i64::from(amount) * i64::from(ratio) / 1_000_000;
    assert_script(
        &session,
        &format!(
            "function Think() local b=GetBot() local t=b:GetNearbyHeroes(1600,true,0)[1] assert(t) assert(b:GetEstimatedDamageToTarget(false,t,1,DAMAGE_TYPE_MAGICAL)=={expected},'received shifted game clock') end"
        ),
    );
}

fn neutral_buff_field(stat: dotaoss_core::Stat) -> Option<(&'static str, i32)> {
    use dotaoss_core::Stat;
    Some(match stat {
        // These item/hero-buff stats have no neutral script-number mapping.
        Stat::MoveFlat
        | Stat::DebuffAmpPct
        | Stat::SpellAmpPct
        | Stat::SpellLifestealPct
        | Stat::DamageReturnPct
        | Stat::TrueStrikeTaken
        | Stat::AttackProcHeroMagic
        | Stat::AttackProcCreepMagic
        | Stat::AttackRange
        | Stat::Vision
        | Stat::EvasionPct
        | Stat::CastRangeBonus => return None,
        Stat::RestorationCutPct => ("restoration_reduction", 1),
        Stat::RestorationAmpPct | Stat::OutgoingHealAmpPct => ("heal_amp", 1),
        Stat::MovePct => ("movement_speed_pct", 1),
        Stat::AttackSpeed => ("bonus_attack_speed", 1),
        Stat::Armor => ("bonus_armor", 1),
        Stat::BaseArmorPct => ("base_armor_pct", 1),
        Stat::MagicResistPct => ("magic_resistance", 1),
        Stat::MagicResistCreepPct => ("magic_resistance_creeps", 1),
        Stat::DamagePct | Stat::OutgoingAttackPct => ("damage_pct", 1),
        Stat::Damage => ("bonus_damage", 1),
        Stat::OutgoingPct => ("outgoing_damage_pct", 1),
        Stat::HpRegen => ("health_regen", 10),
        Stat::ManaRegen => ("mana_regen", 100),
        Stat::RegenCutPct => ("regen_reduction_pct", 1),
        Stat::LifestealPct => ("lifesteal_pct", 1),
        Stat::MaxHpPct => ("bonus_health_pct", 1),
        Stat::MagicTakenPct => ("magic_damage_taken_pct", 1),
        Stat::SpellAmpTakenPct => ("spell_amp", 1),
        Stat::CooldownPct => ("cooldown_reduction_pct", 1),
        Stat::AccuracyPct => ("accuracy_pct", 1),
        Stat::SlowResistPct => ("slow_resistance", 1),
        Stat::StatusResistPct => ("status_resistance", 1),
        Stat::IllusionAttackReductionPct => ("illusion_attack_reduction_pct", 1),
        Stat::IncomingDamagePct => ("incoming_damage_pct", 1),
    })
}

#[test]
fn every_catalogued_neutral_modifier_exposes_its_existing_numeric_stats() {
    use dotaoss_core::{Act, Spell, Strike, Then, Throe};
    for entry in dotaoss_core::NEUTRAL_ABILITIES {
        let buff = match entry.spell {
            Spell::Aura(aura) => Some(aura.buff),
            Spell::Storm { buff, .. }
            | Spell::Intrinsic { buff, .. }
            | Spell::Block { buff, .. } => Some(buff),
            Spell::Strike(Strike::Lay { buff, .. })
            | Spell::Throe(Throe::Rouse { buff, .. })
            | Spell::Cast {
                act: Act::Enrage { buff, .. },
                ..
            }
            | Spell::Cast {
                act:
                    Act::Stomp {
                        then: Then::Wear { buff, .. },
                        ..
                    },
                ..
            } => Some(buff),
            _ => None,
        };
        let Some(buff) = buff else { continue };
        let level = entry.def.max_level.max(1);
        let mut source = format!(
            "function Think() local a=GetBot():GetAbilityByName('{}') assert(a) ",
            entry.def.key
        );
        for (stat, _) in buff.stats {
            let (key, scale) = neutral_buff_field(stat)
                .unwrap_or_else(|| panic!("{stat:?} needs a neutral script-number mapping"));
            let expected = buff.get(stat, level) / scale;
            source.push_str(&format!(
                "assert(a:GetSpecialValueInt('{key}')=={expected},'{key}') "
            ));
            if stat == dotaoss_core::Stat::SpellAmpTakenPct {
                source.push_str(&format!(
                    "assert(a:GetSpecialValueInt('magic_damage_taken_pct')=={expected}) "
                ));
            }
        }
        source.push_str("end");
        assert_script(&ability_session(entry.def.id, level), &source);
    }
}
