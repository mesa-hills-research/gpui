// Modified by Mesa Hills Research, as docs/upstream.md in mesa-hills-research/gpui describes.
#![cfg(target_os = "windows")]

mod clipboard;
mod destination_list;
mod dialog;
mod direct_manipulation;
mod direct_write;
mod directx_atlas;
mod directx_devices;
mod directx_renderer;
mod dispatcher;
mod display;
mod events;
mod keyboard;
mod platform;
mod system_notifications;
mod system_settings;
mod util;
mod vsync;
mod window;
mod wrapper;

pub(crate) use clipboard::*;
pub(crate) use destination_list::*;
pub(crate) use direct_write::*;
pub(crate) use directx_atlas::*;
pub(crate) use directx_devices::*;
pub(crate) use directx_renderer::*;
pub(crate) use dispatcher::*;
pub(crate) use display::*;
pub(crate) use events::*;
pub(crate) use keyboard::*;
pub(crate) use platform::*;
pub(crate) use system_notifications::*;
pub(crate) use system_settings::*;
pub(crate) use util::*;
pub(crate) use vsync::*;
pub(crate) use window::*;
pub(crate) use wrapper::*;

#[cfg(feature = "test-support")]
pub use directx_renderer::DirectXHeadlessRenderer;
pub use platform::WindowsPlatform;

/// A DirectWrite text system for testing text layout without a GPU.
#[cfg(feature = "test-support")]
pub fn text_system() -> anyhow::Result<std::sync::Arc<dyn gpui::PlatformTextSystem>> {
    Ok(std::sync::Arc::new(DirectWriteTextSystem::new(None)?))
}

pub(crate) use windows::Win32::Foundation::HWND;
