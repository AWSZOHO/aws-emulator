// SPDX-License-Identifier: CC0-1.0

//! What EVERY S3 log destination of a load balancer gets when a write switches it on, and
//! which destination bucket the delivery cannot write into at all.
//!
//! Two rules, both about the `<name>.s3.{enabled,bucket,prefix}` triples
//! `LoadBalancerAttribute$Key` catalogs — "`access_logs.s3.enabled` - Indicates whether access
//! logs are enabled", "`connection_logs.s3.enabled` - Indicates whether connection logs are
//! enabled", "`health_check_logs.s3.enabled` - Indicates whether health check logs are
//! enabled", each beside its own `.s3.bucket` and `.s3.prefix`
//! (`smithy_query(query="doc",shape="LoadBalancerAttribute",member="Key")`):
//!
//! * **A write that leaves one of those destinations switched on verifies it immediately, by
//!   writing that delivery's own verification object — `ELB<Delivery>TestFile` — under
//!   `<prefix>/AWSLogs/<account-id>/` in the configured bucket, and that object is the only
//!   one the bucket then holds.** The object is a plain-text MARKER and no log record: it
//!   carries the line `Enable <Delivery> for ELB: <load balancer id> at <instant>`, so it
//!   opens with no timestamp and carries none of the space-delimited fields a record is
//!   written in. The delivery the file names, the load balancer it names and the prefix it
//!   lands under are the write's own; the file name's shape, the line's fixed text and the
//!   `AWSLogs/<account-id>/` layout are fixed.
//! * **A destination bucket whose DEFAULT ENCRYPTION encrypts what lands in it under a
//!   customer managed AWS KMS key cannot receive the delivery, so the write is refused 400
//!   `InvalidConfigurationRequest`, the switch stays at its documented default (`false`) and
//!   nothing is written into the bucket.** Encryption with Amazon S3 managed keys (`AES256`),
//!   and with an AWS managed key, leave the destination writable.
//!
//! The rows differ along what the rules generalise over: the destination FAMILY, the form of
//! the prefix (one segment, none at all, a nested one), and — for the encryption rule — the
//! `ServerSideEncryption` algorithm the bucket's rule names, whether it names a key at all,
//! and whether the key it names is the caller's or Amazon Web Services'.
//!
//! The bucket, its policy and its encryption are Amazon S3's, so all three are made through
//! Amazon S3's own API with that service mounted beside this one on one engine, and every
//! object is read back where a client reads it: out of the bucket.

use std::sync::Arc;

use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::access_log_destination::grant_log_delivery;
use crate::load_balancer_attributes::{
    create_load_balancer, described_attributes, write_attributes, INVALID_CONFIGURATION,
};
use crate::provisioning_loop::{account, REGION};
use crate::target_group_attributes_and_modification::unescaped;

/// The segment the delivery itself writes into every key under a caller's prefix.
const DELIVERED_LOGS_SEGMENT: &str = "AWSLogs";

/// How many space-delimited fields one access-log RECORD carries, which the marker that
/// verifies a destination carries fewer than — the documented record is pinned field by field
/// in `src/service/access_logs.rs`, and `all/alb_lambda_target_access_log.rs` reads one back
/// out of a bucket.
const RECORD_FIELDS: usize = 20;

/// The value a `<name>.s3.enabled` switch carries when the destination is on, and the value
/// its documentation gives it until a write ("The value is true or false. The default is
/// false").
const SWITCHED_ON: &str = "true";
const SWITCHED_OFF: &str = "false";

/// A key of this account the caller manages, as a bucket's default encryption names one.
const CUSTOMER_MANAGED_KEY: &str =
    "arn:aws:kms:us-west-2:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";

/// The alias the AWS managed key for Amazon S3 is named by.
const AWS_MANAGED_KEY_ALIAS: &str = "alias/aws/s3";

/// This service and Amazon S3 over ONE shared engine, as `core/router/src/lib.rs` mounts
/// them: the bucket a load balancer's attributes name is the bucket this suite makes.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// The Amazon S3 client this suite sets the bucket up and reads the delivered object with,
/// built by the one shared constructor so it reaches the store the handler reaches.
fn s3(router: &MultiServiceRouter) -> aws_sdk_s3::Client {
    service_common::s3_client::s3_client(&EmbeddedEmulator::from_router(router.clone()), REGION)
}

/// Make the log bucket and write the grant that admits the delivery into it, through the
/// crate's one spelling of that policy.
async fn log_bucket(router: &MultiServiceRouter, case: &str, bucket: &str) {
    s3(router)
        .create_bucket()
        .bucket(bucket)
        .create_bucket_configuration(
            aws_sdk_s3::types::CreateBucketConfiguration::builder()
                .location_constraint(aws_sdk_s3::types::BucketLocationConstraint::from(REGION))
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: setup creating {bucket} must succeed, got {error:?}")
        });
    grant_log_delivery(router, bucket).await;
}

/// Every key the bucket holds, sorted.
async fn keys(router: &MultiServiceRouter, case: &str, bucket: &str) -> Vec<String> {
    let listed = s3(router)
        .list_objects_v2()
        .bucket(bucket)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: listing {bucket} must succeed, got {error:?}")
        });
    let mut held: Vec<String> = listed
        .contents()
        .iter()
        .map(|object| object.key().unwrap_or_default().to_string())
        .collect();
    held.sort();
    held
}

/// The bytes of one object, read where a client reads them.
async fn body(router: &MultiServiceRouter, case: &str, bucket: &str, key: &str) -> Vec<u8> {
    let fetched = s3(router)
        .get_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: fetching {key} must succeed, got {error:?}")
        });
    fetched
        .body
        .collect()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: reading {key} must succeed, got {error:?}"))
        .into_bytes()
        .to_vec()
}

/// The key a destination under `prefix` is verified by: the caller's prefix, the segments the
/// delivery writes, this account, and the verification file of that delivery.
fn verification_key(prefix: &str, file: &str) -> String {
    let opening = if prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix}/")
    };
    format!(
        "{opening}{DELIVERED_LOGS_SEGMENT}/{}/{file}",
        account()
    )
}

/// One row of the verification table: the destination family, the prefix it is configured
/// under, the verification file its delivery writes and the delivery its line names.
struct VerificationRow {
    case: &'static str,
    bucket: &'static str,
    family: &'static str,
    prefix: &'static str,
    file: &'static str,
    delivery: &'static str,
}

/// RULE: switching ANY of a load balancer's S3 log destinations on verifies it with that
/// delivery's own marker object, under the prefix the attributes configured.
#[tokio::test]
async fn enabling_any_log_destination_writes_that_deliverys_verification_object() {
    let router = emulator();
    // One row per destination family the attribute catalog carries, and the prefix forms the
    // key generalises over: a single segment, none at all, a nested one.
    let rows: &[VerificationRow] = &[
        VerificationRow {
            case: "the access-log delivery under a single-segment prefix",
            bucket: "elbv2-verify-access",
            family: "access_logs",
            prefix: "edge",
            file: "ELBAccessLogTestFile",
            delivery: "AccessLog",
        },
        VerificationRow {
            case: "the connection-log delivery under a single-segment prefix",
            bucket: "elbv2-verify-connection",
            family: "connection_logs",
            prefix: "conn",
            file: "ELBConnectionLogTestFile",
            delivery: "ConnectionLog",
        },
        VerificationRow {
            case: "the connection-log delivery with no prefix at all",
            bucket: "elbv2-verify-connection-root",
            family: "connection_logs",
            prefix: "",
            file: "ELBConnectionLogTestFile",
            delivery: "ConnectionLog",
        },
        VerificationRow {
            case: "the health-check-log delivery under a nested prefix",
            bucket: "elbv2-verify-health-check",
            family: "health_check_logs",
            prefix: "health/inner",
            file: "ELBHealthCheckLogTestFile",
            delivery: "HealthCheckLog",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let VerificationRow {
            case,
            bucket,
            family,
            prefix,
            file,
            delivery,
        } = row;
        log_bucket(&router, case, bucket).await;
        let arn = create_load_balancer(&router, &format!("verify-{index}"), &[]).await;
        let enabled_key = format!("{family}.s3.enabled");
        let bucket_key = format!("{family}.s3.bucket");
        let prefix_key = format!("{family}.s3.prefix");
        let reply = write_attributes(
            &router,
            &arn,
            &[
                (enabled_key.as_str(), SWITCHED_ON),
                (bucket_key.as_str(), bucket),
                (prefix_key.as_str(), prefix),
            ],
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected the write to be accepted, got {}",
            reply.body
        );
        let expected = verification_key(prefix, file);
        let held = keys(&router, case, bucket).await;
        assert_eq!(
            held,
            vec![expected.clone()],
            "case {case:?}: expected {bucket} to hold only {expected:?}, got {held:?}"
        );
        let bytes = body(&router, case, bucket, &expected).await;
        let text = String::from_utf8(bytes.clone()).unwrap_or_else(|error| {
            panic!("case {case:?}: the verification object is text, got {error:?}")
        });
        // The line's fixed text with this write's own delivery and load balancer in it; the
        // instant it ends with is the one the file was written at, so it is read as an
        // instant rather than compared to a value.
        let lead = format!(
            "Enable {delivery} for ELB: {} at ",
            arn.split_once("loadbalancer/").map_or("", |(_, id)| id)
        );
        let instant = text.strip_prefix(&lead).unwrap_or_else(|| {
            panic!("case {case:?}: expected the marker to open {lead:?}, got {text:?}")
        });
        assert!(
            chrono::DateTime::parse_from_rfc3339(instant.trim()).is_ok(),
            "case {case:?}: expected an ISO 8601 instant after {lead:?}, got {instant:?}"
        );
        let fields: Vec<&str> = text.trim().split(' ').collect();
        assert!(
            chrono::DateTime::parse_from_rfc3339(fields[0]).is_err()
                && fields.len() < RECORD_FIELDS,
            "case {case:?}: the verification object at {expected} is a marker and no log \
             record, got {text:?}"
        );
    }
}

/// What a row's bucket is encrypted with: the `ServerSideEncryption` algorithm its default
/// encryption rule names, and the key that rule names beside it.
#[derive(Debug, Clone, Copy)]
enum Encryption {
    /// Nothing was configured at all, which is the SSE-S3 default every bucket starts on.
    Unconfigured,
    /// One default encryption rule under `algorithm`, naming `key` where it names one.
    Rule {
        algorithm: &'static str,
        key: Option<&'static str>,
    },
}

/// Put `encryption` on `bucket` as its default encryption configuration.
async fn encrypt(router: &MultiServiceRouter, case: &str, bucket: &str, encryption: Encryption) {
    let Encryption::Rule { algorithm, key } = encryption else {
        return;
    };
    let mut by_default = aws_sdk_s3::types::ServerSideEncryptionByDefault::builder()
        .sse_algorithm(aws_sdk_s3::types::ServerSideEncryption::from(algorithm));
    if let Some(key) = key {
        by_default = by_default.kms_master_key_id(key);
    }
    let configuration = aws_sdk_s3::types::ServerSideEncryptionConfiguration::builder()
        .rules(
            aws_sdk_s3::types::ServerSideEncryptionRule::builder()
                .apply_server_side_encryption_by_default(by_default.build().unwrap_or_else(
                    |error| panic!("case {case:?}: the rule must build, got {error:?}"),
                ))
                .build(),
        )
        .build()
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the configuration must build, got {error:?}")
        });
    s3(router)
        .put_bucket_encryption()
        .bucket(bucket)
        .server_side_encryption_configuration(configuration)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: encrypting {bucket} must succeed, got {error:?}")
        });
}

/// One row of the encryption table: what the destination bucket is encrypted with, which
/// destination family is switched on against it, and whether the write is refused.
struct EncryptionRow {
    case: &'static str,
    bucket: &'static str,
    family: &'static str,
    encryption: Encryption,
    refused: bool,
}

/// Why a destination the delivery's own write cannot land in is refused, as the service words
/// it: the bucket the attributes named is what the caller has to go and fix.
fn ungranted(bucket: &str) -> String {
    format!("Access Denied for bucket: {bucket}. Please check S3bucket permission")
}

/// RULE: a destination bucket encrypted under a customer managed AWS KMS key cannot receive
/// the delivery, so the write is refused and the switch stays off; SSE-S3 and an AWS managed
/// key leave it writable.
#[tokio::test]
async fn a_destination_bucket_under_a_customer_managed_key_cannot_receive_the_delivery() {
    let router = emulator();
    // The rows span the `ServerSideEncryption` algorithms a default encryption rule names
    // (`AES256`, `aws:kms`, `aws:kms:dsse` — the object store's own
    // `smithy_query(query="shape",shape="ServerSideEncryption")`), whether the rule names a
    // key, whose key it is, and the destination family the write switches on.
    let rows: &[EncryptionRow] = &[
        EncryptionRow {
            case: "a bucket nothing configured encryption on",
            bucket: "elbv2-encryption-unconfigured",
            family: "connection_logs",
            encryption: Encryption::Unconfigured,
            refused: false,
        },
        EncryptionRow {
            case: "a bucket encrypted with Amazon S3 managed keys",
            bucket: "elbv2-encryption-sse-s3",
            family: "connection_logs",
            encryption: Encryption::Rule {
                algorithm: "AES256",
                key: None,
            },
            refused: false,
        },
        EncryptionRow {
            case: "a bucket encrypted under a customer managed KMS key",
            bucket: "elbv2-encryption-customer-key",
            family: "connection_logs",
            encryption: Encryption::Rule {
                algorithm: "aws:kms",
                key: Some(CUSTOMER_MANAGED_KEY),
            },
            refused: true,
        },
        EncryptionRow {
            case: "a bucket dual-layer encrypted under a customer managed KMS key",
            bucket: "elbv2-encryption-customer-key-dsse",
            family: "connection_logs",
            encryption: Encryption::Rule {
                algorithm: "aws:kms:dsse",
                key: Some(CUSTOMER_MANAGED_KEY),
            },
            refused: true,
        },
        EncryptionRow {
            case: "the HEALTH CHECK log destination, judged the same way",
            bucket: "elbv2-encryption-health-check",
            family: "health_check_logs",
            encryption: Encryption::Rule {
                algorithm: "aws:kms",
                key: Some(CUSTOMER_MANAGED_KEY),
            },
            refused: true,
        },
        EncryptionRow {
            case: "the ACCESS log destination, judged the same way",
            bucket: "elbv2-encryption-access",
            family: "access_logs",
            encryption: Encryption::Rule {
                algorithm: "aws:kms",
                key: Some(CUSTOMER_MANAGED_KEY),
            },
            refused: true,
        },
        EncryptionRow {
            case: "a bucket encrypted under the AWS managed key for Amazon S3",
            bucket: "elbv2-encryption-aws-managed",
            family: "connection_logs",
            encryption: Encryption::Rule {
                algorithm: "aws:kms",
                key: Some(AWS_MANAGED_KEY_ALIAS),
            },
            refused: false,
        },
        EncryptionRow {
            case: "a KMS rule naming no key at all, which is that same AWS managed key",
            bucket: "elbv2-encryption-unnamed-key",
            family: "connection_logs",
            encryption: Encryption::Rule {
                algorithm: "aws:kms",
                key: None,
            },
            refused: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let EncryptionRow {
            case,
            bucket,
            family,
            encryption,
            refused,
        } = row;
        log_bucket(&router, case, bucket).await;
        encrypt(&router, case, bucket, *encryption).await;
        let arn = create_load_balancer(&router, &format!("encryption-{index}"), &[]).await;
        let enabled_key = format!("{family}.s3.enabled");
        let bucket_key = format!("{family}.s3.bucket");
        let reply = write_attributes(
            &router,
            &arn,
            &[
                (enabled_key.as_str(), SWITCHED_ON),
                (bucket_key.as_str(), bucket),
            ],
        )
        .await;
        let stored = described_attributes(&router, &arn).await;
        let held = keys(&router, case, bucket).await;
        if *refused {
            let stated = unescaped(&reply.text("Message").unwrap_or_default());
            assert_eq!(
                (reply.status, reply.error_code(), stated),
                (
                    400,
                    INVALID_CONFIGURATION.to_string(),
                    ungranted(bucket)
                ),
                "case {case:?}: expected 400 {INVALID_CONFIGURATION} {:?}, got {}",
                ungranted(bucket),
                reply.body
            );
            assert_eq!(
                stored.get(&enabled_key).map(String::as_str),
                Some(SWITCHED_OFF),
                "case {case:?}: a refused write leaves {enabled_key} off, got {:?}",
                stored.get(&enabled_key)
            );
            assert!(
                held.is_empty(),
                "case {case:?}: a refused destination is verified by nothing, got {held:?}"
            );
        } else {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: a destination the delivery can write into must be accepted, \
                 got {}",
                reply.body
            );
            assert_eq!(
                stored.get(&enabled_key).map(String::as_str),
                Some(SWITCHED_ON),
                "case {case:?}: {enabled_key} must read back on, got {:?}",
                stored.get(&enabled_key)
            );
            assert_eq!(
                held.len(),
                1,
                "case {case:?}: an accepted destination is verified by one object, got {held:?}"
            );
        }
    }
}
