// SPDX-License-Identifier: CC0-1.0

//! End-to-end test for a customer managed key applied to an EXISTING function's environment.
//!
//! RULE: `UpdateFunctionConfiguration` that puts a `KMSKeyArn` on a function that already holds
//! environment variables stores the key, settles the configuration (`LastUpdateStatus`
//! `Successful`, which the CLOCK owes), reports the key back, and the function then RUNS — its
//! variables are decryptable under that key, so the handler reads their plaintext.
//!
//! Lambda and the key service are mounted on ONE engine, so the key is the record
//! `kms:CreateKey` wrote and the decrypt Lambda performs is that service's own answer.
//!
//! Nothing here waits a span of its own: the wait for the settle looks again until the
//! configuration reports it or a generous deadline passes.


use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::durable_execution_completion::{created_key, message_of};
use crate::environment_variable_key_state::router_with_kms;
use crate::function_lifecycle::{create_function, json_call, make_activation_due, send, zip_file, ROLE};
use crate::synchronous_invoke_run::package;

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The handler of the package below: it answers the variable the function holds.
const HANDLER_SOURCE: &str =
    "import os\ndef lambda_handler(event, context):\n    return {'secret': os.environ['SECRET']}\n";

/// How long the settle is waited for.
const BUDGET: Duration = Duration::from_secs(30);

/// How long between two looks.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// RULE: a customer managed key applied to an existing function settles and the function runs
/// with its environment decryptable under that key.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_customer_key_applied_to_an_existing_function_settles_and_the_function_runs() {
    let case = "a customer key applied to an existing function";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_with_kms(&engine);
    let key_arn = created_key(&router).await;
    let name = "kms-applied-later";

    let created = create_function(
        &router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 30,
            "Environment": { "Variables": { "SECRET": "env-marker-1" } },
            "Code": { "ZipFile": zip_file(&package(HANDLER_SOURCE)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction answered {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(&engine);

    let updated = json_call(
        &router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &json!({ "KMSKeyArn": key_arn }),
    )
    .await;
    assert_eq!(
        updated.status,
        200,
        "case {case:?}: UpdateFunctionConfiguration answered {} {} ({})",
        updated.status,
        String::from_utf8_lossy(&updated.body),
        message_of(&updated)
    );

    // Poll exactly as a client waits for the update to settle.
    let deadline = Instant::now() + BUDGET;
    loop {
        let read = json_call(
            &router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: GetFunctionConfiguration answered {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let document = read.json();
        let status = document
            .get("LastUpdateStatus")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let held = document
            .get("KMSKeyArn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if status == "Successful" {
            assert_eq!(
                held, key_arn,
                "case {case:?}: expected the configuration to report the key, got {document}"
            );
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the update must settle within {BUDGET:?}, got {document}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }

    let answered = send(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        "application/json",
        b"{}".to_vec(),
        &[],
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: Invoke answered {} {}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    assert_eq!(
        answered.json().get("secret").and_then(Value::as_str),
        Some("env-marker-1"),
        "case {case:?}: expected the handler to read its variable, got {}",
        String::from_utf8_lossy(&answered.body)
    );
}
