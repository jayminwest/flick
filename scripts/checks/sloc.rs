//! `check:size` scanner, built and run by `scripts/checks/size.sh` with plain `rustc`
//! (no dependencies). Production `.rs` files stay within `limit` SLOC (non-blank,
//! non-comment lines outside inline `#[cfg(test)]` items); no budget entry may exceed
//! `hard_cap`. Test files stay within `test_limit` raw lines. Ported from the
//! scaffold-project `xtask/src/size.rs`.
//!
//! Argument: a file with the config as tab-separated lines (`limit N`, `hard_cap N`,
//! `test_limit N`, `budget PATH N`), already validated by size.sh. stdin: the files to
//! measure, one path per line.

use std::collections::BTreeMap;
use std::io::Read;
use std::process::ExitCode;

const BUDGETS: &str = "scripts/file-size-budgets.json";

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Config {
    limit: u64,
    hard_cap: u64,
    test_limit: u64,
    budgets: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Measured {
    path: String,
    is_test: bool,
    count: u64,
}

fn main() -> ExitCode {
    let Some(tsv) = std::env::args().nth(1).and_then(|p| std::fs::read_to_string(p).ok()) else {
        eprintln!("usage: sloc CONFIG_TSV < file-list");
        return ExitCode::FAILURE;
    };
    let mut paths = String::new();
    if std::io::stdin().read_to_string(&mut paths).is_err() {
        eprintln!("error: check:size: cannot read the file list on stdin");
        return ExitCode::FAILURE;
    }
    let config = match parse_config(&tsv) {
        Ok(config) => config,
        Err(e) => {
            eprintln!("error: {BUDGETS}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut files = Vec::new();
    for path in paths.lines().filter(|l| !l.is_empty()).map(str::to_owned) {
        let Ok(src) = std::fs::read_to_string(&path) else {
            eprintln!("error: check:size: cannot read {path}");
            return ExitCode::FAILURE;
        };
        let is_test = is_test_file(&path);
        let count = if is_test { raw_lines(&src) } else { prod_sloc(&src) };
        files.push(Measured { path, is_test, count });
    }
    for note in shrunk(&files, &config) {
        println!("note: {note}");
    }
    let errors = evaluate(&files, &config);
    for e in &errors {
        println!("error: {e}");
    }
    if errors.is_empty() {
        println!("check:size: {} files within budget", files.len());
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn parse_config(tsv: &str) -> Result<Config, String> {
    let mut config = Config::default();
    for line in tsv.lines().filter(|l| !l.is_empty()) {
        let fields: Vec<&str> = line.split('\t').collect();
        let number = |s: &str| s.parse::<u64>().map_err(|_| format!("bad config line `{line}`"));
        match fields.as_slice() {
            ["limit", n] => config.limit = number(n)?,
            ["hard_cap", n] => config.hard_cap = number(n)?,
            ["test_limit", n] => config.test_limit = number(n)?,
            ["budget", path, n] => {
                config.budgets.insert((*path).to_owned(), number(n)?);
            }
            _ => return Err(format!("bad config line `{line}`")),
        }
    }
    if config.limit == 0 || config.test_limit == 0 || config.hard_cap < config.limit {
        return Err("needs limit, test_limit and hard_cap >= limit".to_owned());
    }
    Ok(config)
}

fn default_for(path: &str, config: &Config) -> u64 {
    if is_test_file(path) { config.test_limit } else { config.limit }
}

fn evaluate(files: &[Measured], config: &Config) -> Vec<String> {
    let mut errors = Vec::new();
    for f in files {
        let (default, unit) =
            if f.is_test { (config.test_limit, "lines") } else { (config.limit, "SLOC") };
        match config.budgets.get(&f.path) {
            Some(&budget) => {
                if !f.is_test && budget > config.hard_cap {
                    errors.push(format!(
                        "{BUDGETS}: {} budget {budget} exceeds hard_cap of {} SLOC",
                        f.path, config.hard_cap
                    ));
                }
                if f.count > budget {
                    errors.push(format!(
                        "{} has {} {unit}, over its budget of {budget}; extract a cohesive module",
                        f.path, f.count
                    ));
                }
            }
            None if f.count > default => errors.push(format!(
                "{} has {} {unit}, over the limit of {default}; extract a cohesive module",
                f.path, f.count
            )),
            None => {}
        }
    }
    for file in config.budgets.keys() {
        let default = default_for(file, config);
        if files.iter().find(|f| f.path == *file).is_none_or(|f| f.count <= default) {
            errors.push(format!(
                "stale budget entry {file} in {BUDGETS} (file gone or within the {default} default); delete it"
            ));
        }
    }
    errors
}

/// Budgeted files now under their entry: the entry should come down with them.
fn shrunk(files: &[Measured], config: &Config) -> Vec<String> {
    files
        .iter()
        .filter_map(|f| {
            let budget = *config.budgets.get(&f.path)?;
            (f.count < budget && f.count > default_for(&f.path, config))
                .then(|| format!("{} shrank to {}; lower its budget in {BUDGETS}", f.path, f.count))
        })
        .collect()
}

/// True for dedicated test files: `**/tests/**`, `tests.rs`, `*_tests.rs` and the
/// characterization suite, which is compiled only under `#[cfg(test)]`.
fn is_test_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    path.starts_with("src/characterization/")
        || path.split('/').any(|seg| seg == "tests")
        || name == "tests.rs"
        || name.ends_with("_tests.rs")
}

/// Raw logical line count.
fn raw_lines(src: &str) -> u64 {
    src.lines().count() as u64
}

/// Non-blank, non-comment Rust source lines outside inline `#[cfg(test)]` items.
fn prod_sloc(src: &str) -> u64 {
    Scanner::new(src.as_bytes()).count()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Code,
    BlockComment(usize),
    String,
    RawString(usize),
}

struct Scanner<'a> {
    bytes: &'a [u8],
    i: usize,
    mode: Mode,
    brace_depth: usize,
    pending_cfg_test: bool,
    skip_test_depth: Option<usize>,
    line_has_code: bool,
    sloc: u64,
}

impl<'a> Scanner<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            i: 0,
            mode: Mode::Code,
            brace_depth: 0,
            pending_cfg_test: false,
            skip_test_depth: None,
            line_has_code: false,
            sloc: 0,
        }
    }

    fn count(mut self) -> u64 {
        while self.i < self.bytes.len() {
            match self.mode {
                Mode::Code => self.step_code(),
                Mode::BlockComment(d) => self.step_block_comment(d),
                Mode::String => self.step_string(),
                Mode::RawString(h) => self.step_raw_string(h),
            }
        }
        self.flush_line();
        self.sloc
    }

    fn in_test(&self) -> bool {
        self.pending_cfg_test || self.skip_test_depth.is_some()
    }

    fn mark_code(&mut self) {
        if !self.in_test() {
            self.line_has_code = true;
        }
    }

    fn flush_line(&mut self) {
        if self.line_has_code {
            self.sloc += 1;
            self.line_has_code = false;
        }
    }

    fn starts_with(&self, needle: &[u8]) -> bool {
        self.bytes[self.i..].starts_with(needle)
    }

    fn step_code(&mut self) {
        if self.starts_with(b"//") {
            while self.i < self.bytes.len() && self.bytes[self.i] != b'\n' {
                self.i += 1;
            }
            return;
        }
        if self.starts_with(b"/*") {
            self.mode = Mode::BlockComment(1);
            self.i += 2;
            return;
        }
        if self.try_raw_string() || self.try_attribute() || self.try_char_literal() {
            return;
        }
        let b = self.bytes[self.i];
        self.i += 1;
        match b {
            b'\n' => self.flush_line(),
            b' ' | b'\t' | b'\r' => {}
            b'"' => {
                self.mark_code();
                self.mode = Mode::String;
            }
            b'{' => self.on_open_brace(),
            b'}' => self.on_close_brace(),
            b';' if self.pending_cfg_test => self.pending_cfg_test = false,
            _ => self.mark_code(),
        }
    }

    fn on_open_brace(&mut self) {
        if self.pending_cfg_test {
            self.skip_test_depth = Some(self.brace_depth);
            self.pending_cfg_test = false;
        }
        self.brace_depth += 1;
        self.mark_code();
    }

    fn on_close_brace(&mut self) {
        self.brace_depth = self.brace_depth.saturating_sub(1);
        if self.skip_test_depth == Some(self.brace_depth) {
            self.skip_test_depth = None;
        } else {
            self.mark_code();
        }
    }

    fn step_block_comment(&mut self, depth: usize) {
        if self.starts_with(b"/*") {
            self.mode = Mode::BlockComment(depth + 1);
            self.i += 2;
        } else if self.starts_with(b"*/") {
            self.mode = if depth == 1 { Mode::Code } else { Mode::BlockComment(depth - 1) };
            self.i += 2;
        } else {
            let nl = self.bytes[self.i] == b'\n';
            self.i += 1;
            if nl {
                self.flush_line();
            }
        }
    }

    fn step_string(&mut self) {
        let b = self.bytes[self.i];
        if b == b'\\' && self.i + 1 < self.bytes.len() {
            let nl = self.bytes[self.i + 1] == b'\n';
            self.mark_code();
            self.i += 2;
            if nl {
                self.flush_line();
            }
            return;
        }
        self.i += 1;
        match b {
            b'\n' => self.flush_line(),
            b'"' => {
                self.mark_code();
                self.mode = Mode::Code;
            }
            b' ' | b'\t' | b'\r' => {}
            _ => self.mark_code(),
        }
    }

    fn step_raw_string(&mut self, hashes: usize) {
        let b = self.bytes[self.i];
        if b == b'"'
            && self.bytes[self.i + 1..].iter().take(hashes).filter(|&&c| c == b'#').count()
                == hashes
        {
            self.mark_code();
            self.i += 1 + hashes;
            self.mode = Mode::Code;
            return;
        }
        self.i += 1;
        if b == b'\n' {
            self.flush_line();
        } else if !matches!(b, b' ' | b'\t' | b'\r') {
            self.mark_code();
        }
    }

    fn try_raw_string(&mut self) -> bool {
        if self.bytes[self.i] != b'r' {
            return false;
        }
        let mut j = self.i + 1;
        while j < self.bytes.len() && self.bytes[j] == b'#' {
            j += 1;
        }
        if j < self.bytes.len() && self.bytes[j] == b'"' {
            self.mark_code();
            self.mode = Mode::RawString(j - self.i - 1);
            self.i = j + 1;
            return true;
        }
        false
    }

    fn try_char_literal(&mut self) -> bool {
        if self.bytes[self.i] != b'\'' {
            return false;
        }
        let rest = &self.bytes[self.i + 1..];
        let len = if rest.starts_with(b"\\") {
            rest[1..].iter().take_while(|&&c| c != b'\n').position(|&c| c == b'\'').map(|p| p + 3)
        } else if rest.len() >= 2 && rest[0] != b'\n' && rest[0] != b'\'' && rest[1] == b'\'' {
            Some(3)
        } else {
            None
        };
        if let Some(n) = len {
            self.mark_code();
            self.i += n;
            return true;
        }
        false
    }

    fn try_attribute(&mut self) -> bool {
        let (inner_attr, open) = if self.starts_with(b"#[") {
            (false, self.i + 1)
        } else if self.starts_with(b"#![") {
            (true, self.i + 2)
        } else {
            return false;
        };
        let Some(end) = find_bracket_end(self.bytes, open) else { return false };
        let body = std::str::from_utf8(&self.bytes[open + 1..end]).unwrap_or("");
        if is_cfg_test(body) {
            if inner_attr {
                self.skip_test_depth = Some(usize::MAX);
            } else if self.skip_test_depth.is_none() {
                self.pending_cfg_test = true;
            }
            self.i = end + 1;
            return true;
        }
        if !inner_attr && self.pending_cfg_test {
            self.i = end + 1;
            return true;
        }
        false
    }
}

fn find_bracket_end(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_str = false;
    let mut j = open;
    while j < bytes.len() {
        let b = bytes[j];
        if in_str {
            if b == b'\\' {
                j += 2;
                continue;
            }
            if b == b'"' {
                in_str = false;
            }
        } else if b == b'"' {
            in_str = true;
        } else if b == b'[' {
            depth += 1;
        } else if b == b']' {
            depth -= 1;
            if depth == 0 {
                return Some(j);
            }
        }
        j += 1;
    }
    None
}

fn is_cfg_test(attr: &str) -> bool {
    let compact: String = attr.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if compact == "cfg(test)" {
        return true;
    }
    compact
        .strip_prefix("cfg(all(")
        .and_then(|s| s.strip_suffix("))"))
        .is_some_and(|args| args.split(',').any(|p| p == "test"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: [String; 0] = [];

    fn cfg(budgets: &[(&str, u64)]) -> Config {
        Config {
            limit: 450,
            hard_cap: 750,
            test_limit: 1000,
            budgets: budgets.iter().map(|&(p, l)| (p.to_owned(), l)).collect(),
        }
    }

    fn prod(path: &str, count: u64) -> Measured {
        Measured { path: path.to_owned(), is_test: false, count }
    }

    fn test_file(path: &str, count: u64) -> Measured {
        Measured { path: path.to_owned(), is_test: true, count }
    }

    #[test]
    fn identifies_test_files_by_segment_suffix_or_suite() {
        for p in [
            "src/core/tests.rs",
            "src/core/a_tests.rs",
            "src/modules/sys/tests/fleet.rs",
            "tests/x.rs",
            "src/characterization/ranking.rs",
        ] {
            assert!(is_test_file(p), "{p}");
        }
        for p in ["src/core/testing.rs", "src/main.rs", "src/modules/characterization/a.rs"] {
            assert!(!is_test_file(p), "{p}");
        }
    }

    #[test]
    fn prod_sloc_ignores_comments_blanks_and_inline_cfg_test_blocks() {
        let src = r##"
//! Module doc
// line comment
/* block /* nested */ comment */

pub fn answer() -> u64 {
    let s = "/* not a comment */ // still code";
    let r = r#"raw " /* not comment */ "#;
    let c = '"';
    let _life: &'static str = "ok";
    42
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "test")]
mod tests {
    #[test]
    fn t() {
        let x = "{";
        assert_eq!(super::answer(), 42);
    }
}

#[cfg(test)]
mod external_tests;
"##;
        assert_eq!(prod_sloc(src), 7);
    }

    #[test]
    fn prod_sloc_skips_cfg_all_test_and_inner_cfg_test() {
        let src = "#[cfg(all(unix, test))]\nfn helper() {\n    let a = 1;\n}\npub fn real() {}\n";
        assert_eq!(prod_sloc(src), 1);
        let all_test = "#![cfg(test)]\nfn a() {}\nfn b() {}\n";
        assert_eq!(prod_sloc(all_test), 0);
    }

    #[test]
    fn prod_sloc_handles_multiline_strings_escapes_and_block_comments() {
        let src =
            "/* a\n   b */\npub const S: &str = \"x\\\"\\\ny\";\nconst R: &str = r\"a\nb\";\n";
        assert_eq!(prod_sloc(src), 4);
    }

    #[test]
    fn evaluates_prod_test_budgets_hard_cap_and_stale() {
        assert_eq!(evaluate(&[prod("a.rs", 450), test_file("tests.rs", 1000)], &cfg(&[])), NONE);
        let over = evaluate(&[prod("a.rs", 451), test_file("tests.rs", 1001)], &cfg(&[]));
        assert_eq!(over.len(), 2);
        assert_eq!(evaluate(&[prod("a.rs", 600)], &cfg(&[("a.rs", 600)])), NONE);
        let over_budget = evaluate(&[prod("a.rs", 601)], &cfg(&[("a.rs", 600)]));
        assert!(over_budget[0].contains("budget of 600"));
        let too_high = evaluate(&[prod("a.rs", 700)], &cfg(&[("a.rs", 800)]));
        assert!(too_high.iter().any(|e| e.contains("hard_cap")));
        let test_over_cap = evaluate(&[test_file("tests.rs", 1100)], &cfg(&[("tests.rs", 1100)]));
        assert_eq!(test_over_cap, NONE);
        let stale = evaluate(&[prod("a.rs", 100)], &cfg(&[("a.rs", 600), ("g.rs", 600)]));
        assert_eq!(stale.len(), 2);
        assert!(stale.iter().all(|e| e.contains("stale")));
    }

    #[test]
    fn notes_a_budgeted_file_that_shrank_but_is_still_over_the_default() {
        let config = cfg(&[("a.rs", 600), ("b.rs", 600)]);
        let notes = shrunk(&[prod("a.rs", 500), prod("b.rs", 600), prod("c.rs", 10)], &config);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].starts_with("a.rs shrank to 500"));
    }

    #[test]
    fn parses_the_config_lines_and_rejects_bad_ones() {
        let config =
            parse_config("limit\t450\nhard_cap\t750\ntest_limit\t1000\nbudget\ta.rs\t500\n");
        assert_eq!(config, Ok(cfg(&[("a.rs", 500)])));
        assert!(parse_config("limit\t450\nhard_cap\t400\ntest_limit\t1000\n").is_err());
        assert!(parse_config("limit\tmany\n").is_err());
        assert!(parse_config("budget\ta.rs\n").is_err());
        assert!(parse_config("").is_err());
    }
}
