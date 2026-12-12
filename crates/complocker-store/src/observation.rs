use std::collections::{BTreeMap, BTreeSet};

use complocker_core::{
    data_dictionary::{self, CodeOrigin},
    date::{PartialDate, Precision},
    id::Id,
    input::{
        FeatureInput, FeeAmount, Input, ObservationFacts, ObservationInput, SiteInput,
        SourceReference, SpaceInput, StructureInput,
    },
    money::{Currency, Money},
    problem::{Problem, ProblemCode},
    units::{Area, AreaUnit, Length, LengthUnit},
    validate,
    vocabulary::{LookupCode, Method},
};
use diesel::prelude::*;
use serde_json::{json, to_value};

use crate::{
    StoreError, Transaction, WriteStatus, Written,
    evidence::{inherit_metadata, replace_children},
    identity::{insert, live, new_row, problem, update, written},
    rows::*,
    schema::*,
};

struct ObservationRows {
    observation: ObservationRow,
    site: Option<SiteStateRow>,
    structures: Vec<StructureStateRow>,
    spaces: Vec<SpaceStateRow>,
    features: Vec<FeatureRow>,
}

fn conflict(source: &SourceReference) -> Problem {
    let mut issue = problem(
        ProblemCode::LocatorConflict,
        "source.locator",
        "This locator already holds a different observation.",
        json!(source.locator),
    );
    issue.hint = Some(
        "This locator already holds a different observation. Give each record its own locator, such as 'p. 3 #2'.".into(),
    );
    issue
}

impl Transaction<'_> {
    pub fn write_observation(
        &mut self,
        observation: &ObservationInput,
        role: &str,
    ) -> Result<Written, StoreError> {
        // Typed checks must see nonfinite values before JSON turns them into null.
        let issues = observation.check();
        if !issues.is_empty() {
            return Err(StoreError::Problems(issues));
        }
        let parsed = validate::parse::<ObservationInput>(&to_value(observation)?, "", self.catalog)
            .map_err(StoreError::Problems)?;
        let input = &parsed.value;
        self.require_in_locker("property", &input.property_id, "property_id")?;
        let source = &input.source;
        self.require_in_locker(
            "source_record",
            &source.source_record_id,
            "source.source_record_id",
        )?;
        let source_name = self.observation_source_name(source)?;
        let id = source.locator.as_ref().map_or_else(Id::new_v7, |locator| {
            Id::derived(&source.source_record_id, "observation", locator, role)
        });
        let existing =
            crate::duplicate::locator_record!(self, observation, ObservationRow, id, source);
        let mut rows = self.map_observation(input, id, &source_name, existing.is_some())?;
        if let Some(parent) = existing {
            let revision = parent.revision;
            if !rows.same_facts(&mut self.observation_rows(parent)?)? {
                return Err(conflict(source).into());
            }
            return Ok(written(id, WriteStatus::SkippedDuplicate, revision));
        }
        insert!(self, observation, rows.observation);
        if let Some(site) = rows.site {
            insert!(self, site_state, site);
        }
        for row in rows.structures {
            insert!(self, structure_state, row);
        }
        for row in rows.spaces {
            insert!(self, space_state, row);
        }
        for row in rows.features {
            insert!(self, feature, row);
        }
        self.touch(&input.property_id);
        let mut result = written(id, WriteStatus::Created, 1);
        result.notes = parsed.notes;
        Ok(result)
    }

    pub(crate) fn observation_source_name(
        &mut self,
        source: &SourceReference,
    ) -> Result<String, StoreError> {
        let source_id = live!(self, source_record)
            .filter(source_record::id.eq(source.source_record_id.to_string()))
            .select(source_record::source_id)
            .first::<String>(self.connection)?;
        let source_name = live!(self, source)
            .filter(source::id.eq(&source_id))
            .select(source::name)
            .first::<String>(self.connection)
            .optional()?
            .ok_or_else(|| {
                problem(
                    ProblemCode::NotFound,
                    "source.source_record_id",
                    "Source is not in this locker.",
                    json!(source.source_record_id),
                )
            })?;
        Ok(source_name)
    }

    // Evidence replays must also compare linked observations without creating
    // identities, or treating later identity lifecycle changes as new facts.
    pub(crate) fn matches_observation(
        &mut self,
        id: &Id,
        input: &ObservationInput,
    ) -> Result<bool, StoreError> {
        let stored = live!(self, observation)
            .filter(observation::id.eq(id.to_string()))
            .select(ObservationRow::as_select())
            .first(self.connection)?;
        let name = self.observation_source_name(&input.source)?;
        let mut incoming = match self.map_observation(input, *id, &name, true) {
            Err(StoreError::Problems(issues))
                if issues
                    .iter()
                    .any(|issue| issue.code == ProblemCode::LocatorConflict) =>
            {
                return Ok(false);
            }
            result => result?,
        };
        incoming.same_facts(&mut self.observation_rows(stored)?)
    }

    fn map_observation(
        &mut self,
        input: &ObservationInput,
        id: Id,
        source_name: &str,
        replay: bool,
    ) -> Result<ObservationRows, StoreError> {
        let facts = &input.facts;
        let property = &input.property_id;
        let child = |table: &str, role: &str| {
            input
                .source
                .locator
                .as_ref()
                .map_or_else(Id::new_v7, |locator| Id::derived(&id, table, locator, role))
        };
        let mut rows = ObservationRows {
            observation: self.observation_row(id, input)?,
            site: None,
            structures: vec![],
            spaces: vec![],
            features: vec![],
        };
        let mut features = |transaction: &Transaction<'_>,
                            kind: &str,
                            subject: Option<Id>,
                            role: &str,
                            items: &[FeatureInput]|
         -> Result<(), StoreError> {
            for (index, item) in items.iter().enumerate() {
                let feature_id = child("feature", &format!("{role}:feature:{index}"));
                let code_system =
                    match data_dictionary::normalize_code(&item.category, &item.code).origin {
                        CodeOrigin::Standard => "reso_data_dictionary".into(),
                        CodeOrigin::Extension => "complocker".into(),
                        CodeOrigin::Local | CodeOrigin::Ambiguous
                            if item.code == "none"
                                || data_dictionary::lookup_values(&item.category).is_empty() =>
                        {
                            "complocker".into()
                        }
                        _ => format!("local:{source_name}"),
                    };
                rows.features.push(new_row!(
                    transaction,
                    feature_id,
                    FeatureRow {
                        observation_id: id.to_string(),
                        subject_kind: kind.into(),
                        subject_id: subject.map(|value| value.to_string()),
                        category: item.category.clone(),
                        code: item.code.clone(),
                        code_system: Some(code_system),
                        count: item.count,
                        quantity: item.quantity,
                        unit: item.unit.clone(),
                        year: item.year,
                        detail: item.detail.clone(),
                        sort_order: i32::try_from(index)
                            .map_err(|_| StoreError::Database("Too many features".into()))?
                    }
                ));
            }
            Ok(())
        };
        features(self, "property", None, "property", &facts.features)?;
        if let Some(site) = &facts.site {
            rows.site = Some(self.site_state_row(child("site_state", "site"), id, site)?);
            features(self, "site", None, "site", &site.features)?;
        }
        let mut buildings = BTreeMap::new();
        for (index, building) in facts.structures.iter().enumerate() {
            if buildings.contains_key(&building.ordinal) {
                return Err(problem(
                    ProblemCode::InvalidValue,
                    &format!("structures[{index}].ordinal"),
                    "Each structure needs a unique ordinal.",
                    json!(building.ordinal),
                )
                .into());
            }
            // Replays must never create identities or modify lifecycle dates.
            let structure_id = if replay {
                let existing = self
                    .find_structure(property, building)?
                    .ok_or_else(|| conflict(&input.source))?;
                Id::parse(&existing.id)?
            } else {
                self.ensure_structure(property, building)?
            };
            buildings.insert(building.ordinal, structure_id);
            let role = format!("structure:{}", building.ordinal);
            rows.structures.push(self.structure_state_row(
                child("structure_state", &role),
                id,
                structure_id,
                building,
            )?);
            features(
                self,
                "structure",
                Some(structure_id),
                &role,
                &building.features,
            )?;
        }
        let mut identifiers = BTreeSet::new();
        for (index, unit) in facts.spaces.iter().enumerate() {
            if !identifiers.insert(&unit.identifier) {
                return Err(problem(
                    ProblemCode::InvalidValue,
                    &format!("spaces[{index}].identifier"),
                    "Each space needs a unique identifier.",
                    json!(unit.identifier),
                )
                .into());
            }
            let building = match unit.structure_ordinal {
                None => None,
                Some(ordinal) => Some(*buildings.get(&ordinal).ok_or_else(|| {
                    problem(
                        ProblemCode::InvalidValue,
                        &format!("spaces[{index}].structure_ordinal"),
                        "No structure in this observation has that ordinal.",
                        json!(ordinal),
                    )
                })?),
            };
            let space_id = if replay {
                let existing = self
                    .find_space(property, &unit.identifier)?
                    .filter(|space| space.matches_structure(building.as_ref()))
                    .ok_or_else(|| conflict(&input.source))?;
                Id::parse(&existing.id)?
            } else {
                self.ensure_space(
                    property,
                    building.as_ref(),
                    &unit.identifier,
                    &unit.kind,
                    unit.valid_from_date.as_ref(),
                    unit.valid_to_date.as_ref(),
                )
                .map_err(|mut error| {
                    if let StoreError::Problems(issues) = &mut error {
                        for issue in issues
                            .iter_mut()
                            .filter(|issue| issue.path == "structure_id")
                        {
                            issue.path = format!("spaces[{index}].structure_ordinal");
                            issue.received = Some(json!(unit.structure_ordinal));
                        }
                    }
                    error
                })?
            };
            let role = format!("space:{}", unit.identifier);
            rows.spaces.push(self.space_state_row(
                child("space_state", &role),
                id,
                space_id,
                unit,
            )?);
            features(self, "space", Some(space_id), &role, &unit.features)?;
        }
        Ok(rows)
    }

    fn observation_rows(&mut self, parent: ObservationRow) -> Result<ObservationRows, StoreError> {
        macro_rules! children {
            ($table:ident,$model:ident) => {
                live!(self, $table)
                    .filter($table::observation_id.eq(&parent.id))
                    .select($model::as_select())
            };
        }
        // State rows are inserted in input order, with no separate sort column.
        let order = diesel::dsl::sql::<diesel::sql_types::BigInt>("rowid");
        Ok(ObservationRows {
            site: children!(site_state, SiteStateRow)
                .first(self.connection)
                .optional()?,
            structures: children!(structure_state, StructureStateRow)
                .order(order.clone())
                .load(self.connection)?,
            spaces: children!(space_state, SpaceStateRow)
                .order(order)
                .load(self.connection)?,
            features: children!(feature, FeatureRow)
                .order(feature::sort_order)
                .load(self.connection)?,
            observation: parent,
        })
    }

    fn observation_row(
        &self,
        id: Id,
        input: &ObservationInput,
    ) -> Result<ObservationRow, StoreError> {
        let facts = &input.facts;
        let date = facts.as_of_date.expect("checked observation date");
        Ok(new_row!(
            self,
            id,
            ObservationRow {
                property_id: input.property_id.to_string(),
                source_record_id: input.source.source_record_id.to_string(),
                source_locator: input.source.locator.clone(),
                review_status: "unverified".into(),
                as_of_date: date.start.to_string(),
                as_of_precision: date.precision.to_string(),
                method: facts.method.to_string(),
                association_fee: facts.association_fee.as_ref().map(|fee| fee.amount.0),
                association_fee_frequency: facts
                    .association_fee
                    .as_ref()
                    .map(|fee| fee.frequency.0.clone()),
                currency: facts
                    .currency
                    .as_ref()
                    .map(|currency| currency.as_str().into()),
                use_system: facts.use_system.clone(),
                use_class: facts.use_class.as_ref().map(|code| code.0.clone()),
                use_type: facts.use_type.as_ref().map(|code| code.0.clone()),
                use_subtype: facts.use_subtype.clone(),
                rights: facts.rights.clone(),
                occupant_type: facts.occupant_type.as_ref().map(|code| code.0.clone()),
                occupancy_percent: facts.occupancy_percent,
                number_of_units_total: facts.number_of_units_total,
                unit_basis: facts.unit_basis.clone(),
                number_of_buildings: facts.number_of_buildings,
                project_name: facts.project_name.clone(),
                subdivision_name: facts.subdivision_name.clone(),
                common_interest: facts.common_interest.as_ref().map(|code| code.0.clone()),
                attributes: serde_json::to_string(&facts.attributes)?,
            }
        ))
    }

    fn site_state_row(
        &self,
        id: Id,
        observation_id: Id,
        facts: &SiteInput,
    ) -> Result<SiteStateRow, StoreError> {
        Ok(new_row!(
            self,
            id,
            SiteStateRow {
                observation_id: observation_id.to_string(),
                lot_size_area: facts.lot_size_area.map(|measure| measure.value),
                lot_size_area_unit: facts.lot_size_area.map(|measure| measure.unit.to_string()),
                usable_land_area: facts.usable_land_area.map(|measure| measure.value),
                usable_land_area_unit: facts
                    .usable_land_area
                    .map(|measure| measure.unit.to_string()),
                frontage_length: facts.frontage_length.map(|measure| measure.value),
                frontage_length_unit: facts
                    .frontage_length
                    .map(|measure| measure.unit.to_string()),
                depth: facts.depth.map(|measure| measure.value),
                depth_unit: facts.depth.map(|measure| measure.unit.to_string()),
                zoning: facts.zoning.clone(),
                flood_zone: facts.flood_zone.clone(),
                topography: facts.topography.clone(),
                is_corner: facts.is_corner,
                entitlement_status: facts.entitlement_status.clone(),
                buildable_units: facts.buildable_units,
                buildable_area: facts.buildable_area.map(|measure| measure.value),
                buildable_area_unit: facts.buildable_area.map(|measure| measure.unit.to_string()),
                attributes: serde_json::to_string(&facts.attributes)?,
            }
        ))
    }

    fn structure_state_row(
        &self,
        id: Id,
        observation_id: Id,
        structure_id: Id,
        facts: &StructureInput,
    ) -> Result<StructureStateRow, StoreError> {
        Ok(new_row!(
            self,
            id,
            StructureStateRow {
                observation_id: observation_id.to_string(),
                structure_id: structure_id.to_string(),
                area_standard: facts.area_standard.clone(),
                living_area: facts.living_area.map(|measure| measure.value),
                living_area_unit: facts.living_area.map(|measure| measure.unit.to_string()),
                living_area_source: facts.living_area_source.as_ref().map(|code| code.0.clone()),
                above_grade_finished_area: facts
                    .above_grade_finished_area
                    .map(|measure| measure.value),
                above_grade_finished_area_unit: facts
                    .above_grade_finished_area
                    .map(|measure| measure.unit.to_string()),
                above_grade_finished_area_source: facts
                    .above_grade_finished_area_source
                    .as_ref()
                    .map(|code| code.0.clone()),
                finished_area: facts.finished_area.map(|measure| measure.value),
                finished_area_unit: facts.finished_area.map(|measure| measure.unit.to_string()),
                building_area_total: facts.building_area_total.map(|measure| measure.value),
                building_area_total_unit: facts
                    .building_area_total
                    .map(|measure| measure.unit.to_string()),
                rentable_area: facts.rentable_area.map(|measure| measure.value),
                rentable_area_unit: facts.rentable_area.map(|measure| measure.unit.to_string()),
                below_grade_unfinished_area: facts
                    .below_grade_unfinished_area
                    .map(|measure| measure.value),
                below_grade_unfinished_area_unit: facts
                    .below_grade_unfinished_area
                    .map(|measure| measure.unit.to_string()),
                below_grade_finished_area: facts
                    .below_grade_finished_area
                    .map(|measure| measure.value),
                below_grade_finished_area_unit: facts
                    .below_grade_finished_area
                    .map(|measure| measure.unit.to_string()),
                year_built: facts.year_built,
                year_built_source: facts.year_built_source.as_ref().map(|code| code.0.clone()),
                year_renovated: facts.year_renovated,
                stories_total: facts.stories_total,
                number_of_units_total: facts.number_of_units_total,
                bedrooms_total: facts.bedrooms_total,
                bedrooms_above_grade: facts.bedrooms_above_grade,
                bathrooms_full: facts.bathrooms_full,
                bathrooms_full_above_grade: facts.bathrooms_full_above_grade,
                bathrooms_three_quarter: facts.bathrooms_three_quarter,
                bathrooms_half: facts.bathrooms_half,
                bathrooms_half_above_grade: facts.bathrooms_half_above_grade,
                rooms_above_grade: facts.rooms_above_grade,
                architectural_style: facts
                    .architectural_style
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()?,
                attachment: facts.attachment.clone(),
                construction_method: facts.construction_method.clone(),
                construction_status: facts
                    .construction_status
                    .as_ref()
                    .map(|code| code.0.clone()),
                construction_type: facts.construction_type.clone(),
                clear_height: facts.clear_height.map(|measure| measure.value),
                clear_height_unit: facts.clear_height.map(|measure| measure.unit.to_string()),
                number_of_dock_doors: facts.number_of_dock_doors,
                number_of_drive_in_doors: facts.number_of_drive_in_doors,
                parking_total: facts.parking_total,
                attributes: serde_json::to_string(&facts.attributes)?,
            }
        ))
    }

    fn space_state_row(
        &self,
        id: Id,
        observation_id: Id,
        space_id: Id,
        facts: &SpaceInput,
    ) -> Result<SpaceStateRow, StoreError> {
        Ok(new_row!(
            self,
            id,
            SpaceStateRow {
                observation_id: observation_id.to_string(),
                space_id: space_id.to_string(),
                area_standard: facts.area_standard.clone(),
                entry_level: facts.entry_level,
                stories: facts.stories,
                bedrooms_total: facts.bedrooms_total,
                bedrooms_above_grade: facts.bedrooms_above_grade,
                bathrooms_full: facts.bathrooms_full,
                bathrooms_full_above_grade: facts.bathrooms_full_above_grade,
                bathrooms_three_quarter: facts.bathrooms_three_quarter,
                bathrooms_half: facts.bathrooms_half,
                bathrooms_half_above_grade: facts.bathrooms_half_above_grade,
                rooms_above_grade: facts.rooms_above_grade,
                living_area: facts.living_area.map(|measure| measure.value),
                living_area_unit: facts.living_area.map(|measure| measure.unit.to_string()),
                living_area_source: facts.living_area_source.as_ref().map(|code| code.0.clone()),
                above_grade_finished_area: facts
                    .above_grade_finished_area
                    .map(|measure| measure.value),
                above_grade_finished_area_unit: facts
                    .above_grade_finished_area
                    .map(|measure| measure.unit.to_string()),
                above_grade_unfinished_area: facts
                    .above_grade_unfinished_area
                    .map(|measure| measure.value),
                above_grade_unfinished_area_unit: facts
                    .above_grade_unfinished_area
                    .map(|measure| measure.unit.to_string()),
                below_grade_finished_area: facts
                    .below_grade_finished_area
                    .map(|measure| measure.value),
                below_grade_finished_area_unit: facts
                    .below_grade_finished_area
                    .map(|measure| measure.unit.to_string()),
                below_grade_unfinished_area: facts
                    .below_grade_unfinished_area
                    .map(|measure| measure.value),
                below_grade_unfinished_area_unit: facts
                    .below_grade_unfinished_area
                    .map(|measure| measure.unit.to_string()),
                rentable_area: facts.rentable_area.map(|measure| measure.value),
                rentable_area_unit: facts.rentable_area.map(|measure| measure.unit.to_string()),
                usable_area: facts.usable_area.map(|measure| measure.value),
                usable_area_unit: facts.usable_area.map(|measure| measure.unit.to_string()),
                occupancy: facts.occupancy.clone(),
                attributes: serde_json::to_string(&facts.attributes)?,
            }
        ))
    }

    pub(crate) fn update_observation(
        &mut self,
        id: &Id,
        revision: i32,
        value: &serde_json::Value,
        reset_review: bool,
    ) -> Result<Written, StoreError> {
        let parsed = validate::parse::<ObservationInput>(value, "", self.catalog)
            .map_err(StoreError::Problems)?;
        let input = &parsed.value;
        let stored = live!(self, observation)
            .filter(observation::id.eq(id.to_string()))
            .select(ObservationRow::as_select())
            .first(self.connection)?;
        let reset = self.check_update(
            Some(revision),
            stored.revision,
            &stored.review_status,
            Some(reset_review),
        )?;
        self.require_in_locker("property", &input.property_id, "property_id")?;
        self.require_in_locker(
            "source_record",
            &input.source.source_record_id,
            "source.source_record_id",
        )?;
        let source = self.observation_source_name(&input.source)?;
        let mut rows = self.map_observation(input, *id, &source, false)?;
        let mut parent = rows.observation;
        inherit_metadata!(parent, stored);
        if !reset {
            parent.review_status = stored.review_status.clone();
        }
        let before = to_value(&stored)?;
        update!(self, observation, before, parent);
        // State tables have a unique live row per subject. Keep its identity even
        // when the observation has no locator or the source changes.
        let previous = self.observation_rows(stored.clone())?;
        if let (Some(site), Some(old)) = (&mut rows.site, previous.site) {
            site.id = old.id;
        }
        for state in &mut rows.structures {
            if let Some(previous) = previous
                .structures
                .iter()
                .find(|item| item.structure_id == state.structure_id)
            {
                state.id = previous.id.clone();
            }
        }
        for state in &mut rows.spaces {
            if let Some(previous) = previous
                .spaces
                .iter()
                .find(|item| item.space_id == state.space_id)
            {
                state.id = previous.id.clone();
            }
        }
        // Without a locator the mapper generates fresh IDs. Keep the same
        // subject and list position identities used by locator-backed writes.
        if input.source.locator.is_none() {
            let feature_ids: BTreeMap<_, _> = previous
                .features
                .into_iter()
                .map(|row| ((row.subject_kind, row.subject_id, row.sort_order), row.id))
                .collect();
            for feature in &mut rows.features {
                let key = (
                    feature.subject_kind.clone(),
                    feature.subject_id.clone(),
                    feature.sort_order,
                );
                if let Some(id) = feature_ids.get(&key) {
                    feature.id.clone_from(id);
                }
            }
        }
        replace_children!(
            self,
            site_state,
            SiteStateRow,
            site_state::observation_id.eq(&stored.id),
            rows.site.into_iter()
        );
        replace_children!(
            self,
            structure_state,
            StructureStateRow,
            structure_state::observation_id.eq(&stored.id),
            rows.structures
        );
        replace_children!(
            self,
            space_state,
            SpaceStateRow,
            space_state::observation_id.eq(&stored.id),
            rows.spaces
        );
        replace_children!(
            self,
            feature,
            FeatureRow,
            feature::observation_id.eq(&stored.id),
            rows.features
        );
        self.touch(&Id::parse(&stored.property_id)?);
        self.touch(&input.property_id);
        let mut result = written(*id, WriteStatus::Updated, parent.revision);
        result.review_reset = reset;
        result.notes = parsed.notes;
        Ok(result)
    }
    pub(crate) fn load_observation(&mut self, id: &Id) -> Result<ObservationInput, StoreError> {
        self.require_in_locker("observation", id, "id")?;
        let parent = live!(self, observation)
            .filter(observation::id.eq(id.to_string()))
            .select(ObservationRow::as_select())
            .first(self.connection)?;
        let rows = self.observation_rows(parent)?;
        let mut features = BTreeMap::<_, Vec<FeatureInput>>::new();
        for row in rows.features {
            features
                .entry((row.subject_kind, row.subject_id))
                .or_default()
                .push(FeatureInput {
                    category: row.category,
                    code: row.code,
                    count: row.count,
                    quantity: row.quantity,
                    unit: row.unit,
                    year: row.year,
                    detail: row.detail,
                });
        }
        let mut take_features = |kind: &str, subject: Option<String>| {
            features
                .remove(&(kind.to_owned(), subject))
                .unwrap_or_default()
        };
        let site = if let Some(row) = rows.site {
            Some(SiteInput {
                features: take_features("site", None),
                lot_size_area: area(row.lot_size_area, row.lot_size_area_unit)?,
                usable_land_area: area(row.usable_land_area, row.usable_land_area_unit)?,
                frontage_length: length(row.frontage_length, row.frontage_length_unit)?,
                depth: length(row.depth, row.depth_unit)?,
                zoning: row.zoning,
                flood_zone: row.flood_zone,
                topography: row.topography,
                is_corner: row.is_corner,
                entitlement_status: row.entitlement_status,
                buildable_units: row.buildable_units,
                buildable_area: area(row.buildable_area, row.buildable_area_unit)?,
                attributes: serde_json::from_str(&row.attributes)?,
            })
        } else {
            None
        };
        let mut structures = vec![];
        let mut ordinals = BTreeMap::new();
        for row in rows.structures {
            let identity = live!(self, structure)
                .filter(structure::id.eq(&row.structure_id))
                .filter(structure::property_id.eq(&rows.observation.property_id))
                .select(StructureRow::as_select())
                .first(self.connection)?;
            ordinals.insert(identity.id, identity.ordinal);
            structures.push(StructureInput {
                ordinal: identity.ordinal,
                kind: identity.kind,
                label: identity.label,
                valid_from_date: identity
                    .valid_from_date
                    .as_deref()
                    .map(PartialDate::parse)
                    .transpose()?,
                valid_to_date: identity
                    .valid_to_date
                    .as_deref()
                    .map(PartialDate::parse)
                    .transpose()?,
                features: take_features("structure", Some(row.structure_id)),
                area_standard: row.area_standard,
                living_area: area(row.living_area, row.living_area_unit)?,
                living_area_source: row.living_area_source.map(LookupCode),
                above_grade_finished_area: area(
                    row.above_grade_finished_area,
                    row.above_grade_finished_area_unit,
                )?,
                above_grade_finished_area_source: row
                    .above_grade_finished_area_source
                    .map(LookupCode),
                finished_area: area(row.finished_area, row.finished_area_unit)?,
                building_area_total: area(row.building_area_total, row.building_area_total_unit)?,
                rentable_area: area(row.rentable_area, row.rentable_area_unit)?,
                below_grade_unfinished_area: area(
                    row.below_grade_unfinished_area,
                    row.below_grade_unfinished_area_unit,
                )?,
                below_grade_finished_area: area(
                    row.below_grade_finished_area,
                    row.below_grade_finished_area_unit,
                )?,
                year_built: row.year_built,
                year_built_source: row.year_built_source.map(LookupCode),
                year_renovated: row.year_renovated,
                stories_total: row.stories_total,
                number_of_units_total: row.number_of_units_total,
                bedrooms_total: row.bedrooms_total,
                bedrooms_above_grade: row.bedrooms_above_grade,
                bathrooms_full: row.bathrooms_full,
                bathrooms_full_above_grade: row.bathrooms_full_above_grade,
                bathrooms_three_quarter: row.bathrooms_three_quarter,
                bathrooms_half: row.bathrooms_half,
                bathrooms_half_above_grade: row.bathrooms_half_above_grade,
                rooms_above_grade: row.rooms_above_grade,
                architectural_style: row
                    .architectural_style
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?,
                attachment: row.attachment,
                construction_method: row.construction_method,
                construction_status: row.construction_status.map(LookupCode),
                construction_type: row.construction_type,
                clear_height: length(row.clear_height, row.clear_height_unit)?,
                number_of_dock_doors: row.number_of_dock_doors,
                number_of_drive_in_doors: row.number_of_drive_in_doors,
                parking_total: row.parking_total,
                attributes: serde_json::from_str(&row.attributes)?,
            });
        }
        let mut spaces = vec![];
        for row in rows.spaces {
            let identity = live!(self, space)
                .filter(space::id.eq(&row.space_id))
                .filter(space::property_id.eq(&rows.observation.property_id))
                .select(SpaceRow::as_select())
                .first(self.connection)?;
            // A shared space may belong to a structure omitted from this observation.
            let structure_ordinal = identity
                .structure_id
                .as_ref()
                .and_then(|id| ordinals.get(id))
                .copied();
            spaces.push(SpaceInput {
                identifier: identity.identifier,
                kind: identity.kind,
                structure_ordinal,
                valid_from_date: identity
                    .valid_from_date
                    .as_deref()
                    .map(PartialDate::parse)
                    .transpose()?,
                valid_to_date: identity
                    .valid_to_date
                    .as_deref()
                    .map(PartialDate::parse)
                    .transpose()?,
                features: take_features("space", Some(row.space_id)),
                area_standard: row.area_standard,
                entry_level: row.entry_level,
                stories: row.stories,
                bedrooms_total: row.bedrooms_total,
                bedrooms_above_grade: row.bedrooms_above_grade,
                bathrooms_full: row.bathrooms_full,
                bathrooms_full_above_grade: row.bathrooms_full_above_grade,
                bathrooms_three_quarter: row.bathrooms_three_quarter,
                bathrooms_half: row.bathrooms_half,
                bathrooms_half_above_grade: row.bathrooms_half_above_grade,
                rooms_above_grade: row.rooms_above_grade,
                living_area: area(row.living_area, row.living_area_unit)?,
                living_area_source: row.living_area_source.map(LookupCode),
                above_grade_finished_area: area(
                    row.above_grade_finished_area,
                    row.above_grade_finished_area_unit,
                )?,
                above_grade_unfinished_area: area(
                    row.above_grade_unfinished_area,
                    row.above_grade_unfinished_area_unit,
                )?,
                below_grade_finished_area: area(
                    row.below_grade_finished_area,
                    row.below_grade_finished_area_unit,
                )?,
                below_grade_unfinished_area: area(
                    row.below_grade_unfinished_area,
                    row.below_grade_unfinished_area_unit,
                )?,
                rentable_area: area(row.rentable_area, row.rentable_area_unit)?,
                usable_area: area(row.usable_area, row.usable_area_unit)?,
                occupancy: row.occupancy,
                attributes: serde_json::from_str(&row.attributes)?,
            });
        }
        let row = rows.observation;
        let mut date = PartialDate::parse(&row.as_of_date)?;
        date.precision = Precision::parse(&row.as_of_precision)?;
        Ok(ObservationInput {
            property_id: Id::parse(&row.property_id)?,
            source: SourceReference {
                source_record_id: Id::parse(&row.source_record_id)?,
                locator: row.source_locator,
            },
            facts: ObservationFacts {
                as_of_date: Some(date),
                method: Method::parse(&row.method)?,
                currency: row.currency.as_deref().map(Currency::parse).transpose()?,
                association_fee: row.association_fee.zip(row.association_fee_frequency).map(
                    |(amount, frequency)| FeeAmount {
                        amount: Money(amount),
                        frequency: LookupCode(frequency),
                    },
                ),
                site,
                structures,
                spaces,
                features: take_features("property", None),
                use_system: row.use_system,
                use_class: row.use_class.map(LookupCode),
                use_type: row.use_type.map(LookupCode),
                use_subtype: row.use_subtype,
                rights: row.rights,
                occupant_type: row.occupant_type.map(LookupCode),
                occupancy_percent: row.occupancy_percent,
                number_of_units_total: row.number_of_units_total,
                unit_basis: row.unit_basis,
                number_of_buildings: row.number_of_buildings,
                project_name: row.project_name,
                subdivision_name: row.subdivision_name,
                common_interest: row.common_interest.map(LookupCode),
                attributes: serde_json::from_str(&row.attributes)?,
            },
        })
    }
}

pub(crate) fn area(value: Option<f64>, unit: Option<String>) -> Result<Option<Area>, Problem> {
    value
        .zip(unit)
        .map(|(value, unit)| {
            Ok(Area {
                value,
                unit: AreaUnit::parse(&unit)?,
            })
        })
        .transpose()
}

fn length(value: Option<f64>, unit: Option<String>) -> Result<Option<Length>, Problem> {
    value
        .zip(unit)
        .map(|(value, unit)| {
            Ok(Length {
                value,
                unit: LengthUnit::parse(&unit)?,
            })
        })
        .transpose()
}

impl ObservationRows {
    fn same_facts(&mut self, other: &mut Self) -> Result<bool, StoreError> {
        // Match rows by subject, independent of insertion order and generated ids.
        for rows in [&mut *self, &mut *other] {
            rows.structures
                .sort_by(|left, right| left.structure_id.cmp(&right.structure_id));
            rows.spaces
                .sort_by(|left, right| left.space_id.cmp(&right.space_id));
            rows.features.sort_by(|left, right| {
                left.subject_kind
                    .cmp(&right.subject_kind)
                    .then(left.subject_id.cmp(&right.subject_id))
                    .then(left.sort_order.cmp(&right.sort_order))
            });
        }
        Ok(facts(&self.observation)? == facts(&other.observation)?
            && facts(&self.site)? == facts(&other.site)?
            && facts(&self.structures)? == facts(&other.structures)?
            && facts(&self.spaces)? == facts(&other.spaces)?
            && facts(&self.features)? == facts(&other.features)?)
    }
}

// Compare numeric values directly. SQLite returns positive zero for either sign.
fn facts(rows: &impl serde::Serialize) -> Result<serde_json::Value, StoreError> {
    fn strip_metadata(row: &mut serde_json::Value) {
        if let Some(fields) = row.as_object_mut() {
            for column in [
                "id",
                "locker_id",
                "revision",
                "created_at",
                "updated_at",
                "deleted_at",
                "created_by",
                "origin_id",
                "review_status",
            ] {
                fields.remove(column);
            }
        }
    }
    let mut value = to_value(rows)?;
    if let Some(list) = value.as_array_mut() {
        for row in list {
            strip_metadata(row);
        }
    } else {
        strip_metadata(&mut value);
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use crate::Store;
    use complocker_core::{
        input::{ObservationInput, PropertyInput},
        vocabulary::ActorKind,
    };
    use serde_json::{from_value, json};

    #[test]
    fn load_observation_round_trips() {
        let mut store = Store::open_in_memory().unwrap();
        let actor = store.actor(ActorKind::Mcp, "Intake").unwrap();
        store.write(&actor, |transaction| {
            let property = transaction.create_property(&PropertyInput::default())?.written.id;
            let source = transaction.register_document(&from_value(json!({
                "source_name":"County","source_kind":"public_record","file_name":"report.pdf","byte_length":100
            }))?)?.id;
            let input: ObservationInput = from_value(json!({
                "property_id":property,"source":{"source_record_id":source,"locator":"p. 3"},
                "as_of_date":"2025-Q2","method":"document",
                "features":[{"category":"heating","code":"forced_air"}],
                "site":{"depth":{"unit":"meters","value":50.0},"features":[{"category":"water_source","code":"public"}]},
                "structures":[{"kind":"building","label":"Building A","valid_from_date":"2000-01-01",
                    "architectural_style":["craftsman","bungalow"],"features":[{"category":"vehicle_storage","code":"none"}]}],
                "spaces":[{"identifier":"101","structure_ordinal":1,"living_area":{"unit":"square_feet","value":980.0},
                    "features":[{"category":"heating","code":"central"},{"category":"heating","code":"forced_air"}]}],
                "currency":"USD","association_fee":{"amount":"250.00","frequency":"monthly"}
            }))?;
            let written = transaction.write_observation(&input, "")?;
            assert_eq!(transaction.load_observation(&written.id)?, input);
            Ok(())
        }).unwrap();
    }

    #[test]
    fn shared_space_loads_only_structures_in_this_observation() {
        let mut store = Store::open_in_memory().unwrap();
        let actor = store.actor(ActorKind::Mcp, "Intake").unwrap();
        store.write(&actor, |transaction| {
            let property = transaction.create_property(&PropertyInput::default())?.written.id;
            let source = transaction.register_document(&from_value(json!({
                "source_name": "County", "source_kind": "public_record",
                "file_name": "report.pdf", "byte_length": 100
            }))?)?.id;
            let mut input: ObservationInput = from_value(json!({
                "property_id": property, "source": {"source_record_id": source, "locator": "p. 1"},
                "as_of_date": "2025", "method": "document",
                "structures": [{"kind": "building"}],
                "spaces": [{"identifier": "101", "structure_ordinal": 1}]
            }))?;
            transaction.write_observation(&input, "")?;
            input.source.locator = Some("p. 2".into());
            input.facts.structures.clear();
            input.facts.spaces[0].structure_ordinal = None;
            let written = transaction.write_observation(&input, "")?;
            let loaded = transaction.load_observation(&written.id)?;
            assert_eq!(loaded, input);
            assert_eq!(transaction.write_observation(&loaded, "")?.status, crate::WriteStatus::SkippedDuplicate);
            Ok(())
        }).unwrap();
    }
}
