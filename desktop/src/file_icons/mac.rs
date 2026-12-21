use super::*;
use gpui::ImageFormat;
use objc2::{AnyThread, rc::autoreleasepool};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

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
        // Ask AppKit for one Retina-sized representation instead of encoding
        // the whole multi-resolution icon as TIFF and then decoding it again.
        let mut rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(88., 88.));
        // SAFETY: AppKit receives a live destination rect and no untyped hints.
        let cg = unsafe { icon.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
        let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &cg);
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
