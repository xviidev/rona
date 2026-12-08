use egui::{Color32, Image, ImageSource, Vec2};

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    // Navigasi & Workspace
    Home,
    Layers,
    Reel,
    Effect,
    Canvas,
    Relay,
    // Dock & Panel
    Template,
    Assets,
    Text,
    Brand,
    Data,
    Script,
    Projects,
    // Inspector & Tool Spesifik
    Basic,
    Mask,
    Input,
    Palette,
    Audio,
    Mute,
    Animate,
    Properties,
    Subtitle,
    Transition,
    TransitionFade,
    Curve,
    // File & Aksi Umum
    Export,
    Save,
    Open,
    Plus,
    Copy,
    Delete,
    Edit,
    Search,
    Help,
    // Media & Playback
    Play,
    Pause,
    SkipBack,
    SkipForward,
    Repeat,
    Scissors,
    Film,
    Music,
    // Elemen, Bentuk & Kanvas
    Shapes,
    Path,
    Group,
    Ungroup,
    Magnet,
    Grid,
    Eyedropper,
    RotateCw,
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
    Close,
    Minimize,
    #[allow(dead_code)]
    Maximize,
}

impl Icon {
    pub fn source(self) -> ImageSource<'static> {
        match self {
            // Navigasi & Workspace
            Self::Home => egui::include_image!("../../assets/icons/home.svg"),
            Self::Layers => egui::include_image!("../../assets/icons/layers.svg"),
            Self::Reel => egui::include_image!("../../assets/icons/reel.svg"),
            Self::Effect => egui::include_image!("../../assets/icons/effect.svg"),
            Self::Canvas => egui::include_image!("../../assets/icons/canvas.svg"),
            Self::Relay => egui::include_image!("../../assets/icons/relay.svg"),
            // Dock & Panel
            Self::Template => egui::include_image!("../../assets/icons/template.svg"),
            Self::Assets => egui::include_image!("../../assets/icons/assets.svg"),
            Self::Text => egui::include_image!("../../assets/icons/text.svg"),
            Self::Brand => egui::include_image!("../../assets/icons/brand.svg"),
            Self::Data => egui::include_image!("../../assets/icons/data.svg"),
            Self::Script => egui::include_image!("../../assets/icons/script.svg"),
            Self::Projects => egui::include_image!("../../assets/icons/projects.svg"),
            // Inspector & Tool Spesifik
            Self::Basic => egui::include_image!("../../assets/icons/basic.svg"),
            Self::Mask => egui::include_image!("../../assets/icons/mask.svg"),
            Self::Input => egui::include_image!("../../assets/icons/input.svg"),
            Self::Palette => egui::include_image!("../../assets/icons/palette.svg"),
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
            Self::Export => egui::include_image!("../../assets/icons/export.svg"),
            Self::Save => egui::include_image!("../../assets/icons/save.svg"),
            Self::Open => egui::include_image!("../../assets/icons/open.svg"),
            Self::Plus => egui::include_image!("../../assets/icons/plus.svg"),
            Self::Copy => egui::include_image!("../../assets/icons/copy.svg"),
            Self::Delete => egui::include_image!("../../assets/icons/delete.svg"),
            Self::Edit => egui::include_image!("../../assets/icons/edit.svg"),
            Self::Search => egui::include_image!("../../assets/icons/search.svg"),
            Self::Help => egui::include_image!("../../assets/icons/help.svg"),
            // Media & Playback
            Self::Play => egui::include_image!("../../assets/icons/play.svg"),
            Self::Pause => egui::include_image!("../../assets/icons/pause.svg"),
            Self::SkipBack => egui::include_image!("../../assets/icons/skip-back.svg"),
            Self::SkipForward => egui::include_image!("../../assets/icons/skip-forward.svg"),
            Self::Repeat => egui::include_image!("../../assets/icons/repeat.svg"),
            Self::Scissors => egui::include_image!("../../assets/icons/scissors.svg"),
            Self::Film => egui::include_image!("../../assets/icons/film.svg"),
            Self::Music => egui::include_image!("../../assets/icons/music.svg"),
            // Elemen, Bentuk & Kanvas
            Self::Shapes => egui::include_image!("../../assets/icons/shapes.svg"),
            Self::Path => egui::include_image!("../../assets/icons/path.svg"),
            Self::Group => egui::include_image!("../../assets/icons/group.svg"),
            Self::Ungroup => egui::include_image!("../../assets/icons/ungroup.svg"),
            Self::Magnet => egui::include_image!("../../assets/icons/magnet.svg"),
            Self::Grid => egui::include_image!("../../assets/icons/grid.svg"),
            Self::Eyedropper => egui::include_image!("../../assets/icons/eyedropper.svg"),
            Self::RotateCw => egui::include_image!("../../assets/icons/rotate-cw.svg"),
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
            Self::Close => egui::include_image!("../../assets/icons/close.svg"),
            Self::Minimize => egui::include_image!("../../assets/icons/minimize.svg"),
            Self::Maximize => egui::include_image!("../../assets/icons/maximize.svg"),
        }
    }

    pub fn image(self, size: f32, tint: Color32) -> Image<'static> {
        Image::new(self.source())
            .fit_to_exact_size(Vec2::splat(size))
            .tint(tint)
    }
}
