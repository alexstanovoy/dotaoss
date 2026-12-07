//! Arena constructors, geometry, assertions, combat orchestration, creep/illusion spawning,
//! dispel/break helpers, attack sampling, and PRD checks on [`TestServer`].
//!
//! Strictly protocol-only (`Order` / `Cheat` / `WorldView` / `EventKind`) and tick-decoupled.

use std::time::Duration;

use bota_core::Odds;
use bota_proto::{
    AbilityId, Angle, Cheat, ControlKind, CreepTier, DamageKind, DemoUnit, EffectId, EntityId,
    EventKind, Fixed, HeroId, Inflictor, ItemId, ModifierSpec, RuneKind, StatusFlags, Target, Team,
    UnitKind, Vec2,
};

use crate::{
    ARENA_WEST, Checkpoint, IntoItem, IntoTarget, SeatHandle, SeatSpec, TestServer, UnitHandle,
    secs,
};

// --- Geometry, Assertions & PRD ---

/// Offsets `origin` east by `dx` game units.
#[must_use]
pub fn east(origin: Vec2, dx: i32) -> Vec2 {
    origin + Vec2::from_ints(dx, 0)
}

/// Offsets `origin` by `(dx, dy)` game units.
#[must_use]
pub fn offset(origin: Vec2, dx: i32, dy: i32) -> Vec2 {
    origin + Vec2::from_ints(dx, dy)
}

/// Position `dx` game units east of [`ARENA_WEST`].
#[must_use]
pub const fn arena_east(dx: i32) -> Vec2 {
    Vec2::from_ints(ARENA_WEST.x.to_int() + dx, ARENA_WEST.y.to_int())
}

/// Position offset by `(dx, dy)` game units from [`ARENA_WEST`].
#[must_use]
pub const fn arena_offset(dx: i32, dy: i32) -> Vec2 {
    Vec2::from_ints(ARENA_WEST.x.to_int() + dx, ARENA_WEST.y.to_int() + dy)
}

/// Euclidean distance in Dota world units (`f64`) between two [`Vec2`] positions.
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

/// Euclidean distance between `a` and `b` in whole game units (`i64`, deterministic fixed-point).
#[must_use]
pub fn dist_units(a: Vec2, b: Vec2) -> i64 {
    bota_core::isqrt64(a.distance_squared(b)) >> Fixed::FRAC_BITS
}

/// Unsigned angular gap (in degrees, `0.0..=180.0`) between `facing` at `from` and `toward`.
#[must_use]
#[allow(clippy::float_arithmetic, reason = "test-only angular gap measurement")]
pub fn facing_gap_deg(from: Vec2, facing: Angle, toward: Vec2) -> f64 {
    let want = bota_core::facing_towards(from, toward);
    let diff = facing.brads.wrapping_sub(want.brads);
    let min_brads = diff.min(diff.wrapping_neg());
    f64::from(min_brads) * 360.0 / 65_536.0
}

/// Asserts `actual` lies within `tolerance` of `expected`.
#[track_caller]
pub fn assert_duration_approx(
    actual: Duration,
    expected: Duration,
    tolerance: Duration,
    msg: &str,
) {
    let diff = actual.abs_diff(expected);
    assert!(
        diff <= tolerance,
        "{msg}: expected {expected:?} +/- {tolerance:?}, got {actual:?} (diff {diff:?})"
    );
}

/// Asserts two fixed-point values lie within `tolerance` of each other.
#[track_caller]
pub fn assert_fixed_near(actual: Fixed, expected: Fixed, tolerance: Fixed, msg: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{msg}: expected {expected:?} +/- {tolerance:?}, got {actual:?}"
    );
}

/// Observable black-box outcome of a single auto-attack recorded from wire events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttackOutcome {
    /// `true` if the attack landed (`EventKind::Damaged` with `inflictor: None`), `false` if missed.
    pub hit: bool,
    /// Post-mitigation primary auto-attack damage (`0` on miss).
    pub damage: i32,
    /// Whether the wire `Damaged` event flagged `critical: true`.
    pub critical: bool,
    /// Additional proc/orb `Damaged` events from the same attacker delivered during this swing.
    pub procs: Vec<(Inflictor, i32)>,
}

/// Asserts that `outcomes` satisfies Dota 7.42a's exact pseudo-random distribution (PRD) streak
/// cap for probability `p_pct` (`1..=100`) and lands within a reasonable empirical rate window.
#[track_caller]
#[allow(
    clippy::float_arithmetic,
    reason = "test-only statistical rate margin check"
)]
pub fn assert_dota_prd_runs(outcomes: &[bool], p_pct: u8, label: &str) {
    assert!(
        !outcomes.is_empty(),
        "{label}: PRD sample must not be empty"
    );
    let step = Odds::percent(p_pct).prd_step();
    assert!(step > 0, "{label}: PRD step must be positive for {p_pct}%");
    let scale: u64 = 1 << 32;
    let max_attempts = scale.div_ceil(step) as usize;
    let max_misses = max_attempts.saturating_sub(1);

    let mut run = 0usize;
    let mut worst_run = 0usize;
    let mut hits = 0usize;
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
        let rate = hits as f64 / outcomes.len() as f64;
        let expected = f64::from(p_pct) / 100.0;
        let margin = (3.5 * (expected * (1.0 - expected) / outcomes.len() as f64).sqrt()).max(0.08);
        assert!(
            (rate - expected).abs() <= margin,
            "{label}: empirical proc rate {rate:.3} ({hits}/{}) drifted beyond +/-{margin:.3} of {expected:.3}",
            outcomes.len()
        );
    }
}

impl TestServer {
    // --- Arena Constructors ---

    /// Arena 1v1 duel with Radiant at [`ARENA_WEST`] and Dire `dx` units east.
    #[track_caller]
    #[must_use]
    pub fn arena_duel_at(radiant: HeroId, dire: HeroId, dx: i32) -> (Self, [SeatHandle; 2]) {
        Self::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(radiant).at(ARENA_WEST),
                SeatSpec::dire(dire).at(arena_east(dx)),
            ])
            .build()
    }

    /// Arena 1v1 duel facing each other, with Dire `dx` units east of Radiant.
    #[track_caller]
    #[must_use]
    pub fn arena_duel_facing(radiant: HeroId, dire: HeroId, dx: i32) -> (Self, [SeatHandle; 2]) {
        Self::builder()
            .arena_defaults()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(radiant).at(ARENA_WEST),
                SeatSpec::dire(dire).at(arena_east(dx)),
            ])
            .build()
    }

    /// Arena 1v1 duel facing each other and holding position, with Dire `dx` units east.
    #[track_caller]
    #[must_use]
    pub fn arena_duel_held(radiant: HeroId, dire: HeroId, dx: i32) -> (Self, [SeatHandle; 2]) {
        let (mut s, seats) = Self::arena_duel_facing(radiant, dire, dx);
        s.hold_all(&seats);
        (s, seats)
    }

    /// Arena 1v1 duel with real fog of war (no `all_vision`), spectator view, facing each other.
    #[track_caller]
    #[must_use]
    pub fn arena_duel_fog(radiant: HeroId, dire: HeroId, dx: i32) -> (Self, [SeatHandle; 2]) {
        Self::builder()
            .no_creeps()
            .with_fog()
            .with_spectator()
            .facing_each_other()
            .seats([
                SeatSpec::radiant(radiant).at(ARENA_WEST),
                SeatSpec::dire(dire).at(arena_east(dx)),
            ])
            .build()
    }

    /// 2v1 arena match (`r0`, `r1` Radiant vs `d0` Dire).
    #[track_caller]
    #[must_use]
    pub fn arena_trio(r0: HeroId, r1: HeroId, d0: HeroId) -> (Self, [SeatHandle; 3]) {
        Self::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(r0).at(ARENA_WEST),
                SeatSpec::radiant(r1).at(arena_offset(0, 200)),
                SeatSpec::dire(d0).at(arena_east(250)),
            ])
            .build()
    }

    /// 1v2 arena match (`r0` Radiant vs `d0`, `d1` Dire).
    #[track_caller]
    #[must_use]
    pub fn arena_vs_two(r0: HeroId, d0: HeroId, d1: HeroId) -> (Self, [SeatHandle; 3]) {
        Self::builder()
            .arena_defaults()
            .seats([
                SeatSpec::radiant(r0).at(ARENA_WEST),
                SeatSpec::dire(d0).at(arena_east(250)),
                SeatSpec::dire(d1).at(arena_offset(250, 200)),
            ])
            .build()
    }

    // --- Creep, Summon & Illusion Helpers ---

    /// Spawns a stationary demo lane creep of `(kind, tier)` on `team` (`Radiant`, `Dire`, or
    /// `Demo`) at `at` via `Cheat::DemoSpawnUnit` (+ `Cheat::DemoSwapTeam` as needed).
    #[track_caller]
    pub fn spawn_demo_lane_creep(
        &mut self,
        controller: SeatHandle,
        team: Team,
        kind: UnitKind,
        tier: CreepTier,
        at: Vec2,
    ) -> UnitHandle {
        let before: Vec<EntityId> = self
            .view_of(controller)
            .units()
            .filter(|u| u.kind == kind)
            .map(|u| u.id)
            .collect();
        self.hero(controller)
            .demo_spawn_unit(DemoUnit::LaneCreep { kind, tier });
        let spawned = self
            .view_of(controller)
            .units()
            .find(|u| u.kind == kind && !before.contains(&u.id))
            .expect("bota_testkit: spawned demo lane creep visible")
            .id;
        let handle = self.unit_handle(controller, spawned);
        self.unit(handle).at(at);
        if matches!(team, Team::Radiant | Team::Dire) {
            for _ in 0..3 {
                if self.unit_view(handle).team == team {
                    break;
                }
                self.unit(handle).cheat(Cheat::DemoSwapTeam);
            }
            assert_eq!(self.unit_view(handle).team, team);
        } else if team == Team::Neutral {
            panic!("bota_testkit: DemoSpawnUnit cannot swap to Team::Neutral");
        }
        handle
    }

    /// Spawns a stationary normal melee lane creep on `team` at `at`.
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

    /// Spawns a real lane creep wave at `at` via `Cheat::CreateCreeps` and returns the newly
    /// spawned melee and ranged creep handles.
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
        self.controlled_units(seat, |u| {
            matches!(u.kind, UnitKind::CreepMelee | UnitKind::CreepRanged)
                && !before.contains(&u.id)
        })
    }

    /// Spawns a real lane creep wave at `at`, destroys the extra creeps, and returns one melee
    /// creep handle (preserving genuine team/ownership rules).
    #[track_caller]
    pub fn spawn_wave_creep_at(
        &mut self,
        controller: SeatHandle,
        enemy: bool,
        at: Vec2,
    ) -> UnitHandle {
        let want_team = match (controller.team(), enemy) {
            (Team::Radiant, false) | (Team::Dire, true) => Team::Radiant,
            _ => Team::Dire,
        };
        let before: Vec<EntityId> = self
            .view_of(controller)
            .units()
            .filter(|u| u.team == want_team)
            .map(|u| u.id)
            .collect();
        self.create_creeps(controller, enemy, at);
        let spawned_ids: Vec<(EntityId, UnitKind, Vec2)> = self
            .view_of(controller)
            .units()
            .filter(|u| u.team == want_team && !before.contains(&u.id))
            .map(|u| (u.id, u.kind, u.pos))
            .collect();
        let chosen = spawned_ids
            .iter()
            .filter(|(_, kind, _)| *kind == UnitKind::CreepMelee)
            .min_by_key(|(_, _, pos)| pos.distance_squared(at))
            .expect("bota_testkit: spawned wave melee creep visible")
            .0;
        for &(id, _, _) in &spawned_ids {
            if id != chosen {
                let extra = self.unit_handle(controller, id);
                self.hero(controller).destroy(extra);
            }
        }
        self.unit_handle(controller, chosen)
    }

    /// Grants and activates Manta Style on `seat`, waits for illusions to spawn, and returns them.
    #[track_caller]
    pub fn spawn_manta_illusions(&mut self, seat: SeatHandle) -> Vec<UnitHandle> {
        let before: Vec<EntityId> = self
            .view(seat)
            .allied_illusions_of(seat.hero())
            .map(|u| u.id)
            .collect();
        self.ensure_item(seat, ItemId::MANTA);
        self.hero(seat).refresh_hero(true, true);
        self.hero(seat).use_item(ItemId::MANTA).until_cast();
        self.wait_until(secs(1.0), "Manta illusions spawn", |s| {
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

    /// Spawns an Illusion Rune near `seat`, picks it up over the wire, and returns its illusions.
    #[track_caller]
    pub fn spawn_rune_illusions(&mut self, seat: SeatHandle) -> Vec<UnitHandle> {
        let before: Vec<EntityId> = self
            .view(seat)
            .allied_illusions_of(seat.hero())
            .map(|u| u.id)
            .collect();
        self.hero(seat).demo_rune(RuneKind::Illusion);
        let rune_id = self
            .view_of(seat)
            .rune_of_kind(RuneKind::Illusion)
            .expect("DemoRune(Illusion) must spawn a visible Illusion rune")
            .id;
        self.hero(seat).take(Target::Unit(rune_id));
        self.wait_until(secs(3.0), "Illusion rune picked up", |s| {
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

    /// Handles for all living `UnitKind::Summon` units owned by `owner`.
    #[must_use]
    pub fn summons_of(&self, owner: SeatHandle) -> Vec<UnitHandle> {
        let slot = self.player(owner).slot;
        self.controlled_units(owner, |u| {
            u.owner == Some(slot) && u.kind == UnitKind::Summon && u.hp > 0
        })
    }

    /// Handles for all visible `UnitKind::Summon` units on `team`.
    #[must_use]
    pub fn summons_on_team(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.controlled_units(viewer, |u| u.team == team && u.kind == UnitKind::Summon)
    }

    /// Handles for all living illusions owned by `owner`.
    #[must_use]
    pub fn illusions_of(&self, owner: SeatHandle) -> Vec<UnitHandle> {
        let slot = self.player(owner).slot;
        self.controlled_units(owner, |u| {
            u.owner == Some(slot) && u.is_illusion && u.hp > 0
        })
    }

    /// Handles for all visible illusions on `team`.
    #[must_use]
    pub fn illusions_on_team(&self, viewer: SeatHandle, team: Team) -> Vec<UnitHandle> {
        self.controlled_units(viewer, |u| u.team == team && u.is_illusion)
    }

    // --- Combat, Status, Dispel, Break, Damage & Kill Orchestration ---

    /// Orders every hero in `seats` to hold position.
    #[track_caller]
    pub fn hold_all(&mut self, seats: &[SeatHandle]) {
        for &seat in seats {
            self.hero(seat).hold();
        }
    }

    /// Disarms every hero in `seats` for `duration`.
    #[track_caller]
    pub fn disarm_all(&mut self, seats: &[SeatHandle], duration: Duration) {
        for &seat in seats {
            self.hero(seat).control(seat, ControlKind::Disarm, duration);
        }
    }

    /// Holds and disarms every hero in `seats` for `duration`.
    #[track_caller]
    pub fn hold_and_disarm_all(&mut self, seats: &[SeatHandle], duration: Duration) {
        for &seat in seats {
            self.hero(seat).hold();
            self.hero(seat).control(seat, ControlKind::Disarm, duration);
        }
    }

    /// Applies `status_resist_bp` (e.g. `7500` for 75%) to `target` for `duration`.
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

    /// Sets `seat`'s hero HP cleanly to `target_hp` via wire cheats (`SetPools` + chunked `Damage`).
    #[track_caller]
    pub fn set_hp(&mut self, seat: SeatHandle, target_hp: i32) {
        let snap = self.view(seat);
        let clamped = target_hp.clamp(1, snap.max_hp);
        let mana_pct = if snap.max_mana > 0 {
            ((i64::from(snap.mana) * 100) / i64::from(snap.max_mana)).clamp(0, 100) as u8
        } else {
            100
        };
        self.hero(seat).set_pools(100, mana_pct);
        let mut deficit = self.view(seat).hp - clamped;
        while deficit > 0 {
            let chunk = deficit.min(1000) as u16;
            self.hero(seat).damage(chunk, DamageKind::Pure);
            deficit -= i32::from(chunk);
        }
    }

    /// Lowers controlled `unit`'s health to `target_hp` via chunked `Cheat::Damage`.
    #[track_caller]
    pub fn set_unit_hp(&mut self, unit: UnitHandle, target_hp: i32) {
        let clamped = target_hp.max(1);
        let mut deficit = self.unit_view(unit).hp - clamped;
        while deficit > 0 {
            let chunk = deficit.min(1000) as u16;
            self.unit(unit).damage(chunk, DamageKind::Pure);
            deficit -= i32::from(chunk);
        }
    }

    /// Deals `amount` cheat damage of `kind` from `attacker` to hero `target` in chunks `<= 1000`,
    /// stopping early if `target` dies, turns invulnerable/out-of-game, enters Wraith Delay, or
    /// floors at 1 HP.
    #[track_caller]
    pub fn deal_damage(
        &mut self,
        attacker: SeatHandle,
        target: SeatHandle,
        mut amount: u32,
        kind: DamageKind,
    ) {
        while amount > 0 {
            let Some(v) = self.try_view(target) else {
                break;
            };
            if v.is_invulnerable() || v.is_out_of_game() {
                break;
            }
            let hp_before = v.hp;
            let chunk = amount.min(1000) as u16;
            self.hero(attacker).damage_on(target, chunk, kind);
            amount -= u32::from(chunk);
            let Some(after) = self.try_view(target) else {
                break;
            };
            if after.is_invulnerable()
                || after.is_out_of_game()
                || after.has_effect(EffectId::WRAITH_DELAY)
                || (after.hp == 1 && hp_before == 1)
            {
                break;
            }
        }
    }

    /// Deals `amount` cheat damage of `kind` from `attacker` to `target` unit in chunks `<= 1000`.
    #[track_caller]
    pub fn deal_damage_unit(
        &mut self,
        attacker: SeatHandle,
        target: UnitHandle,
        mut amount: i32,
        kind: DamageKind,
    ) {
        while amount > 0 {
            let Some(v) = self.try_unit_view_for(attacker, target) else {
                break;
            };
            if v.is_invulnerable() || v.is_out_of_game() {
                break;
            }
            let chunk = amount.min(1000) as u16;
            self.hero(attacker).damage_on(target, chunk, kind);
            amount -= i32::from(chunk);
        }
    }

    /// Kills arbitrary unit `unit` via chunked Pure `Cheat::Damage`.
    #[track_caller]
    pub fn kill_unit(&mut self, unit: UnitHandle) {
        for _ in 0..32 {
            let Some(v) = self.try_unit_view(unit) else {
                return;
            };
            if v.hp <= 0 {
                return;
            }
            let chunk = v.hp.clamp(1, 1000) as u16;
            self.unit(unit).damage(chunk, DamageKind::Pure);
        }
    }

    /// Kills `victim` via `killer`'s `Cheat::Destroy`, respawns `victim`, and teleports to `return_at`.
    #[track_caller]
    pub fn die_and_respawn(&mut self, victim: SeatHandle, killer: SeatHandle, return_at: Vec2) {
        self.hero(killer).destroy(victim);
        self.wait_for_death(victim, secs(2.0));
        self.hero(victim).respawn();
        self.wait_for_respawn(victim, secs(2.0));
        self.hero(victim).at(return_at);
    }

    /// Ensures `seat` holds `item` in its inventory (granting via cheat if absent).
    #[track_caller]
    pub fn ensure_item(&mut self, seat: SeatHandle, item: impl IntoItem) {
        let id = item.resolve_item();
        if !self.view(seat).has_item(id) {
            self.hero(seat).item(id);
        }
    }

    /// Activates Black King Bar on `seat` and waits causally for debuff immunity.
    #[track_caller]
    pub fn activate_bkb(&mut self, seat: SeatHandle) {
        self.ensure_item(seat, "item_black_king_bar");
        if !self.view(seat).item_ready("item_black_king_bar") {
            self.hero(seat).refresh_hero(true, false);
        }
        self.hero(seat)
            .use_item("item_black_king_bar")
            .until_cast_within(secs(1.0));
        self.wait_until(secs(1.0), "BKB debuff immunity active", |srv| {
            srv.view(seat).is_debuff_immune()
        });
    }

    /// Activates Lotus Orb Echo Shell on `seat` (self-cast) and waits causally for the cast.
    #[track_caller]
    pub fn activate_lotus(&mut self, seat: SeatHandle) {
        self.ensure_item(seat, "item_lotus_orb");
        if !self.view(seat).item_ready("item_lotus_orb") {
            self.hero(seat).refresh_hero(true, false);
        }
        self.hero(seat)
            .use_item_on("item_lotus_orb", seat)
            .until_cast_within(secs(1.0));
    }

    /// Applies a clean basic dispel of debuffs on `seat` (temporary allied Oracle Fortune's End).
    #[track_caller]
    pub fn basic_dispel_debuffs(&mut self, seat: SeatHandle) {
        let pos = self.view(seat).pos + Vec2::from_ints(0, 120);
        let helper = self.spawn_created_hero(seat, HeroId::ORACLE, false, pos);
        self.unit(helper)
            .level(2)
            .learn(AbilityId::FORTUNES_END, 1)
            .refresh_hero(true, true)
            .cast_on(AbilityId::FORTUNES_END, seat)
            .until_cast_within(secs(1.5));
        self.unit(helper).stop();
        self.wait_for_no_projectiles(seat, secs(1.5));
        self.unit(helper).remove_hero();
    }

    /// Applies a basic dispel of buffs on `target` via temporary allied `item_disperser` cast.
    #[track_caller]
    pub fn basic_dispel_buffs_on(&mut self, caster: SeatHandle, target: SeatHandle) {
        let target_pos = self.view(target).pos;
        let target_hero = self.view(target).hero;
        let helper = self.spawn_created_hero(
            caster,
            HeroId::PUDGE,
            false,
            target_pos + Vec2::from_ints(0, 220),
        );
        let target_id = self.entity_of(caster, target).unwrap_or_else(|| {
            self.view_of(caster)
                .units
                .iter()
                .filter(|u| u.hero == target_hero)
                .min_by_key(|u| u.pos.distance_squared(target_pos))
                .expect("bota_testkit: target hero visible to caster")
                .id
        });
        self.unit(helper).item("item_disperser");
        self.unit(helper)
            .use_item_on("item_disperser", Target::Unit(target_id))
            .until_cast_within(secs(1.5));
        self.unit(helper).remove_hero();
    }

    /// Applies a strong dispel of debuffs on `target` (temporary allied Legion Commander PtA).
    #[track_caller]
    pub fn strong_dispel_debuffs(&mut self, target: SeatHandle) {
        let pos = self.view(target).pos + Vec2::from_ints(0, 180);
        let helper = self.spawn_created_hero(target, HeroId::LEGION_COMMANDER, false, pos);
        self.unit(helper)
            .level(2)
            .learn(AbilityId::PRESS_THE_ATTACK, 1)
            .refresh_hero(true, true)
            .cast_on(AbilityId::PRESS_THE_ATTACK, target)
            .until_cast_within(secs(1.5));
        self.unit(helper).remove_hero();
    }

    /// Applies Silver Edge Break (`StatusFlags::BROKEN`) to `target` using a temporary enemy
    /// striker, then removes the temporary striker. Note: Silver Edge caps MS at 200 in 7.42a;
    /// use [`Self::apply_pure_break`] or [`Self::apply_vendetta_break`] for MS-passive tests.
    #[track_caller]
    pub fn apply_silver_edge_break(&mut self, target: SeatHandle) {
        let pos = self.view(target).pos + Vec2::from_ints(110, 0);
        let breaker = self.spawn_created_hero(target, HeroId::AXE, true, pos);
        self.unit(breaker).item(ItemId::SILVER_EDGE);
        self.unit(breaker)
            .use_item(ItemId::SILVER_EDGE)
            .until_cast_within(secs(1.0));
        self.wait_until(secs(1.5), "Silver Edge fade", |s| {
            s.try_unit_view(breaker).is_some_and(|u| u.is_invisible())
        });
        self.unit(breaker).attack(target);
        self.wait_for_status(target, StatusFlags::BROKEN, secs(2.5));
        self.unit(breaker).remove_hero();
    }

    /// Applies Silver Edge Break to non-seat `target` unit using a temporary enemy striker.
    #[track_caller]
    pub fn apply_silver_edge_break_unit(&mut self, controller: SeatHandle, target: UnitHandle) {
        let view = self.unit_view(target);
        let pos = view.pos + Vec2::from_ints(110, 0);
        let enemy_of_controller = view.team == controller.team();
        let breaker = self.spawn_created_hero(controller, HeroId::AXE, enemy_of_controller, pos);
        self.unit(breaker).item(ItemId::SILVER_EDGE);
        self.unit(breaker)
            .use_item(ItemId::SILVER_EDGE)
            .until_cast_within(secs(1.0));
        self.wait_until(secs(1.5), "Silver Edge fade", |s| {
            s.try_unit_view(breaker).is_some_and(|u| u.is_invisible())
        });
        self.unit(breaker).attack(target);
        self.wait_until(secs(2.5), "target unit broken", |s| {
            s.try_unit_view(target).is_some_and(|u| u.is_broken())
        });
        self.unit(breaker).remove_hero();
    }

    /// Applies pure Break (`StatusFlags::BROKEN`, no MS cap) to `target` via a temporary enemy
    /// Phantom Assassin casting Scepter Fan of Knives, then removes the helper hero.
    #[track_caller]
    pub fn apply_pure_break(&mut self, target: SeatHandle) {
        let spawn_pos = self.view(target).pos + Vec2::from_ints(110, 0);
        let pa = self.spawn_created_hero(target, HeroId::PHANTOM_ASSASSIN, true, spawn_pos);
        self.unit(pa)
            .level(6)
            .scepter()
            .cast(AbilityId::FAN_OF_KNIVES)
            .until_cast_within(secs(1.0));
        self.wait_for_status(target, StatusFlags::BROKEN, secs(1.5));
        self.unit(pa).remove_hero();
    }

    /// Applies pure Break (no MS cap or slow) to `target` via a temporary enemy Nyx Assassin
    /// striking out of Vendetta, then removes the helper hero.
    #[track_caller]
    pub fn apply_vendetta_break(&mut self, target: SeatHandle) {
        let pos = self.view(target).pos + Vec2::from_ints(110, 0);
        let nyx = self.spawn_created_hero(target, HeroId::NYX_ASSASSIN, true, pos);
        self.unit(nyx)
            .level(6)
            .learn(AbilityId::VENDETTA, 1)
            .refresh_hero(true, true);
        self.unit(nyx).cast(AbilityId::VENDETTA);
        self.advance(secs(0.15));
        self.unit(nyx).attack(target);
        self.wait_for_status(target, StatusFlags::BROKEN, secs(2.5));
        self.unit(nyx).remove_hero();
    }

    /// Deals one real attributed 800-raw Magical hit from `attacker` to `target` via `item_dagon_5`.
    #[track_caller]
    pub fn hit_with_dagon(&mut self, attacker: SeatHandle, target: SeatHandle) {
        let saved = self.view(attacker).pos;
        let had_dagon = self.view(attacker).has_item("item_dagon_5");
        self.ensure_item(attacker, "item_dagon_5");
        let tpos = self.view(target).pos;
        if !saved.within(tpos, Fixed::from_int(750)) {
            self.hero(attacker).at(tpos + Vec2::from_ints(-250, 0));
        }
        if !self.view(attacker).item_ready("item_dagon_5") || self.view(attacker).mana < 200 {
            self.hero(attacker).refresh_hero(true, true);
        }
        self.hero(attacker)
            .use_item_on("item_dagon_5", target)
            .until_cast_within(secs(1.0));
        if !had_dagon {
            let drop_at = self.view(attacker).pos;
            self.hero(attacker).drop_item("item_dagon_5", drop_at);
        }
        if self.view(attacker).pos != saved {
            self.hero(attacker).at(saved);
        }
    }

    /// Kills hero `target` with real attributed damage from `killer` via `item_dagon_5`.
    #[track_caller]
    pub fn kill_attributed(&mut self, killer: SeatHandle, target: SeatHandle) {
        let saved = self.view(killer).pos;
        let had_dagon = self.view(killer).has_item("item_dagon_5");
        self.ensure_item(killer, "item_dagon_5");
        for _ in 0..20 {
            let (tpos, hp_before) = {
                let Some(tv) = self.try_view(target) else {
                    break;
                };
                if tv.is_invulnerable()
                    || tv.is_out_of_game()
                    || tv.has_effect(EffectId::WRAITH_DELAY)
                {
                    break;
                }
                (tv.pos, tv.hp)
            };
            if !self.view(killer).pos.within(tpos, Fixed::from_int(750)) {
                self.hero(killer).at(tpos + Vec2::from_ints(-250, 0));
            }
            if !self.view(killer).item_ready("item_dagon_5") || self.view(killer).mana < 200 {
                self.hero(killer).refresh_hero(true, true);
            }
            self.hero(killer)
                .use_item_on("item_dagon_5", target)
                .until_cast_within(secs(1.0));
            let Some(after) = self.try_view(target) else {
                break;
            };
            if after.is_invulnerable()
                || after.is_out_of_game()
                || after.has_effect(EffectId::WRAITH_DELAY)
                || (after.hp == 1 && hp_before == 1)
            {
                break;
            }
        }
        if !had_dagon {
            let drop_at = self.view(killer).pos;
            self.hero(killer).drop_item("item_dagon_5", drop_at);
        }
        if self.view(killer).pos != saved {
            self.hero(killer).at(saved);
        }
    }

    /// Kills non-seat `target` unit with real attributed damage from `killer` via `item_dagon_5`.
    #[track_caller]
    pub fn kill_unit_attributed(&mut self, killer: SeatHandle, target: UnitHandle) {
        let saved = self.view(killer).pos;
        let had_dagon = self.view(killer).has_item("item_dagon_5");
        self.ensure_item(killer, "item_dagon_5");
        for _ in 0..20 {
            let tpos = {
                let Some(tv) = self.try_unit_view(target) else {
                    break;
                };
                if tv.is_invulnerable() || tv.is_out_of_game() {
                    break;
                }
                tv.pos
            };
            if !self.view(killer).pos.within(tpos, Fixed::from_int(750)) {
                self.hero(killer).at(tpos + Vec2::from_ints(-250, 0));
            }
            if !self.view(killer).item_ready("item_dagon_5") || self.view(killer).mana < 200 {
                self.hero(killer).refresh_hero(true, true);
            }
            self.hero(killer)
                .use_item_on("item_dagon_5", target)
                .until_cast_within(secs(1.0));
        }
        if !had_dagon {
            let drop_at = self.view(killer).pos;
            self.hero(killer).drop_item("item_dagon_5", drop_at);
        }
        if self.view(killer).pos != saved {
            self.hero(killer).at(saved);
        }
    }

    // --- Auto-Attack Sampling ---

    /// Waits for `attacker_id` to land or miss an auto-attack after `mark` as observed by `viewer`.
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
                        EventKind::Damaged {
                            source: Some(src),
                            inflictor: None,
                            ..
                        } if src == attacker_id
                    ) || matches!(
                        ev.kind,
                        EventKind::Missed { source: Some(src), .. } if src == attacker_id
                    )
                })
            },
        );
    }

    /// Runs `swings` real auto-attacks from `attacker` onto `victim`, keeping `victim` topped up
    /// via `set_pools(100, 100)` when low so it survives, and returns each swing's [`AttackOutcome`].
    #[track_caller]
    pub fn sample_hero_swings(
        &mut self,
        attacker: SeatHandle,
        victim: SeatHandle,
        swings: usize,
    ) -> Vec<AttackOutcome> {
        let attacker_id = self.view(attacker).id;
        let mut out = Vec::with_capacity(swings);
        self.hero(attacker).attack(victim);
        for _ in 0..swings {
            if self.view(victim).hp * 2 < self.view(victim).max_hp {
                self.hero(victim).set_pools(100, 100);
            }
            let mark = self.checkpoint();
            self.wait_for_attack_outcome(attacker, attacker_id, mark, secs(4.0));
            out.push(collect_attack_outcome(self, attacker, attacker_id, mark));
        }
        self.hero(attacker).stop();
        out
    }

    /// Runs `swings` real auto-attacks from `attacker` onto an arbitrary `target` unit (such as a
    /// dummy, creep, or tower), returning each swing's [`AttackOutcome`].
    #[track_caller]
    pub fn sample_swings_on(
        &mut self,
        attacker: SeatHandle,
        target: impl IntoTarget,
        swings: usize,
    ) -> Vec<AttackOutcome> {
        let attacker_id = self.view(attacker).id;
        let mut out = Vec::with_capacity(swings);
        self.hero(attacker).attack(target);
        for _ in 0..swings {
            let mark = self.checkpoint();
            self.wait_for_attack_outcome(attacker, attacker_id, mark, secs(4.0));
            out.push(collect_attack_outcome(self, attacker, attacker_id, mark));
        }
        self.hero(attacker).stop();
        out
    }
}

fn collect_attack_outcome(
    server: &TestServer,
    viewer: SeatHandle,
    attacker_id: EntityId,
    mark: Checkpoint,
) -> AttackOutcome {
    let mut hit = false;
    let mut damage = 0;
    let mut critical = false;
    let mut procs = Vec::new();
    for ev in server.events_for(viewer).since(mark).all() {
        match ev.kind {
            EventKind::Damaged {
                source: Some(src),
                inflictor: None,
                amount,
                critical: crit,
                ..
            } if src == attacker_id => {
                hit = true;
                damage = amount;
                critical = crit;
            }
            EventKind::Damaged {
                source: Some(src),
                inflictor: Some(inf),
                amount,
                ..
            } if src == attacker_id => {
                procs.push((inf, amount));
            }
            EventKind::Missed {
                source: Some(src), ..
            } if src == attacker_id => {
                hit = false;
            }
            _ => {}
        }
    }
    AttackOutcome {
        hit,
        damage,
        critical,
        procs,
    }
}
