Issue-Source: trace-sweep-divergence
Issue-Trace: sse-connect-listing-and-page-size-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sse-connect-listing-and-page-size-bounds networkmanager-network-scope-list-max-results-bounds
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|ListSseConnects|4xx->2xx|$.Message
Issue-Key: networkmanager|ListSseConnects|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|ListSseConnects|4xx->2xx|status
Issue-Key: networkmanager|ListSseConnects|2xx->4xx|$.SseConnects
Issue-Key: networkmanager|ListSseConnects|2xx->4xx|status
Issue-Key: networkmanager|ListSseConnects|4xx->4xx|$.Message
Issue-Key: networkmanager|ListNetworkScopes|4xx->4xx|$.Fields
Issue-Key: networkmanager|ListNetworkScopes|4xx->4xx|$.Message
Issue-Key: networkmanager|ListNetworkScopes|4xx->4xx|$.Reason
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# networkmanager listing operations enforce the wrong maxResults bounds and lose the pagination refusal details

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSseConnects

## Description
Four net-new root causes from the wire replay on the paginated listings. They share one fault: the page-size and next-token refusals these listings owe a caller are enforced at the wrong boundary and carry the wrong body. Each must be closed before this issue is submitted. No open networkmanager issue covers any of them.

Cause 1 of 4: ListSseConnects accepts a maxResults above the bound AWS enforces.
AWS: Smithy: ListSseConnects (GET /sse-connects) has MaxResults as httpQuery maxResults with range 1..500, and models ValidationException (400). Recorded behavior: the service enforces a NARROWER bound than the model's range and refuses an over-large page size 400 with Message "Invalid maxResults; must be between 1 and 100." — fixed text apart from the two limits, which are the service's effective bounds (1 and 100). The narrower bound is recorded behavior only; the model's range is wider.
Emulator: answers HTTP 200 and serves the page; no Message, no x-amzn-errortype.
Why: a client that probes the page-size limit, or that passes a user-supplied maxResults through, gets a success where AWS refuses, so the error path is never exercised and the client's own clamping logic is never triggered.
Fix: the ListSseConnects handler's maxResults validation — refuse values outside the effective 1..100 bound with the modeled ValidationException and AWS's message.
Traces: sse-connect-listing-and-page-size-bounds#task#3.

Cause 2 of 4: ListSseConnects refuses a maxResults AWS accepts.
AWS: Recorded behavior: the very next recorded call, whose maxResults is inside the accepted range, answers HTTP 200 with SseConnects: [] (the required output member, empty because nothing is stored).
Emulator: answers 400 and no SseConnects member at all — the accepted range is shifted, so a legal page size is rejected.
Why: a legitimate paginated read fails outright; combined with cause 1 the emulator accepts what AWS refuses and refuses what AWS accepts, so no client can find a page size that behaves like AWS's.
Fix: the same maxResults validation as cause 1 — the inclusive bounds must be exactly the service's (1..100), and a value inside them must page normally.
Traces: sse-connect-listing-and-page-size-bounds#task#4.

Cause 3 of 4: ListSseConnects' invalid-next-token message is the emulator's own wording.
AWS: Smithy: NextToken (httpQuery nextToken, len 0..2048) with ValidationException (400) modeled. Recorded behavior: a nextToken that names no position in the listing is refused 400 with Message "Invalid next token." — entirely fixed text, with no echo of the token.
Emulator: 400 (status correct) with Message "NextToken does not name a position in this listing".
Why: clients that classify a stale or truncated pagination token by the documented message never match it, and the difference also shows up in every log and test assertion built on AWS's text.
Fix: the shared pagination-token decoder's refusal message for this service.
Traces: sse-connect-listing-and-page-size-bounds#task#5.

Cause 4 of 4: ListNetworkScopes' out-of-range maxResults refusal carries no Message, Reason or Fields.
AWS: Smithy: ListNetworkScopes (GET /network-scopes) has MaxResults as httpQuery maxResults with range 1..500 and models ValidationException (400); ValidationException carries Message (required), Reason and Fields (a list of ValidationExceptionField {Name, Message}). Recorded behavior: an out-of-range maxResults is refused 400 with Message "The value for MaxResults isn't valid. Specify a value from 1 to 500.", Reason "FieldValidationFailed", and Fields [{Name: "MaxResults", Message: <the same sentence>}] — fixed text apart from the two limits, which are the model's range, and the member name.
Emulator: answers 400 with none of Message, Reason or Fields.
Why: Reason and Fields are how a caller finds WHICH field failed without parsing prose; a body missing all three tells the caller only that something was invalid, and Message is a required member of the modeled shape.
Fix: the ListNetworkScopes maxResults validation, and the ValidationException builder it uses, must populate Message, Reason and the per-field Fields entry.
Traces: networkmanager-network-scope-list-max-results-bounds#task#2 (cluster also covers that fixture's task#4).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator:

Cause 1 — sse-connect-listing-and-page-size-bounds task#3 ListSseConnects: status expected 400, got 200; $.Message missing (expected 'Invalid maxResults; must be between 1 and 100.'); x-amzn-errortype missing.
Cause 2 — same fixture task#4 ListSseConnects: status expected 200, got 400; $.SseConnects missing (expected []).
Cause 3 — same fixture task#5 ListSseConnects (400/400): $.Message expected 'Invalid next token.', got 'NextToken does not name a position in this listing'.
Cause 4 — networkmanager-network-scope-list-max-results-bounds task#2 (and task#4) ListNetworkScopes (400/400): $.Message missing (expected "The value for MaxResults isn't valid. Specify a value from 1 to 500."); $.Reason missing (expected 'FieldValidationFailed'); $.Fields missing (expected [{'Name': 'MaxResults', 'Message': "The value for MaxResults isn't valid. Specify a value from 1 to 500."}]).

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 fixtures sse-connect-listing-and-page-size-bounds and networkmanager-network-scope-list-max-results-bounds.
2. By hand: ListSseConnects with maxResults above the service bound (e.g. 101 and higher) — expect 400 ValidationException "Invalid maxResults; must be between 1 and 100."; with maxResults at the top of the accepted range (100) — expect 200 with SseConnects: [].
3. ListSseConnects with nextToken="not-a-token" — expect 400 "Invalid next token.".
4. ListNetworkScopes with maxResults=0 and with maxResults=501 — expect 400 with Message "The value for MaxResults isn't valid. Specify a value from 1 to 500.", Reason "FieldValidationFailed" and Fields[0] = {Name: "MaxResults", Message: <same sentence>}.
