// What the app calls in the Rust library (`crates/pile-ios`, and gpui-mobile's iOS layer in it).

#ifndef PILE_IOS_H
#define PILE_IOS_H

#include <stdbool.h>
#include <stdint.h>

// pile: registers the page as the app GPUI runs. Call once, before gpui_ios_run_demo.
void pile_ios_register(void);
// pile: how to keep running in the back (begin returns a UIBackgroundTaskIdentifier, end takes
// it), so the sync started going there finishes. Call before pile_ios_register.
void pile_ios_set_background_task(uint64_t (*begin)(void), void (*end)(uint64_t task));
// pile: a URL opened from outside (another device's code, `pile:j1.…`). Any time, launch included:
// pile keeps it until its page is up, then opens Settings and joins with it.
void pile_ios_open_url(const char *url);

// gpui-mobile: GPUI draws into a view controller the app places, instead of its own window.
// Call before gpui_ios_run_demo.
void gpui_ios_set_embedded(void);
// Starts GPUI with what was registered and opens its window.
void gpui_ios_run_demo(void);
// The window GPUI opened, for the calls below.
void *gpui_ios_get_window(void);
// The view controller GPUI draws into (embedded), to add to the app's own view.
void *gpui_ios_view_controller(void *window);
// After the app changed the view controller's view frame.
void gpui_ios_layout_view(void *window);
// Draws a frame; false when GPUI wants no more until something changes.
bool gpui_ios_request_frame(void *window);
// Called by GPUI when it wants frames again after saying no.
void gpui_ios_set_frame_waker(void *window, void (*waker)(void *context), void *context);

void gpui_ios_will_enter_foreground(void *app);
void gpui_ios_did_become_active(void *app);
void gpui_ios_will_resign_active(void *app);
void gpui_ios_did_enter_background(void *app);
void gpui_ios_will_terminate(void *app);

#endif
