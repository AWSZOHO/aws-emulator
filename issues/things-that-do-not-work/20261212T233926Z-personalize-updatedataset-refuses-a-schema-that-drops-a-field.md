Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.users-schema-replacement-dropping-a-field-rejected
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.users-schema-replacement-dropping-a-field-rejected|run#16|AssertionError|assert got == expected, f"dropping LOCALE was answered {got!r}"
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: a353d68180f0e8773bf8c0352c178e579d051fa1

# UpdateDataset refuses a schema that drops a field with CreateSchema's generic "Schema is missing required fields" sentence instead of AWS's "Missing field(s) in new schema: [...]. Deletion of schema fields is not supported yet."

> _Note: this issue was identified against the code base at commit `a353d68180f0e8773bf8c0352c178e579d051fa1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDataset

## Description
Cause 1 of 1: UpdateDataset on an ACTIVE dataset with a replacement schema that omits one of the fields the dataset's current schema declares.

AWS: recorded behavior only for the text. Smithy: UpdateDataset(datasetArn required, schemaArn required) declares InvalidInputException (httpError 400, doc "Provide a valid value for the field or parameter."); `message` is a free-form ErrorMessage, so the model does not state the wording. The operation doc is "Update a dataset to replace its schema with a new or existing one" and AWS documents (https://docs.aws.amazon.com/personalize/latest/dg/updating-dataset-schema.html) that a replacement may only ADD fields. The behavioral check records that AWS answers HTTP 400, error code InvalidInputException, message "Missing field(s) in new schema: [locale]. Deletion of schema fields is not supported yet.". Fixed text of that template: "Missing field(s) in new schema: [" + the omitted field names + "]. Deletion of schema fields is not supported yet." — i.e. two sentences, the second one invariant. The only variable part is the list of omitted field names, taken from the difference between the dataset's current schema and the requested replacement, and rendered in LOWER CASE regardless of the case the schema declares them in (`locale` for a field declared `LOCALE`). The bracketed value `[locale]` in the recording is an example filling that slot, not part of the template.

Emulator: same status (400) and same code (InvalidInputException), but the message is "Schema is missing required fields: [LOCALE]" — the AWS-specific first sentence is replaced by the generic required-fields sentence this crate uses for CreateSchema's dataset-type field check, the names are emitted in the schema's own case instead of lower case, and the invariant second sentence ("Deletion of schema fields is not supported yet.") is absent entirely.

Why: a client that matches on the refusal message — or shows it to an operator — reads a sentence AWS never emits for a schema replacement. The dropped second sentence is the only part that states WHY the replacement is refused (field deletion is unsupported, as opposed to the new schema being malformed or incomplete for its dataset type), so a caller cannot distinguish "you may not remove columns" from "your schema is missing columns the dataset type requires", and the upper-case field list does not match AWS's lower-cased naming of the omitted fields.

Fix: the InvalidInputException message built by the UpdateDataset handler's dropped-field comparison. It currently reuses the service-wide required-fields formatter shared with CreateSchema, so UpdateDataset needs its own replacement-specific sentence (with lower-cased field names) rather than a change to the shared helper, which must keep wording CreateSchema's own class.

Traces: behavioral check personalize.users-schema-replacement-dropping-a-field-rejected. Related but NOT covering: open issue 20261209T092121Z-personalize-error-messages-diverge-from-aws-wording-on.md collects five other Personalize message divergences and does not include UpdateDataset.

## Evidence
Check personalize.users-schema-replacement-dropping-a-field-rejected, after creating a dataset group, three Users schemas (current = USER_ID+PLAN+LOCALE, dropped = USER_ID+PLAN, superset = USER_ID+PLAN+LOCALE+COHORT) and an ACTIVE Users dataset bound to `current`:

UpdateDataset(datasetArn=<dataset>, schemaArn=<dropped>)
  expected (AWS): ('InvalidInputException', 'Missing field(s) in new schema: [locale]. Deletion of schema fields is not supported yet.')
  actual (emulator): ('InvalidInputException', 'Schema is missing required fields: [LOCALE]')

AssertionError raised by the check: "dropping LOCALE was answered ('InvalidInputException', 'Schema is missing required fields: [LOCALE]')".

Status (400) and error code match; only the message diverges. Fixed text that must be reproduced: "Missing field(s) in new schema: [", "]. Deletion of schema fields is not supported yet."; variable part: the omitted field names from the request/state, lower-cased ( `locale` here).

Emulator source carrying the wording: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/update_dataset.rs lines 216-220 calling crate::state::missing_schema_fields_message(&dropped).

## Steps to Reproduce
1. CreateDatasetGroup and wait for status ACTIVE.
2. CreateSchema three times with Users schemas: `current` with fields USER_ID, PLAN, LOCALE; `dropped` with USER_ID, PLAN; `superset` with USER_ID, PLAN, LOCALE and a nullable COHORT.
3. CreateDataset(datasetType=Users, schemaArn=<current>, datasetGroupArn=<group>) and wait for status ACTIVE.
4. Call UpdateDataset(datasetArn=<dataset>, schemaArn=<dropped>) and read Error.Code and Error.Message: the emulator answers InvalidInputException / 'Schema is missing required fields: [LOCALE]' where AWS answers InvalidInputException / 'Missing field(s) in new schema: [locale]. Deletion of schema fields is not supported yet.'
5. Re-replay behavioral check personalize.users-schema-replacement-dropping-a-field-rejected to confirm the fix (the rest of the check — the refusal leaving schemaArn unchanged with no latestDatasetUpdate, and the superset replacement going ACTIVE — runs after this assertion).
