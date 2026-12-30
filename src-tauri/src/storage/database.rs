use std::path::Path;
use std::sync::Mutex;

use chrono::Local;
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::error::{AppError, AppResult};
use crate::storage::{RecordingRecord, ScreenshotRecord};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS recordings (
    id              TEXT PRIMARY KEY,
    filename        TEXT NOT NULL,
    file_path       TEXT NOT NULL,
    thumbnail_path  TEXT,
    duration        INTEGER DEFAULT 0,
    file_size       INTEGER DEFAULT 0,
    width           INTEGER DEFAULT 0,
    height          INTEGER DEFAULT 0,
    frame_rate      INTEGER DEFAULT 30,
    format          TEXT DEFAULT 'mp4',
    audio_enabled   INTEGER DEFAULT 0,
    audio_path      TEXT,
    created_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS settings (
    key         TEXT PRIMARY KEY,
    value       TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS screenshots (
    id              TEXT PRIMARY KEY,
    filename        TEXT NOT NULL,
    file_path       TEXT NOT NULL,
    thumbnail_path  TEXT,
    width           INTEGER DEFAULT 0,
    height          INTEGER DEFAULT 0,
    file_size       INTEGER DEFAULT 0,
    kind            TEXT DEFAULT 'screenshot',
    created_at      TEXT NOT NULL
);
"#;

/// SQLite backed storage for recording metadata and application settings.
pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        conn.execute_batch(SCHEMA)?;
        // Existing databases created before standalone audio export lack this column.
        let _ = conn.execute("ALTER TABLE recordings ADD COLUMN audio_path TEXT", []);
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn lock(&self) -> AppResult<std::sync::MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| AppError::msg("数据库连接已失效"))
    }

    pub fn list_recordings(&self) -> AppResult<Vec<RecordingRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, filename, file_path, thumbnail_path, duration, file_size, width, height, \
             frame_rate, format, audio_enabled, created_at, audio_path FROM recordings \
             ORDER BY created_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], row_to_record)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_recording(&self, id: &str) -> AppResult<Option<RecordingRecord>> {
        let conn = self.lock()?;
        let record = conn
            .query_row(
                "SELECT id, filename, file_path, thumbnail_path, duration, file_size, width, height, \
                 frame_rate, format, audio_enabled, created_at, audio_path FROM recordings WHERE id = ?1",
                params![id],
                row_to_record,
            )
            .optional()?;
        Ok(record)
    }

    pub fn insert_recording(&self, record: &RecordingRecord) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO recordings (id, filename, file_path, thumbnail_path, duration, file_size, \
             width, height, frame_rate, format, audio_enabled, created_at, audio_path) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                record.id,
                record.filename,
                record.file_path,
                record.thumbnail_path,
                record.duration as i64,
                record.file_size as i64,
                record.width as i64,
                record.height as i64,
                record.frame_rate as i64,
                record.format,
                if record.audio_enabled { 1i64 } else { 0i64 },
                record.created_at,
                record.audio_file_path,
            ],
        )?;
        Ok(())
    }

    pub fn delete_recording_row(&self, id: &str) -> AppResult<Option<RecordingRecord>> {
        let record = self.get_recording(id)?;
        if record.is_some() {
            let conn = self.lock()?;
            conn.execute("DELETE FROM recordings WHERE id = ?1", params![id])?;
        }
        Ok(record)
    }

    pub fn update_recording_file(&self, id: &str, filename: &str, file_path: &str) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE recordings SET filename = ?2, file_path = ?3 WHERE id = ?1",
            params![id, filename, file_path],
        )?;
        Ok(())
    }

    pub fn update_recording_audio_path(&self, id: &str, audio_path: Option<&str>) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE recordings SET audio_path = ?2 WHERE id = ?1",
            params![id, audio_path],
        )?;
        Ok(())
    }


    pub fn list_screenshots(&self) -> AppResult<Vec<ScreenshotRecord>> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, filename, file_path, thumbnail_path, width, height, file_size, kind, created_at \
             FROM screenshots ORDER BY created_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], row_to_screenshot)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_screenshot(&self, id: &str) -> AppResult<Option<ScreenshotRecord>> {
        let conn = self.lock()?;
        let record = conn
            .query_row(
                "SELECT id, filename, file_path, thumbnail_path, width, height, file_size, kind, created_at \
                 FROM screenshots WHERE id = ?1",
                params![id],
                row_to_screenshot,
            )
            .optional()?;
        Ok(record)
    }

    pub fn insert_screenshot(&self, record: &ScreenshotRecord) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO screenshots (id, filename, file_path, thumbnail_path, width, height, file_size, kind, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                record.id,
                record.filename,
                record.file_path,
                record.thumbnail_path,
                record.width as i64,
                record.height as i64,
                record.file_size as i64,
                record.kind,
                record.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn update_screenshot_meta(
        &self,
        id: &str,
        width: u32,
        height: u32,
        file_size: u64,
        thumbnail_path: Option<&str>,
    ) -> AppResult<()> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE screenshots SET width = ?2, height = ?3, file_size = ?4, thumbnail_path = ?5 WHERE id = ?1",
            params![id, width as i64, height as i64, file_size as i64, thumbnail_path],
        )?;
        Ok(())
    }

    pub fn delete_screenshot_row(&self, id: &str) -> AppResult<Option<ScreenshotRecord>> {
        let record = self.get_screenshot(id)?;
        if record.is_some() {
            let conn = self.lock()?;
            conn.execute("DELETE FROM screenshots WHERE id = ?1", params![id])?;
        }
        Ok(record)
    }

    pub fn get_setting(&self, key: &str) -> AppResult<Option<String>> {
        let conn = self.lock()?;
        let value = conn
            .query_row("SELECT value FROM settings WHERE key = ?1", params![key], |row| row.get::<_, String>(0))
            .optional()?;
        Ok(value)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> AppResult<()> {
        let conn = self.lock()?;
        let now = Local::now().to_rfc3339();
        conn.execute(
            "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![key, value, now],
        )?;
        Ok(())
    }
}


fn row_to_screenshot(row: &Row<'_>) -> rusqlite::Result<ScreenshotRecord> {
    Ok(ScreenshotRecord {
        id: row.get(0)?,
        filename: row.get(1)?,
        file_path: row.get(2)?,
        thumbnail_path: row.get(3)?,
        width: row.get::<_, i64>(4)?.max(0) as u32,
        height: row.get::<_, i64>(5)?.max(0) as u32,
        file_size: row.get::<_, i64>(6)?.max(0) as u64,
        kind: row.get(7)?,
        created_at: row.get(8)?,
    })
}

fn row_to_record(row: &Row<'_>) -> rusqlite::Result<RecordingRecord> {
    let audio_enabled: i64 = row.get(10)?;
    let file_size: i64 = row.get(5)?;
    let duration: i64 = row.get(4)?;
    Ok(RecordingRecord {
        id: row.get(0)?,
        filename: row.get(1)?,
        file_path: row.get(2)?,
        thumbnail_path: row.get(3)?,
        duration: duration.max(0) as u32,
        file_size: file_size.max(0) as u64,
        width: row.get::<_, i64>(6)?.max(0) as u32,
        height: row.get::<_, i64>(7)?.max(0) as u32,
        frame_rate: row.get::<_, i64>(8)?.max(0) as u32,
        format: row.get(9)?,
        audio_enabled: audio_enabled != 0,
        created_at: row.get(11)?,
        audio_file_path: row.get(12)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db_path(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("aurorec-test-{}-{}", name, uuid::Uuid::new_v4()));
        dir.join("test.db")
    }

    fn sample_record(id: &str) -> RecordingRecord {
        RecordingRecord {
            id: id.to_string(),
            filename: "2026-12-15_21-30-00_全屏.mp4".to_string(),
            file_path: format!("C:/Videos/AuroRec/{id}.mp4"),
            thumbnail_path: None,
            duration: 42,
            file_size: 12_345_678,
            width: 1920,
            height: 1080,
            frame_rate: 30,
            format: "mp4".to_string(),
            audio_enabled: true,
            audio_file_path: None,
            created_at: "2026-12-15T21:30:00+08:00".to_string(),
        }
    }

    #[test]
    fn recording_crud_roundtrip() {
        let path = temp_db_path("crud");
        let db = Database::open(&path).unwrap();
        assert!(db.list_recordings().unwrap().is_empty());

        let record = sample_record("rec-1");
        db.insert_recording(&record).unwrap();
        let loaded = db.get_recording("rec-1").unwrap().unwrap();
        assert_eq!(loaded, record);
        assert_eq!(db.list_recordings().unwrap().len(), 1);

        db.update_recording_file("rec-1", "renamed.mp4", "C:/Videos/AuroRec/renamed.mp4").unwrap();
        let renamed = db.get_recording("rec-1").unwrap().unwrap();
        assert_eq!(renamed.filename, "renamed.mp4");
        assert_eq!(renamed.file_path, "C:/Videos/AuroRec/renamed.mp4");

        let removed = db.delete_recording_row("rec-1").unwrap().unwrap();
        assert_eq!(removed.id, "rec-1");
        assert!(db.get_recording("rec-1").unwrap().is_none());

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn screenshot_crud_roundtrip() {
        let path = temp_db_path("shots");
        let db = Database::open(&path).unwrap();
        let record = ScreenshotRecord {
            id: "shot-1".into(),
            filename: "2026-12-16_22-00-00_截图.png".into(),
            file_path: "C:/Pictures/AuroRec/Screenshots/a.png".into(),
            thumbnail_path: Some("C:/thumb/a.jpg".into()),
            width: 1920,
            height: 1080,
            file_size: 123456,
            kind: "screenshot".into(),
            created_at: "2026-12-16T22:00:00+08:00".into(),
        };
        db.insert_screenshot(&record).unwrap();
        assert_eq!(db.get_screenshot("shot-1").unwrap().unwrap(), record);
        assert_eq!(db.list_screenshots().unwrap().len(), 1);
        db.update_screenshot_meta("shot-1", 100, 200, 99, None).unwrap();
        let updated = db.get_screenshot("shot-1").unwrap().unwrap();
        assert_eq!((updated.width, updated.height, updated.file_size), (100, 200, 99));
        assert!(db.delete_screenshot_row("shot-1").unwrap().is_some());
        assert!(db.list_screenshots().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn settings_kv_roundtrip() {
        let path = temp_db_path("settings");
        let db = Database::open(&path).unwrap();
        assert!(db.get_setting("app_settings").unwrap().is_none());
        db.set_setting("app_settings", "{\"theme\":\"dark\"}").unwrap();
        db.set_setting("app_settings", "{\"theme\":\"light\"}").unwrap();
        assert_eq!(db.get_setting("app_settings").unwrap().unwrap(), "{\"theme\":\"light\"}");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
