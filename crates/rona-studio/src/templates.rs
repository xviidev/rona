//! Kumpulan template proyek bawaan untuk Forma & Reel (dipakai bersama oleh Desktop & Web WASM).

use rona_core::{
    Bindable, Content, CornerSpec, Frame, Node, Paint, Scene, ShapeGeometry, TextAlign, TextDoc,
    VerticalAlign,
};
use serde_json::{json, Value};

pub fn list_templates() -> Value {
    json!([
        { "id": "youtube_thumb", "name": "YouTube Thumbnail", "category": "Social", "width": 1280, "height": 720, "duration": 6.0 },
        { "id": "reels_intro", "name": "Reels / TikTok Vertical", "category": "Video", "width": 1080, "height": 1920, "duration": 8.0 },
        { "id": "ig_square_promo", "name": "Instagram Square Promo", "category": "Social", "width": 1080, "height": 1080, "duration": 6.0 },
        { "id": "lower_third", "name": "Broadcast Lower Third", "category": "Motion", "width": 1280, "height": 720, "duration": 5.0 },
        { "id": "presentation_slide", "name": "Pitch Deck Slide", "category": "Deck", "width": 1920, "height": 1080, "duration": 6.0 }
    ])
}

pub fn build_template_scene(template_id: &str) -> Result<(Scene, String), String> {
    let (name, w, h, dur, bg) = match template_id {
        "youtube_thumb" => ("YouTube Thumbnail", 1280, 720, 6.0, "#090D16"),
        "reels_intro" => ("Reels Vertical Intro", 1080, 1920, 8.0, "#0B1020"),
        "ig_square_promo" => ("Instagram Square Promo", 1080, 1080, 6.0, "#111827"),
        "lower_third" => ("Lower Third", 1280, 720, 5.0, "#0F172A"),
        "presentation_slide" => ("Pitch Deck Slide", 1920, 1080, 6.0, "#09090B"),
        other => return Err(format!("Template '{other}' tidak ditemukan")),
    };

    let mut scene = Scene::new(name, w, h, 30);
    scene.root.timing.duration = Some(dur);

    match template_id {
        "youtube_thumb" => {
            let mut card = Node::new("Accent Panel", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(64.0, 64.0, 560.0, 592.0))
                .with_timing(0.0, Some(dur));
            card.style.fills = vec![Bindable::Static(Paint::solid("#2563EB"))];
            card.style.corners = CornerSpec::all(32.0);
            card.anim = rona_base::presets::pop_in(0.6);
            scene.root.children.push(card);

            let mut title = TextDoc::plain("JUDUL BESAR\nMENARIK");
            title.font_size = 76.0;
            title.font_weight = 800;
            title.align = TextAlign::Left;
            title.vertical_align = VerticalAlign::Middle;
            let mut tn = Node::new("Main Title", Content::Text(title))
                .with_frame(Frame::rect(112.0, 180.0, 480.0, 260.0))
                .with_timing(0.15, Some(dur - 0.15));
            tn.style.fills = vec![Bindable::Static(Paint::solid("#FFFFFF"))];
            scene.root.children.push(tn);

            let mut orb = Node::new("Highlight Orb", Content::Shape(ShapeGeometry::Ellipse))
                .with_frame(Frame::rect(720.0, 160.0, 400.0, 400.0))
                .with_timing(0.0, Some(dur));
            orb.style.fills = vec![Bindable::Static(Paint::solid("#F43F5E"))];
            scene.root.children.push(orb);
        }
        "reels_intro" => {
            let mut bg_card = Node::new("Hero Frame", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(80.0, 240.0, 920.0, 1440.0))
                .with_timing(0.0, Some(dur));
            bg_card.style.fills = vec![Bindable::Static(Paint::solid("#1E293B"))];
            bg_card.style.corners = CornerSpec::all(48.0);
            scene.root.children.push(bg_card);

            let mut pill = Node::new("Hook Badge", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(340.0, 360.0, 400.0, 88.0))
                .with_timing(0.0, Some(dur));
            pill.style.fills = vec![Bindable::Static(Paint::solid("#F59E0B"))];
            pill.style.corners = CornerSpec::all(44.0);
            pill.anim = rona_base::presets::pop_in(0.5);
            scene.root.children.push(pill);

            let mut title = TextDoc::plain("HOOK UTAMA\n3 DETIK");
            title.font_size = 88.0;
            title.font_weight = 800;
            title.align = TextAlign::Center;
            title.vertical_align = VerticalAlign::Middle;
            let mut tn = Node::new("Hook Title", Content::Text(title))
                .with_frame(Frame::rect(120.0, 760.0, 840.0, 320.0))
                .with_timing(0.2, Some(dur - 0.2));
            tn.style.fills = vec![Bindable::Static(Paint::solid("#F8FAFC"))];
            tn.anim = rona_base::presets::fade_in(0.5);
            scene.root.children.push(tn);
        }
        "ig_square_promo" => {
            let mut frame = Node::new("Promo Card", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(90.0, 90.0, 900.0, 900.0))
                .with_timing(0.0, Some(dur));
            frame.style.fills = vec![Bindable::Static(Paint::solid("#1D4ED8"))];
            frame.style.corners = CornerSpec::all(42.0);
            scene.root.children.push(frame);

            let mut title = TextDoc::plain("PROMO\nSPESIAL");
            title.font_size = 96.0;
            title.font_weight = 800;
            title.align = TextAlign::Center;
            title.vertical_align = VerticalAlign::Middle;
            let mut tn = Node::new("Promo Headline", Content::Text(title))
                .with_frame(Frame::rect(140.0, 360.0, 800.0, 320.0))
                .with_timing(0.0, Some(dur));
            tn.style.fills = vec![Bindable::Static(Paint::solid("#FFFFFF"))];
            scene.root.children.push(tn);
        }
        "lower_third" => {
            let mut bar = Node::new("Lower Third Bar", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(72.0, 540.0, 560.0, 108.0))
                .with_timing(0.2, Some(dur - 0.4));
            bar.style.fills = vec![Bindable::Static(Paint::solid("#2563EB"))];
            bar.style.corners = CornerSpec::all(18.0);
            bar.anim = rona_base::presets::slide_in(72.0, 540.0, -180.0, 0.0, 0.45);
            scene.root.children.push(bar);

            let mut title = TextDoc::plain("Nama Pembicara");
            title.font_size = 38.0;
            title.font_weight = 700;
            title.align = TextAlign::Left;
            title.vertical_align = VerticalAlign::Middle;
            let mut tn = Node::new("Speaker Name", Content::Text(title))
                .with_frame(Frame::rect(104.0, 548.0, 500.0, 92.0))
                .with_timing(0.3, Some(dur - 0.5));
            tn.style.fills = vec![Bindable::Static(Paint::solid("#FFFFFF"))];
            scene.root.children.push(tn);
        }
        _ => {
            let mut title = TextDoc::plain("Rona Studio Presentation");
            title.font_size = 84.0;
            title.font_weight = 800;
            title.align = TextAlign::Left;
            title.vertical_align = VerticalAlign::Middle;
            let mut tn = Node::new("Slide Title", Content::Text(title))
                .with_frame(Frame::rect(140.0, 320.0, 1400.0, 200.0))
                .with_timing(0.0, Some(dur));
            tn.style.fills = vec![Bindable::Static(Paint::solid("#F8FAFC"))];
            scene.root.children.push(tn);

            let mut line = Node::new("Accent Bar", Content::Shape(ShapeGeometry::Rect))
                .with_frame(Frame::rect(140.0, 540.0, 320.0, 12.0))
                .with_timing(0.0, Some(dur));
            line.style.fills = vec![Bindable::Static(Paint::solid("#3B82F6"))];
            line.style.corners = CornerSpec::all(6.0);
            scene.root.children.push(line);
        }
    }

    Ok((scene, bg.to_string()))
}
