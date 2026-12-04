// services.rs — GCANS v2.0
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use bcrypt::{hash, verify, DEFAULT_COST};
use aes_gcm::{aead::{Aead, KeyInit}, Aes256Gcm, Nonce};
use argon2::Argon2;
use rand::{rngs::OsRng, RngCore};

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Unauthorized")]      Unauthorized,
    #[error("Not found")]         NotFound,
    #[error("Validation: {0}")]   Validation(String),
    #[error("Database: {0}")]     Db(#[from] rusqlite::Error),
    #[error("{0}")]               Other(String),
}
impl serde::Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let message = match self {
            Self::Unauthorized => "You are not authorized to perform this action",
            Self::NotFound => "The requested item was not found",
            Self::Validation(message) => message,
            Self::Db(error) => {
                crate::errlog::record_backend("database", &error.to_string());
                crate::errlog::GENERIC_DB_MESSAGE
            }
            Self::Other(detail) => {
                crate::errlog::record_backend("app", detail);
                crate::errlog::GENERIC_OTHER_MESSAGE
            }
        };
        s.serialize_str(message)
    }
}
pub type AppResult<T> = Result<T, AppError>;

// ── Models ──────────────────────────────────────────────────────────────────
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct User {
    pub id: i64, pub username: String, pub role: String,
    pub is_master: bool, pub permissions: Vec<String>,
    pub must_change_password: bool, pub created_at: Option<String>,
    /// Account stopped by an admin («إيقاف الحساب»): cannot sign in, keeps its name in the log.
    #[serde(default)] pub disabled: bool,
    /// False when the account was changed outside the program (integrity check).
    #[serde(default = "default_true")] pub trusted: bool,
    /// Time of the last successful sign-in, from the audit log.
    #[serde(default)] pub last_login: Option<String>,
    /// The base administrator (made by the first-run wizard): cannot be deleted, stopped or demoted.
    #[serde(default)] pub is_base: bool,
}

fn default_true() -> bool { true }

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct CompanyConfig {
    pub company_name: String, pub department_name: String, pub division_name: String,
    pub logo_path: Option<String>, pub logo_full_path: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Employee {
    pub id: i64,
    pub employee_number: Option<String>,
    pub photo_path: Option<String>,
    pub photo_full_path: Option<String>,
    pub full_name: String,
    pub mother_name: Option<String>,
    pub father_birthplace: Option<String>,
    pub father_birthdate: Option<String>,
    pub mother_birthplace: Option<String>,
    pub mother_birthdate: Option<String>,
    pub gender: Option<String>,
    pub birthdate: Option<String>,
    pub birthplace: Option<String>,
    pub marital_status: Option<String>,
    pub blood_type: Option<String>,
    pub workplace: Option<String>,
    pub job_title: Option<String>,
    pub job_grade: Option<String>,
    /// «رقم المرحلة» within the grade (1–11 in the civil-service scale), from the settings list.
    #[serde(default)]
    pub job_step: Option<String>,
    pub hire_date: Option<String>,
    pub appointment_date: Option<String>,
    pub contract_type: Option<String>,
    pub work_type_notes: Option<String>,
    pub work_schedule: Option<String>,
    pub department: Option<String>,
    pub division: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub education_level: Option<String>,
    pub specialization: Option<String>,
    pub graduation_year: Option<String>,
    pub civil_id: Option<String>,
    pub civil_id_issuer: Option<String>,
    pub civil_id_issue_date: Option<String>,
    pub civil_id_expiry_date: Option<String>,
    pub civil_id_birthplace: Option<String>,
    pub civil_id_birthdate: Option<String>,
    pub civil_id_family_number: Option<String>,
    pub civil_id_front_path: Option<String>,
    pub civil_id_back_path: Option<String>,
    pub civil_id_front_full_path: Option<String>,
    pub civil_id_back_full_path: Option<String>,
    pub residence_card_no: Option<String>,
    pub residence_card_issuer: Option<String>,
    pub residence_card_issue_date: Option<String>,
    pub residence_head_name: Option<String>,
    pub residence_form_no: Option<String>,
    pub residence_card_front_path: Option<String>,
    pub residence_card_back_path: Option<String>,
    pub residence_card_front_full_path: Option<String>,
    pub residence_card_back_full_path: Option<String>,
    pub residence_address: Option<String>,
    pub ration_card_no: Option<String>,
    pub ration_center_name: Option<String>,
    pub ration_center_no: Option<String>,
    pub ration_card_date: Option<String>,
    pub ration_card_attachment_paths: Option<String>,
    pub ration_card_attachment_full_paths: Vec<String>,
    pub passport_no: Option<String>,
    pub passport_type: Option<String>,
    pub passport_name: Option<String>,
    pub passport_issue_date: Option<String>,
    pub passport_expiry_date: Option<String>,
    pub passport_attachment_paths: Option<String>,
    pub passport_attachment_full_paths: Vec<String>,
    pub airport_badge_no: Option<String>,
    pub airport_badge_issue_date: Option<String>,
    pub airport_badge_expiry: Option<String>,
    /// Access zones printed on the airport badge, comma-separated (e.g. "S1,T,VIP").
    pub airport_badge_zones: Option<String>,
    pub airport_badge_front_path: Option<String>,
    pub airport_badge_back_path: Option<String>,
    pub airport_badge_front_full_path: Option<String>,
    pub airport_badge_back_full_path: Option<String>,
    pub ministry_badge_no: Option<String>,
    pub ministry_badge_issue_date: Option<String>,
    pub ministry_badge_expiry: Option<String>,
    pub ministry_badge_front_path: Option<String>,
    pub ministry_badge_back_path: Option<String>,
    pub ministry_badge_front_full_path: Option<String>,
    pub ministry_badge_back_full_path: Option<String>,
    pub vehicle_plate: Option<String>,
    pub vehicle_name: Option<String>,
    pub vehicle_color_model: Option<String>,
    pub vehicle_type: Option<String>,
    pub vehicle_color: Option<String>,
    pub vehicle_manufacture_year: Option<String>,
    pub vehicle_annual_no: Option<String>,
    pub vehicle_annual_issue_date: Option<String>,
    pub vehicle_annual_expiry_date: Option<String>,
    pub vehicles: Option<String>,
    pub spouse_name: Option<String>,
    pub spouse_mother_name: Option<String>,
    pub spouse_birthdate: Option<String>,
    pub marriage_date: Option<String>,
    pub spouses: Option<String>,
    pub family_members: Option<String>,
    pub attachment_paths: Option<String>,
    pub notes: Option<String>,
    /// Name parts per field (see names.rs).
    pub name_parts: Option<serde_json::Value>,
    /// The residence address as entered: JSON {gov, district, sub, city, m, z, d, other, useOther}.
    /// `residence_address` keeps the same address composed into one line.
    pub residence_address_parts: Option<String>,
    pub is_active: i64,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct EmployeeData {
    pub employee_number: Option<String>,
    pub full_name: String,
    pub mother_name: Option<String>,
    pub father_birthplace: Option<String>,
    pub father_birthdate: Option<String>,
    pub mother_birthplace: Option<String>,
    pub mother_birthdate: Option<String>,
    pub gender: Option<String>,
    pub birthdate: Option<String>,
    pub birthplace: Option<String>,
    pub marital_status: Option<String>,
    pub blood_type: Option<String>,
    pub workplace: Option<String>,
    pub job_title: Option<String>,
    pub job_grade: Option<String>,
    /// «رقم المرحلة» within the grade (1–11 in the civil-service scale), from the settings list.
    #[serde(default)]
    pub job_step: Option<String>,
    pub hire_date: Option<String>,
    pub appointment_date: Option<String>,
    pub contract_type: Option<String>,
    pub work_type_notes: Option<String>,
    pub work_schedule: Option<String>,
    pub department: Option<String>,
    pub division: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub education_level: Option<String>,
    pub specialization: Option<String>,
    pub graduation_year: Option<String>,
    pub civil_id: Option<String>,
    pub civil_id_issuer: Option<String>,
    pub civil_id_issue_date: Option<String>,
    pub civil_id_expiry_date: Option<String>,
    pub civil_id_birthplace: Option<String>,
    pub civil_id_birthdate: Option<String>,
    pub civil_id_family_number: Option<String>,
    pub residence_card_no: Option<String>,
    pub residence_card_issuer: Option<String>,
    pub residence_card_issue_date: Option<String>,
    pub residence_head_name: Option<String>,
    pub residence_form_no: Option<String>,
    pub residence_address: Option<String>,
    pub ration_card_no: Option<String>,
    pub ration_center_name: Option<String>,
    pub ration_center_no: Option<String>,
    pub ration_card_date: Option<String>,
    pub passport_no: Option<String>,
    pub passport_type: Option<String>,
    pub passport_name: Option<String>,
    pub passport_issue_date: Option<String>,
    pub passport_expiry_date: Option<String>,
    pub airport_badge_no: Option<String>,
    pub airport_badge_issue_date: Option<String>,
    pub airport_badge_expiry: Option<String>,
    /// Access zones printed on the airport badge, comma-separated (e.g. "S1,T,VIP").
    pub airport_badge_zones: Option<String>,
    pub ministry_badge_no: Option<String>,
    pub ministry_badge_issue_date: Option<String>,
    pub ministry_badge_expiry: Option<String>,
    pub vehicle_plate: Option<String>,
    pub vehicle_name: Option<String>,
    pub vehicle_color_model: Option<String>,
    pub vehicle_type: Option<String>,
    pub vehicle_color: Option<String>,
    pub vehicle_manufacture_year: Option<String>,
    pub vehicle_annual_no: Option<String>,
    pub vehicle_annual_issue_date: Option<String>,
    pub vehicle_annual_expiry_date: Option<String>,
    pub vehicles: Option<String>,
    pub spouse_name: Option<String>,
    pub spouse_mother_name: Option<String>,
    pub spouse_birthdate: Option<String>,
    pub marriage_date: Option<String>,
    pub spouses: Option<String>,
    pub family_members: Option<String>,
    pub notes: Option<String>,
    pub is_active: Option<i64>,
    /// JSON object of name parts sent by the form; the combined names are rebuilt from it.
    #[serde(default)]
    pub name_parts: Option<serde_json::Value>,
    /// The residence address parts as JSON (see `Employee::residence_address_parts`).
    #[serde(default)]
    pub residence_address_parts: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GradeHistory {
    pub id: i64, pub employee_id: i64, pub grade: String,
    pub job_title: Option<String>, pub effective_date: String,
    pub notes: Option<String>, pub created_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct GradeHistoryData {
    pub grade: String, pub job_title: Option<String>,
    pub effective_date: String, pub notes: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct GeneralDoc {
    pub id: i64, pub title: String, pub doc_type: Option<String>,
    pub doc_number: Option<String>, pub issue_date: Option<String>,
    pub issuer: Option<String>, pub doc_count: Option<String>, pub margin: Option<String>,
    pub is_internal_memo: bool,
    pub hr_effect_type: Option<String>,
    pub hr_affects_promotion: bool,
    pub hr_affects_allowance: bool,
    pub hr_effect_months: i64,
    pub hr_effect_days: i64,
    pub notes: Option<String>,
    pub file_path: Option<String>, pub created_at: Option<String>,
    pub employee_ids: Vec<i64>, pub employee_names: Vec<String>,
    /// Employees deleted from the system while linked to this document, by name.
    #[serde(default)]
    pub deleted_employee_names: Vec<String>,
    pub attachment_paths: Vec<String>,
    /// A readable name per attachment: the one given with «إعادة تسمية», else the uploaded file's name.
    #[serde(default)]
    pub attachment_names: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct GeneralDocData {
    pub title: String, pub doc_type: Option<String>, pub doc_number: Option<String>,
    pub issue_date: Option<String>, pub issuer: Option<String>,
    pub doc_count: Option<String>, pub margin: Option<String>, pub is_internal_memo: bool,
    pub hr_effect_type: Option<String>,
    #[serde(default)]
    pub hr_affects_promotion: bool,
    #[serde(default)]
    pub hr_affects_allowance: bool,
    #[serde(default)]
    pub hr_effect_months: i64,
    #[serde(default)]
    pub hr_effect_days: i64,
    pub notes: Option<String>,
    #[serde(default)]
    pub employee_ids: Vec<i64>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ActivityLog {
    pub id: i64, pub user_id: Option<i64>, pub username: String, pub role: String, pub action: String,
    pub target_type: Option<String>, pub target_id: Option<i64>,
    pub target_name: Option<String>, pub result: String, pub details: Option<String>,
    pub created_at: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CompanyConfigData {
    #[serde(default)] pub company_name: String, pub department_name: Option<String>, pub division_name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UserData {
    pub username: String, pub password: String, pub role: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct UserRoleData { pub role: String }

#[derive(Debug, Serialize, Deserialize)]
pub struct PasswordResetData { pub password: String }

#[derive(Debug, Serialize, Deserialize)]
pub struct UserDisabledData { pub disabled: bool }

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AutoBackupSettings {
    /// One automatic backup per day, refreshed during work and on sign-out.
    pub enabled: bool,
    pub has_password: bool,
    /// False when a password is saved but cannot be read on this computer or Windows account.
    pub password_works: bool,
    /// Minutes between backups while someone works (0 = only on sign-out and close).
    pub interval_minutes: u32,
    pub keep_daily: u32,
    pub keep_weekly: u32,
    pub keep_monthly: u32,
    pub auto_delete: bool,
    /// Local time of the last automatic backup («2026-11-25 14:12»).
    pub last_backup: Option<String>,
    pub last_backup_path: Option<String>,
    /// Everything in the backup folder: backup files and the attachment store.
    pub used_bytes: u64,
    pub backup_files: u64,
    /// The backup folder is on the same disk as the data: a disk failure would take both.
    pub same_drive: bool,
    /// Last «تصدير نسخة كاملة» (local time), for the reminder to keep a copy elsewhere.
    pub last_export: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AutoBackupSettingsData {
    pub enabled: bool,
    pub password: Option<String>,
    #[serde(default = "default_backup_interval")]
    pub interval_minutes: u32,
    #[serde(default = "default_keep_daily")]
    pub keep_daily: u32,
    #[serde(default = "default_keep_weekly")]
    pub keep_weekly: u32,
    #[serde(default = "default_keep_monthly")]
    pub keep_monthly: u32,
    #[serde(default = "default_true")]
    pub auto_delete: bool,
}

pub(crate) fn default_backup_interval() -> u32 { 60 }
pub(crate) fn default_keep_daily() -> u32 { 7 }
pub(crate) fn default_keep_weekly() -> u32 { 4 }
pub(crate) fn default_keep_monthly() -> u32 { 12 }

// ── Helpers ────────────────────────────────────────────────────────────────
fn legacy_hash_password(plain: &str) -> String {
    let mut h = Sha256::new(); h.update(plain.as_bytes()); hex::encode(h.finalize())
}

pub(crate) fn hash_password(plain: &str) -> AppResult<String> {
    hash(plain, DEFAULT_COST).map_err(|e| AppError::Other(format!("Password hashing failed: {e}")))
}

pub(crate) fn verify_password(plain: &str, stored: &str) -> AppResult<bool> {
    if stored.starts_with("$2") {
        return verify(plain, stored)
            .map_err(|e| AppError::Other(format!("Password verification failed: {e}")));
    }
    Ok(stored.len() == 64 && stored.bytes().all(|b| b.is_ascii_hexdigit()) && legacy_hash_password(plain) == stored)
}

pub(crate) fn validate_new_password(password: &str) -> AppResult<()> {
    if password.chars().count() < 8 {
        return Err(AppError::Validation("كلمة المرور يجب أن تكون 8 أحرف على الأقل".into()));
    }
    if password.len() > 72 {
        return Err(AppError::Validation("كلمة المرور طويلة جدًا (الحد 72 حرفًا إنجليزيًا أو 36 حرفًا عربيًا)".into()));
    }
    Ok(())
}

pub fn role_permissions(role: &str) -> &'static [&'static str] {
    match role {
        "system_admin" => &[
            "dashboard.view", "employees.view", "employees.create", "employees.edit", "employees.delete",
            "documents.view", "documents.manage", "documents.upload", "documents.download", "documents.delete", "documents.print",
            "reports.export", "users.manage", "users.assign_system_admin", "audit.view", "settings.manage", "backups.manage", "backups.restore",
        ],
        // Three roles since v8: «مسؤول» (system_admin), «موظف» (archive_officer), «مشاهد» (viewer).
        // The former «مسؤول الأرشيف» (archive_admin) became «موظف»; see db::upgrade_to_v8.
        "archive_officer" => &[
            "dashboard.view", "employees.view", "employees.create", "employees.edit",
            "documents.view", "documents.upload", "documents.download", "documents.print", "reports.export",
        ],
        // The lowest level, view only: sees employees and the archive and previews attachments in
        // the program; no printing, downloading or exporting unless an admin ticks those rows.
        "viewer" => &[
            "dashboard.view", "employees.view", "documents.view",
        ],
        _ => &[],
    }
}

/// The rows of «ماذا يستطيع كل دور». A System Admin may give or take the editable ones from
/// «موظف» and «مشاهد»; «view» stays on for everyone and «admin» stays with «مسؤول» only.
pub const PERMISSION_GROUPS: &[(&str, &[&str])] = &[
    ("view", &["dashboard.view", "employees.view", "documents.view"]),
    ("print", &["documents.download", "documents.print"]),
    ("reports", &["reports.export"]),
    ("employees_edit", &["employees.create", "employees.edit"]),
    ("upload", &["documents.upload"]),
    ("correspondence", &["documents.manage"]),
    ("delete", &["employees.delete", "documents.delete"]),
    ("audit", &["audit.view"]),
    ("admin", &["users.manage", "settings.manage", "backups.manage"]),
];
pub const EDITABLE_GROUPS: &[&str] = &["print", "reports", "employees_edit", "upload", "correspondence", "delete", "audit"];
const ROLE_PERMISSIONS_KEY: &str = "role_permissions";
/// Saved choices without this version came before the «reports» row, when printing and exporting
/// reports was open to every role.
const ROLE_PERMISSIONS_VERSION: u64 = 2;

/// Which editable rows «موظف» and «مشاهد» have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleGroups {
    pub archive_officer: Vec<String>,
    pub viewer: Vec<String>,
}

fn built_in_groups(role: &str) -> Vec<String> {
    let built_in = role_permissions(role);
    EDITABLE_GROUPS.iter()
        .filter(|group| PERMISSION_GROUPS.iter().find(|(id, _)| id == *group)
            .is_some_and(|(_, perms)| perms.iter().all(|p| built_in.contains(p))))
        .map(|group| group.to_string())
        .collect()
}

fn clean_groups(groups: &[String]) -> Vec<String> {
    EDITABLE_GROUPS.iter().filter(|g| groups.iter().any(|x| x == *g)).map(|g| g.to_string()).collect()
}

/// The saved choice, or the built-in one when nothing is saved or the saved row was changed
/// outside the program.
pub fn role_groups(conn: &Connection) -> RoleGroups {
    let saved = if crate::integrity::setting_trusted(conn, ROLE_PERMISSIONS_KEY) {
        get_setting(conn, ROLE_PERMISSIONS_KEY).ok().flatten()
            .and_then(|value| serde_json::from_str::<serde_json::Value>(&value).ok())
    } else { None };
    let saved = saved.and_then(|value| {
        let version = value.get("version").and_then(|v| v.as_u64()).unwrap_or(1);
        serde_json::from_value::<RoleGroups>(value).ok().map(|groups| (groups, version))
    });
    match saved {
        Some((mut groups, version)) => {
            if version < ROLE_PERMISSIONS_VERSION {
                // An older saved choice keeps what each role could do then: «موظف» keeps report
                // export, and «مشاهد» keeps it only if the admin had given it printing.
                groups.archive_officer.push("reports".into());
                if groups.viewer.iter().any(|g| g == "print") { groups.viewer.push("reports".into()); }
            }
            RoleGroups { archive_officer: clean_groups(&groups.archive_officer), viewer: clean_groups(&groups.viewer) }
        }
        None => RoleGroups { archive_officer: built_in_groups("archive_officer"), viewer: built_in_groups("viewer") },
    }
}

/// What `role` may do now: «مسؤول» always everything; «موظف» and «مشاهد» the view row plus the
/// rows chosen in «ماذا يستطيع كل دور».
pub fn effective_permissions(conn: &Connection, role: &str) -> Vec<String> {
    let chosen = match role {
        "archive_officer" => role_groups(conn).archive_officer,
        "viewer" => role_groups(conn).viewer,
        _ => return role_permissions(role).iter().map(|p| p.to_string()).collect(),
    };
    PERMISSION_GROUPS.iter()
        .filter(|(id, _)| *id == "view" || chosen.iter().any(|g| g == id))
        .flat_map(|(_, perms)| perms.iter().map(|p| p.to_string()))
        .collect()
}

fn arabic_groups(groups: &[String]) -> String {
    fn label(id: &str) -> &str {
        match id {
            "print" => "الطباعة وتحميل المرفقات",
            "reports" => "طباعة التقارير وتصديرها",
            "employees_edit" => "إضافة الموظفين وتعديلهم",
            "upload" => "رفع المرفقات ومسحها ضوئيًا",
            "correspondence" => "الوارد والصادر",
            "delete" => "الحذف",
            "audit" => "سجل النظام",
            other => other,
        }
    }
    let names: Vec<&str> = groups.iter().map(|g| label(g)).collect();
    if names.is_empty() { "المعاينة فقط".into() } else { names.join("، ") }
}

pub fn set_role_groups(conn: &Connection, caller: &str, groups: RoleGroups) -> AppResult<RoleGroups> {
    assert_permission(conn, caller, "users.assign_system_admin")?;
    let next = RoleGroups { archive_officer: clean_groups(&groups.archive_officer), viewer: clean_groups(&groups.viewer) };
    let before = role_groups(conn);
    let mut stored = serde_json::to_value(&next).map_err(|e| AppError::Other(e.to_string()))?;
    stored["version"] = serde_json::json!(ROLE_PERMISSIONS_VERSION);
    set_setting(conn, ROLE_PERMISSIONS_KEY, &stored.to_string())?;
    // In the system log in Arabic: «موظف: الطباعة وتحميل المرفقات، …».
    let named = |groups: &RoleGroups| serde_json::json!({
        "موظف": arabic_groups(&groups.archive_officer),
        "مشاهد": arabic_groups(&groups.viewer),
    });
    let details = audit_changes(&named(&before), &named(&next), &[]);
    log_activity(conn, caller, "UPDATE_ROLE_PERMISSIONS", Some("users"), None, None,
        Some(&serde_json::json!({ "changes": details }).to_string()));
    Ok(next)
}

fn valid_role(role: &str) -> bool {
    matches!(role, "system_admin" | "archive_officer" | "viewer")
}

pub fn assert_permission(conn: &Connection, username: &str, permission: &str) -> AppResult<()> {
    let (id, role): (i64, String) = conn
        .query_row("SELECT id,role FROM users WHERE username=?1", params![username], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|_| AppError::Unauthorized)?;
    // An account changed outside the program (for example its role raised with a database tool)
    // keeps no permissions until a System Admin deals with it.
    if !crate::integrity::user_trusted(conn, id) { return Err(AppError::Unauthorized); }
    if user_disabled(conn, id) { return Err(AppError::Unauthorized); }
    if effective_permissions(conn, &role).iter().any(|p| p == permission) { Ok(()) } else { Err(AppError::Unauthorized) }
}

/// True for an account stopped by an admin. Databases from before v8 have no such column.
fn user_disabled(conn: &Connection, id: i64) -> bool {
    conn.query_row("SELECT disabled FROM users WHERE id=?1", params![id], |r| r.get::<_, bool>(0)).unwrap_or(false)
}

pub fn app_data_path() -> std::path::PathBuf {
    #[cfg(test)]
    if let Some(root) = TEST_APP_DATA_ROOT.with(|value| value.borrow().clone()) { return root; }
    dirs::data_dir().unwrap_or_else(|| std::path::PathBuf::from(".")).join(app_folder_name())
}

/// `CNSArch` in release. Development builds use `CNSArch-Development`, or the separate
/// `CNSArch-TestData` folder with invented data when started by `npm run test-data` (devseed.rs).
fn app_folder_name() -> &'static str {
    #[cfg(debug_assertions)]
    if crate::devseed::enabled() { return crate::devseed::APP_FOLDER; }
    if cfg!(debug_assertions) { "CNSArch-Development" } else { "CNSArch" }
}

#[cfg(test)]
thread_local! { pub(crate) static TEST_STORAGE_ROOT: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) }; }

#[cfg(test)]
thread_local! { pub(crate) static TEST_APP_DATA_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) }; }

pub fn storage_path(_conn: &Connection) -> std::path::PathBuf {
    #[cfg(test)]
    if let Some(root) = TEST_STORAGE_ROOT.with(|value| value.borrow().clone()) { return root; }
    crate::paths::data_root().join("Data")
}

pub fn backup_path(_conn: &Connection) -> std::path::PathBuf {
    crate::paths::backup_root()
}

fn merge_legacy_dir(src: &Path, dst: &Path) -> std::io::Result<bool> {
    if !src.exists() { return Ok(false); }
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            merge_legacy_dir(&from, &to)?;
            std::fs::remove_dir(&from).ok();
        } else if !to.exists() {
            std::fs::rename(&from, &to).or_else(|_| {
                std::fs::copy(&from, &to)?;
                std::fs::remove_file(&from)
            })?;
        }
    }
    std::fs::remove_dir(src).ok();
    Ok(true)
}

fn copy_legacy_dir_missing(src: &Path, dst: &Path) -> std::io::Result<bool> {
    if !src.exists() { return Ok(false); }
    std::fs::create_dir_all(dst)?;
    let mut copied = false;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copied |= copy_legacy_dir_missing(&from, &to)?;
        } else if !to.exists() {
            std::fs::copy(&from, &to)?;
            copied = true;
        }
    }
    Ok(copied)
}

fn backup_date_parts(name: &str) -> Option<(&str, &str)> {
    for part in name.split('_') {
        let bytes = part.as_bytes();
        if bytes.len() == 10
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes.iter().enumerate().all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
        {
            return Some((&part[0..4], &part[5..7]));
        }
    }
    None
}

fn organize_legacy_backups(root: &Path) -> std::io::Result<()> {
    let backups = root.join("Backups");
    if !backups.exists() { return Ok(()); }
    for entry in std::fs::read_dir(&backups)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() { continue; }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let dest_dir = if let Some((year, month)) = backup_date_parts(&name_str) {
            backups.join("Daily").join(year).join(month)
        } else {
            backups.join("Daily").join("Legacy")
        };
        std::fs::create_dir_all(&dest_dir)?;
        let dest = dest_dir.join(&name);
        if dest.exists() {
            std::fs::remove_file(entry.path()).ok();
        } else {
            std::fs::rename(entry.path(), &dest).or_else(|_| {
                std::fs::copy(entry.path(), &dest)?;
                std::fs::remove_file(entry.path())
            })?;
        }
    }
    Ok(())
}

pub fn ensure_storage_layout(conn: &Connection) -> AppResult<()> {
    // Isolated tests must never import the user's legacy Documents folders.
    #[cfg(test)]
    if TEST_STORAGE_ROOT.with(|root| root.borrow().is_some()) {
        std::fs::create_dir_all(storage_path(conn)).map_err(|e| AppError::Other(e.to_string()))?;
        return Ok(());
    }
    let root = storage_path(conn);
    for dir in [
        "Database",
        "Files/Employees",
        "Files/GeneralDocs",
        "Files/OutgoingDocs",
        "Branding",
        "Exports/PDF",
        "Exports/Excel",
        "Logs",
        "Temp",
    ] {
        std::fs::create_dir_all(root.join(dir)).map_err(|e| AppError::Other(e.to_string()))?;
    }

    let moved_employees = merge_legacy_dir(&root.join("Employees"), &root.join("Files").join("Employees")).unwrap_or(false);
    if moved_employees {
        conn.execute("UPDATE employees SET photo_path='Files/' || photo_path WHERE photo_path LIKE 'Employees/%'", [])?;
    }
    let moved_general_docs = merge_legacy_dir(&root.join("GeneralDocs"), &root.join("Files").join("GeneralDocs")).unwrap_or(false);
    if moved_general_docs {
        conn.execute("UPDATE general_docs SET file_path='Files/' || file_path WHERE file_path LIKE 'GeneralDocs/%'", [])?;
    }
    // Development must not import legacy production attachments.
    if !cfg!(debug_assertions) {
    if let Some(documents_dir) = dirs::document_dir() {
        for legacy_name in ["GCANS", "AutoHR"] {
            let legacy_root = documents_dir.join(legacy_name);
            copy_legacy_dir_missing(&legacy_root.join("Files"), &root.join("Files")).ok();
            copy_legacy_dir_missing(&legacy_root.join("Branding"), &root.join("Branding")).ok();
        }
    }
    }
    organize_legacy_backups(&root).ok();

    Ok(())
}

pub fn ensure_backup_layout(conn: &Connection) -> AppResult<()> {
    let root = backup_path(conn);
    for dir in ["Daily", "Weekly", "Monthly"] {
        std::fs::create_dir_all(root.join(dir)).map_err(|e| AppError::Other(e.to_string()))?;
    }
    Ok(())
}

pub fn log_activity(conn: &Connection, username: &str, action: &str,
    target_type: Option<&str>, target_id: Option<i64>, target_name: Option<&str>, details: Option<&str>) {
    log_audit(conn, Some(username), action, target_type, target_id, target_name, "Success", details);
}

#[allow(clippy::too_many_arguments)]
pub fn log_audit(conn: &Connection, username: Option<&str>, action: &str,
    target_type: Option<&str>, target_id: Option<i64>, target_name: Option<&str>, result: &str, details: Option<&str>) {
    try_log_audit(conn, username, action, target_type, target_id, target_name, result, details).ok();
}

/// Writes one audit entry. Entries about an employee or an archive document carry, in `details`,
/// a JSON object with that record's name and numbers (`employee`, `doc`), so that the entry can
/// be read and searched by name even after the record is deleted. Other details stay as given.
#[allow(clippy::too_many_arguments)]
pub fn try_log_audit(conn: &Connection, username: Option<&str>, action: &str,
    target_type: Option<&str>, target_id: Option<i64>, target_name: Option<&str>, result: &str, details: Option<&str>) -> AppResult<()> {
    let identity = username.and_then(|name| conn.query_row(
        "SELECT id,role FROM users WHERE username=?1", params![name],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    ).ok());
    let details = audit_details(conn, target_type, target_id, details);
    conn.execute(
        "INSERT INTO activity_log(user_id,username,role,action,target_type,target_id,target_name,result,details)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        params![
            identity.as_ref().map(|v| v.0), username.unwrap_or("unknown"),
            identity.as_ref().map(|v| v.1.as_str()).unwrap_or("unknown"),
            action, target_type, target_id, target_name, result, details
        ]
    )?;
    Ok(())
}

fn audit_details(conn: &Connection, target_type: Option<&str>, target_id: Option<i64>, details: Option<&str>) -> Option<String> {
    let mut object = match details.map(|d| serde_json::from_str::<serde_json::Value>(d)) {
        Some(Ok(serde_json::Value::Object(map))) => map,
        _ => serde_json::Map::new(),
    };
    let given_as_text = details.filter(|_| object.is_empty());
    if let (Some(kind), Some(id)) = (target_type, target_id) {
        match kind {
            "employee" if !object.contains_key("employee") => {
                if let Ok((name, number)) = conn.query_row(
                    "SELECT full_name,employee_number FROM employees WHERE id=?1", params![id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
                ) {
                    object.insert("employee".into(), serde_json::json!(name));
                    if let Some(number) = number.filter(|n| !n.trim().is_empty()) {
                        object.insert("employee_number".into(), serde_json::json!(number));
                    }
                }
            }
            "general_doc" | "outgoing_doc" if !object.contains_key("doc") => {
                if let Some(doc) = archive_doc_summary(conn, kind, id) { object.insert("doc".into(), doc); }
            }
            _ => {}
        }
    }
    if object.is_empty() { return details.map(str::to_string); }
    if let Some(text) = given_as_text { object.insert("note".into(), serde_json::json!(text)); }
    Some(serde_json::Value::Object(object).to_string())
}

/// The fields that tell one archive document from another, for the audit log.
fn archive_doc_summary(conn: &Connection, kind: &str, id: i64) -> Option<serde_json::Value> {
    let (docs, files, column) = match kind {
        "general_doc" => ("general_docs", "general_doc_attachments", "general_doc_id"),
        "outgoing_doc" => ("outgoing_docs", "outgoing_doc_attachments", "outgoing_doc_id"),
        _ => return None,
    };
    conn.query_row(
        &format!("SELECT title,doc_number,issuer,doc_count,issue_date,(SELECT COUNT(*) FROM {files} WHERE {column}=d.id) FROM {docs} d WHERE id=?1"),
        params![id],
        |r| {
            let mut doc = serde_json::Map::new();
            for (index, key) in ["from", "to", "subject", "number", "date"].iter().enumerate() {
                if let Some(value) = r.get::<_, Option<String>>(index)?.filter(|v| !v.trim().is_empty()) {
                    doc.insert((*key).into(), serde_json::json!(value));
                }
            }
            doc.insert("files".into(), serde_json::json!(r.get::<_, i64>(5)?));
            Ok(serde_json::Value::Object(doc))
        },
    ).ok()
}

/// The fields that differ between two versions of a record, for the audit log:
/// `[{"field", "old", "new"}]`. Long values (lists, notes) are named without their text.
pub fn audit_changes(before: &serde_json::Value, after: &serde_json::Value, skip: &[&str]) -> serde_json::Value {
    fn text(value: Option<&serde_json::Value>) -> String {
        match value {
            None | Some(serde_json::Value::Null) => String::new(),
            Some(serde_json::Value::String(s)) => s.trim().to_string(),
            Some(serde_json::Value::Array(items)) if items.is_empty() => String::new(),
            Some(other) => other.to_string(),
        }
    }
    let empty = serde_json::Map::new();
    let before_map = before.as_object().unwrap_or(&empty);
    let after_map = after.as_object().unwrap_or(&empty);
    let mut keys: Vec<&String> = before_map.keys().chain(after_map.keys()).collect();
    keys.sort();
    keys.dedup();
    let mut changes = Vec::new();
    for key in keys {
        if skip.contains(&key.as_str()) || key.ends_with("_path") || key.ends_with("_full_path") { continue; }
        let (old, new) = (text(before_map.get(key)), text(after_map.get(key)));
        if old == new || (old == "[]" && new.is_empty()) || (new == "[]" && old.is_empty()) { continue; }
        let long = old.chars().count() > 80 || new.chars().count() > 80 || old.starts_with('[') || old.starts_with('{') || new.starts_with('[') || new.starts_with('{');
        changes.push(if long {
            serde_json::json!({ "field": key })
        } else {
            serde_json::json!({ "field": key, "old": old, "new": new })
        });
    }
    serde_json::Value::Array(changes)
}

fn changes_details(before: &serde_json::Value, after: &serde_json::Value, skip: &[&str]) -> Option<String> {
    let changes = audit_changes(before, after, skip);
    if changes.as_array().is_some_and(|c| c.is_empty()) { return None; }
    Some(serde_json::json!({ "changes": changes }).to_string())
}

/// A sign-in name that matches no account is kept only as its first two characters: people
/// sometimes type their password into the name field, and the audit log can never be edited.
fn login_name_for_log(conn: &Connection, username: &str) -> String {
    let exists = conn.query_row("SELECT 1 FROM users WHERE username=?1", params![username], |_| Ok(())).is_ok();
    if exists { return username.to_string(); }
    let start: String = username.trim().chars().take(2).collect();
    format!("{start}…")
}

fn default_document_types() -> Vec<String> {
    vec![
        "أمر إداري".into(),
        "كتاب رسمي".into(),
        "منشور".into(),
        "تعميم".into(),
        "عقد".into(),
        "محضر اجتماع".into(),
        "أخرى".into(),
    ]
}

fn normalize_document_types(types: &[String]) -> Vec<String> {
    let mut normalized = Vec::new();
    for value in types {
        let trimmed = value.trim();
        if !trimmed.is_empty() && trimmed.chars().count() <= 100 && !normalized.iter().any(|v: &String| v == trimmed) {
            normalized.push(trimmed.to_string());
        }
    }
    normalized
}

// ── Auth ───────────────────────────────────────────────────────────────────
/// Wrong sign-ins older than this are forgotten: only a burst of failures pauses an account.
const LOGIN_FAILURE_WINDOW_SECS: i64 = 15 * 60;
/// Shown for a wrong name or password (the same text for both).
pub const WRONG_CREDENTIALS: &str = "اسم المستخدم أو كلمة المرور غير صحيحة";
/// Start of the message for a paused account; the sign-in screen recognises it.
pub const LOCKOUT_PREFIX: &str = "تم إيقاف الدخول مؤقتًا";

/// Failed sign-in attempts per username, kept in the database so that restarting the
/// application does not reset a lockout.
fn login_failures_table(conn: &Connection) {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS login_failures (username_key TEXT PRIMARY KEY, failures INTEGER NOT NULL, last_failure INTEGER NOT NULL)",
        [],
    ).ok();
}

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn login_key(username: &str) -> String {
    username.trim().to_lowercase()
}

/// Failure count and time of the last failure for a name (a stale count restarts in `record_login_failure`).
fn recent_failures(conn: &Connection, username: &str) -> (i64, i64) {
    login_failures_table(conn);
    let Some((count, last)) = conn.query_row(
        "SELECT failures,last_failure FROM login_failures WHERE username_key=?1", params![login_key(username)], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
    ).ok() else { return (0, 0) };
    (count, last)
}

fn login_locked_remaining(conn: &Connection, username: &str) -> Option<std::time::Duration> {
    let policy = crate::account::password_policy(conn);
    let (count, last) = recent_failures(conn, username);
    if count < policy.max_failures as i64 { return None; }
    let lockout = std::time::Duration::from_secs(policy.lockout_minutes as u64 * 60);
    // A clock moved backwards counts as "just now" rather than unlocking early.
    let elapsed = std::time::Duration::from_secs(now_secs().saturating_sub(last).max(0) as u64);
    if elapsed >= lockout {
        clear_login_failures(conn, username);
        return None;
    }
    Some(lockout - elapsed)
}

/// The Arabic lockout message while `key` is paused, with the time left.
pub(crate) fn lockout_message(conn: &Connection, key: &str) -> Option<String> {
    login_locked_remaining(conn, key).map(|remaining| {
        let minutes = remaining.as_secs().div_ceil(60).max(1);
        format!("{LOCKOUT_PREFIX} بسبب تكرار المحاولات الخاطئة. حاول بعد {}.", arabic_minutes(minutes))
    })
}

pub(crate) fn record_login_failure(conn: &Connection, username: &str) {
    login_failures_table(conn);
    let now = now_secs();
    // A failure long after the previous one starts a new count.
    conn.execute(
        "INSERT INTO login_failures(username_key,failures,last_failure) VALUES(?1,1,?2)
         ON CONFLICT(username_key) DO UPDATE SET
           failures = CASE WHEN ?2 - last_failure > ?3 THEN 1 ELSE failures + 1 END,
           last_failure = excluded.last_failure",
        params![login_key(username), now, LOGIN_FAILURE_WINDOW_SECS],
    ).ok();
}

pub(crate) fn clear_login_failures(conn: &Connection, username: &str) {
    login_failures_table(conn);
    conn.execute("DELETE FROM login_failures WHERE username_key=?1", params![login_key(username)]).ok();
}

/// After a wrong sign-in: the lockout message if this failure paused the account, a warning
/// when two or fewer attempts are left, otherwise the plain «wrong name or password».
fn failed_login(conn: &Connection, username: &str) -> AppError {
    record_login_failure(conn, username);
    if let Some(message) = lockout_message(conn, username) {
        // This failure paused the account: kept apart so «فحص البرنامج» can warn about it.
        log_audit(conn, Some(&login_name_for_log(conn, username)), "ACCOUNT_LOCKED", Some("session"), None, None, "Failure", None);
        return AppError::Validation(message);
    }
    let policy = crate::account::password_policy(conn);
    let left = (policy.max_failures as i64 - recent_failures(conn, username).0).max(0);
    match left {
        1 => AppError::Validation(format!("{WRONG_CREDENTIALS}. بقيت محاولة واحدة قبل إيقاف الدخول {}.", arabic_minutes(policy.lockout_minutes as u64))),
        2 => AppError::Validation(format!("{WRONG_CREDENTIALS}. بقيت محاولتان قبل إيقاف الدخول {}.", arabic_minutes(policy.lockout_minutes as u64))),
        _ => AppError::Unauthorized,
    }
}

/// A bcrypt hash of a random value, checked when the username does not exist so that the
/// response time does not reveal which usernames are valid.
fn dummy_password_hash() -> &'static str {
    static HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    HASH.get_or_init(|| {
        let mut random = [0u8; 16];
        OsRng.fill_bytes(&mut random);
        hash_password(&hex::encode(random)).unwrap_or_default()
    })
}

/// Arabic count agreement for minutes: 1 دقيقة واحدة, 2 دقيقتين, 3-10 دقائق, 11+ دقيقة.
fn arabic_minutes(minutes: u64) -> String {
    match minutes {
        1 => "دقيقة واحدة".into(),
        2 => "دقيقتين".into(),
        3..=10 => format!("{minutes} دقائق"),
        _ => format!("{minutes} دقيقة"),
    }
}

pub fn login(conn: &Connection, username: &str, password: &str) -> AppResult<User> {
    let username = username.trim();
    if username.is_empty() || username.len() > 64 || password.is_empty() || password.len() > 256 {
        return Err(AppError::Unauthorized);
    }
    if let Some(message) = lockout_message(conn, username) {
        log_audit(conn, Some(&login_name_for_log(conn, username)), "LOGIN", Some("session"), None, None, "Failure", Some("Account temporarily locked"));
        return Err(AppError::Validation(message));
    }
    // Names are matched without case, like «إضافة مستخدم» which refuses «HR.admin» next to «hr.admin».
    let row = match conn.query_row(
        "SELECT id,username,password,role,must_change_password,created_at FROM users WHERE username=?1 COLLATE NOCASE ORDER BY username=?1 DESC LIMIT 1",
        params![username],
        |r| Ok((
            r.get::<_,i64>(0)?, r.get::<_,String>(1)?, r.get::<_,String>(2)?,
            r.get::<_,String>(3)?, r.get::<_,bool>(4)?, r.get::<_,Option<String>>(5)?
        )),
    ) {
        Ok(row) => row,
        Err(_) => {
            let _ = verify_password(password, dummy_password_hash());
            log_audit(conn, Some(&login_name_for_log(conn, username)), "LOGIN", Some("session"), None, None, "Failure", Some("Unknown username"));
            return Err(failed_login(conn, username));
        }
    };
    let username = row.1.as_str();
    if !verify_password(password, &row.2)? {
        log_audit(conn, Some(username), "LOGIN", Some("session"), None, None, "Failure", Some("Invalid password"));
        return Err(failed_login(conn, username));
    }
    if !crate::integrity::user_trusted(conn, row.0) {
        log_audit(conn, Some(username), "LOGIN", Some("session"), None, None, "Failure", Some("Account modified outside the program"));
        return Err(AppError::Validation(crate::integrity::TAMPERED_ACCOUNT_MESSAGE.into()));
    }
    if user_disabled(conn, row.0) {
        log_audit(conn, Some(username), "LOGIN", Some("session"), None, None, "Failure", Some("Account disabled"));
        return Err(AppError::Validation(DISABLED_ACCOUNT_MESSAGE.into()));
    }
    clear_login_failures(conn, username);
    if !row.2.starts_with("$2") {
        conn.execute("UPDATE users SET password=?1 WHERE id=?2", params![hash_password(password)?, row.0])?;
    }
    let is_base = crate::account::is_base_admin(conn, username);
    let is_master = is_base || row.3 == "system_admin";
    log_activity(conn, username, "LOGIN", None, None, None, None);
    Ok(User {
        id: row.0, username: row.1.clone(), role: row.3.clone(), is_master,
        permissions: effective_permissions(conn, &row.3),
        must_change_password: row.4, created_at: row.5,
        disabled: false, trusted: true, last_login: None, is_base,
    })
}

/// The signed-in account again, for a window that was reloaded (F5, «تحديث») while the program kept
/// running: the session lives in Rust, so a reload does not sign the user out. Refused, like a new
/// sign-in, for an account that was removed, stopped, or changed outside the program since.
pub fn session_account(conn: &Connection, username: &str) -> AppResult<User> {
    let (id, name, role, must_change_password, created_at): (i64, String, String, bool, Option<String>) = conn.query_row(
        "SELECT id,username,role,must_change_password,created_at FROM users WHERE username=?1",
        params![username],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    ).map_err(|_| AppError::Unauthorized)?;
    if !crate::integrity::user_trusted(conn, id) || user_disabled(conn, id) {
        return Err(AppError::Unauthorized);
    }
    let is_base = crate::account::is_base_admin(conn, &name);
    let is_master = is_base || role == "system_admin";
    Ok(User {
        id, username: name, permissions: effective_permissions(conn, &role), role, is_master,
        must_change_password, created_at,
        disabled: false, trusted: true, last_login: None, is_base,
    })
}

pub fn change_password(conn: &Connection, username: &str, current_password: &str, new_password: &str) -> AppResult<User> {
    crate::account::validate_account_password(conn, username, new_password)?;
    if current_password == new_password {
        return Err(AppError::Validation("كلمة المرور الجديدة يجب أن تختلف عن الحالية".into()));
    }
    let stored: String = conn.query_row(
        "SELECT password FROM users WHERE username=?1", params![username], |r| r.get(0)
    ).map_err(|_| AppError::Unauthorized)?;
    if !verify_password(current_password, &stored)? {
        return Err(AppError::Unauthorized);
    }
    conn.execute(
        "UPDATE users SET password=?1, must_change_password=0 WHERE username=?2",
        params![hash_password(new_password)?, username],
    )?;
    log_activity(conn, username, "CHANGE_PASSWORD", Some("user"), None, Some(username), None);
    login(conn, username, new_password)
}

pub fn logout(conn: &Connection, username: &str) -> AppResult<()> {
    log_activity(conn, username, "LOGOUT", None, None, None, None);
    Ok(())
}

// ── Company ────────────────────────────────────────────────────────────────
/// The organisation's name is fixed, like the bundled logo, and matches it.
pub const COMPANY_NAME: &str = "الشركة العامة لإدارة المطارات والملاحة الجوية";

pub fn get_company_config(conn: &Connection) -> AppResult<CompanyConfig> {
    conn.query_row("SELECT company_name,department_name,division_name,logo_path FROM company_config WHERE id=1",
        [], |r| {
            let logo_path: Option<String> = r.get(3)?;
            let logo_full_path = logo_path.as_ref().map(|p| crate::scanner::effective_path(conn,p).unwrap_or_else(|_|storage_path(conn).join(p)).to_string_lossy().into_owned());
            Ok(CompanyConfig {
                company_name: { let _stored: String = r.get(0)?; COMPANY_NAME.into() },
                department_name:r.get(1)?,
                division_name:r.get(2)?,
                logo_path,
                logo_full_path,
            })
        })
        .map_err(Into::into)
}

pub fn update_company_config(conn: &Connection, user: &str, data: &CompanyConfigData) -> AppResult<CompanyConfig> {
    assert_permission(conn, user, "settings.manage")?;
    let names = |c: &CompanyConfig| serde_json::json!({
        "company_name": c.company_name, "department_name": c.department_name, "division_name": c.division_name,
    });
    let before = get_company_config(conn).map(|c| names(&c)).unwrap_or_default();
    let department = data.department_name.as_deref().unwrap_or("").trim();
    let division = data.division_name.as_deref().unwrap_or("").trim();
    crate::account::check_unit_names(department, division)?;
    // The organisation's name is fixed (COMPANY_NAME); only the section and unit change here.
    conn.execute("UPDATE company_config SET company_name=?1,department_name=?2,division_name=?3 WHERE id=1",
        params![COMPANY_NAME, department, division])?;
    let after = get_company_config(conn)?;
    let changes = changes_details(&before, &names(&after), &[]);
    log_activity(conn, user, "CHANGE_SETTING", Some("settings"), Some(1), Some("company_config"), changes.as_deref());
    Ok(after)
}

// The company logo is a fixed asset bundled with the frontend (src/assets/branding).
// There is deliberately no command to replace it; `logo_path` is kept only for
// backward compatibility with databases created by earlier releases.

// ── Employee number ────────────────────────────────────────────────────────
pub fn next_employee_number(conn: &Connection) -> AppResult<String> {
    let max: Option<String> = conn.query_row(
        "SELECT employee_number FROM employees WHERE employee_number LIKE 'GC-%' ORDER BY employee_number DESC LIMIT 1",
        [], |r| r.get(0)
    ).ok();
    let next_num = if let Some(s) = max {
        let n: u32 = s.trim_start_matches("GC-").parse().unwrap_or(0);
        n + 1
    } else { 1 };
    Ok(format!("GC-{:03}", next_num))
}

// ── Employees ──────────────────────────────────────────────────────────────
const EMP_COLS: &str = "id,employee_number,photo_path,full_name,mother_name,father_birthplace,mother_birthplace,
  gender,birthdate,birthplace,marital_status,blood_type,workplace,job_title,job_grade,
  hire_date,contract_type,department,division,phone,email,
  education_level,specialization,graduation_year,
  civil_id,civil_id_issuer,civil_id_issue_date,civil_id_expiry_date,
  residence_card_no,residence_card_issuer,residence_address,
  ration_card_no,ration_center_name,ration_center_no,ration_card_date,
  passport_no,passport_name,passport_issue_date,passport_expiry_date,
  airport_badge_no,airport_badge_expiry,ministry_badge_no,ministry_badge_expiry,
  vehicle_plate,vehicle_name,vehicle_color_model,vehicle_annual_no,
  spouse_name,spouse_mother_name,spouse_birthdate,marriage_date,
  family_members,attachment_paths,notes,is_active,created_at,updated_at,work_type_notes,work_schedule,
  civil_id_birthplace,civil_id_birthdate,civil_id_family_number,civil_id_front_path,civil_id_back_path,
  passport_type,passport_attachment_paths,residence_card_issue_date,residence_head_name,residence_form_no,
  residence_card_front_path,residence_card_back_path,ration_card_attachment_paths,
  airport_badge_issue_date,airport_badge_front_path,airport_badge_back_path,
  ministry_badge_issue_date,ministry_badge_front_path,ministry_badge_back_path,
  vehicle_color,vehicle_manufacture_year,vehicle_type,vehicle_annual_issue_date,vehicle_annual_expiry_date,vehicles,spouses,
  appointment_date,father_birthdate,mother_birthdate,name_parts,airport_badge_zones,residence_address_parts,job_step";

fn map_emp(r: &rusqlite::Row) -> rusqlite::Result<Employee> {
    Ok(Employee {
        id:r.get(0)?,employee_number:r.get(1)?,photo_path:r.get(2)?,full_name:r.get(3)?,
        photo_full_path:None,
        mother_name:r.get(4)?,father_birthplace:r.get(5)?,mother_birthplace:r.get(6)?,
        gender:r.get(7)?,birthdate:r.get(8)?,birthplace:r.get(9)?,marital_status:r.get(10)?,blood_type:r.get(11)?,
        workplace:r.get(12)?,job_title:r.get(13)?,job_grade:r.get(14)?,
        hire_date:r.get(15)?,contract_type:r.get(16)?,
        department:r.get(17)?,division:r.get(18)?,phone:r.get(19)?,email:r.get(20)?,
        education_level:r.get(21)?,specialization:r.get(22)?,graduation_year:r.get(23)?,
        civil_id:r.get(24)?,civil_id_issuer:r.get(25)?,civil_id_issue_date:r.get(26)?,civil_id_expiry_date:r.get(27)?,
        residence_card_no:r.get(28)?,residence_card_issuer:r.get(29)?,residence_address:r.get(30)?,
        ration_card_no:r.get(31)?,ration_center_name:r.get(32)?,ration_center_no:r.get(33)?,ration_card_date:r.get(34)?,
        passport_no:r.get(35)?,passport_name:r.get(36)?,passport_issue_date:r.get(37)?,passport_expiry_date:r.get(38)?,
        airport_badge_no:r.get(39)?,airport_badge_expiry:r.get(40)?,
        ministry_badge_no:r.get(41)?,ministry_badge_expiry:r.get(42)?,
        vehicle_plate:r.get(43)?,vehicle_name:r.get(44)?,vehicle_color_model:r.get(45)?,vehicle_annual_no:r.get(46)?,
        spouse_name:r.get(47)?,spouse_mother_name:r.get(48)?,spouse_birthdate:r.get(49)?,marriage_date:r.get(50)?,
        family_members:r.get(51)?,attachment_paths:r.get(52)?,notes:r.get(53)?,
        is_active:r.get(54)?,created_at:r.get(55)?,updated_at:r.get(56)?,
        work_type_notes:r.get(57)?,
        work_schedule:r.get(58)?,
        civil_id_birthplace:r.get(59)?,
        civil_id_birthdate:r.get(60)?,
        civil_id_family_number:r.get(61)?,
        civil_id_front_path:r.get(62)?,
        civil_id_back_path:r.get(63)?,
        passport_type:r.get(64)?,
        passport_attachment_paths:r.get(65)?,
        residence_card_issue_date:r.get(66)?,
        residence_head_name:r.get(67)?,
        residence_form_no:r.get(68)?,
        residence_card_front_path:r.get(69)?,
        residence_card_back_path:r.get(70)?,
        ration_card_attachment_paths:r.get(71)?,
        airport_badge_issue_date:r.get(72)?,
        airport_badge_front_path:r.get(73)?,
        airport_badge_back_path:r.get(74)?,
        ministry_badge_issue_date:r.get(75)?,
        ministry_badge_front_path:r.get(76)?,
        ministry_badge_back_path:r.get(77)?,
        vehicle_color:r.get(78)?,
        vehicle_manufacture_year:r.get(79)?,
        vehicle_type:r.get(80)?,
        vehicle_annual_issue_date:r.get(81)?,
        vehicle_annual_expiry_date:r.get(82)?,
        vehicles:r.get(83)?,
        spouses:r.get(84)?,
        appointment_date:r.get(85)?,
        father_birthdate:r.get(86)?,
        mother_birthdate:r.get(87)?,
        name_parts:r.get::<_, Option<String>>(88)?.and_then(|value| serde_json::from_str(&value).ok()),
        airport_badge_zones:r.get(89)?,
        residence_address_parts:r.get(90)?,
        job_step:r.get(91)?,
        residence_card_front_full_path:None,
        residence_card_back_full_path:None,
        airport_badge_front_full_path:None,
        airport_badge_back_full_path:None,
        ministry_badge_front_full_path:None,
        ministry_badge_back_full_path:None,
        passport_attachment_full_paths:Vec::new(),
        ration_card_attachment_full_paths:Vec::new(),
        civil_id_front_full_path:None,
        civil_id_back_full_path:None,
    })
}

fn attachment_full_path(conn: &Connection, relative_path: &Option<String>) -> Option<String> {
    let path = relative_path.as_deref().map(Path::new)?;
    if path.is_absolute() || path.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::Prefix(_))) {
        return None;
    }
    Some(crate::scanner::effective_path(conn, relative_path.as_deref()?).unwrap_or_else(|_| storage_path(conn).join(path)).to_string_lossy().into_owned())
}

fn row_text(row: &rusqlite::Row, index: usize) -> rusqlite::Result<Option<String>> {
    row.get(index)
}

fn optional_json_value(value: Option<String>) -> serde_json::Value {
    value.map(serde_json::Value::String).unwrap_or(serde_json::Value::Null)
}

fn repeating_array<F>(conn: &Connection, sql: &str, employee_id: i64, mapper: F) -> AppResult<Vec<serde_json::Value>>
where
    F: FnMut(&rusqlite::Row) -> rusqlite::Result<serde_json::Value>,
{
    let mut stmt = conn.prepare(sql)?;
    let values = stmt.query_map(params![employee_id], mapper)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(AppError::from)?;
    Ok(values)
}

fn load_employee_spouses(conn: &Connection, employee_id: i64) -> AppResult<Vec<serde_json::Value>> {
    repeating_array(conn,
        "SELECT civil_id,name,mother_name,gender,birthplace,birthdate,issue_date,expiry_date,issuer,blood_type,marriage_date,national_card_front_path,national_card_back_path,name_parts
         FROM employee_spouses WHERE employee_id=?1 ORDER BY sort_order,id",
        employee_id,
        |row| {
            let front = row_text(row, 11)?;
            let back = row_text(row, 12)?;
            Ok(serde_json::json!({
                "civil_id": optional_json_value(row_text(row, 0)?),
                "name": optional_json_value(row_text(row, 1)?),
                "mother_name": optional_json_value(row_text(row, 2)?),
                "gender": optional_json_value(row_text(row, 3)?),
                "birthplace": optional_json_value(row_text(row, 4)?),
                "birthdate": optional_json_value(row_text(row, 5)?),
                "issue_date": optional_json_value(row_text(row, 6)?),
                "expiry_date": optional_json_value(row_text(row, 7)?),
                "issuer": optional_json_value(row_text(row, 8)?),
                "blood_type": optional_json_value(row_text(row, 9)?),
                "marriage_date": optional_json_value(row_text(row, 10)?),
                "name_parts": serde_json::Value::Object(crate::names::parts_object(row_text(row, 13)?.as_deref())),
                "national_card_front_path": optional_json_value(front.clone()),
                "national_card_back_path": optional_json_value(back.clone()),
                "national_card_front_full_path": optional_json_value(attachment_full_path(conn, &front)),
                "national_card_back_full_path": optional_json_value(attachment_full_path(conn, &back)),
            }))
        })
}

fn load_employee_family_members(conn: &Connection, employee_id: i64) -> AppResult<Vec<serde_json::Value>> {
    repeating_array(conn,
        "SELECT civil_id,name,gender,birthplace,birthdate,issue_date,expiry_date,issuer,blood_type,national_card_front_path,national_card_back_path,name_parts,relation
         FROM employee_family_members WHERE employee_id=?1 ORDER BY sort_order,id",
        employee_id,
        |row| {
            let front = row_text(row, 9)?;
            let back = row_text(row, 10)?;
            Ok(serde_json::json!({
                "civil_id": optional_json_value(row_text(row, 0)?),
                "name": optional_json_value(row_text(row, 1)?),
                "gender": optional_json_value(row_text(row, 2)?),
                "birthplace": optional_json_value(row_text(row, 3)?),
                "birthdate": optional_json_value(row_text(row, 4)?),
                "issue_date": optional_json_value(row_text(row, 5)?),
                "expiry_date": optional_json_value(row_text(row, 6)?),
                "issuer": optional_json_value(row_text(row, 7)?),
                "blood_type": optional_json_value(row_text(row, 8)?),
                "name_parts": serde_json::Value::Object(crate::names::parts_object(row_text(row, 11)?.as_deref())),
                "relation": optional_json_value(row_text(row, 12)?),
                "national_card_front_path": optional_json_value(front.clone()),
                "national_card_back_path": optional_json_value(back.clone()),
                "national_card_front_full_path": optional_json_value(attachment_full_path(conn, &front)),
                "national_card_back_full_path": optional_json_value(attachment_full_path(conn, &back)),
            }))
        })
}

fn load_employee_vehicles(conn: &Connection, employee_id: i64) -> AppResult<Vec<serde_json::Value>> {
    repeating_array(conn,
        "SELECT plate,brand,type,color,annual_no,issue_date,expiry_date,annual_front_path,annual_back_path,governorate,plate_category,chassis_no,model_year FROM employee_vehicles WHERE employee_id=?1 ORDER BY sort_order,id",
        employee_id,
        |row| {
            let front = row_text(row, 7)?;
            let back = row_text(row, 8)?;
            Ok(serde_json::json!({
                "plate": optional_json_value(row_text(row, 0)?),
                "brand": optional_json_value(row_text(row, 1)?),
                "type": optional_json_value(row_text(row, 2)?),
                "color": optional_json_value(row_text(row, 3)?),
                "annual_no": optional_json_value(row_text(row, 4)?),
                "issue_date": optional_json_value(row_text(row, 5)?),
                "expiry_date": optional_json_value(row_text(row, 6)?),
                "annual_front_path": optional_json_value(front.clone()),
                "annual_back_path": optional_json_value(back.clone()),
                "governorate": optional_json_value(row_text(row, 9)?),
                "plate_category": optional_json_value(row_text(row, 10)?),
                "chassis_no": optional_json_value(row_text(row, 11)?),
                "model_year": optional_json_value(row_text(row, 12)?),
                "annual_front_full_path": optional_json_value(attachment_full_path(conn, &front)),
                "annual_back_full_path": optional_json_value(attachment_full_path(conn, &back)),
            }))
        })
}

fn load_employee_attachment_paths(conn: &Connection, employee_id: i64, kind: &str) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT file_path FROM employee_attachments WHERE employee_id=?1 AND kind=?2 ORDER BY sort_order,id"
    )?;
    let paths = stmt.query_map(params![employee_id, kind], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()
        .map_err(AppError::from)?;
    Ok(paths)
}

fn add_employee_full_paths(conn: &Connection, employee: &mut Employee) {
    employee.photo_full_path = attachment_full_path(conn, &employee.photo_path);
    employee.civil_id_front_full_path = attachment_full_path(conn, &employee.civil_id_front_path);
    employee.civil_id_back_full_path = attachment_full_path(conn, &employee.civil_id_back_path);
    employee.residence_card_front_full_path = attachment_full_path(conn, &employee.residence_card_front_path);
    employee.residence_card_back_full_path = attachment_full_path(conn, &employee.residence_card_back_path);
    employee.airport_badge_front_full_path = attachment_full_path(conn, &employee.airport_badge_front_path);
    employee.airport_badge_back_full_path = attachment_full_path(conn, &employee.airport_badge_back_path);
    employee.ministry_badge_front_full_path = attachment_full_path(conn, &employee.ministry_badge_front_path);
    employee.ministry_badge_back_full_path = attachment_full_path(conn, &employee.ministry_badge_back_path);
    let paths: Vec<String> = employee.passport_attachment_paths.as_deref()
        .and_then(|value| serde_json::from_str(value).ok())
        .unwrap_or_default();
    employee.passport_attachment_full_paths = paths.iter().take(1)
        .filter_map(|path| attachment_full_path(conn, &Some(path.clone())))
        .collect();
    let ration_paths: Vec<String> = employee.ration_card_attachment_paths.as_deref()
        .and_then(|value| serde_json::from_str(value).ok())
        .unwrap_or_default();
    employee.ration_card_attachment_full_paths = ration_paths.iter().take(1)
        .filter_map(|path| attachment_full_path(conn, &Some(path.clone())))
        .collect();
    if let Ok(spouses) = load_employee_spouses(conn, employee.id) {
        employee.spouses = serde_json::to_string(&spouses).ok();
    }
    if let Ok(members) = load_employee_family_members(conn, employee.id) {
        employee.family_members = serde_json::to_string(&members).ok();
    }
    if let Ok(vehicles) = load_employee_vehicles(conn, employee.id) {
        employee.vehicles = serde_json::to_string(&vehicles).ok();
    }
    if let Ok(paths) = load_employee_attachment_paths(conn, employee.id, "general") {
        employee.attachment_paths = serde_json::to_string(&paths).ok();
    }
    if let Ok(paths) = load_employee_attachment_paths(conn, employee.id, "passport") {
        employee.passport_attachment_paths = serde_json::to_string(&paths).ok();
        employee.passport_attachment_full_paths = paths.iter().take(1)
            .filter_map(|path| attachment_full_path(conn, &Some(path.clone())))
            .collect();
    }
    if let Ok(paths) = load_employee_attachment_paths(conn, employee.id, "ration_card") {
        employee.ration_card_attachment_paths = serde_json::to_string(&paths).ok();
        employee.ration_card_attachment_full_paths = paths.iter().take(1)
            .filter_map(|path| attachment_full_path(conn, &Some(path.clone())))
            .collect();
    }
}

fn validate_passport_type(passport_type: &Option<String>) -> AppResult<()> {
    if passport_type.as_deref().is_some_and(|value| !["P", "D", "S"].contains(&value)) {
        return Err(AppError::Validation("passport_type must be P, D, or S".into()));
    }
    Ok(())
}

fn validate_json_array(value: &Option<String>, field: &str) -> AppResult<()> {
    if let Some(value) = value {
        if serde_json::from_str::<Vec<serde_json::Value>>(value).is_err() {
            return Err(AppError::Validation(format!("{field} must be a valid JSON array")));
        }
    }
    Ok(())
}

fn validate_spouses(data: &EmployeeData) -> AppResult<()> {
    let Some(value) = data.spouses.as_deref() else { return Ok(()); };
    let spouses: Vec<serde_json::Value> = serde_json::from_str(value)
        .map_err(|_| AppError::Validation("spouses must be a valid JSON array".into()))?;
    // Same statuses as the «الزوج / الزوجات» section of the employee file (spouseSectionConfig).
    let has_spouse_section = matches!(data.marital_status.as_deref(), Some("متزوج" | "أرمل" | "ارمل" | "مطلق"));
    let max = if has_spouse_section && data.gender.as_deref() == Some("أنثى") {
        1
    } else {
        4
    };
    if spouses.len() > max {
        return Err(AppError::Validation(if max == 1 {
            "للموظفة زوج واحد فقط. احذف السجل الزائد في «أفراد الأسرة» ثم احفظ".into()
        } else {
            format!("لا يمكن تسجيل أكثر من {max} زوجات")
        }));
    }
    Ok(())
}

/// The single-vehicle columns of `employees` stay empty: vehicles live in `employee_vehicles`
/// (moved there by schema v10). Whatever an older form sends for them is not stored.
const NO_TEXT: Option<&str> = None;

fn validate_employee_data(data: &EmployeeData) -> AppResult<()> {
    if data.full_name.trim().is_empty() || data.full_name.chars().count() > 200 {
        return Err(AppError::Validation("Enter a valid employee name".into()));
    }
    if data.is_active.is_some_and(|value| value != 0 && value != 1) {
        return Err(AppError::Validation("Employee status must be active or inactive".into()));
    }
    validate_passport_type(&data.passport_type)?;
    validate_spouses(data)?;
    validate_json_array(&data.family_members, "family_members")?;
    validate_json_array(&data.vehicles, "vehicles")?;
    Ok(())
}

fn value_string(value: &serde_json::Value, key: &str) -> Option<String> {
    value.get(key)
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Stored name parts of the spouse / family rows of one employee, by position.
fn stored_row_parts(conn: &Connection, table: &str, employee_id: i64) -> AppResult<Vec<serde_json::Map<String, serde_json::Value>>> {
    let mut stmt = conn.prepare(&format!("SELECT name_parts FROM {table} WHERE employee_id=?1 ORDER BY sort_order,id"))?;
    let rows = stmt.query_map(params![employee_id], |r| r.get::<_, Option<String>>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.iter().map(|value| crate::names::parts_object(value.as_deref())).collect())
}

/// Resolves the split names of one spouse / family JSON record. Returns the combined
/// names (in `fields` order) and the `name_parts` JSON to store.
fn resolve_row_names(record: &serde_json::Value, stored: Option<&serde_json::Map<String, serde_json::Value>>, fields: &[&str]) -> (Vec<Option<String>>, Option<String>) {
    let sent = crate::names::parts_from_value(record.get("name_parts"));
    let mut parts = serde_json::Map::new();
    let mut names = Vec::new();
    for field in fields {
        let (text, value) = crate::names::resolve_arabic(sent.get(*field), stored.and_then(|s| s.get(*field)), value_string(record, field).as_deref());
        if let Some(value) = value { parts.insert(field.to_string(), value); }
        names.push(text);
    }
    (names, (!parts.is_empty()).then(|| serde_json::Value::Object(parts).to_string()))
}

/// Attachment paths the rows of one table of this employee hold now.
fn stored_row_paths(conn: &Connection, table: &str, columns: [&str; 2], employee_id: i64) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {a} FROM {table} WHERE employee_id=?1 AND {a} IS NOT NULL UNION SELECT {b} FROM {table} WHERE employee_id=?1 AND {b} IS NOT NULL",
        a = columns[0], b = columns[1]))?;
    let paths = stmt.query_map(params![employee_id], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(paths)
}

const SPOUSE_FILES: (&str, [&str; 2]) = ("employee_spouses", ["national_card_front_path", "national_card_back_path"]);
const FAMILY_FILES: (&str, [&str; 2]) = ("employee_family_members", ["national_card_front_path", "national_card_back_path"]);
const VEHICLE_FILES: (&str, [&str; 2]) = ("employee_vehicles", ["annual_front_path", "annual_back_path"]);

/// Every spouse / family / vehicle attachment path of one employee.
fn employee_row_paths(conn: &Connection, employee_id: i64) -> AppResult<std::collections::HashSet<String>> {
    let mut paths = std::collections::HashSet::new();
    for (table, columns) in [SPOUSE_FILES, FAMILY_FILES, VEHICLE_FILES] {
        paths.extend(stored_row_paths(conn, table, columns, employee_id)?);
    }
    Ok(paths)
}

/// The stored attachment paths that the form's spouse / family / vehicle lists no longer hold:
/// their rows were removed. (A path moves with its row when an earlier row is removed.)
fn removed_row_paths(conn: &Connection, employee_id: i64, d: &EmployeeData) -> AppResult<Vec<String>> {
    let stored = employee_row_paths(conn, employee_id)?;
    let mut sent = std::collections::HashSet::new();
    for (json, keys) in [
        (d.spouses.as_deref(), SPOUSE_FILES.1), (d.family_members.as_deref(), FAMILY_FILES.1), (d.vehicles.as_deref(), VEHICLE_FILES.1),
    ] {
        let rows: Vec<serde_json::Value> = serde_json::from_str(json.unwrap_or("[]")).unwrap_or_default();
        for row in &rows {
            for key in keys { if let Some(path) = value_string(row, key) { sent.insert(path); } }
        }
    }
    let mut removed: Vec<String> = stored.into_iter().filter(|path| !sent.contains(path)).collect();
    removed.sort();
    Ok(removed)
}

fn replace_employee_spouses(conn: &Connection, employee_id: i64, spouses_json: &str) -> AppResult<()> {
    let stored = stored_row_parts(conn, "employee_spouses", employee_id)?;
    // Card images are uploaded by their own command: a row keeps only a path this employee's
    // spouses already had (as for vehicles); anything else the form sends is dropped.
    let files = stored_row_paths(conn, SPOUSE_FILES.0, SPOUSE_FILES.1, employee_id)?;
    let kept = |row: &serde_json::Value, key: &str| value_string(row, key).filter(|path| files.contains(path));
    conn.execute("DELETE FROM employee_spouses WHERE employee_id=?1", params![employee_id])?;
    let spouses: Vec<serde_json::Value> = serde_json::from_str(spouses_json).unwrap_or_default();
    for (index, spouse) in spouses.iter().enumerate() {
        let (names, name_parts) = resolve_row_names(spouse, stored.get(index), &crate::names::SPOUSE_ARABIC);
        conn.execute(
            "INSERT INTO employee_spouses(employee_id,sort_order,civil_id,name,mother_name,gender,birthplace,birthdate,issue_date,expiry_date,issuer,blood_type,marriage_date,national_card_front_path,national_card_back_path,name_parts)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
            params![
                employee_id, index as i64,
                value_string(spouse, "civil_id"), names[0], names[1],
                value_string(spouse, "gender"), value_string(spouse, "birthplace"), value_string(spouse, "birthdate"),
                value_string(spouse, "issue_date"), value_string(spouse, "expiry_date"), value_string(spouse, "issuer"),
                value_string(spouse, "blood_type"), value_string(spouse, "marriage_date"),
                kept(spouse, "national_card_front_path"), kept(spouse, "national_card_back_path"),
                name_parts,
            ],
        )?;
    }
    // The legacy single-spouse columns mirror the first spouse (reports read them).
    if !spouses.is_empty() {
        conn.execute(
            "UPDATE employees SET spouse_name=(SELECT name FROM employee_spouses WHERE employee_id=?1 AND sort_order=0),
                                  spouse_mother_name=(SELECT mother_name FROM employee_spouses WHERE employee_id=?1 AND sort_order=0)
             WHERE id=?1",
            params![employee_id],
        )?;
    }
    Ok(())
}

fn replace_employee_family_members(conn: &Connection, employee_id: i64, family_json: &str) -> AppResult<()> {
    let stored = stored_row_parts(conn, "employee_family_members", employee_id)?;
    let files = stored_row_paths(conn, FAMILY_FILES.0, FAMILY_FILES.1, employee_id)?;
    let kept = |row: &serde_json::Value, key: &str| value_string(row, key).filter(|path| files.contains(path));
    conn.execute("DELETE FROM employee_family_members WHERE employee_id=?1", params![employee_id])?;
    let members: Vec<serde_json::Value> = serde_json::from_str(family_json).unwrap_or_default();
    for (index, member) in members.iter().enumerate() {
        let (names, name_parts) = resolve_row_names(member, stored.get(index), &crate::names::FAMILY_ARABIC);
        conn.execute(
            "INSERT INTO employee_family_members(employee_id,sort_order,civil_id,name,gender,birthplace,birthdate,issue_date,expiry_date,issuer,blood_type,national_card_front_path,national_card_back_path,name_parts,relation)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![
                employee_id, index as i64,
                value_string(member, "civil_id"), names[0], value_string(member, "gender"),
                value_string(member, "birthplace"), value_string(member, "birthdate"), value_string(member, "issue_date"),
                value_string(member, "expiry_date"), value_string(member, "issuer"), value_string(member, "blood_type"),
                kept(member, "national_card_front_path"), kept(member, "national_card_back_path"),
                name_parts, value_string(member, "relation"),
            ],
        )?;
    }
    Ok(())
}

fn replace_employee_vehicles(conn: &Connection, employee_id: i64, vehicles_json: &str) -> AppResult<()> {
    // Registration images are uploaded by their own command. A saved row may only keep a path
    // this employee's vehicles already had (rows can move when one is removed); anything else
    // the form sends is dropped.
    let stored = stored_row_paths(conn, VEHICLE_FILES.0, VEHICLE_FILES.1, employee_id)?;
    let kept = |vehicle: &serde_json::Value, key: &str| value_string(vehicle, key).filter(|path| stored.contains(path));
    conn.execute("DELETE FROM employee_vehicles WHERE employee_id=?1", params![employee_id])?;
    let vehicles: Vec<serde_json::Value> = serde_json::from_str(vehicles_json).unwrap_or_default();
    for (index, vehicle) in vehicles.iter().enumerate() {
        conn.execute(
            "INSERT INTO employee_vehicles(employee_id,sort_order,plate,brand,type,color,annual_no,issue_date,expiry_date,annual_front_path,annual_back_path,governorate,plate_category,chassis_no,model_year)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![
                employee_id, index as i64,
                value_string(vehicle, "plate"), value_string(vehicle, "brand"), value_string(vehicle, "type"),
                value_string(vehicle, "color"), value_string(vehicle, "annual_no"),
                value_string(vehicle, "issue_date"), value_string(vehicle, "expiry_date"),
                kept(vehicle, "annual_front_path"), kept(vehicle, "annual_back_path"),
                value_string(vehicle, "governorate"), value_string(vehicle, "plate_category"),
                value_string(vehicle, "chassis_no"), value_string(vehicle, "model_year"),
            ],
        )?;
    }
    Ok(())
}

fn replace_employee_repeating_data(conn: &Connection, employee_id: i64, data: &EmployeeData) -> AppResult<()> {
    let before = employee_row_paths(conn, employee_id)?;
    replace_employee_spouses(conn, employee_id, data.spouses.as_deref().unwrap_or("[]"))?;
    replace_employee_family_members(conn, employee_id, data.family_members.as_deref().unwrap_or("[]"))?;
    replace_employee_vehicles(conn, employee_id, data.vehicles.as_deref().unwrap_or("[]"))?;
    // The images of a removed spouse, family member or vehicle go with it (as when one image is
    // deleted), so no card image stays on disk after its row is gone.
    let after = employee_row_paths(conn, employee_id)?;
    for path in before.difference(&after) {
        if let Ok(relative) = crate::files::safe_relative_path(path) {
            crate::scanner::cleanup_metadata_file(conn, &relative.to_string_lossy());
        }
    }
    Ok(())
}

pub fn list_employees(conn: &Connection) -> AppResult<Vec<Employee>> {
    let mut stmt = conn.prepare(&format!("SELECT {} FROM employees ORDER BY full_name", EMP_COLS))?;
    let mut result = stmt.query_map([], map_emp)?.collect::<rusqlite::Result<Vec<_>>>()?;
    for employee in &mut result {
        add_employee_full_paths(conn, employee);
    }
    Ok(result)
}

pub fn get_employee(conn: &Connection, id: i64) -> AppResult<Employee> {
    let mut employee = conn.query_row(&format!("SELECT {} FROM employees WHERE id=?1", EMP_COLS), params![id], map_emp)
        .map_err(|_| AppError::NotFound)?;
    add_employee_full_paths(conn, &mut employee);
    Ok(employee)
}

/// Rebuilds the employee's combined names from their parts (see names.rs) and returns the
/// data to save plus the `name_parts` JSON to store beside it.
/// Every employee is in the department set in Settings: when one is set there, it is the
/// employee's department, whatever the screen sent (a department read from an ID is only a check).
fn fix_department(conn: &Connection, d: &mut EmployeeData) {
    let fixed: Option<String> = conn.query_row("SELECT department_name FROM company_config WHERE id=1", [], |r| r.get(0)).ok().flatten();
    if let Some(name) = fixed.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()) {
        d.department = Some(name);
    }
}

fn resolve_employee_names(conn: &Connection, id: Option<i64>, d: &EmployeeData) -> AppResult<(EmployeeData, String)> {
    let stored = match id {
        Some(id) => conn.query_row("SELECT name_parts FROM employees WHERE id=?1", params![id], |r| r.get::<_, Option<String>>(0))
            .map_err(|_| AppError::NotFound)?,
        None => None,
    };
    let stored = crate::names::parts_object(stored.as_deref());
    let sent = crate::names::parts_from_value(d.name_parts.as_ref());
    let mut data = d.clone();
    let mut parts = serde_json::Map::new();
    let mut apply = |field: &str, text: Option<String>, passport: bool| -> Option<String> {
        let resolve = if passport { crate::names::resolve_passport } else { crate::names::resolve_arabic };
        let (combined, value) = resolve(sent.get(field), stored.get(field), text.as_deref());
        if let Some(value) = value { parts.insert(field.to_string(), value); }
        combined
    };
    data.full_name = apply("full_name", Some(d.full_name.clone()), false).unwrap_or_default();
    data.mother_name = apply("mother_name", d.mother_name.clone(), false);
    data.residence_head_name = apply("residence_head_name", d.residence_head_name.clone(), false);
    data.passport_name = apply("passport_name", d.passport_name.clone(), true);
    Ok((data, serde_json::Value::Object(parts).to_string()))
}

/// The employee number is typed by hand and must belong to one employee only.
fn check_employee_number(conn: &Connection, id: Option<i64>, d: &mut EmployeeData) -> AppResult<()> {
    let number = d.employee_number.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    if let Some(number) = &number {
        if number.chars().count() > 50 {
            return Err(AppError::Validation("الرقم الوظيفي طويل جداً".into()));
        }
        let taken: Option<String> = conn.query_row(
            "SELECT full_name FROM employees WHERE employee_number=?1 AND id<>?2",
            params![number, id.unwrap_or(-1)], |r| r.get(0)).optional()?;
        if let Some(name) = taken {
            return Err(AppError::Validation(format!("الرقم الوظيفي {number} مسجّل للموظف {name}")));
        }
    }
    d.employee_number = number;
    Ok(())
}

pub fn create_employee(conn: &Connection, d: &EmployeeData, username: &str) -> AppResult<Employee> {
    assert_permission(conn, username, "employees.create")?;
    let (mut d, name_parts) = resolve_employee_names(conn, None, d)?;
    fix_department(conn, &mut d);
    check_employee_number(conn, None, &mut d)?;
    let d = &d;
    validate_employee_data(d)?;
    conn.execute("INSERT INTO employees(employee_number,full_name,mother_name,father_birthplace,mother_birthplace,
      gender,birthdate,birthplace,marital_status,blood_type,workplace,job_title,job_grade,
      hire_date,contract_type,department,division,phone,email,
      education_level,specialization,graduation_year,
      civil_id,civil_id_issuer,civil_id_issue_date,civil_id_expiry_date,
      residence_card_no,residence_card_issuer,residence_address,
      ration_card_no,ration_center_name,ration_center_no,ration_card_date,
      passport_no,passport_name,passport_issue_date,passport_expiry_date,
      airport_badge_no,airport_badge_expiry,ministry_badge_no,ministry_badge_expiry,
      vehicle_plate,vehicle_name,vehicle_color_model,vehicle_annual_no,
      spouse_name,spouse_mother_name,spouse_birthdate,marriage_date,
      family_members,notes,is_active,work_type_notes,work_schedule,
      civil_id_birthplace,civil_id_birthdate,civil_id_family_number,passport_type,
      residence_card_issue_date,residence_head_name,residence_form_no,
      airport_badge_issue_date,ministry_badge_issue_date,vehicle_color,vehicle_manufacture_year,vehicle_type,
      vehicle_annual_issue_date,vehicle_annual_expiry_date,vehicles,spouses,appointment_date,
      father_birthdate,mother_birthdate,airport_badge_zones)
    VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,
           ?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35,?36,?37,?38,
           ?39,?40,?41,?42,?43,?44,?45,?46,?47,?48,?49,?50,?51,?52,?53,?54,?55,?56,?57,?58,
           ?59,?60,?61,?62,?63,?64,?65,?66,?67,?68,?69,?70,?71,?72,?73,?74)",
    params![d.employee_number,d.full_name.trim(),d.mother_name,d.father_birthplace,d.mother_birthplace,
      d.gender,d.birthdate,d.birthplace,d.marital_status,d.blood_type,
      d.workplace,d.job_title,d.job_grade,d.hire_date,d.contract_type,d.department,d.division,d.phone,d.email,
      d.education_level,d.specialization,d.graduation_year,
      d.civil_id,d.civil_id_issuer,d.civil_id_issue_date,d.civil_id_expiry_date,
      d.residence_card_no,d.residence_card_issuer,d.residence_address,
      d.ration_card_no,d.ration_center_name,d.ration_center_no,d.ration_card_date,
      d.passport_no,d.passport_name,d.passport_issue_date,d.passport_expiry_date,
      d.airport_badge_no,d.airport_badge_expiry,d.ministry_badge_no,d.ministry_badge_expiry,
      NO_TEXT,NO_TEXT,NO_TEXT,NO_TEXT,
      d.spouse_name,d.spouse_mother_name,d.spouse_birthdate,d.marriage_date,
      d.family_members.as_deref().unwrap_or("[]"),d.notes,d.is_active.unwrap_or(1),d.work_type_notes,d.work_schedule,
      d.civil_id_birthplace,d.civil_id_birthdate,d.civil_id_family_number,d.passport_type,
      d.residence_card_issue_date,d.residence_head_name,d.residence_form_no,
      d.airport_badge_issue_date,d.ministry_badge_issue_date,NO_TEXT,NO_TEXT,NO_TEXT,
      NO_TEXT,NO_TEXT,d.vehicles.as_deref().unwrap_or("[]"),
      d.spouses.as_deref().unwrap_or("[]"),d.appointment_date,d.father_birthdate,d.mother_birthdate,d.airport_badge_zones])?;
    let id = conn.last_insert_rowid();
    conn.execute("UPDATE employees SET name_parts=?1, residence_address_parts=?2, job_step=?3 WHERE id=?4",
        params![name_parts, address_parts(d), d.job_step.as_deref().map(str::trim).filter(|v| !v.is_empty()), id])?;
    replace_employee_repeating_data(conn, id, d)?;
    log_activity(conn, username, "CREATE_EMPLOYEE", Some("employee"), Some(id), Some(d.full_name.trim()), None);
    get_employee(conn, id)
}

/// The address parts as stored: a JSON object only, so a malformed value is not kept.
fn address_parts(d: &EmployeeData) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(d.residence_address_parts.as_deref()?).ok()?;
    value.is_object().then(|| value.to_string())
}

/// Fields kept out of the audit log's list of changes: bookkeeping and derived values.
const EMPLOYEE_AUDIT_SKIP: &[&str] = &["id", "created_at", "updated_at", "name_parts", "residence_address_parts"];

pub fn update_employee(conn: &Connection, id: i64, d: &EmployeeData, username: &str) -> AppResult<Employee> {
    assert_permission(conn, username, "employees.edit")?;
    let before = get_employee(conn, id).ok().and_then(|e| serde_json::to_value(e).ok()).unwrap_or_default();
    let (mut d, name_parts) = resolve_employee_names(conn, Some(id), d)?;
    fix_department(conn, &mut d);
    check_employee_number(conn, Some(id), &mut d)?;
    let d = &d;
    validate_employee_data(d)?;
    // Removing a spouse, family member or vehicle that has attachments deletes those images,
    // so it needs the same permission as deleting an attachment.
    if !removed_row_paths(conn, id, d)?.is_empty() && assert_permission(conn, username, "documents.delete").is_err() {
        return Err(AppError::Validation("حذف زوج/زوجة أو فرد أو مركبة لها مرفقات يحتاج إلى «مسؤول». أعد الصف أو اطلب ذلك من المسؤول".into()));
    }
    conn.execute("UPDATE employees SET employee_number=?1,full_name=?2,mother_name=?3,father_birthplace=?4,
      mother_birthplace=?5,gender=?6,birthdate=?7,birthplace=?8,marital_status=?9,blood_type=?10,
      workplace=?11,job_title=?12,job_grade=?13,hire_date=?14,contract_type=?15,
      department=?16,division=?17,phone=?18,email=?19,education_level=?20,specialization=?21,graduation_year=?22,
      civil_id=?23,civil_id_issuer=?24,civil_id_issue_date=?25,civil_id_expiry_date=?26,
      residence_card_no=?27,residence_card_issuer=?28,residence_address=?29,
      ration_card_no=?30,ration_center_name=?31,ration_center_no=?32,ration_card_date=?33,
      passport_no=?34,passport_name=?35,passport_issue_date=?36,passport_expiry_date=?37,
      airport_badge_no=?38,airport_badge_expiry=?39,ministry_badge_no=?40,ministry_badge_expiry=?41,
      vehicle_plate=?42,vehicle_name=?43,vehicle_color_model=?44,vehicle_annual_no=?45,
      spouse_name=?46,spouse_mother_name=?47,spouse_birthdate=?48,marriage_date=?49,
      family_members=?50,notes=?51,is_active=?52,work_type_notes=?53,work_schedule=?54,
      civil_id_birthplace=?55,civil_id_birthdate=?56,civil_id_family_number=?57,passport_type=?58,
      residence_card_issue_date=?59,residence_head_name=?60,residence_form_no=?61,
      airport_badge_issue_date=?62,ministry_badge_issue_date=?63,
      vehicle_color=?64,vehicle_manufacture_year=?65,vehicle_type=?66,
      vehicle_annual_issue_date=?67,vehicle_annual_expiry_date=?68,
      vehicles=?69,spouses=?70,appointment_date=?71,father_birthdate=?72,mother_birthdate=?73,
      airport_badge_zones=?74,updated_at=datetime('now') WHERE id=?75",
    params![d.employee_number,d.full_name.trim(),d.mother_name,d.father_birthplace,d.mother_birthplace,
      d.gender,d.birthdate,d.birthplace,d.marital_status,d.blood_type,
      d.workplace,d.job_title,d.job_grade,d.hire_date,d.contract_type,d.department,d.division,d.phone,d.email,
      d.education_level,d.specialization,d.graduation_year,
      d.civil_id,d.civil_id_issuer,d.civil_id_issue_date,d.civil_id_expiry_date,
      d.residence_card_no,d.residence_card_issuer,d.residence_address,
      d.ration_card_no,d.ration_center_name,d.ration_center_no,d.ration_card_date,
      d.passport_no,d.passport_name,d.passport_issue_date,d.passport_expiry_date,
      d.airport_badge_no,d.airport_badge_expiry,d.ministry_badge_no,d.ministry_badge_expiry,
      NO_TEXT,NO_TEXT,NO_TEXT,NO_TEXT,
      d.spouse_name,d.spouse_mother_name,d.spouse_birthdate,d.marriage_date,
      d.family_members.as_deref().unwrap_or("[]"),d.notes,d.is_active.unwrap_or(1),d.work_type_notes,d.work_schedule,
      d.civil_id_birthplace,d.civil_id_birthdate,d.civil_id_family_number,d.passport_type,
      d.residence_card_issue_date,d.residence_head_name,d.residence_form_no,
      d.airport_badge_issue_date,d.ministry_badge_issue_date,NO_TEXT,NO_TEXT,NO_TEXT,
      NO_TEXT,NO_TEXT,d.vehicles.as_deref().unwrap_or("[]"),
      d.spouses.as_deref().unwrap_or("[]"),d.appointment_date,d.father_birthdate,d.mother_birthdate,d.airport_badge_zones,id])?;
    conn.execute("UPDATE employees SET name_parts=?1, residence_address_parts=?2, job_step=?3 WHERE id=?4",
        params![name_parts, address_parts(d), d.job_step.as_deref().map(str::trim).filter(|v| !v.is_empty()), id])?;
    replace_employee_repeating_data(conn, id, d)?;
    let after = get_employee(conn, id)?;
    let changes = changes_details(&before, &serde_json::to_value(&after).unwrap_or_default(), EMPLOYEE_AUDIT_SKIP);
    log_activity(conn, username, "UPDATE_EMPLOYEE", Some("employee"), Some(id), Some(d.full_name.trim()), changes.as_deref());
    Ok(after)
}

/// Names whose automatic split is unsure, for the "مراجعة الأسماء" screen.
pub fn list_name_review(conn: &Connection, username: &str) -> AppResult<Vec<crate::names::ReviewItem>> {
    assert_permission(conn, username, "employees.edit")?;
    Ok(crate::names::list_review(conn)?)
}

/// Saves the corrected parts of one reviewed name and clears its review flag.
pub fn save_name_review(conn: &Connection, employee_id: i64, owner: &str, index: i64, field: &str, parts: &serde_json::Value, username: &str) -> AppResult<String> {
    assert_permission(conn, username, "employees.edit")?;
    let combined = crate::names::save_review(conn, employee_id, owner, index, field, parts).map_err(AppError::Validation)?;
    log_activity(conn, username, "REVIEW_NAME", Some("employee"), Some(employee_id), Some(&format!("{owner}/{field}: {combined}")), None);
    Ok(combined)
}

pub fn delete_employee(conn: &Connection, id: i64, username: &str) -> AppResult<()> {
    assert_permission(conn, username, "employees.delete")?;
    let name: String = conn.query_row("SELECT full_name FROM employees WHERE id=?1", params![id], |r| r.get(0))
        .unwrap_or_default();
    let details = audit_details(conn, Some("employee"), Some(id), None);
    // The archive documents linked to this employee keep the name, shown as «موظف محذوف».
    conn.execute("INSERT INTO general_doc_deleted_employees(general_doc_id,employee_name)
                  SELECT general_doc_id,?2 FROM general_doc_employees WHERE employee_id=?1", params![id, name])?;
    conn.execute("INSERT INTO outgoing_doc_deleted_employees(outgoing_doc_id,employee_name)
                  SELECT outgoing_doc_id,?2 FROM outgoing_doc_employees WHERE employee_id=?1", params![id, name])?;
    conn.execute("DELETE FROM employees WHERE id=?1", params![id])?;
    if conn.changes() == 0 { return Err(AppError::NotFound); }
    crate::scanner::remove_metadata_prefix(conn,&format!("Files/Employees/{id}/"))?;
    std::fs::remove_dir_all(storage_path(conn).join("Files").join("Employees").join(id.to_string())).ok();
    log_activity(conn, username, "DELETE_EMPLOYEE", Some("employee"), Some(id), Some(&name), details.as_deref());
    Ok(())
}

pub fn upload_employee_photo(conn: &Connection, employee_id: i64, source_path: &str) -> AppResult<String> {
    ensure_storage_layout(conn)?;
    let previous: Option<String> = conn.query_row(
        "SELECT photo_path FROM employees WHERE id=?1", params![employee_id], |r| r.get(0)
    ).map_err(|_| AppError::NotFound)?;
    let dir = crate::services::storage_path(conn)
        .join("Files")
        .join("Employees")
        .join(employee_id.to_string())
        .join("Photo");
    let rel = crate::files::copy_validated_upload(conn, source_path, &dir,
        &format!("Files/Employees/{}/Photo", employee_id), false, true, crate::files::MAX_IMAGE_SIZE)?;
    conn.execute("UPDATE employees SET photo_path=?1 WHERE id=?2", params![rel, employee_id])?;
    if let Some(previous) = previous {
        if let Ok(path) = crate::files::safe_relative_path(&previous) {
            crate::scanner::remove_replaced(conn, source_path, path);
        }
    }
    Ok(rel)
}

// ── Address places added by users ───────────────────────────────────────────
/// A district (subdistrict empty) or a sub-district a user added because the bundled list of
/// Iraqi governorates, districts and sub-districts lacked it.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct AddressPlace {
    pub governorate: String,
    pub district: String,
    #[serde(default)]
    pub subdistrict: String,
}

pub fn list_address_places(conn: &Connection) -> AppResult<Vec<AddressPlace>> {
    let mut stmt = conn.prepare("SELECT governorate, district, subdistrict FROM address_places ORDER BY governorate, district, subdistrict")?;
    let places = stmt
        .query_map([], |r| Ok(AddressPlace { governorate: r.get(0)?, district: r.get(1)?, subdistrict: r.get(2)? }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(places)
}

pub fn add_address_place(conn: &Connection, place: &AddressPlace, username: &str) -> AppResult<AddressPlace> {
    let clean = |v: &str| v.split_whitespace().collect::<Vec<_>>().join(" ");
    let place = AddressPlace { governorate: clean(&place.governorate), district: clean(&place.district), subdistrict: clean(&place.subdistrict) };
    if place.governorate.is_empty() || place.district.is_empty() {
        return Err(AppError::Validation("اختر المحافظة واكتب اسم القضاء".into()));
    }
    if [&place.governorate, &place.district, &place.subdistrict].iter().any(|v| v.chars().count() > 60) {
        return Err(AppError::Validation("الاسم طويل جدًا".into()));
    }
    conn.execute(
        "INSERT OR IGNORE INTO address_places(governorate, district, subdistrict, created_by) VALUES(?1, ?2, ?3, ?4)",
        params![place.governorate, place.district, place.subdistrict, username],
    )?;
    let detail = [place.governorate.as_str(), place.district.as_str(), place.subdistrict.as_str()].iter().filter(|v| !v.is_empty()).copied().collect::<Vec<_>>().join(" / ");
    log_activity(conn, username, "ADD_ADDRESS_PLACE", Some("address_place"), None, Some(&detail), None);
    Ok(place)
}

// ── Grade history ──────────────────────────────────────────────────────────
pub fn list_grade_history(conn: &Connection, employee_id: i64) -> AppResult<Vec<GradeHistory>> {
    let mut stmt = conn.prepare(
        "SELECT id,employee_id,grade,job_title,effective_date,notes,created_at FROM grade_history WHERE employee_id=?1 ORDER BY effective_date DESC"
    )?;
    let result = stmt.query_map(params![employee_id], |r| Ok(GradeHistory {
        id:r.get(0)?,employee_id:r.get(1)?,grade:r.get(2)?,job_title:r.get(3)?,
        effective_date:r.get(4)?,notes:r.get(5)?,created_at:r.get(6)?,
    }))?.collect::<rusqlite::Result<_>>()?;
    Ok(result)
}

pub fn add_grade_history(conn: &Connection, employee_id: i64, data: &GradeHistoryData, username: &str) -> AppResult<GradeHistory> {
    assert_permission(conn, username, "employees.edit")?;
    conn.execute(
        "INSERT INTO grade_history(employee_id,grade,job_title,effective_date,notes) VALUES(?1,?2,?3,?4,?5)",
        params![employee_id, data.grade, data.job_title, data.effective_date, data.notes]
    )?;
    let id = conn.last_insert_rowid();
    log_activity(conn, username, "ADD_GRADE", Some("employee"), Some(employee_id), Some(&data.grade), None);
    conn.query_row("SELECT id,employee_id,grade,job_title,effective_date,notes,created_at FROM grade_history WHERE id=?1",
        params![id], |r| Ok(GradeHistory { id:r.get(0)?,employee_id:r.get(1)?,grade:r.get(2)?,
            job_title:r.get(3)?,effective_date:r.get(4)?,notes:r.get(5)?,created_at:r.get(6)? }))
        .map_err(Into::into)
}

pub fn delete_grade_history(conn: &Connection, id: i64, username: &str) -> AppResult<()> {
    let (employee_id, grade): (i64, String) = conn.query_row(
        "SELECT employee_id,grade FROM grade_history WHERE id=?1", params![id], |r| Ok((r.get(0)?, r.get(1)?)),
    ).map_err(|_| AppError::NotFound)?;
    conn.execute("DELETE FROM grade_history WHERE id=?1", params![id])?;
    log_activity(conn, username, "DELETE_GRADE", Some("employee"), Some(employee_id), Some(&grade), None);
    Ok(())
}

// ── General docs ───────────────────────────────────────────────────────────
fn add_general_doc_employees(conn: &Connection, doc: &mut GeneralDoc) -> AppResult<()> {
    let mut stmt = conn.prepare(
        "SELECT e.id,e.full_name
         FROM general_doc_employees gde
         JOIN employees e ON e.id=gde.employee_id
         WHERE gde.general_doc_id=?1
         ORDER BY e.full_name"
    )?;
    let linked = stmt.query_map(params![doc.id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    doc.employee_ids = linked.iter().map(|(id, _)| *id).collect();
    doc.employee_names = linked.into_iter().map(|(_, name)| name).collect();
    doc.deleted_employee_names = deleted_employee_names(conn, "general_doc_deleted_employees", "general_doc_id", doc.id)?;
    Ok(())
}

fn deleted_employee_names(conn: &Connection, table: &str, key: &str, doc_id: i64) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(&format!("SELECT employee_name FROM {table} WHERE {key}=?1 ORDER BY employee_name"))?;
    let names = stmt.query_map(params![doc_id], |r| r.get(0))?.collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(names)
}

fn replace_general_doc_employees(conn: &Connection, doc_id: i64, employee_ids: &[i64]) -> AppResult<()> {
    conn.execute("DELETE FROM general_doc_employees WHERE general_doc_id=?1", params![doc_id])?;
    let mut ids = employee_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    for employee_id in ids {
        conn.execute(
            "INSERT INTO general_doc_employees(general_doc_id,employee_id)
             SELECT ?1,?2 WHERE EXISTS(SELECT 1 FROM employees WHERE id=?2)",
            params![doc_id, employee_id],
        )?;
    }
    Ok(())
}

/// `outgoing`: in «الصادر» the sender is this unit (the screen fills it in), so the field that
/// must be filled is the receiver («إلى», stored in `doc_number`) instead of the sender.
fn validate_document_data(data: &GeneralDocData, outgoing: bool) -> AppResult<()> {
    if data.title.chars().count() > 300 {
        return Err(AppError::Validation("Enter a valid document title".into()));
    }
    // A document needs its issuer, subject, number and issue date; without
    // them it is an empty row in the archive.
    let blank = |value: Option<&str>| value.map_or(true, |v| v.trim().is_empty());
    let missing: Vec<&str> = [
        ("الجهة المصدرة للوثيقة", !outgoing && blank(Some(data.title.as_str()))),
        ("إلى", outgoing && blank(data.doc_number.as_deref())),
        ("الموضوع", blank(data.issuer.as_deref())),
        ("العدد", blank(data.doc_count.as_deref())),
        ("تاريخ الإصدار", blank(data.issue_date.as_deref())),
    ].into_iter().filter(|(_, is_blank)| *is_blank).map(|(label, _)| label).collect();
    if !missing.is_empty() {
        return Err(AppError::Validation(format!("لا يمكن حفظ الوثيقة قبل إكمال: {}", missing.join("، "))));
    }
    if data.employee_ids.len() > 1000 {
        return Err(AppError::Validation("Too many linked employees".into()));
    }
    if data.doc_type.as_deref().map_or(0, |kind| kind.trim().chars().count()) > DOC_KIND_MAX_CHARS {
        return Err(AppError::Validation("اسم نوع الوثيقة طويل جدًا".into()));
    }
    let effect_type = data.hr_effect_type.as_deref().unwrap_or("none");
    if !matches!(effect_type, "none" | "appreciation" | "penalty") {
        return Err(AppError::Validation("Invalid HR effect type".into()));
    }
    if data.hr_effect_months < 0 || data.hr_effect_days < 0 {
        return Err(AppError::Validation("HR effect months and days must be non-negative".into()));
    }
    Ok(())
}

fn add_general_doc_attachments(conn: &Connection, doc: &mut GeneralDoc) -> AppResult<()> {
    load_doc_attachments(conn, "general_doc_attachments", "general_doc_id", doc)
}

/// The document's attachments in order, with a readable name for each where one is known.
fn load_doc_attachments(conn: &Connection, table: &str, key: &str, doc: &mut GeneralDoc) -> AppResult<()> {
    let mut stmt = conn.prepare(&format!(
        "SELECT a.file_path, COALESCE(NULLIF(TRIM(a.label),''), m.original_name)
         FROM {table} a LEFT JOIN document_metadata m ON m.stored_path=a.file_path
         WHERE a.{key}=?1 ORDER BY a.sort_order,a.id"))?;
    let rows = stmt.query_map(params![doc.id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    doc.attachment_names = rows.iter().filter_map(|(path, name)| name.clone().map(|name| (path.clone(), name))).collect();
    doc.attachment_paths = rows.into_iter().map(|(path, _)| path).collect();
    Ok(())
}

/// «إعادة تسمية» in the attachments panel: the name shown and used when downloading.
/// The stored file keeps its own name.
pub fn rename_doc_attachment(conn: &Connection, user: &str, archive: &str, doc_id: i64, relative_path: &str, name: &str) -> AppResult<String> {
    assert_permission(conn, user, "documents.manage")?;
    let (table, key, entity) = match archive {
        "general" => ("general_doc_attachments", "general_doc_id", "general_doc"),
        "outgoing" => ("outgoing_doc_attachments", "outgoing_doc_id", "outgoing_doc"),
        _ => return Err(AppError::Validation("Invalid archive".into())),
    };
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() { return Err(AppError::Validation("اكتب اسمًا للمرفق".into())); }
    if name.chars().count() > 120 { return Err(AppError::Validation("اسم المرفق طويل جدًا".into())); }
    if name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()) {
        return Err(AppError::Validation("لا يمكن أن يحتوي اسم المرفق على الرموز / \\ : * ? \" < > |".into()));
    }
    conn.execute(&format!("UPDATE {table} SET label=?1 WHERE {key}=?2 AND file_path=?3"), params![name, doc_id, relative_path])?;
    if conn.changes() == 0 { return Err(AppError::NotFound); }
    log_activity(conn, user, "RENAME_DOC_ATTACHMENT", Some(entity), Some(doc_id), Some(&name), None);
    Ok(name)
}

pub fn list_general_docs(conn: &Connection) -> AppResult<Vec<GeneralDoc>> {
    let mut stmt = conn.prepare(
        "SELECT id,title,doc_type,doc_number,issue_date,issuer,doc_count,margin,is_internal_memo,
                hr_effect_type,hr_affects_promotion,hr_affects_allowance,hr_effect_months,hr_effect_days,
                notes,file_path,created_at
         FROM general_docs ORDER BY created_at DESC"
    )?;
    let mut result: Vec<GeneralDoc> = stmt.query_map([], |r| Ok(GeneralDoc {
        id:r.get(0)?,title:r.get(1)?,doc_type:r.get(2)?,doc_number:r.get(3)?,
        issue_date:r.get(4)?,issuer:r.get(5)?,doc_count:r.get(6)?,margin:r.get(7)?,
        is_internal_memo:r.get(8)?,hr_effect_type:r.get(9)?,
        hr_affects_promotion:r.get::<_, i64>(10)? == 1,hr_affects_allowance:r.get::<_, i64>(11)? == 1,
        hr_effect_months:r.get(12)?,hr_effect_days:r.get(13)?,
        notes:r.get(14)?,file_path:r.get(15)?,created_at:r.get(16)?,
        employee_ids:Vec::new(),employee_names:Vec::new(),deleted_employee_names:Vec::new(),attachment_names:Default::default(),attachment_paths:Vec::new(),
    }))?.collect::<rusqlite::Result<_>>()?;
    for doc in &mut result {
        add_general_doc_employees(conn, &mut *doc)?;
        add_general_doc_attachments(conn, &mut *doc)?;
    }
    Ok(result)
}

fn get_general_doc(conn: &Connection, id: i64) -> AppResult<GeneralDoc> {
    let mut doc = conn.query_row(
        "SELECT id,title,doc_type,doc_number,issue_date,issuer,doc_count,margin,is_internal_memo,
                hr_effect_type,hr_affects_promotion,hr_affects_allowance,hr_effect_months,hr_effect_days,
                notes,file_path,created_at
         FROM general_docs WHERE id=?1",
        params![id], |r| Ok(GeneralDoc { id:r.get(0)?,title:r.get(1)?,doc_type:r.get(2)?,doc_number:r.get(3)?,
            issue_date:r.get(4)?,issuer:r.get(5)?,doc_count:r.get(6)?,margin:r.get(7)?,
            is_internal_memo:r.get(8)?,hr_effect_type:r.get(9)?,
            hr_affects_promotion:r.get::<_, i64>(10)? == 1,hr_affects_allowance:r.get::<_, i64>(11)? == 1,
            hr_effect_months:r.get(12)?,hr_effect_days:r.get(13)?,
            notes:r.get(14)?,file_path:r.get(15)?,created_at:r.get(16)?,
            employee_ids:Vec::new(),employee_names:Vec::new(),deleted_employee_names:Vec::new(),attachment_names:Default::default(),attachment_paths:Vec::new() }))
        .map_err(|_| AppError::NotFound)?;
    add_general_doc_employees(conn, &mut doc)?;
    add_general_doc_attachments(conn, &mut doc)?;
    Ok(doc)
}

pub fn create_general_doc(conn: &Connection, data: &GeneralDocData, username: &str) -> AppResult<GeneralDoc> {
    assert_permission(conn, username, "documents.manage")?;
    validate_document_data(data, false)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute("INSERT INTO general_docs(title,doc_type,doc_number,issue_date,issuer,doc_count,margin,is_internal_memo,hr_effect_type,hr_affects_promotion,hr_affects_allowance,hr_effect_months,hr_effect_days,notes) VALUES(?1,?14,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
        params![data.title.trim(),data.doc_number,data.issue_date,data.issuer,data.doc_count,data.margin,data.is_internal_memo,
            data.hr_effect_type.as_deref().unwrap_or("none"),data.hr_affects_promotion,data.hr_affects_allowance,data.hr_effect_months,data.hr_effect_days,data.notes,doc_kind_value(data)])?;
    let id = tx.last_insert_rowid();
    replace_general_doc_employees(&tx, id, &data.employee_ids)?;
    log_activity(&tx, username, "CREATE_DOC", Some("general_doc"), Some(id), Some(data.title.trim()), None);
    tx.commit()?;
    get_general_doc(conn, id)
}

/// Fields kept out of the audit log's list of changes; `employee_names` stands for `employee_ids`.
const DOC_AUDIT_SKIP: &[&str] = &["id", "created_at", "updated_at", "employee_ids", "attachment_paths", "attachment_count", "file_path"];

pub fn update_general_doc(conn: &Connection, id: i64, data: &GeneralDocData, username: &str) -> AppResult<GeneralDoc> {
    assert_permission(conn, username, "documents.manage")?;
    validate_document_data(data, false)?;
    let before = get_general_doc(conn, id).ok().and_then(|d| serde_json::to_value(d).ok()).unwrap_or_default();
    let tx = conn.unchecked_transaction()?;
    // The HR effect fields are no longer edited from the UI. They are intentionally left out of
    // this UPDATE so that values already stored on existing documents are preserved.
    tx.execute("UPDATE general_docs SET title=?1,doc_type=?10,doc_number=?2,issue_date=?3,issuer=?4,doc_count=?5,margin=?6,is_internal_memo=?7,notes=?8,updated_at=datetime('now') WHERE id=?9",
        params![data.title.trim(),data.doc_number,data.issue_date,data.issuer,data.doc_count,data.margin,data.is_internal_memo,
            data.notes,id,doc_kind_value(data)])?;
    if tx.changes() == 0 { return Err(AppError::NotFound); }
    replace_general_doc_employees(&tx, id, &data.employee_ids)?;
    let after = get_general_doc(&tx, id)?;
    let changes = changes_details(&before, &serde_json::to_value(&after).unwrap_or_default(), DOC_AUDIT_SKIP);
    log_activity(&tx, username, "UPDATE_DOC", Some("general_doc"), Some(id), Some(data.title.trim()), changes.as_deref());
    tx.commit()?;
    Ok(after)
}

pub fn delete_general_doc(conn: &Connection, id: i64, username: &str) -> AppResult<()> {
    assert_permission(conn, username, "documents.delete")?;
    let title: String = conn.query_row("SELECT title FROM general_docs WHERE id=?1", params![id], |r| r.get(0)).unwrap_or_default();
    let details = audit_details(conn, Some("general_doc"), Some(id), None);
    conn.execute("DELETE FROM general_doc_attachments WHERE general_doc_id=?1", params![id])?;
    conn.execute("DELETE FROM general_doc_employees WHERE general_doc_id=?1", params![id])?;
    conn.execute("DELETE FROM general_docs WHERE id=?1", params![id])?;
    crate::scanner::remove_metadata_prefix(conn,&format!("Files/GeneralDocs/{id}/"))?;
    std::fs::remove_dir_all(storage_path(conn).join("Files").join("GeneralDocs").join(id.to_string())).ok();
    log_activity(conn, username, "DELETE_DOC", Some("general_doc"), Some(id), Some(&title), details.as_deref());
    Ok(())
}

pub fn upload_general_doc_file(conn: &Connection, doc_id: i64, source_path: &str) -> AppResult<String> {
    ensure_storage_layout(conn)?;
    let document_exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM general_docs WHERE id=?1)",
        params![doc_id],
        |r| r.get(0),
    )?;
    if !document_exists { return Err(AppError::NotFound); }
    let attachment_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM general_doc_attachments WHERE general_doc_id=?1",
        params![doc_id],
        |r| r.get(0),
    )?;
    if attachment_count >= 20 {
        return Err(AppError::Validation("Maximum 20 attachments per document".into()));
    }
    let dir  = crate::services::storage_path(conn)
        .join("Files")
        .join("GeneralDocs")
        .join(doc_id.to_string());
    let rel = crate::files::copy_validated_upload(conn, source_path, &dir,
        &format!("Files/GeneralDocs/{}", doc_id), true, false, crate::files::MAX_DOCUMENT_SIZE)?;
    conn.execute(
        "INSERT INTO general_doc_attachments(general_doc_id,file_path,sort_order)
         VALUES(?1,?2,COALESCE((SELECT MAX(sort_order)+1 FROM general_doc_attachments WHERE general_doc_id=?1),1))",
        params![doc_id, rel],
    )?;
    conn.execute("UPDATE general_docs SET updated_at=datetime('now') WHERE id=?1", params![doc_id])?;
    Ok(rel)
}

pub fn delete_general_doc_attachment(conn: &Connection, doc_id: i64, relative_path: &str) -> AppResult<()> {
    let stored_path: String = conn.query_row(
        "SELECT file_path FROM general_doc_attachments WHERE general_doc_id=?1 AND file_path=?2",
        params![doc_id, relative_path],
        |r| r.get(0),
    ).map_err(|_| AppError::NotFound)?;
    let normalized = stored_path.replace('\\', "/");
    let expected_prefix = format!("Files/GeneralDocs/{}/", doc_id);
    if !normalized.starts_with(&expected_prefix) || normalized.contains("../") {
        return Err(AppError::Validation("Invalid attachment path".into()));
    }
    conn.execute(
        "DELETE FROM general_doc_attachments WHERE general_doc_id=?1 AND file_path=?2",
        params![doc_id, stored_path],
    )?;
    conn.execute("UPDATE general_docs SET updated_at=datetime('now') WHERE id=?1", params![doc_id])?;
    crate::scanner::cleanup_metadata_file(conn, &stored_path);
    Ok(())
}

fn move_attachment(
    conn: &Connection,
    table: &str,
    parent_column: &str,
    doc_id: i64,
    relative_path: &str,
    direction: &str,
) -> AppResult<()> {
    if !matches!(direction, "up" | "down") {
        return Err(AppError::Validation("Invalid attachment move direction".into()));
    }
    let tx = conn.unchecked_transaction()?;
    let (id, order): (i64, i64) = tx.query_row(
        &format!("SELECT id,sort_order FROM {table} WHERE {parent_column}=?1 AND file_path=?2"),
        params![doc_id, relative_path],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).map_err(|_| AppError::NotFound)?;
    let operator = if direction == "up" { "<" } else { ">" };
    let ordering = if direction == "up" { "DESC" } else { "ASC" };
    let neighbor: Option<(i64, i64)> = tx.query_row(
        &format!(
            "SELECT id,sort_order FROM {table}
             WHERE {parent_column}=?1 AND (sort_order {operator} ?2 OR (sort_order=?2 AND id {operator} ?3))
             ORDER BY sort_order {ordering},id {ordering} LIMIT 1"
        ),
        params![doc_id, order, id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional()?;
    let Some((neighbor_id, neighbor_order)) = neighbor else { return Ok(()); };
    tx.execute(&format!("UPDATE {table} SET sort_order=?1 WHERE id=?2"), params![neighbor_order, id])?;
    tx.execute(&format!("UPDATE {table} SET sort_order=?1 WHERE id=?2"), params![order, neighbor_id])?;
    tx.commit()?;
    Ok(())
}

pub fn move_general_doc_attachment(conn: &Connection, doc_id: i64, relative_path: &str, direction: &str) -> AppResult<()> {
    move_attachment(conn, "general_doc_attachments", "general_doc_id", doc_id, relative_path, direction)
}

// ── Outgoing docs ──────────────────────────────────────────────────────────
fn add_outgoing_doc_details(conn: &Connection, doc: &mut GeneralDoc) -> AppResult<()> {
    let mut employee_stmt = conn.prepare(
        "SELECT e.id,e.full_name
         FROM outgoing_doc_employees ode
         JOIN employees e ON e.id=ode.employee_id
         WHERE ode.outgoing_doc_id=?1
         ORDER BY e.full_name"
    )?;
    let linked = employee_stmt.query_map(params![doc.id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    doc.employee_ids = linked.iter().map(|(id, _)| *id).collect();
    doc.employee_names = linked.into_iter().map(|(_, name)| name).collect();
    doc.deleted_employee_names = deleted_employee_names(conn, "outgoing_doc_deleted_employees", "outgoing_doc_id", doc.id)?;

    load_doc_attachments(conn, "outgoing_doc_attachments", "outgoing_doc_id", doc)?;
    Ok(())
}

fn replace_outgoing_doc_employees(conn: &Connection, doc_id: i64, employee_ids: &[i64]) -> AppResult<()> {
    conn.execute("DELETE FROM outgoing_doc_employees WHERE outgoing_doc_id=?1", params![doc_id])?;
    let mut ids = employee_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    for employee_id in ids {
        conn.execute(
            "INSERT INTO outgoing_doc_employees(outgoing_doc_id,employee_id)
             SELECT ?1,?2 WHERE EXISTS(SELECT 1 FROM employees WHERE id=?2)",
            params![doc_id, employee_id],
        )?;
    }
    Ok(())
}

pub fn list_outgoing_docs(conn: &Connection) -> AppResult<Vec<GeneralDoc>> {
    let mut stmt = conn.prepare(
        "SELECT id,title,doc_type,doc_number,issue_date,issuer,doc_count,margin,is_internal_memo,notes,created_at FROM outgoing_docs ORDER BY created_at DESC"
    )?;
    let mut result: Vec<GeneralDoc> = stmt.query_map([], |r| Ok(GeneralDoc {
        id:r.get(0)?,title:r.get(1)?,doc_type:r.get(2)?,doc_number:r.get(3)?,
        issue_date:r.get(4)?,issuer:r.get(5)?,doc_count:r.get(6)?,margin:r.get(7)?,
        is_internal_memo:r.get(8)?,hr_effect_type:Some("none".into()),
        hr_affects_promotion:false,hr_affects_allowance:false,hr_effect_months:0,hr_effect_days:0,
        notes:r.get(9)?,file_path:None,created_at:r.get(10)?,
        employee_ids:Vec::new(),employee_names:Vec::new(),deleted_employee_names:Vec::new(),attachment_names:Default::default(),attachment_paths:Vec::new(),
    }))?.collect::<rusqlite::Result<_>>()?;
    for doc in &mut result { add_outgoing_doc_details(conn, &mut *doc)?; }
    Ok(result)
}

fn get_outgoing_doc(conn: &Connection, id: i64) -> AppResult<GeneralDoc> {
    let mut doc = conn.query_row(
        "SELECT id,title,doc_type,doc_number,issue_date,issuer,doc_count,margin,is_internal_memo,notes,created_at FROM outgoing_docs WHERE id=?1",
        params![id], |r| Ok(GeneralDoc {
            id:r.get(0)?,title:r.get(1)?,doc_type:r.get(2)?,doc_number:r.get(3)?,
            issue_date:r.get(4)?,issuer:r.get(5)?,doc_count:r.get(6)?,margin:r.get(7)?,
            is_internal_memo:r.get(8)?,hr_effect_type:Some("none".into()),
            hr_affects_promotion:false,hr_affects_allowance:false,hr_effect_months:0,hr_effect_days:0,
            notes:r.get(9)?,file_path:None,created_at:r.get(10)?,
            employee_ids:Vec::new(),employee_names:Vec::new(),deleted_employee_names:Vec::new(),attachment_names:Default::default(),attachment_paths:Vec::new(),
        })
    ).map_err(|_| AppError::NotFound)?;
    add_outgoing_doc_details(conn, &mut doc)?;
    Ok(doc)
}

pub fn create_outgoing_doc(conn: &Connection, data: &GeneralDocData, username: &str) -> AppResult<GeneralDoc> {
    assert_permission(conn, username, "documents.manage")?;
    validate_document_data(data, true)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO outgoing_docs(title,doc_type,doc_number,issue_date,issuer,doc_count,margin,is_internal_memo,notes) VALUES(?1,?9,?2,?3,?4,?5,?6,?7,?8)",
        params![data.title.trim(),data.doc_number,data.issue_date,data.issuer,data.doc_count,data.margin,data.is_internal_memo,data.notes,doc_kind_value(data)],
    )?;
    let id = tx.last_insert_rowid();
    replace_outgoing_doc_employees(&tx, id, &data.employee_ids)?;
    log_activity(&tx, username, "CREATE_OUTGOING_DOC", Some("outgoing_doc"), Some(id), Some(data.title.trim()), None);
    tx.commit()?;
    get_outgoing_doc(conn, id)
}

pub fn update_outgoing_doc(conn: &Connection, id: i64, data: &GeneralDocData, username: &str) -> AppResult<GeneralDoc> {
    assert_permission(conn, username, "documents.manage")?;
    validate_document_data(data, true)?;
    let before = get_outgoing_doc(conn, id).ok().and_then(|d| serde_json::to_value(d).ok()).unwrap_or_default();
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE outgoing_docs SET title=?1,doc_type=?10,doc_number=?2,issue_date=?3,issuer=?4,doc_count=?5,margin=?6,is_internal_memo=?7,notes=?8,updated_at=datetime('now') WHERE id=?9",
        params![data.title.trim(),data.doc_number,data.issue_date,data.issuer,data.doc_count,data.margin,data.is_internal_memo,data.notes,id,doc_kind_value(data)],
    )?;
    if tx.changes() == 0 { return Err(AppError::NotFound); }
    replace_outgoing_doc_employees(&tx, id, &data.employee_ids)?;
    let after = get_outgoing_doc(&tx, id)?;
    let changes = changes_details(&before, &serde_json::to_value(&after).unwrap_or_default(), DOC_AUDIT_SKIP);
    log_activity(&tx, username, "UPDATE_OUTGOING_DOC", Some("outgoing_doc"), Some(id), Some(data.title.trim()), changes.as_deref());
    tx.commit()?;
    Ok(after)
}

pub fn delete_outgoing_doc(conn: &Connection, id: i64, username: &str) -> AppResult<()> {
    assert_permission(conn, username, "documents.delete")?;
    let title: String = conn.query_row("SELECT title FROM outgoing_docs WHERE id=?1", params![id], |r| r.get(0))
        .unwrap_or_default();
    let details = audit_details(conn, Some("outgoing_doc"), Some(id), None);
    conn.execute("DELETE FROM outgoing_doc_attachments WHERE outgoing_doc_id=?1", params![id])?;
    conn.execute("DELETE FROM outgoing_doc_employees WHERE outgoing_doc_id=?1", params![id])?;
    conn.execute("DELETE FROM outgoing_docs WHERE id=?1", params![id])?;
    crate::scanner::remove_metadata_prefix(conn,&format!("Files/OutgoingDocs/{id}/"))?;
    std::fs::remove_dir_all(storage_path(conn).join("Files").join("OutgoingDocs").join(id.to_string())).ok();
    log_activity(conn, username, "DELETE_OUTGOING_DOC", Some("outgoing_doc"), Some(id), Some(&title), details.as_deref());
    Ok(())
}

pub fn upload_outgoing_doc_file(conn: &Connection, doc_id: i64, source_path: &str) -> AppResult<String> {
    ensure_storage_layout(conn)?;
    let exists: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM outgoing_docs WHERE id=?1)", params![doc_id], |r| r.get(0))?;
    if !exists { return Err(AppError::NotFound); }
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM outgoing_doc_attachments WHERE outgoing_doc_id=?1", params![doc_id], |r| r.get(0))?;
    if count >= 20 { return Err(AppError::Validation("Maximum 20 attachments per document".into())); }
    let dir = storage_path(conn).join("Files").join("OutgoingDocs").join(doc_id.to_string());
    let rel = crate::files::copy_validated_upload(conn, source_path, &dir,
        &format!("Files/OutgoingDocs/{}", doc_id), true, false, crate::files::MAX_DOCUMENT_SIZE)?;
    conn.execute(
        "INSERT INTO outgoing_doc_attachments(outgoing_doc_id,file_path,sort_order)
         VALUES(?1,?2,COALESCE((SELECT MAX(sort_order)+1 FROM outgoing_doc_attachments WHERE outgoing_doc_id=?1),1))",
        params![doc_id, rel],
    )?;
    conn.execute("UPDATE outgoing_docs SET updated_at=datetime('now') WHERE id=?1", params![doc_id])?;
    Ok(rel)
}

pub fn delete_outgoing_doc_attachment(conn: &Connection, doc_id: i64, relative_path: &str) -> AppResult<()> {
    let stored_path: String = conn.query_row(
        "SELECT file_path FROM outgoing_doc_attachments WHERE outgoing_doc_id=?1 AND file_path=?2",
        params![doc_id, relative_path], |r| r.get(0),
    ).map_err(|_| AppError::NotFound)?;
    let normalized = stored_path.replace('\\', "/");
    if !normalized.starts_with(&format!("Files/OutgoingDocs/{}/", doc_id)) || normalized.contains("../") {
        return Err(AppError::Validation("Invalid attachment path".into()));
    }
    conn.execute("DELETE FROM outgoing_doc_attachments WHERE outgoing_doc_id=?1 AND file_path=?2", params![doc_id, stored_path])?;
    conn.execute("UPDATE outgoing_docs SET updated_at=datetime('now') WHERE id=?1", params![doc_id])?;
    crate::scanner::cleanup_metadata_file(conn, &stored_path);
    Ok(())
}

pub fn move_outgoing_doc_attachment(conn: &Connection, doc_id: i64, relative_path: &str, direction: &str) -> AppResult<()> {
    move_attachment(conn, "outgoing_doc_attachments", "outgoing_doc_id", doc_id, relative_path, direction)
}

// ── Activity log ───────────────────────────────────────────────────────────
pub fn list_activity_log(conn: &Connection, limit: i64) -> AppResult<Vec<ActivityLog>> {
    let limit = limit.clamp(1, 1000);
    let mut stmt = conn.prepare(
        "SELECT id,user_id,username,role,action,target_type,target_id,target_name,result,details,created_at FROM activity_log ORDER BY id DESC LIMIT ?1"
    )?;
    let result = stmt.query_map(params![limit], |r| Ok(ActivityLog {
        id:r.get(0)?,user_id:r.get(1)?,username:r.get(2)?,role:r.get(3)?,action:r.get(4)?,target_type:r.get(5)?,
        target_id:r.get(6)?,target_name:r.get(7)?,result:r.get(8)?,details:r.get(9)?,created_at:r.get(10)?,
    }))?.collect::<rusqlite::Result<_>>()?;
    Ok(result)
}

/// What the «سجل النظام» screen asks for. Dates are UTC "YYYY-MM-DD HH:MM:SS" bounds, worked out
/// by the screen from the local days chosen. `search_actions` are the actions whose Arabic name
/// contains the search text (the names live in the frontend).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ActivityLogFilter {
    pub search: Option<String>,
    pub search_actions: Vec<String>,
    pub username: Option<String>,
    pub actions: Vec<String>,
    pub exclude_actions: Vec<String>,
    pub result: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub offset: i64,
    pub limit: i64,
}

#[derive(Debug, Serialize)]
pub struct ActivityLogPage {
    pub rows: Vec<ActivityLog>,
    /// Entries matching the filter, in the whole log.
    pub total: i64,
    /// Every user name and action in the whole log, for the screen's lists.
    pub users: Vec<String>,
    pub actions: Vec<String>,
}

pub const AUDIT_EXPORT_LIMIT: i64 = 50_000;

/// Searches the whole audit log in the database, newest first, one page at a time.
pub fn search_activity_log(conn: &Connection, filter: &ActivityLogFilter) -> AppResult<ActivityLogPage> {
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<rusqlite::types::Value> = Vec::new();
    let mut bind = |values: &mut Vec<rusqlite::types::Value>, value: String| {
        values.push(rusqlite::types::Value::Text(value));
        format!("?{}", values.len())
    };
    let list = |values: &mut Vec<rusqlite::types::Value>, items: &[String], bind: &mut dyn FnMut(&mut Vec<rusqlite::types::Value>, String) -> String| {
        items.iter().map(|item| bind(values, item.clone())).collect::<Vec<_>>().join(",")
    };
    if let Some(name) = filter.username.as_deref().filter(|v| !v.is_empty()) {
        let p = bind(&mut values, name.to_string());
        clauses.push(format!("username={p}"));
    }
    if !filter.actions.is_empty() {
        let items = list(&mut values, &filter.actions, &mut bind);
        clauses.push(format!("action IN ({items})"));
    }
    if !filter.exclude_actions.is_empty() {
        let items = list(&mut values, &filter.exclude_actions, &mut bind);
        // Routine entries are hidden only when they succeeded: a failed sign-in always shows.
        clauses.push(format!("NOT (action IN ({items}) AND result='Success')"));
    }
    if let Some(result) = filter.result.as_deref().filter(|v| !v.is_empty()) {
        let p = bind(&mut values, result.to_string());
        clauses.push(format!("result={p}"));
    }
    if let Some(from) = filter.from.as_deref().filter(|v| !v.is_empty()) {
        let p = bind(&mut values, from.to_string());
        clauses.push(format!("created_at>={p}"));
    }
    if let Some(to) = filter.to.as_deref().filter(|v| !v.is_empty()) {
        let p = bind(&mut values, to.to_string());
        clauses.push(format!("created_at<{p}"));
    }
    if let Some(search) = filter.search.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        let escaped = search.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
        let p = bind(&mut values, format!("%{escaped}%"));
        let mut parts: Vec<String> = ["username", "target_name", "details"].iter()
            .map(|column| format!("{column} LIKE {p} ESCAPE '\\'")).collect();
        if !filter.search_actions.is_empty() {
            let items = list(&mut values, &filter.search_actions, &mut bind);
            parts.push(format!("action IN ({items})"));
        }
        clauses.push(format!("({})", parts.join(" OR ")));
    }
    let condition = if clauses.is_empty() { String::new() } else { format!("WHERE {}", clauses.join(" AND ")) };
    let total: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM activity_log {condition}"),
        rusqlite::params_from_iter(values.iter()), |r| r.get(0))?;
    let limit = filter.limit.clamp(1, AUDIT_EXPORT_LIMIT);
    let offset = filter.offset.max(0);
    let mut stmt = conn.prepare(&format!(
        "SELECT id,user_id,username,role,action,target_type,target_id,target_name,result,details,created_at
         FROM activity_log {condition} ORDER BY id DESC LIMIT {limit} OFFSET {offset}"))?;
    let rows = stmt.query_map(rusqlite::params_from_iter(values.iter()), |r| Ok(ActivityLog {
        id:r.get(0)?,user_id:r.get(1)?,username:r.get(2)?,role:r.get(3)?,action:r.get(4)?,target_type:r.get(5)?,
        target_id:r.get(6)?,target_name:r.get(7)?,result:r.get(8)?,details:r.get(9)?,created_at:r.get(10)?,
    }))?.collect::<rusqlite::Result<_>>()?;
    let distinct = |sql: &str| -> AppResult<Vec<String>> {
        let mut stmt = conn.prepare(sql)?;
        let items = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(items)
    };
    // Names typed at a failed sign-in that match no account are not offered as users.
    let users = distinct("SELECT DISTINCT username FROM activity_log WHERE role<>'unknown' OR username='system' ORDER BY username")?;
    let actions = distinct("SELECT DISTINCT action FROM activity_log ORDER BY action")?;
    Ok(ActivityLogPage { rows, total, users, actions })
}

// ── Users ──────────────────────────────────────────────────────────────────
pub const DISABLED_ACCOUNT_MESSAGE: &str = "هذا الحساب موقوف. اطلب من المسؤول إعادة تفعيله.";
pub const MAX_USERS: i64 = 10;

fn has_disabled_column(conn: &Connection) -> bool {
    conn.prepare("SELECT disabled FROM users LIMIT 0").is_ok()
}

pub fn list_users(conn: &Connection) -> AppResult<Vec<User>> {
    let disabled = if has_disabled_column(conn) { "u.disabled" } else { "0" };
    let base = crate::account::base_admin(conn);
    let mut stmt = conn.prepare(&format!(
        "SELECT u.id,u.username,u.role,u.must_change_password,u.created_at,{disabled},
                (SELECT MAX(l.created_at) FROM activity_log l WHERE l.user_id=u.id AND l.action='LOGIN' AND l.result='Success')
         FROM users u ORDER BY u.id"
    ))?;
    let rows = stmt.query_map([], |r| {
        let username: String = r.get(1)?; let role: String = r.get(2)?;
        let is_base = username.eq_ignore_ascii_case(&base);
        let is_master = is_base || role == "system_admin";
        Ok(User {
            id:r.get(0)?, username, role: role.clone(), is_master,
            permissions: effective_permissions(conn, &role),
            must_change_password:r.get(3)?, created_at:r.get(4)?,
            disabled: r.get(5)?, trusted: true, last_login: r.get(6)?, is_base,
        })
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.into_iter().map(|mut user| { user.trusted = crate::integrity::user_trusted(conn, user.id); user }).collect())
}

fn find_user(conn: &Connection, id: i64) -> AppResult<User> {
    list_users(conn)?.into_iter().find(|u| u.id == id).ok_or(AppError::NotFound)
}

fn caller_id(conn: &Connection, caller: &str) -> Option<i64> {
    conn.query_row("SELECT id FROM users WHERE username=?1", params![caller], |r| r.get(0)).ok()
}

pub fn create_user(conn: &Connection, caller: &str, data: &UserData) -> AppResult<User> {
    assert_permission(conn, caller, "users.manage")?;
    let username = data.username.trim();
    crate::account::valid_username(username)?;
    if !valid_role(&data.role) { return Err(AppError::Validation("اختر دورًا للمستخدم".into())); }
    if data.role == "system_admin" {
        assert_permission(conn, caller, "users.assign_system_admin")?;
    }
    crate::account::validate_account_password(conn, username, &data.password)?;
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?;
    if count >= MAX_USERS { return Err(AppError::Validation(format!("وصلت إلى الحد الأقصى ({MAX_USERS} مستخدمين). احذف مستخدمًا لإضافة آخر."))); }
    // Sign-in ignores case, so «HR.admin» next to «hr.admin» would be the same account.
    let taken: i64 = conn.query_row("SELECT COUNT(*) FROM users WHERE username=?1 COLLATE NOCASE", params![username], |r| r.get(0))?;
    if taken > 0 { return Err(AppError::Validation(format!("اسم المستخدم «{username}» موجود"))); }
    conn.execute("INSERT INTO users(username,password,role,must_change_password) VALUES(?1,?2,?3,1)",
        params![username, hash_password(&data.password)?, data.role])?;
    let id = conn.last_insert_rowid();
    log_activity(conn, caller, "CREATE_USER", Some("user"), Some(id), Some(username), Some(&data.role));
    find_user(conn, id)
}

fn target_user(conn: &Connection, id: i64) -> AppResult<(String, String)> {
    conn.query_row("SELECT username,role FROM users WHERE id=?1", params![id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|_| AppError::NotFound)
}

pub fn delete_user(conn: &Connection, caller: &str, id: i64) -> AppResult<()> {
    assert_permission(conn, caller, "users.manage")?;
    let (username, role) = target_user(conn, id)?;
    if crate::account::is_base_admin(conn, &username) { return Err(AppError::Validation("لا يمكن حذف مستخدم النظام الأساسي".into())); }
    if caller_id(conn, caller) == Some(id) { return Err(AppError::Validation("لا يمكنك حذف حسابك".into())); }
    if role == "system_admin" { assert_permission(conn, caller, "users.assign_system_admin")?; }
    conn.execute("DELETE FROM users WHERE id=?1", params![id])?;
    log_activity(conn, caller, "DELETE_USER", Some("user"), Some(id), Some(&username), None);
    Ok(())
}

// ── Settings ───────────────────────────────────────────────────────────────
pub fn get_storage_path(conn: &Connection) -> AppResult<String> {
    ensure_storage_layout(conn).ok();
    Ok(storage_path(conn).to_string_lossy().into_owned())
}

pub fn update_user_role(conn: &Connection, caller: &str, id: i64, role: &str) -> AppResult<User> {
    assert_permission(conn, caller, "users.manage")?;
    if !valid_role(role) { return Err(AppError::Validation("اختر دورًا للمستخدم".into())); }
    let (username, old_role) = target_user(conn, id)?;
    let base = crate::account::is_base_admin(conn, &username);
    if base && role != "system_admin" {
        return Err(AppError::Validation("لا يمكن تغيير دور مستخدم النظام الأساسي".into()));
    }
    // An admin who lowers their own role loses the screen they are on; another admin does it.
    if caller_id(conn, caller) == Some(id) && role != old_role {
        return Err(AppError::Validation("لا يمكنك تغيير دورك. يغيّره مسؤول آخر.".into()));
    }
    if base || old_role == "system_admin" || role == "system_admin" {
        assert_permission(conn, caller, "users.assign_system_admin")?;
    }
    if role != old_role {
        conn.execute("UPDATE users SET role=?1 WHERE id=?2", params![role, id])?;
        log_activity(conn, caller, "CHANGE_USER_ROLE", Some("user"), Some(id), Some(&username), Some(&format!("{old_role} -> {role}")));
    }
    find_user(conn, id)
}

pub fn reset_user_password(conn: &Connection, caller: &str, id: i64, password: &str) -> AppResult<()> {
    assert_permission(conn, caller, "users.manage")?;
    let (username, role) = target_user(conn, id)?;
    crate::account::validate_account_password(conn, &username, password)?;
    if role == "system_admin" { assert_permission(conn, caller, "users.assign_system_admin")?; }
    conn.execute("UPDATE users SET password=?1,must_change_password=1 WHERE id=?2", params![hash_password(password)?, id])?;
    clear_login_failures(conn, &username);
    log_activity(conn, caller, "RESET_USER_PASSWORD", Some("user"), Some(id), Some(&username), None);
    Ok(())
}

/// «إيقاف الحساب» / «تفعيل الحساب»: a stopped account cannot sign in or act, and keeps its name in the log.
pub fn set_user_disabled(conn: &Connection, caller: &str, id: i64, disabled: bool) -> AppResult<User> {
    assert_permission(conn, caller, "users.manage")?;
    let (username, role) = target_user(conn, id)?;
    if crate::account::is_base_admin(conn, &username) { return Err(AppError::Validation("لا يمكن إيقاف مستخدم النظام الأساسي".into())); }
    if caller_id(conn, caller) == Some(id) { return Err(AppError::Validation("لا يمكنك إيقاف حسابك".into())); }
    if role == "system_admin" { assert_permission(conn, caller, "users.assign_system_admin")?; }
    conn.execute("UPDATE users SET disabled=?1 WHERE id=?2", params![disabled, id])?;
    log_activity(conn, caller, if disabled { "DISABLE_USER" } else { "ENABLE_USER" }, Some("user"), Some(id), Some(&username), None);
    find_user(conn, id)
}

#[cfg(test)]
mod auth_tests {
    use super::*;

    fn auth_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("
            CREATE TABLE users (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                username TEXT NOT NULL UNIQUE,
                password TEXT NOT NULL,
                role TEXT NOT NULL,
                must_change_password INTEGER NOT NULL DEFAULT 0,
                created_at TEXT DEFAULT (datetime('now')),
                disabled INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE activity_log (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id INTEGER,
                username TEXT NOT NULL,
                role TEXT NOT NULL DEFAULT 'unknown',
                action TEXT NOT NULL,
                target_type TEXT,
                target_id INTEGER,
                target_name TEXT,
                result TEXT NOT NULL DEFAULT 'Success',
                details TEXT,
                created_at TEXT DEFAULT (datetime('now'))
            );
        ").unwrap();
        conn
    }

    #[test]
    fn bcrypt_hashes_use_unique_salts() {
        let first = hash_password("correct horse battery staple").unwrap();
        let second = hash_password("correct horse battery staple").unwrap();
        assert_ne!(first, second);
        assert!(verify_password("correct horse battery staple", &first).unwrap());
    }

    #[test]
    fn legacy_sha256_login_is_upgraded_without_removing_user() {
        let conn = auth_db();
        conn.execute(
            "INSERT INTO users(username,password,role) VALUES('legacy',?1,'archive_officer')",
            params![legacy_hash_password("old-password")],
        ).unwrap();

        let user = login(&conn, "legacy", "old-password").unwrap();
        let stored: String = conn.query_row(
            "SELECT password FROM users WHERE username='legacy'", [], |r| r.get(0)
        ).unwrap();

        assert_eq!(user.username, "legacy");
        assert!(stored.starts_with("$2"));
        assert!(verify_password("old-password", &stored).unwrap());
    }

    #[test]
    fn password_change_clears_mandatory_change_flag() {
        let conn = auth_db();
        conn.execute(
            "INSERT INTO users(username,password,role,must_change_password) VALUES('sysadmin',?1,'system_admin',1)",
            params![hash_password("temporary-password").unwrap()],
        ).unwrap();

        let user = change_password(&conn, "sysadmin", "temporary-password", "Tigris7Bridge").unwrap();

        assert!(!user.must_change_password);
        assert!(login(&conn, "sysadmin", "temporary-password").is_err());
        assert!(login(&conn, "sysadmin", "Tigris7Bridge").is_ok());
    }

    #[test]
    fn viewer_is_view_only_by_default() {
        let conn = auth_db();
        conn.execute(
            "INSERT INTO users(username,password,role) VALUES('viewer',?1,'viewer')",
            params![hash_password("viewer-password").unwrap()],
        ).unwrap();
        assert!(assert_permission(&conn, "viewer", "documents.view").is_ok());
        assert!(assert_permission(&conn, "viewer", "employees.view").is_ok());
        assert!(assert_permission(&conn, "viewer", "documents.print").is_err());
        assert!(assert_permission(&conn, "viewer", "documents.download").is_err());
        assert!(assert_permission(&conn, "viewer", "employees.edit").is_err());
        assert!(assert_permission(&conn, "viewer", "documents.upload").is_err());
        assert!(assert_permission(&conn, "viewer", "documents.delete").is_err());
        assert!(assert_permission(&conn, "viewer", "audit.view").is_err());
        assert!(assert_permission(&conn, "viewer", "reports.export").is_err());
    }

    fn add_users<'a>(conn: &'a Connection, users: &[(&str, &str)]) -> impl Fn(&str) -> i64 + 'a {
        for (name, role) in users {
            conn.execute(
                "INSERT INTO users(username,password,role) VALUES(?1,?2,?3)",
                params![name, hash_password("admin-password").unwrap(), role],
            ).unwrap();
        }
        move |name: &str| conn.query_row("SELECT id FROM users WHERE username=?1", params![name], |r| r.get::<_, i64>(0)).unwrap()
    }

    #[test]
    fn the_former_archive_admin_role_has_no_permissions_and_cannot_be_assigned() {
        let conn = auth_db();
        let id = add_users(&conn, &[("admin", "system_admin"), ("old", "archive_admin"), ("clerk", "archive_officer")]);
        assert!(role_permissions("archive_admin").is_empty());
        assert!(assert_permission(&conn, "old", "users.manage").is_err());
        assert!(update_user_role(&conn, "admin", id("clerk"), "archive_admin").is_err());
        assert!(create_user(&conn, "admin", &UserData { username: "x.user".into(), password: "12345678".into(), role: "archive_admin".into() }).is_err());
    }

    #[test]
    fn an_admin_cannot_change_their_own_role_or_delete_or_stop_their_own_account() {
        let conn = auth_db();
        let id = add_users(&conn, &[("sysadmin", "system_admin"), ("admin2", "system_admin"), ("clerk", "archive_officer")]);
        assert!(matches!(update_user_role(&conn, "admin2", id("admin2"), "viewer"), Err(AppError::Validation(_))));
        assert!(matches!(delete_user(&conn, "admin2", id("admin2")), Err(AppError::Validation(_))));
        assert!(matches!(set_user_disabled(&conn, "admin2", id("admin2"), true), Err(AppError::Validation(_))));
        assert!(matches!(update_user_role(&conn, "admin2", id("sysadmin"), "viewer"), Err(AppError::Validation(_))));
        assert!(matches!(delete_user(&conn, "admin2", id("sysadmin")), Err(AppError::Validation(_))));
        // Saving the same role again changes and logs nothing.
        update_user_role(&conn, "admin2", id("admin2"), "system_admin").unwrap();
        let logged: i64 = conn.query_row("SELECT COUNT(*) FROM activity_log WHERE action='CHANGE_USER_ROLE'", [], |r| r.get(0)).unwrap();
        assert_eq!(logged, 0);
        assert_eq!(update_user_role(&conn, "admin2", id("clerk"), "viewer").unwrap().role, "viewer");
        assert!(delete_user(&conn, "admin2", id("clerk")).is_ok());
    }

    #[test]
    fn a_stopped_account_cannot_sign_in_or_act_until_enabled_again() {
        let conn = auth_db();
        let id = add_users(&conn, &[("admin", "system_admin"), ("clerk", "archive_officer")]);
        assert!(set_user_disabled(&conn, "admin", id("clerk"), true).unwrap().disabled);
        assert!(matches!(login(&conn, "clerk", "admin-password"), Err(AppError::Validation(m)) if m == DISABLED_ACCOUNT_MESSAGE));
        assert!(assert_permission(&conn, "clerk", "documents.view").is_err());
        assert!(!set_user_disabled(&conn, "admin", id("clerk"), false).unwrap().disabled);
        assert!(login(&conn, "clerk", "admin-password").is_ok());
        let last = list_users(&conn).unwrap().into_iter().find(|u| u.username == "clerk").unwrap().last_login;
        assert!(last.is_some(), "the last successful sign-in is shown in the users list");
    }

    #[test]
    fn role_permissions_can_be_changed_by_a_system_admin_and_are_enforced() {
        let conn = auth_db();
        conn.execute_batch("CREATE TABLE IF NOT EXISTS app_settings(key TEXT PRIMARY KEY, value TEXT NOT NULL DEFAULT '')").unwrap();
        let _ = add_users(&conn, &[("admin", "system_admin"), ("clerk", "archive_officer")]);
        // Built-in: «موظف» edits employees but cannot delete or see the system log.
        assert_eq!(role_groups(&conn).archive_officer, vec!["print", "reports", "employees_edit", "upload"]);
        assert_eq!(role_groups(&conn).viewer, Vec::<String>::new());
        assert!(assert_permission(&conn, "clerk", "reports.export").is_ok());
        assert!(assert_permission(&conn, "clerk", "employees.delete").is_err());
        assert!(assert_permission(&conn, "clerk", "audit.view").is_err());

        let groups = RoleGroups {
            archive_officer: vec!["employees_edit".into(), "delete".into(), "audit".into(), "admin".into(), "view".into(), "nonsense".into()],
            viewer: vec![],
        };
        // Only a System Admin may change it.
        assert!(set_role_groups(&conn, "clerk", groups.clone()).is_err());
        let saved = set_role_groups(&conn, "admin", groups).unwrap();
        // «admin», «view» and unknown rows cannot be given.
        assert_eq!(saved.archive_officer, vec!["employees_edit", "delete", "audit"]);
        assert!(assert_permission(&conn, "clerk", "employees.delete").is_ok());
        assert!(assert_permission(&conn, "clerk", "audit.view").is_ok());
        assert!(assert_permission(&conn, "clerk", "documents.upload").is_err(), "taken away");
        assert!(assert_permission(&conn, "clerk", "users.manage").is_err());
        assert!(assert_permission(&conn, "clerk", "employees.view").is_ok(), "viewing always stays");
        // «مسؤول» keeps everything, and the system log names the change in Arabic.
        assert!(assert_permission(&conn, "admin", "backups.restore").is_ok());
        let details: String = conn.query_row(
            "SELECT details FROM activity_log WHERE action='UPDATE_ROLE_PERMISSIONS' ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
        assert!(details.contains("موظف"), "{details}");
        assert_eq!(arabic_groups(&[]), "المعاينة فقط");
        // The user list carries the new permissions.
        let clerk = list_users(&conn).unwrap().into_iter().find(|u| u.username == "clerk").unwrap();
        assert!(clerk.permissions.iter().any(|p| p == "employees.delete"));
    }

    #[test]
    fn a_choice_saved_before_the_reports_row_keeps_report_export_where_it_was() {
        let conn = auth_db();
        conn.execute_batch("CREATE TABLE IF NOT EXISTS app_settings(key TEXT PRIMARY KEY, value TEXT NOT NULL DEFAULT '')").unwrap();
        let _ = add_users(&conn, &[("admin", "system_admin"), ("clerk", "archive_officer"), ("viewer", "viewer")]);
        // Saved by an older version: no «version», and no «reports» row existed.
        set_setting(&conn, ROLE_PERMISSIONS_KEY, r#"{"archive_officer":["employees_edit"],"viewer":["print"]}"#).unwrap();
        assert_eq!(role_groups(&conn).archive_officer, vec!["reports", "employees_edit"]);
        assert_eq!(role_groups(&conn).viewer, vec!["print", "reports"]);
        set_setting(&conn, ROLE_PERMISSIONS_KEY, r#"{"archive_officer":["employees_edit"],"viewer":[]}"#).unwrap();
        assert!(assert_permission(&conn, "viewer", "reports.export").is_err());
        assert!(assert_permission(&conn, "clerk", "reports.export").is_ok());
        // Saved now: taken as it is.
        set_role_groups(&conn, "admin", RoleGroups { archive_officer: vec!["employees_edit".into()], viewer: vec!["print".into()] }).unwrap();
        assert_eq!(role_groups(&conn).archive_officer, vec!["employees_edit"]);
        assert_eq!(role_groups(&conn).viewer, vec!["print"]);
        assert!(assert_permission(&conn, "clerk", "reports.export").is_err());
        assert!(assert_permission(&conn, "viewer", "documents.print").is_ok());
    }

    #[test]
    fn a_username_that_differs_only_in_letter_case_is_refused_in_arabic() {
        let conn = auth_db();
        let _ = add_users(&conn, &[("admin", "system_admin"), ("hr.clerk", "archive_officer")]);
        let error = create_user(&conn, "admin", &UserData { username: "HR.Clerk".into(), password: "Tigris7Bridge".into(), role: "viewer".into() }).unwrap_err();
        assert!(matches!(error, AppError::Validation(ref m) if m.contains("موجود")));
        let error = create_user(&conn, "admin", &UserData { username: "أحمد".into(), password: "Tigris7Bridge".into(), role: "viewer".into() }).unwrap_err();
        assert!(matches!(error, AppError::Validation(ref m) if m.contains("أحرف إنجليزية")));
    }

    #[test]
    fn repeated_failed_logins_warn_then_lock_the_username_temporarily() {
        let conn = auth_db();
        conn.execute(
            "INSERT INTO users(username,password,role) VALUES('lockme',?1,'viewer')",
            params![hash_password("correct-password").unwrap()],
        ).unwrap();
        let message = |r: AppResult<User>| match r { Err(AppError::Validation(m)) => m, Err(AppError::Unauthorized) => "wrong".into(), other => panic!("{other:?}") };
        assert_eq!(message(login(&conn, "lockme", "x")), "wrong");
        assert_eq!(message(login(&conn, "lockme", "x")), "wrong");
        assert!(message(login(&conn, "lockme", "x")).contains("بقيت محاولتان"));
        assert!(message(login(&conn, "lockme", "x")).contains("بقيت محاولة واحدة"));
        // The failure that pauses the account says so at once.
        assert!(message(login(&conn, "lockme", "x")).starts_with(LOCKOUT_PREFIX));
        // Even the correct password is refused while locked, under any letter case.
        assert!(message(login(&conn, "LockMe", "correct-password")).starts_with(LOCKOUT_PREFIX));
        clear_login_failures(&conn, "lockme");
        assert!(login(&conn, "lockme", "correct-password").is_ok());
    }

    #[test]
    fn old_failures_are_forgotten() {
        let conn = auth_db();
        conn.execute("INSERT INTO users(username,password,role) VALUES('slow',?1,'viewer')", params![hash_password("correct-password").unwrap()]).unwrap();
        for _ in 0..4 { let _ = login(&conn, "slow", "x"); }
        conn.execute("UPDATE login_failures SET last_failure=last_failure-86400", []).unwrap();
        assert!(matches!(login(&conn, "slow", "x"), Err(AppError::Unauthorized)), "a day later the count starts again");
        assert!(login(&conn, "slow", "correct-password").is_ok());
    }

    #[test]
    fn sign_in_ignores_letter_case_and_keeps_the_stored_name() {
        let conn = auth_db();
        conn.execute("INSERT INTO users(username,password,role) VALUES('it.manager',?1,'viewer')", params![hash_password("correct-password").unwrap()]).unwrap();
        let user = login(&conn, " IT.Manager ", "correct-password").unwrap();
        assert_eq!(user.username, "it.manager");
        assert!(matches!(login(&conn, &"a".repeat(65), "x"), Err(AppError::Unauthorized)));
    }

    #[test]
    fn lockout_minutes_use_arabic_number_agreement() {
        assert_eq!(arabic_minutes(1), "دقيقة واحدة");
        assert_eq!(arabic_minutes(2), "دقيقتين");
        assert_eq!(arabic_minutes(5), "5 دقائق");
        assert_eq!(arabic_minutes(11), "11 دقيقة");
    }

    #[test]
    fn successful_login_resets_failure_count() {
        let conn = auth_db();
        conn.execute(
            "INSERT INTO users(username,password,role) VALUES('resetme',?1,'viewer')",
            params![hash_password("correct-password").unwrap()],
        ).unwrap();
        for _ in 0..4 {
            assert!(login(&conn, "resetme", "wrong-password").is_err());
        }
        assert!(login(&conn, "resetme", "correct-password").is_ok());
        assert!(login(&conn, "resetme", "wrong-password").is_err());
        assert!(login(&conn, "resetme", "correct-password").is_ok());
    }

    #[test]
    fn reloaded_window_gets_the_session_account_unless_stopped_or_removed() {
        let conn = auth_db();
        conn.execute(
            "INSERT INTO users(username,password,role) VALUES('reloader',?1,'viewer')",
            params![hash_password("correct-password").unwrap()],
        ).unwrap();
        let signed_in = login(&conn, "reloader", "correct-password").unwrap();
        let restored = session_account(&conn, "reloader").unwrap();
        assert_eq!(restored.username, signed_in.username);
        assert_eq!(restored.role, signed_in.role);
        assert_eq!(restored.permissions, signed_in.permissions);
        conn.execute("UPDATE users SET disabled=1 WHERE username='reloader'", []).unwrap();
        assert!(session_account(&conn, "reloader").is_err());
        assert!(session_account(&conn, "nobody").is_err());
    }

    #[test]
    fn archive_officer_cannot_delete_or_manage_system() {
        let permissions = role_permissions("archive_officer");
        assert!(permissions.contains(&"employees.edit"));
        assert!(permissions.contains(&"documents.upload"));
        assert!(permissions.contains(&"documents.print"));
        assert!(!permissions.contains(&"employees.delete"));
        assert!(!permissions.contains(&"documents.delete"));
        assert!(!permissions.contains(&"users.manage"));
        assert!(!permissions.contains(&"settings.manage"));
        assert!(!permissions.contains(&"backups.manage"));
        assert!(!permissions.contains(&"audit.view"), "the system log is for admins only");
    }
}

pub fn get_backup_path(conn: &Connection) -> AppResult<String> {
    ensure_backup_layout(conn).ok();
    Ok(backup_path(conn).to_string_lossy().into_owned())
}

pub(crate) fn get_setting(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    conn.query_row("SELECT value FROM app_settings WHERE key=?1", params![key], |r| r.get(0))
        .optional()
        .map_err(Into::into)
}

/// The automatic-backup password, unwrapped from DPAPI. A plain-text value left by an older
/// release is re-saved protected the first time it is read.
pub(crate) fn auto_backup_password(conn: &Connection) -> AppResult<String> {
    let Some(stored) = get_setting(conn, "auto_backup_password")?.filter(|value| !value.is_empty()) else {
        return Ok(String::new());
    };
    let secret = crate::secure::unprotect_secret(&stored)?;
    if secret.legacy && !secret.value.is_empty() {
        set_setting(conn, "auto_backup_password", &crate::secure::protect_secret(&secret.value)?)?;
    }
    Ok(secret.value)
}

fn set_auto_backup_password(conn: &Connection, password: &str) -> AppResult<()> {
    set_setting(conn, "auto_backup_password", &crate::secure::protect_secret(password)?)
}

pub(crate) fn set_setting(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO app_settings(key,value) VALUES(?1,?2)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, value],
    )?;
    Ok(())
}

/// «التحديث التلقائي»: when on (the default), the program checks for a signed update after an
/// administrator signs in and offers to install it through the usual safe flow (encrypted,
/// verified backup first; only installers signed by the developer).
pub fn get_auto_update(conn: &Connection) -> AppResult<bool> {
    Ok(!matches!(get_setting(conn, "auto_update_check")?.as_deref(), Some("0") | Some("false")))
}

pub fn set_auto_update(conn: &Connection, username: &str, enabled: bool) -> AppResult<bool> {
    set_setting(conn, "auto_update_check", if enabled { "1" } else { "0" })?;
    log_activity(conn, username, "UPDATE_AUTO_UPDATE_SETTING", Some("settings"), None, None,
        Some(if enabled { "enabled" } else { "disabled" }));
    Ok(enabled)
}

/// «مواعيد تنبيه المستمسكات»: for each document type with an expiry date, how many days
/// before expiry it is flagged. The largest value is when it first shows in the alerts;
/// each smaller value is a further reminder. A type can also be switched off.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DocumentAlertRule {
    pub key: String,
    pub enabled: bool,
    pub days: Vec<u32>,
}

/// The document types the alerts cover, with their default reminder days. Each follows the
/// automatic pattern the settings screen uses: the first alert, halfway, then 7 days before.
pub const DOCUMENT_ALERT_DEFAULTS: [(&str, &[u32]); 6] = [
    ("national", &[30, 15, 7]),
    ("passport", &[180, 90, 7]),
    ("airport", &[30, 15, 7]),
    ("ministry", &[30, 15, 7]),
    ("vehicle", &[30, 15, 7]),
    // The national cards of the employee's spouses and family members («أسرة»).
    ("family", &[30, 15, 7]),
];
pub const DOCUMENT_ALERT_MAX_DAYS: u32 = 730;
pub const DOCUMENT_ALERT_MAX_REMINDERS: usize = 6;
const DOCUMENT_ALERT_SETTING: &str = "document_alert_rules";

fn default_document_alert_rules() -> Vec<DocumentAlertRule> {
    DOCUMENT_ALERT_DEFAULTS.iter()
        .map(|(key, days)| DocumentAlertRule { key: (*key).into(), enabled: true, days: days.to_vec() })
        .collect()
}

/// Sorted largest first, without repeats, each 1..=730 days, at most six.
fn normalize_alert_days(days: &[u32]) -> AppResult<Vec<u32>> {
    let mut days = days.to_vec();
    if days.iter().any(|day| *day == 0 || *day > DOCUMENT_ALERT_MAX_DAYS) {
        return Err(AppError::Validation(format!("موعد التنبيه يجب أن يكون بين 1 و {DOCUMENT_ALERT_MAX_DAYS} يوماً")));
    }
    days.sort_unstable_by(|a, b| b.cmp(a));
    days.dedup();
    if days.len() > DOCUMENT_ALERT_MAX_REMINDERS {
        return Err(AppError::Validation(format!("الحد الأقصى {DOCUMENT_ALERT_MAX_REMINDERS} مواعيد تنبيه لكل مستمسك")));
    }
    Ok(days)
}

/// Stored rules merged over the defaults: unknown types are dropped, missing ones get their
/// default, and a damaged stored value falls back to the defaults rather than failing.
pub fn get_document_alert_rules(conn: &Connection) -> AppResult<Vec<DocumentAlertRule>> {
    let stored: Vec<DocumentAlertRule> = get_setting(conn, DOCUMENT_ALERT_SETTING)?
        .and_then(|value| serde_json::from_str(&value).ok())
        .unwrap_or_default();
    Ok(default_document_alert_rules().into_iter().map(|default| {
        stored.iter()
            .find(|rule| rule.key == default.key)
            .and_then(|rule| normalize_alert_days(&rule.days).ok()
                .filter(|days| !days.is_empty() || !rule.enabled)
                .map(|days| DocumentAlertRule { key: default.key.clone(), enabled: rule.enabled, days }))
            .unwrap_or(default)
    }).collect())
}

pub fn set_document_alert_rules(conn: &Connection, username: &str, rules: &[DocumentAlertRule]) -> AppResult<Vec<DocumentAlertRule>> {
    assert_permission(conn, username, "settings.manage")?;
    let mut saved = Vec::new();
    for (key, _) in DOCUMENT_ALERT_DEFAULTS.iter() {
        let mut matching = rules.iter().filter(|rule| rule.key == *key);
        let rule = matching.next()
            .ok_or_else(|| AppError::Validation(format!("نوع المستمسك مفقود: {key}")))?;
        if matching.next().is_some() {
            return Err(AppError::Validation(format!("نوع المستمسك مكرر: {key}")));
        }
        let days = normalize_alert_days(&rule.days)?;
        if rule.enabled && days.is_empty() {
            return Err(AppError::Validation("أضف موعد تنبيه واحداً على الأقل أو أوقف التنبيه لهذا المستمسك".into()));
        }
        saved.push(DocumentAlertRule { key: (*key).into(), enabled: rule.enabled, days });
    }
    if let Some(unknown) = rules.iter().find(|rule| !DOCUMENT_ALERT_DEFAULTS.iter().any(|(key, _)| *key == rule.key)) {
        return Err(AppError::Validation(format!("نوع مستمسك غير معروف: {}", unknown.key)));
    }
    let json = serde_json::to_string(&saved).map_err(|error| AppError::Other(error.to_string()))?;
    set_setting(conn, DOCUMENT_ALERT_SETTING, &json)?;
    log_activity(conn, username, "UPDATE_DOCUMENT_ALERT_SETTINGS", Some("settings"), None, None, Some(&json));
    Ok(saved)
}

#[cfg(test)]
mod document_alert_rule_tests {
    use super::*;

    fn conn_with_admin() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::initialize_test(&conn).unwrap();
        conn.execute("INSERT INTO users(username,password,role) VALUES('alertadmin','unused','system_admin')", []).unwrap();
        conn.execute("INSERT INTO users(username,password,role) VALUES('alertviewer','unused','viewer')", []).unwrap();
        conn
    }

    fn rules_with(key: &str, enabled: bool, days: &[u32]) -> Vec<DocumentAlertRule> {
        default_document_alert_rules().into_iter()
            .map(|rule| if rule.key == key { DocumentAlertRule { key: rule.key, enabled, days: days.to_vec() } } else { rule })
            .collect()
    }

    #[test]
    fn defaults_cover_every_type_when_nothing_is_saved() {
        let conn = conn_with_admin();
        let rules = get_document_alert_rules(&conn).unwrap();
        assert_eq!(rules, default_document_alert_rules());
        assert_eq!(rules.iter().find(|r| r.key == "passport").unwrap().days, vec![180, 90, 7]);
    }

    #[test]
    fn saved_days_are_sorted_deduplicated_and_read_back() {
        let conn = conn_with_admin();
        let saved = set_document_alert_rules(&conn, "alertadmin", &rules_with("national", true, &[7, 60, 30, 60])).unwrap();
        assert_eq!(saved.iter().find(|r| r.key == "national").unwrap().days, vec![60, 30, 7]);
        assert_eq!(get_document_alert_rules(&conn).unwrap(), saved);
    }

    #[test]
    fn a_type_can_be_switched_off() {
        let conn = conn_with_admin();
        set_document_alert_rules(&conn, "alertadmin", &rules_with("vehicle", false, &[])).unwrap();
        let vehicle = get_document_alert_rules(&conn).unwrap().into_iter().find(|r| r.key == "vehicle").unwrap();
        assert!(!vehicle.enabled);
    }

    #[test]
    fn invalid_rules_are_rejected() {
        let conn = conn_with_admin();
        assert!(set_document_alert_rules(&conn, "alertadmin", &rules_with("national", true, &[0])).is_err());
        assert!(set_document_alert_rules(&conn, "alertadmin", &rules_with("national", true, &[731])).is_err());
        assert!(set_document_alert_rules(&conn, "alertadmin", &rules_with("national", true, &[])).is_err());
        assert!(set_document_alert_rules(&conn, "alertadmin", &rules_with("national", true, &[1, 2, 3, 4, 5, 6, 7])).is_err());
        let mut unknown = default_document_alert_rules();
        unknown.push(DocumentAlertRule { key: "ration".into(), enabled: true, days: vec![30] });
        assert!(set_document_alert_rules(&conn, "alertadmin", &unknown).is_err());
        let mut missing = default_document_alert_rules();
        missing.pop();
        assert!(set_document_alert_rules(&conn, "alertadmin", &missing).is_err());
    }

    #[test]
    fn only_settings_managers_can_save() {
        let conn = conn_with_admin();
        assert!(set_document_alert_rules(&conn, "alertviewer", &default_document_alert_rules()).is_err());
    }

    #[test]
    fn damaged_stored_value_falls_back_to_defaults() {
        let conn = conn_with_admin();
        set_setting(&conn, DOCUMENT_ALERT_SETTING, "not json").unwrap();
        assert_eq!(get_document_alert_rules(&conn).unwrap(), default_document_alert_rules());
    }
}

pub(crate) fn setting_bool(conn: &Connection, key: &str) -> AppResult<bool> {
    Ok(matches!(get_setting(conn, key)?.as_deref(), Some("1") | Some("true")))
}

/// Automatic backups are on when switched on in 1.0.7, or when any of the daily, weekly or
/// monthly toggles of earlier releases was on.
pub(crate) fn auto_backup_enabled(conn: &Connection) -> AppResult<bool> {
    if let Some(value) = get_setting(conn, "auto_backup_enabled")? {
        return Ok(matches!(value.as_str(), "1" | "true"));
    }
    Ok(setting_bool(conn, "auto_backup_daily_enabled")?
        || setting_bool(conn, "auto_backup_weekly_enabled")?
        || setting_bool(conn, "auto_backup_monthly_enabled")?)
}

pub(crate) fn setting_u32(conn: &Connection, key: &str, default: u32) -> AppResult<u32> {
    Ok(get_setting(conn, key)?.and_then(|value| value.parse::<u32>().ok()).unwrap_or(default))
}

pub(crate) fn backup_interval_minutes(conn: &Connection) -> AppResult<u32> {
    setting_u32(conn, "backup_interval_minutes", default_backup_interval())
}

pub(crate) fn backup_retention(conn: &Connection) -> AppResult<crate::backup_store::Retention> {
    Ok(crate::backup_store::Retention {
        keep_daily: setting_u32(conn, "backup_keep_daily", default_keep_daily())?.max(crate::backup_store::MIN_KEEP_DAILY),
        keep_weekly: setting_u32(conn, "backup_keep_weekly", default_keep_weekly())?,
        keep_monthly: setting_u32(conn, "backup_keep_monthly", default_keep_monthly())?,
        auto_delete: get_setting(conn, "backup_auto_delete")?.is_none_or(|value| matches!(value.as_str(), "1" | "true")),
    })
}

pub fn get_auto_backup_settings(conn: &Connection, user: &str) -> AppResult<AutoBackupSettings> {
    assert_permission(conn, user, "backups.manage")?;
    let has_password = get_setting(conn, "auto_backup_password")?.is_some_and(|value| !value.is_empty());
    let retention = backup_retention(conn)?;
    let usage = crate::backup_store::usage(&backup_path(conn));
    Ok(AutoBackupSettings {
        enabled: auto_backup_enabled(conn)?,
        has_password,
        password_works: has_password && auto_backup_password(conn).is_ok_and(|value| !value.is_empty()),
        interval_minutes: backup_interval_minutes(conn)?,
        keep_daily: retention.keep_daily,
        keep_weekly: retention.keep_weekly,
        keep_monthly: retention.keep_monthly,
        auto_delete: retention.auto_delete,
        last_backup: get_setting(conn, "auto_backup_last_time")?.or(get_setting(conn, "auto_backup_last_daily")?),
        last_backup_path: get_setting(conn, "auto_backup_last_daily_path")?,
        used_bytes: usage.bytes,
        backup_files: usage.backup_files,
        same_drive: matches!((crate::paths::drive_of(&crate::paths::data_root()), crate::paths::drive_of(&backup_path(conn))), (Some(a), Some(b)) if a == b),
        last_export: get_setting(conn, "backup_last_export")?,
    })
}

pub fn set_auto_backup_settings(conn: &Connection, user: &str, data: &AutoBackupSettingsData) -> AppResult<AutoBackupSettings> {
    assert_permission(conn, user, "backups.manage")?;
    if !matches!(data.interval_minutes, 0 | 30 | 60 | 120) {
        return Err(AppError::Validation("اختر مدة النسخ أثناء العمل من القائمة".into()));
    }
    if !(crate::backup_store::MIN_KEEP_DAILY..=365).contains(&data.keep_daily) {
        return Err(AppError::Validation(format!("عدد النسخ اليومية يجب أن يكون بين {} و365", crate::backup_store::MIN_KEEP_DAILY)));
    }
    if data.keep_weekly > 104 || data.keep_monthly > 120 {
        return Err(AppError::Validation("الحد الأعلى 104 نسخة أسبوعية و120 نسخة شهرية".into()));
    }
    let existing_password = get_setting(conn, "auto_backup_password")?.unwrap_or_default();
    // Moves a legacy plain-text password to DPAPI even when only the toggles change.
    if !existing_password.is_empty() { auto_backup_password(conn).ok(); }
    let password = data.password.as_deref().unwrap_or("").trim();
    if data.enabled && password.is_empty() && existing_password.is_empty() {
        return Err(AppError::Validation("أدخل كلمة مرور للنسخ التلقائية قبل التفعيل".into()));
    }
    if !password.is_empty() {
        validate_new_password(password)?;
        set_auto_backup_password(conn, password)?;
    }
    set_setting(conn, "auto_backup_enabled", if data.enabled { "1" } else { "0" })?;
    set_setting(conn, "backup_interval_minutes", &data.interval_minutes.to_string())?;
    set_setting(conn, "backup_keep_daily", &data.keep_daily.to_string())?;
    set_setting(conn, "backup_keep_weekly", &data.keep_weekly.to_string())?;
    set_setting(conn, "backup_keep_monthly", &data.keep_monthly.to_string())?;
    set_setting(conn, "backup_auto_delete", if data.auto_delete { "1" } else { "0" })?;
    let details = format!(
        "enabled={} interval={}m keep daily={} weekly={} monthly={} auto_delete={}{}",
        data.enabled, data.interval_minutes, data.keep_daily, data.keep_weekly, data.keep_monthly, data.auto_delete,
        if password.is_empty() { "" } else { " password changed" },
    );
    log_activity(conn, user, "CHANGE_SETTING", Some("settings"), None, Some("automatic_backups"), Some(&details));
    get_auto_backup_settings(conn, user)
}

const BACKUP_MAGIC_V1: &[u8; 9] = b"AUTOHRBK1";
const BACKUP_MAGIC_V2: &[u8; 9] = b"AUTOHRBK2";
const BACKUP_FORMAT_VERSION: u32 = 2;
const MAX_BACKUP_SIZE: u64 = 1024 * 1024 * 1024;
const MAX_BACKUP_FILES: usize = 100_000;
type AuditSnapshotRow = (
    Option<i64>, String, String, String, Option<String>, Option<i64>,
    Option<String>, String, Option<String>, Option<String>,
);

fn read_audit_rows(conn: &Connection) -> AppResult<Vec<AuditSnapshotRow>> {
    let mut stmt = conn.prepare("SELECT user_id,username,role,action,target_type,target_id,target_name,result,details,created_at FROM activity_log ORDER BY id")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?,r.get(9)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// After a restore, the log of the restored database already holds every entry up to the day of
/// the backup. Of the log kept from before the restore, only the entries it does not hold are
/// added back, so that nothing is lost and nothing appears twice.
fn audit_rows_to_restore(conn: &Connection, kept: Vec<AuditSnapshotRow>) -> AppResult<Vec<AuditSnapshotRow>> {
    let mut present: std::collections::HashMap<AuditSnapshotRow, usize> = std::collections::HashMap::new();
    for row in read_audit_rows(conn)? { *present.entry(row).or_default() += 1; }
    Ok(kept.into_iter().filter(|row| match present.get_mut(row) {
        Some(count) if *count > 0 => { *count -= 1; false }
        _ => true,
    }).collect())
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct BackupManifest {
    format_version: u32,
    created_at: String,
    files: Vec<BackupManifestFile>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct BackupManifestFile {
    pub(crate) path: String,
    pub(crate) size: u64,
    pub(crate) sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupProgress {
    pub percent: u8,
    pub message: String,
}

pub(crate) fn backup_progress(percent: u8, message: &str) -> BackupProgress {
    BackupProgress { percent, message: message.to_string() }
}

pub(crate) fn backup_key(password: &str, salt: &[u8]) -> AppResult<[u8; 32]> {
    validate_new_password(password)?;
    let mut key = [0u8; 32];
    Argon2::default().hash_password_into(password.as_bytes(), salt, &mut key).map_err(|e| AppError::Other(e.to_string()))?;
    Ok(key)
}

pub(crate) fn encrypt_backup(plaintext: &[u8], password: &str, magic: &[u8; 9]) -> AppResult<Vec<u8>> {
    let mut salt = [0u8; 16]; let mut nonce_bytes = [0u8; 12];
    OsRng.fill_bytes(&mut salt); OsRng.fill_bytes(&mut nonce_bytes);
    let key = backup_key(password, &salt)?;
    let ciphertext = Aes256Gcm::new_from_slice(&key).map_err(|e| AppError::Other(e.to_string()))?
        .encrypt(Nonce::from_slice(&nonce_bytes), plaintext).map_err(|e| AppError::Other(e.to_string()))?;
    let mut output = Vec::new();
    output.extend_from_slice(magic); output.extend_from_slice(&salt); output.extend_from_slice(&nonce_bytes); output.extend_from_slice(&ciphertext);
    Ok(output)
}

fn decrypt_backup(encrypted: &[u8], password: &str) -> AppResult<(bool, Vec<u8>)> {
    let header = BACKUP_MAGIC_V2.len() + 16 + 12;
    if encrypted.len() <= header {
        return Err(AppError::Validation("هذا الملف ليس نسخة احتياطية مشفرة من CNSArch، أو أنه تالف".into()));
    }
    let magic = if &encrypted[..9] == BACKUP_MAGIC_V2 {
        BACKUP_MAGIC_V2
    } else if &encrypted[..9] == BACKUP_MAGIC_V1 {
        BACKUP_MAGIC_V1
    } else {
        return Err(AppError::Validation("هذا الملف ليس نسخة احتياطية مشفرة من CNSArch، أو أنه تالف".into()));
    };
    let key = backup_key(password, &encrypted[magic.len()..magic.len() + 16])?;
    let plaintext = Aes256Gcm::new_from_slice(&key).map_err(|e| AppError::Other(e.to_string()))?
        .decrypt(Nonce::from_slice(&encrypted[magic.len() + 16..header]), &encrypted[header..])
        .map_err(|_| AppError::Validation(WRONG_BACKUP_PASSWORD.into()))?;
    Ok((magic == BACKUP_MAGIC_V1, plaintext))
}

/// Decrypts a backup written by `encrypt_backup` with the given header (format 3 snapshots).
pub(crate) fn decrypt_with_magic(encrypted: &[u8], password: &str, magic: &[u8; 9]) -> AppResult<Vec<u8>> {
    let header = magic.len() + 16 + 12;
    if encrypted.len() <= header || &encrypted[..magic.len()] != magic {
        return Err(AppError::Validation("هذا الملف ليس نسخة احتياطية صالحة للبرنامج".into()));
    }
    let key = backup_key(password, &encrypted[magic.len()..magic.len() + 16])?;
    Aes256Gcm::new_from_slice(&key).map_err(|e| AppError::Other(e.to_string()))?
        .decrypt(Nonce::from_slice(&encrypted[magic.len() + 16..header]), &encrypted[header..])
        .map_err(|_| AppError::Validation(WRONG_BACKUP_PASSWORD.into()))
}

pub(crate) const WRONG_BACKUP_PASSWORD: &str = "كلمة مرور النسخة الاحتياطية خاطئة، أو أن الملف تالف";

pub(crate) fn sha256_file(path: &Path) -> AppResult<(u64, String)> {
    let mut file = File::open(path).map_err(|e| AppError::Other(e.to_string()))?;
    let mut hash = Sha256::new();
    let mut size = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|e| AppError::Other(e.to_string()))?;
        if read == 0 { break; }
        size += read as u64;
        hash.update(&buffer[..read]);
    }
    Ok((size, hex::encode(hash.finalize())))
}

pub(crate) fn collect_backup_files(root: &Path, relative: &Path, files: &mut Vec<(String, PathBuf)>) -> AppResult<()> {
    let current = root.join(relative);
    if !current.exists() { return Ok(()); }
    for entry in std::fs::read_dir(&current).map_err(|e| AppError::Other(e.to_string()))? {
        let entry = entry.map_err(|e| AppError::Other(e.to_string()))?;
        let child_relative = relative.join(entry.file_name());
        if relative.as_os_str().is_empty() && matches!(entry.file_name().to_str(), Some("Temp" | "Exports")) {
            continue;
        }
        if entry.file_type().map_err(|e| AppError::Other(e.to_string()))?.is_dir() {
            collect_backup_files(root, &child_relative, files)?;
        } else {
            if files.len() >= MAX_BACKUP_FILES {
                return Err(AppError::Validation("Too many files to include in one backup".into()));
            }
            let archive_path = format!("Data/{}", child_relative.to_string_lossy().replace('\\', "/"));
            files.push((archive_path, entry.path()));
        }
    }
    Ok(())
}

fn collect_relative_file_paths(root: &Path, relative: &Path, files: &mut Vec<String>) -> AppResult<()> {
    for entry in std::fs::read_dir(root.join(relative)).map_err(|e| AppError::Other(e.to_string()))? {
        let entry = entry.map_err(|e| AppError::Other(e.to_string()))?;
        let child_relative = relative.join(entry.file_name());
        if entry.file_type().map_err(|e| AppError::Other(e.to_string()))?.is_dir() {
            collect_relative_file_paths(root, &child_relative, files)?;
        } else {
            files.push(child_relative.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}

/// Writes the plain (unencrypted) full archive: `database.db` from `db_snapshot`, every file of the
/// data folder under `Data/`, and `manifest.json` (format 2). Used inside a full export and, in
/// tests, inside a format-2 backup.
pub(crate) fn write_plain_archive(
    conn: &Connection,
    db_snapshot: &Path,
    out: File,
    progress: &mut dyn FnMut(BackupProgress),
) -> AppResult<()> {
    let mut zip = zip::ZipWriter::new(out);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    let mut files = vec![("database.db".to_string(), db_snapshot.to_path_buf())];
    progress(backup_progress(15, "جاري جمع الملفات والمرفقات..."));
    collect_backup_files(&storage_path(conn), Path::new(""), &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut manifest_files = Vec::with_capacity(files.len());
    let total_files = files.len().max(1);
    for (index, (archive_path, source_path)) in files.into_iter().enumerate() {
        let file_percent = 20 + (((index as u64) * 50) / (total_files as u64)) as u8;
        progress(backup_progress(file_percent.min(70), "جاري ضغط الملفات داخل النسخة..."));
        let (size, sha256) = sha256_file(&source_path)?;
        zip.start_file(&archive_path, options).map_err(|e| AppError::Other(e.to_string()))?;
        let mut source = File::open(&source_path).map_err(|e| AppError::Other(e.to_string()))?;
        std::io::copy(&mut source, &mut zip).map_err(|e| AppError::Other(e.to_string()))?;
        manifest_files.push(BackupManifestFile { path: archive_path, size, sha256 });
    }
    progress(backup_progress(72, "جاري كتابة فهرس النسخة..."));
    let manifest = BackupManifest {
        format_version: BACKUP_FORMAT_VERSION,
        created_at: chrono::Utc::now().to_rfc3339(),
        files: manifest_files,
    };
    zip.start_file("manifest.json", options).map_err(|e| AppError::Other(e.to_string()))?;
    zip.write_all(&serde_json::to_vec_pretty(&manifest).map_err(|e| AppError::Other(e.to_string()))?)
        .map_err(|e| AppError::Other(e.to_string()))?;
    zip.finish().map_err(|e| AppError::Other(e.to_string()))?.sync_all().map_err(|e| AppError::Other(e.to_string()))?;
    Ok(())
}

/// A format-2 backup (1.0.6 and earlier): the whole archive encrypted in one piece. Only tests
/// write it now, to prove such backups can still be restored.
#[cfg(test)]
pub(crate) fn create_backup_archive(
    conn: &Connection,
    password: &str,
    path: &Path,
    progress: &mut dyn FnMut(BackupProgress),
) -> AppResult<()> {
    let work_dir = crate::paths::data_root();
    std::fs::create_dir_all(&work_dir).map_err(|e| AppError::Other(e.to_string()))?;
    let db_snapshot = tempfile::NamedTempFile::new_in(&work_dir).map_err(|e| AppError::Other(e.to_string()))?;
    conn.backup(rusqlite::MAIN_DB, db_snapshot.path(), None::<fn(rusqlite::backup::Progress)>)?;
    let archive = tempfile::NamedTempFile::new_in(&work_dir).map_err(|e| AppError::Other(e.to_string()))?;
    write_plain_archive(conn, db_snapshot.path(), archive.reopen().map_err(|e| AppError::Other(e.to_string()))?, progress)?;
    let plaintext = std::fs::read(archive.path()).map_err(|e| AppError::Other(e.to_string()))?;
    let mut pending = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(|| AppError::Validation("Invalid backup destination".into()))?)
        .map_err(|e| AppError::Other(e.to_string()))?;
    pending.write_all(&encrypt_backup(&plaintext, password, BACKUP_MAGIC_V2)?).map_err(|e| AppError::Other(e.to_string()))?;
    verify_written_backup(pending.path(), password)?;
    pending.persist_noclobber(path).map_err(|e| AppError::Other(e.to_string()))?;
    Ok(())
}

/// A backup in the backup folder (manual, or the safety copy before a restore, move or update):
/// a small encrypted file with the database, whose attachments go to the shared store once.
pub(crate) fn create_backup_at(
    conn: &Connection,
    user: &str,
    password: &str,
    category: &str,
    progress: &mut dyn FnMut(BackupProgress),
) -> AppResult<String> {
    assert_permission(conn, user, "backups.manage")?;
    ensure_backup_layout(conn)?;
    let now = chrono::Local::now();
    let dir = backup_path(conn).join(category).join(now.format("%Y").to_string());
    std::fs::create_dir_all(&dir).map_err(|e| AppError::Other(e.to_string()))?;
    let stem = format!("cnsarch_{}_{}", category.to_lowercase(), now.format("%Y-%m-%d_%H%M%S"));
    // Two backups in the same second (a restore right after another) get distinct names.
    let path = (1..).map(|n| if n == 1 { dir.join(format!("{stem}.{}", crate::backup_store::BACKUP_EXTENSION)) } else { dir.join(format!("{stem}_{n}.{}", crate::backup_store::BACKUP_EXTENSION)) })
        .find(|candidate| !candidate.exists())
        .expect("a free name");
    crate::backup_store::create_snapshot(conn, password, &path, false, progress)?;
    log_activity(conn, user, "CREATE_BACKUP", Some("backup"), None, path.file_name().and_then(|n| n.to_str()), Some(category));
    Ok(path.to_string_lossy().into_owned())
}

pub fn create_backup_with_progress<F>(conn: &Connection, user: &str, password: &str, mut progress: F) -> AppResult<String>
where
    F: FnMut(BackupProgress),
{
    create_backup_at(conn, user, password, "Manual", &mut progress)
}

/// Logged actions that do not change employees, documents, attachments, users or company data.
/// An automatic backup is taken only when something else happened since the last one.
const NON_DATA_ACTIONS: &[&str] = &[
    "LOGIN", "LOGOUT", "ACCOUNT_LOCKED", "VIEW_DOCUMENT", "DOWNLOAD_DOCUMENT", "PRINT_DOCUMENT",
    "CREATE_BACKUP", "CREATE_AUTO_BACKUP", "EXPORT_BACKUP", "EXPORT_REPORT", "EXPORT_REPORT_WORD", "PRINT_REPORT",
    // Reading a card's text fills the form only; saving the form is logged separately.
    "DOCUMENT_TEXT_READ",
    "SAVE_HEALTH_REPORT", "ACCESS_DENIED", "INSTALL_UPDATE", "UPDATE_AUTO_UPDATE_SETTING",
    "CHANGE_BACKUP_FOLDER", "MOVE_DATA_FOLDER", "OPEN_EXISTING_DATA_FOLDER", "APPROVE_DATA_INTEGRITY",
    // Old automatic backups removed by the keep rule (7 daily / 4 weekly / 12 monthly).
    "DELETE_OLD_BACKUPS",
];

pub(crate) fn latest_data_change_activity_id(conn: &Connection) -> AppResult<Option<i64>> {
    let excluded = NON_DATA_ACTIONS.iter().map(|a| format!("'{a}'")).collect::<Vec<_>>().join(",");
    conn.query_row(
        &format!("SELECT MAX(id) FROM activity_log
         WHERE result='Success'
           AND action NOT IN ({excluded})
           -- Changing the automatic-backup settings is not a change to the data either.
           AND NOT (action='CHANGE_SETTING' AND target_name='automatic_backups')
           AND (target_type IS NOT NULL OR action='SCAN_DOCUMENT')"),
        [],
        |row| row.get(0),
    ).map_err(Into::into)
}

pub(crate) fn parse_setting_i64(conn: &Connection, key: &str) -> AppResult<Option<i64>> {
    Ok(get_setting(conn, key)?.and_then(|value| value.parse::<i64>().ok()))
}

pub fn run_due_automatic_backups_with_progress<F>(conn: &Connection, in_session: bool, mut progress: F) -> AppResult<Vec<String>>
where
    F: FnMut(BackupProgress),
{
    crate::backup_store::run_due_automatic_backups(conn, in_session, &mut progress)
}

pub(crate) fn validate_database(path: &Path) -> AppResult<()> {
    let source_conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    validate_database_connection(&source_conn)
}

fn validate_database_connection(source_conn: &Connection) -> AppResult<()> {
    source_conn.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
        .and_then(|result| if result == "ok" { Ok(result) } else { Err(rusqlite::Error::InvalidQuery) })?;
    let required_tables: i64 = source_conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('users','employees','company_config','app_settings','activity_log')",
        [], |r| r.get(0),
    ).map_err(|_| AppError::Validation("النسخة الاحتياطية من إصدار غير مدعوم من البرنامج".into()))?;
    if required_tables != 5 { return Err(AppError::Validation("النسخة الاحتياطية ناقصة ولا تحتوي على بيانات البرنامج الأساسية".into())); }
    let foreign_key_errors: i64 = source_conn.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| r.get(0))
        .map_err(|_| AppError::Validation("Backup relationships could not be validated".into()))?;
    if foreign_key_errors > 0 { return Err(AppError::Validation("Backup contains inconsistent relationships".into())); }
    let invalid_roles: i64 = source_conn.query_row(
        "SELECT COUNT(*) FROM users WHERE role NOT IN ('system_admin','archive_admin','archive_officer','viewer')", [], |r| r.get(0)
    ).map_err(|_| AppError::Validation("النسخة الاحتياطية من إصدار غير مدعوم من البرنامج".into()))?;
    if invalid_roles > 0 { return Err(AppError::Validation("Backup contains unsupported roles".into())); }
    Ok(())
}

/// The files that the records themselves point to: the logo, employee photos and cards, family
/// members' cards, vehicle registration images, employee attachments and the archive and outgoing documents' attachments.
/// `document_metadata` is not included: it only describes the files these records name.
pub(crate) fn record_references(conn: &Connection) -> AppResult<Vec<String>> {
    let mut out = Vec::<String>::new();
    // Registration images per vehicle exist from schema v3 on.
    let vehicle_columns: Vec<String> = {
        let mut stmt = conn.prepare("PRAGMA table_info(employee_vehicles)")?;
        let columns = stmt.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<_>>()?;
        columns
    };
    for column in ["annual_front_path", "annual_back_path"] {
        if vehicle_columns.iter().any(|name| name == column) {
            let mut stmt = conn.prepare(&format!("SELECT {column} FROM employee_vehicles WHERE {column} IS NOT NULL"))?;
            out.extend(stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
        }
    }
    for query in [
        "SELECT logo_path FROM company_config WHERE logo_path IS NOT NULL",
        "SELECT photo_path FROM employees WHERE photo_path IS NOT NULL",
        "SELECT civil_id_front_path FROM employees WHERE civil_id_front_path IS NOT NULL",
        "SELECT civil_id_back_path FROM employees WHERE civil_id_back_path IS NOT NULL",
        "SELECT residence_card_front_path FROM employees WHERE residence_card_front_path IS NOT NULL",
        "SELECT residence_card_back_path FROM employees WHERE residence_card_back_path IS NOT NULL",
        "SELECT airport_badge_front_path FROM employees WHERE airport_badge_front_path IS NOT NULL",
        "SELECT airport_badge_back_path FROM employees WHERE airport_badge_back_path IS NOT NULL",
        "SELECT ministry_badge_front_path FROM employees WHERE ministry_badge_front_path IS NOT NULL",
        "SELECT ministry_badge_back_path FROM employees WHERE ministry_badge_back_path IS NOT NULL",
        "SELECT national_card_front_path FROM employee_spouses WHERE national_card_front_path IS NOT NULL",
        "SELECT national_card_back_path FROM employee_spouses WHERE national_card_back_path IS NOT NULL",
        "SELECT national_card_front_path FROM employee_family_members WHERE national_card_front_path IS NOT NULL",
        "SELECT national_card_back_path FROM employee_family_members WHERE national_card_back_path IS NOT NULL",
        "SELECT file_path FROM employee_attachments",
        "SELECT file_path FROM general_docs WHERE file_path IS NOT NULL",
        "SELECT file_path FROM general_doc_attachments",
        "SELECT file_path FROM outgoing_doc_attachments",
    ] {
        let mut stmt = conn.prepare(query)?;
        out.extend(stmt.query_map([], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    for query in [
        "SELECT attachment_paths FROM employees",
        "SELECT passport_attachment_paths FROM employees",
        "SELECT ration_card_attachment_paths FROM employees",
    ] {
        let mut stmt = conn.prepare(query)?;
        for json in stmt.query_map([], |row| row.get::<_, Option<String>>(0))? {
            if let Some(json) = json? {
                let paths: Vec<String> = serde_json::from_str(&json)
                    .map_err(|_| AppError::Validation("Backup contains invalid attachment metadata".into()))?;
                out.extend(paths);
            }
        }
    }
    Ok(out)
}

pub(crate) fn validate_backup_references(database_path: &Path, staging: &Path) -> AppResult<()> {
    validate_backup_references_with(database_path, &|relative| staging.join("Data").join(relative).is_file())
}

/// Every file the database points to must be in the backup; `present` answers for a path
/// relative to the data folder.
pub(crate) fn validate_backup_references_with(database_path: &Path, present: &dyn Fn(&Path) -> bool) -> AppResult<()> {
    let conn = Connection::open(database_path)?;
    let mut references = Vec::<String>::new();
    let metadata_columns: Vec<String> = {
        let mut stmt = conn.prepare("PRAGMA table_info(document_metadata)")?;
        let columns = stmt.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<_>>()?;
        columns
    };
    // Older backups have no scanner columns; current backups must contain both image versions.
    for column in ["original_path", "processed_path"] {
        if metadata_columns.iter().any(|name| name == column) {
            let mut stmt = conn.prepare(&format!("SELECT {column} FROM document_metadata WHERE {column} IS NOT NULL"))?;
            references.extend(stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
        }
    }
    if metadata_columns.iter().any(|name| name == "parent_path") {
        let mut stmt = conn.prepare("SELECT stored_path FROM document_metadata WHERE parent_path IS NOT NULL")?;
        references.extend(stmt.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?);
    }
    references.extend(record_references(&conn)?);
    for reference in references {
        let relative = crate::files::safe_relative_path(&reference)?;
        if !present(&relative) {
            return Err(AppError::Validation(format!("النسخة ينقصها ملف مرفق: {reference}")));
        }
    }
    Ok(())
}

#[cfg(test)]
fn extract_and_validate_backup(plaintext: &[u8], staging: &Path) -> AppResult<BackupManifest> {
    extract_and_validate_archive(std::io::Cursor::new(plaintext), staging)
}

/// Unpacks a full archive (format 2, or the inside of a format-4 export) into `staging` and
/// checks it completely before anything live is touched.
pub(crate) fn extract_and_validate_archive<R: Read + std::io::Seek>(reader: R, staging: &Path) -> AppResult<BackupManifest> {
    std::fs::create_dir_all(staging.join("Data")).map_err(|e| AppError::Other(e.to_string()))?;
    let mut archive = zip::ZipArchive::new(reader).map_err(|_| AppError::Validation("Backup archive is damaged".into()))?;
    if archive.len() > MAX_BACKUP_FILES + 1 {
        return Err(AppError::Validation("Backup contains too many files".into()));
    }
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|_| AppError::Validation("Backup archive is damaged".into()))?;
        let enclosed = entry.enclosed_name().ok_or_else(|| AppError::Validation("Backup contains an unsafe path".into()))?;
        let destination = staging.join(enclosed);
        if entry.is_dir() {
            std::fs::create_dir_all(&destination).map_err(|e| AppError::Other(e.to_string()))?;
            continue;
        }
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).map_err(|e| AppError::Other(e.to_string()))?;
        }
        let mut output = File::create(&destination).map_err(|e| AppError::Other(e.to_string()))?;
        std::io::copy(&mut entry, &mut output).map_err(|e| AppError::Other(e.to_string()))?;
    }
    let manifest: BackupManifest = serde_json::from_slice(
        &std::fs::read(staging.join("manifest.json")).map_err(|_| AppError::Validation("Backup manifest is missing".into()))?
    ).map_err(|_| AppError::Validation("Backup manifest is invalid".into()))?;
    if manifest.format_version != BACKUP_FORMAT_VERSION {
        return Err(AppError::Validation("Backup format is not supported".into()));
    }
    if manifest.files.len() > MAX_BACKUP_FILES {
        return Err(AppError::Validation("Backup contains too many files".into()));
    }
    let manifest_paths: HashSet<&str> = manifest.files.iter().map(|item| item.path.as_str()).collect();
    if manifest_paths.len() != manifest.files.len() || !manifest_paths.contains("database.db") {
        return Err(AppError::Validation("Backup manifest contains invalid or duplicate entries".into()));
    }
    let mut extracted = Vec::new();
    collect_relative_file_paths(staging, Path::new(""), &mut extracted)?;
    for path in extracted {
        if path != "manifest.json" && !manifest_paths.contains(path.as_str()) {
            return Err(AppError::Validation(format!("Backup contains unlisted file {path}")));
        }
    }
    for item in &manifest.files {
        let relative = crate::files::safe_relative_path(&item.path)?;
        let path = staging.join(relative);
        let (size, sha256) = sha256_file(&path)?;
        if size != item.size || sha256 != item.sha256 {
            return Err(AppError::Validation(format!("Backup integrity check failed for {}", item.path)));
        }
    }
    validate_database(&staging.join("database.db"))?;
    validate_backup_references(&staging.join("database.db"), staging)?;
    trial_restore_database(&staging.join("database.db"))?;
    Ok(manifest)
}

// Exercise the real SQLite restore API in isolation before touching live data.
pub(crate) fn trial_restore_database(source: &Path) -> AppResult<()> {
    let trial = tempfile::tempdir().map_err(|e| AppError::Other(e.to_string()))?;
    let mut conn = Connection::open(trial.path().join("trial.db"))?;
    conn.restore(rusqlite::MAIN_DB, source, None::<fn(rusqlite::backup::Progress)>)?;
    // Reject backups made by a newer AutoHR, and prove an older one upgrades cleanly.
    crate::db::upgrade_restored(&conn)?;
    crate::scanner::ensure_metadata_columns(&conn)?;
    validate_database_connection(&conn)
}

/// Which kind of backup a file is, from its first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BackupKind { DatabaseOnly, Full, Snapshot, FullExport }

pub(crate) fn backup_kind(path: &Path) -> AppResult<BackupKind> {
    let mut magic = [0u8; 9];
    File::open(path).and_then(|mut file| file.read_exact(&mut magic))
        .map_err(|_| AppError::Validation("تعذرت قراءة ملف النسخة الاحتياطية".into()))?;
    match &magic {
        m if m == BACKUP_MAGIC_V1 => Ok(BackupKind::DatabaseOnly),
        m if m == BACKUP_MAGIC_V2 => Ok(BackupKind::Full),
        m if m == crate::backup_store::SNAPSHOT_MAGIC => Ok(BackupKind::Snapshot),
        m if m == crate::backup_store::STREAM_MAGIC => Ok(BackupKind::FullExport),
        _ => Err(AppError::Validation("هذا الملف ليس نسخة احتياطية صالحة للبرنامج".into())),
    }
}

/// Opens a backup of any supported kind into `staging` (database.db and Data/) and checks it
/// completely: hashes, database integrity, every referenced file, and a trial restore.
pub(crate) fn stage_backup(path: &Path, password: &str, staging: &Path) -> AppResult<()> {
    match backup_kind(path)? {
        BackupKind::DatabaseOnly => Err(AppError::Validation(
            "هذه نسخة قديمة جدًا فيها قاعدة البيانات فقط بدون المرفقات، ولا يمكن استعادتها بأمان.".into(),
        )),
        BackupKind::Full => {
            let size = std::fs::metadata(path).map_err(|e| AppError::Other(e.to_string()))?.len();
            if size == 0 || size > MAX_BACKUP_SIZE {
                return Err(AppError::Validation("ملف النسخة فارغ أو أكبر من المسموح لهذا النوع القديم من النسخ".into()));
            }
            let encrypted = std::fs::read(path).map_err(|e| AppError::Other(e.to_string()))?;
            let (_, plaintext) = decrypt_backup(&encrypted, password)?;
            extract_and_validate_archive(std::io::Cursor::new(plaintext), staging).map(|_| ())
        }
        BackupKind::Snapshot => crate::backup_store::materialize_snapshot(path, password, staging),
        BackupKind::FullExport => {
            // Next to the staging folder, not inside it: everything inside must be listed in the backup.
            let plain = tempfile::NamedTempFile::new_in(staging.parent().unwrap_or(staging)).map_err(|e| AppError::Other(e.to_string()))?;
            crate::backup_store::decrypt_stream_file(path, plain.as_file(), password)?;
            let reader = plain.reopen().map_err(|e| AppError::Other(e.to_string()))?;
            let result = extract_and_validate_archive(std::io::BufReader::new(reader), staging).map(|_| ());
            drop(plain);
            result
        }
    }
}

pub(crate) fn verify_written_backup(path: &Path, password: &str) -> AppResult<()> {
    match backup_kind(path)? {
        BackupKind::Snapshot => crate::backup_store::verify_snapshot_file(path, password),
        BackupKind::DatabaseOnly => Err(AppError::Validation("Full backup verification requires a v2 backup".into())),
        _ => {
            let staging = tempfile::tempdir().map_err(|e| AppError::Other(e.to_string()))?;
            stage_backup(path, password, staging.path())
        }
    }
}

/// Settings that belong to this computer's backups, not to the data: they are kept as they are
/// when a backup is restored, so a restore never switches automatic backups off or loses the
/// attachment store key. The marker of the last backed-up change is cleared, so the restored
/// data is backed up again at the next opportunity.
fn backup_settings_to_keep(conn: &Connection) -> AppResult<Vec<(String, String)>> {
    let mut stmt = conn.prepare(
        r"SELECT key,value FROM app_settings
          WHERE (key LIKE 'auto\_backup\_%' ESCAPE '\' OR key LIKE 'backup\_%' ESCAPE '\')
            AND key NOT LIKE '%change\_id' ESCAPE '\'",
    )?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn put_back_backup_settings(conn: &Connection, kept: &[(String, String)]) -> AppResult<()> {
    conn.execute(
        r"DELETE FROM app_settings WHERE key LIKE 'auto\_backup\_%' ESCAPE '\' OR key LIKE 'backup\_%' ESCAPE '\'",
        [],
    )?;
    for (key, value) in kept {
        set_setting(conn, key, value)?;
    }
    Ok(())
}

pub fn restore_backup_with_progress<F>(conn: &mut Connection, user: &str, source_path: &str, password: &str, mut progress: F) -> AppResult<String>
where
    F: FnMut(BackupProgress),
{
    // A restore replaces the users table too, so it is limited to System Admins.
    assert_permission(conn, user, "backups.restore")?;
    let source = Path::new(source_path);
    progress(backup_progress(2, "جاري تجهيز عملية الاستعادة..."));
    let result = if !crate::backup_store::is_backup_extension(source) {
        Err(AppError::Validation("اختر ملف نسخة احتياطية بامتداد .cnsarchbak (أو .autohrbak للنسخ القديمة)".into()))
    } else {
        restore_inner(conn, user, source, password, &mut progress)
    };
    if let Err(error) = &result {
        // A failed restore is recorded too: it is the most sensitive operation in the program.
        let reason = serde_json::to_string(error).unwrap_or_default();
        log_audit(conn, Some(user), "RESTORE_BACKUP", Some("backup"), None, source.file_name().and_then(|n| n.to_str()), "Failure", Some(reason.trim_matches('"')));
    }
    result
}

/// Returns where the safety copy taken just before the restore was saved.
fn restore_inner(conn: &mut Connection, user: &str, source: &Path, password: &str, progress: &mut dyn FnMut(BackupProgress)) -> AppResult<String> {
    progress(backup_progress(6, "جاري فحص ملف النسخة الاحتياطية..."));
    if !source.is_file() {
        return Err(AppError::Validation("تعذرت قراءة ملف النسخة الاحتياطية".into()));
    }
    progress(backup_progress(12, "جاري فك التشفير وفحص الملفات وتجربة الاستعادة المؤقتة..."));
    let staging = tempfile::tempdir_in(crate::paths::data_root()).map_err(|e| AppError::Other(e.to_string()))?;
    stage_backup(source, password, staging.path())?;
    progress(backup_progress(45, "جاري إنشاء نسخة أمان قبل الاستعادة..."));
    let mut backup_progress_mapper = |step: BackupProgress| {
        let mapped = 45 + (((step.percent as u16) * 18) / 100) as u8;
        progress(backup_progress(mapped.min(63), "جاري إنشاء نسخة أمان قبل الاستعادة..."));
    };
    let safety_copy = create_backup_at(conn, user, password, "PreRestore", &mut backup_progress_mapper)?;
    // Kept after the safety copy, so that its own entry is not lost.
    let audit: Vec<AuditSnapshotRow> = read_audit_rows(conn)?;
    let kept_settings = backup_settings_to_keep(conn)?;
    let kept_recovery = crate::account::recovery_to_keep(conn)?;
    progress(backup_progress(65, "جاري تجهيز ملفات الاستعادة..."));
    let current_data = storage_path(conn);
    let data_root = crate::paths::data_root();
    let rollback_data = data_root.join("Data.restore.rollback");
    let rollback_database = data_root.join("database.restore.rollback.db");
    let restore_marker = data_root.join("restore.in_progress");
    std::fs::remove_dir_all(&rollback_data).ok();
    std::fs::remove_file(&rollback_database).ok();
    progress(backup_progress(70, "جاري حفظ نسخة تراجع من قاعدة البيانات الحالية..."));
    conn.backup(rusqlite::MAIN_DB, &rollback_database, None::<fn(rusqlite::backup::Progress)>)?;
    std::fs::write(&restore_marker, b"AutoHR restore in progress").map_err(|e| AppError::Other(e.to_string()))?;
    // From here on, any early exit must remove the marker: otherwise the next start would roll
    // the database back over work done after this failed attempt.
    let give_up = |error: AppError| {
        std::fs::remove_file(&rollback_database).ok();
        std::fs::remove_file(&restore_marker).ok();
        error
    };
    let staged_data = staging.path().join("Data");
    progress(backup_progress(76, "جاري استبدال المرفقات والملفات..."));
    if current_data.exists() {
        std::fs::rename(&current_data, &rollback_data).map_err(|error| give_up(AppError::Validation(format!(
            "تعذر استبدال مجلد المرفقات، ولم يتغير شيء. أغلق أي ملف مرفق مفتوح في برنامج آخر وأي نافذة لمجلد البيانات، ثم أعد المحاولة. ({error})"
        ))))?;
    }
    if let Err(error) = std::fs::rename(&staged_data, &current_data) {
        if rollback_data.exists() { std::fs::rename(&rollback_data, &current_data).ok(); }
        return Err(give_up(AppError::Other(error.to_string())));
    }
    progress(backup_progress(86, "جاري استعادة قاعدة البيانات..."));
    // The seal triggers belong to the database being replaced; they are put back afterwards.
    crate::integrity::detach(conn);
    let mut restored_version = crate::db::SCHEMA_VERSION;
    if let Err(error) = conn.restore(rusqlite::MAIN_DB, staging.path().join("database.db"), None::<fn(rusqlite::backup::Progress)>).map_err(AppError::from)
        .and_then(|_| crate::db::upgrade_restored(conn).map_err(AppError::from))
        .and_then(|version| { restored_version = version; crate::scanner::ensure_metadata_columns(conn).map_err(AppError::from) }) {
        std::fs::remove_dir_all(&current_data).ok();
        if rollback_data.exists() { std::fs::rename(&rollback_data, &current_data).ok(); }
        conn.restore(rusqlite::MAIN_DB, &rollback_database, None::<fn(rusqlite::backup::Progress)>).ok();
        crate::integrity::attach(conn, false);
        return Err(give_up(error));
    }
    // A backup made on another computer, or before seals existed, is accepted by the System Admin
    // who restores it; a backup sealed on this computer keeps its own seals and is checked as is.
    let seal_state = crate::integrity::attach(conn, false);
    let sealed_here = seal_state == crate::integrity::State::Verified;
    if seal_state == crate::integrity::State::Unapproved {
        crate::integrity::approve(conn, user, "restore")?;
    }
    put_back_backup_settings(conn, &kept_settings)?;
    // Backups older than account identities (v12) recognise the administrator by its row.
    crate::account::put_back_recovery(conn, &kept_recovery, restored_version < 12, sealed_here)?;
    progress(backup_progress(94, "جاري إعادة ربط سجل التدقيق..."));
    for row in audit_rows_to_restore(conn, audit)? {
        conn.execute(
            "INSERT INTO activity_log(user_id,username,role,action,target_type,target_id,target_name,result,details,created_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![row.0,row.1,row.2,row.3,row.4,row.5,row.6,row.7,row.8,row.9],
        )?;
    }
    log_activity(conn, user, "RESTORE_BACKUP", Some("backup"), None, source.file_name().and_then(|n| n.to_str()), None);
    std::fs::remove_dir_all(&rollback_data).ok();
    std::fs::remove_file(&rollback_database).ok();
    std::fs::remove_file(&restore_marker).ok();
    progress(backup_progress(100, "اكتملت استعادة النسخة الاحتياطية"));
    Ok(safety_copy)
}

pub(crate) fn stored_document_path(conn: &Connection, relative_path: &str) -> AppResult<std::path::PathBuf> {
    let relative = Path::new(relative_path);
    if relative.is_absolute() || relative.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::Prefix(_))) {
        return Err(AppError::Validation("Invalid document path".into()));
    }
    if !relative_path.replace('\\', "/").starts_with("Files/") {
        return Err(AppError::Validation("Only stored documents can be downloaded".into()));
    }
    let source = storage_path(conn).join(relative);
    if !source.is_file() { return Err(AppError::NotFound); }
    Ok(source)
}

fn archive_document_path(conn: &Connection, relative_path: &str) -> AppResult<std::path::PathBuf> {
    let source = stored_document_path(conn, relative_path)?;
    let exists: bool = conn.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM general_doc_attachments WHERE file_path=?1
            UNION ALL
            SELECT 1 FROM outgoing_doc_attachments WHERE file_path=?1
        )",
        params![relative_path],
        |row| row.get(0),
    )?;
    if !exists { return Err(AppError::NotFound); }
    Ok(source)
}

pub fn document_preview_path(conn: &Connection, user: &str, relative_path: &str) -> AppResult<String> {
    assert_permission(conn, user, "documents.view")?;
    archive_document_path(conn, relative_path)?;
    let source = crate::scanner::effective_path(conn, relative_path)?;
    log_activity(conn, user, "VIEW_DOCUMENT", Some("document"), None, Some(relative_path), None);
    Ok(source.to_string_lossy().into_owned())
}

pub fn read_document(conn: &Connection, user: &str, relative_path: &str) -> AppResult<Vec<u8>> {
    assert_permission(conn, user, "documents.view")?;
    archive_document_path(conn, relative_path)?;
    let source = crate::scanner::effective_path(conn, relative_path)?;
    std::fs::read(&source).map_err(|e| AppError::Other(e.to_string()))
}

pub fn print_document(conn: &Connection, user: &str, relative_path: &str) -> AppResult<()> {
    assert_permission(conn, user, "documents.print")?;
    archive_document_path(conn, relative_path)?;
    log_activity(conn, user, "PRINT_DOCUMENT", Some("document"), None, Some(relative_path), None);
    Ok(())
}

pub fn download_document(conn: &Connection, user: &str, relative_path: &str, destination_path: &str) -> AppResult<String> {
    assert_permission(conn, user, "documents.download")?;
    stored_document_path(conn, relative_path)?;
    let source = crate::scanner::effective_path(conn, relative_path)?;
    let name = source.file_name().ok_or_else(|| AppError::Validation("Invalid document name".into()))?;
    let destination = Path::new(destination_path);
    if destination.file_name().is_none() || !destination.parent().is_some_and(Path::is_dir) {
        return Err(AppError::Validation("Invalid download destination".into()));
    }
    // The copy may only produce a file of the same type, so a download can never be used to
    // write or overwrite an executable, script or DLL elsewhere on the computer.
    let extension_of = |path: &Path| path.extension().and_then(|e| e.to_str()).map(|e| match e.to_ascii_lowercase().as_str() {
        "jpeg" => "jpg".to_string(),
        other => other.to_string(),
    });
    if extension_of(&source).is_none() || extension_of(&source) != extension_of(destination) {
        return Err(AppError::Validation("The download must keep the document's file type".into()));
    }
    std::fs::copy(&source, destination).map_err(|e| AppError::Other(e.to_string()))?;
    log_activity(conn, user, "DOWNLOAD_DOCUMENT", Some("document"), None, name.to_str(), Some(&destination.to_string_lossy()));
    Ok(destination.to_string_lossy().into_owned())
}

// ── Job grades and steps («الدرجة الوظيفية» و«رقم المرحلة») ─────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct JobLists {
    pub grades: Vec<String>,
    pub steps: Vec<String>,
}

/// The civil-service grades (قانون رواتب موظفي الدولة) as a starting list; the settings can change it.
fn default_job_grades() -> Vec<String> {
    ["الدرجة العليا (أ)", "الدرجة العليا (ب)", "الدرجة الأولى", "الدرجة الثانية", "الدرجة الثالثة", "الدرجة الرابعة",
     "الدرجة الخامسة", "الدرجة السادسة", "الدرجة السابعة", "الدرجة الثامنة", "الدرجة التاسعة", "الدرجة العاشرة"]
        .iter().map(|v| v.to_string()).collect()
}

fn default_job_steps() -> Vec<String> {
    (1..=11).map(|n| n.to_string()).collect()
}

fn normalize_list(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
        if !value.is_empty() && !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

/// The lists offered in the employee file. Until they are saved once, the grades are the standard
/// list plus any grade already typed in an employee record, so nothing existing disappears.
pub fn get_job_lists(conn: &Connection) -> AppResult<JobLists> {
    let read = |key: &str| -> AppResult<Option<Vec<String>>> {
        Ok(get_setting(conn, key)?.and_then(|json| serde_json::from_str::<Vec<String>>(&json).ok()).map(|v| normalize_list(&v)).filter(|v| !v.is_empty()))
    };
    let grades = match read("job_grades")? {
        Some(saved) => saved,
        None => {
            let mut grades = default_job_grades();
            let mut stmt = conn.prepare("SELECT DISTINCT TRIM(job_grade) FROM employees WHERE TRIM(IFNULL(job_grade,''))<>'' ORDER BY 1")?;
            let typed: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            grades.extend(typed);
            normalize_list(&grades)
        }
    };
    Ok(JobLists { grades, steps: read("job_steps")?.unwrap_or_else(default_job_steps) })
}

pub fn set_job_lists(conn: &Connection, user: &str, lists: &JobLists) -> AppResult<JobLists> {
    assert_permission(conn, user, "settings.manage")?;
    let grades = normalize_list(&lists.grades);
    let steps = normalize_list(&lists.steps);
    if grades.is_empty() || steps.is_empty() {
        return Err(AppError::Validation("أضف درجة واحدة ومرحلة واحدة على الأقل".into()));
    }
    if grades.len() > 60 || steps.len() > 60 || grades.iter().chain(&steps).any(|v| v.chars().count() > 60) {
        return Err(AppError::Validation("القائمة طويلة جدًا (الحد 60 عنصرًا، وكل عنصر 60 حرفًا)".into()));
    }
    set_setting(conn, "job_grades", &serde_json::to_string(&grades).map_err(|e| AppError::Other(e.to_string()))?)?;
    set_setting(conn, "job_steps", &serde_json::to_string(&steps).map_err(|e| AppError::Other(e.to_string()))?)?;
    log_activity(conn, user, "CHANGE_SETTING", Some("settings"), None, Some("job_lists"),
        Some(&format!("{} grades, {} steps", grades.len(), steps.len())));
    Ok(JobLists { grades, steps })
}

// ── What a backup holds (shown before a restore) ────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct BackupSummary {
    /// «نسخة يومية»، «نسخة يدوية»، «نسخة كاملة»...
    pub kind: String,
    /// The last recorded change in the backup's log (local time), roughly when it was made.
    pub last_change: Option<String>,
    pub file_time: Option<String>,
    pub employees: i64,
    pub archive_documents: i64,
    pub users: i64,
    pub attachments: i64,
    pub size_bytes: u64,
}

/// Opens and fully checks a backup without changing anything, and says what it holds.
/// The caller checks `backups.restore` first.
pub fn inspect_backup(source_path: &str, password: &str) -> AppResult<BackupSummary> {
    let source = Path::new(source_path);
    let kind = backup_kind(source)?;
    let staging = tempfile::tempdir_in(crate::paths::data_root()).map_err(|e| AppError::Other(e.to_string()))?;
    stage_backup(source, password, staging.path())?;
    let db = Connection::open_with_flags(staging.path().join("database.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0);
    let mut files = Vec::new();
    collect_relative_file_paths(&staging.path().join("Data"), Path::new(""), &mut files).ok();
    let name = source.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_lowercase();
    let label = match kind {
        BackupKind::FullExport => "نسخة كاملة (ملف واحد)",
        _ if name.contains("_daily_") => "نسخة تلقائية يومية",
        _ if name.contains("_weekly_") || name.contains("_monthly_") => "نسخة تلقائية",
        _ if name.contains("_prerestore_") => "نسخة أمان قبل استعادة",
        _ if name.contains("_premove_") => "نسخة أمان قبل نقل المجلد",
        _ if name.contains("_preupdate_") => "نسخة أمان قبل تحديث",
        _ if name.contains("_export_") => "نسخة مصدّرة",
        _ => "نسخة يدوية",
    };
    let metadata = std::fs::metadata(source).ok();
    Ok(BackupSummary {
        kind: label.into(),
        last_change: db.query_row("SELECT datetime(MAX(created_at),'localtime') FROM activity_log", [], |r| r.get(0)).ok().flatten(),
        file_time: metadata.as_ref().and_then(|m| m.modified().ok())
            .map(|time| chrono::DateTime::<chrono::Local>::from(time).format("%Y-%m-%d %H:%M").to_string()),
        employees: count("SELECT COUNT(*) FROM employees"),
        archive_documents: count("SELECT COUNT(*) FROM general_docs"),
        users: count("SELECT COUNT(*) FROM users"),
        attachments: files.len() as i64,
        size_bytes: metadata.map(|m| m.len()).unwrap_or(0),
    })
}

// ── «نوع الوثيقة»: a shared list managed from the document form ─────────────────────────

const DOC_KIND_MAX_CHARS: usize = 60;
const DOC_KIND_COLORS: &[&str] = &["blue", "violet", "green", "amber", "red", "pink", "teal", "slate"];
const INTERNAL_MEMO_KIND: &str = "مذكرة داخلية";

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct DocKind {
    pub name: String,
    pub color: String,
    #[serde(default)]
    pub hidden: bool,
    /// Set by the screen when a kind is renamed, so the documents follow; never stored.
    #[serde(default, skip_serializing)]
    pub previous_name: Option<String>,
}

fn default_doc_kinds() -> Vec<DocKind> {
    [("كتاب رسمي", "blue"), (INTERNAL_MEMO_KIND, "violet"), ("تعميم", "green"), ("أمر إداري", "amber")]
        .into_iter().map(|(name, color)| DocKind { name: name.into(), color: color.into(), hidden: false, previous_name: None }).collect()
}

/// The kind to store on a document: its trimmed name, or nothing.
fn doc_kind_value(data: &GeneralDocData) -> Option<String> {
    data.doc_type.as_deref().map(str::trim).filter(|kind| !kind.is_empty()).map(str::to_string)
}

pub fn get_document_kinds(conn: &Connection) -> AppResult<Vec<DocKind>> {
    let value: String = conn.query_row("SELECT value FROM app_settings WHERE key='document_kinds'", [], |r| r.get(0))
        .unwrap_or_default();
    let kinds: Vec<DocKind> = serde_json::from_str(&value).unwrap_or_default();
    Ok(if kinds.is_empty() { default_doc_kinds() } else { kinds })
}

/// Saves the list. A renamed kind renames it on every document; a kind still used by documents
/// cannot be removed (it can be hidden instead).
pub fn set_document_kinds(conn: &Connection, user: &str, kinds: &[DocKind]) -> AppResult<Vec<DocKind>> {
    assert_permission(conn, user, "documents.manage")?;
    let mut cleaned: Vec<DocKind> = Vec::new();
    for kind in kinds {
        let name = kind.name.trim().to_string();
        if name.is_empty() { return Err(AppError::Validation("اكتب اسمًا لكل نوع".into())); }
        if name.chars().count() > DOC_KIND_MAX_CHARS { return Err(AppError::Validation("اسم نوع الوثيقة طويل جدًا".into())); }
        if cleaned.iter().any(|other| other.name == name) { return Err(AppError::Validation(format!("يوجد نوعان باسم «{name}»"))); }
        let color = if DOC_KIND_COLORS.contains(&kind.color.as_str()) { kind.color.clone() } else { "slate".into() };
        let previous_name = kind.previous_name.as_deref().map(str::trim).filter(|old| !old.is_empty() && *old != name).map(str::to_string);
        cleaned.push(DocKind { name, color, hidden: kind.hidden, previous_name });
    }
    if cleaned.is_empty() || cleaned.len() > 50 { return Err(AppError::Validation("عدد أنواع الوثائق غير صالح".into())); }
    if cleaned.iter().all(|kind| kind.hidden) { return Err(AppError::Validation("يجب أن يبقى نوع واحد ظاهر على الأقل".into())); }

    let before = get_document_kinds(conn)?;
    let tx = conn.unchecked_transaction()?;
    for kind in &cleaned {
        let Some(old) = kind.previous_name.as_deref() else { continue };
        for table in ["general_docs", "outgoing_docs"] {
            tx.execute(&format!("UPDATE {table} SET doc_type=?1 WHERE doc_type=?2"), params![kind.name, old])?;
            // Documents from before kinds were stored only had the internal-memo tick.
            if old == INTERNAL_MEMO_KIND {
                tx.execute(&format!("UPDATE {table} SET doc_type=?1 WHERE doc_type IS NULL AND is_internal_memo=1"), params![kind.name])?;
            }
        }
    }
    let kept: Vec<&str> = cleaned.iter().flat_map(|kind| [Some(kind.name.as_str()), kind.previous_name.as_deref()]).flatten().collect();
    for removed in before.iter().filter(|kind| !kept.contains(&kind.name.as_str())) {
        let used: i64 = tx.query_row(
            "SELECT (SELECT COUNT(*) FROM general_docs WHERE doc_type=?1) + (SELECT COUNT(*) FROM outgoing_docs WHERE doc_type=?1)",
            params![removed.name], |r| r.get(0))?;
        if used > 0 {
            return Err(AppError::Validation(format!("النوع «{}» مستخدم في {used} وثيقة، فلا يمكن حذفه. يمكنك إخفاؤه بدلًا من ذلك.", removed.name)));
        }
    }
    let stored: Vec<DocKind> = cleaned.iter().map(|kind| DocKind { previous_name: None, ..kind.clone() }).collect();
    let json = serde_json::to_string(&stored).map_err(|e| AppError::Other(e.to_string()))?;
    tx.execute("INSERT INTO app_settings(key,value) VALUES('document_kinds',?1)
        ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![json])?;
    log_activity(&tx, user, "UPDATE_DOCUMENT_KINDS", Some("settings"), None, Some("document_kinds"), None);
    tx.commit()?;
    Ok(stored)
}

pub fn get_document_types(conn: &Connection) -> AppResult<Vec<String>> {
    let val: String = conn.query_row(
        "SELECT value FROM app_settings WHERE key='document_types'", [], |r| r.get(0)
    ).unwrap_or_default();
    let parsed: Vec<String> = serde_json::from_str(&val).unwrap_or_default();
    let normalized = normalize_document_types(&parsed);
    if normalized.is_empty() { Ok(default_document_types()) } else { Ok(normalized) }
}

pub fn set_document_types(conn: &Connection, user: &str, types: &[String]) -> AppResult<Vec<String>> {
    if assert_permission(conn, user, "documents.manage").is_err() {
        assert_permission(conn, user, "settings.manage")?;
    }
    let normalized = normalize_document_types(types);
    if normalized.is_empty() {
        return Err(AppError::Validation("document types required".into()));
    }
    if normalized.len() > 50 {
        return Err(AppError::Validation("maximum 50 document types".into()));
    }
    let json = serde_json::to_string(&normalized).map_err(|e| AppError::Other(e.to_string()))?;
    conn.execute("INSERT INTO app_settings(key,value) VALUES('document_types',?1)
        ON CONFLICT(key) DO UPDATE SET value=excluded.value", params![json])?;
    log_activity(conn, user, "UPDATE_DOCUMENT_TYPES", Some("settings"), None, Some("document_types"), None);
    Ok(normalized)
}

#[cfg(test)]
mod phase3_security_tests {
    use super::*;

    // Opt-in timing check: `cargo test -p autohr --lib list_employees_timing -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn list_employees_timing() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate_for_tests(&conn);
        for count in [75_i64, 1000] {
            conn.execute("DELETE FROM employees", []).unwrap();
            for id in 1..=count {
                conn.execute("INSERT INTO employees(id,full_name,employee_number,photo_path) VALUES(?1,?2,?3,?4)",
                    params![id, format!("موظف {id}"), format!("E-{id}"), format!("Files/Employees/{id}/p.jpg")]).unwrap();
                for order in 0..2 { conn.execute("INSERT INTO employee_spouses(employee_id,name,sort_order) VALUES(?1,'x',?2)", params![id, order]).unwrap(); }
                for order in 0..3 { conn.execute("INSERT INTO employee_attachments(employee_id,kind,file_path,sort_order) VALUES(?1,'general',?2,?3)", params![id, format!("Files/Employees/{id}/a{order}.pdf"), order]).unwrap(); }
            }
            list_employees(&conn).unwrap();
            let started = std::time::Instant::now();
            let employees = list_employees(&conn).unwrap();
            println!("list_employees: {} employees in {:?}", employees.len(), started.elapsed());
        }
    }

    /// A daily backup whose check fails leaves today's last good file exactly as it was, and is
    /// still due: the next attempt (for example «إعادة المحاولة» on sign-out) makes it.
    #[test]
    fn failed_daily_backup_keeps_the_last_good_one_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                TEST_APP_DATA_ROOT.with(|root| *root.borrow_mut() = None);
                crate::backup_store::FAIL_SNAPSHOT_VERIFY.with(|fail| fail.set(false));
            }
        }
        TEST_APP_DATA_ROOT.with(|root| *root.borrow_mut() = Some(dir.path().to_path_buf()));
        let _reset = Reset;
        let conn = Connection::open(dir.path().join("database.db")).unwrap();
        conn.execute_batch(include_str!("../../database/schema.sql")).unwrap();
        conn.execute("INSERT INTO users(username,password,role) VALUES('testadmin','unused','system_admin')", []).unwrap();
        crate::integrity::test_use_new_key(true);
        assert_eq!(crate::integrity::attach(&conn, false), crate::integrity::State::Verified);
        set_setting(&conn, "auto_backup_daily_enabled", "1").unwrap();
        set_setting(&conn, "auto_backup_password", "strong-password").unwrap();
        conn.execute("INSERT INTO employees(id,full_name) VALUES(1,'Good copy')", []).unwrap();
        log_activity(&conn, "testadmin", "CREATE_EMPLOYEE", Some("employee"), Some(1), None, None);
        assert_eq!(run_due_automatic_backups_with_progress(&conn, false, |_| {}).unwrap(), vec!["يومي"]);
        let path = get_setting(&conn, "auto_backup_last_daily_path").unwrap().unwrap();
        let good = std::fs::read(&path).unwrap();
        let marker = get_setting(&conn, "auto_backup_last_change_id").unwrap();

        conn.execute("UPDATE employees SET full_name='Not backed up' WHERE id=1", []).unwrap();
        log_activity(&conn, "testadmin", "UPDATE_EMPLOYEE", Some("employee"), Some(1), None, None);
        crate::backup_store::FAIL_SNAPSHOT_VERIFY.with(|fail| fail.set(true));
        assert!(run_due_automatic_backups_with_progress(&conn, false, |_| {}).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), good, "the last good backup is unchanged");
        assert_eq!(get_setting(&conn, "auto_backup_last_change_id").unwrap(), marker, "still due");
        let leftovers: Vec<String> = std::fs::read_dir(Path::new(&path).parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(leftovers.iter().all(|name| name.starts_with("cnsarch_daily_")), "no half-written file is left next to it: {leftovers:?}");

        crate::backup_store::FAIL_SNAPSHOT_VERIFY.with(|fail| fail.set(false));
        verify_written_backup(Path::new(&path), "strong-password").unwrap();
        assert_eq!(run_due_automatic_backups_with_progress(&conn, false, |_| {}).unwrap(), vec!["يومي"]);
        assert_ne!(std::fs::read(&path).unwrap(), good);
    }

    #[test]
    fn daily_backup_after_employee_change_is_verified_and_not_repeated() {
        let dir = tempfile::tempdir().unwrap();
        struct ResetRoot;
        impl Drop for ResetRoot {
            fn drop(&mut self) { TEST_APP_DATA_ROOT.with(|root| *root.borrow_mut() = None); }
        }
        TEST_APP_DATA_ROOT.with(|root| *root.borrow_mut() = Some(dir.path().to_path_buf()));
        let _reset = ResetRoot;
        let conn = Connection::open(dir.path().join("database.db")).unwrap();
        conn.execute_batch(include_str!("../../database/schema.sql")).unwrap();
        conn.execute("INSERT INTO users(username,password,role) VALUES('testadmin','unused','system_admin')", []).unwrap();
        // As in the program: the seal triggers are active, and the backup bookkeeping updates
        // existing settings rows through them (1.0.5 failed here with a UNIQUE error).
        crate::integrity::test_use_new_key(true);
        assert_eq!(crate::integrity::attach(&conn, false), crate::integrity::State::Verified);
        set_setting(&conn, "auto_backup_daily_enabled", "1").unwrap();
        set_setting(&conn, "auto_backup_password", "strong-password").unwrap();
        // No data changes means no backup.
        assert!(run_due_automatic_backups_with_progress(&conn, false, |_| {}).unwrap().is_empty());
        conn.execute("INSERT INTO employees(id,full_name) VALUES(1,'Before change')", []).unwrap();
        log_activity(&conn, "testadmin", "CREATE_EMPLOYEE", Some("employee"), Some(1), None, None);
        assert_eq!(run_due_automatic_backups_with_progress(&conn, false, |_| {}).unwrap(), vec!["يومي"]);
        // A plain-text password from an older release is re-saved protected once read.
        assert_ne!(get_setting(&conn, "auto_backup_password").unwrap().unwrap(), "strong-password");
        assert_eq!(auto_backup_password(&conn).unwrap(), "strong-password");
        let first_path = get_setting(&conn, "auto_backup_last_daily_path").unwrap().unwrap();
        verify_written_backup(Path::new(&first_path), "strong-password").unwrap();
        // Login/logout, reading documents, card text, health reports and settings that are not
        // data must not cause another backup.
        for action in NON_DATA_ACTIONS {
            log_activity(&conn, "testadmin", action, Some("employee"), Some(1), None, None);
        }
        log_activity(&conn, "testadmin", "CHANGE_SETTING", Some("settings"), None, Some("automatic_backups"), None);
        assert!(run_due_automatic_backups_with_progress(&conn, false, |_| {}).unwrap().is_empty());
        conn.execute("UPDATE employees SET full_name='After change' WHERE id=1", []).unwrap();
        log_activity(&conn, "testadmin", "UPDATE_EMPLOYEE", Some("employee"), Some(1), None, None);
        // While someone works, the next backup waits for the interval (an hour by default)…
        assert!(run_due_automatic_backups_with_progress(&conn, true, |_| {}).unwrap().is_empty());
        // …and on sign-out it is taken at once, replacing today's file instead of adding one.
        assert_eq!(run_due_automatic_backups_with_progress(&conn, false, |_| {}).unwrap(), vec!["يومي"]);
        let second_path = get_setting(&conn, "auto_backup_last_daily_path").unwrap().unwrap();
        assert_eq!(first_path, second_path);
        assert_eq!(crate::backup_store::automatic_backups(&crate::paths::backup_root()).len(), 1);
        let staging = tempfile::tempdir().unwrap();
        stage_backup(Path::new(&second_path), "strong-password", staging.path()).unwrap();
        let restored = Connection::open(staging.path().join("database.db")).unwrap();
        let name: String = restored.query_row("SELECT full_name FROM employees WHERE id=1", [], |r| r.get(0)).unwrap();
        assert_eq!(name, "After change");
        assert!(run_due_automatic_backups_with_progress(&conn, false, |_| {}).unwrap().is_empty());
        // An interval of zero means sign-out only.
        conn.execute("UPDATE employees SET full_name='Interval off' WHERE id=1", []).unwrap();
        log_activity(&conn, "testadmin", "UPDATE_EMPLOYEE", Some("employee"), Some(1), None, None);
        set_setting(&conn, "backup_interval_minutes", "0").unwrap();
        set_setting(&conn, "auto_backup_last_time", "2000-01-01 00:00").unwrap();
        assert!(run_due_automatic_backups_with_progress(&conn, true, |_| {}).unwrap().is_empty());
        set_setting(&conn, "backup_interval_minutes", "30").unwrap();
        assert_eq!(run_due_automatic_backups_with_progress(&conn, true, |_| {}).unwrap(), vec!["يومي"]);
        conn.execute("UPDATE employees SET full_name='Disabled backup' WHERE id=1", []).unwrap();
        log_activity(&conn, "testadmin", "UPDATE_EMPLOYEE", Some("employee"), Some(1), None, None);
        set_setting(&conn, "auto_backup_daily_enabled", "0").unwrap();
        assert!(run_due_automatic_backups_with_progress(&conn, false, |_| {}).unwrap().is_empty());
        set_setting(&conn, "auto_backup_enabled", "1").unwrap();
        set_setting(&conn, "auto_backup_password", "").unwrap();
        assert!(run_due_automatic_backups_with_progress(&conn, false, |_| {}).unwrap().is_empty());
    }

    fn backup_test_archive(hash_override: Option<&str>) -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("database.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(include_str!("../../database/schema.sql")).unwrap();
        conn.execute(
            "INSERT INTO employees(full_name,attachment_paths) VALUES('Backup Test','[\"Files/Employees/1/Attachments/test.pdf\"]')",
            [],
        ).unwrap();
        drop(conn);
        let database = std::fs::read(&db_path).unwrap();
        let attachment = b"%PDF-1.7\nbackup test".to_vec();
        let hash_bytes = |bytes: &[u8]| hex::encode(Sha256::digest(bytes));
        let manifest = BackupManifest {
            format_version: BACKUP_FORMAT_VERSION,
            created_at: chrono::Utc::now().to_rfc3339(),
            files: vec![
                BackupManifestFile {
                    path: "database.db".into(),
                    size: database.len() as u64,
                    sha256: hash_bytes(&database),
                },
                BackupManifestFile {
                    path: "Data/Files/Employees/1/Attachments/test.pdf".into(),
                    size: attachment.len() as u64,
                    sha256: hash_override.map(str::to_string).unwrap_or_else(|| hash_bytes(&attachment)),
                },
            ],
        };
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for (name, bytes) in [
            ("database.db", database),
            ("Data/Files/Employees/1/Attachments/test.pdf", attachment),
            ("manifest.json", serde_json::to_vec(&manifest).unwrap()),
        ] {
            writer.start_file(name, options).unwrap();
            writer.write_all(&bytes).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn written_backup_verification_roundtrip_and_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.autohrbak");
        let encrypted = encrypt_backup(&backup_test_archive(None), "strong-password", BACKUP_MAGIC_V2).unwrap();
        std::fs::write(&path, &encrypted).unwrap();
        verify_written_backup(&path, "strong-password").unwrap();
        assert!(verify_written_backup(&path, "wrong-password").is_err());
        let mut damaged = encrypted;
        *damaged.last_mut().unwrap() ^= 1;
        std::fs::write(&path, damaged).unwrap();
        assert!(verify_written_backup(&path, "strong-password").is_err());
        let invalid = encrypt_backup(&backup_test_archive(Some("invalid-hash")), "strong-password", BACKUP_MAGIC_V2).unwrap();
        std::fs::write(&path, invalid).unwrap();
        assert!(verify_written_backup(&path, "strong-password").is_err());
    }

    #[test]
    fn trial_restore_rejects_invalid_database_and_leaves_source_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("staging");
        extract_and_validate_backup(&backup_test_archive(None), &staging).unwrap();
        let source = staging.join("database.db");
        let before = sha256_file(&source).unwrap();
        trial_restore_database(&source).unwrap();
        assert_eq!(before, sha256_file(&source).unwrap());
        std::fs::write(&source, b"damaged SQLite database").unwrap();
        assert!(trial_restore_database(&source).is_err());
    }

    #[test]
    fn encrypted_backups_are_authenticated() {
        let encrypted = encrypt_backup(b"SQLite data", "strong-password", BACKUP_MAGIC_V2).unwrap();
        assert_ne!(&encrypted[..], b"SQLite data");
        assert_eq!(decrypt_backup(&encrypted, "strong-password").unwrap().1, b"SQLite data");
        assert!(decrypt_backup(&encrypted, "wrong-password").is_err());
        let mut damaged = encrypted;
        *damaged.last_mut().unwrap() ^= 1;
        assert!(decrypt_backup(&damaged, "strong-password").is_err());
    }

    #[test]
    fn full_backup_manifest_validates_database_and_attachments() {
        let archive = backup_test_archive(None);
        let staging = tempfile::tempdir().unwrap();
        let manifest = extract_and_validate_backup(&archive, staging.path()).unwrap();
        assert_eq!(manifest.format_version, BACKUP_FORMAT_VERSION);
        assert!(staging.path().join("database.db").is_file());
        assert!(staging.path().join("Data/Files/Employees/1/Attachments/test.pdf").is_file());
    }

    #[test]
    fn full_backup_manifest_rejects_tampered_attachment() {
        let archive = backup_test_archive(Some("invalid-hash"));
        let staging = tempfile::tempdir().unwrap();
        assert!(extract_and_validate_backup(&archive, staging.path()).is_err());
    }

    #[test]
    fn backup_validation_checks_normalized_employee_attachments() {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("database.db");
        let conn = Connection::open(&database).unwrap();
        conn.execute_batch(include_str!("../../database/schema.sql")).unwrap();
        conn.execute("INSERT INTO employees(id,full_name) VALUES(1,'Synthetic')", []).unwrap();
        for (table, column) in [
            ("employee_spouses", "national_card_front_path"),
            ("employee_spouses", "national_card_back_path"),
            ("employee_family_members", "national_card_front_path"),
            ("employee_family_members", "national_card_back_path"),
            ("employee_attachments", "file_path"),
        ] {
            let relative = format!("Files/Employees/1/{table}-{column}.jpg");
            if table == "employee_attachments" {
                conn.execute("INSERT INTO employee_attachments(employee_id,kind,file_path) VALUES(1,'general',?1)", [&relative]).unwrap();
            } else {
                conn.execute(&format!("INSERT INTO {table}(employee_id,name,{column}) VALUES(1,'Synthetic',?1)"), [&relative]).unwrap();
            }
            assert!(validate_backup_references(&database, dir.path()).is_err());
            let path = dir.path().join("Data").join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"synthetic attachment").unwrap();
            validate_backup_references(&database, dir.path()).unwrap();
        }
    }

    #[test]
    fn role_boundaries_match_phase_three() {
        let viewer = role_permissions("viewer");
        assert_eq!(viewer, &["dashboard.view", "employees.view", "documents.view"], "view only");
        let officer = role_permissions("archive_officer");
        assert!(officer.contains(&"documents.upload") && !officer.contains(&"documents.delete"));
        assert!(role_permissions("archive_admin").is_empty(), "removed in v8");
        assert!(role_permissions("system_admin").contains(&"users.assign_system_admin"));
        assert!(role_permissions("system_admin").contains(&"backups.restore"));
    }

    #[test]
    fn audit_records_are_generated_and_immutable() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("
            CREATE TABLE users(id INTEGER PRIMARY KEY, username TEXT, role TEXT);
            CREATE TABLE activity_log(
                id INTEGER PRIMARY KEY, user_id INTEGER, username TEXT, role TEXT, action TEXT,
                target_type TEXT, target_id INTEGER, target_name TEXT, result TEXT, details TEXT,
                created_at TEXT DEFAULT (datetime('now')));
            CREATE TRIGGER activity_log_no_update BEFORE UPDATE ON activity_log
            BEGIN SELECT RAISE(ABORT, 'audit log is immutable'); END;
            CREATE TRIGGER activity_log_no_delete BEFORE DELETE ON activity_log
            BEGIN SELECT RAISE(ABORT, 'audit log is immutable'); END;
            INSERT INTO users VALUES(1,'admin','system_admin');
        ").unwrap();
        log_activity(&conn, "admin", "UPLOAD_DOCUMENT", Some("employee"), Some(7), Some("doc.pdf"), None);
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM activity_log", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        assert!(conn.execute("DELETE FROM activity_log", []).is_err());
        assert!(conn.execute("UPDATE activity_log SET action='changed'", []).is_err());
    }

    #[test]
    fn archive_attachments_move_one_position_at_a_time() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("
            CREATE TABLE general_doc_attachments(
                id INTEGER PRIMARY KEY,
                general_doc_id INTEGER NOT NULL,
                file_path TEXT NOT NULL,
                sort_order INTEGER NOT NULL
            );
            INSERT INTO general_doc_attachments VALUES(1,7,'first.pdf',1);
            INSERT INTO general_doc_attachments VALUES(2,7,'second.pdf',2);
            INSERT INTO general_doc_attachments VALUES(3,7,'third.pdf',3);
        ").unwrap();
        move_general_doc_attachment(&conn, 7, "third.pdf", "up").unwrap();
        let ordered = || {
            let mut stmt = conn.prepare(
                "SELECT file_path FROM general_doc_attachments WHERE general_doc_id=7 ORDER BY sort_order,id"
            ).unwrap();
            stmt.query_map([], |row| row.get::<_, String>(0)).unwrap()
                .collect::<rusqlite::Result<Vec<_>>>().unwrap()
        };
        assert_eq!(ordered(), vec!["first.pdf", "third.pdf", "second.pdf"]);
        move_general_doc_attachment(&conn, 7, "third.pdf", "down").unwrap();
        assert_eq!(ordered(), vec!["first.pdf", "second.pdf", "third.pdf"]);
    }
}

#[cfg(test)]
#[test]
fn updating_a_general_doc_preserves_stored_hr_effect() {
    let conn = Connection::open_in_memory().unwrap();
    crate::db::initialize_test(&conn).unwrap();
    conn.execute(
        "INSERT INTO users(username,password,role) VALUES('docadmin',?1,'system_admin')",
        params![hash_password("admin-password").unwrap()],
    ).unwrap();
    conn.execute(
        "INSERT INTO general_docs(title,hr_effect_type,hr_affects_promotion,hr_affects_allowance,hr_effect_months,hr_effect_days)
         VALUES('Legacy','appreciation',1,0,3,10)",
        [],
    ).unwrap();
    let id = conn.last_insert_rowid();
    let data = GeneralDocData {
        title: "Edited".into(), doc_type: None, doc_number: None, issue_date: Some("2026-11-25".into()), issuer: Some("أمر إداري".into()),
        doc_count: Some("230/547".into()), margin: None, is_internal_memo: false,
        hr_effect_type: None, hr_affects_promotion: false, hr_affects_allowance: false,
        hr_effect_months: 0, hr_effect_days: 0, notes: None, employee_ids: vec![],
    };
    update_general_doc(&conn, id, &data, "docadmin").unwrap();
    let stored: (String, String, i64, i64, i64, i64) = conn.query_row(
        "SELECT title,hr_effect_type,hr_affects_promotion,hr_affects_allowance,hr_effect_months,hr_effect_days FROM general_docs WHERE id=?1",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
    ).unwrap();
    assert_eq!(stored, ("Edited".into(), "appreciation".into(), 1, 0, 3, 10));
}

#[cfg(test)]
#[test]
fn development_data_path_is_isolated() {
    let base=dirs::data_dir().unwrap_or_else(||std::path::PathBuf::from("."));
    assert_eq!(app_data_path(),base.join("CNSArch-Development"));
    assert_ne!(app_data_path(),base.join("CNSArch"));
    assert_eq!(crate::db::db_path(),app_data_path().join("database.db"));
}

#[cfg(test)]
mod address_place_tests {
    use super::*;

    #[test]
    fn places_are_added_once_under_their_parent_and_validated() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::migrate_for_tests(&conn);
        let place = |g: &str, d: &str, s: &str| AddressPlace { governorate: g.into(), district: d.into(), subdistrict: s.into() };
        add_address_place(&conn, &place("محافظة تجريبية", " قضاء  تجريبي ", ""), "tester").unwrap();
        add_address_place(&conn, &place("محافظة تجريبية", "قضاء تجريبي", "ناحية تجريبية"), "tester").unwrap();
        add_address_place(&conn, &place("محافظة تجريبية", "قضاء تجريبي", "ناحية تجريبية"), "tester").unwrap();
        assert_eq!(list_address_places(&conn).unwrap(), vec![place("محافظة تجريبية", "قضاء تجريبي", ""), place("محافظة تجريبية", "قضاء تجريبي", "ناحية تجريبية")]);
        assert!(add_address_place(&conn, &place("محافظة تجريبية", "", "ناحية"), "tester").is_err());
    }
}

#[cfg(test)]
#[test]
fn saving_a_document_requires_issuer_subject_number_and_date() {
    let conn = Connection::open_in_memory().unwrap();
    crate::db::initialize_test(&conn).unwrap();
    conn.execute(
        "INSERT INTO users(username,password,role) VALUES('docadmin',?1,'system_admin')",
        params![hash_password("admin-password").unwrap()],
    ).unwrap();
    let empty = GeneralDocData {
        title: "  ".into(), doc_type: None, doc_number: None, issue_date: Some("2026-11-25".into()), issuer: Some(" ".into()),
        doc_count: None, margin: None, is_internal_memo: false,
        hr_effect_type: None, hr_affects_promotion: false, hr_affects_allowance: false,
        hr_effect_months: 0, hr_effect_days: 0, notes: None, employee_ids: vec![],
    };
    match create_general_doc(&conn, &empty, "docadmin") {
        Err(AppError::Validation(message)) => {
            assert!(message.contains("الجهة المصدرة للوثيقة") && message.contains("الموضوع") && message.contains("العدد"));
            assert!(!message.contains("تاريخ الإصدار") && !message.contains("إلى"));
        }
        other => panic!("expected a validation error, got {other:?}"),
    }
    // «الصادر»: the sender is this unit; the receiver («إلى») is the field that must be filled.
    match create_outgoing_doc(&conn, &empty, "docadmin") {
        Err(AppError::Validation(message)) => {
            assert!(message.contains("إلى") && message.contains("الموضوع") && message.contains("العدد"));
            assert!(!message.contains("الجهة المصدرة للوثيقة") && !message.contains("تاريخ الإصدار"));
        }
        other => panic!("expected a validation error, got {other:?}"),
    }
    let count: i64 = conn.query_row("SELECT (SELECT COUNT(*) FROM general_docs)+(SELECT COUNT(*) FROM outgoing_docs)", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 0);
    let filled = GeneralDocData {
        title: "مركز الوزارة".into(), issuer: Some("أمر إداري".into()), doc_count: Some("230/547".into()), ..empty
    };
    assert!(create_general_doc(&conn, &filled, "docadmin").is_ok());
    let outgoing = GeneralDocData {
        title: "".into(), doc_type: None, doc_number: Some("وزارة النقل".into()), issue_date: Some("2026-11-25".into()),
        issuer: Some("أمر إداري".into()), doc_count: Some("ص/12".into()), margin: None, is_internal_memo: false,
        hr_effect_type: None, hr_affects_promotion: false, hr_affects_allowance: false,
        hr_effect_months: 0, hr_effect_days: 0, notes: None, employee_ids: vec![],
    };
    assert!(create_outgoing_doc(&conn, &outgoing, "docadmin").is_ok());
}

#[cfg(test)]
mod employee_number_tests {
    use super::*;

    fn conn_with_admin() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::initialize_test(&conn).unwrap();
        conn.execute("INSERT INTO users(username,password,role) VALUES('numadmin','unused','system_admin')", []).unwrap();
        conn
    }

    fn data(name: &str, number: Option<&str>) -> EmployeeData {
        serde_json::from_value(serde_json::json!({ "full_name": name, "employee_number": number })).unwrap()
    }

    #[test]
    fn typed_number_is_trimmed_and_blank_is_stored_as_none() {
        let conn = conn_with_admin();
        let first = create_employee(&conn, &data("موظف أول", Some("  1024 ")), "numadmin").unwrap();
        assert_eq!(first.employee_number.as_deref(), Some("1024"));
        // Two employees without a number do not clash on the unique column.
        let a = create_employee(&conn, &data("موظف ثان", Some("  ")), "numadmin").unwrap();
        let b = create_employee(&conn, &data("موظف ثالث", None), "numadmin").unwrap();
        assert_eq!(a.employee_number, None);
        assert_eq!(b.employee_number, None);
    }

    #[test]
    fn a_number_already_used_is_refused_with_the_holder_name() {
        let conn = conn_with_admin();
        let first = create_employee(&conn, &data("موظف أول", Some("1024")), "numadmin").unwrap();
        let error = create_employee(&conn, &data("موظف ثان", Some("1024")), "numadmin").unwrap_err().to_string();
        assert!(error.contains("1024") && error.contains("موظف أول"), "{error}");
        let second = create_employee(&conn, &data("موظف ثان", Some("2048")), "numadmin").unwrap();
        assert!(update_employee(&conn, second.id, &data("موظف ثان", Some("1024")), "numadmin").is_err());
        // Saving an employee with their own number is fine.
        update_employee(&conn, first.id, &data("موظف أول", Some("1024")), "numadmin").unwrap();
    }
}

#[cfg(test)]
mod audit_log_tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::initialize_test(&conn).unwrap();
        conn.execute("INSERT INTO users(username,password,role) VALUES('logadmin','unused','system_admin')", []).unwrap();
        conn
    }

    fn employee(name: &str, number: &str) -> EmployeeData {
        serde_json::from_value(serde_json::json!({ "full_name": name, "employee_number": number })).unwrap()
    }

    fn doc(from: &str, number: &str) -> GeneralDocData {
        serde_json::from_value(serde_json::json!({ "title": from, "issuer": "تعميم", "doc_count": number,
            "issue_date": "2026-10-08", "is_internal_memo": false, "employee_ids": [] })).unwrap()
    }

    fn last(conn: &Connection) -> (String, String, Option<String>, Option<String>) {
        conn.query_row("SELECT username,action,target_name,details FROM activity_log ORDER BY id DESC LIMIT 1", [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap()
    }

    fn details(conn: &Connection) -> serde_json::Value {
        serde_json::from_str(&last(conn).3.expect("details")).unwrap()
    }

    #[test]
    fn search_reaches_the_whole_log_and_counts_it() {
        let conn = conn();
        for i in 0..1500 {
            log_activity(&conn, "logadmin", if i == 3 { "DELETE_EMPLOYEE" } else { "LOGIN" }, None, None, Some(&format!("entry {i}")), None);
        }
        let page = search_activity_log(&conn, &ActivityLogFilter { limit: 100, ..Default::default() }).unwrap();
        assert_eq!((page.total, page.rows.len()), (1500, 100));
        // The fourth entry is far beyond the last 1000 and is still found.
        let found = search_activity_log(&conn, &ActivityLogFilter { actions: vec!["DELETE_EMPLOYEE".into()], limit: 100, ..Default::default() }).unwrap();
        assert_eq!((found.total, found.rows[0].target_name.as_deref()), (1, Some("entry 3")));
        let searched = search_activity_log(&conn, &ActivityLogFilter { search: Some("entry 14".into()), limit: 100, ..Default::default() }).unwrap();
        assert_eq!(searched.total, 1 + 10 + 100); // 14, 140–149, 1400–1499
        let last_page = search_activity_log(&conn, &ActivityLogFilter { offset: 1400, limit: 100, ..Default::default() }).unwrap();
        assert_eq!(last_page.rows.last().unwrap().target_name.as_deref(), Some("entry 0"));
    }

    #[test]
    fn routine_entries_hide_only_when_they_succeeded() {
        let conn = conn();
        log_activity(&conn, "logadmin", "LOGIN", None, None, None, None);
        log_audit(&conn, Some("logadmin"), "LOGIN", Some("session"), None, None, "Failure", Some("Invalid password"));
        log_activity(&conn, "logadmin", "CREATE_BACKUP", None, None, None, None);
        let page = search_activity_log(&conn, &ActivityLogFilter { exclude_actions: vec!["LOGIN".into()], limit: 10, ..Default::default() }).unwrap();
        assert_eq!(page.total, 2);
        let failed = search_activity_log(&conn, &ActivityLogFilter { result: Some("Failure".into()), limit: 10, ..Default::default() }).unwrap();
        assert_eq!(failed.total, 1);
    }

    #[test]
    fn a_name_that_matches_no_account_is_masked() {
        let conn = conn();
        assert!(login(&conn, "MySecret123", "whatever").is_err());
        let (username, action, _, reason) = last(&conn);
        assert_eq!((username.as_str(), action.as_str(), reason.as_deref()), ("My…", "LOGIN", Some("Unknown username")));
        assert!(login(&conn, "logadmin", "wrong").is_err());
        assert_eq!(last(&conn).0, "logadmin");
        let page = search_activity_log(&conn, &ActivityLogFilter { limit: 10, ..Default::default() }).unwrap();
        assert_eq!(page.users, vec!["logadmin".to_string()]);
    }

    #[test]
    fn employee_entries_name_the_employee_and_edits_say_what_changed() {
        let conn = conn();
        let e = create_employee(&conn, &employee("علي حسن كاظم", "1024"), "logadmin").unwrap();
        log_activity(&conn, "logadmin", "UPLOAD_MINISTRY_BADGE_ATTACHMENT", Some("employee"), Some(e.id), Some("Files/Employees/1/x.jpg"), Some("back"));
        let d = details(&conn);
        assert_eq!((d["employee"].as_str(), d["employee_number"].as_str(), d["note"].as_str()), (Some("علي حسن كاظم"), Some("1024"), Some("back")));

        update_employee(&conn, e.id, &employee("علي حسن كاظم", "1042"), "logadmin").unwrap();
        let d = details(&conn);
        let changes = d["changes"].as_array().unwrap();
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!(changes[0], serde_json::json!({ "field": "employee_number", "old": "1024", "new": "1042" }));

        delete_employee(&conn, e.id, "logadmin").unwrap();
        let (_, action, name, _) = last(&conn);
        assert_eq!((action.as_str(), name.as_deref()), ("DELETE_EMPLOYEE", Some("علي حسن كاظم")));
        assert_eq!(details(&conn)["employee_number"], "1042");
    }

    #[test]
    fn grade_deletion_and_department_change_are_recorded() {
        let conn = conn();
        let e = create_employee(&conn, &employee("موظف", "7"), "logadmin").unwrap();
        let grade: GradeHistoryData = serde_json::from_value(serde_json::json!({ "grade": "الخامسة", "effective_date": "2026-01-01" })).unwrap();
        let g = add_grade_history(&conn, e.id, &grade, "logadmin").unwrap();
        delete_grade_history(&conn, g.id, "logadmin").unwrap();
        let (_, action, name, _) = last(&conn);
        assert_eq!((action.as_str(), name.as_deref()), ("DELETE_GRADE", Some("الخامسة")));

        update_company_config(&conn, "logadmin", &CompanyConfigData { company_name: "الجهة".into(), department_name: Some("قسم الاتصالات".into()), division_name: None }).unwrap();
        update_company_config(&conn, "logadmin", &CompanyConfigData { company_name: "الجهة".into(), department_name: Some("قسم الصيانة".into()), division_name: None }).unwrap();
        assert_eq!(details(&conn)["changes"], serde_json::json!([{ "field": "department_name", "old": "قسم الاتصالات", "new": "قسم الصيانة" }]));
    }

    #[test]
    fn archive_deletion_describes_the_document() {
        let conn = conn();
        let a = create_general_doc(&conn, &doc("وزارة النقل", "م/4133"), "logadmin").unwrap();
        update_general_doc(&conn, a.id, &doc("وزارة النقل", "م/4134"), "logadmin").unwrap();
        assert_eq!(details(&conn)["changes"], serde_json::json!([{ "field": "doc_count", "old": "م/4133", "new": "م/4134" }]));
        delete_general_doc(&conn, a.id, "logadmin").unwrap();
        let d = details(&conn);
        assert_eq!((d["doc"]["from"].as_str(), d["doc"]["number"].as_str(), d["doc"]["subject"].as_str(), d["doc"]["files"].as_i64()),
            (Some("وزارة النقل"), Some("م/4134"), Some("تعميم"), Some(0)));
    }

    #[test]
    fn restored_log_keeps_each_entry_once() {
        let conn = conn();
        log_activity(&conn, "logadmin", "LOGIN", None, None, Some("before backup"), None);
        log_activity(&conn, "logadmin", "CREATE_BACKUP", None, None, Some("b.autohrbak"), None);
        let backup = read_audit_rows(&conn).unwrap();
        log_activity(&conn, "logadmin", "DELETE_EMPLOYEE", None, None, Some("after backup"), None);
        let kept = read_audit_rows(&conn).unwrap();
        // The restored database holds the log as it was at backup time.
        let restored = Connection::open_in_memory().unwrap();
        crate::db::initialize_test(&restored).unwrap();
        for row in &backup {
            restored.execute("INSERT INTO activity_log(user_id,username,role,action,target_type,target_id,target_name,result,details,created_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![row.0,row.1,row.2,row.3,row.4,row.5,row.6,row.7,row.8,row.9]).unwrap();
        }
        let added = audit_rows_to_restore(&restored, kept).unwrap();
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].6.as_deref(), Some("after backup"));
    }

    #[test]
    fn archive_clerk_cannot_open_the_log() {
        assert!(!role_permissions("archive_officer").contains(&"audit.view"));
        assert!(!role_permissions("viewer").contains(&"audit.view"));
        assert!(role_permissions("system_admin").contains(&"audit.view"));
    }
}

#[cfg(test)]
mod family_vehicle_row_tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::initialize_test(&conn).unwrap();
        conn.execute("INSERT INTO users(username,password,role) VALUES('rowadmin','unused','system_admin')", []).unwrap();
        conn.execute("INSERT INTO users(username,password,role) VALUES('rowclerk','unused','archive_officer')", []).unwrap();
        conn
    }

    fn data(value: serde_json::Value) -> EmployeeData {
        let mut base = serde_json::json!({ "full_name": "موظف تجريبي", "gender": "ذكر", "marital_status": "متزوج" });
        base.as_object_mut().unwrap().extend(value.as_object().unwrap().clone());
        serde_json::from_value(base).unwrap()
    }

    fn file(conn: &Connection, path: &str) {
        conn.execute("INSERT INTO document_metadata(stored_path,original_name,mime_type,size_bytes) VALUES(?1,'card.jpg','image/jpeg',10)", [path]).unwrap();
    }

    fn has_file(conn: &Connection, path: &str) -> bool {
        conn.query_row("SELECT COUNT(*) FROM document_metadata WHERE stored_path=?1", [path], |r| r.get::<_, i64>(0)).unwrap() == 1
    }

    #[test]
    fn a_family_or_spouse_path_the_employee_never_had_is_not_stored() {
        let conn = conn();
        let other = "Files/Employees/99/Family/1/NationalCard/x.jpg";
        let saved = create_employee(&conn, &data(serde_json::json!({
            "family_members": serde_json::json!([{ "name": "ابن", "national_card_front_path": other }]).to_string(),
            "spouses": serde_json::json!([{ "name": "زوجة", "national_card_back_path": other }]).to_string(),
        })), "rowadmin").unwrap();
        let paths = employee_row_paths(&conn, saved.id).unwrap();
        assert!(paths.is_empty(), "{paths:?}");
    }

    #[test]
    fn removing_a_vehicle_deletes_its_images_and_a_moved_row_keeps_its_own() {
        let conn = conn();
        let saved = create_employee(&conn, &data(serde_json::json!({
            "vehicles": serde_json::json!([{ "plate": "111" }, { "plate": "222" }]).to_string(),
        })), "rowadmin").unwrap();
        let (first, second) = ("Files/Employees/1/Vehicles/1/Annual/a.jpg", "Files/Employees/1/Vehicles/2/Annual/b.jpg");
        file(&conn, first);
        file(&conn, second);
        conn.execute("UPDATE employee_vehicles SET annual_front_path=?1 WHERE employee_id=?2 AND sort_order=0", params![first, saved.id]).unwrap();
        conn.execute("UPDATE employee_vehicles SET annual_front_path=?1 WHERE employee_id=?2 AND sort_order=1", params![second, saved.id]).unwrap();

        // The first vehicle is removed: the second moves up with its image.
        let keep = data(serde_json::json!({ "vehicles": serde_json::json!([{ "plate": "222", "annual_front_path": second }]).to_string() }));
        // «موظف» may not delete images, so not a row that has them either.
        let refused = update_employee(&conn, saved.id, &keep, "rowclerk").unwrap_err().to_string();
        assert!(refused.contains("مسؤول"), "{refused}");
        assert!(has_file(&conn, first));
        update_employee(&conn, saved.id, &keep, "rowadmin").unwrap();
        assert!(!has_file(&conn, first));
        assert!(has_file(&conn, second));
        let moved: Option<String> = conn.query_row("SELECT annual_front_path FROM employee_vehicles WHERE employee_id=?1 AND sort_order=0", [saved.id], |r| r.get(0)).unwrap();
        assert_eq!(moved.as_deref(), Some(second));
    }

    #[test]
    fn a_clerk_may_remove_a_row_without_attachments() {
        let conn = conn();
        let saved = create_employee(&conn, &data(serde_json::json!({
            "family_members": serde_json::json!([{ "name": "علي" }, { "name": "مريم" }]).to_string(),
        })), "rowadmin").unwrap();
        update_employee(&conn, saved.id, &data(serde_json::json!({
            "family_members": serde_json::json!([{ "name": "مريم" }]).to_string(),
        })), "rowclerk").unwrap();
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM employee_family_members WHERE employee_id=?1", [saved.id], |r| r.get(0)).unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn too_many_spouses_for_the_gender_is_refused_in_arabic() {
        let conn = conn();
        let two = serde_json::json!([{ "name": "أ" }, { "name": "ب" }]).to_string();
        let error = create_employee(&conn, &data(serde_json::json!({ "gender": "أنثى", "marital_status": "مطلق", "spouses": two })), "rowadmin")
            .unwrap_err().to_string();
        assert!(error.contains("زوج واحد"), "{error}");
    }

    #[test]
    fn the_old_single_vehicle_columns_are_not_written() {
        let conn = conn();
        let saved = create_employee(&conn, &data(serde_json::json!({ "vehicle_plate": "111", "vehicle_annual_expiry_date": "2020-01-01" })), "rowadmin").unwrap();
        let old: Option<String> = conn.query_row("SELECT COALESCE(vehicle_plate,vehicle_annual_expiry_date) FROM employees WHERE id=?1", [saved.id], |r| r.get(0)).unwrap();
        assert_eq!(old, None);
    }
}

#[cfg(test)]
mod document_kind_tests {
    use super::*;

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::initialize_test(&conn).unwrap();
        conn.execute(
            "INSERT INTO users(username,password,role) VALUES('kindadmin',?1,'system_admin')",
            params![hash_password("admin-password").unwrap()],
        ).unwrap();
        conn
    }

    fn doc(kind: Option<&str>, employees: Vec<i64>) -> GeneralDocData {
        GeneralDocData {
            title: "قسم تجريبي".into(), doc_type: kind.map(Into::into), doc_number: None, issue_date: Some("2026-12-01".into()),
            issuer: Some("موضوع تجريبي".into()), doc_count: Some("1".into()), margin: None, is_internal_memo: false,
            hr_effect_type: None, hr_affects_promotion: false, hr_affects_allowance: false,
            hr_effect_months: 0, hr_effect_days: 0, notes: None, employee_ids: employees,
        }
    }

    fn kind(name: &str, previous: Option<&str>) -> DocKind {
        DocKind { name: name.into(), color: "blue".into(), hidden: false, previous_name: previous.map(Into::into) }
    }

    #[test]
    fn kinds_default_then_save_and_documents_keep_their_kind() {
        let conn = setup();
        assert_eq!(get_document_kinds(&conn).unwrap().len(), 4);
        let created = create_general_doc(&conn, &doc(Some(" أمر إداري "), vec![]), "kindadmin").unwrap();
        assert_eq!(created.doc_type.as_deref(), Some("أمر إداري"));
        let saved = set_document_kinds(&conn, "kindadmin", &[kind("كتاب رسمي", None), kind("أمر إداري", None), kind("كتاب شكر", None)]).unwrap();
        assert_eq!(saved.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), vec!["كتاب رسمي", "أمر إداري", "كتاب شكر"]);
        assert_eq!(get_document_kinds(&conn).unwrap(), saved);
    }

    #[test]
    fn renaming_a_kind_renames_it_on_documents_including_old_memos() {
        let conn = setup();
        let id = create_general_doc(&conn, &doc(Some("مذكرة داخلية"), vec![]), "kindadmin").unwrap().id;
        conn.execute("INSERT INTO outgoing_docs(title,is_internal_memo) VALUES('قديم',1)", []).unwrap();
        let old_out = conn.last_insert_rowid();
        set_document_kinds(&conn, "kindadmin", &[kind("كتاب رسمي", None), kind("مذكرة", Some("مذكرة داخلية"))]).unwrap();
        assert_eq!(get_general_doc(&conn, id).unwrap().doc_type.as_deref(), Some("مذكرة"));
        let out: Option<String> = conn.query_row("SELECT doc_type FROM outgoing_docs WHERE id=?1", params![old_out], |r| r.get(0)).unwrap();
        assert_eq!(out.as_deref(), Some("مذكرة"));
    }

    #[test]
    fn a_used_kind_cannot_be_removed_and_one_kind_must_stay_visible() {
        let conn = setup();
        create_general_doc(&conn, &doc(Some("تعميم"), vec![]), "kindadmin").unwrap();
        assert!(set_document_kinds(&conn, "kindadmin", &[kind("كتاب رسمي", None)]).is_err());
        let mut hidden = kind("كتاب رسمي", None);
        hidden.hidden = true;
        assert!(set_document_kinds(&conn, "kindadmin", &[hidden]).is_err());
        assert!(set_document_kinds(&conn, "kindadmin", &[kind("أ", None), kind("أ", None)]).is_err());
        let mut hidden_used = kind("تعميم", None);
        hidden_used.hidden = true;
        set_document_kinds(&conn, "kindadmin", &[kind("كتاب رسمي", None), hidden_used]).unwrap();
    }

    #[test]
    fn attachments_show_their_original_or_given_name() {
        let conn = setup();
        let id = create_general_doc(&conn, &doc(None, vec![]), "kindadmin").unwrap().id;
        conn.execute("INSERT INTO general_doc_attachments(general_doc_id,file_path,sort_order) VALUES(?1,'Files/GeneralDocs/1/abc.pdf',1)", params![id]).unwrap();
        conn.execute("INSERT INTO general_doc_attachments(general_doc_id,file_path,sort_order) VALUES(?1,'Files/GeneralDocs/1/def.jpg',2)", params![id]).unwrap();
        conn.execute("INSERT INTO document_metadata(stored_path,original_name,mime_type,size_bytes) VALUES('Files/GeneralDocs/1/abc.pdf','كتاب الترفيع.pdf','application/pdf',10)", []).unwrap();
        let before = get_general_doc(&conn, id).unwrap();
        assert_eq!(before.attachment_names.get("Files/GeneralDocs/1/abc.pdf").map(String::as_str), Some("كتاب الترفيع.pdf"));
        assert!(!before.attachment_names.contains_key("Files/GeneralDocs/1/def.jpg"));
        assert_eq!(rename_doc_attachment(&conn, "kindadmin", "general", id, "Files/GeneralDocs/1/def.jpg", "  صفحة   التوقيع ").unwrap(), "صفحة التوقيع");
        let after = get_general_doc(&conn, id).unwrap();
        assert_eq!(after.attachment_names.get("Files/GeneralDocs/1/def.jpg").map(String::as_str), Some("صفحة التوقيع"));
        assert!(rename_doc_attachment(&conn, "kindadmin", "general", id, "Files/GeneralDocs/1/def.jpg", "a/b").is_err());
        assert!(rename_doc_attachment(&conn, "kindadmin", "general", id, "Files/GeneralDocs/1/none.jpg", "x").is_err());
        assert!(rename_doc_attachment(&conn, "kindadmin", "other", id, "Files/GeneralDocs/1/def.jpg", "x").is_err());
    }

    #[test]
    fn a_deleted_employee_stays_named_on_linked_documents() {
        let conn = setup();
        conn.execute("INSERT INTO employees(full_name) VALUES('موظف تجريبي')", []).unwrap();
        let emp = conn.last_insert_rowid();
        let id = create_general_doc(&conn, &doc(None, vec![emp]), "kindadmin").unwrap().id;
        assert_eq!(get_general_doc(&conn, id).unwrap().employee_ids, vec![emp]);
        delete_employee(&conn, emp, "kindadmin").unwrap();
        let after = get_general_doc(&conn, id).unwrap();
        assert!(after.employee_ids.is_empty());
        assert_eq!(after.deleted_employee_names, vec!["موظف تجريبي".to_string()]);
    }
}
