//! The fonts the app brings with it.

use gpui::App;
use std::borrow::Cow;

const BUNDLED: [&[u8]; 9] = [
    include_bytes!("../../../assets/fonts/SourceSerif4-Regular.otf"),
    include_bytes!("../../../assets/fonts/SourceSerif4-It.otf"),
    include_bytes!("../../../assets/fonts/SourceSerif4-Bold.otf"),
    include_bytes!("../../../assets/fonts/SourceSerif4-BoldIt.otf"),
    include_bytes!("../../../assets/fonts/NotoSerifSC-Regular.otf"),
    include_bytes!("../../../assets/fonts/NotoSerifSC-Bold.otf"),
    include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
];

/// Register the bundled fonts. Without them the Mac's own stand in, so a
/// failure is no reason not to open.
pub fn load(cx: &App) {
    let bundled = BUNDLED.map(Cow::Borrowed).to_vec();
    if let Err(e) = cx.text_system().add_fonts(bundled) {
        eprintln!("ovid: couldn’t load the bundled fonts: {e}");
    }
}
