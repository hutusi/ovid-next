//! Pictures that the writer adds to a piece, and the files they get.

use super::{PieceView, Trouble, name_for};
use gpui::{Context, Image, ImageFormat};
use ovid_editor::NewPicture;
use ovid_library::{name, picture};
use rust_i18n::t;
use std::borrow::Cow;
use std::io::{self, Cursor};

impl PieceView {
    /// Keep pictures that were pasted or dropped beside the piece, and put them on the
    /// page. Undo takes them off the page, and leaves the files for a redo.
    pub(super) fn add_pictures(&mut self, pictures: &[NewPicture], cx: &mut Context<Self>) {
        match self.keep_pictures(pictures, cx) {
            Ok(addresses) => self
                .editor
                .update(cx, |e, cx| e.put_pictures(&addresses, cx)),
            Err(why) => {
                // A question about the piece itself comes first.
                let why = Trouble::Other(why.into_owned().into());
                self.trouble.get_or_insert(why);
                cx.notify();
            }
        }
    }

    /// Where the piece finds them then, or why not.
    fn keep_pictures(
        &self,
        pictures: &[NewPicture],
        cx: &Context<Self>,
    ) -> Result<Vec<String>, Cow<'static, str>> {
        let folder = self.folder().ok_or_else(|| t!("picture.nowhere"))?;
        let name = match self.path() {
            Some(path) => name::stem(path),
            None => name_for(&self.editor.read(cx).snapshot().text()),
        };
        let keep = |picture: &NewPicture| match picture {
            NewPicture::File(file) => picture::bring(folder, file),
            NewPicture::Copied(image) => {
                let (kind, bytes) = for_websites(image)?;
                picture::keep(folder, &name, kind, &bytes)
            }
        };
        let kept: io::Result<_> = pictures.iter().map(keep).collect();
        kept.map_err(|e| t!("picture.failed", why = e))
    }
}

/// A picture from the clipboard as a file that every browser shows, and its kind. Some
/// apps, such as Preview, only give a TIFF.
fn for_websites(picture: &Image) -> io::Result<(&'static str, Cow<'_, [u8]>)> {
    use ImageFormat::{Gif, Jpeg, Png, Svg, Webp};
    if matches!(picture.format, Png | Jpeg | Webp | Gif | Svg) {
        return Ok((picture.format.extension(), (&picture.bytes).into()));
    }
    let mut png = Cursor::new(Vec::new());
    image::load_from_memory(&picture.bytes)
        .and_then(|pixels| pixels.write_to(&mut png, image::ImageFormat::Png))
        .map_err(io::Error::other)?;
    Ok(("png", png.into_inner().into()))
}
