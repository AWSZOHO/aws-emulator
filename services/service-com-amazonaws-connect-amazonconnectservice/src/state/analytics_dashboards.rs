// SPDX-License-Identifier: CC0-1.0

//! The analytics dashboards of an instance: the record `CreateAnalyticsDashboard` writes, the
//! two halves a dashboard's update may change, the widgets it links and the projections a
//! read, a listing and a search of them report.
//!
//! One concern, so one file. The store hangs off the instance the dashboards belong to, the
//! same way every other resource inside an instance is kept, so an instance's delete drops its
//! dashboards with it.
//!
//! A dashboard carries WIDGETS, and a widget on a dashboard is either a link to a saved
//! analytics widget or an inline one: "To link a saved widget, set `Id` … To define an inline
//! widget, leave out `Id`"
//! (`smithy_query(query="shape",shape="AnalyticsDashboardWidget")`). A link therefore names a
//! widget of the same instance, and [`InstanceRecord::unlinkable_analytics_widget`] is the one
//! reading of that: a dashboard cannot be stored linking a widget the instance does not hold,
//! and a widget a dashboard links cannot be deleted while the link stands
//! ([`InstanceRecord::analytics_dashboards_linking_widget`]).
//!
//! The record is split the way the API is, for the reason
//! [`super::analytics_widgets`] states for a widget: the CONTENT a dashboard renders (its data
//! segments, its filters, its filter options, its widgets and the template they came from) is
//! what `UpdateAnalyticsDashboardContent` changes, and the METADATA it is found by (its name,
//! description, status and owner) is what `UpdateAnalyticsDashboardMetadata` changes.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{
    AnalyticsDashboardDefinition, AnalyticsDashboardSearchCriteria, AnalyticsDashboardSummary,
    AnalyticsDashboardWidget, AnalyticsDataSegment, AnalyticsFilterOption,
    AnalyticsFilterSearchCriteria, ControlPlaneTagFilter, DateTimeCondition, StringCondition,
};

use super::{
    criteria_admits_dated, tag_filter_admits, tags_out, to_date_time, InstanceRecord,
    SearchCriteria, SearchableDates, SearchableFields,
};

/// How many analytics dashboards one instance holds before `CreateAnalyticsDashboard` refuses
/// with the modelled `LimitExceededException`. The emulator's own bound on the store, for the
/// reason [`super::INSTANCE_QUOTA`] gives; released by `DeleteAnalyticsDashboard` (and by
/// deleting the instance).
pub const ANALYTICS_DASHBOARDS_PER_INSTANCE_QUOTA: usize = 500;

/// The segment an analytics dashboard's ARN adds to its instance's own, named for the resource
/// the API publishes it as, the form every other resource of an instance takes here
/// (`arn:…:instance/<InstanceId>/analytics-dashboard/<DashboardId>`).
pub const ANALYTICS_DASHBOARD_SEGMENT: &str = "analytics-dashboard";

/// The page size `ListAnalyticsDashboards` and `SearchAnalyticsDashboards` report when the
/// caller sends no `MaxResults`, for the reason
/// [`super::ANALYTICS_WIDGETS_DEFAULT_PAGE_SIZE`] gives for the widget plane: the modelled
/// maximum of the shape those members target (`MaxResult100`, range 1..100).
pub const ANALYTICS_DASHBOARDS_DEFAULT_PAGE_SIZE: usize = 100;

/// The `FieldName` values an analytics-dashboard search condition is compared against, from
/// the model's own note on the criteria's leaf
/// (`smithy_query(query="doc",shape="AnalyticsDashboardSearchCriteria",member="StringCondition")`
/// -> "The currently supported values for FieldName are name, description, status, type,
/// createdUser, lastModifiedUser, and ownerId."), paired here with the record member each one
/// reads ([`AnalyticsDashboardRecord::searchable_fields`]).
pub const ANALYTICS_DASHBOARD_SEARCH_FIELDS: [&str; 7] = [
    "name",
    "description",
    "status",
    "type",
    "createdUser",
    "lastModifiedUser",
    "ownerId",
];

/// The datetime properties an analytics-dashboard search condition is compared against: the
/// two timestamp members the dashboard's own definition declares
/// (`smithy_query(query="shape",shape="AnalyticsDashboardDefinition")` -> `CreatedTime`,
/// `LastModifiedTime`), for the reason
/// [`super::ANALYTICS_WIDGET_SEARCH_DATE_FIELDS`] gives for the widget plane.
pub const ANALYTICS_DASHBOARD_SEARCH_DATE_FIELDS: [&str; 2] = ["createdTime", "lastModifiedTime"];

/// One stored analytics dashboard, inside its instance.
#[derive(Debug, Clone)]
pub struct AnalyticsDashboardRecord {
    /// `DashboardId`: this dashboard's identifier, and this record's key in the instance.
    pub id: String,
    /// `DashboardArn`: the instance's own ARN plus the dashboard segment and this identifier.
    pub arn: String,
    /// `Name`: unique within the instance, which is what makes a same-name create a conflict.
    pub name: String,
    pub description: Option<String>,
    /// `Status`: one of the modelled `AnalyticsDashboardStatus` values, as created or as the
    /// metadata update last set it.
    pub status: String,
    /// `OwnerId`: the identifier of the dashboard's owner, where it names one.
    pub owner_id: Option<String>,
    /// `Type`: [`super::ANALYTICS_TYPE_CUSTOMER_MANAGED`] for a dashboard a caller minted.
    pub dashboard_type: String,
    /// The managed dashboard template this dashboard was created from, where it names one.
    pub template_type: Option<String>,
    /// That template's version, where the dashboard names one.
    pub template_version: Option<i32>,
    /// The data segments, as the create or the content update last set them.
    pub data_segments: Vec<AnalyticsDataSegment>,
    /// The filters that users viewing the dashboard can change, as last set.
    pub filter_options: Option<Vec<AnalyticsFilterOption>>,
    /// The filters applied to all widgets on the dashboard, as last set.
    pub filters: Option<AnalyticsFilterSearchCriteria>,
    /// The widgets on the dashboard, as last set: a link to a saved widget, or an inline one
    /// (see this module's header).
    pub widgets: Vec<AnalyticsDashboardWidget>,
    pub tags: BTreeMap<String, String>,
    /// The `ClientToken` the create carried, which is what makes a repeat of that create
    /// report the dashboard it already minted instead of minting a second one.
    pub client_token: Option<String>,
    pub created_time: SystemTime,
    pub last_modified_time: SystemTime,
    pub last_modified_region: String,
}

impl AnalyticsDashboardRecord {
    /// The modelled `AnalyticsDashboardDefinition` shape `DescribeAnalyticsDashboard` and
    /// `SearchAnalyticsDashboards` report.
    ///
    /// `CreatedUser` and `LastModifiedUser` are reported by neither, for the reason
    /// [`super::AnalyticsWidgetRecord::to_definition`] gives.
    #[must_use]
    pub fn to_definition(&self) -> AnalyticsDashboardDefinition {
        AnalyticsDashboardDefinition {
            arn: self.arn.clone(),
            id: self.id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            status: self.status.clone(),
            owner_id: self.owner_id.clone(),
            r#type: self.dashboard_type.clone(),
            template_type: self.template_type.clone(),
            template_version: self.template_version,
            data_segments: self.data_segments.clone(),
            filter_options: self.filter_options.clone(),
            filters: self.filters.clone(),
            widgets: self.widgets.clone(),
            created_time: Some(to_date_time(self.created_time)),
            created_user: None,
            last_modified_region: Some(self.last_modified_region.clone()),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_user: None,
            tags: tags_out(&self.tags),
        }
    }

    /// The modelled `AnalyticsDashboardSummary` shape `ListAnalyticsDashboards` reports: the
    /// identifying members of the record, its status and its type.
    #[must_use]
    pub fn to_summary(&self) -> AnalyticsDashboardSummary {
        AnalyticsDashboardSummary {
            arn: self.arn.clone(),
            id: self.id.clone(),
            name: self.name.clone(),
            status: self.status.clone(),
            r#type: self.dashboard_type.clone(),
            last_modified_region: Some(self.last_modified_region.clone()),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
        }
    }

    /// The fields a search condition names this dashboard by
    /// ([`ANALYTICS_DASHBOARD_SEARCH_FIELDS`]), each paired with the value this record holds
    /// for it. The two identity fields hold nothing, for the reason [`Self::to_definition`]
    /// gives.
    #[must_use]
    pub fn searchable_fields(&self) -> [(&str, Option<&str>); 7] {
        [
            (
                ANALYTICS_DASHBOARD_SEARCH_FIELDS[0],
                Some(self.name.as_str()),
            ),
            (
                ANALYTICS_DASHBOARD_SEARCH_FIELDS[1],
                self.description.as_deref(),
            ),
            (
                ANALYTICS_DASHBOARD_SEARCH_FIELDS[2],
                Some(self.status.as_str()),
            ),
            (
                ANALYTICS_DASHBOARD_SEARCH_FIELDS[3],
                Some(self.dashboard_type.as_str()),
            ),
            (ANALYTICS_DASHBOARD_SEARCH_FIELDS[4], None),
            (ANALYTICS_DASHBOARD_SEARCH_FIELDS[5], None),
            (
                ANALYTICS_DASHBOARD_SEARCH_FIELDS[6],
                self.owner_id.as_deref(),
            ),
        ]
    }

    /// The datetime properties a search condition names this dashboard by
    /// ([`ANALYTICS_DASHBOARD_SEARCH_DATE_FIELDS`]), each paired with the instant this record
    /// holds for it.
    #[must_use]
    pub fn searchable_dates(&self) -> [(&str, Option<SystemTime>); 2] {
        [
            (
                ANALYTICS_DASHBOARD_SEARCH_DATE_FIELDS[0],
                Some(self.created_time),
            ),
            (
                ANALYTICS_DASHBOARD_SEARCH_DATE_FIELDS[1],
                Some(self.last_modified_time),
            ),
        ]
    }

    /// The identifiers of the saved widgets this dashboard LINKS, in the order its widget list
    /// carries them: the `Id` of each widget on it that names one, an inline widget naming
    /// none (see this module's header).
    pub fn linked_widget_ids(&self) -> impl Iterator<Item = &str> {
        self.widgets
            .iter()
            .filter_map(|widget| widget.id.as_deref())
    }
}

/// The criteria `SearchAnalyticsDashboards` narrows by, read as [`super::resource_search`]
/// reads every control-plane search criteria of this service, with the datetime leaf this one
/// models beside the string leaf.
impl SearchCriteria for AnalyticsDashboardSearchCriteria {
    fn and_conditions(&self) -> &[Self] {
        self.and_conditions.as_deref().unwrap_or_default()
    }

    fn or_conditions(&self) -> &[Self] {
        self.or_conditions.as_deref().unwrap_or_default()
    }

    fn string_condition(&self) -> Option<&StringCondition> {
        self.string_condition.as_ref()
    }

    fn date_time_condition(&self) -> Option<&DateTimeCondition> {
        self.date_time_condition.as_ref()
    }
}

impl InstanceRecord {
    /// The id of this instance's analytics dashboard called `name`, if it has one. A
    /// dashboard's name is unique within its instance, which is what makes a same-name create
    /// a conflict and a same-name rename a duplicate.
    #[must_use]
    pub fn analytics_dashboard_id_named(&self, name: &str) -> Option<&str> {
        self.analytics_dashboards
            .values()
            .find(|dashboard| dashboard.name == name)
            .map(|dashboard| dashboard.id.as_str())
    }

    /// The ARN an analytics dashboard of this instance carries: the instance's own ARN plus
    /// the dashboard segment and the dashboard's identifier.
    #[must_use]
    pub fn analytics_dashboard_arn(&self, dashboard_id: &str) -> String {
        format!("{}/{ANALYTICS_DASHBOARD_SEGMENT}/{dashboard_id}", self.arn)
    }

    /// The dashboard `CreateAnalyticsDashboard` wrote for `client_token`, or `None` when no
    /// create carried that token.
    #[must_use]
    pub fn analytics_dashboard_created_with_token(
        &self,
        client_token: &str,
    ) -> Option<&AnalyticsDashboardRecord> {
        self.analytics_dashboards
            .values()
            .find(|dashboard| dashboard.client_token.as_deref() == Some(client_token))
    }

    /// The first `Widgets` entry of `widgets` that LINKS a saved widget this instance does not
    /// hold, or `None` when every link names one it holds.
    ///
    /// The one reading of a dashboard's links, applied by the create and by the content update
    /// alike: a dashboard that reported a link to a widget nothing holds would report a widget
    /// that does not exist, so such a request is refused instead of stored. An INLINE widget
    /// names no identifier and is linked to nothing, so it is passed over here.
    #[must_use]
    pub fn unlinkable_analytics_widget<'widgets>(
        &self,
        widgets: &'widgets [AnalyticsDashboardWidget],
    ) -> Option<&'widgets str> {
        widgets
            .iter()
            .filter_map(|widget| widget.id.as_deref())
            .find(|widget_id| !self.analytics_widgets.contains_key(*widget_id))
    }

    /// The identifiers of this instance's dashboards that link the widget `widget_id`, in
    /// ascending dashboard-identifier order.
    ///
    /// What makes a linked widget one in use: a delete of it would leave those dashboards
    /// reporting a widget nothing holds ([`Self::unlinkable_analytics_widget`] is the other
    /// half of the same rule).
    #[must_use]
    pub fn analytics_dashboards_linking_widget(&self, widget_id: &str) -> Vec<&str> {
        self.analytics_dashboards
            .values()
            .filter(|dashboard| {
                dashboard
                    .linked_widget_ids()
                    .any(|linked| linked == widget_id)
            })
            .map(|dashboard| dashboard.id.as_str())
            .collect()
    }

    /// Every analytics dashboard of this instance of `dashboard_type` where the listing names
    /// one, as the summaries a listing reports them, each paired with the identifier a page of
    /// them is cut on.
    ///
    /// A pure read of the store, for the reason
    /// [`Self::listed_analytics_widgets`] gives for the widget plane.
    #[must_use]
    pub fn listed_analytics_dashboards(
        &self,
        dashboard_type: Option<&str>,
    ) -> Vec<(String, AnalyticsDashboardSummary)> {
        self.analytics_dashboards
            .values()
            .filter(|dashboard| {
                dashboard_type.is_none_or(|wanted| dashboard.dashboard_type == wanted)
            })
            .map(|dashboard| (dashboard.id.clone(), dashboard.to_summary()))
            .collect()
    }

    /// Every analytics dashboard of this instance the search `criteria` and `tag_filter`
    /// admit, each paired with the identifier a page of them is cut on and projected as the
    /// modelled shape a search reports.
    #[must_use]
    pub fn searched_analytics_dashboards(
        &self,
        criteria: Option<&AnalyticsDashboardSearchCriteria>,
        tag_filter: Option<&ControlPlaneTagFilter>,
    ) -> Vec<(String, AnalyticsDashboardDefinition)> {
        self.analytics_dashboards
            .values()
            .filter(|record| {
                let fields = record.searchable_fields();
                let fields: SearchableFields<'_> = &fields;
                let dates = record.searchable_dates();
                let dates: SearchableDates<'_> = &dates;
                criteria.is_none_or(|criteria| criteria_admits_dated(criteria, fields, dates))
                    && tag_filter.is_none_or(|filter| tag_filter_admits(filter, &record.tags))
            })
            .map(|record| (record.id.clone(), record.to_definition()))
            .collect()
    }
}
