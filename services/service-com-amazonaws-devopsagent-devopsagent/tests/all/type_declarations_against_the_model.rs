// SPDX-License-Identifier: CC0-1.0

//! This crate's SHAPE DECLARATIONS against the models they are generated from — the
//! invariant a refresh of the model snapshot has to leave standing.
//!
//! The rule under test, stated over every type module rather than over the one shape a
//! refresh last collided on: each shape this service declares is declared EXACTLY ONCE
//! across `src/ops/types/`, from the one model document that declares it, and a declaration
//! generated from this crate's overlay model (`smithy-model/local-additions.json`, see
//! `smithy-model/LOCAL-ADDITIONS.md`) lives in a module no refresh rewrites — so a refresh
//! that re-renders the snapshot's own shapes can neither declare a shape twice nor take a
//! member off the wire.
//!
//! A second declaration of one shape is how the last refresh showed up: the snapshot's
//! rendering of `Asset` landed beside the overlay's, each with its own member list, and the
//! two resolved through the same glob re-export. The tests below state the rule for every
//! shape at once — the rows are the crate's own type modules and the shapes each declares,
//! read out of the source and the models rather than listed here — so the next refresh is
//! judged the same way.
//!
//! The last test drives the asset plane over HTTP, so the rule is pinned where it is
//! observable: what a response projects for an asset is the member list of the declaration
//! the codec serializes through, the members the snapshot omits included.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The model snapshot the generated type modules are rendered from, embedded at compile time
/// so a declaration is checked against the snapshot itself rather than a copy of it.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-devopsagent-devopsagent.json"
));

/// This crate's overlay model, which the hand-written declarations name.
const OVERLAY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions.json"
));

/// The file name each embedded model carries in a `smithy_model!` invocation.
const SNAPSHOT_FILE: &str = "com-amazonaws-devopsagent-devopsagent.json";
const OVERLAY_FILE: &str = "local-additions.json";

/// The marker line a module rendered by the scaffold generator carries, and a hand-written
/// module does not: a module carrying it is rewritten by the next refresh. Matched as the
/// generator writes it — at the head of a module-doc line — so a module that only MENTIONS
/// the marker in its prose is not taken for a generated one.
const GENERATED_MARKER: &str = "//! @generated";

/// A SigV4 credential scope naming this service's signing name (`aidevops`), which is how
/// the router resolves which service claims a request. Signature verification is switched
/// off for these tests, so the signature is a placeholder.
const AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// A second caller, so the change that fills the member reported for the identity that last
/// changed an asset is made by another principal than the create.
const OTHER_AUTHORIZATION: &str = concat!(
    "AWS4-HMAC-SHA256 Credential=AKIDSECONDCALLER/20260101/us-west-2/aidevops/aws4_request, ",
    "SignedHeaders=host, Signature=0123456789abcdef"
);

/// One shape declaration found in this crate's source: where it is declared, which model it
/// is generated from, and the Rust fields it carries.
#[derive(Debug)]
struct Declaration {
    /// The type module's file name, as a failure reports it.
    module: String,
    /// The shape id the declaration names.
    shape: String,
    /// The model file the module's `smithy_model!` names.
    model_file: String,
    /// Whether the module carries the generator's marker.
    generated: bool,
    /// The declared fields, for a structure; `None` for a union, whose variants are named
    /// for the member they carry rather than being one member each.
    fields: Option<Vec<String>>,
}

/// The `shapes` object of one model document.
fn model_shapes(model: &str) -> Value {
    let parsed: Value = serde_json::from_str(model).expect("a model document must be JSON");
    Value::Object(
        parsed["shapes"]
            .as_object()
            .expect("a model document must carry a shapes object")
            .clone(),
    )
}

/// The text between the first pair of double quotes on `line`.
fn quoted(line: &str) -> String {
    let rest = line
        .split_once('"')
        .unwrap_or_else(|| panic!("a quoted argument on {line:?}"))
        .1;
    rest.split_once('"')
        .unwrap_or_else(|| panic!("a closing quote on {line:?}"))
        .0
        .to_string()
}

/// A member or field name with its case and word separators dropped (`asset_id` and
/// `assetId` both become `assetid`), so a Rust field is compared with the model member it
/// renders WITHOUT this test restating the generator's naming convention.
fn normalised(name: &str) -> String {
    name.trim_start_matches("r#")
        .chars()
        .filter(|c| *c != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Every shape declaration under `src/ops/types/`, read out of the crate's own source.
///
/// The modules are the rows: `mod.rs` declares no shape and is skipped, and every other
/// file names exactly one model in a `smithy_model!` invocation and declares its shapes with
/// `#[smithy_macros::smithy(shape = …)]` (a structure) or `union_for = …` (a union).
fn declarations() -> Vec<Declaration> {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ops/types");
    let mut modules: Vec<std::path::PathBuf> = std::fs::read_dir(&directory)
        .unwrap_or_else(|e| panic!("this crate's {} is readable: {e}", directory.display()))
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
        .filter(|path| path.file_name().is_some_and(|name| name != "mod.rs"))
        .collect();
    modules.sort();
    assert!(
        !modules.is_empty(),
        "this crate declares its shapes in {}, which holds no module",
        directory.display()
    );

    let mut found = Vec::new();
    for path in modules {
        let module = path
            .file_name()
            .expect("a file name")
            .to_string_lossy()
            .to_string();
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("module {module} is readable: {e}"));
        let generated = source
            .lines()
            .any(|line| line.trim_start().starts_with(GENERATED_MARKER));
        let lines: Vec<&str> = source.lines().collect();

        let declaring: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.trim_start().starts_with("#[smithy_macros::smithy("))
            .map(|(index, _)| index)
            .collect();
        if declaring.is_empty() {
            // A module that declares no shape: this service has two that hold only the form a
            // value crosses the wire in, which is not a shape and names no model.
            continue;
        }

        let models: Vec<String> = lines
            .iter()
            .filter(|line| line.trim_start().starts_with("smithy_macros::smithy_model!("))
            .map(|line| {
                quoted(line)
                    .rsplit('/')
                    .next()
                    .expect("a model path names a file")
                    .to_string()
            })
            .collect();
        assert_eq!(
            models.len(),
            1,
            "module {module} must name exactly one model to generate its declarations from, \
             names {models:?}"
        );
        let model_file = models[0].clone();

        for index in declaring {
            let shape = quoted(lines[index]);
            let item = lines[index + 1..]
                .iter()
                .position(|l| l.starts_with("pub struct ") || l.starts_with("pub enum "))
                .map(|offset| index + 1 + offset)
                .unwrap_or_else(|| panic!("module {module}: {shape} declares no Rust item"));
            let fields = lines[item].starts_with("pub struct ").then(|| {
                lines[item + 1..]
                    .iter()
                    .map(|l| l.trim())
                    .take_while(|l| *l != "}")
                    .filter(|l| l.starts_with("pub "))
                    .map(|l| {
                        l["pub ".len()..]
                            .split_once(':')
                            .unwrap_or_else(|| panic!("module {module}: a field on {l:?}"))
                            .0
                            .trim()
                            .to_string()
                    })
                    .collect()
            });
            found.push(Declaration {
                module: module.clone(),
                shape,
                model_file: model_file.clone(),
                generated,
                fields,
            });
        }
    }
    assert!(
        !found.is_empty(),
        "this crate's type modules must declare at least one shape"
    );
    found
}

/// RULE: each shape is declared exactly once across this crate's type modules.
///
/// Two declarations of one shape resolve through the same glob re-export of `types/mod.rs`,
/// so which member list reaches the wire stops being decided by the crate at all.
#[test]
fn each_shape_is_declared_exactly_once_across_the_type_modules() {
    let mut by_shape: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for declaration in declarations() {
        by_shape
            .entry(declaration.shape.clone())
            .or_default()
            .push(declaration.module.clone());
    }
    let duplicated: Vec<(&String, &Vec<String>)> = by_shape
        .iter()
        .filter(|(_, modules)| modules.len() > 1)
        .collect();
    assert!(
        duplicated.is_empty(),
        "every shape is declared once; these are declared in more than one module: \
         {duplicated:?}"
    );
}

/// RULE: a declaration is generated from a model that DECLARES the shape, and one generated
/// from this crate's overlay model lives in a module no refresh rewrites.
///
/// A declaration naming the snapshot for a shape the snapshot does not declare cannot be
/// generated at all; one naming the overlay from a module carrying the generator's marker is
/// lost the next time the generator writes that module.
#[test]
fn each_declaration_names_the_model_that_declares_its_shape() {
    let snapshot = model_shapes(SNAPSHOT);
    let overlay = model_shapes(OVERLAY);

    for declaration in declarations() {
        let Declaration {
            module,
            shape,
            model_file,
            generated,
            ..
        } = &declaration;
        let model = match model_file.as_str() {
            SNAPSHOT_FILE => &snapshot,
            OVERLAY_FILE => &overlay,
            other => panic!(
                "module {module} generates its declarations from {other}, which is neither \
                 this crate's model snapshot nor its overlay"
            ),
        };
        assert!(
            !model[shape].is_null(),
            "module {module} declares {shape} from {model_file}, which does not declare it"
        );
        if model_file == OVERLAY_FILE {
            assert!(
                !generated,
                "module {module} declares {shape} from the overlay, so it must be a \
                 hand-written module a refresh leaves alone, but it carries the generator's \
                 marker"
            );
        }
    }
}

/// RULE: a structure's declared fields are exactly the members of the shape in the model it
/// is generated from — no member the model declares left off the wire, and no field the
/// model has no member for.
///
/// Compared with case and separators dropped on both sides, so the rule is the member LIST
/// rather than the generator's spelling of a name.
#[test]
fn each_structure_declares_exactly_the_members_of_its_modelled_shape() {
    let snapshot = model_shapes(SNAPSHOT);
    let overlay = model_shapes(OVERLAY);

    for declaration in declarations() {
        let Some(fields) = &declaration.fields else {
            continue;
        };
        let module = &declaration.module;
        let shape = &declaration.shape;
        let model = if declaration.model_file == OVERLAY_FILE {
            &overlay
        } else {
            &snapshot
        };
        let mut declared: Vec<String> = fields.iter().map(|field| normalised(field)).collect();
        let mut modelled: Vec<String> = model[shape]["members"]
            .as_object()
            .map(|members| members.keys().map(|member| normalised(member)).collect())
            .unwrap_or_default();
        declared.sort();
        modelled.sort();
        assert_eq!(
            declared, modelled,
            "module {module}: {shape} declares the fields {fields:?}, which are not the \
             members {:?} its model declares",
            model[shape]["members"]
                .as_object()
                .map(|members| members.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default()
        );
    }
}

/// One emulator: a single shared engine behind the production router.
fn new_router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_devopsagent_devopsagent::EmulatedService::new(Arc::new(
            engine::InMemoryEngine::new(),
        )),
    );
    router
}

/// Send one request signed with `authorization` and return its status and parsed body.
async fn call_as(
    router: &MultiServiceRouter,
    authorization: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .as_ref()
        .map(|b| Bytes::from(serde_json::to_vec(b).expect("serialize request body")))
        .unwrap_or_default();
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "aidevops.us-west-2.amazonaws.com")
        .header("authorization", authorization);
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("build request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            panic!(
                "response body is not JSON ({e}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The member names the model this crate declares `Asset` from gives it.
fn modelled_asset_members() -> Vec<String> {
    let overlay = model_shapes(OVERLAY);
    let mut members: Vec<String> = overlay["com.amazonaws.devopsagent#Asset"]["members"]
        .as_object()
        .expect("the overlay declares Asset's members")
        .keys()
        .cloned()
        .collect();
    members.sort();
    members
}

/// The keys one projection of an asset carries, sorted.
fn projected_members(case: &str, body: &Value, pointer: &str) -> Vec<String> {
    let projection = body
        .pointer(pointer)
        .unwrap_or_else(|| panic!("case {case:?}: no {pointer} in {body}"));
    let mut members: Vec<String> = projection
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: {pointer} is {projection}, not an object"))
        .keys()
        .cloned()
        .collect();
    members.sort();
    members
}

/// RULE, on the wire: a response projecting an asset carries the members of the shape the
/// codec serializes it through — the two the snapshot omits included, once the change that
/// fills the second has been made.
///
/// The rows are the three implemented operations whose output projects an `Asset`
/// (`CreateAsset`, `UpdateAsset`, `GetAsset`; `ListAssets` is still a scaffold stub and owns
/// its own issue), and the expected member list is read out of the model rather than written
/// here, so a refresh that adds a member to the shape is judged against the wire.
#[tokio::test]
async fn every_asset_projection_carries_the_members_of_the_shape_it_is_serialized_through() {
    let router = new_router();
    let (status, space) = call_as(
        &router,
        AUTHORIZATION,
        "POST",
        "/v1/agentspaces",
        Some(json!({"name": "type-declarations"})),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from CreateAgentSpace, got {status}: {space}"
    );
    let space = space["agentSpace"]["agentSpaceId"]
        .as_str()
        .expect("an agentSpaceId")
        .to_string();

    let expected = modelled_asset_members();
    let (status, created) = call_as(
        &router,
        AUTHORIZATION,
        "POST",
        &format!("/asset/agent-space/{space}/assets"),
        Some(json!({
            "assetType": "artifact",
            "metadata": {"title": "declared members"},
            "content": {"file": {"path": "doc.md", "body": {"text": "# first"}}},
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected 201 from CreateAsset, got {status}: {created}"
    );
    let asset = created["asset"]["assetId"]
        .as_str()
        .unwrap_or_else(|| panic!("no asset.assetId in {created}"))
        .to_string();
    let uri = format!("/asset/agent-space/{space}/assets/{asset}");

    // Before anything has changed the asset, every member but the one reporting the identity
    // that last changed it is projected: that one is absent until there is a change to
    // attribute.
    let at_create = projected_members("CreateAsset", &created, "/asset");
    let without_editor: Vec<String> = expected
        .iter()
        .filter(|member| *member != "editor")
        .cloned()
        .collect();
    assert_eq!(
        at_create, without_editor,
        "case \"CreateAsset\": a created asset projects {without_editor:?}, got {at_create:?}"
    );

    // A change by another caller fills the last member, so every modelled member is projected
    // — by the change's own response and by a later read alike.
    let (status, updated) = call_as(
        &router,
        OTHER_AUTHORIZATION,
        "PATCH",
        &uri,
        Some(json!({"metadata": {"title": "edited"}})),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from UpdateAsset, got {status}: {updated}"
    );
    let (status, read) = call_as(&router, AUTHORIZATION, "GET", &uri, None).await;
    assert_eq!(
        status, 200,
        "expected 200 from GetAsset, got {status}: {read}"
    );

    for (case, body) in [("UpdateAsset", &updated), ("GetAsset", &read)] {
        let projected = projected_members(case, body, "/asset");
        assert_eq!(
            projected, expected,
            "case {case:?}: a changed asset projects every modelled member {expected:?}, got \
             {projected:?}"
        );
    }
}
