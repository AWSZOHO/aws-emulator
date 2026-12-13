// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It stated for the whole set of pinned components what five suites of this target stated one
//! component at a time: ONE locked copy of each crate a component is built out of, inside the
//! bound its pin states, and every manifest requirement on it agreeing with that copy. It read
//! the two committed files only — it started no router and called no service — so it needed
//! none of the service crates this crate's one integration-test target links, whose compiled
//! code has to stay inside the link budget.
//!
//! Those rules, and the shared lock and manifest readers they were built on, now live in a
//! crate whose test target links that crate alone, at
//! `services/smithy-model-embed/tests/all/workspace_locked_component_pins.rs`: its
//! pinned-component table carries every component and every bound this suite's table carried —
//! the SQL engine binding and the native library it links, the Edwards25519 pair, the JSON
//! reader, and the Python guest's interpreter, arithmetic and five parser crates — with the
//! floor where the pin exists to take a fix and the refused release where a later one cannot be
//! built here, the exact-pin rule, the requirement rule over the manifests a fix may edit, and
//! the lock-covers-every-manifest rule. Its own synthetic locks and manifests pin that each of
//! those reports fires, as the last three checks here did.
