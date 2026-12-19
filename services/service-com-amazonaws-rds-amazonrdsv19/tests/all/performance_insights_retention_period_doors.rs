// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the one value set `PerformanceInsightsRetentionPeriod` publishes,
//! asserted at EVERY door that takes the member.
//!
//! The rule under test: an operation that takes `PerformanceInsightsRetentionPeriod` holds
//! the value to the set the member publishes — `7`, `month * 31` for a month from 1 to 23,
//! and `731` — and refuses any other value with the modelled `InvalidParameterValue` (HTTP
//! 400) BEFORE anything is stored, so a refused create leaves no resource behind and a
//! refused modification leaves the resource's retention as it was; a value inside the set is
//! accepted and is what the resource reports from then on. The set does not depend on WHICH
//! door the value arrives at: a DB instance created outright, a DB instance created as a read
//! replica of another, a DB instance modified, and a DB cluster created or modified all take
//! the same values and refuse the same ones.
//!
//! The table spans what the rule generalises over: the doors above (two instance creates, an
//! instance modification, a cluster create and a cluster modification), and the values — each
//! published bound (`7` and `731`), a `month * 31` the member cites as an example (`341`), one
//! short of the floor (`6`), the `94` the member names as a period that "isn't valid", one
//! past the published maximum (`732`), and a multiple of 31 past the 23-month ceiling (`744`).
//! The doors that take the member on a RESTORE call the same check behind their own
//! snapshot/bucket fixtures; the five here are the ones this target can drive on its own.
//! `pending_modified_values.rs` asserts the value set at the plain instance create and the
//! instance modification; those two rows stay here as the control the other three doors are
//! compared against — the point of this suite is that the set does not vary BY door.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST carrying the SigV4 credential scope the
//! router keys on, and every assertion reads the XML the emulator answered with. Waiting is a
//! poll loop over a reporting call ([`crate::lifecycle_poll_loops::poll_until`]): nothing here
//! sleeps for a fixed span or asserts on how long the host took.
//!
//! Source of the value set and of the refusal:
//! `smithy_query(query="doc", shape="CreateDBInstanceReadReplicaMessage",
//! member="PerformanceInsightsRetentionPeriod")` — "Valid Values: 7; month * 31, where month
//! is a number of months from 1-23 …; 731" and "If you specify a retention period that isn't
//! valid, such as 94, Amazon RDS returns an error."

use smithy_server_runtime::MultiServiceRouter;

use crate::db_clusters::the_cluster;
use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, the_instance};
use crate::lifecycle_poll_loops::{poll_until, read_instance};

/// The periods inside the published set this suite names: both bounds and one of the
/// `month * 31` values the member cites as an example (11 months * 31).
const ACCEPTED_PERIODS: &[i32] = &[7, 341, 731];

/// The periods outside it: one short of the floor, the 94 the member itself names as invalid,
/// one past the published maximum, and 24 months * 31 — past the 23-month ceiling.
const REFUSED_PERIODS: &[i32] = &[6, 94, 732, 744];

/// The wire error a value outside the set is refused with.
const REFUSAL_STATUS: u16 = 400;
const REFUSAL_CODE: &str = "InvalidParameterValue";

/// The `<Code>` a report of an identifier that names nothing answers with, per resource.
const DB_INSTANCE_NOT_FOUND: &str = "DBInstanceNotFound";
const DB_CLUSTER_NOT_FOUND: &str = "DBClusterNotFoundFault";

/// The instance class, allocation and engines every resource below is ordered with.
const CLASS: &str = "db.t3.micro";
const STORAGE: &str = "20";
const INSTANCE_ENGINE: &str = "mysql";
const CLUSTER_ENGINE: &str = "aurora-mysql";

/// The master user the fixtures are created with, and its password: test credentials, and the
/// only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-42";

/// The instance a read replica below replicates. It keeps automated backups, because "its
/// backup retention period must be greater than 0" for a replica to be built from them.
const SOURCE_INSTANCE: &str = "emu-pi-door-source";

/// The instance and the cluster the modification doors name.
const MODIFIED_INSTANCE: &str = "emu-pi-door-instance";
const MODIFIED_CLUSTER: &str = "emu-pi-door-cluster";

/// The retention period those two are created with: a value inside the published set, so a
/// refusal has something to protect.
const FIXTURE_PERIOD: &str = "31";

/// The status a resource must be reported in before a modification of it is served.
const AVAILABLE: &str = "available";

/// One door that takes `PerformanceInsightsRetentionPeriod`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Door {
    CreateInstance,
    CreateReadReplica,
    ModifyInstance,
    CreateCluster,
    ModifyCluster,
}

impl Door {
    /// The case name this door is reported under.
    fn case(self) -> &'static str {
        match self {
            Self::CreateInstance => "CreateDBInstance",
            Self::CreateReadReplica => "CreateDBInstanceReadReplica",
            Self::ModifyInstance => "ModifyDBInstance",
            Self::CreateCluster => "CreateDBCluster",
            Self::ModifyCluster => "ModifyDBCluster",
        }
    }

    /// Whether this door reports a `<DBCluster>` rather than a `<DBInstance>`.
    fn is_cluster(self) -> bool {
        matches!(self, Self::CreateCluster | Self::ModifyCluster)
    }

    /// The identifier a CREATE door would mint for `tag`, or `None` for a door that modifies
    /// a resource that already exists.
    fn created_identifier(self, tag: &str) -> Option<String> {
        match self {
            Self::CreateInstance => Some(format!("emu-pi-new-{tag}")),
            Self::CreateReadReplica => Some(format!("emu-pi-replica-{tag}")),
            Self::CreateCluster => Some(format!("emu-pi-cluster-{tag}")),
            Self::ModifyInstance | Self::ModifyCluster => None,
        }
    }

    /// The identifier whose record this door's answer must be read back from.
    fn subject(self, tag: &str) -> String {
        match self {
            Self::ModifyInstance => MODIFIED_INSTANCE.to_string(),
            Self::ModifyCluster => MODIFIED_CLUSTER.to_string(),
            other => other
                .created_identifier(tag)
                .expect("every other door creates its own resource"),
        }
    }
}

/// Every door the rule is asserted at.
const DOORS: &[Door] = &[
    Door::CreateInstance,
    Door::CreateReadReplica,
    Door::ModifyInstance,
    Door::CreateCluster,
    Door::ModifyCluster,
];

/// `DescribeDBClusters` for one identifier, as the HTTP status and the body — the reporting
/// call a cluster poll loop makes.
async fn read_cluster(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", identifier)],
    )
    .await
}

/// Poll the resource `identifier` names until it reports `available`, so a modification of it
/// is served rather than refused for the state it is in.
async fn wait_until_available(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    cluster: bool,
) {
    if cluster {
        poll_until(
            case,
            &format!("{identifier} reaching {AVAILABLE}"),
            || read_cluster(router, identifier),
            |status, body| {
                status == 200
                    && optional_text(&the_cluster(case, body), "Status").as_deref()
                        == Some(AVAILABLE)
            },
        )
        .await;
    } else {
        poll_until(
            case,
            &format!("{identifier} reaching {AVAILABLE}"),
            || read_instance(router, identifier),
            |status, body| {
                status == 200
                    && optional_text(&the_instance(case, body), "DBInstanceStatus").as_deref()
                        == Some(AVAILABLE)
            },
        )
        .await;
    }
}

/// Name `period` at `door` and answer the `(status, body)` the emulator answered with.
async fn name_the_period(
    router: &MultiServiceRouter,
    door: Door,
    tag: &str,
    period: i32,
) -> (u16, String) {
    let on = "true".to_string();
    let retention = period.to_string();
    match door {
        Door::CreateInstance => {
            call(
                router,
                "CreateDBInstance",
                &[
                    (
                        "DBInstanceIdentifier",
                        door.created_identifier(tag).expect("a create door"),
                    ),
                    ("Engine", INSTANCE_ENGINE.to_string()),
                    ("DBInstanceClass", CLASS.to_string()),
                    ("AllocatedStorage", STORAGE.to_string()),
                    ("MasterUsername", MASTER_USER.to_string()),
                    ("MasterUserPassword", MASTER_PASSWORD.to_string()),
                    ("EnablePerformanceInsights", on),
                    ("PerformanceInsightsRetentionPeriod", retention),
                ],
            )
            .await
        }
        Door::CreateReadReplica => {
            wait_until_available(router, door.case(), SOURCE_INSTANCE, false).await;
            call(
                router,
                "CreateDBInstanceReadReplica",
                &[
                    (
                        "DBInstanceIdentifier",
                        door.created_identifier(tag).expect("a create door"),
                    ),
                    ("SourceDBInstanceIdentifier", SOURCE_INSTANCE.to_string()),
                    ("EnablePerformanceInsights", on),
                    ("PerformanceInsightsRetentionPeriod", retention),
                ],
            )
            .await
        }
        Door::ModifyInstance => {
            wait_until_available(router, door.case(), MODIFIED_INSTANCE, false).await;
            call(
                router,
                "ModifyDBInstance",
                &[
                    ("DBInstanceIdentifier", MODIFIED_INSTANCE.to_string()),
                    ("ApplyImmediately", "true".to_string()),
                    ("EnablePerformanceInsights", on),
                    ("PerformanceInsightsRetentionPeriod", retention),
                ],
            )
            .await
        }
        Door::CreateCluster => {
            call(
                router,
                "CreateDBCluster",
                &[
                    (
                        "DBClusterIdentifier",
                        door.created_identifier(tag).expect("a create door"),
                    ),
                    ("Engine", CLUSTER_ENGINE.to_string()),
                    ("MasterUsername", MASTER_USER.to_string()),
                    ("MasterUserPassword", MASTER_PASSWORD.to_string()),
                    ("EnablePerformanceInsights", on),
                    ("PerformanceInsightsRetentionPeriod", retention),
                ],
            )
            .await
        }
        Door::ModifyCluster => {
            wait_until_available(router, door.case(), MODIFIED_CLUSTER, true).await;
            call(
                router,
                "ModifyDBCluster",
                &[
                    ("DBClusterIdentifier", MODIFIED_CLUSTER.to_string()),
                    ("ApplyImmediately", "true".to_string()),
                    ("EnablePerformanceInsights", on),
                    ("PerformanceInsightsRetentionPeriod", retention),
                ],
            )
            .await
        }
    }
}

/// The `PerformanceInsightsRetentionPeriod` the resource `identifier` names reports now, read
/// back through the reporting call for its kind.
async fn reported_period(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    cluster: bool,
) -> Option<String> {
    let (status, body) = if cluster {
        read_cluster(router, identifier).await
    } else {
        read_instance(router, identifier).await
    };
    let body = expect_ok(case, (status, body));
    let envelope = if cluster {
        the_cluster(case, &body)
    } else {
        the_instance(case, &body)
    };
    optional_text(&envelope, "PerformanceInsightsRetentionPeriod")
}

/// Stand up the fixtures the read-replica and the modification doors name: a source instance
/// that keeps automated backups, an instance to modify, and a cluster to modify.
///
/// The two resources a modification names are created with Performance Insights ON and a
/// period inside the published set, so a refused modification has a value of its own to
/// leave alone rather than an absent member that a handler storing the refused period on the
/// NEXT call would also report.
async fn fixtures(router: &MultiServiceRouter) {
    expect_ok(
        "the source instance",
        call(
            router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", SOURCE_INSTANCE),
                ("Engine", INSTANCE_ENGINE),
                ("DBInstanceClass", CLASS),
                ("AllocatedStorage", STORAGE),
                ("MasterUsername", MASTER_USER),
                ("MasterUserPassword", MASTER_PASSWORD),
                ("BackupRetentionPeriod", "1"),
            ],
        )
        .await,
    );
    expect_ok(
        "the modified instance",
        call(
            router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", MODIFIED_INSTANCE),
                ("Engine", INSTANCE_ENGINE),
                ("DBInstanceClass", CLASS),
                ("AllocatedStorage", STORAGE),
                ("MasterUsername", MASTER_USER),
                ("MasterUserPassword", MASTER_PASSWORD),
                ("EnablePerformanceInsights", "true"),
                ("PerformanceInsightsRetentionPeriod", FIXTURE_PERIOD),
            ],
        )
        .await,
    );
    expect_ok(
        "the modified cluster",
        call(
            router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", MODIFIED_CLUSTER),
                ("Engine", CLUSTER_ENGINE),
                ("MasterUsername", MASTER_USER),
                ("MasterUserPassword", MASTER_PASSWORD),
                ("EnablePerformanceInsights", "true"),
                ("PerformanceInsightsRetentionPeriod", FIXTURE_PERIOD),
            ],
        )
        .await,
    );
}

#[tokio::test]
async fn every_door_takes_each_published_retention_period_and_reports_it() {
    let router = emulator();
    fixtures(&router).await;

    for door in DOORS {
        for period in ACCEPTED_PERIODS {
            let case = format!("{} naming {period}", door.case());
            let tag = format!("{}-{period}", if door.is_cluster() { "cl" } else { "in" });
            let answered = expect_ok(
                &case,
                name_the_period(&router, *door, &tag, *period).await,
            );
            let envelope = if door.is_cluster() {
                the_cluster(&case, &answered)
            } else {
                the_instance(&case, &answered)
            };

            // The answer carries the setting the request asked for …
            let enabled = optional_text(&envelope, "PerformanceInsightsEnabled");
            assert_eq!(
                enabled.as_deref(),
                Some("true"),
                "case {case:?}: expected the answer to report Performance Insights on, got \
                 {enabled:?} in {answered}"
            );
            let answered_period = optional_text(&envelope, "PerformanceInsightsRetentionPeriod");
            assert_eq!(
                answered_period.as_deref(),
                Some(period.to_string().as_str()),
                "case {case:?}: expected the answer to report the retention period \
                 {period:?} it was given, got {answered_period:?} in {answered}"
            );

            // … and so does a later report of the resource, so the value was STORED and not
            // merely echoed.
            let subject = door.subject(&tag);
            let read_back =
                reported_period(&router, &case, &subject, door.is_cluster()).await;
            assert_eq!(
                read_back.as_deref(),
                Some(period.to_string().as_str()),
                "case {case:?}: expected a report of {subject:?} to keep the retention period \
                 {period:?}, got {read_back:?}"
            );
        }
    }
}

#[tokio::test]
async fn every_door_refuses_a_retention_period_outside_the_published_values() {
    let router = emulator();
    fixtures(&router).await;

    for door in DOORS {
        for period in REFUSED_PERIODS {
            let case = format!("{} naming {period}", door.case());
            let tag = format!("{}-bad-{period}", if door.is_cluster() { "cl" } else { "in" });

            // What the resource a MODIFICATION names reports before the refused call: a
            // refusal must leave it exactly there.
            let before = match door {
                Door::ModifyInstance | Door::ModifyCluster => {
                    Some(reported_period(&router, &case, &door.subject(&tag), door.is_cluster()).await)
                }
                _ => None,
            };

            expect_error(
                &case,
                name_the_period(&router, *door, &tag, *period).await,
                REFUSAL_STATUS,
                REFUSAL_CODE,
            );

            match door.created_identifier(&tag) {
                // A refused CREATE stored nothing, so its identifier still names no
                // resource at all.
                Some(identifier) => {
                    let (code, answered) = if door.is_cluster() {
                        (DB_CLUSTER_NOT_FOUND, read_cluster(&router, &identifier).await)
                    } else {
                        (DB_INSTANCE_NOT_FOUND, read_instance(&router, &identifier).await)
                    };
                    expect_error(&case, answered, 404, code);
                }
                // A refused MODIFICATION changed nothing: the resource reports the retention
                // period it reported before the call.
                None => {
                    let after =
                        reported_period(&router, &case, &door.subject(&tag), door.is_cluster())
                            .await;
                    let before = before.expect("a modification door records what it had");
                    assert_eq!(
                        before.as_deref(),
                        Some(FIXTURE_PERIOD),
                        "case {case:?}: the resource a modification names must carry a period \
                         of its own for the refusal to leave alone, got {before:?}"
                    );
                    assert_eq!(
                        after, before,
                        "case {case:?}: a refused modification must leave the retention period \
                         at {before:?}, got {after:?}"
                    );
                }
            }
        }
    }
}
