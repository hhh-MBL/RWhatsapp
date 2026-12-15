//! The product's own icons.
//!
//! gpui-component ships a general-purpose set; a messaging client needs a
//! call, a paperclip, a double tick. Those live in `assets/icons` and are
//! embedded at build time by [`crate::assets`].
//!
//! They are addressed through this enum rather than by path string so a
//! renamed or deleted file is a compile error at every call site instead of a
//! blank square at runtime — the same guarantee `IconName` gives for the
//! library's own set. `icons_all_resolve` holds the two halves together.

use gpui_component::Icon;

/// An icon this product ships itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductIcon {
    Gallery,
    Dialpad,
    Calls,
    Members,
    AddPerson,
    Camera,
    Phone,
    PhoneOff,
    Video,
    VideoOff,
    Mic,
    MicOff,
    Play,
    Pause,
    Stop,
    CheckCheck,
    Clock,
    Paperclip,
    Smile,
    Users,
    UserPlus,
    Reply,
    Forward,
    Image,
    Film,
    FileText,
    Sticker,
    Trash,
    Volume,
    Shield,
    Key,
    Lock,
    Grid,
    MessageSquare,
    WifiOff,
    MinimizeCard,
    /// The status ring: a circle drawn as segments, one per update.
    CircleDashed,
    Channels,
    Send,
    Pin,
    BellOff,
    ArrowUpCircle,
    Search,
    NewChat,
    Settings,
    More,
    Copy,
    EmojiSmile,
    EmojiAnimals,
    EmojiFood,
    EmojiSports,
    EmojiTravel,
    EmojiObjects,
    EmojiSymbols,
    EmojiFlags,
    WaCallEnd,
    WaCallAccept,
    WaMicFilled,
    WaMicOffFilled,
    WaVideocamFilled,
    WaVideocamOffFilled,
    WaScreenShare,
    WaCallAddPerson,
    WaCiStar,
    WaCiBell,
    WaCiTimer,
    WaCiShield,
    WaCiPalette,
    WaCiHeart,
    WaCiList,
    WaCiDownload,
    WaCiClear,
    WaCiBlock,
    WaCiReport,
    WaCiDelete,
    WaCiEdit,
}

impl ProductIcon {
    /// Every icon, so a test can prove each one actually loads.
    pub const ALL: [Self; 76] = [
        Self::Gallery,
        Self::Dialpad,
        Self::Calls,
        Self::Members,
        Self::AddPerson,
        Self::Camera,
        Self::Phone,
        Self::PhoneOff,
        Self::Video,
        Self::VideoOff,
        Self::Mic,
        Self::MicOff,
        Self::Play,
        Self::Pause,
        Self::Stop,
        Self::CheckCheck,
        Self::Clock,
        Self::Paperclip,
        Self::Smile,
        Self::Users,
        Self::UserPlus,
        Self::Reply,
        Self::Forward,
        Self::Image,
        Self::Film,
        Self::FileText,
        Self::Sticker,
        Self::Trash,
        Self::Volume,
        Self::Shield,
        Self::Key,
        Self::Lock,
        Self::Grid,
        Self::MessageSquare,
        Self::WifiOff,
        Self::MinimizeCard,
        Self::CircleDashed,
        Self::Channels,
        Self::Send,
        Self::Pin,
        Self::BellOff,
        Self::ArrowUpCircle,
        Self::Search,
        Self::NewChat,
        Self::Settings,
        Self::More,
        Self::Copy,
        Self::EmojiSmile,
        Self::EmojiAnimals,
        Self::EmojiFood,
        Self::EmojiSports,
        Self::EmojiTravel,
        Self::EmojiObjects,
        Self::EmojiSymbols,
        Self::EmojiFlags,
        Self::WaCallEnd,
        Self::WaCallAccept,
        Self::WaMicFilled,
        Self::WaMicOffFilled,
        Self::WaVideocamFilled,
        Self::WaVideocamOffFilled,
        Self::WaScreenShare,
        Self::WaCallAddPerson,
        Self::WaCiStar,
        Self::WaCiBell,
        Self::WaCiTimer,
        Self::WaCiShield,
        Self::WaCiPalette,
        Self::WaCiHeart,
        Self::WaCiList,
        Self::WaCiDownload,
        Self::WaCiClear,
        Self::WaCiBlock,
        Self::WaCiReport,
        Self::WaCiDelete,
        Self::WaCiEdit,
    ];

    /// Path inside the embedded asset bundle.
    pub fn path(self) -> &'static str {
        match self {
            Self::Gallery => "icons/wa-gallery.svg",
            Self::Dialpad => "icons/wa-dialpad.svg",
            Self::Calls => "icons/wa-calls.svg",
            Self::Members => "icons/wa-members.svg",
            Self::AddPerson => "icons/wa-addperson.svg",
            Self::Camera => "icons/wa-camera.svg",
            Self::Phone => "icons/phone.svg",
            Self::PhoneOff => "icons/phone-off.svg",
            Self::Video => "icons/video.svg",
            Self::VideoOff => "icons/video-off.svg",
            Self::Mic => "icons/mic.svg",
            Self::MicOff => "icons/mic-off.svg",
            Self::Play => "icons/play.svg",
            Self::Pause => "icons/pause.svg",
            Self::Stop => "icons/stop.svg",
            Self::CheckCheck => "icons/check-check.svg",
            Self::Clock => "icons/clock.svg",
            Self::Paperclip => "icons/paperclip.svg",
            Self::Smile => "icons/smile.svg",
            Self::Users => "icons/users.svg",
            Self::UserPlus => "icons/user-plus.svg",
            Self::Reply => "icons/reply.svg",
            Self::Forward => "icons/forward.svg",
            Self::Image => "icons/image.svg",
            Self::Film => "icons/film.svg",
            Self::FileText => "icons/file-text.svg",
            Self::Sticker => "icons/sticker.svg",
            Self::Trash => "icons/trash.svg",
            Self::Volume => "icons/volume.svg",
            Self::Shield => "icons/shield.svg",
            Self::Key => "icons/key.svg",
            Self::Lock => "icons/lock.svg",
            Self::Grid => "icons/grid.svg",
            Self::MessageSquare => "icons/message-square.svg",
            Self::WifiOff => "icons/wifi-off.svg",
            Self::MinimizeCard => "icons/minimize-card.svg",
            Self::CircleDashed => "icons/circle-dashed.svg",
            Self::Channels => "icons/channels.svg",
            Self::Send => "icons/send.svg",
            Self::Pin => "icons/pin.svg",
            Self::BellOff => "icons/bell-off.svg",
            Self::ArrowUpCircle => "icons/arrow-up-circle.svg",
            Self::Search => "icons/wa-search.svg",
            Self::NewChat => "icons/wa-new-chat.svg",
            Self::Settings => "icons/wa-settings.svg",
            Self::More => "icons/wa-more.svg",
            Self::Copy => "icons/wa-copy.svg",
            Self::EmojiSmile => "icons/wa-emoji-smile.svg",
            Self::EmojiAnimals => "icons/wa-emoji-animals.svg",
            Self::EmojiFood => "icons/wa-emoji-food.svg",
            Self::EmojiSports => "icons/wa-emoji-sports.svg",
            Self::EmojiTravel => "icons/wa-emoji-travel.svg",
            Self::EmojiObjects => "icons/wa-emoji-objects.svg",
            Self::EmojiSymbols => "icons/wa-emoji-symbols.svg",
            Self::EmojiFlags => "icons/wa-emoji-flags.svg",
            Self::WaCallEnd => "icons/wa-call-end.svg",
            Self::WaCallAccept => "icons/wa-call-accept.svg",
            Self::WaMicFilled => "icons/wa-mic-filled.svg",
            Self::WaMicOffFilled => "icons/wa-mic-off-filled.svg",
            Self::WaVideocamFilled => "icons/wa-videocam-filled.svg",
            Self::WaVideocamOffFilled => "icons/wa-videocam-off-filled.svg",
            Self::WaScreenShare => "icons/wa-screen-share.svg",
            Self::WaCallAddPerson => "icons/wa-call-add-person.svg",
            Self::WaCiStar => "icons/wa-ci-star.svg",
            Self::WaCiBell => "icons/wa-ci-bell.svg",
            Self::WaCiTimer => "icons/wa-ci-timer.svg",
            Self::WaCiShield => "icons/wa-ci-shield.svg",
            Self::WaCiPalette => "icons/wa-ci-palette.svg",
            Self::WaCiHeart => "icons/wa-ci-heart.svg",
            Self::WaCiList => "icons/wa-ci-list.svg",
            Self::WaCiDownload => "icons/wa-ci-download.svg",
            Self::WaCiClear => "icons/wa-ci-clear.svg",
            Self::WaCiBlock => "icons/wa-ci-block.svg",
            Self::WaCiReport => "icons/wa-ci-report.svg",
            Self::WaCiDelete => "icons/wa-ci-delete.svg",
            Self::WaCiEdit => "icons/wa-ci-edit.svg",
        }
    }
}

impl From<ProductIcon> for Icon {
    fn from(icon: ProductIcon) -> Self {
        Icon::default().path(icon.path())
    }
}

#[cfg(test)]
mod tests {
    use super::ProductIcon;
    use crate::assets::CustomIcons;

    /// The enum and the asset folder are two halves of one thing; this is what
    /// keeps a renamed file from becoming a blank square in a toolbar.
    #[test]
    fn every_icon_resolves_to_an_embedded_asset() {
        for icon in ProductIcon::ALL {
            let asset = CustomIcons::get(icon.path())
                .unwrap_or_else(|| panic!("{icon:?} has no asset at {}", icon.path()));
            assert!(
                asset.data.starts_with(b"<svg"),
                "{icon:?} does not look like an SVG"
            );
        }
    }

    /// And the other direction: an icon added to the folder but never wired
    /// into the enum is dead weight in the binary.
    #[test]
    fn every_embedded_asset_is_reachable_from_the_enum() {
        let known: Vec<&str> = ProductIcon::ALL.iter().map(|i| i.path()).collect();
        for path in CustomIcons::iter() {
            assert!(
                known.contains(&path.as_ref()),
                "{path} is embedded but no ProductIcon names it"
            );
        }
    }
}
