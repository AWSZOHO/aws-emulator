// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the chain of resolutions a WRITE performs against ANOTHER
//! emulated service.
//!
//! The rule under test: the values a request that stores an investigation group has to
//! resolve against another service — the `roleArn` the group gathers its data as, against
//! IAM, and the `kmsKeyId` its `encryptionConfiguration` names, against KMS — are
//! resolved in ONE order, the role first and the key second, and the FIRST resolution
//! with something to say is what the request is refused with. So
//! `CreateInvestigationGroup` and `UpdateInvestigationGroup` refuse the same pair of
//! values with the same 400 `ValidationException` and the same message, and accept the
//! same pair. The chain is `state::write_resolution_rejection`; every row below is driven
//! through BOTH writes and their answers compared.
//!
//! This service, IAM and KMS are mounted on ONE shared engine — the assembly
//! `core/router` performs — so every role a row names is a role IAM itself minted and
//! every key a key KMS itself minted, in the state each reports, and no part of this suite
//! tells this service anything about either.
//!
//! An account holds one investigation group per Region, a KMS key is regional and a role
//! lives in one IAM store, so each leg of each row gets its own emulator.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_aiops_aiops::state::{
    KMS_KEY_NOT_USABLE, ROLE_NOT_ASSUMABLE, SERVICE_PRINCIPAL,
};
use smithy_server_runtime::MultiServiceRouter;

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// An account OTHER than this one, for a value naming a resource of another account.
const FOREIGN_ACCOUNT: &str = "111122223333";

/// The Region every request below signs for.
const REGION: &str = "us-west-2";

/// The modelled error a refused write reports
/// (`smithy_query(query="shape",shape="ValidationException")`: `@httpError 400`).
const VALIDATION: &str = "ValidationException";

/// This service with IAM and KMS beside it on one engine, reached over the wire.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signing is not the subject here, so requests are unauthenticated; the
        // credential scope is still carried, because it is what names the Region.
        router.set_request_authentication(false);
        router.register_service(service_com_amazonaws_aiops_aiops::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// One restJson1 call to this service: its status and parsed body.
    async fn aiops(&self, method: &str, uri: &str, body: Option<&Value>) -> (u16, Value) {
        let mut builder = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("aiops.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDAIOPSTEST/20260101/{REGION}/aiops/\
                     aws4_request, SignedHeaders=host, Signature=0000"
                ),
            );
        let payload = match body {
            Some(value) => {
                builder = builder.header("content-type", "application/json");
                Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
            }
            None => Bytes::new(),
        };
        let request = builder.body(payload).expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let mut parsed = parse(&response.into_body());
        // restJson1 carries the error shape in `__type`, and the framework also sets the
        // `x-amzn-errortype` header; fold the header in so one accessor reads either.
        if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
            map.entry("__type")
                .or_insert_with(|| Value::String(error_type));
        }
        (status, parsed)
    }

    /// A key KMS itself minted in [`REGION`], answered by the ARN KMS reports for it —
    /// read off the response rather than constructed, so a row names the key KMS holds.
    async fn created_key(&self, case: &str) -> String {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("kms.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", "TrentService.CreateKey")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDAIOPSTEST/20260101/{REGION}/kms/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(Bytes::from("{}"))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let created = parse(&response.into_body());
        assert_eq!(
            status, 200,
            "case {case:?}: KMS CreateKey must succeed, got {status} / {created:?}"
        );
        created["KeyMetadata"]["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a created key carries an Arn, got {created}"))
            .to_string()
    }

    /// Create an IAM role named `name` carrying `trust` as its
    /// `AssumeRolePolicyDocument`, through IAM's OWN awsQuery wire, and answer the ARN IAM
    /// minted for it — read off the response rather than constructed, so the value an
    /// aiops request names is the one IAM actually holds.
    async fn created_role(&self, case: &str, name: &str, trust: &str) -> String {
        let body = format!(
            "Action=CreateRole&Version=2010-05-08&Path=%2F&RoleName={}&\
             AssumeRolePolicyDocument={}",
            encoded(name),
            encoded(trust)
        );
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", "iam.amazonaws.com")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(Bytes::from(body))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let xml = String::from_utf8(response.into_body().to_vec()).expect("a UTF-8 response body");
        assert_eq!(
            status, 200,
            "case {case:?}: IAM CreateRole {name:?} must succeed, got {status} {xml}"
        );
        let start = xml
            .find("<Arn>")
            .unwrap_or_else(|| panic!("case {case:?}: CreateRole returned no <Arn>: {xml}"))
            + "<Arn>".len();
        let end = xml[start..]
            .find("</Arn>")
            .unwrap_or_else(|| panic!("case {case:?}: CreateRole left <Arn> unclosed: {xml}"));
        xml[start..start + end].to_string()
    }

    /// `POST` an investigation group naming `role_arn` and, when given, `key`.
    async fn create(&self, role_arn: &str, key: Option<&str>) -> (u16, Value) {
        let mut body = json!({ "name": "resolution-probe", "roleArn": role_arn });
        if let Some(key) = key {
            body["encryptionConfiguration"] = json!({ "kmsKeyId": key });
        }
        self.aiops("POST", "/investigationGroups", Some(&body))
            .await
    }

    /// `PATCH` the group `identifier`, naming `role_arn` and, when given, `key`.
    async fn update(
        &self,
        identifier: &str,
        role_arn: Option<&str>,
        key: Option<&str>,
    ) -> (u16, Value) {
        let mut body = json!({});
        if let Some(role_arn) = role_arn {
            body["roleArn"] = json!(role_arn);
        }
        if let Some(key) = key {
            body["encryptionConfiguration"] = json!({ "kmsKeyId": key });
        }
        self.aiops(
            "PATCH",
            &format!("/investigationGroups/{}", encoded(identifier)),
            Some(&body),
        )
        .await
    }

    /// Read the group back; the whole body, so a row can compare every member it may
    /// have written.
    async fn get(&self, case: &str, identifier: &str) -> Value {
        let (status, body) = self
            .aiops(
                "GET",
                &format!("/investigationGroups/{}", encoded(identifier)),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetInvestigationGroup, got {status} / {body:?}"
        );
        body
    }

    /// Assert this Region holds no investigation group: a refused create must have
    /// persisted nothing, and must not have consumed the Region's one-group quota either.
    async fn assert_no_group(&self, case: &str) {
        let (status, listed) = self.aiops("GET", "/investigationGroups", None).await;
        let groups = listed
            .get("investigationGroups")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        assert_eq!(
            (status, groups),
            (200, 0),
            "case {case:?}: a refused create must store no group, got {status} / {listed:?}"
        );
    }
}

/// A response body as JSON; an empty body reads as `Value::Null`.
fn parse(raw: &Bytes) -> Value {
    if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(raw).to_string()))
    }
}

/// The modelled error shape a failed call reported.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        // An error `__type` may be namespaced (`com.amazonaws.aiops#Foo`).
        .rsplit('#')
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The `message` a failed call carried.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// Everything but RFC 3986's unreserved characters, which is what an SDK leaves literal
/// both in one `@httpLabel` path segment and in one value of a
/// `application/x-www-form-urlencoded` body.
const UNRESERVED: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// Percent-encode one value the way an SDK sends it — as one `@httpLabel` path segment,
/// which may not carry a raw `/`, and as one value of IAM's awsQuery form body — through
/// the crate that implements the encoding.
fn encoded(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, UNRESERVED).to_string()
}

/// A trust document with one statement: `effect` for the service `principal` performing
/// `action`.
fn trust(effect: &str, principal: &str, action: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": effect,
            "Principal": { "Service": principal },
            "Action": action,
        }],
    })
    .to_string()
}

/// Which role of the pair a row names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    /// A role IAM holds whose trust document admits this service.
    Assumable,
    /// A role IAM holds whose trust document admits another service only.
    Untrusted,
    /// A role of this account IAM holds nothing under.
    Absent,
    /// An ARN that names no IAM role at all.
    NotAnIamEntity,
}

/// Which key of the pair a row names.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Key {
    /// No `encryptionConfiguration` at all, so there is no key to resolve.
    None,
    /// The ARN of a key KMS minted and reports enabled.
    Usable,
    /// A well-formed key ARN of this Region KMS holds no key under.
    Absent,
    /// That same key id under another account, which KMS reports as not this caller's.
    ForeignAccount,
}

/// What the chain must answer for one pair of values.
#[derive(PartialEq, Eq, Debug)]
enum Expected {
    /// Both resolutions accept, so the write is served.
    Served,
    /// The write is refused with the modelled `ValidationException` carrying this
    /// sentence, and nothing is written.
    Refused(&'static str),
}

/// One row: a `roleArn` and a key, and what both writes must answer for the pair.
struct Row {
    case: &'static str,
    role: Role,
    key: Key,
    expected: Expected,
}

/// The table. The rule is "one chain, one order, both writes", so the rows differ along
/// WHICH link of the chain the request violates, along the FORM of the unusable value
/// (a role IAM holds but does not trust, a role IAM holds nothing under, an ARN that is
/// no role at all; a key ARN KMS holds nothing under, a key ARN of another account), and
/// along HOW MANY links are violated at once — which is what pins the ORDER the two
/// resolutions are applied in. The last row violates neither link, so it pins that the
/// shared chain still lets a usable pair through.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a role this service cannot assume, with no key to resolve",
            role: Role::Untrusted,
            key: Key::None,
            expected: Expected::Refused(ROLE_NOT_ASSUMABLE),
        },
        Row {
            case: "a role this account does not hold, beside a usable key",
            role: Role::Absent,
            key: Key::Usable,
            expected: Expected::Refused(ROLE_NOT_ASSUMABLE),
        },
        Row {
            case: "a usable role beside a key KMS holds nothing under",
            role: Role::Assumable,
            key: Key::Absent,
            expected: Expected::Refused(KMS_KEY_NOT_USABLE),
        },
        Row {
            case: "a usable role beside a key of another account",
            role: Role::Assumable,
            key: Key::ForeignAccount,
            expected: Expected::Refused(KMS_KEY_NOT_USABLE),
        },
        // BOTH links violated: the FIRST one — the role — is what reports, whichever
        // write carried the request.
        Row {
            case: "an untrusted role and a key KMS holds nothing under",
            role: Role::Untrusted,
            key: Key::Absent,
            expected: Expected::Refused(ROLE_NOT_ASSUMABLE),
        },
        Row {
            case: "an ARN that is no role at all and a key of another account",
            role: Role::NotAnIamEntity,
            key: Key::ForeignAccount,
            expected: Expected::Refused(ROLE_NOT_ASSUMABLE),
        },
        Row {
            case: "a role this account does not hold and a key KMS holds nothing under",
            role: Role::Absent,
            key: Key::Absent,
            expected: Expected::Refused(ROLE_NOT_ASSUMABLE),
        },
        // Neither link violated.
        Row {
            case: "a usable role and a usable key",
            role: Role::Assumable,
            key: Key::Usable,
            expected: Expected::Served,
        },
    ]
}

/// A fresh emulator holding one role this service can assume, one it cannot, and one
/// enabled key — every record put there through the OWNING service's own API, so what the
/// chain is judged on is what IAM and KMS report. Answers the role and the key ARN the
/// row's two values are built from.
async fn seeded(case: &str, role: Role, key: Key) -> (Emulator, String, Option<String>) {
    let emulator = Emulator::new();
    let key_arn = emulator.created_key(case).await;
    let key_id = key_arn
        .rsplit_once("key/")
        .expect("a key ARN carries a key id")
        .1
        .to_string();

    let role_arn = match role {
        Role::Assumable => {
            emulator
                .created_role(
                    case,
                    "aiops-chain-role",
                    &trust("Allow", SERVICE_PRINCIPAL, "sts:AssumeRole"),
                )
                .await
        }
        Role::Untrusted => {
            emulator
                .created_role(
                    case,
                    "aiops-chain-untrusted",
                    &trust("Allow", "ec2.amazonaws.com", "sts:AssumeRole"),
                )
                .await
        }
        Role::Absent => format!("arn:aws:iam::{ACCOUNT}:role/aiops-never-created"),
        Role::NotAnIamEntity => format!("arn:aws:s3:::{ACCOUNT}-investigation-data"),
    };

    let named_key = match key {
        Key::None => None,
        Key::Usable => Some(key_arn),
        Key::Absent => Some(format!(
            "arn:aws:kms:{REGION}:{ACCOUNT}:key/8d6a0b2e-19cc-4ff6-9a6f-2d0f6b5b1cf3"
        )),
        Key::ForeignAccount => Some(format!(
            "arn:aws:kms:{REGION}:{FOREIGN_ACCOUNT}:key/{key_id}"
        )),
    };

    (emulator, role_arn, named_key)
}

/// The members a write may replace, which a refused write must leave exactly as they
/// were.
const WRITTEN_MEMBERS: &[&str] = &[
    "roleArn",
    "encryptionConfiguration",
    "lastModifiedAt",
    "lastModifiedBy",
];

/// Both writes apply ONE resolution chain, in one order: for every row the create and the
/// update answer with the same status, the same modelled error and the same sentence, and
/// a refused write stores nothing.
#[tokio::test]
async fn both_writes_apply_one_resolution_chain() {
    for row in rows() {
        let case = row.case;

        // The create leg: its own emulator, because a refused create must leave the
        // Region holding no group at all.
        let (creating, create_role, create_key) = seeded(case, row.role, row.key).await;
        let (create_status, created) = creating.create(&create_role, create_key.as_deref()).await;

        // The update leg: its own emulator, holding a group created with a role this
        // service can assume and no customer managed key, so the pair the update names is
        // what the chain judges.
        let (updating, update_role, update_key) = seeded(case, row.role, row.key).await;
        let original_role = updating
            .created_role(
                case,
                "aiops-chain-original",
                &trust("Allow", SERVICE_PRINCIPAL, "sts:AssumeRole"),
            )
            .await;
        let (status, target) = updating.create(&original_role, None).await;
        assert_eq!(
            status, 201,
            "case {case:?}: the group the update addresses must be created, got {status} / \
             {target:?}"
        );
        let arn = target
            .get("arn")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the create carried no arn, got {target:?}"))
            .to_string();
        let before = updating.get(case, &arn).await;
        let (update_status, updated) = updating
            .update(&arn, Some(&update_role), update_key.as_deref())
            .await;

        match row.expected {
            Expected::Refused(sentence) => {
                for (operation, status, body) in [
                    ("CreateInvestigationGroup", create_status, &created),
                    ("UpdateInvestigationGroup", update_status, &updated),
                ] {
                    assert_eq!(
                        (status, error_code(body), message(body)),
                        (400, VALIDATION.to_string(), sentence.to_string()),
                        "case {case:?}: expected {operation} to refuse the pair with a 400 \
                         {VALIDATION} saying {sentence:?}, got {status} / {body:?}"
                    );
                }
                // The two writes refuse it IDENTICALLY, which is what one shared chain
                // buys: the same link reports, in the same sentence.
                assert_eq!(
                    message(&created),
                    message(&updated),
                    "case {case:?}: the two writes must report one refusal the same way, got \
                     {:?} and {:?}",
                    message(&created),
                    message(&updated)
                );
                creating.assert_no_group(case).await;
                let after = updating.get(case, &arn).await;
                for member in WRITTEN_MEMBERS {
                    assert_eq!(
                        after.get(member),
                        before.get(member),
                        "case {case:?}: a refused update must leave {member} alone, was {:?} now \
                         {:?}",
                        before.get(member),
                        after.get(member)
                    );
                }
            }
            Expected::Served => {
                assert_eq!(
                    create_status, 201,
                    "case {case:?}: expected the create to be served, got {create_status} / \
                     {created:?}"
                );
                assert_eq!(
                    update_status, 200,
                    "case {case:?}: expected the update to be served, got {update_status} / \
                     {updated:?}"
                );
                // Served means STORED: both writes' values are what a later read reports.
                let created_arn = created
                    .get("arn")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: the create carried no arn, got {created:?}")
                    })
                    .to_string();
                for (operation, emulator, identifier, role, key) in [
                    (
                        "CreateInvestigationGroup",
                        &creating,
                        created_arn.as_str(),
                        create_role.as_str(),
                        create_key.as_deref(),
                    ),
                    (
                        "UpdateInvestigationGroup",
                        &updating,
                        arn.as_str(),
                        update_role.as_str(),
                        update_key.as_deref(),
                    ),
                ] {
                    let read = emulator.get(case, identifier).await;
                    assert_eq!(
                        read.get("roleArn").and_then(Value::as_str),
                        Some(role),
                        "case {case:?}: {operation} must store the role it resolved, got {read:?}"
                    );
                    assert_eq!(
                        read.get("encryptionConfiguration")
                            .and_then(|configuration| configuration.get("kmsKeyId"))
                            .and_then(Value::as_str),
                        key,
                        "case {case:?}: {operation} must store the key it resolved, got {read:?}"
                    );
                }
            }
        }
    }
}
