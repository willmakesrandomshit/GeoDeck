use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

pub const APP_RELEASE_TAG: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub expected_sha256: Option<String>,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GithubAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub digest: Option<String>,
}

pub fn select_platform_asset_for<'a>(
    assets: &'a [GithubAsset],
    target_os: &str,
    target_arch: &str,
) -> Option<&'a GithubAsset> {
    let candidates: Vec<&GithubAsset> = assets
        .iter()
        .filter(|a| {
            let l = a.name.to_lowercase();
            !l.ends_with(".sha256") && l != "sha256sums.txt"
        })
        .collect();

    match target_os {
        "windows" if target_arch == "x86_64" => ["exe", "zip"].iter().find_map(|ext| {
            let suffix = format!("-windows-x64.{ext}");
            candidates
                .iter()
                .copied()
                .find(|a| a.name.starts_with("GeoDeck-") && a.name.ends_with(&suffix))
        }),
        "windows" => None,
        "macos" => {
            let arch_tok = if target_arch == "aarch64" || target_arch == "arm64" {
                "arm64"
            } else {
                "x64"
            };
            candidates
                .iter()
                .copied()
                .find(|a| {
                    let l = a.name.to_lowercase();
                    l.contains("macos") && l.contains(arch_tok)
                })
                .or_else(|| {
                    candidates.iter().copied().find(|a| {
                        let l = a.name.to_lowercase();
                        l.contains("macos") && l.contains("x86_64") && arch_tok == "x64"
                    })
                })
                .or_else(|| {
                    candidates
                        .iter()
                        .copied()
                        .find(|a| a.name.to_lowercase().contains("macos"))
                })
        }
        _ => candidates
            .iter()
            .copied()
            .find(|a| {
                let l = a.name.to_lowercase();
                l.contains("linux") && l.ends_with(".tar.gz")
            })
            .or_else(|| {
                candidates
                    .iter()
                    .copied()
                    .find(|a| a.name.to_lowercase().contains("linux"))
            }),
    }
}

pub fn current_app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn current_app_display_version() -> &'static str {
    APP_RELEASE_TAG
}

pub fn normalize_repo_slug(input: &str) -> Result<String, String> {
    let mut s = input.trim();
    for prefix in ["https://github.com/", "http://github.com/", "github.com/"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            break;
        }
    }
    let s = s.trim_matches('/');
    let s = s.strip_suffix(".git").unwrap_or(s).trim_matches('/');
    let mut parts = s.split('/');
    let owner = parts.next().unwrap_or("").trim();
    let repo = parts.next().unwrap_or("").trim();
    if owner.is_empty() || repo.is_empty() || parts.next().is_some() {
        return Err(
            "Invalid GitHub repository (expected owner/repo or https://github.com/owner/repo)"
                .into(),
        );
    }
    Ok(format!("{owner}/{repo}"))
}

pub fn parse_release_version(tag: &str) -> Result<Version, String> {
    let trimmed = tag.trim().trim_start_matches(['v', 'V']);
    for (prefix, pre_tag) in [
        ("Alpha-", "alpha.0"),
        ("alpha-", "alpha.0"),
        ("Beta-", "beta.0"),
        ("beta-", "beta.0"),
        ("RC-", "rc.0"),
        ("rc-", "rc.0"),
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let core = rest.trim_start_matches(['v', 'V']);
            let candidate = if core.contains('-') {
                core.to_string()
            } else {
                format!("{core}-{pre_tag}")
            };
            return Version::parse(&candidate)
                .map_err(|e| format!("Invalid release tag '{tag}': {e}"));
        }
    }
    Version::parse(trimmed).map_err(|e| format!("Invalid release tag '{tag}': {e}"))
}

fn is_legacy_geodesync_release(rel: &GithubRelease) -> bool {
    let name_lower = rel.name.trim().to_lowercase();
    let tag_lower = rel.tag_name.trim().to_lowercase();
    if name_lower.starts_with("geodesync") {
        return true;
    }
    let is_geodeck_prerelease_tag = tag_lower.starts_with("alpha-")
        || tag_lower.starts_with("beta-")
        || tag_lower.starts_with("rc-")
        || tag_lower.contains("geodeck");
    if !is_geodeck_prerelease_tag && name_lower.contains("geodesync") {
        return true;
    }
    false
}

fn latest_stable(releases: Vec<GithubRelease>) -> Option<(Version, GithubRelease)> {
    releases
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease && !is_legacy_geodesync_release(r))
        .filter_map(|r| {
            let version = parse_release_version(&r.tag_name).ok()?;
            version.pre.is_empty().then_some((version, r))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
}

fn valid_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn checksum_line(text: &str, name: &str, sidecar: bool) -> Result<String, String> {
    let mut found = None;
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (hash, file) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let file = file
            .trim_start()
            .strip_prefix('*')
            .unwrap_or(file.trim_start());
        if file != name && !(sidecar && file.is_empty()) {
            if sidecar {
                return Err("Wrong checksum filename".into());
            }
            continue;
        }
        if !valid_hash(hash) || found.is_some() {
            return Err("Invalid or duplicate checksum".into());
        }
        found = Some(hash.to_ascii_lowercase());
    }
    found.ok_or_else(|| "No matching checksum entry".into())
}

fn checksum_for(
    agent: &ureq::Agent,
    assets: &[GithubAsset],
    target: &GithubAsset,
) -> Result<Option<String>, String> {
    resolve_checksums(assets, target, |meta| {
        let mut text = String::new();
        agent
            .get(&meta.browser_download_url)
            .call()
            .map_err(|e| format!("Checksum request failed: {e}"))?
            .into_reader()
            .take(65537)
            .read_to_string(&mut text)
            .map_err(|e| format!("Checksum read failed: {e}"))?;
        if text.len() > 65536 {
            return Err("Checksum file too large".into());
        }
        Ok(text)
    })
}

fn resolve_checksums(
    assets: &[GithubAsset],
    target: &GithubAsset,
    fetch: impl Fn(&GithubAsset) -> Result<String, String>,
) -> Result<Option<String>, String> {
    let mut expected = match target.digest.as_deref() {
        None => None,
        Some(digest) => Some(
            digest
                .strip_prefix("sha256:")
                .filter(|h| valid_hash(h))
                .ok_or("Invalid GitHub SHA-256 digest")?
                .to_ascii_lowercase(),
        ),
    };
    let sidecar = format!("{}.sha256", target.name);
    for name in [sidecar.as_str(), "SHA256SUMS.txt"] {
        let mut matching = assets.iter().filter(|a| a.name == name);
        let Some(meta) = matching.next() else {
            continue;
        };
        if matching.next().is_some() {
            return Err("Duplicate checksum asset".into());
        }
        let text = fetch(meta)?;
        let hash = checksum_line(&text, &target.name, name == sidecar)?;
        if expected.as_ref().is_some_and(|v| v != &hash) {
            return Err("Release checksums disagree".into());
        }
        expected = Some(hash);
    }
    expected
        .map(Some)
        .ok_or_else(|| "Release has no SHA-256 checksum".into())
}

pub fn check_github_updates(repo: &str) -> Result<UpdateCheckResult, String> {
    let slug = normalize_repo_slug(repo)?;
    let url = format!("https://api.github.com/repos/{slug}/releases?per_page=100");
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(10))
        .build();

    let resp = agent
        .get(&url)
        .set(
            "User-Agent",
            &format!("GeoDeck/{}", current_app_display_version()),
        )
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Update check failed: {e}"))?;

    let releases: Vec<GithubRelease> = resp
        .into_json()
        .map_err(|e| format!("Failed to parse GitHub releases JSON: {e}"))?;

    let current_ver = parse_release_version(APP_RELEASE_TAG)?;
    let best = latest_stable(releases);

    let Some((latest_ver, rel)) = best else {
        return Ok(UpdateCheckResult {
            current_version: APP_RELEASE_TAG.into(),
            latest_version: APP_RELEASE_TAG.into(),
            update_available: false,
            release_url: format!("https://github.com/{slug}/releases"),
            release_notes: "No newer GeoDeck releases published yet.".into(),
            asset_name: None,
            asset_url: None,
            expected_sha256: None,
        });
    };

    let platform_asset =
        select_platform_asset_for(&rel.assets, std::env::consts::OS, std::env::consts::ARCH);

    let expected_sha256 = match platform_asset {
        Some(asset) if latest_ver > current_ver => checksum_for(&agent, &rel.assets, asset)?,
        _ => None,
    };

    Ok(UpdateCheckResult {
        current_version: APP_RELEASE_TAG.into(),
        latest_version: rel.tag_name.clone(),
        update_available: latest_ver > current_ver && platform_asset.is_some(),
        release_url: rel.html_url,
        release_notes: rel.body,
        asset_name: platform_asset.map(|a| a.name.clone()),
        asset_url: platform_asset.map(|a| a.browser_download_url.clone()),
        expected_sha256,
    })
}

pub fn download_and_verify_update(
    asset_url: &str,
    asset_name: &str,
    expected_sha256: Option<&str>,
) -> Result<PathBuf, String> {
    // Fail closed: never stage an update that cannot be verified.
    let Some(expected) = expected_sha256.filter(|s| !s.trim().is_empty()) else {
        return Err(
            "This release publishes no SHA-256 checksum; refusing to stage an unverified update."
                .into(),
        );
    };
    if !valid_hash(expected.trim()) {
        return Err("Invalid SHA-256 checksum".into());
    }
    let updates_dir = crate::core::config::config_dir().join("updates");
    fs::create_dir_all(&updates_dir).map_err(|e| format!("Create updates dir: {e}"))?;
    let safe_name: String = asset_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let dest = updates_dir.join(safe_name);

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(30))
        .build();
    let resp = agent
        .get(asset_url)
        .set(
            "User-Agent",
            &format!("GeoDeck/{}", current_app_display_version()),
        )
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;

    // Cap the download so a bad or hostile release cannot exhaust memory.
    const MAX_UPDATE_BYTES: u64 = 512 * 1024 * 1024;
    stage_verified(resp.into_reader(), dest, expected, MAX_UPDATE_BYTES)
}

fn stage_verified(
    input: impl Read,
    dest: PathBuf,
    expected: &str,
    limit: u64,
) -> Result<PathBuf, String> {
    let updates_dir = dest.parent().ok_or("Missing staging directory")?;
    let mut reader = input.take(limit.saturating_add(1));
    let tmp = updates_dir.join(format!("geodeck-{:032x}.part", rand::random::<u128>()));
    let mut file = fs::File::create_new(&tmp).map_err(|e| format!("Create staged update: {e}"))?;
    let result = (|| -> Result<(), String> {
        use std::io::Write;
        let mut hasher = Sha256::new();
        let mut buf = [0u8; 65536];
        let mut total = 0u64;
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| format!("Read update: {e}"))?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > limit {
                return Err("Update exceeds size limit".into());
            }
            hasher.update(&buf[..n]);
            file.write_all(&buf[..n])
                .map_err(|e| format!("Write update: {e}"))?;
        }
        if total == 0 || !format!("{:x}", hasher.finalize()).eq_ignore_ascii_case(expected.trim()) {
            return Err("Update SHA-256 mismatch or empty file".into());
        }
        file.sync_all().map_err(|e| format!("Flush update: {e}"))?;
        drop(file);
        fs::rename(&tmp, &dest).map_err(|e| format!("Finalize staged update: {e}"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map(|_| dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staging_rejects_invalid_data_without_replacing_valid_files() {
        let dir = std::env::temp_dir().join(format!("geodeck-{}", rand::random::<u128>()));
        fs::create_dir(&dir).unwrap();
        let dest = dir.join("app.exe");
        let hash = format!("{:x}", Sha256::digest(b"good"));
        stage_verified(&b"good"[..], dest.clone(), &hash, 4).unwrap();
        for bytes in [b"bad".as_slice(), b"", b"oversize"] {
            let digest = if bytes.len() == 3 {
                hash.clone()
            } else {
                format!("{:x}", Sha256::digest(bytes))
            };
            assert!(stage_verified(bytes, dest.clone(), &digest, 4).is_err());
            assert_eq!(fs::read(&dest).unwrap(), b"good");
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stable_channel_and_version_order() {
        let releases = serde_json::from_str(
            r#"[
            {"tag_name":"2.0.0","draft":true,"html_url":""},
            {"tag_name":"1.0.1","html_url":""},
            {"tag_name":"v3.0.1","name":"GeodeSync v3.0.1","html_url":""},
            {"tag_name":"Beta-1.1.0","html_url":""},
            {"tag_name":"1.2.0","prerelease":true,"html_url":""},
            {"tag_name":"invalid","html_url":""},
            {"tag_name":"1.0.0","html_url":""}
        ]"#,
        )
        .unwrap();
        let (v, _) = latest_stable(releases).unwrap();
        assert_eq!(v, Version::new(1, 0, 1));
        assert!(v > Version::new(1, 0, 0));
        assert!(v < Version::new(1, 0, 2));
        assert_eq!(current_app_version(), current_app_display_version());
    }

    #[test]
    fn checksum_must_identify_exact_asset() {
        let h = "A".repeat(64);
        let sums = format!("{h}  app.exe.zip\r\n{h} *app.exe\r\n");
        assert_eq!(
            checksum_line(&sums, "app.exe", false).unwrap(),
            h.to_lowercase()
        );
        assert!(checksum_line(&sums, "app", false).is_err());
        assert!(checksum_line(&sums.repeat(2), "app.exe", false).is_err());
        assert!(checksum_line(&format!("{h}  app.zip"), "app.exe", true).is_err());
        assert!(checksum_line("bad", "app.exe", true).is_err());
        assert!(checksum_line(&h, "app.exe", false).is_err());
        assert!(checksum_line(&h, "app.exe", true).is_ok());
    }

    #[test]
    fn independent_checksum_sources_must_agree() {
        let hash = "1".repeat(64);
        let mut target = GithubAsset {
            name: "app.exe".into(),
            browser_download_url: String::new(),
            digest: None,
        };
        let assets =
            ["unrelated.sha256", "app.exe.sha256", "SHA256SUMS.txt"].map(|name| GithubAsset {
                name: name.into(),
                ..target.clone()
            });
        assert!(resolve_checksums(&assets[..1], &target, |_| panic!()).is_err());
        target.digest = Some(format!("sha256:{hash}"));
        let value = resolve_checksums(&assets, &target, |asset| {
            assert_ne!(asset.name, "unrelated.sha256");
            Ok(format!("{hash}  app.exe"))
        })
        .unwrap();
        assert_eq!(value, Some(hash));
        assert!(resolve_checksums(&assets, &target, |_| Ok("2".repeat(64))).is_err());
    }

    #[test]
    fn windows_package_priority() {
        let assets =
            ["arm64.exe", "x64.zip", "x64.exe.sha256", "x64.exe"].map(|suffix| GithubAsset {
                name: format!("GeoDeck-1.0.1-windows-{suffix}"),
                browser_download_url: String::new(),
                digest: None,
            });
        assert_eq!(
            select_platform_asset_for(&assets, "windows", "x86_64")
                .unwrap()
                .name,
            assets[3].name
        );
        assert_eq!(
            select_platform_asset_for(&assets[..2], "windows", "x86_64")
                .unwrap()
                .name,
            assets[1].name
        );
        assert!(select_platform_asset_for(&assets, "windows", "aarch64").is_none());
    }
}
