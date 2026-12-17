Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-hub-content-notebook-import-describe-delete
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-hub-content-notebook-import-describe-delete sagemaker-hub-content-version-resolution sagemaker-hub-content-update-metadata sagemaker-hub-content-reference-to-public-model
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|ImportHubContent|4xx->2xx|$.__type
Issue-Key: sagemaker|ImportHubContent|4xx->2xx|$.message
Issue-Key: sagemaker|ImportHubContent|4xx->2xx|status
Issue-Key: sagemaker|ImportHubContent|2xx->4xx|$.HubArn
Issue-Key: sagemaker|ImportHubContent|2xx->4xx|$.HubContentArn
Issue-Key: sagemaker|ImportHubContent|2xx->4xx|status
Issue-Key: sagemaker|DescribeHubContent|2xx->2xx|$.DocumentSchemaVersion
Issue-Key: sagemaker|DescribeHubContent|2xx->2xx|$.HubContentArn
Issue-Key: sagemaker|DescribeHubContent|4xx->2xx|$
Issue-Key: sagemaker|DescribeHubContent|4xx->2xx|$.Message
Issue-Key: sagemaker|DescribeHubContent|4xx->2xx|$.__type
Issue-Key: sagemaker|DescribeHubContent|4xx->2xx|status
Issue-Key: sagemaker|DeleteHub|2xx->4xx|status
Issue-Key: sagemaker|DescribeHubContent|2xx->4xx|$
Issue-Key: sagemaker|DescribeHubContent|2xx->4xx|$.CreatedBy
Issue-Key: sagemaker|DescribeHubContent|2xx->4xx|$.HubArn
Issue-Key: sagemaker|DescribeHubContent|2xx->4xx|$.HubContentArn
Issue-Key: sagemaker|DescribeHubContent|2xx->4xx|$.HubContentName
Issue-Key: sagemaker|DescribeHubContent|2xx->4xx|$.HubContentStatus
Issue-Key: sagemaker|DescribeHubContent|2xx->4xx|$.HubContentType
Issue-Key: sagemaker|DescribeHubContent|2xx->4xx|$.HubContentVersion
Issue-Key: sagemaker|DescribeHubContent|2xx->4xx|$.HubName
Issue-Key: sagemaker|DescribeHubContent|2xx->4xx|$.LastModifiedBy
Issue-Key: sagemaker|DescribeHubContent|2xx->4xx|$.SageMakerPublicHubContentArn
Issue-Key: sagemaker|DescribeHubContent|2xx->4xx|status
Issue-Key: sagemaker|DescribeHubContent|2xx->2xx|$
Issue-Key: sagemaker|DescribeHubContent|2xx->2xx|$.HubContentDescription
Issue-Key: sagemaker|DescribeHubContent|2xx->2xx|$.HubContentDisplayName
Issue-Key: sagemaker|DescribeHubContent|2xx->2xx|$.HubContentMarkdown
Issue-Key: sagemaker|DescribeHubContent|2xx->2xx|$.HubContentSearchKeywords[*]
Issue-Key: sagemaker|DescribeHubContent|2xx->2xx|$.SupportStatus
Issue-Key: sagemaker|DescribeHubContent|2xx->2xx|$.HubContentDocument
Issue-Key: sagemaker|DescribeHubContent|2xx->2xx|$.HubContentVersion
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: cf0f3ad5bf78d86ef4d5c820fb25f8300622a99f

# SageMaker hub-content import, update, version resolution and delete all diverge from AWS

> _Note: this issue was identified against the code base at commit `cf0f3ad5bf78d86ef4d5c820fb25f8300622a99f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportHubContent

## Description
The SageMaker hub-content store diverges from AWS at every edge of its lifecycle: imports are not validated against the content type's document validator, a valid import is then refused, updates never reach the store, an explicit HubContentVersion is ignored in favour of the latest version, deletes do not remove anything, a model reference is never readable, and DeleteHub then refuses. 9 net-new causes, all on the sagemaker service. Related open issues — "SageMaker hub content references are refused and hub-content ListTags fails" (20261210T034307Z-sagemaker-hub-content-references-are-refused-and-hub.md), "sagemaker: 10 net-new causes — public-hub content references are refused..." (20261209T113836Z-sagemaker-10-net-new-causes-public-hub-content.md), "SageMaker Update operations are accepted but never change the stored resource" (20261210T034307Z-sagemaker-update-operations-are-accepted-but-never-change.md) and "SageMaker stop and delete transitions leave the resource in its previous state" (20261210T034307Z-sagemaker-stop-and-delete-transitions-leave-the-resource.md) — describe neighbouring faults but none of them carries the replay keys below, so all 9 causes are net-new and each must be closed on its own.

Cause 1 of 9 — ImportHubContent accepts a DocumentSchemaVersion for which no document validator exists.
AWS: Smithy ImportHubContent requires HubContentName, HubContentType (enum), DocumentSchemaVersion (@length 5-14, @pattern ^\d{1,4}.\d{1,4}.\d{1,4}$), HubName and HubContentDocument; modeled errors are ResourceInUse, ResourceLimitExceeded and ResourceNotFound (all HTTP 400). Beyond the pattern, AWS checks the requested schema version against the document validator registered for the requested HubContentType and refuses an unregistered pair with HTTP 400 __type ValidationException and message "Document validator does not exist for content type <HubContentType> with version <DocumentSchemaVersion>." — fixed text "Document validator does not exist for content type ", " with version " and the terminating "."; the two variable parts are the HubContentType and DocumentSchemaVersion taken verbatim from the request (recorded behavior for the text; the schema-version rule is not expressed in the model).
Emulator: answers HTTP 200, omits __type and message, and imports the content, storing DocumentSchemaVersion as the unsupported value.
Why: a client gets a hub-content item AWS would never create. Every later describe reports a schema version no validator exists for, and because the name is now taken the subsequent legitimate import collides (cause 2), so the whole hub-content flow diverges from the first call onward.
Fix: the ImportHubContent handler's validation — reject a (HubContentType, DocumentSchemaVersion) pair with no registered validator before writing state.
Traces: sagemaker-hub-content-notebook-import-describe-delete#task#4; also sagemaker-hub-content-version-resolution#task#9.

Cause 2 of 9 — ImportHubContent refuses a valid import with HTTP 400 instead of creating the content version.
AWS: Smithy ImportHubContent's output requires both HubArn and HubContentArn; a valid import answers HTTP 200 with the hub ARN and the versioned hub-content ARN of the form arn:aws:sagemaker:<region>:<account>:hub-content/<HubName>/<HubContentType>/<HubContentName>/<version>. Re-importing the same HubContentName into the same hub is a versioning operation for AWS, not a conflict.
Emulator: answers HTTP 400 and omits both HubArn and HubContentArn, so no content version is created and the ARN the rest of the flow captures is empty.
Why: a client cannot import hub content at all on this path; every downstream describe/update/delete addressed by the returned ARN has nothing to address.
Fix: the ImportHubContent handler and the hub-content state's version keying — an import of an existing HubContentName must mint the next version rather than refuse.
Traces: sagemaker-hub-content-notebook-import-describe-delete#task#5.

Cause 3 of 9 — DescribeHubContent reports the wrong DocumentSchemaVersion and the wrong HubContentArn after import.
AWS: Smithy DescribeHubContent returns DocumentSchemaVersion and HubContentArn as required members; both echo what the accepted import stored — the DocumentSchemaVersion supplied on that import, and the versioned HubContentArn the import returned.
Emulator: serves DocumentSchemaVersion 2.0.0 where the import that AWS accepts supplied 1.0.0, and a HubContentArn that is not the one the import returned.
Why: a client reading the content back cannot trust either the schema version it must use to parse HubContentDocument or the ARN it must use for tagging and reference operations.
Fix: the DescribeHubContent handler's state read/serializer — it must echo the stored import's schema version and the canonical versioned ARN.
Traces: sagemaker-hub-content-notebook-import-describe-delete#task#6.

Cause 4 of 9 — after DeleteHubContent, DescribeHubContent still serves the content with HTTP 200 instead of refusing.
AWS: Smithy DeleteHubContent requires HubName, HubContentType, HubContentName and HubContentVersion and returns an empty body; DescribeHubContent's only modeled error is ResourceNotFound (HTTP 400). Once the version is deleted, a describe of it answers HTTP 400 with __type "ResourceNotFound" and message "Hub content with name <HubContentName> does not exist." — fixed text "Hub content with name " and " does not exist.", with the HubContentName from the request as the only variable part.
Emulator: keeps answering HTTP 200 with the full content record (HubContentName, HubContentArn, HubContentVersion, HubContentStatus Available, document, keywords, timestamps), omitting __type and Message; the not-found poll is exhausted after 40 attempts without ever seeing the refusal.
Why: delete is not observable. A client that deletes hub content and waits for the describe to refuse hangs, and anything that treats a successful describe as "still present" sees a resource AWS has removed.
Fix: the DeleteHubContent handler's state mutation (remove the version) and the DescribeHubContent not-found path that must then refuse.
Traces: sagemaker-hub-content-notebook-import-describe-delete#task#11.

Cause 5 of 9 — DeleteHub refuses with HTTP 400 where AWS deletes the hub and returns HTTP 200.
AWS: Smithy DeleteHub takes HubName (HubNameOrArn) and returns an empty body; its modeled errors are ResourceInUse and ResourceNotFound (both HTTP 400). A hub whose content has been deleted is deletable and answers HTTP 200 with no body.
Emulator: answers HTTP 400, leaving the hub in place. Hypothesis: the hub is still considered to hold content because cause 4 never removed the hub-content versions, so the handler takes its in-use branch.
Why: hubs leak. A client cannot tear down a hub it created, so repeated runs collide on the hub name and no cleanup path exists.
Fix: the DeleteHub handler's in-use precondition and the hub/hub-content state it consults.
Traces: sagemaker-hub-content-notebook-import-describe-delete#teardown#14; the same cluster also covers sagemaker-hub-content-update-metadata#teardown#12 and sagemaker-hub-content-version-resolution#teardown#20.

Cause 6 of 9 — a hub content reference to a public-hub model is never readable: DescribeHubContent refuses it with HTTP 400 ResourceNotFound.
AWS: Smithy CreateHubContentReference takes HubName and SageMakerPublicHubContentArn (@pattern ^arn:...:sagemaker:<region>:aws:hub-content/<hub>/Model/<model>$) and returns HubArn plus HubContentArn; DescribeHubContent then serves the reference with HubContentType "ModelReference", HubContentStatus "Available", the resolved HubContentVersion, the hub's HubArn/HubName, CreatedBy/LastModifiedBy user contexts, and SageMakerPublicHubContentArn echoing the referenced public-hub content ARN.
Emulator: answers HTTP 400 with {"__type": "ResourceNotFound", "Message": "Hub content with name <HubContentName> does not exist."} for the entire poll window (37 attempts), so none of those members is ever served and HubContentStatus never reaches Available.
Why: the JumpStart/public-hub reference workflow — reference a public model into a private hub, then describe it to resolve its version and ARN — cannot complete.
Fix: the CreateHubContentReference handler's state write and the DescribeHubContent read path for ModelReference content.
Traces: sagemaker-hub-content-reference-to-public-model#task#4.

Cause 7 of 9 — UpdateHubContent is accepted but DescribeHubContent keeps serving the pre-update record.
AWS: Smithy UpdateHubContent takes HubName, HubContentName, HubContentType, HubContentVersion plus the mutable members HubContentDisplayName, HubContentDescription, HubContentMarkdown, HubContentSearchKeywords and SupportStatus, and returns HubArn/HubContentArn; a following DescribeHubContent reflects every member the update set, with LastModifiedTime advanced.
Emulator: the describe keeps the pre-update HubContentDisplayName and HubContentDescription, omits HubContentMarkdown entirely, keeps the pre-update HubContentSearchKeywords list (the added keyword is missing) and keeps SupportStatus "Supported" instead of the updated value; the poll for the updated record is capped at 60s.
Why: a client cannot edit hub-content metadata — deprecating an item (SupportStatus Deprecated plus a retirement markdown/description) silently has no effect, and anything that reads the item back to confirm the edit loops forever.
Fix: the UpdateHubContent handler's state mutation (it must write the supplied members onto the stored version) and the DescribeHubContent read that serves them.
Traces: sagemaker-hub-content-update-metadata#task#9.

Cause 8 of 9 — the teardown describe after DeleteHubContent likewise returns HTTP 200 with the full record instead of the modeled refusal.
AWS: after DeleteHubContent removes the version, DescribeHubContent for that version answers HTTP 400 with error code ResourceNotFound (the only error DescribeHubContent models) and the message "Hub content with name <HubContentName> does not exist."
Emulator: answers HTTP 200 with the complete stored record (HubContentStatus Available, unchanged document, keywords and timestamps) and no error code; the not-found poll is exhausted after 21 attempts.
Why: the same unobservable-delete defect reached by a second, independent path — a teardown that waits for the content to disappear never finishes, so dependent cleanup (DeleteHub, cause 5) never runs.
Fix: the DeleteHubContent handler's state mutation and the DescribeHubContent not-found path.
Traces: sagemaker-hub-content-update-metadata#teardown#11; the same cluster also covers sagemaker-hub-content-version-resolution#teardown#19.

Cause 9 of 9 — DescribeHubContent ignores an explicit HubContentVersion and serves the latest version instead.
AWS: Smithy DescribeHubContent takes an optional HubContentVersion (@length 5-14, @pattern ^\d{1,4}.\d{1,4}.\d{1,4}$). When it is supplied, AWS resolves exactly that version and returns its HubContentVersion, its versioned HubContentArn (…/<HubContentName>/<that version>), and that version's own HubContentDisplayName and HubContentDocument. Only when the member is omitted does AWS resolve the latest version.
Emulator: returns the newest version regardless — the later version number, that version's ARN suffix, and the later version's display name and document.
Why: version pinning is broken. A client that pins an older hub-content version (to reproduce a run or to roll back) silently receives the newest artifact location and metadata, so it executes a different notebook/model than it asked for.
Fix: the DescribeHubContent handler's version resolution — an explicitly supplied HubContentVersion must select that stored version rather than falling through to the latest.
Traces: sagemaker-hub-content-version-resolution#task#14.

## Evidence
Cause 1 — sagemaker-hub-content-notebook-import-describe-delete#task#4, ImportHubContent: expected HTTP 400 with $.__type "ValidationException" and $.message "Document validator does not exist for content type Notebook with version 2.0.0."; actual HTTP 200 with both members missing. Fixed text: "Document validator does not exist for content type " / " with version " / "."; variable parts: HubContentType and DocumentSchemaVersion from the request.

Cause 2 — …#task#5, ImportHubContent: expected HTTP 200 with $.HubArn (arn:aws:sagemaker:<region>:<account>:hub/<HubName>) and $.HubContentArn (…:hub-content/<HubName>/Notebook/<HubContentName>/1.0.0); actual HTTP 400 with both missing.

Cause 3 — …#task#6, DescribeHubContent: $.DocumentSchemaVersion expected "1.0.0", actual "2.0.0"; $.HubContentArn expected the ARN returned by the accepted import, actual a different versioned ARN.

Cause 4 — …#task#11, DescribeHubContent after DeleteHubContent: expected HTTP 400 with $.__type "ResourceNotFound" and $.Message "Hub content with name <HubContentName> does not exist."; actual HTTP 200 with the full record (HubContentStatus "Available", HubContentArn, HubContentVersion, document, keywords, CreationTime/LastModifiedTime, CreatedBy/LastModifiedBy) and no error code — poll gave up after 40 attempts.

Cause 5 — …#teardown#14, DeleteHub: expected HTTP 200 (empty body); actual HTTP 400. Cluster also covers sagemaker-hub-content-update-metadata#teardown#12 and sagemaker-hub-content-version-resolution#teardown#20.

Cause 6 — sagemaker-hub-content-reference-to-public-model#task#4, DescribeHubContent: expected HTTP 200 with HubContentType "ModelReference", HubContentStatus "Available", HubContentName, HubContentVersion, HubArn, HubName, CreatedBy/LastModifiedBy and SageMakerPublicHubContentArn (arn:aws:sagemaker:<region>:aws:hub-content/SageMakerPublicHub/Model/<model>/<version>); actual HTTP 400 {"__type": "ResourceNotFound", "Message": "Hub content with name <HubContentName> does not exist."} with every member missing and HubContentStatus never reaching Available after 37 attempts.

Cause 7 — sagemaker-hub-content-update-metadata#task#9, DescribeHubContent after UpdateHubContent: $.HubContentDisplayName expected the updated name, actual the pre-update name; $.HubContentDescription expected the updated description, actual the pre-update one; $.HubContentMarkdown expected the updated markdown, actual missing; $.HubContentSearchKeywords[1] expected the added keyword, actual absent; $.SupportStatus expected "Deprecated", actual "Supported"; poll capped at 60s.

Cause 8 — sagemaker-hub-content-update-metadata#teardown#11, DescribeHubContent after DeleteHubContent: expected HTTP 400 with error code ResourceNotFound; actual HTTP 200 with the full stored record and no error code — poll gave up after 21 attempts. Cluster also covers sagemaker-hub-content-version-resolution#teardown#19.

Cause 9 — sagemaker-hub-content-version-resolution#task#14, DescribeHubContent with HubContentVersion pinned to the older version: $.HubContentVersion expected "1.0.0", actual "1.1.0"; $.HubContentArn expected …/<HubContentName>/1.0.0, actual …/<HubContentName>/1.1.0; $.HubContentDisplayName expected the v1 display name, actual the v2 one; $.HubContentDocument expected the v1 NotebookLocation, actual the v2 NotebookLocation.

## Steps to Reproduce
1. Replay fixtures sagemaker-hub-content-notebook-import-describe-delete, sagemaker-hub-content-update-metadata, sagemaker-hub-content-version-resolution and sagemaker-hub-content-reference-to-public-model against the emulator.
2. Cause 1: CreateHub, then ImportHubContent with HubContentType Notebook and DocumentSchemaVersion 2.0.0 (no validator registered for that pair). Observe HTTP 200 and a stored item instead of HTTP 400 ValidationException "Document validator does not exist for content type Notebook with version 2.0.0.".
3. Cause 2: ImportHubContent for the same HubContentName with DocumentSchemaVersion 1.0.0. Observe HTTP 400 with no HubArn/HubContentArn instead of HTTP 200 with the versioned ARN.
4. Cause 3: DescribeHubContent for that name. Observe DocumentSchemaVersion 2.0.0 and a HubContentArn other than the one the accepted import returned.
5. Causes 4 and 8: DeleteHubContent (HubName, HubContentType, HubContentName, HubContentVersion), then poll DescribeHubContent for the same version. Observe repeated HTTP 200 with the full record instead of HTTP 400 ResourceNotFound "Hub content with name <name> does not exist.".
6. Cause 5: DeleteHub for that hub. Observe HTTP 400 instead of HTTP 200.
7. Cause 6: CreateHubContentReference with a SageMakerPublicHubContentArn of the form arn:aws:sagemaker:<region>:aws:hub-content/SageMakerPublicHub/Model/<model>, then poll DescribeHubContent with HubContentType ModelReference for HubContentStatus Available. Observe a repeated HTTP 400 ResourceNotFound.
8. Cause 7: UpdateHubContent setting HubContentDisplayName, HubContentDescription, HubContentMarkdown, an extra HubContentSearchKeywords entry and SupportStatus Deprecated, then DescribeHubContent. Observe the pre-update values, no HubContentMarkdown and SupportStatus Supported.
9. Cause 9: ImportHubContent twice for one HubContentName (versions 1.0.0 then 1.1.0), then DescribeHubContent with HubContentVersion=1.0.0. Observe the 1.1.0 version, ARN, display name and document.
