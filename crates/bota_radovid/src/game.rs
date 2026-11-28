//! What makes a handoff, a seat and a Hello bota's.

use bota_proto::{ClientMsg, Role, SeatKey};
use radovid_client::proto::{Handoff, RulesetInfo, SeatInfo};

/// The label radovid's rulesets carry for bota.
pub const GAME: &str = "bota";

/// A bit of the first byte of the `info` a bota ruleset carries (radovid hands it to clients untouched
/// and reads none of it): the ruleset is Dota's Demo Hero, one player with cheats on the whole map, which
/// a client opens from its own entry and never lists beside the games to search or sit down in. The
/// service operator sets it with the launcher's `--cheats`; later bits are appended.
pub const INFO_DEMO: u8 = 1;

/// Whether `ruleset` is bota's Demo Hero (see [`INFO_DEMO`]).
pub fn is_demo(ruleset: &RulesetInfo) -> bool {
    ruleset
        .info
        .first()
        .is_some_and(|flags| flags & INFO_DEMO != 0)
}

/// The arguments of `bota_server` that make a match Dota's Demo Hero: its map, cheats on the whole map, no
/// tactical phase, and no wait for a player who never came. The one definition: the service's Demo ruleset
/// (`radovid.example.toml`, checked against it by a test) and a desktop's own game server start the demo
/// with these, each adding only where the server listens, for whom and how long it lingers.
pub fn hero_demo_server_flags() -> Vec<String> {
    [
        "--map",
        &bota_core::HERO_DEMO_ID.0.to_string(),
        "--cheats",
        "--tactical-secs",
        "0",
        "--abandon-unjoined",
    ]
    .map(str::to_owned)
    .into()
}

/// The wire this build speaks, its rules folded in. A ruleset of it, or of
/// an earlier wire this build admits ([`bota_core::ADMITTED_WIRES`]), is
/// played with it; the Hello names the handoff's ([`seat_hello`]).
pub fn fingerprint() -> u64 {
    bota_core::WIRE_FINGERPRINT
}

/// Whether `handoff` is a match of bota's wire that this build can play.
pub fn check_handoff(handoff: &Handoff) -> std::io::Result<()> {
    if handoff.game != GAME {
        return Err(std::io::Error::other(format!(
            "the match is of the game {:?}, not {GAME:?}",
            handoff.game
        )));
    }
    if !bota_core::admits_wire(handoff.game_fingerprint) {
        return Err(std::io::Error::other(format!(
            "the match speaks wire {:016x} and this client {:016x}",
            handoff.game_fingerprint,
            fingerprint()
        )));
    }
    if let Some(address) = plain_tcp(&handoff.game_url)
        && !on_this_machine(address)
    {
        return Err(std::io::Error::other(format!(
            "the match's game link {:?} is plain TCP to another machine, which would carry the seat \
             ticket in clear; plain TCP links are for this machine only",
            handoff.game_url
        )));
    }
    Ok(())
}

/// The address of a plain TCP game link, read as [`bota_client_core::Endpoint::parse`] does: anything
/// but `ws://` and `wss://`, with or without `tcp://`.
fn plain_tcp(url: &str) -> Option<&str> {
    (!url.starts_with("ws://") && !url.starts_with("wss://"))
        .then(|| url.strip_prefix("tcp://").unwrap_or(url))
}

/// Whether a TCP `host:port` names a loopback address.
fn on_this_machine(address: &str) -> bool {
    if let Ok(socket) = address.parse::<std::net::SocketAddr>() {
        return socket.ip().is_loopback();
    }
    address.rsplit_once(':').is_some_and(|(host, port)| {
        host.eq_ignore_ascii_case("localhost") && port.parse::<u16>().is_ok()
    })
}

/// The caller's own seat among the handoff's.
pub(crate) fn own_seat(handoff: &Handoff) -> Option<&SeatInfo> {
    handoff.seats.iter().find(|seat| seat.slot == handoff.slot)
}

/// The seat key of the handoff: its ticket, which the game server holds too.
pub fn seat_key(handoff: &Handoff) -> SeatKey {
    SeatKey(handoff.ticket.0)
}

/// The name to announce in the game: the account's nickname in the handoff's
/// seats.
pub fn seat_name(handoff: &Handoff) -> std::io::Result<String> {
    let seat = own_seat(handoff)
        .ok_or_else(|| std::io::Error::other("the handoff lists no seat of the caller"))?;
    Ok(seat.nickname.clone())
}

/// The first message to the game server, for a client that sends its own
/// (the browser's): the handoff's ticket as the key, `role` Player or Bot to
/// sit and Spectator to watch, speaking the server's wire as the handoff names
/// it (this build's, or an earlier one it admits). The client's catalogue
/// follows it, the items it holds on that wire
/// (`bota_client_core::catalogue_after`).
pub fn seat_hello(handoff: &Handoff, role: Role) -> std::io::Result<ClientMsg> {
    check_handoff(handoff)?;
    Ok(ClientMsg::hello_with_version(
        role,
        seat_name(handoff)?,
        Some(seat_key(handoff)),
        handoff.game_fingerprint,
        own_seat(handoff)
            .filter(|_| role == Role::Bot)
            .and_then(|seat| seat.version.clone()),
    ))
}

#[cfg(test)]
mod version_tests {
    #[test]
    fn version_names_have_the_same_bound_and_validation_on_both_wires() {
        assert_eq!(
            bota_proto::MAX_VERSION_LEN,
            radovid_client::proto::MAX_VERSION_LEN
        );
        let check = |value: &str| {
            assert_eq!(
                bota_proto::valid_version(value),
                radovid_client::proto::valid_version(value),
                "{value:?}"
            )
        };
        for byte in 0..=255u8 {
            check(&format!("a{}b", char::from(byte)));
        }
        for length in 0..=bota_proto::MAX_VERSION_LEN + 1 {
            check(&"x".repeat(length));
        }
        for value in [" leading", "trailing ", "v1, (x:y)", "v1\u{200b}", "v1\n"] {
            check(value);
        }
    }
}

#[cfg(test)]
mod handoff_tests {
    use radovid_client::proto::{Handoff, MatchId, RulesetId, Ticket};

    fn handoff(game_url: &str) -> Handoff {
        Handoff {
            match_id: MatchId(1),
            ruleset: RulesetId("solo_mid".to_owned()),
            rated: false,
            game: super::GAME.to_owned(),
            game_url: game_url.to_owned(),
            ticket: Ticket([3; 32]),
            slot: 0,
            team: 0,
            seats: Vec::new(),
            game_fingerprint: super::fingerprint(),
        }
    }

    /// A plain TCP link carries the seat ticket in clear, so only one to this machine is taken;
    /// WebSocket links are the service's to secure.
    #[test]
    fn a_plain_tcp_game_link_is_taken_only_to_this_machine() {
        for url in [
            "tcp://127.0.0.1:7000",
            "127.0.0.1:7000",
            "tcp://[::1]:7000",
            "tcp://localhost:7000",
            "ws://10.0.0.5:7000",
            "wss://game.example.org:7000",
        ] {
            assert!(super::check_handoff(&handoff(url)).is_ok(), "{url}");
        }
        for url in [
            "tcp://10.0.0.5:6379",
            "10.0.0.5:6379",
            "tcp://192.168.1.5:7000",
            "tcp://game.example.org:7000",
            "tcp://[::ffff:127.0.0.1]:7000",
            "tcp://localhost.example.org:7000",
            "tcp://localhost",
        ] {
            let refused = super::check_handoff(&handoff(url)).expect_err(url);
            assert_eq!(
                refused.to_string(),
                format!(
                    "the match's game link {url:?} is plain TCP to another machine, which would carry \
                     the seat ticket in clear; plain TCP links are for this machine only"
                )
            );
        }
    }
}
