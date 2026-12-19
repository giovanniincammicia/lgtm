use std::{fs, path::Path};

use rusqlite::{Connection, OptionalExtension};

/// Forward-only; never edit a shipped entry, only append. `user_version` = entries applied.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_settings.sql"),
    include_str!("../migrations/0002_projects.sql"),
    include_str!("../migrations/0003_repos.sql"),
    include_str!("../migrations/0004_clones.sql"),
    include_str!("../migrations/0005_prs.sql"),
    include_str!("../migrations/0006_viewed_marks.sql"),
    include_str!("../migrations/0007_reviews.sql"),
    include_str!("../migrations/0008_review_deleted.sql"),
    include_str!("../migrations/0009_run_queue.sql"),
    include_str!("../migrations/0010_run_visibility.sql"),
    include_str!("../migrations/0011_triage_labels.sql"),
    include_str!("../migrations/0012_post_drafts.sql"),
    include_str!("../migrations/0013_threads.sql"),
    include_str!("../migrations/0014_auto_review.sql"),
    include_str!("../migrations/0015_issue_drafts.sql"),
    include_str!("../migrations/0016_thread_durability.sql"),
    include_str!("../migrations/0017_comment_draft_scope.sql"),
    include_str!("../migrations/0018_untracked_repos.sql"),
    include_str!("../migrations/0019_diagram_before.sql"),
    include_str!("../migrations/0020_lanes.sql"),
    include_str!("../migrations/0021_repo_setup.sql"),
];

/// (id, owner/name, project id, auto-review, first seen, linked clone path).
pub type RepoRow = (i64, String, Option<i64>, bool, String, Option<String>);

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(data_dir: &Path) -> Result<Store, String> {
        fs::create_dir_all(data_dir).map_err(|e| format!("create {}: {e}", data_dir.display()))?;
        let db = data_dir.join("lgtm.db");
        let bak = data_dir.join("lgtm.db.bak");
        let existed = db.exists();

        let mut conn = Connection::open(&db).map_err(err)?;
        conn.pragma_update(None, "secure_delete", "ON").map_err(err)?;
        conn.pragma_update(None, "foreign_keys", "ON").map_err(err)?;
        let version = conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0)).map_err(err)? as usize;
        if version > MIGRATIONS.len() {
            return Err(format!("database is from a newer version (schema {version})"));
        }

        if version == MIGRATIONS.len() {
            if bak.exists() {
                fs::remove_file(&bak).map_err(|e| format!("remove {}: {e}", bak.display()))?;
            }
        } else {
            if existed {
                // No writer is open yet, so a file copy is a consistent snapshot.
                fs::copy(&db, &bak).map_err(|e| format!("back up database: {e}"))?;
            }
            for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
                let tx = conn.transaction().map_err(err)?;
                tx.execute_batch(sql).map_err(|e| format!("migration {}: {e}", i + 1))?;
                tx.pragma_update(None, "user_version", (i + 1) as i64).map_err(err)?;
                tx.commit().map_err(err)?;
            }
        }
        Ok(Store { conn })
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>, String> {
        self.conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .map_err(err)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                [key, value],
            )
            .map(drop)
            .map_err(err)
    }

    /// (id, name, account).
    pub fn projects(&self) -> Result<Vec<(i64, String, String)>, String> {
        let mut stmt = self.conn.prepare("SELECT id, name, account FROM projects ORDER BY name").map_err(err)?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    pub fn create_project(&self, name: &str, account: &str) -> Result<i64, String> {
        self.conn
            .execute("INSERT INTO projects (name, account) VALUES (?1, ?2)", [name, account])
            .map_err(unique_name)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn rename_project(&self, id: i64, name: &str) -> Result<(), String> {
        self.update_project("UPDATE projects SET name = ?2 WHERE id = ?1", id, name)
    }

    pub fn set_project_account(&self, id: i64, account: &str) -> Result<(), String> {
        self.update_project("UPDATE projects SET account = ?2 WHERE id = ?1", id, account)
    }

    pub fn delete_project(&self, id: i64) -> Result<(), String> {
        self.conn.execute("DELETE FROM projects WHERE id = ?1", [id]).map(drop).map_err(err)
    }

    pub fn repos(&self) -> Result<Vec<RepoRow>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name, project_id, auto_review, first_seen, clone_path FROM repos ORDER BY name")
            .map_err(err)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            .map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    pub fn project_account(&self, id: i64) -> Result<String, String> {
        self.conn
            .query_row("SELECT account FROM projects WHERE id = ?1", [id], |r| r.get(0))
            .optional()
            .map_err(err)?
            .ok_or_else(|| format!("no project {id}"))
    }

    pub fn put_repo(&self, name: &str, project: Option<i64>, first_seen: &str) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO repos (name, project_id, first_seen, auto_review) VALUES (?1, ?2, ?3, 0)
                 ON CONFLICT (name) DO UPDATE SET name = excluded.name, project_id = excluded.project_id",
                rusqlite::params![name, project, first_seen],
            )
            .map_err(err)?;
        self.conn.execute("DELETE FROM untracked_repos WHERE name = ?1", [name]).map(drop).map_err(err)
    }

    /// Its PRs' Reviews are not deleted.
    pub fn untrack_repo(&mut self, name: &str) -> Result<(), String> {
        let tx = self.conn.transaction().map_err(err)?;
        tx.execute("DELETE FROM repos WHERE name = ?1", [name]).map_err(err)?;
        tx.execute("INSERT OR IGNORE INTO untracked_repos (name) VALUES (?1)", [name]).map_err(err)?;
        tx.commit().map_err(err)
    }

    pub fn untracked(&self, name: &str) -> Result<bool, String> {
        self.conn
            .query_row("SELECT 1 FROM untracked_repos WHERE name = ?1", [name], |_| Ok(()))
            .optional()
            .map(|r| r.is_some())
            .map_err(err)
    }

    pub fn set_up(&self, name: &str) -> Result<(), String> {
        self.conn.execute("INSERT OR IGNORE INTO repos_set_up (name) VALUES (?1)", [name]).map(drop).map_err(err)
    }

    pub fn not_set_up(&self) -> Result<Vec<String>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT name FROM repos WHERE name NOT IN (SELECT name FROM repos_set_up) ORDER BY name")
            .map_err(err)?;
        let rows = stmt.query_map([], |r| r.get(0)).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    pub fn project_lanes(&self, id: i64) -> Result<Option<String>, String> {
        self.conn
            .query_row("SELECT lanes FROM projects WHERE id = ?1", [id], |r| r.get(0))
            .optional()
            .map_err(err)?
            .ok_or_else(|| format!("no project {id}"))
    }

    pub fn set_project_lanes(&self, id: i64, json: Option<&str>) -> Result<(), String> {
        match self.conn.execute("UPDATE projects SET lanes = ?2 WHERE id = ?1", rusqlite::params![id, json]).map_err(err)? {
            0 => Err(format!("no project {id}")),
            _ => Ok(()),
        }
    }

    pub fn set_clone(&self, name: &str, path: &str) -> Result<(), String> {
        match self.conn.execute("UPDATE repos SET clone_path = ?2 WHERE name = ?1", [name, path]).map_err(err)? {
            0 => Err(format!("no repo {name}")),
            _ => Ok(()),
        }
    }

    pub fn save_inbox(&mut self, prs: &[(String, String, String, String)], now: &str) -> Result<(), String> {
        let tx = self.conn.transaction().map_err(err)?;
        tx.execute("UPDATE prs SET in_inbox = 0", []).map_err(err)?;
        for (id, account, repo, data) in prs {
            if tx.query_row("SELECT 1 FROM untracked_repos WHERE name = ?1", [repo], |_| Ok(())).optional().map_err(err)?.is_some()
            {
                continue;
            }
            tx.execute(
                "INSERT INTO prs (id, account, data, first_seen) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (id) DO UPDATE SET account = excluded.account, data = excluded.data, in_inbox = 1",
                [id, account, data, now],
            )
            .map_err(err)?;
            tx.execute(
                "INSERT INTO repos (name, first_seen, auto_review) VALUES (?1, ?2, 0) ON CONFLICT (name) DO NOTHING",
                [repo, now],
            )
                .map_err(err)?;
        }
        tx.execute(
            "DELETE FROM repos WHERE project_id IS NULL AND clone_path IS NULL AND name NOT IN
             (SELECT json_extract(data, '$.repository.nameWithOwner') FROM prs WHERE in_inbox = 1)",
            [],
        )
        .map_err(err)?;
        tx.execute(
            "INSERT INTO settings (key, value) VALUES ('inbox_polled_at', ?1)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [now],
        )
        .map_err(err)?;
        tx.commit().map_err(err)
    }

    pub fn inbox(&self) -> Result<Vec<String>, String> {
        let mut stmt = self.conn.prepare("SELECT data FROM prs WHERE in_inbox = 1").map_err(err)?;
        let rows = stmt.query_map([], |r| r.get(0)).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    pub fn pr(&self, id: &str) -> Result<Option<String>, String> {
        self.conn.query_row("SELECT data FROM prs WHERE id = ?1", [id], |r| r.get(0)).optional().map_err(err)
    }

    pub fn left_inbox(&self) -> Result<Vec<(String, String, String)>, String> {
        let mut stmt = self.conn.prepare("SELECT id, account, data FROM prs WHERE in_inbox = 0").map_err(err)?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    pub fn delete_pr(&self, id: &str) -> Result<(), String> {
        self.conn.execute("DELETE FROM prs WHERE id = ?1", [id]).map(drop).map_err(err)
    }

    pub fn viewed_files(&self, pr: &str, head: &str) -> Result<Vec<String>, String> {
        let mut stmt =
            self.conn.prepare("SELECT file FROM viewed_marks WHERE pr_id = ?1 AND head = ?2 ORDER BY file").map_err(err)?;
        let rows = stmt.query_map([pr, head], |r| r.get(0)).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)
    }

    pub fn set_viewed(&mut self, pr: &str, head: &str, file: &str, viewed: bool) -> Result<(), String> {
        let tx = self.conn.transaction().map_err(err)?;
        tx.execute("DELETE FROM viewed_marks WHERE pr_id = ?1 AND (head <> ?2 OR file = ?3)", [pr, head, file])
            .map_err(err)?;
        if viewed {
            tx.execute("INSERT INTO viewed_marks (pr_id, file, head) VALUES (?1, ?2, ?3)", [pr, file, head])
                .map_err(err)?;
        }
        tx.commit().map_err(err)
    }

    fn update_project(&self, sql: &str, id: i64, value: &str) -> Result<(), String> {
        match self.conn.execute(sql, rusqlite::params![id, value]).map_err(unique_name)? {
            0 => Err(format!("no project {id}")),
            _ => Ok(()),
        }
    }
}

fn unique_name(e: rusqlite::Error) -> String {
    match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::ConstraintViolation) => "a project with that name already exists".into(),
        _ => err(e),
    }
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}
