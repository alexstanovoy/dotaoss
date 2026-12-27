//! Insertion-ordered effect storage with per-owner and match-wide limits.

use std::cmp::Reverse;

use dotaoss_proto::{AbilityId, Team};

use crate::engine::{Entity, Specimen, StateHash};

/// Policy for combat teardown. Reset and despawn always remove owned effects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct TeardownPolicy {
    pub on_death: bool,
    pub on_reincarnation: bool,
    pub on_spell_lost: Option<AbilityId>,
    /// Ends as the unit it hangs on falls, for good or to rise again: who it chases, or whoever
    /// wears it. That unit need not be its owner.
    #[state_hash(ext = 0x01)]
    pub on_anchor_death: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeardownReason {
    Death,
    /// Aegis and Wraith King Reincarnation use the same policy.
    Reincarnation,
    Reset,
    SpellLost(AbilityId),
    Despawn,
}

impl TeardownPolicy {
    /// Survives ordinary death, reincarnation and spell loss.
    pub const UNTIL_DESPAWN: Self = Self {
        on_death: false,
        on_reincarnation: false,
        on_spell_lost: None,
        on_anchor_death: false,
    };

    /// Ends on ordinary death and survives reincarnation.
    pub const UNTIL_DEATH: Self = Self {
        on_death: true,
        ..Self::UNTIL_DESPAWN
    };

    pub const UNTIL_REINCARNATION: Self = Self {
        on_reincarnation: true,
        ..Self::UNTIL_DESPAWN
    };

    pub const fn until_spell_lost(ability: AbilityId) -> Self {
        Self {
            on_spell_lost: Some(ability),
            ..Self::UNTIL_DESPAWN
        }
    }

    /// The same policy for an effect that also ends with the unit it hangs on.
    #[must_use]
    pub const fn or_anchor_death(self) -> Self {
        Self {
            on_anchor_death: true,
            ..self
        }
    }

    fn applies(self, reason: TeardownReason) -> bool {
        match reason {
            TeardownReason::Death => self.on_death,
            TeardownReason::Reincarnation => self.on_reincarnation,
            TeardownReason::SpellLost(ability) => self.on_spell_lost == Some(ability),
            TeardownReason::Reset | TeardownReason::Despawn => true,
        }
    }
}

#[derive(Clone, Copy, Debug, StateHash, Specimen)]
pub struct OwnedEntry<T> {
    pub owner: Entity,
    pub team: Team,
    pub policy: TeardownPolicy,
    pub data: T,
    /// Creation-time zone instance id for stable `GroundZoneView::id` (projection-only).
    #[state_hash(skip = "projection-only zone identity")]
    pub instance_id: u32,
}

impl<T: PartialEq> PartialEq for OwnedEntry<T> {
    fn eq(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.team == other.team
            && self.policy == other.policy
            && self.data == other.data
    }
}

impl<T: Eq> Eq for OwnedEntry<T> {}

#[derive(Clone, Debug, PartialEq, Eq, StateHash)]
pub struct OwnerBoundedVec<T, const PER_OWNER: usize, const GLOBAL: usize> {
    entries: Vec<OwnedEntry<T>>,
}

impl<T, const PER_OWNER: usize, const GLOBAL: usize> Default
    for OwnerBoundedVec<T, PER_OWNER, GLOBAL>
{
    fn default() -> Self {
        const { assert!(PER_OWNER > 0 && PER_OWNER <= GLOBAL) };
        Self {
            entries: Vec::new(),
        }
    }
}

#[cfg(any(test, feature = "testing"))]
impl<T: Specimen, const PER_OWNER: usize, const GLOBAL: usize> Specimen
    for OwnerBoundedVec<T, PER_OWNER, GLOBAL>
{
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let mut entries = Self::default();
        let OwnedEntry {
            owner,
            team,
            policy,
            data,
            instance_id: _,
        } = OwnedEntry::high();
        assert!(entries.push_owned(owner, team, policy, data).is_none());
        entries
    }
}

impl<T, const PER_OWNER: usize, const GLOBAL: usize> OwnerBoundedVec<T, PER_OWNER, GLOBAL> {
    pub fn is_idle(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &OwnedEntry<T>> {
        self.entries.iter()
    }

    /// Iterates over mutable payloads in insertion order.
    pub fn iter_data_mut(&mut self) -> impl ExactSizeIterator<Item = &mut T> {
        self.entries.iter_mut().map(|entry| &mut entry.data)
    }

    /// Returns the evicted entry. Per-owner eviction is FIFO. At the match limit,
    /// the largest team pays, followed by its largest owner and oldest eligible entry.
    #[must_use]
    #[cfg(any(test, feature = "testing"))]
    pub fn push_owned(
        &mut self,
        owner: Entity,
        team: Team,
        policy: TeardownPolicy,
        data: T,
    ) -> Option<OwnedEntry<T>> {
        self.push_owned_excluding(owner, team, policy, data, |_| false)
            .expect("a full pool always has an unprotected entry")
    }

    /// Match-wide FIFO for pools whose capacity predates team-based eviction.
    #[must_use]
    pub fn push_owned_fifo(
        &mut self,
        owner: Entity,
        team: Team,
        policy: TeardownPolicy,
        data: T,
    ) -> Option<OwnedEntry<T>> {
        self.push_owned_fifo_with_id(owner, team, policy, data, 0)
    }

    /// Match-wide FIFO attaching a creation-time projection `instance_id`.
    #[must_use]
    pub fn push_owned_fifo_with_id(
        &mut self,
        owner: Entity,
        team: Team,
        policy: TeardownPolicy,
        data: T,
        instance_id: u32,
    ) -> Option<OwnedEntry<T>> {
        const { assert!(PER_OWNER == GLOBAL) };
        let evicted = (self.entries.len() == GLOBAL).then(|| self.entries.remove(0));
        self.entries.push(OwnedEntry {
            owner,
            team,
            policy,
            data,
            instance_id,
        });
        evicted
    }

    pub fn push_owned_excluding(
        &mut self,
        owner: Entity,
        team: Team,
        policy: TeardownPolicy,
        data: T,
        excluded: impl Fn(&T) -> bool,
    ) -> Result<Option<OwnedEntry<T>>, NoEvictionCandidate> {
        let evicted = self
            .eviction_index(owner, team, excluded)?
            .map(|index| self.entries.remove(index));
        self.entries.push(OwnedEntry {
            owner,
            team,
            policy,
            data,
            instance_id: 0,
        });
        debug_assert!(self.entries.len() <= GLOBAL);
        Ok(evicted)
    }

    pub fn teardown_owner(
        &mut self,
        owner: Entity,
        reason: TeardownReason,
        on_evict: impl FnMut(OwnedEntry<T>),
    ) {
        self.extract_if(
            |entry, _| entry.owner == owner && entry.policy.applies(reason),
            on_evict,
        );
    }

    /// Ends what hangs on `anchor`, as `anchor_of` tells of each payload, where its policy says so.
    pub fn teardown_anchor(
        &mut self,
        anchor: Entity,
        anchor_of: impl Fn(&T) -> Option<Entity>,
        on_evict: impl FnMut(OwnedEntry<T>),
    ) {
        self.extract_if(
            |entry, data| entry.policy.on_anchor_death && anchor_of(data) == Some(anchor),
            on_evict,
        );
    }

    pub fn extract_if(
        &mut self,
        mut remove: impl FnMut(&OwnedEntry<()>, &mut T) -> bool,
        on_evict: impl FnMut(OwnedEntry<T>),
    ) {
        self.entries
            .extract_if(.., |entry| {
                let metadata = OwnedEntry {
                    owner: entry.owner,
                    team: entry.team,
                    policy: entry.policy,
                    data: (),
                    instance_id: entry.instance_id,
                };
                remove(&metadata, &mut entry.data)
            })
            .for_each(on_evict);
    }

    fn eviction_index(
        &self,
        owner: Entity,
        team: Team,
        excluded: impl Fn(&T) -> bool,
    ) -> Result<Option<usize>, NoEvictionCandidate> {
        debug_assert!(self.entries.len() <= GLOBAL);
        let mut owned = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.owner == owner);
        if owned.clone().nth(PER_OWNER - 1).is_some() {
            return owned
                .find(|(_, entry)| !excluded(&entry.data))
                .map(|(index, _)| Some(index))
                .ok_or(NoEvictionCandidate);
        }
        if self.entries.len() < GLOBAL {
            return Ok(None);
        }
        self.match_eviction_index(team, excluded)
            .map(Some)
            .ok_or(NoEvictionCandidate)
    }

    fn match_eviction_index(&self, team: Team, excluded: impl Fn(&T) -> bool) -> Option<usize> {
        let team_index = |team| match team {
            Team::Radiant => 0,
            Team::Dire => 1,
            Team::Neutral => 2,
            Team::Demo => 3,
        };
        let mut team_counts = [0; 4];
        for entry in &self.entries {
            team_counts[team_index(entry.team)] += 1;
        }
        let largest = team_counts.into_iter().max().expect("teams have counts");
        let pushing_team_pays = team_counts[team_index(team)] == largest;
        // Pick the paying team before checking protection. If its entries are
        // protected, insertion must fail to preserve the other teams' effects.
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                team_counts[team_index(entry.team)] == largest
                    && (!pushing_team_pays || entry.team == team)
                    && !excluded(&entry.data)
            })
            .max_by_key(|(index, entry)| {
                let owner_count = self
                    .entries
                    .iter()
                    .filter(|other| other.team == entry.team && other.owner == entry.owner)
                    .count();
                (owner_count, Reverse(*index))
            })
            .map(|(index, _)| index)
    }
}

#[derive(Debug)]
pub struct NoEvictionCandidate;
