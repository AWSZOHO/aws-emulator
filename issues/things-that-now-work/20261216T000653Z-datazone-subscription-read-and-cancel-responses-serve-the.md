Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-approved-subscription-cancel
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-approved-subscription-cancel datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CancelSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Key: datazone|GetSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: b68b44f8776c6c980f73bdfded705ce8f60fdeca

# datazone subscription read and cancel responses serve the asset's formsInput as SubscribedAssetListing.forms

> _Note: this issue was identified against the code base at commit `b68b44f8776c6c980f73bdfded705ce8f60fdeca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelSubscription

## Description
The SubscribedAssetListing projection on the subscription READ/CANCEL surface emits the producer asset's own stored form input instead of the published listing revision's form output, so the forms string these operations serve has a different content shape from the one AWS records. Both operations answer the recorded status, so this is purely a body-content defect in one shared projection. 2 causes, both on service datazone, both replayed from simparity-wire-aws-v1 with an empty owned_by and an empty stub_path.

Cause 1 of 2: CancelSubscription's subscribedListing.item.assetListing.forms is the asset's formsInput echo, not the listing's form output.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models CancelSubscription as PUT /v2/domains/{domainIdentifier}/subscriptions/{identifier}/cancel, HTTP 200, with a required subscribedListing member targeting SubscribedListing; its item is the SubscribedListingItem union whose assetListing member targets SubscribedAssetListing, whose forms member targets Forms (type string) and is documented "The forms attached to the published asset for which the subscription grant is created." The model constrains forms only to "string", so the document structure inside it is recorded behavior only: the recorded forms string is the form output of the PUBLISHED LISTING revision the subscription was granted against, keyed by that listing revision's form names and carrying its attributes. The concrete names/ids in any one recording are per-run values and are not part of the requirement.
  Emulator: answers the recorded 200 but the forms string is the DataZone internal basic form rebuilt from the producer asset's own stored formsInput - a document of the form {"DZ_Internal_Basic_Form":{"name":"<asset name from the create request>"}} - so it carries the asset's input attributes rather than the published listing revision's form output, which is why the replay reports value_mismatch against the recorded (shape-asserted) value.
  Why: a consumer that cancels a subscription and persists the returned assetListing.forms as the record of what was granted keys its lookup by the published form name; against the emulator that key is absent and the producer's raw asset-form input leaks into the consumer-facing view, so the client either renders nothing or renders unpublished producer metadata.
  Fix: the shared SubscribedAssetListing response projection reached from the CancelSubscription handler - it must read forms from the listing revision the subscribed listing references, not from the asset's formsInput.
  Traces: datazone-approved-subscription-cancel#task#13 (representative); the same cluster also covers datazone-approved-subscription-cancel#task#16.

Cause 2 of 2: GetSubscription repeats the same substitution on the read path.
  AWS: Smithy models GetSubscription as GET /v2/domains/{domainIdentifier}/subscriptions/{identifier}, HTTP 200, with the same required subscribedListing member and therefore the same SubscribedAssetListing.forms contract cited above; the recorded read carries the published listing revision's form output.
  Emulator: answers 200 but serves the same asset-formsInput echo, confirming one shared projection behind both the read and the cancel rather than two per-handler bugs.
  Why: a consumer reading a subscription to render which published content it holds sees the producer's asset input instead, and any reconciliation against the real listing fails.
  Fix: the same shared SubscribedAssetListing projection, reached from the GetSubscription handler.
  Traces: datazone-approved-subscription-cancel#task#14 (representative); the same cluster also covers datazone-subscription-approved-then-revoked#task#12.

Related open issue, which does NOT cover either cause (the replay reports both clusters with an empty owned_by): 20261215T073144Z-datazone-subscription-request-responses-project-the-asset-s.md owns the identical forms defect only on the subscription-REQUEST write surface (CreateSubscriptionRequest, AcceptSubscriptionRequest) and carries only those replay keys; the issue that once owned the read/cancel surface is no longer open and therefore covers nothing here.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 783 steps, 580 passed, 179 mismatched, 24 blocked, score 74.1%, 52 divergence clusters. Both clusters carry stub_path="" and owned_by=[].

Cause 1 - CancelSubscription, expected 200, actual 200 (cluster of 2 steps):
  $.subscribedListing.item.assetListing.forms: value_mismatch
    expected: the published listing revision's form output (the recording asserts the value's shape, not its literal text)
    actual:   '{"DZ_Internal_Basic_Form":{"name":"sim2real-probe-dzsub-asset-564c1046"}}' - the asset name here is a per-run value; the defect is the source of the document, not this string
  Members: datazone-approved-subscription-cancel#task#13, datazone-approved-subscription-cancel#task#16.

Cause 2 - GetSubscription, expected 200, actual 200 (cluster of 2 steps):
  $.subscribedListing.item.assetListing.forms: value_mismatch
    expected: the published listing revision's form output
    actual:   '{"DZ_Internal_Basic_Form":{"name":"sim2real-probe-dzsub-asset-564c1046"}}' (per-run values)
  Members: datazone-approved-subscription-cancel#task#14, datazone-subscription-approved-then-revoked#task#12.

No HTTP status, error code or error message diverges for either cause. Smithy cited: SubscribedAssetListing.forms -> com.amazonaws.datazone#Forms (string), doc 'The forms attached to the published asset for which the subscription grant is created'; CancelSubscriptionOutput (PUT /v2/domains/{domainIdentifier}/subscriptions/{identifier}/cancel, 200) and GetSubscriptionOutput (GET /v2/domains/{domainIdentifier}/subscriptions/{identifier}, 200) both carry the required subscribedListing -> SubscribedListing.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-approved-subscription-cancel, step task#13 (CancelSubscription). The fixture creates a domain, a producer and a consumer project, a custom asset type, an asset carrying a form, publishes a listing, requests and approves a subscription, then cancels it. Read $.subscribedListing.item.assetListing.forms in the 200 body: it is the asset's own form input rather than the published listing revision's form output. Repeats at the same fixture's task#16.
4. Cause 2: same fixture, step task#14 (GetSubscription) - read the subscription back and inspect the same JSON path in the 200 body; the same asset-formsInput echo is served. Repeats at datazone-subscription-approved-then-revoked#task#12.
5. Re-replay those fixture steps to confirm the fix.
