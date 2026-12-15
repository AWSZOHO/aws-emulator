Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 871198f180af7bc12808ad88a1ef6d7718e180a2

# The page-boundary walk (settle, filter, mint the cursor at the first record that does not fit) is spelled once per listing handler

_Filed: 2026-12-15T15:44:22Z_
_Operation: ListClusterSnapshots | Class: maintainability_

> _Note: this issue was identified against the code base at commit `871198f180af7bc12808ad88a1ef6d7718e180a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate has already centralised the INPUT half of its pagination rule — `state::page_start_bound` is the one reader of a `nextToken`, and its doc says so: "Every list operation reads its cursor the same way, so the rule lives here once" (src/state.rs:838-839). The OUTPUT half is not centralised: the walk that produces a page — take `range_mut` from the start bound, call `settle_reported()` on every record visited, apply the operation's filters, mint a cursor at the first record the page has no room for and stop, otherwise push the projection — is written out by hand three times, once in each of `ListClusters`, `ListClusterSnapshots` and `ListPendingMaintenanceActions`.

The three copies encode the same four decisions: (1) every record the walk looks at is settled BEFORE the entry is decided; (2) a record a filter excludes is skipped and the walk carries on; (3) the page-full test happens only after the filters, so the cursor names a record this request would really have reported; (4) the cursor is `encode_page_token(<this listing's tag>, <the key of that record>)` and the loop then breaks. Each copy states those decisions in its own comments and its own code, so a change to any of them has to be made three times or the listings disagree — which is precisely the class of divergence the comments in all three copies are there to prevent (list_cluster_snapshots.rs:209-214 explicitly appeals to "the order the sibling listings of this service walk in too" rather than to a shared implementation).

A fix is local: one shared walk in `state` (parameterised by the collection, the tag, the page size, a predicate and a projection) that the three handlers call, exactly as they already call `page_start_bound` and `encode_page_token`. Every response byte and every existing test stays unchanged — the three handlers already produce identical page shapes, so a single implementation reproduces them.

## Evidence

Copy 1 — services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/list_clusters.rs:178-197:
```
        for (cluster_arn, record) in guard
            .clusters
            .range_mut((first, std::ops::Bound::Unbounded))
        {
            record.settle_reported();
            if clusters.len() == page_size {
                next_token = Some(state::encode_page_token(
                    state::CLUSTERS_PAGE_TOKEN_TAG,
                    cluster_arn,
                ));
                break;
            }
            clusters.push(record.as_cluster_in_list());
        }
```

Copy 2 — src/ops/list_cluster_snapshots.rs:198-239 (same walk, with the two filters in front of the page-full test):
```
        for (snapshot_arn, record) in guard
            .snapshots
            .range_mut((first, std::ops::Bound::Unbounded))
        {
            record.settle_reported();
            if input
                .cluster_arn
                .as_deref()
                .is_some_and(|wanted| wanted != record.cluster_arn)
            {
                continue;
            }
            if wanted_type
                .as_deref()
                .is_some_and(|wanted| wanted != record.snapshot_type)
            {
                continue;
            }
            if snapshots.len() == page_size {
                next_token = Some(state::encode_page_token(
                    state::CLUSTER_SNAPSHOTS_PAGE_TOKEN_TAG,
                    snapshot_arn,
                ));
                break;
            }
            snapshots.push(record.as_snapshot_in_list());
        }
```

Copy 3 — src/ops/list_pending_maintenance_actions.rs:177-199:
```
        for (cluster_arn, record) in guard
            .clusters
            .range_mut((first, std::ops::Bound::Unbounded))
        {
            record.settle_reported();
            if record.pending_maintenance_actions.is_empty() {
                continue;
            }
            if resource_pending_maintenance_actions.len() == page_size {
                next_token = Some(state::encode_page_token(
                    state::PENDING_MAINTENANCE_ACTIONS_PAGE_TOKEN_TAG,
                    cluster_arn,
                ));
                break;
            }
            resource_pending_maintenance_actions
                .push(record.as_resource_pending_maintenance_action());
        }
```

The crate states for the INPUT half of the same rule that it belongs in one place, src/state.rs:838-844:
```
/// Every list operation reads its cursor the same way, so the rule lives here once: a
/// `nextToken` THIS listing issued ([`encode_page_token`] under the same `tag`) names
/// the key the page starts at, INCLUSIVE, and any other token ... is a refused request
```
and each handler's own comment appeals to the siblings rather than to shared code, src/ops/list_cluster_snapshots.rs:209-214:
```
            // The filters decide whether this record is data this request is answered
            // with AT ALL, so they are applied first and the walk carries on past a
            // record they exclude. Only then can the page be asked whether it is full:
            // a cursor names a record this request would really report, so a response
            // carries one only while matching data is left — the output member's own
            // rule, and the order the sibling listings of this service walk in too.
```

Test coverage that pins the behaviour a consolidation must not change (all three listings are driven through the router in each): tests/all/pagination_cursor_rule.rs (the three listings are table rows at :42-43, :253-254, :319-320), tests/all/pagination_cursor_is_per_listing.rs:198-199, tests/all/filtered_listing_cursor_means_more_data.rs:14-17, tests/all/paged_reads_settle_every_record_visited.rs, tests/all/listing_walks_settle_every_record_they_visit.rs, tests/all/snapshot_listing_is_repeatable.rs.

## Steps to Reproduce

1. Open src/ops/list_clusters.rs and read the `for (cluster_arn, record) in guard.clusters.range_mut(...)` loop at lines 178-197.
2. Open src/ops/list_cluster_snapshots.rs lines 198-239 and src/ops/list_pending_maintenance_actions.rs lines 177-199 and compare: the same settle -> filter -> page-full -> mint-cursor-and-break -> push sequence, differing only in the collection walked, the cursor tag, the filters and the projection.
3. Note that the input half of the same rule is already shared (`state::page_start_bound`, src/state.rs:845) while the output half is not, so a change to the page-boundary rule must be applied in three handlers.
4. Confirm the fix is behaviour-preserving: `cargo test -p service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda` (pagination_cursor_rule, pagination_cursor_is_per_listing, filtered_listing_cursor_means_more_data, paged_reads_settle_every_record_visited, listing_walks_settle_every_record_they_visit, snapshot_listing_is_repeatable) must pass unchanged after the three loops are replaced by one shared walk.
