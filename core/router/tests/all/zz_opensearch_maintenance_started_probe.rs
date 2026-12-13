// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the OpenSearch Service node-maintenance flow a polling client runs — create a
//! three-data-node domain, wait for it to settle, read its node census, start a maintenance
//! action on a published data node, poll that action until it is terminal and read the listing
//! back — against the emulator a customer STARTS. Every call of that flow is ONE service's, so
//! the rule behind it is the OpenSearch crate's own to state and to span, and the started
//! binary's front door, including the query string this flow's status read carries, is driven
//! by [`crate::boot_serve`] and by the started-binary suites that keep their own rules.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply. It asserts nothing, on purpose.
