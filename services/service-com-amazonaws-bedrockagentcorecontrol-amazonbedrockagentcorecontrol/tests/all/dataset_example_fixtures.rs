// SPDX-License-Identifier: CC0-1.0

//! The example FIXTURES the dataset-example suites submit, shared by the suites that
//! write a working copy more than once.
//!
//! Why they are shared rather than written per suite: the DRAFT working copy is keyed by
//! `ExampleId`, so an example entering under an identity the copy already holds REPLACES
//! that example instead of joining it. A suite about a batch that GROWS the working copy
//! therefore has to submit identities nothing in it holds, which is a property of the
//! FIXTURE rather than of any one suite — one generator keeps every such batch distinct
//! and keeps the reason for it in one place.
//!
//! This module holds no test of its own: the rule it serves is asserted by the suites
//! that use it (`dataset_example_additions.rs`, `dataset_example_deletions.rs`) and by
//! `dataset_example_identity.rs` / `dataset_example_updates.rs`, which submit the
//! identities they name on purpose.

use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{json, Value};

/// One example carrying the fields both AgentCore evaluation schemas and the third-party
/// schema require (`crate::state::required_example_fields`), so the same batch satisfies
/// every `DatasetSchemaType`.
pub fn example(index: usize) -> Value {
    json!({
        "scenario_id": format!("scenario-{index}"),
        "turns": [{"role": "user", "content": format!("turn {index}")}],
        "input": format!("turn {index}"),
        "expected": {"score": index},
    })
}

/// `count` examples carrying scenarios NO earlier call carried, so a batch built here
/// names identities no working copy of this test binary already holds.
pub fn fresh_examples(count: usize) -> Vec<Value> {
    let base = NEXT_SCENARIO.fetch_add(count, Ordering::Relaxed);
    (base..base.saturating_add(count)).map(example).collect()
}

/// A `source` carrying `count` inline examples, each satisfying every schema type. An
/// example is a JSON object, which is what `DatasetExampleList`'s `document` member admits
/// (`smithy_query shape=DatasetExampleList`).
pub fn inline_source(count: usize) -> Value {
    json!({"inlineExamples": {"examples": fresh_examples(count)}})
}

/// Where the next [`fresh_examples`] batch's scenarios start.
static NEXT_SCENARIO: AtomicUsize = AtomicUsize::new(0);
