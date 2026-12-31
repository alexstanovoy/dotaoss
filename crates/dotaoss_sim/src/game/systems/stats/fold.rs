//! Folding what is on a unit, its modifiers and what is applied to it, into its stat block.

use dotaoss_core::heroes::alchemist::data::ALCHEMIST_GOBLINS_GREED_V;
use dotaoss_core::heroes::bristleback::data::BRISTLEBACK_VISCOUS_NASAL_GOO_V;
use dotaoss_core::heroes::snapfire::data::SNAPFIRE_LIL_SHREDDER_V;
use dotaoss_core::{
    AMPLIFY_DAMAGE_PCT, AMPLIFY_SPELL_AMP_BP, Buff, HASTE_RUNE_SPEED, INVISIBILITY_FADE_TICKS,
    ModifierKind, NeutralAbility, Odds, Stat, cut_rate, item_def, percent_to_bp, rules, spell_buff,
};
use dotaoss_proto::{EffectId, Fixed, ItemId, ModifierSpec};

use crate::game::{
    AppliedModifiers, Entity, MAX_COMBINED_MODIFIER_SCALE, Modifier, Modifiers, Stats, disabled_in,
};

use super::super::grenade::grenade_of;
use super::flags::{apply_presence_flags, apply_states, banish_out_of_world, hide_body};
use super::speed::scaled;
use super::{
    BatPlan, StatCurve, StatsCx, Sums, Wearer, add_flat_armor, add_magic_resist_pct, held_elapsed,
    kept, let_more_magic_through, scale_restoration, scaled_bp,
};

#[allow(clippy::too_many_arguments)]
pub fn add_modifiers<'a>(
    now: &mut Stats,
    bat: &mut BatPlan,
    sums: &mut Sums,
    working: impl Iterator<Item = &'a Modifier>,
    wearer: Wearer,
    entity: Entity,
    cx: &StatsCx<'_>,
) {
    let (modifiers, abilities, teams) = (cx.modifiers, cx.abilities, cx.team);
    let mut asleep = false;
    for held in working {
        let as_before = now.attack_speed;
        if held.flags.has(crate::game::ModifierFlags::HASTED) {
            sums.min_pace_floor = sums.min_pace_floor.max(HASTE_RUNE_SPEED);
        }
        let extra = modifiers.extra(held);
        sums.pace.change_bp(extra.move_speed_bp);
        if extra.magic_resist_bp != 0 {
            let resist_bp = kept(wearer.illusion, i32::from(extra.magic_resist_bp));
            add_magic_resistance(now, resist_bp, false);
        }
        sums.extra_regen.hp += extra.hp_regen;
        now.attack_speed += extra.attack_speed_flat;
        now.move_speed += sums.pace.flat_value(extra.move_speed_flat);
        let effect = held.effect_id();
        if dotaoss_core::effect_def(effect).is_some_and(|def| def.true_sight_target)
            && let Some(side) =
                super::super::visibility::effect_caster_team(held, teams, cx.entities)
        {
            now.target_reveal.add(side);
        }
        if dotaoss_core::item_modifier(held.kind).is_some_and(|item| item.reveals_invis)
            && let Some(side) =
                super::super::visibility::effect_caster_team(held, teams, cx.entities)
        {
            now.target_detected.add(side);
        }
        match effect {
            EffectId::SONG_OF_THE_SIREN => asleep = true,
            EffectId::NAGA_EELSKIN => {
                let milli_pct = modifiers.cached_radius(held).unwrap_or(0).clamp(0, 100_000) as u32;
                now.evasion = now
                    .evasion
                    .or(Odds::parts(milli_pct * (Odds::WHOLE / 100_000)));
            }
            EffectId::INK_TRAIL_DEBUFF => {
                if let Some(&side) = held.source.and_then(|s| teams.get(s)) {
                    now.target_reveal.add(side);
                }
            }
            EffectId::PACK_HUNTER_MARKED => {
                if let ModifierKind::PackHunterMark { side, .. } = held.kind {
                    now.target_reveal.add(side);
                }
            }
            EffectId::LYCAN_WOLF => {
                if let Some(source) = held.source {
                    bat.lycan_cuts += usize::from(
                        abilities
                            .get(source)
                            .is_some_and(|b| b.has_talent_key("special_bonus_unique_lycan_2")),
                    );
                }
            }
            EffectId::CURIOSITY => {
                if let ModifierKind::Stacks { stacks, .. } = held.kind {
                    let (damage, aoe, amp_milli) =
                        super::super::rubick_curiosity::curiosity_bonuses(
                            stacks,
                            abilities.get(entity),
                        );
                    now.damage += damage;
                    now.aoe_bonus += aoe;
                    now.debuff_amp_pct += amp_milli / 1000;
                }
            }
            _ => {}
        }
        if let Some((hp, mana)) =
            super::super::necrophos::reapers_scythe_bonus_regen(held, modifiers)
        {
            sums.extra_regen.hp += hp;
            sums.extra_regen.mana += mana;
        }
        apply_states(now, sums, held.kind.held_states());
        fold_modifier(now, bat, sums, held, wearer, modifiers);
        if held.is_hostile() && now.attack_speed < as_before {
            sums.enemy_as_slow += as_before - now.attack_speed;
            now.attack_speed = as_before;
        }
    }
    now.song_sleep_only = asleep && !now.invulnerable && !now.out_of_world;
    now.invulnerable |= asleep;
}

fn fold_modifier(
    now: &mut Stats,
    bat: &mut BatPlan,
    sums: &mut Sums,
    held: &Modifier,
    wearer: Wearer,
    modifiers: &crate::game::ModifierTable,
) {
    match held.kind {
        ModifierKind::Spell {
            ability: NeutralAbility::Purge,
            amount,
            ..
        } => sums.pace.change(-i32::from(amount).min(100)),
        ModifierKind::Spell { ability, level, .. } => {
            if let Some(buff) = spell_buff(ability) {
                add_buff(now, sums, &buff, level, wearer, false);
            }
        }
        ModifierKind::ItemBuff { item, .. } => {
            let template = crate::game::checked_item_modifier(held.kind);
            if let Some((mut buff, level)) = held.kind.stat_buff_for(!wearer.counts_as_melee) {
                if item == dotaoss_core::HELM_OF_THE_HIVEMIND {
                    for (_, ranks) in buff
                        .stats
                        .iter_mut()
                        .filter(|(stat, _)| *stat == Stat::CastRangeBonus)
                    {
                        *ranks = ranks.map(|bonus| bonus * wearer.artifact_potency / 100);
                    }
                }
                if let Some(potency) = modifiers.cached_radius(held)
                    && let Some(def) = item_def(item)
                    && def.curio_scaled("heal_reduce")
                {
                    let cut_bp = def.curio_value_bp("heal_reduce", potency);
                    sums.add_restoration_mod(-cut_bp.clamp(0, rules::NOMINAL_BP));
                    for (_, ranks) in buff
                        .stats
                        .iter_mut()
                        .filter(|(stat, _)| *stat == Stat::RestorationCutPct)
                    {
                        *ranks = [0; 4];
                    }
                }
                if let StatCurve::LinearFade { fade_ticks } = StatCurve::of(held) {
                    sums.pace.change_fraction(dotaoss_core::faded(
                        Fixed::from_int(buff.get(Stat::MovePct, level)),
                        held.ticks_left.unwrap_or_default(),
                        u32::from(fade_ticks),
                    ));
                    for (_, ranks) in buff
                        .stats
                        .iter_mut()
                        .filter(|(stat, _)| *stat == Stat::MovePct)
                    {
                        *ranks = [0; 4];
                    }
                }
                add_buff(
                    now,
                    sums,
                    &buff,
                    level,
                    wearer,
                    template.is_some_and(|t| t.debuff_immune),
                );
            }
            if let Some(template) = template {
                if let Some(delta) = template.delta {
                    add_stat_delta(
                        now,
                        sums,
                        delta,
                        dotaoss_core::ModFlags::NONE,
                        template.debuff_immune,
                        wearer,
                    );
                }
                apply_presence_flags(now, sums, template.flags);
                if template.temp_mana > 0 {
                    let made = match modifiers.extra(held).runtime {
                        Some(crate::game::ModifierRuntime::ManaRoom(room)) => room,
                        _ => Fixed::ZERO,
                    };
                    now.temp_mana_room = Some(now.temp_mana_room.unwrap_or(Fixed::ZERO) + made);
                }
            }
            match super::super::restoration::effect(held, modifiers) {
                Some(super::super::restoration::Effect::Cut(pct)) => {
                    sums.add_restoration_mod(-(pct.clamp(0, 100) * rules::NOMINAL_BP / 100));
                }
                Some(super::super::restoration::Effect::Redirect { pct, .. }) => {
                    sums.restoration_redirect_pct =
                        sums.restoration_redirect_pct.saturating_add(pct);
                }
                None => {}
            }
        }
        ModifierKind::StatBuff { .. } => {
            if let Some((buff, level)) = modifiers.stat_buff(held) {
                add_buff(now, sums, &buff, level, wearer, false);
            }
        }
        ModifierKind::Track { damage_amp_pct, .. } => {
            sums.incoming_damage_bp += i32::from(damage_amp_pct) * 100;
        }
        ModifierKind::StatMod { effect, flags, .. } => {
            let mut delta = modifiers.delta(held);
            if effect == EffectId::WITHERING_MIST
                && let Some(most) = modifiers.cached_radius(held)
            {
                let kept = [-i32::from(delta.heal_amp_pct), most];
                let laying = dotaoss_core::Laying::unbonused(0)
                    .with_kept(&kept)
                    .with_wearer_health(wearer.health_fraction);
                let cut = crate::game::World::effect_stat(effect, &laying);
                sums.add_restoration_mod(-cut.restoration_cut_bp);
                delta.heal_amp_pct = 0;
            }
            if let Some(armor) = super::super::vengefulspirit::stolen_armor(held, modifiers) {
                add_flat_armor(now, sums, wearer.illusion, armor);
            }
            if dotaoss_core::amplifies_heals_alone(effect) {
                sums.add_heal_amp(i32::from(std::mem::take(&mut delta.heal_amp_pct)));
            }
            fold_stat_mod(
                now,
                bat,
                sums,
                held,
                effect,
                delta,
                flags,
                modifiers.runtime(held),
                wearer,
            );
        }
        ModifierKind::Periodic { effect, flags, .. } => {
            let mut delta = modifiers.delta(held);
            if dotaoss_core::effect_def(effect).is_some_and(|row| row.hit_time_incoming_damage) {
                delta.incoming_damage_bp = 0;
            }
            if matches!(StatCurve::of(held), StatCurve::LinearFade { .. }) {
                let kept = [i32::from(delta.move_speed_pct())];
                let laying = dotaoss_core::Laying::unbonused(0)
                    .with_kept(&kept)
                    .with_age(held_elapsed(held), held.ticks_total.unwrap_or_default());
                delta.move_speed_bp = 0;
                sums.pace
                    .change_fraction(crate::game::World::effect_stat(effect, &laying).pace);
            }
            add_stat_delta(
                now,
                sums,
                delta,
                flags,
                held.kind
                    .held_states()
                    .contains(dotaoss_core::State::DEBUFF_IMMUNE),
                wearer,
            );
        }
        ModifierKind::Stacks { effect, stacks, .. } => {
            let per_stack = modifiers.delta(held);
            if !(wearer.broken
                && dotaoss_core::effect_def(effect).is_some_and(|row| {
                    row.break_policy == dotaoss_core::BreakPolicy::SuppressEffect
                }))
            {
                let mut scaled = per_stack.scaled(stacks);
                if dotaoss_core::effect_def(effect).is_some_and(|row| row.hit_time_incoming_damage)
                {
                    scaled.incoming_damage_bp = 0;
                }
                if effect == EffectId::TAILWIND {
                    let kept = [i32::from(per_stack.move_speed_pct())];
                    let laying = dotaoss_core::Laying::unbonused(0)
                        .with_stacks(stacks)
                        .with_kept(&kept)
                        .with_age(held_elapsed(held), held.ticks_total.unwrap_or_default());
                    scaled.move_speed_bp = 0;
                    sums.pace.fractional_pct +=
                        crate::game::World::effect_stat(effect, &laying).pace;
                }
                if effect == EffectId::MELTING_STRIKE {
                    let each = modifiers.cached_radius(held);
                    let laying = dotaoss_core::Laying::unbonused(0)
                        .with_stacks(stacks)
                        .with_kept(each.as_slice());
                    scaled.armor_tenths = 0;
                    let armor = crate::game::World::effect_stat(effect, &laying).armor;
                    add_flat_armor(now, sums, wearer.illusion, armor);
                }
                if effect == EffectId::BRISTLEBACK_VISCOUS_NASAL_GOO && stacks > 0 {
                    scaled.armor_tenths =
                        scaled.armor_tenths.saturating_add(per_stack.armor_tenths);
                    let base_slow = BRISTLEBACK_VISCOUS_NASAL_GOO_V.base_move_slow.first().int();
                    scaled.move_speed_bp = scaled.move_speed_bp.saturating_sub(percent_to_bp(
                        base_slow.clamp(0, i32::from(i16::MAX)) as i16,
                    ));
                }
                add_stat_delta(
                    now,
                    sums,
                    scaled,
                    dotaoss_core::ModFlags::NONE,
                    held.kind
                        .held_states()
                        .contains(dotaoss_core::State::DEBUFF_IMMUNE),
                    wearer,
                );
            }
            if effect == EffectId::OVERPOWER || (effect == EffectId::ELECTRIC_RAVE && stacks > 0) {
                let stat = crate::game::World::effect_stat(
                    effect,
                    &dotaoss_core::Laying::unbonused(0).with_stacks(stacks),
                );
                now.attack_speed +=
                    Fixed::from_int(i32::from(stat.delta.attack_speed)) + stat.attack_speed;
            } else if super::super::marci::is_marci_unleash_flurry(effect) && stacks > 0 {
                now.attack_speed += Fixed::from_int(modifiers.cached_radius(held).unwrap_or(0));
            }
        }
        ModifierKind::Haste { pct } => sums.pace.change(pct.max(0)),
        ModifierKind::Shadowraze { stacks, slow_pct } if slow_pct > 0 => {
            sums.pace.change(
                -i32::from(stacks)
                    .saturating_mul(i32::from(slow_pct))
                    .min(100),
            );
        }
        ModifierKind::Rotting {
            slow_pct,
            regen_cut_pct,
            ..
        } => {
            sums.pace.change(-i32::from(slow_pct).clamp(0, 100));
            if regen_cut_pct > 0 {
                sums.add_restoration_mod(
                    -(i32::from(regen_cut_pct).clamp(0, 100) * rules::NOMINAL_BP / 100),
                );
            }
        }
        ModifierKind::Swallowed { .. }
        | ModifierKind::StormboltHide
        | ModifierKind::VoodooSwitcheroo
        | ModifierKind::DeathSeekerHide
        | ModifierKind::TricksOfTheTradePhase => banish_out_of_world(now, true),
        ModifierKind::SmokeScreen {
            miss_pct,
            armor_reduction,
            ..
        } => {
            now.blind = now.blind.or(Odds::percent(miss_pct));
            let armor = Fixed::from_int(i32::from(armor_reduction));
            add_flat_armor(now, sums, wearer.illusion, -armor);
        }
        ModifierKind::CloakAndDagger {
            faded: true,
            bonus_ms_pct,
            ..
        } if !wearer.broken => {
            now.hides = true;
            if bonus_ms_pct > 0 {
                sums.pace.change(i32::from(bonus_ms_pct));
            }
        }
        ModifierKind::Afterburner { half_ms, .. } => {
            now.move_speed += Fixed::from_ratio(i32::from(half_ms), 2);
        }
        // Break leaves it whole: `PASSIVE_OVERRIDES` of the core's passive policy.
        ModifierKind::WrathOfGod => {
            sums.bonus_damage +=
                dotaoss_core::wrath_of_god_damage(now.attributes.strength, wearer.hero_level);
        }
        ModifierKind::Witchcraft if !wearer.broken => {
            sums.pace
                .change_bp(dotaoss_core::witchcraft_move_speed_bp(wearer.hero_level));
        }
        ModifierKind::SpiritSiphon { attack_slow, .. } if attack_slow > 0 => {
            now.attack_speed -= Fixed::from_int(i32::from(attack_slow));
        }
        ModifierKind::Hexed { movespeed, .. } => {
            sums.hex_base_speed = Some(
                sums.hex_base_speed
                    .map_or(movespeed, |had| had.min(movespeed)),
            );
        }
        ModifierKind::Dismembered { pulling: true, .. } => {
            now.phased = true;
        }
        ModifierKind::EarthSpikeStun { damage, .. } if damage > 0 => {
            now.phased = true;
        }
        ModifierKind::ManaDrain { move_pct, ally } => {
            sums.pace.change_bp(if ally {
                move_pct.max(0)
            } else {
                -move_pct.clamp(0, rules::NOMINAL_BP)
            });
        }
        ModifierKind::ManaDrainImmunity { magic_resist_pct } => {
            add_magic_resist_pct(now, kept(wearer.illusion, magic_resist_pct), true);
        }
        ModifierKind::FingerPunch { level, .. } => {
            now.projectile_speed = None;
            now.counts_as_melee = true;
            now.attack_range =
                Fixed::from_int(rules::FINGER_PUNCH_ATTACK_RANGE + wearer.melee_range_bonus);
            now.move_speed += Fixed::from_int(rules::FINGER_PUNCH_BONUS_MS);
            let idx = usize::from(level).min(rules::FINGER_PUNCH_BONUS_DAMAGE.len() - 1);
            let extra = i32::try_from(wearer.finger_kills)
                .unwrap_or(i32::MAX)
                .saturating_mul(wearer.finger_per_kill);
            sums.bonus_damage += rules::FINGER_PUNCH_BONUS_DAMAGE[idx].saturating_add(extra);
        }
        ModifierKind::EnchantTotem { damage_pct, .. } => {
            sums.damage_bp += damage_pct * 100;
            now.attack_range += Fixed::from_int(rules::ENCHANT_TOTEM_BONUS_RANGE);
        }
        ModifierKind::BloodGrenade { .. } => {
            sums.pace
                .change(-grenade_of(held.inflictor).map_or(0, |spec| spec.slow_pct));
        }
        ModifierKind::BonusArmor { armor, .. } => {
            add_flat_armor(now, sums, wearer.illusion, armor);
        }
        ModifierKind::ArmorBroken { armor, magic_pct } => {
            add_flat_armor(now, sums, wearer.illusion, -armor);
            if magic_pct != 0 {
                let_more_magic_through(now, magic_pct);
            }
        }
        ModifierKind::Laid { item, potency, .. } => {
            if let Some(laid) = item_def(item).and_then(|def| def.on_attack) {
                let slow = laid.slow_bp_at(!wearer.counts_as_melee, potency);
                sums.laid_slow_bp = sums.laid_slow_bp.max(slow.clamp(0, rules::NOMINAL_BP));
                let as_slow = laid.attack_slow_at(!wearer.counts_as_melee, potency);
                sums.laid_attack_slow = sums.laid_attack_slow.max(as_slow.max(0));
                let cut = laid.restoration_cut_bp_at(potency);
                sums.restoration_cut_bp =
                    sums.restoration_cut_bp.max(cut.clamp(0, rules::NOMINAL_BP));
                let spell_cut = laid.spell_amp_debuff_bp_at(potency);
                now.spell_amp_debuff_bp = now.spell_amp_debuff_bp.max(spell_cut.max(0));
            }
        }
        ModifierKind::LaidMagicResist { item, potency } => {
            if let Some(cut) = item_def(item)
                .and_then(|def| def.on_attack)
                .map(|laid| laid.magic_resist_cut_pct_at(potency))
                .filter(|&cut| cut > 0)
            {
                let_more_magic_through(now, cut);
            }
        }
        ModifierKind::PurgeSlow { rate } => {
            let pct = super::super::item_runtime::decaying_step_pct(
                100,
                rate,
                held.ticks_left.get(),
                held.ticks_total.get(),
            );
            sums.pace.change(-pct.clamp(0, 100));
        }
        ModifierKind::SuppressBuff { speed_pct, rate } => {
            now.phased = true;
            let pct = super::super::item_runtime::decaying_step_pct(
                speed_pct,
                rate,
                held.ticks_left.get(),
                held.ticks_total.get(),
            );
            sums.pace.change(pct.max(0));
        }
        ModifierKind::Ethereal { pct } => {
            sums.ethereal_pct = Some(sums.ethereal_pct.map_or(pct, |had| had.max(pct)));
        }
        ModifierKind::Control {
            control: dotaoss_core::Control::Hex,
            ..
        } => {
            sums.hex_base_speed = Some(sums.hex_base_speed.map_or(140, |had| had.min(140)));
        }
        ModifierKind::GhostShroud {
            heal_bonus_pct,
            magic_resist_cut_pct,
            ..
        } => {
            let cut = i32::from(magic_resist_cut_pct);
            sums.ethereal_pct = Some(sums.ethereal_pct.map_or(cut, |had| had.max(cut)));
            sums.add_restoration_mod(i32::from(heal_bonus_pct) * 100);
            sums.mana_regen_amp_pct += i32::from(heal_bonus_pct);
        }
        // It cuts what its wearer regenerates, not what heals it.
        ModifierKind::HeartstopperAura {
            heal_reduction_pct, ..
        } => sums.hp_regen_amp_pct -= i32::from(heal_reduction_pct),
        ModifierKind::Guarded { armor, .. } => {
            add_flat_armor(now, sums, wearer.illusion, Fixed::from_int(armor));
        }
        ModifierKind::Inspired {
            magic_resist_pct, ..
        } => add_magic_resist_pct(now, kept(wearer.illusion, magic_resist_pct), false),
        ModifierKind::Fountain { .. } if wearer.sheltered_by_fountain => {
            now.invulnerable = true;
            sums.min_pace_floor = sums.min_pace_floor.max(rules::COURIER_FOUNTAIN_SPEED);
        }
        ModifierKind::FountainPassive => {
            now.accuracy = now.accuracy.or(Odds::percent(rules::FOUNTAIN_ACCURACY_PCT));
        }
        ModifierKind::Fortified => now.glyph = true,
        ModifierKind::RuneAmplifyDamage => {
            sums.damage_bp += AMPLIFY_DAMAGE_PCT * 100;
            now.physical_amp_bp += AMPLIFY_SPELL_AMP_BP;
            now.magic_amp_bp += AMPLIFY_SPELL_AMP_BP;
            now.pure_amp_bp += AMPLIFY_SPELL_AMP_BP;
        }
        ModifierKind::RuneHaste => {
            sums.min_pace_floor = sums.min_pace_floor.max(HASTE_RUNE_SPEED);
        }
        ModifierKind::RuneInvisibility => {
            now.hides |= held
                .ticks_total
                .zip(held.ticks_left)
                .is_some_and(|(total, left)| total.saturating_sub(left) >= INVISIBILITY_FADE_TICKS);
        }
        ModifierKind::LastWord { side, .. } => {
            now.vision_grant = Some((side, Fixed::from_int(300)));
        }
        ModifierKind::VisionGrant { side, day, night } => {
            now.vision_grant = Some((
                side,
                Fixed::from_int(if wearer.night { night } else { day }),
            ));
        }
        ModifierKind::Journey { ability, stops, .. } => {
            if let Some(policy) = dotaoss_core::migration_of(ability) {
                now.move_speed += Fixed::from_int(
                    (i32::from(stops) * policy.speed_per_stop).min(policy.max_speed_bonus),
                );
            }
        }
        ModifierKind::ShadowStrike { slow_pct, .. } => {
            let left = held.ticks_left.unwrap_or(0);
            let total = held
                .ticks_total
                .unwrap_or(rules::SHADOW_STRIKE_DURATION_TICKS);
            sums.pace.change_bp(-dotaoss_core::shadow_strike_slow_bp(
                i32::from(slow_pct),
                left,
                total,
            ));
        }
        ModifierKind::BattleHunger {
            slow_pct,
            facing_away: true,
            ..
        } => sums.pace.change(-i32::from(slow_pct)),
        ModifierKind::Counter { effect, count } => match effect {
            EffectId::CULLING_BLADE_PERMANENT => {
                // Each kill keeps the armor it was worth, whatever rank the blade has now.
                let tenths = i32::from(modifiers.delta(held).armor_tenths);
                add_flat_armor(now, sums, wearer.illusion, Fixed::from_ratio(tenths, 10));
            }
            EffectId::DUEL_DAMAGE_BOOST => {
                sums.bonus_damage += count.min(i32::MAX as u32) as i32;
            }
            EffectId::ALCHEMIST_SCEPTER_SYNTH => {
                let per = ALCHEMIST_GOBLINS_GREED_V.scepter_bonus_damage.first().int();
                sums.bonus_damage += per.saturating_mul(count.min(100) as i32);
            }
            EffectId::TIDEHUNTER_LEVIATHANS_CATCH => {
                let (hp, range, _) = dotaoss_core::leviathans_catch_bonuses(count);
                now.max_hp += Fixed::from_int(hp);
                now.attack_range += Fixed::from_int(range);
            }
            EffectId::EYE_OF_THE_STORM_ARMOR => {
                let stacks = i32::try_from(count).unwrap_or(i32::MAX);
                let armor = stacks.saturating_mul(rules::EYE_OF_THE_STORM_ARMOR_REDUCTION);
                add_flat_armor(now, sums, wearer.illusion, -Fixed::from_int(armor));
            }
            _ => {
                let delta = modifiers.delta(held);
                if delta != dotaoss_core::StatDelta::ZERO {
                    add_stat_delta(
                        now,
                        sums,
                        delta,
                        dotaoss_core::ModFlags::NONE,
                        false,
                        wearer,
                    );
                }
            }
        },
        ModifierKind::SwiftBlink { move_pct, .. } => {
            now.phased = true;
            sums.pace.change(move_pct);
        }
        ModifierKind::OverwhelmingBlink {
            move_slow,
            attack_slow,
            ..
        } => {
            sums.pace.change(-move_slow);
            now.attack_speed -= Fixed::from_int(attack_slow);
        }
        ModifierKind::Cyclone { movable_speed, .. } => {
            now.cyclone = true;
            now.invulnerable = true;
            now.phased = true;
            if movable_speed > 0 {
                now.unobstructed_movement = true;
            }
        }
        ModifierKind::ItemInvis {
            effect,
            fade_left,
            move_pct,
            ..
        } => {
            let glimmer = effect == EffectId::GLIMMER_CAPE_FADE;
            if fade_left == 0 && glimmer && move_pct != 0 {
                now.move_speed += Fixed::from_int(move_pct);
            }
            if !glimmer && move_pct != 0 {
                sums.pace.change(move_pct);
            }
        }
        ModifierKind::DustRevealed { slow_pct } if slow_pct != 0 => {
            sums.dust_slow_pct = sums.dust_slow_pct.max(slow_pct);
        }
        ModifierKind::SmokeOfDeceit { move_pct, .. } if move_pct != 0 => sums.pace.change(move_pct),
        ModifierKind::CaduceusSlow { slow_pct, .. } => sums.pace.change(-slow_pct),
        ModifierKind::EchoSabreSlow {
            slow_pct,
            attack_slow,
        } => {
            sums.pace.change(-slow_pct);
            now.attack_speed -= Fixed::from_int(attack_slow);
        }
        ModifierKind::CaduceusHaste { move_pct } => sums.pace.change(move_pct),
        ModifierKind::SoulDamage {
            restoration_cut_pct,
            ..
        } => {
            let cut_bp = modifiers
                .cached_radius(held)
                .unwrap_or(i32::from(restoration_cut_pct) * 100);
            sums.add_restoration_mod(-cut_bp.clamp(0, rules::NOMINAL_BP));
        }
        ModifierKind::HealAmpBuff { amp_pct, .. } => sums.add_heal_amp(amp_pct),
        ModifierKind::BloodslingerDebuff { .. } => {
            // It fades over the time it lasts here, which a status resistance has cut.
            let laying = dotaoss_core::Laying::unbonused(0)
                .with_item(ItemId::BLOODSLINGER, 1, 0)
                .with_age(held_elapsed(held), held.ticks_total.unwrap_or_default());
            let slow = crate::game::World::effect_stat(held.effect_id(), &laying).pace;
            sums.pace.change_fraction(slow);
        }
        ModifierKind::ConsecratedSpeed { move_pct } if move_pct > 0 => {
            sums.pace.change(i32::from(move_pct));
        }
        ModifierKind::UnholyStrength {
            item, ramp_ticks, ..
        } => {
            if let Some(def) = item_def(item) {
                sums.bonus_damage += def.value_int("unholy_bonus_damage");
                let armor = dotaoss_core::unholy_strength_bonus_armor(item, ramp_ticks);
                add_flat_armor(now, sums, wearer.illusion, armor);
                if item == dotaoss_proto::ItemId::BERSERKERS_SABATONS && !wearer.illusion {
                    now.phased = true;
                    if wearer.counts_as_melee && now.turn_rate > 0 {
                        now.turn_rate = rules::TOWER_TURN_RATE_BRADS;
                    }
                    let key = if wearer.counts_as_melee {
                        "phase_movement_speed"
                    } else {
                        "phase_movement_speed_range"
                    };
                    sums.pace.change(def.value_int(key));
                }
            }
        }
        ModifierKind::Dominated { overlord } => {
            let item = if overlord {
                dotaoss_proto::ItemId::HELM_OF_THE_OVERLORD
            } else {
                dotaoss_proto::ItemId::HELM_OF_THE_DOMINATOR
            };
            if let Some(def) = item_def(item) {
                now.max_hp = now.max_hp.max(Fixed::from_int(def.value_int("health_min")));
                now.move_speed = now
                    .move_speed
                    .max(Fixed::from_int(def.value_int("speed_base")));
                let delta = crate::game::World::effect_stat(
                    held.kind.effect_id(),
                    &dotaoss_core::Laying::unbonused(0).with_item(item, 1, 0),
                )
                .delta;
                now.damage += i32::from(delta.damage);
                let armor = Fixed::from_ratio(i32::from(delta.armor_tenths), 10);
                add_flat_armor(now, sums, wearer.illusion, armor);
                sums.extra_regen.hp += Fixed::from_ratio(delta.hp_regen_hundredths, 100);
                sums.extra_regen.mana +=
                    Fixed::from_ratio(i32::from(delta.mana_regen_hundredths), 100);
            }
        }
        ModifierKind::MeteorBurn { slow_pct, .. }
        | ModifierKind::StarforgeFrostfireBurn { slow_pct, .. }
        | ModifierKind::ColdFeet { slow_pct, .. }
            if slow_pct > 0 =>
        {
            sums.pace.change(-i32::from(slow_pct));
        }
        ModifierKind::AstralStepMark { slow_pct, .. } if slow_pct > 0 => {
            sums.pace.change(-i32::from(slow_pct));
        }
        ModifierKind::ViperPoisonAttack {
            stacks,
            slow_milli,
            magic_resist_pct,
            armor_shred,
            ..
        } => {
            let s = i32::from(stacks);
            sums.pace.change(-(slow_milli * s / 1000));
            if magic_resist_pct > 0 {
                let_more_magic_through(now, i32::from(magic_resist_pct) * s);
            }
            if armor_shred > 0 {
                let armor = Fixed::from_int(i32::from(armor_shred) * s);
                add_flat_armor(now, sums, wearer.illusion, -armor);
            }
        }
        ModifierKind::ViperNethertoxin { attack_slow, .. } => {
            now.attack_speed -= Fixed::from_int(i32::from(attack_slow));
        }
        ModifierKind::CorrosiveSkinSlow { attack_slow, .. } => {
            now.attack_speed -= Fixed::from_int(i32::from(attack_slow));
        }
        ModifierKind::ViperStrike {
            move_slow_pct,
            attack_slow,
            ..
        } => {
            let left = held.ticks_left.unwrap_or(0);
            let total = held.ticks_total.unwrap_or(1);
            sums.pace.change(-dotaoss_core::viper_strike_slow(
                i32::from(move_slow_pct),
                left,
                total,
            ));
            now.attack_speed -= Fixed::from_int(dotaoss_core::viper_strike_slow(
                i32::from(attack_slow),
                left,
                total,
            ));
        }
        ModifierKind::ShadowDance { bonus_as } => {
            now.hides = true;
            now.true_sight_immune = true;
            now.attack_speed += Fixed::from_int(i32::from(bonus_as));
        }
        ModifierKind::UnstableCurrent if !wearer.broken => {
            sums.pace
                .change(dotaoss_core::unstable_current_move_pct(wearer.hero_level));
        }
        ModifierKind::FreezingField { scepter: true, .. } => {
            sums.pace.change(
                rules::FREEZING_FIELD_SELF_SLOW_VALUE
                    .talented(0, |k| k == "special_bonus_scepter")
                    .int(),
            );
        }
        ModifierKind::BoneGuardSummon { respawn_ticks, .. } if respawn_ticks > 0 => {
            banish_out_of_world(now, true);
        }
        ModifierKind::WraithDelay {
            attack_speed,
            move_speed_pct,
            ..
        } => {
            now.attack_speed += Fixed::from_int(i32::from(attack_speed));
            sums.pace.change(i32::from(move_speed_pct));
            sums.restoration_blocked = true;
            now.phased = true;
            now.unobstructed_movement = true;
        }
        ModifierKind::BladeFury {
            move_speed,
            scepter_attack_pct,
            ..
        } => {
            if move_speed != 0 {
                now.move_speed += Fixed::from_int(i32::from(move_speed));
            }
            // What he attacks with while he spins: so much of his damage and of his items' potency.
            if scepter_attack_pct > 0 {
                let kept = i32::from(scepter_attack_pct) - 100;
                sums.outgoing_attack_pct += kept;
                now.bonus_potency_pct += kept;
            }
            if !wearer.illusion {
                add_magic_resist_pct(now, 80, true);
            }
        }
        ModifierKind::Omnislash {
            bonus_damage,
            bonus_as,
            ..
        } => {
            sums.bonus_damage += i32::from(bonus_damage);
            now.attack_speed += Fixed::from_int(i32::from(bonus_as));
        }
        ModifierKind::BoneChill {
            stacks, slow_pct, ..
        } if stacks > 0 && slow_pct > 0 => {
            sums.pace
                .change(-(i32::from(stacks) * i32::from(slow_pct)).min(100));
        }
        ModifierKind::IceBlast { .. } => sums.restoration_blocked = true,
        ModifierKind::InfestHost {
            bonus_hp,
            bonus_ms_pct,
            ..
        } => {
            if bonus_hp > 0 {
                now.max_hp += Fixed::from_int(i32::from(bonus_hp));
                now.extra_hp_bonus += i32::from(bonus_hp);
            }
            if bonus_ms_pct > 0 {
                sums.pace.pct_bp += i32::from(bonus_ms_pct) * 100;
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn fold_stat_mod(
    now: &mut Stats,
    bat: &mut BatPlan,
    sums: &mut Sums,
    held: &Modifier,
    effect: EffectId,
    mut delta: dotaoss_core::StatDelta,
    flags: dotaoss_core::ModFlags,
    runtime: Option<crate::game::ModifierRuntime>,
    wearer: Wearer,
) {
    sums.move_rule = sums
        .move_rule
        .and(dotaoss_core::move_speed::effect_move_rule(effect));
    if effect == EffectId::LIQUID_COURAGE {
        let kept = [
            i32::from(delta.status_resist_pct),
            i32::from(delta.move_speed_pct()),
            i32::from(delta.hp_regen_pct),
        ];
        let laying = dotaoss_core::Laying::unbonused(0)
            .with_kept(&kept)
            .with_age(held_elapsed(held), held.ticks_total.unwrap_or_default());
        delta = crate::game::World::effect_stat(effect, &laying).delta;
    }
    if held.inflictor == Some(dotaoss_proto::Inflictor::Item(ItemId::PHASE_BOOTS))
        && flags.has(dotaoss_core::ModFlags::PHASED)
        && wearer.counts_as_melee
        && now.turn_rate > 0
    {
        now.turn_rate = now.turn_rate.max(rules::TOWER_TURN_RATE_BRADS);
    }
    now.damage += super::super::terrorblade::take_metamorphosis_base_damage(effect, &mut delta);
    match effect {
        EffectId::PHANTASM_INVULN | EffectId::INFEST => {
            banish_out_of_world(now, true);
            return;
        }
        EffectId::SHADOW_DEMON_DISRUPTION => {
            if flags.has(dotaoss_core::ModFlags::STUNNED) {
                now.disrupted = true;
            } else if wearer.illusion {
                now.damage += i32::from(std::mem::take(&mut delta.damage));
            }
        }
        EffectId::PUGNA_DECREPIFY => {
            let amp = -i32::from(delta.magic_resist_pct);
            sums.ethereal_pct = Some(sums.ethereal_pct.map_or(amp, |had| had.max(amp)));
            delta.magic_resist_pct = 0;
        }
        EffectId::PUGNA_DECREPIFY_ALLY => {
            sums.ethereal_pct = Some(sums.ethereal_pct.unwrap_or(0));
        }
        EffectId::MOONLIGHT_SHADOW => {
            let bonus =
                i32::from(std::mem::take(&mut delta.outgoing_damage_pct)) * rules::NOMINAL_BP / 100;
            now.physical_amp_bp += bonus;
            now.magic_amp_bp += bonus;
            now.pure_amp_bp += bonus;
        }
        EffectId::TIME_DILATION_SELFBUFF => {
            let left = held.ticks_left.unwrap_or(0);
            let total = held.ticks_total.unwrap_or(1).max(1);
            let kept = [
                i32::from(delta.move_speed_pct()),
                i32::from(delta.attack_speed),
            ];
            let stacks = match runtime {
                Some(crate::game::ModifierRuntime::TimeDilationSelf { stacks }) => stacks,
                _ => 0,
            };
            let laying = dotaoss_core::Laying::unbonused(0)
                .with_kept(&kept)
                .with_stacks(stacks)
                .with_age(total.saturating_sub(left), total);
            delta = crate::game::World::effect_stat(effect, &laying).delta;
        }
        EffectId::FIREFLY => {
            if let (Some(left), Some(total)) = (held.ticks_left.get(), held.ticks_total.get()) {
                let kept = [i32::from(delta.move_speed_pct())];
                let laying = dotaoss_core::Laying::unbonused(0)
                    .with_kept(&kept)
                    .with_age(total.saturating_sub(left), total.max(1));
                delta = crate::game::World::effect_stat(effect, &laying).delta;
            }
        }
        EffectId::PHASE_SHIFT => {
            // Phase Shift's 6997 tooltip explicitly retains Puck's collision size.
            banish_out_of_world(now, false);
            now.banished_hull = true;
        }
        EffectId::DISSIMILATE_PHASE | EffectId::DOPPELGANGER_PHASE | EffectId::SUPERNOVA_HIDING => {
            banish_out_of_world(now, false);
        }
        EffectId::SLEIGHT_OF_FIST_CASTER => {
            now.invulnerable = true;
            hide_body(now);
        }
        EffectId::SNAPFIRE_GOBBLE_UP_UNIT => {
            now.out_of_world = true;
            now.phased = true;
            hide_body(now);
        }
        EffectId::CENTAUR_STAMPEDE => {
            sums.min_pace_floor = sums.min_pace_floor.max(HASTE_RUNE_SPEED);
        }
        EffectId::SNAPFIRE_LIL_SHREDDER_BUFF => {
            bat.override_base = Some(SNAPFIRE_LIL_SHREDDER_V.base_attack_time.first().secs().0);
        }
        EffectId::MOMENT_OF_COURAGE_LIFESTEAL => now.attack_speed += Fixed::from_int(1000),
        other => {
            if let Some(delta) = super::super::drow_ranger::multishot_move_speed_delta(other) {
                sums.pace.change(delta);
            }
        }
    }
    let debuff_immune = held
        .kind
        .held_states()
        .contains(dotaoss_core::State::DEBUFF_IMMUNE);
    if matches!(
        effect,
        EffectId::PIERCE_THE_VEIL | EffectId::SPECTRAL_SLUG_ETHEREAL
    ) {
        let clean_flags = dotaoss_core::ModFlags(flags.0 & !dotaoss_core::ModFlags::ETHEREAL.0);
        add_stat_delta(now, sums, delta, clean_flags, debuff_immune, wearer);
        now.ethereal = true;
    } else {
        add_stat_delta(now, sums, delta, flags, debuff_immune, wearer);
    }
}

pub fn active_item_present(
    bag: Option<&crate::game::Inventory>,
    holder: Option<dotaoss_proto::SlotId>,
    inflictor: Option<dotaoss_proto::Inflictor>,
) -> bool {
    let Some(dotaoss_proto::Inflictor::Item(item)) = inflictor else {
        return true;
    };
    bag.is_some_and(|bag| {
        bag.slots
            .iter()
            .take(rules::INVENTORY_SLOTS)
            .flatten()
            .any(|stack| {
                stack.id == item
                    && stack.mute == 0
                    && !super::super::gear::item_muted_for_foreign_owner(holder, stack)
            })
    })
}

pub fn item_buff_outranked(
    held: &Modifier,
    on_it: Option<&Modifiers>,
    spell_immune: bool,
    modifiers: &crate::game::ModifierTable,
) -> bool {
    let rank = |modifier: &Modifier| {
        let template = crate::game::checked_item_modifier(modifier.kind)?;
        let family = template.buff_family?;
        let ModifierKind::ItemBuff { item, index, .. } = modifier.kind else {
            return None;
        };
        Some((family, (template.priority, modifier.source, item.0, index)))
    };
    let (Some(on_it), Some((our_family, ours))) = (on_it, rank(held)) else {
        return false;
    };
    on_it.active().any(|other| {
        !disabled_in(modifiers, other)
            && super::super::support::item_works(other.kind, spell_immune)
            && rank(other)
                .is_some_and(|(their_family, theirs)| our_family == their_family && theirs > ours)
    })
}

/// What a spell's buff is worth at a level: everything of it but what it
/// does to regeneration, which [`dotaoss_core::regen`] reads.
fn add_buff(
    now: &mut Stats,
    sums: &mut Sums,
    buff: &Buff,
    level: u8,
    wearer: Wearer,
    immunity: bool,
) {
    let of = |stat| buff.get(stat, level);
    sums.pace.change(of(Stat::MovePct));
    now.attack_speed += Fixed::from_int(of(Stat::AttackSpeed));
    let flat_ms = of(Stat::MoveFlat);
    if flat_ms != 0 {
        now.move_speed += sums.pace.flat_delta(flat_ms);
    }
    let restoration_cut = of(Stat::RestorationCutPct).clamp(0, 100);
    if restoration_cut != 0 {
        sums.add_restoration_mod(-(restoration_cut * rules::NOMINAL_BP / 100));
    }
    let restoration_amp = of(Stat::RestorationAmpPct);
    if restoration_amp != 0 {
        sums.add_restoration_mod(restoration_amp * rules::NOMINAL_BP / 100);
    }
    let out_heal = of(Stat::OutgoingHealAmpPct);
    if out_heal != 0 {
        now.outgoing_heal_bp =
            scale_restoration(now.outgoing_heal_bp, out_heal * rules::NOMINAL_BP / 100);
    }
    sums.outgoing_attack_pct += of(Stat::OutgoingAttackPct);
    let armor = Fixed::from_int(of(Stat::Armor));
    add_flat_armor(now, sums, wearer.illusion, armor);
    let base_change = kept(
        wearer.illusion,
        wearer.base_armor * i64::from(of(Stat::BaseArmorPct)) / 100,
    );
    now.set_armor_for_damage(now.armor_for_damage() + base_change);
    let raw_resist = if wearer.hero || wearer.creep_hero {
        of(Stat::MagicResistPct)
    } else {
        let creep = of(Stat::MagicResistCreepPct);
        if creep != 0 {
            creep
        } else {
            of(Stat::MagicResistPct)
        }
    };
    add_magic_resist_pct(now, kept(wearer.illusion, raw_resist), immunity);
    sums.damage_bp += of(Stat::DamagePct) * 100;
    sums.bonus_damage += of(Stat::Damage);
    let outgoing = of(Stat::OutgoingPct) * rules::NOMINAL_BP / 100;
    now.physical_amp_bp += outgoing;
    now.magic_amp_bp += outgoing;
    now.pure_amp_bp += outgoing;
    now.lifesteal_bp += of(Stat::LifestealPct) * 100;
    now.spell_lifesteal_pct += of(Stat::SpellLifestealPct);
    if of(Stat::MaxHpPct) != 0 {
        now.max_hp = scaled(now.max_hp, 100 + of(Stat::MaxHpPct));
    }
    now.magic_taken_pct += of(Stat::MagicTakenPct);
    now.spell_amp_taken_pct += of(Stat::SpellAmpTakenPct);
    now.damage_return_pct += of(Stat::DamageReturnPct);
    if of(Stat::TrueStrikeTaken) != 0 {
        now.true_strike_taken = true;
    }
    now.attack_proc_hero_magic += of(Stat::AttackProcHeroMagic);
    now.attack_proc_creep_magic += of(Stat::AttackProcCreepMagic);
    sums.incoming_damage_bp += of(Stat::IncomingDamagePct) * 100;
    add_buff_rates_and_range(now, of);
}

pub fn add_magic_resistance(now: &mut Stats, basis_points: i32, immunity: bool) {
    let total = if immunity {
        &mut now.immunity_magic_resist
    } else {
        &mut now.magic_resist
    };
    *total = total.both(dotaoss_core::MagicResist::basis_points(basis_points));
}

fn add_buff_rates_and_range(now: &mut Stats, of: impl Fn(Stat) -> i32) {
    let cdr = of(Stat::CooldownPct);
    if cdr != 0 {
        let cut_bp = (cdr * rules::NOMINAL_BP / 100).clamp(-rules::NOMINAL_BP, rules::NOMINAL_BP);
        now.cooldown_rate_bp = cut_rate(now.cooldown_rate_bp, cut_bp);
    }
    let accuracy = u8::try_from(of(Stat::AccuracyPct).clamp(0, 100)).unwrap_or(0);
    now.accuracy = now.accuracy.or(Odds::percent(accuracy));
    let evasion = u8::try_from(of(Stat::EvasionPct).clamp(0, 100)).unwrap_or(0);
    now.evasion = now.evasion.or(Odds::percent(evasion));
    now.cast_range_bonus = now
        .cast_range_bonus
        .saturating_add(of(Stat::CastRangeBonus));
    now.debuff_amp_pct = now.debuff_amp_pct.saturating_add(of(Stat::DebuffAmpPct));
    now.spell_amp_pct = now.spell_amp_pct.saturating_add(of(Stat::SpellAmpPct));
    now.attack_range += Fixed::from_int(of(Stat::AttackRange));
    now.vision += Fixed::from_int(of(Stat::Vision));
}

fn add_stat_delta(
    now: &mut Stats,
    sums: &mut Sums,
    delta: dotaoss_core::StatDelta,
    flags: dotaoss_core::ModFlags,
    debuff_immune: bool,
    wearer: Wearer,
) {
    if delta == dotaoss_core::StatDelta::ZERO {
        apply_presence_flags(now, sums, flags);
        return;
    }
    if delta.move_speed != 0 {
        now.move_speed += sums.pace.flat_delta(i32::from(delta.move_speed));
    }
    if delta.move_speed_bp != 0 {
        sums.pace.change_bp(delta.move_speed_bp);
    }
    if delta.attack_speed != 0 {
        now.attack_speed += Fixed::from_int(i32::from(delta.attack_speed));
    }
    if delta.damage != 0 {
        sums.bonus_damage += i32::from(delta.damage);
    }
    sums.damage_bp += delta.damage_bp;
    if delta.armor_tenths != 0 {
        let armor = Fixed::from_ratio(i32::from(delta.armor_tenths), 10);
        add_flat_armor(now, sums, wearer.illusion, armor);
    }
    if delta.total_armor_pct != 0 {
        sums.total_armor_pct += kept(wearer.illusion, i32::from(delta.total_armor_pct));
    }
    if delta.magic_resist_pct > 0 {
        add_magic_resist_pct(
            now,
            kept(wearer.illusion, i32::from(delta.magic_resist_pct)),
            debuff_immune,
        );
    } else if delta.magic_resist_pct < 0 {
        let_more_magic_through(now, -i32::from(delta.magic_resist_pct));
    }
    if delta.spell_amp_pct != 0 {
        now.spell_amp_pct = now
            .spell_amp_pct
            .saturating_add(i32::from(delta.spell_amp_pct));
    }
    if delta.evasion_pct > 0 {
        let ev = u8::try_from(delta.evasion_pct.clamp(0, 100)).unwrap_or(0);
        now.evasion = now.evasion.or(Odds::percent(ev));
    } else if delta.evasion_pct < 0 {
        let blind = u8::try_from((-i32::from(delta.evasion_pct)).clamp(0, 100)).unwrap_or(0);
        now.blind = now.blind.or(Odds::percent(blind));
    }
    if delta.attack_range != 0 {
        now.attack_range += Fixed::from_int(i32::from(delta.attack_range));
    }
    if delta.cast_range != 0 {
        now.cast_range_bonus = now
            .cast_range_bonus
            .saturating_add(i32::from(delta.cast_range));
    }
    sums.incoming_damage_bp += delta.incoming_damage_bp;
    sums.outgoing_attack_pct += i32::from(delta.outgoing_damage_pct);
    if delta.heal_amp_pct != 0 {
        sums.add_restoration_mod(i32::from(delta.heal_amp_pct) * rules::NOMINAL_BP / 100);
    }
    if delta.outgoing_heal_amp_pct != 0 {
        now.outgoing_heal_bp = scale_restoration(
            now.outgoing_heal_bp,
            i32::from(delta.outgoing_heal_amp_pct) * rules::NOMINAL_BP / 100,
        );
    }
    if delta.hp_regen_amp_pct != 0 {
        sums.hp_regen_amp_pct += i32::from(delta.hp_regen_amp_pct);
    }
    apply_presence_flags(now, sums, flags);
}

/// Folds everything applied to a unit into a freshly raised stat block.
///
/// Every family is summed as a delta first and written once, so several
/// sources never compound. Resistances are added in their own units and
/// scales as deltas of the nominal.
pub fn fold_applied(now: &mut Stats, applied: &AppliedModifiers) -> i32 {
    let nominal = rules::NOMINAL_BP;
    let mut sums = [0i32; 10];
    for held in applied.iter() {
        let spec = held.spec;
        let deltas = [
            spec.magic_resist,
            spec.status_resist,
            spec.physical_damage - nominal,
            spec.magic_damage - nominal,
            spec.pure_damage - nominal,
            spec.cooldown_rate - nominal,
            spec.mana_cost_rate - nominal,
            spec.move_speed - nominal,
            spec.max_hp - nominal,
            spec.max_mana - nominal,
        ];
        for (sum, delta) in sums.iter_mut().zip(deltas) {
            *sum = sum.saturating_add(delta);
        }
    }
    let [
        magic_resist,
        status_resist,
        physical,
        magical,
        pure,
        cooldown,
        mana_cost,
        move_speed,
        max_hp,
        max_mana,
    ] = sums;
    let add = |value: i32, delta: i32, least: i32, most: i32| {
        value.saturating_add(delta).clamp(least, most)
    };
    let most = MAX_COMBINED_MODIFIER_SCALE;
    // Held to its bounds once intelligence is in (`from_attributes`): what
    // is applied adds to the base resistance the attribute adds to.
    now.magic_resist = now
        .magic_resist
        .plus(dotaoss_core::MagicResist::basis_points(magic_resist));
    now.status_resist_bp = add(now.status_resist_bp, status_resist, -nominal, nominal - 1);
    now.physical_amp_bp = add(now.physical_amp_bp, physical, 0, most);
    now.magic_amp_bp = add(now.magic_amp_bp, magical, 0, most);
    now.pure_amp_bp = add(now.pure_amp_bp, pure, 0, most);
    now.cooldown_rate_bp = add(now.cooldown_rate_bp, cooldown, 1, most);
    now.mana_cost_rate_bp = add(now.mana_cost_rate_bp, mana_cost, 1, most);
    let attack_speed = applied
        .iter()
        .fold(0i32, |sum, held| sum.saturating_add(held.spec.attack_speed));
    now.attack_speed += Fixed::from_int(attack_speed);
    let pace_scale = combined_scale(move_speed);
    now.move_speed = scaled_bp(now.move_speed, pace_scale);
    now.max_hp = scaled_bp(now.max_hp, combined_scale(max_hp));
    now.max_mana = scaled_bp(now.max_mana, combined_scale(max_mana));
    pace_scale
}

/// What several additive scale deltas come to, kept inside the bounds one
/// source may carry.
fn combined_scale(total_delta: i32) -> i32 {
    rules::NOMINAL_BP
        .saturating_add(total_delta)
        .clamp(ModifierSpec::MIN_SCALE, ModifierSpec::MAX_SCALE)
}
