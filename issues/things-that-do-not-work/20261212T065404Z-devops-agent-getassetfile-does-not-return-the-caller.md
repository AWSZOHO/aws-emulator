Issue-Source: trace-sweep-divergence
Issue-Trace: devops-agent-agent-space-asset-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: devops-agent-agent-space-asset-lifecycle
Issue-Shape-Id: com.amazonaws.devopsagent#DevOpsAgent
Issue-Key: devops-agent|GetAssetFile|2xx->2xx|$.file.metadata.mimeType
Issue-Finder-Service: com.amazonaws.devopsagent#DevOpsAgent
Issue-Trace-Services: com.amazonaws.devopsagent#DevOpsAgent
Issue-Commit: 568c20b3459161a6427f359cc16123c33d4525ba

# devops-agent: GetAssetFile does not return the caller-supplied asset-file metadata document, substituting a synthesized mimeType

> _Note: this issue was identified against the code base at commit `568c20b3459161a6427f359cc16123c33d4525ba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAssetFile

## Description
Single cause (Cause 1 of 1): GetAssetFile loses the asset file's stored `metadata` document and serves a synthesized value in its place.

AWS: Smithy model services/service-com-amazonaws-devopsagent-devopsagent/smithy-model/com-amazonaws-devopsagent-devopsagent.json - `GetAssetFile` (GET /asset/agent-space/{agentSpaceId}/assets/{assetId}/files/{path+}, 200) returns required member `file` targeting `AssetFile`. `AssetFile$metadata` targets `Document` (@document, free-form, doc: "The metadata for this file"). The same free-form `metadata` Document is an input member of `CreateAssetFile` (POST, 201) and `UpdateAssetFile` (PATCH, 200). Because the member is an opaque document with no modeled members, no enum and no default, AWS has nothing to derive its contents from: the value is whatever the caller stored on CreateAssetFile/UpdateAssetFile, and GetAssetFile (and ListAssetFiles' summaries) must echo that document back verbatim, key for key, including keys like `mimeType` that the service itself never interprets. Recorded behavior confirms this: the fixture stores an asset file whose metadata document declares `mimeType` as a Markdown content type, and the recorded GetAssetFile response returns that same document unchanged.

Emulator: the replayed GetAssetFile step returns HTTP 200 with a `file` object whose metadata document carries a different `mimeType` than the one that was stored - replay reports `$.file.metadata.mimeType: value_mismatch (expected 'text/markdown', got 'application/json')`. The emulator therefore does not persist/return the caller's document; it emits a metadata document it manufactured itself. Hypothesis: the handler either drops the metadata document written by CreateAssetFile/UpdateAssetFile and rebuilds a placeholder at read time, or it overwrites `mimeType` with the content type of the JSON envelope it serialized rather than the value supplied for the file.

Why: `metadata` is the only place a client can attach its own attributes to an asset file, and `mimeType` is the key clients use to decide how to render or parse the content they just fetched. A client that writes a file as Markdown (or any non-JSON type) and reads it back is told the file is JSON, so it renders or parses the body with the wrong decoder, or refuses to display it. Round-trip write-then-read consistency is broken for every key in the document, not just `mimeType`: any caller-defined key is at risk of being dropped or replaced, so metadata cannot be relied on as storage at all.

Fix: the asset-file state plus the GetAssetFile handler/serializer. The document supplied to CreateAssetFile/UpdateAssetFile must be stored opaquely against the (agentSpaceId, assetId, path, version) asset-file record and returned byte-for-byte by GetAssetFile's `file.metadata` (and by ListAssetFiles summaries where that member is exposed); the read path must not synthesize, default or normalize any key of it, and must omit `metadata` entirely when the caller supplied none (the member is not @required). No status or error-code change is involved: the response status is correctly 200 in both the recording and the emulator.

Traces: fixture devops-agent-agent-space-asset-lifecycle, step task#5 (GetAssetFile) - the only affected step in the cluster.

## Evidence
Replay divergence cluster (verdict: mismatch), service `devops-agent`, operation `GetAssetFile`.
Fixture: devops-agent-agent-space-asset-lifecycle, step_key: task#5.
Expected status 200; actual status 200 (status agrees).
Payload divergence, as reported by replay:
  $.file.metadata.mimeType: value_mismatch (expected 'text/markdown', got 'application/json')
divergence_key: service=devops-agent|GetAssetFile|status=200->200|keys=$.file.metadata.mimeType
affected (1): devops-agent-agent-space-asset-lifecycle#task#5

Model evidence: AssetFile$metadata -> Document (@document, free-form, not required); the identical free-form `metadata` Document member is accepted as input by CreateAssetFile and UpdateAssetFile, so its contents originate only from the caller and must round-trip unchanged. The expected value 'text/markdown' is the value this fixture happened to store; the requirement is verbatim echo of whatever document was stored, not that literal string.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from the checkout.
2. Replay the wire corpus (replay_wire_corpus) and look at fixture `devops-agent-agent-space-asset-lifecycle`, step `task#5`.
3. Equivalently, by hand against the devops-agent data-plane endpoint:
   a. CreateAgentSpace, then CreateAsset to obtain an agentSpaceId and assetId (as the fixture's earlier steps do).
   b. POST /asset/agent-space/{agentSpaceId}/assets/{assetId}/files/{path+} (CreateAssetFile) with a body whose `metadata` document is a non-JSON content type, e.g. {"content": "...", "metadata": {"mimeType": "text/markdown"}} for a path such as README.md.
   c. GET /asset/agent-space/{agentSpaceId}/assets/{assetId}/files/{path+} (GetAssetFile).
4. Observe `file.metadata.mimeType` in the 200 response is "application/json" instead of the "text/markdown" that was stored. Expected: the metadata document is returned exactly as supplied in step 3b.
