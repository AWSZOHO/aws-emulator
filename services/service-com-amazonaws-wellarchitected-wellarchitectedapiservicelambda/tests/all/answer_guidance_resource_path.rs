// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the RESOURCE the guidance URLs of a workload lens review's
//! answer identify: `Answer$HelpfulResourceUrl` and `Answer$ImprovementPlanUrl`.
//!
//! RULE: each of the two URLs names the guidance document the LENS publishes for that
//! question by that document's OWN resource path —
//! `/<lens guidance segment>/<content release>/TypeII/en/<alias>/<alias>.<QuestionId>.<document>.en.html`
//! — so the only parts that vary from one document to the next are the lens's content
//! release, its alias, the question's own `QuestionId` and which of the two documents it is;
//! no path of this emulator's own stands ahead of it. That path is the same on the read of
//! an answer, on the write that records one and on every read-back after that write, and it
//! does not depend on the endpoint the request reached: the HOST a URL carries is the
//! endpoint this emulator answered on, which is per-environment, while the PATH is what
//! identifies the document.
//!
//! The rows differ along what the rule generalises over: the question (one published
//! question from EACH pillar of the lens, read off the catalog rather than listed here, so
//! questions no issue cited are covered), the document (both guidance members, which differ
//! only in one path segment), the step of the answer's lifecycle (read, write, read-back) and
//! the endpoint the request states it dialled (none at all, a loopback address with a port,
//! and the address a forwarding front end states the client dialled IT at).
//!
//! The sibling suite `super::answer_guidance_and_choice_order` pins the HOST half of the
//! same composition (that it is the endpoint the request reached, over more endpoints) and
//! `super::official_lens_question_content` that a lens serving no document reports neither
//! member; this suite pins the PATH that identifies the document, across the whole
//! read/write/read-back lifecycle of one answer.
//!
//! Requests go through the real `MultiServiceRouter`, so routing, restJson1
//! (de)serialization, boundary constraint validation and the handler all run as they do in
//! production. The HTTP client and the request builders are the shared
//! `super::workload_harness`.

use serde_json::{json, Value};

use service_com_amazonaws_wellarchitected_wellarchitectedapiservicelambda::state;

use super::workload_harness::{
    created_id, encode_path_segment, minimal_create, Answer, Client,
};

/// The alias of the AWS Well-Architected Framework lens, whose question content this service
/// publishes — so its questions are the ones served a guidance document.
const FRAMEWORK_LENS: &str = "wellarchitected";

/// `Answer$HelpfulResourceUrl` and `$ImprovementPlanUrl` are both
/// `@length(min: 1, max: 2048)` (`smithy_query(query="shape", shape="Answer")`), which is
/// all the model states about either: the resource path itself is the lens's published
/// behavior.
const URL_LENGTH: (usize, usize) = (1, 2048);

/// The first segment of a lens guidance document's path, spelled out here rather than read
/// off the crate's own constant so this suite pins the FORM: the segment AWS's own published
/// guidance documents are addressed under, which is what makes the rest of the path name the
/// same document AWS names.
const GUIDANCE_SEGMENT: &str = "/wellarchitected/";

/// The two documents a question of a published lens is served, by the segment each is named
/// by in its own path — the one part of the two URLs that differs
/// (`Answer$HelpfulResourceUrl` vs `$ImprovementPlanUrl`).
const DOCUMENTS: [(&str, &str); 2] = [
    ("HelpfulResourceUrl", "helpful-resources"),
    ("ImprovementPlanUrl", "improvement-plan"),
];

/// The PATH one guidance document of one question is addressed at, spelled out in full here
/// rather than assembled from the crate's own constants, so the form itself is what this
/// suite pins: the `wellarchitected` segment AWS's own documents carry, then the lens's
/// content release, the `TypeII/en` segments and the `.en.html` extension every one of them
/// shares, with the lens's alias, the question's `QuestionId` and the document's own name in
/// the file name.
///
/// SOURCE: the guidance documents this service reports for a question of a lens AWS
/// publishes; the Smithy model states no URL for either member
/// (`smithy_query(query="shape", shape="Answer")`), only the length bound above.
fn guidance_path(release: &str, alias: &str, question_id: &str, document: &str) -> String {
    format!(
        "/wellarchitected/{release}/TypeII/en/{alias}/\
         {alias}.{question_id}.{document}.en.html"
    )
}

/// One endpoint row: the headers a request states the endpoint it DIALLED in, and the base
/// URL the response's addresses are then composed on.
struct EndpointCase {
    case: &'static str,
    dialled: &'static [(&'static str, &'static str)],
    base: &'static str,
}

/// The endpoints the rows are crossed with: a request that states none of its own (an
/// emulator served on no port, which is what `ctx.endpoint()` answers in this harness), a
/// loopback address carrying a port, and a forwarding front end stating where the client
/// dialled it.
const ENDPOINTS: &[EndpointCase] = &[
    EndpointCase {
        case: "no endpoint stated",
        dialled: &[],
        base: smithy_server_runtime::UNSERVED_URL_BASE,
    },
    EndpointCase {
        case: "a loopback endpoint with a port",
        dialled: &[("host", "127.0.0.1:44519")],
        base: "https://127.0.0.1:44519",
    },
    EndpointCase {
        case: "a front end stating where the client dialled it",
        dialled: &[
            ("x-forwarded-host", "10.2.3.4"),
            ("x-forwarded-port", "8443"),
            ("x-forwarded-proto", "https"),
        ],
        base: "https://10.2.3.4:8443",
    },
];

/// One member of a payload as a string, absent when the payload carries none.
fn text(body: &Value, member: &str) -> Option<String> {
    body.get(member)
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// The `Answer` an answer response carries.
fn answer_of(answer: &Answer) -> Value {
    answer.body.get("Answer").cloned().unwrap_or(Value::Null)
}

/// A workload whose lens review is of the framework lens, by its `WorkloadId`.
async fn workload(client: &Client, name: &str) -> String {
    let created = client.create(minimal_create(name, &format!("tok-{name}"))).await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: expected CreateWorkload 200, got {created:?}"
    );
    created_id(&created, name)
}

/// `GetAnswer` / `UpdateAnswer` on one question of that review, with the endpoint the client
/// states it dialled.
async fn answer_call(
    client: &Client,
    dialled: &[(&str, &str)],
    method: &str,
    workload_id: &str,
    question_id: &str,
    body: Option<Value>,
) -> Answer {
    client
        .send_dialled_at(
            dialled,
            method,
            &format!(
                "/workloads/{}/lensReviews/{}/answers/{}",
                encode_path_segment(workload_id),
                encode_path_segment(FRAMEWORK_LENS),
                encode_path_segment(question_id)
            ),
            body,
        )
        .await
}

/// One published question from EACH pillar the framework lens asks about, read off the
/// catalog in the lens's own order: the question table this suite sweeps, so it covers a
/// question of every pillar rather than the one a report cited.
fn one_published_question_per_pillar() -> Vec<&'static state::FrameworkQuestion> {
    state::WELL_ARCHITECTED_PILLARS
        .iter()
        .filter_map(|(pillar_id, _)| {
            state::FRAMEWORK_LENS_QUESTIONS
                .iter()
                .find(|question| {
                    question.pillar_id == *pillar_id && question.publishes_content()
                })
        })
        .collect()
}

/// RULE: both guidance URLs of a workload lens review's answer identify the documents the
/// lens publishes for the question, by those documents' own resource paths — unchanged by
/// the write that records the answer, by a read-back of it and by the endpoint the request
/// reached.
#[tokio::test]
async fn answer_guidance_urls_identify_the_lenss_published_documents() {
    let release = state::framework_lens()
        .content_release
        .expect("the framework lens publishes its question content");
    let questions = one_published_question_per_pillar();
    assert_eq!(
        questions.len(),
        state::WELL_ARCHITECTED_PILLARS.len(),
        "the table must hold a published question from each of the lens's pillars, got {:?}",
        questions
            .iter()
            .map(|question| question.question_id)
            .collect::<Vec<&str>>()
    );

    let client = Client::new();
    for (endpoint_index, endpoint) in ENDPOINTS.iter().enumerate() {
        // A workload of its own per endpoint row, so each row reads and writes answers
        // nothing else has touched.
        let workload_id = workload(&client, &format!("guidance-path-{endpoint_index}")).await;

        for question in &questions {
            let question_id = question.question_id;
            let row = format!("{}/{question_id}", endpoint.case);

            // Read, write, read back — the lifecycle a client follows after answering a
            // question, and the one the guidance URLs must be stable across.
            let read = answer_call(&client, endpoint.dialled, "GET", &workload_id, question_id, None)
                .await;
            let written = answer_call(
                &client,
                endpoint.dialled,
                "PATCH",
                &workload_id,
                question_id,
                Some(json!({ "SelectedChoices": [question.choice_id(0)] })),
            )
            .await;
            let read_back =
                answer_call(&client, endpoint.dialled, "GET", &workload_id, question_id, None)
                    .await;

            for (step, answer) in [
                ("GetAnswer", &read),
                ("UpdateAnswer", &written),
                ("GetAnswer after the write", &read_back),
            ] {
                let case = format!("{row}/{step}");
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected 200, got {answer:?}"
                );
                let projection = answer_of(answer);

                for (member, document) in DOCUMENTS {
                    let case = format!("{case}/{member}");
                    let expected_path = guidance_path(release, FRAMEWORK_LENS, question_id, document);
                    let actual = text(&projection, member).unwrap_or_else(|| {
                        panic!("case {case:?}: the answer must carry {member}, got {projection:?}")
                    });

                    // The whole URL: the endpoint this request reached, then the document's
                    // own path.
                    assert_eq!(
                        actual,
                        format!("{}{expected_path}", endpoint.base),
                        "case {case:?}: expected the document's path under the endpoint this \
                         request reached, got {actual:?}"
                    );

                    // And the PATH on its own, which is what identifies the document: AWS's
                    // own resource path, with nothing of this emulator's own ahead of it.
                    let announced_path = actual.strip_prefix(endpoint.base).unwrap_or(&actual);
                    assert_eq!(
                        announced_path, expected_path,
                        "case {case:?}: expected the guidance resource path \
                         {expected_path:?}, got {announced_path:?}"
                    );
                    assert!(
                        announced_path.starts_with(GUIDANCE_SEGMENT),
                        "case {case:?}: a guidance path begins with {GUIDANCE_SEGMENT:?}, so no \
                         path of this emulator's own stands ahead of it, got \
                         {announced_path:?}"
                    );
                    assert!(
                        (URL_LENGTH.0..=URL_LENGTH.1).contains(&actual.len()),
                        "case {case:?}: {member} is @length{URL_LENGTH:?}, got {} character(s)",
                        actual.len()
                    );
                }

                // The two documents of one question are addressed alike: their paths differ
                // in the document's own name and in nothing else.
                let helpful = text(&projection, "HelpfulResourceUrl").unwrap_or_default();
                let plan = text(&projection, "ImprovementPlanUrl").unwrap_or_default();
                assert_eq!(
                    helpful.replace(DOCUMENTS[0].1, DOCUMENTS[1].1),
                    plan,
                    "case {case:?}: the two guidance documents of one question differ only in \
                     the document's own segment, got {helpful:?} and {plan:?}"
                );
            }
        }
    }
}
