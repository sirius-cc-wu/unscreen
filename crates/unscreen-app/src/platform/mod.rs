pub mod mock;

#[cfg(not(target_os = "android"))]
pub mod desktop;

#[cfg(target_os = "android")]
pub mod android;

pub use mock::DesktopMockPlatform;
pub use mock::MockPlatformServices;

#[cfg(not(target_os = "android"))]
pub use desktop::DesktopPlatformServices;

#[cfg(target_os = "android")]
pub use android::AndroidPlatformServices;
