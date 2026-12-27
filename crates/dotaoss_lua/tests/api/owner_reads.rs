//! Reads that depend on what a seat knows of its hero's upgrades and talents.

use crate::support;

use dotaoss_bot_sdk::BotSession;
use dotaoss_lua::{Limits, ScriptKind};
use dotaoss_proto::{AbilityId, HeroId, SlotId, TalentSlot, Team};

fn run(session: &BotSession, source: &str) {
    let mut lua = support::seat_team(
        Team::Radiant,
        SlotId::of::<0>(),
        HeroId::SHADOW_FIEND,
        Limits::DEFAULT,
        support::DEFAULT_KEYS,
    );
    lua.add_script(
        SlotId::of::<0>(),
        ScriptKind::Takeover,
        "owner_reads",
        source.as_bytes(),
    )
    .expect("source");
    let turn = lua.think(session).expect("think");
    support::assert_ran_clean(&turn);
}

#[test]
fn has_scepter_reads_the_scepter_in_effect_for_its_own_seat() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    run(
        &sessions[0],
        "function Think() assert(not GetBot():HasScepter(), 'no Scepter yet') end",
    );
    support::advance(&mut sessions[0], |view| {
        let own = view
            .units
            .iter_mut()
            .find(|unit| unit.owner == Some(SlotId::of::<0>()) && unit.hero.is_some());
        own.expect("own hero").upgrades.scepter = true;
    });
    run(
        &sessions[0],
        "function Think() assert(GetBot():HasScepter(), 'a Scepter in effect') end",
    );
}

/// Build 6997 `special_bonus_unique_nevermore_7` adds 30 to Shadowraze's `stack_bonus_damage`.
#[test]
fn special_values_include_the_owners_learned_talents() {
    let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
    let level = sessions[0]
        .own_hero()
        .and_then(|hero| {
            hero.abilities
                .iter()
                .find(|held| held.id == AbilityId::RAZE_NEAR)
        })
        .expect("Shadowraze")
        .level;
    let base =
        dotaoss_bot_sdk::ability_value(AbilityId::RAZE_NEAR, level.unwrap(), "stack_bonus_damage")
            .expect("a stack bonus")
            .0
            / 1000;
    support::advance(&mut sessions[0], |view| {
        let own = view
            .talents
            .iter_mut()
            .find(|row| row.slot == SlotId::of::<0>());
        let own = own.expect("own talents");
        own.learned = own
            .learned
            .with(TalentSlot::of::<1>())
            .expect("valid talent slot");
    });
    run(
        &sessions[0],
        &format!(
            "function Think() local raze=GetBot():GetAbilityByName('nevermore_shadowraze1') \
             assert(raze:GetSpecialValueInt('stack_bonus_damage')=={}, 'talented int') \
             assert(raze:GetSpecialValueFloat('stack_bonus_damage')=={}, 'talented float') end",
            base + 30,
            base + 30
        ),
    );
}

/// Each of these build 6997 abilities can turn its caster invisible once learned.
#[test]
fn learned_invisibility_abilities_count_for_has_invisibility() {
    for ability in [
        AbilityId::BLUR,
        AbilityId::GHOST_WALK,
        AbilityId::RAVENS_VEIL,
        AbilityId::BURROW,
        AbilityId::SILENT_AS_THE_GRAVE,
    ] {
        let (_, mut sessions) = support::local(&[Team::Radiant, Team::Dire]);
        let own = sessions[0].own_hero().expect("own hero").id;
        support::advance(&mut sessions[0], |view| {
            let hero = view.units.iter_mut().find(|unit| unit.id == own);
            let hero = hero.expect("own hero in view");
            let mut learned = hero.abilities[0];
            learned.id = ability;
            learned.level = Some(1);
            hero.abilities[0] = learned;
        });
        run(
            &sessions[0],
            "function Think() assert(GetBot():HasInvisibility(false), 'learned invisibility') end",
        );
    }
}
