use std::time::Duration;

pub(crate) const RELEASES_URL: &str =
    "https://github.com/arturoiafrate/ShortcutBuddy_R/releases/latest";
pub(crate) const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/arturoiafrate/ShortcutBuddy_R/releases/latest";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CheckResult {
    UpToDate,
    Available(String),
}

// A repository without a published release answers 404: treat it as aligned
// with the latest release instead of reporting a missing release.
fn status_error(status: u16) -> Result<CheckResult, ()> {
    if status == 404 {
        Ok(CheckResult::UpToDate)
    } else {
        Err(())
    }
}

fn version_parts(value: &str) -> Option<(u64, u64, u64)> {
    let value = value.strip_prefix('v').unwrap_or(value);
    let mut parts = value.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some((major, minor, patch))
}

pub(crate) fn parse_latest_release(body: &str, current_version: &str) -> Result<CheckResult, ()> {
    let value: serde_json::Value = serde_json::from_str(body).map_err(|_| ())?;
    let tag = value["tag_name"].as_str().ok_or(())?;
    let latest = version_parts(tag).ok_or(())?;
    let current = version_parts(current_version).ok_or(())?;
    if latest > current {
        Ok(CheckResult::Available(tag.to_owned()))
    } else {
        Ok(CheckResult::UpToDate)
    }
}

#[cfg(windows)]
fn http_agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::config::Config::builder()
            .https_only(true)
            .timeout_global(Some(Duration::from_secs(8)))
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .new_agent()
    })
}

#[cfg(windows)]
pub(crate) fn check_latest_release() -> Result<CheckResult, ()> {
    let agent = http_agent();
    let mut response = match agent
        .get(LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "ShortcutBuddy")
        .call()
    {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(status)) => return status_error(status),
        Err(_) => return Err(()),
    };
    let body = response
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_string()
        .map_err(|_| ())?;
    parse_latest_release(&body, env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_release_is_compared_to_the_installed_version() {
        assert_eq!(
            parse_latest_release(r#"{"tag_name":"v1.2.4"}"#, "1.2.3"),
            Ok(CheckResult::Available("v1.2.4".into()))
        );
        assert_eq!(
            parse_latest_release(r#"{"tag_name":"1.2.3"}"#, "1.2.3"),
            Ok(CheckResult::UpToDate)
        );
        assert_eq!(
            parse_latest_release(r#"{"tag_name":"v1.2.2"}"#, "1.2.3"),
            Ok(CheckResult::UpToDate)
        );
    }

    #[test]
    fn malformed_release_data_is_rejected() {
        assert_eq!(parse_latest_release("not json", "1.2.3"), Err(()));
        assert_eq!(
            parse_latest_release(r#"{"tag_name":"next"}"#, "1.2.3"),
            Err(())
        );
        assert_eq!(
            parse_latest_release(r#"{"name":"v2.0.0"}"#, "1.2.3"),
            Err(())
        );
    }

    #[test]
    fn missing_latest_release_is_not_a_network_failure() {
        assert_eq!(status_error(404), Ok(CheckResult::UpToDate));
        assert_eq!(status_error(403), Err(()));
        assert_eq!(status_error(500), Err(()));
    }
}
