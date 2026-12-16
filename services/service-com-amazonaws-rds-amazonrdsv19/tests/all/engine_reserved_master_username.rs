// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `MasterUsername` values a create is refused for BY ENGINE.
//!
//! The rule under test: `MasterUsername` states its constraints per engine — "Can't be a
//! reserved word for the chosen database engine"
//! (`smithy_query(query="doc",shape="CreateDBClusterMessage",member="MasterUsername")`) — so
//! the words a request may not take are read from the ENGINE the request names. Every engine
//! of this front door reserves the accounts Amazon RDS keeps for itself on the databases it
//! provisions, and an engine that administers its own databases under a service account of
//! its own reserves that name too, which its own catalogue states. A create naming one of its
//! engine's reserved words is refused with the Query API's `InvalidParameterValue` (HTTP 400)
//! and the sentence AWS words that class with — the fixed text `MasterUsername ` … ` cannot be
//! used as it is a reserved word used by the engine` around the username the request carried —
//! and, because the refusal is decided ahead of the record mint, the cluster it named exists
//! nowhere afterwards: a read answers the modelled not-found fault, and the DB subnet group
//! the cluster would have been placed in is still a group no database uses, so it deletes.
//!
//! The table spans what the rule generalises over: the ENGINE the create names (the document
//! engine, whose catalogue carries a service account of its own, and two engines whose
//! catalogue is the shared one), the reserved word (the document engine's own and the
//! RDS-managed accounts every engine holds), the spelling (as published and upper-cased, since
//! the engine holds the account whatever case a request spells it in) and a username no
//! catalogue reserves, which must still be accepted.
//!
//! Every call goes over the wire through the harness in `db_instances.rs`, so the assertions
//! read the XML the emulator itself answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, text, texts};

/// The error code Amazon RDS answers a parameter value its member does not accept with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// A master user password every row carries, so the refusal under test is the only one in
/// play: it satisfies the engines' documented password policy.
const PASSWORD: &str = "Emulator-Probe-1";

/// Two subnets in the 17-character id form: the smallest list a DB subnet group can be made of.
const TWO_SUBNETS: [&str; 2] = ["subnet-0123456789abcdef0", "subnet-0fedcba987654321f"];

/// The sentence this class is worded with, over the username the request carried.
fn reserved_wording(username: &str) -> String {
    format!("MasterUsername {username} cannot be used as it is a reserved word used by the engine")
}

/// `CreateDBCluster` with the members a cluster of `engine` needs plus the username under test.
async fn create_cluster(
    router: &MultiServiceRouter,
    identifier: &str,
    engine: &str,
    username: &str,
) -> (u16, String) {
    call(
        router,
        "CreateDBCluster",
        &[
            ("DBClusterIdentifier", identifier),
            ("Engine", engine),
            ("MasterUsername", username),
            ("MasterUserPassword", PASSWORD),
        ],
    )
    .await
}

/// `DescribeDBClusters` for one identifier.
async fn describe_cluster(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(router, "DescribeDBClusters", &[("DBClusterIdentifier", identifier)]).await
}

/// One row: the engine the create names, the username it asks for, and whether that engine
/// reserves it.
struct Row {
    case: &'static str,
    engine: &'static str,
    username: String,
    reserved: bool,
}

/// RULE: a reserved word of the engine the create names is refused and stores nothing, while
/// the same word on an engine that does not reserve it is accepted and read back.
#[tokio::test]
async fn a_reserved_master_username_is_read_from_the_engine_the_create_names() {
    let router = emulator();

    let rows: Vec<Row> = vec![
        Row {
            case: "the document engine's own service account",
            engine: "docdb",
            username: "serviceadmin".to_string(),
            reserved: true,
        },
        Row {
            case: "that account upper-cased",
            engine: "docdb",
            username: "SERVICEADMIN".to_string(),
            reserved: true,
        },
        Row {
            case: "that account in mixed case",
            engine: "docdb",
            username: "ServiceAdmin".to_string(),
            reserved: true,
        },
        Row {
            case: "an RDS-managed account on the document engine",
            engine: "docdb",
            username: "rdsadmin".to_string(),
            reserved: true,
        },
        Row {
            case: "the monitoring account on the document engine",
            engine: "docdb",
            username: "rdstopmgr".to_string(),
            reserved: true,
        },
        Row {
            case: "an RDS-managed account on an Aurora engine",
            engine: "aurora-postgresql",
            username: "rdsrepladmin".to_string(),
            reserved: true,
        },
        Row {
            case: "a username the document engine does not reserve",
            engine: "docdb",
            username: "docdbadmin".to_string(),
            reserved: false,
        },
        Row {
            case: "the document engine's service account on an Aurora engine, which does not \
                   reserve it",
            engine: "aurora-postgresql",
            username: "serviceadmin".to_string(),
            reserved: false,
        },
        Row {
            case: "the same on an Aurora MySQL engine",
            engine: "aurora-mysql",
            username: "serviceadmin".to_string(),
            reserved: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let identifier = format!("emu-reserved-engine-{index}");
        let case = format!(
            "{} ({} on {})",
            row.case, row.username, row.engine
        );
        let answered = create_cluster(&router, &identifier, row.engine, &row.username).await;

        if !row.reserved {
            let created = expect_ok(&case, answered);
            assert!(
                texts(&created, "MasterUsername").contains(&row.username),
                "case {case:?}: the cluster must report the master user it was created with, \
                 got {created}"
            );
            let described = expect_ok(&case, describe_cluster(&router, &identifier).await);
            assert!(
                texts(&described, "MasterUsername").contains(&row.username),
                "case {case:?}: the stored cluster must report its master user, got {described}"
            );
            continue;
        }

        let refused = expect_error(&case, answered, 400, INVALID_PARAMETER_VALUE);
        let message = text(&refused, "Message");
        assert_eq!(
            message,
            reserved_wording(&row.username),
            "case {case:?}: expected the reserved-word refusal naming the username, got \
             {message:?}"
        );
        assert_eq!(
            text(&refused, "Type"),
            "Sender",
            "case {case:?}: the refusal is the caller's, got {refused}"
        );

        // The refused create wrote nothing, so the identifier it named is answered with the
        // modelled not-found fault rather than reported as a cluster AWS would never have made.
        let missing = expect_error(
            &case,
            describe_cluster(&router, &identifier).await,
            404,
            "DBClusterNotFoundFault",
        );
        assert_eq!(
            text(&missing, "Message"),
            format!("DBCluster {identifier} not found."),
            "case {case:?}: expected the not-found fault naming the cluster, got {missing}"
        );
    }
}

/// RULE, downstream: because the refused create holds no resource, the DB subnet group it named
/// is a group no database uses — so the teardown of that group is a success, not an in-use
/// refusal.
#[tokio::test]
async fn a_refused_create_leaves_its_subnet_group_deletable() {
    let router = emulator();
    let group = "emu-reserved-engine-group";

    expect_ok(
        "the group the refused cluster names",
        call(
            &router,
            "CreateDBSubnetGroup",
            &[
                ("DBSubnetGroupName", group),
                ("DBSubnetGroupDescription", "reserved-username teardown"),
                ("SubnetIds.SubnetIdentifier.1", TWO_SUBNETS[0]),
                ("SubnetIds.SubnetIdentifier.2", TWO_SUBNETS[1]),
            ],
        )
        .await,
    );

    let identifier = "emu-reserved-engine-in-group";
    let refused = expect_error(
        "a create in that group naming a reserved word",
        call(
            &router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", identifier),
                ("Engine", "docdb"),
                ("MasterUsername", "serviceadmin"),
                ("MasterUserPassword", PASSWORD),
                ("DBSubnetGroupName", group),
            ],
        )
        .await,
        400,
        INVALID_PARAMETER_VALUE,
    );
    assert_eq!(
        text(&refused, "Message"),
        reserved_wording("serviceadmin"),
        "expected the reserved-word refusal, got {refused}"
    );

    // Nothing holds the group, so the delete is the empty-bodied success the model declares.
    let deleted = expect_ok(
        "the teardown of the group the refused create named",
        call(&router, "DeleteDBSubnetGroup", &[("DBSubnetGroupName", group)]).await,
    );
    assert!(
        deleted.contains("DeleteDBSubnetGroupResponse"),
        "expected the delete to answer its own envelope, got {deleted}"
    );

    // And the group is gone: a second delete reports the group the first one removed as absent.
    expect_error(
        "the group after its teardown",
        call(&router, "DeleteDBSubnetGroup", &[("DBSubnetGroupName", group)]).await,
        404,
        "DBSubnetGroupNotFoundFault",
    );
}
