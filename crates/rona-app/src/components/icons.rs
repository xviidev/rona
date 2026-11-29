use egui::{Color32, Image, ImageSource, Vec2};

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    House,
    Layers,
    Sparkles,
    Clapperboard,
    Scan,
    ArrowLeftRight,
    ArrowLeft,
    ArrowRight,
    Upload,
    Plus,
    Play,
    Pause,
    SkipBack,
    SkipForward,
    Repeat,
    Scissors,
    Copy,
    Trash,
    Film,
    Type,
    Shapes,
    Music,
    Blend,
    Settings,
    Folder,
    Video,
    Close,
    Minimize,
    DiamondPlus,
    DiamondMinus,
    Eyedrop,
    Transition,
    TransitionFade,
    RotateCw,
    Maximize,
    HandleBottomRight,
    Search,
    Spline,
    Diamond,
    DiamondFilled,
    ChevronDown,
}

impl Icon {
    pub fn source(self) -> ImageSource<'static> {
        match self {
            Self::House => egui::include_image!("../../assets/icons/house.svg"),
            Self::Layers => egui::include_image!("../../assets/icons/layers-2.svg"),
            Self::Sparkles => egui::include_image!("../../assets/icons/sparkles.svg"),
            Self::Clapperboard => egui::include_image!("../../assets/icons/clapperboard.svg"),
            Self::Scan => egui::include_image!("../../assets/icons/scan.svg"),
            Self::ArrowLeftRight => {
                egui::include_image!("../../assets/icons/arrow-left-right.svg")
            }
            Self::ArrowLeft => egui::include_image!("../../assets/icons/arrow-left.svg"),
            Self::ArrowRight => egui::include_image!("../../assets/icons/arrow-right.svg"),
            Self::Upload => egui::include_image!("../../assets/icons/upload.svg"),
            Self::Plus => egui::include_image!("../../assets/icons/plus.svg"),
            Self::Play => egui::include_image!("../../assets/icons/play.svg"),
            Self::Pause => egui::include_image!("../../assets/icons/pause.svg"),
            Self::SkipBack => egui::include_image!("../../assets/icons/skip-back.svg"),
            Self::SkipForward => egui::include_image!("../../assets/icons/skip-forward.svg"),
            Self::Repeat => egui::include_image!("../../assets/icons/repeat-2.svg"),
            Self::Scissors => egui::include_image!("../../assets/icons/scissors.svg"),
            Self::Copy => egui::include_image!("../../assets/icons/copy.svg"),
            Self::Trash => egui::include_image!("../../assets/icons/trash-2.svg"),
            Self::Film => egui::include_image!("../../assets/icons/film.svg"),
            Self::Type => egui::include_image!("../../assets/icons/type.svg"),
            Self::Shapes => egui::include_image!("../../assets/icons/shapes.svg"),
            Self::Music => egui::include_image!("../../assets/icons/music.svg"),
            Self::Blend => egui::include_image!("../../assets/icons/blend.svg"),
            Self::Settings => egui::include_image!("../../assets/icons/settings-2.svg"),
            Self::Folder => egui::include_image!("../../assets/icons/folder.svg"),
            Self::Video => egui::include_image!("../../assets/icons/video.svg"),
            Self::Close => egui::include_image!("../../assets/icons/x.svg"),
            Self::Minimize => egui::include_image!("../../assets/icons/minimize-2.svg"),
            Self::DiamondPlus => egui::include_image!("../../assets/icons/diamon-plus.svg"),
            Self::DiamondMinus => egui::include_image!("../../assets/icons/diamon-minus.svg"),
            Self::Eyedrop => egui::include_image!("../../assets/icons/pipette.svg"),
            Self::Transition => egui::include_image!("../../assets/icons/transition.svg"),
            Self::TransitionFade => {
                egui::include_image!("../../assets/icons/transition-fade.svg")
            }
            Self::RotateCw => egui::include_image!("../../assets/icons/rotate-cw.svg"),
            Self::Maximize => egui::include_image!("../../assets/icons/maximize-2.svg"),
            Self::HandleBottomRight => {
                egui::include_image!("../../assets/icons/handle-bottom-right.svg")
            }
            Self::Search => egui::include_image!("../../assets/icons/search.svg"),
            Self::Spline => egui::include_image!("../../assets/icons/spline.svg"),
            Self::Diamond => egui::include_image!("../../assets/icons/diamond.svg"),
            Self::DiamondFilled => egui::include_image!("../../assets/icons/diamond-filled.svg"),
            Self::ChevronDown => egui::include_image!("../../assets/icons/chevron-down.svg"),
        }
    }

    pub fn image(self, size: f32, tint: Color32) -> Image<'static> {
        Image::new(self.source())
            .fit_to_exact_size(Vec2::splat(size))
            .tint(tint)
    }
}
