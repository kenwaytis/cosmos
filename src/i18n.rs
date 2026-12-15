//! Human-facing strings only. English source keys; typed protocol names, model
//! prompts, journal contents and JSON output never depend on this setting.
use std::collections::HashMap;
use std::sync::{
    LazyLock,
    atomic::{AtomicUsize, Ordering},
};
pub const LANGUAGES: [(&str, &str); 5] = [
    ("auto", "Automatic"),
    ("en", "English"),
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
    ("ja", "日本語"),
];
static CURRENT: AtomicUsize = AtomicUsize::new(0);
static TABLE: LazyLock<HashMap<&'static str, [&'static str; 4]>> = LazyLock::new(|| {
    let mut t = HashMap::new();
    for line in include_str!("locales.txt")
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let row: [&str; 4] = line
            .split('|')
            .collect::<Vec<_>>()
            .try_into()
            .expect("expected four translations");
        assert!(
            row.iter().all(|v| !v.is_empty()) && t.insert(row[0], row).is_none(),
            "bad translation: {line}"
        );
    }
    t
});
fn resolve(lang: &str) -> usize {
    let tag = lang.replace('_', "-").to_ascii_lowercase();
    match tag.split(['-', '.']).next().unwrap_or("") {
        "zh" | "yue" => {
            if !tag.contains("hans")
                && ["hant", "-tw", "-hk", "-mo", "yue"]
                    .iter()
                    .any(|s| tag.contains(s))
            {
                2
            } else {
                1
            }
        }
        "ja" => 3,
        _ => 0,
    }
}
pub fn set(lang: &str) -> &'static str {
    let index = if lang == "auto" || lang.is_empty() {
        resolve(&sys_locale::get_locale().unwrap_or_default())
    } else {
        resolve(lang)
    };
    CURRENT.store(index, Ordering::Relaxed);
    LANGUAGES[index + 1].0
}
pub fn tr(key: &str) -> &str {
    TABLE
        .get(key)
        .map_or(key, |row| row[CURRENT.load(Ordering::Relaxed)])
}
/// Translate clap fixed phrases only. Keep flags and argument values intact.
pub fn command_help(text: &str) -> String {
    let mut out = text.to_string();
    for key in [
        "Print this message or the help of the given subcommand(s)",
        "Print version",
        "Print help",
        "Usage:",
        "Arguments:",
        "Options:",
        "Commands:",
        "[default:",
        "[OPTIONS]",
        "[COMMAND]",
        "error:",
        "the following required arguments were not provided:",
        "unrecognized subcommand",
        "unexpected argument",
        "For more information, try '--help'.",
        "a similar subcommand exists:",
        "a similar argument exists:",
        "tip:",
        "invalid value",
        "possible values:",
        "but none was supplied",
        "a value is required for",
    ] {
        out = out.replace(key, tr(key));
    }
    if CURRENT.load(Ordering::Relaxed) != 0 {
        out = out.replace("' found\n", "'\n");
    }
    out
}
pub fn diagnostic(text: &str) -> String {
    if let Some(detail) = text.strip_prefix("Error: ") {
        return format!("{}: {}", tr("Error"), diagnostic(detail));
    }
    if TABLE.contains_key(text) {
        return tr(text).into();
    }
    if let Some(var) = text
        .strip_prefix("Set ")
        .and_then(|s| s.strip_suffix(" in the host environment, then restart the Cosmos host"))
    {
        return format!(
            "{}: {var}",
            tr("Set this environment variable and restart the host")
        );
    }
    let mut out = text.to_string();
    for key in [
        "stream interrupted before finish",
        "Sign in with OpenAI again",
        "Configure a DeepSeek API key on this host",
        "model missing; change model or reload configuration",
        "unknown session",
        "unknown model",
        "subscription_sharing_usage_limit_exceeded",
        "subscription_sharing_usage_unavailable",
        "subscription_sharing_user_not_eligible",
        "subscription_sharing_unsupported_capability",
        "subscription_sharing_user_unavailable",
        "invalid model URL",
        "model needs an HTTP(S) URL and id",
        "define at least one [[models]]",
        "extra must be a table",
        "tool schema must be an object",
        "invalid or duplicate extension",
        "invalid or duplicate host",
        "unsupported API",
        "invalid/duplicate model",
        "invalid extension",
        "invalid reply; check remote login banner and protocol version",
        "host exited",
        "remote binary must be a simple path",
        "Configuration changed on disk; reopen to avoid overwriting changes",
        "enter an existing absolute project directory or ~/path on this host",
        "Offline · request not sent",
        "Cannot connect over SSH; check the address, host key and key login",
        "Cannot deploy remote Host; check disk space and permissions",
        "Cannot start remote Host; check configuration and daemon.log",
        "Remote Host handshake failed; check the running Host and protocol version",
        "Cannot download Cosmos",
        "check local GitHub access",
        "Unsupported SSH platform (expected Linux x86_64/ARM64 or Windows x64); set hosts.binary for a manual installation",
        "Cannot start SSH bootstrap; check /bin/sh on Linux or Windows PowerShell on Windows",
        "Windows Cosmos directories must be private and not junctions",
        "Remote Host checksum mismatch; retry the transfer",
        "Host version or protocol mismatch; check execution permissions and build",
        "Remote COSMOS_HOME must be private and owned by the SSH user (0700)",
        "SSH connection closed",
        "Host transfer interrupted; check SSH and retry",
        "connection closed.",
        "Cannot verify remote protocol or work state",
        "Keeping current Host; no downgrade",
        "Host changed during update check; retry later",
        "Update failed; previous Host restored",
        "Host has pending work",
        "Another Host update is in progress",
        "Invalid remote management response",
        "Unexpected remote manager version",
        "Host unavailable; cannot verify work state",
        "Host management timed out",
        "Shutdown unconfirmed; reconnect to check status",
        "New Host already admitted; rollback unsafe",
        "Remote Host handshake timed out",
        "Unknown remote Host version",
        "SSH setup timed out",
        "Host transfer timed out",
        "Missing OAuth code",
    ] {
        if text.contains(key) {
            out = out.replace(key, tr(key));
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn script_precedence_and_complete_rows() {
        assert_eq!(resolve("zh_HK.UTF-8"), 2);
        assert_eq!(resolve("zh-Hans-TW"), 1);
        assert_eq!(resolve("zh-Hant"), 2);
        assert_eq!(resolve("ja_JP"), 3);
        assert_eq!(resolve("fr"), 0);
        assert!(TABLE.len() > 120);
    }
}
