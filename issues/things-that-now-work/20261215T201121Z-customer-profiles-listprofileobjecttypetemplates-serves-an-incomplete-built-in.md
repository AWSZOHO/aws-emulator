Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-catalog-list-profile-object-type-templates
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-catalog-list-profile-object-type-templates
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListProfileObjectTypeTemplates|2xx->2xx|$.Items[*]
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 1d54b67c47b7c5dadf9d9682a010d88f256a2a34

# customer-profiles ListProfileObjectTypeTemplates serves an incomplete built-in template catalog

> _Note: this issue was identified against the code base at commit `1d54b67c47b7c5dadf9d9682a010d88f256a2a34`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfileObjectTypeTemplates

## Description
Cause 1 of 1: ListProfileObjectTypeTemplates returns a built-in template catalog that is missing whole families of AWS-published profile-object-type templates, so the list it serves diverges from AWS's from element 17 onward.

AWS: Smithy: ListProfileObjectTypeTemplates GET /templates -> 200, output ListProfileObjectTypeTemplatesResponse { Items: ProfileObjectTypeTemplateList, NextToken }, each item a ListProfileObjectTypeTemplateItem { TemplateId, SourceName, SourceObject } (all @length 1..64, @pattern ^[a-zA-Z0-9_-]+$). The model does not enumerate which templates exist, so the contents are recorded behavior only. The recording shows AWS serving a catalog that, besides the Connect/Marketo/Salesforce/Segment/Shopify templates the emulator already has, also contains:
  - the bare `_contact` template, which has a TemplateId but NO SourceName and NO SourceObject (both members are absent/None in the recorded item);
  - the Campaign family: Campaign-Email (SourceName 'Campaign', SourceObject 'Email'), Campaign-SMS ('Campaign'/'SMS'), Campaign-Telephony ('Campaign'/'Telephony'), Campaign-WhatsApp ('Campaign'/'WhatsApp'), Campaign-WebNotification ('Campaign'/'WebNotification'), Campaign-Orchestration ('Campaign'/'Orchestration');
  - the Zendesk family: Zendesk-users (SourceName 'Zendesk', SourceObject 'users'), Zendesk-tickets ('Zendesk'/'tickets');
  - a CTR entry carrying SourceName 'CTR' / SourceObject 'CTR'.
The catalog is a fixed, service-published set: it is identical for every account and does not depend on the caller's domains, so the whole set — not one recording's slice of it — is the requirement. ListProfileObjectTypeTemplateItem makes SourceName and SourceObject optional, so a template such as `_contact` that AWS publishes with neither must be serialized with those members absent rather than back-filled.

Emulator: elements 0..16 of Items agree, then the emulator's list simply runs on through the templates it does know while AWS's continues into the families above, so every index from 17 on carries a different template. At index 17 AWS has `_contact` and the emulator has {TemplateId 'CTR', SourceName 'Connect', SourceObject 'ContactTraceRecord'}; at 18 AWS has Campaign-Email and the emulator has 'CTR-NoInferred'; at 19 AWS has Campaign-SMS and the emulator has 'Marketo-Lead'; at 20..22 AWS has Campaign-Telephony/Campaign-WhatsApp/Campaign-WebNotification and the emulator has Salesforce-Account/Salesforce-Asset/Salesforce-Contact; at 23 AWS has Campaign-Orchestration and the emulator has Segment-Identify; at 27..28 AWS has Zendesk-users/Zendesk-tickets and the emulator has Shopify-DraftOrder/Shopify-Order; indices 24, 25, 29..35 and 40..42 diverge the same way. The replay reports these as `$.Items[17]`..`$.Items[42]` missing/replaced, status 200 vs 200 — the shape and status are right, only the catalog's membership is wrong. The emulator's list is short by the `_contact`, Campaign-* and Zendesk-* templates.

Why: a client that enumerates the template catalog to discover which object types it can instantiate — the normal way to pick a TemplateId for PutProfileObjectType / GetProfileObjectTypeTemplate — is told the Campaign, Zendesk and `_contact` templates do not exist on this service. Connect Campaigns and Zendesk ingestion flows therefore cannot be set up at all against the emulator, and a client that paginates or indexes into Items (MaxResults is capped at 100 and the real catalog is longer than the emulator's) reads a different template at every position past 16, so template-by-ordinal selection silently resolves to the wrong object type. Code that round-trips a TemplateId from the listing into GetProfileObjectTypeTemplate also cannot reach any of the absent templates.

Fix: the ListProfileObjectTypeTemplates handler's static built-in template catalog (the seeded list of ProfileObjectTypeTemplate entries the operation reads) — it must carry AWS's full published set, including the `_contact` entry serialized with SourceName and SourceObject absent, the six Campaign-* entries, the two Zendesk-* entries and the CTR/CTR entry, in AWS's order; GetProfileObjectTypeTemplate must resolve the same ids rather than 404 on them.

Traces: customer-profiles-catalog-list-profile-object-type-templates#task#1 (the only step in the corpus that lists the template catalog). No open issue owns this step: the replay reports owned_by empty for it. The open issues 'Customer Profiles responses omit modeled output members AWS always serializes' (20261209T104327Z) and 'customer-profiles ListCalculatedAttributeDefinitions serves an incomplete catalog of AWS built-in calculated attributes' (20261214T081930Z) are adjacent in kind but cover ListCalculatedAttributeDefinitions / omitted members on other operations, not the profile-object-type-template catalog.

## Evidence
Fixture customer-profiles-catalog-list-profile-object-type-templates, step task#1, GET /templates -> 200 (status matches; body diverges).

Expected (AWS, from the recording) vs actual (emulator), by index:
  Items[17] expected {'TemplateId': '_contact', 'SourceName': None, 'SourceObject': None}  | got {'TemplateId': 'CTR', 'SourceName': 'Connect', 'SourceObject': 'ContactTraceRecord'}
  Items[18] expected {'TemplateId': 'Campaign-Email', 'SourceName': 'Campaign', 'SourceObject': 'Email'} | got {'TemplateId': 'CTR-NoInferred', 'SourceName': 'Connect', 'SourceObject': 'ContactTraceRecord'}
  Items[19] expected {'TemplateId': 'Campaign-SMS', 'SourceName': 'Campaign', 'SourceObject': 'SMS'} | got {'TemplateId': 'Marketo-Lead', 'SourceName': 'Marketo', 'SourceObject': 'Lead'}
  Items[20] expected {'TemplateId': 'Campaign-Telephony', 'SourceName': 'Campaign', 'SourceObject': 'Telephony'} | got {'TemplateId': 'Salesforce-Account', 'SourceName': 'Salesforce', 'SourceObject': 'Account'}
  Items[21] expected {'TemplateId': 'Campaign-WhatsApp', 'SourceName': 'Campaign', 'SourceObject': 'WhatsApp'} | got {'TemplateId': 'Salesforce-Asset', 'SourceName': 'Salesforce', 'SourceObject': 'Asset'}
  Items[22] expected {'TemplateId': 'Campaign-WebNotification', 'SourceName': 'Campaign', 'SourceObject': 'WebNotification'} | got {'TemplateId': 'Salesforce-Contact', 'SourceName': 'Salesforce', 'SourceObject': 'Contact'}
  Items[23] expected {'TemplateId': 'Campaign-Orchestration', 'SourceName': 'Campaign', 'SourceObject': 'Orchestration'} | got {'TemplateId': 'Segment-Identify', 'SourceName': 'Segment', 'SourceObject': 'Identify'}
  Items[27] expected {'TemplateId': 'Zendesk-users', 'SourceName': 'Zendesk', 'SourceObject': 'users'} | got {'TemplateId': 'Shopify-DraftOrder', 'SourceName': 'Shopify', 'SourceObject': 'DraftOrder'}
  Items[28] expected {'TemplateId': 'Zendesk-tickets', 'SourceName': 'Zendesk', 'SourceObject': 'tickets'} | got {'TemplateId': 'Shopify-Order', 'SourceName': 'Shopify', 'SourceObject': 'Order'}
  Items[29] expected {'TemplateId': 'CTR', 'SourceName': 'CTR', 'SourceObject': 'CTR'} | got a later emulator template
  Items[24], [25], [30]..[35], [40]..[42] diverge the same way.

Replay divergence_key: service=customer-profiles|ListProfileObjectTypeTemplates|status=200->200|keys=$.Items[17],$.Items[18],$.Items[19],$.Items[20],$.Items[21],$.Items[22],$.Items[23],$.Items[24],$.Items[25],$.Items[27],$.Items[28],$.Items[29],$.Items[30],$.Items[31],$.Items[32],$.Items[33],$.Items[34],$.Items[35],$.Items[40],$.Items[41],$.Items[42]
verdict: mismatch; owned_by: [] (net-new); stub_path: "" (operation is implemented).

Model basis: Smithy ListProfileObjectTypeTemplates GET /templates, output Items: ProfileObjectTypeTemplateList of ListProfileObjectTypeTemplateItem {TemplateId, SourceName, SourceObject} — SourceName/SourceObject are NOT required, which is how AWS serves `_contact` with both absent.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture customer-profiles-catalog-list-profile-object-type-templates.
2. At step task#1 the fixture issues GET /templates (ListProfileObjectTypeTemplates) with no NextToken and no MaxResults.
3. Compare the returned Items list to the recorded one element by element. Elements 0..16 agree; element 17 onward diverges.
4. Confirm specifically that no element of the emulator's Items has TemplateId '_contact', 'Campaign-Email', 'Campaign-SMS', 'Campaign-Telephony', 'Campaign-WhatsApp', 'Campaign-WebNotification', 'Campaign-Orchestration', 'Zendesk-users' or 'Zendesk-tickets', and that no element carries TemplateId 'CTR' with SourceName 'CTR'/SourceObject 'CTR'.
5. Equivalently, call GetProfileObjectTypeTemplate with TemplateId 'Campaign-Email' or '_contact' and observe that the emulator cannot resolve a template AWS publishes.
6. Also confirm the `_contact` item, once present, serializes with SourceName and SourceObject ABSENT rather than filled in.
