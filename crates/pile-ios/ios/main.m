// The iOS app around pile. Apps built with the iOS 27 SDK must use the scene lifecycle (one without
// it stops at launch), and gpui-mobile makes its own window without a scene, so GPUI runs embedded:
// this file owns the window and its scene, and hosts GPUI's view controller in it, between the
// status bar and the keyboard. Everything drawn is GPUI's (crates/pile-ios).

#import <UIKit/UIKit.h>
#import "pile_ios.h"

// GPUI's view, kept between the safe area's top and the keyboard, with frames driven by the
// display: while GPUI asks for them, then paused until it wants more, so a still page costs no CPU.
@interface PileViewController : UIViewController
@property (nonatomic, assign) void *gpuiWindow;
@property (nonatomic, strong) UIViewController *gpui;
@property (nonatomic, strong) UIView *frameView;
@property (nonatomic, strong) CADisplayLink *displayLink;
- (void)startFrames;
- (void)stopFrames;
@end

static void PileResumeFrames(void *context) {
    PileViewController *controller = (__bridge PileViewController *)context;
    controller.displayLink.paused = NO;
}

// Background tasks pile holds: the sync it starts going to the back runs in one (pile::sync's
// keep_running_with), so iOS doesn't suspend it part way (docs/research/sync-release.md §3.6, G5).
// Main thread only: UIKit calls the expiry handler there, and GPUI's foreground is there.
static NSMutableSet<NSNumber *> *PileBackgroundTasks;

static void PileEndBackgroundTask(uint64_t task) {
    NSNumber *key = @(task);
    if (![PileBackgroundTasks containsObject:key]) {
        return;
    }
    [PileBackgroundTasks removeObject:key];
    [UIApplication.sharedApplication endBackgroundTask:(UIBackgroundTaskIdentifier)task];
}

// If iOS runs out of time first, the task ends there: the push stops part way, which sync takes
// as an interrupted push and finishes on the next one.
static uint64_t PileBeginBackgroundTask(void) {
    __block UIBackgroundTaskIdentifier task = UIBackgroundTaskInvalid;
    task = [UIApplication.sharedApplication beginBackgroundTaskWithName:@"pile sync"
                                                      expirationHandler:^{
                                                          PileEndBackgroundTask(task);
                                                      }];
    if (task != UIBackgroundTaskInvalid) {
        [PileBackgroundTasks addObject:@(task)];
    }
    return task;
}

@implementation PileViewController

- (void)viewDidLoad {
    [super viewDidLoad];
    // pile's paper (style.rs), light and dark: the strips around GPUI's view (under the status
    // bar) read as the page.
    self.view.backgroundColor = [UIColor colorWithDynamicProvider:^(UITraitCollection *traits) {
        return traits.userInterfaceStyle == UIUserInterfaceStyleDark
                   ? [UIColor colorWithRed:0x1B / 255.0 green:0x1A / 255.0 blue:0x18 / 255.0 alpha:1]
                   : [UIColor colorWithRed:0xFB / 255.0 green:0xFA / 255.0 blue:0xF7 / 255.0 alpha:1];
    }];
    PileBackgroundTasks = [NSMutableSet set];
    pile_ios_set_background_task(PileBeginBackgroundTask, PileEndBackgroundTask);
    pile_ios_register();
    gpui_ios_set_embedded();
    gpui_ios_run_demo();
    self.gpuiWindow = gpui_ios_get_window();
    void *controller = self.gpuiWindow ? gpui_ios_view_controller(self.gpuiWindow) : NULL;
    if (!controller) {
        NSLog(@"pile: GPUI opened no window");
        return;
    }
    self.gpui = (__bridge UIViewController *)controller;

    self.frameView = [[UIView alloc] init];
    self.frameView.translatesAutoresizingMaskIntoConstraints = NO;
    self.frameView.clipsToBounds = YES;
    [self.view addSubview:self.frameView];
    // Under the status bar, then down to the keyboard's top, or to the screen's bottom edge (behind
    // the home indicator) while there's no keyboard.
    self.view.keyboardLayoutGuide.usesBottomSafeArea = NO;
    [NSLayoutConstraint activateConstraints:@[
        [self.frameView.topAnchor constraintEqualToAnchor:self.view.safeAreaLayoutGuide.topAnchor],
        [self.frameView.leadingAnchor constraintEqualToAnchor:self.view.leadingAnchor],
        [self.frameView.trailingAnchor constraintEqualToAnchor:self.view.trailingAnchor],
        [self.frameView.bottomAnchor constraintEqualToAnchor:self.view.keyboardLayoutGuide.topAnchor],
    ]];
    [self addChildViewController:self.gpui];
    [self.frameView addSubview:self.gpui.view];
    [self.gpui didMoveToParentViewController:self];
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    if (!self.gpui || CGRectEqualToRect(self.gpui.view.frame, self.frameView.bounds)) {
        return;
    }
    // The new size and what's drawn at it go out together, so the old frame is never stretched.
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    self.gpui.view.frame = self.frameView.bounds;
    gpui_ios_layout_view(self.gpuiWindow);
    gpui_ios_request_frame(self.gpuiWindow);
    [CATransaction commit];
}

- (void)startFrames {
    if (self.displayLink || !self.gpuiWindow) {
        return;
    }
    self.displayLink = [CADisplayLink displayLinkWithTarget:self selector:@selector(frame)];
    [self.displayLink addToRunLoop:[NSRunLoop mainRunLoop] forMode:NSRunLoopCommonModes];
    gpui_ios_set_frame_waker(self.gpuiWindow, PileResumeFrames, (__bridge void *)self);
}

- (void)stopFrames {
    [self.displayLink invalidate];
    self.displayLink = nil;
}

- (void)frame {
    if (!gpui_ios_request_frame(self.gpuiWindow)) {
        self.displayLink.paused = YES;
    }
}

@end

// A pile code opened from outside (the Camera scanning another device's QR code, `pile:j1.…`):
// to pile, which opens Settings and joins with it.
static void PileOpenURLs(NSSet<UIOpenURLContext *> *contexts) {
    for (UIOpenURLContext *context in contexts) {
        const char *text = context.URL.absoluteString.UTF8String;
        if (text) {
            pile_ios_open_url(text);
        }
    }
}

@interface PileSceneDelegate : UIResponder <UIWindowSceneDelegate>
@property (nonatomic, strong) UIWindow *window;
@property (nonatomic, strong) PileViewController *page;
@end

@implementation PileSceneDelegate

- (void)scene:(UIScene *)scene
    willConnectToSession:(UISceneSession *)session
                 options:(UISceneConnectionOptions *)options {
    self.page = [[PileViewController alloc] init];
    self.window = [[UIWindow alloc] initWithWindowScene:(UIWindowScene *)scene];
    self.window.rootViewController = self.page;
    [self.window makeKeyAndVisible];
    // Launched by opening a code: pile keeps it until its page is up.
    PileOpenURLs(options.URLContexts);
}

- (void)scene:(UIScene *)scene openURLContexts:(NSSet<UIOpenURLContext *> *)URLContexts {
    PileOpenURLs(URLContexts);
}

- (void)sceneWillEnterForeground:(UIScene *)scene {
    gpui_ios_will_enter_foreground(NULL);
    [self.page startFrames];
}

- (void)sceneDidBecomeActive:(UIScene *)scene {
    gpui_ios_did_become_active(NULL);
}

- (void)sceneWillResignActive:(UIScene *)scene {
    gpui_ios_will_resign_active(NULL);
}

- (void)sceneDidEnterBackground:(UIScene *)scene {
    // pile notices it went to the back on its own queue, a moment after this returns, and only
    // then starts its sync in a background task of its own: this one holds the app until then.
    uint64_t bridge = PileBeginBackgroundTask();
    gpui_ios_did_enter_background(NULL);
    [self.page stopFrames];
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
        PileEndBackgroundTask(bridge);
    });
}

@end

@interface PileAppDelegate : UIResponder <UIApplicationDelegate>
@end

@implementation PileAppDelegate

- (void)applicationWillTerminate:(UIApplication *)application {
    gpui_ios_will_terminate(NULL);
}

@end

int main(int argc, char *argv[]) {
    @autoreleasepool {
        return UIApplicationMain(argc, argv, nil, NSStringFromClass([PileAppDelegate class]));
    }
}
