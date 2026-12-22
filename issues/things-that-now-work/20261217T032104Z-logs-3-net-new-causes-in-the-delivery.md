Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.describe-deliveries-lists-configured-settings-while-get-resolves-defaults logs.describe-delivery-destinations-item-matches-get-for-log-group-and-bucket logs.describe-delivery-sources-item-matches-get-and-deleted-source-get-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.describe-deliveries-lists-configured-settings-while-get-resolves-defaults|run#25|AssertionError|assert unset == [], (
Issue-Key: logs.describe-delivery-destinations-item-matches-get-for-log-group-and-bucket|run#18|AssertionError|assert inline == [], f"destination {name!r} carries tags inline in the {inline!r} view"
Issue-Key: logs.describe-delivery-sources-item-matches-get-and-deleted-source-get-rejected|run#14|AssertionError|assert got == ("ResourceNotFoundException",
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# logs: 3 net-new causes in the delivery views — DescribeDeliveries echoes resolved defaults, destination views carry tags inline, and ListTagsForResource on a deleted delivery source uses the wrong message

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDeliveries / DescribeDeliveryDestinations / GetDeliveryDestination / ListTagsForResource

## Description
Three divergences between the emulator's delivery listings and AWS's.

Cause 1 of 3: DescribeDeliveries reports settings the delivery never configured. AWS: recorded behavior only — the LISTING carries only the settings that were configured on the delivery, while the per-resource GET resolves defaults; a delivery created without recordFields or an s3DeliveryConfiguration appears in DescribeDeliveries WITHOUT those members. Emulator: the listing carries `recordFields` and `s3DeliveryConfiguration` for a delivery that never set them.
Check: logs.describe-deliveries-lists-configured-settings-while-get-resolves-defaults

Cause 2 of 3: delivery-destination views carry tags inline. AWS: recorded behavior only — neither GetDeliveryDestination nor DescribeDeliveryDestinations embeds the destination's tags in the resource body; tags are read with ListTagsForResource against the destination's ARN. Emulator: the destination carries its tags inline in both the get and the list view.
Check: logs.describe-delivery-destinations-item-matches-get-for-log-group-and-bucket

Cause 3 of 3: ListTagsForResource on a deleted delivery source's ARN answers the wrong message. AWS: recorded behavior only for the exact text — the call is refused `ResourceNotFoundException` with `Requested Delivery Source does not exist in this account.` (entirely fixed text), the same sentence GetDeliverySource uses for the deleted source. Emulator: it answers ResourceNotFoundException with `The specified delivery source does not exist.` — note GetDeliverySource in the same check returns AWS's sentence, so only the ListTagsForResource path diverges.
Check: logs.describe-delivery-sources-item-matches-get-and-deleted-source-get-rejected

Why: causes 1 and 2 make the listing disagree with AWS's: a client that round-trips a listed delivery (or diffs list against get to find what is explicitly configured, as IaC drift detection does) sees configuration that was never set and tags where AWS has none, so it rewrites settings it should leave alone. Cause 3 gives a client that matches on the refusal text for a deleted source a message it does not recognise, even though the code is right.
Fix: the delivery listing serializers in the CloudWatch Logs handler (DescribeDeliveries must project only configured members; the delivery-destination get/list bodies must not embed tags) and ListTagsForResource's not-found message for a delivery-source ARN.

## Evidence
logs.describe-deliveries-lists-configured-settings-while-get-resolves-defaults:
  AssertionError: DescribeDeliveries reports ['recordFields', 's3DeliveryConfiguration'] for a delivery that never set them; the listing carries only configured settings
logs.describe-delivery-destinations-item-matches-get-for-log-group-and-bucket:
  AssertionError: destination 'sim2real-dst-cwl-<id>' carries tags inline in the ['get', 'list'] view
logs.describe-delivery-sources-item-matches-get-and-deleted-source-get-rejected:
  assert got == ("ResourceNotFoundException", "Requested Delivery Source does not exist in this account.")
  AssertionError: ListTagsForResource on the deleted source's arn answered ('ResourceNotFoundException', 'The specified delivery source does not exist.')

## Steps to Reproduce
1. CreateDelivery without recordFields or s3DeliveryConfiguration, then DescribeDeliveries — the listed item carries both members.
2. PutDeliveryDestination for a log group and for a bucket with tags, then GetDeliveryDestination and DescribeDeliveryDestinations — the tags appear inline in the resource body.
3. PutDeliverySource, DeleteDeliverySource, then ListTagsForResource(resourceArn=<the deleted source's arn>) — the message is 'The specified delivery source does not exist.' instead of 'Requested Delivery Source does not exist in this account.'
