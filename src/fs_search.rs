use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};

pub(crate) const MAX_RESULTS: usize = 50;
// shortcut: stop after this many name matches per query; upgrade to a persistent index if it caps results.
const MAX_CANDIDATES: usize = 4_000;
const MAX_DEPTH: usize = 24;
const MAX_CACHED_DIRECTORIES: usize = 4_096;

struct CachedEntry {
    path: PathBuf,
    name: String,
    is_dir: bool,
}

struct CachedDirectory {
    modified: Option<SystemTime>,
    entries: Vec<CachedEntry>,
}

fn directory_cache() -> &'static Mutex<HashMap<PathBuf, CachedDirectory>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, CachedDirectory>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn read_directory(directory: &Path) -> Vec<CachedEntry> {
    let modified = std::fs::metadata(directory)
        .and_then(|metadata| metadata.modified())
        .ok();
    {
        let cache = directory_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(cached) = cache.get(directory)
            && cached.modified == modified
            && modified.is_some()
        {
            return cached
                .entries
                .iter()
                .map(|entry| CachedEntry {
                    path: entry.path.clone(),
                    name: entry.name.clone(),
                    is_dir: entry.is_dir,
                })
                .collect();
        }
    }
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let entries = entries
        .flatten()
        .filter_map(|entry| {
            let kind = entry.file_type().ok()?;
            if kind.is_symlink() {
                return None;
            }
            Some(CachedEntry {
                path: entry.path(),
                name: entry.file_name().to_string_lossy().into_owned(),
                is_dir: kind.is_dir(),
            })
        })
        .collect::<Vec<_>>();
    if modified.is_some() {
        let mut cache = directory_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if cache.len() >= MAX_CACHED_DIRECTORIES {
            cache.clear();
        }
        cache.insert(
            directory.to_path_buf(),
            CachedDirectory {
                modified,
                entries: entries
                    .iter()
                    .map(|entry| CachedEntry {
                        path: entry.path.clone(),
                        name: entry.name.clone(),
                        is_dir: entry.is_dir,
                    })
                    .collect(),
            },
        );
    }
    entries
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum SearchBackend {
    #[default]
    Live,
    Everything,
}

impl SearchBackend {
    pub(crate) const ALL: [Self; 2] = [Self::Live, Self::Everything];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Everything => "everything",
        }
    }

    pub(crate) fn from_stored(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|backend| backend.as_str() == value)
    }

    pub(crate) fn index(self) -> i32 {
        Self::ALL
            .iter()
            .position(|backend| *backend == self)
            .unwrap_or(0) as i32
    }

    pub(crate) fn from_index(index: i32) -> Option<Self> {
        usize::try_from(index)
            .ok()
            .and_then(|index| Self::ALL.get(index).copied())
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Live => "Interno",
            Self::Everything => "Everything",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct FsHit {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    pub(crate) is_dir: bool,
}

pub(crate) fn tokens(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

fn lower_path(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

fn matches(hit: &FsHit, tokens: &[String]) -> bool {
    let path = lower_path(&hit.path);
    tokens.iter().all(|token| path.contains(token))
}

fn name_matches(hit: &FsHit, tokens: &[String]) -> bool {
    let name = hit.name.to_lowercase();
    tokens.iter().all(|token| name.contains(token))
}

pub(crate) fn rank(hits: Vec<FsHit>, query: &str, max_results: usize) -> Vec<FsHit> {
    let tokens = tokens(query);
    if tokens.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<FsHit> = hits
        .into_iter()
        .filter(|hit| matches(hit, &tokens))
        .collect();
    hits.sort_by(|left, right| {
        (
            !name_matches(left, &tokens),
            lower_path(&left.path).len(),
            lower_path(&left.path),
        )
            .cmp(&(
                !name_matches(right, &tokens),
                lower_path(&right.path).len(),
                lower_path(&right.path),
            ))
    });
    hits.truncate(max_results);
    hits
}

pub(crate) fn under_roots(path: &str, roots: &[String]) -> bool {
    let path = path.replace('/', "\\").to_lowercase();
    roots.iter().any(|root| {
        let root = root.replace('/', "\\").to_lowercase();
        let root = root.trim_end_matches('\\');
        path == root
            || path
                .strip_prefix(root)
                .is_some_and(|rest| rest.starts_with('\\'))
    })
}

pub(crate) fn search_live(roots: &[String], query: &str, cancelled: &AtomicBool) -> Vec<FsHit> {
    let query_tokens = tokens(query);
    if query_tokens.is_empty() {
        return Vec::new();
    }
    let mut candidates = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = roots
        .iter()
        .map(PathBuf::from)
        .filter(|root| root.is_dir())
        .map(|root| (root, 0))
        .collect();
    while let Some((directory, depth)) = stack.pop() {
        if cancelled.load(Ordering::Relaxed) {
            return Vec::new();
        }
        if depth > MAX_DEPTH {
            continue;
        }
        for entry in read_directory(&directory) {
            if cancelled.load(Ordering::Relaxed) {
                return Vec::new();
            }
            let hit = FsHit {
                path: entry.path.clone(),
                name: entry.name,
                is_dir: entry.is_dir,
            };
            if matches(&hit, &query_tokens) {
                candidates.push(hit);
                if candidates.len() >= MAX_CANDIDATES {
                    return rank(candidates, query, MAX_RESULTS);
                }
            }
            if entry.is_dir {
                stack.push((entry.path, depth + 1));
            }
        }
    }
    rank(candidates, query, MAX_RESULTS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("shortcutbuddy-fs-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn hit(path: &str, is_dir: bool) -> FsHit {
        FsHit {
            path: PathBuf::from(path),
            name: Path::new(path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            is_dir,
        }
    }

    #[test]
    fn backends_round_trip_through_stored_values_and_indices() {
        for backend in SearchBackend::ALL {
            assert_eq!(SearchBackend::from_stored(backend.as_str()), Some(backend));
            assert_eq!(SearchBackend::from_index(backend.index()), Some(backend));
        }
        assert_eq!(SearchBackend::default(), SearchBackend::Live);
        assert_eq!(SearchBackend::from_stored("unknown"), None);
        assert_eq!(SearchBackend::from_index(2), None);
    }

    #[test]
    fn rank_prefers_name_matches_then_shorter_paths_and_drops_non_matches() {
        let hits = vec![
            hit(
                "C:\\Users\\me\\Documents\\archive\\report-final-v2.pdf",
                false,
            ),
            hit("C:\\Users\\me\\Documents\\report.md", false),
            hit("C:\\Users\\me\\Documents\\notes.txt", false),
            hit("C:\\report", true),
        ];
        let ranked = rank(hits, "  REPORT ", 2);
        let names: Vec<&str> = ranked.iter().map(|hit| hit.name.as_str()).collect();
        assert_eq!(names, ["report", "report.md"]);
        assert_eq!(rank(vec![hit("C:\\a\\b.txt", false)], "   ", 5), Vec::new());
    }

    #[test]
    fn under_roots_requires_a_folder_boundary_and_ignores_case() {
        let roots = vec!["C:\\Users\\Me\\Documents\\".into()];
        assert!(under_roots("c:/users/me/documents/report.pdf", &roots));
        assert!(under_roots("C:\\Users\\Me\\Documents", &roots));
        assert!(!under_roots(
            "C:\\Users\\Me\\DocumentsOld\\report.pdf",
            &roots
        ));
        assert!(!under_roots("C:\\Users\\Me\\Desktop\\report.pdf", &roots));
    }

    #[test]
    fn live_search_matches_tokens_in_name_or_path_and_skips_missing_roots() {
        let root = temp_dir("live");
        let nested = root.join("project").join("src");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("main.rs"), "fn main() {}").unwrap();
        std::fs::write(root.join("notes.txt"), "notes").unwrap();
        let roots = vec![
            root.to_string_lossy().into_owned(),
            root.join("missing").to_string_lossy().into_owned(),
        ];
        let cancelled = AtomicBool::new(false);

        let by_name = search_live(&roots, "MAIN", &cancelled);
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].name, "main.rs");
        assert!(!by_name[0].is_dir);

        let by_path = search_live(&roots, "src main", &cancelled);
        assert_eq!(by_path.len(), 1);
        assert_eq!(by_path[0].name, "main.rs");

        let matching_project = search_live(&roots, "project", &cancelled);
        assert!(
            matching_project
                .iter()
                .any(|hit| hit.is_dir && hit.name == "project")
        );
        assert!(
            matching_project
                .iter()
                .any(|hit| !hit.is_dir && hit.name == "main.rs")
        );

        assert!(search_live(&roots, "nope", &cancelled).is_empty());
        assert!(search_live(&roots, "", &cancelled).is_empty());

        cancelled.store(true, Ordering::Relaxed);
        assert!(search_live(&roots, "main", &cancelled).is_empty());

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn cached_directory_listings_follow_file_changes() {
        let root = temp_dir("cache");
        let cancelled = AtomicBool::new(false);
        let roots = vec![root.to_string_lossy().into_owned()];
        assert!(search_live(&roots, "alpha", &cancelled).is_empty());
        // Directory timestamps use the system clock tick; wait for a distinct value.
        let tick = std::time::Duration::from_millis(40);
        std::thread::sleep(tick);

        std::fs::write(root.join("alpha.txt"), "a").unwrap();
        std::thread::sleep(tick);
        assert_eq!(search_live(&roots, "alpha", &cancelled).len(), 1);

        std::fs::write(root.join("alpha-two.txt"), "b").unwrap();
        std::thread::sleep(tick);
        assert_eq!(search_live(&roots, "alpha", &cancelled).len(), 2);

        std::fs::remove_file(root.join("alpha.txt")).unwrap();
        std::thread::sleep(tick);
        let hits = search_live(&roots, "alpha", &cancelled);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "alpha-two.txt");

        std::fs::remove_dir_all(&root).unwrap();
    }
}
