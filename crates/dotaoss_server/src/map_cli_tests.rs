use clap::{Parser, error::ErrorKind};

use crate::Args;

#[test]
fn map_cli_accepts_each_registered_map_and_rule_preset() {
    for (name, id) in [
        ("dota", dotaoss_core::DOTA_ID),
        ("demo", dotaoss_core::DEMO_ID),
    ] {
        let args = Args::try_parse_from(["dotaoss_server", "--map", name]).expect("registered map");
        assert_eq!(args.map, id);
        assert_eq!(args.rules, dotaoss_proto::RulePreset::Default);
    }
    for (name, preset) in [
        ("default", dotaoss_proto::RulePreset::Default),
        ("solo_mid", dotaoss_proto::RulePreset::SoloMid),
        ("hero_demo", dotaoss_proto::RulePreset::HeroDemo),
        ("captains_mode", dotaoss_proto::RulePreset::CaptainsMode),
    ] {
        let args = Args::try_parse_from(["dotaoss_server", "--rules", name]).expect("rule preset");
        assert_eq!(args.rules, preset);
    }
}

#[test]
fn map_cli_rejects_unknown_and_retired_maps_with_supported_names_in_the_error() {
    for bad in [
        "0",
        "1",
        "2",
        "3",
        "4",
        "65535",
        "not-a-map",
        "solo_mid",
        "-1",
    ] {
        let error = Args::try_parse_from(["dotaoss_server", &format!("--map={bad}")])
            .expect_err("unknown or retired maps must not fall back to dota");

        assert_eq!(error.kind(), ErrorKind::ValueValidation);
        assert!(
            error
                .to_string()
                .contains(&format!("unsupported map '{bad}'")),
            "{error}"
        );
        assert!(
            error.to_string().contains("expected 'dota' or 'demo'"),
            "{error}"
        );
    }
    for bad in ["turbo", "0", "2", "skirmish"] {
        let error = Args::try_parse_from(["dotaoss_server", &format!("--rules={bad}")])
            .expect_err("unknown rules preset must be rejected");
        assert_eq!(error.kind(), ErrorKind::ValueValidation);
        assert!(
            error
                .to_string()
                .contains("expected 'default', 'solo_mid', 'hero_demo', or 'captains_mode'"),
            "{error}"
        );
    }
}

#[test]
fn map_cli_default_stays_dota_with_default_rules() {
    let args = Args::try_parse_from(["dotaoss_server"]).expect("default arguments");

    assert_eq!(args.map, dotaoss_core::DOTA_ID);
    assert_eq!(args.rules, dotaoss_proto::RulePreset::Default);
}

#[test]
fn objectives_and_runes_are_sets_by_name_and_what_a_map_does_not_play_fails_before_ready() {
    use dotaoss_proto::{ObjectiveKind, ObjectiveSet, RuneSet};
    let args = Args::try_parse_from(["dotaoss_server", "--objectives", "outposts,shrines"])
        .expect("objective names");
    assert_eq!(
        args.objectives,
        Some(ObjectiveSet::of(ObjectiveKind::Outposts).with(ObjectiveKind::Shrines))
    );
    assert_eq!(args.runes, None, "absent: the ruleset's default");
    let none = Args::try_parse_from([
        "dotaoss_server",
        "--map",
        "dota",
        "--rules",
        "solo_mid",
        "--objectives",
        "none",
    ])
    .expect("none is a set");
    assert_eq!(none.objectives, Some(ObjectiveSet::NONE));
    assert!(crate::check_opts(&crate::server_opts(&none).expect("options")).is_ok());
    for bad in [["--objectives", "towers"], ["--runes", "gold"]] {
        let error =
            Args::try_parse_from(["dotaoss_server", bad[0], bad[1]]).expect_err("no such kind");
        assert_eq!(error.kind(), ErrorKind::ValueValidation, "{bad:?}");
    }
    // The demo map holds Roshan's pit, but has no rune spots and no Twin Gates.
    for map in ["dota", "demo"] {
        for (asked, refused_on) in [
            (["--objectives", "roshan"], &[][..]),
            (["--runes", "bounty"], &["demo"][..]),
            (["--objectives", "twin_gates"], &["demo"][..]),
        ] {
            let args = Args::try_parse_from([
                "dotaoss_server",
                "--map",
                map,
                asked[0],
                asked[1],
                "--cheats",
            ])
            .expect("a set by name");
            let opts = crate::server_opts(&args).expect("options");
            match crate::check_opts(&opts) {
                Err(refused) => {
                    assert!(refused_on.contains(&map), "{map} {asked:?}: {refused}");
                    assert!(refused.contains(&format!("map '{map}'")), "{refused}");
                }
                Ok(()) => assert!(!refused_on.contains(&map), "{map} {asked:?} not refused"),
            }
        }
    }
    let all = Args::try_parse_from(["dotaoss_server", "--runes", "all"]).expect("all is a set");
    assert_eq!(all.runes, Some(RuneSet::ALL));
}

#[test]
fn every_map_and_preset_defaults_to_rules_the_map_plays_and_solo_mid_to_none() {
    use dotaoss_proto::{ObjectiveSet, RulePreset, RuneSet};
    for map in &dotaoss_core::MAPS {
        for preset in RulePreset::ALL {
            let rules = dotaoss_core::preset_rules(map, preset);
            assert!(
                rules.wave_lanes.without(map.playable_lanes()).is_empty()
                    && rules
                        .objectives
                        .without(map.playable_objectives())
                        .is_empty()
                    && rules.runes.without(map.playable_runes()).is_empty(),
                "map {} preset {preset}",
                map.name
            );
        }
    }
    let mid = dotaoss_core::rules_for(dotaoss_core::DOTA_ID, RulePreset::SoloMid);
    assert_eq!(
        (mid.objectives, mid.runes),
        (ObjectiveSet::NONE, RuneSet::NONE),
        "solo_mid stands no objective and spawns no rune unless asked"
    );
}

#[test]
fn public_profile_launch_context_is_explicit_and_bounded_before_ready() {
    let args = parse_profile_args([
        "dotaoss_server",
        "--matchmaker",
        "wss://match.example/control",
        "--profile-accounts",
        "42,-",
    ])
    .expect("public launch context");
    let opts = crate::server_opts(&args).expect("options");
    let profiles = crate::launch_profiles(&args, opts.players)
        .expect("launch context")
        .expect("known context");
    assert_eq!(profiles.matchmaker(), Some("wss://match.example/control"));
    assert_eq!(profiles.account(0), Some(42));
    assert_eq!(profiles.account(1), None);
    let local = parse_profile_args(["dotaoss_server"]).expect("local");
    assert_eq!(
        crate::launch_profiles(&local, 2).expect("local launch"),
        None,
        "without a maker or accounts no Profiles record is requested"
    );
    for accounts in ["0,-", "42", "42,-,-", "a,-"] {
        let args = parse_profile_args(["dotaoss_server", "--profile-accounts", accounts]);
        assert!(
            args.is_err() || crate::server_opts(&args.expect("parsed")).is_err(),
            "bad mapping must fail before READY"
        );
    }
    for uri in [
        "wss://user:secret@example.org",
        "wss://example.org/?secret=x",
        "",
    ] {
        assert!(parse_profile_args(["dotaoss_server", "--matchmaker", uri]).is_err());
    }
}

#[test]
fn absent_matchmaker_with_public_accounts_does_not_prevent_a_match_start() {
    let mut args = parse_profile_args([
        "dotaoss_server",
        "--matchmaker",
        "wss://match.example/control",
        "--profile-accounts",
        "42,-",
    ])
    .expect("explicit args override the environment");
    args.matchmaker = None;
    assert!(
        crate::launch_profiles(&args, 2).is_ok(),
        "an unknown identity is not a contradictory roster"
    );
}

fn parse_profile_args<const N: usize>(args: [&str; N]) -> Result<Args, clap::Error> {
    use clap::{CommandFactory, FromArgMatches};
    let matches = Args::command()
        .mut_arg("matchmaker", |arg| arg.env(None::<&str>))
        .mut_arg("profile_accounts", |arg| arg.env(None::<&str>))
        .try_get_matches_from(args)?;
    Args::from_arg_matches(&matches)
}

#[test]
fn a_local_matchmaker_address_is_replaced_by_explicit_no_matchmaker_provenance() {
    for value in [
        "ws://127.0.0.1:7000",
        "ws://192.168.1.5",
        "ws://169.254.2.1",
        "ws://control",
    ] {
        let args = parse_profile_args([
            "dotaoss_server",
            "--matchmaker",
            value,
            "--profile-accounts",
            "42,-",
        ])
        .expect("a local launcher may still run");
        let context = crate::launch_profiles(&args, 2)
            .expect("launch")
            .expect("explicit nonshareable origin");
        assert_eq!(context.matchmaker(), None);
        assert_eq!(context.account(0), None);
    }
}

#[test]
fn rules_identity_option_does_not_require_a_match_configuration() {
    let args =
        <crate::Args as clap::Parser>::try_parse_from(["dotaoss_server", "--rules-identity"])
            .expect("identity probe");
    assert!(args.rules_identity);
    assert!(!args.wire_fingerprint);
    assert_eq!(
        dotaoss_proto::fingerprint_to_hex(dotaoss_core::BUILD_FINGERPRINT).len(),
        16
    );
}

#[test]
fn reservation_versions_are_separate_bounded_fields() {
    use dotaoss_server::lobby::VersionSource;
    let key = dotaoss_proto::SeatKey([1; 32]).to_hex();
    let seat = crate::reservation(0, &format!("{key}:0:engine:bot:v=76312c2028783a7929")).unwrap();
    assert_eq!(seat.name, "engine");
    assert_eq!(seat.version, VersionSource::Fixed(Some("v1, (x:y)".into())));
    let literal = crate::reservation(0, &format!("{key}:0:literal:v=build")).unwrap();
    assert_eq!(literal.name, "literal:v=build");
    assert_eq!(literal.version, VersionSource::Fixed(None));
    for untagged in [
        format!("{key}:name"),
        format!("{key}:0:name"),
        format!("{key}:1:name:bot"),
    ] {
        assert_eq!(
            crate::reservation(0, &untagged).unwrap().version,
            VersionSource::Fixed(None),
            "{untagged}: an untagged entry never trusts the client's claim"
        );
    }
    let human = crate::reservation(0, &format!("{key}:0:person:human:v=-")).unwrap();
    assert_eq!(human.version, VersionSource::Fixed(None));
    for invalid in ["", "0a", "207631", "xyz"] {
        assert_eq!(
            crate::reservation(0, &format!("{key}:0:engine:bot:v={invalid}")).unwrap_err(),
            "invalid reserved version"
        );
    }
    let excessive = "78".repeat(33);
    assert_eq!(
        crate::reservation(0, &format!("{key}:0:engine:bot:v={excessive}")).unwrap_err(),
        "invalid reserved version"
    );
}

#[test]
fn the_captains_mode_preset_requires_5v5_dota_and_defaults_to_ten_unique_seats() {
    let args = Args::try_parse_from(["dotaoss_server", "--rules", "captains_mode"])
        .expect("captains mode args");
    let opts = crate::server_opts(&args).expect("options");
    assert_eq!(opts.players, 10);
    assert!(!opts.same_heroes);
    assert!(opts.neutral_items);
    assert!(crate::check_opts(&opts).is_ok());

    for bad in [
        &["--rules", "captains_mode", "--map", "demo"][..],
        &["--rules", "captains_mode", "--players", "2"][..],
        &["--rules", "captains_mode", "--dummy-seat"][..],
        &["--rules", "captains_mode", "--seated-start"][..],
        &[
            "--rules",
            "captains_mode",
            "--heroes",
            "0,1,2,3,4,5,6,7,8,9",
        ][..],
    ] {
        let args = Args::try_parse_from(["dotaoss_server"].into_iter().chain(bad.iter().copied()))
            .expect("parsed");
        let opts = crate::server_opts(&args).expect("options");
        assert!(
            crate::check_opts(&opts).is_err(),
            "{bad:?} must be refused for captains_mode"
        );
    }
}

#[test]
fn the_hero_demo_preset_starts_only_with_cheats_on() {
    for (extra, refused) in [
        (&[][..], true),
        (&["--cheats"][..], false),
        (&["--lobby-cheats", "--cheats"][..], false),
    ] {
        let args = Args::try_parse_from(
            ["dotaoss_server", "--map", "demo", "--rules", "hero_demo"]
                .into_iter()
                .chain(extra.iter().copied()),
        )
        .expect("parsed");
        let opts = crate::server_opts(&args).expect("options");
        match crate::check_opts(&opts) {
            Err(why) => {
                assert!(refused, "{extra:?}: {why}");
                assert_eq!(why, "rules 'hero_demo' require cheats on (--cheats)");
            }
            Ok(()) => assert!(!refused, "{extra:?} started the hero demo"),
        }
    }
}

#[test]
fn the_ability_draft_flag_refuses_incompatible_options() {
    let ok = Args::try_parse_from(["dotaoss_server", "--ability-draft"]).expect("ad args");
    let ok_opts = crate::server_opts(&ok).expect("options");
    assert!(!ok_opts.same_heroes);
    assert!(crate::check_opts(&ok_opts).is_ok());

    for bad in [
        &["--ability-draft", "--seated-start"][..],
        &["--ability-draft", "--heroes", "0,1"][..],
        &["--ability-draft", "--same-heroes-allowed", "true"][..],
        &["--ability-draft", "--rules", "captains_mode"][..],
    ] {
        let args = Args::try_parse_from(["dotaoss_server"].into_iter().chain(bad.iter().copied()))
            .expect("parsed");
        let opts = crate::server_opts(&args).expect("options");
        assert!(
            crate::check_opts(&opts).is_err(),
            "{bad:?} must be refused for ability draft"
        );
    }
}

#[test]
fn spectators_cli_accepts_off_and_open_and_rejects_delayed() {
    use dotaoss_server::spectators::Spectators;

    for (flag, expected) in [("off", Spectators::Off), ("open", Spectators::Open)] {
        let args = Args::try_parse_from(["dotaoss_server", "--spectators", flag])
            .expect("supported spectator mode");
        assert_eq!(args.spectators, expected);
        assert_eq!(expected.to_string(), flag);
    }
    for bad in ["delayed=30", "delayed=0", "delayed=600", "late"] {
        let error = Args::try_parse_from(["dotaoss_server", "--spectators", bad])
            .expect_err("delayed or unknown spectator mode must be rejected");
        assert_eq!(error.kind(), ErrorKind::ValueValidation);
        assert!(
            error
                .to_string()
                .contains(&format!("'{bad}' is none of off, open")),
            "{error}"
        );
    }
}

#[test]
fn a_match_of_free_picks_defaults_to_half_a_minute_of_strategy_time() {
    let args = Args::try_parse_from(["dotaoss_server"]).expect("default arguments");
    let options = crate::server_opts(&args).expect("options");

    assert_eq!(options.tactical_time, std::time::Duration::from_secs(30));
}

#[test]
fn captains_mode_defaults_to_a_minute_of_strategy_time() {
    let args = Args::try_parse_from(["dotaoss_server", "--rules", "captains_mode"])
        .expect("captains mode");
    let options = crate::server_opts(&args).expect("options");

    assert_eq!(options.tactical_time, std::time::Duration::from_secs(60));
}

#[test]
fn explicit_tactical_secs_overrides_captains_mode_default() {
    let args = Args::try_parse_from([
        "dotaoss_server",
        "--rules",
        "captains_mode",
        "--tactical-secs",
        "15",
    ])
    .expect("captains mode with explicit tactical secs");
    let options = crate::server_opts(&args).expect("options");

    assert_eq!(options.tactical_time, std::time::Duration::from_secs(15));
}
