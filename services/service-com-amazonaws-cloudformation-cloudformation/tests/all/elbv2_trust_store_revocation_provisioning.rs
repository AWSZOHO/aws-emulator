// SPDX-License-Identifier: CC0-1.0

//! A stack's `AWS::ElasticLoadBalancingV2::TrustStoreRevocation` is a revocation file Elastic
//! Load Balancing really holds in the trust store the declaration names.
//!
//! The rule under test: **a resource type the CloudFormation reference publishes is one a template
//! may declare — the `Template format error: Unrecognized resource types: [<types>]` refusal is
//! reserved for a type CloudFormation does not publish — and a declared type this emulator
//! provisions is created by calling the OWNING service's own create, so the physical resource id
//! the stack publishes is the identifier that service minted, a declaration that service REFUSES
//! fails the RESOURCE (and the stack rolls back) carrying that refusal, and dropping the resource
//! takes it away there.** For a revocation file those calls are `AddTrustStoreRevocations` and
//! `RemoveTrustStoreRevocations`, the read is `DescribeTrustStoreRevocations`, and
//! `RevocationContentNotFound` (HTTP 400) is what that service answers for a revocation file it
//! cannot fetch — so a `CREATE_COMPLETE` stack whose published revocation that service reports
//! nothing for is not a state AWS can be in, and neither is a template-format refusal of a type
//! the reference publishes.
//!
//! The rows differ along what the rule generalises over: how many certificates the staged
//! revocation list really revokes — the number only the owning service can report, since it is a
//! property of the object's bytes — which of the two framings a caller stages that list in (PEM,
//! and the bare DER of one list), and whether the declaration states the file's `RevocationType`.
//!
//! Every revocation list is a real certificate revocation list signed here by a real CA (`rcgen`)
//! and staged in the emulator's own Amazon S3 with `PutObject`, so each count asserted below is
//! the number of revoked entries a PARSER produced rather than a number this suite and the owning
//! service both guessed.

use smithy_server_runtime::MultiServiceRouter;

use crate::elbv2_resource_provisioning::{output, outputs_of};
use crate::stack_lifecycle::{
    call, create_stack, elbv2, member, router, settled_stack, xml_blocks, xml_text, ACCOUNT_ID,
    REGION,
};
use crate::stack_resource_provisioning::s3;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The type this suite deploys, and the logical ids every row declares its resources under.
const REVOCATION_TYPE_NAME: &str = "AWS::ElasticLoadBalancingV2::TrustStoreRevocation";
const STORE: &str = "Store";
const REVOCATION: &str = "Revocation";

/// The bucket every CA bundle and revocation list below is staged in.
const OBJECT_BUCKET: &str = "cfn-elbv2-trust-store-revocations";

/// The keys the bundle the trust store is built from and the revocation list it takes live under,
/// and the key nothing is ever staged at — the address the negative row points its declaration at.
const BUNDLE_KEY: &str = "ca/bundle.pem";
const REVOCATION_KEY: &str = "crl/revoked.pem";
const ABSENT_REVOCATION_KEY: &str = "crl/never-staged.pem";

/// The one value the modelled `RevocationType` enum carries
/// (`smithy_query(query="shape",shape="RevocationType")`), which is what a file whose declaration
/// names no type is.
const REVOCATION_TYPE_CRL: &str = "CRL";

/// The awsQuery error codes Elastic Load Balancing refuses a revocation call with
/// (`smithy_query(query="operation",operation="AddTrustStoreRevocations,\
/// DescribeTrustStoreRevocations")`: each error's own `awsQueryError` code).
const TRUST_STORE_NOT_FOUND: &str = "TrustStoreNotFound";

/// The sentence Elastic Load Balancing refuses a revocation file nothing can be fetched at with,
/// as AWS words that class: fixed text about the FILE, with nothing of the request in it.
///
/// Written out here, beside the assertion, so this suite pins the wording independently of the
/// handler that produces it.
const REVOCATION_CONTENT_NOT_FOUND_MESSAGE: &str = "Provided revocation content was not found";

/// The resource status a refused create leaves the resource in.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// What a template declaring a type CloudFormation publishes nothing for is refused with — the
/// refusal this rule reserves for exactly that.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The separator CloudFormation joins the parts of a COMPOSITE primary identifier with, which is
/// what a revocation file's physical resource id is made of (the id Elastic Load Balancing minted
/// and the trust store the file is in, in that order).
const IDENTITY_SEPARATOR: char = '|';

/// One row: the stack it deploys, how many certificates its staged revocation list revokes, and
/// how its declaration spells the file.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    /// How many certificates the staged list really revokes.
    revoked: usize,
    /// Whether the declaration states `RevocationType` at all.
    declares_type: bool,
    /// Whether the staged object holds the list PEM encoded, rather than as the bare DER of one
    /// list — the two framings an object holds a revocation list in.
    pem_framing: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a PEM list revoking one certificate, with its type stated",
        stack_name: "elbv2-revocation-one",
        revoked: 1,
        declares_type: true,
        pem_framing: true,
    },
    Row {
        case: "a PEM list revoking nothing, with no type stated",
        stack_name: "elbv2-revocation-empty",
        revoked: 0,
        declares_type: false,
        pem_framing: true,
    },
    Row {
        case: "a DER-framed list revoking three certificates, with no type stated",
        stack_name: "elbv2-revocation-three",
        revoked: 3,
        declares_type: false,
        pem_framing: false,
    },
];

// ---------------------------------------------------------------------------
// The material a row stages
// ---------------------------------------------------------------------------

/// A certification authority: its self-signed CA certificate and the key pair behind it.
///
/// GENERATED here, so the trust store below is built from a real CA bundle and the revocation list
/// is one that CA really signed — which is what a caller stages in Amazon S3.
fn authority() -> (rcgen::Certificate, rcgen::KeyPair) {
    let key = rcgen::KeyPair::generate().expect("a key pair");
    let mut params =
        rcgen::CertificateParams::new(vec!["ca.example.com".to_string()]).expect("parameters");
    params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let certificate = params.self_signed(&key).expect("a self-signed certificate");
    (certificate, key)
}

/// A revocation list revoking `revoked` certificates, signed by the authority `certificate` and
/// `key`, in the framing a caller stages it in: PEM, or the bare DER of the one list.
fn crl_bytes(
    certificate: &rcgen::Certificate,
    key: &rcgen::KeyPair,
    revoked: usize,
    pem_framing: bool,
) -> Vec<u8> {
    let params = rcgen::CertificateRevocationListParams {
        this_update: rcgen::date_time_ymd(2026, 1, 1),
        next_update: rcgen::date_time_ymd(2026, 2, 1),
        crl_number: rcgen::SerialNumber::from(1_u64),
        issuing_distribution_point: None,
        revoked_certs: (0..revoked)
            .map(|index| rcgen::RevokedCertParams {
                serial_number: rcgen::SerialNumber::from(index as u64 + 1),
                revocation_time: rcgen::date_time_ymd(2026, 1, 2),
                reason_code: Some(rcgen::RevocationReason::KeyCompromise),
                invalidity_date: None,
            })
            .collect(),
        key_identifier_method: rcgen::KeyIdMethod::Sha256,
    };
    let list = params
        .signed_by(certificate, key)
        .expect("a signed revocation list");
    if pem_framing {
        list.pem().expect("the list in PEM").into_bytes()
    } else {
        list.der().as_ref().to_vec()
    }
}

/// Create [`OBJECT_BUCKET`] and stage the CA bundle the trust store is built from beside the
/// row's own revocation list, through Amazon S3's own wire.
async fn stage_objects(router: &MultiServiceRouter, case: &str, row: &Row) {
    let created = s3(router, "PUT", &format!("/{OBJECT_BUCKET}"), b"").await;
    assert!(
        (200..300).contains(&created.status),
        "case {case:?}: the bucket must be created first, got {} {}",
        created.status,
        created.body
    );
    let (certificate, key) = authority();
    for (object_key, body) in [
        (BUNDLE_KEY, certificate.pem().into_bytes()),
        (
            REVOCATION_KEY,
            crl_bytes(&certificate, &key, row.revoked, row.pem_framing),
        ),
    ] {
        let staged = s3(
            router,
            "PUT",
            &format!("/{OBJECT_BUCKET}/{object_key}"),
            &body,
        )
        .await;
        assert!(
            (200..300).contains(&staged.status),
            "case {case:?}: the object {object_key} must be staged first, got {} {}",
            staged.status,
            staged.body
        );
    }
}

// ---------------------------------------------------------------------------
// The template
// ---------------------------------------------------------------------------

/// The template of one row: the trust store built from the staged bundle, and — when
/// `revocation_key` names one — the revocation file added to it.
///
/// Built line by line, because YAML is indentation-sensitive and the properties a row states
/// differ line by line.
fn template(row: &Row, revocation_key: Option<&str>, declared_type: &str) -> String {
    let mut yaml = String::from("Resources:\n");
    let mut push = |line: &str| {
        yaml.push_str(line);
        yaml.push('\n');
    };
    push(&format!("  {STORE}:"));
    push("    Type: AWS::ElasticLoadBalancingV2::TrustStore");
    push("    Properties:");
    push(&format!(
        "      CaCertificatesBundleS3Bucket: {OBJECT_BUCKET}"
    ));
    push(&format!("      CaCertificatesBundleS3Key: {BUNDLE_KEY}"));
    if let Some(revocation_key) = revocation_key {
        push(&format!("  {REVOCATION}:"));
        push(&format!("    Type: {declared_type}"));
        push("    Properties:");
        push(&format!("      TrustStoreArn: !Ref {STORE}"));
        push("      RevocationContents:");
        push(&format!("        - S3Bucket: {OBJECT_BUCKET}"));
        push(&format!("          S3Key: {revocation_key}"));
        if row.declares_type {
            push(&format!("          RevocationType: {REVOCATION_TYPE_CRL}"));
        }
    }
    push("Outputs:");
    push("  TrustStoreRef:");
    push(&format!("    Value: !Ref {STORE}"));
    if revocation_key.is_some() {
        push("  RevocationRef:");
        push(&format!("    Value: !Ref {REVOCATION}"));
    }
    drop(push);
    yaml
}

// ---------------------------------------------------------------------------
// The reads
// ---------------------------------------------------------------------------

/// What `DescribeTrustStoreRevocations` reports for one trust store: every file it holds as
/// `(RevocationId, RevocationType, NumberOfRevokedEntries)`, or the refusal code where that
/// service holds no trust store under the ARN.
async fn described_revocations(
    router: &MultiServiceRouter,
    trust_store_arn: &str,
) -> Result<Vec<(String, String, String)>, (u16, String)> {
    let (code, body) = elbv2(
        router,
        "DescribeTrustStoreRevocations",
        &[member("TrustStoreArn", trust_store_arn)],
    )
    .await;
    if code != 200 {
        return Err((code, xml_text(&body, "Code").unwrap_or_default()));
    }
    let listed = xml_blocks(&body, "TrustStoreRevocations")
        .into_iter()
        .next()
        .unwrap_or_default();
    Ok(xml_blocks(&listed, "member")
        .into_iter()
        .map(|entry| {
            (
                xml_text(&entry, "RevocationId").unwrap_or_default(),
                xml_text(&entry, "RevocationType").unwrap_or_default(),
                xml_text(&entry, "NumberOfRevokedEntries").unwrap_or_default(),
            )
        })
        .collect())
}

/// The `ResourceStatusReason` the stack recorded for `logical_id` at `resource_status`.
async fn failed_reason(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> String {
    crate::harness::failed_resource_reason(case, router, REGION, stack, logical_id, CREATE_FAILED)
        .await
}

// ---------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------

/// RULE: the revocation file a stack declares is added to its trust store in Elastic Load
/// Balancing, under the id that service minted — which is the half of the physical resource id the
/// stack publishes — reporting the entries read out of the staged object; dropping the resource
/// takes the file off the trust store again.
#[tokio::test]
async fn a_declared_revocation_file_is_held_by_the_trust_store() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        stage_objects(&router, case, row).await;

        let (code, body) = create_stack(
            &router,
            row.stack_name,
            &template(row, Some(REVOCATION_KEY), REVOCATION_TYPE_NAME),
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must accept a template declaring \
             {REVOCATION_TYPE_NAME}, got {code} {body}"
        );
        let described = settled_stack(&router, case, row.stack_name).await;
        if xml_text(&described, "StackStatus").as_deref() != Some(status::CREATE_COMPLETE) {
            let (_, events) = call(
                &router,
                "DescribeStackEvents",
                &[member("StackName", row.stack_name)],
            )
            .await;
            panic!(
                "case {case:?}: the stack must reach CREATE_COMPLETE, got {:?} ({:?}); its \
                 events: {events}",
                xml_text(&described, "StackStatus"),
                xml_text(&described, "StackStatusReason"),
            );
        }

        // 1. The identity the stack published is the id Elastic Load Balancing minted for the
        //    file and the trust store it is in, joined as a composite primary identifier.
        let values = outputs_of(case, &described);
        let trust_store = output(case, &values, "TrustStoreRef");
        let published = output(case, &values, "RevocationRef");
        let (revocation_id, published_store) =
            published.split_once(IDENTITY_SEPARATOR).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the published identity to be \
                     <RevocationId>{IDENTITY_SEPARATOR}<TrustStoreArn>, got {published:?}"
                )
            });
        assert_eq!(
            published_store, trust_store,
            "case {case:?}: expected the identity's trust store half to be the ARN the stack \
             published ({trust_store}), got {published:?}"
        );
        assert!(
            published_store.starts_with(&format!(
                "arn:aws:elasticloadbalancing:{REGION}:{ACCOUNT_ID}:truststore/"
            )),
            "case {case:?}: expected a trust store ARN as the identity's right half, got \
             {published_store:?}"
        );
        assert!(
            revocation_id.parse::<i64>().is_ok_and(|id| id > 0),
            "case {case:?}: expected the RevocationId Elastic Load Balancing minted, got \
             {revocation_id:?}"
        );

        // 2. The trust store really holds that file, with the entries the owning service counted
        //    in the staged object and the type a file with no declared type is.
        let reported = described_revocations(&router, &trust_store).await;
        assert_eq!(
            reported,
            Ok(vec![(
                revocation_id.to_string(),
                REVOCATION_TYPE_CRL.to_string(),
                row.revoked.to_string()
            )]),
            "case {case:?}: expected Elastic Load Balancing to hold revocation \
             {revocation_id:?} of {trust_store} revoking {} certificates",
            row.revoked
        );

        // 3. Dropping the resource takes the file off the trust store, which is what makes the
        //    stack's record of it real rather than reported: the trust store stays and holds none.
        let (code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", row.stack_name),
                member("TemplateBody", &template(row, None, REVOCATION_TYPE_NAME)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200, got {code} {body}"
        );
        let described = settled_stack(&router, case, row.stack_name).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: dropping the revocation must complete, got {:?} ({:?})",
            xml_text(&described, "StackStatus"),
            xml_text(&described, "StackStatusReason"),
        );
        let reported = described_revocations(&router, &trust_store).await;
        assert_eq!(
            reported,
            Ok(Vec::new()),
            "case {case:?}: expected the trust store to hold no revocation file once the stack no \
             longer declares one, got {reported:?}"
        );

        // 4. The teardown takes the trust store away with it, so nothing of the estate is left
        //    behind in the service that held it.
        let (code, body) = call(
            &router,
            "DeleteStack",
            &[member("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DeleteStack must answer 200, got {code} {body}"
        );
        let described = settled_stack(&router, case, row.stack_name).await;
        assert!(
            described.is_empty()
                || xml_text(&described, "StackStatus").as_deref() == Some(status::DELETE_COMPLETE),
            "case {case:?}: the teardown must complete, got {described}"
        );
        let reported = described_revocations(&router, &trust_store).await;
        assert_eq!(
            reported,
            Err((400, TRUST_STORE_NOT_FOUND.to_string())),
            "case {case:?}: expected the torn-down trust store to be gone from Elastic Load \
             Balancing, got {reported:?}"
        );
    }
}

/// RULE, the refusal half: a declaration whose revocation file the owning service cannot fetch
/// fails the RESOURCE — carrying that service's own sentence — and the stack rolls back, rather
/// than the template being refused or the resource reported as deployed.
#[tokio::test]
async fn a_revocation_file_that_is_not_there_fails_the_resource_and_rolls_the_stack_back() {
    let row = &ROWS[0];
    let case = "a revocation pointing at an Amazon S3 object nothing staged";
    let stack = "elbv2-revocation-absent-object";
    let router = router();
    stage_objects(&router, case, row).await;

    let (code, body) = create_stack(
        &router,
        stack,
        &template(row, Some(ABSENT_REVOCATION_KEY), REVOCATION_TYPE_NAME),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must accept the template rather than refusing the type, got \
         {code} {body}"
    );
    let described = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::ROLLBACK_COMPLETE),
        "case {case:?}: the stack must roll back, got {:?} ({:?})",
        xml_text(&described, "StackStatus"),
        xml_text(&described, "StackStatusReason"),
    );
    let reason = failed_reason(case, &router, stack, REVOCATION).await;
    assert!(
        reason.contains(REVOCATION_CONTENT_NOT_FOUND_MESSAGE),
        "case {case:?}: expected the failure to carry Elastic Load Balancing's own sentence \
         ({REVOCATION_CONTENT_NOT_FOUND_MESSAGE:?}), got {reason:?}"
    );
    // The rollback takes the trust store the same template created away again, so nothing of the
    // refused deployment is left behind.
    let trust_store_reason = xml_text(&described, "StackStatusReason").unwrap_or_default();
    assert!(
        !trust_store_reason.contains(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected no template-format refusal of a published type, got \
         {trust_store_reason:?}"
    );
}

/// RULE, the reserved refusal: a type CloudFormation publishes NOTHING for is still refused
/// `Template format error: Unrecognized resource types: [<types>]`, naming the type the request
/// carried — so accepting the published type above did not weaken the check.
#[tokio::test]
async fn a_type_the_reference_does_not_publish_is_still_refused() {
    let row = &ROWS[0];
    let router = router();
    // Spellings no CloudFormation reference publishes: a sibling of the real type that does not
    // exist, and the real one under a namespace of its own.
    for spelled in [
        "AWS::ElasticLoadBalancingV2::TrustStoreRevocationList",
        "AWS::ElasticLoadBalancing::TrustStoreRevocation",
    ] {
        let case = format!("the unpublished type {spelled}");
        let (code, body) = create_stack(
            &router,
            "elbv2-revocation-unpublished",
            &template(row, Some(REVOCATION_KEY), spelled),
            &[],
        )
        .await;
        assert_eq!(
            (code, xml_text(&body, "Message").unwrap_or_default()),
            (400, format!("{UNRECOGNIZED_PREFIX}{spelled}]")),
            "case {case:?}: expected the unrecognized-type refusal naming {spelled}, got {code} \
             {body}"
        );
    }
}
