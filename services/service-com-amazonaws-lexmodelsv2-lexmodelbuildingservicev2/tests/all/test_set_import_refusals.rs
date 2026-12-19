// SPDX-License-Identifier: CC0-1.0

//! What `StartImport` REFUSES for a test-set import, asserted over a TABLE of inputs rather
//! than over one recorded case:
//!
//! * "The name of the test set" identifies one set, so an import under the strategy that does
//!   not overwrite an existing resource is refused where another test set already holds the
//!   name it asks for — the modelled `ConflictException`, naming the set that holds it and
//!   the name the request asked for — and no job is recorded for the id it was started under;
//! * "You can only add tags when you import/generate a new test set"
//!   (`smithy_query(query="shape",shape="TestSetImportResourceSpecification")`), so an import
//!   under the strategy that REPLACES what an existing set holds is refused where it carries
//!   tags — the modelled `ValidationException`, stated in fixed text — and the set it
//!   addressed keeps the turns and the tags it already had. The same import without tags is
//!   served and replaces the turns.
//!
//! Every import here reads a CSV staged in the caller's own bucket, exactly as a client
//! stages one before importing a test set from it.

use serde_json::{json, Value};
use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::bot_lifecycle::{call, create_body, emulator, error_code, member, text};

/// The Region the suite's credential scope names, and so the Region the ARNs it builds carry
/// (`crate::bot_lifecycle::AUTHORIZATION`).
const REGION: &str = "us-east-1";

/// The ARN of a test set: `arn:aws:lex:<region>:<account>:test-set/<testSetId>`.
fn test_set_arn(test_set_id: &str) -> String {
    format!(
        "arn:aws:lex:{REGION}:{}:{}/{test_set_id}",
        ::emulator_server::emulator_account_id(),
        state::TEST_SET_ARN_RESOURCE_TYPE
    )
}

/// The tagging routes' URI, `/tags/{resourceARN}`, with the ARN percent-encoded into the
/// label the way an SDK encodes an `@httpLabel` value.
fn tags_uri(resource_arn: &str) -> String {
    format!(
        "/tags/{}",
        ::percent_encoding::utf8_percent_encode(resource_arn, ::percent_encoding::NON_ALPHANUMERIC)
    )
}

/// The tags the tagging plane reports for one resource, read through
/// `ListTagsForResource` (`GET /tags/{resourceARN}`).
async fn listed_tags(router: &MultiServiceRouter, case: &str, resource_arn: &str) -> Value {
    let (status, read) = call(router, "GET", &tags_uri(resource_arn), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListTagsForResource to answer 200, got {status} {read:?}"
    );
    member(&read, "tags")
}

/// The bucket this suite stages a test set's own CSV file in.
const BUCKET: &str = "lex-test-set-import-refusals";

/// The CSV of two turns every row imports first, in the layout a test-set file carries.
const TWO_TURNS: &str = "Conversation Id,Source,Input,Expected Output Intent\n\
                         c-1,Agent,What can I help you with?,\n\
                         c-1,User,I would like to order flowers,OrderFlowers\n";

/// A CSV of three turns, which is what the import that REPLACES a set's turns reads.
const THREE_TURNS: &str = "Conversation Id,Source,Input,Expected Output Intent\n\
                           c-2,Agent,What can I help you with?,\n\
                           c-2,User,I would like to order a pizza,OrderPizza\n\
                           c-2,Agent,What size?,\n";

/// Stage `document` at one path of the object store this emulator serves, as a caller
/// staging a file does, and answer the status of the write.
async fn stage(router: &MultiServiceRouter, path: &str, document: &[u8]) -> u16 {
    let request = http::Request::builder()
        .method("PUT")
        .uri(path)
        .header("host", "s3.us-east-1.amazonaws.com")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/s3/aws4_request, \
             SignedHeaders=host, Signature=0000",
        )
        .header("content-length", document.len().to_string())
        .body(bytes::Bytes::copy_from_slice(document))
        .expect("the staging request builds");
    router.dispatch(request).await.status().as_u16()
}

/// Ask for an upload URL and answer the `importId` it issued, which is the id an import is
/// started under.
async fn issued_import_id(router: &MultiServiceRouter, case: &str) -> String {
    let (status, issued) = call(router, "POST", "/createuploadurl", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateUploadUrl to answer 200, got {status} {issued:?}"
    );
    text(&issued, "importId")
}

/// A `testSetImportResourceSpecification` naming `test_set_name`, reading `path` of the
/// staged bucket, with the tags `tags` names, if any.
fn specification(test_set_name: &str, path: &str, tags: Option<Value>) -> Value {
    let mut body = json!({
        "testSetName": test_set_name,
        "roleArn": text(&create_body("RoleProbe", 300, json!({})), "roleArn"),
        "modality": state::TEST_SET_MODALITY_TEXT,
        "storageLocation": { "s3BucketName": BUCKET, "s3Path": format!("stored/{test_set_name}") },
        "importInputLocation": { "s3BucketName": BUCKET, "s3Path": path },
    });
    if let Some(tags) = tags {
        body.as_object_mut()
            .expect("the specification is a JSON object")
            .insert("testSetTags".to_string(), tags);
    }
    json!({ "testSetImportResourceSpecification": body })
}

/// Start one import of that specification under `merge_strategy`.
async fn start(
    router: &MultiServiceRouter,
    import_id: &str,
    specification: Value,
    merge_strategy: &str,
) -> (u16, Value) {
    call(
        router,
        "PUT",
        "/imports",
        Some(json!({
            "importId": import_id,
            "resourceSpecification": specification,
            "mergeStrategy": merge_strategy,
        })),
    )
    .await
}

/// Stage the two files every case reads and answer the emulator serving them.
async fn staged() -> MultiServiceRouter {
    let router = emulator();
    assert_eq!(
        stage(&router, &format!("/{BUCKET}"), b"").await,
        200,
        "expected the bucket the files are staged in to be created"
    );
    for (path, document) in [
        ("input/two.csv", TWO_TURNS),
        ("input/three.csv", THREE_TURNS),
    ] {
        assert_eq!(
            stage(&router, &format!("/{BUCKET}/{path}"), document.as_bytes()).await,
            200,
            "expected {path} to be staged"
        );
    }
    router
}

/// The test set the id names, read back through `DescribeTestSet`.
async fn described_test_set(router: &MultiServiceRouter, case: &str, test_set_id: &str) -> Value {
    let (status, read) = call(router, "GET", &format!("/testsets/{test_set_id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeTestSet to answer 200, got {status} {read:?}"
    );
    read
}

/// Read the import back until it reports a status nothing further is owed from, or a
/// generous deadline passes, and answer that status — the transition the clock owes is
/// materialised by the next read, so this looks AGAIN rather than waiting a fixed time.
async fn settled_import_status(
    router: &MultiServiceRouter,
    case: &str,
    import_id: &str,
) -> (String, Value) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let (status, described) = call(router, "GET", &format!("/imports/{import_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeImport to answer 200, got {status} {described:?}"
        );
        let reported = text(&described, "importStatus");
        if reported != state::IMPORT_STATUS_IN_PROGRESS {
            return (reported, described);
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected import {import_id} to reach a terminal status, got \
             {described:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// Import one test set of two turns under `test_set_name` and answer its minted id.
async fn imported_test_set(
    router: &MultiServiceRouter,
    case: &str,
    test_set_name: &str,
    tags: Option<Value>,
) -> String {
    let import_id = issued_import_id(router, case).await;
    let (status, started) = start(
        router,
        &import_id,
        specification(test_set_name, "input/two.csv", tags),
        state::MERGE_STRATEGY_FAIL_ON_CONFLICT,
    )
    .await;
    assert_eq!(
        (status, text(&started, "importStatus")),
        (202, state::IMPORT_STATUS_IN_PROGRESS.to_string()),
        "case {case:?}: expected the first import to be accepted, got {status} {started:?}"
    );
    let (reported, described) = settled_import_status(router, case, &import_id).await;
    assert_eq!(
        reported,
        state::IMPORT_STATUS_COMPLETED,
        "case {case:?}: expected the creating import to complete, got {described:?}"
    );
    let test_set_id = text(&described, "importedResourceId");
    assert!(
        !test_set_id.is_empty(),
        "case {case:?}: expected the import to report the test set it created, got {described:?}"
    );
    test_set_id
}

/// What `DescribeImport` answers for an id no job was recorded under, which is what a refused
/// import leaves behind: the import read's own sentence under its modelled 404.
async fn assert_no_job_recorded(router: &MultiServiceRouter, case: &str, import_id: &str) {
    let (status, described) = call(router, "GET", &format!("/imports/{import_id}"), None).await;
    assert_eq!(
        (
            status,
            error_code(&described).to_string(),
            text(&described, "message"),
        ),
        (
            404,
            "ResourceNotFoundException".to_string(),
            state::IMPORT_NOT_FOUND_MESSAGE.to_string(),
        ),
        "case {case:?}: a refused import records no job, got {status} {described:?}"
    );
}

#[tokio::test]
async fn an_import_is_refused_where_a_test_set_already_holds_the_name_it_asks_for() {
    let router = staged().await;

    // One row per shape of the name the import asks for, each satisfying the modelled
    // `testSetName` (len 1..100, `^([0-9a-zA-Z][_-]?){1,100}$`).
    let rows: [(&str, &str); 3] = [
        ("a name of letters", "TurnsAlpha"),
        ("a name carrying a separator", "a-b"),
        ("the shortest name a set may carry", "Z"),
    ];

    for (case, test_set_name) in rows {
        let test_set_id = imported_test_set(&router, case, test_set_name, None).await;

        // A second import of the SAME name, under the strategy that does not overwrite what
        // exists, is refused naming the set that holds the name and the name asked for.
        let import_id = issued_import_id(&router, case).await;
        let (status, refused) = start(
            &router,
            &import_id,
            specification(test_set_name, "input/three.csv", None),
            state::MERGE_STRATEGY_FAIL_ON_CONFLICT,
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&refused).to_string(),
                text(&refused, "message"),
            ),
            (
                409,
                "ConflictException".to_string(),
                state::test_set_name_taken(&test_set_id, test_set_name),
            ),
            "case {case:?}: expected the colliding import to be refused naming the set that \
             holds the name, got {status} {refused:?}"
        );
        assert_no_job_recorded(&router, case, &import_id).await;

        // The set that holds the name is untouched, and it is the only one holding it.
        let read = described_test_set(&router, case, &test_set_id).await;
        assert_eq!(
            (text(&read, "testSetName"), member(&read, "numTurns")),
            (test_set_name.to_string(), json!(2)),
            "case {case:?}: the refused import changed nothing, got {read:?}"
        );
        let (status, listed) = call(&router, "POST", "/testsets", Some(json!({}))).await;
        let holders = listed
            .get("testSets")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|summary| text(summary, "testSetName") == test_set_name)
            .count();
        assert_eq!(
            (status, holders),
            (200, 1),
            "case {case:?}: exactly one test set holds the name, got {status} {listed:?}"
        );

        // The refusal consumed nothing: the very id it was started under still starts an
        // import, and the strategy that DOES replace what the name holds is served under it,
        // keeping the set's identifier and replacing its turns.
        let (status, retried) = start(
            &router,
            &import_id,
            specification(test_set_name, "input/three.csv", None),
            state::MERGE_STRATEGY_OVERWRITE,
        )
        .await;
        assert_eq!(
            (status, text(&retried, "importStatus")),
            (202, state::IMPORT_STATUS_IN_PROGRESS.to_string()),
            "case {case:?}: expected the overwriting retry to be served, got {status} \
             {retried:?}"
        );
        let (reported, described) = settled_import_status(&router, case, &import_id).await;
        assert_eq!(
            (reported, text(&described, "importedResourceId")),
            (state::IMPORT_STATUS_COMPLETED.to_string(), test_set_id.clone()),
            "case {case:?}: expected the retry to complete on the set that holds the name, \
             got {described:?}"
        );
        let read = described_test_set(&router, case, &test_set_id).await;
        assert_eq!(
            member(&read, "numTurns"),
            json!(3),
            "case {case:?}: the overwriting retry replaces the turns, got {read:?}"
        );
    }
}

#[tokio::test]
async fn an_overwriting_import_carrying_tags_is_refused_and_replaces_nothing() {
    let router = staged().await;
    let case = "the tagged overwrite";
    let created_with = json!({ "team": "voice" });
    let test_set_id = imported_test_set(
        &router,
        case,
        "OverwrittenSet",
        Some(created_with.clone()),
    )
    .await;
    // The tags the creating import carried are the test set's, and the tagging plane serves
    // them: a test set is one of the resources this control plane names by ARN.
    assert_eq!(
        listed_tags(&router, case, &test_set_arn(&test_set_id)).await,
        created_with,
        "the creating import's tags must be the ones the tagging plane reports"
    );

    // One row per shape of the tags an overwriting import carries, and one whose name no test
    // set holds at all: the refusal is of the REQUEST — tags beside the strategy that
    // overwrites — so what state holds does not decide it.
    let rows: Vec<(&str, &str, Value)> = vec![
        ("one tag", "OverwrittenSet", json!({ "team": "voice" })),
        (
            "several tags",
            "OverwrittenSet",
            json!({ "team": "voice", "stage": "canary" }),
        ),
        (
            "a tag whose value is empty",
            "OverwrittenSet",
            json!({ "stage": "" }),
        ),
        (
            "a name no test set holds",
            "UnheldName",
            json!({ "team": "voice" }),
        ),
    ];

    let mut refused_import_id = String::new();
    for (row, test_set_name, tags) in rows {
        let import_id = issued_import_id(&router, row).await;
        let (status, refused) = start(
            &router,
            &import_id,
            specification(test_set_name, "input/three.csv", Some(tags)),
            state::MERGE_STRATEGY_OVERWRITE,
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&refused).to_string(),
                text(&refused, "message"),
            ),
            (
                400,
                "ValidationException".to_string(),
                state::TEST_SET_TAGS_NOT_SUPPORTED_ON_OVERWRITE_MESSAGE.to_string(),
            ),
            "case {row:?}: expected the tagged overwrite to be refused in fixed text, got \
             {status} {refused:?}"
        );
        assert_no_job_recorded(&router, row, &import_id).await;

        // The set the import addressed still holds the turns of the file it was created from.
        let read = described_test_set(&router, row, &test_set_id).await;
        assert_eq!(
            (text(&read, "testSetName"), member(&read, "numTurns")),
            ("OverwrittenSet".to_string(), json!(2)),
            "case {row:?}: the refused overwrite replaced nothing, got {read:?}"
        );
        refused_import_id = import_id;
    }

    // The same import WITHOUT tags is served, started under the very id the refusal left
    // unused — a refused start consumes nothing, so the id it was started under is still an
    // id an import can be started under. It replaces the turns of the set that holds the
    // name, keeping its identifier — and the tags it was created with are the ones it keeps,
    // because only an import that CREATES a test set writes tags.
    let import_id = refused_import_id;
    let (status, started) = start(
        &router,
        &import_id,
        specification("OverwrittenSet", "input/three.csv", None),
        state::MERGE_STRATEGY_OVERWRITE,
    )
    .await;
    assert_eq!(
        (status, text(&started, "importStatus")),
        (202, state::IMPORT_STATUS_IN_PROGRESS.to_string()),
        "the untagged overwrite must be served, got {status} {started:?}"
    );
    let (reported, described) = settled_import_status(&router, case, &import_id).await;
    assert_eq!(
        reported,
        state::IMPORT_STATUS_COMPLETED,
        "the untagged overwrite must complete, got {described:?}"
    );
    let read = described_test_set(&router, case, &test_set_id).await;
    assert_eq!(
        (text(&read, "testSetId"), member(&read, "numTurns")),
        (test_set_id.clone(), json!(3)),
        "the untagged overwrite replaces the turns of the set that holds the name, got {read:?}"
    );
    assert_eq!(
        listed_tags(&router, case, &test_set_arn(&test_set_id)).await,
        created_with,
        "the overwritten set keeps the tags its creating import gave it"
    );
}

#[tokio::test]
async fn the_tags_of_a_test_set_are_edited_through_the_tagging_plane() {
    let router = staged().await;
    let case = "the tagged test set";
    let test_set_id = imported_test_set(
        &router,
        case,
        "TaggedSet",
        Some(json!({ "team": "voice", "stage": "canary" })),
    )
    .await;
    let arn = test_set_arn(&test_set_id);

    // One row per EDIT of the set the rule generalises over: adding a key, replacing the
    // value of a key already carried, doing both at once, removing a carried key and removing
    // a key the set never carried. Each row states the tags the edit writes, the keys it
    // removes and the set the test set carries afterwards.
    let rows: Vec<(&str, Value, Vec<&str>, Value)> = vec![
        (
            "adding a key the set does not carry",
            json!({ "owner": "workbench" }),
            vec![],
            json!({ "team": "voice", "stage": "canary", "owner": "workbench" }),
        ),
        (
            "replacing the value of a carried key",
            json!({ "stage": "prod" }),
            vec![],
            json!({ "team": "voice", "stage": "prod", "owner": "workbench" }),
        ),
        (
            "adding and replacing at once",
            json!({ "stage": "canary", "wave": "2" }),
            vec![],
            json!({ "team": "voice", "stage": "canary", "owner": "workbench", "wave": "2" }),
        ),
        (
            "removing a carried key",
            json!({}),
            vec!["owner"],
            json!({ "team": "voice", "stage": "canary", "wave": "2" }),
        ),
        (
            "removing a key the set never carried and one it does",
            json!({}),
            vec!["absent", "wave"],
            json!({ "team": "voice", "stage": "canary" }),
        ),
    ];

    for (row, written, removed, expected) in rows {
        if written.as_object().is_some_and(|tags| !tags.is_empty()) {
            let (status, answer) = call(
                &router,
                "POST",
                &tags_uri(&arn),
                Some(json!({ "tags": written })),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {row:?}: expected TagResource to answer 200, got {status} {answer:?}"
            );
        }
        if !removed.is_empty() {
            let query: Vec<String> = removed
                .iter()
                .map(|key| format!("tagKeys={key}"))
                .collect();
            let (status, answer) = call(
                &router,
                "DELETE",
                &format!("{}?{}", tags_uri(&arn), query.join("&")),
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {row:?}: expected UntagResource to answer 200, got {status} {answer:?}"
            );
        }
        assert_eq!(
            listed_tags(&router, row, &arn).await,
            expected,
            "case {row:?}: the tagging plane must report the set as the edit left it"
        );
    }

    // And a test-set ARN this control plane holds no test set under is refused as the tagging
    // plane refuses every target it does not hold.
    let (status, refused) = call(&router, "GET", &tags_uri(&test_set_arn("nosuchid00")), None).await;
    assert_eq!(
        (
            status,
            error_code(&refused).to_string(),
            text(&refused, "message"),
        ),
        (
            404,
            "ResourceNotFoundException".to_string(),
            state::TAGGING_RESOURCE_NOT_FOUND_MESSAGE.to_string(),
        ),
        "expected a test set nothing holds to be refused by the tagging plane, got {status} \
         {refused:?}"
    );
}
