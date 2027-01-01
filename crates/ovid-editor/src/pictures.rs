//! The pictures of a piece, as its page shows them.
//!
//! A picture is read when its line is first laid out, on another thread. Until
//! then, and if there is none, the page shows its Markdown.

use gpui::{ClipboardEntry, Image, RenderImage, SMOOTH_SVG_SCALE_FACTOR, SvgRenderer};
use image::metadata::Orientation;
use image::{DynamicImage, Frame, ImageDecoder as _, ImageReader};
use ovid_markdown::pictures::is_picture;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// The most pixels a picture is kept with. A photo can have ten times as many, but
/// twice the column is wide enough for a sharp screen. GPUI draws none that is
/// taller, as a picture of a long web page can be.
const WIDEST: u32 = 1440;
const TALLEST: u32 = 16384;

/// A picture that the writer wants on the page. It has no address yet.
#[derive(Debug, Clone)]
pub enum NewPicture {
    File(PathBuf),
    Copied(Image),
}

impl NewPicture {
    /// The pictures in what was pasted or dropped. There are none if something else
    /// was copied, such as the files of some pieces.
    pub fn all_in(entries: &[ClipboardEntry]) -> Vec<Self> {
        let in_entry = |entry: &ClipboardEntry| match entry {
            ClipboardEntry::String(_) => vec![],
            ClipboardEntry::Image(image) => vec![Self::Copied(image.clone())],
            ClipboardEntry::ExternalPaths(files) => {
                let pictures = files.paths().iter().filter(|path| is_picture(path));
                pictures.cloned().map(Self::File).collect()
            }
        };
        entries.iter().flat_map(in_entry).collect()
    }
}

/// A picture that was read.
#[derive(Debug, Clone)]
pub struct Picture {
    pub image: Arc<RenderImage>,
    /// In points, if there is room for that.
    size: [f32; 2],
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        self.image == other.image
    }
}

impl Eq for Picture {}

impl Hash for Picture {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.image.id.hash(state);
    }
}

impl Picture {
    /// The size it is drawn in, no wider than `width`, in whole points.
    pub fn fit(&self, width: f32) -> [f32; 2] {
        let scale = (width / self.size[0]).min(1.0);
        self.size.map(|side| (side * scale).round().max(1.0))
    }
}

/// What is at an address.
#[derive(Default)]
pub struct Known {
    picture: Option<Picture>,
    /// When the file was changed last. None if there is none.
    changed: Option<SystemTime>,
}

#[derive(Default)]
pub struct Pictures {
    /// Where the addresses in the piece start from.
    folder: Option<PathBuf>,
    by_address: HashMap<String, Known>,
    /// Those that are still to be read.
    wanted: Vec<String>,
}

impl Pictures {
    /// The piece is in `folder` now. True if it wasn't before.
    pub fn set_folder(&mut self, folder: Option<&Path>) -> bool {
        let is_new = self.folder.as_deref() != folder;
        self.folder = folder.map(Path::to_owned);
        is_new
    }

    /// Read those again whose files aren't the same as before. They are shown as they
    /// were until then.
    pub fn look_again(&mut self) {
        let is_other = |(address, known): &(&String, &Known)| {
            self.path(address).and_then(|path| changed(&path)) != known.changed
        };
        let others = self.by_address.iter().filter(is_other);
        self.wanted = others.map(|(address, _)| address.clone()).collect();
    }

    /// The picture at `address`, if it has been read.
    pub fn get(&mut self, address: &str) -> Option<Picture> {
        if let Some(known) = self.by_address.get(address) {
            return known.picture.clone();
        }
        self.by_address.insert(address.into(), Known::default());
        self.wanted.push(address.into());
        None
    }

    /// Those that are to be read now, and their files.
    pub fn take_wanted(&mut self) -> Vec<(String, PathBuf)> {
        let wanted = std::mem::take(&mut self.wanted).into_iter();
        wanted
            .filter_map(|address| Some((self.path(&address)?, address)))
            .map(|(path, address)| (address, path))
            .collect()
    }

    /// This is in the file at `path`. It is for `address`, unless the piece is
    /// somewhere else by now.
    pub fn has_come(&mut self, address: String, path: &Path, known: Known) {
        if self.path(&address).as_deref() == Some(path) {
            self.by_address.insert(address, known);
        }
    }

    /// The file at `address`. None if that isn't one beside the piece: nothing is
    /// fetched from the web, and only a website knows where its `/` is.
    fn path(&self, address: &str) -> Option<PathBuf> {
        if address.contains("://") || address.starts_with('/') {
            return None;
        }
        let address = percent_encoding::percent_decode_str(address).decode_utf8();
        Some(self.folder.as_ref()?.join(&*address.ok()?))
    }
}

/// When the file was changed last. What isn't a file, such as a device, may have no end.
fn changed(path: &Path) -> Option<SystemTime> {
    let file = path.metadata().ok().filter(|file| file.is_file());
    file?.modified().ok()
}

/// What is in the file. If it can't be read now, the next look tries again.
pub fn read(path: &Path, svg: &SvgRenderer) -> Known {
    let read = || {
        let changed = changed(path)?;
        let bytes = std::fs::read(path).ok()?;
        Some(Known {
            picture: picture(bytes, svg),
            changed: Some(changed),
        })
    };
    read().unwrap_or_default()
}

/// The picture in the bytes of a file. One that moves is shown by its first frame.
fn picture(bytes: Vec<u8>, svg: &SvgRenderer) -> Option<Picture> {
    if image::guess_format(&bytes).is_err() {
        let image = svg.render_single_frame(&bytes, 1.0).ok()?;
        let size = image.size(0);
        let size = [size.width, size.height].map(|side| side.0 as f32 / SMOOTH_SVG_SCALE_FACTOR);
        return Some(Picture { image, size });
    }
    let reader = ImageReader::new(Cursor::new(bytes));
    let mut decoder = reader.with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    let size = [image.width() as f32, image.height() as f32];
    if image.width() > WIDEST || image.height() > TALLEST {
        image = image.thumbnail(WIDEST, TALLEST);
    }
    let mut pixels = image.into_rgba8();
    // GPUI wants blue first.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let image = Arc::new(RenderImage::new(vec![Frame::new(pixels)]));
    Some(Picture { image, size })
}
