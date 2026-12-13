// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It read `ListLocations` over the wire with ONE service mounted — Amazon GameLift Servers
//! and nothing else — so nothing it reported was about more than one service. It now lives
//! in the owning crate, at
//! `services/service-com-amazonaws-gamelift-gamelift/tests/all/location_catalog_enumeration.rs`,
//! where that crate's `tests/all/main.rs` picks it up with nothing to declare; its rows, its
//! rule and its assertions moved with it unchanged. The note it carried about the owning
//! crate's hand-declared test root no longer held: that crate roots its integration tests at
//! `tests/all/main.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
