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
//!
//! `S3ReportExportConfig$packaging` documents the form the raw data takes when the request
//! names none ([`DEFAULT_REPORT_PACKAGING`]), and `$encryptionKey` is the key that raw data
//! is encrypted under, which CodeBuild resolves to the managed Amazon S3 key of the caller's
//! account and Region when the request names none
//! ([`super::default_encryption_key`] — the same resolution a project's `encryptionKey`
//! goes through). A client reading a report group back to learn where and how its reports
//! are exported needs both stated rather than null.

use crate::ops::types::{ReportExportConfig, S3ReportExportConfig};

/// The `ReportPackagingType` a report group's raw data is packaged as when its destination
/// names none.
///
/// AWS documents the default on the member itself (`S3ReportExportConfig$packaging`):
/// "NONE: CodeBuild creates the raw data in the output bucket. This is the default if
/// packaging is not specified."
pub const DEFAULT_REPORT_PACKAGING: &str = "NONE";

/// `destination` as the SERVICE resolves it, for a destination configured in `region`: the
/// owner of the export bucket stated as the account that configured it when the request
/// named none, the packaging it defaults to ([`DEFAULT_REPORT_PACKAGING`]), and the key the
/// raw data is encrypted under — the account's managed Amazon S3 key
/// ([`super::default_encryption_key`]) when the request named none.
#[must_use]
pub fn effective_s3_report_export_config(
    mut destination: S3ReportExportConfig,
    region: &str,
) -> S3ReportExportConfig {
    destination.bucket_owner = Some(
        destination
            .bucket_owner
            .filter(|owner| !owner.is_empty())
            .unwrap_or_else(|| ::emulator_server::emulator_account_id().to_string()),
    );
    destination.packaging = Some(
        destination
            .packaging
            .unwrap_or_else(|| DEFAULT_REPORT_PACKAGING.to_string()),
    );
    destination.encryption_key = Some(
        destination
            .encryption_key
            .filter(|key| !key.is_empty())
            .unwrap_or_else(|| super::default_encryption_key(region)),
    );
    destination
}

/// `config` as the SERVICE resolves it: the export destination with every member CodeBuild
/// supplies rather than the client stated ([`effective_s3_report_export_config`]).
///
/// Called wherever a report group's export configuration is persisted —
/// `CreateReportGroup` and `UpdateReportGroup` — so the resolution happens on the write.
/// A configuration that names no `s3Destination` describes no bucket, so there is no
/// owner, packaging or key to state for it.
///
/// `region` is the request's own (see [`super::request_region`]): the managed key an absent
/// `encryptionKey` resolves to is an ARN in the caller's Region and account.
#[must_use]
pub fn effective_report_export_config(
    mut config: ReportExportConfig,
    region: &str,
) -> ReportExportConfig {
    config.s3_destination = config
        .s3_destination
        .map(|destination| effective_s3_report_export_config(destination, region));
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
        let region = "us-west-2";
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
            let resolved = effective_report_export_config(
                ReportExportConfig {
                    export_config_type: Some(super::super::REPORT_EXPORT_TYPE_S3.to_string()),
                    s3_destination: configured,
                },
                region,
            );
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

    /// RULE: the packaging the raw data is written in and the key it is encrypted under are
    /// stated for every configuration that names a destination — the configured value when
    /// the request named one, and otherwise the documented default packaging
    /// ([`DEFAULT_REPORT_PACKAGING`]) and the account's managed Amazon S3 key in the Region
    /// the destination was configured in.
    ///
    /// The rows differ along what the rule generalises over: each `ReportPackagingType`
    /// value (`smithy_query(query="shape",shape="ReportPackagingType")`: ZIP | NONE), a
    /// customer-named key, an empty key, the members left out, and the Region the
    /// resolution runs in.
    #[test]
    fn the_export_destination_states_its_packaging_and_its_encryption_key() {
        let destination = |packaging: Option<&str>, key: Option<&str>| S3ReportExportConfig {
            bucket: Some("report-bucket".to_string()),
            bucket_owner: None,
            path: None,
            packaging: packaging.map(str::to_string),
            encryption_key: key.map(str::to_string),
            encryption_disabled: None,
        };
        let managed = |region: &str| super::super::default_encryption_key(region);
        // (case, region, the configured destination, the packaging and key stated)
        let rows: Vec<(&str, &str, S3ReportExportConfig, &str, String)> = vec![
            (
                "neither packaging nor key named",
                "us-west-2",
                destination(None, None),
                "NONE",
                managed("us-west-2"),
            ),
            (
                "zip packaging, no key named",
                "eu-west-1",
                destination(Some("ZIP"), None),
                "ZIP",
                managed("eu-west-1"),
            ),
            (
                "packaging named as the default, a customer key",
                "ap-southeast-2",
                destination(Some("NONE"), Some("alias/reports")),
                "NONE",
                "alias/reports".to_string(),
            ),
            (
                "a key named as the empty string",
                "us-east-1",
                destination(Some("ZIP"), Some("")),
                "ZIP",
                managed("us-east-1"),
            ),
        ];
        for (case, region, configured, packaging, key) in rows {
            let resolved = effective_report_export_config(
                ReportExportConfig {
                    export_config_type: Some(super::super::REPORT_EXPORT_TYPE_S3.to_string()),
                    s3_destination: Some(configured),
                },
                region,
            );
            let stated = resolved
                .s3_destination
                .expect("a configuration naming a destination resolves to one");
            assert_eq!(
                stated.packaging.as_deref(),
                Some(packaging),
                "case {case:?}: expected the packaging {packaging:?}, got {:?}",
                stated.packaging
            );
            assert_eq!(
                stated.encryption_key.as_deref(),
                Some(key.as_str()),
                "case {case:?}: expected the encryption key {key:?}, got {:?}",
                stated.encryption_key
            );
        }
    }
}
