Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-tag-resource-arn-length-edge
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-tag-resource-arn-length-edge cloudwatch-untag-resource-arn-length-edge cloudwatch-dataset-identifier-length-bounds
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|TagResource|4xx->4xx|$.message
Issue-Key: monitoring|UntagResource|4xx->4xx|$.message
Issue-Key: monitoring|AssociateDatasetKmsKey|4xx->4xx|$.message
Issue-Related: 20261209T154025Z-monitoring-dataset-tagging-and-resource-metrics-lookups-misclassify-authorization.md
Issue-Related: 20261209T154025Z-monitoring-empty-string-and-over-long-members-raise-missingrequiredparameter.md
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 2eb4382510d43ca3b315ab9e1bcd624eda921cf7

# Invalid tagging ARNs and empty dataset identifiers are refused under the wrong exception

> _Note: this issue was identified against the code base at commit `2eb4382510d43ca3b315ab9e1bcd624eda921cf7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Three CloudWatch rejections are classified under the wrong exception: a malformed resource ARN is reported as a missing resource instead of an invalid parameter, and an empty required identifier is reported as a missing parameter instead of a constraint violation. In each case the wire fault is the same - the request is refused for the wrong reason, with the wrong __type, the wrong x-amzn-query-error header and (for the ARN cases) the wrong HTTP status and no message at all. 3 causes are bundled here; all 3 must be closed.

Cause 1 of 3 - TagResource with a syntactically invalid ResourceARN returns 404 ResourceNotFoundException instead of 400 InvalidParameterValueException.
AWS: Smithy: TagResource.ResourceARN targets AmazonResourceName, @required, @length 1..1024; the operation models InvalidParameterValueException (awsQueryError code InvalidParameterValue, HTTP 400) and ResourceNotFoundException (code ResourceNotFoundException, HTTP 404) as distinct errors. An ARN that is within the length bound but is not a well-formed CloudWatch resource ARN is a syntax failure, so it must be refused as InvalidParameterValue BEFORE any resource lookup. Recorded response: HTTP 400, __type 'com.amazon.coral.service#InvalidParameterValueException', header x-amzn-query-error 'InvalidParameterValue;Sender', message exactly 'ARN is invalid.' - that message is wholly fixed text for this error class on TagResource, with no variable part.
Emulator: HTTP 404, __type 'com.amazon.coral.service#ResourceNotFoundException', header 'ResourceNotFoundException;Sender', and NO message member at all.
Why: the two errors mean opposite things to a client. 404 tells a caller the ARN was well formed but names nothing, so tagging automation treats it as a resource that has been deleted and moves on silently; 400 tells it the ARN it built is malformed, which is a bug it must fix. The absent message leaves a caller with nothing to log either way.
Fix: the TagResource handler's input validation - validate the ARN's syntax ahead of the resource lookup and raise InvalidParameterValueException with the fixed message, instead of falling through to the not-found path.
Traces: cloudwatch-tag-resource-arn-length-edge#task#3

Cause 2 of 3 - UntagResource with a syntactically invalid ResourceARN does the same, and its message differs from TagResource's.
AWS: Smithy: UntagResource.ResourceARN targets AmazonResourceName, @required, @length 1..1024, with the same InvalidParameterValueException (400) / ResourceNotFoundException (404) pair. Recorded: HTTP 400, __type 'com.amazon.coral.service#InvalidParameterValueException', header 'InvalidParameterValue;Sender', message exactly 'resourceARN is invalid.' - note that this is NOT the same string TagResource uses ('ARN is invalid.'); both are fixed text, and each operation has its own, so a single shared message helper will reproduce only one of them.
Emulator: HTTP 404, __type 'com.amazon.coral.service#ResourceNotFoundException', header 'ResourceNotFoundException;Sender', no message member.
Why: as cause 1, on the untag path - a client stripping tags cannot distinguish 'your ARN is malformed' from 'already gone', so it reports success on a request that never took effect.
Fix: the UntagResource handler's input validation, with that operation's own message text.
Traces: cloudwatch-untag-resource-arn-length-edge#task#3

Cause 3 of 3 - AssociateDatasetKmsKey with an empty DatasetIdentifier raises MissingRequiredParameterException instead of a ValidationException enumerating the violated constraints.
AWS: Smithy: AssociateDatasetKmsKey.DatasetIdentifier is @required with @length 1..2048 AND @pattern ^(default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default)$. An empty string is PRESENT but violates both constraints, so it is a validation failure, not an absent parameter. Recorded: HTTP 400, __type 'com.amazon.coral.validate#ValidationException', header x-amzn-query-error 'ValidationError;Sender', message of the Coral multi-error form: '<n> validation errors detected: ' then one clause per violation, each 'Value '<supplied value>' at '<lowerCamel member path>' failed to satisfy constraint: Member must <constraint>', joined by '; '. For this request that is 2 errors - the pattern clause ('Member must satisfy regular expression pattern: ' + the member's pattern) and the length clause ('Member must have length greater than or equal to 1') - both at 'datasetIdentifier'. Fixed text: the count-and-prefix frame, the 'Value ... at ... failed to satisfy constraint: Member must ...' frame and the constraint phrases; variable parts: the error count, the supplied value (here the empty string), the member path and the pattern/bound taken from the model.
Emulator: HTTP 400 but __type 'com.amazon.coral.service#MissingRequiredParameterException', header 'MissingParameter;Sender', message 'The parameter DatasetIdentifier is required.' - i.e. it treats an empty required string as an omitted one and never evaluates the member's length or pattern constraints.
Why: a client distinguishes these cases by __type and query-error code: MissingParameter means 'you forgot a field' and leads an SDK/retry layer to re-send with the field, while ValidationError means 'the value you sent is unacceptable'. A caller passing through a user-supplied identifier is told the wrong thing, and loses the per-member diagnostics (which member, which constraint) that the validation message carries.
Fix: the shared request-validation layer - presence must be checked before trimming, so an empty-but-present required member falls through to constraint validation and the ValidationException accumulator, not to the missing-parameter path.
Traces: cloudwatch-dataset-identifier-length-bounds#task#3

Related but NOT covering cause 3: open issue 20261209T154025Z-monitoring-empty-string-and-over-long-members-raise-missingrequiredparameter.md describes the same empty-string misclassification on other members; the replay reports THIS cluster (AssociateDatasetKmsKey#task#3) as unowned, so it is filed here and must be re-replayed even if that issue is closed first.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (score 93.0%, 1208 steps, 83 mismatched).

Cause 1 - cloudwatch-tag-resource-arn-length-edge#task#3, TagResource: status expected 400, got 404. $.__type: expected 'com.amazon.coral.service#InvalidParameterValueException', got 'com.amazon.coral.service#ResourceNotFoundException'. $.message: missing (expected 'ARN is invalid.', got None). $headers.x-amzn-query-error: expected 'InvalidParameterValue;Sender', got 'ResourceNotFoundException;Sender'. Divergence key: monitoring|TagResource|status=400->404|keys=$.__type,$.message,$headers.x-amzn-query-error,status.
Cause 2 - cloudwatch-untag-resource-arn-length-edge#task#3, UntagResource: status expected 400, got 404. $.__type: expected 'com.amazon.coral.service#InvalidParameterValueException', got 'com.amazon.coral.service#ResourceNotFoundException'. $.message: missing (expected 'resourceARN is invalid.', got None). $headers.x-amzn-query-error: expected 'InvalidParameterValue;Sender', got 'ResourceNotFoundException;Sender'. Divergence key: monitoring|UntagResource|status=400->404|keys=$.__type,$.message,$headers.x-amzn-query-error,status.
Cause 3 - cloudwatch-dataset-identifier-length-bounds#task#3, AssociateDatasetKmsKey: status 400 -> 400. $.__type: expected 'com.amazon.coral.validate#ValidationException', got 'com.amazon.coral.service#MissingRequiredParameterException'. $.message: expected "2 validation errors detected: Value '' at 'datasetIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: (default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\\d{12}:dataset/default); Value '' at 'datasetIdentifier' failed to satisfy constraint: Member must have length greater than or equal to 1", got 'The parameter DatasetIdentifier is required.'. $headers.x-amzn-query-error: expected 'ValidationError;Sender', got 'MissingParameter;Sender'. Divergence key: monitoring|AssociateDatasetKmsKey|status=400->400|keys=$.__type,$.message,$headers.x-amzn-query-error.

Model citations: smithy_query query=operation operation=TagResource,UntagResource,AssociateDatasetKmsKey on services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json - TagResource/UntagResource ResourceARN @required @length 1..1024 with errors InvalidParameterValueException (InvalidParameterValue, 400) and ResourceNotFoundException (404); AssociateDatasetKmsKey DatasetIdentifier @required @length 1..2048 @pattern ^(default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default)$.

## Steps to Reproduce
1. Clone this checkout and boot the emulator from it.
2. Replay the simparity-wire-aws-v1 corpus; all three clusters reproduce deterministically.
3. Call TagResource with a ResourceARN that is inside the 1..1024 length bound but is not a well-formed CloudWatch resource ARN, plus one valid tag -> expect HTTP 400, __type 'com.amazon.coral.service#InvalidParameterValueException', x-amzn-query-error 'InvalidParameterValue;Sender' and message 'ARN is invalid.'; the emulator returns 404 ResourceNotFoundException with no message. Fixture cloudwatch-tag-resource-arn-length-edge#task#3.
4. Call UntagResource with the same class of ARN and one tag key -> expect the same 400/InvalidParameterValueException but message 'resourceARN is invalid.'. Fixture cloudwatch-untag-resource-arn-length-edge#task#3.
5. Call AssociateDatasetKmsKey with DatasetIdentifier='' and a valid KmsKeyArn -> expect HTTP 400, __type 'com.amazon.coral.validate#ValidationException', x-amzn-query-error 'ValidationError;Sender' and a '2 validation errors detected: ...' message naming the pattern and minimum-length constraints at 'datasetIdentifier'; the emulator returns MissingRequiredParameterException / 'The parameter DatasetIdentifier is required.'. Fixture cloudwatch-dataset-identifier-length-bounds#task#3.
6. Confirm the same request with a NON-empty but malformed DatasetIdentifier still reports the pattern violation, so the fix is in presence-vs-constraint ordering rather than a special case for the empty string.
