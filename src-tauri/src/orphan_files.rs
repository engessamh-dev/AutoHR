//! Attachment records with no file and no owner.
//!
//! Releases before 8 October 2026 deleted an attachment's file (a deleted archive document, a
//! replaced or removed card image) but left its row in `document_metadata`. Such a row is not shown
//! anywhere, yet «فحص البرنامج» counted it as a missing file. This module tells the files that a
//! record still uses («مربوط») from those leftovers, and removes the leftovers on start.

use std::collections::HashSet;

use rusqlite::Connection;

use crate::services::{storage_path, AppResult};

fn normalized(path: &str) -> String {
    path.trim().replace('\\', "/")
}

struct MetadataRow {
    stored: String,
    original: Option<String>,
    processed: Option<String>,
    parent: Option<String>,
}

fn metadata_rows(conn: &Connection) -> AppResult<Vec<MetadataRow>> {
    let mut stmt = conn.prepare("SELECT stored_path, original_path, processed_path, parent_path FROM document_metadata")?;
    let rows = stmt
        .query_map([], |r| Ok(MetadataRow { stored: r.get(0)?, original: r.get(1)?, processed: r.get(2)?, parent: r.get(3)? }))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Every stored path a record still uses: the paths the records name, and through
/// `document_metadata` the scanner's original and processed images and their versions.
pub fn linked_paths(conn: &Connection) -> AppResult<HashSet<String>> {
    let mut linked: HashSet<String> = crate::services::record_references(conn)?.iter().map(|p| normalized(p)).collect();
    let rows = metadata_rows(conn)?;
    loop {
        let before = linked.len();
        for row in &rows {
            let stored = normalized(&row.stored);
            let parent_linked = row.parent.as_deref().is_some_and(|p| linked.contains(&normalized(p)));
            if linked.contains(&stored) || parent_linked {
                linked.insert(stored);
                for path in [&row.original, &row.processed].into_iter().flatten() {
                    linked.insert(normalized(path));
                }
            }
        }
        if linked.len() == before { break; }
    }
    Ok(linked)
}

pub fn is_on_disk(root: &std::path::Path, relative: &str) -> bool {
    crate::files::safe_relative_path(relative).map(|path| root.join(path).is_file()).unwrap_or(false)
}

/// Rows of `document_metadata` that no record uses and whose files are all gone.
fn orphan_rows(conn: &Connection) -> AppResult<Vec<String>> {
    let root = storage_path(conn);
    if !root.is_dir() { return Ok(Vec::new()); } // The data folder is unavailable: decide nothing.
    let linked = linked_paths(conn)?;
    Ok(metadata_rows(conn)?
        .into_iter()
        .filter(|row| !linked.contains(&normalized(&row.stored)))
        .filter(|row| {
            !std::iter::once(&row.stored).chain(row.original.iter()).chain(row.processed.iter()).any(|p| is_on_disk(&root, p))
        })
        .map(|row| row.stored)
        .collect())
}

/// Removes the leftover rows and records one entry in the audit log. Runs on start, only when the
/// data is sealed on this computer (so the change is sealed like any other change the program makes).
/// A row whose file still exists, or that any record uses, is never touched. Returns how many were removed.
pub fn remove_orphan_records(conn: &Connection) -> usize {
    if crate::integrity::state(conn) != crate::integrity::State::Verified { return 0; }
    let Ok(orphans) = orphan_rows(conn) else { return 0 };
    if orphans.is_empty() { return 0; }
    let Ok(tx) = conn.unchecked_transaction() else { return 0 };
    for path in &orphans {
        if tx.execute("DELETE FROM document_metadata WHERE stored_path=?1", [path]).is_err() { return 0; }
    }
    crate::services::log_activity(
        &tx, "system", "CLEANUP_ORPHAN_ATTACHMENT_RECORDS", Some("document"), None, None,
        Some(&format!("حُذفت {} من سجلات المرفقات القديمة التي لا ملف لها ولا يستخدمها أي سجل", orphans.len())),
    );
    if tx.commit().is_err() { return 0; }
    orphans.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        crate::services::TEST_STORAGE_ROOT.with(|root| *root.borrow_mut() = Some(dir.path().to_path_buf()));
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate_for_tests(&conn);
        crate::integrity::test_use_new_key(true);
        crate::integrity::attach(&conn, true);
        (dir, conn)
    }

    fn meta(conn: &Connection, stored: &str) {
        conn.execute("INSERT INTO document_metadata(stored_path,original_name,mime_type,size_bytes) VALUES(?1,'x.jpg','image/jpeg',5)", [stored]).unwrap();
    }

    fn write(dir: &std::path::Path, relative: &str) {
        let full = dir.join(relative);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, b"image").unwrap();
    }

    fn count(conn: &Connection) -> i64 {
        conn.query_row("SELECT COUNT(*) FROM document_metadata", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn only_rows_with_no_file_and_no_record_are_removed() {
        let (dir, conn) = setup();
        conn.execute("INSERT INTO employees(id,full_name,civil_id_front_path) VALUES(1,'س','Files/Employees/1/Documents/NationalCard/used.jpg')", []).unwrap();
        conn.execute("INSERT INTO general_docs(id,title) VALUES(3,'أمر')", []).unwrap();
        conn.execute("INSERT INTO general_doc_attachments(general_doc_id,file_path) VALUES(3,'Files/GeneralDocs/3/used-missing.jpg')", []).unwrap();
        // Used and on disk; used but its file is gone (a real missing file); a scanner version of a used file.
        meta(&conn, "Files/Employees/1/Documents/NationalCard/used.jpg");
        write(dir.path(), "Files/Employees/1/Documents/NationalCard/used.jpg");
        meta(&conn, "Files/GeneralDocs/3/used-missing.jpg");
        meta(&conn, "Files/Employees/1/Documents/NationalCard/version.jpg");
        conn.execute("UPDATE document_metadata SET parent_path='Files/Employees/1/Documents/NationalCard/used.jpg' WHERE stored_path LIKE '%version.jpg'", []).unwrap();
        // Not used, file still on disk: kept. Not used and gone (a document deleted by an old release): removed.
        meta(&conn, "Files/GeneralDocs/9/unused-but-present.jpg");
        write(dir.path(), "Files/GeneralDocs/9/unused-but-present.jpg");
        meta(&conn, "Files/GeneralDocs/16/deleted-long-ago.pdf");
        meta(&conn, "Files/OutgoingDocs/2/deleted-long-ago.jpg");

        let linked = linked_paths(&conn).unwrap();
        assert!(linked.contains("Files/Employees/1/Documents/NationalCard/version.jpg"));
        assert_eq!(remove_orphan_records(&conn), 2);
        assert_eq!(count(&conn), 4);
        let left: i64 = conn.query_row("SELECT COUNT(*) FROM document_metadata WHERE stored_path LIKE '%deleted-long-ago%'", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
        let logged: i64 = conn.query_row("SELECT COUNT(*) FROM activity_log WHERE action='CLEANUP_ORPHAN_ATTACHMENT_RECORDS'", [], |r| r.get(0)).unwrap();
        assert_eq!(logged, 1);
        assert_eq!(remove_orphan_records(&conn), 0, "nothing left to remove on the next start");
        let report = crate::integrity::report(&conn, true);
        assert_eq!(report.status, "ok", "{:?}", report.details);
        crate::services::TEST_STORAGE_ROOT.with(|root| *root.borrow_mut() = None);
    }

    #[test]
    fn nothing_is_removed_when_the_data_folder_is_unavailable_or_unsealed() {
        let (dir, conn) = setup();
        meta(&conn, "Files/GeneralDocs/16/deleted-long-ago.pdf");
        crate::services::TEST_STORAGE_ROOT.with(|root| *root.borrow_mut() = Some(dir.path().join("unplugged")));
        assert_eq!(remove_orphan_records(&conn), 0);
        crate::services::TEST_STORAGE_ROOT.with(|root| *root.borrow_mut() = Some(dir.path().to_path_buf()));
        crate::integrity::test_use_new_key(false); // another computer's seals
        assert_eq!(remove_orphan_records(&conn), 0);
        assert_eq!(count(&conn), 1);
        crate::services::TEST_STORAGE_ROOT.with(|root| *root.borrow_mut() = None);
    }
}
