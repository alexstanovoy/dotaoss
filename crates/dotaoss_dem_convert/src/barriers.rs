//! The damage barriers a unit wears, and what is left of each.
//!
//! Dota tells no barrier as such. Each modifier that is one keeps the amount in a field of its own
//! choice: some what is left, falling to none as it soaks, and some what it has taken so far, from
//! none up to the whole.

use crate::derived_stats::CasterFacts;
use crate::modifiers::LiveModifier;
use dotaoss_core::{Lv, NeutralAbility, WATER_BUBBLE_EFFECT};
use dotaoss_proto::BarrierKind::{All, Magical, Physical};
use dotaoss_proto::{AbilityId, BarrierKind, BarrierView, EffectId, Inflictor, ItemId};

/// The share of its values an artifact works with once a Dormant Curio has raised it, in percent.
const CURIO_PCT: i32 = 130;

/// Past any barrier of the game: a corrupt replay may tell more.
const MOST_POINTS: f32 = 1_000_000.0;

/// A modifier that may be a barrier, and who laid it on whom.
pub(crate) struct Worn<'a> {
    pub modifier: &'a LiveModifier,
    /// Looked up for what is a barrier alone, as few modifiers are.
    pub inflictor: &'a dyn Fn() -> Option<Inflictor>,
    pub caster: &'a dyn Fn() -> Option<CasterFacts>,
    pub max_hp: i32,
}

/// What a modifier's field counts. One that tells nothing has soaked nothing yet.
enum Amount {
    Left(Option<i32>),
    Taken(Option<i32>),
}
use Amount::{Left, Taken};

/// A barrier as Dota keeps it, with what it is of when the replay does not say.
struct Told {
    kind: BarrierKind,
    whole: i32,
    amount: Amount,
    source: Option<Inflictor>,
}

/// The barrier that a buff of Dota's is besides, which the server lays as an effect of its own.
/// None once it is spent.
pub(crate) fn barrier_beside(effect: EffectId, modifier: &LiveModifier) -> Option<EffectId> {
    match effect {
        EffectId::RAID_BOSS_BUFF if modifier.armor > Some(0) => Some(EffectId::RAID_BOSS_BARRIER),
        EffectId::BULLDOZE if modifier.fade_time.map(points) > Some(0) => {
            Some(EffectId::BULLDOZE_BARRIER)
        }
        EffectId::MARCI_BODYGUARDED
            if modifier.damage.unwrap_or(0).max(0)
                < marci_bodyguard_whole(modifier.ability_level) =>
        {
            Some(EffectId::MARCI_BODYGUARD_BARRIER)
        }
        _ => None,
    }
}

/// Full shared barrier capacity of Marci's Bodyguard at `ability_level` (including Edda rank 5).
fn marci_bodyguard_whole(ability_level: i32) -> i32 {
    use dotaoss_core::heroes::marci::data::MARCI_BODYGUARD_V as BODYGUARD;
    let rank = usize::try_from(ability_level.max(1) - 1).unwrap_or(0);
    let thousandths = dotaoss_core::edda_value(BODYGUARD.shared_barrier.ranks(), rank, |r| {
        i64::from(BODYGUARD.shared_barrier.at(r).0)
    });
    i32::try_from(thousandths / 1_000).unwrap_or(i32::MAX)
}

impl Worn<'_> {
    /// The barrier that `effect` is, unless it is none or is spent.
    pub(crate) fn barrier(&self, effect: EffectId) -> Option<BarrierView> {
        if effect == EffectId::REFRACTION_ABSORB {
            let mut one = Vec::with_capacity(1);
            self.refraction_barriers(&mut one, 1);
            return one.into_iter().next();
        }
        let told = (self.of_a_spell(effect))
            .or_else(|| self.of_a_spell_that_tells_its_whole(effect))
            .or_else(|| self.of_an_item(effect))?;
        let shown = barrier_beside(effect, self.modifier).unwrap_or(effect);
        self.view(told, Some(shown))
    }

    /// Appends all active barriers carried by `effect` into `out`, stopping at `limit`.
    /// Templar Assassin's Refraction emits one per-instance barrier per remaining charge.
    pub(crate) fn barriers(&self, effect: EffectId, out: &mut Vec<BarrierView>, limit: usize) {
        if out.len() >= limit {
            return;
        }
        if effect == EffectId::REFRACTION_ABSORB {
            self.refraction_barriers(out, limit);
            return;
        }
        if let Some(view) = self.barrier(effect) {
            out.push(view);
        }
    }

    fn refraction_barriers(&self, out: &mut Vec<BarrierView>, limit: usize) {
        use dotaoss_core::heroes::templar_assassin::data::TEMPLAR_ASSASSIN_REFRACTION_V as REFRACTION;
        let per_instance = self.value(&REFRACTION.shield_per_instance, 1);
        if per_instance <= 0 {
            return;
        }
        let stacks = self.modifier.stack_count.max(1);
        let taken = self.modifier.damage.unwrap_or(0).max(0);
        let full_spent = (taken / per_instance).min(stacks);
        let left_instances = stacks - full_spent;
        if left_instances <= 0 {
            return;
        }
        let partial_taken = taken % per_instance;
        let inflictor = (self.inflictor)().or(Some(Inflictor::Ability(AbilityId::REFRACTION)));
        let max_u32 = per_instance as u32;
        let count = usize::try_from(left_instances)
            .unwrap_or(usize::MAX)
            .min(limit.saturating_sub(out.len()));
        for idx in 0..count {
            let remaining = if idx == 0 {
                (per_instance - partial_taken) as u32
            } else {
                max_u32
            };
            out.push(BarrierView {
                kind: All,
                remaining,
                maximum: max_u32,
                effect: Some(EffectId::REFRACTION_ABSORB),
                inflictor,
            });
        }
    }

    /// What is left of a Safety Bubble, which no effect shows. It is whole again once its wearer
    /// has gone unhurt for a while.
    pub(crate) fn safety_bubble(&self) -> Option<BarrierView> {
        let item = ItemId::SAFETY_BUBBLE;
        let bubble = dotaoss_core::item_def(item)?;
        let potency = if self.modifier.ability_level > 1 {
            CURIO_PCT
        } else {
            100
        };
        let told = Told {
            kind: All,
            whole: bubble.curio_value("shield", bubble.value_int("shield"), potency),
            amount: Taken(self.modifier.armor),
            source: Some(Inflictor::Item(item)),
        };
        self.view(told, None)
    }

    fn view(&self, told: Told, effect: Option<EffectId>) -> Option<BarrierView> {
        let left = match told.amount {
            Left(left) => left.unwrap_or(told.whole),
            Taken(taken) => told.whole.saturating_sub(taken.unwrap_or(0).max(0)),
        };
        let remaining = u32::try_from(left).ok().filter(|&left| left > 0)?;
        Some(BarrierView {
            kind: told.kind,
            remaining,
            maximum: remaining.max(u32::try_from(told.whole).unwrap_or(0)),
            effect,
            inflictor: (self.inflictor)().or(told.source),
        })
    }

    /// A barrier of a spell whose whole is a value of that spell.
    fn of_a_spell(&self, effect: EffectId) -> Option<Told> {
        use dotaoss_core::heroes::{
            abaddon::data::ABADDON_APHOTIC_SHIELD_V as APHOTIC_SHIELD,
            ember_spirit::data::EMBER_SPIRIT_FLAME_GUARD_V as FLAME_GUARD,
            marci::data::MARCI_BODYGUARD_V as BODYGUARD,
            oracle::data::ORACLE_DIVINERS_DECK_V as DIVINERS_DECK,
            pangolier::data::PANGOLIER_SHIELD_CRASH_V as SHIELD_CRASH,
            skywrath_mage::data::SKYWRATH_MAGE_SHIELD_OF_THE_SCION_V as SCION,
            spirit_breaker::data::SPIRIT_BREAKER_BULLDOZE_V as BULLDOZE,
            sven::data::SVEN_WARCRY_V as WARCRY,
            vengefulspirit::data::VENGEFULSPIRIT_NETHER_SWAP_V as NETHER_SWAP,
        };
        let held = self.modifier;
        let stacks = held.stack_count.max(1);
        let (kind, whole, amount, ability) = match effect {
            EffectId::APHOTIC_SHIELD => {
                let whole = self.value(&APHOTIC_SHIELD.damage_absorb, 1);
                (All, whole, Taken(held.damage), AbilityId::APHOTIC_SHIELD)
            }
            EffectId::FLAME_GUARD => {
                let whole = self.value(&FLAME_GUARD.absorb_amount, 1);
                (Magical, whole, Left(held.armor), AbilityId::FLAME_GUARD)
            }
            EffectId::SHIELD_OF_THE_SCION_BARRIER => {
                let whole = self.value(&SCION.damage_barrier, stacks);
                let ability = AbilityId::SHIELD_OF_THE_SCION;
                (Magical, whole, Taken(held.armor), ability)
            }
            EffectId::WARCRY_BARRIER => {
                let whole = self.value(&WARCRY.base_barrier_amount, 1);
                (Physical, whole, Left(held.damage), AbilityId::WARCRY)
            }
            EffectId::SHIELD_CRASH_BUFF => {
                let single_hero = self.value(&SHIELD_CRASH.base_shield, 1)
                    + self.value(&SHIELD_CRASH.hero_shield, 1);
                let whole = single_hero.max(held.peak_armor.unwrap_or(0));
                (All, whole, Left(held.armor), AbilityId::SHIELD_CRASH)
            }
            EffectId::NETHER_SWAP_SHIELD => {
                let whole = self.value(&NETHER_SWAP.damage, 1);
                (All, whole, Taken(held.armor), AbilityId::NETHER_SWAP)
            }
            EffectId::BULLDOZE => {
                let whole = self.value(&BULLDOZE.damage_barrier, 1);
                let left = held.fade_time.map_or(0, points);
                (All, whole, Left(Some(left)), AbilityId::BULLDOZE)
            }
            // The two share one, and what they deal gives some of it back.
            EffectId::MARCI_BODYGUARDED => {
                let whole = self.value(&BODYGUARD.shared_barrier, 1);
                (All, whole, Taken(held.damage), AbilityId::MARCI_BODYGUARD)
            }
            EffectId::ORACLE_DECK_THE_TOWER => {
                let whole = self.value(&DIVINERS_DECK.barrier_amount, 1);
                (All, whole, Taken(held.armor), AbilityId::DIVINERS_DECK)
            }
            WATER_BUBBLE_EFFECT => {
                let Some(Inflictor::Ability(bubble)) = (self.inflictor)() else {
                    return None;
                };
                (Magical, self.bubble(bubble)?, Taken(held.damage), bubble)
            }
            _ => return None,
        };
        Some(Told {
            kind,
            whole,
            amount,
            source: Some(Inflictor::Ability(ability)),
        })
    }

    /// A barrier whose modifier tells the whole too, which hangs on more than a spell's level.
    fn of_a_spell_that_tells_its_whole(&self, effect: EffectId) -> Option<Told> {
        let held = self.modifier;
        let (kind, whole, amount, ability) = match effect {
            EffectId::RAID_BOSS_BUFF => {
                let ability = Some(AbilityId::RAID_BOSS);
                (Physical, held.damage, Left(held.armor), ability)
            }
            EffectId::OVERWHELMING_ODDS_SHIELD => {
                let ability = Some(AbilityId::OVERWHELMING_ODDS);
                (All, held.damage, Taken(held.armor), ability)
            }
            EffectId::OBJURGATION_BARRIER => {
                (All, held.fade_time.map(points), Taken(held.armor), None)
            }
            EffectId::CRYSTAL_NOVA_BARRIER => {
                let ability = Some(AbilityId::CRYSTAL_NOVA);
                (Physical, held.damage, Left(held.armor), ability)
            }
            EffectId::RESONANT_PULSE_BARRIER => {
                let ability = Some(AbilityId::RESONANT_PULSE);
                (Physical, held.bonus_health, Left(held.armor), ability)
            }
            EffectId::MINIBOSS_UNYIELDING_SHIELD => {
                let ability = Some(AbilityId::MINIBOSS_UNYIELDING_SHIELD);
                let whole = points(held.channel_time);
                let taken = held.move_slow.map(whole_points);
                (All, Some(whole), Taken(taken), ability)
            }
            // It soaks half of its wearer's health.
            EffectId::RUNE_SHIELD => (All, Some(self.max_hp / 2), Taken(held.armor), None),
            EffectId::TELEPORTATION_SHIELD => {
                let left = Some(held.armor.or(held.damage).unwrap_or(0));
                (
                    All,
                    held.bonus_health,
                    Left(left),
                    Some(AbilityId::TELEPORTATION),
                )
            }
            EffectId::REACTIVE_ARMOR_BOMB => {
                let left = Some(held.armor.or(held.damage).unwrap_or(0));
                (
                    All,
                    held.bonus_health,
                    Left(left),
                    Some(AbilityId::REACTIVE_ARMOR),
                )
            }
            _ => return None,
        };
        Some(Told {
            kind,
            whole: whole.unwrap_or(0),
            amount,
            source: ability.map(Inflictor::Ability),
        })
    }

    fn of_an_item(&self, effect: EffectId) -> Option<Told> {
        let held = self.modifier;
        let left = Left(held.armor);
        let (kind, whole, amount, item) = match effect {
            EffectId::PIPE_BARRIER => (Magical, "barrier_block", left, ItemId::PIPE),
            EffectId::GLIMMER_CAPE_FADE => (Magical, "barrier_block", left, ItemId::GLIMMER_CAPE),
            EffectId::PAVISE_SHIELD => {
                let of_crest = (self.inflictor)() == Some(Inflictor::Item(ItemId::SOLAR_CREST));
                let item = if of_crest {
                    ItemId::SOLAR_CREST
                } else {
                    ItemId::PAVISE
                };
                (Physical, "absorb_amount", left, item)
            }
            EffectId::ASH_LEGION_SHIELD => {
                (Physical, "block_amount", left, ItemId::ASH_LEGION_SHIELD)
            }
            EffectId::ROYALE_WITH_CHEESE_SHIELD => {
                let taken = Taken(held.armor);
                (All, "shield", taken, ItemId::ROYALE_WITH_CHEESE)
            }
            EffectId::CONSECRATED_WRAPS_BARRIER => {
                return Some(Told {
                    kind: All,
                    whole: held.bonus_health.unwrap_or(0),
                    amount: left,
                    source: Some(Inflictor::Item(ItemId::CONSECRATED_WRAPS)),
                });
            }
            _ => return None,
        };
        Some(Told {
            kind,
            whole: dotaoss_core::item_def(item)?.value_int(whole),
            amount,
            source: Some(Inflictor::Item(item)),
        })
    }

    /// So many times a value of the spell, at its level (including Eldwurm's Edda rank 5) and with
    /// what its caster has learned.
    fn value(&self, value: &Lv, times: i32) -> i32 {
        let rank = usize::try_from(self.modifier.ability_level.max(1) - 1).unwrap_or(0);
        let caster = (self.caster)();
        let one = dotaoss_core::edda_value(value.ranks(), rank, |r| {
            i64::from(
                caster
                    .map_or_else(
                        || value.at(r),
                        |caster| value.held_at_hero_level(r, caster.level, |by| caster.holds(by)),
                    )
                    .0,
            )
        });
        let thousandths = one.saturating_mul(i64::from(times));
        i32::try_from(thousandths / 1_000).unwrap_or(i32::MAX)
    }

    /// What one of the frogmen's bubbles soaks.
    fn bubble(&self, ability: AbilityId) -> Option<i32> {
        use dotaoss_core::{Act, Spell};
        let Spell::Cast {
            act: Act::Bubble { absorb, .. },
            ..
        } = NeutralAbility::of(ability)?.spell()
        else {
            return None;
        };
        let level = u8::try_from(self.modifier.ability_level.max(1)).unwrap_or(u8::MAX);
        Some(dotaoss_core::at_level(absorb, level))
    }
}

/// The points an amount comes to, a last part of one counted as a whole.
fn points(amount: f32) -> i32 {
    whole_points(amount.ceil())
}

fn whole_points(amount: f32) -> i32 {
    amount.clamp(0.0, MOST_POINTS) as i32
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use dotaoss_proto::{HeroId, Talents};

    pub(crate) const NOTHING_TOLD: LiveModifier = LiveModifier {
        parent_index: 1,
        parent_handle: 1,
        mod_index: 0,
        serial_num: 1,
        modifier_class: Some(0),
        ability_level: 1,
        stack_count: 0,
        damage: None,
        armor: None,
        peak_armor: None,
        bonus_health: None,
        move_slow: None,
        activity: None,
        movement_speed: None,
        creation_time: 10.0,
        duration: 10.0,
        channel_time: 0.0,
        caster_handle: None,
        aura_owner_handle: None,
        aura: false,
        ability_handle: None,
        custom_entity_handle: None,
        v_end: None,
        subtle: false,
        has_scepter: false,
        fade: None,
        fade_time: None,
        effectiveness: 100.0,
    };

    fn worn(modifier: &LiveModifier) -> Worn<'_> {
        Worn {
            modifier,
            inflictor: &|| None,
            caster: &|| None,
            max_hp: 1_000,
        }
    }

    /// What is left of a barrier and the whole of it.
    fn left(effect: EffectId, modifier: LiveModifier) -> Option<(u32, u32)> {
        (worn(&modifier).barrier(effect)).map(|barrier| (barrier.remaining, barrier.maximum))
    }

    fn having_learned(hero: HeroId, talents: &[&str]) -> CasterFacts {
        let mut learned = Talents::default();
        for slot in (0..8).filter_map(dotaoss_proto::TalentSlot::new) {
            let with = learned.with(slot).expect("a free slot");
            if (talents.iter()).any(|key| dotaoss_core::has_talent_key_of(hero, with, key))
                && !(talents.iter()).any(|key| dotaoss_core::has_talent_key_of(hero, learned, key))
            {
                learned = with;
            }
        }
        CasterFacts {
            hero,
            talents: learned,
            level: 25,
            scepter: false,
            shard: false,
        }
    }

    #[test]
    fn a_barrier_that_counts_what_it_took_is_told_by_what_is_left() {
        let armor = |taken| LiveModifier {
            armor: Some(taken),
            ..NOTHING_TOLD
        };
        for (effect, modifier, told) in [
            (EffectId::ROYALE_WITH_CHEESE_SHIELD, armor(84), (416, 500)),
            (EffectId::ORACLE_DECK_THE_TOWER, armor(242), (158, 400)),
            (EffectId::RUNE_SHIELD, armor(120), (380, 500)),
            (
                EffectId::OVERWHELMING_ODDS_SHIELD,
                LiveModifier {
                    damage: Some(59),
                    ..armor(36)
                },
                (23, 59),
            ),
            (
                EffectId::OBJURGATION_BARRIER,
                LiveModifier {
                    fade_time: Some(221.55),
                    ..armor(18)
                },
                (204, 222),
            ),
            (
                EffectId::APHOTIC_SHIELD,
                LiveModifier {
                    damage: Some(38),
                    ..NOTHING_TOLD
                },
                (82, 120),
            ),
        ] {
            assert_eq!(left(effect, modifier), Some(told), "{effect:?}");
        }
    }

    #[test]
    fn a_barrier_nothing_struck_yet_is_whole() {
        let unhurt = LiveModifier {
            armor: Some(0),
            damage: Some(91),
            ..NOTHING_TOLD
        };
        assert_eq!(
            left(EffectId::OVERWHELMING_ODDS_SHIELD, unhurt),
            Some((91, 91))
        );
        let bubble = worn(&unhurt).safety_bubble().expect("a whole bubble");
        assert_eq!((bubble.remaining, bubble.maximum), (125, 125));
    }

    #[test]
    fn a_spent_barrier_is_told_no_more() {
        let spent = LiveModifier {
            ability_level: 4,
            damage: Some(330),
            ..NOTHING_TOLD
        };
        assert_eq!(left(EffectId::MARCI_BODYGUARDED, spent), None);
        let popped = LiveModifier {
            armor: Some(125),
            ..NOTHING_TOLD
        };
        assert_eq!(worn(&popped).safety_bubble(), None);
        let broken = LiveModifier {
            armor: Some(0),
            damage: Some(91),
            ..NOTHING_TOLD
        };
        assert_eq!(left(EffectId::RAID_BOSS_BUFF, broken), None);
    }

    #[test]
    fn the_barrier_two_share_under_bodyguard_is_of_the_spells_level() {
        let taken = |level, damage| LiveModifier {
            ability_level: level,
            damage: Some(damage),
            ..NOTHING_TOLD
        };
        let effect = EffectId::MARCI_BODYGUARDED;
        assert_eq!(left(effect, taken(4, 287)), Some((13, 300)));
        assert_eq!(left(effect, taken(1, 21)), Some((99, 120)));
        let shared = worn(&taken(1, 21)).barrier(effect).expect("a barrier");
        assert_eq!(shared.effect, Some(EffectId::MARCI_BODYGUARD_BARRIER));
    }

    #[test]
    fn a_raid_bosss_barrier_is_told_beside_his_haste() {
        let portal = LiveModifier {
            armor: Some(47),
            damage: Some(91),
            movement_speed: Some(13),
            ..NOTHING_TOLD
        };
        let barrier = worn(&portal)
            .barrier(EffectId::RAID_BOSS_BUFF)
            .expect("a barrier");
        assert_eq!((barrier.remaining, barrier.maximum), (47, 91));
        assert_eq!(barrier.kind, Physical);
        assert_eq!(barrier.effect, Some(EffectId::RAID_BOSS_BARRIER));
        assert_eq!(
            barrier.inflictor,
            Some(Inflictor::Ability(AbilityId::RAID_BOSS))
        );
    }

    #[test]
    fn the_tormentors_shield_tells_its_growing_whole_and_what_it_has_taken() {
        let shield = LiveModifier {
            channel_time: 5_080.444,
            move_slow: Some(14.168_7),
            fade_time: Some(100.0),
            ..NOTHING_TOLD
        };
        assert_eq!(
            left(EffectId::MINIBOSS_UNYIELDING_SHIELD, shield),
            Some((5_067, 5_081))
        );
    }

    #[test]
    fn a_whole_barrier_counts_what_its_caster_has_learned() {
        let shielded = |fade_time| LiveModifier {
            ability_level: 4,
            fade_time,
            armor: Some(400),
            ..NOTHING_TOLD
        };
        let whole = |hero, talent, effect, modifier: LiveModifier| {
            let caster = Some(having_learned(hero, &[talent]));
            let worn = Worn {
                caster: &|| caster,
                ..worn(&modifier)
            };
            (worn.barrier(effect)).map(|barrier| (barrier.remaining, barrier.maximum))
        };
        assert_eq!(
            whole(
                HeroId::EMBER_SPIRIT,
                "special_bonus_unique_ember_spirit_1",
                EffectId::FLAME_GUARD,
                shielded(None)
            ),
            Some((400, 465))
        );
        let bulldoze = |left| {
            whole(
                HeroId::SPIRIT_BREAKER,
                "special_bonus_unique_spirit_breaker_shield",
                EffectId::BULLDOZE,
                shielded(Some(left)),
            )
        };
        assert_eq!(bulldoze(240.155_98), Some((241, 375)));
        assert_eq!(bulldoze(0.0), None);
    }

    #[test]
    fn a_safety_bubble_a_curio_raised_soaks_a_third_more() {
        let raised = LiveModifier {
            ability_level: 2,
            armor: Some(62),
            ..NOTHING_TOLD
        };
        let bubble = worn(&raised).safety_bubble().expect("a bubble");
        assert_eq!((bubble.remaining, bubble.maximum), (100, 162));
        assert_eq!(bubble.effect, None);
    }

    #[test]
    fn a_frogmans_bubble_soaks_what_its_spell_says() {
        let small = AbilityId(
            dotaoss_core::ABILITIES
                .iter()
                .find(|ability| ability.key == "frogmen_water_bubble_small")
                .expect("the spell")
                .id
                .0,
        );
        let struck = LiveModifier {
            damage: Some(18),
            ..NOTHING_TOLD
        };
        let bubble = Worn {
            inflictor: &|| Some(Inflictor::Ability(small)),
            ..worn(&struck)
        };
        let whole = bubble.bubble(small).expect("a bubble");
        assert!(whole > 18);
        let told = bubble.barrier(WATER_BUBBLE_EFFECT).expect("a barrier");
        assert_eq!(
            (told.remaining, told.maximum),
            (whole as u32 - 18, whole as u32)
        );
        assert_eq!(told.kind, Magical);
    }

    #[test]
    fn a_corrupt_amount_is_told_within_bounds() {
        for amount in [f32::NAN, f32::INFINITY, f32::MIN] {
            let corrupt = LiveModifier {
                ability_level: i32::MIN,
                stack_count: i32::MAX,
                armor: Some(i32::MIN),
                damage: Some(i32::MAX),
                bonus_health: Some(i32::MIN),
                channel_time: amount,
                move_slow: Some(amount),
                fade_time: Some(amount),
                ..NOTHING_TOLD
            };
            for effect in dotaoss_core::EFFECTS.iter().map(|effect| effect.id) {
                if let Some(barrier) = worn(&corrupt).barrier(effect) {
                    assert!(barrier.remaining > 0);
                    assert!(barrier.remaining <= barrier.maximum);
                }
            }
        }
    }

    #[test]
    fn barrier_from_modifier_handles_fractional_dec_and_all_barrier_effects() {
        // Skywrath Mage Shield of the Scion uses fractional Dec ("13.5") at level 1.
        // Calling `.int()` here would panic; thousandths scaling must yield 27 for 2 stacks.
        let struck = LiveModifier {
            stack_count: 2,
            armor: Some(20),
            ..NOTHING_TOLD
        };
        let sky = worn(&struck)
            .barrier(EffectId::SHIELD_OF_THE_SCION_BARRIER)
            .expect("skywrath barrier must project without panicking");
        assert_eq!(sky.kind, Magical);
        assert_eq!(sky.remaining, 7);
        assert_eq!(sky.maximum, 27);

        // Safety Bubble rides without a visible EffectId.
        let struck = LiveModifier {
            armor: Some(90),
            ..NOTHING_TOLD
        };
        let bubble = worn(&struck)
            .safety_bubble()
            .expect("safety bubble barrier must project");
        assert_eq!(bubble.kind, All);
        assert_eq!(bubble.remaining, 35);
        assert!(bubble.maximum >= 90);
        assert_eq!(bubble.effect, None);

        // Exercise every keyed EffectId branch across levels 1..=4 to prove no panic on any level.
        for effect in [
            EffectId::APHOTIC_SHIELD,
            EffectId::PIPE_BARRIER,
            EffectId::GLIMMER_CAPE_FADE,
            EffectId::PAVISE_SHIELD,
            EffectId::ASH_LEGION_SHIELD,
            EffectId::CONSECRATED_WRAPS_BARRIER,
            EffectId::FLAME_GUARD,
            EffectId::CRYSTAL_NOVA_BARRIER,
            EffectId::RESONANT_PULSE_BARRIER,
            EffectId::SHIELD_CRASH_BUFF,
            EffectId::WARCRY_BARRIER,
            EffectId::SHIELD_OF_THE_SCION_BARRIER,
            EffectId::RUNE_SHIELD,
            EffectId::REFRACTION_ABSORB,
            EffectId::BULLDOZE,
            EffectId::ROYALE_WITH_CHEESE_SHIELD,
        ] {
            for level in 1..=4 {
                let modifier = LiveModifier {
                    ability_level: level,
                    stack_count: 2,
                    armor: Some(5),
                    damage: Some(10),
                    bonus_health: Some(200),
                    fade_time: Some(50.0),
                    ..NOTHING_TOLD
                };
                let barrier = worn(&modifier)
                    .barrier(effect)
                    .unwrap_or_else(|| panic!("{effect:?} level {level} must produce a barrier"));
                assert!(barrier.remaining > 0 && barrier.remaining <= barrier.maximum);
            }
        }
    }
}
