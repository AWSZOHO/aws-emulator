// SPDX-License-Identifier: CC0-1.0

//! AWS Interconnect's published default-quota catalog.

use super::*;

/// One AWS Interconnect CONNECTION plane: the connections of one class this service allows
/// per provider or per account.
///
/// Every row of this service's published catalog counts connections of one class on one
/// scope, and every member but the plane's own name, the class of connection counted, the
/// scope it is counted on and the limit is the same across the class: the count is published
/// with `Unit` `None`, as adjustable, over no window, and the `Description` is the fixed
/// sentence the class is published with around that row's own class and scope. Those are the
/// quota's PUBLISHED members, so one constructor fills them and two rows of the class cannot
/// drift apart.
///
/// SOURCE: the recorded default-quota listing of `interconnect` for the codes this catalog
/// publishes, the name and limit each code carries, this service's adjustability and `Unit`,
/// and the fixed sentence template above. The class and scope words each row fills that
/// template with are this catalog's reading of the plane the row's own published NAME counts,
/// so the sentence is this catalog's wording of the stated template rather than a citation of
/// the text letter for letter, and it is replaced the moment that text can be sourced.
fn interconnect_connections(
    code: &str,
    plane: &str,
    connection_class: &str,
    scope: &str,
    limit: f64,
) -> QuotaRow {
    quota(plane, limit).code(code).describe(&format!(
        "The maximum number of {connection_class} AWS Interconnect connections allowed per \
         {scope}."
    ))
}

/// AWS Interconnect's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `interconnect` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code interconnect`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode`
/// publishes which plane, the name AWS words it with and its limit.
///
/// Four rows, in the order that listing publishes them: the LAST MILE connections one
/// provider may carry, the REQUESTED connections of the account still outstanding, the
/// MULTICLOUD connections one provider may carry, and the connections the account may have
/// created in total.
pub(in crate::state) fn interconnect_quotas() -> Vec<QuotaRow> {
    vec![
        interconnect_connections(
            "L-14D2B214",
            "Last Mile Connections Per Provider",
            "last mile",
            "provider",
            2.0,
        ),
        interconnect_connections(
            "L-29F85628",
            "Interconnect Outstanding Requested Connections",
            "outstanding requested",
            "account",
            4.0,
        ),
        interconnect_connections(
            "L-7B96960D",
            "Multicloud Connections Per Provider",
            "multicloud",
            "provider",
            2.0,
        ),
        interconnect_connections(
            "L-00139C4D",
            "Interconnect Maximum Created Connections",
            "created",
            "account",
            10.0,
        ),
    ]
}
