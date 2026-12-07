//! Extension-trait staging module for domain-specific scenario helpers.
//!
//! Subsystem suites can define extension traits on [`crate::TestServer`], [`crate::ActorCmd`],
//! [`crate::ScenarioBuilder`], or [`crate::UnitSnap`] in submodules here before promoting
//! general-purpose helpers into the core API.
