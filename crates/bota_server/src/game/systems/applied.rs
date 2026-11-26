//! Applied stat changes: their countdown and the rates they leave.

use bota_core::{
    AbilityValue, BonusRef, BonusSet, Dec, Lv, ability_cooldown, ability_data, ability_def,
    ability_mana_cost, edda_value, item_def, rules,
};
use bota_proto::{AbilityId, DamageKind, Fixed, ItemId, TalentSlot};

use crate::game::{Entity, MAX_COMBINED_MODIFIER_SCALE, Stats, World};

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
    /// with no stats. A missile or a requiem line keeps the value it was
    /// launched with.
    pub fn outgoing_damage_amp_bp(&self, source: Option<Entity>, kind: DamageKind) -> i32 {
        source
            .filter(|source| self.entities.contains(*source))
            .and_then(|source| self.stats.get(source))
            .map_or(rules::NOMINAL_BP, |stats| stats.damage_amp_bp(kind))
    }

    /// As [`World::outgoing_damage_amp_bp`], for damage a spell of the source deals: its spell
    /// amplification on top.
    pub fn outgoing_spell_amp_bp(&self, source: Option<Entity>, kind: DamageKind) -> i32 {
        let base = source
            .filter(|source| self.entities.contains(*source))
            .and_then(|source| self.stats.get(source))
            .map_or(rules::NOMINAL_BP, |stats| stats.spell_damage_amp_bp(kind));
        if self.grimstroke.duplicating_soulbind && !self.item_wave_c.reflecting {
            base.saturating_add(self.grimstroke.soulbind_bonus_amp_bp)
        } else {
            base
        }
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
        if id == AbilityId::CLOAK_STONE_FORM {
            let base = self.ab_int(
                entity,
                &bota_core::heroes::visage::data::VISAGE_GRAVEKEEPERS_CLOAK,
                "shard_manacost",
                0,
            );
            return self.cost_after_rate(entity, base);
        }
        if id == AbilityId::UNREFINED_FIREBLAST {
            let pct = self.ab_int(
                entity,
                bota_core::heroes::ogre_magi::D_UNREFINED,
                "scepter_mana",
                0,
            );
            let cur = self.mana.get(entity).map_or(0, |m| m.mana.to_int().max(0));
            return self.cost_after_rate(entity, (cur * pct) / 100);
        }
        if id == AbilityId::PULSE_NOVA && self.is_pulse_nova_on(entity) {
            return 0;
        }
        if id == AbilityId::BRISTLEBACK {
            let at = usize::from(level.max(1) - 1);
            let base = self.ab_int(
                entity,
                bota_core::heroes::bristleback::BRISTLEBACK_DATA,
                "activation_manacost",
                at,
            );
            return self.cost_after_rate(entity, base);
        }
        if id == AbilityId::BALL_LIGHTNING {
            let idx = usize::from(level.max(1) - 1).min(2);
            return self.cost_after_rate(entity, self.ball_lightning_initial_mana(entity, idx));
        }
        if id == AbilityId::OVERLOAD && self.has_shard(entity) {
            let idx = usize::from(level.max(1) - 1).min(3);
            let cost = self.ab_int(
                entity,
                &bota_core::heroes::storm_spirit::data::STORM_SPIRIT_OVERLOAD,
                "shard_manacost",
                idx,
            );
            return self.cost_after_rate(entity, cost);
        }
        if id == AbilityId::ARCTIC_BURN && self.has_scepter(entity) {
            return 0;
        }
        if id == AbilityId::DISPERSION && self.has_shard(entity) {
            let at = usize::from(level.max(1) - 1);
            let base = self.ab_int(
                entity,
                &bota_core::heroes::spectre::data::SPECTRE_DISPERSION,
                "activation_manacost",
                at,
            );
            return self.cost_after_rate(entity, base);
        }
        if id == AbilityId::ACTIVATE_FIRE_REMNANT && self.has_scepter(entity) {
            let scepter_cost = self.ab_int(
                entity,
                &bota_core::heroes::ember_spirit::data::EMBER_SPIRIT_ACTIVATE_FIRE_REMNANT,
                "scepter_mana_cost",
                usize::from(level.max(1) - 1).min(2),
            );
            return self.cost_after_rate(entity, scepter_cost);
        }
        if matches!(
            id,
            AbilityId::WHIRLING_AXES_RANGED | AbilityId::WHIRLING_AXES_MELEE
        ) {
            let data = if id == AbilityId::WHIRLING_AXES_RANGED {
                &bota_core::heroes::troll_warlord::data::TROLL_WARLORD_WHIRLING_AXES_RANGED
            } else {
                &bota_core::heroes::troll_warlord::data::TROLL_WARLORD_WHIRLING_AXES_MELEE
            };
            return self.cost_after_rate(
                entity,
                self.ab_int(
                    entity,
                    data,
                    "AbilityManacost",
                    usize::from(level.saturating_sub(1)),
                ),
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
                let at = usize::from(level.max(1) - 1);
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
        let (id, level) = if id == AbilityId::TIME_LAPSE_ALLY {
            (
                AbilityId::TIME_LAPSE,
                self.carried_level(entity, AbilityId::TIME_LAPSE).max(level),
            )
        } else {
            (id, level)
        };
        if id == AbilityId::GUSH && self.has_scepter(entity) {
            return self.cooldown_after_rate(entity, rules::GUSH_SCEPTER_COOLDOWN_TICKS);
        }
        if id == AbilityId::SILENT_AS_THE_GRAVE {
            let base = self.ab_ticks(
                entity,
                &bota_core::heroes::visage::data::VISAGE_SILENT_AS_THE_GRAVE,
                "AbilityCooldown",
                0,
            );
            return self.cooldown_after_rate(entity, base);
        }
        if id == AbilityId::CLOAK_STONE_FORM {
            let base = self.ab_ticks(
                entity,
                &bota_core::heroes::visage::data::VISAGE_GRAVEKEEPERS_CLOAK,
                "shard_cooldown",
                0,
            );
            return self.cooldown_after_rate(entity, base);
        }
        if id == AbilityId::MISCHIEF {
            let cd = self.ab_ticks(
                entity,
                &bota_core::heroes::monkey_king::data::MONKEY_KING_MISCHIEF,
                "AbilityCooldown",
                0,
            );
            return self.cooldown_after_rate(entity, cd);
        }
        if id == AbilityId::WUKONGS_COMMAND && self.has_scepter(entity) {
            let at = usize::from(level.max(1) - 1).min(2);
            let cd = self.ab_ticks(
                entity,
                &bota_core::heroes::monkey_king::data::MONKEY_KING_WUKONGS_COMMAND,
                "cooldown_scepter",
                at,
            );
            if cd > 0 {
                return self.cooldown_after_rate(entity, cd);
            }
        }
        if id == AbilityId::DISPERSION && self.has_shard(entity) {
            let at = usize::from(level.max(1) - 1);
            let base = self.ab_ticks(
                entity,
                &bota_core::heroes::spectre::data::SPECTRE_DISPERSION,
                "activation_cooldown",
                at,
            );
            return self.cooldown_after_rate(entity, base);
        }
        if id == AbilityId::SHURIKEN_TOSS && self.has_scepter(entity) {
            let at = usize::from(level.max(1) - 1);
            let scd = self.ab_ticks(
                entity,
                bota_core::heroes::bounty_hunter::SHURIKEN_TOSS_DATA,
                "scepter_cooldown",
                at,
            );
            if scd > 0 {
                return self.cooldown_after_rate(entity, scd);
            }
        }
        if id == AbilityId::NATURES_GUISE {
            let data = &bota_core::heroes::treant::data::TREANT_NATURES_GUISE;
            let duration = self.ab_ticks(entity, data, "AbilityCooldown", 0);
            return self.cooldown_after_rate(entity, duration);
        }
        if id == AbilityId::BRISTLEBACK {
            let at = usize::from(level.max(1) - 1);
            let base = self.ab_ticks(
                entity,
                bota_core::heroes::bristleback::BRISTLEBACK_DATA,
                "activation_cooldown",
                at,
            );
            return self.cooldown_after_rate(entity, base);
        }
        if id == AbilityId::OVERLOAD && self.has_shard(entity) {
            let idx = usize::from(level.max(1) - 1).min(3);
            let cd = self.ab_ticks(
                entity,
                &bota_core::heroes::storm_spirit::data::STORM_SPIRIT_OVERLOAD,
                "shard_cooldown",
                idx,
            );
            return self.cooldown_after_rate(entity, cd);
        }
        let idx = usize::from(level.max(1) - 1);
        let mut base = match imported(id, "AbilityCooldown") {
            Some(value) => Dec(self.talented(entity, value, idx).0.max(0))
                .secs()
                .ticks(),
            None => edda_value(idx, |rank| i64::from(ability_cooldown(id, rank as u8 + 1))).max(0)
                as u32,
        };
        if id == AbilityId::MARCI_UNLEASH && self.has_scepter(entity) {
            let idx = usize::from(level.max(1) - 1).min(2);
            base = base.saturating_sub(self.ab_ticks(
                entity,
                &bota_core::heroes::marci::data::MARCI_UNLEASH,
                "scepter_cooldown_reduction",
                idx,
            ));
        }
        if id == AbilityId::SHADOW_WAVE && self.has_scepter(entity) {
            base = base.saturating_add(self.ab_ticks(
                entity,
                &bota_core::heroes::dazzle::data::DAZZLE_SHADOW_WAVE,
                "scepter_cd_increase",
                idx,
            ));
        }
        let mut base = if id == AbilityId::WALL_OF_REPLICA {
            let at = usize::from(level.max(1) - 1);
            let cut = self.ab_ticks(
                entity,
                bota_core::heroes::dark_seer::WALL_OF_REPLICA_DATA,
                "cooldown_reduction",
                at,
            );
            base.saturating_sub(cut)
        } else {
            base
        };
        let burrow_cut = self.burrow_cooldown_reduction_pct(entity, id);
        if burrow_cut > 0 {
            base = (u64::from(base) * u64::from((100 - burrow_cut) as u32) / 100) as u32;
        }
        if id == AbilityId::COLD_EMBRACE {
            let cut = self.ab_ticks(
                entity,
                &bota_core::heroes::winter_wyvern::data::WINTER_WYVERN_COLD_EMBRACE,
                "shard_cooldown_reduction",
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
            return self.tricks_duration_ticks(entity);
        }
        if id == AbilityId::FREEZING_FIELD && self.has_scepter(entity) {
            return 0;
        }
        if id == AbilityId::ILLUMINATE && self.has_spirit_form(entity) {
            return 0;
        }
        if id == AbilityId::PHASE_SHIFT {
            return self.ab_ticks(
                entity,
                &bota_core::heroes::puck::data::PUCK_PHASE_SHIFT,
                "duration",
                usize::from(level.clamp(1, 4) - 1),
            );
        }
        if id == AbilityId::SHACKLES {
            let at = usize::from(level.max(1) - 1);
            return self.ab_ticks(
                entity,
                bota_core::heroes::shadow_shaman::SHACKLES_DATA,
                "channel_time",
                at,
            );
        }
        if id == AbilityId::UPHEAVAL {
            let ch = bota_core::heroes::warlock::data::WARLOCK_UPHEAVAL.channel;
            let at = usize::from(level.max(1) - 1).min(ch.len() - 1);
            return ch[at].ticks();
        }
        if id == AbilityId::PULVERIZE {
            let at = usize::from(level.max(1) - 1);
            return self.ab_ticks(
                entity,
                bota_core::heroes::primal_beast::PULVERIZE_DATA,
                "channel_time",
                at,
            );
        }
        if id == AbilityId::PRIMAL_SPRING {
            let ch = bota_core::heroes::monkey_king::data::MONKEY_KING_PRIMAL_SPRING.channel;
            return ch[0].ticks();
        }
        if matches!(id, AbilityId::REEL_IN | AbilityId::REEL_IN_AD) {
            let ch = bota_core::heroes::naga_siren::data::NAGA_SIREN_REEL_IN.channel;
            let at = usize::from(level.max(1) - 1).min(ch.len() - 1);
            return ch[at].ticks();
        }
        if let Some(value) = imported(id, "AbilityChannelTime") {
            let at = usize::from(level.max(1) - 1);
            return self.talented(entity, value, at).secs().ticks();
        }
        ability_def(id).map_or(0, |def| def.duration)
    }

    /// Whether `unit` holds the bonus named by `key`: `"special_bonus_scepter"`,
    /// `"special_bonus_shard"`, or a learned talent key (resolved via the unit's
    /// [`AbilityBook`](crate::game::AbilityBook) or its seat's [`HeroData::talents`](bota_core::HeroData::talents)).
    pub fn has_bonus_key(&self, unit: Entity, key: &str) -> bool {
        if key == "special_bonus_scepter" {
            return self.has_scepter(unit);
        }
        if key == "special_bonus_shard" {
            return self.has_shard(unit);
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
                .is_some_and(|s| bota_core::has_talent_key_of(s.hero, book.talents, key))
        }
    }

    /// An imported value at `level` (from zero), with the bonuses of the talents,
    /// Scepter, and Shard the entity holds.
    pub fn talented(&self, entity: Entity, value: &AbilityValue, level: usize) -> Dec {
        Dec(edda_value(level, |rank| {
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
                .map_or_else(bota_proto::Talents::default, |book| book.talents)
        } else {
            bota_proto::Talents::default()
        };
        let scepter = wants(|grantor| *grantor == BonusRef::Scepter) && self.has_scepter(unit);
        let shard = wants(|grantor| *grantor == BonusRef::Shard) && self.has_shard(unit);
        BonusSet::new(talents, scepter, shard)
    }

    /// Whether `unit`, holding `set`, holds the grantor `bonus`: what [`World::has_bonus_key`]
    /// says of the bonus's key, read from bits.
    fn holds(&self, unit: Entity, set: BonusSet, bonus: BonusRef) -> bool {
        match bonus {
            BonusRef::Scepter => set.scepter(),
            BonusRef::Shard => set.shard(),
            BonusRef::HeroLevel => false,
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
            bota_core::hero_talent_keys(seat.hero)
        };
        let key_at = |at: u8| match seat_keys {
            Some(keys) => keys.get(usize::from(at)).copied(),
            None => book.talent_key(TalentSlot(at)),
        };
        let learned_here = |at: u8| book.talents.has(TalentSlot(at)) && key_at(at) == Some(key);
        learned_here(slot) || (0..TalentSlot::COUNT).any(|at| at != slot && learned_here(at))
    }

    /// A typed value at 0-indexed `level` with every bonus `unit` holds: its learned talents,
    /// Scepter and Shard, and what its hero level adds ([`bota_core::Bonus::HeroLevels`]).
    pub fn lv(&self, unit: Entity, value: &Lv, level: usize) -> Dec {
        let hero_level = self.level.get(unit).map_or(1, |held| held.0);
        let set = self.bonus_set(unit, value.bonus);
        Dec(edda_value(level, |rank| {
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
        Dec(edda_value(level, |rank| {
            i64::from(value.held(rank, |bonus| self.holds(unit, set, bonus)).0)
        }) as i32)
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
        bota_core::fixed(self.lv(unit, value, level))
    }

    /// [`World::lv`] as an integer radius in world units, widened by `unit`'s AoE bonuses when
    /// the script marks the value `affected_by_aoe_increase`.
    pub fn lv_aoe(&self, unit: Entity, value: &Lv, level: usize) -> i32 {
        let base = self.lv_int(unit, value, level);
        if value.aoe() {
            self.widened_of(unit, base).to_int()
        } else {
            base
        }
    }

    /// Looks up `data.value(key)` and evaluates it at 0-indexed `level` with all learned
    /// talents, Scepter, Shard, and hero level (`Bonus::HeroLevels`) applied for `unit`.
    pub fn ab_val(
        &self,
        unit: Entity,
        data: &bota_core::AbilityData,
        key: &str,
        level: usize,
    ) -> Dec {
        let value = data.value(key);
        let hero_level = self.level.get(unit).map_or(1, |held| held.0);
        Dec(edda_value(level, |rank| {
            i64::from(
                ability_value_at_hero_level(value, rank, hero_level, |bonus| {
                    self.has_bonus_key(unit, bonus)
                })
                .0,
            )
        }) as i32)
    }

    /// Evaluates `data.value(key)` at 0-indexed `level` as a truncated integer.
    pub fn ab_int(
        &self,
        unit: Entity,
        data: &bota_core::AbilityData,
        key: &str,
        level: usize,
    ) -> i32 {
        self.ab_val(unit, data, key, level).trunc()
    }

    /// Evaluates `data.value(key)` at 0-indexed `level` (in seconds) as server ticks.
    pub fn ab_ticks(
        &self,
        unit: Entity,
        data: &bota_core::AbilityData,
        key: &str,
        level: usize,
    ) -> u32 {
        self.ab_val(unit, data, key, level).secs().ticks()
    }

    /// Evaluates `data.value(key)` at 0-indexed `level` as a [`Fixed`] number.
    pub fn ab_fixed(
        &self,
        unit: Entity,
        data: &bota_core::AbilityData,
        key: &str,
        level: usize,
    ) -> Fixed {
        bota_core::fixed(self.ab_val(unit, data, key, level))
    }

    /// Evaluates `data.value(key)` at 0-indexed `level` as an integer radius in world units,
    /// widened by `unit`'s `aoe_bonus` / `aoe_pct` when `data.value(key).aoe` is `true`.
    pub fn ab_aoe(
        &self,
        unit: Entity,
        data: &bota_core::AbilityData,
        key: &str,
        level: usize,
    ) -> i32 {
        let val = data.value(key);
        let base = self.ab_val(unit, data, key, level).trunc();
        if val.aoe {
            self.widened_of(unit, base).to_int()
        } else {
            base
        }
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

    pub(super) fn mana_loss_rate(&self, entity: Entity) -> i32 {
        self.rate_of(Some(entity), |stats| stats.mana_loss_rate_bp)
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
    pub(crate) fn mana_cost_rate_of(&self, entity: Option<Entity>) -> i32 {
        if self.wtf {
            return 0;
        }
        let rate = self.rate_of(entity, |stats| stats.mana_cost_rate_bp);
        if let Some(unit) = entity
            && self.has_effect(unit, bota_proto::EffectId::LARGO_CROAK_OF_GENIUS_BUFF)
        {
            let reduction = self.ab_int(
                unit,
                &bota_core::heroes::largo::data::LARGO_CROAK_OF_GENIUS,
                "mana_cost_reduction",
                0,
            );
            return bota_core::cut_rate(rate, reduction * 100);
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

pub use bota_core::{cooldown_after, cost_after};

/// An ability's imported value `name`, where its row holds one beside its number: what a
/// talent may change.
fn imported(id: AbilityId, name: &str) -> Option<&'static AbilityValue> {
    ability_data(ability_def(id)?.key)?.find(name)
}

pub(super) fn ability_value_at_hero_level(
    value: &AbilityValue,
    level: usize,
    hero_level: u8,
    has_bonus: impl Fn(&str) -> bool,
) -> Dec {
    let mut out = value.talented(level, has_bonus);
    for &(_, bonus) in value.bonuses {
        if let bota_core::Bonus::HeroLevels { add, every } = bonus
            && every > 0
        {
            let steps = i32::from(hero_level / every);
            out = Dec(out.0.saturating_add(add.0.saturating_mul(steps)));
        }
    }
    out
}

/// Scale a mana drain before limiting it to the target's current mana.
pub(super) fn mana_loss_after(amount: Fixed, rate: i32) -> Fixed {
    Fixed {
        raw: (i64::from(amount.raw) * i64::from(rate) / i64::from(rules::NOMINAL_BP))
            .clamp(0, i64::from(i32::MAX)) as i32,
    }
}
