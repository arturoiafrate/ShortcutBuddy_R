pub(crate) const MAX_RESULTS: usize = 50;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ProcessInfo {
    pub(crate) pid: u32,
    pub(crate) name: String,
    pub(crate) started: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum KillFailure {
    SelfProcess,
    Protected,
    NotFound,
    AccessDenied,
    Failed,
}

pub(crate) fn filter(
    processes: &[ProcessInfo],
    query: &str,
    max_results: usize,
) -> Vec<ProcessInfo> {
    let needle = query.trim().to_lowercase();
    let mut matches: Vec<ProcessInfo> = processes
        .iter()
        .filter(|process| needle.is_empty() || process.name.to_lowercase().contains(&needle))
        .cloned()
        .collect();
    matches.sort_by(|left, right| {
        let left_name = left.name.to_lowercase();
        let right_name = right.name.to_lowercase();
        (
            !needle.is_empty() && !left_name.starts_with(&needle),
            left_name,
            left.pid,
            left.started,
        )
            .cmp(&(
                !needle.is_empty() && !right_name.starts_with(&needle),
                right_name,
                right.pid,
                right.started,
            ))
    });
    matches.truncate(max_results);
    matches
}

pub(crate) fn completion(processes: &[ProcessInfo], partial: &str) -> String {
    let prefix = partial.trim().to_lowercase();
    if prefix.is_empty() {
        return String::new();
    }
    let mut names = processes
        .iter()
        .map(|process| process.name.as_str())
        .filter(|name| name.to_lowercase().starts_with(&prefix));
    let Some(first) = names.next() else {
        return String::new();
    };
    let mut common = first.to_lowercase();
    for name in names {
        let lower = name.to_lowercase();
        let shared = common
            .chars()
            .zip(lower.chars())
            .take_while(|(left, right)| left == right)
            .count();
        common = lower.chars().take(shared).collect();
    }
    let suffix: String = first.chars().skip(partial.trim().chars().count()).collect();
    let common_len = common.chars().count();
    suffix
        .chars()
        .take(common_len.saturating_sub(partial.trim().chars().count()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, name: &str) -> ProcessInfo {
        ProcessInfo {
            pid,
            name: name.into(),
            started: u64::from(pid),
        }
    }

    #[test]
    fn filter_lists_all_names_sorted_and_ranks_prefix_matches_first() {
        let processes = [
            process(2, "chrome.exe"),
            process(1, "notepad.exe"),
            process(3, "mychrome.exe"),
        ];
        let all = filter(&processes, "", 50);
        assert_eq!(
            all.iter()
                .map(|process| process.name.as_str())
                .collect::<Vec<_>>(),
            ["chrome.exe", "mychrome.exe", "notepad.exe"]
        );
        let filtered = filter(&processes, "chrome", 50);
        assert_eq!(filtered[0].pid, 2);
        assert_eq!(filtered[1].pid, 3);
        assert!(filter(&processes, "absent", 50).is_empty());
        assert_eq!(filter(&processes, "", 2).len(), 2);
    }

    #[test]
    fn completion_returns_unique_suffix_or_shared_prefix_case() {
        let processes = [
            process(1, "notepad.exe"),
            process(2, "notes.exe"),
            process(3, "chrome.exe"),
        ];
        assert_eq!(completion(&processes, "no"), "te");
        assert_eq!(completion(&processes, "notep"), "ad.exe");
        assert_eq!(completion(&processes, "ch"), "rome.exe");
        assert_eq!(completion(&processes, "x"), "");
        assert_eq!(completion(&processes, ""), "");
        let duplicates = [process(1, "chrome.exe"), process(2, "chrome.exe")];
        assert_eq!(completion(&duplicates, "chr"), "ome.exe");
    }
}
