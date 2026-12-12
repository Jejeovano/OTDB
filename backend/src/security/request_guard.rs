use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, SocketAddr},
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::error::AppError;

/// Returns true if an IP address is IPv4 loopback, IPv6 loopback, or IPv4-mapped loopback.
pub fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6
                    .to_ipv4_mapped()
                    .map(|v4| v4.is_loopback())
                    .unwrap_or(false)
        }
    }
}

/// Returns true if the remote socket peer is on a loopback interface.
pub fn is_loopback_peer(addr: SocketAddr) -> bool {
    is_loopback_ip(addr.ip())
}

/// Extracts the normalized lowercase host portion (without port or IPv6 brackets) from a `Host` header.
pub fn extract_host_without_port(host_header: &str) -> Option<String> {
    let trimmed = host_header.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(rest) = trimmed.strip_prefix('[') {
        let end = rest.find(']')?;
        let inner = &rest[..end];
        if inner.is_empty() {
            return None;
        }
        return Some(inner.to_ascii_lowercase());
    }

    // If there is a single colon, treat the suffix as a port; multiple colons mean bare IPv6.
    let host = match trimmed.split_once(':') {
        Some((h, port)) if !port.contains(':') => h,
        _ => trimmed,
    };

    if host.is_empty() {
        None
    } else {
        Some(host.to_ascii_lowercase())
    }
}

/// Validates a `Host` header against the configured allowlist to prevent DNS rebinding.
pub fn host_allowed(host_header: Option<&str>, allowed_hosts: &[String]) -> bool {
    let Some(raw) = host_header else {
        return false;
    };
    let Some(host) = extract_host_without_port(raw) else {
        return false;
    };
    allowed_hosts.iter().any(|allowed| {
        let norm = allowed
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_ascii_lowercase();
        norm == host
    })
}

/// Validates the `Origin` header on state-changing requests (`POST`, `PUT`, `PATCH`, `DELETE`).
/// Requests without an `Origin` header (e.g. non-browser clients) are allowed.
pub fn origin_allowed(
    origin_header: Option<&str>,
    host_header: Option<&str>,
    allowed_origins: &[String],
) -> bool {
    let Some(raw_origin) = origin_header else {
        return true;
    };
    let origin = raw_origin.trim().trim_end_matches('/').to_ascii_lowercase();
    if origin.is_empty() || origin == "null" {
        return false;
    }

    if allowed_origins.iter().any(|allowed| {
        allowed
            .trim()
            .trim_end_matches('/')
            .eq_ignore_ascii_case(&origin)
    }) {
        return true;
    }

    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    if scheme != "http" && scheme != "https" {
        return false;
    }
    // Origin must not contain a path/query/fragment
    if authority.contains('/') || authority.contains('?') || authority.contains('#') {
        return false;
    }

    let Some(raw_host) = host_header else {
        return false;
    };
    let host = raw_host.trim().to_ascii_lowercase();
    if authority == host {
        return true;
    }

    // Handle default port omission (e.g. Origin "http://localhost" vs Host "localhost:80")
    match scheme {
        "http" => {
            host.strip_suffix(":80") == Some(authority)
                || authority.strip_suffix(":80") == Some(host.as_str())
        }
        "https" => {
            host.strip_suffix(":443") == Some(authority)
                || authority.strip_suffix(":443") == Some(host.as_str())
        }
        _ => false,
    }
}

/// Constant-time comparison for the process startup recovery code.
pub fn verify_recovery_code(expected: &str, provided: &str) -> bool {
    let a = expected.as_bytes();
    let b = provided.trim().as_bytes();
    if a.is_empty() || a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Per-IP sliding-window rate limiter for unlock attempts.
#[derive(Clone)]
pub struct UnlockRateLimiter {
    inner: Arc<Mutex<HashMap<IpAddr, VecDeque<Instant>>>>,
    max_attempts: usize,
    window: Duration,
}

impl UnlockRateLimiter {
    pub fn new(max_attempts: usize, window: Duration) -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
            max_attempts,
            window,
        }
    }

    pub fn default_limiter() -> Self {
        Self::new(10, Duration::from_secs(300))
    }

    /// Checks whether `ip` is within the sliding window quota and records the attempt.
    /// Returns `Err(retry_after_secs)` when the limit is exceeded.
    pub fn check_and_record(&self, ip: IpAddr) -> Result<(), u64> {
        let now = Instant::now();
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());

        // Periodically prune stale buckets if many distinct IPs have connected
        if map.len() > 1024 {
            map.retain(|_, q| {
                while let Some(&front) = q.front() {
                    if now.duration_since(front) >= self.window {
                        q.pop_front();
                    } else {
                        break;
                    }
                }
                !q.is_empty()
            });
        }

        let bucket = map.entry(ip).or_default();
        while let Some(&front) = bucket.front() {
            if now.duration_since(front) >= self.window {
                bucket.pop_front();
            } else {
                break;
            }
        }

        if bucket.len() >= self.max_attempts {
            let oldest = bucket.front().copied().unwrap_or(now);
            let elapsed = now.duration_since(oldest);
            let retry_after = self.window.saturating_sub(elapsed).as_secs().max(1);
            return Err(retry_after);
        }

        bucket.push_back(now);
        Ok(())
    }
}

/// Enforces canonical SQLite path restrictions:
/// - Always blocks paths inside `OTDB_DATA_DIR` (protects `otdb_meta.db`).
/// - Optionally restricts all SQLite paths to `OTDB_SQLITE_ROOT`.
#[derive(Debug, Clone)]
pub struct SqlitePathPolicy {
    data_dir: PathBuf,
    sqlite_root: Option<PathBuf>,
}

impl SqlitePathPolicy {
    pub fn new(data_dir: PathBuf, sqlite_root: Option<PathBuf>) -> Self {
        Self {
            data_dir,
            sqlite_root,
        }
    }

    pub fn validate(&self, raw_path: &str) -> Result<PathBuf, AppError> {
        let trimmed = raw_path.trim();
        if trimmed.is_empty() {
            return Err(AppError::Validation(
                "SQLite connections require 'sqlite_path'".into(),
            ));
        }
        if trimmed.contains('\0') {
            return Err(AppError::Validation(
                "SQLite path cannot contain NUL bytes".into(),
            ));
        }
        if trimmed.to_ascii_lowercase().starts_with("file:") {
            return Err(AppError::Validation(
                "SQLite URI syntax ('file:...') is not permitted; provide a filesystem path".into(),
            ));
        }

        let target = resolve_canonical_path(Path::new(trimmed))?;
        let canonical_data_dir = resolve_canonical_path(&self.data_dir)?;

        if target.starts_with(&canonical_data_dir) {
            return Err(AppError::Validation(
                "SQLite path cannot reside inside OTDB_DATA_DIR".into(),
            ));
        }

        if let Some(root) = &self.sqlite_root {
            let canonical_root = resolve_canonical_path(root)?;
            if !target.starts_with(&canonical_root) {
                return Err(AppError::Validation(
                    "SQLite path must reside inside the configured OTDB_SQLITE_ROOT directory"
                        .into(),
                ));
            }
        }

        Ok(target)
    }
}

/// Canonicalizes an existing path directly, or canonicalizes the longest existing ancestor
/// and appends remaining normalized components (resolving `..` safely).
fn resolve_canonical_path(path: &Path) -> Result<PathBuf, AppError> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| AppError::Internal(format!("failed to determine working directory: {e}")))?
            .join(path)
    };

    // Lexically normalize `.` and `..` before walking ancestors so `dir/../secret` resolves cleanly
    let mut normalized = PathBuf::new();
    for comp in abs.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }

    if normalized.exists() {
        let canonical = std::fs::canonicalize(&normalized).map_err(|e| {
            AppError::Validation(format!("failed to resolve path '{}': {e}", path.display()))
        })?;
        return Ok(strip_windows_verbatim_prefix(canonical));
    }

    // Walk up until we find an existing ancestor to canonicalize (resolving symlinks)
    let mut tail = Vec::new();
    let mut cursor = normalized.as_path();
    while !cursor.exists() {
        let Some(name) = cursor.file_name() else {
            break;
        };
        tail.push(name.to_os_string());
        let Some(parent) = cursor.parent() else {
            break;
        };
        cursor = parent;
    }

    let mut base = if cursor.exists() {
        let canonical = std::fs::canonicalize(cursor).map_err(|e| {
            AppError::Validation(format!("failed to resolve path '{}': {e}", path.display()))
        })?;
        strip_windows_verbatim_prefix(canonical)
    } else {
        normalized
    };

    for part in tail.into_iter().rev() {
        base.push(part);
    }

    Ok(base)
}

fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn loopback_detection_covers_v4_v6_and_mapped() {
        assert!(is_loopback_ip(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(is_loopback_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 1, 1))));
        assert!(is_loopback_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(is_loopback_ip(IpAddr::V6(
            Ipv4Addr::LOCALHOST.to_ipv6_mapped()
        )));
        assert!(!is_loopback_ip(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))));
        assert!(!is_loopback_ip(IpAddr::V6(
            Ipv4Addr::new(10, 0, 0, 1).to_ipv6_mapped()
        )));
    }

    #[test]
    fn host_allowlist_checks_with_and_without_ports() {
        let allowed = vec![
            "localhost".to_string(),
            "127.0.0.1".to_string(),
            "::1".to_string(),
            "otdb.internal".to_string(),
        ];
        assert!(host_allowed(Some("localhost:8080"), &allowed));
        assert!(host_allowed(Some("127.0.0.1:8080"), &allowed));
        assert!(host_allowed(Some("[::1]:8080"), &allowed));
        assert!(host_allowed(Some("OTDB.INTERNAL"), &allowed));
        assert!(!host_allowed(Some("attacker.example:8080"), &allowed));
        assert!(!host_allowed(None, &allowed));
        assert!(!host_allowed(Some(""), &allowed));
    }

    #[test]
    fn origin_allowlist_blocks_cross_origin_and_allows_same_or_configured() {
        let allowed = vec!["http://localhost:5173".to_string()];
        // Missing Origin (non-browser) allowed
        assert!(origin_allowed(None, Some("127.0.0.1:8080"), &allowed));
        // Same-origin match
        assert!(origin_allowed(
            Some("http://127.0.0.1:8080"),
            Some("127.0.0.1:8080"),
            &allowed
        ));
        // Configured dev origin
        assert!(origin_allowed(
            Some("http://localhost:5173"),
            Some("127.0.0.1:8080"),
            &allowed
        ));
        // Default port normalization
        assert!(origin_allowed(
            Some("http://localhost"),
            Some("localhost:80"),
            &allowed
        ));
        // Cross-origin attacker blocked
        assert!(!origin_allowed(
            Some("http://evil.example"),
            Some("127.0.0.1:8080"),
            &allowed
        ));
        assert!(!origin_allowed(
            Some("null"),
            Some("127.0.0.1:8080"),
            &allowed
        ));
    }

    #[test]
    fn recovery_code_constant_time_check() {
        assert!(verify_recovery_code("abcdef123456", "abcdef123456"));
        assert!(verify_recovery_code("abcdef123456", "  abcdef123456\n"));
        assert!(!verify_recovery_code("abcdef123456", "abcdef123457"));
        assert!(!verify_recovery_code("abcdef123456", "short"));
        assert!(!verify_recovery_code("", ""));
    }

    #[test]
    fn rate_limiter_blocks_after_max_attempts() {
        let limiter = UnlockRateLimiter::new(3, Duration::from_secs(60));
        let ip = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5));
        assert!(limiter.check_and_record(ip).is_ok());
        assert!(limiter.check_and_record(ip).is_ok());
        assert!(limiter.check_and_record(ip).is_ok());
        assert!(limiter.check_and_record(ip).is_err());

        // Other IP unaffected
        let other = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 6));
        assert!(limiter.check_and_record(other).is_ok());
    }

    #[test]
    fn sqlite_path_policy_blocks_data_dir_and_enforces_root() {
        let tmp = std::env::temp_dir().join(format!("otdb_policy_test_{}", uuid::Uuid::new_v4()));
        let data_dir = tmp.join("data");
        let allowed_root = tmp.join("dbs");
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::create_dir_all(&allowed_root).unwrap();

        let policy_no_root = SqlitePathPolicy::new(data_dir.clone(), None);
        // Direct path inside data_dir blocked
        assert!(policy_no_root
            .validate(data_dir.join("otdb_meta.db").to_str().unwrap())
            .is_err());
        // Traversal into data_dir blocked
        let traversal = allowed_root.join("..").join("data").join("otdb_meta.db");
        assert!(policy_no_root
            .validate(traversal.to_str().unwrap())
            .is_err());
        // URI syntax blocked
        assert!(policy_no_root.validate("file:/tmp/test.db").is_err());
        // Path outside data_dir allowed when no root configured
        assert!(policy_no_root
            .validate(allowed_root.join("app.db").to_str().unwrap())
            .is_ok());

        let policy_with_root = SqlitePathPolicy::new(data_dir.clone(), Some(allowed_root.clone()));
        assert!(policy_with_root
            .validate(allowed_root.join("app.db").to_str().unwrap())
            .is_ok());
        assert!(policy_with_root
            .validate(tmp.join("outside.db").to_str().unwrap())
            .is_err());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
