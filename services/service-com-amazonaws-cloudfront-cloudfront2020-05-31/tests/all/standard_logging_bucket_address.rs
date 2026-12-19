// SPDX-License-Identifier: CC0-1.0

//! WHICH VALUE names the log bucket: the ADDRESS forms `LoggingConfig$Bucket` can carry, end
//! to end over HTTP with Amazon S3 mounted beside CloudFront.
//!
//! The rule under test: a member that names an Amazon S3 bucket by its address names that
//! bucket at EITHER of the two addresses a bucket of this emulator is published at — the host
//! form Amazon S3's own zone gives a bucket (`amzn-s3-demo-bucket.s3.amazonaws.com`, the
//! example `LoggingConfig$Bucket` itself prints) and the path-style address a service of this
//! emulator publishes for a bucket it holds, which is the value a client that read an address
//! out of this emulator (a CloudFormation stack's `DomainName`, an announced bucket URL)
//! passes back in. So the two halves of standard logging follow the bucket the
//! value names, whichever form it is written in: a configuration logging to a bucket whose
//! ACLs are DISABLED is refused, and one accepted against a bucket whose ACLs are ENABLED
//! leaves the log-delivery account holding `FULL_CONTROL` on that bucket. A value that
//! addresses no bucket of this emulator names none, so it is neither refused nor granted on.
//!
//! The rows differ along what the rule generalises over: WHICH form the address is written in
//! (Amazon S3's global host, its regional host, a loopback address with the bucket as the
//! first segment of the path beneath it, the loopback NAME, and the host an emulator served on
//! no port at all reports for itself), whether the bucket's name carries dots, whether the
//! bucket's ACLs are enabled, and whether the value addresses a bucket of this emulator at
//! all.
//!
//! Where this emulator's own forms come from: the authority a service publishes for a plane it
//! serves (`service_common::data_plane_addressing`'s `announced_bound_emulator_authority` — the
//! loopback interface by any of its spellings, the address an operator bound, and the reserved
//! host an emulator served on no port reports) with the bucket as the first segment of the path
//! beneath it, which is what an `AWS::S3::Bucket`'s `DomainName` resolves to and what the
//! object store announces for a bucket it holds.
//!
//! [`crate::standard_logging_bucket`] owns the harness (CloudFront and the object store over
//! one engine, the bucket reads, and the sentence a refused configuration carries); this suite
//! reuses it rather than standing up a second emulator.

use aws_sdk_s3::types::ObjectOwnership;

use crate::distribution_lifecycle::{call, Answer, API_VERSION};
use crate::standard_logging_bucket::{acl_access_not_enabled, Emulator, OTHER_REGION};

/// How one row writes the bucket's address into `LoggingConfig$Bucket`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Address {
    /// Amazon S3's GLOBAL host form, `<bucket>.s3.amazonaws.com`.
    AwsGlobalHost,
    /// Amazon S3's REGIONAL host form, `<bucket>.s3.<Region>.amazonaws.com`.
    AwsRegionalHost,
    /// This emulator's endpoint as a LOOPBACK address, with the bucket as the first segment
    /// of the path beneath it.
    LoopbackAuthority,
    /// The same, written with the loopback NAME rather than its address.
    LoopbackName,
    /// The host an emulator served on no port at all reports for itself, with the bucket
    /// beneath it.
    UnservedHost,
    /// A path under a host that is neither Amazon S3's nor this emulator's, which addresses no
    /// bucket here.
    ForeignHost,
}

/// One row: a log bucket, the Object Ownership setting it carries, and the form its address is
/// written in.
#[derive(Debug, Clone)]
struct Row {
    case: &'static str,
    bucket: &'static str,
    /// Whether the bucket's ACLs are enabled, which is what decides refusal from grant.
    acls_enabled: bool,
    address: Address,
}

impl Row {
    /// The `x-amz-object-ownership` the bucket is created with: the setting that DISABLES a
    /// bucket's ACLs, or one that leaves them enabled (`ObjectOwnership`'s own value list,
    /// `smithy_query(query="shape",shape="ObjectOwnership")`).
    fn object_ownership(&self) -> ObjectOwnership {
        if self.acls_enabled {
            ObjectOwnership::BucketOwnerPreferred
        } else {
            ObjectOwnership::BucketOwnerEnforced
        }
    }

    /// Whether the address this row writes names a bucket of this emulator at all.
    fn names_the_bucket(&self) -> bool {
        self.address != Address::ForeignHost
    }

    /// The value this row writes into `LoggingConfig$Bucket`.
    fn logging_bucket(&self) -> String {
        match self.address {
            Address::AwsGlobalHost => format!("{}.s3.amazonaws.com", self.bucket),
            Address::AwsRegionalHost => {
                format!("{}.s3.{OTHER_REGION}.amazonaws.com", self.bucket)
            }
            Address::LoopbackAuthority => format!("127.0.0.1:9297/{}", self.bucket),
            Address::LoopbackName => format!("localhost:9297/{}", self.bucket),
            Address::UnservedHost => format!("emulator.invalid/{}", self.bucket),
            Address::ForeignHost => format!("origin.example.com/{}", self.bucket),
        }
    }
}

/// The rows: each address form against a bucket whose ACLs are enabled, the two emulator forms
/// against one whose ACLs are disabled, and a value that addresses no bucket here.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "Amazon S3's global host, ACLs enabled",
            bucket: "cf-address-global",
            acls_enabled: true,
            address: Address::AwsGlobalHost,
        },
        Row {
            case: "Amazon S3's regional host, a dotted bucket name, ACLs enabled",
            bucket: "cf.address.regional",
            acls_enabled: true,
            address: Address::AwsRegionalHost,
        },
        Row {
            case: "a loopback address with the bucket beneath it, ACLs enabled",
            bucket: "cf-address-loopback",
            acls_enabled: true,
            address: Address::LoopbackAuthority,
        },
        Row {
            case: "a loopback address, a dotted bucket name, ACLs enabled",
            bucket: "cf.address.loopback",
            acls_enabled: true,
            address: Address::LoopbackAuthority,
        },
        Row {
            case: "the loopback name with the bucket beneath it, ACLs enabled",
            bucket: "cf-address-loopback-name",
            acls_enabled: true,
            address: Address::LoopbackName,
        },
        Row {
            case: "the host of an emulator served on no port, ACLs enabled",
            bucket: "cf-address-unserved",
            acls_enabled: true,
            address: Address::UnservedHost,
        },
        Row {
            case: "the host of an emulator served on no port, ACLs disabled",
            bucket: "cf-address-unserved-enforced",
            acls_enabled: false,
            address: Address::UnservedHost,
        },
        Row {
            case: "a loopback address with the bucket beneath it, ACLs disabled",
            bucket: "cf-address-loopback-enforced",
            acls_enabled: false,
            address: Address::LoopbackAuthority,
        },
        Row {
            case: "a path under a host of nobody's, which names no bucket",
            bucket: "cf-address-foreign",
            acls_enabled: true,
            address: Address::ForeignHost,
        },
    ]
}

/// Create the row's bucket through Amazon S3's own API, with the Object Ownership setting the
/// row asks for.
async fn created_bucket(emulator: &Emulator, row: &Row) {
    emulator
        .s3()
        .create_bucket()
        .bucket(row.bucket)
        .object_ownership(row.object_ownership())
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "case {:?}: creating {} must succeed, got {error:?}",
                row.case, row.bucket
            )
        });
}

/// A `DistributionConfig` enabling standard logging to `bucket`, with one origin and one
/// default cache behaviour.
fn config(reference: &str, bucket: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items><Origin><Id>primary</Id>\
         <DomainName>origin.example.com</DomainName>\
         <CustomOriginConfig><HTTPPort>80</HTTPPort><HTTPSPort>443</HTTPSPort>\
         <OriginProtocolPolicy>https-only</OriginProtocolPolicy></CustomOriginConfig>\
         </Origin></Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <ForwardedValues><QueryString>false</QueryString>\
         <Cookies><Forward>none</Forward></Cookies></ForwardedValues>\
         <MinTTL>0</MinTTL></DefaultCacheBehavior>\
         <Comment>standard logging by address</Comment>\
         <Logging><Enabled>true</Enabled><IncludeCookies>false</IncludeCookies>\
         <Bucket>{bucket}</Bucket><Prefix></Prefix></Logging>\
         <PriceClass>PriceClass_All</PriceClass><Enabled>true</Enabled></DistributionConfig>"
    )
}

/// `CreateDistribution` with `document`.
async fn create(emulator: &Emulator, document: &str) -> Answer {
    call(
        &emulator.router,
        "POST",
        &format!("/{API_VERSION}/distribution"),
        Some(document),
        None,
    )
    .await
}

/// RULE: the bucket a logging configuration names is read at either published address form, so
/// a create logging to a bucket with ACLs enabled leaves the log-delivery grant on it however
/// the address was written, one logging to a bucket with ACLs disabled is refused naming the
/// value the request specified, and a value that addresses no bucket here is neither.
#[tokio::test]
async fn a_log_bucket_is_named_at_either_of_its_published_addresses() {
    let emulator = Emulator::new();
    for row in rows() {
        let case = row.case;
        created_bucket(&emulator, &row).await;
        let named = row.logging_bucket();
        let before = emulator.acl_grants(row.bucket).await;

        let answered = create(
            &emulator,
            &config(&format!("logging-address-{}", row.bucket), &named),
        )
        .await;

        if row.names_the_bucket() && !row.acls_enabled {
            assert_eq!(
                answered.status, 400,
                "case {case:?}: expected the create naming {named:?} to be refused 400, got {} \
                 and {}",
                answered.status, answered.raw
            );
            assert_eq!(
                answered.error_code(),
                "InvalidArgument",
                "case {case:?}: expected InvalidArgument, got {:?} in {}",
                answered.error_code(),
                answered.raw
            );
            let message = answered.root().find_text("Message").unwrap_or_default();
            assert_eq!(
                message,
                acl_access_not_enabled(&named),
                "case {case:?}: expected the refusal to name the value specified, got \
                 {message:?}"
            );
            let after = emulator.acl_grants(row.bucket).await;
            assert_eq!(
                after, before,
                "case {case:?}: expected a refused create to leave the ACL alone, got {after:?}"
            );
            continue;
        }

        assert_eq!(
            answered.status, 201,
            "case {case:?}: expected the create naming {named:?} to be accepted 201, got {} \
             and {}",
            answered.status, answered.raw
        );
        let granted = emulator.log_delivery_grants(row.bucket).await;
        let expected = usize::from(row.names_the_bucket());
        assert_eq!(
            granted, expected,
            "case {case:?}: expected the log-delivery account to hold FULL_CONTROL {expected} \
             time(s) on {} after a create naming {named:?}, got {granted} in {:?}",
            row.bucket,
            emulator.acl_grants(row.bucket).await
        );
        let after = emulator.acl_grants(row.bucket).await;
        for grant in &before {
            assert!(
                after.contains(grant),
                "case {case:?}: expected the grant {grant:?} to be kept, got {after:?}"
            );
        }
    }
}
