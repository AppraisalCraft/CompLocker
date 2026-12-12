use complocker_core::{id::Id, input::*, problem::ProblemCode, vocabulary::ActorKind};
use complocker_store::{Store, StoreError, Written};
use diesel::{prelude::*, sql_types::Text};
use serde_json::{Value, from_value, json};

#[allow(dead_code)]
pub struct Fixture {
    pub store: Store,
    pub actor: Id,
    pub connection: SqliteConnection,
    pub property: Id,
    pub parcel: Id,
    pub source: Id,
    pub second: Id,
    pub(super) directory: std::path::PathBuf,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.directory).unwrap();
    }
}
pub fn fixture() -> Fixture {
    let directory = std::env::temp_dir().join(format!("complocker-test-{}", Id::new_v7()));
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("test.sqlite");
    let path = path.to_str().unwrap();
    let mut store = Store::open(path).unwrap();
    let actor = store.actor(ActorKind::Mcp, "Intake").unwrap();
    let (property, source, second) = store
        .write(&actor, |transaction| {
            let parent = transaction.create_property(&PropertyInput::default())?;
            let mut input = PropertyInput::example();
            input.parent_property_id = Some(parent.written.id);
            let property = transaction.create_property(&input)?;
            let source = transaction.register_document(&NewDocument::example())?.id;
            let second = transaction
                .register_document(&from_value(json!({
                    "source_name": "County",
                    "source_kind": "public_record",
                    "file_name": "second.pdf",
                    "byte_length": 100
                }))?)?
                .id;
            Ok((property, source, second))
        })
        .unwrap();
    Fixture {
        store,
        actor,
        connection: SqliteConnection::establish(path).unwrap(),
        property: property.written.id,
        parcel: property.parcel_ids[0],
        source,
        second,
        directory,
    }
}

impl Fixture {
    #[allow(dead_code)]
    pub fn record<T: Input>(&self, values: Value) -> T {
        let mut record = json!({"property_id":self.property,"source":{"source_record_id":self.source},"currency":"USD"});
        record
            .as_object_mut()
            .unwrap()
            .extend(values.as_object().unwrap().clone());
        from_value(record).unwrap()
    }
    pub fn read(&mut self, expression: &str) -> Value {
        #[derive(QueryableByName)]
        struct Row {
            #[diesel(sql_type=Text)]
            result: String,
        }
        let (columns, source) = expression.rsplit_once(" FROM ").unwrap();
        let row = diesel::sql_query(format!(
            "SELECT json_array({columns}) AS result FROM {source}"
        ))
        .get_result::<Row>(&mut self.connection)
        .unwrap();
        serde_json::from_str(&row.result).unwrap()
    }
}
#[allow(dead_code)]
pub fn problem(result: Result<Written, StoreError>, code: ProblemCode, path: &str) {
    let Err(StoreError::Problems(issues)) = result else {
        panic!("{result:?}")
    };
    assert_eq!(issues[0].code, code, "{issues:?}");
    assert_eq!(issues[0].path, path);
}
macro_rules! write {
    ($fixture:ident,$method:ident,$record:expr) => {
        support::write!($fixture, $method, $record, OnDuplicate::Skip)
    };
    ($fixture:ident,$method:ident,$record:expr,$policy:expr) => {{
        let input = &$record;
        $fixture.store.write(&$fixture.actor, |transaction| {
            transaction.$method(input, $policy)
        })
    }};
}
pub(crate) use write;
