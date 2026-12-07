//! `Sql` over rusqlite. One connection behind a mutex; queries run on the blocking pool.

use std::sync::{Arc, Mutex};

use note_publish_core::{Error, Param, Result, Sql};
use rusqlite::types::{ToSqlOutput, Value as SqlValue, ValueRef};
use rusqlite::{Connection, ToSql, params_from_iter};
use rust_embed::RustEmbed;
use serde_json::{Map, Value};

#[derive(RustEmbed)]
#[folder = "../../migrations"]
struct Migrations;

pub struct Sqlite(Arc<Mutex<Connection>>);

struct P(Param);

impl ToSql for P {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(match &self.0 {
            Param::Null => ToSqlOutput::Owned(SqlValue::Null),
            Param::Int(v) => ToSqlOutput::Owned(SqlValue::Integer(*v)),
            Param::Text(v) => ToSqlOutput::Borrowed(ValueRef::Text(v.as_bytes())),
        })
    }
}

fn to_json(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null | ValueRef::Blob(_) => Value::Null,
        ValueRef::Integer(i) => i.into(),
        ValueRef::Real(f) => f.into(),
        ValueRef::Text(t) => String::from_utf8_lossy(t).into(),
    }
}

impl Sqlite {
    pub fn open(path: &str) -> Result<Self> {
        let conn = Connection::open(path).map_err(Error::internal)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;
             CREATE TABLE IF NOT EXISTS _migrations (name TEXT PRIMARY KEY);",
        )
        .map_err(Error::internal)?;
        let mut names: Vec<_> = Migrations::iter().collect();
        names.sort();
        for name in names {
            let done: bool = conn
                .query_row(
                    "SELECT COUNT(*) > 0 FROM _migrations WHERE name = ?1",
                    [&*name],
                    |r| r.get(0),
                )
                .map_err(Error::internal)?;
            if done {
                continue;
            }
            let file = Migrations::get(&name).expect("listed migration");
            let sql = std::str::from_utf8(&file.data).map_err(Error::internal)?;
            conn.execute_batch(&format!(
                "BEGIN; {sql}; INSERT INTO _migrations (name) VALUES ('{}'); COMMIT;",
                name.replace('\'', "")
            ))
            .map_err(Error::internal)?;
        }
        Ok(Sqlite(Arc::new(Mutex::new(conn))))
    }

    async fn run<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T> {
        let conn = self.0.clone();
        tokio::task::spawn_blocking(move || f(&conn.lock().expect("sqlite mutex poisoned")))
            .await
            .map_err(Error::internal)?
            .map_err(Error::internal)
    }
}

#[async_trait::async_trait]
impl Sql for Sqlite {
    async fn query(&self, sql: &str, params: Vec<Param>) -> Result<Vec<Value>> {
        let sql = sql.to_string();
        self.run(move |c| {
            let mut stmt = c.prepare_cached(&sql)?;
            let names: Vec<String> = stmt.column_names().into_iter().map(String::from).collect();
            let rows = stmt.query_map(params_from_iter(params.into_iter().map(P)), |row| {
                let mut obj = Map::new();
                for (i, name) in names.iter().enumerate() {
                    obj.insert(name.clone(), to_json(row.get_ref(i)?));
                }
                Ok(Value::Object(obj))
            })?;
            rows.collect()
        })
        .await
    }

    async fn execute(&self, sql: &str, params: Vec<Param>) -> Result<u64> {
        let sql = sql.to_string();
        self.run(move |c| {
            let n = c
                .prepare_cached(&sql)?
                .execute(params_from_iter(params.into_iter().map(P)))?;
            Ok(n as u64)
        })
        .await
    }
}
