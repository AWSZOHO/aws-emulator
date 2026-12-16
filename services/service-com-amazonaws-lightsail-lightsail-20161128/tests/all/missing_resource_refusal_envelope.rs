// SPDX-License-Identifier: CC0-1.0

//! WHAT a Lightsail refusal SAYS when the request named a resource the account
//! does not hold, across every operation family whose wording is its own, driven
//! over the wire through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed.
//!
//! The rule under test: the exception SHAPE a refusal is answered in, the
//! discriminator its body's `code` carries and the sentence its `message` states
//! are the ones the service answers for THAT operation — a client branches on the
//! code and matches or surfaces the sentence, so neither is free-form, and the
//! variable parts of a sentence are taken from the request and nothing else. This
//! suite states each family's envelope in ONE table, so a change to one family
//! cannot quietly change another:
//!
//! * the BUCKET surface — every operation that resolves an identifier a bucket
//!   request carries, reporting and mutating alike — answers `NotFoundException`
//!   with the modelled exception's own name in `code` and a sentence that states
//!   only that the identifier resolves to nothing, naming no resource type;
//! * the container-service READER answers the same envelope with a sentence that
//!   is entirely fixed text, while the operations that report a service's OWN
//!   records (its deployments, its metric series) answer the modelled
//!   `InvalidInputException` with the sentence that quotes the identifier;
//! * the setup-history read answers `InvalidInputException` with the exception's
//!   own name in `code` and the service's fixed not-found sentence;
//! * the TAG operations, handed a `resourceName` that stands for every type the
//!   service tags, answer the `DoesNotExist` envelope with the identifier followed
//!   by fixed text;
//! * the load-balancer certificate operations report the missing ASSOCIATION
//!   between the two names the request carried rather than the existence of the
//!   certificate.
//!
//! So each case is a TABLE: one row per operation, crossed with identifiers that
//! differ in length (each modelled pattern's shortest form included), case,
//! digits and separators — and, where the refusal is about something the service
//! resolves INSIDE a resource it did find (an access key of a bucket, a
//! certificate of a load balancer), against a fixture the account really holds, so
//! the refusal is about the identifier and not about an empty store. Refusals are
//! asserted to change nothing a later caller sees.
//!
//! The HTTP harness is the one `instance_lifecycle.rs` already has; each sentence
//! shared with another suite is taken from the one statement of it there
//! (`bucket_refusal_wording.rs`, `container_service_lifecycle.rs`,
//! `missing_resource_refusal_class.rs`, `gui_session_start.rs`,
//! `load_balancer_tls_certificate_delete.rs`).

use serde_json::{json, Value};

use crate::bucket_refusal_wording::requested_resource_not_found;
use crate::container_service_lifecycle::SPECIFIED_RESOURCE_DOES_NOT_EXIST;
use crate::gui_session_start::REQUESTED_RESOURCE_NOT_FOUND;
use crate::instance_lifecycle::{error_code, Emulator};
use crate::missing_resource_refusal_class::missing_service_message as resource_with_name_does_not_exist;

/// The wire error (awsJson `__type`) of a refusal answered in the modelled
/// `NotFoundException`.
const NOT_FOUND: &str = "NotFoundException";

/// The wire error of a refusal answered in the modelled `InvalidInputException`.
const INVALID_INPUT: &str = "InvalidInputException";

/// The body `code` a refusal carries when the discriminator is the
/// missing-resource sub-classification.
const DOES_NOT_EXIST_CODE: &str = "DoesNotExist";

/// A published bucket plan, so a bucket call in these cases is refused for naming
/// a bucket and not for naming a plan (`GetBucketBundles`).
const BUNDLE_ID: &str = "small_1_0";

/// The blueprint, bundle and zone the held instance of the fixtures is created
/// from (`src/state.rs`, `BLUEPRINT_SPECS` / `BUNDLE_SPECS`).
const BLUEPRINT_ID: &str = "amazon_linux_2023";
const BUNDLE: &str = "nano_3_0";
const ZONE: &str = "us-east-1a";

/// The port a load-balancer fixture forwards to, from the modelled
/// `LoadBalancer$publicPorts` documentation ("For HTTP, use port 80").
const HTTP_PORT: i64 = 80;

/// Identifiers the modelled `ResourceName` pattern `^\w[\w\-]*\w$` admits and
/// nothing is created under, differing along what the rule generalises over: the
/// length (its shortest form included), the case, the digits and the separators.
const MISSING_NAMES: &[&str] = &[
    "ab",
    "never-created",
    "Ghost_7",
    "a-name-with-many-hyphen-separated-words-and-digits-0123456789",
];

/// The same for the modelled `BucketName` (`length 3..54`, pattern
/// `^[a-z0-9][a-z0-9-]{1,52}[a-z0-9]$`), which admits neither upper case nor
/// underscores: the modelled minimum length, a hyphenated name, one carrying
/// digits and the modelled maximum length.
fn missing_buckets() -> Vec<String> {
    vec![
        "ab0".to_string(),
        "never-created-bucket".to_string(),
        "b2-9f2c242d-probe".to_string(),
        format!("a{}z", "b".repeat(52)),
    ]
}

/// The same for the modelled `ContainerServiceName`, pattern
/// `^[a-z0-9]{1,2}|[a-z0-9][a-z0-9-]+[a-z0-9]$`.
const MISSING_SERVICES: &[&str] = &["cs", "never-created-service", "svc-9f2c242d"];

/// How the TAG operations word it: the identifier the request carried, then the
/// service's fixed text.
///
/// SOURCE: the recorded refusals of a `TagResource` and an `UntagResource` naming
/// a resource the account does not hold. The one variable part is the request's
/// own `resourceName`, which comes FIRST here — those operations are handed a name
/// without the kind of resource it addresses, so the sentence can state only the
/// name it was handed.
fn was_not_found(name: &str) -> String {
    format!("{name} was not found.")
}

/// One operation, the refusal it answers for an identifier that resolves to
/// nothing, and the identifiers to try it with.
struct Row {
    case: &'static str,
    operation: &'static str,
    /// The whole request body, given the identifier that resolves to nothing.
    body: fn(&str) -> Value,
    /// The wire error (`__type`) the refusal carries.
    wire: &'static str,
    /// The discriminator its body's `code` carries.
    code: &'static str,
    /// The whole sentence its `message` states, given the same identifier.
    message: fn(&str) -> String,
}

/// The identifiers a row is driven with: each family's own modelled pattern
/// admits a different set.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Names {
    Resource,
    Bucket,
    Service,
}

/// The table: one row per operation whose refusal wording is its own, with the
/// identifier set its modelled member admits.
fn rows() -> Vec<(Row, Names)> {
    vec![
        // The bucket surface: one sentence for every one of its operations.
        (
            Row {
                case: "a bucket read naming no stored bucket",
                operation: "GetBuckets",
                body: |name| json!({"bucketName": name}),
                wire: NOT_FOUND,
                code: NOT_FOUND,
                message: requested_resource_not_found,
            },
            Names::Bucket,
        ),
        (
            Row {
                case: "reading the access keys of no stored bucket",
                operation: "GetBucketAccessKeys",
                body: |name| json!({"bucketName": name}),
                wire: NOT_FOUND,
                code: NOT_FOUND,
                message: requested_resource_not_found,
            },
            Names::Bucket,
        ),
        (
            Row {
                case: "minting an access key for no stored bucket",
                operation: "CreateBucketAccessKey",
                body: |name| json!({"bucketName": name}),
                wire: NOT_FOUND,
                code: NOT_FOUND,
                message: requested_resource_not_found,
            },
            Names::Bucket,
        ),
        (
            Row {
                case: "deleting no stored bucket",
                operation: "DeleteBucket",
                body: |name| json!({"bucketName": name, "forceDelete": true}),
                wire: NOT_FOUND,
                code: NOT_FOUND,
                message: requested_resource_not_found,
            },
            Names::Bucket,
        ),
        (
            Row {
                case: "moving no stored bucket to another plan",
                operation: "UpdateBucketBundle",
                body: |name| json!({"bucketName": name, "bundleId": BUNDLE_ID}),
                wire: NOT_FOUND,
                code: NOT_FOUND,
                message: requested_resource_not_found,
            },
            Names::Bucket,
        ),
        (
            Row {
                case: "changing the configuration of no stored bucket",
                operation: "UpdateBucket",
                body: |name| json!({"bucketName": name, "versioning": "Enabled"}),
                wire: NOT_FOUND,
                code: NOT_FOUND,
                message: requested_resource_not_found,
            },
            Names::Bucket,
        ),
        // The container-service families: the reader states fixed text, the
        // operations reporting a service's own records quote the identifier.
        (
            Row {
                case: "reading no stored container service",
                operation: "GetContainerServices",
                body: |name| json!({"serviceName": name}),
                wire: NOT_FOUND,
                code: DOES_NOT_EXIST_CODE,
                message: |_| SPECIFIED_RESOURCE_DOES_NOT_EXIST.to_string(),
            },
            Names::Service,
        ),
        (
            Row {
                case: "reading the deployments of no stored container service",
                operation: "GetContainerServiceDeployments",
                body: |name| json!({"serviceName": name}),
                wire: INVALID_INPUT,
                code: DOES_NOT_EXIST_CODE,
                message: resource_with_name_does_not_exist,
            },
            Names::Service,
        ),
        // The setup-history read: fixed text, in the input class.
        (
            Row {
                case: "reading the setup history of no stored instance",
                operation: "GetSetupHistory",
                body: |name| json!({"resourceName": name}),
                wire: INVALID_INPUT,
                code: INVALID_INPUT,
                message: |_| REQUESTED_RESOURCE_NOT_FOUND.to_string(),
            },
            Names::Resource,
        ),
        // The tag operations: the identifier, then fixed text.
        (
            Row {
                case: "tagging a name that addresses no resource",
                operation: "TagResource",
                body: |name| json!({"resourceName": name, "tags": [{"key": "env"}]}),
                wire: NOT_FOUND,
                code: DOES_NOT_EXIST_CODE,
                message: was_not_found,
            },
            Names::Resource,
        ),
        (
            Row {
                case: "untagging a name that addresses no resource",
                operation: "UntagResource",
                body: |name| json!({"resourceName": name, "tagKeys": ["env"]}),
                wire: NOT_FOUND,
                code: DOES_NOT_EXIST_CODE,
                message: was_not_found,
            },
            Names::Resource,
        ),
    ]
}

/// Assert `status`/`body` is the refusal `row` states for `name`.
fn assert_refusal(case: &str, row: &Row, name: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400, got {status} {body:?}"
    );
    assert_eq!(
        error_code(body),
        row.wire,
        "case {case}: expected the wire error {}, got {body:?}",
        row.wire
    );
    assert_eq!(
        body["code"].as_str(),
        Some(row.code),
        "case {case}: expected the body code {}, got {body:?}",
        row.code
    );
    let want = (row.message)(name);
    assert_eq!(
        body["message"].as_str(),
        Some(want.as_str()),
        "case {case}: expected the message {want:?}, got {body:?}"
    );
}

/// RULE: every operation answers the missing-resource refusal its own family
/// states — the shape, the `code` and the whole sentence — whatever the
/// identifier looked like and however it came to resolve to nothing.
#[tokio::test]
async fn every_family_answers_its_own_missing_resource_refusal() {
    let emulator = Emulator::new();
    // One resource of each kind the rows address really is held, so every refusal
    // below is about the identifier the request carried rather than about an
    // empty store.
    emulator
        .ok(
            "CreateBucket",
            json!({"bucketName": "held-bucket", "bundleId": BUNDLE_ID}),
        )
        .await;
    emulator
        .ok(
            "CreateContainerService",
            json!({"serviceName": "held-service", "power": "nano", "scale": 1}),
        )
        .await;
    emulator
        .ok(
            "CreateInstances",
            json!({
                "instanceNames": ["held-instance"],
                "availabilityZone": ZONE,
                "blueprintId": BLUEPRINT_ID,
                "bundleId": BUNDLE,
            }),
        )
        .await;

    for (row, names) in rows() {
        let identifiers: Vec<String> = match names {
            Names::Resource => MISSING_NAMES.iter().map(|name| name.to_string()).collect(),
            Names::Bucket => missing_buckets(),
            Names::Service => MISSING_SERVICES.iter().map(|name| name.to_string()).collect(),
        };
        for name in identifiers {
            let case = format!("{} on {name:?}", row.case);
            let (status, body) = emulator.call(row.operation, (row.body)(&name)).await;
            assert_refusal(&case, &row, &name, status, &body);
        }
    }

    // Every refusal changed nothing a later caller sees: each held resource still
    // reads back.
    let bucket = emulator
        .ok("GetBuckets", json!({"bucketName": "held-bucket"}))
        .await;
    assert_eq!(
        bucket["buckets"][0]["name"].as_str(),
        Some("held-bucket"),
        "case after every refusal: expected the held bucket to read back, got {bucket:?}"
    );
    let service = emulator
        .ok("GetContainerServices", json!({"serviceName": "held-service"}))
        .await;
    assert_eq!(
        service["containerServices"][0]["containerServiceName"].as_str(),
        Some("held-service"),
        "case after every refusal: expected the held container service to read back, got \
         {service:?}"
    );
    let history = emulator
        .ok("GetSetupHistory", json!({"resourceName": "held-instance"}))
        .await;
    assert_eq!(
        history["setupHistory"],
        json!([]),
        "case after every refusal: expected the held instance's empty history, got {history:?}"
    );
}

/// RULE: a resource that EXISTED and was deleted is refused exactly as one that
/// never existed — the refusal reports what the store holds now, not how the
/// identifier came to resolve to nothing.
#[tokio::test]
async fn a_deleted_resource_is_refused_like_one_that_never_existed() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateBucket",
            json!({"bucketName": "short-lived-bucket", "bundleId": BUNDLE_ID}),
        )
        .await;
    emulator
        .ok("DeleteBucket", json!({"bucketName": "short-lived-bucket"}))
        .await;
    emulator
        .ok(
            "CreateContainerService",
            json!({"serviceName": "short-lived-svc", "power": "nano", "scale": 1}),
        )
        .await;
    emulator
        .ok(
            "DeleteContainerService",
            json!({"serviceName": "short-lived-svc"}),
        )
        .await;
    emulator
        .ok("CreateKeyPair", json!({"keyPairName": "short-lived-key"}))
        .await;
    emulator
        .ok("DeleteKeyPair", json!({"keyPairName": "short-lived-key"}))
        .await;

    // (case, operation, body, wire error, body code, the whole sentence)
    let deleted: Vec<(&str, &str, Value, &str, &str, String)> = vec![
        (
            "a deleted bucket read for its access keys",
            "GetBucketAccessKeys",
            json!({"bucketName": "short-lived-bucket"}),
            NOT_FOUND,
            NOT_FOUND,
            requested_resource_not_found("short-lived-bucket"),
        ),
        (
            "a deleted container service",
            "GetContainerServices",
            json!({"serviceName": "short-lived-svc"}),
            NOT_FOUND,
            DOES_NOT_EXIST_CODE,
            SPECIFIED_RESOURCE_DOES_NOT_EXIST.to_string(),
        ),
        (
            "the deployments of a deleted container service",
            "GetContainerServiceDeployments",
            json!({"serviceName": "short-lived-svc"}),
            INVALID_INPUT,
            DOES_NOT_EXIST_CODE,
            resource_with_name_does_not_exist("short-lived-svc"),
        ),
        (
            "tagging a deleted key pair",
            "TagResource",
            json!({"resourceName": "short-lived-key", "tags": [{"key": "env"}]}),
            NOT_FOUND,
            DOES_NOT_EXIST_CODE,
            was_not_found("short-lived-key"),
        ),
    ];

    for (case, operation, body, wire, code, message) in deleted {
        let (status, answered) = emulator.call(operation, body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {answered:?}"
        );
        assert_eq!(
            error_code(&answered),
            wire,
            "case {case}: expected the wire error {wire}, got {answered:?}"
        );
        assert_eq!(
            answered["code"].as_str(),
            Some(code),
            "case {case}: expected the body code {code}, got {answered:?}"
        );
        assert_eq!(
            answered["message"].as_str(),
            Some(message.as_str()),
            "case {case}: expected the message {message:?}, got {answered:?}"
        );
    }
}

/// RULE: a refused tag writes nothing — the tags the resource it could not find
/// would have carried are not written anywhere, and the tags a held resource does
/// carry are left exactly as they were.
#[tokio::test]
async fn a_refused_tag_call_changes_no_tags() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateKeyPair",
            json!({"keyPairName": "tagged-key", "tags": [{"key": "env", "value": "live"}]}),
        )
        .await;

    for name in MISSING_NAMES {
        for (operation, body) in [
            (
                "TagResource",
                json!({"resourceName": name, "tags": [{"key": "env", "value": "probe"}]}),
            ),
            (
                "UntagResource",
                json!({"resourceName": name, "tagKeys": ["env"]}),
            ),
        ] {
            let (status, body) = emulator.call(operation, body).await;
            assert_eq!(
                (status, body["message"].as_str()),
                (400, Some(was_not_found(name).as_str())),
                "case {operation} on {name:?}: expected the identifier-first sentence, got \
                 {status} {body:?}"
            );
        }
    }

    let held = emulator
        .ok("GetKeyPair", json!({"keyPairName": "tagged-key"}))
        .await;
    assert_eq!(
        held["keyPair"]["tags"],
        json!([{"key": "env", "value": "live"}]),
        "case after every refused tag call: expected the held tags untouched, got {held:?}"
    );
}

/// RULE: a load-balancer certificate is addressed per load balancer, so a name
/// that load balancer holds no certificate under is refused by reporting the
/// missing ASSOCIATION between the two names the request carried — on the delete
/// and on the attach alike — while a name the account holds no LOAD BALANCER
/// under keeps the resource-addressed wording, since that one really is about a
/// resource that does not exist.
#[tokio::test]
async fn a_certificate_a_load_balancer_does_not_hold_reports_the_association() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateLoadBalancer",
            json!({
                "loadBalancerName": "assoc-lb",
                "instancePort": HTTP_PORT,
                "certificateName": "assoc-cert",
                "certificateDomainName": "assoc.example.com",
            }),
        )
        .await;

    for certificate in MISSING_NAMES {
        for operation in [
            "DeleteLoadBalancerTlsCertificate",
            "AttachLoadBalancerTlsCertificate",
        ] {
            let case = format!("{operation} on {certificate:?}");
            let (status, body) = emulator
                .call(
                    operation,
                    json!({"loadBalancerName": "assoc-lb", "certificateName": certificate}),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case}: expected HTTP 400, got {status} {body:?}"
            );
            assert_eq!(
                body["code"].as_str(),
                Some(DOES_NOT_EXIST_CODE),
                "case {case}: expected the body code {DOES_NOT_EXIST_CODE}, got {body:?}"
            );
            assert_eq!(
                body["message"].as_str(),
                Some(
                    crate::load_balancer_tls_certificate_delete::not_associated_message(
                        certificate,
                        "assoc-lb"
                    )
                    .as_str()
                ),
                "case {case}: expected the association sentence, got {body:?}"
            );
        }
    }

    // The CONTROL: a name the account holds no LOAD BALANCER under is a refusal
    // about a resource that does not exist, so it keeps the resource-addressed
    // wording — which is how a caller tells the two conditions apart.
    for load_balancer in MISSING_NAMES {
        let case = format!("DeleteLoadBalancerTlsCertificate through {load_balancer:?}");
        let (status, body) = emulator
            .call(
                "DeleteLoadBalancerTlsCertificate",
                json!({"loadBalancerName": load_balancer, "certificateName": "assoc-cert"}),
            )
            .await;
        assert_eq!(
            (status, body["message"].as_str()),
            (
                400,
                Some(
                    crate::instance_lifecycle::does_not_exist_message(
                        "LoadBalancer",
                        load_balancer
                    )
                    .as_str()
                )
            ),
            "case {case}: expected the resource-addressed wording, got {status} {body:?}"
        );
    }

    // And every refusal left the certificate the load balancer does hold.
    let held = emulator
        .ok(
            "GetLoadBalancer",
            json!({"loadBalancerName": "assoc-lb"}),
        )
        .await;
    assert_eq!(
        held["loadBalancer"]["tlsCertificateSummaries"][0]["name"].as_str(),
        Some("assoc-cert"),
        "case after every refusal: expected the held certificate to survive, got {held:?}"
    );
}

/// RULE: the bucket surface's sentence states whichever identifier a bucket
/// request carried that resolves to nothing — the bucket's own name, an access key
/// id the bucket does not hold, or the instance a grant names — because it names
/// no resource type at all.
#[tokio::test]
async fn every_identifier_a_bucket_request_carries_states_the_same_sentence() {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateBucket",
            json!({"bucketName": "grant-bucket", "bundleId": BUNDLE_ID}),
        )
        .await;
    emulator
        .ok(
            "CreateInstances",
            json!({
                "instanceNames": ["grant-instance"],
                "availabilityZone": ZONE,
                "blueprintId": BLUEPRINT_ID,
                "bundleId": BUNDLE,
            }),
        )
        .await;

    // An access key id the bucket does not hold. The modelled `NonEmptyString`
    // pattern is `\S`, so the rows differ in length and case rather than in a
    // shape the service mints.
    for key_id in ["EMULATORAKAAAAAAAAAA", "x", "emulatorakaaaaaaaaaa"] {
        let case = format!("DeleteBucketAccessKey on {key_id:?}");
        let (status, body) = emulator
            .call(
                "DeleteBucketAccessKey",
                json!({"bucketName": "grant-bucket", "accessKeyId": key_id}),
            )
            .await;
        assert_eq!(
            (status, body["code"].as_str(), body["message"].as_str()),
            (
                400,
                Some(NOT_FOUND),
                Some(requested_resource_not_found(key_id).as_str())
            ),
            "case {case}: expected the identifier-only sentence, got {status} {body:?}"
        );
    }

    // The instance a grant names, which the bucket does not resolve either.
    for instance in MISSING_NAMES {
        let case = format!("SetResourceAccessForBucket on {instance:?}");
        let (status, body) = emulator
            .call(
                "SetResourceAccessForBucket",
                json!({
                    "bucketName": "grant-bucket",
                    "resourceName": instance,
                    "access": "allow",
                }),
            )
            .await;
        assert_eq!(
            (status, body["code"].as_str(), body["message"].as_str()),
            (
                400,
                Some(NOT_FOUND),
                Some(requested_resource_not_found(instance).as_str())
            ),
            "case {case}: expected the identifier-only sentence, got {status} {body:?}"
        );
    }

    // And the bucket named by a grant whose BUCKET resolves to nothing states that
    // identifier instead, the instance being one the account does hold.
    for bucket in missing_buckets() {
        let case = format!("SetResourceAccessForBucket through {bucket:?}");
        let (status, body) = emulator
            .call(
                "SetResourceAccessForBucket",
                json!({
                    "bucketName": bucket,
                    "resourceName": "grant-instance",
                    "access": "allow",
                }),
            )
            .await;
        assert_eq!(
            (status, body["code"].as_str(), body["message"].as_str()),
            (
                400,
                Some(NOT_FOUND),
                Some(requested_resource_not_found(&bucket).as_str())
            ),
            "case {case}: expected the identifier-only sentence, got {status} {body:?}"
        );
    }

    // Every refusal granted nothing: the bucket reports no resource with access.
    let bucket = emulator
        .ok("GetBuckets", json!({"bucketName": "grant-bucket"}))
        .await;
    let granted = bucket["buckets"][0]["resourcesReceivingAccess"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        granted, 0,
        "case after every refusal: expected no grant on the bucket, got {bucket:?}"
    );
}
