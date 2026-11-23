//! How the types of other crates go into the world fingerprint, see [`StateHash`]. The types of this
//! crate say it next to their definitions.

use bota_core::{
    Control, GoldRange, MapDef, ModifierKind, NeutralKind, Pierces, PowerCycle, Striker,
};
use bota_proto::RuneSet;
use bota_proto::{
    AbilityId, AbilitySlot, Attribute, ClockShift, CreepTier, DamageKind, EntityId, HeroId,
    Inflictor, ItemId, ItemSlot, ModifierSpec, NeutralId, ObjectiveSet, Order, ProjectileModel,
    RejectReason, SlotId, Talents, Target,
};

use crate::engine::{Fnv, StateHash, state_hash};

state_hash!(AbilityId(0));
state_hash!(ItemId(0));
state_hash!(SlotId(0));
state_hash!(HeroId(0));
state_hash!(AbilitySlot(0));
state_hash!(ItemSlot(0));
state_hash!(Talents { bits });
state_hash!(RuneSet { bits });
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
            Target::Unit(EntityId { idx, generation }) => {
                fnv.u8(2);
                idx.state_hash(fnv);
                generation.state_hash(fnv);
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
        bota_proto::encode_frame(self, &mut bytes).expect("an order always encodes");
        bytes.state_hash(fnv);
    }
}

impl StateHash for bota_core::ItemPotency {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.basis_points().state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for bota_core::ItemPotency {
    fn low() -> Self {
        Self::FULL
    }

    fn high() -> Self {
        Self::ILLUSION
    }
}

/// Unique fingerprint discriminant tag for every [`ModifierKind`] variant.
pub(super) const fn modifier_hash_tag(kind: &ModifierKind) -> u8 {
    match kind {
        ModifierKind::Mending { .. } => 1,
        ModifierKind::Clarity { .. } => 2,
        ModifierKind::Fountain { .. } => 3,
        ModifierKind::Stunned => 4,
        ModifierKind::Slowed { .. } => 5,
        ModifierKind::Burning { .. } => 6,
        ModifierKind::Hastened { .. } => 7,
        ModifierKind::Shielded => 8,
        ModifierKind::Phased => 9,
        ModifierKind::ArmorBroken { .. } => 10,
        ModifierKind::Shadowraze { .. } => 11,
        ModifierKind::Guarded { .. } => 12,
        ModifierKind::Inspired { .. } => 13,
        ModifierKind::Rot { .. } => 14,
        ModifierKind::Feared => 15,
        ModifierKind::MagicBroken { .. } => 16,
        ModifierKind::BloodGrenade { .. } => 17,
        ModifierKind::Rooted => 18,
        ModifierKind::Disarmed => 19,
        ModifierKind::Broken => 20,
        ModifierKind::Spell { .. } => 21,
        ModifierKind::Dismembered { .. } => 22,
        ModifierKind::MeatShield { .. } => 23,
        ModifierKind::BackdoorProtection => 24,
        ModifierKind::Fortified => 25,
        ModifierKind::FleshHeap { .. } => 26,
        ModifierKind::Souls { .. } => 27,
        ModifierKind::Feasting { .. } => 28,
        ModifierKind::FeastLinger { .. } => 29,
        ModifierKind::TimedLife => 30,
        ModifierKind::NeutralUpgrade { .. } => 31,
        ModifierKind::Rotting { .. } => 32,
        ModifierKind::Illusion => 33,
        ModifierKind::Haste { .. } => 34,
        ModifierKind::Flying => 35,
        ModifierKind::FountainInvulnerable => 36,
        ModifierKind::FountainPassive => 37,
        ModifierKind::FountainDamage { .. } => 38,
        ModifierKind::VisionGrant { .. } => 39,
        ModifierKind::LampOff => 40,
        ModifierKind::CaptureGuard => 41,
        ModifierKind::ShrineReady => 42,
        ModifierKind::RuneHaste => 43,
        ModifierKind::RuneAmplifyDamage => 44,
        ModifierKind::RuneArcane => 45,
        ModifierKind::RuneRegeneration { .. } => 46,
        ModifierKind::RuneInvisibility => 47,
        ModifierKind::RuneShield { .. } => 48,
        ModifierKind::BottleRegeneration { .. } => 49,
        ModifierKind::Laid { .. } => 50,
        ModifierKind::Ethereal { .. } => 51,
        ModifierKind::Control { .. } => 52,
        ModifierKind::DelayedSpell { .. } => 53,
        ModifierKind::AuraEmitter { .. } => 54,
        ModifierKind::Journey { .. } => 55,
        ModifierKind::HookFollowthrough => 56,
        ModifierKind::TwinGateActive => 57,
        ModifierKind::BonusArmor { .. } => 58,
        ModifierKind::Recovery { .. } => 59,
        ModifierKind::ItemBuff { .. } => 64,
        ModifierKind::SpellImmunity => 66,
        ModifierKind::RuneDisguise => 67,
        ModifierKind::Swallowed { .. } => 68,
        ModifierKind::Warcry { .. } => 69,
        ModifierKind::WarcryBarrier { .. } => 70,
        ModifierKind::GodsStrength { .. } => 71,
        ModifierKind::WrathOfGod => 72,
        ModifierKind::StormboltHide => 73,
        ModifierKind::Hexed { .. } => 74,
        ModifierKind::EarthSpikeStun { .. } => 75,
        ModifierKind::ManaDrain { .. } => 76,
        ModifierKind::ManaDrainImmunity { .. } => 77,
        ModifierKind::FingerOfDeathDelay { .. } => 78,
        ModifierKind::FingerOfDeathGrace => 79,
        ModifierKind::FingerOfDeathKillCounter { .. } => 80,
        ModifierKind::FingerPunch { .. } => 81,
        ModifierKind::ToHellAndBackBuff { .. } => 82,
        ModifierKind::ToHellAndBackRespawnBuff { .. } => 83,
        ModifierKind::ShadowStrike { .. } => 84,
        ModifierKind::SonicWaveDamage { .. } => 85,
        ModifierKind::SonicWaveKnockback { .. } => 86,
        ModifierKind::Succubus => 87,
        ModifierKind::Taunted { .. } => 88,
        ModifierKind::BerserkersCallArmor { .. } => 89,
        ModifierKind::BattleHunger { .. } => 90,
        ModifierKind::BattleHungerSelfMoveSpeed { .. } => 91,
        ModifierKind::CounterHelix { .. } => 92,
        ModifierKind::CounterHelixDamageReduction { .. } => 93,
        ModifierKind::CullingBladeBoost { .. } => 94,
        ModifierKind::CullingBladePermanent { .. } => 95,
        ModifierKind::OneManArmy { .. } => 96,
        ModifierKind::VoodooRestorationAura { .. } => 97,
        ModifierKind::VoodooRestorationHeal => 98,
        ModifierKind::Maledict { .. } => 99,
        ModifierKind::VoodooSwitcheroo => 100,
        ModifierKind::GrisGrisCounter { .. } => 101,
    }
}

impl StateHash for ModifierKind {
    fn state_hash(&self, fnv: &mut Fnv) {
        fnv.u8(modifier_hash_tag(self));
        match *self {
            ModifierKind::Phased
            | ModifierKind::Flying
            | ModifierKind::FountainInvulnerable
            | ModifierKind::FountainPassive
            | ModifierKind::Stunned
            | ModifierKind::Shielded
            | ModifierKind::Feared
            | ModifierKind::Rooted
            | ModifierKind::Disarmed
            | ModifierKind::Broken
            | ModifierKind::BackdoorProtection
            | ModifierKind::Fortified
            | ModifierKind::TimedLife
            | ModifierKind::Illusion
            | ModifierKind::LampOff
            | ModifierKind::CaptureGuard
            | ModifierKind::ShrineReady
            | ModifierKind::RuneHaste
            | ModifierKind::RuneAmplifyDamage
            | ModifierKind::RuneArcane
            | ModifierKind::RuneInvisibility
            | ModifierKind::SpellImmunity
            | ModifierKind::RuneDisguise
            | ModifierKind::TwinGateActive
            | ModifierKind::HookFollowthrough
            | ModifierKind::WrathOfGod
            | ModifierKind::StormboltHide
            | ModifierKind::FingerOfDeathGrace
            | ModifierKind::Succubus
            | ModifierKind::VoodooRestorationHeal
            | ModifierKind::VoodooSwitcheroo => {}
            ModifierKind::EarthSpikeStun {
                damage,
                damage_amp_bp,
                land_at,
            } => {
                fnv.i32(damage);
                fnv.i32(damage_amp_bp);
                fnv.u32(land_at);
            }
            ModifierKind::FountainDamage { stacks }
            | ModifierKind::NeutralUpgrade { count: stacks }
            | ModifierKind::FleshHeap { count: stacks }
            | ModifierKind::Souls { count: stacks }
            | ModifierKind::FingerOfDeathKillCounter { count: stacks }
            | ModifierKind::CullingBladePermanent { count: stacks } => fnv.u32(stacks),
            ModifierKind::Mending { per_tick, breaks }
            | ModifierKind::Clarity { per_tick, breaks } => {
                fnv.i32(per_tick.raw);
                fnv.some(breaks);
            }
            ModifierKind::Fountain { hp_pct, mana_pct } => {
                fnv.i32(hp_pct);
                fnv.i32(mana_pct);
            }
            ModifierKind::Slowed { pct }
            | ModifierKind::Hastened { pct }
            | ModifierKind::Haste { pct }
            | ModifierKind::MagicBroken { pct }
            | ModifierKind::Ethereal { pct }
            | ModifierKind::MeatShield { amount: pct }
            | ModifierKind::RuneShield { left: pct }
            | ModifierKind::WarcryBarrier { left: pct }
            | ModifierKind::ManaDrainImmunity {
                magic_resist_pct: pct,
            }
            | ModifierKind::ToHellAndBackBuff {
                debuff_amp_pct: pct,
            }
            | ModifierKind::ToHellAndBackRespawnBuff { spell_amp_pct: pct }
            | ModifierKind::BerserkersCallArmor { armor: pct } => fnv.i32(pct),
            ModifierKind::Taunted { effect } => effect.state_hash(fnv),
            ModifierKind::BattleHunger {
                tick_damage,
                slow_pct,
                since,
                damage_amp_bp,
                facing_away,
                stacks_independently,
            } => {
                fnv.i32(tick_damage);
                fnv.u8(slow_pct);
                fnv.u32(since);
                fnv.i32(damage_amp_bp);
                fnv.some(facing_away);
                fnv.some(stacks_independently);
            }
            ModifierKind::BattleHungerSelfMoveSpeed { pct }
            | ModifierKind::OneManArmy { linger_ticks: pct } => fnv.u32(u32::from(pct)),
            ModifierKind::CounterHelix { count, ready_tick } => {
                fnv.u8(count);
                fnv.u32(ready_tick);
            }
            ModifierKind::CounterHelixDamageReduction { stacks } => fnv.u8(stacks),
            ModifierKind::CullingBladeBoost { armor, move_pct } => {
                fnv.i32(armor);
                fnv.u8(move_pct);
            }
            ModifierKind::Hexed { movespeed, effect } => {
                fnv.i32(movespeed);
                effect.state_hash(fnv);
            }
            ModifierKind::ManaDrain { move_pct, ally } => {
                fnv.i32(move_pct);
                fnv.some(ally);
            }
            ModifierKind::FingerOfDeathDelay {
                damage,
                damage_amp_bp,
                splash_radius,
                grace_ticks,
            } => {
                fnv.i32(damage);
                fnv.i32(damage_amp_bp);
                fnv.i32(splash_radius);
                fnv.u32(grace_ticks);
            }
            ModifierKind::FingerPunch { level, cleave_pct } => {
                fnv.u8(level);
                fnv.u8(cleave_pct);
            }
            ModifierKind::ShadowStrike {
                slow_pct,
                tick_damage,
                interval_ticks,
                since,
                scepter_scream,
                damage_amp_bp,
            } => {
                fnv.u8(slow_pct);
                fnv.i32(tick_damage);
                fnv.u32(u32::from(interval_ticks));
                fnv.u32(since);
                fnv.some(scepter_scream);
                fnv.i32(damage_amp_bp);
            }
            ModifierKind::SonicWaveDamage {
                total_damage,
                tick_rate_ticks,
                total_beats,
                beats_done,
                since,
                damage_amp_bp,
            } => {
                fnv.i32(total_damage);
                fnv.u32(u32::from(tick_rate_ticks));
                fnv.u32(u32::from(total_beats));
                fnv.u32(u32::from(beats_done));
                fnv.u32(since);
                fnv.i32(damage_amp_bp);
            }
            ModifierKind::SonicWaveKnockback {
                dir_x_milli,
                dir_y_milli,
                distance,
                total_ticks,
                step_done,
            } => {
                fnv.i32(i32::from(dir_x_milli));
                fnv.i32(i32::from(dir_y_milli));
                fnv.i32(distance);
                fnv.u32(u32::from(total_ticks));
                fnv.u32(u32::from(step_done));
            }
            ModifierKind::Warcry {
                armor,
                move_pct,
                undispellable,
            } => {
                fnv.i32(armor);
                fnv.i32(move_pct);
                fnv.some(undispellable);
            }
            ModifierKind::GodsStrength {
                damage_pct,
                slow_resist_pct,
            } => {
                fnv.i32(damage_pct);
                fnv.i32(slow_resist_pct);
            }
            ModifierKind::Guarded {
                armor,
                hp_per_second,
            } => {
                fnv.i32(armor);
                fnv.i32(hp_per_second);
            }
            ModifierKind::Inspired {
                hp_per_second,
                magic_resist_pct,
            } => {
                fnv.i32(hp_per_second);
                fnv.i32(magic_resist_pct);
            }
            ModifierKind::ArmorBroken { armor, magic_pct } => {
                fnv.i32(armor.raw);
                fnv.i32(magic_pct);
            }
            ModifierKind::Laid {
                item,
                since,
                potency,
            } => {
                fnv.i32(i32::from(item.0));
                fnv.i32(since as i32);
                if potency != bota_core::ItemPotency::FULL {
                    fnv.u8(0xDA);
                    potency.state_hash(fnv);
                }
            }
            ModifierKind::Burning {
                amount,
                kind,
                lethal,
            } => {
                fnv.i32(amount);
                fnv.u8(kind as u8);
                fnv.some(lethal);
            }
            ModifierKind::Shadowraze { stacks, slow_pct } => {
                fnv.u8(stacks);
                if slow_pct != 0 {
                    fnv.u8(0xB9);
                    fnv.u8(slow_pct);
                }
            }
            ModifierKind::Rot { level, since }
            | ModifierKind::VoodooRestorationAura { level, since } => {
                fnv.u8(level);
                fnv.u32(since);
            }
            ModifierKind::Maledict {
                dps,
                burst_pct,
                start_hp,
                burst_interval,
                bursts_done,
                total_bursts,
                since,
                damage_amp_bp,
                spread_on_death,
                spread_pct,
                spread_radius,
            } => {
                fnv.i32(dps);
                fnv.u8(burst_pct);
                fnv.i32(start_hp);
                fnv.u32(u32::from(burst_interval));
                fnv.u8(bursts_done);
                fnv.u8(total_bursts);
                fnv.u32(since);
                fnv.i32(damage_amp_bp);
                fnv.some(spread_on_death);
                fnv.u8(spread_pct);
                fnv.i32(spread_radius);
            }
            ModifierKind::GrisGrisCounter { gold, since } => {
                fnv.u32(gold);
                fnv.u32(since);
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
            }
            ModifierKind::Swallowed { lock_ticks } => fnv.u32(u32::from(lock_ticks)),
            ModifierKind::BloodGrenade { since } => fnv.u32(since),
            ModifierKind::Feasting { level, souls } => {
                fnv.u8(level);
                fnv.u32(u32::from(souls));
            }
            ModifierKind::FeastLinger { souls } => fnv.u32(u32::from(souls)),
            ModifierKind::Spell {
                ability,
                level,
                amount,
            } => {
                fnv.u32(u32::from(ability.id().0));
                fnv.u8(level);
                fnv.u32(u32::from(amount));
            }
            ModifierKind::Dismembered {
                level,
                bites,
                channel_ms,
            } => {
                fnv.u8(level);
                fnv.u8(bites);
                fnv.u32(u32::from(channel_ms));
            }
            ModifierKind::VisionGrant { side, day, night } => {
                fnv.team(side);
                fnv.i32(day);
                fnv.i32(night);
            }
            ModifierKind::RuneRegeneration { damped } => damped.state_hash(fnv),
            ModifierKind::Journey {
                ability,
                stops,
                throws,
            } => {
                ability.id().0.state_hash(fnv);
                stops.state_hash(fnv);
                throws.state_hash(fnv);
            }
            ModifierKind::Control { control, effect } => {
                control.state_hash(fnv);
                effect.0.state_hash(fnv);
            }
            ModifierKind::DelayedSpell { ability, level }
            | ModifierKind::AuraEmitter { ability, level } => {
                ability.id().0.state_hash(fnv);
                level.state_hash(fnv);
            }
            ModifierKind::BonusArmor { armor, effect } => {
                armor.state_hash(fnv);
                effect.0.state_hash(fnv);
            }
            ModifierKind::Recovery {
                health_pct,
                mana_pct,
            } => {
                fnv.i32(health_pct);
                fnv.i32(mana_pct);
            }
            ModifierKind::BottleRegeneration {
                hp_per_tick,
                mana_per_tick,
            } => {
                fnv.i32(hp_per_tick);
                fnv.i32(mana_per_tick);
            }
            ModifierKind::ItemBuff {
                item,
                index,
                amount,
                since,
            } => {
                item.0.state_hash(fnv);
                index.state_hash(fnv);
                amount.state_hash(fnv);
                since.state_hash(fnv);
            }
        }
    }
}

#[cfg(test)]
mod specimens {
    use super::*;
    use crate::engine::Specimen;

    impl Specimen for &'static MapDef {
        fn low() -> Self {
            bota_core::map_of(bota_proto::MapId(0))
        }

        fn high() -> Self {
            bota_core::map_of(bota_proto::MapId(1))
        }
    }

    impl Specimen for ObjectiveSet {
        fn low() -> Self {
            ObjectiveSet::NONE
        }

        fn high() -> Self {
            ObjectiveSet::of(bota_proto::ObjectiveKind::Outposts)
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
