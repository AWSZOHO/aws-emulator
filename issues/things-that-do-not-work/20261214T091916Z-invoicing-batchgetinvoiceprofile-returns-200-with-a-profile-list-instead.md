Issue-Source: trace-sweep-divergence
Issue-Trace: invoicing-batch-get-invoice-profile
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: invoicing-batch-get-invoice-profile
Issue-Shape-Id: com.amazonaws.invoicing#Invoicing
Issue-Key: invoicing|BatchGetInvoiceProfile|4xx->2xx|$.__type
Issue-Key: invoicing|BatchGetInvoiceProfile|4xx->2xx|$.message
Issue-Key: invoicing|BatchGetInvoiceProfile|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.invoicing#Invoicing
Issue-Trace-Services: com.amazonaws.invoicing#Invoicing
Issue-Commit: c958a219a6227ff45e0285aade7782fbc010e28d

# BatchGetInvoiceProfile returns 200 with a profile list instead of 403 AccessDeniedException for an unauthorized account id

> _Note: this issue was identified against the code base at commit `c958a219a6227ff45e0285aade7782fbc010e28d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetInvoiceProfile

## Description
Cause 1 of 1: BatchGetInvoiceProfile does not enforce the caller's authorization over the account ids it is asked about, so a request that AWS refuses is answered successfully.

AWS: BatchGetInvoiceProfile takes a required AccountIds list (Smithy: BatchGetInvoiceProfileRequest.AccountIds -> AccountIdList, @length min 1 max 1000, member AccountIdString @pattern ^\d{12}$) and models AccessDeniedException as a client error with @httpError 403 (Smithy: AccessDeniedException, doc "You don't have sufficient access to perform this action.", members message/resourceName). When the caller is not authorized to read the invoice profile of a requested account, AWS fails the whole call with HTTP 403 and an AWSJSON error body whose __type is AccessDeniedException and whose message, as recorded, reads "Account <callerAccountId> is not authorized to access resources for account <requestedAccountId>". The fixed text of that message is "Account " ... " is not authorized to access resources for account " — the two 12-digit ids are variable parts taken from the request/credentials (the caller's account and the AccountIds entry being refused); in this recording both resolve to the emulator's single account, so the literal ids in the fixture are NOT part of the requirement. The authorization rule itself is recorded behavior only; the status and error code are taken from the recorded response and the model's @httpError.

Emulator: the step replays with status 200 and a success body: $.__type is missing (expected "AccessDeniedException") and $.message is missing (expected the message above). The handler evidently resolves each requested account id straight out of state (or fabricates an empty/positive result) and serializes BatchGetInvoiceProfileResponse without ever consulting whether the caller may read that account's profile.

Why: a client relying on AWS's behavior treats a 200 as proof that it is entitled to the returned invoice profiles. Against the emulator, an unauthorized cross-account read silently succeeds, so error paths that depend on AccessDeniedException (permission probes, SDK retry/abort classification on 403, billing-tooling least-privilege tests, negative integration tests asserting a denial) never execute and a caller cannot distinguish "allowed" from "not checked". Code that only handles 2xx will also consume whatever placeholder profile body the emulator produced as if it were real invoice data.

Fix: the BatchGetInvoiceProfile handler's authorization/validation stage in the invoicing service — it must compare the caller's account against each AccountIds entry before any lookup, and when an entry is not accessible to the caller abort the whole operation by serializing AccessDeniedException with HTTP 403, __type "AccessDeniedException" and the message template above (fixed text plus the caller and requested account ids), rather than falling through to the success serializer.

Traces: invoicing-batch-get-invoice-profile#task#1 (expected 403/AccessDeniedException, got 200 with no __type and no message).

Related but not covering this: open issue 20261109T113852Z-invoicing-listinvoicesummaries-refuses-a-filtered-query-with-validationexception-instead.md concerns ListInvoiceSummaries answering 400 instead of 200 and owns a different replay key; it does not cover BatchGetInvoiceProfile's missing authorization check.

## Evidence
Replay of fixture invoicing-batch-get-invoice-profile, step task#1 (operation BatchGetInvoiceProfile, service invoicing):

Expected (recorded AWS response):
  HTTP 403
  $.__type   = "AccessDeniedException"
  $.message  = "Account <callerAccountId> is not authorized to access resources for account <requestedAccountId>"
               (recorded instance: "Account 000000000000 is not authorized to access resources for account 000000000000";
                fixed text = "Account " / " is not authorized to access resources for account ";
                variable parts = the caller's account id and the refused AccountIds entry)

Actual (emulator):
  HTTP 200
  $.__type   = missing
  $.message  = missing
  body serialized as a successful BatchGetInvoiceProfileResponse

Replay detail verbatim: "status: expected 403, got 200 | $.__type: missing (expected 'AccessDeniedException', got None) | $.message: missing (expected 'Account 000000000000 is not authorized to access resources for account 000000000000', got None)"

Model grounding (Smithy, com.amazonaws.invoicing): BatchGetInvoiceProfile errors include AccessDeniedException (client, @httpError 403); input AccountIds is required, AccountIdList @length 1..1000, member @pattern ^\d{12}$.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. replay_wire_corpus() and look at fixture invoicing-batch-get-invoice-profile, step task#1.
3. Equivalently by hand: call invoicing BatchGetInvoiceProfile with an AccountIds list containing a 12-digit account id the calling credentials are not authorized to read invoice profiles for.
4. Observe the emulator answers HTTP 200 with a BatchGetInvoiceProfileResponse body and no error members.
5. AWS answers HTTP 403 with __type "AccessDeniedException" and message "Account <callerAccountId> is not authorized to access resources for account <requestedAccountId>"; the whole batch fails rather than returning profiles.
