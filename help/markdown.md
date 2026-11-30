# Markdown

spi3derr prints markdown the way spider-paint does (`spider-paint -md`): the same reader and code colours as this help,
24-bit colours, wrapped to the terminal.

```sh
spi3derr --md README.md              # one file
spi3derr --md a.md b.md --width 80   # several, a set width
cat notes.md | spi3derr --md -       # stdin
spi3derr --md src/main.rs            # a code file: one coloured block
spi3derr --md README.md --plain      # no colours
```

Inside the program, `/md file` shows a file in this panel.

## What is understood

- Headings `#` … `######`, paragraphs, **bold**, *italic*, `code`, [links](https://example.com)
- Lists (`-`, `*`, `1.`), nested lists, task lists, quotes
- Tables
- Fenced code with colours for rust, js, ts, json, html, css, sh, c, go, python, wat
- Pictures (PNG, GIF) next to the file, drawn in half blocks (`--no-images` keeps the alt text)

```rust
fn main() {
    println!("hello from a code block");
}
```

| Left | Middle | Right |
|---|---|---|
| a | b | c |
