// SPDX-License-Identifier: CC0-1.0

//! The deleted role's outstanding session, driven against the emulator a customer STARTS —
//! over its own TLS front door, with each call signed as an SDK signs it.
//!
//! RULE: a temporary credential speaks for the IAM principal it was minted for, so once the
//! account stops holding that role every call signed with the credential is refused at
//! CREDENTIAL RESOLUTION — HTTP 403 with the service's unknown-credential code and the fixed
//! sentence that stage carries — whichever service it is presented to and whichever operation
//! it names, the identity report that needs no permission included; and a resource policy whose
//! `Principal` named the role, or a session of it, reads back as that role's unique id, because
//! "when you save a policy that contains a principal, AWS transforms the principal's ARN into
//! the principal's underlying unique ID" and "if you delete the principal entity, the principal
//! ID in the policy is no longer valid" (IAM User Guide, *Principals*). A role created again
//! under the same name is a DIFFERENT principal carrying a new unique id, so neither half comes
//! back, and a session of the recreated role is authorized by its own grants alone.
//!
//! The tables over what the rule generalises over — the request form the credential is presented
//! in, the path the account holds the role under, the spelling the statement names the principal
//! by, and the kind of credential behind it — are read where the three services it takes already
//! stand on one engine, in
//! `services/service-com-amazonaws-sqs-amazonsqs/tests/all/withdrawn_credentials_and_deleted_principals.rs`.
//! This suite answers the other half of the question: a client whose calls travel over the
//! started emulator's socket, against the binary's own runtime, is answered the same way and is
//! answered AT ALL — a call that never returns is a client hung on a request, which no in-process
//! dispatch can show. Nothing here asserts how fast the host runs: every assertion is about the
//! answer, and each refusal is read on the FIRST call rather than waited for, because a credential
//! resolves to nobody the moment the account stops holding its principal.
//!
//! The probes differ along what the rule generalises over: the service presented the credential
//! and its protocol family (the identity service's `awsQuery` form body, Amazon SQS's
//! `awsJson1_0` target), the operation named (an identity report, a data-plane send, an
//! attribute read), which spelling the queue's policy names the principal by (the session's own
//! ARN, the role's ARN), and the phase the account is in (the role held, deleted, created again
//! under the same name).

use serde_json::{json, Value};

use crate::query_wire::{element, form_encode, opt_element};
use crate::started_emulator::Started;

/// The Region every call below is signed for and addressed to.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// The class each service names a credential that resolves to no principal by, and the fixed
/// sentence AWS's credential-resolution stage carries for it. Spelled out rather than imported,
/// because the NAMES are the requirement.
const UNKNOWN_CREDENTIAL_CODE: &str = "InvalidClientTokenId";
const UNKNOWN_CREDENTIAL_MESSAGE: &str = "The security token included in the request is invalid.";

/// The name Amazon SQS's JSON request form knows that class by, and the legacy query code it
/// reports beside it for a client that asked for that report.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";

/// The policy-language version every document here states.
const POLICY_VERSION: &str = "2012-10-17";

/// The session name the credential under test is minted under, and the one the recreated role's
/// session carries.
const OLD_SESSION: &str = "behavioural-old";
const NEW_SESSION: &str = "behavioural-new";

/// The inline policy name the role carries.
const GRANT: &str = "granted";

/// One credential a request presents: the key id its credential scope names, the secret it is
/// signed with and — for a temporary credential — the session token it carries.
///
/// Deliberately not `Debug`: the secret half must not reach a test's output through an
/// assertion that happens to name the whole credential.
struct Presented {
    access_key_id: String,
    secret_access_key: String,
    session_token: Option<String>,
}

/// The account's own administrative credential: the key pair the started emulator published.
fn account_credential(emulator: &Started) -> Presented {
    Presented {
        access_key_id: emulator.key().to_string(),
        secret_access_key: emulator.secret().to_string(),
        session_token: None,
    }
}

/// One signed call over the started emulator's TLS front door, answered as its status and body
/// text — with the response's `x-amzn-query-error` report beside them, which is how an
/// `awsQueryCompatible` endpoint names the legacy code of the class its JSON body states.
///
/// `Err` carries the transport's own diagnosis, so a call the emulator never answers is a case
/// this suite reports rather than a hang with no explanation.
fn exchange(
    emulator: &Started,
    credential: &Presented,
    signing_name: &str,
    host: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> Result<(u16, String, String), String> {
    use aws_sigv4::http_request::{sign, SignableBody, SignableRequest, SigningSettings};
    use aws_sigv4::sign::v4::SigningParams;

    let uri = format!("https://127.0.0.1:{}/", emulator.port());
    let mut request = http::Request::builder().method("POST").uri(&uri);
    request = request.header("host", host);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    if let Some(token) = &credential.session_token {
        request = request.header("x-amz-security-token", token.as_str());
    }
    let mut request = request.body(body).expect("a well-formed request");

    let identity = aws_credential_types::Credentials::new(
        &credential.access_key_id,
        &credential.secret_access_key,
        credential.session_token.clone(),
        None,
        "the presented credential",
    )
    .into();
    let params = SigningParams::builder()
        .identity(&identity)
        .region(REGION)
        .name(signing_name)
        .time(std::time::SystemTime::now())
        .settings(SigningSettings::default())
        .build()
        .expect("signing parameters")
        .into();
    let owned: Vec<(String, String)> = request
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    let borrowed = owned
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()));
    let signable = SignableRequest::new(
        "POST",
        &uri,
        borrowed,
        SignableBody::Bytes(request.body()),
    )
    .expect("the request is signable");
    let (instructions, _) = sign(signable, &params)
        .expect("the request signs")
        .into_parts();
    instructions.apply_to_request_http1x(&mut request);

    let sendable = request
        .try_into()
        .map_err(|error| format!("{uri} is not a request reqwest can send: {error}"))?;
    let response = emulator
        .client()
        .execute(sendable)
        .map_err(|error| format!("nothing answered at {uri}: {error}"))?;
    let status = response.status().as_u16();
    let query_code = response
        .headers()
        .get("x-amzn-query-error")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .to_string();
    Ok((status, query_code, response.text().unwrap_or_default()))
}

/// One call that must be ANSWERED, whatever the answer says.
fn answered(
    emulator: &Started,
    credential: &Presented,
    case: &str,
    signing_name: &str,
    host: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, String, String) {
    exchange(emulator, credential, signing_name, host, headers, body).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the emulator must answer the call at all: {error}\n\nits log:\n{}",
            emulator.log()
        )
    })
}

/// One `awsQuery` action of the identity service or of the token service, by signing name.
fn query(
    emulator: &Started,
    credential: &Presented,
    case: &str,
    signing_name: &str,
    version: &str,
    body: &str,
) -> (u16, String) {
    let host = match signing_name {
        "iam" => "iam.amazonaws.com".to_string(),
        other => format!("{other}.amazonaws.com"),
    };
    let (status, _, text) = answered(
        emulator,
        credential,
        case,
        signing_name,
        &host,
        &[("content-type", "application/x-www-form-urlencoded")],
        format!("Version={version}&{body}").into_bytes(),
    );
    (status, text)
}

fn iam(emulator: &Started, credential: &Presented, case: &str, body: &str) -> (u16, String) {
    query(emulator, credential, case, "iam", "2010-05-08", body)
}

fn sts(emulator: &Started, credential: &Presented, case: &str, body: &str) -> (u16, String) {
    query(emulator, credential, case, "sts", "2011-06-15", body)
}

/// One Amazon SQS call on its JSON request form, as its status, the legacy query code it
/// reported beside the class, and the parsed body.
fn sqs(
    emulator: &Started,
    credential: &Presented,
    case: &str,
    operation: &str,
    body: &Value,
) -> (u16, String, Value) {
    let target = format!("AmazonSQS.{operation}");
    let (status, query_code, text) = answered(
        emulator,
        credential,
        case,
        "sqs",
        &format!("sqs.{REGION}.amazonaws.com"),
        &[
            ("content-type", "application/x-amz-json-1.0"),
            ("x-amz-target", target.as_str()),
        ],
        body.to_string().into_bytes(),
    );
    let parsed = serde_json::from_str::<Value>(&text).unwrap_or(Value::String(text));
    (status, query_code, parsed)
}

/// One Amazon SQS call that must be SERVED.
fn served_sqs(
    emulator: &Started,
    credential: &Presented,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, _, parsed) = sqs(emulator, credential, case, operation, body);
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon SQS {operation} must be served, got {status} with {parsed}"
    );
    parsed
}

/// A trust policy letting the account root assume the role.
fn trust_policy() -> String {
    json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// A queue created as the account owner, with a `Policy` granting `principal` a send on it
/// written through `SetQueueAttributes` afterwards: its url and its ARN.
fn given_queue(
    emulator: &Started,
    account: &Presented,
    case: &str,
    name: &str,
    principal: &str,
) -> (String, String) {
    let arn = format!("arn:aws:sqs:{REGION}:{ACCOUNT}:{name}");
    let created = served_sqs(
        emulator,
        account,
        case,
        "CreateQueue",
        &json!({"QueueName": name}),
    );
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue answered no QueueUrl: {created}"))
        .to_string();
    let document = json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": principal},
            "Action": "sqs:SendMessage",
            "Resource": arn,
        }],
    })
    .to_string();
    served_sqs(
        emulator,
        account,
        case,
        "SetQueueAttributes",
        &json!({"QueueUrl": url, "Attributes": {"Policy": document}}),
    );
    (url, arn)
}

/// One role of this account trusting the account root, carrying one inline policy allowing
/// `sqs:GetQueueAttributes` on `granted_resource`: its ARN and the `RoleId` IAM issued for it.
fn given_role(
    emulator: &Started,
    account: &Presented,
    case: &str,
    role_name: &str,
    granted_resource: &str,
) -> (String, String) {
    let (status, body) = iam(
        emulator,
        account,
        case,
        &format!(
            "Action=CreateRole&RoleName={role_name}&AssumeRolePolicyDocument={}",
            form_encode(&trust_policy())
        ),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role_name:?}) must be served, got {status}: {body}"
    );
    let role = (element(&body, "Arn"), element(&body, "RoleId"));
    let document = json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Action": "sqs:GetQueueAttributes",
            "Resource": granted_resource,
        }],
    })
    .to_string();
    let (status, body) = iam(
        emulator,
        account,
        case,
        &format!(
            "Action=PutRolePolicy&RoleName={role_name}&PolicyName={GRANT}&PolicyDocument={}",
            form_encode(&document)
        ),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy({role_name:?}) must be served, got {status}: {body}"
    );
    role
}

/// Assume `role_arn` under `session_name` as the account owner, and answer the credential STS
/// minted for that session.
fn assume_role(
    emulator: &Started,
    account: &Presented,
    case: &str,
    role_arn: &str,
    session_name: &str,
) -> Presented {
    let (status, body) = sts(
        emulator,
        account,
        case,
        &format!("Action=AssumeRole&RoleArn={role_arn}&RoleSessionName={session_name}"),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole({role_arn:?}) must be served, got {status}: {body}"
    );
    Presented {
        access_key_id: element(&body, "AccessKeyId"),
        secret_access_key: element(&body, "SecretAccessKey"),
        session_token: Some(element(&body, "SessionToken")),
    }
}

/// Delete `role_name` with the inline policy it carries, and read back that the account holds no
/// role under that name any more.
fn withdraw_role(emulator: &Started, account: &Presented, case: &str, role_name: &str) {
    for action in [
        format!("Action=DeleteRolePolicy&RoleName={role_name}&PolicyName={GRANT}"),
        format!("Action=DeleteRole&RoleName={role_name}"),
    ] {
        let (status, body) = iam(emulator, account, case, &action);
        assert_eq!(
            status, 200,
            "case {case:?}: {action} must be served, got {status}: {body}"
        );
    }
    let (status, body) = iam(
        emulator,
        account,
        case,
        &format!("Action=GetRole&RoleName={role_name}"),
    );
    assert_eq!(
        (status, opt_element(&body, "Code").as_deref()),
        (404, Some("NoSuchEntity")),
        "case {case:?}: the account must hold {role_name:?} no longer, got {status}: {body}"
    );
}

/// Every probe the credential under test makes, asserted REFUSED as an unknown credential at the
/// FIRST call: the identity report, and a send and an attribute read on each queue.
fn every_probe_is_refused(
    emulator: &Started,
    credential: &Presented,
    stage: &str,
    queues: &[(&str, &str)],
) {
    let (status, body) = sts(emulator, credential, stage, "Action=GetCallerIdentity");
    assert_eq!(
        (
            status,
            opt_element(&body, "Code").unwrap_or_default(),
            opt_element(&body, "Message").unwrap_or_default(),
        ),
        (
            403,
            UNKNOWN_CREDENTIAL_CODE.to_string(),
            UNKNOWN_CREDENTIAL_MESSAGE.to_string(),
        ),
        "case {stage:?}: GetCallerIdentity must be refused as an unknown credential, got \
         {status}: {body}"
    );

    for (label, url) in queues {
        for (operation, request) in [
            (
                "SendMessage",
                json!({"QueueUrl": url, "MessageBody": "probe"}),
            ),
            (
                "GetQueueAttributes",
                json!({"QueueUrl": url, "AttributeNames": ["QueueArn"]}),
            ),
        ] {
            let case = format!("{stage} on {label}");
            let (status, query_code, parsed) =
                sqs(emulator, credential, &case, operation, &request);
            let reported = (
                status,
                parsed["__type"].as_str().unwrap_or_default().to_string(),
                parsed["message"].as_str().unwrap_or_default().to_string(),
                query_code,
            );
            assert_eq!(
                (
                    reported.0,
                    reported.1.as_str(),
                    reported.2.as_str(),
                    reported.3.as_str(),
                ),
                (
                    403,
                    UNRECOGNIZED_CLIENT,
                    UNKNOWN_CREDENTIAL_MESSAGE,
                    UNKNOWN_CREDENTIAL_CODE,
                ),
                "case {case:?}: {operation} must be refused as an unknown credential, got \
                 {reported:?}"
            );
        }
    }
}

/// The `Principal.AWS` values a stored queue `Policy` reads back as, in document order.
fn principal_values(document: &str) -> Vec<String> {
    let parsed: Value = serde_json::from_str(document).unwrap_or(Value::Null);
    parsed["Statement"]
        .as_array()
        .map(|statements| {
            statements
                .iter()
                .filter_map(|statement| statement["Principal"]["AWS"].as_str())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: over the started emulator's own front door, a session of a role the account no longer
/// holds is refused by every service it is presented to on the first call, the statements that
/// named that role read back as its unique id, and a role created again under the same name
/// revives neither.
#[test]
fn a_session_of_a_deleted_role_is_refused_at_the_started_emulators_front_door() {
    let emulator = Started::start("deleted-role-session");
    let account = account_credential(&emulator);
    let role_name = "StartedWithdrawnRole";
    let role_arn = format!("arn:aws:iam::{ACCOUNT}:role/{role_name}");
    let session_arn = format!("arn:aws:sts::{ACCOUNT}:assumed-role/{role_name}/{OLD_SESSION}");
    let session_queue_arn = format!("arn:aws:sqs:{REGION}:{ACCOUNT}:StartedQsession");

    // One role whose inline grant names ONE of the two queues — so a served call can be told
    // apart from one a queue's own statement allowed — and, once it is held, two queues each
    // naming the principal by a DIFFERENT spelling.
    let (created_arn, first_id) = given_role(
        &emulator,
        &account,
        "the first role",
        role_name,
        &session_queue_arn,
    );
    assert_eq!(
        created_arn, role_arn,
        "the role must be held at the ARN its statements name, got {created_arn:?}"
    );
    let (session_queue, _) = given_queue(
        &emulator,
        &account,
        "the session-named queue",
        "StartedQsession",
        &session_arn,
    );
    let (role_queue, role_queue_arn) = given_queue(
        &emulator,
        &account,
        "the role-named queue",
        "StartedQrole",
        &role_arn,
    );
    let old = assume_role(
        &emulator,
        &account,
        "the old session",
        &role_arn,
        OLD_SESSION,
    );

    // The positive control: while the role stands every probe is SERVED — the identity report
    // from the credential, each send from the queue's own statement, and the attribute read
    // from the role's inline grant.
    let (status, body) = sts(&emulator, &old, "the live session", "Action=GetCallerIdentity");
    assert_eq!(
        (status, element(&body, "Arn")),
        (200, session_arn.clone()),
        "case 'the live session': GetCallerIdentity must report the session's own identity, got \
         {status}: {body}"
    );
    for (label, url) in [
        ("the session-named queue", &session_queue),
        ("the role-named queue", &role_queue),
    ] {
        served_sqs(
            &emulator,
            &old,
            label,
            "SendMessage",
            &json!({"QueueUrl": url, "MessageBody": "probe"}),
        );
    }
    served_sqs(
        &emulator,
        &old,
        "the live session",
        "GetQueueAttributes",
        &json!({"QueueUrl": session_queue, "AttributeNames": ["QueueArn"]}),
    );

    withdraw_role(&emulator, &account, "the deleted role", role_name);

    let queues = [
        ("the session-named queue", session_queue.as_str()),
        ("the role-named queue", role_queue.as_str()),
    ];
    every_probe_is_refused(&emulator, &old, "the role deleted", &queues);

    // The stored statements name the entity that is gone, each in the spelling its binding gave
    // it: the role's bare unique id, and that id with the session's own name after it.
    for (label, url, expected) in [
        (
            "the session-named queue",
            &session_queue,
            format!("{first_id}:{OLD_SESSION}"),
        ),
        ("the role-named queue", &role_queue, first_id.clone()),
    ] {
        let reported = served_sqs(
            &emulator,
            &account,
            label,
            "GetQueueAttributes",
            &json!({"QueueUrl": url, "AttributeNames": ["Policy"]}),
        );
        let document = reported["Attributes"]["Policy"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: the queue must report its Policy"))
            .to_string();
        let named = principal_values(&document);
        assert_eq!(
            named,
            vec![expected.clone()],
            "case {label:?}: expected the deleted role's unique id {expected:?}, got {named:?}"
        );
    }

    // A role created again under the SAME name carries a NEW unique id, so it is another
    // principal: the old session stays refused everywhere.
    let (_, second_id) = given_role(
        &emulator,
        &account,
        "the recreated role",
        role_name,
        &session_queue_arn,
    );
    assert_ne!(
        second_id, first_id,
        "case 'the recreated role': a role created again must carry a new RoleId, got \
         {second_id:?}"
    );
    every_probe_is_refused(&emulator, &old, "the role recreated", &queues);

    // And a session of the RECREATED role is authorized by its own grants alone: the statement
    // written for the role that was deleted grants it nothing, while the attribute read its
    // inline policy allows is served.
    let fresh = assume_role(
        &emulator,
        &account,
        "the new session",
        &role_arn,
        NEW_SESSION,
    );
    let (status, query_code, parsed) = sqs(
        &emulator,
        &fresh,
        "the new session",
        "SendMessage",
        &json!({"QueueUrl": role_queue, "MessageBody": "probe"}),
    );
    let denial = format!(
        "User: arn:aws:sts::{ACCOUNT}:assumed-role/{role_name}/{NEW_SESSION} is not authorized \
         to perform: sqs:sendmessage on resource: {role_queue_arn} because no identity-based \
         policy allows the sqs:sendmessage action"
    );
    let reported = (
        status,
        parsed["Message"].as_str().unwrap_or_default().to_string(),
        query_code,
    );
    assert_eq!(
        (reported.0, reported.1.as_str(), reported.2.as_str()),
        (403, denial.as_str(), "AccessDenied"),
        "case 'the new session': a statement written for the deleted role must grant the \
         recreated one nothing, got {reported:?}"
    );
    served_sqs(
        &emulator,
        &fresh,
        "the new session",
        "GetQueueAttributes",
        &json!({"QueueUrl": session_queue, "AttributeNames": ["QueueArn"]}),
    );
}
