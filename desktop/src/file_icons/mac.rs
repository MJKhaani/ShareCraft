use super::*;
use gpui::ImageFormat;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
use objc2_foundation::{NSDictionary, NSString};

pub(super) fn lookup(kind: &Kind) -> Option<Image> {
    let ty = match kind {
        Kind::Folder => "public.folder",
        Kind::File(ext) if ext.is_empty() => "public.data",
        Kind::File(ext) => ext.as_str(),
    };
    autoreleasepool(|_| {
        // The extension API also works on pre-UTType macOS releases.
        #[allow(deprecated)]
        let icon = NSWorkspace::sharedWorkspace().iconForFileType(&NSString::from_str(ty));
        let tiff = icon.TIFFRepresentation()?;
        let rep = NSBitmapImageRep::imageRepWithData(&tiff)?;
        // SAFETY: An empty dictionary contains no untyped property values.
        let png = unsafe {
            rep.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )?
        };
        Some(Image::from_bytes(ImageFormat::Png, png.to_vec()))
    })
}
