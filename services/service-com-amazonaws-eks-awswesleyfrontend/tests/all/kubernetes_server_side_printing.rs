// SPDX-License-Identifier: CC0-1.0

//! SERVER-SIDE PRINTING on the address a cluster publishes for its Kubernetes API: the
//! `Table` a read is answered with when the client asks for one.
//!
//! The RULE under test: a read of this API that asks for the `Table` representation —
//! `Accept: application/json;as=Table;v=v1;g=meta.k8s.io`, which is what a stock
//! command-line client sends for every read it prints for a person — is answered a
//! `meta.k8s.io/v1` `Table` carrying the column definitions of the kind that was read and
//! one row per object, whose cells hold the values that kind is printed with; a read that
//! asks for no table is answered the object itself, exactly as before. A server that
//! answers the object to a client that asked for a table leaves it nothing to print but
//! the two members every object carries, so every status a client reads off that output —
//! a node that is `Ready`, a pod that `Completed`, a claim that is `Bound` — is missing
//! from it and a client waiting for one of them waits out its whole deadline.
//!
//! The rows differ along what the rule generalises over: the KIND read (a node, a pod, a
//! namespace, a ConfigMap, a Service), whether the read addresses a collection or one
//! object, how much of each row's own object the client asked for, and whether the client
//! asked for a table at all. Every cell asserted here is checked against the SAME read's
//! object form, because a cell is the object's own value rather than a value minted for
//! the table.
//!
//! The client is the raw one the Kubernetes API suite uses
//! ([`crate::kubernetes_api::dial_bytes_with_headers`]): a TCP connection to the published
//! port, TLS whose only trust anchor is the published certificate authority, and an
//! HTTP/1.1 request written by hand — with the `Accept` header a client asking for a table
//! sets.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_authority::REGION;
use crate::kubernetes_api::{
    account_bearer_token, dial, dial_bytes_with_headers, provisioned_cluster, ApiAnswer, Kubeconfig,
};
use crate::kubernetes_fargate_scheduling::active_profile;
use crate::wire::emulator;

/// The `Accept` a client asking for the table representation sends: the table it would
/// rather have, and the object it falls back to.
const TABLE_ACCEPT: &str = "application/json;as=Table;v=v1;g=meta.k8s.io,application/json";

/// The namespace the printed objects of this suite live in.
const NAMESPACE: &str = "printed";

/// How long a read is looked at again for the condition it waits on. Generous: nothing
/// here measures elapsed time, and the loop returns the moment the condition holds.
const SETTLEMENT_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// One read of the published address, asking for the table representation.
async fn table_read(config: &Kubeconfig, case: &str, path: &str) -> ApiAnswer {
    dial_bytes_with_headers(
        config,
        case,
        "GET",
        path,
        "application/json",
        Some(&account_bearer_token()),
        &[("Accept", TABLE_ACCEPT)],
        b"",
    )
    .await
}

/// The index of the column named `column`, which is where its cell sits on every row.
fn column_index(table: &Value, case: &str, column: &str) -> usize {
    table["columnDefinitions"]
        .as_array()
        .and_then(|columns| {
            columns
                .iter()
                .position(|defined| defined["name"] == json!(column))
        })
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a {column:?} column, got {:?}",
                table["columnDefinitions"]
            )
        })
}

/// The cell under `column` on row `row`.
fn cell<'table>(table: &'table Value, case: &str, row: usize, column: &str) -> &'table Value {
    let index = column_index(table, case, column);
    &table["rows"][row]["cells"][index]
}

/// The columns of the DEFAULT output, in order: the ones a client prints without being
/// asked for a wide read.
fn default_columns(table: &Value) -> Vec<String> {
    table["columnDefinitions"]
        .as_array()
        .map(|columns| {
            columns
                .iter()
                .filter(|defined| defined["priority"] == json!(0))
                .map(|defined| defined["name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// WHICH row of the table carries the object named `name`.
fn row_of(table: &Value, case: &str, name: &str) -> usize {
    table["rows"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .position(|row| row["object"]["metadata"]["name"] == json!(name))
        })
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a row for {name:?}, got {:?}",
                table["rows"]
            )
        })
}

/// Assert the answer IS a table of this server: the kind, the group and version it is
/// served under, and a row for every object the same read reports.
fn is_a_table(answer: &ApiAnswer, case: &str) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected the read to be served, got {answer:?}"
    );
    assert_eq!(
        answer.body["kind"],
        json!("Table"),
        "case {case:?}: expected a Table, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.body["apiVersion"],
        json!("meta.k8s.io/v1"),
        "case {case:?}: expected the table's own group and version, got {:?}",
        answer.body["apiVersion"]
    );
    assert!(
        answer.body["rows"].is_array(),
        "case {case:?}: expected rows, got {:?}",
        answer.body
    );
}

/// The estate every read of this suite is taken against: a cluster whose only capacity is
/// a Fargate profile (so the cluster has a NODE), holding a namespace, a ConfigMap, a
/// Service and a pod that profile selected.
async fn printed_estate(router: &MultiServiceRouter, cluster: &str) -> Kubeconfig {
    let config = provisioned_cluster(router, REGION, cluster).await;
    active_profile(
        router,
        cluster,
        "printed-capacity",
        &json!([{ "namespace": NAMESPACE }]),
    )
    .await;
    let created = dial(
        &config,
        "setup",
        "POST",
        "/api/v1/namespaces",
        Some(&json!({
            "apiVersion": "v1",
            "kind": "Namespace",
            "metadata": { "name": NAMESPACE },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup: the namespace must be created, got {created:?}"
    );
    let created = dial(
        &config,
        "setup",
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/configmaps"),
        Some(&json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": { "name": "printed-config" },
            "data": { "first": "1", "second": "2" },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup: the ConfigMap must be created, got {created:?}"
    );
    let created = dial(
        &config,
        "setup",
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/services"),
        Some(&json!({
            "apiVersion": "v1",
            "kind": "Service",
            "metadata": { "name": "printed-service" },
            "spec": {
                "selector": { "app": "printed" },
                "ports": [{ "port": 80, "targetPort": 8080, "protocol": "TCP" }],
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup: the Service must be created, got {created:?}"
    );
    let created = dial(
        &config,
        "setup",
        "POST",
        &format!("/api/v1/namespaces/{NAMESPACE}/pods"),
        Some(&json!({
            "apiVersion": "v1",
            "kind": "Pod",
            "metadata": { "name": "printed-pod", "labels": { "app": "printed" } },
            "spec": {
                "containers": [{ "name": "app", "image": "public.ecr.aws/nginx/nginx:1.27" }],
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "setup: the pod must be created, got {created:?}"
    );
    // The node the profile's capacity registered is there once the pod has been placed on
    // it, which is a move the clock owes: it is waited for as a CONDITION.
    let deadline = Instant::now() + SETTLEMENT_DEADLINE;
    loop {
        let nodes = dial(&config, "setup", "GET", "/api/v1/nodes", None).await;
        let registered = nodes.body["items"]
            .as_array()
            .is_some_and(|items| !items.is_empty());
        if registered {
            return config;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the cluster must register the capacity's node, got {nodes:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// RULE: a read that asks for a table is answered the columns the API server prints that
/// kind with — one row per object, with the cells that object's own members say.
#[tokio::test]
async fn each_kind_is_printed_with_the_columns_the_api_server_prints_it_with() {
    let router = emulator();
    let config = printed_estate(&router, "printed-columns").await;

    // The rows differ along the KIND read: a node, a pod, a namespace, a ConfigMap and a
    // Service, each with the default columns the API server prints it with.
    let rows: &[(&str, &str, &[&str])] = &[
        (
            "the cluster's nodes",
            "/api/v1/nodes",
            &["Name", "Status", "Roles", "Age", "Version"],
        ),
        (
            "the namespace's pods",
            "/api/v1/namespaces/printed/pods",
            &["Name", "Ready", "Status", "Restarts", "Age"],
        ),
        (
            "the cluster's namespaces",
            "/api/v1/namespaces",
            &["Name", "Status", "Age"],
        ),
        (
            "the namespace's config maps",
            "/api/v1/namespaces/printed/configmaps",
            &["Name", "Data", "Age"],
        ),
        (
            "the namespace's services",
            "/api/v1/namespaces/printed/services",
            &[
                "Name",
                "Type",
                "Cluster-IP",
                "External-IP",
                "Port(s)",
                "Age",
            ],
        ),
    ];

    for (case, path, columns) in rows {
        let answered = table_read(&config, case, path).await;
        is_a_table(&answered, case);
        let actual = default_columns(&answered.body);
        assert_eq!(
            actual, *columns,
            "case {case:?}: expected the default columns {columns:?}, got {actual:?}"
        );
        let count = answered.body["rows"].as_array().map_or(0, Vec::len);
        assert!(
            count > 0,
            "case {case:?}: expected a row per object, got {:?}",
            answered.body["rows"]
        );
        // Every row carries the metadata of its own object, which is what a client
        // addresses the row's object by.
        for row in 0..count {
            let carried = &answered.body["rows"][row]["object"];
            assert_eq!(
                carried["kind"],
                json!("PartialObjectMetadata"),
                "case {case:?}: row {row} must carry its object's metadata, got {carried:?}"
            );
            assert!(
                carried["metadata"]["name"].is_string(),
                "case {case:?}: row {row} must name its object, got {carried:?}"
            );
            let cells = answered.body["rows"][row]["cells"]
                .as_array()
                .map_or(0, Vec::len);
            assert_eq!(
                cells,
                answered.body["columnDefinitions"]
                    .as_array()
                    .map_or(0, Vec::len),
                "case {case:?}: row {row} must hold one cell per column, got {:?}",
                answered.body["rows"][row]
            );
        }
    }
}

/// RULE: every cell is the OBJECT's own value — so the table form and the object form of
/// one read say the same thing about the same object.
#[tokio::test]
async fn every_cell_is_what_the_objects_own_members_say() {
    let router = emulator();
    let config = printed_estate(&router, "printed-cells").await;

    // THE NODE the cluster's capacity registered: its Ready condition is what the STATUS
    // column holds, and its kubelet is what VERSION holds.
    let case = "the cluster's nodes";
    let objects = dial(&config, case, "GET", "/api/v1/nodes", None).await;
    let node = objects.body["items"][0].clone();
    let name = node["metadata"]["name"].as_str().unwrap_or_default();
    let ready = node["status"]["conditions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .any(|condition| {
            condition["type"] == json!("Ready") && condition["status"] == json!("True")
        });
    assert!(
        ready,
        "case {case:?}: the registered node reports itself ready, got {node:?}"
    );
    let table = table_read(&config, case, "/api/v1/nodes").await;
    is_a_table(&table, case);
    let row = row_of(&table.body, case, name);
    assert_eq!(
        cell(&table.body, case, row, "Status"),
        &json!("Ready"),
        "case {case:?}: a node whose kubelet posts a ready status is printed Ready, got {:?}",
        table.body["rows"][row]
    );
    assert_eq!(
        cell(&table.body, case, row, "Version"),
        &node["status"]["nodeInfo"]["kubeletVersion"],
        "case {case:?}: the version printed is the node's own kubelet, got {:?}",
        table.body["rows"][row]
    );
    assert_eq!(
        cell(&table.body, case, row, "Roles"),
        &json!("<none>"),
        "case {case:?}: a node carrying no role label is printed with none, got {:?}",
        table.body["rows"][row]
    );

    // THE POD placed on it: how many of its containers report themselves ready, and what
    // its containers say it is doing.
    let case = "the namespace's pods";
    let path = format!("/api/v1/namespaces/{NAMESPACE}/pods");
    let objects = dial(&config, case, "GET", &path, None).await;
    let pod = objects.body["items"][0].clone();
    let declared = pod["spec"]["containers"].as_array().map_or(0, Vec::len);
    let statuses = pod["status"]["containerStatuses"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let ready = statuses
        .iter()
        .filter(|status| status["ready"] == json!(true))
        .count();
    let table = table_read(&config, case, &path).await;
    is_a_table(&table, case);
    let row = row_of(
        &table.body,
        case,
        pod["metadata"]["name"].as_str().unwrap_or_default(),
    );
    assert_eq!(
        cell(&table.body, case, row, "Ready"),
        &json!(format!("{ready}/{declared}")),
        "case {case:?}: the ready column counts the pod's own containers, got {:?}",
        table.body["rows"][row]
    );
    // The status printed is the pod's phase, or what a container of it is waiting on or
    // finished with — never empty, whatever step of its start the pod has reached.
    let printed = cell(&table.body, case, row, "Status")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !printed.is_empty() && printed != "<none>",
        "case {case:?}: the status column says what the pod is doing, got {printed:?}"
    );
    let container_reason = statuses.iter().any(|status| {
        status["state"]["waiting"]["reason"] == json!(printed.clone())
            || status["state"]["terminated"]["reason"] == json!(printed.clone())
    });
    assert!(
        pod["status"]["phase"] == json!(printed.clone())
            || pod["status"]["reason"] == json!(printed.clone())
            || container_reason
            || printed == "Running",
        "case {case:?}: the status printed must be what the pod or its containers report, \
         got {printed:?} for {pod:?}"
    );
    assert_eq!(
        cell(&table.body, case, row, "Restarts"),
        &json!("0"),
        "case {case:?}: a pod nothing has restarted is printed with none, got {:?}",
        table.body["rows"][row]
    );

    // THE CONFIG MAP: how many entries it holds.
    let case = "the namespace's config maps";
    let path = format!("/api/v1/namespaces/{NAMESPACE}/configmaps");
    let table = table_read(&config, case, &path).await;
    is_a_table(&table, case);
    let row = row_of(&table.body, case, "printed-config");
    assert_eq!(
        cell(&table.body, case, row, "Data"),
        &json!(2),
        "case {case:?}: the data column counts the map's own entries, got {:?}",
        table.body["rows"][row]
    );

    // THE SERVICE: what it is, the address it is reached at inside the cluster, and the
    // ports it serves.
    let case = "the namespace's services";
    let path = format!("/api/v1/namespaces/{NAMESPACE}/services");
    let objects = dial(&config, case, "GET", &path, None).await;
    let service = objects.body["items"][0].clone();
    let table = table_read(&config, case, &path).await;
    is_a_table(&table, case);
    let row = row_of(&table.body, case, "printed-service");
    assert_eq!(
        cell(&table.body, case, row, "Cluster-IP"),
        &service["spec"]["clusterIP"],
        "case {case:?}: the cluster address printed is the Service's own, got {:?}",
        table.body["rows"][row]
    );
    assert_eq!(
        cell(&table.body, case, row, "Port(s)"),
        &json!("80/TCP"),
        "case {case:?}: the ports printed are the ones the Service serves, got {:?}",
        table.body["rows"][row]
    );
    assert_eq!(
        cell(&table.body, case, row, "External-IP"),
        &json!("<none>"),
        "case {case:?}: a Service reached only inside the cluster has no external address, \
         got {:?}",
        table.body["rows"][row]
    );

    // THE NAMESPACE: the phase it reports.
    let case = "the cluster's namespaces";
    let table = table_read(&config, case, "/api/v1/namespaces").await;
    is_a_table(&table, case);
    let row = row_of(&table.body, case, NAMESPACE);
    assert_eq!(
        cell(&table.body, case, row, "Status"),
        &json!("Active"),
        "case {case:?}: a namespace that is in service is printed Active, got {:?}",
        table.body["rows"][row]
    );
}

/// RULE: a read that asks for no table is answered the object itself, and one of a SINGLE
/// object that asks for a table is answered one row for it.
#[tokio::test]
async fn the_representation_answered_is_the_one_the_client_asked_for() {
    let router = emulator();
    let config = printed_estate(&router, "printed-representation").await;

    // The rows differ along the shape of the read: a collection and one object of it.
    let rows: &[(&str, &str, &str)] = &[
        ("a collection", "/api/v1/nodes", "NodeList"),
        ("one namespace", "/api/v1/namespaces/printed", "Namespace"),
        (
            "a namespaced collection",
            "/api/v1/namespaces/printed/configmaps",
            "ConfigMapList",
        ),
    ];
    for (case, path, kind) in rows {
        let plain = dial(&config, case, "GET", path, None).await;
        assert_eq!(
            plain.body["kind"],
            json!(*kind),
            "case {case:?}: a read that asks for no table is answered the object, got {:?}",
            plain.body["kind"]
        );
        let printed = table_read(&config, case, path).await;
        is_a_table(&printed, case);
        let count = printed.body["rows"].as_array().map_or(0, Vec::len);
        assert!(
            count > 0,
            "case {case:?}: expected the objects of the read as rows, got {:?}",
            printed.body["rows"]
        );
    }

    // One object is one row, whatever the collection it belongs to holds.
    let case = "one namespace as a table";
    let printed = table_read(&config, case, "/api/v1/namespaces/printed").await;
    is_a_table(&printed, case);
    assert_eq!(
        printed.body["rows"].as_array().map_or(0, Vec::len),
        1,
        "case {case:?}: expected exactly the object read, got {:?}",
        printed.body["rows"]
    );

    // And the row carries the WHOLE object when the client asks for it rather than only
    // the metadata it asks for by default.
    let case = "a table carrying each row's whole object";
    let printed = table_read(&config, case, "/api/v1/nodes?includeObject=Object").await;
    is_a_table(&printed, case);
    assert_eq!(
        printed.body["rows"][0]["object"]["kind"],
        json!("Node"),
        "case {case:?}: expected the row to carry the object itself, got {:?}",
        printed.body["rows"][0]["object"]
    );
    assert!(
        printed.body["rows"][0]["object"]["status"]["conditions"].is_array(),
        "case {case:?}: the whole object carries its status, got {:?}",
        printed.body["rows"][0]["object"]
    );

    // A table of a collection stands where in the store's history the read it answers
    // stands, which is what a client resumes a watch of that collection from.
    let case = "a table of a collection";
    let printed = table_read(&config, case, "/api/v1/namespaces/printed/pods").await;
    is_a_table(&printed, case);
    assert!(
        printed.body["metadata"]["resourceVersion"].is_string(),
        "case {case:?}: expected the revision the collection was read at, got {:?}",
        printed.body["metadata"]
    );
}
