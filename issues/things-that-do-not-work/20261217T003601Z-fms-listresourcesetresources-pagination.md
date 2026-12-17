Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# A membership page token is hex of the member URI, so a long URI mints a NextToken past the modelled PaginationToken length and the next page is unreachable

_Filed: 2026-12-17T00:36:01Z_
_Operation: ListResourceSetResources | Class: pagination_

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListResourceSetResources` mints its `NextToken` by hex-encoding a boundary key that CONTAINS the next member's resource URI (`encode_scoped_page_token(&set_id, uri)`). Hex doubles the byte length of whatever it is given, and the URI it is given is caller-supplied and modelled up to 2048 characters (`BatchAssociateResource$Items` targets `IdentifierList`, whose member is `Identifier`, length 1..2048; the same value is reported back as `Resource$URI`, `Identifier`, length 1..2048).

So for a member URI longer than ~2025 bytes the minted token is longer than 4096 characters — past the maximum the model gives `com.amazonaws.fms#PaginationToken` (length 1..4096), which is the shape of BOTH this operation's output `NextToken` and its input `NextToken`. The boundary validator enforces that length on input (this crate's own test suite says so: "A `PaginationToken` ... length 1..4096 ... in four forms the boundary validator accepts"), so the client cannot send the token back: the second page of the set's membership is unreachable and the members below the boundary can never be read.

The crate states the opposite as an invariant directly above the minter: hex "keeps the token inside the modelled `PaginationToken` pattern ... and its 1..4096 length WHATEVER THE KEY CONTAINS". That claim holds only for keys of at most 2048 bytes; `ListResourceSetResources` is the one page class whose key embeds an unbounded-by-the-encoder, caller-chosen 2048-character member, and nothing in the handler or in `crate::state` bounds it. (A URI built from multi-byte `\p{L}` characters — which `Identifier`'s pattern admits and `parse_arn` does not restrict — overflows at well under 2048 characters.)

No comment, constant or test in the crate justifies the divergence; the doc asserts conformance instead.

## Evidence

The minter and the invariant it breaks — services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:3968-3977:

```
/// Encode an arbitrary page boundary (the store key the next page starts at) as
/// an opaque `PaginationToken`, for the paginated operations whose key already
/// carries the collection it belongs to.
///
/// Hex keeps the token inside the modelled `PaginationToken` pattern
/// (`^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`) and its 1..4096 length whatever the key
/// contains, and nothing in it is meaningful to a caller without decoding.
pub fn encode_key_token(key: &str) -> String {
    ::hex::encode(key)
}
```

and state.rs:4217-4222, which repeats the claim for the scoped form this handler uses:

```
/// Hex for the same reasons as [`encode_key_token`], which does the encoding:
/// the token stays inside the modelled `PaginationToken` pattern and length, and
/// nothing in it is meaningful to a caller without decoding.
pub fn encode_scoped_page_token(scope: &str, key: &str) -> String {
    encode_key_token(&scoped_page_key(scope, key))
}
```

The key joined is `format!("{scope}#{key}")` — state.rs:4198-4200 — i.e. the 22-character resource-set `Id`, a `#`, then the whole member URI.

The handler that mints it from a member URI — src/ops/list_resource_set_resources.rs:271-273:

```
        let next_token = remaining
            .next()
            .map(|uri| crate::state::encode_scoped_page_token(&set_id, uri));
```

The Smithy model's own numbers (via smithy_query):
- `com.amazonaws.fms#PaginationToken`: `"length": {"min": 1, "max": 4096}` — the target of `ListResourceSetResourcesRequest$NextToken` AND `ListResourceSetResourcesResponse$NextToken`.
- `BatchAssociateResourceRequest$Items` -> `IdentifierList` whose member targets `Identifier`: `"length": {"min": 1, "max": 2048}`; `com.amazonaws.fms#Resource$URI` -> `Identifier`, `"length": {"min": 1, "max": 2048}`, `"required": true`.

Nothing in the association path bounds the URI below that: `parse_arn_form` (state.rs:3882-3905) checks only the `arn:` prefix, six colon-separated fields and three non-empty fields, and `resource_set_item_failure_reason` (state.rs:3681-3723) weighs only partition / Region / account / resource type — no length.

The crate's own suite confirms the input length IS enforced at the boundary — tests/all/error_message_members.rs:96-101:

```
/// A `PaginationToken` (the model's `com.amazonaws.fms#PaginationToken`: length
/// 1..4096 matching `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`) that no page class of
/// this service ever minted, in four forms the boundary validator accepts and
/// the decode rule refuses: ...
```

Test coverage of this page: tests/all/resource_set_resources.rs (paging, bounds and token round-trip — lines 321-375, 419-420, 661-740) and tests/all/narrowed_page_token_scoping.rs. None of them associates a long URI, so nothing pins the current behaviour.

## Steps to Reproduce

1. Associate the Firewall Manager default administrator (`AssociateAdminAccount`) so the gate at list_resource_set_resources.rs:205 admits the call.
2. `PutResourceSet` with `ResourceTypeList: ["AWS::EC2::VPC"]`.
3. `BatchAssociateResource` naming TWO items of the form `arn:aws:ec2:<region>:<account>:vpc/<id>` where `<id>` is padded so each URI is ~2040 characters (within the modelled `Identifier` maximum of 2048, and a well-formed ARN as `parse_arn_form` reads one). Both are accepted: `FailedItems` is empty.
4. `ListResourceSetResources` with `MaxResults: 1`. The response's `NextToken` is `hex("<22-char Id>#<~2040-char URI>")`, i.e. ~4124 characters.
5. Send that `NextToken` back to `ListResourceSetResources`. It exceeds the modelled `PaginationToken` maximum of 4096, so the boundary validator refuses the request before the handler runs — the second member of the set can never be paged to.
6. Contrast with state.rs:3972-3974, which asserts hex "keeps the token inside ... its 1..4096 length whatever the key contains".
