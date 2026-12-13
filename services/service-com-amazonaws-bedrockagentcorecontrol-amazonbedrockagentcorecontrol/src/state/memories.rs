// SPDX-License-Identifier: CC0-1.0

//! The memory store's own ceiling: how this service words [`MAX_MEMORIES`] being met.
//!
//! Stated once, beside the memory record rather than in any one `ops/` file, because more
//! than one path writes into that store — `CreateMemory` and the harness that creates the
//! memory it manages — and one store cannot be reported full in two different sentences.

use super::*;

/// How this service words [`MAX_MEMORIES`] being met: the ceiling the account is at, in the
/// form every ceiling of this service is reported in.
pub fn memory_quota_met() -> String {
    format!("this account already holds the maximum of {MAX_MEMORIES} memories")
}
