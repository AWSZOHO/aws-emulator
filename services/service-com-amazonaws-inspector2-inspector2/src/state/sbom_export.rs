// SPDX-License-Identifier: CC0-1.0

//! The SOFTWARE BILL OF MATERIALS (SBOM) EXPORT REPORTS — the records
//! `CreateSbomExport` mints and `GetSbomExport` reports.
//!
//! A report is a RECORD of an export the service started at an instant for one account,
//! so everything a read reports about one is the request that created it plus the clock:
//! the format, the Amazon S3 destination and the resource filter criteria are echoed from
//! the create, and the export is still running until the span it takes to write the report
//! has fallen due ([`SBOM_EXPORT_DURATION`]), from which instant it has succeeded. Nothing
//! is written when a report is read, so two reads of one report agree and a caller polling
//! a report sees exactly what any other caller does.
//!
//! A report is recorded only once its DESTINATION resolves where the owning service holds
//! it ([`destination_bucket_is_absent`]): a create pointed at a bucket the region does not
//! hold is refused rather than answered with a report id nothing could ever deliver under.
//!
//! A report belongs to the account it was created under, so a report id is resolved
//! together with the calling account and an id minted for another account names no report
//! of this one.
//!
//! BOUNDED by [`MAX_SBOM_EXPORTS`]: `CreateSbomExport` is the only operation that adds a
//! record and refuses once the store holds that many, so a caller looping it cannot grow
//! the store without limit.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::ComAmazonawsInspector2Inspector2State;
use crate::ops::types::{Destination, ResourceFilterCriteria};

/// The `ExternalReportStatus` token of an export the service is still writing.
/// Source: `smithy_query(query="shape", shape="ExternalReportStatus")` —
/// `SUCCEEDED | IN_PROGRESS | CANCELLED | FAILED`.
pub const SBOM_EXPORT_IN_PROGRESS: &str = "IN_PROGRESS";

/// The `ExternalReportStatus` token of an export whose report has been written.
/// Source: `smithy_query(query="shape", shape="ExternalReportStatus")`.
pub const SBOM_EXPORT_SUCCEEDED: &str = "SUCCEEDED";

/// How long an SBOM export runs before the clock owes it its terminal status. The real
/// service exports asynchronously and no AWS document fixes how long one takes, so this
/// span is this emulator's own: non-zero, so a caller reading straight after the create
/// still observes an export in progress, and short enough that polling settles quickly.
pub const SBOM_EXPORT_DURATION: Duration = Duration::from_secs(3);

/// How many SBOM export reports this emulator keeps records for. `CreateSbomExport`
/// refuses once the store holds this many, so the one map a request-supplied destination
/// and filter criteria reach cannot grow without limit.
pub const MAX_SBOM_EXPORTS: usize = 1_000;

/// How this service states that a `reportId` names no SBOM export report of the calling
/// account. The sentence states the class of failure and nothing about the request, so it
/// is the same for every id that is not stored.
pub const SBOM_EXPORT_NOT_FOUND_MESSAGE: &str =
    "No sbom record was found with that ID in this account";

/// How this service states that the `s3Destination` an export was asked for names no
/// Amazon S3 bucket of the region the request was made in. The sentence states the class
/// of failure and nothing about the request — neither the rejected name nor the region —
/// so it is the same for every destination that does not resolve.
pub const DESTINATION_BUCKET_NOT_FOUND_MESSAGE: &str =
    "Bucket not found, provide a bucket that exists in current region";

/// Whether Amazon S3 ANSWERED that the region holds no bucket under the one `destination`
/// names, which is the precondition every report this service exports into a bucket has to
/// meet before it is recorded: a report written into a bucket that is not there could never
/// deliver an object, so the create is refused rather than answered with a report id a
/// caller then polls forever.
///
/// The question is put to the service that OWNS the bucket, over this emulator's own
/// in-process transport ([`::service_common::s3_client::bucket_is_absent`], an S3
/// `HeadBucket`), and `false` — establish nothing — is the answer for anything that is not
/// the object store saying it holds no such bucket, an emulator assembled with no object
/// store to ask among them.
///
/// Call it with NO state guard held — it awaits.
pub async fn destination_bucket_is_absent(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    destination: &Destination,
) -> bool {
    ::service_common::s3_client::bucket_is_absent(ctx, region, &destination.bucket_name).await
}

/// What this service states when it holds as many SBOM export reports as it keeps records
/// for.
pub fn too_many_sbom_exports_message() -> String {
    format!(
        "This emulator keeps records for at most {MAX_SBOM_EXPORTS} software bill of materials \
         (SBOM) export reports, and holds that many."
    )
}

/// One recorded SBOM export report.
#[derive(Debug, Clone)]
pub struct StoredSbomExport {
    /// The report's own id, which is also its key in the store.
    pub report_id: String,
    /// The account the export was created under: a read by another account finds no
    /// report under this id.
    pub account_id: String,
    /// The `SbomReportFormat` token the export was created with, which `format` reports.
    pub format: String,
    /// The Amazon S3 bucket and KMS key the export writes its report to, exactly as the
    /// create sent them.
    pub s3_destination: Destination,
    /// The resource filter criteria the export was created with, absent when the create
    /// carried none.
    pub filter_criteria: Option<ResourceFilterCriteria>,
    /// The instant the export was created.
    pub created_at: SystemTime,
    /// The instant the export's work falls due — the transition the CLOCK owes, stored
    /// rather than slept for, so a read derives the status and reports nothing it wrote.
    pub completes_at: SystemTime,
}

impl StoredSbomExport {
    /// The `ExternalReportStatus` this export reports at `now`: still running until its
    /// report falls due, and succeeded from that instant on.
    pub fn status(&self, now: SystemTime) -> &'static str {
        if now < self.completes_at {
            SBOM_EXPORT_IN_PROGRESS
        } else {
            SBOM_EXPORT_SUCCEEDED
        }
    }

    /// Whether this report belongs to `account_id`.
    pub fn is_owned_by(&self, account_id: &str) -> bool {
        self.account_id == account_id
    }
}

impl ComAmazonawsInspector2Inspector2State {
    /// The report `report_id` names in `account_id`, and `None` for an id that account has
    /// no record under.
    pub fn sbom_export(&self, report_id: &str, account_id: &str) -> Option<&StoredSbomExport> {
        self.sbom_exports
            .get(report_id)
            .filter(|stored| stored.is_owned_by(account_id))
    }

    /// Record an SBOM export of `account_id` created at `now` and answer its report id, or
    /// `None` when this store already holds [`MAX_SBOM_EXPORTS`] reports — in which case
    /// nothing is recorded and the caller refuses the request rather than answering with a
    /// report id nothing stands behind.
    #[must_use]
    pub fn create_sbom_export(
        &mut self,
        account_id: &str,
        format: &str,
        s3_destination: &Destination,
        filter_criteria: Option<&ResourceFilterCriteria>,
        now: SystemTime,
    ) -> Option<String> {
        if self.sbom_exports.len() >= MAX_SBOM_EXPORTS {
            return None;
        }

        let report_id = self.next_report_id(now);
        self.sbom_exports.insert(
            report_id.clone(),
            StoredSbomExport {
                report_id: report_id.clone(),
                account_id: account_id.to_string(),
                format: format.to_string(),
                s3_destination: s3_destination.clone(),
                filter_criteria: filter_criteria.cloned(),
                created_at: now,
                completes_at: now + SBOM_EXPORT_DURATION,
            },
        );
        Some(report_id)
    }

    /// Mint a `ReportId`: the creating instant and a monotonic counter laid out in the
    /// 8-4-4-4-12 lowercase-hex form the model's `@pattern` admits, so no two reports of
    /// one run are handed the same id.
    ///
    /// Source: `smithy_query(query="shape", shape="ReportId")` — `@pattern`
    /// `\b[a-f0-9]{8}\b-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-\b[a-f0-9]{12}\b`.
    fn next_report_id(&mut self, now: SystemTime) -> String {
        self.next_sbom_export_id = self.next_sbom_export_id.wrapping_add(1);
        let nanos =
            u64::try_from(now.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos())
                .unwrap_or(u64::MAX);
        let seq = self.next_sbom_export_id;
        format!(
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            (nanos >> 32) as u32,
            ((nanos >> 16) & 0xffff) as u16,
            (nanos & 0xffff) as u16,
            ((seq >> 48) & 0xffff) as u16,
            seq & 0xffff_ffff_ffff,
        )
    }
}
