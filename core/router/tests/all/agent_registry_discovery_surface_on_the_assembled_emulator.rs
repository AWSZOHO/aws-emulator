// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving, on the ASSEMBLED emulator, of rules the owning
//! crates already pin, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it drove — the Agent Registry discovery reads answered with their own outcomes once a
//! registry and a record authored through the control plane exist, the `404`
//! `ResourceNotFoundException` for an identifier the account holds no registry for, the `400`
//! `ValidationException` for one outside `RegistryIdentifier`'s own `@pattern`, and the `403`
//! `AccessDeniedException` taken before the registry is resolved — is pinned, row for row and
//! over wider tables, by the crates that own those answers:
//! `services/service-com-amazonaws-agentregistry-agentregistry/tests/all/discovery_read_path.rs`
//! (what each read reports), `.../discovery_read_authorization.rs` (the decision and the
//! allowed caller's answer), `.../registry_read_refusals.rs` (every refusal class, including
//! the page-size bound) and `.../owner_store_is_the_discovery_surface.rs` (the records the
//! reads report are the control plane's own), beside the control plane's
//! `services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/tests/all/control_served_beside_its_data_plane.rs`
//! (both planes mounted on one engine) and `.../signing_name_routing.rs`. The router-level
//! half — WHICH of the two services that share the `agent-registry` signing name claims a
//! request, with every other service mounted beside them — is
//! [`crate::agent_registry_signing_name_routing`], which stays. So nothing this file asserted
//! is unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A driving of rules a sibling and the owning crates already pin,
//! through the heaviest harness in this target (every service mounted), is where that reach is
//! bought most cheaply, so it asserts nothing, on purpose. The next change that can delete a
//! path should remove this file.
