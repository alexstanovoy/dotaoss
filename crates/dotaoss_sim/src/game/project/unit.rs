//! Unit body, aggro, deny eligibility, activity, and status projection.

use dotaoss_core::{ModifierKind, kind_def, phase_ticks_left, rules};
use dotaoss_proto::{
    AbilityId, ActionPhase as WireActionPhase, ActivityFlags, AggroView, Beat, CastRates,
    CourierPhase, CourierView, CreepTier, Fixed, GameSpan, Inflictor, OwnUnitView, StatPanelView,
    StatusFlags, SwingView, Team, Tick, Ticks, UnitActionView, UnitKind, UnitUpgrades, UnitView,
    WorkshopCastability,
};

use super::{
    ProjectScratch, Sheet, UnitBuffers, per_second_view, recyclable_buffer, shown, wire_id,
};
use crate::game::{ActionPhase, ActionState, Entity, Stats, World};

impl World {
    /// Whom one carried unit of a kind fights, as far as the viewer is told,
    /// or nothing when there is nothing to tell.
    pub fn project_aggro(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        kind: UnitKind,
    ) -> Option<AggroView> {
        if self.mischief_disguises(viewer, entity) {
            return None;
        }
        let held = self.target_of(entity);
        let swing = self.swing_of(entity);
        let lane = kind_def(kind)
            .lane_creep
            .then(|| self.lane_ai.get(entity))
            .flatten();
        let cooldown = self.orders.get(entity).map_or(0, |orders| orders.cooldown);
        let own = viewer.is_none() || self.own_to(viewer, entity);
        let player_controlled = kind == UnitKind::Hero || self.owner.contains(entity);
        // A hero's wait is its own side's; a tower's is anyone's to see; other units do not wait.
        let draw_wait = match kind {
            UnitKind::Hero if own => Some(Ticks::new(cooldown)),
            UnitKind::Tower => Some(Ticks::new(cooldown)),
            _ => None,
        };
        let returning =
            kind_def(kind).neutral && self.neutral_ai.get(entity).is_some_and(|ai| ai.going_home);
        // A hold is on the target: of one the view does not carry, nothing
        // is told. The opposing side is told an enemy player-controlled unit's
        // target once it has begun to swing at it, never while it walks up, and
        // never an enemy/neutral windup swing.
        let carried_target = held.filter(|on| self.carried(viewer, *on));
        let engaged = carried_target.is_some_and(|on| self.engaged_on(entity, on));
        let told = carried_target.filter(|_| own || !player_controlled || engaged);
        let target = told.map(wire_id);
        let held_for = target
            .map(|_| Ticks::new(lane.map_or(0, |ai| ai.keep_until.saturating_sub(self.tick))));
        let swing = own
            .then_some(swing)
            .flatten()
            .filter(|(on, _)| self.carried(viewer, *on))
            .map(|(on, strike_in)| SwingView {
                target: wire_id(on),
                strike_in: Ticks::new(strike_in),
            });
        let is_hero = kind == UnitKind::Hero;
        let aggressive = is_hero && self.provoked(entity);
        let chasing = is_hero && self.hunting_weak_hero(entity, carried_target);
        let quiet = target.is_none()
            && swing.is_none()
            && !aggressive
            && !chasing
            && draw_wait.is_none_or(|wait| wait == Ticks::ZERO)
            && !returning;
        (!quiet).then(|| AggroView {
            unit: wire_id(entity),
            target,
            swing,
            returning,
            held_for,
            draw_wait,
            engaged,
            aggressive,
            chasing,
        })
    }

    /// Whether the hero walks up to a visible enemy hero at a quarter of its health or less, to attack it (probed on the real
    /// client, Dota 7.42a: from an attack order or an acquired target alike, not from a move order, not for a creep or
    /// ward, and only while the prey is carried in the viewer's view and stays at or below a quarter health).
    fn hunting_weak_hero(&self, entity: Entity, carried_target: Option<Entity>) -> bool {
        carried_target.is_some_and(|prey| {
            self.is_hero(prey)
                && self.team.get(prey) != self.team.get(entity)
                && self
                    .health
                    .get(prey)
                    .zip(self.stats.get(prey))
                    .is_some_and(|(health, stats)| {
                        health.hp > Fixed::ZERO
                            && i64::from(health.hp.raw) * 4 <= i64::from(stats.max_hp.raw)
                    })
        }) && self.walking(entity)
    }

    /// Whether an enemy its side sees stands within the hero's attack range and
    /// [`rules::AGGRESSIVE_STANCE_MARGIN`] more, edge to edge (probed on the real client, Dota 7.42a: a hero, creep,
    /// ward or courier; never a neutral, a building, an invisible, an invulnerable or a dead one).
    fn provoked(&self, entity: Entity) -> bool {
        let (Some(at), Some(stats)) = (self.pos(entity), self.stats.get(entity)) else {
            return false;
        };
        let reach = stats.attack_range + rules::units(rules::AGGRESSIVE_STANCE_MARGIN);
        // Read off the bodies themselves, and sight as the view tells it: a view must not depend
        // on the spatial index or on what hostility cached, which a write between two settles leaves
        // behind.
        self.entities.iter().any(|other| {
            self.team.get(other) != Some(&Team::Neutral)
                && self
                    .kind
                    .get(other)
                    .is_some_and(|kind| !kind_def(*kind).structure)
                && self.pos(other).is_some_and(|there| {
                    there.within(
                        at,
                        Fixed {
                            raw: reach.raw.saturating_add(self.area_bound(other).raw),
                        },
                    )
                })
                && self.hostile_unseen(entity, other)
                && self
                    .team
                    .get(entity)
                    .is_some_and(|&side| self.shows_unit(side, other))
        })
    }

    /// Whether a unit set on `held` has begun to swing at it and keeps to it: during a swing at it, and between two
    /// swings while it stands in reach. A unit that walks up to its target, or whose last swing was at another, has not
    /// (Dota 7.42a names an attack target from the frame the swing starts, never during the walk).
    fn engaged_on(&self, entity: Entity, held: Entity) -> bool {
        let Some(action) = self.action.get(entity) else {
            return false;
        };
        match action.state {
            ActionState::Attack { target, .. } => target == held,
            ActionState::Ready => action.attack_cooldown > 0 && self.in_reach(entity, held),
            ActionState::CastAbility { .. } | ActionState::UseItem { .. } => false,
        }
    }

    /// The swing an entity has in its windup: whom at, and in how many ticks
    /// it strikes at the current attack speed.
    fn swing_of(&self, entity: Entity) -> Option<(Entity, u32)> {
        let ActionState::Attack {
            target,
            phase: ActionPhase::Before { progress },
        } = self.action.get(entity)?.state
        else {
            return None;
        };
        let stats = self.stats.get(entity)?;
        Some((
            target,
            phase_ticks_left(
                self.vendetta_attack_point(entity, stats.attack_point),
                progress,
                stats.attack_speed,
            ),
        ))
    }

    /// The hero an entity shows as: the one it is an illusion of, or
    /// itself.
    pub fn shows_as(&self, entity: Entity) -> Entity {
        if self.modifiers.get(entity).is_some_and(|modifiers| {
            modifiers.active().any(|held| {
                dotaoss_core::disclosure::public_illusion_effect(held.effect_id(), held.inflictor)
            })
        }) {
            return entity;
        }
        self.illusion
            .get(entity)
            .map_or(entity, |illusion| illusion.of)
    }

    /// One unit as a viewer is told of it: its queue to its own side alone,
    /// and an illusion to the other side as its hero (see the contract).
    pub fn told_unit(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        previous: Option<&mut UnitView>,
        scratch: &mut ProjectScratch,
        observe_castability: bool,
    ) -> Option<(UnitView, WorkshopCastability)> {
        let (mut unit, mut castability) =
            self.project_unit(viewer, entity, previous, scratch, observe_castability)?;
        if let Some(team) = viewer {
            unit.vision_grant = unit.vision_grant.filter(|(side, _)| *side == team);
        }
        if viewer.is_none() || self.own_to(viewer, entity) {
            return Some((unit, castability));
        }
        if self.infest_controls_host(entity) {
            unit.owner = None;
        }
        // The sheet first, so that nothing it copies from the hero escapes
        // what is kept from the other side below. Only a hero the viewer
        // sees lends its sheet: one in the fog would tell, through its
        // illusion, what it learns, spends and buys there; the illusion
        // shows its own sheet, copied from the hero when it was made.
        let shown = self.shows_as(entity);
        if shown != entity
            && let Some(team) = viewer
        {
            if let Some(sheet) = self.sheet_of(team, shown, scratch, observe_castability) {
                // An illusion of a hero of another side (Disruption of a foe) hides nothing from
                // the hero's own side: it keeps the seat that commands it, not the hero's.
                let commander = unit.owner;
                let cross_side = self.team.get(shown) != self.team.get(entity);
                let illusion_moving = (unit.activity.modifiers.bits & ActivityFlags::MOVING) != 0;
                unit.action = self.worn_attack_phase(entity, shown, unit.action);
                let mut hero = sheet.body.clone();
                hero.abilities = core::mem::take(&mut unit.abilities);
                hero.abilities.clone_from(&sheet.abilities);
                hero.items = core::mem::take(&mut unit.items);
                hero.items.clone_from(&sheet.items);
                let hero_activity = sheet.body.activity;
                dotaoss_core::disclosure::wear_sheet(&mut unit, hero);
                castability = sheet.castability;
                unit.activity = dotaoss_core::disclosure::wear_disguise_activity(
                    hero_activity,
                    illusion_moving,
                    unit.move_speed,
                    self.def.get(shown).map_or(0, |d| d.0.move_speed),
                    self.stats
                        .get(shown)
                        .map_or(Fixed::ZERO, |stats| stats.attack_speed),
                    unit.action.map(|action| action.phase),
                );
                if cross_side {
                    unit.owner = commander;
                }
            } else if self.team.get(shown) == self.team.get(entity) {
                // Keep the illusion's spawn sheet while the mimicked hero is fogged, but mask
                // `owner` to the mimicked teammate's slot so cross-seat illusions (e.g. Shadow
                // Demon Disruption of an ally) do not unmask their caster's slot.
                unit.owner = self.owner.get(shown).copied();
            }
        }
        if let Some(team) = viewer
            && dotaoss_core::disclosure::has_sighted_state(&unit)
            && !self.can_see_point(team, unit.pos)
        {
            let watchers_awake =
                self.clock() >= self.schedule().horn + dotaoss_core::OBJECTIVES_OPEN_AFTER_HORN;
            dotaoss_core::disclosure::redact_fogged_objective(&mut unit, team, watchers_awake);
        }
        unit.vision_grant = unit.vision_grant.filter(|(side, _)| Some(*side) == viewer);
        keep_to_its_side(&mut unit);
        Some((unit, castability))
    }

    /// The sheet a hero lends its illusions in one side's view, projected once for every
    /// illusion of it in the view: none while the side does not see the hero, or sees it
    /// disguised by Mischief.
    fn sheet_of<'a>(
        &self,
        viewer: Team,
        hero: Entity,
        scratch: &'a mut ProjectScratch,
        observe_castability: bool,
    ) -> Option<&'a Sheet> {
        let at = match scratch.sheets.iter().position(|(of, _)| *of == hero) {
            Some(at) => at,
            None => {
                let sheet = (self.shows(viewer, hero)
                    && !self.mischief_disguises(Some(viewer), hero))
                .then(|| self.project_unit(Some(viewer), hero, None, scratch, observe_castability))
                .flatten()
                .map(|(mut body, castability)| {
                    let abilities = core::mem::take(&mut body.abilities);
                    let items = core::mem::take(&mut body.items);
                    scratch.save(&mut body);
                    Sheet {
                        body,
                        abilities,
                        items,
                        castability,
                    }
                });
                scratch.sheets.push((hero, sheet));
                scratch.sheets.len() - 1
            }
        };
        scratch.sheets[at].1.as_ref()
    }

    /// Whole-point displayed mana, max mana, per-second mana regen, and evasion for `entity`.
    pub fn unit_shown_illusion_state(&self, entity: Entity) -> (i32, i32, Fixed, Fixed) {
        let mana = self.mana.get(entity).map_or(0, |mana| shown(mana.mana));
        let (max_mana, regen, evasion) =
            self.stats
                .get(entity)
                .map_or((0, Fixed::ZERO, Fixed::ZERO), |stats| {
                    (
                        stats.max_mana.to_int(),
                        per_second_view(stats.mana_regen),
                        stats.evasion.fraction(),
                    )
                });
        (mana, max_mana, regen, evasion)
    }

    /// Projects an opposing hero's redacted sheet for caching beside [`crate::game::Handles`]
    /// while its disguising illusions stand in view and the real hero is hidden or Mischief-disguised.
    pub fn project_enemy_hero_sheet(
        &self,
        viewer: Team,
        hero: Entity,
        illusion_mana: i32,
        illusion_evasion: Fixed,
    ) -> Option<dotaoss_core::disclosure::CachedHeroSheet> {
        let mut scratch = ProjectScratch::default();
        let (body, _) = if self.mischief_disguises(Some(viewer), hero) {
            let (mut full, cast) = self.project_unit(None, hero, None, &mut scratch, false)?;
            if let Some(enemy_bar) = self.enemy_bar_unless_recycled(
                hero,
                &full.abilities,
                &mut scratch.ability_slots,
                &mut scratch.spare_bars,
            ) {
                let own = core::mem::take(&mut full.abilities);
                full.abilities = enemy_bar
                    .into_iter()
                    .map(|id| {
                        own.iter()
                            .find(|ab| ab.id == id)
                            .copied()
                            .unwrap_or_else(|| dotaoss_proto::AbilityView {
                                id,
                                level: None,
                                max_level: dotaoss_core::ability_def(id)
                                    .map_or(0, |def| def.max_level),
                                aim: dotaoss_proto::Aim::Own,
                                passive: false,
                                on: false,
                                own: None,
                            })
                    })
                    .collect();
            }
            (full, cast)
        } else {
            self.project_unit(Some(viewer), hero, None, &mut scratch, false)?
        };
        let stats = self.stats.get(hero)?;
        let base_move_speed = self.def.get(hero).map_or(0, |d| d.0.move_speed);
        Some(dotaoss_core::disclosure::CachedHeroSheet::from_hero(
            body,
            base_move_speed,
            stats.attack_point,
            stats.attack_backswing,
            illusion_mana,
            illusion_evasion,
            Tick::new(self.tick),
        ))
    }

    /// Keep an illusion's displayed attack progress consistent with its worn stats,
    /// without copying anything about the real hero's current action.
    fn worn_attack_phase(
        &self,
        body: Entity,
        hero: Entity,
        action: Option<UnitActionView>,
    ) -> Option<UnitActionView> {
        let actual = self.stats.get(body)?;
        let shown = self.stats.get(hero)?;
        dotaoss_core::disclosure::worn_attack_phase(
            action,
            Tick::new(self.tick),
            actual.attack_speed,
            actual.attack_point,
            shown.attack_speed,
            shown.attack_point,
            shown.attack_backswing,
        )
    }

    pub fn creep_tier_shown(&self, entity: Entity) -> Option<CreepTier> {
        if !kind_def(*self.kind.get(entity)?).lane_creep {
            return None;
        }
        let tier = self
            .creep_tier
            .get(entity)
            .copied()
            .unwrap_or(CreepTier::Normal);
        if let Some(def) = self.def.get(entity) {
            assert_eq!(
                tier,
                def.0.tier.unwrap_or(CreepTier::Normal),
                "creep spawn identity agrees with its definition"
            );
        }
        Some(tier)
    }

    /// What a unit's cooldowns and mana costs come to, told to its own side and full views.
    fn cast_rates_shown(&self, stats: &Stats) -> CastRates {
        CastRates {
            cooldown_bp: stats.cooldown_rate_bp,
            item_cooldown_bp: stats.cooldown_rate_bp,
            mana_cost_bp: stats.mana_cost_rate_bp,
        }
    }

    fn stat_panel_shown(&self, entity: Entity, stats: &Stats) -> Option<StatPanelView> {
        let def = self.def.get(entity)?.0;
        let base_mid = stats.panel_base_attack_damage + stats.panel_base_attack_spread / 2;
        let base_attributes = self.hero.get(entity).map(|_| {
            let level = self.level.get(entity).map_or(1, |l| l.0);
            let gain = def
                .per_level
                .attributes
                .over(i32::from(level.saturating_sub(1)));
            dotaoss_proto::Attributes {
                strength: def.attributes.strength + gain.strength,
                agility: def.attributes.agility + gain.agility,
                intelligence: def.attributes.intelligence + gain.intelligence,
            }
        });
        let spell_amp_bp = stats
            .spell_amp_pct
            .saturating_mul(100)
            .saturating_add(stats.spell_amp_bonus_bp)
            .saturating_sub(stats.spell_amp_debuff_bp);
        Some(StatPanelView {
            base_damage_min: stats.panel_base_attack_damage,
            base_damage_max: stats.panel_base_attack_damage + stats.panel_base_attack_spread,
            bonus_damage: stats.shown_attack_damage.saturating_sub(base_mid),
            base_armor: stats.base_armor,
            base_move_speed: Fixed::from_int(def.move_speed),
            base_attack_range: Fixed::from_int(def.attack_range),
            base_hp_regen: per_second_view(def.hp_regen),
            base_mana_regen: per_second_view(def.mana_regen),
            base_attributes,
            spell_amp_bp,
            slow_resist_bp: stats.slow_resist_bp,
        })
    }

    fn courier_view_shown(&self, entity: Entity) -> CourierView {
        use dotaoss_core::ShopGeometry as _;
        let phase = match self.errand.get(entity).copied().unwrap_or_default() {
            crate::game::Errand::ToOwner | crate::game::Errand::Whistled => CourierPhase::ToHero,
            crate::game::Errand::ToAlly(_) => CourierPhase::ToOtherHero,
            crate::game::Errand::ToStash
            | crate::game::Errand::PutBack
            | crate::game::Errand::GoingHome => CourierPhase::ToBase,
            crate::game::Errand::None => {
                let bound = self.hull.get(entity).map_or(Fixed::ZERO, |h| h.bound);
                let shop = self.shop_geometry();
                let at_secret = |pos: dotaoss_proto::Vec2| {
                    shop.secret_shop_corners()
                        .any(|corners| dotaoss_core::shop_zone_touches(corners, pos, bound))
                };
                let at_home = |pos: dotaoss_proto::Vec2| {
                    shop.home_shop_corners()
                        .any(|corners| dotaoss_core::shop_zone_touches(corners, pos, bound))
                        || self.team.get(entity).copied().is_some_and(|team| {
                            let fountain = dotaoss_core::fountain_pos(self.map, team);
                            pos.within(fountain, Fixed::from_int(shop.shop_range()) + bound)
                        })
                };
                let moving_to = match self.orders.get(entity).map(|orders| orders.current) {
                    Some(crate::game::UnitOrder::Move { pos }) => Some(pos),
                    _ => None,
                };
                if moving_to.is_some_and(at_secret) || self.pos(entity).is_some_and(at_secret) {
                    CourierPhase::ToSecretShop
                } else if self.pos(entity).is_some_and(at_home) && moving_to.is_none_or(at_home) {
                    CourierPhase::AtBase
                } else {
                    CourierPhase::Waiting
                }
            }
        };
        let owner = self.owner.get(entity).copied();
        let carries_for_others = self.inventory.get(entity).is_some_and(|bag| {
            bag.slots
                .iter()
                .flatten()
                .any(|stack| owner.is_some_and(|slot| stack.owner != slot))
        });
        let auto_deliver = self.abilities.get(entity).is_some_and(|book| {
            book.slots.iter().any(|slot| {
                slot.auto_cast
                    && dotaoss_core::courier_ability_role(slot.id)
                        == Some(dotaoss_core::CourierAbilityRole::AutoDeliver)
            })
        });
        CourierView {
            phase,
            auto_deliver,
            carries_for_others,
        }
    }

    /// Visible host that an attached summon (Weaver Swarm beetle, Grimstroke Phantom) is latched onto.
    fn attached_host_of(&self, unit: Entity) -> Option<Entity> {
        self.weaver
            .beetles
            .iter()
            .find_map(|beetle| {
                (beetle.summon == Some(unit))
                    .then_some(beetle.host)
                    .flatten()
            })
            .or_else(|| {
                self.grimstroke.phantoms.iter().find_map(|phantom| {
                    (phantom.phantom == unit
                        && phantom.phase == crate::game::systems::grimstroke::PhantomPhase::Latched)
                        .then_some(phantom.target)
                })
            })
    }

    /// Publicly visible appearance variant within the unit's template (Dragon Knight Elder Dragon
    /// Form tier, Tiny Grow rank).
    fn unit_look(&self, entity: Entity) -> u8 {
        if self.has_elder_dragon_form(entity) {
            return u8::try_from(self.elder_dragon_form_level(entity).saturating_add(1))
                .unwrap_or(u8::MAX);
        }
        self.tiny_grow_level(entity)
    }

    /// Single source of truth for the faction model a unit wears (handles Demo lane creeps and
    /// Infested enemy lane creeps alike).
    fn model_side(&self, entity: Entity, kind: UnitKind, view_team: Team) -> Team {
        if kind_def(kind).lane_creep
            && self.infest_host_original_team(entity) == Some(view_team.enemy())
        {
            return view_team.enemy();
        }
        self.model_team.get(entity).copied().unwrap_or(view_team)
    }

    /// Flagbearer Inspiration Aura that a real allied melee lane creep standing at `pos` would
    /// receive on this tick.
    fn mischief_flagbearer_aura(
        &self,
        viewer: Option<Team>,
        team: Team,
        pos: dotaoss_proto::Vec2,
    ) -> Option<dotaoss_core::visibility::MischiefFlagbearerAura> {
        let creep_bound = Fixed::from_int(rules::MELEE_CREEP_BOUND);
        let magic_resist_pct =
            dotaoss_core::flagbearer_aura_magic_resist_pct(self.project_match_clock().game);
        let mut chosen: Option<dotaoss_core::visibility::MischiefFlagbearerAura> = None;
        for carrier in self.entities.iter() {
            if self.kind.get(carrier) != Some(&UnitKind::CreepFlagbearer)
                || self.team.get(carrier) != Some(&team)
                || !self.can_emit_aura(carrier)
            {
                continue;
            }
            let reach = self.resolve_radius(
                carrier,
                crate::game::Radius::aoe(rules::FLAGBEARER_AURA_RADIUS),
            );
            if !self
                .pos(carrier)
                .is_some_and(|from| from.within(pos, reach + creep_bound))
            {
                continue;
            }
            let broken = self
                .modifiers
                .get(carrier)
                .is_some_and(crate::game::has_break);
            let candidate = dotaoss_core::visibility::MischiefFlagbearerAura {
                caster: self.carried(viewer, carrier).then(|| wire_id(carrier)),
                broken,
                magic_resist_pct,
            };
            // Match `tick_auras` + `Modifiers::outranks`: an unbroken carrier outranks a broken
            // one, and among equal-rank carriers in entity order the later carrier replaces the
            // earlier one.
            if !broken || chosen.is_none_or(|prev| prev.broken) {
                chosen = Some(candidate);
            }
        }
        chosen
    }

    /// One unit, or nothing when the entity is not one.
    fn project_unit(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        previous: Option<&mut UnitView>,
        scratch: &mut ProjectScratch,
        observe_castability: bool,
    ) -> Option<(UnitView, WorkshopCastability)> {
        if self.loot.get(entity).is_some() {
            return None;
        }
        let stats = self.stats.get(entity)?;
        let world_transform = self.transform.get(entity);
        let transform = world_transform
            .copied()
            .or_else(|| self.substitute_sheet_transform(entity))?;
        let kind = *self.kind.get(entity)?;
        if self.mischief_disguises(viewer, entity) {
            if self.mischief_hides_unit(viewer, entity) {
                return None;
            }
            let team = self.team.get(entity).copied().unwrap_or(Team::Neutral);
            let form = self.mischief_creep_form(entity).unwrap_or_else(|| {
                let upgrades = dotaoss_core::lane_creep_upgrade_steps(
                    self.project_match_clock().game,
                    Some(self.schedule().into()),
                );
                dotaoss_core::visibility::MischiefCreepForm {
                    tier: CreepTier::Normal,
                    upgrades,
                }
            });
            let flagbearer_aura = self.mischief_flagbearer_aura(viewer, team, transform.pos);
            return Some((
                dotaoss_core::visibility::mischief_creep_disguise(
                    wire_id(entity),
                    transform.pos,
                    transform.facing,
                    team,
                    form,
                    self.walk_unfinished(entity),
                    flagbearer_aura,
                ),
                WorkshopCastability::default(),
            ));
        }
        let mut buffers = previous.map_or_else(
            || scratch.units.pop().unwrap_or_default(),
            UnitBuffers::take,
        );
        let deny_buf = core::mem::take(&mut buffers.deny_issuers);
        let mut view = self.project_body(entity, stats, &transform, kind);
        buffers.put_into(&mut view);
        view.host = self
            .attached_host_of(entity)
            .or_else(|| {
                viewer
                    .is_none_or(|side| side == view.team)
                    .then(|| self.control_host_of(entity))
                    .flatten()
            })
            .filter(|&host| self.carried(viewer, host))
            .map(wire_id);
        view.summoned_by = self.summoned_by.get(entity).copied();
        let def = self.def.get(entity);
        let model_side = self.model_side(entity, kind, view.team);
        view.template = self
            .morphed_hero(entity)
            .or_else(|| self.illusion.get(entity).and_then(|ill| ill.snapshot_hero))
            .and_then(dotaoss_core::hero_def)
            .and_then(|hero| dotaoss_proto::UnitTemplateId::of_key(hero.key))
            .or_else(|| def.and_then(|def| def.template(self.map, model_side, transform.pos)));
        view.set_vision_radius(Some(world_transform.map_or(Fixed::ZERO, |_| {
            dotaoss_core::pit_vision(
                stats.vision,
                stats.pit_blind,
                transform.pos,
                self.map.boss_zones,
            )
        })));
        if world_transform.is_none() {
            view.set_true_sight_radius(Some(Fixed::ZERO));
        }
        view.owner = self
            .owner
            .get(entity)
            .copied()
            .filter(|_| !self.is_reflection(entity));
        if def.is_some_and(|def| def.0.hit_count.is_some()) {
            view.hit_health = Some(
                self.health
                    .get(entity)
                    .map_or(Fixed::ZERO, |health| health.hp.max(Fixed::ZERO)),
            );
        }
        let own_side = viewer.is_none() || self.own_to(viewer, entity);
        view.set_controllable_by(
            own_side
                .then(|| {
                    if world_transform.is_none() {
                        Some(0)
                    } else {
                        self.project_control_mask(entity, &view, viewer)
                    }
                })
                .flatten(),
        );
        let castability = self.project_equipment(
            entity,
            own_side,
            &mut view,
            &mut scratch.ability_slots,
            observe_castability,
        );
        view.seen_by = self.seen_by_sides(viewer, entity, true);
        let private_stun = self.modifiers.get(entity).and_then(|modifiers| {
            modifiers
                .active()
                .find(|held| dotaoss_core::disclosure::wearer_only_stun(held.effect_id()))
        });
        let states = self.unit_states(entity);
        let wearer_only = private_stun.is_some()
            && states.contains(dotaoss_core::State::STUNNED)
            && !self
                .public_unit_states(entity)
                .contains(dotaoss_core::State::STUNNED);
        let shown = if wearer_only {
            states.without(dotaoss_core::State::STUNNED)
        } else {
            states
        };
        let statuses = self.statuses_of(entity, stats, shown);
        view.statuses.bits =
            dotaoss_core::disclosure::wearer_statuses(statuses, own_side, wearer_only);
        if own_side {
            let is_courier = view.kind == UnitKind::Courier;
            let own = view.own_mut();
            own.rates = self.cast_rates_shown(stats);
            own.panel = self.stat_panel_shown(entity, stats);
            own.courier = is_courier.then(|| self.courier_view_shown(entity));
        }
        self.effects_on(viewer, entity, &mut view.effects);
        self.project_barriers(viewer, entity, &view.effects, &mut view.barriers);
        view.is_illusion = dotaoss_core::disclosure::shown_illusion(&view.effects);
        if !own_side && self.wears_illusion(entity) {
            dotaoss_core::disclosure::redact_illusion_timer(&mut view.effects);
        }
        // The fogless recording carries the cause only when redacting the stun
        // would not remove a separate, visible disable.
        if viewer.is_none()
            && wearer_only
            && let Some(held) = private_stun
        {
            let id = held.effect_id();
            let occ = view.effects.iter().filter(|e| e.id == id).count() as u32;
            let raw_key = ((u32::from(id.0) + 1) << 16) | occ;
            view.effects.push(self.project_effect(
                viewer,
                held,
                id,
                raw_key,
                self.is_debuff_immune(entity),
            ));
        }
        self.project_activity(entity, own_side, &mut view);
        view.objective_ready = self.project_objective_ready(entity);
        view.set_deny(self.project_deny_eligibility(entity, own_side, deny_buf, scratch));
        Some((view, castability))
    }

    fn project_barriers(
        &self,
        viewer: Option<Team>,
        entity: Entity,
        effects: &[dotaoss_proto::EffectView],
        barriers: &mut Vec<dotaoss_proto::BarrierView>,
    ) {
        barriers.clear();
        for barrier in self.modifiers.barriers(entity) {
            let shown = match barrier.effect {
                Some(id) => effects.iter().any(|held| held.id == id),
                None => viewer.is_none() || self.own_to(viewer, entity),
            };
            if shown && barriers.len() < dotaoss_proto::limits::MAX_BARRIERS_PER_UNIT {
                barriers.push(barrier);
            }
        }
        assert!(barriers.len() <= dotaoss_proto::limits::MAX_BARRIERS_PER_UNIT);
    }

    fn project_objective_ready(&self, entity: Entity) -> Option<dotaoss_proto::ObjectiveReadiness> {
        let kind = *self.kind.get(entity)?;
        match kind {
            UnitKind::Shrine => {
                let ready = self.wears(entity, ModifierKind::ShrineReady);
                Some(dotaoss_proto::ObjectiveReadiness {
                    radiant: ready,
                    dire: ready,
                })
            }
            UnitKind::Outpost => {
                let open = self.clock()
                    >= self.schedule().horn + dotaoss_core::OBJECTIVES_OPEN_AFTER_HORN
                    && self.outpost.get(entity).is_some()
                    && !self.wears(entity, ModifierKind::CaptureGuard);
                let owner = self.team.get(entity).copied();
                let capturing = self.capture.get(entity).map(|held| held.team);
                let ready_for = |side: Team| {
                    open && owner != Some(side) && capturing.is_none_or(|held| held == side)
                };
                Some(dotaoss_proto::ObjectiveReadiness {
                    radiant: ready_for(Team::Radiant),
                    dire: ready_for(Team::Dire),
                })
            }
            UnitKind::Watcher => {
                let open = self.clock()
                    >= self.schedule().horn + dotaoss_core::OBJECTIVES_OPEN_AFTER_HORN
                    && !self.wears(entity, ModifierKind::LampOff);
                let lit = self.lit_for(entity);
                Some(dotaoss_proto::ObjectiveReadiness {
                    radiant: open && lit != Some(Team::Radiant),
                    dire: open && lit != Some(Team::Dire),
                })
            }
            UnitKind::TwinGate => {
                if let Some(pair) = self.fiends_gate_at(entity) {
                    let ready = self.alive(pair.endpoints[0]) && self.alive(pair.endpoints[1]);
                    Some(dotaoss_proto::ObjectiveReadiness {
                        radiant: ready && pair.team == Team::Radiant,
                        dire: ready && pair.team == Team::Dire,
                    })
                } else {
                    let ready = self
                        .gate
                        .get(entity)
                        .is_some_and(|gate| self.alive(gate.partner));
                    Some(dotaoss_proto::ObjectiveReadiness {
                        radiant: ready,
                        dire: ready,
                    })
                }
            }
            _ => None,
        }
    }

    /// Precomputes per-team deny-issuer candidate lists and fast-path flags once per
    /// `project_entities` pass so [`Self::project_deny_eligibility`] avoids scanning all
    /// entities on every lane creep and structure.
    pub fn prepare_deny_scan(&self, viewer: Option<Team>, scan: &mut DenyScan) {
        scan.clear();
        let track_radiant = viewer.is_none_or(|v| v == Team::Radiant);
        let track_dire = viewer.is_none_or(|v| v == Team::Dire);
        if !track_radiant && !track_dire {
            return;
        }
        let check_little_friends = !self.enchantress.little_friends.is_empty();
        for entity in self.entities.iter() {
            if !self.alive(entity) {
                continue;
            }
            let Some(&team) = self.team.get(entity) else {
                continue;
            };
            let side = match team {
                Team::Radiant if track_radiant => 0,
                Team::Dire if track_dire => 1,
                _ => continue,
            };
            if self.blocked_from_attacking_structures(entity) {
                scan.structure_restricted[side].push(entity);
            }
            if self.snapshot_revealed(entity)
                && self.kind.get(entity) != Some(&UnitKind::Courier)
                && (self.owner.get(entity).is_some()
                    || (self.cheats && self.demo_shared.contains(entity)))
            {
                scan.issuers[side].push(entity);
                if !scan.has_special_creep_denier[side]
                    && (self.feast_creep_deny_percent(entity).is_some()
                        || (check_little_friends && self.little_friend(entity).is_some()))
                {
                    scan.has_special_creep_denier[side] = true;
                }
            }
        }
    }

    fn project_deny_eligibility(
        &self,
        entity: Entity,
        own_side: bool,
        mut issuers: Vec<dotaoss_proto::EntityId>,
        scratch: &mut ProjectScratch,
    ) -> Option<dotaoss_proto::DenyEligibility> {
        let verdict = self.compute_deny_eligibility(entity, own_side, &mut issuers, scratch);
        if !matches!(verdict, Some(dotaoss_proto::DenyEligibility::Only(_)))
            && issuers.capacity() > 0
            && scratch.spare_deny_issuers.len() < dotaoss_proto::limits::MAX_VIEW_UNITS
            && recyclable_buffer(&issuers, dotaoss_proto::limits::MAX_DENY_ISSUERS)
        {
            scratch.spare_deny_issuers.push(issuers);
        }
        verdict
    }

    fn compute_deny_eligibility(
        &self,
        entity: Entity,
        own_side: bool,
        issuers: &mut Vec<dotaoss_proto::EntityId>,
        scratch: &mut ProjectScratch,
    ) -> Option<dotaoss_proto::DenyEligibility> {
        if !own_side || !self.alive(entity) {
            return None;
        }
        let side = match *self.team.get(entity)? {
            Team::Radiant => 0,
            Team::Dire => 1,
            _ => return None,
        };
        if self.is_escape_boxed(entity)
            || self.is_untargetable(entity)
            || self
                .stats
                .get(entity)
                .is_some_and(|s| s.out_of_world || s.invulnerable)
        {
            return None;
        }
        let kind = *self.kind.get(entity)?;
        let base_deniable = self.deniable(entity);
        let attack_immune = self.attack_immune(entity);
        let structure = self.structure(entity);
        if base_deniable
            && !attack_immune
            && !(structure
                && scratch.deny_scan.structure_restricted[side]
                    .iter()
                    .any(|&ally| ally != entity))
        {
            return Some(dotaoss_proto::DenyEligibility::AnyAlly);
        }
        let special_base = base_deniable && (attack_immune || structure);
        let lane_creep_special =
            kind_def(kind).lane_creep && scratch.deny_scan.has_special_creep_denier[side];
        if !(special_base || lane_creep_special || self.is_power_cog(entity)) {
            return None;
        }
        if issuers.capacity() == 0
            && let Some(spare) = scratch.spare_deny_issuers.pop()
        {
            *issuers = spare;
        }
        issuers.clear();
        for &issuer in &scratch.deny_scan.issuers[side] {
            if issuer != entity && self.may_attack_on_order(issuer, entity) {
                issuers.push(wire_id(issuer));
            }
        }
        if issuers.is_empty() {
            return None;
        }
        issuers.sort_unstable();
        issuers.truncate(dotaoss_proto::limits::MAX_DENY_ISSUERS);
        Some(dotaoss_proto::DenyEligibility::Only(core::mem::take(
            issuers,
        )))
    }

    fn project_activity(&self, entity: Entity, own_side: bool, view: &mut UnitView) {
        view.forced = self.forced_view(entity);
        view.action = self.unit_action_view(entity);
        if let Some(stats) = self.stats.get(entity) {
            let base_move_speed = self.def.get(entity).map_or(0, |d| d.0.move_speed);
            let min_as = Fixed::from_int(rules::MIN_ATTACK_SPEED);
            let max_as = Fixed::from_int(rules::MAX_ATTACK_SPEED);
            view.activity = dotaoss_core::derive_activity(dotaoss_core::ActivityFacts {
                move_speed: view.move_speed,
                base_move_speed,
                moving: self.walk_unfinished(entity),
                hasted: stats.hasted,
                flies: stats.flies,
                move_speed_modifiers: dotaoss_core::move_speed_activity_modifiers(
                    view.hero, view.kind,
                ),
                action_phase: view.action.map(|action| action.phase),
                attack_speed: stats.attack_speed.clamp(min_as, max_as),
                cast_speed_pct: stats.cast_speed_pct,
                cast_time_reduction_pct: stats.cast_time_reduction_pct,
            });
            if let Some(rate_bp) = self.cast_activity_rate_bp(entity) {
                view.activity.rate_bp = rate_bp;
            }
        }
        if !own_side {
            dotaoss_core::redact_enemy_cast(view);
        }
        view.set_active_item(
            self.action
                .get(entity)
                .and_then(|action| match action.state {
                    ActionState::UseItem {
                        slot,
                        phase: ActionPhase::Before { .. } | ActionPhase::During { .. },
                        ..
                    } => Some(slot),
                    _ => None,
                }),
        );
        view.gathering = self.zone.get(entity).and_then(|zone| {
            Some(dotaoss_proto::GatheringView {
                side: zone.side?,
                progress: Ticks::new(zone.progress),
                ticks: Ticks::new(zone.ticks),
            })
        });
        if let Some(queue) = view.queue_mut() {
            queue.clear();
        }
        if own_side && let Some(queue) = self.queue.get(entity) {
            view.open_queue_mut()
                .extend(queue.iter().filter_map(|queued| {
                    self.map_resolved_ability_order(entity, queued.order, false)
                        .and_then(crate::game::ResolvedOrder::try_into_hud)
                }));
        }
    }

    fn project_body(
        &self,
        entity: Entity,
        stats: &Stats,
        transform: &crate::game::Transform,
        kind: UnitKind,
    ) -> UnitView {
        let hp = self
            .health
            .get(entity)
            .map_or(Fixed::ZERO, |health| health.hp);
        let mana = self.mana.get(entity).map_or(Fixed::ZERO, |mana| mana.mana);
        let hull = self.hull.get(entity);
        let attack_point = self.vendetta_attack_point(entity, stats.attack_point);
        UnitView {
            id: wire_id(entity),
            kind: self.project_unit_kind(entity, kind),
            team: self.team.get(entity).copied().unwrap_or(Team::Neutral),
            pos: transform.pos,
            facing: transform.facing,
            hp: shown(hp),
            max_hp: stats.max_hp.to_int(),
            mana: shown(mana),
            max_mana: stats.max_mana.to_int(),
            move_speed: self.channel_move_speed(entity, stats.shown_move_speed()),
            attack_damage: stats.shown_attack_damage,
            attack_damage_min: stats.damage,
            attack_damage_max: stats.damage + stats.damage_spread,
            hp_regen: per_second_view(stats.hp_regen),
            mana_regen: per_second_view(stats.mana_regen),
            attack_range: stats.attack_range,
            attack_time: GameSpan::from_millis(dotaoss_core::attack_duration(
                stats.attack_time,
                stats.attack_speed,
            )),
            attack_point: GameSpan::from_millis(dotaoss_core::attack_duration(
                attack_point,
                stats.attack_speed,
            )),
            attack_speed: stats.attack_speed,
            armor: stats.armor,
            magic_resist: stats.magic_resist.shown(),
            status_resist: Fixed::from_ratio(stats.status_resist_bp, rules::NOMINAL_BP),
            evasion: stats.evasion.fraction(),
            hit_health: None,
            collision: hull.map_or(Fixed::ZERO, |h| h.collision),
            bound: hull.map_or(Fixed::ZERO, |h| h.bound),
            vision_grant: stats.vision_grant,
            statuses: StatusFlags::default(),
            attributes: stats.attributes,
            primary: stats.primary,
            hero: self.hero.get(entity).copied(),
            owner: None,
            level: 0,
            lit_for: self.lit_for(entity),
            creep_tier: self.creep_tier_shown(entity),
            neutral_creep: self.neutral.get(entity).map(|kind| kind.id()),
            seen_by: None,
            gathering: None,
            forced: None,
            action: None,
            town_portal: None,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            is_illusion: false,
            barriers: Vec::new(),
            activity: dotaoss_proto::ActivityView::default(),
            objective_ready: None,
            neutral: None,
            host: None,
            look: self.unit_look(entity),
            upgrades: self.illusion.get(entity).map_or_else(
                || UnitUpgrades {
                    scepter: self.has_scepter(entity),
                    shard: self.has_shard(entity),
                },
                |illusion| UnitUpgrades {
                    scepter: illusion.snapshot_scepter,
                    shard: illusion.snapshot_shard,
                },
            ),
            template: None,
            summoned_by: None,
            own: Some(OwnUnitView {
                vision_radius: Fixed::ZERO,
                true_sight_radius: stats.true_sight,
                ..Default::default()
            }),
        }
    }

    pub fn project_unit_kind(&self, entity: Entity, kind: UnitKind) -> UnitKind {
        let Some(definition) = self.def.get(entity).map(|held| held.0) else {
            return kind;
        };
        match kind {
            UnitKind::Ward if *definition == dotaoss_core::SENTRY_WARD => UnitKind::WardSentry,
            UnitKind::Ward if *definition != dotaoss_core::OBSERVER_WARD => UnitKind::WardCombat,
            UnitKind::CreepNeutral if self.neutral.get(entity).is_none() => {
                if definition.is_creep_hero() {
                    UnitKind::CreepHero
                } else {
                    UnitKind::Summon
                }
            }
            _ => kind,
        }
    }

    pub fn is_player_uncontrollable(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|held| dotaoss_core::is_uncontrollable_summon(held.0))
    }

    /// Which seats drive a unit, as far as the viewer is told: those of the unit's side, and those
    /// of the viewer's own when the unit is one they drive from the other side.
    fn project_control_mask(
        &self,
        entity: Entity,
        view: &UnitView,
        viewer: Option<Team>,
    ) -> Option<u16> {
        if self.is_player_uncontrollable(entity) {
            return Some(0);
        }
        if self.cheats && self.demo_shared.contains(entity) {
            return Some(
                self.seats
                    .iter()
                    .filter(|seat| !seat.created && !seat.abandoned)
                    .fold(0, |mask, seat| mask | (1u16 << seat.slot.index())),
            );
        }
        let owner = view.owner?;
        let owner_seat = self.seat(owner)?;
        if !owner_seat.abandoned && !self.shared_by_cheat(owner_seat) {
            return None;
        }
        let mask = self
            .seats
            .iter()
            .filter(|seat| {
                (seat.team == view.team || viewer == Some(seat.team))
                    && self.controlled_seat(seat.slot, wire_id(entity)).is_some()
            })
            .fold(0u16, |mask, seat| mask | (1u16 << seat.slot.index()));
        let mask = if owner_seat.abandoned {
            mask
        } else {
            mask | (1u16 << owner.index())
        };
        (mask != 1u16 << owner.index()).then_some(mask)
    }

    /// The visible body's active action stage, with no duration, remaining time, or target.
    fn unit_action_view(&self, entity: Entity) -> Option<UnitActionView> {
        let now = Tick::new(self.tick);
        let now_beats = Beat::at(now).get();
        if let Some(held) = self.modifiers.get(entity).and_then(|mods| {
            mods.active()
                .find(|m| matches!(m.kind, ModifierKind::DelayedSpell { .. }))
        }) && let ModifierKind::DelayedSpell { ability, .. } = held.kind
        {
            let total = held.ticks_total.unwrap_or(0);
            let left = held.ticks_left.unwrap_or(0);
            let elapsed = total.saturating_sub(left);
            let began = Tick::new(self.tick.saturating_sub(elapsed));
            return Some(UnitActionView {
                began,
                phase: WireActionPhase::CastPoint,
                phase_zero: Beat::at(began),
                inflictor: Some(Inflictor::Ability(ability.id())),
            });
        }
        let began = Tick::new(self.action_began.get(entity).map_or(self.tick, |s| s.began));
        match self.action.get(entity)?.state {
            ActionState::Ready => None,
            ActionState::Attack { phase, .. } => {
                let stats = self.stats.get(entity)?;
                let (phase_kind, progress) = match phase {
                    ActionPhase::Before { progress } => (WireActionPhase::AttackWindup, progress),
                    ActionPhase::During { progress } | ActionPhase::After { progress } => {
                        (WireActionPhase::AttackBackswing, progress)
                    }
                };
                let gain = u64::from(dotaoss_core::attack_gain(stats.attack_speed).max(1));
                let elapsed_clock = u64::from(progress).saturating_mul(Beat::PER_TICK) / gain;
                Some(UnitActionView {
                    began,
                    phase: phase_kind,
                    phase_zero: Beat::new(now_beats.saturating_sub(elapsed_clock)),
                    inflictor: None,
                })
            }
            ActionState::CastAbility { slot, phase, .. } => {
                let ability = self.ability_in(entity, slot);
                let (phase_kind, progress) = match phase {
                    ActionPhase::Before { progress } => (WireActionPhase::CastPoint, progress),
                    ActionPhase::During { progress } => (WireActionPhase::Channel, progress),
                    ActionPhase::After { progress } => (WireActionPhase::CastBackswing, progress),
                };
                let gain = if phase_kind == WireActionPhase::CastPoint
                    && matches!(
                        ability,
                        AbilityId::GLAIVES_OF_WISDOM | AbilityId::ARCANE_ORB
                    ) {
                    self.stats.get(entity).map_or(Beat::PER_TICK, |stats| {
                        u64::from(dotaoss_core::attack_gain(stats.attack_speed).max(1))
                    })
                } else {
                    Beat::PER_TICK
                };
                let elapsed_clock = u64::from(progress).saturating_mul(Beat::PER_TICK) / gain;
                Some(UnitActionView {
                    began,
                    phase: phase_kind,
                    phase_zero: Beat::new(now_beats.saturating_sub(elapsed_clock)),
                    inflictor: Some(Inflictor::Ability(ability)),
                })
            }
            ActionState::UseItem { slot, phase, .. } => {
                let item = self
                    .item_def_in(entity, usize::from(slot.index()))
                    .map(|def| def.id);
                let (phase_kind, progress) = match phase {
                    ActionPhase::Before { progress } => (WireActionPhase::CastPoint, progress),
                    ActionPhase::During { progress } => (WireActionPhase::Channel, progress),
                    ActionPhase::After { progress } => (WireActionPhase::CastBackswing, progress),
                };
                let elapsed_clock = u64::from(progress);
                Some(UnitActionView {
                    began,
                    phase: phase_kind,
                    phase_zero: Beat::new(now_beats.saturating_sub(elapsed_clock)),
                    inflictor: item.map(Inflictor::Item),
                })
            }
        }
    }

    /// The [`StatusFlags`] bits of a unit in `states` ([`World::unit_states`]): the controls and
    /// immunities its effects hold it in; what its stat block keeps of the states that change how it is
    /// seen, hit and moved, which shims of hero kinds still set there too; whether its modifiers slow it or
    /// hurt it over time; and whether it channels or casts.
    fn statuses_of(
        &self,
        entity: Entity,
        stats: &crate::game::Stats,
        states: dotaoss_core::State,
    ) -> u32 {
        use dotaoss_core::State;
        let held = states
            .without(
                State::ETHEREAL
                    .union(State::PHASED)
                    .union(State::INVULNERABLE)
                    .union(State::INVISIBLE)
                    .union(State::OUT_OF_GAME)
                    .union(State::HIDDEN_BODY)
                    .union(State::TRUESIGHT_IMMUNE)
                    .union(State::FLYING_MOVEMENT)
                    .union(State::FLYING_VISION),
            )
            .status_flags()
            .bits;
        let immune = self.is_debuff_immune(entity);
        let worn = self
            .modifiers
            .get(entity)
            .into_iter()
            .flat_map(|on_it| on_it.working(immune))
            .fold(0, |bits, held| bits | held.kind.wears_down());
        let mut bits = held | worn;
        // A forced motion's own states (phased, and a stun only where the motion is pinned to stun),
        // plus any cast-point windup states declared on the ability.
        bits |= self
            .motion_states(entity)
            .union(self.cast_windup_states(entity))
            .status_flags()
            .bits;
        // The hero others stand in for, as the Brewlings do in Primal Split: its own body is concealed
        // and held in a stun.
        let replaced = self.specialist_substituted(entity);
        // Concealment and invisibility both hide a unit from sight. Only invisibility sets the bit.
        let concealed = replaced || states.contains(State::CONCEALED);
        let invisible = stats.hides && (!concealed || states.contains(State::INVISIBLE));
        for (set, flag) in [
            (invisible, StatusFlags::INVISIBLE),
            (replaced, StatusFlags::STUNNED),
            (stats.invulnerable, StatusFlags::INVULNERABLE),
            (stats.song_sleep_only, StatusFlags::SONG_SLEEP_ONLY),
            (stats.spell_immune, StatusFlags::MAGIC_IMMUNE),
            (self.is_channelling(entity), StatusFlags::CHANNELLING),
            (
                self.hides_health_bar(entity, stats),
                StatusFlags::NO_HEALTH_BAR,
            ),
            (self.disarmed(entity), StatusFlags::DISARMED),
            (stats.ethereal, StatusFlags::ETHEREAL),
            (stats.phased, StatusFlags::PHASED),
            (
                stats.flies || stats.unobstructed_movement,
                StatusFlags::FLYING_MOVEMENT,
            ),
            (stats.flying_vision, StatusFlags::FLYING_VISION),
            (self.is_untargetable(entity), StatusFlags::UNTARGETABLE),
            (stats.out_of_world, StatusFlags::OUT_OF_GAME),
            (stats.true_sight_immune, StatusFlags::TRUESIGHT_IMMUNE),
            (stats.hidden_body, StatusFlags::HIDDEN_BODY),
        ] {
            if set {
                bits |= flag;
            }
        }
        bits
    }
}

/// Per-projection precomputed deny-issuer candidates and fast-path flags.
#[derive(Clone, Default)]
pub struct DenyScan {
    issuers: [Vec<Entity>; 2],
    structure_restricted: [Vec<Entity>; 2],
    has_special_creep_denier: [bool; 2],
}

impl DenyScan {
    fn clear(&mut self) {
        self.issuers[0].clear();
        self.issuers[1].clear();
        self.structure_restricted[0].clear();
        self.structure_restricted[1].clear();
        self.has_special_creep_denier = [false; 2];
    }
}

/// Takes off a unit what only its own side is told: whether a skill point
/// could go into an ability, its ability cooldowns, which items are marked
/// for sale, how long its items wait, and (for opposing-side units) its
/// exact cast-point ability and countdown.
fn keep_to_its_side(unit: &mut UnitView) {
    let look = unit.look;
    unit.scrub_enemy_fields(|ability| {
        dotaoss_core::redact_enemy_ability_for_look(ability, look);
    });
}
