//! The DotaOSS side of a radovid client: a helper to find games through a radovid service.
//! DotaOSS itself does not need it, and no other DotaOSS crate depends on it.
//!
//! radovid knows no game: it keeps accounts, queues, lobbies and ratings, and
//! hands a match's players a URL and a ticket. This crate adds what is DotaOSS's:
//!
//! - [`Client`], the control connection (a thread natively, the browser's
//!   WebSocket on wasm32) that says DotaOSS's wire fingerprint in its Hello, folds
//!   the service's news into a [`Searches`] view a menu only has to draw,
//!   answers proposals by itself when [`Client::set_auto_accept`] says so, and
//!   knows the account's [`Limits`];
//! - [`ServiceCheck`], the protocol's first exchange with a service before anyone signs in to it:
//!   whether it is a radovid this client can use, or the one [`ServiceFault`] that says why not;
//! - the way into the game a [`Handoff`] names: [`take_seat`], [`spectate`],
//!   [`connect`] and [`connect_net`] natively, [`web_link`] and [`seat_hello`]
//!   in the browser, all with the handoff's ticket as the seat key;
//! - [`decode_report`], the picks and numbers of a finished match;
//! - [`hero_demo_server_flags`], what makes a game server's match the Demo Hero;
//! - [`is_demo`], the one thing DotaOSS's rulesets say in their `info`: a ruleset that is Dota's Demo Hero.
//!
//! The whole crate is behind the `radovid` feature (implied by `native` and `web`); without
//! it the crate is empty and compiles no radovid code.
//!
//! One account may hold several games at once (see [`Limits`]): a client keeps
//! one control connection and one game link per match.

#![forbid(unsafe_code)]
#![cfg(feature = "radovid")]

mod client;
mod clock;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod connect;
mod game;
mod report;
mod search;
mod service_check;
mod tls;
#[cfg(all(target_arch = "wasm32", feature = "web"))]
mod web;

pub use client::Client;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub use connect::{connect, connect_net, connect_within, spectate, take_seat};
pub use game::{
    GAME, INFO_DEMO, check_handoff, fingerprint, hero_demo_server_flags, is_demo, seat_hello,
    seat_key, seat_name,
};
pub use radovid_client::proto::{self, *};
pub use radovid_client::{
    ClientError, Incoming, ServiceFault, ServiceFound, matchmaker_identity, same_matchmaker,
    shareable_matchmaker_identity,
};
pub use report::decode_report;
pub use search::{Offer, Search, Searches, SlotWait};
pub use service_check::ServiceCheck;
pub use tls::Tls;
#[cfg(all(target_arch = "wasm32", feature = "web"))]
pub use web::web_link;

const _: () = assert!(proto::MAX_VERSION_LEN == dotaoss_proto::MAX_VERSION_LEN);

#[cfg(test)]
mod matchmaker_identity_parity_tests {
    fn check_parity(value: &str) {
        assert_eq!(
            dotaoss_replay::meta::public_matchmaker(value),
            radovid_proto::public_matchmaker(value),
            "{value}"
        );
        assert_eq!(
            dotaoss_replay::meta::shareable_matchmaker_identity(value),
            radovid_proto::shareable_matchmaker_identity(value),
            "{value}"
        );
    }

    #[test]
    fn service_identity_matches_radovid_for_authorities_ports_and_paths() {
        assert_eq!(
            dotaoss_replay::meta::MAX_MATCHMAKER_BYTES,
            radovid_proto::MAX_MATCHMAKER_BYTES
        );
        for host in [
            "EXAMPLE.org",
            "dns",
            "-edge.example",
            "service.internal",
            "local.example",
            "0x7f.0.0.1",
            "127.0.0.1.nip.io",
            "008.1.1.1",
            "127.0.0.1",
            "8.8.8.8",
            "255.255.255.255",
            "100.64.1.1",
            "198.19.1.1",
            "224.0.0.1",
            "[::]",
            "[::1]",
            "[fc00::1]",
            "[fe80::1]",
            "[ff00::1]",
            "[::ffff:192.168.1.2]",
            "[::7f00:1]",
            "[64:ff9b::7f00:1]",
            "[2002:7f00:1::]",
            "[2001:0:808:808:0:0:80ff:fffe]",
            "[2001:0:7f00:1:0:0:f7f7:f7f7]",
            "[2606:4700:4700::1111]",
            "[::1",
            "::1",
            "[::1].example",
            "a..b",
            "",
        ] {
            for port in [
                "", ":80", ":443", ":65535", ":65536", ":0", ":", ":+443", ":{port}",
            ] {
                for path in [
                    "",
                    "/",
                    "/p/control///",
                    "//",
                    "/a//b",
                    "/q?x",
                    "/a#b",
                    "/@u",
                    "/\\",
                    "/é",
                ] {
                    check_parity(&format!("WSS://{host}{port}{path}"));
                    check_parity(&format!("ws://{host}{port}{path}"));
                }
            }
        }
    }

    #[test]
    fn service_identity_matches_radovid_at_input_and_canonical_length_bounds() {
        for label in [63, 64, 247] {
            check_parity(&format!("wss://{}.example", "a".repeat(label)));
        }
        for length in 490..=513 {
            check_parity(&format!("wss://example.org/{}", "p".repeat(length)));
        }
    }
}
