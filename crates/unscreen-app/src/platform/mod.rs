pub mod mock;

#[cfg(target_os = "android")]
pub mod android;

pub use mock::DesktopMockPlatform;
pub use mock::MockPlatformServices;

#[cfg(target_os = "android")]
pub use android::AndroidPlatformServices;
