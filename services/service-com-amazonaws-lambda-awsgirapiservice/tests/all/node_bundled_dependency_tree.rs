// SPDX-License-Identifier: CC0-1.0

//! The npm-installed DEPENDENCY TREE a `nodejs*` deployment package carries, end to end over
//! the wire: a function is created with a package whose `node_modules` holds a tree of
//! dependencies, it reaches `Active`, and one synchronous `Invoke` answers what the handler
//! computed out of them.
//!
//! RULE: a deployment package's `node_modules` tree is part of the function's own filesystem, so
//! `require` and `import` resolve from it exactly as node resolves them — a bare specifier is
//! looked for in the `node_modules` directory of the asking module and then in each one above
//! it, so a copy a dependency carries beside itself shadows the copy hoisted to the package
//! root, a scoped name is one package, and a dependency's own entry point is whichever of its
//! published ones the KIND of load activates.
//!
//! That is what an `npm install` into the deployment package produces: a hoisted top level with
//! nested copies where two dependencies want different versions. The rows differ along what the
//! rule generalises over: where in the tree the asking module sits, whether the resolved copy is
//! the hoisted or the nested one, whether the name is scoped, whether the entry point is reached
//! through `main` or through an `exports` map, and whether the load is a `require` or an
//! `import`.
//!
//! The shapes of an `exports` map itself are asserted beside this, on their own
//! (`node_runtime_module_surface`); this suite is about the TREE.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::node_invoke_run::package;

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The `Runtime` this function carries: the managed node release the recorded packages name.
const RUNTIME: &str = "nodejs22.x";

/// How long this suite waits for the function to become `Active`, and how often it looks again:
/// the transition is owed by the CLOCK, so the wait is for that CONDITION and the deadline is
/// generous — a loaded host may take far longer than an idle one.
const ACTIVE_BUDGET: Duration = Duration::from_secs(60);

/// How often that wait looks again.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// Lambda alone: nothing here reaches another service.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router
}

/// One Lambda `restJson1` call, as its status, headers and parsed body.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &[u8],
) -> (u16, http::HeaderMap, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/lambda/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_vec()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    let parsed: Value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).to_string()))
    };
    (parts.status.as_u16(), parts.headers, parsed)
}

/// Create the node function and wait until Lambda reports it `Active` — which is what a client's
/// own waiter does, because "you can't invoke or modify a function" until the state the clock
/// owes has arrived.
async fn create_function(router: &MultiServiceRouter, name: &str, entries: &[(&str, &str)]) {
    let (status, _headers, created) = lambda(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Architectures": ["x86_64"],
            "Handler": "index.handler",
            "Timeout": 30,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package(entries)),
            },
        }))
        .expect("the create body serializes"),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected HTTP 201 from CreateFunction for a package carrying a node_modules tree, got \
         {status} ({created})"
    );
    let deadline = std::time::Instant::now() + ACTIVE_BUDGET;
    loop {
        let (status, _headers, reported) = lambda(
            router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            b"",
        )
        .await;
        assert_eq!(
            status, 200,
            "expected Lambda to hold the function, got {status} ({reported})"
        );
        if reported["State"] == json!("Active") {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the function never became Active: {reported}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE, end to end: a package whose `node_modules` holds an installed tree is created, reaches
/// `Active`, and one invoke answers what its dependencies computed.
#[tokio::test]
async fn a_bundled_node_modules_tree_resolves_the_way_node_resolves_one() {
    let router = router();
    let name = "bundled-dependency-tree";
    create_function(&router, name, &package_entries()).await;
    let (status, headers, payload) = lambda(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        b"{}",
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from Invoke, got {status} ({payload})"
    );
    let signal = headers
        .get("x-amz-function-error")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    assert_eq!(
        signal, None,
        "expected the handler to succeed, got the error signal {signal:?} with {payload}"
    );
    // Each row: the case, the member of the answer, and what the resolution the member names
    // must have reached.
    let cases: &[(&str, &str, &str)] = &[
        (
            "a dependency of the package itself, through its exports map",
            "scoped",
            "@scope/tree",
        ),
        (
            "the same dependency's own dependency, which it carries beside itself",
            "transitive",
            "leaf-nested",
        ),
        (
            "the copy hoisted to the package root, which the handler's own require reaches",
            "hoisted",
            "leaf-hoisted",
        ),
        (
            "a dependency reached through the legacy main of its manifest",
            "legacy",
            "plain-main",
        ),
        (
            "a subpath of a scoped dependency",
            "deep",
            "extra",
        ),
        (
            "an ES module dependency, under the condition an import activates",
            "imported",
            "esm-dependency",
        ),
        (
            "the same dependency under the condition a require activates",
            "required",
            "cjs-dependency",
        ),
        (
            "a dependency two levels down, resolved from its own directory",
            "nested_transitive",
            "deep-leaf",
        ),
    ];
    for (case, member, expected) in cases {
        assert_eq!(
            payload[member],
            json!(expected),
            "case {case}: expected {member} to be {expected:?}, got {} in {payload}",
            payload[member]
        );
    }
    // ... and the paths the runtime reports for what it loaded are inside the task root, which
    // is where a deployment package's own tree is extracted.
    let loaded = payload["paths"].as_array().cloned().unwrap_or_default();
    assert!(
        !loaded.is_empty(),
        "expected the resolved paths of the tree, got {payload}"
    );
    for path in &loaded {
        assert!(
            path.as_str()
                .is_some_and(|held| held.starts_with("/var/task/node_modules/")),
            "expected every dependency to be resolved under the task root's own tree, got \
             {path} in {payload}"
        );
    }
}

/// The deployment package: a handler and the `node_modules` tree an `npm install` into the
/// package leaves — a hoisted top level, a nested copy of a dependency two of them want at
/// different versions, a scoped package, one that publishes an `exports` map and one that
/// publishes only a `main`, and an ES module dependency beside its CommonJS entry point.
fn package_entries() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "index.js",
            r#"
'use strict';

const tree = require('@scope/tree');
const leaf = require('leaf');
const plain = require('plainpkg');

exports.handler = async (event) => {
    const imported = await import('dualpkg');
    return {
        scoped: tree.name,
        transitive: tree.describe(),
        nested_transitive: tree.deeper(),
        hoisted: leaf.name,
        legacy: plain.name,
        deep: require('@scope/tree/extra').name,
        imported: imported.label,
        required: require('dualpkg').label,
        paths: [
            require.resolve('@scope/tree'),
            require.resolve('leaf'),
            require.resolve('plainpkg'),
        ],
    };
};
"#,
        ),
        // The hoisted copy: what the handler's own `require` reaches.
        (
            "node_modules/leaf/package.json",
            r#"{ "name": "leaf", "version": "2.0.0", "main": "index.js" }"#,
        ),
        ("node_modules/leaf/index.js", "exports.name = 'leaf-hoisted';\n"),
        // A scoped dependency that publishes its entry points through an `exports` map, and
        // whose own `require('leaf')` has to reach the copy IT carries rather than the hoisted
        // one.
        (
            "node_modules/@scope/tree/package.json",
            r#"{
  "name": "@scope/tree",
  "version": "1.0.0",
  "exports": {
    ".": "./lib/index.js",
    "./extra": "./lib/extra.js"
  }
}
"#,
        ),
        (
            "node_modules/@scope/tree/lib/index.js",
            r#"
'use strict';

const leaf = require('leaf');
const branch = require('branch');

exports.name = '@scope/tree';
exports.describe = () => leaf.name;
exports.deeper = () => branch.deeper();
"#,
        ),
        (
            "node_modules/@scope/tree/lib/extra.js",
            "exports.name = 'extra';\n",
        ),
        (
            "node_modules/@scope/tree/node_modules/leaf/package.json",
            r#"{ "name": "leaf", "version": "1.0.0", "main": "index.js" }"#,
        ),
        (
            "node_modules/@scope/tree/node_modules/leaf/index.js",
            "exports.name = 'leaf-nested';\n",
        ),
        // A dependency of that dependency, which resolves from ITS own directory and then
        // upwards — the level below the nested copy above.
        (
            "node_modules/branch/package.json",
            r#"{ "name": "branch", "version": "1.0.0", "main": "./main.js" }"#,
        ),
        (
            "node_modules/branch/main.js",
            r#"
'use strict';

const twig = require('twig');

exports.deeper = () => twig.name;
"#,
        ),
        (
            "node_modules/twig/package.json",
            r#"{ "name": "twig", "version": "1.0.0", "main": "index.js" }"#,
        ),
        ("node_modules/twig/index.js", "exports.name = 'deep-leaf';\n"),
        // A dependency that publishes nothing but a `main`, which is the legacy resolution.
        (
            "node_modules/plainpkg/package.json",
            r#"{ "name": "plainpkg", "version": "1.0.0", "main": "./entry.js" }"#,
        ),
        (
            "node_modules/plainpkg/entry.js",
            "exports.name = 'plain-main';\n",
        ),
        // A dependency published for both kinds of load, which is what a dual package is.
        (
            "node_modules/dualpkg/package.json",
            r#"{
  "name": "dualpkg",
  "version": "1.0.0",
  "type": "module",
  "exports": {
    ".": { "import": "./main.mjs", "require": "./main.cjs" }
  }
}
"#,
        ),
        (
            "node_modules/dualpkg/main.mjs",
            "export const label = 'esm-dependency';\n",
        ),
        (
            "node_modules/dualpkg/main.cjs",
            "exports.label = 'cjs-dependency';\n",
        ),
    ]
}
