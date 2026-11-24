//! Which items a match plays with. Item ids only grow, so a build that holds
//! more items still meets one that holds fewer: the two play on the first
//! ids both hold, when they agree on what those items are. What an item is
//! (every number, identifier binding and rule a match plays it by) is its digest; a prefix of the
//! catalogue is told by its length and the digest of its items.

use bota_proto::{Aim, Attribute, Attributes, CataloguePrefix, Fixed, ItemId};

use crate::{
    AllyUse, Carried, DisassembleRule, ITEM_COUNT, ITEMS, ItemDef, Mend, Odds, Pool, Recipe,
    Spends, Stock, Strike, UseSpec, item_def, sold, sold_items,
};

include!(concat!(env!("OUT_DIR"), "/item_identity.rs"));

/// The items a match plays with: the first so many ids of this build's
/// catalogue. Only ever one this build holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Catalogue {
    items: u16,
}

impl Catalogue {
    /// Every item this build holds.
    pub const FULL: Catalogue = Catalogue {
        items: ITEM_COUNT as u16,
    };

    /// The first `items` ids of this build's catalogue; none past its end.
    pub const fn first(items: u16) -> Option<Catalogue> {
        if items as usize <= ITEM_COUNT {
            Some(Catalogue { items })
        } else {
            None
        }
    }

    /// The catalogue a peer told: this build's prefix of the same length,
    /// when the two agree on every item in it. None when the peer holds
    /// items this build does not, or one of the items differs.
    pub fn agreeing(told: CataloguePrefix) -> Option<Catalogue> {
        let catalogue = Catalogue::first(told.items)?;
        (catalogue.prefix() == told).then_some(catalogue)
    }

    /// How many item ids it holds.
    pub const fn items(self) -> u16 {
        self.items
    }

    /// Whether it holds `item`.
    pub const fn holds(self, item: ItemId) -> bool {
        item.0 < self.items
    }

    /// The shorter of two catalogues: the one both hold.
    pub const fn shared(self, other: Catalogue) -> Catalogue {
        if other.items < self.items {
            other
        } else {
            self
        }
    }

    /// As the wire tells it.
    pub const fn prefix(self) -> CataloguePrefix {
        CataloguePrefix {
            items: self.items,
            digest: PREFIX_DIGESTS[self.items as usize],
        }
    }

    /// What it holds under `item`, unless the item is retired.
    pub fn item(self, item: ItemId) -> Option<&'static ItemDef> {
        item_def(item).filter(|_| self.holds(item))
    }

    /// What a shop of a match on it sells under `item`, as [`sold`] says.
    pub fn sold(self, item: ItemId) -> Option<&'static ItemDef> {
        sold(item).filter(|_| self.holds(item))
    }

    /// Every item a shop of a match on it sells, in id order.
    pub fn sold_items(self) -> impl Iterator<Item = ItemId> {
        sold_items().filter(move |item| self.holds(*item))
    }
}

/// The digest of every prefix of the catalogue, by its length: each the
/// digest of the one before it continued by its last item's.
const PREFIX_DIGESTS: [u64; ITEM_COUNT + 1] = {
    let mut digests = [0; ITEM_COUNT + 1];
    digests[0] = Fnv::NEW.0;
    let mut at = 0;
    while at < ITEM_COUNT {
        digests[at + 1] = Fnv(digests[at]).u64(item_digest(&ITEMS[at])).0;
        at += 1;
    }
    digests
};

/// FNV-1a, written to by value so it runs at compile time. A digest left
/// unused is a field left out of it.
#[derive(Clone, Copy)]
#[must_use]
struct Fnv(u64);

impl Fnv {
    const NEW: Fnv = Fnv(0xcbf2_9ce4_8422_2325);

    const fn bytes(self, bytes: &[u8]) -> Fnv {
        let mut hash = self.0;
        let mut at = 0;
        while at < bytes.len() {
            hash ^= bytes[at] as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
            at += 1;
        }
        Fnv(hash)
    }

    const fn u64(self, value: u64) -> Fnv {
        self.bytes(&value.to_le_bytes())
    }

    const fn int(self, value: i64) -> Fnv {
        self.u64(value as u64)
    }

    const fn flag(self, value: bool) -> Fnv {
        self.u64(value as u64)
    }

    /// A string, closed by its length so two strings never run together.
    const fn text(self, text: &str) -> Fnv {
        self.bytes(text.as_bytes()).u64(text.len() as u64)
    }

    const fn fixed(self, value: Fixed) -> Fnv {
        self.int(value.raw as i64)
    }

    const fn attributes(self, value: Attributes) -> Fnv {
        self.fixed(value.strength)
            .fixed(value.agility)
            .fixed(value.intelligence)
    }

    const fn odds(self, value: Odds) -> Fnv {
        self.u64(value.get() as u64)
    }

    const fn attribute(self, value: Option<Attribute>) -> Fnv {
        match value {
            None => self.u64(0),
            Some(which) => self.u64(1 + which as u64),
        }
    }

    const fn ally(self, value: Option<AllyUse>) -> Fnv {
        match value {
            None => self.u64(0),
            Some(AllyUse::Effect { percent }) => self.u64(1).int(percent as i64),
            Some(AllyUse::Give { item: None }) => self.u64(2),
            Some(AllyUse::Give { item: Some(item) }) => self.u64(3).u64(item.0 as u64),
        }
    }

    const fn aim(self, value: Option<Aim>) -> Fnv {
        match value {
            None => self.u64(0),
            Some(aim) => self.u64(1 + aim as u64),
        }
    }

    const fn ids(self, ids: &[ItemId]) -> Fnv {
        let mut fnv = self.u64(ids.len() as u64);
        let mut at = 0;
        while at < ids.len() {
            fnv = fnv.u64(ids[at].0 as u64);
            at += 1;
        }
        fnv
    }

    const fn recipes(self, recipes: &[Recipe<'_>]) -> Fnv {
        let mut fnv = self.u64(recipes.len() as u64);
        let mut at = 0;
        while at < recipes.len() {
            fnv = fnv.ids(recipes[at].parts).attribute(recipes[at].mode);
            at += 1;
        }
        fnv
    }

    const fn stock(self, value: Option<Stock>) -> Fnv {
        match value {
            None => self.u64(0),
            Some(stock) => {
                let fnv = self
                    .u64(1)
                    .u64(stock.initial as u64)
                    .u64(stock.max as u64)
                    .u64(stock.restock_ticks as u64);
                // A shelf stocked from the start digests as one before shelves could open later.
                if stock.opens_ticks == 0 {
                    fnv
                } else {
                    fnv.u64(0xAE).u64(stock.opens_ticks as u64)
                }
            }
        }
    }

    const fn carried(self, value: Carried) -> Fnv {
        let Carried {
            attributes,
            move_speed,
            lace_speed,
            damage,
            attack_speed,
            armor,
            hp,
            mana,
            hp_regen,
            mana_regen,
            damage_to_creeps,
            base_attack_speed_pct,
            evasion,
            pierce,
            pierce_damage,
            pierce_unique,
            melee_range,
            mana_pct,
            magic_resist_bp,
            lifesteal_pct,
            spell_lifesteal_pct,
            aoe_bonus,
            move_speed_pct,
            slow_resist_bp,
            restoration_amp_bp,
            spell_amp_pct,
            mana_regen_amp_pct,
            status_resist_bp,
            mana_cost_cut_bp,
            cast_speed_pct,
            cast_range_bonus,
            cooldown_cut_bp,
            ranged_range,
            max_hp_regen_bp,
            missing_hp_regen_bp,
            strikes,
            damage_block,
            flat_move_speed,
            night_vision,
            base_damage_pct,
            hp_pct,
            attack_heal,
            attack_return_hero,
            attack_return_creep,
            attack_return_pct,
            roll_count,
            max_damage,
            projectile_speed_bonus,
            kill_stack_cap,
            bonus_gpm,
            primary_stat,
            primary_stat_universal,
            bonus_potency_pct,
            debuff_amp_pct,
            attack_magic_damage,
            incoming_damage_pct,
            bat_reduce_pct,
            intelligence_pct,
            vision_reduce_pct,
            knockback_resist_bp,
            outgoing_damage_pct,
            aoe_pct,
            unobstructed,
        } = value;
        let fnv = self
            .attributes(attributes)
            .int(move_speed as i64)
            .int(lace_speed as i64)
            .int(damage as i64)
            .int(attack_speed as i64)
            .fixed(armor)
            .int(hp as i64)
            .int(mana as i64)
            .fixed(hp_regen)
            .fixed(mana_regen)
            .int(damage_to_creeps as i64)
            .int(base_attack_speed_pct as i64)
            .odds(evasion)
            .odds(pierce)
            .int(pierce_damage as i64)
            .flag(pierce_unique)
            .int(melee_range as i64)
            .int(mana_pct as i64)
            .int(magic_resist_bp as i64)
            .int(lifesteal_pct as i64)
            .int(spell_lifesteal_pct as i64);
        // What carries none of a later stat digests as it did before the stat was.
        let fnv = if aoe_bonus == 0 {
            fnv
        } else {
            fnv.u64(0xB0).int(aoe_bonus as i64)
        };
        let fnv = if move_speed_pct == 0 {
            fnv
        } else {
            fnv.u64(0xC0).int(move_speed_pct as i64)
        };
        let fnv = if slow_resist_bp == 0 {
            fnv
        } else {
            fnv.u64(0xC1).int(slow_resist_bp as i64)
        };
        let fnv = if restoration_amp_bp == 0 {
            fnv
        } else {
            fnv.u64(0xC2).int(restoration_amp_bp as i64)
        };
        let fnv = if spell_amp_pct == 0 {
            fnv
        } else {
            fnv.u64(0xC3).int(spell_amp_pct as i64)
        };
        let fnv = if mana_regen_amp_pct == 0 {
            fnv
        } else {
            fnv.u64(0xC4).int(mana_regen_amp_pct as i64)
        };
        let fnv = if status_resist_bp == 0 {
            fnv
        } else {
            fnv.u64(0xC5).int(status_resist_bp as i64)
        };
        let fnv = if mana_cost_cut_bp == 0 {
            fnv
        } else {
            fnv.u64(0xC6).int(mana_cost_cut_bp as i64)
        };
        let fnv = if cast_speed_pct == 0 {
            fnv
        } else {
            fnv.u64(0xC7).int(cast_speed_pct as i64)
        };
        let fnv = if cast_range_bonus == 0 {
            fnv
        } else {
            fnv.u64(0xC8).int(cast_range_bonus as i64)
        };
        let fnv = if cooldown_cut_bp == 0 {
            fnv
        } else {
            fnv.u64(0xC9).int(cooldown_cut_bp as i64)
        };
        let fnv = if ranged_range == 0 {
            fnv
        } else {
            fnv.u64(0xCA).int(ranged_range as i64)
        };
        let fnv = if max_hp_regen_bp == 0 {
            fnv
        } else {
            fnv.u64(0xCB).int(max_hp_regen_bp as i64)
        };
        let fnv = if missing_hp_regen_bp == 0 {
            fnv
        } else {
            fnv.u64(0xCC).int(missing_hp_regen_bp as i64)
        };
        let fnv = if strikes.is_empty() {
            fnv
        } else {
            fnv.u64(0xCD).strikes(strikes)
        };
        let fnv = match damage_block {
            None => fnv,
            Some(block) => fnv.u64(0xCE).odds(block.chance).int(block.amount as i64),
        };
        let fnv = if flat_move_speed == 0 {
            fnv
        } else {
            fnv.u64(0xD5).int(flat_move_speed as i64)
        };
        let fnv = if night_vision == 0 {
            fnv
        } else {
            fnv.u64(0xD6).int(night_vision as i64)
        };
        let fnv = if base_damage_pct == 0 {
            fnv
        } else {
            fnv.u64(0xD7).int(base_damage_pct as i64)
        };
        let fnv = if hp_pct == 0 {
            fnv
        } else {
            fnv.u64(0xD8).int(hp_pct as i64)
        };
        let fnv = if attack_heal == 0 {
            fnv
        } else {
            fnv.u64(0xDB).int(attack_heal as i64)
        };
        let fnv = if attack_return_hero == 0 && attack_return_creep == 0 {
            fnv
        } else {
            fnv.u64(0xDC)
                .int(attack_return_hero as i64)
                .int(attack_return_creep as i64)
        };
        let fnv = if roll_count == 0 {
            fnv
        } else {
            fnv.u64(0xDE).int(roll_count as i64)
        };
        let fnv = if max_damage == 0 {
            fnv
        } else {
            fnv.u64(0xDF).int(max_damage as i64)
        };
        let fnv = if attack_return_pct == 0 {
            fnv
        } else {
            fnv.u64(0xE3).int(attack_return_pct as i64)
        };
        let fnv = if projectile_speed_bonus == 0 {
            fnv
        } else {
            fnv.u64(0xFA).int(projectile_speed_bonus as i64)
        };
        let fnv = if kill_stack_cap == 0 {
            fnv
        } else {
            fnv.u64(0xFB).int(kill_stack_cap as i64)
        };
        let fnv = if bonus_gpm == 0 {
            fnv
        } else {
            fnv.u64(0xFC).int(bonus_gpm as i64)
        };
        let fnv = if primary_stat == 0 && primary_stat_universal == 0 {
            fnv
        } else {
            fnv.u64(0xFD)
                .int(primary_stat as i64)
                .int(primary_stat_universal as i64)
        };
        let fnv = if bonus_potency_pct == 0 {
            fnv
        } else {
            fnv.u64(0xFE).int(bonus_potency_pct as i64)
        };
        let fnv = if debuff_amp_pct == 0 {
            fnv
        } else {
            fnv.u64(0xFF).int(debuff_amp_pct as i64)
        };
        let fnv = if attack_magic_damage == 0 && incoming_damage_pct == 0 {
            fnv
        } else {
            fnv.u64(0x100)
                .int(attack_magic_damage as i64)
                .int(incoming_damage_pct as i64)
        };
        let fnv = if bat_reduce_pct == 0 && intelligence_pct == 0 && vision_reduce_pct == 0 {
            fnv
        } else {
            fnv.u64(0x101)
                .int(bat_reduce_pct as i64)
                .int(intelligence_pct as i64)
                .int(vision_reduce_pct as i64)
        };
        let fnv = if knockback_resist_bp == 0 {
            fnv
        } else {
            fnv.u64(0x102).int(knockback_resist_bp as i64)
        };
        if outgoing_damage_pct == 0 && aoe_pct == 0 && !unobstructed {
            fnv
        } else {
            fnv.u64(0x103)
                .int(outgoing_damage_pct as i64)
                .int(aoe_pct as i64)
                .flag(unobstructed)
        }
    }

    /// An item's strikes, each by a tag of its kind and its numbers.
    const fn strikes(self, strikes: &[Strike]) -> Fnv {
        let mut fnv = self.u64(strikes.len() as u64);
        let mut at = 0;
        while at < strikes.len() {
            fnv = match strikes[at] {
                Strike::Crit {
                    chance_pct,
                    mult_pct,
                    magic,
                    targets,
                } => fnv
                    .u64(1)
                    .int(chance_pct as i64)
                    .levels(&mult_pct)
                    .flag(magic)
                    .u64(targets as u64),
                Strike::Bash {
                    chance_pct,
                    damage,
                    stun_ms,
                    effect,
                    rolls_at,
                    lands_on,
                } => fnv
                    .u64(2)
                    .int(chance_pct as i64)
                    .levels(&damage)
                    .levels(&stun_ms)
                    .u64(effect.0 as u64)
                    .u64(rolls_at as u64)
                    .u64(lands_on as u64),
                Strike::Cleave {
                    hero_pct,
                    creep_pct,
                    start_radius,
                    end_radius,
                    distance,
                } => fnv
                    .u64(3)
                    .int(hero_pct as i64)
                    .int(creep_pct as i64)
                    .int(start_radius as i64)
                    .int(end_radius as i64)
                    .int(distance as i64),
                Strike::Chain {
                    chance_pct,
                    damage,
                    strikes,
                    radius,
                    delay_ms,
                    wait_ms,
                } => fnv
                    .u64(4)
                    .int(chance_pct as i64)
                    .int(damage as i64)
                    .u64(strikes as u64)
                    .int(radius as i64)
                    .int(delay_ms as i64)
                    .int(wait_ms as i64),
                Strike::Split {
                    chance_pct,
                    count,
                    range_bonus,
                    angle,
                    base_damage,
                    pct,
                } => fnv
                    .u64(5)
                    .int(chance_pct as i64)
                    .u64(count as u64)
                    .int(range_bonus as i64)
                    .int(angle as i64)
                    .int(base_damage as i64)
                    .int(pct as i64),
                // A neutral's own strikes: no item carries one.
                Strike::Disarm { .. }
                | Strike::Break { .. }
                | Strike::Lay { .. }
                | Strike::Splash { .. }
                | Strike::Petrify { .. } => panic!("an item carries a strike of a neutral's own"),
            };
            at += 1;
        }
        fnv
    }

    const fn levels(self, values: &[i32]) -> Fnv {
        let mut fnv = self;
        let mut at = 0;
        while at < values.len() {
            fnv = fnv.int(values[at] as i64);
            at += 1;
        }
        fnv
    }

    const fn mend(self, value: Mend) -> Fnv {
        let Mend {
            pool,
            total,
            ticks,
            eats_a_tree,
            breaks,
        } = value;
        let pool = match pool {
            Pool::Health => 0,
            Pool::Mana => 1,
        };
        self.u64(pool)
            .int(total as i64)
            .u64(ticks as u64)
            .flag(eats_a_tree)
            .flag(breaks)
    }

    const fn item_aura(self, aura: crate::ItemAura) -> Fnv {
        let crate::ItemAura {
            index,
            radius,
            whom,
            reaches,
            health_below_pct,
        } = aura;
        let fnv = self
            .u64(index as u64)
            .u64(whom as u64)
            .u64(reaches as u64)
            .int(radius as i64);
        match health_below_pct {
            None => fnv.u64(0),
            Some(threshold) => fnv.u64(1).int(threshold as i64),
        }
    }

    const fn item_modifier(self, value: crate::ItemModifier) -> Fnv {
        let crate::ItemModifier {
            effect,
            buff,
            ranged_buff,
            ticks,
            duration_tiers,
            priority,
            pierces_immunity,
            debuff_immune,
            control,
            hex_movespeed,
            continuous_dispel,
            damage_burn_end_pct,
            active_damage_block,
            temp_mana,
            barrier,
            basic_dispel,
            pulse,
            restoration,
            collection_period,
            lockout_family,
            emitters,
            ethereal_pct,
            movement_steal,
            stacking,
            buff_family,
            superseded_by,
            supersedes,
        } = value;
        let mut fnv = self
            .u64(effect.0 as u64)
            .u64(ticks as u64)
            .int(priority as i64)
            .flag(pierces_immunity);
        let mut at = 0;
        while at < buff.stats.len() {
            let (stat, levels) = buff.stats[at];
            fnv = fnv.u64(stat as u64);
            let mut level = 0;
            while level < levels.len() {
                fnv = fnv.int(levels[level] as i64);
                level += 1;
            }
            at += 1;
        }
        if let Some(rb) = ranged_buff {
            fnv = fnv.u64(0xE4);
            let mut at = 0;
            while at < rb.stats.len() {
                let (stat, levels) = rb.stats[at];
                fnv = fnv.u64(stat as u64);
                let mut level = 0;
                while level < levels.len() {
                    fnv = fnv.int(levels[level] as i64);
                    level += 1;
                }
                at += 1;
            }
        }
        if !duration_tiers.is_empty() {
            fnv = fnv.u64(0xE5).u64(duration_tiers.len() as u64);
            let mut at = 0;
            while at < duration_tiers.len() {
                fnv = fnv.u64(duration_tiers[at] as u64);
                at += 1;
            }
        }
        if debuff_immune {
            fnv = fnv.u64(0xE6);
        }
        if let Some(ctrl) = control {
            fnv = fnv.u64(0xE7).u64(ctrl as u64);
        }
        if let Some(ms) = hex_movespeed {
            fnv = fnv.u64(0xE8).int(ms as i64);
        }
        if continuous_dispel {
            fnv = fnv.u64(0xE9);
        }
        if damage_burn_end_pct != 0 {
            fnv = fnv.u64(0xEA).int(damage_burn_end_pct as i64);
        }
        if let Some(crate::ActiveBlock {
            flat,
            caster_max_hp_bp,
            ranged_penalty,
        }) = active_damage_block
        {
            fnv = fnv
                .u64(0xEB)
                .int(flat as i64)
                .int(caster_max_hp_bp as i64)
                .int(ranged_penalty as i64);
        }
        if temp_mana != 0 {
            fnv = fnv.u64(0xEC).int(temp_mana as i64);
        }
        if !supersedes.is_empty() {
            fnv = fnv.u64(0xED).u64(supersedes.len() as u64);
            let mut at = 0;
            while at < supersedes.len() {
                fnv = fnv.u64(supersedes[at].0 as u64);
                at += 1;
            }
        }
        fnv = match barrier {
            None => fnv.u64(0),
            Some(crate::ItemBarrier { kind, amount }) => {
                fnv.u64(1).u64(kind as u64).int(amount as i64)
            }
        };
        if basic_dispel {
            fnv = fnv.u64(0xB8);
        }
        fnv = match buff_family {
            None => fnv.u64(0),
            Some(effect) => fnv.u64(1).u64(effect.0 as u64),
        };
        if !superseded_by.is_empty() {
            fnv = fnv.u64(0xB7).u64(superseded_by.len() as u64);
            let mut at = 0;
            while at < superseded_by.len() {
                fnv = fnv.u64(superseded_by[at].0 as u64);
                at += 1;
            }
        }
        fnv = fnv.flag(stacking).u64(emitters.len() as u64);
        let mut emitter = 0;
        while emitter < emitters.len() {
            fnv = fnv.item_aura(emitters[emitter]);
            emitter += 1;
        }
        fnv = match ethereal_pct {
            None => fnv.u64(0),
            Some(pct) => fnv.u64(1).int(pct as i64),
        };
        fnv = match movement_steal {
            None => fnv.u64(0),
            Some(crate::MovementSteal {
                period,
                radius,
                debuff,
                buff,
            }) => fnv
                .u64(1)
                .u64(period as u64)
                .int(radius as i64)
                .u64(debuff as u64)
                .u64(buff as u64),
        };
        let fnv = match lockout_family {
            None => fnv.u64(0),
            Some(effect) => fnv.u64(1).u64(effect.0 as u64),
        };
        let fnv = match restoration {
            None => fnv.u64(0),
            Some(crate::RestorationAura {
                passive_cut_pct,
                active_redirect_pct,
                active,
            }) => fnv
                .u64(1)
                .int(passive_cut_pct as i64)
                .int(active_redirect_pct as i64)
                .u64(active as u64),
        };
        let fnv = match collection_period {
            None => fnv.u64(0),
            Some(period) => fnv.u64(1).u64(period as u64),
        };
        match pulse {
            None => fnv.u64(0),
            Some(crate::DamagePulse {
                damage,
                illusion_damage,
                kind,
                period,
            }) => fnv
                .u64(1)
                .int(damage as i64)
                .int(illusion_damage as i64)
                .u64(kind as u64)
                .u64(period as u64),
        }
    }

    const fn support(self, value: crate::AreaSupport) -> Fnv {
        let crate::AreaSupport {
            radius,
            health,
            mana,
            grants,
            self_grants,
            lockout,
            lockout_margin,
            dispel_self,
            reaches,
            lockout_scope,
        } = value;
        let mut fnv = self
            .int(radius as i64)
            .int(health as i64)
            .int(mana as i64)
            .flag(dispel_self)
            .u64(reaches as u64)
            .u64(lockout_margin as u64)
            .u64(lockout_scope as u64);
        fnv = match lockout {
            None => fnv.u64(0),
            Some(index) => fnv.u64(1).u64(index as u64),
        };
        fnv = fnv.u64(grants.len() as u64);
        let mut at = 0;
        while at < grants.len() {
            fnv = fnv.u64(grants[at] as u64);
            at += 1;
        }
        if !self_grants.is_empty() {
            fnv = fnv.u64(0xDD).u64(self_grants.len() as u64);
            let mut at = 0;
            while at < self_grants.len() {
                fnv = fnv.u64(self_grants[at] as u64);
                at += 1;
            }
        }
        fnv
    }

    /// What a use does, each kind under a tag of its own.
    const fn effect(self, value: UseSpec, item: ItemId) -> Fnv {
        match value {
            UseSpec::Refresh { items } => self.u64(15).flag(items),
            UseSpec::None => self.u64(0),
            UseSpec::Toggle => self.u64(66),
            UseSpec::Support(support) => self.u64(64).support(support),
            UseSpec::TargetEffect(crate::TargetEffectSpec {
                team,
                pierces_immunity,
                projectile_speed,
                disjointable,
                enemy_grants,
                ally_grants,
                self_grants,
                enemy_damage,
            }) => {
                let mut h = self
                    .u64(67)
                    .u64(team as u64)
                    .flag(pierces_immunity)
                    .flag(disjointable);
                h = match projectile_speed {
                    None => h.u64(0),
                    Some(speed) => h.u64(1).int(speed as i64),
                };
                h = h.u64(enemy_grants.len() as u64);
                let mut i = 0;
                while i < enemy_grants.len() {
                    h = h.u64(enemy_grants[i] as u64);
                    i += 1;
                }
                h = h.u64(ally_grants.len() as u64);
                let mut i = 0;
                while i < ally_grants.len() {
                    h = h.u64(ally_grants[i] as u64);
                    i += 1;
                }
                h = h.u64(self_grants.len() as u64);
                let mut i = 0;
                while i < self_grants.len() {
                    h = h.u64(self_grants[i] as u64);
                    i += 1;
                }
                match enemy_damage {
                    None => h.u64(0),
                    Some(crate::EffectDamage {
                        base,
                        kind,
                        target_primary_pct,
                    }) => h
                        .u64(1)
                        .int(base as i64)
                        .u64(kind as u64)
                        .int(target_primary_pct as i64),
                }
            }
            UseSpec::AreaEffect(crate::AreaEffectSpec {
                radius,
                pierces_immunity,
                projectile_speed,
                disjointable,
                enemy_grants,
            }) => {
                let mut h = self
                    .u64(68)
                    .int(radius as i64)
                    .flag(pierces_immunity)
                    .flag(disjointable);
                h = match projectile_speed {
                    None => h.u64(0),
                    Some(speed) => h.u64(1).int(speed as i64),
                };
                h = h.u64(enemy_grants.len() as u64);
                let mut i = 0;
                while i < enemy_grants.len() {
                    h = h.u64(enemy_grants[i] as u64);
                    i += 1;
                }
                h
            }
            UseSpec::Wave(crate::AreaWaveSpec {
                pierces_immunity,
                radius,
                speed,
                damage,
                debuff,
            }) => self
                .u64(65)
                .flag(pierces_immunity)
                .int(radius as i64)
                .int(speed as i64)
                .int(damage as i64)
                .u64(debuff as u64),
            UseSpec::Mend(mend) => self.u64(1).mend(mend),
            UseSpec::PlantTree { ticks } => self.u64(2).u64(ticks as u64),
            UseSpec::FellTree => self.u64(3),
            UseSpec::Ward { units, ticks } => {
                let mut h = self.u64(4).u64(units[0].kind() as u64).u64(ticks as u64);
                // The canonical singleton is already identified by the item's own id.
                // Every other selection includes its ordered, unforgeable definition keys.
                if units.len() > 1 || units[0].level() != 0 || units[0].source_item().0 != item.0 {
                    h = h.u64(0xAB).u64(units.len() as u64);
                    let mut row = 0;
                    while row < units.len() {
                        h = h
                            .u64(units[row].source_item().0 as u64)
                            .u64(units[row].level() as u64);
                        row += 1;
                    }
                }
                h
            }
            UseSpec::Dispense => self.u64(5),
            UseSpec::Teleport(scroll) => self
                .u64(6)
                .int(scroll.min_distance as i64)
                .int(scroll.max_distance as i64)
                .int(scroll.sight_radius as i64),
            UseSpec::SwitchMode => self.u64(7),
            UseSpec::Phase {
                pct,
                ranged_pct,
                ticks,
            } => self
                .u64(8)
                .int(pct as i64)
                .int(ranged_pct as i64)
                .u64(ticks as u64),
            UseSpec::Blink {
                range,
                overshoot,
                on_land,
            } => {
                let fnv = self.u64(9).int(range as i64).int(overshoot as i64);
                match on_land {
                    None => fnv,
                    Some(crate::BlinkLand::Restore { heal, mana }) => {
                        fnv.u64(0xF1).int(heal as i64).int(mana as i64)
                    }
                    Some(crate::BlinkLand::Swift {
                        move_pct,
                        bonus_agi,
                        ticks,
                    }) => fnv
                        .u64(0xF2)
                        .int(move_pct as i64)
                        .int(bonus_agi as i64)
                        .u64(ticks as u64),
                    Some(crate::BlinkLand::Overwhelming {
                        radius,
                        damage_base,
                        pct_instant,
                        pct_dot,
                        move_slow,
                        attack_slow,
                        ticks,
                    }) => fnv
                        .u64(0xF3)
                        .int(radius as i64)
                        .int(damage_base as i64)
                        .int(pct_instant as i64)
                        .int(pct_dot as i64)
                        .int(move_slow as i64)
                        .int(attack_slow as i64)
                        .u64(ticks as u64),
                }
            }
            UseSpec::Restore {
                hp_per_charge,
                mana_per_charge,
                charge_radius,
            } => self
                .u64(10)
                .int(hp_per_charge as i64)
                .int(mana_per_charge as i64)
                .int(charge_radius as i64),
            UseSpec::Replenish { mana } => self.u64(11).int(mana as i64),
            UseSpec::Grenade(grenade) => self
                .u64(12)
                .int(grenade.speed as i64)
                .int(grenade.radius as i64)
                .int(grenade.impact_damage as i64)
                .int(grenade.damage_per_second as i64)
                .int(grenade.slow_pct as i64)
                .u64(grenade.debuff_ticks as u64),
            UseSpec::Eat { health, mana } => self.u64(14).int(health as i64).int(mana as i64),
            UseSpec::Ethereal { ticks, magic_pct } => {
                self.u64(15).u64(ticks as u64).int(magic_pct as i64)
            }
            UseSpec::Bottle(drink) => self
                .u64(13)
                .int(drink.health as i64)
                .int(drink.mana as i64)
                .u64(drink.ticks as u64)
                .int(drink.range as i64),
            UseSpec::GrisGris => self.u64(16),
            UseSpec::TargetNuke {
                damage,
                kind,
                kills_illusions,
                heal_pct,
            } => self
                .u64(17)
                .int(damage as i64)
                .u64(kind as u64)
                .flag(kills_illusions)
                .int(heal_pct as i64),
            UseSpec::Purge {
                enemy_ticks,
                enemy_rate,
                ally_ticks,
                ally_speed_pct,
                ally_rate,
                allow_ally,
                radius,
            } => self
                .u64(18)
                .u64(enemy_ticks as u64)
                .u64(enemy_rate as u64)
                .u64(ally_ticks as u64)
                .int(ally_speed_pct as i64)
                .u64(ally_rate as u64)
                .flag(allow_ally)
                .int(radius as i64),
            UseSpec::ForcePush(kind) => match kind {
                crate::ForceKind::Force {
                    push_length,
                    push_ticks,
                    enemy_range,
                } => self
                    .u64(19)
                    .u64(1)
                    .int(push_length as i64)
                    .u64(push_ticks as u64)
                    .int(enemy_range as i64),
                crate::ForceKind::Pike {
                    push_length,
                    enemy_length,
                    push_ticks,
                    enemy_range,
                    max_attacks,
                    bonus_attack_speed,
                    buff_ticks,
                } => self
                    .u64(19)
                    .u64(2)
                    .int(push_length as i64)
                    .int(enemy_length as i64)
                    .u64(push_ticks as u64)
                    .int(enemy_range as i64)
                    .u64(max_attacks as u64)
                    .int(bonus_attack_speed as i64)
                    .u64(buff_ticks as u64),
                crate::ForceKind::Harpoon {
                    pull_ticks,
                    pull_distance_pct,
                    min_distance,
                    max_distance,
                } => self
                    .u64(19)
                    .u64(3)
                    .u64(pull_ticks as u64)
                    .int(pull_distance_pct as i64)
                    .int(min_distance as i64)
                    .int(max_distance as i64),
            },
            UseSpec::Cyclone {
                ticks,
                drop_damage,
                ally_castable,
                movable_speed,
            } => self
                .u64(20)
                .u64(ticks as u64)
                .int(drop_damage as i64)
                .flag(ally_castable)
                .int(movable_speed as i64),
            UseSpec::SpellShield(spec) => match spec {
                crate::SpellShieldSpec::Block { duration } => {
                    self.u64(21).u64(1).u64(duration as u64)
                }
                crate::SpellShieldSpec::Reflect { duration } => {
                    self.u64(21).u64(2).u64(duration as u64)
                }
            },
            UseSpec::Invisibility(spec) => self
                .u64(22)
                .u64(spec.effect.0 as u64)
                .u64(spec.fade_ticks as u64)
                .u64(spec.duration as u64)
                .int(spec.move_pct as i64)
                .int(spec.backstab_damage as i64)
                .u64(spec.break_ticks as u64)
                .int(spec.magic_barrier as i64)
                .flag(spec.phased)
                .flag(spec.ally_castable),
            UseSpec::Dust {
                radius,
                duration,
                linger,
                slow_pct,
                damage,
            } => self
                .u64(23)
                .int(radius as i64)
                .u64(duration as u64)
                .u64(linger as u64)
                .int(slow_pct as i64)
                .int(damage as i64),
            UseSpec::GemScan {
                active_radius,
                duration,
            } => self.u64(24).int(active_radius as i64).u64(duration as u64),
            UseSpec::Smoke {
                radius,
                break_radius,
                move_pct,
                ticks,
            } => self
                .u64(25)
                .int(radius as i64)
                .int(break_radius as i64)
                .int(move_pct as i64)
                .u64(ticks as u64),
            UseSpec::SoulRelease(spec) => self
                .u64(26)
                .int(spec.heal_per_second as i64)
                .int(spec.damage_per_second as i64)
                .u64(spec.current_hp_drain_pct as u64)
                .u64(spec.restoration_cut_pct as u64)
                .u64(spec.duration_ticks as u64)
                .u64(spec.heal_effect.0 as u64)
                .u64(spec.damage_effect.0 as u64)
                .u64(spec.ground_duration_ticks as u64)
                .int(spec.latch_range as i64)
                .int(spec.latch_vision as i64)
                .u64(spec.linger_vision_ticks as u64)
                .flag(spec.true_sight_and_vision),
            UseSpec::HolyLocket(spec) => self
                .u64(27)
                .int(spec.hp_per_charge as i64)
                .int(spec.mana_per_charge as i64)
                .int(spec.charge_radius as i64)
                .int(spec.active_heal_amp_pct as i64)
                .u64(spec.active_buff_ticks as u64)
                .u64(spec.recharge_ticks as u64),
            UseSpec::Bloodslinger(spec) => self
                .u64(28)
                .int(spec.speed as i64)
                .int(spec.radius as i64)
                .int(spec.impact_damage as i64)
                .int(spec.damage_per_second as i64)
                .int(spec.slow_min_pct as i64)
                .int(spec.slow_max_pct as i64)
                .u64(spec.debuff_ticks as u64),
            UseSpec::Manta => self.u64(29),
            UseSpec::UnholyToggle => self.u64(30),
            UseSpec::Transmute => self.u64(31),
            UseSpec::Dominate { overlord } => self.u64(32).flag(overlord),
            UseSpec::Meteor {
                radius,
                impact_hp_pct,
            } => self.u64(33).int(radius as i64).int(impact_hp_pct as i64),
            UseSpec::StaticCharge => self.u64(34),
            UseSpec::RapierToggle => self.u64(35),
            UseSpec::NeutralActive => self.u64(36),
        }
    }

    const fn values(self, values: &[(&str, &[crate::Dec])]) -> Fnv {
        let mut fnv = self.u64(values.len() as u64);
        let mut at = 0;
        while at < values.len() {
            fnv = fnv.text(values[at].0).u64(values[at].1.len() as u64);
            let mut level = 0;
            while level < values[at].1.len() {
                fnv = fnv.int(values[at].1[level].0 as i64);
                level += 1;
            }
            at += 1;
        }
        fnv
    }
}

/// What an item is to a match: every field of its row but the words that
/// name it. Taking the row apart field by field makes a field added to
/// [`ItemDef`] fail to build here until it is digested too.
pub(crate) const fn item_digest(def: &ItemDef) -> u64 {
    let ItemDef {
        permanent,
        attack_break,
        auras,
        modifiers,
        limits,
        pickup,
        public_loot,
        public_placement,
        cooldown_in_inventory,
        proximity_cooldown,
        pickup_lifetime,
        reincarnation,
        expiry_recovery,
        id,
        key,
        cost,
        secret_shop,
        charges,
        max_charges,
        charge_restore_ticks,
        stack_limit,
        cast_charges,
        cooldown,
        shared_wait,
        mana_cost,
        health_cost,
        stock,
        breaks_on_damage,
        mode,
        mode_bonus,
        components,
        alternatives,
        carried,
        ranged,
        carried_levels,
        retired,
        aim,
        cast_range,
        behavior,
        pierce_uses_potency,
        values,
        spends,
        point,
        backswing,
        duration,
        channel_ms,
        mana_deficit,
        immediate,
        ignores_channel,
        unbuyable,
        kept_empty,
        ally_target,
        wait_key,
        // What it shares is digested as `wait_key`, which the group works out.
        wait_group: _,
        charge_recipes,
        take_range,
        effect,
        ally,
        lifetime,
        disassemble,
        on_attack,
        magic_block,
        echo_strike,
        spell_cast_proc,
        passive_true_sight,
        drops_on_death,
        death_charge,
        charge_barrier,
    } = *def;
    let fnv = Fnv::NEW
        .u64(id.0 as u64)
        .u64(item_identifier_digest(id.0))
        .text(key)
        .int(cost as i64)
        .u64(charges as u64)
        .u64(stack_limit as u64)
        .u64(cast_charges as u64)
        .u64(cooldown as u64)
        .flag(shared_wait)
        .int(mana_cost as i64)
        .int(health_cost as i64)
        .stock(stock)
        .u64(breaks_on_damage as u64)
        .attribute(mode)
        .int(mode_bonus as i64)
        .ids(components)
        .recipes(alternatives)
        .carried(carried);
    let fnv = fnv.u64(match disassemble {
        DisassembleRule::Window => 0,
        DisassembleRule::Always => 1,
        DisassembleRule::Never => 2,
    });
    let fnv = match ranged {
        None => fnv.u64(0),
        Some(ranged) => fnv.u64(1).carried(ranged),
    };
    let spends = match spends {
        Spends::Nothing => 0,
        Spends::One => 1,
        Spends::All => 2,
    };
    let fnv = fnv
        .flag(retired)
        .aim(aim)
        .int(cast_range as i64)
        .u64(behavior.bits())
        .values(values)
        .u64(spends)
        .u64(point as u64)
        .u64(backswing as u64)
        .u64(duration as u64)
        .flag(mana_deficit)
        .flag(immediate)
        .flag(ignores_channel)
        .flag(unbuyable)
        .flag(secret_shop)
        .flag(kept_empty)
        .flag(ally_target)
        .effect(effect, id)
        .ally(ally)
        .u64(lifetime as u64);
    // What only a few items have adds to the digest only where it is: an item
    // without it digests as it did before the field was.
    let fnv = match permanent {
        Some(grant) => fnv.u64(0xD4).u64(grant.upgrade as u64).u64(grant.on as u64),
        None => fnv,
    };
    let fnv = match wait_key {
        None => fnv,
        Some(key) => fnv.u64(0xA1).u64(key.0 as u64),
    };
    let fnv = if pierce_uses_potency {
        fnv.u64(0xD0)
    } else {
        fnv
    };
    let fnv = match on_attack {
        None => fnv,
        Some(laid) => {
            let fnv = fnv
                .u64(0xB1)
                .u64(laid.effect.0 as u64)
                .u64(laid.ticks as u64)
                .fixed(laid.armor)
                .int(laid.dps as i64)
                .u64(laid.beat_ticks as u64)
                .int(laid.slow_pct as i64)
                .int(laid.ranged_slow_pct as i64)
                .int(laid.restoration_cut_pct as i64)
                .u64(laid.affects as u64)
                .flag(laid.pierces_immunity);
            let fnv = if laid.by_illusions
                || laid.armor_uses_potency
                || laid.melee_slow_uses_potency
                || laid.ranged_slow_uses_potency
                || laid.restoration_uses_potency
            {
                fnv.u64(0xD1)
                    .flag(laid.by_illusions)
                    .flag(laid.armor_uses_potency)
                    .flag(laid.melee_slow_uses_potency)
                    .flag(laid.ranged_slow_uses_potency)
                    .flag(laid.restoration_uses_potency)
            } else {
                fnv
            };
            if laid.attack_slow != 0
                || laid.ranged_attack_slow != 0
                || laid.attack_slow_uses_potency
                || laid.spell_amp_debuff_pct != 0
                || laid.spell_amp_debuff_uses_potency
                || laid.int_dps_milli != 0
                || laid.max_hp_dps_milli != 0
                || laid.lethal_dps
                || laid.true_strike_on_proc
                || laid.magic_resist_cut_pct != 0
                || laid.magic_resist_cut_ticks != 0
                || laid.magic_resist_cut_effect.is_some()
                || laid.magic_resist_cut_uses_potency
                || laid.mana_burn != 0
                || laid.mana_burn_uses_potency
                || laid.damage_per_burn_milli != 0
                || laid.kill_stack_damage != 0
                || laid.assist_stack_damage != 0
                || laid.max_stack_damage != 0
            {
                let mr_effect = match laid.magic_resist_cut_effect {
                    Some(effect) => effect.0 as u64 + 1,
                    None => 0,
                };
                fnv.u64(0xD2)
                    .int(laid.attack_slow as i64)
                    .int(laid.ranged_attack_slow as i64)
                    .flag(laid.attack_slow_uses_potency)
                    .int(laid.spell_amp_debuff_pct as i64)
                    .flag(laid.spell_amp_debuff_uses_potency)
                    .int(laid.int_dps_milli as i64)
                    .int(laid.max_hp_dps_milli as i64)
                    .flag(laid.lethal_dps)
                    .flag(laid.true_strike_on_proc)
                    .int(laid.magic_resist_cut_pct as i64)
                    .u64(laid.magic_resist_cut_ticks as u64)
                    .u64(mr_effect)
                    .flag(laid.magic_resist_cut_uses_potency)
                    .int(laid.mana_burn as i64)
                    .flag(laid.mana_burn_uses_potency)
                    .int(laid.damage_per_burn_milli as i64)
                    .int(laid.kill_stack_damage as i64)
                    .int(laid.assist_stack_damage as i64)
                    .int(laid.max_stack_damage as i64)
            } else {
                fnv
            }
        }
    };
    let fnv = match magic_block {
        None => fnv,
        Some(block) => fnv
            .u64(0xAF)
            .int(block.amount as i64)
            .int(block.min_damage as i64),
    };
    let fnv = if take_range == 0 {
        fnv
    } else {
        fnv.u64(0xA2).int(take_range as i64)
    };
    let mut fnv = fnv;
    let mut at = 0;
    while at < charge_recipes.len() {
        fnv = fnv.u64(0xA3).ids(charge_recipes[at]);
        at += 1;
    }
    if !limits.droppable || !limits.sellable || !limits.killable || !limits.backpack {
        fnv = fnv
            .u64(0xA4)
            .flag(limits.droppable)
            .flag(limits.sellable)
            .flag(limits.killable)
            .flag(limits.backpack);
    }
    if cooldown_in_inventory {
        fnv = fnv.u64(0xAA);
    }
    if matches!(pickup, crate::PickupEligibility::RealHero) {
        fnv = fnv.u64(0xAD).u64(1);
    }
    if public_placement {
        fnv = fnv.u64(0xAC);
    }
    if public_loot {
        fnv = fnv.u64(0xA8);
    }
    if pickup_lifetime > 0 {
        fnv = fnv.u64(0xA5).u64(pickup_lifetime as u64);
    }
    if let Some(delay) = reincarnation {
        fnv = fnv.u64(0xA6).u64(delay as u64);
    }
    if let Some(recovery) = expiry_recovery {
        fnv = fnv
            .u64(0xA7)
            .u64(recovery.ticks as u64)
            .int(recovery.health_pct as i64)
            .int(recovery.mana_pct as i64);
    }
    if let Some(passive) = attack_break {
        fnv = fnv
            .u64(0xE2)
            .u64(passive.ticks as u64)
            .carried(passive.broken);
    }
    if !auras.is_empty() {
        fnv = fnv.u64(0xE0).u64(auras.len() as u64);
        let mut at = 0;
        while at < auras.len() {
            fnv = fnv.item_aura(auras[at]);
            at += 1;
        }
    }
    if !modifiers.is_empty() {
        fnv = fnv.u64(0xE1).u64(modifiers.len() as u64);
        let mut at = 0;
        while at < modifiers.len() {
            fnv = fnv.item_modifier(modifiers[at]);
            at += 1;
        }
    }
    if !carried_levels.is_empty() {
        fnv = fnv.u64(0xD9).u64(carried_levels.len() as u64);
        let mut at = 0;
        while at < carried_levels.len() {
            fnv = fnv.carried(carried_levels[at]);
            at += 1;
        }
    }
    if channel_ms != 0
        && (channel_ms as u64) * (crate::rules::TICKS_PER_SECOND as u64) != (duration as u64) * 1000
    {
        fnv = fnv.u64(0xDA).u64(channel_ms as u64);
    }
    if let Some(crate::ProximityCooldown { radius, accel_pct }) = proximity_cooldown {
        fnv = fnv.u64(0xEE).int(radius as i64).int(accel_pct as i64);
    }
    if max_charges > 0 || charge_restore_ticks > 0 {
        fnv = fnv
            .u64(0xEF)
            .u64(max_charges as u64)
            .u64(charge_restore_ticks as u64);
    }
    if let Some(echo) = echo_strike {
        fnv = fnv
            .u64(0xF4)
            .u64(echo.cooldown_ticks as u64)
            .int(echo.slow_pct as i64)
            .int(echo.attack_slow as i64)
            .u64(echo.slow_ticks as u64);
    }
    if let Some(proc_spec) = spell_cast_proc {
        fnv = fnv
            .u64(0xF5)
            .u64(proc_spec.enemy_effect.0 as u64)
            .int(proc_spec.enemy_damage as i64)
            .int(proc_spec.enemy_slow_pct as i64)
            .u64(proc_spec.enemy_slow_ticks as u64)
            .u64(proc_spec.enemy_cooldown as u64)
            .int(proc_spec.ally_heal as i64)
            .int(proc_spec.ally_haste_pct as i64)
            .u64(proc_spec.ally_haste_ticks as u64)
            .u64(proc_spec.ally_cooldown as u64);
    }
    if passive_true_sight != 0 {
        fnv = fnv.u64(0xF6).int(passive_true_sight as i64);
    }
    if drops_on_death {
        fnv = fnv.u64(0xF7);
    }
    if let Some(dc) = death_charge {
        fnv = fnv
            .u64(0xF8)
            .int(dc.radius as i64)
            .u64(dc.initial_charges as u64)
            .u64(dc.additional_charges as u64);
    }
    if let Some(cb) = charge_barrier {
        fnv = fnv
            .u64(0xF9)
            .u64(cb.max_charges as u64)
            .u64(cb.recharge_ticks as u64)
            .int(cb.barrier_per_stack as i64)
            .int(cb.max_barrier as i64)
            .u64(cb.duration_ticks as u64)
            .u64(cb.move_speed_pct as u64);
    }
    fnv.0
}
