Issue-Source: trace-sweep-divergence
Issue-Trace: s3-lifecycle-size-flag-header-case-and-website-codes
Issue-Step: task#22
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-lifecycle-size-flag-header-case-and-website-codes s3-website-blank-host-name-refusals s3-website-redirect-host-elements-and-codes s3-website-routing-rule-status-code-ranges s3-listing-and-upload-query-parameter-refusals s3-listing-parameters-of-parts-uploads-and-versions s3-object-versions-markers-and-delimiters s3-ovm-traj-list-versions-parameter-mistakes s3-version-listing-markers-and-parameters s3-object-header-values-stored-and-refused s3-object-writes-and-copies-with-two-invalid-headers s3-put-object-refused-header-pairs-and-order s3-wire-mutations-2
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutBucketWebsite|4xx->4xx|$.Error.Code
Issue-Key: s3|PutBucketWebsite|4xx->4xx|$.Error.Message
Issue-Key: s3|ListObjectVersions|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|ListObjectVersions|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObject|4xx->4xx|$.Error.StorageClassRequested
Issue-Related: 20261217T091649Z-s3-picks-the-wrong-header-to-refuse-when.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 41031304aeb643fafcecfc7eb9a2a6051dcb2b65

# s3 request-value refusals carry the wrong code, message and argument members

> _Note: this issue was identified against the code base at commit `41031304aeb643fafcecfc7eb9a2a6051dcb2b65`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketWebsite

## Description
Four net-new causes, all in the same place: when S3 refuses a request because a supplied VALUE is unacceptable, the emulator picks the wrong error class, rewords the sentence, or loses the request-derived members AWS interpolates into the refusal. All four are s3 wire divergences that no open issue owns (replay reports owned_by=[] and stub_path="" for each). Related but NON-covering open issues: 20261217T210340Z-s3-schema-validation-preempts-the-semantic-refusal-aws.md, 20261217T091649Z-s3-picks-the-wrong-header-to-refuse-when.md, 20261217T210340Z-s3-error-documents-omit-the-contextual-error-members.md and 20261217T210340Z-s3-query-string-parameters-and-listing-results-diverge.md — none of them carries these four replay keys, so these four must be closed here.

Cause 1 of 4: PutBucketWebsite accepts a NON-NUMERIC HttpRedirectCode as a semantic error instead of a schema error.
AWS: Smithy: PutBucketWebsite input WebsiteConfiguration is the httpPayload; s3#Redirect.HttpRedirectCode is a plain string shape with no modeled constraint, so the value rule is recorded behavior only. The recording shows that when HttpRedirectCode holds a value that is not a decimal integer at all, S3 fails the document at XML schema validation and answers HTTP 400 with Error/Code 'MalformedXML' and the fixed sentence 'The XML you provided was not well-formed or did not validate against our published schema' (that sentence is wholly fixed text — it interpolates nothing).
Emulator: answers HTTP 400 but with Code 'InvalidRequest' and the semantic sentence 'The provided HTTP redirect code (<value>) is not valid. Valid codes are 3XX except 300.' — i.e. it skips the schema stage and reports the redirect-range check instead.
Why: a client that branches on MalformedXML to distinguish a malformed website document from a semantically rejected one takes the wrong branch, and SDK retry/classification keyed on the error code sees InvalidRequest where AWS sends MalformedXML.
Fix: PutBucketWebsite's request validation — the WebsiteConfiguration document must be schema-validated (HttpRedirectCode parsed as an integer) BEFORE the redirect-code range check runs, so a non-integer value is refused as MalformedXML.
Traces: s3-lifecycle-size-flag-header-case-and-website-codes#task#22 (representative); also task#23, s3-website-blank-host-name-refusals#task#4, s3-website-redirect-host-elements-and-codes#task#15.

Cause 2 of 4: PutBucketWebsite's redirect-code refusal drops the offending value out of its own message.
AWS: recorded behavior only (HttpRedirectCode is an unconstrained string in the model). For a value that IS a decimal integer but is not a 3XX other than 300, S3 answers HTTP 400 with the sentence 'The provided HTTP redirect code (<code>) is not valid. Valid codes are 3XX except 300.' The fixed text is 'The provided HTTP redirect code (' / ') is not valid. Valid codes are 3XX except 300.'; the ONLY variable part is <code>, which is the HttpRedirectCode value taken verbatim from the request document.
Emulator: emits the same sentence with the parentheses EMPTY — 'The provided HTTP redirect code () is not valid. Valid codes are 3XX except 300.' — for every rejected value, so the member that identifies which code was refused is lost.
Why: the refusal no longer says which redirect code in the configuration is bad, so a client applying a multi-rule website document cannot tell which routing rule to correct, and message assertions against AWS fail.
Fix: PutBucketWebsite's validation/serializer path — interpolate the request's HttpRedirectCode value into the message template instead of an empty string (the value is evidently dropped when it does not parse into the handler's numeric type).
Traces: s3-lifecycle-size-flag-header-case-and-website-codes#task#24 (representative); also s3-website-routing-rule-status-code-ranges#task#4 and #task#8.

Cause 3 of 4: ListObjectVersions refuses a negative max-keys with a generic range message and the SDK member name instead of the query parameter name.
AWS: Smithy: ListObjectVersions.MaxKeys targets s3#MaxKeys (integer) bound as httpQuery 'max-keys'. For a negative value the recording shows HTTP 400 with Error/Code 'InvalidArgument', the fixed message 'max-keys cannot be negative' (no interpolation), and Error/ArgumentName 'max-keys' — the WIRE query-parameter name.
Emulator: answers HTTP 400 but with the message 'Argument maxKeys must be an integer between 0 and 2147483647' and Error/ArgumentName 'maxKeys' — the modeled member name rather than the httpQuery binding, and a generic range sentence rather than the negative-value sentence.
Why: a client that reads ArgumentName to point the user at the offending request parameter is told about a parameter name 'maxKeys' that appears nowhere in its request, and message/code assertions against AWS fail.
Fix: ListObjectVersions' query-parameter validation — report the httpQuery name ('max-keys') in ArgumentName and emit the negative-value sentence AWS uses for a sub-zero max-keys, rather than the generic integer-range sentence.
Traces: s3-listing-and-upload-query-parameter-refusals#task#14 (representative); also s3-listing-parameters-of-parts-uploads-and-versions#task#22, s3-object-versions-markers-and-delimiters#task#23, s3-ovm-traj-list-versions-parameter-mistakes#task#7, s3-version-listing-markers-and-parameters#task#14.

Cause 4 of 4: PutObject with an out-of-enum x-amz-storage-class is refused as an encryption problem instead of InvalidStorageClass.
AWS: Smithy: PutObject.StorageClass is an enum (s3#StorageClass: STANDARD, REDUCED_REDUNDANCY, STANDARD_IA, ONEZONE_IA, INTELLIGENT_TIERING, GLACIER, DEEP_ARCHIVE, OUTPOSTS, GLACIER_IR, SNOW, EXPRESS_ONEZONE, FSX_OPENZFS, FSX_ONTAP, AWS_BACKUP_WARM, AWS_BACKUP_LOW_COST_WARM) bound to header x-amz-storage-class. A value outside that enum is refused with HTTP 400, Error/Code 'InvalidStorageClass', the fixed message 'The storage class you specified is not valid' (no interpolation), and an Error/StorageClassRequested member whose value is the rejected header value taken verbatim from the request.
Emulator: answers HTTP 400 with Code 'InvalidArgument' and the message 'The encryption method specified is not supported', and omits StorageClassRequested entirely — it refuses on a different header of the request than the one AWS faults, and reports an encryption fault for a storage-class fault.
Why: the error code and sentence name the wrong request element, so a client correcting its request is pointed at server-side encryption rather than at the storage class; code-based handling of InvalidStorageClass never fires, and the StorageClassRequested member that echoes the bad value is missing.
Fix: PutObject's header validation and error serializer — validate x-amz-storage-class against the StorageClass enum and emit InvalidStorageClass with StorageClassRequested carrying the request's header value; the storage-class check must also precede the SSE-header check that currently wins.
Traces: s3-object-header-values-stored-and-refused#task#19 (representative); also s3-object-writes-and-copies-with-two-invalid-headers#task#9/#task#10, s3-put-object-refused-header-pairs-and-order#task#4/#task#9/#task#32/#task#36, s3-wire-mutations-2#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 (809 fixtures, 13527 steps, score 90.9%, bootstrap_signal=false, emulator_up=true). 307 divergence clusters; 303 are already owned by open issues or blocked by a stub. These are the 4 clusters with owned_by=[] and stub_path="".

Cause 1 — divergence_key service=s3|PutBucketWebsite|status=400->400|keys=$.Error.Code,$.Error.Message; fixture s3-lifecycle-size-flag-header-case-and-website-codes step task#22; affected_count 4.
  expected 400 / actual 400
  $.Error.Code: value_mismatch (expected 'MalformedXML', got 'InvalidRequest')
  $.Error.Message: value_mismatch (expected 'The XML you provided was not well-formed or did not validate against our published schema', got 'The provided HTTP redirect code (abc) is not valid. Valid codes are 3XX except 300.')

Cause 2 — divergence_key service=s3|PutBucketWebsite|status=400->400|keys=$.Error.Message; fixture s3-lifecycle-size-flag-header-case-and-website-codes step task#24; affected_count 3.
  expected 400 / actual 400
  $.Error.Message: value_mismatch (expected 'The provided HTTP redirect code (0) is not valid. Valid codes are 3XX except 300.', got 'The provided HTTP redirect code () is not valid. Valid codes are 3XX except 300.')

Cause 3 — divergence_key service=s3|ListObjectVersions|status=400->400|keys=$.Error.ArgumentName,$.Error.Message; fixture s3-listing-and-upload-query-parameter-refusals step task#14; affected_count 5.
  expected 400 / actual 400
  $.Error.Message: value_mismatch (expected 'max-keys cannot be negative', got 'Argument maxKeys must be an integer between 0 and 2147483647')
  $.Error.ArgumentName: value_mismatch (expected 'max-keys', got 'maxKeys')

Cause 4 — divergence_key service=s3|PutObject|status=400->400|keys=$.Error.Code,$.Error.Message,$.Error.StorageClassRequested; fixture s3-object-header-values-stored-and-refused step task#19; affected_count 8.
  expected 400 / actual 400
  $.Error.Code: value_mismatch (expected 'InvalidStorageClass', got 'InvalidArgument')
  $.Error.Message: value_mismatch (expected 'The storage class you specified is not valid', got 'The encryption method specified is not supported')
  $.Error.StorageClassRequested: missing (expected the rejected header value, e.g. 'NOTACLASS', got None)

Model evidence consulted via smithy_query on services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json: PutObject.StorageClass -> enum s3#StorageClass (15 values) on header x-amz-storage-class; ListObjectVersions.MaxKeys -> integer s3#MaxKeys on httpQuery 'max-keys'; PutBucketWebsite.WebsiteConfiguration is the httpPayload and s3#Redirect.HttpRedirectCode is an unconstrained string (so its value rule is recorded behavior only).

## Steps to Reproduce
Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1, or drive the four paths directly against the data listener:

Cause 1: create a bucket, then PUT /{bucket}?website with a WebsiteConfiguration whose RoutingRules[0].Redirect.HttpRedirectCode is a non-integer string (e.g. 'abc'). Expect 400 MalformedXML 'The XML you provided was not well-formed or did not validate against our published schema'; observe 400 InvalidRequest with the redirect-range sentence. Replay: s3-lifecycle-size-flag-header-case-and-website-codes#task#22.

Cause 2: same PUT ?website but with HttpRedirectCode set to an integer outside 3XX-except-300 (e.g. '0'). Expect the message to name that code in parentheses; observe empty parentheses. Replay: s3-lifecycle-size-flag-header-case-and-website-codes#task#24.

Cause 3: GET /{bucket}?versions&max-keys=-1. Expect 400 InvalidArgument, Message 'max-keys cannot be negative', ArgumentName 'max-keys'; observe the generic integer-range message and ArgumentName 'maxKeys'. Replay: s3-listing-and-upload-query-parameter-refusals#task#14.

Cause 4: PUT /{bucket}/{key} with header x-amz-storage-class set to a value outside the StorageClass enum (e.g. 'NOTACLASS'). Expect 400 InvalidStorageClass, Message 'The storage class you specified is not valid', Error/StorageClassRequested echoing the sent value; observe 400 InvalidArgument 'The encryption method specified is not supported' with no StorageClassRequested. Replay: s3-object-header-values-stored-and-refused#task#19.
