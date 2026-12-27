//! Arena constructors, geometry, assertions, combat orchestration, creep/illusion spawning,
//! dispel/break helpers, attack sampling, and PRD checks on [`TestServer`].

use std::time::Duration;

use dotaoss_core::Odds;
use dotaoss_proto::{
    Angle, Cheat, ControlKind, CreepTier, DamageKind, DemoUnit, EffectId, EntityId, EventKind,
    Fixed, HeroId, Inflictor, ItemId, MAX_CHEAT_HIT_DAMAGE, ModifierSpec, RuneKind, Target, Team,
    UnitKind, Vec2,
};

use crate::{
    ARENA_WEST, Checkpoint, DurationExt, IntoActor, IntoItem, IntoTarget, Seat, SeatHandle,
    TestServer, UnitHandle,
};

// --- Geometry, Assertions & PRD ---

#[must_use]
pub fn east(origin: Vec2, dx: i32) -> Vec2 {
    origin + Vec2::from_ints(dx, 0)
}

#[must_use]
pub fn offset(origin: Vec2, dx: i32, dy: i32) -> Vec2 {
    origin + Vec2::from_ints(dx, dy)
}

#[must_use]
pub const fn arena_east(dx: i32) -> Vec2 {
    Vec2::from_ints(ARENA_WEST.x.to_int() + dx, ARENA_WEST.y.to_int())
}

#[must_use]
pub const fn arena_offset(dx: i32, dy: i32) -> Vec2 {
    Vec2::from_ints(ARENA_WEST.x.to_int() + dx, ARENA_WEST.y.to_int() + dy)
}

#[must_use]
#[allow(
    clippy::float_arithmetic,
    reason = "test-only Euclidean distance measurement"
)]
pub fn dist(a: Vec2, b: Vec2) -> f64 {
    let scale = f64::from(1u32 << Fixed::FRAC_BITS);
    let dx = (i64::from(a.x.raw) - i64::from(b.x.raw)) as f64 / scale;
    let dy = (i64::from(a.y.raw) - i64::from(b.y.raw)) as f64 / scale;
    dx.hypot(dy)
}

#[must_use]
pub fn dist_units(a: Vec2, b: Vec2) -> i64 {
    dotaoss_core::isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS
}

#[must_use]
#[allow(clippy::float_arithmetic, reason = "test-only angular gap measurement")]
pub fn facing_gap_deg(from: Vec2, facing: Angle, toward: Vec2) -> f64 {
    let diff = facing
        .brads
        .wrapping_sub(dotaoss_core::facing_towards(from, toward).brads);
    f64::from(diff.min(diff.wrapping_neg())) * 360.0 / 65_536.0
}

/// Observable black-box outcome of a single auto-attack recorded from wire events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttackOutcome {
    pub hit: bool,
    pub damage: i32,
    pub critical: bool,
    /// What was dealt with the swing under the name of an ability or an item.
    pub procs: Vec<(Inflictor, i32)>,
    /// The magical damage each pierce added: the attack's own, told without an inflictor.
    pub pierces: Vec<i32>,
}

/// Asserts that `outcomes` satisfies Dota 7.42a's PRD streak cap and empirical rate window.
#[track_caller]
pub fn assert_dota_prd_runs(outcomes: &[bool], p_pct: u8, label: &str) {
    assert!(
        !outcomes.is_empty(),
        "{label}: PRD sample must not be empty"
    );
    let step = Odds::percent(p_pct).prd_step();
    assert!(step > 0, "{label}: PRD step must be positive for {p_pct}%");
    let max_misses = ((1u64 << 32).div_ceil(step) as usize).saturating_sub(1);
    let (mut run, mut worst_run, mut hits) = (0usize, 0usize, 0usize);
    for &hit in outcomes {
        if hit {
            hits += 1;
            run = 0;
        } else {
            run += 1;
            worst_run = worst_run.max(run);
        }
    }
    assert!(
        worst_run <= max_misses,
        "{label}: observed {worst_run} consecutive misses, exceeding PRD cap {max_misses} for {p_pct}%"
    );
    if outcomes.len() >= 40 {
        crate::Interval::proc_count(outcomes.len(), p_pct).assert_contains(hits, label);
    }
}

impl TestServer {
    // --- Arena Constructors ---

    #[track_caller]
    #[must_use]
    pub fn arena_duel_at_with(
        kits: &'static dotaoss_sim::KitCalls,
        radiant: HeroId,
        dire: HeroId,
        dx: i32,
    ) -> (Self, [SeatHandle; 2]) {
        Self::arena([Seat::rad(radiant), Seat::dire(dire).east(dx)]).build_with(kits)
    }

    #[track_caller]
    #[must_use]
    pub fn arena_duel_facing_with(
        kits: &'static dotaoss_sim::KitCalls,
        radiant: HeroId,
        dire: HeroId,
        dx: i32,
    ) -> (Self, [SeatHandle; 2]) {
        Self::arena([Seat::rad(radiant), Seat::dire(dire).east(dx)])
            .facing_each_other()
            .build_with(kits)
    }

    #[track_caller]
    #[must_use]
    pub fn arena_duel_held_with(
        kits: &'static dotaoss_sim::KitCalls,
        radiant: HeroId,
        dire: HeroId,
        dx: i32,
    ) -> (Self, [SeatHandle; 2]) {
        Self::arena([Seat::rad(radiant).held(), Seat::dire(dire).east(dx).held()])
            .facing_each_other()
            .build_with(kits)
    }

    #[track_caller]
    #[must_use]
    pub fn arena_duel_fog_with(
        kits: &'static dotaoss_sim::KitCalls,
        radiant: HeroId,
        dire: HeroId,
        dx: i32,
    ) -> (Self, [SeatHandle; 2]) {
        Self::arena([Seat::rad(radiant), Seat::dire(dire).east(dx)])
            .with_fog()
            .with_spectator()
            .facing_each_other()
            .build_with(kits)
    }

    #[track_caller]
    #[must_use]
    pub fn arena_trio_with(
        kits: &'static dotaoss_sim::KitCalls,
        r0: HeroId,
        r1: HeroId,
        d0: HeroId,
    ) -> (Self, [SeatHandle; 3]) {
        Self::arena([
            Seat::rad(r0),
            Seat::rad(r1).offset(0, 200),
            Seat::dire(d0).east(250),
        ])
        .build_with(kits)
    }

    #[track_caller]
    #[must_use]
    pub fn arena_vs_two_with(
        kits: &'static dotaoss_sim::KitCalls,
        r0: HeroId,
        d0: HeroId,
        d1: HeroId,
    ) -> (Self, [SeatHandle; 3]) {
        Self::arena([
            Seat::rad(r0),
            Seat::dire(d0).east(250),
            Seat::dire(d1).offset(250, 200),
        ])
        .build_with(kits)
    }

    // --- Creep, Summon & Illusion Helpers ---

    /// Spawns a stationary `unit` on `team` directly at `at` via [`Cheat::SpawnUnit`].
    #[track_caller]
    pub fn spawn_unit(
        &mut self,
        controller: SeatHandle,
        team: Team,
        unit: DemoUnit,
        at: Vec2,
    ) -> UnitHandle {
        let before: Vec<EntityId> = self
            .raw_view(controller.index())
            .units
            .iter()
            .map(|u| u.id)
            .collect();
        let spec_before: Vec<EntityId> = self
            .spectator
            .as_ref()
            .and_then(|s| s.current())
            .map(|v| v.units.iter().map(|u| u.id).collect())
            .unwrap_or_default();
        self.hero(controller)
            .cheat(Cheat::SpawnUnit { unit, team, at });
        let handle = {
            let _g = self.suppress_recording();
            self.find_unit(controller, |u| !before.contains(&u.id))
                .or_else(|| {
                    self.spectator
                        .is_some()
                        .then(|| self.full_unit(controller, |u| !spec_before.contains(&u.id)))
                        .flatten()
                })
                .unwrap_or_else(|| {
                    panic!("dotaoss_testkit: spawned {unit:?} on {team:?} at {at:?} not visible")
                })
        };
        if !self.is_recording_suppressed()
            && let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            r.record_spawn_unit(self.current_tick(), handle.id(), team, unit, at);
        }
        handle
    }

    #[track_caller]
    pub fn spawn_demo_lane_creep(
        &mut self,
        controller: SeatHandle,
        team: Team,
        kind: UnitKind,
        tier: CreepTier,
        at: Vec2,
    ) -> UnitHandle {
        self.spawn_unit(
            controller,
            team,
            DemoUnit::LaneCreep {
                kind: dotaoss_proto::LaneCreepKind::new(kind).expect("lane creep kind"),
                tier,
            },
            at,
        )
    }

    #[track_caller]
    pub fn spawn_demo_melee_creep(
        &mut self,
        controller: SeatHandle,
        team: Team,
        at: Vec2,
    ) -> UnitHandle {
        self.spawn_demo_lane_creep(
            controller,
            team,
            UnitKind::CreepMelee,
            CreepTier::Normal,
            at,
        )
    }

    #[track_caller]
    pub fn spawn_wave_creeps_at(
        &mut self,
        seat: SeatHandle,
        enemy: bool,
        at: Vec2,
    ) -> Vec<UnitHandle> {
        let before: Vec<EntityId> = self
            .view_of(seat)
            .units()
            .filter(|u| matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged))
            .map(|u| u.id)
            .collect();
        self.create_creeps(seat, enemy, at);
        self.find_units(seat, |u| {
            matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
                && !before.contains(&u.id)
        })
    }

    #[track_caller]
    pub fn spawn_wave_creep_at(
        &mut self,
        controller: SeatHandle,
        enemy: bool,
        at: Vec2,
    ) -> UnitHandle {
        let spawned = self.spawn_wave_creeps_at(controller, enemy, at);
        let chosen = spawned
            .iter()
            .copied()
            .filter(|&h| self.unit_view(h).kind == UnitKind::CreepMelee)
            .min_by_key(|&h| self.unit_view(h).pos.distance_squared(at))
            .expect("dotaoss_testkit: spawned wave melee creep visible");
        for h in spawned {
            if h != chosen {
                self.hero(controller).destroy(h);
            }
        }
        chosen
    }

    #[track_caller]
    fn spawn_illusions_with(
        &mut self,
        seat: SeatHandle,
        timeout: Duration,
        desc: &str,
        trigger: impl FnOnce(&mut Self),
    ) -> Vec<UnitHandle> {
        let before: Vec<EntityId> = self
            .view(seat)
            .allied_illusions_of(seat.hero())
            .map(|u| u.id)
            .collect();
        trigger(self);
        self.wait_until(timeout, desc, |s| {
            s.try_view(seat).is_some_and(|h| {
                h.allied_illusions_of(seat.hero())
                    .any(|u| !before.contains(&u.id))
            })
        });
        let ids: Vec<EntityId> = self
            .view(seat)
            .allied_illusions_of(seat.hero())
            .filter(|u| !before.contains(&u.id))
            .map(|u| u.id)
            .collect();
        ids.into_iter()
            .map(|id| self.unit_handle(seat, id))
            .collect()
    }

    #[track_caller]
    pub fn spawn_manta_illusions(&mut self, seat: SeatHandle) -> Vec<UnitHandle> {
        self.spawn_illusions_with(seat, 1.s(), "Manta illusions spawn", |s| {
            s.ensure_ready_item(seat, ItemId::MANTA);
            s.hero(seat).use_item(ItemId::MANTA).until_cast();
        })
    }

    #[track_caller]
    pub fn spawn_rune_illusions(&mut self, seat: SeatHandle) -> Vec<UnitHandle> {
        self.spawn_illusions_with(seat, 3.s(), "Illusion rune picked up", |s| {
            s.hero(seat).demo_rune(RuneKind::Illusion);
            let rune_id = s
                .view_of(seat)
                .rune_of_kind(RuneKind::Illusion)
                .expect("DemoRune(Illusion) must spawn a visible Illusion rune")
                .id;
            s.hero(seat).take(Target::Unit(rune_id));
        })
    }

    #[must_use]
    pub fn summons_of(&self, owner: SeatHandle) -> Vec<UnitHandle> {
        let slot = self.player(owner).slot;
        self.find_units(owner, |u| {
            u.owner == Some(slot) && u.kind == UnitKind::Summon && u.hp > 0
        })
    }

    #[must_use]
    pub fn summons_on_team(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.find_units(viewer, |u| u.team == team && u.kind == UnitKind::Summon)
    }

    #[must_use]
    pub fn illusions_of(&self, owner: SeatHandle) -> Vec<UnitHandle> {
        let slot = self.player(owner).slot;
        let mut illusions = self.find_units(owner, |u| {
            u.owner == Some(slot) && u.is_illusion && u.hp > 0
        });
        illusions.sort_by_key(|u| u.id());
        // The export binds each illusion the test gets hold of by its order of creation.
        if !self.is_recording_suppressed()
            && let Some(rec) = &self.recorder
            && let Ok(mut r) = rec.try_borrow_mut()
        {
            for (ordinal, illusion) in illusions.iter().enumerate() {
                if let Ok(ordinal) = u8::try_from(ordinal) {
                    r.record_bind_illusion(
                        self.current_tick(),
                        owner.index(),
                        illusion.id(),
                        ordinal,
                    );
                }
            }
        }
        illusions
    }

    #[must_use]
    pub fn illusions_on_team(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.find_units(viewer, |u| u.team == team && u.is_illusion)
    }

    // --- Combat, Status, Dispel, Break, Damage & Kill Orchestration ---

    #[track_caller]
    pub fn hold_all(&mut self, seats: &[SeatHandle]) {
        for &s in seats {
            self.hero(s).hold();
        }
    }

    #[track_caller]
    pub fn disarm_all(&mut self, seats: &[SeatHandle], duration: Duration) {
        for &s in seats {
            self.hero(s).control(s, ControlKind::Disarm, duration);
        }
    }

    #[track_caller]
    pub fn hold_and_disarm_all(&mut self, seats: &[SeatHandle], duration: Duration) {
        self.hold_all(seats);
        self.disarm_all(seats, duration);
    }

    #[track_caller]
    pub fn set_status_resist(
        &mut self,
        target: SeatHandle,
        status_resist_bp: i32,
        duration: Duration,
    ) {
        self.hero(target).apply_modifier(
            target,
            ModifierSpec {
                status_resist: status_resist_bp,
                ..ModifierSpec::NOMINAL
            },
            duration,
        );
    }

    #[track_caller]
    pub fn set_hp(&mut self, target: impl IntoActor, target_hp: i32) {
        self.actor(target).set_vitals(
            Some(target_hp.clamp(1, dotaoss_proto::MAX_CHEAT_VITALS)),
            None,
        );
    }
    #[track_caller]
    pub fn set_unit_hp(&mut self, unit: UnitHandle, target_hp: i32) {
        self.set_hp(unit, target_hp);
    }
    #[track_caller]
    pub fn set_mana(&mut self, target: impl IntoActor, target_mana: i32) {
        self.actor(target).set_vitals(
            None,
            Some(target_mana.clamp(0, dotaoss_proto::MAX_CHEAT_VITALS)),
        );
    }

    fn can_take_hit(&self, target: impl IntoActor, check_wraith: bool) -> bool {
        self.try_actor_view(target).is_some_and(|v| {
            !v.is_invulnerable()
                && !v.is_out_of_game()
                && (!check_wraith || !v.has_effect(EffectId::WRAITH_DELAY))
        })
    }

    #[track_caller]
    pub fn deal_damage(
        &mut self,
        attacker: SeatHandle,
        target: impl IntoActor,
        mut amount: u32,
        kind: DamageKind,
    ) {
        while amount > 0 && self.can_take_hit(target, false) {
            let chunk = amount.min(1000);
            let tgt = target.resolve_target(self, attacker.index());
            self.hero(attacker).cheat(Cheat::Hit {
                target: tgt,
                amount: dotaoss_proto::CheatHitDamage::new(chunk).expect("chunk in 1..=1000"),
                kind,
                attributed: false,
            });
            amount -= chunk;
            if !self.can_take_hit(target, true) {
                break;
            }
        }
    }

    #[track_caller]
    pub fn deal_damage_unit(
        &mut self,
        attacker: SeatHandle,
        target: UnitHandle,
        amount: i32,
        kind: DamageKind,
    ) {
        if amount > 0 {
            self.deal_damage(attacker, target, amount as u32, kind);
        }
    }

    #[track_caller]
    pub fn hit(
        &mut self,
        attacker: SeatHandle,
        target: impl IntoActor,
        amount: u32,
        kind: DamageKind,
    ) {
        self.hero(attacker).hit(target, amount, kind);
    }

    #[track_caller]
    pub fn hit_with_dagon(&mut self, attacker: SeatHandle, target: SeatHandle) {
        self.hit(attacker, target, 800, DamageKind::Magical);
    }

    #[track_caller]
    pub fn kill_unit(&mut self, unit: UnitHandle) {
        for _ in 0..32 {
            let Some(v) = self.try_unit_view(unit) else {
                return;
            };
            if v.hp <= 0 {
                return;
            }
            let chunk = v.hp.clamp(1, 1000) as u32;
            self.unit(unit).cheat(Cheat::Hit {
                target: Target::None,
                amount: dotaoss_proto::CheatHitDamage::new(chunk).expect("chunk in 1..=1000"),
                kind: DamageKind::Pure,
                attributed: false,
            });
        }
    }

    #[track_caller]
    pub fn kill_credited(&mut self, killer: SeatHandle, target: impl IntoActor) {
        if self.can_take_hit(target, true) {
            self.hit(killer, target, MAX_CHEAT_HIT_DAMAGE, DamageKind::Pure);
        }
    }

    #[track_caller]
    pub fn kill_attributed(&mut self, killer: SeatHandle, target: impl IntoActor) {
        self.kill_credited(killer, target);
    }

    #[track_caller]
    pub fn kill_unit_attributed(&mut self, killer: SeatHandle, target: UnitHandle) {
        self.kill_credited(killer, target);
    }

    #[track_caller]
    pub fn die_and_respawn(&mut self, victim: SeatHandle, killer: SeatHandle, return_at: Vec2) {
        self.hero(killer).destroy(victim);
        self.wait_for_death(victim, 2.s());
        self.hero(victim).respawn();
        self.wait_for_respawn(victim, 2.s());
        self.hero(victim).at(return_at);
    }

    #[track_caller]
    pub(crate) fn ensure_ready_item(&mut self, seat: SeatHandle, item: impl IntoItem) {
        let id = item.resolve_item();
        let has = {
            let _g = self.suppress_recording();
            self.view(seat).has_item(id)
        };
        if !has {
            self.hero(seat).item(id);
        }
        let ready = {
            let _g = self.suppress_recording();
            self.view(seat).item_ready(id)
        };
        if !ready {
            self.hero(seat).refresh_hero(true, true);
        }
    }

    #[track_caller]
    pub fn activate_bkb(&mut self, seat: SeatHandle) {
        self.ensure_ready_item(seat, "item_black_king_bar");
        self.hero(seat)
            .use_item("item_black_king_bar")
            .until_cast_within(1.s());
        self.wait_until(1.s(), "BKB debuff immunity active", |srv| {
            srv.view(seat).is_debuff_immune()
        });
    }

    #[track_caller]
    pub fn activate_lotus(&mut self, seat: SeatHandle) {
        self.ensure_ready_item(seat, ItemId::LOTUS_ORB);
        self.hero(seat)
            .use_item_on(ItemId::LOTUS_ORB, seat)
            .until_cast_within(1.s());
    }

    #[track_caller]
    pub fn dispel(&mut self, target: impl IntoActor, strong: bool, buffs: bool) {
        self.actor(target).dispel(strong, buffs);
    }

    #[track_caller]
    pub fn basic_dispel_debuffs(&mut self, target: impl IntoActor) {
        self.dispel(target, false, false);
    }

    #[track_caller]
    pub fn basic_dispel_buffs_on(&mut self, _caster: SeatHandle, target: impl IntoActor) {
        self.dispel(target, false, true);
    }

    #[track_caller]
    pub fn strong_dispel_debuffs(&mut self, target: impl IntoActor) {
        self.dispel(target, true, false);
    }

    #[track_caller]
    pub fn break_passives(&mut self, target: impl IntoActor, duration: Duration) {
        self.actor(target).break_passives(duration);
    }

    #[track_caller]
    pub fn apply_silver_edge_break(&mut self, target: impl IntoActor) {
        self.break_passives(target, 4.s());
    }

    #[track_caller]
    pub fn apply_silver_edge_break_unit(&mut self, _controller: SeatHandle, target: UnitHandle) {
        self.break_passives(target, 4.s());
    }

    #[track_caller]
    pub fn apply_pure_break(&mut self, target: impl IntoActor) {
        self.break_passives(target, 3.s());
    }

    #[track_caller]
    pub fn apply_vendetta_break(&mut self, target: impl IntoActor) {
        self.break_passives(target, 4.s());
    }

    // --- Auto-Attack Sampling ---

    #[track_caller]
    pub fn wait_for_attack_outcome(
        &mut self,
        viewer: SeatHandle,
        attacker_id: EntityId,
        mark: Checkpoint,
        timeout: Duration,
    ) {
        self.wait_until(
            timeout,
            &format!("attacker {attacker_id:?} lands or misses an auto-attack"),
            |s| {
                s.events_for(viewer).since(mark).all().any(|ev| {
                    matches!(
                        ev.kind,
                        EventKind::Damaged { source: Some(src), inflictor: None, .. }
                        | EventKind::Missed { source: Some(src), .. }
                        if src == attacker_id
                    )
                })
            },
        );
    }

    #[track_caller]
    fn sample_swings_inner(
        &mut self,
        attacker: SeatHandle,
        target: impl IntoTarget,
        heal_seat: Option<SeatHandle>,
        swings: usize,
    ) -> Vec<AttackOutcome> {
        let attacker_id = self.view(attacker).id;
        let mut out = Vec::with_capacity(swings);
        self.hero(attacker).attack(target);
        for _ in 0..swings {
            if let Some(v) = heal_seat
                && self.view(v).hp * 2 < self.view(v).max_hp
            {
                self.hero(v).set_pools(100, 100);
            }
            let mark = self.checkpoint();
            self.wait_for_attack_outcome(attacker, attacker_id, mark, 4.s());
            out.push(collect_attack_outcome(self, attacker, attacker_id, mark));
        }
        self.hero(attacker).stop();
        out
    }

    #[track_caller]
    pub fn attack_n(
        &mut self,
        attacker: SeatHandle,
        target: impl IntoTarget,
        swings: usize,
    ) -> Vec<AttackOutcome> {
        self.sample_swings_inner(attacker, target, None, swings)
    }

    #[track_caller]
    pub fn sample_hero_swings(
        &mut self,
        attacker: SeatHandle,
        victim: SeatHandle,
        swings: usize,
    ) -> Vec<AttackOutcome> {
        self.sample_swings_inner(attacker, victim, Some(victim), swings)
    }

    #[track_caller]
    pub fn sample_swings_on(
        &mut self,
        attacker: SeatHandle,
        target: impl IntoTarget,
        swings: usize,
    ) -> Vec<AttackOutcome> {
        self.sample_swings_inner(attacker, target, None, swings)
    }
}

fn collect_attack_outcome(
    server: &TestServer,
    viewer: SeatHandle,
    attacker_id: EntityId,
    mark: Checkpoint,
) -> AttackOutcome {
    let (mut hit, mut procs, mut own) = (false, Vec::new(), Vec::new());
    for ev in server.events_for(viewer).since(mark).all() {
        match ev.kind {
            EventKind::Damaged {
                source: Some(src),
                inflictor: None,
                amount,
                kind,
                critical,
                ..
            } if src == attacker_id => {
                hit = true;
                own.push((kind, amount, critical));
            }
            EventKind::Damaged {
                source: Some(src),
                inflictor: Some(inf),
                amount,
                ..
            } if src == attacker_id => procs.push((inf, amount)),
            EventKind::Missed {
                source: Some(src), ..
            } if src == attacker_id => hit = false,
            _ => {}
        }
    }
    // The blows of one tick come in no order: the swing is the one that is not magical, if any.
    let swing = own
        .iter()
        .position(|&(kind, _, _)| kind != DamageKind::Magical)
        .unwrap_or(0);
    let (_, damage, critical) = if own.is_empty() {
        (DamageKind::Physical, 0, false)
    } else {
        own.remove(swing)
    };
    // Another blow of the attack's own need not be a pierce: Serrated Shiv's share is physical.
    let pierces = own
        .into_iter()
        .filter(|&(kind, _, _)| kind == DamageKind::Magical)
        .map(|(_, amount, _)| amount)
        .collect();
    AttackOutcome {
        hit,
        damage,
        critical,
        procs,
        pierces,
    }
}

#[cfg(test)]
mod margins {
    use super::*;
    use crate::Observed;

    #[test]
    fn a_derived_ratio_uses_the_requested_rounding_at_the_observable_precision() {
        Observed::plain(Fixed::from_raw(-21845)).assert_ratio(-1, 3, "build 6997, one third");
        Observed::plain(2_i32).assert_whole_points(5, 2, "build 6997, whole points");
    }

    #[test]
    fn tick_deadlines_round_half_up_then_round_the_observation_to_nanoseconds() {
        let twenty = dotaoss_proto::TickRate::new(20).expect("20 Hz is a valid tick rate");
        Observed::plain(Duration::from_nanos(33_333_333)).assert_tick_deadline(
            Duration::from_millis(49),
            dotaoss_proto::TickRate::DOTA,
            "data, 49ms",
        );
        Observed::plain(Duration::from_nanos(66_666_667)).assert_tick_deadline(
            Duration::from_millis(50),
            dotaoss_proto::TickRate::DOTA,
            "data, 50ms",
        );
        Observed::plain(Duration::from_millis(50)).assert_tick_deadline(
            Duration::from_millis(50),
            twenty,
            "data, 50ms",
        );
    }
}
