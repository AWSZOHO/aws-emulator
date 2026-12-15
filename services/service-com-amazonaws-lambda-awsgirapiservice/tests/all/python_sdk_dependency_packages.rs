// SPDX-License-Identifier: CC0-1.0

//! What a managed `python3.x` runtime PREINSTALLS beside the AWS SDK it ships, end to end
//! over the wire: Lambda, IAM, the token service and Amazon S3 on one engine, functions whose
//! handlers import the SDK's own dependency distributions and run a managed transfer, and the
//! objects read back where a client reads them.
//!
//! RULE: a managed Python runtime ships the AWS SDK for Python as an INSTALLATION, so every
//! distribution that installation requires — not only the SDK's two top-level packages — sits
//! on the handler's import path in the runtime's own directory, behind the deployment package
//! and behind the function's layers. A deployment package that bundles part of the SDK
//! therefore still imports: its own copy wins over the runtime's, while a dependency it did
//! not bundle resolves from the runtime behind it.
//!
//! The rows differ along what the rule generalises over: WHICH distribution of the
//! installation is imported and whether it is the package or one of its modules, whether the
//! deployment package bundles a copy of the SDK itself, WHICH managed transfer is run
//! (upload, download, copy, delete), the FORM the object is given in (a file of the
//! environment or a stream in memory), the SIZE class of the object (under the configured
//! threshold, so one request, or over it, so several parts) and whether the call is served or
//! refused. The last assertions read every object back through Amazon S3's OWN API, so a
//! transfer that answered without moving any bytes fails here.
//!
//! The suite RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]), and it reads one
//! DISTRIBUTION — and one oversized expression — per invocation, so no single run of it
//! carries the first import of the whole installation and every run stays a fraction of the
//! span the emulator allows one (`state::execution::HOST_WAIT_CEILING`), however loaded the
//! host it runs on is. A row the emulator answers with one of this host's own bounds instead
//! of a run is driven again, as many times as the emulator's own answers admit ([`Driving`]),
//! and every attempt writes under a name of its OWN ([`attempt_token`]), so what a row reads
//! back out of the store is the work of the run it read and no row is decided by how fast this
//! host happens to be running.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::given_role;
use crate::event_source_mappings::{await_function_active, call, router_on, LOOK_AGAIN};

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The bucket the managed transfers of this suite run against.
const BUCKET: &str = "runtime-sdk-dependency-transfers";

/// The directory the runtime's own modules are resolved from, which is what a module of the
/// installation reports as its file.
const RUNTIME_ROOT: &str = "/var/runtime";

/// The directory the deployment package is mounted at, which is what a module the package
/// bundles itself reports.
const TASK_ROOT: &str = "/var/task";

/// Lambda, IAM, the token service and Amazon S3 over ONE shared engine, as
/// `core/router/src/lib.rs` mounts them: a handler's own calls are dispatched back into this
/// same router, so the objects it transfers are the objects this suite reads back.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = router_on(&engine);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// One request to Amazon S3, made the way a client makes one: its protocol is `restXml`, so
/// the request is a method and a path and the answer is a document.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &[u8]) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/s3/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(body.to_vec()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// The modules of the installation a handler imports, one row each: each distribution's own
/// package, and the modules of the managed transfer library the SDK's S3 customizations
/// import by name.
///
/// Source: the imports `boto3.s3.transfer` of the published SDK makes
/// (`s3transfer.manager`, `s3transfer.futures`, `s3transfer.subscribers`,
/// `s3transfer.utils`, `s3transfer.exceptions`), beside the packages the SDK itself is.
const INSTALLED_MODULES: &[(&str, &str)] = &[
    ("boto3", "boto3/__init__.py"),
    ("botocore", "botocore/__init__.py"),
    ("urllib3", "urllib3/__init__.py"),
    ("s3transfer", "s3transfer/__init__.py"),
    ("s3transfer.manager", "s3transfer/manager.py"),
    ("s3transfer.futures", "s3transfer/futures.py"),
    ("s3transfer.subscribers", "s3transfer/subscribers.py"),
    ("s3transfer.utils", "s3transfer/utils.py"),
    ("s3transfer.exceptions", "s3transfer/exceptions.py"),
    ("s3transfer.compat", "s3transfer/compat.py"),
    ("s3transfer.constants", "s3transfer/constants.py"),
    ("jmespath", "jmespath/__init__.py"),
    ("jmespath.parser", "jmespath/parser.py"),
    ("jmespath.lexer", "jmespath/lexer.py"),
    ("jmespath.visitor", "jmespath/visitor.py"),
    ("jmespath.functions", "jmespath/functions.py"),
    ("jmespath.ast", "jmespath/ast.py"),
    ("jmespath.exceptions", "jmespath/exceptions.py"),
    ("dateutil", "dateutil/__init__.py"),
    ("dateutil.tz", "dateutil/tz/__init__.py"),
    ("dateutil.tz.tz", "dateutil/tz/tz.py"),
    ("dateutil.parser", "dateutil/parser/__init__.py"),
    ("dateutil.parser._parser", "dateutil/parser/_parser.py"),
    ("dateutil.relativedelta", "dateutil/relativedelta.py"),
    ("dateutil.utils", "dateutil/utils.py"),
];

/// The names the published SDK's own S3 customizations import out of the transfer library,
/// one row each.
///
/// Source: the `from s3transfer... import ...` lines of `boto3/s3/transfer.py`.
const IMPORTED_NAMES: &[&str] = &[
    "s3transfer.exceptions:CancelledError",
    "s3transfer.exceptions:RetriesExceededError",
    "s3transfer.exceptions:S3UploadFailedError",
    "s3transfer.futures:NonThreadedExecutor",
    "s3transfer.manager:TransferConfig",
    "s3transfer.manager:TransferManager",
    "s3transfer.subscribers:BaseSubscriber",
    "s3transfer.utils:OSUtils",
    // The names the SDK's own paginators, waiters and resource references reach the query
    // language through.
    //
    // Source: the `jmespath.compile`, `jmespath.search` and `jmespath.exceptions` uses of
    // `botocore/paginate.py`, `botocore/waiter.py` and `boto3/resources/response.py`.
    "jmespath:compile",
    "jmespath:search",
    "jmespath:Options",
    "jmespath.exceptions:JMESPathError",
    "jmespath.exceptions:JMESPathTypeError",
    "jmespath.exceptions:UnknownFunctionError",
    "jmespath.exceptions:EmptyExpressionError",
    "jmespath.functions:Functions",
    "jmespath.functions:signature",
    // The names every timestamp of the wire is read and carried with.
    //
    // Source: the `from dateutil.parser import parse` and `from dateutil.tz import tzlocal,
    // tzutc` lines of `botocore/utils.py`.
    "dateutil.parser:parse",
    "dateutil.parser:isoparse",
    "dateutil.parser:ParserError",
    "dateutil.tz:tzutc",
    "dateutil.tz:tzlocal",
    "dateutil.tz:tzoffset",
    "dateutil.tz:gettz",
    "dateutil.relativedelta:relativedelta",
];

/// One row per FORM a timestamp of the wire is written in, and the datetime it states.
///
/// Source: the ISO 8601 forms AWS's protocols carry a timestamp in, the HTTP date of RFC 9110
/// and the two older forms it names (the RFC 850 date and the ASCII `asctime` one), the
/// date-only form, and a text that is no timestamp at all.
const TIMESTAMPS: &[(&str, &str)] = &[
    ("2024-01-02T03:04:05Z", "2024-01-02T03:04:05+00:00"),
    (
        "2024-01-02T03:04:05.123456+02:00",
        "2024-01-02T03:04:05.123456+02:00",
    ),
    ("2024-01-02T03:04:05-05:00", "2024-01-02T03:04:05-05:00"),
    ("2024-01-02T03:04:05", "2024-01-02T03:04:05"),
    (
        "Tue, 02 Jan 2024 03:04:05 GMT",
        "2024-01-02T03:04:05+00:00",
    ),
    (
        "Tuesday, 02-Jan-24 03:04:05 GMT",
        "2024-01-02T03:04:05+00:00",
    ),
    ("Tue Jan 02 03:04:05 2024", "2024-01-02T03:04:05"),
    ("2024-01-02", "2024-01-02T00:00:00"),
    ("20240102T030405Z", "2024-01-02T03:04:05+00:00"),
];

/// The document the query rows below are read against: a paginated answer of the shape the
/// SDK's own pagination and waiter data is written for.
fn queried_document() -> Value {
    json!({
        "Contents": [
            { "Key": "a.txt", "Size": 3, "Owner": { "ID": "one" } },
            { "Key": "b/c.txt", "Size": 10, "Owner": { "ID": "two" } },
            { "Key": "d.txt", "Size": 7, "Owner": { "ID": "one" } },
        ],
        "Reservations": [
            { "Instances": [
                { "InstanceId": "i-1", "State": { "Name": "running" } },
                { "InstanceId": "i-2", "State": { "Name": "stopped" } },
            ] },
            { "Instances": [{ "InstanceId": "i-3", "State": { "Name": "running" } }] },
        ],
        "NextToken": "second-page",
        "IsTruncated": true,
        "KeyCount": 3,
        "weird key": "quoted",
        "Empty": [],
    })
}

/// One row per construct of the query language, read against [`queried_document`].
///
/// Source: the JMESPath specification's own constructs — identifiers (quoted and unquoted),
/// sub-expressions, indices and slices, the projections and the flatten, filters,
/// multi-selects, pipes, the boolean and comparison operators, literals and raw strings, and
/// the functions it defines — beside the expression forms the SDK's own pagination and waiter
/// data is written in (`Contents[].Key`, `Reservations[].Instances[].InstanceId`,
/// `length(Contents[])`).
fn queries() -> Vec<(&'static str, Value)> {
    vec![
        ("NextToken", json!("second-page")),
        ("Contents[0].Key", json!("a.txt")),
        ("Contents[-1].Key", json!("d.txt")),
        ("Contents[].Key", json!(["a.txt", "b/c.txt", "d.txt"])),
        ("Contents[*].Key", json!(["a.txt", "b/c.txt", "d.txt"])),
        ("Contents[1:].Key", json!(["b/c.txt", "d.txt"])),
        ("Contents[0].Owner.ID", json!("one")),
        (
            "Reservations[].Instances[].InstanceId",
            json!(["i-1", "i-2", "i-3"]),
        ),
        ("Contents[?Size > `5`].Key", json!(["b/c.txt", "d.txt"])),
        ("Contents[?Owner.ID=='one'].Key", json!(["a.txt", "d.txt"])),
        ("length(Contents[])", json!(3)),
        ("max_by(Contents, &Size).Key", json!("b/c.txt")),
        ("min_by(Contents, &Size).Key", json!("a.txt")),
        (
            "sort_by(Contents, &Size)[].Key",
            json!(["a.txt", "d.txt", "b/c.txt"]),
        ),
        ("sort(keys(Contents[0]))", json!(["Key", "Owner", "Size"])),
        ("join(', ', Contents[].Key)", json!("a.txt, b/c.txt, d.txt")),
        ("map(&Key, Contents)", json!(["a.txt", "b/c.txt", "d.txt"])),
        ("Contents[].Size | sum(@)", json!(20)),
        ("Contents[].Owner.ID | sort(@)", json!(["one", "one", "two"])),
        ("reverse(Contents[].Key)", json!(["d.txt", "b/c.txt", "a.txt"])),
        ("contains(Contents[].Key, 'd.txt')", json!(true)),
        (
            "Contents[0].{name: Key, bytes: Size}",
            json!({ "name": "a.txt", "bytes": 3 }),
        ),
        ("[NextToken, KeyCount]", json!(["second-page", 3])),
        ("\"weird key\"", json!("quoted")),
        ("'a raw string'", json!("a raw string")),
        ("`{\"literal\": true}`.literal", json!(true)),
        ("NotThere", Value::Null),
        ("NotThere.deeper", Value::Null),
        ("Empty[0]", Value::Null),
        ("not_null(NotThere, NextToken)", json!("second-page")),
        ("IsTruncated && NextToken", json!("second-page")),
        ("NotThere || NextToken", json!("second-page")),
        ("!IsTruncated", json!(false)),
        ("KeyCount == `3`", json!(true)),
        ("KeyCount != `3`", json!(false)),
        ("KeyCount > `10`", json!(false)),
        ("KeyCount >= `3`", json!(true)),
        ("to_string(KeyCount)", json!("3")),
        ("to_number('42')", json!(42)),
        ("type(Contents)", json!("array")),
        ("abs(`-7`)", json!(7)),
        ("avg(Contents[].Size)", json!(6.666666666666667)),
        ("ceil(`1.2`)", json!(2)),
        ("starts_with(Contents[0].Key, 'a')", json!(true)),
        ("merge(Contents[0], {Size: `1`}).Size", json!(1)),
    ]
}

/// One row per expression the language REFUSES, named by the error it raises: an expression
/// that ends mid-way, a function nothing defines, and a function given a type it does not
/// take.
const REFUSED_QUERIES: &[(&str, &str)] = &[
    ("Contents[", "IncompleteExpressionError"),
    ("no_such_function(@)", "UnknownFunctionError"),
    ("length(KeyCount)", "JMESPathTypeError"),
    ("abs('text')", "JMESPathTypeError"),
    ("length(Contents, Contents)", "ArityError"),
    ("Contents..Key", "ParseError"),
    // An expression that ends in the middle of a quoted name, and one that states nothing at
    // all: malformed and truncated input is refused by the library's own error rather than
    // read as something else.
    ("\"unterminated", "LexerError"),
    ("", "EmptyExpressionError"),
];

/// The expressions the bounds rows drive: input far larger and far deeper than any the SDK's
/// own data carries, which an expression reader has to answer for without ending the run.
fn bounded_queries() -> Vec<(&'static str, String, usize)> {
    vec![
        // Deeply nested: the depth a parse recurses on is the caller's own, so what bounds it
        // is the interpreter's own recursion limit inside the bounded run — reported as an
        // error, never as a stopped run.
        (
            "deeply nested parentheses",
            format!("{}NextToken{}", "(".repeat(400), ")".repeat(400)),
            1,
        ),
        // Oversized: a multi-select of many expressions, which is read in full.
        (
            "a very long multi-select",
            format!("[{}NextToken]", "NextToken,".repeat(500)),
            501,
        ),
        // Deeply nested and oversized at once, in the projections the SDK's own data uses.
        (
            "a long chain of sub-expressions",
            format!("Contents{}", ".Key".repeat(500)),
            0,
        ),
    ]
}

/// The handler the runtime's own installation is read and driven through.
const HANDLER_SOURCE: &str = r#"
import importlib
import io
import json

import boto3
import botocore.exceptions
from s3transfer.manager import TransferConfig, TransferManager
from s3transfer.subscribers import BaseSubscriber


class _Recorder(BaseSubscriber):
    """What a transfer told its subscriber, in the order it was told."""

    def __init__(self):
        self.events = []

    def on_queued(self, future, **kwargs):
        self.events.append("queued")

    def on_progress(self, future, bytes_transferred, **kwargs):
        self.events.append("progress:%d" % bytes_transferred)

    def on_done(self, future, **kwargs):
        self.events.append("done")


def _where(event):
    """The FILE each module of the installation reports, or the error importing it raised."""
    read = {}
    for name in event["modules"]:
        try:
            read[name] = getattr(importlib.import_module(name), "__file__", None)
        except BaseException as error:
            read[name] = "%s: %s" % (type(error).__name__, error)
    return read


def _names(event):
    """Whether each name the SDK's own S3 customizations import is there."""
    read = {}
    for asked in event["names"]:
        module, _, member = asked.partition(":")
        try:
            read[asked] = hasattr(importlib.import_module(module), member)
        except BaseException as error:
            read[asked] = "%s: %s" % (type(error).__name__, error)
    return read


def _transfers(event):
    """Every managed transfer, run against the bucket the event names.

    Every key is named for the ATTEMPT this run is (`run`), so what this run leaves in the
    bucket is this run's own and the caller reads back the objects the answer it read moved.
    """
    bucket = event["bucket"]
    content = event["content"]
    run = event["run"]
    client = boto3.client("s3")
    steps = {"run": run}
    with TransferManager(client) as manager:
        # An upload whose source is a FILE of this environment, with a subscriber watching.
        path = "/tmp/payload.txt"
        with open(path, "w") as writing:
            writing.write(content)
        recorder = _Recorder()
        future = manager.upload(
            path,
            bucket,
            "from-file-%s.txt" % run,
            {"ContentType": "text/plain"},
            [recorder],
        )
        future.result()
        steps["upload_file"] = {
            "done": future.done(),
            "size": future.meta.size,
            "events": recorder.events,
            "transfer_id": future.meta.transfer_id,
        }

        # A download whose destination is a FILE of this environment.
        read_back = "/tmp/read-back.txt"
        manager.download(bucket, "from-file-%s.txt" % run, read_back).result()
        with open(read_back) as reading:
            steps["download_file"] = reading.read()

        # An upload whose source is a STREAM in memory, and a download into one.
        manager.upload(
            io.BytesIO(content.encode("utf-8")), bucket, "from-stream-%s.txt" % run
        ).result()
        held = io.BytesIO()
        downloaded = manager.download(bucket, "from-stream-%s.txt" % run, held)
        downloaded.result()
        steps["download_stream"] = {
            "body": held.getvalue().decode("utf-8"),
            "size": downloaded.meta.size,
        }

        # A copy, which the service makes for itself.
        manager.copy(
            {"Bucket": bucket, "Key": "from-file-%s.txt" % run},
            bucket,
            "copied-%s.txt" % run,
        ).result()

        # A delete.
        manager.delete(bucket, "from-stream-%s.txt" % run).result()

        # A member no managed transfer carries is refused before any call is made.
        try:
            manager.upload(path, bucket, "never-%s.txt" % run, {"Nonsense": "1"})
            steps["unknown_member"] = "accepted"
        except ValueError as error:
            steps["unknown_member"] = str(error)

        # A read of an object that is not there is the SERVICE's own refusal, raised by the
        # future rather than reported as a transfer that moved bytes.
        missing = manager.download(bucket, "not-there-%s.txt" % run, io.BytesIO())
        try:
            missing.result()
            steps["missing"] = "served"
        except botocore.exceptions.ClientError as error:
            steps["missing"] = error.response["Error"]["Code"]
    return steps


def _queries(event):
    """What each expression of the event reaches in the document it names."""
    import jmespath

    data = event["data"]
    read = {}
    for expression in event["expressions"]:
        try:
            read[expression] = jmespath.search(expression, data)
        except BaseException as error:
            read[expression] = "%s: %s" % (type(error).__name__, error)
    return read


def _compiled(event):
    """An expression PARSED once and searched more than once, as the SDK holds one."""
    import jmespath

    parsed = jmespath.compile(event["expression"])
    return {
        "expression": parsed.expression,
        "first": parsed.search(event["data"]),
        "second": parsed.search(event["data"]),
        "other": parsed.search(event["other"]),
    }


def _bounds(event):
    """What an expression far larger or deeper than any of the SDK's own comes to.

    Each is answered or raises; what must not happen is the run ending, which is why the
    outcome is reported either way.
    """
    import jmespath

    data = event["data"]
    read = {}
    for name in event["expressions"]:
        expression = event["expressions"][name]
        try:
            answered = jmespath.search(expression, data)
            read[name] = {"length": 1 if isinstance(answered, str) else len(answered or [])}
        except BaseException as error:
            read[name] = {"error": type(error).__name__}
    return read


def _timestamps(event):
    """The datetime each text states, and what the zones and the deltas beside it answer."""
    import datetime

    from dateutil import tz
    from dateutil.parser import isoparse, parse
    from dateutil.relativedelta import relativedelta

    read = {}
    for text in event["texts"]:
        try:
            read[text] = parse(text).isoformat()
        except BaseException as error:
            read[text] = "%s: %s" % (type(error).__name__, error)
    read["isoparse"] = isoparse("2024-01-02T03:04:05.123456Z").isoformat()
    read["utc_offset"] = tz.tzutc().utcoffset(None).total_seconds()
    read["utc_is_the_standard_utc"] = tz.tzutc() == datetime.timezone.utc
    read["in_an_offset_zone"] = datetime.datetime(
        2024, 1, 2, 3, 4, 5, tzinfo=tz.tzoffset("X", -3600)
    ).isoformat()
    read["named_zone_offset"] = str(
        datetime.datetime(2024, 1, 2, tzinfo=tz.gettz("UTC")).utcoffset()
    )
    read["unknown_zone"] = tz.gettz("Nowhere/Nothing") is None
    read["local_zone_is_a_zone"] = isinstance(tz.tzlocal(), datetime.tzinfo)
    read["a_month_on"] = (datetime.date(2024, 1, 31) + relativedelta(months=1)).isoformat()
    read["a_year_back"] = (datetime.date(2024, 2, 29) - relativedelta(years=1)).isoformat()
    return read


def _parts(event):
    """An upload of an object OVER the configured threshold, which is sent as parts.

    The key is named for the ATTEMPT this run is (`run`), so the upload this run starts — and
    whatever is left of it — is this run's own.
    """
    bucket = event["bucket"]
    run = event["run"]
    client = boto3.client("s3")
    piece = event["piece"]
    body = ("a" * piece + "b" * piece + "c").encode("utf-8")
    config = TransferConfig(multipart_threshold=piece, multipart_chunksize=piece)
    recorder = _Recorder()
    with TransferManager(client, config) as manager:
        future = manager.upload(
            io.BytesIO(body), bucket, "in-parts-%s.txt" % run, None, [recorder]
        )
        read = {"size": future.meta.size, "events": recorder.events, "run": run}
        try:
            future.result()
            read["result"] = "completed"
        except botocore.exceptions.ClientError as error:
            read["result"] = error.response["Error"]["Code"]
    return read


_CASES = {
    "where": _where,
    "names": _names,
    "transfers": _transfers,
    "parts": _parts,
    "queries": _queries,
    "compiled": _compiled,
    "bounds": _bounds,
    "timestamps": _timestamps,
}


def lambda_handler(event, context):
    return _CASES[event["case"]](event)
"#;

/// The handler of the function whose deployment package BUNDLES the SDK itself: it imports the
/// package's own copy and reports where each module came from.
const BUNDLED_HANDLER_SOURCE: &str = r#"
import boto3
import botocore
import jmespath
import s3transfer


def lambda_handler(event, context):
    return {
        "boto3": boto3.__file__,
        "boto3_marker": getattr(boto3, "MARKER", None),
        "botocore": botocore.__file__,
        "s3transfer": s3transfer.__file__,
        "jmespath": jmespath.__file__,
        "manager": boto3.MANAGER,
        "queried": boto3.QUERIED,
    }
"#;

/// The copy of the SDK's upper half such a package bundles: it imports the dependencies it did
/// NOT bundle by name and USES them, exactly as the published SDK's own S3 customizations and
/// its data-driven interfaces do.
const BUNDLED_BOTO3_SOURCE: &str = r#"
import jmespath
from s3transfer.manager import TransferManager

import botocore

MARKER = "the deployment package"
MANAGER = TransferManager.__name__
QUERIED = jmespath.search("Contents[].Key", {"Contents": [{"Key": "bundled.txt"}]})
"#;

/// The copy of the SDK's lower half beside it.
const BUNDLED_BOTOCORE_SOURCE: &str = "MARKER = \"the deployment package\"\n";

/// The policy a role that may read and write the bucket carries.
fn object_access() -> Value {
    json!([{ "Effect": "Allow", "Action": "s3:*", "Resource": "*" }])
}

/// Create the function `name`, running as `role_arn`, out of the entries `entries` holds.
async fn given_function(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    entries: &[(&str, &str)],
) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": role_arn,
            "Runtime": "python3.12",
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 60,
            "MemorySize": 512,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(crate::node_invoke_run::package(entries)),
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
    await_function_active(router, case, name).await;
}

/// How many answers reporting one of this emulator's own HOST bounds
/// ([`crate::invoke_request_id::is_host_bound`]) ONE row is driven through before the driving
/// itself is a failure.
///
/// Those bounds belong to no suite: the run slots an invocation waits for, the packages this
/// process holds inflated at once and the host time one run may take are shared by every suite
/// of this binary, so a run of a row's own work that was given up for the CPU says nothing
/// about the rule and is made again rather than read. What ends the driving is the CONDITION —
/// an answer that is a run of the handler — and what bounds it is the number of answers the
/// EMULATOR gave of its own bounds instead, which is a reading of what the emulator decided.
///
/// No span of THIS HOST's own clock bounds it, because the host time the emulator may spend
/// over one answer it decides inside its own bounds is the sum of every one of those bounds —
/// the wait for a package permit, the wait for run memory, the span an execution environment
/// may be stood up in, the span an initialization is allowed and the host time the run itself
/// may take — and how much of that a loaded host really spends says nothing about the rule
/// either. A row judged against such a span fails for the load beside it while the rule still
/// holds, which is the one thing the driving must not do.
///
/// It is stated above the answers a row is given in practice — the sibling suites of this
/// target admit a handful (`python_package_resources::HOST_BOUND_ATTEMPTS`), and the rows here
/// run far heavier handlers, so more of them are really stopped for the CPU — and low enough
/// that a row this emulator never serves at all comes to THIS assertion, which names what the
/// emulator answered, rather than to a wait nothing explains.
const HOST_BOUND_ANSWERS: usize = 16;

/// The driving of ONE row's invocation: the answers the emulator gave of its own host bounds,
/// counted ([`HOST_BOUND_ANSWERS`]).
#[derive(Debug)]
struct Driving {
    /// How many of this row's attempts the emulator answered with one of its own host bounds
    /// instead of a run of the handler.
    host_bound: usize,
}

impl Driving {
    /// Open the driving: no answer of a host bound given yet.
    fn opened() -> Self {
        Self { host_bound: 0 }
    }

    /// Record that the emulator answered the attempt being driven with one of its own HOST
    /// bounds rather than with a run of the handler, and answer whether the row may be driven
    /// again.
    ///
    /// Such an answer is the emulator deciding that attempt inside its own bounds and saying
    /// so, which is it working on the row rather than going quiet about it — so the row is
    /// driven again, as many times as [`HOST_BOUND_ANSWERS`] admits, whatever host time those
    /// answers cost ([`a_row_is_driven_by_the_emulators_answers_and_never_by_this_hosts_clock`]).
    fn host_bound(&mut self) -> bool {
        self.host_bound += 1;
        self.host_bound < HOST_BOUND_ANSWERS
    }

    /// How many answers of a host bound this row has been given.
    fn answers(&self) -> usize {
        self.host_bound
    }
}

/// The member every event carries the name of the ATTEMPT it is being driven as in, and every
/// answer that WROTE anything reports back ([`attempt_token`]).
///
/// The handler reads and reports that same member by this name (`event["run"]` in
/// [`HANDLER_SOURCE`]), so a rename belongs in both.
const ATTEMPT_MEMBER: &str = "run";

/// A name for ONE driven attempt, different from the name of every other attempt this test
/// binary drives.
///
/// What a handler writes it writes under the attempt's own name, so the state one attempt left
/// in the store is never the state another attempt's answer is read against: an attempt this
/// emulator stopped part-way wrote under a name nothing reads, and the attempt that answered
/// wrote under the name its answer carries.
fn attempt_token() -> String {
    static DRIVEN: AtomicU64 = AtomicU64::new(0);
    format!("a{}", DRIVEN.fetch_add(1, Ordering::Relaxed))
}

/// The attempt that produced `read`, which is the name every key that answer's run wrote
/// carries.
fn answering_attempt(case: &str, read: &Value) -> String {
    let Some(named) = read[ATTEMPT_MEMBER].as_str() else {
        panic!(
            "case {case:?}: expected the answer to name the attempt that produced it in \
             {ATTEMPT_MEMBER:?}, got {read}"
        );
    };
    named.to_string()
}

/// Invoke `name` with `event`, and answer what the handler returned.
///
/// An answer reporting one of this host's own bounds instead of a run is driven again, looking
/// again every [`LOOK_AGAIN`] until a run answers, so a row is read from a run that really
/// happened. What the driving is bounded by is the number of such answers the EMULATOR gave
/// ([`Driving`]) and never a span of this host's own clock, so no row is failed for the host
/// time the emulator spent inside its own bounds.
///
/// Every attempt is named for ITSELF ([`attempt_token`]): a run this emulator stopped part-way
/// has already written part of its work into the store — objects it put, a multipart upload it
/// started — and nothing takes those writes back, so a row that read them beside its own would
/// be decided by whether this host was fast enough for the first attempt to finish. The name
/// travels in the event, the handler writes under it, and the answer reports it back
/// ([`answering_attempt`]), so what a row reads back is the work of the attempt it read.
async fn invoked(router: &MultiServiceRouter, case: &str, name: &str, event: &Value) -> Value {
    let mut driving = Driving::opened();
    loop {
        let mut asked = event.clone();
        asked
            .as_object_mut()
            .expect("the event every row of this suite drives is an object")
            .insert(ATTEMPT_MEMBER.to_string(), json!(attempt_token()));
        let answered = invoked_once(router, name, &asked).await;
        if !crate::invoke_request_id::is_host_bound(answered.status, &answered.text()) {
            assert_eq!(
                answered.status,
                200,
                "case {case:?}: expected HTTP 200 from Invoke, got {} {}",
                answered.status,
                answered.text()
            );
            let failure = answered.header("x-amz-function-error");
            assert_eq!(
                failure, None,
                "case {case:?}: the handler reports each outcome itself, so the invocation \
                 carries no function error, got {failure:?} with {}",
                answered.text()
            );
            return answered.json();
        }
        let drive_again = driving.host_bound();
        assert!(
            drive_again,
            "case {case:?}: every one of the {HOST_BOUND_ANSWERS} attempts this row was driven \
             was answered with one of this emulator's own host bounds rather than a run of the \
             handler, so no run of it ever happened: {}",
            answered.text()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE: a row driven against this emulator is decided by what the emulator ANSWERED and never
/// by how much of this host's own clock went by while it answered, so an answer reporting one
/// of the emulator's own host bounds drives the row again — however long the host took over it
/// — and what bounds the driving is the NUMBER of such answers ([`HOST_BOUND_ANSWERS`]), which
/// is a count of the emulator's own decisions.
///
/// The rows differ along what the rule generalises over: how many answers of a host bound come
/// before a run answers (none at all, one, several times the attempts the sibling suites admit,
/// every answer the driving admits but the last) and whether the answers stop coming at all
/// (exactly as many as the driving admits, and more of them after that). Nothing here reads a
/// clock, so every row reads the same on a loaded host as on an idle one.
#[test]
fn a_row_is_driven_by_the_emulators_answers_and_never_by_this_hosts_clock() {
    // (the case, the answers of a host bound the row is given, whether it may still be driven
    // on to the run that ends it). The second row is the guard on the constant itself: a
    // driving that admitted one answer would fail a row for the first host bound the emulator
    // reported, which is the emulator working on the row.
    let rows: &[(&str, usize, bool)] = &[
        ("a run answered the first attempt", 0, true),
        ("one answer of a host bound, then a run", 1, true),
        (
            // More answers, and far more host time, than a budget spent over the row could ever
            // admit.
            "answers of a host bound for far longer than one invocation may take",
            HOST_BOUND_ANSWERS / 2,
            true,
        ),
        (
            "every answer the driving admits but the last",
            HOST_BOUND_ANSWERS - 1,
            true,
        ),
        (
            "nothing but host bounds, as many as the driving admits",
            HOST_BOUND_ANSWERS,
            false,
        ),
        (
            "nothing but host bounds, and more of them after the driving refused",
            HOST_BOUND_ANSWERS + 7,
            false,
        ),
    ];
    for (case, host_bounds, driven_on) in rows {
        let mut driving = Driving::opened();
        let mut may_go_on = true;
        // Every answer of the row is given, the ones past the bound included: the driving holds
        // to its refusal and goes on counting what the emulator answered.
        for given in 1..=*host_bounds {
            may_go_on = driving.host_bound();
            let inside = given < HOST_BOUND_ANSWERS;
            assert_eq!(
                may_go_on, inside,
                "case {case:?}: answer {given} of a host bound must report {inside} for the row \
                 being driven on, got {may_go_on}"
            );
        }
        assert_eq!(
            may_go_on, *driven_on,
            "case {case:?}: after {host_bounds} answers of a host bound the row must report \
             {driven_on} for being driven on, got {may_go_on}"
        );
        assert_eq!(
            driving.answers(),
            *host_bounds,
            "case {case:?}: expected the driving to have counted every one of the \
             {host_bounds} answers of a host bound, got {}",
            driving.answers()
        );
    }
}

/// One `Invoke` request on the function `name` names.
async fn invoked_once(
    router: &MultiServiceRouter,
    name: &str,
    event: &Value,
) -> crate::event_source_mappings::Answer {
    call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        event,
    )
    .await
}

/// The whole rule, driven END TO END as one test: every table below is real `CreateRole`,
/// `CreateFunction`, `Invoke` and Amazon S3 requests over one router.
#[tokio::test]
async fn a_python_runtime_preinstalls_every_distribution_its_sdk_installation_needs() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let case = "the SDK installation a managed python runtime preinstalls";
    let router = emulator();
    let (created, body) = s3(&router, "PUT", &format!("/{BUCKET}"), b"").await;
    assert!(
        created == 200,
        "case {case:?}: expected CreateBucket to answer 200, got {created}: {body}"
    );
    let role = given_role(&router, case, "runtime-sdk-dependency-role", Some(object_access())).await;
    let function = "runtime-sdk-dependency-reader";
    given_function(
        &router,
        case,
        function,
        &role,
        &[("lambda_function.py", HANDLER_SOURCE)],
    )
    .await;

    every_module_of_the_installation_is_the_runtimes_own(&router, function).await;
    every_name_the_sdk_imports_is_there(&router, function).await;
    a_bundled_sdk_resolves_its_dependency_from_the_runtime(&router, case, &role).await;
    every_construct_of_the_query_language_is_evaluated(&router, function).await;
    a_parsed_expression_is_searched_more_than_once(&router, function).await;
    an_expression_larger_than_any_of_the_sdks_is_answered_or_refused(&router, function).await;
    every_form_a_timestamp_is_written_in_is_read(&router, function).await;
    every_managed_transfer_moves_the_bytes(&router, function).await;
    an_object_over_the_threshold_is_sent_as_parts(&router, function).await;
}

/// RULE: what a row reads back out of the store is the work of the ATTEMPT whose answer it
/// read — every attempt writes under a name of its own ([`attempt_token`]) and reports it back
/// ([`answering_attempt`]) — so work another attempt left behind, which is what an attempt this
/// emulator stopped part-way leaves and nothing takes back, decides no row.
///
/// The rows differ along what the rule generalises over: WHICH case wrote the work (the managed
/// transfers, the multipart upload), the KIND of work left behind (an upload still in flight, an
/// object already put, an object at the key its own attempt would have deleted) and whether the
/// work is read back as an object or as an upload still in flight. Nothing here waits on this
/// host's own clock: every row is driven by the emulator's own answers.
#[tokio::test]
async fn a_row_reads_the_state_the_attempt_whose_answer_it_read_wrote() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let case = "the state a row reads back";
    let router = emulator();
    let (created, body) = s3(&router, "PUT", &format!("/{BUCKET}"), b"").await;
    assert_eq!(
        created, 200,
        "case {case:?}: expected CreateBucket to answer 200, got {created}: {body}"
    );
    let role = given_role(&router, case, "runtime-sdk-attempt-role", Some(object_access())).await;
    let function = "runtime-sdk-attempt-reader";
    given_function(
        &router,
        case,
        function,
        &role,
        &[("lambda_function.py", HANDLER_SOURCE)],
    )
    .await;
    let content = "{\"report\": \"one attempt\"}";
    let transfers = json!({ "case": "transfers", "bucket": BUCKET, "content": content });

    // Two attempts of ONE case, each naming itself: what the second wrote did not take the
    // place of what the first wrote, which is what makes an attempt's leftovers harmless.
    let first = invoked(&router, case, function, &transfers).await;
    let first_run = answering_attempt(case, &first);
    let second = invoked(&router, case, function, &transfers).await;
    let second_run = answering_attempt(case, &second);
    assert_ne!(
        first_run, second_run,
        "case {case:?}: two attempts of one case must write under names of their own, got \
         {first_run:?} twice"
    );
    for run in [&first_run, &second_run] {
        let key = format!("from-file-{run}.txt");
        let (status, body) = s3(&router, "GET", &format!("/{BUCKET}/{key}"), b"").await;
        assert_eq!(
            status, 200,
            "case {key:?}: expected the object that attempt uploaded to be its own, got \
             {status}: {body}"
        );
        assert_eq!(
            body, content,
            "case {key:?}: expected the bytes that attempt transferred, got {body:?}"
        );
    }

    // What an attempt this emulator STOPPED part-way leaves in the bucket: it wrote under a
    // name of its own and answered nothing, so nothing of it is ever read or taken back.
    let stopped = attempt_token();
    // (the row, the key the stopped attempt's work sits at, whether it is an upload still in
    // flight rather than an object it had already put)
    let left_behind: Vec<(&str, String, bool)> = vec![
        (
            "an upload still in flight, at the key it was sending as parts",
            format!("in-parts-{stopped}.txt"),
            true,
        ),
        (
            "an object already put, at the key it uploaded from a file",
            format!("from-file-{stopped}.txt"),
            false,
        ),
        (
            "an object at the key it had not deleted yet",
            format!("from-stream-{stopped}.txt"),
            false,
        ),
    ];
    for (row, key, in_flight) in &left_behind {
        if *in_flight {
            let upload = given_upload_in_flight(&router, row, key).await;
            assert!(
                !upload.is_empty(),
                "case {row:?}: expected the upload left in flight to name its own id"
            );
        } else {
            let (status, written) =
                s3(&router, "PUT", &format!("/{BUCKET}/{key}"), content.as_bytes()).await;
            assert_eq!(
                status, 200,
                "case {row:?}: expected the object left behind to be written, got {status}: \
                 {written}"
            );
        }
    }

    // A fresh attempt of each writing case reads back ITS OWN work, beside all of that: these
    // two assert the rows' own readings for themselves.
    every_managed_transfer_moves_the_bytes(&router, function).await;
    an_object_over_the_threshold_is_sent_as_parts(&router, function).await;

    // And every piece of the stopped attempt's work is STILL there, untouched, so those
    // readings are the answering attempts' own work rather than a bucket something emptied.
    let (status, listed) = s3(&router, "GET", &format!("/{BUCKET}?uploads"), b"").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the multipart uploads to be listable, got {status}: {listed}"
    );
    for (row, key, in_flight) in &left_behind {
        if *in_flight {
            assert!(
                listed.contains(key),
                "case {row:?}: expected the upload left in flight at {key:?} to still be in \
                 flight, got {listed}"
            );
        } else {
            let (status, body) = s3(&router, "GET", &format!("/{BUCKET}/{key}"), b"").await;
            assert_eq!(
                status, 200,
                "case {row:?}: expected the object left behind at {key:?} to still be there, \
                 got {status}: {body}"
            );
            assert_eq!(
                body, content,
                "case {row:?}: expected the bytes left behind at {key:?}, got {body:?}"
            );
        }
    }
}

/// Start a multipart upload of `key` and leave it IN FLIGHT, which is what an attempt this
/// emulator stopped between the parts and the abort leaves; answers the upload's own id.
async fn given_upload_in_flight(router: &MultiServiceRouter, case: &str, key: &str) -> String {
    let (status, created) = s3(router, "POST", &format!("/{BUCKET}/{key}?uploads"), b"").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateMultipartUpload on {key:?} to answer 200, got {status}: \
         {created}"
    );
    let Some(id) = created
        .split_once("<UploadId>")
        .and_then(|(_, after)| after.split_once("</UploadId>"))
        .map(|(id, _)| id.to_string())
    else {
        panic!("case {case:?}: expected the started upload to name its id, got {created}");
    };
    let (status, sent) = s3(
        router,
        "PUT",
        &format!("/{BUCKET}/{key}?partNumber=1&uploadId={id}"),
        b"a part nothing completed",
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the part of the upload left in flight to be sent, got \
         {status}: {sent}"
    );
    id
}

/// One row per construct of the query language, and one per expression it refuses: every
/// expression is tokenized, parsed and evaluated, so what a row answers is what the language
/// states — nothing is matched as text.
async fn every_construct_of_the_query_language_is_evaluated(
    router: &MultiServiceRouter,
    function: &str,
) {
    let rows = queries();
    let expressions: Vec<&str> = rows
        .iter()
        .map(|(expression, _)| *expression)
        .chain(REFUSED_QUERIES.iter().map(|(expression, _)| *expression))
        .collect();
    let read = invoked(
        router,
        "the query language",
        function,
        &json!({
            "case": "queries",
            "data": queried_document(),
            "expressions": expressions,
        }),
    )
    .await;
    for (expression, expected) in &rows {
        assert_eq!(
            read[*expression], *expected,
            "case {expression:?}: expected the expression to reach {expected}, got {}",
            read[*expression]
        );
    }
    for (expression, error) in REFUSED_QUERIES {
        let answered = read[*expression].as_str().unwrap_or_default();
        assert!(
            answered.starts_with(&format!("{error}: ")),
            "case {expression:?}: expected the expression refused as {error}, got {answered:?}"
        );
    }
}

/// One row per FORM a timestamp of the wire is written in: each is read into the datetime it
/// states, with the offset the text itself states — and the zones and the deltas beside the
/// parser answer what the library's own do.
///
/// One form per invocation, so no run carries the first read of every form of the table.
async fn every_form_a_timestamp_is_written_in_is_read(
    router: &MultiServiceRouter,
    function: &str,
) {
    let case = "every form a timestamp is written in";
    // ONE text per invocation: the first read of a form is the reader building that form's
    // own matcher, so each run carries the forms of its own row rather than every row's.
    for (text, expected) in TIMESTAMPS {
        let read = invoked(
            router,
            text,
            function,
            &json!({ "case": "timestamps", "texts": [text] }),
        )
        .await;
        assert_eq!(
            read[*text],
            json!(expected),
            "case {text:?}: expected the datetime {expected:?}, got {}",
            read[*text]
        );
    }
    let no_timestamp = "not a timestamp at all";
    let read = invoked(
        router,
        no_timestamp,
        function,
        &json!({ "case": "timestamps", "texts": [no_timestamp] }),
    )
    .await;
    let refused = read[no_timestamp].as_str().unwrap_or_default();
    assert!(
        refused.starts_with("ParserError: "),
        "case {case:?}: expected a text that is no timestamp to be refused by the library's \
         own error, got {refused:?}"
    );
    // The zones and the deltas beside the parser, which every answer of this case carries.
    let expected = json!({
        "isoparse": "2024-01-02T03:04:05.123456+00:00",
        "utc_offset": 0.0,
        "utc_is_the_standard_utc": true,
        "in_an_offset_zone": "2024-01-02T03:04:05-01:00",
        "named_zone_offset": "0:00:00",
        "unknown_zone": true,
        "local_zone_is_a_zone": true,
        // A month added to the 31st lands on the last day of a month that has no 31st, and a
        // year taken off the 29th of February lands inside a year that has no 29th.
        "a_month_on": "2024-02-29",
        "a_year_back": "2023-02-28",
    });
    for (name, wanted) in expected.as_object().expect("the expected document") {
        assert_eq!(
            read[name.as_str()], *wanted,
            "case {name:?}: expected {wanted}, got {}",
            read[name.as_str()]
        );
    }
}

/// Input far larger and far deeper than any expression the SDK's own data carries is either
/// answered or refused by name — never left to end the run.
///
/// The depth a parse recurses on is the caller's own, so what bounds it is the interpreter's
/// own recursion limit inside a run the host already bounds in time, steps and memory: a row
/// that trips it reports the error, and one that does not reports what the expression reached.
///
/// One row per invocation: each of these expressions is far larger than any of the SDK's own,
/// so a run that read them all would be one run carrying every one of their parses.
async fn an_expression_larger_than_any_of_the_sdks_is_answered_or_refused(
    router: &MultiServiceRouter,
    function: &str,
) {
    for (case, expression, length) in bounded_queries() {
        let read = invoked(
            router,
            case,
            function,
            &json!({
                "case": "bounds",
                "data": queried_document(),
                "expressions": { case: expression },
            }),
        )
        .await;
        let answered = &read[case];
        let reached = answered.get("length").and_then(Value::as_u64);
        let refused = answered.get("error").and_then(Value::as_str);
        assert!(
            reached == Some(length as u64) || refused.is_some(),
            "case {case:?}: expected the expression to reach {length} values or to be refused \
             by name, got {answered}"
        );
    }
}

/// An expression PARSED once answers the same thing every time it is searched, and answers
/// about whatever document it is searched against — which is what the SDK relies on when it
/// compiles a paginator's expressions once and drives every page through them.
async fn a_parsed_expression_is_searched_more_than_once(
    router: &MultiServiceRouter,
    function: &str,
) {
    let case = "a parsed expression searched again";
    let read = invoked(
        router,
        case,
        function,
        &json!({
            "case": "compiled",
            "expression": "Contents[].Key",
            "data": queried_document(),
            "other": { "Contents": [{ "Key": "elsewhere.txt" }] },
        }),
    )
    .await;
    let expected = json!({
        "expression": "Contents[].Key",
        "first": ["a.txt", "b/c.txt", "d.txt"],
        "second": ["a.txt", "b/c.txt", "d.txt"],
        "other": ["elsewhere.txt"],
    });
    assert_eq!(
        read, expected,
        "case {case:?}: expected the parsed expression to answer about each document it is \
         searched against, got {read}"
    );
}

/// One row per module of the installation: each is importable and each reports its own file
/// under the RUNTIME's directory, which is where a preinstalled distribution lives.
///
/// Read one DISTRIBUTION per invocation. Reading a distribution's modules for the first time
/// is the work of importing them, so a run that carried the whole installation would be one
/// run doing every import of the suite: a run per distribution leaves each of them a
/// fraction of the span a run may take, whatever else the host is running beside it.
async fn every_module_of_the_installation_is_the_runtimes_own(
    router: &MultiServiceRouter,
    function: &str,
) {
    for (distribution, modules) in distributions() {
        let names: Vec<&str> = modules.iter().map(|(name, _)| *name).collect();
        let read = invoked(
            router,
            &format!("the modules of {distribution}"),
            function,
            &json!({ "case": "where", "modules": names }),
        )
        .await;
        for (name, path) in modules {
            let expected = json!(format!("{RUNTIME_ROOT}/{path}"));
            assert_eq!(
                read[name], expected,
                "case {name:?}: expected the module preinstalled at {expected}, got {}",
                read[name]
            );
        }
    }
}

/// [`INSTALLED_MODULES`] by the DISTRIBUTION each module belongs to, which is the part of its
/// name before the first dot, in the order the table states them.
fn distributions() -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    let mut held: Vec<(&'static str, Vec<(&'static str, &'static str)>)> = Vec::new();
    for (name, path) in INSTALLED_MODULES {
        let distribution = name.split('.').next().unwrap_or(name);
        match held.last_mut() {
            Some((already, modules)) if *already == distribution => modules.push((name, path)),
            _ => held.push((distribution, vec![(name, path)])),
        }
    }
    held
}

/// One row per name the published SDK's own S3 customizations import out of the transfer
/// library: every one of them is there, so a handler — or a bundled SDK — that imports them
/// by name loads.
async fn every_name_the_sdk_imports_is_there(router: &MultiServiceRouter, function: &str) {
    let read = invoked(
        router,
        "the names the SDK imports",
        function,
        &json!({ "case": "names", "names": IMPORTED_NAMES }),
    )
    .await;
    for asked in IMPORTED_NAMES {
        assert_eq!(
            read[*asked],
            json!(true),
            "case {asked:?}: expected the name to be there, got {}",
            read[*asked]
        );
    }
}

/// A deployment package that BUNDLES the SDK itself: its own copy of each package it bundled
/// wins, and the dependency it did not bundle resolves from the runtime behind it — which is
/// what lets such a package import at all.
async fn a_bundled_sdk_resolves_its_dependency_from_the_runtime(
    router: &MultiServiceRouter,
    case: &str,
    role: &str,
) {
    let function = "runtime-sdk-dependency-bundled";
    given_function(
        router,
        case,
        function,
        role,
        &[
            ("lambda_function.py", BUNDLED_HANDLER_SOURCE),
            ("boto3/__init__.py", BUNDLED_BOTO3_SOURCE),
            ("botocore/__init__.py", BUNDLED_BOTOCORE_SOURCE),
        ],
    )
    .await;
    let case = "a deployment package bundling the SDK";
    let read = invoked(router, case, function, &json!({})).await;
    let expected = json!({
        // What the package bundled is resolved from the package.
        "boto3": format!("{TASK_ROOT}/boto3/__init__.py"),
        "boto3_marker": "the deployment package",
        "botocore": format!("{TASK_ROOT}/botocore/__init__.py"),
        // What it did not bundle is resolved from the runtime, which is the whole point —
        // and it WORKS there: the query the bundled copy ran at its own module scope
        // answered.
        "s3transfer": format!("{RUNTIME_ROOT}/s3transfer/__init__.py"),
        "jmespath": format!("{RUNTIME_ROOT}/jmespath/__init__.py"),
        "manager": "TransferManager",
        "queried": ["bundled.txt"],
    });
    assert_eq!(
        read, expected,
        "case {case:?}: expected the bundled copies to win and the dependency to come from the \
         runtime, got {read}"
    );
}

/// One row per managed transfer and per form the object is given in — and every object read
/// back through Amazon S3's own API, so a transfer that moved no bytes fails here.
///
/// The keys are the ANSWERING attempt's own ([`answering_attempt`]), so the objects read back
/// are the objects the run this row read moved.
async fn every_managed_transfer_moves_the_bytes(router: &MultiServiceRouter, function: &str) {
    let case = "every managed transfer";
    let content = "{\"report\": \"managed transfer\"}";
    let read = invoked(
        router,
        case,
        function,
        &json!({ "case": "transfers", "bucket": BUCKET, "content": content }),
    )
    .await;
    let run = answering_attempt(case, &read);

    // The upload of a file: the size the future reports is the file's own, the subscriber was
    // told in the library's own order, and the transfer is done.
    let uploaded = &read["upload_file"];
    assert_eq!(
        uploaded["size"],
        json!(content.len()),
        "case {case:?}: expected the file's own size on the future, got {uploaded}"
    );
    assert_eq!(
        uploaded["done"],
        json!(true),
        "case {case:?}: expected the submitted transfer to be done, got {uploaded}"
    );
    assert_eq!(
        uploaded["events"],
        json!(["queued", format!("progress:{}", content.len()), "done"]),
        "case {case:?}: expected the subscriber told queued, the progress and done, got \
         {uploaded}"
    );

    // The download into a file, and the stream both ways.
    assert_eq!(
        read["download_file"],
        json!(content),
        "case {case:?}: expected the object's own bytes written to the file, got {read}"
    );
    assert_eq!(
        read["download_stream"]["body"],
        json!(content),
        "case {case:?}: expected the object's own bytes in the stream, got {}",
        read["download_stream"]
    );
    assert_eq!(
        read["download_stream"]["size"],
        json!(content.len()),
        "case {case:?}: expected the length the service reported on the future, got {}",
        read["download_stream"]
    );

    // A member no managed transfer carries is refused with the key that was not allowed.
    let refused = read["unknown_member"].as_str().unwrap_or_default();
    assert!(
        refused.starts_with("Invalid extra_args key 'Nonsense', must be one of: "),
        "case {case:?}: expected the unknown member named in the refusal, got {refused:?}"
    );

    // A read of an object that is not there is the service's own refusal.
    assert_eq!(
        read["missing"],
        json!("NoSuchKey"),
        "case {case:?}: expected the service's own refusal on the future, got {read}"
    );

    // Read every object back through Amazon S3 itself: the uploads are there with the bytes
    // the handler sent, the copy is the same object again, and the delete is gone.
    for (key, expected) in [
        (format!("from-file-{run}.txt"), content),
        (format!("copied-{run}.txt"), content),
    ] {
        let (status, body) = s3(router, "GET", &format!("/{BUCKET}/{key}"), b"").await;
        assert_eq!(
            status, 200,
            "case {key:?}: expected the transferred object to be readable, got {status}: {body}"
        );
        assert_eq!(
            body, expected,
            "case {key:?}: expected the bytes the handler transferred, got {body:?}"
        );
    }
    let (status, body) = s3(
        router,
        "GET",
        &format!("/{BUCKET}/from-stream-{run}.txt"),
        b"",
    )
    .await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected the deleted object to be gone, got {status}: {body}"
    );
}

/// An object LARGER than the configured threshold is sent as several parts, each of the
/// configured size: the parts are the service's own multipart upload, so a part below the
/// size the service documents is refused by the service and nothing is left behind.
///
/// The key is the ANSWERING attempt's own ([`answering_attempt`]), so what this row reads of
/// the bucket's objects and of its uploads still in flight is the work of the run it read —
/// never a part-finished upload an attempt this emulator stopped left behind.
async fn an_object_over_the_threshold_is_sent_as_parts(
    router: &MultiServiceRouter,
    function: &str,
) {
    let case = "an object over the threshold";
    // Two full parts and a remainder, at a part size BELOW the smallest the service admits:
    // what comes back is therefore the service's own refusal of the part, which only a
    // multipart upload that really happened can produce.
    let piece = 1024_usize;
    let read = invoked(
        router,
        case,
        function,
        &json!({ "case": "parts", "bucket": BUCKET, "piece": piece }),
    )
    .await;
    let key = format!("in-parts-{}.txt", answering_attempt(case, &read));
    assert_eq!(
        read["size"],
        json!(piece * 2 + 1),
        "case {case:?}: expected the stream's own size on the future, got {read}"
    );
    assert_eq!(
        read["events"],
        json!([
            "queued",
            format!("progress:{piece}"),
            format!("progress:{piece}"),
            "progress:1",
            "done"
        ]),
        "case {case:?}: expected one progress report per part sent, got {read}"
    );
    assert_eq!(
        read["result"],
        json!("EntityTooSmall"),
        "case {case:?}: expected the service's own refusal of a part below its minimum, got \
         {read}"
    );
    // Nothing of the refused upload is left: the object was never completed, and the upload
    // the manager started was aborted.
    let (status, body) = s3(router, "GET", &format!("/{BUCKET}/{key}"), b"").await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected no object from an upload that was refused, got {status}: \
         {body}"
    );
    let (status, listed) = s3(router, "GET", &format!("/{BUCKET}?uploads"), b"").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the multipart uploads to be listable, got {status}: {listed}"
    );
    assert!(
        !listed.contains(&key),
        "case {case:?}: expected the refused upload of {key:?} to have been aborted, got \
         {listed}"
    );
}
