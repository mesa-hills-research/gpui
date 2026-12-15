use std::borrow::Cow;

/// The bundled sans-serif family is Roboto. As on Android, `.SystemUIFont` resolves to Roboto.
pub const SANS_FAMILY: &str = "Roboto";

/// The bundled monospace family is DejaVu Sans Mono. GPUI Kit uses it by default on Linux.
pub const MONO_FAMILY: &str = "DejaVu Sans Mono";

/// Returns DejaVu Sans Mono, Roboto Regular, Roboto Medium, and Roboto Bold.
/// [`crate::ScreenshotApp`] loads only these fonts by default. Tests can add others.
///
/// GPUI panics if the requested family isn't loaded. Intermediate weights resolve to the
/// nearest bundled weight. For example, 600 resolves to Bold.
pub fn bundled_fonts() -> Vec<Cow<'static, [u8]>> {
    vec![
        Cow::Borrowed(include_bytes!("../fonts/Roboto-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../fonts/Roboto-Medium.ttf")),
        Cow::Borrowed(include_bytes!("../fonts/Roboto-Bold.ttf")),
        Cow::Borrowed(include_bytes!("../fonts/DejaVuSansMono.ttf")),
    ]
}
