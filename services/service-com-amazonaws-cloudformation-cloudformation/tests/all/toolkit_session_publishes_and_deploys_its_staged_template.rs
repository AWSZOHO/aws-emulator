// SPDX-License-Identifier: CC0-1.0

//! What a SESSION of the roles a deploying toolkit's bootstrap installs may do with that
//! bootstrap's staging bucket, and what the template it publishes there then DEPLOYS.
//!
//! RULE under test: **one statement of the identity-based document a role carries decides every
//! call a session of that role makes about the staging bucket — a call is authorized exactly
//! when one of the statement's `Action` patterns covers the call's IAM action (a literal action
//! or a `*`-terminated family prefix of it) AND one of its `Resource` ARNs covers the resource
//! the call addresses: the BUCKET's own ARN for a bucket-scoped action such as `s3:ListBucket`,
//! and an ARN covering the object KEY for an object-scoped one such as `s3:PutObject` or
//! `s3:GetObject`. CloudFormation reads a template submitted BY REFERENCE with the calling
//! principal's own permissions, so the same statement decides the deploy: a session it covers
//! for the read of the staged object creates the stack, whose resources are then real in the
//! service that owns them, and one it does not cover is refused the read — with nothing created
//! for it.**
//!
//! That rule is what makes a bootstrap-then-deploy flow usable at all. A toolkit's bootstrap
//! states its staging-bucket grant as action FAMILIES (`s3:List*`, `s3:GetObject*`,
//! `s3:PutObject*`, `s3:Abort*`) over the two ARNs of one bucket, and a client that publishes
//! an asset lists the bucket before it writes, then hands CloudFormation the published object
//! as a `TemplateURL`. Each leg is made by the role AWS's toolkit makes it with: the listing
//! and the publish as a session of the file-publishing role, the `CreateStack` as a session of
//! the deploy role, which carries the same staging-bucket grant beside its CloudFormation one.
//!
//! The rows differ along what the rule generalises over: how the document states the actions
//! (the bootstrap's families, the literal actions, and a read-only family that covers neither
//! the listing nor the write), which resources it names (the bucket and its objects, the bucket
//! alone, the objects alone), and the qualifier the bucket's and the roles' names are composed
//! from. Every row drives all three legs, so one grant is shown to decide the listing, the
//! publish and the deploy together — and the rows that may publish deploy the object their own
//! session wrote, which is the whole chain a deploying client walks.
//!
//! The suite lives in this crate because the operation under test is CloudFormation's; the
//! three services the decision spans (Amazon S3 serving the calls, IAM holding the documents,
//! STS minting the sessions) and the one that owns the deployed resource (Amazon ECS) are
//! mounted beside it on the one engine, exactly as `core/router/src/lib.rs` mounts them.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The Amazon ECS caller of this test target: the cluster a deployed template declares is read
// back through that service's own wire rather than out of any store.
use crate::cloudwatch_alarm_and_ecs_service_resources::ecs;
// The CloudFormation calling convention of this target — signed as a named principal, the
// error-envelope reader, and the waiter a client's own waiter stands for.
use crate::harness::{
    call_as, member, refusal, settled_stack_status, xml_text, xml_texts, AMBIENT_ACCESS_KEY_ID,
    REGION,
};
// The sentence CloudFormation reports a read Amazon S3 would not serve in, written down once
// for every suite that asserts it.
use crate::reference_read_authorization::access_denied;
// The ONE IAM and the ONE STS caller of this target: the roles, their inline documents and the
// sessions below are made through those services' own wires, as every other suite makes them.
use crate::stack_lifecycle::{iam, sts};
// The ONE S3 caller of this target, signed as the principal a leg is made by.
use crate::stack_resource_provisioning::{s3_as, S3Answer};

/// The account id every ARN this emulator mints carries, which owns every bucket it holds.
const ACCOUNT_ID: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The session names the two legs are made under — the last segment of the `assumed-role`
/// principal an Amazon S3 refusal names.
const PUBLISH_SESSION: &str = "publisher";
const DEPLOY_SESSION: &str = "deployer";

/// The IAM action a listing of a bucket's objects is authorized under ("you must have READ
/// access to the bucket" — `s3:ListBucket`, `ListObjectsV2`'s own documentation of the
/// permissions it needs).
const LIST_BUCKET: &str = "s3:ListBucket";

/// The IAM action an object write is authorized under ("you must have the `s3:PutObject`
/// permission", `PutObject`).
const PUT_OBJECT: &str = "s3:PutObject";

/// The code Amazon S3 refuses an unauthorized call with, and the status it carries (Amazon S3
/// *Error responses*: `AccessDenied`, HTTP 403).
const ACCESS_DENIED_CODE: &str = "AccessDenied";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The code CloudFormation refuses a request it will not act on with, and the status.
const VALIDATION_ERROR: &str = "ValidationError";
const REFUSED_STATUS: u16 = 400;

/// The terminal status a stack whose resources are all valid reaches.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// `Cluster$status` of a cluster that can take work (`DescribeClusters`).
const CLUSTER_ACTIVE: &str = "ACTIVE";

/// The capacity provider the staged template's cluster is configured with — AWS's own
/// pre-created one, which needs no Auto Scaling group behind it.
const FARGATE: &str = "FARGATE";

/// The actions a deploying toolkit's bootstrap grants over its staging bucket, stated as
/// FAMILIES rather than as literal actions, which is the shape its own template states them in.
const ASSET_BUCKET_FAMILIES: &[&str] = &[
    "s3:GetObject*",
    "s3:GetBucket*",
    "s3:GetEncryptionConfiguration",
    "s3:List*",
    "s3:DeleteObject*",
    "s3:PutObject*",
    "s3:Abort*",
];

/// Which of the bucket's two resource scopes the statement names.
#[derive(Debug, Clone, Copy)]
enum Scope {
    /// Both, as a publishing grant states them.
    BucketAndObjects,
    /// The bucket's own ARN alone — no object key is covered.
    BucketOnly,
    /// The objects alone — the bucket's own ARN is not covered.
    ObjectsOnly,
}

impl Scope {
    /// The statement's `Resource` list over `bucket`. An Amazon S3 ARN carries no Region and no
    /// account segment, so the bucket name opens the resource field and a key follows it.
    fn resources(self, bucket: &str) -> Value {
        let itself = format!("arn:aws:s3:::{bucket}");
        let objects = format!("arn:aws:s3:::{bucket}/*");
        match self {
            Self::BucketAndObjects => json!([itself, objects]),
            Self::BucketOnly => json!([itself]),
            Self::ObjectsOnly => json!([objects]),
        }
    }
}

/// One row: the document the toolkit's roles carry, and which of the three legs a session of
/// them may then make.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What the row is, quoted by every assertion it makes.
    case: &'static str,
    /// The qualifier the bucket's and the roles' names are composed from.
    qualifier: &'static str,
    /// The statement's `Action` list.
    actions: &'static [&'static str],
    /// The statement's `Resource` list.
    scope: Scope,
    /// Whether the listing a publishing client makes before it writes is authorized.
    may_list: bool,
    /// Whether the publish of the template object itself is authorized.
    may_publish: bool,
    /// Whether CloudFormation's read of the staged object, taken as the caller, is authorized.
    may_read: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the bootstrap's asset-bucket families over the bucket and its objects",
        qualifier: "hnb659fds",
        actions: ASSET_BUCKET_FAMILIES,
        scope: Scope::BucketAndObjects,
        may_list: true,
        may_publish: true,
        may_read: true,
    },
    Row {
        case: "the literal actions rather than their families",
        qualifier: "literalq",
        actions: &["s3:ListBucket", "s3:GetObject", "s3:PutObject"],
        scope: Scope::BucketAndObjects,
        may_list: true,
        may_publish: true,
        may_read: true,
    },
    Row {
        case: "the same families on the bucket's own ARN alone",
        qualifier: "bucketonly",
        actions: ASSET_BUCKET_FAMILIES,
        scope: Scope::BucketOnly,
        may_list: true,
        may_publish: false,
        may_read: false,
    },
    Row {
        case: "the same families on the objects alone",
        qualifier: "objectsonly",
        actions: ASSET_BUCKET_FAMILIES,
        scope: Scope::ObjectsOnly,
        may_list: false,
        may_publish: true,
        may_read: true,
    },
    Row {
        case: "a read-only family, which covers neither the listing nor the write",
        qualifier: "readonlyq",
        actions: &["s3:GetObject*"],
        scope: Scope::BucketAndObjects,
        may_list: false,
        may_publish: false,
        may_read: true,
    },
];

/// The staging bucket of a bootstrap installed under this row's qualifier, named as a
/// deploying toolkit names it.
fn assets_bucket(row: &Row) -> String {
    format!("cdk-{}-assets-{ACCOUNT_ID}-{REGION}", row.qualifier)
}

/// The role that publishes an asset into that bucket.
fn publishing_role(row: &Row) -> String {
    format!(
        "cdk-{}-file-publishing-role-{ACCOUNT_ID}-{REGION}",
        row.qualifier
    )
}

/// The role that then calls CloudFormation with the published object as its `TemplateURL`.
fn deploy_role(row: &Row) -> String {
    format!("cdk-{}-deploy-role-{ACCOUNT_ID}-{REGION}", row.qualifier)
}

/// The key this row's session publishes the template under.
fn published_key(row: &Row) -> String {
    format!("assets/{}-published.template.json", row.qualifier)
}

/// The key the ACCOUNT's own credential stages the same template under, so the deploy leg of a
/// row whose publish is refused still addresses an object that is there: what such a row
/// asserts is the READ, not the absence.
fn seeded_key(row: &Row) -> String {
    format!("assets/{}-seeded.template.json", row.qualifier)
}

/// The stack this row deploys, and the cluster its template declares.
fn stack_name(row: &Row) -> String {
    format!("toolkit-{}-stack", row.qualifier)
}
fn cluster_name(row: &Row) -> String {
    format!("toolkit-{}-cluster", row.qualifier)
}

/// The template a row stages: one Amazon ECS cluster configured with a capacity provider, so a
/// completed deploy is readable as real state in the service that owns it rather than only as a
/// stack status.
fn staged_template(cluster: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Cluster": {
                "Type": "AWS::ECS::Cluster",
                "Properties": {
                    "ClusterName": cluster,
                    "CapacityProviders": [FARGATE],
                    "DefaultCapacityProviderStrategy": [
                        {"CapacityProvider": FARGATE, "Weight": 1}
                    ]
                }
            }
        }
    })
    .to_string()
}

/// The five services this rule spans, on ONE engine.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(engine),
    );
    router
}

/// The trust policy a toolkit role carries: this account may assume it, which is what the
/// publishing and the deploying client do.
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT_ID}:root")},
            "Action": "sts:AssumeRole"
        }]
    })
    .to_string()
}

/// Create `role` carrying `document` as its one inline permissions policy, assume it, and
/// answer the access key id of the session STS minted — the credential a leg is signed with.
async fn session_of(
    router: &MultiServiceRouter,
    case: &str,
    role: &str,
    document: &str,
    session_name: &str,
) -> String {
    let (status, body) = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", role),
            ("AssumeRolePolicyDocument", &trust_policy()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role}) must answer 200, got {status} {body}"
    );
    let (status, body) = iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", role),
            ("PolicyName", "staging-bucket-grant"),
            ("PolicyDocument", document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy({role}) must answer 200, got {status} {body}"
    );
    let (status, body) = sts(
        router,
        "AssumeRole",
        &[
            ("RoleArn", &format!("arn:aws:iam::{ACCOUNT_ID}:role/{role}")),
            ("RoleSessionName", session_name),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole({role}) must answer 200, got {status} {body}"
    );
    xml_text(&body, "AccessKeyId")
        .unwrap_or_else(|| panic!("case {case:?}: AssumeRole({role}) minted no AccessKeyId: {body}"))
}

/// Every reason a stack recorded for a resource, for the assertion message of a deploy that
/// did not complete: what a client reads out of `DescribeStackEvents` when its waiter reports a
/// status it did not expect.
async fn recorded_reasons(router: &MultiServiceRouter, stack: &str) -> String {
    let (status, body) = call_as(
        router,
        AMBIENT_ACCESS_KEY_ID,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    if status != 200 {
        return format!("DescribeStackEvents answered {status}: {body}");
    }
    xml_texts(&body, "ResourceStatusReason").join(" | ")
}

/// The document the row's publishing role carries: its one staging-bucket statement.
fn publishing_document(row: &Row, bucket: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [staging_statement(row, bucket)]
    })
    .to_string()
}

/// The document the row's deploy role carries: the SAME staging-bucket statement, beside the
/// two grants that role needs for anything to happen at all — the CloudFormation one that lets
/// it reach the operation, and the Amazon ECS one the declared resource's own create needs,
/// since a stack operation naming no service role is carried out with the caller's own
/// credentials ("CloudFormation uses the credentials you provide").
///
/// Both are the same in every row, so what any row decides is its staging-bucket statement.
fn deploy_document(row: &Row, bucket: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            staging_statement(row, bucket),
            {"Effect": "Allow", "Action": "cloudformation:*", "Resource": "*"},
            {"Effect": "Allow", "Action": "ecs:*", "Resource": "*"}
        ]
    })
    .to_string()
}

/// The one statement a row is about.
fn staging_statement(row: &Row, bucket: &str) -> Value {
    json!({
        "Effect": "Allow",
        "Action": row.actions,
        "Resource": row.scope.resources(bucket)
    })
}

/// The refusal Amazon S3 answers a call no identity-based document allows with: the session
/// that signed, the action nothing granted and the resource the call addressed.
///
/// Written out here rather than composed from this crate's own refusal helper
/// ([`crate::control_plane_identity_authorization`]'s `not_authorized`, which words the same
/// rule for a CloudFormation action): Amazon S3 QUOTES the resource and CloudFormation does
/// not, so these are two sentences, and the one a client reads here has something to be wrong
/// about.
fn expected_denial(role: &str, session_name: &str, action: &str, resource: &str) -> String {
    format!(
        "User: arn:aws:sts::{ACCOUNT_ID}:assumed-role/{role}/{session_name} is not authorized \
         to perform: {action} on resource: \"{resource}\" because no identity-based policy \
         allows the {action} action"
    )
}

/// Assert one Amazon S3 answer is that refusal, for the leg `leg` of `case`.
fn assert_denied(
    case: &str,
    leg: &str,
    answered: &S3Answer,
    role: &str,
    session_name: &str,
    action: &str,
    resource: &str,
) {
    assert_eq!(
        answered.status, ACCESS_DENIED_STATUS,
        "case {case:?} ({leg}): expected HTTP {ACCESS_DENIED_STATUS}, got {} {}",
        answered.status, answered.body
    );
    assert_eq!(
        xml_text(&answered.body, "Code").as_deref(),
        Some(ACCESS_DENIED_CODE),
        "case {case:?} ({leg}): expected {ACCESS_DENIED_CODE}, got {}",
        answered.body
    );
    assert_eq!(
        xml_text(&answered.body, "Message"),
        Some(expected_denial(role, session_name, action, resource)),
        "case {case:?} ({leg}): the refusal must name the session, the action and the \
         resource, got {}",
        answered.body
    );
}

/// RULE: one staging-bucket statement decides all three legs — the listing preflight against
/// the bucket's own ARN, the publish of the template object, and CloudFormation's read of the
/// staged object as the caller — and a deploy that is served leaves the declared resource real
/// in the service that owns it while a refused one leaves nothing at all.
#[tokio::test]
async fn a_staging_grant_decides_the_listing_the_publish_and_the_deploy_of_a_staged_template() {
    for row in ROWS {
        // One emulator per row: nothing a row writes is visible to the next, so a row decides
        // its three legs on its own grant rather than on anything a neighbour left behind.
        let router = build_router();
        let case = row.case;
        let bucket = assets_bucket(row);
        let cluster = cluster_name(row);
        let stack = stack_name(row);
        let template = staged_template(&cluster);

        // The staging bucket and the object a refused publish still leaves addressable are
        // written by the account's own credential, which no identity-based document bounds, so
        // every leg below is decided by the row's own statement.
        let created = s3_as(
            &router,
            AMBIENT_ACCESS_KEY_ID,
            "PUT",
            &format!("/{bucket}"),
            b"",
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the staging bucket must be created, got {} {}",
            created.status, created.body
        );
        let seeded = s3_as(
            &router,
            AMBIENT_ACCESS_KEY_ID,
            "PUT",
            &format!("/{bucket}/{}", seeded_key(row)),
            template.as_bytes(),
        )
        .await;
        assert_eq!(
            seeded.status, 200,
            "case {case:?}: the staged object must be written, got {} {}",
            seeded.status, seeded.body
        );

        // Leg 1: the listing a publishing client makes before it writes, authorized under
        // `s3:ListBucket` on the BUCKET's own ARN.
        let publisher = session_of(
            &router,
            case,
            &publishing_role(row),
            &publishing_document(row, &bucket),
            PUBLISH_SESSION,
        )
        .await;
        let listed = s3_as(
            &router,
            &publisher,
            "GET",
            &format!("/{bucket}?list-type=2"),
            b"",
        )
        .await;
        if row.may_list {
            assert_eq!(
                listed.status, 200,
                "case {case:?} (the listing preflight): expected HTTP 200, got {} {}",
                listed.status, listed.body
            );
            assert!(
                listed
                    .body
                    .contains(&format!("<Key>{}</Key>", seeded_key(row))),
                "case {case:?} (the listing preflight): the listing must report {}, got {}",
                seeded_key(row),
                listed.body
            );
        } else {
            assert_denied(
                case,
                "the listing preflight",
                &listed,
                &publishing_role(row),
                PUBLISH_SESSION,
                LIST_BUCKET,
                &format!("arn:aws:s3:::{bucket}"),
            );
        }

        // Leg 2: the publish itself, authorized under `s3:PutObject` on the KEY's ARN.
        let published = s3_as(
            &router,
            &publisher,
            "PUT",
            &format!("/{bucket}/{}", published_key(row)),
            template.as_bytes(),
        )
        .await;
        if row.may_publish {
            assert_eq!(
                published.status, 200,
                "case {case:?} (the publish): expected HTTP 200, got {} {}",
                published.status, published.body
            );
        } else {
            assert_denied(
                case,
                "the publish",
                &published,
                &publishing_role(row),
                PUBLISH_SESSION,
                PUT_OBJECT,
                &format!("arn:aws:s3:::{bucket}/{}", published_key(row)),
            );
        }

        // Leg 3: the deploy. A row whose publish was served hands CloudFormation the object its
        // OWN session wrote — the whole chain — and one whose publish was refused hands it the
        // object the account staged, so what the row asserts is the read.
        let staged = if row.may_publish {
            published_key(row)
        } else {
            seeded_key(row)
        };
        let url = format!("https://{bucket}.s3.{REGION}.amazonaws.com/{staged}");
        let deployer = session_of(
            &router,
            case,
            &deploy_role(row),
            &deploy_document(row, &bucket),
            DEPLOY_SESSION,
        )
        .await;
        let (status, body) = call_as(
            &router,
            &deployer,
            "CreateStack",
            &[member("StackName", &stack), member("TemplateURL", &url)],
        )
        .await;

        if row.may_read {
            assert_eq!(
                status, 200,
                "case {case:?} (the deploy): expected HTTP 200, got {status} {body}"
            );
            let settled = settled_stack_status(case, &router, REGION, &stack).await;
            assert_eq!(
                settled,
                CREATE_COMPLETE,
                "case {case:?} (the deploy): the stack must reach {CREATE_COMPLETE}, got \
                 {settled:?} ({})",
                recorded_reasons(&router, &stack).await
            );
            // And the resource the published template declared is REAL in Amazon ECS: the
            // cluster answers that service's own read, configured as the template asked.
            let (code, answer) = ecs(
                &router,
                "DescribeClusters",
                &json!({"clusters": [&cluster]}),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?} (the deploy): Amazon ECS must answer for {cluster:?}, got {code} \
                 {answer}"
            );
            let described = answer["clusters"][0].clone();
            assert_eq!(
                described["clusterName"],
                json!(cluster),
                "case {case:?} (the deploy): Amazon ECS must hold {cluster:?}, got {answer}"
            );
            assert_eq!(
                described["status"],
                json!(CLUSTER_ACTIVE),
                "case {case:?} (the deploy): expected {CLUSTER_ACTIVE}, got {answer}"
            );
            assert_eq!(
                described["capacityProviders"],
                json!([FARGATE]),
                "case {case:?} (the deploy): the cluster must carry the declared provider, got \
                 {answer}"
            );
        } else {
            assert_eq!(
                status, REFUSED_STATUS,
                "case {case:?} (the deploy): expected HTTP {REFUSED_STATUS}, got {status} {body}"
            );
            let (code, message) = refusal(&body);
            assert_eq!(
                code, VALIDATION_ERROR,
                "case {case:?} (the deploy): expected {VALIDATION_ERROR}, got {body}"
            );
            assert_eq!(
                message,
                access_denied(),
                "case {case:?} (the deploy): expected the refusal the read would be, got {body}"
            );
            // ...and nothing was created for it: no stack, and no cluster in Amazon ECS.
            let (code, described) = call_as(
                &router,
                AMBIENT_ACCESS_KEY_ID,
                "DescribeStacks",
                &[member("StackName", &stack)],
            )
            .await;
            assert_eq!(
                code, REFUSED_STATUS,
                "case {case:?} (the deploy): a refused create must leave no stack, got {code} \
                 {described}"
            );
            assert_eq!(
                refusal(&described),
                (
                    VALIDATION_ERROR.to_string(),
                    format!("Stack with id {stack} does not exist")
                ),
                "case {case:?} (the deploy): expected the sentence for a stack that is not \
                 there, got {described}"
            );
            let (code, answer) = ecs(
                &router,
                "DescribeClusters",
                &json!({"clusters": [&cluster]}),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?} (the deploy): Amazon ECS must answer the read, got {code} {answer}"
            );
            assert!(
                answer["clusters"]
                    .as_array()
                    .is_none_or(|clusters| clusters.is_empty()),
                "case {case:?} (the deploy): a refused create must leave no cluster, got {answer}"
            );
        }
    }
}
