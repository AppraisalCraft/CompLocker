use crate::{
    Error, Id, Input, Kind, Locker, Problem, ProblemCode, RecordRetracted, RecordUpdated,
    RecordView, RetractionStatus, UpdateRecord,
};

impl Locker {
    /// Load one record with its current revision.
    pub fn get_record(&mut self, kind: Kind, id: &Id) -> Result<RecordView, Error> {
        serde_json::from_value(self.store.get_record(kind, id)?)
            .map_err(|error| Error::Database(error.to_string()))
    }

    /// Apply a merge patch at the expected revision.
    pub fn update_record(&mut self, request: &UpdateRecord) -> Result<RecordUpdated, Error> {
        let written = self.store.update_record(
            &self.actor,
            request.kind,
            &request.id,
            request.revision,
            &request.patch,
            request.reset_review,
        )?;
        Ok(RecordUpdated {
            id: written.id,
            revision: written.revision,
            review_reset: written.review_reset,
            problems: written.notes,
        })
    }

    /// Withdraw eligible evidence or an observation from active use.
    pub fn retract_record(&mut self, kind: Kind, id: &Id) -> Result<RecordRetracted, Error> {
        self.store.retract_record(&self.actor, kind, id)?;
        Ok(RecordRetracted {
            id: *id,
            status: RetractionStatus::Retracted,
        })
    }
}

impl RecordView {
    /// Decode the stored input. Linked observations can be read separately by id.
    pub fn parse<T: Input>(&self) -> Result<T, Error> {
        if self.kind != T::KIND {
            return Err(Error::Problems(vec![Problem {
                code: ProblemCode::InvalidValue,
                path: "kind".into(),
                message: "Record kind does not match requested input.".into(),
                expected: Some(T::KIND.to_string()),
                received: Some(self.kind.to_string().into()),
                hint: None,
            }]));
        }
        let mut input = self.record.clone();
        if self.kind == Kind::Property
            && let Some(fields) = input.as_object_mut()
        {
            fields.remove("address_id");
            fields.remove("parcel_ids");
        }
        serde_json::from_value(input).map_err(|error| Error::Database(error.to_string()))
    }
}
