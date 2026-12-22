// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 destination of a pipe's execution log: the OBJECTS one execution's records
//! are delivered as, and the keys a reader of that bucket walks to find them.
//!
//! `PipeLogConfigurationParameters` names three destinations and its `Level` "applies to all
//! log destinations for the pipe", so a destination is not a value a client reads back but an
//! instruction to DELIVER the very records [`super::Execution`] produced. This module is the
//! Amazon S3 leg of that instruction: `S3LogDestination.BucketName` is "the name of the Amazon
//! S3 bucket to which EventBridge delivers the log records for the pipe", and `Prefix` is "the
//! prefix text with which to begin Amazon S3 log object names".
//!
//! A bucket is READ by listing it and fetching its objects, so what is delivered there has to
//! BE the log file a reader fetches: the records as newline-delimited JSON, gzipped, one
//! object per execution's worth of records — the one framing every vended-log delivery in this
//! tree writes ([`::service_common::vended_logs::delivered_object_over`]) — under the key
//! layout a consumer of a bucket of vended logs walks ([`Bucket::key_for`]):
//! `<prefix>/AWSLogs/<account-id>/PipesLogs/<region>/<pipe-name>/`, then the day, then the
//! file's own name. Nothing is framed or written by hand here.
//!
//! The account, the Region and the pipe name in that layout are the PIPE's own, read from the
//! record the execution ran under rather than from the destination: the configuration says
//! where the objects go, and the pipe says whose logs they are.
//!
//! The delivery is EventBridge's own, as every vended-logs write to a bucket is — it is made
//! with the emulator's transport credentials rather than as the pipe's execution role, which
//! is the role the pipe's SOURCE, ENRICHMENT and TARGET calls are made as — and it is BEST
//! EFFORT: a bucket the account does not hold loses the records and is reported in tracing,
//! because the execution has already happened and whether its log was delivered is never what
//! decides what its stages did.

use ::std::time::SystemTime;

use crate::ops::types::PipeLogConfiguration;

/// The first segment of every vended-log key, under whatever prefix the destination carries.
const LOG_FILE_ROOT_SEGMENT: &str = "AWSLogs";

/// The segment naming the SERVICE whose log files a prefix holds — EventBridge Pipes' own —
/// which is also the middle field of a log file's own name.
const LOG_FILE_SERVICE_SEGMENT: &str = "PipesLogs";

/// What a log file's name ends with: the newline-delimited records, gzipped.
const LOG_FILE_SUFFIX: &str = ".log.gz";

/// How many characters the field that tells two files of one minute apart carries.
const UNIQUE_FIELD_CHARS: usize = 16;

/// The Amazon S3 bucket a pipe's execution-log records are delivered into, as its
/// `S3LogDestination` names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Bucket {
    /// `BucketName`: the bucket the objects are written into.
    name: String,
    /// `Prefix`, with its own separators trimmed, so a value written with or without them
    /// names one prefix. `None` for a destination that names none, whose objects begin at
    /// the bucket's root.
    prefix: Option<String>,
}

impl Bucket {
    /// The bucket the delivery addresses.
    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// The key one delivered object takes: [`object_prefix`], then the DAY the records belong
    /// to, then the file's own name —
    /// `<account-id>_PipesLogs_<region>_<pipe-name>_<YYYYMMDDTHHmmZ>_<unique>.log.gz`.
    ///
    /// `at` is the instant the records were produced at, read as UTC calendar fields through
    /// the maintained calendar crate rather than by slicing a rendered stamp; `unique` is what
    /// tells two files of the same minute apart ([`unique_field`]).
    pub(super) fn key_for(
        &self,
        account_id: &str,
        region: &str,
        pipe_name: &str,
        at: SystemTime,
        unique: &str,
    ) -> String {
        let at = ::chrono::DateTime::<::chrono::Utc>::from(at);
        let day = at.format("%Y/%m/%d");
        let minute = at.format("%Y%m%dT%H%MZ");
        let prefix = object_prefix(self.prefix.as_deref(), account_id, region, pipe_name);
        format!(
            "{prefix}{day}/\
             {account_id}_{LOG_FILE_SERVICE_SEGMENT}_{region}_{pipe_name}_{minute}_{unique}\
             {LOG_FILE_SUFFIX}"
        )
    }
}

/// The Amazon S3 destination `configuration` names, or `None` when it names none.
///
/// A destination whose `BucketName` is absent or empty addresses no bucket, so a pipe
/// carrying one delivers nothing there rather than writing to a bucket it did not name.
pub(super) fn destination(configuration: &PipeLogConfiguration) -> Option<Bucket> {
    let destination = configuration.s3_log_destination.as_ref()?;
    let name = destination
        .bucket_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())?;
    Some(Bucket {
        name: name.to_string(),
        prefix: destination
            .prefix
            .as_deref()
            .map(|prefix| prefix.trim_matches('/'))
            .filter(|prefix| !prefix.is_empty())
            .map(ToString::to_string),
    })
}

/// The prefix EVERY execution-log object of one pipe is delivered under:
/// `<prefix>/AWSLogs/<account-id>/PipesLogs/<region>/<pipe-name>/`, with a trailing separator.
///
/// The destination's own `Prefix` goes ahead of the whole layout, and the account, Region and
/// pipe name are the pipe's. It is the one place this layout is written, for both readers of
/// it: the delivery that writes the keys ([`Bucket::key_for`]) and the suite that asserts what
/// a destination bucket holds.
pub(super) fn object_prefix(
    prefix: Option<&str>,
    account_id: &str,
    region: &str,
    pipe_name: &str,
) -> String {
    let prefix = prefix
        .map(|prefix| prefix.trim_matches('/'))
        .filter(|prefix| !prefix.is_empty())
        .map(|prefix| format!("{prefix}/"))
        .unwrap_or_default();
    format!(
        "{prefix}{LOG_FILE_ROOT_SEGMENT}/{account_id}/{LOG_FILE_SERVICE_SEGMENT}/{region}/\
         {pipe_name}/"
    )
}

/// The field one object's name ends with: [`UNIQUE_FIELD_CHARS`] characters drawn fresh, so
/// two deliveries made in the same minute for the same pipe are two objects rather than one
/// overwriting the other.
///
/// Drawn from the same generator this service's execution ids come from, never derived from
/// the request or from the records: the field identifies the OBJECT and says nothing about
/// what it carries.
pub(super) fn unique_field() -> String {
    ::uuid::Uuid::new_v4()
        .simple()
        .to_string()
        .chars()
        .take(UNIQUE_FIELD_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::S3LogDestination;

    /// An instant with a known UTC calendar rendering: 2026-12-21T02:55:26Z.
    fn at() -> SystemTime {
        ::chrono::DateTime::parse_from_rfc3339("2026-12-21T02:55:26Z")
            .expect("the fixture instant is a well-formed timestamp")
            .into()
    }

    /// A stored configuration naming the bucket `name` and the prefix `prefix`.
    fn configured(name: Option<&str>, prefix: Option<&str>) -> PipeLogConfiguration {
        PipeLogConfiguration {
            s3_log_destination: Some(S3LogDestination {
                bucket_name: name.map(ToString::to_string),
                prefix: prefix.map(ToString::to_string),
                ..S3LogDestination::default()
            }),
            ..PipeLogConfiguration::default()
        }
    }

    /// One row of the key-layout table: a destination's prefix and the pipe the records
    /// belong to, and the key the delivery takes.
    struct Keyed {
        case: &'static str,
        /// `S3LogDestination.Prefix`, when the destination names one.
        prefix: Option<&'static str>,
        account: &'static str,
        region: &'static str,
        pipe: &'static str,
        expected: &'static str,
    }

    /// RULE: the key of a delivered execution-log object is the destination's own prefix, then
    /// `AWSLogs/<account-id>/PipesLogs/<region>/<pipe-name>/`, then the day and the file's
    /// name — and it ends in the suffix a gzipped log file carries.
    ///
    /// The rows differ along what the rule generalises over: whether a prefix was named, how
    /// it was written, and which account, Region and pipe the records belong to.
    #[test]
    fn an_object_key_carries_the_vended_log_layout() {
        let rows = [
            Keyed {
                case: "no prefix at all",
                prefix: None,
                account: "000000000000",
                region: "us-west-2",
                pipe: "orders",
                expected: "AWSLogs/000000000000/PipesLogs/us-west-2/orders/2026/12/21/\
                           000000000000_PipesLogs_us-west-2_orders_20261221T0255Z_\
                           0123456789abcdef.log.gz",
            },
            Keyed {
                case: "a one-segment prefix",
                prefix: Some("pipe-logs"),
                account: "000000000000",
                region: "us-west-2",
                pipe: "orders",
                expected: "pipe-logs/AWSLogs/000000000000/PipesLogs/us-west-2/orders/2026/12/21/\
                           000000000000_PipesLogs_us-west-2_orders_20261221T0255Z_\
                           0123456789abcdef.log.gz",
            },
            Keyed {
                case: "a nested prefix written with separators around it",
                prefix: Some("/logs/pipes/"),
                account: "000000000000",
                region: "us-west-2",
                pipe: "orders",
                expected: "logs/pipes/AWSLogs/000000000000/PipesLogs/us-west-2/orders/2026/12/21/\
                           000000000000_PipesLogs_us-west-2_orders_20261221T0255Z_\
                           0123456789abcdef.log.gz",
            },
            Keyed {
                case: "an empty prefix, which names none",
                prefix: Some(""),
                account: "000000000000",
                region: "us-west-2",
                pipe: "orders",
                expected: "AWSLogs/000000000000/PipesLogs/us-west-2/orders/2026/12/21/\
                           000000000000_PipesLogs_us-west-2_orders_20261221T0255Z_\
                           0123456789abcdef.log.gz",
            },
            Keyed {
                case: "another account, Region and pipe",
                prefix: Some("audit"),
                account: "123456789012",
                region: "eu-west-1",
                pipe: "shipments",
                expected: "audit/AWSLogs/123456789012/PipesLogs/eu-west-1/shipments/2026/12/21/\
                           123456789012_PipesLogs_eu-west-1_shipments_20261221T0255Z_\
                           0123456789abcdef.log.gz",
            },
        ];
        for row in rows {
            let case = row.case;
            let bucket = destination(&configured(Some("pipe-log-bucket"), row.prefix))
                .unwrap_or_else(|| panic!("case {case:?}: the configuration names a bucket"));
            let actual = bucket.key_for(
                row.account,
                row.region,
                row.pipe,
                at(),
                "0123456789abcdef",
            );
            assert_eq!(
                actual, row.expected,
                "case {case:?}: expected {:?}, got {actual:?}",
                row.expected
            );
            assert!(
                actual.ends_with(LOG_FILE_SUFFIX),
                "case {case:?}: expected a key ending {LOG_FILE_SUFFIX}, got {actual:?}"
            );
            assert!(
                actual.starts_with(&object_prefix(
                    row.prefix,
                    row.account,
                    row.region,
                    row.pipe
                )),
                "case {case:?}: expected the key under the pipe's own prefix, got {actual:?}"
            );
        }
    }

    /// RULE: a destination is resolved exactly when it names a bucket to deliver into.
    ///
    /// The rows differ along what the configuration carries in `BucketName`.
    #[test]
    fn a_destination_is_resolved_only_when_it_names_a_bucket() {
        // (case, the configured bucket name, the bucket resolved)
        let rows: [(&str, Option<&str>, Option<&str>); 4] = [
            ("a named bucket", Some("pipe-logs"), Some("pipe-logs")),
            (
                "a name written with spaces around it",
                Some("  pipe-logs  "),
                Some("pipe-logs"),
            ),
            ("an empty name", Some(""), None),
            ("no name at all", None, None),
        ];
        for (case, configured_name, expected) in rows {
            let actual = destination(&configured(configured_name, Some("pipe-logs")));
            assert_eq!(
                actual.as_ref().map(Bucket::name),
                expected,
                "case {case:?}: expected the bucket {expected:?}, got {actual:?}"
            );
        }
        // And a configuration naming no S3 destination at all resolves none.
        let none = destination(&PipeLogConfiguration::default());
        assert!(
            none.is_none(),
            "case \"no S3 destination\": expected no bucket, got {none:?}"
        );
    }

    /// RULE: the field an object's name ends with is drawn fresh, so two deliveries of one
    /// minute are two objects.
    #[test]
    fn unique_fields_are_drawn_fresh() {
        let first = unique_field();
        let second = unique_field();
        assert_eq!(
            (first.len(), second.len()),
            (UNIQUE_FIELD_CHARS, UNIQUE_FIELD_CHARS),
            "case \"two fields\": expected {UNIQUE_FIELD_CHARS} characters each, got {first:?} \
             and {second:?}"
        );
        assert_ne!(
            first, second,
            "case \"two fields\": expected distinct fields, got {first:?} twice"
        );
    }
}
