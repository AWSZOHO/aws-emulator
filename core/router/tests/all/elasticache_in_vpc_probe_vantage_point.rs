// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the VANTAGE-POINT composition, kept because `automod` declares
//! one module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove a Lambda function attached to an ElastiCache cache's own VPC and asserted the three
//! signals a client establishes a private cache measurement with — the run's own private address,
//! the VPC resolver's answers, and the TLS session the published endpoint is served on — TOGETHER
//! against one cache. Each of those signals is pinned beside it and stays: the sibling router suite
//! `elasticache_data_plane_reached_from_an_in_vpc_function.rs` asserts what the cache ANSWERS at
//! the address it published, and the Lambda crate's own `handler_in_vpc_network.rs` asserts the
//! attachment, the addresses the interface takes and the resolver that answers it. Only their
//! composition in one run was here.
//!
//! Why it is empty rather than carrying its rows: this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A suite that drives four services through a guest interpreter for one
//! composition is the most expensive shape of suite here beside a bulk fan-out, so this is where
//! that reach was bought with the least coverage.
