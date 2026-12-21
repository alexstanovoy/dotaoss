//! Zero-allocation prepared per-action target queries that amortize snapshot, control, readiness,
//! and targeting setup across many candidate targets for the same `(body, action)` pair.

use dotaoss_proto::{
    AbilityId, AbilitySlot, Aim, AttackTarget, EntityId, ItemId, ItemSlot, ItemView, NavTarget,
    Order, PutTarget, QueueMode, RejectReason, TakeTarget, Target, Ticks, UnitKind, UnitView, Vec2,
};

use crate::control::{Act, observed_control};
use crate::{AbilityDef, ItemDef, ItemTarget, ability_aimed_right, item_def};

use super::readiness::{TargetingContext, item_in, neutral_as_item};
use super::{Facts, UnknownReason, Verdict, command_control, readiness};

/// A targeted action kind whose target-independent readiness and effective targeting definition
/// can be prepared once and checked against many candidate targets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetQuery {
    Move,
    Attack,
    Cast(AbilitySlot),
    Use(ItemSlot),
    Put(ItemSlot),
    Take,
}

impl TargetQuery {
    /// Whether `target` lies inside the narrowed wire target domain for `self`.
    #[must_use]
    pub const fn accepts_target(self, target: Target) -> bool {
        match self {
            Self::Move | Self::Attack | Self::Put(_) => {
                matches!(target, Target::None | Target::Pos(_) | Target::Unit(_))
            }
            Self::Take => matches!(target, Target::Unit(_)),
            Self::Cast(_) | Self::Use(_) => true,
        }
    }

    #[must_use]
    pub fn order(self, target: Target) -> Option<Order> {
        match self {
            Self::Move => NavTarget::try_from(target)
                .ok()
                .map(|target| Order::Move { target }),
            Self::Attack => AttackTarget::try_from(target)
                .ok()
                .map(|target| Order::Attack { target }),
            Self::Cast(slot) => Some(Order::Cast { slot, target }),
            Self::Use(slot) => Some(Order::Use { slot, target }),
            Self::Put(slot) => PutTarget::try_from(target)
                .ok()
                .map(|target| Order::Put { slot, target }),
            Self::Take => TakeTarget::try_from(target)
                .ok()
                .map(|target| Order::Take { target }),
        }
    }

    const fn sample_order(self) -> Order {
        let dummy = EntityId::new(0, 0);
        match self {
            Self::Move => Order::Move {
                target: NavTarget::Pos(Vec2::ZERO),
            },
            Self::Attack => Order::Attack {
                target: AttackTarget::Pos(Vec2::ZERO),
            },
            Self::Cast(slot) => Order::Cast {
                slot,
                target: Target::Pos(Vec2::ZERO),
            },
            Self::Use(slot) => Order::Use {
                slot,
                target: Target::Pos(Vec2::ZERO),
            },
            Self::Put(slot) => Order::Put {
                slot,
                target: PutTarget::Pos(Vec2::ZERO),
            },
            Self::Take => Order::Take {
                target: TakeTarget::unit(dummy),
            },
        }
    }
}

/// Target-independent state prepared once for one `(body, TargetQuery)` on a [`Facts`] adapter.
///
/// Produces exact admission verdicts (including exact [`UnknownReason`] ordering when
/// [`super::PendingOrders`] is non-empty) matching [`super::admit`] (`queue = false`) with zero
/// heap allocations.
pub struct Prepared<'f, 'a> {
    facts: &'f Facts<'a>,
    unit: Option<EntityId>,
    query: TargetQuery,
    /// Trailing pending-order verdict applied last on every body-path check (`Verdict::Legal` for
    /// `Constant` and `Direct`, which handle pending themselves).
    pending: Verdict,
    kind: PreparedKind<'f>,
}

enum EarlyPrepared {
    Constant(Verdict),
    Direct,
}

impl EarlyPrepared {
    const fn into_result<'a>(self) -> (PreparedKind<'a>, Verdict) {
        let kind = match self {
            Self::Constant(v) => PreparedKind::Constant(v),
            Self::Direct => PreparedKind::Direct,
        };
        (kind, Verdict::Legal)
    }
}

#[expect(
    clippy::large_enum_variant,
    reason = "stack-allocated per query to avoid heap allocation on the hot path"
)]
enum PreparedKind<'a> {
    /// Every target resolves to the same verdict (or `Illegal` for all targets).
    Constant(Verdict),
    /// Delegate directly to `Facts::admit_bounded` (rare shared-owner or special cases).
    Direct,
    Navigation {
        body: &'a UnitView,
        attack: bool,
        prefix: Verdict,
        halt_prefix: Verdict,
        attack_loot_verdict: Verdict,
    },
    Cast {
        body: &'a UnitView,
        def: AbilityDef,
        blocked: Verdict,
        mana: Verdict,
        prefix: Verdict,
        ally_nova_possible: bool,
        familiar_alt: bool,
        accepts_unit: bool,
        accepts_vector_unit: bool,
    },
    Use {
        body: &'a UnitView,
        item: ItemView,
        def: &'static ItemDef,
        aim: Aim,
        pre_non_give: Verdict,
        mana_non_give: Verdict,
        pre_give: Verdict,
        mana_give: Verdict,
        post_ctrl: Verdict,
        prefix: Verdict,
        accepts_unit: bool,
    },
    Put {
        body: &'a UnitView,
        item: &'a ItemView,
        prefix: Verdict,
    },
    Take {
        body: &'a UnitView,
        can_take_rune: bool,
        prefix: Verdict,
    },
}

/// Prepares a target-independent query for `(unit, query)` on `facts` with zero heap allocations.
#[must_use]
pub fn prepare<'f, 'a>(
    facts: &'f Facts<'a>,
    unit: Option<EntityId>,
    query: TargetQuery,
) -> Prepared<'f, 'a> {
    let (kind, pending) = facts.build_prepared_query(unit, query);
    Prepared {
        facts,
        unit,
        query,
        pending,
        kind,
    }
}

impl<'a> Facts<'a> {
    /// Prepares a target-independent query for `(unit, query)` so callers checking many targets
    /// (such as all visible units in a scene) avoid repeating body, control, readiness, and
    /// targeting setup per target.
    #[must_use]
    pub fn prepare<'f>(&'f self, unit: Option<EntityId>, query: TargetQuery) -> Prepared<'f, 'a> {
        prepare(self, unit, query)
    }

    fn resolve_prepared_body(
        &self,
        unit: Option<EntityId>,
        query: TargetQuery,
    ) -> Result<&UnitView, EarlyPrepared> {
        if !self.bounded() {
            return Err(EarlyPrepared::Constant(Verdict::Unknown(
                UnknownReason::MalformedView,
            )));
        }
        if self
            .view
            .viewer
            .is_some_and(|side| side != self.player.team)
        {
            return Err(EarlyPrepared::Constant(Verdict::Unknown(
                UnknownReason::HiddenState,
            )));
        }
        let body = self.resolve_body(unit);
        if self.player.respawn_left > Ticks::ZERO
            && unit.is_none_or(|named| self.player.unit == Some(named))
        {
            return Err(EarlyPrepared::Constant(self.dead(&query.sample_order())));
        }
        let Some(body) = body else {
            return Err(EarlyPrepared::Constant(self.missing_body_verdict(unit)));
        };
        if !self.controls(body) {
            return Err(EarlyPrepared::Constant(
                if self.cheats && body.team != self.player.team && body.owner.is_some() {
                    Verdict::Unknown(UnknownReason::HiddenState)
                } else {
                    Verdict::Illegal(RejectReason::NotYourUnit)
                },
            ));
        }
        if body.hp <= 0 {
            return Err(EarlyPrepared::Constant(Verdict::Illegal(
                RejectReason::HeroDead,
            )));
        }
        if let Some(owner) = body.owner.and_then(|slot| self.view.player(slot))
            && owner.slot != self.player.slot
        {
            return Err(EarlyPrepared::Direct);
        }
        Ok(body)
    }

    fn build_prepared_query<'f>(
        &'f self,
        unit: Option<EntityId>,
        query: TargetQuery,
    ) -> (PreparedKind<'f>, Verdict) {
        let body = match self.resolve_prepared_body(unit, query) {
            Ok(body) => body,
            Err(early) => return early.into_result(),
        };
        if let TargetQuery::Cast(slot) = query
            && body
                .abilities
                .get(usize::from(slot.index()))
                .is_some_and(|ability| ability.id == AbilityId::EMPTY)
        {
            return (
                PreparedKind::Constant(Verdict::Illegal(RejectReason::EmptySlot)),
                Verdict::Legal,
            );
        }
        let sample = query.sample_order();
        let ctrl = command_control(body, &sample);
        if ctrl.is_illegal() {
            return (PreparedKind::Constant(ctrl), Verdict::Legal);
        }
        // Keep `pending` out of `prefix` and compose it last, matching `Facts::admit_bounded`
        // so target-dependent `UnknownReason`s take precedence over `QueueState`.
        let pending =
            self.pending
                .pending_for_body(body, self.player.unit, &sample, QueueMode::Now);
        let queue_prefix = if body.cast.is_some() && self.waits_for_cast(body, &sample) {
            Verdict::Unknown(UnknownReason::QueueState)
        } else {
            Verdict::Legal
        };
        let prefix = queue_prefix.and(ctrl);

        let kind = match query {
            TargetQuery::Move | TargetQuery::Attack => PreparedKind::Navigation {
                body,
                attack: matches!(query, TargetQuery::Attack),
                prefix,
                halt_prefix: ctrl,
                attack_loot_verdict: self.attack_on_loot(body),
            },
            TargetQuery::Cast(slot) => self.prepare_cast(body, slot, prefix, pending),
            TargetQuery::Use(slot) => self.prepare_use(body, slot, prefix, pending),
            TargetQuery::Put(slot) => self.prepare_put(body, slot, prefix),
            TargetQuery::Take => self.prepare_take(body, prefix),
        };
        let trailing = match kind {
            PreparedKind::Constant(_) | PreparedKind::Direct => Verdict::Legal,
            _ => pending,
        };
        (kind, trailing)
    }

    fn prepare_cast<'f>(
        &'f self,
        body: &'f UnitView,
        slot: AbilitySlot,
        prefix: Verdict,
        pending: Verdict,
    ) -> PreparedKind<'f> {
        let Some(ability) = body.abilities.get(usize::from(slot.index())) else {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::EmptySlot));
        };
        let Some((blocked, mana)) = self.cast_blocked_and_mana(body, slot, ability) else {
            return PreparedKind::Constant(
                prefix
                    .and(Verdict::Unknown(UnknownReason::HiddenState))
                    .and(pending),
            );
        };
        if !blocked.is_legal() {
            return PreparedKind::Constant(prefix.and(blocked).and(pending));
        }
        if matches!(
            ability.id,
            AbilityId::REINCARNATION
                | AbilityId::DARK_PORTAL
                | AbilityId::DELIVER
                | AbilityId::STATIC_REMNANT
                | AbilityId::ENCHANT_TOTEM
                | AbilityId::KEEN_TELEPORT
                | AbilityId::ELECTRIC_VORTEX
                | AbilityId::WISP_RELOCATE
                | AbilityId::DEAD_SHOT
                | AbilityId::TREE_DANCE
                | AbilityId::GRAPPLING_CLAW
        ) {
            return PreparedKind::Direct;
        }
        let Some(base_def) = crate::ability_def(ability.id) else {
            return PreparedKind::Constant(prefix.and(blocked).and(mana).and(pending));
        };
        let def = TargetingContext::observed(body, self.view).targeting(base_def, ability.on);
        let familiar_alt = ability.id == AbilityId::STONE_FORM_SELF_CAST && ability.on;
        let dummy = EntityId::side(0);
        PreparedKind::Cast {
            body,
            accepts_unit: familiar_alt || ability_aimed_right(&def, &Target::Unit(dummy)),
            accepts_vector_unit: ability_aimed_right(
                &def,
                &Target::VectorUnit {
                    unit: dummy,
                    end: Vec2::ZERO,
                },
            ),
            def,
            blocked,
            mana,
            prefix,
            ally_nova_possible: ability.id == AbilityId::SUPERNOVA,
            familiar_alt,
        }
    }

    fn resolve_prepared_use_item(
        &self,
        body: &UnitView,
        slot: ItemSlot,
        prefix: Verdict,
        pending: Verdict,
    ) -> Result<ItemView, EarlyPrepared> {
        let at = usize::from(slot.index());
        if !crate::valid_item_slot(at) || crate::in_stash(at) {
            return Err(EarlyPrepared::Constant(Verdict::Illegal(
                RejectReason::WrongTargetKind,
            )));
        }
        if slot == ItemSlot::NEUTRAL {
            if self.neutral_items == Some(false) {
                return Err(EarlyPrepared::Constant(Verdict::Illegal(
                    RejectReason::NeutralItemsDisabled,
                )));
            }
            let Some(neutral) = body.neutral else {
                return Err(EarlyPrepared::Constant(Verdict::Illegal(
                    RejectReason::EmptySlot,
                )));
            };
            let hidden = EarlyPrepared::Constant(
                prefix
                    .and(Verdict::Unknown(UnknownReason::HiddenState))
                    .and(pending),
            );
            if neutral.mana_cost.is_none() {
                return Err(hidden);
            }
            return neutral_as_item(neutral, body.owner.unwrap_or(self.player.slot)).ok_or(hidden);
        }
        let Some(item) = item_in(body, slot) else {
            return Err(EarlyPrepared::Constant(Verdict::Illegal(
                RejectReason::EmptySlot,
            )));
        };
        if item.id == crate::SCEPTER_ITEM {
            return Err(EarlyPrepared::Direct);
        }
        Ok(*item)
    }

    fn prepare_use<'f>(
        &'f self,
        body: &'f UnitView,
        slot: ItemSlot,
        prefix: Verdict,
        pending: Verdict,
    ) -> PreparedKind<'f> {
        let item = match self.resolve_prepared_use_item(body, slot, prefix, pending) {
            Ok(item) => item,
            Err(early) => return early.into_result().0,
        };
        let Some(def) = item_def(item.id) else {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::EmptySlot));
        };
        if !crate::can_use_item_slot(usize::from(slot.index()), def) {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::WrongTargetKind));
        }
        if self.item_muted_by_owner(body, &item) {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::ItemRestricted));
        }
        let (pre_non_give, mana_non_give, post_ctrl) =
            readiness::item_stages(body, slot, &item, false);
        let (pre_give, mana_give) = if matches!(def.ally, Some(crate::AllyUse::Give { .. })) {
            let (pre, mana, _) = readiness::item_stages(body, slot, &item, true);
            (pre, mana)
        } else {
            (pre_non_give, mana_non_give)
        };
        if pre_non_give.is_illegal() && pre_non_give == pre_give {
            return PreparedKind::Constant(pre_non_give);
        }
        let Some(aim) = item.aim else {
            return PreparedKind::Constant(
                prefix
                    .and(pre_non_give)
                    .and(mana_non_give)
                    .and(post_ctrl)
                    .and(pending),
            );
        };
        let dummy = EntityId::side(0);
        let accepts_unit = item.id == ItemId::CHAINMAIL
            || def.ally.is_some()
            || !matches!(crate::item_target(def, None), ItemTarget::Shape)
            || crate::item_aimed_right(def, aim, &Target::Unit(dummy));
        PreparedKind::Use {
            body,
            item,
            def,
            aim,
            pre_non_give,
            mana_non_give,
            pre_give,
            mana_give,
            post_ctrl,
            prefix,
            accepts_unit,
        }
    }

    fn prepare_put<'f>(
        &'f self,
        body: &'f UnitView,
        slot: ItemSlot,
        prefix: Verdict,
    ) -> PreparedKind<'f> {
        if !observed_control(body).allows(Act::Transfer) {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::Disabled));
        }
        if usize::from(slot.index()) == dotaoss_proto::NEUTRAL_SLOT {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::ItemRestricted));
        }
        let item = item_in(body, slot);
        if let Err(reason) = crate::put_item_refusal(
            usize::from(slot.index()),
            self.copied_bag_for(body),
            item.map(|item| crate::OrderItemFacts {
                id: item.id,
                owner: item.owner,
                rune: item.rune.is_some(),
                free_charges: 0,
                fresh: false,
            }),
        ) {
            return PreparedKind::Constant(Verdict::Illegal(reason));
        }
        let Some(item) = item else {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::EmptySlot));
        };
        PreparedKind::Put { body, item, prefix }
    }

    fn prepare_take<'f>(&'f self, body: &'f UnitView, prefix: Verdict) -> PreparedKind<'f> {
        if !observed_control(body).allows(Act::Transfer) {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::Disabled));
        }
        PreparedKind::Take {
            body,
            can_take_rune: body.kind == UnitKind::Hero && !readiness::illusion(body),
            prefix,
        }
    }
}

impl Prepared<'_, '_> {
    /// Returns `false` when every `Target::Unit(_)` is guaranteed `Verdict::Illegal(_)`.
    #[must_use]
    pub fn may_admit_unit(&self) -> bool {
        match &self.kind {
            PreparedKind::Constant(v) => !v.is_illegal(),
            PreparedKind::Direct
            | PreparedKind::Navigation { .. }
            | PreparedKind::Put { .. }
            | PreparedKind::Take { .. } => true,
            PreparedKind::Cast { accepts_unit, .. } | PreparedKind::Use { accepts_unit, .. } => {
                *accepts_unit
            }
        }
    }

    /// Returns `false` when every `Target::VectorUnit { .. }` is guaranteed `Verdict::Illegal(_)`.
    #[must_use]
    pub fn may_admit_vector_unit(&self) -> bool {
        match &self.kind {
            PreparedKind::Constant(v) => !v.is_illegal(),
            PreparedKind::Direct => true,
            PreparedKind::Cast {
                accepts_vector_unit,
                ..
            } => *accepts_vector_unit,
            PreparedKind::Navigation { .. }
            | PreparedKind::Use { .. }
            | PreparedKind::Put { .. }
            | PreparedKind::Take { .. } => false,
        }
    }

    /// Checks an arbitrary target with the same admission outcome as [`super::admit`]
    /// (`queue = false`).
    pub fn check(&self, target: Target) -> Verdict {
        if !self.query.accepts_target(target) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        self.check_without_pending(target).and(self.pending)
    }

    fn check_without_pending(&self, target: Target) -> Verdict {
        match &self.kind {
            PreparedKind::Constant(v) => *v,
            PreparedKind::Direct => match self.query.order(target) {
                Some(order) => self.facts.admit_bounded(self.unit, &order, QueueMode::Now),
                None => Verdict::Illegal(RejectReason::WrongTargetKind),
            },
            PreparedKind::Navigation {
                body,
                attack,
                prefix,
                halt_prefix,
                attack_loot_verdict,
            } => match target {
                Target::Vector { .. } | Target::VectorUnit { .. } => {
                    Verdict::Illegal(RejectReason::WrongTargetKind)
                }
                Target::None => *halt_prefix,
                Target::Pos(_) => *prefix,
                Target::Unit(id) => {
                    prefix.and(
                        self.facts
                            .navigation_id_target(body, id, *attack, || *attack_loot_verdict),
                    )
                }
            },
            PreparedKind::Cast {
                body,
                def,
                blocked,
                mana,
                prefix,
                ally_nova_possible,
                familiar_alt,
                ..
            } => {
                let ally_nova = *ally_nova_possible && matches!(target, Target::Unit(_));
                let fam_alt = *familiar_alt && matches!(target, Target::Unit(_) | Target::Pos(_));
                if !fam_alt && !ability_aimed_right(def, &target) {
                    return Verdict::Illegal(RejectReason::WrongTargetKind);
                }
                let verdict = match target {
                    Target::Unit(id) | Target::VectorUnit { unit: id, .. } => self
                        .facts
                        .cast_id_target(body, id, def, ally_nova, fam_alt, *blocked, *mana),
                    _ => blocked.and(*mana),
                };
                prefix.and(verdict)
            }
            PreparedKind::Use { .. } => self.check_use(target, None),
            PreparedKind::Put { body, item, prefix } => match target {
                Target::Vector { .. } | Target::VectorUnit { .. } => {
                    Verdict::Illegal(RejectReason::WrongTargetKind)
                }
                Target::None => *prefix,
                Target::Pos(_) => prefix.and(Verdict::Unknown(UnknownReason::DynamicGround)),
                Target::Unit(id) if !self.facts.seen(id) => {
                    Verdict::Illegal(RejectReason::UnknownTarget)
                }
                Target::Unit(id) => {
                    let mark = self.facts.seen_unit(id);
                    prefix.and(
                        crate::put_recipient_refusal(
                            id == body.id,
                            mark.is_some_and(|mark| mark.team == self.facts.player.team),
                            mark.is_some_and(|mark| self.facts.receives_stack(mark, item)),
                        )
                        .into(),
                    )
                }
            },
            PreparedKind::Take {
                body,
                can_take_rune,
                prefix,
            } => {
                let Target::Unit(id) = target else {
                    return Verdict::Illegal(RejectReason::WrongTargetKind);
                };
                let verdict = if let Some(loot) = self.facts.seen_loot(id) {
                    crate::take_refusal(false, *can_take_rune, self.facts.receives(body, loot.item))
                        .into()
                } else if self.facts.seen_rune(id).is_some() {
                    crate::take_refusal(true, *can_take_rune, false).into()
                } else if self.facts.seen_unit(id).is_some() {
                    crate::take_refusal(false, *can_take_rune, false).into()
                } else {
                    return Verdict::Illegal(RejectReason::UnknownTarget);
                };
                prefix.and(verdict)
            }
        }
    }

    /// Fast path for `Target::Unit(mark.id)` when `mark` is already a resolved `&UnitView` from
    /// `self.facts.view().units`, skipping `WorldView::unit` binary search.
    pub fn check_unit(&self, mark: &UnitView) -> Verdict {
        self.check_unit_without_pending(mark).and(self.pending)
    }

    fn check_unit_without_pending(&self, mark: &UnitView) -> Verdict {
        if !self.facts.unit_visible_to_seat(mark) {
            return match &self.kind {
                PreparedKind::Constant(v) => *v,
                PreparedKind::Direct => match self.query.order(Target::Unit(mark.id)) {
                    Some(order) => self.facts.admit_bounded(self.unit, &order, QueueMode::Now),
                    None => Verdict::Illegal(RejectReason::WrongTargetKind),
                },
                PreparedKind::Cast { accepts_unit, .. } if !*accepts_unit => {
                    Verdict::Illegal(RejectReason::WrongTargetKind)
                }
                PreparedKind::Use { .. } => self.check_use(Target::Unit(mark.id), None),
                _ => Verdict::Illegal(RejectReason::UnknownTarget),
            };
        }
        match &self.kind {
            PreparedKind::Constant(v) => *v,
            PreparedKind::Direct => match self.query.order(Target::Unit(mark.id)) {
                Some(order) => self.facts.admit_bounded(self.unit, &order, QueueMode::Now),
                None => Verdict::Illegal(RejectReason::WrongTargetKind),
            },
            PreparedKind::Navigation { body, prefix, .. } => {
                prefix.and(self.facts.objective_navigation(body, mark))
            }
            PreparedKind::Cast {
                body,
                def,
                blocked,
                mana,
                prefix,
                ally_nova_possible,
                familiar_alt,
                accepts_unit,
                ..
            } => {
                if !*accepts_unit {
                    return Verdict::Illegal(RejectReason::WrongTargetKind);
                }
                prefix.and(self.facts.cast_unit_target(
                    body,
                    mark,
                    def,
                    *ally_nova_possible,
                    *familiar_alt,
                    *blocked,
                    *mana,
                ))
            }
            PreparedKind::Use { accepts_unit, .. } => {
                if !*accepts_unit {
                    return Verdict::Illegal(RejectReason::WrongTargetKind);
                }
                self.check_use(Target::Unit(mark.id), Some(mark))
            }
            PreparedKind::Put { body, item, prefix } => prefix.and(
                crate::put_recipient_refusal(
                    mark.id == body.id,
                    mark.team == self.facts.player.team,
                    self.facts.receives_stack(mark, item),
                )
                .into(),
            ),
            PreparedKind::Take {
                can_take_rune,
                prefix,
                ..
            } => prefix.and(crate::take_refusal(false, *can_take_rune, false).into()),
        }
    }

    /// Fast path for `Target::VectorUnit { unit: mark.id, end }` when `mark` is already a
    /// resolved `&UnitView` from `self.facts.view().units`.
    pub fn check_vector_unit(&self, mark: &UnitView, end: Vec2) -> Verdict {
        if !matches!(self.query, TargetQuery::Cast(_) | TargetQuery::Use(_)) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        self.check_vector_unit_without_pending(mark, end)
            .and(self.pending)
    }

    fn check_vector_unit_without_pending(&self, mark: &UnitView, end: Vec2) -> Verdict {
        if !self.facts.unit_visible_to_seat(mark) {
            return match &self.kind {
                PreparedKind::Constant(v) => *v,
                PreparedKind::Direct => {
                    match self.query.order(Target::VectorUnit { unit: mark.id, end }) {
                        Some(order) => self.facts.admit_bounded(self.unit, &order, QueueMode::Now),
                        None => Verdict::Illegal(RejectReason::WrongTargetKind),
                    }
                }
                PreparedKind::Cast {
                    accepts_vector_unit,
                    ..
                } if *accepts_vector_unit => Verdict::Illegal(RejectReason::UnknownTarget),
                PreparedKind::Use { .. } => {
                    self.check_use(Target::VectorUnit { unit: mark.id, end }, None)
                }
                _ => Verdict::Illegal(RejectReason::WrongTargetKind),
            };
        }
        match &self.kind {
            PreparedKind::Constant(v) => *v,
            PreparedKind::Direct => {
                match self.query.order(Target::VectorUnit { unit: mark.id, end }) {
                    Some(order) => self.facts.admit_bounded(self.unit, &order, QueueMode::Now),
                    None => Verdict::Illegal(RejectReason::WrongTargetKind),
                }
            }
            PreparedKind::Cast {
                body,
                def,
                blocked,
                mana,
                prefix,
                accepts_vector_unit,
                ..
            } => {
                if !*accepts_vector_unit {
                    return Verdict::Illegal(RejectReason::WrongTargetKind);
                }
                prefix.and(
                    self.facts
                        .cast_unit_target(body, mark, def, false, false, *blocked, *mana),
                )
            }
            PreparedKind::Use { .. } => {
                self.check_use(Target::VectorUnit { unit: mark.id, end }, None)
            }
            PreparedKind::Navigation { .. }
            | PreparedKind::Put { .. }
            | PreparedKind::Take { .. } => Verdict::Illegal(RejectReason::WrongTargetKind),
        }
    }

    fn check_use(&self, target: Target, resolved_mark: Option<&UnitView>) -> Verdict {
        let PreparedKind::Use {
            body,
            item,
            def,
            aim,
            pre_non_give,
            mana_non_give,
            pre_give,
            mana_give,
            post_ctrl,
            prefix,
            ..
        } = &self.kind
        else {
            return Verdict::Unknown(UnknownReason::MalformedView);
        };
        let ally = def
            .ally
            .filter(|_| matches!(target, Target::Unit(id) if id != body.id));
        let gives = matches!(ally, Some(crate::AllyUse::Give { .. }));
        let (pre, mana) = if gives {
            (*pre_give, *mana_give)
        } else {
            (*pre_non_give, *mana_non_give)
        };
        if pre.is_illegal() {
            return pre;
        }
        prefix.and(self.facts.use_target(
            body,
            item,
            def,
            *aim,
            target,
            resolved_mark,
            ally,
            pre,
            mana,
            *post_ctrl,
        ))
    }
}
