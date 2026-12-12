use crate::{Store, StoreError};
use diesel::{prelude::*, sql_types::Text};

#[derive(QueryableByName)]
struct Line {
    #[diesel(sql_type=Text)]
    line: String,
}

impl Store {
    pub fn integrity_check(&mut self) -> Result<Vec<String>, StoreError> {
        let locker = self.locker_id.to_string();
        self.connection
            .transaction(|connection| check(connection, locker))
    }
}

fn check(connection: &mut SqliteConnection, locker: String) -> Result<Vec<String>, StoreError> {
    let links = [
        "identifier",
        "party_role",
        "citation",
        "verification",
        "artifact_link",
    ];
    let links = links
        .map(|table| {
            format!(
                "SELECT '{table}' AS origin, id, subject_kind, subject_id
             FROM {table} WHERE locker_id=?1 AND deleted_at IS NULL"
            )
        })
        .join(" UNION ALL ");
    let subjects = [
        "property",
        "parcel",
        "address",
        "structure",
        "space",
        "observation",
        "sale",
        "transfer",
        "listing",
        "lease",
        "rent_observation",
        "operating_statement",
        "assessment",
        "party",
    ];
    let subjects = subjects
        .map(|table| {
            format!(
                "SELECT '{table}' AS kind,id FROM {table} WHERE locker_id=?1 AND deleted_at IS NULL"
            )
        })
        .join(" UNION ALL ");
    let mut checks = vec![format!(
        "SELECT origin || ' ' || links.id || ' has no live ' || subject_kind || ' ' || subject_id AS line
         FROM ({links}) AS links LEFT JOIN ({subjects}) AS subjects
           ON subjects.kind=links.subject_kind AND subjects.id=links.subject_id
         WHERE subjects.id IS NULL"
    )];
    for subject in ["structure", "space"] {
        checks.push(format!(
            "SELECT '{subject}_state ' || state.id || ' has mismatched properties' AS line
             FROM {subject}_state AS state
             JOIN observation ON observation.id=state.observation_id
             JOIN {subject} ON {subject}.id=state.{subject}_id
             WHERE state.locker_id=?1 AND state.deleted_at IS NULL
               AND observation.property_id <> {subject}.property_id"
        ));
        checks.push(format!(
            "SELECT 'feature ' || feature.id || ' references another locker through subject_id' AS line
             FROM feature JOIN {subject} ON feature.subject_id={subject}.id
             WHERE feature.locker_id=?1 AND feature.subject_kind='{subject}' AND {subject}.locker_id<>?1"
        ));
    }
    // Use the declared foreign keys, including the ID part of composite keys.
    // Only schema identifiers made of lowercase letters and underscores enter SQL.
    #[derive(QueryableByName)]
    struct Reference {
        #[diesel(sql_type=Text)]
        origin: String,
        #[diesel(sql_type=Text)]
        column_name: String,
        #[diesel(sql_type=Text)]
        target: String,
    }
    let references = diesel::sql_query(
        r#"SELECT tables.name AS origin, keys."from" AS column_name, keys."table" AS target
           FROM sqlite_schema AS tables JOIN pragma_foreign_key_list(tables.name) AS keys
           WHERE tables.type='table' AND keys."to"='id' AND keys."table"<>'locker'
             AND EXISTS (SELECT 1 FROM pragma_table_info(tables.name) WHERE name='locker_id')"#,
    )
    .load::<Reference>(connection)?;
    for Reference {
        origin,
        column_name,
        target,
    } in references
    {
        if [&origin, &column_name, &target].iter().any(|name| {
            !name
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
        }) {
            return Err(StoreError::Database(
                "Unexpected foreign key identifier".into(),
            ));
        }
        checks.push(format!(
            "SELECT '{origin} ' || child.id || ' references another locker through {column_name}' AS line
             FROM {origin} AS child JOIN {target} AS parent ON child.{column_name}=parent.id
             WHERE child.locker_id=?1 AND parent.locker_id<>?1"
        ));
    }
    let lines = diesel::sql_query(checks.join(" UNION ALL "))
        .bind::<Text, _>(locker)
        .load::<Line>(connection)?;
    Ok(lines.into_iter().map(|row| row.line).collect())
}
