Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-form-create-list-export
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-form-create-list-export
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|CreateForm|4xx->4xx|$.errors.fields.formToCreate.formActionType.message
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 5316cc3317dcafe2be10e6b348de68deda499c18

# CreateForm body-rejection document words the admitted enum values differently from the recorded refusal

> _Note: this issue was identified against the code base at commit `5316cc3317dcafe2be10e6b348de68deda499c18`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateForm

## Description
Cause 1 of 1: the per-member field of the HTTP 400 body-rejection document CreateForm answers for a `formActionType` outside its enum carries a `message` that does not match the recorded refusal's.

AWS: `CreateFormData$formActionType` is `@required` and targets the enum `FormActionType`, whose value set is exactly `create`, `update` (Smithy: CreateForm input member `formToCreate` is the `@httpPayload`, target `CreateFormData`; `CreateFormData.formActionType` -> enum `FormActionType` values [create, update]; the operation's modelled client refusal is `InvalidParameterException`, httpError 400). The model says nothing about the document AWS's fronting layer answers for an out-of-enum BODY value, so for that document this is recorded behavior only: the recording for this step is an untyped HTTP 400 that names no error shape and whose body hangs the rejected members under `errors.fields`, with one field keyed by the full dotted member path of the offending member of the body's own shape (`formToCreate.formActionType`) carrying that member's `message` and the `value` the caller sent. At that field the replay finds the `value` (the string the request carried for `formActionType`) agreeing and only `message` diverging. In that message the FIXED text is the sentence prefix `should be one of the following; ` followed by a bracketed list of single-quoted values; the VARIABLE parts are the values the violated member's target enum declares, in model order (here `create` and `update`, taken from the model, not from one recording) and, in the sibling `value` member, the value the request sent. The separator between two listed values is part of that fixed text and is what the recorded refusal fixes; the emulator's own source states that no multi-value refusal was ever recorded.

Emulator: the step is answered 400, as recorded, and the document's shape, its `errors.message` sentence (`One or more request parameters were not valid`), its bound-member field (`formToCreate`) and the echoed `value` all agree -- the replay reports exactly one diverging key, `$.errors.fields.formToCreate.formActionType.message` (verdict `mismatch`, expected status 400, actual status 400; the harness renders this dotted-keyed leaf as `expected None, got None` because it resolves `formToCreate.formActionType` as two path steps). The emulator builds that message as `format!("{ONE_OF_PREFIX}{}", admitted(allowed))`, i.e. `should be one of the following; ` plus `admitted()`'s list, and `admitted()` joins the quoted values with `", "` -- a comma AND a space. Its own doc comment concedes the separator is not recorded: "The recorded refusal carries a one-value set (`['DataStore']`), so the quoting and the brackets are recorded; the separator between two values is not, and `, ` is this emulator's reading of that one-element form." `FormActionType` is a two-value enum, so this fixture step is the first replayed refusal where that invented separator is observable, and it is the one key that diverges. Hypothesis: the recorded refusal lists the two values with no space after the comma (`['create','update']`), which is the only remaining difference once the prefix, the quoting, the brackets, the value order and the echoed value all agree.

Why: a client -- and the Amplify Studio console, which the emulator's own notes say reads this document -- parses `errors.fields` to learn which input member was rejected and what that member admits. A caller that matches, logs or re-presents the admitted-value list gets a list AWS never emits, so a test asserting the refusal text for any multi-value enum member passes against AWS and fails against the emulator (or is written to the emulator's wording and then fails in production). Because the same `admitted()` output is also embedded in the bound member's issues text, every multi-value enum refusal of every operation served behind this layer (CreateForm/UpdateForm `formActionType`, `labelDecorator`, the codegen job's `renderConfig` members, the generic data field data types) carries the same wrong list.

Fix: the body-rejection document's wording helper in this service's request-validation layer -- the function that renders an enum's admitted values for an issue -- not the handler and not the state: make the separator between listed values the one the recorded refusal uses, and keep the single quoting, the brackets and the model's declaration order. The same helper feeds both the per-member field's `message` and the issue array embedded in the bound member's field, so both are corrected at once; the unit rows that assert the `", "` join must move with it.

Traces: amplifyuibuilder-form-create-list-export#task#6 (CreateForm, expected 400, actual 400, diverging key `$.errors.fields.formToCreate.formActionType.message`); cluster affected_count 1, no other member.

## Evidence
Replay divergence (trace set simparity-wire-aws-v1), cluster `service=amplifyuibuilder|CreateForm|status=400->400|keys=$.errors.fields.formToCreate.formActionType.message`:
  fixture_id: amplifyuibuilder-form-create-list-export
  step_key:   task#6
  verdict:    mismatch, expected_status 400, actual_status 400
  detail:     $.errors.fields.formToCreate.formActionType.message: value_mismatch (expected None, got None)
  owned_by:   [] (no open issue carries this replay key), stub_path: ""

Only the `message` of the dotted per-member field diverges: the status, the untyped envelope, `errors.message`, the bound-member field `formToCreate` and the echoed `value` are not reported, so they agree.

Expected (AWS, per the recording + model value set): at `errors.fields["formToCreate.formActionType"]`, `message` = the fixed sentence `should be one of the following; ` followed by the bracketed, single-quoted list of the values `FormActionType` declares (`create`, `update`), separated as the recorded refusal separates them; `value` = the string the request sent for `formActionType`.

Actual (emulator): the same field with `message` = `should be one of the following; ['create', 'update']` -- the list joined with a comma and a space by the layer's wording helper.

Emulator source backing the actual string (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/service/request_validation.rs):
  - lines 115-124, `admitted()`: doc states "The recorded refusal carries a one-value set (`['DataStore']`), so the quoting and the brackets are recorded; the separator between two values is not, and `, ` is this emulator's reading of that one-element form." and the body is `format!("[{}]", listed.join(", "))`.
  - lines 102-105: `ISSUES_PREFIX` / `ONE_OF_PREFIX = "should be one of the following; "`.
  - lines 144-158, `described()`: `message` = `format!("{ONE_OF_PREFIX}{}", admitted(allowed))`, `value` = the submitted echo.
  - lines 196-221, `offending_members()` + 227-238, `is_a_member_of_the_body()`: a direct member of the body's own shape such as `formToCreate.formActionType` is keyed by its full dotted path, which is the field this divergence points at.
  - lines 810-861, `a_member_of_the_bodys_own_shape_is_a_field_of_its_own` and 464-529 row "another operation's payload member" (`formToCreate.formActionType`, admits [create, update], sent "destroy"): the suite pins the `", "`-joined wording, so it is asserted, not accidental.

Model (smithy_query, services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
  - CreateForm: POST /app/{appId}/environment/{environmentName}/forms, `formToCreate` @httpPayload @required -> CreateFormData; errors InvalidParameterException (400), ResourceConflictException (409), ServiceQuotaExceededException (402), InternalServerException (500).
  - CreateFormData.formActionType: @required, target enum FormActionType, values ["create", "update"].

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Look at fixture `amplifyuibuilder-form-create-list-export`, step `task#6`: a CreateForm whose `formToCreate.formActionType` carries a value outside the enum's value set (the model admits only `create` and `update`).
3. Equivalently by hand: POST /app/<appId>/environment/<environmentName>/forms with a body whose `formActionType` is any string other than `create` or `update` and whose other required members are well-formed.
4. Observe HTTP 400 with the untyped `{"errors":{"message":"One or more request parameters were not valid","fields":{...}}}` document, as recorded.
5. Read `errors.fields["formToCreate.formActionType"]` (one JSON key containing a dot, not two nested objects). Its `value` echoes what was sent and matches the recording; its `message` is `should be one of the following; ['create', 'update']`.
6. Compare that message with the recorded refusal's: the two differ only in the fixed text that separates the two listed values, which is the part services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/service/request_validation.rs:118-124 documents as never having been recorded.
7. The same wording is reachable for every other multi-value enum member of a body served behind this layer (e.g. `codegenJobToCreate.renderConfig.react.module` admitting [es2020, esnext]), so the fix must be made in `admitted()` rather than per operation.
