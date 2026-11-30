// `spi3derr --md file.md [more…]`: markdown in colour in the terminal, as spider-paint's `spider-paint -md` / spider-md
// prints it (the same reader and code colours as the help panel). A file that is not markdown (.rs, .js, .json…) is
// shown as one coloured code block; `-` reads stdin. Pictures next to the file (PNG, GIF) are drawn in half blocks.
//   --width N   the width (default: the terminal's, 100 in a pipe)    --plain   no colours
//   --no-images  keep the alt text    --image-rows N   how tall a picture may be (default 20)
use crate::md;
use std::io::{IsTerminal, Read, Write};

/// The text as it is printed: a non-markdown file becomes one fenced code block of its language.
pub fn as_markdown(text: &str, file: &str) -> String {
    let lower = file.to_ascii_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".markdown") || file == "-" || file.is_empty() {
        return text.to_string();
    }
    let lang = md::highlight::lang_of_path(file);
    if lang.is_empty() {
        return text.to_string();
    }
    // a fence longer than any run of backticks inside
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}{lang}\n{}\n{fence}\n", text.trim_end_matches('\n'))
}

/// ANSI escape codes out.
pub fn strip(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\x1b' && it.peek() == Some(&'[') {
            it.next();
            for d in it.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

pub fn render(text: &str, file: &str, width: usize, images: bool, rows: usize) -> Vec<String> {
    md::lines(&as_markdown(text, file), file, width, images, rows).0
}

/// The --md command line; the exit code.
pub fn run(args: &[String]) -> i32 {
    let mut files: Vec<String> = vec![];
    let mut width: Option<usize> = None;
    let mut plain = false;
    let mut images = true;
    let mut rows = 20;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--md" | "-md" => {}
            "--width" => {
                i += 1;
                width = args.get(i).and_then(|w| w.parse().ok());
            }
            "--image-rows" => {
                i += 1;
                rows = args.get(i).and_then(|w| w.parse().ok()).unwrap_or(20);
            }
            "--plain" => plain = true,
            "--no-images" => images = false,
            f => files.push(f.to_string()),
        }
        i += 1;
    }
    if files.is_empty() {
        eprintln!("spi3derr --md file.md [more.md …] [--width N] [--plain] [--no-images] (- reads stdin)");
        return 2;
    }
    let tty = std::io::stdout().is_terminal();
    let width = width.unwrap_or(if tty { crate::term::size().0 } else { 100 }).max(20);
    let mut out = std::io::stdout().lock();
    let mut code = 0;
    for (k, f) in files.iter().enumerate() {
        let text = if f == "-" {
            let mut s = String::new();
            let _ = std::io::stdin().read_to_string(&mut s);
            s
        } else {
            match std::fs::read_to_string(f) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("{f}: {e}");
                    code = 1;
                    continue;
                }
            }
        };
        if k > 0 {
            let _ = writeln!(out);
        }
        for l in render(&text, f, width, images, rows) {
            let _ = writeln!(out, "{}", if plain { strip(&l) } else { l });
        }
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn code_files_are_fenced() {
        let m = as_markdown("fn main() {}\n", "a.rs");
        assert!(m.starts_with("```rust\n") && m.ends_with("```\n"));
        let m = as_markdown("x ```` y", "a.js");
        assert!(m.starts_with("`````"));
        assert_eq!(as_markdown("# hi", "a.md"), "# hi");
    }
    #[test]
    fn markdown_is_coloured_and_wrapped() {
        let l = render("# Title\n\nsome **bold** text and `code`\n\n```rust\nlet x = 1;\n```\n", "t.md", 40, false, 10);
        assert!(l.iter().any(|x| x.contains("\x1b[") && strip(x).contains("Title")));
        assert!(l.iter().all(|x| md::markdown::visible(x) <= 40));
        assert!(l.iter().any(|x| strip(x).contains("let x = 1;")));
    }
}
