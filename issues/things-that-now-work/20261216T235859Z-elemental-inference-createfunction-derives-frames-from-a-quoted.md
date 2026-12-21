Issue-Source: trace-sweep-divergence
Issue-Trace: elementalinference-function-lifecycle
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elementalinference-function-lifecycle
Issue-Shape-Id: com.amazonaws.elementalinference#ElementalInference
Issue-Key: elemental-inference|CreateFunction|2xx->4xx|$.arn
Issue-Key: elemental-inference|CreateFunction|2xx->4xx|$.contextTypes
Issue-Key: elemental-inference|CreateFunction|2xx->4xx|$.description
Issue-Key: elemental-inference|CreateFunction|2xx->4xx|$.eventBridgeDelivery
Issue-Key: elemental-inference|CreateFunction|2xx->4xx|$.id
Issue-Key: elemental-inference|CreateFunction|2xx->4xx|$.name
Issue-Key: elemental-inference|CreateFunction|2xx->4xx|$.references
Issue-Key: elemental-inference|CreateFunction|2xx->4xx|$.requestExpression
Issue-Key: elemental-inference|CreateFunction|2xx->4xx|$.status
Issue-Key: elemental-inference|CreateFunction|2xx->4xx|$.tags
Issue-Key: elemental-inference|CreateFunction|2xx->4xx|$.target
Issue-Key: elemental-inference|CreateFunction|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.elementalinference#ElementalInference
Issue-Trace-Services: com.amazonaws.elementalinference#ElementalInference
Issue-Commit: 0f2ab5ef8f2dbdad7d1044c17c171e0754898b69

# elemental-inference CreateFunction derives FRAMES from a quoted string literal, refusing a valid passthrough create

> _Note: this issue was identified against the code base at commit `0f2ab5ef8f2dbdad7d1044c17c171e0754898b69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
One cause (Cause 1 of 1): the contextTypes derivation scans the request expression as raw text, so a media path spelled inside a QUOTED STRING LITERAL is counted as a reference to that media path. With a passthrough target that makes the service refuse a request it must accept.

Cause 1 of 1 — CreateFunction with target {passthrough:{}} and a requestExpression that carries the text media.frames inside a string literal.
AWS: Smithy: CreateFunction POST /v1/function, success code 202; CreateFunctionResponse$contextTypes is documented as derived — "Elemental Inference derives this field from the media paths that the request expression references; you can't set it"; the media.frames rule is stated on PassthroughFunctionTarget ("A passthrough function can't reference media.frames") and restated on CreateFunctionRequest$requestExpression. A reference is a path READ off the media root; a quoted string literal in the expression is DATA and references nothing, so an expression that reads media.contextual.<...> and additionally carries the characters media.frames inside quotes references exactly one media path, CONTEXTUAL_METADATA. The recording confirms it: the create answers 202 with contextTypes ['CONTEXTUAL_METADATA'], status CREATING, eventBridgeDelivery DISABLED, references [], and the requested name/description/requestExpression/target/tags echoed, plus the minted arn and id.
Emulator: answers 400 and serves none of the response members ($.arn, $.id, $.name, $.status, $.contextTypes, $.description, $.eventBridgeDelivery, $.references, $.requestExpression, $.tags, $.target all absent) — the create never happens. The derivation treats any occurrence of the path text as a reference, so FRAMES lands in the derived context types and the passthrough/frames validator refuses the request.
Why: a client cannot create any passthrough function whose expression mentions a media path inside a constant — a label, a literal key, a prompt fragment, a value written out for the downstream payload. The whole function lifecycle is blocked at the first call, and the refusal is a 400 the caller cannot act on because the request is valid. The same mis-derivation also mis-populates contextTypes on expressions that DO succeed, since contextTypes is read back by callers as the media the feed must supply.
Fix: the contextTypes derivation this service's function state exposes — the media-path scanner must recognise string literals in the expression language and not match inside them; it feeds both the reported contextTypes and the passthrough/frames and mutually-exclusive-context validators of CreateFunction and UpdateFunction.
Traces: elementalinference-function-lifecycle#task#1. Code: services/service-com-amazonaws-elementalinference-elementalinference/src/state/functions.rs lines 88-128 (derived_context_types / references_media_path — it skips name bytes either side of the path but is blind to quoting), consumed by the passthrough check at lines 174-182.

## Evidence
Wire replay, fixture elementalinference-function-lifecycle, step task#1, operation CreateFunction (service elemental-inference):
  status: expected 202, got 400
  $.arn: missing (expected a function ARN, got None)
  $.id: missing (expected a 19-char function id, got None)
  $.name: missing (expected the requested function name, got None)
  $.status: missing (expected 'CREATING', got None)
  $.contextTypes: missing (expected ['CONTEXTUAL_METADATA'], got None)
  $.eventBridgeDelivery: missing (expected 'DISABLED', got None)
  $.description: missing (expected the requested description, got None)
  $.references: missing (expected [], got None)
  $.requestExpression: missing (expected the requested expression, got None)
  $.tags: missing (expected the requested tags, got None)
  $.target: missing (expected {'passthrough': {}}, got None)

The requestExpression in the recorded request reads one media path (media.contextual.scene.summary) and carries the characters media.frames only as a quoted string value. Expected contextTypes is therefore ['CONTEXTUAL_METADATA'] with no FRAMES entry; the emulator derives FRAMES as well and refuses the passthrough create. Names, ids and tag values above are the recording's fill-ins, not requirements; the requirements are the 202 status, the presence of every listed member, status 'CREATING' and contextTypes holding only the media the expression actually reads.

## Steps to Reproduce
Against the emulator's elemental-inference endpoint:
1. CreateFunction with name=<any valid ResourceName>, target={"passthrough":{}}, tags={...}, description=<any valid description>, and requestExpression='{"scene": media.contextual.scene.summary, "label": "media.frames"}' — the second media path appears only inside a quoted string literal.
2. Observe the response: AWS answers 202 with status 'CREATING', contextTypes ['CONTEXTUAL_METADATA'] and every other modeled member populated. The emulator answers 400 and creates nothing.
3. Control: the same create with requestExpression='{"scene": media.contextual.scene.summary}' succeeds, which isolates the quoted literal as the trigger.
4. Also check the derived field on a Bedrock target: CreateFunction(target={"bedrock":{...}}, requestExpression='{"note": "media.transcript"}') must report contextTypes [] (the expression reads no media), not ['SUBTITLES'].
