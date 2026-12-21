Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.create-repository-tag-key-over-128-characters-rejected ecr.create-repository-tag-value-over-256-characters-rejected ecr.tag-resource-key-over-128-characters-rejected ecr.tag-resource-with-one-overlong-key-rejected-applies-no-pair ecr.lifecycle-policy-tag-pattern-with-five-wildcards-rejected ecr.lifecycle-tag-pattern-with-five-wildcards-rejected ecr.lifecycle-policy-with-an-any-rule-ahead-of-a-tagged-rule-rejected ecr.lifecycle-preview-of-submitted-text-evaluates-it-instead-of-the-stored-policy ecr.layer-part-whose-range-claims-one-byte-more-than-its-blob-is-refused ecr.start-image-scan-image-index-rejected-unsupported-type ecr.start-image-scan-tag-with-other-image-digest-rejected ecr.basic-scan-result-is-read-from-scan-findings-not-describe-images ecr.repository-creation-template-kms-dsse-encryption-rejected
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.create-repository-tag-key-over-128-characters-rejected|run#7|AssertionError|assert refused == ("InvalidTagParameterException", "Tag parameters are invalid"), (
Issue-Key: ecr.create-repository-tag-value-over-256-characters-rejected|run#14|AssertionError|assert got == ("InvalidTagParameterException", "Tag parameters are invalid"), (
Issue-Key: ecr.tag-resource-key-over-128-characters-rejected|run#12|AssertionError|assert got == ("InvalidTagParameterException", "Tag parameters are invalid"), (
Issue-Key: ecr.tag-resource-with-one-overlong-key-rejected-applies-no-pair|run#13|AssertionError|assert got == ("InvalidTagParameterException", expected_msg), (
Issue-Key: ecr.lifecycle-policy-tag-pattern-with-five-wildcards-rejected|_refusal#14|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: ecr.lifecycle-tag-pattern-with-five-wildcards-rejected|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: ecr.lifecycle-policy-with-an-any-rule-ahead-of-a-tagged-rule-rejected|run#11|AssertionError|assert got == ("InvalidParameterException", _EXPECTED_MESSAGE), (
Issue-Key: ecr.lifecycle-preview-of-submitted-text-evaluates-it-instead-of-the-stored-policy|run#12|AssertionError|assert echoed == (repo, ctx.account, submitted), (
Issue-Key: ecr.layer-part-whose-range-claims-one-byte-more-than-its-blob-is-refused|run#9|AssertionError|assert got == want, (
Issue-Key: ecr.start-image-scan-image-index-rejected-unsupported-type|run#18|AssertionError|assert got == (
Issue-Key: ecr.start-image-scan-tag-with-other-image-digest-rejected|run#13|AssertionError|assert got == ("InvalidParameterException", _MISMATCH), f"a tag with another image's digest answered {got!r}"
Issue-Key: ecr.basic-scan-result-is-read-from-scan-findings-not-describe-images|run#10|AssertionError|assert status == "COMPLETE", f"the basic scan ended {result['imageScanStatus']!r}"
Issue-Key: ecr.repository-creation-template-kms-dsse-encryption-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ecr: control-plane refusals are emulator-worded or absent — tag-length, lifecycle-policy, layer-part, image-scan and creation-template validation diverge from AWS (9 net-new causes)

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Nine independent control-plane validation/response divergences. Each must be closed before this issue is submitted.

Cause 1 of 9: tag-length refusals carry the emulator's own sentence instead of AWS's.
AWS: Smithy — TagResource/CreateRepository both model InvalidTagParameterException (client, HTTP 400); AWS answers it with the fixed message 'Tag parameters are invalid' (no variable parts) when a tag key exceeds 128 characters or a tag value exceeds 256 characters, and applies no pair from the request.
Emulator: the same code is returned with the message 'An invalid parameter has been specified. Tag keys can have a maximum character length of 128 characters, and tag values can have a maximum length of 256 characters.'
Why: a client matching on the message text (or surfacing it to a user) sees a sentence AWS never emits for this error class.
Fix: the tag-validation component shared by TagResource and CreateRepository (message text only; code and 400 status are already right).
Traces: ecr.create-repository-tag-key-over-128-characters-rejected, ecr.create-repository-tag-value-over-256-characters-rejected, ecr.tag-resource-key-over-128-characters-rejected, ecr.tag-resource-with-one-overlong-key-rejected-applies-no-pair.

Cause 2 of 9: a tagPatternList entry with five wildcards is accepted.
AWS: a lifecycle tagPatternList string holds at most four '*'; a fifth is refused with InvalidParameterException (modeled on PutLifecyclePolicy, HTTP 400) and the message "Invalid parameter at 'LifecyclePolicyText' failed to satisfy constraint: 'Lifecycle policy validation failure: Invalid tag pattern provided. Total number of * must not exceed 4'" — fixed text; the stored policy is unchanged.
Emulator: PutLifecyclePolicy answers 200 and stores the five-wildcard policy.
Why: a policy AWS rejects is stored and will be evaluated, expiring images the account never authorized.
Fix: PutLifecyclePolicy's lifecyclePolicyText validation.
Traces: ecr.lifecycle-policy-tag-pattern-with-five-wildcards-rejected, ecr.lifecycle-tag-pattern-with-five-wildcards-rejected.

Cause 3 of 9: the tagStatus=ANY rule-priority refusal is worded differently.
AWS: InvalidParameterException with "Invalid parameter at 'LifecyclePolicyText' failed to satisfy constraint: 'Lifecycle policy validation failure: Rule for tagStatus=ANY must have the lowest priority per storage class.'" — entirely fixed text.
Emulator: same code, but the message reads 'Lifecycle policy validation failure: Must specify the highest rulePriority for the rule with tagStatus=ANY; rulePriority 2 is evaluated before rulePriority 4.' and interpolates the two rule priorities from the request, which AWS's message does not contain.
Why: the refusal is correct but unrecognizable; clients keying on the constraint sentence do not match it.
Fix: PutLifecyclePolicy's lifecyclePolicyText validation (message text).
Traces: ecr.lifecycle-policy-with-an-any-rule-ahead-of-a-tagged-rule-rejected.

Cause 4 of 9: StartLifecyclePolicyPreview echoes the stored policy instead of the submitted text.
AWS: Smithy — StartLifecyclePolicyPreview takes an optional lifecyclePolicyText and its output echoes registryId, repositoryName and that lifecyclePolicyText; when text is supplied, the preview evaluates the SUBMITTED text, not the repository's stored policy.
Emulator: the response echoes the repository's stored lifecyclePolicyText, so the submitted text is neither echoed nor evaluated.
Why: a dry-run of a candidate policy silently previews the policy already in force; an operator reads a safe verdict for an unsafe policy.
Fix: the StartLifecyclePolicyPreview handler (input text wins over stored policy) and its response serializer.
Traces: ecr.lifecycle-preview-of-submitted-text-evaluates-it-instead-of-the-stored-policy.

Cause 5 of 9: the UploadLayerPart range/size refusal is worded differently.
AWS: Smithy — UploadLayerPart models InvalidLayerPartException (client, HTTP 400) and layerPartBlob @length max 20971520; when partFirstByte..partLastByte describes one byte more than the blob carried, AWS answers 'Provided layer part size <claimed> does not match the blob size <actual>' — fixed text with the two sizes taken from the request.
Emulator: answers the right code with 'Invalid layer part: bytes <first>-<last> do not describe the <n> bytes the request carried'.
Why: the message AWS words for this error class is not produced, so range-mismatch handling in push clients does not match.
Fix: UploadLayerPart's part-range validation (message text).
Traces: ecr.layer-part-whose-range-claims-one-byte-more-than-its-blob-is-refused.

Cause 6 of 9: StartImageScan on an image index is refused with an emulator-worded message.
AWS: Smithy — StartImageScan models UnsupportedImageTypeException (client, HTTP 400); AWS words it "An artifact with media type '<mediaType>' cannot be scanned. For more information, see the Amazon ECR documentation." — fixed text with the artifact's media type from the stored manifest.
Emulator: same code, message "The image with 'imageId {imageDigest:'null', imageTag:'<tag>'}' in the repository with name '<repo>' in the registry with id '<account>' is of a type that cannot be scanned" — and it reports imageDigest:'null' for an image it stored.
Why: the client learns neither which media type was refused nor the documented sentence; an imageDigest of 'null' for a stored image is additionally misleading.
Fix: StartImageScan's unsupported-artifact refusal (message text).
Traces: ecr.start-image-scan-image-index-rejected-unsupported-type.

Cause 7 of 9: StartImageScan with a tag and a non-matching digest is misclassified.
AWS: when imageId carries both an imageTag and an imageDigest that is not that tag's digest, AWS refuses with InvalidParameterException (modeled on StartImageScan) and the fixed message "Invalid parameter failed to satisfy constraint: 'Given tag does not map to the given digest'".
Emulator: refuses with ImageNotFoundException and 'The image with imageId {imageDigest:'<digest>', imageTag:'<tag>'} does not exist within the repository with name '<repo>' in the registry with id '<account>'' — although both the tag and the digest name images that DO exist.
Why: a caller retries or re-pushes an image that is present, instead of correcting the mismatched pair; the error code it branches on is the wrong one.
Fix: StartImageScan's imageId resolution (tag/digest consistency check ahead of the not-found path).
Traces: ecr.start-image-scan-tag-with-other-image-digest-rejected.

Cause 8 of 9: a basic scan of a supported image ends FAILED instead of COMPLETE.
AWS: a basic scan of an image whose layers carry an os-release the scanner supports (e.g. Amazon Linux 2023) reaches imageScanStatus.status COMPLETE and its findings are read through DescribeImageScanFindings.
Emulator: the scan ends {'status': 'FAILED', 'description': 'UnsupportedImageError: The operating system and/or package manager are not supported.'}.
Why: no scan result can ever be read for a scannable image, so scanOnPush pipelines and finding gates never get a verdict.
Fix: the image-scanning component's os/package-manager detection over the pushed layers (and the scan-status state it writes).
Traces: ecr.basic-scan-result-is-read-from-scan-findings-not-describe-images.

Cause 9 of 9: CreateRepositoryCreationTemplate accepts encryptionType KMS_DSSE.
AWS: Smithy — CreateRepositoryCreationTemplate models InvalidParameterException (client, HTTP 400); only AES256 and KMS are valid for a repository creation template, and KMS_DSSE (an enum value of the request shape) is refused with "Invalid parameter at 'encryptionConfiguration' failed to satisfy constraint: 'Invalid encryption configuration: KMS_DSSE encryption is not supported.'" — fixed text — storing nothing.
Emulator: answers 200 and stores a template with encryptionType KMS_DSSE.
Why: a template AWS rejects is persisted and will be applied to repositories created from it, so the encryption posture of every repository it creates is unreproducible on AWS.
Fix: CreateRepositoryCreationTemplate's encryptionConfiguration validation.
Traces: ecr.repository-creation-template-kms-dsse-encryption-rejected.

## Evidence
Cause 1: assert refused == ('InvalidTagParameterException', 'Tag parameters are invalid') -> got ('InvalidTagParameterException', 'An invalid parameter has been specified. Tag keys can have a maximum character length of 128 characters, and tag values can have a maximum length of 256 characters.') on CreateRepository (129-char key; 257-char value) and on TagResource (129-char key).
Cause 2: 'the call was expected to be refused but returned {... lifecyclePolicyText: ..."tagPatternList":["rel*a*b*c*d*"]...}' with HTTPStatusCode 200 (expected InvalidParameterException / "...Total number of * must not exceed 4").
Cause 3: expected "...'Lifecycle policy validation failure: Rule for tagStatus=ANY must have the lowest priority per storage class.'", got "...'Lifecycle policy validation failure: Must specify the highest rulePriority for the rule with tagStatus=ANY; rulePriority 2 is evaluated before rulePriority 4.'".
Cause 4: 'StartLifecyclePolicyPreview echoed repository/registry/text (<repo>, <account>, <the stored policy text>), expected the submitted values'.
Cause 5: 'a range of 10485761 bytes over a 10485760-byte blob was refused (InvalidLayerPartException, "Invalid layer part: bytes 0-10485760 do not describe the 10485760 bytes the request carried"), expected (InvalidLayerPartException, "Provided layer part size 10485761 does not match the blob size 10485760")'.
Cause 6: got ('UnsupportedImageTypeException', "The image with 'imageId {imageDigest:'null', imageTag:'multiarch'}' ... is of a type that cannot be scanned"); expected ('UnsupportedImageTypeException', "An artifact with media type 'application/vnd.oci.image.index.v1+json' cannot be scanned. For more information, see the Amazon ECR documentation.").
Cause 7: got ('ImageNotFoundException', "The image with imageId {imageDigest:'sha256:7350...', imageTag:'stable'} does not exist within the repository ..."); expected ('InvalidParameterException', "Invalid parameter failed to satisfy constraint: 'Given tag does not map to the given digest'").
Cause 8: assert status == 'COMPLETE' -> the basic scan ended {'status': 'FAILED', 'description': 'UnsupportedImageError: The operating system and/or package manager are not supported.'}.
Cause 9: 'expected a refusal, but the call succeeded: {... encryptionConfiguration: {encryptionType: KMS_DSSE} ...}' with HTTPStatusCode 200.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. Cause 1: CreateRepository with a 129-character tag key (and separately a 257-character tag value), and TagResource with a 129-character key -> InvalidTagParameterException with the wrong message.
3. Cause 2: PutLifecyclePolicy whose tagPatternList entry contains five '*' -> 200 instead of InvalidParameterException.
4. Cause 3: PutLifecyclePolicy with a tagStatus=ANY rule at rulePriority 2 ahead of a tagged rule at 4 -> right code, wrong message.
5. Cause 4: StartLifecyclePolicyPreview with an explicit lifecyclePolicyText on a repository that already has a different stored policy -> the stored text is echoed.
6. Cause 5: InitiateLayerUpload then UploadLayerPart with partFirstByte=0, partLastByte=len(blob) (one byte beyond the blob) -> right code, wrong message.
7. Cause 6: PutImage an OCI image index, then StartImageScan on its tag -> wrong message and imageDigest:'null'.
8. Cause 7: push two images, then StartImageScan with imageId={imageTag: <tag of A>, imageDigest: <digest of B>} -> ImageNotFoundException instead of InvalidParameterException.
9. Cause 8: push an image whose layers carry an Amazon Linux 2023 os-release and start a basic scan -> imageScanStatus FAILED/UnsupportedImageError.
10. Cause 9: CreateRepositoryCreationTemplate with encryptionConfiguration={'encryptionType': 'KMS_DSSE'} -> 200 instead of InvalidParameterException.
