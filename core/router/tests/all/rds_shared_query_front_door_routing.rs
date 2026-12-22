// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the assembled router, of rules the
//! OWNING crate pins over tables of inputs.
//!
//! What it held: Amazon DocumentDB's subnet-group and cluster-parameter-group paths asked
//! under the key that names that service — that each request reaches exactly one service and
//! is answered in that family's own `text/xml` envelope, that a subnet group created there
//! reads back there while a name state does not hold is the modelled
//! `DBSubnetGroupNotFoundFault`, that a published cluster parameter group reads back while an
//! unheld name is `DBParameterGroupNotFound`, and that an undeclared `Action` is the query
//! protocol's own `InvalidAction`.
//!
//! Each of those rules stays asserted, as this file's own header said: "the crate's own suite
//! (`services/service-com-amazonaws-docdb-amazonrdsv19/tests/all/`) states these rules over
//! tables of inputs". The axis this file added beside them — that they survive ASSEMBLY, with
//! every other service mounted — is kept by the sibling it borrowed its harness from,
//! `all/rds_docdb_neptune_signing_name_routing.rs`, which drives the shared `rds` key and each
//! peer's own key over the three services on one engine and asserts that no request is ever
//! answered with the router's own `AmbiguousService` / `UnknownService`, and by
//! `all/boot_serve.rs` for the assembled front door itself. The in-process hop this file also
//! exercised — a front door resolving `SubnetIds` against the service that owns subnets — is
//! read by `all/rds_db_instance_network_placement.rs`.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate enforces: a second driving of rules a sibling and the owning crate already
//! pin over wider tables is what goes first.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one; `automod` declares it as an empty module, which runs no test, and
//! the next change able to delete a file should delete it.
