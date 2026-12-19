// SPDX-License-Identifier: CC0-1.0

//! Cover for `ListProjects`: the listing of every project this account holds, served
//! one modelled page at a time.
//!
//! Every case drives the real wire path (`MultiServiceRouter::dispatch` with a
//! restJson1 `GET /projects`), so what is asserted is the HTTP status, the error code
//! and the JSON body a client sees.
//!
//! The tables below span the classes the implementation generalises over rather than
//! one recorded request: every page size from one to the largest published one and the
//! server's own default, a store whose creation order is not its name order, each shape
//! a project can take (with and without a sample, tags and an open session), each
//! published bound of `MaxResults` and one past it, and each form a token the service
//! never issued can take.

use serde_json::{json, Value};

use crate::databrew_harness::{
    create_project, describe_project, label, seed_dataset_and_recipe, Emulator, Reply,
    ARN_PREFIX, CALLER_PRINCIPAL, ROLE_ARN,
};

/// `ListProjects`: `GET /projects` (model: `smithy_query(query="operation",
/// operation="ListProjects")`), with the query string a case asks for.
async fn list_projects(emulator: &Emulator, query: &str) -> Reply {
    let uri = match query {
        "" => "/projects".to_string(),
        query => format!("/projects?{query}"),
    };
    emulator.call("GET", &uri, None).await
}

/// The `Name` of every project a listing reported, in the order it reported them.
fn listed_names(reply: &Reply) -> Vec<String> {
    reply.body["Projects"]
        .as_array()
        .map(|projects| {
            projects
                .iter()
                .map(|project| project["Name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The one project of `name` the listing reported, or `None` when it reported none.
fn listed_project(reply: &Reply, name: &str) -> Option<Value> {
    reply.body["Projects"]
        .as_array()?
        .iter()
        .find(|project| project["Name"].as_str() == Some(name))
        .cloned()
}

/// The account every resource of this emulator belongs to, read out of the ARN prefix
/// its resources carry rather than written out a second time.
fn emulator_account() -> &'static str {
    ARN_PREFIX
        .split(':')
        .nth(4)
        .expect("the ARN prefix carries an account id")
}

/// Create one project of `name` against a dataset and a recipe of its own, carrying the
/// extra members the row asks for.
async fn given_project(emulator: &Emulator, name: &str, suffix: &str, extra: &[(&str, Value)]) {
    let (dataset, recipe) = seed_dataset_and_recipe(emulator, suffix).await;
    let mut body = json!({
        "Name": name,
        "DatasetName": dataset,
        "RecipeName": recipe,
        "RoleArn": ROLE_ARN,
    });
    for (member, value) in extra {
        body[*member] = value.clone();
    }
    let created = create_project(emulator, body).await;
    assert_eq!(
        created.status, 200,
        "the project {name:?} the listing reports must be created, got {} {:?}",
        created.status, created.body
    );
}

/// Every page of the listing, followed to the end, as the names it reported — asserting
/// on the way that no page is larger than `page_size` asked for.
async fn walk_every_page(emulator: &Emulator, case: &str, page_size: Option<i32>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    // A listing of a bounded store terminates in a bounded number of pages; the bound
    // is generous so a correct emulator never reaches it.
    for _ in 0..100 {
        let mut query: Vec<String> = Vec::new();
        if let Some(page_size) = page_size {
            query.push(format!("maxResults={page_size}"));
        }
        if let Some(token) = &token {
            query.push(format!("nextToken={token}"));
        }
        let listed = list_projects(emulator, &query.join("&")).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected ListProjects to answer 200, got {} {:?}",
            listed.status, listed.body
        );
        let page = listed_names(&listed);
        if let Some(page_size) = page_size {
            assert!(
                page.len() <= page_size as usize,
                "case {case:?}: a page must carry at most {page_size} projects, got {:?}",
                page
            );
        }
        names.extend(page);
        let next = listed.text("NextToken");
        token = (!next.is_empty()).then_some(next);
        if token.is_none() {
            return names;
        }
    }
    panic!("case {case:?}: the listing must end, it reported {names:?} and asked for more");
}

/// The listing reports every project this account holds, in name order, whatever page
/// size it is asked for — and the token resumes after the page it was handed out with.
///
/// The rows differ along the page size: each published bound of `MaxResults` (range
/// 1..100, model: `smithy_query(query="operation", operation="ListProjects")`), a size
/// inside it, and no `MaxResults` at all, which the server sizes itself.
#[tokio::test]
async fn a_project_listing_walks_every_project_in_name_order() {
    let emulator = Emulator::new();

    // A store with nothing in it: `Projects` is required, so the listing reports an
    // empty list rather than omitting the member, and there is nothing to resume after.
    let empty = list_projects(&emulator, "").await;
    assert_eq!(
        empty.status, 200,
        "case \"an account with no project\": expected 200, got {} {:?}",
        empty.status, empty.body
    );
    assert_eq!(
        empty.member("Projects"),
        json!([]),
        "case \"an account with no project\": expected an empty list, got {:?}",
        empty.body
    );
    assert!(
        empty.is_absent("NextToken"),
        "case \"an account with no project\": expected no NextToken, got {:?}",
        empty.body["NextToken"]
    );

    // Created in an order that is NOT their name order, and spanning the documented
    // character set, so the listing's order is the stored names' rather than the
    // creates' ("Valid characters are alphanumeric (A-Z, a-z, 0-9), hyphen (-), period
    // (.), and space" — `smithy_query(query="doc", shape="CreateProjectRequest",
    // member="Name")`).
    let created_in_this_order = [
        "zulu", "alpha", "mike project", "bravo.2", "Charlie", "delta-9", "echo",
    ];
    for (index, name) in created_in_this_order.into_iter().enumerate() {
        given_project(&emulator, name, &format!("order-{index}"), &[]).await;
    }
    let mut expected: Vec<String> = created_in_this_order
        .iter()
        .map(ToString::to_string)
        .collect();
    expected.sort();

    for (case, page_size) in [
        ("the smallest published page", Some(1)),
        ("a page inside the published range", Some(3)),
        ("the largest published page", Some(100)),
        ("no MaxResults: the page the server sizes", None),
    ] {
        assert_eq!(
            walk_every_page(&emulator, case, page_size).await,
            expected,
            "case {case:?}: the pages together must report every project in name order"
        );
    }

    // A page carries at most what was asked for, and the token resumes AFTER it rather
    // than restarting.
    let first = list_projects(&emulator, "maxResults=2").await;
    assert_eq!(
        listed_names(&first),
        expected[..2].to_vec(),
        "case \"the first page of two\": unexpected page, got {:?}",
        first.body["Projects"]
    );
    let token = first.text("NextToken");
    assert!(
        !token.is_empty(),
        "case \"the first page of two\": expected a NextToken, got {:?}",
        first.body
    );
    let second = list_projects(&emulator, &format!("maxResults=2&nextToken={token}")).await;
    assert_eq!(
        listed_names(&second),
        expected[2..4].to_vec(),
        "case \"the page after the token\": unexpected page, got {:?}",
        second.body["Projects"]
    );

    // The listing is a read: it changes nothing a later caller sees, so the same
    // request served again answers the same page.
    let again = list_projects(&emulator, "maxResults=2").await;
    assert_eq!(
        again.body, first.body,
        "case \"the same page twice\": a listing must change nothing, got {:?} then {:?}",
        first.body, again.body
    );
}

/// One row of [`a_listed_project_reports_what_a_read_by_name_reports`]: the case's
/// label, the project's name, the extra members its create carries, and whether a
/// session is opened on it.
type ShapeCase = (
    &'static str,
    &'static str,
    Vec<(&'static str, Value)>,
    bool,
);

/// A project read out of the listing carries what a read of it by name reports, for
/// every shape a project can take.
///
/// The rows differ along the sample, the tags and whether a session has been opened on
/// the project: `Project` carries the same members as `DescribeProjectResponse` apart
/// from `SessionStatus` (model: `smithy_query(query="shape", shape="Project")`), so a
/// client reading a project out of a listing learns what a read by name would say.
#[tokio::test]
async fn a_listed_project_reports_what_a_read_by_name_reports() {
    let emulator = Emulator::new();

    let cases: [ShapeCase; 4] = [
        ("no sample, no tags, no session", "plain", Vec::new(), false),
        (
            "a sample the create asked for",
            "sampled",
            vec![("Sample", json!({"Size": 42, "Type": "LAST_N"}))],
            false,
        ),
        (
            "tags the create carried",
            "tagged project",
            vec![("Tags", json!({"team": "data", "env": "test"}))],
            false,
        ),
        (
            "a project with an open session",
            "opened.1",
            vec![("Sample", json!({"Type": "RANDOM"}))],
            true,
        ),
    ];

    for (index, (case, name, extra, open_session)) in cases.into_iter().enumerate() {
        given_project(&emulator, name, &format!("shape-{index}"), &extra).await;
        if open_session {
            let opened = emulator
                .call(
                    "PUT",
                    &format!("/projects/{}/startProjectSession", label(name)),
                    Some(json!({})),
                )
                .await;
            assert_eq!(
                opened.status, 200,
                "case {case:?}: the session must be opened, got {} {:?}",
                opened.status, opened.body
            );
        }

        let listed = list_projects(&emulator, "").await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected ListProjects to answer 200, got {} {:?}",
            listed.status, listed.body
        );
        let project = listed_project(&listed, name)
            .unwrap_or_else(|| panic!("case {case:?}: the listing must report {name:?}, got {:?}", listed.body));
        let described = describe_project(&emulator, name).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected DescribeProject to answer 200, got {} {:?}",
            described.status, described.body
        );

        // Every member the listed shape shares with the read of one project by name.
        for member in [
            "Name",
            "DatasetName",
            "RecipeName",
            "RoleArn",
            "ResourceArn",
            "Sample",
            "Tags",
            "CreateDate",
            "CreatedBy",
            "LastModifiedDate",
            "LastModifiedBy",
            "OpenedBy",
            "OpenDate",
        ] {
            assert_eq!(
                project.get(member).cloned().unwrap_or(Value::Null),
                described.member(member),
                "case {case:?}: the listed {member} must be the one a read by name \
                 reports, got {:?} and {:?}",
                project.get(member),
                described.member(member)
            );
        }
        assert_eq!(
            project["ResourceArn"].as_str().unwrap_or_default(),
            format!("{ARN_PREFIX}project/{name}"),
            "case {case:?}: unexpected ResourceArn, got {:?}",
            project["ResourceArn"]
        );
        assert_eq!(
            project["CreatedBy"].as_str().unwrap_or_default(),
            CALLER_PRINCIPAL,
            "case {case:?}: expected CreatedBy to name the calling principal, got {:?}",
            project["CreatedBy"]
        );
        // `AccountId` is the account that owns the project (model: `Project$AccountId`),
        // which the listed shape carries and the read by name does not.
        assert_eq!(
            project["AccountId"].as_str().unwrap_or_default(),
            emulator_account(),
            "case {case:?}: expected the owning account, got {:?}",
            project["AccountId"]
        );
        // A project nobody has opened reports neither session member; one with an open
        // session reports both.
        for member in ["OpenedBy", "OpenDate"] {
            assert_eq!(
                project.get(member).is_some(),
                open_session,
                "case {case:?}: unexpected {member}, got {:?}",
                project.get(member)
            );
        }
        // `SessionStatus` is not a member of the listed shape at all.
        assert!(
            project.get("SessionStatus").is_none(),
            "case {case:?}: the listed project carries no SessionStatus, got {:?}",
            project.get("SessionStatus")
        );
    }
}

/// A `MaxResults` outside the published range is refused, and each published bound is
/// served.
///
/// Source: `MaxResults100` ranges 1..100 (model: `smithy_query(query="operation",
/// operation="ListProjects")`), so each bound is tried, and one value past it.
#[tokio::test]
async fn a_max_results_outside_the_published_range_is_refused() {
    let emulator = Emulator::new();
    given_project(&emulator, "only", "bounds", &[]).await;

    for (case, max_results) in [("the smallest published value", 1), ("the largest", 100)] {
        let listed = list_projects(&emulator, &format!("maxResults={max_results}")).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?} (maxResults {max_results}): expected 200, got {} {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            listed_names(&listed),
            vec!["only".to_string()],
            "case {case:?}: unexpected listing, got {:?}",
            listed.body["Projects"]
        );
    }

    for (case, max_results) in [("below the minimum", 0), ("above the maximum", 101)] {
        let refused = list_projects(&emulator, &format!("maxResults={max_results}")).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?} (maxResults {max_results}): expected 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            refused.error_type
        );
    }
}

/// A `NextToken` this service never issued is refused with the modelled
/// `ValidationException` (HTTP 400) naming that token, and the refused call leaves the
/// listing as it was.
///
/// The rows span the forms such a token takes: text that is no token at all, a
/// truncated one, one whose bytes are not a name, and one in another format's encoding.
#[tokio::test]
async fn a_next_token_the_service_never_issued_is_refused() {
    let emulator = Emulator::new();
    for (index, name) in ["one", "two", "three"].into_iter().enumerate() {
        given_project(&emulator, name, &format!("token-{index}"), &[]).await;
    }
    let before = list_projects(&emulator, "").await;

    let forged = [
        ("text that is no token at all", "not-a-token"),
        ("a truncated token", "abc"),
        ("bytes that are not a name", "ff"),
        ("a token in another format's encoding", "bmV4dC1wYWdl"),
    ];
    for (case, token) in forged {
        let refused = list_projects(&emulator, &format!("nextToken={token}")).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?} (nextToken {token:?}): expected 400, got {} {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?}",
            refused.error_type
        );
        assert_eq!(
            refused.error_message(),
            format!("Invalid next token: {token}"),
            "case {case:?}: unexpected message, got {:?}",
            refused.body
        );
    }

    let after = list_projects(&emulator, "").await;
    assert_eq!(
        after.body, before.body,
        "a refused token must leave the listing as it was, got {:?} then {:?}",
        before.body, after.body
    );

    // The refusal belongs to every paged listing of this service alike, not to this one
    // operation: each of them reports the same refusal for the same forged token.
    for path in ["/projects", "/datasets", "/jobs", "/rulesets"] {
        for (case, token) in forged {
            let refused = emulator
                .call("GET", &format!("{path}?nextToken={token}"), None)
                .await;
            assert_eq!(
                refused.status, 400,
                "case {case:?} at {path}: expected 400, got {} {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_message(),
                format!("Invalid next token: {token}"),
                "case {case:?} at {path}: unexpected message, got {:?}",
                refused.body
            );
        }
    }

    // The positive control: the token this listing DID issue resumes after its page.
    let first = list_projects(&emulator, "maxResults=1").await;
    let token = first.text("NextToken");
    let resumed = list_projects(&emulator, &format!("nextToken={token}")).await;
    assert_eq!(
        resumed.status, 200,
        "case \"the token this listing issued\": expected 200, got {} {:?}",
        resumed.status, resumed.body
    );
    assert_eq!(
        listed_names(&resumed),
        vec!["three".to_string(), "two".to_string()],
        "case \"the token this listing issued\": expected the projects after the first \
         page, got {:?}",
        resumed.body["Projects"]
    );
}
