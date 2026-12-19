use rusqlite::{params, Connection, Result};
use serde::Serialize;
use std::path::Path;
use std::sync::Mutex;
use uuid::Uuid;

use crate::pricing::CostBreakdown;

pub struct Database {
    conn: Mutex<Connection>,
}

#[derive(Debug, Serialize)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub model: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
pub struct Message {
    pub id: i64,
    pub conversation_id: String,
    pub role: String,
    pub content: String,
    pub model: String,
    pub input_tokens: i64,
    pub cached_tokens: i64,
    pub output_tokens: i64,
    pub estimated_cost: f64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageSummary {
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_cost_usd: f64,
}

impl Database {
    pub fn open(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS conversations (
                id          TEXT PRIMARY KEY,
                title       TEXT NOT NULL,
                model       TEXT NOT NULL,
                created_at  DATETIME DEFAULT CURRENT_TIMESTAMP,
                updated_at  DATETIME DEFAULT CURRENT_TIMESTAMP
            );

            CREATE TABLE IF NOT EXISTS messages (
                id               INTEGER PRIMARY KEY AUTOINCREMENT,
                conversation_id  TEXT NOT NULL,
                role             TEXT NOT NULL,
                content          TEXT NOT NULL,
                model            TEXT NOT NULL,
                input_tokens     INTEGER DEFAULT 0,
                cached_tokens    INTEGER DEFAULT 0,
                output_tokens    INTEGER DEFAULT 0,
                estimated_cost   REAL DEFAULT 0.0,
                created_at       DATETIME DEFAULT CURRENT_TIMESTAMP,
                FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_messages_convo_id
                ON messages(conversation_id);
            CREATE INDEX IF NOT EXISTS idx_messages_created_at
                ON messages(created_at);
            ",
        )?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn create_conversation(&self, title: &str, model: &str) -> Result<Conversation> {
        let id = Uuid::new_v4().to_string();
        let conn = self.conn.lock().expect("db mutex poisoned");

        conn.execute(
            "INSERT INTO conversations (id, title, model) VALUES (?1, ?2, ?3)",
            params![id, title, model],
        )?;

        conn.query_row(
            "SELECT id, title, model, created_at, updated_at FROM conversations WHERE id = ?1",
            params![id],
            |row| {
                Ok(Conversation {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    model: row.get(2)?,
                    created_at: row.get(3)?,
                    updated_at: row.get(4)?,
                })
            },
        )
    }

    pub fn save_message(
        &self,
        conversation_id: &str,
        role: &str,
        content: &str,
        model: &str,
        usage: Option<&CostBreakdown>,
    ) -> Result<i64> {
        let (in_tok, cache_tok, out_tok, cost) = match usage {
            Some(u) => (u.input_tokens, u.cached_tokens, u.output_tokens, u.estimated_cost_usd),
            None => (0, 0, 0, 0.0),
        };

        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.execute(
            "
            INSERT INTO messages (
                conversation_id, role, content, model,
                input_tokens, cached_tokens, output_tokens, estimated_cost
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ",
            params![conversation_id, role, content, model, in_tok, cache_tok, out_tok, cost],
        )?;

        let msg_id = conn.last_insert_rowid();
        conn.execute(
            "UPDATE conversations SET updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
            params![conversation_id],
        )?;

        Ok(msg_id)
    }

    pub fn list_messages(&self, conversation_id: &str) -> Result<Vec<Message>> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        let mut stmt = conn.prepare(
            "
            SELECT id, conversation_id, role, content, model,
                   input_tokens, cached_tokens, output_tokens, estimated_cost, created_at
            FROM messages
            WHERE conversation_id = ?1
            ORDER BY id ASC
            ",
        )?;

        let rows = stmt.query_map(params![conversation_id], |row| {
            Ok(Message {
                id: row.get(0)?,
                conversation_id: row.get(1)?,
                role: row.get(2)?,
                content: row.get(3)?,
                model: row.get(4)?,
                input_tokens: row.get(5)?,
                cached_tokens: row.get(6)?,
                output_tokens: row.get(7)?,
                estimated_cost: row.get(8)?,
                created_at: row.get(9)?,
            })
        })?;

        rows.collect()
    }

    /// Totals for the current calendar month (UTC) to power the CostBadge footer.
    pub fn monthly_usage_summary(&self) -> Result<UsageSummary> {
        let conn = self.conn.lock().expect("db mutex poisoned");
        conn.query_row(
            "
            SELECT
                COALESCE(SUM(input_tokens), 0),
                COALESCE(SUM(output_tokens), 0),
                COALESCE(SUM(estimated_cost), 0.0)
            FROM messages
            WHERE strftime('%Y-%m', created_at) = strftime('%Y-%m', 'now')
            ",
            [],
            |row| {
                Ok(UsageSummary {
                    total_input_tokens: row.get(0)?,
                    total_output_tokens: row.get(1)?,
                    total_cost_usd: row.get(2)?,
                })
            },
        )
    }
}

