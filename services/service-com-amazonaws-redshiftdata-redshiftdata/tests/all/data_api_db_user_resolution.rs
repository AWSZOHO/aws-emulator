// SPDX-License-Identifier: CC0-1.0

//! Which DATABASE USER a Data API request authenticates as, and what becomes of a
//! request naming one the warehouse's database holds none of.
//!
//! The rule under test: a request that authorizes with temporary credentials as a
//! named `DbUser` — "the database user name … required when connecting to a
//! cluster as a database user and authenticating using temporary credentials"
//! (`smithy_query(query="doc", shape="ExecuteStatementInput", member="DbUser")`)
//! — connects as that user's cluster-local IAM identity, and a credential for a
//! user the warehouse's database holds none of opens NO connection:
//! `GetClusterCredentials$DbUser` states it exactly, "if a database user matching
//! the value for DbUser doesn't exist and Autocreate is False, then the command
//! succeeds but the connection attempt will fail because the user doesn't exist in
//! the database". So a submission is accepted and its statement then FAILS with
//! the backend's own fatal line naming that identity, and a catalogue read — which
//! answers inside one call — is refused with that same line, exactly as each is
//! answered for a database the warehouse holds none of.
//!
//! The class the rule generalises over is the `DbUser` a request names, crossed
//! with the users the warehouse's database holds and with the surface the request
//! reaches it through. The rows below differ along the spelling of the name (as
//! the control plane created it, under the prefix the credential logs on under,
//! folded to another case), along whether the database holds a user for it at
//! all, along the operation, and along the KIND of warehouse — a warehouse whose
//! users this emulator knows nothing about decides nothing, which is the rule the
//! rest of this service follows for a fact it could not establish.

use serde_json::{json, Value};
use std::time::{Duration, Instant};

use crate::emulator::{error_code, Warehouses, ADMIN_USER};

/// The cluster every row runs on, and the database it is created with.
const CLUSTER: &str = "db-user-cluster";
const DATABASE: &str = "devdb";

/// A statement that finishes at once and names the user it ran as, so a row that
/// connects proves it connected.
const SQL: &str = "SELECT current_user";

/// How long a submitted statement is given to reach a terminal status. Generous:
/// what ends the wait is the statement's own status, polled for, and never the
/// clock.
const TERMINAL_BUDGET: Duration = Duration::from_secs(60);

/// How long each look at a statement's status waits before the next.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One row of the identity table: the `DbUser` a request names (`None` for a
/// request that names none at all) and whether the warehouse's database holds a
/// user for it.
struct Row {
    case: &'static str,
    db_user: Option<&'static str>,
    connects: bool,
}

/// The rows: every spelling of the one user the database holds, and names it
/// holds no user for.
const ROWS: &[Row] = &[
    Row {
        case: "the admin user the cluster was created with",
        db_user: Some(ADMIN_USER),
        connects: true,
    },
    Row {
        case: "that same user under the prefix its credential logs on with",
        db_user: Some("IAM:awsuser"),
        connects: true,
    },
    Row {
        case: "that same user spelled in another case",
        db_user: Some("AWSUser"),
        connects: true,
    },
    Row {
        case: "a request that names no database user at all",
        db_user: None,
        connects: true,
    },
    Row {
        case: "a user the database holds none of",
        db_user: Some("sim_tempuser"),
        connects: false,
    },
    Row {
        case: "a user the database holds none of, named under the login prefix",
        db_user: Some("IAM:sim_tempuser"),
        connects: false,
    },
    Row {
        case: "a name one character away from the user the database holds",
        db_user: Some("awsuser1"),
        connects: false,
    },
    Row {
        case: "a user name carrying the punctuation a database user name may carry",
        db_user: Some("Loader.Service+1@example-corp"),
        connects: false,
    },
];

/// The identity the connection for `db_user` is made as, which is what a fatal
/// line about it names: the plain `IAM:` prefix joined to the name, a name that
/// already carries that prefix included.
fn identity(db_user: &str) -> String {
    format!("IAM:{}", db_user.strip_prefix("IAM:").unwrap_or(db_user))
}

/// What a connection attempt for `db_user` ends with when the database holds no
/// user for it.
fn fatal_line(db_user: &str) -> String {
    format!("FATAL: user \"{}\" does not exist", identity(db_user))
}

/// The connection members one row's request carries.
fn connect(row: &Row) -> Value {
    let mut request = json!({"ClusterIdentifier": CLUSTER, "Database": DATABASE});
    if let Some(db_user) = row.db_user {
        request["DbUser"] = json!(db_user);
    }
    request
}

/// A cluster whose database holds exactly the admin user it was created with.
async fn cluster() -> Warehouses {
    let warehouses = Warehouses::new();
    warehouses
        .create_cluster_with_database(CLUSTER, Some(DATABASE))
        .await;
    warehouses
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

/// RULE: a submitted statement is ACCEPTED whatever `DbUser` it names, and runs
/// only when the warehouse's database holds a user for the identity that `DbUser`
/// connects as — otherwise it reaches `FAILED` carrying the backend's fatal line
/// for that identity.
#[tokio::test]
async fn a_statement_runs_only_as_a_user_the_database_holds() {
    let warehouses = cluster().await;

    for row in ROWS {
        let case = row.case;
        let mut request = connect(row);
        request["Sql"] = json!(SQL);
        // Every row is ACCEPTED: the connection is made when the statement runs,
        // so nothing about the user is a synchronous refusal.
        let submitted = warehouses.data_ok("ExecuteStatement", &request).await;
        let described = terminal(&warehouses, case, &submitted["Id"]).await;

        if row.connects {
            assert_eq!(
                described["Status"], "FINISHED",
                "case {case:?}: a statement authenticating as a user the database holds must \
                 run, got {described}"
            );
            assert_eq!(
                described["Error"], Value::Null,
                "case {case:?}: a statement that ran reports no error, got {described}"
            );
        } else {
            let db_user = row.db_user.unwrap_or_default();
            assert_eq!(
                described["Status"], "FAILED",
                "case {case:?}: a statement authenticating as a user the database holds none \
                 of must fail, got {described}"
            );
            assert_eq!(
                described["Error"],
                json!(fatal_line(db_user)),
                "case {case:?}: expected the fatal line {:?}, got {described}",
                fatal_line(db_user)
            );
        }
    }
}

/// RULE: the same resolution decides every surface that CONNECTS — a batch of
/// statements fails exactly as one statement does, and each catalogue reader,
/// which answers inside its own call, is refused with that same fatal line as an
/// invalid request.
#[tokio::test]
async fn every_surface_that_connects_resolves_the_db_user_the_same_way() {
    let warehouses = cluster().await;
    let absent = "sim_tempuser";

    // The batch: accepted, then failed, with the fatal line of the identity it
    // would have connected as.
    for (case, db_user, finishes) in [
        ("a batch as the user the database holds", ADMIN_USER, true),
        ("a batch as a user it holds none of", absent, false),
    ] {
        let submitted = warehouses
            .data_ok(
                "BatchExecuteStatement",
                &json!({
                    "ClusterIdentifier": CLUSTER,
                    "Database": DATABASE,
                    "DbUser": db_user,
                    "Sqls": [SQL, "SELECT 1"],
                }),
            )
            .await;
        let described = terminal(&warehouses, case, &submitted["Id"]).await;
        let expected = if finishes { "FINISHED" } else { "FAILED" };
        assert_eq!(
            described["Status"], expected,
            "case {case:?}: expected {expected}, got {described}"
        );
        if !finishes {
            // A batch reports its parent failure as the sub-queries that failed,
            // and each sub-statement carries the connection's own fatal line.
            let sub_errors: Vec<Value> = described["SubStatements"]
                .as_array()
                .map(|statements| {
                    statements
                        .iter()
                        .map(|statement| statement["Error"].clone())
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                sub_errors,
                vec![json!(fatal_line(db_user)); 2],
                "case {case:?}: expected every statement of the batch to carry the fatal line \
                 {:?}, got {described}",
                fatal_line(db_user)
            );
        }
    }

    // The catalogue readers: each is served for the user the database holds and
    // refused for one it does not.
    for (operation, extra) in [
        ("ListDatabases", json!({})),
        ("ListSchemas", json!({})),
        ("ListTables", json!({})),
        ("DescribeTable", json!({"Table": "any_table"})),
    ] {
        for (case, db_user, served) in [
            ("the user the database holds", ADMIN_USER, true),
            ("a user it holds none of", absent, false),
        ] {
            let mut request = json!({
                "ClusterIdentifier": CLUSTER,
                "Database": DATABASE,
                "DbUser": db_user,
            });
            if let Some(members) = extra.as_object() {
                for (member, value) in members {
                    request[member] = value.clone();
                }
            }
            let (status, response) = warehouses.data(operation, &request).await;
            if served {
                assert_eq!(
                    status, 200,
                    "case {operation} as {case:?}: expected 200, got {status} {response}"
                );
            } else {
                assert_eq!(
                    status, 400,
                    "case {operation} as {case:?}: expected 400, got {status} {response}"
                );
                assert_eq!(
                    error_code(&response),
                    "ValidationException",
                    "case {operation} as {case:?}: expected a ValidationException, got {response}"
                );
                assert_eq!(
                    response["Message"],
                    json!(fatal_line(db_user)),
                    "case {operation} as {case:?}: expected the fatal line {:?}, got {response}",
                    fatal_line(db_user)
                );
            }
        }
    }
}

/// RULE: minting a credential creates no database user — the user
/// `GetClusterCredentials$AutoCreate` promises appears only once a connection
/// presents that credential — and a connection that failed because the user does
/// not exist creates none either. A warehouse whose users this emulator knows
/// nothing about decides nothing: its statements run as the user they name.
#[tokio::test]
async fn a_minted_credential_adds_no_user_and_an_unknown_warehouse_decides_nothing() {
    let warehouses = cluster().await;
    let minted_for = "sim_minted_user";

    // Before the mint, the database holds no user of that name under any prefix.
    assert_eq!(
        users_like(&warehouses, "before the mint", minted_for).await,
        Vec::<String>::new(),
        "case before the mint: expected the database to hold no user for {minted_for:?}"
    );

    // A mint with AutoCreate issues the credential and writes no user, so a
    // statement run as that user still fails.
    let (status, body) = warehouses
        .redshift_query(format!(
            "Action=GetClusterCredentials&Version=2012-12-01&ClusterIdentifier={CLUSTER}\
             &DbUser={minted_for}&DbName={DATABASE}&AutoCreate=true&DurationSeconds=900"
        ))
        .await;
    assert_eq!(
        status, 200,
        "case the mint: expected 200, got {status} {body}"
    );
    assert!(
        body.contains(&format!("IAMA:{minted_for}")),
        "case the mint: expected the auto-create identity to be reported, got {body}"
    );

    let submitted = warehouses
        .data_ok(
            "ExecuteStatement",
            &json!({
                "ClusterIdentifier": CLUSTER,
                "Database": DATABASE,
                "DbUser": minted_for,
                "Sql": SQL,
            }),
        )
        .await;
    let described = terminal(&warehouses, "after the mint", &submitted["Id"]).await;
    assert_eq!(
        described["Status"], "FAILED",
        "case after the mint: a mint creates no database user, so the statement must still \
         fail, got {described}"
    );
    assert_eq!(
        described["Error"],
        json!(fatal_line(minted_for)),
        "case after the mint: expected the fatal line {:?}, got {described}",
        fatal_line(minted_for)
    );

    // Neither the mint nor the connection that failed put a user in the
    // database's catalog of users.
    assert_eq!(
        users_like(&warehouses, "after the mint", minted_for).await,
        Vec::<String>::new(),
        "case after the mint: expected the database to hold no user for {minted_for:?}"
    );

    // A serverless workgroup publishes no catalogue of database users to this
    // service, so nothing is decided about any user of it: a statement naming a
    // user runs as that user.
    let workgroup = "db-user-workgroup";
    warehouses
        .create_workgroup_with_database(workgroup, Some(DATABASE))
        .await;
    let submitted = warehouses
        .data_ok(
            "ExecuteStatement",
            &json!({
                "WorkgroupName": workgroup,
                "Database": DATABASE,
                "DbUser": minted_for,
                "Sql": SQL,
            }),
        )
        .await;
    let described = terminal(&warehouses, "a warehouse whose users are unknown", &submitted["Id"])
        .await;
    assert_eq!(
        described["Status"], "FINISHED",
        "case a warehouse whose users are unknown: nothing is decided from silence, so the \
         statement must run, got {described}"
    );
}

/// The users the cluster's database holds whose name ends in `name`, read through
/// the catalog view a client reads them from, as the admin user.
async fn users_like(warehouses: &Warehouses, case: &str, name: &str) -> Vec<String> {
    let submitted = warehouses
        .data_ok(
            "ExecuteStatement",
            &json!({
                "ClusterIdentifier": CLUSTER,
                "Database": DATABASE,
                "DbUser": ADMIN_USER,
                "Sql": format!("SELECT usename FROM pg_user WHERE usename LIKE '%{name}'"),
            }),
        )
        .await;
    let described = terminal(warehouses, case, &submitted["Id"]).await;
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
                    record[0]["stringValue"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}
