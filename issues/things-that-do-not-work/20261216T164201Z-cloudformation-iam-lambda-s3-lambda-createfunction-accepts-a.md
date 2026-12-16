Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam__lambda__s3.cli-lambda-create-function-missing-role-negative
Issue-Key: cloudformation__iam__lambda__s3.cli-lambda-create-function-missing-role-negative|run#5|AssertionError|assert proc.returncode != 0, "create-function unexpectedly succeeded with a nonexistent role ARN"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: de4ea70896ebb545f703251bcb214c8f5c376fe3

# cloudformation__iam__lambda__s3: Lambda CreateFunction accepts a role ARN that names no existing IAM role, so a function AWS refuses is created

> _Note: this issue was identified against the code base at commit `de4ea70896ebb545f703251bcb214c8f5c376fe3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
Cause 1 of 1: CreateFunction with a syntactically valid Role ARN that names a role which does not exist in the account succeeds instead of being refused.
AWS: Smithy lambda CreateFunction (POST /2015-03-31/functions, success 201) declares Role as a required RoleArn (@pattern ^arn:(aws[a-zA-Z-]*)?:iam::\\d{12}:role/?[a-zA-Z_0-9+=,.@\\-_/]+$) and models InvalidParameterValueException (errorKind client, httpError 400). Lambda does not merely pattern-check the ARN: it resolves the role and checks that Lambda can assume it, so a well-formed ARN naming a role that was never created is refused with InvalidParameterValueException / HTTP 400 and the documented sentence "The role defined for the function cannot be assumed by Lambda." (fixed text; this is the same refusal Lambda emits transiently while a freshly created role propagates, which is why callers retry on it). No function is created, so a following GetFunction on that name answers ResourceNotFoundException / HTTP 404.
Emulator: the CreateFunction call returns success (CLI exit status 0) for Role=arn:aws:iam::<account>:role/<name-never-created>, so the function comes into existence with an unresolvable execution role; the check fails at `assert proc.returncode != 0` before it can even grade the error code, and the effect-absent read that should 404 would find the function.
Why: the single most common Lambda provisioning mistake — a typo'd or not-yet-created execution role — is silently accepted. A caller that treats CreateFunction success as proof the role is usable gets a function that can never execute (no credentials to assume), discovers it only at invoke time, and any workflow that branches on InvalidParameterValueException/"cannot be assumed" (the documented retry-until-propagated loop) never takes that branch. Negative tests that assert the refusal pass vacuously.
Fix: the role validation in the CreateFunction handler of the lambda crate — resolve the Role ARN against IAM state and refuse an absent (or non-assumable) role with InvalidParameterValueException/400 and AWS's sentence, leaving no function behind.
Traces: cloudformation__iam__lambda__s3.cli-lambda-create-function-missing-role-negative.

Relation to open issues: 20261029T180026Z-dynamodb-events-lambda-eventbridge-rules-never-invoke-their-lambda-targets-ddb.md mentions "CreateFunction skips role trust" among five causes on an EventBridge/DDB-stream trace set, and 20261106T225443Z-lambda-7-net-new-causes-createfunction-publishlayerversion-accept.md covers CreateFunction accepting invalid code packages; neither carries this check's replay key and the suite does not mark this check as owned by either, so it is filed here and those issues are named for the fixer's benefit.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator; the check is not marked ALREADY FILED or OWNED.

[mismatch] cloudformation__iam__lambda__s3.cli-lambda-create-function-missing-role-negative: "AssertionError: create-function unexpectedly succeeded with a nonexistent role ARN" at `assert proc.returncode != 0`, where the call under test is `aws lambda create-function --function-name <name> --runtime python3.12 --role arn:aws:iam::<account>:role/sim2real-does-not-exist-role-xyz --handler index.handler --zip-file fileb://<zip> --timeout 10`. The account id and function name are per-run values. The check then grades `_cli_error_code(stderr) == "InvalidParameterValueException"`, and its positive-control helper retries while stderr contains both "InvalidParameterValueException" and "assumed" — i.e. AWS's refusal for this condition is InvalidParameterValueException with the "cannot be assumed by Lambda" sentence. The effect-absent step expects get-function on the same name to fail with ResourceNotFoundException.

Smithy (services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model): CreateFunction input Role required, RoleArn pattern ^arn:(aws[a-zA-Z-]*)?:iam::\\d{12}:role/?[a-zA-Z_0-9+=,.@\\-_/]+$; errors include InvalidParameterValueException(400) and ResourceNotFoundException(404); http POST /2015-03-31/functions code 201.

## Steps to Reproduce
1. Build any valid python3.12 zip package. 2. Call CreateFunction(FunctionName=<unique>, Runtime=python3.12, Role="arn:aws:iam::<account>:role/<a role name that was never created>", Handler="index.handler", Code={ZipFile:<zip>}, Timeout=10). Expect HTTP 400 InvalidParameterValueException with message "The role defined for the function cannot be assumed by Lambda." (emulator: 201 success). 3. Call GetFunction(FunctionName=<same name>) — expect 404 ResourceNotFoundException because the rejected create left nothing behind. 4. Positive control: create a real role trusting lambda.amazonaws.com, then repeat the same CreateFunction with that role ARN — it must succeed.
