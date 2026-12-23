//! How long a modifier holds: what status resistance and amplification make of the duration it was given.

use dotaoss_core::{Damage, ModifierKind, Resist};
use dotaoss_proto::Period;

use crate::engine::Entity;
use crate::game::systems::cadence::last_beat;
use crate::game::{Modifier, Stats, Table, World};

use super::{ApplyCtx, BkbRule, SrRule};

/// What a periodic modifier whose `amount` is its whole damage pays on the beat at `elapsed`:
/// the damage due evenly over its ticks through `elapsed`, less what the beat before had paid,
/// so the beats lose no fraction and the last one, at its end, pays the tail no beat reached.
pub(super) fn exact_total_beat(
    modifier: &Modifier,
    elapsed: u32,
    period: Period,
    amount: Damage,
) -> Damage {
    let full = modifier.ticks_total.unwrap_or(elapsed).max(1);
    let paid_before = last_beat(elapsed.saturating_sub(1), period);
    amount.slice(
        i64::from(paid_before.min(full)),
        i64::from(elapsed.min(full)),
        i64::from(full),
    )
}

/// What an effect's row says about its duration; an effect with no row is scaled.
fn policy_of(kind: ModifierKind) -> Resist {
    dotaoss_core::effect_def(kind.effect_id()).map_or(Resist::Scaled, |def| def.resist)
}

/// How long a disable or slow holds on an entity after its status
/// resistance. Every other kind is left as it is.
///
/// Use this to calculate a shared timer or a duration needed outside modifier
/// admission. A modifier carrying the result must keep that resolved duration.
pub fn resisted_ticks(stats: &Table<Stats>, on: Entity, kind: ModifierKind, ticks: u32) -> u32 {
    resisted_with_amp(stats.get(on), kind, ticks, 0)
}

/// Applies target Status Resistance (including negative SR) and attacker Debuff Amp
/// multiplicatively: `ticks * (1 - SR) * (1 + DA)`.
pub fn resisted_with_amp(
    stats: Option<&Stats>,
    kind: ModifierKind,
    ticks: u32,
    debuff_amp_pct: i32,
) -> u32 {
    if crate::game::modifier_is_harmful(kind) {
        resisted_with_terror(policy_of(kind), stats, ticks, debuff_amp_pct, 0)
    } else {
        ticks
    }
}

fn resisted_with_terror(
    policy: Resist,
    stats: Option<&Stats>,
    ticks: u32,
    debuff_amp_pct: i32,
    terror_bp: i32,
) -> u32 {
    let status_resist_bp = stats.map_or(-terror_bp, |stats| stats.status_resist_bp - terror_bp);
    dotaoss_core::resist::resisted_ticks(policy, status_resist_bp, debuff_amp_pct, ticks)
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

    /// How long a harmful `kind` that `source` puts on `on` holds there for `ticks`: the wearer's
    /// status resistance less the caster's terror, the caster's debuff amplification (and a reflected one),
    /// then Prickly. A fixed effect holds for `ticks`. Whoever fires a sub-effect later asks this for it then.
    pub(in crate::game::systems) fn resisted_ticks_on(
        &self,
        on: Entity,
        source: Option<Entity>,
        kind: ModifierKind,
        ticks: u32,
    ) -> u32 {
        let policy = policy_of(kind);
        if policy == Resist::Fixed {
            return ticks;
        }
        let mut amp = source
            .and_then(|s| self.stats.get(s))
            .map_or(0, |st| st.debuff_amp_pct);
        if self.item_wave_c.reflecting && source != Some(on) {
            amp += i32::from(self.item_wave_c.reflect_debuff_amp_pct);
        }
        let terror = source
            .filter(|&source| source != on)
            .map_or(0, |source| self.terror_resistance_bp(on, source));
        let adjusted = resisted_with_terror(policy, self.stats.get(on), ticks, amp, terror);
        match source
            .filter(|&source| source != on && self.alive(source) && self.foes(source, on))
            .map(|source| self.prickly_amp_milli(source, on))
        {
            Some(prickly_milli) if prickly_milli > 0 => {
                ((u64::from(adjusted) * u64::from(100_000 + prickly_milli as u32) + 50_000)
                    / 100_000)
                    .clamp(1, u64::from(u32::MAX)) as u32
            }
            _ => adjusted,
        }
    }

    pub(in crate::game::systems) fn adjust_modifier_duration(
        &self,
        on: Entity,
        modifier: &mut Modifier,
    ) {
        if modifier.fixed_duration() {
            return;
        }
        let Some(ticks) = modifier.ticks_left.get() else {
            return;
        };
        if modifier.is_hostile() {
            modifier.ticks_left = crate::game::OptTicks::some(self.resisted_ticks_on(
                on,
                modifier.source,
                modifier.kind,
                ticks,
            ));
            return;
        }
        if let Some(src) = modifier.source
            && self.team.get(src) == self.team.get(on)
        {
            let amp_pct = self.encore_buff_amp_pct(src) + self.curiosity_buff_amp_pct(src);
            if amp_pct > 0 {
                let amplify =
                    |ticks: u32| ((u64::from(ticks) * (100 + amp_pct as u64)) / 100).max(1) as u32;
                modifier.ticks_left = crate::game::OptTicks::some(amplify(ticks));
                modifier.ticks_total =
                    crate::game::OptTicks::from_option(modifier.ticks_total.map(amplify));
            }
        }
    }
}
