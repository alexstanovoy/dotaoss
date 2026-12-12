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

    /// Whether a shop of a match on it sells every one of `parts`. A purchase whose plan takes a
    /// part past the catalogue (Falcon Blade in the first 98 items lacks its recipe) is refused
    /// before anything is placed, paid for or taken off a shelf.
    pub fn sells_every(self, parts: &[ItemId]) -> bool {
        parts.iter().all(|part| self.sold(*part).is_some())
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

/// Folds each element of a slice into `fnv` in `const fn` context.
macro_rules! fnv_each {
    ($fnv:expr, $slice:expr, |$h:ident, $el:ident| $step:expr) => {{
        let (mut $h, slice, mut at) = ($fnv, $slice, 0);
        while at < slice.len() {
            let $el = &slice[at];
            $h = $step;
            at += 1;
        }
        $h
    }};
}

/// Digests a slice length followed by each element.
macro_rules! fnv_slice {
    ($fnv:expr, $slice:expr, |$h:ident, $el:ident| $step:expr) => {{
        let slice = $slice;
        fnv_each!($fnv.u64(slice.len() as u64), slice, |$h, $el| $step)
    }};
}

/// Chains typed field digests onto an `Fnv` accumulator.
macro_rules! digest_fields {
    ($fnv:expr $(,)?) => { $fnv };
    ($fnv:expr, int $v:expr $(, $($r:tt)*)?) => { digest_fields!($fnv.int($v as i64) $(, $($r)*)?) };
    ($fnv:expr, u64 $v:expr $(, $($r:tt)*)?) => { digest_fields!($fnv.u64($v as u64) $(, $($r)*)?) };
    ($fnv:expr, id $v:expr $(, $($r:tt)*)?) => { digest_fields!($fnv.u64($v.0 as u64) $(, $($r)*)?) };
    ($fnv:expr, opt_id $v:expr $(, $($r:tt)*)?) => {
        digest_fields!($fnv.u64(match $v { Some(e) => e.0 as u64 + 1, None => 0 }) $(, $($r)*)?)
    };
    ($fnv:expr, flag $v:expr $(, $($r:tt)*)?) => { digest_fields!($fnv.flag($v) $(, $($r)*)?) };
    ($fnv:expr, fixed $v:expr $(, $($r:tt)*)?) => { digest_fields!($fnv.fixed($v) $(, $($r)*)?) };
    ($fnv:expr, odds $v:expr $(, $($r:tt)*)?) => { digest_fields!($fnv.odds($v) $(, $($r)*)?) };
    ($fnv:expr, text $v:expr $(, $($r:tt)*)?) => { digest_fields!($fnv.text($v) $(, $($r)*)?) };
    ($fnv:expr, levels $v:expr $(, $($r:tt)*)?) => { digest_fields!($fnv.levels(&$v) $(, $($r)*)?) };
    ($fnv:expr, $m:ident($($a:expr),*) $(, $($r:tt)*)?) => { digest_fields!($fnv.$m($($a),*) $(, $($r)*)?) };
}

macro_rules! is_set {
    (int $v:expr) => {
        $v != 0
    };
    (u64 $v:expr) => {
        $v != 0
    };
    (flag $v:expr) => {
        $v
    };
    (opt_id $v:expr) => {
        $v.is_some()
    };
}

/// Emits `$tag` followed by all fields when any field is non-zero / true / `Some`.
macro_rules! digest_if_any {
    ($fnv:expr, $tag:literal, [$($k:ident $v:expr),+ $(,)?]) => {
        if $(is_set!($k $v))||+ { digest_fields!($fnv.u64($tag), $($k $v),+) } else { $fnv }
    };
}

/// Exhaustively matches an enum, digesting each variant's tag and fields.
macro_rules! digest_enum {
    ($fnv:expr, $val:expr, $($ty:ident)::+ { $($arms:tt)* }) => {
        digest_enum!(@arms $fnv, $val, [$($ty)::+], [], $($arms)*)
    };
    (@arms $fnv:expr, $val:expr, [$($ty:ident)::+], [$($out:tt)*] $(,)?) => {
        match $val { $($out)* }
    };
    (@arms $fnv:expr, $val:expr, [$($ty:ident)::+], [$($out:tt)*], $v:ident => $tag:literal $(, $($r:tt)*)?) => {
        digest_enum!(@arms $fnv, $val, [$($ty)::+], [$($out)* $($ty)::+::$v => $fnv.u64($tag),] $(, $($r)*)?)
    };
    (@arms $fnv:expr, $val:expr, [$($ty:ident)::+], [$($out:tt)*], $v:ident ($($tag:literal),+) { $($k:ident $f:ident),+ $(,)? } $(, $($r:tt)*)?) => {
        digest_enum!(@arms $fnv, $val, [$($ty)::+], [
            $($out)* $($ty)::+::$v { $($f),+ } => digest_fields!($fnv$(.u64($tag))+, $($k $f),+),
        ] $(, $($r)*)?)
    };
    (@arms $fnv:expr, $val:expr, [$($ty:ident)::+], [$($out:tt)*], $v:ident ($tag:literal, $s:ident) [$($k:ident $e:expr),+ $(,)?] $(, $($r:tt)*)?) => {
        digest_enum!(@arms $fnv, $val, [$($ty)::+], [
            $($out)* $($ty)::+::$v($s) => digest_fields!($fnv.u64($tag), $($k $e),+),
        ] $(, $($r)*)?)
    };
    (@arms $fnv:expr, $val:expr, [$($ty:ident)::+], [$($out:tt)*], custom $pat:pat => $e:expr $(, $($r:tt)*)?) => {
        digest_enum!(@arms $fnv, $val, [$($ty)::+], [$($out)* $pat => $e,] $(, $($r)*)?)
    };
}

/// Exhaustively destructures a struct and digests every field in declaration order.
/// Adding a field to the struct fails to compile until it is added here.
macro_rules! digest_struct {
    ($fnv:expr, $val:expr, $ty:path { $($body:tt)* }) => {
        digest_struct!(@collect $fnv, $val, $ty, [], [], $($body)*)
    };
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*] $(,)?) => {{
        let $ty { $($b)* } = $val;
        let mut h = $fnv;
        $(h = digest_struct!(@step h, $s);)*
        h
    }};
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*], skip $f:ident $(, $($r:tt)*)?) => {
        digest_struct!(@collect $fnv, $val, $ty, [$($b)* $f: _,], [$($s)*] $(, $($r)*)?)
    };
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*], $k:ident [$($f:ident),+ $(,)?] $(, $($r:tt)*)?) => {
        digest_struct!(@collect $fnv, $val, $ty, [$($b)* $($f,)+], [$($s)* $(($k $f))+] $(, $($r)*)?)
    };
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*], nz [$($tag:literal => $f:ident),+ $(,)?] $(, $($r:tt)*)?) => {
        digest_struct!(@collect $fnv, $val, $ty, [$($b)* $($f,)+], [$($s)* $((nz $tag $f))+] $(, $($r)*)?)
    };
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*], nz $tag:literal => [$($f:ident),+ $(,)?] $(, $($r:tt)*)?) => {
        digest_struct!(@collect $fnv, $val, $ty, [$($b)* $($f,)+], [$($s)* (nz_multi $tag [$($f),+])] $(, $($r)*)?)
    };
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*], nz $tag:literal => $f:ident $(, $($r:tt)*)?) => {
        digest_struct!(@collect $fnv, $val, $ty, [$($b)* $f,], [$($s)* (nz $tag $f)] $(, $($r)*)?)
    };
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*], when $tag:literal => $f:ident $(, $($r:tt)*)?) => {
        digest_struct!(@collect $fnv, $val, $ty, [$($b)* $f,], [$($s)* (when $tag $f)] $(, $($r)*)?)
    };
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*], some $tag:literal => $f:ident |$h:ident, $p:pat_param| $e:expr $(, $($r:tt)*)?) => {
        digest_struct!(@collect $fnv, $val, $ty, [$($b)* $f,], [$($s)* (some $tag $f |$h, $p| $e)] $(, $($r)*)?)
    };
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*], opt $f:ident |$h:ident, $p:pat_param| $e:expr $(, $($r:tt)*)?) => {
        digest_struct!(@collect $fnv, $val, $ty, [$($b)* $f,], [$($s)* (opt $f |$h, $p| $e)] $(, $($r)*)?)
    };
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*], slice $tag:literal => $f:ident |$h:ident, $el:ident| $e:expr $(, $($r:tt)*)?) => {
        digest_struct!(@collect $fnv, $val, $ty, [$($b)* $f,], [$($s)* (slice $tag $f |$h, $el| $e)] $(, $($r)*)?)
    };
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*], group [$($f:ident),+ $(,)?] => |$h:ident| $e:expr $(, $($r:tt)*)?) => {
        digest_struct!(@collect $fnv, $val, $ty, [$($b)* $($f,)+], [$($s)* (custom |$h| $e)] $(, $($r)*)?)
    };
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*], $f:ident => |$h:ident| $e:expr $(, $($r:tt)*)?) => {
        digest_struct!(@collect $fnv, $val, $ty, [$($b)* $f,], [$($s)* (custom |$h| $e)] $(, $($r)*)?)
    };
    (@collect $fnv:expr, $val:expr, $ty:path, [$($b:tt)*], [$($s:tt)*], $f:ident : $k:ident $(, $($r:tt)*)?) => {
        digest_struct!(@collect $fnv, $val, $ty, [$($b)* $f,], [$($s)* ($k $f)] $(, $($r)*)?)
    };

    (@step $h:ident, (nz $tag:literal $f:ident)) => { if $f == 0 { $h } else { $h.u64($tag).int($f as i64) } };
    (@step $h:ident, (nz_multi $tag:literal [$($f:ident),+])) => {
        if $($f == 0)&&+ { $h } else { $h.u64($tag)$(.int($f as i64))+ }
    };
    (@step $h:ident, (when $tag:literal $f:ident)) => { if $f { $h.u64($tag) } else { $h } };
    (@step $h:ident, (some $tag:literal $f:ident |$hh:ident, $p:pat_param| $e:expr)) => {
        match $f { None => $h, Some($p) => { let $hh = $h.u64($tag); $e } }
    };
    (@step $h:ident, (opt $f:ident |$hh:ident, $p:pat_param| $e:expr)) => {
        match $f { None => $h.u64(0), Some($p) => { let $hh = $h.u64(1); $e } }
    };
    (@step $h:ident, (slice $tag:literal $f:ident |$hh:ident, $el:ident| $e:expr)) => {
        if $f.is_empty() { $h } else { fnv_slice!($h.u64($tag), $f, |$hh, $el| $e) }
    };
    (@step $h:ident, (custom |$hh:ident| $e:expr)) => {{ let $hh = $h; $e }};
    (@step $h:ident, (int $f:ident)) => { $h.int($f as i64) };
    (@step $h:ident, (u64 $f:ident)) => { $h.u64($f as u64) };
    (@step $h:ident, ($m:ident $f:ident)) => { $h.$m($f) };
}

/// FNV-1a, written to by value so it runs at compile time. A digest left
/// unused is a field left out of it.
#[derive(Clone, Copy)]
#[must_use]
pub(crate) struct Fnv(pub(crate) u64);

impl Fnv {
    pub(crate) const NEW: Fnv = Fnv(0xcbf2_9ce4_8422_2325);

    const fn bytes(self, bytes: &[u8]) -> Fnv {
        let (mut hash, mut at) = (self.0, 0);
        while at < bytes.len() {
            hash ^= bytes[at] as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
            at += 1;
        }
        Fnv(hash)
    }

    pub(crate) const fn u64(self, value: u64) -> Fnv {
        self.bytes(&value.to_le_bytes())
    }

    const fn int(self, value: i64) -> Fnv {
        self.u64(value as u64)
    }

    const fn flag(self, value: bool) -> Fnv {
        self.u64(value as u64)
    }

    /// A string, closed by its length so two strings never run together.
    pub(crate) const fn text(self, text: &str) -> Fnv {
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
        fnv_slice!(self, ids, |h, id| h.u64(id.0 as u64))
    }

    const fn recipes(self, recipes: &[Recipe<'_>]) -> Fnv {
        fnv_slice!(self, recipes, |h, r| h.ids(r.parts).attribute(r.mode))
    }

    const fn levels(self, values: &[i32]) -> Fnv {
        fnv_each!(self, values, |h, v| h.int(*v as i64))
    }

    const fn buff_stats(self, stats: &[(crate::Stat, [i32; 4])]) -> Fnv {
        fnv_each!(self, stats, |h, row| h.u64(row.0 as u64).levels(&row.1))
    }

    const fn values(self, values: &[(&str, &[crate::Dec])]) -> Fnv {
        fnv_slice!(self, values, |h, row| {
            fnv_slice!(h.text(row.0), row.1, |h, d| h.int(d.0 as i64))
        })
    }

    const fn stock(self, value: Option<Stock>) -> Fnv {
        match value {
            None => self.u64(0),
            Some(s) => {
                let h = digest_fields!(self, u64 1, u64 s.initial, u64 s.max, u64 s.restock_ticks);
                // A shelf stocked from the start digests as one before shelves could open later.
                if s.opens_ticks == 0 {
                    h
                } else {
                    h.u64(0xAE).u64(s.opens_ticks as u64)
                }
            }
        }
    }

    pub(crate) const fn carried(self, value: Carried) -> Fnv {
        // What carries none of a later stat digests as it did before the stat was.
        digest_struct!(self, value, Carried {
            attributes: attributes,
            int [move_speed, lace_speed, damage, attack_speed],
            armor: fixed,
            int [hp, mana],
            fixed [hp_regen, mana_regen],
            int [damage_to_creeps, base_attack_speed_pct],
            odds [evasion, pierce],
            pierce_damage: int,
            pierce_unique: flag,
            int [melee_range, mana_pct, magic_resist_bp, lifesteal_pct, spell_lifesteal_pct],
            nz [
                0xB0 => aoe_bonus, 0xC0 => move_speed_pct, 0xC1 => slow_resist_bp, 0xC2 => restoration_amp_bp,
                0xC3 => spell_amp_pct, 0xC4 => mana_regen_amp_pct, 0xC5 => status_resist_bp, 0xC6 => mana_cost_cut_bp,
                0xC7 => cast_speed_pct, 0xC8 => cast_range_bonus, 0xC9 => cooldown_cut_bp, 0xCA => ranged_range,
                0xCB => max_hp_regen_bp, 0xCC => missing_hp_regen_bp,
            ],
            strikes => |h| if strikes.is_empty() { h } else { h.u64(0xCD).strikes(strikes) },
            some 0xCE => damage_block |h, b| digest_fields!(h, odds b.chance, int b.amount),
            skip damage_blocks,
            nz [
                0xD5 => flat_move_speed, 0xD6 => night_vision, 0xD7 => base_damage_pct,
                0xD8 => hp_pct, 0xDB => attack_heal,
            ],
            nz 0xDC => [attack_return_hero, attack_return_creep],
            nz [
                0xDE => roll_count, 0xDF => max_damage, 0xE3 => attack_return_pct,
                0xFA => projectile_speed_bonus, 0xFB => kill_stack_cap, 0xFC => bonus_gpm,
            ],
            nz 0xFD => [primary_stat, primary_stat_universal],
            nz [0xFE => bonus_potency_pct, 0xFF => debuff_amp_pct],
            nz 0x100 => [attack_magic_damage, incoming_damage_pct],
            nz 0x101 => [bat_reduce_pct, intelligence_pct, vision_reduce_pct],
            nz 0x102 => knockback_resist_bp,
            group [outgoing_damage_pct, aoe_pct, unobstructed] => |h|
                digest_if_any!(h, 0x103, [int outgoing_damage_pct, int aoe_pct, flag unobstructed]),
            nz 0x104 => outgoing_heal_amp_bp,
            nz 0x10E => [attack_speed_pct, cast_time_reduction_pct],
            nz 0x111 => all_knockback_resist_bp,
            when 0x117 => unique,
        })
    }

    /// An item's strikes, each by a tag of its kind and its numbers.
    const fn strikes(self, strikes: &[Strike]) -> Fnv {
        fnv_slice!(self, strikes, |h, strike| digest_enum!(h, *strike, Strike {
            Crit(1) { int chance_pct, levels mult_pct, flag magic, u64 targets },
            Bash(2) { int chance_pct, levels damage, levels stun_ms, id effect, u64 rolls_at, u64 lands_on },
            Cleave(3) { int hero_pct, int creep_pct, int start_radius, int end_radius, int distance },
            Chain(4) { int chance_pct, int damage, u64 strikes, int radius, int delay_ms, int wait_ms },
            Split(5) { int chance_pct, u64 count, int range_bonus, int angle, int base_damage, int pct },
            // A neutral's own strikes: no item carries one.
            custom Strike::Disarm { .. } | Strike::Break { .. } | Strike::Lay { .. }
                | Strike::Splash { .. } | Strike::Petrify { .. } =>
                panic!("an item carries a strike of a neutral's own"),
        }))
    }

    const fn mend(self, value: Mend) -> Fnv {
        digest_struct!(self, value, Mend {
            pool => |h| h.u64(match pool { Pool::Health => 0, Pool::Mana => 1 }),
            total: int, ticks: u64, flag [eats_a_tree, breaks],
        })
    }

    const fn item_aura(self, aura: crate::ItemAura) -> Fnv {
        digest_struct!(self, aura, crate::ItemAura {
            u64 [index, whom, reaches],
            radius: int,
            opt health_below_pct |h, threshold| h.int(threshold as i64),
        })
    }

    const fn item_modifier(self, value: crate::ItemModifier) -> Fnv {
        digest_struct!(self, value, crate::ItemModifier {
            effect => |h| h.u64(effect.0 as u64),
            ticks: u64, priority: int, pierces_immunity: flag,
            buff => |h| h.buff_stats(&buff.stats),
            some 0xE4 => ranged_buff |h, rb| h.buff_stats(&rb.stats),
            slice 0xE5 => duration_tiers |h, t| h.u64(*t as u64),
            when 0xB9 => potent_ticks,
            when 0xE6 => debuff_immune,
            some 0xE7 => control |h, ctrl| h.u64(ctrl as u64),
            some 0xE8 => hex_movespeed |h, ms| h.int(ms as i64),
            when 0xE9 => continuous_dispel,
            nz 0xEA => damage_burn_end_pct,
            some 0xEB => active_damage_block |h, crate::ActiveBlock { flat, caster_max_hp_bp, ranged_penalty }|
                digest_fields!(h, int flat, int caster_max_hp_bp, int ranged_penalty),
            nz 0xEC => temp_mana,
            slice 0xED => supersedes |h, e| h.u64(e.0 as u64),
            opt barrier |h, crate::ItemBarrier { kind, amount }| digest_fields!(h, u64 kind, int amount),
            when 0xB8 => basic_dispel,
            opt buff_family |h, e| h.u64(e.0 as u64),
            slice 0xB7 => superseded_by |h, e| h.u64(e.0 as u64),
            stacking: flag,
            emitters => |h| fnv_slice!(h, emitters, |h, a| h.item_aura(*a)),
            opt ethereal_pct |h, pct| h.int(pct as i64),
            opt movement_steal |h, crate::MovementSteal { period, radius, debuff, buff }|
                digest_fields!(h, u64 period, int radius, u64 debuff, u64 buff),
            opt lockout_family |h, e| h.u64(e.0 as u64),
            opt restoration |h, crate::RestorationAura { passive_cut_pct, active_redirect_pct, active }|
                digest_fields!(h, int passive_cut_pct, int active_redirect_pct, u64 active),
            opt collection_period |h, p| h.u64(p as u64),
            opt pulse |h, crate::DamagePulse { damage, illusion_damage, kind, period }|
                digest_fields!(h, int damage, int illusion_damage, u64 kind, u64 period),
            some 0x109 => delta |h, d| h
                .int(d.move_speed as i64)
                .int(d.move_speed_pct as i64)
                .int(d.attack_speed as i64)
                .int(d.armor_tenths as i64)
                .int(d.move_speed_bp as i64)
                .int(d.total_armor_pct as i64),
            flags => |h| if flags.0 == 0 { h } else { h.u64(0x10A).u64(flags.0 as u64) },
            nz 0x10B => unslowable_ticks,
            when 0x10C => fixed_duration,
            when 0x10D => requires_active_item,
            when 0x114 => reveals_invis,
        })
    }

    const fn support(self, value: crate::AreaSupport) -> Fnv {
        digest_struct!(self, value, crate::AreaSupport {
            int [radius, health, mana], dispel_self: flag, u64 [reaches, lockout_margin, lockout_scope],
            opt lockout |h, idx| h.u64(idx as u64),
            grants => |h| fnv_slice!(h, grants, |h, g| h.u64(*g as u64)),
            slice 0xDD => self_grants |h, g| h.u64(*g as u64),
            widens_radius => |h| if widens_radius { h } else { h.u64(0x107) },
            when 0x108 => affects_invulnerable,
        })
    }

    const fn on_attack(self, on_attack: crate::OnAttack) -> Fnv {
        let crate::OnAttack {
            effect,
            ticks,
            armor,
            dps,
            beat_ticks,
            slow_pct,
            ranged_slow_pct,
            restoration_cut_pct,
            affects,
            building_effectiveness_pct,
            pierces_immunity,
            by_illusions,
            armor_uses_potency,
            melee_slow_uses_potency,
            ranged_slow_uses_potency,
            restoration_uses_potency,
            attack_slow,
            ranged_attack_slow,
            attack_slow_uses_potency,
            spell_amp_debuff_pct,
            spell_amp_debuff_uses_potency,
            int_dps_milli,
            max_hp_dps_milli,
            lethal_dps,
            physical_dps,
            true_strike_on_proc,
            magic_resist_cut_pct,
            magic_resist_cut_ticks,
            magic_resist_cut_effect,
            magic_resist_cut_uses_potency,
            magic_resist_cut_by_illusions,
            mana_burn,
            mana_burn_uses_potency,
            damage_per_burn_milli,
            kill_stack_damage,
            assist_stack_damage,
            max_stack_damage,
        } = on_attack;
        let h = digest_fields!(
            self, u64 0xB1, id effect, u64 ticks, fixed armor,
            int dps, u64 beat_ticks, int slow_pct, int ranged_slow_pct,
            int restoration_cut_pct, u64 affects, flag pierces_immunity
        );
        let h = digest_if_any!(h, 0xD1, [
            flag by_illusions, flag armor_uses_potency, flag melee_slow_uses_potency,
            flag ranged_slow_uses_potency, flag restoration_uses_potency,
        ]);
        let h = digest_if_any!(h, 0xD2, [
            int attack_slow, int ranged_attack_slow, flag attack_slow_uses_potency,
            int spell_amp_debuff_pct, flag spell_amp_debuff_uses_potency,
            int int_dps_milli, int max_hp_dps_milli, flag lethal_dps, flag physical_dps,
            flag true_strike_on_proc, int magic_resist_cut_pct,
            u64 magic_resist_cut_ticks, opt_id magic_resist_cut_effect,
            flag magic_resist_cut_uses_potency, int mana_burn,
            flag mana_burn_uses_potency, int damage_per_burn_milli,
            int kill_stack_damage, int assist_stack_damage, int max_stack_damage,
        ]);
        let h = digest_if_any!(h, 0xD3, [flag magic_resist_cut_by_illusions]);
        digest_if_any!(h, 0x115, [int building_effectiveness_pct])
    }

    const fn neutral_active(self, active: crate::NeutralActive, item: ItemId) -> Self {
        use crate::NeutralActive::*;

        // The original dispatch is already represented by the digest of the item ID.
        if matches!(
            (item.0, active),
            (168, GoldMark)
                | (171, RegenZone)
                | (172, Forage)
                | (175, Leap)
                | (182, Push)
                | (185, Pollen)
                | (186, Projectile)
                | (193, RestoreMana)
                | (210, MeteorBlink)
                | (211, DispelBlink)
                | (215, AreaDispel)
                | (220, Summon)
                | (221, Illusion)
        ) {
            self
        } else {
            self.u64(0x112).u64(active as u64)
        }
    }

    const fn neutral_passive(self, passive: Option<crate::NeutralPassive>, item: ItemId) -> Self {
        use crate::{NeutralAttack, NeutralCast, NeutralPassive::*};

        // Keep the original item digests for the passives selected by ID before the refactor.
        let original = match item.0 {
            183 => Some(RegeneratingBarrier),
            189 => Some(OnAttack {
                effect: NeutralAttack::Splash,
                waits: true,
            }),
            190 => Some(Counterattack),
            192 => Some(OnCast(NeutralCast::RestoreMana)),
            201 => Some(OnCast(NeutralCast::HealOnRestoration)),
            203 => Some(Lightning),
            207 => Some(OnAttack {
                effect: NeutralAttack::HitCounter,
                waits: false,
            }),
            208 => Some(OnAttack {
                effect: NeutralAttack::Bleed,
                waits: true,
            }),
            213 => Some(OnAttack {
                effect: NeutralAttack::Silence,
                waits: true,
            }),
            215 => Some(OnAttack {
                effect: NeutralAttack::ManaDamage,
                waits: false,
            }),
            217 => Some(OnCast(NeutralCast::SpendHealth)),
            219 => Some(Trample),
            _ => None,
        };
        let (kind, effect, waits) = neutral_passive_fields(passive);
        let (original_kind, original_effect, original_waits) = neutral_passive_fields(original);
        if kind == original_kind && effect == original_effect && waits == original_waits {
            self
        } else {
            self.u64(0x113).u64(kind).u64(effect).flag(waits)
        }
    }

    /// What a use does, each kind under a tag of its own.
    const fn effect(self, value: UseSpec, item: ItemId) -> Fnv {
        digest_enum!(self, value, UseSpec {
            None => 0,
            custom UseSpec::Mend(mend) => self.u64(1).mend(mend),
            PlantTree(2) { u64 ticks },
            FellTree => 3,
            custom UseSpec::Ward { units, ticks } => {
                let h = digest_fields!(self, u64 4, u64 units[0].kind(), u64 ticks);
                // The canonical singleton is already identified by the item's own id.
                // Every other selection includes its ordered, unforgeable definition keys.
                if units.len() > 1 || units[0].level() != 0 || units[0].source_item().0 != item.0 {
                    fnv_slice!(h.u64(0xAB), units, |h, u| digest_fields!(h, u64 u.source_item().0, u64 u.level()))
                } else { h }
            },
            Dispense => 5,
            Teleport(6, s) [int s.min_distance, int s.max_distance, int s.sight_radius],
            SwitchMode => 7,
            Phase(8) { int pct, int ranged_pct, u64 ticks },
            custom UseSpec::Blink { range, on_land } => {
                let h = self.u64(9).int(range as i64);
                match on_land {
                    None => h,
                    Some(land) => digest_enum!(h, land, crate::BlinkLand {
                        Restore(0xF1) { int heal, int mana },
                        Swift(0xF2) { int move_pct, int bonus_agi, u64 ticks },
                        Overwhelming(0xF3) {
                            int radius, int damage_base, int pct_instant, int pct_dot,
                            int move_slow, int attack_slow, u64 ticks
                        },
                    }),
                }
            },
            Restore(10) { int hp_per_charge, int mana_per_charge, int charge_radius },
            Replenish(11) { int mana },
            Grenade(12, g) [
                int g.speed, int g.radius, int g.impact_damage,
                int g.damage_per_second, int g.slow_pct, u64 g.debuff_ticks
            ],
            Bottle(13, d) [int d.health, int d.mana, u64 d.ticks, int d.range],
            Eat(14) { int health, int mana },
            Refresh(15) { flag items },
            Ethereal(15) { u64 ticks, int magic_pct },
            GrisGris => 16,
            TargetNuke(17) { int damage, u64 kind, flag kills_illusions, int heal_pct },
            Purge(18, s) [
                u64 s.enemy_ticks, u64 s.enemy_rate, u64 s.ally_ticks, int s.ally_speed_pct,
                u64 s.ally_rate, flag s.allow_ally, int s.radius
            ],
            custom UseSpec::ForcePush(kind) => digest_enum!(self, kind, crate::ForceKind {
                Force(19, 1) { int push_length, u64 push_ticks, int enemy_range, flag breaks_leash },
                Pike(19, 2) {
                    int push_length, int enemy_length, u64 push_ticks, u64 enemy_push_ticks,
                    int enemy_range, u64 max_attacks, int bonus_attack_speed, u64 buff_ticks, flag breaks_leash
                },
                Harpoon(19, 3) { u64 pull_ticks, int pull_distance_pct, int min_distance, int max_distance },
            }),
            Cyclone(20) { u64 ticks, int drop_damage, flag ally_castable, int movable_speed },
            custom UseSpec::SpellShield(spec) => digest_enum!(self, spec, crate::SpellShieldSpec {
                Block(21, 1) { u64 duration },
                Reflect(21, 2) { u64 duration },
            }),
            Invisibility(22, s) [
                id s.effect, u64 s.fade_ticks, u64 s.duration, int s.move_pct, int s.backstab_damage,
                u64 s.break_ticks, int s.magic_barrier, flag s.phased, flag s.ally_castable
            ],
            Dust(23) { int radius, u64 duration, u64 linger, int slow_pct, int damage },
            GemScan(24) { int active_radius, u64 duration },
            Smoke(25) { int radius, int break_radius, int move_pct, u64 ticks },
            SoulRelease(26, s) [
                int s.heal_per_second, int s.damage_per_second, u64 s.current_hp_drain_pct,
                u64 s.restoration_cut_pct, u64 s.duration_ticks, id s.heal_effect, id s.damage_effect,
                u64 s.ground_duration_ticks, int s.latch_range, int s.latch_vision,
                u64 s.linger_vision_ticks, flag s.true_sight_and_vision
            ],
            HolyLocket(27, s) [
                int s.hp_per_charge, int s.mana_per_charge, int s.charge_radius,
                int s.active_heal_amp_pct, u64 s.active_buff_ticks, u64 s.recharge_ticks
            ],
            Bloodslinger(28, s) [
                int s.speed, int s.radius, int s.impact_damage, int s.damage_per_second,
                int s.slow_min_pct, int s.slow_max_pct, u64 s.debuff_ticks
            ],
            Manta => 29, UnholyToggle => 30, Transmute => 31,
            Dominate(32) { flag overlord },
            Meteor(33) { int radius, int impact_hp_pct },
            StaticCharge => 34, RapierToggle => 35,
            custom UseSpec::NeutralActive(active) => self.u64(36).neutral_active(active, item),
            custom UseSpec::Support(support) => self.u64(64).support(support),
            custom UseSpec::Wave(crate::AreaWaveSpec { pierces_immunity, radius, speed, damage, debuff, vision_radius, vision_ticks }) => {
                let h = digest_fields!(self, u64 65, flag pierces_immunity, int radius, int speed, int damage, u64 debuff);
                digest_if_any!(h, 0x110, [int vision_radius, u64 vision_ticks])
            },
            Toggle => 66,
            custom UseSpec::TargetEffect(spec) => digest_struct!(self.u64(67), spec, crate::TargetEffectSpec {
                team: u64, flag [pierces_immunity, disjointable],
                opt projectile_speed |h, speed| h.int(speed as i64),
                enemy_grants => |h| fnv_slice!(h, enemy_grants, |h, g| h.u64(*g as u64)),
                ally_grants => |h| fnv_slice!(h, ally_grants, |h, g| h.u64(*g as u64)),
                self_grants => |h| fnv_slice!(h, self_grants, |h, g| h.u64(*g as u64)),
                opt enemy_damage |h, crate::EffectDamage { base, kind, caster_attributes_pct }|
                    digest_fields!(h, int base, u64 kind, int caster_attributes_pct),
            }),
            custom UseSpec::AreaEffect(spec) => digest_struct!(self.u64(68), spec, crate::AreaEffectSpec {
                radius: int, flag [pierces_immunity, disjointable],
                opt projectile_speed |h, speed| h.int(speed as i64),
                enemy_grants => |h| fnv_slice!(h, enemy_grants, |h, g| h.u64(*g as u64)),
                when 1 => include_invulnerable,
            }),
            GreaterHorn(69) { u64 mega_waves },
        })
    }
}

const fn neutral_passive_fields(passive: Option<crate::NeutralPassive>) -> (u64, u64, bool) {
    use crate::NeutralPassive::*;

    match passive {
        None => (0, 0, false),
        Some(OnAttack { effect, waits }) => (1, effect as u64, waits),
        Some(Counterattack) => (2, 0, false),
        Some(OnCast(effect)) => (3, effect as u64, false),
        Some(RegeneratingBarrier) => (4, 0, false),
        Some(Lightning) => (5, 0, false),
        Some(Trample) => (6, 0, false),
    }
}

/// What an item is to a match: every field of its row but the words that
/// name it. Taking the row apart field by field makes a field added to
/// [`ItemDef`] fail to build here until it is digested too.
pub(crate) const fn item_digest(def: &ItemDef) -> u64 {
    digest_struct!(Fnv::NEW, *def, ItemDef {
        // What it shares is digested as `wait_key`, which the group works out.
        skip wait_group,
        // Read from `values`, which are digested.
        skip slow_pct,
        skip foraged_stats,
        id => |h| h.u64(id.0 as u64).u64(item_identifier_digest(id.0)),
        key: text, cost: int,
        u64 [charges, stack_limit, cast_charges, cooldown],
        shared_wait: flag, int [mana_cost, health_cost],
        stock: stock, breaks_on_damage: u64, mode: attribute, mode_bonus: int,
        components: ids, alternatives: recipes, carried: carried,
        slice 0x105 => recipe_starred_parts |h, mask| h.u64(*mask as u64),
        group [target_team, target_types, target_flags] => |h| {
            let team = match target_team {
                None => 0,
                Some(crate::TargetTeam::Enemy) => 1,
                Some(crate::TargetTeam::Friendly) => 2,
                Some(crate::TargetTeam::Both) => 3,
                Some(crate::TargetTeam::Custom) => 4,
            };
            let types = target_types.bits() as u64;
            let flags = target_flags.bits() as u64;
            digest_if_any!(h, 0x106, [u64 team, u64 types, u64 flags])
        },
        disassemble => |h| h.u64(match disassemble { DisassembleRule::Window => 0, DisassembleRule::Always => 1, DisassembleRule::Never => 2 }),
        opt ranged |h, r| h.carried(r),
        retired: flag, aim: aim, cast_range: int,
        behavior => |h| h.u64(behavior.bits()),
        values: values,
        spends => |h| h.u64(match spends { Spends::Nothing => 0, Spends::One => 1, Spends::All => 2 }),
        u64 [point, backswing, duration],
        flag [mana_deficit, immediate, ignores_channel, unbuyable, secret_shop, kept_empty, ally_target],
        effect => |h| h.effect(effect, id),
        ally: ally, lifetime: u64,
        // What only a few items have adds to the digest only where it is: an item
        // without it digests as it did before the field was.
        some 0xD4 => permanent |h, g| digest_fields!(h, u64 g.upgrade, u64 g.on),
        some 0xA1 => wait_key |h, k| h.u64(k.0 as u64),
        when 0xD0 => pierce_uses_potency,
        on_attack => |h| match on_attack { None => h, Some(laid) => h.on_attack(laid) },
        neutral_passive => |h| h.neutral_passive(neutral_passive, id),
        some 0xAF => magic_block |h, b| digest_fields!(h, int b.amount, int b.min_damage),
        nz 0xA2 => take_range,
        charge_recipes => |h| fnv_each!(h, charge_recipes, |h, r| h.u64(0xA3).ids(r)),
        limits => |h| if !limits.droppable || !limits.sellable || !limits.killable || !limits.backpack
            || limits.initially_sellable || limits.used_from_backpack
        {
            digest_fields!(
                h, u64 0xA4, flag limits.droppable, flag limits.sellable, flag limits.killable,
                flag limits.backpack, flag limits.initially_sellable, flag limits.used_from_backpack
            )
        } else { h },
        tempest_clonable => |h| if tempest_clonable { h } else { h.u64(0xA9) },
        when 0xAA => cooldown_in_inventory,
        pickup => |h| if matches!(pickup, crate::PickupEligibility::RealHero) { h.u64(0xAD).u64(1) } else { h },
        nz 0x116 => auto_pickup_radius,
        when 0x10F => works_on_illusions,
        when 0xAC => public_placement,
        when 0xA8 => public_loot,
        nz 0xA5 => pickup_lifetime,
        some 0xA6 => reincarnation |h, delay| h.u64(delay as u64),
        some 0xA7 => expiry_recovery |h, r| digest_fields!(h, u64 r.ticks, int r.health_pct, int r.mana_pct),
        some 0xE2 => attack_break |h, p| digest_fields!(h, u64 p.ticks, int p.threshold, carried(p.broken)),
        slice 0xE0 => auras |h, a| h.item_aura(*a),
        slice 0xE1 => modifiers |h, m| h.item_modifier(*m),
        slice 0xD9 => carried_levels |h, c| h.carried(*c),
        channel_ms => |h| if channel_ms != 0 && (channel_ms as u64) * (crate::rules::TICKS_PER_SECOND as u64) != (duration as u64) * 1000 {
            h.u64(0xDA).u64(channel_ms as u64)
        } else { h },
        some 0xEE => proximity_cooldown |h, crate::ProximityCooldown { radius, accel_pct }| digest_fields!(h, int radius, int accel_pct),
        group [max_charges, charge_restore_ticks] => |h| digest_if_any!(h, 0xEF, [u64 max_charges, u64 charge_restore_ticks]),
        some 0xF4 => echo_strike |h, e| digest_fields!(h, u64 e.cooldown_ticks, int e.slow_pct, int e.attack_slow, u64 e.slow_ticks),
        some 0xF5 => spell_cast_proc |h, p| digest_fields!(
            h, id p.enemy_effect, int p.enemy_damage, int p.enemy_slow_pct, u64 p.enemy_slow_ticks,
            u64 p.enemy_cooldown, int p.ally_heal, int p.ally_haste_pct, u64 p.ally_haste_ticks, u64 p.ally_cooldown
        ),
        nz 0xF6 => passive_true_sight,
        when 0xF7 => drops_on_death,
        some 0xF8 => death_charge |h, dc| digest_fields!(h, int dc.radius, u64 dc.initial_charges, u64 dc.additional_charges),
        some 0xF9 => charge_barrier |h, cb| digest_fields!(
            h, u64 cb.max_charges, u64 cb.recharge_ticks, int cb.barrier_per_stack,
            int cb.max_barrier, u64 cb.duration_ticks, u64 cb.move_speed_pct
        ),
    }).0
}

#[cfg(test)]
mod digest_pin_tests {
    use super::*;
    use crate::{NeutralActive, NeutralAttack, NeutralPassive, item_by_key};

    #[test]
    fn pinned_catalogue_digests_are_bit_identical() {
        assert_eq!(
            [55, 361, 362, 364, Catalogue::FULL.items()].map(|count| Catalogue::first(count)
                .expect("valid prefix")
                .prefix()
                .digest),
            [
                0xc6a6_f31b_ae50_051e,
                // These prefixes contain Buckler (PlayerCombatants aura), Harmonizer
                // (dynamic spell lifesteal per cooling ability), and Hydra's Breath
                // (no illusion/Roshan Miasma); from 361 on the Armlet, whose passive bonuses
                // several carried give once.
                0x08d1_8d31_0c30_6689,
                0x5f38_94a9_c0e6_532e,
                0xd034_ab3c_3350_dc89,
                0xbbb8_4f5e_cb76_f52d,
            ]
        );
    }

    #[test]
    fn changing_a_neutral_active_changes_its_item_digest() {
        let brick = item_def(item_by_key("item_brick").expect("Brick ID")).expect("Brick row");
        let changed = ItemDef {
            effect: UseSpec::NeutralActive(NeutralActive::Push),
            ..*brick
        };
        assert_ne!(item_digest(brick), item_digest(&changed));
    }

    #[test]
    fn removing_a_neutral_passive_changes_its_item_digest() {
        let bubble = item_def(item_by_key("item_safety_bubble").expect("Safety Bubble ID"))
            .expect("Safety Bubble row");
        let changed = ItemDef {
            neutral_passive: None,
            ..*bubble
        };
        assert_ne!(item_digest(bubble), item_digest(&changed));
    }

    #[test]
    fn changing_a_neutral_passive_wait_changes_its_item_digest() {
        let gauntlets =
            item_def(item_by_key("item_gunpowder_gauntlets").expect("Gunpowder Gauntlets ID"))
                .expect("Gunpowder Gauntlets row");
        let changed = ItemDef {
            neutral_passive: Some(NeutralPassive::OnAttack {
                effect: NeutralAttack::Splash,
                waits: false,
            }),
            ..*gauntlets
        };
        assert_ne!(item_digest(gauntlets), item_digest(&changed));
    }
}

#[cfg(test)]
mod closure_tests {
    use super::*;

    /// Every catalogue a build plays on: its own whole one, each admitted wire's and the prefix
    /// the determinism pins play.
    fn advertised() -> impl Iterator<Item = Catalogue> {
        [
            Catalogue::FULL,
            Catalogue::first(55).expect("pinned prefix"),
        ]
        .into_iter()
        .chain(crate::ADMITTED_WIRES.iter().map(|wire| wire.items()))
    }

    #[test]
    fn every_advertised_prefix_sells_every_part_a_purchase_it_sells_plans() {
        for catalogue in advertised() {
            for item in catalogue.sold_items() {
                let def = item_def(item).expect("sold");
                let parts = crate::purchase_parts(item, &[], def.mode);
                assert!(
                    catalogue.sells_every(&parts),
                    "{} of {} items plans a part past it: {parts:?}",
                    def.key,
                    catalogue.items(),
                );
            }
        }
    }

    #[test]
    fn a_prefix_short_of_a_recipe_sells_the_item_but_not_every_part() {
        let falcon = Catalogue::first(ItemId::FALCON_BLADE.0 + 1).expect("prefix");
        let parts = crate::purchase_parts(ItemId::FALCON_BLADE, &[], None);
        assert!(falcon.sold(ItemId::FALCON_BLADE).is_some());
        assert!(!falcon.sells_every(&parts));
        assert!(Catalogue::FULL.sells_every(&parts));
    }
}
