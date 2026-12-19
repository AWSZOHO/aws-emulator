Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ebs#Ebs
Issue-Commit: 640a4c972a0b81d072f222926427dd8721c9f20d

# ListChangedBlocks reports the first snapshot's token expiry even when the page hands out no FirstBlockToken

_Filed: 2026-12-15T18:34:32Z_
_Operation: ListChangedBlocks | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `640a4c972a0b81d072f222926427dd8721c9f20d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListChangedBlocks` computes its `ExpiryTime` as `first.expiry_time.min(second.expiry_time)` unconditionally, for every answer that reports at least one changed block. The comment sitting directly on that expression states the rule the code is supposed to implement: the reported instant is "the earliest at which any of them [the tokens this answer hands out] stops resolving", and the member must not be "filled with the expiry of tokens nobody was given".

But a `ChangedBlock` carries a `FirstBlockToken` only where the first snapshot holds a block at that index — the handler's own `changed_blocks` helper builds it with `first.blocks.get(block_index).map(...)`, and the model documents the absence. So a page every one of whose entries is an index the FIRST snapshot does not hold (the ordinary parent/child case: the child wrote blocks at indexes the parent never had) hands out NO token of the first snapshot at all, yet the instant reported is still pulled down to `first.expiry_time` whenever that is the earlier of the two. That is precisely "the expiry of tokens nobody was given".

Because a block token stops resolving at the expiry of the snapshot it belongs to (`Snapshot::block_tokens_valid_at` compares `now < self.expiry_time` of that one snapshot), the only tokens such an answer handed out keep resolving until `second.expiry_time`. A caller that reads the deadline off the response is told its tokens die at an instant that can be arbitrarily earlier than when they actually do — the two snapshots of one lineage can carry different `Timeout` values and are anchored at different last-write instants, so the gap can be up to the whole 10..4320-minute modelled range.

The sibling listing applies the rule correctly: `ListSnapshotBlocks` reports `snapshot.expiry_time` of the one snapshot whose tokens it hands out.

## Evidence

Code side (the rule the comment states, broken by the line under it) — services/service-com-amazonaws-ebs-ebs/src/ops/list_changed_blocks.rs:305-312:
```
            // "The time when the `BlockToken` expires": the tokens this answer hands out
            // are of BOTH snapshots, so the one instant it reports is the earliest at
            // which any of them stops resolving. An answer that hands out no token has no
            // such instant to report, so the member is OMITTED rather than filled with the
            // expiry of tokens nobody was given.
            expiry_time: reports_changed_blocks.then(|| {
                ::aws_smithy_types::DateTime::from(first.expiry_time.min(second.expiry_time))
            }),
```
Nothing in that expression consults whether any entry of `page` actually carries a `FirstBlockToken`; the only condition is `reports_changed_blocks = !page.is_empty()` (services/service-com-amazonaws-ebs-ebs/src/ops/list_changed_blocks.rs:301).

That a first-side token can be absent is the handler's own construction — services/service-com-amazonaws-ebs-ebs/src/ops/list_changed_blocks.rs:353-356:
```
            first_block_token: first
                .blocks
                .get(block_index)
                .map(|entry| entry.block_token.clone()),
```
and the model says so: `smithy_query(query="shape", shape="com.amazonaws.ebs#ChangedBlock")` reports `FirstBlockToken` — "The block token for the block index of the `FirstSnapshotId` specified in the `ListChangedBlocks` operation. This value is absent if the first snapshot does not have the changed block that is on the second snapshot."

When a token really stops resolving — services/service-com-amazonaws-ebs-ebs/src/state.rs:505-507:
```
    fn block_tokens_valid_at(&self, now: SystemTime) -> bool {
        now < self.expiry_time
    }
```
and its doc, services/service-com-amazonaws-ebs-ebs/src/state.rs:500-504, asserts the invariant this handler breaks: "`ListSnapshotBlocksResponse$ExpiryTime` is 'The time when the `BlockToken` expires' (the same member and the same sentence on `ListChangedBlocksResponse`), and the instant both listings report for this snapshot is [`Self::expiry_time`]" — for `ListChangedBlocks` the instant reported for the second snapshot is NOT its own `expiry_time` whenever the first snapshot's is earlier.

The sibling that gets it right — services/service-com-amazonaws-ebs-ebs/src/ops/list_snapshot_blocks.rs:255:
```
            expiry_time: Some(::aws_smithy_types::DateTime::from(snapshot.expiry_time)),
```

Test coverage: services/service-com-amazonaws-ebs-ebs/tests/all/block_listing_members_across_a_page_walk.rs:394-399 only asserts that every page of ONE comparison walk reports the SAME instant (`expiries.iter().all(|reported| *reported == first)`), never WHICH instant; its fixture (lines 340-343) is exactly the all-`FirstBlockToken`-absent case — the parent holds index 0 and the child writes 1..=100 plus 1500 — so no existing test pins the value this issue is about. services/service-com-amazonaws-ebs-ebs/tests/all/block_tokens_expire_at_their_reported_instant.rs pins the token/expiry relation only through `ListSnapshotBlocks`.

## Steps to Reproduce

1. POST /snapshots {"VolumeSize": 1, "Timeout": 10} to mint parent P; PUT one 524288-byte block at index 0 (x-amz-Data-Length: 524288 plus the matching x-amz-Checksum); POST /snapshots/completion/{P} with x-amz-ChangedBlocksCount: 1 twice so P seals `completed`.
2. POST /snapshots {"VolumeSize": 1, "Timeout": 4320, "ParentSnapshotId": "{P}"} to mint child C; PUT a 524288-byte block at index 1 (an index P does not hold); complete C with x-amz-ChangedBlocksCount: 1 so it seals `completed`. C's expiry_time is now ~4320 minutes out, P's ~10 minutes out.
3. GET /snapshots/{C}/changedblocks?firstSnapshotId={P}
4. Observe the 200 body: ChangedBlocks carries one entry for index 1 with SecondBlockToken and NO FirstBlockToken — so the answer handed out no token of P — yet ExpiryTime is P's instant (~10 minutes out), not C's (~4320 minutes out), which is when the one token it did hand out actually stops resolving (`Snapshot::block_tokens_valid_at`).
5. Confirm the token outlives the reported deadline: advance the clock past the reported ExpiryTime but short of C's own expiry and GET /snapshots/{C}/blocks/1?blockToken=<SecondBlockToken> — it still answers 200, so the deadline the comparison reported was the expiry of a token nobody was given.
