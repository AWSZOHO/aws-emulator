// SPDX-License-Identifier: CC0-1.0

//! Packages: the stored record and the detail shape a response carries.

use super::*;
use crate::ops::types::PackageDetail;

/// A package as stored: "A reusable bundle of capabilities that can be delegated
/// together. A package cannot be changed after creation."
#[derive(Debug, Clone)]
pub struct Package {
    pub arn: String,
    pub owner_type: String,
    pub name: String,
    pub description: Option<String>,
    pub capability_arns: Vec<String>,
    pub tags: BTreeMap<String, String>,
    pub created_at_millis: i64,
    pub updated_at_millis: i64,
}

impl Package {
    /// The stored package in the modelled `PackageDetail` shape.
    pub fn detail(&self) -> PackageDetail {
        PackageDetail {
            package_arn: self.arn.clone(),
            owner_type: self.owner_type.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            capability_arns: self.capability_arns.clone(),
            created_at: to_date_time(self.created_at_millis),
            updated_at: to_date_time(self.updated_at_millis),
            tags: tag_map(&self.tags),
        }
    }
}
