Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-catalog-list-profile-object-type-templates
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-catalog-list-profile-object-type-templates customer-profiles-object-types-and-recommenders-list-what-the-domain-holds customer-profiles-profile-object-type-get-list-and-delete
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListProfileObjectTypeTemplates|2xx->2xx|$.Items[*]
Issue-Key: customer-profiles|ListProfileObjectTypes|2xx->2xx|$.Items[*].MaxAvailableProfileObjectCount
Issue-Key: customer-profiles|ListProfileObjectTypes|2xx->2xx|$.Items[*].Tags
Issue-Key: customer-profiles|ListProfileObjectTypes|2xx->2xx|$.Items[*]
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 562468ab965be91896a6ef9a9c570e5b8ffe0838

# customer-profiles profile-object-type catalog and listings diverge from AWS (4 causes)

> _Note: this issue was identified against the code base at commit `562468ab965be91896a6ef9a9c570e5b8ffe0838`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfileObjectTypeTemplates

## Description
Four net-new wire divergences in the customer-profiles crate's profile-object-type surface: the service-wide template catalog it publishes, the per-item payload its object-type listing serializes, and the listing's agreement with a delete the same domain accepted. All four are customer-profiles and all four are HTTP 200 responses whose BODY diverges.

Cause 1 of 4 — ListProfileObjectTypeTemplates publishes the wrong template catalog (fixture customer-profiles-catalog-list-profile-object-type-templates, step task#1).
AWS:      Smithy (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json): ListProfileObjectTypeTemplates GET /templates, success 200, output Items: ProfileObjectTypeTemplateList of ListProfileObjectTypeTemplateItem{TemplateId, SourceName, SourceObject} — "Lists all of the templates available within the service." The model does not enumerate the catalog, so its CONTENT is recorded behavior only: the recording shows AWS publishing the service's built-in object-type templates, whose items carry a TemplateId and NO SourceName/SourceObject (_profile, _asset, _case, _order, _device, _webAnalytics, _communicationRecord, _airPreference, _hotelPreference, ...) interleaved in the service's own catalog order with the connector-sourced templates that do carry SourceName/SourceObject (e.g. TemplateId WebAnalytics-Clickstream, SourceName WebAnalytics, SourceObject Clickstream at the seventh position). The catalog is the service's, identical for every caller and Region, so its membership and order are part of the response.
Emulator: serves a shorter, TemplateId-sorted catalog of connector templates ONLY — the first items are CTR/Connect/ContactTraceRecord, CTR-NoInferred/Connect/ContactTraceRecord, Marketo-Lead/Marketo/Lead, Salesforce-Account, Salesforce-Asset, Salesforce-Contact, Segment-Identify, ServiceNow-Incident, ServiceNow-System_User, Shopify-Customer, ... — with every one of AWS's underscore-prefixed built-in templates absent, so the list is also short (the expected items at indices 40-42 have no counterpart at all) and every reported item carries SourceName/SourceObject where AWS leaves them unset for a built-in.
Why:      the built-in templates are the ones a client actually uses: PutProfileObjectType(TemplateId=_profile|_asset|_order|...) is how the standard object types are created, and the crate refuses a TemplateId the catalog does not hold (see open issue 20261212T034002Z-customer-profiles-putprofileobjecttype-the-unlisted-templateid-refusal-message.md), so a caller that discovers templates from this listing — or that templatizes against _profile/_order — gets a BadRequestException for an id AWS publishes. Order and membership also break callers that page the catalog and index it positionally.
Fix:      the catalog data the listing reads, crate::state::object_type_templates(), and the handler that walks it (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/list_profile_object_type_templates.rs handle(), lines 150-166): seed AWS's built-in templates with TemplateId only and publish the catalog in the service's order rather than sorting by TemplateId.
Traces:   customer-profiles-catalog-list-profile-object-type-templates#task#1.

Cause 2 of 4 — ListProfileObjectTypes omits MaxAvailableProfileObjectCount (fixture customer-profiles-object-types-and-recommenders-list-what-the-domain-holds, step task#4).
AWS:      Smithy: ListProfileObjectTypes GET /domains/{DomainName}/object-types, success 200, Items of ListProfileObjectTypeItem whose MaxAvailableProfileObjectCount is minSize0 (@range min 0) — "The amount of provisioned profile object max count available." The default is recorded behavior only: a freshly put object type that sets no MaxProfileObjectCount is listed by AWS with MaxAvailableProfileObjectCount = 1000 (the type's provisioned allowance, less the objects stored under it).
Emulator: serializes the member as absent ($.Items[0].MaxAvailableProfileObjectCount missing, expected 1000, got None), because the stored object type carries no provisioned allowance to subtract from when the request set none.
Why:      a client that reads remaining capacity before ingesting objects (or renders it in a console view) sees no value at all and cannot distinguish "no capacity information" from "zero remaining"; code that treats the modeled member as always present fails to deserialize or divides by a missing number.
Fix:      the object-type state that must default the provisioned allowance (crate::state, the stored object type's max_available_profile_object_count), surfaced by the listing's item builder in services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/list_profile_object_types.rs handle(), lines 164-182.
Traces:   customer-profiles-object-types-and-recommenders-list-what-the-domain-holds#task#4.

Cause 3 of 4 — the same listing also omits the empty Tags map (fixture customer-profiles-profile-object-type-get-list-and-delete, step task#4); same root cause as Cause 2, observed with Tags in a second fixture and listed separately so both replay keys are exercised.
AWS:      Smithy: ListProfileObjectTypeItem.Tags is a TagMap — "The tags used to organize, track, or control access for this resource." Recorded behavior: an untagged object type is listed with Tags = {} (an empty map, present), alongside MaxAvailableProfileObjectCount = 1000.
Emulator: omits both ($.Items[0].MaxAvailableProfileObjectCount missing, expected 1000, got None; $.Items[0].Tags missing, expected {}, got None) — the untagged type stores no tag map and the serializer drops the absent one.
Why:      a client that merges or diffs tags has to special-case a missing map where AWS always gives it one, and tag-reconciliation logic reports "tags unknown" instead of "no tags".
Fix:      same component as Cause 2 — default an untagged object type to an empty tag map in the stored state and serialize it, in services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/list_profile_object_types.rs handle(), lines 164-182. The open issue 20261209T104327Z-customer-profiles-responses-omit-modeled-output-members-aws.md covers this family for Put/GetProfileObjectType but does NOT carry these ListProfileObjectTypes replay keys, so the listing path must be closed in addition to it.
Traces:   customer-profiles-profile-object-type-get-list-and-delete#task#4.

Cause 4 of 4 — ListProfileObjectTypes reports an object type the domain no longer holds (fixture customer-profiles-profile-object-type-get-list-and-delete, step task#8).
AWS:      Smithy: DeleteProfileObjectType DELETE /domains/{DomainName}/object-types/{ObjectTypeName} "Removes a ProfileObjectType from a specific domain as well as removes all the ProfileObjects of that type"; ListProfileObjectTypes then reports the domain's remaining object types. Recorded behavior: after the delete acknowledged and GetProfileObjectType answered ResourceNotFoundException for that name (both of which the emulator got right in this fixture), the listing of that domain is EMPTY — Items holds nothing.
Emulator: the listing still returns one item ($.Items[0] extra: expected None, got an object type with the description and created/last-updated timestamps of the type this fixture put earlier), so the listing disagrees with the delete and the not-found GET that the same domain served.
Why:      a client that enumerates object types after cleanup sees a type it cannot GET and cannot delete again (the delete path answers not-found), so teardown loops never converge and "does this domain still hold type X?" is answered differently by the listing and by GetProfileObjectType.
Hypothesis: either the listing is served from a collection the delete does not prune, or the earlier PutProfileObjectType in this fixture that AWS refuses with 400 "Need one and only one _unique identifier" but the emulator accepted with 200 (step task#5 of the same fixture, owned by open issue 20261209T104327Z-customer-profiles-accepts-invalid-and-absent-resources-instead.md) persisted an object type that the later delete does not name; the recording only shows that the delete and the listing disagree, so the fixer must determine which.
Fix:      the object-type state and the listing that reads it — crate::state's domain object_types map as pruned by services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/delete_profile_object_type.rs handle(), lines 163-171, and read by src/ops/list_profile_object_types.rs handle(), lines 158-184 — so that the listing reports exactly what GetProfileObjectType can still resolve.
Traces:   customer-profiles-profile-object-type-get-list-and-delete#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator up, 443/590 steps passed, score 75.1%). All four clusters below are net-new: stub_path empty and owned_by empty, i.e. no filed issue carries their replay keys.

Cause 1 — fixture customer-profiles-catalog-list-profile-object-type-templates, step task#1, ListProfileObjectTypeTemplates, expected 200, actual 200:
  $.Items[0]: expected {'TemplateId': '_profile', 'SourceName': None, 'SourceObject': None}, got {'TemplateId': 'CTR', 'SourceName': 'Connect', 'SourceObject': 'ContactTraceRecord'}
  $.Items[1]: expected TemplateId '_asset' (no source), got 'CTR-NoInferred'/Connect/ContactTraceRecord
  $.Items[2]: expected '_case', got 'Marketo-Lead'/Marketo/Lead
  $.Items[3]: expected '_order', got 'Salesforce-Account'
  $.Items[4]: expected '_device', got 'Salesforce-Asset'
  $.Items[5]: expected '_webAnalytics', got 'Salesforce-Contact'
  $.Items[6]: expected {'TemplateId': 'WebAnalytics-Clickstream', 'SourceName': 'WebAnalytics', 'SourceObject': 'Clickstream'}, got 'Segment-Identify'/Segment/Identify
  $.Items[7]: expected '_communicationRecord', got 'ServiceNow-Incident'
  $.Items[8]: expected '_airPreference', got 'ServiceNow-System_User'
  $.Items[9]: expected '_hotelPreference', got 'Shopify-Customer'
  ... and expected items at indices 40, 41, 42 have no counterpart in the emulator's shorter list. Diverging keys reported: $.Items[0]-[23], [27]-[35], [40]-[42]. The TemplateId values quoted are the service's fixed catalog ids, not per-run values.

Cause 2 — fixture customer-profiles-object-types-and-recommenders-list-what-the-domain-holds, step task#4, ListProfileObjectTypes, expected 200, actual 200:
  $.Items[0].MaxAvailableProfileObjectCount: missing (expected 1000, got None)

Cause 3 — fixture customer-profiles-profile-object-type-get-list-and-delete, step task#4, ListProfileObjectTypes, expected 200, actual 200:
  $.Items[0].MaxAvailableProfileObjectCount: missing (expected 1000, got None)
  $.Items[0].Tags: missing (expected {}, got None)

Cause 4 — fixture customer-profiles-profile-object-type-get-list-and-delete, step task#8, ListProfileObjectTypes, expected 200, actual 200:
  $.Items[0]: extra (expected None, got {'ObjectTypeName': <the type put earlier in the fixture>, 'Description': 'Loyalty card records for one member', 'CreatedAt': <epoch>, 'LastUpdatedAt': <epoch>}). The expected response holds NO items; the object type name and the timestamps are per-run values and only the emptiness of Items is the requirement.

No status or error-code divergence in any of the four: every step answered 200 as AWS does, and only the body diverges.

## Steps to Reproduce
Cause 1:
1. ListProfileObjectTypeTemplates (no input, paging with MaxResults=100 until NextToken is absent).
2. Expect the service catalog to contain AWS's built-in templates with TemplateId only and no SourceName/SourceObject — _profile, _asset, _case, _order, _device, _webAnalytics, _communicationRecord, _airPreference, _hotelPreference, ... — interleaved in the service's catalog order with connector templates such as TemplateId WebAnalytics-Clickstream (SourceName WebAnalytics, SourceObject Clickstream).
3. Observe a shorter, TemplateId-sorted list of connector templates only (CTR, CTR-NoInferred, Marketo-Lead, Salesforce-*, Segment-Identify, ServiceNow-*, Shopify-*, ...) with no underscore-prefixed template present.

Causes 2 and 3:
1. CreateDomain(DomainName=<unique>, DefaultExpirationDays=1).
2. PutProfileObjectType(DomainName=<domain>, ObjectTypeName=<unique_type>, Description="Loyalty card records for one member", Keys={"_unique": [{"StandardIdentifiers": ["UNIQUE"], "ObjectTypeKeyName": "cardNumber"}]}) with NO MaxProfileObjectCount and NO Tags.
3. ListProfileObjectTypes(DomainName=<domain>).
   Expect Items[0].MaxAvailableProfileObjectCount = 1000 and Items[0].Tags = {}.
   Observe both members absent from the serialized item.

Cause 4:
1. Continue from step 3 above: DeleteProfileObjectType(DomainName=<domain>, ObjectTypeName=<unique_type>) — answers 200 with the delete acknowledgement.
2. GetProfileObjectType(DomainName=<domain>, ObjectTypeName=<unique_type>) — answers ResourceNotFoundException (404), as AWS does.
3. ListProfileObjectTypes(DomainName=<domain>).
   Expect an empty Items list.
   Observe the deleted object type still listed.
