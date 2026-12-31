//! GitHub credentials for Coppice's own API and git push calls.
//!
//! Precedence: the repository's saved token, then `gh auth token` for the
//! repository host. The `gh` token is never written to disk or returned by
//! the API. It is cached in memory for a few minutes and re-read once after
//! GitHub rejects it.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::logs::SecretGuard;
use crate::services::pr_create_url::parse_git_remote;

/// How long a successful `gh auth token` read is reused.
pub const GH_TOKEN_CACHE_TTL: Duration = Duration::from_secs(5 * 60);

const GH_TOKEN_TIMEOUT: Duration = Duration::from_secs(8);
const LOGIN_OUTPUT_CAP: usize = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenSource {
    Saved,
    Gh,
}

#[derive(Clone)]
pub struct ResolvedGithubToken {
    pub value: String,
    pub source: TokenSource,
    pub guard: SecretGuard,
}

impl std::fmt::Debug for ResolvedGithubToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedGithubToken")
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GithubAccessKind {
    Saved,
    Gh,
    None,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubAccessStatus {
    pub access: GithubAccessKind,
    pub gh_installed: bool,
    pub host: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GhTokenError {
    Missing,
    NotLoggedIn,
    Failed,
}

struct CachedToken {
    value: String,
    stored_at: Instant,
}

struct TokenCache {
    by_host: HashMap<String, CachedToken>,
}

static TOKEN_CACHE: LazyLock<Mutex<TokenCache>> = LazyLock::new(|| {
    Mutex::new(TokenCache {
        by_host: HashMap::new(),
    })
});

/// Test hook: override the `gh` binary. Production leaves this unset.
static GH_BIN_OVERRIDE: Mutex<Option<PathBuf>> = Mutex::new(None);

#[cfg(test)]
pub static GH_TEST_LOCK: Mutex<()> = Mutex::new(());

pub fn github_host_from_remote(remote_url: Option<&str>) -> String {
    remote_url
        .and_then(parse_git_remote)
        .map(|(host, _)| host)
        .filter(|host| !host.is_empty())
        .unwrap_or_else(|| "github.com".into())
}

pub fn gh_installed() -> bool {
    gh_bin().is_some()
}

pub fn access_status(saved_token: bool, host: &str) -> GithubAccessStatus {
    if saved_token {
        return GithubAccessStatus {
            access: GithubAccessKind::Saved,
            gh_installed: gh_installed(),
            host: host.to_string(),
        };
    }
    let gh_installed = gh_installed();
    let access = if gh_installed && gh_token(host, false).is_ok() {
        GithubAccessKind::Gh
    } else {
        GithubAccessKind::None
    };
    GithubAccessStatus {
        access,
        gh_installed,
        host: host.to_string(),
    }
}

/// Saved token first. When the repository has none, read `gh auth token`.
pub fn resolve_token(saved: Option<String>, host: &str) -> Option<ResolvedGithubToken> {
    if let Some(value) = saved
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        let guard = SecretGuard::register([("github-saved-token", value.clone())]);
        return Some(ResolvedGithubToken {
            value,
            source: TokenSource::Saved,
            guard,
        });
    }
    match gh_token(host, false) {
        Ok(value) => {
            let guard = SecretGuard::register([("github-gh-token", value.clone())]);
            Some(ResolvedGithubToken {
                value,
                source: TokenSource::Gh,
                guard,
            })
        }
        Err(_) => None,
    }
}

/// Drop the cached `gh` token for `host` and read it again.
pub fn refresh_gh_token(host: &str) -> Option<ResolvedGithubToken> {
    invalidate_gh_token(host);
    match gh_token(host, true) {
        Ok(value) => {
            let guard = SecretGuard::register([("github-gh-token", value.clone())]);
            Some(ResolvedGithubToken {
                value,
                source: TokenSource::Gh,
                guard,
            })
        }
        Err(_) => None,
    }
}

pub fn invalidate_gh_token(host: &str) {
    let key = cache_key(host);
    let mut cache = TOKEN_CACHE.lock().unwrap_or_else(|err| err.into_inner());
    cache.by_host.remove(&key);
    cache
        .by_host
        .retain(|cached, _| !cached.starts_with(&format!("{host}|")));
}

pub fn looks_like_auth_failure(status: Option<u16>, message: &str) -> bool {
    if matches!(status, Some(401 | 403)) {
        return true;
    }
    let lower = message.to_ascii_lowercase();
    lower.contains("authentication failed")
        || lower.contains("invalid username or token")
        || lower.contains("bad credentials")
        || lower.contains("401")
        || lower.contains("403")
        || lower.contains("could not read username")
        || lower.contains("support for password authentication was removed")
}

fn cache_key(host: &str) -> String {
    let bin = gh_bin()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!("{host}|{bin}")
}

fn gh_token(host: &str, force: bool) -> Result<String, GhTokenError> {
    if gh_bin().is_none() {
        return Err(GhTokenError::Missing);
    }
    let key = cache_key(host);
    if !force {
        if let Some(cached) = cached_token(&key) {
            return Ok(cached);
        }
    }
    let token = read_gh_token(host)?;
    store_token(&key, &token);
    Ok(token)
}

fn cached_token(key: &str) -> Option<String> {
    let cache = TOKEN_CACHE.lock().unwrap_or_else(|err| err.into_inner());
    let entry = cache.by_host.get(key)?;
    if entry.stored_at.elapsed() > GH_TOKEN_CACHE_TTL {
        return None;
    }
    Some(entry.value.clone())
}

fn store_token(key: &str, token: &str) {
    let mut cache = TOKEN_CACHE.lock().unwrap_or_else(|err| err.into_inner());
    cache.by_host.insert(
        key.to_string(),
        CachedToken {
            value: token.to_string(),
            stored_at: Instant::now(),
        },
    );
}

fn read_gh_token(host: &str) -> Result<String, GhTokenError> {
    let bin = gh_bin().ok_or(GhTokenError::Missing)?;
    let mut cmd = gh_command(&bin);
    cmd.args(["auth", "token", "--hostname", host]);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    let output = run_with_timeout(cmd, GH_TOKEN_TIMEOUT).map_err(|_| GhTokenError::Failed)?;
    if !output.status.success() {
        return Err(GhTokenError::NotLoggedIn);
    }
    let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if token.is_empty() {
        return Err(GhTokenError::NotLoggedIn);
    }
    Ok(token)
}

fn gh_bin() -> Option<PathBuf> {
    if let Some(path) = GH_BIN_OVERRIDE
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clone()
    {
        return path.is_file().then_some(path);
    }
    if let Ok(path) = std::env::var("COPPICE_GH_BIN") {
        let path = PathBuf::from(path);
        return path.is_file().then_some(path);
    }
    crate::host_env::current().resolve("gh").ok()
}

fn gh_command(bin: &Path) -> Command {
    let host = crate::host_env::current();
    let mut cmd = Command::new(bin);
    cmd.env("PATH", host.path.clone());
    cmd.env("HOME", &host.home);
    cmd.env("GH_PROMPT_DISABLED", "1");
    cmd.env("GH_NO_UPDATE_NOTIFIER", "1");
    cmd
}

fn run_with_timeout(mut cmd: Command, timeout: Duration) -> std::io::Result<std::process::Output> {
    let mut child = cmd.spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            if let Some(mut out) = child.stdout.take() {
                let _ = out.read_to_end(&mut stdout);
            }
            if let Some(mut err) = child.stderr.take() {
                let _ = err.read_to_end(&mut stderr);
            }
            return Ok(std::process::Output {
                status,
                stdout,
                stderr,
            });
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "gh command timed out",
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubLoginSnapshot {
    pub id: String,
    pub status: String,
    pub host: String,
    pub user_code: Option<String>,
    pub verification_uri: Option<String>,
    pub gh_installed: bool,
    pub message: Option<String>,
}

struct LoginSession {
    host: String,
    status: String,
    user_code: Option<String>,
    verification_uri: Option<String>,
    message: Option<String>,
    child: Option<std::process::Child>,
    master: Option<std::fs::File>,
    output: String,
}

struct LoginStore {
    next: u64,
    sessions: HashMap<String, LoginSession>,
}

static LOGIN_STORE: LazyLock<Mutex<LoginStore>> = LazyLock::new(|| {
    Mutex::new(LoginStore {
        next: 1,
        sessions: HashMap::new(),
    })
});

pub fn start_login(host: &str) -> GithubLoginSnapshot {
    if !gh_installed() {
        return GithubLoginSnapshot {
            id: String::new(),
            status: "missing".into(),
            host: host.to_string(),
            user_code: None,
            verification_uri: None,
            gh_installed: false,
            message: Some("GitHub CLI is not installed.".into()),
        };
    }
    match spawn_login(host) {
        Ok(session) => {
            let mut store = LOGIN_STORE.lock().unwrap_or_else(|err| err.into_inner());
            let id = format!("gh-login-{}", store.next);
            store.next = store.next.wrapping_add(1);
            let snapshot = snapshot_of(&id, &session);
            store.sessions.insert(id, session);
            snapshot
        }
        Err(_) => GithubLoginSnapshot {
            id: String::new(),
            status: "failed".into(),
            host: host.to_string(),
            user_code: None,
            verification_uri: None,
            gh_installed: true,
            message: Some("Could not start GitHub sign-in.".into()),
        },
    }
}

pub fn poll_login(id: &str) -> Option<GithubLoginSnapshot> {
    let mut store = LOGIN_STORE.lock().unwrap_or_else(|err| err.into_inner());
    let session = store.sessions.get_mut(id)?;
    refresh_login_session(session);
    Some(snapshot_of(id, session))
}

pub fn cancel_login(id: &str) {
    let mut store = LOGIN_STORE.lock().unwrap_or_else(|err| err.into_inner());
    if let Some(mut session) = store.sessions.remove(id) {
        if let Some(child) = session.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn snapshot_of(id: &str, session: &LoginSession) -> GithubLoginSnapshot {
    GithubLoginSnapshot {
        id: id.to_string(),
        status: session.status.clone(),
        host: session.host.clone(),
        user_code: session.user_code.clone(),
        verification_uri: session.verification_uri.clone(),
        gh_installed: true,
        message: session.message.clone(),
    }
}

fn spawn_login(host: &str) -> std::io::Result<LoginSession> {
    let bin = gh_bin()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "gh is not installed"))?;
    let (child, master) = spawn_with_pty(
        &bin,
        &[
            "auth",
            "login",
            "--hostname",
            host,
            "--web",
            "--git-protocol",
            "https",
        ],
    )?;
    let mut session = LoginSession {
        host: host.to_string(),
        status: "pending".into(),
        user_code: None,
        verification_uri: Some(format!("https://{host}/login/device")),
        message: None,
        child: Some(child),
        master: Some(master),
        output: String::new(),
    };
    // Give gh a moment to print the one-time code.
    std::thread::sleep(Duration::from_millis(150));
    refresh_login_session(&mut session);
    Ok(session)
}

fn refresh_login_session(session: &mut LoginSession) {
    if session.status != "pending" {
        return;
    }
    if let Some(master) = session.master.as_mut() {
        let mut buf = [0u8; 512];
        loop {
            match master.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    session.output.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if session.output.len() > LOGIN_OUTPUT_CAP {
                        let keep = session.output.len() - LOGIN_OUTPUT_CAP;
                        session.output.drain(..keep);
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
        if session.output.contains("Press Enter") {
            let _ = master.write_all(b"\n");
            let _ = master.flush();
        }
    }
    parse_login_output(session);
    if gh_token(&session.host, true).is_ok() {
        session.status = "succeeded".into();
        session.message = None;
        if let Some(child) = session.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        session.child = None;
        return;
    }
    if let Some(child) = session.child.as_mut() {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                if gh_token(&session.host, true).is_ok() {
                    session.status = "succeeded".into();
                } else {
                    session.status = "failed".into();
                    session.message = Some("GitHub sign-in did not finish.".into());
                }
                session.child = None;
            }
            Ok(Some(_)) => {
                session.status = "failed".into();
                session.message = Some("GitHub sign-in did not finish.".into());
                session.child = None;
            }
            Ok(None) => {}
            Err(_) => {
                session.status = "failed".into();
                session.message = Some("GitHub sign-in did not finish.".into());
                session.child = None;
            }
        }
    }
}

fn parse_login_output(session: &mut LoginSession) {
    for line in session.output.lines() {
        let trimmed = line.trim();
        if let Some(code) = trimmed
            .split("one-time code:")
            .nth(1)
            .map(str::trim)
            .filter(|code| !code.is_empty())
        {
            session.user_code = Some(
                code.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                    .to_string(),
            );
        }
        if let Some(url) = trimmed
            .split_whitespace()
            .find(|part| part.starts_with("https://") && part.contains("login"))
        {
            session.verification_uri = Some(url.trim_end_matches('.').to_string());
        }
    }
}

#[cfg(unix)]
fn spawn_with_pty(
    bin: &Path,
    args: &[&str],
) -> std::io::Result<(std::process::Child, std::fs::File)> {
    use std::os::fd::FromRawFd;
    use std::os::unix::process::CommandExt;

    let mut master: libc::c_int = 0;
    let mut slave: libc::c_int = 0;
    let rc = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    unsafe {
        let flags = libc::fcntl(master, libc::F_GETFL);
        libc::fcntl(master, libc::F_SETFL, flags | libc::O_NONBLOCK);
    }

    let slave_file = unsafe { std::fs::File::from_raw_fd(slave) };
    let stdin = slave_file.try_clone()?;
    let stdout = slave_file.try_clone()?;
    let stderr = slave_file;

    let host = crate::host_env::current();
    let mut cmd = Command::new(bin);
    cmd.args(args);
    cmd.env("PATH", host.path.clone());
    cmd.env("HOME", &host.home);
    cmd.env("GH_NO_UPDATE_NOTIFIER", "1");
    cmd.stdin(Stdio::from(stdin));
    cmd.stdout(Stdio::from(stdout));
    cmd.stderr(Stdio::from(stderr));
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    let master_file = unsafe { std::fs::File::from_raw_fd(master) };
    Ok((child, master_file))
}

#[cfg(not(unix))]
fn spawn_with_pty(
    bin: &Path,
    args: &[&str],
) -> std::io::Result<(std::process::Child, std::fs::File)> {
    let _ = (bin, args);
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "GitHub sign-in needs a Unix terminal",
    ))
}

pub async fn access_status_async(saved_token: bool, host: &str) -> GithubAccessStatus {
    let host = host.to_string();
    tokio::task::spawn_blocking(move || access_status(saved_token, &host))
        .await
        .unwrap_or_else(|_| GithubAccessStatus {
            access: GithubAccessKind::None,
            gh_installed: false,
            host: "github.com".into(),
        })
}

pub async fn resolve_token_async(saved: Option<String>, host: &str) -> Option<ResolvedGithubToken> {
    let host = host.to_string();
    tokio::task::spawn_blocking(move || resolve_token(saved, &host))
        .await
        .ok()
        .flatten()
}

pub async fn refresh_gh_token_async(host: &str) -> Option<ResolvedGithubToken> {
    let host = host.to_string();
    tokio::task::spawn_blocking(move || refresh_gh_token(&host))
        .await
        .ok()
        .flatten()
}

pub async fn start_login_async(host: &str) -> GithubLoginSnapshot {
    let host = host.to_string();
    tokio::task::spawn_blocking(move || start_login(&host))
        .await
        .unwrap_or_else(|_| GithubLoginSnapshot {
            id: String::new(),
            status: "failed".into(),
            host: "github.com".into(),
            user_code: None,
            verification_uri: None,
            gh_installed: gh_installed(),
            message: Some("Could not start GitHub sign-in.".into()),
        })
}

pub async fn poll_login_async(id: &str) -> Option<GithubLoginSnapshot> {
    let id = id.to_string();
    tokio::task::spawn_blocking(move || poll_login(&id))
        .await
        .ok()
        .flatten()
}

/// Used by unit tests to point `gh` at a stub binary.
#[cfg(test)]
pub fn set_gh_bin_for_test(path: Option<PathBuf>) {
    *GH_BIN_OVERRIDE
        .lock()
        .unwrap_or_else(|err| err.into_inner()) = path;
    TOKEN_CACHE
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .by_host
        .clear();
}

#[cfg(test)]
pub fn expire_gh_cache_for_test(host: &str) {
    let prefix = format!("{host}|");
    let mut cache = TOKEN_CACHE.lock().unwrap_or_else(|err| err.into_inner());
    for (key, entry) in cache.by_host.iter_mut() {
        if key.starts_with(&prefix) {
            entry.stored_at = Instant::now() - GH_TOKEN_CACHE_TTL - Duration::from_secs(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn write_stub(dir: &Path, body: &str) -> PathBuf {
        let path = dir.join("gh");
        fs::write(&path, body).expect("write stub");
        let mut perms = fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&path, perms).unwrap();
        path
    }

    fn with_stub<T>(body: &str, f: impl FnOnce(&Path) -> T) -> T {
        let _guard = GH_TEST_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let bin = write_stub(dir.path(), body);
        set_gh_bin_for_test(Some(bin));
        let result = f(dir.path());
        set_gh_bin_for_test(None);
        result
    }

    #[test]
    fn saved_token_wins_over_gh() {
        with_stub(
            r#"#!/bin/sh
echo gh-token
"#,
            |_| {
                let resolved = resolve_token(Some("saved-token".into()), "github.com").unwrap();
                assert_eq!(resolved.value, "saved-token");
                assert_eq!(resolved.source, TokenSource::Saved);
            },
        );
    }

    #[test]
    fn falls_back_to_gh_when_no_saved_token() {
        with_stub(
            r#"#!/bin/sh
if [ "$1" = "auth" ] && [ "$2" = "token" ]; then
  echo "gh-fallback-token"
  exit 0
fi
exit 1
"#,
            |_| {
                let resolved = resolve_token(None, "github.com").unwrap();
                assert_eq!(resolved.value, "gh-fallback-token");
                assert_eq!(resolved.source, TokenSource::Gh);
            },
        );
    }

    #[test]
    fn missing_gh_returns_none() {
        let _guard = GH_TEST_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        set_gh_bin_for_test(Some(PathBuf::from("/no/such/gh-binary")));
        assert!(resolve_token(None, "github.com").is_none());
        assert!(!gh_installed());
        set_gh_bin_for_test(None);
    }

    #[test]
    fn not_logged_in_returns_none() {
        with_stub(
            r#"#!/bin/sh
echo "not logged in" >&2
exit 1
"#,
            |_| {
                assert!(resolve_token(None, "github.com").is_none());
                let status = access_status(false, "github.com");
                assert_eq!(status.access, GithubAccessKind::None);
            },
        );
    }

    #[test]
    fn respects_hostname_flag() {
        with_stub(
            r#"#!/bin/sh
host=""
while [ $# -gt 0 ]; do
  if [ "$1" = "--hostname" ]; then
    shift
    host="$1"
  fi
  shift
done
if [ "$host" = "github.example.com" ]; then
  echo "enterprise-token"
  exit 0
fi
echo "wrong host $host" >&2
exit 1
"#,
            |_| {
                let resolved = resolve_token(None, "github.example.com").unwrap();
                assert_eq!(resolved.value, "enterprise-token");
                assert!(resolve_token(None, "github.com").is_none());
            },
        );
    }

    #[test]
    fn caches_gh_token_briefly() {
        with_stub(
            r#"#!/bin/sh
log="$(dirname "$0")/calls"
echo call >> "$log"
echo "cached-token"
"#,
            |dir| {
                assert_eq!(
                    resolve_token(None, "github.com").unwrap().value,
                    "cached-token"
                );
                assert_eq!(
                    resolve_token(None, "github.com").unwrap().value,
                    "cached-token"
                );
                let calls = fs::read_to_string(dir.join("calls")).unwrap();
                assert_eq!(calls.lines().count(), 1);
                expire_gh_cache_for_test("github.com");
                assert_eq!(
                    resolve_token(None, "github.com").unwrap().value,
                    "cached-token"
                );
                let calls = fs::read_to_string(dir.join("calls")).unwrap();
                assert_eq!(calls.lines().count(), 2);
            },
        );
    }

    #[test]
    fn refresh_rereads_gh_token() {
        with_stub(
            r#"#!/bin/sh
log="$(dirname "$0")/n"
n=0
if [ -f "$log" ]; then
  n=$(cat "$log")
fi
n=$((n+1))
echo "$n" > "$log"
echo "token-$n"
"#,
            |_| {
                assert_eq!(resolve_token(None, "github.com").unwrap().value, "token-1");
                let refreshed = refresh_gh_token("github.com").unwrap();
                assert_eq!(refreshed.value, "token-2");
            },
        );
    }

    #[test]
    fn github_host_defaults_and_parses() {
        assert_eq!(github_host_from_remote(None), "github.com");
        assert_eq!(
            github_host_from_remote(Some("git@github.example.com:acme/app.git")),
            "github.example.com"
        );
    }
}
