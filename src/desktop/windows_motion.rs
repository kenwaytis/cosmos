//! Windows exposes Settings → Accessibility → Animation effects as client-area
//! animation. GPUI 0.3.16 does not propagate that preference into App.
use gpui::{App, Context, Window};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
};

fn reduced_motion() -> Option<bool> {
    let mut enabled: windows_sys::core::BOOL = 0;
    // SAFETY: this GET action writes one BOOL to our live stack slot. No
    // update flags are passed, and a failed read leaves GPUI unchanged.
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
    };
    (ok != 0).then_some(enabled == 0)
}

fn sync(cx: &mut App) {
    if let Some(reduced) = reduced_motion() {
        cx.set_reduce_motion(reduced);
    }
}

pub fn observe(win: &mut Window, cx: &mut Context<super::Desk>) {
    sync(cx);
    // Returning from Windows Settings is the next natural refresh point.
    // Keep this local to the workspace; no global hooks or polling.
    cx.observe_window_activation(win, |_, win, cx| {
        if win.is_window_active() {
            sync(cx);
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_client_animation_preference_without_writing_it() {
        assert!(super::reduced_motion().is_some());
    }
}
