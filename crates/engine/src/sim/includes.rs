use std::path::{Path, PathBuf};

use super::{SimError, files};

const MOST_DEPTH: usize = 32;
const MOST_BYTES: usize = 64 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibLines {
    IncludeFiles,
    NameSections,
    ByWords,
}

impl LibLines {
    pub fn of(setting_commands: &[String]) -> LibLines {
        let Some(mode) = setting_commands.iter().find_map(|command| command.strip_prefix("set ngbehavior=")) else {
            return if setting_commands.is_empty() { LibLines::ByWords } else { LibLines::NameSections };
        };
        if mode.contains("ps") || mode.contains("lt") { LibLines::IncludeFiles } else { LibLines::NameSections }
    }
}

struct Inliner<'a> {
    base: Option<&'a Path>,
    lib_lines: LibLines,
    out: String,
    control: bool,
}

fn starts(line: &str, word: &str) -> bool {
    line.get(..word.len()).is_some_and(|head| head.eq_ignore_ascii_case(word))
}

fn words(line: &str) -> Vec<String> {
    let mut rest = line.split_once(char::is_whitespace).map_or("", |(_, rest)| rest).trim_start();
    let mut words = Vec::new();
    while let Some(first) = rest.chars().next() {
        let quoted = matches!(first, '"' | '\'');
        let body = if quoted { &rest[1..] } else { rest };
        let end = body.find(|c: char| if quoted { c == first } else { c.is_whitespace() }).unwrap_or(body.len());
        words.push(body[..end].to_owned());
        rest = body[end..].trim_start_matches(|c: char| quoted && c == first).trim_start();
        if rest.starts_with(['$', ';']) {
            break;
        }
    }
    words
}

fn section<'t>(text: &'t str, name: &str) -> Option<Vec<&'t str>> {
    let mut lines = text.lines().skip_while(|line| {
        let line = line.trim_start();
        !(starts(line, ".lib") && matches!(words(line).as_slice(), [only] if only.eq_ignore_ascii_case(name)))
    });
    lines.next()?;
    Some(lines.take_while(|line| !starts(line.trim_start(), ".endl")).collect())
}

impl Inliner<'_> {
    fn open(&self, name: &str, beside: Option<&Path>) -> Result<(PathBuf, String), SimError> {
        let path = Path::new(name);
        let places = if path.is_absolute() { vec![path.to_path_buf()] } else { beside.into_iter().chain(self.base).map(|folder| folder.join(path)).collect() };
        places
            .into_iter()
            .find_map(|place| files::read(&place).ok().map(|bytes| (place, String::from_utf8_lossy(&bytes).into_owned())))
            .ok_or_else(|| SimError(format!("Could not find include file {name}")))
    }

    fn line(&mut self, line: &str) -> Result<(), SimError> {
        if self.out.len() + line.len() > MOST_BYTES {
            return Err(SimError(format!("The circuit with its model files is larger than {} MB.", MOST_BYTES >> 20)));
        }
        self.out.push_str(line);
        self.out.push('\n');
        Ok(())
    }

    fn lines<'t>(&mut self, lines: impl Iterator<Item = &'t str>, beside: Option<&Path>, depth: usize) -> Result<(), SimError> {
        if depth > MOST_DEPTH {
            return Err(SimError(format!("The model files include each other more than {MOST_DEPTH} levels deep.")));
        }
        for raw in lines {
            let line = raw.trim_start();
            if starts(line, ".control") {
                self.control = true;
            } else if starts(line, ".endc") {
                self.control = false;
            }
            if self.control {
                self.line(raw)?;
                continue;
            }
            if depth > 0 && line.trim_end().eq_ignore_ascii_case(".end") {
                continue;
            }
            let named = if starts(line, ".inc") || starts(line, ".lib") { words(line) } else { Vec::new() };
            let wanted = match (starts(line, ".lib"), self.lib_lines, named.as_slice()) {
                (_, _, []) => None,
                (false, _, [file, ..]) | (true, LibLines::IncludeFiles, [file, ..]) | (true, LibLines::ByWords, [file]) => Some((file, None)),
                (true, _, [file, name, ..]) => Some((file, Some(name))),
                (true, LibLines::NameSections, [_]) => None,
            };
            let Some((file, name)) = wanted else {
                self.line(raw)?;
                continue;
            };
            let opened = self.open(file, beside);
            if opened.is_err() && self.lib_lines == LibLines::ByWords && name.is_none() && starts(line, ".lib") {
                self.line(raw)?;
                continue;
            }
            let (path, text) = opened?;
            self.line(&format!("*{line}"))?;
            match name {
                None => self.lines(text.lines(), path.parent(), depth + 1)?,
                Some(name) => {
                    let found = section(&text, name).ok_or_else(|| SimError(format!("The library {file} has no section {name}")))?;
                    self.lines(found.into_iter(), path.parent(), depth + 1)?;
                }
            }
        }
        Ok(())
    }
}

pub fn inline(netlist: &str, base: Option<&Path>, lib_lines: LibLines) -> Result<String, SimError> {
    let mut inliner = Inliner { base, lib_lines, out: String::with_capacity(netlist.len()), control: false };
    inliner.lines(netlist.lines(), None, 0)?;
    Ok(inliner.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("kelvin-includes-{name}-{}", std::process::id()));
        for (file, text) in files {
            let path = folder.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        folder
    }

    fn circuit(text: &str) -> Vec<String> {
        text.lines().filter(|line| !line.starts_with('*')).map(str::to_owned).collect()
    }

    #[test]
    fn contract_inlining_gives_the_circuit_that_ngspice_would_read() {
        let base = folder("nested", &[("a.lib", ".include sub/b.lib\nr2 b 0 2\n.end\n"), ("sub/b.lib", ".inc 'c d.lib'\nr3 c 0 3\n"), ("sub/c d.lib", "r4 d 0 4\n"), ("s.lib", ".lib TT\nr5 e 0 5\n.endl\n.lib FF\nr5 e 0 6\n.endl\n")]);
        let deck = "title\n.INCLUDE \"a.lib\"\n.lib s.lib ff\n.control\n.include a.lib\n.endc\n.end";
        let text = inline(deck, Some(&base), LibLines::NameSections).unwrap();
        assert_eq!(circuit(&text), ["title", "r4 d 0 4", "r3 c 0 3", "r2 b 0 2", "r5 e 0 6", ".control", ".include a.lib", ".endc", ".end"]);
        let whole = inline("title\n.lib a.lib", Some(&base), LibLines::IncludeFiles).unwrap();
        assert_eq!(circuit(&whole), ["title", "r4 d 0 4", "r3 c 0 3", "r2 b 0 2"], "in PSpice and LTspice mode .lib is an include");
        assert!(inline("title\n.lib s.lib none", Some(&base), LibLines::NameSections).unwrap_err().0.contains("no section none"));
    }

    #[test]
    fn contract_an_include_loop_or_a_growing_include_ends() {
        let double = ".include grow.lib\n".repeat(2);
        let base = folder("loops", &[("self.lib", ".include self.lib\n"), ("grow.lib", &format!("{double}{}", "* 0123456789\n".repeat(100_000)))]);
        assert!(inline("title\n.include self.lib", Some(&base), LibLines::NameSections).unwrap_err().0.contains("levels deep"));
        assert!(inline("title\n.include grow.lib", Some(&base), LibLines::NameSections).is_err());
    }
}
