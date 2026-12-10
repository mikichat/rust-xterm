//! "Is there a newer release?" check and update download for this program.
//!
//! No HTTP crate is used. The check and the download run Windows' built-in `curl.exe`
//! as a child process on a background thread. Only the fixed release API URL, download
//! URLs under this repository's releases and a generic User-Agent are used.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const REPO: &str = "mikichat/rust-xterm";
const RELEASE_API: &str = "https://api.github.com/repos/mikichat/rust-xterm/releases/latest";
/// Only asset URLs under this prefix are accepted.
const DOWNLOAD_PREFIX: &str = "https://github.com/mikichat/rust-xterm/releases/download/";
/// Redirects to the newest release's page; not limited like the API.
const LATEST_PAGE: &str = "https://github.com/mikichat/rust-xterm/releases/latest";
const TAG_PAGE_PREFIX: &str = "https://github.com/mikichat/rust-xterm/releases/tag/";
const ACCEPT_HEADER: &str = "Accept: application/vnd.github+json";
const USER_AGENT_HEADER: &str = "User-Agent: ShellStation-update-check";
/// Folder under %TEMP% where downloaded update files go.
const UPDATE_DIR_NAME: &str = "ShellStation-update";
/// Written by Inno Setup next to an installed copy; a portable copy does not have it.
const UNINSTALLER: &str = "unins000.exe";
/// A downloaded file this small is not a real program (e.g. an error page).
const MIN_DOWNLOAD_BYTES: u64 = 1024 * 1024;

/// CREATE_NO_WINDOW: the curl child process must not open a console window.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const ERR_FAILED: &str = "업데이트를 확인할 수 없습니다";
const ERR_NO_TAG: &str = "릴리스 정보를 읽을 수 없습니다";
const ERR_RATE_LIMIT: &str = "GitHub 요청 한도를 넘었습니다. 한 시간쯤 뒤에 다시 확인해 주세요";
const ERR_NOT_FOUND: &str = "릴리스를 찾을 수 없습니다 (저장소가 비공개이거나 릴리스가 없습니다)";
const ERR_NO_FILE: &str = "이 릴리스에는 받을 수 있는 파일이 없습니다";
const ERR_DOWNLOAD: &str = "업데이트 파일을 받을 수 없습니다";

/// The program's own version. A release build overrides it at compile time with the
/// `SHELLSTATION_VERSION` environment variable (release tags are v0.2.x while
/// Cargo.toml still says 0.1.0).
pub fn current_version() -> &'static str {
    option_env!("SHELLSTATION_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// A newer release found on GitHub.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Without the leading 'v', e.g. "0.2.12".
    pub version: String,
    /// The release page (html_url from GitHub).
    pub url: String,
    /// Direct download of the Inno Setup installer, when the release has it.
    pub setup_url: Option<String>,
    /// Direct download of the portable exe, when the release has it.
    pub portable_url: Option<String>,
}

/// Result of one check, as the app shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdateStatus {
    Newer(Release),
    UpToDate,
    /// Korean message for the user.
    Failed(String),
}

/// Result of one download, as the app shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum DownloadStatus {
    /// The downloaded file, inside the update folder under %TEMP%.
    Done(PathBuf),
    /// Korean message for the user.
    Failed(String),
}

/// Starts the check on a background thread; the result arrives on the receiver once.
/// Calls ctx.request_repaint() when done.
pub fn check_in_background(ctx: egui::Context) -> Receiver<UpdateStatus> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let status = check_now(current_version());
        // The receiver is gone if the window was closed first; that is not an error.
        let _ = tx.send(status);
        ctx.request_repaint();
    });
    rx
}

/// Runs curl and decides the status. Blocking; called only from the background thread.
fn check_now(current: &str) -> UpdateStatus {
    let from_api = match fetch_latest_json() {
        Ok(json) => status_from_json(&json, current),
        Err(detail) => UpdateStatus::Failed(format!("{ERR_FAILED}: {detail}")),
    };
    if !matches!(from_api, UpdateStatus::Failed(_)) {
        return from_api;
    }
    // The API answers only 60 anonymous requests an hour per address, and an
    // office address shared by many people runs out. The release page's
    // "latest" redirect has no such limit, so it is asked next.
    match fetch_latest_redirect() {
        Ok(url) => status_from_redirect(&url, current).unwrap_or(from_api),
        Err(_) => from_api,
    }
}

/// Where `https://github.com/<repo>/releases/latest` redirects to, e.g.
/// `https://github.com/<repo>/releases/tag/v0.2.17`. Err holds a short reason.
fn fetch_latest_redirect() -> Result<String, String> {
    let mut cmd = Command::new(curl_program());
    cmd.args([
        "-s",
        "-o",
        "NUL",
        "-w",
        "%{redirect_url}",
        "--max-time",
        "10",
        "-H",
        USER_AGENT_HEADER,
        LATEST_PAGE,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd
        .output()
        .map_err(|e| format!("curl을 실행할 수 없습니다 ({e})"))?;
    if !out.status.success() {
        return Err(exit_detail(out.status));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Reads the redirect of the "latest release" page. The downloads are named by
/// the fixed pattern build-installer.bat uploads. None when the redirect is not
/// a release tag of this repository.
pub(crate) fn status_from_redirect(url: &str, current: &str) -> Option<UpdateStatus> {
    let tag = url.trim().strip_prefix(TAG_PAGE_PREFIX)?;
    if tag.is_empty() || tag.contains('/') || parse_version(tag).is_none() {
        return None;
    }
    let version = tag.strip_prefix('v').unwrap_or(tag).to_string();
    if !is_newer(&version, current) {
        return Some(UpdateStatus::UpToDate);
    }
    let download = |kind: &str| Some(format!("{DOWNLOAD_PREFIX}{tag}/{}", asset_name(&version, kind)));
    Some(UpdateStatus::Newer(Release {
        setup_url: download("setup"),
        portable_url: download("portable"),
        url: url.trim().to_string(),
        version,
    }))
}

/// `C:\Windows\System32\curl.exe` when it exists, otherwise `curl.exe` from PATH.
fn curl_program() -> PathBuf {
    let windir = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let system = PathBuf::from(windir).join("System32").join("curl.exe");
    if system.is_file() {
        system
    } else {
        PathBuf::from("curl.exe")
    }
}

/// Korean detail for a curl run that did not succeed.
fn exit_detail(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("curl 종료 코드 {code}"),
        None => "curl이 비정상 종료되었습니다".to_string(),
    }
}

/// Runs curl and returns the response body. Err holds a short reason.
fn fetch_latest_json() -> Result<String, String> {
    let mut cmd = Command::new(curl_program());
    cmd.args([
        "-s",
        "-L",
        "--max-time",
        "10",
        "-H",
        ACCEPT_HEADER,
        "-H",
        USER_AGENT_HEADER,
        RELEASE_API,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd
        .output()
        .map_err(|e| format!("curl을 실행할 수 없습니다 ({e})"))?;
    if !out.status.success() {
        return Err(exit_detail(out.status));
    }
    String::from_utf8(out.stdout).map_err(|_| "응답을 읽을 수 없습니다".to_string())
}

/// The fields of the GitHub release JSON that the check reads.
#[derive(serde::Deserialize)]
struct LatestRelease {
    tag_name: Option<String>,
    /// GitHub's error text when the request was refused (rate limit, not found).
    message: Option<String>,
    html_url: Option<String>,
    /// Missing or `null` when the release has no files.
    assets: Option<Vec<LatestAsset>>,
}

/// One file attached to the release.
#[derive(serde::Deserialize)]
struct LatestAsset {
    name: Option<String>,
    browser_download_url: Option<String>,
}

/// Reads the release JSON and decides what to show. Pure, so it is unit-tested.
pub(crate) fn status_from_json(json: &str, current: &str) -> UpdateStatus {
    let release: LatestRelease = match serde_json::from_str(json) {
        Ok(release) => release,
        Err(e) => return UpdateStatus::Failed(format!("{ERR_FAILED}: {e}")),
    };
    // A tag that is not a version number (e.g. "nightly") is as unusable as a missing one.
    let Some(tag) = release.tag_name.filter(|t| parse_version(t).is_some()) else {
        return UpdateStatus::Failed(api_error(release.message.as_deref()));
    };
    let tag = tag.trim();
    let version = tag.strip_prefix('v').unwrap_or(tag).to_string();
    if !is_newer(&version, current) {
        return UpdateStatus::UpToDate;
    }
    let url = release
        .html_url
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| format!("https://github.com/{REPO}/releases/tag/{tag}"));
    let assets = release.assets.unwrap_or_default();
    let setup_url = asset_url(&assets, &asset_name(&version, "setup"));
    let portable_url = asset_url(&assets, &asset_name(&version, "portable"));
    UpdateStatus::Newer(Release {
        version,
        url,
        setup_url,
        portable_url,
    })
}

/// Korean text for a reply without a usable tag. GitHub answers a refused
/// request with a JSON `message`: the anonymous limit (60 an hour per address)
/// or `Not Found`, which is also what a private repository looks like.
fn api_error(message: Option<&str>) -> String {
    match message.map(str::trim) {
        Some(m) if m.to_ascii_lowercase().contains("rate limit") => ERR_RATE_LIMIT.to_string(),
        Some(m) if m.eq_ignore_ascii_case("not found") => ERR_NOT_FOUND.to_string(),
        Some(m) if !m.is_empty() => format!("{ERR_NO_TAG}: {m}"),
        _ => ERR_NO_TAG.to_string(),
    }
}

/// File name of one release asset, e.g. "SimpleXterm-0.2.13-setup-x64.exe".
/// `kind` is "setup" or "portable".
fn asset_name(version: &str, kind: &str) -> String {
    format!("SimpleXterm-{version}-{kind}-x64.exe")
}

/// The download URL of the asset with exactly this name, if the URL is one of this
/// repository's release downloads.
fn asset_url(assets: &[LatestAsset], name: &str) -> Option<String> {
    assets
        .iter()
        .filter(|a| a.name.as_deref() == Some(name))
        .filter_map(|a| a.browser_download_url.as_deref())
        .find(|url| is_download_url(url))
        .map(str::to_string)
}

/// True for an https URL under this repository's release downloads, without `..` segments.
pub(crate) fn is_download_url(url: &str) -> bool {
    url.starts_with(DOWNLOAD_PREFIX) && !url.contains("..")
}

/// True when `latest` is a higher version than `current`. False if either does not parse.
pub(crate) fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// "v0.2.12" / "0.2.12" → (0, 2, 12); "0.2" → (0, 2, 0). None for anything else.
pub(crate) fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim();
    let s = s.strip_prefix('v').unwrap_or(s);
    let mut parts = s.split('.');
    let major = number(parts.next()?)?;
    let minor = match parts.next() {
        Some(part) => number(part)?,
        None => 0,
    };
    let patch = match parts.next() {
        Some(part) => number(part)?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Digits only (no sign, no spaces, no suffix), so "+1" and "1-beta" are rejected.
fn number(part: &str) -> Option<u32> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

/// True when the file name is `SimpleXterm-<version>-<kind>-x64.exe` with a plain
/// dotted version number. Used before anything is run.
fn is_asset_file(path: &Path, kind: &str) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let Some(rest) = name.strip_prefix("SimpleXterm-") else {
        return false;
    };
    let Some(version) = rest.strip_suffix(format!("-{kind}-x64.exe").as_str()) else {
        return false;
    };
    version.bytes().all(|b| b.is_ascii_digit() || b == b'.') && parse_version(version).is_some()
}

/// True when `path` is the Inno Setup installer `SimpleXterm-*-setup-x64.exe`.
pub(crate) fn is_setup_file(path: &Path) -> bool {
    is_asset_file(path, "setup")
}

/// True when this copy was installed with the Inno Setup installer: its uninstaller sits
/// next to the running exe. A portable copy has no uninstaller.
pub fn is_installed() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(is_installed_in))
        .unwrap_or(false)
}

/// True when `dir` holds the uninstaller. Pure, so it is unit-tested.
pub(crate) fn is_installed_in(dir: &Path) -> bool {
    dir.join(UNINSTALLER).is_file()
}

/// `%TEMP%\ShellStation-update`, where downloads go.
fn update_dir() -> PathBuf {
    std::env::temp_dir().join(UPDATE_DIR_NAME)
}

/// True when `file` sits in the update folder, i.e. it is a file this program downloaded.
fn is_download_file(file: &Path) -> bool {
    file.parent() == Some(update_dir().as_path())
}

/// Downloads the file for this copy into the update folder: the setup when installed,
/// the portable exe otherwise. The result arrives on the receiver once; calls
/// ctx.request_repaint() when done.
pub fn download_in_background(release: &Release, ctx: egui::Context) -> Receiver<DownloadStatus> {
    let (tx, rx) = mpsc::channel();
    let (kind, url) = if is_installed() {
        ("setup", release.setup_url.clone())
    } else {
        ("portable", release.portable_url.clone())
    };
    // The file name is built from the version, never taken from the URL.
    let url = url.filter(|_| parse_version(&release.version).is_some());
    let Some(url) = url else {
        let _ = tx.send(DownloadStatus::Failed(ERR_NO_FILE.to_string()));
        ctx.request_repaint();
        return rx;
    };
    let path = update_dir().join(asset_name(&release.version, kind));
    std::thread::spawn(move || {
        let status = match download_now(&url, &path) {
            Ok(()) => DownloadStatus::Done(path),
            Err(detail) => DownloadStatus::Failed(format!("{ERR_DOWNLOAD}: {detail}")),
        };
        // The receiver is gone if the window was closed first; that is not an error.
        let _ = tx.send(status);
        ctx.request_repaint();
    });
    rx
}

/// Downloads into `path`. Blocking; called only from the background thread.
/// A failed download leaves no file behind.
fn download_now(url: &str, path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("폴더를 만들 수 없습니다 ({e})"))?;
    }
    // An old file must not pass the size check for this download.
    let _ = std::fs::remove_file(path);
    let result = run_download(url, path).and_then(|()| check_downloaded(path));
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}

/// Runs curl to write `url` into `path`.
fn run_download(url: &str, path: &Path) -> Result<(), String> {
    let mut cmd = Command::new(curl_program());
    cmd.args([
        "-s",
        "-L",
        "--fail",
        "--max-time",
        "600",
        "-H",
        USER_AGENT_HEADER,
        "-o",
    ])
    .arg(path)
    .arg(url);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let out = cmd
        .output()
        .map_err(|e| format!("curl을 실행할 수 없습니다 ({e})"))?;
    if !out.status.success() {
        return Err(exit_detail(out.status));
    }
    Ok(())
}

/// The downloaded file must exist and be bigger than MIN_DOWNLOAD_BYTES.
fn check_downloaded(path: &Path) -> Result<(), String> {
    let len = std::fs::metadata(path)
        .map(|m| m.len())
        .map_err(|_| "받은 파일이 없습니다".to_string())?;
    if len > MIN_DOWNLOAD_BYTES {
        Ok(())
    } else {
        Err(format!("받은 파일이 너무 작습니다 ({len}바이트)"))
    }
}

/// Starts the update for this copy from a file returned by `download_in_background`.
///
/// Installed copy: starts the downloaded setup silently, detached, and returns Ok(true):
/// the app should now close itself so the installer can replace it.
/// Portable copy: opens Explorer with the downloaded exe selected and returns Ok(false);
/// the user replaces the exe. Nothing is run in this case.
///
/// Only a file that this program downloaded, with the expected name, is ever started.
pub fn install(file: &Path) -> Result<bool, String> {
    if !is_download_file(file) {
        return Err("다운로드한 업데이트 파일이 아닙니다".to_string());
    }
    if !file.is_file() {
        return Err("업데이트 파일이 없습니다".to_string());
    }
    if is_installed() {
        if !is_setup_file(file) {
            return Err("설치 파일 이름이 올바르지 않습니다".to_string());
        }
        Command::new(file)
            .args(["/SILENT", "/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("설치 프로그램을 실행할 수 없습니다 ({e})"))?;
        // Not waited for: the installer runs on its own after this app closes.
        Ok(true)
    } else {
        if !is_asset_file(file, "portable") {
            return Err("실행 파일 이름이 올바르지 않습니다".to_string());
        }
        open_in_explorer(file)?;
        Ok(false)
    }
}

/// Opens Explorer with `file` selected. Not waited for.
fn open_in_explorer(file: &Path) -> Result<(), String> {
    let windir = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let mut cmd = Command::new(PathBuf::from(windir).join("explorer.exe"));
    // raw_arg: Explorer expects the quoted path right after /select, as written here.
    #[cfg(windows)]
    cmd.raw_arg(format!("/select,\"{}\"", file.display()));
    #[cfg(not(windows))]
    cmd.arg(format!("/select,{}", file.display()));
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("탐색기를 열 수 없습니다 ({e})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a release JSON that must be newer than the test's current version (0.2.9).
    fn newer(json: &str) -> Release {
        match status_from_json(json, "0.2.9") {
            UpdateStatus::Newer(release) => release,
            other => panic!("expected Newer, got {other:?}"),
        }
    }

    /// A temporary folder under %TEMP%, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "shellstation-update-test-{}-{name}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("create temp dir");
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn update_parse_version_reads_tags() {
        assert_eq!(parse_version("v0.2.12"), Some((0, 2, 12)));
        assert_eq!(parse_version("0.2.12"), Some((0, 2, 12)));
        assert_eq!(parse_version("0.2"), Some((0, 2, 0)));
        assert_eq!(parse_version(" v1.10.3 "), Some((1, 10, 3)));
    }

    #[test]
    fn update_parse_version_rejects_garbage() {
        for bad in [
            "",
            "v",
            "abc",
            "1.x.0",
            "0..1",
            "0.2.12.1",
            "1.2.3-beta",
            "+1.2.3",
            "99999999999.0.0",
        ] {
            assert_eq!(parse_version(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn update_is_newer_compares_numbers() {
        // 0.2.12 is newer than 0.2.9: a text comparison would get this wrong.
        assert!(is_newer("0.2.12", "0.2.9"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(is_newer("v0.3", "0.2.12"));
        assert!(!is_newer("0.2.12", "0.2.12"));
        assert!(!is_newer("0.2.9", "0.2.12"));
        assert!(!is_newer("garbage", "0.2.12"));
        assert!(!is_newer("0.3.0", "garbage"));
    }

    #[test]
    fn update_status_newer_release() {
        let json = r#"{"tag_name":"v0.2.12","html_url":"https://github.com/mikichat/rust-xterm/releases/tag/v0.2.12"}"#;
        assert_eq!(
            status_from_json(json, "0.2.9"),
            UpdateStatus::Newer(Release {
                version: "0.2.12".into(),
                url: "https://github.com/mikichat/rust-xterm/releases/tag/v0.2.12".into(),
                setup_url: None,
                portable_url: None,
            })
        );
    }

    #[test]
    fn update_status_missing_url_uses_tag_page() {
        assert_eq!(
            status_from_json(r#"{"tag_name":"v0.3.0"}"#, "0.2.9"),
            UpdateStatus::Newer(Release {
                version: "0.3.0".into(),
                url: "https://github.com/mikichat/rust-xterm/releases/tag/v0.3.0".into(),
                setup_url: None,
                portable_url: None,
            })
        );
    }

    #[test]
    fn update_status_same_or_older_is_up_to_date() {
        let json = r#"{"tag_name":"v0.2.12","html_url":"https://example.invalid/x"}"#;
        assert_eq!(status_from_json(json, "0.2.12"), UpdateStatus::UpToDate);
        assert_eq!(status_from_json(json, "0.3.0"), UpdateStatus::UpToDate);
    }

    #[test]
    fn update_status_malformed_json_fails() {
        match status_from_json("{not json", "0.2.9") {
            UpdateStatus::Failed(msg) => {
                assert!(msg.starts_with("업데이트를 확인할 수 없습니다: "), "{msg}")
            }
            other => panic!("expected Failed, got {other:?}"),
        }
    }

    #[test]
    fn update_status_missing_or_bad_tag_fails() {
        let no_tag = r#"{"html_url":"https://github.com/x"}"#;
        assert_eq!(
            status_from_json(no_tag, "0.2.9"),
            UpdateStatus::Failed("릴리스 정보를 읽을 수 없습니다".to_string())
        );
        let not_a_version = r#"{"tag_name":"nightly"}"#;
        assert_eq!(
            status_from_json(not_a_version, "0.2.9"),
            UpdateStatus::Failed("릴리스 정보를 읽을 수 없습니다".to_string())
        );
    }

    #[test]
    fn update_status_from_the_latest_page_redirect() {
        let url = "https://github.com/mikichat/rust-xterm/releases/tag/v0.2.17";
        let Some(UpdateStatus::Newer(r)) = status_from_redirect(url, "0.2.16") else { panic!("newer expected") };
        assert_eq!(r.version, "0.2.17");
        assert_eq!(r.url, url);
        assert_eq!(
            r.setup_url.as_deref(),
            Some("https://github.com/mikichat/rust-xterm/releases/download/v0.2.17/SimpleXterm-0.2.17-setup-x64.exe")
        );
        assert!(r.portable_url.as_deref().is_some_and(is_download_url));
        assert_eq!(status_from_redirect(url, "0.2.17"), Some(UpdateStatus::UpToDate));
        // No redirect (empty), another repository or a tag that is not a version: unusable.
        assert_eq!(status_from_redirect("", "0.2.16"), None);
        assert_eq!(status_from_redirect("https://github.com/other/repo/releases/tag/v9.0.0", "0.2.16"), None);
        assert_eq!(status_from_redirect("https://github.com/mikichat/rust-xterm/releases/tag/nightly", "0.2.16"), None);
        assert_eq!(status_from_redirect("https://github.com/mikichat/rust-xterm/releases/tag/v1.0.0/x", "0.2.16"), None);
    }

    /// Asks GitHub for real; run by hand: cargo test live_update_check -- --ignored
    #[test]
    #[ignore]
    fn live_update_check() {
        let url = fetch_latest_redirect().expect("curl runs");
        assert!(status_from_redirect(&url, "0.0.1").is_some(), "redirect was {url:?}");
        assert!(!matches!(check_now("0.0.1"), UpdateStatus::Failed(_)));
    }

    #[test]
    fn update_status_explains_github_refusals() {
        let limit = r#"{"message":"API rate limit exceeded for 1.2.3.4. (But here's the good news...)","documentation_url":"x"}"#;
        assert_eq!(status_from_json(limit, "0.2.16"), UpdateStatus::Failed(ERR_RATE_LIMIT.to_string()));
        let missing = r#"{"message":"Not Found","documentation_url":"x"}"#;
        assert_eq!(status_from_json(missing, "0.2.16"), UpdateStatus::Failed(ERR_NOT_FOUND.to_string()));
        let other = r#"{"message":"Bad credentials"}"#;
        assert_eq!(status_from_json(other, "0.2.16"), UpdateStatus::Failed(format!("{ERR_NO_TAG}: Bad credentials")));
    }

    #[test]
    fn update_asset_urls_are_picked_by_exact_name() {
        let json = r#"{
            "tag_name": "v0.3.0",
            "html_url": "https://github.com/mikichat/rust-xterm/releases/tag/v0.3.0",
            "assets": [
                {"name": "SimpleXterm-0.3.0-portable-x64.exe", "browser_download_url": "https://github.com/mikichat/rust-xterm/releases/download/v0.3.0/SimpleXterm-0.3.0-portable-x64.exe", "size": 4000000},
                {"name": "SimpleXterm-0.3.0-setup-x64.exe", "browser_download_url": "https://github.com/mikichat/rust-xterm/releases/download/v0.3.0/SimpleXterm-0.3.0-setup-x64.exe", "size": 5000000}
            ]
        }"#;
        let release = newer(json);
        assert_eq!(
            release.setup_url.as_deref(),
            Some("https://github.com/mikichat/rust-xterm/releases/download/v0.3.0/SimpleXterm-0.3.0-setup-x64.exe")
        );
        assert_eq!(
            release.portable_url.as_deref(),
            Some("https://github.com/mikichat/rust-xterm/releases/download/v0.3.0/SimpleXterm-0.3.0-portable-x64.exe")
        );
    }

    #[test]
    fn update_asset_urls_from_other_places_are_rejected() {
        let bad_urls = [
            "https://example.invalid/SimpleXterm-0.3.0-setup-x64.exe",
            "https://github.com/someone/fork/releases/download/v0.3.0/SimpleXterm-0.3.0-setup-x64.exe",
            "https://github.com/mikichat/rust-xterm-fork/releases/download/v0.3.0/SimpleXterm-0.3.0-setup-x64.exe",
            "http://github.com/mikichat/rust-xterm/releases/download/v0.3.0/SimpleXterm-0.3.0-setup-x64.exe",
            "https://github.com/mikichat/rust-xterm/releases/download/../../other/SimpleXterm-0.3.0-setup-x64.exe",
            "https://github.com/mikichat/rust-xterm/releases/tag/v0.3.0",
        ];
        for url in bad_urls {
            let json = format!(
                r#"{{"tag_name":"v0.3.0","assets":[{{"name":"SimpleXterm-0.3.0-setup-x64.exe","browser_download_url":"{url}"}}]}}"#
            );
            assert_eq!(newer(&json).setup_url, None, "{url}");
        }
    }

    #[test]
    fn update_asset_urls_missing_give_none() {
        for json in [
            r#"{"tag_name":"v0.3.0"}"#,
            r#"{"tag_name":"v0.3.0","assets":null}"#,
            r#"{"tag_name":"v0.3.0","assets":[]}"#,
            // An asset without a download URL.
            r#"{"tag_name":"v0.3.0","assets":[{"name":"SimpleXterm-0.3.0-setup-x64.exe"}]}"#,
            // The name must carry the release's own version.
            r#"{"tag_name":"v0.3.0","assets":[{"name":"SimpleXterm-0.2.9-setup-x64.exe","browser_download_url":"https://github.com/mikichat/rust-xterm/releases/download/v0.3.0/SimpleXterm-0.2.9-setup-x64.exe"}]}"#,
            // A name that is only similar is not the asset.
            r#"{"tag_name":"v0.3.0","assets":[{"name":"SimpleXterm-0.3.0-setup-x64.exe.sha256","browser_download_url":"https://github.com/mikichat/rust-xterm/releases/download/v0.3.0/SimpleXterm-0.3.0-setup-x64.exe.sha256"}]}"#,
        ] {
            let release = newer(json);
            assert_eq!(release.setup_url, None, "{json}");
            assert_eq!(release.portable_url, None, "{json}");
        }
    }

    #[test]
    fn update_installed_check_looks_for_uninstaller() {
        let dir = TempDir::new("installed");
        // A portable copy: only the program file sits next to it.
        std::fs::write(dir.0.join("SimpleXterm-0.2.9-portable-x64.exe"), b"x")
            .expect("write fake exe");
        assert!(!is_installed_in(&dir.0));
        std::fs::write(dir.0.join("unins000.exe"), b"x").expect("write fake uninstaller");
        assert!(is_installed_in(&dir.0));
    }

    #[test]
    fn update_setup_file_name_is_checked() {
        let dir = Path::new("ShellStation-update");
        for good in [
            "SimpleXterm-0.2.13-setup-x64.exe",
            "SimpleXterm-1.10.0-setup-x64.exe",
        ] {
            assert!(is_setup_file(&dir.join(good)), "{good}");
        }
        for bad in [
            "SimpleXterm-0.2.13-portable-x64.exe",
            "SimpleXterm-0.2.13-setup-x86.exe",
            "SimpleXterm-0.2.13-setup-x64.exe.part",
            "SimpleXterm--setup-x64.exe",
            "SimpleXterm-beta-setup-x64.exe",
            "SimpleXterm-v0.2.13-setup-x64.exe",
            "SimpleXterm-...-setup-x64.exe",
            "Other-0.2.13-setup-x64.exe",
            "unins000.exe",
        ] {
            assert!(!is_setup_file(&dir.join(bad)), "{bad}");
        }
    }

    #[test]
    fn update_download_without_file_fails_at_once() {
        let release = Release {
            version: "0.3.0".into(),
            url: "https://github.com/mikichat/rust-xterm/releases/tag/v0.3.0".into(),
            setup_url: None,
            portable_url: None,
        };
        let rx = download_in_background(&release, egui::Context::default());
        assert_eq!(
            rx.try_recv(),
            Ok(DownloadStatus::Failed(
                "이 릴리스에는 받을 수 있는 파일이 없습니다".to_string()
            ))
        );
    }
}
