Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apiportal.create-product-rejects-rule-filters-in-custom-mode apiportal.rule-based-product-without-filters-rejected apiportal.product-update-rejects-selection-mode-change apiportal.update-product-rejects-selection-mode-change apiportal.deleted-product-rejects-reads-and-updates apiportal.deleted-product-rejects-reads-while-sibling-stays-listed apiportal.sharing-policy-document-size-limit-rejected
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal.create-product-rejects-rule-filters-in-custom-mode|run#7|AssertionError|assert got == (
Issue-Key: apiportal.rule-based-product-without-filters-rejected|run#6|AssertionError|assert got == ("BadRequestException",
Issue-Key: apiportal.product-update-rejects-selection-mode-change|run#14|AssertionError|assert got == ("BadRequestException",
Issue-Key: apiportal.update-product-rejects-selection-mode-change|run#9|AssertionError|assert got == (
Issue-Key: apiportal.deleted-product-rejects-reads-and-updates|run#9|AssertionError|assert got == ("ResourceNotFoundException", "Product not found"), (
Issue-Key: apiportal.deleted-product-rejects-reads-while-sibling-stays-listed|run#14|AssertionError|assert got == ("ResourceNotFoundException", "Product not found"), (
Issue-Key: apiportal.sharing-policy-document-size-limit-rejected|run#13|AssertionError|assert code == "BadRequestException", f"a {_LIMIT + 1}-character policy was refused with {code!r}"
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# apiportal: 5 net-new causes — product validation and not-found refusals carry emulator-authored messages, and an over-length sharing policy is refused with an unmodeled ValidationException

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProduct

## Description
Five distinct root causes in the API Portal control-plane refusal paths. All five are message/error-code defects on operations that DO answer (the service is bootstrapped and serving); none of them is blocked by a scaffold stub. No open issue mentions apiportal at all (list_existing_issues query='apiportal' returns none), so all five are net-new.

Cause 1 of 5: CreateProduct refuses ruleFilters in CUSTOM mode with the wrong message.
  AWS: Smithy: CreateProduct.apiSelectionConfiguration -> ApiSelectionConfiguration; member ruleFilters (RuleFilterList, @length min 1 max 6) is documented "Required for RULE_BASED, rejected for CUSTOM." The refusal is BadRequestException (httpError 400, modeled on CreateProduct; its doc: "The request is not valid. The message identifies the field or value that failed validation."). Recorded behavior: message is the single fixed sentence `ruleFilters is only allowed when apiSelectionMode is RULE_BASED` — all fixed text, no variable parts: no field path prefix, no product id, no trailing period.
  Emulator: same code BadRequestException, but message `The value of apiSelectionConfiguration.ruleFilters is not valid: ruleFilters is rejected when apiSelectionMode is CUSTOM.` — an emulator-authored `The value of <member path> is not valid: ` prefix wrapped around a differently-worded sentence that names CUSTOM instead of RULE_BASED, plus a trailing period.
  Why: a client matching on the documented sentence (log scrapers, error-mapping layers, test suites) never matches, and a human reading the emulator's text is told which mode is forbidden rather than which mode the member belongs to.
  Fix: the CreateProduct handler's apiSelectionConfiguration validation — emit BadRequestException with exactly AWS's sentence, not a generic field-path template.
  Traces: apiportal.create-product-rejects-rule-filters-in-custom-mode

Cause 2 of 5: CreateProduct refuses RULE_BASED with no ruleFilters with the same wrapped message.
  AWS: same Smithy members as Cause 1; ruleFilters is "Required for RULE_BASED". Recorded behavior: BadRequestException with the fixed sentence `ruleFilters is required when apiSelectionMode is RULE_BASED` — again all fixed text, no field-path prefix and no trailing period.
  Emulator: BadRequestException with `The value of apiSelectionConfiguration.ruleFilters is not valid: ruleFilters is required when apiSelectionMode is RULE_BASED.` — the correct sentence buried behind the same emulator-authored prefix and given a trailing period.
  Why: identical string comparison on the message fails, so any client branching on the required-vs-rejected distinction mis-routes.
  Fix: same validation site as Cause 1; the prefix must not be emitted.
  Traces: apiportal.rule-based-product-without-filters-rejected

Cause 3 of 5: UpdateProduct refuses a selection-mode change with a message that leaks the product id and the old mode.
  AWS: Smithy: UpdateProduct input carries apiSelectionConfiguration and models BadRequestException (400). Recorded behavior: switching an existing CUSTOM product to RULE_BASED is refused with BadRequestException and the fixed sentence `apiSelectionMode cannot be changed after the product is created` — entirely fixed text, with NO variable parts at all (no product id, no mode name).
  Emulator: BadRequestException with `The value of apiSelectionConfiguration.apiSelectionMode is not valid: the selection mode can't be changed after the product is created. Product <productId> was created with CUSTOM.` — the emulator-authored field-path prefix again, a re-worded sentence ("the selection mode can't be changed"), and two invented variable parts (the request's productId and the stored mode) appended as a second sentence.
  Why: the message is not AWS's, so clients matching it fail; and the appended per-product values make the message vary per request where AWS's does not, defeating any exact-match assertion.
  Fix: the UpdateProduct handler's immutability check on apiSelectionConfiguration.apiSelectionMode.
  Traces: apiportal.product-update-rejects-selection-mode-change, apiportal.update-product-rejects-selection-mode-change

Cause 4 of 5: ResourceNotFoundException for a deleted product carries an interpolated sentence instead of AWS's fixed "Product not found".
  AWS: Smithy: GetProduct and UpdateProduct both model ResourceNotFoundException (httpError 404; shape doc "The requested resource does not exist, or you do not have access to it."). Recorded behavior: reading or updating a deleted product answers 404 ResourceNotFoundException with message `Product not found` — the whole message is fixed text; the product id is NOT part of it.
  Emulator: correct code ResourceNotFoundException, but message `Product <productId> does not exist, or you do not have access to it.` — the SHAPE's documentation sentence re-used as the message, with the request's productId interpolated into it.
  Why: the shape's doc string is a description of the error class, not the wire message; a client asserting on "Product not found" (the API Portal resource-gone sentence, which other resources mirror as "ProductPage not found", "Portal not found") never sees it, and the message now varies per request.
  Fix: the not-found path shared by the GetProduct/UpdateProduct handlers (and whatever helper builds ResourceNotFoundException from the shape doc) must emit the resource-kind sentence `<Resource> not found`.
  Traces: apiportal.deleted-product-rejects-reads-and-updates, apiportal.deleted-product-rejects-reads-while-sibling-stays-listed

Cause 5 of 5: PutProductSharingPolicy refuses an over-length policyDocument with ValidationException, an error code this service does not model.
  AWS: Smithy: PutProductSharingPolicy.policyDocument -> PolicyDocument, @required, @length min 1 max 307200. The operation models exactly AccessDeniedException (403), BadRequestException (400), LimitExceededException (429) and ResourceNotFoundException (404) — there is NO ValidationException shape anywhere in the apiportal model (smithy_query shape='ValidationException' -> "shape not found"). A 307,201-character document must therefore be refused 400 BadRequestException, with the constraint message `1 validation error detected: Value '<policyDocument>' at 'policyDocument' failed to satisfy constraint: Member must have length less than or equal to 307200`; the fixed text is `1 validation error detected: Value '`, `' at 'policyDocument' failed to satisfy constraint: Member must have length less than or equal to `, and the limit `307200` comes from the model, while the echoed value is the request's own policyDocument. The empty-document case is the same template with `Member must have length greater than or equal to 1`.
  Emulator: the 307,201-character put is refused with error code `ValidationException`, a code this service never defines.
  Why: a client catching apiportal's modeled BadRequestException (botocore's `client.exceptions.BadRequestException`) does not catch ValidationException at all — the refusal escapes as a generic ClientError and the retry/validation branch is skipped. Note this check is distinct from the already-filed PutProductSharingPolicy scaffold-stub issue: validation runs and refuses BEFORE the stub, so the wrong code is observable today and remains after the stub is implemented.
  Fix: the PutProductSharingPolicy request validation / error serializer — raise the modeled BadRequestException with the length-constraint message, not ValidationException.
  Traces: apiportal.sharing-policy-document-size-limit-rejected

## Evidence
Suite report (31 checks, 2 passed; apiportal 2/19):

Cause 1 — [mismatch] apiportal.create-product-rejects-rule-filters-in-custom-mode
  expected: ('BadRequestException', 'ruleFilters is only allowed when apiSelectionMode is RULE_BASED')
  actual:   ('BadRequestException', 'The value of apiSelectionConfiguration.ruleFilters is not valid: ruleFilters is rejected when apiSelectionMode is CUSTOM.')

Cause 2 — [mismatch] apiportal.rule-based-product-without-filters-rejected
  expected: ('BadRequestException', 'ruleFilters is required when apiSelectionMode is RULE_BASED')
  actual:   ('BadRequestException', 'The value of apiSelectionConfiguration.ruleFilters is not valid: ruleFilters is required when apiSelectionMode is RULE_BASED.')

Cause 3 — [mismatch] apiportal.product-update-rejects-selection-mode-change and [mismatch] apiportal.update-product-rejects-selection-mode-change
  expected: ('BadRequestException', 'apiSelectionMode cannot be changed after the product is created')
  actual:   ('BadRequestException', "The value of apiSelectionConfiguration.apiSelectionMode is not valid: the selection mode can't be changed after the product is created. Product <productId> was created with CUSTOM.")
  (the recorded run shows the generated id in the <productId> slot; the id is the emulator's own invention, AWS's message has no such slot)

Cause 4 — [mismatch] apiportal.deleted-product-rejects-reads-and-updates and [mismatch] apiportal.deleted-product-rejects-reads-while-sibling-stays-listed
  expected: ('ResourceNotFoundException', 'Product not found')
  actual:   ('ResourceNotFoundException', 'Product <productId> does not exist, or you do not have access to it.')

Cause 5 — [mismatch] apiportal.sharing-policy-document-size-limit-rejected
  assertion: `assert code == "BadRequestException", f"a {_LIMIT + 1}-character policy was refused with {code!r}"`
  actual:   AssertionError: a 307201-character policy was refused with 'ValidationException'
  model:    PutProductSharingPolicy errors = [AccessDeniedException 403, BadRequestException 400, LimitExceededException 429, ResourceNotFoundException 404]; ValidationException is not a shape in com.amazonaws.apiportal.

## Steps to Reproduce
Against the emulator's apiportal endpoint:

Cause 1: CreateProduct(displayName=<any>, apiSelectionConfiguration={apiSelectionMode: 'CUSTOM', ruleFilters: [{key: 'METHOD', values: ['GET']}]}) -> observe the BadRequestException message.

Cause 2: CreateProduct(displayName=<any>, apiSelectionConfiguration={apiSelectionMode: 'RULE_BASED'}) with no ruleFilters -> observe the BadRequestException message.

Cause 3: CreateProduct(... apiSelectionConfiguration={apiSelectionMode: 'CUSTOM'}), then UpdateProduct(productId=<that id>, apiSelectionConfiguration={apiSelectionMode: 'RULE_BASED', ruleFilters: [{key: 'METHOD', values: ['GET']}]}) -> observe the BadRequestException message.

Cause 4: CreateProduct(...), DeleteProduct(productId=<id>), then GetProduct(productId=<id>) and UpdateProduct(productId=<id>, description='x') -> observe the ResourceNotFoundException message.

Cause 5: CreateProduct(...), then PutProductSharingPolicy(productId=<id>, policyDocument=<a valid policy JSON padded to 307201 characters>) -> observe the error code. Repeat with policyDocument='' (parameter_validation disabled) for the min-length half of the template.

Or replay the checks named in trace_ids.
