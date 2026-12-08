use crate::components::icons::Icon;
use egui::{Color32, Pos2, Rect, Response, Sense, Stroke, Vec2};

pub struct GizmoResult {
    pub delete_clicked: bool,
    pub duplicate_clicked: bool,
    pub rotate_resp: Response,
    pub resize_resp: Response,
    pub left_resp: Response,
    pub right_resp: Response,
    pub top_resp: Response,
    pub bottom_resp: Response,
}

fn rot_pt(p: Pos2, center: Pos2, sin_r: f32, cos_r: f32) -> Pos2 {
    let dx = p.x - center.x;
    let dy = p.y - center.y;
    Pos2::new(
        center.x + dx * cos_r - dy * sin_r,
        center.y + dx * sin_r + dy * cos_r,
    )
}

fn edge_handle(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    center: Pos2,
    rot_rad: f32,
    horizontal: bool,
    visible: bool,
    id: egui::Id,
    tooltip: &str,
    cursor: egui::CursorIcon,
) -> Response {
    let hit_size = if horizontal {
        Vec2::new(26.0, 14.0)
    } else {
        Vec2::new(14.0, 26.0)
    };
    let resp = ui.interact(
        Rect::from_center_size(center, hit_size),
        id,
        if visible { Sense::drag() } else { Sense::hover() },
    );
    if !visible {
        return resp;
    }
    let hovered = resp.hovered() || resp.dragged();
    if hovered {
        ui.ctx().set_cursor_icon(cursor);
    }
    let pill_size = if horizontal {
        if hovered {
            Vec2::new(20.0, 6.0)
        } else {
            Vec2::new(16.0, 4.5)
        }
    } else {
        if hovered {
            Vec2::new(6.0, 20.0)
        } else {
            Vec2::new(4.5, 16.0)
        }
    };
    let (sin_r, cos_r) = rot_rad.sin_cos();
    let r = Rect::from_center_size(center, pill_size);
    let pts = vec![
        rot_pt(r.left_top(), center, sin_r, cos_r),
        rot_pt(r.right_top(), center, sin_r, cos_r),
        rot_pt(r.right_bottom(), center, sin_r, cos_r),
        rot_pt(r.left_bottom(), center, sin_r, cos_r),
    ];
    painter.add(egui::Shape::convex_polygon(
        pts,
        Color32::WHITE,
        Stroke::new(1.0, Color32::from_black_alpha(150)),
    ));
    resp.on_hover_text(tooltip)
}

fn corner_handle(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    center: Pos2,
    id: egui::Id,
    sense: Sense,
    icon: Icon,
    tooltip: &str,
    cursor: egui::CursorIcon,
) -> Response {
    let hit_rect = Rect::from_center_size(center, Vec2::splat(26.0));
    let resp = ui.interact(hit_rect, id, sense);
    let hovered = resp.hovered() || resp.dragged();
    if hovered {
        ui.ctx().set_cursor_icon(cursor);
    }

    let radius = if hovered { 13.0 } else { 11.5 };
    let fill = if hovered {
        Color32::from_rgb(38, 38, 48)
    } else {
        Color32::from_rgb(18, 18, 24)
    };
    painter.circle(
        center,
        radius + 1.0,
        Color32::from_black_alpha(120),
        Stroke::NONE,
    );
    painter.circle(center, radius, fill, Stroke::new(1.2, Color32::WHITE));
    icon.image(13.0, Color32::WHITE)
        .paint_at(ui, Rect::from_center_size(center, Vec2::splat(13.0)));

    resp.on_hover_text(tooltip)
}

/// Menggambar kotak seleksi bergaya CapCut yang mengikuti rotasi & otomatis mendorong sudut keluar saat kecil:
/// - Kiri Atas: Hapus (`Icon::Close`)
/// - Kanan Atas: Putar (`Icon::RotateCw`, drag)
/// - Kiri Bawah: Salin (`Icon::Copy`)
/// - Kanan Bawah: Ubah Ukuran (`Icon::HandleBottomRight`, drag)
pub fn draw_selection_gizmo(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    rotation_deg: f32,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
) -> GizmoResult {
    draw_selection_gizmo_with_locks(
        ui,
        painter,
        rect,
        rotation_deg,
        rona_core::ScriptTransformLocks::default(),
        id_salt,
    )
}

/// Menggambar kotak seleksi dengan dukungan kunci per-properti dari skrip (`rona.set(...)`)
/// serta penanda visual ringan (garis aksen cyan + badge `</>`) saat node dikontrol skrip.
pub fn draw_selection_gizmo_with_locks(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    rect: Rect,
    rotation_deg: f32,
    locks: rona_core::ScriptTransformLocks,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
) -> GizmoResult {
    let center = rect.center();
    let rot_rad = rotation_deg.to_radians();
    let (sin_r, cos_r) = rot_rad.sin_cos();

    // Pastikan kotak gizmo minimal 42×42 agar ke-4 tombol sudut tidak pernah bertumpukan
    let gizmo_rect = Rect::from_center_size(
        center,
        Vec2::new(rect.width().max(42.0), rect.height().max(42.0)),
    );
    let c_lt = rot_pt(gizmo_rect.left_top(), center, sin_r, cos_r);
    let c_rt = rot_pt(gizmo_rect.right_top(), center, sin_r, cos_r);
    let c_rb = rot_pt(gizmo_rect.right_bottom(), center, sin_r, cos_r);
    let c_lb = rot_pt(gizmo_rect.left_bottom(), center, sin_r, cos_r);

    let script_accent = Color32::from_rgb(0x56, 0xB6, 0xC2);
    let outline_col = if locks.any_override {
        script_accent
    } else {
        Color32::WHITE
    };

    let box_pts = [c_lt, c_rt, c_rb, c_lb, c_lt];
    for pair in box_pts.windows(2) {
        painter.line_segment(
            [pair[0], pair[1]],
            Stroke::new(2.5, Color32::from_black_alpha(120)),
        );
    }
    for pair in box_pts.windows(2) {
        painter.line_segment([pair[0], pair[1]], Stroke::new(1.5, outline_col));
    }

    let base_id = ui.scope_id().with(id_salt);

    let show_lr = gizmo_rect.height() >= 48.0 && !locks.width;
    let show_tb = gizmo_rect.width() >= 48.0 && !locks.height;
    let left_resp = edge_handle(
        ui,
        painter,
        rot_pt(gizmo_rect.left_center(), center, sin_r, cos_r),
        rot_rad,
        false,
        show_lr,
        base_id.with("edge_l"),
        "Ubah lebar dari kiri",
        egui::CursorIcon::ResizeHorizontal,
    );
    let right_resp = edge_handle(
        ui,
        painter,
        rot_pt(gizmo_rect.right_center(), center, sin_r, cos_r),
        rot_rad,
        false,
        show_lr,
        base_id.with("edge_r"),
        "Ubah lebar dari kanan",
        egui::CursorIcon::ResizeHorizontal,
    );
    let top_resp = edge_handle(
        ui,
        painter,
        rot_pt(gizmo_rect.center_top(), center, sin_r, cos_r),
        rot_rad,
        true,
        show_tb,
        base_id.with("edge_t"),
        "Ubah tinggi dari atas",
        egui::CursorIcon::ResizeVertical,
    );
    let bottom_resp = edge_handle(
        ui,
        painter,
        rot_pt(gizmo_rect.center_bottom(), center, sin_r, cos_r),
        rot_rad,
        true,
        show_tb,
        base_id.with("edge_b"),
        "Ubah tinggi dari bawah",
        egui::CursorIcon::ResizeVertical,
    );

    let del_resp = corner_handle(
        ui,
        painter,
        c_lt,
        base_id.with("del"),
        Sense::click(),
        Icon::Close,
        "Hapus",
        egui::CursorIcon::PointingHand,
    );
    let rotate_resp = if locks.rotation {
        ui.interact(Rect::from_center_size(c_rt, Vec2::ZERO), base_id.with("rot"), Sense::hover())
    } else {
        corner_handle(
            ui,
            painter,
            c_rt,
            base_id.with("rot"),
            Sense::drag(),
            Icon::RotateCw,
            "Putar (seret)",
            egui::CursorIcon::Grab,
        )
    };
    let dup_resp = corner_handle(
        ui,
        painter,
        c_lb,
        base_id.with("dup"),
        Sense::click(),
        Icon::Copy,
        "Salin",
        egui::CursorIcon::PointingHand,
    );
    let resize_resp = if locks.width || locks.height {
        ui.interact(Rect::from_center_size(c_rb, Vec2::ZERO), base_id.with("res"), Sense::hover())
    } else {
        corner_handle(
            ui,
            painter,
            c_rb,
            base_id.with("res"),
            Sense::drag(),
            Icon::HandleBottomRight,
            "Ubah ukuran (seret)",
            egui::CursorIcon::ResizeNwSe,
        )
    };

    GizmoResult {
        delete_clicked: del_resp.clicked(),
        duplicate_clicked: dup_resp.clicked(),
        rotate_resp,
        resize_resp,
        left_resp,
        right_resp,
        top_resp,
        bottom_resp,
    }
}

/// Menguji apakah `pos` berada di dalam `rect` yang diputar `rot_deg` derajat terhadap pusatnya.
pub fn hit_rotated_rect(rect: Rect, rot_deg: f32, pos: Pos2) -> bool {
    if rot_deg.abs() <= 1e-3 {
        return rect.expand(6.0).contains(pos);
    }
    let rad = -rot_deg.to_radians();
    let (sin_r, cos_r) = rad.sin_cos();
    let c = rect.center();
    let dx = pos.x - c.x;
    let dy = pos.y - c.y;
    let local = Pos2::new(c.x + dx * cos_r - dy * sin_r, c.y + dx * sin_r + dy * cos_r);
    rect.expand(6.0).contains(local)
}

/// Menghitung jarak proyeksi `pos` terhadap `center` sepanjang sumbu lokal X (`horizontal = true`) atau Y yang sudah terotasi.
pub fn rotated_axis_dist(pos: Pos2, center: Pos2, rot_deg: f32, horizontal: bool) -> f32 {
    let rad = rot_deg.to_radians();
    let (sin_r, cos_r) = rad.sin_cos();
    let dx = pos.x - center.x;
    let dy = pos.y - center.y;
    if horizontal {
        (dx * cos_r + dy * sin_r).abs()
    } else {
        (-dx * sin_r + dy * cos_r).abs()
    }
}
