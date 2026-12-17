// SPDX-License-Identifier: CC0-1.0

//! What an S3 Access Grants request may CARRY, driven end to end over HTTP at
//! every address a client of this service builds.
//!
//! # The rule under test
//!
//! **An S3 Access Grants request whose input is outside a rule the API states —
//! a tag whose key or value is outside the published tag text rules, or an S3
//! path member that does not carry the `s3://` scheme those paths are written in
//! — is refused with this surface's own answer to a request it will not carry
//! out: the wire `<Code>` `InvalidRequest` at HTTP 400 with the fixed sentence of
//! the member class the value belongs to — `Invalid grant scope in the request`
//! for the grant scope a listing is narrowed by, `Invalid Request` for every
//! other value — which echoes nothing the request carried, and nothing is
//! recorded. Input inside those rules is carried out, whatever the endpoint
//! authority the request was addressed at.**
//!
//! Sources. These operations declare no modelled error at all
//! (`smithy_query(query="operation",
//! operation="CreateAccessGrant,ListCallerAccessGrants,GetDataAccess")`: `errors`
//! is empty on each), so the refusal is recorded behaviour. The rules the input
//! is held to are the model's own:
//! `ListCallerAccessGrantsRequest$GrantScope` — "The S3 path of the data that you
//! would like to access. Must start with `s3://`. You can optionally pass only
//! the beginning characters of a path"; `CreateAccessGrantsLocationRequest$LocationScope`
//! — "the default S3 location `s3://`, the S3 path to a bucket `s3://<bucket>`, or
//! the S3 path to a bucket and prefix `s3://<bucket>/<prefix>`";
//! `GetDataAccessRequest$Target` — "The S3 URI path of the data to which you are
//! requesting temporary access credentials"; and
//! `smithy_query(query="shape",shape="Tag,TagKeyString,TagValueString")`, where
//! `Tag$Key` targets `TagKeyString` (`@length` 1..128) and `Tag$Value` targets
//! `TagValueString` (`@length` 0..256) under the one `@pattern`
//! `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`. Every one of these members targets
//! `S3Prefix`, whose `@pattern` `^.+$` bounds the length alone, so the scheme is
//! not a constraint the request boundary can answer.
//!
//! # What this suite adds to its siblings
//!
//! [`crate::access_grants_instance_addressing`] and
//! [`crate::access_grants_chain_addressing`] pin that this surface ANSWERS at
//! every address the modelled `{AccountId}.` host prefix builds, and
//! [`crate::resource_tag_text`] pins the tag text rule on the surfaces that
//! answer the S3 tagging code; what only this suite pins is which answer the
//! Access Grants surface gives input it will not take, and that the answer is the
//! same at the account-prefixed address a client resolves as at the bare one.
//!
//! The rows span what the rule generalises over: WHICH call takes the path (both
//! listings' filters, the location registration and the data-access vend), the
//! FORM of the path (the default location, a bucket, a bucket and prefix, an
//! object key, the scheme in upper case, a path with no scheme, a bare name,
//! another scheme, the scheme missing a slash), WHICH create records the tag set
//! (grant, instance, location), WHICH half of the tag carries the text and why it
//! is outside the rules (one character past each published limit, a character the
//! class does not list, no characters at all), and the ADDRESS the call is made
//! at.

use crate::access_grants_data_plane::{create_instance, query_escape};
use crate::access_grants_instance_addressing::{addressing_forms, send};
use crate::access_point_lifecycle::{
    call_in_region, xml_escape, Emulator, Reply, ACCOUNT, REGION, XMLNS,
};

/// The answer this surface gives a request it will not carry out. Spelled out
/// here rather than imported from the service, so a change to the recorded code,
/// status or sentence has to fail this suite.
const INPUT_INVALID_STATUS: u16 = 400;
/// See [`INPUT_INVALID_STATUS`].
const INPUT_INVALID_CODE: &str = "InvalidRequest";
/// See [`INPUT_INVALID_STATUS`]. No request value is interpolated into it.
const INPUT_INVALID_MESSAGE: &str = "Invalid Request";
/// The sentence that refusal states for the GRANT SCOPE a listing is narrowed
/// by, which is its own member class. See [`INPUT_INVALID_STATUS`]: no request
/// value is interpolated into it either, the offending scope included.
const INVALID_GRANT_SCOPE_MESSAGE: &str = "Invalid grant scope in the request";

/// The published tag limits, in Unicode characters: `TagKeyString` is `@length`
/// 1..128 and `TagValueString` `@length` 0..256.
const MAX_TAG_KEY_CHARS: usize = 128;
/// See [`MAX_TAG_KEY_CHARS`].
const MAX_TAG_VALUE_CHARS: usize = 256;

/// The IAM role every location registered below carries, shaped the way the
/// modelled `IAMRoleArn` pattern `^arn:[^:]+:iam::\d{12}:role/` states.
const LOCATION_ROLE: &str = "arn:aws:iam::123456789012:role/s3-access-grants-location";

/// The grantee every grant below is made to: an IAM role, which
/// `Grantee$GranteeIdentifier` documents as "the IAM Amazon Resource Name (ARN)
/// of the user or role" for the `IAM` grantee type.
const GRANTEE_IDENTIFIER: &str = "arn:aws:iam::123456789012:role/data-reader";

/// The permission every grant below carries, one of the modelled `Permission`
/// values.
const PERMISSION: &str = "READ";

/// The id the model fixes for an account's Access Grants instance ("The ID of the
/// S3 Access Grants instance. The ID is `default`",
/// `smithy_query(query="doc",shape="AccessGrantsInstanceId")`), which the ARN of
/// every subresource carries.
const INSTANCE_ID: &str = "default";

/// The status and code `GetDataAccess` answers a target no grant covers with —
/// the surface's AUTHORIZATION answer, which is what a target inside the path rule
/// must still reach rather than the input refusal.
const UNGRANTED_STATUS: u16 = 403;
/// See [`UNGRANTED_STATUS`].
const UNGRANTED_CODE: &str = "AccessDenied";

/// Assert `reply` is this surface's refusal of input it will not take, stated in
/// the sentence `message`.
fn assert_refused_with(case: &str, message: &str, reply: &Reply) {
    assert_eq!(
        (reply.status, reply.code(), reply.text("Message")),
        (
            INPUT_INVALID_STATUS,
            INPUT_INVALID_CODE.to_string(),
            Some(message.to_string())
        ),
        "case {case:?}: expected {INPUT_INVALID_STATUS} {INPUT_INVALID_CODE} {message:?}, got {} \
         with body {}",
        reply.status,
        reply.body
    );
}

/// Assert `reply` is that refusal in the surface's general sentence, which every
/// value but the grant scope is refused in.
fn assert_input_invalid(case: &str, reply: &Reply) {
    assert_refused_with(case, INPUT_INVALID_MESSAGE, reply);
}

/// Assert `reply` is that refusal in the sentence that names the grant scope.
fn assert_grant_scope_invalid(case: &str, reply: &Reply) {
    assert_refused_with(case, INVALID_GRANT_SCOPE_MESSAGE, reply);
}

/// One `<Tag>` list body fragment carrying exactly `pairs`.
fn tags_xml(pairs: &[(String, String)]) -> String {
    let mut xml = String::from("<Tags>");
    for (key, value) in pairs {
        xml.push_str(&format!(
            "<Tag><Key>{}</Key><Value>{}</Value></Tag>",
            xml_escape(key),
            xml_escape(value)
        ));
    }
    xml.push_str("</Tags>");
    xml
}

/// `POST /v20180820/accessgrantsinstance/grant` over `location_id`, narrowed by
/// `sub_prefix` and carrying `tags`.
async fn create_grant_with_tags(
    emulator: &Emulator,
    location_id: &str,
    sub_prefix: &str,
    tags: &[(String, String)],
) -> Reply {
    let body = format!(
        "<CreateAccessGrantRequest xmlns=\"{XMLNS}\">\
         <AccessGrantsLocationId>{}</AccessGrantsLocationId>\
         <AccessGrantsLocationConfiguration><S3SubPrefix>{}</S3SubPrefix>\
         </AccessGrantsLocationConfiguration>\
         <Grantee><GranteeType>IAM</GranteeType><GranteeIdentifier>{}</GranteeIdentifier>\
         </Grantee><Permission>{PERMISSION}</Permission>{}\
         </CreateAccessGrantRequest>",
        xml_escape(location_id),
        xml_escape(sub_prefix),
        xml_escape(GRANTEE_IDENTIFIER),
        tags_xml(tags)
    );
    call_in_region(
        &emulator.router,
        REGION,
        "POST",
        "/v20180820/accessgrantsinstance/grant",
        ACCOUNT,
        &body,
    )
    .await
}

/// `POST /v20180820/accessgrantsinstance/location` registering `location_scope`,
/// carrying `tags`.
async fn register_location(
    emulator: &Emulator,
    location_scope: &str,
    tags: &[(String, String)],
) -> Reply {
    let body = format!(
        "<CreateAccessGrantsLocationRequest xmlns=\"{XMLNS}\">\
         <LocationScope>{}</LocationScope><IAMRoleArn>{}</IAMRoleArn>{}\
         </CreateAccessGrantsLocationRequest>",
        xml_escape(location_scope),
        xml_escape(LOCATION_ROLE),
        tags_xml(tags)
    );
    call_in_region(
        &emulator.router,
        REGION,
        "POST",
        "/v20180820/accessgrantsinstance/location",
        ACCOUNT,
        &body,
    )
    .await
}

/// Every grant id the account's instance holds.
async fn grant_ids(emulator: &Emulator) -> Vec<String> {
    call_in_region(
        &emulator.router,
        REGION,
        "GET",
        "/v20180820/accessgrantsinstance/grants",
        ACCOUNT,
        "",
    )
    .await
    .texts("AccessGrantId")
}

/// Every location scope the account's instance holds.
async fn location_scopes(emulator: &Emulator) -> Vec<String> {
    call_in_region(
        &emulator.router,
        REGION,
        "GET",
        "/v20180820/accessgrantsinstance/locations",
        ACCOUNT,
        "",
    )
    .await
    .texts("LocationScope")
}

/// The tags `GET /v20180820/tags/<arn>` reports for `resource_arn`, sorted.
async fn sorted_tags(emulator: &Emulator, resource_arn: &str) -> Vec<(String, String)> {
    let read = call_in_region(
        &emulator.router,
        REGION,
        "GET",
        &format!("/v20180820/tags/{resource_arn}"),
        ACCOUNT,
        "",
    )
    .await;
    let mut pairs: Vec<(String, String)> = read
        .texts("Key")
        .into_iter()
        .zip(read.texts("Value"))
        .collect();
    pairs.sort();
    pairs
}

/// Register one location every grant of the tag-text table narrows, and report
/// its id.
async fn location_for_grants(emulator: &Emulator) -> String {
    let registered = register_location(emulator, "s3://tagged-grants", &[]).await;
    assert_eq!(
        registered.status, 200,
        "setup: the location every grant narrows must be registered, got {} with body {}",
        registered.status, registered.body
    );
    registered
        .text("AccessGrantsLocationId")
        .unwrap_or_else(|| panic!("setup: an AccessGrantsLocationId in {}", registered.body))
}

/// One tag the table below sends: the case, the pair, and whether this surface
/// takes it.
struct TagCase {
    case: &'static str,
    key: String,
    value: String,
    taken: bool,
}

/// The tag text every create below is asked to record. The rows differ along
/// which half carries the text, why it is outside the rules, and the script it is
/// written in.
fn tag_cases() -> Vec<TagCase> {
    vec![
        TagCase {
            case: "a key exactly at the published limit",
            key: "k".repeat(MAX_TAG_KEY_CHARS),
            value: "bound".to_string(),
            taken: true,
        },
        TagCase {
            case: "a key one character past the published limit",
            key: "k".repeat(MAX_TAG_KEY_CHARS + 1),
            value: "bound".to_string(),
            taken: false,
        },
        TagCase {
            case: "a value exactly at the published limit",
            key: "Team".to_string(),
            value: "v".repeat(MAX_TAG_VALUE_CHARS),
            taken: true,
        },
        TagCase {
            case: "a value one character past the published limit",
            key: "Team".to_string(),
            value: "v".repeat(MAX_TAG_VALUE_CHARS + 1),
            taken: false,
        },
        TagCase {
            case: "another script's letters, which the class admits",
            key: "Ключ".to_string(),
            value: "значение".to_string(),
            taken: true,
        },
        TagCase {
            case: "a key outside the published character class",
            key: "bad#key".to_string(),
            value: "bound".to_string(),
            taken: false,
        },
        TagCase {
            case: "a value outside the published character class",
            key: "Team".to_string(),
            value: "bad#value".to_string(),
            taken: false,
        },
        TagCase {
            case: "no characters in the key at all",
            key: String::new(),
            value: "bound".to_string(),
            taken: false,
        },
    ]
}

#[tokio::test]
async fn an_access_grant_takes_a_tag_inside_the_published_rules_and_refuses_one_outside_them() {
    let emulator = Emulator::start();
    assert_eq!(
        create_instance(&emulator, ACCOUNT, REGION).await.status,
        200,
        "setup: the account's Access Grants instance must be created first"
    );
    let location_id = location_for_grants(&emulator).await;

    for (index, row) in tag_cases().into_iter().enumerate() {
        let case = row.case;
        let tag = (row.key.clone(), row.value.clone());
        let before = grant_ids(&emulator).await;
        let created = create_grant_with_tags(
            &emulator,
            &location_id,
            &format!("row-{index}/*"),
            std::slice::from_ref(&tag),
        )
        .await;
        let after = grant_ids(&emulator).await;
        if !row.taken {
            assert_input_invalid(&format!("{case}, creating a grant"), &created);
            assert_eq!(
                after, before,
                "case {case:?}: the refused create left a grant behind, grants are now {after:?}"
            );
            continue;
        }

        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the create to be served, got {} with body {}",
            created.status, created.body
        );
        let id = created
            .text("AccessGrantId")
            .unwrap_or_else(|| panic!("case {case:?}: an AccessGrantId in {}", created.body));
        // `AccessGrantId` is `@length` 1..64 `@pattern ^[a-zA-Z0-9\-]+$`.
        assert!(
            (1..=64).contains(&id.chars().count())
                && id
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-'),
            "case {case:?}: expected an id the modelled AccessGrantId pattern admits, got {id:?}"
        );
        let arn = created
            .text("AccessGrantArn")
            .unwrap_or_else(|| panic!("case {case:?}: an AccessGrantArn in {}", created.body));
        assert_eq!(
            arn,
            format!("arn:aws:s3:{REGION}:{ACCOUNT}:access-grants/{INSTANCE_ID}/grant/{id}"),
            "case {case:?}: expected the grant's ARN to name the instance and the grant"
        );
        assert_eq!(
            sorted_tags(&emulator, &arn).await,
            vec![tag.clone()],
            "case {case:?}: expected the create's tag to read back whole through \
             ListTagsForResource"
        );
        assert_eq!(
            after.len(),
            before.len() + 1,
            "case {case:?}: expected the served create to record exactly one grant"
        );
    }
}

#[tokio::test]
async fn the_access_grants_creates_that_record_a_tag_set_read_the_same_text_rules() {
    let emulator = Emulator::start();

    // The instance create is itself one of them, so its own tag set is the first
    // row's subject: a tag outside the rules must leave the account with no
    // instance at all.
    let refused_instance = call_in_region(
        &emulator.router,
        REGION,
        "POST",
        "/v20180820/accessgrantsinstance",
        ACCOUNT,
        &format!(
            "<CreateAccessGrantsInstanceRequest xmlns=\"{XMLNS}\">{}\
             </CreateAccessGrantsInstanceRequest>",
            tags_xml(&[("bad#key".to_string(), "bound".to_string())])
        ),
    )
    .await;
    assert_input_invalid("a key outside the class, creating the instance", &refused_instance);
    let read = call_in_region(
        &emulator.router,
        REGION,
        "GET",
        "/v20180820/accessgrantsinstance",
        ACCOUNT,
        "",
    )
    .await;
    assert_eq!(
        read.status, 404,
        "the refused create recorded an instance, the read answered {} with body {}",
        read.status, read.body
    );

    assert_eq!(
        create_instance(&emulator, ACCOUNT, REGION).await.status,
        200,
        "setup: the instance must be created before a location is registered"
    );
    let overlong_key = "k".repeat(MAX_TAG_KEY_CHARS + 1);
    let refused_location = register_location(
        &emulator,
        "s3://refused-location",
        &[(overlong_key, "bound".to_string())],
    )
    .await;
    assert_input_invalid(
        "a key one past the limit, registering a location",
        &refused_location,
    );
    assert!(
        !location_scopes(&emulator)
            .await
            .iter()
            .any(|scope| scope == "s3://refused-location"),
        "the refused registration recorded a location"
    );

    // And the same create, with the longest key the rules admit, is carried out
    // and reads its tag back.
    let longest_key = "k".repeat(MAX_TAG_KEY_CHARS);
    let registered = register_location(
        &emulator,
        "s3://tagged-location",
        &[(longest_key.clone(), "bound".to_string())],
    )
    .await;
    assert_eq!(
        registered.status, 200,
        "expected the registration carrying a key at the limit to be served, got {} with body {}",
        registered.status, registered.body
    );
    let arn = registered
        .text("AccessGrantsLocationArn")
        .unwrap_or_else(|| panic!("an AccessGrantsLocationArn in {}", registered.body));
    assert_eq!(
        sorted_tags(&emulator, &arn).await,
        vec![(longest_key, "bound".to_string())],
        "expected the registration's tag to read back whole"
    );
}

/// One form an S3 path can be written in: the case, how the path is built over a
/// name of the row's own, and whether it is an S3 path at all.
struct PathForm {
    case: &'static str,
    path: fn(&str) -> String,
    an_s3_path: bool,
}

/// The path forms every path-taking call below is asked with.
fn path_forms() -> Vec<PathForm> {
    vec![
        PathForm {
            case: "the default location, which is the scheme alone",
            path: |_| "s3://".to_string(),
            an_s3_path: true,
        },
        PathForm {
            case: "a bucket",
            path: |name| format!("s3://{name}"),
            an_s3_path: true,
        },
        PathForm {
            case: "a bucket and prefix",
            path: |name| format!("s3://{name}/daily/"),
            an_s3_path: true,
        },
        PathForm {
            case: "an object key",
            path: |name| format!("s3://{name}/daily/q1.csv"),
            an_s3_path: true,
        },
        PathForm {
            // A URI scheme is case-insensitive, and this model's own
            // documentation writes this one both ways.
            case: "an upper-case spelling of the scheme",
            path: |name| format!("S3://{name}"),
            an_s3_path: true,
        },
        PathForm {
            case: "a path with no scheme at all",
            path: |name| format!("{name}/daily"),
            an_s3_path: false,
        },
        PathForm {
            case: "a bare name",
            path: |name| name.to_string(),
            an_s3_path: false,
        },
        PathForm {
            case: "another scheme",
            path: |name| format!("https://{name}"),
            an_s3_path: false,
        },
        PathForm {
            case: "the scheme missing a slash",
            path: |name| format!("s3:/{name}"),
            an_s3_path: false,
        },
    ]
}

/// One call of the surface that takes an S3 path: the case, how the call is
/// addressed with a path, and the status it answers a path inside the rule with.
struct PathCall {
    case: &'static str,
    method: &'static str,
    /// The request URI for a path, already escaped where it travels in a query.
    uri: fn(&str) -> String,
    /// What a path the rule admits is answered with: `GetDataAccess` answers the
    /// authorization refusal because no grant covers the target, which is still
    /// the call being carried out.
    served: (u16, Option<&'static str>),
    /// The sentence a path outside the rule is refused in: the member class the
    /// path travels in decides it.
    refusal_message: &'static str,
}

/// Every call of this surface that takes an S3 path in its request.
fn path_calls() -> Vec<PathCall> {
    vec![
        PathCall {
            case: "ListCallerAccessGrants, narrowed by a grant scope",
            method: "GET",
            uri: |path| {
                format!(
                    "/v20180820/accessgrantsinstance/caller/grants?grantscope={}",
                    query_escape(path)
                )
            },
            served: (200, None),
            refusal_message: INVALID_GRANT_SCOPE_MESSAGE,
        },
        PathCall {
            case: "ListAccessGrants, narrowed by a grant scope",
            method: "GET",
            uri: |path| {
                format!(
                    "/v20180820/accessgrantsinstance/grants?grantscope={}",
                    query_escape(path)
                )
            },
            served: (200, None),
            refusal_message: INVALID_GRANT_SCOPE_MESSAGE,
        },
        PathCall {
            case: "GetDataAccess, asking about a target",
            method: "GET",
            uri: |path| {
                format!(
                    "/v20180820/accessgrantsinstance/dataaccess?target={}&permission={PERMISSION}",
                    query_escape(path)
                )
            },
            served: (UNGRANTED_STATUS, Some(UNGRANTED_CODE)),
            refusal_message: INPUT_INVALID_MESSAGE,
        },
    ]
}

#[tokio::test]
async fn every_s3_path_this_surface_takes_has_to_carry_the_s3_uri_scheme() {
    let emulator = Emulator::start();
    assert_eq!(
        create_instance(&emulator, ACCOUNT, REGION).await.status,
        200,
        "setup: the account's Access Grants instance must be created first"
    );

    for call in path_calls() {
        for (index, form) in path_forms().into_iter().enumerate() {
            let case = format!("{} / {}", call.case, form.case);
            let path = (form.path)(&format!("scope-{index}"));
            let reply = call_in_region(
                &emulator.router,
                REGION,
                call.method,
                &(call.uri)(&path),
                ACCOUNT,
                "",
            )
            .await;
            if form.an_s3_path {
                let (status, code) = call.served;
                assert_eq!(
                    reply.status, status,
                    "case {case:?} with path {path:?}: expected the call to be carried out with \
                     {status}, got {} with body {}",
                    reply.status, reply.body
                );
                if let Some(code) = code {
                    assert_eq!(
                        reply.code(),
                        code,
                        "case {case:?} with path {path:?}: expected the code {code}, got body {}",
                        reply.body
                    );
                }
            } else {
                assert_refused_with(
                    &format!("{case} with path {path:?}"),
                    call.refusal_message,
                    &reply,
                );
            }
        }
    }
}

#[tokio::test]
async fn the_location_scope_a_registration_names_has_to_carry_the_s3_uri_scheme() {
    let emulator = Emulator::start();
    assert_eq!(
        create_instance(&emulator, ACCOUNT, REGION).await.status,
        200,
        "setup: the account's Access Grants instance must be created first"
    );

    for (index, form) in path_forms().into_iter().enumerate() {
        let case = form.case;
        let scope = (form.path)(&format!("registered-{index}"));
        let registered = register_location(&emulator, &scope, &[]).await;
        let held = location_scopes(&emulator).await;
        if form.an_s3_path {
            assert_eq!(
                registered.status, 200,
                "case {case:?} with scope {scope:?}: expected the registration to be served, got \
                 {} with body {}",
                registered.status, registered.body
            );
            assert_eq!(
                registered.text("LocationScope"),
                Some(scope.clone()),
                "case {case:?}: expected the registration to report the scope it recorded"
            );
            assert!(
                held.contains(&scope),
                "case {case:?} with scope {scope:?}: expected the listing to hold it, holds {held:?}"
            );
        } else {
            assert_input_invalid(&format!("{case} with scope {scope:?}"), &registered);
            assert!(
                !held.contains(&scope),
                "case {case:?} with scope {scope:?}: the refused registration recorded it"
            );
        }
    }
}

#[tokio::test]
async fn the_refusal_is_the_same_at_every_address_the_account_prefix_builds() {
    let emulator = Emulator::start();
    assert_eq!(
        create_instance(&emulator, ACCOUNT, REGION).await.status,
        200,
        "setup: the account's Access Grants instance must be created first"
    );
    let location_id = location_for_grants(&emulator).await;

    // The two calls the replayed checks drive, at every address a client builds:
    // the host prefix ahead of each endpoint authority, the bare authority, and an
    // absolute-form URI.
    for form in addressing_forms(ACCOUNT) {
        let case = &form.case;

        let refused = send(
            &emulator,
            &form,
            ACCOUNT,
            "GET",
            &format!(
                "/v20180820/accessgrantsinstance/caller/grants?grantscope={}",
                query_escape("reports/daily")
            ),
            "",
        )
        .await;
        assert_grant_scope_invalid(
            &format!("{case}: a caller listing narrowed by a path with no scheme"),
            &refused,
        );

        let served = send(
            &emulator,
            &form,
            ACCOUNT,
            "GET",
            &format!(
                "/v20180820/accessgrantsinstance/caller/grants?grantscope={}",
                query_escape("s3://reports/daily")
            ),
            "",
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected the same listing with the scheme to be carried out, got {} \
             with body {}",
            served.status, served.body
        );

        let body = format!(
            "<CreateAccessGrantRequest xmlns=\"{XMLNS}\">\
             <AccessGrantsLocationId>{}</AccessGrantsLocationId>\
             <AccessGrantsLocationConfiguration><S3SubPrefix>{}/*</S3SubPrefix>\
             </AccessGrantsLocationConfiguration>\
             <Grantee><GranteeType>IAM</GranteeType><GranteeIdentifier>{}</GranteeIdentifier>\
             </Grantee><Permission>{PERMISSION}</Permission>{}\
             </CreateAccessGrantRequest>",
            xml_escape(&location_id),
            xml_escape(&case.replace(|c: char| !c.is_ascii_alphanumeric(), "-")),
            xml_escape(GRANTEE_IDENTIFIER),
            tags_xml(&[("k".repeat(MAX_TAG_KEY_CHARS + 1), "bound".to_string())])
        );
        let before = grant_ids(&emulator).await;
        let refused_grant = send(
            &emulator,
            &form,
            ACCOUNT,
            "POST",
            "/v20180820/accessgrantsinstance/grant",
            &body,
        )
        .await;
        assert_input_invalid(
            &format!("{case}: a create carrying a key one past the limit"),
            &refused_grant,
        );
        assert_eq!(
            grant_ids(&emulator).await,
            before,
            "case {case:?}: the refused create left a grant behind"
        );
    }
}
