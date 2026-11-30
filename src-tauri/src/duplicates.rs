// src-tauri/src/duplicates.rs
//! The duplicate-upload warning: before a file is uploaded, its content fingerprint (SHA-256) is
//! looked up among the attachments already stored, and the places it is already used are named.
//! Nothing is merged: an upload the user confirms is stored as its own copy, as before.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::{collections::HashSet, path::Path};
use crate::services::{storage_path, AppError};

/// One place where the same file is already stored.
#[derive(Debug, Serialize, PartialEq)]
pub struct DuplicateMatch {
    /// «موظف» or «الوارد» / «الصادر».
    pub section: String,
    /// The employee's name, or the archive entry's title (with its number).
    pub owner: String,
    /// Which document of the employee or entry, e.g. «البطاقة الوطنية (الوجه الأمامي)».
    pub document: String,
    /// When the stored copy was uploaded (`YYYY-MM-DD HH:MM:SS`, UTC as SQLite keeps it).
    pub uploaded_at: Option<String>,
}

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1", [name], |_| Ok(())).is_ok()
}

/// Records the fingerprint of a file the program has just stored. Best effort: a missing hash
/// only means that file is not pointed out later, so a failure never fails the upload.
pub fn remember(conn: &Connection, relative: &str, full_path: &Path) {
    if !table_exists(conn, "file_hashes") { return; }
    let Ok(sha) = crate::integrity::sha256_file(full_path) else { return };
    conn.execute(
        "INSERT OR REPLACE INTO file_hashes(stored_path,sha256,hashed_at) VALUES(?1,?2,datetime('now'))",
        params![relative, sha],
    ).ok();
}

/// Every stored path the attachment metadata refers to (the stored file and a scan's original).
fn referenced_paths(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT stored_path FROM document_metadata
         UNION SELECT original_path FROM document_metadata WHERE original_path IS NOT NULL AND original_path<>''
         UNION SELECT processed_path FROM document_metadata WHERE processed_path IS NOT NULL AND processed_path<>''",
    )?;
    let paths = stmt.query_map([], |r| r.get(0))?.collect();
    paths
}

/// Fills in the fingerprints of attachments stored before this feature (and of files that came
/// back with a restored backup), and forgets those of deleted attachments. Runs in the background
/// after startup; returns how many files were hashed.
pub fn backfill(conn: &Connection) -> usize {
    if !table_exists(conn, "file_hashes") || !table_exists(conn, "document_metadata") { return 0; }
    let Ok(paths) = referenced_paths(conn) else { return 0 };
    let known: HashSet<String> = conn
        .prepare("SELECT stored_path FROM file_hashes")
        .and_then(|mut stmt| stmt.query_map([], |r| r.get(0))?.collect())
        .unwrap_or_default();
    let root = storage_path(conn);
    let mut count = 0;
    // Files are read outside any transaction; their hashes are then written a few hundred at a
    // time in one short transaction each, not one commit (one disk flush) per file, so a first
    // pass over thousands of attachments neither takes minutes nor keeps the database busy.
    let mut pending: Vec<(String, String)> = Vec::new();
    let flush = |pending: &mut Vec<(String, String)>| -> usize {
        if pending.is_empty() { return 0; }
        let written = (|| -> rusqlite::Result<usize> {
            let tx = conn.unchecked_transaction()?;
            let mut written = 0;
            {
                let mut insert = tx.prepare_cached("INSERT OR IGNORE INTO file_hashes(stored_path,sha256) VALUES(?1,?2)")?;
                for (relative, sha) in pending.iter() { written += insert.execute(params![relative, sha])?; }
            }
            tx.commit()?;
            Ok(written)
        })().unwrap_or(0);
        pending.clear();
        written
    };
    for relative in paths {
        if known.contains(&relative) { continue; }
        let Ok(safe) = crate::files::safe_relative_path(&relative) else { continue };
        let full = root.join(safe);
        if !full.is_file() { continue; }
        let Ok(sha) = crate::integrity::sha256_file(&full) else { continue };
        pending.push((relative, sha));
        if pending.len() >= 500 { count += flush(&mut pending); }
    }
    count += flush(&mut pending);
    conn.execute(
        "DELETE FROM file_hashes WHERE stored_path NOT IN (SELECT stored_path FROM document_metadata)
           AND stored_path NOT IN (SELECT original_path FROM document_metadata WHERE original_path IS NOT NULL)
           AND stored_path NOT IN (SELECT processed_path FROM document_metadata WHERE processed_path IS NOT NULL)",
        [],
    ).ok();
    count
}

/// The places where a file with the same content as `source_path` is already stored. Files no
/// longer in use (deleted, replaced) are left out.
pub fn find(conn: &Connection, source_path: &str) -> Result<Vec<DuplicateMatch>, AppError> {
    if !table_exists(conn, "file_hashes") { return Ok(Vec::new()); }
    let sha = crate::integrity::sha256_file(Path::new(source_path))
        .map_err(|_| AppError::Validation("The selected file could not be read".into()))?;
    let paths: Vec<String> = conn
        .prepare("SELECT stored_path FROM file_hashes WHERE sha256=?1 ORDER BY stored_path")?
        .query_map([&sha], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let root = storage_path(conn);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in paths {
        // A scan's original or processed copy stands for the attachment that is shown.
        let Some((shown, uploaded_at)) = conn.query_row(
            "SELECT stored_path, created_at FROM document_metadata
             WHERE stored_path=?1 OR original_path=?1 OR processed_path=?1 LIMIT 1",
            [&path], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        ).optional()? else { continue };
        if !seen.insert(shown.clone()) { continue; }
        let Ok(safe) = crate::files::safe_relative_path(&path) else { continue };
        if !root.join(safe).is_file() { continue; }
        if let Some((section, owner, document)) = describe(conn, &shown)? {
            out.push(DuplicateMatch { section, owner, document, uploaded_at });
        }
    }
    Ok(out)
}

fn side_label(column: &str) -> &'static str {
    if column.contains("front") { " (الوجه الأمامي)" } else if column.contains("back") { " (الوجه الخلفي)" } else { "" }
}

fn employee_name(conn: &Connection, id: i64) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT full_name FROM employees WHERE id=?1", [id], |r| r.get::<_, Option<String>>(0))
        .optional().map(|name| name.flatten().filter(|n| !n.trim().is_empty()).or(Some(format!("موظف رقم {id}"))))
}

fn ordinal_name(name: Option<String>, fallback: &str, index: i64) -> String {
    match name.filter(|n| !n.trim().is_empty()) {
        Some(name) => format!("{fallback} «{}»", name.trim()),
        None => format!("{fallback} {}", index + 1),
    }
}

/// Where a stored attachment is used: (section, owner, document). None when nothing refers to it
/// any more.
fn describe(conn: &Connection, path: &str) -> rusqlite::Result<Option<(String, String, String)>> {
    const EMPLOYEE_COLUMNS: &[(&str, &str)] = &[
        ("photo_path", "الصورة الشخصية"),
        ("civil_id_front_path", "البطاقة الوطنية"), ("civil_id_back_path", "البطاقة الوطنية"),
        ("residence_card_front_path", "بطاقة السكن"), ("residence_card_back_path", "بطاقة السكن"),
        ("airport_badge_front_path", "باج دخول المطار"), ("airport_badge_back_path", "باج دخول المطار"),
        ("ministry_badge_front_path", "هوية وزارة النقل"), ("ministry_badge_back_path", "هوية وزارة النقل"),
    ];
    let employee = "موظف".to_string();
    for (column, label) in EMPLOYEE_COLUMNS {
        let id: Option<i64> = conn.query_row(
            &format!("SELECT id FROM employees WHERE {column}=?1 LIMIT 1"), [path], |r| r.get(0)).optional()?;
        if let Some(id) = id {
            let Some(name) = employee_name(conn, id)? else { continue };
            return Ok(Some((employee, name, format!("{label}{}", side_label(column)))));
        }
    }
    let attachment: Option<(i64, String)> = conn.query_row(
        "SELECT employee_id, kind FROM employee_attachments WHERE file_path=?1 LIMIT 1", [path],
        |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    if let Some((id, kind)) = attachment {
        if let Some(name) = employee_name(conn, id)? {
            let label = match kind.as_str() {
                "passport" => "جواز السفر",
                "ration_card" => "البطاقة التموينية",
                _ => "المرفقات",
            };
            return Ok(Some((employee, name, label.into())));
        }
    }
    for (table, owner_label) in [("employee_spouses", "البطاقة الوطنية للزوج/الزوجة"), ("employee_family_members", "البطاقة الوطنية لفرد الأسرة")] {
        for column in ["national_card_front_path", "national_card_back_path"] {
            let row: Option<(i64, i64, Option<String>)> = conn.query_row(
                &format!("SELECT employee_id, sort_order, name FROM {table} WHERE {column}=?1 LIMIT 1"), [path],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
            if let Some((id, index, member)) = row {
                if let Some(name) = employee_name(conn, id)? {
                    return Ok(Some((employee, name, format!("{}{}", ordinal_name(member, owner_label, index), side_label(column)))));
                }
            }
        }
    }
    for column in ["annual_front_path", "annual_back_path"] {
        let row: Option<(i64, i64, Option<String>)> = conn.query_row(
            &format!("SELECT employee_id, sort_order, plate FROM employee_vehicles WHERE {column}=?1 LIMIT 1"), [path],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
        if let Some((id, index, plate)) = row {
            if let Some(name) = employee_name(conn, id)? {
                return Ok(Some((employee, name, format!("{}{}", ordinal_name(plate, "سنوية المركبة", index), side_label(column)))));
            }
        }
    }
    for (attachments, docs, key, section) in [
        ("general_doc_attachments", "general_docs", "general_doc_id", "الوارد"),
        ("outgoing_doc_attachments", "outgoing_docs", "outgoing_doc_id", "الصادر"),
    ] {
        let row: Option<(String, Option<String>, Option<String>)> = conn.query_row(
            &format!("SELECT d.title, d.doc_number, d.issue_date FROM {attachments} a JOIN {docs} d ON d.id=a.{key} WHERE a.file_path=?1 LIMIT 1"),
            [path], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
        if let Some((title, number, date)) = row {
            return Ok(Some((section.into(), title, archive_reference(number, date))));
        }
    }
    let legacy: Option<(String, Option<String>, Option<String>)> = conn.query_row(
        "SELECT title, doc_number, issue_date FROM general_docs WHERE file_path=?1 LIMIT 1", [path],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
    if let Some((title, number, date)) = legacy {
        return Ok(Some(("الوارد".into(), title, archive_reference(number, date))));
    }
    Ok(None)
}

fn archive_reference(number: Option<String>, date: Option<String>) -> String {
    let number = number.filter(|n| !n.trim().is_empty());
    // 2026-10-02 → 2026/10/2, the program's date format (`formatDate` in utils.js).
    let date = date.filter(|d| !d.trim().is_empty()).map(|d| {
        let parts: Vec<&str> = d.trim().splitn(3, '-').collect();
        match parts.as_slice() {
            [y, m, day] if y.len() == 4 => format!("{y}/{}/{}", m.trim_start_matches('0'), day.get(..2).unwrap_or(day).trim_start_matches('0')),
            _ => d.trim().to_string(),
        }
    });
    match (number, date) {
        (Some(n), Some(d)) => format!("كتاب العدد {} في {}", n.trim(), d.trim()),
        (Some(n), None) => format!("كتاب العدد {}", n.trim()),
        (None, Some(d)) => format!("كتاب بتاريخ {}", d.trim()),
        (None, None) => "مرفق كتاب".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        crate::services::TEST_STORAGE_ROOT.with(|root| *root.borrow_mut() = Some(dir.path().to_path_buf()));
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate_for_tests(&conn);
        (dir, conn)
    }

    fn store(dir: &Path, conn: &Connection, relative: &str, bytes: &[u8]) {
        let full = dir.join(relative);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(&full, bytes).unwrap();
        conn.execute("INSERT INTO document_metadata(stored_path,original_name,mime_type,size_bytes,created_at) VALUES(?1,'x.pdf','application/pdf',?2,'2026-11-01 09:30:00')",
            params![relative, bytes.len() as i64]).unwrap();
    }

    fn source(dir: &Path, bytes: &[u8]) -> String {
        let path = dir.join("incoming.pdf");
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn names_the_employee_document_and_the_archive_entry_holding_the_same_file() {
        let (dir, conn) = setup();
        conn.execute("INSERT INTO employees(id,full_name,civil_id_front_path) VALUES(7,'علي حسن','Files/Employees/7/Documents/NationalCard/a.pdf')", []).unwrap();
        store(dir.path(), &conn, "Files/Employees/7/Documents/NationalCard/a.pdf", b"%PDF-1.7 card");
        conn.execute("INSERT INTO general_docs(id,title,doc_number,issue_date) VALUES(3,'أمر إداري','15','2026-10-02')", []).unwrap();
        conn.execute("INSERT INTO general_doc_attachments(general_doc_id,file_path) VALUES(3,'Files/GeneralDocs/3/b.pdf')", []).unwrap();
        store(dir.path(), &conn, "Files/GeneralDocs/3/b.pdf", b"%PDF-1.7 card");
        store(dir.path(), &conn, "Files/GeneralDocs/3/other.pdf", b"%PDF-1.7 other");

        assert_eq!(backfill(&conn), 3);
        assert_eq!(backfill(&conn), 0, "already hashed files are not read again");
        let found = find(&conn, &source(dir.path(), b"%PDF-1.7 card")).unwrap();
        assert_eq!(found, vec![
            DuplicateMatch { section: "موظف".into(), owner: "علي حسن".into(), document: "البطاقة الوطنية (الوجه الأمامي)".into(), uploaded_at: Some("2026-11-01 09:30:00".into()) },
            DuplicateMatch { section: "الوارد".into(), owner: "أمر إداري".into(), document: "كتاب العدد 15 في 2026/10/2".into(), uploaded_at: Some("2026-11-01 09:30:00".into()) },
        ]);
        assert!(find(&conn, &source(dir.path(), b"%PDF-1.7 new")).unwrap().is_empty());
        crate::services::TEST_STORAGE_ROOT.with(|root| *root.borrow_mut() = None);
    }

    #[test]
    fn an_upload_is_fingerprinted_at_once_and_found_for_the_next_one() {
        let (dir, conn) = setup();
        conn.execute("INSERT INTO employees(id,full_name) VALUES(4,'زينب كاظم')", []).unwrap();
        let first = source(dir.path(), b"%PDF-1.7 contract");
        crate::files::upload_attachment(&conn, 4, &first).unwrap();
        let found = find(&conn, &source(dir.path(), b"%PDF-1.7 contract")).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].owner.as_str(), found[0].document.as_str()), ("زينب كاظم", "المرفقات"));
        crate::services::TEST_STORAGE_ROOT.with(|root| *root.borrow_mut() = None);
    }

    #[test]
    fn deleted_or_missing_attachments_are_not_reported() {
        let (dir, conn) = setup();
        conn.execute("INSERT INTO employees(id,full_name) VALUES(1,'سارة')", []).unwrap();
        conn.execute("INSERT INTO employee_attachments(employee_id,kind,file_path) VALUES(1,'general','Files/Employees/1/Attachments/a.pdf')", []).unwrap();
        store(dir.path(), &conn, "Files/Employees/1/Attachments/a.pdf", b"%PDF-1.7 same");
        store(dir.path(), &conn, "Files/Employees/1/Attachments/gone.pdf", b"%PDF-1.7 same");
        backfill(&conn);
        // gone.pdf: the metadata stays but no record uses it; a.pdf: the file disappears.
        let found = find(&conn, &source(dir.path(), b"%PDF-1.7 same")).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].document, "المرفقات");
        std::fs::remove_file(dir.path().join("Files/Employees/1/Attachments/a.pdf")).unwrap();
        assert!(find(&conn, &source(dir.path(), b"%PDF-1.7 same")).unwrap().is_empty());
        // Metadata removed with the attachment: the hash is forgotten on the next pass.
        conn.execute("DELETE FROM document_metadata", []).unwrap();
        backfill(&conn);
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM file_hashes", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
        crate::services::TEST_STORAGE_ROOT.with(|root| *root.borrow_mut() = None);
    }
}
