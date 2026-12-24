// Port of wxWidgets 3.3.3 src/common/fileconf.cpp (wxFileConfig::Parse, FilterInValue, FilterInEntryName, SetPath,
// FindEntry, FindSubgroup, GetNextGroup, GetNextEntry, DeleteEntry, DoReadString, DoReadLong), src/common/config.cpp
// (wxConfigBase::Read, DoReadBool, DoReadDouble, wxExpandEnvVars) and src/common/arrstr.cpp (wxSplit), with the names
// case-insensitive as wxCONFIG_CASE_SENSITIVE is 0.
// wxWidgets is distributed under the wxWindows Library Licence, Version 3.1.

struct Group {
    name: String,
    parent: Option<usize>,
    entries: Vec<(String, String)>,
    groups: Vec<usize>,
}

pub struct WxFileConfig {
    groups: Vec<Group>,
    current: usize,
    project_dir: String,
}

use crate::ctext::eq_ignore_case as same_name;

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

fn filter_in_entry_name(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(escaped) => result.push(escaped),
                None => break,
            }
        } else {
            result.push(c);
        }
    }
    result
}

fn filter_in_value(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let quoted = chars.first() == Some(&'"');
    let mut result = String::with_capacity(text.len());
    let mut i = usize::from(quoted);
    while i < chars.len() {
        if chars[i] == '\\' {
            i += 1;
            let Some(&escaped) = chars.get(i) else { break };
            match escaped {
                'n' => result.push('\n'),
                'r' => result.push('\r'),
                't' => result.push('\t'),
                '\\' => result.push('\\'),
                '"' => result.push('"'),
                _ => {}
            }
        } else if chars[i] != '"' || !quoted {
            result.push(chars[i]);
        }
        i += 1;
    }
    result
}

fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\n' => {
                lines.push(&text[start..i]);
                start = i + 1;
            }
            b'\r' => {
                lines.push(&text[start..i]);
                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 1;
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < bytes.len() {
        lines.push(&text[start..]);
    }
    lines
}

pub fn split(text: &str, separator: char) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == separator {
            tokens.push(std::mem::take(&mut current));
        } else if c == '\\' {
            let Some(next) = chars.next() else {
                current.push(c);
                break;
            };
            if next != separator && next != '\\' {
                current.push(c);
            }
            current.push(next);
        } else {
            current.push(c);
        }
    }
    if !text.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn to_long(text: &str) -> Option<i32> {
    let trimmed = text.trim_end_matches(is_space).trim_start_matches(is_space);
    let digits = trimmed.strip_prefix('+').unwrap_or(trimmed);
    if digits.starts_with(['+', '-']) && trimmed.starts_with('+') {
        return None;
    }
    if cfg!(windows) { digits.parse::<i32>().ok() } else { digits.parse::<i64>().ok().map(|long| long as i32) }
}

fn to_c_double(text: &str) -> Option<f64> {
    let trimmed = text.trim_start_matches(is_space);
    let number = trimmed.strip_prefix('+').unwrap_or(trimmed);
    if number.is_empty() || number.starts_with(['+', '-']) && trimmed.starts_with('+') {
        return None;
    }
    number.parse::<f64>().ok()
}

impl WxFileConfig {
    pub fn parse(text: &str, project_dir: &str) -> WxFileConfig {
        let mut config = WxFileConfig {
            groups: vec![Group { name: String::new(), parent: None, entries: Vec::new(), groups: Vec::new() }],
            current: 0,
            project_dir: project_dir.to_string(),
        };
        for line in split_lines(text) {
            let line = line.trim_start_matches(is_space);
            if line.is_empty() || line.starts_with([';', '#']) {
                continue;
            }
            let chars: Vec<char> = line.chars().collect();
            if chars[0] == '[' {
                let mut end = 1;
                while end < chars.len() && chars[end] != ']' {
                    if chars[end] == '\\' {
                        end += 1;
                    }
                    end += 1;
                }
                if end >= chars.len() {
                    continue;
                }
                let name: String = chars[1..end].iter().collect();
                config.set_path(&format!("/{}", filter_in_entry_name(&name)));
                continue;
            }
            let mut end = 0;
            while end < chars.len() && chars[end] != '=' {
                if chars[end] == '\\' {
                    end += 1;
                    if end >= chars.len() {
                        break;
                    }
                }
                end += 1;
            }
            let key: String = chars[..end.min(chars.len())].iter().collect();
            let key = filter_in_entry_name(key.trim_end_matches(is_space));
            let mut at = end;
            while at < chars.len() && is_space(chars[at]) {
                at += 1;
            }
            if chars.get(at) != Some(&'=') {
                continue;
            }
            at += 1;
            while at < chars.len() && is_space(chars[at]) {
                at += 1;
            }
            let value: String = chars[at..].iter().collect();
            let value = filter_in_value(&value);
            let group = &mut config.groups[config.current];
            match group.entries.iter_mut().find(|(name, _)| same_name(name, &key)) {
                Some(entry) => entry.1 = value,
                None => group.entries.push((key, value)),
            }
        }
        config.current = 0;
        config
    }

    fn subgroup(&self, of: usize, name: &str) -> Option<usize> {
        self.groups[of].groups.iter().copied().find(|&child| same_name(&self.groups[child].name, name))
    }

    pub fn set_path(&mut self, path: &str) {
        let mut at = if path.starts_with('/') { 0 } else { self.current };
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." => at = self.groups[at].parent.unwrap_or(at),
                name => {
                    at = match self.subgroup(at, name) {
                        Some(child) => child,
                        None => {
                            self.groups.push(Group { name: name.to_string(), parent: Some(at), entries: Vec::new(), groups: Vec::new() });
                            let child = self.groups.len() - 1;
                            self.groups[at].groups.push(child);
                            child
                        }
                    };
                }
            }
        }
        self.current = at;
    }

    pub fn group_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.groups[self.current].groups.iter().map(|&child| self.groups[child].name.clone()).collect();
        names.sort_by_key(|name| name.to_lowercase());
        names
    }

    pub fn entry_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.groups[self.current].entries.iter().map(|(name, _)| name.clone()).collect();
        names.sort_by_key(|name| name.to_lowercase());
        names
    }

    pub fn delete_entry(&mut self, key: &str, group_if_empty_also: bool) -> bool {
        let group = &mut self.groups[self.current];
        let Some(index) = group.entries.iter().position(|(name, _)| same_name(name, key)) else { return false };
        group.entries.remove(index);
        if group_if_empty_also && group.entries.is_empty() && group.groups.is_empty() && let Some(parent) = group.parent {
            let deleted = self.current;
            self.groups[parent].groups.retain(|&child| child != deleted);
            self.current = parent;
        }
        true
    }

    fn read_raw(&self, key: &str) -> Option<&str> {
        self.groups[self.current].entries.iter().find(|(name, _)| same_name(name, key)).map(|(_, value)| value.as_str())
    }

    pub fn read_string(&self, key: &str) -> Option<String> {
        self.read_raw(key).map(|value| self.expand_env_vars(value))
    }

    pub fn read_long(&self, key: &str) -> Option<i32> {
        to_long(&self.read_string(key)?)
    }

    pub fn read_bool(&self, key: &str) -> Option<bool> {
        self.read_long(key).map(|value| value != 0)
    }

    pub fn read_double(&self, key: &str) -> Option<f64> {
        to_c_double(&self.read_string(key)?)
    }

    fn env(&self, name: &str) -> Option<String> {
        let project = if cfg!(windows) { name.eq_ignore_ascii_case("KIPRJMOD") } else { name == "KIPRJMOD" };
        if project { Some(self.project_dir.clone()) } else { std::env::var(name).ok() }
    }

    fn expand_env_vars(&self, text: &str) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut result = String::with_capacity(text.len());
        let mut n = 0;
        while n < chars.len() {
            let c = chars[n];
            if c == '$' || (cfg!(windows) && c == '%') {
                let bracket = if c == '%' {
                    Some('%')
                } else if n == chars.len() - 1 {
                    None
                } else {
                    match chars[n + 1] {
                        '(' => {
                            n += 1;
                            Some(')')
                        }
                        '{' => {
                            n += 1;
                            Some('}')
                        }
                        _ => None,
                    }
                };
                let mut m = n + 1;
                while m < chars.len() && (chars[m].is_alphanumeric() || chars[m] == '_') {
                    m += 1;
                }
                let name: String = chars[n + 1..m].iter().collect();
                let expanded = match self.env(&name) {
                    Some(value) => {
                        result.push_str(&value);
                        true
                    }
                    None => {
                        if bracket.is_some() && bracket != Some('%') {
                            result.push(chars[n - 1]);
                        }
                        result.push(chars[n]);
                        result.push_str(&name);
                        false
                    }
                };
                if let Some(close) = bracket
                    && m < chars.len()
                    && chars[m] == close
                {
                    if !expanded {
                        result.push(close);
                    }
                    m += 1;
                }
                n = m;
                continue;
            }
            if c == '\\' && n + 1 < chars.len() && matches!(chars[n + 1], '%' | '$') {
                result.push(chars[n + 1]);
                n += 2;
                continue;
            }
            result.push(c);
            n += 1;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_lose_their_quotes_and_escapes_and_unknown_variables_stay_as_written() {
        let config = WxFileConfig::parse("top=1\n[Group]\nKey = \"a \\\"b\\\" \\q\"\n[group]\nkey=again\nPlot=${NOT_SET_KELVIN}/x\nHere=${KIPRJMOD}/lib\n", "/project");
        let mut config = config;
        config.set_path("/GROUP");
        assert_eq!(config.read_string("KEY").as_deref(), Some("again"));
        assert_eq!(config.read_string("plot").as_deref(), Some("${NOT_SET_KELVIN}/x"));
        assert_eq!(config.read_string("here").as_deref(), Some("/project/lib"));
        let quoted = WxFileConfig::parse("k=\"a \\\"b\\\" \\q\"\n", "");
        assert_eq!(quoted.read_string("k").as_deref(), Some("a \"b\" "));
        assert_eq!(split("a\\:b:c", ':'), ["a:b", "c"]);
        assert_eq!(split("uuid:", ':'), ["uuid", ""]);
    }

}
