//! Anti-Mage: Mana Break, Blink, Counterspell, Mana Void, and innate Persecutor.

use dotaoss_core::heroes::antimage::data::ANTIMAGE_MANA_BREAK_V as MB_V;
use dotaoss_core::{BonusRef, Damage, Dec, kind_def, rules};
use dotaoss_proto::{AbilityId, EffectId, Fixed, Inflictor, UnitKind};

use crate::engine::{Entity, Table};
use crate::game::systems::hitting::HitTrigger;
use crate::game::{AbilityBook, Hit, Illusion, Mana, ModifierTable};

pub const MAX_COUNTERSPELL_ILLUSIONS: usize = 8;

/// Evaluates an Anti-Mage Mana Break `Lv` entry with the owner's talents and Scepter.
pub fn mana_break_value(
    lv: &dotaoss_core::Lv,
    idx: usize,
    book: Option<&AbilityBook>,
    scepter: bool,
) -> Dec {
    Dec::edda_at(lv.ranks(), idx, |rank| {
        lv.held(rank, |bonus| match bonus {
            BonusRef::Talent { key, .. } => book.is_some_and(|b| b.has_talent_key(key)),
            BonusRef::Scepter => scepter,
            _ => false,
        })
    })
}

/// Computes Mana Break's actual mana burned and folded attack bonus damage.
#[allow(
    clippy::too_many_arguments,
    reason = "strike context passes borrowed world tables directly"
)]
pub fn mana_break_burn_and_bonus(
    idx: usize,
    book: Option<&AbilityBook>,
    scepter: bool,
    empowered: bool,
    illusion_dealt_bp: Option<i32>,
    max_mana: Fixed,
    cur_mana: Fixed,
    loss_rate_bp: i32,
) -> (Fixed, Damage) {
    let flat = Fixed::from_int(mana_break_value(&MB_V.mana_per_hit, idx, book, scepter).trunc());
    let mut pct_milli = mana_break_value(&MB_V.mana_per_hit_pct, idx, book, scepter).0;
    if empowered {
        pct_milli += mana_break_value(&MB_V.empowered_max_burn_pct, idx, book, scepter).0;
    }
    let pct_burn = Fixed {
        raw: (i64::from(max_mana.raw) * i64::from(pct_milli) / 100_000) as i32,
    };
    let mut burn = flat + pct_burn;
    if illusion_dealt_bp.is_some() {
        let ill_pct =
            i64::from(mana_break_value(&MB_V.illusion_percentage, idx, book, scepter).trunc());
        burn = Fixed {
            raw: (i64::from(burn.raw) * ill_pct / 100) as i32,
        };
    }
    let actual = super::applied::mana_loss_after(burn, loss_rate_bp).min(cur_mana);
    if actual <= Fixed::ZERO {
        return (Fixed::ZERO, Damage::ZERO);
    }
    let dmg_pct = mana_break_value(&MB_V.percent_damage_per_burn, idx, book, scepter).trunc();
    let dmg = actual.scale_pct(dmg_pct).to_int();
    let bonus = if dmg <= 0 {
        Damage::ZERO
    } else if let Some(dealt_bp) = illusion_dealt_bp.filter(|&bp| bp > 0) {
        Damage::whole(dmg).ratio(i64::from(rules::NOMINAL_BP), i64::from(dealt_bp))
    } else {
        Damage::whole(dmg)
    };
    (actual, bonus)
}

fn consume_empowered_mana_break(
    by: Entity,
    target: Entity,
    idx: usize,
    book: Option<&AbilityBook>,
    scepter: bool,
    modifiers: &mut ModifierTable,
    triggers: &mut Vec<HitTrigger>,
) -> bool {
    let Some(pos) = modifiers.get(by).and_then(|mods| {
        mods.iter().enumerate().find_map(|(i, h)| {
            (h.ticks_left != Some(0) && h.kind.effect_id() == EffectId::EMPOWERED_MANA_BREAK)
                .then_some(i)
        })
    }) else {
        return false;
    };
    modifiers.remove_at(by, pos);
    let debuff_ticks = dotaoss_core::ticks_of_ms(
        mana_break_value(
            &MB_V.empowered_mana_break_debuff_duration,
            idx,
            book,
            scepter,
        )
        .0,
    );
    triggers.push(HitTrigger::ManaBreakEmpowered {
        attacker: by,
        target,
        debuff_ticks,
    });
    true
}

/// Folds Anti-Mage's Mana Break burn and bonus physical damage into an attack strike.
#[allow(
    clippy::too_many_arguments,
    reason = "strike context passes borrowed world tables directly"
)]
pub(crate) fn apply_antimage_mana_break(
    blow: &mut Hit,
    foe: bool,
    kind: Option<UnitKind>,
    max_mana: Fixed,
    mana_loss_rate_bp: i32,
    spell_immune: bool,
    abilities: &Table<AbilityBook>,
    illusion: &Table<Illusion>,
    mana: &mut Table<Mana>,
    modifiers: &mut ModifierTable,
    triggers: &mut Vec<HitTrigger>,
    has_scepter: impl FnOnce(Entity) -> bool,
) {
    if !blow.attack
        || blow.removal
        || !foe
        || blow.inflictor() == Some(Inflictor::Ability(AbilityId::HEADSHOT))
        || kind.is_some_and(|k| kind_def(k).structure || k == UnitKind::Ward)
    {
        return;
    }
    let Some(by) = blow.source else { return };
    let src = illusion.get(by).map_or(by, |i| i.owner());
    let mb_lvl = abilities
        .get(by)
        .and_then(|b| {
            b.active_entries()
                .find(|(_, s)| s.id == AbilityId::MANA_BREAK)
        })
        .map_or(0, |(_, s)| s.level);
    if mb_lvl == 0
        || modifiers.get(by).is_some_and(crate::game::has_break)
        || max_mana <= Fixed::ZERO
    {
        return;
    }
    let Some(cur_mana) = mana.get(blow.target).map(|m| m.mana) else {
        return;
    };
    let idx = usize::from(mb_lvl - 1);
    let scepter = has_scepter(src);
    let book = abilities.get(src);
    let empowered =
        consume_empowered_mana_break(by, blow.target, idx, book, scepter, modifiers, triggers);
    if spell_immune {
        return;
    }
    let (actual, bonus) = mana_break_burn_and_bonus(
        idx,
        book,
        scepter,
        empowered,
        illusion.get(by).map(|il| il.dealt_bp),
        max_mana,
        cur_mana,
        mana_loss_rate_bp,
    );
    if actual <= Fixed::ZERO {
        return;
    }
    if let Some(pool) = mana.get_mut(blow.target) {
        pool.mana = (pool.mana - actual).max(Fixed::ZERO);
    }
    triggers.push(HitTrigger::AbilityProc {
        ability: AbilityId::MANA_BREAK,
        carrier: by,
        target: Some(blow.target),
    });
    blow.amount = blow.amount.saturating_add(bonus);
}

impl crate::game::World {
    /// Applies Anti-Mage's Scepter Empowered Mana Break debuff after an attack consumes the buff.
    pub(crate) fn apply_empowered_mana_break_debuff(
        &mut self,
        attacker: Entity,
        target: Entity,
        debuff_ticks: u32,
    ) {
        self.ensure_stats(attacker);
        if debuff_ticks > 0 && self.alive(target) {
            let lock = dotaoss_core::ModifierKind::stat_mod(
                EffectId::EMPOWERED_MANA_BREAK_DEBUFF,
                dotaoss_core::StatDelta::ZERO,
                dotaoss_core::ModFlags::NONE,
            );
            self.lay_stat_mod(target, lock, attacker, AbilityId::MANA_BREAK, debuff_ticks);
        }
    }
}
