//! Working out what each entity fights by, from scratch, every tick.

use bota_core::heroes::nyx_assassin::data::NYX_ASSASSIN_SCARAB_METABOLISM;
use bota_core::{
    AMPLIFY_DAMAGE_PCT, AMPLIFY_SPELL_AMP_BP, ARCANE_COOLDOWN_CUT_BP, ARCANE_MANA_CUT_BP, Buff,
    Carried, Growth, HASTE_RUNE_SPEED, INVISIBILITY_FADE_TICKS, ModifierKind, NeutralAbility, Odds,
    Regen, Stat, StatTalent, Talent, UnitDef, agility_armor, agility_attack_speed, cut_rate, fixed,
    intelligence_magic_resist_bp, item_def, regen, rules, scaled_primary_damage, soul_damage,
    spell_buff, stat_talent,
};
use bota_proto::{AbilityId, Attributes, EffectId, Fixed, ModifierSpec, TalentSlot};

use crate::game::{
    AbilityBook, AppliedModifiers, Def, Entity, EntityAllocator, Health, Illusion, Inventory,
    Level, MAX_COMBINED_MODIFIER_SCALE, Mana, Modifier, Modifiers, StatBonus, Stats, Table,
    Upgrades, disabled_in, has_debuff_immunity, modifier_suppressed_by_immunity,
};

use super::ancient_apparition::{chilling_touch_autocast_ready, chilling_touch_bonus_range};
use super::grenade::grenade_of;

/// What working out stats reads and writes.
pub struct StatsCx<'a> {
    pub entities: &'a EntityAllocator,
    pub lairs: &'a [crate::game::Lair],
    pub seats: &'a [crate::game::Seat],
    pub def: &'a Table<Def>,
    pub level: &'a Table<Level>,
    /// Upgrade intervals a creep spawned after.
    pub upgrades: &'a Table<Upgrades>,
    /// Health and damage a creep was raised with beyond its kind.
    pub bonus: &'a Table<StatBonus>,
    pub inventory: &'a Table<Inventory>,
    pub owner: &'a Table<bota_proto::SlotId>,
    pub team: &'a Table<bota_proto::Team>,
    pub modifiers: &'a Table<Modifiers>,
    pub applied: &'a Table<AppliedModifiers>,
    /// What each entity has learned, for what its passives are worth.
    pub abilities: &'a Table<AbilityBook>,
    /// Where the answer goes.
    pub stats: &'a mut Table<Stats>,
    /// Health, which follows its maximum.
    pub health: &'a mut Table<Health>,
    /// Mana, which follows its maximum.
    pub mana: &'a mut Table<Mana>,
    /// What each illusion is: the share of its hero's damage it deals and
    /// of the damage dealt to it that lands.
    pub illusion: &'a Table<Illusion>,
    /// Active Viper Scepter Nethertoxin boost state for Corrosive Skin magic resistance.
    pub viper: &'a crate::game::ViperState,
    pub ability_charges: &'a [crate::game::AbilityChargeSlot],
    pub timed_summons: &'a crate::game::TimedSummons,
    /// Active Outworld Destroyer Astral Imprisonment max-mana steals.
    pub od_mana_steals: &'a [crate::game::AstralManaSteal],
    /// Active Weaver Threads of Fate state for established thread bonus damage.
    pub weaver: &'a crate::game::WeaverState,
    /// Active Clinkz Death Pact bonus max HP state.
    pub clinkz: &'a crate::game::ClinkzState,
    pub rattletrap: &'a crate::game::RattletrapState,
    pub transform: &'a Table<crate::game::Transform>,
    /// Whether it is night, which every unit sees by.
    pub night: bool,
    /// Heroes whose Divine Regalia broke on death (M4).
    pub broken_regalia: &'a [Entity],
    /// Lane creeps currently pulled outside their lane corridor (`modifier_lane_creep_out_of_lane_slow`).
    pub out_of_lane_creeps: &'a [Entity],
    /// The one entity to rewrite, for one whose stats change within a tick (an item used that
    /// turns it ethereal); absent for every entity.
    pub only: Option<Entity>,
    pub wtf: bool,
    pub destroyed_towers: u16,
}

/// Rewrites every entity's [`Stats`] from the kind of unit it is, how far it
/// has been raised, and what is on it.
///
/// A pool follows its maximum: when the maximum moves, the pool keeps its
/// filled fraction, so a full pool stays full and a pool that held anything
/// is never left empty by the move alone. An entity with no stats behind it
/// yet has just been stood up, and stands up full.
pub fn derive_stats(cx: StatsCx<'_>) {
    let StatsCx {
        entities,
        lairs,
        seats,
        def,
        level,
        upgrades,
        bonus,
        inventory,
        owner,
        team,
        modifiers,
        applied,
        abilities,
        stats,
        health,
        mana,
        illusion: illusions,
        viper,
        ability_charges,
        timed_summons,
        od_mana_steals,
        weaver,
        clinkz,
        rattletrap,
        transform,
        night,
        broken_regalia,
        out_of_lane_creeps,
        destroyed_towers,
        only,
        wtf,
    } = cx;
    let all = only
        .is_none()
        .then(|| entities.iter())
        .into_iter()
        .flatten();
    for entity in only.into_iter().chain(all) {
        let Some(Def(kind)) = def.get(entity) else {
            continue;
        };
        let held = |of: fn(u32) -> ModifierKind| {
            modifiers.get(entity).map_or(0, |on_it| on_it.count_of(of))
        };
        let levels = level.get(entity).map_or(0, |l| i32::from(l.0.max(1) - 1));
        // A lane creep's upgrades come with its spawn; a neutral's are its
        // hidden neutral upgrade.
        let raised_by =
            upgrades.get(entity).map_or(0, |u| u.0) + held(ModifierKind::neutral_upgrade);
        let steps = i32::try_from(raised_by).unwrap_or(i32::MAX);
        let mut now = raised(kind, levels, steps, night);
        if let Some(bonus) = bonus.get(entity) {
            now.max_hp += Fixed::from_int(bonus.max_hp);
            now.damage += bonus.damage;
        }
        let wears = |kind: ModifierKind| {
            modifiers
                .get(entity)
                .is_some_and(|on_it| on_it.active().any(|held| held.kind == kind))
        };
        // An illusion takes no bonus attack damage, armor or magic
        // resistance from anything (Liquipedia, Illusions: their innate
        // negation of each, 100%).
        let illusion = wears(ModifierKind::Illusion);
        // Applied changes are folded in first and additively. Items,
        // attributes and every multiplier below land on top of them. A
        // world whose paces are scaled keeps its limits in proportion.
        let pace_scale_bp = applied
            .get(entity)
            .map_or(rules::NOMINAL_BP, |on_it| fold_applied(&mut now, on_it));
        let in_dragon_form = modifiers.get(entity).is_some_and(|on_it| {
            on_it
                .active()
                .any(|h| h.kind.effect_id() == EffectId::ELDER_DRAGON_FORM)
        });
        if in_dragon_form && now.projectile_speed.is_none() {
            now.projectile_speed = Some(Fixed::from_int(
                bota_core::heroes::dragon_knight::data::NPC_DOTA_HERO_DRAGON_KNIGHT
                    .projectile_speed,
            ));
        }
        let in_troll_melee = modifiers.get(entity).is_some_and(|on_it| {
            on_it
                .active()
                .any(|h| h.kind.effect_id() == EffectId::TROLL_MELEE_STANCE)
        });
        if in_troll_melee {
            let sw = &bota_core::heroes::troll_warlord::data::TROLL_WARLORD_SWITCH_STANCE;
            now.projectile_speed = None;
            now.attack_range = (now.attack_range
                - Fixed::from_int(sw.value("bonus_range").at(0).int()))
            .max(Fixed::from_int(150));
            now.attack_time = sw.value("base_attack_time").at(0).secs().0;
        }
        let meta_level = modifiers.get(entity).and_then(|on_it| {
            on_it.active().find_map(|h| {
                (h.kind.effect_id() == EffectId::METAMORPHOSIS)
                    .then(|| h.cached_radius.unwrap_or(0).max(0) as usize)
            })
        });
        if let Some(meta_lvl) = meta_level {
            if now.projectile_speed.is_none() {
                now.projectile_speed = Some(Fixed::from_int(
                    bota_core::heroes::terrorblade::data::NPC_DOTA_HERO_TERRORBLADE
                        .projectile_speed,
                ));
            }
            let meta_data = &bota_core::heroes::terrorblade::data::TERRORBLADE_METAMORPHOSIS;
            let meta_bat_ms = meta_data.value("base_attack_time").at(meta_lvl).0;
            if meta_bat_ms > 0 {
                now.attack_time = meta_bat_ms as u32;
            }
            now.damage += meta_data.value("bonus_damage").at(meta_lvl).int();
        }
        let ranged = now.projectile_speed.is_some();
        let holder_slot = owner.get(entity).copied();
        let regalia_broken = broken_regalia.contains(&entity);
        let carried = inventory.get(entity).filter(|_| !kind.porter).map(|bag| {
            super::gear::carried_bonus_for_holder_neutral(
                bag,
                ranged,
                illusion,
                holder_slot,
                regalia_broken,
            )
        });
        // Every percent change of the pace and of the main attack damage is
        // summed and taken once, and flat bonus damage is added after, as
        // Dota works movement speed and attack damage out.
        let journey = lairs
            .iter()
            .find(|l| l.unit == Some(entity))
            .and_then(|l| l.journey)
            .map(|j| j.modifier(entity));
        let debuff_immune = modifiers.get(entity).is_some_and(has_debuff_immunity);
        now.spell_immune |= debuff_immune;
        let spell_immune = now.spell_immune;
        let broken = modifiers.get(entity).is_some_and(|on_it| {
            on_it.active().any(|h| {
                !crate::game::modifier_suppressed_by_immunity(h, spell_immune) && h.kind.is_break()
            })
        });
        let has_item_debuff_immunity = modifiers.get(entity).is_some_and(|on_it| {
            on_it
                .active()
                .any(|h| bota_core::item_modifier(h.kind).is_some_and(|t| t.debuff_immune))
        });
        let working = || {
            modifiers
                .get(entity)
                .into_iter()
                .flat_map(|on_it| on_it.active())
                .chain(journey.iter())
                .filter(|held| {
                    !disabled_in(modifiers, held)
                        && !modifier_suppressed_by_immunity(held, debuff_immune)
                        && super::support::item_works(held.kind, spell_immune)
                        && !held.kind.seal_slow_suppressed(spell_immune)
                        && !super::silencer::scepter_curse_overlapped(held, modifiers.get(entity))
                })
                .filter(|held| {
                    !item_buff_outranked(held, modifiers.get(entity), spell_immune, modifiers)
                })
        };
        // What the items carried keep off a slow, of what the modifiers on it let through.
        let carried_slow_keep =
            rules::NOMINAL_BP - carried.as_ref().map_or(0, |carried| carried.slow_resist_bp);
        let unholy_slow_keep = working()
            .filter_map(|held| match held.kind {
                ModifierKind::UnholyStrength { item, .. } => {
                    let pct = item_def(item)
                        .map_or(0, |d| d.value_int("unholy_bonus_slow_resistance"))
                        .clamp(0, 99);
                    Some(rules::NOMINAL_BP - pct * rules::NOMINAL_BP / 100)
                }
                _ => None,
            })
            .fold(rules::NOMINAL_BP, |acc, keep| {
                acc * keep / rules::NOMINAL_BP
            });
        let mut slow_keep = resistance_keep(working(), Stat::SlowResistPct) * carried_slow_keep
            / rules::NOMINAL_BP
            * unholy_slow_keep
            / rules::NOMINAL_BP;
        // Magnus's Solid Core innate: 24% + 1% per hero level slow resistance and 50% knockback
        // resistance (respects Break).
        if !broken
            && !illusion
            && abilities.get(entity).is_some_and(|b| {
                b.slots
                    .iter()
                    .any(|s| s.id == bota_proto::AbilityId::SOLID_CORE && s.level > 0)
            })
        {
            let sc = &bota_core::heroes::magnataur::data::MAGNATAUR_SOLID_CORE;
            let base = sc.value("slow_resistance").first().int();
            let pct = (base + levels + 1).clamp(0, 99);
            let keep = rules::NOMINAL_BP - pct * rules::NOMINAL_BP / 100;
            slow_keep = slow_keep * keep / rules::NOMINAL_BP;
            let kb_bp = (sc.value("knockback_reduction").first().int().clamp(0, 100)
                * rules::NOMINAL_BP
                / 100)
                .clamp(0, rules::NOMINAL_BP);
            now.knockback_resist_bp = bota_core::resist_both(now.knockback_resist_bp, kb_bp);
        }
        now.slow_resist_bp = rules::NOMINAL_BP - slow_keep;
        let carried_status_keep = rules::NOMINAL_BP
            - carried
                .as_ref()
                .map_or(0, |carried| carried.status_resist_bp);
        let aeon_status_keep = if working().any(|h| h.kind == ModifierKind::ComboBreaker) {
            let pct = item_def(bota_proto::ItemId::AEON_DISK)
                .map_or(75, |d| d.value_int("status_resistance"))
                .clamp(0, 99);
            rules::NOMINAL_BP - pct * rules::NOMINAL_BP / 100
        } else {
            rules::NOMINAL_BP
        };
        now.status_resist_bp = rules::NOMINAL_BP
            - (rules::NOMINAL_BP - now.status_resist_bp)
                * resistance_keep(working(), Stat::StatusResistPct)
                / rules::NOMINAL_BP
                * carried_status_keep
                / rules::NOMINAL_BP
                * aeon_status_keep
                / rules::NOMINAL_BP;
        now.illusion_attack_taken_bp = resistance_keep(working(), Stat::IllusionAttackReductionPct);
        let mut sums = Sums::of(modifiers.get(entity));
        sums.pace.slow_keep_bp = slow_keep;
        if let Some(carried) = carried {
            add_carried(
                &mut now,
                &mut sums,
                &carried,
                illusion,
                night,
                kind.kind == bota_proto::UnitKind::Hero,
            );
        }
        if !illusion
            && seats
                .iter()
                .any(|seat| seat.unit == Some(entity) && seat.upgrades.moon_shard)
        {
            now.attack_speed += Fixed::from_int(bota_core::MOON_SHARD_CONSUMED_AS);
            if night {
                now.vision += Fixed::from_int(bota_core::MOON_SHARD_CONSUMED_NIGHT_VISION);
            }
        }
        let book = abilities.get(entity);
        let mut talent_magic_resist_pct = 0;
        let mut talent_hp_regen_tenths = 0;
        let mut talent_mp_regen_tenths = 0;
        if let Some(book) = book {
            now.attributes +=
                Attributes::all(rules::ATTRIBUTE_BONUS_POINTS * i32::from(book.attribute_bonus));
            if book.has_tree() {
                for slot in 0..TalentSlot::COUNT {
                    let t_slot = TalentSlot(slot);
                    if !book.talents.has(t_slot) {
                        continue;
                    }
                    let Some(key) = book.talent_key(t_slot) else {
                        continue;
                    };
                    let Some(bonus) = stat_talent(key) else {
                        continue;
                    };
                    match bonus {
                        StatTalent::Hp(v) => now.max_hp += Fixed::from_int(v),
                        StatTalent::Mana(v) => now.max_mana += Fixed::from_int(v),
                        StatTalent::HpRegen(tenths) => talent_hp_regen_tenths += tenths,
                        StatTalent::MpRegen(tenths) => talent_mp_regen_tenths += tenths,
                        StatTalent::Strength(v) => now.attributes.strength += Fixed::from_int(v),
                        StatTalent::Agility(v) => now.attributes.agility += Fixed::from_int(v),
                        StatTalent::Intelligence(v) => {
                            now.attributes.intelligence += Fixed::from_int(v);
                        }
                        StatTalent::AllStats(v) => now.attributes += Attributes::all(v),
                        StatTalent::Armor(v) => now.armor += kept(illusion, Fixed::from_int(v)),
                        StatTalent::MovementSpeed(v) => now.move_speed += Fixed::from_int(v),
                        StatTalent::AttackDamage(v) => sums.bonus_damage += kept(illusion, v),
                        StatTalent::AttackBaseDamage(v) => now.damage += kept(illusion, v),
                        StatTalent::AttackSpeed(v) => now.attack_speed += Fixed::from_int(v),
                        StatTalent::AttackRange(v) => now.attack_range += Fixed::from_int(v),
                        StatTalent::CastRange(v) => now.cast_range_bonus += v,
                        StatTalent::MagicResistance(v) => {
                            talent_magic_resist_pct += kept(illusion, v);
                        }
                        StatTalent::Evasion(v) => {
                            let ev = u8::try_from(v.clamp(0, 100)).unwrap_or(0);
                            now.evasion = now.evasion.or(Odds::percent(ev));
                        }
                        StatTalent::Lifesteal(v) => now.lifesteal_pct += v,
                        StatTalent::SpellLifesteal(v) => now.spell_lifesteal_pct += v,
                        StatTalent::SpellAmp(v) => now.spell_amp_pct += v,
                        StatTalent::SpellAoe(v) => now.aoe_bonus += v,
                        StatTalent::CooldownReduction(v) => {
                            let cut_bp = (v * rules::NOMINAL_BP / 100)
                                .clamp(-rules::NOMINAL_BP, rules::NOMINAL_BP);
                            now.cooldown_rate_bp = cut_rate(now.cooldown_rate_bp, cut_bp);
                        }
                        StatTalent::ManaReduction(v) => {
                            let cut_bp = (v * rules::NOMINAL_BP / 100)
                                .clamp(-rules::NOMINAL_BP, rules::NOMINAL_BP);
                            now.mana_cost_rate_bp = cut_rate(now.mana_cost_rate_bp, cut_bp);
                            now.mana_loss_rate_bp = cut_rate(now.mana_loss_rate_bp, cut_bp);
                        }
                        StatTalent::StatusResistance(v) => {
                            let keep = (100 - v.clamp(-100, 100)).max(0);
                            now.status_resist_bp = rules::NOMINAL_BP
                                - (rules::NOMINAL_BP - now.status_resist_bp) * keep / 100;
                        }
                        StatTalent::SlowResistance(v) => {
                            let keep = (100 - v.clamp(0, 100)).max(0);
                            sums.pace.slow_keep_bp = sums.pace.slow_keep_bp * keep / 100;
                            now.slow_resist_bp = rules::NOMINAL_BP - sums.pace.slow_keep_bp;
                        }
                        StatTalent::NightVision(v) => {
                            if night {
                                now.vision += Fixed::from_int(v);
                            }
                        }
                        StatTalent::Cleave(_) => {}
                    }
                }
            }
        }
        // A Break leaves the flesh heap whole, and the souls held work on:
        // it only stops new souls from being gathered (Liquipedia, Break).
        add_heap(&mut now, held(ModifierKind::flesh_heap), book);
        let add_attr = |attr: &mut Fixed, d: i16| {
            let d = i32::from(d);
            if d < 0 && *attr >= Fixed::ONE {
                *attr = (*attr + Fixed::from_int(d)).max(Fixed::ONE);
            } else {
                *attr += Fixed::from_int(d);
            }
        };
        for m in working() {
            match m.kind {
                ModifierKind::SwiftBlink { bonus_agi, .. } => {
                    now.attributes.agility += Fixed::from_int(bonus_agi);
                }
                ModifierKind::UnholyStrength {
                    item, ramp_ticks, ..
                } => {
                    now.attributes.strength +=
                        super::item_wave_e::unholy_strength_bonus_str(item, ramp_ticks);
                }
                ModifierKind::StatMod { effect, delta, .. } => {
                    add_attr(&mut now.attributes.strength, delta.str_delta);
                    add_attr(&mut now.attributes.agility, delta.agi_delta);
                    add_attr(&mut now.attributes.intelligence, delta.int_delta);
                    if effect == bota_proto::EffectId::BREAK_OF_DAWN && !night {
                        let pct = bota_core::heroes::dawnbreaker::BREAK_OF_DAWN_DATA
                            .find("max_vision_pct")
                            .map_or(15, |v| v.at(0).int());
                        now.vision += Fixed::from_int((now.vision.to_int() * pct) / 100);
                    }
                }
                ModifierKind::Periodic { delta, .. } => {
                    add_attr(&mut now.attributes.strength, delta.str_delta);
                    add_attr(&mut now.attributes.agility, delta.agi_delta);
                    add_attr(&mut now.attributes.intelligence, delta.int_delta);
                }
                ModifierKind::Stacks {
                    effect,
                    stacks,
                    per_stack,
                    ..
                } => {
                    if effect == bota_proto::EffectId::COLOSSAL {
                        let row = bota_core::heroes::primal_beast::COLOSSAL_DATA;
                        let base = row.value("base_slow_resist").at(0).0;
                        let per_stack = row.value("slow_resistance_per_threshold").at(0).0;
                        let sr_bp = ((base + i32::from(stacks) * per_stack) / 10).clamp(0, 9900);
                        sums.pace.slow_keep_bp = sums.pace.slow_keep_bp
                            * (rules::NOMINAL_BP - sr_bp)
                            / rules::NOMINAL_BP;
                        now.slow_resist_bp = rules::NOMINAL_BP - sums.pace.slow_keep_bp;
                        now.aoe_bonus += i32::from(stacks) / 2;
                    }
                    let delta = per_stack.scaled(stacks);
                    add_attr(&mut now.attributes.strength, delta.str_delta);
                    add_attr(&mut now.attributes.agility, delta.agi_delta);
                    add_attr(&mut now.attributes.intelligence, delta.int_delta);
                    if !broken && effect == EffectId::BLADEFORM && stacks > 0 {
                        let base_agi = kind.attributes.agility
                            + kind.per_level.attributes.agility * Fixed::from_int(levels);
                        let hero_lvl = (levels + 1).max(1);
                        let pct_milli = (2500 + 100 * hero_lvl) * i32::from(stacks);
                        now.attributes.agility += base_agi * Fixed::from_ratio(pct_milli, 100_000);
                    }
                }
                ModifierKind::BoneChill {
                    stacks,
                    str_loss_milli,
                    ..
                } => {
                    let loss = Fixed::from_ratio(
                        i32::from(stacks).saturating_mul(i32::from(str_loss_milli)),
                        1000,
                    );
                    now.attributes.strength = (now.attributes.strength - loss).max(Fixed::ZERO);
                }
                ModifierKind::GlaivesTransfer { amount, .. }
                    if super::silencer::glaives_transfer_active(entity, m, modifiers, entities) =>
                {
                    now.attributes.intelligence += Fixed::from_int(i32::from(amount));
                }
                ModifierKind::Counter {
                    effect: EffectId::BRAIN_DRAIN_GAIN,
                    count,
                } => {
                    now.attributes.intelligence +=
                        Fixed::from_int(count.min(i32::MAX as u32) as i32);
                }
                ModifierKind::Counter {
                    effect: EffectId::BRAIN_DRAIN_LOSS,
                    count,
                } => {
                    now.attributes.intelligence = (now.attributes.intelligence
                        - Fixed::from_int(count.min(i32::MAX as u32) as i32))
                    .max(Fixed::ONE);
                }
                _ => {}
            }
        }
        if !illusion
            && kind.kind == bota_proto::UnitKind::Hero
            && let Some(bag) = inventory.get(entity)
        {
            for stack in bag.slots.iter().take(rules::INVENTORY_SLOTS).flatten() {
                if stack.mute == 0
                    && let Some(def) = item_def(stack.id)
                    && def.passive_true_sight > 0
                {
                    now.true_sight = now.true_sight.max(rules::units(def.passive_true_sight));
                }
            }
        }
        add_essence_shift(&mut now, modifiers.get(entity));
        if working().any(|h| h.kind.effect_id() == EffectId::FLESH_GOLEM) {
            let fg_data = &bota_core::heroes::undying::data::UNDYING_FLESH_GOLEM;
            let str_pct = if let Some(book) = book {
                let idx = book
                    .slots
                    .iter()
                    .find(|s| s.id == bota_proto::AbilityId::FLESH_GOLEM && s.level > 0)
                    .map_or(0, |s| usize::from(s.level - 1).min(2));
                book.talented(fg_data.value("str_percentage"), idx).int()
            } else {
                fg_data.value("str_percentage").levels[0].int()
            };
            if str_pct != 0 {
                now.attributes.strength =
                    now.attributes.strength * Fixed::from_ratio(100 + str_pct, 100);
            }
        }
        if let Some(carried) = &carried
            && carried.intelligence_pct != 0
        {
            now.attributes.intelligence = now.attributes.intelligence
                * Fixed::from_ratio(100 + carried.intelligence_pct, 100);
        }
        if !illusion && working().any(|h| h.kind.effect_id() == EffectId::ORACLE_DECK_THE_WORLD) {
            let percent = bota_core::heroes::oracle::data::ORACLE_DIVINERS_DECK
                .value("int_bonus_pct")
                .at(0)
                .int();
            now.attributes.intelligence =
                now.attributes.intelligence * Fixed::from_ratio(100 + percent, 100);
        }
        // Ogre Magi's Dumb Luck innate (AD-ready: keyed on AbilityId::DUMB_LUCK):
        // locks Intelligence to 0 and grants max mana and mana regen from Strength.
        let mut dumb_luck_mp_regen_milli = 0;
        if let Some(book) = book
            && book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::DUMB_LUCK && s.level > 0)
        {
            now.attributes.intelligence = Fixed::ZERO;
            let mana_per_str = book
                .talented(
                    bota_core::heroes::ogre_magi::D_DUMB_LUCK.value("mana_per_str"),
                    0,
                )
                .0;
            let regen_per_str = book
                .talented(
                    bota_core::heroes::ogre_magi::D_DUMB_LUCK.value("mana_regen_per_str"),
                    0,
                )
                .0;
            let str_pts = now.attributes.strength.to_int().max(0);
            now.max_mana += Fixed::from_ratio(str_pts * mana_per_str, 1000);
            dumb_luck_mp_regen_milli = str_pts * regen_per_str;
        }
        if working().any(|held| held.kind.effect_id() == EffectId::SUPER_BLOOM) {
            let percent = super_bloom_value("strength_bonus");
            now.attributes.strength =
                now.attributes.strength * Fixed::from_ratio(100 + percent, 100);
        }
        let turn_slow = working()
            .filter(|held| held.kind.effect_id() == EffectId::STICKY_NAPALM)
            .map(|held| napalm_turn_slow(held, abilities))
            .max()
            .unwrap_or(0);
        now.turn_rate = (i32::from(now.turn_rate) * (100 - turn_slow) / 100)
            .max(i32::from(now.turn_rate > 0)) as u16;
        let (attribute_secondary_pct, attribute_damage_pct) =
            attribute_scales(book, broken, illusion);
        from_attributes(&mut now, attribute_secondary_pct, attribute_damage_pct);
        // Elder Titan's Natural Order base magic resistance reduction (before item/talent/modifier MR).
        let no_mr_pct = working()
            .filter(|h| h.kind.effect_id() == EffectId::NATURAL_ORDER_MAGIC_RESIST)
            .filter_map(|h| h.cached_radius)
            .max()
            .unwrap_or(0)
            .clamp(0, 100);
        if no_mr_pct > 0 {
            now.magic_resist_bp = now.magic_resist_bp * (100 - no_mr_pct) / 100;
        }
        now.move_speed += bright_speed_bonus(
            now.attributes.intelligence,
            book,
            broken,
            working().any(|held| held.kind.effect_id() == EffectId::SPIRIT_FORM),
        );
        if talent_magic_resist_pct != 0 {
            let resist_bp = (talent_magic_resist_pct * rules::NOMINAL_BP / 100)
                .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
            now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, resist_bp);
        }
        let base_armor =
            Fixed::from_ratio(kind.armor * 2 + kind.per_upgrade.armor_halves * steps, 2)
                + agility_armor(now.attributes);
        now.base_armor = base_armor;
        if let Some(carried) = &carried {
            add_carried_shares(&mut now, carried, illusion, kind.attack_speed);
        }
        sums.bonus_damage += kept(illusion, soul_damage(held(ModifierKind::souls), levels + 1));
        // What a breakable aura put on does nothing while its source is
        // broken.
        if wears(ModifierKind::SpellImmunity) && !has_item_debuff_immunity && !illusion {
            let bkb_mr_bp = 60 * rules::NOMINAL_BP / 100;
            now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, bkb_mr_bp);
        }
        let wearer = Wearer {
            base_armor,
            hero: kind.kind == bota_proto::UnitKind::Hero,
            ranged,
            illusion,
            sheltered_by_fountain: kind.fountain_shelters,
            night,
            hero_level: (levels + 1).clamp(1, i32::from(u8::MAX)) as u8,
            broken,
            melee_range_bonus: carried.as_ref().map_or(0, |c| c.melee_range),
            finger_kills: held(ModifierKind::finger_kills),
            finger_per_kill: book.map_or(rules::FINGER_DAMAGE_PER_KILL, |b| {
                b.talented(rules::FINGER_DAMAGE_PER_KILL_VALUE, 0).int()
            }),
            culling_level: book.map_or(0, |b| {
                usize::from(
                    b.slots
                        .iter()
                        .find(|s| s.id == bota_proto::AbilityId::CULLING_BLADE)
                        .map_or(1, |s| s.level.max(1))
                        - 1,
                )
            }),
        };
        // Tiny's Insurmountable innate: Status Resistance & Slow Resistance scaling with Strength.
        if !broken
            && !illusion
            && let Some(book) = book
            && book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::TINY_INSURMOUNTABLE && s.level > 0)
        {
            let str_int = now.attributes.strength.to_int().max(0);
            let slow_pct = bota_core::heroes::tiny::data::TINY_INSURMOUNTABLE
                .value("str_to_slow_resist_pct")
                .levels[0]
                .int();
            let status_pct = bota_core::heroes::tiny::data::TINY_INSURMOUNTABLE
                .value("str_to_status_resist_pct")
                .levels[0]
                .int();
            let add_slow_bp = (str_int * slow_pct).clamp(0, rules::NOMINAL_BP);
            let add_status_bp = (str_int * status_pct).clamp(0, rules::NOMINAL_BP);
            sums.pace.slow_keep_bp = (i64::from(sums.pace.slow_keep_bp)
                * i64::from(rules::NOMINAL_BP - add_slow_bp)
                / i64::from(rules::NOMINAL_BP)) as i32;
            now.slow_resist_bp = rules::NOMINAL_BP - sums.pace.slow_keep_bp;
            let status_keep = (i64::from(rules::NOMINAL_BP - now.status_resist_bp)
                * i64::from(rules::NOMINAL_BP - add_status_bp)
                / i64::from(rules::NOMINAL_BP)) as i32;
            now.status_resist_bp = rules::NOMINAL_BP - status_keep;
        }
        if let Some(carried) = &carried {
            sums.pace.change(carried.move_speed_pct);
        }
        add_modifiers(&mut now, &mut sums, working(), wearer, modifiers);
        apply_wave_modifiers(&mut now, working(), entity, abilities, team);
        // Elder Titan's Natural Order base armor reduction aura.
        let no_armor_pct = working()
            .filter(|h| h.kind.effect_id() == EffectId::NATURAL_ORDER_ARMOR)
            .filter_map(|h| h.cached_radius)
            .max()
            .unwrap_or(0)
            .clamp(0, 100);
        if no_armor_pct > 0 {
            now.armor -= wearer.base_armor * Fixed::from_ratio(no_armor_pct, 100);
        }
        // Sniper's Take Aim passive attack range bonus (breakable, inherited by illusions).
        if !wearer.broken
            && let Some(book) = book
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::TAKE_AIM && s.level > 0)
        {
            let idx = usize::from(slot.level - 1);
            now.attack_range += Fixed::from_int(
                book.talented(rules::TAKE_AIM_PASSIVE_RANGE_VALUE, idx)
                    .trunc(),
            );
        }
        // The crosshair reveals invisible targets while marked and in the world.
        if !now.out_of_world
            && working().any(|h| h.kind.effect_id() == EffectId::ASSASSINATE_TARGET)
        {
            now.hides = false;
        }
        // Viper's Corrosive Skin passive Magic Resistance (+10/15/20/25%, ramped up to +50%
        // with Scepter while standing in Nethertoxin). Breakable, not granted to illusions.
        if !wearer.broken
            && !wearer.illusion
            && let Some(cs_level) = book.and_then(|b| {
                b.slots
                    .iter()
                    .find(|s| s.id == bota_proto::AbilityId::CORROSIVE_SKIN && s.level > 0)
                    .map(|s| usize::from(s.level - 1))
            })
        {
            let base_pct =
                bota_core::ability_rank_value(&rules::CORROSIVE_SKIN_MAGIC_RESIST, cs_level);
            let ramp = u32::from(rules::NETHERTOXIN_MAX_DURATION_TICKS).max(1);
            let boost_ticks = u32::from(viper.boost_ticks(entity)).min(ramp);
            let resist_bp = (i64::from(base_pct)
                * i64::from(rules::NOMINAL_BP)
                * (100 * i64::from(ramp) + 50 * i64::from(boost_ticks))
                / (10_000 * i64::from(ramp)))
            .clamp(
                i64::from(rules::MIN_MAGIC_RESIST_BP),
                i64::from(rules::NOMINAL_BP),
            ) as i32;
            now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, resist_bp);
        }
        apply_shrink_ray_to_pool(&mut now, working());
        apply_warp_flare_range_cut(&mut now, working());
        // Wraith King's Vampiric Spirit innate lifesteal (breakable on WK, inherited by his skeletons).
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::VAMPIRIC_SPIRIT && s.level > 0)
        {
            let val = bota_core::heroes::wraith_king::VAMPIRIC_SPIRIT_DATA.value("vampiric_aura");
            let base = book.talented(val, 0);
            now.lifesteal_pct += (base.0 + 500 * i32::from(wearer.hero_level)) / 1000;
        }
        if let Some(wk) = working().find_map(|h| match h.kind {
            ModifierKind::BoneGuardSummon { .. } => h.source,
            _ => None,
        }) && let Some(wk_book) = abilities.get(wk)
            && wk_book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::VAMPIRIC_SPIRIT && s.level > 0)
        {
            let wk_broken = modifiers.get(wk).is_some_and(|on_wk| {
                let wk_immune = has_debuff_immunity(on_wk);
                on_wk
                    .active()
                    .any(|h| !modifier_suppressed_by_immunity(h, wk_immune) && h.kind.is_break())
            });
            if !wk_broken {
                let wk_lvl = i32::from(level.get(wk).map_or(1, |l| l.0.max(1)));
                let val =
                    bota_core::heroes::wraith_king::VAMPIRIC_SPIRIT_DATA.value("vampiric_aura");
                let base = wk_book.talented(val, 0);
                now.lifesteal_pct += (base.0 + 500 * wk_lvl) / 1000;
            }
        }
        // Anti-Mage's Counterspell passive Magic Resistance (+14/21/28/35%, +10% talent).
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::MARCI_BODYGUARD && s.level > 0)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let bd = &bota_core::heroes::marci::data::MARCI_BODYGUARD;
            now.lifesteal_pct += book.talented(bd.value("lifesteal_pct"), idx).int();
            sums.damage_pct += book.talented(bd.value("bonus_damage"), idx).int();
        }
        // Marci's Bodyguard allied lifesteal share (75% of Marci's passive lifesteal).
        if let Some(marci) = working().find_map(|h| {
            (h.kind.effect_id() == EffectId::MARCI_BODYGUARDED)
                .then_some(h.source)
                .flatten()
        }) && let Some(m_book) = abilities.get(marci)
            && let Some(slot) = m_book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::MARCI_BODYGUARD && s.level > 0)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let bd = &bota_core::heroes::marci::data::MARCI_BODYGUARD;
            let ls = m_book.talented(bd.value("lifesteal_pct"), idx).int();
            let share = bd.value("max_partner_penalty").at(0).int().max(0);
            now.lifesteal_pct += (ls * share) / 100;
        }
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::COUNTERSPELL && s.level > 0)
        {
            let mr_pct = book
                .talented(
                    bota_core::heroes::antimage::D_CS.value("magic_resistance"),
                    usize::from(slot.level - 1),
                )
                .int();
            let resist_bp = (mr_pct * rules::NOMINAL_BP / 100)
                .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
            now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, resist_bp);
        }
        // Dark Seer's Aggrandize innate: +1 Attack Speed per point of Intelligence (breakable).
        if !wearer.broken
            && !wearer.illusion
            && book.is_some_and(|b| {
                b.slots
                    .iter()
                    .any(|s| s.id == bota_proto::AbilityId::AGGRANDIZE)
            })
        {
            let ratio_milli = bota_core::heroes::dark_seer::AGGRANDIZE_DATA
                .value("int_to_atkspd")
                .levels
                .first()
                .map_or(1000, |d| d.0);
            let bonus_as_raw = (i64::from(now.attributes.intelligence.raw) * i64::from(ratio_milli)
                / 1000)
                .clamp(0, i64::from(i32::MAX)) as i32;
            now.attack_speed += Fixed { raw: bonus_as_raw };
        }
        // Huskar's Berserker's Blood passive missing-HP scaling (Attack Speed, Magic Resistance,
        // and Strength-% HP Regen). Keyed on AbilityId::BERSERKERS_BLOOD for Ability Draft.
        let mut berserkers_hp_regen_per_tick = Fixed::ZERO;
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::BERSERKERS_BLOOD && s.level > 0)
            && now.max_hp > Fixed::ZERO
        {
            let idx = usize::from(slot.level - 1);
            let bb = bota_core::heroes::huskar::BERSERKERS_BLOOD_DATA;
            let hp_now = health
                .get(entity)
                .map_or(now.max_hp, |h| h.hp.clamp(Fixed::ZERO, now.max_hp));
            let thresh_pct = book
                .talented(bb.value("hp_threshold_max"), idx)
                .int()
                .clamp(0, 99);
            let missing_raw = (now.max_hp.raw - hp_now.raw).max(0);
            let denom_raw = (i64::from(now.max_hp.raw) * i64::from(100 - thresh_pct) / 100).max(1);
            let ratio_bp = (i64::from(missing_raw) * 10_000 / denom_raw).clamp(0, 10_000);
            let max_as = book.talented(bb.value("maximum_attack_speed"), idx).int();
            let bonus_as = (i64::from(max_as) * ratio_bp / 10_000) as i32;
            now.attack_speed += Fixed::from_int(bonus_as);
            let max_mr_pct = book.talented(bb.value("maximum_magic_resist"), idx).int();
            let mr_bp = (i64::from(max_mr_pct) * i64::from(rules::NOMINAL_BP) / 100 * ratio_bp
                / 10_000)
                .clamp(0, i64::from(rules::NOMINAL_BP)) as i32;
            if mr_bp > 0 {
                now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, mr_bp);
            }
            let max_regen_pct = book.talented(bb.value("maximum_health_regen"), idx).int();
            let per_sec_raw =
                i64::from(now.attributes.strength.raw) * i64::from(max_regen_pct) / 100 * ratio_bp
                    / 10_000;
            berserkers_hp_regen_per_tick = Fixed {
                raw: (per_sec_raw / i64::from(rules::TICKS_PER_SECOND))
                    .clamp(0, i64::from(i32::MAX)) as i32,
            };
        }
        // Phantom Assassin's Immaterial passive Evasion (20/30/40/50%, +15% talent).
        if !wearer.broken
            && let Some(book) = book
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::IMMATERIAL && s.level > 0)
        {
            let ev_pct = book
                .talented(
                    bota_core::heroes::phantom_assassin::D_IMMAT.value("evasion"),
                    usize::from(slot.level - 1),
                )
                .int();
            let ev = u8::try_from(ev_pct.clamp(0, 100)).unwrap_or(0);
            now.evasion = now.evasion.or(Odds::percent(ev));
        }
        // Leshrac's Defilement innate: +0.6 AoE radius per point of Intelligence (breakable).
        if !wearer.broken
            && !wearer.illusion
            && book.is_some_and(|b| {
                b.slots
                    .iter()
                    .any(|s| s.id == bota_proto::AbilityId::DEFILEMENT && s.level > 0)
            })
        {
            let aoe_per_int_milli = bota_core::heroes::leshrac::DEFILEMENT_DATA
                .value("aoe_per_int")
                .at(0)
                .0;
            let total_int = now.attributes.intelligence.to_int().max(0);
            let bonus = (i64::from(total_int) * i64::from(aoe_per_int_milli) / 1000) as i32;
            now.aoe_bonus = now.aoe_bonus.saturating_add(bonus);
        }
        if working().any(|h| h.kind.effect_id() == EffectId::BLUR_ACTIVE) {
            now.true_sight_immune = true;
        }
        // Dragon Knight's Wyrm's Wrath passive AoE radius bonus (breakable, not on illusions).
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::WYRMS_WRATH && s.level > 0)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let val = bota_core::heroes::dragon_knight::data::DRAGON_KNIGHT_WYRMS_WRATH
                .value("bonus_aoe");
            now.aoe_bonus += book.talented(val, idx).int();
        }
        // Dragon Knight's Dragon Blood innate passive armor and HP regen (1.5x during Elder Dragon Form).
        let mut dragon_blood_regen_milli = 0i32;
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::DRAGON_BLOOD && s.level > 0)
        {
            let db_data = &bota_core::heroes::dragon_knight::data::DRAGON_KNIGHT_DRAGON_BLOOD;
            let mult_pct = if in_dragon_form {
                100 + book
                    .talented(
                        db_data.value("regen_and_armor_multiplier_during_dragon_form"),
                        0,
                    )
                    .int()
            } else {
                100
            };
            let lvl_milli = 500 * i32::from(wearer.hero_level);
            let armor_base = book.talented(db_data.value("armor"), 0).0 + lvl_milli;
            let regen_base = book.talented(db_data.value("health_regen"), 0).0 + lvl_milli;
            now.armor += Fixed::from_ratio(armor_base * mult_pct, 100_000);
            dragon_blood_regen_milli = regen_base * mult_pct / 100;
        }
        // Warlock Golem 60% slow resistance (from Chaotic Offering `bonus_slow_resistance`).
        if working().any(|h| h.kind.effect_id() == EffectId::WARLOCK_GOLEM_IMMOLATION) {
            let sr = bota_core::heroes::warlock::data::WARLOCK_RAIN_OF_CHAOS
                .value("bonus_slow_resistance")
                .at(0)
                .int()
                .clamp(0, 99);
            let keep = rules::NOMINAL_BP - sr * rules::NOMINAL_BP / 100;
            sums.pace.slow_keep_bp = sums.pace.slow_keep_bp * keep / rules::NOMINAL_BP;
            now.slow_resist_bp = rules::NOMINAL_BP - sums.pace.slow_keep_bp;
        }
        if kind.kind == bota_proto::UnitKind::Hero || bota_core::kind_def(kind.kind).creep {
            let controller = holder_slot
                .and_then(|slot| seats.iter().find(|seat| seat.slot == slot))
                .and_then(|seat| seat.unit)
                .and_then(|hero| abilities.get(hero));
            beastmaster_talents(
                &mut now,
                &mut sums,
                controller.or(book),
                wearer,
                kind.damage > 0,
            );
        }
        super::broodmother::apply_broodmother_stats(&mut now, working(), book);
        now.damage += visage_damage_bonus(entity, abilities, timed_summons);
        if !wearer.broken {
            sums.fractional_damage_bp = stone_caller_damage_bp(
                entity,
                book,
                wearer.hero_level,
                ability_charges,
                working().any(|h| h.kind.effect_id() == EffectId::STONE_CALLER_BUFF),
            );
        }
        // Night Stalker's Hunter in the Night innate: bonus MS%, AS, and L15 Status Resistance
        // during Night (breakable, AD-ready, scales with hero level and Aghanim's Scepter).
        if night
            && !wearer.broken
            && let Some(book) = book
            && book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::HUNTER_IN_THE_NIGHT && s.level > 0)
        {
            let has_scepter = seats
                .iter()
                .any(|s| s.unit == Some(entity) && s.upgrades.scepter_blessing)
                || inventory.get(entity).is_some_and(|bag| {
                    bag.slots
                        .iter()
                        .take(rules::INVENTORY_SLOTS)
                        .flatten()
                        .any(|stack| stack.id == bota_core::SCEPTER_ITEM && stack.mute == 0)
                });
            let data = &bota_core::heroes::night_stalker::data::NIGHT_STALKER_HUNTER_IN_THE_NIGHT;
            let eval = |key: &str| -> i32 {
                let val = data.value(key);
                let mut out = val.talented(0, |b| {
                    (b == "special_bonus_scepter" && has_scepter) || book.has_talent_key(b)
                });
                for &(_, bonus) in val.bonuses {
                    if let bota_core::Bonus::HeroLevels { add, every } = bonus
                        && wearer.hero_level > 0
                        && every > 0
                    {
                        let steps = i32::from(wearer.hero_level / every);
                        out = bota_core::Dec(out.0.saturating_add(add.0.saturating_mul(steps)));
                    }
                }
                out.int()
            };
            let ms_pct = eval("bonus_movement_speed_pct_night");
            let bonus_as = eval("bonus_attack_speed_night");
            let sr_pct = eval("bonus_status_resist_night").clamp(0, 99);
            if ms_pct != 0 {
                sums.pace.change(ms_pct);
            }
            if bonus_as != 0 {
                now.attack_speed += Fixed::from_int(bonus_as);
            }
            if sr_pct > 0 {
                let keep = rules::NOMINAL_BP - sr_pct * rules::NOMINAL_BP / 100;
                now.status_resist_bp = rules::NOMINAL_BP
                    - (rules::NOMINAL_BP - now.status_resist_bp) * keep / rules::NOMINAL_BP;
            }
        }
        if working().any(|h| h.kind.effect_id() == EffectId::GLACIER_HILLTOP) {
            now.glacier_high_ground = true;
        }
        // Lina's Fiery Soul dynamic attack speed and fractional move speed per stack
        // (7/14/21/28 AS +10 talent; 1/1.5/2/2.5% MS +1% talent).
        if !wearer.broken
            && let Some(book) = book
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::FIERY_SOUL && s.level > 0)
            && let Some(stacks) = working().find_map(|h| match h.kind {
                ModifierKind::Stacks {
                    effect: EffectId::LINA_FIERY_SOUL,
                    stacks,
                    ..
                } => Some(stacks),
                _ => None,
            })
        {
            let lvl = usize::from(slot.level - 1);
            let as_per = book
                .talented(
                    bota_core::heroes::lina::FIERY_SOUL_DATA.value("fiery_soul_attack_speed_bonus"),
                    lvl,
                )
                .int();
            now.attack_speed += Fixed::from_int(as_per * i32::from(stacks));
            let ms_milli = book
                .talented(
                    bota_core::heroes::lina::FIERY_SOUL_DATA.value("fiery_soul_move_speed_bonus"),
                    lvl,
                )
                .0;
            // ms_milli is in thousandths of a percent; 1% = 100 bp, so bp = ms_milli * stacks / 10.
            sums.pace.change_bp(ms_milli * i32::from(stacks) / 10);
        }
        // Clinkz Death Pact bonus max HP.
        if !wearer.illusion
            && modifiers.get(entity).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == EffectId::CLINKZ_DEATH_PACT)
            })
            && let Some(entry) = clinkz.death_pact_hp.iter().find(|e| e.unit == entity)
            && entry.bonus_hp > 0
        {
            now.max_hp += Fixed::from_int(entry.bonus_hp);
        }
        let overclocking = &bota_core::heroes::rattletrap::data::RATTLETRAP_OVERCLOCKING;
        let cog_proximity = rattletrap.cog_rings.iter().any(|ring| {
            ring.owner == entity
                && transform.get(entity).is_some_and(|at| {
                    ring.cogs.iter().any(|cog| {
                        health.get(cog.unit).is_some_and(|hp| hp.hp > Fixed::ZERO)
                            && transform.get(cog.unit).is_some_and(|cog| {
                                at.pos.within(
                                    cog.pos,
                                    rules::units(overclocking.value("cogs_radius").first().int()),
                                )
                            })
                    })
                })
        });
        if cog_proximity
            && !wearer.illusion
            && modifiers.get(entity).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == EffectId::OVERCLOCKING)
            })
            && now.armor > Fixed::ZERO
        {
            let pct = bota_core::heroes::rattletrap::data::RATTLETRAP_OVERCLOCKING
                .value("bonus_armor_pct")
                .first()
                .int();
            if pct > 0 {
                now.armor += Fixed {
                    raw: (i64::from(now.armor.raw) * i64::from(pct) / 100) as i32,
                };
            }
        }
        if !wearer.broken
            && !wearer.illusion
            && book.is_some_and(|b| {
                b.slots
                    .iter()
                    .any(|s| s.id == bota_proto::AbilityId::ARMOR_POWER && s.level > 0)
            })
        {
            let coefficient = bota_core::heroes::rattletrap::ARMOR_POWER_PER_ARMOR;
            let bonus_bp = (i64::from(now.armor.raw) * coefficient
                / (i64::from(Fixed::ONE.raw) * 1_000)) as i32;
            now.physical_amp_bp = now.physical_amp_bp.saturating_add(bonus_bp);
            now.magic_amp_bp = now.magic_amp_bp.saturating_add(bonus_bp);
            now.pure_amp_bp = now.pure_amp_bp.saturating_add(bonus_bp);
        }
        if modifiers.get(entity).is_some_and(|mods| {
            mods.active().any(|held| {
                matches!(held.kind, ModifierKind::StatMod {
                effect: EffectId::JETPACK, flags, ..
            } if flags.has(bota_core::ModFlags::FLYING))
            })
        }) {
            let rate = bota_core::heroes::rattletrap::data::RATTLETRAP_JETPACK
                .value("turn_rate")
                .first()
                .int();
            now.turn_rate = (i32::from(now.turn_rate) * (100 - rate) / 100).max(1) as u16;
        }
        // Templar Assassin's Psi Blades passive: bonus attack range (respects Break).
        if !wearer.broken
            && let Some(book) = book
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::PSI_BLADES && s.level > 0)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let bonus_range = book
                .talented(
                    bota_core::heroes::templar_assassin::data::TEMPLAR_ASSASSIN_PSI_BLADES
                        .value("bonus_attack_range"),
                    idx,
                )
                .int();
            now.attack_range += Fixed::from_int(bonus_range);
        }
        // Templar Assassin's Refraction bonus attack damage when active stacks > 0.
        if !wearer.illusion
            && working().any(|h| {
                matches!(
                    h.kind,
                    ModifierKind::Stacks {
                        effect: EffectId::REFRACTION_DAMAGE,
                        stacks,
                        ..
                    } if stacks > 0
                )
            })
        {
            let ref_lvl = book
                .and_then(|b| {
                    b.slots
                        .iter()
                        .find(|s| s.id == bota_proto::AbilityId::REFRACTION)
                })
                .map_or(1, |s| s.level.max(1));
            let idx = usize::from(ref_lvl - 1).min(3);
            let has_shard = seats
                .iter()
                .any(|seat| seat.unit == Some(entity) && seat.upgrades.shard);
            let bonus_dmg = bota_core::heroes::templar_assassin::data::TEMPLAR_ASSASSIN_REFRACTION
                .value("bonus_damage")
                .talented(idx, |k| {
                    (k == "special_bonus_shard" && has_shard)
                        || book.is_some_and(|b| b.has_talent_key(k))
                })
                .int();
            now.damage += bonus_dmg;
        }
        if !wearer.illusion {
            apply_enchant_talents(&mut now, book);
        }
        if in_troll_melee
            && !wearer.broken
            && let Some(book) = book
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::BERSERKERS_RAGE && s.level > 0)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let br = &bota_core::heroes::troll_warlord::data::TROLL_WARLORD_BERSERKERS_RAGE;
            let ms = book.talented(br.value("bonus_move_speed"), idx).int();
            now.move_speed += Fixed::from_int(ms);
        }
        // Troll Warlord Battle Trance lifesteal (40/60/80%).
        if working().any(|h| h.kind.effect_id() == EffectId::BATTLE_TRANCE) {
            let lvl = book
                .and_then(|b| {
                    b.slots
                        .iter()
                        .find(|s| s.id == bota_proto::AbilityId::BATTLE_TRANCE)
                        .map(|s| s.level)
                })
                .unwrap_or(1)
                .max(1);
            let idx = usize::from(lvl - 1).min(2);
            let ls = bota_core::heroes::troll_warlord::data::TROLL_WARLORD_BATTLE_TRANCE
                .value("lifesteal")
                .at(idx)
                .int();
            now.lifesteal_pct += ls;
        }
        // Io's Equilibrium innate: outgoing damage amp at high HP, heal amp at low HP.
        let mut equilibrium_heal_amp_bp: i32 = 0;
        if !wearer.broken
            && !wearer.illusion
            && let Some(book) = book
            && book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::WISP_EQUILIBRIUM && s.level > 0)
        {
            let eq = &bota_core::heroes::wisp::data::WISP_EQUILIBRIUM;
            let eval_milli = |key: &str| -> i32 {
                let val = eq.value(key);
                let mut out = val.at(0).0;
                for &(_, bonus) in val.bonuses {
                    if let bota_core::Bonus::HeroLevels { add, every } = bonus
                        && wearer.hero_level > 0
                        && every > 0
                    {
                        out = out.saturating_add(
                            add.0.saturating_mul(i32::from(wearer.hero_level / every)),
                        );
                    }
                }
                out
            };
            let max_dmg_milli = eval_milli("damage_amplification");
            let max_heal_milli = eval_milli("heal_amplification");
            let hp_raw = health.get(entity).map_or(now.max_hp.raw, |h| h.hp.raw);
            let max_raw = now.max_hp.raw.max(1);
            let hp_frac_bp =
                ((i64::from(hp_raw) * 10_000) / i64::from(max_raw)).clamp(0, 10_000) as i32;
            let dmg_amp_bp = ((i64::from(max_dmg_milli) * i64::from(hp_frac_bp)) / 100_000) as i32;
            now.physical_amp_bp += dmg_amp_bp;
            now.magic_amp_bp += dmg_amp_bp;
            now.pure_amp_bp += dmg_amp_bp;
            equilibrium_heal_amp_bp =
                ((i64::from(max_heal_milli) * i64::from(10_000 - hp_frac_bp)) / 100_000) as i32;
        }
        // Axe's One Man Army innate: +50% of final total armor as bonus Strength while solo
        // (or lingering for 3.0s). Strength does not grant armor, so there is no feedback loop.
        if !wearer.broken
            && !wearer.illusion
            && working().any(
                |h| matches!(h.kind, ModifierKind::OneManArmy { linger_ticks } if linger_ticks > 0),
            )
        {
            let bonus_str = bota_core::one_man_army_strength(now.armor);
            if bonus_str > Fixed::ZERO {
                let old_attr = now.attributes;
                now.attributes.strength += bonus_str;
                let hp_delta = bota_core::strength_health(now.attributes.strength)
                    - bota_core::strength_health(old_attr.strength);
                now.max_hp += Fixed::from_int(hp_delta);
                let dmg_delta =
                    scaled_primary_damage(now.attributes, kind.primary, attribute_damage_pct)
                        - scaled_primary_damage(old_attr, kind.primary, attribute_damage_pct);
                now.damage += dmg_delta;
            }
        }
        // Tiny's Grow passive: bonus armor, bonus attack damage, bonus move speed, reduced attack speed.
        if !wearer.broken
            && let Some(book) = book
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::TINY_GROW && s.level > 0)
        {
            let idx = usize::from(slot.level - 1).min(2);
            let grow = &bota_core::heroes::tiny::data::TINY_GROW;
            now.armor += Fixed::from_int(grow.value("bonus_armor").levels[idx].int());
            sums.bonus_damage += grow.value("bonus_damage").levels[idx].int();
            now.attack_speed +=
                Fixed::from_int(grow.value("attack_speed_reduction").levels[0].int());
            now.move_speed += Fixed::from_int(grow.value("move_speed").levels[idx].int());
        }
        // Tiny's Tree Grab held-tree bonus damage and melee attack range.
        if working().any(|h| h.kind.effect_id() == EffectId::TINY_TREE_GRAB)
            && let Some(book) = book
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::TINY_TREE_GRAB && s.level > 0)
        {
            let idx = usize::from(slot.level - 1).min(3);
            let tg = &bota_core::heroes::tiny::data::TINY_TREE_GRAB;
            sums.bonus_damage += book.talented(tg.value("bonus_damage"), idx).int();
            if kind.projectile_speed.is_none() {
                let tree_range = tg.value("attack_range").levels[0].int();
                now.attack_range = now.attack_range.max(Fixed::from_int(tree_range));
            }
        }
        sums.pace.change_bp(-sums.laid_slow_bp);
        if out_of_lane_creeps.contains(&entity) {
            sums.pace.change_bp(-rules::LANE_CREEP_OUT_OF_LANE_SLOW_BP);
        }
        now.attack_speed -= Fixed::from_int(sums.laid_attack_slow);
        // Ethereal form does nothing while its wearer is spell immune (Dota 7.39e: "Ghost Form is
        // no longer active while the wearer is Debuff Immune"); its cut stacks multiplicatively
        // with every other.
        if let Some(pct) = sums.ethereal_pct.filter(|_| !now.spell_immune) {
            now.ethereal = true;
            let_more_magic_through(&mut now, pct);
        }
        // Dota 7.42: all Health Restoration amplifications and reductions stack multiplicatively.
        let mut restoration_factor_bp = sums.restoration_factor_bp;
        if let Some(carried) = &carried
            && carried.restoration_amp_bp != 0
        {
            restoration_factor_bp =
                scale_restoration(restoration_factor_bp, carried.restoration_amp_bp);
        }
        if sums.restoration_cut_bp > 0 {
            restoration_factor_bp =
                scale_restoration(restoration_factor_bp, -sums.restoration_cut_bp);
        }
        if equilibrium_heal_amp_bp > 0 {
            restoration_factor_bp =
                scale_restoration(restoration_factor_bp, equilibrium_heal_amp_bp);
        }
        now.outgoing_ally_heal_amp_bp = equilibrium_heal_amp_bp;
        if working().any(|h| h.kind.effect_id() == EffectId::ORACLE_DECK_THE_LOVERS) {
            let percent = bota_core::heroes::oracle::data::ORACLE_DIVINERS_DECK
                .value("heal_amplification")
                .at(0)
                .int();
            now.outgoing_heal_bp =
                scale_restoration(now.outgoing_heal_bp, percent * rules::NOMINAL_BP / 100);
        }
        let before_redirect = restoration_factor_bp.clamp(0, 2 * rules::NOMINAL_BP);
        let redirect_pct = sums.restoration_redirect_pct.clamp(0, 100);
        now.restoration_bp = (i64::from(before_redirect) * i64::from(100 - redirect_pct) / 100)
            .clamp(0, i64::from(2 * rules::NOMINAL_BP)) as i32;
        now.restoration_redirect_bp = (before_redirect - now.restoration_bp).max(0);
        // Dust of Appearance slows only units that are currently invisible (and revealable),
        // evaluated before `reveals()` clears `now.hides`.
        if sums.dust_slow_pct != 0 && now.hides && !now.true_sight_immune {
            sums.pace.change(-sums.dust_slow_pct);
        }
        // Disguise masks the wearer even when ordinary invisibility is revealed.
        if !now.true_sight_immune && working().any(|held| held.kind.reveals()) {
            now.hides = false;
        }
        // Lifestealer's Ghoul Frenzy innate: level-scaling move speed % and attack speed.
        if !broken
            && !illusion
            && let Some(book) = abilities.get(entity)
            && book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::GHOUL_FRENZY && s.level > 0)
        {
            let hero_lvl = i32::from(level.get(entity).map_or(1, |l| l.0));
            let eval_hero_levelup = |val: &bota_core::AbilityValue| -> i32 {
                let mut total = val.at(0).0;
                for &(key, bonus) in val.bonuses {
                    if key == bota_core::HERO_LEVELUP
                        && let bota_core::Bonus::HeroLevels { add, every } = bonus
                    {
                        let steps = hero_lvl / i32::from(every.max(1));
                        total = total.saturating_add(add.0.saturating_mul(steps));
                    }
                }
                total
            };
            let ms_milli = eval_hero_levelup(
                bota_core::heroes::life_stealer::data::LIFE_STEALER_GHOUL_FRENZY
                    .value("movement_speed_bonus"),
            );
            let as_milli = eval_hero_levelup(
                bota_core::heroes::life_stealer::data::LIFE_STEALER_GHOUL_FRENZY
                    .value("attack_speed_bonus"),
            );
            sums.pace.pct_bp += ms_milli / 10;
            now.attack_speed += Fixed::from_int(as_milli / 1000);
        }
        // Lifestealer's Feast permanent bonus max HP counter.
        if let Some(on_it) = modifiers.get(entity) {
            for held in on_it.active() {
                if let ModifierKind::Counter {
                    effect: EffectId::FEAST,
                    count,
                } = held.kind
                {
                    now.max_hp += Fixed::from_int(i32::try_from(count).unwrap_or(i32::MAX));
                }
            }
        }
        if let Some(on_it) = modifiers.get(entity) {
            add_feast(&mut now, &mut sums.pace, on_it, abilities.get(entity));
        }
        if working().any(|h| h.kind.effect_id() == EffectId::GORGON_GRASP_ROOT) {
            now.turn_rate = 0;
        }
        // Centaur Warrunner's Horsepower innate (breakable): gains 40% of Strength as flat
        // movement speed and raises max movement speed cap to 600.
        let mut horsepower_cap = false;
        if !wearer.broken
            && let Some(book) = book
            && book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::HORSEPOWER && s.level > 0)
        {
            let pct = bota_core::heroes::centaur::HORSEPOWER_DATA
                .value("strength_to_movement_pct")
                .at(0)
                .int();
            if pct > 0 {
                now.move_speed += now.attributes.strength * Fixed::from_ratio(pct, 100);
            }
            horsepower_cap = true;
        }
        // Nyx Assassin's Scarab Metabolism innate: dynamic `(5 + hero_level) * multiplier` flat MS
        // computed live so hero level-ups and L25R immediately update movement speed.
        let scarab = &NYX_ASSASSIN_SCARAB_METABOLISM;
        let scarab_multiplier = (!broken
            && !illusion
            && working().any(|held| held.kind.effect_id() == EffectId::NYX_SCARAB_METABOLISM))
        .then(|| scarab_metabolism_multiplier(book));
        if let Some(mult) = scarab_multiplier {
            let base_ms = scarab.value("bonus_movement_speed").first().int();
            let bonus_ms = (base_ms + i32::from(wearer.hero_level)) * mult;
            now.move_speed += Fixed::from_int(bonus_ms);
        }
        if let Some(hex_ms) = sums.hex_base_speed {
            now.move_speed = Fixed::from_int(hex_ms);
        }
        // Alchemist's Corrosive Weaponry: stacking move speed slow & outgoing attack damage reduction.
        if let Some(held) = working().find(|h| h.kind.effect_id() == EffectId::CORROSIVE_WEAPONRY)
            && let ModifierKind::Stacks { stacks, .. } = held.kind
            && stacks > 0
        {
            let src_book = held.source.and_then(|s| abilities.get(s));
            let cw_lvl = src_book
                .and_then(|b| {
                    b.slots
                        .iter()
                        .find(|s| s.id == bota_proto::AbilityId::CORROSIVE_WEAPONRY)
                        .map(|s| s.level.max(1))
                })
                .unwrap_or(1);
            let has_tal = |key: &str| {
                src_book.is_some_and(|b| {
                    (0..TalentSlot::COUNT).any(|idx| {
                        let slot = TalentSlot(idx);
                        b.talents.has(slot) && b.talent_key(slot) == Some(key)
                    })
                })
            };
            let slow_milli = bota_core::heroes::alchemist::data::ALCHEMIST_CORROSIVE_WEAPONRY
                .value("slow_per_stack")
                .talented(usize::from(cw_lvl - 1), has_tal)
                .0;
            let dmg_milli = bota_core::heroes::alchemist::data::ALCHEMIST_CORROSIVE_WEAPONRY
                .value("attack_dmg_per_stack")
                .talented(usize::from(cw_lvl - 1), has_tal)
                .0;
            let slow_pct =
                ((i64::from(slow_milli) * i64::from(stacks)) / 1000).clamp(0, 100) as i32;
            let dmg_cut = ((i64::from(dmg_milli) * i64::from(stacks)) / 1000).clamp(0, 100) as i32;
            if slow_pct > 0 {
                sums.pace.change(-slow_pct);
            }
            if dmg_cut > 0 {
                sums.outgoing_attack_pct -= dmg_cut;
            }
        }
        let tailwind_cap = tailwind_speed_cap(working(), book);
        let max_ms = if horsepower_cap {
            600
        } else {
            rules::MAX_MOVE_SPEED
        };
        let rush_speed = working()
            .find(|held| held.kind.effect_id() == EffectId::PHANTOM_RUSH_BOOST)
            .and_then(|held| held.cached_radius);
        now.move_speed = match rush_speed.or(sums.absolute_pace) {
            Some(pace) => Fixed::from_int(pace),
            None => paced(
                now.move_speed,
                sums.pace.pct_bp,
                pace_scale_bp,
                kind.unbounded_pace
                    || working().any(|m| {
                        matches!(m.kind, ModifierKind::Journey { .. })
                            || matches!(
                                m.kind,
                                ModifierKind::StatMod { flags, .. }
                                    | ModifierKind::Periodic { flags, .. }
                                    if flags.has(bota_core::ModFlags::UNBOUNDED_SPEED)
                            )
                    })
                    || (!wearer.broken
                        && book.is_some_and(|b| {
                            b.slots
                                .iter()
                                .any(|s| s.id == bota_proto::AbilityId::THIRST && s.level > 0)
                        })),
                now.slow_resist_bp,
                max_ms.max(tailwind_cap),
            ),
        };
        // A Haste Rune or Centaur Stampede moves its wearer at max haste speed at least, and
        // what slows it cannot take it below.
        if working().any(|held| {
            held.kind == ModifierKind::RuneHaste
                || held.kind.effect_id() == EffectId::CENTAUR_STAMPEDE
        }) {
            now.move_speed = now
                .move_speed
                .max(scaled_bp(Fixed::from_int(HASTE_RUNE_SPEED), pace_scale_bp));
        }
        // Dark Seer's Surge enforces a 550 move speed floor (unslowable + phased).
        if working().any(|held| held.kind.effect_id() == bota_proto::EffectId::DARK_SEER_SURGE) {
            let surge_speed = bota_core::heroes::dark_seer::SURGE_DATA
                .value("speed_boost")
                .levels
                .first()
                .map_or(550, |d| d.int());
            now.move_speed = now.move_speed.max(Fixed::from_int(surge_speed));
        }
        let has_talent_key = |key: &str| {
            book.is_some_and(|book| {
                book.has_talent_key(key)
                    || seats
                        .iter()
                        .find(|seat| seat.unit == Some(entity))
                        .is_some_and(|seat| {
                            bota_core::has_talent_key_of(seat.hero, book.talents, key)
                        })
            })
        };
        // Weaver's Shukuchi enforces a minimum move speed floor (550, +50 with L10R talent).
        if working().any(|held| held.kind.effect_id() == bota_proto::EffectId::WEAVER_SHUKUCHI) {
            let val =
                bota_core::heroes::weaver::data::WEAVER_SHUKUCHI.value("min_movespeed_override");
            let floor = val.talented(0, has_talent_key).int();
            now.move_speed = now
                .move_speed
                .max(scaled_bp(Fixed::from_int(floor), pace_scale_bp));
        }
        if working().any(|held| held.kind.effect_id() == EffectId::SUPER_BLOOM) {
            now.move_speed = Fixed::from_int(super_bloom_value("movement_speed"));
        }
        super::lycan::apply_lycan_form(&mut now, working(), night, pace_scale_bp);
        // Dead in the Water clamps movement speed when dragging the anchor past chain length.
        for held in working() {
            if let ModifierKind::DeadInTheWater {
                max_speed,
                dragging: true,
                ..
            } = held.kind
            {
                now.move_speed = now.move_speed.min(Fixed::from_int(max_speed));
            }
        }
        // Elder Titan's Momentum innate: bonus armor (and L25L attack speed) from bonus MS.
        if !broken
            && let Some(book) = book
            && book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::MOMENTUM && s.level > 0)
        {
            let data = &bota_core::heroes::elder_titan::data::ELDER_TITAN_MOMENTUM;
            let bonus_ms = (now.move_speed - Fixed::from_int(kind.move_speed)).max(Fixed::ZERO);
            if bonus_ms > Fixed::ZERO {
                let armor_val = data.value("armor_from_movespeed");
                let mut armor_pct_milli = armor_val.at(0).0;
                for &(_, bonus) in armor_val.bonuses {
                    if let bota_core::Bonus::HeroLevels { add, every } = bonus
                        && wearer.hero_level > 0
                        && every > 0
                    {
                        let steps = i32::from(wearer.hero_level / every);
                        armor_pct_milli =
                            armor_pct_milli.saturating_add(add.0.saturating_mul(steps));
                    }
                }
                if armor_pct_milli > 0 {
                    now.armor += bonus_ms * Fixed::from_ratio(armor_pct_milli, 100_000);
                }
                let as_pct = book
                    .talented(data.value("attack_speed_from_movespeed"), 0)
                    .int();
                if as_pct > 0 {
                    now.attack_speed += bonus_ms * Fixed::from_ratio(as_pct, 100);
                }
            }
        }
        // Magnus's Empower innate passive self-bonus (`always_on = 1`, +30% self multiplier)
        // when not already wearing the active Empower buff (avoids double-stacking).
        if !broken
            && !illusion
            && !working().any(|h| h.kind.effect_id() == EffectId::MAGNATAUR_EMPOWER)
            && let Some(book) = abilities.get(entity)
            && let Some(slot) = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::EMPOWER && s.level > 0)
        {
            let lvl = usize::from(slot.level - 1);
            let emp = &bota_core::heroes::magnataur::data::MAGNATAUR_EMPOWER;
            let base_pct = emp.value("bonus_damage_pct").at(lvl).int();
            let self_mult = emp.value("self_multiplier").at(lvl).int();
            sums.damage_pct += base_pct * (100 + self_mult) / 100;
        }
        if !broken
            && !illusion
            && !weaver.threads.is_empty()
            && let Some(book) = book
            && book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::THREADS_OF_FATE && s.level > 0)
        {
            let count = weaver
                .threads
                .iter()
                .filter(|t| t.caster == entity && t.setup_left == 0)
                .count() as i32;
            if count > 0 {
                let val = bota_core::heroes::weaver::data::WEAVER_THREADS_OF_FATE
                    .value("damage_per_thread_hero");
                let per_thread = val.talented(0, has_talent_key).int();
                sums.damage_pct += count.saturating_mul(per_thread);
            }
        }
        if let Some(stacks) = working().find_map(|held| match held.kind {
            ModifierKind::Stacks {
                effect: EffectId::THUNDERHIDE_DRUM,
                stacks,
                ..
            } => Some(stacks),
            _ => None,
        }) {
            now.max_hp = scaled(now.max_hp, 100 + i32::from(stacks));
        }
        attack_damage(&mut now, &sums);
        // Ursa's Maul innate: bonus attack damage equal to a percentage of current HP.
        if !broken
            && !illusion
            && let Some(book) = abilities.get(entity)
            && book
                .slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::MAUL && s.level > 0)
        {
            let val = bota_core::heroes::ursa::data::URSA_MAUL.value("health_as_damage_pct");
            let pct_milli = val
                .talented(0, |key| {
                    (0..TalentSlot::COUNT).any(|idx| {
                        let slot = TalentSlot(idx);
                        book.talents.has(slot) && book.talent_key(slot) == Some(key)
                    })
                })
                .0;
            let cur_hp = health
                .get(entity)
                .map_or(now.max_hp, |h| h.hp)
                .to_int()
                .max(0);
            now.damage += ((i64::from(cur_hp) * i64::from(pct_milli)) / 100_000) as i32;
        }
        // Alchemist's Chemical Rage: reduced Base Attack Time (1.2 / 1.1 / 1.0s, L20R -0.1s).
        if working().any(|h| h.kind.effect_id() == EffectId::CHEMICAL_RAGE)
            && let Some(book) = abilities.get(entity)
        {
            let cr_lvl = book
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::CHEMICAL_RAGE)
                .map_or(1, |s| s.level.max(1));
            let bat_ms = bota_core::heroes::alchemist::data::ALCHEMIST_CHEMICAL_RAGE
                .value("base_attack_time")
                .talented(usize::from(cr_lvl - 1), |key| {
                    (0..TalentSlot::COUNT).any(|idx| {
                        let slot = TalentSlot(idx);
                        book.talents.has(slot) && book.talent_key(slot) == Some(key)
                    })
                })
                .0
                .max(100) as u32;
            now.attack_time = now.attack_time.min(bat_ms);
        }
        if night
            && working().any(|held| {
                held.kind.effect_id() == bota_proto::EffectId::LUNAR_BLESSING
                    && held.source == Some(entity)
            })
        {
            let lvl = i32::from(level.get(entity).map_or(1, |l| l.0));
            let val =
                bota_core::heroes::luna::data::LUNA_LUNAR_BLESSING.value("bonus_night_vision");
            let base = val.levels.first().map_or(225, |d| d.int());
            let per_lvl = val
                .bonuses
                .iter()
                .find_map(|(_, b)| match b {
                    bota_core::Bonus::HeroLevels { add, .. } => Some(add.int()),
                    _ => None,
                })
                .unwrap_or(25);
            now.vision += Fixed::from_int(base + per_lvl * lvl);
        }
        // What the items carried cut off the mana costs and the cooldowns multiplies with every
        // other source (Dota 7.31: cooldown reduction stacks multiplicatively), so it is taken
        // once the modifiers (a Time Warp aura) have had their say.
        if let Some(carried) = &carried {
            now.mana_cost_rate_bp = cut_rate(now.mana_cost_rate_bp, carried.mana_cost_cut_bp);
            now.cooldown_rate_bp = cut_rate(now.cooldown_rate_bp, carried.cooldown_cut_bp);
        }
        // Outworld Destroyer: Objurgation passive bonus max mana (respects Break), Astral
        // Imprisonment max-mana steals, and L15L Equilibrium `mana_as_ms` bonus move speed.
        if !wearer.broken
            && !wearer.illusion
            && let Some(b) = book
            && let Some(slot) = b
                .slots
                .iter()
                .find(|s| s.id == bota_proto::AbilityId::OBJURGATION && s.level > 0)
        {
            let rank = usize::from(slot.level - 1);
            let bonus_mana =
                bota_core::heroes::obsidian_destroyer::data::OBSIDIAN_DESTROYER_OBJURGATION
                    .value("bonus_mana")
                    .talented_at_rank(rank, |_| false)
                    .trunc();
            now.max_mana += Fixed::from_int(bonus_mana);
        }
        if !od_mana_steals.is_empty() {
            let mut delta_mp = 0i32;
            for steal in od_mana_steals {
                if steal.caster == entity {
                    delta_mp = delta_mp.saturating_add(steal.amount);
                }
                if steal.victim == entity {
                    delta_mp = delta_mp.saturating_sub(steal.amount);
                }
            }
            if delta_mp != 0 {
                now.max_mana = (now.max_mana + Fixed::from_int(delta_mp)).max(Fixed::ZERO);
            }
        }
        if !wearer.broken
            && !wearer.illusion
            && let Some(b) = book
            && b.slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::EQUILIBRIUM && s.level > 0)
        {
            let ms_milli =
                bota_core::heroes::obsidian_destroyer::data::OBSIDIAN_DESTROYER_EQUILIBRIUM
                    .value("mana_as_ms")
                    .talented(0, |k| {
                        if b.has_tree() {
                            b.has_talent_key(k)
                        } else {
                            seats
                                .iter()
                                .find(|s| s.unit == Some(entity))
                                .is_some_and(|s| bota_core::has_talent_key_of(s.hero, b.talents, k))
                        }
                    })
                    .0;
            if ms_milli > 0 {
                let cur_mp = mana
                    .get(entity)
                    .map_or(now.max_mana.to_int(), |m| m.mana.to_int());
                let bonus_ms = (i64::from(cur_mp) * i64::from(ms_milli) / 100_000) as i32;
                now.move_speed += Fixed::from_int(bonus_ms);
            }
        }
        // Winter Wyvern: Arctic Burn flight bonus projectile speed (+500) and faster attack point.
        if working().any(|h| h.kind.effect_id() == EffectId::ARCTIC_BURN_FLIGHT) {
            let proj_bonus = bota_core::heroes::winter_wyvern::data::WINTER_WYVERN_ARCTIC_BURN
                .value("projectile_speed_bonus")
                .first()
                .int();
            if let Some(speed) = &mut now.projectile_speed {
                *speed += Fixed::from_int(proj_bonus);
            }
            now.attack_point = 100;
        }
        // An Arcane Rune shortens what is left once every other source has
        // had its say: its cut stacks multiplicatively [LIQ Runes].
        if working().any(|held| held.kind == ModifierKind::RuneArcane) {
            now.cooldown_rate_bp = cut_rate(now.cooldown_rate_bp, ARCANE_COOLDOWN_CUT_BP);
            now.mana_cost_rate_bp = cut_rate(now.mana_cost_rate_bp, ARCANE_MANA_CUT_BP);
        }
        // An illusion deals a share of its hero's damage and takes more of
        // what is dealt to it.
        if let Some(illusion) = illusions.get(entity) {
            now.illusion_spell_amp_bp =
                Some([now.physical_amp_bp, now.magic_amp_bp, now.pure_amp_bp]);
            let dealt_bp = illusion.dealt_bp
                + super::spectre::illusion_damage_bonus(abilities.get(illusion.of));
            if let Some(vision) = super::spectre::spectre_illusion_vision(modifiers.get(entity)) {
                now.vision = vision;
            }
            if let Some(floor) = working()
                .find(|held| held.kind.effect_id() == EffectId::ILLUSORY_ARMAMENTS_BUFF)
                .and_then(|held| held.cached_radius)
            {
                apply_armaments_floor(&mut now, floor, illusion.dealt_bp);
            }
            let dealt = |amp: i32| {
                (i64::from(amp) * i64::from(dealt_bp) / i64::from(rules::NOMINAL_BP)) as i32
            };
            now.physical_amp_bp = dealt(now.physical_amp_bp);
            now.magic_amp_bp = dealt(now.magic_amp_bp);
            now.pure_amp_bp = dealt(now.pure_amp_bp);
            now.damage_taken_bp = (i64::from(now.damage_taken_bp) * i64::from(illusion.taken_bp)
                / i64::from(rules::NOMINAL_BP))
            .clamp(0, i32::MAX.into()) as i32;
        }
        if working().any(|held| held.kind.effect_id() == EffectId::REFLECTION_ILLUSION) {
            now.vision = Fixed::ZERO;
            now.true_sight = Fixed::ZERO;
            now.vision_grant = None;
        }
        let max = Regen {
            hp: now.max_hp,
            mana: now.max_mana,
        };
        if destroyed_towers > 0
            && !wearer.broken
            && !wearer.illusion
            && book.is_some_and(|book| {
                book.slots
                    .iter()
                    .any(|slot| slot.id == bota_proto::AbilityId::OBLIVION_SAVANT && slot.level > 0)
            })
        {
            let rate = bota_core::heroes::pugna::data::PUGNA_OBLIVION_SAVANT
                .value("tower_scale")
                .at(0);
            now.spell_amp_bonus_bp = i32::from(destroyed_towers) * (rate.0 / 10);
        }
        let (pixie_hp_amp_pct, pixie_mp_amp_pct) = crate::game::World::pixie_dust_regen_amp(
            book,
            modifiers.get(entity),
            wearer.broken,
            wearer.illusion,
            now.out_of_world || now.invulnerable,
        );
        let extra_mana_regen_amp_pct = pixie_mp_amp_pct
            + if !wearer.broken && !wearer.illusion {
                book.and_then(|b| {
                    b.slots
                        .iter()
                        .find(|s| s.id == bota_proto::AbilityId::BRILLIANCE_AURA && s.level > 0)
                        .map(|s| {
                            bota_core::ability_rank_value(
                                &rules::BRILLIANCE_AURA_MANA_REGEN_AMP_PCT,
                                usize::from(s.level - 1),
                            )
                        })
                })
                .unwrap_or(0)
            } else {
                0
            };
        let kinds = working().map(|held| held.kind);
        let mut regen = settled_regen(
            kind,
            carried,
            Attributes {
                strength: scaled(now.attributes.strength, attribute_secondary_pct),
                intelligence: scaled(now.attributes.intelligence, attribute_secondary_pct),
                ..now.attributes
            },
            max,
            kinds,
            sums.mana_regen_amp_pct + extra_mana_regen_amp_pct,
        );
        if talent_hp_regen_tenths != 0 {
            regen.hp +=
                Fixed::from_ratio(talent_hp_regen_tenths, 10 * rules::TICKS_PER_SECOND as i32);
        }
        if dragon_blood_regen_milli != 0 {
            regen.hp += Fixed::from_ratio(
                dragon_blood_regen_milli,
                1000 * rules::TICKS_PER_SECOND as i32,
            );
        }
        // Nyx Assassin's Scarab Metabolism innate: 0.35% max HP & MP regen/sec while active,
        // doubled by L25R talent and tripled while Burrowed.
        if let Some(mult) = scarab_multiplier {
            let burrow_mult = if working().any(|h| h.kind.effect_id() == EffectId::NYX_BURROW) {
                bota_core::heroes::nyx_assassin::data::NYX_ASSASSIN_BURROW
                    .value("scarab_metabolism_multiplier")
                    .first()
                    .int()
                    .max(1)
            } else {
                1
            };
            let total_mult = mult * burrow_mult;
            let hp_pct_milli = scarab.value("health_regen_pct").first().0 * total_mult;
            let mp_pct_milli = scarab.value("mana_regen_pct").first().0 * total_mult;
            let denom = 100_000_i64 * i64::from(rules::TICKS_PER_SECOND);
            regen.hp += Fixed {
                raw: (i64::from(now.max_hp.raw) * i64::from(hp_pct_milli) / denom) as i32,
            };
            regen.mana += Fixed {
                raw: (i64::from(now.max_mana.raw) * i64::from(mp_pct_milli) / denom) as i32,
            };
        }
        for held in working() {
            let delta = match held.kind {
                ModifierKind::StatMod { delta, .. } | ModifierKind::Periodic { delta, .. } => delta,
                ModifierKind::Stacks {
                    stacks, per_stack, ..
                } => per_stack.scaled(stacks),
                _ => continue,
            };
            // Reactive Armor's complete per-stack regen is already included by core regen.
            if delta.hp_regen_tenths != 0 && held.kind.effect_id() != EffectId::REACTIVE_ARMOR_STACK
            {
                regen.hp += Fixed::from_ratio(
                    i32::from(delta.hp_regen_tenths),
                    10 * rules::TICKS_PER_SECOND as i32,
                );
            }
            if delta.mana_regen_tenths != 0 {
                let amount = Fixed::from_ratio(
                    i32::from(delta.mana_regen_tenths),
                    10 * rules::TICKS_PER_SECOND as i32,
                );
                regen.mana += if pixie_mp_amp_pct != 0 && amount > Fixed::ZERO {
                    scaled(amount, 100 + pixie_mp_amp_pct)
                } else {
                    amount
                };
            }
        }
        if talent_mp_regen_tenths != 0 || dumb_luck_mp_regen_milli != 0 {
            let mut mp = Fixed::from_ratio(
                talent_mp_regen_tenths * 100 + dumb_luck_mp_regen_milli,
                1000 * rules::TICKS_PER_SECOND as i32,
            );
            let amp_pct = carried.map_or(0, |c| c.mana_regen_amp_pct)
                + sums.mana_regen_amp_pct
                + extra_mana_regen_amp_pct;
            if amp_pct != 0 && mp > Fixed::ZERO {
                mp = scaled(mp, 100 + amp_pct);
            }
            regen.mana += mp;
        }
        if berserkers_hp_regen_per_tick > Fixed::ZERO {
            regen.hp += berserkers_hp_regen_per_tick;
        }
        // Huskar's Blood Magic innate: 0 max mana and 0 mana regen (AD-ready, keyed on AbilityId).
        if book.is_some_and(|b| {
            b.slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::BLOOD_MAGIC)
        }) {
            now.max_mana = Fixed::ZERO;
            now.temp_mana = 0;
            regen.mana = Fixed::ZERO;
        }
        if let Some(floor) = now.min_armor {
            now.armor = now.armor.max(floor);
        }
        follow_pools(
            stats.get(entity).copied(),
            &now,
            health.get_mut(entity),
            mana.get_mut(entity),
        );
        // A share of the missing health reads the pool as it follows the new maximum.
        if let Some(carried) = &carried {
            let hp = health.get(entity).map_or(now.max_hp, |health| health.hp);
            regen.hp += bota_core::share_regen(carried, now.max_hp, now.max_hp - hp);
        }
        if pixie_hp_amp_pct != 0 && regen.hp > Fixed::ZERO {
            regen.hp = scaled(regen.hp, 100 + pixie_hp_amp_pct);
        }
        // Io's Overcharge and Tormentor's Alleviation add milli-percent max HP regeneration per second.
        for held in working() {
            let milli_pct = if held.kind.effect_id() == EffectId::WISP_OVERCHARGE
                && let Some(crate::game::ModifierRuntime::OverchargeRegen(mp)) = held.runtime
            {
                Some(mp)
            } else if held.kind.effect_id() == EffectId::MINIBOSS_ALLEVIATION_ACTIVE {
                Some(bota_core::TORMENTOR_ALLEVIATION_REGEN_MILLI_PCT)
            } else {
                None
            };
            if let Some(milli_pct) = milli_pct {
                let per_tick_raw = (i64::from(now.max_hp.raw) * i64::from(milli_pct)
                    / (100_000 * i64::from(rules::TICKS_PER_SECOND)))
                .clamp(0, i64::from(i32::MAX)) as i32;
                regen.hp += Fixed { raw: per_tick_raw };
            }
        }
        // Health Restoration takes its share of what is regenerated, never of
        // a loss.
        let health = super::restoration::gain(regen.hp, &now);
        now.hp_regen = health.amount;
        now.hp_regen_redirect = health.redirected;
        now.mana_regen =
            if working().any(|h| h.kind.effect_id() == EffectId::EMPOWERED_MANA_BREAK_DEBUFF) {
                Fixed::ZERO
            } else {
                regen.mana + mad_mana_regen(&wearer, book, now.max_mana)
            };
        if let (Some(book), Some(pool)) = (book, mana.get(entity))
            && !illusion
            && let Some((level, _)) = chilling_touch_autocast_ready(
                book,
                pool.mana,
                if wtf { 0 } else { now.mana_cost_rate_bp.max(1) },
            )
            && !working().any(|held| held.kind.controls(bota_core::Control::Silence))
        {
            now.chilling_touch_range =
                Fixed::from_int(chilling_touch_bonus_range(Some(book), level));
            now.attack_range += now.chilling_touch_range;
        }
        now.disrupted &= !now.invulnerable && !now.out_of_world;
        now.out_of_world |= now.disrupted;
        now.invulnerable |= now.disrupted;
        now.hides |= now.disrupted;
        now.true_sight_immune |= now.disrupted;
        stats.insert(entity, now);
    }
}

fn beastmaster_talents(
    now: &mut Stats,
    sums: &mut Sums,
    book: Option<&AbilityBook>,
    wearer: Wearer,
    can_attack: bool,
) {
    let Some(book) = book else { return };
    if book.has_talent_key("special_bonus_unique_beastmaster_5") {
        now.move_speed += Fixed::from_int(15);
    }
    if book.has_talent_key("special_bonus_unique_beastmaster_6") {
        now.max_hp += Fixed::from_int(300);
    }
    if can_attack && !wearer.broken && book.has_talent_key("special_bonus_unique_beastmaster_2") {
        sums.bonus_damage += kept(wearer.illusion, 30);
    }
}

/// Enchant talents also grant their bonuses to the caster.
fn apply_enchant_talents(now: &mut Stats, book: Option<&AbilityBook>) {
    let Some(book) = book.filter(|b| {
        b.slots
            .iter()
            .any(|s| s.id == bota_proto::AbilityId::ENCHANT)
    }) else {
        return;
    };
    let enchant = &bota_core::heroes::enchantress::data::ENCHANTRESS_ENCHANT;
    now.armor += Fixed::from_int(book.talented(enchant.value("bonus_armor"), 0).int());
    now.attack_speed += Fixed::from_int(book.talented(enchant.value("bonus_attackspeed"), 0).int());
    now.max_hp += Fixed::from_int(book.talented(enchant.value("bonus_health"), 0).int());
    now.damage += book.talented(enchant.value("bonus_damage"), 0).int();
}

/// The percent changes of a unit's pace, summed as Dota sums them. A unit
/// under hasted movement ([`ModifierKind::Haste`]) takes none of the slows.
struct Pace {
    pct_bp: i32,
    hasted: bool,
    slow_keep_bp: i32,
}

impl Pace {
    fn of(on_it: Option<&Modifiers>) -> Pace {
        Pace {
            pct_bp: 0,
            slow_keep_bp: rules::NOMINAL_BP,
            hasted: on_it.is_some_and(|on_it| {
                on_it.active().any(|held| {
                    matches!(
                        held.kind,
                        ModifierKind::Haste { .. }
                            | ModifierKind::SuppressBuff { .. }
                            | ModifierKind::Exorcism {
                                unslowable: true,
                                ..
                            }
                    ) || matches!(
                        held.kind,
                        ModifierKind::StatMod { flags, .. } | ModifierKind::Periodic { flags, .. }
                            if flags.has(bota_core::ModFlags::UNSLOWABLE)
                    )
                })
            }),
        }
    }

    /// One more percent change: a haste added, a slow taken off unless the
    /// movement is hasted.
    fn change(&mut self, pct: i32) {
        self.change_bp(pct * 100);
    }

    fn change_bp(&mut self, basis_points: i32) {
        if basis_points >= 0 || !self.hasted {
            self.pct_bp += if basis_points < 0 {
                basis_points * self.slow_keep_bp / rules::NOMINAL_BP
            } else {
                basis_points
            };
        }
    }
}

fn scarab_metabolism_multiplier(book: Option<&AbilityBook>) -> i32 {
    book.map_or(1, |book| {
        NYX_ASSASSIN_SCARAB_METABOLISM
            .value("multiplier")
            .talented(0, |key| book.has_talent_key(key))
            .int()
    })
    .max(1)
}

/// Health and mana mended each tick by a unit's kind, what it carries, its
/// attributes and the modifiers on it that work.
fn settled_regen(
    kind: &UnitDef,
    carried: Option<Carried>,
    attributes: Attributes,
    max: Regen,
    working: impl Iterator<Item = ModifierKind>,
    extra_mana_regen_amp_pct: i32,
) -> Regen {
    let mut regen = regen(
        Regen {
            hp: kind.hp_regen,
            mana: kind.mana_regen,
        },
        carried.map_or(Regen::NONE, |carried| Regen {
            hp: carried.hp_regen,
            mana: carried.mana_regen,
        }),
        attributes,
        max,
        working,
    );
    // A mana regeneration amplification takes its share of all the mana regenerated, never of a
    // loss.
    let amp_pct =
        carried.map_or(0, |carried| carried.mana_regen_amp_pct) + extra_mana_regen_amp_pct;
    if amp_pct != 0 && regen.mana > Fixed::ZERO {
        regen.mana = scaled(regen.mana, 100 + amp_pct);
    }
    regen
}

/// Moves the pools with their maximums: each keeps its filled fraction, and
/// a unit with no stats behind it yet stands up full.
fn follow_pools(
    before: Option<Stats>,
    now: &Stats,
    health: Option<&mut Health>,
    mana: Option<&mut Mana>,
) {
    if let Some(hp) = health {
        hp.hp = before.map_or(now.max_hp, |before| {
            follow(hp.hp, before.max_hp, now.max_hp)
        });
    }
    if let Some(mp) = mana {
        mp.mana = before.map_or(now.max_mana, |before| {
            if before.max_mana == now.max_mana && now.temp_mana > 0 {
                let cap = now.max_mana + Fixed::from_int(now.temp_mana);
                mp.mana.clamp(Fixed::ZERO, cap)
            } else {
                follow(mp.mana, before.max_mana, now.max_mana)
            }
        });
    }
}

/// Adds Slark's Essence Shift temporary/permanent Agility gains and enemy all-attribute drains
/// (clamped `>= 1` per attribute for heroes) before `from_attributes`.
fn add_essence_shift(now: &mut Stats, on_it: Option<&Modifiers>) {
    let Some(on_it) = on_it else {
        return;
    };
    let mut agi_gain: i32 = 0;
    let mut drain_stacks: i32 = 0;
    for held in on_it.active() {
        match held.kind {
            ModifierKind::EssenceShiftBuff { agi } => {
                agi_gain = agi_gain.saturating_add(i32::from(agi));
            }
            ModifierKind::Counter {
                effect: EffectId::ESSENCE_SHIFT_PERMANENT,
                count,
            } => {
                agi_gain = agi_gain.saturating_add(i32::try_from(count).unwrap_or(i32::MAX));
            }
            ModifierKind::EssenceShiftDebuff => {
                drain_stacks = drain_stacks.saturating_add(1);
            }
            _ => {}
        }
    }
    if agi_gain > 0 {
        now.attributes.agility += Fixed::from_int(agi_gain);
    }
    if drain_stacks > 0 {
        let loss = Fixed::from_int(drain_stacks.saturating_mul(rules::ESSENCE_SHIFT_STAT_LOSS));
        let clamp_attr = |attr: Fixed| {
            if attr >= Fixed::ONE {
                (attr - loss).max(Fixed::ONE)
            } else {
                attr
            }
        };
        now.attributes.strength = clamp_attr(now.attributes.strength);
        now.attributes.agility = clamp_attr(now.attributes.agility);
        now.attributes.intelligence = clamp_attr(now.attributes.intelligence);
    }
}

/// Adds the haste of a feast that is running, the talent's attack speed
/// with it when its caster has learned it; its pace goes to `pace`.
fn add_feast(now: &mut Stats, pace: &mut Pace, on_it: &Modifiers, book: Option<&AbilityBook>) {
    let Some(level) = on_it.active().find_map(|held| match held.kind {
        ModifierKind::Feasting { level, .. } => Some(usize::from(level)),
        _ => None,
    }) else {
        return;
    };
    now.attack_speed += Fixed::from_int(rules::FEAST_ATTACK_SPEED[level]);
    if book.is_some_and(|book| book.has_talent(Talent::FeastAttackSpeed)) {
        now.attack_speed += Fixed::from_int(rules::TALENT_FEAST_ATTACK_SPEED);
    }
    pace.change(rules::FEAST_MOVE_PCT[level]);
}

/// Adds what the inventory proper carries as shares of what the attributes
/// already brought: of the maximum mana, of the base pace and what agility
/// adds to it, and of the magic the base resistance (intelligence's
/// included) lets through.
fn add_carried_shares(now: &mut Stats, carried: &Carried, illusion: bool, base_attack_speed: i32) {
    now.magic_resist_bp =
        bota_core::resist_both(now.magic_resist_bp, kept(illusion, carried.magic_resist_bp));
    if carried.mana_pct != 0 {
        now.max_mana += now.max_mana * Fixed::from_ratio(carried.mana_pct, 100);
    }
    if carried.hp_pct != 0 {
        now.max_hp += now.max_hp * Fixed::from_ratio(carried.hp_pct, 100);
    }
    if carried.base_attack_speed_pct != 0 {
        let base = Fixed::from_int(base_attack_speed) + agility_attack_speed(now.attributes);
        now.attack_speed += base * Fixed::from_ratio(carried.base_attack_speed_pct, 100);
    }
}

/// What the modifiers and the items on a unit add up to before they are
/// taken of what the unit has of its own.
struct Sums {
    /// Percent added to the pace; a slow takes off.
    pace: Pace,
    /// The pace something sets outright, as Dota's
    /// `MODIFIER_PROPERTY_MOVESPEED_ABSOLUTE`: what else changes the pace
    /// counts for nothing while it holds.
    absolute_pace: Option<i32>,
    /// Base movement speed override set by Hex (`MODIFIER_PROPERTY_MOVESPEED_BASE_OVERRIDE`).
    hex_base_speed: Option<i32>,
    /// Percent added to the main attack damage.
    damage_pct: i32,
    fractional_damage_bp: i32,
    /// Percent added to total outgoing attack damage (e.g. Counter Helix Scepter `-12%` per stack).
    outgoing_attack_pct: i32,
    /// Flat bonus attack damage: the items', the souls', the buffs'.
    bonus_damage: i32,
    /// Flat addition to the most a roll of the attack damage gives, after the percent bonuses.
    bonus_spread: i32,
    /// Basis points of Health Restoration taken off by the strongest of what
    /// attacks laid: Dota's Frost-based items do not stack, "the highest
    /// values take priority" (7.39).
    restoration_cut_bp: i32,
    /// Multiplicative Health Restoration factor accumulated from active modifiers,
    /// in basis points (`rules::NOMINAL_BP` = 100%).
    restoration_factor_bp: i32,
    restoration_redirect_pct: i32,
    mana_regen_amp_pct: i32,
    /// Basis points of pace lost to the strongest of what attacks laid, added to other slows.
    laid_slow_bp: i32,
    laid_attack_slow: i32,
    kill_stack_cap: i32,
    /// The magic resistance cut of the strongest ethereal form worn: several do not stack
    /// (Liquipedia, Ghost Scepter: "the one with higher value takes priority"). Absent for one
    /// that wears none.
    ethereal_pct: Option<i32>,
    /// Movement slow percent from Dust of Appearance, applied only when the unit is invisible.
    dust_slow_pct: i32,
}

impl Sums {
    fn of(on_it: Option<&Modifiers>) -> Sums {
        Sums {
            pace: Pace::of(on_it),
            absolute_pace: None,
            hex_base_speed: None,
            damage_pct: 0,
            fractional_damage_bp: 0,
            outgoing_attack_pct: 0,
            bonus_damage: 0,
            bonus_spread: 0,
            restoration_cut_bp: 0,
            restoration_factor_bp: rules::NOMINAL_BP,
            restoration_redirect_pct: 0,
            mana_regen_amp_pct: 0,
            laid_slow_bp: 0,
            laid_attack_slow: 0,
            kill_stack_cap: 0,
            ethereal_pct: None,
            dust_slow_pct: 0,
        }
    }
}

fn visage_damage_bonus(
    entity: Entity,
    abilities: &Table<AbilityBook>,
    summons: &crate::game::TimedSummons,
) -> i32 {
    let Some(book) = abilities.get(entity) else {
        return 0;
    };
    let level = |book: &AbilityBook, id| {
        book.slots
            .iter()
            .find(|s| s.id == id)?
            .level
            .checked_sub(1)
            .map(usize::from)
    };
    let data = &bota_core::heroes::visage::data::VISAGE_SUMMON_FAMILIARS;
    if let Some(level) = level(book, AbilityId::SUMMON_FAMILIARS) {
        return book.talented(data.value("visage_base_damage"), level).int();
    }
    let Some(level) = level(book, AbilityId::SUMMON_FAMILIARS_STONE_FORM) else {
        return 0;
    };
    let owner = summons
        .0
        .iter()
        .find(|s| s.entity == entity && s.ability == AbilityId::SUMMON_FAMILIARS)
        .and_then(|s| abilities.get(s.owner));
    let damage = data.value("familiar_attack_damage");
    owner.map_or(0, |book| {
        book.talented(damage, level).int() - damage.at(level).int()
    })
}

fn stone_caller_damage_bp(
    entity: Entity,
    book: Option<&AbilityBook>,
    level: u8,
    charges: &[crate::game::AbilityChargeSlot],
    used: bool,
) -> i32 {
    if !book.is_some_and(|b| {
        b.slots
            .iter()
            .any(|s| s.id == AbilityId::STONE_CALLER && s.level > 0)
    }) {
        return 0;
    }
    let data = &bota_core::heroes::earth_spirit::data::EARTH_SPIRIT_STONE_CALLER;
    let limit = data.value("AbilityCharges").at(0).int() + i32::from(level / 5);
    let unused = charges
        .iter()
        .find(|c| c.owner == entity && c.ability == AbilityId::STONE_CALLER)
        .map_or(limit, |c| {
            (limit + i32::from(c.charges) - i32::from(c.max_charges)).clamp(0, limit)
        });
    let per_stone = data.value("attack_damage_per_stone").at(0).0;
    let refreshed = if used {
        data.value("attack_damage_per_stone_used").at(0).0
    } else {
        0
    };
    (unused * per_stone + refreshed) / 10
}

/// The attack damage as Dota adds it up (Liquipedia, *Attack Damage*: the
/// base and main value times the percent bonus multiplier, plus the flat
/// bonuses): the main damage, its base and what the primary attribute pays,
/// is taken once by the sum of every percent bonus, its spread with it, and
/// every flat bonus comes after.
fn attack_damage(now: &mut Stats, sums: &Sums) {
    let main = now.damage;
    now.base_attack_damage = main;
    now.base_attack_spread = now.damage_spread;
    let damage_bp = sums.damage_pct * (rules::NOMINAL_BP / 100) + sums.fractional_damage_bp;
    let bonus =
        |base| (i64::from(base) * i64::from(damage_bp) / i64::from(rules::NOMINAL_BP)) as i32;
    now.damage = main + bonus(main) + sums.bonus_damage;
    now.damage_spread += bonus(now.damage_spread) + sums.bonus_spread;
    if sums.outgoing_attack_pct != 0 {
        let keep = (100 + sums.outgoing_attack_pct).max(0);
        now.damage = now.damage * keep / 100;
        now.damage_spread = now.damage_spread * keep / 100;
        now.base_attack_damage = now.base_attack_damage * keep / 100;
        now.base_attack_spread = now.base_attack_spread * keep / 100;
    }
}

/// Who wears what is on a unit, as its modifiers read it: `base_armor`, what
/// a share of its base armor is taken of, whether it is a hero, whether it is
/// an illusion, and whether the fountain's buff shelters it.
#[derive(Clone, Copy)]
struct Wearer {
    base_armor: Fixed,
    hero: bool,
    ranged: bool,
    illusion: bool,
    sheltered_by_fountain: bool,
    night: bool,
    hero_level: u8,
    broken: bool,
    melee_range_bonus: i32,
    finger_kills: u32,
    finger_per_kill: i32,
    culling_level: usize,
}

/// A bonus as a unit keeps it: an illusion keeps none of a bonus of attack
/// damage, armor or magic resistance, but every cut of them.
fn kept<T: Ord + Default>(illusion: bool, bonus: T) -> T {
    if illusion {
        bonus.min(T::default())
    } else {
        bonus
    }
}

/// Adds what the inventory proper carries; its flat damage is a bonus, and
/// an illusion keeps none of it nor of the armor.
fn add_carried(
    now: &mut Stats,
    sums: &mut Sums,
    carried: &Carried,
    illusion: bool,
    night: bool,
    is_hero: bool,
) {
    now.attributes += carried.attributes;
    if carried.primary_stat != 0 || carried.primary_stat_universal != 0 {
        match now.primary {
            Some(bota_proto::Attribute::Strength) => {
                now.attributes.strength += Fixed::from_int(carried.primary_stat);
            }
            Some(bota_proto::Attribute::Agility) => {
                now.attributes.agility += Fixed::from_int(carried.primary_stat);
            }
            Some(bota_proto::Attribute::Intelligence) => {
                now.attributes.intelligence += Fixed::from_int(carried.primary_stat);
            }
            None if is_hero => {
                now.attributes += Attributes::all(carried.primary_stat_universal);
            }
            None => {}
        }
    }
    now.aoe_bonus = carried.aoe_bonus;
    now.aoe_pct = carried.aoe_pct;
    now.cast_range_bonus = carried.cast_range_bonus;
    now.bonus_gpm = kept(illusion, carried.bonus_gpm);
    now.bonus_potency_pct = kept(illusion, carried.bonus_potency_pct);
    now.debuff_amp_pct = now.debuff_amp_pct.saturating_add(carried.debuff_amp_pct);
    now.attack_magic_damage = kept(illusion, carried.attack_magic_damage);
    now.knockback_resist_bp =
        bota_core::resist_both(now.knockback_resist_bp, carried.knockback_resist_bp);
    if carried.incoming_damage_pct != 0 {
        now.damage_taken_bp =
            (i64::from(now.damage_taken_bp) * i64::from(100 + carried.incoming_damage_pct) / 100)
                .clamp(0, i32::MAX.into()) as i32;
    }
    if carried.outgoing_damage_pct != 0 {
        let delta = kept(illusion, carried.outgoing_damage_pct) * rules::NOMINAL_BP / 100;
        now.physical_amp_bp += delta;
        now.magic_amp_bp += delta;
        now.pure_amp_bp += delta;
    }
    if carried.bat_reduce_pct != 0 {
        let factor = (100 - carried.bat_reduce_pct).clamp(1, 200) as u32;
        now.attack_time = ((u64::from(now.attack_time) * u64::from(factor)) / 100).max(1) as u32;
    }
    if carried.unobstructed {
        now.unobstructed_movement = true;
        now.tree_walking = true;
        now.phased = true;
    }
    now.max_hp += Fixed::from_int(carried.hp);
    now.max_mana += Fixed::from_int(carried.mana);
    sums.bonus_damage += kept(illusion, carried.damage);
    sums.damage_pct += carried.base_damage_pct;
    now.damage_to_creeps += kept(illusion, carried.damage_to_creeps);
    now.attack_speed += Fixed::from_int(carried.attack_speed);
    now.armor += kept(illusion, carried.armor);
    now.move_speed +=
        Fixed::from_int(carried.move_speed + carried.lace_speed + carried.flat_move_speed);
    if night && carried.night_vision != 0 {
        now.vision += Fixed::from_int(carried.night_vision);
    }
    if carried.vision_reduce_pct != 0 {
        let keep = (100 - carried.vision_reduce_pct).clamp(0, 100);
        now.vision = now.vision * Fixed::from_ratio(keep, 100);
    }
    now.evasion = carried.evasion;
    now.lifesteal_pct += carried.lifesteal_pct;
    now.attack_heal += kept(illusion, carried.attack_heal);
    now.roll_count = now.roll_count.max(kept(illusion, carried.roll_count));
    sums.bonus_spread += kept(illusion, carried.max_damage);
    now.spell_lifesteal_pct += carried.spell_lifesteal_pct;
    now.spell_amp_pct += carried.spell_amp_pct;
    now.cast_speed_pct += carried.cast_speed_pct;
    now.damage_block = carried.damage_block;
    now.damage_blocks = carried.damage_blocks;
    let range = if now.projectile_speed.is_none() {
        carried.melee_range
    } else {
        carried.ranged_range
    };
    now.attack_range += Fixed::from_int(range);
    if let Some(speed) = &mut now.projectile_speed {
        *speed += Fixed::from_int(carried.projectile_speed_bonus);
    }
    sums.kill_stack_cap = carried.kill_stack_cap;
}

/// What the flesh heap has kept, worth strength by the stack, what the
/// keeper's talents make of it. Only a hero whose innate it is keeps any.
fn add_heap(now: &mut Stats, kept: u32, book: Option<&AbilityBook>) {
    if kept == 0 {
        return;
    }
    let per_stack = book.map_or(rules::FLESH_HEAP_STRENGTH_PER_STACK, |book| {
        fixed(book.talented(rules::FLESH_HEAP_STRENGTH_VALUE, 0))
    });
    let kept = i32::try_from(kept).unwrap_or(i32::MAX);
    now.attributes.strength += per_stack * Fixed::from_int(kept);
}

/// Adds what every working modifier on a unit is worth to its stats, each
/// percent change of its pace and of its main attack damage, and its flat
/// bonus damage, to `sums` (a slow taken off, a haste added). What holds a
/// unit still, what burns it and what it hands out are read where they are
/// acted on, not here.
fn bright_speed_bonus(
    intelligence: Fixed,
    book: Option<&AbilityBook>,
    broken: bool,
    spirit_form: bool,
) -> Fixed {
    use bota_core::heroes::keeper_of_the_light::data::{
        KEEPER_OF_THE_LIGHT_BRIGHT_SPEED, KEEPER_OF_THE_LIGHT_SPIRIT_FORM,
    };
    let Some(book) = book.filter(|book| {
        !broken
            && book
                .slots
                .iter()
                .any(|slot| slot.id == bota_proto::AbilityId::BRIGHT_SPEED && slot.level > 0)
    }) else {
        return Fixed::ZERO;
    };
    let per_speed = KEEPER_OF_THE_LIGHT_BRIGHT_SPEED
        .value("intelligence_per_speed")
        .at(0)
        .int();
    let bonus = Fixed::from_ratio(intelligence.to_int().max(0) / per_speed, 1);
    if spirit_form {
        let amp = book
            .talented(KEEPER_OF_THE_LIGHT_SPIRIT_FORM.value("movement_speed"), 0)
            .int();
        bonus * Fixed::from_ratio(100 + amp, 100)
    } else {
        bonus
    }
}

fn add_modifiers<'a>(
    now: &mut Stats,
    sums: &mut Sums,
    working: impl Iterator<Item = &'a Modifier>,
    wearer: Wearer,
    modifiers: &Table<Modifiers>,
) {
    for held in working {
        sums.pace.change_bp(i32::from(held.move_speed_bp));
        match held.kind {
            ModifierKind::Spell {
                ability: NeutralAbility::Purge,
                amount,
                ..
            } => {
                sums.pace.change(-i32::from(amount).min(100));
            }
            ModifierKind::Spell { ability, level, .. } => {
                if let Some(buff) = spell_buff(ability) {
                    add_buff(now, sums, &buff, level, wearer);
                }
            }
            ModifierKind::ItemBuff { amount, .. } => {
                if let Some((buff, level)) = held.kind.stat_buff_for(wearer.ranged) {
                    add_buff(
                        now,
                        sums,
                        &buff,
                        level,
                        Wearer {
                            illusion: false,
                            ..wearer
                        },
                    );
                }
                if let Some(template) = bota_core::item_modifier(held.kind) {
                    if template.active_damage_block.is_some() && amount > 0 {
                        bota_core::push_damage_block(
                            &mut now.damage_blocks,
                            bota_core::DamageBlock {
                                chance: Odds::ALWAYS,
                                amount,
                            },
                        );
                        now.damage_block = now.damage_blocks[0];
                    }
                    if template.temp_mana > 0 && amount > 0 {
                        now.temp_mana = now.temp_mana.saturating_add(amount);
                    }
                }
                match super::restoration::effect(held, modifiers) {
                    Some(super::restoration::Effect::Cut(pct)) => {
                        let cut_bp = pct.clamp(0, 100) * rules::NOMINAL_BP / 100;
                        sums.restoration_factor_bp =
                            scale_restoration(sums.restoration_factor_bp, -cut_bp);
                    }
                    Some(super::restoration::Effect::Redirect { pct, .. }) => {
                        sums.restoration_redirect_pct =
                            sums.restoration_redirect_pct.saturating_add(pct);
                    }
                    None => {}
                }
            }
            ModifierKind::Slowed { pct } => sums.pace.change(-pct.clamp(0, 100)),
            ModifierKind::Shadowraze { stacks, slow_pct } if slow_pct > 0 => {
                let slow = i32::from(stacks)
                    .saturating_mul(i32::from(slow_pct))
                    .min(100);
                sums.pace.change(-slow);
            }
            ModifierKind::Rotting {
                slow_pct,
                regen_cut_pct,
                ..
            } => {
                sums.pace.change(-i32::from(slow_pct).clamp(0, 100));
                if regen_cut_pct > 0 {
                    let cut_bp = i32::from(regen_cut_pct).clamp(0, 100) * rules::NOMINAL_BP / 100;
                    sums.restoration_factor_bp =
                        scale_restoration(sums.restoration_factor_bp, -cut_bp);
                }
            }
            ModifierKind::Swallowed { .. }
            | ModifierKind::StormboltHide
            | ModifierKind::VoodooSwitcheroo
            | ModifierKind::DeathSeekerHide
            | ModifierKind::MantaPhase
            | ModifierKind::TricksOfTheTradePhase
            | ModifierKind::StatMod {
                effect: EffectId::PHANTASM_INVULN | EffectId::INFEST,
                ..
            } => {
                now.out_of_world = true;
                now.invulnerable = true;
                now.hides = true;
                now.true_sight_immune = true;
                now.phased = true;
            }
            ModifierKind::SmokeScreen {
                miss_pct,
                armor_reduction,
                ..
            } => {
                now.blind = now.blind.or(Odds::percent(miss_pct));
                if armor_reduction > 0 {
                    now.armor -= Fixed::from_int(i32::from(armor_reduction));
                }
            }
            ModifierKind::CloakAndDagger {
                faded,
                bonus_ms_pct,
                ..
            } => {
                if faded && !wearer.broken {
                    now.hides = true;
                    if bonus_ms_pct > 0 {
                        sums.pace.change(i32::from(bonus_ms_pct));
                    }
                }
            }
            ModifierKind::StatBuff { buff, .. } => {
                add_buff(now, sums, &buff, 1, wearer);
            }
            ModifierKind::Afterburner { half_ms } => {
                now.move_speed += Fixed::from_ratio(i32::from(half_ms), 2);
            }
            ModifierKind::RocketBarrage { .. } | ModifierKind::FlakCannon { .. } => {}
            ModifierKind::WrathOfGod => {
                if !wearer.broken {
                    sums.bonus_damage += kept(
                        wearer.illusion,
                        bota_core::wrath_of_god_damage(now.attributes.strength, wearer.hero_level),
                    );
                }
            }
            ModifierKind::Witchcraft => {
                if !wearer.broken {
                    sums.pace
                        .change_bp(bota_core::witchcraft_move_speed_bp(wearer.hero_level));
                }
            }
            ModifierKind::SpiritSiphon { attack_slow, .. } => {
                if attack_slow > 0 {
                    now.attack_speed -= Fixed::from_int(i32::from(attack_slow));
                }
            }
            ModifierKind::Hexed { movespeed, .. } => {
                sums.hex_base_speed = Some(
                    sums.hex_base_speed
                        .map_or(movespeed, |had| had.min(movespeed)),
                );
            }
            ModifierKind::ManaDrain { move_pct, ally } => {
                if ally {
                    sums.pace.change(move_pct.max(0));
                } else {
                    sums.pace.change(-move_pct.clamp(0, 100));
                }
            }
            ModifierKind::ManaDrainImmunity { magic_resist_pct } => {
                let pct = kept(wearer.illusion, magic_resist_pct);
                if pct != 0 {
                    let resist_bp = (pct * rules::NOMINAL_BP / 100)
                        .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
                    now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, resist_bp);
                }
            }
            ModifierKind::FingerPunch { level, .. } => {
                now.projectile_speed = None;
                now.attack_range =
                    Fixed::from_int(rules::FINGER_PUNCH_ATTACK_RANGE + wearer.melee_range_bonus);
                now.move_speed += Fixed::from_int(rules::FINGER_PUNCH_BONUS_MS);
                let idx = usize::from(level).min(rules::FINGER_PUNCH_BONUS_DAMAGE.len() - 1);
                let base_punch = rules::FINGER_PUNCH_BONUS_DAMAGE[idx];
                let extra = i32::try_from(wearer.finger_kills)
                    .unwrap_or(i32::MAX)
                    .saturating_mul(wearer.finger_per_kill);
                sums.bonus_damage += kept(wearer.illusion, base_punch.saturating_add(extra));
            }
            ModifierKind::EnchantTotem { damage_pct, .. } => {
                sums.damage_pct += damage_pct;
                now.attack_range += Fixed::from_int(rules::ENCHANT_TOTEM_BONUS_RANGE);
                now.accuracy = now.accuracy.or(Odds::percent(100));
            }
            ModifierKind::BloodGrenade { .. } => {
                let slow = grenade_of(held.inflictor).map_or(0, |spec| spec.slow_pct);
                sums.pace.change(-slow);
            }
            ModifierKind::Hastened { pct } | ModifierKind::Haste { pct } => {
                sums.pace.change(pct.max(0));
            }
            ModifierKind::BonusArmor { armor, .. } => now.armor += kept(wearer.illusion, armor),
            ModifierKind::ArmorBroken { armor, magic_pct } => {
                now.armor -= armor;
                if magic_pct != 0 {
                    let_more_magic_through(now, magic_pct);
                }
            }
            ModifierKind::Laid { item, potency, .. } => {
                if let Some(laid) = item_def(item).and_then(|def| def.on_attack) {
                    now.armor -= laid.armor_at(potency);
                    let slow = laid.slow_bp_at(wearer.ranged, potency);
                    sums.laid_slow_bp = sums.laid_slow_bp.max(slow.clamp(0, rules::NOMINAL_BP));
                    let as_slow = laid.attack_slow_at(wearer.ranged, potency);
                    sums.laid_attack_slow = sums.laid_attack_slow.max(as_slow.max(0));
                    let cut = laid.restoration_cut_bp_at(potency);
                    sums.restoration_cut_bp =
                        sums.restoration_cut_bp.max(cut.clamp(0, rules::NOMINAL_BP));
                    let spell_cut = laid.spell_amp_debuff_bp_at(potency);
                    now.spell_amp_debuff_bp = now.spell_amp_debuff_bp.max(spell_cut.max(0));
                }
            }
            ModifierKind::DesolatorSouls { damage } => {
                if sums.kill_stack_cap > 0 {
                    sums.bonus_damage +=
                        kept(wearer.illusion, damage.clamp(0, sums.kill_stack_cap));
                }
            }
            ModifierKind::LaidMagicResist { item, potency } => {
                if let Some(laid) = item_def(item).and_then(|def| def.on_attack) {
                    let cut = laid.magic_resist_cut_pct_at(potency);
                    if cut > 0 {
                        let_more_magic_through(now, cut);
                    }
                }
            }
            ModifierKind::PurgeSlow { rate } => {
                let pct = super::item_wave_b::decaying_step_pct(
                    100,
                    rate,
                    held.ticks_left,
                    held.ticks_total,
                );
                sums.pace.change(-pct.clamp(0, 100));
            }
            ModifierKind::SuppressBuff { speed_pct, rate } => {
                now.phased = true;
                let pct = super::item_wave_b::decaying_step_pct(
                    speed_pct,
                    rate,
                    held.ticks_left,
                    held.ticks_total,
                );
                sums.pace.change(pct.max(0));
            }
            ModifierKind::MagicBroken { pct } => let_more_magic_through(now, pct),
            ModifierKind::Ethereal { pct } => {
                sums.ethereal_pct = Some(sums.ethereal_pct.map_or(pct, |had| had.max(pct)));
            }
            ModifierKind::GhostShroud {
                heal_bonus_pct,
                magic_resist_cut_pct,
                ..
            } => {
                let cut = i32::from(magic_resist_cut_pct);
                sums.ethereal_pct = Some(sums.ethereal_pct.map_or(cut, |had| had.max(cut)));
                sums.restoration_factor_bp =
                    scale_restoration(sums.restoration_factor_bp, i32::from(heal_bonus_pct) * 100);
                sums.mana_regen_amp_pct += i32::from(heal_bonus_pct);
            }
            ModifierKind::HeartstopperAura {
                heal_reduction_pct, ..
            } if heal_reduction_pct > 0 => {
                let cut_bp = i32::from(heal_reduction_pct).clamp(0, 100) * rules::NOMINAL_BP / 100;
                sums.restoration_factor_bp = scale_restoration(sums.restoration_factor_bp, -cut_bp);
            }
            ModifierKind::Guarded { armor, .. } => {
                now.armor += kept(wearer.illusion, Fixed::from_int(armor));
            }
            ModifierKind::Inspired {
                magic_resist_pct, ..
            } => {
                let pct = kept(wearer.illusion, magic_resist_pct);
                if pct != 0 {
                    let resist_bp = (pct * rules::NOMINAL_BP / 100)
                        .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
                    now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, resist_bp);
                }
            }
            ModifierKind::Shielded => now.invulnerable = true,
            // The Rejuvenation Aura's buff (modifier_fountain_aura_buff)
            // makes a unit whose row says so invulnerable and moves it at an
            // absolute pace, as Dota's courier at its fountain.
            ModifierKind::Fountain { .. } if wearer.sheltered_by_fountain => {
                now.invulnerable = true;
                sums.absolute_pace = Some(rules::COURIER_FOUNTAIN_SPEED);
            }
            ModifierKind::Phased => now.phased = true,
            ModifierKind::Flying => now.flies = true,
            ModifierKind::FountainInvulnerable => now.invulnerable = true,
            ModifierKind::FountainPassive => {
                now.accuracy = now.accuracy.or(Odds::percent(rules::FOUNTAIN_ACCURACY_PCT));
            }
            ModifierKind::Fortified => now.glyph = true,
            // An Amplify Damage Rune: more main attack damage, and spells
            // that deal more, added to every other source of either.
            ModifierKind::RuneAmplifyDamage => {
                sums.damage_pct += kept(wearer.illusion, AMPLIFY_DAMAGE_PCT);
                now.magic_amp_bp += AMPLIFY_SPELL_AMP_BP;
                now.pure_amp_bp += AMPLIFY_SPELL_AMP_BP;
            }
            // An Invisibility Rune hides its wearer once it has faded.
            ModifierKind::RuneInvisibility => {
                let faded = held
                    .ticks_total
                    .zip(held.ticks_left)
                    .is_some_and(|(total, left)| {
                        total.saturating_sub(left) >= INVISIBILITY_FADE_TICKS
                    });
                now.hides |= faded;
            }
            ModifierKind::RuneDisguise => {
                now.hides = true;
                now.true_sight_immune = true;
            }
            ModifierKind::LastWord { side, .. } => {
                now.vision_grant = Some((side, Fixed::from_int(300)));
            }
            ModifierKind::VisionGrant { side, day, night } => {
                let radius = if wearer.night { night } else { day };
                now.vision_grant = Some((side, Fixed::from_int(radius)));
            }
            ModifierKind::Journey { ability, stops, .. } => {
                if let Some(policy) = bota_core::migration_of(ability) {
                    now.move_speed += Fixed::from_int(
                        (i32::from(stops) * policy.speed_per_stop).min(policy.max_speed_bonus),
                    );
                }
            }
            ModifierKind::ShadowStrike { slow_pct, .. } => {
                let left = held.ticks_left.unwrap_or(0);
                let total = held
                    .ticks_total
                    .unwrap_or(rules::SHADOW_STRIKE_DURATION_TICKS);
                let cur = bota_core::shadow_strike_slow_pct(i32::from(slow_pct), left, total);
                sums.pace.change(-cur);
            }
            ModifierKind::BattleHunger {
                slow_pct,
                facing_away,
                ..
            } => {
                if facing_away {
                    sums.pace.change(-i32::from(slow_pct));
                }
            }
            ModifierKind::CounterHelixDamageReduction { stacks } => {
                sums.outgoing_attack_pct -=
                    i32::from(stacks) * rules::COUNTER_HELIX_SCEPTER_DAMAGE_REDUCTION_PCT;
            }
            ModifierKind::Counter {
                effect: EffectId::CULLING_BLADE_PERMANENT,
                count,
            } => {
                now.armor += kept(
                    wearer.illusion,
                    bota_core::culling_blade_armor_bonus(count, wearer.culling_level),
                );
            }
            ModifierKind::Counter {
                effect: EffectId::DUEL_DAMAGE_BOOST,
                count,
            } => {
                if !wearer.illusion {
                    sums.bonus_damage += count.min(i32::MAX as u32) as i32;
                }
            }
            ModifierKind::Counter {
                effect: EffectId::ALCHEMIST_SCEPTER_SYNTH,
                count,
            } => {
                if !wearer.illusion && !wearer.broken {
                    let per = bota_core::heroes::alchemist::data::ALCHEMIST_GOBLINS_GREED
                        .value("scepter_bonus_damage")
                        .first()
                        .int();
                    sums.bonus_damage += per.saturating_mul(count.min(100) as i32);
                }
            }
            ModifierKind::SwiftBlink { move_pct, .. } => {
                now.phased = true;
                sums.pace.change(move_pct);
            }
            ModifierKind::OverwhelmingBlink {
                move_slow,
                attack_slow,
                ..
            } => {
                sums.pace.change(-move_slow);
                now.attack_speed -= Fixed::from_int(attack_slow);
            }
            ModifierKind::HurricanePikeRange { bonus_as, .. } => {
                now.attack_speed += Fixed::from_int(bonus_as);
            }
            ModifierKind::Cyclone { movable_speed, .. } => {
                now.cyclone = true;
                now.invulnerable = true;
                now.phased = true;
                if movable_speed > 0 {
                    sums.absolute_pace = Some(movable_speed);
                }
            }
            ModifierKind::ItemInvis {
                fade_left,
                move_pct,
                phased,
                ..
            } => {
                if fade_left == 0 {
                    now.hides = true;
                }
                if move_pct != 0 {
                    sums.pace.change(move_pct);
                }
                if phased {
                    now.phased = true;
                }
            }
            ModifierKind::DustRevealed { slow_pct } => {
                if slow_pct != 0 {
                    sums.dust_slow_pct = sums.dust_slow_pct.max(slow_pct);
                }
            }
            ModifierKind::SmokeOfDeceit { move_pct, .. } => {
                now.hides = true;
                now.true_sight_immune = true;
                if move_pct != 0 {
                    sums.pace.change(move_pct);
                }
            }
            ModifierKind::CaduceusSlow { slow_pct, .. } => {
                sums.pace.change(-slow_pct);
            }
            ModifierKind::EchoSabreSlow {
                slow_pct,
                attack_slow,
            } => {
                sums.pace.change(-slow_pct);
                now.attack_speed -= Fixed::from_int(attack_slow);
            }
            ModifierKind::CaduceusHaste { move_pct } => {
                sums.pace.change(move_pct);
            }
            ModifierKind::SoulDamage {
                restoration_cut_pct,
                ..
            } => {
                if restoration_cut_pct > 0 {
                    let cut = i32::from(restoration_cut_pct).clamp(0, 100) * 100;
                    sums.restoration_factor_bp =
                        scale_restoration(sums.restoration_factor_bp, -cut);
                }
            }
            ModifierKind::HealAmpBuff { amp_pct, .. } => {
                sums.restoration_factor_bp =
                    scale_restoration(sums.restoration_factor_bp, amp_pct * 100);
            }
            ModifierKind::BloodslingerDebuff {
                slow_min_pct,
                slow_max_pct,
                total_ticks,
                ..
            } => {
                let min_s = i32::from(slow_min_pct);
                let max_s = i32::from(slow_max_pct);
                let total = i32::from(total_ticks).max(1);
                let left = (held.ticks_left.unwrap_or(0) as i32).clamp(0, total);
                let slow = min_s + (max_s - min_s) * left / total;
                sums.pace.change(-slow);
            }
            ModifierKind::ConsecratedSpeed { move_pct } => {
                if move_pct > 0 {
                    sums.pace.change(i32::from(move_pct));
                }
            }
            ModifierKind::ConsecratedBarrier { .. } => {}
            ModifierKind::UnholyStrength { item, .. } => {
                if let Some(def) = item_def(item) {
                    let dmg = def.value_int("unholy_bonus_damage");
                    let arm = def.value_int("unholy_bonus_armor");
                    sums.bonus_damage += kept(wearer.illusion, dmg);
                    now.armor += kept(wearer.illusion, Fixed::from_int(arm));
                    if item == bota_proto::ItemId::BERSERKERS_SABATONS {
                        now.phased = true;
                        let ms_pct = if wearer.ranged {
                            def.value_int("phase_movement_speed_range")
                        } else {
                            def.value_int("phase_movement_speed")
                        };
                        sums.pace.change(ms_pct);
                    }
                }
            }
            ModifierKind::Dominated { overlord } => {
                let item = if overlord {
                    bota_proto::ItemId::HELM_OF_THE_OVERLORD
                } else {
                    bota_proto::ItemId::HELM_OF_THE_DOMINATOR
                };
                if let Some(def) = item_def(item) {
                    let min_hp = Fixed::from_int(def.value_int("health_min"));
                    if now.max_hp < min_hp {
                        now.max_hp = min_hp;
                    }
                    let base_ms = Fixed::from_int(def.value_int("speed_base"));
                    if now.move_speed < base_ms {
                        now.move_speed = base_ms;
                    }
                    sums.bonus_damage += def.value_int("creep_bonus_damage");
                    now.armor += Fixed::from_int(def.value_int("creep_bonus_armor"));
                    now.hp_regen += Fixed::from_ratio(
                        def.value_int("creep_bonus_hp_regen"),
                        rules::TICKS_PER_SECOND as i32,
                    );
                    now.mana_regen += Fixed::from_ratio(
                        def.value_int("creep_bonus_mp_regen"),
                        rules::TICKS_PER_SECOND as i32,
                    );
                }
            }
            ModifierKind::MeteorBurn { slow_pct, .. }
            | ModifierKind::StarforgeFrostfireBurn { slow_pct, .. } => {
                if slow_pct > 0 {
                    sums.pace.change(-i32::from(slow_pct));
                }
            }
            ModifierKind::Counter {
                effect: EffectId::TIDEHUNTER_LEVIATHANS_CATCH,
                count,
            } => {
                if !wearer.illusion {
                    let (hp, range, _) = bota_core::leviathans_catch_bonuses(count);
                    now.max_hp += Fixed::from_int(hp);
                    now.attack_range += Fixed::from_int(range);
                }
            }
            ModifierKind::ViperPoisonAttack {
                stacks,
                slow_milli,
                magic_resist_pct,
                armor_shred,
                ..
            } => {
                let s = i32::from(stacks);
                sums.pace.change(-(slow_milli * s / 1000));
                let mr = i32::from(magic_resist_pct) * s;
                if mr > 0 {
                    let_more_magic_through(now, mr);
                }
                if armor_shred > 0 {
                    now.armor -= Fixed::from_int(i32::from(armor_shred) * s);
                }
            }
            ModifierKind::ViperNethertoxin { attack_slow, .. } => {
                now.attack_speed -= Fixed::from_int(i32::from(attack_slow));
            }
            ModifierKind::CorrosiveSkinSlow { attack_slow, .. } => {
                now.attack_speed -= Fixed::from_int(i32::from(attack_slow));
            }
            ModifierKind::ViperStrike {
                move_slow_pct,
                attack_slow,
                ..
            } => {
                let left = held.ticks_left.unwrap_or(0);
                let total = held.ticks_total.unwrap_or(1);
                let ms = bota_core::viper_strike_slow(i32::from(move_slow_pct), left, total);
                let as_slow = bota_core::viper_strike_slow(i32::from(attack_slow), left, total);
                sums.pace.change(-ms);
                now.attack_speed -= Fixed::from_int(as_slow);
            }
            ModifierKind::ShadowDance { bonus_as } => {
                now.hides = true;
                now.true_sight_immune = true;
                now.attack_speed += Fixed::from_int(i32::from(bonus_as));
            }
            ModifierKind::Counter {
                effect: EffectId::EYE_OF_THE_STORM_ARMOR,
                count,
            } => {
                let stacks = i32::try_from(count).unwrap_or(i32::MAX);
                now.armor -=
                    Fixed::from_int(stacks.saturating_mul(rules::EYE_OF_THE_STORM_ARMOR_REDUCTION));
            }
            ModifierKind::UnstableCurrent => {
                if !wearer.broken {
                    sums.pace
                        .change(bota_core::unstable_current_move_pct(wearer.hero_level));
                }
            }
            ModifierKind::FreezingField { scepter: true, .. } => {
                sums.pace.change(
                    rules::FREEZING_FIELD_SELF_SLOW_VALUE
                        .talented(0, |k| k == "special_bonus_scepter")
                        .int(),
                );
            }
            ModifierKind::AstralStepMark { slow_pct, .. } => {
                sums.pace.change(-i32::from(slow_pct));
            }
            ModifierKind::StatMod {
                effect,
                mut delta,
                flags,
                ..
            } => {
                if effect == EffectId::SHADOW_DEMON_DISRUPTION {
                    if flags.has(bota_core::ModFlags::STUNNED) {
                        now.disrupted = true;
                    } else if wearer.illusion {
                        // Disruption adds to the copy's base damage.
                        now.damage += i32::from(std::mem::take(&mut delta.damage));
                    }
                }
                if effect == EffectId::PUGNA_DECREPIFY {
                    let amp = -i32::from(delta.magic_resist_pct);
                    sums.ethereal_pct = Some(sums.ethereal_pct.map_or(amp, |had| had.max(amp)));
                    delta.magic_resist_pct = 0;
                } else if effect == EffectId::PUGNA_DECREPIFY_ALLY {
                    sums.ethereal_pct = Some(sums.ethereal_pct.unwrap_or(0));
                }
                if effect == EffectId::MOONLIGHT_SHADOW {
                    let bonus = i32::from(std::mem::take(&mut delta.outgoing_damage_pct))
                        * rules::NOMINAL_BP
                        / 100;
                    now.physical_amp_bp += bonus;
                    now.magic_amp_bp += bonus;
                    now.pure_amp_bp += bonus;
                }
                if effect == EffectId::TIME_DILATION_SELFBUFF {
                    let left = held.ticks_left.unwrap_or(0) as i32;
                    let total = held.ticks_total.unwrap_or(1).max(1) as i32;
                    delta.move_speed_pct = (i32::from(delta.move_speed_pct) * left / total) as i16;
                    delta.attack_speed = (i32::from(delta.attack_speed) * left / total) as i16;
                }
                if effect == EffectId::FIREFLY
                    && let (Some(left), Some(total)) = (held.ticks_left, held.ticks_total)
                {
                    delta.move_speed_pct = (i32::from(delta.move_speed_pct)
                        * total.saturating_sub(left) as i32
                        / total.max(1) as i32) as i16;
                }
                if matches!(
                    effect,
                    EffectId::TOMBSTONE_BUNKER
                        | EffectId::PHASE_SHIFT
                        | EffectId::DISSIMILATE_PHASE
                        | EffectId::DOPPELGANGER_PHASE
                        | EffectId::SUPERNOVA_HIDING
                ) {
                    now.out_of_world = true;
                    now.invulnerable = true;
                    now.hides = true;
                    now.true_sight_immune = true;
                    now.phased |= effect == EffectId::TOMBSTONE_BUNKER;
                } else if effect == EffectId::SLEIGHT_OF_FIST_CASTER {
                    now.invulnerable = true;
                    now.hides = true;
                    now.true_sight_immune = true;
                }
                if matches!(
                    effect,
                    EffectId::PIERCE_THE_VEIL | EffectId::SPECTRAL_SLUG_ETHEREAL
                ) {
                    let clean_flags =
                        bota_core::ModFlags(flags.0 & !bota_core::ModFlags::ETHEREAL.0);
                    add_stat_delta(now, sums, delta, clean_flags, wearer);
                    now.ethereal = true;
                } else {
                    add_stat_delta(now, sums, delta, flags, wearer);
                }
                if effect == EffectId::MOMENT_OF_COURAGE_LIFESTEAL {
                    now.attack_speed += Fixed::from_int(1000);
                } else if matches!(
                    effect,
                    EffectId::TUSK_SNOWBALL_MOVEMENT | EffectId::SNAPFIRE_GOBBLE_UP_UNIT
                ) {
                    now.out_of_world = true;
                    now.hides = true;
                    now.phased = true;
                } else if effect == EffectId::SNAPFIRE_LIL_SHREDDER_BUFF {
                    now.attack_time = 1000;
                }
            }
            ModifierKind::Periodic {
                effect,
                mut delta,
                flags,
                ..
            } => {
                if effect == EffectId::LICH_FROST_SHIELD {
                    delta.incoming_damage_pct = 0;
                }
                if effect == EffectId::BANE_ENFEEBLE {
                    sums.outgoing_attack_pct += i32::from(std::mem::take(&mut delta.damage_pct));
                }
                add_stat_delta(now, sums, delta, flags, wearer);
            }
            ModifierKind::Stacks {
                effect,
                stacks,
                per_stack,
                ..
            } => {
                if !(matches!(
                    effect,
                    EffectId::BLADEFORM | EffectId::LINA_FIERY_SOUL | EffectId::BRISTLEBACK_WARPATH
                ) && wearer.broken)
                {
                    let mut scaled = per_stack.scaled(stacks);
                    if effect == EffectId::BRISTLEBACK_VISCOUS_NASAL_GOO && stacks > 0 {
                        // Base armor equals armor_per_stack (1/2/3/4); base move slow is 12%.
                        scaled.armor_tenths =
                            scaled.armor_tenths.saturating_add(per_stack.armor_tenths);
                        scaled.move_speed_pct = scaled.move_speed_pct.saturating_sub(12);
                    }
                    add_stat_delta(now, sums, scaled, bota_core::ModFlags::NONE, wearer);
                }
                if effect == EffectId::OVERPOWER && stacks > 0 {
                    let bonus_as = bota_core::heroes::ursa::data::URSA_OVERPOWER
                        .value("attack_speed_bonus_pct")
                        .first()
                        .int();
                    now.attack_speed += Fixed::from_int(bonus_as);
                }
                if effect == EffectId::ELECTRIC_RAVE && stacks > 0 {
                    let bonus_as = bota_core::heroes::storm_spirit::data::STORM_SPIRIT_OVERLOAD
                        .value("shard_attack_speed_bonus")
                        .talented(0, |k| k == "special_bonus_shard")
                        .int();
                    now.attack_speed += Fixed::from_int(bonus_as);
                }
            }
            ModifierKind::BoneGuardSummon { respawn_ticks, .. } => {
                if respawn_ticks > 0 {
                    now.out_of_world = true;
                    now.invulnerable = true;
                    now.hides = true;
                    now.true_sight_immune = true;
                    now.phased = true;
                }
            }
            ModifierKind::WraithDelay {
                attack_speed,
                move_speed_pct,
                ..
            } => {
                now.attack_speed += Fixed::from_int(i32::from(attack_speed));
                sums.pace.change(i32::from(move_speed_pct));
                sums.restoration_factor_bp = 0;
                now.phased = true;
                now.unobstructed_movement = true;
            }
            ModifierKind::BladeFury { move_speed, .. } => {
                if move_speed != 0 {
                    now.move_speed += Fixed::from_int(i32::from(move_speed));
                }
                if !wearer.illusion {
                    let resist_bp = 80 * rules::NOMINAL_BP / 100;
                    now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, resist_bp);
                }
            }
            ModifierKind::Omnislash {
                bonus_damage,
                bonus_as,
                ..
            } => {
                now.invulnerable = true;
                now.phased = true;
                sums.bonus_damage += kept(wearer.illusion, i32::from(bonus_damage));
                now.attack_speed += Fixed::from_int(i32::from(bonus_as));
            }
            ModifierKind::BoneChill {
                stacks, slow_pct, ..
            } => {
                if stacks > 0 && slow_pct > 0 {
                    let total = (i32::from(stacks) * i32::from(slow_pct)).min(100);
                    sums.pace.change(-total);
                }
            }
            ModifierKind::ColdFeet { slow_pct, .. } => {
                if slow_pct > 0 {
                    sums.pace.change(-i32::from(slow_pct));
                }
            }
            ModifierKind::IceBlast { .. } => {
                sums.restoration_factor_bp = 0;
            }
            ModifierKind::ThunderStrike { .. } => {}
            ModifierKind::SpellBlock
            | ModifierKind::EchoShell
            | ModifierKind::SoulHeal { .. }
            | ModifierKind::ComboBreaker
            | ModifierKind::StaticCharge { .. }
            | ModifierKind::ViperNoseDive
            | ModifierKind::DarkPact { .. }
            | ModifierKind::Pounce { .. }
            | ModifierKind::PounceLeash { .. }
            | ModifierKind::EssenceShiftBuff { .. }
            | ModifierKind::EssenceShiftDebuff
            | ModifierKind::EyeOfTheStorm { .. }
            | ModifierKind::FreezingField { scepter: false, .. }
            | ModifierKind::Frostbite { .. }
            | ModifierKind::CrystalCloneStatue { .. }
            | ModifierKind::DelayedSpell { .. }
            | ModifierKind::AuraEmitter { .. }
            | ModifierKind::Control { .. }
            | ModifierKind::Recovery { .. }
            | ModifierKind::Mending { .. }
            | ModifierKind::Clarity { .. }
            | ModifierKind::Fountain { .. }
            | ModifierKind::FountainDamage { .. }
            | ModifierKind::Stunned
            | ModifierKind::Feared
            | ModifierKind::Burning { .. }
            | ModifierKind::Dismembered { .. }
            | ModifierKind::MeatShield { .. }
            | ModifierKind::Shadowraze { .. }
            | ModifierKind::Rot { .. }
            | ModifierKind::Rooted
            | ModifierKind::HookFollowthrough
            | ModifierKind::Disarmed
            | ModifierKind::Broken
            | ModifierKind::SilverEdgeBreak
            | ModifierKind::LampOff
            | ModifierKind::CaptureGuard
            | ModifierKind::ShrineReady
            | ModifierKind::BackdoorProtection
            | ModifierKind::TimedLife
            | ModifierKind::Illusion
            | ModifierKind::SpellImmunity
            | ModifierKind::NeutralUpgrade { .. }
            | ModifierKind::FleshHeap { .. }
            | ModifierKind::Souls { .. }
            | ModifierKind::Feasting { .. }
            | ModifierKind::FeastLinger { .. }
            | ModifierKind::RuneHaste
            | ModifierKind::RuneArcane
            | ModifierKind::RuneRegeneration { .. }
            | ModifierKind::RuneShield { .. }
            | ModifierKind::BottleRegeneration { .. }
            | ModifierKind::Barrier { .. }
            | ModifierKind::Counter { .. }
            | ModifierKind::KrakenShell { .. }
            | ModifierKind::RavageStun { .. }
            | ModifierKind::DeadInTheWater { .. }
            | ModifierKind::TwinGateActive
            | ModifierKind::EarthSpikeStun { .. }
            | ModifierKind::FingerOfDeathDelay { .. }
            | ModifierKind::FingerOfDeathGrace
            | ModifierKind::SonicWaveDamage { .. }
            | ModifierKind::SonicWaveKnockback { .. }
            | ModifierKind::Succubus
            | ModifierKind::VoodooRestorationAura { .. }
            | ModifierKind::VoodooRestorationHeal { .. }
            | ModifierKind::Maledict { .. }
            | ModifierKind::GrisGrisCounter { .. }
            | ModifierKind::Taunted { .. }
            | ModifierKind::CounterHelix { .. }
            | ModifierKind::OneManArmy { .. }
            | ModifierKind::HeartstopperAura { .. }
            | ModifierKind::ReapersScythe { .. }
            | ModifierKind::SadistStack { .. }
            | ModifierKind::Exorcism { .. }
            | ModifierKind::RikiInnateBackstab
            | ModifierKind::EarthshockHop { .. }
            | ModifierKind::GlaivesTransfer { .. }
            | ModifierKind::PackHunterMark { .. } => {}
            ModifierKind::InfestHost {
                bonus_hp,
                bonus_ms_pct,
                ..
            } => {
                if bonus_hp > 0 {
                    now.max_hp += Fixed::from_int(i32::from(bonus_hp));
                }
                if bonus_ms_pct > 0 {
                    sums.pace.pct_bp += i32::from(bonus_ms_pct) * 100;
                }
            }
        }
    }
}

fn item_buff_outranked(
    held: &Modifier,
    on_it: Option<&Modifiers>,
    spell_immune: bool,
    modifiers: &Table<Modifiers>,
) -> bool {
    let rank = |modifier: &Modifier| {
        let template = bota_core::item_modifier(modifier.kind)?;
        let family = template.buff_family?;
        let ModifierKind::ItemBuff { item, index, .. } = modifier.kind else {
            return None;
        };
        Some((family, (template.priority, modifier.source, item.0, index)))
    };
    let Some(template) = bota_core::item_modifier(held.kind) else {
        return false;
    };
    let ours = rank(held);
    on_it.is_some_and(|on_it| {
        on_it.active().any(|other| {
            !disabled_in(modifiers, other)
                && super::support::item_works(other.kind, spell_immune)
                && (template.superseded_by.contains(&other.kind.effect_id())
                    || bota_core::item_modifier(other.kind)
                        .is_some_and(|ot| ot.supersedes.contains(&held.kind.effect_id()))
                    || ours.zip(rank(other)).is_some_and(
                        |((our_family, ours), (their_family, theirs))| {
                            our_family == their_family && theirs > ours
                        },
                    ))
        })
    })
}

/// What a spell's buff is worth at a level: everything of it but what it
/// does to regeneration, which [`bota_core::regen`] reads.
fn add_buff(now: &mut Stats, sums: &mut Sums, buff: &Buff, level: u8, wearer: Wearer) {
    let of = |stat| buff.get(stat, level);
    sums.pace.change(of(Stat::MovePct));
    now.attack_speed += Fixed::from_int(of(Stat::AttackSpeed));
    now.move_speed += Fixed::from_int(of(Stat::MoveFlat));
    let restoration_cut = of(Stat::RestorationCutPct).clamp(0, 100);
    if restoration_cut != 0 {
        sums.restoration_factor_bp = scale_restoration(
            sums.restoration_factor_bp,
            -(restoration_cut * rules::NOMINAL_BP / 100),
        );
    }
    let restoration_amp = of(Stat::RestorationAmpPct);
    if restoration_amp != 0 {
        sums.restoration_factor_bp = scale_restoration(
            sums.restoration_factor_bp,
            restoration_amp * rules::NOMINAL_BP / 100,
        );
    }
    now.armor += kept(wearer.illusion, Fixed::from_int(of(Stat::Armor)));
    now.armor += kept(
        wearer.illusion,
        wearer.base_armor * Fixed::from_ratio(of(Stat::BaseArmorPct), 100),
    );
    let resist = kept(
        wearer.illusion,
        of(if wearer.hero {
            Stat::MagicResistPct
        } else {
            Stat::MagicResistCreepPct
        }),
    );
    if resist != 0 {
        let resist_bp =
            (resist * rules::NOMINAL_BP / 100).clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
        now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, resist_bp);
    }
    sums.damage_pct += kept(wearer.illusion, of(Stat::DamagePct));
    sums.bonus_damage += kept(wearer.illusion, of(Stat::Damage));
    let outgoing = of(Stat::OutgoingPct) * rules::NOMINAL_BP / 100;
    now.physical_amp_bp += outgoing;
    now.magic_amp_bp += outgoing;
    now.pure_amp_bp += outgoing;
    now.lifesteal_pct += of(Stat::LifestealPct);
    now.spell_lifesteal_pct += of(Stat::SpellLifestealPct);
    if of(Stat::MaxHpPct) != 0 {
        now.max_hp = scaled(now.max_hp, 100 + of(Stat::MaxHpPct));
    }
    now.magic_taken_pct += of(Stat::MagicTakenPct);
    now.spell_amp_taken_pct += of(Stat::SpellAmpTakenPct);
    now.damage_return_pct += of(Stat::DamageReturnPct);
    if of(Stat::TrueStrikeTaken) != 0 {
        now.true_strike_taken = true;
    }
    now.attack_proc_hero_magic += of(Stat::AttackProcHeroMagic);
    now.attack_proc_creep_magic += of(Stat::AttackProcCreepMagic);
    now.damage_taken_bp =
        (i64::from(now.damage_taken_bp) * i64::from(100 + of(Stat::IncomingDamagePct)) / 100)
            .clamp(0, i32::MAX.into()) as i32;
    let cdr = of(Stat::CooldownPct);
    if cdr != 0 {
        let cut_bp = (cdr * rules::NOMINAL_BP / 100).clamp(-rules::NOMINAL_BP, rules::NOMINAL_BP);
        now.cooldown_rate_bp = cut_rate(now.cooldown_rate_bp, cut_bp);
    }
    let accuracy = u8::try_from(of(Stat::AccuracyPct).clamp(0, 100)).unwrap_or(0);
    now.accuracy = now.accuracy.or(Odds::percent(accuracy));
    let evasion = u8::try_from(of(Stat::EvasionPct).clamp(0, 100)).unwrap_or(0);
    now.evasion = now.evasion.or(Odds::percent(evasion));
    now.cast_range_bonus = now
        .cast_range_bonus
        .saturating_add(of(Stat::CastRangeBonus));
    now.debuff_amp_pct = now.debuff_amp_pct.saturating_add(of(Stat::DebuffAmpPct));
    now.spell_amp_pct = now.spell_amp_pct.saturating_add(of(Stat::SpellAmpPct));
    now.attack_range += Fixed::from_int(of(Stat::AttackRange));
    now.vision += Fixed::from_int(of(Stat::Vision));
}

fn apply_wave_modifiers<'a>(
    now: &mut Stats,
    working: impl Iterator<Item = &'a Modifier>,
    entity: Entity,
    abilities: &Table<AbilityBook>,
    teams: &Table<bota_proto::Team>,
) {
    let mut asleep = false;
    for held in working {
        match held.kind.effect_id() {
            EffectId::SONG_OF_THE_SIREN => asleep = true,
            EffectId::NAGA_EELSKIN => {
                let milli_pct = held.cached_radius.unwrap_or(0).clamp(0, 100_000) as u32;
                now.evasion = now
                    .evasion
                    .or(Odds::parts(milli_pct * (Odds::WHOLE / 100_000)));
            }
            EffectId::INK_TRAIL_DEBUFF => {
                if let Some(&side) = held.source.and_then(|source| teams.get(source)) {
                    now.pack_hunter_reveal.add(side);
                }
            }
            EffectId::DARK_UNITY => {
                if let ModifierKind::StatMod { delta, .. } = held.kind {
                    now.damage = (i64::from(now.damage)
                        * i64::from(100 + delta.outgoing_damage_pct)
                        / 100) as i32;
                }
            }
            EffectId::PACK_HUNTER_MARKED => {
                if let ModifierKind::PackHunterMark { side, .. } = held.kind {
                    now.pack_hunter_reveal.add(side);
                }
            }
            EffectId::LYCAN_WOLF => {
                if let Some(source) = held.source {
                    now.attack_time = lycan_talented_bat(now.attack_time, abilities.get(source));
                }
            }
            _ => {}
        }
    }
    if abilities.get(entity).is_some_and(|book| {
        book.slots
            .iter()
            .any(|slot| slot.id == bota_proto::AbilityId::SUMMON_WOLVES)
    }) {
        now.attack_time = lycan_talented_bat(now.attack_time, abilities.get(entity));
    }
    now.song_sleep_only = asleep && !now.invulnerable && !now.out_of_world;
    now.invulnerable |= asleep;
}

fn lycan_talented_bat(bat: u32, abilities: Option<&AbilityBook>) -> u32 {
    if abilities.is_some_and(|book| book.has_talent_key("special_bonus_unique_lycan_2")) {
        bat * 75 / 100
    } else {
        bat
    }
}

fn add_stat_delta(
    now: &mut Stats,
    sums: &mut Sums,
    delta: bota_core::StatDelta,
    flags: bota_core::ModFlags,
    wearer: Wearer,
) {
    if delta.move_speed != 0 {
        now.move_speed += Fixed::from_int(i32::from(delta.move_speed));
    }
    if delta.move_speed_pct != 0 {
        sums.pace.change(i32::from(delta.move_speed_pct));
    }
    if delta.attack_speed != 0 {
        now.attack_speed += Fixed::from_int(i32::from(delta.attack_speed));
    }
    if delta.damage != 0 {
        sums.bonus_damage += kept(wearer.illusion, i32::from(delta.damage));
    }
    if delta.damage_pct != 0 {
        sums.damage_pct += kept(wearer.illusion, i32::from(delta.damage_pct));
    }
    if delta.armor_tenths != 0 {
        now.armor += kept(
            wearer.illusion,
            Fixed::from_ratio(i32::from(delta.armor_tenths), 10),
        );
    }
    if delta.magic_resist_pct > 0 {
        let pct = kept(wearer.illusion, i32::from(delta.magic_resist_pct));
        if pct != 0 {
            let resist_bp = (pct * rules::NOMINAL_BP / 100)
                .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
            now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, resist_bp);
        }
    } else if delta.magic_resist_pct < 0 {
        let_more_magic_through(now, -i32::from(delta.magic_resist_pct));
    }
    if delta.spell_amp_pct != 0 {
        now.spell_amp_pct = now
            .spell_amp_pct
            .saturating_add(i32::from(delta.spell_amp_pct));
    }
    if delta.evasion_pct > 0 {
        let ev = u8::try_from(delta.evasion_pct.clamp(0, 100)).unwrap_or(0);
        now.evasion = now.evasion.or(Odds::percent(ev));
    } else if delta.evasion_pct < 0 {
        let blind = u8::try_from((-i32::from(delta.evasion_pct)).clamp(0, 100)).unwrap_or(0);
        now.blind = now.blind.or(Odds::percent(blind));
    }
    if delta.attack_range != 0 {
        now.attack_range += Fixed::from_int(i32::from(delta.attack_range));
    }
    if delta.cast_range != 0 {
        now.cast_range_bonus = now
            .cast_range_bonus
            .saturating_add(i32::from(delta.cast_range));
    }
    let incoming_bp = i32::from(delta.incoming_damage_pct) * 100 + delta.incoming_damage_bp;
    if incoming_bp != 0 {
        now.damage_taken_bp = (i64::from(now.damage_taken_bp)
            * i64::from(rules::NOMINAL_BP + incoming_bp)
            / i64::from(rules::NOMINAL_BP))
        .clamp(0, i32::MAX.into()) as i32;
    }
    sums.outgoing_attack_pct += i32::from(delta.outgoing_damage_pct);
    if delta.heal_amp_pct != 0 {
        sums.restoration_factor_bp = scale_restoration(
            sums.restoration_factor_bp,
            i32::from(delta.heal_amp_pct) * rules::NOMINAL_BP / 100,
        );
    }
    if flags.has(bota_core::ModFlags::TREE_WALKING) {
        now.tree_walking = true;
    }
    if flags.has(bota_core::ModFlags::PHASED) {
        now.phased = true;
    }
    if flags.has(bota_core::ModFlags::INVULNERABLE) {
        now.invulnerable = true;
    }
    if flags.has(bota_core::ModFlags::ETHEREAL) {
        sums.ethereal_pct = Some(sums.ethereal_pct.map_or(40, |had| had.max(40)));
    }
    if flags.has(bota_core::ModFlags::INVISIBLE) {
        now.hides = true;
    }
    if flags.has(bota_core::ModFlags::TRUE_SIGHT_IMMUNE) {
        now.true_sight_immune = true;
    }
    if flags.has(bota_core::ModFlags::TRUE_STRIKE) {
        now.accuracy = now.accuracy.or(Odds::percent(100));
    }
    if flags.has(bota_core::ModFlags::FLYING) {
        now.flies = true;
    }
    if flags.has(bota_core::ModFlags::FREE_PATHING) {
        now.unobstructed_movement = true;
        now.tree_walking = true;
        now.phased = true;
    }
    if flags.has(bota_core::ModFlags::OUT_OF_WORLD) {
        now.out_of_world = true;
        now.invulnerable = true;
        if !flags.has(bota_core::ModFlags::VISIBLE_OUT_OF_WORLD) {
            now.hides = true;
            now.true_sight_immune = true;
        }
        now.phased = true;
    }
}

/// Folds everything applied to a unit into a freshly raised stat block.
///
/// Every family is summed as a delta first and written once, so several
/// sources never compound. Resistances are added in their own units and
/// scales as deltas of the nominal.
fn fold_applied(now: &mut Stats, applied: &AppliedModifiers) -> i32 {
    let nominal = rules::NOMINAL_BP;
    let mut sums = [0i32; 10];
    for held in applied.iter() {
        let spec = held.spec;
        let deltas = [
            spec.magic_resist,
            spec.status_resist,
            spec.physical_damage - nominal,
            spec.magic_damage - nominal,
            spec.pure_damage - nominal,
            spec.cooldown_rate - nominal,
            spec.mana_cost_rate - nominal,
            spec.move_speed - nominal,
            spec.max_hp - nominal,
            spec.max_mana - nominal,
        ];
        for (sum, delta) in sums.iter_mut().zip(deltas) {
            *sum = sum.saturating_add(delta);
        }
    }
    let [
        magic_resist,
        status_resist,
        physical,
        magical,
        pure,
        cooldown,
        mana_cost,
        move_speed,
        max_hp,
        max_mana,
    ] = sums;
    let add = |value: i32, delta: i32, least: i32, most: i32| {
        value.saturating_add(delta).clamp(least, most)
    };
    let most = MAX_COMBINED_MODIFIER_SCALE;
    // Held to its bounds once intelligence is in (`from_attributes`): what
    // is applied adds to the base resistance the attribute adds to.
    now.magic_resist_bp = now.magic_resist_bp.saturating_add(magic_resist);
    now.status_resist_bp = add(now.status_resist_bp, status_resist, -nominal, nominal - 1);
    now.physical_amp_bp = add(now.physical_amp_bp, physical, 0, most);
    now.magic_amp_bp = add(now.magic_amp_bp, magical, 0, most);
    now.pure_amp_bp = add(now.pure_amp_bp, pure, 0, most);
    now.cooldown_rate_bp = add(now.cooldown_rate_bp, cooldown, 1, most);
    now.mana_cost_rate_bp = add(now.mana_cost_rate_bp, mana_cost, 1, most);
    let attack_speed = applied
        .iter()
        .fold(0i32, |sum, held| sum.saturating_add(held.spec.attack_speed));
    now.attack_speed += Fixed::from_int(attack_speed);
    let pace_scale = combined_scale(move_speed);
    now.move_speed = scaled_bp(now.move_speed, pace_scale);
    now.max_hp = scaled_bp(now.max_hp, combined_scale(max_hp));
    now.max_mana = scaled_bp(now.max_mana, combined_scale(max_mana));
    pace_scale
}

/// What several additive scale deltas come to, kept inside the bounds one
/// source may carry.
fn combined_scale(total_delta: i32) -> i32 {
    rules::NOMINAL_BP
        .saturating_add(total_delta)
        .clamp(ModifierSpec::MIN_SCALE, ModifierSpec::MAX_SCALE)
}

/// Folds a restoration amplification (`mod_bp > 0`) or reduction (`mod_bp < 0`)
/// multiplicatively onto `factor_bp` in fixed-point basis points, clamped `>= 0`.
pub(super) fn scale_restoration(factor_bp: i32, mod_bp: i32) -> i32 {
    let mult = i64::from(rules::NOMINAL_BP)
        .saturating_add(i64::from(mod_bp))
        .max(0);
    (i64::from(factor_bp) * mult / i64::from(rules::NOMINAL_BP)).clamp(0, i64::from(i32::MAX))
        as i32
}

/// A value at a basis-point scale, where [`rules::NOMINAL_BP`] leaves it as
/// it is.
pub(super) fn scaled_bp(value: Fixed, bp: i32) -> Fixed {
    let raw = i64::from(value.raw) * i64::from(bp) / i64::from(rules::NOMINAL_BP);
    Fixed {
        raw: raw.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }
}

fn attribute_scales(book: Option<&AbilityBook>, broken: bool, illusion: bool) -> (i32, i32) {
    if !broken
        && !illusion
        && book.is_some_and(|book| {
            book.slots
                .iter()
                .any(|s| s.id == bota_proto::AbilityId::INTRINSIC_EDGE && s.level > 0)
        })
    {
        let data = &bota_core::heroes::void_spirit::data::VOID_SPIRIT_INTRINSIC_EDGE;
        (
            100 + data.value("secondary_stat_bonus_pct").first().int(),
            100 + data.value("damage_stat_bonus_pct").first().int(),
        )
    } else {
        (100, 100)
    }
}

/// What the three attributes are worth, added to whatever already stands.
///
/// Read after everything that adds attributes and before anything that reads
/// what they pay for.
fn from_attributes(now: &mut Stats, secondary_pct: i32, damage_pct: i32) {
    let has = now.attributes;
    now.max_hp += Fixed::from_int(bota_core::strength_health(has.strength));
    now.max_mana += Fixed::from_int(bota_core::intelligence_mana(has.intelligence));
    // Into the base resistance, which what multiplies resistance reads; the
    // base with what is applied to it is held between none and all.
    now.magic_resist_bp = now
        .magic_resist_bp
        .saturating_add(intelligence_magic_resist_bp(has))
        .clamp(0, rules::NOMINAL_BP);
    now.armor += agility_armor(has);
    now.attack_speed += scaled(agility_attack_speed(has), secondary_pct);
    now.damage += scaled_primary_damage(has, now.primary, damage_pct);
}

/// The plain form of a kind raised by `levels` levels and `steps` upgrades,
/// seeing by night or by day.
fn raised(kind: &UnitDef, levels: i32, steps: i32, night: bool) -> Stats {
    let gained = |g: &Growth, per: &Growth| Growth {
        attributes: g.attributes.scaled(Fixed::from_int(levels))
            + per.attributes.scaled(Fixed::from_int(steps)),
        hp: g.hp * levels + per.hp * steps,
        mana: g.mana * levels + per.mana * steps,
        damage: g.damage * levels + per.damage * steps,
        armor_halves: g.armor_halves * levels + per.armor_halves * steps,
        attack_speed: g.attack_speed * levels + per.attack_speed * steps,
        gold_halves: g.gold_halves * levels + per.gold_halves * steps,
        gold_alternates: g.gold_alternates || per.gold_alternates,
        xp: g.xp * levels + per.xp * steps,
        move_speed: g.move_speed * levels + per.move_speed * steps,
        team_gold: g.team_gold * levels + per.team_gold * steps,
    };
    let up = gained(&kind.per_level, &kind.per_upgrade);
    Stats {
        attributes: kind.attributes + up.attributes,
        primary: kind.primary,
        max_hp: Fixed::from_int(kind.max_hp + up.hp),
        max_mana: Fixed::from_int(kind.max_mana + up.mana),
        hp_regen: Fixed::ZERO,
        hp_regen_redirect: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        damage: kind.damage + up.damage,
        damage_spread: kind.damage_spread,
        base_attack_damage: 0,
        base_attack_spread: 0,
        damage_to_creeps: 0,
        attack_range: Fixed::from_int(kind.attack_range),
        chilling_touch_range: Fixed::ZERO,
        acquisition: Fixed::from_int(kind.acquisition),
        attack_time: kind.attack_time,
        attack_speed: Fixed::from_int(kind.attack_speed + up.attack_speed),
        attack_point: kind.attack_point,
        attack_backswing: kind.attack_backswing,
        projectile_speed: kind.projectile_speed.map(Fixed::from_int),
        armor: Fixed::from_ratio(kind.armor * 2 + up.armor_halves, 2),
        base_armor: Fixed::from_ratio(kind.armor * 2 + up.armor_halves, 2),
        min_armor: kind.min_armor.map(Fixed::from_int),
        glacier_high_ground: false,
        magic_resist_bp: kind.magic_resist_pct * 100,
        status_resist_bp: 0,
        debuff_amp_pct: 0,
        physical_amp_bp: rules::NOMINAL_BP,
        magic_amp_bp: rules::NOMINAL_BP,
        pure_amp_bp: rules::NOMINAL_BP,
        illusion_spell_amp_bp: None,
        cooldown_rate_bp: rules::NOMINAL_BP,
        mana_cost_rate_bp: rules::NOMINAL_BP,
        mana_loss_rate_bp: rules::NOMINAL_BP,
        evasion: Odds::NEVER,
        blind: Odds::NEVER,
        lifesteal_pct: 0,
        attack_heal: 0,
        roll_count: 1,
        spell_lifesteal_pct: 0,
        spell_amp_pct: 0,
        spell_amp_bonus_bp: 0,
        spell_amp_debuff_bp: 0,
        cast_speed_pct: 0,
        magic_taken_pct: 0,
        spell_amp_taken_pct: 0,
        damage_return_pct: 0,
        true_strike_taken: false,
        attack_proc_hero_magic: 0,
        attack_proc_creep_magic: 0,
        temp_mana: 0,
        damage_taken_bp: rules::NOMINAL_BP,
        restoration_bp: rules::NOMINAL_BP,
        outgoing_heal_bp: rules::NOMINAL_BP,
        outgoing_ally_heal_amp_bp: 0,
        restoration_redirect_bp: 0,
        illusion_attack_taken_bp: rules::NOMINAL_BP,
        slow_resist_bp: 0,
        accuracy: Odds::NEVER,
        move_speed: Fixed::from_int(kind.move_speed + up.move_speed),
        turn_rate: kind.turn_rate,
        vision: Fixed::from_int(if night {
            kind.night_vision
        } else {
            kind.day_vision
        }),
        true_sight: Fixed::from_int(kind.true_sight),
        hides: kind.hides,
        true_sight_immune: false,
        pit_blind: kind.pit_blind,
        neutral_ward_target: kind.neutral_ward_target,
        flies: kind.flies,
        unobstructed_movement: false,
        tree_walking: kind.tree_walking,
        forced_move_immune: kind.forced_move_immune,
        phased: false,
        out_of_world: false,
        disrupted: false,
        cyclone: false,
        invulnerable: kind.invulnerable,
        song_sleep_only: false,
        pack_hunter_reveal: crate::game::Visibility::NONE,
        spell_immune: kind.spell_immune,
        aoe_bonus: 0,
        aoe_pct: 0,
        bonus_gpm: 0,
        bonus_potency_pct: 0,
        attack_magic_damage: 0,
        knockback_resist_bp: 0,
        cast_range_bonus: 0,
        damage_block: None,
        damage_blocks: [None; bota_core::MAX_DAMAGE_BLOCKS],
        ethereal: false,
        hit_count: kind.hit_count,
        glyph: false,
        vision_grant: None,
    }
}

/// What a pool holds once its maximum has moved.
///
/// The filled fraction is kept, worked out wide in raw units: a pool times a
/// pool is past what a [`Fixed`] holds. The result stays within
/// `Fixed::EPSILON..=now` when anything was held, and within `0..=now`
/// otherwise.
fn follow(held: Fixed, was: Fixed, now: Fixed) -> Fixed {
    if now <= Fixed::ZERO {
        return Fixed::ZERO;
    }
    if held <= Fixed::ZERO || was <= Fixed::ZERO {
        return held.clamp(Fixed::ZERO, now);
    }
    let kept = i64::from(held.raw) * i64::from(now.raw) / i64::from(was.raw);
    Fixed {
        raw: kept.clamp(i64::from(Fixed::EPSILON.raw), i64::from(now.raw)) as i32,
    }
}

/// Lets `pct` percent more of magic damage through a unit's resistance, down to the least
/// resistance there is.
fn let_more_magic_through(now: &mut Stats, pct: i32) {
    let reduction_bp =
        (-pct * rules::NOMINAL_BP / 100).clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
    now.magic_resist_bp = bota_core::resist_both(now.magic_resist_bp, reduction_bp)
        .clamp(rules::MIN_MAGIC_RESIST_BP, rules::NOMINAL_BP);
}

/// Movement speed as Dota works it out: the flat pace (the unit's own, its
/// boots and what else adds whole units) times one plus every percent change
/// summed, held within [`rules::MIN_MOVE_SPEED`] and
/// [`rules::MAX_MOVE_SPEED`], both at the pace scale applied to the unit
/// (nominal unless its world's paces are scaled); a unit whose pace is
/// `unbounded` (Dota's courier) keeps only the lower limit. A unit with no
/// pace of its own (a building, a ward) stays still.
fn paced(
    flat: Fixed,
    pct: i32,
    scale_bp: i32,
    unbounded: bool,
    slow_resist_bp: i32,
    max_move_speed: i32,
) -> Fixed {
    if flat <= Fixed::ZERO {
        return flat;
    }
    let limit = |speed: i32| scaled_bp(Fixed::from_int(speed), scale_bp);
    let minimum = scaled_bp(
        limit(rules::MIN_MOVE_SPEED),
        rules::NOMINAL_BP + slow_resist_bp,
    );
    let pace = scaled_bp(flat, (rules::NOMINAL_BP + pct).max(0)).max(minimum);
    if unbounded {
        pace
    } else {
        pace.min(limit(max_move_speed))
    }
}

/// A speed taken to a percent of itself, worked out in `i64` and clamped
/// to what a [`Fixed`] holds.
fn scaled(speed: Fixed, pct: i32) -> Fixed {
    let raw = i64::from(speed.raw) * i64::from(pct) / 100;
    Fixed {
        raw: raw.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }
}

/// Each resistance source acts on what previous sources left, independently of duration.
/// Supports negative resistance sources (e.g. Ceremonial Robe `-10%` Status Resistance).
fn resistance_keep<'a>(working: impl Iterator<Item = &'a Modifier>, stat: Stat) -> i32 {
    let mut values = [0i16; rules::MAX_EFFECTS_PER_UNIT];
    let mut count = 0;
    for held in working.take(rules::MAX_EFFECTS_PER_UNIT) {
        let pct = match held.kind {
            ModifierKind::Spell { .. }
            | ModifierKind::ItemBuff { .. }
            | ModifierKind::StatBuff { .. } => held
                .kind
                .stat_buff()
                .map_or(0, |(buff, level)| buff.get(stat, level)),
            ModifierKind::StatMod {
                effect: EffectId::LARGO_DOUBLE_TIME_SLOWRES,
                ..
            } if stat == Stat::SlowResistPct => {
                bota_core::heroes::largo::data::LARGO_SONG_DOUBLE_TIME
                    .value("slow_resistance")
                    .at(held.cached_radius.unwrap_or(0).clamp(0, 2) as usize)
                    .int()
            }
            ModifierKind::Journey { ability, .. } if stat == Stat::SlowResistPct => {
                bota_core::migration_of(ability).map_or(0, |p| p.slow_resist_pct)
            }
            ModifierKind::StatMod { delta, .. } | ModifierKind::Periodic { delta, .. }
                if stat == Stat::StatusResistPct =>
            {
                i32::from(delta.status_resist_pct)
            }
            ModifierKind::Stacks {
                effect: EffectId::OVERPOWER,
                stacks,
                ..
            } if stat == Stat::SlowResistPct && stacks > 0 => {
                bota_core::heroes::ursa::data::URSA_OVERPOWER
                    .value("slow_resist")
                    .first()
                    .int()
            }
            ModifierKind::Stacks {
                stacks, per_stack, ..
            } if stat == Stat::StatusResistPct => {
                i32::from(per_stack.scaled(stacks).status_resist_pct)
            }
            _ => 0,
        }
        .clamp(-100, 100) as i16;
        if pct != 0 {
            values[count] = pct;
            count += 1;
        }
    }
    values[..count].sort_unstable();
    let scale = 1u128 << 64;
    let keep = values[..count].iter().fold(scale, |keep, &pct| {
        keep * u128::from((100i32 - i32::from(pct)).max(0) as u32) / 100
    });
    ((keep * rules::NOMINAL_BP as u128 + scale / 2) / scale) as i32
}

fn tailwind_speed_cap<'a>(
    mut modifiers: impl Iterator<Item = &'a Modifier>,
    book: Option<&AbilityBook>,
) -> i32 {
    if !modifiers.any(|m| m.kind.effect_id() == EffectId::TAILWIND) {
        return rules::MAX_MOVE_SPEED;
    }
    bota_core::heroes::windrunner::data::WINDRUNNER_TAILWIND
        .value("max_movespeed")
        .talented(0, |key| {
            book.is_some_and(|book| {
                (0..TalentSlot::COUNT).any(|idx| {
                    let slot = TalentSlot(idx);
                    book.talents.has(slot) && book.talent_key(slot) == Some(key)
                })
            })
        })
        .int()
}

fn super_bloom_value(key: &str) -> i32 {
    bota_core::heroes::treant::data::TREANT_OVERGROWTH
        .value(key)
        .talented(0, |bonus| bonus == "special_bonus_scepter")
        .int()
}

fn napalm_turn_slow(held: &Modifier, abilities: &Table<AbilityBook>) -> i32 {
    let level = held
        .source
        .and_then(|unit| abilities.get(unit))
        .and_then(|book| {
            book.slots
                .iter()
                .find(|slot| slot.id == bota_proto::AbilityId::STICKY_NAPALM)
        })
        .map_or(0, |slot| usize::from(slot.level.saturating_sub(1)));
    bota_core::heroes::batrider::data::BATRIDER_STICKY_NAPALM
        .value("turn_rate_pct")
        .talented(level, |_| false)
        .int()
}

fn apply_armaments_floor(now: &mut Stats, floor: i32, dealt_bp: i32) {
    if dealt_bp > 0 {
        let minimum = (i64::from(floor) * i64::from(rules::NOMINAL_BP) + i64::from(dealt_bp) - 1)
            / i64::from(dealt_bp);
        let previous_max = now.damage.saturating_add(now.damage_spread);
        now.damage = now.damage.max(minimum as i32);
        now.damage_spread = previous_max.saturating_sub(now.damage).max(0);
    }
}

fn apply_shrink_ray_to_pool<'a>(now: &mut Stats, working: impl Iterator<Item = &'a Modifier>) {
    let stacks: i32 = working
        .filter_map(|held| match held.kind {
            ModifierKind::Stacks {
                effect: EffectId::TINKER_SHRINK_RAY,
                stacks,
                ..
            } => Some(i32::from(stacks)),
            _ => None,
        })
        .sum();
    if stacks > 0 {
        let per_stack = bota_core::heroes::tinker::data::TINKER_LASER
            .value("scepter_reduction_pct")
            .talented(0, |key| key == "special_bonus_scepter")
            .int();
        now.max_hp = scaled(now.max_hp, 100 - (stacks * per_stack).clamp(0, 99)).max(Fixed::ONE);
    }
}

fn apply_warp_flare_range_cut<'a>(
    now: &mut Stats,
    mut working: impl Iterator<Item = &'a Modifier>,
) {
    if working.any(|h| h.kind.effect_id() == EffectId::TINKER_WARP_GRENADE) {
        let red = bota_core::heroes::tinker::data::TINKER_WARP_GRENADE
            .value("range_reduction")
            .first()
            .int()
            .clamp(0, 100);
        now.attack_range = Fixed {
            raw: (i64::from(now.attack_range.raw) * i64::from(100 - red) / 100) as i32,
        };
    }
}

fn mad_mana_regen(wearer: &Wearer, book: Option<&AbilityBook>, max_mana: Fixed) -> Fixed {
    if wearer.broken
        || wearer.illusion
        || !book.is_some_and(|book| {
            book.slots.iter().any(|slot| {
                slot.id == bota_proto::AbilityId::MUTUALLY_ASSURED_DESTRUCTION && slot.level > 0
            })
        })
    {
        return Fixed::ZERO;
    }
    let value = bota_core::heroes::techies::data::TECHIES_MUTUALLY_ASSURED_DESTRUCTION
        .value("bonus_mana_as_mana_regen");
    let mut pct_milli = value.first().0;
    for &(_, bonus) in value.bonuses {
        if let bota_core::Bonus::HeroLevels { add, every } = bonus
            && every > 0
        {
            pct_milli += add.0 * i32::from(wearer.hero_level / every);
        }
    }
    Fixed {
        raw: (i64::from(max_mana.raw) * i64::from(pct_milli)
            / (100_000 * i64::from(rules::TICKS_PER_SECOND)))
        .max(0) as i32,
    }
}
