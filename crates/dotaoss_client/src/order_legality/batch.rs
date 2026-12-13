//! Prepared per-action target queries that amortize snapshot, readiness, and targeting setup
//! across many candidate targets for the same `(body, action)` pair.

use dotaoss_core::{
    AbilityDef, ItemDef, ItemTarget, ability_aimed_right,
    control::{Act, observed_control},
    item_def,
};
use dotaoss_proto::{
    AbilityId, AbilitySlot, Aim, EntityId, ItemId, ItemSlot, ItemView, Order, RejectReason, Target,
    UnitKind, UnitView,
};

use super::{
    OrderContext, UnknownReason, Verdict, ally_block_verdict, command_control, item_in, readiness,
    targeting,
};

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
    pub(super) const fn order(self, target: Target) -> Order {
        match self {
            Self::Move => Order::Move { target },
            Self::Attack => Order::Attack { target },
            Self::Cast(slot) => Order::Cast { slot, target },
            Self::Use(slot) => Order::Use { slot, target },
            Self::Put(slot) => Order::Put { slot, target },
            Self::Take => Order::Take { target },
        }
    }
}

/// Target-independent state prepared once for one `(body, TargetQuery)` on an [`OrderContext`].
///
/// Produces admission verdicts matching [`OrderContext::check`] (with `queue = false`) while
/// reusing body resolution, control checks, readiness, and effective ability/item definitions.
pub struct PreparedTargetQuery<'ctx, 'a> {
    ctx: &'ctx OrderContext<'a>,
    unit: Option<EntityId>,
    query: TargetQuery,
    kind: PreparedKind<'ctx>,
}

#[allow(
    clippy::large_enum_variant,
    reason = "stack-allocated per query to avoid heap allocation on the hot path"
)]
enum PreparedKind<'a> {
    /// Every target resolves to the same verdict (or `Illegal` for all targets).
    Constant(Verdict),
    /// Delegate directly to `OrderContext::check_bounded` (rare shared-owner or special cases).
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
        ready: Verdict,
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
        ready_non_give: Verdict,
        ready_give: Verdict,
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

impl<'a> OrderContext<'a> {
    /// Prepares a target-independent query for `(unit, query)` so callers checking many targets
    /// (such as all visible units in a scene) avoid repeating body, control, readiness, and
    /// targeting setup per target.
    pub fn prepare_target_query<'ctx>(
        &'ctx self,
        unit: Option<EntityId>,
        query: TargetQuery,
    ) -> PreparedTargetQuery<'ctx, 'a> {
        let kind = self.build_prepared_query(unit, query);
        PreparedTargetQuery {
            ctx: self,
            unit,
            query,
            kind,
        }
    }

    fn build_prepared_query<'ctx>(
        &'ctx self,
        unit: Option<EntityId>,
        query: TargetQuery,
    ) -> PreparedKind<'ctx> {
        if !self.bounded() {
            return PreparedKind::Constant(Verdict::Unknown(UnknownReason::MalformedView));
        }
        if self
            .view
            .viewer
            .is_some_and(|side| side != self.player.team)
        {
            return PreparedKind::Constant(Verdict::Unknown(UnknownReason::HiddenState));
        }
        let body = self.resolve_body(unit);
        if self.player.respawn_left > 0 && unit.is_none_or(|named| self.player.unit == Some(named))
        {
            return PreparedKind::Constant(self.dead(query.order(Target::None)));
        }
        let Some(body) = body else {
            return PreparedKind::Constant(Verdict::Unknown(UnknownReason::HiddenState));
        };
        if !self.controls(body) {
            return PreparedKind::Constant(
                if self.cheats && body.team != self.player.team && body.owner.is_some() {
                    Verdict::Unknown(UnknownReason::HiddenState)
                } else {
                    Verdict::Illegal(RejectReason::NotYourUnit)
                },
            );
        }
        if body.hp <= 0 {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::HeroDead));
        }
        if let Some(owner) = body.owner.and_then(|slot| self.view.player(slot))
            && owner.slot != self.player.slot
        {
            return PreparedKind::Direct;
        }
        let sample = query.order(Target::Pos(dotaoss_proto::Vec2::ZERO));
        let ctrl = command_control(body, sample);
        if ctrl.is_illegal() {
            return PreparedKind::Constant(ctrl);
        }
        let queue_prefix = if body.cast.is_some() && self.waits_for_cast(body, sample) {
            Verdict::Unknown(UnknownReason::QueueState)
        } else {
            Verdict::Legal
        };
        let prefix = queue_prefix.and(ctrl);

        match query {
            TargetQuery::Move | TargetQuery::Attack => PreparedKind::Navigation {
                body,
                attack: matches!(query, TargetQuery::Attack),
                prefix,
                halt_prefix: ctrl,
                attack_loot_verdict: self.attack_on_loot(body),
            },
            TargetQuery::Cast(slot) => self.prepare_cast(body, slot, prefix),
            TargetQuery::Use(slot) => self.prepare_use(body, slot, prefix),
            TargetQuery::Put(slot) => self.prepare_put(body, slot, prefix),
            TargetQuery::Take => self.prepare_take(body, prefix),
        }
    }

    fn prepare_cast<'ctx>(
        &'ctx self,
        body: &'ctx UnitView,
        slot: AbilitySlot,
        prefix: Verdict,
    ) -> PreparedKind<'ctx> {
        let Some(ability) = body.abilities.get(usize::from(slot.0)) else {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::EmptySlot));
        };
        let Some(ready) = self.cast_readiness(body, slot, ability) else {
            return PreparedKind::Constant(
                prefix.and(Verdict::Unknown(UnknownReason::HiddenState)),
            );
        };
        if ready.is_illegal() {
            return PreparedKind::Constant(ready);
        }
        // Keep rare custom-target spells on the exact canonical path.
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
        let Some(base_def) = dotaoss_core::ability_def(ability.id) else {
            return PreparedKind::Constant(prefix.and(ready));
        };
        let facts = crate::AbilityEvalContext::observed_for_targeting(body, self.view);
        let def = facts.targeting(base_def, ability.on);
        let ally_nova_possible = ability.id == AbilityId::SUPERNOVA;
        let familiar_alt = ability.id == AbilityId::STONE_FORM_SELF_CAST && ability.on;
        let dummy = EntityId {
            idx: 0,
            generation: 0,
        };
        let accepts_unit = familiar_alt || ability_aimed_right(&def, &Target::Unit(dummy));
        let accepts_vector_unit = ability_aimed_right(
            &def,
            &Target::VectorUnit {
                unit: dummy,
                end: dotaoss_proto::Vec2::ZERO,
            },
        );
        PreparedKind::Cast {
            body,
            def,
            ready,
            prefix,
            ally_nova_possible,
            familiar_alt,
            accepts_unit,
            accepts_vector_unit,
        }
    }

    fn prepare_use<'ctx>(
        &'ctx self,
        body: &'ctx UnitView,
        slot: ItemSlot,
        prefix: Verdict,
    ) -> PreparedKind<'ctx> {
        let at = usize::from(slot.0);
        if !dotaoss_core::valid_item_slot(at) || dotaoss_core::in_stash(at) {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::WrongTargetKind));
        }
        let item = if slot == ItemSlot::NEUTRAL {
            if self.neutral_items == Some(false) {
                return PreparedKind::Constant(Verdict::Illegal(
                    RejectReason::NeutralItemsDisabled,
                ));
            }
            let Some(neutral) = body.neutral else {
                return PreparedKind::Constant(Verdict::Illegal(RejectReason::EmptySlot));
            };
            if neutral.mana_cost.is_none() {
                return PreparedKind::Constant(
                    prefix.and(Verdict::Unknown(UnknownReason::HiddenState)),
                );
            }
            let Some(item) =
                crate::session::neutral_as_item(neutral, body.owner.unwrap_or(self.player.slot))
            else {
                return PreparedKind::Constant(
                    prefix.and(Verdict::Unknown(UnknownReason::HiddenState)),
                );
            };
            item
        } else {
            let Some(item) = item_in(body, slot) else {
                return PreparedKind::Constant(Verdict::Illegal(RejectReason::EmptySlot));
            };
            if item.id == dotaoss_core::SCEPTER_ITEM {
                return PreparedKind::Direct;
            }
            *item
        };
        let Some(def) = item_def(item.id) else {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::EmptySlot));
        };
        if dotaoss_core::can_use_item_slot(at, def) && self.item_muted_by_owner(body, &item) {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::ItemRestricted));
        }
        let ready_non_give = readiness::item_ready(body, slot, &item, false);
        let ready_give = if matches!(def.ally, Some(dotaoss_core::AllyUse::Give { .. })) {
            readiness::item_ready(body, slot, &item, true)
        } else {
            ready_non_give
        };
        if ready_non_give.is_illegal() && ready_give.is_illegal() {
            return PreparedKind::Constant(ready_non_give);
        }
        let Some(aim) = item.aim else {
            return PreparedKind::Constant(prefix.and(ready_non_give));
        };
        let dummy = EntityId {
            idx: 0,
            generation: 0,
        };
        let accepts_unit = item.id == ItemId::CHAINMAIL
            || def.ally.is_some()
            || !matches!(dotaoss_core::item_target(def, None), ItemTarget::Shape)
            || dotaoss_core::item_aimed_right(def, aim, &Target::Unit(dummy));
        PreparedKind::Use {
            body,
            item,
            def,
            aim,
            ready_non_give,
            ready_give,
            prefix,
            accepts_unit,
        }
    }

    fn prepare_put<'ctx>(
        &'ctx self,
        body: &'ctx UnitView,
        slot: ItemSlot,
        prefix: Verdict,
    ) -> PreparedKind<'ctx> {
        if !observed_control(body).allows(Act::Transfer) {
            return PreparedKind::Constant(Verdict::Illegal(RejectReason::Disabled));
        }
        let item = item_in(body, slot);
        if let Err(reason) = dotaoss_core::put_item_refusal(
            usize::from(slot.0),
            self.copied_bag_for(body),
            item.map(|item| dotaoss_core::OrderItemFacts {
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

    fn prepare_take<'ctx>(&'ctx self, body: &'ctx UnitView, prefix: Verdict) -> PreparedKind<'ctx> {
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

impl<'ctx, 'a> PreparedTargetQuery<'ctx, 'a> {
    /// Returns `false` when every `Target::Unit(_)` is guaranteed `Verdict::Illegal(_)`.
    #[must_use]
    pub fn may_admit_unit(&self) -> bool {
        match &self.kind {
            PreparedKind::Constant(v) => !v.is_illegal(),
            PreparedKind::Direct
            | PreparedKind::Navigation { .. }
            | PreparedKind::Put { .. }
            | PreparedKind::Take { .. } => true,
            PreparedKind::Cast { accepts_unit, .. } => *accepts_unit,
            PreparedKind::Use { accepts_unit, .. } => *accepts_unit,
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

    /// Checks an arbitrary target with the same admission outcome as [`OrderContext::check`]
    /// (`queue = false`).
    pub fn check(&self, target: Target) -> Verdict {
        match &self.kind {
            PreparedKind::Constant(v) => *v,
            PreparedKind::Direct => {
                self.ctx
                    .check_bounded(self.unit, self.query.order(target), false)
            }
            PreparedKind::Navigation {
                body,
                attack,
                prefix,
                halt_prefix,
                attack_loot_verdict,
            } => {
                if matches!(target, Target::Vector { .. } | Target::VectorUnit { .. }) {
                    return Verdict::Illegal(RejectReason::WrongTargetKind);
                }
                if target == Target::None {
                    return *halt_prefix;
                }
                let Target::Unit(id) = target else {
                    return *prefix;
                };
                if let Some(mark) = self.ctx.unit(id) {
                    return prefix.and(self.ctx.objective_navigation(body, mark));
                }
                if self.ctx.loot(id).is_some() {
                    return if *attack {
                        prefix.and(*attack_loot_verdict)
                    } else {
                        *prefix
                    };
                }
                if self.ctx.rune(id).is_some() {
                    return *prefix;
                }
                Verdict::Illegal(RejectReason::UnknownTarget)
            }
            PreparedKind::Cast {
                body,
                def,
                ready,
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
                let (Target::Unit(id) | Target::VectorUnit { unit: id, .. }) = target else {
                    return prefix.and(*ready);
                };
                if let Some(mark) = self.ctx.unit(id) {
                    return prefix.and(
                        self.ctx
                            .cast_unit_target(body, mark, def, ally_nova, fam_alt, *ready),
                    );
                }
                if self.ctx.rune(id).is_some() {
                    return prefix.and(ready.and(Verdict::from_check(
                        def.behavior.has(dotaoss_core::Behavior::RUNE_TARGET),
                        RejectReason::WrongTargetKind,
                    )));
                }
                if self.ctx.loot(id).is_some() {
                    return prefix.and(ready.and(Verdict::Unknown(UnknownReason::HiddenState)));
                }
                Verdict::Illegal(RejectReason::UnknownTarget)
            }
            PreparedKind::Use { .. } => self.check_use(target, None),
            PreparedKind::Put {
                body, item, prefix, ..
            } => match target {
                Target::Vector { .. } | Target::VectorUnit { .. } => {
                    Verdict::Illegal(RejectReason::WrongTargetKind)
                }
                Target::None => *prefix,
                Target::Pos(_) => prefix.and(Verdict::Unknown(UnknownReason::DynamicGround)),
                Target::Unit(id) => {
                    if !self.ctx.seen(id) {
                        return Verdict::Illegal(RejectReason::UnknownTarget);
                    }
                    let mark = self.ctx.unit(id);
                    prefix.and(
                        dotaoss_core::put_recipient_refusal(
                            id == body.id,
                            mark.is_some_and(|mark| mark.team == self.ctx.player.team),
                            mark.is_some_and(|mark| self.ctx.receives_stack(mark, item)),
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
                if let Some(loot) = self.ctx.loot(id) {
                    return prefix.and(
                        dotaoss_core::take_refusal(
                            false,
                            *can_take_rune,
                            self.ctx.receives(body, loot.item),
                        )
                        .into(),
                    );
                }
                if self.ctx.rune(id).is_some() {
                    return prefix
                        .and(dotaoss_core::take_refusal(true, *can_take_rune, false).into());
                }
                if self.ctx.unit(id).is_some() {
                    return prefix
                        .and(dotaoss_core::take_refusal(false, *can_take_rune, false).into());
                }
                Verdict::Illegal(RejectReason::UnknownTarget)
            }
        }
    }

    /// Fast path for `Target::Unit(mark.id)` when `mark` is already a resolved `&UnitView` from
    /// `self.ctx.view.units`, skipping `WorldView::unit` binary search.
    pub fn check_unit(&self, mark: &UnitView) -> Verdict {
        match &self.kind {
            PreparedKind::Constant(v) => *v,
            PreparedKind::Direct => {
                self.ctx
                    .check_bounded(self.unit, self.query.order(Target::Unit(mark.id)), false)
            }
            PreparedKind::Navigation { body, prefix, .. } => {
                prefix.and(self.ctx.objective_navigation(body, mark))
            }
            PreparedKind::Cast {
                body,
                def,
                ready,
                prefix,
                ally_nova_possible,
                familiar_alt,
                accepts_unit,
                ..
            } => {
                if !*accepts_unit {
                    return Verdict::Illegal(RejectReason::WrongTargetKind);
                }
                prefix.and(self.ctx.cast_unit_target(
                    body,
                    mark,
                    def,
                    *ally_nova_possible,
                    *familiar_alt,
                    *ready,
                ))
            }
            PreparedKind::Use { accepts_unit, .. } => {
                if !*accepts_unit {
                    return Verdict::Illegal(RejectReason::WrongTargetKind);
                }
                self.check_use(Target::Unit(mark.id), Some(mark))
            }
            PreparedKind::Put {
                body, item, prefix, ..
            } => prefix.and(
                dotaoss_core::put_recipient_refusal(
                    mark.id == body.id,
                    mark.team == self.ctx.player.team,
                    self.ctx.receives_stack(mark, item),
                )
                .into(),
            ),
            PreparedKind::Take {
                can_take_rune,
                prefix,
                ..
            } => prefix.and(dotaoss_core::take_refusal(false, *can_take_rune, false).into()),
        }
    }

    /// Fast path for `Target::VectorUnit { unit: mark.id, end }` when `mark` is already a
    /// resolved `&UnitView` from `self.ctx.view.units`.
    pub fn check_vector_unit(&self, mark: &UnitView, end: dotaoss_proto::Vec2) -> Verdict {
        match &self.kind {
            PreparedKind::Constant(v) => *v,
            PreparedKind::Direct => self.ctx.check_bounded(
                self.unit,
                self.query.order(Target::VectorUnit { unit: mark.id, end }),
                false,
            ),
            PreparedKind::Cast {
                body,
                def,
                ready,
                prefix,
                accepts_vector_unit,
                ..
            } => {
                if !*accepts_vector_unit {
                    return Verdict::Illegal(RejectReason::WrongTargetKind);
                }
                prefix.and(
                    self.ctx
                        .cast_unit_target(body, mark, def, false, false, *ready),
                )
            }
            PreparedKind::Navigation { .. }
            | PreparedKind::Use { .. }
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
            ready_non_give,
            ready_give,
            prefix,
            ..
        } = &self.kind
        else {
            unreachable!("check_use only called for PreparedKind::Use");
        };
        let ally = def
            .ally
            .filter(|_| matches!(target, Target::Unit(id) if id != body.id));
        let gives = matches!(ally, Some(dotaoss_core::AllyUse::Give { .. }));
        let ready = if gives { *ready_give } else { *ready_non_give };
        if item.id == ItemId::CHAINMAIL && target != Target::Unit(body.id) {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        let mark = match (resolved_mark, target) {
            (Some(mark), _) => Some(mark),
            (None, Target::Unit(id)) => {
                let unit = self.ctx.unit(id);
                if unit.is_none() && self.ctx.loot(id).is_none() && self.ctx.rune(id).is_none() {
                    return Verdict::Illegal(RejectReason::UnknownTarget);
                }
                unit
            }
            (None, _) => None,
        };
        let fits = match dotaoss_core::item_target(def, ally) {
            ItemTarget::AlliedCombatant => mark.is_some_and(|mark| {
                mark.team == body.team && mark.hp > 0 && dotaoss_core::is_mendable_unit(mark.kind)
            }),
            ItemTarget::Ally(ally) => mark.is_some_and(|mark| {
                mark.id != body.id
                    && mark.team == body.team
                    && mark.hp > 0
                    && dotaoss_core::takes_ally_use(ally, mark.kind, readiness::has_bag(mark))
            }),
            ItemTarget::OwnPools => target == Target::None || target == Target::Unit(body.id),
            ItemTarget::Shape => {
                dotaoss_core::item_aimed_right(def, *aim, &target)
                    && mark.is_none_or(|mark| dotaoss_core::item_reaches_kind(def.id, mark.kind))
            }
        };
        if !fits {
            return Verdict::Illegal(RejectReason::WrongTargetKind);
        }
        let ready = mark.map_or(ready, |mark| {
            ready
                .and(ally_block_verdict(body, mark))
                .and(targeting::item_unit_target(body, mark, def, gives))
        });
        let ready = if def.mana_deficit {
            let receiver = match target {
                Target::Unit(id) if id != body.id => mark,
                _ => Some(*body),
            };
            ready.and(receiver.map_or(
                Verdict::Unknown(UnknownReason::HiddenState),
                readiness::mana_deficit,
            ))
        } else {
            ready
        };
        if *aim == Aim::Building {
            let destination = if def.scroll().is_some() {
                self.ctx.scroll_target(body, target)
            } else {
                Verdict::Illegal(RejectReason::WrongTargetKind)
            };
            return prefix.and(ready.and(destination));
        }
        prefix.and(ready)
    }
}
