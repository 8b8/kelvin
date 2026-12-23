use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

const MIN_BODY_LINES: usize = 6;

pub fn run(args: &[&str]) -> ExitCode {
    if !args.is_empty() {
        eprintln!("usage: cargo xtask dup-fn");
        return ExitCode::FAILURE;
    }
    let root = top_level();
    let files = listed_sources(&root);
    let entries = listed_keys(&root);
    let problems = evaluate(&files, &entries);
    for problem in &problems {
        println!("{problem}");
    }
    println!("dup-fn: {} problems", problems.len());
    if problems.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn top_level() -> PathBuf {
    let shown = Command::new("git").args(["rev-parse", "--show-toplevel"]).output().expect("git names the worktree of the current directory");
    PathBuf::from(String::from_utf8(shown.stdout).expect("git prints a UTF-8 path").trim_end())
}

pub(crate) fn listed_sources(root: &PathBuf) -> Vec<(String, String)> {
    let shown = Command::new("git")
        .current_dir(root)
        .args(["ls-files", "--cached", "--others", "--exclude-standard", "--", "*.rs"])
        .output()
        .expect("git lists the Rust files");
    let names = String::from_utf8(shown.stdout).expect("git prints UTF-8 paths");
    let mut found = Vec::new();
    for name in names.lines().filter(|name| !name.starts_with("vendor/")) {
        if let Ok(text) = std::fs::read_to_string(root.join(name)) {
            found.push((name.to_string(), text));
        }
    }
    found
}

fn listed_keys(root: &PathBuf) -> Vec<String> {
    let path = root.join("xtask/checks/dup-fn.txt");
    let Ok(text) = std::fs::read_to_string(&path) else { return Vec::new() };
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| line.split('\t').next().unwrap_or(line).to_string())
        .collect()
}

fn evaluate(files: &[(String, String)], entries: &[String]) -> Vec<String> {
    let mut by_body: HashMap<String, Vec<String>> = HashMap::new();
    for (path, source) in files {
        if is_test_file(path) {
            continue;
        }
        let excluded = test_lines(source);
        for function in functions_of(source) {
            if excluded.contains(&function.line) || function.body_lines < MIN_BODY_LINES {
                continue;
            }
            by_body.entry(function.normalised).or_default().push(format!("{path}::{}", function.name));
        }
    }
    let mut pairs: Vec<String> = Vec::new();
    for owners in by_body.values() {
        let mut uniq: Vec<&String> = owners.iter().collect::<HashSet<_>>().into_iter().collect();
        uniq.sort();
        for (index, first) in uniq.iter().enumerate() {
            for second in &uniq[index + 1..] {
                pairs.push(format!("{first}|{second}"));
            }
        }
    }
    pairs.sort();
    pairs.dedup();
    let mut problems = Vec::new();
    for pair in &pairs {
        if !entries.contains(pair) {
            problems.push(format!("{pair}: two functions with one body, not in xtask/checks/dup-fn.txt"));
        }
    }
    for key in entries {
        if !pairs.contains(key) {
            problems.push(format!("{key}: remove the stale entry"));
        }
    }
    problems
}

fn is_test_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == "tests.rs" || name.ends_with("_tests.rs") || path.contains("/tests/")
}

fn test_lines(source: &str) -> HashSet<usize> {
    let lines: Vec<&str> = source.lines().collect();
    let mut excluded = HashSet::new();
    let mut index = 0;
    while index < lines.len() {
        let trimmed = lines[index].trim_start();
        let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
        if trimmed.starts_with("#[cfg(") && compact.contains("test)") && index + 1 < lines.len() {
            let mut scan = index + 1;
            let mut depth = 0_i32;
            let mut opened = false;
            while scan < lines.len() && scan <= index + 4 {
                if lines[scan].contains('{') {
                    opened = true;
                    break;
                }
                if lines[scan].trim_end().ends_with(';') {
                    break;
                }
                scan += 1;
            }
            if opened {
                while scan < lines.len() {
                    depth += lines[scan].matches('{').count() as i32 - lines[scan].matches('}').count() as i32;
                    excluded.insert(scan + 1);
                    scan += 1;
                    if depth <= 0 {
                        break;
                    }
                }
                index = scan;
                continue;
            }
        }
        index += 1;
    }
    excluded
}

struct Function {
    name: String,
    line: usize,
    body_lines: usize,
    normalised: String,
}

fn functions_of(source: &str) -> Vec<Function> {
    let bytes = source.as_bytes();
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if let Some(skip) = past_literal(source, at) {
            at = skip;
            continue;
        }
        if word_at(source, at, "fn") {
            if let Some(function) = function_at(source, at) {
                at = function.0;
                found.push(function.1);
                continue;
            }
        }
        at += source[at..].chars().next().map_or(1, |c| c.len_utf8());
    }
    found
}

fn function_at(source: &str, fn_at: usize) -> Option<(usize, Function)> {
    let name_at = skip_spaces_and_comments(source, fn_at + 2);
    let (name, name_end) = following_word(source, name_at)?;
    let params_open = source[name_end..].find('(').map(|offset| name_end + offset)?;
    let params_close = matching_delimiter(source, params_open, '(', ')')?;
    let params = &source[params_open + 1..params_close];
    let mut cursor = skip_spaces_and_comments(source, params_close + 1);
    loop {
        match source[cursor..].chars().next()? {
            ';' => return None,
            '{' => break,
            c => cursor = skip_spaces_and_comments(source, cursor + c.len_utf8()),
        }
    }
    let body_close = matching_delimiter(source, cursor, '{', '}')?;
    let body = &source[cursor + 1..body_close];
    let normalised = normalised_body(body, &param_names(params));
    let body_lines = body.lines().filter(|line| !line.trim().is_empty()).count();
    let line = source[..fn_at].matches('\n').count() + 1;
    Some((body_close + 1, Function { name: name.to_string(), line, body_lines, normalised }))
}

fn param_names(params: &str) -> Vec<String> {
    let mut names = Vec::new();
    let (mut depth, mut start) = (0_i32, 0_usize);
    let mut segments: Vec<&str> = Vec::new();
    for (index, c) in params.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                segments.push(&params[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    segments.push(&params[start..]);
    for segment in segments {
        let mut pattern = segment.trim();
        while let Some(stripped) = pattern.strip_prefix("mut ") {
            pattern = stripped.trim_start();
        }
        if pattern.contains("self") && !pattern.contains(':') {
            names.push("self".to_string());
            continue;
        }
        let head = pattern.split(':').next().unwrap_or("").trim();
        if head != "_" && !head.is_empty() && head.chars().all(|c| c.is_alphanumeric() || c == '_') && !head.starts_with(|c: char| c.is_ascii_digit()) {
            names.push(head.to_string());
        }
    }
    names
}

fn normalised_body(body: &str, params: &[String]) -> String {
    let mut renamed = String::with_capacity(body.len());
    let bytes = body.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        let word_end = at + bytes[at..].iter().take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_').count();
        if word_end > at && body[at..].starts_with(|c: char| c.is_alphabetic() || c == '_') {
            let word = &body[at..word_end];
            match params.iter().position(|name| name == word) {
                Some(index) => renamed.push_str(&format!("${index}")),
                None => renamed.push_str(word),
            }
            at = word_end;
        } else {
            let c = body[at..].chars().next().unwrap_or(' ');
            renamed.push(c);
            at += c.len_utf8();
        }
    }
    renamed.chars().filter(|c| !c.is_whitespace()).collect()
}

fn word_at(source: &str, at: usize, word: &str) -> bool {
    if !source[at..].starts_with(word) {
        return false;
    }
    let before_ok = at == 0 || !(source.as_bytes()[at - 1].is_ascii_alphanumeric() || source.as_bytes()[at - 1] == b'_');
    let after_ok = source[at + word.len()..].chars().next().is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
    before_ok && after_ok
}

fn following_word(source: &str, at: usize) -> Option<(&str, usize)> {
    let start = source[at..].find(|c: char| c.is_alphabetic() || c == '_').map(|offset| at + offset)?;
    let end = source[start..].find(|c: char| !(c.is_alphanumeric() || c == '_')).map_or(source.len(), |offset| start + offset);
    Some((&source[start..end], end))
}

fn skip_spaces_and_comments(source: &str, mut at: usize) -> usize {
    loop {
        while source.get(at..).is_some_and(|rest| rest.starts_with(char::is_whitespace)) {
            at += source[at..].chars().next().map_or(1, |c| c.len_utf8());
        }
        if source[at..].starts_with("//") {
            at = source[at..].find('\n').map_or(source.len(), |offset| at + offset);
        } else if source[at..].starts_with("/*") {
            at = source[at + 2..].find("*/").map_or(source.len(), |offset| at + 2 + offset + 2);
        } else {
            return at;
        }
    }
}

fn matching_delimiter(source: &str, open: usize, opening: char, closing: char) -> Option<usize> {
    let bytes = source.as_bytes();
    let (mut depth, mut at) = (0_i32, open);
    while at < bytes.len() {
        if let Some(skip) = past_literal(source, at) {
            at = skip;
            continue;
        }
        match bytes[at] as char {
            c if c == opening => depth += 1,
            c if c == closing => {
                depth -= 1;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
        at += source[at..].chars().next().map_or(1, |c| c.len_utf8());
    }
    None
}

pub(crate) fn past_literal(source: &str, at: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    match bytes[at] {
        b'"' => {
            let mut cursor = at + 1;
            while cursor < bytes.len() {
                match bytes[cursor] {
                    b'\\' => cursor += 2,
                    b'"' => return Some(cursor + 1),
                    _ => cursor += 1,
                }
            }
            Some(bytes.len())
        }
        b'\'' => past_char_or_lifetime(source, at),
        b'/' if bytes.get(at + 1) == Some(&b'/') => Some(source[at..].find('\n').map_or(source.len(), |offset| at + offset)),
        b'/' if bytes.get(at + 1) == Some(&b'*') => {
            let (mut depth, mut cursor) = (0, at);
            while cursor < bytes.len() {
                if bytes[cursor..].starts_with(b"/*") {
                    depth += 1;
                    cursor += 2;
                } else if bytes[cursor..].starts_with(b"*/") {
                    depth -= 1;
                    cursor += 2;
                    if depth == 0 {
                        return Some(cursor);
                    }
                } else {
                    cursor += 1;
                }
            }
            Some(bytes.len())
        }
        byte if byte.is_ascii_alphabetic() || byte == b'_' => {
            let end = at + bytes[at..].iter().take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'_').count();
            if matches!(&source[at..end], "r" | "br" | "cr") {
                let hashes = bytes[end..].iter().take_while(|byte| **byte == b'#').count();
                if bytes.get(end + hashes) == Some(&b'"') {
                    let mut cursor = end + hashes + 1;
                    while cursor < bytes.len() {
                        if bytes[cursor] == b'"' && bytes[cursor + 1..].iter().take(hashes).all(|next| *next == b'#') {
                            return Some(cursor + 1 + hashes);
                        }
                        cursor += 1;
                    }
                    return Some(bytes.len());
                }
            }
            None
        }
        _ => None,
    }
}

fn past_char_or_lifetime(source: &str, at: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    if bytes.get(at + 1) == Some(&b'\\') {
        return source[at + 3..].find('\'').map(|close| at + 3 + close + 1);
    }
    let inner = source[at + 1..].chars().next()?;
    let close = at + 1 + inner.len_utf8();
    if bytes.get(close) == Some(&b'\'') { Some(close + 1) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evaluate_one(source: &str) -> Vec<String> {
        evaluate(&[("fixture.rs".to_string(), source.to_string())], &[])
    }

    #[test]
    fn copied_bodies_with_other_parameter_names_fail() {
        let source = "fn one(input: i32) -> i32 {\n let mut total = input;\n total += 1;\n total *= 3;\n total -= 2;\n total /= 2;\n total\n}\nfn two(value: i32) -> i32 {\n let mut total = value;\n total += 1;\n total *= 3;\n total -= 2;\n total /= 2;\n total\n}\n";
        let problems = evaluate_one(source);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("fixture.rs::one|fixture.rs::two"));
    }

    #[test]
    fn a_stale_entry_fails() {
        let entries = vec!["fixture.rs::gone|fixture.rs::also_gone".to_string()];
        let problems = evaluate(&[("fixture.rs".to_string(), "fn f() {}\n".to_string())], &entries);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("remove the stale entry"));
    }
}
