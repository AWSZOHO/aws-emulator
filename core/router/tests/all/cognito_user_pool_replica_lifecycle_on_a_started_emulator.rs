// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a leg, kept because `automod` declares one module per `.rs` file
//! under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the multi-Region user pool replica lifecycle on the emulator a client STARTS — the
//! built binary, on its own port, with request authentication on, reached over TLS with calls
//! signed for two Regions — over a real multi-Region customer-managed key. The rule all of its
//! rows are rows of (the replica record a Region holds is what every read of that pool reports,
//! in either of the pool's Regions) is stated and spanned by
//! [`crate::cognito_user_pool_replica_over_a_multi_region_key`], which pins it over a router
//! assembled inside the test process, and by the owning crate's own `user_pool_replicas`,
//! `user_pool_replica_end_to_end` and `user_pool_replica_deletion` suites, which pin the
//! per-operation halves; what this file held was a further driving of that rule on the started
//! binary.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release, so the reach is bought
//! where a rule is already stated and spanned elsewhere. It asserts nothing, on purpose.
