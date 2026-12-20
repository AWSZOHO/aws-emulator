Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__s3.list-resources-unlistable-type-rejected-beside-native-bucket-listing
Issue-Key: cloudcontrol__s3.list-resources-unlistable-type-rejected-beside-native-bucket-listing|run#18|AssertionError|assert got == want, f"expected {want!r}, got {got!r}"
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.s3#AmazonS3
Issue-Commit: c9c84a88dcda64cea3f76792b84b805753e63b36

# cloudcontrol__s3: AWS::MediaTailor::ChannelPolicy is absent from the type registry, so ListResources on it is refused with TypeNotFoundException instead of UnsupportedActionException

> _Note: this issue was identified against the code base at commit `c9c84a88dcda64cea3f76792b84b805753e63b36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
ONE net-new root cause.

Cause 1 of 1: a registered type that merely lacks a LIST handler is reported as a type that does not exist, so the action-support refusal is replaced by a type-level one.
AWS: AWS::MediaTailor::ChannelPolicy is a registered public resource type whose schema declares create, read, update and delete handlers but NO list handler. ListResources on it is therefore refused with UnsupportedActionException and Message "Resource type AWS::MediaTailor::ChannelPolicy does not support LIST action" (Smithy: com.amazonaws.cloudcontrol#UnsupportedActionException, errorKind client, @httpError 405; the recorded wire status for this service is 400). The fixed text is "Resource type " + " does not support " + " action"; the variable parts are the TypeName copied from the request and the action word. AWS::S3::Bucket lists normally in the same run, so the refusal is decided from the type's handler metadata, not from the store being empty.
Emulator: the call is refused with TypeNotFoundException "The type 'AWS::MediaTailor::ChannelPolicy' cannot be found." (Smithy: com.amazonaws.cloudcontrol#TypeNotFoundException, errorKind client, @httpError 404) — a different error code, a different class of diagnosis, and a claim that the type does not exist.
Why: "this type exists but cannot be listed" and "this type does not exist" demand opposite reactions from a caller. Code that branches on UnsupportedActionException to fall back to the type-specific MediaTailor API never fires; code that treats TypeNotFoundException as a spelling or version error drops a type name that is correct, and the resource remains reachable through CreateResource/GetResource, contradicting the refusal.
Fix: the type-registry seed/state must carry AWS::MediaTailor::ChannelPolicy with its handlers block (no list handler), and the ListResources action gate must refuse from that metadata. Open issue 20261217T020047Z-cloudcontrol-s3-listresources-of-an-unlistable-type-aws.md records the earlier form of this same check — an HTTP 200 empty page — and does NOT carry this check's replay key; the emulator now refuses instead, with the wrong code, so the required answer (UnsupportedActionException at HTTP 400 with the message above) is still not served.
Traces: cloudcontrol__s3.list-resources-unlistable-type-rejected-beside-native-bucket-listing.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1).

cloudcontrol__s3.list-resources-unlistable-type-rejected-beside-native-bucket-listing [mismatch]: expected ('UnsupportedActionException', 'Resource type AWS::MediaTailor::ChannelPolicy does not support LIST action'), got ('TypeNotFoundException', "The type 'AWS::MediaTailor::ChannelPolicy' cannot be found."). The check's positive control in the same run passes: a bucket created through S3's own CreateBucket is listed by cc.list_resources(TypeName="AWS::S3::Bucket") and cc.get_resource reports its BucketName.

## Steps to Reproduce
Boot the emulator; cc = boto3.client("cloudcontrol", endpoint_url=<emulator>), s3 = boto3.client("s3", endpoint_url=<emulator>).

1. s3.create_bucket(Bucket="<name>") (with CreateBucketConfiguration.LocationConstraint outside us-east-1), then cc.list_resources(TypeName="AWS::S3::Bucket") → lists the bucket, and cc.get_resource(TypeName="AWS::S3::Bucket", Identifier="<name>") reports BucketName (passes today).
2. cc.list_resources(TypeName="AWS::MediaTailor::ChannelPolicy") → must be refused with UnsupportedActionException at HTTP 400, Message "Resource type AWS::MediaTailor::ChannelPolicy does not support LIST action"; observed TypeNotFoundException "The type 'AWS::MediaTailor::ChannelPolicy' cannot be found."
3. cloudformation.describe_type(Type="RESOURCE", TypeName="AWS::MediaTailor::ChannelPolicy")["Schema"]["handlers"] must name create/read/update/delete and omit list.
