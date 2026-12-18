// SPDX-License-Identifier: CC0-1.0

//! AWS DevOps Agent's published default-quota catalog.

use super::*;

/// AWS DevOps Agent's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `aidevops` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code aidevops`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode`
/// names which plane, its published name, unit, default and adjustability.
///
/// THE SHAPE OF THIS SERVICE'S ROWS: it names a quota with the hyphenated SLUG of what
/// the quota counts. The sentence it publishes for a row is the row's OWN published text:
/// for the agent-space plane (`L-510AF4A9`) and the evaluation plane (`L-4FF187E6`) that is
/// each row's slug read as prose, while the investigation, memory, memory-store and
/// on-demand invocation planes carry the sentences the recorded default-quota listing of
/// this code states for them — which is why the slug reading is not generated for every
/// row. The two organization planes (`L-0178C38B`, `L-10E2D25F`) and the
/// code-change-risk-analysis plane (`L-4C5B12AA`) carry that same slug reading as the
/// wording of their CLASS, which for them is this catalog's choice rather than a sourced
/// text.
///
/// Every row is published under the `L-` code AWS mints for it, in code order; the
/// INVESTIGATION plane an agent space may run at once (`L-1553F789`) is published under
/// its code at the default, unit, adjustability and sentence that evidence states for it.
pub(in crate::state) fn aidevops_quotas() -> Vec<QuotaRow> {
    vec![
        // The ORGANIZATION planes of an agent space, published under the codes the recorded
        // listing states the plane, the unit and the default of. Their own published
        // sentences are not among that listing's data, so each carries its plane's slug read
        // as prose, the form this service's SOURCED rows are published in — a choice of this
        // catalog rather than a published fact, replaced the moment each row's own sentence
        // can be sourced.
        quota("aws-orgs-associations-per-agent-space", 20.0)
            .code("L-0178C38B")
            .unit("Count")
            .describe("AWS Organizations associations per agent space"),
        quota("aws-orgs-secondary-accounts-per-agent-space", 3000.0)
            .code("L-10E2D25F")
            .unit("Count")
            .describe("AWS Organizations secondary accounts per agent space"),
        // The investigations one agent space may run at once, published under its own
        // code with the unit, default and adjustability the recorded listing states, and
        // with the sentence that listing states for this code — which reads the plane's
        // slug as prose and then states how far an increase is granted, so it is the
        // row's own text rather than the slug reading other rows of this service carry.
        quota("concurrent-investigations-per-agent-space", 3.0)
            .code("L-1553F789")
            .unit("Count")
            .describe(
                "Concurrent investigations per agent space. Quota increase requests for \
                 values up to 10 are approved automatically, while requests above 20 are \
                 typically not granted. Please provide a business justification and use case \
                 pattern when requesting higher limits.",
            ),
        quota("concurrent-on-demand-invocations-per-agent-space", 10.0)
            .code("L-3D8A06B8")
            .unit("Count")
            .describe("Concurrent on-demand agent invocations per agent space"),
        // The code-change risk analyses one agent space may run at once, published under the
        // code the recorded listing states the plane, the unit and the default of, with the
        // same slug reading as the sentence — this catalog's choice rather than a published
        // fact.
        quota("concurrent-code-change-risk-analyses-per-agent-space", 10.0)
            .code("L-4C5B12AA")
            .unit("Count")
            .describe("Concurrent code change risk analyses per agent space"),
        quota("concurrent-evaluations-per-agent-space", 1.0)
            .code("L-4FF187E6")
            .unit("Count")
            .fixed()
            .describe("Concurrent evaluations per agent space"),
        // The agent-space plane of the account, the one row of this service published
        // under the countable `None` rather than under `Count`.
        quota("agent-spaces-per-account-per-region", 100.0)
            .code("L-510AF4A9")
            .describe("Agent spaces per account per Region"),
        // The memory planes, which AWS publishes as NOT adjustable — against the
        // on-demand-invocation plane above, whose increase it takes — each with the
        // sentence the recorded listing states for its own code.
        quota("memory-stores-per-agent-space", 50.0)
            .code("L-D774F842")
            .unit("Count")
            .fixed()
            .describe(
                "The maximum number of memory stores that can exist in a single agent \
                 space.",
            ),
        quota("memories-per-memory-store", 200.0)
            .code("L-F1DF5F94")
            .unit("Count")
            .fixed()
            .describe(
                "The maximum number of individual memory files within a single memory \
                 store.",
            ),
    ]
}
