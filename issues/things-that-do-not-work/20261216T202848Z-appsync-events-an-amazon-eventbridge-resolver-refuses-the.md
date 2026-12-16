Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__events.eventbridge-failed-middle-entry-keeps-its-index-and-is-not-delivered
Issue-Key: appsync__events.eventbridge-failed-middle-entry-keeps-its-index-and-is-not-delivered|_ship#42|AssertionError|assert _role_not_usable_yet(errors[0]) and attempt < 9, f"ship failed: {errors!r}"
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# appsync__events: an AMAZON_EVENTBRIDGE resolver refuses the whole batch when one entry lacks detailType instead of returning a per-entry PutEvents failure

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Cause 1 of 1: an AppSync AMAZON_EVENTBRIDGE data source given a batch whose middle entry has a blank detailType refuses the entire mutation instead of forwarding the batch and returning PutEvents' per-entry result.

AWS: recorded behavior only (the AppSync resolver-to-EventBridge mapping is not in the Smithy model). The recording shows the batch is forwarded to EventBridge PutEvents and the resolver returns the PutEvents response verbatim: FailedEntryCount = 1, one result per request entry in request order, and the offending entry carries EventId = null, ErrorCode = 'InvalidArgument', ErrorMessage = 'Parameter DetailType is not valid. Reason: DetailType is a required argument.' The accepted entries (index 0 and 2) each carry an EventId and no ErrorCode, are delivered to the bus, and the refused entry is never delivered. No GraphQL error is raised (ctx.error is not set).

Emulator: the mutation is answered with a GraphQL error — errorType 'Code', message 'An event of an AMAZON_EVENTBRIDGE request states its source, detailType and detail, and no value is carried at [events][1][detailType].' — so the whole three-entry batch is rejected, the two valid entries are never delivered, and no per-entry Entries array with the preserved index is returned. The fixed text of the emulator message ('An event of an AMAZON_EVENTBRIDGE request states its source, detailType and detail, and no value is carried at') is emulator-authored prose that AWS never emits for this case; AWS's wording for the invalid entry is the fixed text 'Parameter DetailType is not valid. Reason: DetailType is a required argument.' carried in ErrorMessage, with the member name taken from the request entry.

Why: a client reading FailedEntryCount/Entries to find which entry failed (the documented partial-failure contract of PutEvents) instead sees a request-level failure and loses the valid events — an all-or-nothing batch where AWS delivers the good entries.

Fix: the AppSync EVENTBRIDGE data-source request handler — it must forward the batch and map the PutEvents per-entry response onto the resolver result instead of pre-validating entries and failing the request.

Traces: the failing check below.

## Evidence
Expected: FailedEntryCount == 1; Entries[1] == (EventId None, ErrorCode 'InvalidArgument', ErrorMessage 'Parameter DetailType is not valid. Reason: DetailType is a required argument.'); Entries[0] and Entries[2] carry EventIds and their events land on the bus with the request index preserved; no GraphQL error.
Actual: AssertionError: ship failed: [{'path': ['ship'], 'message': 'An event of an AMAZON_EVENTBRIDGE request states its source, detailType and detail, and no value is carried at [events][1][detailType].', 'errorType': 'Code', ...}] — the whole mutation is refused and nothing is delivered.

## Steps to Reproduce
1. Create a GraphQL API with an AMAZON_EVENTBRIDGE data source bound to a custom bus and an APPSYNC_JS resolver that ships three events.
2. Invoke the mutation with three entries where entry index 1 has a blank detailType.
3. Observe the mutation is refused with a GraphQL 'Code' error instead of returning FailedEntryCount 1 with a per-entry Entries array, and entries 0 and 2 never reach the bus.
