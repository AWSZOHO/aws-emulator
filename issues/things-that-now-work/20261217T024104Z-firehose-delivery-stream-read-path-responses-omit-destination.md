Issue-Source: trace-sweep-divergence
Issue-Trace: firehose-create-splunk-hec-endpoint-length-bound
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: firehose-create-splunk-hec-endpoint-length-bound firehose-splunk-backup-buffering-interval-range firehose-splunk-hec-ack-timeout-range firehose-describe-delivery-stream-exclusive-start-destination-id-charset firehose-update-destination-s3-backup-buffer-interval-bounds firehose-untag-delivery-stream-tag-key-character-class firehose-list-tags-exclusive-start-key-aws-prefix-accepted
Issue-Shape-Id: com.amazonaws.firehose#Firehose_20150804
Issue-Key: firehose|DescribeDeliveryStream|2xx->2xx|$.DeliveryStreamDescription.Destinations[*].SplunkDestinationDescription.HECAcknowledgmentTimeoutInSeconds
Issue-Key: firehose|DescribeDeliveryStream|2xx->2xx|$.DeliveryStreamDescription.Destinations[*].SplunkDestinationDescription.RetryOptions
Issue-Key: firehose|DescribeDeliveryStream|2xx->2xx|$.DeliveryStreamDescription.Destinations[*].SplunkDestinationDescription.S3DestinationDescription.BufferingHints.IntervalInSeconds
Issue-Key: firehose|DescribeDeliveryStream|2xx->2xx|$.DeliveryStreamDescription.Destinations[*]
Issue-Key: firehose|DescribeDeliveryStream|2xx->2xx|$.DeliveryStreamDescription.Destinations[*].ExtendedS3DestinationDescription.S3BackupDescription.BufferingHints.IntervalInSeconds
Issue-Key: firehose|ListTagsForDeliveryStream|2xx->2xx|$.Tags[Key="cost-center/team=a+b@c_d"]
Issue-Key: firehose|ListTagsForDeliveryStream|2xx->4xx|$.HasMoreTags
Issue-Key: firehose|ListTagsForDeliveryStream|2xx->4xx|$.Tags
Issue-Key: firehose|ListTagsForDeliveryStream|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# firehose: delivery-stream read-path responses omit destination defaults, drop destinations and tags, and refuse a valid ListTagsForDeliveryStream start key (7 causes)

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDeliveryStream

## Description
Seven net-new root causes on the Firehose read path: DescribeDeliveryStream does not materialise the destination defaults AWS returns, drops destination and tag entries that exist, and does not project an applied update; ListTagsForDeliveryStream drops a tag and refuses a start key AWS accepts. All seven are independent of the open issues 20261216T210510Z-firehose-updatedestination-refusal-wording-describedeliverystream-conversion-projection-listdeliverystreams.md (DataFormatConversionConfiguration.Enabled projection) and 20261216T230851Z-firehose-3-net-new-causes-a-just-created.md (stream status/encryption lifecycle), neither of which covers any of them. Each must be closed before submitting.

Cause 1 of 7: a Splunk destination is described without the Splunk defaults AWS fills in.
AWS: Smithy com.amazonaws.firehose#SplunkDestinationDescription.HECAcknowledgmentTimeoutInSeconds (@range min 180, max 600) and .RetryOptions -> SplunkRetryOptions.DurationInSeconds (@range min 0, max 7200); SplunkDestinationDescription.BufferingHints is documented "If no value is specified, the default values for Splunk are used." Recorded behavior: a Splunk destination created without those members is described (200) with HECAcknowledgmentTimeoutInSeconds = 180 and RetryOptions = {"DurationInSeconds": 300} — the defaults are materialised in state and returned on every describe, not omitted.
Emulator: DescribeDeliveryStream answers 200 but Destinations[0].SplunkDestinationDescription has neither HECAcknowledgmentTimeoutInSeconds nor RetryOptions (both absent/None).
Why: a client reading back its Splunk destination cannot see the acknowledgment timeout or retry duration actually in force, and code that indexes those members on a describe result raises instead of reading the default.
Fix: the CreateDeliveryStream state write for Splunk destinations (materialise the documented defaults) and the DescribeDeliveryStream serializer for SplunkDestinationDescription.
Traces: firehose-create-splunk-hec-endpoint-length-bound#task#7 (also firehose-splunk-backup-buffering-interval-range#task#5).

Cause 2 of 7: RetryOptions stays absent even when the stream is created and updated with an explicit HEC acknowledgment timeout.
AWS: as above — SplunkDestinationDescription.RetryOptions is always projected with its DurationInSeconds (recorded: 300) whether or not the request named it, and it survives an UpdateDestination that changes only HECAcknowledgmentTimeoutInSeconds.
Emulator: across create, update and re-describe the described SplunkDestinationDescription never carries RetryOptions at all.
Why: the retry window the stream will actually use is invisible to the client, and an update-then-read round trip loses a member AWS preserves.
Fix: the Splunk destination state model + the UpdateDestination merge path, which must keep (and default) RetryOptions.
Traces: firehose-splunk-hec-ack-timeout-range#task#5, firehose-splunk-hec-ack-timeout-range#task#10, firehose-splunk-hec-ack-timeout-range#task#12.

Cause 3 of 7: the same Splunk defaults are missing and the nested S3 buffering interval is described as the rejected request value.
AWS: as in Cause 1 for HECAcknowledgmentTimeoutInSeconds/RetryOptions. For the nested S3DestinationDescription.BufferingHints.IntervalInSeconds, AWS rejects an S3-backup buffering interval below the 60 s floor (see the companion validation issue) and therefore describes the last accepted value — recorded 60 — never the refused one.
Emulator: describes HECAcknowledgmentTimeoutInSeconds and RetryOptions as absent, and S3DestinationDescription.BufferingHints.IntervalInSeconds as 59 where 60 is expected: the out-of-range interval from the refused update was written into state.
Why: the client reads back a buffering interval the service would never accept, so its configuration view is both wrong and unreproducible on real AWS.
Fix: the UpdateDestination handler's validation-before-commit ordering for Splunk S3 backup buffering hints, plus the Splunk description defaults of Cause 1.
Traces: firehose-splunk-backup-buffering-interval-range#task#11.

Cause 4 of 7: DescribeDeliveryStream with ExclusiveStartDestinationId returns no destination at all.
AWS: Smithy DescribeDeliveryStream.ExclusiveStartDestinationId -> DestinationId (@length 1..100, @pattern ^[a-zA-Z0-9-]+$); DeliveryStreamDescription.Destinations is @required. The start id is the exclusive *start* of the destination listing, and a stream's single destination id is of the form destinationId-<12 digits>; a describe that starts before that id still returns the destination, with its ExtendedS3DestinationDescription and the mirrored S3DestinationDescription.
Emulator: answers 200 but Destinations[0] is absent — the destination list comes back empty, so the only destination of the stream is invisible.
Why: any paginated or start-key-based read of a stream's destinations sees an empty list, and a client cannot retrieve the destination configuration it just created.
Fix: the DescribeDeliveryStream handler's ExclusiveStartDestinationId filtering of the destination list.
Traces: firehose-describe-delivery-stream-exclusive-start-destination-id-charset#task#7.

Cause 5 of 7: an accepted S3-backup buffering-interval update is not projected into the description.
AWS: ExtendedS3DestinationDescription.S3BackupDescription -> S3DestinationDescription.BufferingHints (@required). After an UpdateDestination that sets the S3 backup BufferingHints.IntervalInSeconds to the upper bound (recorded 900), DescribeDeliveryStream returns that value for S3BackupDescription.BufferingHints.IntervalInSeconds.
Emulator: describes S3BackupDescription.BufferingHints.IntervalInSeconds as 0 and never converges — the replay polled it 30 times and it stayed 0.
Why: the accepted update is silently not applied (or projected), so a client that writes a backup buffering interval and reads it back sees a value it never set, and a wait-for-convergence loop never terminates.
Fix: the UpdateDestination state write / DescribeDeliveryStream serializer for ExtendedS3 S3BackupDescription buffering hints.
Traces: firehose-update-destination-s3-backup-buffer-interval-bounds#task#11.

Cause 6 of 7: a tag whose key uses the punctuation the tag charset allows is not returned by ListTagsForDeliveryStream.
AWS: Smithy com.amazonaws.firehose#TagKey @length 1..128, @pattern ^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$ — '/', '=', '+', '@' and '_' are all legal key characters. A tag whose key uses them (recorded key "cost-center/team=a+b@c_d") is stored by TagDeliveryStream and returned by ListTagsForDeliveryStream (200) as a {Key, Value} entry; ListTagsForDeliveryStreamOutput.Tags is @required.
Emulator: answers 200 but the entry for that key is absent from Tags — the tag is either not stored or not serialized.
Why: tags with perfectly legal punctuation vanish, so tag-based inventory and tag-conditioned authorization built against AWS behave differently here.
Fix: the TagDeliveryStream state write / ListTagsForDeliveryStream serializer tag-key handling (it must not filter keys on anything narrower than the TagKey pattern).
Traces: firehose-untag-delivery-stream-tag-key-character-class#task#9.

Cause 7 of 7: ListTagsForDeliveryStream refuses an ExclusiveStartTagKey that begins with "aws:".
AWS (recorded behavior; the model's constraint is not enforced on this member): although Smithy ListTagsForDeliveryStream.ExclusiveStartTagKey -> TagKey carries @pattern ^(?!aws:)[\p{L}\p{Z}\p{N}_.:\/=+\-@%]*$, the service accepts an "aws:"-prefixed start key and answers 200 with the tags ordered after it — recorded {"HasMoreTags": false, "Tags": [{"Key": "zone", "Value": "last"}]}. The negative lookahead is enforced where tags are *written*, not on this pagination cursor.
Emulator: answers HTTP 400 with no Tags/HasMoreTags, rejecting the call outright.
Why: paging tags from a cursor that happens to sort after an AWS-reserved key fails here but succeeds on AWS, so a client's tag pagination loop aborts mid-listing.
Fix: the ListTagsForDeliveryStream handler's input validation for ExclusiveStartTagKey (drop the reserved-prefix rejection on the cursor; keep length/charset).
Traces: firehose-list-tags-exclusive-start-key-aws-prefix-accepted#task#6.

## Evidence
Cause 1 — firehose-create-splunk-hec-endpoint-length-bound#task#7 (DescribeDeliveryStream, 200 vs 200): $.DeliveryStreamDescription.Destinations[0].SplunkDestinationDescription.HECAcknowledgmentTimeoutInSeconds missing (expected 180, got None); $...SplunkDestinationDescription.RetryOptions missing (expected {'DurationInSeconds': 300}, got None). Cluster also covers firehose-splunk-backup-buffering-interval-range#task#5.
Cause 2 — firehose-splunk-hec-ack-timeout-range#task#5 (DescribeDeliveryStream, 200 vs 200): $...SplunkDestinationDescription.RetryOptions missing (expected {'DurationInSeconds': 300}, got None); same at task#10 and task#12 of that fixture.
Cause 3 — firehose-splunk-backup-buffering-interval-range#task#11 (DescribeDeliveryStream, 200 vs 200): HECAcknowledgmentTimeoutInSeconds missing (expected 180); RetryOptions missing (expected {'DurationInSeconds': 300}); $...SplunkDestinationDescription.S3DestinationDescription.BufferingHints.IntervalInSeconds value_mismatch (expected 60, got 59).
Cause 4 — firehose-describe-delivery-stream-exclusive-start-destination-id-charset#task#7 (DescribeDeliveryStream, 200 vs 200): $.DeliveryStreamDescription.Destinations[0] missing — expected a destination entry carrying DestinationId 'destinationId-<12 digits>' with both ExtendedS3DestinationDescription and S3DestinationDescription (BucketARN/RoleARN/BufferingHints{IntervalInSeconds 60, SizeInMBs 1}/CompressionFormat UNCOMPRESSED/EncryptionConfiguration{NoEncryptionConfig NoEncryption}/S3BackupMode Disabled) — got None.
Cause 5 — firehose-update-destination-s3-backup-buffer-interval-bounds#task#11 (DescribeDeliveryStream, 200 vs 200): $...ExtendedS3DestinationDescription.S3BackupDescription.BufferingHints.IntervalInSeconds value_mismatch (expected 900, got 0), and poll: not in [900] after 30 attempt(s).
Cause 6 — firehose-untag-delivery-stream-tag-key-character-class#task#9 (ListTagsForDeliveryStream, 200 vs 200): $.Tags[Key="cost-center/team=a+b@c_d"] missing (expected {'Key': 'cost-center/team=a+b@c_d', 'Value': 'punctuation'}, got None).
Cause 7 — firehose-list-tags-exclusive-start-key-aws-prefix-accepted#task#6 (ListTagsForDeliveryStream): status expected 200, got 400; $.HasMoreTags missing (expected False); $.Tags missing (expected [{'Key': 'zone', 'Value': 'last'}]).

## Steps to Reproduce
1. CreateDeliveryStream with a SplunkDestinationConfiguration that omits HECAcknowledgmentTimeoutInSeconds and RetryOptions, then DescribeDeliveryStream and read Destinations[0].SplunkDestinationDescription -> HECAcknowledgmentTimeoutInSeconds and RetryOptions are absent (Cause 1).
2. Create a Splunk stream with an explicit HECAcknowledgmentTimeoutInSeconds, UpdateDestination to another in-range value, describe after each -> RetryOptions never appears (Cause 2).
3. On a Splunk stream, UpdateDestination with S3 backup BufferingHints.IntervalInSeconds = 59, then DescribeDeliveryStream -> the nested S3DestinationDescription.BufferingHints.IntervalInSeconds reads 59 (Cause 3).
4. Create an ExtendedS3 stream, note its Destinations[0].DestinationId, then DescribeDeliveryStream with ExclusiveStartDestinationId set to an id sorting before it -> Destinations is empty (Cause 4).
5. UpdateDestination setting ExtendedS3 S3BackupUpdate.BufferingHints.IntervalInSeconds = 900, then poll DescribeDeliveryStream -> S3BackupDescription.BufferingHints.IntervalInSeconds stays 0 (Cause 5).
6. TagDeliveryStream with key 'cost-center/team=a+b@c_d', then ListTagsForDeliveryStream -> that tag is not listed (Cause 6).
7. ListTagsForDeliveryStream with ExclusiveStartTagKey = 'aws:something' on a tagged stream -> HTTP 400 instead of 200 with the tags after that key (Cause 7).
