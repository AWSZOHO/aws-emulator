// SPDX-License-Identifier: CC0-1.0

//! How the CHARACTER CLASSES of a published `@pattern` are read, end to end over HTTP.
//!
//! One rule is under test: a pattern this service publishes writes its Unicode classes out
//! in full (`Tag$Key`'s `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`), so its shorthand classes are
//! the ASCII ones — `\w` is an ASCII letter, digit or underscore, `\s` is a space or one of
//! the five ASCII controls that end a line or a column, and `\S` is everything else — and
//! every member this service judges against such a pattern is judged by that one reading.
//! So a `ChangeSetName` (`^[\w\s+=.:@-]+$`) carrying a separator outside the ASCII class is
//! refused rather than stored and reported back in a member declaring that pattern, and an
//! entity name (`EntityNameString`'s `^\S+[\S\s]*$`) beginning with such a separator is
//! admitted rather than failed against a form the same pattern allows.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The syntax the service publishes for a `ChangeSetName`: `ChangeSetName`'s `@pattern`
/// with its `@length(min: 1, max: 100)` folded in, spelled out here rather than read from
/// the crate so a wrong implementation cannot make this suite pass
/// (`smithy_query(query="shape", shape="ChangeSetName")`).
const CHANGE_SET_NAME_PATTERN: &str = r"^[\w\s+=.:@-]{1,100}$";

/// The `Filter$Name` that selects `ListChangeSets` on a change set's name.
const CHANGE_SET_NAME_FILTER: &str = "ChangeSetName";

/// The `ErrorDetail$ErrorCode` the catalog reports for a details value it cannot read.
const INVALID_VALUE: &str = "INVALID_VALUE";

/// The details member the five product types name an entity's name under
/// (`smithy_query(query="shape", shape="AmiProductSummary")`).
const PRODUCT_TITLE: &str = "ProductTitle";

/// How long a poll may keep looking before the test gives up. Generous on purpose: the
/// condition is what is waited for, never a span.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks. Only ever slept INSIDE a poll loop.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// One character, and what the two shorthand classes of a published pattern make of it.
struct ClassCase {
    /// What this row exercises, named in every assertion it makes.
    label: &'static str,
    /// The character a value carries.
    character: char,
    /// Whether a `ChangeSetName` carrying it is inside `^[\w\s+=.:@-]+$`: true for the
    /// ASCII word characters, the ASCII whitespace characters and the punctuation the
    /// class list names, false for everything else.
    in_the_name_classes: bool,
    /// How a refusal quoting the value shows this character: a member carrying a sentence
    /// about the value declares `^(.)+$`, so a character that terminates a line is shown
    /// as the escape that stands for it and every other character as sent.
    shown: &'static str,
}

/// The characters the two classes are read over.
///
/// The ASCII rows are each member of `\s` (a space, a horizontal tab, a line feed, a
/// vertical tab, a form feed and a carriage return) and of `\w` (a letter, a digit, an
/// underscore), plus the punctuation `^[\w\s+=.:@-]+$` names beside them. The non-ASCII
/// rows are the separators a UNICODE reading of `\s` would admit and the ASCII reading
/// does not — members of the Unicode `White_Space` property outside ASCII, one from each
/// place that property draws from — plus a letter and a digit outside ASCII and one
/// character no class of the pattern admits at all.
const CLASS_CASES: &[ClassCase] = &[
    ClassCase { label: "a space", character: ' ', in_the_name_classes: true, shown: " " },
    ClassCase { label: "a horizontal tab", character: '\t', in_the_name_classes: true, shown: "\t" },
    ClassCase { label: "a line feed", character: '\n', in_the_name_classes: true, shown: r"\n" },
    ClassCase { label: "a vertical tab", character: '\u{b}', in_the_name_classes: true, shown: "\u{b}" },
    ClassCase { label: "a form feed", character: '\u{c}', in_the_name_classes: true, shown: "\u{c}" },
    ClassCase { label: "a carriage return", character: '\r', in_the_name_classes: true, shown: r"\r" },
    ClassCase { label: "an ASCII letter", character: 'z', in_the_name_classes: true, shown: "z" },
    ClassCase { label: "an ASCII digit", character: '7', in_the_name_classes: true, shown: "7" },
    ClassCase { label: "an underscore", character: '_', in_the_name_classes: true, shown: "_" },
    ClassCase { label: "a plus", character: '+', in_the_name_classes: true, shown: "+" },
    ClassCase { label: "an equals sign", character: '=', in_the_name_classes: true, shown: "=" },
    ClassCase { label: "a full stop", character: '.', in_the_name_classes: true, shown: "." },
    ClassCase { label: "a colon", character: ':', in_the_name_classes: true, shown: ":" },
    ClassCase { label: "an at sign", character: '@', in_the_name_classes: true, shown: "@" },
    ClassCase { label: "a hyphen", character: '-', in_the_name_classes: true, shown: "-" },
    ClassCase {
        label: "a next line (U+0085)",
        character: '\u{85}',
        in_the_name_classes: false,
        shown: r"\u0085",
    },
    ClassCase {
        label: "a no-break space (U+00A0)",
        character: '\u{a0}',
        in_the_name_classes: false,
        shown: "\u{a0}",
    },
    ClassCase {
        label: "an ogham space mark (U+1680)",
        character: '\u{1680}',
        in_the_name_classes: false,
        shown: "\u{1680}",
    },
    ClassCase {
        label: "an en quad (U+2000)",
        character: '\u{2000}',
        in_the_name_classes: false,
        shown: "\u{2000}",
    },
    ClassCase {
        label: "a line separator (U+2028)",
        character: '\u{2028}',
        in_the_name_classes: false,
        shown: r"\u2028",
    },
    ClassCase {
        label: "a paragraph separator (U+2029)",
        character: '\u{2029}',
        in_the_name_classes: false,
        shown: r"\u2029",
    },
    ClassCase {
        label: "a narrow no-break space (U+202F)",
        character: '\u{202f}',
        in_the_name_classes: false,
        shown: "\u{202f}",
    },
    ClassCase {
        label: "an ideographic space (U+3000)",
        character: '\u{3000}',
        in_the_name_classes: false,
        shown: "\u{3000}",
    },
    ClassCase {
        label: "a letter outside ASCII (U+00E9)",
        character: '\u{e9}',
        in_the_name_classes: false,
        shown: "\u{e9}",
    },
    ClassCase {
        label: "a digit outside ASCII (U+0660)",
        character: '\u{660}',
        in_the_name_classes: false,
        shown: "\u{660}",
    },
    ClassCase {
        label: "a character no class of the pattern admits",
        character: '#',
        in_the_name_classes: false,
        shown: "#",
    },
];

impl ClassCase {
    /// A change set name carrying this character between two letters.
    fn name(&self) -> String {
        format!("a{}b", self.character)
    }

    /// The `ValidationException$Message` refusing [`ClassCase::name`], as this service
    /// states one: the member's sentence in brackets, quoting the value and the syntax it
    /// had to satisfy.
    fn refusal(&self) -> String {
        format!(
            "[Requested change set name 'a{}b' is invalid. It should match with \
             {CHANGE_SET_NAME_PATTERN}.]",
            self.shown
        )
    }
}

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw)
    }

    /// The `Message` of a refusal, under either casing a protocol spells it.
    fn message(&self) -> String {
        self.body
            .pointer("/Message")
            .or_else(|| self.body.pointer("/message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The string at `pointer`, or the empty string.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The array at `pointer`, or an empty one.
    fn list(&self, pointer: &str) -> Vec<Value> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// A one-change `StartChangeSet` body creating a product titled `title`, carrying `name`
/// as its `ChangeSetName` when one is given.
fn start_body(name: Option<&str>, title: &str) -> Value {
    let mut body = json!({
        "Catalog": CATALOG,
        "ChangeSet": [{
            "ChangeType": "CreateProduct",
            "Entity": {"Type": "AmiProduct@1.0"},
            "DetailsDocument": {PRODUCT_TITLE: title},
        }],
    });
    if let Some(name) = name {
        body["ChangeSetName"] = json!(name);
    }
    body
}

async fn start_change_set(router: &MultiServiceRouter, body: Value) -> Answer {
    call(router, "POST", "/StartChangeSet", Some(body)).await
}

async fn describe_change_set(router: &MultiServiceRouter, id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/DescribeChangeSet?catalog={CATALOG}&changeSetId={id}"),
        None,
    )
    .await
}

/// `ListChangeSets` filtered on one `ChangeSetName`.
async fn list_by_name(router: &MultiServiceRouter, name: &str) -> Answer {
    call(
        router,
        "POST",
        "/ListChangeSets",
        Some(json!({
            "Catalog": CATALOG,
            "FilterList": [{"Name": CHANGE_SET_NAME_FILTER, "ValueList": [name]}],
        })),
    )
    .await
}

/// Read change set `id` until the clock has carried it to a terminal status, and answer the
/// status it reached. The wait is for the CONDITION, bounded by a deadline generous enough
/// for a loaded machine.
async fn poll_until_terminal(router: &MultiServiceRouter, id: &str) -> String {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let status = describe_change_set(router, id).await.text("/Status");
        if ["SUCCEEDED", "FAILED", "CANCELLED"].contains(&status.as_str()) {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "change set {id} must reach a terminal status, last reported {status:?}"
        );
        std::thread::sleep(POLL_PAUSE);
    }
}

/// A `ChangeSetName` is judged by the ASCII reading of BOTH shorthand classes of the
/// pattern the refusal quotes: a name of word characters, ASCII whitespace and the listed
/// punctuation is accepted and reported back, and a name carrying any other character — a
/// separator a Unicode reading of `\s` would admit, a letter or digit outside ASCII, or a
/// character no class admits — is refused with the modelled `ValidationException`.
#[tokio::test]
async fn a_change_set_name_is_judged_by_the_ascii_shorthand_classes() {
    let router = emulator();
    for case in CLASS_CASES {
        let label = case.label;
        let name = case.name();
        let started = start_change_set(&router, start_body(Some(&name), "titled")).await;
        if !case.in_the_name_classes {
            assert_eq!(
                (started.status, started.error_code()),
                (422, "ValidationException"),
                "case {label:?}: a name carrying it is outside the published pattern, so \
                 StartChangeSet must answer 422 ValidationException, got {} {:?} with {:?}",
                started.status,
                started.error_code(),
                started.body
            );
            assert_eq!(
                started.message(),
                case.refusal(),
                "case {label:?}: the refusal must quote the name and the syntax it had to \
                 satisfy, got {:?}",
                started.body
            );
            continue;
        }

        assert_eq!(
            started.status,
            200,
            "case {label:?}: a name inside the published pattern must be accepted, got {} \
             with {:?}",
            started.status,
            started.body
        );
        let id = started.text("/ChangeSetId");
        let described = describe_change_set(&router, &id).await;
        assert_eq!(
            described.text("/ChangeSetName"),
            name,
            "case {label:?}: the accepted name must be the name reported, got {:?}",
            described.body
        );
    }
}

/// Whether `c` terminates a line: the characters a single-line `^(.)+$` excludes.
///
/// A `Filter$ValueList` entry targets a shape declaring that pattern of its own
/// (`smithy_query(query="shape", shape="Filter")`), so a value carrying one of these is
/// refused for THAT member's own form before the filter's value form is read — a different
/// member and a different rule, which the filter rows below therefore leave out.
fn ends_a_line(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// The `ChangeSetName` filter of `ListChangeSets` takes its values in the same form: a
/// value inside the published pattern selects the change set holding it, and a value
/// outside it is refused with the same `ValidationException` the member itself answers.
#[tokio::test]
async fn the_change_set_name_filter_takes_the_same_form() {
    let router = emulator();
    for case in CLASS_CASES {
        if ends_a_line(case.character) {
            continue;
        }
        let label = case.label;
        let name = case.name();
        if !case.in_the_name_classes {
            let listed = list_by_name(&router, &name).await;
            assert_eq!(
                (listed.status, listed.error_code()),
                (422, "ValidationException"),
                "case {label:?}: a filter value outside the published pattern must be \
                 refused 422 ValidationException, got {} {:?} with {:?}",
                listed.status,
                listed.error_code(),
                listed.body
            );
            assert_eq!(
                listed.message(),
                case.refusal(),
                "case {label:?}: the filter refusal must be the one the member answers, \
                 got {:?}",
                listed.body
            );
            continue;
        }

        let started = start_change_set(&router, start_body(Some(&name), "titled")).await;
        assert_eq!(
            started.status, 200,
            "case {label:?}: the fixture's change set must start, got {} with {:?}",
            started.status, started.body
        );
        let id = started.text("/ChangeSetId");
        let listed = list_by_name(&router, &name).await;
        let selected: Vec<String> = listed
            .list("/ChangeSetSummaryList")
            .iter()
            .map(|item| item["ChangeSetId"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            (listed.status, &selected),
            (200, &vec![id.clone()]),
            "case {label:?}: the filter must select the change set holding the name, got {} \
             with {:?}",
            listed.status,
            listed.body
        );
    }
}

/// One details row: the title a change submits, and whether the entity name's own pattern
/// admits it.
struct TitleCase {
    /// What this row exercises, named in every assertion it makes.
    label: &'static str,
    /// The `ProductTitle` the change carries.
    title: &'static str,
    /// Whether `EntityNameString`'s `^\S+[\S\s]*$` admits it: its first character has to be
    /// a `\S`, the complement of the ASCII `\s` class — so a leading separator outside that
    /// class is admitted and a leading ASCII whitespace character is not.
    admitted: bool,
}

/// The titles the name pattern is read over: a leading separator from each place outside
/// ASCII that the Unicode `White_Space` property draws from, a leading letter outside
/// ASCII, an ordinary title, and the ASCII whitespace characters `\s` itself names.
const TITLE_CASES: &[TitleCase] = &[
    TitleCase { label: "an ordinary title", title: "a title", admitted: true },
    TitleCase {
        label: "a title beginning with a no-break space (U+00A0)",
        title: "\u{a0}title",
        admitted: true,
    },
    TitleCase {
        label: "a title beginning with a narrow no-break space (U+202F)",
        title: "\u{202f}title",
        admitted: true,
    },
    TitleCase {
        label: "a title beginning with an ideographic space (U+3000)",
        title: "\u{3000}title",
        admitted: true,
    },
    TitleCase {
        label: "a title beginning with an ogham space mark (U+1680)",
        title: "\u{1680}title",
        admitted: true,
    },
    TitleCase {
        label: "a title beginning with a letter outside ASCII (U+00E9)",
        title: "\u{e9}title",
        admitted: true,
    },
    TitleCase {
        label: "a title beginning with a space",
        title: " title",
        admitted: false,
    },
    TitleCase {
        label: "a title beginning with a horizontal tab",
        title: "\ttitle",
        admitted: false,
    },
    TitleCase {
        label: "a title beginning with a vertical tab",
        title: "\u{b}title",
        admitted: false,
    },
    TitleCase {
        label: "a title beginning with a form feed",
        title: "\u{c}title",
        admitted: false,
    },
];

/// An entity NAME is judged by the same reading from the other side: its pattern asks for a
/// first character outside the `\s` class, so a title beginning with a separator that class
/// does not name is applied and reported as the entity's name, and a title beginning with a
/// character it does name fails its change set with the member's `INVALID_VALUE`.
#[tokio::test]
async fn an_entity_name_is_judged_by_the_complement_of_the_same_class() {
    let router = emulator();
    // Every row's change set is started first and read afterwards, so the whole table
    // waits once for the clock to carry the runs to their end.
    let mut started: Vec<(&TitleCase, String)> = Vec::with_capacity(TITLE_CASES.len());
    for case in TITLE_CASES {
        let answer = start_change_set(&router, start_body(None, case.title)).await;
        assert_eq!(
            answer.status,
            200,
            "case {:?}: a title only applying can judge must be accepted, got {} with {:?}",
            case.label,
            answer.status,
            answer.body
        );
        started.push((case, answer.text("/ChangeSetId")));
    }

    for (case, id) in &started {
        let label = case.label;
        let status = poll_until_terminal(&router, id).await;
        if !case.admitted {
            assert_eq!(
                status, "FAILED",
                "case {label:?}: a title outside the name's pattern must fail its change \
                 set, got {status:?}"
            );
            let described = describe_change_set(&router, id).await;
            let errors = described
                .list("/ChangeSet")
                .first()
                .map(|change| {
                    change["ErrorDetailList"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                })
                .unwrap_or_default();
            let codes: Vec<String> = errors
                .iter()
                .map(|error| error["ErrorCode"].as_str().unwrap_or_default().to_string())
                .collect();
            assert_eq!(
                codes,
                vec![INVALID_VALUE.to_string()],
                "case {label:?}: the change must report the one defect it carries, got {:?}",
                described.body
            );
            let message = errors[0]["ErrorMessage"].as_str().unwrap_or_default();
            assert!(
                message.starts_with(&format!("Details.{PRODUCT_TITLE} accepts ")),
                "case {label:?}: the defect must name the member it is about, got {:?}",
                errors[0]
            );
            continue;
        }

        assert_eq!(
            status, "SUCCEEDED",
            "case {label:?}: a title the name's pattern admits must apply, got {status:?}"
        );
        let listed = call(
            &router,
            "POST",
            "/ListEntities",
            Some(json!({
                "Catalog": CATALOG,
                "EntityType": "AmiProduct",
                "EntityTypeFilters": {
                    "AmiProductFilters": {PRODUCT_TITLE: {"ValueList": [case.title]}},
                },
            })),
        )
        .await;
        let names: Vec<String> = listed
            .list("/EntitySummaryList")
            .iter()
            .map(|item| item["Name"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            (listed.status, &names),
            (200, &vec![case.title.to_string()]),
            "case {label:?}: the applied entity must report the submitted title as its \
             name, got {} with {:?}",
            listed.status,
            listed.body
        );
    }
}
