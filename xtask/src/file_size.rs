use std::path::PathBuf;
use std::process::{Command, ExitCode};

const LIMIT: usize = 1000;

pub fn run(args: &[&str]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("usage: cargo xtask file-size");
        return ExitCode::FAILURE;
    }
    let root = top_level();
    let files = listed_sources(&root);
    let (entries, broken) = listed_lengths(&root);
    let mut problems = evaluate(&files, &entries, LIMIT);
    problems.extend(broken);
    for problem in &problems {
        println!("{problem}");
    }
    println!("file-size: {} problems", problems.len());
    if problems.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn top_level() -> PathBuf {
    let shown = Command::new("git").args(["rev-parse", "--show-toplevel"]).output().expect("git names the worktree of the current directory");
    PathBuf::from(String::from_utf8(shown.stdout).expect("git prints a UTF-8 path").trim_end())
}

fn listed_sources(root: &PathBuf) -> Vec<(String, usize)> {
    let shown = Command::new("git")
        .current_dir(root)
        .args(["ls-files", "--cached", "--others", "--exclude-standard", "--", "*.rs"])
        .output()
        .expect("git lists the Rust files");
    let names = String::from_utf8(shown.stdout).expect("git prints UTF-8 paths");
    let mut sizes = Vec::new();
    for name in names.lines().filter(|name| !name.starts_with("vendor/")) {
        if let Ok(text) = std::fs::read_to_string(root.join(name)) {
            sizes.push((name.to_string(), text.lines().count()));
        }
    }
    sizes
}

fn listed_lengths(root: &PathBuf) -> (Vec<(String, usize)>, Vec<String>) {
    let path = root.join("xtask/checks/file-size.txt");
    let Ok(text) = std::fs::read_to_string(&path) else { return (Vec::new(), Vec::new()) };
    let mut entries = Vec::new();
    let mut problems = Vec::new();
    for line in text.lines().filter(|line| !line.is_empty()) {
        let mut fields = line.split('\t');
        let key = fields.next().unwrap_or_default().to_string();
        match fields.next().and_then(|field| field.parse::<usize>().ok()) {
            Some(length) => entries.push((key, length)),
            None => problems.push(format!("{key}: the entry holds no length")),
        }
    }
    (entries, problems)
}

fn evaluate(files: &[(String, usize)], entries: &[(String, usize)], limit: usize) -> Vec<String> {
    let mut problems = Vec::new();
    let mut matched = vec![false; entries.len()];
    for (path, lines) in files {
        let Some((index, allowed)) = entries.iter().enumerate().find(|(_, (key, _))| key == path).map(|(index, (_, length))| (index, *length)) else {
            if *lines > limit {
                problems.push(format!("{path}: {lines} lines, over {limit}, not listed with its present length"));
            }
            continue;
        };
        matched[index] = true;
        if *lines > limit && *lines > allowed {
            problems.push(format!("{path}: grew to {lines} lines, {allowed} listed"));
        } else if *lines > limit && *lines < allowed {
            problems.push(format!("{path}: {lines} lines now, lower the entry to {lines}"));
        } else if *lines <= limit {
            problems.push(format!("{path}: remove the stale entry, the file has {lines} lines"));
        }
    }
    for (index, (key, _)) in entries.iter().enumerate() {
        if !matched[index] {
            problems.push(format!("{key}: remove the stale entry"));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unlisted_long_file_fails() {
        let files = vec![("big.rs".to_string(), 1001)];
        let problems = evaluate(&files, &[], 1000);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("not listed"));
    }

    #[test]
    fn a_listed_file_that_grew_fails() {
        let files = vec![("big.rs".to_string(), 1300)];
        let entries = vec![("big.rs".to_string(), 1200)];
        let problems = evaluate(&files, &entries, 1000);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("grew to 1300"));
    }

    #[test]
    fn a_listed_file_that_shrank_fails_until_its_entry_is_lowered() {
        let files = vec![("big.rs".to_string(), 1100)];
        let entries = vec![("big.rs".to_string(), 1200)];
        let problems = evaluate(&files, &entries, 1000);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("lower the entry to 1100"));
    }

    #[test]
    fn a_stale_entry_fails() {
        let files = vec![("small.rs".to_string(), 40)];
        let entries = vec![("small.rs".to_string(), 40), ("gone.rs".to_string(), 1200)];
        let problems = evaluate(&files, &entries, 1000);
        assert_eq!(problems.len(), 2);
        assert!(problems.iter().all(|problem| problem.contains("remove the stale entry")));
    }
}
