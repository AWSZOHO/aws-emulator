// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty. It carries no test; the file stays because this
//! crate's layout check refuses an undeclared file under `tests/all/`, and an empty module
//! compiles to nothing.
//!
//! Every rule it read is pinned, unchanged, by two places that already own the harness for
//! it:
//!
//! * that an SDK Amazon DocumentDB client's cluster-parameter-group control plane is SERVED
//!   on the shared `rds` key of the PRODUCTION router — in the awsQuery XML envelope, with
//!   the modelled status and code and never a router-level JSON refusal — is pinned by the
//!   sibling suite `all/rds_shared_query_front_door_routing.rs`, which drives that same door
//!   on the whole assembled router for DocumentDB's subnet-group AND
//!   cluster-parameter-group paths (a published group read back, a name state does not hold
//!   as the modelled `404 DBParameterGroupNotFound`, an undeclared `Action` as the query
//!   protocol's own `400 InvalidAction`), beside `all/rds_docdb_neptune_signing_name_routing.rs`,
//!   which pins WHICH service claims that key;
//! * the group LIFECYCLE itself — the create and the read that finds it, the duplicate
//!   create, the modify and the read that reports it, the reset refused by the group's
//!   pending state, the describe of a group that is not there, and the delete plus the read
//!   that no longer finds it — is pinned over TABLES of inputs, every published parameter and
//!   every bound, by the crate that owns the resource:
//!   `services/service-com-amazonaws-docdb-amazonrdsv19/tests/all/cluster_parameter_groups.rs`
//!   and its sibling `subnet_and_parameter_groups.rs`, each driven over the same wire through
//!   a `MultiServiceRouter`.
//!
//! So what stood here was a third copy of one rule and a second copy of the other, in the one
//! integration-test target that links every service crate of this workspace at once — whose
//! compiled code has to stay inside the link budget.
//!
//! The content is gone rather than the file because this fixer's tool set can write a file
//! but not remove one; the next change to touch this directory should delete it.
