Issue-Source: trace-sweep-divergence
Issue-Trace: wickr-network-lifecycle-and-not-found-errors
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wickr-network-lifecycle-and-not-found-errors
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr|GetNetwork|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.wickr#WickrAdminApi
Issue-Trace-Services: com.amazonaws.wickr#WickrAdminApi
Issue-Commit: 162ceba063534b2f18c512388be991646cea8aa0

# GetNetwork refuses an unreachable networkId as 403 ForbiddenError instead of 401 UnauthorizedError

> _Note: this issue was identified against the code base at commit `162ceba063534b2f18c512388be991646cea8aa0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetwork

## Description
Cause 1 of 1: GetNetwork answers the wrong HTTP status class for a networkId it will not serve a network for.

AWS: recorded behavior only for WHICH refusal class this read takes. The Smithy model (services/service-com-amazonaws-wickr-wickradminapi/smithy-model/com-amazonaws-wickr-wickradminapi.json) binds GetNetwork to GET /networks/{networkId} (networkId: NetworkId, @length 8..8, @pattern ^[0-9]{8}$, @required) and declares, among its errors, both UnauthorizedError (@error client, @httpError 401, single optional `message` member) and ForbiddenError (@error client, @httpError 403, single optional `message` member); it does NOT state which case takes which. The recorded wire answers this request with HTTP 401 — i.e. the UnauthorizedError shape, whose wire code is `UnauthorizedError` in `__type` and in the `x-amzn-errortype` header the restJson1 protocol resolves the shape from. The recorded message is the API's fixed sentence for a networkId it will not resolve for the caller: entirely fixed text with NO variable part — it names neither the `networkId` member nor the submitted id, so the refusal discloses nothing about whether a network holds that id. The replay clustered this divergence on `keys=status` only, so the emulator's sentence already matches the recording byte-for-byte; the status and therefore the error shape that carries it are the only thing wrong.

Emulator: answers HTTP 403 with the ForbiddenError shape (wire code `ForbiddenError`) and the same message text. Replay: fixture wickr-network-lifecycle-and-not-found-errors step task#5, `status: expected 401, got 403`.

Why: a client branches on the status before it ever looks at the body. 401 tells an SDK/credential provider the request was not authenticated — refresh or re-sign and retry; 403 tells it the authenticated principal simply lacks permission — a terminal, non-retryable authorization failure. Returning 403 where AWS returns 401 flips a retryable credential problem into a permanent authorization failure, so credential-refresh and re-auth paths never run, and any client that classifies by status (or by the `x-amzn-errortype` error code) takes the wrong branch for this whole refusal path.

Fix: the GetNetwork refusal path's error selection, which must select UnauthorizedError (401) rather than ForbiddenError (403) for a networkId this API will not serve a network of the caller's account for, keeping the fixed sentence unchanged and keeping intact every other GetNetwork refusal the corpus replays as passing. The refusal is currently produced in two components, so whichever one serves this step is the one to change: the operation handler's ownership branches, and the ownership-first boundary check that fronts the operation.

Traces: wickr-network-lifecycle-and-not-found-errors#task#5 (GetNetwork, expected 401, got 403).

## Evidence
Replay divergence (verdict=mismatch, divergence_key=service=wickr|GetNetwork|status=401->403|keys=status):
  fixture_id: wickr-network-lifecycle-and-not-found-errors
  step_key:   task#5
  operation:  GetNetwork (GET /networks/{networkId})
  expected_status: 401  (UnauthorizedError, @httpError(401))
  actual_status:   403  (ForbiddenError, @httpError(403))
  detail: "status: expected 401, got 403"
  affected: [wickr-network-lifecycle-and-not-found-errors#task#5]

Only `status` is in the divergence's key set, so the response body/message matched the recording; the error SHAPE and status do not.

Source of the 403 in the checkout:
- services/service-com-amazonaws-wickr-wickradminapi/src/ops/get_network.rs lines 222-240: both the `NetworkAccess::Deleted` and the `NetworkAccess::Unplaceable` branches return `GetNetworkErrorModeled::ForbiddenError`.
- services/service-com-amazonaws-wickr-wickradminapi/src/service/network_ownership.rs lines 43-46 and 88-101: the ownership-first boundary denial is hard-coded to the wire code `ForbiddenError` with status 403.
- The module docs of get_network.rs (lines 15-37) state the choice explicitly: "Every one of those refusals is the PERMISSION class, ForbiddenError (403) ... UnauthorizedError (401) is left for a request whose credentials are the problem". The recorded wire contradicts that for the case this step exercises.

## Steps to Reproduce
1. git_clone() and boot the emulator built from that checkout.
2. Replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
3. Fixture `wickr-network-lifecycle-and-not-found-errors`, step `task#5`: a GetNetwork on GET /networks/{networkId} for a networkId this API will not serve a network for (the fixture drives the network lifecycle, then reads a network that cannot be resolved for the caller).
4. Observe the response status: the emulator returns 403 with error code `ForbiddenError`; the recording returns 401 with error code `UnauthorizedError` and the same fixed message text.
5. The step is reported as verdict=mismatch with detail "status: expected 401, got 403".
