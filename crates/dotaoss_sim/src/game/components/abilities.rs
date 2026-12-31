//! What an entity can cast.

use dotaoss_core::passive_policy::autocast_on_learn;
use dotaoss_core::rank::Rank;
use dotaoss_core::{
    AbilityValue, AoeBonus, BonusRef, Dec, Lv, Talent, TalentTree, ability_def,
    attribute_bonus_floor, has_talent_key, learn_group, level_floor, rules,
};
use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{AbilityId, Talents};

use crate::engine::{Fnv, Specimen, StateHash};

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

impl AbilityState {
    /// The rank it stands at, once it is learned.
    pub fn rank(&self) -> Option<Rank> {
        Rank::learned(self.level)
    }

    /// Puts it at `level`. Learning it turns on an autocast that starts on.
    pub fn set_level(&mut self, level: u8) {
        if self.rank().is_none() && level > 0 && autocast_on_learn(self.id) {
            self.auto_cast = true;
        }
        self.level = level;
    }
}

pub const MAX_BOOK_ENTRIES: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[specimen(low = NativeFixed, high = Stolen)]
pub enum SlotProvenance {
    #[state_hash(tag = 0)]
    #[default]
    NativeFixed,
    #[state_hash(tag = 1)]
    DynamicInvoked { order: u8 },
    #[state_hash(tag = 2)]
    StanceBound { discipline: u8, hud_slot: u8 },
    #[state_hash(tag = 3)]
    Stolen {
        grant_id: u32,
        expires_at: u32,
        cast_point_ms: u16,
        scepter_second: bool,
        /// `None` for the stolen spell, else the stolen spell this entry is a companion of.
        companion_of: Option<AbilityId>,
        /// The donor's Quas, Wex and Exort levels when the spell was stolen, which a stolen
        /// invoked spell's values follow; zeros for any other spell.
        donor_orbs: [u8; 3],
    },
    #[state_hash(tag = 4)]
    MorphedOverlay { original_slot: u8 },
    #[state_hash(tag = 5)]
    InfestHost,
}

impl SlotProvenance {
    /// Cast point in milliseconds a stolen spell or stolen companion uses under Spell Steal:
    /// instant (`0`) stays instant, `NORMAL_WHEN_STOLEN` keeps its native cast point, and any
    /// other stolen spell is capped at `150ms`.
    pub fn stolen_cast_point_ms(ability: AbilityId) -> u16 {
        ability_def(ability).map_or(0, |def| {
            if def.point == 0 || def.behavior.has(dotaoss_core::Behavior::NORMAL_WHEN_STOLEN) {
                u16::try_from(def.point).unwrap_or(u16::MAX)
            } else {
                u16::try_from(def.point.min(150)).unwrap_or(150)
            }
        })
    }

    /// A stolen grant's source for an entry holding `companion` of its spell `spell`;
    /// any other source as it is. The companion computes its own stolen cast point so an
    /// instant sub-ability (e.g. Ethereal Jaunt) does not inherit its parent spell's windup.
    pub fn as_companion_of(self, spell: AbilityId, companion: AbilityId) -> Self {
        match self {
            Self::Stolen {
                grant_id,
                expires_at,
                scepter_second,
                donor_orbs,
                ..
            } => Self::Stolen {
                grant_id,
                expires_at,
                cast_point_ms: Self::stolen_cast_point_ms(companion),
                scepter_second,
                companion_of: Some(spell),
                donor_orbs,
            },
            other => other,
        }
    }

    pub fn expires_by(self, tick: u32) -> bool {
        matches!(self, Self::Stolen { expires_at, .. } if expires_at <= tick)
    }

    /// Whether `self` and `other` belong to the same charge-bearing spell grant across a book
    /// edit (such as a Scepter steal moving between slots).
    pub fn same_charge_grant(self, other: Self) -> bool {
        match (self, other) {
            (Self::Stolen { grant_id: a, .. }, Self::Stolen { grant_id: b, .. }) => a == b,
            (Self::MorphedOverlay { .. }, Self::MorphedOverlay { .. }) => true,
            _ => self == other,
        }
    }

    pub fn grants_rank(self) -> bool {
        matches!(
            self,
            Self::Stolen { .. } | Self::MorphedOverlay { .. } | Self::DynamicInvoked { .. }
        )
    }
}

pub type HudSlots = [Option<u8>; MAX_ABILITY_SLOTS];

#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct AbilityLayout {
    #[state_hash(ext = 0x9b)]
    pub provenance: Vec<(u8, SlotProvenance)>,
    #[state_hash(ext = 0x9b)]
    pub hud: Option<HudSlots>,
    #[state_hash(ext = 0x9b)]
    pub epoch: u32,
    #[state_hash(ext = 0x9b)]
    pub changed_at: u32,
    /// The bar the views showed last, by book entry, for a bar laid out on
    /// the fly (a drafted kit's, or one whose buttons come and go): it moves
    /// with what the body does, without an edit of the book.
    #[state_hash(ext = 0x9c)]
    pub shown: Option<HudSlots>,
    /// The tick of the most recent change to any button of [`Self::shown`].
    #[state_hash(ext = 0x9c)]
    pub shown_at: u32,
    /// The tick of the first view that showed each button of [`Self::shown`].
    #[state_hash(ext = 0x9d)]
    pub shown_slots_at: [u32; MAX_ABILITY_SLOTS],
    /// The owning book entry of each button when it differs from [`Self::shown`].
    #[state_hash(ext = 0x9d)]
    pub shown_owners: Option<HudSlots>,
    /// The tick of the first view that placed each owning entry on its button.
    #[state_hash(ext = 0x9d)]
    pub shown_owner_slots_at: [u32; MAX_ABILITY_SLOTS],
}

/// The abilities an entity holds, in slot order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AbilityBook {
    /// Internal entries. A specialist HUD can present these in a different order.
    pub slots: Vec<AbilityState>,
    /// The talents it may learn. Absent for one with none, or when data-driven [`Self::talent_keys`] is used.
    pub tree: Option<&'static TalentTree>,
    /// Data-driven talent keys in [`dotaoss_proto::TalentSlot`] order when `HeroDef::talents` is `None`.
    pub talent_keys: Option<&'static [&'static str; 8]>,
    /// The talents it has learned, by slot of its tree.
    pub talents: Talents,
    pub attribute_bonus: u8,
    /// Levels a tester's `LearnAbility` cheat gave for no point: they raise the abilities but
    /// are not counted among the points spent, so the hero's own points stay as they were.
    pub free_levels: u8,
    /// Learn group permanently enhanced by Eldwurm's Edda.
    pub edda_skill: Option<AbilityId>,
    pub layout: AbilityLayout,
    /// The AoE bonuses its abilities took as they came on or were levelled, for those that read
    /// them then.
    pub aoe_kept: Vec<KeptAoe>,
}

/// The AoE bonus an ability took and holds on to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct KeptAoe {
    pub ability: AbilityId,
    /// The level it stood at then.
    pub level: u8,
    pub bonus: AoeBonus,
}

impl AbilityBook {
    /// Has every learned ability that `keeps` a bonus take `now`, but for those whose own still
    /// `holds` at their level, and forgets the bonuses of abilities it holds no more.
    pub fn keep_aoe(
        &mut self,
        now: AoeBonus,
        keeps: impl Fn(AbilityId) -> bool,
        holds: impl Fn(&KeptAoe, AbilityId, u8) -> bool,
    ) {
        let slots = &self.slots;
        self.aoe_kept.retain(|kept| {
            slots
                .iter()
                .any(|slot| slot.level > 0 && holds(kept, slot.id, slot.level))
        });
        for slot in slots.iter().filter(|slot| slot.level > 0 && keeps(slot.id)) {
            if !self.aoe_kept.iter().any(|kept| kept.ability == slot.id) {
                self.aoe_kept.push(KeptAoe {
                    ability: slot.id,
                    level: slot.level,
                    bonus: now,
                });
            }
        }
    }

    pub fn slot(&self, index: usize) -> Option<&AbilityState> {
        self.slots.get(index)
    }

    pub fn provenance(&self, index: usize) -> SlotProvenance {
        Self::provenance_at(&self.layout.provenance, index)
    }

    pub fn provenance_at(entries: &[(u8, SlotProvenance)], index: usize) -> SlotProvenance {
        entries
            .iter()
            .find(|&&(entry, _)| usize::from(entry) == index)
            .map_or(SlotProvenance::NativeFixed, |&(_, source)| source)
    }

    pub fn push_entry(&mut self, ability: AbilityState, source: SlotProvenance) -> Option<u8> {
        let index = self.slots.len();
        // Runtime ability hooks and charge pools identify a spell by its ID within a body.
        if index >= MAX_BOOK_ENTRIES
            || usize::from(ability.id.0) >= dotaoss_core::ABILITY_COUNT
            || self.slots.iter().any(|held| held.id == ability.id)
        {
            return None;
        }
        self.slots.push(ability);
        let index = u8::try_from(index).expect("book entry fits in a byte");
        if source != SlotProvenance::NativeFixed {
            self.layout.provenance.push((index, source));
        }
        Some(index)
    }

    /// Inserts a native ability entry at `position`, shifting provenance and HUD indices at or
    /// above `position` so temporary grants and explicit HUD bindings stay aligned.
    pub fn insert_native_entry(&mut self, position: usize, ability: AbilityState) {
        if self.slots.len() >= MAX_BOOK_ENTRIES {
            return;
        }
        let pos = position.min(self.slots.len());
        self.slots.insert(pos, ability);
        let shift = |index: &mut u8| {
            if usize::from(*index) >= pos {
                *index = index.saturating_add(1);
            }
        };
        for (entry, _) in &mut self.layout.provenance {
            shift(entry);
        }
        if let Some(hud) = &mut self.layout.hud {
            for slot in hud.iter_mut().flatten() {
                shift(slot);
            }
        }
        if let Some(shown) = &mut self.layout.shown {
            for slot in shown.iter_mut().flatten() {
                shift(slot);
            }
        }
        if let Some(shown_owners) = &mut self.layout.shown_owners {
            for slot in shown_owners.iter_mut().flatten() {
                shift(slot);
            }
        }
    }

    /// Binds a held native entry to a layout source where it stands, keeping its runtime state
    /// and its place in the book.
    pub fn bind_entry(&mut self, index: usize, source: SlotProvenance) -> bool {
        if index >= self.slots.len() || self.provenance(index) != SlotProvenance::NativeFixed {
            return false;
        }
        let Ok(index) = u8::try_from(index) else {
            return false;
        };
        if source != SlotProvenance::NativeFixed {
            self.layout.provenance.push((index, source));
        }
        true
    }

    pub fn set_hud_slots(&mut self, slots: HudSlots) -> bool {
        if !self.valid_hud_slots(&slots) {
            return false;
        }
        if self.layout.hud != Some(slots) {
            self.layout.hud = Some(slots);
            self.advance_layout_epoch();
        }
        true
    }

    pub fn valid_hud_slots(&self, slots: &HudSlots) -> bool {
        let mut seen = 0u32;
        for &entry in slots.iter().flatten() {
            if usize::from(entry) >= self.slots.len()
                || entry >= MAX_BOOK_ENTRIES as u8
                || seen & (1 << entry) != 0
            {
                return false;
            }
            seen |= 1 << entry;
        }
        true
    }

    pub fn explicit_hud(&self) -> Option<&HudSlots> {
        self.layout.hud.as_ref()
    }

    pub fn clear_explicit_hud(&mut self) {
        if self.layout.hud.take().is_some() {
            self.advance_layout_epoch();
        }
    }

    /// Invoked, stance-bound and morphed entries can be dormant. Native entries stay active off the HUD.
    /// Morphed entries ride with their form: active while the HUD shows any of them, so the
    /// innate a form carries hidden is held while that form is worn.
    pub fn is_entry_active(&self, index: usize) -> bool {
        self.slots.get(index).is_some()
            && match self.provenance(index) {
                SlotProvenance::NativeFixed | SlotProvenance::Stolen { .. } => true,
                SlotProvenance::DynamicInvoked { .. }
                | SlotProvenance::StanceBound { .. }
                | SlotProvenance::InfestHost => self.shows_entry(index),
                SlotProvenance::MorphedOverlay { .. } => (0..self.slots.len()).any(|at| {
                    matches!(self.provenance(at), SlotProvenance::MorphedOverlay { .. })
                        && self.shows_entry(at)
                }),
            }
    }

    /// Whether the HUD shows the entry `index`.
    pub fn shows_entry(&self, index: usize) -> bool {
        u8::try_from(index).is_ok_and(|entry| {
            self.explicit_hud()
                .is_some_and(|slots| slots.contains(&Some(entry)))
        })
    }

    pub fn active_entries(&self) -> impl Iterator<Item = (usize, &AbilityState)> {
        self.slots
            .iter()
            .enumerate()
            .filter(|(index, _)| self.is_entry_active(*index))
    }

    /// Whether this book holds `ability` learned (`level > 0`) in an active slot.
    #[must_use]
    pub fn knows(&self, ability: AbilityId) -> bool {
        self.active_entries()
            .any(|(_, slot)| slot.id == ability && slot.level > 0)
    }

    /// Whether this book holds any learned neutral ability satisfying `predicate`.
    #[must_use]
    pub fn knows_neutral_matching(
        &self,
        predicate: impl Fn(dotaoss_core::NeutralAbility) -> bool,
    ) -> bool {
        self.active_entries().any(|(_, slot)| {
            slot.level > 0 && dotaoss_core::NeutralAbility::of(slot.id).is_some_and(&predicate)
        })
    }

    /// The explicit wire layout, including empty positions up to its last button.
    pub fn hud_entries(&self) -> Option<impl Iterator<Item = Option<(usize, &AbilityState)>>> {
        let hud = self.explicit_hud()?;
        let end = hud.iter().rposition(Option::is_some).map_or(0, |at| at + 1);
        Some(hud[..end].iter().map(|entry| {
            let index = usize::from((*entry)?);
            Some((index, self.slot(index)?))
        }))
    }

    pub fn hud_entry(&self, at: usize) -> Option<usize> {
        match &self.layout.hud {
            Some(slots) => slots.get(at)?.map(usize::from),
            None => (at < MAX_ABILITY_SLOTS && at < self.slots.len()).then_some(at),
        }
    }

    pub fn layout_epoch(&self) -> u32 {
        self.layout.epoch
    }

    pub fn changed_layout_at(&self) -> u32 {
        self.layout.changed_at
    }

    pub fn note_layout_tick(&mut self, tick: u32) {
        self.layout.changed_at = tick;
    }

    pub fn shown_bar(&self) -> Option<&HudSlots> {
        self.layout.shown.as_ref()
    }

    pub fn shown_owner_bar(&self) -> Option<&HudSlots> {
        self.layout
            .shown_owners
            .as_ref()
            .or(self.layout.shown.as_ref())
    }

    /// The tick of the first view that showed button `slot`'s displayed action as it stands now:
    /// a cast press on that button given on an older view meant another spell.
    pub fn shown_slot_at(&self, slot: usize) -> u32 {
        self.layout.shown_slots_at.get(slot).copied().unwrap_or(0)
    }

    /// The tick of the first view that placed button `slot`'s owning ability there: a non-cast
    /// order (`Learn`, `ToggleAuto`, `ConsumeEdda`) targets the owning ability and remains valid
    /// across an in-place swap until the owning slot itself moves.
    pub fn shown_owner_slot_at(&self, slot: usize) -> u32 {
        self.layout
            .shown_owner_slots_at
            .get(slot)
            .copied()
            .unwrap_or(0)
    }

    /// Notes both the owning entries and displayed actions the views of `tick` show. The first bar
    /// noted is where the bar starts; each button whose displayed action or owning entry differs
    /// from the last bar noted moved on `tick`.
    pub fn note_shown_bar(&mut self, owners: HudSlots, bar: HudSlots, tick: u32) {
        if let Some(prev) = self.layout.shown {
            let prev_owners = self.layout.shown_owners.unwrap_or(prev);
            let mut changed = false;
            for ((slot_at, old), new) in self.layout.shown_slots_at.iter_mut().zip(prev).zip(bar) {
                if old != new {
                    *slot_at = tick;
                    changed = true;
                }
            }
            for ((owner_at, old), new) in self
                .layout
                .shown_owner_slots_at
                .iter_mut()
                .zip(prev_owners)
                .zip(owners)
            {
                if old != new {
                    *owner_at = tick;
                    changed = true;
                }
            }
            if changed {
                self.layout.shown_at = tick;
            }
        }
        self.layout.shown = Some(bar);
        self.layout.shown_owners = (owners != bar).then_some(owners);
    }

    pub fn inherit_layout_epoch(&mut self, epoch: u32, tick: u32) {
        if epoch != 0 {
            self.layout.epoch = epoch;
            self.advance_layout_epoch();
            self.note_layout_tick(tick);
        }
    }

    pub fn advance_layout_epoch(&mut self) {
        self.layout.epoch = self
            .layout
            .epoch
            .checked_add(1)
            .expect("ability layout epoch");
    }

    pub fn expire_grants(&mut self, tick: u32) {
        let mut expired = [None; MAX_BOOK_ENTRIES];
        let mut count = 0;
        for &(_, source) in &self.layout.provenance {
            if let SlotProvenance::Stolen { grant_id, .. } = source
                && source.expires_by(tick)
            {
                expired[count] = Some(grant_id);
                count += 1;
            }
        }
        let mut kept = [None; MAX_BOOK_ENTRIES];
        for (at, held) in self.slots.iter().enumerate() {
            if matches!(
                self.provenance(at),
                SlotProvenance::Stolen {
                    companion_of: Some(_),
                    ..
                }
            ) {
                kept[at] = Some(*held);
            }
        }
        self.remove_grants(|source| {
            matches!(source, SlotProvenance::Stolen { grant_id, .. } if expired[..count].contains(&Some(grant_id)))
        });
        // A companion two stolen spells shared passes to the one still held, its state with it.
        let attached = self.attach_stolen_companions(kept.iter().flatten().copied());
        debug_assert!(
            attached,
            "a companion left room for itself when its grant ended"
        );
    }

    /// Gives every stolen spell the companion actions it lacks, each an entry of that spell's own
    /// grant at no more than its rank, taking the state of one in `kept` where it is there. Two
    /// stolen spells sharing a companion (Spectre's Reality, of Shadow Step and of Haunt) hold
    /// one entry of it, the first stolen spell's. False when the book has no room.
    pub fn attach_stolen_companions(
        &mut self,
        kept: impl Iterator<Item = AbilityState> + Clone,
    ) -> bool {
        let spells: Vec<(AbilityState, SlotProvenance)> = (0..self.slots.len())
            .filter_map(|at| match self.provenance(at) {
                source @ SlotProvenance::Stolen {
                    companion_of: None, ..
                } => Some((self.slots[at], source)),
                _ => None,
            })
            .collect();
        spells
            .into_iter()
            .all(|(spell, source)| self.push_companions(spell, source, kept.clone()).is_some())
    }

    /// Gives the granted `spell` the companion actions it lacks: the one grant path of a stolen
    /// spell's and a morphed one's. Each is an entry of the spell's own grant (`source`, its
    /// companion's form) at no more than the spell's rank, with the state of one in `kept` where
    /// it is there. Gives the entries it pushed, `None` when the book has no room.
    pub fn push_companions(
        &mut self,
        spell: AbilityState,
        source: SlotProvenance,
        kept: impl Iterator<Item = AbilityState> + Clone,
    ) -> Option<std::ops::Range<usize>> {
        let first = self.slots.len();
        for &companion in dotaoss_core::companion_actions(spell.id) {
            if self.slots.iter().any(|held| held.id == companion) {
                continue;
            }
            let max_level = ability_def(companion).map_or(1, |def| def.max_level);
            let held = kept.clone().find(|held| held.id == companion);
            let child = AbilityState {
                level: spell.level.min(max_level),
                ..held.unwrap_or(AbilityState {
                    id: companion,
                    level: 0,
                    cooldown: 0,
                    auto_cast: false,
                })
            };
            self.push_entry(child, source.as_companion_of(spell.id, companion))?;
        }
        Some(first..self.slots.len())
    }

    pub fn has_expired_grants(&self, tick: u32) -> bool {
        self.layout
            .provenance
            .iter()
            .any(|&(_, source)| source.expires_by(tick))
    }

    pub fn changed_bindings(&self, old: &Self) -> bool {
        self.layout.hud != old.layout.hud
            || (0..MAX_ABILITY_SLOTS).any(|at| {
                let binding = |book: &Self| {
                    let index = book.hud_entry(at)?;
                    Some((book.slot(index)?.id, book.provenance(index)))
                };
                binding(self) != binding(old)
            })
    }

    pub fn keeps_binding(&self, old: &Self, at: crate::game::BookSlot) -> bool {
        let index = usize::from(at.index());
        let Some(held) = old.slot(index) else {
            return true;
        };
        self.slot(index).is_some_and(|new| new.id == held.id)
            && self.provenance(index) == old.provenance(index)
            && self
                .explicit_hud()
                .is_none_or(|hud| hud.contains(&Some(at.index())))
    }

    /// Removes temporary grants. Surviving entries keep their own runtime state.
    pub fn remove_grants(&mut self, mut remove: impl FnMut(SlotProvenance) -> bool) {
        if self.layout.provenance.is_empty() {
            return;
        }
        self.remove_entries(|_, source| source != SlotProvenance::NativeFixed && remove(source));
    }

    /// Removes entries and leaves their buttons empty. The others keep their button, their source and
    /// their own runtime state.
    pub fn remove_entries(
        &mut self,
        mut remove: impl FnMut(&AbilityState, SlotProvenance) -> bool,
    ) {
        let sources = &self.layout.provenance;
        let mut replacements = [None; MAX_BOOK_ENTRIES];
        let mut provenance = Vec::new();
        let mut old = 0;
        let mut next = 0u8;
        self.slots.retain(|held| {
            let source = Self::provenance_at(sources, old);
            let entry = old;
            old += 1;
            if remove(held, source) {
                return false;
            }
            if source != SlotProvenance::NativeFixed {
                provenance.push((next, source));
            }
            replacements[entry] = Some(next);
            next += 1;
            true
        });
        self.layout.provenance = provenance;
        if let Some(hud) = self.layout.hud {
            self.set_hud_slots(hud.map(|entry| entry.and_then(|at| replacements[usize::from(at)])));
        }
    }

    /// Whether this book has a talent tree (either via [`Self::tree`] or [`Self::talent_keys`]).
    pub fn has_tree(&self) -> bool {
        self.tree.is_some() || self.talent_keys.is_some()
    }

    /// The Dota key of the talent at `slot`, if this book has a talent tree.
    pub fn talent_key(&self, slot: dotaoss_proto::TalentSlot) -> Option<&'static str> {
        let idx = usize::from(slot.index());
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
            dotaoss_core::has_talent_key_in(keys, self.talents, key)
        } else {
            false
        }
    }

    pub fn has_talent(&self, talent: Talent) -> bool {
        if let Some(tree) = self.tree {
            dotaoss_core::has_talent(tree, self.talents, talent)
        } else {
            self.has_talent_key(talent.key())
        }
    }

    /// An imported value at `level` (from zero), with the bonus of every talent learned here:
    /// what Dota's talents do to the values of an ability. The value is named where it is
    /// read, by [`AbilityData::value`](dotaoss_core::AbilityData::value), so one that is missing
    /// fails the build.
    pub fn talented(&self, value: &AbilityValue, level: usize) -> Dec {
        value.talented_at_rank(level, |bonus| self.has_talent_key(bonus))
    }

    /// A typed value at `level` (from zero), with the bonus of every talent learned here:
    /// [`Self::talented`] without keys. Scepter and Shard are no talents, so add nothing.
    pub fn lv_talented(&self, value: &Lv, level: usize) -> Dec {
        let ranks = value.ranks();
        if self.talents == Talents::default() {
            return Dec::edda_at(ranks, level, |at| value.at(at));
        }
        Dec::edda_at(ranks, level, |at| {
            value.held(at, |bonus| match bonus {
                BonusRef::Talent { key, .. } => self.has_talent_key(key),
                BonusRef::Scepter
                | BonusRef::Shard
                | BonusRef::HeroLevel
                | BonusRef::ScepterChoice(_)
                | BonusRef::ShardChoice(_) => false,
            })
        })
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
                .filter(|(at, held)| {
                    if self.provenance(*at).grants_rank() {
                        return false;
                    }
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
        self.can_raise_with_points(slot, hero_level, || self.points_spent())
    }

    /// Total skill points earned at `hero_level`, including Invoker's bonus points at 6/12/18.
    pub fn ability_points_at(&self, hero_level: u8) -> u8 {
        let bonus = if self.slots.iter().any(|s| s.id == AbilityId::INVOKE) {
            dotaoss_core::INVOKE_BONUS_ABILITY_POINT_LEVELS
                .iter()
                .filter(|&&at| hero_level >= at)
                .count() as u8
        } else {
            0
        };
        hero_level.saturating_add(bonus)
    }

    pub fn can_raise_with_points(
        &self,
        slot: usize,
        hero_level: u8,
        points_spent: impl FnOnce() -> u8,
    ) -> bool {
        let Some(ability) = self.slot(slot) else {
            return false;
        };
        if self.provenance(slot).grants_rank() || is_automatic_slot(ability.id) {
            return false;
        }
        let Some(def) = ability_def(ability.id) else {
            return false;
        };
        let points = self.ability_points_at(hero_level);
        let floor_level = if matches!(
            ability.id,
            AbilityId::QUAS | AbilityId::WEX | AbilityId::EXORT
        ) {
            points
        } else {
            hero_level
        };
        !def.hidden
            && def.granted_at.is_none()
            && !def.granted_by_shard
            && !def.granted_by_scepter
            && ability.level < self.max_level(ability.id)
            && points_spent() < points
            && floor_level
                >= level_floor(
                    def,
                    ability.level.saturating_sub(self.edda_level(ability.id)),
                )
    }

    pub fn can_raise_slot(&self, slot: usize) -> bool {
        self.slot(slot).is_some_and(|held| {
            !self.provenance(slot).grants_rank()
                && !is_automatic_slot(held.id)
                && ability_def(held.id).is_some_and(|def| {
                    !def.hidden && def.granted_at.is_none() && held.level < self.max_level(held.id)
                })
        })
    }

    /// Raises the ability in `slot` and those that learn with it by a level, and answers which it is: nothing for a slot
    /// the book does not have.
    pub fn raise_slot(&mut self, slot: usize) -> Option<AbilityId> {
        let learned = self.slot(slot)?.id;
        let group = learn_group(learned);
        for held in &mut self.slots {
            if learn_group(held.id) == group {
                held.set_level(held.level + 1);
            }
        }
        self.sync_linked_levels();
        Some(learned)
    }

    pub fn sync_linked_levels(&mut self) {
        for index in 0..self.slots.len() {
            let parent = self.slots[index];
            for &child in dotaoss_core::draft_bundle(parent.id) {
                if !matches!(
                    child,
                    AbilityId::RAZE_MID | AbilityId::RAZE_FAR | AbilityId::STONE_CALLER
                ) && let Some(held) = self.slots.iter_mut().find(|held| held.id == child)
                    && let Some(def) = ability_def(child)
                {
                    let next = parent.level.min(def.max_level);
                    if def.innate || dotaoss_core::is_hero_innate(child) || def.granted_at.is_some()
                    {
                        held.set_level(held.level.max(next));
                        continue;
                    }
                    held.set_level(next);
                }
            }
        }
    }

    /// Gives every ability its bearer's level opens ([`AbilityDef::granted_at`])
    /// its one level.
    ///
    /// [`AbilityDef::granted_at`]: dotaoss_core::AbilityDef::granted_at
    pub fn grant(&mut self, level: u8) {
        for held in &mut self.slots {
            let def = ability_def(held.id);
            let opens = def.and_then(|def| def.granted_at);
            if opens.is_some_and(|from| level >= from)
                || (level >= 1
                    && (dotaoss_core::is_hero_innate(held.id) || def.is_some_and(|def| def.innate)))
            {
                held.set_level(held.level.max(1));
            }
        }
    }

    /// Whether a point could go into the Attribute Bonus at a hero level:
    /// the book has a talent tree, which is where Dota keeps the bonus, a
    /// point is unspent, the bonus is below its last level, and the hero
    /// level has reached [`attribute_bonus_floor`]. A book with Invoke has no
    /// Attribute Bonus: Invoker's script lists none.
    pub fn can_learn_attribute_bonus(&self, hero_level: u8) -> bool {
        self.has_tree()
            && !self.slots.iter().any(|held| held.id == AbilityId::INVOKE)
            && self.attribute_bonus < rules::ATTRIBUTE_BONUS_MAX_LEVEL
            && self.points_spent() < self.ability_points_at(hero_level)
            && hero_level >= attribute_bonus_floor(self.attribute_bonus)
    }

    /// Spends a point on the Attribute Bonus when it could take one.
    pub fn learn_attribute_bonus(&mut self, hero_level: u8) -> bool {
        let learns = self.can_learn_attribute_bonus(hero_level);
        if learns {
            self.raise_attribute_bonus();
        }
        learns
    }

    /// Raises the Attribute Bonus a level.
    pub fn raise_attribute_bonus(&mut self) {
        self.attribute_bonus += 1;
    }

    /// Puts the point of an earned hero level into the Attribute Bonus where Dota does: at each of
    /// [`rules::AUTO_ATTRIBUTE_BONUS_LEVELS`], whatever the hero has left to learn.
    pub fn earn_attribute_bonus(&mut self, hero_level: u8) {
        if rules::AUTO_ATTRIBUTE_BONUS_LEVELS.contains(&hero_level) {
            self.learn_attribute_bonus(hero_level);
        }
    }

    /// Puts the point of a hero level a cheat gave into the Attribute Bonus when no slot could
    /// take it.
    pub fn auto_attribute_bonus(&mut self, hero_level: u8) {
        if !(0..self.slots.len()).any(|slot| self.can_raise(slot, hero_level)) {
            self.learn_attribute_bonus(hero_level);
        }
    }
}

impl crate::game::World {
    /// Edits outside tick simulation first appear in the next published view.
    pub fn layout_view_tick(&self) -> u32 {
        self.tick
            .saturating_add(u32::from(!self.building_tick_view))
    }

    /// Commits a layout edit as one operation, including bound casts and expired charges.
    pub fn edit_ability_book(
        &mut self,
        unit: crate::game::Entity,
        edit: impl FnOnce(&mut AbilityBook) -> bool,
    ) -> bool {
        if !self.entities.contains(unit) {
            return false;
        }
        let old = self.abilities.get(unit).cloned().unwrap_or_default();
        let mut next = old.clone();
        if !edit(&mut next)
            || next.slots.len() > MAX_BOOK_ENTRIES
            || next
                .explicit_hud()
                .map_or(!next.layout.provenance.is_empty(), |hud| {
                    !next.valid_hud_slots(hud)
                })
        {
            return false;
        }
        let layout_changed =
            next.layout_epoch() != old.layout_epoch() || next.changed_bindings(&old);
        next.layout.epoch = old.layout.epoch;
        next.layout.changed_at = old.layout.changed_at;
        if layout_changed {
            next.advance_layout_epoch();
            next.note_layout_tick(self.layout_view_tick());
            self.cancel_rebound_casts(unit, &old, &next);
        }
        for (at, held) in old.slots.iter().enumerate() {
            if !next.slots.iter().enumerate().any(|(new, entry)| {
                entry.id == held.id && next.provenance(new).same_charge_grant(old.provenance(at))
            }) {
                self.clear_matching_ability_charges(unit, |id| id == held.id);
            }
        }
        self.abilities.insert(unit, next);
        true
    }

    fn cancel_rebound_casts(
        &mut self,
        unit: crate::game::Entity,
        old: &AbilityBook,
        next: &AbilityBook,
    ) {
        use crate::game::{ActionState, PendingCast};
        let stale = |slot| !next.keeps_binding(old, slot);
        let stale_cast =
            |cast| matches!(cast, Some(PendingCast::Ability { slot, .. }) if stale(slot));
        if self.action.get(unit).is_some_and(|action| {
            matches!(action.state, ActionState::CastAbility { slot, .. } if stale(slot))
                || action.orb.is_some_and(stale)
        }) {
            self.cancel_action(unit);
        }
        if let Some(orders) = self.orders.get_mut(unit) {
            if stale_cast(orders.pending) {
                orders.pending = None;
            }
            if stale_cast(orders.immediate) {
                orders.immediate = None;
            }
        }
    }

    /// Lets every grant go whose time is up. Dota 7.42a (build 7029): a soul keeps the stolen spell
    /// that sent it out for as long as it is out, and with it its way back.
    pub fn tick_ability_grants(&mut self) {
        let due: Vec<_> = self
            .abilities
            .iter()
            .filter_map(|(unit, book)| {
                (self.entities.contains(unit)
                    && book.has_expired_grants(self.tick)
                    && !self.is_in_nothl_projection(unit))
                .then_some(unit)
            })
            .collect();
        let tick = self.tick;
        for unit in due {
            self.remember_stolen_cooldowns(unit);
            self.edit_ability_book_losing(unit, |book| {
                book.expire_grants(tick);
                true
            });
        }
    }

    /// [`World::edit_ability_book`], then [`World::on_ability_lost`] for every ability the
    /// edit took out of the book: what a grant that ends or is replaced must leave behind.
    pub fn edit_ability_book_losing(
        &mut self,
        unit: crate::game::Entity,
        edit: impl FnOnce(&mut AbilityBook) -> bool,
    ) -> bool {
        let held = |world: &Self| -> Vec<AbilityId> {
            world.abilities.get(unit).map_or_else(Vec::new, |book| {
                book.slots.iter().map(|held| held.id).collect()
            })
        };
        let before = held(self);
        if !self.edit_ability_book(unit, edit) {
            return false;
        }
        let after = held(self);
        for lost in before.into_iter().filter(|id| !after.contains(id)) {
            self.on_ability_lost(unit, lost);
        }
        true
    }

    /// What leaves with an ability a body no longer holds (a Morph reverted, a stolen spell let
    /// go or run out): the effects it owns that end with the spell, the timerless modifiers it
    /// laid on its holder (an orb's instances, Kez's stance, a toggle's aura), and the kit
    /// state they stood for, so no kit modifier outlives the ability that explains it.
    pub fn on_ability_lost(&mut self, unit: crate::game::Entity, ability: AbilityId) {
        use dotaoss_core::heroes::invoker::ORBS;
        use dotaoss_proto::Inflictor;
        if ability == AbilityId::ROT {
            self.rot_goes_out(unit);
        }
        self.teardown_unit_combat_state(unit, crate::game::TeardownReason::SpellLost(ability));
        let removed =
            self.remove_modifiers_where(unit, crate::game::RemovalReason::Removed, |held| {
                held.source == Some(unit)
                    && held.inflictor == Some(Inflictor::Ability(ability))
                    && held.ticks_left.is_none()
            });
        if ORBS.contains(&ability) {
            if ORBS.iter().all(|&orb| self.carried_level(unit, orb) == 0) {
                self.invoker.rings.retain(|ring| ring.owner != unit);
            }
            self.refresh_orb_modifiers(unit);
        } else if removed > 0 {
            self.ensure_stats(unit);
        }
        debug_assert!(
            self.modifiers
                .get(unit)
                .is_none_or(|on| on.active().all(|held| {
                    held.source != Some(unit)
                        || held.inflictor != Some(Inflictor::Ability(ability))
                        || held.ticks_left.is_some()
                })),
            "a timerless modifier outlived the ability it came from"
        );
    }

    pub fn ability_order_epoch(
        &self,
        unit: crate::game::Entity,
        order: &crate::game::ResolvedOrder,
    ) -> u32 {
        if order.ability_slot().is_some() {
            self.abilities
                .get(unit)
                .map_or(0, AbilityBook::layout_epoch)
        } else {
            0
        }
    }

    pub fn ability_world_order_epoch(
        &self,
        unit: crate::game::Entity,
        order: &crate::game::WorldOrder,
    ) -> u32 {
        match order {
            crate::game::WorldOrder::Unit(order) => self.ability_order_epoch(unit, order),
            crate::game::WorldOrder::Seat(_) | crate::game::WorldOrder::Cheat(_) => 0,
        }
    }

    pub fn check_ability_epoch(
        &self,
        unit: crate::game::Entity,
        order: &crate::game::ResolvedOrder,
        epoch: u32,
    ) -> Result<(), dotaoss_proto::RejectReason> {
        if self.ability_order_epoch(unit, order) == epoch {
            Ok(())
        } else {
            Err(dotaoss_proto::RejectReason::EmptySlot)
        }
    }

    pub fn check_ability_world_epoch(
        &self,
        unit: crate::game::Entity,
        order: &crate::game::WorldOrder,
        epoch: u32,
    ) -> Result<(), dotaoss_proto::RejectReason> {
        if self.ability_world_order_epoch(unit, order) == epoch {
            Ok(())
        } else {
            Err(dotaoss_proto::RejectReason::EmptySlot)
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

#[cfg(any(test, feature = "testing"))]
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
            layout,
            aoe_kept,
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
        layout.state_hash(fnv);
        if !aoe_kept.is_empty() {
            fnv.u8(0x69);
            aoe_kept.state_hash(fnv);
        }
    }
}

#[cfg(any(test, feature = "testing"))]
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
            layout: Specimen::low(),
            aoe_kept: Specimen::low(),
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
            layout: Specimen::high(),
            aoe_kept: Specimen::high(),
        }
    }
}

pub fn is_automatic_slot(id: AbilityId) -> bool {
    (crate::game::is_non_learnable_extra_ability(id)
        && !matches!(id, AbilityId::RAZE_MID | AbilityId::RAZE_FAR))
        || dotaoss_core::NeutralAbility::of(id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dota 7.42a (build 7029): Geminate Attack is off while unlearned and on from its first rank,
    /// and Frost Arrows wait to be turned on.
    #[test]
    fn learning_turns_on_an_autocast_that_starts_on_and_later_ranks_leave_it_alone() {
        let unlearned = |id| AbilityState {
            id,
            level: 0,
            cooldown: 0,
            auto_cast: false,
        };
        let mut book = AbilityBook {
            slots: vec![
                unlearned(AbilityId::GEMINATE_ATTACK),
                unlearned(AbilityId::FROST_ARROWS),
            ],
            ..AbilityBook::default()
        };
        let on = |book: &AbilityBook| [book.slots[0].auto_cast, book.slots[1].auto_cast];
        book.raise_slot(0);
        book.raise_slot(1);
        assert_eq!(on(&book), [true, false]);
        book.slots[0].auto_cast = false;
        book.raise_slot(0);
        assert_eq!(on(&book), [false, false]);
    }
}
