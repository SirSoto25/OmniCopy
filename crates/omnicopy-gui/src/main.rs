use omnicopy_gui::app::App;

fn main() -> iced::Result {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();
    iced::application(App::new, App::update, App::view)
        .title("OmniCopy")
        .theme(App::theme)
        .subscription(App::subscription)
        .window_size(iced::Size::new(1100.0, 720.0))
        .run()
}
