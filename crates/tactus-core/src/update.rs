use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tactus_api::error::{Error, Result};
use tactus_api::json::Json;

pub const REPOSITORY: &str = "25k1/tactus";
pub const ASSET: &str = "tactus.exe";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notes {
    pub version: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// The notes of every release newer than the running one, newest first.
    pub notes: Vec<Notes>,
    pub url: String,
    pub digest: Option<String>,
    pub page: String,
}

/// The numeric part, then whether it is a final release, which ranks above its own pre-releases.
fn rank(version: &str) -> (Vec<u64>, bool) {
    let version = version.trim().trim_start_matches(['v', 'V']);
    let core = version.split(['-', '+']).next().unwrap_or_default();
    (core.split('.').map_while(|part| part.parse().ok()).collect(), !version.contains('-'))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (candidate, current) = (rank(candidate), rank(current));
    !candidate.0.is_empty() && candidate > current
}

fn version_of(value: &Value) -> &str {
    value.text("tag_name").trim_start_matches(['v', 'V'])
}

fn parse_release(value: &Value) -> Option<Release> {
    let asset = value.list("assets").iter().find(|asset| asset.text("name").eq_ignore_ascii_case(ASSET))?;
    let digest = asset.text("digest").strip_prefix("sha256:").map(str::to_ascii_lowercase);
    Some(Release {
        version: version_of(value).to_owned(),
        notes: Vec::new(),
        url: asset.text("browser_download_url").to_owned(),
        digest,
        page: value.text("html_url").to_owned(),
    })
}

/// The newest installable release above `current`, carrying the notes of every release it skips.
/// Pre-releases are offered only to someone already running one.
pub fn newest(releases: &[Value], current: &str) -> Option<Release> {
    let wants_previews = current.contains('-');
    let mut newer: Vec<&Value> = releases
        .iter()
        .filter(|release| !release.flag("draft") && (wants_previews || !release.flag("prerelease")))
        .filter(|release| is_newer(version_of(release), current))
        .collect();
    newer.sort_by_key(|release| std::cmp::Reverse(rank(version_of(release))));
    let position = newer.iter().position(|release| parse_release(release).is_some())?;
    let mut release = parse_release(newer[position])?;
    release.notes = newer[position..]
        .iter()
        .map(|skipped| Notes { version: version_of(skipped).to_owned(), text: skipped.text("body").to_owned() })
        .collect();
    Some(release)
}

pub fn latest() -> Result<Option<Release>> {
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=50");
    tactus_net::block_on(async {
        let response = tactus_net::client().get(url).header("Accept", "application/vnd.github+json").send().await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let releases: Vec<Value> = response.error_for_status()?.json().await?;
        Ok::<_, Error>(newest(&releases, CURRENT))
    })
}

/// Release notes as plain lines for a text box: Markdown marks removed, links reduced to their text, and
/// headings passed through `heading` so known ones can be translated.
pub fn plain_text(markdown: &str, heading: impl Fn(&str) -> Option<String>) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in markdown.lines() {
        let line = line.trim_end();
        let text = if let Some(title) = line.trim_start_matches('#').strip_prefix(' ').filter(|_| line.starts_with('#'))
        {
            let title = inline(title.trim());
            heading(&title).unwrap_or(title)
        } else if let Some(item) = line.trim_start().strip_prefix("- ").or_else(|| line.trim_start().strip_prefix("* "))
        {
            inline(item)
        } else {
            inline(line)
        };
        if !(text.is_empty() && lines.last().is_none_or(String::is_empty)) {
            lines.push(text);
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

fn inline(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        let (before, link) = rest.split_at(start);
        plain.push_str(before);
        let parsed = link
            .find(']')
            .filter(|&close| link[close..].starts_with("]("))
            .and_then(|close| link[close..].find(')').map(|end| (close, close + end)));
        if let Some((close, end)) = parsed {
            plain.push_str(&link[1..close]);
            rest = &link[end + 1..];
        } else {
            plain.push('[');
            rest = &link[1..];
        }
    }
    plain.push_str(rest);
    plain.replace("**", "").replace('`', "")
}

pub fn verify(data: &[u8], digest: Option<&str>) -> Result<()> {
    match digest {
        Some(expected) if tactus_api::hex::encode(&Sha256::digest(data)) != expected => {
            Err(Error::Api("the downloaded update does not match its checksum".into()))
        }
        _ => Ok(()),
    }
}

fn sibling(executable: &Path, extension: &str) -> PathBuf {
    executable.with_extension(extension)
}

pub fn replace(executable: &Path, data: &[u8]) -> Result<()> {
    let (fresh, old) = (sibling(executable, "exe.new"), sibling(executable, "exe.old"));
    std::fs::write(&fresh, data)?;
    let _ = std::fs::remove_file(&old);
    std::fs::rename(executable, &old)?;
    if let Err(error) = std::fs::rename(&fresh, executable) {
        let _ = std::fs::rename(&old, executable);
        return Err(error.into());
    }
    Ok(())
}

pub fn install(release: &Release) -> Result<PathBuf> {
    let data = tactus_net::block_on(async {
        let response = tactus_net::client().get(&release.url).send().await?.error_for_status()?;
        Ok::<_, Error>(response.bytes().await?.to_vec())
    })?;
    verify(&data, release.digest.as_deref())?;
    let executable = std::env::current_exe()?;
    replace(&executable, &data)?;
    Ok(executable)
}

pub fn cleanup() {
    if let Ok(executable) = std::env::current_exe() {
        let _ = std::fs::remove_file(sibling(&executable, "exe.old"));
        let _ = std::fs::remove_file(sibling(&executable, "exe.new"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("nightly", "0.1.0"));
        assert!(is_newer("0.5.0", "0.5.0-beta.1"));
        assert!(!is_newer("0.5.0-beta.1", "0.5.0"));
        assert!(is_newer("0.5.0-beta.1", "0.4.9"));
    }

    proptest::proptest! {
        #[test]
        fn newer_is_a_strict_order(a in "[0-9]{1,3}(\\.[0-9]{1,3}){0,3}", b in "[0-9]{1,3}(\\.[0-9]{1,3}){0,3}") {
            proptest::prop_assert!(!is_newer(&a, &a));
            proptest::prop_assert!(!(is_newer(&a, &b) && is_newer(&b, &a)));
            proptest::prop_assert_eq!(is_newer(&format!("v{a}"), &b), is_newer(&a, &b));
        }
    }

    #[test]
    fn parses_the_release_asset() {
        let value = json!({
            "tag_name": "v0.2.0",
            "body": "Notes",
            "html_url": "https://github.com/25k1/tactus/releases/tag/v0.2.0",
            "assets": [
                { "name": "tactus-v0.2.0-windows-x64.zip", "browser_download_url": "zip" },
                { "name": "tactus.exe", "browser_download_url": "exe", "digest": "sha256:ABC" }
            ]
        });
        let release = parse_release(&value).unwrap();
        assert_eq!((release.version.as_str(), release.url.as_str()), ("0.2.0", "exe"));
        assert_eq!(release.digest.as_deref(), Some("abc"));
        assert!(parse_release(&json!({ "tag_name": "v1", "assets": [] })).is_none());
    }

    fn release(tag: &str, body: &str, installable: bool) -> Value {
        let assets =
            if installable { json!([{ "name": "tactus.exe", "browser_download_url": tag }]) } else { json!([]) };
        json!({ "tag_name": tag, "body": body, "prerelease": tag.contains('-'), "assets": assets })
    }

    #[test]
    fn offers_the_newest_release_with_the_notes_it_skips() {
        let releases = [
            release("v0.6.0", "Six, still building", false),
            release("v0.5.0-beta.1", "Preview", true),
            release("v0.3.0", "Three", true),
            release("v0.5.0", "Five", true),
            release("v0.4.0", "Four", true),
            json!({ "tag_name": "v0.9.0", "draft": true, "assets": [{ "name": "tactus.exe" }] }),
        ];
        let offered = newest(&releases, "0.3.0").unwrap();
        assert_eq!((offered.version.as_str(), offered.url.as_str()), ("0.5.0", "v0.5.0"));
        let notes: Vec<(&str, &str)> =
            offered.notes.iter().map(|notes| (notes.version.as_str(), notes.text.as_str())).collect();
        assert_eq!(notes, [("0.5.0", "Five"), ("0.4.0", "Four")]);
        assert!(newest(&releases, "0.5.0").is_none());
        assert_eq!(newest(&releases, "0.4.0-beta.1").map(|release| release.version), Some("0.5.0".into()));
    }

    #[test]
    fn turns_markdown_notes_into_plain_lines() {
        let markdown = "### App\n\n#### Added\n\n- **FM radio** in `Ctrl+Shift+Q`\n- See [the docs](https://example.com) [here] and [a] [b](c)\n\n\n\
            #### Unknown\n\n* Star item\n\n**Full changelog**: https://example.com/compare\n\n";
        let translate = |heading: &str| (heading == "Added").then(|| "Добавлено".to_owned());
        assert_eq!(
            plain_text(markdown, translate),
            "App\n\nДобавлено\n\nFM radio in Ctrl+Shift+Q\nSee the docs [here] and [a] b\n\nUnknown\n\nStar item\n\n\
             Full changelog: https://example.com/compare"
        );
        assert_eq!(plain_text("#hashtag and #1", |_| None), "#hashtag and #1");
        assert_eq!(plain_text("\n\n", |_| None), "");
    }

    #[test]
    fn verifies_checksums() {
        let digest = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert!(verify(b"hello", Some(digest)).is_ok());
        assert!(verify(b"hullo", Some(digest)).is_err());
        assert!(verify(b"anything", None).is_ok());
    }

    #[test]
    fn replaces_the_executable_and_keeps_the_old_one() {
        let folder = std::env::temp_dir().join(format!("tactus-update-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let executable = folder.join("tactus.exe");
        std::fs::write(&executable, b"old").unwrap();
        replace(&executable, b"new").unwrap();
        assert_eq!(std::fs::read(&executable).unwrap(), b"new");
        assert_eq!(std::fs::read(folder.join("tactus.exe.old")).unwrap(), b"old");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
