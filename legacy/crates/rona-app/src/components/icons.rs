use egui::{Color32, Image, ImageSource, Vec2};

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    // Navigasi & Aplikasi
    Rona,
    Home,
    Forma,
    Reel,
    // Dock & Panel
    Template,
    Layers,
    Assets,
    Text,
    Brand,
    Data,
    Script,
    Projects,
    // Sub-tab & Kategori Aset
    Media,
    Video,
    Image,
    Music,
    Shapes,
    Element,
    Logo,
    Font,
    Palette,
    Canvas,
    // Inspector & Tool Spesifik
    Basic,
    Mask,
    Input,
    Adjust,
    Effect,
    Audio,
    Mute,
    Animate,
    Properties,
    Subtitle,
    Transition,
    TransitionFade,
    Curve,
    // File & Aksi Umum
    Import,
    Export,
    Save,
    Open,
    Plus,
    Copy,
    Paste,
    Delete,
    Edit,
    Refresh,
    Search,
    Help,
    // Playback & Timeline
    Play,
    Pause,
    Stop,
    SkipBack,
    SkipForward,
    Repeat,
    Scissors,
    // Kanvas & Objek
    Path,
    Group,
    Ungroup,
    Magnet,
    Grid,
    Eyedropper,
    Rotate,
    HandleBottomRight,
    // Visibility & Lock
    Eye,
    EyeOff,
    Lock,
    LockOpen,
    // Keyframe
    Diamond,
    DiamondFilled,
    DiamondPlus,
    DiamondMinus,
    // Teks & Rich Text
    Bold,
    Italic,
    Underline,
    Strikethrough,
    Highlighter,
    List,
    ListOrdered,
    AlignLeft,
    AlignCenter,
    AlignRight,
    // Window & Navigasi Kecil
    ArrowLeft,
    ArrowRight,
    ChevronDown,
    ChevronRight,
    Undo,
    Redo,
    Close,
    Minimize,
    Maximize,
    // Editor Skrip
    WrapText,
    Beautify,
    // AI, Pengaturan & MCP
    Ai,
    Settings,
    Mcp,
    Send,
    // Kontrol Window Kustom (Frameless)
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    WindowClose,
}

impl Icon {
    pub fn source(self) -> ImageSource<'static> {
        match self {
            // Navigasi & Aplikasi
            Self::Rona => egui::include_image!("../../assets/icons/rona.svg"),
            Self::Home => egui::include_image!("../../assets/icons/home.svg"),
            Self::Forma => egui::include_image!("../../assets/icons/forma.svg"),
            Self::Reel => egui::include_image!("../../assets/icons/reel.svg"),
            // Dock & Panel
            Self::Template => egui::include_image!("../../assets/icons/template.svg"),
            Self::Layers => egui::include_image!("../../assets/icons/layers.svg"),
            Self::Assets => egui::include_image!("../../assets/icons/assets.svg"),
            Self::Text => egui::include_image!("../../assets/icons/text.svg"),
            Self::Brand => egui::include_image!("../../assets/icons/brand.svg"),
            Self::Data => egui::include_image!("../../assets/icons/data.svg"),
            Self::Script => egui::include_image!("../../assets/icons/script.svg"),
            Self::Projects => egui::include_image!("../../assets/icons/projects.svg"),
            // Sub-tab & Kategori Aset
            Self::Media => egui::include_image!("../../assets/icons/media.svg"),
            Self::Video => egui::include_image!("../../assets/icons/video.svg"),
            Self::Image => egui::include_image!("../../assets/icons/image.svg"),
            Self::Music => egui::include_image!("../../assets/icons/music.svg"),
            Self::Shapes => egui::include_image!("../../assets/icons/shapes.svg"),
            Self::Element => egui::include_image!("../../assets/icons/element.svg"),
            Self::Logo => egui::include_image!("../../assets/icons/logo.svg"),
            Self::Font => egui::include_image!("../../assets/icons/font.svg"),
            Self::Palette => egui::include_image!("../../assets/icons/palette.svg"),
            Self::Canvas => egui::include_image!("../../assets/icons/canvas.svg"),
            // Inspector & Tool Spesifik
            Self::Basic => egui::include_image!("../../assets/icons/basic.svg"),
            Self::Mask => egui::include_image!("../../assets/icons/mask.svg"),
            Self::Input => egui::include_image!("../../assets/icons/input.svg"),
            Self::Adjust => egui::include_image!("../../assets/icons/adjust.svg"),
            Self::Effect => egui::include_image!("../../assets/icons/effect.svg"),
            Self::Audio => egui::include_image!("../../assets/icons/audio.svg"),
            Self::Mute => egui::include_image!("../../assets/icons/mute.svg"),
            Self::Animate => egui::include_image!("../../assets/icons/animate.svg"),
            Self::Properties => egui::include_image!("../../assets/icons/properties.svg"),
            Self::Subtitle => egui::include_image!("../../assets/icons/subtitle.svg"),
            Self::Transition => egui::include_image!("../../assets/icons/transition.svg"),
            Self::TransitionFade => {
                egui::include_image!("../../assets/icons/transition-fade.svg")
            }
            Self::Curve => egui::include_image!("../../assets/icons/curve.svg"),
            // File & Aksi Umum
            Self::Import => egui::include_image!("../../assets/icons/import.svg"),
            Self::Export => egui::include_image!("../../assets/icons/export.svg"),
            Self::Save => egui::include_image!("../../assets/icons/save.svg"),
            Self::Open => egui::include_image!("../../assets/icons/open.svg"),
            Self::Plus => egui::include_image!("../../assets/icons/plus.svg"),
            Self::Copy => egui::include_image!("../../assets/icons/copy.svg"),
            Self::Paste => egui::include_image!("../../assets/icons/paste.svg"),
            Self::Delete => egui::include_image!("../../assets/icons/delete.svg"),
            Self::Edit => egui::include_image!("../../assets/icons/edit.svg"),
            Self::Refresh => egui::include_image!("../../assets/icons/refresh.svg"),
            Self::Search => egui::include_image!("../../assets/icons/search.svg"),
            Self::Help => egui::include_image!("../../assets/icons/help.svg"),
            // Playback & Timeline
            Self::Play => egui::include_image!("../../assets/icons/play.svg"),
            Self::Pause => egui::include_image!("../../assets/icons/pause.svg"),
            Self::Stop => egui::include_image!("../../assets/icons/stop.svg"),
            Self::SkipBack => egui::include_image!("../../assets/icons/skip-back.svg"),
            Self::SkipForward => egui::include_image!("../../assets/icons/skip-forward.svg"),
            Self::Repeat => egui::include_image!("../../assets/icons/repeat.svg"),
            Self::Scissors => egui::include_image!("../../assets/icons/scissors.svg"),
            // Kanvas & Objek
            Self::Path => egui::include_image!("../../assets/icons/path.svg"),
            Self::Group => egui::include_image!("../../assets/icons/group.svg"),
            Self::Ungroup => egui::include_image!("../../assets/icons/ungroup.svg"),
            Self::Magnet => egui::include_image!("../../assets/icons/magnet.svg"),
            Self::Grid => egui::include_image!("../../assets/icons/grid.svg"),
            Self::Eyedropper => egui::include_image!("../../assets/icons/eyedropper.svg"),
            Self::Rotate => egui::include_image!("../../assets/icons/rotate.svg"),
            Self::HandleBottomRight => {
                egui::include_image!("../../assets/icons/handle-bottom-right.svg")
            }
            // Visibility & Lock
            Self::Eye => egui::include_image!("../../assets/icons/eye.svg"),
            Self::EyeOff => egui::include_image!("../../assets/icons/eye-off.svg"),
            Self::Lock => egui::include_image!("../../assets/icons/lock.svg"),
            Self::LockOpen => egui::include_image!("../../assets/icons/lock-open.svg"),
            // Keyframe
            Self::Diamond => egui::include_image!("../../assets/icons/diamond.svg"),
            Self::DiamondFilled => egui::include_image!("../../assets/icons/diamond-filled.svg"),
            Self::DiamondPlus => egui::include_image!("../../assets/icons/diamond-plus.svg"),
            Self::DiamondMinus => egui::include_image!("../../assets/icons/diamond-minus.svg"),
            // Teks & Rich Text
            Self::Bold => egui::include_image!("../../assets/icons/bold.svg"),
            Self::Italic => egui::include_image!("../../assets/icons/italic.svg"),
            Self::Underline => egui::include_image!("../../assets/icons/underline.svg"),
            Self::Strikethrough => egui::include_image!("../../assets/icons/strikethrough.svg"),
            Self::Highlighter => egui::include_image!("../../assets/icons/highlighter.svg"),
            Self::List => egui::include_image!("../../assets/icons/list.svg"),
            Self::ListOrdered => egui::include_image!("../../assets/icons/list-ordered.svg"),
            Self::AlignLeft => egui::include_image!("../../assets/icons/align-left.svg"),
            Self::AlignCenter => egui::include_image!("../../assets/icons/align-center.svg"),
            Self::AlignRight => egui::include_image!("../../assets/icons/align-right.svg"),
            // Window & Navigasi Kecil
            Self::ArrowLeft => egui::include_image!("../../assets/icons/arrow-left.svg"),
            Self::ArrowRight => egui::include_image!("../../assets/icons/arrow-right.svg"),
            Self::ChevronDown => egui::include_image!("../../assets/icons/chevron-down.svg"),
            Self::ChevronRight => egui::include_image!("../../assets/icons/chevron-right.svg"),
            Self::Undo => egui::include_image!("../../assets/icons/undo.svg"),
            Self::Redo => egui::include_image!("../../assets/icons/redo.svg"),
            Self::Close => egui::include_image!("../../assets/icons/close.svg"),
            Self::Minimize => egui::include_image!("../../assets/icons/minimize.svg"),
            Self::Maximize => egui::include_image!("../../assets/icons/maximize.svg"),
            // Editor Skrip
            Self::WrapText => egui::include_image!("../../assets/icons/wrap-text.svg"),
            Self::Beautify => egui::include_image!("../../assets/icons/beautify.svg"),
            // AI, Pengaturan & MCP
            Self::Ai => egui::include_image!("../../assets/icons/ai.svg"),
            Self::Settings => egui::include_image!("../../assets/icons/settings.svg"),
            Self::Mcp => egui::include_image!("../../assets/icons/mcp.svg"),
            Self::Send => egui::include_image!("../../assets/icons/send.svg"),
            // Kontrol Window Kustom (Frameless)
            Self::WindowMinimize => {
                egui::include_image!("../../assets/icons/window-minimize.svg")
            }
            Self::WindowMaximize => {
                egui::include_image!("../../assets/icons/window-maximize.svg")
            }
            Self::WindowRestore => {
                egui::include_image!("../../assets/icons/window-restore.svg")
            }
            Self::WindowClose => egui::include_image!("../../assets/icons/window-close.svg"),
        }
    }

    pub fn image(self, size: f32, tint: Color32) -> Image<'static> {
        Image::new(self.source())
            .fit_to_exact_size(Vec2::splat(size))
            .tint(tint)
    }
}
