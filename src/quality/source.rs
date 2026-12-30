use std::collections::BTreeSet;
use std::path::Path;

use proc_macro2::{TokenStream, TokenTree};
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use super::{
    Comparison, Evidence, Metric, Missing, Policy, State, complexity::Score, excluded,
    relative_path,
};

pub(super) const MAX_BYTES: u64 = 262_144;
const SOURCE_EXTENSIONS: &[&str] = &[
    "php", "vue", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "go", "rs", "py", "cs",
    "java",
];

pub(super) fn outcome(p: &Policy, input: Result<(u64, Vec<String>), &'static str>) -> Metric {
    let (value, files, reason) = match input {
        Ok((value, files)) => (Some(value), files, None),
        Err(reason) => (None, vec![], Some(reason.to_string())),
    };
    let state = match value {
        Some(v) => {
            if match p.comparison {
                Comparison::Maximum => v <= p.threshold,
                Comparison::Minimum => v >= p.threshold,
            } {
                State::Pass
            } else {
                State::Fail
            }
        }
        None => {
            if p.unknown == Missing::Fail {
                State::Fail
            } else {
                State::Unknown
            }
        }
    };
    Metric {
        policy: p.clone(),
        value,
        state,
        reason,
        files,
        coverage: None,
        evidence: None,
    }
}

struct Functions<'p> {
    id: &'p str,
    maximum: Option<(u64, usize)>,
    unsupported: bool,
}
impl Functions<'_> {
    fn record(&mut self, value: u64, line: usize) {
        if self.maximum.is_none_or(|(max, _)| value > max) {
            self.maximum = Some((value, line));
        }
    }

    fn block(&mut self, sig: &syn::Signature, b: &syn::Block) {
        let value = if self.id == "rust-function-lines" {
            (b.span().end().line - b.span().start().line + 1) as u64
        } else {
            let mut score = Score::default();
            score.visit_block(b);
            score.value(self.id)
        };
        self.record(value, sig.fn_token.span.start().line);
    }
}
impl<'a> Visit<'a> for Functions<'_> {
    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        self.block(&f.sig, &f.block);
        visit::visit_item_fn(self, f);
    }
    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        self.block(&f.sig, &f.block);
        visit::visit_impl_item_fn(self, f);
    }
    fn visit_trait_item_fn(&mut self, f: &'a syn::TraitItemFn) {
        if let Some(b) = &f.default {
            self.block(&f.sig, b);
        }
        visit::visit_trait_item_fn(self, f);
    }
    fn visit_item_macro(&mut self, _: &'a syn::ItemMacro) {
        self.unsupported = true;
    }
    fn visit_expr_closure(&mut self, e: &'a syn::ExprClosure) {
        if self.id == "rust-function-lines" {
            self.unsupported = true;
            return;
        }
        let mut score = Score::default();
        score.visit_expr(&e.body);
        self.record(score.value(self.id), e.span().start().line);
        visit::visit_expr_closure(self, e);
    }
    fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
        // Complexity measures physical bodies in the selected files, without resolving modules.
        if self.id == "rust-function-lines" && m.content.is_none() {
            self.unsupported = true;
        }
        visit::visit_item_mod(self, m);
    }
}

fn tokens(stream: TokenStream, out: &mut Vec<String>, depth: usize) -> Result<(), &'static str> {
    if depth > 64 {
        return Err("Rust nesting budget exceeded");
    }
    for t in stream {
        if out.len() >= 100_000 {
            return Err("Rust token budget exceeded");
        }
        match t {
            TokenTree::Group(g) => {
                out.push(format!("open:{:?}", g.delimiter()));
                tokens(g.stream(), out, depth + 1)?;
                out.push(format!("close:{:?}", g.delimiter()));
            }
            TokenTree::Ident(i) => out.push(format!("id:{i}")),
            TokenTree::Literal(l) => out.push(format!("literal:{l}")),
            TokenTree::Punct(p) => out.push(format!("punct:{}:{:?}", p.as_char(), p.spacing())),
        }
    }
    Ok(())
}

fn parse_rust(text: &str) -> Result<syn::File, &'static str> {
    // ponytail: cheap conservative delimiter budget before recursive Rust parsing; literals may yield unknown.
    let mut depth = 0usize;
    for c in text.chars() {
        if matches!(c, '(' | '{' | '[') {
            depth += 1;
            if depth > 64 {
                return Err("Rust nesting budget exceeded");
            }
        } else if matches!(c, ')' | '}' | ']') {
            depth = depth.saturating_sub(1);
        }
    }
    syn::parse_file(text).map_err(|_| "unsupported or invalid Rust source")
}

#[derive(Default)]
struct Blocks {
    total: usize,
    seen: BTreeSet<Vec<String>>,
}
impl Blocks {
    fn duplicates(&mut self, text: &str) -> Result<u64, &'static str> {
        let stream: TokenStream = text.parse().map_err(|_| "invalid Rust tokens")?;
        let mut ts = vec![];
        tokens(stream, &mut ts, 0)?;
        self.total += ts.len();
        if self.total > 100_000 {
            return Err("Rust token budget exceeded");
        }
        let mut duplicates = 0;
        let mut tokens = ts.into_iter();
        while tokens.len() >= 50 {
            let block = tokens.by_ref().take(50).collect();
            if !self.seen.insert(block) {
                duplicates += 1;
            }
        }
        Ok(duplicates)
    }
}

#[derive(Default)]
struct Measurement {
    value: u64,
    evidence: Option<Evidence>,
}

impl Measurement {
    fn maximum(&mut self, value: u64, file: &str, line: usize) {
        if self.evidence.is_none() || value > self.value {
            self.value = value;
            self.evidence = Some(Evidence {
                file: file.into(),
                line: line as u64,
            });
        }
    }

    // Count Unicode scalar values, including indentation, excluding LF/CRLF.
    // Trailing spaces and tabs count once per physical line, even on blank lines.
    fn lines(&mut self, id: &str, file: &str, text: &str) {
        for (index, line) in text.lines().enumerate() {
            if id == "source-line-length" {
                self.maximum(line.chars().count() as u64, file, index + 1);
            } else if line.ends_with([' ', '\t']) {
                self.value += 1;
                self.evidence.get_or_insert_with(|| Evidence {
                    file: file.into(),
                    line: index as u64 + 1,
                });
            }
        }
    }
}

pub(super) fn metric(root: &Path, p: &Policy) -> Metric {
    measure(root, p).unwrap_or_else(|reason| outcome(p, Err(reason)))
}
fn measure(root: &Path, p: &Policy) -> Result<Metric, &'static str> {
    let root = root.canonicalize().map_err(|_| "source root unavailable")?;
    let mut paths = crate::audit::walk_files(&root);
    paths.sort();
    let text_metric = p.id.starts_with("source-");
    let mut files = vec![];
    let mut result = Measurement::default();
    let mut blocks = Blocks::default();
    for file in paths {
        let extension = file.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !SOURCE_EXTENSIONS.contains(&extension)
            && !matches!(extension, "c" | "cpp" | "rb" | "swift" | "kt")
        {
            continue;
        }
        let relative = file
            .strip_prefix(&root)
            .map_err(|_| "source outside root")?
            .to_str()
            .ok_or("invalid source path")?
            .replace('\\', "/");
        if !relative_path(&relative) {
            return Err("invalid source path");
        }
        if excluded(&relative, &p.exclusions) {
            continue;
        }
        if files.len() == 4096 {
            return Err("source file budget exceeded");
        }
        if !text_metric && extension != "rs" {
            return Err("source language outside supported Rust slice");
        }
        if !SOURCE_EXTENSIONS.contains(&extension) {
            return Err("source language outside supported text slice");
        }
        let text = crate::audit::read_bounded_within_root(&root, &file, MAX_BYTES)
            .ok_or("source unreadable or exceeds budget")?;
        if text_metric {
            result.lines(&p.id, &relative, &text);
        } else if p.id == "rust-duplicate-blocks" {
            parse_rust(&text)?;
            result.value += blocks.duplicates(&text)?;
        } else {
            let parsed = parse_rust(&text)?;
            let mut functions = Functions {
                id: &p.id,
                maximum: None,
                unsupported: false,
            };
            functions.visit_file(&parsed);
            if functions.unsupported {
                return Err(
                    "macro items, external modules or closures outside function metric slice",
                );
            }
            if let Some((value, line)) = functions.maximum {
                result.maximum(value, &relative, line);
            }
        }
        files.push(relative);
    }
    if files.is_empty() {
        return Err(if text_metric {
            "no supported source files"
        } else {
            "no supported Rust files"
        });
    }
    if result.evidence.is_none() && p.id.ends_with("-complexity") {
        return Err("no supported Rust function bodies");
    }
    let mut metric = outcome(p, Ok((result.value, files)));
    metric.evidence = result.evidence;
    Ok(metric)
}
