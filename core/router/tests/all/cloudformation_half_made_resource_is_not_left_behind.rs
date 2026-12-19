// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one driving of a rule its sibling pins.
//!
//! What it held: a stack whose create fails partway, leaving no half-made resource behind in the
//! service that owns it.
//!
//! The rule — a stack that rolls back deletes every resource it had created, so the owning
//! service's own read resolves none of them afterwards — is pinned by the sibling this suite named
//! itself, `cloudformation_rollback_deletes_the_buckets_it_created`.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of a rule its sibling pins is the first thing to go.
