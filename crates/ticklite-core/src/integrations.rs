use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;

use crate::models::ExternalCalendarEventDto;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_epoch: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GmailImportedMessage {
    pub message_id: String,
    pub subject: String,
    pub from: String,
    pub snippet: String,
    pub date_rfc3339: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TwoWaySyncItemPayload {
    pub uid: String,
    pub title: String,
    pub content: Option<String>,
    pub start_at: Option<String>,
    pub due_at: Option<String>,
    pub all_day: bool,
    pub source_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TwoWayRemoteTask {
    pub external_uid: String,
    pub title: String,
    pub description: Option<String>,
    pub start_at: Option<String>,
    pub due_at: Option<String>,
    pub all_day: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TwoWaySyncResult {
    pub events: Vec<ExternalCalendarEventDto>,
    pub remote_tasks: Vec<TwoWayRemoteTask>,
    pub pushed_links: Vec<(String, String)>, // (item_uid, external_uid)
}

fn build_http_client() -> Result<Client> {
    Ok(Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent("TickLite/0.4")
        .build()?)
}

pub fn pct_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{:02X}", b));
            }
        }
    }
    out
}

pub fn pct_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn b64url_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i];
        let b1 = if i + 1 < data.len() { data[i + 1] } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if i + 1 < data.len() {
            out.push(TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char);
        }
        if i + 2 < data.len() {
            out.push(TABLE[(b2 & 0x3F) as usize] as char);
        }
        i += 3;
    }
    out
}

fn form_encode(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", pct_encode(k), pct_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn oauth_endpoints(provider: &str) -> Result<(&'static str, &'static str, &'static str)> {
    match provider {
        "google_calendar" | "google_two_way" => Ok((
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://oauth2.googleapis.com/token",
            "https://www.googleapis.com/auth/calendar",
        )),
        "gmail" => Ok((
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://oauth2.googleapis.com/token",
            "https://www.googleapis.com/auth/gmail.readonly",
        )),
        "outlook_calendar" => Ok((
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "offline_access Calendars.Read",
        )),
        _ => anyhow::bail!("unsupported OAuth provider: {provider}"),
    }
}

/// Starts a loopback HTTP listener on `127.0.0.1:0`, returns `(auth_url, token_future)`.
pub async fn start_oauth_pkce_loopback(
    provider: &str,
    client_id: &str,
    client_secret: Option<&str>,
) -> Result<(String, tokio::task::JoinHandle<Result<OAuthTokens>>)> {
    let (auth_base, token_url, scope) = oauth_endpoints(provider)?;
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .context("failed to bind OAuth loopback listener")?;
    let port = listener.local_addr()?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/");

    let mut raw_verifier = [0u8; 32];
    let u1 = Uuid::new_v4();
    let u2 = Uuid::new_v4();
    raw_verifier[..16].copy_from_slice(u1.as_bytes());
    raw_verifier[16..].copy_from_slice(u2.as_bytes());
    let code_verifier = b64url_encode(&raw_verifier);
    let challenge_digest = Sha256::digest(code_verifier.as_bytes());
    let code_challenge = b64url_encode(&challenge_digest);
    let expected_state = Uuid::new_v4().simple().to_string();

    let mut auth_url = format!(
        "{auth_base}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
        pct_encode(client_id.trim()),
        pct_encode(&redirect_uri),
        pct_encode(scope),
        pct_encode(&expected_state),
        pct_encode(&code_challenge),
    );
    if provider != "outlook_calendar" {
        auth_url.push_str("&access_type=offline&prompt=consent");
    }

    let cid = client_id.trim().to_string();
    let csec = client_secret.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let t_url = token_url.to_string();
    let state_clone = expected_state.clone();

    let handle = tokio::spawn(async move {
        let code = tokio::time::timeout(Duration::from_secs(180), async move {
            loop {
                let (mut stream, _) = listener.accept().await?;
                let mut buf = vec![0u8; 8192];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let target = first_line.split_whitespace().nth(1).unwrap_or("/");
                if target.starts_with("/favicon") {
                    let _ = stream
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                        .await;
                    continue;
                }
                let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
                let params: HashMap<String, String> = query
                    .split('&')
                    .filter(|s| !s.is_empty())
                    .filter_map(|kv| {
                        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
                        Some((pct_decode(k), pct_decode(v)))
                    })
                    .collect();

                if let Some(err) = params.get("error") {
                    let body = format!(
                        "<html><body style='background:#070708;color:#fff;font-family:sans-serif;padding:40px'><h2>OAuth error</h2><p>{}</p></body></html>",
                        err
                    );
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    anyhow::bail!("OAuth authorization denied: {err}");
                }

                let state = params.get("state").cloned().unwrap_or_default();
                let code = params.get("code").cloned().unwrap_or_default();
                if state != state_clone || code.is_empty() {
                    let body = "<html><body style='background:#070708;color:#fff;font-family:sans-serif;padding:40px'><h2>Invalid OAuth callback</h2></body></html>";
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    anyhow::bail!("OAuth state mismatch or missing authorization code");
                }

                let body = "<html><body style='background:#070708;color:#fff;font-family:sans-serif;padding:40px'><h2 style='color:#bc13fe'>TickLite</h2><p>Авторизация завершена. Вернитесь в приложение — эту вкладку можно закрыть.</p></body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
                return Ok::<String, anyhow::Error>(code);
            }
        })
        .await
        .context("OAuth browser authorization timed out after 180s")??;

        exchange_oauth_code(&t_url, &cid, csec.as_deref(), &code, &redirect_uri, &code_verifier)
            .await
    });

    Ok((auth_url, handle))
}

#[derive(Debug, Deserialize)]
struct TokenEndpointResp {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
}

async fn exchange_oauth_code(
    token_url: &str,
    client_id: &str,
    client_secret: Option<&str>,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
) -> Result<OAuthTokens> {
    let client = build_http_client()?;
    let mut pairs = vec![
        ("grant_type", "authorization_code"),
        ("client_id", client_id),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("code_verifier", code_verifier),
    ];
    if let Some(sec) = client_secret {
        pairs.push(("client_secret", sec));
    }
    let resp = client
        .post(token_url)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form_encode(&pairs))
        .send()
        .await
        .context("OAuth token exchange failed")?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!("OAuth token error ({status}): {text}");
    }
    let parsed: TokenEndpointResp =
        serde_json::from_str(&text).context("invalid OAuth token JSON")?;
    Ok(OAuthTokens {
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token,
        expires_at_epoch: parsed.expires_in.map(|secs| now_epoch_secs() + secs),
    })
}

pub async fn refresh_oauth_token(
    provider: &str,
    client_id: &str,
    client_secret: Option<&str>,
    refresh_token: &str,
) -> Result<OAuthTokens> {
    let (_, token_url, _) = oauth_endpoints(provider)?;
    let client = build_http_client()?;
    let mut pairs = vec![
        ("grant_type", "refresh_token"),
        ("client_id", client_id),
        ("refresh_token", refresh_token),
    ];
    if let Some(sec) = client_secret.filter(|s| !s.trim().is_empty()) {
        pairs.push(("client_secret", sec));
    }
    let resp = client
        .post(token_url)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form_encode(&pairs))
        .send()
        .await
        .context("OAuth refresh failed")?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        anyhow::bail!("OAuth refresh error ({status}): {text}");
    }
    let parsed: TokenEndpointResp =
        serde_json::from_str(&text).context("invalid OAuth refresh JSON")?;
    Ok(OAuthTokens {
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token.or_else(|| Some(refresh_token.to_string())),
        expires_at_epoch: parsed.expires_in.map(|secs| now_epoch_secs() + secs),
    })
}

fn unfold_ics_lines(raw: &str) -> Vec<String> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut unfolded: Vec<String> = Vec::new();
    for line in normalized.lines() {
        if let Some(rest) = line.strip_prefix(' ').or_else(|| line.strip_prefix('\t')) {
            if let Some(last) = unfolded.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        unfolded.push(line.to_string());
    }
    unfolded
}

fn unescape_ics_text(val: &str) -> String {
    val.replace("\\n", "\n")
        .replace("\\N", "\n")
        .replace("\\,", ",")
        .replace("\\;", ";")
        .replace("\\\\", "\\")
        .trim()
        .to_string()
}

fn parse_ics_datetime(raw: &str) -> Option<(String, bool)> {
    let v = raw.trim();
    if v.len() == 8 && v.chars().all(|c| c.is_ascii_digit()) {
        let d = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        return Some((format!("{}T00:00:00Z", d.format("%Y-%m-%d")), true));
    }
    if v.ends_with('Z') {
        if let Ok(dt) = NaiveDateTime::parse_from_str(v.trim_end_matches('Z'), "%Y%m%dT%H%M%S") {
            return Some((dt.and_utc().to_rfc3339(), false));
        }
    }
    if let Ok(dt) = NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S") {
        return Some((dt.and_utc().to_rfc3339(), false));
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(v) {
        return Some((dt.with_timezone(&Utc).to_rfc3339(), false));
    }
    None
}

/// Parses RFC 5545 `VEVENT` entries from an `.ics` feed.
pub fn parse_ics_events(
    ics_text: &str,
    connection_id: &str,
    provider: &str,
    color: Option<&str>,
) -> Vec<ExternalCalendarEventDto> {
    let lines = unfold_ics_lines(ics_text);
    let mut events = Vec::new();
    let mut in_event = false;
    let mut uid = String::new();
    let mut summary = String::new();
    let mut dtstart: Option<(String, bool)> = None;
    let mut dtend: Option<String> = None;
    let mut location: Option<String> = None;

    for line in lines {
        if line == "BEGIN:VEVENT" {
            in_event = true;
            uid.clear();
            summary.clear();
            dtstart = None;
            dtend = None;
            location = None;
            continue;
        }
        if line == "END:VEVENT" {
            if in_event {
                if let Some((start_at, all_day)) = dtstart.take() {
                    let ext_uid = if uid.is_empty() {
                        format!("ics_{}", events.len())
                    } else {
                        uid.clone()
                    };
                    let title = if summary.is_empty() {
                        "(Без названия)".to_string()
                    } else {
                        summary.clone()
                    };
                    events.push(ExternalCalendarEventDto {
                        id: format!("{connection_id}:{ext_uid}"),
                        connection_id: connection_id.to_string(),
                        provider: provider.to_string(),
                        external_uid: ext_uid,
                        title,
                        start_at,
                        end_at: dtend.take(),
                        all_day,
                        location: location.take(),
                        color: color.map(|s| s.to_string()),
                    });
                }
                in_event = false;
            }
            continue;
        }
        if !in_event {
            continue;
        }
        let Some((key_raw, val_raw)) = line.split_once(':') else {
            continue;
        };
        let key_name = key_raw.split(';').next().unwrap_or("").trim();
        match key_name {
            "UID" => uid = val_raw.trim().to_string(),
            "SUMMARY" => summary = unescape_ics_text(val_raw),
            "DTSTART" => {
                dtstart = parse_ics_datetime(val_raw);
                if key_raw.contains("VALUE=DATE") {
                    if let Some((s, _)) = dtstart.take() {
                        dtstart = Some((s, true));
                    }
                }
            }
            "DTEND" => {
                dtend = parse_ics_datetime(val_raw).map(|(s, _)| s);
            }
            "LOCATION" => {
                let txt = unescape_ics_text(val_raw);
                if !txt.is_empty() {
                    location = Some(txt);
                }
            }
            _ => {}
        }
    }
    events
}

pub async fn sync_ics_calendar(
    connection_id: &str,
    provider: &str,
    ics_url: &str,
    color: Option<&str>,
) -> Result<Vec<ExternalCalendarEventDto>> {
    let url = ics_url.trim().replacen("webcal://", "https://", 1);
    let client = build_http_client()?;
    let resp = client
        .get(&url)
        .send()
        .await
        .with_context(|| format!("ICS fetch failed for {url}"))?
        .error_for_status()
        .with_context(|| format!("ICS HTTP error for {url}"))?;
    let body = resp.text().await.context("failed to read ICS body")?;
    Ok(parse_ics_events(&body, connection_id, provider, color))
}

#[derive(Debug, Deserialize)]
struct GCalListResp {
    #[serde(default)]
    items: Vec<GCalEvent>,
}

#[derive(Debug, Deserialize)]
struct GCalEvent {
    id: String,
    summary: Option<String>,
    description: Option<String>,
    location: Option<String>,
    start: Option<GCalDateTime>,
    end: Option<GCalDateTime>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GCalDateTime {
    date_time: Option<String>,
    date: Option<String>,
}

fn parse_gcal_dt(dt: &Option<GCalDateTime>) -> Option<(String, bool)> {
    let dt = dt.as_ref()?;
    if let Some(iso) = &dt.date_time {
        if let Ok(parsed) = DateTime::parse_from_rfc3339(iso) {
            return Some((parsed.with_timezone(&Utc).to_rfc3339(), false));
        }
        return Some((iso.clone(), false));
    }
    if let Some(d) = &dt.date {
        return Some((format!("{d}T00:00:00Z"), true));
    }
    None
}

async fn fetch_gcal_events(
    connection_id: &str,
    provider: &str,
    access_token: &str,
    color: Option<&str>,
) -> Result<(Vec<ExternalCalendarEventDto>, Vec<TwoWayRemoteTask>)> {
    let now = Utc::now();
    let t_min = (now - chrono::Duration::days(30)).to_rfc3339();
    let t_max = (now + chrono::Duration::days(90)).to_rfc3339();
    let url = format!(
        "https://www.googleapis.com/calendar/v3/calendars/primary/events?singleEvents=true&orderBy=startTime&maxResults=250&timeMin={}&timeMax={}",
        pct_encode(&t_min),
        pct_encode(&t_max)
    );
    let client = build_http_client()?;
    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .send()
        .await
        .context("Google Calendar API request failed")?
        .error_for_status()
        .context("Google Calendar API error")?;
    let body: GCalListResp = resp.json().await.context("invalid Google Calendar JSON")?;
    let mut events = Vec::new();
    let mut tasks = Vec::new();
    for ev in body.items {
        let Some((start_at, all_day)) = parse_gcal_dt(&ev.start) else {
            continue;
        };
        let end_at = parse_gcal_dt(&ev.end).map(|(s, _)| s);
        let title = ev
            .summary
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "(Без названия)".into());
        events.push(ExternalCalendarEventDto {
            id: format!("{connection_id}:{}", ev.id),
            connection_id: connection_id.to_string(),
            provider: provider.to_string(),
            external_uid: ev.id.clone(),
            title: title.clone(),
            start_at: start_at.clone(),
            end_at: end_at.clone(),
            all_day,
            location: ev.location.clone(),
            color: color.map(|s| s.to_string()),
        });
        tasks.push(TwoWayRemoteTask {
            external_uid: ev.id,
            title,
            description: ev.description,
            start_at: Some(start_at),
            due_at: end_at,
            all_day,
        });
    }
    Ok((events, tasks))
}

pub async fn sync_google_calendar_oauth(
    connection_id: &str,
    access_token: &str,
    color: Option<&str>,
) -> Result<Vec<ExternalCalendarEventDto>> {
    let (events, _) =
        fetch_gcal_events(connection_id, "google_calendar", access_token, color).await?;
    Ok(events)
}

pub async fn sync_google_two_way(
    connection_id: &str,
    access_token: &str,
    local_tasks: &[TwoWaySyncItemPayload],
    color: Option<&str>,
) -> Result<TwoWaySyncResult> {
    let (events, remote_tasks) =
        fetch_gcal_events(connection_id, "google_two_way", access_token, color).await?;

    let client = build_http_client()?;
    let mut pushed_links = Vec::new();
    for t in local_tasks {
        let Some(ref due_iso) = t.due_at else {
            continue;
        };
        // Skip items that came directly from Google Calendar unless updated with a valid due date
        let start_iso = t.start_at.clone().unwrap_or_else(|| due_iso.clone());
        let payload = if t.all_day {
            let start_date = start_iso.get(0..10).unwrap_or("2026-12-17");
            let end_date = due_iso.get(0..10).unwrap_or(start_date);
            serde_json::json!({
                "summary": t.title,
                "description": t.content,
                "start": { "date": start_date },
                "end": { "date": end_date },
            })
        } else {
            serde_json::json!({
                "summary": t.title,
                "description": t.content,
                "start": { "dateTime": start_iso },
                "end": { "dateTime": due_iso },
            })
        };

        if let Some(ext_id) = t.source_id.as_deref().filter(|s| s.starts_with("gcal:")) {
            let clean_id = ext_id.trim_start_matches("gcal:");
            let url = format!(
                "https://www.googleapis.com/calendar/v3/calendars/primary/events/{}",
                pct_encode(clean_id)
            );
            let resp = client
                .patch(&url)
                .bearer_auth(access_token)
                .json(&payload)
                .send()
                .await
                .with_context(|| format!("Google Calendar PATCH request failed for event {clean_id}"))?;
            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                let snippet: String = body.chars().take(240).collect();
                anyhow::bail!("Google Calendar PATCH failed ({status}) for {clean_id}: {snippet}");
            }
            pushed_links.push((t.uid.clone(), ext_id.to_string()));
        } else {
            let resp = client
                .post("https://www.googleapis.com/calendar/v3/calendars/primary/events")
                .bearer_auth(access_token)
                .json(&payload)
                .send()
                .await
                .with_context(|| format!("Google Calendar POST request failed for task {}", t.uid))?;
            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                let snippet: String = body.chars().take(240).collect();
                anyhow::bail!("Google Calendar POST failed ({status}) for task {}: {snippet}", t.uid);
            }
            if let Ok(created) = resp.json::<serde_json::Value>().await {
                if let Some(new_id) = created.get("id").and_then(|v| v.as_str()) {
                    pushed_links.push((t.uid.clone(), format!("gcal:{new_id}")));
                }
            }
        }
    }

    Ok(TwoWaySyncResult {
        events,
        remote_tasks,
        pushed_links,
    })
}

#[derive(Debug, Deserialize)]
struct MsGraphListResp {
    #[serde(default)]
    value: Vec<MsGraphEvent>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MsGraphEvent {
    id: String,
    subject: Option<String>,
    is_all_day: Option<bool>,
    start: Option<MsGraphDt>,
    end: Option<MsGraphDt>,
    location: Option<MsGraphLoc>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MsGraphDt {
    date_time: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MsGraphLoc {
    display_name: Option<String>,
}

fn normalize_ms_dt(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.ends_with('Z') || trimmed.contains('+') {
        return trimmed.to_string();
    }
    let main = trimmed.split('.').next().unwrap_or(trimmed);
    format!("{main}Z")
}

pub async fn sync_outlook_calendar_oauth(
    connection_id: &str,
    access_token: &str,
    color: Option<&str>,
) -> Result<Vec<ExternalCalendarEventDto>> {
    let now = Utc::now();
    let start_iso = (now - chrono::Duration::days(30)).to_rfc3339();
    let end_iso = (now + chrono::Duration::days(90)).to_rfc3339();
    let url = format!(
        "https://graph.microsoft.com/v1.0/me/calendarview?startDateTime={}&endDateTime={}&$top=200",
        pct_encode(&start_iso),
        pct_encode(&end_iso)
    );
    let client = build_http_client()?;
    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .header("Prefer", "outlook.timezone=\"UTC\"")
        .send()
        .await
        .context("Microsoft Graph calendarview failed")?
        .error_for_status()
        .context("Microsoft Graph HTTP error")?;
    let body: MsGraphListResp = resp.json().await.context("invalid MS Graph JSON")?;
    Ok(body
        .value
        .into_iter()
        .filter_map(|ev| {
            let start = normalize_ms_dt(&ev.start?.date_time);
            let end = ev.end.map(|e| normalize_ms_dt(&e.date_time));
            Some(ExternalCalendarEventDto {
                id: format!("{connection_id}:{}", ev.id),
                connection_id: connection_id.to_string(),
                provider: "outlook_calendar".into(),
                external_uid: ev.id,
                title: ev
                    .subject
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "(Без названия)".into()),
                start_at: start,
                end_at: end,
                all_day: ev.is_all_day.unwrap_or(false),
                location: ev.location.and_then(|l| l.display_name).filter(|s| !s.is_empty()),
                color: color.map(|s| s.to_string()),
            })
        })
        .collect())
}

#[derive(Debug, Deserialize)]
struct GmailListResp {
    #[serde(default)]
    messages: Vec<GmailMsgRef>,
    #[serde(rename = "nextPageToken")]
    next_page_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GmailMsgRef {
    id: String,
}

#[derive(Debug, Deserialize)]
struct GmailMinimalResp {
    #[serde(rename = "internalDate")]
    internal_date: Option<String>,
}

/// Strictly read-only Gmail Inbox age metrics (`gmail.readonly`, `maxResults=50`,
/// `fields=id,internalDate`, bounded concurrency <= 8). Never requests `gmail.modify` or `gmail.send`.
pub async fn fetch_gmail_mail_days(access_token: &str) -> Result<crate::models::GmailMailDaysDto> {
    let client = build_http_client()?;
    let url = "https://gmail.googleapis.com/gmail/v1/users/me/messages?q=in:inbox&maxResults=50&fields=messages(id),nextPageToken";
    let list: GmailListResp = client
        .get(url)
        .bearer_auth(access_token)
        .send()
        .await
        .context("Gmail inbox list failed")?
        .error_for_status()
        .context("Gmail inbox list HTTP error")?
        .json()
        .await?;

    let truncated = list.next_page_token.is_some();
    let count = list.messages.len() as i64;
    let today = crate::jedi::resolve_today_date(None);
    let mut linear_days = 0i64;
    let mut taguchi_days = 0i64;

    // Bounded parallelism: at most 8 concurrent `format=minimal` requests
    for chunk in list.messages.chunks(8) {
        let mut set = tokio::task::JoinSet::new();
        for m in chunk {
            let cli = client.clone();
            let tok = access_token.to_string();
            let mid = m.id.clone();
            set.spawn(async move {
                let msg_url = format!(
                    "https://gmail.googleapis.com/gmail/v1/users/me/messages/{}?format=minimal&fields=id,internalDate",
                    pct_encode(&mid)
                );
                let resp = cli.get(&msg_url).bearer_auth(&tok).send().await.ok()?;
                if !resp.status().is_success() {
                    return None;
                }
                let detail: GmailMinimalResp = resp.json().await.ok()?;
                detail.internal_date?.parse::<i64>().ok()
            });
        }
        while let Some(res) = set.join_next().await {
            if let Ok(Some(ms)) = res {
                let age = compute_mail_age_days(ms, today);
                linear_days += age;
                taguchi_days += age.saturating_mul(age);
            }
        }
    }

    Ok(crate::models::GmailMailDaysDto {
        count,
        linear_days,
        taguchi_days,
        fetched_at_ms: Utc::now().timestamp_millis(),
        truncated,
        connected: true,
        account_label: None,
        error: None,
    })
}

pub fn compute_mail_age_days(internal_date_ms: i64, today: chrono::NaiveDate) -> i64 {
    crate::jedi::ms_to_date_in_tz(internal_date_ms, None)
        .map(|d| (today - d).num_days().max(0))
        .unwrap_or(0)
}

#[derive(Debug, Deserialize)]
struct GmailMsgDetail {
    id: String,
    snippet: Option<String>,
    payload: Option<GmailPayload>,
}

#[derive(Debug, Deserialize)]
struct GmailPayload {
    #[serde(default)]
    headers: Vec<GmailHeader>,
}

#[derive(Debug, Deserialize)]
struct GmailHeader {
    name: String,
    value: String,
}

pub async fn sync_gmail_tasks(
    access_token: &str,
    label: Option<&str>,
    max_results: usize,
) -> Result<Vec<GmailImportedMessage>> {
    let client = build_http_client()?;
    let limit = max_results.clamp(1, 50);
    let mut url = format!(
        "https://gmail.googleapis.com/gmail/v1/users/me/messages?maxResults={limit}"
    );
    if let Some(lbl) = label.map(str::trim).filter(|s| !s.is_empty()) {
        url.push_str("&q=");
        url.push_str(&pct_encode(&format!("label:{lbl}")));
    }
    let list: GmailListResp = client
        .get(&url)
        .bearer_auth(access_token)
        .send()
        .await
        .context("Gmail messages list failed")?
        .error_for_status()
        .context("Gmail list HTTP error")?
        .json()
        .await?;

    let mut out = Vec::new();
    for m in list.messages {
        let msg_url = format!(
            "https://gmail.googleapis.com/gmail/v1/users/me/messages/{}?format=metadata&metadataHeaders=Subject&metadataHeaders=From&metadataHeaders=Date",
            pct_encode(&m.id)
        );
        let detail: GmailMsgDetail = match client
            .get(&msg_url)
            .bearer_auth(access_token)
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => match r.json().await {
                Ok(v) => v,
                Err(_) => continue,
            },
            _ => continue,
        };
        let mut subject = String::new();
        let mut from = String::new();
        let mut date_hdr = None;
        if let Some(payload) = detail.payload {
            for h in payload.headers {
                match h.name.to_ascii_lowercase().as_str() {
                    "subject" => subject = h.value,
                    "from" => from = h.value,
                    "date" => {
                        if let Ok(dt) = DateTime::parse_from_rfc2822(&h.value) {
                            date_hdr = Some(dt.with_timezone(&Utc).to_rfc3339());
                        }
                    }
                    _ => {}
                }
            }
        }
        out.push(GmailImportedMessage {
            message_id: detail.id,
            subject: if subject.trim().is_empty() {
                "(Письмо без темы)".into()
            } else {
                subject
            },
            from,
            snippet: detail.snippet.unwrap_or_default(),
            date_rfc3339: date_hdr,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ics_parser_handles_folded_lines_and_all_day_and_timed_events() {
        let sample = "\
BEGIN:VCALENDAR\r
VERSION:2.0\r
BEGIN:VEVENT\r
UID:ev-1@google.com\r
DTSTART;VALUE=DATE:20261220\r
DTEND;VALUE=DATE:20261221\r
SUMMARY:Deep Work Day\\, Part 1\r
LOCATION:Home Office\r
END:VEVENT\r
BEGIN:VEVENT\r
UID:ev-2@outlook.com\r
DTSTART:20261221T140000Z\r
DTEND:20261221T153000Z\r
SUMMARY:Sprint Review \r
 and Planning\r
END:VEVENT\r
END:VCALENDAR";
        let events = parse_ics_events(sample, "conn1", "google_calendar", Some("#4ea1ff"));
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].external_uid, "ev-1@google.com");
        assert!(events[0].all_day);
        assert_eq!(events[0].title, "Deep Work Day, Part 1");
        assert_eq!(events[0].location.as_deref(), Some("Home Office"));
        assert_eq!(events[1].external_uid, "ev-2@outlook.com");
        assert!(!events[1].all_day);
        assert_eq!(events[1].title, "Sprint Review and Planning");
    }

    #[test]
    fn pct_encode_and_pkce_b64url_roundtrip() {
        let raw = "https://127.0.0.1:43210/callback?a=1 2&b=привет";
        let enc = pct_encode(raw);
        assert!(!enc.contains(' '));
        assert_eq!(pct_decode(&enc), raw);

        let b64 = b64url_encode(&[0xff, 0xee, 0xdd, 0x10]);
        assert!(!b64.contains('='));
        assert!(!b64.contains('+'));
        assert!(!b64.contains('/'));
    }

    #[test]
    fn compute_mail_age_days_handles_future_and_past() {
        let today = crate::jedi::resolve_today_date(None);
        let past_ms = (Utc::now() - chrono::Duration::days(5)).timestamp_millis();
        let future_ms = (Utc::now() + chrono::Duration::days(1)).timestamp_millis();
        assert!(compute_mail_age_days(past_ms, today) >= 4);
        assert_eq!(compute_mail_age_days(future_ms, today), 0);
    }
}
