Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: license-manager.create-token-with-four-token-properties-rejected
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager.create-token-with-four-token-properties-rejected|run#22|AssertionError|assert got == want, f"four TokenProperties were refused with {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: 02fe492c020f4f131467cae856101bdd9a9a6c61

# CreateToken refuses a fourth TokenProperties with ValidationException and a "4 items" placeholder instead of AWS's InvalidParameterValueException naming the submitted values

> _Note: this issue was identified against the code base at commit `02fe492c020f4f131467cae856101bdd9a9a6c61`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateToken

## Description
One net-new root cause in this service.

Cause 1 of 1: the three-entry cap on CreateToken.TokenProperties IS enforced and the request IS refused with HTTP 400, but on the wrong error class AND with a message whose 'Value' part is a synthetic item count rather than the values the caller submitted.

AWS: Smithy: CreateToken.TokenProperties targets MaxSize3StringList and carries @length min 0 / max 3 ('Data specified by the caller to be included in the JWT token. The data is mapped to the amr claim of the JWT token.'). CreateToken's modeled error set in this repo's model is AccessDeniedException(401), AuthorizationException(403), RateLimitExceededException(429), RedirectException(308), ResourceLimitExceededException(400), ResourceNotFoundException(400), ServerInternalException(500), ValidationException(400) — it does NOT declare InvalidParameterValueException, so the class AWS actually serves for this cap is recorded behavior only. The recording shows AWS refusing a CreateToken carrying four TokenProperties with HTTP 400, error code `InvalidParameterValueException` and Message `1 validation error detected: Value '[<p1>, <p2>, <p3>, <p4>]' at 'tokenProperties' failed to satisfy constraint: Member must have length less than or equal to 3`. Fixed text: `1 validation error detected: Value '`, `' at 'tokenProperties' failed to satisfy constraint: Member must have length less than or equal to 3` (the member name `tokenProperties` as it appears on the wire, and the limit `3` from the model's @length max; no trailing period). The only variable part is the rejected value, rendered as the submitted list in request order inside square brackets, entries joined by comma-space. The refused request mints no token: the license still holds only the token the earlier three-property create produced.

Emulator: HTTP 400 with error code `ValidationException` and Message `1 validation error detected: Value '4 items' at 'tokenProperties' failed to satisfy constraint: Member must have length less than or equal to 3` — the generic framework constraint-violation refusal, which both picks ValidationException and substitutes a count-of-items placeholder (`4 items`) where AWS echoes the rejected list. Only the status and the trailing constraint clause match.

Why: a client keying off the error code cannot classify this refusal — License Manager reports a caller-supplied parameter value that violates a published bound as InvalidParameterValueException, and a caller catching that to surface 'at most three token properties, drop one' instead sees ValidationException escape (or retries it as a generic input/encoding problem). The message divergence is worse operationally: AWS's sentence tells the operator exactly WHICH properties were sent so the offending entry can be identified, while `4 items` names none of them, and tooling or tests that parse the quoted value out of AWS's text get a placeholder.

Fix: CreateToken's validation path. The TokenProperties cap is currently left to the centralized pre-handler constraint walk (see the handler's own comment that the modeled lengths and 'the three entries TokenProperties is capped at' are refused before `handle` runs), which funnels every @length violation into ValidationException with the generic 'N items' rendering. CreateToken must own this refusal — check the TokenProperties count in the handler's input validation (alongside `crate::state::token_input_rejection`) and raise InvalidParameterValueException carrying AWS's sentence rendered from the request's TokenProperties, or the constraint-violation→error mapping for this operation must produce that class and render the list value. Because this repo's model does not declare InvalidParameterValueException for CreateToken, the refusal must be served the way the service's other InvalidParameterValueException refusals are (the shared `invalid_parameter(...)` channel), not through CreateTokenErrorModeled.

Related but NOT covering this: open issue 20261213T145102Z-license-manager-refresh-token-paths-diverge-listtokens-omits.md, cause 2, is also CreateToken but is the UNKNOWN-LICENSE-ARN refusal (emulator ResourceNotFoundException vs AWS ValidationException 'Invalid license arn: <arn>.') and does not touch the TokenProperties cap. Open issue 20261213T061235Z-license-manager-createlicenseassetruleset-refuses-a-six-rule-ruleset-with-invalidparametervalueexception.md is the mirror-image defect on a different operation (CreateLicenseAssetRuleset, where the emulator serves InvalidParameterValueException and the generic '1 validation error detected' sentence where AWS serves ValidationException with its own prose). Neither owns this check; the replay reports it unowned.

Traces: license-manager.create-token-with-four-token-properties-rejected. Handler under repair: services/service-com-amazonaws-licensemanager-awslicensemanager/src/ops/create_token.rs (handle at lines 161-228; the comment at lines 168-173 states the cap is deferred to the pre-handler walk, and `validation(...)` at lines 270-275 is the only 400-input channel it has).

## Evidence
Check license-manager.create-token-with-four-token-properties-rejected, the final CreateToken step (LicenseArn = the license created earlier in the check, TokenProperties = the three accepted properties plus a fourth, ExpirationInDays=1, fresh ClientToken):

  expected (AWS):    HTTP 400, Error.Code = 'InvalidParameterValueException',
                     Error.Message = "1 validation error detected: Value '[<p1>, <p2>, <p3>, <p4>]' at 'tokenProperties' failed to satisfy constraint: Member must have length less than or equal to 3"
  actual (emulator): HTTP 400, Error.Code = 'ValidationException',
                     Error.Message = "1 validation error detected: Value '4 items' at 'tokenProperties' failed to satisfy constraint: Member must have length less than or equal to 3"

Assertion as reported by the suite:
  AssertionError: four TokenProperties were refused with ('ValidationException', "1 validation error detected: Value '4 items' at 'tokenProperties' failed to satisfy constraint: Member must have length less than or equal to 3"), expected ('InvalidParameterValueException', "1 validation error detected: Value '[seat-pool:alpha, site:lab-7, tier:standard, region-lock:none]' at 'tokenProperties' failed to satisfy constraint: Member must have length less than or equal to 3")

Message requirement: fixed text is "1 validation error detected: Value '" + <rejected value> + "' at 'tokenProperties' failed to satisfy constraint: Member must have length less than or equal to 3" (no trailing period). The rejected value is the request's TokenProperties list, in request order, rendered as '[' + entries joined by ', ' + ']'. The particular strings in the quoted expectation above are that check's inputs filling the template, not part of the requirement; the generated license ARN, token id and client tokens in the run are likewise per-run values.

Everything earlier in the check passed against the emulator: CreateLicense, the three-property CreateToken (TokenId a lowercase UUID, TokenType REFRESH_TOKEN, amr/aud claims correct) and ListTokens for that license. Only the four-property refusal diverges.

## Steps to Reproduce
1. Boot the emulator and point a license-manager client at it.
2. CreateLicense with any valid license input (one Count entitlement, a Validity window, ProvisionalConfiguration) and keep its LicenseArn.
3. Call CreateToken(LicenseArn=<that ARN>, TokenProperties=[<three arbitrary strings>], ExpirationInDays=1, ClientToken=<uuid>). It is accepted (this matches AWS).
4. Call CreateToken again on the same LicenseArn with a fresh ClientToken and FOUR TokenProperties.
5. Observe the refusal: the emulator answers 400 ValidationException "1 validation error detected: Value '4 items' at 'tokenProperties' failed to satisfy constraint: Member must have length less than or equal to 3"; AWS answers 400 InvalidParameterValueException with the same sentence but the quoted value rendered as the bracketed, comma-space-joined list of the four properties sent.
6. Confirm no token was minted for the refused request (ListTokens filtered to the license still returns exactly the one token from step 3) — the emulator already satisfies this.
7. Re-replay check license-manager.create-token-with-four-token-properties-rejected to confirm the fix.
