// SPDX-License-Identifier: CC0-1.0

//! The rule the batch package-version write operations share: a batch is applied WHOLE, or
//! not at all.
//!
//! `CopyPackageVersions`, `DeletePackageVersions`, `DisposePackageVersions` and
//! `UpdatePackageVersionsStatus` each name a LIST of versions and answer 200 with two
//! modelled maps — `successfulVersions` and `failedVersions`. The decision each one owes a
//! named version is its own (a version the addressed side does not hold, a revision or a
//! status precondition that does not hold, a destination that already holds it, an origin
//! configuration that blocks it), but whether the call APPLIES those decisions is a
//! property of the whole batch: one named version that cannot be written stops the call, so
//! nothing is written and every version that could have been written is reported
//! [`PACKAGE_VERSION_ERROR_SKIPPED`] instead — the modelled code
//! (`PackageVersionErrorCode` = ALREADY_EXISTS | MISMATCHED_REVISION | MISMATCHED_STATUS |
//! NOT_ALLOWED | NOT_FOUND | SKIPPED) that exists for exactly this outcome and for no
//! other.
//!
//! So a handler of this family decides every named version against the store as the call
//! found it and writes NOTHING while deciding; only once every decision is in does it
//! commit, and only when all of them succeeded. A caller using a precondition as an
//! optimistic lock therefore gets the whole transition or none of it, and the state-change
//! events the call announces are exactly the writes it made.

use crate::ops::types::PackageVersionError;

/// `PackageVersionErrorCode$SKIPPED`: this version could have been written, and was not,
/// because another version named by the same call could not.
pub const PACKAGE_VERSION_ERROR_SKIPPED: &str = "SKIPPED";

/// One entry of a `failedVersions` map: the modelled error code and why.
#[must_use]
pub fn version_error(error_code: &str, error_message: String) -> PackageVersionError {
    PackageVersionError {
        error_code: Some(error_code.to_string()),
        error_message: Some(error_message),
    }
}

/// The entry a version the stopped call did not write carries.
///
/// `work` is the past participle of what the operation does to a version it writes —
/// "copied", "deleted", "disposed", "updated" — because the reason names the OTHER version's
/// failure, which is nothing about this version itself.
#[must_use]
pub fn skipped(package: &str, version: &str, work: &str) -> PackageVersionError {
    version_error(
        PACKAGE_VERSION_ERROR_SKIPPED,
        format!(
            "Package version {package} {version} was skipped because another package version \
             in the same request could not be {work}."
        ),
    )
}

/// What `CopyPackageVersions` does to a version it writes.
pub const WORK_COPIED: &str = "copied";

/// What `DeletePackageVersions` does to a version it writes.
pub const WORK_DELETED: &str = "deleted";

/// What `DisposePackageVersions` does to a version it writes.
pub const WORK_DISPOSED: &str = "disposed";

/// What `UpdatePackageVersionsStatus` does to a version it writes.
pub const WORK_UPDATED: &str = "updated";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `SKIPPED` entry carries the modelled code and states that ANOTHER version of
    /// the same request stopped the call — whichever operation of the family reports it.
    #[test]
    fn a_skipped_entry_names_the_code_and_the_work_that_was_not_done() {
        for (case, work) in [
            ("a copy", WORK_COPIED),
            ("a delete", WORK_DELETED),
            ("a disposal", WORK_DISPOSED),
            ("a status update", WORK_UPDATED),
        ] {
            let entry = skipped("left-pad", "1.0.0", work);
            assert_eq!(
                entry.error_code.as_deref(),
                Some(PACKAGE_VERSION_ERROR_SKIPPED),
                "case {case:?}: expected the modelled SKIPPED code, got {:?}",
                entry.error_code
            );
            let expected = format!(
                "Package version left-pad 1.0.0 was skipped because another package version \
                 in the same request could not be {work}."
            );
            assert_eq!(
                entry.error_message.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {:?}",
                entry.error_message
            );
        }
    }
}
