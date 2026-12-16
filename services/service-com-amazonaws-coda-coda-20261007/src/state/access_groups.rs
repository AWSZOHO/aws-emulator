// SPDX-License-Identifier: CC0-1.0

//! Access groups: the stored record and the detail shape a response carries.

use super::*;
use crate::ops::types::AccessGroupDetail;

/// An access group as stored.
///
/// Its resource policy "controls which principals can call the IssueGrantContext
/// operation of IAM CODA Access for the capability grants associated with it" — that
/// policy is read and written by `GetAccessGroupPolicy` / `PutAccessGroupPolicy`, which
/// this slice does not serve, so no member for it is stored yet.
#[derive(Debug, Clone)]
pub struct AccessGroup {
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    pub tags: BTreeMap<String, String>,
    pub created_at_millis: i64,
    pub updated_at_millis: i64,
}

impl AccessGroup {
    /// The stored access group in the modelled `AccessGroupDetail` shape.
    pub fn detail(&self) -> AccessGroupDetail {
        AccessGroupDetail {
            access_group_arn: self.arn.clone(),
            name: self.name.clone(),
            created_at: to_date_time(self.created_at_millis),
            updated_at: to_date_time(self.updated_at_millis),
            description: self.description.clone(),
            tags: tag_map(&self.tags),
        }
    }
}
