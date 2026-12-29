//! An SVG icon as pixels (docs/specs/dock.md §4.16, ADR-050). The file is
//! someone else's: nothing it names outside itself is read, and what it may
//! ask for is limited.

use resvg::usvg::{ImageHrefResolver, Options, Resolvers, Tree};
use tiny_skia::{Pixmap, Transform};

/// An icon is far smaller.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
/// Every one stands for another part of it, which may have more: a few
/// are enough to stand for millions.
const MAX_USES: usize = 32;
/// Groups in groups.
const MAX_DEPTH: u32 = 64;

/// The drawing `bytes`, whole and as large as it fits, in the middle of a
/// clear square of `side` pixels: premultiplied RGBA. Texts and pictures in
/// it are left out.
pub fn draw(bytes: &[u8], side: u32) -> Result<Vec<u8>, String> {
    if bytes.len() > MAX_BYTES {
        return Err(format!("it is larger than {} MB", MAX_BYTES >> 20));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "it is not text")?;
    if !text.contains("<svg") {
        return Err("it is not an SVG".into());
    }
    // An entity may stand for many times its own length.
    if text.contains("<!ENTITY") {
        return Err("it defines entities".into());
    }
    let uses = ["<use", ":use", "feImage"].map(|what| text.matches(what).count());
    if uses.iter().sum::<usize>() > MAX_USES {
        return Err("it repeats itself too often".into());
    }
    let options = Options {
        max_depth: MAX_DEPTH,
        ..Options::default()
    };
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree = Tree::from_str(text, &options, &resolvers).map_err(|e| e.to_string())?;
    let mut pixmap = Pixmap::new(side, side).ok_or("it has no size")?;
    let (w, h, all) = (tree.size().width(), tree.size().height(), side as f32);
    let scale = (all / w).min(all / h);
    let place = Transform::from_scale(scale, scale)
        .post_translate((all - w * scale) / 2.0, (all - h * scale) / 2.0);
    resvg::render(&tree, place, &mut pixmap.as_mut());
    Ok(pixmap.take())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(rgba: &[u8], side: usize, x: usize, y: usize) -> [u8; 4] {
        rgba[(y * side + x) * 4..][..4].try_into().unwrap()
    }

    #[test]
    fn a_drawing_fills_the_square_it_is_asked_for() {
        // Twice as wide as high: clear above and below.
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 10">
            <rect width="20" height="10" fill="#ff0000"/></svg>"##;
        let rgba = draw(svg, 40).unwrap();
        assert_eq!(rgba.len(), 40 * 40 * 4);
        assert_eq!(at(&rgba, 40, 20, 20), [255, 0, 0, 255]);
        assert_eq!(at(&rgba, 40, 20, 3), [0; 4]);
    }

    #[test]
    fn a_picture_it_names_is_never_read() {
        // One beside this crate, by its whole path: it would be drawn.
        let picture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/icon/zenithdesklet.png"
        );
        assert!(std::path::Path::new(picture).exists());
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <image href="{picture}" width="10" height="10"/></svg>"#
        );
        let rgba = draw(svg.as_bytes(), 16).unwrap();
        assert!(rgba.iter().all(|c| *c == 0));
    }

    #[test]
    fn what_is_no_icon_is_refused() {
        let deep = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1">{}{}</svg>"#,
            "<g>".repeat(5000),
            "</g>".repeat(5000)
        );
        let uses = "<use/>".repeat(MAX_USES + 1);
        let uses =
            format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1">{uses}</svg>"#);
        let entity = br#"<!DOCTYPE svg [<!ENTITY a "aaaa">]><svg/>"#;
        for bad in [
            &b"\x89PNG\r\n"[..],
            b"<svg",
            b"<html></html>",
            entity,
            deep.as_bytes(),
            uses.as_bytes(),
            &vec![b' '; MAX_BYTES + 1],
        ] {
            assert!(draw(bad, 16).is_err());
        }
    }
}
