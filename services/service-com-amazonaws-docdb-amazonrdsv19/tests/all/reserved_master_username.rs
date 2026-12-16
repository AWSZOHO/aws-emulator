// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `MasterUsername` values this engine's control plane reserves.
//!
//! The rule under test: `MasterUsername` states as its third constraint that it "Cannot be a
//! reserved word for the chosen database engine"
//! (`smithy_query(query="doc",shape="CreateDBClusterMessage",member="MasterUsername",
//! model_path="services/service-com-amazonaws-docdb-amazonrdsv19/smithy-model/com-amazonaws-docdb-amazonrdsv19.json")`).
//! The words this engine reserves are the accounts it already administers its own clusters
//! under, which the shared catalogue of the engine states, and a create naming one of them is
//! refused with the Query API's `InvalidParameterValue` (HTTP 400) and the sentence AWS words
//! that class with: the fixed text `MasterUsername ` … ` cannot be used as it is a reserved
//! word used by the engine` around the username the request carried. The refusal is decided
//! ahead of the record mint, so the cluster the request named exists nowhere afterwards: a
//! read of it answers the modelled not-found fault rather than reporting a cluster whose
//! master credential the engine would never have accepted.
//!
//! The table spans what the rule generalises over: each account the engine holds (its own
//! service administrator and the managed accounts beside it), each in more than one spelling
//! (the engine holds the account whatever case a request spells it in), and a username the
//! engine reserves nothing under, which must still be accepted and read back.
//!
//! Every call goes over the wire through the harness in `cluster_lifecycle.rs`, so the
//! assertions read the XML the emulator itself answered with.

use crate::cluster_lifecycle::{error_code, text, texts, Docdb};

/// A master user password every row carries, so the refusal under test is the only one in
/// play: it satisfies the member's documented policy.
const PASSWORD: &str = "a-Secret-99";

/// The sentence this class is worded with, over the username the request carried.
fn reserved_wording(username: &str) -> String {
    format!("MasterUsername {username} cannot be used as it is a reserved word used by the engine")
}

/// One row: the username the create asks for, and whether the engine reserves it.
struct Row {
    case: &'static str,
    username: &'static str,
    reserved: bool,
}

/// RULE: a master username the engine already administers a cluster under is refused and
/// stores nothing; one it does not is created and reports that username back.
#[tokio::test]
async fn a_reserved_master_username_is_refused_and_creates_nothing() {
    let docdb = Docdb::new();

    let rows: [Row; 7] = [
        Row {
            case: "the engine's own service administrator",
            username: "serviceadmin",
            reserved: true,
        },
        Row {
            case: "that account upper-cased",
            username: "SERVICEADMIN",
            reserved: true,
        },
        Row {
            case: "that account in mixed case",
            username: "ServiceAdmin",
            reserved: true,
        },
        Row {
            case: "the managed superuser the engine family keeps",
            username: "rdsadmin",
            reserved: true,
        },
        Row {
            case: "the replication account beside it",
            username: "rdsrepladmin",
            reserved: true,
        },
        Row {
            case: "the monitoring account beside it, upper-cased",
            username: "RDSTOPMGR",
            reserved: true,
        },
        Row {
            case: "a username the engine reserves nothing under",
            username: "docdbadmin",
            reserved: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let identifier = format!("emu-reserved-user-{index}");
        let case = format!("{} ({})", row.case, row.username);
        let params = [
            ("DBClusterIdentifier", identifier.as_str()),
            ("Engine", "docdb"),
            ("MasterUsername", row.username),
            ("MasterUserPassword", PASSWORD),
        ];
        let reply = docdb.call("CreateDBCluster", &params).await;

        if !row.reserved {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the create to be served, got {} with {}",
                reply.status, reply.xml
            );
            assert!(
                texts(&reply.xml, "MasterUsername").contains(&row.username.to_string()),
                "case {case:?}: the cluster must report the master user it was created with, \
                 got {}",
                reply.xml
            );
            let described = docdb
                .ok(
                    &case,
                    "DescribeDBClusters",
                    &[("DBClusterIdentifier", identifier.as_str())],
                )
                .await;
            assert!(
                texts(&described, "MasterUsername").contains(&row.username.to_string()),
                "case {case:?}: the stored cluster must report its master user, got {described}"
            );
            continue;
        }

        assert_eq!(
            (reply.status, error_code(&reply.xml).as_str()),
            (400, "InvalidParameterValue"),
            "case {case:?}: expected the reserved-word refusal, got {} with {}",
            reply.status,
            reply.xml
        );
        let message = text(&reply.xml, "Message");
        assert_eq!(
            message,
            reserved_wording(row.username),
            "case {case:?}: expected the sentence naming the username, got {message:?}"
        );

        // The refused create wrote nothing, so the identifier it named resolves to no cluster.
        let read_back = docdb
            .call(
                "DescribeDBClusters",
                &[("DBClusterIdentifier", identifier.as_str())],
            )
            .await;
        assert_eq!(
            (read_back.status, error_code(&read_back.xml).as_str()),
            (404, "DBClusterNotFoundFault"),
            "case {case:?}: expected the refused cluster to be absent, got {} with {}",
            read_back.status,
            read_back.xml
        );
    }
}
