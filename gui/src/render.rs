//! SVG previews to pixels, with the loaded game textures filled in.
use eframe::egui::ColorImage;
use resvg::{tiny_skia, usvg};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone)]
pub struct Tex {
    pub png: Arc<Vec<u8>>,
    /// The size the GFX declares, which fills are placed in.
    pub w: u16,
    pub h: u16,
    /// Where it came from, for the info panel.
    pub from: String,
}

pub type Textures = HashMap<u16, Tex>;

/// Swaps the checker stand-in of every loaded bitmap fill for its picture.
pub fn with_textures(svg: &str, textures: &Textures) -> String {
    const START: &str = "<pattern id=\"bitmap_";
    let mut out = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(at) = rest.find(START) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find("</pattern>") else { break };
        let block = &rest[..end];
        let id: Option<u16> = block[START.len()..].split('_').next().and_then(|n| n.parse().ok());
        match (id.and_then(|id| Some((id, textures.get(&id)?))), block.find('>')) {
            (Some((id, t)), Some(open)) => {
                let head = block[..open].replace(" width=\"160\" height=\"160\"", &format!(" width=\"{}\" height=\"{}\"", t.w, t.h));
                out.push_str(&head);
                out.push_str(&format!("><image width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\" href=\"tex{id}\"/></pattern>", t.w, t.h));
            }
            _ => {
                out.push_str(block);
                out.push_str("</pattern>");
            }
        }
        rest = &rest[end + "</pattern>".len()..];
    }
    out.push_str(rest);
    out
}

pub struct Renderer {
    fonts: usvg::FontdbResolver,
}

impl Renderer {
    pub fn new() -> Self {
        Renderer { fonts: usvg::FontdbResolver::system() }
    }

    /// Draws the picture at `scale`, lowered if it would exceed `max` pixels a side.
    pub fn render(&self, svg: &str, textures: &Textures, scale: f32, max: u32) -> Option<ColorImage> {
        let images: HashMap<String, Arc<Vec<u8>>> = textures.iter().map(|(id, t)| (format!("tex{id}"), t.png.clone())).collect();
        let mut resolvers = usvg::Resolvers { font: &self.fonts, ..Default::default() };
        resolvers.image_href.resolve_string = Box::new(move |href, _, _| images.get(href).map(|png| usvg::ImageKind::PNG(png.clone())));
        let tree = usvg::Tree::from_str(&with_textures(svg, textures), &usvg::Options::default(), &resolvers).ok()?;
        let size = tree.size();
        let scale = scale.min(max as f32 / size.width().max(size.height()));
        let (w, h) = ((size.width() * scale).ceil().max(1.0) as u32, (size.height() * scale).ceil().max(1.0) as u32);
        let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
        resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
        Some(ColorImage::from_rgba_premultiplied([w as usize, h as usize], pixmap.data()))
    }
}
