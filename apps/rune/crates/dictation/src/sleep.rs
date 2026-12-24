//! What the operating system has a say in: its sleep, and its microphone switch.

use crate::engine::close_for_sleep;

/// Whether macOS will actually feed this process audio, asking the reader the
/// first time. A denied microphone yields silence and no error, so it is asked
/// before the stream opens. Nothing else has such a gate.
#[cfg(target_os = "macos")]
pub(crate) async fn microphone_permitted() -> bool {
    use objc2::runtime::Bool;
    use objc2::{class, msg_send};
    use objc2_foundation::NSString;

    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {}

    /// `AVMediaTypeAudio`.
    const AUDIO: &str = "soun";
    fn permitted() -> bool {
        let audio = NSString::from_str(AUDIO);
        // SAFETY: both are AVFoundation class methods with these signatures.
        let status: isize = unsafe { msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: &*audio] };
        status == 3
    }
    if permitted() {
        return true;
    }
    {
        let audio = NSString::from_str(AUDIO);
        let done = block2::RcBlock::new(|_: Bool| {});
        // SAFETY: as above; the block is copied by the callee.
        let _: () = unsafe {
            msg_send![class!(AVCaptureDevice), requestAccessForMediaType: &*audio, completionHandler: &*done]
        };
    }
    permitted()
}

#[cfg(not(target_os = "macos"))]
pub(crate) async fn microphone_permitted() -> bool {
    true
}

/// Closes a recording as the Mac goes down, inside the notification it waits on.
#[cfg(target_os = "macos")]
pub(crate) fn watch(interrupted: impl Fn() + Clone + Send + 'static) {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::{NSWorkspace, NSWorkspaceWillSleepNotification};
    use objc2_foundation::NSNotification;

    let block = RcBlock::new(move |_: NonNull<NSNotification>| close_for_sleep(interrupted.clone()));
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: the name is AppKit's own constant, no object filter, and a nil
    // queue runs the block on the posting thread.
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(Some(NSWorkspaceWillSleepNotification), None, None, &block)
    };
    // Lives as long as the app; nothing ever removes it.
    std::mem::forget(observer);
}

/// Closes a recording on logind's `PrepareForSleep`, holding a delay lock so
/// the machine waits for it. Without the lock the suspend can land first.
#[cfg(target_os = "linux")]
pub(crate) fn watch(interrupted: impl Fn() + Clone + Send + Sync + 'static) {
    crate::engine::spawn(async move {
        if let Err(e) = logind(interrupted).await {
            log::debug!("no word of this machine's sleep: {e}");
        }
    });
}

#[cfg(target_os = "linux")]
async fn logind(interrupted: impl Fn() + Clone + Send + Sync + 'static) -> zbus::Result<()> {
    use futures::StreamExt;

    let conn = zbus::Connection::system().await?;
    let logind = zbus::Proxy::new(
        &conn,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await?;
    let mut signals = logind.receive_signal("PrepareForSleep").await?;
    let inhibit = || async {
        let args = ("sleep", "Dray", "Closing the microphone before sleep", "delay");
        logind
            .call::<_, _, zbus::zvariant::OwnedFd>("Inhibit", &args)
            .await
            .inspect_err(|e| log::debug!("could not hold the sleep back: {e}"))
            .ok()
    };
    // A file descriptor: held while open, released by dropping it.
    let mut lock = inhibit().await;
    while let Some(msg) = signals.next().await {
        // `true` going down, `false` coming back.
        if msg.body().deserialize::<bool>()? {
            let interrupted = interrupted.clone();
            tokio::task::block_in_place(|| close_for_sleep(interrupted));
            lock = None;
        } else if lock.is_none() {
            lock = inhibit().await;
        }
    }
    Ok(())
}

/// Closes a recording on the power manager's suspend notice, which Windows
/// waits on for up to two seconds.
#[cfg(windows)]
pub(crate) fn watch(interrupted: impl Fn() + Clone + Send + Sync + 'static) {
    use std::ffi::c_void;

    use windows_sys::Win32::System::Power::{
        PowerRegisterSuspendResumeNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMSUSPEND};

    type Told = Box<dyn Fn() + Send + Sync>;
    unsafe extern "system" fn on_power(context: *const c_void, kind: u32, _: *const c_void) -> u32 {
        if kind == PBT_APMSUSPEND {
            // SAFETY: the `Told` leaked below, which nothing frees.
            let told: &'static Told = unsafe { &*(context as *const Told) };
            close_for_sleep(told);
        }
        0
    }

    // Both live as long as the app; nothing ever unregisters.
    let context: &'static Told = Box::leak(Box::new(Box::new(interrupted) as Told));
    let params: &'static DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(on_power),
        Context: context as *const Told as *mut c_void,
    }));
    let mut handle = std::ptr::null_mut();
    // SAFETY: `params` outlives the registration.
    let err = unsafe {
        PowerRegisterSuspendResumeNotification(
            DEVICE_NOTIFY_CALLBACK,
            params as *const DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS as *mut c_void,
            &mut handle,
        )
    };
    if err != 0 {
        log::warn!(
            "no word of this machine's sleep: {}",
            std::io::Error::from_raw_os_error(err as i32)
        );
    }
}
