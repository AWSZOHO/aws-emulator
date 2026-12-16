// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DB CLUSTER READ-BACK a client polls around a feature-role
//! association: the `DescribeDBClusters` call made right after `CreateDBCluster`, after
//! `AddRoleToDBCluster` and after `RemoveRoleFromDBCluster`.
//!
//! The rule under test: `DescribeDBClusters` REPORTS the DB clusters this store holds, so a
//! `DBClusterIdentifier` that resolves to a stored cluster — the identifier in whichever case
//! the request spelled it, or that cluster's ARN, the two forms the member documents ("the
//! user-supplied DB cluster identifier or the Amazon Resource Name (ARN) of the DB cluster …
//! This parameter isn't case-sensitive") — answers 200 with that cluster's `DBCluster`
//! envelope. That envelope's `AssociatedRoles` carries exactly the associations the cluster
//! holds at that instant, each as a `DBClusterRole` of `RoleArn`, `FeatureName` and `Status`,
//! and carries the EMPTY collection once the last of them is removed, while the rest of the
//! envelope (`DBClusterIdentifier`, `Status`, `Engine`, `DBClusterArn`) answers the same on
//! every read. The operation's ONLY modelled error, `DBClusterNotFoundFault` (HTTP 404), is
//! reserved for what the model documents it for — "DBClusterIdentifier doesn't refer to an
//! existing DB cluster" — so a cluster the same session created is never answered with it,
//! whichever stage of its lifecycle the read lands in.
//!
//! That is the loop a client enabling an Aurora feature (S3 import/export, Comprehend,
//! SageMaker) writes: it attaches the IAM role, polls this report until the association shows
//! `ACTIVE`, and polls it again after the detachment to confirm the role is gone AND the
//! cluster survived. Both polls settle only if the report answers the envelope rather than the
//! fault that means "no such cluster".
//!
//! The rows span what the rule generalises over: both Aurora engine families, the feature
//! names each of them publishes plus the cluster-wide association that names none, all three
//! reference forms, and — on the other side of the rule — the references that really do name
//! no cluster (a fresh identifier, that identifier in another case, its ARN form, and an
//! existing cluster read in another Region, Amazon RDS being regional).
//!
//! Every call goes over the awsQuery wire through the shared fixture that mounts this service
//! beside the emulated IAM a role association resolves against, and every wait is for the
//! CONDITION through this target's shared poll loop — no test here sleeps for a span or
//! asserts on the clock.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_clusters::the_cluster;
use crate::db_instances::{call, call_in, expect_error, expect_ok, subtrees, text, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{associated_roles, emulator, role};

/// The canonical account id every generated emulator presents, which the cluster ARNs below
/// are composed from.
const ACCOUNT: &str = "000000000000";

/// A Region other than [`REGION`], for the row that reads an existing cluster from the wrong
/// one.
const OTHER_REGION: &str = "eu-west-1";

/// The service principal a role Amazon RDS acts under for a DB cluster feature must trust.
const RDS_PRINCIPAL: &str = "rds.amazonaws.com";

/// The `Status` an association that holds reports: `DBClusterRole$Status` takes `ACTIVE`
/// ("the IAM role ARN is associated with the DB cluster and can be used to access other
/// Amazon Web Services on your behalf"), `PENDING` or `INVALID`.
const ACTIVE: &str = "ACTIVE";

/// The status a DB cluster reports once the transition its create owes has settled.
const AVAILABLE: &str = "available";

/// One Aurora engine the rows are run for.
struct Engine {
    /// `Engine`: the family the cluster runs.
    engine: &'static str,
    /// The identifier fragment the resources of this engine are named under, the engine's own
    /// value carrying hyphens.
    tag: &'static str,
}

const ENGINES: &[Engine] = &[
    Engine {
        engine: "aurora-mysql",
        tag: "my",
    },
    Engine {
        engine: "aurora-postgresql",
        tag: "pg",
    },
];

/// One feature-name row: the value the association names, and which engines publish it.
struct Feature {
    case: &'static str,
    /// The `FeatureName` the association names — `None` for the cluster-wide association,
    /// which names none and reports none.
    feature: Option<&'static str>,
    /// Which engines of [`ENGINES`] publish it, by `Engine::engine`.
    published_by: &'static [&'static str],
}

/// The feature-name table. Source for every value: the `SupportedFeatureNames` this service
/// publishes through `DescribeDBEngineVersions` — the Aurora MySQL versions publish the Aurora
/// machine-learning integrations and no S3 feature, the Aurora PostgreSQL versions those plus
/// the `aws_s3` extension's import and export.
///
/// Only the rows an engine PUBLISHES are driven here: what a feature name outside that list is
/// refused with is the subject of `cluster_role_feature_names.rs` beside this suite, and this
/// one is about what the read-back reports for an association that was made.
const FEATURES: &[Feature] = &[
    Feature {
        case: "the S3 import feature",
        feature: Some("s3Import"),
        published_by: &["aurora-postgresql"],
    },
    Feature {
        case: "the S3 export feature",
        feature: Some("s3Export"),
        published_by: &["aurora-postgresql"],
    },
    Feature {
        case: "the Comprehend integration",
        feature: Some("Comprehend"),
        published_by: &["aurora-mysql", "aurora-postgresql"],
    },
    Feature {
        case: "the SageMaker integration",
        feature: Some("SageMaker"),
        published_by: &["aurora-mysql", "aurora-postgresql"],
    },
    Feature {
        case: "no feature name at all, the cluster-wide association",
        feature: None,
        published_by: &["aurora-mysql", "aurora-postgresql"],
    },
];

/// How a request REFERS to the cluster it reads back.
#[derive(Clone, Copy, Debug)]
enum Reference {
    /// The identifier as the cluster is stored under.
    Identifier,
    /// The same identifier in another case, which the member is not sensitive to.
    OtherCase,
    /// The cluster's ARN, the other form the member documents.
    Arn,
}

impl Reference {
    /// How this row is named in an assertion.
    fn case(self) -> &'static str {
        match self {
            Self::Identifier => "by its identifier",
            Self::OtherCase => "by its identifier in another case",
            Self::Arn => "by its ARN",
        }
    }

    /// The value `DBClusterIdentifier` carries for the cluster `identifier`.
    fn of(self, identifier: &str) -> String {
        match self {
            Self::Identifier => identifier.to_string(),
            Self::OtherCase => identifier.to_ascii_uppercase(),
            Self::Arn => cluster_arn(identifier),
        }
    }
}

/// Every reference form, each of which must answer the same cluster.
const REFERENCES: &[Reference] = &[
    Reference::Identifier,
    Reference::OtherCase,
    Reference::Arn,
];

/// `arn:aws:rds:<region>:<account>:cluster:<identifier>`, the ARN a DB cluster of [`REGION`]
/// reports and the other form a reference to it can take.
fn cluster_arn(identifier: &str) -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:{identifier}")
}

/// The sentence the modelled not-found fault carries: fixed text around the identifier the
/// reference named, spelled out here rather than read from the code under test.
fn not_found_sentence(identifier: &str) -> String {
    format!("DBCluster {identifier} not found.")
}

/// `CreateDBCluster` for one identifier of `engine`.
async fn create_cluster(
    router: &MultiServiceRouter,
    identifier: &str,
    engine: &str,
) -> (u16, String) {
    call(
        router,
        "CreateDBCluster",
        &[
            ("DBClusterIdentifier", identifier),
            ("Engine", engine),
        ],
    )
    .await
}

/// `AddRoleToDBCluster` / `RemoveRoleFromDBCluster` for one (cluster, role, feature), with
/// `FeatureName` left OUT where the row names none — the member is optional on both calls.
async fn role_call(
    router: &MultiServiceRouter,
    action: &str,
    identifier: &str,
    role_arn: &str,
    feature: Option<&str>,
) -> (u16, String) {
    let mut request: Vec<(&str, String)> = vec![
        ("DBClusterIdentifier", identifier.to_string()),
        ("RoleArn", role_arn.to_string()),
    ];
    if let Some(feature) = feature {
        request.push(("FeatureName", feature.to_string()));
    }
    call(router, action, &request).await
}

/// Poll `DescribeDBClusters` until the cluster reports [`AVAILABLE`] — the CONDITION an
/// association needs, read through a REPORTING call and nothing else.
async fn poll_until_available(router: &MultiServiceRouter, case: &str, identifier: &str) {
    let read = [("DBClusterIdentifier", identifier)];
    poll_until(
        case,
        &format!("the DB cluster {identifier} reaching {AVAILABLE}"),
        || call(router, "DescribeDBClusters", &read),
        |status, body| {
            status == 200
                && subtrees(body, "DBCluster")
                    .first()
                    .is_some_and(|cluster| text(cluster, "Status") == AVAILABLE)
        },
    )
    .await;
}

/// Read `identifier` back through `DescribeDBClusters` with `reference`, asserting the 200
/// envelope of that very cluster — never the not-found fault — and hand the envelope back.
///
/// The members asserted here are the ones the envelope answers whatever the cluster's
/// associations are: the identifier it is stored under (not the spelling the reference used),
/// the status it settled on, the engine it runs and its ARN.
async fn read_back(
    router: &MultiServiceRouter,
    case: &str,
    reference: Reference,
    identifier: &str,
    engine: &str,
) -> String {
    let named = reference.of(identifier);
    let case = format!("{case}, read {}", reference.case());
    let body = expect_ok(
        &case,
        call(
            router,
            "DescribeDBClusters",
            &[("DBClusterIdentifier", named.as_str())],
        )
        .await,
    );
    let envelope = the_cluster(&case, &body);
    for (member, expected) in [
        ("DBClusterIdentifier", identifier.to_string()),
        ("Status", AVAILABLE.to_string()),
        ("Engine", engine.to_string()),
        ("DBClusterArn", cluster_arn(identifier)),
    ] {
        let reported = text(&envelope, member);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected <{member}> {expected:?}, got {reported:?} in {envelope}"
        );
    }
    // The collection itself is always reported, so a client reads "no roles" off an empty
    // list rather than off a member that is missing.
    let lists = subtrees(&envelope, "AssociatedRoles");
    assert_eq!(
        lists.len(),
        1,
        "case {case:?}: expected exactly one <AssociatedRoles>, got {} in {envelope}",
        lists.len()
    );
    envelope
}

/// Whether `engine` publishes the row's feature name.
fn publishes(row: &Feature, engine: &str) -> bool {
    row.feature.is_none() || row.published_by.contains(&engine)
}

/// RULE: the read-back of a cluster a feature role was attached to — and then detached from —
/// answers that cluster's envelope with exactly the associations it holds, through every
/// reference form, and never the not-found fault.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_feature_role_is_observed_and_then_observed_gone_through_the_describe_read_back() {
    let (router, _engine) = emulator();

    // Both clusters are created before either is polled, so the spans their creates owe run
    // side by side.
    let clusters: Vec<(&Engine, String)> = ENGINES
        .iter()
        .map(|engine| (engine, format!("emu-frrb-{}", engine.tag)))
        .collect();
    for (engine, identifier) in &clusters {
        expect_ok(
            engine.engine,
            create_cluster(&router, identifier, engine.engine).await,
        );
    }

    // The FIRST read of a cluster the same session created already answers the envelope: the
    // identifier resolves from the create onwards, whatever status the cluster reports while
    // the clock still owes it a transition.
    for (engine, identifier) in &clusters {
        let case = format!("{} just created", engine.engine);
        let body = expect_ok(
            &case,
            call(
                &router,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", identifier.as_str())],
            )
            .await,
        );
        let envelope = the_cluster(&case, &body);
        let reported = text(&envelope, "DBClusterIdentifier");
        assert_eq!(
            reported, *identifier,
            "case {case:?}: expected the envelope of {identifier:?}, got {reported:?} in \
             {envelope}"
        );
        let roles = associated_roles(&envelope);
        assert!(
            roles.is_empty(),
            "case {case:?}: a cluster created with no role reports none, got {roles:?}"
        );
    }

    for (engine, identifier) in &clusters {
        poll_until_available(&router, engine.engine, identifier).await;
    }

    for (engine, identifier) in &clusters {
        for (index, row) in FEATURES.iter().enumerate() {
            if !publishes(row, engine.engine) {
                continue;
            }
            let case = format!("{}, {}", engine.engine, row.case);
            // One role per row: a DB cluster takes one association per ROLE, so each row
            // names a role of its own.
            let role_arn = role(
                &router,
                &format!("emu-frrb-{}-{index}", engine.tag),
                RDS_PRINCIPAL,
                None,
            )
            .await;

            expect_ok(
                &case,
                role_call(
                    &router,
                    "AddRoleToDBCluster",
                    identifier,
                    &role_arn,
                    row.feature,
                )
                .await,
            );

            // After the attachment every reference form answers the one cluster, carrying the
            // association that was just made and nothing else.
            let attached = (
                role_arn.clone(),
                row.feature.unwrap_or_default().to_string(),
                ACTIVE.to_string(),
            );
            for reference in REFERENCES {
                let envelope =
                    read_back(&router, &case, *reference, identifier, engine.engine).await;
                let roles = associated_roles(&envelope);
                assert_eq!(
                    roles,
                    vec![attached.clone()],
                    "case {case:?} ({}): expected the association {attached:?} to be the one \
                     reported, got {roles:?} in {envelope}",
                    reference.case()
                );
            }

            expect_ok(
                &case,
                role_call(
                    &router,
                    "RemoveRoleFromDBCluster",
                    identifier,
                    &role_arn,
                    row.feature,
                )
                .await,
            );

            // And after the detachment the same reads answer the same cluster with an EMPTY
            // list: the role is gone and the cluster is still there, which is the pair a
            // removal-confirmation poll has to be able to tell apart.
            for reference in REFERENCES {
                let envelope =
                    read_back(&router, &case, *reference, identifier, engine.engine).await;
                let roles = associated_roles(&envelope);
                assert!(
                    roles.is_empty(),
                    "case {case:?} ({}): expected no association after the removal, got \
                     {roles:?} in {envelope}",
                    reference.case()
                );
            }
        }
    }
}

/// One row of the not-found table: the reference a read carries and the identifier the fault
/// names it by.
struct AbsentRow {
    case: &'static str,
    /// The `DBClusterIdentifier` the read carries.
    named: &'static str,
    /// The Region the read is signed for.
    region: &'static str,
    /// The identifier the sentence names: the one the reference CARRIES, which an ARN form is
    /// reduced to and whose case is left as the request spelled it.
    reported: &'static str,
}

/// The cluster the regional row reads from the wrong Region.
const PRESENT_CLUSTER: &str = "emu-frrb-present";

/// The rows differ in the form the reference takes and in why it resolves to nothing: an
/// identifier no cluster carries, that identifier in another case, its ARN form, and the
/// identifier of a cluster that exists in ANOTHER Region than the read is signed for.
const ABSENT_ROWS: &[AbsentRow] = &[
    AbsentRow {
        case: "an identifier no cluster carries",
        named: "emu-frrb-absent",
        region: REGION,
        reported: "emu-frrb-absent",
    },
    AbsentRow {
        case: "the same identifier in another case",
        named: "EMU-FRRB-ABSENT",
        region: REGION,
        reported: "EMU-FRRB-ABSENT",
    },
    AbsentRow {
        case: "the ARN form of an identifier no cluster carries",
        named: "arn:aws:rds:us-west-2:000000000000:cluster:emu-frrb-absent",
        region: REGION,
        reported: "emu-frrb-absent",
    },
    AbsentRow {
        case: "an existing cluster read from another Region",
        named: PRESENT_CLUSTER,
        region: OTHER_REGION,
        reported: PRESENT_CLUSTER,
    },
];

/// RULE: the other side of the same rule — the modelled `DBClusterNotFoundFault` is answered
/// for a reference that names no cluster of the Region the read was signed for, and for
/// nothing else.
#[tokio::test]
async fn the_not_found_fault_is_answered_only_for_a_reference_that_names_no_cluster() {
    let (router, _engine) = emulator();
    let engine = "aurora-postgresql";
    expect_ok(
        PRESENT_CLUSTER,
        create_cluster(&router, PRESENT_CLUSTER, engine).await,
    );
    poll_until_available(&router, PRESENT_CLUSTER, PRESENT_CLUSTER).await;

    for row in ABSENT_ROWS {
        let body = expect_error(
            row.case,
            call_in(
                &router,
                row.region,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", row.named)],
            )
            .await,
            404,
            "DBClusterNotFoundFault",
        );
        let message = text(&body, "Message");
        let expected = not_found_sentence(row.reported);
        assert_eq!(
            message, expected,
            "case {:?}: expected the sentence {expected:?}, got {message:?}",
            row.case
        );
    }

    // And the cluster that IS there is still reported by the Region it belongs to, through
    // every reference form: a read that resolved to nothing changed nothing.
    for reference in REFERENCES {
        read_back(
            &router,
            "the cluster that is there",
            *reference,
            PRESENT_CLUSTER,
            engine,
        )
        .await;
    }
}
