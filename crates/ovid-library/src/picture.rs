//! The files of pictures, beside the pieces that show them.

use crate::name;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::Path;

/// Where Ovid puts pictures, beside the piece.
const FOLDER: &str = "images";

/// Have the picture at `file` where a piece in `folder` finds it, and give its
/// address there. One that is in that folder already stays where it is.
pub fn bring(folder: &Path, file: &Path) -> io::Result<String> {
    let file = file.canonicalize()?;
    if let Ok(inside) = file.strip_prefix(folder.canonicalize()?) {
        return Ok(address(inside));
    }
    let kind = file.extension().unwrap_or_default().to_string_lossy();
    keep(folder, &name::stem(&file), &kind, &fs::read(&file)?)
}

/// Keep a picture for a piece in `folder`, and give its address there. It is called
/// `name`, with a number if that is another picture.
pub fn keep(folder: &Path, name: &str, kind: &str, bytes: &[u8]) -> io::Result<String> {
    let name = name::clean(name).unwrap_or_else(|| FOLDER.into());
    // A space would have to be written as `%20` in the piece.
    let name = name.replace(' ', "-");
    fs::create_dir_all(folder.join(FOLDER))?;
    let mut n = 1;
    loop {
        let path = match n {
            1 => format!("{FOLDER}/{name}.{kind}"),
            n => format!("{FOLDER}/{name}-{n}.{kind}"),
        };
        let to = folder.join(&path);
        match File::create_new(&to) {
            Ok(mut file) => {
                let written = file.write_all(bytes);
                written.inspect_err(|_| drop(fs::remove_file(&to)))?;
            }
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            Err(_) if fs::read(&to).is_ok_and(|there| there == bytes) => {}
            Err(_) => {
                n += 1;
                continue;
            }
        }
        return Ok(address(Path::new(&path)));
    }
}

/// `path` as Markdown and a website read it, with nothing that has a meaning there.
fn address(path: &Path) -> String {
    let mut address = String::new();
    for c in path.to_string_lossy().chars() {
        match c.is_ascii() && !c.is_ascii_alphanumeric() && !"-._~/".contains(c) {
            true => address.push_str(&format!("%{:02X}", c as u32)),
            false => address.push(c),
        }
    }
    address
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn a_picture_never_takes_the_place_of_another() {
        let folder = TempDir::new().unwrap();
        let keep = |name, bytes: &[u8]| keep(folder.path(), name, "png", bytes).unwrap();
        assert_eq!(keep("远山", b"1"), "images/远山.png");
        assert_eq!(keep("远山", b"2"), "images/远山-2.png");
        // The same one is there already.
        assert_eq!(keep("远山", b"1"), "images/远山.png");
        assert_eq!(keep("远山", b"2"), "images/远山-2.png");
        assert_eq!(
            keep("Screen 1\u{202f}(2)", b"3"),
            "images/Screen-1-%282%29.png"
        );
        assert_eq!(
            fs::read(folder.path().join("images/远山.png")).unwrap(),
            b"1"
        );
        assert_eq!(
            fs::read_dir(folder.path().join("images")).unwrap().count(),
            3
        );
    }

    #[test]
    fn a_picture_beside_the_piece_stays_where_it_is() {
        let folder = TempDir::new().unwrap();
        let elsewhere = TempDir::new().unwrap();
        for (folder, picture) in [(&folder, "图/a b.jpg"), (&elsewhere, "c d.JPG")] {
            let path = folder.path().join(picture);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, picture).unwrap();
        }
        let bring = |file: &Path| bring(folder.path(), file).unwrap();
        assert_eq!(bring(&folder.path().join("图/a b.jpg")), "图/a%20b.jpg");
        assert!(!folder.path().join("images").exists());
        assert_eq!(bring(&elsewhere.path().join("c d.JPG")), "images/c-d.JPG");
        assert!(elsewhere.path().join("c d.JPG").exists());
    }
}
