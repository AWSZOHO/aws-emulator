// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ListProjects`: the listing of SageMaker's ML PROJECTS.
//!
//! THE RULES UNDER TEST:
//!
//! * the listing reports one `ProjectSummary` per stored project, every member taken off
//!   that project's own record — so a summary reads back exactly what `DescribeProject`
//!   replays for the same project, including the `ProjectStatus` the clock and the project's
//!   own infrastructure have moved it to, which the listing itself materialises;
//! * `NameContains`, `CreationTimeAfter`/`CreationTimeBefore` (both bounds inclusive) and
//!   `ProjectType` each select on the project's stored value, and an omitted filter selects
//!   every project;
//! * `SortBy` and `SortOrder` order the result set by the field and direction the request
//!   names, defaulting to `CreationTime` ascending, with the name as the tie-break;
//! * `MaxResults` caps one page and `NextToken` resumes after the project the page stopped
//!   at, so walking the token reports every project exactly once whatever the page size;
//! * a `SortBy`, `SortOrder` or `ProjectType` no modelled enum declares, and a `NextToken`
//!   naming no boundary of the result set, are refused with HTTP 400 `ValidationException`.
//!
//! Every SageMaker call goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, with
//! CodeCommit — which owns the repository a `STANDARD` project is set up with — mounted
//! beside SageMaker on ONE shared engine, so a project this suite lists as `CreateCompleted`
//! is one whose own infrastructure really came up.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    encode_page_token, PROJECT_STATUS_CREATE_COMPLETED, PROJECT_STATUS_CREATE_FAILED,
    PROJECT_TYPE_CLASSIC, PROJECT_TYPE_STANDARD, STALE_PAGE_TOKEN,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::inference_deployment_lifecycle::{error_code, f64_field, message, str_field};
use crate::studio_user_profiles::{POLL_INTERVAL, SETTLE_DEADLINE};

/// The Region every case signs for.
const REGION: &str = "us-east-1";

/// The product a `CLASSIC` row provisions from, inside `ServiceCatalogEntityId`'s modelled
/// pattern (`^[a-zA-Z0-9_\-]*$`). Nothing in this suite turns on that product coming up: what
/// these rows carry is the `ProjectType` `CLASSIC` that provisioning from a product gives the
/// project.
const PRODUCT: &str = "prod-listedproject";

/// The projects every filtering, ordering and paging case is seeded with, created in THIS
/// order — which is neither their name order nor its reverse, so an ordering that ignores
/// `SortBy` cannot pass by accident. The `classic` rows provision from a Service Catalog
/// product, which is what makes a project `CLASSIC`; the rest name neither a product nor a
/// template provider and so are `STANDARD`.
const SEEDED: [(&str, bool); 5] = [
    ("zeta-pipeline", false),
    ("alpha-pipeline", true),
    ("omega-build", false),
    ("beta-pipeline", true),
    ("gamma-build", false),
];

/// The seeded projects in NAME order, which is the order every case that sorts by name
/// expects.
const BY_NAME: [&str; 5] = [
    "alpha-pipeline",
    "beta-pipeline",
    "gamma-build",
    "omega-build",
    "zeta-pipeline",
];

/// SageMaker and CodeCommit on ONE shared engine: the seam a `STANDARD` project's own
/// repository is set up through, and the wire this suite lists over.
struct Projects {
    router: MultiServiceRouter,
}

impl Projects {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests exercise handler behaviour, not SigV4; the request below carries a
        // credential scope only so the Region resolved is the one the caller signed for.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_codecommit_codecommit_20150413::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One SageMaker call over its awsJson1_1 wire, signed for [`REGION`].
    async fn call(&self, target: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("SageMaker.{target}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sagemaker/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One SageMaker call that must be served.
    async fn ok(&self, case: &str, target: &str, body: &Value) -> Value {
        let (status, answered) = self.call(target, body).await;
        assert!(
            status == 200,
            "case {case:?}: expected HTTP 200 from {target}, got {status} with {answered}"
        );
        answered
    }

    /// Create one project: `CLASSIC` when it provisions from a product, `STANDARD` when it
    /// names neither a product nor a template provider.
    async fn create(&self, case: &str, name: &str, classic: bool, description: Option<&str>) {
        let mut request = json!({ "ProjectName": name });
        if classic {
            request["ServiceCatalogProvisioningDetails"] = json!({ "ProductId": PRODUCT });
        }
        if let Some(description) = description {
            request["ProjectDescription"] = json!(description);
        }
        self.ok(case, "CreateProject", &request).await;
    }

    /// The projects of [`SEEDED`], created in that order.
    async fn seed(&self) {
        for (name, classic) in SEEDED {
            self.create("seed", name, classic, None).await;
        }
    }

    /// `ListProjects` for `request`, which must be served.
    async fn list(&self, case: &str, request: &Value) -> Value {
        self.ok(case, "ListProjects", request).await
    }

    /// The summaries one `ListProjects` answer carries.
    async fn summaries(&self, case: &str, request: &Value) -> Vec<Value> {
        summary_list(&self.list(case, request).await)
    }

    /// The `ProjectName`s one `ListProjects` answer carries, in the order it reported them.
    async fn names(&self, case: &str, request: &Value) -> Vec<String> {
        self.summaries(case, request)
            .await
            .iter()
            .map(|summary| str_field(summary, "ProjectName"))
            .collect()
    }

    /// Every stored project as `(ProjectName, CreationTime)`, read off the listing ordered BY
    /// NAME — so the instants a case computes its expectations from never come out of the
    /// ordering that case is about.
    async fn instants(&self, case: &str) -> Vec<(String, f64)> {
        self.summaries(case, &json!({ "SortBy": "Name" }))
            .await
            .iter()
            .map(|summary| {
                (
                    str_field(summary, "ProjectName"),
                    f64_field(summary, "CreationTime"),
                )
            })
            .collect()
    }

    /// The summaries of `request` once every project it reports carries a terminal
    /// `ProjectStatus`, polled for the CONDITION rather than for a fixed time — so what it
    /// answers is what the LISTING settled, not what some other reader did.
    async fn settled(&self, case: &str, request: &Value) -> Vec<Value> {
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let summaries = self.summaries(case, request).await;
            let unsettled: Vec<String> = summaries
                .iter()
                .map(|summary| str_field(summary, "ProjectStatus"))
                .filter(|status| {
                    status != PROJECT_STATUS_CREATE_COMPLETED
                        && status != PROJECT_STATUS_CREATE_FAILED
                })
                .collect();
            if unsettled.is_empty() {
                return summaries;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: every listed project must reach a terminal status on the \
                 clock, still {unsettled:?} in {summaries:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// The `ProjectSummaryList` of one answer.
fn summary_list(answered: &Value) -> Vec<Value> {
    answered
        .get("ProjectSummaryList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a ProjectSummaryList in {answered}"))
        .clone()
}

/// How far from a project's own creation instant a creation-time bound is placed, in seconds:
/// one MILLISECOND, the finest fractional part a timestamp member of this API carries, so a
/// bound this far below a project's instant is the nearest value that still selects it and one
/// this far above it is the nearest that does not.
const ONE_MILLISECOND: f64 = 0.001;

/// `instants` ordered by creation time in the direction named, the name breaking a tie in
/// BOTH directions — the order `SortBy` `CreationTime` reports.
fn ordered_by_creation(instants: &[(String, f64)], descending: bool) -> Vec<String> {
    let mut rows = instants.to_vec();
    rows.sort_by(|(left_name, left_at), (right_name, right_at)| {
        let by_key = left_at.partial_cmp(right_at).expect("a comparable instant");
        let by_key = if descending { by_key.reverse() } else { by_key };
        by_key.then_with(|| left_name.cmp(right_name))
    });
    rows.into_iter().map(|(name, _)| name).collect()
}

/// The members a `ProjectSummary` declares (`smithy_query(query="shape",
/// shape="ProjectSummary")`), which is what one is compared against `DescribeProject` by.
const SUMMARY_MEMBERS: [&str; 7] = [
    "ProjectName",
    "ProjectArn",
    "ProjectId",
    "ProjectDescription",
    "CreationTime",
    "ProjectStatus",
    "ProjectType",
];

/// RULE: every member of a `ProjectSummary` is taken off the listed project's own record, so
/// it reads back exactly what `DescribeProject` replays for that project — the status the
/// clock and the project's own infrastructure have moved it to included, which the listing
/// itself materialises.
#[tokio::test]
async fn a_summary_reads_back_what_the_project_itself_reports() {
    let emulator = Projects::new();
    // Rows differ along what the project provisions — so along its `ProjectType` and the
    // terminal status its creation reaches — and along whether it carries a description.
    let rows = [
        (
            "standard-described",
            "described-one",
            false,
            Some("A pipeline from training to deployment."),
        ),
        ("standard-undescribed", "undescribed-one", false, None),
        (
            "classic-from-a-product",
            "catalogued-one",
            true,
            Some("From the catalogue."),
        ),
    ];
    for (case, name, classic, description) in rows {
        emulator.create(case, name, classic, description).await;
    }

    let summaries = emulator.settled("every project", &json!({})).await;
    assert!(
        summaries.len() == rows.len(),
        "case every project: expected {} summaries, got {summaries:?}",
        rows.len()
    );

    for (case, name, classic, _) in rows {
        let summary = summaries
            .iter()
            .find(|summary| str_field(summary, "ProjectName") == name)
            .unwrap_or_else(|| panic!("case {case:?}: expected {name} among {summaries:?}"));
        let described = emulator
            .ok(case, "DescribeProject", &json!({ "ProjectName": name }))
            .await;
        for member in SUMMARY_MEMBERS {
            assert!(
                summary.get(member) == described.get(member),
                "case {case:?}: expected the listing's {member} to be the one DescribeProject \
                 reports ({:?}), got {:?}",
                described.get(member),
                summary.get(member)
            );
        }
        let expected_type = if classic {
            PROJECT_TYPE_CLASSIC
        } else {
            PROJECT_TYPE_STANDARD
        };
        assert!(
            summary.get("ProjectType") == Some(&json!(expected_type)),
            "case {case:?}: expected ProjectType {expected_type}, got {summary:?}"
        );
    }
}

/// RULE: every filter selects on the project's STORED value and an omitted filter selects
/// every project — `NameContains` on a substring of the name, `ProjectType` on the project's
/// own type, and the creation-time bounds on either side of the instant, both INCLUSIVE.
#[tokio::test]
async fn the_result_set_is_what_the_request_filters_on() {
    let emulator = Projects::new();
    // All of [`SEEDED`] but the last project, and then — once the clock has moved those to a
    // terminal status, which is the CONDITION this waits on — the last one, so its creation
    // instant lies a clear interval after every other project's and a creation-time bound can
    // be placed on either side of it.
    for (name, classic) in &SEEDED[..SEEDED.len() - 1] {
        emulator.create("seed", name, *classic, None).await;
    }
    emulator
        .settled("the projects created first", &json!({}))
        .await;
    let (last, last_is_classic) = SEEDED[SEEDED.len() - 1];
    emulator.create("seed", last, last_is_classic, None).await;

    let instants = emulator.instants("the seeded projects").await;
    let at = |name: &str| {
        instants
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, at)| *at)
            .unwrap_or_else(|| panic!("expected {name} among {instants:?}"))
    };

    // Rows differ along WHICH filter is applied, the value it carries, and how much of the
    // store it selects: all of it, a subset, exactly one project, and none.
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "no filter at all",
            json!({ "SortBy": "Name" }),
            BY_NAME.iter().map(|name| (*name).to_string()).collect(),
        ),
        (
            "a needle several names carry",
            json!({ "SortBy": "Name", "NameContains": "pipeline" }),
            vec![
                "alpha-pipeline".to_string(),
                "beta-pipeline".to_string(),
                "zeta-pipeline".to_string(),
            ],
        ),
        (
            "a needle one name carries",
            json!({ "SortBy": "Name", "NameContains": "omega" }),
            vec!["omega-build".to_string()],
        ),
        (
            "a needle no name carries",
            json!({ "SortBy": "Name", "NameContains": "nosuchproject" }),
            vec![],
        ),
        (
            "the standard projects",
            json!({ "SortBy": "Name", "ProjectType": PROJECT_TYPE_STANDARD }),
            vec![
                "gamma-build".to_string(),
                "omega-build".to_string(),
                "zeta-pipeline".to_string(),
            ],
        ),
        (
            "the classic projects",
            json!({ "SortBy": "Name", "ProjectType": PROJECT_TYPE_CLASSIC }),
            vec!["alpha-pipeline".to_string(), "beta-pipeline".to_string()],
        ),
        (
            "two filters at once",
            json!({
                "SortBy": "Name",
                "ProjectType": PROJECT_TYPE_STANDARD,
                "NameContains": "build",
            }),
            vec!["gamma-build".to_string(), "omega-build".to_string()],
        ),
        (
            "created at or after the last project's own instant",
            json!({ "CreationTimeAfter": at("gamma-build") - ONE_MILLISECOND }),
            vec!["gamma-build".to_string()],
        ),
        (
            "created past the last project's own instant",
            json!({ "CreationTimeAfter": at("gamma-build") + ONE_MILLISECOND }),
            vec![],
        ),
        (
            "created before the last project's own instant",
            json!({
                "SortBy": "Name",
                "CreationTimeBefore": at("gamma-build") - ONE_MILLISECOND,
            }),
            vec![
                "alpha-pipeline".to_string(),
                "beta-pipeline".to_string(),
                "omega-build".to_string(),
                "zeta-pipeline".to_string(),
            ],
        ),
        (
            "created at or before the last project's own instant",
            json!({
                "SortBy": "Name",
                "CreationTimeBefore": at("gamma-build") + ONE_MILLISECOND,
            }),
            BY_NAME.iter().map(|name| (*name).to_string()).collect(),
        ),
        (
            "created inside a window around one instant",
            json!({
                "CreationTimeAfter": at("gamma-build") - ONE_MILLISECOND,
                "CreationTimeBefore": at("gamma-build") + ONE_MILLISECOND,
            }),
            vec!["gamma-build".to_string()],
        ),
        (
            "created after everything the store holds",
            json!({ "CreationTimeAfter": at("gamma-build") + 3600.0 }),
            vec![],
        ),
        (
            "created before everything the store holds",
            json!({ "CreationTimeBefore": at("zeta-pipeline") - 3600.0 }),
            vec![],
        ),
        (
            "a time bound beside a needle",
            json!({
                "SortBy": "Name",
                "NameContains": "build",
                "CreationTimeAfter": at("gamma-build") - ONE_MILLISECOND,
            }),
            vec!["gamma-build".to_string()],
        ),
    ];

    for (case, request, expected) in rows {
        let reported = emulator.names(case, &request).await;
        assert!(
            reported == expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }
}

/// RULE: the result set is ordered by the field `SortBy` names and the direction `SortOrder`
/// names — which default to `CreationTime` and `Ascending` — with the project name breaking a
/// tie in either direction.
#[tokio::test]
async fn the_page_is_ordered_by_the_field_and_direction_the_request_names() {
    let emulator = Projects::new();
    emulator.seed().await;
    let instants = emulator.instants("the seeded projects").await;

    let by_creation = ordered_by_creation(&instants, false);
    let by_creation_descending = ordered_by_creation(&instants, true);
    let by_name: Vec<String> = BY_NAME.iter().map(|name| (*name).to_string()).collect();
    let by_name_descending: Vec<String> = by_name.iter().rev().cloned().collect();

    // Rows differ along the field sorted by and the direction sorted in, including the
    // request that names neither and so takes both documented defaults.
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        ("neither member named", json!({}), by_creation.clone()),
        (
            "the default field, ascending",
            json!({ "SortOrder": "Ascending" }),
            by_creation.clone(),
        ),
        (
            "the default field, descending",
            json!({ "SortOrder": "Descending" }),
            by_creation_descending,
        ),
        (
            "by creation time, ascending",
            json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
            by_creation,
        ),
        (
            "by name, the direction defaulted",
            json!({ "SortBy": "Name" }),
            by_name.clone(),
        ),
        (
            "by name, ascending",
            json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
            by_name,
        ),
        (
            "by name, descending",
            json!({ "SortBy": "Name", "SortOrder": "Descending" }),
            by_name_descending,
        ),
    ];

    for (case, request, expected) in rows {
        let reported = emulator.names(case, &request).await;
        assert!(
            reported == expected,
            "case {case:?}: expected {expected:?}, got {reported:?}"
        );
    }
}

/// RULE: `MaxResults` caps one page, a `NextToken` comes back exactly while the result set
/// holds more and resumes after the project the page stopped at — so walking the token from
/// the first page reports every project of the result set exactly once, in the order the
/// unpaged listing reports them, whatever the page size.
#[tokio::test]
async fn walking_the_token_reports_every_project_once_whatever_the_page_size() {
    let emulator = Projects::new();
    emulator.seed().await;

    let ordered = emulator.names("unpaged", &json!({ "SortBy": "Name" })).await;

    // Rows differ along the page size: one project at a time, a size that does not divide the
    // result set, exactly the result set, and more than it holds.
    for size in [1, 2, 5, 100] {
        let case = format!("page size {size}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0_usize;
        loop {
            let mut request = json!({ "SortBy": "Name", "MaxResults": size });
            if let Some(token) = &token {
                request["NextToken"] = json!(token);
            }
            let answered = emulator.list(&case, &request).await;
            let page = summary_list(&answered);
            assert!(
                page.len() <= usize::try_from(size).expect("a positive page size"),
                "case {case:?}: expected at most {size} summaries in a page, got {}",
                page.len()
            );
            walked.extend(page.iter().map(|summary| str_field(summary, "ProjectName")));
            pages += 1;
            assert!(
                pages <= ordered.len() + 1,
                "case {case:?}: expected the walk to stop, got {pages} pages and {walked:?}"
            );
            match answered.get("NextToken").and_then(Value::as_str) {
                Some(next) => token = Some(next.to_string()),
                None => {
                    assert!(
                        walked.len() == ordered.len(),
                        "case {case:?}: expected the last page to end the walk at {} projects, \
                         got {walked:?}",
                        ordered.len()
                    );
                    break;
                }
            }
        }
        assert!(
            walked == ordered,
            "case {case:?}: expected {ordered:?}, got {walked:?}"
        );
    }
}

/// RULE: a value no modelled enum of this operation declares, and a `NextToken` naming no
/// boundary of the result set, are refused with HTTP 400 `ValidationException` rather than
/// ordered by another key, matched against nothing or resumed from the start.
#[tokio::test]
async fn a_value_no_enum_declares_and_an_unusable_token_are_refused() {
    let emulator = Projects::new();
    emulator.seed().await;

    // A token this listing DID mint: it names the first project by name, which the result set
    // of a request filtered to the other projects no longer holds.
    let minted = str_field(
        &emulator
            .list(
                "minting a token",
                &json!({ "SortBy": "Name", "MaxResults": 1 }),
            )
            .await,
        "NextToken",
    );

    // Rows differ along WHICH member is unusable and how: a sort field that belongs to another
    // listing's enum, a sort order in the wrong case, a project type in the wrong case, and
    // three unusable tokens. A value no modelled enum declares is refused against the enum's
    // own member set, before this operation's handler is reached; a token is this listing's
    // own to resolve.
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a sort field this enum does not declare",
            json!({ "SortBy": "Status" }),
            "1 validation error detected: Value 'Status' at 'sortBy' failed to satisfy \
             constraint: Member must satisfy enum value set: [Name, CreationTime]"
                .to_string(),
        ),
        (
            "a sort order in the wrong case",
            json!({ "SortOrder": "ASCENDING" }),
            "1 validation error detected: Value 'ASCENDING' at 'sortOrder' failed to satisfy \
             constraint: Member must satisfy enum value set: [Descending, Ascending]"
                .to_string(),
        ),
        (
            "a project type in the wrong case",
            json!({ "ProjectType": "Standard" }),
            "1 validation error detected: Value 'Standard' at 'projectType' failed to satisfy \
             constraint: Member must satisfy enum value set: [CLASSIC, STANDARD]"
                .to_string(),
        ),
        (
            "a token nothing minted",
            json!({ "NextToken": "not-a-token" }),
            STALE_PAGE_TOKEN.to_string(),
        ),
        (
            "a token naming no stored project",
            json!({ "NextToken": encode_page_token("no-such-project") }),
            STALE_PAGE_TOKEN.to_string(),
        ),
        (
            "a token whose boundary this result set does not hold",
            json!({ "SortBy": "Name", "NameContains": "build", "NextToken": minted }),
            STALE_PAGE_TOKEN.to_string(),
        ),
    ];

    for (case, request, expected) in rows {
        let (status, refusal) = emulator.call("ListProjects", &request).await;
        assert!(
            status == 400,
            "case {case:?}: expected HTTP 400, got {status} with {refusal}"
        );
        assert!(
            error_code(&refusal) == "ValidationException",
            "case {case:?}: expected a ValidationException, got {refusal}"
        );
        assert!(
            message(&refusal) == expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&refusal)
        );
    }

    // The projects themselves are untouched by any of those refusals: a refused listing
    // reports nothing and changes nothing.
    let reported = emulator.names("after the refusals", &json!({ "SortBy": "Name" })).await;
    assert!(
        reported == BY_NAME.iter().map(|name| (*name).to_string()).collect::<Vec<_>>(),
        "case after the refusals: expected {BY_NAME:?}, got {reported:?}"
    );
}
