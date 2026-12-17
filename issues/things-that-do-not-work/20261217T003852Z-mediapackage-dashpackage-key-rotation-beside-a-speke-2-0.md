Issue-Source: trace-sweep-divergence
Issue-Trace: mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints
Issue-Shape-Id: com.amazonaws.mediapackage#MediaPackage
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->2xx|$.errors
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->2xx|$.message
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: mediapackage|CreateOriginEndpoint|4xx->2xx|status
Issue-Key: mediapackage|ListOriginEndpoints|2xx->2xx|$.originEndpoints[*]
Issue-Finder-Service: com.amazonaws.mediapackage#MediaPackage
Issue-Trace-Services: com.amazonaws.mediapackage#MediaPackage
Issue-Commit: 1256e67c9b9c329ed1f572d2ec21d546b67507b2

# dashPackage key rotation beside a SPEKE 2.0 encryption contract is not refused, so an endpoint AWS rejects is created and then listed

> _Note: this issue was identified against the code base at commit `1256e67c9b9c329ed1f572d2ec21d546b67507b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateOriginEndpoint

## Description
Two causes, the second the persistent consequence of the first. Both must be closed before this issue is submitted — the second is verified by a different step and a different operation, so closing only the refusal leaves the list read unexercised.

Cause 1 of 2: CreateOriginEndpoint accepts a DashPackage that asks for a SPEKE 2.0 encryption contract AND leaves key rotation enabled, answering HTTP 200 instead of refusing the request.
  AWS: EncryptionContractConfiguration (model services/service-com-amazonaws-mediapackage-mediapackage/smithy-model/com-amazonaws-mediapackage-mediapackage.json) documents that the block configures the content keys of an endpoint using SPEKE 2.0 and that key rotation must be disabled for such an endpoint by setting keyRotationIntervalSeconds to 0; DashEncryption carries both KeyRotationIntervalSeconds (jsonName `keyRotationIntervalSeconds`) and the required SpekeKeyProvider whose EncryptionContractConfiguration names the presets. The contract's keys ARE the keys the endpoint encrypts with, so a live rotation would replace them and the combination cannot be stored. The refusal is the modeled UnprocessableEntityException (httpError 422), and the recorded body words it as message `dashPackage.encryption.keyRotationIntervalSeconds must be 0 to support speke v2 encryption contracts` with `errors` = {"dashPackage.encryption.keyRotationIntervalSeconds": ["must be 0 to support speke v2 encryption contracts"]} — the member path is the variable part (it is the packaging block the contract was asked for under), `must be 0 to support speke v2 encryption contracts` is fixed text, and `0` is the value the rule requires, not a value from the request.
  Emulator: the request is accepted with HTTP 200 and the full endpoint body; no `message`, no `errors` and no x-amzn-errortype header are produced. The emulator DOES carry this rule (an encryption-contract check keyed by `<block>.encryption.keyRotationIntervalSeconds`, reached from the create/update shared member check), but it fires only when the block's key-rotation interval is present and non-zero, and here it never fires: the endpoint the create then returns and stores carries the dashPackage encryption contract (presetSpeke20Audio/presetSpeke20Video both set) with NO keyRotationIntervalSeconds member at all. Hypothesis: the member is lost before validation runs — the request's dashPackage.encryption.keyRotationIntervalSeconds is not bound onto the deserialized input, so the check sees None, skips, and the record is stored and echoed without it. Note that the emulator's own wording for this rule (`must be 0 when encryptionContractConfiguration is specified`) also differs from the service's recorded `must be 0 to support speke v2 encryption contracts`, so making the rule fire is not sufficient — the requirement text and the array-valued `errors` entry must be the service's as well.
  Why: a client is told its endpoint was created with a configuration AWS will never accept. Playback for such an endpoint is undefined — the SPEKE 2.0 contract pins the audio/video keys while the rotation interval says to replace them — so a client developing against the emulator ships a configuration that fails only on the real service, and it loses the one signal (422 on the specific member) that tells it which member to set to 0. Because the value is silently dropped rather than rejected, a request that explicitly asks for rotation is also stored as an endpoint with NO rotation, so even the accepted record misreports what the caller asked for.
  Fix: CreateOriginEndpoint's request path in the mediapackage crate — the deserialization/binding of DashEncryption.KeyRotationIntervalSeconds so the validator sees the value the request sent, and the encryption-contract check in the crate's state module, which must then refuse the combination with 422 UnprocessableEntityException keyed by `dashPackage.encryption.keyRotationIntervalSeconds` and the service's requirement text. The same rule is shared with UpdateOriginEndpoint, so the fix must hold for both.
  Traces: mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#4.

Cause 2 of 2: because the refused create succeeded, the endpoint is persisted and ListOriginEndpoints reports it, where AWS reports none.
  AWS: ListOriginEndpoints (GET /origin_endpoints) returns `originEndpoints` holding exactly the endpoints that were successfully created. A create AWS refuses with 422 writes nothing, so a channel on which every create was refused lists zero endpoints.
  Emulator: the list answers HTTP 200 carrying one extra endpoint — the record the refused create wrote, complete with its arn, channelId, createdAt, dashPackage (contract presets, manifestLayout, profile, utcTiming, …), url and tags. The status is right and the envelope is right; the collection contains a resource that should not exist.
  Why: the emulator's store now holds a resource AWS would not have, so every later read of it is wrong too and the id it occupies is taken — a client retrying the create after fixing keyRotationIntervalSeconds is refused for a duplicate id, and any delete/teardown walk sees an endpoint it did not create. This is the durable half of the defect: it outlives the one bad response.
  Fix: the same CreateOriginEndpoint validation; the create must refuse before `insert_origin_endpoint` so nothing is stored, which it already does for every other member rule (nothing in ListOriginEndpoints itself is at fault).
  Traces: mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints#task#7.

No open issue covers this. The open mediapackage (v1) issue 20261216T205031Z-mediapackage-2-net-new-causes-channel-arns-embed concerns channel ARN minting and UpdateOriginEndpoint accepting an unmodeled channelId member, and the other open mediapackage-family issues are MediaPackage VOD / MediaPackage v2, which are different services.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture mediapackage-origin-endpoint-speke-v2-and-cmaf-constraints.

Cause 1 — step task#4, CreateOriginEndpoint:
  status: expected 422, got 200
  $.message: missing — expected 'dashPackage.encryption.keyRotationIntervalSeconds must be 0 to support speke v2 encryption contracts', got None
  $.errors: missing — expected {'dashPackage.encryption.keyRotationIntervalSeconds': ['must be 0 to support speke v2 encryption contracts']}, got None
  $headers.x-amzn-errortype: missing (expected a shaped value, got None)

Cause 2 — step task#7, ListOriginEndpoints: status 200 as expected, but `$.originEndpoints[0]: extra` — expected no element, got the endpoint the refused create persisted, whose dashPackage.encryption.spekeKeyProvider carries encryptionContractConfiguration {presetSpeke20Audio, presetSpeke20Video} and NO keyRotationIntervalSeconds member anywhere under dashPackage.encryption — the direct evidence that the value the request supplied never reached the record or the validator. (The element's arn, id, createdAt and url are per-run values and are not part of the requirement; what diverges is that the collection is non-empty at all.)

That the neighbouring steps of the same fixture (task#5 roleArn, task#6 hlsManifests) do answer 422 shows the create path refuses other member rules correctly, isolating this to the key-rotation/encryption-contract rule.

## Steps to Reproduce
1. CreateChannel Id=<channel>.
2. CreateOriginEndpoint Id=<endpoint> ChannelId=<channel> with:
   DashPackage={"encryption": {"keyRotationIntervalSeconds": 60, "spekeKeyProvider": {"resourceId": "<res>", "roleArn": "arn:aws:iam::<account>:role/<role>", "systemIds": ["edef8ba9-79d6-4ace-a3c8-27dcd51d21ed"], "url": "https://speke.example.com/v2/key", "encryptionContractConfiguration": {"presetSpeke20Audio": "PRESET-AUDIO-1", "presetSpeke20Video": "PRESET-VIDEO-1"}}}}
   (any non-zero keyRotationIntervalSeconds beside an encryptionContractConfiguration).
3. Observe HTTP 200 and a created endpoint. AWS answers HTTP 422 / UnprocessableEntityException with message 'dashPackage.encryption.keyRotationIntervalSeconds must be 0 to support speke v2 encryption contracts' and errors {"dashPackage.encryption.keyRotationIntervalSeconds": ["must be 0 to support speke v2 encryption contracts"]}, and stores nothing.
4. Note the 200 response body omits dashPackage.encryption.keyRotationIntervalSeconds although the request set it.
5. ListOriginEndpoints (optionally ChannelId=<channel>): the emulator returns that endpoint in `originEndpoints`; on AWS the list is empty because the create was refused.
6. Re-issue step 2 with keyRotationIntervalSeconds=0: the emulator now refuses it as a duplicate id, which AWS would accept.
