use crate::{
    AreaDeleted, AreaDeletion, AreaDeletionStatus, AreaInput, AreaList, AreaReference, AreaSaved,
    AreaStatus, AreaView, Error, Locker, PropertyList, PropertySearchQuery, WriteStatus,
};

impl Locker {
    /// Save a named boundary, replace one at its current revision, or validate it without saving.
    pub fn save_area(&mut self, input: &AreaInput, dry_run: bool) -> Result<AreaSaved, Error> {
        let (written, summary) =
            self.write_or_validate(dry_run, |transaction| transaction.save_area(input))?;
        let status = match written.status {
            _ if dry_run => AreaStatus::Valid,
            WriteStatus::Created => AreaStatus::Created,
            WriteStatus::Updated => AreaStatus::Updated,
            WriteStatus::AlreadyRegistered | WriteStatus::SkippedDuplicate => {
                return Err(Error::Database("Unexpected area write status.".into()));
            }
        };
        Ok(AreaSaved {
            id: (!dry_run).then_some(written.id),
            revision: (!dry_run).then_some(written.revision),
            status,
            summary,
        })
    }

    /// List saved areas without their boundaries.
    pub fn list_areas(&mut self) -> Result<AreaList, Error> {
        let areas = self.store.list_areas()?;
        Ok(AreaList {
            count: areas.len(),
            areas,
        })
    }

    /// Read one saved area by id or name, with its boundary.
    pub fn get_area(&mut self, reference: &AreaReference) -> Result<AreaView, Error> {
        Ok(self.store.get_area(reference)?)
    }

    /// Delete a saved area at its current revision.
    pub fn delete_area(&mut self, deletion: &AreaDeletion) -> Result<AreaDeleted, Error> {
        let (store, actor) = self.write_context();
        store.write(actor, |transaction| transaction.delete_area(deletion))?;
        Ok(AreaDeleted {
            id: deletion.id,
            status: AreaDeletionStatus::Deleted,
        })
    }

    /// Search properties by place, use class or use type.
    pub fn search_properties(
        &mut self,
        query: &PropertySearchQuery,
    ) -> Result<PropertyList, Error> {
        let results = self.store.search_properties(query)?;
        Ok(PropertyList {
            count: results.properties.len(),
            properties: results.properties,
            excluded_without_location: results.excluded_without_location,
        })
    }
}
