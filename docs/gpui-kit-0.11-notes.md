# gpui-kit 0.11 API notes (for steps 2–4 of the port)

Everything below was read from the crate sources cargo downloaded for this
build. All paths are relative to

```
%USERPROFILE%\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\
```

Resolved versions (`Cargo.lock`):

| crate | version | notes |
| --- | --- | --- |
| `gpui-kit` | 0.11.0 | umbrella crate; re-exports `gpui` |
| `gpui-pre` | 0.3.14 | the actual GPUI (lib name `gpui`) |
| `gpui-pre-platform` | 0.3.14 | `application()`, `PlatformDisplay`, `WindowOptions` |
| `gpui-pre-windows` | 0.3.14 | Win32 backend (`WS_EX_TOOLWINDOW`, etc.) |
| `gpui-base` | 0.11.0 | `Root`, `SliderState`, input base |
| `gpui-component` | 0.11.0 | the styled widgets (`gpui_kit::component`) |
| `gpui-kit-assets` | 0.11.0 | bundled Lucide icon catalog (`gpui_kit::assets`) |

`gpui-kit`'s manifest (`gpui-kit-0.11.0/Cargo.toml`) pins `gpui = "=0.3.14"`
(package `gpui-pre`), `gpui-base = "0.11.0"`, `gpui-component = "0.11.0"`,
`gpui-kit-assets = "0.11.0"`. `gpui_kit::*` is `gpui_pre::*`
(`gpui-kit-0.11.0/src/lib.rs:101`).

The snippets marked **verified** were compiled in this crate on 2026-11-29
(Windows, rustc 1.100.0) inside a temporary module that was deleted after the
check; the bootstrap/asset snippet in (a) is the code that ships in
`src/main.rs` today.

---

## a. App bootstrap, `init`, and a custom `AssetSource`

**Entry points**

```rust
// gpui-pre-platform-0.3.14/src/gpui_platform.rs:16
pub fn application() -> gpui::Application
// gpui-kit-0.11.0/src/lib.rs:200
pub use platform::application;

// gpui-pre-0.3.14/src/app.rs:312
impl Application { pub fn run<F>(self, on_finish_launching: F) where F: 'static + FnOnce(&mut App) }
// gpui-pre-0.3.14/src/app.rs:266
impl Application { pub fn with_assets(self, asset_source: impl AssetSource) -> Self }

// gpui-kit-0.11.0/src/lib.rs:207
pub fn init(cx: &mut App)   // = gpui_component::init(cx) with the default `component` feature
// gpui-kit-0.11.0/src/lib.rs:181
pub fn open_window<V: Render>(
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<(AnyWindowHandle, Entity<V>)>
```

`open_window` wraps the returned view in a `gpui_base::Root` itself
(`gpui-kit-0.11.0/src/lib.rs:181-198`), so the view you pass is *not* the
window root: `AnyWindowHandle::update` then hands you an `AnyView`, not your
`V` (see (c)).

**Verified bootstrap** (`src/main.rs`, current):

```rust
fn main() {
    application().with_assets(AppAssets).run(|cx| {
        init(cx);

        let bounds = Bounds::centered(None, size(px(580.), px(600.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("MicMuteRs Settings".into()), ..Default::default() }),
            ..Default::default()
        };

        open_window(options, cx, |_window, cx| cx.new(|_cx| ScaffoldView))
            .expect("failed to open the settings window");
        cx.activate(true);
    });
}
```

**Assets.** `AssetSource` (`gpui-pre-0.3.14/src/assets.rs:13`):

```rust
pub trait AssetSource: 'static + Send + Sync {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>>;
    fn list(&self, path: &str) -> Result<Vec<SharedString>>;
}
```

The kit ships `gpui_kit::assets::{Assets, AllAssets}`
(`gpui-kit-assets-0.11.0/src/native_assets.rs`); both are `#[derive(RustEmbed)]`
over `assets/icons/**/*.svg` and **return `Err` for unknown paths**
(`impl_asset_source!` there), so a composite source must check its own table
first and only then delegate. The intended pattern is exactly
`gpui-kit-assets-0.11.0/examples/extra_assets.rs`; ours (verified, in
`src/main.rs`) is:

```rust
const APP_ASSETS: [(&str, &[u8]); 4] = [
    ("mic_black.svg", include_bytes!("../assets/mic_black.svg")),
    ("mic_white.svg", include_bytes!("../assets/mic_white.svg")),
    // …
];

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = APP_ASSETS.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        gpui_kit::assets::Assets.load(path)   // fall through to the kit's icons
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths: Vec<SharedString> = APP_ASSETS.iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name)).collect();
        paths.extend(gpui_kit::assets::Assets.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}
```

`asset_cache.rs:134` logs `Failed to load asset` and the element renders
nothing, so a missing entry is not fatal, but it is sticky per path.

---

## b. `WindowOptions` in 0.11 (gpui-pre 0.3.14)

Definition: `gpui-pre-0.3.14/src/platform.rs:2691`; `Default`:
`platform.rs:2882`; `TitlebarOptions`: `platform.rs:2915`;
`WindowKind`: `platform.rs:2929`; `WindowBackgroundAppearance`:
`platform.rs:2989`.

```rust
pub struct WindowOptions {
    pub window_bounds: Option<WindowBounds>,      // Windowed/Maximized/Fullscreen(Bounds)
    pub titlebar: Option<TitlebarOptions>,
    pub focus: bool,                              // default true
    pub show: bool,                               // default true
    pub kind: WindowKind,                         // default Normal
    pub is_movable: bool,                         // default true
    pub app_owns_titlebar_drag: bool,             // macOS only; default false
    pub inactive_frame_interval: Option<Duration>,// default ~30 fps
    pub low_power_frame_interval: Option<Duration>,   // NEW vs 0.3.9
    pub thermal_frame_interval: Option<Duration>,     // NEW vs 0.3.9
    pub is_resizable: bool,                       // default true
    pub is_minimizable: bool,                     // default true
    pub display_id: Option<DisplayId>,
    pub window_background: WindowBackgroundAppearance, // default Opaque
    pub app_id: Option<String>,
    pub window_min_size: Option<Size<Pixels>>,
    pub window_decorations: Option<WindowDecorations>,  // X11/Wayland
    pub icon: Option<Arc<image::RgbaImage>>,      // X11 only
    pub tabbing_identifier: Option<String>,        // macOS
    pub use_display_p3: bool,                      // macOS; NEW vs 0.3.9
}

pub struct TitlebarOptions {
    pub title: Option<SharedString>,
    pub appears_transparent: bool,
    pub traffic_light_position: Option<Point<Pixels>>,
}
```

- There is **no `title` field on `WindowOptions`**. The title is
  `TitlebarOptions::title`, and can be changed later with
  `Window::set_window_title` (see (c)).
- `WindowKind` variants in 0.11: `Normal`, `PopUp`,
  `AnchoredPopup(popup::PopupOptions)`, `Floating`,
  `LayerShell(..)` (Linux/Wayland only), `Dialog`.
- `WindowBackgroundAppearance`: `Opaque` (default), `Transparent`,
  `Blurred`, `MicaBackdrop`, `MicaAltBackdrop`.
- **Skip-taskbar:** there is no dedicated field. On Windows,
  `WindowKind::PopUp` is created with `WS_EX_TOOLWINDOW | WS_EX_TOPMOST`
  and no `WS_*` style bits (`gpui-pre-windows-0.3.14/src/window.rs:494-496`),
  which is what keeps it out of the taskbar — the same behaviour openmouse
  relies on for its overlay. `Normal`/`Dialog` get `WS_EX_APPWINDOW`.
- **`titlebar: None` hides the native title bar on Windows**
  (`gpui-pre-windows-0.3.14/src/window.rs:478-484`: `hide_title_bar =
  titlebar.map(|t| t.appears_transparent).unwrap_or(true)`). For a normal
  decorated window pass an explicit
  `titlebar: Some(TitlebarOptions { title: Some(..), appears_transparent: false, .. })`.
  For a borderless overlay pass `titlebar: None` (or `appears_transparent: true`),
  and combine it with `WindowKind::PopUp` + `Transparent`.

**Verified overlay-style options:**

```rust
let display = cx.primary_display().map(|display| display.id());
let options = WindowOptions {
    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(display, size(px(580.), px(600.)), cx))),
    titlebar: None,
    focus: false,
    show: true,
    kind: WindowKind::PopUp,
    is_movable: false,
    is_resizable: false,
    is_minimizable: false,
    display_id: display,
    window_background: WindowBackgroundAppearance::Transparent,
    ..Default::default()
};
```

---

## c. `Window` methods (gpui-pre-0.3.14/src/window.rs)

| method | line | signature |
| --- | --- | --- |
| `window_handle` | 2729 | `pub fn window_handle(&self) -> AnyWindowHandle` |
| `remove_window` | 2742 | `pub fn remove_window(&mut self)` |
| `bounds` | 3243 | `pub fn bounds(&self) -> Bounds<Pixels>` |
| `is_visible` | 2663 | `pub fn is_visible(&self) -> bool` |
| `start_window_move` | 3398 | `pub fn start_window_move(&self)` |
| `set_window_title` | 3439 | `pub fn set_window_title(&mut self, title: &str)` |
| `activate_window` | 7165 | `pub fn activate_window(&self)` |
| `minimize_window` | 7175 | `pub fn minimize_window(&self)` |
| `on_window_should_close` | 7410 | `pub fn on_window_should_close(&self, cx: &App, f: impl Fn(&mut Window, &mut App) -> bool + 'static)` |
| `HasWindowHandle for Window` | 8112 | `fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, HandleError>` |

**Raw HWND.** `Window` implements `raw_window_handle::HasWindowHandle`, but its
*inherent* `window_handle()` returns `AnyWindowHandle` and shadows the trait
method. Call the trait explicitly (this is exactly what openmouse's
`native_window/win.rs` / `tray.rs` do, and it still compiles on 0.3.14):

```rust
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

fn hwnd_of(window: &Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => Some(handle.hwnd.get()),
        _ => None,
    }
}
```

**Close vs hide.** There is no `Window::hide()`/`Window::show()` in 0.3.14
(`App::hide()` at `app.rs:1685` hides the whole app, a macOS concept and a
no-op on Windows). Hide with Win32 `ShowWindow(hwnd, SW_HIDE)` and restore with
`SW_RESTORE` + `SetForegroundWindow`, then `window.activate_window()`:

```rust
fn hide_to_tray(window: &Window) {
    if let Some(hwnd) = hwnd_of(window) {
        unsafe { ShowWindow(hwnd, 0 /* SW_HIDE */); }
    }
}

fn restore(window: &mut Window) {
    if let Some(hwnd) = hwnd_of(window) {
        unsafe { ShowWindow(hwnd, 9 /* SW_RESTORE */); SetForegroundWindow(hwnd); }
    }
    window.activate_window();
}
```

To make the title-bar X hide instead of close, register once in the window
build closure and return `false` after hiding:

```rust
// verified
let (handle, view) = open_window(options, cx, |window, cx| {
    window.on_window_should_close(cx, |window, _cx| {
        hide_to_tray(window);
        false // false = do not close
    });
    cx.new(|cx| DocView::build(window, cx))
})?;
```

Closing programmatically (`verified`):

```rust
let _ = cx.update_window(handle, |_view, window, _cx| window.set_window_title("MicMuteRs Settings"));
let _ = handle.update(cx, |_view, window, _cx| window.remove_window());
```

`AnyWindowHandle::update` (`window.rs:8057`) is
`pub fn update<C, R>(self, cx: &mut C, update: impl FnOnce(AnyView, &mut Window, &mut App) -> R) -> Result<R>`
— the first closure argument is the window's root `AnyView` (gpui-kit's
`Root`), so ignore it.

---

## d. Displays

```rust
// gpui-pre-0.3.14/src/app.rs:1705, 1710
pub fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>>
pub fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>>

// gpui-pre-0.3.14/src/platform.rs:674
pub trait PlatformDisplay: Debug {
    fn id(&self) -> DisplayId;
    fn uuid(&self) -> Result<Uuid>;
    fn bounds(&self) -> Bounds<Pixels>;
    fn refresh_interval(&self) -> Option<Duration>;
    fn visible_bounds(&self) -> Bounds<Pixels>;   // excludes taskbar/dock
    fn default_bounds(&self) -> Bounds<Pixels>;
}
```

There is **no `name()`** on `PlatformDisplay` in 0.11 (the Tauri app got
monitor names from `windows`; do the same via `EnumDisplayDevicesW`/
`EnumDisplaySettingsW` if needed). `DisplayId` is opaque
(`platform.rs:814`, `DisplayId::new(u64)` / `From<u64>`); `uuid()` is the
stable identifier to persist. For per-monitor overlay/OSD placement use
`visible_bounds()`, which is what openmouse's overlay does.

```rust
// verified
for display in cx.displays() {
    let _ = display.id();
    let _ = display.bounds();
    let _ = display.visible_bounds();
    let _ = display.refresh_interval();
    let _ = display.uuid();
}
if let Some(primary) = cx.primary_display() {
    let _ = primary.bounds();
}
```

---

## e. Timers, async, entities, channels

| item | path:line | signature |
| --- | --- | --- |
| `App::spawn` | `gpui-pre-0.3.14/src/app.rs:2556` | `pub fn spawn<AsyncFn, R>(&self, f: AsyncFn) -> Task<R>` where `AsyncFn: AsyncFnOnce(&mut AsyncApp) -> R` |
| `Context::spawn` | `gpui-pre-0.3.14/src/app/context.rs:225` | `pub fn spawn<AsyncFn, R>(&self, f: AsyncFn) -> Task<R>` where `AsyncFn: AsyncFnOnce(WeakEntity<T>, &mut AsyncApp) -> R` |
| `BackgroundExecutor::timer` | `gpui-pre-0.3.14/src/executor.rs:200` | `pub fn timer(&self, duration: Duration) -> Task<()>` |
| `Task::detach` | `gpui-pre-scheduler-0.3.14/src/executor.rs:610` | `pub fn detach(self)` |
| `Entity::update` | `gpui-pre-0.3.14/src/app/entity_map.rs:577` | `pub fn update<R, C: AppContext>(&self, cx: &mut C, update: impl FnOnce(&mut T, &mut Context<T>) -> R) -> R` |
| `Entity::downgrade` | `gpui-pre-0.3.14/src/app/entity_map.rs:390` | `pub fn downgrade(&self) -> WeakEntity<T>` |
| `Context::observe` | `gpui-pre-0.3.14/src/app/context.rs:63` | `pub fn observe<W>(&mut self, entity: &Entity<W>, on_notify: impl FnMut(&mut T, Entity<W>, &mut Context<T>)) -> Subscription` |
| `Context::subscribe` | `gpui-pre-0.3.14/src/app/context.rs:93` | `pub fn subscribe<T2, Evt>(&mut self, entity: &Entity<T2>, on_event: impl FnMut(&mut T, Entity<T2>, &Evt, &mut Context<T>)) -> Subscription` |
| `Context::notify` | `gpui-pre-0.3.14/src/app/context.rs:216` | `pub fn notify(&mut self)` |
| `AsyncApp::background_executor` | `gpui-pre-0.3.14/src/app/async_context.rs:159` | `pub fn background_executor(&self) -> &BackgroundExecutor` |

`Subscription` is `#[must_use]` (`gpui-pre-0.3.14/src/subscription.rs:261`):
keep it, or `let _ = …` if the subscription lives as long as the app.

**Verified timer**

```rust
fn delayed(cx: &mut Context<DocView>) {
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(Duration::from_millis(1500)).await;
        let _ = this.update(cx, |_this, cx| cx.notify());
    })
    .detach();
}
```

`Context::spawn` hands you `(WeakEntity<Self>, &mut AsyncApp)`, so
`Entity::downgrade` by hand is only needed for `App::spawn` closures.

**Verified `futures::mpsc` receiver on the main thread** — keep the receiver
in the view (or move it into the task) and loop with `StreamExt::next`:

```rust
use futures::{channel::mpsc::UnboundedReceiver, StreamExt as _};

fn spawn_stuff(cx: &mut Context<DocView>, mut rx: UnboundedReceiver<u32>) {
    cx.spawn(async move |this, cx| {
        while let Some(message) = rx.next().await {
            let _ = message;
            let _ = this.update(cx, |_this, cx| cx.notify());
        }
    })
    .detach();
}
```

For blocking work (COM/audio, file IO) spawn on
`cx.background_executor().spawn(async { … })` from inside the main-thread task,
then apply the result with `this.update(cx, …)` — the same shape as
openmouse's wallpaper prefetch.

---

## f. `svg()` and `img()`

```rust
// gpui-pre-0.3.14/src/elements/svg.rs:30, 43, 56
pub fn svg() -> Svg
impl Svg {
    pub fn path(mut self, path: impl Into<SharedString>) -> Self;   // via AssetSource
    pub fn external_path(mut self, path: impl Into<SharedString>) -> Self; // raw file
    pub fn data(mut self, data: &[u8]) -> Self;                     // inline bytes
}
// gpui-pre-0.3.14/src/styled.rs:514
fn text_color(mut self, color: impl Into<Hsla>) -> Self;            // tint (SVG fill)

// gpui-pre-0.3.14/src/elements/img.rs:197, 38
pub fn img(source: impl Into<ImageSource>) -> Img
pub enum ImageSource { Resource(Resource), Render(Arc<RenderImage>), Image(Arc<Image>), Custom(..) }
impl From<&str> for ImageSource  // non-URL => Resource::Embedded(path), i.e. AssetSource
```

`svg().path("mic_white.svg")` resolves through our `AppAssets`; `text_color`
tints it. `img()` uses the same `AssetSource` path for a non-URL `&str`, so
`img("mic_white.ico")` only works if the `.ico` bytes are also registered in
`AppAssets` (or an `ImageSource::from(PathBuf)` external file is used).

```rust
// verified
div()
    .child(svg().path("mic_white.svg").size_4().text_color(cx.theme().foreground))
    .child(img("mic_white.svg").size_4())
```

---

## g. gpui-component 0.11 widgets

Module root: `gpui-kit-0.11.0/src/lib.rs:170` (`pub use ::gpui_component as component`).
Constructors below are from `gpui-component-0.11.0/src/…` and were compiled in
one view (verified).

| widget | path:line | constructor / key builders |
| --- | --- | --- |
| `Button` | `button/button.rs:251` | `Button::new(id: impl Into<ElementId>)`; `.label(impl Into<SharedString>)` (384), `.on_click(impl Fn(&ClickEvent, &mut Window, &mut App))` (468), `.icon(..)`, `.loading(..)`; variants come from `ButtonVariants` (`button/button.rs:50`): `.primary()` (54), `.danger()` (64), `.ghost()` (84), `.text()` (94) — **import the trait** |
| `Switch` | `switch.rs:37` | `Switch::new(id)`; `.checked(bool)` (58), `.label(impl Into<Text>)` (64), `.on_click(Fn(&bool, ..))` (82), `.on_change(Fn(&bool, ..))` (95) |
| `Checkbox` | `checkbox.rs:40` | `Checkbox::new(id)`; `.checked(bool)` (98), `.label(..)` (82), `.on_change(Fn(&bool, ..))` (125) |
| `Radio` | `radio.rs:41` | `Radio::new(id)`; `.checked(bool)` (94), `.label(..)` (78), `.on_change(Fn(&bool, ..))` (128) |
| `RadioGroup` | `radio.rs:304` | `RadioGroup::new(id)` / `::horizontal(id)` (322); `.children([impl Into<Radio>])` (367), `.selected_index(Option<usize>)` (349), `.on_change(Fn(&usize, ..))` (343) |
| `Slider` | `slider.rs:109` | `Slider::new(&Entity<SliderState>)`; `.horizontal()` (123), `.disabled(bool)` |
| `SliderState` | `gpui-base-0.11.0/src/slider.rs:203` | `SliderState::new()` then builder `.min(f32)` (218), `.max(f32)` (235), `.step(f32)` (248), `.default_value(impl Into<SliderValue>)` (271); read `.value() -> SliderValue` (290); `set_value(value, window, cx)` (278) |
| `SliderEvent` | `gpui-base-0.11.0/src/slider.rs:19` | `Change(SliderValue)` (continuous), `Release(SliderValue)` (end of drag) |
| `Select` | `select.rs:697` | `Select::new(&Entity<SelectState<D>>)`; `.placeholder(..)` (725), `.title_prefix(..)` (748), `.search_placeholder(..)` (770), `.w(..)` |
| `SelectState<D>` | `select.rs:158` | `SelectState::new(delegate: D, selected_index: Option<IndexPath>, window: &mut Window, cx: &mut Context<Self>)`; `set_selected_index(..)` (316), `selected_index(&App) -> Option<IndexPath>` (399), `selected_value() -> Option<&Value>` (404) |
| `SelectEvent` | `select.rs:73` | `Confirm(Option<Value>)` (single variant) |
| `InputState` | `gpui-base-0.11.0/src/input/base/state.rs:13578` | `pub type InputState = InputBaseState<InputMode>` (`input/base/kind.rs:7`); `InputState::new(window, cx)`; `.default_value(impl Into<SharedString>)` (1667), `.placeholder(..)` (1114), `.value() -> SharedString` (1683), `.set_value(value, window, cx)` (1312) |
| `Input` | `input/input.rs:241` | `Input::new(&Entity<InputState>)`; `.w(..)`, `.cleanable(bool)`, `.bordered(bool)` |
| `Label` | `label.rs:76` | `Label::new(impl Into<SharedString>)` |
| `Separator` (divider) | `separator.rs:17,40` | `Separator::horizontal()` / `::vertical()`, `.label(..)`, `.dashed()` |
| `TabBar` | `tab/tab_bar.rs:68` | `TabBar::new(id)`; `.children([Tab])` (161), `.selected_index(usize)` (173), `.on_click(Fn(&usize, ..))` (187) |
| `Tab` | `tab/tab.rs:623` | `Tab::new()`, `.label(..)` (628), `.icon(..)` |
| scrollable | `scroll/scrollable.rs:16` (trait), `:60` | trait `ScrollableElement`: `div().overflow_y_scrollbar()` / `.overflow_x_scrollbar()` / `.overflow_scrollbar()`; plain GPUI `.overflow_y_scroll()` also works |

Working pattern (verified):

```rust
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox, input::{Input, InputEvent, InputState}, label::Label,
    radio::{Radio, RadioGroup}, scroll::ScrollableElement as _,
    select::{SearchableVec, Select, SelectEvent, SelectState},
    separator::Separator, slider::{Slider, SliderEvent, SliderState},
    switch::Switch, tab::{Tab, TabBar}, ActiveTheme as _, Theme, ThemeMode,
};
use gpui_kit::*;

struct Form {
    tab: usize,
    agreed: bool,
    input: Entity<InputState>,
    slider: Entity<SliderState>,
    select: Entity<SelectState<SearchableVec<&'static str>>>,
}

impl Form {
    fn build(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            tab: 0,
            agreed: false,
            input: cx.new(|cx| InputState::new(window, cx).placeholder("Sound file")),
            slider: cx.new(|_| SliderState::new().min(0.0).max(100.0).step(1.0).default_value(50.0)),
            select: cx.new(|cx| SelectState::new(
                SearchableVec::new(vec!["Mic A", "Mic B"]),
                Some(gpui_kit::component::IndexPath::new(0)),
                window,
                cx,
            )),
        }
    }
}

impl Render for Form {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full().flex().flex_col().gap_3().p_4()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(Label::new("MicMuteRs"))
            .child(
                TabBar::new("settings-tabs").selected_index(self.tab)
                    .children([Tab::new().label("General"), Tab::new().label("Overlay")])
                    .on_click(cx.listener(|this, index, _window, cx| {
                        this.tab = *index;
                        cx.notify();
                    })),
            )
            .child(Separator::horizontal())
            .child(
                Button::new("save").primary().label("Save")
                    .on_click(cx.listener(|_this, _event: &ClickEvent, _window, _cx| {})),
            )
            .child(
                Switch::new("enabled").checked(true).label("Enabled")
                    .on_change(cx.listener(|this, checked, _window, cx| {
                        this.agreed = *checked;
                        cx.notify();
                    })),
            )
            .child(Checkbox::new("agree").label("Agree").checked(self.agreed))
            .child(
                RadioGroup::new("audio-mode")
                    .children([Radio::new("beep").label("Beep"), Radio::new("custom").label("Sound")])
                    .selected_index(Some(0))
                    .on_change(cx.listener(|_this, index, _window, _cx| { let _ = index; })),
            )
            .child(Slider::new(&self.slider).w(px(240.)))
            .child(Input::new(&self.input).w(px(240.)))
            .child(Select::new(&self.select).w(px(240.)))
            .child(div().flex_1().overflow_y_scrollbar().child(div().h(px(1200.))))
    }
}
```

Widget events are entity events, not element callbacks: subscribe and hold the
`Subscription` (verified):

```rust
let _input_sub = cx.subscribe(&self.input, |_this, _state, event: &InputEvent, cx| {
    if matches!(event, InputEvent::Change) { cx.notify(); }
});
let _slider_sub = cx.subscribe(&self.slider, |_this, _state, event: &SliderEvent, cx| {
    if let SliderEvent::Release(value) = event { let _ = value; cx.notify(); }
});
let _select_sub = cx.subscribe(
    &self.select,
    |_this, _state, event: &SelectEvent<SearchableVec<&'static str>>, cx| {
        let SelectEvent::Confirm(value) = event;
        let _ = value;
        cx.notify();
    },
);
```

Reading/writing input values (verified): `self.input.read(cx).value()` and
`self.input.update(cx, |state, cx| state.set_value("mic.wav", window, cx))`.

**Theme.** `gpui_component::init` installs the global theme at `Light`
(`gpui-component-0.11.0/src/theme/mod.rs:36-42`). Switch modes with

```rust
// gpui-component-0.11.0/src/theme/mod.rs:408, 835
pub fn Theme::change(mode: impl Into<ThemeMode>, _window: Option<&mut Window>, cx: &mut App)
pub enum ThemeMode { Light, Dark }

// verified
Theme::change(ThemeMode::Dark, Some(window), cx);
let dark = cx.theme().is_dark();        // ActiveTheme trait
```

`Theme::update(cx, |theme| …)` (line 308) edits individual tokens;
`Theme::sync_system_appearance(window, cx)` (374) follows the OS. Call
`Theme::change` **after** the window exists — doing it inside the build
closure runs mid-construction (openmouse hit a poisoned first render this way).

---

## h. File picker

```rust
// gpui-pre-0.3.14/src/app.rs:2139
pub fn prompt_for_paths(&self, options: PathPromptOptions)
    -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>>

// gpui-pre-0.3.14/src/platform.rs:3025
pub struct PathPromptOptions {
    pub files: bool,
    pub directories: bool,
    pub multiple: bool,
    pub prompt: Option<SharedString>,
}
```

Also `prompt_for_new_path(&Path, Option<&str>) -> oneshot::Receiver<Result<Option<PathBuf>>>`
(`app.rs:2152`) for “save as”.

```rust
// verified
fn pick_file(cx: &mut App) {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Pick a sound file".into()),
    });
    cx.spawn(async move |_cx| {
        if let Ok(Ok(Some(paths))) = paths.await {
            let _ = paths;
        }
    })
    .detach();
}
```

The outer `Result` is “the dialog could not open” (Linux); the inner one is
`Ok(None)` when the user cancels.

---

## i. Changes vs gpui-kit 0.7.3 that touch openmouse's patterns

Baseline in the openmouse repo: `gpui-kit = "0.7"` → `gpui-pre 0.3.9` and
`gpui-component 0.7.3`. I compared the method sets of
`gpui-pre-0.3.9/src/{window.rs,app.rs,platform.rs}` against 0.3.14; **nothing
openmouse calls was removed**, so `src/tray.rs`, `src/overlay.rs` and
`src/native_window/win.rs` port without structural changes. Concrete deltas:

1. **`WindowOptions` gained fields** (`low_power_frame_interval`,
   `thermal_frame_interval`, `use_display_p3`). Any literal that lists every
   field must add them; structs built with `..Default::default()` or
   `..TitleBar::window_options()` (as openmouse does) are unaffected.
2. **`Window` gained methods** (`insets`, `is_rendered`,
   `last_input_was_touch`, `notify_text_input_changed`,
   `notify_text_selection_changed`, `rendered_scene`,
   `set_client_corner_radii`, `set_native_titlebar_visibility`). Signatures of
   `bounds`, `remove_window`, `start_window_move`, `set_window_title`,
   `minimize_window`, `activate_window`, `on_window_should_close`,
   `is_visible` are unchanged.
3. **`App` gained methods** (`active_display`, `platform_info`, `power_mode`,
   `on_app_lifecycle`, `on_memory_warning`, `debug_state`,
   `write_credentials_if_not_exists`). `displays`, `primary_display`,
   `activate`, `update_window`, `open_window`, `prompt_for_paths` unchanged.
4. **Windows backend behaviour is unchanged for the overlay/tray tricks**:
   `WindowKind::PopUp` still means `WS_EX_TOOLWINDOW | WS_EX_TOPMOST`
   (`gpui-pre-windows-0.3.9/src/window.rs:492-493` vs
   `gpui-pre-windows-0.3.14/src/window.rs:494-496`), and `titlebar: None`
   still hides the native title bar (`…0.3.9:478`, `…0.3.14:478`).
   `WindowBackgroundAppearance::{Transparent, Blurred, MicaBackdrop,
   MicaAltBackdrop}` all exist in both.
5. **Raw HWND access is unchanged**, including the shadowing gotcha:
   `Window::window_handle()` returns `AnyWindowHandle` in both 0.3.9 (line
   2371) and 0.3.14 (line 2729), so keep using
   `HasWindowHandle::window_handle(&*window)`.
6. **`AnyWindowHandle::update` still takes `(AnyView, &mut Window, &mut App)`**
   as the closure arguments, so the `|_, window, _|` idiom in
   `tray.rs`/`overlay.rs` still type-checks.
7. **gpui-component module set is almost identical** (only `grid_layout` is
   new in 0.11). `Button::primary/danger/ghost/text`, `Switch`,
   `Checkbox`, `RadioGroup`, `Slider`, `Select`, `Input`, `Label`,
   `Separator`, `TabBar`/`Tab` and `Theme::change(ThemeMode, window, cx)`
   kept their 0.7 names/signatures. `ButtonVariants` must be in scope for
   `.primary()` in both versions.
8. **`gpui-kit` itself is unchanged at the call site**: `application()`,
   `init(cx)`, `open_window(options, cx, |window, cx| cx.new(..))`,
   `gpui_kit::assets::{Assets, AllAssets}` and
   `component::TitleBar::window_options()` all still exist
   (`gpui-kit-0.11.0/src/lib.rs:181-213`). `open_window` still wraps the view
   in `gpui_base::Root`, so `handle.update(..)` yields the `Root`, not your
   view.
9. **Worth knowing, not yet used here:** 0.3.14 added native
   `WindowKind::AnchoredPopup(popup::PopupOptions)` for menus/tooltips, and
   `gpui-component` 0.11 ships `WindowBorder`/`window_corner_radii`
   (`gpui-component-0.11.0/src/window_border.rs`) for client-side decorated
   windows — relevant when the settings window gets a custom `TitleBar`.
