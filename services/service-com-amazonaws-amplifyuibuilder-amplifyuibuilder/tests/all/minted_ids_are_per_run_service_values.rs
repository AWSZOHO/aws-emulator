// SPDX-License-Identifier: CC0-1.0

//! Where the id a create hands back COMES FROM, over every kind this service mints one for.
//!
//! The RULE: the id a create mints is the SERVICE's own value for that one resource in that
//! one run. It is drawn from the store rather than computed from anything the request
//! carries, so two creates of the same content get different ids, two app environments
//! holding the same content get different ids, one client token used in two app
//! environments gets different ids, and two runs of the same create sequence get different
//! ids; and once minted it is that resource's id for life, so every read of the resource —
//! and an update of it — reports the id the create answered.
//!
//! `Component$id`, `Form$id`, `Theme$id` and `CodegenJob$id` all target the model's `Uuid`
//! shape, which is a bare `string` with no `@length` and no `@pattern`
//! (`smithy_query(query="shape",shape="Component,CodegenJob,Uuid")`), so the model fixes no
//! text for these ids: what a client can depend on is the rule above. The TEXTUAL form the
//! ids are minted in, and that they are unused in the app environment minted into, is
//! pinned by `tests/all/minted_ids_are_unused_in_their_app_environment.rs`; this suite is
//! about where the value comes from and how long it lasts.
//!
//! The rows span what the rule generalises over: the resource KIND minted (components,
//! forms, themes and codegen jobs — every kind whose create mints an id), the app
//! environment minted into, whether the create content and the client token repeat, and
//! whether the store minting is a second run of the emulator. Each assertion goes through
//! the router, so a row exercises routing, deserialization, the handler, the persisted
//! state and serialization — the same path a client takes.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request here is signed for.
const REGION: &str = "eu-west-1";

/// One emulator: a router carrying this service over one shared engine, as
/// `core/router/src/lib.rs` mounts it. Two calls build two independent stores, which is
/// what a second RUN of the emulator is.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names this service, which is what
/// routes the request. The signature is never checked: request authentication is off.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/amplifyuibuilder/\
         aws4_request, SignedHeaders=host, Signature=0000000000000000000000000000000000000000"
    )
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The resource id the answer carries, or the empty string. Every create and read of
    /// this service binds its entity to `@httpPayload`, so the body IS the resource.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("amplifyuibuilder.{REGION}.amazonaws.com"))
        .header("authorization", authorization());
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

/// A resource kind whose create mints an id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Component,
    Form,
    Theme,
    CodegenJob,
}

impl Kind {
    /// Every kind this service mints an id for, from `smithy_query(query="digest")`: the
    /// four creates `CreateComponent`, `CreateForm`, `CreateTheme` and `StartCodegenJob`.
    const ALL: [Self; 4] = [Self::Component, Self::Form, Self::Theme, Self::CodegenJob];

    /// The collection element of this kind's REST URIs
    /// (`/app/{appId}/environment/{environmentName}/<collection>`).
    fn collection(self) -> &'static str {
        match self {
            Self::Component => "components",
            Self::Form => "forms",
            Self::Theme => "themes",
            Self::CodegenJob => "codegen-jobs",
        }
    }

    /// A create payload carrying the members this kind's create data requires, plus the
    /// optional text an id could have been echoed from. A codegen job is started rather
    /// than named, so `name` does not reach its payload.
    fn create_payload(self, name: &str) -> Value {
        match self {
            Self::Component => json!({
                "name": name,
                "componentType": "View",
                "properties": {},
                "variants": [],
                "overrides": {},
                "bindingProperties": {},
                "sourceId": SOURCE_ID,
                "tags": {"owner": TAG_VALUE},
            }),
            Self::Form => json!({
                "name": name,
                "formActionType": "create",
                "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
                "fields": {},
                "style": {},
                "sectionalElements": {},
                "schemaVersion": "1.0",
                "tags": {"owner": TAG_VALUE},
            }),
            Self::Theme => json!({
                "name": name,
                "values": [{"key": "tokens.colors.brand", "value": {"value": "#047d95"}}],
                "tags": {"owner": TAG_VALUE},
            }),
            Self::CodegenJob => json!({
                "renderConfig": {"react": {}},
                "tags": {"owner": TAG_VALUE},
            }),
        }
    }

    /// An update payload that renames the resource, for the kinds this service lets a
    /// caller update (`UpdateComponent`, `UpdateForm`, `UpdateTheme`); a codegen job has
    /// no update operation, so it has none. `UpdateThemeData$values` is `@required`, so a
    /// theme's rename carries its values too.
    fn rename_payload(self, name: &str) -> Option<Value> {
        match self {
            Self::Component | Self::Form => Some(json!({"name": name})),
            Self::Theme => Some(json!({
                "name": name,
                "values": [{"key": "tokens.colors.brand", "value": {"value": "#047d95"}}],
            })),
            Self::CodegenJob => None,
        }
    }
}

/// The `sourceId` every component create below carries: text a client could expect to see
/// echoed into an id, and text no lowercase-hexadecimal id can contain.
const SOURCE_ID: &str = "figma:source:zz9";

/// The tag value every create below carries, chosen the same way.
const TAG_VALUE: &str = "studio-zz9";

/// The client token the cross-scope rows reuse. A client token is scoped to the app
/// environment the create addressed, so the SAME token in two app environments is two
/// creates — and neither id may be drawn from it.
const CLIENT_TOKEN: &str = "zz9-client-token";

/// The app environments the rows mint into. Both halves of the (`appId`,
/// `environmentName`) key differ between them, and each carries characters no
/// lowercase-hexadecimal id can contain. `AppId` is `@pattern("^d[a-z0-9]+$")`
/// `@length(1..20)` for `StartCodegenJob`, which both satisfy.
const SCOPES: [(&str, &str); 2] = [("dzz1234abcd", "staging"), ("dyy9876wxyz", "production")];

fn collection_uri(kind: Kind, app_id: &str, environment: &str) -> String {
    format!(
        "/app/{app_id}/environment/{environment}/{}",
        kind.collection()
    )
}

fn member_uri(kind: Kind, app_id: &str, environment: &str, id: &str) -> String {
    format!("{}/{id}", collection_uri(kind, app_id, environment))
}

/// Create one resource of `kind`, optionally under a client token, and answer what the
/// emulator said. The caller asserts on the answer, so a refused create fails its own case.
async fn create(
    router: &MultiServiceRouter,
    kind: Kind,
    app_id: &str,
    environment: &str,
    name: &str,
    token: Option<&str>,
) -> Answer {
    let mut uri = collection_uri(kind, app_id, environment);
    if let Some(token) = token {
        uri.push_str("?clientToken=");
        uri.push_str(token);
    }
    call(router, "POST", &uri, Some(kind.create_payload(name))).await
}

/// The id a create answered, with the create asserted to have succeeded.
async fn minted(
    router: &MultiServiceRouter,
    kind: Kind,
    app_id: &str,
    environment: &str,
    name: &str,
    token: Option<&str>,
    case: &str,
) -> String {
    let created = create(router, kind, app_id, environment, name, token).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the create must succeed, got {} with {:?}",
        created.status, created.body
    );
    let id = created.id();
    assert!(
        !id.is_empty(),
        "case {case:?}: the create must answer an id, got {:?}",
        created.body
    );
    id
}

/// Every piece of request text the id of a resource created in `app_id`/`environment`
/// under `name` could have been echoed or copied from.
fn request_text(app_id: &str, environment: &str, name: &str) -> Vec<String> {
    vec![
        app_id.to_string(),
        environment.to_string(),
        name.to_string(),
        SOURCE_ID.to_string(),
        TAG_VALUE.to_string(),
        CLIENT_TOKEN.to_string(),
    ]
}

/// The id carries none of the request's own text: a minted id is the store's, not a
/// rendering of what the caller sent.
fn assert_not_from_the_request(id: &str, app_id: &str, environment: &str, name: &str, case: &str) {
    let lowered = id.to_ascii_lowercase();
    for text in request_text(app_id, environment, name) {
        let needle = text.to_ascii_lowercase();
        assert!(
            !lowered.contains(&needle),
            "case {case:?}: the minted id {id:?} carries the request's own {text:?}"
        );
    }
}

/// The same content, minted in two app environments under one client token, gets two
/// different ids; and two creates in one app environment get two different ids. Neither id
/// carries any of the request's text.
#[tokio::test]
async fn a_minted_id_is_not_drawn_from_the_request() {
    let router = emulator();

    for kind in Kind::ALL {
        // The same create content, including the same client token, in two app
        // environments: a token is scoped to its app environment, so these are two
        // resources, and nothing in the identical request separates their ids.
        let mut across_scopes: Vec<(String, &str, &str)> = Vec::new();
        for (app_id, environment) in SCOPES {
            let case = format!("{kind:?} named Shared in {app_id}/{environment}");
            let id = minted(
                &router,
                kind,
                app_id,
                environment,
                "SharedPanelZZ",
                Some(CLIENT_TOKEN),
                &case,
            )
            .await;
            assert_not_from_the_request(&id, app_id, environment, "SharedPanelZZ", &case);
            across_scopes.push((id, app_id, environment));
        }
        assert_ne!(
            across_scopes[0].0, across_scopes[1].0,
            "case {kind:?} across {:?} and {:?}: the same content under the same client token \
             must not mint one id twice, got {:?}",
            across_scopes[0].1, across_scopes[1].1, across_scopes[0].0
        );

        // Two creates in ONE app environment. A name identifies a resource within its app
        // environment for the named kinds, so these rows differ in the one member that
        // must differ; a codegen job is unnamed, so its two creates are identical.
        let (app_id, environment) = SCOPES[0];
        let mut in_one_scope: Vec<String> = Vec::new();
        for suffix in ["FirstZZ", "SecondZZ"] {
            let name = format!("Panel{suffix}");
            let case = format!("{kind:?} named {name} in {app_id}/{environment}");
            let id = minted(&router, kind, app_id, environment, &name, None, &case).await;
            assert_not_from_the_request(&id, app_id, environment, &name, &case);
            in_one_scope.push(id);
        }
        assert_ne!(
            in_one_scope[0], in_one_scope[1],
            "case {kind:?} twice in {app_id}/{environment}: two creates must mint two ids, got \
             {:?} twice",
            in_one_scope[0]
        );
    }
}

/// A second RUN of the emulator, answering the very same create, mints a different id: the
/// value is the store's own per-run value and not a function of the request.
#[tokio::test]
async fn a_second_run_mints_a_different_id_for_the_same_create() {
    let first = emulator();
    let second = emulator();
    let (app_id, environment) = SCOPES[0];

    for kind in Kind::ALL {
        let case = format!("{kind:?} created identically in two runs");
        let here = minted(
            &first,
            kind,
            app_id,
            environment,
            "PanelZZ",
            Some(CLIENT_TOKEN),
            &case,
        )
        .await;
        let there = minted(
            &second,
            kind,
            app_id,
            environment,
            "PanelZZ",
            Some(CLIENT_TOKEN),
            &case,
        )
        .await;
        assert_ne!(
            here, there,
            "case {case:?}: two runs answering the same create must not mint the same id, got \
             {here:?} twice"
        );
    }
}

/// The id the create answered is the resource's id for life: the read reports it, and an
/// update of the resource reports it too, in the app environment that minted it.
#[tokio::test]
async fn a_minted_id_stays_the_resources_id() {
    let router = emulator();
    let (app_id, environment) = SCOPES[0];

    for kind in Kind::ALL {
        let case = format!("{kind:?} read back in {app_id}/{environment}");
        let id = minted(&router, kind, app_id, environment, "KeptPanelZZ", None, &case).await;

        let read = call(
            &router,
            "GET",
            &member_uri(kind, app_id, environment, &id),
            None,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: {id:?} must read back, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.id(),
            id,
            "case {case:?}: the read must report {id:?}, got {:?}",
            read.id()
        );

        let Some(rename) = kind.rename_payload("RenamedPanelZZ") else {
            continue;
        };
        let case = format!("{kind:?} renamed in {app_id}/{environment}");
        let updated = call(
            &router,
            "PATCH",
            &member_uri(kind, app_id, environment, &id),
            Some(rename),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the update must succeed, got {} with {:?}",
            updated.status, updated.body
        );
        assert_eq!(
            updated.id(),
            id,
            "case {case:?}: an update must not move the id, got {:?}",
            updated.id()
        );

        let read_again = call(
            &router,
            "GET",
            &member_uri(kind, app_id, environment, &id),
            None,
        )
        .await;
        assert_eq!(
            read_again.id(),
            id,
            "case {case:?}: the read after the update must still report {id:?}, got {:?}",
            read_again.id()
        );
    }
}
