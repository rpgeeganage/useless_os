//! A remote transaction owns a row lock per application and enrollment. No
//! worker can read a database URL. Only fixed statements can reach the server.
use super::*;
use sqlx_core::{
    any::{driver::install_drivers, AnyConnection},
    connection::Connection as _,
    executor::Executor,
    query::query,
    row::Row,
};
use std::{future::Future, sync::OnceLock};
use tokio::runtime::Runtime;

pub(super) struct Remote {
    conn: AnyConnection,
    runtime: Runtime,
    pg: bool,
    scope: String,
}

const ERROR: &str = "service_storage_error";

fn run<T>(
    rt: &Runtime,
    f: impl Future<Output = Result<T, sqlx_core::error::Error>>,
) -> Result<T, String> {
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), f)
            .await
            .map_err(|_| "service_database_timeout")?
            .map_err(|_| ERROR.into())
    })
}

fn endpoint(home: &Home, profile: &str, pg: bool) -> Result<String, String> {
    name_of(Some(profile))?;
    let file = format!("factory/databases/{profile}.url");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if paths::open_read(&home.root, Path::new(&file))?
            .metadata()
            .map_err(error)?
            .permissions()
            .mode()
            & 0o077
            != 0
        {
            return Err("private_database_profile_required".into());
        }
    }
    let bytes = workflow::device_file(home, &file, 4096).map_err(|_| "database_profile_missing")?;
    let raw = std::str::from_utf8(&bytes)
        .map_err(|_| "invalid_database_profile")?
        .trim();
    let mut url = url::Url::parse(raw).map_err(|_| "invalid_database_profile")?;
    if !(if pg {
        matches!(url.scheme(), "postgres" | "postgresql")
    } else {
        url.scheme() == "mysql"
    }) || url.username().is_empty()
        || url.host_str().is_none()
        || url.path().len() < 2
        || url.fragment().is_some()
        || url.query_pairs().any(|(k, _)| k != "ssl-ca")
    {
        return Err("invalid_database_profile".into());
    }
    let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]"));
    url.query_pairs_mut().append_pair(
        "sslmode",
        match (pg, local) {
            (true, false) => "verify-full",
            (false, false) => "verify_identity",
            (true, true) => "disable",
            (false, true) => "required",
        },
    );
    Ok(url.into())
}

impl Remote {
    pub(super) fn connect(
        home: &Home,
        profile: &str,
        pg: bool,
        scope: String,
    ) -> Result<Self, String> {
        static INSTALLED: OnceLock<bool> = OnceLock::new();
        if !INSTALLED.get_or_init(|| {
            install_drivers(&[sqlx_postgres::any::DRIVER, sqlx_mysql::any::DRIVER]).is_ok()
        }) {
            return Err("driver_unavailable".into());
        }
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err("database_requires_blocking_worker".into());
        }
        let url = endpoint(home, profile, pg)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| ERROR)?;
        let conn = run(&runtime, AnyConnection::connect(&url))
            .map_err(|_| "service_database_unavailable")?;
        Ok(Self {
            conn,
            runtime,
            pg,
            scope,
        })
    }
    pub(super) fn begin(&mut self) -> Result<(), String> {
        let sql = if self.pg {
            "CREATE TABLE IF NOT EXISTS useless_service (scope VARCHAR(64) NOT NULL, category VARCHAR(20) NOT NULL, item VARCHAR(64) NOT NULL, payload TEXT NOT NULL, PRIMARY KEY(scope,category,item))"
        } else {
            "CREATE TABLE IF NOT EXISTS useless_service (scope VARCHAR(64) NOT NULL, category VARCHAR(20) NOT NULL, item VARCHAR(64) NOT NULL, payload MEDIUMTEXT NOT NULL, PRIMARY KEY(scope,category,item)) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_bin"
        };
        run(&self.runtime, self.conn.execute(sql))?;
        run(&self.runtime, self.conn.execute("START TRANSACTION"))?;
        self.put("lock", "service", "1")
    }
    pub(super) fn commit(&mut self) -> Result<(), String> {
        run(&self.runtime, self.conn.execute("COMMIT")).map_err(|_| "service_commit_uncertain")?;
        Ok(())
    }
    pub(super) fn get(&mut self, category: &str, key: &str) -> Result<Option<String>, String> {
        let sql = if self.pg {
            "SELECT payload FROM useless_service WHERE scope=$1 AND category=$2 AND item=$3"
        } else {
            "SELECT payload FROM useless_service WHERE scope=? AND category=? AND item=?"
        };
        run(
            &self.runtime,
            query(sql)
                .bind(&self.scope)
                .bind(category)
                .bind(key)
                .fetch_optional(&mut self.conn),
        )?
        .map(|r| r.try_get(0).map_err(|_| ERROR.to_owned()))
        .transpose()
    }
    pub(super) fn put(&mut self, category: &str, key: &str, data: &str) -> Result<(), String> {
        let sql = if self.pg {
            "INSERT INTO useless_service(scope,category,item,payload) VALUES($1,$2,$3,$4) ON CONFLICT(scope,category,item) DO UPDATE SET payload=EXCLUDED.payload"
        } else {
            "INSERT INTO useless_service(scope,category,item,payload) VALUES(?,?,?,?) AS incoming ON DUPLICATE KEY UPDATE payload=incoming.payload"
        };
        run(
            &self.runtime,
            query(sql)
                .bind(&self.scope)
                .bind(category)
                .bind(key)
                .bind(data)
                .execute(&mut self.conn),
        )?;
        Ok(())
    }
    pub(super) fn delete(&mut self, category: &str, key: &str) -> Result<(), String> {
        let sql = if self.pg {
            "DELETE FROM useless_service WHERE scope=$1 AND category=$2 AND item=$3"
        } else {
            "DELETE FROM useless_service WHERE scope=? AND category=? AND item=?"
        };
        run(
            &self.runtime,
            query(sql)
                .bind(&self.scope)
                .bind(category)
                .bind(key)
                .execute(&mut self.conn),
        )?;
        Ok(())
    }
    pub(super) fn clear_records(&mut self) -> Result<(), String> {
        let sql = if self.pg {
            "DELETE FROM useless_service WHERE scope=$1 AND category='record'"
        } else {
            "DELETE FROM useless_service WHERE scope=? AND category='record'"
        };
        run(
            &self.runtime,
            query(sql).bind(&self.scope).execute(&mut self.conn),
        )?;
        Ok(())
    }
    pub(super) fn page(
        &mut self,
        category: &str,
        after: &str,
    ) -> Result<Vec<(String, String)>, String> {
        let sql = if self.pg {
            "SELECT item,payload FROM useless_service WHERE scope=$1 AND category=$2 AND item>$3 ORDER BY item LIMIT 64"
        } else {
            "SELECT item,payload FROM useless_service WHERE scope=? AND category=? AND item>? ORDER BY item LIMIT 64"
        };
        run(
            &self.runtime,
            query(sql)
                .bind(&self.scope)
                .bind(category)
                .bind(after)
                .fetch_all(&mut self.conn),
        )?
        .into_iter()
        .map(|r| {
            Ok((
                r.try_get(0).map_err(|_| ERROR)?,
                r.try_get(1).map_err(|_| ERROR)?,
            ))
        })
        .collect()
    }
    pub(super) fn migrations(&mut self) -> Result<Vec<String>, String> {
        serde_json::from_str(
            &self
                .get("meta", "migrations")?
                .unwrap_or_else(|| "[]".into()),
        )
        .map_err(|_| ERROR.into())
    }
    pub(super) fn migrate(&mut self, spec: &Service) -> Result<(), String> {
        let prior = self.migrations()?;
        let changes = spec
            .migrations
            .iter()
            .map(|m| json!(m).to_string())
            .collect::<Vec<_>>();
        if !changes.starts_with(&prior) {
            return Err("migration_history_changed".into());
        }
        if changes == prior {
            return Ok(());
        }
        let mut after = String::new();
        loop {
            let page = self.page("record", &after)?;
            if page.is_empty() {
                break;
            }
            for (key, raw) in page {
                let mut data: Value =
                    serde_json::from_str(&raw).map_err(|_| "invalid_service_state")?;
                let row = data.as_object_mut().ok_or("invalid_service_state")?;
                for m in spec.migrations.iter().skip(prior.len()) {
                    row.insert(m.field.clone(), m.default.clone());
                }
                spec.check_state(&data)?;
                self.put("record", &key, &data.to_string())?;
                after = key;
            }
        }
        self.put("meta", "migrations", &json!(changes).to_string())
    }
}
