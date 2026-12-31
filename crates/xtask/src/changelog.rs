use crate::{Error, workspace_root};
use std::fmt::Write as _;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const CHANGELOG: &str = "CHANGELOG.md";
const REPOSITORY: &str = "https://github.com/25k1/tactus";
const HEADER: &str = "\
# Changelog

All notable changes to Tactus are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), \
and versions follow [Semantic Versioning](https://semver.org/).

Each release's notes are generated from its commits by `cargo xtask bump`; `cargo xtask changelog` previews the next one.
";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Product {
    App,
    Winamp,
}

impl Product {
    const ALL: [Product; 2] = [Product::App, Product::Winamp];

    fn title(self) -> &'static str {
        match self {
            Product::App => "App",
            Product::Winamp => "Winamp plugins",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Performance,
    Fixed,
    Added,
    Breaking,
}

impl Group {
    const ORDER: [Group; 4] = [Group::Breaking, Group::Added, Group::Fixed, Group::Performance];

    fn title(self) -> &'static str {
        match self {
            Group::Breaking => "Breaking changes",
            Group::Added => "Added",
            Group::Fixed => "Fixed",
            Group::Performance => "Performance",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Entry {
    product: Product,
    group: Group,
    text: String,
}

struct Header<'a> {
    kind: &'a str,
    scope: Option<&'a str>,
    breaking: bool,
    summary: &'a str,
}

fn header(subject: &str) -> Option<Header<'_>> {
    let (head, summary) = subject.split_once(": ")?;
    let (head, breaking) = head.strip_suffix('!').map_or((head, false), |head| (head, true));
    let (kind, scope) = match head.split_once('(') {
        Some((kind, scope)) => (kind, Some(scope.strip_suffix(')')?)),
        None => (head, None),
    };
    let valid = !kind.is_empty() && kind.bytes().all(|byte| byte.is_ascii_lowercase());
    valid.then_some(Header { kind, scope, breaking, summary: summary.trim() })
}

fn trailer<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    body.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim().eq_ignore_ascii_case(key).then(|| value.trim())
    })
}

fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_default(|first| first.to_uppercase().chain(characters).collect())
}

fn entry(subject: &str, body: &str) -> Option<Entry> {
    let header = header(subject)?;
    let note = trailer(body, "Changelog");
    if note.is_some_and(|note| note.eq_ignore_ascii_case("skip")) {
        return None;
    }
    let breaking_note = trailer(body, "BREAKING CHANGE").or_else(|| trailer(body, "BREAKING-CHANGE"));
    let group = if header.breaking || breaking_note.is_some() {
        Group::Breaking
    } else {
        match header.kind {
            "feat" => Group::Added,
            "fix" => Group::Fixed,
            "perf" => Group::Performance,
            _ => return None,
        }
    };
    let winamp = header.scope.is_some_and(|scope| scope.split(',').any(|scope| scope.trim().starts_with("winamp")));
    let text = if group == Group::Breaking { breaking_note.or(note) } else { note }.unwrap_or(header.summary);
    Some(Entry { product: if winamp { Product::Winamp } else { Product::App }, group, text: capitalized(text) })
}

/// Releases before Conventional Commits used plain subjects such as "Add a theme setting" or "Fix …".
fn legacy_entry(subject: &str) -> Option<Entry> {
    let subject = subject.trim();
    if subject.starts_with("CI ") || subject == "Initial commit" {
        return None;
    }
    let group = if subject.starts_with("Fix") { Group::Fixed } else { Group::Added };
    let product = if subject.contains("Winamp") { Product::Winamp } else { Product::App };
    Some(Entry { product, group, text: capitalized(subject) })
}

fn render(entries: &[Entry]) -> String {
    let mut text = String::new();
    for product in Product::ALL {
        if !entries.iter().any(|entry| entry.product == product) {
            continue;
        }
        let _ = write!(text, "### {}\n\n", product.title());
        for group in Group::ORDER {
            let items: Vec<&Entry> =
                entries.iter().filter(|entry| entry.product == product && entry.group == group).collect();
            if items.is_empty() {
                continue;
            }
            let _ = write!(text, "#### {}\n\n", group.title());
            for item in items {
                let _ = writeln!(text, "- {}", item.text);
            }
            text.push('\n');
        }
    }
    if text.is_empty() {
        text.push_str("No user-facing changes.\n\n");
    }
    text
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Version {
    major: u64,
    minor: u64,
    patch: u64,
}

impl Version {
    fn parse(text: &str) -> Option<Version> {
        let text = text.trim().trim_start_matches('v');
        let (core, pre) = text.split_once('-').map_or((text, None), |(core, pre)| (core, Some(pre)));
        let valid_pre = pre.is_none_or(|pre| {
            !pre.is_empty() && pre.bytes().all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte))
        });
        let mut numbers = core.split('.').map(|part| part.parse::<u64>().ok());
        let (Some(Some(major)), Some(Some(minor)), Some(Some(patch)), None) =
            (numbers.next(), numbers.next(), numbers.next(), numbers.next())
        else {
            return None;
        };
        valid_pre.then_some(Version { major, minor, patch })
    }

    /// Before 1.0 a breaking change only bumps the minor version, as Cargo treats 0.x minors as incompatible.
    fn next(self, change: Group) -> Version {
        let Version { major, minor, patch } = self;
        match change {
            Group::Breaking if major > 0 => Version { major: major + 1, minor: 0, patch: 0 },
            Group::Breaking | Group::Added => Version { major, minor: minor + 1, patch: 0 },
            Group::Fixed | Group::Performance => Version { major, minor, patch: patch + 1 },
        }
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

fn git(args: &[&str]) -> Result<String, Error> {
    let output = Command::new("git")
        .args(args)
        .current_dir(workspace_root())
        .output()
        .map_err(|source| Error::Io { what: "git".into(), source })?;
    if !output.status.success() {
        return Err(Error::Failed { what: format!("git {}", args.join(" ")), status: output.status });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn entries(range: &str) -> Result<Vec<Entry>, Error> {
    Ok(commits(range)?.into_iter().filter_map(|(subject, body)| entry(&subject, &body)).collect())
}

fn commits(range: &str) -> Result<Vec<(String, String)>, Error> {
    let log = git(&["log", "--no-merges", "--reverse", "--format=%s%x1f%b%x1e", range])?;
    Ok(log
        .split('\x1e')
        .filter_map(|commit| commit.trim_start().split_once('\x1f'))
        .map(|(subject, body)| (subject.to_owned(), body.to_owned()))
        .collect())
}

fn history_entries(range: &str) -> Result<Vec<Entry>, Error> {
    Ok(commits(range)?
        .into_iter()
        .filter_map(
            |(subject, body)| if header(&subject).is_some() { entry(&subject, &body) } else { legacy_entry(&subject) },
        )
        .collect())
}

fn range(previous: Option<&str>, end: &str) -> String {
    previous.map_or_else(|| end.to_owned(), |previous| format!("{previous}..{end}"))
}

fn link(version: &str, previous: Option<&str>, end: &str) -> String {
    match previous {
        Some(previous) => format!("[{version}]: {REPOSITORY}/compare/{previous}...{end}"),
        None => format!("[{version}]: {REPOSITORY}/releases/tag/{end}"),
    }
}

fn section(version: &str, date: &str, entries: &[Entry]) -> String {
    format!("## [{version}] - {date}\n\n{}", render(entries))
}

fn tags() -> Result<Vec<String>, Error> {
    Ok(git(&["tag", "--list", "v*", "--sort=-v:refname"])?.lines().map(str::to_owned).collect())
}

fn last_tag() -> Result<Option<String>, Error> {
    Ok(tags()?.into_iter().next())
}

fn today() -> String {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    civil_date(i64::try_from(seconds / 86_400).unwrap_or_default())
}

/// Days since 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's `civil_from_days`).
fn civil_date(days: i64) -> String {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn write_file(name: &str, text: &str) -> Result<(), Error> {
    let path = workspace_root().join(name);
    std::fs::write(&path, text).map_err(|source| Error::Io { what: path.display().to_string(), source })
}

fn is_link(line: &str) -> bool {
    line.starts_with('[') && line.contains("]: ")
}

/// Puts a new release section above the newest one and its link above the other links.
fn insert(changelog: &str, section: &str, link: &str) -> String {
    let (top, rest) = changelog.find("\n## [").map_or((changelog, ""), |at| changelog.split_at(at + 1));
    let (sections, links) = rest.find("\n[").map_or((rest, ""), |at| rest.split_at(at + 1));
    let top = if rest.is_empty() { format!("{}\n\n", top.trim_end()) } else { top.to_owned() };
    let separator = if sections.is_empty() || sections.ends_with("\n\n") { "" } else { "\n" };
    format!("{top}{section}{sections}{separator}{link}\n{links}")
}

/// The body of one release section, without its heading, followed by its compare link.
fn extract(changelog: &str, version: &str) -> Option<String> {
    let heading = format!("## [{version}]");
    let start = changelog.lines().position(|line| line.starts_with(&heading))?;
    let body: Vec<&str> =
        changelog.lines().skip(start + 1).take_while(|line| !line.starts_with("## [") && !is_link(line)).collect();
    let mut text = body.join("\n").trim().to_owned();
    let prefix = format!("[{version}]: ");
    if let Some(url) = changelog.lines().find_map(|line| line.strip_prefix(&prefix)) {
        let _ = write!(text, "\n\n**Full changelog**: {url}");
    }
    Some(text + "\n")
}

fn history() -> Result<String, Error> {
    let tags = tags()?;
    let mut sections = String::new();
    let mut links = String::new();
    for (index, tag) in tags.iter().enumerate() {
        let previous = tags.get(index + 1).map(String::as_str);
        let date = git(&["log", "-1", "--format=%cs", tag])?;
        let version = tag.trim_start_matches('v');
        let entries = history_entries(&range(previous, tag))?;
        if previous.is_none() && entries.is_empty() {
            let _ = write!(sections, "## [{version}] - {}\n\nFirst release.\n\n", date.trim());
        } else {
            sections.push_str(&section(version, date.trim(), &entries));
        }
        links.push_str(&link(version, previous, tag));
        links.push('\n');
    }
    Ok(format!("{HEADER}\n{sections}{links}"))
}

fn workspace_version(manifest: &str) -> Option<&str> {
    manifest.lines().find_map(|line| line.strip_prefix("version = \"")?.strip_suffix('"'))
}

fn suggestion(current: &str, entries: &[Entry]) -> Result<Version, Error> {
    let current = Version::parse(current).ok_or_else(|| Error::Release(format!("{current} is not a version")))?;
    let change = entries
        .iter()
        .map(|entry| entry.group)
        .max()
        .ok_or_else(|| Error::Release("there are no feat, fix or perf commits since the last release".into()))?;
    Ok(current.next(change))
}

fn preview() -> Result<(), Error> {
    let last = last_tag()?;
    let pending = entries(&range(last.as_deref(), "HEAD"))?;
    let manifest = read_file("Cargo.toml")?;
    let current = workspace_version(&manifest).unwrap_or("0.0.0");
    match suggestion(current, &pending) {
        Ok(next) => print!("{}", section(&next.to_string(), &today(), &pending)),
        Err(error) => println!("{error}"),
    }
    Ok(())
}

fn read_file(name: &str) -> Result<String, Error> {
    let path = workspace_root().join(name);
    std::fs::read_to_string(&path).map_err(|source| Error::Io { what: path.display().to_string(), source })
}

fn replace_version(text: &str, prefix: &str, from: &str, to: &str) -> String {
    text.replacen(&format!("{prefix}{from}"), &format!("{prefix}{to}"), 1)
}

fn ask(question: &str) -> Result<String, Error> {
    use std::io::Write as _;
    print!("{question}");
    std::io::stdout().flush().map_err(|source| Error::Io { what: "stdout".into(), source })?;
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).map_err(|source| Error::Io { what: "stdin".into(), source })?;
    Ok(answer.trim().to_owned())
}

fn bump(requested: Option<&str>, push: bool) -> Result<(), Error> {
    if !git(&["status", "--porcelain"])?.trim().is_empty() {
        return Err(Error::Release("commit or put aside your changes first".into()));
    }
    let last = last_tag()?;
    let pending = entries(&range(last.as_deref(), "HEAD"))?;
    let manifest = read_file("Cargo.toml")?;
    let current = workspace_version(&manifest)
        .ok_or_else(|| Error::Release("Cargo.toml has no workspace version".into()))?
        .to_owned();
    let version = match requested {
        Some(requested) => {
            Version::parse(requested).ok_or_else(|| Error::Release(format!("{requested} is not a version")))?;
            requested.trim_start_matches('v').to_owned()
        }
        None => suggestion(&current, &pending)?.to_string(),
    };
    let tag = format!("v{version}");
    if !ask(&format!("Release {tag} (now {current})? [y/N] "))?.eq_ignore_ascii_case("y") {
        return Err(Error::Release("cancelled".into()));
    }
    write_file("Cargo.toml", &replace_version(&manifest, "version = \"", &current, &version))?;
    crate::cargo(&["update".to_owned(), "--workspace".to_owned(), "--offline".to_owned()])?;
    let release_section = section(&version, &today(), &pending);
    let release_link = link(&version, last.as_deref(), &tag);
    write_file(CHANGELOG, &insert(&read_file(CHANGELOG)?, &release_section, &release_link))?;
    ask(&format!("Edit {CHANGELOG} now if you like, then press Enter to commit and tag {tag} (Ctrl+C stops). "))?;
    git(&["add", "Cargo.toml", "Cargo.lock", CHANGELOG])?;
    git(&["commit", "--quiet", "-m", &format!("chore(release): {tag}\n\nChangelog: skip")])?;
    git(&["tag", "--annotate", &tag, "-m", &format!("Tactus {tag}")])?;
    if push {
        git(&["push", "--atomic", "origin", "HEAD", &tag])?;
        println!("Pushed {tag}; CI builds and publishes the release.");
    } else {
        println!("Committed and tagged {tag}. Publish it with: git push --atomic origin HEAD {tag}");
    }
    Ok(())
}

pub(crate) fn changelog(args: &[String]) -> Result<(), Error> {
    match args {
        [] => preview(),
        [flag] if flag == "--history" => write_file(CHANGELOG, &history()?),
        [flag, version] if flag == "--section" => {
            let version = version.trim_start_matches('v');
            let text = extract(&read_file(CHANGELOG)?, version)
                .ok_or_else(|| Error::Release(format!("{CHANGELOG} has no section for {version}")))?;
            print!("{text}");
            Ok(())
        }
        _ => Err(Error::Usage),
    }
}

pub(crate) fn release(args: &[String]) -> Result<(), Error> {
    let push = args.iter().any(|arg| arg == "--push");
    match args.iter().filter(|arg| *arg != "--push").collect::<Vec<_>>().as_slice() {
        [] => bump(None, push),
        [version] if !version.starts_with('-') => bump(Some(version), push),
        _ => Err(Error::Usage),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(product: Product, group: Group, text: &str) -> Entry {
        Entry { product, group, text: text.to_owned() }
    }

    #[test]
    fn reads_conventional_commits() {
        assert_eq!(
            entry("feat(winamp): FM radio in the music browser", ""),
            Some(item(Product::Winamp, Group::Added, "FM radio in the music browser"))
        );
        assert_eq!(entry("fix: keep the queue", ""), Some(item(Product::App, Group::Fixed, "Keep the queue")));
        assert_eq!(
            entry("perf(ui): diff list rows", ""),
            Some(item(Product::App, Group::Performance, "Diff list rows"))
        );
        assert_eq!(entry("refactor(core): split Player", ""), None);
        assert_eq!(entry("try to fix Ynison", ""), None);
        assert_eq!(entry("Feat: shouting", ""), None);
    }

    #[test]
    fn trailers_replace_or_hide_the_subject() {
        let body = "Longer explanation.\n\nChangelog: Live FM stations of your region.\n";
        assert_eq!(entry("feat: fm", body).map(|entry| entry.text), Some("Live FM stations of your region.".into()));
        assert_eq!(entry("fix: internal thing", "changelog: skip"), None);
    }

    #[test]
    fn reads_plain_subjects_of_old_releases() {
        assert_eq!(legacy_entry("Add a theme setting"), Some(item(Product::App, Group::Added, "Add a theme setting")));
        assert_eq!(legacy_entry("Fix reporting plays"), Some(item(Product::App, Group::Fixed, "Fix reporting plays")));
        let winamp = legacy_entry("Add Yandex Music plugins for Winamp").map(|entry| entry.product);
        assert_eq!(winamp, Some(Product::Winamp));
        assert_eq!(legacy_entry("CI speedup build"), None);
        assert_eq!(legacy_entry("Initial commit"), None);
    }

    #[test]
    fn breaking_changes_come_from_the_mark_or_the_footer() {
        assert_eq!(entry("feat(settings)!: new format", ""), Some(item(Product::App, Group::Breaking, "New format")));
        let footer = "BREAKING CHANGE: old settings are reset";
        assert_eq!(
            entry("refactor: settings", footer),
            Some(item(Product::App, Group::Breaking, "Old settings are reset"))
        );
    }

    #[test]
    fn renders_products_and_groups_in_order() {
        let entries = [
            item(Product::Winamp, Group::Fixed, "W fix"),
            item(Product::App, Group::Fixed, "A fix"),
            item(Product::App, Group::Added, "A feature"),
            item(Product::App, Group::Breaking, "A break"),
        ];
        let expected = "### App\n\n#### Breaking changes\n\n- A break\n\n#### Added\n\n- A feature\n\n#### Fixed\n\n- A fix\n\n\
            ### Winamp plugins\n\n#### Fixed\n\n- W fix\n\n";
        assert_eq!(render(&entries), expected);
        assert_eq!(render(&[]), "No user-facing changes.\n\n");
    }

    #[test]
    fn suggests_the_next_version() {
        let version = |text| Version::parse(text).unwrap_or(Version { major: 99, minor: 99, patch: 99 });
        assert_eq!(version("0.3.0").next(Group::Breaking).to_string(), "0.4.0");
        assert_eq!(version("0.3.1").next(Group::Added).to_string(), "0.4.0");
        assert_eq!(version("0.3.1").next(Group::Fixed).to_string(), "0.3.2");
        assert_eq!(version("1.2.3").next(Group::Breaking).to_string(), "2.0.0");
        assert_eq!(version("1.2.3").next(Group::Performance).to_string(), "1.2.4");
        assert_eq!(Version::parse("v1.0.0-beta.1"), Some(Version { major: 1, minor: 0, patch: 0 }));
        for invalid in ["1.0", "1.0.0.0", "x.1.2", "1.0.0-", "1.0.0-b@d"] {
            assert_eq!(Version::parse(invalid), None, "{invalid}");
        }
        let pending = [item(Product::App, Group::Fixed, "a"), item(Product::Winamp, Group::Added, "b")];
        assert_eq!(suggestion("0.3.0", &pending).map(|version| version.to_string()).ok(), Some("0.4.0".into()));
        assert!(suggestion("0.3.0", &[]).is_err());
    }

    #[test]
    fn inserts_and_extracts_sections() {
        let changelog = "# Changelog\n\nIntro.\n\n## [0.1.0] - 2026-10-24\n\n### App\n\n#### Added\n\n- First\n\n\
            [0.1.0]: https://example.com/tag/v0.1.0\n";
        let section = "## [0.2.0] - 2026-12-31\n\n### App\n\n#### Fixed\n\n- Second\n\n";
        let updated = insert(changelog, section, "[0.2.0]: https://example.com/compare/v0.1.0...v0.2.0");
        assert_eq!(
            updated,
            "# Changelog\n\nIntro.\n\n## [0.2.0] - 2026-12-31\n\n### App\n\n#### Fixed\n\n- Second\n\n\
             ## [0.1.0] - 2026-10-24\n\n### App\n\n#### Added\n\n- First\n\n\
             [0.2.0]: https://example.com/compare/v0.1.0...v0.2.0\n[0.1.0]: https://example.com/tag/v0.1.0\n"
        );
        assert_eq!(
            extract(&updated, "0.2.0").as_deref(),
            Some(
                "### App\n\n#### Fixed\n\n- Second\n\n**Full changelog**: https://example.com/compare/v0.1.0...v0.2.0\n"
            )
        );
        assert_eq!(
            extract(&updated, "0.1.0").as_deref(),
            Some("### App\n\n#### Added\n\n- First\n\n**Full changelog**: https://example.com/tag/v0.1.0\n")
        );
        assert_eq!(extract(&updated, "0.3.0"), None);
        let first = insert("# Changelog\n\nIntro.\n", section, "[0.2.0]: x");
        assert_eq!(first, format!("# Changelog\n\nIntro.\n\n{section}[0.2.0]: x\n"));
    }

    #[test]
    fn converts_days_to_dates() {
        assert_eq!(civil_date(0), "1970-01-01");
        assert_eq!(civil_date(20_088), "2024-12-31");
        assert_eq!(civil_date(11_016), "2000-02-29");
    }
}
