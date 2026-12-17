use gpui_kit::component::{Icon, WindowExt, h_flex, link::Link};
use gpui_kit::{App, ParentElement, Styled, Window, div, img, px};

use crate::fulgur::i18n::ts;
use crate::fulgur::ui::icons::CustomIcon;

/// The Fulgur website, shown and linked in the About dialog
const WEBSITE_URL: &str = "https://fulgur.app";

/// The source repository, shown and linked in the About dialog
const REPOSITORY_URL: &str = "https://github.com/fulgur-app/Fulgur";

/// The license text, shown and linked in the About dialog
const LICENSE_URL: &str = "http://www.apache.org/licenses/LICENSE-2.0";

/// Show the about dialog
///
/// ### Arguments
/// - `window`: The window context
/// - `cx`: The application context
pub fn about(window: &mut Window, cx: &mut App) {
    window.open_alert_dialog(cx, |modal, _window, _cx| {
        modal
            .keyboard(true)
            .title(div().text_center().child("Fulgur"))
            .child(
                gpui_kit::component::v_flex()
                    .gap_4()
                    .items_center()
                    .child(img("assets/icon_square.png").w(px(200.0)).h(px(200.0)))
                    .child(ts!(
                        "dialog.about.version",
                        version = env!("CARGO_PKG_VERSION")
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(CustomIcon::Globe))
                            .child(
                                Link::new("website-link")
                                    .href(WEBSITE_URL)
                                    .child(WEBSITE_URL),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(CustomIcon::GitHub))
                            .child(
                                Link::new("github-link")
                                    .href(REPOSITORY_URL)
                                    .child(REPOSITORY_URL),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(CustomIcon::File))
                            .child(
                                Link::new("license-link")
                                    .href(LICENSE_URL)
                                    .child(LICENSE_URL),
                            ),
                    ),
            )
    });
}
