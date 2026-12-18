use rona_core::{RonaPackage, RonaPlacement, RonaTarget};
use uuid::Uuid;

use super::{build_element_package, build_reveal_layers, build_static_logo_package};

pub(crate) const EVETRY_LOGO_PATH: &str = "M18.4 12v6.8H7L22.9 2.9V.6h-4.5L.2 18.8v4.5h22.7V7.4zM7 .6.2 7.4v6.8L13.8.6zm25.7 17.8V5.5h8.8v2.4h-6.1v2.6H41V13h-5.6v3h6.1v2.4zM44.6 6l.3-.5h2.4L50.2 16h.3l2.9-10.4h2.3l.4.4-3.7 12.4h-4.2zm15.3 12.4V5.5h8.8v2.4h-6.1v2.6h5.6V13h-5.6v3h6.1v2.4zm12-10.5V5.5h10.5v2.4h-3.9v10.4h-2.7V7.9zm14.4 10.5V5.5h6.3q3.1 0 3.1 3.1v2.1q0 2.3-1.7 2.9l2.1 4.1-.3.6h-2.3l-2.3-4.5H89v4.5zm2.7-6.9h3.5q.6 0 .6-.6V8.5q0-.6-.6-.6H89zM99 6l.3-.5h2.3l2.8 5.5 2.8-5.5h2.3l.3.5-4.1 7.8v4.5H103v-4.5z";

pub fn build() -> RonaPackage {
    let mut pkg = build_element_package(
        Uuid::from_u128(0x6e76_6574_7279_4c6f_676f_0000_0000_0001),
        "Logo Evetry",
        "Wordmark vektor resmi Evetry dengan animasi reveal.",
        110,
        24,
        RonaPlacement {
            x: rona_core::Length::Percent((0.5) * 100.0),
            y: rona_core::Length::Percent((0.18) * 100.0),
            width: rona_core::SizeSpec::percent((0.19) * 100.0),
            ..Default::default()
        },
        1.0,
        build_reveal_layers(
            "evetry",
            EVETRY_LOGO_PATH,
            110.0,
            24.0,
            24.0,
            32.7,
            43.45,
            7.0,
        ),
    );
    pkg.manifest.targets = vec![RonaTarget::from_static("reel")];
    pkg
}

/// Versi statis (tanpa animasi) untuk panel Brand Forma.
pub fn build_static() -> RonaPackage {
    build_static_logo_package(
        Uuid::from_u128(0x6e76_6574_7279_4c6f_676f_466f_726d_0001),
        "Logo Evetry",
        "Wordmark vektor statis resmi Evetry.",
        EVETRY_LOGO_PATH,
        110,
        24,
        RonaPlacement {
            x: rona_core::Length::Percent((0.5) * 100.0),
            y: rona_core::Length::Percent((0.15) * 100.0),
            width: rona_core::SizeSpec::percent((0.22) * 100.0),
            ..Default::default()
        },
    )
}
