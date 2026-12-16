Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.simpledbv2#SimpleDBv2
Issue-Commit: e0abba8c2af6ad6da0312091d64e024d0d901d21

# s3KeyPrefix is screened with Unicode char::is_control while the crate's own rule and the refusal it hands the caller both say ASCII control characters

_Filed: 2026-12-12T10:42:38Z_
_Operation: StartDomainExport | Class: validation_

> _Note: this issue was identified against the code base at commit `e0abba8c2af6ad6da0312091d64e024d0d901d21`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartDomainExport` screens the caller's `s3KeyPrefix` through `crate::state::s3_key_prefix_rejection`. That helper documents its rule as "an ASCII control character cannot travel in an object key at all", and the sentence it hands the caller states the requirement as "free of ASCII control characters, which an object key cannot carry". The code under those two statements does not test for an ASCII control character: it tests `char::is_control`, which is true for every Unicode control character, including the C1 block (U+0080..U+009F, e.g. U+0085 NEL) that is not ASCII at all.

So a prefix whose only unusual character is a non-ASCII control character is refused with `InvalidParameterValueException`, and the `message` the refusal carries states a requirement the submitted value SATISFIES: the value holds no ASCII control character, does not start with '/', and carries no '.' or '..' path element — i.e. the sentence names no clause the prefix actually missed, so the caller is told to fix something that is not wrong with its value.

That matters because this crate makes the wording a contract: `refusal_message.rs` states that the `message` member "is the only part of the response that says WHICH parameter or resource the service faulted ... So the wording is part of the contract". The crate's own test table reinforces which rule is meant: every refused control-character row is an ASCII control (CR, LF, NUL), and the accepted rows include non-ASCII TEXT (`exportés/`) — no row carries a non-ASCII control character, so this divergence is pinned by nothing and justified by nothing.

Either side can move (test `char::is_ascii_control`, or restate the rule and the sentence as "control characters"); the defect is that the code refuses values the rule under it admits, and explains the refusal with a clause the value meets.

## Evidence

The code — services/service-com-amazonaws-simpledbv2-simpledbv2/src/state.rs:810-822:
```
pub fn s3_key_prefix_rejection(s3_key_prefix: &str) -> Option<String> {
    let navigates = s3_key_prefix.starts_with('/')
        || s3_key_prefix
            .split('/')
            .any(|element| element == ".." || element == ".");
    let unusable = s3_key_prefix.chars().any(char::is_control);
    (navigates || unusable).then(|| {
        refusal_message::invalid_parameter_value(
            S3_KEY_PREFIX_MEMBER,
            S3_KEY_PREFIX_REQUIREMENT,
        )
    })
}
```
The rule stated directly above it — src/state.rs:800-803:
```
/// * an ASCII control character cannot travel in an object key at all — the key is bound
///   to the request URI of the write that stores it;
/// * a prefix that is absolute, or that navigates with a `..` element, composes a key
///   addressing an artifact somewhere other than under the prefix the caller asked for.
```
The sentence the caller is handed — src/state.rs:830-833:
```
const S3_KEY_PREFIX_REQUIREMENT: &str =
    "be a relative object-key prefix: free of ASCII control characters, which an object \
     key cannot carry, and of a leading '/' or a '.' or '..' path element, each of which \
     would compose a key outside the prefix the export was asked for";
```
The crate's own statement that this wording is contract — src/state/refusal_message.rs:5-9:
```
//! Every modelled client error of this service carries a `@required` `message`, and
//! that member is the only part of the response that says WHICH parameter or resource
//! the service faulted — a client reading the refusal, or a fixture asserting on it,
//! has nothing else to go on. So the wording is part of the contract, and these rules
//! decide every sentence here:
```
The call site — src/ops/start_domain_export.rs:250-260:
```
        if let Some(why) = input
            .s3_key_prefix
            .as_deref()
            .and_then(crate::state::s3_key_prefix_rejection)
        {
            audit(ctx, "refused-invalid-parameter-value", None);
            return Err(StartDomainExportErrorModeled::InvalidParameterValueException(
                InvalidParameterValueException { message: why },
            )
            .into());
        }
```
Test coverage, which pins only ASCII controls as refused and non-ASCII TEXT as accepted — tests/all/domain_export_lifecycle.rs:1306-1314 and 1333-1341:
```
    let accepted: &[(&str, Option<&str>)] = &[
        ...
        ("a space", Some("my exports/")),
        ("non-ASCII text", Some("exportés/")),
    ];
...
    let refused: &[(&str, &str)] = &[
        ("a leading separator", "/exports/"),
        ("a parent-directory element", "exports/../elsewhere/"),
        ("a current-directory element", "exports/./here/"),
        ("a bare parent-directory element", ".."),
        ("a carriage return", "exports/cr\rinjected/"),
        ("a line feed", "exports/lf\ninjected/"),
        ("a NUL", "exports/nul\0injected/"),
    ];
```
No row carries a non-ASCII control character, so the behaviour this issue is about is pinned by no test and justified by no comment.

## Steps to Reproduce

1. Start the emulator with a SimpleDB domain the account holds (set SIMPLEDB_EXISTING_DOMAINS=prefixed, or POST "/" with Action=CreateDomain&Version=2009-04-15&DomainName=prefixed).
2. Call POST /v2/StartDomainExport with body {"domainName":"prefixed","s3Bucket":"prefix-bucket","s3KeyPrefix":"exports/nel\u0085here/"} — U+0085 NEL is a Unicode control character and is NOT an ASCII control character; the value has no leading '/' and no '.' or '..' path element.
3. Observe HTTP 400 InvalidParameterValueException whose message reads "Found invalid value for parameter S3KeyPrefix. S3KeyPrefix must be a relative object-key prefix: free of ASCII control characters, which an object key cannot carry, and of a leading '/' or a '.' or '..' path element, ..." — every clause of which the submitted value satisfies.
4. Compare with the sibling accepted row in tests/all/domain_export_lifecycle.rs:1313 ("non-ASCII text", "exportés/"), which the same helper admits, and with the rule the helper states for itself at src/state.rs:800-801 ("an ASCII control character") and in S3_KEY_PREFIX_REQUIREMENT at src/state.rs:830-833.
