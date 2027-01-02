use super::{MarkdownToolbar, markdown_bar_button_factory};
use crate::fulgur::i18n::ts;
use crate::fulgur::ui::window_blur;
use crate::fulgur::{
    ui::bars::markdown_format::MarkdownFormat,
    ui::bars::markdown_line_marker::LineMarker,
    ui::components_utils::{MARKDOWN_BAR_HEIGHT, bar_close_section},
    ui::icons::CustomIcon,
};

use gpui_kit::component::{ActiveTheme, h_flex};
use gpui_kit::{
    Context, Div, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div,
};

impl Render for MarkdownToolbar {
    /// Render the markdown toolbar
    ///
    /// ### Arguments
    /// - `_window`: The window to render the markdown toolbar in
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `impl IntoElement`: The rendered markdown toolbar
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .justify_between()
            .p_0()
            .m_0()
            .w_full()
            .h(MARKDOWN_BAR_HEIGHT)
            .bg(window_blur::bar_fill(cx.theme().tab_bar, cx))
            .border_t_1()
            .border_color(cx.theme().border)
            .child(Self::render_format_buttons(cx))
            .child(Self::render_close_button(cx))
    }
}

impl MarkdownToolbar {
    /// Render the formatting buttons, which scroll horizontally when the window is too narrow
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `impl IntoElement`: The rendered formatting buttons
    fn render_format_buttons(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("markdown-toolbar-scroll-container")
            .flex()
            .flex_1()
            .items_center()
            .h(MARKDOWN_BAR_HEIGHT)
            .overflow_x_scroll()
            .child(
                h_flex()
                    .border_r_1()
                    .border_color(cx.theme().border)
                    .child(
                        markdown_bar_button_factory(
                            "markdown-bold-button",
                            ts!("markdown_toolbar.bold"),
                            CustomIcon::Bold,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.insert_or_surround("**", "**", window, cx);
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-italic-button",
                            ts!("markdown_toolbar.italic"),
                            CustomIcon::Italic,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.insert_or_surround("*", "*", window, cx);
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-strikethrough-button",
                            ts!("markdown_toolbar.strikethrough"),
                            CustomIcon::Strikethrough,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.insert_or_surround("~~", "~~", window, cx);
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-link-button",
                            ts!("markdown_toolbar.link"),
                            CustomIcon::Link,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.insert_or_surround("[", "](https://)", window, cx);
                        })),
                    ),
            )
            .child(
                h_flex()
                    .border_r_1()
                    .border_color(cx.theme().border)
                    .child(
                        markdown_bar_button_factory(
                            "markdown-heading-1-button",
                            ts!("markdown_toolbar.heading", level = 1),
                            CustomIcon::Heading1,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(
                                MarkdownFormat::LineMarker(LineMarker::Heading(1)),
                                window,
                                cx,
                            );
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-heading-2-button",
                            ts!("markdown_toolbar.heading", level = 2),
                            CustomIcon::Heading2,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(
                                MarkdownFormat::LineMarker(LineMarker::Heading(2)),
                                window,
                                cx,
                            );
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-heading-3-button",
                            ts!("markdown_toolbar.heading", level = 3),
                            CustomIcon::Heading3,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(
                                MarkdownFormat::LineMarker(LineMarker::Heading(3)),
                                window,
                                cx,
                            );
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-heading-4-button",
                            ts!("markdown_toolbar.heading", level = 4),
                            CustomIcon::Heading4,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(
                                MarkdownFormat::LineMarker(LineMarker::Heading(4)),
                                window,
                                cx,
                            );
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-heading-5-button",
                            ts!("markdown_toolbar.heading", level = 5),
                            CustomIcon::Heading5,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(
                                MarkdownFormat::LineMarker(LineMarker::Heading(5)),
                                window,
                                cx,
                            );
                        })),
                    ),
            )
            .child(
                h_flex()
                    .border_r_1()
                    .border_color(cx.theme().border)
                    .child(
                        markdown_bar_button_factory(
                            "markdown-list-button",
                            ts!("markdown_toolbar.list"),
                            CustomIcon::List,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(
                                MarkdownFormat::LineMarker(LineMarker::Bullet),
                                window,
                                cx,
                            );
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-numbered-list-button",
                            ts!("markdown_toolbar.numbered_list"),
                            CustomIcon::ListNumbered,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(
                                MarkdownFormat::LineMarker(LineMarker::Numbered),
                                window,
                                cx,
                            );
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-task-list-button",
                            ts!("markdown_toolbar.task_list"),
                            CustomIcon::TaskList,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(
                                MarkdownFormat::LineMarker(LineMarker::Task),
                                window,
                                cx,
                            );
                        })),
                    ),
            )
            .child(
                h_flex()
                    .border_r_1()
                    .border_color(cx.theme().border)
                    .child(
                        markdown_bar_button_factory(
                            "markdown-quote-button",
                            ts!("markdown_toolbar.quote"),
                            CustomIcon::Quote,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(
                                MarkdownFormat::LineMarker(LineMarker::Quote),
                                window,
                                cx,
                            );
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-separator-button",
                            ts!("markdown_toolbar.separator"),
                            CustomIcon::Separator,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(MarkdownFormat::Separator, window, cx);
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-code-button",
                            ts!("markdown_toolbar.code"),
                            CustomIcon::Code,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(MarkdownFormat::InlineCode, window, cx);
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-code-block-button",
                            ts!("markdown_toolbar.code_block"),
                            CustomIcon::FileCode,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(MarkdownFormat::CodeBlock, window, cx);
                        })),
                    ),
            )
            .child(
                h_flex()
                    .child(
                        markdown_bar_button_factory(
                            "markdown-upload-button",
                            ts!("markdown_toolbar.image_or_file"),
                            CustomIcon::Upload,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.insert_or_surround("![", "](https://)", window, cx);
                        })),
                    )
                    .child(
                        markdown_bar_button_factory(
                            "markdown-table-button",
                            ts!("markdown_toolbar.table"),
                            CustomIcon::Table,
                            cx.theme().border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.apply_format(MarkdownFormat::Table, window, cx);
                        })),
                    ),
            )
    }

    /// Render the close button, which hides the toolbar of the active tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Div`: The rendered close button
    fn render_close_button(cx: &mut Context<Self>) -> Div {
        let border = cx.theme().border;
        bar_close_section(
            markdown_bar_button_factory(
                "close-markdown-toolbar-button",
                ts!("common.close"),
                CustomIcon::Close,
                border,
            )
            .on_click(cx.listener(|this, _, _window, cx| {
                this.close(cx);
            })),
            border,
        )
    }
}
