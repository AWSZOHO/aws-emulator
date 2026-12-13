Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-function-lifecycle-crud
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-function-lifecycle-crud
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|CreateFunction|4xx->2xx|$.Type
Issue-Related: 20261205T160816Z-lambda-createfunction-accepts-a-capacityproviderconfig-naming-an-absent.md
Issue-Related: 20261209T162038Z-lambda-accepts-four-requests-aws-refuses-returning-success.md
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 0dba5ef69725666ac031b40864c6ebf478fe3145

# lambda CreateFunction accepts a role Lambda cannot assume, returning 201 instead of refusing InvalidParameterValueException

> _Note: this issue was identified against the code base at commit `0dba5ef69725666ac031b40864c6ebf478fe3145`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
This issue has 1 cause.

--- Cause 1 of 1: CreateFunction does not check that the execution role is assumable by Lambda ---
AWS: CreateFunction validates the `Role` ARN beyond its syntax — Lambda attempts to assume the role, and when the role's trust policy does not let the Lambda service principal assume it (or the role does not exist as an assumable Lambda execution role), the call is REFUSED. The response is HTTP 400 with `x-amzn-errortype: InvalidParameterValueException` and a body of shape InvalidParameterValueException (members `Type`, `message` — lowercase `m`, unlike ResourceNotFoundException's `Message`) with `Type` = `User` and `message` = `The role defined for the function cannot be assumed by Lambda.` That message is entirely FIXED text for this error class: it interpolates nothing — not the role ARN, not the function name — so it is reproduced verbatim. No function is created and no state is mutated. Smithy: CreateFunction input `Role` is @required, target RoleArn, @length max 10000, @pattern `^arn:(aws[a-zA-Z-]*)?:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`; modeled errors include InvalidParameterValueException @httpError 400 (doc: "One of the parameters in the request is not valid."); the success binding is POST /2015-03-31/functions with @http code 201. The syntactic @pattern alone cannot express assumability, so this is a semantic validation AWS performs on top of it — recorded behavior confirms the exact status, code and message.
Emulator: accepts the request and returns HTTP 201 with a fully populated FunctionConfiguration. The whole error envelope is absent: `$.Type` missing (expected 'User'), `$.message` missing (expected the text above), `$headers.x-amzn-errortype` missing (expected 'InvalidParameterValueException'). The function is created and persisted, so subsequent steps see a resource AWS would never have produced.
Why: the emulator silently green-lights a misconfiguration that AWS rejects at the door, which inverts the outcome of the exact test every IaC and deployment tool runs. A CloudFormation/CDK/Terraform/SAM user whose role trust policy omits `lambda.amazonaws.com` gets a clean create against the emulator and a hard failure in AWS — the emulator certifies a deployment that cannot exist, which is the most expensive class of fidelity gap because it is only discovered in production. Conversely, test suites that assert the refusal (negative tests pinning the 400 and the message) cannot pass at all, and error-path code for this condition is never exercised. The leaked state compounds it: the emulator now holds a function whose role is unusable, so every downstream invoke/config assertion in the same session is reasoning about a resource with no AWS counterpart.
Fix: CreateFunction's input validation in the operation's handler — add the role-assumability check after the syntactic RoleArn pattern check and before any state mutation, so the refusal happens with nothing created. It must resolve the referenced IAM role and verify its trust policy admits the Lambda service principal, raising InvalidParameterValueException (400, `Type` = `User`, the fixed message above, `x-amzn-errortype: InvalidParameterValueException`) when it does not. Because the check must precede persistence, the ordering belongs in the handler's validation stage rather than in the serializer.
Traces: lambda-function-lifecycle-crud#task#7.

No open issue covers this. The open lambda entries concern durable executions (20261128T011751Z, 20261213T014831Z, 20261027T203721Z, 20261028T044902Z), invocation metrics and ESM behavior (20261109T171600Z), KMS refusal texts on CreateFunction (20261204T062417Z — a different refusal, keyed on KMS key state, not role assumability), and the CreateFunction Timeout ceiling (20261209T162038Z-lambda-createfunction-caps-timeout-at-900-seconds-instead.md — a @range concern on a different member). This is the role-assumability gate, which none of them implements.

## Evidence
Replayed against the emulator from trace set simparity-wire-aws-v1 (325 fixtures, 3290 steps, 67 mismatched).

Cause 1 — CreateFunction, fixture lambda-function-lifecycle-crud step task#7:
  expected status 400, actual status 201
  $.Type: missing (expected 'User', got None)
  $.message: missing (expected 'The role defined for the function cannot be assumed by Lambda.', got None)
  $headers.x-amzn-errortype: missing (expected 'InvalidParameterValueException', got None)

Expected (AWS):   HTTP 400, x-amzn-errortype: InvalidParameterValueException,
                  body {"Type":"User","message":"The role defined for the function cannot be assumed by Lambda."}
                  — the message is 100% fixed text, no request- or state-derived values.
Actual (emulator): HTTP 201 with a populated FunctionConfiguration body and no error envelope at all;
                  the function is created and persists in emulator state.

Model evidence (services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json):
  CreateFunction: POST /2015-03-31/functions, @http code 201, idempotent
  input Role: @required, target RoleArn, @length 0..10000,
              @pattern ^arn:(aws[a-zA-Z-]*)?:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$
  errors include InvalidParameterValueException @httpError 400 (client)
  InvalidParameterValueException members: Type, message (lowercase m)
The modeled @pattern is syntactic only, so assumability is a semantic check AWS layers on top; the recorded response supplies its exact status, error code and wording.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create an IAM role whose trust policy does NOT allow the Lambda service principal (lambda.amazonaws.com) to assume it — i.e. a role whose ARN is syntactically valid per the modeled RoleArn pattern but which Lambda cannot assume.
3. POST /2015-03-31/functions with that role ARN as `Role`, plus any valid `FunctionName`, `Code` and runtime/handler.
4. Expect HTTP 400, x-amzn-errortype: InvalidParameterValueException, body {"Type":"User","message":"The role defined for the function cannot be assumed by Lambda."}, and NO function created.
5. Observe HTTP 201 with a full FunctionConfiguration and the function present in state afterwards (confirm with GetFunctionConfiguration, which also succeeds).
6. Or replay fixture lambda-function-lifecycle-crud#task#7 directly; it must pass before this issue is closed.
