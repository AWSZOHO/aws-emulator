// SPDX-License-Identifier: CC0-1.0

//! Where the HTTP status of a SUCCESS comes from, over this service's whole operation
//! surface.
//!
//! The RULE: the status a success carries is an OPERATION fact. The framework reads it from
//! that operation's own `Operation::SUCCESS_STATUS`, while the `@http` trait — the one that
//! carries a method, a URI and a modelled code slot — is baked onto a shape only where that
//! shape is an operation's INPUT. So an output shape of this service carries no `@http`
//! trait, there is no status on an output shape for anything to read, and operations the
//! model gives one and the same output answer whatever status each of them declares.
//!
//! The rows span what the rule generalises over: EVERY operation this crate implements —
//! one per `src/ops/<operation>.rs`, and the census is checked against that directory, so
//! an operation added later has to be a row — and with them every kind of answer the
//! framework renders here (a payload structure, a document, a map, a list, and an answer
//! with no body at all) and both statuses this service's successes carry.
//!
//! The operations whose output the model leaves EMPTY are the sharp case:
//! `smithy_query(query="operation",
//! operation="DeleteComponent,DeleteForm,DeleteTheme,PutMetadataFlag,TagResource,UntagResource")`
//! reports `output_shape: "Unit"` and `http: {code: 200, codeDefaulted: true}` for all six,
//! so the model gives the six of them ONE output and ONE code — and they answer more than
//! one status. A status read off an output shape, or off the modelled code slot, could not
//! do that.
//!
//! Every case goes through `MultiServiceRouter::dispatch`, so each exercises routing, the
//! handler, the persisted state and serialization exactly as a served request does. Each
//! suite in this crate carries its own request harness, so this one does too.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::state::METADATA_FEATURES;
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::{ops, EmulatedService};
use smithy_server_runtime::{MultiServiceRouter, Operation};

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment every row addresses. The app id matches the pattern the
/// codegen operations declare for it (`^d[a-z0-9]+$`), which the entity operations admit
/// too.
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The region the requests are signed for and the one account id a generated emulator
/// presents: the ARN elements the tag routes address a resource through.
const REGION: &str = "eu-west-1";
const ACCOUNT: &str = "000000000000";

/// The only `TokenProviders` value the model declares
/// (`smithy_query(query="shape",shape="TokenProviders")`), so it is the provider every
/// token route is addressed with.
const PROVIDER: &str = "figma";

/// The code the modelled `@http` trait of every operation of this service leaves in its
/// code slot — the protocol's default, which the model marks `codeDefaulted: true`
/// (quoted in this module's doc above). A status this service answers that is not this one
/// cannot have come from the model.
const MODELLED_DEFAULTED_CODE: u16 = 200;

/// The operations the model gives an output with no member at all, named in the module doc
/// above with the query that reports it. They are the rows that make the rule visible: one
/// modelled output and one modelled code across all six, more than one status answered.
const MEMBER_LESS_OUTPUT_OPERATIONS: [&str; 6] = [
    "DeleteComponent",
    "DeleteForm",
    "DeleteTheme",
    "PutMetadataFlag",
    "TagResource",
    "UntagResource",
];

/// The characters an SDK leaves as they are when it writes a value into a non-greedy
/// `@httpLabel`: the unreserved set of RFC 3986. Everything else is percent-encoded, which
/// is what makes a whole ARN one path segment.
const UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// The engine this crate's operations are constructed over, as `core/router` mounts them.
/// The generated `impl Operation` is generic over the engine, so naming one engine is what
/// lets an associated const of an operation be read at all.
type Eng = engine::InMemoryEngine;

/// What the framework knows about one operation: the schemas it serializes against, and the
/// status it declares for a success.
struct OperationFacts {
    /// The module it is implemented in, i.e. `src/ops/<module>.rs`.
    module: &'static str,
    /// The wire name, as `Operation::NAME` spells it.
    name: &'static str,
    input: &'static ::aws_smithy_schema::Schema,
    output: &'static ::aws_smithy_schema::Schema,
    /// The status the framework answers a success of this operation with.
    success_status: u16,
}

/// Read the four facts off each operation's own `impl Operation`, so nothing about them is
/// restated here: a const this suite reports is the const the framework reads.
macro_rules! operation_facts {
    ($($module:ident :: $operation:ident),* $(,)?) => {
        vec![$(OperationFacts {
            module: stringify!($module),
            name: <ops::$module::$operation<Eng> as Operation>::NAME,
            input: <ops::$module::$operation<Eng> as Operation>::INPUT_SCHEMA,
            output: <ops::$module::$operation<Eng> as Operation>::OUTPUT_SCHEMA,
            success_status: <ops::$module::$operation<Eng> as Operation>::SUCCESS_STATUS,
        }),*]
    };
}

/// Every operation this crate implements. The list is held to `src/ops/` by
/// [`the_census_covers_every_operation_module_of_this_crate`], so it cannot fall behind the
/// directory it censuses.
fn census() -> Vec<OperationFacts> {
    operation_facts![
        create_component::CreateComponent,
        create_form::CreateForm,
        create_theme::CreateTheme,
        delete_component::DeleteComponent,
        delete_form::DeleteForm,
        delete_theme::DeleteTheme,
        exchange_code_for_token::ExchangeCodeForToken,
        export_components::ExportComponents,
        export_forms::ExportForms,
        export_themes::ExportThemes,
        get_codegen_job::GetCodegenJob,
        get_component::GetComponent,
        get_form::GetForm,
        get_metadata::GetMetadata,
        get_theme::GetTheme,
        list_codegen_jobs::ListCodegenJobs,
        list_components::ListComponents,
        list_forms::ListForms,
        list_tags_for_resource::ListTagsForResource,
        list_themes::ListThemes,
        put_metadata_flag::PutMetadataFlag,
        refresh_token::RefreshToken,
        start_codegen_job::StartCodegenJob,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_component::UpdateComponent,
        update_form::UpdateForm,
        update_theme::UpdateTheme,
    ]
}

/// The facts of one operation, by its wire name.
fn facts_of<'a>(census: &'a [OperationFacts], operation: &str) -> &'a OperationFacts {
    census
        .iter()
        .find(|facts| facts.name == operation)
        .unwrap_or_else(|| panic!("case {operation:?}: the census must hold the operation"))
}

/// The file stem of every `src/ops/<operation>.rs` of this crate. `mod.rs` is the generated
/// module list rather than an operation, and the shapes live in the `types/` directory.
fn operation_modules_on_disk() -> BTreeSet<String> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ops");
    let entries = std::fs::read_dir(&directory).expect("this crate's src/ops directory");
    let mut modules = BTreeSet::new();
    for entry in entries {
        let path = entry.expect("an entry of src/ops").path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
            continue;
        }
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        if stem == "mod" {
            continue;
        }
        modules.insert(stem);
    }
    modules
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the status, and the body bytes as they reach the client.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    /// The answer's body as JSON, or `Value::Null` when it carries no body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "the answer is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&self.body)
            )
        })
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
    Answer {
        status: response.status().as_u16(),
        body: response.into_body().to_vec(),
    }
}

/// Drive one setup call and answer its body, failing the test when the setup did not
/// succeed — so a row that addresses a seeded record cannot pass against a seed that never
/// happened.
async fn seeded(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Value {
    let answered = call(router, method, uri, body).await;
    assert!(
        (200..300).contains(&answered.status),
        "seeding {case:?}: expected a success, got HTTP {} with {:?}",
        answered.status,
        answered.json()
    );
    answered.json()
}

/// The id a seeded record reports.
fn seeded_id(seed: &Value, case: &str) -> String {
    seed["id"]
        .as_str()
        .unwrap_or_else(|| panic!("seeding {case:?}: the seed must report an id, got {seed:?}"))
        .to_string()
}

fn collection_uri(collection: &str) -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/{collection}")
}

fn export_uri(collection: &str) -> String {
    format!("/export/app/{APP_ID}/environment/{ENVIRONMENT}/{collection}")
}

fn metadata_uri() -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/metadata")
}

/// The ARN of one resource of this app environment, as the tag routes address it.
fn resource_arn(collection: &str, id: &str) -> String {
    format!(
        "arn:aws:amplifyuibuilder:{REGION}:{ACCOUNT}:app/{APP_ID}/environment/{ENVIRONMENT}/\
         {collection}/{id}"
    )
}

/// The tag route of one resource: the whole ARN as one path segment.
fn tags_uri(arn: &str) -> String {
    format!("/tags/{}", utf8_percent_encode(arn, UNRESERVED))
}

/// The six members `CreateComponentData` requires.
fn component_data(name: &str) -> Value {
    json!({
        "name": name,
        "componentType": "View",
        "properties": {},
        "variants": [],
        "overrides": {},
        "bindingProperties": {},
    })
}

/// The members `CreateFormData` requires.
fn form_data(name: &str) -> Value {
    json!({
        "name": name,
        "formActionType": "create",
        "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
        "fields": {},
        "style": {},
        "sectionalElements": {},
        "schemaVersion": "1.0",
    })
}

/// A `CreateThemeData` with one value.
fn theme_data(name: &str) -> Value {
    json!({"name": name, "values": [{"key": "primaryColor", "value": {"value": "#047d95"}}]})
}

/// The smallest `StartCodegenJobData` the model admits: `renderConfig` is its only required
/// member.
fn codegen_job_data() -> Value {
    json!({"renderConfig": {"react": {}}})
}

/// One request the table drives, which must succeed.
struct Row {
    /// The operation it drives, as `Operation::NAME` spells it.
    operation: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
}

/// The `@http` trait is a property of an operation's INPUT shape: it carries the method and
/// URI the request path is read from. No output shape of this service carries one, so there
/// is no status on an output shape for the framework to read — which is why removing an
/// `@http` from an output cannot move a status, and why one output shape can serve
/// operations that answer different statuses.
///
/// The rows are every operation of this crate, taken from its own `impl Operation`.
#[test]
fn no_output_schema_of_this_service_carries_the_http_trait() {
    let census = census();
    assert!(
        !census.is_empty(),
        "the census must hold this crate's operations, got none"
    );

    for facts in &census {
        let case = facts.name;
        assert!(
            facts.output.http().is_none(),
            "case {case:?}: the success status is an operation fact, so its output shape \
             {:?} must carry no @http trait, got one naming {:?}",
            facts.output.shape_id().shape_name(),
            facts.output.http().map(::aws_smithy_schema::traits::HttpTrait::uri)
        );

        let bound = facts.input.http().unwrap_or_else(|| {
            panic!(
                "case {case:?}: the @http trait belongs to the operation's input shape, so \
                 {:?} must carry one, got none",
                facts.input.shape_id().shape_name()
            )
        });
        assert!(
            bound.uri().starts_with('/'),
            "case {case:?}: the bound URI must be a path, got {:?}",
            bound.uri()
        );
    }
}

/// The census is held to the directory it censuses: every `src/ops/<operation>.rs` of this
/// crate is a row and nothing else is, so an operation added later cannot be left out of
/// the rule under test.
#[test]
fn the_census_covers_every_operation_module_of_this_crate() {
    let censused: BTreeSet<String> = census()
        .iter()
        .map(|facts| facts.module.to_string())
        .collect();
    let on_disk = operation_modules_on_disk();
    assert_eq!(
        censused, on_disk,
        "the census must name exactly this crate's operation modules: expected {on_disk:?}, \
         got {censused:?}"
    );
}

/// Every success of this service answers the status its own operation declares, and the
/// operations the model gives one and the same empty output answer more than one status —
/// so the status is read from the operation and from nowhere else.
#[tokio::test]
async fn every_success_answers_the_status_its_operation_declares() {
    let router = emulator();
    let census = census();

    // Seeded so the read, update, delete and tag rows address records that exist. Each kind
    // gets a record the table reads and one it deletes, so no row depends on another row's
    // answer.
    let component = seeded_id(
        &seeded(
            &router,
            "a component",
            "POST",
            &collection_uri("components"),
            Some(component_data("Hero")),
        )
        .await,
        "a component",
    );
    let doomed_component = seeded_id(
        &seeded(
            &router,
            "a component to delete",
            "POST",
            &collection_uri("components"),
            Some(component_data("DoomedComponent")),
        )
        .await,
        "a component to delete",
    );
    let form = seeded_id(
        &seeded(
            &router,
            "a form",
            "POST",
            &collection_uri("forms"),
            Some(form_data("Signup")),
        )
        .await,
        "a form",
    );
    let doomed_form = seeded_id(
        &seeded(
            &router,
            "a form to delete",
            "POST",
            &collection_uri("forms"),
            Some(form_data("DoomedForm")),
        )
        .await,
        "a form to delete",
    );
    let theme = seeded_id(
        &seeded(
            &router,
            "a theme",
            "POST",
            &collection_uri("themes"),
            Some(theme_data("Studio")),
        )
        .await,
        "a theme",
    );
    let doomed_theme = seeded_id(
        &seeded(
            &router,
            "a theme to delete",
            "POST",
            &collection_uri("themes"),
            Some(theme_data("DoomedTheme")),
        )
        .await,
        "a theme to delete",
    );
    let job = seeded_id(
        &seeded(
            &router,
            "a codegen job",
            "POST",
            &collection_uri("codegen-jobs"),
            Some(codegen_job_data()),
        )
        .await,
        "a codegen job",
    );
    let exchanged = seeded(
        &router,
        "a token exchange",
        "POST",
        &format!("/tokens/{PROVIDER}"),
        Some(json!({
            "code": "seeded-access-code",
            "redirectUri": "https://example.test/callback",
            "clientId": "studio-client",
        })),
    )
    .await;
    let refresh_token = exchanged["refreshToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("seeding a token exchange: expected a refresh token, got {exchanged:?}")
        })
        .to_string();
    let tagged_arn = resource_arn("components", &component);

    let rows = vec![
        Row {
            operation: "CreateComponent",
            method: "POST",
            uri: collection_uri("components"),
            body: Some(component_data("Card")),
        },
        Row {
            operation: "GetComponent",
            method: "GET",
            uri: format!("{}/{component}", collection_uri("components")),
            body: None,
        },
        Row {
            operation: "UpdateComponent",
            method: "PATCH",
            uri: format!("{}/{component}", collection_uri("components")),
            body: Some(json!({"name": "HeroV2"})),
        },
        Row {
            operation: "ListComponents",
            method: "GET",
            uri: collection_uri("components"),
            body: None,
        },
        Row {
            operation: "ExportComponents",
            method: "GET",
            uri: export_uri("components"),
            body: None,
        },
        Row {
            operation: "DeleteComponent",
            method: "DELETE",
            uri: format!("{}/{doomed_component}", collection_uri("components")),
            body: None,
        },
        Row {
            operation: "CreateForm",
            method: "POST",
            uri: collection_uri("forms"),
            body: Some(form_data("Contact")),
        },
        Row {
            operation: "GetForm",
            method: "GET",
            uri: format!("{}/{form}", collection_uri("forms")),
            body: None,
        },
        Row {
            operation: "UpdateForm",
            method: "PATCH",
            uri: format!("{}/{form}", collection_uri("forms")),
            body: Some(json!({"name": "SignupV2"})),
        },
        Row {
            operation: "ListForms",
            method: "GET",
            uri: collection_uri("forms"),
            body: None,
        },
        Row {
            operation: "ExportForms",
            method: "GET",
            uri: export_uri("forms"),
            body: None,
        },
        Row {
            operation: "DeleteForm",
            method: "DELETE",
            uri: format!("{}/{doomed_form}", collection_uri("forms")),
            body: None,
        },
        Row {
            operation: "CreateTheme",
            method: "POST",
            uri: collection_uri("themes"),
            body: Some(theme_data("Bare")),
        },
        Row {
            operation: "GetTheme",
            method: "GET",
            uri: format!("{}/{theme}", collection_uri("themes")),
            body: None,
        },
        Row {
            operation: "UpdateTheme",
            method: "PATCH",
            uri: format!("{}/{theme}", collection_uri("themes")),
            body: Some(json!({
                "name": "Restyled",
                "values": [{"key": "primaryColor", "value": {"value": "#000000"}}],
            })),
        },
        Row {
            operation: "ListThemes",
            method: "GET",
            uri: collection_uri("themes"),
            body: None,
        },
        Row {
            operation: "ExportThemes",
            method: "GET",
            uri: export_uri("themes"),
            body: None,
        },
        Row {
            operation: "DeleteTheme",
            method: "DELETE",
            uri: format!("{}/{doomed_theme}", collection_uri("themes")),
            body: None,
        },
        Row {
            operation: "StartCodegenJob",
            method: "POST",
            uri: collection_uri("codegen-jobs"),
            body: Some(codegen_job_data()),
        },
        Row {
            operation: "GetCodegenJob",
            method: "GET",
            uri: format!("{}/{job}", collection_uri("codegen-jobs")),
            body: None,
        },
        Row {
            operation: "ListCodegenJobs",
            method: "GET",
            uri: collection_uri("codegen-jobs"),
            body: None,
        },
        Row {
            operation: "GetMetadata",
            method: "GET",
            uri: metadata_uri(),
            body: None,
        },
        Row {
            operation: "PutMetadataFlag",
            method: "PUT",
            // The catalogue is the service's own, imported rather than written out here.
            uri: format!("{}/features/{}", metadata_uri(), METADATA_FEATURES[0]),
            body: Some(json!({"newValue": "true"})),
        },
        Row {
            operation: "TagResource",
            method: "POST",
            uri: tags_uri(&tagged_arn),
            body: Some(json!({"tags": {"env": "test"}})),
        },
        Row {
            operation: "ListTagsForResource",
            method: "GET",
            uri: tags_uri(&tagged_arn),
            body: None,
        },
        Row {
            operation: "UntagResource",
            method: "DELETE",
            uri: format!("{}?tagKeys=env", tags_uri(&tagged_arn)),
            body: None,
        },
        Row {
            operation: "ExchangeCodeForToken",
            method: "POST",
            uri: format!("/tokens/{PROVIDER}"),
            body: Some(json!({
                "code": "another-access-code",
                "redirectUri": "https://example.test/callback",
                "clientId": "studio-client",
            })),
        },
        Row {
            operation: "RefreshToken",
            method: "POST",
            uri: format!("/tokens/{PROVIDER}/refresh"),
            body: Some(json!({"token": refresh_token, "clientId": "studio-client"})),
        },
    ];

    // The status each operation answered, so the classes below are read off the wire rather
    // than off the consts they are compared with.
    let mut answered_statuses: BTreeMap<&'static str, u16> = BTreeMap::new();

    for row in rows {
        let case = row.operation;
        let facts = facts_of(&census, case);
        let answered = call(&router, row.method, &row.uri, row.body.clone()).await;
        assert!(
            (200..300).contains(&answered.status),
            "case {case:?}: the row must drive a SUCCESS, got HTTP {} with {:?}",
            answered.status,
            answered.json()
        );
        assert_eq!(
            answered.status, facts.success_status,
            "case {case:?}: a success carries the status the operation declares \
             ({}), got {} with {:?}",
            facts.success_status,
            answered.status,
            answered.json()
        );
        answered_statuses.insert(case, answered.status);
    }

    let driven: BTreeSet<&str> = answered_statuses.keys().copied().collect();
    let censused: BTreeSet<&str> = census.iter().map(|facts| facts.name).collect();
    assert_eq!(
        driven, censused,
        "every operation of this crate must be driven: expected {censused:?}, got {driven:?}"
    );

    // One modelled output and one modelled code across the six, more than one status
    // answered: the status is the operation's, not the shape's and not the model's.
    let classes: BTreeSet<u16> = MEMBER_LESS_OUTPUT_OPERATIONS
        .iter()
        .map(|operation| {
            answered_statuses
                .get(operation)
                .copied()
                .unwrap_or_else(|| panic!("case {operation:?}: the table must drive it"))
        })
        .collect();
    assert!(
        classes.len() > 1,
        "case \"an empty modelled output\": the six operations the model gives one output \
         and one code answer the status each of them declares, so they cannot share a \
         single status, got {classes:?}"
    );
    assert!(
        classes
            .iter()
            .any(|status| *status != MODELLED_DEFAULTED_CODE),
        "case \"an empty modelled output\": at least one of the six must answer a status the \
         modelled code slot does not carry ({MODELLED_DEFAULTED_CODE}), got {classes:?}"
    );
}
