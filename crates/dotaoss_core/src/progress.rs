//! Progress inside an action, counted in beats.

use crate::{Behavior, Carried, CarriedItem, ability_def, carried_bonus, item_def, rules};
use dotaoss_proto::{
    AbilityId, ActionPhase, ActivityView, Beat, Fixed, GameSpan, Inflictor, Tick, TickRate, Ticks,
    UnitView,
};

/// Beats in one tick of animation at [`rules::BASE_ATTACK_SPEED`].
pub const BEATS_PER_TICK: u32 = 1000;

// One beat is a thousandth of a tick, so every millisecond holds exactly Hz beats.
const _: () = assert!(BEATS_PER_TICK == 1000);

pub const fn beats_at(span: GameSpan, rate: TickRate) -> u64 {
    span.millis() as u64 * rate.per_second() as u64
}

/// Beats a span of milliseconds lasts.
#[inline]
pub const fn beats(ms: u32) -> u32 {
    let wide = beats_at(GameSpan::from_millis(ms), TickRate::DOTA);
    if wide > u32::MAX as u64 {
        u32::MAX
    } else {
        wide as u32
    }
}

/// Beats one tick adds to an attack at a speed, clamped to
/// `MIN_ATTACK_SPEED..=MAX_ATTACK_SPEED`. [`rules::BASE_ATTACK_SPEED`] adds
/// [`BEATS_PER_TICK`]; a fraction of attack speed adds its share, rounded down.
#[inline]
pub const fn attack_gain(attack_speed: Fixed) -> u32 {
    attack_gain_raw(clamped_raw(
        attack_speed,
        Fixed::from_int(rules::MAX_ATTACK_SPEED).raw,
    ))
}

/// Beats one tick adds when an ability removes the attack-speed limit.
pub const fn attack_gain_uncapped(attack_speed: Fixed) -> u32 {
    attack_gain_raw(clamped_raw(attack_speed, i32::MAX))
}

const fn attack_gain_raw(speed: i64) -> u32 {
    (BEATS_PER_TICK as i64 * speed / ((rules::BASE_ATTACK_SPEED as i64) << Fixed::FRAC_BITS)) as u32
}

/// An attack speed clamped to `MIN_ATTACK_SPEED..=MAX_ATTACK_SPEED`, as its raw fixed-point
/// value.
const fn clamped_raw(attack_speed: Fixed, cap: i32) -> i64 {
    let least = Fixed::from_int(rules::MIN_ATTACK_SPEED).raw;
    let raw = if attack_speed.raw < least {
        least
    } else if attack_speed.raw > cap {
        cap
    } else {
        attack_speed.raw
    };
    raw as i64
}

/// The exact attack speed the server times a viewed unit's attacks with.
#[inline]
pub const fn exact_attack_speed(unit: &dotaoss_proto::UnitView) -> Fixed {
    unit.attack_speed
}

/// The overshoot past a mark, which the next phase starts at. Absent while
/// the mark is not reached.
#[inline]
pub const fn cross(progress: u32, mark: u32) -> Option<u32> {
    progress.checked_sub(mark)
}

/// Ticks left of an animation phase `ms` long once `progress` beats of it are
/// done, at an attack speed: at least one while it is not over.
#[inline]
pub const fn phase_ticks_left(ms: u32, progress: u32, attack_speed: Fixed) -> u32 {
    match phase_ticks_left_at(
        GameSpan::from_millis(ms),
        progress,
        attack_speed,
        TickRate::DOTA,
    ) {
        Some(ticks) => ticks.count(),
        None => u32::MAX,
    }
}

pub const fn phase_ticks_left_at(
    span: GameSpan,
    progress: u32,
    speed: Fixed,
    rate: TickRate,
) -> Option<Ticks> {
    let left = beats_at(span, rate).saturating_sub(progress as u64);
    let ticks = left.div_ceil(attack_gain(speed) as u64);
    if ticks > u32::MAX as u64 {
        return None;
    }
    Some(Ticks::new(if ticks == 0 { 1 } else { ticks as u32 }))
}

/// Milliseconds of an attack animation at its current speed, clamped as the cycle is.
/// Shared by simulation projections and clients displaying the same duration.
pub fn attack_duration(ms: u32, attack_speed: Fixed) -> u32 {
    let base = (rules::BASE_ATTACK_SPEED as i64) << Fixed::FRAC_BITS;
    (i64::from(ms) * base / clamped_raw(attack_speed, Fixed::from_int(rules::MAX_ATTACK_SPEED).raw))
        as u32
}

/// The most ticks a swing can have left, as `(attack_point, attack_speed)` of its unit's view tell.
///
/// The simulation counts the base attack point in the whole beats of [`attack_gain`], while the
/// view tells the point [`attack_duration`] scaled in full, so a slow swing outlasts the point it
/// is told by more than a rounded tick. This goes back to the base point, rounded up, and counts
/// it as the simulation does.
#[must_use]
pub fn swing_ticks_bound(attack_point: GameSpan, attack_speed: Fixed, rate: TickRate) -> u64 {
    let nominal = (rules::BASE_ATTACK_SPEED as u64) << Fixed::FRAC_BITS;
    let speed = clamped_raw(attack_speed, Fixed::from_int(rules::MAX_ATTACK_SPEED).raw) as u64;
    let base_ms = ((u64::from(attack_point.millis()) + 1) * speed).div_ceil(nominal);
    let beats = base_ms * u64::from(rate.per_second());
    beats.div_ceil(u64::from(attack_gain(attack_speed)))
}

/// Milliseconds of a cast point or backswing after cast-time reduction: linear sources
/// (`linear_red_pct`, e.g. Manic `20%` and Shadow Fiend L25 Feast `30%`) compose additively
/// with rate-based `cast_speed_pct` (Yasha and Kaya `+25%` -> `20%` reduction = `0.80x`).
///
/// Shared by `dotaoss_sim` and clients so cast-point timers agree on reduced cast points.
#[must_use]
pub fn cast_point_ms_with_reduction(ms: u32, cast_speed_pct: i32, linear_red_pct: i32) -> u32 {
    if ms == 0 {
        return 0;
    }
    let rate_red = if cast_speed_pct > 0 {
        cast_speed_pct * 100 / (100 + cast_speed_pct)
    } else {
        0
    };
    let total_red = linear_red_pct + rate_red;
    let clamped = total_red.clamp(0, 99);
    if clamped == 0 {
        return ms;
    }
    (ms * (100 - clamped as u32)).div_ceil(100)
}

/// Playback rate in basis points (`10_000 = 1.0x`) for a cast phase whose nominal duration is
/// `nominal_ms` and whose true effective duration is `effective_ms`.
///
/// Uses round-to-nearest so scaling `nominal_ms` back by `rate_bp` recovers `effective_ms`
/// cleanly across both faster (`rate_bp > 10_000`) and slower (`rate_bp < 10_000`) overrides,
/// and stays at [`ActivityView::NOMINAL_RATE_BP`] whenever `effective_ms == nominal_ms`.
#[must_use]
pub fn cast_rate_bp(nominal_ms: u32, effective_ms: u32) -> u32 {
    if nominal_ms == 0 || effective_ms == 0 || nominal_ms == effective_ms {
        return ActivityView::NOMINAL_RATE_BP;
    }
    let num = u64::from(nominal_ms) * u64::from(ActivityView::NOMINAL_RATE_BP);
    let den = u64::from(effective_ms);
    ((num + den / 2) / den).clamp(1, u64::from(u32::MAX)) as u32
}

fn working_carried_items(unit: &UnitView) -> impl Iterator<Item = CarriedItem> + '_ {
    unit.items
        .iter()
        .take(rules::INVENTORY_SLOTS)
        .flatten()
        .filter(|item| item.mute_left().is_zero())
        .map(|item| CarriedItem {
            id: item.id,
            level: item.level,
            charges: item.charges.unwrap_or(0),
            passive: true,
            mode: item.mode,
        })
}

fn is_ranged_hero(unit: &UnitView) -> bool {
    unit.hero
        .and_then(crate::hero_def)
        .is_some_and(|def| def.unit.projectile_speed.is_some())
}

/// What the items in `unit`'s working inventory add: muted stacks and the backpack are inert.
#[must_use]
pub fn carried_of(unit: &UnitView) -> Carried {
    carried_bonus(working_carried_items(unit), is_ranged_hero(unit))
}

/// Effective cast-point duration in milliseconds for `inflictor` as cast by `unit`.
///
/// When `unit` is actively in [`ActionPhase::CastPoint`] for `inflictor` and carries a
/// non-nominal `unit.activity.rate_bp` (faster OR slower than `10_000` bp), that rate is treated
/// as the authoritative combined cast-point multiplier emitted by the simulator (covering talent,
/// Scepter, stolen-spell, controlled-neutral, and carried-item reductions without double-counting).
/// When `rate_bp == ActivityView::NOMINAL_RATE_BP` (or outside a matching `CastPoint`, such as
/// synthetic views), falls back to Aghanim's Scepter overrides and carried cast-speed /
/// cast-time-reduction items and enchantments (e.g. Yasha and Kaya, Manic).
#[must_use]
pub fn unit_cast_point_ms(unit: &UnitView, inflictor: Inflictor) -> Option<u32> {
    let raw_nominal = match inflictor {
        Inflictor::Ability(id) => ability_def(id)?.point,
        Inflictor::Item(id) => item_def(id)?.point,
        Inflictor::MapRule(_) => return None,
    };
    if raw_nominal == 0 {
        return Some(0);
    }
    let in_matching_cast_point = unit
        .action
        .is_some_and(|a| a.phase == ActionPhase::CastPoint && a.inflictor == Some(inflictor));
    if in_matching_cast_point
        && unit.activity.rate_bp > 0
        && unit.activity.rate_bp != ActivityView::NOMINAL_RATE_BP
    {
        let num = u64::from(raw_nominal) * u64::from(ActivityView::NOMINAL_RATE_BP);
        let den = u64::from(unit.activity.rate_bp);
        let scaled = (num + den / 2) / den;
        return Some(scaled.clamp(1, u64::from(u32::MAX)) as u32);
    }
    let nominal = match inflictor {
        Inflictor::Ability(AbilityId::ASSASSINATE) if unit.upgrades.scepter => {
            rules::ASSASSINATE_SCEPTER_CAST_POINT_MS
        }
        _ => raw_nominal,
    };
    if nominal == 0 {
        return Some(0);
    }
    let ranged = is_ranged_hero(unit);
    let bag = working_carried_items(unit);
    let neutral_art = unit.neutral.and_then(|n| n.artifact).map(|id| CarriedItem {
        id,
        level: 1,
        charges: 0,
        passive: true,
        mode: None,
    });
    let neutral_ench = unit
        .neutral
        .and_then(|n| n.enchantment)
        .map(|ench| CarriedItem {
            id: ench.item,
            level: ench.level,
            charges: 0,
            passive: true,
            mode: None,
        });
    let carried = carried_bonus(bag.chain(neutral_art).chain(neutral_ench), ranged);
    if carried.cast_speed_pct > 0 || carried.cast_time_reduction_pct > 0 {
        return Some(cast_point_ms_with_reduction(
            nominal,
            carried.cast_speed_pct,
            carried.cast_time_reduction_pct,
        ));
    }
    Some(nominal)
}

/// Canonical remaining ticks in `unit`'s active [`ActionPhase::CastPoint`] at tick `now`,
/// accounting for attack-orb scaling (`Behavior::ATTACK`) and cast-point reductions (e.g.
/// Yasha and Kaya, Manic, talent/buff cast speed).
///
/// Returns `None` when `unit` is not in `ActionPhase::CastPoint` or its cast `inflictor` is
/// withheld (such as an opposing hero's unrevealed spell).
#[must_use]
pub fn cast_ticks_left_at(unit: &UnitView, now: Tick, rate: TickRate) -> Option<Ticks> {
    let action = unit.action.filter(|a| a.phase == ActionPhase::CastPoint)?;
    let inflictor = action.inflictor?;
    let elapsed_beats = action.phase_zero.until(now);
    let is_attack_orb = matches!(inflictor, Inflictor::Ability(id)
        if ability_def(id).is_some_and(|def| def.behavior.has(Behavior::ATTACK)));
    if is_attack_orb {
        let gain = u64::from(attack_gain(unit.attack_speed).max(1));
        let progress = elapsed_beats
            .saturating_mul(gain)
            .div_ceil(Beat::PER_TICK)
            .min(u64::from(u32::MAX)) as u32;
        return phase_ticks_left_at(unit.attack_point, progress, unit.attack_speed, rate);
    }
    let point_ms = unit_cast_point_ms(unit, inflictor)?;
    let progress = elapsed_beats.min(u64::from(u32::MAX)) as u32;
    phase_ticks_left_at(
        GameSpan::from_millis(point_ms),
        progress,
        Fixed::from_int(rules::BASE_ATTACK_SPEED),
        rate,
    )
}

#[cfg(test)]
mod swing_bound_tests {
    use super::*;

    /// Every hero's swing at speeds all over the legal range, below it and above it: the bound a
    /// client works out of the view holds the timer the simulation tells, with at most a tick over.
    #[test]
    fn swing_bound_holds_the_timer_of_a_new_swing_at_every_attack_speed() {
        let points: std::collections::BTreeSet<u32> = crate::HEROES
            .iter()
            .map(|hero| hero.unit.attack_point)
            .collect();
        let past = Fixed::from_int(rules::MAX_ATTACK_SPEED + 50).raw;
        for &base in &points {
            for raw in (0..=past).step_by(211) {
                let speed = Fixed { raw };
                let told = GameSpan::from_millis(attack_duration(base, speed));
                let counted = u64::from(phase_ticks_left(base, 0, speed));
                let bound = swing_ticks_bound(told, speed, TickRate::DOTA);
                assert!(
                    (counted..=counted + 1).contains(&bound),
                    "{base} ms at {speed:?}: {counted} ticks, bound {bound}"
                );
            }
        }
    }

    #[test]
    fn swing_bound_of_an_extreme_attack_point_does_not_overflow() {
        let longest = GameSpan::from_millis(u32::MAX);
        for speed in [Fixed::MIN, Fixed::ZERO, Fixed::ONE, Fixed::MAX] {
            assert!(swing_ticks_bound(longest, speed, TickRate::DOTA) < u64::from(u32::MAX));
        }
    }
}

#[cfg(test)]
mod cast_point_tests {
    use super::*;
    use dotaoss_proto::{
        Angle, Attributes, Beat, EntityId, HeroId, ItemId, ItemView, NeutralEnchantmentView,
        NeutralEquipmentView, SlotId, StatusFlags, Team, UnitActionView, UnitKind, UnitUpgrades,
        Vec2,
    };

    fn sample_lion() -> UnitView {
        UnitView {
            id: EntityId::new(1, 1),
            kind: UnitKind::Hero,
            team: Team::Radiant,
            pos: Vec2::ZERO,
            facing: Angle::default(),
            hp: 600,
            max_hp: 600,
            mana: 300,
            max_mana: 300,
            move_speed: Fixed::from_int(290),
            attack_damage: 50,
            attack_range: Fixed::from_int(600),
            attack_time: GameSpan::from_millis(1700),
            attack_point: GameSpan::from_millis(430),
            attack_speed: Fixed::from_int(115),
            armor: Fixed::ZERO,
            magic_resist: Fixed::from_ratio(25, 100),
            collision: Fixed::from_int(27),
            bound: Fixed::from_int(24),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(HeroId::LION),
            owner: Some(SlotId::of::<0>()),
            level: 1,
            abilities: Vec::new(),
            items: vec![None; rules::INVENTORY_SLOTS],
            effects: Vec::new(),
            attack_damage_min: 50,
            attack_damage_max: 50,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            town_portal: None,
            neutral_creep: None,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            gathering: None,
            lit_for: None,
            forced: None,
            creep_tier: None,
            neutral: None,
            is_illusion: false,
            barriers: Vec::new(),
            activity: ActivityView::default(),
            summoned_by: None,
            template: None,
            objective_ready: None,
            action: None,
            host: None,
            look: 0,
            upgrades: UnitUpgrades::default(),
            own: None,
        }
    }

    #[test]
    fn cast_point_reduction_composes_linear_and_rate_sources() {
        // Yasha and Kaya: +25% cast speed -> 20% reduction -> 0.80x
        assert_eq!(cast_point_ms_with_reduction(500, 25, 0), 400);
        // Manic enchantment: 20% linear cast-time reduction -> 0.80x
        assert_eq!(cast_point_ms_with_reduction(500, 0, 20), 400);
        // Combined Yasha and Kaya (+25% -> 20% red) + Manic (20% red) -> 40% red -> 0.60x
        assert_eq!(cast_point_ms_with_reduction(500, 25, 20), 300);
        // Zero cast point stays zero.
        assert_eq!(cast_point_ms_with_reduction(0, 25, 20), 0);
    }

    #[test]
    fn cast_ticks_left_at_accounts_for_yasha_and_kaya_and_manic_and_withheld_inflictor() {
        let rate = TickRate::DOTA;
        let mut unit = sample_lion();
        unit.action = Some(UnitActionView {
            phase: ActionPhase::CastPoint,
            inflictor: Some(Inflictor::Ability(AbilityId::EARTH_SPIKE)),
            began: Tick::new(10),
            phase_zero: Beat::at(Tick::new(10)),
        });
        let nominal_ms = ability_def(AbilityId::EARTH_SPIKE).expect("def").point;
        assert_eq!(
            unit_cast_point_ms(&unit, Inflictor::Ability(AbilityId::EARTH_SPIKE)),
            Some(nominal_ms)
        );
        let nominal_ticks = cast_ticks_left_at(&unit, Tick::new(10), rate).expect("nominal ticks");

        // Equip Yasha and Kaya -> 0.80x cast point.
        unit.items[0] = Some(ItemView {
            id: ItemId::YASHA_AND_KAYA,
            level: 1,
            charges: None,
            mode: None,
            aim: None,
            owner: SlotId::of::<0>(),
            dispenser: None,
            rune: None,
            expires_in: None,
            on: None,
            own: None,
        });
        let ynk_ms =
            unit_cast_point_ms(&unit, Inflictor::Ability(AbilityId::EARTH_SPIKE)).expect("ynk");
        assert_eq!(ynk_ms, cast_point_ms_with_reduction(nominal_ms, 25, 0));
        let ynk_ticks = cast_ticks_left_at(&unit, Tick::new(10), rate).expect("ynk ticks");
        assert!(
            ynk_ticks < nominal_ticks,
            "Yasha and Kaya must shorten cast ticks left"
        );

        // Add Manic neutral enchantment (item_enhancement_manic = ItemId(229)) -> 0.60x cast point.
        unit.neutral = Some(NeutralEquipmentView {
            artifact: None,
            enchantment: Some(NeutralEnchantmentView {
                item: ItemId(229),
                level: 1,
            }),
            own: None,
        });
        let both_ms =
            unit_cast_point_ms(&unit, Inflictor::Ability(AbilityId::EARTH_SPIKE)).expect("both");
        assert_eq!(both_ms, cast_point_ms_with_reduction(nominal_ms, 25, 20));
        let both_ticks = cast_ticks_left_at(&unit, Tick::new(10), rate).expect("both ticks");
        assert!(
            both_ticks < ynk_ticks,
            "Manic + Yasha and Kaya must shorten further"
        );

        // Withheld enemy inflictor returns None (client must not fabricate remaining ticks).
        unit.action = Some(UnitActionView {
            phase: ActionPhase::CastPoint,
            inflictor: None,
            began: Tick::new(10),
            phase_zero: Beat::at(Tick::new(10)),
        });
        assert_eq!(cast_ticks_left_at(&unit, Tick::new(12), rate), None);
    }

    #[test]
    fn unit_cast_point_ms_respects_faster_and_slower_rate_bp_without_double_counting_items() {
        let rate = TickRate::DOTA;
        let inflictor = Inflictor::Ability(AbilityId::EARTH_SPIKE);
        let nominal_ms = ability_def(AbilityId::EARTH_SPIKE).expect("def").point;
        assert!(nominal_ms > 0);

        let mut unit = sample_lion();
        unit.items[0] = Some(ItemView {
            id: ItemId::YASHA_AND_KAYA,
            level: 1,
            charges: None,
            mode: None,
            aim: None,
            owner: SlotId::of::<0>(),
            dispenser: None,
            rune: None,
            expires_in: None,
            on: None,
            own: None,
        });
        unit.action = Some(UnitActionView {
            phase: ActionPhase::CastPoint,
            inflictor: Some(inflictor),
            began: Tick::new(10),
            phase_zero: Beat::at(Tick::new(10)),
        });

        // Faster combined rate_bp (e.g. talent + YnK producing 150 ms effective cast point):
        // unit_cast_point_ms must decode 150 ms directly without re-applying YnK.
        unit.activity.rate_bp = cast_rate_bp(nominal_ms, 150);
        assert_eq!(unit_cast_point_ms(&unit, inflictor), Some(150));
        assert_eq!(
            cast_ticks_left_at(&unit, Tick::new(10), rate),
            phase_ticks_left_at(
                GameSpan::from_millis(150),
                0,
                Fixed::from_int(rules::BASE_ATTACK_SPEED),
                rate,
            )
        );

        // Slower rate_bp (< 10_000, e.g. longer cast point override -> 2x nominal):
        let slower_ms = nominal_ms * 2;
        unit.activity.rate_bp = cast_rate_bp(nominal_ms, slower_ms);
        assert!(unit.activity.rate_bp < ActivityView::NOMINAL_RATE_BP);
        assert_eq!(unit_cast_point_ms(&unit, inflictor), Some(slower_ms));
        assert_eq!(
            cast_ticks_left_at(&unit, Tick::new(10), rate),
            phase_ticks_left_at(
                GameSpan::from_millis(slower_ms),
                0,
                Fixed::from_int(rules::BASE_ATTACK_SPEED),
                rate,
            )
        );

        // Outside CastPoint, move-speed / attack-speed rate_bp must NOT distort cast-point queries.
        unit.action = None;
        unit.activity.rate_bp = 19_000;
        assert_eq!(
            unit_cast_point_ms(&unit, inflictor),
            Some(cast_point_ms_with_reduction(nominal_ms, 25, 0))
        );
    }
}
