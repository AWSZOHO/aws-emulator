// SPDX-License-Identifier: CC0-1.0

//! The FAILOVER ORDER an `AWS::RDS::DBInstance` declares in an Aurora stack, read back through
//! Amazon RDS's own `DescribeDBInstances`.
//!
//! RULE under test: **`PromotionTier` is "the order of priority in which an Aurora Replica is
//! promoted to the primary instance after a failure of the existing primary instance", so every
//! DB instance that belongs to a DB cluster reports one — the value the create or the
//! modification that set it carried, and the documented default where neither named one — and it
//! reports it whoever made that call, a client of the API directly or a stack deploying the
//! declared property.** The member is on the create (`CreateDBInstance`) and on the in-place
//! modification (`ModifyDBInstance`) alike, so a declaration that states it is deployed by the
//! first and a revision of it by the second, and the one value a client reads is Amazon RDS's own
//! answer in both the instance's `DBInstance` record and the cluster's `DBClusterMember` entry for
//! it (`smithy_query(query="shape", shape="DBInstance")`).
//!
//! Why it matters: failover priority is a value clients READ BACK — a drift read, a
//! failover-ordering audit, any template round-trip asks the service what tier an instance sits
//! in — so an answer that omits the member tells them the declaration was lost, and a client that
//! indexes the member crashes rather than seeing what it configured.
//!
//! The rows differ along what the rule generalises over: whether the property is declared at all
//! (the row that declares none must take the documented default), each published bound of the
//! value ("Valid Values: 0 - 15"), one tier in between, and both FORMS a template may write an
//! integer property in — a JSON number and the string spelling of it. The same table is then
//! re-declared with every row moved to another tier, in both forms again, which the update
//! applies IN PLACE: each instance keeps the identity the stack published for it and reports the
//! order the new declaration states.
//!
//! Every row's instance is a member of ONE cluster in ONE stack, so a single `CreateStack` and a
//! single `UpdateStack` exercise them all, and each read is taken by the identifier that
//! deployment published.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{physical_resource_id, stack_event_reasons};
use crate::stack_lifecycle::{
    call, create_stack, member, rds, router, settled_stack, xml_blocks, xml_text, REGION,
};

/// The stack every row is deployed in, and the prefix its resources are identified under.
const STACK: &str = "cfn-rds-member-failover-order";

/// The logical id of the cluster the declared members join, and the identifier it is deployed
/// under.
const CLUSTER_LOGICAL_ID: &str = "Cluster";
const CLUSTER: &str = "cfn-failover-order-cluster";

/// The engine the cluster and its members run, and the class an Aurora Serverless v2 member is
/// provisioned with.
const ENGINE: &str = "aurora-postgresql";
const MEMBER_CLASS: &str = "db.serverless";

/// The master user the declared cluster carries — a test credential, and the only place in this
/// suite one appears.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// The order an instance whose call named none sits in: `CreateDBInstanceMessage$PromotionTier`
/// — "Default: `1`".
const DEFAULT_TIER: &str = "1";

/// How a revision states the failover order — including stating nothing at all.
enum Declared {
    /// The declaration carries no `PromotionTier` property.
    Absent,
    /// Declared as a JSON number, the form a template usually writes an integer property in.
    Number(i64),
    /// Declared as a string, the other form a template may write an integer property in.
    Text(&'static str),
}

impl Declared {
    /// The JSON the property is declared with, or `None` where the revision declares none.
    fn value(&self) -> Option<Value> {
        match self {
            Declared::Absent => None,
            Declared::Number(tier) => Some(json!(tier)),
            Declared::Text(tier) => Some(json!(tier)),
        }
    }
}

/// One declared member of the cluster: how each revision states its order, and what Amazon RDS
/// must report for it after that revision is deployed.
struct Row {
    case: &'static str,
    logical_id: &'static str,
    instance: &'static str,
    /// What the create declares, and the order the deployed instance must report.
    created: Declared,
    reported: &'static str,
    /// What the update declares, and the order the updated instance must report.
    revised: Declared,
    revised_report: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        // A declaration that states no order at all: the instance takes the documented default,
        // and an update that states one moves it there.
        case: "a member declared with no failover order",
        logical_id: "MemberDefault",
        instance: "cfn-failover-order-default",
        created: Declared::Absent,
        reported: DEFAULT_TIER,
        revised: Declared::Number(4),
        revised_report: "4",
    },
    Row {
        // The first published tier, declared as a JSON number, moved to the last one.
        case: "a member declared in the first tier as a JSON number",
        logical_id: "MemberFirst",
        instance: "cfn-failover-order-first",
        created: Declared::Number(0),
        reported: "0",
        revised: Declared::Number(15),
        revised_report: "15",
    },
    Row {
        // The last published tier, moved to the first one by a revision that writes the integer
        // as a string: the form is the template's, never the member's.
        case: "a member declared in the last tier as a JSON number",
        logical_id: "MemberLast",
        instance: "cfn-failover-order-last",
        created: Declared::Number(15),
        reported: "15",
        revised: Declared::Text("0"),
        revised_report: "0",
    },
    Row {
        // A tier in between, declared in the string form on the way in.
        case: "a member declared in a middle tier as a string",
        logical_id: "MemberMiddle",
        instance: "cfn-failover-order-middle",
        created: Declared::Text("9"),
        reported: "9",
        revised: Declared::Number(7),
        revised_report: "7",
    },
];

/// The whole stack at one revision: the Aurora cluster, and every row's member instance in it
/// declaring the order this revision states for it.
fn template(revised: bool) -> String {
    let mut resources = json!({
        CLUSTER_LOGICAL_ID: {
            "Type": "AWS::RDS::DBCluster",
            "Properties": {
                "DBClusterIdentifier": CLUSTER,
                "Engine": ENGINE,
                "MasterUsername": MASTER_USER,
                "MasterUserPassword": MASTER_PASSWORD,
            },
        },
    });
    for row in ROWS {
        let declared = if revised { &row.revised } else { &row.created };
        let mut properties = json!({
            "DBInstanceIdentifier": row.instance,
            "DBClusterIdentifier": {"Ref": CLUSTER_LOGICAL_ID},
            "Engine": ENGINE,
            "DBInstanceClass": MEMBER_CLASS,
        });
        if let Some(tier) = declared.value() {
            properties["PromotionTier"] = tier;
        }
        resources[row.logical_id] = json!({
            "Type": "AWS::RDS::DBInstance",
            "Properties": properties,
        });
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "an Aurora DB cluster whose members declare their failover order",
        "Resources": resources,
    })
    .to_string()
}

/// `DescribeDBInstances` for one instance, by the identifier the deployment published.
async fn described_instance(case: &str, router: &MultiServiceRouter, instance: &str) -> String {
    let (status_code, body) = rds(
        router,
        "DescribeDBInstances",
        &[("DBInstanceIdentifier", instance)],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DescribeDBInstances({instance}) must answer 200, got {status_code} {body}"
    );
    body
}

/// The `<DBClusterMember>` the cluster reports for one instance, taken as a BLOCK so a sibling
/// member's values cannot be swept up with it.
async fn cluster_member(case: &str, router: &MultiServiceRouter, instance: &str) -> String {
    let (status_code, body) = rds(
        router,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", CLUSTER)],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "case {case:?}: DescribeDBClusters({CLUSTER}) must answer 200, got {status_code} {body}"
    );
    xml_blocks(&body, "DBClusterMember")
        .into_iter()
        .find(|entry| xml_text(entry, "DBInstanceIdentifier").as_deref() == Some(instance))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {instance} among the cluster's members, got {body}")
        })
}

/// Both of Amazon RDS's readings of one member's failover order are `expected`, and the instance
/// still answers to the identifier the stack published for it.
async fn assert_failover_order(
    case: &str,
    router: &MultiServiceRouter,
    instance: &str,
    expected: &str,
) {
    let described = described_instance(case, router, instance).await;
    assert_eq!(
        xml_text(&described, "DBInstanceIdentifier").as_deref(),
        Some(instance),
        "case {case:?}: expected the instance to keep the identifier the stack published, got \
         {described}"
    );
    assert_eq!(
        xml_text(&described, "PromotionTier").as_deref(),
        Some(expected),
        "case {case:?}: expected DescribeDBInstances to report PromotionTier {expected:?}, got \
         {described}"
    );
    let reported = cluster_member(case, router, instance).await;
    assert_eq!(
        xml_text(&reported, "PromotionTier").as_deref(),
        Some(expected),
        "case {case:?}: expected the cluster member to report PromotionTier {expected:?}, got \
         {reported}"
    );
}

#[tokio::test]
async fn a_declared_cluster_member_reports_the_failover_order_the_stack_deployed() {
    let router = router();

    let (status_code, body) = create_stack(&router, STACK, &template(false), &[]).await;
    assert_eq!(
        status_code, 200,
        "CreateStack must answer 200, got {status_code} {body}"
    );
    let described = settled_stack(&router, "the create", STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "expected the stack to deploy, got {described} (reasons {:?})",
        stack_event_reasons(&router, REGION, STACK).await
    );

    // The order each member was DEPLOYED with is the one its declaration stated, or the
    // documented default for the row that stated none.
    for row in ROWS {
        assert_failover_order(row.case, &router, row.instance, row.reported).await;
    }

    let (status_code, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", STACK),
            member("TemplateBody", &template(true)),
        ],
    )
    .await;
    assert_eq!(
        status_code, 200,
        "UpdateStack must answer 200, got {status_code} {body}"
    );
    let described = settled_stack(&router, "the update", STACK).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::UPDATE_COMPLETE),
        "expected the update to complete, got {described} (reasons {:?})",
        stack_event_reasons(&router, REGION, STACK).await
    );

    for row in ROWS {
        // The order the revision declares is the one both of that service's reads report...
        assert_failover_order(row.case, &router, row.instance, row.revised_report).await;
        // ...and it was applied to the instance the stack already held, which the modification
        // carries the member for: the resource is still published under the id it was deployed
        // with rather than under a replacement's.
        let published = physical_resource_id(&router, row.case, STACK, row.logical_id).await;
        assert_eq!(
            published, row.instance,
            "case {:?}: expected the declared order to be applied to the instance the stack \
             deployed, got {published:?}",
            row.case
        );
    }
}
