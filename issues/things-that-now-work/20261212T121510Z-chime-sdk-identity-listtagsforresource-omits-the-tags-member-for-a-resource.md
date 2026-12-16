Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-identity-tag-resource-lifecycle-roundtrip
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-identity-tag-resource-lifecycle-roundtrip
Issue-Shape-Id: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Key: chime-sdk-identity|ListTagsForResource|2xx->2xx|$
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Trace-Services: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 387f4388b12712ce55b29010fc629a351a4086dd

# ListTagsForResource omits the Tags member for a resource with no tags instead of returning an empty list

> _Note: this issue was identified against the code base at commit `387f4388b12712ce55b29010fc629a351a4086dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Cause 1 of 1: ListTagsForResource reports "this resource carries no tags" by LEAVING the output member out of the body, where AWS serializes the member as a present, zero-length list.

AWS: Smithy model services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/smithy-model/com-amazonaws-chimesdkidentity-chimeidentityservice.json models ListTagsForResource as GET /tags with ResourceARN bound to the `arn` query string and output ListTagsForResourceResponse$Tags targeting TagList (@length min 1, max 50); success status 200. The @length bound constrains a tag set a client SUBMITS (TagResource/CreateAppInstance input); the model does not state that an empty output collection is serialized by omission. Recorded behavior (fixture chime-sdk-identity-tag-resource-lifecycle-roundtrip, step task#5): after the tag-resource / untag-resource roundtrip leaves the resource carrying no tags, the listing answers HTTP 200 with body {"Tags": []} — the member is PRESENT and holds an empty list. There is no error code or message in play here: both AWS and the emulator answer 200, and the divergence is entirely in the response body.

Emulator: the same step answers HTTP 200 with body {} — the Tags member is absent. Replay detail: `$: empty_body (expected {'Tags': []}, got {})`, verdict mismatch, expected_status 200, actual_status 200. The omission is deliberate, not accidental: the handler computes the tag vector and then writes `tags: (!tags.is_empty()).then_some(tags)`, justified in its own comment by reading TagList's @length(min: 1) as forbidding an empty value on the way OUT. The crate's end-to-end test pins that reading as the rule (`an_empty_tag_set_is_reported_by_leaving_the_bounded_member_out` asserts `body.get("Tags") == None` for every untagged resource), so the test will have to be re-pinned to the recorded wire shape along with the handler.

Why: a client that reads the tag set of an untagged resource gets a missing/null collection instead of an empty one. In a generated SDK the member deserializes to null/None rather than an empty list, so iterating it, calling .length/.len() on it, or chaining it into a tag-diff or an idempotent "ensure these tags" reconcile throws or takes a wrong branch, while against real AWS the same code sees an empty list and proceeds. It also makes "resource has no tags" wire-indistinguishable from "the service did not report tags", so a caller cannot tell a fully-untagged resource from an unanswered field, and a tag-removal roundtrip that AWS confirms as complete looks unconfirmed.

Fix: the ListTagsForResource output serialization — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/list_tags_for_resource.rs, the `Ok(ListTagsForResourceOutput { ... })` construction at the end of `handle`, which must emit the member whenever the resource resolves, carrying exactly the pairs the shared tag directory holds and a zero-length list when it holds none. The same reading of TagList's @length as an output-side prohibition is documented as a cross-handler rule in that file's module and test docs, so correct the rule there too rather than only the one expression, and leave the INPUT-side @length validation (TagResource and the creates) unchanged — that bound is a real constraint on submitted tag sets.

Traces: chime-sdk-identity-tag-resource-lifecycle-roundtrip#task#5.

No open issue covers this: the open chime-sdk-identity issues concern DescribeAppInstanceBot error classes, CreateAppInstance tag-rollback lock order, TagResource ARN-depth validation, a ListAppInstances NextToken rule statement and PutAppInstanceUserExpirationSettings expiry, none of which touch ListTagsForResource's response body.

## Evidence
Fixture chime-sdk-identity-tag-resource-lifecycle-roundtrip, step task#5, operation ListTagsForResource (GET /tags?arn=<resource ARN>), issued after the fixture's tag/untag roundtrip leaves the addressed resource carrying no tags.

Expected (recorded AWS): HTTP 200, body {"Tags": []} — the Tags member present, holding a zero-length list.
Actual (emulator):      HTTP 200, body {} — the Tags member absent.

Replay cluster: divergence_key service=chime-sdk-identity|ListTagsForResource|status=200->200|keys=$, verdict mismatch, detail "$: empty_body (expected {'Tags': []}, got {})", affected_count 1 (chime-sdk-identity-tag-resource-lifecycle-roundtrip#task#5). Statuses agree (200 vs 200); the divergence is the presence of the output member only, so no status, error code or error message differs.

Source of the emulator behavior: src/ops/list_tags_for_resource.rs, end of `handle` — `tags: (!tags.is_empty()).then_some(tags)`, with the adjacent comment asserting that TagList's @length(min: 1) means an empty tag set must be reported by omitting the member. The crate test `an_empty_tag_set_is_reported_by_leaving_the_bounded_member_out` asserts `body.get("Tags") == None` for eleven untagged-resource rows, pinning the diverging shape.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Create an app instance (POST /app-instances), then tag the resulting ARN (POST /tags?operation=tag-resource with ResourceARN + Tags) and remove every key again (POST /tags?operation=untag-resource with ResourceARN + TagKeys), so the resource exists and carries no tags. Equivalently, create any app instance / app-instance user / app-instance bot without a Tags member.
3. GET /tags?arn=<url-encoded resource ARN> against the chime-sdk-identity endpoint.
4. Observe HTTP 200 with body {} — no Tags member. AWS answers HTTP 200 with {"Tags": []}.
5. Replay fixture chime-sdk-identity-tag-resource-lifecycle-roundtrip, step task#5 to see the same mismatch reported as `$: empty_body (expected {'Tags': []}, got {})`.
