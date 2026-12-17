Issue-Source: trace-sweep-divergence
Issue-Trace: meteringmarketplace-batch-meter-usage-license-record-refusals
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: meteringmarketplace-batch-meter-usage-license-record-refusals
Issue-Shape-Id: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Key: meteringmarketplace|BatchMeterUsage|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Trace-Services: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 7a00c922e84daa8c1488fc4d4ad88df042b6bcf6

# BatchMeterUsage rejects license-based product with wrong InvalidProductCodeException message

> _Note: this issue was identified against the code base at commit `7a00c922e84daa8c1488fc4d4ad88df042b6bcf6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchMeterUsage

## Description
Cause 1 of 1: BatchMeterUsage returns the wrong error message when a request identifies the product with ProductCode for a product that is only meterable through LicenseArn (the Concurrent Agreements / license-record path). Fixture meteringmarketplace-batch-meter-usage-license-record-refusals, step task#6.

AWS: BatchMeterUsage takes an optional ProductCode member (Smithy: BatchMeterUsageRequest.ProductCode -> com.amazonaws.marketplacemetering#ProductCode, @length min 0 max 255, @pattern ^[-a-zA-Z0-9/=:_.@]*$, @default "") and models InvalidProductCodeException (errorKind client, httpError 400, doc: "The product code passed does not match the product code used for publishing the product."). The operation documentation states that, for Concurrent Agreements, new SaaS products must use LicenseArn instead of ProductCode, and that BatchMeterUsage does not support the legacy identifiers for new integrations. For that refusal class the recorded response is HTTP 400 with the message "ProductCode is not supported for this product. Provide LicenseArn and retry". That message is entirely FIXED text for this error class - it carries no variable parts drawn from the request or from state (no product code, customer identifier, or ARN is interpolated), because the point of the message is to tell the caller which identifier member to use, not which value was rejected. (Status 400 and the error class come from the recorded response; the LicenseArn-vs-ProductCode rule is stated in the operation's own documentation.)

Emulator: answers the same HTTP 400, but with the message "ProductCode: <value> is invalid" - in the replayed step, "ProductCode: sim2realprobef1b9e27e0c2a is invalid". Replay reported `$.message: value_mismatch (expected 'ProductCode is not supported for this product. Provide LicenseArn and retry', got 'ProductCode: sim2realprobef1b9e27e0c2a is invalid')`. So the emulator has collapsed the license-based-product refusal into a generic "unknown/!malformed product code" message and it interpolates the request's ProductCode value, a per-run generated identifier, into text that AWS leaves fixed.

Why: a client cannot tell from the emulator's reply that it must switch to LicenseArn. SaaS metering integrations and the AWS Marketplace agent-skill guidance key their remediation off this message class: on "ProductCode is not supported for this product. Provide LicenseArn and retry" the caller re-issues the batch with LicenseArn, whereas on a "product code is invalid" message the caller concludes its configured product code is wrong and either aborts or retries unchanged. Integration tests and error-handling branches written against AWS therefore take the wrong path or fail outright against the emulator, even though the status and the error shape look correct.

Fix: the BatchMeterUsage handler's request validation in the marketplacemetering service crate - the branch that resolves the product identifier. It must distinguish "ProductCode supplied for a product that requires LicenseArn" from "ProductCode does not match a published product" and emit InvalidProductCodeException with the fixed text "ProductCode is not supported for this product. Provide LicenseArn and retry" for the former, rather than formatting the submitted value into a generic invalid-value message.

Traces: meteringmarketplace-batch-meter-usage-license-record-refusals#task#6 (cluster of 1; no other step in the corpus exercises this branch).

## Evidence
Fixture: meteringmarketplace-batch-meter-usage-license-record-refusals, step task#6, operation BatchMeterUsage.
Expected status: 400. Actual status: 400 (status and error shape agree).
Diverging field: $.message
  Expected: "ProductCode is not supported for this product. Provide LicenseArn and retry"
  Actual:   "ProductCode: sim2realprobef1b9e27e0c2a is invalid"
Replay detail: "$.message: value_mismatch (expected 'ProductCode is not supported for this product. Provide LicenseArn and retry', got 'ProductCode: sim2realprobef1b9e27e0c2a is invalid')"
Divergence key: service=meteringmarketplace|BatchMeterUsage|status=400->400|keys=$.message
Message anatomy: the expected message is 100% fixed text for this error class; "sim2realprobef1b9e27e0c2a" in the actual message is the request's ProductCode value for this particular run and is not part of any AWS message template.
Model references: Smithy BatchMeterUsage input member ProductCode (@length 0..255, @pattern ^[-a-zA-Z0-9/=:_.@]*$); modeled error InvalidProductCodeException (client, httpError 400); BatchMeterUsage documentation on Concurrent Agreements requiring LicenseArn instead of ProductCode.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture meteringmarketplace-batch-meter-usage-license-record-refusals and run to step task#6: a BatchMeterUsage call that identifies the product with ProductCode for a product that is only meterable via LicenseArn.
3. Observe the response is HTTP 400 with $.message = "ProductCode: <submitted product code> is invalid".
4. Expected: HTTP 400 with $.message exactly "ProductCode is not supported for this product. Provide LicenseArn and retry" (fixed text, no value interpolation).
5. Confirm the fix by re-replaying meteringmarketplace-batch-meter-usage-license-record-refusals#task#6.
