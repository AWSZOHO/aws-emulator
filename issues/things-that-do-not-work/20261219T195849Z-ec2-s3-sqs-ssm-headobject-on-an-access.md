Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__s3__sqs__ssm.s3pointer-guest-reduces-the-whole-multipart-object-to-a-verified-checksum-and-leaves-nothing-on-failure
Issue-Key: ec2__s3__sqs__ssm.s3pointer-guest-reduces-the-whole-multipart-object-to-a-verified-checksum-and-leaves-nothing-on-failure|_teardown#7|AssertionError|raise AssertionError((f"{found!r}; " if found else "")
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS com.amazonaws.ssm#AmazonSSM
Issue-Commit: a95d0c8548c840074eaa33bd4bd161e7c0849e29

# ec2__s3__sqs__ssm: HeadObject on an access-denied key answers with an AccessDenied error code instead of a bare HTTP 403 with no body

> _Note: this issue was identified against the code base at commit `a95d0c8548c840074eaa33bd4bd161e7c0849e29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
HeadObject

## Description
Cause 1 of 1: a denied HeadObject carries an error code it cannot carry on AWS.

AWS: Smithy: HeadObject is bound to HTTP method HEAD on /{Bucket}/{Key+}; a HEAD response carries no payload, so S3 cannot return the <Error><Code>...</Code></Error> document that the equivalent GetObject refusal returns. An unauthorized HeadObject therefore reaches the caller as a bare HTTP 403 with an empty body and no error code and no message — botocore surfaces that as Error.Code '403' (the status, because there is nothing else to report), while the same principal's GetObject on the same key is refused 403 with Error.Code 'AccessDenied' and the message "User: <assumed-role arn> is not authorized to perform: s3:GetObject on resource: \"<object arn>\" because no identity-based policy allows the s3:GetObject action" — that sentence is fixed text around the request's principal ARN, the object ARN and the action name.
Emulator: the GetObject half is right (the guest saw code 'AccessDenied' with the expected message), but HeadObject on the very same denied key comes back with error code 'AccessDenied' instead of the bare status — the emulator serializes an error code into (or as a header on) a HEAD response where AWS has no body to put one in.
Why: this is the canonical way a client distinguishes 'object exists but I may not read it' handling between HEAD and GET. Code that branches on the HeadObject error code — retry/permission-probe logic that treats a parsed 'AccessDenied' differently from an unparseable 403, or that only recognises '403'/'404' from a HEAD — takes the wrong branch against the emulator, and an SDK test asserting the documented bare-403 shape passes here and fails on AWS.
Fix: the S3 error serializer for HEAD-bound operations (HeadObject, HeadBucket) — a refused HEAD must emit the status only, with no error body and no error-code payload, while the GET path keeps emitting AccessDenied with its message.
Traces: ec2__s3__sqs__ssm.s3pointer-guest-reduces-the-whole-multipart-object-to-a-verified-checksum-and-leaves-nothing-on-failure.

Note on a second symptom NOT filed as a cause: the same check's teardown reported "instance i-... never reached terminated within 1.0s". That is the check's own 1-second in-band teardown budget for an instance shutdown, not an AWS-behavior requirement, so it is not claimed here.

## Evidence
AssertionError: "HeadObject on the same refused key must surface as a bare 403 -- it has no response body to carry an error code; the guest saw 'AccessDenied'".

The check asserts, in order, on a key outside the instance role's only S3 grant: man['stage'] == 'get' (the job fails at the object read), man['error_code'] == 'AccessDenied' for GetObject, man['error_message'] == "User: arn:aws:sts::<account>:assumed-role/<role>/<instance> is not authorized to perform: s3:GetObject on resource: \"arn:aws:s3:::<bucket>/denied/payload.bin\" because no identity-based policy allows the s3:GetObject action" — all of which passed — and then man['head_error_code'] == '403', which got 'AccessDenied'. (The account id, role name, instance id, bucket and key in that message are request/state values; the surrounding sentence is the fixed text.)

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay simparity-behavioral-aws-v1.
2. Create a bucket with two keys and an instance role whose S3 grant covers only one prefix, then from a principal holding that role call s3.get_object on the un-granted key: expect 403 with Error.Code 'AccessDenied' and S3's authorization message (this already matches).
3. Call s3.head_object on the same un-granted key: botocore must report Error.Code '403' with no message, because a HEAD response carries no body; the emulator reports 'AccessDenied'.
4. Re-replay the check id in trace_ids.
