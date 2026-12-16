// SPDX-License-Identifier: CC0-1.0

//! Amazon Elastic Inference's published default-quota catalog.

use super::*;

/// Amazon Elastic Inference's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `elastic-inference` service code
/// (what `aws service-quotas list-aws-default-service-quotas --service-code
/// elastic-inference` reports), and the recorded default-quota listing of that code for the
/// `QuotaCode` the quota is published under, its name, its limit, its adjustability and the
/// sentence published with it.
///
/// That listing carries ONE row for this code: the ACCELERATOR plane of the account in a
/// Region, a count published as adjustable with `Unit` `None`, which is the whole of this
/// service's published catalog.
pub(in crate::state) fn elastic_inference_quotas() -> Vec<QuotaRow> {
    vec![quota("Number of Elastic Inference accelerators", 5.0)
        .code("L-495D9A1B")
        .describe(
            "The maximum number of Elastic Inference accelerators that you can request in \
             this Region.",
        )]
}
