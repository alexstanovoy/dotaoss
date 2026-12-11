//! How long a modifier holds: status resistance, debuff amplification and the periodic beats they shorten.

use bota_core::{Damage, ModifierKind, rules};

use crate::engine::Entity;
use crate::game::{Modifier, Stats, Table, World};

use super::{ApplyCtx, BkbRule, SrRule};

/// Whether a modifier's duration is scaled by status resistance (false for Cyclone, Banish, and
/// other effects with `ignore_status_resistance`). Periodic DoTs compress tick intervals when
/// shortened so total ticks and total damage are preserved.
fn shortened_by_resistance(kind: ModifierKind) -> bool {
    !bota_core::effect_def(kind.effect_id()).is_some_and(|d| d.ignore_status_resistance)
}

fn scale_dot_period(interval: u16, base_ticks: u32, new_ticks: u32) -> u16 {
    ((u64::from(interval) * u64::from(new_ticks)) / u64::from(base_ticks).max(1))
        .clamp(1, u64::from(u16::MAX)) as u16
}

fn compress_dot_period(modifier: &mut Modifier, base_ticks: u32, new_ticks: u32) {
    if super::super::hoodwink::pays_whole_total(modifier) {
        return;
    }
    match &mut modifier.kind {
        ModifierKind::Periodic {
            effect,
            interval_ticks,
            is_heal: false,
            ..
        } if !bota_core::keeps_dot_interval(*effect) => {
            *interval_ticks = scale_dot_period(*interval_ticks, base_ticks, new_ticks);
        }
        ModifierKind::ShadowStrike { interval_ticks, .. } => {
            *interval_ticks = scale_dot_period(*interval_ticks, base_ticks, new_ticks);
        }
        ModifierKind::ThunderStrike {
            interval_ticks,
            next_strike_in,
            ..
        } => {
            *interval_ticks = scale_dot_period(*interval_ticks, base_ticks, new_ticks);
            *next_strike_in = scale_dot_period(*next_strike_in, base_ticks, new_ticks);
        }
        _ => {}
    }
}

/// What a periodic modifier whose `amount` is its whole damage pays on the beat at `elapsed`:
/// the damage due evenly over its ticks through `elapsed`, less what the beat before had paid,
/// so the beats lose no fraction and the last one, at its end, pays the tail no beat reached.
pub(super) fn exact_total_beat(
    modifier: &Modifier,
    elapsed: u32,
    interval: u32,
    amount: Damage,
) -> Damage {
    let full = modifier.ticks_total.unwrap_or(elapsed).max(1);
    let paid_before = elapsed.saturating_sub(1) / interval * interval;
    amount.slice(
        i64::from(paid_before.min(full)),
        i64::from(elapsed.min(full)),
        i64::from(full),
    )
}

/// How long a disable or slow holds on an entity after its status
/// resistance. Every other kind is left as it is.
///
/// Use this to calculate a shared timer or a duration needed outside modifier
/// admission. A modifier carrying the result must keep that resolved duration.
pub fn resisted_ticks(stats: &Table<Stats>, on: Entity, kind: ModifierKind, ticks: u32) -> u32 {
    resisted_by(stats.get(on), kind, ticks)
}

/// How long a disable or slow holds on a bearer of `stats` (none: no
/// resistance), as [`resisted_ticks`] tells.
pub fn resisted_by(stats: Option<&Stats>, kind: ModifierKind, ticks: u32) -> u32 {
    resisted_with_amp(stats, kind, ticks, 0)
}

/// Applies target Status Resistance (including negative SR) and attacker Debuff Amp
/// multiplicatively: `ticks * (1 - SR) * (1 + DA)`.
pub fn resisted_with_amp(
    stats: Option<&Stats>,
    kind: ModifierKind,
    ticks: u32,
    debuff_amp_pct: i32,
) -> u32 {
    if crate::game::modifier_is_harmful(kind) && shortened_by_resistance(kind) {
        resisted_with_terror(stats, ticks, debuff_amp_pct, 0)
    } else {
        ticks
    }
}

fn resisted_with_terror(
    stats: Option<&Stats>,
    ticks: u32,
    debuff_amp_pct: i32,
    terror_bp: i32,
) -> u32 {
    let resist = stats
        .map_or(-terror_bp, |stats| stats.status_resist_bp - terror_bp)
        .clamp(-rules::NOMINAL_BP, rules::NOMINAL_BP - 1);
    let kept = i64::from(ticks)
        * i64::from(rules::NOMINAL_BP - resist)
        * i64::from((100 + debuff_amp_pct).max(1))
        / (i64::from(rules::NOMINAL_BP) * 100);
    kept.max(1) as u32
}

impl World {
    /// Applies a modifier with its normal timer and immunity rules.
    pub fn put_modifier(
        &mut self,
        target: Entity,
        modifier: impl Into<crate::game::ModifierWithExtra>,
    ) {
        self.apply_modifier(
            ApplyCtx {
                target,
                resistance: SrRule::Apply,
                immunity: BkbRule::Dormant,
            },
            modifier,
        );
    }

    pub(in crate::game::systems) fn adjust_modifier_duration(
        &self,
        on: Entity,
        modifier: &mut Modifier,
    ) {
        if modifier.fixed_duration() {
            return;
        }
        if let Some(ticks) = modifier.ticks_left {
            let mut ticks = ticks;
            if !modifier.is_hostile()
                && let Some(src) = modifier.source
                && self.team.get(src) == self.team.get(on)
            {
                let amp_pct = self.encore_buff_amp_pct(src) + self.curiosity_buff_amp_pct(src);
                if amp_pct > 0 {
                    ticks = ((u64::from(ticks) * (100 + amp_pct as u64)) / 100).max(1) as u32;
                    if let Some(total) = modifier.ticks_total {
                        modifier.ticks_total =
                            Some(((u64::from(total) * (100 + amp_pct as u64)) / 100).max(1) as u32);
                    }
                }
            }
            if !modifier.is_hostile()
                || modifier.ignore_sr()
                || !shortened_by_resistance(modifier.kind)
            {
                modifier.ticks_left = Some(ticks);
                return;
            }
            let mut amp = modifier
                .source
                .and_then(|s| self.stats.get(s))
                .map_or(0, |st| st.debuff_amp_pct);
            if self.item_wave_c.reflecting && modifier.source != Some(on) {
                amp += i32::from(self.item_wave_c.reflect_debuff_amp_pct);
            }
            let terror = modifier
                .source
                .filter(|&source| source != on)
                .map_or(0, |source| self.terror_resistance_bp(on, source));
            let mut adjusted = resisted_with_terror(self.stats.get(on), ticks, amp, terror);
            if let Some(src) = modifier.source.filter(|&source| source != on) {
                let prickly_milli = self.prickly_amp_milli(src, on);
                if prickly_milli > 0 {
                    adjusted = ((u64::from(adjusted) * u64::from(100_000 + prickly_milli as u32)
                        + 50_000)
                        / 100_000)
                        .clamp(1, u64::from(u32::MAX)) as u32;
                }
            }
            if adjusted < ticks {
                compress_dot_period(modifier, ticks, adjusted);
            }
            modifier.ticks_left = Some(adjusted);
        }
    }
}
