Issue-Source: trace-sweep-divergence
Issue-Trace: billing-split-credit-unknown-credit-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: billing-split-credit-unknown-credit-refused
Issue-Shape-Id: com.amazonaws.billing#AWSBilling
Issue-Key: billing|SplitCredit|4xx->4xx|$.__type
Issue-Key: billing|SplitCredit|4xx->4xx|$.fieldList
Issue-Key: billing|SplitCredit|4xx->4xx|$.message
Issue-Key: billing|SplitCredit|4xx->4xx|$.reason
Issue-Key: billing|SplitCredit|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Trace-Services: com.amazonaws.billing#AWSBilling
Issue-Commit: b49681a84b4b51157b23f41383eee6d54c2e4745

# SplitCredit answers 404 ResourceNotFoundException for every unresolvable creditId instead of validating the id or denying access

> _Note: this issue was identified against the code base at commit `b49681a84b4b51157b23f41383eee6d54c2e4745`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SplitCredit

## Description
SplitCredit resolves `creditId` against the credit ledger as its FIRST act and answers the modeled 404 `ResourceNotFoundException` for anything that does not resolve. Two distinct refusals AWS makes for a `creditId` that names no credit the caller may touch are therefore both collapsed into "credit <id> does not exist": the syntactic/semantic validity check on the id itself, and the ownership check the operation documents. This issue bundles 2 causes; both must be closed.

Cause 1 of 2 — a creditId that is no credit ID at all is answered 404 instead of 400 ValidationException (fixture `billing-split-credit-unknown-credit-refused`, step `task#2`).
  AWS: Smithy: `SplitCredit.creditId` targets `CreditId` (@required, @length min 1 max 32, @pattern ^[0-9]+$) and `SplitCredit` declares `ValidationException` (httpError 400) with @required `message`, @required `reason` (`ValidationExceptionReason` = unknownOperation|cannotParse|fieldValidationFailed|other) and `fieldList`. A `creditId` of 32 digits satisfies both modeled constraints, so the extra rule AWS applies here is recorded behavior only: a `creditId` whose digits do not denote a credit ID the service can issue is refused as a FIELD validation failure on `creditId`, decided before the credit ledger is consulted. The recorded response is HTTP 400, `__type` `ValidationException`, `reason` `fieldValidationFailed`, `message` "creditId is not a valid credit ID." and `fieldList` [{"name": "creditId", "message": "creditId is not a valid credit ID."}]. Message anatomy: the whole sentence "<member> is not a valid credit ID." is fixed text for this error class; its only variable part is the member name, which is the input member that failed (`creditId`) — and the same sentence is repeated verbatim as the `fieldList` entry's `message`, with `name` set to that member. Nothing in the message comes from the request's value or from state. Hypothesis: credit IDs are bounded in magnitude, which is why the 12-digit id of Cause 2 is accepted as a well-formed id and reaches the authorization decision instead.
  Emulator: answers HTTP 404 with `__type` `ResourceNotFoundException` and `message` "credit <id> does not exist", and emits neither `reason` nor `fieldList` (both absent from the body). `ops/split_credit.rs` runs `store.credit_of_id(&input.credit_id)` straight away and returns `credit_not_found(...)` on `None`; no handler-level validity check on `creditId` exists, so an id outside any issuable range is indistinguishable from a deleted one.
  Why: a client that fixes bad input by reading `reason`/`fieldList` gets neither, and an AWS SDK classifies `ResourceNotFoundException` as a resource-state error rather than an input error — so a malformed id is reported as a missing credit, retried or treated as "credit already gone" instead of surfacing as a caller bug.
  Fix: SplitCredit's input validation — reject a `creditId` that denotes no issuable credit ID with the 400 `ValidationException` (reason `fieldValidationFailed`, `fieldList` naming `creditId`) BEFORE the ledger lookup.

Cause 2 of 2 — a well-formed creditId the caller cannot be shown to own is answered 404 instead of 403 AccessDeniedException (fixture `billing-split-credit-unknown-credit-refused`, step `task#3`; also `task#4`).
  AWS: Smithy: `SplitCredit` documents "You must own the credit or be the payer of the account that owns it." and declares `AccessDeniedException` (httpError 403, @required `message`) alongside `ResourceNotFoundException` (httpError 404), whose own documentation is "The specified ARN in the request doesn't exist." — SplitCredit's input carries no ARN member at all. So the authorization requirement, not an existence check, is what decides a `creditId` the caller has no claim on: a well-formed `creditId` that is not a credit the caller owns or pays for is refused 403, whether or not the service holds a credit under it. The recorded response is HTTP 403, `__type` `AccessDeniedException`, `message` "Not authorized to perform this credit operation." Message anatomy: the entire sentence is FIXED text for this error class — it names nothing from the request and nothing from state, which is exactly what keeps the caller from learning whether the credit exists or merely belongs to someone else.
  Emulator: answers HTTP 404 with `__type` `ResourceNotFoundException` and `message` "credit <id> does not exist", because the existence lookup (`credit_of_id` -> `credit_not_found`) precedes the ownership test (`owns_the_credit` / `pays_for_the_owner` -> `not_the_owner_or_payer`). Separately, the 403 the emulator DOES produce once a credit is found carries the message "You must own the credit or be the payer of the account that owns it.", which is the operation's documentation sentence rather than the error wording AWS returns ("Not authorized to perform this credit operation."), so the status fix alone would still leave the message diverging.
  Why: a client distinguishing "not permitted" from "gone" branches the wrong way — it reports a credit the caller has no access to as deleted, suppresses the permissions problem an operator must fix, and the emulator confirms the non-existence of credits in other accounts, which the real service deliberately does not disclose.
  Fix: SplitCredit's handler — decide the documented ownership/payer requirement before, or independently of, the ledger lookup, and refuse with the modeled 403 `AccessDeniedException` carrying AWS's fixed wording for this error class; reserve `ResourceNotFoundException` for the ARN-addressed paths its model documentation describes.

Neither cause is covered by the open issue `20261216T171118Z-billing-splitcredit-wrong-behavior--r3.md` ("SplitCredit cancels the original credit by writing creditStatus directly..."), which is about the `credit/{creditId}/status` preference staying in step with a SUCCESSFUL split and says nothing about the refusal path.

## Evidence
Replay of fixture `billing-split-credit-unknown-credit-refused` (trace set simparity-wire-aws-v1), 2 divergence clusters, 3 steps mismatched.

Cause 1 — step `task#2`:
  expected status 400, got 404
  $.__type: expected 'ValidationException', got 'ResourceNotFoundException'
  $.message: expected 'creditId is not a valid credit ID.', got 'credit 99999999999999999999999999999999 does not exist'
  $.reason: missing (expected 'fieldValidationFailed', got None)
  $.fieldList: missing (expected [{'name': 'creditId', 'message': 'creditId is not a valid credit ID.'}], got None)

Cause 2 — step `task#3` (cluster also covers `task#4`):
  expected status 403, got 404
  $.__type: expected 'AccessDeniedException', got 'ResourceNotFoundException'
  $.message: expected 'Not authorized to perform this credit operation.', got 'credit 100000000000 does not exist'

Model evidence (services/service-com-amazonaws-billing-awsbilling/smithy-model/com-amazonaws-billing-awsbilling.json):
  SplitCredit errors: AccessDeniedException httpError 403; ResourceNotFoundException httpError 404; ValidationException httpError 400.
  ResourceNotFoundException doc: "The specified ARN in the request doesn't exist." — SplitCredit's input has no ARN member (creditId, portions, clientToken, dryRun only).
  SplitCredit doc: "You must own the credit or be the payer of the account that owns it."
  CreditId: string, @length 1..32, @pattern ^[0-9]+$ — satisfied by the 32-digit value of Cause 1.
  ValidationException members: message (required), reason (required, enum fieldValidationFailed|cannotParse|unknownOperation|other), fieldList.

Code evidence:
  services/service-com-amazonaws-billing-awsbilling/src/ops/split_credit.rs:254-256 — the ledger lookup is the first decision: `let Some(credit) = store.credit_of_id(&input.credit_id) else { return Err(credit_not_found(&input.credit_id)); };` with no preceding validity check on `creditId`.
  src/ops/split_credit.rs:272-283 — the documented ownership/payer test (`not_the_owner_or_payer()`) runs only AFTER that lookup succeeded, so it is unreachable for any id the ledger does not hold.
  src/ops/split_credit.rs:566-576 — `credit_not_found` builds the 404 body with `message: format!("credit {credit_id} does not exist")`.
  src/ops/split_credit.rs:499-502, 557-564 — `not_the_owner_or_payer` sends NOT_THE_OWNER_OR_PAYER_MESSAGE = "You must own the credit or be the payer of the account that owns it.", not the recorded "Not authorized to perform this credit operation."
  src/ops/split_credit.rs:543-555 — `field_validation_failed` already emits the correct reason/fieldList shape; it is simply never called for `creditId`.

## Steps to Reproduce
Cause 1 (fixture billing-split-credit-unknown-credit-refused, step task#2):
1. Boot the emulator and sign requests as the account the corpus uses.
2. Call SplitCredit with a creditId made of 32 digits that denotes no issuable credit ID (the fixture uses 99999999999999999999999999999999) and two portions of at least 100.00 each.
3. Observed: HTTP 404, __type ResourceNotFoundException, message "credit 99999999999999999999999999999999 does not exist", no reason and no fieldList.
4. Expected: HTTP 400, __type ValidationException, reason "fieldValidationFailed", message "creditId is not a valid credit ID." and fieldList [{name: "creditId", message: "creditId is not a valid credit ID."}].

Cause 2 (same fixture, steps task#3 and task#4):
1. Same setup; the credit ledger holds no credit under the id used and the caller neither owns nor pays for its owner.
2. Call SplitCredit with a well-formed creditId the caller has no claim on (the fixture uses 100000000000) and two portions of at least 100.00 each.
3. Observed: HTTP 404, __type ResourceNotFoundException, message "credit 100000000000 does not exist".
4. Expected: HTTP 403, __type AccessDeniedException, message "Not authorized to perform this credit operation."
5. Re-replay fixture billing-split-credit-unknown-credit-refused in full to confirm both causes: steps task#2, task#3 and task#4 must all pass.
