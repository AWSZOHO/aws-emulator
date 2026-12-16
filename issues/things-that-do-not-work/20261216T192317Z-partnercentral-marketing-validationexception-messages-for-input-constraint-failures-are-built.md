Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: partnercentral-marketing.campaign-asset-calls-rejected-on-identifier-pattern-before-partner-state partnercentral-marketing.get-campaign-template-uppercase-identifier-rejected partnercentral-marketing.list-campaigns-page-size-above-limit-rejected
Issue-Shape-Id: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Key: partnercentral-marketing.campaign-asset-calls-rejected-on-identifier-pattern-before-partner-state|_pattern_refusal#8|AssertionError|assert (got["code"], got["message"]) == ("ValidationException", want_msg), (
Issue-Key: partnercentral-marketing.get-campaign-template-uppercase-identifier-rejected|run#10|AssertionError|assert head == _ENUM_HEAD, (
Issue-Key: partnercentral-marketing.list-campaigns-page-size-above-limit-rejected|run#6|AssertionError|assert over == expected, f"a page size one past the ceiling drew {over!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Trace-Services: com.amazonaws.partnercentralmarketing#AWSPartnerDemandGenerator
Issue-Commit: c812e1f54a7ee5257bbc78b72e15399e5c2160d1

# ValidationException messages for input-constraint failures are built wrong in three ways (value interpolated, wire-cased member name, anchored pattern)

> _Note: this issue was identified against the code base at commit `c812e1f54a7ee5257bbc78b72e15399e5c2160d1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCampaignAssetExportTask

## Description
Every partnercentral-marketing operation refuses a constraint-violating input with the correct HTTP 400 / ValidationException, but the Message it carries is assembled by the shared request-walk validation layer (`deserialize -> validate -> handle`, see the op-module header docs) in a shape that diverges from AWS in three independent ways. All three reproduce on pattern, enum and range constraints alike, across three different operations, so they are properties of the shared formatter and not of any one handler.

The divergences are counted below. There are 3 causes; all 3 must be closed before this issue is resolved.

--------------------------------------------------
Cause 1 of 3: the rejected value is interpolated into the message, where AWS emits none.

AWS: For this service the constraint-failure message is `1 validation error detected: Value at '<Member>' failed to satisfy constraint: <constraint clause>` -- the fixed text is `1 validation error detected: Value at '`, `' failed to satisfy constraint: `, and the per-constraint clause; the only variable part is the member name (from the request) and the constraint clause's limit/pattern/enum set (from the model). The rejected value itself does not appear. Recorded behavior only (the Smithy model types ValidationException$Message as `ErrorMessage`, len 1..1024, and documents it as prose); the recordings for GetCampaignAssetExportTask, GetCampaignTemplate and ListCampaigns all show the value-less form.

Emulator: splices the offending value in after `Value`, e.g. `1 validation error detected: Value 'etsk-k01e987b7a35!' at '...'`, `Value 'sandbox' at '...'`, `Value '101' at '...'`.

Why: a client (or a partner-facing UI) that matches or displays the documented message text does not recognise the emulator's message, and the emulator echoes caller-supplied input back into an error body that AWS keeps free of it.

Fix: the constraint-failure message builder in the shared validation stage of the generated request walk (the stage the per-op module header calls `validate`), not in any one op handler -- the template must stop interpolating the rejected value.

Traces: partnercentral-marketing.campaign-asset-calls-rejected-on-identifier-pattern-before-partner-state (pattern), partnercentral-marketing.get-campaign-template-uppercase-identifier-rejected (enum), partnercentral-marketing.list-campaigns-page-size-above-limit-rejected (range).

--------------------------------------------------
Cause 2 of 3: the member is named by its wire JSON key (lowerCamelCase) instead of the member name the request uses.

AWS: the message names the member `as the request names it` -- Smithy: ValidationExceptionField$Name documents exactly that (`The member of the request that failed, as the request names it: FieldValues for a template field value, Layout, EmailTarget, Identifier, and so on`), i.e. the PascalCase member name: `CampaignAssetExportTaskIdentifier` (GetCampaignAssetExportTaskRequest), `Catalog` (GetCampaignTemplateRequest), `MaxResults` (ListCampaignsRequest). Nested and list members are named with the same spelling and an index path (`Entries.1.Member.SourceAssetTemplateIdentifier`).

Emulator: emits the serialized wire key instead -- `campaignAssetExportTaskIdentifier`, `catalog`, `maxResults`.

Why: a client that maps the failing field back to the member it set, or that keys its own per-field form errors off that name, cannot match it; the emulator names a key the request's modeled member list does not contain.

Fix: the same shared message builder, plus whatever supplies it the member label -- it must pass the Smithy member name from the input schema, not the jsonName/wire key.

Traces: partnercentral-marketing.campaign-asset-calls-rejected-on-identifier-pattern-before-partner-state, partnercentral-marketing.get-campaign-template-uppercase-identifier-rejected, partnercentral-marketing.list-campaigns-page-size-above-limit-rejected.

--------------------------------------------------
Cause 3 of 3: @pattern constraints are reported with the model's ^...$ anchors still attached.

AWS: the pattern clause is `Member must satisfy regular expression pattern: <pattern>` where <pattern> is the model pattern with its leading `^` and trailing `$` stripped -- e.g. `etsk-[A-Za-z0-9]{13}` for CampaignAssetExportTaskId (Smithy @pattern `^etsk-[A-Za-z0-9]{13}$`), `tmpl-[0-9a-z]{13}` for CampaignTemplateId (`^tmpl-[0-9a-z]{13}$`), `ast-[0-9a-z]{13}` for CampaignAssetId (`^ast-[0-9a-z]{13}$`), `[\x21-\x7E]+` for ClientToken (`^[\x21-\x7E]+$`), `[\w:/+=,.@-]+` for the asset template id, and `arn:[\w+=/,.@-]+:partnercentral:[\w+=/,.@-]*:[0-9]{12}:catalog/([a-zA-Z]+)/campaign/[\w+=,.@-]+` for TaggableResourceArn. The fixed text is the clause; the variable part is the unanchored pattern taken from the model.

Emulator: prints the raw anchored model pattern, `^etsk-[A-Za-z0-9]{13}$`.

Why: a client that compiles or displays the advertised pattern gets a different expression than AWS advertises for the same member.

Fix: the pattern branch of the shared constraint-failure message builder -- strip the anchors when rendering the pattern clause.

Traces: partnercentral-marketing.campaign-asset-calls-rejected-on-identifier-pattern-before-partner-state.

--------------------------------------------------
Not claimed as a cause (never reached): the pattern check goes on to require Reason=FIELD_VALIDATION_FAILED and a FieldList entry {Name: <member>, Message: 'Member must satisfy regular expression pattern: <unanchored pattern>', Code: PATTERN_MISMATCH} -- Smithy models ValidationException$Reason (enum FIELD_VALIDATION_FAILED | CANNOT_PARSE | OTHER | CAMPAIGN_INCOMPLETE) and ValidationException$FieldList, documented as 'Every field that failed, not just the first', and the doc says a caller 'branches on Reason, and where the rejection is attributable to particular fields it reads FieldList rather than parsing Message'. Those assertions sit after the Message assertion that failed, so the replay says nothing yet about whether the emulator populates them; verify them while fixing cause 2.

No open issue covers partnercentral-marketing; the open partnercentral-* issues are for the channel, account, benefits and revenue-measurement services.

## Evidence
Check partnercentral-marketing.campaign-asset-calls-rejected-on-identifier-pattern-before-partner-state -- GetCampaignAssetExportTask with CampaignAssetExportTaskIdentifier='etsk-k01e987b7a35!':
  expected: ValidationException "1 validation error detected: Value at 'CampaignAssetExportTaskIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: etsk-[A-Za-z0-9]{13}"
  actual:   ValidationException "1 validation error detected: Value 'etsk-k01e987b7a35!' at 'campaignAssetExportTaskIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: ^etsk-[A-Za-z0-9]{13}$"
  (all three causes visible at once: interpolated value, lowerCamel member key, anchored pattern)

Check partnercentral-marketing.get-campaign-template-uppercase-identifier-rejected -- GetCampaignTemplate with Catalog='sandbox' (off the AWS|Sandbox enum):
  expected message head: "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [AWS, Sandbox]"
  actual:                "1 validation error detected: Value 'sandbox' at 'catalog' failed to satisfy constraint: Member must satisfy enum value set: [AWS, Sandbox]"

Check partnercentral-marketing.list-campaigns-page-size-above-limit-rejected -- ListCampaigns with MaxResults=101 (model @range 1..100):
  expected: ('ValidationException', "1 validation error detected: Value at 'MaxResults' failed to satisfy constraint: Member must have value less than or equal to 100")
  actual:   ('ValidationException', "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100")

In every case the HTTP status (400) and the error code (ValidationException) match; only the message body diverges. The constant `100`, the enum set `[AWS, Sandbox]`, and the patterns come from the model; the member name comes from the request member; the quoted values ('etsk-k01e987b7a35!', 'sandbox', '101') are per-run request inputs and are not part of the AWS template at all (cause 1).

## Steps to Reproduce
Against the emulator, in us-east-1 (the only Region partnercentral-marketing publishes):

1. Pattern constraint: pcm.get_campaign_asset_export_task(Catalog='AWS', CampaignIdentifier='camp-<13 alnum>', CampaignAssetExportTaskIdentifier='etsk-<12 alnum>!') -- any value violating @pattern ^etsk-[A-Za-z0-9]{13}$. Read Error.Message: it contains the rejected value, spells the member 'campaignAssetExportTaskIdentifier', and prints the pattern anchored. Expected: "1 validation error detected: Value at 'CampaignAssetExportTaskIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: etsk-[A-Za-z0-9]{13}". The same holds for StartCampaignAssetExportTask ClientToken, BatchCreateCampaignAsset Entries[].SourceAssetTemplateIdentifier, DeactivateCampaignAsset CampaignAssetIdentifier and TagResource ResourceArn.

2. Enum constraint: pcm.get_campaign_template(Catalog='sandbox', Identifier='tmpl-<13 lowercase alnum>'). Expected message head "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: Member must satisfy enum value set: [AWS, Sandbox]"; got the value-prefixed, lowercased-member form.

3. Range constraint: pcm.list_campaigns(Catalog='Sandbox', MaxResults=101). Expected "1 validation error detected: Value at 'MaxResults' failed to satisfy constraint: Member must have value less than or equal to 100"; got "Value '101' at 'maxResults' ...". MaxResults=100 must NOT be refused by validation (that part already behaves).

Replay the three checks in trace_ids to confirm.
