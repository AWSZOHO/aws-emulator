Issue-Source: trace-sweep-divergence
Issue-Trace: b2bi-starter-mapping-template-transaction-set-enum-validation
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: b2bi-starter-mapping-template-transaction-set-enum-validation b2bi-update-transformer-status-enum-validation
Issue-Shape-Id: com.amazonaws.b2bi#B2BI
Issue-Key: b2bi|CreateStarterMappingTemplate|4xx->4xx|$.message
Issue-Key: b2bi|UpdateTransformer|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.b2bi#B2BI
Issue-Trace-Services: com.amazonaws.b2bi#B2BI
Issue-Commit: 6992f90482b7d1e8585d3a9d9c6a644a843d1bc9

# b2bi enum-value-set ValidationException clause is worded with the rejected value and the model's enum order

> _Note: this issue was identified against the code base at commit `6992f90482b7d1e8585d3a9d9c6a644a843d1bc9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStarterMappingTemplate

## Description
2 net-new causes, both the SAME root cause in b2bi's refusal wording: when an input member whose target is an enum carries a value outside the enum, b2bi words the ValidationException clause WITHOUT naming the rejected value, but the emulator falls through to the framework's generic clause, which prefixes it. A fixer must close BOTH causes (both operations) before submitting.

Cause 1 of 2 — CreateStarterMappingTemplate, templateDetails.x12.transactionSet (fixture b2bi-starter-mapping-template-transaction-set-enum-validation, step task#1).
AWS: Smithy: CreateStarterMappingTemplate.templateDetails -> TemplateDetails union, member x12 -> X12Details.transactionSet targets the enum X12TransactionSet (337 values); error ValidationException, @httpError 400. Recorded behavior for the message wording: HTTP 400, error code ValidationException, message "1 validation error detected: Value at 'templateDetails.x12.transactionSet' failed to satisfy constraint: Member must satisfy enum value set: [X12_837_X298, X12_824_X186, X12_190, X12_837_X222, X12_290, ...]". Fixed text of this error class: "<n> validation error(s) detected: ", then per clause "Value at '<memberPath>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]". The only variable parts are the count, the member path taken from the request's own JSON path, and the enum's value set. The subject is the bare word "Value" — AWS does NOT interpolate the rejected value for this class. The recorded value set for X12TransactionSet is ALSO not the model's declaration order (the model declares X12_100, X12_101, ... alphabetically; the recording starts X12_837_X298, X12_824_X186, X12_190, ...), so the order AWS enumerates for a member is itself part of the recorded message and not derivable from the model's ordering.
Emulator: answers the right status (400) and the right code, but the message diverges at $.message — the clause is built by the framework's generic Violation::message(), which prefixes the rejected value ("Value '<rejected>' at ..."), and enumerates the value set in the model's declaration order rather than the order the recording shows.
Why: a client that matches or asserts on the validation message (SDK integration tests, CLI users, error-classifying middleware, anything surfacing the message to an operator) sees a sentence AWS never emits for this member, and tooling that parses the value set out of the message to offer valid alternatives gets a differently ordered list than the service returns.
Fix: the service's refusal wording — services/service-com-amazonaws-b2bi-b2bi/src/service.rs, the `clause`/`is_reworded` pair that `override_refusal` drives: the enum-value-set violation class is not in the reworded set, so it is returned verbatim from the framework. Extend that rewording to the enum class (value-free subject, value set enumerated as b2bi enumerates it).
Traces: b2bi-starter-mapping-template-transaction-set-enum-validation#task#1, plus the clustered members b2bi-starter-mapping-template-transaction-set-enum-validation#task#1 and #task#2.

Cause 2 of 2 — UpdateTransformer, status (fixture b2bi-update-transformer-status-enum-validation, step task#2).
AWS: Smithy: UpdateTransformer.status targets the enum TransformerStatus with values [active, inactive]; error ValidationException, @httpError 400. Recorded behavior: HTTP 400, code ValidationException, message "1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [active, inactive]" — the same value-free subject, with 'status' as the member path and [active, inactive] as the value set.
Emulator: HTTP 400 and code ValidationException are correct; $.message is "1 validation error detected: Value 'paused' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [active, inactive]". The value set and the path match exactly; the sole divergence is the interpolated rejected value ("Value 'paused'" where AWS writes "Value"), which is what identifies the shared root cause with Cause 1.
Why: same as Cause 1 — a caller sending an unsupported transformer status gets a message that differs from AWS's for this error class, so message-equality assertions and log-scraping diverge.
Fix: the same seam, services/service-com-amazonaws-b2bi-b2bi/src/service.rs (`clause`, `subject`, `is_reworded`): one change there closes both causes, but both fixtures must be re-replayed to confirm it, because Cause 1 additionally requires the value set to be enumerated in b2bi's recorded order.
Traces: b2bi-update-transformer-status-enum-validation#task#2, plus clustered member #task#3.

Not covered by any existing issue: the open issue 20261216T185051Z-b2bi-createstartermappingtemplate-returns-a-mappingtemplate-document-that-diverges-from.md owns the SUCCESSFUL CreateStarterMappingTemplate mappingTemplate document (the 200 cluster), not the 400 validation wording reported here.

## Evidence
Cause 1 — CreateStarterMappingTemplate (fixture b2bi-starter-mapping-template-transaction-set-enum-validation, step task#1), expected status 400, actual status 400, $.message value_mismatch.
  Expected: "1 validation error detected: Value at 'templateDetails.x12.transactionSet' failed to satisfy constraint: Member must satisfy enum value set: [X12_837_X298, X12_824_X186, X12_190, X12_837_X222, X12_290, X12_191, X12_180, X12_999_X231, ...]"
  Actual:   the framework's generic clause for the same violation — the rejected value interpolated after "Value" and the value set in the model's declaration order (X12_100, X12_101, ...).
  Affected cluster members: b2bi-starter-mapping-template-transaction-set-enum-validation#task#1, b2bi-starter-mapping-template-transaction-set-enum-validation#task#2.

Cause 2 — UpdateTransformer (fixture b2bi-update-transformer-status-enum-validation, step task#2), expected status 400, actual status 400, $.message value_mismatch.
  Expected: "1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [active, inactive]"
  Actual:   "1 validation error detected: Value 'paused' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [active, inactive]"
  Affected cluster members: b2bi-update-transformer-status-enum-validation#task#2, b2bi-update-transformer-status-enum-validation#task#3.

Code evidence for the shared root cause: services/service-com-amazonaws-b2bi-b2bi/src/service.rs — `clause()` rewords only ViolationKind::MinValue / MaxValue / Pattern and returns `violation.message()` for every other class; `subject()` formats a non-sensitive value as "Value '<shown>'"; `is_reworded()` excludes the enum class, so `reworded_envelope()` declines the refusal outright when the enum violation is the only one, leaving the framework's wording verbatim.

Model evidence: smithy_query(shape="TransformerStatus") -> values [active, inactive]; smithy_query(shape="X12TransactionSet") -> declaration order begins X12_100, X12_101, X12_102, ... which is not the order the recorded message enumerates.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 2 (minimal): CreateTransformer, then UpdateTransformer on that transformerId with a JSON body whose "status" is a value outside the enum (e.g. "paused"). Observe HTTP 400 ValidationException with $.message = "1 validation error detected: Value 'paused' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [active, inactive]"; AWS returns the same sentence with the subject "Value" and no rejected value. Fixture b2bi-update-transformer-status-enum-validation, step task#2.
3. Cause 1: POST CreateStarterMappingTemplate with mappingType set and templateDetails = {"x12": {"transactionSet": "<a value not in X12TransactionSet>", "version": "<valid version>"}}. Observe HTTP 400 ValidationException whose $.message names the rejected value and enumerates the enum value set in the model's declaration order; AWS omits the value and enumerates the set in its own recorded order. Fixture b2bi-starter-mapping-template-transaction-set-enum-validation, step task#1.
4. Both clauses are produced by services/service-com-amazonaws-b2bi-b2bi/src/service.rs `clause()` falling through to the framework's `Violation::message()` for the enum-value-set violation class.
