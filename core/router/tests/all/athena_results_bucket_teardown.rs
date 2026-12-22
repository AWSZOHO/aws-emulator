// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove the TEARDOWN of a results bucket an Athena run had written into — list, delete
//! everything the listing reported, delete the bucket — including the version-by-version purge
//! of a versioning-enabled bucket and the `BucketNotEmpty` refusal in front of it. The Amazon
//! S3 crate is a dependency of the Athena crate (a query's results ARE objects of that store),
//! so both services mount on one engine inside that crate's own test target, where the suite
//! now is, as `services/service-com-amazonaws-athena-amazonathena/tests/all/\
//! results_bucket_teardown.rs` — same rule, same rows, same reads.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite the
//! services of one crate's own closure can state end to end belongs in that crate.
