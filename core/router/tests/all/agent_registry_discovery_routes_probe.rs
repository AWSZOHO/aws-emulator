// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It drove the Agent Registry discovery routes against the ASSEMBLED emulator to show that each
//! of them is claimed and served by the data plane and that a request binding no route of either
//! Agent Registry model earns that endpoint's own modelled refusal. Both halves are read by the
//! suites that own them, over the same assembled router:
//! [`crate::agent_registry_signing_name_routing`] pins the claim rule over the two services that
//! share the `agent-registry` signing name, with every other service mounted beside them, and the
//! owning crates pin the discovery surface — the routes each read serves and the refusals it
//! answers —
//! in `services/service-com-amazonaws-agentregistry-agentregistry/tests/all/discovery_read_path.rs`,
//! `.../discovery_read_authorization.rs` and `.../registry_read_refusals.rs`. What this file held
//! was a third driving of those rules.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release.
