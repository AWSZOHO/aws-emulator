Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: fms.list-tags-for-resource-malformed-arn-rejected
Issue-Shape-Id: com.amazonaws.fms#AWSFMS_20180101
Issue-Key: fms.list-tags-for-resource-malformed-arn-rejected|run#5|AssertionError|assert malformed_code == "ValidationException", f"expected ValidationException, got {malformed_code}"
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Trace-Services: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 29362664935adf2aa519680a64fad689be3968a2

# ListTagsForResource classifies a malformed ResourceArn as InvalidInputException instead of ValidationException with the ARN-format message

> _Note: this issue was identified against the code base at commit `29362664935adf2aa519680a64fad689be3968a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Cause 1 of 1: Firewall Manager's ListTagsForResource rejects a syntactically malformed ResourceArn under the wrong error code, and therefore under the wrong message.

AWS: ListTagsForResource takes a required ResourceArn (Smithy: ListTagsForResource.ResourceArn, target ResourceArn, @required, @length min 1 max 1024, @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$). A value such as "this-is-not-an-arn-at-all" satisfies that length and pattern, so it reaches ARN parsing rather than member-constraint validation. Recorded behavior only for the classification: the model binds only InternalErrorException, InvalidInputException, InvalidOperationException and ResourceNotFoundException to this operation and does not list ValidationException, yet the recording shows real AWS answering HTTP 400 with error code ValidationException and the message "Incorrect arn format. error:ARNs must start with 'arn:': <resourceArn>". In that message the fixed text is "Incorrect arn format. error:ARNs must start with 'arn:': " and the only variable part is the offending ResourceArn echoed verbatim from the request (the recording's "this-is-not-an-arn-at-all" is that request's value filling the template, not part of it). The same recording distinguishes this from a well-formed but nonexistent policy ARN (arn:aws:fms:<region>:<account-id>:policy/<uuid>), which AWS refuses with ResourceNotFoundException and the fixed message "The referenced item does not exist." — so the service deliberately uses two different codes for "not an ARN" versus "ARN names nothing".

Emulator: the call is refused, but with error code InvalidInputException. The check asserts the code before it reaches the message, so the emulator's message for this case is not evidenced here; the code itself already diverges. Because the emulator funnels ARN-syntax failures into the same InvalidInputException bucket it uses for member-constraint failures, the ARN-format distinction AWS draws is lost.

Why: a client that branches on the error code cannot tell a caller-side ARN typo from a generic bad input. Retry and reporting logic keyed on ValidationException (the code AWS actually returns for an unparseable ARN, and the one SDK/CLI users see) never fires, and code that treats InvalidInputException as a Firewall Manager-semantic rejection will misattribute a plain syntax error. Tooling that surfaces the ARN-format guidance text to users shows nothing useful.

Fix: the ARN-syntax validation performed ahead of lookup in the fms crate's ListTagsForResource handler — it must emit ValidationException (HTTP 400) with "Incorrect arn format. error:ARNs must start with 'arn:': " followed by the request's ResourceArn when the value does not begin with "arn:", and reserve InvalidInputException for the cases the model's other input constraints cover. The ValidationException shape must exist in that crate's error serializer even though it is not bound to the operation in the model. The well-formed-but-missing path must keep returning ResourceNotFoundException with "The referenced item does not exist."

Traces: fms.list-tags-for-resource-malformed-arn-rejected (mismatch: expected ValidationException, got InvalidInputException).

## Evidence
Failing check fms.list-tags-for-resource-malformed-arn-rejected:

  AssertionError: expected ValidationException, got InvalidInputException
  at check_fms_list_tags_for_resource_malformed_arn_rejected.py line 23

Expected (real AWS, per the recording the check encodes):
  fms.list_tags_for_resource(ResourceArn="this-is-not-an-arn-at-all")
  -> HTTP 400, Error.Code = "ValidationException"
  -> Error.Message = "Incorrect arn format. error:ARNs must start with 'arn:': this-is-not-an-arn-at-all"
     (fixed text: "Incorrect arn format. error:ARNs must start with 'arn:': "; variable part: the ResourceArn from the request)
  and, for a well-formed missing ARN arn:aws:fms:<region>:<account>:policy/<uuid>:
  -> Error.Code = "ResourceNotFoundException", Error.Message = "The referenced item does not exist."

Actual (emulator):
  -> Error.Code = "InvalidInputException"

Smithy (services/service-com-amazonaws-fms-awsfms-20180101/smithy-model/com-amazonaws-fms-awsfms-20180101.json): ListTagsForResource input ResourceArn @required @length(1,1024) @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$ — "this-is-not-an-arn-at-all" satisfies both, so this is an ARN-parse rejection, not a member-constraint rejection. Bound errors: InternalErrorException, InvalidInputException, InvalidOperationException, ResourceNotFoundException (all client, httpError 400 defaulted); ValidationException is not modelled but is what AWS returns here.

The second assertion (ResourceNotFoundException / "The referenced item does not exist." for a well-formed nonexistent policy ARN) was never reached, so no claim is made about it beyond what AWS requires.

## Steps to Reproduce
1. Point an AWS SDK/botocore fms client at the emulator.
2. Call sts.get_caller_identity() to obtain the account id (used for step 4).
3. Call fms.list_tags_for_resource(ResourceArn="this-is-not-an-arn-at-all") and catch botocore.exceptions.ClientError.
   Observed: response["Error"]["Code"] == "InvalidInputException".
   Expected: "ValidationException" with Message "Incorrect arn format. error:ARNs must start with 'arn:': this-is-not-an-arn-at-all".
4. Call fms.list_tags_for_resource(ResourceArn=f"arn:aws:fms:{region}:{account_id}:policy/{uuid.uuid4()}").
   Expected: "ResourceNotFoundException" with Message "The referenced item does not exist." — i.e. a different code from step 3.
