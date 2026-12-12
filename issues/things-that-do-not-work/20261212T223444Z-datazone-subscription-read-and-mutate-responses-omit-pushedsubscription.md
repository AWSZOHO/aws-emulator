Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-approved-subscription-cancel
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-approved-subscription-cancel datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|ListSubscriptions|2xx->2xx|$.items[*].pushedSubscription
Issue-Key: datazone|ListSubscriptions|2xx->2xx|$.items[*].subscribedListing.item.assetListing.forms
Issue-Key: datazone|ListSubscriptions|2xx->2xx|$.items[*].updatedBy
Issue-Key: datazone|CancelSubscription|2xx->2xx|$.pushedSubscription
Issue-Key: datazone|CancelSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Key: datazone|GetSubscription|2xx->2xx|$.pushedSubscription
Issue-Key: datazone|GetSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Key: datazone|GetSubscription|2xx->2xx|$.updatedBy
Issue-Key: datazone|RevokeSubscription|2xx->2xx|$.pushedSubscription
Issue-Key: datazone|RevokeSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: c62466f31b8038bf34eb3554f35ab000a8992989

# datazone subscription read and mutate responses omit pushedSubscription and updatedBy and project the wrong assetListing forms

> _Note: this issue was identified against the code base at commit `c62466f31b8038bf34eb3554f35ab000a8992989`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSubscription

## Description
The emulator's shared Subscription projection (the structure returned by GetSubscription, CancelSubscription, RevokeSubscription and each element of ListSubscriptions.items) is incomplete: it never emits pushedSubscription, it drops updatedBy, and the SubscribedListing.item.assetListing.forms string it emits is the producer asset's own formsInput rather than the published listing's form output. Every status matches (200 everywhere); these are body-content defects in one serializer, which is why the same three keys recur across four operations. 6 causes.

Cause 1 of 6: ListSubscriptions items omit pushedSubscription and updatedBy and carry the wrong forms string.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models ListSubscriptions output items as a list of SubscriptionSummary, whose member updatedBy targets UpdatedBy (string, documented "The Amazon DataZone user who updated the subscription") and whose subscribedListing targets SubscribedListing; SubscribedListing.item is the required SubscribedListingItem union and its assetListing member is SubscribedAssetListing, whose forms member targets Forms (string, documented "The forms attached to the published asset for which the subscription grant is created"). pushedSubscription is NOT in the on-disk model's SubscriptionSummary, so for that member: recorded behavior only - the recording shows a boolean pushedSubscription member present and true on every listed subscription. The recording also shows updatedBy populated (the subscription has been cancelled/approved, i.e. mutated) and forms as a JSON object string whose top-level keys are the PUBLISHED LISTING's form names, carrying the listing's attributes. Status 200.
  Emulator: answers 200 but $.items[0].pushedSubscription is absent, $.items[0].updatedBy is absent, and $.items[0].subscribedListing.item.assetListing.forms is the caller's custom asset-form object echoed back from the asset's stored formsInput instead of the listing's form output.
  Why: a client that reads the subscription list to decide whether a grant has been pushed to the consumer cannot distinguish "not pushed" from "field dropped", and cannot tell who last mutated the subscription. Form lookups keyed by the published form name miss entirely, and the producer's raw asset-form input leaks into the consumer-facing subscription view.
  Fix: the response projection/serializer shared by the subscription read path (the ListSubscriptions handler's item projection and the common Subscription-to-wire mapping): it must emit pushedSubscription and updatedBy, and read forms from the listing revision being subscribed to.
  Traces: datazone-approved-subscription-cancel#task#12 (representative); also datazone-subscription-approved-then-revoked#task#11 and #task#13.

Cause 2 of 6: CancelSubscription's response omits pushedSubscription and carries the wrong forms string.
  AWS: Smithy models CancelSubscriptionOutput with the same member set as GetSubscriptionOutput (id, createdBy, updatedBy, domainId, status, createdAt, updatedAt, subscribedPrincipal, subscribedListing, subscriptionRequestId, retainPermissions, defaultSubscribedLocation); HTTP 200, PUT /v2/domains/{domainIdentifier}/subscriptions/{identifier}/cancel. pushedSubscription: recorded behavior only - present and true in the recording. subscribedListing.item.assetListing.forms is the published listing's form output per the Smithy doc cited above.
  Emulator: answers 200 with $.pushedSubscription absent and $.subscribedListing.item.assetListing.forms set to the asset's custom formsInput object instead of the listing's form output.
  Why: a client that cancels a subscription and reads the returned record back (the normal single-round-trip pattern) sees a listing projection it cannot key by form name and no push indicator, so it must re-read elsewhere or mis-render the cancelled grant.
  Fix: the CancelSubscription handler's response projection - it must use the same corrected common Subscription mapping as Cause 1.
  Traces: datazone-approved-subscription-cancel#task#13 (representative); also datazone-approved-subscription-cancel#task#16.

Cause 3 of 6: GetSubscription omits pushedSubscription and carries the wrong forms string.
  AWS: Smithy models GetSubscriptionOutput with updatedBy, and subscribedListing.item.assetListing.forms as above; HTTP 200, GET /v2/domains/{domainIdentifier}/subscriptions/{identifier}. pushedSubscription: recorded behavior only - present and true in the recording.
  Emulator: answers 200 with $.pushedSubscription absent and $.subscribedListing.item.assetListing.forms carrying the asset's custom form object rather than the listing's form output.
  Why: GetSubscription is the authoritative read for one subscription; a client polling it to learn whether the grant was pushed never observes the flag, and a client parsing forms by published form name finds no matching key.
  Fix: the GetSubscription handler's response projection / the common Subscription-to-wire mapping.
  Traces: datazone-approved-subscription-cancel#task#14 (representative); also datazone-subscription-approved-then-revoked#task#16.

Cause 4 of 6: the post-cancel ListSubscriptions read repeats the same omissions.
  AWS: same ListSubscriptions/SubscriptionSummary contract as Cause 1, read after the subscription has been cancelled. The recording shows pushedSubscription present and true and forms carrying the published listing's form output even for a CANCELLED subscription; status 200.
  Emulator: answers 200; $.items[0].pushedSubscription absent and $.items[0].subscribedListing.item.assetListing.forms is the asset's custom form object. This is a distinct replay cluster from Cause 1 (different key set - updatedBy is present here), so the projection is inconsistent even between two list reads in one fixture.
  Why: a client reconciling the list view against the single-subscription read gets two different member sets for the same subscription depending on when it reads, so it cannot treat the list as a cache of the detail view.
  Fix: the ListSubscriptions handler's item projection - it must not vary the emitted member set with the subscription's lifecycle state.
  Traces: datazone-approved-subscription-cancel#task#15.

Cause 5 of 6: GetSubscription on an approved subscription omits pushedSubscription, updatedBy AND forms entirely.
  AWS: Smithy GetSubscriptionOutput as cited; updatedBy is modeled and documented as the user who updated the subscription, and SubscribedAssetListing.forms is modeled. The recording shows all three members present on an ACCEPTED/approved subscription; status 200.
  Emulator: answers 200 with $.pushedSubscription, $.updatedBy and $.subscribedListing.item.assetListing.forms all absent - here forms is not merely wrong, it is omitted, so the projection's behavior differs by code path (the approved-then-revoked path emits no forms at all while the cancel path emits the wrong one).
  Why: a client that dereferences updatedBy or forms on the approved subscription fails where it succeeds against AWS, and an approved subscription is exactly the record a consumer reads to find out what it may now access.
  Fix: the GetSubscription handler's projection for the approved-subscription path, plus the common SubscribedAssetListing serializer so forms is always emitted.
  Traces: datazone-subscription-approved-then-revoked#task#12.

Cause 6 of 6: RevokeSubscription's response omits pushedSubscription and forms.
  AWS: Smithy models RevokeSubscriptionOutput with the same member set (including updatedBy and the required subscribedListing); HTTP 200, PUT /v2/domains/{domainIdentifier}/subscriptions/{identifier}/revoke. The recording shows pushedSubscription present and true and a populated forms string keyed by the published listing's form name with the listing's attributes as values (the concrete name/description in the recording are per-run values from the request, not part of the requirement); status 200.
  Emulator: answers 200 with $.pushedSubscription absent and $.subscribedListing.item.assetListing.forms absent.
  Why: a client that revokes and then renders the revoked grant from the response body has no listing forms to show and no push state, so it cannot confirm which published content the revocation applied to.
  Fix: the RevokeSubscription handler's response projection / the common Subscription-to-wire mapping.
  Traces: datazone-subscription-approved-then-revoked#task#15 (representative); also datazone-subscription-approved-then-revoked#task#18.

Related open issue, which does NOT cover any of these six: "datazone: SubscribedAssetListing.forms diverges on CreateSubscriptionRequest and is absent on AcceptSubscriptionRequest" (20261211T165818Z-datazone-subscribedassetlisting-forms-diverges-on-createsubscriptionrequest-and-is.md) owns the forms projection on the CreateSubscriptionRequest and AcceptSubscriptionRequest responses only; the subscription read/cancel/revoke surface above, and the pushedSubscription/updatedBy omissions, are outside it. The older issue "datazone approved subscriptions never appear in ListSubscriptions and DeleteProject has no subscription guard" is RESOLVED and therefore covers nothing here.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 783 steps, 487 passed, score 62.2%, 69 divergence clusters (59 of them already owned by an open issue or blocked by a stub). All six causes below are clusters with an empty owned_by and an empty stub_path. Expected status equals actual status (200) for every one.

Cause 1 - ListSubscriptions, expected 200, actual 200 (cluster of 3 steps):
  $.items[0].pushedSubscription: missing (expected True, got None)
  $.items[0].updatedBy: missing (expected a user id string, got None)
  $.items[0].subscribedListing.item.assetListing.forms: value_mismatch
    expected: a forms string keyed by the published listing's form name (the recording's literal value is the service basic form carrying the asset's name - that name is a per-run value, the form-name keying is the requirement)
    actual:   '{"Feed":{"region_code":"emea","refresh":"hourly"}}' - the custom asset-form input echoed back
  Members: datazone-approved-subscription-cancel#task#12, datazone-subscription-approved-then-revoked#task#11, datazone-subscription-approved-then-revoked#task#13.

Cause 2 - CancelSubscription, expected 200, actual 200 (cluster of 2 steps):
  $.pushedSubscription: missing (expected True, got None)
  $.subscribedListing.item.assetListing.forms: value_mismatch (expected the published listing's forms string, got the custom asset-form object)
  Members: datazone-approved-subscription-cancel#task#13, datazone-approved-subscription-cancel#task#16.

Cause 3 - GetSubscription, expected 200, actual 200 (cluster of 2 steps):
  $.pushedSubscription: missing (expected True, got None)
  $.subscribedListing.item.assetListing.forms: value_mismatch (expected the published listing's forms string, got the custom asset-form object)
  Members: datazone-approved-subscription-cancel#task#14, datazone-subscription-approved-then-revoked#task#16.

Cause 4 - ListSubscriptions, expected 200, actual 200 (cluster of 1 step):
  $.items[0].pushedSubscription: missing (expected True, got None)
  $.items[0].subscribedListing.item.assetListing.forms: value_mismatch (same substitution as Cause 1)
  Member: datazone-approved-subscription-cancel#task#15.

Cause 5 - GetSubscription, expected 200, actual 200 (cluster of 1 step):
  $.pushedSubscription: missing (expected True, got None)
  $.updatedBy: missing (expected a user id string, got None)
  $.subscribedListing.item.assetListing.forms: missing (expected a forms string, got None)
  Member: datazone-subscription-approved-then-revoked#task#12.

Cause 6 - RevokeSubscription, expected 200, actual 200 (cluster of 2 steps):
  $.pushedSubscription: missing (expected True, got None)
  $.subscribedListing.item.assetListing.forms: missing (expected a forms string, got None)
  Members: datazone-subscription-approved-then-revoked#task#15, datazone-subscription-approved-then-revoked#task#18.

No HTTP status, error code or error message diverges for any of the six; all are body-content defects. Smithy cited (services/service-com-amazonaws-datazone-datazone): SubscriptionSummary.updatedBy -> UpdatedBy (string); GetSubscriptionOutput / CancelSubscriptionOutput / RevokeSubscriptionOutput carry updatedBy and a required subscribedListing -> SubscribedListing; SubscribedListing.item is required -> SubscribedListingItem union; SubscribedAssetListing.forms -> Forms (string). pushedSubscription is absent from the on-disk model, so it rests on the recording alone.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-approved-subscription-cancel, step task#12 (ListSubscriptions). The fixture creates a domain, producer and consumer projects, a custom asset type, an asset carrying a custom form, publishes a listing, requests and approves a subscription, then lists subscriptions. Inspect $.items[0] in the 200 body: no pushedSubscription, no updatedBy, and assetListing.forms is the asset's custom form input.
4. Cause 2: same fixture, step task#13 (CancelSubscription) - read the 200 body: no pushedSubscription, wrong forms. Repeats at task#16.
5. Cause 3: same fixture, step task#14 (GetSubscription) - same two keys.
6. Cause 4: same fixture, step task#15 (ListSubscriptions after cancel) - no pushedSubscription, wrong forms.
7. Cause 5: fixture datazone-subscription-approved-then-revoked, step task#12 (GetSubscription on the approved subscription) - pushedSubscription, updatedBy and assetListing.forms all absent.
8. Cause 6: same fixture, step task#15 (RevokeSubscription) - pushedSubscription and assetListing.forms absent. Repeats at task#18.
