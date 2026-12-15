// SPDX-License-Identifier: CC0-1.0

//! The FORM an access entry's IAM principal must arrive in, and the sentence Amazon
//! EKS refuses a value outside it with.
//!
//! `CreateAccessEntryRequest$principalArn` is "The ARN of the IAM principal for the
//! `AccessEntry`", and what an IAM principal ARN looks like is decided by the REQUEST
//! alone ([`parse_iam_principal_arn`] reads it). A value that is not one names no
//! principal in any account, so no cluster could make the request answerable: the
//! refusal is the parameter's own `InvalidParameterException` (400), answered before
//! the cluster the path names is resolved (`crate::service::precedence`), and the
//! handler judges the same value with the same reading once the cluster is there.

use super::*;

use crate::ops::types::InvalidParameterException;

/// The sentence a `principalArn` that is not an IAM principal ARN is refused with.
///
/// FIXED TEXT in its entirety: it names the parameter whose format is wrong and
/// nothing else. It echoes neither the value the caller sent — the caller has it —
/// nor any resource, because nothing was resolved: the request named no principal, so
/// there is no access entry and no cluster for the payload to report.
pub const INVALID_PRINCIPAL_ARN_FORMAT_MESSAGE: &str =
    "The principalArn parameter format is not valid";

/// The refusal `principal_arn` earns when it is not the ARN of an IAM principal, or
/// `None` for one an access entry can be filed under.
///
/// The ONE place that refusal is built, so the pre-dispatch layer that answers it
/// ahead of the cluster and the handler that judges the same member cannot word it
/// differently or disagree about which values are refused.
pub fn principal_arn_format_refusal(principal_arn: &str) -> Option<InvalidParameterException> {
    if parse_iam_principal_arn(principal_arn).is_some() {
        return None;
    }
    Some(InvalidParameterException {
        message: Some(INVALID_PRINCIPAL_ARN_FORMAT_MESSAGE.to_string()),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal is earned by exactly the values [`parse_iam_principal_arn`]
    /// reads no IAM principal out of, and it is the one fixed sentence naming no
    /// resource — whatever the value was.
    ///
    /// Rows differ along HOW a value misses the form: a bare name, an ARN of another
    /// vendor, an IAM ARN of another resource type, an account that is not a
    /// 12-digit id, a principal with no name, the empty string, and a value the
    /// caller chose the length of.
    #[test]
    fn a_value_that_is_not_an_iam_principal_arn_earns_the_fixed_sentence() {
        let long = format!("arn:aws:iam::{}:role/{}", "1".repeat(40), "x".repeat(4_000));
        let malformed = [
            "not-an-arn",
            "arn:aws:eks:us-west-2:000000000000:cluster/probe",
            "arn:aws:iam::000000000000:policy/AdministratorAccess",
            "arn:aws:iam::0:role/probe",
            "arn:aws:iam::000000000000:role/",
            "",
            long.as_str(),
        ];
        for value in malformed {
            let refusal = principal_arn_format_refusal(value)
                .unwrap_or_else(|| panic!("case {value:?}: a malformed principal must be refused"));
            assert_eq!(
                refusal.message.as_deref(),
                Some(INVALID_PRINCIPAL_ARN_FORMAT_MESSAGE),
                "case {value:?}: expected the fixed sentence, got {:?}",
                refusal.message
            );
            assert_eq!(
                refusal.cluster_name, None,
                "case {value:?}: the refusal names no cluster, got {:?}",
                refusal.cluster_name
            );
        }

        // And the control: every form an access entry IS filed under is not refused.
        for value in [
            "arn:aws:iam::000000000000:role/probe",
            "arn:aws:iam::000000000000:user/probe",
            "arn:aws:iam::000000000000:role/path/to/probe",
            "arn:aws-us-gov:iam::000000000000:role/probe",
        ] {
            assert!(
                principal_arn_format_refusal(value).is_none(),
                "case {value:?}: an IAM principal ARN is not refused here"
            );
        }
    }
}
