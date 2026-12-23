// SPDX-License-Identifier: CC0-1.0

//! The RESTORATION STATE a listing reports about one stored object version, and what asks
//! for it.
//!
//! A listing of what a bucket holds reports an entry's restoration state only when the
//! request ASKED for it: `OptionalObjectAttributes` names the optional attributes a listing
//! is to report, and its one value is `RestoreStatus`
//! (`smithy_query(query="shape",shape="OptionalObjectAttributes")` reports `[RestoreStatus]`),
//! carried on the `x-amz-optional-object-attributes` header of `ListObjectVersions`,
//! `ListObjectsV2` and `ListObjects` alike. A listing that names none reports no restoration
//! state at all, which is why this is read from the request rather than written for every
//! entry.
//!
//! WHAT it reports is the state of the restore recorded on that version
//! ([`super::ObjectRestore`]), read at the instant the listing answers — the same record and
//! the same reading every other reader of that object reports through `x-amz-restore`
//! ([`super::ObjectRestore::header_value`]), so a listing and a `HeadObject` of the same
//! version cannot disagree about whether its temporary copy is there:
//!
//! * `IsRestoreInProgress` is true while the retrieval runs — "specifies whether the object is
//!   currently being restored. If the object restoration is in progress, the header returns
//!   the value `TRUE`" (`RestoreStatus$IsRestoreInProgress`);
//! * once it has completed, that member is false and `RestoreExpiryDate` says when the copy
//!   goes away — "indicates when the restored copy will expire. This value is populated only
//!   if the object has already been restored" (`RestoreStatus$RestoreExpiryDate`);
//! * and a version that has not been restored carries NO `RestoreStatus` at all — "if the
//!   object hasn't been restored, there is no header response"
//!   (`RestoreStatus$IsRestoreInProgress`) — which is equally the state of a version whose
//!   restored copy has since expired, since that version is archived again.

use ::std::time::SystemTime;

use super::ObjectRestore;

/// The one attribute `OptionalObjectAttributes` publishes
/// (`smithy_query(query="shape",shape="OptionalObjectAttributes")` reports `[RestoreStatus]`,
/// the same set the generated value list [`crate::ops::types::OPTIONAL_OBJECT_ATTRIBUTES_VALUES`]
/// carries).
pub const RESTORE_STATUS_ATTRIBUTE: &str = "RestoreStatus";

/// Whether a listing carrying `attributes` asked for each entry's restoration state.
///
/// The value travels in a header, so the comparison is the case-insensitive one every header
/// value of this service is read by; the boundary already refuses a value the model's enum
/// does not publish.
#[must_use]
pub fn restore_status_requested(attributes: Option<&[String]>) -> bool {
    attributes.is_some_and(|attributes| {
        attributes
            .iter()
            .any(|attribute| attribute.eq_ignore_ascii_case(RESTORE_STATUS_ATTRIBUTE))
    })
}

/// The `RestoreStatus` a listing reports for a version carrying `restore`, read at `instant`,
/// or `None` for a version with no restored copy to report — one that was never restored, and
/// one whose copy has expired.
#[must_use]
pub fn reported_restore_status(
    restore: Option<&ObjectRestore>,
    instant: SystemTime,
) -> Option<crate::ops::types::RestoreStatus> {
    let restore = restore?;
    if restore.in_progress_at(instant) {
        return Some(crate::ops::types::RestoreStatus {
            is_restore_in_progress: Some(true),
            restore_expiry_date: None,
        });
    }
    // The copy is there until the lifetime the restore asked for runs out; past that the
    // version is archived again and reports nothing, which is the one state
    // `ObjectRestore::header_value` also answers `None` for.
    let expires_at = restore.expires_at()?;
    if instant >= expires_at {
        return None;
    }
    Some(crate::ops::types::RestoreStatus {
        is_restore_in_progress: Some(false),
        restore_expiry_date: Some(::aws_smithy_types::DateTime::from(expires_at)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::std::time::Duration;

    /// RULE: a listing reports a version's restoration state only when it asked for it, and
    /// the state it reports is the one the recorded restore is in at the instant the listing
    /// answers. The rows differ along what the request named and along where the reading
    /// instant falls relative to the restore's own two instants.
    #[test]
    fn a_listing_reports_the_restore_state_the_version_is_in_when_it_asked_for_one() {
        let named: [(&str, Option<Vec<String>>, bool); 5] = [
            ("a listing that named no attributes", None, false),
            ("a listing that named an empty list", Some(Vec::new()), false),
            (
                "a listing that named the attribute",
                Some(vec![RESTORE_STATUS_ATTRIBUTE.to_string()]),
                true,
            ),
            (
                "a listing that named it in another case",
                Some(vec!["restorestatus".to_string()]),
                true,
            ),
            (
                "a listing that named it beside another value",
                Some(vec!["Other".to_string(), RESTORE_STATUS_ATTRIBUTE.to_string()]),
                true,
            ),
        ];
        for (case, attributes, expected) in named {
            let actual = restore_status_requested(attributes.as_deref());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected restore_status_requested == {expected}, got {actual}"
            );
        }

        let available_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let restore = ObjectRestore {
            tier: super::super::DEFAULT_RESTORE_TIER.to_string(),
            days: 2,
            available_at,
        };
        let expires_at = restore.expires_at().expect("the lifetime names an instant");
        /// One row of the reported-state table: the case, the restore the version carries, the
        /// instant the listing answers at, and the state it must report — `(whether the
        /// retrieval is reported as running, whether an expiry is reported)` or `None` for a
        /// version that reports no restoration state at all.
        type ReportedRow<'r> = (
            &'static str,
            Option<&'r ObjectRestore>,
            SystemTime,
            Option<(bool, bool)>,
        );
        let rows: [ReportedRow<'_>; 5] = [
            ("a version never restored", None, available_at, None),
            (
                "a retrieval still running",
                Some(&restore),
                available_at - Duration::from_secs(1),
                Some((true, false)),
            ),
            (
                "the instant the copy falls due",
                Some(&restore),
                available_at,
                Some((false, true)),
            ),
            (
                "the last instant before the copy expires",
                Some(&restore),
                expires_at - Duration::from_secs(1),
                Some((false, true)),
            ),
            (
                "the instant the copy expires",
                Some(&restore),
                expires_at,
                None,
            ),
        ];
        for (case, recorded, instant, expected) in rows {
            let actual = reported_restore_status(recorded, instant);
            match expected {
                None => assert!(
                    actual.is_none(),
                    "case {case:?}: expected no RestoreStatus, got {actual:?}"
                ),
                Some((in_progress, dated)) => {
                    let status = actual.expect(case);
                    assert_eq!(
                        status.is_restore_in_progress,
                        Some(in_progress),
                        "case {case:?}: expected IsRestoreInProgress {in_progress}, got {:?}",
                        status.is_restore_in_progress
                    );
                    assert_eq!(
                        status.restore_expiry_date.is_some(),
                        dated,
                        "case {case:?}: expected a RestoreExpiryDate present == {dated}, got {:?}",
                        status.restore_expiry_date
                    );
                    if dated {
                        assert_eq!(
                            status.restore_expiry_date,
                            Some(::aws_smithy_types::DateTime::from(expires_at)),
                            "case {case:?}: expected the copy's own expiry, got {:?}",
                            status.restore_expiry_date
                        );
                    }
                }
            }
        }
    }
}
