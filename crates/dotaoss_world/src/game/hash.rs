//! How the types of other crates go into the world fingerprint, see [`StateHash`]. The types of this
//! crate say it next to their definitions.

use dotaoss_core::{
    BarrierKind, Buff, Control, Dispel, GoldRange, MapDef, ModFlags, ModifierKind, NeutralAbility,
    NeutralKind, Pierces, PowerCycle, Rhythm, Stat, StatDelta, Striker,
};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Attribute, ClockShift, CreepTier, DamageKind, EffectId, EntityId,
    GameSpan, GameTick, HeroId, Inflictor, ItemId, ItemSlot, LaneSet, MatchRules, ModifierSpec,
    NeutralId, ObjectiveSet, Order, Period, ProjectileModel, RejectReason, RulePreset, SlotId,
    Talents, Target, Tick, Ticks,
};
use dotaoss_proto::{PlantedTreeView, RuneSet, TreeKind};

use crate::engine::{Fnv, StateHash, state_hash};

state_hash!(AbilityId(0));
state_hash!(ItemId(0));
impl StateHash for SlotId {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.index().state_hash(fnv);
    }
}
#[cfg(test)]
impl crate::engine::Specimen for SlotId {
    fn low() -> Self {
        Self::of::<0>()
    }
    fn high() -> Self {
        Self::of::<9>()
    }
}
impl StateHash for EntityId {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.index().state_hash(fnv);
        self.generation().state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for EntityId {
    fn low() -> Self {
        Self::new(
            crate::engine::Specimen::low(),
            crate::engine::Specimen::low(),
        )
    }
    fn high() -> Self {
        Self::new(
            crate::engine::Specimen::high(),
            crate::engine::Specimen::high(),
        )
    }
}

impl StateHash for Tick {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.index().state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for Tick {
    fn low() -> Self {
        Self::new(crate::engine::Specimen::low())
    }
    fn high() -> Self {
        Self::new(crate::engine::Specimen::high())
    }
}

impl StateHash for Ticks {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.count().state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for Ticks {
    fn low() -> Self {
        Self::new(crate::engine::Specimen::low())
    }
    fn high() -> Self {
        Self::new(crate::engine::Specimen::high())
    }
}

impl StateHash for GameTick {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.since_horn().state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for GameTick {
    fn low() -> Self {
        Self::from_since_horn(crate::engine::Specimen::low())
    }
    fn high() -> Self {
        Self::from_since_horn(crate::engine::Specimen::high())
    }
}

impl StateHash for GameSpan {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.millis().state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for GameSpan {
    fn low() -> Self {
        Self::from_millis(crate::engine::Specimen::low())
    }
    fn high() -> Self {
        Self::from_millis(crate::engine::Specimen::high())
    }
}

/// A period goes in as the count of ticks the fingerprints were pinned with, and besides as its
/// milliseconds where it is no whole count.
impl StateHash for Period {
    fn state_hash(&self, fnv: &mut Fnv) {
        period_ticks(*self).state_hash(fnv);
        hash_period_fraction(*self, fnv);
    }
}

/// The longest period stands for what never repeats and goes in as the longest count of ticks.
fn period_ticks(period: Period) -> u16 {
    if period == Period::MAX {
        u16::MAX
    } else {
        period.nearest_ticks()
    }
}

/// A count of pulses goes in where a period's ticks do: the effect's row tells the two apart. A
/// modifier that is held adds [`hash_period_fraction`] after its other parts.
impl StateHash for Rhythm {
    fn state_hash(&self, fnv: &mut Fnv) {
        match *self {
            Self::Every(period) => period_ticks(period),
            Self::Pulses(count) => count.get(),
        }
        .state_hash(fnv);
    }
}

/// What [`period_ticks`] leaves out of a period.
pub(super) fn hash_period_fraction(period: Period, fnv: &mut Fnv) {
    if period != Period::MAX
        && let Some(ms) = period.fractional_millis()
    {
        fnv.u8(0xD6);
        ms.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for Period {
    fn low() -> Self {
        Self::of_ticks::<1>()
    }
    fn high() -> Self {
        Self::MAX
    }
}
state_hash!(HeroId(0));
impl StateHash for AbilitySlot {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.index().state_hash(fnv);
    }
}
#[cfg(test)]
impl crate::engine::Specimen for AbilitySlot {
    fn low() -> Self {
        Self::of::<0>()
    }
    fn high() -> Self {
        Self::of::<7>()
    }
}
impl StateHash for ItemSlot {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.index().state_hash(fnv);
    }
}
#[cfg(test)]
impl crate::engine::Specimen for ItemSlot {
    fn low() -> Self {
        Self::of::<0>()
    }
    fn high() -> Self {
        Self::NEUTRAL
    }
}
state_hash!(Talents { bits });
state_hash!(RuneSet { bits });
state_hash!(LaneSet { bits });
state_hash!(RulePreset as u8: RulePreset::Default, RulePreset::SoloMid);
state_hash!(MatchRules {
    preset,
    wave_lanes,
    objectives,
    runes,
    opening_runes,
    pregame_ticks,
    universal_shop,
    shop_range,
    free_purchases,
    death_limit,
    tower_ends_it,
    side_towers_invulnerable,
    base_blockers,
    simultaneous_end,
    default_hero,
    fixed_respawn_ticks,
    respawn_where_fell,
    use_hero_starts,
    needs_cheats,
    easy_buy
});
state_hash!(PowerCycle { spawned, last });
state_hash!(ClockShift { game, day });
state_hash!(GoldRange { min, max });
state_hash!(ModifierSpec {
    magic_resist,
    status_resist,
    physical_damage,
    magic_damage,
    pure_damage,
    cooldown_rate,
    mana_cost_rate,
    move_speed,
    max_hp,
    max_mana,
    gold_income,
    attack_speed
});
state_hash!(DamageKind as u8: DamageKind::Physical, DamageKind::Magical);
state_hash!(CreepTier as u8: CreepTier::Super, CreepTier::Mega);
state_hash!(Attribute as u8: Attribute::Strength, Attribute::Agility);
state_hash!(NeutralId(0));
state_hash!(Control as u8: Control::Stun,Control::Root);
state_hash!(Pierces as u8: Pierces::No,Pierces::Yes);
state_hash!(Striker as u8: Striker::MeleeHero, Striker::RangedHero);
state_hash!(RejectReason as u8: RejectReason::HeroDead, RejectReason::UnknownTarget);
state_hash!(NeutralKind as u8: NeutralKind::Kobold, NeutralKind::KoboldTunneler);
state_hash!(Stat as u8: Stat::MovePct, Stat::Armor);
state_hash!(Buff { stats });
state_hash!(Dispel as u8: Dispel::Basic, Dispel::Strong);
state_hash!(BarrierKind as u8: BarrierKind::All, BarrierKind::Physical);
state_hash!(ModFlags(0));
/// A stat delta of no effect in particular.
impl StateHash for StatDelta {
    fn state_hash(&self, fnv: &mut Fnv) {
        hash_stat_delta(None, self, fnv);
    }
}

/// The fingerprints were pinned when a delta held whole percents and tenths beside their hundredths:
/// each of its fine numbers goes in as those two parts, a zero rest as nothing. All of the number is
/// rest for an effect whose table gave hundredths even where they came to a whole.
fn hash_stat_delta(effect: Option<EffectId>, delta: &StatDelta, fnv: &mut Fnv) {
    let StatDelta {
        move_speed,
        move_speed_bp,
        attack_speed,
        damage,
        damage_pct,
        armor_tenths,
        magic_resist_pct,
        status_resist_pct,
        spell_amp_pct,
        evasion_pct,
        hp_regen_hundredths,
        hp_regen_pct,
        mana_regen_hundredths,
        attack_range,
        cast_range,
        str_tenths,
        agi_tenths,
        int_tenths,
        incoming_damage_bp,
        outgoing_damage_pct,
        heal_amp_pct,
        outgoing_heal_amp_pct,
        hp_regen_amp_pct,
        total_armor_pct,
    } = *delta;
    let speed_all_rest = matches!(
        effect,
        Some(
            EffectId::BLUR_ACTIVE
                | EffectId::BRISTLEBACK_WARPATH
                | EffectId::GHOSTSHIP_RUM_ABSORB
                | EffectId::INVOKER_WEX_INSTANCE
                | EffectId::TUSK_DRINKING_BUDDIES_BUFF
        )
    );
    let damage_all_rest = effect == Some(EffectId::SHADOW_DEMON_MENACE);
    let (speed_pct, speed_rest) = whole_and_rest(move_speed_bp, 100, speed_all_rest);
    let (incoming_pct, incoming_rest) = whole_and_rest(incoming_damage_bp, 100, damage_all_rest);
    let (regen_tenths, regen_rest) = whole_and_rest(hp_regen_hundredths, 10, false);
    for part in [
        move_speed,
        speed_pct,
        attack_speed,
        damage,
        damage_pct,
        armor_tenths,
        magic_resist_pct,
        status_resist_pct,
        spell_amp_pct,
        evasion_pct,
        regen_tenths,
        mana_regen_hundredths,
        attack_range,
        cast_range,
        str_tenths,
        agi_tenths,
        int_tenths,
        incoming_pct,
        outgoing_damage_pct,
        heal_amp_pct,
    ] {
        part.state_hash(fnv);
    }
    hash_rest(0x64, regen_rest, fnv);
    if incoming_rest != 0 {
        fnv.u8(0x6e);
        incoming_rest.state_hash(fnv);
    }
    hash_rest(0x6f, speed_rest, fnv);
    hash_rest(0x70, hp_regen_amp_pct.into(), fnv);
    hash_rest(0x71, outgoing_heal_amp_pct.into(), fnv);
    hash_rest(0x72, total_armor_pct.into(), fnv);
    hash_rest(0x73, hp_regen_pct.into(), fnv);
}

/// `fine` as wholes of `each` and the rest; all of it as the rest if `all_rest` says so or its
/// wholes outgrow their two bytes.
fn whole_and_rest(fine: i32, each: i32, all_rest: bool) -> (i16, i32) {
    match i16::try_from(fine / each) {
        Ok(whole) if !all_rest => (whole, fine % each),
        _ => (0, fine),
    }
}

/// A part that adds no byte while it is zero, and else its tag and its two bytes, or four where it
/// needs them.
fn hash_rest(tag: u8, rest: i32, fnv: &mut Fnv) {
    if rest == 0 {
        return;
    }
    fnv.u8(tag);
    match i16::try_from(rest) {
        Ok(rest) => rest.state_hash(fnv),
        Err(_) => rest.state_hash(fnv),
    }
}

#[cfg(test)]
impl crate::engine::Specimen for StatDelta {
    fn low() -> Self {
        Self::ZERO
    }
    fn high() -> Self {
        Self {
            move_speed: crate::engine::Specimen::high(),
            move_speed_bp: crate::engine::Specimen::high(),
            incoming_damage_bp: crate::engine::Specimen::high(),
            hp_regen_hundredths: crate::engine::Specimen::high(),
            ..Self::ZERO
        }
    }
}

impl StateHash for NeutralAbility {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.id().0.state_hash(fnv);
    }
}

impl<T: StateHash + ?Sized> StateHash for &T {
    fn state_hash(&self, fnv: &mut Fnv) {
        (**self).state_hash(fnv);
    }
}

/// A map is told apart by its number; the rest of it is the rules'.
impl StateHash for MapDef {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.id.0.state_hash(fnv);
    }
}

impl StateHash for ObjectiveSet {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.bits.state_hash(fnv);
    }
}

impl StateHash for Target {
    fn state_hash(&self, fnv: &mut Fnv) {
        match self {
            Target::None => fnv.u8(0),
            Target::Pos(pos) => {
                fnv.u8(1);
                pos.state_hash(fnv);
            }
            Target::Unit(id) => {
                fnv.u8(2);
                id.state_hash(fnv);
            }
            Target::Vector { start, end } => {
                fnv.u8(0x77);
                start.state_hash(fnv);
                end.state_hash(fnv);
            }
            Target::VectorUnit { unit, end } => {
                fnv.u8(0x7b);
                unit.state_hash(fnv);
                end.state_hash(fnv);
            }
        }
    }
}

impl StateHash for Inflictor {
    fn state_hash(&self, fnv: &mut Fnv) {
        match self {
            Inflictor::Ability(id) => {
                fnv.u8(1);
                id.state_hash(fnv);
            }
            Inflictor::Item(id) => {
                fnv.u8(2);
                id.state_hash(fnv);
            }
            Inflictor::MapRule(rule) => {
                fnv.u8(3);
                (*rule as u8).state_hash(fnv);
            }
        }
    }
}

impl StateHash for ProjectileModel {
    fn state_hash(&self, fnv: &mut Fnv) {
        match self {
            ProjectileModel::RangedCreep => fnv.u8(0),
            ProjectileModel::SiegeCreep => fnv.u8(1),
            ProjectileModel::Tower => fnv.u8(2),
            ProjectileModel::Fountain => fnv.u8(3),
            ProjectileModel::Hero(hero) => {
                fnv.u8(4);
                hero.state_hash(fnv);
            }
            ProjectileModel::Neutral(neutral) => {
                fnv.u8(5);
                neutral.state_hash(fnv);
            }
        }
    }
}

/// An order is eaten as it goes over the wire, which tells any two apart.
impl StateHash for Order {
    fn state_hash(&self, fnv: &mut Fnv) {
        let mut bytes = Vec::new();
        dotaoss_proto::encode_frame(self, &mut bytes).expect("an order always encodes");
        bytes.state_hash(fnv);
    }
}

impl StateHash for dotaoss_core::ItemPotency {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.basis_points().state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for dotaoss_core::ItemPotency {
    fn low() -> Self {
        Self::FULL
    }

    fn high() -> Self {
        Self::ILLUSION
    }
}

impl StateHash for dotaoss_core::PeriodicStats {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.delta().state_hash(fnv);
    }
}

impl StateHash for dotaoss_core::DeltaModifier {
    fn state_hash(&self, fnv: &mut Fnv) {
        match self.kind {
            ModifierKind::StatMod {
                effect,
                stackable,
                flags,
                ..
            } => hash_stat_mod(effect, stackable, &self.delta, flags, fnv),
            ModifierKind::Periodic {
                effect,
                rhythm,
                amount,
                kind,
                is_heal,
                lethal,
                since,
                flags,
                ..
            } => hash_periodic(
                effect,
                rhythm,
                amount,
                kind,
                is_heal,
                lethal,
                since,
                &self.delta,
                flags,
                fnv,
            ),
            ModifierKind::Stacks {
                effect,
                dispel,
                stacks,
                max_stacks,
                ..
            } => hash_stacks(effect, dispel, stacks, max_stacks, &self.delta, fnv),
            _ => self.kind.state_hash(fnv),
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for dotaoss_core::DeltaModifier {
    fn low() -> Self {
        Self {
            kind: ModifierKind::Phased,
            delta: dotaoss_core::StatDelta::ZERO,
        }
    }

    fn high() -> Self {
        Self {
            kind: ModifierKind::Stunned,
            delta: dotaoss_core::StatDelta::ZERO,
        }
    }
}

pub(super) fn hash_stat_buff(effect: EffectId, buff: &Buff, undispellable: bool, fnv: &mut Fnv) {
    fnv.u8(102);
    effect.state_hash(fnv);
    buff.state_hash(fnv);
    undispellable.state_hash(fnv);
}

pub(super) fn hash_stat_mod(
    effect: EffectId,
    stackable: bool,
    delta: &dotaoss_core::StatDelta,
    flags: dotaoss_core::ModFlags,
    fnv: &mut Fnv,
) {
    fnv.u8(0);
    fnv.u8(1);
    fnv.u8(0);
    effect.state_hash(fnv);
    stackable.state_hash(fnv);
    hash_stat_delta(Some(effect), delta, fnv);
    flags.state_hash(fnv);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn hash_periodic(
    effect: EffectId,
    rhythm: Rhythm,
    amount: i32,
    kind: dotaoss_proto::DamageKind,
    is_heal: bool,
    lethal: bool,
    since: u32,
    delta: &dotaoss_core::StatDelta,
    flags: dotaoss_core::ModFlags,
    fnv: &mut Fnv,
) {
    fnv.u8(0);
    fnv.u8(1);
    fnv.u8(1);
    effect.state_hash(fnv);
    rhythm.state_hash(fnv);
    amount.state_hash(fnv);
    kind.state_hash(fnv);
    is_heal.state_hash(fnv);
    lethal.state_hash(fnv);
    since.state_hash(fnv);
    hash_stat_delta(Some(effect), delta, fnv);
    flags.state_hash(fnv);
}

pub(super) fn hash_stacks(
    effect: EffectId,
    dispel: dotaoss_core::Dispel,
    stacks: u16,
    max_stacks: u16,
    per_stack: &dotaoss_core::StatDelta,
    fnv: &mut Fnv,
) {
    fnv.u8(0);
    fnv.u8(1);
    fnv.u8(2);
    effect.state_hash(fnv);
    dispel.state_hash(fnv);
    stacks.state_hash(fnv);
    max_stacks.state_hash(fnv);
    hash_stat_delta(Some(effect), per_stack, fnv);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn hash_cold_feet(
    origin: dotaoss_proto::Vec2,
    break_dist: u16,
    dps: u16,
    slow_pct: u8,
    stun_ticks: u16,
    leashed: bool,
    since: u32,
    fnv: &mut Fnv,
) {
    fnv.u8(0);
    fnv.u8(1);
    fnv.u8(10);
    origin.x.raw.state_hash(fnv);
    origin.y.raw.state_hash(fnv);
    break_dist.state_hash(fnv);
    dps.state_hash(fnv);
    slow_pct.state_hash(fnv);
    stun_ticks.state_hash(fnv);
    leashed.state_hash(fnv);
    since.state_hash(fnv);
}

macro_rules! impl_modifier_state_hash {
    (
        $(
            $tag:expr => $(#[$meta:meta])* $variant:ident $({ $($field:ident : $ty:ty),* $(,)? })?
        ),* $(,)?
    ) => {
        impl StateHash for ModifierKind {
            fn state_hash(&self, fnv: &mut Fnv) {
                if let ModifierKind::StatBuff { effect, undispellable, .. } = *self {
                    hash_stat_buff(effect, &Buff::EMPTY, undispellable, fnv);
                    return;
                }
                match *self {
                    ModifierKind::StatMod {
                        effect,
                        stackable,
                        flags,
                        ..
                    } => {
                        hash_stat_mod(effect, stackable, &dotaoss_core::StatDelta::ZERO, flags, fnv);
                        return;
                    }
                    ModifierKind::Periodic {
                        effect,
                        rhythm,
                        amount,
                        kind,
                        is_heal,
                        lethal,
                        since,
                        flags,
                        ..
                    } => {
                        hash_periodic(
                            effect,
                            rhythm,
                            amount,
                            kind,
                            is_heal,
                            lethal,
                            since,
                            &dotaoss_core::StatDelta::ZERO,
                            flags,
                            fnv,
                        );
                        return;
                    }
                    ModifierKind::Stacks {
                        effect,
                        dispel,
                        stacks,
                        max_stacks,
                        ..
                    } => {
                        hash_stacks(
                            effect,
                            dispel,
                            stacks,
                            max_stacks,
                            &dotaoss_core::StatDelta::ZERO,
                            fnv,
                        );
                        return;
                    }
                    ModifierKind::ColdFeet {
                        break_dist,
                        dps,
                        slow_pct,
                        stun_ticks,
                        leashed,
                        since,
                    } => {
                        hash_cold_feet(
                            dotaoss_proto::Vec2::ZERO,
                            break_dist,
                            dps,
                            slow_pct,
                            stun_ticks,
                            leashed,
                            since,
                            fnv,
                        );
                        return;
                    }
                    _ => {}
                }
                if let ModifierKind::Marker { effect } = *self
                    && let Some(tag) = ModifierKind::legacy_marker_tag(effect)
                {
                    fnv.u8(tag);
                    return;
                }
                let tag = self.hash_tag();
                if tag < 256 {
                    fnv.u8(tag as u8);
                } else {
                    fnv.u8(0);
                    fnv.u8((tag >> 8) as u8);
                    fnv.u8((tag & 0xff) as u8);
                }
                // Legacy pin-preserving encodings for pre-existing variants whose bytes widen
                // u16/i16 or skip default extension fields.
                match *self {
                    ModifierKind::Maledict {
                        dps,
                        burst_pct,
                        start_hp,
                        burst_interval,
                        bursts_done,
                        total_bursts,
                        since,
                        spread_pct,
                        spread_radius,
                    } => {
                        i32::from(dps).state_hash(fnv);
                        burst_pct.state_hash(fnv);
                        start_hp.state_hash(fnv);
                        burst_interval.state_hash(fnv);
                        bursts_done.state_hash(fnv);
                        total_bursts.state_hash(fnv);
                        since.state_hash(fnv);
                        spread_pct.state_hash(fnv);
                        i32::from(spread_radius).state_hash(fnv);
                        return;
                    }
                    ModifierKind::Laid { item, since, potency } => {
                        fnv.i32(i32::from(item.0));
                        fnv.i32(since as i32);
                        if potency != dotaoss_core::ItemPotency::FULL {
                            fnv.u8(0xDA);
                            potency.state_hash(fnv);
                        }
                        return;
                    }
                    ModifierKind::EyeOfTheStorm {
                        level,
                        period,
                        next_strike_tick,
                        scepter,
                    } => {
                        fnv.u8(level);
                        fnv.u8(period_ticks(period) as u8);
                        fnv.u32(next_strike_tick);
                        scepter.state_hash(fnv);
                        hash_period_fraction(period, fnv);
                        return;
                    }
                    ModifierKind::Shadowraze { stacks, slow_pct } => {
                        fnv.u8(stacks);
                        if slow_pct != 0 {
                            fnv.u8(0xB9);
                            fnv.u8(slow_pct);
                        }
                        return;
                    }
                    ModifierKind::Rotting {
                        level,
                        slow_pct,
                        regen_cut_pct,
                        since,
                    } => {
                        fnv.u8(level);
                        fnv.u8(slow_pct);
                        fnv.u32(since);
                        if regen_cut_pct != 0 {
                            fnv.u8(0xBA);
                            fnv.u8(regen_cut_pct);
                        }
                        return;
                    }
                    ModifierKind::Spell {
                        ability,
                        level,
                        amount,
                    } => {
                        fnv.u32(u32::from(ability.id().0));
                        fnv.u8(level);
                        fnv.u32(u32::from(amount));
                        return;
                    }
                    ModifierKind::Dismembered {
                        level,
                        bites,
                        channel_ms,
                        pulling,
                    } => {
                        fnv.u8(level);
                        fnv.u8(bites);
                        fnv.u32(u32::from(channel_ms));
                        fnv.u8(u8::from(pulling));
                        return;
                    }
                    ModifierKind::Feasting { level, souls } => {
                        fnv.u8(level);
                        fnv.u32(u32::from(souls));
                        return;
                    }
                    ModifierKind::FeastLinger { souls } => {
                        fnv.u32(u32::from(souls));
                        return;
                    }
                    ModifierKind::Swallowed { lock_ticks } => {
                        fnv.u32(u32::from(lock_ticks));
                        return;
                    }
                    ModifierKind::Hexed {
                        movespeed,
                        effect,
                        breaks,
                    } => {
                        movespeed.state_hash(fnv);
                        effect.state_hash(fnv);
                        if breaks {
                            fnv.u8(0xDC);
                            breaks.state_hash(fnv);
                        }
                        return;
                    }
                    _ => {}
                }
                match *self {
                    $(
                        ModifierKind::$variant $({ $($field),* })? => {
                            $($( $field.state_hash(fnv); )*)?
                        }
                    ),*
                }
            }
        }
    };
}

dotaoss_core::with_modifier_kinds!(impl_modifier_state_hash);

#[cfg(test)]
mod specimens {
    use super::*;
    use crate::engine::Specimen;

    impl Specimen for &'static MapDef {
        fn low() -> Self {
            dotaoss_core::map_of(dotaoss_proto::MapId(0))
        }

        fn high() -> Self {
            dotaoss_core::map_of(dotaoss_proto::MapId(1))
        }
    }

    impl Specimen for ObjectiveSet {
        fn low() -> Self {
            ObjectiveSet::NONE
        }

        fn high() -> Self {
            ObjectiveSet::of(dotaoss_proto::ObjectiveKind::Outposts)
        }
    }

    impl Specimen for Target {
        fn low() -> Self {
            Target::None
        }

        fn high() -> Self {
            Target::Pos(Specimen::high())
        }
    }

    impl Specimen for Inflictor {
        fn low() -> Self {
            Inflictor::Ability(Specimen::low())
        }

        fn high() -> Self {
            Inflictor::Item(Specimen::high())
        }
    }

    impl Specimen for ProjectileModel {
        fn low() -> Self {
            ProjectileModel::Tower
        }

        fn high() -> Self {
            ProjectileModel::Hero(Specimen::high())
        }
    }

    impl Specimen for dotaoss_proto::NavTarget {
        fn low() -> Self {
            dotaoss_proto::NavTarget::None
        }

        fn high() -> Self {
            dotaoss_proto::NavTarget::Pos(Specimen::high())
        }
    }

    impl Specimen for Order {
        fn low() -> Self {
            Order::Move {
                target: Specimen::low(),
            }
        }

        fn high() -> Self {
            Order::Move {
                target: Specimen::high(),
            }
        }
    }

    impl Specimen for ModifierKind {
        fn low() -> Self {
            ModifierKind::Phased
        }

        fn high() -> Self {
            ModifierKind::Stunned
        }
    }
}

state_hash!(TreeKind as u8: TreeKind::Ordinary, TreeKind::Acorn);
state_hash!(PlantedTreeView { id, pos, kind });

#[cfg(test)]
mod modifier_hash_layout_tests {
    use super::*;

    fn hash_value(val: &impl StateHash) -> u64 {
        let mut fnv = Fnv::new();
        val.state_hash(&mut fnv);
        fnv.done()
    }

    /// The bytes of a delta that changes nothing but its movement speed, by its two parts.
    fn speed_parts(percent: i16, rest: Option<i16>) -> u64 {
        let mut expected = Fnv::new();
        0i16.state_hash(&mut expected);
        percent.state_hash(&mut expected);
        for _ in 0..18 {
            0i16.state_hash(&mut expected);
        }
        if let Some(rest) = rest {
            expected.u8(0x6f);
            rest.state_hash(&mut expected);
        }
        expected.done()
    }

    fn speed_hash(effect: Option<EffectId>, move_speed_bp: i32) -> u64 {
        let mut delta = StatDelta::ZERO;
        delta.move_speed_bp = move_speed_bp;
        let mut fnv = Fnv::new();
        hash_stat_delta(effect, &delta, &mut fnv);
        fnv.done()
    }

    #[test]
    fn a_speed_change_hashes_as_whole_percents_and_the_rest() {
        assert_eq!(speed_hash(None, -3_000), speed_parts(-30, None));
        assert_eq!(speed_hash(None, 260), speed_parts(2, Some(60)));
        assert_eq!(speed_hash(None, -60), speed_parts(0, Some(-60)));
    }

    #[test]
    fn a_speed_change_pinned_in_basis_points_hashes_as_all_rest() {
        let buddies = Some(EffectId::TUSK_DRINKING_BUDDIES_BUFF);
        assert_eq!(speed_hash(buddies, 3_000), speed_parts(0, Some(3_000)));
    }

    #[test]
    fn deltas_that_differ_in_one_stat_hash_apart() {
        macro_rules! one_stat_each {
            ($($field:ident: $($value:expr),+;)+) => {
                [$($(StatDelta { $field: $value, ..StatDelta::ZERO },)+)+]
            };
        }
        let deltas = one_stat_each! {
            move_speed: 1, -1;
            move_speed_bp: 1, 100, -100, 101, i32::from(i16::MAX) * 100, i32::MAX, i32::MIN;
            attack_speed: 1;
            damage: 1;
            damage_pct: 1;
            armor_tenths: 1;
            magic_resist_pct: 1;
            status_resist_pct: 1;
            spell_amp_pct: 1;
            evasion_pct: 1;
            hp_regen_hundredths: 1, 10, 11, i32::MAX;
            hp_regen_pct: 1;
            mana_regen_hundredths: 1;
            attack_range: 1;
            cast_range: 1;
            str_tenths: 1;
            agi_tenths: 1;
            int_tenths: 1;
            incoming_damage_bp: 1, 100, 101, i32::MAX;
            outgoing_damage_pct: 1;
            heal_amp_pct: 1;
            outgoing_heal_amp_pct: 1;
            hp_regen_amp_pct: 1;
            total_armor_pct: 1;
        };
        let hashes: std::collections::BTreeSet<u64> = deltas.iter().map(hash_value).collect();
        assert_eq!(hashes.len(), deltas.len());
    }

    #[test]
    fn a_period_of_whole_ticks_hashes_as_their_count() {
        for ticks in [1u16, 8, 30, 655] {
            let period = Period::try_ticks(u32::from(ticks)).expect("whole ticks");
            assert_eq!(hash_value(&period), hash_value(&ticks));
        }
        assert_eq!(hash_value(&Period::MAX), hash_value(&u16::MAX));
    }

    #[test]
    fn a_fractional_period_hashes_apart_from_the_ticks_nearest_to_it() {
        let mut expected = Fnv::new();
        8u16.state_hash(&mut expected);
        expected.u8(0xD6);
        250u32.state_hash(&mut expected);
        assert_eq!(hash_value(&Period::of_millis::<250>()), expected.done());
    }

    #[test]
    fn an_eye_of_the_storm_hashes_its_period_as_one_byte() {
        let mut expected = Fnv::new();
        for byte in [165, 2, 21] {
            expected.u8(byte);
        }
        77u32.state_hash(&mut expected);
        true.state_hash(&mut expected);
        let storm = ModifierKind::EyeOfTheStorm {
            level: 2,
            period: Period::of_ticks::<21>(),
            next_strike_tick: 77,
            scepter: true,
        };
        assert_eq!(hash_value(&storm), expected.done());
    }

    #[test]
    fn shared_modifier_hash_helpers_match_legacy_tag_byte_layouts() {
        let effect = EffectId(7);
        let flags = dotaoss_core::ModFlags::NONE;
        let zero_delta = dotaoss_core::StatDelta::ZERO;

        let mut expected = Fnv::new();
        expected.u8(0);
        expected.u8(1);
        expected.u8(0);
        effect.state_hash(&mut expected);
        true.state_hash(&mut expected);
        zero_delta.state_hash(&mut expected);
        flags.state_hash(&mut expected);
        let stat_mod = ModifierKind::StatMod {
            effect,
            stackable: true,
            flags,
            slows: false,
        };
        assert_eq!(hash_value(&stat_mod), expected.done());

        let mut expected = Fnv::new();
        expected.u8(0);
        expected.u8(1);
        expected.u8(1);
        effect.state_hash(&mut expected);
        15u16.state_hash(&mut expected);
        42i32.state_hash(&mut expected);
        dotaoss_proto::DamageKind::Magical.state_hash(&mut expected);
        false.state_hash(&mut expected);
        true.state_hash(&mut expected);
        99u32.state_hash(&mut expected);
        zero_delta.state_hash(&mut expected);
        flags.state_hash(&mut expected);
        let periodic = ModifierKind::Periodic {
            effect,
            rhythm: Rhythm::Every(Period::of_ticks::<15>()),
            amount: 42,
            kind: dotaoss_proto::DamageKind::Magical,
            is_heal: false,
            lethal: true,
            since: 99,
            flags,
            slows: false,
        };
        assert_eq!(hash_value(&periodic), expected.done());

        let mut expected = Fnv::new();
        expected.u8(0);
        expected.u8(1);
        expected.u8(2);
        effect.state_hash(&mut expected);
        dotaoss_core::Dispel::Basic.state_hash(&mut expected);
        3u16.state_hash(&mut expected);
        10u16.state_hash(&mut expected);
        zero_delta.state_hash(&mut expected);
        let stacks = ModifierKind::Stacks {
            effect,
            dispel: dotaoss_core::Dispel::Basic,
            stacks: 3,
            max_stacks: 10,
            harmful: true,
            slows: false,
        };
        assert_eq!(hash_value(&stacks), expected.done());

        let origin = dotaoss_proto::Vec2::ZERO;
        let mut expected = Fnv::new();
        expected.u8(0);
        expected.u8(1);
        expected.u8(10);
        origin.x.raw.state_hash(&mut expected);
        origin.y.raw.state_hash(&mut expected);
        740u16.state_hash(&mut expected);
        50u16.state_hash(&mut expected);
        12u8.state_hash(&mut expected);
        60u16.state_hash(&mut expected);
        true.state_hash(&mut expected);
        7u32.state_hash(&mut expected);
        let cold_feet = ModifierKind::ColdFeet {
            break_dist: 740,
            dps: 50,
            slow_pct: 12,
            stun_ticks: 60,
            leashed: true,
            since: 7,
        };
        assert_eq!(hash_value(&cold_feet), expected.done());
    }
}
