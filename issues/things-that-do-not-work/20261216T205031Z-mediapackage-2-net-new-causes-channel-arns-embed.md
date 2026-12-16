Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediapackage.create-channel-members-read-back-by-describe mediapackage.list-channels-item-agrees-with-describe-channel mediapackage.tag-resource-on-deleted-channel-arn-rejected mediapackage.origin-endpoint-id-bound-to-its-channel-recreate-under-other-channel-rejected
Issue-Shape-Id: com.amazonaws.mediapackage#MediaPackage
Issue-Key: mediapackage.create-channel-members-read-back-by-describe|run#9|AssertionError|assert re.fullmatch(arn_form, created["Arn"]), (
Issue-Key: mediapackage.list-channels-item-agrees-with-describe-channel|run#12|AssertionError|assert re.fullmatch(arn_form, described["Arn"]), (
Issue-Key: mediapackage.tag-resource-on-deleted-channel-arn-rejected|run#7|AssertionError|assert re.fullmatch(arn_form, arn), (
Issue-Key: mediapackage.origin-endpoint-id-bound-to-its-channel-recreate-under-other-channel-rejected|_refusal#16|AssertionError|raise AssertionError(f"the request was expected to be refused but was accepted: {answer!r}")
Issue-Finder-Service: com.amazonaws.mediapackage#MediaPackage
Issue-Trace-Services: com.amazonaws.mediapackage#MediaPackage
Issue-Commit: 3c64131a688d48aab3d37526ee6d246f9cf01a72

# mediapackage: 2 net-new causes — channel ARNs embed the caller's channel Id instead of a service-generated 32-hex resource id, and UpdateOriginEndpoint accepts an unmodeled channelId body member instead of refusing it 422

> _Note: this issue was identified against the code base at commit `3c64131a688d48aab3d37526ee6d246f9cf01a72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
Two independent root causes in the MediaPackage (v1) emulator, found by replaying the behavioral suite. Both must be closed before this issue is submitted.

Cause 1 of 2: a Channel's Arn is minted as `...:channels/<the caller-supplied channel Id>` instead of AWS's `channels/<32 lowercase hex characters>`.
  AWS: Smithy (com-amazonaws-mediapackage-mediapackage) declares CreateChannel.output.Arn / Channel.Arn as `__string` with jsonName `arn` and states no form, so this is recorded behavior only: every MediaPackage channel ARN AWS answers has the form `arn:aws[a-z-]*:mediapackage:<region>:<account>:channels/<32 hex>` — the resource portion is a service-generated opaque 32-hex identifier, NOT the channel Id the caller chose. The same holds for the ARN CreateChannel returns, the ARN DescribeChannel and each ListChannels item return (they must all agree), and the ARN TagResource/UntagResource/ListTagsForResource accept as ResourceArn.
  Emulator: the ARN's resource portion is the caller's Id verbatim, so its length tracks the Id's length instead of being fixed. The replay saw ARNs of length 80, 81 and 83 for three different channel ids, none matching `channels/[0-9a-f]{32}`.
  Why: the channel ARN is an identity a client carries across services. A client that parses the ARN (or matches it against an IAM resource pattern such as `arn:aws:mediapackage:*:*:channels/*` scoped by an exact 32-hex id, or stores the ARN and later derives the channel from it) gets a value that cannot occur on AWS; worse, the emulator's ARN leaks the caller-chosen Id, so ARNs that AWS keeps opaque and unguessable become predictable and two accounts/regions reusing the same channel Id are no longer distinguishable by anything but the ARN prefix.
  Fix: the channel record's ARN minting in the mediapackage crate's state (the single place CreateChannel, DescribeChannel, ListChannels and the tagging ARN resolver all read), which must generate and persist a random 32-hex resource id per channel at create time and resolve a tagging ResourceArn through that id rather than through the channel Id.
  Traces: mediapackage.create-channel-members-read-back-by-describe, mediapackage.list-channels-item-agrees-with-describe-channel, mediapackage.tag-resource-on-deleted-channel-arn-rejected (all three abort on the very first ARN-form assertion, so everything those checks assert after it — describe/list member agreement, tagging a live and then a deleted channel ARN — is still unverified behind this cause).

Cause 2 of 2: UpdateOriginEndpoint accepts a request body carrying `channelId` and applies the update with HTTP 200, instead of refusing the unmodeled member.
  AWS: Smithy declares UpdateOriginEndpoint (PUT /origin_endpoints/{Id}) with input members authorization, cmafPackage, dashPackage, description, hlsPackage, manifestName, mssPackage, origination, startoverWindowSeconds, timeDelaySeconds, whitelist and the httpLabel Id — there is NO channelId input member; channelId appears only in the OUTPUT. An origin endpoint is bound for life to the channel it was created on, so AWS refuses an update whose body names a channel with UnprocessableEntityException (modeled, httpError 422) and the message `channelId is not permitted` — that message is entirely fixed text, with no value taken from the request or state.
  Emulator: the request is accepted. The replay recorded HTTP 200 with the full endpoint body (Description changed to the requested value, ChannelId left on the home channel), i.e. the unknown member is silently discarded and the rest of the update committed.
  Why: a client that relies on this refusal to learn that an endpoint cannot be re-parented gets a success instead, and a client that sends channelId by mistake (for example, round-tripping a DescribeOriginEndpoint response straight back into UpdateOriginEndpoint, which is the natural read-modify-write) believes it moved the endpoint while it silently did not. The 200 also masks the whole binding contract the rest of the check then cannot reach.
  Fix: UpdateOriginEndpoint's request validation in the mediapackage crate's origin-endpoint handler — reject any body carrying `channelId` with 422 UnprocessableEntityException / `channelId is not permitted` before any mutation is applied, leaving the endpoint's channel and description untouched.
  Traces: mediapackage.origin-endpoint-id-bound-to-its-channel-recreate-under-other-channel-rejected (the check stops at this first refusal, so the duplicate-id refusal `originEndpoint with id=<id> already exists`, the post-delete `originEndpoint with id=<id> not found` read and the re-create under another channel are all still unverified behind this cause).

No open issue covers either cause; the mediapackage issues currently open concern tagging 204 Content-Length framing and MediaPackage VOD responses, which are unrelated.

## Evidence
Cause 1 — expected: CreateChannel/DescribeChannel/ListChannels answer an Arn matching `arn:aws[a-z-]*:mediapackage:<region>:<account>:channels/[0-9a-f]{32}`. Actual (replay assertions):
  mediapackage.create-channel-members-read-back-by-describe: "CreateChannel answered an Arn of length 81 not in the channels/<32 hex> form"
  mediapackage.list-channels-item-agrees-with-describe-channel: "sim2real-mplist-a-<suffix>: Arn of length 83 is not in the channels/<32 hex> form"
  mediapackage.tag-resource-on-deleted-channel-arn-rejected: "CreateChannel answered an Arn of length 80 not in the channels/<32 hex> form"
The three lengths differ by exactly the differing lengths of the three channel ids, which is the signature of the caller's Id being substituted for the 32-hex resource id (a correct ARN's length varies only with region/account, never with the channel Id).

Cause 2 — expected: `("UnprocessableEntityException", "channelId is not permitted")`, HTTP 422, and DescribeOriginEndpoint afterwards still reporting the home ChannelId and NO Description. Actual: HTTP 200 and a full UpdateOriginEndpoint response body, e.g. ResponseMetadata.HTTPStatusCode 200, 'ChannelId': '<home channel id>', 'Description': 'sim2real moved', plus Arn/HlsPackage/Url — the request was accepted and committed. Assertion: "the request was expected to be refused but was accepted".

## Steps to Reproduce
Cause 1:
1. mediapackage CreateChannel with Id=<any channel id>, e.g. `aws mediapackage create-channel --id sim2real-chan-1`.
2. Read the returned `Arn`. It is `arn:aws:mediapackage:<region>:<account>:channels/sim2real-chan-1`; AWS answers `arn:aws:mediapackage:<region>:<account>:channels/<32 lowercase hex>`.
3. DescribeChannel(Id=sim2real-chan-1) and ListChannels show the same non-conforming ARN, and TagResource only accepts that ARN form.

Cause 2:
1. CreateChannel Id=<home>; CreateChannel Id=<other>.
2. CreateOriginEndpoint Id=<endpoint> ChannelId=<home> HlsPackage={}.
3. Send PUT /origin_endpoints/<endpoint> with a body containing both the normal update members and `"channelId": "<other>"` (botocore: register a before-call.mediapackage.UpdateOriginEndpoint hook that injects channelId into the JSON body, then call update_origin_endpoint(Id=<endpoint>, Description="...", HlsPackage={})).
4. Observe HTTP 200 and a committed Description change; AWS answers 422 UnprocessableEntityException "channelId is not permitted" and changes nothing.
