use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::http_lib::transport::{Reply, get_public_hop, resolve_location};
use crate::parts::datasheet::text::{Page, pages};
use crate::settings::settings_manager::{Platform, calculate_user_settings_path};
use crate::vcs::sha256::hash256_hex_string;

use super::CheckError;

const MOST_BYTES: u64 = 64 * 1024 * 1024;
const MOST_REDIRECTS: usize = 10;
const FOLDER: [&str; 2] = [".kelvin", "datasheets"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sheet {
    pub file: String,
    pub url: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Index {
    #[serde(default)]
    sheets: Vec<Sheet>,
}

pub fn folder(project: &Path) -> PathBuf {
    project.join(FOLDER[0]).join(FOLDER[1])
}

fn read_json<T: Default + for<'a> Deserialize<'a>>(path: &Path) -> T {
    std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

fn make_folder(project: &Path) -> Result<(), CheckError> {
    let path = folder(project);
    let io = |error: std::io::Error| CheckError::Io(path.clone(), error.to_string());
    std::fs::create_dir_all(&path).map_err(io)?;
    let ignore = path.join(".gitignore");
    if !ignore.exists() {
        std::fs::write(ignore, "*\n").map_err(io)?;
    }
    Ok(())
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), CheckError> {
    let io = |error: std::io::Error| CheckError::Io(path.to_path_buf(), error.to_string());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(io)?;
    }
    let text = serde_json::to_string_pretty(value).expect("the index serialises") + "\n";
    crate::atomic_file::write_text(path, &text).map_err(io)
}

fn index_file(project: &Path) -> PathBuf {
    folder(project).join("index.json")
}

fn consent_file() -> PathBuf {
    calculate_user_settings_path(Platform::current(), &|name| std::env::var(name).ok(), true, true).join("datasheet-downloads.json")
}

fn consent_key(project: &Path) -> String {
    project.canonicalize().unwrap_or_else(|_| project.to_path_buf()).to_string_lossy().into_owned()
}

fn asked_file(project: &Path) -> PathBuf {
    folder(project).join("sites.json")
}

pub fn stored(project: &Path) -> Vec<Sheet> {
    read_json::<Index>(&index_file(project)).sheets
}

pub fn downloads_allowed(project: &Path) -> bool {
    read_json::<Vec<String>>(&consent_file()).contains(&consent_key(project))
}

pub fn allow_downloads(project: &Path) -> Result<(), CheckError> {
    let mut allowed = read_json::<Vec<String>>(&consent_file());
    let key = consent_key(project);
    if allowed.contains(&key) {
        return Ok(());
    }
    allowed.push(key);
    write_json(&consent_file(), &allowed)
}

pub fn size(project: &Path) -> u64 {
    std::fs::read_dir(folder(project)).into_iter().flatten().flatten().filter(|entry| is_pdf(&entry.path())).filter_map(|entry| entry.metadata().ok()).map(|data| data.len()).sum()
}

pub fn clear(project: &Path) -> Result<(), CheckError> {
    let Ok(entries) = std::fs::read_dir(folder(project)) else { return Ok(()) };
    for path in entries.flatten().map(|entry| entry.path()).filter(|path| is_pdf(path) || *path == index_file(project)) {
        std::fs::remove_file(&path).map_err(|error| CheckError::Io(path.clone(), error.to_string()))?;
    }
    Ok(())
}

fn is_pdf(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}

pub fn sites(project: &Path) -> Vec<String> {
    read_json(&asked_file(project))
}

fn host_of(url: &str) -> Result<String, CheckError> {
    let refused = |why: &str| CheckError::Url(url.to_owned(), why.to_owned());
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).ok_or_else(|| refused("it is not an http or https address"))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return Err(refused("it holds a user name"));
    }
    let host = authority.split(':').next().unwrap_or_default().to_ascii_lowercase();
    let numeric = host.starts_with('[') || host.split('.').all(|part| part.parse::<u64>().is_ok());
    if host.is_empty() || !host.contains('.') || numeric || host.ends_with(".local") || host.ends_with(".localhost") || host.ends_with(".internal") {
        return Err(refused("it does not name a public site"));
    }
    Ok(host)
}

fn file_name(url: &str, hash: &str) -> String {
    let last = url.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    let stem = last.strip_suffix(".pdf").or_else(|| last.strip_suffix(".PDF")).unwrap_or(last);
    let clean: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' }).take(60).collect();
    let clean = clean.trim_start_matches('.');
    format!("{}-{}.pdf", if clean.is_empty() { "datasheet" } else { clean }, &hash[..8])
}

#[derive(Debug, Clone, Serialize)]
pub struct Fetched {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub fn remember_sites(project: &Path, urls: &[String]) -> Result<Vec<String>, CheckError> {
    let mut known = sites(project);
    for url in urls {
        if let Ok(host) = host_of(url)
            && !known.contains(&host)
        {
            known.push(host);
        }
    }
    known.sort();
    make_folder(project)?;
    write_json(&asked_file(project), &known)?;
    Ok(known)
}

pub fn fetch(project: &Path, urls: &[String]) -> Result<Vec<Fetched>, CheckError> {
    if !downloads_allowed(project) {
        return Err(CheckError::NotAllowed(remember_sites(project, urls)?));
    }
    remember_sites(project, urls)?;
    let mut index = read_json::<Index>(&index_file(project));
    let mut done = Vec::new();
    for url in urls {
        if let Some(sheet) = index.sheets.iter().find(|sheet| sheet.url == *url && folder(project).join(&sheet.file).is_file()) {
            done.push(Fetched { url: url.clone(), file: Some(relative(&sheet.file)), error: None });
            continue;
        }
        match download(project, url, |hop| get_public_hop(hop, MOST_BYTES)) {
            Ok(bytes) => {
                let sha256 = hash256_hex_string(&bytes);
                let file = file_name(url, &sha256);
                let path = folder(project).join(&file);
                make_folder(project)?;
                crate::atomic_file::write(&path, &bytes).map_err(|error| CheckError::Io(path.clone(), error.to_string()))?;
                index.sheets.retain(|sheet| sheet.url != *url);
                index.sheets.push(Sheet { file: file.clone(), url: url.clone(), sha256 });
                write_json(&index_file(project), &index)?;
                done.push(Fetched { url: url.clone(), file: Some(relative(&file)), error: None });
            }
            Err(error) => done.push(Fetched { url: url.clone(), file: None, error: Some(error.to_string()) }),
        }
    }
    Ok(done)
}

fn download(project: &Path, url: &str, mut get: impl FnMut(&str) -> Result<Reply, String>) -> Result<Vec<u8>, CheckError> {
    let mut current = url.to_owned();
    for _ in 0..=MOST_REDIRECTS {
        host_of(&current)?;
        remember_sites(project, std::slice::from_ref(&current))?;
        let failed = |why: String| CheckError::Url(current.clone(), why);
        let (status, headers, body) = get(&current).map_err(failed)?;
        if matches!(status, 301 | 302 | 303 | 307 | 308)
            && let Some((_, location)) = headers.iter().find(|(name, _)| name == "location")
        {
            current = resolve_location(&current, location).map_err(failed)?;
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(failed(format!("the site answered HTTP {status}")));
        }
        let bytes = body.ok_or_else(|| failed("the file is too large".to_owned()))?;
        if !bytes.starts_with(b"%PDF-") {
            return Err(failed("the site sent something that is not a PDF".to_owned()));
        }
        return Ok(bytes);
    }
    Err(CheckError::Url(url.to_owned(), "it redirects too many times".to_owned()))
}

fn relative(file: &str) -> String {
    format!("{}/{}/{file}", FOLDER[0], FOLDER[1])
}

pub fn locate(project: &Path, name: &str) -> Option<PathBuf> {
    let asked = Path::new(name);
    if name.is_empty() || !asked.components().all(|part| matches!(part, Component::Normal(_) | Component::CurDir)) {
        return None;
    }
    let found = [folder(project).join(asked), project.join(asked)].into_iter().find(|path| path.is_file())?;
    let real = found.canonicalize().ok()?;
    real.starts_with(project.canonicalize().ok()?).then_some(found)
}

pub fn read(path: &Path) -> Result<(Vec<Page>, String), CheckError> {
    let io = |why: String| CheckError::Io(path.to_path_buf(), why);
    let bytes = std::fs::read(path).map_err(|error| io(error.to_string()))?;
    let read = pages(&bytes).map_err(|error| io(error.to_string()))?;
    Ok((read, hash256_hex_string(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_downloaded_before_the_user_allows_it_and_the_sites_asked_are_listed() {
        let project = crate::test_ref::scratch("check-sheets-consent");
        let urls = ["https://www.ti.com/lit/ds/x.pdf".to_owned(), "https://ww1.microchip.com/y.pdf".to_owned()];
        let Err(CheckError::NotAllowed(asked)) = fetch(&project, &urls) else { panic!("a download went ahead without the user's permission") };
        assert_eq!(asked, ["ww1.microchip.com", "www.ti.com"]);
        assert_eq!(sites(&project), asked);
        assert!(stored(&project).is_empty());
    }

    #[test]
    fn a_private_or_local_address_is_never_asked_for() {
        for url in ["http://127.0.0.1/a.pdf", "http://localhost/a.pdf", "https://10.0.0.1/a.pdf", "http://printer.local/a.pdf", "file:///etc/passwd", "http://user@ti.com/a.pdf", "http://2130706433/a.pdf"] {
            assert!(host_of(url).is_err(), "{url}");
        }
        assert_eq!(host_of("https://www.ti.com:443/a?b").unwrap(), "www.ti.com");
    }

    #[test]
    fn a_redirect_is_checked_like_the_first_address_and_its_site_is_listed() {
        let project = crate::test_ref::scratch("check-sheets-redirect");
        let moved = |to: &str| (302, vec![("location".to_owned(), to.to_owned())], Some(Vec::new()));
        let mut asked = Vec::new();
        let found = download(&project, "https://www.ti.com/a.pdf", |url| {
            asked.push(url.to_owned());
            Ok(if url.contains("www.ti.com") { moved("https://cdn.example.com/b.pdf") } else { (200, Vec::new(), Some(b"%PDF-1.4".to_vec())) })
        });
        assert!(found.is_ok(), "{found:?}");
        assert_eq!(sites(&project), ["cdn.example.com", "www.ti.com"]);
        for target in ["http://127.0.0.1/x.pdf", "https://10.0.0.1/x.pdf", "//printer.local/x.pdf", "https://user@cdn.example.com/x.pdf"] {
            let mut asked = 0;
            let found = download(&project, "https://www.ti.com/a.pdf", |_| {
                asked += 1;
                Ok(moved(target))
            });
            assert!(found.is_err() && asked == 1, "{target}: {found:?} after {asked} requests");
        }
    }

    #[test]
    fn a_project_cannot_grant_itself_downloads_and_the_datasheets_stay_out_of_git() {
        crate::project::protect_user_settings();
        let project = crate::test_ref::scratch("check-sheets-own-consent");
        std::fs::create_dir_all(folder(&project)).unwrap();
        std::fs::write(folder(&project).join("downloads-allowed"), "yes\n").unwrap();
        assert!(!downloads_allowed(&project), "a file that came with the project allowed downloads");
        allow_downloads(&project).unwrap();
        assert!(downloads_allowed(&project));
        remember_sites(&project, &["https://www.ti.com/a.pdf".to_owned()]).unwrap();
        std::fs::write(folder(&project).join("a.pdf"), b"%PDF-").unwrap();
        let git = crate::vcs::Git::new(&project);
        git.run(&["init", "--quiet"]).unwrap();
        assert_eq!(git.run(&["status", "--porcelain", "--untracked-files=all"]).unwrap(), "");
        assert_eq!(size(&project), 5);
        clear(&project).unwrap();
        assert_eq!(size(&project), 0);
        assert_eq!(sites(&project), ["www.ti.com"]);
    }

    #[test]
    fn a_datasheet_name_cannot_leave_the_project() {
        let project = crate::test_ref::scratch("check-sheets-locate");
        std::fs::create_dir_all(folder(&project)).unwrap();
        std::fs::write(folder(&project).join("a.pdf"), b"%PDF-").unwrap();
        std::fs::write(project.join(".kelvin").join("b.pdf"), b"%PDF-").unwrap();
        assert!(locate(&project, "a.pdf").is_some());
        assert!(locate(&project, "../b.pdf").is_none());
        assert!(locate(&project, project.join("x").to_str().unwrap()).is_none());
    }
}
