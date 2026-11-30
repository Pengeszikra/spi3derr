// The markdown reader and the code colours (no dependencies): a port of spider-paint's src/md, shared with markrush.
// The help panel and --md draw markdown with it, 24-bit colours, wrapped to the terminal's width.
pub mod highlight;
pub mod image;
pub mod markdown;

use std::path::Path;

/// A markdown text as terminal lines `width` wide (one character of room on each side); pictures next to `file`
/// drawn `rows` high when `images`; also the line where each heading id starts.
pub fn lines(text: &str, file: &str, width: usize, images: bool, rows: usize) -> (Vec<String>, std::collections::HashMap<String, usize>) {
    let dir = Path::new(file).parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let pic = |src: &str, _alt: &str, cols: usize| -> Option<Vec<String>> {
        let img = image::decode(&image::load(src, &dir)?)?;
        Some(image::image_lines(&img, cols, rows))
    };
    let blocks = markdown::parse(text);
    let (out, marks) = markdown::to_ansi(&blocks, width.saturating_sub(2).max(10), if images { Some(&pic) } else { None });
    (out.into_iter().map(|l| if l.is_empty() { l } else { format!(" {l}") }).collect(), marks)
}
