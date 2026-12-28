//! SQLite stays compatible with existing service files. PostgreSQL and MySQL
//! have one server transaction per operation. Dropping an uncommitted connection
//! rolls back records, activation, migrations and the idempotency receipt together.
use super::*;

#[derive(Default, Deserialize, Serialize)]
#[serde(tag = "backend", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Storage {
    #[default]
    Sqlite,
    Postgresql {
        profile: String,
        namespace: String,
    },
    Mysql {
        profile: String,
        namespace: String,
    },
}

impl Storage {
    pub(super) fn backend(&self) -> &'static str {
        match self {
            Self::Sqlite => "sqlite",
            Self::Postgresql { .. } => "postgresql",
            Self::Mysql { .. } => "mysql",
        }
    }
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Sqlite => true,
            Self::Postgresql { profile, namespace } | Self::Mysql { profile, namespace } => {
                [profile, namespace]
                    .iter()
                    .all(|s| name_of(Some(s)).is_ok())
            }
        }
    }
    #[cfg(feature = "team-storage")]
    fn connect(&self, home: &Home, caller: &str, program: &str) -> Result<team::Remote, String> {
        let (Self::Postgresql { profile, namespace } | Self::Mysql { profile, namespace }) = self
        else {
            return Err("invalid_storage".into());
        };
        let scope = evidence::hash(json!([namespace, caller, program]).to_string().as_bytes());
        team::Remote::connect(home, profile, self.backend() == "postgresql", scope)
    }
    pub(super) fn check(&self, _home: &Home) -> Result<(), String> {
        if matches!(self, Self::Sqlite) {
            return Ok(());
        }
        #[cfg(feature = "team-storage")]
        {
            self.connect(_home, "", "").map(|_| ())
        }
        #[cfg(not(feature = "team-storage"))]
        Err("database_driver_disabled".into())
    }
}

pub(super) enum Store {
    Local(Connection),
    #[cfg(feature = "team-storage")]
    Server(Box<team::Remote>),
}

impl Store {
    /// A disposable SQLite generation that never touches the live service file.
    pub(super) fn scratch(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(db)?;
        init(&conn)?;
        conn.execute_batch("BEGIN IMMEDIATE").map_err(db)?;
        Ok(Self::Local(conn))
    }
    pub(super) fn commit_scratch(self) -> Result<(), String> {
        match self {
            Self::Local(c) => c.execute_batch("COMMIT").map_err(db),
            #[cfg(feature = "team-storage")]
            Self::Server(_) => Err("service_storage_error".into()),
        }
    }
    pub(super) fn open(op: &Operation<'_>, path: &Path) -> Result<Self, String> {
        let storage = &op
            .program
            .service
            .as_ref()
            .ok_or("service_disabled")?
            .storage;
        if matches!(storage, Storage::Sqlite) {
            if !path.try_exists().map_err(error)? {
                paths::open_write_new(
                    path.parent().ok_or("invalid_path")?,
                    Path::new(path.file_name().ok_or("invalid_path")?),
                )
                .map_err(error)?;
            }
            let conn = Connection::open(path).map_err(db)?;
            init(&conn)?;
            conn.execute_batch("BEGIN IMMEDIATE").map_err(db)?;
            return Ok(Self::Local(conn));
        }
        #[cfg(feature = "team-storage")]
        {
            let caller = op
                .dir
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("invalid_scope")?;
            let mut server = storage.connect(op.home, caller, &op.request.program)?;
            server.begin()?;
            Ok(Self::Server(Box::new(server)))
        }
        #[cfg(not(feature = "team-storage"))]
        Err("database_driver_disabled".into())
    }
    pub(super) fn migrate(&mut self, spec: &Service) -> Result<(), String> {
        match self {
            Self::Local(c) => spec.migrate(c),
            #[cfg(feature = "team-storage")]
            Self::Server(s) => s.migrate(spec),
        }
    }
    pub(super) fn count(&mut self) -> Result<usize, String> {
        match self {
            Self::Local(c) => c
                .query_row("SELECT count(*) FROM migrations", [], |r| {
                    r.get::<_, u32>(0).map(|n| n as usize)
                })
                .map_err(db),
            #[cfg(feature = "team-storage")]
            Self::Server(s) => Ok(s.migrations()?.len()),
        }
    }
    pub(super) fn active(&mut self) -> Result<Option<(String, String)>, String> {
        match self {
            Self::Local(c) => c
                .query_row("SELECT pin,policy FROM service WHERE id=1", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()
                .map_err(db),
            #[cfg(feature = "team-storage")]
            Self::Server(s) => s
                .get("meta", "active")?
                .map(|data| serde_json::from_str(&data).map_err(|_| "invalid_activation".into()))
                .transpose(),
        }
    }
    pub(super) fn activate(&mut self, value: Option<(&str, &str)>) -> Result<(), String> {
        match (self, value) {
            (Self::Local(c), None) => c
                .execute("DELETE FROM service WHERE id=1", [])
                .map(|_| ())
                .map_err(db),
            (Self::Local(c), Some((pin, policy))) => c
                .execute(
                    "INSERT OR REPLACE INTO service(id,pin,policy) VALUES(1,?1,?2)",
                    [pin, policy],
                )
                .map(|_| ())
                .map_err(db),
            #[cfg(feature = "team-storage")]
            (Self::Server(s), None) => s.delete("meta", "active"),
            #[cfg(feature = "team-storage")]
            (Self::Server(s), Some(pair)) => s.put("meta", "active", &json!(pair).to_string()),
        }
    }
    pub(super) fn get(&mut self, key: &str) -> Result<Option<String>, String> {
        match self {
            Self::Local(c) => c
                .query_row("SELECT data FROM records WHERE key=?1", [key], |r| r.get(0))
                .optional()
                .map_err(db),
            #[cfg(feature = "team-storage")]
            Self::Server(s) => s.get("record", key),
        }
    }
    pub(super) fn put(&mut self, key: &str, value: &Value) -> Result<(), String> {
        match self {
            Self::Local(c) => c
                .execute(
                    "INSERT OR REPLACE INTO records(key,data) VALUES(?1,?2)",
                    params![key, value.to_string()],
                )
                .map(|_| ())
                .map_err(db),
            #[cfg(feature = "team-storage")]
            Self::Server(s) => s.put("record", key, &value.to_string()),
        }
    }
    pub(super) fn receipt(
        &mut self,
        name: &str,
        fingerprint: &Value,
    ) -> Result<Option<Value>, String> {
        match self {
            Self::Local(c) => stored(c, name, fingerprint),
            #[cfg(feature = "team-storage")]
            Self::Server(s) => {
                let Some(data) = s.get("receipt", name)? else {
                    return Ok(None);
                };
                let (prior, receipt): (String, Value) =
                    serde_json::from_str(&data).map_err(|_| "invalid_service_receipt")?;
                if fingerprint != &prior {
                    return Err("operation_name_conflict".into());
                }
                Ok(Some(receipt))
            }
        }
    }
    pub(super) fn prune(&mut self, dir: &Path) -> Result<(), String> {
        let names: Vec<String> = match self {
            Self::Local(c) => {
                let mut stmt = c
                    .prepare("SELECT name FROM receipts ORDER BY rowid LIMIT 32")
                    .map_err(db)?;
                let rows = stmt.query_map([], |r| r.get(0)).map_err(db)?;
                rows.collect::<Result<_, _>>().map_err(db)?
            }
            #[cfg(feature = "team-storage")]
            Self::Server(s) => s.page("receipt", "")?.into_iter().map(|(k, _)| k).collect(),
        };
        for name in names {
            if !read(&file(dir, "operations", &name)?)?["finished_ms"].is_null() {
                match self {
                    Self::Local(c) => {
                        c.execute("DELETE FROM receipts WHERE name=?1", [name])
                            .map_err(db)?;
                    }
                    #[cfg(feature = "team-storage")]
                    Self::Server(s) => s.delete("receipt", &name)?,
                }
            }
        }
        Ok(())
    }
    pub(super) fn finish(
        mut self,
        name: &str,
        fingerprint: &str,
        receipt: &Value,
    ) -> Result<(), String> {
        match &mut self {
            Self::Local(c) => {
                c.execute(
                    "INSERT INTO receipts(name,fingerprint,result) VALUES(?1,?2,?3)",
                    params![name, fingerprint, receipt.to_string()],
                )
                .map_err(db)?;
                c.execute_batch("COMMIT").map_err(db)
            }
            #[cfg(feature = "team-storage")]
            Self::Server(s) => {
                s.put("receipt", name, &json!([fingerprint, receipt]).to_string())?;
                s.commit()
            }
        }
    }
}
