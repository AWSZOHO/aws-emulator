Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.dlm#dlm_20180112
Issue-Commit: ea5acea7b47e8856aba04e7a60d5c9a5a52f937d

# Only the (?!aws:) half of TagKey's @pattern is enforced: a tag key with characters the shape forbids is accepted and stored

_Filed: 2026-12-13T12:45:24Z_
_Operation: TagResource | Class: validation_

> _Note: this issue was identified against the code base at commit `ea5acea7b47e8856aba04e7a60d5c9a5a52f937d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`TagResource$Tags` is a `TagMap` whose key targets the `TagKey` shape, which carries `@pattern(^(?!aws:)[a-zA-Z+-=._:/]+$)`. That pattern uses a negative lookahead, which the `regex` crate the framework's constraint walk compiles with cannot parse, and the walk's documented behaviour for an uncompilable pattern is to treat EVERY value as matching. So nothing in the request boundary enforces any part of `TagKey`'s pattern.

The crate knows this: it re-implements the pattern by hand — but only its first clause. `crate::state::reserved_tag_key` tests nothing except the leading `aws:` prefix, and that is the only tag-key check in the crate (grep for `reserved_tag_key` / `RESERVED_TAG_KEY_PREFIX` finds no other). The second clause of the same pattern — the character class `[a-zA-Z+-=._:/]+`, which admits letters, digits and the punctuation `+ , - . / 0-9 : ; < = _`, and nothing else — is enforced nowhere.

The result is that `POST /tags/{ResourceArn}` with `Tags: {"my key": "v"}`, `{"tag!": "v"}` or `{"\u043a\u043b\u044e\u0447": "v"}` is accepted, the key is written into the record (`policy.tags.insert(key, value)`), `DateModified` is advanced, and every later `GetLifecyclePolicy` / `GetLifecyclePolicies` / `ListTagsForResource` reports a tag key the model's own shape forbids any request from carrying. The same hole reaches `CreateLifecyclePolicy$Tags` and `UntagResource$TagKeys`, which carry the same `TagKey` shape and are guarded by the same single-clause helper.

This is not the already-fixed reserved-prefix finding (20261126T034232Z, `UntagResource`/validation): that one was about the `(?!aws:)` clause being skipped on one path. This is about the OTHER clause of the same pattern being absent on every path. It is also demonstrably not a chosen divergence: on these very operations the crate's own test pins that a member whose `@pattern` DOES compile (`PolicyArn`, `PolicyDescription`) is refused 400 `InvalidRequestException`, so the service's intent is to honour member patterns; `TagKey`'s simply never gets honoured because the framework silently skips it and the hand-rolled replacement covers half of it.

## Evidence

Smithy — the whole constraint on the member (`smithy_query(query="shape", shape="TagKey,TagMap")`):
```
"TagKey": {"type": "string", "length": {"min": 1, "max": 128},
           "pattern": "^(?!aws:)[a-zA-Z+-=._:/]+$"}
"TagMap": {"type": "map", "length": {"min": 1, "max": 200},
           "key": {"target": "TagKey", "pattern": "^(?!aws:)[a-zA-Z+-=._:/]+$"}, ...}
```
and `smithy_query(query="operation", operation="TagResource")`: `"Tags": {"target": "TagMap", "required": true, "length": {"min": 1, "max": 200}}`.

Proof the framework enforces NO part of that pattern — vendor/smithy-schema-server/src/constraints.rs:435-438:
```
/// True if `value` satisfies the Smithy `@pattern` `regex` (a find, not an
/// anchored match). A pattern that fails to compile is treated as matching
/// (we never reject a value because of an unparseable model pattern).
fn pattern_matches(regex: &'static str, value: &str) -> bool {
```
and vendor/smithy-schema-server/src/constraints.rs:468-475:
```
    // TODO: a pattern that fails to compile is treated as matching, so we
    // never reject a value because of an unparseable model pattern. ...
    let Ok(re) = regex::Regex::new(regex) else {
        return true;
```
with vendor/smithy-schema-server/Cargo.toml:20 — `regex = "1.12.3"`, the crate that rejects look-around, so `^(?!aws:)...` is exactly such an uncompilable pattern.

The crate's own half-implementation — services/service-com-amazonaws-dlm-dlm-20180112/src/state.rs:2673-2682 (the ONLY tag-key check in the crate):
```
pub fn reserved_tag_key<'keys, I>(keys: I) -> Option<&'keys str>
where
    I: IntoIterator<Item = &'keys str>,
{
    keys.into_iter().find(|key| {
        key.as_bytes()
            .get(..RESERVED_TAG_KEY_PREFIX.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_TAG_KEY_PREFIX.as_bytes()))
    })
}
```
and its doc, which names the FULL pattern as the rule it is implementing — src/state.rs:2687-2690:
```
/// The reservation is a constraint of the tag key SHAPE — `TagKey` is
/// `@pattern(^(?!aws:)[a-zA-Z+-=._:/]+$)` (`smithy_query(query="shape",
/// shape="TagKey")`) — so a key under the prefix is input no request may carry,
/// whatever the store holds, and not a rule of the policy the request addresses.
```

The handler that calls it and then writes — src/ops/tag_resource.rs:150-167:
```
        if crate::state::reserved_tag_key(input.tags.keys().map(String::as_str)).is_some() {
            return Err(crate::state::reserved_tag_key_refused());
        }
...
        for (key, value) in input.tags {
            policy.tags.insert(key, value);
        }
```
(the same single check at src/ops/create_lifecycle_policy.rs:597-606 and src/ops/untag_resource.rs:148-150).

That the service DOES mean to refuse member-pattern violations on these operations — tests/all/reserved_tag_key_refusal_class.rs:425-476:
```
    // A `PolicyArn` the member's `@pattern` does not admit: `.` is outside
    // `policy/[0-9A-Za-z_-]{1,128}`.
...
            case: "TagResource with a ResourceArn outside its @pattern",
            method: "POST",
            uri: tags_uri(&malformed_arn),
            body: Some(json!({"Tags": {"team": "backups"}})),
            shape: INVALID_REQUEST_EXCEPTION,
            status: INVALID_REQUEST_STATUS,
            code: INVALID_PARAMETER_CODE,
```

Test coverage: tests/all/reserved_tag_key_refusal_class.rs:275-295 drives only `aws:`-prefixed keys (`"aws:reserved"`, `"aws:"`, `"aws:\u043a\u043b\u044e\u0447"`, `"AWS:two"`) — every row exercises the prefix clause and none sends a key outside the character class, so nothing pins today's acceptance.

## Steps to Reproduce

1. POST /policies (signed for us-east-1) with a valid ExecutionRoleArn, Description, State: "ENABLED" and a complete custom PolicyDetails; note the PolicyId, then GET /policies/{PolicyId} and note the PolicyArn.
2. POST /tags/{PolicyArn} with body {"Tags": {"aws:reserved": "nope"}} — observe HTTP 400 BadRequestException, i.e. the first clause of TagKey's @pattern IS enforced by the handler.
3. POST /tags/{PolicyArn} with body {"Tags": {"my key": "v"}} — a space is outside TagKey's character class [a-zA-Z+-=._:/] — and observe HTTP 204 instead of a 400.
4. Repeat with {"Tags": {"tag!": "v"}} and {"Tags": {"\u043a\u043b\u044e\u0447": "v"}} — observe HTTP 204 for each.
5. GET /tags/{PolicyArn} and GET /policies/{PolicyId} — observe the forbidden keys reported in Tags and DateModified advanced, i.e. input the model's own shape constraint rules out was persisted.
6. For contrast, POST /tags/arn:aws:dlm:us-east-1:<account>:policy/policy.not-an-id with any valid Tags — observe HTTP 400 InvalidRequestException, showing that the member patterns the framework CAN compile are refused on this same operation.
