//! Search state follows committed queue removal; unanimous voting may still fail formation.
//! The `server_sequence_*` tests follow radovid's real emission order: ProposalUpdate with
//! accepted == of, then QueueLeft(Matched) for each matched entry, then MatchQueued.

use super::{MAX_SEARCHES, Searches};
use radovid_client::proto::{
    Activities, Event, MatchId, Proposal, ProposalId, QueueEntry, QueueEntryId, QueueLeftReason,
    RulesetId,
};

fn entry(id: u32, ruleset: &str) -> QueueEntry {
    QueueEntry {
        entry: QueueEntryId(id),
        ruleset: RulesetId(ruleset.to_owned()),
        audience: radovid_client::proto::Audience::Everyone,
        search: QueueEntryId(id),
        window_capped: false,
        for_ms: 0,
        position: 1,
        waiting: 2,
        overloaded: false,
        games_waiting: 0,
    }
}

fn proposal(id: u32, entry: u32, accepted: u8) -> Proposal {
    Proposal {
        proposal: ProposalId(id),
        entry: QueueEntryId(entry),
        ruleset: RulesetId("solo_mid".to_owned()),
        audience: radovid_client::proto::Audience::Everyone,
        search: QueueEntryId(entry),
        accept_by_ms: 30_000,
        accepted,
        of: 2,
    }
}

fn two_accepted_queues() -> Searches {
    let mut searches = Searches::default();
    searches.start(&Activities {
        queued: vec![entry(1, "solo_mid"), entry(2, "all_pick")],
        proposals: vec![proposal(10, 1, 0), proposal(20, 2, 0)],
        ..Default::default()
    });
    searches.answered(ProposalId(10));
    searches.answered(ProposalId(20));
    searches
}

fn entry_ids(searches: &Searches) -> Vec<u32> {
    searches.entries().iter().map(|s| s.entry.0).collect()
}

fn open_proposals(searches: &Searches) -> Vec<u32> {
    searches.offers().map(|(_, o)| o.proposal.0).collect()
}

fn completed(proposal: u32) -> Event {
    Event::ProposalUpdate {
        proposal: ProposalId(proposal),
        accepted: 2,
        of: 2,
    }
}

fn matched(entry: u32) -> Event {
    Event::QueueLeft {
        entry: QueueEntryId(entry),
        reason: QueueLeftReason::Matched,
        cooldown_ms: 0,
    }
}

fn match_queued(ahead: u32, overloaded: bool) -> Event {
    Event::MatchQueued {
        match_id: MatchId(7),
        ahead,
        overloaded,
    }
}

#[test]
fn server_sequence_matched_entry_leaves_and_the_other_search_stays() {
    let mut searches = two_accepted_queues();
    searches.fold_event(&completed(10));
    searches.fold_event(&matched(1));
    searches.fold_event(&match_queued(0, false));
    assert_eq!(entry_ids(&searches), vec![2]);
    assert_eq!(open_proposals(&searches), vec![20]);
}

/// Whether this client accepted live or reconnected after accepting, the matched search leaves.
#[test]
fn server_sequence_single_search_leaves_no_entry_after_match() {
    for reconnected in [false, true] {
        let mut searches = Searches::default();
        searches.start(&Activities {
            queued: vec![entry(1, "solo_mid")],
            proposals: vec![proposal(10, 1, u8::from(reconnected))],
            ..Default::default()
        });
        if !reconnected {
            searches.answered(ProposalId(10));
        }
        searches.fold_event(&completed(10));
        searches.fold_event(&matched(1));
        searches.fold_event(&match_queued(0, false));
        assert_eq!(entry_ids(&searches), Vec::<u32>::new(), "{reconnected}");
    }
}

#[test]
fn server_sequence_repeated_match_queued_keeps_the_second_proposal_open() {
    let mut searches = two_accepted_queues();
    searches.fold_event(&completed(10));
    searches.fold_event(&matched(1));
    searches.fold_event(&match_queued(0, false));
    searches.fold_event(&Event::ProposalUpdate {
        proposal: ProposalId(20),
        accepted: 1,
        of: 2,
    });
    searches.fold_event(&match_queued(0, true));
    assert_eq!(open_proposals(&searches), vec![20]);
}

#[test]
fn completion_then_failed_match_formation_keeps_the_entry_queued_for_a_new_offer() {
    let mut searches = two_accepted_queues();
    searches.fold_event(&completed(10));
    searches.fold_event(&Event::ProposalFailed {
        proposal: ProposalId(10),
        back_in_queue: true,
    });
    assert_eq!(entry_ids(&searches), vec![1, 2]);
    assert_eq!(open_proposals(&searches), vec![20]);
    searches.fold_event(&Event::MatchProposed {
        proposal: proposal(11, 1, 0),
    });
    let mut ids = entry_ids(&searches);
    ids.sort_unstable();
    assert_eq!(ids, vec![1, 2]);
    assert!(open_proposals(&searches).contains(&11));
}

#[test]
fn a_reconnect_during_accept_restores_the_acknowledged_offer() {
    let mut searches = Searches::default();
    let snapshot = Activities {
        queued: vec![entry(1, "solo_mid")],
        proposals: vec![proposal(10, 1, 1)],
        ..Default::default()
    };
    searches.start(&snapshot);
    searches.answered(ProposalId(10));
    searches.forget_live();
    assert!(
        searches.entries().is_empty(),
        "no live offer is drawn while the link is gone"
    );
    searches.start(&snapshot);
    assert!(
        searches
            .offers()
            .next()
            .expect("same proposal resumed")
            .1
            .answered,
        "the acknowledged decision survives resuming the same proposal"
    );
}

#[test]
fn a_fresh_snapshot_does_not_treat_another_players_accept_as_ours() {
    let mut searches = Searches::default();
    searches.start(&Activities {
        queued: vec![entry(1, "solo_mid")],
        proposals: vec![proposal(10, 1, 1)],
        ..Default::default()
    });
    assert!(!searches.offers().next().expect("offer").1.answered);
}

/// A service that keeps announcing new entries, proposals or slot waits cannot grow the state, or
/// the scan of each update, past the cap; what is known still updates.
#[test]
fn searches_and_slot_waits_stop_growing_at_their_cap() {
    let mut searches = Searches::default();
    let cap = u32::try_from(MAX_SEARCHES).expect("a small cap");
    for id in 0..cap + 8 {
        searches.fold_reply(&radovid_client::proto::Reply::Queued {
            entry: entry(id, "solo_mid"),
        });
    }
    for id in 0..8 {
        searches.fold_event(&Event::MatchProposed {
            proposal: proposal(1_000 + id, 2_000 + id, 0),
        });
    }
    for id in 0..cap + 8 {
        searches.fold_event(&Event::MatchQueued {
            match_id: MatchId(u64::from(id)),
            ahead: id,
            overloaded: false,
        });
    }
    assert_eq!(entry_ids(&searches), (0..cap).collect::<Vec<_>>());
    assert_eq!(searches.slot_waits().len(), MAX_SEARCHES);
    searches.fold_event(&Event::MatchProposed {
        proposal: proposal(7, 3, 0),
    });
    assert_eq!(
        open_proposals(&searches),
        vec![7],
        "a known entry still takes its offer"
    );
    searches.fold_event(&match_queued(0, true));
    assert!(
        searches
            .slot_waits()
            .iter()
            .any(|wait| wait.match_id == MatchId(7) && wait.overloaded)
    );
}
