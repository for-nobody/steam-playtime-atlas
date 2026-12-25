use super::dual_logs::identify;
pub use super::keyvalues::FormatIssue;
use super::keyvalues::{Object, Value, parse};
use super::local_path::{LocalDirectory, PathIssue};
use super::log_events::AppIdentity;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::OsStr;
use std::fmt;
use std::io::Read;
use std::path::Path;

const MAX_LIBRARIES: usize = 64;
pub(crate) const MAX_APPS: usize = 4096;
const MAX_LIBRARY_BYTES: usize = 1024 * 1024;
const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;
const MAX_MANIFEST_OPENS: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum MetadataIssue {
    Path(PathIssue),
    Format(FormatIssue),
    FileTooLarge,
    BatchLimit,
    IdentityMismatch,
    EmptyName,
    Interrupted,
}

#[derive(Debug, Default)]
pub struct NameDiagnostics {
    pub libraries: usize,
    pub duplicate_libraries: usize,
    pub manifest_opens: usize,
    pub bytes_read: usize,
    pub issues: BTreeMap<MetadataIssue, usize>,
}

impl NameDiagnostics {
    fn issue(&mut self, issue: MetadataIssue) {
        *self.issues.entry(issue).or_default() += 1;
    }
}

struct Library {
    main: bool,
    steamapps: LocalDirectory,
}

pub struct LibrarySet {
    libraries: Vec<Library>,
    pub discovery: NameDiagnostics,
}

impl LibrarySet {
    pub fn discover(root: &LocalDirectory) -> Self {
        let mut inventory = Self {
            libraries: Vec::new(),
            discovery: NameDiagnostics {
                libraries: 1,
                ..Default::default()
            },
        };
        let main = match root.open_directory(OsStr::new("steamapps")) {
            Ok(main) => main,
            Err(issue) => {
                inventory.discovery.issue(MetadataIssue::Path(issue));
                return inventory;
            }
        };
        let mut identities = HashSet::new();
        identities.extend(identify(main.handle()));
        let mut budget = MAX_LIBRARY_BYTES + 1;
        let folders = read_metadata(
            &main,
            OsStr::new("libraryfolders.vdf"),
            MAX_LIBRARY_BYTES,
            &mut budget,
            &mut inventory.discovery,
        );
        inventory.libraries.push(Library {
            main: true,
            steamapps: main,
        });
        // An isolated launch must not follow additional library roots named
        // by a manifest outside the caller's explicitly selected source.
        #[cfg(not(test))]
        if crate::lifecycle::isolated::requested() {
            return inventory;
        }
        let folders = match folders.and_then(|bytes| parse(&bytes).map_err(MetadataIssue::Format)) {
            Ok(folders) => folders,
            Err(issue) => {
                inventory.discovery.issue(issue);
                return inventory;
            }
        };
        let folders = match folders.field("libraryfolders").and_then(Value::object) {
            Ok(folders) => folders,
            Err(issue) => {
                inventory.discovery.issue(MetadataIssue::Format(issue));
                return inventory;
            }
        };
        let mut paths = Vec::new();
        for (index, entry) in &folders.0 {
            if index.is_empty() || !index.bytes().all(|byte| byte.is_ascii_digit()) {
                continue;
            }
            let path = match entry {
                Value::Text(path) => Ok(path.as_str()),
                Value::Object(entry) => entry.field("path").and_then(Value::text),
            };
            match path {
                Ok(path) => paths.push(path),
                Err(issue) => inventory.discovery.issue(MetadataIssue::Format(issue)),
            }
        }
        paths.sort_unstable();
        // Limit path opening attempts even if every candidate is malformed or a duplicate.
        if paths.len() > MAX_LIBRARIES {
            inventory.discovery.issue(MetadataIssue::BatchLimit);
        }
        for path in paths.into_iter().take(MAX_LIBRARIES) {
            let steamapps = LocalDirectory::open(Path::new(path))
                .and_then(|root| root.open_directory(OsStr::new("steamapps")));
            match steamapps {
                Ok(steamapps) => {
                    if identify(steamapps.handle()).is_some_and(|id| !identities.insert(id)) {
                        inventory.discovery.duplicate_libraries += 1;
                        continue;
                    }
                    inventory.discovery.libraries += 1;
                    inventory.libraries.push(Library {
                        main: false,
                        steamapps,
                    });
                }
                Err(issue) => inventory.discovery.issue(MetadataIssue::Path(issue)),
            }
        }
        inventory
    }

    pub fn resolve(
        &self,
        apps: impl IntoIterator<Item = AppIdentity>,
        inputs: &NameInputs,
    ) -> NameReport {
        let mut output = NameReport::default();
        let mut budget = MAX_BATCH_BYTES;
        for app in apps {
            if output.apps.contains_key(&app) {
                continue;
            }
            if output.apps.len() == MAX_APPS {
                output.diagnostics.issue(MetadataIssue::BatchLimit);
                break;
            }
            let entry = if let Some(alias) = provided(&inputs.aliases, app) {
                ResolvedName::new(alias, NameSource::Alias)
            } else if let Some(name) = self.manifest_name(app, &mut budget, &mut output.diagnostics)
            {
                name
            } else if let Some(cache) = provided(&inputs.verified_cache, app) {
                ResolvedName::new(cache, NameSource::VerifiedCache)
            } else if let Some(old) = provided(&inputs.known_names, app) {
                ResolvedName::new(old, NameSource::KnownName)
            } else {
                ResolvedName::new(
                    match app {
                        AppIdentity::Steam(id) => format!("AppID {id}"),
                        AppIdentity::UnverifiedUnsigned(id) => format!("Unverified AppID {id}"),
                        AppIdentity::UnverifiedNegative(id) => format!("Unverified AppID {id}"),
                    },
                    NameSource::Placeholder,
                )
            };
            output.apps.insert(app, entry);
        }
        output
    }

    fn manifest_name(
        &self,
        identity: AppIdentity,
        budget: &mut usize,
        diagnostics: &mut NameDiagnostics,
    ) -> Option<ResolvedName> {
        let AppIdentity::Steam(id) = identity else {
            return None;
        };
        let filename = format!("appmanifest_{id}.acf");
        let mut names = BTreeSet::new();
        let mut main = None;
        for library in &self.libraries {
            if diagnostics.manifest_opens == MAX_MANIFEST_OPENS || *budget == 0 {
                diagnostics.issue(MetadataIssue::BatchLimit);
                break;
            }
            diagnostics.manifest_opens += 1;
            let parsed = read_metadata(
                &library.steamapps,
                OsStr::new(&filename),
                MAX_MANIFEST_BYTES,
                budget,
                diagnostics,
            )
            .and_then(|bytes| parse(&bytes).map_err(MetadataIssue::Format))
            .and_then(|parsed| manifest_name(&parsed, id));
            match parsed {
                Ok(name) => {
                    if library.main {
                        main = Some(name.clone());
                    }
                    names.insert(name);
                }
                Err(issue) => diagnostics.issue(issue),
            }
        }
        let conflicting_manifests = names.len() > 1;
        main.or_else(|| names.into_iter().next())
            .map(|text| ResolvedName {
                text,
                source: NameSource::Manifest,
                conflicting_manifests,
            })
    }
}

#[derive(Default)]
pub struct NameInputs {
    pub aliases: BTreeMap<AppIdentity, String>,
    pub verified_cache: BTreeMap<AppIdentity, String>,
    pub known_names: BTreeMap<AppIdentity, String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NameSource {
    Alias,
    Manifest,
    VerifiedCache,
    KnownName,
    Placeholder,
}

#[derive(Clone, Eq, PartialEq)]
pub struct ResolvedName {
    pub text: String,
    pub source: NameSource,
    pub conflicting_manifests: bool,
}

impl ResolvedName {
    fn new(text: String, source: NameSource) -> Self {
        Self {
            text,
            source,
            conflicting_manifests: false,
        }
    }
}

impl fmt::Debug for ResolvedName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResolvedName")
            .field("source", &self.source)
            .field("conflicting_manifests", &self.conflicting_manifests)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Default)]
pub struct NameReport {
    pub apps: BTreeMap<AppIdentity, ResolvedName>,
    pub diagnostics: NameDiagnostics,
}

fn provided(names: &BTreeMap<AppIdentity, String>, app: AppIdentity) -> Option<String> {
    names.get(&app).filter(|name| valid_name(name)).cloned()
}

fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.contains('\0') && name.len() <= 4096
}

fn manifest_name(document: &Object, id: u32) -> Result<String, MetadataIssue> {
    let state = document
        .field("AppState")
        .and_then(Value::object)
        .map_err(MetadataIssue::Format)?;
    let actual = state
        .field("appid")
        .and_then(Value::text)
        .map_err(MetadataIssue::Format)?;
    if actual.is_empty()
        || !actual.bytes().all(|byte| byte.is_ascii_digit())
        || actual.parse::<u32>() != Ok(id)
    {
        return Err(MetadataIssue::IdentityMismatch);
    }
    let name = state
        .field("name")
        .and_then(Value::text)
        .map_err(MetadataIssue::Format)?;
    if !valid_name(name) {
        return Err(MetadataIssue::EmptyName);
    }
    Ok(name.to_owned())
}

fn read_metadata(
    directory: &LocalDirectory,
    name: &OsStr,
    limit: usize,
    budget: &mut usize,
    diagnostics: &mut NameDiagnostics,
) -> Result<Vec<u8>, MetadataIssue> {
    let file = directory.open_file(name).map_err(MetadataIssue::Path)?;
    let allowed = limit.min(*budget);
    let length = file
        .metadata()
        .map_err(|_| MetadataIssue::Interrupted)?
        .len();
    if length > limit as u64 {
        return Err(MetadataIssue::FileTooLarge);
    }
    if length > allowed as u64 {
        return Err(MetadataIssue::BatchLimit);
    }
    let mut bytes = Vec::new();
    let result = file.take(allowed as u64 + 1).read_to_end(&mut bytes);
    diagnostics.bytes_read += bytes.len();
    *budget = budget.saturating_sub(bytes.len());
    result.map_err(|_| MetadataIssue::Interrupted)?;
    if bytes.len() > limit {
        return Err(MetadataIssue::FileTooLarge);
    }
    if bytes.len() > allowed {
        return Err(MetadataIssue::BatchLimit);
    }
    Ok(bytes)
}
