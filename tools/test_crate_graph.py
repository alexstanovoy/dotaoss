"""Check manifest edges independently of which optional features Cargo selects."""

import unittest

import crate_graph as graph


class CrateGraph(unittest.TestCase):
    def package(self, name, dependency, kind=None, **kwargs):
        kwargs.setdefault("req", "=0.1.0")
        kwargs.setdefault("uses_default_features", False)
        return dict(name=graph.PREFIX + name, features={}, dependencies=[
            dict(name=dependency, kind=kind, features=[], **kwargs),
        ])

    def test_a_workspace_edge_needs_an_exact_version_and_explicit_features(self):
        package = self.package("core", "dotaoss_proto", req="^0.1", uses_default_features=True)
        self.assertIn("dotaoss_core -> dotaoss_proto requires an exact version", graph.declarations(package))
        self.assertIn("dotaoss_core -> dotaoss_proto enables default features", graph.declarations(package))
        explicit_default = self.package("core", "dotaoss_proto", req="=0.1.0", uses_default_features=False)
        explicit_default["dependencies"][0]["features"] = ["default"]
        self.assertIn("dotaoss_core -> dotaoss_proto enables default features", graph.declarations(explicit_default))
        forwarded_default = self.package("core", "dotaoss_proto", req="=0.1.0", uses_default_features=False)
        forwarded_default["features"]["extra"] = ["dotaoss_proto/default"]
        self.assertIn("dotaoss_core -> dotaoss_proto enables default features", graph.declarations(forwarded_default))
        pinned = self.package("core", "dotaoss_proto", req="=0.1.0", uses_default_features=False)
        self.assertEqual(graph.declarations(pinned), [])

    def test_library_crates_must_keep_empty_default_features(self):
        for root in ("proto", "data", "bridge", "core", "sim", *graph.KITS, "world", "wire", "replay", "client_sdk", "bot_sdk", "bot", "lua", "testkit", "delta_stream"):
            package = dict(name=graph.PREFIX + root, features={"default": ["extra"]}, dependencies=[])
            self.assertIn(f"{graph.PREFIX}{root} must keep default = []", graph.declarations(package))

    def test_no_workspace_crate_may_enable_dotaoss_world_unstable(self):
        for forbidden in ("unstable", "test-support"):
            for kind in (None, "dev", "build"):
                direct = self.package("server", "dotaoss_world", kind=kind)
                direct["dependencies"][0]["features"] = [forbidden]
                self.assertIn(
                    f"dotaoss_server -> dotaoss_world enables forbidden {forbidden} feature",
                    graph.declarations(direct),
                )
            forwarded = self.package("gym", "dotaoss_world", rename="sim", optional=True)
            forwarded["features"]["peek"] = [f"sim?/{forbidden}"]
            self.assertIn(
                f"dotaoss_gym -> dotaoss_world enables forbidden {forbidden} feature",
                graph.declarations(forwarded),
            )
            for kind in (None, "dev", "build"):
                direct_sim = self.package("kit01", "dotaoss_sim", kind=kind)
                direct_sim["dependencies"][0]["features"] = [forbidden]
                self.assertIn(
                    f"dotaoss_kit01 -> dotaoss_sim enables forbidden {forbidden} feature",
                    graph.declarations(direct_sim),
                )
            # Only dotaoss_world's own matching feature may forward `dotaoss_sim/{forbidden}`.
            facade_ok = self.package("world", "dotaoss_sim")
            facade_ok["features"][forbidden] = [f"dotaoss_sim/{forbidden}"]
            self.assertEqual(graph.declarations(facade_ok), [])
            facade_bad = self.package("world", "dotaoss_sim")
            facade_bad["features"]["bench"] = [f"dotaoss_sim/{forbidden}"]
            self.assertIn(
                f"dotaoss_world -> dotaoss_sim enables forbidden {forbidden} feature",
                graph.declarations(facade_bad),
            )
        clean = self.package("server", "dotaoss_world")
        self.assertEqual(graph.declarations(clean), [])

    def test_sim_and_kit_dag_isolation(self):
        self.assertIn("dotaoss_sim normal -> dotaoss_world", graph.declarations(self.package("sim", "dotaoss_world")))
        self.assertIn("dotaoss_sim normal -> dotaoss_kit01", graph.declarations(self.package("sim", "dotaoss_kit01")))
        self.assertIn("dotaoss_kit01 normal -> dotaoss_kit02", graph.declarations(self.package("kit01", "dotaoss_kit02")))
        self.assertIn("dotaoss_kit01 normal -> dotaoss_world", graph.declarations(self.package("kit01", "dotaoss_world")))
        self.assertIn("dotaoss_testkit normal -> dotaoss_world", graph.declarations(self.package("testkit", "dotaoss_world")))
        self.assertEqual(graph.declarations(self.package("testkit", "dotaoss_sim")), [])
        self.assertEqual(graph.declarations(self.package("testkit", "dotaoss_world", kind="dev")), [])
        self.assertEqual(
            graph.violations("kit01", set(), {"dotaoss_sim", "dotaoss_kit02", "dotaoss_world", "tokio"}),
            {"dotaoss_kit02", "dotaoss_world", "tokio"},
        )
        self.assertEqual(
            graph.violations("sim", set(), {"dotaoss_core", "dotaoss_kit01", "dotaoss_world", "tokio"}),
            {"dotaoss_kit01", "dotaoss_world", "tokio"},
        )

    def test_product_feature_cannot_enable_dev_only_dependency(self):
        package = self.package("server", "dotaoss_client_sdk", kind="dev")
        package["features"]["websocket"] = ["dotaoss_client_sdk/websocket"]
        self.assertIn(
            "dotaoss_server feature websocket enables dev-only dependency dotaoss_client_sdk",
            graph.declarations(package),
        )
        both = self.package("server", "dotaoss_wire", optional=True)
        both["dependencies"].append(dict(name="dotaoss_wire", kind="dev", req="=0.1.0", uses_default_features=False, features=[]))
        both["features"]["server"] = ["dep:dotaoss_wire"]
        self.assertEqual(graph.declarations(both), [])
        # A crate-local feature may share its name with a dev-only dependency without enabling it.
        same_name = self.package("lua", "fixture", kind="dev", req="^0.1")
        same_name["features"]["fixture"] = []
        same_name["features"]["native"] = ["fixture"]
        self.assertEqual(graph.declarations(same_name), [])

    def test_an_optional_target_edge_is_checked_under_its_package_name(self):
        package = self.package("wire", "dotaoss_core", rename="rules", optional=True, target="cfg(unix)")
        self.assertIn("dotaoss_wire normal -> dotaoss_core", graph.declarations(package))

    def test_only_dev_edges_can_pull_the_unifier(self):
        for kind in [None, "build", "dev"]:
            problems = graph.declarations(self.package("core", "dotaoss_dev_features", kind))
            self.assertEqual(bool(problems), kind != "dev")

    def test_lua_and_world_are_checked_for_browser_builds(self):
        self.assertIn("lua", graph.BROWSER)
        self.assertIn("world", graph.BROWSER)

    def test_the_delta_stream_builds_on_nothing_of_the_game_and_unpacks_only_when_asked(self):
        for kind in (None, "dev", "build"):
            self.assertIn(f"dotaoss_delta_stream {kind or 'normal'} -> dotaoss_proto", graph.declarations(self.package("delta_stream", "dotaoss_proto", kind=kind)))
        everything = {f"{graph.PREFIX}{name}" for name in graph.NORMAL} - {"dotaoss_delta_stream"}
        self.assertEqual(graph.violations("delta_stream", {"log", "log-write", "quic-client", "quic-server", "web"}, everything), everything)
        libraries = {
            "serde", "tokio", "socket2", "mio", "getrandom", "quinn", "rustls", "ring",
            "webpki-roots", "rcgen", "time", "ruzstd", "zstd", "js-sys", "wasm-bindgen",
        }
        quic_shared = {"tokio", "socket2", "mio", "getrandom", "quinn", "rustls", "ring"}
        for features, left in (
            (set(), libraries),
            ({"log"}, libraries - {"ruzstd"}),
            ({"log", "log-write"}, libraries - {"ruzstd", "zstd"}),
            ({"log", "web"}, libraries - {"ruzstd", "js-sys", "wasm-bindgen"}),
            ({"quic-client"}, libraries - quic_shared - {"webpki-roots"}),
            ({"quic-server"}, libraries - quic_shared - {"rcgen", "time"}),
            ({"quic-client", "quic-server"}, libraries - quic_shared - {"webpki-roots", "rcgen", "time"}),
        ):
            with self.subTest(features=features):
                self.assertEqual(graph.violations("delta_stream", features, libraries), left)
        self.assertIn("serde", left)
        # The browser reads logs and never writes them or runs native quinn.
        package = dict(
            name="dotaoss_delta_stream",
            features={"default": [], "log": [], "log-write": ["log"], "quic-client": [], "quic-server": [], "web": []},
        )
        for native_only in ("log-write", "quic-client", "quic-server"):
            self.assertFalse([args for args in graph.configurations(package, graph.WEB) if native_only in str(args)])
        self.assertIn(["--no-default-features", "--features", "log,log-write"], list(graph.configurations(package, None)))
        self.assertIn(["--no-default-features", "--features", "quic-client,quic-server"], list(graph.configurations(package, None)))
        self.assertIn(["--no-default-features", "--features", "log,web"], list(graph.configurations(package, graph.WEB)))

    def test_runtime_closure_and_feature_implications(self):
        self.assertEqual(graph.violations("core", set(), {"dotaoss_proto", "tokio", "getrandom"}), {"tokio", "getrandom"})
        self.assertEqual(graph.violations("replay", set(), {"tokio", "socket2", "getrandom"}), {"tokio", "socket2", "getrandom"})
        self.assertEqual(
            graph.violations(
                "world",
                set(),
                {
                    "dotaoss_wire",
                    "dotaoss_server",
                    "dotaoss_client_sdk",
                    "dotaoss_bot",
                    "dotaoss_bot_sdk",
                    "dotaoss_replay",
                    "dotaoss_testkit",
                    "tokio",
                    "socket2",
                    "getrandom",
                },
            ),
            {
                "dotaoss_wire",
                "dotaoss_server",
                "dotaoss_client_sdk",
                "dotaoss_bot",
                "dotaoss_bot_sdk",
                "dotaoss_replay",
                "dotaoss_testkit",
                "tokio",
                "socket2",
                "getrandom",
            },
        )
        self.assertEqual(
            graph.violations(
                "wire",
                set(),
                {
                    "dotaoss_core",
                    "dotaoss_client_sdk",
                    "dotaoss_replay",
                    "dotaoss_server",
                    "socket2",
                    "getrandom",
                    "tokio",
                    "mio",
                    "tungstenite",
                    "web-sys",
                },
            ),
            {
                "dotaoss_core",
                "dotaoss_client_sdk",
                "dotaoss_replay",
                "dotaoss_server",
                "socket2",
                "getrandom",
                "tokio",
                "mio",
                "tungstenite",
                "web-sys",
            },
        )
        self.assertEqual(graph.violations("wire", {"native"}, {"getrandom", "socket2", "tokio", "mio"}), {"getrandom", "socket2", "tokio", "mio"})
        self.assertEqual(graph.violations("wire", {"tokio"}, {"socket2", "tokio", "mio", "getrandom", "tungstenite"}), {"getrandom", "tungstenite"})
        self.assertEqual(graph.violations("wire", {"server"}, {"socket2", "tokio", "mio", "getrandom", "tungstenite", "web-sys"}), {"web-sys"})
        self.assertEqual(graph.violations("wire", {"websocket"}, {"getrandom", "tungstenite", "tokio", "mio"}), {"tokio", "mio"})
        self.assertEqual(
            graph.violations(
                "client_sdk",
                set(),
                {
                    "dotaoss_wire",
                    "dotaoss_server",
                    "dotaoss_replay",
                    "socket2",
                    "getrandom",
                    "mio",
                    "tokio",
                    "web-sys",
                    "miniz_oxide",
                    "ruzstd",
                },
            ),
            {
                "dotaoss_wire",
                "dotaoss_server",
                "dotaoss_replay",
                "socket2",
                "getrandom",
                "mio",
                "tokio",
                "web-sys",
                "miniz_oxide",
                "ruzstd",
            },
        )
        self.assertEqual(graph.violations("client_sdk", {"web"}, {"dotaoss_wire", "web-sys", "miniz_oxide"}), set())
        self.assertEqual(graph.violations("client_sdk", {"web"}, {"dotaoss_replay", "ruzstd", "socket2", "getrandom"}), {"dotaoss_replay", "ruzstd", "socket2", "getrandom"})
        self.assertEqual(graph.violations("client_sdk", {"websocket"}, {"dotaoss_wire"}), {"websocket requires transport", "dotaoss_wire"})
        self.assertEqual(graph.violations("client_sdk", {"transport"}, {"dotaoss_wire", "miniz_oxide"}), set())
        self.assertEqual(
            graph.violations("client_sdk", {"transport"}, {"dotaoss_replay", "ruzstd", "socket2", "tokio", "mio", "getrandom", "web-sys"}),
            {"dotaoss_replay", "ruzstd", "socket2", "tokio", "mio", "getrandom", "web-sys"},
        )
        self.assertEqual(graph.violations("client_sdk", {"transport", "tokio"}, {"dotaoss_wire", "socket2", "tokio", "mio", "getrandom"}), {"getrandom"})
        self.assertEqual(graph.violations("client_sdk", {"tokio"}, {"dotaoss_wire"}), {"tokio requires transport", "dotaoss_wire"})
        self.assertEqual(graph.violations("client_sdk", {"transport", "websocket"}, {"dotaoss_wire", "getrandom", "tokio", "mio"}), {"tokio", "mio"})
        self.assertEqual(graph.violations("core", set(), {"tracing-subscriber"}), {"tracing-subscriber"})
        self.assertEqual(graph.violations("wire", {"server"}, {"tracing-subscriber"}), {"tracing-subscriber"})
        self.assertEqual(graph.violations("client_sdk", {"transport", "tokio"}, {"tracing-subscriber"}), {"tracing-subscriber"})
        self.assertEqual(graph.violations("lua", set(), {"tracing-subscriber"}), {"tracing-subscriber"})
        self.assertEqual(graph.violations("lua", {"native"}, {"tracing-subscriber"}), set())
        self.assertEqual(graph.violations("dem_convert", {"viewer"}, {"tracing-subscriber"}), {"tracing-subscriber"})
        self.assertEqual(graph.violations("dem_convert", {"viewer", "cli"}, {"tracing-subscriber"}), set())
        self.assertEqual(graph.violations("client_sdk", {"replay"}, {"dotaoss_replay", "ruzstd"}), set())
        self.assertEqual(graph.violations("client_sdk", {"replay"}, {"dotaoss_wire", "miniz_oxide"}), {"dotaoss_wire", "miniz_oxide"})
        self.assertIn("dotaoss_client_sdk normal -> dotaoss_wire must be optional", graph.declarations(self.package("client_sdk", "dotaoss_wire", optional=False)))
        self.assertEqual(graph.declarations(self.package("client_sdk", "dotaoss_wire", optional=True)), [])
        self.assertIn("dotaoss_client_sdk normal -> dotaoss_replay must be optional", graph.declarations(self.package("client_sdk", "dotaoss_replay", optional=False)))
        self.assertEqual(graph.declarations(self.package("client_sdk", "dotaoss_replay", optional=True)), [])
        self.assertEqual(
            graph.violations(
                "gym",
                set(),
                {
                    "dotaoss_world",
                    "dotaoss_client_sdk",
                    "dotaoss_bot_sdk",
                    "dotaoss_core",
                    "dotaoss_replay",
                    "dotaoss_wire",
                    "dotaoss_server",
                    "tokio",
                    "socket2",
                    "getrandom",
                },
            ),
            {
                "dotaoss_world",
                "dotaoss_client_sdk",
                "dotaoss_bot_sdk",
                "dotaoss_core",
                "dotaoss_replay",
                "dotaoss_wire",
                "dotaoss_server",
                "tokio",
                "socket2",
                "getrandom",
            },
        )
        self.assertEqual(
            graph.violations("gym", {"world"}, {"dotaoss_world", "dotaoss_client_sdk", "dotaoss_server", "dotaoss_wire", "zstd", "ruzstd"}),
            {"dotaoss_server", "dotaoss_wire", "zstd", "ruzstd"},
        )
        self.assertEqual(
            graph.violations(
                "testkit",
                set(),
                {"dotaoss_sim", "dotaoss_world", "dotaoss_kit01", "dotaoss_server", "dotaoss_wire", "dotaoss_client_sdk", "dotaoss_replay", "ruzstd", "tokio", "socket2", "getrandom"},
            ),
            {"dotaoss_world", "dotaoss_kit01", "dotaoss_server", "dotaoss_wire", "dotaoss_client_sdk", "dotaoss_replay", "ruzstd", "tokio", "socket2", "getrandom"},
        )
        self.assertEqual(
            graph.violations("testkit", {"parity"}, {"dotaoss_client_sdk", "dotaoss_replay", "dotaoss_server", "dotaoss_wire"}),
            {"dotaoss_server", "dotaoss_wire"},
        )
        self.assertEqual(
            graph.violations("testkit", {"host"}, {"dotaoss_server", "dotaoss_wire", "dotaoss_replay", "dotaoss_client_sdk"}),
            {"dotaoss_client_sdk"},
        )
        for dep in ("dotaoss_client_sdk", "dotaoss_replay", "dotaoss_server", "dotaoss_wire"):
            self.assertIn(f"dotaoss_testkit normal -> {dep} must be optional", graph.declarations(self.package("testkit", dep, optional=False)))
            self.assertEqual(graph.declarations(self.package("testkit", dep, optional=True)), [])
        self.assertEqual(
            graph.violations("bot_sdk", set(), {"dotaoss_bot", "dotaoss_lua", "dotaoss_world", "dotaoss_server", "dotaoss_gym", "dotaoss_wire", "dotaoss_replay", "zstd", "ruzstd", "tracing-subscriber"}),
            {"dotaoss_bot", "dotaoss_lua", "dotaoss_world", "dotaoss_server", "dotaoss_gym", "dotaoss_wire", "dotaoss_replay", "zstd", "ruzstd", "tracing-subscriber"},
        )
        self.assertEqual(graph.violations("bot_sdk", {"play"}, {"dotaoss_replay", "tracing-subscriber"}), {"tracing-subscriber"})
        self.assertEqual(graph.violations("bot_sdk", {"cli"}, {"dotaoss_replay", "tracing-subscriber"}), set())
        self.assertIn("dotaoss_bot_sdk normal -> dotaoss_replay must be optional", graph.declarations(self.package("bot_sdk", "dotaoss_replay", optional=False)))
        self.assertEqual(graph.declarations(self.package("bot_sdk", "dotaoss_replay", optional=True)), [])
        self.assertIn("dotaoss_bot_sdk normal -> dotaoss_bot", graph.declarations(self.package("bot_sdk", "dotaoss_bot")))
        self.assertEqual(
            graph.violations("bot", set(), {"dotaoss_lua", "dotaoss_world", "dotaoss_server", "dotaoss_gym", "dotaoss_wire", "dotaoss_replay", "zstd", "ruzstd", "serde_json", "tracing-subscriber"}),
            {"dotaoss_lua", "dotaoss_world", "dotaoss_server", "dotaoss_gym", "dotaoss_wire", "dotaoss_replay", "zstd", "ruzstd", "serde_json", "tracing-subscriber"},
        )
        self.assertEqual(graph.violations("bot", {"cli"}, {"dotaoss_replay", "serde_json", "tracing", "tracing-subscriber"}), set())
        self.assertEqual(graph.violations("bot", {"cli"}, {"dotaoss_lua", "dotaoss_world", "dotaoss_server", "dotaoss_gym"}), {"dotaoss_lua", "dotaoss_world", "dotaoss_server", "dotaoss_gym"})
        self.assertIn("dotaoss_bot normal -> dotaoss_replay", graph.declarations(self.package("bot", "dotaoss_replay", optional=True)))
        self.assertIn("dotaoss_gym normal -> dotaoss_bot", graph.declarations(self.package("gym", "dotaoss_bot")))
        self.assertIn("dotaoss_gym normal -> dotaoss_client_sdk must be optional", graph.declarations(self.package("gym", "dotaoss_client_sdk", optional=False)))
        self.assertEqual(graph.declarations(self.package("gym", "dotaoss_client_sdk", optional=True)), [])
        self.assertEqual(
            graph.violations("lua", set(), {"dotaoss_wire", "heatel", "heatel_dota", "socket2", "getrandom", "tokio", "zstd"}),
            {"dotaoss_wire", "heatel", "heatel_dota", "socket2", "getrandom", "tokio", "zstd"},
        )
        self.assertEqual(graph.violations("lua", {"native"}, {"dotaoss_wire", "heatel", "getrandom"}), set())
        self.assertIn("dotaoss_lua normal -> dotaoss_server", graph.declarations(self.package("lua", "dotaoss_server")))
        self.assertEqual(graph.violations("proto", set(), {"miniz_oxide"}), set())
        self.assertIn("dotaoss_proto normal -> miniz_oxide", graph.declarations(self.package("proto", "miniz_oxide")))
        self.assertEqual(
            graph.violations("dem_convert", set(), {"clap", "serde_json", "sha2", "dotaoss_core"}),
            {"clap", "serde_json", "sha2"},
        )
        self.assertEqual(
            graph.violations("dem_convert", {"viewer"}, {"clap", "serde_json", "sha2"}),
            {"clap"},
        )
        self.assertEqual(
            graph.violations("dem_convert", {"viewer", "cli"}, {"clap", "serde_json", "sha2"}),
            set(),
        )

    def test_no_legacy_escape_hatches_remain(self):
        self.assertFalse(hasattr(graph, "LEGACY"))
        self.assertFalse(hasattr(graph, "LEGACY_DEV"))
        self.assertFalse(hasattr(graph, "stale_legacy"))

    def test_fuzz_manifests_cannot_enable_dotaoss_world_unstable(self):
        for forbidden in ("unstable", "test-support"):
            direct = {
                "dependencies": {
                    "dotaoss_world": {"path": "../crates/dotaoss_world", "features": [forbidden]},
                }
            }
            self.assertIn(
                f"fuzz/Cargo.toml -> dotaoss_world enables forbidden {forbidden} feature",
                graph.fuzz_unstable_violations("fuzz/Cargo.toml", direct),
            )
            renamed = {
                "target": {
                    "cfg(unix)": {
                        "dependencies": {
                            "sim": {"package": "dotaoss_world", "path": "../crates/dotaoss_world"},
                        }
                    }
                },
                "features": {"peek": [f"sim?/{forbidden}"]},
            }
            self.assertIn(
                f"fuzz/Cargo.toml -> dotaoss_world enables forbidden {forbidden} feature",
                graph.fuzz_unstable_violations("fuzz/Cargo.toml", renamed),
            )
        clean = {
            "dependencies": {
                "dotaoss_world": {"path": "../crates/dotaoss_world"},
            }
        }
        self.assertEqual(graph.fuzz_unstable_violations("fuzz/Cargo.toml", clean), [])

    def test_archived_or_unknown_workspace_members_must_be_reviewed(self):
        self.assertTrue(graph.declarations(dict(name="dotaoss_future", dependencies=[], features={})))

    def test_bot_and_bot_sdk_clippy_configs_must_match(self):
        import pathlib
        import tempfile

        self.assertEqual(graph.check_shared_clippy_configs(), [])
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            sdk = root / "crates" / "dotaoss_bot_sdk" / "clippy.toml"
            bot = root / "crates" / "dotaoss_bot" / "clippy.toml"
            sdk.parent.mkdir(parents=True)
            bot.parent.mkdir(parents=True)
            sdk.write_text("allow-unwrap-in-tests = true\n", encoding="utf-8")
            bot.write_text("allow-unwrap-in-tests = true\n", encoding="utf-8")
            self.assertEqual(graph.check_shared_clippy_configs(root), [])
            bot.write_text("allow-unwrap-in-tests = false\n", encoding="utf-8")
            self.assertEqual(
                graph.check_shared_clippy_configs(root),
                ["crates/dotaoss_bot/clippy.toml must stay identical to crates/dotaoss_bot_sdk/clippy.toml"],
            )
