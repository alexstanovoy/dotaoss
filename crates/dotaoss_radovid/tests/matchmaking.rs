//! dotaoss_radovid against the real radovid service and the real dotaoss_server.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]

mod common;

use std::thread::{self, JoinHandle};

use common::*;
use dotaoss_bot_sdk::{Outcome as Played, play_seat as drive_seat};
use dotaoss_client_sdk::{ClientSession, IssuedOrder, Transport};
use dotaoss_core::fountain_pos;
use dotaoss_proto::{AttackTarget, ClientMsg, HeroId, Order, ServerMsg};
use dotaoss_radovid::proto::*;
use dotaoss_radovid::{Handoff, Tls, spectate, take_seat};

#[test]
fn avatars_cross_the_sdk_service_and_public_profile_and_board_contracts() {
    let env = start();
    let mut alpha = env.account("alpha", AccountKind::Human);
    let mut beta = env.account("beta", AccountKind::Human);
    let (alpha_id, beta_id) = (
        alpha.client.me().expect("alpha").id,
        beta.client.me().expect("beta").id,
    );
    let png = include_bytes!("fixtures/avatar.png");
    let seq = alpha.client.set_avatar(png).expect("send upload");
    let Reply::Avatar {
        account,
        avatar: Some(image),
    } = alpha.reply(seq).expect("upload")
    else {
        panic!("image reply");
    };
    assert_eq!(account, alpha_id);
    assert_eq!(
        image.png,
        radovid::avatar::canonicalize(png).expect("canonical fixture")
    );
    let seq = beta.client.get_avatar(alpha_id).expect("send fetch");
    assert_eq!(
        beta.reply(seq),
        Ok(Reply::Avatar {
            account: alpha_id,
            avatar: Some(image.clone())
        })
    );
    let Reply::Account { account } = beta
        .ask(dotaoss_radovid::proto::ClientMsg::Account { account: alpha_id })
        .expect("profile")
    else {
        panic!("profile");
    };
    assert_eq!(account.avatar, Some(image.version));
    env.rated_fixture(alpha_id, beta_id, RULESET);
    let seq = beta
        .client
        .leaderboard(&solo(), AccountKind::Human, "")
        .expect("board");
    let Reply::LeaderboardPage { page } = beta.reply(seq).expect("board") else {
        panic!("board");
    };
    assert_eq!(
        page.rows
            .iter()
            .find(|row| row.account == alpha_id)
            .expect("row")
            .avatar,
        Some(image.version)
    );
    let mut viewer = env.account("viewer", AccountKind::Human);
    let queries = [
        AvatarQuery {
            account: alpha_id,
            version: None,
        },
        AvatarQuery {
            account: beta_id,
            version: None,
        },
    ];
    let seq = viewer.client.get_avatars(&queries).expect("batch request");
    assert_eq!(
        viewer.reply(seq),
        Ok(Reply::Avatars {
            changes: vec![AvatarChange {
                account: alpha_id,
                avatar: Some(image.clone())
            }],
            answered: 2
        })
    );
    let cached = [
        AvatarQuery {
            account: alpha_id,
            version: Some(image.version),
        },
        queries[1],
    ];
    let seq = viewer
        .client
        .get_avatars(&cached)
        .expect("conditional request");
    assert_eq!(
        viewer.reply(seq),
        Ok(Reply::Avatars {
            changes: Vec::new(),
            answered: 2
        })
    );
    assert!(matches!(
        viewer.client.get_avatars(&[queries[0], queries[0]]),
        Err(dotaoss_radovid::ClientError::Refused(Error::BadAvatarBatch))
    ));
    let seq = alpha.client.remove_avatar().expect("remove request");
    assert!(
        matches!(alpha.reply(seq), Err(Error::Throttled { .. })),
        "removal shares the upload quota"
    );
    let seq = beta.client.remove_avatar().expect("other account removal");
    assert_eq!(
        beta.reply(seq),
        Ok(Reply::Avatar {
            account: beta_id,
            avatar: None
        })
    );
    assert!(matches!(
        alpha.client.set_avatar(&vec![0; MAX_AVATAR_BYTES + 1]),
        Err(dotaoss_radovid::ClientError::Refused(Error::BadAvatar))
    ));
    let mut invalid = env.account("invalid", AccountKind::Human);
    let seq = invalid
        .client
        .set_avatar(b"not a PNG")
        .expect("server validates");
    assert_eq!(invalid.reply(seq), Err(Error::BadAvatar));
    // The 32x32 size avatars had before 256 is refused with the same exact error.
    let mut old_size = env.account("old_size", AccountKind::Human);
    let small = include_bytes!("fixtures/avatar_32.png");
    let seq = old_size.client.set_avatar(small).expect("server validates");
    assert_eq!(old_size.reply(seq), Err(Error::BadAvatar));
    let seq = invalid.client.remove_avatar().expect("another attempt");
    assert!(matches!(invalid.reply(seq), Err(Error::Throttled { .. })));
}

#[test]
fn leaderboard_categories_search_own_rank_and_mode_profiles_cross_the_real_service() {
    let env = start_configured(false, |config| {
        config.limits.leaderboard_size = 1;
        let mut other = config.rulesets[0].clone();
        other.id = "other".into();
        config.rulesets.push(other);
    });
    let alpha = env.account("alpha", AccountKind::Human);
    let mut beta = env.account("beta", AccountKind::Human);
    let bot = env.bot("bot");
    let id = |account: &Account| account.client.me().expect("account").id;
    let (alpha_id, beta_id, bot_id) = (id(&alpha), id(&beta), id(&bot));
    env.rated_fixture(alpha_id, beta_id, RULESET);
    env.rated_fixture(bot_id, alpha_id, RULESET);
    env.rated_fixture(beta_id, bot_id, "other");
    for (kind, prefix, expected_id) in [
        (AccountKind::Human, "", alpha_id),
        (AccountKind::Bot, "", bot_id),
        (AccountKind::Human, "AL", alpha_id),
    ] {
        let seq = beta
            .client
            .leaderboard(&solo(), kind, prefix)
            .expect("request");
        let Reply::LeaderboardPage { page } = beta.reply(seq).expect("leaderboard") else {
            panic!("board reply");
        };
        assert_eq!(page.limit, 1);
        assert_eq!(
            beta.client
                .limits(None)
                .expect("served limits")
                .leaderboard_size,
            1
        );
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].account, expected_id);
        assert_eq!(page.rows[0].kind, kind);
        let own = page
            .own
            .expect("own row independent of category, prefix and top N");
        assert_eq!(
            (own.account, own.kind, own.rank),
            (beta_id, AccountKind::Human, 2)
        );
    }
    let Reply::Account { account } = beta
        .ask(dotaoss_radovid::proto::ClientMsg::Account { account: beta_id })
        .expect("profile")
    else {
        panic!("profile reply");
    };
    assert_eq!(
        account
            .ratings
            .iter()
            .find(|(mode, _)| *mode == solo())
            .expect("mid")
            .1
            .rank,
        Some(2)
    );
    assert_eq!(
        account
            .ratings
            .iter()
            .find(|(mode, _)| mode.0 == "other")
            .expect("other mode")
            .1
            .rank,
        Some(1)
    );
    assert!(matches!(
        beta.client.leaderboard(&solo(), AccountKind::Human, "%"),
        Err(dotaoss_radovid::ClientError::Refused(
            Error::BadLeaderboardSearch
        ))
    ));
    assert_eq!(
        beta.ask(dotaoss_radovid::proto::ClientMsg::Leaderboard {
            ruleset: solo(),
            kind: AccountKind::Human,
            prefix: "%".into()
        }),
        Err(Error::BadLeaderboardSearch)
    );
}

#[test]
fn the_shipped_config_pairs_ranked_and_unranked_mid_and_full_queues() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("radovid.example.toml");
    let config = radovid::config::Config::load(&path).expect("shipped config");
    for mode in ["solo_mid", "full"] {
        let ranked = config
            .rulesets
            .iter()
            .find(|r| r.id == mode)
            .expect("ranked mode");
        assert!(ranked.rated, "{mode} supports ranked play");
        let casual = config
            .rulesets
            .iter()
            .find(|r| r.rating_ruleset.as_deref() == Some(mode))
            .expect("unranked counterpart");
        assert!(!casual.rated);
        assert_eq!(casual.teams, ranked.teams);
        assert!(
            casual.launcher.artifact.is_some(),
            "unranked {mode} keeps game replays"
        );
        assert!(
            casual
                .launcher
                .artifact_args
                .iter()
                .any(|arg| arg == "{artifact}")
        );
    }
}

#[test]
fn shipped_queue_launchers_leave_picks_and_countdowns_to_the_game_server() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("radovid.example.toml");
    let config = radovid::config::Config::load(&path).expect("shipped config");
    for ruleset in config.rulesets.iter().filter(|ruleset| ruleset.has_queue()) {
        let flags = ruleset
            .launcher
            .args
            .iter()
            .map(|arg| arg.split_once('=').map_or(arg.as_str(), |(flag, _)| flag));
        for flag in flags {
            assert!(
                !matches!(flag, "--heroes" | "--start-after-secs"),
                "{} sets {flag}, which overrides its normal hero draft",
                ruleset.id
            );
        }
        assert!(
            ruleset
                .launcher
                .args
                .iter()
                .any(|arg| arg == "--abandon-unjoined"),
            "{} must expire reservations for absent players",
            ruleset.id
        );
    }
}

#[test]
fn accepted_human_matches_open_an_unpicked_draft_before_strategy() {
    for (ruleset, seats) in [
        ("solo_mid", 2),
        ("solo_mid_unranked", 2),
        ("full", 10),
        ("full_unranked", 10),
    ] {
        let env = start_shipped_queues();
        let mode = RulesetId(ruleset.to_owned());
        let mut accounts: Vec<_> = (0..seats)
            .map(|seat| env.account(&format!("{ruleset}_{seat}"), AccountKind::Human))
            .collect();
        for account in &mut accounts {
            let seq = account
                .client
                .queue_with_audiences(&mode, &[Audience::HumansOnly])
                .expect("queue request");
            let reply = account.reply(seq);
            assert!(matches!(reply, Ok(Reply::QueuesJoined { .. })), "{reply:?}");
        }
        let mut accounts: Vec<_> = accounts.iter_mut().collect();
        settle(&mut accounts, |account| account.proposal().is_some());
        for account in &mut accounts {
            let offer = account.proposal().expect("offer");
            let seq = account
                .client
                .accept(offer.proposal)
                .expect("accept request");
            assert_eq!(account.reply(seq), Ok(Reply::Done));
        }
        let handoffs = found(&mut accounts);
        let mut links = Vec::new();
        for handoff in &handoffs {
            assert_eq!(handoff.ruleset, mode);
            let mut link = dotaoss_radovid::connect(handoff, &env.tls).expect("game link");
            let hello =
                dotaoss_radovid::seat_hello(handoff, dotaoss_proto::Role::Player).expect("hello");
            link.send(&hello).expect("claim seat");
            links.push(link);
        }

        let (rows, pool, pick, same_heroes) =
            game_message(&mut links[0], |message| match message {
                ServerMsg::LobbyState {
                    slots,
                    heroes,
                    pick,
                    same_heroes,
                    ..
                } if slots.iter().all(|slot| slot.role.is_some()) => {
                    Some((slots, heroes, pick, same_heroes))
                }
                _ => None,
            });
        assert!(
            rows.iter().all(|row| row.hero.is_none() && !row.ready),
            "{ruleset} must offer a draft before it assigns a hero: {rows:?}"
        );
        assert!(pool.len() >= seats, "{ruleset} offers a choice: {pool:?}");
        assert_eq!(same_heroes, seats == 2, "{ruleset} mirror picks");
        assert!(
            matches!(
                pick.as_ref(),
                dotaoss_proto::PickPhase::Selecting { left } if !left.is_zero()
            ),
            "{ruleset} {pick:?}"
        );

        for (index, link) in links.iter_mut().enumerate() {
            link.send(&ClientMsg::Draft(dotaoss_proto::DraftAction::PickHero(
                pool[index],
            )))
            .expect("pick hero");
            link.send(&ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(
                true,
            )))
            .expect("lock hero");
        }
        let locked = game_message(&mut links[0], |message| match message {
            ServerMsg::LobbyState { slots, pick, .. }
                if matches!(
                    pick.as_ref(),
                    dotaoss_proto::PickPhase::Tactical { left } if !left.is_zero()
                ) =>
            {
                Some(slots)
            }
            _ => None,
        });
        for (index, handoff) in handoffs.iter().enumerate() {
            let row = &locked[usize::from(handoff.slot)];
            assert_eq!((row.hero, row.ready), (Some(pool[index]), true));
        }
        let picks = game_message(&mut links[0], |message| match message {
            ServerMsg::MatchStart { info } => Some(info.picks),
            _ => None,
        });
        for (index, handoff) in handoffs.iter().enumerate() {
            assert_eq!(picks[usize::from(handoff.slot)].hero, pool[index]);
        }
    }
}

fn game_message<T>(
    link: &mut impl Transport,
    mut expected: impl FnMut(ServerMsg) -> Option<T>,
) -> T {
    for _ in 0..128 {
        match link.recv().expect("game message").expect("game connected") {
            ServerMsg::Ping => link.send(&ClientMsg::Pong).expect("pong"),
            message => {
                if let Some(value) = expected(message) {
                    return value;
                }
            }
        }
    }
    panic!("game did not send the expected message")
}

fn attack_move(session: &ClientSession) -> Option<IssuedOrder> {
    let enemy = fountain_pos(session.map(), session.enemy());
    Some(IssuedOrder::hero(Order::Attack {
        target: AttackTarget::Pos(enemy),
    }))
}

/// Plays the seat of `handoff` to the end of the match.
fn play_seat(handoff: Handoff, hero: HeroId, tls: Tls) -> JoinHandle<Played> {
    thread::spawn(move || {
        let human = handoff
            .seats
            .iter()
            .any(|seat| seat.slot == handoff.slot && seat.kind == AccountKind::Human);
        let (mut link, seated) = if human {
            let mut link = dotaoss_radovid::connect(&handoff, &tls).expect("human connection");
            let lobby = dotaoss_client_sdk::greet(
                &mut link,
                dotaoss_proto::Role::Player,
                &dotaoss_radovid::seat_name(&handoff).expect("name"),
                Some(dotaoss_radovid::seat_key(&handoff)),
            )
            .expect("human seat");
            let mut seated = lobby.seated().expect("assigned seat");
            link.send(&ClientMsg::Draft(dotaoss_proto::DraftAction::PickHero(
                hero,
            )))
            .expect("pick");
            link.send(&ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(
                true,
            )))
            .expect("ready");
            seated.hero = Some(hero);
            (link, seated)
        } else {
            take_seat(&handoff, hero, &tls).expect("bot seat")
        };
        drive_seat(&mut link, seated, &mut (), |s| attack_move(s))
            .expect("the match is played to its end")
    })
}

#[test]
fn two_bots_queue_accept_play_and_are_rated() {
    let env = start();
    let (mut alpha, mut beta) = (env.bot("alpha"), env.bot("beta"));

    // Before anything is asked the client knows what it may do.
    settle(&mut [&mut alpha], |a| a.client.limits(None).is_some());
    let limits = alpha.client.limits(None).expect("limits");
    assert_eq!(
        (limits.games_per_account, limits.decline_cooldown_ms),
        (AccountGameLimit::Unlimited, 120_000)
    );
    let rulesets: Vec<_> = alpha.client.rulesets().map(|r| r.id.clone()).collect();
    assert_eq!(rulesets, [solo()]);
    assert!(alpha.client.auto_accept(), "a bot accepts by itself");

    let first = alpha.queue();
    assert_eq!((first.position, first.waiting), (1, 1));
    assert_eq!(alpha.client.searches().entries()[0].entry, first.entry);
    beta.queue();

    let handoffs = found(&mut [&mut alpha, &mut beta]);
    assert!(alpha.client.searches().entries().is_empty());
    assert_eq!(handoffs[0].match_id, handoffs[1].match_id);
    assert_eq!((handoffs[0].slot, handoffs[1].slot), (0, 1));
    assert!(handoffs[0].game_url.starts_with("ws://127.0.0.1:"));

    let tls = env.tls.clone();
    let first = play_seat(handoffs[0].clone(), HeroId::SHADOW_FIEND, tls.clone());
    let second = play_seat(handoffs[1].clone(), HeroId::PUDGE, tls);
    let (first, second) = (first.join().expect("alpha"), second.join().expect("beta"));
    assert_eq!(first.winner, second.winner);

    settle(&mut [&mut alpha, &mut beta], |a| a.result().is_some());
    let result = alpha.result().expect("a result");
    assert_eq!(beta.result().expect("a result").match_id, result.match_id);
    assert_eq!(result.reason, EndReason::Decided);
    assert!(result.rated);
    assert_eq!(
        heroes(&result),
        [HeroId::SHADOW_FIEND, HeroId::PUDGE],
        "the report names the picks, by slot"
    );
    let Outcome::Winner { team } = result.outcome else {
        panic!("{:?}", result.outcome);
    };
    let moved = |slot: usize| {
        let seat = &result.seats[slot];
        let (before, after) = (seat.before.expect("rated"), seat.after.expect("rated"));
        after.rating - before.rating
    };
    let (won, lost) = (moved(usize::from(team)), moved(usize::from(1 - team)));
    assert!(won > 0.0 && lost < 0.0, "ratings moved: {won} {lost}");
}

fn queue_audiences(account: &mut Account, audiences: &[Audience]) -> Vec<QueueEntry> {
    let seq = account
        .client
        .queue_with_audiences(&solo(), audiences)
        .expect("send search");
    match account.reply(seq).expect("queue admission") {
        Reply::QueuesJoined { entries } => entries,
        other => panic!("queue reply: {other:?}"),
    }
}

#[test]
fn a_human_opted_into_both_queues_plays_a_bot_and_both_entries_are_consumed() {
    let env = start();
    let mut human = env.account("human", AccountKind::Human);
    let mut bot = env.bot("bot");
    let humans = queue_audiences(&mut human, &[Audience::HumansOnly]);
    bot.queue();
    let isolated = env.activities("human");
    assert!(
        isolated.proposals.is_empty(),
        "a humans-only search cannot pair with a waiting bot"
    );
    assert_eq!(isolated.queued[0].audience, Audience::HumansOnly);
    human
        .ask(dotaoss_radovid::proto::ClientMsg::QueueLeave {
            entry: humans[0].entry,
        })
        .expect("leave");
    human.client.set_auto_accept(true);
    let mixed = queue_audiences(&mut human, &[Audience::HumansOnly, Audience::Everyone]);
    assert_eq!(mixed.len(), 2);
    assert_eq!(mixed[0].search, mixed[1].search);
    let handoffs = found(&mut [&mut human, &mut bot]);
    assert_eq!(handoffs[0].match_id, handoffs[1].match_id);
    assert!(human.client.searches().entries().is_empty());
    assert!(
        env.activities("human").queued.is_empty(),
        "the service consumed the sibling atomically too"
    );
    let first = play_seat(handoffs[0].clone(), HeroId::SHADOW_FIEND, env.tls.clone());
    let second = play_seat(handoffs[1].clone(), HeroId::PUDGE, env.tls.clone());
    assert_eq!(
        first.join().expect("human").winner,
        second.join().expect("bot").winner
    );
    settle(&mut [&mut human, &mut bot], |account| {
        account.result().is_some()
    });
    let result = human.result().expect("result");
    assert!(result.rated);
    assert!(
        result.seats.iter().all(|seat| seat.before != seat.after),
        "each account keeps its own updated ladder rating"
    );
}

#[test]
fn a_bot_cannot_enter_humans_and_no_bots_only_queue_exists() {
    let env = start();
    let mut bot = env.bot("bot");
    let request = |audience| dotaoss_radovid::proto::ClientMsg::QueueJoinAudiences {
        ruleset: solo(),
        audiences: vec![audience],
    };
    assert_eq!(
        bot.ask(request(Audience::HumansOnly)),
        Err(Error::AudienceMismatch)
    );
    assert_eq!(
        bot.ask(request(Audience::BotsOnly)),
        Err(Error::BadQueueAudiences)
    );
    assert!(env.activities("bot").queued.is_empty());
}

#[test]
fn a_human_searches_for_one_match_at_a_time() {
    let env = start();
    let mut human = env.account("human", AccountKind::Human);
    let first = queue_audiences(&mut human, &[Audience::HumansOnly, Audience::Everyone]);
    let refused = |human: &mut Account, request: dotaoss_radovid::proto::ClientMsg| {
        assert_eq!(
            human.ask(request),
            Err(Error::TooManyGames { limit: 1 }),
            "a second search is refused while one waits"
        );
    };
    refused(
        &mut human,
        dotaoss_radovid::proto::ClientMsg::QueueJoin { ruleset: solo() },
    );
    refused(
        &mut human,
        dotaoss_radovid::proto::ClientMsg::QueueJoinAudiences {
            ruleset: solo(),
            audiences: vec![Audience::Everyone],
        },
    );
    let waiting = env.activities("human").queued;
    assert_eq!(waiting.len(), 2, "the refusals left the first search whole");
    assert!(waiting.iter().all(|entry| entry.search == first[0].search));
    let seq = human
        .client
        .leave_queue(first[0].entry)
        .expect("leave the search");
    human.reply(seq).expect("left");
    settle(&mut [&mut human], |account| {
        account.client.searches().entries().is_empty()
    });
    let again = queue_audiences(&mut human, &[Audience::Everyone]);
    assert_eq!(again.len(), 1, "the human searches again once it has left");
}

#[test]
fn consuming_one_search_of_a_bot_preserves_its_other_concurrent_search() {
    let env = start();
    let (mut first_human, mut second_human) = (
        env.account("firsthuman", AccountKind::Human),
        env.account("secondhuman", AccountKind::Human),
    );
    let mut bot = env.bot("bot");
    // The humans take whatever is offered; the bot answers only the search it names.
    first_human.client.set_auto_accept(true);
    second_human.client.set_auto_accept(true);
    bot.client.set_auto_accept(false);
    let first = bot.queue();
    let second = bot.queue();
    assert_ne!(
        first.search, second.search,
        "a bot's searches are independent"
    );
    first_human.queue();
    second_human.queue();
    settle(
        &mut [&mut first_human, &mut second_human, &mut bot],
        |account| {
            account.client.searches().offers().count()
                == if account.client.me().expect("signed in").kind == AccountKind::Human {
                    1
                } else {
                    2
                }
        },
    );
    let snapshot = env.activities("bot");
    assert_eq!(
        snapshot.proposals.len(),
        2,
        "independent searches may reserve concurrent games"
    );
    let proposal = snapshot
        .proposals
        .iter()
        .find(|proposal| proposal.search == first.search)
        .expect("first search")
        .proposal;
    let seq = bot.client.accept(proposal).expect("accept first search");
    bot.reply(seq).expect("accepted");
    settle(&mut [&mut bot], |account| {
        account.client.searches().groups().len() == 1
    });
    let snapshot = env.activities("bot");
    assert_eq!(snapshot.queued.len(), 1);
    assert!(
        snapshot
            .queued
            .iter()
            .all(|entry| entry.search == second.search)
    );
    assert_eq!(
        bot.client.searches().entries().len(),
        1,
        "waiting updates consume only their own search"
    );
    assert!(
        bot.client
            .searches()
            .entries()
            .iter()
            .all(|entry| entry.search == second.search)
    );
    let seq = bot
        .client
        .leave_queue(second.entry)
        .expect("cancel the reserved search");
    bot.reply(seq).expect("cancelled");
    settle(&mut [&mut bot], |account| {
        account.client.searches().entries().is_empty()
    });
    assert!(env.activities("bot").queued.is_empty());
}

#[test]
fn a_linked_human_search_plays_a_bot_unranked_with_served_windows_and_no_rating_change() {
    let env = start_configured(false, |config| {
        config.rulesets[0].rating_window = radovid::config::RatingWindowConfig {
            initial: Some(100),
            widen_per_minute: Some(0),
            maximum: Some(100),
        };
        let mut casual = config.rulesets[0].clone();
        casual.id = "casual_mid".into();
        casual.name = "Unranked Mid".into();
        casual.rated = false;
        casual.rating_ruleset = Some(RULESET.into());
        casual.rating_window.initial = Some(700);
        casual.rating_window.widen_per_minute = Some(0);
        casual.rating_window.maximum = Some(700);
        config.rulesets.push(casual);
    });
    let (mut alpha, mut beta) = (env.account("alpha", AccountKind::Human), env.bot("beta"));
    alpha.client.set_auto_accept(true);
    settle(&mut [&mut alpha], |a| a.client.limits(None).is_some());
    let casual = RulesetId("casual_mid".into());
    let info = alpha
        .client
        .rulesets()
        .find(|r| r.id == casual)
        .expect("unranked catalog entry");
    assert!(!info.rated);
    assert_eq!(info.rating_ruleset, Some(solo()));
    assert_eq!(info.rating_window.expect("queue policy").initial, 700);
    let seq = alpha
        .client
        .request_limits(Some(casual.clone()))
        .expect("query policy");
    alpha.reply(seq).expect("limits");
    assert_eq!(
        alpha
            .client
            .limits(Some(&casual))
            .expect("served mode policy")
            .unranked_window
            .initial,
        700
    );
    let seq = alpha
        .client
        .queue_with_audiences(&casual, &[Audience::HumansOnly, Audience::Everyone])
        .expect("linked unranked search");
    let Reply::QueuesJoined { entries } = alpha.reply(seq).expect("unranked queues") else {
        panic!("linked reply");
    };
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|entry| entry.window_capped));
    assert_eq!(alpha.client.searches().entries().len(), 2);
    assert_eq!(alpha.client.searches().groups().len(), 1);
    assert!(
        alpha
            .client
            .searches()
            .entries()
            .iter()
            .all(|search| search.window_capped),
        "the adapter preserves the served cap hint for both places"
    );
    let seq = beta.client.queue(&casual).expect("queue request");
    beta.reply(seq).expect("unranked queue");
    let handoffs = found(&mut [&mut alpha, &mut beta]);
    assert!(handoffs.iter().all(|h| !h.rated && h.ruleset == casual));
    assert!(alpha.client.searches().entries().is_empty());
    assert!(
        env.activities("alpha").queued.is_empty(),
        "both linked places were consumed"
    );
    let first = play_seat(handoffs[0].clone(), HeroId::SHADOW_FIEND, env.tls.clone());
    let second = play_seat(handoffs[1].clone(), HeroId::PUDGE, env.tls.clone());
    assert_eq!(
        first.join().expect("alpha").winner,
        second.join().expect("beta").winner
    );
    settle(&mut [&mut alpha, &mut beta], |a| a.result().is_some());
    let result = alpha.result().expect("result");
    assert!(!result.rated);
    assert!(matches!(result.outcome, Outcome::Winner { .. }));
    assert!(
        result
            .seats
            .iter()
            .all(|s| s.before.is_none() && s.after.is_none())
    );
    let Reply::Account { account } = alpha
        .ask(dotaoss_radovid::proto::ClientMsg::Account {
            account: alpha.client.me().expect("logged in").id,
        })
        .expect("profile")
    else {
        panic!("account reply");
    };
    assert!(
        account.ratings.is_empty(),
        "unranked play creates no ladder record"
    );
}

#[test]
fn a_decline_returns_the_other_to_its_place_and_costs_the_decliner_the_cooldown() {
    let env = start();
    let (mut alpha, mut beta, mut gamma) = (env.bot("alpha"), env.bot("beta"), env.bot("gamma"));
    beta.client.set_auto_accept(false);
    let first = alpha.queue();
    beta.queue();
    settle(&mut [&mut alpha, &mut beta], |a| {
        a.client.searches().offers().next().is_some()
    });
    assert_eq!(
        beta.client
            .searches()
            .offers()
            .next()
            .map(|(_, o)| o.answered),
        Some(false)
    );
    let proposal = beta.proposal().expect("a proposal").proposal;
    beta.client.decline(proposal).expect("sent");

    settle(&mut [&mut alpha, &mut beta], |a| {
        a.log
            .iter()
            .any(|e| matches!(e, Event::ProposalFailed { .. } | Event::QueueLeft { .. }))
    });
    // The accepter is where it was; the decliner is out and cooling down.
    let entries = alpha.client.searches().entries();
    assert_eq!(entries.len(), 1);
    let back = &entries[0];
    assert_eq!(
        (back.entry, back.position, back.offer.is_none()),
        (first.entry, 1, true)
    );
    assert!(beta.client.searches().entries().is_empty());
    let cooldown = beta.client.searches().cooldown_left_ms();
    assert!((100_000..=120_000).contains(&cooldown), "{cooldown}");
    let seq = beta.client.queue(&solo()).expect("sent");
    assert!(matches!(beta.reply(seq), Err(Error::QueueCooldown { .. })));

    // The next player is paired with the one who waited.
    gamma.queue();
    let handoffs = found(&mut [&mut alpha, &mut gamma]);
    assert_eq!(handoffs[0].match_id, handoffs[1].match_id);
    assert!(beta.handoff().is_none());
}

#[test]
fn a_ticket_reconnects_mid_match_and_a_spectator_watches_with_it() {
    let env = start();
    let (mut alpha, mut beta) = (env.bot("alpha"), env.bot("beta"));
    alpha.queue();
    beta.queue();
    let handoffs = found(&mut [&mut alpha, &mut beta]);
    let tls = env.tls.clone();
    let other = play_seat(handoffs[1].clone(), HeroId::PUDGE, tls.clone());

    // Alpha sits, sees the match run, and drops off; a spectator with its
    // ticket sees the match meanwhile.
    let (mut link, _) = take_seat(&handoffs[0], HeroId::SHADOW_FIEND, &tls).expect("a seat");
    let mut watcher = spectate(&handoffs[0], &tls).expect("a spectator");
    let mut ticks = 0;
    while ticks < 20 {
        // A lockstep match advances as its seats acknowledge ticks.
        if let Some(ServerMsg::Tick(record)) = link.recv().expect("link") {
            link.send(&ClientMsg::Ack { tick: record.tick })
                .expect("ack");
            ticks += 1;
        }
    }
    let mut seen = 0;
    while seen < 5 {
        if let Some(ServerMsg::Tick(_) | ServerMsg::Spectate(_)) = watcher.recv().expect("watcher")
        {
            seen += 1;
        }
    }
    drop(link);
    drop(watcher);

    // The service hands the same seat out again for as long as the match runs.
    let seq = alpha.client.handoff(handoffs[0].match_id).expect("sent");
    let Ok(Reply::Handoff { handoff }) = alpha.reply(seq) else {
        panic!("a handoff");
    };
    assert_eq!(handoff, handoffs[0]);
    let back = play_seat(handoff, HeroId::SHADOW_FIEND, tls);
    let (back, other) = (back.join().expect("alpha"), other.join().expect("beta"));
    assert_eq!(back.winner, other.winner);
    settle(&mut [&mut alpha, &mut beta], |a| a.result().is_some());
    assert_eq!(alpha.result().expect("result").reason, EndReason::Decided);
}

/// A service that keeps replays hands the seats of a finished match the file dotaoss_server
/// recorded (a Zstandard stream the replay player reads to the match's end); one that does not
/// (the default) answers "not kept", and the client reads that answer.
#[test]
fn a_finished_matchs_replay_is_served_only_by_a_service_that_keeps_replays() {
    for keeping in [true, false] {
        let env = start_with(keeping);
        let (mut alpha, mut beta) = (env.bot("alpha"), env.bot("beta"));
        alpha.queue();
        beta.queue();
        let handoffs = found(&mut [&mut alpha, &mut beta]);
        let tls = env.tls.clone();
        let first = play_seat(handoffs[0].clone(), HeroId::SHADOW_FIEND, tls.clone());
        let second = play_seat(handoffs[1].clone(), HeroId::PUDGE, tls);
        let _ = (first.join().expect("alpha"), second.join().expect("beta"));
        settle(&mut [&mut alpha, &mut beta], |a| a.result().is_some());
        let match_id = alpha.result().expect("a result").match_id;
        let mut bytes = Vec::new();
        let fetched = loop {
            let offset = bytes.len() as u64;
            let seq = alpha
                .client
                .request(dotaoss_radovid::proto::ClientMsg::MatchArtifact { match_id, offset })
                .expect("sent");
            match alpha.reply(seq) {
                Ok(Reply::Artifact { total, data, .. }) => {
                    bytes.extend_from_slice(&data);
                    if bytes.len() as u64 >= total || data.is_empty() {
                        break Ok(());
                    }
                }
                Ok(other) => panic!("{other:?}"),
                Err(error) => break Err(error),
            }
        };
        if keeping {
            assert_eq!(fetched, Ok(()));
            assert_eq!(
                bytes[..dotaoss_proto::REPLAY_HEADER_LEN],
                dotaoss_proto::encode_replay_header(dotaoss_proto::ReplayHeader::current(
                    dotaoss_core::BUILD_ID
                )),
                "56-byte replay header"
            );
            assert_eq!(
                bytes[dotaoss_proto::REPLAY_HEADER_LEN..dotaoss_proto::REPLAY_HEADER_LEN + 4],
                [0x28, 0xb5, 0x2f, 0xfd],
                "a Zstandard stream after the replay header"
            );
            // The whole stream unpacks: the server finished the file before the service kept it.
            let mut frames = Vec::new();
            std::io::Read::read_to_end(
                &mut dotaoss_replay::reader::UnpackedReplay::new(std::io::Cursor::new(bytes)),
                &mut frames,
            )
            .expect("an unbroken stream, ended");
            assert!(!frames.is_empty());
        } else {
            assert_eq!(fetched, Err(Error::ArtifactsNotKept));
        }
    }
}

#[test]
fn the_shipped_matchmaking_rulesets_fit_lobbies_and_bound_practice() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("radovid.example.toml");
    let config = radovid::config::Config::load(&path).expect("shipped matchmaking example");
    assert_eq!(config.lobby_teams, [5, 5]);
    assert_eq!(
        config
            .rulesets
            .iter()
            .map(|rules| rules.id.as_str())
            .collect::<Vec<_>>(),
        [
            "full",
            "solo_mid",
            "demo",
            "full_unranked",
            "solo_mid_unranked"
        ]
    );
    let practice = config
        .rulesets
        .iter()
        .find(|rules| rules.id == "demo")
        .expect("practice");
    assert!(practice.instant_solo);
    assert_eq!(practice.max_duration_secs, 7200);
}

/// The service's Demo ruleset and a desktop's own demo server are told the same flags: what is left of the
/// example's launcher arguments once the place and the timing are taken out is the shared definition.
#[test]
fn the_shipped_demo_ruleset_starts_the_game_server_with_the_shared_demo_flags() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("radovid.example.toml");
    let config = radovid::config::Config::load(&path).expect("shipped matchmaking example");
    let demo = config
        .rulesets
        .iter()
        .find(|rules| rules.id == "demo")
        .expect("the demo ruleset");
    // Where the server listens, which match and certificate it is, and how long it lingers are the
    // deployment's; each takes one value.
    let deployment = [
        "--port",
        "--bind",
        "--ws-port",
        "--match-id",
        "--tls-cert",
        "--tls-key",
        "--empty-after-secs",
    ];
    let mut flags = Vec::new();
    let mut args = demo.launcher.args.iter();
    while let Some(arg) = args.next() {
        if deployment.contains(&arg.as_str()) {
            args.next();
        } else {
            flags.push(arg.clone());
        }
    }
    assert_eq!(flags, dotaoss_radovid::hero_demo_server_flags());
    assert!(
        demo.info
            .first()
            .is_some_and(|flags| flags & dotaoss_radovid::INFO_DEMO != 0),
        "and it says it is the Demo Hero"
    );
}

#[test]
fn named_versions_cross_the_shared_client_authentication_and_profile_contract() {
    let env = start();
    let first = env.bot("engine");
    let first = first.client.me().expect("first version").clone();
    let mut second = Account {
        client: dotaoss_radovid::Client::open(&env.url, &env.tls).expect("connect"),
        log: Vec::new(),
    };
    let seq = second
        .client
        .login("engine", PASSWORD, Some("v2 (sample)".into()))
        .expect("login");
    let Reply::LoggedIn { me, .. } = second.reply(seq).expect("second version") else {
        panic!("login reply")
    };
    assert_ne!(first.id, me.id);
    assert_eq!(first.main_account, me.main_account);
    assert_eq!(me.version.as_deref(), Some("v2 (sample)"));
    let Reply::Account { account } = second
        .ask(dotaoss_radovid::proto::ClientMsg::Account { account: me.id })
        .expect("profile")
    else {
        panic!("profile reply")
    };
    assert_eq!(account.nickname, "engine");
    assert_eq!(account.version, me.version);
    assert!(account.ratings.is_empty());
}

#[test]
fn a_service_launched_game_keeps_the_authenticated_version_over_a_client_claim() {
    let env = start();
    let mut alpha = Account {
        client: dotaoss_radovid::Client::open(&env.url, &env.tls).unwrap(),
        log: Vec::new(),
    };
    let seq = alpha
        .client
        .register(
            "engine",
            PASSWORD,
            AccountKind::Bot,
            Some("v1, (x:y)".into()),
        )
        .unwrap();
    alpha.reply(seq).unwrap();
    let mut beta = env.bot("opponent");
    alpha.queue();
    beta.queue();
    let mut handoffs = found(&mut [&mut alpha, &mut beta]);
    let slot = handoffs[0].slot;
    assert_eq!(
        handoffs[0]
            .seats
            .iter()
            .find(|seat| seat.slot == slot)
            .unwrap()
            .version
            .as_deref(),
        Some("v1, (x:y)")
    );
    handoffs[0]
        .seats
        .iter_mut()
        .find(|seat| seat.slot == slot)
        .unwrap()
        .version = Some("bad\nclaim".into());
    // The honest client rejects an unfit agent string locally before sending Hello.
    match take_seat(&handoffs[0], HeroId::SHADOW_FIEND, &env.tls) {
        Ok(_) => panic!("client must reject an unfit agent version locally"),
        Err(err) => assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput),
    }
    // Even if a raw peer sends that malformed Hello over the wire, SEC-1 wire validation closes
    // the connection at decode without sending any reply.
    let mut bad_link = dotaoss_radovid::connect(&handoffs[0], &env.tls).unwrap();
    let bad_hello = dotaoss_radovid::seat_hello(&handoffs[0], dotaoss_proto::Role::Bot).unwrap();
    bad_link.send(&bad_hello).unwrap();
    assert!(
        bad_link.recv().unwrap().is_none(),
        "malformed Hello agent must be closed at wire decode without a reply"
    );
    drop(bad_link);
    // When a peer sends a wire-valid spoofed claim, the server keeps the service-authenticated
    // version instead of the client's claim.
    handoffs[0]
        .seats
        .iter_mut()
        .find(|seat| seat.slot == slot)
        .unwrap()
        .version = Some("v0 (spoofed)".into());
    let mut link = dotaoss_radovid::connect(&handoffs[0], &env.tls).unwrap();
    let raw_hello = dotaoss_radovid::seat_hello(&handoffs[0], dotaoss_proto::Role::Bot).unwrap();
    link.send(&raw_hello).unwrap();
    let mut actual = None;
    for _ in 0..64 {
        if let Some(ServerMsg::SeatIdentity(identity)) = link.recv().unwrap()
            && identity.slot.index() == slot
        {
            actual = Some(identity);
            break;
        }
    }
    let actual = actual.expect("the launcher hands off the structured identity");
    assert_eq!(actual.name, "engine");
    assert_eq!(actual.version.as_deref(), Some("v1, (x:y)"));
    assert!(
        matches!(
            dotaoss_radovid::seat_hello(&handoffs[0], dotaoss_proto::Role::Player).unwrap(),
            ClientMsg::Hello {
                role: dotaoss_proto::Role::Player,
                ..
            }
        ),
        "the human UI hello never states a version"
    );
}

/// What a service-launched game server tells of its two seats once both greeted it, the bot
/// claiming `bot_claim` and the human `human_claim` in their hellos.
fn seat_identities_after_claims(
    env: &Env,
    bot_claim: &str,
    human_claim: &str,
) -> Vec<dotaoss_proto::SeatIdentity> {
    let mut human = env.account("person", AccountKind::Human);
    let mut bot = Account {
        client: dotaoss_radovid::Client::open(&env.url, &env.tls).unwrap(),
        log: Vec::new(),
    };
    let seq = bot
        .client
        .register(
            "engine",
            PASSWORD,
            AccountKind::Bot,
            Some("v1, (x:y)".into()),
        )
        .unwrap();
    bot.reply(seq).unwrap();
    human.client.set_auto_accept(true);
    queue_audiences(&mut human, &[Audience::Everyone]);
    bot.queue();
    let handoffs = found(&mut [&mut human, &mut bot]);
    let (human_handoff, mut bot_handoff) = (handoffs[0].clone(), handoffs[1].clone());
    let slot = bot_handoff.slot;
    bot_handoff
        .seats
        .iter_mut()
        .find(|seat| seat.slot == slot)
        .unwrap()
        .version = Some(bot_claim.into());
    let (mut bot_link, _) = take_seat(&bot_handoff, HeroId::SHADOW_FIEND, &env.tls).unwrap();
    // A human client states no version of its own: a hostile one sends a claim anyway.
    let mut human_link = dotaoss_radovid::connect(&human_handoff, &env.tls).unwrap();
    dotaoss_client_sdk::greet_with_agent(
        &mut human_link,
        dotaoss_proto::Role::Player,
        &dotaoss_radovid::seat_name(&human_handoff).unwrap(),
        Some(human_claim),
        Some(dotaoss_radovid::seat_key(&human_handoff)),
    )
    .expect("a claim at a reserved seat is not a reason to refuse it");
    let mut told: Vec<dotaoss_proto::SeatIdentity> = Vec::new();
    for _ in 0..64 {
        if told.len() == 2 {
            break;
        }
        if let Some(ServerMsg::SeatIdentity(identity)) = bot_link.recv().unwrap() {
            told.retain(|old| old.slot != identity.slot);
            told.push(identity);
        }
    }
    told.sort_by_key(|identity| identity.slot);
    told
}

#[test]
fn a_launched_game_tells_the_services_seat_versions_whatever_its_clients_claim() {
    let env = start();
    let told = seat_identities_after_claims(&env, "bot claim", "human claim");
    let by_name = |name: &str| told.iter().find(|identity| identity.name == name).unwrap();
    assert_eq!(
        (by_name("engine").bot, by_name("engine").version.as_deref()),
        (true, Some("v1, (x:y)")),
        "the bot plays as the version it authenticated"
    );
    assert_eq!(
        (by_name("person").bot, by_name("person").version.as_deref()),
        (false, None),
        "a human has no version, whatever it claims"
    );
}

#[test]
fn a_launched_game_with_untagged_seats_trusts_no_client_claim() {
    let env = start_configured(false, |config| {
        config.rulesets[0]
            .launcher
            .env
            .insert("DOTAOSS_SEATS".to_owned(), "{seats}".to_owned());
    });
    let told = seat_identities_after_claims(&env, "bot claim", "human claim");
    assert_eq!(told.len(), 2);
    assert!(
        told.iter().all(|identity| identity.version.is_none()),
        "an operator template without versions fixes every seat to none: {told:?}"
    );
}
