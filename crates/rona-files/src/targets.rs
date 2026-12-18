//! Target tool bawaan ekosistem Rona. Core hanya mengenal `RonaTarget` sebagai tag terbuka;
//! nama tool konkret didefinisikan di sini, di luar core.

use rona_core::RonaTarget;

pub const REEL: RonaTarget = RonaTarget::from_static("reel");
pub const FORMA: RonaTarget = RonaTarget::from_static("forma");
pub const APP: RonaTarget = RonaTarget::from_static("app");
