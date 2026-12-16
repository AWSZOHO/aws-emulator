// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FOREIGN-FUNCTION interface of the standard library a `python3.x`
//! function's run is given: `CreateFunction` then `Invoke` (`POST
//! /2015-03-31/functions/{FunctionName}/invocations`) over the router.
//!
//! The rule under test: a `python3.x` runtime presents the standard library of the runtime it
//! advertises, so a handler whose module body says `import ctypes` imports cleanly — and what
//! it then calls is performed by the C library of the execution environment, over that
//! environment's own address space. A library the environment does not have is reported as a
//! loader reports one it cannot open, and a symbol it does not export as the lookup failure it
//! is.
//!
//! Every row drives real HTTP requests through the router, and the rows differ along what the
//! rule generalises over: which function of the library is called, how its parameters and its
//! return value are declared, the length and the encoding of the bytes handed over, which
//! character class is asked about, which numeric base a conversion reads, whether a conversion
//! overflows, how a structure is laid out, and which library a name resolves to.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ACTIVATION_DELAY;
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::invoke_request_id::{is_host_bound, one_invocation_stream_at_a_time};
use crate::node_invoke_run::package;

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// A SigV4 credential scope naming this service's signing name (`lambda`) in `us-east-1`.
/// Nothing in it is verified: the harness turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// How long past a due instant this suite waits before calling. The transition is owed by the
/// CLOCK, so nothing here sleeps on the emulator's behalf.
const SLACK: Duration = Duration::from_millis(150);

/// The `Timeout` every function this suite creates carries, in seconds. Nothing here is about a
/// deadline, so it is given generous room.
const FUNCTION_TIMEOUT_SECONDS: i32 = 600;

/// How many times a case re-drives its invocation while the answer reports one of this test
/// binary's own host bounds rather than a run.
const HOST_BOUND_ATTEMPTS: usize = 6;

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

/// Create a `python3.12` function whose package holds `source` as `lambda_function.py`, and
/// wait out the provisioning window the create documents.
async fn create_function(router: &MultiServiceRouter, name: &str, source: &str) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "lambda_function.handler",
            "Timeout": FUNCTION_TIMEOUT_SECONDS,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(&[("lambda_function.py", source)])),
            },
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

/// `Invoke` on `name` with `event`, re-driven while the answer reports a bound this whole test
/// binary shares rather than a run.
async fn invoke(router: &MultiServiceRouter, name: &str, event: &Value) -> Answer {
    let mut answered = invoke_once(router, name, event).await;
    for _ in 1..HOST_BOUND_ATTEMPTS {
        if !is_host_bound(answered.status, &answered.text()) {
            break;
        }
        answered = invoke_once(router, name, event).await;
    }
    answered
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

/// What one case of the probe answered, or `None` when the run was ended by a bound this whole
/// test binary shares rather than by anything the case asked for.
async fn answered(
    router: &MultiServiceRouter,
    name: &str,
    case: &str,
    event: &Value,
) -> Option<Value> {
    let answer = invoke(router, name, event).await;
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
        "case {case}: the handler's module imports ctypes in its body and the handler catches \
         each refusal itself, so the invocation carries no function error, got {failure:?} with \
         {}",
        answer.text()
    );
    Some(answer.json())
}

/// The whole rule, driven END TO END: ONE real `CreateFunction` whose handler module BODY
/// imports `ctypes` — which is where the recorded symptom failed, an absent extension module
/// failing the whole package's import — and real `Invoke` requests over the router, which the
/// tables below read.
#[tokio::test]
async fn the_python_runtime_calls_the_c_library_of_its_execution_environment() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let probe = "probe-ctypes-c-library";
    create_function(&router, probe, PROBE_SOURCE).await;
    let mut read = the_string_functions_read_the_bytes_the_caller_stored(&router, probe).await;
    read += a_buffer_is_written_through_by_the_call(&router, probe).await;
    read += the_character_classes_are_the_c_locales(&router, probe).await;
    read += a_conversion_reads_the_base_it_is_given(&router, probe).await;
    read += the_mathematics_functions_answer_their_own_results(&router, probe).await;
    read += a_type_is_laid_out_as_this_data_model_lays_it_out(&router, probe).await;
    read += the_library_is_the_environments_own(&router, probe).await;
    assert!(
        read > 0,
        "expected at least one case of the tables above to be answered by a run, got {read}: \
         every invocation reported a bound this whole test binary shares, so nothing of the rule \
         was read"
    );
}

/// The STRING functions, which is the recorded shape and its generalisation: the length a call
/// answers is the length of the bytes the caller stored, whatever those bytes are, and a
/// comparison orders two of them.
///
/// Source of each expected value: the C standard's `strlen`, `strcmp`, `strncmp` and POSIX's
/// `strcasecmp`. The rows differ along the LENGTH and the ENCODING of the bytes — the recorded
/// case is the five-byte one — and along where two strings first differ.
///
/// Answers how many cases a run answered.
async fn the_string_functions_read_the_bytes_the_caller_stored(
    router: &MultiServiceRouter,
    probe: &str,
) -> usize {
    // (the case, the text, how many bytes of it there are)
    let long_text = "a".repeat(100);
    let lengths: Vec<(&str, String, i64)> = vec![
        ("an empty string", String::new(), 0),
        ("the recorded five-byte string", "hello".to_string(), 5),
        ("a single character", "x".to_string(), 1),
        ("a string of a hundred bytes", long_text, 100),
        ("a character outside ASCII, two bytes of UTF-8", "é".to_string(), 2),
        ("a character outside the basic plane, four bytes", "𝄞".to_string(), 4),
        (
            "a string whose characters are not all one width",
            "héllo".to_string(),
            6,
        ),
    ];
    // (the case, the left string, the right string, the sign `strcmp` answers)
    let comparisons: &[(&str, &str, &str, i64)] = &[
        ("two equal strings", "abc", "abc", 0),
        ("a string ordered before another", "abc", "abd", -1),
        ("a string ordered after another", "abd", "abc", 1),
        ("a prefix of the other", "ab", "abc", -1),
        ("the same letters in another case", "ABC", "abc", -1),
        ("two empty strings", "", "", 0),
    ];
    let case = "the string functions of the library";
    let event = json!({
        "case": "strings",
        "texts": lengths.iter().map(|(_, text, _)| text.as_str()).collect::<Vec<&str>>(),
        "pairs": comparisons
            .iter()
            .map(|(_, left, right, _)| json!([left, right]))
            .collect::<Vec<Value>>(),
    });
    let Some(document) = answered(router, probe, case, &event).await else {
        return 0;
    };
    let answers = array(&document, "lengths");
    assert_eq!(
        answers.len(),
        lengths.len(),
        "case {case}: expected one length per row, got {document}"
    );
    for (index, (row, _text, expected)) in lengths.iter().enumerate() {
        let actual = answers.get(index).and_then(Value::as_i64);
        assert_eq!(
            actual,
            Some(*expected),
            "case {row}: expected strlen to answer {expected}, got {actual:?} in {document}"
        );
    }
    let signs = array(&document, "order");
    assert_eq!(
        signs.len(),
        comparisons.len(),
        "case {case}: expected one comparison per row, got {document}"
    );
    for (index, (row, _left, _right, expected)) in comparisons.iter().enumerate() {
        let actual = signs.get(index).and_then(Value::as_i64);
        assert_eq!(
            actual,
            Some(*expected),
            "case {row}: expected strcmp to order them {expected}, got {actual:?} in {document}"
        );
    }
    // The bounded and the case-insensitive comparisons of the same pair, which differ from the
    // plain one exactly where the bound and the case fall.
    for (member, expected) in [
        ("prefix_compare", json!(0)),
        ("case_compare", json!(0)),
        ("found", json!(2)),
        ("missing", json!(-1)),
    ] {
        let actual = document.get(member).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case} {member}: expected {expected}, got {actual} in {document}"
        );
    }
    1
}

/// A call that WRITES: the buffer the caller allocated carries what the function put there, and
/// the pointer it answers reads back as the string it points at.
///
/// Source of each expected value: the C standard's `strcpy`, `strcat`, `memmove` and `memset`.
///
/// Answers how many cases a run answered.
async fn a_buffer_is_written_through_by_the_call(
    router: &MultiServiceRouter,
    probe: &str,
) -> usize {
    let case = "a buffer the call writes through";
    let Some(document) = answered(router, probe, case, &json!({"case": "buffers"})).await else {
        return 0;
    };
    for (member, expected) in [
        // `strcpy` into a buffer the handler allocated, then `strcat` onto the end of it.
        ("copied", json!("abc")),
        ("joined", json!("abcdef")),
        // ... and the pointer `strcat` answered, read back through its declared return type.
        ("returned", json!("abcdef")),
        // `memmove` into another buffer, and `memset` over its first bytes.
        ("moved", json!("xyz")),
        ("filled", json!("AAA")),
        // The whole block, padding included, which is what a byte array's raw bytes are.
        ("raw_length", json!(16)),
        // A block taken from the allocator, written through and read back, then given back.
        ("allocated", json!("in the heap")),
        ("grown", json!("in the heap, and larger")),
        ("freed", json!(true)),
        // The clocks write their own reading into the caller's block: the seconds, and a
        // sub-second part inside the unit each of them reports it in.
        ("wall_clock_written", json!(true)),
        ("wall_clock_microseconds", json!(true)),
        ("monotonic_nanoseconds", json!(true)),
        // A clock this environment has none of is the refusal POSIX states, not a reading.
        ("unknown_clock", json!(-1)),
    ] {
        let actual = document.get(member).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case} {member}: expected {expected}, got {actual} in {document}"
        );
    }
    1
}

/// The CHARACTER CLASSES, which a C program asks the library about one byte at a time.
///
/// Source of each expected value: the C standard's `<ctype.h>` in the C locale, which is the
/// locale a program starts in — so the classification is of the ASCII range alone and a byte
/// above it is in no class. The rows name a byte of each class, including ones the report this
/// rule came from does not cite.
///
/// Answers how many cases a run answered.
async fn the_character_classes_are_the_c_locales(
    router: &MultiServiceRouter,
    probe: &str,
) -> usize {
    // (the case, the byte, [isalpha, isdigit, isspace, ispunct, isxdigit], tolower, toupper)
    let cases: &[(&str, u32, [i64; 5], u32, u32)] = &[
        ("a lower-case letter", b'a' as u32, [1, 0, 0, 0, 1], b'a' as u32, b'A' as u32),
        ("an upper-case letter", b'Z' as u32, [1, 0, 0, 0, 0], b'z' as u32, b'Z' as u32),
        ("a digit", b'5' as u32, [0, 1, 0, 0, 1], b'5' as u32, b'5' as u32),
        ("a space", b' ' as u32, [0, 0, 1, 0, 0], b' ' as u32, b' ' as u32),
        ("a tab", 9, [0, 0, 1, 0, 0], 9, 9),
        ("a punctuation mark", b'#' as u32, [0, 0, 0, 1, 0], b'#' as u32, b'#' as u32),
        ("a hexadecimal letter", b'F' as u32, [1, 0, 0, 0, 1], b'f' as u32, b'F' as u32),
        ("a control byte", 0, [0, 0, 0, 0, 0], 0, 0),
        // A byte above the ASCII range is in no class of the C locale, which is what tells that
        // locale apart from the language's own Unicode classification.
        ("a byte above the ASCII range", 0xE9, [0, 0, 0, 0, 0], 0xE9, 0xE9),
    ];
    let case = "the character classes of the C locale";
    let event = json!({
        "case": "classify",
        "bytes": cases.iter().map(|(_, byte, _, _, _)| *byte).collect::<Vec<u32>>(),
    });
    let Some(document) = answered(router, probe, case, &event).await else {
        return 0;
    };
    let answers = array(&document, "answers");
    assert_eq!(
        answers.len(),
        cases.len(),
        "case {case}: expected one answer per row, got {document}"
    );
    for (index, (row, _byte, classes, lower, upper)) in cases.iter().enumerate() {
        let answer = answers.get(index).cloned().unwrap_or(Value::Null);
        let expected = json!({
            "classes": classes.to_vec(),
            "lower": lower,
            "upper": upper,
        });
        assert_eq!(
            answer, expected,
            "case {row}: expected {expected}, got {answer}"
        );
    }
    1
}

/// A CONVERSION, which reads a number out of the bytes a caller stored: the base it is told to
/// read, where it stopped, and the range error it reports.
///
/// Source of each expected value: the C standard's `strtol` (base 0 reads the prefix, `endptr`
/// is where the conversion stopped, a value outside the type saturates and sets `ERANGE`),
/// `atoi` and `strtod`.
///
/// Answers how many cases a run answered.
async fn a_conversion_reads_the_base_it_is_given(
    router: &MultiServiceRouter,
    probe: &str,
) -> usize {
    // (the case, the text, the base, the value, what was left unread, whether ERANGE was set)
    let cases: &[(&str, &str, i64, i64, &str, bool)] = &[
        ("a decimal number", "42", 10, 42, "", false),
        ("a decimal number with leading space and a sign", "  -42", 10, -42, "", false),
        ("a number followed by other text", "123rest", 10, 123, "rest", false),
        ("hexadecimal digits in base sixteen", "ff", 16, 255, "", false),
        ("a prefixed number read in the base it names", "0x1f", 0, 31, "", false),
        ("an octal number read the same way", "0755", 0, 493, "", false),
        ("binary digits in base two", "1011", 2, 11, "", false),
        ("nothing numeric at all", "zzz", 10, 0, "zzz", false),
        (
            "a number past the width of the type",
            "99999999999999999999999",
            10,
            i64::MAX,
            "",
            true,
        ),
    ];
    let case = "a conversion of stored bytes to a number";
    let event = json!({
        "case": "convert",
        "numbers": cases
            .iter()
            .map(|(_, text, base, _, _, _)| json!({"text": text, "base": base}))
            .collect::<Vec<Value>>(),
    });
    let Some(document) = answered(router, probe, case, &event).await else {
        return 0;
    };
    let answers = array(&document, "answers");
    assert_eq!(
        answers.len(),
        cases.len(),
        "case {case}: expected one answer per row, got {document}"
    );
    for (index, (row, _text, _base, value, rest, ranged)) in cases.iter().enumerate() {
        let answer = answers.get(index).cloned().unwrap_or(Value::Null);
        let expected = json!({"value": value, "rest": rest, "ranged": ranged});
        assert_eq!(
            answer, expected,
            "case {row}: expected {expected}, got {answer}"
        );
    }
    for (member, expected) in [
        ("atoi", json!(-42)),
        ("atoi_trailing", json!(7)),
        ("strtod", json!(350.0)),
        ("strtod_rest", json!("xyz")),
    ] {
        let actual = document.get(member).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case} {member}: expected {expected}, got {actual} in {document}"
        );
    }
    1
}

/// The MATHEMATICS functions, which is the other library a program resolves: a declared
/// floating-point return really is one, and a domain error is reported as the standard states.
///
/// Source of each expected value: the C standard's `<math.h>`.
///
/// Answers how many cases a run answered.
async fn the_mathematics_functions_answer_their_own_results(
    router: &MultiServiceRouter,
    probe: &str,
) -> usize {
    let case = "the mathematics functions of the library";
    let Some(document) = answered(router, probe, case, &json!({"case": "maths"})).await else {
        return 0;
    };
    // (the member, the value it must carry)
    for (member, expected) in [
        ("sqrt", 2.0_f64.sqrt()),
        ("pow", 1024.0),
        ("fabs", 3.5),
        ("floor", 2.0),
        ("ceil", 3.0),
        ("hypot", 5.0),
    ] {
        let actual = document.get(member).and_then(Value::as_f64);
        assert!(
            actual.is_some_and(|held| (held - expected).abs() < 1e-9),
            "case {case} {member}: expected {expected}, got {actual:?} in {document}"
        );
    }
    for (member, expected) in [
        // A square root of a negative number is a domain error, which C reports as EDOM and a
        // result that is not a number.
        ("domain_is_nan", json!(true)),
        ("domain_errno", json!(true)),
        // ... and the same call read through an integer return type is the truncation C makes.
        ("as_integer", json!(3)),
    ] {
        let actual = document.get(member).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case} {member}: expected {expected}, got {actual} in {document}"
        );
    }
    1
}

/// The LAYOUT of a type, which is what a binding has to agree with C about: the size of each
/// scalar, the offsets a structure puts its members at, the size a union is, and the pointer
/// arithmetic that reads them back.
///
/// Source of each expected value: the data model of this execution environment — the
/// instruction set architectures a function's `Architectures` may name are 64-bit, where
/// `char` is 1, `short` 2, `int` 4, `long`, `size_t`, a pointer and `double` 8 and `wchar_t` 4
/// — and the C alignment rules a structure's members are placed by.
///
/// Answers how many cases a run answered.
async fn a_type_is_laid_out_as_this_data_model_lays_it_out(
    router: &MultiServiceRouter,
    probe: &str,
) -> usize {
    let case = "the layout of the types";
    let Some(document) = answered(router, probe, case, &json!({"case": "layout"})).await else {
        return 0;
    };
    // (the type, how many bytes it is)
    for (member, expected) in [
        ("c_char", 1),
        ("c_bool", 1),
        ("c_byte", 1),
        ("c_short", 2),
        ("c_int", 4),
        ("c_uint", 4),
        ("c_long", 8),
        ("c_longlong", 8),
        ("c_size_t", 8),
        ("c_float", 4),
        ("c_double", 8),
        // The widest floating-point type keeps the size and the alignment the 64-bit ABIs of
        // this environment's architectures give a `long double`.
        ("c_longdouble", 16),
        ("c_void_p", 8),
        ("c_char_p", 8),
        ("c_wchar", 4),
        // An array is its item type as many times over, and a structure pads each member up to
        // its own alignment and the whole up to the widest of them.
        ("array", 40),
        ("structure", 24),
        ("packed", 13),
        ("union", 8),
    ] {
        let actual = document.get(member).and_then(Value::as_i64);
        assert_eq!(
            actual,
            Some(expected),
            "case {case} {member}: expected {expected} bytes, got {actual:?} in {document}"
        );
    }
    let offsets = document.get("offsets").cloned().unwrap_or(Value::Null);
    assert_eq!(
        offsets,
        json!([0, 8, 16]),
        "case {case} offsets: expected each member at its own aligned offset, got {offsets} in \
         {document}"
    );
    for (member, expected) in [
        // A structure read back through its own members, through a pointer to it, and through a
        // pointer to its first member — the same bytes, three ways.
        ("members", json!([3, 7])),
        ("through_pointer", json!(7)),
        ("through_cast", json!(7)),
        ("same_address", json!(true)),
        // An array ordered by the caller's OWN comparison function, which the library calls
        // back into — and then searched with the same function over the ordered block.
        ("sorted", json!([1, 2, 3, 4, 5])),
        ("descending", json!([5, 4, 3, 2, 1])),
        ("found_index", json!(3)),
        ("search_missing", json!(true)),
        // A function pointer holds a block of the address space while it lives and gives it
        // back with itself, so making and dropping a run of them leaves no block behind.
        ("reclaimed", json!(true)),
    ] {
        let actual = document.get(member).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case} {member}: expected {expected}, got {actual} in {document}"
        );
    }
    1
}

/// WHICH library a name resolves to: the ones this execution environment has answer their own
/// symbols, a symbol none of them exports is the lookup failure it is, and a shared object this
/// environment does not have is reported as a loader reports one it cannot open.
///
/// Source of each expected value: the sonames a Linux C library goes by (`libc.so.6`,
/// `libm.so.6`), `ctypes.util.find_library`, and the error a loader reports for an object it
/// cannot open.
///
/// Answers how many cases a run answered.
async fn the_library_is_the_environments_own(router: &MultiServiceRouter, probe: &str) -> usize {
    let case = "the libraries this environment has";
    let Some(document) = answered(router, probe, case, &json!({"case": "libraries"})).await else {
        return 0;
    };
    for (member, expected) in [
        ("find_c", json!("libc.so.6")),
        ("find_m", json!("libm.so.6")),
        ("find_unknown", Value::Null),
        // The C library by its soname answers its own symbols, and the mathematics library
        // answers its own and not the C library's.
        ("by_soname", json!(5)),
        ("by_loader", json!(5)),
        ("math_symbol", json!(4.0)),
        ("math_has_no_strlen", json!("AttributeError")),
        ("no_such_symbol", json!("AttributeError")),
        // A shared object this environment does not have is not loaded, however it is named.
        ("absent_object", json!("OSError")),
        ("absent_in_layer", json!("OSError")),
        ("absent_message", json!(true)),
    ] {
        let actual = document.get(member).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case} {member}: expected {expected}, got {actual} in {document}"
        );
    }
    1
}

/// One member of an answer, as the array it is.
fn array(document: &Value, member: &str) -> Vec<Value> {
    document
        .get(member)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The probe every table drives: its module BODY imports `ctypes` — the recorded symptom is
/// that import failing — and its handler answers what the case the event names called.
const PROBE_SOURCE: &str = r#"
import ctypes
import gc
from ctypes import (
    CDLL,
    CFUNCTYPE,
    POINTER,
    Structure,
    Union,
    addressof,
    byref,
    c_char,
    c_char_p,
    c_double,
    c_int,
    c_size_t,
    c_void_p,
    cast,
    cdll,
    create_string_buffer,
    get_errno,
    memmove,
    memset,
    pointer,
    set_errno,
    sizeof,
    string_at,
)
from ctypes.util import find_library

# The module above was imported by this module's BODY, so a handler that runs at all is a clean
# import of it.
_IMPORTED = True

_LIBC = CDLL(None)


def _declared(name, restype, argtypes):
    """One function of the library, with the parameters and the return type it is called by."""
    function = getattr(_LIBC, name)
    function.restype = restype
    function.argtypes = argtypes
    return function


def _strings(event):
    strlen = _declared("strlen", c_size_t, [c_char_p])
    strcmp = _declared("strcmp", c_int, [c_char_p, c_char_p])
    strncmp = _declared("strncmp", c_int, [c_char_p, c_char_p, c_size_t])
    strcasecmp = _declared("strcasecmp", c_int, [c_char_p, c_char_p])
    strstr = _declared("strstr", c_void_p, [c_char_p, c_char_p])
    haystack = create_string_buffer(b"a needle in it")
    found = strstr(haystack, b"needle")
    return {
        "lengths": [strlen(text.encode("utf-8")) for text in event["texts"]],
        "order": [
            _sign(strcmp(left.encode("utf-8"), right.encode("utf-8")))
            for left, right in event["pairs"]
        ],
        "prefix_compare": _sign(strncmp(b"abc", b"abd", 2)),
        "case_compare": _sign(strcasecmp(b"ABC", b"abc")),
        "found": found - addressof(haystack),
        "missing": -1 if strstr(haystack, b"haystack") is None else 0,
    }


def _sign(value):
    if value < 0:
        return -1
    return 1 if value > 0 else 0


def _buffers(event):
    buffer = create_string_buffer(16)
    _LIBC.strcpy(buffer, b"abc")
    copied = buffer.value.decode()
    strcat = _declared("strcat", c_char_p, [c_char_p, c_char_p])
    returned = strcat(buffer, b"def")
    moved = create_string_buffer(8)
    memmove(moved, b"xyz\0", 4)
    filled = create_string_buffer(8)
    memset(filled, ord("A"), 3)
    malloc = _declared("malloc", c_void_p, [c_size_t])
    block = malloc(32)
    _LIBC.strcpy(c_void_p(block), b"in the heap")
    allocated = string_at(block).decode()
    realloc = _declared("realloc", c_void_p, [c_void_p, c_size_t])
    larger = realloc(block, 64)
    strcat(c_void_p(larger), b", and larger")
    grown = string_at(larger).decode()
    free = _declared("free", None, [c_void_p])
    freed = free(larger) is None
    # Two calls that write THROUGH a caller's buffer rather than into a string: the clocks,
    # whose seconds and sub-second parts land in the block the caller handed over.
    moment = (ctypes.c_long * 2)()
    _LIBC.gettimeofday(moment, None)
    monotonic = (ctypes.c_long * 2)()
    _LIBC.clock_gettime(1, monotonic)
    return {
        "copied": copied,
        "joined": buffer.value.decode(),
        "returned": returned.decode(),
        "moved": moved.value.decode(),
        "filled": filled.value.decode(),
        "raw_length": len(buffer.raw),
        "allocated": allocated,
        "grown": grown,
        "freed": freed,
        "wall_clock_written": moment[0] > 0,
        "wall_clock_microseconds": 0 <= moment[1] < 1000000,
        "monotonic_nanoseconds": 0 <= monotonic[1] < 1000000000,
        "unknown_clock": _LIBC.clock_gettime(99, monotonic),
    }


def _classify(event):
    answers = []
    for byte in event["bytes"]:
        answers.append(
            {
                "classes": [
                    1 if _LIBC.isalpha(byte) else 0,
                    1 if _LIBC.isdigit(byte) else 0,
                    1 if _LIBC.isspace(byte) else 0,
                    1 if _LIBC.ispunct(byte) else 0,
                    1 if _LIBC.isxdigit(byte) else 0,
                ],
                "lower": _LIBC.tolower(byte),
                "upper": _LIBC.toupper(byte),
            }
        )
    return {"answers": answers}


def _convert(event):
    strtol = _declared("strtol", ctypes.c_long, [c_char_p, POINTER(c_char_p), c_int])
    answers = []
    for asked in event["numbers"]:
        text = asked["text"].encode("utf-8")
        held = create_string_buffer(text)
        end = c_char_p()
        set_errno(0)
        value = strtol(held, byref(end), asked["base"])
        answers.append(
            {
                "value": value,
                "rest": (end.value or b"").decode(),
                "ranged": get_errno() == 34,
            }
        )
    atoi = _declared("atoi", c_int, [c_char_p])
    strtod = _declared("strtod", c_double, [c_char_p, POINTER(c_char_p)])
    rest = c_char_p()
    # The bytes stay in a buffer of the handler's own, so the pointer the conversion writes back
    # still points into something that is there after the call.
    decimal = create_string_buffer(b"3.5e2xyz")
    read = strtod(decimal, byref(rest))
    return {
        "answers": answers,
        "atoi": atoi(b"  -42abc"),
        "atoi_trailing": atoi(b"7 8 9"),
        "strtod": read,
        "strtod_rest": (rest.value or b"").decode(),
    }


def _maths(event):
    libm = CDLL("libm.so.6")
    sqrt = libm.sqrt
    sqrt.restype = c_double
    sqrt.argtypes = [c_double]
    power = _declared("pow", c_double, [c_double, c_double])
    fabs = _declared("fabs", c_double, [c_double])
    floor = _declared("floor", c_double, [c_double])
    ceil = _declared("ceil", c_double, [c_double])
    hypot = _declared("hypot", c_double, [c_double, c_double])
    set_errno(0)
    refused = sqrt(-1.0)
    domain_errno = get_errno() == 33
    truncating = libm["sqrt"]
    truncating.restype = c_int
    truncating.argtypes = [c_double]
    return {
        "sqrt": sqrt(2.0),
        "pow": power(2.0, 10.0),
        "fabs": fabs(-3.5),
        "floor": floor(2.7),
        "ceil": ceil(2.3),
        "hypot": hypot(3.0, 4.0),
        "domain_is_nan": refused != refused,
        "domain_errno": domain_errno,
        "as_integer": truncating(9.9),
    }


class _Point(Structure):
    _fields_ = [("x", c_int), ("y", c_int)]


class _Padded(Structure):
    _fields_ = [("first", c_int), ("second", c_double), ("third", c_char)]


class _Packed(Structure):
    _pack_ = 1
    _fields_ = [("first", c_int), ("second", c_double), ("third", c_char)]


class _Either(Union):
    _fields_ = [("number", c_double), ("bytes", c_char * 4)]


def _layout(event):
    point = _Point(3, 4)
    held = pointer(point)
    held.contents.y = 7
    first = cast(addressof(point), POINTER(c_int))
    values = (c_int * 5)(5, 3, 1, 4, 2)
    compare = CFUNCTYPE(c_int, POINTER(c_int), POINTER(c_int))
    ascending = compare(lambda a, b: a[0] - b[0])
    _LIBC.qsort(values, len(values), sizeof(c_int), ascending)
    ordered = list(values)
    # ... and the halving search over the ordered block, which calls the same comparison
    # function back.
    search = _LIBC["bsearch"]
    search.restype = c_void_p
    located = search(byref(c_int(4)), values, len(values), sizeof(c_int), ascending)
    absent = search(byref(c_int(42)), values, len(values), sizeof(c_int), ascending)
    _LIBC.qsort(values, len(values), sizeof(c_int), compare(lambda a, b: b[0] - a[0]))
    # Function pointers are the caller's own: a block of the address space stands for each one
    # while it lives, and goes back with it, so a handler that makes and drops them leaves the
    # address space as it found it.
    blocks = len(ctypes._LIVE)
    for _ in range(64):
        compare(lambda a, b: 0)
    gc.collect()
    reclaimed = len(ctypes._LIVE) <= blocks
    return {
        "c_char": sizeof(c_char),
        "c_bool": sizeof(ctypes.c_bool),
        "c_byte": sizeof(ctypes.c_byte),
        "c_short": sizeof(ctypes.c_short),
        "c_int": sizeof(c_int),
        "c_uint": sizeof(ctypes.c_uint),
        "c_long": sizeof(ctypes.c_long),
        "c_longlong": sizeof(ctypes.c_longlong),
        "c_size_t": sizeof(c_size_t),
        "c_float": sizeof(ctypes.c_float),
        "c_double": sizeof(c_double),
        "c_longdouble": sizeof(ctypes.c_longdouble),
        "c_void_p": sizeof(c_void_p),
        "c_char_p": sizeof(c_char_p),
        "c_wchar": sizeof(ctypes.c_wchar),
        "array": sizeof(c_double * 5),
        "structure": sizeof(_Padded),
        "offsets": [
            _Padded.first._offset,
            _Padded.second._offset,
            _Padded.third._offset,
        ],
        "packed": sizeof(_Packed),
        "union": sizeof(_Either),
        "members": [point.x, point.y],
        "through_pointer": held.contents.y,
        "through_cast": first[1],
        "same_address": addressof(point) == addressof(held.contents),
        "sorted": ordered,
        "descending": list(values),
        "found_index": (located - addressof(values)) // sizeof(c_int),
        "search_missing": absent is None,
        "reclaimed": reclaimed,
    }

def _libraries(event):
    by_soname = CDLL("libc.so.6")
    strlen = by_soname.strlen
    strlen.restype = c_size_t
    strlen.argtypes = [c_char_p]
    loaded = cdll.LoadLibrary(find_library("c"))
    loaded.strlen.restype = c_size_t
    loaded.strlen.argtypes = [c_char_p]
    libm = CDLL("libm.so.6")
    libm.sqrt.restype = c_double
    libm.sqrt.argtypes = [c_double]
    return {
        "find_c": find_library("c"),
        "find_m": find_library("m"),
        "find_unknown": find_library("notalibrary"),
        "by_soname": strlen(b"hello"),
        "by_loader": loaded.strlen(b"hello"),
        "math_symbol": libm.sqrt(16.0),
        "math_has_no_strlen": _refused(lambda: libm.strlen),
        "no_such_symbol": _refused(lambda: _LIBC.not_a_libc_function),
        "absent_object": _refused(lambda: CDLL("/usr/lib/libnothing.so.1")),
        "absent_in_layer": _refused(lambda: CDLL("/opt/lib/libshipped.so")),
        "absent_message": "cannot open shared object file" in _message(
            lambda: CDLL("/usr/lib/libnothing.so.1")
        ),
    }


def _refused(work):
    """The class of the refusal ``work`` raises, or an empty name when it raises nothing."""
    try:
        work()
    except Exception as error:
        return type(error).__name__
    return ""


def _message(work):
    try:
        work()
    except Exception as error:
        return str(error)
    return ""


_CASES = {
    "strings": _strings,
    "buffers": _buffers,
    "classify": _classify,
    "convert": _convert,
    "maths": _maths,
    "layout": _layout,
    "libraries": _libraries,
}


def handler(event, context):
    case = (event or {}).get("case")
    answer = _CASES.get(case)
    if answer is None:
        raise AssertionError("the event named no case: %r" % (case,))
    return answer(event or {})
"#;
