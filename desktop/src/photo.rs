//! Store only a bounded local thumbnail. Neither paths nor photo data enter discovery.
use super::*;
use image::{ImageFormat, ImageReader};
use std::{
    io::{self, Read},
    path::Path,
    sync::Arc,
};

pub(super) fn thumbnail(path: &Path) -> io::Result<Vec<u8>> {
    const MAX: u64 = 12 * 1024 * 1024;
    let metadata = std::fs::symlink_metadata(path)?;
    if !metadata.is_file() || metadata.len() > MAX {
        return Err(io::Error::other(
            "Choose a regular PNG or JPEG up to 12 MiB.",
        ));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX {
        return Err(io::Error::other("Image is too large."));
    }
    decode(bytes)
}
pub(super) fn decode(bytes: Vec<u8>) -> io::Result<Vec<u8>> {
    let mut reader = ImageReader::new(io::Cursor::new(bytes)).with_guessed_format()?;
    if !matches!(reader.format(), Some(ImageFormat::Jpeg | ImageFormat::Png)) {
        return Err(io::Error::other("Choose a PNG or JPEG."));
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(io::Error::other)?;
    use image::ImageDecoder;
    let orientation = decoder.orientation().map_err(io::Error::other)?;
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(io::Error::other)?;
    img.apply_orientation(orientation);
    let side = img.width().min(img.height());
    let square = img.crop_imm(
        (img.width() - side) / 2,
        (img.height() - side) / 2,
        side,
        side,
    );
    Ok(square
        .resize_exact(96, 96, image::imageops::FilterType::Triangle)
        .into_rgba8()
        .into_raw())
}
pub(super) fn preview(settings: &Settings) -> Option<Arc<gpui::RenderImage>> {
    render(settings.avatar_pixels()?)
}
pub(super) fn render(mut rgba: Vec<u8>) -> Option<Arc<gpui::RenderImage>> {
    // Share one square texture. Each view clips it to its own corner radius.
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let frame = image::Frame::new(image::RgbaImage::from_raw(96, 96, rgba)?);
    Some(Arc::new(gpui::RenderImage::new(vec![frame])))
}
// Share the same thumbnail between the OS preview and the LAN publisher.
static ACCOUNT:std::sync::OnceLock<Option<super::peer_photo::Picture>>=std::sync::OnceLock::new();
pub(super) fn account()->Option<super::peer_photo::Picture>{
    ACCOUNT.get().cloned().flatten()
}
struct Account;
impl gpui::Asset for Account {
    type Source = ();
    type Output = Option<Arc<gpui::RenderImage>>;
    fn load(_: (), _: &mut App) -> impl Future<Output = Self::Output> + Send + 'static {
        async {
            let photo=ACCOUNT.get_or_init(||account_photo::load().ok().and_then(super::peer_photo::Picture::new));
            render(photo.as_ref()?.pixels.to_vec())
        }
    }
}
#[derive(IntoElement)]
struct Avatar {
    photo: Option<Arc<gpui::RenderImage>>,
    auto: bool,
    side: f32,
    radius: f32,
    fallback: Div,
}
impl gpui::RenderOnce for Avatar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let photo = self.photo.or_else(|| {
            if self.auto {
                window.use_asset::<Account>(&(), cx).flatten()
            } else {
                None
            }
        });
        match photo {
            Some(image) => div()
                .debug_selector(|| "picture-avatar".into())
                .size(px(self.side))
                .flex_none()
                .rounded(px(self.radius))
                .overflow_hidden()
                .child(gpui::img(image).rounded(px(self.radius)).size_full()),
            None => self.fallback,
        }
    }
}
pub(super) fn avatar(
    photo: &Option<Arc<gpui::RenderImage>>,
    s: &Settings,
    side: f32,
    fallback: Div,
) -> Div {
    div()
        .flex_none()
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .child(Avatar {
            photo: photo.clone(),
            auto: !s.hide_account_photo,
            side,
            radius: side / 2.,
            fallback,
        })
}
pub(super) fn sidebar(photo:&Option<Arc<gpui::RenderImage>>,s:&Settings,fallback:Div)->impl IntoElement {
    Avatar { photo:photo.clone(),auto:!s.hide_account_photo,side:38.,radius:9.,fallback }
}
fn pick<V: 'static>(
    account: bool,
    cx: &mut Context<V>,
    apply: impl FnOnce(&mut V, io::Result<Option<Vec<u8>>>) + 'static,
) {
    if account {
        let task = cx
            .background_executor()
            .spawn(async { account_photo::load().map(Some) });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |this, cx| {
                apply(this, result);
                cx.notify();
            });
        })
        .detach();
        return;
    }
    let picker = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Choose a PNG or JPEG".into()),
    });
    let background = cx.background_executor().clone();
    cx.spawn(async move |view, cx| {
        let result = match picker.await {
            Ok(Ok(Some(paths))) if !paths.is_empty() => background
                .spawn(async move { thumbnail(&paths[0]) })
                .await
                .map(Some),
            Ok(Ok(_)) => Ok(None),
            _ => Err(io::Error::other("Photo picker unavailable")),
        };
        let _ = view.update(cx, |this, cx| {
            apply(this, result);
            cx.notify();
        });
    })
    .detach();
}

impl Desktop {
    pub(super) fn choose_photo(&mut self, account: bool, cx: &mut Context<Self>) {
        if self.opening_picker {
            return;
        }
        self.opening_picker = true;
        pick(account, cx, |this, result| {
            this.opening_picker = false;
            match result {
                Ok(Some(pixels)) => {
                    let mut next = this.rt.settings.clone();
                    let result = next
                        .set_avatar_pixels(Some(&pixels))
                        .and_then(|_| this.rt.save_settings(next));
                    if result.is_ok() {
                        this.photo = preview(&this.rt.settings);
                    }
                    this.report(result, "Profile picture saved.");
                }
                Ok(None) => {}
                Err(e) => this.notice = format!("Cannot use photo: {e}"),
            }
        });
    }
}
impl Launch {
    pub(super) fn pick_photo(&mut self, account: bool, cx: &mut Context<Self>) {
        if self.picking || self.busy() {
            return;
        }
        self.picking = true;
        pick(account, cx, |this, result| {
            this.picking = false;
            match result {
                Ok(Some(pixels)) => {
                    if let Some(s) = this.settings.as_mut() {
                        if s.set_avatar_pixels(Some(&pixels)).is_ok() {
                            this.setup_photo = preview(s);
                            this.notice = "Profile picture selected.".into();
                        }
                    }
                }
                Ok(None) => {}
                Err(e) => this.notice = format!("Cannot use photo: {e}"),
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_thumbnail_is_bounded_and_removable() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("local.png");
        image::RgbaImage::from_pixel(20, 10, image::Rgba([20, 50, 70, 255]))
            .save(&file)
            .unwrap();
        let pixels = thumbnail(&file).unwrap();
        assert_eq!(pixels.len(), 96 * 96 * 4);
        let mut settings = Settings::default();
        settings.set_avatar_pixels(Some(&pixels)).unwrap();
        let path = dir.path().join("settings.json");
        settings.save(&path).unwrap();
        let mut saved = Settings::load(&path).unwrap();
        assert_eq!(saved.avatar_pixels().unwrap(), pixels);
        assert!(preview(&saved).is_some());
        saved.set_avatar_pixels(None).unwrap();
        assert!(preview(&saved).is_none());
        assert!(thumbnail(&path).is_err());
    }
}
