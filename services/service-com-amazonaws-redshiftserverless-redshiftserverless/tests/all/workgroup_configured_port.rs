// SPDX-License-Identifier: CC0-1.0

//! The port a workgroup PUBLISHES is the port it is configured on, never a port of the
//! process serving it.
//!
//! The rule under test: `Endpoint$port` — "the port that Amazon Redshift Serverless listens
//! on" — is the workgroup's own `port` attribute, "the custom port to use when connecting to a
//! workgroup. Valid port ranges are 5431-5455 and 8191-8215. The default is 5439."
//! (`smithy_query(query="shape", shape="Workgroup")`, member `port`). So the published number
//! is durable workgroup state: a socket this emulator happens to bind for the workgroup's SQL
//! wire — which the core assigns, and which differs per workgroup and per boot — is not it.
//!
//! What this suite adds to the ones beside it, rather than repeating them: it reads the
//! listener the create opened out of the store and asserts the API publishes a DIFFERENT
//! number, and it asserts the published value is a property of the WORKGROUP by giving two
//! workgroups the same configured port and watching both publish it although two different
//! sockets serve them. The refusal of a port outside the documented ranges is
//! `tests/all/namespace_workgroup_lifecycle.rs`; the create defaults, the move an update makes
//! and the session dialled on the published pair are `tests/all/workgroup_sql_endpoint.rs`.
//!
//! The rows span what the rule generalises over: whether the create names a port, and which of
//! the documented ranges it falls in — each published bound of both ranges and an interior
//! value the recorded call did not use.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_redshiftserverless_redshiftserverless::state;
use smithy_server_runtime::MultiServiceRouter;

use super::namespace_workgroup_lifecycle::at;

/// One emulator with an empty store, holding the shared engine beside the router so a case can
/// read the listener the handlers opened out of the store and compare it with what the API
/// published.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_redshiftserverless_redshiftserverless::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// Call `operation` with `body`; answer its HTTP status and parsed JSON body.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("RedshiftServerless.{operation}"))
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/us-east-1/redshift-serverless/\
                 aws4_request, SignedHeaders=host, Signature=deadbeef",
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// [`Self::call`] for an operation that must succeed.
    async fn ok(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case}: {operation} expected 200, got {status} with {parsed}"
        );
        parsed
    }

    /// The port of the listener this emulator opened for the workgroup `name`, read out of the
    /// store the handlers write — the socket the core assigned, which is a property of this
    /// process and not of the workgroup.
    fn listener_port(&self, case: &str, name: &str) -> i64 {
        let store = state::service_state(&*self.engine)
            .unwrap_or_else(|| panic!("case {case}: the emulator holds this service's store"));
        let store = store.lock();
        let record = store
            .workgroups
            .get(name)
            .unwrap_or_else(|| panic!("case {case}: the workgroup {name} the create made"));
        let plane = record
            .endpoint_plane
            .as_ref()
            .unwrap_or_else(|| panic!("case {case}: the create opens the workgroup's endpoint"));
        i64::from(plane.endpoint().port)
    }
}

/// Create the namespace `namespace` and, on it, the workgroup `workgroup` with `members` set on
/// the create request; answer the `Workgroup` the create reported.
async fn create_workgroup(
    emulator: &Emulator,
    case: &str,
    namespace: &str,
    workgroup: &str,
    members: &Value,
) -> Value {
    emulator
        .ok(case, "CreateNamespace", json!({ "namespaceName": namespace }))
        .await;
    let mut request = json!({ "workgroupName": workgroup, "namespaceName": namespace })
        .as_object()
        .cloned()
        .expect("the request is an object");
    if let Some(members) = members.as_object() {
        for (member, value) in members {
            request.insert(member.clone(), value.clone());
        }
    }
    emulator
        .ok(case, "CreateWorkgroup", Value::Object(request))
        .await["workgroup"]
        .clone()
}

/// One row of the table: what the create asks for, and the port the workgroup must then
/// publish.
///
/// The ports are the ones `Workgroup$port` documents — "Valid port ranges are 5431-5455 and
/// 8191-8215. The default is 5439." — so the rows carry each published bound of both ranges,
/// one value inside a range that the recorded call did not use, and the create that names no
/// port at all.
struct Row {
    case: &'static str,
    namespace: &'static str,
    workgroup: &'static str,
    /// The `port` member the create carries, or `None` for a create that names none.
    requested: Option<i64>,
    /// The port `Workgroup$port` and `Endpoint$port` must both report afterwards.
    published: i64,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a create that names no port takes the documented default",
            namespace: "port-default-ns",
            workgroup: "port-default-wg",
            requested: None,
            published: i64::from(state::DEFAULT_PORT),
        },
        Row {
            case: "the first port of the low range",
            namespace: "port-low-first-ns",
            workgroup: "port-low-first-wg",
            requested: Some(5431),
            published: 5431,
        },
        Row {
            case: "a port inside the low range",
            namespace: "port-low-inside-ns",
            workgroup: "port-low-inside-wg",
            requested: Some(5444),
            published: 5444,
        },
        Row {
            case: "the last port of the low range",
            namespace: "port-low-last-ns",
            workgroup: "port-low-last-wg",
            requested: Some(5455),
            published: 5455,
        },
        Row {
            case: "the first port of the high range",
            namespace: "port-high-first-ns",
            workgroup: "port-high-first-wg",
            requested: Some(8191),
            published: 8191,
        },
        Row {
            case: "the last port of the high range",
            namespace: "port-high-last-ns",
            workgroup: "port-high-last-wg",
            requested: Some(8215),
            published: 8215,
        },
    ]
}

/// RULE: every reader of a workgroup reports the port the workgroup is CONFIGURED on — in both
/// `Workgroup$port` and `Endpoint$port` — and never the port of the listener serving its wire,
/// which belongs to the process rather than to the workgroup.
#[tokio::test]
async fn the_published_port_is_the_configured_one_and_never_the_listeners() {
    let emulator = Emulator::new();
    for row in rows() {
        let case = row.case;
        let members = match row.requested {
            Some(port) => json!({ "port": port }),
            None => json!({}),
        };
        let created =
            create_workgroup(&emulator, case, row.namespace, row.workgroup, &members).await;

        // The port the create published is the configured one, as the workgroup's own member
        // and in the endpoint it publishes.
        for (reported_by, reported) in [
            ("CreateWorkgroup workgroup.port", created["port"].clone()),
            (
                "CreateWorkgroup workgroup.endpoint.port",
                at(&created, "endpoint.port").clone(),
            ),
        ] {
            assert_eq!(
                reported,
                json!(row.published),
                "case {case}: expected {reported_by} to be {}, got {reported:?}",
                row.published
            );
        }

        // It is not the socket this emulator bound for the workgroup's wire: that port is the
        // core's to assign, so it differs per workgroup and per boot, and a client that
        // persisted it would hold a number meaningless outside this process.
        let listener_port = emulator.listener_port(case, row.workgroup);
        assert_ne!(
            listener_port, row.published,
            "case {case}: the published port must be the workgroup's own, not the listener's \
             ({listener_port})"
        );
        // Which also means it is a port a client could have asked for: one of the two ranges
        // the model documents, where a socket the operating system assigns need not lie.
        let published = i32::try_from(row.published).expect("a documented port fits");
        assert!(
            state::port_in_documented_range(published),
            "case {case}: expected a port inside the documented ranges, got {published}"
        );

        // Every later read reports the same endpoint, twice over: the value is STORED, and
        // reading it changes nothing a later caller sees.
        for attempt in 1..=2 {
            let read = emulator
                .ok(
                    case,
                    "GetWorkgroup",
                    json!({ "workgroupName": row.workgroup }),
                )
                .await["workgroup"]
                .clone();
            assert_eq!(
                read["port"],
                json!(row.published),
                "case {case}: GetWorkgroup #{attempt} must report port {}, got {:?}",
                row.published,
                read["port"]
            );
            assert_eq!(
                at(&read, "endpoint"),
                at(&created, "endpoint"),
                "case {case}: GetWorkgroup #{attempt} must report the stored endpoint {:?}, got \
                 {:?}",
                at(&created, "endpoint"),
                at(&read, "endpoint")
            );
        }
    }
}

/// RULE: the port is the WORKGROUP's attribute, so two workgroups configured on the same port
/// both publish it, however the process serving them bound their wires.
#[tokio::test]
async fn two_workgroups_configured_on_one_port_both_publish_it() {
    let emulator = Emulator::new();
    let case = "two workgroups on one configured port";
    // One port out of each documented range, each given to two workgroups.
    for (shared_port, first, second) in [
        (5431, "shared-low-first-wg", "shared-low-second-wg"),
        (8215, "shared-high-first-wg", "shared-high-second-wg"),
    ] {
        for workgroup in [first, second] {
            let created = create_workgroup(
                &emulator,
                case,
                &format!("{workgroup}-ns"),
                workgroup,
                &json!({ "port": shared_port }),
            )
            .await;
            assert_eq!(
                at(&created, "endpoint.port"),
                &json!(shared_port),
                "case {case}: {workgroup} must publish the port it is configured on, got {:?}",
                at(&created, "endpoint.port")
            );
        }
        // The sockets behind them are two different ones, which is exactly why neither number
        // can be what the API publishes.
        assert_ne!(
            emulator.listener_port(case, first),
            emulator.listener_port(case, second),
            "case {case}: two workgroups on port {shared_port} are served by two listeners"
        );
    }
}
