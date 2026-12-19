// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SYMBOLIC LINKS a deployment package carries: `CreateFunction`
//! (`POST /2015-03-31/functions`) with a `Code.ZipFile` whose entries record the link type in
//! their stored Unix mode, then `Invoke`
//! (`POST /2015-03-31/functions/{FunctionName}/invocations`) over the router.
//!
//! The rule under test: an archive entry whose stored mode names the symbolic-link type is
//! extracted into the execution environment AS A LINK to the path its content holds — so a
//! reading of the link answers that path, a `stat` of it follows it to whatever it names, a
//! read through it reads the target's bytes, and a listing of its directory names it — while an
//! entry that is no link has no target to answer at all.
//!
//! Every row drives real HTTP requests through the router, and the rows differ along what the
//! rule generalises over: where the target lies relative to the link (the same directory, a
//! directory below it, an absolute path, another link), what the target IS (a file, a
//! directory, nothing at all), and whether the entry is a link or an ordinary file.

use std::io::Write as _;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ACTIVATION_DELAY;
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::invoke_request_id::{is_host_bound, one_invocation_stream_at_a_time};

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// A SigV4 credential scope naming this service's signing name (`lambda`) in `us-east-1`.
/// Nothing in it is verified: the harness turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The `Runtime` the function is configured with.
const PYTHON_RUNTIME: &str = "python3.12";

/// The directory a function's own code is extracted into.
const TASK_ROOT: &str = "/var/task";

/// The type bits a stored mode carries for a SYMBOLIC LINK, as POSIX states them — which is
/// what `zip -y` and every build that preserves links records for one.
const LINK_TYPE: u32 = 0o120_000;

/// The type bits a stored mode carries for an ordinary file, for the entries that are not
/// links.
const FILE_TYPE: u32 = 0o100_000;

/// How long past a due instant this suite waits before calling. The transition is owed by the
/// CLOCK, so nothing here sleeps on the emulator's behalf.
const SLACK: Duration = Duration::from_millis(150);

/// The `Timeout` the function this suite creates carries, in seconds. Sized the way the sibling
/// suites that RUN handlers size theirs: it has to cover this test binary's own scheduling, not
/// the handler's work, which is immediate.
const FUNCTION_TIMEOUT_SECONDS: i32 = 25;

/// How many times a row re-drives its invocation while the answer reports one of this test
/// binary's own host bounds rather than a run.
const HOST_BOUND_ATTEMPTS: usize = 4;

/// One entry of the archive: its path, its content, and the whole stored mode — the type bits
/// of which decide whether the extraction makes a link or a file.
type Entry<'a> = (&'a str, &'a str, u32);

/// What a dispatched request answered.
struct Answer {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }
}

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one request.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &[u8]) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_vec()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// The base64 of an archive holding `entries`, each stored as what its row says it is: a
/// SYMBOLIC LINK to the path its content holds, or an ordinary file under the permissions it
/// records — which is what a caller uploads in a `Code.ZipFile`.
fn zip_file(entries: &[Entry<'_>]) -> String {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        for (name, content, mode) in entries {
            let options: zip::write::FileOptions<'_, '_, ()> =
                zip::write::FileOptions::default().unix_permissions(*mode & 0o7777);
            if mode & 0o170_000 == LINK_TYPE {
                writer
                    .add_symlink((*name).to_string(), (*content).to_string(), options)
                    .expect("the link starts");
                continue;
            }
            writer.start_file(*name, options).expect("the entry starts");
            writer
                .write_all(content.as_bytes())
                .expect("the entry's bytes");
        }
        writer.finish().expect("a finished archive");
    }
    base64::engine::general_purpose::STANDARD.encode(buffer.into_inner())
}

/// Create the function holding `entries`, and wait out the provisioning window the create
/// documents.
async fn create_function(router: &MultiServiceRouter, name: &str, entries: &[Entry<'_>]) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": PYTHON_RUNTIME,
            "Handler": "index.handler",
            "Timeout": FUNCTION_TIMEOUT_SECONDS,
            "MemorySize": 256,
            "Code": { "ZipFile": zip_file(entries) },
        }))
        .expect("the create body serializes"),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must succeed, got {} {}",
        created.status,
        created.text()
    );
    tokio::time::sleep(ACTIVATION_DELAY + SLACK).await;
}

/// One `Invoke` request on the function `name` names.
async fn invoke_once(router: &MultiServiceRouter, name: &str, event: &Value) -> Answer {
    call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        &serde_json::to_vec(event).expect("the event serializes"),
    )
    .await
}

/// What one case answered, or `None` when the run was ended by a bound this whole test binary
/// shares rather than by anything the case asked for.
async fn answered(
    router: &MultiServiceRouter,
    name: &str,
    case: &str,
    event: &Value,
) -> Option<Value> {
    let mut answer = invoke_once(router, name, event).await;
    for _ in 1..HOST_BOUND_ATTEMPTS {
        if !is_host_bound(answer.status, &answer.text()) {
            break;
        }
        answer = invoke_once(router, name, event).await;
    }
    if is_host_bound(answer.status, &answer.text()) {
        return None;
    }
    assert_eq!(
        answer.status,
        200,
        "case {case}: expected 200, got {} {}",
        answer.status,
        answer.text()
    );
    let failure = answer.header("x-amz-function-error");
    assert_eq!(
        failure, None,
        "case {case}: the handler reports each reading itself, so the invocation carries no \
         function error, got {failure:?} with {}",
        answer.text()
    );
    Some(answer.json())
}

/// The handler: it reports what the environment's own filesystem says about each path the event
/// names — what a reading of the link answers, whether the path is a link, what a `stat` that
/// follows it and one that does not report, what a read through it reads, and whether the path
/// exists at all.
const PROBE: &str = r#"
import os
import stat


def _readlink(path):
    try:
        return os.readlink(path)
    except OSError as error:
        return "errno %s" % (error.errno,)


def _read(path):
    try:
        with open(path) as stream:
            return stream.read()
    except OSError as error:
        return "errno %s" % (error.errno,)


def _kind(path, follow):
    try:
        read = os.stat(path) if follow else os.lstat(path)
    except OSError as error:
        return "errno %s" % (error.errno,)
    mode = read.st_mode
    if stat.S_ISLNK(mode):
        return "link"
    if stat.S_ISDIR(mode):
        return "directory"
    if stat.S_ISREG(mode):
        return "file"
    return "other"


def handler(event, context):
    read = {}
    for path in event["paths"]:
        read[path] = {
            "readlink": _readlink(path),
            "islink": os.path.islink(path),
            "exists": os.path.exists(path),
            "stat": _kind(path, True),
            "lstat": _kind(path, False),
            "read": _read(path),
        }
    try:
        import via_link

        imported = via_link.MARKER
    except BaseException as error:
        imported = "%s: %s" % (type(error).__name__, error)
    return {
        "paths": read,
        "names": sorted(os.listdir(event["directory"])),
        "imported": imported,
    }
"#;

/// What the target file of the links holds.
const TARGET_TEXT: &str = "the target's own bytes\n";

/// What the file inside the nested directory holds.
const NESTED_TEXT: &str = "a file one directory down\n";

/// The archive: the handler, two ordinary files, and one link per form the rule is read over.
const PACKAGE: &[Entry<'_>] = &[
    ("index.py", PROBE, FILE_TYPE | 0o644),
    ("target.txt", TARGET_TEXT, FILE_TYPE | 0o644),
    ("nested/data.txt", NESTED_TEXT, FILE_TYPE | 0o644),
    ("real_module.py", "MARKER = \"imported through the link\"\n", FILE_TYPE | 0o644),
    // A link whose target is a name in its own directory.
    ("alias.txt", "target.txt", LINK_TYPE | 0o777),
    // A link whose target is a path below its own directory.
    ("deep.txt", "nested/data.txt", LINK_TYPE | 0o777),
    // A link whose target begins at the root.
    ("absolute.txt", "/var/task/target.txt", LINK_TYPE | 0o777),
    // A link to another link, which resolves through it.
    ("chain.txt", "alias.txt", LINK_TYPE | 0o777),
    // A link to a DIRECTORY, which a reading through it resolves to that directory.
    ("tree", "nested", LINK_TYPE | 0o777),
    // A link to a MODULE is importable through the link's own name, which is what resolving an
    // import through a symbolic link means.
    ("via_link.py", "real_module.py", LINK_TYPE | 0o777),
    // A link whose target the package does not hold, which dangles.
    ("dangling.txt", "nowhere.txt", LINK_TYPE | 0o777),
    // Two links whose targets LEAVE the directory the archive is unpacked into: one that climbs
    // out of it and one that begins at the root outside it. An extraction that made either
    // would place a link out of that directory, which is what an extractor refuses, so neither
    // is a path of this environment at all.
    ("escaping.txt", "../../etc/passwd", LINK_TYPE | 0o777),
    ("absolute_out.txt", "/etc/passwd", LINK_TYPE | 0o777),
];

/// One row of the reading table: the case, the path under the task root, what a reading of the
/// link answers, whether the path is a link, whether it exists, what a following and a
/// non-following `stat` report, and what a read through it reads.
type Row<'a> = (&'a str, &'a str, &'a str, bool, bool, &'a str, &'a str, &'a str);

/// The table the rule is read over.
fn rows() -> Vec<Row<'static>> {
    vec![
        (
            "a link to a name in its own directory",
            "alias.txt",
            "target.txt",
            true,
            true,
            "file",
            "link",
            TARGET_TEXT,
        ),
        (
            "a link to a path below its own directory",
            "deep.txt",
            "nested/data.txt",
            true,
            true,
            "file",
            "link",
            NESTED_TEXT,
        ),
        (
            "a link whose target begins at the root",
            "absolute.txt",
            "/var/task/target.txt",
            true,
            true,
            "file",
            "link",
            TARGET_TEXT,
        ),
        (
            "a link to another link",
            "chain.txt",
            "alias.txt",
            true,
            true,
            "file",
            "link",
            TARGET_TEXT,
        ),
        (
            "a link to a directory",
            "tree",
            "nested",
            true,
            true,
            "directory",
            "link",
            // A read of a directory is refused for being one, whichever path led there.
            "errno 21",
        ),
        (
            "a path THROUGH a link to a directory",
            "tree/data.txt",
            "errno 22",
            false,
            true,
            "file",
            "file",
            NESTED_TEXT,
        ),
        (
            "a link whose target the package does not hold",
            "dangling.txt",
            "nowhere.txt",
            true,
            false,
            // A following reading of a link that leads nowhere finds nothing there.
            "errno 2",
            "link",
            "errno 2",
        ),
        (
            "an ordinary file, which is no link and has no target",
            "target.txt",
            "errno 22",
            false,
            true,
            "file",
            "file",
            TARGET_TEXT,
        ),
        (
            "a path the package holds nothing at",
            "nowhere.txt",
            "errno 2",
            false,
            false,
            "errno 2",
            "errno 2",
            "errno 2",
        ),
        (
            // A link whose target climbs out of the directory the archive is unpacked into is
            // not extracted at all, so the environment holds nothing at its name.
            "a link that climbs out of the mount",
            "escaping.txt",
            "errno 2",
            false,
            false,
            "errno 2",
            "errno 2",
            "errno 2",
        ),
        (
            "a link whose target begins at the root outside the mount",
            "absolute_out.txt",
            "errno 2",
            false,
            false,
            "errno 2",
            "errno 2",
            "errno 2",
        ),
    ]
}

/// RULE: an archive entry stored with the symbolic-link type is extracted as a LINK to the path
/// it holds — read as that path, followed by a `stat` and by a read through it, reported as a
/// link by a `stat` that does not follow, and named by a listing of its directory — while an
/// entry that is no link has no target to answer.
///
/// Driven END TO END as one test, the way the sibling package suites are: real `CreateFunction`
/// and `Invoke` requests over the router, with one stream of invocations, so fewer interpreters
/// are in flight at once. A run stopped by a bound this whole test binary shares says nothing
/// about the rule and fails the test rather than passing silently.
#[tokio::test]
async fn a_packaged_symbolic_link_is_extracted_as_a_link_and_followed() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "package-symbolic-links";
    create_function(&router, name, PACKAGE).await;
    let table = rows();
    let paths: Vec<String> = table
        .iter()
        .map(|(_, path, ..)| format!("{TASK_ROOT}/{path}"))
        .collect();
    let case = "a python run over a package carrying symbolic links";
    let document = answered(
        &router,
        name,
        case,
        &json!({ "paths": paths, "directory": TASK_ROOT }),
    )
    .await
    .expect(
        "every invocation reported a bound this whole test binary shares, so nothing of the \
         rule was read",
    );
    for (row, path, readlink, islink, exists, followed, itself, content) in &table {
        let at = format!("{TASK_ROOT}/{path}");
        let read = &document["paths"][&at];
        let expected = json!({
            "readlink": readlink,
            "islink": islink,
            "exists": exists,
            "stat": followed,
            "lstat": itself,
            "read": content,
        });
        assert_eq!(
            read, &expected,
            "case {case}, {row:?} at {path:?}: expected {expected}, got {read:?}"
        );
    }
    // Every entry of the package, link and file alike, is NAMED by a listing of the directory
    // it was extracted into: a link is an entry of its directory exactly as a file is.
    let names = &document["names"];
    for named in [
        "alias.txt",
        "absolute.txt",
        "chain.txt",
        "dangling.txt",
        "deep.txt",
        "index.py",
        "nested",
        "real_module.py",
        "target.txt",
        "tree",
        "via_link.py",
    ] {
        assert!(
            names
                .as_array()
                .is_some_and(|names| names.contains(&json!(named))),
            "case {case}: expected the listing of {TASK_ROOT} to name {named:?}, got {names:?}"
        );
    }
    // And a module reached THROUGH a link is importable under the link's own name: the import
    // resolves the link the way every other reading of the filesystem does.
    assert_eq!(
        document["imported"],
        json!("imported through the link"),
        "case {case}: expected the module behind the link to be importable under the link's own \
         name, got {:?}",
        document["imported"]
    );
}
