//! Pure unit, ability, and item readiness checks over snapshot views.

use dotaoss_proto::{
    AbilityId, AbilityView, EffectId, HeroUpgrades, ItemId, ItemSlot, ItemView,
    NeutralEquipmentView, Order, PlayerView, RejectReason, SlotId, TalentView, Talents, Ticks,
    UnitKind, UnitView, WorldView,
};

use crate::control::{Act, ActionControl, observed_control};
use crate::{
    AbilityDef, AbilityValue, Bonus, CastConditions, Dec, ItemDef, ModFlags, TalentTree,
    cast_refusal, item_def, projected_order_controls,
};

use super::{UnknownReason, Verdict};

/// What a view tells of the upgrades of the hero a unit is (its illusions and clones included),
/// read from the seat it belongs to. Each fact is absent where the view withholds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OwnerUpgrades {
    /// Whether a Scepter is in effect: [`PlayerView::scepter_active`], own side only.
    pub scepter_active: Option<bool>,
    /// The consumed upgrades: [`PlayerView::upgrades`], own side only.
    pub upgrades: Option<HeroUpgrades>,
    /// The learned talents, from the view's talent table.
    pub talents: Option<Talents>,
}

impl OwnerUpgrades {
    /// The facts of the seat whose hero `actor` is; none for a summon, a creep or a ward.
    #[must_use]
    pub fn of(actor: &UnitView, players: &[PlayerView], talents: &[TalentView]) -> Self {
        let Some(owner) = actor.owner else {
            return Self::default();
        };
        let Some(player) = players
            .iter()
            .find(|player| player.slot == owner && actor.hero == Some(player.hero))
        else {
            return Self::default();
        };
        Self {
            scepter_active: Some(actor.upgrades.scepter),
            upgrades: player.upgrades(),
            talents: talents
                .iter()
                .find(|talent| talent.slot == owner)
                .map(|talent| talent.learned),
        }
    }
}

/// Zero-float targeting evaluation context for one unit in a snapshot view.
#[derive(Clone, Copy, Debug, Default)]
pub struct TargetingContext {
    pub hero_level: u8,
    pub scepter: bool,
    pub shard: bool,
    pub scepter_option: u8,
    pub shard_option: u8,
    pub talent_tree: Option<&'static TalentTree>,
    pub talent_keys: Option<&'static [&'static str; 8]>,
    pub learned_talents: Talents,
}

impl TargetingContext {
    #[must_use]
    pub fn from_unit(actor: &UnitView) -> Self {
        let talent_tree = actor
            .hero
            .and_then(crate::hero_def)
            .and_then(|def| def.talents);
        let talent_keys = actor.hero.and_then(crate::hero_talent_keys);
        Self {
            hero_level: actor.level,
            scepter: carries_scepter(actor),
            shard: false,
            scepter_option: 0,
            shard_option: 0,
            talent_tree,
            talent_keys,
            learned_talents: Talents::default(),
        }
    }

    #[must_use]
    pub fn observed(actor: &UnitView, view: &WorldView) -> Self {
        Self::from_unit(actor).with_owner(OwnerUpgrades::of(actor, &view.players, &view.talents))
    }

    #[must_use]
    pub fn with_owner(mut self, owner: OwnerUpgrades) -> Self {
        if let Some(active) = owner.scepter_active {
            self.scepter = active;
        } else if owner
            .upgrades
            .is_some_and(|upgrades| upgrades.scepter_blessing)
        {
            self.scepter = true;
        }
        if let Some(upgrades) = owner.upgrades {
            self.shard = upgrades.shard;
            self.scepter_option = upgrades.scepter_option;
            self.shard_option = upgrades.shard_option;
        }
        if let Some(talents) = owner.talents {
            self.learned_talents = talents;
        }
        self
    }

    #[must_use]
    pub fn targeting(&self, def: &AbilityDef, alt_cast: bool) -> AbilityDef {
        self.targeting_with(def, alt_cast, |_| false)
    }

    #[must_use]
    pub fn targeting_with(
        &self,
        def: &AbilityDef,
        alt_cast: bool,
        extra_bonus: impl Fn(&str) -> bool,
    ) -> AbilityDef {
        crate::effective_targeting(
            def,
            HeroUpgrades {
                scepter_blessing: self.scepter,
                shard: self.shard,
                scepter_option: self.scepter_option,
                shard_option: self.shard_option,
                ..Default::default()
            },
            alt_cast,
            |key| self.has_bonus(key) || extra_bonus(key),
        )
    }

    #[must_use]
    pub fn has_bonus(&self, key: &str) -> bool {
        (key == "special_bonus_scepter" && self.scepter)
            || (key == "special_bonus_shard" && self.shard)
            || self
                .talent_tree
                .is_some_and(|tree| crate::has_talent_key(tree, self.learned_talents, key))
            || self
                .talent_keys
                .is_some_and(|keys| crate::has_talent_key_in(keys, self.learned_talents, key))
    }

    #[must_use]
    pub fn eval_value(&self, val: &AbilityValue, rank: usize) -> Dec {
        self.eval_value_with(val, rank, |_| false)
    }

    #[must_use]
    pub fn eval_value_with(
        &self,
        val: &AbilityValue,
        rank: usize,
        extra_bonus: impl Fn(&str) -> bool,
    ) -> Dec {
        let mut out = val.at(rank);
        for &(bonus_key, bonus) in val.bonuses {
            match bonus {
                Bonus::HeroLevels { add, every } => {
                    if self.hero_level > 0 && every > 0 {
                        #[expect(
                            clippy::arithmetic_side_effects,
                            clippy::integer_division,
                            reason = "guarded by every > 0 on unsigned u8 operands"
                        )]
                        let steps = i32::from(self.hero_level / every);
                        out = out.saturating_add_scaled(add, steps);
                    }
                }
                _ => {
                    if self.has_bonus(bonus_key) || extra_bonus(bonus_key) {
                        out = bonus.applied(out, rank);
                    }
                }
            }
        }
        out
    }
}

/// The item held in `slot` of `unit` (`ItemSlot::TOWN_PORTAL` or bag index).
#[must_use]
pub fn item_in(unit: &UnitView, slot: ItemSlot) -> Option<&ItemView> {
    if slot == ItemSlot::TOWN_PORTAL {
        unit.town_portal.as_ref()
    } else {
        unit.items.get(usize::from(slot.index()))?.as_ref()
    }
}

/// The item held in `slot` of `unit`, resolving `ItemSlot::NEUTRAL` against `neutral`.
#[must_use]
pub fn item_in_with_neutral<'a>(
    unit: &'a UnitView,
    slot: ItemSlot,
    neutral: Option<&'a ItemView>,
) -> Option<&'a ItemView> {
    if slot == ItemSlot::NEUTRAL {
        neutral
    } else {
        item_in(unit, slot)
    }
}

/// Represents the equipped neutral artifact in the inventory slot API.
#[must_use]
pub fn neutral_as_item(eq: NeutralEquipmentView, owner: SlotId) -> Option<ItemView> {
    let artifact = eq.artifact?;
    let def = item_def(artifact)?;
    Some(ItemView {
        id: artifact,
        level: 1,
        // When the equipped Gris-Gris is used its only charge removes the artifact.
        // The accumulated gold is a modifier counter, never an item charge.
        charges: (artifact == ItemId::GRISGRIS).then_some(1),
        mode: None,
        aim: def.aim,
        owner,
        dispenser: None,
        rune: None,
        expires_in: None,
        on: eq.own.and_then(|own| own.on),
        own: eq.own.map(|own| dotaoss_proto::OwnItemView {
            cooldown: own.cooldown,
            mute_left: Ticks::ZERO,
            mana_cost: own.mana_cost,
            range: own.range.or(Some(def.cast_range)),
            recharge_left: Ticks::ZERO,
            selling: false,
            locked: false,
            disassembly: None,
            sell_price: None,
            rune_left: None,
        }),
    })
}

/// Cast timing facts of an ability or item order on `body`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastDef {
    pub ability: Option<AbilityId>,
    pub immediate: bool,
    pub ignores_channel: bool,
    pub point: u32,
}

/// The ability or item definition a cast or use names on `body`.
#[must_use]
pub fn cast_def(body: &UnitView, neutral: Option<ItemId>, order: &Order) -> Option<CastDef> {
    match *order {
        Order::Cast { slot, .. } => {
            let id = body.abilities.get(usize::from(slot.index()))?.id;
            crate::ability_def(id).map(|def| CastDef {
                ability: Some(id),
                immediate: def.immediate(),
                ignores_channel: def.ignores_channel(),
                point: def.point,
            })
        }
        Order::Use { slot, .. } => {
            let id = if slot == ItemSlot::NEUTRAL {
                neutral?
            } else {
                item_in(body, slot)?.id
            };
            item_def(id).map(|def| CastDef {
                ability: None,
                immediate: def.immediate,
                ignores_channel: def.ignores_channel,
                point: def.point,
            })
        }
        _ => None,
    }
}

/// What whole-point wire mana proves about paying a nonnegative cost.
/// A positive fractional pool is shown as one, so one cannot prove a one-point cost.
pub fn mana_affordability(mana: i32, cost: i32) -> Verdict {
    if cost < 0 {
        return Verdict::Unknown(UnknownReason::MalformedView);
    }
    if mana == 1 && cost == 1 {
        return Verdict::Unknown(UnknownReason::RoundedMana);
    }
    Verdict::from_check(mana >= cost, RejectReason::NotEnoughMana)
}

pub(super) fn has_effect(unit: &UnitView, id: EffectId) -> bool {
    unit.effects
        .iter()
        .take(dotaoss_proto::limits::MAX_EFFECTS_PER_UNIT)
        .any(|effect| effect.id == id)
}

pub(super) fn illusion(unit: &UnitView) -> bool {
    has_effect(unit, EffectId::ILLUSION)
}

/// Whether `unit` is a clone body of its seat's hero: a non-illusion hero holding an ability that
/// fields clone bodies (or an active Tempest Double / Nothl Projection clone effect, including
/// stolen/drafted clones whose own ability bar omits the summoning spell) and standing on no
/// seat's scoreboard. Its bag is its main's, mirrored.
#[must_use]
pub fn clone_body(view: &WorldView, unit: &UnitView) -> bool {
    unit.kind == UnitKind::Hero
        && !illusion(unit)
        && (unit
            .abilities
            .iter()
            .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
            .any(|ability| crate::fields_clone_bodies(ability.id))
            || has_effect(unit, EffectId::TEMPEST_DOUBLE_PENALTY)
            || has_effect(unit, EffectId::NOTHL_PROJECTION_SOUL))
        && view
            .players
            .iter()
            .all(|player| player.unit != Some(unit.id))
}

/// Whether `unit` carries a copy of another body's bag: an illusion's or a clone body's.
pub(super) fn copied_bag(view: &WorldView, unit: &UnitView) -> bool {
    illusion(unit) || clone_body(view, unit)
}

/// Whether `unit` is a non-hero specialist body that carries a hero-grade physical inventory
/// (Lone Druid's Spirit Bear).
pub(super) fn spirit_bear(unit: &UnitView) -> bool {
    unit.kind == UnitKind::CreepHero
        && unit
            .abilities
            .iter()
            .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
            .any(|ability| crate::carries_hero_bag(ability.id))
}

/// Whether `unit` carries an inventory bag (`Hero`, `Courier`, or Spirit Bear).
pub(super) fn has_bag(unit: &UnitView) -> bool {
    matches!(unit.kind, UnitKind::Hero | UnitKind::Courier) || spirit_bear(unit)
}

/// Whether `unit` counts as a hero-grade bag for receiving hero-only items (`Hero` non-illusion
/// or Spirit Bear), matching server `World::may_receive_item`.
pub(super) fn has_hero_bag(unit: &UnitView) -> bool {
    (unit.kind == UnitKind::Hero && !illusion(unit)) || spirit_bear(unit)
}

pub(super) fn knows_ability(unit: &UnitView, id: AbilityId) -> bool {
    unit.abilities
        .iter()
        .take(dotaoss_proto::limits::MAX_ABILITY_SLOTS)
        .any(|ability| ability.id == id && ability.level.is_some_and(|level| level > 0))
}

pub(super) fn active_items(unit: &UnitView) -> impl Iterator<Item = &ItemView> {
    unit.items
        .iter()
        .take(crate::rules::INVENTORY_SLOTS)
        .flatten()
        .filter(|item| item.mute_left() == Ticks::ZERO)
}

/// Whether `unit` carries an active Aghanim's Scepter in its inventory.
#[must_use]
pub fn carries_scepter(unit: &UnitView) -> bool {
    active_items(unit).any(|item| item.id == crate::SCEPTER_ITEM)
}

/// Whether `unit` holds an Aghanim's Shard that waits in an active slot for its option to be
/// chosen.
#[must_use]
pub fn carries_shard(unit: &UnitView) -> bool {
    active_items(unit).any(|item| item.id == crate::SHARD_ITEM)
}

pub(super) fn knows_ability_or_innate(unit: &UnitView, id: AbilityId) -> bool {
    knows_ability(unit, id)
        || (!illusion(unit)
            && unit
                .hero
                .and_then(crate::hero_def)
                .and_then(|hero| hero.innate)
                == Some(id))
}

/// Mana available for cast/item costs (`i32::MAX` for Blood Magic, which spends health).
#[must_use]
pub fn mana_for_costs(unit: &UnitView) -> i32 {
    if knows_ability_or_innate(unit, AbilityId::BLOOD_MAGIC) {
        i32::MAX
    } else {
        unit.mana
    }
}

/// Whether an ability could go off now, before checking a target. Use the caster's live
/// seat snapshot, which includes admission evidence for the caster's side.
/// A visible silence bars it, and a visible root or leash a root-sensitive cast. Effects that
/// may apply control under conditions the view does not expose can leave readiness unknown.
/// Channeling does not bar it. A stun does, though an order to cast it is taken and waits
/// ([`dispose`](crate::dispose)). This does not promise an effect will occur.
pub fn ability_readiness(unit: &UnitView, ability: &AbilityView) -> Verdict {
    let (blocked, mana) = ability_blocked_and_mana(unit, ability, false, OwnerUpgrades::default());
    let held = if casts_through_stun(unit, ability) {
        Verdict::Legal
    } else {
        stun_verdict(unit)
    };
    blocked.and(held).and(mana)
}

/// Whether what the unit does now goes off now, as far as a stun is concerned.
fn stun_verdict(unit: &UnitView) -> Verdict {
    if observed_control(unit).held {
        return Verdict::Illegal(RejectReason::Disabled);
    }
    possible_control_verdict(unit, ModFlags::STUNNED)
}

/// Whether what the owner is known to hold lets `ability` start while its caster is disabled:
/// Refraction with Aghanim's Shard (`cast_while_disabled`), and Battle Trance with its
/// strong-dispel talent (`strong_dispel`), as the world's control rules grant them.
fn casts_while_disabled(unit: &UnitView, ability: &AbilityView, owner: OwnerUpgrades) -> bool {
    let key = match ability.id {
        AbilityId::REFRACTION => "cast_while_disabled",
        AbilityId::BATTLE_TRANCE => "strong_dispel",
        _ => return false,
    };
    let Some(value) = crate::ability_def(ability.id)
        .and_then(|def| crate::ability_data(def.key))
        .and_then(|data| data.find(key))
    else {
        return false;
    };
    let context = TargetingContext::from_unit(unit).with_owner(owner);
    #[expect(
        clippy::arithmetic_side_effects,
        reason = "max(1) guarantees the minuend is at least 1"
    )]
    let rank = usize::from(ability.level.unwrap_or(0).max(1) - 1);
    context.eval_value(value, rank).0 > 0
}

/// Whether `ability` is cast through a stun, by its script or by what its owner is seen to hold.
pub(crate) fn casts_through_stun(unit: &UnitView, ability: &AbilityView) -> bool {
    crate::ability_def(ability.id).is_some_and(|def| def.cast_while_stunned)
        || (ability.id == AbilityId::URSA_ENRAGE && carries_scepter(unit))
        || casts_while_disabled(unit, ability, OwnerUpgrades::default())
        || self_petrified_smash(unit, ability)
}

/// Splits ability readiness into `(pre_target_blocked, post_target_mana)` matching the server's
/// `cast_blocked -> target -> check_cast_mana` order.
pub(super) fn ability_blocked_and_mana(
    unit: &UnitView,
    ability: &AbilityView,
    has_blessing: bool,
    owner: OwnerUpgrades,
) -> (Verdict, Verdict) {
    if unit.hp <= 0 {
        return (Verdict::Illegal(RejectReason::HeroDead), Verdict::Legal);
    }
    let Some(def) = crate::ability_def(ability.id).filter(|def| {
        !def.every_unit
            && !matches!(
                def.id,
                AbilityId::CAPTURE | AbilityId::LAMP_USE | AbilityId::TWIN_GATE_WARP
            )
            && !(def.id == AbilityId::DIVIDED_WE_STAND && ability.passive)
    }) else {
        return (Verdict::Illegal(RejectReason::EmptySlot), Verdict::Legal);
    };
    let effective = AbilityDef {
        passive: ability.passive,
        ..*def
    };
    let enrage_while_disabled =
        ability.id == AbilityId::URSA_ENRAGE && (has_blessing || carries_scepter(unit));
    let oo_in_duel = matches!(
        ability.id,
        AbilityId::OVERWHELMING_ODDS | AbilityId::PRESS_THE_ATTACK
    ) && has_effect(unit, EffectId::DUEL);
    let disable_exempt = enrage_while_disabled || casts_while_disabled(unit, ability, owner);
    let control = observed_control(unit);
    // A fear silences as well, which what casts through a fear does not heed: whether a silence
    // of its own holds beside the fear the view does not say.
    let silence_hidden =
        control.silenced && control.feared && (disable_exempt || def.cast_while_stunned);
    if let Some(reason) = cast_refusal(
        &effective,
        CastConditions {
            illusion: illusion(unit) && !has_effect(unit, EffectId::VENGEANCE_HYBRID),
            level: ability.level.unwrap_or(0),
            cooldown: ability.cooldown_left().count(),
            feared: control.feared && !disable_exempt,
            hexed: control.hexed,
            rooted: control.rooted || control.leashed,
            muted: control.muted,
            silenced: control.silenced && !silence_hidden && !oo_in_duel,
        },
    ) {
        return (Verdict::Illegal(reason), Verdict::Legal);
    }
    let mut blocked = Verdict::Legal;
    if def.behavior.has(crate::Behavior::AFFECTED_BY_MUTE)
        && possible_control(unit, ModFlags::MUTED)
    {
        blocked = blocked.and(Verdict::Unknown(UnknownReason::HiddenState));
    }
    if def.root_disables() && possible_control(unit, ModFlags::LEASHED) {
        blocked = blocked.and(Verdict::Unknown(UnknownReason::RootState));
    }
    if (!def.cast_while_stunned && !disable_exempt && possible_control(unit, ModFlags::FEARED))
        || (silence_hidden && !def.cast_while_silenced())
    {
        blocked = blocked.and(Verdict::Unknown(UnknownReason::HiddenState));
    }
    let mana = ability
        .mana_cost()
        .map_or(Verdict::Unknown(UnknownReason::HiddenState), |cost| {
            mana_affordability(mana_for_costs(unit), cost)
        });
    (blocked, mana)
}

/// Whether an item's ordinary use could go off now, before choosing a target. As with
/// [`ability_readiness`], the view must be from its own side. Giving an item to an ally
/// may bypass cooldown and mana and is handled by the complete order check instead.
pub fn item_readiness(unit: &UnitView, slot: ItemSlot, item: &ItemView) -> Verdict {
    let (pre, mana, ctrl) = item_stages(unit, slot, item, false);
    let ready = pre.and(mana).and(ctrl).and(stun_verdict(unit));
    if item_def(item.id).is_some_and(|def| def.mana_deficit) {
        ready.and(mana_deficit(unit))
    } else {
        ready
    }
}

/// Splits item readiness into `(pre_target, post_target_mana, post_target_control)` matching
/// `World::check_item_use`: `usable + ready -> target -> mana -> control -> mana_deficit -> scroll`.
pub(super) fn item_stages(
    unit: &UnitView,
    slot: ItemSlot,
    item: &ItemView,
    gives: bool,
) -> (Verdict, Verdict, Verdict) {
    if unit.hp <= 0 {
        return (
            Verdict::Illegal(RejectReason::HeroDead),
            Verdict::Legal,
            Verdict::Legal,
        );
    }
    let def = match item_in_usable_slot(item, slot) {
        Ok(def) => def,
        Err(reason) => return (Verdict::Illegal(reason), Verdict::Legal, Verdict::Legal),
    };
    // The projected aim is the effective one: an upgrade can make a passive entry usable.
    if let Err(reason) = crate::item_usability(item.aim, item.mute_left().count(), illusion(unit)) {
        return (Verdict::Illegal(reason), Verdict::Legal, Verdict::Legal);
    }
    let needs_charge = def.charges > 0 || def.cast_charges > 0;
    if needs_charge && item.charges.is_none() {
        return (
            Verdict::Unknown(UnknownReason::MalformedView),
            Verdict::Legal,
            Verdict::Legal,
        );
    }
    let pre = if let Err(reason) = crate::item_readiness(
        item.cooldown_left() > Ticks::ZERO,
        gives,
        item.charges.is_some(),
        item.charges.unwrap_or(0),
        item.rune.is_some(),
    ) {
        Verdict::Illegal(reason)
    } else {
        Verdict::Legal
    };
    let mana = if gives {
        Verdict::Legal
    } else {
        mana_affordability(mana_for_costs(unit), item.mana_cost())
    };
    let control = refusing_control(unit);
    let ctrl = if !control.allows(Act::Item)
        || (def.behavior.has(crate::Behavior::ROOT_DISABLES) && !control.allows_teleport())
    {
        Verdict::Illegal(RejectReason::Disabled)
    } else if def.behavior.has(crate::Behavior::ROOT_DISABLES)
        && possible_control(unit, ModFlags::LEASHED)
    {
        Verdict::Unknown(UnknownReason::RootState)
    } else {
        possible_control_verdict(unit, ITEM_CONTROLS)
    };
    (pre, mana, ctrl)
}

/// What bars the use of an item, but for a stun or a taunt.
const ITEM_CONTROLS: ModFlags = ModFlags::MUTED.and(ModFlags::FEARED);

/// The observed controls that refuse an order the moment it is given. Neither a stun nor a taunt
/// is one of them: both hold the order until they end ([`dispose`](crate::dispose)).
pub(super) fn refusing_control(unit: &UnitView) -> ActionControl {
    ActionControl {
        held: false,
        taunted: false,
        ..observed_control(unit)
    }
}

pub(super) fn possible_control(unit: &UnitView, flags: ModFlags) -> bool {
    unit.effects
        .iter()
        .take(dotaoss_proto::limits::MAX_EFFECTS_PER_UNIT)
        .any(|effect| (projected_order_controls(effect.id).0 & flags.0) != 0)
}

/// Whether the unit's controls let it use an item, now or once a stun or taunt is over.
pub(super) fn item_use_control(unit: &UnitView) -> Verdict {
    if !refusing_control(unit).allows(Act::Item) {
        return Verdict::Illegal(RejectReason::Disabled);
    }
    possible_control_verdict(unit, ITEM_CONTROLS)
}

/// As [`item_use_control`], for what is done to an item at once and neither stun nor taunt can hold back.
pub(super) fn item_handling_control(unit: &UnitView) -> Verdict {
    if !observed_control(unit).allows(Act::Item) {
        return Verdict::Illegal(RejectReason::Disabled);
    }
    possible_control_verdict(
        unit,
        ITEM_CONTROLS.and(ModFlags::STUNNED).and(ModFlags::TAUNTED),
    )
}

fn possible_control_verdict(unit: &UnitView, flags: ModFlags) -> Verdict {
    if possible_control(unit, flags) {
        Verdict::Unknown(UnknownReason::HiddenState)
    } else {
        Verdict::Legal
    }
}

/// Whether the shown pool proves a non-zero mana capacity (Dota 7.42a: Enchanted Mango
/// is usable even at full mana as long as the receiver has a positive maximum mana pool).
/// At a floored zero maximum it cannot distinguish zero capacity from a small positive pool.
pub fn mana_deficit(unit: &UnitView) -> Verdict {
    if unit.max_mana < 0 || unit.mana < 0 {
        return Verdict::Illegal(RejectReason::NotReady);
    }
    if unit.max_mana > 0 {
        return Verdict::Legal;
    }
    Verdict::Unknown(UnknownReason::RoundedMana)
}

/// Resource-only readiness for a slot hint or a projected mana budget. Caster state and
/// targets need the full readiness/order APIs. Unknown mana is deliberately retained.
pub fn ability_resources(ability: &AbilityView, mana: i32) -> Verdict {
    let (Some(level), Some(cost)) = (ability.level, ability.mana_cost()) else {
        return Verdict::Unknown(UnknownReason::HiddenState);
    };
    if let Some(reason) =
        crate::ability_resource_refusal(ability.passive, level, ability.cooldown_left().count())
    {
        return Verdict::Illegal(reason);
    }
    mana_affordability(mana, cost)
}

/// Resource-only ordinary item use. A stored rune needs no charge. This says nothing
/// about caster control, inventory copies or the recipient's mana deficit.
pub fn item_resources(item: &ItemView, slot: ItemSlot, mana: i32) -> Verdict {
    match item_in_usable_slot(item, slot)
        .and_then(|_| crate::item_usability(item.aim, item.mute_left().count(), false))
    {
        Ok(_) => item_resource_check(item, mana, false),
        Err(reason) => Verdict::Illegal(reason),
    }
}

pub(super) fn item_in_usable_slot(
    item: &ItemView,
    slot: ItemSlot,
) -> Result<&'static ItemDef, RejectReason> {
    let def = item_def(item.id).ok_or(RejectReason::EmptySlot)?;
    crate::can_use_item_slot(usize::from(slot.index()), def)
        .then_some(def)
        .ok_or(RejectReason::WrongTargetKind)
}

fn self_petrified_smash(unit: &UnitView, ability: &AbilityView) -> bool {
    ability.id == AbilityId::BOULDER_SMASH
        && unit.effects.iter().any(|effect| {
            effect.id == EffectId::EARTH_SPIRIT_PETRIFIED && effect.caster == Some(unit.id)
        })
}

fn item_resource_check(item: &ItemView, mana: i32, gives: bool) -> Verdict {
    if let Err(reason) = crate::item_readiness(
        item.cooldown_left() > Ticks::ZERO,
        gives,
        item.charges.is_some(),
        item.charges.unwrap_or(0),
        item.rune.is_some(),
    ) {
        return Verdict::Illegal(reason);
    }
    if gives {
        Verdict::Legal
    } else {
        mana_affordability(mana, item.mana_cost())
    }
}
