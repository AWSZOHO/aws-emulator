Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchmemory-direct-memory-lifecycle
Issue-Step: teardown#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchmemory-direct-memory-lifecycle opensearchmemory-space-lifecycle-and-tags
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: osm|GetSpace|4xx->4xx|$.message
Issue-Key: osm|GetSpace|4xx->4xx|status
Issue-Key: osm|CreateSpace|4xx->4xx|$.message
Issue-Key: osm|CreateSpace|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 27e18af931dfdcbd75c8a1dbe7d8cc7da681bc97

# osm-token refusals diverge: GetSpace not-found and CreateSpace name-conflict answer 404/409 with emulator-authored messages instead of the recorded 400

> _Note: this issue was identified against the code base at commit `27e18af931dfdcbd75c8a1dbe7d8cc7da681bc97`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSpace, CreateSpace

## Description
Two net-new causes recorded against this project's `osm` service token (the OpenSearchMemory service's endpointPrefix/arnNamespace/sigv4Name is `osm`; these two replay clusters report `osm` where the rest of the corpus reports `opensearchmemory`, so they are filed separately because an issue carries one service token). The same two faults are also filed under the `opensearchmemory` token in "Not-found and conflict refusals answer the modeled httpError status ..." - one code fix very likely closes both, but each issue must be closed on its own replay evidence. A fixer must close BOTH causes below before submitting.

Cause 1 of 2 - GetSpace on an absent space: HTTP 404 instead of the recorded 400, with an emulator-authored message (GetSpace).
AWS: Smithy: GetSpace models ResourceNotFoundException; the service protocol is awsJson1_0 (service OpenSearchMemory, version 2026-08-24). Recorded behavior: the refusal is HTTP 400 with the error class carried in the body's `__type` and `message` = "Space not found: <spaceId>" - fixed text "Space not found: " followed by the spaceId taken from the request. The model's @httpError(404) on ResourceNotFoundException is NOT what the recorded wire shows.
Emulator: HTTP 404 with `message` = "Space <spaceId> doesn't exist." - a different status and emulator-authored wording that does not even contain the substring "not found".
Why: a client that treats 400 as "the service refused the request" and 404 as a routing/endpoint failure misreads an absent space as a broken endpoint; a client classifying the refusal by message text never matches AWS's phrase. This is the refusal every delete-then-confirm and existence-probe flow lands on.
Fix: the service's awsJson1_0 error response mapping (it must not derive the HTTP status from the error shape's @httpError) plus the shared space-not-found refusal payload in the service's state module as lifted by the GetSpace handler.
Traces: opensearchmemory-direct-memory-lifecycle#teardown#12 (cluster also covers opensearchmemory-space-lifecycle-and-tags#task#9 and #task#11).

Cause 2 of 2 - CreateSpace with a name already in use: HTTP 409 instead of the recorded 400, and the conflict message is reworded (CreateSpace).
AWS: Smithy: CreateSpace models ConflictException, whose doc names "a space with the same name already exists" as one of its conditions. Recorded behavior: HTTP 400 with `__type` naming ConflictException and `message` = "A Space named '<name>' already exists in this account" - fixed text "A Space named '" and "' already exists in this account", with the space name taken from the request and quoted, the resource token capitalised as "Space", no trailing " in this Region." clause and no final period.
Emulator: HTTP 409 with `message` = "A space named <name> already exists in this account in this Region." - lowercased resource token, name not quoted, an extra region clause and a trailing period.
Why: a client that retries or branches on 409 but not on 400 (or vice versa) takes the wrong path on a duplicate-name create, and the text it surfaces to a user is not what AWS emits.
Fix: the same awsJson1_0 error-status mapping as Cause 1, plus the CreateSpace name-conflict refusal payload.
Traces: opensearchmemory-space-lifecycle-and-tags#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true). Both clusters carry service=osm.

Cause 1 - fixture opensearchmemory-direct-memory-lifecycle, step teardown#12, operation GetSpace, verdict mismatch, expected 400 got 404:
  status: expected 400, got 404
  $.message: value_mismatch (expected 'Space not found: sp-000000000001', got "Space sp-000000000001 doesn't exist.")
  affected_count=3: opensearchmemory-direct-memory-lifecycle#teardown#12, opensearchmemory-space-lifecycle-and-tags#task#9, opensearchmemory-space-lifecycle-and-tags#task#11

Cause 2 - fixture opensearchmemory-space-lifecycle-and-tags, step task#8, operation CreateSpace, verdict mismatch, expected 400 got 409:
  status: expected 400, got 409
  $.message: value_mismatch (expected "A Space named 'sim2real-probe-osm-859eb7cc' already exists in this account", got 'A space named sim2real-probe-osm-859eb7cc already exists in this account in this Region.')

sp-000000000001 and sim2real-probe-osm-859eb7cc are this run's generated id and name filling the message templates; the templates' fixed text and the HTTP status are the requirement.

## Steps to Reproduce
Cause 1: CreateSpace a space, poll GetSpace until ACTIVE, DeleteSpace it, then call GetSpace(spaceId=<that id>) - or call GetSpace with any id that was never created. The emulator answers HTTP 404 with "Space <spaceId> doesn't exist." instead of HTTP 400 with ResourceNotFoundException in `__type` and message "Space not found: <spaceId>".

Cause 2: CreateSpace(name=N, clientToken=<uuid1>) and wait until GetSpace reports ACTIVE, then CreateSpace(name=N, clientToken=<uuid2>). The emulator answers HTTP 409 with 'A space named N already exists in this account in this Region.' instead of HTTP 400 with "A Space named 'N' already exists in this account".
