// SPDX-License-Identifier: CC0-1.0

//! Which database users a data WAREHOUSE holds, and that EVERY database of it
//! answers for the same ones.
//!
//! The rule under test: a database user is a principal of the WAREHOUSE, not of
//! one of its databases — the admin account comes with the cluster
//! (`CreateCluster$MasterUsername`, "the user name associated with the admin
//! user account for the cluster") and a credential
//! `GetClusterCredentials$AutoCreate` mints creates one "if one does not exist"
//! on the cluster it was minted for — so a Data API request that authorizes as a
//! named `DbUser` ("the database user name … required when connecting to a
//! cluster as a database user and authenticating using temporary credentials",
//! `smithy_query(query="doc", shape="ExecuteStatementInput", member="DbUser")`)
//! connects as that user's cluster-local IAM identity whichever database of the
//! cluster it opens: a statement naming a user the cluster holds none of goes
//! terminal FAILED with the backend's own fatal line on every one of them, and
//! the catalog of users each of them reports is that one set.
//!
//! The class the rule generalises over is the DATABASE a request connects to,
//! crossed with the `DbUser` it names. The rows below differ along how the
//! database came to be (the one the cluster's own control plane provisioned it
//! with, and ones a `CREATE DATABASE` statement made), along the spelling of the
//! user name (as the control plane created it, under the prefix the credential
//! logs on under, folded to another case), along whether the cluster holds a
//! user for it at all, and along the KIND of warehouse — a warehouse whose users
//! this emulator knows nothing about decides nothing, which is the rule the rest
//! of this service follows for a fact it could not establish.

use serde_json::{json, Value};
use std::time::{Duration, Instant};

use crate::emulator::{Warehouses, ADMIN_USER};

/// The cluster every row runs on and the database its control plane provisioned
/// it with.
const CLUSTER: &str = "warehouse-users-cluster";
const HOME_DATABASE: &str = "homedb";

/// The databases a `CREATE DATABASE` statement makes on that cluster, named
/// differently from each other and from the provisioned one.
const CREATED_DATABASES: [&str; 2] = ["reporting_db", "analytics2"];

/// A statement that finishes at once and names the user it ran as, so a row that
/// connects proves it connected.
const SQL: &str = "SELECT current_user";

/// How long a submitted statement is given to reach a terminal status. Generous:
/// what ends the wait is the statement's own status, polled for, never the clock.
const TERMINAL_BUDGET: Duration = Duration::from_secs(60);

/// How long each look at a statement's status waits before the next.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The identifier the FIRST user of a database carries, which its catalog
/// reports as `usesysid` (`state::database_principals::FIRST_DATABASE_USER_ID`:
/// "Amazon Redshift numbers the first user created with a cluster 100").
const FIRST_USER_ID: i64 = 100;

/// One row of the user table: the `DbUser` a request names and whether the
/// cluster holds a user for it.
struct User {
    case: &'static str,
    db_user: &'static str,
    connects: bool,
}

/// The rows: every spelling of the one user the cluster holds, and names it
/// holds no user for.
const USERS: &[User] = &[
    User {
        case: "the admin user the cluster was created with",
        db_user: ADMIN_USER,
        connects: true,
    },
    User {
        case: "that same user under the prefix its credential logs on with",
        db_user: "IAM:awsuser",
        connects: true,
    },
    User {
        case: "that same user spelled in another case",
        db_user: "AWSUSER",
        connects: true,
    },
    User {
        case: "a user the cluster holds none of",
        db_user: "sim_absent_user",
        connects: false,
    },
    User {
        case: "a user the cluster holds none of, named under the login prefix",
        db_user: "IAM:sim_absent_user",
        connects: false,
    },
];

/// The identity a connection for `db_user` is made as: the one prefix every IAM
/// identity logs on under joined to the name, a name that already carries that
/// prefix included.
fn identity(db_user: &str) -> String {
    format!("IAM:{}", db_user.strip_prefix("IAM:").unwrap_or(db_user))
}

/// What a connection attempt for `db_user` ends with when the cluster holds no
/// user for it.
fn fatal_line(db_user: &str) -> String {
    format!("FATAL: user \"{}\" does not exist", identity(db_user))
}

/// Poll `id` until it reports a terminal status, and answer that record.
async fn terminal(warehouses: &Warehouses, case: &str, id: &Value) -> Value {
    let started = Instant::now();
    loop {
        let described = warehouses
            .data_ok("DescribeStatement", &json!({"Id": id}))
            .await;
        let status = described["Status"].as_str().unwrap_or_default().to_string();
        if ["FINISHED", "FAILED", "ABORTED"].contains(&status.as_str()) {
            return described;
        }
        assert!(
            started.elapsed() < TERMINAL_BUDGET,
            "case {case:?}: the statement reported {status:?} and never reached a terminal \
             status: {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Submit `sql` against `database` of the cluster as `db_user` and answer the
/// terminal record of the statement.
async fn run_as(
    warehouses: &Warehouses,
    case: &str,
    database: &str,
    db_user: &str,
    sql: &str,
) -> Value {
    let submitted = warehouses
        .data_ok(
            "ExecuteStatement",
            &json!({
                "ClusterIdentifier": CLUSTER,
                "Database": database,
                "DbUser": db_user,
                "Sql": sql,
            }),
        )
        .await;
    terminal(warehouses, case, &submitted["Id"]).await
}

/// The rows `pg_user` reports for `database`, as the admin user reads them:
/// each user's name beside the identifier its catalog gave it.
async fn catalog_users(warehouses: &Warehouses, case: &str, database: &str) -> Vec<(String, i64)> {
    let described = run_as(
        warehouses,
        case,
        database,
        ADMIN_USER,
        "SELECT usename, usesysid FROM pg_user ORDER BY usesysid",
    )
    .await;
    assert_eq!(
        described["Status"], "FINISHED",
        "case {case:?}: the catalog read must finish, got {described}"
    );
    let fetched = warehouses
        .data_ok("GetStatementResult", &json!({"Id": described["Id"]}))
        .await;
    fetched["Records"]
        .as_array()
        .map(|records| {
            records
                .iter()
                .map(|record| {
                    (
                        record[0]["stringValue"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                        record[1]["longValue"].as_i64().unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A cluster holding exactly the admin user it was created with, plus the
/// databases a statement creates on it.
async fn cluster() -> Warehouses {
    let warehouses = Warehouses::new();
    warehouses
        .create_cluster_with_database(CLUSTER, Some(HOME_DATABASE))
        .await;
    for created in CREATED_DATABASES {
        let described = run_as(
            &warehouses,
            "creating a database",
            HOME_DATABASE,
            ADMIN_USER,
            &format!("CREATE DATABASE {created}"),
        )
        .await;
        assert_eq!(
            described["Status"], "FINISHED",
            "case creating {created}: CREATE DATABASE must finish, got {described}"
        );
    }
    warehouses
}

/// RULE: every database of a cluster resolves a `DbUser` against the SAME set of
/// users — the cluster's — so a statement naming a user the cluster holds none
/// of reaches `FAILED` with the backend's fatal line whichever database it
/// names, and one naming a user it holds runs on every one of them.
#[tokio::test]
async fn every_database_of_a_cluster_answers_for_the_clusters_users() {
    let warehouses = cluster().await;

    let mut databases = vec![HOME_DATABASE];
    databases.extend(CREATED_DATABASES);

    for database in databases {
        for user in USERS {
            let case = format!("{} on {database}", user.case);
            let described = run_as(&warehouses, &case, database, user.db_user, SQL).await;
            if user.connects {
                assert_eq!(
                    described["Status"], "FINISHED",
                    "case {case:?}: a statement authenticating as a user the cluster holds must \
                     run, got {described}"
                );
                assert_eq!(
                    described["Error"], Value::Null,
                    "case {case:?}: a statement that ran reports no error, got {described}"
                );
            } else {
                assert_eq!(
                    described["Status"], "FAILED",
                    "case {case:?}: a statement authenticating as a user the cluster holds none \
                     of must fail, got {described}"
                );
                assert_eq!(
                    described["Error"],
                    json!(fatal_line(user.db_user)),
                    "case {case:?}: expected the fatal line {:?}, got {described}",
                    fatal_line(user.db_user)
                );
            }
        }
    }
}

/// RULE: the catalog of users every database of the cluster reports is that one
/// set — the admin account the cluster was created with, under the identifier
/// the warehouse gave it — whether the control plane provisioned the database or
/// a statement created it.
#[tokio::test]
async fn every_database_of_a_cluster_reports_the_clusters_catalog_of_users() {
    let warehouses = cluster().await;

    let mut databases = vec![HOME_DATABASE];
    databases.extend(CREATED_DATABASES);

    for database in databases {
        let case = format!("the catalog of users of {database}");
        assert_eq!(
            catalog_users(&warehouses, &case, database).await,
            vec![(ADMIN_USER.to_string(), FIRST_USER_ID)],
            "case {case:?}: every database of the cluster reports the cluster's own users"
        );
    }
}

/// RULE: nothing is decided from silence. A serverless workgroup publishes no
/// catalogue of database users to this service, so no database of one — the one
/// its namespace was created with or one a statement created — decides anything
/// about any user: a statement naming one runs as the user it names.
#[tokio::test]
async fn a_warehouse_whose_users_are_unknown_decides_nothing_for_any_of_its_databases() {
    let warehouses = Warehouses::new();
    let workgroup = "warehouse-users-workgroup";
    let created = "scratch_db";
    warehouses
        .create_workgroup_with_database(workgroup, Some(HOME_DATABASE))
        .await;

    for (case, database, sql) in [
        (
            "creating a database on the workgroup",
            HOME_DATABASE,
            format!("CREATE DATABASE {created}"),
        ),
        ("the provisioned database", HOME_DATABASE, SQL.to_string()),
        ("a created database", created, SQL.to_string()),
    ] {
        let submitted = warehouses
            .data_ok(
                "ExecuteStatement",
                &json!({
                    "WorkgroupName": workgroup,
                    "Database": database,
                    "DbUser": "sim_absent_user",
                    "Sql": sql,
                }),
            )
            .await;
        let described = terminal(&warehouses, case, &submitted["Id"]).await;
        assert_eq!(
            described["Status"], "FINISHED",
            "case {case:?}: a warehouse that published no users decides nothing, so the \
             statement must run, got {described}"
        );
    }
}
