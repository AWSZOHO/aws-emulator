// SPDX-License-Identifier: CC0-1.0

//! The organization conformance pack surface, end to end over the wire.
//!
//! The rule pinned here: **`DescribeOrganizationConformancePacks` reports, for every
//! organization conformance pack deployed from this account, the CONFIGURATION that pack
//! was last deployed with — its name and ARN, the Amazon S3 location Config stores its
//! template at, the input parameters it carries, the accounts excluded from it and when its
//! deployment was last requested — taking every member out of state rather than from the
//! request that asked for it.** A request naming no pack reports them all; a request naming
//! packs reports those; a name this account deployed no organization conformance pack for
//! is refused with `NoSuchOrganizationConformancePackException`, which names every such
//! name the request carried; and the whole listing is paged with `Limit` and the opaque
//! `NextToken` the previous page answered, a value this service did not issue being refused
//! with `InvalidNextTokenException`.
//!
//! The packs those reads report are the ones `PutOrganizationConformancePack` deployed, so
//! the rows below drive the pair: a deployment, then the read that reports it back.
//!
//! Every case drives the emulator the way a client does — an `awsJson1_1` `POST /` through
//! the same `MultiServiceRouter` the production router builds — using the `Emulator`
//! harness `config_setup_and_rule_loop` defines and the template helper
//! `conformance_packs` defines.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    encode_page_token, DESCRIBE_ORGANIZATION_CONFORMANCE_PACKS_PAGE_SIZE,
};

use crate::config_setup_and_rule_loop::Emulator;
use crate::conformance_packs::rule_template;

/// The one sentence AWS words `InvalidNextTokenException` with, pinned here rather than
/// read off the service's own constant so this suite holds the text.
const INVALID_NEXT_TOKEN: &str = "The nextToken provided is invalid";

/// The fixed part of `NoSuchOrganizationConformancePackException`, before the names the
/// request asked about.
const NO_SUCH_PACK_SENTENCE: &str =
    "No such organization conformance pack exists. Organization Conformance Pack(s): ";

/// How long a poll waits for a condition the service's own clock owes before giving up:
/// generous, because the test waits for the CONDITION rather than for a span.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll leaves between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The `PutOrganizationConformancePack` body for `name`, deployed from a one-rule
/// template, with `extras` merged in.
fn deployment_of(name: &str, extras: &Value) -> Value {
    let mut request = json!({
        "OrganizationConformancePackName": name,
        "TemplateBody": rule_template("only-rule"),
    });
    for (member, value) in extras
        .as_object()
        .unwrap_or_else(|| panic!("the extras are a JSON object, got {extras}"))
    {
        request[member] = value.clone();
    }
    request
}

/// The ARN a `PutOrganizationConformancePack` response carries.
fn arn_of(case: &str, created: &Value) -> String {
    created["OrganizationConformancePackArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected an OrganizationConformancePackArn, got {created}")
        })
        .to_string()
}

/// Deploy `name` with `extras` merged into the request, and answer the ARN the deployment
/// was given.
async fn deploy(case: &str, emulator: &Emulator, name: &str, extras: &Value) -> String {
    let created = emulator
        .ok("PutOrganizationConformancePack", &deployment_of(name, extras))
        .await;
    arn_of(case, &created)
}

/// Deploy `name` again, once the deployment workflow already running for it has settled: a
/// pack whose workflow is in flight is in use, so the call is LOOKED AT AGAIN until the
/// service accepts it rather than waiting a fixed span for the clock.
async fn redeploy(case: &str, emulator: &Emulator, name: &str, extras: &Value) -> String {
    let give_up_at = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, parsed) = emulator
            .call("PutOrganizationConformancePack", &deployment_of(name, extras))
            .await;
        if status == 200 {
            return arn_of(case, &parsed);
        }
        let code = error_code(&parsed);
        assert_eq!(
            (status, code.as_str()),
            (400, "ResourceInUseException"),
            "case {case:?}: a redeploy is only ever held up by the pack's own workflow, got \
             {status} {parsed}"
        );
        assert!(
            Instant::now() < give_up_at,
            "case {case:?}: the pack never accepted a redeploy, last answer {status} {parsed}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The error code of a refusal body.
fn error_code(parsed: &Value) -> String {
    parsed["__type"]
        .as_str()
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"))
}

/// The `DescribeOrganizationConformancePacks` body naming `names` (every pack when empty).
fn describe_of(names: &[&str]) -> Value {
    if names.is_empty() {
        json!({})
    } else {
        json!({ "OrganizationConformancePackNames": names })
    }
}

/// The packs a `DescribeOrganizationConformancePacks` response reports.
fn reported(case: &str, body: &Value) -> Vec<Value> {
    body["OrganizationConformancePacks"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected OrganizationConformancePacks, got {body}")
        })
        .clone()
}

/// The names of the packs a response reports, in the order reported.
fn reported_names(case: &str, body: &Value) -> Vec<String> {
    reported(case, body)
        .iter()
        .map(|pack| {
            pack["OrganizationConformancePackName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a pack carries a name, got {pack}"))
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn every_organization_pack_is_reported_with_what_it_was_deployed_with() {
    // Rows differ along the configuration the deployment carried: nothing beside the
    // template, a delivery bucket on its own, a bucket with the key prefix under it, one
    // input parameter, several of them, one excluded account, and several excluded accounts
    // beside a delivery location.
    let cases: [(&str, &str, Value); 7] = [
        ("nothing beside the template", "bare-pack", json!({})),
        (
            "a delivery bucket on its own",
            "bucket-pack",
            json!({ "DeliveryS3Bucket": "awsconfigconforms-org-templates" }),
        ),
        (
            "a bucket and the key prefix under it",
            "prefix-pack",
            json!({
                "DeliveryS3Bucket": "awsconfigconforms-org-templates",
                "DeliveryS3KeyPrefix": "packs/first",
            }),
        ),
        (
            "one input parameter",
            "one-parameter-pack",
            json!({
                "ConformancePackInputParameters": [
                    { "ParameterName": "BucketName", "ParameterValue": "audit-logs" },
                ],
            }),
        ),
        (
            "several input parameters",
            "many-parameters-pack",
            json!({
                "ConformancePackInputParameters": [
                    { "ParameterName": "BucketName", "ParameterValue": "audit-logs" },
                    { "ParameterName": "RetentionDays", "ParameterValue": "90" },
                    { "ParameterName": "Owner", "ParameterValue": "" },
                ],
            }),
        ),
        (
            "one excluded account",
            "one-exclusion-pack",
            json!({ "ExcludedAccounts": ["210987654321"] }),
        ),
        (
            "several excluded accounts beside a delivery location",
            "many-exclusions-pack",
            json!({
                "DeliveryS3Bucket": "awsconfigconforms-org-templates",
                "ExcludedAccounts": ["210987654321", "333344445555", "999988887777"],
            }),
        ),
    ];

    for (case, name, extras) in cases {
        let emulator = Emulator::new();
        let arn = deploy(case, &emulator, name, &extras).await;

        let body = emulator
            .ok(
                "DescribeOrganizationConformancePacks",
                &describe_of(&[name]),
            )
            .await;
        let packs = reported(case, &body);
        let [pack] = packs.as_slice() else {
            panic!("case {case:?}: expected exactly one organization pack, got {body}");
        };

        assert_eq!(
            (
                pack["OrganizationConformancePackName"].as_str(),
                pack["OrganizationConformancePackArn"].as_str(),
            ),
            (Some(name), Some(arn.as_str())),
            "case {case:?}: the pack is reported under the name and ARN it was deployed with, \
             got {pack}"
        );
        assert!(
            arn.starts_with(&emulator_server::emulator_arn(
                "config",
                &emulator.region,
                &format!("organization-conformance-pack/{name}/"),
            )),
            "case {case:?}: the ARN names this account's organization conformance pack, got \
             {arn:?}"
        );
        assert_eq!(
            (
                pack["DeliveryS3Bucket"].as_str(),
                pack["DeliveryS3KeyPrefix"].as_str(),
            ),
            (
                extras["DeliveryS3Bucket"].as_str(),
                extras["DeliveryS3KeyPrefix"].as_str(),
            ),
            "case {case:?}: the delivery location is the one the deployment carried, got {pack}"
        );
        assert_eq!(
            pack["ConformancePackInputParameters"],
            extras
                .get("ConformancePackInputParameters")
                .cloned()
                .unwrap_or_else(|| json!([])),
            "case {case:?}: the input parameters are the ones the deployment carried, got {pack}"
        );
        assert_eq!(
            pack["ExcludedAccounts"],
            extras
                .get("ExcludedAccounts")
                .cloned()
                .unwrap_or_else(|| json!([])),
            "case {case:?}: the excluded accounts are the ones the deployment named, got {pack}"
        );
        assert!(
            pack["LastUpdateTime"].is_number() || pack["LastUpdateTime"].is_string(),
            "case {case:?}: the pack carries the instant its deployment was requested, got {pack}"
        );

        // The read is a report: it must not change what the next reader sees.
        let again = emulator
            .ok(
                "DescribeOrganizationConformancePacks",
                &describe_of(&[name]),
            )
            .await;
        assert_eq!(
            again, body,
            "case {case:?}: a second read must report the same pack, got {again}"
        );
    }
}

#[tokio::test]
async fn a_redeploy_is_reported_with_what_it_was_last_deployed_with() {
    // The pack's stored configuration is REPLACED by the next deployment of the same name,
    // while its identity is not. Rows differ along which part the redeploy changes: the
    // delivery location, the input parameters, the excluded accounts, and a redeploy that
    // carries none of them at all.
    let cases: [(&str, Value, Value); 4] = [
        (
            "the delivery location",
            json!({ "DeliveryS3Bucket": "awsconfigconforms-first" }),
            json!({
                "DeliveryS3Bucket": "awsconfigconforms-second",
                "DeliveryS3KeyPrefix": "packs/next",
            }),
        ),
        (
            "the input parameters",
            json!({
                "ConformancePackInputParameters": [
                    { "ParameterName": "BucketName", "ParameterValue": "audit-logs" },
                ],
            }),
            json!({
                "ConformancePackInputParameters": [
                    { "ParameterName": "RetentionDays", "ParameterValue": "7" },
                ],
            }),
        ),
        (
            "the excluded accounts",
            json!({ "ExcludedAccounts": ["210987654321"] }),
            json!({ "ExcludedAccounts": ["333344445555", "999988887777"] }),
        ),
        (
            "a redeploy carrying nothing beside the template",
            json!({
                "DeliveryS3Bucket": "awsconfigconforms-first",
                "ExcludedAccounts": ["210987654321"],
            }),
            json!({}),
        ),
    ];

    for (case, first, second) in cases {
        let emulator = Emulator::new();
        let name = "redeployed-pack";
        let arn = deploy(case, &emulator, name, &first).await;
        let before = emulator
            .ok(
                "DescribeOrganizationConformancePacks",
                &describe_of(&[name]),
            )
            .await;
        let first_update = before["OrganizationConformancePacks"][0]["LastUpdateTime"].clone();

        let redeployed_arn = redeploy(case, &emulator, name, &second).await;
        let after = emulator
            .ok(
                "DescribeOrganizationConformancePacks",
                &describe_of(&[name]),
            )
            .await;
        let packs = reported(case, &after);
        let [pack] = packs.as_slice() else {
            panic!("case {case:?}: a redeploy leaves ONE pack of that name, got {after}");
        };

        assert_eq!(
            (
                pack["OrganizationConformancePackArn"].as_str(),
                redeployed_arn.as_str(),
            ),
            (Some(arn.as_str()), arn.as_str()),
            "case {case:?}: a redeploy keeps the identity the pack was created with, got {pack}"
        );
        assert_eq!(
            (
                pack["DeliveryS3Bucket"].as_str(),
                pack["DeliveryS3KeyPrefix"].as_str(),
            ),
            (
                second["DeliveryS3Bucket"].as_str(),
                second["DeliveryS3KeyPrefix"].as_str(),
            ),
            "case {case:?}: the redeploy replaced the delivery location, got {pack}"
        );
        assert_eq!(
            pack["ConformancePackInputParameters"],
            second
                .get("ConformancePackInputParameters")
                .cloned()
                .unwrap_or_else(|| json!([])),
            "case {case:?}: the redeploy replaced the input parameters, got {pack}"
        );
        assert_eq!(
            pack["ExcludedAccounts"],
            second
                .get("ExcludedAccounts")
                .cloned()
                .unwrap_or_else(|| json!([])),
            "case {case:?}: the redeploy replaced the excluded accounts, got {pack}"
        );
        assert!(
            pack["LastUpdateTime"].as_f64() >= first_update.as_f64(),
            "case {case:?}: the pack reports the instant of its LAST deployment, got {pack}"
        );
    }
}

#[tokio::test]
async fn a_request_naming_no_pack_reports_them_all_and_names_select_them() {
    // Rows differ along how the request selects packs: no names at all, one name, several,
    // names sent in an order other than the packs', and the same name twice. The expected
    // column is the names the response reports, in the order reported.
    let packs = ["alpha", "bravo", "charlie", "delta"];
    let cases: [(&str, &[&str], &[&str]); 5] = [
        ("no names at all", &[], &packs),
        ("one name", &["bravo"], &["bravo"]),
        ("several names", &["alpha", "charlie"], &["alpha", "charlie"]),
        (
            "names sent out of the packs' order",
            &["delta", "alpha"],
            &["alpha", "delta"],
        ),
        ("the same name twice", &["bravo", "bravo"], &["bravo"]),
    ];

    let emulator = Emulator::new();
    for name in packs {
        deploy("the shared packs", &emulator, name, &json!({})).await;
    }

    for (case, names, expected) in cases {
        let body = emulator
            .ok("DescribeOrganizationConformancePacks", &describe_of(names))
            .await;
        assert_eq!(
            reported_names(case, &body),
            expected
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the packs {expected:?}, got {body}"
        );
        // "Limit and next token are not applicable if you specify organization conformance
        // packs names": a request that names packs reports them in one page.
        assert!(
            names.is_empty() || body["NextToken"].is_null(),
            "case {case:?}: a request naming packs is answered in one page, got {body}"
        );
    }
}

#[tokio::test]
async fn a_name_no_organization_pack_exists_for_is_refused_naming_every_such_name() {
    // Rows differ along which of the names the request carried resolve to no pack: one, one
    // beside a name that does resolve, two of them, a name differing from a stored one only
    // in case, and two sent in the other order — the refusal lists them as the request
    // carried them.
    let cases: [(&str, &[&str], &str); 5] = [
        ("one name no pack exists for", &["ghost"], "ghost"),
        (
            "an unknown name beside a known one",
            &["alpha", "ghost"],
            "ghost",
        ),
        ("two unknown names", &["ghost", "phantom"], "ghost, phantom"),
        (
            "a name differing from a stored one only in case",
            &["Alpha"],
            "Alpha",
        ),
        (
            "the same two unknown names in the other order",
            &["phantom", "ghost"],
            "phantom, ghost",
        ),
    ];

    let emulator = Emulator::new();
    deploy("the stored pack", &emulator, "alpha", &json!({})).await;

    for (case, names, missing) in cases {
        let (status, parsed) = emulator
            .call("DescribeOrganizationConformancePacks", &describe_of(names))
            .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "NoSuchOrganizationConformancePackException"),
            "case {case:?}: expected 400 NoSuchOrganizationConformancePackException, got \
             {status} {parsed}"
        );
        assert_eq!(
            parsed["message"].as_str(),
            Some(format!("{NO_SUCH_PACK_SENTENCE}[{missing}]").as_str()),
            "case {case:?}: expected the refusal to name {missing:?}, got {parsed}"
        );
    }

    // The refusal leaves the packs that DO exist readable: it refused the request, it did
    // not change what this account deployed.
    let body = emulator
        .ok("DescribeOrganizationConformancePacks", &json!({}))
        .await;
    assert_eq!(
        reported_names("after the refusals", &body),
        vec!["alpha".to_string()],
        "a refused request must leave the stored packs as they were, got {body}"
    );
}

#[tokio::test]
async fn the_packs_page_over_their_name_ordering() {
    // Rows differ along the page size asked for: one pack per page, several, more than the
    // account holds, and the modelled default of 0 (the documented default).
    let packs = ["alpha", "bravo", "charlie", "delta", "echo"];
    let cases: [(&str, i32, usize); 4] = [
        ("one pack per page", 1, 1),
        ("two packs per page", 2, 2),
        ("more than the account holds", 20, packs.len()),
        (
            "the modelled default",
            0,
            packs
                .len()
                .min(DESCRIBE_ORGANIZATION_CONFORMANCE_PACKS_PAGE_SIZE),
        ),
    ];

    let emulator = Emulator::new();
    for name in packs {
        deploy("the shared packs", &emulator, name, &json!({})).await;
    }

    for (case, limit, expected_page) in cases {
        let mut seen: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut request = json!({ "Limit": limit });
            if let Some(token) = &next_token {
                request["NextToken"] = json!(token);
            }
            let body = emulator
                .ok("DescribeOrganizationConformancePacks", &request)
                .await;
            let page = reported_names(case, &body);
            assert!(
                page.len() <= expected_page,
                "case {case:?}: a page carries at most {expected_page} packs, got {page:?}"
            );
            seen.extend(page);
            next_token = body["NextToken"].as_str().map(str::to_string);
            pages += 1;
            assert!(
                pages <= packs.len() + 1,
                "case {case:?}: the walk must end, got {seen:?} after {pages} pages"
            );
            if next_token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen,
            packs.map(str::to_string).to_vec(),
            "case {case:?}: paging reports every pack once, in the packs' name ordering, got \
             {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_next_token_this_service_did_not_issue_is_refused() {
    let emulator = Emulator::new();
    deploy("the stored pack", &emulator, "alpha", &json!({})).await;

    // A page token is opaque, so the only thing that makes a value one is that this service
    // issued it. Rows differ along the FORM of the value sent as a token: not base64 at all,
    // a plausible hyphenated word, base64 of a pack name (the key this listing really does
    // resume at) without the envelope that makes it a token, base64 of the empty value, and
    // base64 of text carrying a check value of the wrong width.
    let forged: [(&str, String); 5] = [
        ("not base64 at all", "**not a token**".to_string()),
        ("a hyphenated word", "forged-token-abc".to_string()),
        (
            "base64 of a pack name, without the envelope",
            aws_smithy_types::base64::encode("alpha"),
        ),
        (
            "base64 of the empty value",
            aws_smithy_types::base64::encode(""),
        ),
        (
            "base64 of an envelope whose check value is not one over its key",
            aws_smithy_types::base64::encode("config-page-1:0000:alpha"),
        ),
    ];

    for (case, token) in forged {
        let (status, parsed) = emulator
            .call(
                "DescribeOrganizationConformancePacks",
                &json!({ "NextToken": token }),
            )
            .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "InvalidNextTokenException"),
            "case {case:?}: expected 400 InvalidNextTokenException, got {status} {parsed}"
        );
        assert_eq!(
            parsed["message"].as_str(),
            Some(INVALID_NEXT_TOKEN),
            "case {case:?}: expected the one fixed sentence, got {parsed}"
        );
        assert!(
            token.is_empty()
                || !parsed["message"]
                    .as_str()
                    .unwrap_or_default()
                    .contains(token.as_str()),
            "case {case:?}: the sentence echoes nothing of the token, got {parsed}"
        );
    }

    // The refusals left the listing readable: a token is refused, the packs are not.
    let body = emulator
        .ok("DescribeOrganizationConformancePacks", &json!({}))
        .await;
    assert_eq!(
        reported_names("after the refusals", &body),
        vec!["alpha".to_string()],
        "a refused token must leave the stored packs as they were, got {body}"
    );
}

#[tokio::test]
async fn a_next_token_another_paged_read_issued_is_refused() {
    let emulator = Emulator::new();
    deploy("the stored pack", &emulator, "alpha", &json!({})).await;

    // A page token names a position in the listing that ISSUED it, so a token another
    // paged read of this service handed out is not a page of this one, however alike the
    // two keys are — here each row's token really is one of this service's, issued by the
    // read the row names (`Operation::NAME`), resuming at a key of the same shape this
    // read's own tokens carry.
    let foreign: [(&str, String); 4] = [
        (
            "the conformance pack listing",
            encode_page_token("DescribeConformancePacks", "alpha"),
        ),
        (
            "the Config rule listing",
            encode_page_token("DescribeConfigRules", "alpha"),
        ),
        (
            "the stored query listing",
            encode_page_token("ListStoredQueries", "alpha"),
        ),
        (
            "the organization pack listing's own status read",
            encode_page_token("DescribeOrganizationConformancePackStatuses", "alpha"),
        ),
    ];

    for (case, token) in foreign {
        let (status, parsed) = emulator
            .call(
                "DescribeOrganizationConformancePacks",
                &json!({ "NextToken": token }),
            )
            .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "InvalidNextTokenException"),
            "case {case:?}: a token {case} issued is no page of this read, got {status} {parsed}"
        );
        assert_eq!(
            parsed["message"].as_str(),
            Some(INVALID_NEXT_TOKEN),
            "case {case:?}: expected the one fixed sentence, got {parsed}"
        );
    }

    // The token THIS read issues is accepted by it: the rule is about which listing issued
    // the token, not about refusing tokens.
    deploy("the second pack", &emulator, "bravo", &json!({})).await;
    let first = emulator
        .ok(
            "DescribeOrganizationConformancePacks",
            &json!({ "Limit": 1 }),
        )
        .await;
    let issued = first["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the first page of two carries a token, got {first}"));
    let second = emulator
        .ok(
            "DescribeOrganizationConformancePacks",
            &json!({ "Limit": 1, "NextToken": issued }),
        )
        .await;
    assert_eq!(
        reported_names("the token this read issued", &second),
        vec!["bravo".to_string()],
        "the token this read issued resumes its own listing, got {second}"
    );
}

#[tokio::test]
async fn a_deployment_naming_no_template_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();

    // "You must specify either the TemplateS3Uri or the TemplateBody parameter": a request
    // carrying NEITHER names no template to deploy. Rows differ along what else the request
    // carried, none of which makes a template: nothing, a delivery location, input
    // parameters, and excluded accounts.
    let cases: [(&str, Value); 4] = [
        ("nothing else at all", json!({})),
        (
            "a delivery location",
            json!({ "DeliveryS3Bucket": "awsconfigconforms-org-templates" }),
        ),
        (
            "input parameters",
            json!({
                "ConformancePackInputParameters": [
                    { "ParameterName": "BucketName", "ParameterValue": "audit-logs" },
                ],
            }),
        ),
        (
            "excluded accounts",
            json!({ "ExcludedAccounts": ["210987654321"] }),
        ),
    ];

    for (case, extras) in cases {
        let mut request = json!({ "OrganizationConformancePackName": "templateless-pack" });
        for (member, value) in extras.as_object().expect("the extras are a JSON object") {
            request[member] = value.clone();
        }
        let (status, parsed) = emulator
            .call("PutOrganizationConformancePack", &request)
            .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {parsed}"
        );
    }

    // A refused deployment leaves no pack behind for that name.
    let body = emulator
        .ok("DescribeOrganizationConformancePacks", &json!({}))
        .await;
    assert!(
        reported("after the refusals", &body).is_empty(),
        "a refused deployment stores no pack, got {body}"
    );
}

#[tokio::test]
async fn the_tags_a_deployment_carries_are_the_packs_own() {
    // The tags a create carries are this resource's one tag set, reached through the ARN the
    // deployment answered. Rows differ along the tag list the deployment carried: none at
    // all, one tag, several, and a tag whose value is empty.
    let cases: [(&str, &str, Value, Value); 4] = [
        ("no tags at all", "untagged-pack", json!([]), json!([])),
        (
            "one tag",
            "one-tag-pack",
            json!([{ "Key": "Owner", "Value": "security" }]),
            json!([{ "Key": "Owner", "Value": "security" }]),
        ),
        (
            "several tags, reported in key order",
            "many-tag-pack",
            json!([
                { "Key": "Owner", "Value": "security" },
                { "Key": "Environment", "Value": "production" },
            ]),
            json!([
                { "Key": "Environment", "Value": "production" },
                { "Key": "Owner", "Value": "security" },
            ]),
        ),
        (
            "a tag whose value is empty",
            "empty-value-tag-pack",
            json!([{ "Key": "Owner", "Value": "" }]),
            json!([{ "Key": "Owner", "Value": "" }]),
        ),
    ];

    for (case, name, tags, expected) in cases {
        let emulator = Emulator::new();
        let arn = deploy(case, &emulator, name, &json!({ "Tags": tags })).await;
        let body = emulator
            .ok("ListTagsForResource", &json!({ "ResourceArn": arn }))
            .await;
        assert_eq!(
            body["Tags"], expected,
            "case {case:?}: expected the tags the deployment carried, got {body}"
        );
    }
}
