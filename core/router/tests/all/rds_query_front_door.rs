// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the assembled router, of rules the
//! OWNING crates pin over tables of inputs.
//!
//! What it held: the cluster-snapshot family of the shared `rds` query front door, asked
//! under the `rds` signing name and under the `docdb` key — that such a request is SERVED
//! rather than answered with the router's own `AmbiguousService` / `UnknownService`, that a
//! snapshot identifier naming nothing is the modelled `DBClusterSnapshotNotFoundFault` in the
//! awsQuery `<ErrorResponse>` envelope, and that a snapshot written through the door reads
//! back through it.
//!
//! Each of those rules stays asserted. WHICH service a request for the shared key lands on —
//! exactly one of Amazon RDS, Amazon DocumentDB and Amazon Neptune, never a router-level
//! refusal — is pinned by `all/rds_docdb_neptune_signing_name_routing.rs`, which owns this
//! family's harness (the three services over one engine, the SigV4 scope builder and the
//! `<Code>` reader) and already carries the resource-lookup rows that every operation naming a
//! resource answers its own modelled not-found fault with, in that service's own envelope and
//! carrying a `RequestId`. What the snapshot family ANSWERS once a request has landed — the
//! fault, its wording over the identifier forms, and the create-then-read round trip — is
//! pinned over tables of inputs by the crates that own those operations, in
//! `services/service-com-amazonaws-rds-amazonrdsv19/tests/all` and
//! `services/service-com-amazonaws-docdb-amazonrdsv19/tests/all`. That the assembled router
//! serves its front door at all is `all/boot_serve.rs`.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate enforces: a second driving of rules a sibling and the owning crates already
//! pin over wider tables is what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one; `automod` declares it as an empty module, which runs no test, and
//! the next change able to delete a file should delete it.
