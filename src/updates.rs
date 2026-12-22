//! Tells the user about a newer release of the plugin and installs it at the
//! press of a button. Macro Deck only updates plugins from its Store; this is
//! for as long as the plugin is not in there, and has to go when it is.
//!
//! The newer version shows as an issue on the plugin's page. Its button
//! downloads the package, checks it and opens it, which makes Macro Deck ask
//! the user to install it: a plugin cannot install anything itself.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail, ensure};
use crossbeam_channel::{Receiver, RecvTimeoutError, bounded};
use macrodeck_lib::prelude::*;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tracing::{debug, info, warn};

use crate::background::spawn;
use crate::user_file;

const REPOSITORY: &str = "VeeLume/macrodeck-starcitizen";
/// The setup's field that turns the check off.
pub const CHECK: &str = "check_updates";
const ISSUE: &str = "update";

/// How often the settings and the time are looked at.
const TICK: Duration = Duration::from_secs(30);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// After a check that failed, for example without a network.
const RETRY: Duration = Duration::from_secs(60 * 60);
/// How long a press waits for the download. Macro Deck gives it 30 seconds;
/// a longer download goes on without it.
const PRESS: Duration = Duration::from_secs(20);
/// Ten times what the package has now.
const MAX_PACKAGE: u64 = 64 * 1024 * 1024;

/// A newer release.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Release {
    version: Version,
    /// `None` when the release has no package this plugin can check.
    package: Option<Package>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Package {
    name: String,
    url: String,
    /// In lowercase hex, as GitHub gives it.
    sha256: String,
}

#[derive(Default)]
struct Data {
    /// `None` until the settings are read: nothing is asked before that.
    enabled: Option<bool>,
    newer: Option<Release>,
    /// The version the user was last told about.
    told: Option<Version>,
}

#[derive(Default)]
pub struct Updates {
    data: Mutex<Data>,
    installing: AtomicBool,
    /// Where `told` is kept.
    file: Option<PathBuf>,
}

impl Updates {
    /// Nothing found yet, with what was last saved to `file`.
    pub fn load(file: Option<PathBuf>) -> Self {
        let told = file
            .as_deref()
            .and_then(user_file::read::<String>)
            .and_then(|version| version.parse().ok());
        Self {
            data: Mutex::new(Data {
                told,
                ..Data::default()
            }),
            installing: AtomicBool::new(false),
            file,
        }
    }

    fn data(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn enabled(&self) -> bool {
        self.data().enabled == Some(true)
    }

    /// The newer release, unless the user does not want to know.
    fn newer(&self) -> Option<Release> {
        let data = self.data();
        data.newer.clone().filter(|_| data.enabled == Some(true))
    }

    /// The newer version, if the user was not told about it yet.
    fn untold(&self) -> Option<Version> {
        let version = self.newer()?.version;
        (self.data().told.as_ref() != Some(&version)).then_some(version)
    }

    fn set_told(&self, version: Version) {
        if let Some(file) = &self.file
            && let Err(e) = user_file::write(file, &version.to_string())
        {
            warn!("the version told about is not remembered: {e}");
        }
        self.data().told = Some(version);
    }
}

/// The last step of the setup.
pub fn setup_step(id: &str) -> FlowStep {
    FlowStep::new(id)
        .title("Updates of this plugin")
        .description(
            "Once a day the plugin can ask GitHub for a newer version of itself. It only tells \
             you about one. You decide when to install it.",
        )
        .field(Param::toggle(CHECK, "Look for updates").default_value(true))
}

/// Read whether to look for updates, on a thread of its own.
pub fn spawn_load_settings(cx: &Context) {
    spawn(cx, "sc-update-settings", |cx| {
        let Some(updates) = cx.try_ext::<Updates>() else {
            return;
        };
        match read_enabled(cx) {
            Ok(enabled) => updates.data().enabled = Some(enabled),
            Err(e) => warn!("update setting not read: {e}"),
        }
    });
}

fn read_enabled(cx: &Context) -> anyhow::Result<bool> {
    let md = cx.md();
    let Some(entry) = md.config_entries()?.into_iter().next() else {
        return Ok(true);
    };
    Ok(is_on(md.config_string(&entry.id, CHECK)?.as_deref()))
}

/// A setup from before the setting has no value: that is the default, on.
fn is_on(stored: Option<&str>) -> bool {
    !stored.is_some_and(|value| value.eq_ignore_ascii_case("false"))
}

/// Looks for a newer release at the start and once a day.
pub struct UpdateCheck;

impl AdapterStatic for UpdateCheck {
    const NAME: &'static str = "starcitizen.update-check";
}

impl Adapter for UpdateCheck {
    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn policy(&self) -> StartPolicy {
        StartPolicy::Eager
    }

    fn topics(&self) -> &'static [&'static str] {
        &[]
    }

    fn start(
        &self,
        cx: &Context,
        _bus: Arc<dyn Bus>,
        _inbox: Receiver<Arc<ErasedTopic>>,
    ) -> AdapterResult {
        let (stop_tx, stop_rx) = bounded::<()>(1);
        let cx = cx.clone();
        let join = std::thread::Builder::new()
            .name("sc-update-check".into())
            .spawn(move || {
                let mut due = Instant::now();
                while let Err(RecvTimeoutError::Timeout) = stop_rx.recv_timeout(TICK) {
                    let Some(updates) = cx.try_ext::<Updates>() else {
                        break;
                    };
                    if updates.enabled() && Instant::now() >= due {
                        due = Instant::now() + check(&updates);
                    }
                    tell(&cx, &updates);
                }
            })
            .map_err(|e| AdapterError::Init(format!("update check thread: {e}")))?;
        Ok(AdapterHandle::from_crossbeam(join, stop_tx))
    }
}

/// Ask GitHub once. Returns how long to wait before the next time.
fn check(updates: &Updates) -> Duration {
    match latest() {
        Ok(newer) => {
            match &newer {
                Some(release) => info!(version = %release.version, "a newer version is out"),
                None => debug!("this is the newest version"),
            }
            updates.data().newer = newer;
            DAY
        }
        Err(e) => {
            debug!("not looked for updates: {e:#}");
            RETRY
        }
    }
}

/// Tell the user once about each version. Without a session it is tried
/// again at the next tick.
fn tell(cx: &Context, updates: &Updates) {
    let Some(version) = updates.untold() else {
        return;
    };
    let message = format!(
        "Version {version} is available. Install it from the plugin's page under Integrations."
    );
    match cx.md().notify("Star Citizen", message) {
        Ok(()) => updates.set_told(version),
        Err(e) => debug!("not notified: {}", e.message),
    }
}

fn agent(timeout: Duration) -> anyhow::Result<ureq::Agent> {
    // Windows' own TLS, with the certificates Windows trusts.
    let tls = native_tls::TlsConnector::new()?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .https_only(true)
        .timeout(timeout)
        .user_agent(concat!(
            env!("CARGO_PKG_NAME"),
            "/",
            env!("CARGO_PKG_VERSION")
        ))
        .build())
}

/// The newest release, if it is newer than this one. GitHub leaves drafts and
/// prereleases out.
fn latest() -> anyhow::Result<Option<Release>> {
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases/latest");
    let answer: GitHubRelease = agent(Duration::from_secs(30))?
        .get(&url)
        .set("Accept", "application/vnd.github+json")
        .call()?
        .into_json()?;
    newer(answer, &env!("CARGO_PKG_VERSION").parse()?)
}

/// What the plugin reads of GitHub's answer.
#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    /// `sha256:<hex>`.
    #[serde(default)]
    digest: Option<String>,
}

fn newer(release: GitHubRelease, current: &Version) -> anyhow::Result<Option<Release>> {
    let tag = &release.tag_name;
    let version: Version = tag
        .trim_start_matches('v')
        .parse()
        .with_context(|| format!("the release {tag} is no version"))?;
    if version <= *current {
        return Ok(None);
    }
    let name = format!("{}-{version}.macroDeckPlugin", crate::PLUGIN_ID);
    let package = release.assets.into_iter().find_map(|asset| {
        let sha256 = asset.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
        (asset.name == name).then_some(Package {
            name: asset.name,
            url: asset.browser_download_url,
            sha256,
        })
    });
    Ok(Some(Release { version, package }))
}

pub struct UpdateIssue;

impl IssueProvider for UpdateIssue {
    fn issues(&self, cx: &Context) -> Vec<Issue> {
        let newer = cx.try_ext::<Updates>().and_then(|updates| updates.newer());
        newer.iter().map(issue).collect()
    }

    fn resolve(&self, cx: &Context, _issue_id: &str) -> IssueResolution {
        install(cx)
    }
}

fn issue(release: &Release) -> Issue {
    let version = &release.version;
    let current = env!("CARGO_PKG_VERSION");
    let issue = Issue::info(ISSUE, format!("Version {version} is available")).help_url(format!(
        "https://github.com/{REPOSITORY}/releases/tag/v{version}"
    ));
    if release.package.is_some() {
        issue
            .description(format!(
                "You have version {current}. The new one is downloaded from GitHub, and Macro \
                 Deck then asks you to confirm it. Your buttons and settings stay."
            ))
            .action("Install")
    } else {
        issue.description(format!(
            "You have version {current}. Download the new one from its release page."
        ))
    }
}

/// Download the newer release and hand it to Macro Deck.
fn install(cx: &Context) -> IssueResolution {
    let Some(updates) = cx.try_ext::<Updates>() else {
        return IssueResolution::failed("The update is not known any more.");
    };
    let Some(package) = updates.newer().and_then(|release| release.package) else {
        return IssueResolution::failed("The update is not known any more.");
    };
    if updates.installing.swap(true, Ordering::AcqRel) {
        return IssueResolution::done_with("The update is still being downloaded.");
    }
    // Without a buffer: the result goes to the press or, when that no longer
    // waits, back to the thread.
    let (tx, rx) = bounded::<Result<(), String>>(0);
    let of_thread = updates.clone();
    spawn(cx, "sc-update-install", move |cx| {
        let result = download_and_open(&package).map_err(|e| {
            warn!("update not installed: {e:#}");
            format!("The update could not be installed: {e}")
        });
        of_thread.installing.store(false, Ordering::Release);
        if let Err(unsent) = tx.send(result)
            && let Err(message) = unsent.into_inner()
            && let Err(e) = cx.md().notify("Star Citizen", message)
        {
            warn!("not notified: {}", e.message);
        }
    });
    match rx.recv_timeout(PRESS) {
        Ok(Ok(())) => IssueResolution::done_with("Confirm the update in Macro Deck."),
        Ok(Err(message)) => IssueResolution::failed(message),
        Err(RecvTimeoutError::Timeout) => IssueResolution::done_with(
            "The download takes a while. Macro Deck asks you to confirm the update once it is done.",
        ),
        Err(RecvTimeoutError::Disconnected) => {
            updates.installing.store(false, Ordering::Release);
            IssueResolution::failed("The update could not be installed.")
        }
    }
}

fn download_and_open(package: &Package) -> anyhow::Result<()> {
    let folder = std::env::temp_dir().join(format!("{}-update", crate::PLUGIN_ID));
    let file = save(package, &download(package)?, &folder)?;
    info!("opening {}", file.display());
    opener::open(&file).with_context(|| {
        format!(
            "Macro Deck did not open it. In Integrations, choose Add an integration and Install \
             from file, and pick {}",
            file.display()
        )
    })
}

fn download(package: &Package) -> anyhow::Result<Vec<u8>> {
    let from = format!("https://github.com/{REPOSITORY}/releases/download/");
    ensure!(
        package.url.starts_with(&from),
        "it is not in the plugin's own releases"
    );
    let mut bytes = Vec::new();
    agent(Duration::from_secs(10 * 60))?
        .get(&package.url)
        .call()
        .context("GitHub did not send it")?
        .into_reader()
        .take(MAX_PACKAGE + 1)
        .read_to_end(&mut bytes)
        .context("the download broke off")?;
    Ok(bytes)
}

/// Check the package and write it to `folder`, in place of an older one.
fn save(package: &Package, bytes: &[u8], folder: &Path) -> anyhow::Result<PathBuf> {
    let found: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if found != package.sha256 {
        bail!("the download is damaged");
    }
    if folder.exists() {
        std::fs::remove_dir_all(folder).context("the last download could not be removed")?;
    }
    std::fs::create_dir_all(folder).context("no folder for the download")?;
    let file = folder.join(&package.name);
    std::fs::write(&file, bytes).context("the download could not be saved")?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CURRENT: Version = Version::new(0, 1, 1);

    fn release(tag: &str, digest: Option<&str>) -> GitHubRelease {
        serde_json::from_value(serde_json::json!({
            "tag_name": tag,
            "html_url": "ignored",
            "assets": [
                { "name": "notes.txt", "browser_download_url": "x", "digest": null },
                {
                    "name": format!("icu.veelume.starcitizen-{}.macroDeckPlugin", tag.trim_start_matches('v')),
                    "browser_download_url": "https://example.com/p",
                    "digest": digest,
                },
            ],
        }))
        .unwrap()
    }

    #[test]
    fn only_a_newer_version_is_news() {
        for tag in ["v0.1.1", "v0.1.0", "v0.0.9"] {
            assert_eq!(newer(release(tag, None), &CURRENT).unwrap(), None, "{tag}");
        }
        for tag in ["v0.1.2", "v0.1.10", "v1.0.0"] {
            let found = newer(release(tag, Some("sha256:AB12")), &CURRENT).unwrap();
            let found = found.expect(tag);
            assert_eq!(format!("v{}", found.version), tag);
            assert_eq!(found.package.unwrap().sha256, "ab12");
        }
        assert!(newer(release("nightly", None), &CURRENT).is_err());
    }

    #[test]
    fn there_is_only_a_button_for_what_can_be_checked() {
        let with = |digest| newer(release("v0.2.0", digest), &CURRENT).unwrap().unwrap();
        assert!(with(Some("sha256:00")).package.is_some());
        for digest in [None, Some("md5:00")] {
            let release = with(digest);
            assert_eq!(release.package, None);
            assert_eq!(issue(&release).id(), ISSUE);
        }
    }

    #[test]
    fn a_damaged_download_is_not_kept() {
        let folder = std::env::temp_dir().join(format!("sc-update-{}", std::process::id()));
        let package = Package {
            name: "p.macroDeckPlugin".into(),
            url: String::new(),
            // Of "abc".
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        };
        assert!(save(&package, b"abd", &folder).is_err());
        assert!(!folder.exists());
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("older"), "").unwrap();
        let file = save(&package, b"abc", &folder).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"abc");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_package_from_elsewhere_is_not_downloaded() {
        let package = Package {
            name: String::new(),
            url: "https://github.com/VeeLume/other/releases/download/v1/p".into(),
            sha256: String::new(),
        };
        let error = download(&package).unwrap_err().to_string();
        assert!(error.contains("own releases"), "{error}");
    }

    #[test]
    fn each_version_is_told_once_and_only_when_wanted() {
        let dir = std::env::temp_dir().join(format!("sc-told-{}", std::process::id()));
        let file = dir.join("updates.json");
        let found = |updates: &Updates, version: Version| {
            updates.data().newer = Some(Release {
                version,
                package: None,
            });
        };
        let updates = Updates::load(Some(file.clone()));
        found(&updates, Version::new(0, 1, 2));
        assert_eq!(updates.untold(), None, "the settings are not read yet");
        updates.data().enabled = Some(true);
        updates.set_told(updates.untold().unwrap());
        assert_eq!(updates.untold(), None);
        assert!(updates.newer().is_some(), "the issue stays");

        let again = Updates::load(Some(file));
        again.data().enabled = Some(true);
        found(&again, Version::new(0, 1, 2));
        assert_eq!(again.untold(), None, "also after a restart");
        found(&again, Version::new(0, 1, 3));
        assert_eq!(again.untold(), Some(Version::new(0, 1, 3)));
        again.data().enabled = Some(false);
        assert_eq!((again.untold(), again.newer()), (None, None));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_a_clear_no_turns_it_off() {
        assert!(is_on(None) && is_on(Some("true")) && is_on(Some("True")));
        assert!(!is_on(Some("false")) && !is_on(Some("False")));
    }

    /// Asks GitHub for real: `cargo test the_latest_release -- --ignored`.
    #[test]
    #[ignore = "needs the network"]
    fn the_latest_release_can_be_installed() {
        let url = format!("https://api.github.com/repos/{REPOSITORY}/releases/latest");
        let answer = agent(TICK).unwrap().get(&url).call().unwrap();
        let release = newer(answer.into_json().unwrap(), &Version::new(0, 0, 1));
        let package = release.unwrap().unwrap().package.expect("a package");
        let folder = std::env::temp_dir().join(format!("sc-latest-{}", std::process::id()));
        let file = save(&package, &download(&package).unwrap(), &folder).unwrap();
        println!("{} is fine", file.display());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
