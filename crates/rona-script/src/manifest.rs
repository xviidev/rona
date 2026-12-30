//! Katalog metadata (`ScriptCatalog`) dan validator sintaks (`validate_script_syntax`)
//! untuk menjembatani autocomplete real-time di CodeMirror 6 (frontend) dengan API `scene`
//! DOM Tree, efek bawaan `base:*`, dan efek pihak ketiga `vendor:*` dari `rona-base`.

use std::collections::HashMap;

use boa_engine::{Context, Source};
use rona_base::{PackageCatalog, EffectDomain, ParamSchema};
use rona_core::ParamValue;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptSymbolDoc {
    pub name: String,
    pub kind: String,
    pub detail: String,
    pub doc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insert_text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptParamDoc {
    pub key: String,
    pub label: String,
    pub kind: String,
    pub default_value: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptEffectDoc {
    pub id: String,
    pub label: String,
    pub category: String,
    pub domain: String,
    pub params: Vec<ScriptParamDoc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptTransitionDoc {
    pub id: String,
    pub label: String,
    pub params: Vec<ScriptParamDoc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptCatalog {
    pub engine: String,
    pub globals: Vec<ScriptSymbolDoc>,
    pub scene_members: Vec<ScriptSymbolDoc>,
    pub node_members: Vec<ScriptSymbolDoc>,
    pub inputs_members: Vec<ScriptSymbolDoc>,
    pub ease_members: Vec<ScriptSymbolDoc>,
    pub sub_members: HashMap<String, Vec<ScriptSymbolDoc>>,
    pub node_types: Vec<String>,
    pub effects: Vec<ScriptEffectDoc>,
    pub transitions: Vec<ScriptTransitionDoc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptValidationResult {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
}

fn sym(name: &str, kind: &str, detail: &str, doc: &str, insert_text: Option<&str>) -> ScriptSymbolDoc {
    ScriptSymbolDoc {
        name: name.to_string(),
        kind: kind.to_string(),
        detail: detail.to_string(),
        doc: doc.to_string(),
        insert_text: insert_text.map(ToString::to_string),
    }
}

fn param_value_kind_and_json(v: &ParamValue) -> (&'static str, Value) {
    match v {
        ParamValue::Float(f) => ("number", json!(f)),
        ParamValue::Int(i) => ("number", json!(i)),
        ParamValue::Bool(b) => ("boolean", json!(b)),
        ParamValue::Vec2(v2) => ("vec2", json!([v2.x, v2.y])),
        ParamValue::Vec3(v3) => ("vec3", json!(v3)),
        ParamValue::Vec4(v4) => ("vec4", json!(v4)),
        ParamValue::Color(c) => ("color", json!(c.0)),
        ParamValue::String(s) => ("string", json!(s)),
        ParamValue::Asset(id) => ("asset", json!(id.to_string())),
    }
}

fn param_schema_to_doc(p: &ParamSchema) -> ScriptParamDoc {
    let (kind, default_value) = param_value_kind_and_json(&p.default);
    ScriptParamDoc {
        key: p.key.clone(),
        label: p.label.clone(),
        kind: kind.to_string(),
        default_value,
        min: p.min,
        max: p.max,
        step: p.step,
        unit: p.unit.clone(),
    }
}

/// Membangun `ScriptCatalog` lengkap dari API `scene` DOM Tree v1 + seluruh efek & transisi
/// (`base:*` maupun pihak ketiga `vendor:*`) yang terdaftar di `PackageCatalog`.
pub fn build_script_catalog(effect_catalog: &PackageCatalog) -> ScriptCatalog {
    let globals = vec![
        sym("scene", "variable", "SceneRoot", "Root dokumen DOM Tree (setara document).", None),
        sym("node", "variable", "SceneNode", "Node pemilik script saat ini (khusus Node Script).", None),
        sym("inputs", "variable", "SceneInputs", "Objek input template aktif (baca nilai & definisi).", None),
        sym("t", "variable", "number", "Waktu global timeline saat ini dalam detik.", None),
        sym("localTime", "variable", "number", "Waktu lokal relatif terhadap node.timing.start.", None),
        sym("duration", "variable", "number", "Durasi total scene dalam detik.", None),
        sym("progress", "variable", "number", "Progres normalisasi 0..1 terhadap durasi scene.", None),
        sym("fps", "variable", "number", "Frame rate scene (frame per detik).", None),
        sym("clamp", "function", "(x, min, max) => number", "Membatasi angka x di antara min dan max.", Some("clamp(${1:x}, ${2:0}, ${3:1})")),
        sym("lerp", "function", "(a, b, t) => number", "Interpolasi linear dari a ke b pada progres t.", Some("lerp(${1:0}, ${2:100}, ${3:t})")),
        sym("remap", "function", "(v, inMin, inMax, outMin, outMax) => number", "Memetakan rentang nilai ke rentang baru.", None),
        sym("ease", "function", "EaseNamespace", "Kurva easing: ease.outCubic(t), ease.outBack(t), dll.", None),
        sym("rand", "function", "(seed) => number", "Angka acak deterministik 0..1 berdasarkan seed.", Some("rand(${1:1})")),
        sym("noise", "function", "(x, y?) => number", "Value noise deterministik -1..1 (1D atau 2D).", Some("noise(${1:t})")),
        sym("upper", "function", "(str) => string", "Mengubah teks menjadi huruf kapital.", None),
        sym("lower", "function", "(str) => string", "Mengubah teks menjadi huruf kecil.", None),
        sym("title", "function", "(str) => string", "Mengubah teks menjadi Title Case.", None),
        sym("format_num", "function", "(n, decimals?, thousandSep?, decSep?) => string", "Memformat angka dengan pemisah ribuan.", None),
        sym("rgba", "function", "(r, g, b, a?) => string", "Membentuk warna CSS rgba().", None),
        sym("mix_color", "function", "(hexA, hexB, t) => string", "Mencampur dua warna hex pada rasio t.", None),
        sym("console", "variable", "Console", "Logger debugging (console.log(...)).", None),
    ];

    let scene_members = vec![
        sym("width", "property", "number", "Lebar kanvas scene (px).", None),
        sym("height", "property", "number", "Tinggi kanvas scene (px).", None),
        sym("fps", "property", "number", "Frame rate scene.", None),
        sym("time", "property", "number", "Waktu global saat ini (detik).", None),
        sym("duration", "property", "number", "Durasi efektif scene (detik).", None),
        sym("progress", "property", "number", "Progres normalisasi 0..1.", None),
        sym("root", "property", "SceneNode", "Node root paling atas di scene.", None),
        sym("children", "property", "SceneNode[]", "Daftar anak langsung dari root scene.", None),
        sym("assets", "property", "AssetInfo[]", "Daftar aset media proyek.", None),
        sym("inputs", "property", "SceneInputs", "Akses & deklarasi input template.", None),
        sym("tracks", "property", "Track2DInfo[]", "Daftar track 2D Motion Tracking di scene.", None),
        sym("pages", "property", "PageInfo[]", "Daftar halaman multi-halaman (carousel/slide) di scene.", None),
        sym("activePageIndex", "property", "number", "Indeks halaman aktif pada dokumen multi-halaman.", None),
        sym("fonts", "property", "FontInfo[]", "Daftar font tertanam/kustom pada proyek.", None),
        sym("sampleTrack", "method", "(idOrName: string, t?: number) => { x, y, scale, rotation, confidence } | null", "Sampel posisi & transformasi Motion Tracker 2D pada waktu t.", Some(r#"sampleTrack("Eye", t)"#)),
        sym("querySelector", "method", "(selector: string) => SceneNode | null", "Cari node pertama dengan selector DOM (#Nama, .role, tag, A > B).", Some("querySelector(\"#\")")),
        sym("querySelectorAll", "method", "(selector: string) => SceneNode[]", "Cari semua node yang cocok dengan selector DOM.", Some("querySelectorAll(\".\")")),
        sym("getById", "method", "(idOrName: string) => SceneNode | null", "Cari node berdasarkan UUID atau nama.", None),
        sym("createNode", "method", "(type: string, props?: object) => SceneNode", "Buat node baru (text, rect, ellipse, effect, group, dll.).", Some("createNode(\"effect\", { name: \"FX\", effectId: \"base:blur\", params: { radius: 8 } })")),
        sym("defineInputs", "method", "(specMap: Record<string, InputSpec>) => Record<string, any>", "Deklarasikan input template secara batch dan kembalikan nilai aktifnya.", None),
        sym("export", "method", "(key: string, value: any) => void", "Ekspor variabel override hasil evaluasi script.", None),
    ];

    let node_members = vec![
        sym("id", "property", "string", "UUID unik node (read-only).", None),
        sym("name", "property", "string", "Nama layer node.", None),
        sym("role", "property", "string | null", "Role semantik node (untuk selector .role).", None),
        sym("type", "property", "string", "Tipe konten node (text, shape, image, video, audio, effect, group).", None),
        sym("visible", "property", "boolean", "Visibilitas node.", None),
        sym("locked", "property", "boolean", "Status kunci node.", None),
        sym("x", "property", "number", "Posisi horizontal node (px).", None),
        sym("y", "property", "number", "Posisi vertikal node (px).", None),
        sym("width", "property", "number", "Lebar kotak node (px).", None),
        sym("height", "property", "number", "Tinggi kotak node (px).", None),
        sym("z", "property", "number", "Urutan z-index node.", None),
        sym("rotation", "property", "number", "Rotasi node dalam derajat.", None),
        sym("scale", "property", "number", "Skala seragam X & Y.", None),
        sym("opacity", "property", "number", "Opasitas node (0..1).", None),
        sym("text", "property", "string", "Isi teks (khusus node bertipe text).", None),
        sym("frame", "property", "FrameProxy", "Sub-properti tata letak { x, y, width, height, z }.", None),
        sym("transform", "property", "TransformProxy", "Sub-properti transformasi { scaleX, scaleY, rotation, skewX, skewY }.", None),
        sym("style", "property", "StyleProxy", "Sub-properti gaya { opacity, fill, radius }.", None),
        sym("timing", "property", "TimingProxy", "Sub-properti waktu { start, duration }.", None),
        sym("audio", "property", "AudioProxy", "Sub-properti audio { muted, volume, pan, fadeIn, fadeOut }.", None),
        sym("textStyle", "property", "TextStyleProxy", "Sub-properti tipografi, background teks, dan rich text spans.", None),
        sym("media", "property", "MediaProxy", "Sub-properti media { src, fit, inPoint, speed, reversed, loop }.", None),
        sym("path", "property", "PathProxy", "Sub-properti vektor path { d, trimStart, trimEnd, trimOffset }.", None),
        sym("anim", "property", "AnimProxy", "Sub-properti keyframe { tracks, loop, setKeyframe, eval, clearTrack, clearAll }.", None),
        sym("morph", "property", "MorphProxy", "Sub-properti Shape Morphing { enabled, progress, algorithm, waveDirection, stagger, overshoot, targets, addTarget, clearTargets, evaluateAt }.", None),
        sym("shape", "property", "ShapeProxy", "Sub-properti geometri vektor { kind, sides, innerRadius, cornerRounding, from, to, fillRule }.", None),
        sym("layout", "property", "LayoutProxy", "Sub-properti Auto-Layout Flex/Grid { enabled, mode, direction, gap, padding, align, justify, columns, wrap, clear }.", None),
        sym("transition", "property", "TransitionProxy", "Sub-properti transisi { id, easing, params }.", None),
        sym("script", "property", "string | null", "Kode Rona Script yang tertanam pada node ini (meta-scripting).", None),
        sym("dataset", "property", "Record<string, any>", "Metadata kustom (node.extras).", None),
        sym("parent", "property", "SceneNode | null", "Node induk langsung.", None),
        sym("children", "property", "SceneNode[]", "Daftar anak langsung.", None),
        sym("firstChild", "property", "SceneNode | null", "Anak pertama.", None),
        sym("lastChild", "property", "SceneNode | null", "Anak terakhir.", None),
        sym("nextSibling", "property", "SceneNode | null", "Saudara berikutnya.", None),
        sym("prevSibling", "property", "SceneNode | null", "Saudara sebelumnya.", None),
        sym("querySelector", "method", "(selector: string) => SceneNode | null", "Cari turunan pertama yang cocok selector.", None),
        sym("querySelectorAll", "method", "(selector: string) => SceneNode[]", "Cari semua turunan yang cocok selector.", None),
        sym("closest", "method", "(selector: string) => SceneNode | null", "Cari leluhur terdekat yang cocok selector.", None),
        sym("append", "method", "(...nodes: SceneNode[]) => void", "Tambahkan node anak di akhir.", None),
        sym("prepend", "method", "(...nodes: SceneNode[]) => void", "Sisipkan node anak di awal.", None),
        sym("insertBefore", "method", "(newNode, refNode?) => void", "Sisipkan node sebelum refNode.", None),
        sym("remove", "method", "() => boolean", "Hapus node ini dari pohon scene.", None),
        sym("clone", "method", "(deep?: boolean) => SceneNode", "Duplikasi node dengan UUID baru.", None),
        sym("set", "method", "(patch: object) => SceneNode", "Ubah beberapa properti sekaligus.", None),
        sym("getBounds", "method", "() => { x, y, width, height }", "Ambil kotak batas (bounding box) node.", None),
        sym("getData", "method", "(key: string) => any", "Baca nilai dari node.extras.", None),
        sym("setData", "method", "(key: string, value: any) => void", "Simpan nilai ke node.extras.", None),
        sym("defineInput", "method", "(key: string, spec: any) => any", "Daftarkan input dengan grup otomatis = node.name.", None),
        sym("addEffect", "method", "(effectId: string, params?: object, name?: string) => SceneNode", "Pasang efek visual/audio langsung ke layer ini.", Some(r#"addEffect("base:blur", { radius: 8 })"#)),
        sym("getEffects", "method", "() => SceneNode[]", "Ambil daftar node efek yang terpasang pada layer ini.", None),
        sym("setEffectParam", "method", "(effectIdOrKey: string, keyOrVal: any, val?: any) => boolean", "Ubah parameter efek pada layer ini.", None),
        sym("removeEffect", "method", "(effectIdOrName: string) => boolean", "Hapus efek tertentu dari layer ini.", None),
        sym("setShader", "method", "(wgslCode: string | null) => boolean", "Pasang/hapus shader WGSL kustom langsung pada node Effect atau Transition.", None),
    ];

    let inputs_members = vec![
        sym("define", "method", "(key: string, spec: any) => any", "Definisikan input (inferensi tipe otomatis) & kembalikan nilainya.", None),
        sym("text", "method", "(key: string, defaultVal?: string, opts?) => string", "Definisikan input teks.", None),
        sym("number", "method", "(key: string, defaultVal?: number, opts?) => number", "Definisikan input angka (min, max, step).", None),
        sym("color", "method", "(key: string, defaultHex?: string, opts?) => string", "Definisikan input warna hex.", None),
        sym("boolean", "method", "(key: string, defaultVal?: boolean, opts?) => boolean", "Definisikan input toggle boolean.", None),
        sym("select", "method", "(key: string, options: string[], defaultVal?, opts?) => string", "Definisikan input pilihan dropdown.", None),
        sym("asset", "method", "(key: string, opts?) => string", "Definisikan input media/aset.", None),
        sym("get", "method", "(key: string) => any", "Baca nilai aktif input.", None),
        sym("has", "method", "(key: string) => boolean", "Cek apakah input key terdaftar.", None),
        sym("list", "method", "() => InputInfo[]", "Daftar semua definisi input di scene.", None),
        sym("remove", "method", "(key: string) => boolean", "Hapus definisi input.", None),
        sym("value", "property", "Record<string, any>", "Peta seluruh nilai aktif input.", None),
    ];

    let ease_members = vec![
        sym("linear", "method", "(t: number) => number", "Linear (tanpa percepatan).", None),
        sym("inQuad", "method", "(t: number) => number", "Ease-in kuadratik.", None),
        sym("outQuad", "method", "(t: number) => number", "Ease-out kuadratik.", None),
        sym("inOutQuad", "method", "(t: number) => number", "Ease-in-out kuadratik.", None),
        sym("inCubic", "method", "(t: number) => number", "Ease-in kubik.", None),
        sym("outCubic", "method", "(t: number) => number", "Ease-out kubik halus.", None),
        sym("inOutCubic", "method", "(t: number) => number", "Ease-in-out kubik.", None),
        sym("inQuart", "method", "(t: number) => number", "Ease-in kuartik (pangkat 4).", None),
        sym("outQuart", "method", "(t: number) => number", "Ease-out kuartik.", None),
        sym("inOutQuart", "method", "(t: number) => number", "Ease-in-out kuartik.", None),
        sym("inQuint", "method", "(t: number) => number", "Ease-in kuintik (pangkat 5).", None),
        sym("outQuint", "method", "(t: number) => number", "Ease-out kuintik.", None),
        sym("inOutQuint", "method", "(t: number) => number", "Ease-in-out kuintik.", None),
        sym("inExpo", "method", "(t: number) => number", "Ease-in eksponensial tajam.", None),
        sym("outExpo", "method", "(t: number) => number", "Ease-out eksponensial tajam.", None),
        sym("inOutExpo", "method", "(t: number) => number", "Ease-in-out eksponensial.", None),
        sym("inBack", "method", "(t: number) => number", "Ease-in dengan tarikan mundur.", None),
        sym("outBack", "method", "(t: number) => number", "Ease-out dengan overshoot membal.", None),
        sym("inOutBack", "method", "(t: number) => number", "Ease-in-out dengan overshoot.", None),
        sym("outElastic", "method", "(t: number) => number", "Ease-out pegas elastis.", None),
        sym("outBounce", "method", "(t: number) => number", "Ease-out pantulan bola.", None),
        sym("spring", "method", "(t, stiffness?, damping?, mass?) => number", "Fisika pegas teredam.", None),
        sym("cubicBezier", "method", "(t, x1, y1, x2, y2) => number", "Kurva Cubic-Bezier kustom.", Some("cubicBezier(${1:t}, 0.16, 1, 0.3, 1)")),
    ];

    let mut sub_members = HashMap::new();
    sub_members.insert(
        "frame".to_string(),
        vec![
            sym("x", "property", "number", "Posisi X (px).", None),
            sym("y", "property", "number", "Posisi Y (px).", None),
            sym("width", "property", "number", "Lebar (px).", None),
            sym("height", "property", "number", "Tinggi (px).", None),
            sym("z", "property", "number", "Z-index.", None),
            sym("position", "property", "string", "Mode posisi (absolute | flow).", None),
            sym("flex", "property", "{ grow, shrink, alignSelf }", "Properti anak Auto-Layout Flex.", None),
        ],
    );
    sub_members.insert(
        "transform".to_string(),
        vec![
            sym("scaleX", "property", "number", "Skala horizontal.", None),
            sym("scaleY", "property", "number", "Skala vertikal.", None),
            sym("rotation", "property", "number", "Rotasi (derajat).", None),
            sym("skewX", "property", "number", "Skew horizontal (derajat).", None),
            sym("skewY", "property", "number", "Skew vertikal (derajat).", None),
            sym("anchorX", "property", "number", "Titik poros horizontal normalisasi (0..1).", None),
            sym("anchorY", "property", "number", "Titik poros vertikal normalisasi (0..1).", None),
        ],
    );
    sub_members.insert(
        "style".to_string(),
        vec![
            sym("opacity", "property", "number", "Opasitas (0..1).", None),
            sym("fill", "property", "string", "Warna isi solid hex (#RRGGBB).", None),
            sym("radius", "property", "number", "Radius sudut seragam (px).", None),
            sym("corners", "property", "[tl, tr, br, bl]", "Radius sudut individual 4 sisi (px).", None),
            sym("blendMode", "property", "string", "Blend mode (normal, multiply, screen, overlay, dll.).", None),
            sym("clipContent", "property", "boolean", "Potong anak di luar batas frame node.", None),
            sym("stroke", "property", "string", "Warna garis tepi hex (#RRGGBB).", None),
            sym("strokeWidth", "property", "number", "Ketebalan garis tepi (px).", None),
            sym("shadows", "property", "ShadowSpec[]", "Daftar bayangan aktif pada node.", None),
            sym("setGradient", "method", "(stops, start?, end?) => void", "Atur linear gradient fill.", Some(r##"setGradient([[0, "#000000"], [1, "#FFFFFF"]], [0.5, 0], [0.5, 1])"##)),
            sym("setRadialGradient", "method", "(stops, center?, radius?) => void", "Atur radial gradient fill.", None),
            sym("setShadow", "method", "(opts | null) => void", "Atur atau hapus drop/inset shadow.", Some(r##"setShadow({ color: "#00000080", x: 0, y: 8, blur: 20 })"##)),
            sym("addShadow", "method", "(opts) => void", "Tambahkan shadow baru.", None),
            sym("clearShadows", "method", "() => void", "Hapus semua shadow.", None),
            sym("strokeAlign", "property", "string", "Posisi garis tepi (center, inside, outside).", None),
            sym("strokeCap", "property", "string", "Ujung garis tepi (butt, round, square).", None),
            sym("strokeJoin", "property", "string", "Sambungan sudut garis tepi (miter, round, bevel).", None),
            sym("strokeDash", "property", "number[]", "Pola garis putus-putus (px).", None),
            sym("strokeDashOffset", "property", "number", "Offset pola dash (px).", None),
            sym("strokes", "property", "StrokeSpec[]", "Daftar multi-stroke lengkap.", None),
            sym("fills", "property", "Paint[]", "Daftar multi-fill lengkap.", None),
            sym("crop", "property", "{ left, top, right, bottom } | null", "Potongan crop normalisasi 0..1.", None),
            sym("masks", "property", "MaskSpec[]", "Daftar layer masking pada node.", None),
            sym("warp", "property", "WarpMesh | null", "Grid/preset warp mesh 2D.", None),
            sym("warpIntensity", "property", "number", "Intensitas warp (0..1).", None),
            sym("setConicGradient", "method", "(stops, center?, angle?) => void", "Atur conic/sweep gradient fill.", None),
            sym("addMask", "method", "(maskNodeOrId, opts?) => number", "Tambahkan mask dari node lain.", None),
            sym("clearMasks", "method", "() => void", "Hapus semua mask pada node.", None),
            sym("setWarp", "method", "(presetOrMesh | null, bend?, hd?, vd?, intensity?) => void", "Atur preset warp (arc, wave, bulge, flag, dll.) atau grid kustom.", None),
        ],
    );
    sub_members.insert(
        "timing".to_string(),
        vec![
            sym("start", "property", "number", "Waktu mulai (detik).", None),
            sym("duration", "property", "number | null", "Durasi node (detik).", None),
        ],
    );
    sub_members.insert(
        "audio".to_string(),
        vec![
            sym("muted", "property", "boolean", "Bisukan audio node.", None),
            sym("volume", "property", "number", "Volume audio (0..4).", None),
            sym("pan", "property", "number", "Stereo pan (-1 kiri .. +1 kanan).", None),
            sym("fadeIn", "property", "number", "Durasi fade-in audio (detik).", None),
            sym("fadeOut", "property", "number", "Durasi fade-out audio (detik).", None),
        ],
    );
    sub_members.insert(
        "textStyle".to_string(),
        vec![
            sym("fontFamily", "property", "string", "Nama keluarga font (mis. Oswald, Inter).", None),
            sym("fontSize", "property", "number", "Ukuran font (px).", None),
            sym("fontWeight", "property", "number", "Ketebalan font (100..900).", None),
            sym("italic", "property", "boolean", "Gaya miring (italic).", None),
            sym("align", "property", "string", "Perataan horizontal (left, center, right, justify).", None),
            sym("verticalAlign", "property", "string", "Perataan vertikal (top, middle, bottom).", None),
            sym("lineHeight", "property", "number", "Tinggi baris relatif (mis. 1.2).", None),
            sym("letterSpacing", "property", "number", "Jarak antar huruf (px).", None),
            sym("overflow", "property", "string", "Perilaku overflow (wrap, ellipsis, shrink_to_fit).", None),
            sym("transform", "property", "string", "Transformasi huruf (none, uppercase, lowercase, title_case, capitalize).", None),
            sym("spans", "property", "TextSpan[]", "Daftar rich text / subtitle spans lengkap.", None),
            sym("setBackground", "method", "(opts | null) => void", "Atur/hapus kotak latar teks.", Some(r##"setBackground({ color: "#000000CC", paddingX: 16, paddingY: 8, radius: 12, mode: "per_line" })"##)),
            sym("path", "property", "TextPathSpec | null", "Konfigurasi Text on Path aktif.", None),
            sym("setPath", "method", "(dOrOpts | null) => void", "Pasang/hapus kurva SVG untuk Text on Path.", Some(r#"setPath({ d: "M 0 100 Q 200 0 400 100", startOffset: 0.1 })"#)),
        ],
    );
    sub_members.insert(
        "media".to_string(),
        vec![
            sym("src", "property", "string", "Path/URL sumber media (image, video, audio).", None),
            sym("fit", "property", "string", "Mode penyesuaian (contain, cover, fill, none).", None),
            sym("inPoint", "property", "number", "Titik awal trim sumber media (detik).", None),
            sym("speed", "property", "number", "Kecepatan putar media (0.1..16).", None),
            sym("reversed", "property", "boolean", "Putar video mundur.", None),
            sym("loop", "property", "boolean", "Ulangi media secara otomatis.", None),
        ],
    );
    sub_members.insert(
        "path".to_string(),
        vec![
            sym("d", "property", "string", "Data path SVG (M/L/C/Z).", None),
            sym("trimStart", "property", "number", "Awal trim path (0..1).", None),
            sym("trimEnd", "property", "number", "Akhir trim path (0..1).", None),
            sym("trimOffset", "property", "number", "Offset trim path.", None),
            sym("vectorNetwork", "property", "VectorNetwork | null", "Graf vektor non-destruktif (vertices, segments, regions).", None),
            sym("widthProfile", "property", "WidthProfilePoint[]", "Titik ketebalan stroke variabel sepanjang kurva.", None),
        ],
    );
    sub_members.insert(
        "anim".to_string(),
        vec![
            sym("tracks", "property", "string[]", "Daftar jalur properti yang memiliki keyframe.", None),
            sym("setKeyframe", "method", "(track, time, value, easing?) => void", "Tambah/ubah keyframe pada jalur properti.", Some(r#"setKeyframe("style.opacity", 0.0, 0.0, "ease_out")"#)),
            sym("clearTrack", "method", "(track: string) => void", "Hapus semua keyframe pada satu track.", None),
            sym("clearAll", "method", "() => void", "Hapus seluruh track animasi node.", None),
            sym("loop", "property", "{ mode, duration?, count?, fitToDuration }", "Pengaturan loop animasi (clamp, repeat, ping_pong).", None),
            sym("eval", "method", "(track: string, t?: number) => any", "Evaluasi nilai track keyframe secara langsung pada waktu t.", None),
        ],
    );
    sub_members.insert(
        "morph".to_string(),
        vec![
            sym("enabled", "property", "boolean", "Aktifkan/nonaktifkan Shape Morphing.", None),
            sym("progress", "property", "number", "Progres morph (0..N untuk multi-target).", None),
            sym("algorithm", "property", "string", "Algoritma interpolasi (organic, linear, elastic).", None),
            sym("waveDirection", "property", "string", "Arah gelombang (none, left_to_right, right_to_left, top_to_bottom, radial_out, clockwise).", None),
            sym("stagger", "property", "number", "Stagger propagasi gelombang (0..1).", None),
            sym("overshoot", "property", "number", "Kekuatan pantulan elastic morph.", None),
            sym("phaseOffset", "property", "number", "Pergeseran indeks titik awal kontur (-1..1).", None),
            sym("reverseWinding", "property", "boolean", "Balik arah winding kontur target.", None),
            sym("subpathPolicy", "property", "string", "Kebijakan multi-subpath (collapse_center, split_largest, match_order).", None),
            sym("targets", "property", "MorphTarget[]", "Daftar target bentuk morph.", None),
            sym("addTarget", "method", "(dOrTarget, opts?) => number", "Tambahkan target morph dari path SVG, rect, ellipse, atau polygon.", Some(r#"addTarget("M 0 0 L 100 100 Z", { label: "Target" })"#)),
            sym("clearTargets", "method", "() => void", "Hapus semua target morph.", None),
            sym("evaluateAt", "method", "(t: number) => string | null", "Evaluasi hasil morph menjadi string SVG path d pada progres t.", None),
        ],
    );
    sub_members.insert(
        "shape".to_string(),
        vec![
            sym("kind", "property", "string", "Jenis bentuk (rect, ellipse, polygon, line, path).", None),
            sym("sides", "property", "number", "Jumlah sisi poligon/bintang.", None),
            sym("innerRadius", "property", "number | null", "Rasio radius dalam bintang (0.05..0.95) atau null untuk poligon.", None),
            sym("cornerRounding", "property", "number", "Pembulatan sudut poligon/bintang (0..1).", None),
            sym("from", "property", "[x, y]", "Titik awal garis (khusus Line).", None),
            sym("to", "property", "[x, y]", "Titik akhir garis (khusus Line).", None),
            sym("fillRule", "property", "string", "Aturan isi path (nonzero | evenodd).", None),
        ],
    );
    sub_members.insert(
        "layout".to_string(),
        vec![
            sym("enabled", "property", "boolean", "Aktifkan/nonaktifkan Auto-Layout pada container.", None),
            sym("mode", "property", "string", "Mode tata letak (flex | grid).", None),
            sym("direction", "property", "string", "Arah susunan (row | column).", None),
            sym("gap", "property", "number", "Jarak antar item (px).", None),
            sym("padding", "property", "{ top, right, bottom, left }", "Padding dalam container (px).", None),
            sym("align", "property", "string", "Align items (start, center, end, stretch).", None),
            sym("justify", "property", "string", "Justify content (start, center, end, space_between, space_around, space_evenly).", None),
            sym("columns", "property", "number", "Jumlah kolom (khusus mode grid).", None),
            sym("wrap", "property", "boolean", "Bungkus item ke baris baru (flex wrap).", None),
            sym("clear", "method", "() => void", "Nonaktifkan dan hapus Auto-Layout.", None),
        ],
    );
    sub_members.insert(
        "transition".to_string(),
        vec![
            sym("id", "property", "string", "ID transisi (mis. base:crossfade, base:wipe).", None),
            sym("easing", "property", "string", "Kurva easing transisi (termasuk cubic_bezier(...)).", None),
            sym("params", "property", "Record<string, any>", "Peta parameter transisi.", None),
        ],
    );

    let mut effects: Vec<ScriptEffectDoc> = effect_catalog
        .list_effects()
        .into_iter()
        .map(|d| ScriptEffectDoc {
            id: d.id.clone(),
            label: d.label.clone(),
            category: d.category.clone(),
            domain: match d.domain {
                EffectDomain::Visual => "visual".to_string(),
                EffectDomain::Audio => "audio".to_string(),
            },
            params: d.params.iter().map(param_schema_to_doc).collect(),
        })
        .collect();
    effects.sort_by(|a, b| a.id.cmp(&b.id));

    let mut transitions: Vec<ScriptTransitionDoc> = effect_catalog
        .list_transitions()
        .into_iter()
        .map(|d| ScriptTransitionDoc {
            id: d.id.clone(),
            label: d.label.clone(),
            params: d.params.iter().map(param_schema_to_doc).collect(),
        })
        .collect();
    transitions.sort_by(|a, b| a.id.cmp(&b.id));

    ScriptCatalog {
        engine: "boa-ecmascript-scene-dom-v1".to_string(),
        globals,
        scene_members,
        node_members,
        inputs_members,
        ease_members,
        sub_members,
        node_types: vec![
            "group", "text", "rect", "ellipse", "polygon", "star", "path", "line", "image",
            "video", "audio", "effect", "transition", "composition",
        ]
        .into_iter()
        .map(ToString::to_string)
        .collect(),
        effects,
        transitions,
    }
}

/// Validasi sintaks ECMAScript cepat tanpa mengeksekusi atau memutasi `Scene`.
pub fn validate_script_syntax(source: &str) -> ScriptValidationResult {
    if source.trim().is_empty() {
        return ScriptValidationResult {
            ok: true,
            message: None,
            line: None,
            column: None,
        };
    }
    let wrapped = format!(
        "(function(scene, node, inputs, t, localTime, duration, progress, fps) {{\n\"use strict\";\n{source}\n}})"
    );
    let mut ctx = Context::default();
    match ctx.eval(Source::from_bytes(wrapped.as_bytes())) {
        Ok(_) => ScriptValidationResult {
            ok: true,
            message: None,
            line: None,
            column: None,
        },
        Err(err) => {
            let msg = err.to_string();
            let (line, column) = parse_boa_line_col(&msg);
            ScriptValidationResult {
                ok: false,
                message: Some(msg),
                // Kurangi 2 baris karena header wrapper `(function(...) {\n"use strict";\n`
                line: line.map(|l| l.saturating_sub(2).max(1)),
                column,
            }
        }
    }
}

fn parse_boa_line_col(msg: &str) -> (Option<u32>, Option<u32>) {
    // Boa biasanya menyertakan `at line X, col Y`
    if let Some(pos) = msg.find("line ") {
        let rest = &msg[pos + 5..];
        let line_str: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let line = line_str.parse::<u32>().ok();
        let col = rest.find("col ").and_then(|cpos| {
            let crest = &rest[cpos + 4..];
            let col_str: String = crest.chars().take_while(|c| c.is_ascii_digit()).collect();
            col_str.parse::<u32>().ok()
        });
        return (line, col);
    }
    (None, None)
}
