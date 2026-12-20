Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth dynamodb.partiql-update-set-literal-and-set-add-reject-mixed-type-set-members dynamodb.scan-filter-map-key-over-65535-characters-rejected
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth|run#27|AssertionError|assert reason == "Request Entity Too Large", (
Issue-Key: dynamodb|ExecuteStatement|ValidationException
Issue-Key: dynamodb.scan-filter-map-key-over-65535-characters-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected the request to be refused, but it answered {result!r}")
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 669cfd2c660a6198cc4f8a9f34b79112bb63f207
Issue-Resolution: PARTIAL — causes 2 and 3 are fixed (both replay keys report `fixed`); cause 1, the pre-auth 413's reason phrase, stays still_failing and is blocked in the read-only core at `vendor/server/src/lib.rs:993-1018` (see "Resolution" below)

# dynamodb: 3 net-new causes — the 16 MiB 413 uses the wrong reason phrase, a comma-joined PartiQL SET clause is refused as malformed, and a ScanFilter map with an empty attribute name is served instead of refused

## Resolution — two causes fixed, one blocked in the core

* **Cause 2 (a comma-joined PartiQL `SET` clause) — fixed.** A `SET` clause now reads a
  comma-separated LIST of assignments and the handler applies every one of them, in the order the
  statement writes them (`src/state/partiql.rs`: `StatementParser::update` and the new
  `StatementParser::comma_joins_an_assignment`). A comma that joins no further assignment — one
  followed by the predicate, by a clause keyword, by another comma or by the end of the text, and
  the comma a one-path `REMOVE` clause carries — is still the token past an expression it was, so
  the whole statement is refused and nothing of it is applied. Suite
  `tests/all/partiql_update_comma_action_lists.rs`, which pinned the inverted rule, now pins this
  one over both halves and every statement surface.
* **Cause 3 (an empty attribute name inside a compared value) — fixed.** A map KEY inside an
  `AttributeValue` names a MEMBER of that value — an attribute held at that name, wherever the
  value stands — so it keeps both attribute-name rules, and a key of no bytes is refused
  `ValidationException` `Empty attribute name` whether the value is stored, bound by an expression
  or compared against a stored one (`src/state/expressions.rs::carried_attribute_name_refusal`).
  The name a request only NAMES — the key of a read's legacy filter map — still keeps the model's
  bound alone and the read is served. Suites `tests/all/compared_attribute_name_bounds.rs` and
  `tests/all/attribute_name_bounds_across_surfaces.rs` carry the rows.
* **Cause 1 (the pre-auth 413's reason phrase) — NOT fixed, blocked in `vendor/`.** The refusal is
  produced by the core before any service sees the request: `read_production_body` /
  `refused_unread` in `vendor/server/src/lib.rs:993-1018` answer
  `http::StatusCode::PAYLOAD_TOO_LARGE` from an `axum` response builder, bounded by the private
  `const MAX_PRODUCTION_BODY_BYTES` (`vendor/server/src/lib.rs:913`), which has no per-service
  override; the phrase on the status line is then hyper's canonical phrase for 413. `vendor/` is
  read-only, so no edit under `services/` can change the gate or the phrase, and the key stays
  still_failing. **Required core change:** have that 413 carry the reason phrase AWS writes, and/or
  expose the cap and its response writer per service. The same core cap is already on record as a
  blocker in `issues/things-that-now-work/20261204T210834Z-dynamodb-4-net-new-causes-413-reason-phrase.md`
  (cause 1) and `issues/things-that-now-work/20261211T202135Z-dynamodb-2-causes-a-second-importtable-naming-an.md`.

> _Note: this issue was identified against the code base at commit `669cfd2c660a6198cc4f8a9f34b79112bb63f207`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Three net-new, independent DynamoDB fidelity defects found by behavioral replay. There are THREE separate causes in this issue and all three must be closed before it is submitted.

Cause 1 of 3 — the over-16-MiB request is refused 413 with the wrong HTTP reason phrase (failing check: dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth).
AWS: recorded behavior only — the Smithy model states no body-size bound (BatchWriteItem.RequestItems is a required map with no size trait), so the 16 MiB request-size ceiling lives in the HTTP front end ahead of authentication. For a request body one byte over 16 MiB (16777217 bytes) the recording shows HTTP status 413 whose status-line reason phrase is the fixed text "Request Entity Too Large", with an EMPTY body, Content-Length: 0, Connection: close and NO Content-Type header. None of that is a per-run value; the whole status line and header set is fixed for this refusal class. The size gate runs before auth: the same oversize body sent unsigned still gets the 413 rather than the 400 MissingAuthenticationTokenException that a small unsigned body gets.
Emulator: answers status 413 with every one of the body and header requirements met, but the reason phrase is "Payload Too Large" (the RFC 7231 spelling) instead of AWS's "Request Entity Too Large" (the RFC 2616 spelling AWS still emits).
Why: the reason phrase is part of the response a client sees. Clients, proxies, log scrapers and tests that branch on the reason phrase of an oversize-request refusal — rather than only the numeric status — do not recognise the emulator's refusal, so an oversize-payload failure is reported as an unknown transport error instead of the documented request-too-large one.
Fix: the HTTP front end's request-body size gate — the reason phrase it writes into the status line for the 16 MiB refusal. Only the phrase is wrong; the status, empty body, Content-Length: 0, Connection: close and absent Content-Type are already correct and must stay.
Traces: dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth.

Cause 2 of 3 — an UPDATE whose SET clause joins several assignments with commas is refused as a malformed statement (failing check: dynamodb.partiql-update-set-literal-and-set-add-reject-mixed-type-set-members).
AWS: ExecuteStatement.Statement is a required PartiQLStatement with @length min 1 max 8192 (Smithy: ExecuteStatement input), and ExecuteStatement's modeled client errors contain no syntax-error shape, so a statement that does not parse is the service-common ValidationException. DynamoDB's PartiQL UPDATE accepts MORE THAN ONE assignment in a single SET clause, separated by commas — `UPDATE "<table>" SET <attrA> = <value>, <attrB> = <value> WHERE <key> = ?` — and applies every assignment, each element stored with its own attribute type (a mixed-type list literal stores L of [N, S, BOOL]; a mixed-type tuple literal stores M). Recorded behavior: HTTP 200, and a following ConsistentRead GetItem reports every assigned attribute.
Emulator: refuses that statement with HTTP 400, error code ValidationException, message "Statement wasn't well formed, can't be processed: Unexpected token after expression". In that message "Statement wasn't well formed, can't be processed: " is fixed text and "Unexpected token after expression" is the parser's reason clause; neither carries a request value — the whole message is the emulator inventing a parse defect for a well-formed statement. The refusal is deliberate: services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/state/partiql.rs documents on `fn update` that "a comma where SQL would join a second assignment above all" is ParseDefect::TrailingToken, and its clause loop only reads a further action when the SET/REMOVE keyword is written AGAIN, so `SET a = 1, b = 2` never parses. Every other statement in the failing check (the seeding INSERT carrying a `<<'x','y'>>` bag literal, and the two mixed-type-set negatives, which the parser does handle) is accepted or refused as recorded; only the comma-joined SET diverges.
Why: a client issuing a perfectly ordinary multi-assignment PartiQL UPDATE is told its statement is syntactically broken and NOTHING is written. There is no workaround visible to the caller — the error says the text is malformed when it is not — so application code and tests that write several attributes in one statement work against AWS and fail against the emulator with a misleading diagnosis. This is the opposite direction from the already-open 20261212T202040Z-dynamodb-4-net-new-causes-a-malformed-partiql.md (whose Cause 1 is a MALFORMED statement wrongly ACCEPTED with 200) and from 20261113T061255Z-dynamodb-the-partiql-parser-s-refusal-detail-for.md (a refusal that fires with the wrong detail for a misspelled DML keyword); neither covers a well-formed multi-assignment SET being refused.
Fix: the UPDATE branch of the PartiQL parser in the ExecuteStatement path (`fn update` / the assignment reader in src/state/partiql.rs) — a SET clause must read a comma-separated list of assignments and the handler must apply them in order, instead of stopping at the first assignment and reporting a trailing token.
Traces: dynamodb.partiql-update-set-literal-and-set-add-reject-mixed-type-set-members.

Cause 3 of 3 — a legacy ScanFilter whose comparison value is a map with an EMPTY attribute name is served instead of refused (failing check: dynamodb.scan-filter-map-key-over-65535-characters-rejected).
AWS: Scan.ScanFilter targets FilterConditionMap (key AttributeName @length 0..65535, value Condition); Condition.AttributeValueList is a list of AttributeValue and an AttributeValue's M member targets MapAttributeValue, whose key is likewise AttributeName @length 0..65535 — so the model itself permits an empty key and the refusal is recorded behavior only. Recorded: a Scan whose ScanFilter entry is {"ComparisonOperator": "EQ", "AttributeValueList": [{"M": {"": {"S": "v"}}}]} is refused HTTP 400 with error code ValidationException and message "Empty attribute name". That message is entirely fixed text — it names no attribute, path or value from the request.
Emulator: serves the Scan with HTTP 200 and an empty Items list (the check's `_refusal` helper reports "expected the request to be refused, but it answered []"), i.e. the empty map key is accepted as a filter value and simply matches nothing.
Why: a client that builds a legacy filter with an empty map key gets "no items match" where AWS says "your request is invalid". A 200 with zero items is indistinguishable from a legitimately empty result, so a bug in the caller's filter construction is silently swallowed and the caller draws a wrong conclusion about its data instead of surfacing the modeled refusal.
Fix: the Scan handler's ScanFilter validation — every nested M key inside Condition.AttributeValueList must be checked for the empty name (and for the 65536-byte AttributeName ceiling) and refused with ValidationException before the filter is evaluated. Note the check stops at this first empty-key leg, so its later legs (a 65536-byte map key in the filter, and the same keys in PutItem, which AWS refuses with "1 validation error detected: Attribute name is too large, must be less than 65536 bytes" / "1 validation error detected: Empty attribute name") were never exercised in this run and may diverge too — they will be reached once this refusal fires.
Traces: dynamodb.scan-filter-map-key-over-65535-characters-rejected.

## Evidence
Behavioral replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 2530/2617 checks passed; these three failing dynamodb checks had no owning issue and no blocking scaffold stub.

Cause 1 — check dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth, verdict mismatch:
  check_dynamodb_batchwriteitem_request_over_16mib_rejected_413_before_auth.py line 112:
  assert reason == "Request Entity Too Large"
  AssertionError: the 413's reason phrase was 'Payload Too Large', not 'Request Entity Too Large'
  The legs that PASSED before it: a 1024-byte unsigned body -> 400 com.amazon.coral.service#MissingAuthenticationTokenException "Request is missing Authentication Token"; a 1024-byte signed body -> 400 com.amazon.coral.validate#ValidationException "The requestItems parameter is required for BatchWriteItem"; the oversize body -> status 413. So only the reason phrase diverges.

Cause 2 — check dynamodb.partiql-update-set-literal-and-set-add-reject-mixed-type-set-members, verdict error (uncaught ClientError, not an assertion):
  botocore.exceptions.ClientError: An error occurred (ValidationException) when calling the ExecuteStatement operation: Statement wasn't well formed, can't be processed: Unexpected token after expression
  The statement being run when it raised is the check's positive leg:
  UPDATE "<table>" SET mixedlist = [1, 'a', true], mixedmap = {'a':1,'b':'x'} WHERE pk = ?
  which AWS serves 200, after which the item reads back mixedlist = {'L': [{'N':'1'},{'S':'a'},{'BOOL':True}]} and mixedmap = {'M': {'a':{'N':'1'},'b':{'S':'x'}}}. The two refusal legs ahead of it (a mixed-type bag literal -> ValidationException "Unsupported data type in Bag. DynamoDB only supports either numbers or strings in bags"; set_add() mixing a number into a string set -> ValidationException "An operand in the update expression has an incorrect data type") are wrapped in the check's _expect_error helper and did not raise, so they matched. Code confirming the cause is deliberate: services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/state/partiql.rs lines 2586-2626 — the `fn update` doc comment states that text carrying on where one action is complete, "a comma where SQL would join a second assignment above all", is ParseDefect::TrailingToken, and its clause loop (`if self.accept_word("set") { clauses.push(self.assignment()?) } else if self.accept_word("remove") ... else break`) reads exactly ONE assignment per SET keyword; ParseDefect::TrailingToken renders as "Unexpected token after expression" at line 222 of the same file.

Cause 3 — check dynamodb.scan-filter-map-key-over-65535-characters-rejected, verdict mismatch:
  check_dynamodb_scan_filter_map_key_over_65535_characters_rejected.py line 81:
  got = _refusal(lambda: _scan_eq(ddb, table, {"": {"S": "v"}}))
  AssertionError: expected the request to be refused, but it answered []
  The preceding leg PASSED: a ScanFilter EQ on a map whose single key is 65535 characters matched exactly the one item holding that map, so scanning and legacy-filter evaluation themselves work; only the empty-attribute-name refusal is missing. The expected refusal is ("ValidationException", "Empty attribute name").

Model evidence used (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): ExecuteStatement.Statement required, PartiQLStatement @length 1..8192, no syntax-error shape among its errors; Scan.ScanFilter -> FilterConditionMap (key AttributeName @length 0..65535, value Condition); Condition.AttributeValueList -> AttributeValueList of AttributeValue; MapAttributeValue key AttributeName @length 0..65535; BatchWriteItem.RequestItems carries no body-size trait, so the 16 MiB gate is HTTP-level and recorded only.

## Steps to Reproduce
Build and boot the emulator from this checkout and replay the three behavioral checks named in trace_ids.

Cause 1 — dynamodb.batchwriteitem-request-over-16mib-rejected-413-before-auth: create a PAY_PER_REQUEST table, then POST a raw, UNSIGNED request to the service endpoint with content-type application/x-amz-json-1.0 and x-amz-target DynamoDB_20120810.BatchWriteItem whose body is valid JSON of exactly 16777217 bytes ({"RequestItems": {}, "pad": "aaa…"}). Expect HTTP 413 whose status-line reason phrase is "Request Entity Too Large", with an empty body, Content-Length: 0, Connection: close and no Content-Type; the emulator sends the phrase "Payload Too Large". (Controls: the same body at 1024 bytes unsigned must be 400 MissingAuthenticationTokenException, and signed must be 400 ValidationException "The requestItems parameter is required for BatchWriteItem" — both already pass.)

Cause 2 — dynamodb.partiql-update-set-literal-and-set-add-reject-mixed-type-set-members: create a table keyed on pk (S), seed one item via ExecuteStatement INSERT, then call ExecuteStatement with Statement = `UPDATE "<table>" SET mixedlist = [1, 'a', true], mixedmap = {'a':1,'b':'x'} WHERE pk = ?` and Parameters = [{"S": "<pk>"}]. Expect HTTP 200 and a ConsistentRead GetItem reporting mixedlist as L [N,S,BOOL] and mixedmap as M {a:N, b:S}; the emulator answers 400 ValidationException "Statement wasn't well formed, can't be processed: Unexpected token after expression" and writes nothing.

Cause 3 — dynamodb.scan-filter-map-key-over-65535-characters-rejected: create a table keyed on pk (S) and call Scan with ConsistentRead true and ScanFilter {"doc": {"ComparisonOperator": "EQ", "AttributeValueList": [{"M": {"": {"S": "v"}}}]}}. Expect HTTP 400 ValidationException "Empty attribute name"; the emulator answers 200 with an empty Items list.
