// SPDX-License-Identifier: CC0-1.0

//! A deployment package that SHIPS ITS OWN AWS SDK, end to end over the wire: Lambda and
//! Amazon DynamoDB on ONE engine, a `python3.13` function whose multi-megabyte package carries
//! its own `boto3`/`botocore` installation beside the handler, and the items that SDK wrote
//! read back where a client reads them.
//!
//! RULE: the mounts of a function's own files precede the runtime's own directories on the
//! import path, so a module a deployment package ships is the module that is compiled and run
//! — its `__file__` is the path under the task root and the code that answers is the shipped
//! copy's own — and such a package reaches a service the way any client does: it resolves that
//! service's own endpoint host, sends its own request there and is answered by the service
//! itself, so a conditional write it makes is decided by the SERVICE — the first is stored, a
//! later one whose condition the stored item does not satisfy is refused with the service's own
//! error at the modelled status, and a refused write changes nothing. None of that depends on
//! how large the package is: every file a package within the service's own unzipped-size quota
//! ships is a file of the execution environment at its own path, whatever the number of files,
//! and such a package settles out of `Pending` and serves `Invoke` inside an ordinary bounded
//! wait.
//!
//! The rows differ along what the rule generalises over: WHICH distribution of the shipped
//! installation is imported and whether it is a package, a submodule of one or a single-module
//! one; WHICH key a write addresses; the FORM of the condition it carries (an existence check
//! and a comparison against an attribute value); and whether the stored item satisfies it, so
//! the write is served or refused. The writes are made across TWO invocations of the same
//! function, as a client makes them, and the closing assertions read every item back through
//! DynamoDB's own `GetItem` with `ConsistentRead` — so a refusal that changed the item anyway
//! fails there.
//!
//! The suite RUNS a handler, so it takes this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::dynamodb_stream_event_source_delivery::{dynamodb, given_table, KEY};
use crate::event_source_mappings::{await_function_active, call};
use crate::invoke_request_id::one_invocation_stream_at_a_time;
// The one .zip writer this crate's suites package a handler with, exported by the suite that
// first needed it rather than written again here.
use crate::node_invoke_run::package;

/// Where `CreateFunction` is bound, and the prefix every function request below is built on.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The function this suite creates, and a well-formed execution role ARN for it.
const FUNCTION: &str = "ships-its-own-sdk";
/// See [`FUNCTION`].
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The table every write below addresses, and the attribute the items carry beside their key.
const TABLE: &str = "shipped-sdk-ledger";
/// See [`TABLE`].
const VALUE_ATTRIBUTE: &str = "v";

/// The directory the deployment package is mounted at, which is what a module the package
/// ships itself reports as its file.
const TASK_ROOT: &str = "/var/task";

/// What every module of the shipped installation binds, so a run reports WHICH copy's code
/// answered rather than only which path it was resolved from.
const MARKER: &str = "the deployment package's own";

/// The code, status and message DynamoDB refuses a write whose own condition the stored item
/// does not satisfy with: `ConditionalCheckFailedException`, errorKind client, httpError 400
/// defaulted (`smithy_query(query="operation", operation="PutItem")`), and the sentence the
/// service states for that class.
const CONDITIONAL_CHECK_FAILED: &str = "ConditionalCheckFailedException";
/// See [`CONDITIONAL_CHECK_FAILED`].
const CONDITION_FAILED_STATUS: u64 = 400;
/// See [`CONDITIONAL_CHECK_FAILED`].
const CONDITION_FAILED_MESSAGE: &str = "The conditional request failed";

/// How many filler files the shipped installation carries beside its modules, and how large
/// each is: the data files such a distribution ships, which is what makes a vendored SDK
/// package a multi-megabyte one of MANY entries — more of them than one read of the archive
/// may examine out of a third of the mount-reading cap, which is what a package whose files
/// the reads of its own mount crowd out of the environment would lose.
const FILLER_FILES: usize = 2_100;
/// See [`FILLER_FILES`].
const FILLER_BYTES: usize = 2 * 1024;

/// The handler the package carries: it imports the SDK its own package ships, builds a client
/// at module scope the way a function that pins its SDK does, and reports where each module of
/// that installation came from beside the outcome of every write the event asks for.
const HANDLER_SOURCE: &str = r#"
import os

import boto3
import boto3.session
import botocore
import dateutil
import jmespath
import s3transfer
import six
import urllib3
from botocore.exceptions import ClientError

CLIENT = boto3.client("dynamodb", region_name=os.environ["AWS_REGION"])

# The distributions the package ships, under the names a handler imports them by.
SHIPPED = {
    "boto3": boto3,
    "boto3.session": boto3.session,
    "botocore": botocore,
    "s3transfer": s3transfer,
    "jmespath": jmespath,
    "dateutil": dateutil,
    "urllib3": urllib3,
    "six": six,
}


def _written(step):
    """One conditional write, reporting what the SERVICE answered for it."""
    request = {
        "TableName": step["table"],
        "Item": {"pk": {"S": step["pk"]}, "v": {"S": step["value"]}},
        "ConditionExpression": step["condition"],
    }
    if step.get("values"):
        request["ExpressionAttributeValues"] = step["values"]
    try:
        answered = CLIENT.put_item(**request)
    except ClientError as refused:
        return {
            "code": refused.response["Error"]["Code"],
            "message": refused.response["Error"]["Message"],
            "status": refused.response["ResponseMetadata"]["HTTPStatusCode"],
        }
    return {
        "code": None,
        "message": None,
        "status": answered["ResponseMetadata"]["HTTPStatusCode"],
    }


def _held(path):
    """The size of one file the package ships beside its modules, read as a file."""
    with open(path, "r") as held:
        return len(held.read())


def handler(event, context):
    return {
        "botocore_file": botocore.__file__,
        "data_bytes": _held(event["data_file"]),
        "files": {
            name: getattr(module, "__file__", None) for name, module in SHIPPED.items()
        },
        "markers": {
            name: getattr(module, "MARKER", None) for name, module in SHIPPED.items()
        },
        "steps": [_written(step) for step in event["steps"]],
    }
"#;

/// `botocore`: the lower half of the installation the package ships.
const BOTOCORE_SOURCE: &str = r#"
MARKER = "the deployment package's own"
"#;

/// `botocore.exceptions`: the error class the shipped client raises a refusal as.
const BOTOCORE_EXCEPTIONS_SOURCE: &str = r#"
MARKER = "the deployment package's own"


class BotoCoreError(Exception):
    """The base of the errors this copy raises for itself."""


class ClientError(Exception):
    """A refusal the called service answered, carrying the service's own document."""

    def __init__(self, error_response, operation_name):
        self.response = error_response
        self.operation_name = operation_name
        Exception.__init__(
            self,
            "An error occurred (%s) when calling the %s operation: %s"
            % (
                error_response["Error"]["Code"],
                operation_name,
                error_response["Error"]["Message"],
            ),
        )
"#;

/// `botocore.auth`: the signature this copy computes over the request it is about to send,
/// out of the credential the invocation was given.
const BOTOCORE_AUTH_SOURCE: &str = r#"
import datetime
import hashlib
import hmac

MARKER = "the deployment package's own"

ALGORITHM = "AWS4-HMAC-SHA256"


def _derived(secret, stamp, region, service):
    key = ("AWS4" + secret).encode("utf-8")
    for part in (stamp, region, service, "aws4_request"):
        key = hmac.new(key, part.encode("utf-8"), hashlib.sha256).digest()
    return key


class SigV4Auth:
    """Signature version 4, computed over the canonical form of the request."""

    def __init__(self, credentials, service_name, region_name):
        self.credentials = credentials
        self.service_name = service_name
        self.region_name = region_name

    def add_auth(self, method, path, headers, body):
        now = datetime.datetime.now(datetime.timezone.utc)
        amz_date = now.strftime("%Y%m%dT%H%M%SZ")
        stamp = amz_date[:8]
        digest = hashlib.sha256(body).hexdigest()
        headers["X-Amz-Date"] = amz_date
        headers["X-Amz-Content-Sha256"] = digest
        if self.credentials.token:
            headers["X-Amz-Security-Token"] = self.credentials.token
        lowered = {name.lower(): str(value).strip() for name, value in headers.items()}
        signed = sorted(lowered)
        canonical = "\n".join(
            [
                method,
                path,
                "",
                "".join("%s:%s\n" % (name, lowered[name]) for name in signed),
                ";".join(signed),
                digest,
            ]
        )
        scope = "%s/%s/%s/aws4_request" % (stamp, self.region_name, self.service_name)
        to_sign = "\n".join(
            [
                ALGORITHM,
                amz_date,
                scope,
                hashlib.sha256(canonical.encode("utf-8")).hexdigest(),
            ]
        )
        signature = hmac.new(
            _derived(self.credentials.secret_key, stamp, self.region_name, self.service_name),
            to_sign.encode("utf-8"),
            hashlib.sha256,
        ).hexdigest()
        headers["Authorization"] = "%s Credential=%s/%s, SignedHeaders=%s, Signature=%s" % (
            ALGORITHM,
            self.credentials.access_key,
            scope,
            ";".join(signed),
            signature,
        )
        return headers
"#;

/// `botocore.client`: the client itself — endpoint resolution, the request it writes on its
/// own HTTP stack, and the answer it reads back.
const BOTOCORE_CLIENT_SOURCE: &str = r##"
import http.client
import json
import os
import ssl

from botocore.auth import SigV4Auth
from botocore.exceptions import ClientError

MARKER = "the deployment package's own"

# A JSON 1.0 protocol addresses an operation by a target header built from the service's own
# target prefix, which for the item store is its API version.
TARGET_PREFIXES = {"dynamodb": "DynamoDB_20120810"}

CONTENT_TYPE = "application/x-amz-json-1.0"

# How long one call waits for its answer.
CALL_TIMEOUT = 30


class Credentials:
    """The credential the execution environment publishes to the code running in it."""

    def __init__(self):
        self.access_key = os.environ.get("AWS_ACCESS_KEY_ID", "")
        self.secret_key = os.environ.get("AWS_SECRET_ACCESS_KEY", "")
        self.token = os.environ.get("AWS_SESSION_TOKEN", "")


class Client:
    def __init__(self, service_name, region_name):
        if service_name not in TARGET_PREFIXES:
            raise ValueError("this copy ships no client for %r" % (service_name,))
        self.meta = {"service_name": service_name, "region_name": region_name}
        self._service_name = service_name
        self._region_name = region_name
        # Default endpoint resolution: the service's own regional endpoint host.
        self._host = "%s.%s.amazonaws.com" % (service_name, region_name)
        self._signer = SigV4Auth(Credentials(), service_name, region_name)

    def put_item(self, **request):
        return self._call("PutItem", request)

    def get_item(self, **request):
        return self._call("GetItem", request)

    def _call(self, operation, request):
        body = json.dumps(request).encode("utf-8")
        headers = {
            "Host": self._host,
            "Content-Type": CONTENT_TYPE,
            "X-Amz-Target": "%s.%s" % (TARGET_PREFIXES[self._service_name], operation),
        }
        self._signer.add_auth("POST", "/", headers, body)
        connection = http.client.HTTPSConnection(
            self._host,
            443,
            timeout=CALL_TIMEOUT,
            context=ssl.create_default_context(),
        )
        try:
            connection.request("POST", "/", body=body, headers=headers)
            answer = connection.getresponse()
            status = answer.status
            read = answer.read()
        finally:
            connection.close()
        document = json.loads(read.decode("utf-8")) if read else {}
        if status >= 400:
            stated = document.get("__type") or ""
            raise ClientError(
                {
                    "Error": {
                        "Code": stated.rsplit("#", 1)[-1],
                        "Message": document.get("message")
                        or document.get("Message")
                        or "",
                    },
                    "ResponseMetadata": {"HTTPStatusCode": status},
                },
                operation,
            )
        document["ResponseMetadata"] = {"HTTPStatusCode": status}
        return document
"##;

/// `boto3`: the upper half of the installation the package ships.
const BOTO3_SOURCE: &str = r#"
from boto3.session import Session

MARKER = "the deployment package's own"

DEFAULT_SESSION = Session()


def client(*args, **kwargs):
    return DEFAULT_SESSION.client(*args, **kwargs)
"#;

/// `boto3.session`: the session a client is built from.
const BOTO3_SESSION_SOURCE: &str = r#"
import os

from botocore.client import Client

MARKER = "the deployment package's own"


class Session:
    def __init__(self, region_name=None):
        self.region_name = region_name or os.environ.get("AWS_REGION") or ""

    def client(self, service_name, region_name=None):
        return Client(service_name, region_name or self.region_name)
"#;

/// The other distributions the installation requires, which such a package vendors beside the
/// SDK's own two packages: each is importable and says whose copy it is.
const SIBLING_SOURCE: &str = r#"
MARKER = "the deployment package's own"
"#;

/// The modules of the shipped installation, under the paths the package stores them at.
const SHIPPED_MODULES: &[(&str, &str)] = &[
    ("index.py", HANDLER_SOURCE),
    ("botocore/__init__.py", BOTOCORE_SOURCE),
    ("botocore/exceptions.py", BOTOCORE_EXCEPTIONS_SOURCE),
    ("botocore/auth.py", BOTOCORE_AUTH_SOURCE),
    ("botocore/client.py", BOTOCORE_CLIENT_SOURCE),
    ("boto3/__init__.py", BOTO3_SOURCE),
    ("boto3/session.py", BOTO3_SESSION_SOURCE),
    ("s3transfer/__init__.py", SIBLING_SOURCE),
    ("jmespath/__init__.py", SIBLING_SOURCE),
    ("dateutil/__init__.py", SIBLING_SOURCE),
    ("urllib3/__init__.py", SIBLING_SOURCE),
    ("six.py", SIBLING_SOURCE),
];

/// One module of the shipped installation the handler reports on: the name it imports it by,
/// and the path under the task root it has to have been resolved from.
struct Shipped {
    case: &'static str,
    name: &'static str,
    file: &'static str,
}

/// The modules, spanning the forms a distribution is shipped in: a package, a submodule of
/// one, and a single-module distribution.
const SHIPPED: &[Shipped] = &[
    Shipped {
        case: "the SDK's upper half, as a package",
        name: "boto3",
        file: "boto3/__init__.py",
    },
    Shipped {
        case: "a submodule of that package",
        name: "boto3.session",
        file: "boto3/session.py",
    },
    Shipped {
        case: "the SDK's lower half, as a package",
        name: "botocore",
        file: "botocore/__init__.py",
    },
    Shipped {
        case: "the managed transfer library beside it",
        name: "s3transfer",
        file: "s3transfer/__init__.py",
    },
    Shipped {
        case: "the query language beside it",
        name: "jmespath",
        file: "jmespath/__init__.py",
    },
    Shipped {
        case: "the date and time library beside it",
        name: "dateutil",
        file: "dateutil/__init__.py",
    },
    Shipped {
        case: "the HTTP client beside it",
        name: "urllib3",
        file: "urllib3/__init__.py",
    },
    Shipped {
        case: "a single-module distribution beside it",
        name: "six",
        file: "six.py",
    },
];

/// One conditional write the shipped SDK makes: which invocation makes it, the key it
/// addresses, the value it writes, the condition it carries, and whether the stored item
/// satisfies that condition.
struct Write {
    case: &'static str,
    invocation: usize,
    key: &'static str,
    value: &'static str,
    condition: &'static str,
    /// The expression attribute values the condition reads, for a condition that compares one.
    values: Option<fn() -> Value>,
    refused: bool,
}

/// The writes, spanning what the rule generalises over: the key addressed, the form of the
/// condition, and whether the stored item satisfies it.
const WRITES: &[Write] = &[
    Write {
        case: "a first write of a key nothing holds",
        invocation: 1,
        key: "ledger-1",
        value: "first",
        condition: "attribute_not_exists(pk)",
        values: None,
        refused: false,
    },
    Write {
        case: "a first write of a second key",
        invocation: 1,
        key: "ledger-2",
        value: "first",
        condition: "attribute_not_exists(pk)",
        values: None,
        refused: false,
    },
    Write {
        case: "the same key again, under the same existence condition",
        invocation: 2,
        key: "ledger-1",
        value: "second",
        condition: "attribute_not_exists(pk)",
        values: None,
        refused: true,
    },
    Write {
        case: "a comparison the stored attribute does not satisfy",
        invocation: 2,
        key: "ledger-2",
        value: "second",
        condition: "v = :expected",
        values: Some(|| json!({ ":expected": { "S": "other" } })),
        refused: true,
    },
    Write {
        case: "a third key nothing holds, written after both refusals",
        invocation: 2,
        key: "ledger-3",
        value: "first",
        condition: "attribute_not_exists(pk)",
        values: None,
        refused: false,
    },
];

/// Lambda and Amazon DynamoDB over ONE shared engine, as `core/router/src/lib.rs` mounts them:
/// the request the function's own SDK sends to the item store's endpoint comes back into THIS
/// router, so the items it wrote are the items this suite reads.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(engine),
    );
    router
}

/// One of those data files: text of [`FILLER_BYTES`] whose content differs per file, so the
/// archive really is megabytes rather than one compressible line repeated.
fn filler(index: usize) -> String {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64 ^ (index as u64).wrapping_add(1);
    let mut text = String::with_capacity(FILLER_BYTES + 32);
    text.push_str("{\"shipped\":\"");
    while text.len() < FILLER_BYTES {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        text.push_str(&format!("{state:016x}"));
    }
    text.push_str("\"}\n");
    text
}

/// The path of the data file the handler reads back: the LAST one the package ships, which is
/// the entry furthest behind its modules in the archive.
fn data_file() -> String {
    format!(
        "{TASK_ROOT}/botocore/data/shipped-{:04}/service-2.json",
        FILLER_FILES - 1
    )
}

/// The .zip the function is created with: the shipped installation's modules, and the data
/// files such a distribution carries beside them, which is what makes the package a
/// multi-megabyte one.
fn vendored_package() -> Vec<u8> {
    let mut entries: Vec<(String, String)> = SHIPPED_MODULES
        .iter()
        .map(|(path, source)| ((*path).to_string(), (*source).to_string()))
        .collect();
    for index in 0..FILLER_FILES {
        entries.push((
            format!("botocore/data/shipped-{index:04}/service-2.json"),
            filler(index),
        ));
    }
    let borrowed: Vec<(&str, &str)> = entries
        .iter()
        .map(|(path, source)| (path.as_str(), source.as_str()))
        .collect();
    package(&borrowed)
}

/// Invoke the function with the writes of `invocation`, answering the payload it returned.
async fn invoked(router: &MultiServiceRouter, invocation: usize) -> Value {
    let steps: Vec<Value> = WRITES
        .iter()
        .filter(|write| write.invocation == invocation)
        .map(|write| {
            let mut step = json!({
                "table": TABLE,
                "pk": write.key,
                "value": write.value,
                "condition": write.condition,
            });
            if let Some(values) = write.values {
                step["values"] = values();
            }
            step
        })
        .collect();
    let answered = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/invocations"),
        &json!({ "steps": steps, "data_file": data_file() }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "invocation {invocation}: expected HTTP 200 from Invoke, got {} {}",
        answered.status,
        answered.text()
    );
    assert_eq!(
        answered.header("x-amz-function-error"),
        None,
        "invocation {invocation}: the handler must run to completion, got {}",
        answered.text()
    );
    answered.json()
}

/// RULE, over the tables: every module of the installation the package ships is resolved from
/// the task root and answers with the shipped copy's own code, and the conditional writes that
/// copy makes are decided by the service — the first stored, a later one the stored item
/// refuses answered with `ConditionalCheckFailedException` and changing nothing.
#[tokio::test]
async fn a_package_that_ships_its_own_sdk_writes_through_that_copy() {
    let _stream = one_invocation_stream_at_a_time().await;
    let case = "a package that ships its own SDK";
    let router = emulator();
    given_table(&router, case, TABLE, None).await;

    let zipped = vendored_package();
    assert!(
        zipped.len() > 1_000_000,
        "case {case:?}: the package has to be a multi-megabyte one, got {} bytes",
        zipped.len()
    );
    let created = call(
        &router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.13",
            "Handler": "index.handler",
            "Timeout": 30,
            "MemorySize": 512,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(&zipped),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction to answer 201, got {} {}",
        created.status,
        created.text()
    );
    // The function settles out of `Pending` inside the helper's own bounded wait, however
    // large its package is.
    await_function_active(&router, case, FUNCTION).await;

    let first = invoked(&router, 1).await;
    // Every file the package ships is a file of the execution environment, the last entry of
    // the archive as much as the first: the handler read it back at its own path.
    assert_eq!(
        first["data_bytes"],
        json!(filler(FILLER_FILES - 1).len()),
        "case {case:?}: expected the data file the package ships to be read back whole, got \
         {first}"
    );
    // The SHIPPED copy is the one that ran: each module resolved from the task root, and each
    // answering with the code the package carries.
    assert_eq!(
        first["botocore_file"],
        json!(format!("{TASK_ROOT}/botocore/__init__.py")),
        "case {case:?}: expected the shipped SDK to be the one imported, got {first}"
    );
    for shipped in SHIPPED {
        let module = shipped.case;
        assert_eq!(
            first["files"][shipped.name],
            json!(format!("{TASK_ROOT}/{}", shipped.file)),
            "case {module:?}: expected {} to be resolved from the package, got {first}",
            shipped.name
        );
        assert_eq!(
            first["markers"][shipped.name],
            json!(MARKER),
            "case {module:?}: expected the shipped copy's own code to answer for {}, got \
             {first}",
            shipped.name
        );
    }
    let second = invoked(&router, 2).await;

    // What the SERVICE answered each write, in the order the handler made them.
    for (invocation, payload) in [(1, &first), (2, &second)] {
        let answered = payload["steps"]
            .as_array()
            .unwrap_or_else(|| panic!("invocation {invocation}: no steps in {payload}"));
        let expected: Vec<&Write> = WRITES
            .iter()
            .filter(|write| write.invocation == invocation)
            .collect();
        assert_eq!(
            answered.len(),
            expected.len(),
            "invocation {invocation}: expected {} writes to be reported, got {payload}",
            expected.len()
        );
        for (write, reported) in expected.iter().zip(answered) {
            let case = write.case;
            if write.refused {
                assert_eq!(
                    reported["code"],
                    json!(CONDITIONAL_CHECK_FAILED),
                    "case {case:?}: expected the service's conditional refusal, got {reported}"
                );
                assert_eq!(
                    reported["message"],
                    json!(CONDITION_FAILED_MESSAGE),
                    "case {case:?}: expected the refusal's own sentence, got {reported}"
                );
                assert_eq!(
                    reported["status"],
                    json!(CONDITION_FAILED_STATUS),
                    "case {case:?}: expected the modelled status of that error, got {reported}"
                );
            } else {
                assert_eq!(
                    reported["code"],
                    Value::Null,
                    "case {case:?}: expected the write to be served, got {reported}"
                );
                assert_eq!(
                    reported["status"],
                    json!(200),
                    "case {case:?}: expected the served write's own status, got {reported}"
                );
            }
        }
    }

    // And what the table HOLDS, read back where a client reads it: the value of the last write
    // the service served for that key, so a refused write that changed the item fails here.
    for write in WRITES {
        let case = write.case;
        let (status, read) = dynamodb(
            &router,
            "GetItem",
            &json!({
                "TableName": TABLE,
                "Key": { KEY: { "S": write.key } },
                "ConsistentRead": true,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetItem answered {status} {read}"
        );
        assert_eq!(
            read["Item"],
            json!({
                KEY: { "S": write.key },
                VALUE_ATTRIBUTE: { "S": "first" },
            }),
            "case {case:?}: expected the item {:?} to carry the first value written to it, got \
             {read}",
            write.key
        );
    }
}
