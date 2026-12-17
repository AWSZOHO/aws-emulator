// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that pin the ONE-WINNER rule of this service's creates: a
//! caller-chosen identifier is unique per account and Region, so when several callers race
//! on one identifier exactly ONE of them is admitted and every other is refused with that
//! resource's already-exists fault — whatever order they arrive in, and whichever door they
//! come through.
//!
//! The sibling suites assert the conflict one call at a time, where the second caller sees
//! the first caller's stored record. The axis here is the one they do not span: CONCURRENCY.
//! A create reads the identifier, then resolves other services' resources, binds the
//! resource's endpoint and mints its credentials before it stores anything, and those hops
//! are made with the store's guard released; without a claim taken in the same hold as the
//! reading, every racer reads the identifier as free and several are admitted.
//!
//! Each row of the table below races N callers on one identifier, over the awsQuery form
//! POST the sibling suites use and on a multi-threaded runtime so the calls really do
//! overlap. The rows span what the rule generalises over: the kind of resource the
//! identifier names (DB instance, DB cluster, DB proxy), the request's own shape (two
//! engines and two instance classes), the number of racers, and — in the last test — the
//! DOOR, with a restore and a create racing on ONE DB instance identifier.

use std::sync::Arc;
use std::time::Duration;

use service_com_amazonaws_rds_amazonrdsv19::state::{
    db_proxy_already_exists_message, DB_CLUSTER_ALREADY_EXISTS_MESSAGE,
    DB_INSTANCE_ALREADY_EXISTS_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, optional_text, subtrees};

/// The IAM role a created proxy is given, in the form `RoleArn` documents.
const PROXY_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/rds-proxy";

/// The subnet a created proxy listens in.
const PROXY_SUBNET_ID: &str = "subnet-0a1b2c3d";

/// The second subnet a proxy's placement needs beside it.
const SECOND_PROXY_SUBNET_ID: &str = "subnet-0e4f5a6b";

/// How many callers race on one identifier. Several widths, because the rule is one-of-N
/// for every N and not just for the pair.
const WIDTHS: [usize; 3] = [2, 3, 5];

/// What one call answered, reduced to what the rule fixes: the HTTP status, and the wire
/// error `<Code>` and `<Message>` where the call was refused (`None` on a success, which
/// carries neither). The envelope's request id is per-response and deliberately left out.
type Answer = (u16, Option<String>, Option<String>);

/// One row of the race table: the create under test, the member its identifier is carried
/// in, the rest of its request, the refusal every loser is owed, and how the resource is
/// read back.
struct Race {
    case: &'static str,
    action: &'static str,
    identifier_member: &'static str,
    members: &'static [(&'static str, &'static str)],
    /// The wire error `<Code>` of the already-exists fault this create models: the
    /// awsQueryError code the model binds to it.
    code: &'static str,
    /// Its `<Message>`, for the identifier the race is run on — fixed text for the DB
    /// instance and DB cluster faults, and a sentence naming the proxy for the proxy's.
    message: fn(&str) -> String,
    /// The report that reads the resource back, and the element the report carries exactly
    /// ONE of per resource it holds — the resource's own envelope where the report nests one
    /// (`DBInstance`, `DBCluster`), else the member carrying its name.
    read_action: &'static str,
    read_element: &'static str,
}

/// The rows raced below. Beyond the three kinds of identifier, the two DB instance rows
/// differ in the engine, the instance class and the storage they ask for, so the rule is
/// not read off one request shape.
const RACES: &[Race] = &[
    Race {
        case: "CreateDBInstance, a MySQL instance",
        action: "CreateDBInstance",
        identifier_member: "DBInstanceIdentifier",
        members: &[
            ("Engine", "mysql"),
            ("EngineVersion", "8.0"),
            ("DBInstanceClass", "db.t3.micro"),
            ("AllocatedStorage", "20"),
            ("MasterUsername", "emuadmin"),
            ("BackupRetentionPeriod", "0"),
        ],
        code: "DBInstanceAlreadyExists",
        message: instance_already_exists,
        read_action: "DescribeDBInstances",
        read_element: "DBInstance",
    },
    Race {
        case: "CreateDBInstance, an Oracle instance on a larger class",
        action: "CreateDBInstance",
        identifier_member: "DBInstanceIdentifier",
        members: &[
            ("Engine", "oracle-se2"),
            ("DBInstanceClass", "db.m5.large"),
            ("AllocatedStorage", "40"),
            ("MasterUsername", "emuadmin"),
        ],
        code: "DBInstanceAlreadyExists",
        message: instance_already_exists,
        read_action: "DescribeDBInstances",
        read_element: "DBInstance",
    },
    Race {
        case: "CreateDBCluster",
        action: "CreateDBCluster",
        identifier_member: "DBClusterIdentifier",
        members: &[
            ("Engine", "aurora-mysql"),
            ("MasterUsername", "emuadmin"),
            ("MasterUserPassword", "a-strong-password"),
        ],
        // `smithy_query(query="shape", shape="DBClusterAlreadyExistsFault")`: its
        // awsQueryError code, which is the fault's own name for this one.
        code: "DBClusterAlreadyExistsFault",
        message: cluster_already_exists,
        read_action: "DescribeDBClusters",
        read_element: "DBCluster",
    },
    Race {
        case: "CreateDBProxy",
        action: "CreateDBProxy",
        identifier_member: "DBProxyName",
        members: &[
            ("EngineFamily", "MYSQL"),
            ("RoleArn", PROXY_ROLE_ARN),
            ("VpcSubnetIds.member.1", PROXY_SUBNET_ID),
            ("VpcSubnetIds.member.2", SECOND_PROXY_SUBNET_ID),
            ("Auth.member.1.AuthScheme", "SECRETS"),
            ("Auth.member.1.IAMAuth", "DISABLED"),
        ],
        // `smithy_query(query="shape", shape="DBProxyAlreadyExistsFault")`: likewise.
        code: "DBProxyAlreadyExistsFault",
        message: db_proxy_already_exists_message,
        read_action: "DescribeDBProxies",
        read_element: "DBProxyName",
    },
];

/// The `<Message>` of `DBInstanceAlreadyExists`, which is fixed text for the error class.
fn instance_already_exists(_identifier: &str) -> String {
    DB_INSTANCE_ALREADY_EXISTS_MESSAGE.to_string()
}

/// The `<Message>` of `DBClusterAlreadyExists`, likewise fixed text.
fn cluster_already_exists(_identifier: &str) -> String {
    DB_CLUSTER_ALREADY_EXISTS_MESSAGE.to_string()
}

/// One call of `row` for `identifier`, as one of several in flight together.
async fn attempt(router: Arc<MultiServiceRouter>, row: &'static Race, identifier: String) -> Answer {
    let mut params: Vec<(&str, String)> = vec![(row.identifier_member, identifier)];
    params.extend(
        row.members
            .iter()
            .map(|(name, value)| (*name, (*value).to_string())),
    );
    answer(call(&router, row.action, &params).await)
}

/// What one response answered, as an [`Answer`].
fn answer(response: (u16, String)) -> Answer {
    let (status, body) = response;
    match status {
        200 => (status, None, None),
        _ => (
            status,
            optional_text(&body, "Code"),
            optional_text(&body, "Message"),
        ),
    }
}

/// How many resources `row`'s report holds for `identifier`.
async fn reported(router: &MultiServiceRouter, row: &Race, identifier: &str) -> usize {
    let body = expect_ok(
        row.case,
        call(
            router,
            row.read_action,
            &[(row.identifier_member, identifier)],
        )
        .await,
    );
    subtrees(&body, row.read_element).len()
}

/// Race `width` callers of `row` on one identifier and answer what each of them read.
async fn race(
    router: &Arc<MultiServiceRouter>,
    row: &'static Race,
    identifier: &str,
    width: usize,
) -> Vec<Answer> {
    let tasks: Vec<_> = (0..width)
        .map(|_| {
            tokio::spawn(attempt(
                Arc::clone(router),
                row,
                identifier.to_string(),
            ))
        })
        .collect();
    let mut answers = Vec::with_capacity(width);
    for task in tasks {
        answers.push(task.await.expect("the create ran to completion"));
    }
    answers
}

/// Of N concurrent creates of one identifier exactly one is admitted; every other reads
/// HTTP 400 with the already-exists code and message of that resource; the identifier then
/// names exactly ONE resource; and a further create of it, served on its own, reads the
/// very same refusal.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_creates_of_one_identifier_admit_exactly_one() {
    let router = Arc::new(emulator());

    for (index, row) in RACES.iter().enumerate() {
        for width in WIDTHS {
            let identifier = format!("emu-race-{index}-of-{width}");
            let expected_refusal = (
                400u16,
                Some(row.code.to_string()),
                Some((row.message)(&identifier)),
            );

            let answers = race(&router, row, &identifier, width).await;
            let winners = answers.iter().filter(|(status, ..)| *status == 200).count();
            assert_eq!(
                winners, 1,
                "case {:?} with {width} racers: expected exactly 1 winner, got {winners} \
                 in {answers:?}",
                row.case
            );
            for (caller, actual) in answers.iter().enumerate() {
                if actual.0 == 200 {
                    continue;
                }
                assert_eq!(
                    actual, &expected_refusal,
                    "case {:?} with {width} racers, caller {caller}: expected the \
                     already-exists refusal, got {actual:?}",
                    row.case
                );
            }

            let held = reported(&router, row, &identifier).await;
            assert_eq!(
                held, 1,
                "case {:?} with {width} racers: expected the identifier to name exactly 1 \
                 resource, got {held}",
                row.case
            );

            // The sequential control: the race settled, so a further create of the same
            // identifier reads the same refusal as the losers did.
            let after = attempt(Arc::clone(&router), row, identifier.clone()).await;
            assert_eq!(
                after, expected_refusal,
                "case {:?} with {width} racers: expected a later create of the same \
                 identifier to read the same refusal, got {after:?}",
                row.case
            );
        }
    }
}

/// How long a wait for a transition this service owes may take before the test gives up:
/// generous next to the span itself, so a loaded or slow machine does not fail the test.
const READY_DEADLINE: Duration = Duration::from_secs(120);

/// How long between two looks at a resource that is still coming up.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Look again until `is_ready` holds for the body `report` answers with, or
/// [`READY_DEADLINE`] passes.
async fn poll_until<F>(router: &MultiServiceRouter, case: &str, report: (&str, &str, &str), is_ready: F)
where
    F: Fn(&str) -> bool,
{
    let (action, member, value) = report;
    let deadline = tokio::time::Instant::now() + READY_DEADLINE;
    loop {
        let body = expect_ok(case, call(router, action, &[(member, value)]).await);
        if is_ready(&body) {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: {value} was still not ready when the deadline passed: {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The same rule across DOORS: a restore and a create racing on ONE DB instance identifier
/// still admit exactly one of them, because both hold the identifier to the same claim.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restore_and_a_create_racing_on_one_identifier_admit_exactly_one() {
    let router = Arc::new(emulator());
    let source = "emu-race-restore-src";
    let snapshot = "emu-race-restore-snap";
    let target = "emu-race-restore-target";

    expect_ok(
        "the source instance",
        call(
            &router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", source),
                ("Engine", "postgres"),
                ("DBInstanceClass", "db.t3.micro"),
                ("AllocatedStorage", "20"),
                ("MasterUsername", "emuadmin"),
            ],
        )
        .await,
    );
    poll_until(
        &router,
        "the source instance becomes available",
        ("DescribeDBInstances", "DBInstanceIdentifier", source),
        |body| optional_text(body, "DBInstanceStatus").as_deref() == Some("available"),
    )
    .await;
    expect_ok(
        "the snapshot of the source",
        call(
            &router,
            "CreateDBSnapshot",
            &[
                ("DBInstanceIdentifier", source),
                ("DBSnapshotIdentifier", snapshot),
            ],
        )
        .await,
    );
    poll_until(
        &router,
        "the snapshot becomes available",
        ("DescribeDBSnapshots", "DBSnapshotIdentifier", snapshot),
        |body| optional_text(body, "Status").as_deref() == Some("available"),
    )
    .await;

    // Two restores and two creates, all naming the one target identifier, in flight
    // together.
    let restore: Vec<(&str, String)> = vec![
        ("DBInstanceIdentifier", target.to_string()),
        ("DBSnapshotIdentifier", snapshot.to_string()),
    ];
    let create: Vec<(&str, String)> = vec![
        ("DBInstanceIdentifier", target.to_string()),
        ("Engine", "postgres".to_string()),
        ("DBInstanceClass", "db.t3.micro".to_string()),
        ("AllocatedStorage", "20".to_string()),
        ("MasterUsername", "emuadmin".to_string()),
    ];
    let callers: Vec<(&str, Vec<(&str, String)>)> = vec![
        ("RestoreDBInstanceFromDBSnapshot", restore.clone()),
        ("CreateDBInstance", create.clone()),
        ("RestoreDBInstanceFromDBSnapshot", restore),
        ("CreateDBInstance", create),
    ];
    let tasks: Vec<_> = callers
        .into_iter()
        .map(|(action, params)| {
            let router = Arc::clone(&router);
            tokio::spawn(async move { (action, answer(call(&router, action, &params).await)) })
        })
        .collect();

    let mut answers = Vec::with_capacity(tasks.len());
    for task in tasks {
        answers.push(task.await.expect("the call ran to completion"));
    }
    let winners = answers
        .iter()
        .filter(|(_, (status, ..))| *status == 200)
        .count();
    assert_eq!(
        winners, 1,
        "case a restore and a create racing on one identifier: expected exactly 1 winner, \
         got {winners} in {answers:?}"
    );
    for (action, actual) in &answers {
        if actual.0 == 200 {
            continue;
        }
        let expected = (
            400u16,
            Some("DBInstanceAlreadyExists".to_string()),
            Some(DB_INSTANCE_ALREADY_EXISTS_MESSAGE.to_string()),
        );
        assert_eq!(
            actual, &expected,
            "case {action}: expected the already-exists refusal, got {actual:?}"
        );
    }

    let body = expect_ok(
        "the target identifier after the race",
        call(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", target)],
        )
        .await,
    );
    let held = subtrees(&body, "DBInstance").len();
    assert_eq!(
        held, 1,
        "case the target identifier after the race: expected it to name exactly 1 DB \
         instance, got {held} in {body}"
    );
}
