// SPDX-License-Identifier: CC0-1.0

//! The ONE routine that counts how many records of a kind this emulator's store holds,
//! driven end to end over HTTP through a create of EVERY kind the store bounds one for.
//!
//! The RULE: the count a kind's bound is read against is one routine over the one
//! collection shape the store keeps every (appId, environmentName)-addressed kind in — the
//! number of records in the WHOLE store, summed over every app environment's list, and over
//! that kind's collection only — so the count is the same computation whichever kind is
//! being counted and whichever of the two parts of the key the app environments differ in.
//! `CreateComponent`, `CreateForm`, `CreateTheme` and `StartCodegenJob` each read their own
//! kind's count before admitting a record, so each of the four reaches the routine.
//!
//! The rows span what the rule generalises over: the KIND counted, how many app
//! environments hold records of it (none, one, several), how many each of them holds, and
//! whether those app environments differ in the app or in the environment name. Every row
//! also pins that the other three kinds' counts stay where they were, which is what makes
//! "that kind's collection only" observable, and — for the three kinds a delete removes a
//! record of — that the count follows the record out of the store again.
//!
//! The bound each count feeds, and the refusal a request past it answers, are
//! `emulator_store_bound_refusals.rs`'s; this suite is about the count itself, which it
//! reads off the shared engine's state the way `record_removal_routine.rs` reads the
//! collection maps, because a count over the whole store is a property of the maps rather
//! than of one response. Each suite in this crate carries its own request harness, so this
//! one does too.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::state::service_state;
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request to the
/// amplifyuibuilder service.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app environments the rows spread their records over. They differ in both parts of
/// the key the store holds a collection per: the second shares its app with the first and
/// differs in the environment name, the third shares the environment name and differs in
/// the app. Each app id is spelled for `AppId`'s `^d[a-z0-9]+$` pattern
/// (`smithy_query(query="shape",shape="AppId")`).
const SCOPES: [(&str, &str); 3] = [
    ("d1234abcd", "staging"),
    ("d1234abcd", "production"),
    ("d9999zzzz", "staging"),
];

/// One kind of record this store holds per app environment and bounds by how many of them
/// the whole store holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Component,
    Form,
    Theme,
    CodegenJob,
}

impl Kind {
    /// Every kind whose create reads one of these counts: `CreateComponent`, `CreateForm`,
    /// `CreateTheme` and `StartCodegenJob`.
    const ALL: [Self; 4] = [Self::Component, Self::Form, Self::Theme, Self::CodegenJob];

    /// The collection segment of the kind's URIs, as the model's `@http` uri spells it.
    fn collection(self) -> &'static str {
        match self {
            Self::Component => "components",
            Self::Form => "forms",
            Self::Theme => "themes",
            Self::CodegenJob => "codegen-jobs",
        }
    }

    /// A create payload the kind's create accepts: every member its input requires, and
    /// nothing a case is not about. A codegen job carries no name, so the name is ignored
    /// for it.
    fn payload(self, name: &str) -> Value {
        match self {
            Self::Component => json!({
                "name": name,
                "componentType": "View",
                "properties": {},
                "variants": [],
                "overrides": {},
                "bindingProperties": {},
            }),
            Self::Form => json!({
                "name": name,
                "formActionType": "create",
                "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
                "fields": {},
                "style": {},
                "sectionalElements": {},
                "schemaVersion": "1.0",
            }),
            Self::Theme => json!({"name": name, "values": []}),
            Self::CodegenJob => json!({"renderConfig": {"react": {}}}),
        }
    }

    /// Whether this service models a delete of the kind: the codegen job is the one kind no
    /// delete removes (`smithy_query(query="digest")` binds none), so the half of a row that
    /// takes a record back out is driven for the other three.
    fn is_deletable(self) -> bool {
        self != Self::CodegenJob
    }
}

/// One emulator whose state the case can read: a router carrying only this service, over an
/// engine the test keeps a handle on.
struct Probed {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Probed {
    /// How many records of `kind` the whole store holds, as the method the kind's create
    /// reads its bound against reports it.
    fn total(&self, kind: Kind) -> usize {
        let state =
            service_state(&*self.engine).expect("the in-memory engine carries this service's store");
        let store = state.lock();
        match kind {
            Kind::Component => store.total_components(),
            Kind::Form => store.total_forms(),
            Kind::Theme => store.total_themes(),
            Kind::CodegenJob => store.total_codegen_jobs(),
        }
    }

    /// Every kind's count, in [`Kind::ALL`] order.
    fn totals(&self) -> [usize; Kind::ALL.len()] {
        let mut totals = [0usize; Kind::ALL.len()];
        for (slot, kind) in totals.iter_mut().zip(Kind::ALL) {
            *slot = self.total(kind);
        }
        totals
    }
}

fn probed_emulator() -> Probed {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    Probed { router, engine }
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The record id the answer carries, or the empty string.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "amplifyuibuilder.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_AMPLIFYUIBUILDER);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// Create one record of `kind` in one app environment, assert the create succeeded and
/// report the id it minted.
async fn create_ok(
    probed: &Probed,
    case: &str,
    kind: Kind,
    scope: (&str, &str),
    name: &str,
) -> String {
    let (app_id, environment) = scope;
    let uri = format!(
        "/app/{app_id}/environment/{environment}/{}",
        kind.collection()
    );
    let answer = call(&probed.router, "POST", &uri, Some(kind.payload(name))).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: a create of {kind:?} under {app_id:?}/{environment:?} must answer \
         HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    let id = answer.id();
    assert!(
        !id.is_empty(),
        "case {case:?}: a create of {kind:?} must report the id it minted, got {:?}",
        answer.body
    );
    id
}

/// The name the record at `index` of an app environment is created under. A name identifies
/// a record of its kind within its app environment, so each record of one carries its own.
fn name_of(index: usize) -> String {
    format!("Record{index}")
}

/// The count of a kind is the number of its records in the WHOLE store: it is the sum over
/// every app environment's list, whichever part of the key those app environments differ in,
/// and it counts that kind's collection only.
///
/// The rows differ in how many app environments hold records of the kind and how many each
/// holds, so the empty store, a single list and a count spread over several are all
/// exercised on every kind.
#[tokio::test]
async fn a_kinds_count_is_its_records_in_every_app_environment_and_no_other_kinds() {
    // (case, how many records each of SCOPES holds)
    let rows: [(&str, [usize; SCOPES.len()]); 6] = [
        ("an empty store", [0, 0, 0]),
        ("one record in one app environment", [1, 0, 0]),
        ("three records in one app environment", [3, 0, 0]),
        ("two app environments of one app", [2, 1, 0]),
        ("two apps, under the same environment name", [2, 0, 1]),
        ("every app environment, holding different counts", [2, 1, 3]),
    ];

    for kind in Kind::ALL {
        for (row, held) in rows {
            let case = format!("{kind:?}: {row}");
            let probed = probed_emulator();
            let expected: usize = held.iter().sum();

            for (scope, count) in SCOPES.iter().zip(held) {
                for index in 0..count {
                    create_ok(&probed, &case, kind, *scope, &name_of(index)).await;
                }
            }

            let total = probed.total(kind);
            assert_eq!(
                total, expected,
                "case {case:?}: the store holds {held:?} records of this kind across \
                 {SCOPES:?}, so its count must be {expected}, got {total}"
            );

            for other in Kind::ALL {
                if other == kind {
                    continue;
                }
                let counted = probed.total(other);
                assert_eq!(
                    counted, 0,
                    "case {case:?}: no record of {other:?} was created, so its own count must \
                     be 0 rather than follow {kind:?}'s, got {counted}"
                );
            }
        }
    }
}

/// The count follows a record back out of the store: a delete of one of the kinds this
/// service models a delete for lowers that kind's count by one and leaves every other
/// kind's where it was, so one routine counts the store before and after.
#[tokio::test]
async fn a_delete_lowers_its_kinds_count_and_no_other() {
    for kind in Kind::ALL.into_iter().filter(|kind| kind.is_deletable()) {
        let case = format!("{kind:?}: a record deleted out of one of three app environments");
        let probed = probed_emulator();

        // One record in each app environment of the spread, plus a second in the first, so
        // the delete empties no list and the count is over more than one of them.
        let mut doomed = String::new();
        for (position, scope) in SCOPES.iter().enumerate() {
            for index in 0..=usize::from(position == 0) {
                let id = create_ok(&probed, &case, kind, *scope, &name_of(index)).await;
                if position == 0 && index == 0 {
                    doomed = id;
                }
            }
        }
        // Every kind is filled, so the row also shows the delete leaves the counts of the
        // kinds it is not about alone.
        for other in Kind::ALL.into_iter().filter(|other| *other != kind) {
            create_ok(&probed, &case, other, SCOPES[0], "Bystander").await;
        }

        let before = probed.totals();
        let expected_total = SCOPES.len() + 1;
        assert_eq!(
            probed.total(kind),
            expected_total,
            "case {case:?}: the store holds {expected_total} records of this kind, got {:?}",
            before
        );

        let (app_id, environment) = SCOPES[0];
        let uri = format!(
            "/app/{app_id}/environment/{environment}/{}/{doomed}",
            kind.collection()
        );
        let answer = call(&probed.router, "DELETE", &uri, None).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the delete of {doomed:?} must answer HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );

        let total = probed.total(kind);
        assert_eq!(
            total,
            expected_total - 1,
            "case {case:?}: the removed record leaves the store, so the count must be {}, \
             got {total}",
            expected_total - 1
        );
        for other in Kind::ALL.into_iter().filter(|other| *other != kind) {
            let counted = probed.total(other);
            assert_eq!(
                counted, 1,
                "case {case:?}: a delete of {kind:?} removes no record of {other:?}, so its \
                 count must still be 1, got {counted}"
            );
        }
    }
}
