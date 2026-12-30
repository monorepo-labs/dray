//! The extensions installed: fetched from the Chrome Web Store, checked, asked about, and kept on
//! the disk. The engine loads them into every profile (`engine/src/extensions/profiles.rs`), and
//! checks each one's files against the sum kept here before it does.
//!
//! All of it reads and writes files or asks the store, so none of it is for the window's thread.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use browser_extensions::crx::{download_crx, extension_id, is_valid_ext_id, store_target};
use browser_extensions::manager::{ExtensionManager, StagedInstall};
use browser_extensions::manifest::read_manifest;
use browser_extensions::review::review_access;
use browser_extensions::{CompatibilityLevel, ExtensionAccess, InstallFailure, StoreKind, StoredExtension};
use browser_pane::StartupExtensionSpec;
use serde::Serialize;

use crate::has_source;
use crate::pages::dir_size;

/// The key the Chrome Web Store signs with, written as an extension's id is: `kPublisherKeyHash` in
/// Chromium's `components/crx_file/crx_verifier.cc`, its first half.
const STORES_KEY: &str = "gbphpckglpmphemnalmbpocejhmmjlae";
pub const STORE: &str = "https://chromewebstore.google.com/";
/// What the store is told where the engine's own version isn't known.
const CHROME: &str = "158.0.0.0";

/// Where Chromium keeps what an extension saved, inside a profile, by its id.
const KEPT_BY_ID: [&str; 5] = [
    "Local Extension Settings",
    "Sync Extension Settings",
    "Managed Extension Settings",
    "DNR Extension Rules",
    "Storage/ext",
];

/// One installed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub version: String,
    /// A `data:` address.
    pub icon: Option<String>,
    pub on: bool,
    /// Its settings page.
    pub options: Option<String>,
    /// What it may do, as [`Review::access`] said it.
    pub access: Vec<String>,
    /// What its files take on the disk, in bytes.
    pub size: u64,
    /// The reader keeps its icon in the bar.
    pub pinned: bool,
    /// Its files are not the ones that were installed, so it isn't loaded.
    pub broken: bool,
}

/// What an extension asks for, to say yes or no to before it is installed.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Review {
    /// Says yes to this download and to no other.
    pub token: String,
    pub name: String,
    pub version: String,
    pub icon: Option<String>,
    /// In words, the widest first.
    pub access: Vec<String>,
    /// Whether it can run here at all.
    pub works: bool,
    /// It is installed already, and this takes its place.
    pub replaces: bool,
}

/// The extensions on the disk. A clone is the same shelf.
#[derive(Clone)]
pub struct Extensions {
    manager: ExtensionManager,
    list: PathBuf,
    /// The ids of the pinned ones, beside the list: its shape is the client's.
    pins: PathBuf,
    profiles: PathBuf,
    /// The download that waits on the reader's yes.
    staged: Arc<Mutex<Option<StagedInstall>>>,
    /// One change to the list at a time.
    writing: Arc<Mutex<()>>,
}

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

impl Extensions {
    /// Those kept under `root`, for the profiles in `profiles`.
    pub(crate) fn new(root: &Path, profiles: &Path) -> Extensions {
        // Refused where the folder is a link, or on Windows one everybody writes to.
        let manager = std::fs::create_dir_all(root)
            .map_err(|e| e.to_string())
            .and_then(|()| ExtensionManager::in_user_data(root))
            .unwrap_or_else(|why| {
                log::warn!("browser extensions: {why}");
                ExtensionManager::new(root.join("none"))
            });
        Extensions {
            manager,
            list: root.join("extensions.json"),
            pins: root.join("pinned-extensions.json"),
            profiles: profiles.into(),
            staged: Arc::default(),
            writing: Arc::default(),
        }
    }

    fn read(&self) -> Vec<StoredExtension> {
        let Ok(saved) = std::fs::read(&self.list) else {
            return Vec::new();
        };
        serde_json::from_slice(&saved).unwrap_or_else(|e| {
            log::warn!("browser extensions: the list can't be read: {e}");
            Vec::new()
        })
    }

    fn write(&self, list: &[StoredExtension]) -> Result<(), String> {
        save(&self.list, list)
    }

    fn pinned(&self) -> Vec<String> {
        let saved = std::fs::read(&self.pins).ok();
        saved
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }

    /// Changes one that is installed.
    fn change(&self, id: &str, change: impl FnOnce(&mut Vec<StoredExtension>, usize)) -> Result<(), String> {
        let _one = held(&self.writing);
        let mut list = self.read();
        let at = list.iter().position(|e| e.id == id).ok_or("No such extension")?;
        change(&mut list, at);
        self.write(&list)
    }

    /// The ones to start an engine with. It checks their files itself.
    pub fn specs(&self) -> Vec<StartupExtensionSpec> {
        let on = self.read().into_iter().filter(|e| e.enabled && is_valid_ext_id(&e.id));
        on.filter_map(|e| {
            Some(StartupExtensionSpec {
                directory: self.manager.root().join(&e.id).to_str()?.into(),
                digest: e.digest?,
                id: e.id,
            })
        })
        .collect()
    }

    /// The ids of those that are off.
    pub fn off(&self) -> Vec<String> {
        self.read().into_iter().filter(|e| !e.enabled).map(|e| e.id).collect()
    }

    /// What is installed, in the order it was. `broken` are the ones the engine refused.
    pub fn list(&self, broken: &HashSet<String>) -> Vec<Extension> {
        let pinned = self.pinned();
        let described = |e: StoredExtension| {
            let now = self
                .manager
                .describe(&e, broken.contains(&e.id), None)
                .or_else(|| self.manager.describe(&e, true, None))?;
            let dir = self.manager.root().join(&e.id);
            let asked = read_manifest(&dir).map(|asked| review_access(&asked, None));
            let access = asked.map(|a| words(&a.grants.access, &a.sites, &a.grants.permissions));
            Some(Extension {
                on: e.enabled,
                access: access.unwrap_or_default(),
                size: dir_size(&dir),
                pinned: pinned.contains(&e.id),
                id: now.id,
                name: now.name,
                version: now.version,
                icon: now.icon,
                options: now.options,
                broken: now.changed,
            })
        };
        self.read().into_iter().filter_map(described).collect()
    }

    /// Downloads the extension a store link names and checks who signed it. Nothing is installed
    /// until [`Extensions::add`] is given what this answers.
    pub fn fetch(&self, link: &str, chrome: Option<&str>) -> Result<Review, String> {
        if !has_source() {
            return Err("this build has no browser engine".into());
        }
        let target = store_target(link)
            .filter(|t| t.store == StoreKind::Chrome)
            .ok_or("That isn't a Chrome Web Store link")?;
        let crx = download_crx(&target, chrome.unwrap_or(CHROME)).ok_or("The Chrome Web Store didn't send it")?;
        self.stage(&crx, &target.id)
    }

    /// [`Extensions::fetch`] for a download already here.
    pub fn stage(&self, crx: &[u8], id: &str) -> Result<Review, String> {
        // The rest checks every signature, but asks for the store's own only of the oldest keys.
        if !signed_by_store(crx) {
            return Err("It isn't signed by the Chrome Web Store".into());
        }
        let staged = self
            .manager
            .stage_verified_crx(crx, id, StoreKind::Chrome, &self.read())
            .map_err(|(why, _)| failed(why))?;
        let of = &staged.review;
        let review = Review {
            token: of.token.clone(),
            name: of.name.clone(),
            version: of.version.clone(),
            icon: of.icon.clone(),
            access: words(&of.grants.access, &of.sites, &of.grants.permissions),
            works: of.compatibility.level != CompatibilityLevel::Unsupported,
            replaces: of.replaces.is_some(),
        };
        self.drop_staged(held(&self.staged).replace(staged));
        Ok(review)
    }

    /// Installs what [`Extensions::fetch`] downloaded, once the reader said yes to it.
    pub fn add(&self, token: &str) -> Result<(), String> {
        let staged = held(&self.staged).take_if(|s| s.token == token);
        let staged = staged.ok_or("That download is gone")?;
        if staged.review.unsupported {
            self.drop_staged(Some(staged));
            return Err(failed(InstallFailure::Load));
        }
        let _one = held(&self.writing);
        let mut list = self.read();
        let done = self.manager.approve_staged(staged, token).map_err(failed)?;
        let record = done.record.clone();
        match list.iter_mut().find(|e| e.id == record.id) {
            Some(before) => *before = record,
            None => list.push(record),
        }
        self.write(&list)?;
        self.manager.finalize_swap(&done);
        Ok(())
    }

    /// The reader said no.
    pub fn leave(&self) {
        let staged = held(&self.staged).take();
        self.drop_staged(staged);
    }

    fn drop_staged(&self, staged: Option<StagedInstall>) {
        if let Some(staged) = staged {
            self.manager.remove_staging_dir(&staged.staged_dir);
        }
    }

    /// Turns one on or off. What it saved stays.
    pub fn set(&self, id: &str, on: bool) -> Result<(), String> {
        self.change(id, |list, at| list[at].enabled = on)
    }

    /// Puts one's icon in the bar, or takes it out.
    pub fn pin(&self, id: &str, on: bool) -> Result<(), String> {
        let _one = held(&self.writing);
        let mut pins = self.pinned();
        pins.retain(|pin| pin != id);
        if on && self.read().iter().any(|e| e.id == id) {
            pins.push(id.into());
        }
        save(&self.pins, &pins)
    }

    /// Takes one off the list. Its files go with [`Extensions::sweep`], once no engine runs it.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.change(id, |list, at| drop(list.remove(at)))?;
        self.pin(id, false)
    }

    /// Deletes what is left of the extensions no longer listed: their files, and what they saved in
    /// each profile.
    pub fn sweep(&self) {
        let _one = held(&self.writing);
        // A list that can't be read lists nothing, and everything would go.
        if self.list.exists() && self.read().is_empty() && !is_empty_list(&self.list) {
            return;
        }
        let list = self.read();
        for id in folders(self.manager.root()) {
            if !is_valid_ext_id(&id) || list.iter().any(|e| e.id == id) {
                continue;
            }
            for profile in folders(&self.profiles) {
                forget(&self.profiles.join(profile), &id);
            }
            // Last: it is what says there is more to delete.
            if let Err(e) = std::fs::remove_dir_all(self.manager.root().join(&id)) {
                log::warn!("browser extensions: {id} is still on the disk: {e}");
            }
        }
    }

    /// What a last run left half done.
    pub(crate) fn tidy(&self) {
        self.manager.sweep_staging();
        self.sweep();
    }
}

fn save<T: Serialize>(file: &Path, what: &[T]) -> Result<(), String> {
    let next = file.with_extension("json.new");
    serde_json::to_vec_pretty(what)
        .map_err(std::io::Error::from)
        .and_then(|json| std::fs::write(&next, json))
        .and_then(|()| std::fs::rename(&next, file))
        .map_err(|e| format!("The extensions could not be saved: {e}"))
}

fn is_empty_list(list: &Path) -> bool {
    let read = std::fs::read(list).ok();
    read.is_some_and(|json| serde_json::from_slice::<Vec<serde_json::Value>>(&json).is_ok_and(|l| l.is_empty()))
}

/// The names of the folders in one, links left out.
fn folders(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let dirs = entries.filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
    dirs.filter_map(|e| e.file_name().into_string().ok()).collect()
}

/// Deletes what an extension saved in a profile.
fn forget(profile: &Path, id: &str) {
    let of_page = |kind: &str| profile.join(format!("IndexedDB/chrome-extension_{id}_0.indexeddb.{kind}"));
    let by_id = KEPT_BY_ID.iter().map(|dir| profile.join(dir).join(id));
    let menus = profile.join("opencode-ext-menus").join(format!("{id}.json"));
    for file in [menus, profile.join("dray-extensions").join(id)] {
        let _ = std::fs::remove_file(file);
    }
    for dir in by_id.chain([of_page("leveldb"), of_page("blob")]) {
        match std::fs::remove_dir_all(&dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => log::warn!("{}: {e}", dir.display()),
            _ => {}
        }
    }
}

/// Whether one of a package's signatures is by the store's key. That each signature holds is
/// `stage_verified_crx`'s to check, and it takes no package with one that doesn't.
fn signed_by_store(crx: &[u8]) -> bool {
    let header = || {
        let long = u32::from_le_bytes(crx.get(8..12)?.try_into().ok()?);
        crx.get(12..)?.get(..usize::try_from(long).ok()?)
    };
    // `CrxFileHeader.sha256_with_ecdsa`, and `AsymmetricKeyProof.public_key` in it.
    let by_store = |proof: &[u8]| {
        fields(proof).is_some_and(|f| f.iter().any(|(n, key)| *n == 1 && extension_id(key) == STORES_KEY))
    };
    let proofs = header().and_then(fields).unwrap_or_default();
    proofs.iter().any(|(n, proof)| *n == 3 && by_store(proof))
}

/// The fields of a protobuf message, which hold bytes alone in these. `None` for any other kind.
fn fields(mut of: &[u8]) -> Option<Vec<(u64, &[u8])>> {
    let mut found = Vec::new();
    while !of.is_empty() {
        let tag = varint(&mut of)?;
        let long = usize::try_from(varint(&mut of)?).ok()?;
        if tag & 7 != 2 || long > of.len() {
            return None;
        }
        let (field, rest) = of.split_at(long);
        found.push((tag >> 3, field));
        of = rest;
    }
    Some(found)
}

fn varint(of: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..35).step_by(7) {
        let (byte, rest) = of.split_first()?;
        *of = rest;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn failed(why: InstallFailure) -> String {
    match why {
        InstallFailure::Load => "This extension can't run here",
        InstallFailure::Downgrade => "A newer version is installed",
        InstallFailure::Expired => "Its files changed since they were downloaded",
        _ => "This isn't an extension that can be installed",
    }
    .into()
}

/// Whether a permission is in one of the groups [`words`] says, or is one Chrome says nothing of,
/// since alone it reaches no page and nothing of the reader's.
fn quiet(permission: &str) -> bool {
    let grouped = [
        "cookies",
        "history",
        "tabs",
        "webNavigation",
        "clipboardRead",
        "clipboardWrite",
        "proxy",
        "management",
    ];
    let harmless = [
        "activeTab",
        "alarms",
        "contextMenus",
        "idle",
        "offscreen",
        "scripting",
        "sidePanel",
        "storage",
        "unlimitedStorage",
        "userScripts",
    ];
    grouped.contains(&permission)
        || harmless.contains(&permission)
        || ["declarativeNetRequest", "webRequest"]
            .iter()
            .any(|p| permission.starts_with(p))
}

/// The extension a page of the Chrome Web Store is about.
pub fn store_page(url: &str) -> Option<String> {
    let of = url
        .strip_prefix(STORE)?
        .strip_prefix("detail/")?
        .split(['?', '#'])
        .next()?;
    of.split('/')
        .take(2)
        .find(|part| is_valid_ext_id(part))
        .map(str::to_string)
}

/// Its page there.
pub fn page_in_store(id: &str) -> String {
    format!("{STORE}detail/{id}")
}

/// What an extension may do, as Chrome words it.
fn words(access: &[ExtensionAccess], sites: &[String], permissions: &[String]) -> Vec<String> {
    use ExtensionAccess as To;
    let mut said: Vec<String> = Vec::new();
    for to in access {
        said.push(match to {
            To::AllSites => "Read and change all your data on all websites".into(),
            To::SomeSites => format!("Read and change your data on {}", sites.join(", ")),
            To::Cookies => "Read and change cookies".into(),
            To::Activity => "Read your browsing history".into(),
            To::Clipboard => "Read and change what you copy and paste".into(),
            To::Proxy => "Change your proxy settings".into(),
            To::BlockRequests => "Block content on any page".into(),
            To::ManageExtensions => "Manage your extensions".into(),
            To::ExternalConnect => "Talk to some websites".into(),
            To::WebAccessible => "Show its own content inside pages".into(),
        });
    }
    for asked in permissions {
        said.push(match asked.as_str() {
            "nativeMessaging" => "Talk to apps on this computer".into(),
            "notifications" => "Show notifications".into(),
            "downloads" => "Manage your downloads".into(),
            "privacy" => "Change your privacy settings".into(),
            "fontSettings" => "Change your font settings".into(),
            other if quiet(other) => continue,
            other => format!("Use {other}"),
        });
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty folder of the test's own, gone when it ends.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("ui-pages-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn field(n: u8, of: &[u8]) -> Vec<u8> {
        let long = of.len();
        let mut out = vec![n << 3 | 2, (long & 0x7f) as u8 | 0x80, (long >> 7) as u8];
        out.extend(of);
        out
    }

    fn package(header: &[u8]) -> Vec<u8> {
        let mut crx = b"Cr24\x03\0\0\0".to_vec();
        crx.extend((header.len() as u32).to_le_bytes());
        crx.extend(header);
        crx.extend(b"PK");
        crx
    }

    #[test]
    fn the_stores_key_is_chromiums() {
        // `kPublisherKeyHash`, its first 16 bytes.
        let hash = "61f7f2a6bfcf74cd0bc1fe2497cc9b04";
        let id: String = hash
            .chars()
            .map(|c| char::from(b'a' + c.to_digit(16).unwrap() as u8))
            .collect();
        assert_eq!(id, STORES_KEY);
    }

    #[test]
    fn a_package_the_store_did_not_sign_is_refused() {
        let own = field(3, &field(1, &[7; 294]));
        assert!(!signed_by_store(&package(&own)));
        assert!(!signed_by_store(&package(&[])));
        assert!(!signed_by_store(b"Cr24"));
        // A header that says it is longer than the file.
        let mut long = package(&own);
        long[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(!signed_by_store(&long));
        let root = Folder::new("unsigned");
        let shelf = Extensions::new(&root.0, &root.0);
        assert!(shelf.stage(&package(&own), "ddkjiahejlhfcafbddmgiahcphecmpfh").is_err());
    }

    #[test]
    fn a_messages_fields_are_read_as_they_were_written() {
        let of = [field(1, b"key"), field(2, &[9; 200])].concat();
        assert_eq!(fields(&of), Some(vec![(1, &b"key"[..]), (2, &[9; 200][..])]));
        assert_eq!(fields(&of[..of.len() - 1]), None, "cut short");
        assert_eq!(fields(&[8, 1]), None, "a number, which none of these hold");
    }

    #[test]
    fn only_the_chrome_stores_links_are_taken() {
        let root = Folder::new("links");
        let shelf = Extensions::new(&root.0, &root.0);
        for link in [
            "",
            "https://example.com/detail/x/ddkjiahejlhfcafbddmgiahcphecmpfh",
            "https://microsoftedge.microsoft.com/addons/detail/x/odfafepnkmbhccpbejgmiehpchacaeak",
        ] {
            assert!(shelf.fetch(link, None).is_err(), "{link}");
        }
    }

    #[test]
    fn what_a_removed_one_saved_goes_and_the_rest_stays() {
        let root = Folder::new("sweep");
        let profiles = root.0.join("profiles");
        let shelf = Extensions::new(&root.0, &profiles);
        let (gone, kept) = ("a".repeat(32), "b".repeat(32));
        let saved = |id: &str| profiles.join("profile-default/Local Extension Settings").join(id);
        let seen = |id: &str| profiles.join("profile-default/dray-extensions").join(id);
        for id in [&gone, &kept] {
            std::fs::create_dir_all(shelf.manager.root().join(id)).unwrap();
            std::fs::create_dir_all(saved(id)).unwrap();
            std::fs::create_dir_all(seen(id).parent().unwrap()).unwrap();
            std::fs::write(seen(id), "1.0").unwrap();
        }

        // Nothing goes on the word of a list that can't be read.
        std::fs::write(&shelf.list, "{").unwrap();
        shelf.sweep();
        assert!(saved(&gone).exists());

        let list = serde_json::json!([{ "id": kept, "directory": "", "enabled": true, "source": "store" }]);
        std::fs::write(&shelf.list, list.to_string()).unwrap();
        assert_eq!(shelf.read().len(), 1, "the shape the client reads");
        shelf.sweep();
        assert!(!seen(&gone).exists() && seen(&kept).exists());
        assert!(!saved(&gone).exists() && !shelf.manager.root().join(&gone).exists());
        assert!(saved(&kept).exists() && shelf.manager.root().join(&kept).exists());
    }

    #[test]
    fn a_store_page_is_about_the_extension_it_names() {
        let id = "nngceckbapebfimnlniiiahkandclblb";
        assert_eq!(store_page(&page_in_store(id)).as_deref(), Some(id));
        for url in [
            format!("{STORE}detail/bitwarden-password-manage/{id}?hl=en"),
            format!("{STORE}detail/bitwarden/{id}/reviews"),
        ] {
            assert_eq!(store_page(&url).as_deref(), Some(id), "{url}");
        }
        for url in [
            STORE.to_string(),
            format!("{STORE}category/extensions?x=detail/{id}"),
            format!("https://chromewebstore.google.com.example.com/detail/{id}"),
            format!("https://example.com/#{STORE}detail/{id}"),
            id.into(),
        ] {
            assert_eq!(store_page(&url), None, "{url}");
        }
    }

    #[test]
    fn a_pin_stays_until_it_is_taken_out_or_its_extension_goes() {
        let root = Folder::new("pins");
        let (one, two) = ("a".repeat(32), "b".repeat(32));
        let shelf = || Extensions::new(&root.0, &root.0);
        let listed = |id: &String| serde_json::json!({ "id": id, "directory": "", "enabled": true, "source": "store" });
        std::fs::write(
            shelf().list,
            serde_json::json!([listed(&one), listed(&two)]).to_string(),
        )
        .unwrap();
        for id in [&two, &one, &two, &"c".repeat(32)] {
            shelf().pin(id, true).unwrap();
        }
        assert_eq!(
            shelf().pinned(),
            [one.clone(), two.clone()],
            "read again, as after a restart"
        );
        shelf().pin(&one, false).unwrap();
        shelf().remove(&two).unwrap();
        assert!(shelf().pinned().is_empty());
        std::fs::write(shelf().pins, "{").unwrap();
        assert!(shelf().pinned().is_empty());
    }

    #[test]
    fn what_an_extension_may_do_is_said_once() {
        let asks = ["storage", "tabs", "nativeMessaging", "debugger"].map(String::from);
        let sites = ["https://*.example.com/*".to_string()];
        let said = words(&[ExtensionAccess::SomeSites, ExtensionAccess::Activity], &sites, &asks);
        assert_eq!(
            said,
            [
                "Read and change your data on https://*.example.com/*",
                "Read your browsing history",
                "Talk to apps on this computer",
                "Use debugger"
            ]
        );
    }
}
