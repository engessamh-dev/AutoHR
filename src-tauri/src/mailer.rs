//! «التنبيه بالبريد الإلكتروني»: emails each employee whose document is close to expiry.
//!
//! Off by default. The administrator enters the sending mail account once (SMTP server, port,
//! security, user name, password) in «الإعدادات ← تنبيهات المستمسكات». The password is kept with
//! `secure::protect_secret`, never in plain text.
//!
//! While the program is open and someone is signed in, the frontend asks for a check (on sign-in
//! and every 15 minutes). The emails follow «مواعيد تنبيه المستمسكات»: the first alert when a
//! document reaches its first reminder day, a reminder at each later reminder day, one on the
//! expiry day, and one once it has expired (within the last 30 days). Each of these is sent at most
//! once per document and expiry date: the send is recorded in `email_alert_sent`. When the program
//! was closed through several reminder days, only the latest one is sent. A renewed document (new
//! expiry date) starts again. Employees without an email address are skipped and listed back to
//! the settings screen.

use crate::services::{
    assert_permission, get_document_alert_rules, get_setting, log_activity, log_audit, set_setting,
    AppError, AppResult, DocumentAlertRule,
};
use chrono::{Local, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

const KEY_ENABLED: &str = "email_alerts_enabled";
const KEY_HOST: &str = "email_alerts_smtp_host";
const KEY_PORT: &str = "email_alerts_smtp_port";
const KEY_SECURITY: &str = "email_alerts_smtp_security";
const KEY_USERNAME: &str = "email_alerts_smtp_username";
const KEY_PASSWORD: &str = "email_alerts_smtp_password";
const KEY_FROM: &str = "email_alerts_from_address";
const KEY_FROM_NAME: &str = "email_alerts_from_name";
/// The sender name of every email, unless another one is set in Settings, and the signature.
pub const SENDER_NAME: &str = "CNSArch";
pub const SYSTEM_NAME: &str = "نظام الأرشفة الإلكتروني وإدارة معلومات الموظفين";
const KEY_LAST_RUN: &str = "email_alerts_last_run";
const KEY_LAST_ERROR: &str = "email_alerts_last_error";
/// A fingerprint of the account that last sent a test message successfully, and when / to whom.
/// The option can be turned on, and emails are sent, only while the saved account matches it.
const KEY_VERIFIED: &str = "email_alerts_verified";
const KEY_VERIFIED_NOTE: &str = "email_alerts_verified_note";

/// Documents that expired longer ago than this are not emailed when the feature is first turned
/// on, so an old database does not send a flood of mail about long-dead documents.
pub const EXPIRED_GRACE_DAYS: i64 = 30;

/// At most this many emails per check (the automatic one runs every 15 minutes; the rest go out at
/// the next checks), so turning the option on with many due documents sends them over time.
pub const MAX_PER_CHECK: usize = 50;
/// At most this many emails in any 24 hours, below the daily limit of common mail services
/// (Gmail: about 500), which block an account that goes over it.
pub const MAX_PER_DAY: i64 = 400;

/// One check at a time: two overlapping checks could otherwise both send the same email.
static RUNNING: Mutex<()> = Mutex::new(());

/// The document types with an expiry date: (rule key, employees column, Arabic name).
/// Vehicles are listed separately (one annual registration per vehicle).
const EMPLOYEE_DOCUMENTS: [(&str, &str, &str); 4] = [
    ("national", "civil_id_expiry_date", "البطاقة الوطنية"),
    ("passport", "passport_expiry_date", "جواز السفر"),
    ("airport", "airport_badge_expiry", "باج دخول مطار بغداد"),
    ("ministry", "ministry_badge_expiry", "هوية وزارة النقل"),
];
const VEHICLE_NAME: &str = "سنوية المركبة";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EmailAlertSettings {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    /// "starttls" (usually port 587), "tls" (usually 465) or "none" (internal servers only).
    pub security: String,
    pub username: String,
    pub from_address: String,
    pub from_name: String,
    pub has_password: bool,
    pub last_run: Option<String>,
    pub last_error: Option<String>,
    /// Documents already emailed (all time).
    pub sent_count: i64,
    /// The saved account sent a test message successfully (and has not changed since).
    pub verified: bool,
    /// When and to whom that test message went.
    pub verified_note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EmailAlertSettingsData {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub security: String,
    pub username: String,
    /// `None` or empty keeps the stored password.
    pub password: Option<String>,
    pub from_address: String,
    pub from_name: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct EmailRunSummary {
    /// False when the option is off or the mail account is not set up: nothing was tried.
    pub ran: bool,
    pub sent: usize,
    pub failed: usize,
    /// «الاسم — المستمسك» for each due document whose employee has no valid email address.
    pub skipped_no_email: Vec<String>,
    pub error: Option<String>,
    /// Due emails left for the next checks by the limits per check and per day.
    pub remaining: usize,
}

/// A document that has reached its email time and was not emailed for this expiry date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueEmail {
    pub key: String,
    pub employee_id: i64,
    pub employee_name: String,
    pub email: Option<String>,
    pub document_name: String,
    pub expiry_date: NaiveDate,
    pub days_left: i64,
    /// The reminder reached: `r<days>` for a reminder day, `day0` on the expiry day, `expired` after.
    pub stage: String,
    /// The first alert for this expiry date (the largest reminder day); later ones are reminders.
    pub first: bool,
    /// The national card of one of the employee's spouses or family members («أسرة»).
    pub family: bool,
}

fn ensure_table(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS email_alert_sent (
            doc_key     TEXT PRIMARY KEY,
            employee_id INTEGER NOT NULL,
            email       TEXT NOT NULL,
            sent_at     TEXT NOT NULL DEFAULT (datetime('now','localtime'))
         )",
    )?;
    Ok(())
}

fn setting(conn: &Connection, key: &str) -> AppResult<String> {
    Ok(get_setting(conn, key)?.unwrap_or_default())
}

fn security_or_default(value: &str) -> String {
    match value { "tls" | "none" | "starttls" => value.to_string(), _ => "starttls".to_string() }
}

pub fn get_settings(conn: &Connection) -> AppResult<EmailAlertSettings> {
    ensure_table(conn)?;
    let security = security_or_default(&setting(conn, KEY_SECURITY)?);
    let default_port = if security == "tls" { 465 } else { 587 };
    Ok(EmailAlertSettings {
        enabled: setting(conn, KEY_ENABLED)? == "1",
        host: setting(conn, KEY_HOST)?,
        port: setting(conn, KEY_PORT)?.parse().unwrap_or(default_port),
        security,
        username: setting(conn, KEY_USERNAME)?,
        from_address: setting(conn, KEY_FROM)?,
        from_name: setting(conn, KEY_FROM_NAME)?,
        has_password: !setting(conn, KEY_PASSWORD)?.is_empty(),
        last_run: get_setting(conn, KEY_LAST_RUN)?.filter(|v| !v.is_empty()),
        last_error: get_setting(conn, KEY_LAST_ERROR)?.filter(|v| !v.is_empty()),
        sent_count: conn.query_row("SELECT COUNT(*) FROM email_alert_sent", [], |r| r.get(0))?,
        verified: saved_account_verified(conn),
        verified_note: get_setting(conn, KEY_VERIFIED_NOTE)?.filter(|v| !v.is_empty()),
    })
}

fn fingerprint(account: &Account) -> String {
    use sha2::{Digest, Sha256};
    let joined = [
        account.host.as_str(), &account.port.to_string(), account.security.as_str(),
        account.username.as_str(), account.password.as_str(), account.from.as_str(),
    ].join("\u{0}");
    hex::encode(Sha256::digest(joined.as_bytes()))
}

fn is_verified(conn: &Connection, account: &Account) -> bool {
    get_setting(conn, KEY_VERIFIED).ok().flatten().is_some_and(|v| !v.is_empty() && v == fingerprint(account))
}

fn saved_account_verified(conn: &Connection) -> bool {
    matches!(saved_account(conn), Ok(Some(account)) if is_verified(conn, &account))
}

/// A plain check of the address shape (something@domain.tld, no spaces or angle brackets).
pub fn valid_email(value: &str) -> bool {
    let value = value.trim();
    let Some((local, domain)) = value.split_once('@') else { return false };
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && !value.chars().any(|c| c.is_whitespace() || matches!(c, '<' | '>' | ',' | ';' | '"'))
}

/// The account described by the form, with the stored password when none was typed.
fn candidate(conn: &Connection, data: &EmailAlertSettingsData) -> AppResult<Account> {
    let host = data.host.trim();
    let user = data.username.trim();
    let from = data.from_address.trim();
    if host.is_empty() { return Err(AppError::Validation("أدخل خادم البريد (SMTP)".into())); }
    if host.chars().any(|c| c.is_whitespace() || c == '/' || c == ':') {
        return Err(AppError::Validation("اكتب اسم خادم البريد فقط، مثل smtp.gmail.com".into()));
    }
    if data.port == 0 {
        return Err(AppError::Validation("رقم المنفذ غير صحيح".into()));
    }
    if !from.is_empty() && !valid_email(from) {
        return Err(AppError::Validation("عنوان المرسل غير صحيح".into()));
    }
    let sender = if from.is_empty() { user } else { from };
    if !valid_email(sender) {
        return Err(AppError::Validation("أدخل عنوان البريد الذي تُرسل منه التنبيهات".into()));
    }
    let password = match data.password.as_deref().filter(|p| !p.is_empty()) {
        Some(password) => password.to_string(),
        None => stored_password(conn)?,
    };
    if !user.is_empty() && password.is_empty() {
        return Err(AppError::Validation("أدخل كلمة مرور حساب البريد".into()));
    }
    Ok(Account {
        host: host.to_string(), port: data.port, security: security_or_default(data.security.trim()),
        username: user.to_string(), password, from: sender.to_string(), from_name: data.from_name.trim().to_string(),
    })
}

fn store_account(conn: &Connection, data: &EmailAlertSettingsData) -> AppResult<()> {
    set_setting(conn, KEY_HOST, data.host.trim())?;
    set_setting(conn, KEY_PORT, &data.port.to_string())?;
    set_setting(conn, KEY_SECURITY, &security_or_default(data.security.trim()))?;
    set_setting(conn, KEY_USERNAME, data.username.trim())?;
    set_setting(conn, KEY_FROM, data.from_address.trim())?;
    set_setting(conn, KEY_FROM_NAME, data.from_name.trim())?;
    if let Some(password) = data.password.as_deref().filter(|p| !p.is_empty()) {
        set_setting(conn, KEY_PASSWORD, &crate::secure::protect_secret(password)?)?;
    }
    Ok(())
}

pub fn save_settings(conn: &Connection, username: &str, data: &EmailAlertSettingsData) -> AppResult<EmailAlertSettings> {
    assert_permission(conn, username, "settings.manage")?;
    // An empty form may be saved while the option is off; anything entered must be valid.
    let blank = data.host.trim().is_empty() && data.username.trim().is_empty() && data.from_address.trim().is_empty();
    if data.enabled || !blank {
        let account = candidate(conn, data)?;
        // The option is turned on only for an account that has just proved it can send.
        if data.enabled && !is_verified(conn, &account) {
            return Err(AppError::Validation(
                "لا يمكن تفعيل التنبيه بالبريد قبل نجاح رسالة تجريبية بهذه الإعدادات. اضغط «إرسال بريد تجريبي» أولاً.".into(),
            ));
        }
    }
    let new_password = data.password.as_deref().is_some_and(|p| !p.is_empty());
    store_account(conn, data)?;
    let was_enabled = setting(conn, KEY_ENABLED)? == "1";
    set_setting(conn, KEY_ENABLED, if data.enabled { "1" } else { "0" })?;
    if was_enabled != data.enabled || !data.enabled {
        set_setting(conn, KEY_LAST_ERROR, "")?;
    }
    // The password never goes into the log.
    let details = serde_json::json!({ "note": format!(
        "التنبيه بالبريد: {}، الخادم: {}:{}، الحساب: {}{}",
        if data.enabled { "مفعّل" } else { "متوقف" }, data.host.trim(), data.port, data.username.trim(),
        if new_password { "، تغيّرت كلمة المرور" } else { "" },
    )});
    log_activity(conn, username, "UPDATE_EMAIL_ALERT_SETTINGS", Some("settings"), None, None, Some(&details.to_string()));
    get_settings(conn)
}

fn parse_date(value: &str) -> Option<NaiveDate> {
    let value = value.trim();
    NaiveDate::parse_from_str(value.get(..10)?, "%Y-%m-%d").ok()
}

fn reminder_days(rules: &[DocumentAlertRule], key: &str) -> Option<Vec<i64>> {
    rules.iter()
        .find(|rule| rule.key == key && rule.enabled && !rule.days.is_empty())
        .map(|rule| rule.days.iter().map(|day| i64::from(*day)).collect())
}

/// The reminder a document has reached with `days_left` days to go, as the alerts screen counts
/// it (the smallest reminder day that is still ≥ the days left), plus the expiry day and after.
/// `None` before the first reminder day or after the expired grace period.
pub fn stage_for(days: &[i64], days_left: i64) -> Option<String> {
    let first = *days.iter().max()?;
    if days_left > first || days_left < -EXPIRED_GRACE_DAYS { return None; }
    if days_left < 0 { return Some("expired".into()); }
    if days_left == 0 { return Some("day0".into()); }
    days.iter().filter(|day| **day >= days_left).min().map(|day| format!("r{day}"))
}

/// Every document of an active employee that is due for its email today and was not emailed
/// for this expiry date.
/// With `include_sent` (the manual «فحص وإرسال الآن»), documents already emailed for their current
/// reminder are listed too.
pub fn collect_due(conn: &Connection, today: NaiveDate, include_sent: bool) -> AppResult<Vec<DueEmail>> {
    ensure_table(conn)?;
    let rules = get_document_alert_rules(conn)?;
    let columns = EMPLOYEE_DOCUMENTS.iter().map(|(_, column, _)| *column).collect::<Vec<_>>().join(",");
    let mut statement = conn.prepare(&format!(
        "SELECT id,full_name,email,{columns} FROM employees WHERE is_active=1 ORDER BY full_name"
    ))?;
    let mut entries: Vec<(i64, String, Option<String>, String, String, String)> = Vec::new();
    let rows = statement.query_map([], |r| {
        let mut dates = Vec::new();
        for index in 0..EMPLOYEE_DOCUMENTS.len() {
            dates.push(r.get::<_, Option<String>>(3 + index)?);
        }
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, dates))
    })?;
    for row in rows {
        let (id, name, email, dates) = row?;
        for ((key, _, document), date) in EMPLOYEE_DOCUMENTS.iter().zip(dates) {
            if let Some(date) = date.filter(|d| !d.trim().is_empty()) {
                entries.push((id, name.clone(), email.clone(), key.to_string(), document.to_string(), format!("{key}|{date}")));
            }
        }
    }
    // Vehicles: one annual registration each, named by plate.
    let mut vehicles = conn.prepare(
        "SELECT e.id,e.full_name,e.email,v.plate,v.expiry_date,v.id FROM employee_vehicles v
         JOIN employees e ON e.id=v.employee_id WHERE e.is_active=1 AND COALESCE(v.expiry_date,'')<>''",
    )?;
    let rows = vehicles.query_map([], |r| Ok((
        r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?,
        r.get::<_, Option<String>>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)?,
    )))?;
    for row in rows {
        let (id, name, email, plate, date, vehicle_id) = row?;
        let plate = plate.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
        let document = match &plate { Some(plate) => format!("{VEHICLE_NAME} {plate}"), None => VEHICLE_NAME.to_string() };
        let reference = plate.unwrap_or_else(|| vehicle_id.to_string());
        entries.push((id, name, email, "vehicle".into(), document, format!("vehicle:{reference}|{date}")));
    }

    // Family: the national cards of the spouses and family members, sent to the employee.
    let mut family = conn.prepare(
        "SELECT e.id,e.full_name,e.email,'s',s.id,s.name,s.gender,NULL,s.expiry_date FROM employee_spouses s
           JOIN employees e ON e.id=s.employee_id WHERE e.is_active=1 AND COALESCE(s.expiry_date,'')<>''
         UNION ALL
         SELECT e.id,e.full_name,e.email,'f',f.id,f.name,f.gender,f.relation,f.expiry_date FROM employee_family_members f
           JOIN employees e ON e.id=f.employee_id WHERE e.is_active=1 AND COALESCE(f.expiry_date,'')<>''",
    )?;
    let rows = family.query_map([], |r| Ok((
        r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, String>(3)?,
        r.get::<_, i64>(4)?, r.get::<_, Option<String>>(5)?, r.get::<_, Option<String>>(6)?,
        r.get::<_, Option<String>>(7)?, r.get::<_, String>(8)?,
    )))?;
    for row in rows {
        let (id, name, email, kind, person_id, person, gender, relation, date) = row?;
        let relation = if kind == "s" {
            if gender.as_deref() == Some("ذكر") { "زوج".to_string() } else { "زوجة".to_string() }
        } else {
            relation.unwrap_or_default()
        };
        let document = family_document_name(&relation, person.as_deref().unwrap_or_default());
        entries.push((id, name, email, "family".into(), document, format!("family:{kind}{person_id}|{date}")));
    }

    let mut due = Vec::new();
    for (employee_id, employee_name, email, key, document_name, reference) in entries {
        let Some(days) = reminder_days(&rules, &key) else { continue };
        let (reference, date) = reference.split_once('|').unwrap_or_default();
        let Some(expiry_date) = parse_date(date) else { continue };
        let days_left = (expiry_date - today).num_days();
        let Some(stage) = stage_for(&days, days_left) else { continue };
        let first_stage = days.iter().max().map(|day| format!("r{day}")).unwrap_or_default();
        let document_key = format!("{employee_id}:{reference}:{expiry_date}");
        // The first email for this expiry date is the «first alert», whichever reminder it falls on.
        // Keys from «{document_key}#» up to (not including) «{document_key}$» ('$' follows '#'):
        // a range the primary-key index answers, instead of reading every row sent so far.
        let any_sent: Option<i64> = conn
            .query_row("SELECT 1 FROM email_alert_sent WHERE doc_key>=?1 AND doc_key<?2 LIMIT 1",
                params![format!("{document_key}#"), format!("{document_key}$")], |r| r.get(0))
            .optional()?;
        let first = any_sent.is_none() || stage == first_stage;
        let doc_key = format!("{document_key}#{stage}");
        let already: Option<i64> = conn
            .query_row("SELECT 1 FROM email_alert_sent WHERE doc_key=?1", params![doc_key], |r| r.get(0))
            .optional()?;
        if already.is_some() && !include_sent { continue; }
        let email = email.map(|e| e.trim().to_string()).filter(|e| valid_email(e));
        let family = key == "family";
        due.push(DueEmail { key: doc_key, employee_id, employee_name, email, document_name, expiry_date, days_left, stage, first, family });
    }
    due.sort_by(|a, b| a.days_left.cmp(&b.days_left).then(a.employee_name.cmp(&b.employee_name)));
    Ok(due)
}

/// «البطاقة الوطنية لزوجتك زينب …», as written to the employee about a family member's card.
pub fn family_document_name(relation: &str, person: &str) -> String {
    let to = match relation.trim() {
        "زوجة" => "لزوجتك",
        "زوج" => "لزوجك",
        "ابن" => "لابنك",
        "ابنة" => "لابنتك",
        "أب" => "لوالدك",
        "أم" => "لوالدتك",
        "أخ" => "لأخيك",
        "أخت" => "لأختك",
        _ => "لفرد أسرتك",
    };
    let person = person.split_whitespace().collect::<Vec<_>>().join(" ");
    if person.is_empty() { format!("البطاقة الوطنية {to}") } else { format!("البطاقة الوطنية {to} {person}") }
}

fn arabic_days(count: i64) -> String {
    match count {
        1 => "يوم واحد".into(),
        2 => "يومين".into(),
        n if (3..=10).contains(&(n % 100)) => format!("{n} أيام"),
        n => format!("{n} يوماً"),
    }
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The Arabic subject, plain text and HTML of one employee's email.
pub fn compose(due: &DueEmail, company: &str) -> (String, String, String) {
    let date = due.expiry_date.format("%Y/%m/%d").to_string();
    let kind = if due.days_left < 0 || due.first { "تنبيه" } else { "تذكير" };
    let (subject, status) = if due.family {
        // «البطاقة» is feminine and belongs to the family member, not to the employee.
        if due.days_left < 0 {
            (format!("تنبيه: انتهت صلاحية {}", due.document_name),
             format!("انتهت صلاحية {} بتاريخ {date}.", due.document_name))
        } else if due.days_left == 0 {
            (format!("{kind}: {} تنتهي اليوم", due.document_name),
             format!("تنتهي صلاحية {} اليوم {date}.", due.document_name))
        } else {
            (format!("{kind}: {} تنتهي بتاريخ {date}", due.document_name),
             format!("تنتهي صلاحية {} بتاريخ {date}، أي بعد {}.", due.document_name, arabic_days(due.days_left)))
        }
    } else if due.days_left < 0 {
        (format!("تنبيه: انتهت صلاحية {}", due.document_name),
         format!("انتهت صلاحية {} الخاص بك بتاريخ {date}.", due.document_name))
    } else if due.days_left == 0 {
        (format!("{kind}: {} ينتهي اليوم", due.document_name),
         format!("تنتهي صلاحية {} الخاص بك اليوم {date}.", due.document_name))
    } else {
        (format!("{kind}: {} ينتهي بتاريخ {date}", due.document_name),
         format!("تنتهي صلاحية {} الخاص بك بتاريخ {date}، أي بعد {}.", due.document_name, arabic_days(due.days_left)))
    };
    let greeting = format!("السيد/ة {} المحترم/ة،", due.employee_name);
    let request = if due.family {
        "يرجى المباشرة بتجديدها وتزويد مدير النظام بنسخة من البطاقة الجديدة."
    } else {
        "يرجى المباشرة بتجديده وتزويد مدير النظام بنسخة من المستمسك الجديد."
    };
    let signature = if company.trim().is_empty() { format!("{SENDER_NAME}\n{SYSTEM_NAME}") } else { format!("{SENDER_NAME}\n{SYSTEM_NAME}\n{}", company.trim()) };
    let footer = "هذه رسالة تلقائية، يرجى عدم الرد عليها.";
    let text = format!("{greeting}\n\n{status}\n{request}\n\nمع التقدير،\n{signature}\n\n{footer}\n");
    let html = format!(
        "<!DOCTYPE html><html lang=\"ar\" dir=\"rtl\"><head><meta charset=\"utf-8\"></head>\
         <body dir=\"rtl\" style=\"font-family:Tahoma,Arial,sans-serif;font-size:15px;line-height:1.9;color:#1f2937;text-align:right\">\
         <p>{}</p><p><strong>{}</strong><br>{}</p><p>مع التقدير،<br>{}</p>\
         <p style=\"color:#6b7280;font-size:12px\">{}</p></body></html>",
        escape_html(&greeting), escape_html(&status), escape_html(request), signature.lines().enumerate()
            .map(|(i, line)| if i == 0 { format!("<strong>{}</strong>", escape_html(line)) } else { escape_html(line) })
            .collect::<Vec<_>>().join("<br>"), escape_html(footer),
    );
    (subject, text, html)
}

struct Account {
    host: String,
    port: u16,
    security: String,
    username: String,
    password: String,
    from: String,
    from_name: String,
}

fn stored_password(conn: &Connection) -> AppResult<String> {
    match get_setting(conn, KEY_PASSWORD)?.filter(|v| !v.is_empty()) {
        Some(stored) => Ok(crate::secure::unprotect_secret(&stored)
            .map_err(|_| AppError::Validation("تعذر قراءة كلمة مرور البريد على هذا الجهاز. أعد إدخالها من الإعدادات.".into()))?
            .value),
        None => Ok(String::new()),
    }
}

/// The saved account, or `None` while it is incomplete.
fn saved_account(conn: &Connection) -> AppResult<Option<Account>> {
    let data = EmailAlertSettingsData {
        enabled: false,
        host: setting(conn, KEY_HOST)?,
        port: setting(conn, KEY_PORT)?.parse().unwrap_or(587),
        security: setting(conn, KEY_SECURITY)?,
        username: setting(conn, KEY_USERNAME)?,
        password: None,
        from_address: setting(conn, KEY_FROM)?,
        from_name: setting(conn, KEY_FROM_NAME)?,
    };
    match candidate(conn, &data) {
        Ok(account) => Ok(Some(account)),
        Err(AppError::Validation(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Turns a mail error into a short Arabic reason the administrator can act on.
fn friendly_error(error: &lettre::transport::smtp::Error) -> String {
    let detail = error.to_string();
    let lower = detail.to_lowercase();
    let reason = if lower.contains("535") || lower.contains("authentication") || lower.contains("credentials") || lower.contains("534") {
        "رفض خادم البريد اسم المستخدم أو كلمة المرور. في Gmail استخدم «كلمة مرور التطبيقات» وليس كلمة مرور الحساب."
    } else if error.is_timeout() || lower.contains("timed out") {
        "انتهت مهلة الاتصال بخادم البريد. تأكد من الاتصال بالإنترنت ومن رقم المنفذ."
    } else if lower.contains("dns") || lower.contains("resolve") || lower.contains("lookup") || lower.contains("no such host") {
        "تعذر العثور على خادم البريد. تأكد من الاتصال بالإنترنت ومن اسم الخادم."
    } else if lower.contains("certificate") || lower.contains("tls") || lower.contains("handshake") {
        "تعذر الاتصال الآمن بخادم البريد. جرّب نوع الأمان الآخر (STARTTLS على 587 أو SSL/TLS على 465)."
    } else if lower.contains("refused") || lower.contains("connection") {
        "تعذر الاتصال بخادم البريد. تأكد من الاتصال بالإنترنت ومن اسم الخادم ورقم المنفذ."
    } else if lower.contains("550") || lower.contains("553") || lower.contains("recipient") || lower.contains("mailbox") {
        "رفض خادم البريد عنوان المستلم."
    } else {
        "تعذر إرسال البريد."
    };
    format!("{reason} ({detail})")
}

/// The connection to the mail server for one round of emails. The first email opens it and signs
/// in; the next ones go over the same connection (signing in again for every email made mail
/// services such as Gmail treat a round of reminders as suspicious and block the account).
fn transport(account: &Account) -> Result<lettre::SmtpTransport, String> {
    use lettre::transport::smtp::authentication::Credentials;
    use lettre::transport::smtp::client::{Tls, TlsParameters};
    use lettre::transport::smtp::PoolConfig;

    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::ring::default_provider().install_default();
    }
    let tls = || TlsParameters::new(account.host.clone()).map_err(|e| friendly_error(&e));
    let builder = lettre::SmtpTransport::builder_dangerous(account.host.as_str())
        .port(account.port)
        .timeout(Some(std::time::Duration::from_secs(30)))
        .pool_config(PoolConfig::new().max_size(1))
        .tls(match account.security.as_str() {
            "tls" => Tls::Wrapper(tls()?),
            "none" => Tls::None,
            _ => Tls::Required(tls()?),
        });
    let builder = if account.username.is_empty() {
        builder
    } else {
        builder.credentials(Credentials::new(account.username.clone(), account.password.clone()))
    };
    Ok(builder.build())
}

/// Sends one email over `connection`, opening it first when this is the round's first email.
fn send_over(connection: &mut Option<lettre::SmtpTransport>, account: &Account, to: &str, to_name: &str, subject: &str, text: &str, html: &str) -> Result<(), String> {
    use lettre::Transport;
    let message = build_message(account, to, to_name, subject, text, html)?;
    if connection.is_none() { *connection = Some(transport(account)?); }
    let result = connection.as_ref().expect("opened above").send(&message).map(|_| ()).map_err(|e| friendly_error(&e));
    // After a failure the next round starts with a new connection.
    if result.is_err() { *connection = None; }
    result
}

fn send_one(account: &Account, to: &str, to_name: &str, subject: &str, text: &str, html: &str) -> Result<(), String> {
    send_over(&mut None, account, to, to_name, subject, text, html)
}

fn build_message(account: &Account, to: &str, to_name: &str, subject: &str, text: &str, html: &str) -> Result<lettre::Message, String> {
    use lettre::message::{header::ContentType, Mailbox, MultiPart, SinglePart};
    let from = Mailbox::new(
        Some(Some(account.from_name.trim()).filter(|n| !n.is_empty()).unwrap_or(SENDER_NAME).to_string()),
        account.from.parse().map_err(|_| "عنوان المرسل غير صحيح".to_string())?,
    );
    let to = Mailbox::new(
        Some(to_name.trim()).filter(|n| !n.is_empty()).map(str::to_string),
        to.parse().map_err(|_| "عنوان المستلم غير صحيح".to_string())?,
    );
    lettre::Message::builder()
        .from(from)
        .to(to)
        .subject(subject)
        .multipart(MultiPart::alternative()
            .singlepart(SinglePart::builder().header(ContentType::TEXT_PLAIN).body(text.to_string()))
            .singlepart(SinglePart::builder().header(ContentType::TEXT_HTML).body(html.to_string())))
        .map_err(|e| e.to_string())
}

fn company_name(conn: &Connection) -> String {
    crate::services::get_company_config(conn).map(|c| c.company_name).unwrap_or_default()
}

/// «إرسال بريد تجريبي»: sends one Arabic test message with the account on the form. On success
/// that account is saved and marked as tested, so the option can be turned on; on failure nothing
/// is saved and the reason is returned in Arabic.
pub fn send_test(conn: &Connection, username: &str, data: &EmailAlertSettingsData, to: &str) -> AppResult<EmailAlertSettings> {
    send_test_with(conn, username, data, to, |account, to, subject, text, html| send_one(account, to, "", subject, text, html))
}

fn send_test_with(
    conn: &Connection, username: &str, data: &EmailAlertSettingsData, to: &str,
    send: impl FnOnce(&Account, &str, &str, &str, &str) -> Result<(), String>,
) -> AppResult<EmailAlertSettings> {
    assert_permission(conn, username, "settings.manage")?;
    let to = to.trim();
    if !valid_email(to) { return Err(AppError::Validation("اكتب عنوان بريد صحيحاً لإرسال الرسالة التجريبية إليه".into())); }
    let account = candidate(conn, data)?;
    let company = company_name(conn);
    let sample = DueEmail {
        key: String::new(), employee_id: 0, employee_name: "(اسم الموظف)".into(), email: Some(to.into()),
        document_name: "جواز السفر".into(), expiry_date: Local::now().date_naive() + chrono::Duration::days(30), days_left: 30,
        stage: "r30".into(), first: true, family: false,
    };
    let (_, text, html) = compose(&sample, &company);
    let subject = "رسالة تجريبية من نظام الأرشفة — هكذا يصل تنبيه المستمسكات";
    match send(&account, to, subject, &text, &html) {
        Ok(()) => {
            store_account(conn, data)?;
            set_setting(conn, KEY_VERIFIED, &fingerprint(&account))?;
            set_setting(conn, KEY_VERIFIED_NOTE, &format!("{} إلى {to}", Local::now().format("%Y-%m-%d %H:%M")))?;
            set_setting(conn, KEY_LAST_ERROR, "")?;
            log_activity(conn, username, "SEND_TEST_EMAIL", Some("settings"), None, None,
                Some(&serde_json::json!({ "note": format!("نجح الإرسال إلى {to} من {}", account.from) }).to_string()));
            get_settings(conn)
        }
        Err(error) => {
            log_audit(conn, Some(username), "SEND_TEST_EMAIL", Some("settings"), None, None, "Failure",
                Some(&serde_json::json!({ "note": format!("إلى {to}: {error}") }).to_string()));
            Err(AppError::Validation(error))
        }
    }
}

/// The automatic check: sends each reminder once. Quietly does nothing when the option is off or
/// the account is not tested.
pub fn run(conn: &Connection, today: NaiveDate) -> AppResult<EmailRunSummary> {
    let mut connection = None;
    run_with(conn, today, None, |account, due, subject, text, html| {
        send_over(&mut connection, account, due.email.as_deref().unwrap_or_default(), &due.employee_name, subject, text, html)
    })
}

/// «فحص وإرسال الآن»: sends every document at its current reminder, each time it is pressed, even
/// when already emailed. These sends are not recorded as the reminder having gone out, so the
/// automatic reminders still follow their own schedule.
pub fn run_manual(conn: &Connection, username: &str, today: NaiveDate) -> AppResult<EmailRunSummary> {
    assert_permission(conn, username, "settings.manage")?;
    let mut connection = None;
    run_with(conn, today, Some(username), |account, due, subject, text, html| {
        send_over(&mut connection, account, due.email.as_deref().unwrap_or_default(), &due.employee_name, subject, text, html)
    })
}

fn run_with(
    conn: &Connection,
    today: NaiveDate,
    manual_by: Option<&str>,
    mut send: impl FnMut(&Account, &DueEmail, &str, &str, &str) -> Result<(), String>,
) -> AppResult<EmailRunSummary> {
    let _running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    let mut summary = EmailRunSummary::default();
    if setting(conn, KEY_ENABLED)? != "1" { return Ok(summary); }
    let Some(account) = saved_account(conn)? else { return Ok(summary); };
    // The account changed after its test message (edited outside the screen, or a restored backup):
    // nothing is sent until a new test succeeds.
    if !is_verified(conn, &account) { return Ok(summary); }
    summary.ran = true;
    let company = company_name(conn);
    // Emails sent (automatic and manual) in the last 24 hours count towards the daily limit.
    let sent_today: i64 = conn.query_row(
        "SELECT COUNT(*) FROM activity_log WHERE action='SEND_DOCUMENT_EXPIRY_EMAIL' AND result='Success' AND created_at>=datetime('now','-1 day')",
        [], |r| r.get(0))?;
    let mut allowance = MAX_PER_CHECK.min(usize::try_from(MAX_PER_DAY - sent_today).unwrap_or(0));
    let mut stopped = false;
    for due in collect_due(conn, today, manual_by.is_some())? {
        let Some(email) = due.email.clone() else {
            summary.skipped_no_email.push(format!("{} — {}", due.employee_name, due.document_name));
            continue;
        };
        if stopped { continue; }
        if allowance == 0 { summary.remaining += 1; continue; }
        allowance -= 1;
        let (subject, text, html) = compose(&due, &company);
        match send(&account, &due, &subject, &text, &html) {
            Ok(()) => {
                if manual_by.is_none() {
                    conn.execute(
                        "INSERT OR IGNORE INTO email_alert_sent(doc_key,employee_id,email) VALUES(?1,?2,?3)",
                        params![due.key, due.employee_id, email],
                    )?;
                }
                let kind = match (manual_by.is_some(), due.first) {
                    (true, _) => "إرسال يدوي",
                    (false, true) => "تنبيه أول",
                    (false, false) => "تذكير",
                };
                let details = serde_json::json!({ "note": format!(
                    "{kind} إلى {email}: {} — تاريخ النفاذ {}", due.document_name, due.expiry_date.format("%Y/%m/%d"),
                )});
                log_activity(conn, manual_by.unwrap_or("system"), "SEND_DOCUMENT_EXPIRY_EMAIL", Some("employee"), Some(due.employee_id),
                    Some(&due.employee_name), Some(&details.to_string()));
                summary.sent += 1;
            }
            Err(error) => {
                summary.failed += 1;
                summary.error.get_or_insert(error);
                // The same failure (no internet, wrong password) stops this round: the rest are
                // tried again at the next check rather than failing one by one. The employees
                // without an address are still listed.
                stopped = true;
            }
        }
    }
    set_setting(conn, KEY_LAST_RUN, &Local::now().format("%Y-%m-%d %H:%M").to_string())?;
    let previous_error = setting(conn, KEY_LAST_ERROR)?;
    let error = summary.error.clone().unwrap_or_default();
    // A failure is logged once when it starts, not at every check while it lasts.
    if !error.is_empty() && error != previous_error {
        log_audit(conn, Some("system"), "SEND_DOCUMENT_EXPIRY_EMAIL", Some("settings"), None, None, "Failure",
            Some(&serde_json::json!({ "note": error }).to_string()));
    }
    set_setting(conn, KEY_LAST_ERROR, &error)?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::initialize_test(&conn).unwrap();
        conn.execute("INSERT INTO users(username,password,role) VALUES('mailadmin','unused','system_admin')", []).unwrap();
        conn.execute("INSERT INTO users(username,password,role) VALUES('mailviewer','unused','viewer')", []).unwrap();
        conn
    }

    fn day(text: &str) -> NaiveDate { NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap() }

    fn employee(conn: &Connection, number: &str, name: &str, email: Option<&str>, passport: Option<&str>, national: Option<&str>) -> i64 {
        conn.execute(
            "INSERT INTO employees(employee_number,full_name,email,passport_expiry_date,civil_id_expiry_date) VALUES(?1,?2,?3,?4,?5)",
            params![number, name, email, passport, national],
        ).unwrap();
        conn.last_insert_rowid()
    }

    fn account_form(enabled: bool) -> EmailAlertSettingsData {
        EmailAlertSettingsData {
            enabled, host: "smtp.example.com".into(), port: 587, security: "starttls".into(),
            username: "hr@example.com".into(), password: Some("app-password".into()),
            from_address: String::new(), from_name: String::new(),
        }
    }

    fn enable(conn: &Connection) {
        send_test_with(conn, "mailadmin", &account_form(false), "essam@example.com", |_, _, _, _, _| Ok(())).unwrap();
        save_settings(conn, "mailadmin", &account_form(true)).unwrap();
    }

    #[test]
    fn off_by_default_and_sends_nothing() {
        let conn = conn();
        employee(&conn, "E1", "سيف ناظم", Some("saif@example.com"), Some("2026-12-10"), None);
        let settings = get_settings(&conn).unwrap();
        assert!(!settings.enabled);
        let summary = run_with(&conn, day("2026-11-30"), None, |_, _, _, _, _| panic!("must not send")).unwrap();
        assert!(!summary.ran);
    }

    #[test]
    fn stages_follow_the_reminder_days() {
        let days = [30, 15, 7];
        assert_eq!(stage_for(&days, 31), None);
        assert_eq!(stage_for(&days, 30).as_deref(), Some("r30"));
        assert_eq!(stage_for(&days, 16).as_deref(), Some("r30"));
        assert_eq!(stage_for(&days, 15).as_deref(), Some("r15"));
        assert_eq!(stage_for(&days, 3).as_deref(), Some("r7"));
        assert_eq!(stage_for(&days, 0).as_deref(), Some("day0"));
        assert_eq!(stage_for(&days, -1).as_deref(), Some("expired"));
        assert_eq!(stage_for(&days, -31), None);
    }

    #[test]
    fn first_alert_then_one_reminder_per_reminder_day_never_twice() {
        let conn = conn();
        enable(&conn);
        // National card: reminders at 30, 15 and 7 days, expiring 2026-12-30.
        let id = employee(&conn, "E1", "سيف ناظم", Some("saif@example.com"), None, Some("2026-12-30"));
        let subjects = std::cell::RefCell::new(Vec::<String>::new());
        let check = |today: &str| {
            run_with(&conn, day(today), None, |_, _, subject, _, _| { subjects.borrow_mut().push(subject.to_string()); Ok(()) }).unwrap().sent
        };
        assert_eq!(check("2026-11-20"), 0); // 40 days: not yet
        assert_eq!(check("2026-11-30"), 1); // 30 days: first alert
        assert_eq!(check("2026-11-30"), 0); // the next check the same day: nothing
        assert_eq!(check("2026-12-05"), 0); // still the 30-day stage
        assert_eq!(check("2026-12-15"), 1); // 15 days: reminder
        assert_eq!(check("2026-12-26"), 1); // 4 days, the 7-day reminder (program was closed on the 23rd)
        assert_eq!(check("2026-12-27"), 0);
        assert_eq!(check("2026-12-30"), 1); // expiry day
        assert_eq!(check("2027-01-02"), 1); // expired
        assert_eq!(check("2027-01-10"), 0);
        {
            let subjects = subjects.borrow();
            assert!(subjects[0].starts_with("تنبيه:") && subjects[0].contains("2026/12/30"));
            assert!(subjects[1].starts_with("تذكير:"));
            assert!(subjects[4].contains("انتهت"));
        }
        // Renewed with a new expiry date: the cycle starts again with a first alert.
        conn.execute("UPDATE employees SET civil_id_expiry_date='2027-02-05' WHERE id=?1", params![id]).unwrap();
        assert_eq!(check("2027-01-10"), 1);
        assert!(subjects.borrow().last().unwrap().starts_with("تنبيه:"));
        let logged: i64 = conn.query_row("SELECT COUNT(*) FROM activity_log WHERE action='SEND_DOCUMENT_EXPIRY_EMAIL' AND result='Success'", [], |r| r.get(0)).unwrap();
        assert_eq!(logged, 6);
    }

    #[test]
    fn turned_on_late_the_first_email_is_still_worded_as_the_first_alert() {
        let conn = conn();
        enable(&conn);
        employee(&conn, "E1", "سيف", Some("saif@example.com"), None, Some("2026-12-05"));
        let due = collect_due(&conn, day("2026-11-30"), false).unwrap();
        assert_eq!(due[0].stage, "r7");
        assert!(due[0].first);
    }

    #[test]
    fn employees_without_email_are_skipped_and_listed() {
        let conn = conn();
        enable(&conn);
        employee(&conn, "E1", "مريم علي", None, Some("2026-12-10"), None);
        employee(&conn, "E2", "حسن كريم", Some("not-an-email"), None, Some("2026-12-05"));
        let summary = run_with(&conn, day("2026-11-30"), None, |_, _, _, _, _| panic!("no address")).unwrap();
        assert_eq!(summary.sent, 0);
        assert_eq!(summary.skipped_no_email.len(), 2);
        assert!(summary.skipped_no_email.iter().any(|s| s.contains("مريم علي") && s.contains("جواز السفر")));
    }

    #[test]
    fn many_due_emails_go_out_in_rounds_within_the_daily_limit() {
        let conn = conn();
        enable(&conn);
        for n in 0..(MAX_PER_CHECK + 20) {
            employee(&conn, &format!("E{n}"), &format!("موظف {n}"), Some(&format!("e{n}@example.com")), Some("2026-12-10"), None);
        }
        let connections = std::cell::Cell::new(0);
        let round = || run_with(&conn, day("2026-11-30"), None, |_, _, _, _, _| { connections.set(connections.get() + 1); Ok(()) }).unwrap();
        let first = round();
        assert_eq!((first.sent, first.remaining), (MAX_PER_CHECK, 20));
        let second = round();
        assert_eq!((second.sent, second.remaining), (20, 0));
        assert_eq!(round().sent, 0);
        // 70 sent so far; with 300 more in the last 24 hours only 30 are left for today.
        conn.execute_batch("UPDATE email_alert_sent SET doc_key = doc_key || ':old'").unwrap();
        for _ in 0..300 {
            log_activity(&conn, "system", "SEND_DOCUMENT_EXPIRY_EMAIL", Some("employee"), Some(1), None, None);
        }
        let limited = round();
        assert_eq!((limited.sent, limited.remaining), (30, 40));
        let full = round();
        assert_eq!((full.sent, full.remaining), (0, 40));
        assert_eq!(connections.get(), 100);
    }

    #[test]
    fn a_failure_keeps_the_document_pending_and_is_logged_once() {
        let conn = conn();
        enable(&conn);
        employee(&conn, "E1", "سيف ناظم", Some("saif@example.com"), Some("2026-12-10"), None);
        for _ in 0..3 {
            let summary = run_with(&conn, day("2026-11-30"), None, |_, _, _, _, _| Err("no internet".into())).unwrap();
            assert_eq!(summary.failed, 1);
        }
        let failures: i64 = conn.query_row("SELECT COUNT(*) FROM activity_log WHERE action='SEND_DOCUMENT_EXPIRY_EMAIL' AND result='Failure'", [], |r| r.get(0)).unwrap();
        assert_eq!(failures, 1);
        assert_eq!(get_settings(&conn).unwrap().last_error.as_deref(), Some("no internet"));
        // Back online: sent, and the error is cleared.
        assert_eq!(run_with(&conn, day("2026-11-30"), None, |_, _, _, _, _| Ok(())).unwrap().sent, 1);
        assert_eq!(get_settings(&conn).unwrap().last_error, None);
    }

    #[test]
    fn disabled_rules_inactive_employees_and_long_expired_documents_are_not_emailed() {
        let conn = conn();
        enable(&conn);
        let mut rules = get_document_alert_rules(&conn).unwrap();
        rules.iter_mut().find(|r| r.key == "passport").unwrap().enabled = false;
        crate::services::set_document_alert_rules(&conn, "mailadmin", &rules).unwrap();
        employee(&conn, "E1", "سيف", Some("a@example.com"), Some("2026-12-10"), None);
        let inactive = employee(&conn, "E2", "علي", Some("b@example.com"), None, Some("2026-12-05"));
        conn.execute("UPDATE employees SET is_active=0 WHERE id=?1", params![inactive]).unwrap();
        employee(&conn, "E3", "زينب", Some("c@example.com"), None, Some("2025-01-01"));
        let recent = employee(&conn, "E4", "نور", Some("d@example.com"), None, Some("2026-11-20"));
        let due = collect_due(&conn, day("2026-11-30"), false).unwrap();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].employee_id, recent);
        assert_eq!(due[0].days_left, -10);
        let (subject, text, html) = compose(&due[0], "الشركة");
        assert!(subject.contains("انتهت"));
        assert!(text.contains("نور"));
        assert!(html.contains("dir=\"rtl\""));
        assert!(text.contains(&format!("{SENDER_NAME}\n{SYSTEM_NAME}")) && text.contains("مدير النظام") && !text.contains("الموارد البشرية"));
    }

    #[test]
    fn vehicles_are_emailed_by_plate() {
        let conn = conn();
        enable(&conn);
        let id = employee(&conn, "E1", "سيف", Some("a@example.com"), None, None);
        conn.execute("INSERT INTO employee_vehicles(employee_id,plate,expiry_date) VALUES(?1,'12345 بغداد','2026-12-15')", params![id]).unwrap();
        let due = collect_due(&conn, day("2026-11-30"), false).unwrap();
        assert_eq!(due.len(), 1);
        assert!(due[0].document_name.contains("12345"));
    }

    #[test]
    fn settings_need_the_manage_permission_and_never_keep_the_password_in_plain_view() {
        let conn = conn();
        let data = EmailAlertSettingsData {
            enabled: false, host: "smtp.gmail.com".into(), port: 587, security: "starttls".into(),
            username: "hr@gmail.com".into(), password: Some("abcd efgh".into()), from_address: String::new(), from_name: String::new(),
        };
        assert!(save_settings(&conn, "mailviewer", &data).is_err());
        let saved = save_settings(&conn, "mailadmin", &data).unwrap();
        assert!(saved.has_password && !saved.enabled);
        let log: String = conn.query_row("SELECT details FROM activity_log WHERE action='UPDATE_EMAIL_ALERT_SETTINGS'", [], |r| r.get(0)).unwrap();
        assert!(!log.contains("abcd") && log.contains("تغيّرت كلمة المرور"));
        // Turning on without a host is refused.
        let mut bad = data.clone();
        bad.enabled = true;
        bad.host = String::new();
        assert!(save_settings(&conn, "mailadmin", &bad).is_err());
        assert!(valid_email("a.b@x.iq") && !valid_email("a@b") && !valid_email("a b@x.com"));
    }

    #[test]
    fn turning_on_needs_a_successful_test_with_the_same_account() {
        let conn = conn();
        employee(&conn, "E1", "سيف", Some("saif@example.com"), Some("2026-12-10"), None);
        // No test yet: refused.
        let refused = save_settings(&conn, "mailadmin", &account_form(true)).unwrap_err();
        assert!(refused.to_string().contains("رسالة تجريبية"));
        // A failed test saves nothing and gives the reason.
        let failed = send_test_with(&conn, "mailadmin", &account_form(false), "essam@example.com", |_, _, _, _, _| Err("رفض خادم البريد كلمة المرور".into())).unwrap_err();
        assert!(failed.to_string().contains("كلمة المرور"));
        assert_eq!(get_settings(&conn).unwrap().host, "");
        assert!(save_settings(&conn, "mailadmin", &account_form(true)).is_err());
        // A successful test: saved and marked as tested, then it can be turned on (password kept).
        let tested = send_test_with(&conn, "mailadmin", &account_form(false), "essam@example.com", |_, to, subject, _, _| {
            assert_eq!(to, "essam@example.com");
            assert!(subject.contains("تجريبية"));
            Ok(())
        }).unwrap();
        assert!(tested.verified && !tested.enabled);
        let mut without_password = account_form(true);
        without_password.password = None;
        assert!(save_settings(&conn, "mailadmin", &without_password).unwrap().enabled);
        // Another password: no longer tested, refused until a new test succeeds.
        let mut changed = account_form(true);
        changed.password = Some("another".into());
        assert!(save_settings(&conn, "mailadmin", &changed).is_err());
        // Changed behind the screen's back (for example a restored backup): nothing is sent.
        set_setting(&conn, KEY_HOST, "smtp.other.com").unwrap();
        assert!(!get_settings(&conn).unwrap().verified);
        let summary = run_with(&conn, day("2026-11-30"), None, |_, _, _, _, _| panic!("not tested")).unwrap();
        assert!(!summary.ran);
    }

    /// A minimal SMTP server on localhost that accepts one message and returns what it received.
    fn fake_smtp() -> (u16, std::thread::JoinHandle<String>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut out = stream;
            let mut received = String::new();
            out.write_all(b"220 fake ESMTP\r\n").unwrap();
            let mut in_data = false;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 { break; }
                if in_data {
                    if line == ".\r\n" { in_data = false; out.write_all(b"250 queued\r\n").unwrap(); } else { received.push_str(&line); }
                    continue;
                }
                let upper = line.to_uppercase();
                if upper.starts_with("EHLO") { out.write_all(b"250-fake\r\n250 AUTH PLAIN LOGIN\r\n").unwrap(); }
                else if upper.starts_with("AUTH") { received.push_str(&line); out.write_all(b"235 ok\r\n").unwrap(); }
                else if upper.starts_with("DATA") { in_data = true; out.write_all(b"354 go\r\n").unwrap(); }
                else if upper.starts_with("QUIT") { out.write_all(b"221 bye\r\n").unwrap(); break; }
                else { out.write_all(b"250 ok\r\n").unwrap(); }
            }
            received
        });
        (port, handle)
    }

    #[test]
    fn a_real_smtp_conversation_sends_the_arabic_test_message() {
        let conn = conn();
        let (port, server) = fake_smtp();
        let mut form = account_form(false);
        form.host = "127.0.0.1".into();
        form.port = port;
        form.security = "none".into();
        let settings = send_test(&conn, "mailadmin", &form, "essam@example.com").unwrap();
        assert!(settings.verified);
        let received = server.join().unwrap();
        assert!(received.contains("AUTH"));
        assert!(received.contains("To: essam@example.com"));
        assert!(received.contains("Subject: =?utf-8?"));
        assert!(received.contains("text/html"));
    }


    #[test]
    fn the_manual_check_sends_every_time_without_holding_back_the_automatic_reminders() {
        let conn = conn();
        enable(&conn);
        employee(&conn, "E1", "سيف", Some("saif@example.com"), None, Some("2026-12-30"));
        // Not allowed without the settings permission.
        assert!(run_manual(&conn, "mailviewer", day("2026-11-30")).is_err());
        // Pressed twice: two emails, logged under the user who pressed.
        for _ in 0..2 {
            let summary = run_with(&conn, day("2026-11-30"), Some("mailadmin"), |_, _, _, _, _| Ok(())).unwrap();
            assert_eq!(summary.sent, 1);
        }
        let manual: i64 = conn.query_row("SELECT COUNT(*) FROM activity_log WHERE action='SEND_DOCUMENT_EXPIRY_EMAIL' AND username='mailadmin'", [], |r| r.get(0)).unwrap();
        assert_eq!(manual, 2);
        // The automatic first alert still goes, once.
        assert_eq!(run_with(&conn, day("2026-11-30"), None, |_, _, _, _, _| Ok(())).unwrap().sent, 1);
        assert_eq!(run_with(&conn, day("2026-11-30"), None, |_, _, _, _, _| panic!("twice")).unwrap().sent, 0);
        // And the manual check still sends after it.
        assert_eq!(run_with(&conn, day("2026-11-30"), Some("mailadmin"), |_, _, _, _, _| Ok(())).unwrap().sent, 1);
    }


    #[test]
    fn family_cards_are_emailed_to_the_employee_with_the_relation_and_name() {
        let conn = conn();
        enable(&conn);
        let id = employee(&conn, "E1", "أحمد علي", Some("ahmed@example.com"), None, None);
        conn.execute("INSERT INTO employee_spouses(employee_id,name,gender,expiry_date) VALUES(?1,'زينب محمد جاسم','أنثى','2026-12-04')", params![id]).unwrap();
        conn.execute("INSERT INTO employee_family_members(employee_id,relation,name,gender,expiry_date) VALUES(?1,'ابن','علي أحمد','ذكر','2026-12-20')", params![id]).unwrap();
        conn.execute("INSERT INTO employee_family_members(employee_id,relation,name,expiry_date) VALUES(?1,'أم','فاطمة','2028-01-01')", params![id]).unwrap();
        let due = collect_due(&conn, day("2026-11-30"), false).unwrap();
        let names: Vec<_> = due.iter().map(|d| d.document_name.as_str()).collect();
        assert_eq!(names, ["البطاقة الوطنية لزوجتك زينب محمد جاسم", "البطاقة الوطنية لابنك علي أحمد"]);
        assert!(due.iter().all(|d| d.family && d.email.as_deref() == Some("ahmed@example.com")));
        let (subject, text, _) = compose(&due[0], "");
        assert_eq!(subject, "تنبيه: البطاقة الوطنية لزوجتك زينب محمد جاسم تنتهي بتاريخ 2026/12/04");
        assert!(text.contains("تنتهي صلاحية البطاقة الوطنية لزوجتك زينب محمد جاسم بتاريخ 2026/12/04، أي بعد 4 أيام."));
        assert!(text.contains("بتجديدها وتزويد مدير النظام بنسخة من البطاقة الجديدة"));
        assert!(!text.contains("الخاص بك"));
        // Once each, like the employee's own documents.
        assert_eq!(run_with(&conn, day("2026-11-30"), None, |_, _, _, _, _| Ok(())).unwrap().sent, 2);
        assert_eq!(run_with(&conn, day("2026-11-30"), None, |_, _, _, _, _| panic!("twice")).unwrap().sent, 0);
        // Switched off in «مواعيد التنبيه»: none.
        let mut rules = get_document_alert_rules(&conn).unwrap();
        rules.iter_mut().find(|r| r.key == "family").unwrap().enabled = false;
        crate::services::set_document_alert_rules(&conn, "mailadmin", &rules).unwrap();
        assert!(collect_due(&conn, day("2026-12-16"), true).unwrap().is_empty());
    }

    #[test]
    fn family_relations_read_naturally() {
        assert_eq!(family_document_name("زوج", "حيدر"), "البطاقة الوطنية لزوجك حيدر");
        assert_eq!(family_document_name("ابنة", "مريم"), "البطاقة الوطنية لابنتك مريم");
        assert_eq!(family_document_name("أب", "كريم"), "البطاقة الوطنية لوالدك كريم");
        assert_eq!(family_document_name("أخرى", " سارة  علي "), "البطاقة الوطنية لفرد أسرتك سارة علي");
        assert_eq!(family_document_name("", ""), "البطاقة الوطنية لفرد أسرتك");
    }

}
