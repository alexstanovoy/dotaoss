![banner](images/dotaoss_banner.webp)

[![Crates.io][crates-badge]][crates-url]
[![BSD3 licensed][bsd-badge]][bsd-url]
[![Build Status][actions-badge]][actions-url]
[![Discord chat][discord-badge]][discord-url]

[crates-badge]: https://img.shields.io/crates/v/dotaoss.svg
[crates-url]: https://crates.io/crates/dotaoss
[bsd-badge]: https://img.shields.io/badge/license-BSD3-blue.svg
[bsd-url]: https://github.com/alexstanovoy/dotaoss/blob/main/LICENSE
[actions-badge]: https://github.com/alexstanovoy/dotaoss/workflows/CI/badge.svg
[actions-url]: https://github.com/alexstanovoy/actions?query=
[discord-badge]: https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Fdiscord.com%2Fapi%2Finvites%2FCDdYvJMAsA%3Fwith_counts%3Dtrue&query=%24.approximate_member_count&label=discord&suffix=%20total&logo=discord&logoColor=white&color=5865F2
[discord-url]: https://discord.gg/CDdYvJMAsA

[**Play in Browser!**](https://dotaoss.com) | [Discord](https://discord.gg/CDdYvJMAsA)

An open-source, clean room reimplementation of Dota 2 (7.42a). For a human-facing client, see [gemdota](https://github.com/alexstanovoy/gemdota).

- **Complete**. Full feature parity with Dota 2: all heroes, items, creeps, map geometry, and game modes (All Pick, Captains Mode, Solo Mid, Ability Draft).
- **Fair**. The server enforces fog of war so all players have the exact same fair state. No invalid order can ever be accepted. Maphacks and state manipulations are impossible.
- **Secure**. Any external input, be it server or client orders, replay files, bot scripts, are considered hostile by default. This means the highest security standards which are supported by model checking, fuzzing, mutation testing and compile time lints.
- **First class bots**. SDK is developed and polished from day one with real bots already running, both deep learning and scripting. Workshop bots in Lua from Steam work as well through a bridge.
- **Crazy fast**. Performance and energy consumption is a top priority. The simulator is capable to run several orders of magnitude faster than real time.
- **Deterministic**. Dota-as-chess: identical seeds and orders produce exactly identical matches on any platform, making every game trivial to reproduce and verify.

Since DotaOSS is a highly specilized Dota 2 simulator, support for custom games is not planned.

## Valve assets

DotaOSS ships no Valve game assets and needs no Dota 2 installation to build or run matches. Only the offline verification and table-regeneration tools (`tools/import_map`, `tools/import_items`) read a user's own local Dota 2 installation.

## Documentation

- [**Development**](docs/development.md): The project's goals, non-goals, guides for developers and specific general approaches.
- [**DotaOSS structure**](docs/structure.md): A high level structure of the project.

## Dotations

If you like this project and want to contribute, consider a donation.

Currency | Credentials
---------|-------------
USD      | Use [Patreon](https://patreon.com/alexstanovoy)
USDT     | ERC20: `0xB7bc051CdB52a255aF838Cb01d43d701731de090` <br> BEP20: `0xB7bc051CdB52a255aF838Cb01d43d701731de090` <br> TRC20: `TP15FHdLmYwCDhAT89HY7grT7Hb4vVjcAL`
USDC     | ERC20: `0xB7bc051CdB52a255aF838Cb01d43d701731de090`
Dash     | DashPay: `alexstanovoy` <br>  L1: `XcAs9NuAMPsPGAj466rs5kHK8zKtKJB25P`
Bitcoin  | `bc1q9m3h3w9tjl85rsqg0jmq6z4ywkjp9wkr6v4l06`
Etherium | `0xB7bc051CdB52a255aF838Cb01d43d701731de090`
Monero   | `4AEAoPKNjZSbdyB6T6Li1qRu1vcfPqdapa3tx1NgWfceZpxaRuop9WEWxPcTPRVBnVaxTgmiG4xgA2M1mNEZoWvz9zrgcur`
Zcash    | `tu10ljack2j3ye6yzwmwv5nh786tez0ejpulhnmk5kjpyrge5qvt4astw68f0jafxkcf8exzaftce9yrcr99q3n2faa`

## License

DotaOSS is a forever open, free project. Licensed under BSD-3-Clause, see [LICENSE](LICENSE).
