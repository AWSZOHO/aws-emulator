// SPDX-License-Identifier: CC0-1.0

//! WHEN the database user `GetClusterCredentials$AutoCreate` promises comes into
//! existence: on the CONNECTION that presents the credential, never on the mint.
//!
//! The rule under test: `GetClusterCredentials` is a credential-issuing call —
//! `GetClusterCredentialsMessage$DbUser` states that for a user the database holds
//! none of "the command succeeds but the connection attempt will fail because the
//! user doesn't exist in the database", so the call itself writes no user — and
//! "create a database user with the name specified for the user named in DbUser if
//! one does not exist" is carried out by the first session that logs on with the
//! credential it minted. The user is then a user of the cluster's own database for
//! every front end of it: the catalog view of users a client reads through the
//! Data API reports it, under the name the control plane created it as.
//!
//! The class the rule generalises over is the `AutoCreate` the credential was
//! minted with, crossed with what the database already holds: a user it holds
//! none of and the admin user it has held from the start.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_engine_endpoint::{
    available_cluster, endpoint_of, postgres_login, Transport, MASTER_USER,
};
use crate::cluster_lifecycle::Emulator;
use crate::snapshot_data::query as data_api_query;

/// The cluster the cases run on.
const CLUSTER: &str = "auto-create-login";

/// The users the cluster's database reports, read through the catalog view a
/// client reads them from — the Data API's own surface onto the same database the
/// endpoint serves — as the admin user.
async fn database_users(emulator: &Emulator, case: &str) -> Vec<String> {
    let records = data_api_query(
        emulator,
        case,
        CLUSTER,
        state::DEFAULT_DB_NAME,
        "SELECT usename FROM pg_user ORDER BY usename",
    )
    .await;
    records
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    row[0]["stringValue"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_else(Vec::new)
}

/// Mint a credential for `db_user` and answer the user name and password it
/// reported.
async fn mint(
    emulator: &Emulator,
    case: &str,
    db_user: &str,
    auto_create: bool,
) -> (String, String) {
    let auto_create = auto_create.to_string();
    let answer = emulator
        .call(
            "GetClusterCredentials",
            &[
                ("ClusterIdentifier", CLUSTER),
                ("DbUser", db_user),
                ("DbName", state::DEFAULT_DB_NAME),
                ("AutoCreate", auto_create.as_str()),
            ],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the mint to be served, got {} with body {}",
        answer.status, answer.body
    );
    let reported = answer
        .text("DbUser")
        .unwrap_or_else(|| panic!("case {case}: expected a DbUser, got body {}", answer.body));
    let password = answer
        .text("DbPassword")
        .unwrap_or_else(|| panic!("case {case}: expected a DbPassword, got body {}", answer.body));
    (reported, password)
}

/// RULE: the mint writes no database user, and the session that logs on with an
/// auto-create credential is what creates one; a credential minted without
/// `AutoCreate` creates none, whatever the endpoint makes of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_connection_presenting_an_auto_create_credential_creates_the_user() {
    let emulator = Emulator::with_data_api();
    let described =
        available_cluster(&emulator, CLUSTER, &[("ClusterType", "single-node")]).await;
    let (address, port) = endpoint_of("the created cluster", &described);

    // The database holds exactly the admin user the create named.
    assert_eq!(
        database_users(&emulator, "a freshly created cluster").await,
        vec![MASTER_USER.to_string()],
        "case a freshly created cluster: expected its database to hold only the admin user"
    );

    // A mint for a user the database holds none of creates nothing at all.
    let created_user = "wireuser";
    let (reported, password) = mint(&emulator, "the auto-create mint", created_user, true).await;
    assert_eq!(
        reported,
        format!("{}{created_user}", state::AUTO_CREATED_DB_USER_PREFIX),
        "case the auto-create mint: expected the auto-create identity to be reported"
    );
    assert_eq!(
        database_users(&emulator, "after the auto-create mint").await,
        vec![MASTER_USER.to_string()],
        "case after the auto-create mint: expected the mint to have created no database user"
    );

    // The connection that presents it is what creates the user.
    let mut session = postgres_login(
        "the auto-create login",
        &emulator,
        &address,
        port,
        Transport::Tls,
        &reported,
        &password,
        Some(state::DEFAULT_DB_NAME),
    )
    .await
    .unwrap_or_else(|refusal| {
        panic!("case the auto-create login: the credential must be admitted, got {refusal:?}")
    });
    let whoami = session
        .query("SELECT current_user()")
        .await
        .unwrap_or_else(|refusal| {
            panic!("case the auto-create login: current_user() must run, got {refusal:?}")
        });
    assert_eq!(
        whoami.only(),
        Some(
            format!(
                "{}{created_user}",
                ::service_common::redshift_database_users::IAM_IDENTITY_DB_USER_PREFIX
            )
            .as_str()
        ),
        "case the auto-create login: expected the session to run as the identity's own database \
         user, got {whoami:?}"
    );
    let mut held = database_users(&emulator, "after the auto-create login").await;
    held.sort();
    let mut expected = vec![MASTER_USER.to_string(), created_user.to_string()];
    expected.sort();
    assert_eq!(
        held, expected,
        "case after the auto-create login: expected the connection to have created the user, \
         got {held:?}"
    );

    // A credential minted WITHOUT `AutoCreate` asks for no user to be created, so
    // none is — whatever the endpoint answers a credential whose user the database
    // holds none of.
    let absent_user = "plainuser";
    let (reported, password) = mint(&emulator, "the plain mint", absent_user, false).await;
    assert_eq!(
        reported,
        format!(
            "{}{absent_user}",
            ::service_common::redshift_database_users::IAM_IDENTITY_DB_USER_PREFIX
        ),
        "case the plain mint: expected the plain identity to be reported"
    );
    let _attempted = postgres_login(
        "the plain login",
        &emulator,
        &address,
        port,
        Transport::Tls,
        &reported,
        &password,
        Some(state::DEFAULT_DB_NAME),
    )
    .await;
    let held = database_users(&emulator, "after the plain login").await;
    assert!(
        !held.contains(&absent_user.to_string()),
        "case after the plain login: expected no database user to have been created, got {held:?}"
    );
}

/// RULE: a second connection with a credential for a user the database already
/// holds creates nothing and changes nothing — "if one does not exist" is the
/// whole of what `AutoCreate` does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_login_for_a_user_the_database_holds_creates_nothing() {
    let emulator = Emulator::with_data_api();
    let described =
        available_cluster(&emulator, CLUSTER, &[("ClusterType", "single-node")]).await;
    let (address, port) = endpoint_of("the created cluster", &described);

    for (case, db_user) in [
        ("the admin user the cluster was created with", MASTER_USER),
        ("the same admin user a second time", MASTER_USER),
    ] {
        let (reported, password) = mint(&emulator, case, db_user, true).await;
        let mut session = postgres_login(
            case,
            &emulator,
            &address,
            port,
            Transport::Tls,
            &reported,
            &password,
            Some(state::DEFAULT_DB_NAME),
        )
        .await
        .unwrap_or_else(|refusal| {
            panic!("case {case}: the credential must be admitted, got {refusal:?}")
        });
        let answered = session
            .query("SELECT 1")
            .await
            .unwrap_or_else(|refusal| panic!("case {case}: SELECT 1 must run, got {refusal:?}"));
        assert_eq!(
            answered.only(),
            Some("1"),
            "case {case}: expected the session to serve statements, got {answered:?}"
        );
        // The admin user is held under its own name; an auto-create credential
        // for it creates no second user beside it.
        let held = database_users(&emulator, case).await;
        assert_eq!(
            held,
            vec![MASTER_USER.to_string()],
            "case {case}: expected the database to hold only the admin user, got {held:?}"
        );
    }
}
