use anyhow::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Mutex;

pub const WIDGET_IDS: [&str; 5] = ["music", "room", "events", "birthdays", "members"];

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct GroupRow {
    pub name: String,
    pub resource: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize, PartialEq)]
pub struct WidgetCfg {
    pub id: String,
    pub visible: bool,
    pub order: i64,
}

pub struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Store> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("panel.db");
        let conn = Connection::open(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS kv (k TEXT PRIMARY KEY, v TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS groups (name TEXT PRIMARY KEY, resource TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS members (email TEXT NOT NULL, grp TEXT NOT NULL, PRIMARY KEY (email, grp));
             CREATE TABLE IF NOT EXISTS widgets (id TEXT PRIMARY KEY, visible INTEGER NOT NULL, ord INTEGER NOT NULL);",
        )?;
        Ok(Store { conn: Mutex::new(conn) })
    }

    pub fn kv_get(&self, k: &str) -> Option<String> {
        let c = self.conn.lock().unwrap();
        c.query_row("SELECT v FROM kv WHERE k=?1", [k], |r| r.get(0)).ok()
    }

    pub fn kv_set(&self, k: &str, v: &str) -> Result<()> {
        self.conn.lock().unwrap().execute(
            "INSERT INTO kv(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
            params![k, v],
        )?;
        Ok(())
    }

    pub fn kv_del(&self, k: &str) -> Result<()> {
        self.conn.lock().unwrap().execute("DELETE FROM kv WHERE k=?1", [k])?;
        Ok(())
    }

    /// Inserta grupos nuevos (desactivados) y conserva `enabled` de los existentes.
    pub fn upsert_groups(&self, gs: &[GroupRow]) -> Result<()> {
        let c = self.conn.lock().unwrap();
        for g in gs {
            c.execute(
                "INSERT INTO groups(name,resource,enabled) VALUES(?1,?2,0)
                 ON CONFLICT(name) DO UPDATE SET resource=excluded.resource",
                params![g.name, g.resource],
            )?;
        }
        Ok(())
    }

    pub fn set_group_enabled(&self, name: &str, enabled: bool) -> Result<bool> {
        let n = self.conn.lock().unwrap().execute("UPDATE groups SET enabled=?2 WHERE name=?1", params![name, enabled])?;
        Ok(n > 0)
    }

    pub fn groups(&self) -> Result<Vec<GroupRow>> {
        let c = self.conn.lock().unwrap();
        let mut st = c.prepare("SELECT name,resource,enabled FROM groups ORDER BY name")?;
        let rows = st
            .query_map([], |r| Ok(GroupRow { name: r.get(0)?, resource: r.get(1)?, enabled: r.get::<_, i64>(2)? != 0 }))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Reemplaza todos los miembros. Correos en minúsculas.
    pub fn replace_members(&self, ms: &[(String, String)]) -> Result<()> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        tx.execute("DELETE FROM members", [])?;
        for (email, grp) in ms {
            tx.execute("INSERT OR IGNORE INTO members(email,grp) VALUES(?1,?2)", params![email.to_lowercase(), grp])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn is_member_enabled(&self, email: &str) -> bool {
        let c = self.conn.lock().unwrap();
        c.query_row(
            "SELECT 1 FROM members m JOIN groups g ON g.name=m.grp WHERE m.email=?1 AND g.enabled=1 LIMIT 1",
            [email.to_lowercase()],
            |_| Ok(()),
        )
        .is_ok()
    }

    /// Widgets guardados primero (por orden) y los que falten, visibles, al final.
    pub fn widgets(&self) -> Result<Vec<WidgetCfg>> {
        let c = self.conn.lock().unwrap();
        let mut st = c.prepare("SELECT id,visible,ord FROM widgets ORDER BY ord")?;
        let mut out: Vec<WidgetCfg> = st
            .query_map([], |r| Ok(WidgetCfg { id: r.get(0)?, visible: r.get::<_, i64>(1)? != 0, order: r.get(2)? }))?
            .collect::<Result<_, _>>()?;
        let mut next = out.iter().map(|w| w.order + 1).max().unwrap_or(0);
        for id in WIDGET_IDS {
            if !out.iter().any(|w| w.id == id) {
                out.push(WidgetCfg { id: id.into(), visible: true, order: next });
                next += 1;
            }
        }
        Ok(out)
    }

    pub fn set_widgets(&self, ws: &[WidgetCfg]) -> Result<()> {
        let mut c = self.conn.lock().unwrap();
        let tx = c.transaction()?;
        tx.execute("DELETE FROM widgets", [])?;
        for w in ws.iter().filter(|w| WIDGET_IDS.contains(&w.id.as_str())) {
            tx.execute("INSERT INTO widgets(id,visible,ord) VALUES(?1,?2,?3)", params![w.id, w.visible, w.order])?;
        }
        tx.commit()?;
        Ok(())
    }
}
