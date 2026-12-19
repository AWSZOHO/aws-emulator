Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-copy-image-client-token-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-copy-image-client-token-length-bound ec2-launch-template-versions-describe-name-over-128 ec2-launch-template-versions-name-outside-its-character-set-refused ec2-copy-volumes-missing-source-answered-before-volume-type ec2-volume-snapshot-copy-lifecycle
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CopyImage|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CopyImage|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DescribeLaunchTemplateVersions|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CopyVolumes|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CopyVolumes|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261209T142827Z-ec2-launch-template-name-and-description-refusals-return.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 28d791996b64c70008b4d74023ec50ad027ed185

# EC2 refusals answer a generic ValidationError instead of the EC2 error code and message

> _Note: this issue was identified against the code base at commit `28d791996b64c70008b4d74023ec50ad027ed185`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyImage

## Description
Three net-new causes, all the same fault: when a request must be refused, the emulator answers the generic Smithy constraint envelope (Code 'ValidationError', message "N validation error detected: Value '<v>' at '<member>' failed to satisfy constraint: ...") instead of the EC2-native error code and the message AWS words for that refusal class. HTTP status is 400 on both sides, so only the Code and Message diverge. An open issue, 20261217T064940Z-ec2-out-of-enum-parameter-refusals-answer-validationerror.md, covers the ENUM flavour of this fault only; the three causes below are length/pattern constraints and a missing-resource lookup and are not covered by it.

Cause 1 of 3: CopyImage ClientToken over its length bound (fixture ec2-copy-image-client-token-length-bound, step task#1).
AWS: Smithy: CopyImage.ClientToken targets CopyImageClientToken with @length min 0 max 128 and @idempotencyToken; CopyImage models no errors (ec2Query faults are not modeled), so the refusal comes from the recording: HTTP 400 with Code 'InvalidParameterValue' and Message 'Value (<client-token>) for parameter ClientToken is invalid. Length exceeds maximum of 128.'. Fixed text: 'Value (' ... ') for parameter ClientToken is invalid. Length exceeds maximum of 128.'; the only variable part is the ClientToken value echoed from the request (in this recording a 129-character token).
Emulator: HTTP 400 with Code 'ValidationError' and Message "1 validation error detected: Value '<token>' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: a client that branches on InvalidParameterValue (or parses the 'for parameter X is invalid' wording to find the offending parameter) sees an error code EC2 never returns, so retry/branching logic and operator-facing messages are wrong.
Fix: CopyImage's input validation must raise the EC2 refusal for ClientToken length instead of deferring to the generic constraint reporter.
Traces: ec2-copy-image-client-token-length-bound#task#1 (cluster also covers task#2).

Cause 2 of 3: DescribeLaunchTemplateVersions launch-template name over 128 characters / outside its character set (fixture ec2-launch-template-versions-describe-name-over-128, step task#3).
AWS: Smithy: DescribeLaunchTemplateVersions.LaunchTemplateName targets LaunchTemplateName with @length min 3 max 128 and @pattern ^[a-zA-Z0-9\(\)\.\-/_]+$. Recorded refusal: HTTP 400, Code 'InvalidLaunchTemplateName.MalformedException', Message 'A launch template name must be between 3 and 128 characters, and may contain letters, numbers, and the following characters: - ( ) . / _.' — this message is entirely fixed text (it states the rule, it does not echo the value).
Emulator: HTTP 400, Code 'ValidationError', Message "1 validation error detected: Value '<name>' at 'launchTemplateName' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: the documented InvalidLaunchTemplateName.MalformedException code never appears, so clients cannot distinguish a malformed name from any other validation problem, and the rule AWS states in the message is lost.
Fix: the DescribeLaunchTemplateVersions handler's name validation (shared with the other launch-template reads) must emit InvalidLaunchTemplateName.MalformedException with AWS's fixed message for both the length and the pattern violation.
Traces: ec2-launch-template-versions-describe-name-over-128#task#3 (cluster also covers ec2-launch-template-versions-name-outside-its-character-set-refused#task#3 and #task#4).

Cause 3 of 3: CopyVolumes answers the volumeType enum complaint before resolving the source volume (fixture ec2-copy-volumes-missing-source-answered-before-volume-type, step task#1).
AWS: Smithy: CopyVolumes.SourceVolumeId is @required (target VolumeId) and CopyVolumes.VolumeType is the VolumeType enum. Recorded behavior only: AWS resolves the source volume first and refuses with HTTP 400, Code 'InvalidVolume.NotFound', Message "The volume '<volume-id>' does not exist." — fixed text "The volume '" ... "' does not exist.", with the volume id taken from the request's SourceVolumeId.
Emulator: HTTP 400, Code 'ValidationError', Message "1 validation error detected: Value '<volume-type>' at 'volumeType' failed to satisfy constraint: Member must satisfy enum value set: [standard, io1, io2, gp2, sc1, st1, gp3, gp3a, io2a]" — the wrong code, and a complaint about a different member because the enum check runs before the lookup.
Why: a client deleting/recreating volumes cannot tell 'source gone' (InvalidVolume.NotFound, not retryable the same way) from a bad parameter, and never learns which volume is missing.
Fix: CopyVolumes' handler must resolve SourceVolumeId against state and raise InvalidVolume.NotFound before (or instead of) the generic input-constraint pass.
Traces: ec2-copy-volumes-missing-source-answered-before-volume-type#task#1 (cluster also covers task#2 and ec2-volume-snapshot-copy-lifecycle#task#3).

## Evidence
Cause 1 — ec2-copy-image-client-token-length-bound#task#1, CopyImage, status 400 both sides:
  expected $.Response.Errors.Error.Code = 'InvalidParameterValue'; actual 'ValidationError'
  expected $.Response.Errors.Error.Message = 'Value (copy-token-...01234z) for parameter ClientToken is invalid. Length exceeds maximum of 128.'
  actual   "1 validation error detected: Value 'copy-token-...01234z' at 'clientToken' failed to satisfy constraint: Member must have length less than or equal to 128"

Cause 2 — ec2-launch-template-versions-describe-name-over-128#task#3, DescribeLaunchTemplateVersions, status 400 both sides:
  expected Code 'InvalidLaunchTemplateName.MalformedException'; actual 'ValidationError'
  expected Message 'A launch template name must be between 3 and 128 characters, and may contain letters, numbers, and the following characters: - ( ) . / _.'
  actual   "1 validation error detected: Value 'sim2real-probe-ec2-lt-name-of-exactly-one-hundred-twenty-eight-...' at 'launchTemplateName' failed to satisfy constraint: Member must have length less than or equal to 128"

Cause 3 — ec2-copy-volumes-missing-source-answered-before-volume-type#task#1, CopyVolumes, status 400 both sides:
  expected Code 'InvalidVolume.NotFound'; actual 'ValidationError'
  expected Message "The volume 'vol-07f6e5d4c3b2a1908' does not exist."
  actual   "1 validation error detected: Value 'gp4' at 'volumeType' failed to satisfy constraint: Member must satisfy enum value set: [standard, io1, io2, gp2, sc1, st1, gp3, gp3a, io2a]"

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Cause 1: replay fixture ec2-copy-image-client-token-length-bound, step task#1 — CopyImage with a 129-character ClientToken; compare Response.Errors.Error.Code/Message.
3. Cause 2: replay fixture ec2-launch-template-versions-describe-name-over-128, step task#3 — DescribeLaunchTemplateVersions with a 129-character LaunchTemplateName.
4. Cause 3: replay fixture ec2-copy-volumes-missing-source-answered-before-volume-type, step task#1 — CopyVolumes naming a non-existent SourceVolumeId together with VolumeType 'gp4'.
