//! What an entity can cast.

use bota_core::{
    AbilityValue, BonusRef, Dec, Lv, Talent, TalentTree, ability_def, attribute_bonus_floor,
    has_talent_key, learn_group, level_floor, rules,
};
use bota_proto::{AbilityId, Talents};

use crate::engine::{Fnv, StateHash};

/// One ability in a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityState {
    pub id: AbilityId,
    /// Level it stands at. Zero until it is learned.
    pub level: u8,
    /// Ticks until it may be cast again.
    pub cooldown: u32,
    /// Whether autocast / alt-cast is toggled on for this slot.
    pub auto_cast: bool,
}

/// The abilities an entity holds, in slot order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AbilityBook {
    /// Every slot, in the order they are shown.
    pub slots: Vec<AbilityState>,
    /// The talents it may learn. Absent for one with none, or when data-driven [`Self::talent_keys`] is used.
    pub tree: Option<&'static TalentTree>,
    /// Data-driven talent keys in [`bota_proto::TalentSlot`] order when `HeroDef::talents` is `None`.
    pub talent_keys: Option<&'static [&'static str; 8]>,
    /// The talents it has learned, by slot of its tree.
    pub talents: Talents,
    pub attribute_bonus: u8,
    /// Levels a tester's `LearnAbility` cheat gave for no point: they raise the abilities but
    /// are not counted among the points spent, so the hero's own points stay as they were.
    pub free_levels: u8,
    /// Learn group permanently enhanced by Eldwurm's Edda.
    pub edda_skill: Option<AbilityId>,
}

impl AbilityBook {
    pub fn slot(&self, index: usize) -> Option<&AbilityState> {
        self.slots.get(index)
    }

    /// Whether this book has a talent tree (either via [`Self::tree`] or [`Self::talent_keys`]).
    pub fn has_tree(&self) -> bool {
        self.tree.is_some() || self.talent_keys.is_some()
    }

    /// The Dota key of the talent at `slot`, if this book has a talent tree.
    pub fn talent_key(&self, slot: bota_proto::TalentSlot) -> Option<&'static str> {
        let idx = usize::from(slot.0);
        if let Some(tree) = self.tree {
            tree.get(idx).map(|t| t.key())
        } else if let Some(keys) = self.talent_keys {
            keys.get(idx).copied()
        } else {
            None
        }
    }

    /// Whether the talent with Dota key `key` has been learned in this book.
    pub fn has_talent_key(&self, key: &str) -> bool {
        if let Some(tree) = self.tree {
            has_talent_key(tree, self.talents, key)
        } else if let Some(keys) = self.talent_keys {
            bota_core::has_talent_key_in(keys, self.talents, key)
        } else {
            false
        }
    }

    pub fn has_talent(&self, talent: Talent) -> bool {
        if let Some(tree) = self.tree {
            bota_core::has_talent(tree, self.talents, talent)
        } else {
            self.has_talent_key(talent.key())
        }
    }

    /// An imported value at `level` (from zero), with the bonus of every talent learned here:
    /// what Dota's talents do to the values of an ability. The value is named where it is
    /// read, by [`AbilityData::value`](bota_core::AbilityData::value), so one that is missing
    /// fails the build.
    pub fn talented(&self, value: &AbilityValue, level: usize) -> Dec {
        value.talented_at_rank(level, |bonus| self.has_talent_key(bonus))
    }

    /// A typed value at `level` (from zero), with the bonus of every talent learned here:
    /// [`Self::talented`] without keys. Scepter and Shard are no talents, so add nothing.
    pub fn lv_talented(&self, value: &Lv, level: usize) -> Dec {
        if self.talents == Talents::default() {
            return Dec(bota_core::edda_value(level, |at| i64::from(value.at(at).0)) as i32);
        }
        Dec(bota_core::edda_value(level, |at| {
            i64::from(
                value
                    .held(at, |bonus| match bonus {
                        BonusRef::Talent { key, .. } => self.has_talent_key(key),
                        BonusRef::Scepter | BonusRef::Shard | BonusRef::HeroLevel => false,
                    })
                    .0,
            )
        }) as i32)
    }

    /// Skill points spent: on abilities and the Attribute Bonus. Talents
    /// are not among them: since Dota 7.40 they are learned with talent
    /// points of their own, nor is an ability a level grants.
    ///
    /// Slots sharing a learn group were paid for together, so the group
    /// counts once. The levels a cheat gave ([`Self::free_levels`]) were paid by nobody.
    pub fn points_spent(&self) -> u8 {
        (self.attribute_bonus
            + self
                .slots
                .iter()
                .enumerate()
                .filter(|(_, held)| {
                    let counted = match held.id {
                        AbilityId::ICARUS_DIVE_STOP
                        | AbilityId::LAUNCH_FIRE_SPIRIT
                        | AbilityId::SUN_RAY_STOP
                        | AbilityId::GYROSHELL_STOP
                        | AbilityId::ROLLUP_STOP => learn_group(held.id),
                        id => id,
                    };
                    !is_automatic_slot(counted)
                        && ability_def(counted).is_none_or(|def| {
                            def.granted_at.is_none()
                                && !def.granted_by_shard
                                && !def.granted_by_scepter
                        })
                })
                .filter(|(at, held)| {
                    let group = learn_group(held.id);
                    !self.slots[..*at]
                        .iter()
                        .any(|other| !is_automatic_slot(other.id) && learn_group(other.id) == group)
                })
                .map(|(_, held)| held.level.saturating_sub(self.edda_level(held.id)))
                .sum::<u8>())
        .saturating_sub(self.free_levels)
    }

    pub fn edda_level(&self, id: AbilityId) -> u8 {
        u8::from(self.edda_skill == Some(learn_group(id)))
    }

    pub fn max_level(&self, id: AbilityId) -> u8 {
        ability_def(id).map_or(0, |def| def.max_level + self.edda_level(id))
    }

    /// Whether a point could raise one slot at a hero level: one a point
    /// learns at all, a point unspent, room left in the ability, and the
    /// hero level its next level waits for.
    pub fn can_raise(&self, slot: usize, hero_level: u8) -> bool {
        let Some(ability) = self.slot(slot) else {
            return false;
        };
        if is_automatic_slot(ability.id) {
            return false;
        }
        let Some(def) = ability_def(ability.id) else {
            return false;
        };
        def.granted_at.is_none()
            && !def.granted_by_shard
            && !def.granted_by_scepter
            && ability.level < self.max_level(ability.id)
            && self.points_spent() < hero_level
            && hero_level
                >= level_floor(
                    def,
                    ability.level.saturating_sub(self.edda_level(ability.id)),
                )
    }

    pub(crate) fn can_raise_slot(&self, slot: usize) -> bool {
        self.slot(slot).is_some_and(|held| {
            !is_automatic_slot(held.id)
                && ability_def(held.id).is_some_and(|def| {
                    def.granted_at.is_none() && held.level < self.max_level(held.id)
                })
        })
    }

    pub(crate) fn raise_slot(&mut self, slot: usize) {
        let group = learn_group(self.slots[slot].id);
        for held in &mut self.slots {
            if learn_group(held.id) == group {
                if held.id == AbilityId::KEEN_TELEPORT && held.level == 0 {
                    held.cooldown = bota_core::heroes::tinker::KEEN_STARTING_COOLDOWN;
                }
                held.level += 1;
            }
        }
        self.sync_linked_levels();
    }

    pub(crate) fn sync_linked_levels(&mut self) {
        for index in 0..self.slots.len() {
            let parent = self.slots[index];
            for &child in bota_core::linked_sub_abilities(parent.id) {
                if !matches!(
                    child,
                    AbilityId::RAZE_MID | AbilityId::RAZE_FAR | AbilityId::STONE_CALLER
                ) && let Some(held) = self.slots.iter_mut().find(|held| held.id == child)
                    && let Some(def) = ability_def(child)
                {
                    let next = parent.level.min(def.max_level);
                    if held.id == AbilityId::KEEN_TELEPORT && held.level == 0 && next > 0 {
                        held.cooldown = bota_core::heroes::tinker::KEEN_STARTING_COOLDOWN;
                    }
                    held.level = next;
                }
            }
        }
    }

    /// Gives every ability its bearer's level opens ([`AbilityDef::granted_at`])
    /// its one level.
    ///
    /// [`AbilityDef::granted_at`]: bota_core::AbilityDef::granted_at
    pub fn grant(&mut self, level: u8) {
        for held in &mut self.slots {
            let opens = ability_def(held.id).and_then(|def| def.granted_at);
            if opens.is_some_and(|from| level >= from)
                || (level >= 1 && bota_core::is_hero_innate(held.id))
            {
                held.level = held.level.max(1);
            }
        }
    }

    /// Whether a point could go into the Attribute Bonus at a hero level:
    /// the book has a talent tree, which is where Dota keeps the bonus, a
    /// point is unspent, the bonus is below its last level, and the hero
    /// level has reached [`attribute_bonus_floor`].
    pub fn can_learn_attribute_bonus(&self, hero_level: u8) -> bool {
        self.has_tree()
            && self.attribute_bonus < rules::ATTRIBUTE_BONUS_MAX_LEVEL
            && self.points_spent() < hero_level
            && hero_level >= attribute_bonus_floor(self.attribute_bonus)
    }

    /// Spends a point on the Attribute Bonus when it could take one.
    pub fn learn_attribute_bonus(&mut self, hero_level: u8) -> bool {
        if !self.can_learn_attribute_bonus(hero_level) {
            return false;
        }
        self.attribute_bonus += 1;
        true
    }

    /// Spends the point of a level up on the Attribute Bonus by itself when
    /// no slot could take it, as Dota does: "levels up automatically if all
    /// ability points are spent on the hero's respective abilities"
    /// (Liquipedia, *Attributes*; level 15, 16, 17 and 19 to 22 for a hero
    /// with four abilities).
    pub fn auto_attribute_bonus(&mut self, hero_level: u8) {
        if !(0..self.slots.len()).any(|slot| self.can_raise(slot, hero_level)) {
            self.learn_attribute_bonus(hero_level);
        }
    }
}

impl StateHash for AbilityState {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.id.state_hash(fnv);
        self.level.state_hash(fnv);
        self.cooldown.state_hash(fnv);
        // Emit 0 bytes when off so existing non-alt-cast hashes are unchanged.
        if self.auto_cast {
            0xACu8.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for AbilityState {
    fn low() -> Self {
        AbilityState {
            id: crate::engine::Specimen::low(),
            level: crate::engine::Specimen::low(),
            cooldown: crate::engine::Specimen::low(),
            auto_cast: false,
        }
    }

    fn high() -> Self {
        AbilityState {
            id: crate::engine::Specimen::high(),
            level: crate::engine::Specimen::high(),
            cooldown: crate::engine::Specimen::high(),
            auto_cast: true,
        }
    }
}

/// The talent tree is the hero's own and never changes, so only what has been learned goes in.
impl StateHash for AbilityBook {
    fn state_hash(&self, fnv: &mut Fnv) {
        let AbilityBook {
            slots,
            tree: _,
            talent_keys: _,
            talents,
            attribute_bonus,
            free_levels,
            edda_skill,
        } = self;
        slots.state_hash(fnv);
        talents.state_hash(fnv);
        attribute_bonus.state_hash(fnv);
        // Only a cheat gives free levels: a match without one hashes as it did before.
        if *free_levels != 0 {
            0xF1u8.state_hash(fnv);
            free_levels.state_hash(fnv);
        }
        if let Some(skill) = edda_skill {
            fnv.u8(0x68);
            skill.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for AbilityBook {
    fn low() -> Self {
        AbilityBook {
            slots: crate::engine::Specimen::low(),
            tree: None,
            talent_keys: None,
            talents: crate::engine::Specimen::low(),
            attribute_bonus: crate::engine::Specimen::low(),
            free_levels: 0,
            edda_skill: None,
        }
    }

    fn high() -> Self {
        AbilityBook {
            slots: crate::engine::Specimen::high(),
            tree: None,
            talent_keys: None,
            talents: crate::engine::Specimen::high(),
            attribute_bonus: crate::engine::Specimen::high(),
            free_levels: 1,
            edda_skill: Some(AbilityId::ARCTIC_BURN),
        }
    }
}

fn is_automatic_slot(id: AbilityId) -> bool {
    (crate::game::is_non_learnable_extra_ability(id)
        && !matches!(id, AbilityId::RAZE_MID | AbilityId::RAZE_FAR))
        || bota_core::NeutralAbility::of(id).is_some()
}
