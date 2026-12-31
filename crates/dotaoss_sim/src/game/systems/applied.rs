//! Applied stat changes: their countdown and the rates they leave.

use dotaoss_core::{
    AbilityValue, BonusRef, BonusSet, Dec, DeltaModifier, EffectStat, Laying, Lv, ModFlags,
    ModifierKind, ability_cooldown, ability_cooldown_ranks, ability_data, ability_def,
    ability_mana_cost, edda_value, item_def, rules,
};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, ItemId, TalentSlot};

use crate::game::{Entity, MAX_COMBINED_MODIFIER_SCALE, Stats, World};
use dotaoss_core::heroes::bristleback::data::BRISTLEBACK_BRISTLEBACK_V as BRISTLEBACK_V;
use dotaoss_core::heroes::dark_seer::data::DARK_SEER_WALL_OF_REPLICA_V as WALL_OF_REPLICA_V;
use dotaoss_core::heroes::largo::data::LARGO_CROAK_OF_GENIUS_V;
use dotaoss_core::heroes::marci::data::MARCI_UNLEASH_V;
use dotaoss_core::heroes::monkey_king::data::{
    MONKEY_KING_MISCHIEF_V, MONKEY_KING_WUKONGS_COMMAND_V,
};
use dotaoss_core::heroes::obsidian_destroyer::data::OBSIDIAN_DESTROYER_ARCANE_ORB_V;
use dotaoss_core::heroes::ogre_magi::data::OGRE_MAGI_UNREFINED_FIREBLAST_V as UNREFINED_V;
use dotaoss_core::heroes::primal_beast::data::PRIMAL_BEAST_PULVERIZE_V as PULVERIZE_V;
use dotaoss_core::heroes::puck::data::PUCK_PHASE_SHIFT_V;
use dotaoss_core::heroes::shadow_shaman::data::SHADOW_SHAMAN_SHACKLES_V as SHACKLES_V;
use dotaoss_core::heroes::spectre::data::SPECTRE_DISPERSION_V;
use dotaoss_core::heroes::storm_spirit::data::STORM_SPIRIT_OVERLOAD_V;
use dotaoss_core::heroes::treant::data::TREANT_NATURES_GUISE_V;
use dotaoss_core::heroes::visage::data::{
    VISAGE_GRAVEKEEPERS_CLOAK_V, VISAGE_SILENT_AS_THE_GRAVE_V,
};
use dotaoss_core::heroes::winter_wyvern::data::WINTER_WYVERN_COLD_EMBRACE_V;

impl World {
    /// Runs every applied stat change one tick down and drops what has run
    /// out.
    pub fn tick_applied(&mut self) {
        if self.applied.is_empty() {
            return;
        }
        for entity in self.entities.iter() {
            let drop_row = self.applied.get_mut(entity).is_some_and(|applied| {
                applied.retain(|held| !held.tick());
                applied.is_empty()
            });
            if drop_row {
                self.applied.remove(entity);
            }
        }
    }

    /// A bounty after the killing unit's gold income scale.
    ///
    /// Modifier deltas add first and the composed bounty is scaled once, so
    /// the result is `base * (nominal + sum(deltas)) / nominal`.
    pub fn bounty_after(&self, killer: Option<Entity>, base: i32) -> i32 {
        let scale = killer
            .and_then(|unit| self.applied.get(unit))
            .map_or(rules::NOMINAL_BP, |applied| {
                applied.iter().fold(rules::NOMINAL_BP, |sum, held| {
                    sum.saturating_add(held.spec.gold_income - rules::NOMINAL_BP)
                })
            })
            .clamp(0, MAX_COMBINED_MODIFIER_SCALE);
        (i64::from(base) * i64::from(scale) / i64::from(rules::NOMINAL_BP))
            .clamp(0, i64::from(i32::MAX)) as i32
    }

    /// A source's outgoing damage amplification for a kind of damage, in
    /// basis points; nominal for no source, one gone from the world or one
    /// with no stats. An attack is dealt at this share, whatever it rides on.
    pub fn outgoing_damage_amp_bp(&self, source: Option<Entity>, kind: DamageKind) -> i32 {
        source
            .filter(|source| self.entities.contains(*source))
            .and_then(|source| self.stats.get(source))
            .map_or(rules::NOMINAL_BP, |stats| stats.damage_amp_bp(kind))
    }

    /// What `caster`'s spells are amplified by now, in basis points: for a heal made of a spell's
    /// damage. A blow needs none of it: it reads its dealer's amplification as it lands.
    pub fn spell_amp_bp_now(&self, caster: Entity, kind: DamageKind) -> i32 {
        self.stats
            .get(caster)
            .map_or(rules::NOMINAL_BP, |stats| stats.spell_damage_amp_bp(kind))
    }

    /// Mana one cast of an ability costs an entity, after its mana cost rate.
    pub fn ability_mana_cost(&self, entity: Entity, id: AbilityId, level: u8) -> i32 {
        let (id, level) = if id == AbilityId::TIME_LAPSE_ALLY {
            (
                AbilityId::TIME_LAPSE,
                self.carried_level(entity, AbilityId::TIME_LAPSE).max(level),
            )
        } else {
            (id, level)
        };
        if id == AbilityId::SUMMON_FAMILIARS && self.ability_auto_cast(entity, id) {
            return 0;
        }
        if id == AbilityId::VOODOO_RESTORATION && self.is_voodoo_restoration_on(entity) {
            return 0;
        }
        if id == AbilityId::CLOAK_STONE_FORM
            || (id == AbilityId::GRAVEKEEPERS_CLOAK && self.has_shard(entity))
        {
            let base = self.lv_int(entity, &VISAGE_GRAVEKEEPERS_CLOAK_V.shard_manacost, 0);
            return self.cost_after_rate(entity, base);
        }
        if id == AbilityId::UNREFINED_FIREBLAST {
            let pct = self.lv_int(entity, &UNREFINED_V.scepter_mana, 0);
            let cur = self.mana.get(entity).map_or(0, |m| m.mana.to_int().max(0));
            return self.cost_after_rate(entity, (cur * pct) / 100);
        }
        if id == AbilityId::ARCANE_ORB {
            let idx = dotaoss_core::Rank::learned(level)
                .map_or(0, dotaoss_core::Rank::index)
                .min(3);
            let pct = self
                .lv_int(
                    entity,
                    &OBSIDIAN_DESTROYER_ARCANE_ORB_V.mana_cost_percentage,
                    idx,
                )
                .clamp(0, 100);
            let cur = self.mana.get(entity).map_or(0, |m| m.mana.to_int().max(0));
            return self.cost_after_rate(entity, (cur * pct) / 100);
        }
        if id == AbilityId::PULSE_NOVA && self.is_pulse_nova_on(entity) {
            return 0;
        }
        if id == AbilityId::BRISTLEBACK {
            if !self.has_scepter(entity) {
                return 0;
            }
            let at = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
            let base = self.lv_int(entity, &BRISTLEBACK_V.activation_manacost, at);
            return self.cost_after_rate(entity, base);
        }
        if id == AbilityId::BALL_LIGHTNING {
            let idx = dotaoss_core::Rank::learned(level)
                .map_or(0, dotaoss_core::Rank::index)
                .min(2);
            return self.cost_after_rate(entity, self.ball_lightning_initial_mana(entity, idx));
        }
        if id == AbilityId::OVERLOAD && self.has_shard(entity) {
            let idx = dotaoss_core::Rank::learned(level)
                .map_or(0, dotaoss_core::Rank::index)
                .min(3);
            let cost = self.lv_int(entity, &STORM_SPIRIT_OVERLOAD_V.shard_manacost, idx);
            return self.cost_after_rate(entity, cost);
        }
        if id == AbilityId::ARCTIC_BURN
            && self.has_scepter(entity)
            && self.is_arctic_burn_active(entity)
        {
            return 0;
        }
        if id == AbilityId::DISPERSION && self.has_shard(entity) {
            let at = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
            let base = self.lv_int(entity, &SPECTRE_DISPERSION_V.activation_manacost, at);
            return self.cost_after_rate(entity, base);
        }
        if matches!(
            id,
            AbilityId::WHIRLING_AXES_RANGED | AbilityId::WHIRLING_AXES_MELEE
        ) {
            let manacost = if id == AbilityId::WHIRLING_AXES_RANGED {
                &dotaoss_core::heroes::troll_warlord::data::TROLL_WARLORD_WHIRLING_AXES_RANGED_V
                    .ability_manacost
            } else {
                &dotaoss_core::heroes::troll_warlord::data::TROLL_WARLORD_WHIRLING_AXES_MELEE_V
                    .ability_manacost
            };
            return self.cost_after_rate(
                entity,
                self.lv_int(entity, manacost, usize::from(level.saturating_sub(1))),
            );
        }
        let pool_less = self
            .stats
            .get(entity)
            .is_none_or(|stats| stats.max_mana <= Fixed::ZERO);
        if pool_less && ability_def(id).is_some_and(|def| def.free_without_mana) {
            return 0;
        }
        let level = ability_def(id).map_or(level, |def| level.min(def.max_level));
        let base = match imported(id, "AbilityManaCost") {
            Some(value) => {
                let at = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
                value
                    .talented(at, |bonus| self.has_bonus_key(entity, bonus))
                    .trunc()
            }
            None => ability_mana_cost(id, level),
        };
        let base = (base - self.largo_song_mana_reduction(entity, id, level)).max(0);
        self.cost_after_rate(entity, base)
    }

    /// Ticks one cast of an ability puts on the clock, after its cooldown
    /// rate. An imported ability whose cooldown a talent changes reads it
    /// with the entity's talents.
    pub fn ability_cooldown(&self, entity: Entity, id: AbilityId, level: u8) -> u32 {
        let (id, level) = match id {
            AbilityId::TIME_LAPSE_ALLY => (
                AbilityId::TIME_LAPSE,
                self.carried_level(entity, AbilityId::TIME_LAPSE).max(level),
            ),
            AbilityId::FRIENDLY_SHADOW => (
                AbilityId::SHADOW_WALK,
                self.carried_level(entity, AbilityId::SHADOW_WALK)
                    .max(level),
            ),
            _ => (id, level),
        };
        // These upgrades separate the recharge period from the between-charge cooldown
        // (build 6997 GetCooldown); their charge specifications carry the former.
        if matches!(
            id,
            AbilityId::POUNCE
                | AbilityId::RUPTURE
                | AbilityId::DEMONIC_PURGE
                | AbilityId::RESONANT_PULSE
        ) && let Some(spec) = dotaoss_core::ability_charges::ability_charge_spec(id)
            && self.lv_int(
                entity,
                spec.capacity,
                dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index),
            ) > 1
            && let Some(interval) = dotaoss_core::ability_charges::charged_cast_interval(id)
        {
            return self.cooldown_after_rate(entity, interval);
        }
        if id == AbilityId::ARCTIC_BURN && self.has_scepter(entity) {
            return 0;
        }
        if id == AbilityId::BERSERKERS_BLOOD {
            let value =
                &dotaoss_core::heroes::huskar::data::HUSKAR_BERSERKERS_BLOOD_V.activation_cooldown;
            return self.cooldown_after_rate(
                entity,
                self.lv_ticks(
                    entity,
                    value,
                    dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index),
                ),
            );
        }
        if id == AbilityId::GUSH && self.has_scepter(entity) {
            return self.cooldown_after_rate(entity, rules::GUSH_SCEPTER_COOLDOWN_TICKS);
        }
        if id == AbilityId::SILENT_AS_THE_GRAVE {
            let base = self.lv_ticks(entity, &VISAGE_SILENT_AS_THE_GRAVE_V.ability_cooldown, 0);
            return self.cooldown_after_rate(entity, base);
        }
        if id == AbilityId::CLOAK_STONE_FORM
            || (id == AbilityId::GRAVEKEEPERS_CLOAK && self.has_shard(entity))
        {
            let base = self.lv_ticks(entity, &VISAGE_GRAVEKEEPERS_CLOAK_V.shard_cooldown, 0);
            return self.cooldown_after_rate(entity, base);
        }
        if id == AbilityId::MISCHIEF {
            let cd = self.lv_ticks(entity, &MONKEY_KING_MISCHIEF_V.ability_cooldown, 0);
            return self.cooldown_after_rate(entity, cd);
        }
        if id == AbilityId::WUKONGS_COMMAND && self.has_scepter(entity) {
            let at = dotaoss_core::Rank::learned(level)
                .map_or(0, dotaoss_core::Rank::index)
                .min(2);
            let cd = self.lv_ticks(entity, &MONKEY_KING_WUKONGS_COMMAND_V.cooldown_scepter, at);
            if cd > 0 {
                return self.cooldown_after_rate(entity, cd);
            }
        }
        if id == AbilityId::DISPERSION && self.has_shard(entity) {
            let at = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
            let base = self.lv_ticks(entity, &SPECTRE_DISPERSION_V.activation_cooldown, at);
            return self.cooldown_after_rate(entity, base);
        }
        if id == AbilityId::NATURES_GUISE {
            let data = &TREANT_NATURES_GUISE_V;
            let duration = self.lv_ticks(entity, &data.ability_cooldown, 0);
            return self.cooldown_after_rate(entity, duration);
        }
        if id == AbilityId::BRISTLEBACK {
            if !self.has_scepter(entity) {
                return 0;
            }
            let at = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
            let base = self.lv_ticks(entity, &BRISTLEBACK_V.activation_cooldown, at);
            return self.cooldown_after_rate(entity, base);
        }
        if id == AbilityId::OVERLOAD && self.has_shard(entity) {
            let idx = dotaoss_core::Rank::learned(level)
                .map_or(0, dotaoss_core::Rank::index)
                .min(3);
            let cd = self.lv_ticks(entity, &STORM_SPIRIT_OVERLOAD_V.shard_cooldown, idx);
            return self.cooldown_after_rate(entity, cd);
        }
        let idx = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
        let mut base = match imported(id, "AbilityCooldown") {
            Some(value) => Dec(self.talented(entity, value, idx).0.max(0))
                .secs()
                .ticks(),
            None => table_cooldown(id, idx),
        };
        if id == AbilityId::MARCI_UNLEASH && self.has_scepter(entity) {
            let idx = dotaoss_core::Rank::learned(level)
                .map_or(0, dotaoss_core::Rank::index)
                .min(2);
            base = base.saturating_sub(self.lv_ticks(
                entity,
                &MARCI_UNLEASH_V.scepter_cooldown_reduction,
                idx,
            ));
        }
        let mut base = if id == AbilityId::WALL_OF_REPLICA {
            let at = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
            let cut = self.lv_ticks(entity, &WALL_OF_REPLICA_V.cooldown_reduction, at);
            base.saturating_sub(cut)
        } else {
            base
        };
        if id == AbilityId::COLD_EMBRACE {
            let cut = self.lv_ticks(
                entity,
                &WINTER_WYVERN_COLD_EMBRACE_V.shard_cooldown_reduction,
                idx,
            );
            base = base.saturating_sub(cut);
        }
        self.cooldown_after_rate(entity, base)
    }

    /// Ticks a cast of an ability runs on once its cast point is over, its
    /// channel: what the entity's talents make of an imported ability's.
    pub fn ability_duration(&self, entity: Entity, id: AbilityId, level: u8) -> u32 {
        if id == AbilityId::TRICKS_OF_THE_TRADE {
            return self.tricks_duration_ticks(entity, dotaoss_proto::Target::None);
        }
        if id == AbilityId::FREEZING_FIELD && self.has_scepter(entity) {
            return 0;
        }
        if id == AbilityId::ILLUMINATE && self.has_spirit_form(entity) {
            return 0;
        }
        if id == AbilityId::PHASE_SHIFT {
            return self.lv_ticks(
                entity,
                &PUCK_PHASE_SHIFT_V.duration,
                usize::from(level.clamp(1, 4) - 1),
            );
        }
        if id == AbilityId::SHACKLES {
            let at = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
            return self.lv_ticks(entity, &SHACKLES_V.channel_time, at);
        }
        if id == AbilityId::UPHEAVAL {
            let ch = dotaoss_core::heroes::warlock::data::WARLOCK_UPHEAVAL.channel;
            let at = dotaoss_core::Rank::learned(level)
                .map_or(0, dotaoss_core::Rank::index)
                .min(ch.len() - 1);
            return ch[at].ticks();
        }
        if id == AbilityId::PULVERIZE {
            let at = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
            return self.lv_ticks(entity, &PULVERIZE_V.channel_time, at);
        }
        if id == AbilityId::PRIMAL_SPRING {
            let ch = dotaoss_core::heroes::monkey_king::data::MONKEY_KING_PRIMAL_SPRING.channel;
            return ch[0].ticks();
        }
        if matches!(id, AbilityId::REEL_IN | AbilityId::REEL_IN_AD) {
            let ch = dotaoss_core::heroes::naga_siren::data::NAGA_SIREN_REEL_IN.channel;
            let at = dotaoss_core::Rank::learned(level)
                .map_or(0, dotaoss_core::Rank::index)
                .min(ch.len() - 1);
            return ch[at].ticks();
        }
        if let Some(value) = imported(id, "AbilityChannelTime") {
            let at = dotaoss_core::Rank::learned(level).map_or(0, dotaoss_core::Rank::index);
            return self.talented(entity, value, at).secs().ticks();
        }
        ability_def(id).map_or(0, |def| def.duration)
    }

    /// Whether `unit` holds the bonus named by `key`: `"special_bonus_scepter"`,
    /// `"special_bonus_shard"`, or a learned talent key (resolved via the unit's
    /// [`AbilityBook`](crate::game::AbilityBook) or its seat's [`HeroData::talents`](dotaoss_core::HeroData::talents)).
    pub fn has_bonus_key(&self, unit: Entity, key: &str) -> bool {
        // Invoker's orbs name their Scepter and Shard upgrades by number (`ScepterUpgradeID`): a
        // body holding one plays only the option it chose.
        if let Some(option) = dotaoss_core::upgrade_option(key, dotaoss_core::SCEPTER_BONUS) {
            return self.has_scepter(unit)
                && (option == 0
                    || self
                        .upgrade_options(unit)
                        .0
                        .is_some_and(|chosen| chosen.get() == option));
        }
        if let Some(option) = dotaoss_core::upgrade_option(key, dotaoss_core::SHARD_BONUS) {
            return self.has_shard(unit)
                && (option == 0
                    || self
                        .upgrade_options(unit)
                        .1
                        .is_some_and(|chosen| chosen.get() == option));
        }
        let Some(book) = self.abilities.get(unit) else {
            return false;
        };
        if book.has_tree() {
            book.has_talent_key(key)
        } else {
            self.seats
                .iter()
                .find(|s| s.unit == Some(unit))
                .is_some_and(|s| dotaoss_core::has_talent_key_of(s.hero, book.talents, key))
        }
    }

    /// An imported value at `level` (from zero), with the bonuses of the talents,
    /// Scepter, and Shard the entity holds.
    pub fn talented(&self, entity: Entity, value: &AbilityValue, level: usize) -> Dec {
        Dec(edda_value(value.ranks(), level, |rank| {
            i64::from(
                value
                    .talented(rank, |bonus| self.has_bonus_key(entity, bonus))
                    .0,
            )
        }) as i32)
    }

    /// Which of `grantors` `unit` holds, as bits: the talent slots it learned, and its Scepter's
    /// and Shard's effects, each looked up only when one of `grantors` asks for it. A value only
    /// talents change so never looks up an upgrade; its talents are read off the ability book,
    /// though resolving a learned talent's key for a book without a tree
    /// (`learned_talent`) still finds the unit's seat.
    pub fn bonus_set(&self, unit: Entity, grantors: &[BonusRef]) -> BonusSet {
        let wants = |wanted: fn(&BonusRef) -> bool| grantors.iter().any(wanted);
        let talents = if wants(|grantor| matches!(grantor, BonusRef::Talent { .. })) {
            self.abilities
                .get(unit)
                .map_or_else(dotaoss_proto::Talents::default, |book| book.talents)
        } else {
            dotaoss_proto::Talents::default()
        };
        let scepter = wants(|grantor| grantor.by_scepter()) && self.has_scepter(unit);
        let shard = wants(|grantor| grantor.by_shard()) && self.has_shard(unit);
        BonusSet::new(talents, scepter, shard)
    }

    /// Whether `unit`, holding `set`, holds the grantor `bonus`: what [`World::has_bonus_key`]
    /// says of the bonus's key, read from bits.
    fn holds(&self, unit: Entity, set: BonusSet, bonus: BonusRef) -> bool {
        match bonus {
            BonusRef::Scepter => set.scepter(),
            BonusRef::Shard => set.shard(),
            BonusRef::HeroLevel => false,
            BonusRef::ScepterChoice(option) => {
                set.scepter() && self.upgrade_options(unit).0 == Some(option)
            }
            BonusRef::ShardChoice(option) => {
                set.shard() && self.upgrade_options(unit).1 == Some(option)
            }
            BonusRef::Talent { slot, key } => {
                set.any_talent() && self.learned_talent(unit, slot, key)
            }
        }
    }

    /// Whether `unit` learned the talent `key`, which its ability's hero holds at `slot`: that
    /// slot first, then the other learned slots of the unit's own tree, so a tree holding the
    /// talent elsewhere (a drafted or a stolen ability's) reads as its keys say.
    fn learned_talent(&self, unit: Entity, slot: u8, key: &str) -> bool {
        let Some(book) = self.abilities.get(unit) else {
            return false;
        };
        let seat_keys = if book.has_tree() {
            None
        } else {
            let Some(seat) = self.seats.iter().find(|seat| seat.unit == Some(unit)) else {
                return false;
            };
            dotaoss_core::hero_talent_keys(seat.hero)
        };
        let key_at = |at: TalentSlot| match seat_keys {
            Some(keys) => keys.get(usize::from(at.index())).copied(),
            None => book.talent_key(at),
        };
        let learned_here = |at: TalentSlot| book.talents.has(at) && key_at(at) == Some(key);
        TalentSlot::new(slot).is_some_and(learned_here)
            || (0..TalentSlot::COUNT)
                .filter(|&at| at != slot)
                .filter_map(TalentSlot::new)
                .any(learned_here)
    }

    /// A typed value at 0-indexed `level` with every bonus `unit` holds: its learned talents,
    /// Scepter and Shard, and what its hero level adds ([`dotaoss_core::Bonus::HeroLevels`]).
    pub fn lv(&self, unit: Entity, value: &Lv, level: usize) -> Dec {
        let hero_level = self.level.get(unit).map_or(1, |held| held.0);
        let set = self.bonus_set(unit, value.bonus);
        Dec(edda_value(value.ranks(), level, |rank| {
            i64::from(
                value
                    .held_at_hero_level(rank, hero_level, |bonus| self.holds(unit, set, bonus))
                    .0,
            )
        }) as i32)
    }

    /// A typed value at 0-indexed `level` with the talents, Scepter and Shard `unit` holds, its
    /// hero level aside: [`World::talented`] without keys.
    pub fn lv_talented(&self, unit: Entity, value: &Lv, level: usize) -> Dec {
        let set = self.bonus_set(unit, value.bonus);
        Dec(edda_value(value.ranks(), level, |rank| {
            i64::from(value.held(rank, |bonus| self.holds(unit, set, bonus)).0)
        }) as i32)
    }

    /// The values of `caster`'s abilities as an effect's stat table reads them: [`World::lv`].
    pub fn caster_values(&self, caster: Entity) -> impl Fn(&Lv, usize) -> Dec + '_ {
        move |value, rank| self.lv(caster, value, rank)
    }

    /// What `effect` does to stats, laid by `caster` from its ability at `rank` (counted from
    /// zero) on another unit, with one stack.
    pub fn laid_stat(&self, effect: EffectId, caster: Entity, rank: usize) -> EffectStat {
        let values = self.caster_values(caster);
        Self::effect_stat(effect, &Laying::new(rank, &values))
    }

    /// [`World::laid_stat`] as the modifier that carries it.
    pub fn laid_mod(&self, effect: EffectId, caster: Entity, rank: usize) -> DeltaModifier {
        let delta = self.laid_stat(effect, caster, rank).delta;
        ModifierKind::stat_mod(effect, delta, ModFlags::NONE)
    }

    /// The buff `table` makes of a laying by `caster` from its ability at `rank` (counted from
    /// zero), with `stacks`.
    pub fn laid_buff(
        &self,
        table: fn(&Laying<'_>) -> dotaoss_core::Buff,
        caster: Entity,
        rank: usize,
        stacks: u16,
    ) -> dotaoss_core::Buff {
        let values = self.caster_values(caster);
        table(&Laying::new(rank, &values).with_stacks(stacks))
    }

    /// What `effect`, laid by `item` (at its first level, holding the charges it is bought with),
    /// does to stats.
    pub fn item_stat(effect: EffectId, item: ItemId) -> EffectStat {
        let charges = item_def(item).map_or(0, |def| def.charges);
        Self::effect_stat(effect, &Laying::unbonused(0).with_item(item, 1, charges))
    }

    /// What `effect`, laid by the neutral ability `ability` at `level` (counted from one), does
    /// to stats.
    pub fn neutral_stat(
        effect: EffectId,
        ability: dotaoss_core::NeutralAbility,
        level: u8,
    ) -> EffectStat {
        Self::effect_stat(effect, &Laying::unbonused(0).with_neutral(ability, level))
    }

    /// What `effect`, laid as `laying` says, does to stats: no change for an effect without a
    /// table, which the game's tests rule out for every effect a call names
    /// (`tests/effect_stat_tables.rs`).
    pub fn effect_stat(effect: EffectId, laying: &Laying<'_>) -> EffectStat {
        dotaoss_core::effect_stat(effect, laying).unwrap_or_default()
    }

    /// [`World::lv`] as a truncated integer.
    pub fn lv_int(&self, unit: Entity, value: &Lv, level: usize) -> i32 {
        self.lv(unit, value, level).trunc()
    }

    /// [`World::lv`], a number of seconds, in server ticks.
    pub fn lv_ticks(&self, unit: Entity, value: &Lv, level: usize) -> u32 {
        self.lv(unit, value, level).secs().ticks()
    }

    /// [`World::lv`] as a [`Fixed`] number.
    pub fn lv_fixed(&self, unit: Entity, value: &Lv, level: usize) -> Fixed {
        dotaoss_core::fixed(self.lv(unit, value, level))
    }

    /// [`World::lv`] as an integer radius in world units, widened by `unit`'s AoE bonuses when
    /// the script marks the value `affected_by_aoe_increase`.
    pub fn lv_aoe(&self, unit: Entity, value: &Lv, level: usize) -> i32 {
        let base = self.lv_int(unit, value, level);
        if value.aoe() {
            self.resolve_radius(unit, crate::game::Radius::aoe(base))
                .to_int()
        } else {
            base
        }
    }

    /// [`World::lv_aoe`] for an area query: a radius widened once already, or never.
    pub fn lv_radius(&self, unit: Entity, value: &Lv, level: usize) -> crate::game::Radius {
        crate::game::Radius::Widened(self.lv_aoe(unit, value, level))
    }

    /// Mana one use of an item costs an entity, after its mana cost rate.
    pub fn item_mana_cost(&self, entity: Entity, id: ItemId) -> i32 {
        self.cost_after_rate(entity, item_def(id).map_or(0, |def| def.mana_cost))
    }

    /// Ticks one use of an item puts on the clock, after its cooldown rate.
    pub fn item_cooldown(&self, entity: Entity, id: ItemId) -> u32 {
        let base = if id == ItemId::TOWN_PORTAL_SCROLL {
            self.travel_boots_tp_cooldown(entity)
                .unwrap_or_else(|| item_def(id).map_or(0, |def| def.cooldown))
        } else {
            item_def(id).map_or(0, |def| def.cooldown)
        };
        let after_rate = self.cooldown_after_rate(entity, base);
        let eureka_pct = self.eureka_item_cdr_pct(entity);
        if eureka_pct > 0 && after_rate > 0 {
            ((u64::from(after_rate) * u64::from((100 - eureka_pct).max(1) as u32)) / 100) as u32
        } else {
            after_rate
        }
    }

    pub fn mana_loss_rate(&self, entity: Entity) -> i32 {
        self.rate_of(Some(entity), |stats| stats.mana_loss_rate_bp)
    }

    /// Takes up to `amount` of a unit's mana as a hostile loss, scaled by its mana loss rate
    /// first, and answers what it actually lost: all a transfer may hand on.
    pub fn drain_mana(&mut self, target: Entity, amount: Fixed) -> Fixed {
        let amount = mana_loss_after(amount, self.mana_loss_rate(target));
        let Some(pool) = self.mana.get_mut(target) else {
            return Fixed::ZERO;
        };
        let lost = amount.min(pool.mana).max(Fixed::ZERO);
        pool.mana -= lost;
        lost
    }

    /// A base mana cost after the entity's mana cost rate.
    pub fn cost_after_rate(&self, entity: Entity, base: i32) -> i32 {
        let rate = self.mana_cost_rate_of(Some(entity));
        cost_after(base, rate)
    }

    /// A base cooldown after the entity's cooldown rate.
    pub fn cooldown_after_rate(&self, entity: Entity, base: u32) -> u32 {
        if self.wtf {
            return 0;
        }
        let rate = self.rate_of(Some(entity), |stats| stats.cooldown_rate_bp);
        cooldown_after(base, rate)
    }

    /// The mana cost rate a unit's projections and charges carry. Nominal
    /// when there is no body or it has no stats.
    /// Nothing at all under `-wtf`: every mana cost comes to nothing.
    pub fn mana_cost_rate_of(&self, entity: Option<Entity>) -> i32 {
        if self.wtf {
            return 0;
        }
        let rate = self.rate_of(entity, |stats| stats.mana_cost_rate_bp);
        let rate = entity.map_or(rate, |unit| {
            dotaoss_core::cut_rate(rate, self.harmonizer_mana_cost_cut(unit))
        });
        if let Some(unit) = entity
            && self.has_effect(unit, dotaoss_proto::EffectId::LARGO_CROAK_OF_GENIUS_BUFF)
        {
            let reduction = self.lv_int(unit, &LARGO_CROAK_OF_GENIUS_V.mana_cost_reduction, 0);
            return dotaoss_core::cut_rate(rate, reduction * 100);
        }
        rate
    }

    /// One rate stat of an optional entity, nominal when it has no stats.
    fn rate_of(&self, entity: Option<Entity>, pick: fn(&Stats) -> i32) -> i32 {
        entity
            .and_then(|entity| self.stats.get(entity))
            .map_or(rules::NOMINAL_BP, pick)
            .max(1)
    }
}

pub use dotaoss_core::{cooldown_after, cost_after};

/// An ability's imported value `name`, where its row holds one beside its number: what a
/// talent may change.
fn imported(id: AbilityId, name: &str) -> Option<&'static AbilityValue> {
    ability_data(ability_def(id)?.key)?.find(name)
}

/// Scale a mana drain before limiting it to the target's current mana.
pub fn mana_loss_after(amount: Fixed, rate: i32) -> Fixed {
    Fixed {
        raw: (i64::from(amount.raw) * i64::from(rate) / i64::from(rules::NOMINAL_BP))
            .clamp(0, i64::from(i32::MAX)) as i32,
    }
}

/// Ticks an ability's cooldown table puts on the clock at zero-based `rank`, Edda's fifth rank
/// of a short table included ([`edda_value`]).
fn table_cooldown(id: AbilityId, rank: usize) -> u32 {
    let ticks = edda_value(ability_cooldown_ranks(id), rank, |at| {
        i64::from(ability_cooldown(id, at as u8 + 1))
    });
    u32::try_from(ticks.max(0)).unwrap_or(u32::MAX)
}
