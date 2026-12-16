// SPDX-License-Identifier: CC0-1.0

//! WHERE a report group's raw results are exported, as the service resolves it.
//!
//! # The rule this module implements
//!
//! A report group states the export destination it is configured with, and the members
//! CodeBuild supplies rather than the client are stated with the value the destination is
//! actually configured with — the same resolution a project's output artifacts
//! ([`super::effective_artifacts`]) and its log destination
//! ([`super::effective_s3_logs_config`]) go through, performed when the record is
//! PERSISTED so every later read reports the destination a report run would be exported
//! to.
//!
//! `S3ReportExportConfig$bucketOwner` is "The Amazon Web Services account identifier of the
//! owner of the Amazon S3 bucket", and the bucket a request names without naming an owner
//! is a bucket of the account that is configuring it: that is the one owner the service
//! has for it, and a client reading the member to build a cross-account bucket policy needs
//! it stated rather than null.

use crate::ops::types::{ReportExportConfig, S3ReportExportConfig};

/// `destination` as the SERVICE resolves it: the owner of the export bucket stated as the
/// account that configured it when the request named none.
#[must_use]
pub fn effective_s3_report_export_config(
    mut destination: S3ReportExportConfig,
) -> S3ReportExportConfig {
    destination.bucket_owner = Some(
        destination
            .bucket_owner
            .filter(|owner| !owner.is_empty())
            .unwrap_or_else(|| ::emulator_server::emulator_account_id().to_string()),
    );
    destination
}

/// `config` as the SERVICE resolves it: the export destination with every member CodeBuild
/// supplies rather than the client stated ([`effective_s3_report_export_config`]).
///
/// Called wherever a report group's export configuration is persisted —
/// `CreateReportGroup` and `UpdateReportGroup` — so the resolution happens on the write.
/// A configuration that names no `s3Destination` describes no bucket, so there is no
/// owner to state for it.
#[must_use]
pub fn effective_report_export_config(mut config: ReportExportConfig) -> ReportExportConfig {
    config.s3_destination = config.s3_destination.map(effective_s3_report_export_config);
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the owner of the export bucket is stated for every configuration that names a
    /// bucket — the account that configured it when the request named no owner, and the
    /// owner the request named otherwise.
    ///
    /// The rows differ along what the rule generalises over: whether the request names an
    /// owner, whether it names an empty one, and whether it names a destination at all.
    #[test]
    fn the_export_destination_states_the_owner_of_its_bucket() {
        let account = ::emulator_server::emulator_account_id().to_string();
        let destination = |owner: Option<&str>| S3ReportExportConfig {
            bucket: Some("report-bucket".to_string()),
            bucket_owner: owner.map(str::to_string),
            path: None,
            packaging: None,
            encryption_key: None,
            encryption_disabled: None,
        };
        // (case, the configured destination, the owner the resolution states)
        let rows: Vec<(&str, Option<S3ReportExportConfig>, Option<String>)> = vec![
            ("a bucket with no owner named", Some(destination(None)), Some(account.clone())),
            (
                "a bucket whose owner is named as the empty string",
                Some(destination(Some(""))),
                Some(account.clone()),
            ),
            (
                "a bucket owned by another account",
                Some(destination(Some("210987654321"))),
                Some("210987654321".to_string()),
            ),
            ("no destination at all", None, None),
        ];
        for (case, configured, expected) in rows {
            let resolved = effective_report_export_config(ReportExportConfig {
                export_config_type: Some(super::super::REPORT_EXPORT_TYPE_S3.to_string()),
                s3_destination: configured,
            });
            let owner = resolved
                .s3_destination
                .as_ref()
                .and_then(|destination| destination.bucket_owner.clone());
            assert_eq!(
                owner, expected,
                "case {case:?}: expected the bucket owner {expected:?}, got {owner:?}"
            );
        }
    }
}
