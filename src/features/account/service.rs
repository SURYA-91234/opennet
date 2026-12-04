//! Google sign-in through Supabase Auth, the stored session and the profile.
//!
//! Sign-in opens the system browser and catches the redirect on a one-shot
//! HTTP listener at `127.0.0.1:<random port>` (RFC 8252 loopback redirect).
//! That works the same on desktop and Android, with no deep-link setup.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use sastrakit::storage::Sealed;
use sastrakit::{OsVault, Vault, VaultConfig};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use super::logic::{self, Callback, CALLBACK_PATH};
use super::model::{Profile, Session};
use crate::core::supabase::{http, SupabaseConfig};
use crate::ui::theme::prefs::data_dir;

/// How long the loopback listener waits for the browser to come back.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
const SESSION_FILE: &str = "google-session.json";
const VAULT_SERVICE: &str = "opennet";
const VAULT_ACCOUNT: &str = "google";

pub fn config() -> Result<SupabaseConfig, String> {
    SupabaseConfig::from_build_env().ok_or_else(|| {
        "This build has no Supabase project (SUPABASE_URL / SUPABASE_ANON_KEY were not set \
         when it was compiled)."
            .to_owned()
    })
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

// ── Sign-in ──────────────────────────────────────────────────────────────────

/// Opens Google sign-in in the browser and waits (up to 5 minutes) for it to
/// come back, then exchanges the code for a session.
pub async fn sign_in_with_google() -> Result<Session, String> {
    let cfg = config()?;
    let mut random = [0u8; 32];
    getrandom::getrandom(&mut random).map_err(|e| format!("No secure random source: {e}"))?;
    let verifier = logic::verifier_from(random);

    let (port, reply) = listen_for_callback()?;
    let redirect_to = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
    let url = logic::authorize_url(&cfg.url, &redirect_to, &logic::challenge(&verifier));
    webbrowser::open(&url).map_err(|e| format!("Could not open the browser: {e}"))?;

    let code = match reply.await {
        Ok(Callback::Code(code)) => code,
        Ok(Callback::Error(message)) => return Err(message),
        Err(_) => return Err("Timed out waiting for Google. Try again.".to_owned()),
    };
    let response = http()
        .post(format!("{}/auth/v1/token?grant_type=pkce", cfg.url))
        .header("apikey", &cfg.anon_key)
        .json(&serde_json::json!({ "auth_code": code, "code_verifier": verifier }))
        .send()
        .await
        .map_err(|e| format!("Could not reach Supabase: {e}"))?;
    let session = session_from(response).await.map_err(|e| e.message())?;
    save_session(&session);
    Ok(session)
}

/// Binds the loopback listener and serves it on a thread until the callback
/// arrives or the timeout passes. Returns the port and the reply channel.
///
/// `accept` blocks, so the thread sleeps until a connection comes in instead
/// of polling. At the deadline a one-shot alarm thread connects once to wake
/// it, and the thread then exits.
fn listen_for_callback() -> Result<(u16, oneshot::Receiver<Callback>), String> {
    let fail = |e: std::io::Error| format!("Could not start the sign-in listener: {e}");
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(fail)?;
    let port = listener.local_addr().map_err(fail)?.port();
    let (tx, rx) = oneshot::channel();
    let deadline = Instant::now() + SIGN_IN_TIMEOUT;
    std::thread::spawn(move || {
        std::thread::sleep(SIGN_IN_TIMEOUT);
        let _ = TcpStream::connect(("127.0.0.1", port));
    });
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            if Instant::now() >= deadline || tx.is_closed() {
                return;
            }
            match conn {
                Ok(stream) => {
                    if let Some(callback) = answer(stream) {
                        let _ = tx.send(callback);
                        return;
                    }
                }
                Err(e) => log::warn!("account: loopback accept failed: {e}"),
            }
        }
    });
    Ok((port, rx))
}

/// Reads one request, answers it with a small page, and returns the callback
/// when it was one.
fn answer(mut stream: TcpStream) -> Option<Callback> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf).ok()?;
    let request = String::from_utf8_lossy(&buf[..n]);
    let target = request
        .lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .to_owned();
    let callback = logic::parse_callback(&target);
    let (status, title, body) = match &callback {
        Some(Callback::Code(_)) => (
            "200 OK",
            "Signed in",
            "You're signed in to opennet. You can close this tab and go back to the app."
                .to_owned(),
        ),
        Some(Callback::Error(m)) => ("200 OK", "Sign-in failed", logic::escape_html(m)),
        None => ("404 Not Found", "Not found", String::new()),
    };
    let html = format!(
        "<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width'>\
         <title>{title}</title><body style='font:16px system-ui;margin:3em auto;max-width:28em;\
         padding:0 1em'><h2>{title}</h2><p>{body}</p>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{html}",
        html.len()
    );
    callback
}

// ── Token responses ──────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct TokenDto {
    access_token: String,
    refresh_token: String,
    expires_in: i64,
    expires_at: Option<i64>,
    user: UserDto,
}

#[derive(Deserialize)]
struct UserDto {
    id: String,
    email: Option<String>,
    #[serde(default)]
    user_metadata: serde_json::Value,
}

/// Why a token call failed. `Rejected` means the refresh token is no longer
/// valid (signed out elsewhere, revoked): the stored session must go.
#[derive(Debug)]
pub enum TokenError {
    Rejected(String),
    Unreachable(String),
}

impl TokenError {
    pub fn message(&self) -> String {
        match self {
            Self::Rejected(m) | Self::Unreachable(m) => m.clone(),
        }
    }
}

async fn session_from(response: reqwest::Response) -> Result<Session, TokenError> {
    let status = response.status();
    if !status.is_success() {
        let body: serde_json::Value = response.json().await.unwrap_or_default();
        let text = |k: &str| {
            body.get(k)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        };
        let message = text("error_description")
            .or_else(|| text("msg"))
            .or_else(|| text("message"))
            .or_else(|| text("error"))
            .unwrap_or_else(|| format!("Supabase answered {status}"));
        return Err(if status.is_client_error() {
            TokenError::Rejected(message)
        } else {
            TokenError::Unreachable(message)
        });
    }
    let dto: TokenDto = response
        .json()
        .await
        .map_err(|e| TokenError::Unreachable(format!("Unexpected answer from Supabase: {e}")))?;
    Ok(Session {
        expires_at: dto.expires_at.unwrap_or_else(|| now() + dto.expires_in),
        user: logic::user_from(
            &dto.user.id,
            dto.user.email.as_deref(),
            &dto.user.user_metadata,
        ),
        access_token: dto.access_token,
        refresh_token: dto.refresh_token,
    })
}

/// New tokens from the refresh token. Saves the result.
pub async fn refresh(session: &Session) -> Result<Session, TokenError> {
    let cfg = config().map_err(TokenError::Unreachable)?;
    let response = http()
        .post(format!(
            "{}/auth/v1/token?grant_type=refresh_token",
            cfg.url
        ))
        .header("apikey", &cfg.anon_key)
        .json(&serde_json::json!({ "refresh_token": session.refresh_token }))
        .send()
        .await
        .map_err(|e| TokenError::Unreachable(format!("Could not reach Supabase: {e}")))?;
    let fresh = session_from(response).await?;
    save_session(&fresh);
    Ok(fresh)
}

/// The session, refreshed first when it is about to expire.
pub async fn fresh(session: &Session) -> Result<Session, TokenError> {
    if logic::needs_refresh(session.expires_at, now()) {
        refresh(session).await
    } else {
        Ok(session.clone())
    }
}

/// The caller's own `profiles` row, read through RLS with their token. Proves
/// the database trigger and policies work end to end.
pub async fn fetch_profile(session: &Session) -> Result<Option<Profile>, String> {
    let cfg = config()?;
    let response = http()
        .get(format!("{}/rest/v1/profiles", cfg.url))
        .query(&[
            ("select", "display_name,sharing"),
            ("id", &format!("eq.{}", session.user.id)),
        ])
        .header("apikey", &cfg.anon_key)
        .bearer_auth(&session.access_token)
        .send()
        .await
        .map_err(|e| format!("Could not reach Supabase: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Supabase answered {}", response.status()));
    }
    let rows: Vec<Profile> = response
        .json()
        .await
        .map_err(|e| format!("Unexpected answer from Supabase: {e}"))?;
    Ok(rows.into_iter().next())
}

/// Revokes the session on the server (best effort) and forgets it here.
pub async fn sign_out(session: &Session) {
    if let Ok(cfg) = config() {
        let result = http()
            .post(format!("{}/auth/v1/logout", cfg.url))
            .header("apikey", &cfg.anon_key)
            .bearer_auth(&session.access_token)
            .send()
            .await;
        if let Err(e) = result {
            log::warn!("account: server sign-out failed: {e}");
        }
    }
    clear_session();
}

// ── Stored session (sealed by the OS vault) ─────────────────────────────────

#[derive(Serialize, Deserialize)]
struct SealedFile {
    key_alias: String,
    nonce: String,
    ciphertext: String,
}

fn session_path() -> Option<PathBuf> {
    data_dir().map(|d| d.join(SESSION_FILE))
}

fn vault() -> Option<Arc<OsVault>> {
    static VAULT: std::sync::OnceLock<Option<Arc<OsVault>>> = std::sync::OnceLock::new();
    VAULT
        .get_or_init(|| {
            let dir = data_dir()?.join("google-vault");
            OsVault::open(VaultConfig {
                service: VAULT_SERVICE.into(),
                account: VAULT_ACCOUNT.into(),
                data_dir: dir,
            })
            .map_err(|e| log::warn!("account: could not open the vault: {e}"))
            .ok()
            .map(Arc::new)
        })
        .clone()
}

/// The stored session, if any. Unreadable files are treated as signed out.
pub fn load_session() -> Option<Session> {
    let text = std::fs::read_to_string(session_path()?).ok()?;
    let file: SealedFile = serde_json::from_str(&text).ok()?;
    let sealed = Sealed {
        ciphertext: STANDARD.decode(file.ciphertext).ok()?,
        nonce: STANDARD.decode(file.nonce).ok()?,
        key_alias: file.key_alias,
    };
    let plain = vault()?
        .decrypt(&sealed)
        .map_err(|e| log::warn!("account: stored session unreadable: {e}"))
        .ok()?;
    serde_json::from_slice(&plain).ok()
}

/// Seals and writes the session. Errors are only logged (the user just signs
/// in again next launch).
pub fn save_session(session: &Session) {
    let (Some(path), Some(vault)) = (session_path(), vault()) else {
        return;
    };
    let result = serde_json::to_vec(session)
        .map_err(|e| e.to_string())
        .and_then(|plain| vault.encrypt(&plain).map_err(|e| e.to_string()))
        .and_then(|sealed| {
            let file = SealedFile {
                key_alias: sealed.key_alias,
                nonce: STANDARD.encode(sealed.nonce),
                ciphertext: STANDARD.encode(sealed.ciphertext),
            };
            serde_json::to_string(&file).map_err(|e| e.to_string())
        })
        .and_then(|text| {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&path, text).map_err(|e| e.to_string())
        });
    if let Err(e) = result {
        log::warn!("account: could not store the session: {e}");
    }
}

pub fn clear_session() {
    if let Some(path) = session_path() {
        if let Err(e) = std::fs::remove_file(path) {
            if e.kind() != ErrorKind::NotFound {
                log::warn!("account: could not delete the session: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(port: u16, target: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn loopback_ignores_strays_then_hands_over_the_code() {
        let (port, rx) = listen_for_callback().unwrap();
        assert!(get(port, "/favicon.ico").starts_with("HTTP/1.1 404"));
        let page = get(port, "/auth-callback?code=abc123");
        assert!(page.starts_with("HTTP/1.1 200") && page.contains("signed in"));
        assert_eq!(rx.blocking_recv().unwrap(), Callback::Code("abc123".into()));
    }

    #[test]
    fn loopback_reports_errors_escaped() {
        let (port, rx) = listen_for_callback().unwrap();
        let page = get(port, "/auth-callback?error_description=%3Cb%3Eno%3C%2Fb%3E");
        assert!(page.contains("&lt;b&gt;no"));
        assert_eq!(
            rx.blocking_recv().unwrap(),
            Callback::Error("<b>no</b>".into())
        );
    }
}
